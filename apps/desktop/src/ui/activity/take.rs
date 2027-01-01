//! Pictures of the page alone, for a stream in the call and for the box that
//! starts it. Windows takes them of the page's visual, so nothing of the app
//! that lies over it is ever in them, and it goes on while the page is out of
//! sight here. Nothing exists while nobody takes any.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::UI::Composition::Visual;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows_core::Interface as _;
use zrzur_voice::screen::Got;

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
/// One shown, one kept, one on its way
const FRAMES: i32 = 3;

pub struct Take {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    device: ID3D11Device,
    winrt: IDirect3DDevice,
    /// The newest picture; the ones between are given back unread
    newest: Arc<Mutex<Option<Direct3D11CaptureFrame>>>,
    size: SizeInt32,
    staging: Option<(u32, u32, ID3D11Texture2D)>,
    gone: Arc<AtomicBool>,
    /// a page that was asleep is black until it has drawn: not a picture yet
    asleep: Option<Instant>,
}

const WAKES: Duration = Duration::from_millis(1500);

/// Nothing but black, looked at here and there
fn black(bytes: &[u8]) -> bool {
    bytes.chunks_exact(4).step_by(61).all(|p| p[..3] == [0; 3])
}

// SAFETY: one thread at a time has it (it is moved, never shared). The device
// may be used from any thread and its context is protected above; the rest are
// objects of the system that belong to no thread.
unsafe impl Send for Take {}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The part of a picture that is filled: whole pixels, never more than there is
fn filled(content: SizeInt32, texture: (u32, u32)) -> (u32, u32) {
    (
        texture.0.min(content.Width.max(0) as u32),
        texture.1.min(content.Height.max(0) as u32),
    )
}

impl Take {
    /// `gone`: the page ended
    pub fn new(page: &Visual, gone: Arc<AtomicBool>) -> windows_core::Result<Take> {
        let item = GraphicsCaptureItem::CreateFromVisual(page)?;
        let mut device = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        }?;
        let device =
            device.ok_or_else(|| windows_core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        let _ = unsafe {
            device
                .cast::<ID3D11Multithread>()?
                .SetMultithreadProtected(true)
        };
        let winrt: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?) }?
                .cast()?;
        let size = item.Size()?;
        let size = SizeInt32 {
            Width: size.Width.max(2),
            Height: size.Height.max(2),
        };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, FORMAT, FRAMES, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        // the pointer is the player's own; the border is Windows 11's to leave
        // out (on Windows 10 before 2104 these calls do not exist)
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        let newest: Arc<Mutex<Option<Direct3D11CaptureFrame>>> = Arc::default();
        let slot = newest.clone();
        pool.FrameArrived(&TypedEventHandler::new(
            move |pool: windows_core::Ref<Direct3D11CaptureFramePool>,
                  _: windows_core::Ref<windows_core::IInspectable>| {
                let frame = pool.ok()?.TryGetNextFrame()?;
                if let Some(old) = lock(&slot).replace(frame) {
                    let _ = old.Close();
                }
                Ok(())
            },
        ))?;
        session.StartCapture()?;
        Ok(Take {
            session,
            pool,
            device,
            winrt,
            newest,
            size,
            staging: None,
            gone,
            asleep: Some(Instant::now()),
        })
    }

    /// The newest picture, if there is one since the last time
    pub fn next(&mut self, give: &mut dyn FnMut(&[u8], u32, u32, u32)) -> Got {
        if self.gone.load(Ordering::Relaxed) {
            return Got::Gone;
        }
        let Some(frame) = lock(&self.newest).take() else {
            return Got::Same;
        };
        let read = self.read(&frame, give);
        let content = frame.ContentSize();
        let _ = frame.Close();
        if let Ok(now) = content
            && now != self.size
            && now.Width > 1
            && now.Height > 1
        {
            self.size = now;
            let _ = self.pool.Recreate(&self.winrt, FORMAT, FRAMES, now);
        }
        match read {
            Ok(true) => Got::New,
            Ok(false) => Got::Same,
            Err(e) => {
                log::debug!("activity picture: {e}");
                Got::Failed
            }
        }
    }

    fn read(
        &mut self,
        frame: &Direct3D11CaptureFrame,
        give: &mut dyn FnMut(&[u8], u32, u32, u32),
    ) -> windows_core::Result<bool> {
        unsafe {
            let texture: ID3D11Texture2D = frame
                .Surface()?
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut d);
            if self
                .staging
                .as_ref()
                .is_none_or(|s| (s.0, s.1) != (d.Width, d.Height))
            {
                let desc = D3D11_TEXTURE2D_DESC {
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                    ..d
                };
                let mut t = None;
                self.device.CreateTexture2D(&desc, None, Some(&mut t))?;
                self.staging = t.map(|t| (d.Width, d.Height, t));
            }
            let Some((_, _, staging)) = &self.staging else {
                return Err(windows::Win32::Foundation::E_FAIL.into());
            };
            let context = self.device.GetImmediateContext()?;
            context.CopyResource(staging, &texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let (w, h) = filled(frame.ContentSize()?, (d.Width, d.Height));
            // the rows the system just mapped, for as long as it is mapped
            let bytes = std::slice::from_raw_parts(
                map.pData as *const u8,
                map.RowPitch as usize * d.Height as usize,
            );
            let still = self.asleep.is_some_and(|since| since.elapsed() < WAKES) && black(bytes);
            if !still && w > 1 && h > 1 {
                give(bytes, map.RowPitch, w, h);
            }
            context.Unmap(staging, 0);
            if !still {
                self.asleep = None;
            }
            Ok(!still)
        }
    }
}

impl Drop for Take {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        if let Some(f) = lock(&self.newest).take() {
            let _ = f.Close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_has_not_drawn_is_no_picture() {
        let mut b = [0u8, 0, 0, 255].repeat(61 * 4);
        assert!(black(&b));
        b[61 * 4 * 2] = 30;
        assert!(!black(&b));
    }

    #[test]
    fn never_reads_past_the_picture() {
        let size = |w, h| SizeInt32 {
            Width: w,
            Height: h,
        };
        // the page just grew: the old, smaller texture; it shrank: only the filled part
        assert_eq!(filled(size(1000, 700), (800, 500)), (800, 500));
        assert_eq!(filled(size(400, 300), (800, 500)), (400, 300));
        assert_eq!(filled(size(-1, 0), (800, 500)), (0, 0));
    }
}
