//! macOS: the camera through AVFoundation, part of the system. The session
//! hands NV12 frames to a queue of its own; each is copied once and goes on
//! from the camera's thread, as on Windows ([`super::Sink`]). Type-checked
//! only: not yet run on a Mac.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use super::Door;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::*;
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::*;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSObject, NSObjectProtocol, NSString};

use super::Sink;
use crate::video::Videos;

/// One frame: the Y rows, then the UV rows, `stride` bytes each
struct Frame {
    data: Vec<u8>,
    width: u32,
    height: u32,
    stride: u32,
}

struct Ivars {
    tx: SyncSender<Frame>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "ZrzurCameraFrames"]
    #[ivars = Ivars]
    struct Frames;

    unsafe impl NSObjectProtocol for Frames {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Frames {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn frame(
            &self,
            _output: &AVCaptureOutput,
            buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            if let Some(frame) = copy(buffer) {
                // the thread still at the last frame: this one is left out
                let _ = self.ivars().tx.try_send(frame);
            }
        }
    }
);

impl Frames {
    fn new(tx: SyncSender<Frame>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { tx });
        unsafe { msg_send![super(this), init] }
    }
}

fn copy(buffer: &CMSampleBuffer) -> Option<Frame> {
    let image = unsafe { buffer.image_buffer() }?;
    if CVPixelBufferGetPlaneCount(&image) != 2 {
        return None;
    }
    if unsafe { CVPixelBufferLockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly) } != 0 {
        return None;
    }
    let (w, h) = (
        CVPixelBufferGetWidth(&image) & !1,
        CVPixelBufferGetHeight(&image) & !1,
    );
    let mut data = Vec::with_capacity(w * h * 3 / 2);
    // the planes' rows may end in padding of their own: only the picture is kept
    for (plane, rows) in [(0, h), (1, h / 2)] {
        let base = CVPixelBufferGetBaseAddressOfPlane(&image, plane) as *const u8;
        let stride = CVPixelBufferGetBytesPerRowOfPlane(&image, plane);
        if base.is_null() || stride < w || CVPixelBufferGetHeightOfPlane(&image, plane) < rows {
            data.clear();
            break;
        }
        for y in 0..rows {
            // SAFETY: the buffer is locked, and the row lies in its plane (checked above)
            data.extend_from_slice(unsafe { std::slice::from_raw_parts(base.add(y * stride), w) });
        }
    }
    unsafe { CVPixelBufferUnlockBaseAddress(&image, CVPixelBufferLockFlags::ReadOnly) };
    (!data.is_empty()).then_some(Frame {
        data,
        width: w as u32,
        height: h as u32,
        stride: w as u32,
    })
}

/// Built in and plugged in, also an iPhone near by
fn list() -> Vec<Retained<AVCaptureDevice>> {
    unsafe {
        #[allow(deprecated)] // the new name (…External) is macOS 14 and later
        let kinds = NSArray::from_slice(&[
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
            AVCaptureDeviceTypeExternalUnknown,
        ]);
        AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &kinds,
            AVMediaTypeVideo,
            AVCaptureDevicePosition::Unspecified,
        )
        .devices()
        .to_vec()
    }
}

pub fn devices() -> Vec<String> {
    objc2::rc::autoreleasepool(|_| {
        list()
            .iter()
            .map(|d| unsafe { d.localizedName() }.to_string())
            .collect()
    })
}

/// May Zrzur use the camera? The first time the system asks the person:
/// this waits for the answer (two minutes at most), so call it off the UI
/// thread and before the camera's own time limit starts.
pub fn allowed() -> bool {
    let Some(video) = (unsafe { AVMediaTypeVideo }) else {
        return false;
    };
    match unsafe { AVCaptureDevice::authorizationStatusForMediaType(video) } {
        AVAuthorizationStatus::Authorized => true,
        AVAuthorizationStatus::NotDetermined => {
            let (tx, rx) = sync_channel::<bool>(1);
            let answer = block2::RcBlock::new(move |yes: Bool| {
                let _ = tx.try_send(yes.as_bool());
            });
            unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &answer) };
            rx.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
        }
        _ => false,
    }
}

/// The running session; dropping it lets the camera go
struct Running {
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    device: Retained<AVCaptureDevice>,
    // the output keeps no hold on its delegate
    _frames: Retained<Frames>,
}

impl Drop for Running {
    fn drop(&mut self) {
        unsafe {
            self.output.setSampleBufferDelegate_queue(None, None);
            self.session.stopRunning();
        }
    }
}

fn open(name: &str) -> Result<(Running, Receiver<Frame>), String> {
    let cameras = list();
    let device = cameras
        .iter()
        .find(|d| !name.is_empty() && unsafe { d.localizedName() }.to_string() == name)
        .or(cameras.first())
        .cloned()
        .ok_or("No camera found.")?;
    unsafe {
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
            .map_err(|e| e.localizedDescription().to_string())?;
        let session = AVCaptureSession::new();
        let output = AVCaptureVideoDataOutput::new();
        if !session.canAddInput(&input) || !session.canAddOutput(&output) {
            return Err("Camera unavailable".into());
        }
        session.beginConfiguration();
        session.addInput(&input);
        if session.canSetSessionPreset(AVCaptureSessionPreset1280x720) {
            session.setSessionPreset(AVCaptureSessionPreset1280x720);
        }
        let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
        // CFString and NSString are the same object to the system
        let key: &NSString = &*(kCVPixelBufferPixelFormatTypeKey
            as *const objc2_core_foundation::CFString)
            .cast::<NSString>();
        let value: &AnyObject = &format;
        output.setVideoSettings(Some(&NSDictionary::from_slices(&[key], &[value])));
        output.setAlwaysDiscardsLateVideoFrames(true);
        let (tx, rx) = sync_channel::<Frame>(1);
        let frames = Frames::new(tx);
        let queue = DispatchQueue::new("cc.zrzur.camera", None);
        output
            .setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*frames)), Some(&queue));
        session.addOutput(&output);
        session.commitConfiguration();
        session.startRunning();
        Ok((
            Running {
                session,
                output,
                device,
                _frames: frames,
            },
            rx,
        ))
    }
}

/// Frames into `source` until `stop`, or until the camera goes away.
/// `ready` hears once whether pictures come.
pub fn run(
    device: &str,
    source: &Door,
    stop: &AtomicBool,
    preview: Option<(Arc<Videos>, String)>,
    ready: std::sync::mpsc::Sender<Result<(), String>>,
) {
    let (running, rx) = match objc2::rc::autoreleasepool(|_| open(device)) {
        Ok(opened) => opened,
        Err(why) => {
            let _ = ready.send(Err(why));
            return;
        }
    };
    let mut sink = Sink {
        source,
        preview,
        started: Instant::now(),
        count: 0,
    };
    let mut first = true;
    let mut last = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(f) => {
                if std::mem::take(&mut first) {
                    let _ = ready.send(Ok(()));
                }
                last = Instant::now();
                sink.send(&f.data, f.width, f.height, f.stride);
            }
            Err(RecvTimeoutError::Timeout) => {
                if !unsafe { running.device.isConnected() }
                    || last.elapsed() > Duration::from_secs(8)
                {
                    if first {
                        let _ = ready.send(Err("Camera unavailable".into()));
                    }
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    stop.store(true, Ordering::Relaxed);
}
