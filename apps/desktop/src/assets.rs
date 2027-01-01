//! The app's own pictures, from the web client (Hugeicons drawings with the
//! web's outline weight, the brand mark, the default avatars, the title bar
//! mark), served under `frame/...` next to gpui-kit's icons.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

#[path = "assets_icons.rs"]
mod icons;

const FILES: &[(&str, &[u8])] = &[
    ("frame/avatars/official.webp", include_bytes!("../assets/frame/avatars/official.webp")),
    ("frame/avatars/avatar-01-raspberry.webp", include_bytes!("../assets/frame/avatars/avatar-01-raspberry.webp")),
    ("frame/avatars/avatar-02-cherry.webp", include_bytes!("../assets/frame/avatars/avatar-02-cherry.webp")),
    ("frame/avatars/avatar-03-coral.webp", include_bytes!("../assets/frame/avatars/avatar-03-coral.webp")),
    ("frame/avatars/avatar-04-tangerine.webp", include_bytes!("../assets/frame/avatars/avatar-04-tangerine.webp")),
    ("frame/avatars/avatar-05-amber.webp", include_bytes!("../assets/frame/avatars/avatar-05-amber.webp")),
    ("frame/avatars/avatar-06-lemon.webp", include_bytes!("../assets/frame/avatars/avatar-06-lemon.webp")),
    ("frame/avatars/avatar-07-lime.webp", include_bytes!("../assets/frame/avatars/avatar-07-lime.webp")),
    ("frame/avatars/avatar-08-leaf.webp", include_bytes!("../assets/frame/avatars/avatar-08-leaf.webp")),
    ("frame/avatars/avatar-09-mint.webp", include_bytes!("../assets/frame/avatars/avatar-09-mint.webp")),
    ("frame/avatars/avatar-10-teal.webp", include_bytes!("../assets/frame/avatars/avatar-10-teal.webp")),
    ("frame/avatars/avatar-11-cyan.webp", include_bytes!("../assets/frame/avatars/avatar-11-cyan.webp")),
    ("frame/avatars/avatar-12-ocean.webp", include_bytes!("../assets/frame/avatars/avatar-12-ocean.webp")),
    ("frame/avatars/avatar-13-royal.webp", include_bytes!("../assets/frame/avatars/avatar-13-royal.webp")),
    ("frame/avatars/avatar-14-indigo.webp", include_bytes!("../assets/frame/avatars/avatar-14-indigo.webp")),
    ("frame/avatars/avatar-15-violet.webp", include_bytes!("../assets/frame/avatars/avatar-15-violet.webp")),
    ("frame/avatars/avatar-16-lavender.webp", include_bytes!("../assets/frame/avatars/avatar-16-lavender.webp")),
    ("frame/avatars/avatar-17-rose.webp", include_bytes!("../assets/frame/avatars/avatar-17-rose.webp")),
    ("frame/avatars/avatar-18-berry.webp", include_bytes!("../assets/frame/avatars/avatar-18-berry.webp")),
    ("frame/avatars/avatar-19-slate.webp", include_bytes!("../assets/frame/avatars/avatar-19-slate.webp")),
    ("frame/avatars/avatar-20-midnight.webp", include_bytes!("../assets/frame/avatars/avatar-20-midnight.webp")),
    ("frame/icons/activities.svg", include_bytes!("../assets/frame/icons/activities.svg")),
    ("frame/icons/at.svg", include_bytes!("../assets/frame/icons/at.svg")),
    ("frame/icons/caret-down.svg", include_bytes!("../assets/frame/icons/caret-down.svg")),
    ("frame/icons/caret-up.svg", include_bytes!("../assets/frame/icons/caret-up.svg")),
    ("frame/icons/note-pencil.svg", include_bytes!("../assets/hugeicons/note-pencil.svg")),
    ("frame/icons/chat-circle.svg", include_bytes!("../assets/hugeicons/chat-circle.svg")),
    ("frame/icons/megaphone.svg", include_bytes!("../assets/hugeicons/megaphone.svg")),
    ("frame/icons/waveform.svg", include_bytes!("../assets/hugeicons/waveform.svg")),
    ("frame/icons/compass.svg", include_bytes!("../assets/frame/icons/compass.svg")),
    ("frame/icons/calendar.svg", include_bytes!("../assets/frame/icons/calendar.svg")),
    ("frame/folder-open.svg", include_bytes!("../assets/frame/folder-open.svg")),
    ("frame/icons/caret-right.svg", include_bytes!("../assets/frame/icons/caret-right.svg")),
    ("frame/icons/caret-left.svg", include_bytes!("../assets/frame/icons/caret-left.svg")),
    ("frame/icons/medal.svg", include_bytes!("../assets/frame/icons/medal.svg")),
    ("frame/icons/code.svg", include_bytes!("../assets/frame/icons/code.svg")),
    ("frame/icons/eye.svg", include_bytes!("../assets/frame/icons/eye.svg")),
    ("frame/icons/eye-slash.svg", include_bytes!("../assets/frame/icons/eye-slash.svg")),
    ("frame/icons/globe.svg", include_bytes!("../assets/frame/icons/globe.svg")),
    ("frame/icons/trophy.svg", include_bytes!("../assets/frame/icons/trophy.svg")),
    ("frame/icons/sign-in.svg", include_bytes!("../assets/frame/icons/sign-in.svg")),
    ("frame/icons/upload-simple.svg", include_bytes!("../assets/frame/icons/upload-simple.svg")),
    ("frame/icons/gear-six.svg", include_bytes!("../assets/frame/icons/gear-six.svg")),
    ("frame/icons/hash.svg", include_bytes!("../assets/frame/icons/hash.svg")),
    ("frame/icons/headphones-slash.svg", include_bytes!("../assets/frame/icons/headphones-slash.svg")),
    ("frame/icons/headphones.svg", include_bytes!("../assets/frame/icons/headphones.svg")),
    ("frame/icons/call-answer.svg", include_bytes!("../assets/hugeicons/call-answer.svg")),
    ("frame/icons/call-activities.svg", include_bytes!("../assets/hugeicons/call-activities.svg")),
    ("frame/icons/call-sound.svg", include_bytes!("../assets/hugeicons/call-sound.svg")),
    ("frame/icons/call-camera.svg", include_bytes!("../assets/hugeicons/call-camera.svg")),
    ("frame/icons/call-camera-off.svg", include_bytes!("../assets/hugeicons/call-camera-off.svg")),
    ("frame/icons/call-end.svg", include_bytes!("../assets/hugeicons/call-end.svg")),
    ("frame/icons/call-headphones.svg", include_bytes!("../assets/hugeicons/call-headphones.svg")),
    ("frame/icons/call-headphones-off.svg", include_bytes!("../assets/hugeicons/call-headphones-off.svg")),
    ("frame/icons/call-lock.svg", include_bytes!("../assets/hugeicons/call-lock.svg")),
    ("frame/icons/call-lock-open.svg", include_bytes!("../assets/hugeicons/call-lock-open.svg")),
    ("frame/icons/call-mic.svg", include_bytes!("../assets/hugeicons/call-mic.svg")),
    ("frame/icons/call-mic-off.svg", include_bytes!("../assets/hugeicons/call-mic-off.svg")),
    ("frame/icons/call-share.svg", include_bytes!("../assets/hugeicons/call-share.svg")),
    ("frame/icons/house.svg", include_bytes!("../assets/frame/icons/house.svg")),
    ("frame/icons/lock-simple-open.svg", include_bytes!("../assets/frame/icons/lock-simple-open.svg")),
    ("frame/icons/lock-simple.svg", include_bytes!("../assets/frame/icons/lock-simple.svg")),
    ("frame/icons/microphone-slash.svg", include_bytes!("../assets/frame/icons/microphone-slash.svg")),
    ("frame/icons/microphone.svg", include_bytes!("../assets/frame/icons/microphone.svg")),
    ("frame/icons/minus.svg", include_bytes!("../assets/frame/icons/minus.svg")),
    ("frame/icons/monitor-arrow-up.svg", include_bytes!("../assets/frame/icons/monitor-arrow-up.svg")),
    ("frame/icons/music-note.svg", include_bytes!("../assets/frame/icons/music-note.svg")),
    ("frame/icons/notebook.svg", include_bytes!("../assets/frame/icons/notebook.svg")),
    ("frame/icons/palette.svg", include_bytes!("../assets/frame/icons/palette.svg")),
    ("frame/icons/phone-disconnect-filled.svg", include_bytes!("../assets/frame/icons/phone-disconnect-filled.svg")),
    ("frame/icons/play.svg", include_bytes!("../assets/frame/icons/play.svg")),
    ("frame/icons/plus.svg", include_bytes!("../assets/frame/icons/plus.svg")),
    ("frame/icons/speaker-high.svg", include_bytes!("../assets/frame/icons/speaker-high.svg")),
    ("frame/icons/speaker-plus.svg", include_bytes!("../assets/frame/icons/speaker-plus.svg")), // (lane features) room maker
    ("frame/icons/square.svg", include_bytes!("../assets/frame/icons/square.svg")),
    ("frame/icons/user-plus.svg", include_bytes!("../assets/frame/icons/user-plus.svg")),
    ("frame/icons/users-three.svg", include_bytes!("../assets/frame/icons/users-three.svg")),
    ("frame/icons/users.svg", include_bytes!("../assets/frame/icons/users.svg")),
    ("frame/icons/video-camera-slash.svg", include_bytes!("../assets/frame/icons/video-camera-slash.svg")),
    ("frame/icons/video-camera.svg", include_bytes!("../assets/frame/icons/video-camera.svg")),
    ("frame/icons/warning-octagon.svg", include_bytes!("../assets/frame/icons/warning-octagon.svg")),
    ("frame/icons/window-restore.svg", include_bytes!("../assets/frame/icons/window-restore.svg")),
    ("frame/icons/x.svg", include_bytes!("../assets/frame/icons/x.svg")),
    ("frame/mark-white.svg", include_bytes!("../assets/frame/mark-white.svg")),
    ("frame/titlebar-mark.png", include_bytes!("../assets/frame/titlebar-mark.png")),
    // (lane motion) the Wings halo: `radial-gradient(circle, wings 26%, transparent 62%)` at 2x
    ("frame/fx/wings-halo.png", include_bytes!("../assets/frame/fx/wings-halo.png")),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = FILES.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        // (lane icons) a Lucide name drawn with the web's Hugeicons drawing
        if let Some(bytes) = icons::load(path) {
            return Ok(Some(Cow::Owned(bytes)));
        }
        // (lane icons) every icon the app and gpui-component ask for is the
        // web's drawing now (assets_icons.rs), so the Lucide catalogue
        // (~1830 SVGs, ~0.75 MB in the release exe) is no longer embedded
        if path.starts_with("icons/") {
            log::debug!("icon without a web drawing: {path} (add it to assets_icons.rs)");
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let list: Vec<SharedString> =
            FILES.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)).collect();
        Ok(list)
    }
}
