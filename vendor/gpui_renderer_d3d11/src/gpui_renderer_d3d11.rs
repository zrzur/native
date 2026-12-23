#![cfg(target_os = "windows")]

mod directx_atlas;
mod directx_devices;
mod directx_renderer;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use anyhow::{Context, Result};
use windows::Win32::Foundation::HWND;

use directx_devices::{DirectXDevices, try_to_recover_from_device_lost};
pub use directx_renderer::D3D11Renderer;

/// Text rendering preferences used by the D3D11 glyph shaders.
#[derive(Clone, Copy)]
pub struct FontRenderingParams {
    pub gamma_ratios: [f32; 4],
    pub grayscale_enhanced_contrast: f32,
    pub subpixel_enhanced_contrast: f32,
    pub is_bgr: bool,
}

/// Shared D3D11 devices for windows in one graphics session.
#[derive(Clone)]
pub struct D3D11Session {
    devices: DirectXDevices,
    disable_direct_composition: bool,
    invalidate_devices: Arc<AtomicBool>,
    chosen: bool,
}

impl D3D11Session {
    /// Creates the device set shared by the windows of a platform instance.
    pub fn new(disable_direct_composition: bool) -> Result<Self> {
        Ok(Self {
            devices: DirectXDevices::new().context("Creating DirectX devices")?,
            disable_direct_composition,
            invalidate_devices: Arc::new(AtomicBool::new(false)),
            chosen: false,
        })
    }

    /// Whether windows need a DirectComposition presentation target.
    pub fn uses_direct_composition(&self) -> bool {
        !self.disable_direct_composition
    }

    /// Creates the renderer for a window with the platform's font preferences.
    pub fn create_renderer(
        &self,
        hwnd: HWND,
        font_params: FontRenderingParams,
    ) -> Result<D3D11Renderer> {
        D3D11Renderer::new(
            hwnd,
            &self.devices,
            self.disable_direct_composition,
            font_params,
            self.invalidate_devices.clone(),
        )
        .context("Creating DirectX renderer")
    }

    /// Rebuilds one window's resources using the recovered session's devices.
    pub fn recover_renderer(&self, renderer: &mut D3D11Renderer) -> Result<()> {
        #[cfg(debug_assertions)]
        if lost_test::fails() {
            self.invalidate_devices.store(true, Ordering::Release);
            anyhow::bail!("test: recovery refused");
        }
        let done = renderer.handle_device_lost(&self.devices);
        if done.is_err() {
            // (Zrzur) the frame thread makes new devices and tries again
            self.invalidate_devices.store(true, Ordering::Release);
        }
        done
    }

    /// (Zrzur) These devices replace healthy ones because the app chose the
    /// other way of drawing: windows can be drawn again at once.
    pub fn chosen(&self) -> bool {
        self.chosen
    }

    /// True for snapshots of the same session, including after device replacement.
    pub fn same_session(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.invalidate_devices, &other.invalidate_devices)
    }

    /// Returns a check for the frame thread. On device loss the callback receives
    /// the replacement session snapshot to install before drawing again.
    pub fn device_monitor(
        &self,
        on_recovered: impl Fn(&D3D11Session) + Send + 'static,
    ) -> impl FnMut() -> Result<()> + Send + 'static {
        let mut graphics = self.clone();
        move || {
            // (Zrzur) the app chose the other way of drawing: the old device
            // is well, so there is nothing to wait for
            let chosen = graphics.devices.processor != gpui::processor_drawing();
            let device_lost = unsafe { graphics.devices.device.GetDeviceRemovedReason() };
            if let Err(error) = device_lost {
                log::error!("DirectX device lost detected: {error:?}");
            } else if !graphics.invalidate_devices.swap(false, Ordering::Acquire) && !chosen {
                #[cfg(debug_assertions)]
                if lost_test::due() {
                    graphics.invalidate_devices.store(true, Ordering::Release);
                }
                return Ok(());
            }

            // Recreating the device too soon after loss can leave windows blank.
            if !chosen {
                std::thread::sleep(Duration::from_millis(350));
            }
            graphics.chosen = chosen;
            graphics.devices = try_to_recover_from_device_lost(|| {
                DirectXDevices::new()
                    .context("Failed to recreate new DirectX devices after device lost")
            })?;
            log::info!("DirectX devices successfully recreated.");

            on_recovered(&graphics);
            Ok(())
        }
    }
}

/// (Zrzur) Development builds: `ZRZUR_TEST_LOST_GPU=3` loses the device once,
/// 12 s after the start, and refuses the first three recoveries.
#[cfg(debug_assertions)]
mod lost_test {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::Instant;

    static LOST: AtomicBool = AtomicBool::new(false);
    static REFUSED: AtomicU32 = AtomicU32::new(0);

    fn wanted() -> Option<u32> {
        static N: OnceLock<Option<u32>> = OnceLock::new();
        *N.get_or_init(|| std::env::var("ZRZUR_TEST_LOST_GPU").ok()?.parse().ok())
    }

    pub fn due() -> bool {
        static START: OnceLock<Instant> = OnceLock::new();
        wanted().is_some() && START.get_or_init(Instant::now).elapsed().as_secs() >= 12 && !LOST.swap(true, Ordering::Relaxed)
    }

    pub fn fails() -> bool {
        wanted().is_some_and(|n| REFUSED.fetch_add(1, Ordering::Relaxed) < n)
    }
}
