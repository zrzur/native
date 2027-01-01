//! Windows' own idea of a call (`VoipCallCoordinator`): Windows 11 then shows
//! its microphone beside the clock, Win+Alt+K mutes in every program, and the
//! mute and hang-up keys of a headset arrive here. Windows is told that a
//! call runs and whether you are muted; never who is in it.
//!
//! On a thread of its own, started with the first call: these calls can take
//! their time, and the app does not wait for them.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, OnceLock};

use windows::ApplicationModel::Calls::{
    CallStateChangeEventArgs, MuteChangeEventArgs, VoipCallCoordinator, VoipPhoneCall,
    VoipPhoneCallMedia,
};
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::h;

use super::{Action, Now, Presses, To};

static PRESSES: OnceLock<Presses> = OnceLock::new();
static THREAD: Mutex<Option<Sender<Now>>> = Mutex::new(None);

pub fn start(presses: Presses) {
    let _ = PRESSES.set(presses);
}

pub fn show(now: Now) {
    let mut thread = THREAD.lock().unwrap_or_else(|e| e.into_inner());
    if thread.is_none() {
        let Some(presses) = PRESSES.get().filter(|_| now.in_call).cloned() else {
            return;
        };
        let (tx, rx) = channel();
        if std::thread::Builder::new()
            .name("system-call".into())
            .spawn(move || run(rx, presses))
            .is_err()
        {
            return;
        }
        *thread = Some(tx);
    }
    if let Some(tx) = thread.as_ref() {
        // a thread that ended (no such service here) stays ended
        let _ = tx.send(now);
    }
}

fn run(rx: Receiver<Now>, presses: Presses) {
    if let Err(e) = follow(rx, presses) {
        log::info!("controls: Windows' call mute is not available: {e}");
    }
}

fn follow(rx: Receiver<Now>, presses: Presses) -> windows::core::Result<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let system = VoipCallCoordinator::GetDefault()?;
    let to = presses.clone();
    let token = system.MuteStateChanged(&TypedEventHandler::<
        VoipCallCoordinator,
        MuteChangeEventArgs,
    >::new(move |_, args| {
        if let Some(args) = args.as_ref() {
            let _ = to.unbounded_send((Action::Mute, if args.Muted()? { To::On } else { To::Off }));
        }
        Ok(())
    }))?;
    let mut call: Option<VoipPhoneCall> = None;
    let mut muted = None;
    while let Ok(now) = rx.recv() {
        if !now.in_call {
            if let Some(call) = call.take() {
                let _ = call.NotifyCallEnded();
            }
            muted = None;
            continue;
        }
        if call.is_none() {
            let new = system.RequestNewOutgoingCall(
                h!("zrzur-call"),
                h!("Zrzur"),
                h!("Zrzur"),
                VoipPhoneCallMedia::Audio,
            )?;
            let to = presses.clone();
            new.EndRequested(
                &TypedEventHandler::<VoipPhoneCall, CallStateChangeEventArgs>::new(move |_, _| {
                    let _ = to.unbounded_send((Action::Leave, To::Toggle));
                    Ok(())
                }),
            )?;
            new.NotifyCallActive()?;
            call = Some(new);
        }
        if muted != Some(now.muted) {
            muted = Some(now.muted);
            if now.muted {
                system.NotifyMuted()?
            } else {
                system.NotifyUnmuted()?
            };
        }
    }
    if let Some(call) = call {
        let _ = call.NotifyCallEnded();
    }
    system.RemoveMuteStateChanged(token)
}
