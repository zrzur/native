//! "Share audio": what plays on the computer, sent with a screen share as
//! its sound (LiveKit's `screen_share_audio` source, which the web and this
//! app play with the stream and mute with its sound button).
//!
//! Windows only: WASAPI process loopback, everything the computer plays
//! except this app itself, so the people in the call never hear their own
//! voices back (the web's `suppressLocalAudioPlayback` / Discord's way).
//! 48 kHz stereo, 10 ms frames.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use livekit::options::{AudioEncoding, TrackPublishOptions};
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use tokio::sync::mpsc;

const RATE: u32 = 48_000;
const CHANNELS: u32 = 2;
/// One 10 ms frame, both channels
const FRAME: usize = (RATE / 100 * CHANNELS) as usize;

/// The computer's sound in the call; dropping or [`SystemAudio::end`]
/// stops it
pub struct SystemAudio {
    stop: Arc<AtomicBool>,
    sid: TrackSid,
    feeder: tokio::task::JoinHandle<()>,
}

impl SystemAudio {
    pub async fn end(self, room: &Room) {
        self.stop.store(true, Ordering::Relaxed);
        self.feeder.abort();
        let _ = room.local_participant().unpublish_track(&self.sid).await;
    }
}

impl Drop for SystemAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.feeder.abort();
    }
}

/// Is "Share audio" possible here?
pub fn supported() -> bool {
    cfg!(windows)
}

/// What is heard
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hear {
    /// everything the computer plays but this app: the call's voices never go back
    AllButUs,
    /// one process and the ones it started, nothing else
    Only(u32),
}

/// What goes with a shared window: its app alone, so a call, music or a
/// message sound beside it stays private. Everything but us when the app
/// can't be told, or when Zrzur itself belongs to it (Zrzur's own window, or
/// the Explorer or terminal that started it): the call's voices would go back.
pub fn of_window(id: u64) -> Hear {
    #[cfg(windows)]
    {
        static LAST: std::sync::Mutex<Option<(u64, Hear)>> = std::sync::Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((of, hear)) = *last
            && of == id
        {
            return hear;
        }
        let hear = match owner::process(id) {
            Some(pid) => choose(pid, &owner::family()),
            None => Hear::AllButUs,
        };
        *last = Some((id, hear));
        hear
    }
    #[cfg(not(windows))]
    {
        let _ = id;
        Hear::AllButUs
    }
}

/// `family`: this process, the one that started it, and so on
#[cfg_attr(not(windows), allow(dead_code))]
fn choose(pid: u32, family: &[u32]) -> Hear {
    if pid == 0 || family.contains(&pid) {
        Hear::AllButUs
    } else {
        Hear::Only(pid)
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn line(of: u32, parent: impl Fn(u32) -> Option<u32>) -> Vec<u32> {
    let mut out = vec![of];
    while let Some(p) = parent(*out.last().unwrap_or(&0)) {
        // Windows gives numbers again: a circle ends here
        if p == 0 || out.contains(&p) {
            break;
        }
        out.push(p);
    }
    out
}

/// Whose a window is
#[cfg(windows)]
mod owner {
    use std::collections::HashMap;
    use std::ffi::c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn EnumChildWindows(
            hwnd: *mut c_void,
            each: unsafe extern "system" fn(*mut c_void, isize) -> i32,
            with: isize,
        ) -> i32;
        fn GetClassNameW(hwnd: *mut c_void, name: *mut u16, len: i32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
        fn Process32FirstW(snap: *mut c_void, entry: *mut Entry) -> i32;
        fn Process32NextW(snap: *mut c_void, entry: *mut Entry) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// PROCESSENTRY32W
    #[repr(C)]
    struct Entry {
        size: u32,
        usage: u32,
        pid: u32,
        heap: usize,
        module: u32,
        threads: u32,
        parent: u32,
        priority: i32,
        flags: u32,
        name: [u16; 260],
    }

    fn pid_of(hwnd: *mut c_void) -> u32 {
        let mut pid = 0;
        // SAFETY: a window that is gone gives 0
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        pid
    }

    /// The process a window sounds from
    pub fn process(id: u64) -> Option<u32> {
        let hwnd = id as usize as *mut c_void;
        let frame = pid_of(hwnd);
        if frame == 0 {
            return None;
        }
        let mut name = [0u16; 64];
        // SAFETY: the length is the buffer's
        let len =
            unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) }.max(0) as usize;
        if String::from_utf16_lossy(&name[..len]) != "ApplicationFrameWindow" {
            return Some(frame);
        }
        // a Store app: Windows' own frame, and the app in a window inside it
        unsafe extern "system" fn each(child: *mut c_void, with: isize) -> i32 {
            // SAFETY: `with` is the pair below, alive for the whole call
            let found = unsafe { &mut *(with as *mut (u32, u32)) };
            let pid = pid_of(child);
            if pid != 0 && pid != found.0 {
                found.1 = pid;
                return 0;
            }
            1
        }
        let mut found = (frame, 0u32);
        // SAFETY: calls `each` only before it comes back
        unsafe { EnumChildWindows(hwnd, each, &mut found as *mut (u32, u32) as isize) };
        // minimised or not ready: the app can't be told
        (found.1 != 0).then_some(found.1)
    }

    /// This process and all it comes from
    pub fn family() -> Vec<u32> {
        let mut parents = HashMap::new();
        // SAFETY: the entry's size is told, the list is closed
        unsafe {
            let snap = CreateToolhelp32Snapshot(2, 0);
            if snap as isize != -1 {
                let mut e: Entry = std::mem::zeroed();
                e.size = std::mem::size_of::<Entry>() as u32;
                let mut more = Process32FirstW(snap, &mut e);
                while more != 0 {
                    parents.insert(e.pid, e.parent);
                    more = Process32NextW(snap, &mut e);
                }
                CloseHandle(snap);
            }
        }
        super::line(std::process::id(), |p| parents.get(&p).copied())
    }
}

/// Start sending the computer's sound in `room`. Run on the call's runtime.
pub async fn start(room: &Room, hear: Hear) -> anyhow::Result<SystemAudio> {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, mut rx) = mpsc::channel::<Vec<i16>>(50);
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    {
        let stop = stop.clone();
        std::thread::Builder::new()
            .name("zrzur-share-audio".into())
            .spawn(move || capture(hear, stop, tx, ready_tx))?;
    }
    match tokio::task::spawn_blocking(move || ready_rx.recv_timeout(Duration::from_secs(5))).await?
    {
        Ok(Ok(())) => {}
        Ok(Err(why)) => anyhow::bail!(why),
        Err(_) => {
            stop.store(true, Ordering::Relaxed);
            anyhow::bail!("The computer's sound didn't start in time.");
        }
    }
    let options = AudioSourceOptions {
        echo_cancellation: false,
        noise_suppression: false,
        auto_gain_control: false,
    };
    let source = NativeAudioSource::new(options, RATE, CHANNELS, 100);
    let track = LocalAudioTrack::create_audio_track(
        "screen_share_audio",
        RtcAudioSource::Native(source.clone()),
    );
    // nothing goes out before the encryption is known to be there
    let open = Arc::new(AtomicBool::new(false));
    let may = open.clone();
    let feeder = tokio::spawn(async move {
        #[cfg(debug_assertions)]
        let (mut loudest, mut frames) = (0u16, 0u32);
        while let Some(samples) = rx.recv().await {
            // development builds: how loud what goes out was, each 2 s
            #[cfg(debug_assertions)]
            {
                loudest = samples.iter().fold(loudest, |l, s| l.max(s.unsigned_abs()));
                frames += 1;
                if frames == 200 {
                    log::info!("share audio ({hear:?}): peak {loudest}");
                    (loudest, frames) = (0, 0);
                }
            }
            if !may.load(Ordering::Acquire) {
                continue;
            }
            let frame = AudioFrame {
                data: samples.into(),
                sample_rate: RATE,
                num_channels: CHANNELS,
                samples_per_channel: RATE / 100,
            };
            if let Err(e) = source.capture_frame(&frame).await {
                log::debug!("share audio: {e}");
            }
        }
    });
    let publish = TrackPublishOptions {
        source: TrackSource::ScreenshareAudio,
        dtx: false,
        red: false,
        // music and games: room for stereo
        audio_encoding: Some(AudioEncoding {
            max_bitrate: 128_000,
        }),
        ..Default::default()
    };
    match room
        .local_participant()
        .publish_track(LocalTrack::Audio(track), publish)
        .await
    {
        // never in the clear in an encrypted call
        Ok(p)
            if room.e2ee_manager().enabled()
                && p.encryption_type() == livekit::e2ee::EncryptionType::None =>
        {
            stop.store(true, Ordering::Relaxed);
            feeder.abort();
            let _ = room.local_participant().unpublish_track(&p.sid()).await;
            anyhow::bail!("This sound could not be encrypted")
        }
        Ok(p) => {
            open.store(true, Ordering::Release);
            Ok(SystemAudio {
                stop,
                sid: p.sid(),
                feeder,
            })
        }
        Err(e) => {
            stop.store(true, Ordering::Relaxed);
            feeder.abort();
            anyhow::bail!("The call doesn't allow sharing the computer's sound here ({e}).")
        }
    }
}

#[cfg(not(windows))]
fn capture(
    _hear: Hear,
    _stop: Arc<AtomicBool>,
    _tx: mpsc::Sender<Vec<i16>>,
    ready: std::sync::mpsc::SyncSender<Result<(), String>>,
) {
    let _ = ready.send(Err(
        "Sharing the computer's sound works on Windows only.".into()
    ));
}

#[cfg(windows)]
fn capture(
    hear: Hear,
    stop: Arc<AtomicBool>,
    tx: mpsc::Sender<Vec<i16>>,
    ready: std::sync::mpsc::SyncSender<Result<(), String>>,
) {
    match win::open(hear) {
        Ok(stream) => {
            let _ = ready.send(Ok(()));
            win::run(stream, &stop, &tx);
        }
        Err(e) => {
            log::warn!("share audio: {e}");
            let _ = ready.send(Err(format!("The computer's sound can't be shared ({e}).")));
        }
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::Win32::Foundation::{CloseHandle, E_FAIL, HANDLE};
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{BLOB, COINIT_MULTITHREADED, CoInitializeEx};
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::System::Variant::VT_BLOB;
    use windows::core::{HRESULT, IUnknown, Interface, Ref, implement};

    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Done(std::sync::mpsc::SyncSender<()>);

    impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
        fn ActivateCompleted(
            &self,
            _op: Ref<IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let _ = self.0.try_send(());
            Ok(())
        }
    }

    pub struct Stream {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        event: HANDLE,
    }

    /// The process the system is told, and whether it is the one left out
    pub fn target(hear: Hear) -> (u32, PROCESS_LOOPBACK_MODE) {
        match hear {
            Hear::AllButUs => (
                std::process::id(),
                PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            ),
            Hear::Only(pid) => (pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
        }
    }

    /// The loopback of what is to be heard, 48 kHz 16-bit stereo
    pub fn open(hear: Hear) -> windows::core::Result<Stream> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let (target, mode) = target(hear);
            let params = AUDIOCLIENT_ACTIVATION_PARAMS {
                ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
                Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                    ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                        TargetProcessId: target,
                        ProcessLoopbackMode: mode,
                    },
                },
            };
            // the blob points at `params`: never cleared as a PROPVARIANT
            let mut pv = std::mem::ManuallyDrop::new(PROPVARIANT::default());
            {
                let inner = &mut *pv.Anonymous.Anonymous;
                inner.vt = VT_BLOB;
                inner.Anonymous.blob = BLOB {
                    cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                    pBlobData: &params as *const _ as *mut u8,
                };
            }
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            let handler: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
            let op = ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&*pv as *const PROPVARIANT),
                &handler,
            )?;
            if rx.recv_timeout(Duration::from_secs(5)).is_err() {
                return Err(E_FAIL.into());
            }
            let mut hr = HRESULT(0);
            let mut unknown: Option<IUnknown> = None;
            op.GetActivateResult(&mut hr, &mut unknown)?;
            hr.ok()?;
            let client: IAudioClient = unknown
                .ok_or_else(|| windows::core::Error::from(E_FAIL))?
                .cast()?;
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: CHANNELS as u16,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * CHANNELS * 2,
                nBlockAlign: (CHANNELS * 2) as u16,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                200_000,
                0,
                &format,
                None,
            )?;
            let event = CreateEventW(None, false, false, windows::core::PCWSTR::null())?;
            client.SetEventHandle(event)?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Stream {
                client,
                capture,
                event,
            })
        }
    }

    pub fn run(stream: Stream, stop: &AtomicBool, tx: &mpsc::Sender<Vec<i16>>) {
        let mut pending: Vec<i16> = Vec::with_capacity(FRAME * 4);
        while !stop.load(Ordering::Relaxed) {
            unsafe {
                WaitForSingleObject(stream.event, 100);
                loop {
                    let Ok(n) = stream.capture.GetNextPacketSize() else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    let mut data = std::ptr::null_mut();
                    let (mut frames, mut flags) = (0u32, 0u32);
                    if stream
                        .capture
                        .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                        .is_err()
                    {
                        break;
                    }
                    let count = frames as usize * CHANNELS as usize;
                    if flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data.is_null() {
                        pending.extend(std::iter::repeat_n(0i16, count));
                    } else {
                        pending.extend_from_slice(std::slice::from_raw_parts(
                            data as *const i16,
                            count,
                        ));
                    }
                    let _ = stream.capture.ReleaseBuffer(frames);
                }
            }
            while pending.len() >= FRAME {
                let frame: Vec<i16> = pending.drain(..FRAME).collect();
                // a full queue drops the frame: never fall behind the call
                let _ = tx.try_send(frame);
            }
        }
        unsafe {
            let _ = stream.client.Stop();
            let _ = CloseHandle(stream.event);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows::Win32::Media::Audio::*;

    #[test]
    fn an_activity_sends_its_own_sound_only() {
        assert_eq!(
            win::target(Hear::AllButUs),
            (
                std::process::id(),
                PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE
            )
        );
        assert_eq!(
            win::target(Hear::Only(7)),
            (7, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE)
        );
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    #[test]
    fn an_app_that_started_us_is_never_heard_alone() {
        // terminal 7 started Explorer's child 5, which started us (3)
        let family = line(3, |p| match p {
            3 => Some(5),
            5 => Some(7),
            // its number was given again to one of ours
            7 => Some(3),
            _ => None,
        });
        assert_eq!(family, [3, 5, 7]);
        assert_eq!(choose(5, &family), Hear::AllButUs);
        assert_eq!(choose(3, &family), Hear::AllButUs);
        assert_eq!(choose(0, &family), Hear::AllButUs);
        assert_eq!(choose(9, &family), Hear::Only(9));
    }

    #[cfg(windows)]
    #[test]
    fn our_own_line_starts_with_us() {
        let family = owner::family();
        assert_eq!(family[0], std::process::id());
        assert!(family.len() > 1, "cargo started this test");
        assert_eq!(owner::process(0), None);
        assert_eq!(of_window(0), Hear::AllButUs);
    }
}
