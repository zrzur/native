//! The app's own pictures, from the web client (Hugeicons drawings with the
//! web's outline weight, the brand mark, the default avatars, the title bar
//! mark), served under `frame/...` next to gpui-kit's icons.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

const FILES: &[(&str, &[u8])] = &[
    ("frame/avatars/avatar-01-raspberry.svg", include_bytes!("../assets/frame/avatars/avatar-01-raspberry.svg")),
    ("frame/avatars/avatar-02-cherry.svg", include_bytes!("../assets/frame/avatars/avatar-02-cherry.svg")),
    ("frame/avatars/avatar-03-coral.svg", include_bytes!("../assets/frame/avatars/avatar-03-coral.svg")),
    ("frame/avatars/avatar-04-tangerine.svg", include_bytes!("../assets/frame/avatars/avatar-04-tangerine.svg")),
    ("frame/avatars/avatar-05-amber.svg", include_bytes!("../assets/frame/avatars/avatar-05-amber.svg")),
    ("frame/avatars/avatar-06-lemon.svg", include_bytes!("../assets/frame/avatars/avatar-06-lemon.svg")),
    ("frame/avatars/avatar-07-lime.svg", include_bytes!("../assets/frame/avatars/avatar-07-lime.svg")),
    ("frame/avatars/avatar-08-leaf.svg", include_bytes!("../assets/frame/avatars/avatar-08-leaf.svg")),
    ("frame/avatars/avatar-09-mint.svg", include_bytes!("../assets/frame/avatars/avatar-09-mint.svg")),
    ("frame/avatars/avatar-10-teal.svg", include_bytes!("../assets/frame/avatars/avatar-10-teal.svg")),
    ("frame/avatars/avatar-11-cyan.svg", include_bytes!("../assets/frame/avatars/avatar-11-cyan.svg")),
    ("frame/avatars/avatar-12-ocean.svg", include_bytes!("../assets/frame/avatars/avatar-12-ocean.svg")),
    ("frame/avatars/avatar-13-royal.svg", include_bytes!("../assets/frame/avatars/avatar-13-royal.svg")),
    ("frame/avatars/avatar-14-indigo.svg", include_bytes!("../assets/frame/avatars/avatar-14-indigo.svg")),
    ("frame/avatars/avatar-15-violet.svg", include_bytes!("../assets/frame/avatars/avatar-15-violet.svg")),
    ("frame/avatars/avatar-16-lavender.svg", include_bytes!("../assets/frame/avatars/avatar-16-lavender.svg")),
    ("frame/avatars/avatar-17-rose.svg", include_bytes!("../assets/frame/avatars/avatar-17-rose.svg")),
    ("frame/avatars/avatar-18-berry.svg", include_bytes!("../assets/frame/avatars/avatar-18-berry.svg")),
    ("frame/avatars/avatar-19-slate.svg", include_bytes!("../assets/frame/avatars/avatar-19-slate.svg")),
    ("frame/avatars/avatar-20-midnight.svg", include_bytes!("../assets/frame/avatars/avatar-20-midnight.svg")),
    ("frame/icons/at.svg", include_bytes!("../assets/frame/icons/at.svg")),
    ("frame/icons/caret-down.svg", include_bytes!("../assets/frame/icons/caret-down.svg")),
    ("frame/icons/caret-up.svg", include_bytes!("../assets/frame/icons/caret-up.svg")),
    ("frame/icons/compass.svg", include_bytes!("../assets/frame/icons/compass.svg")),
    ("frame/icons/calendar.svg", include_bytes!("../assets/frame/icons/calendar.svg")),
    ("frame/folder-open.svg", include_bytes!("../assets/frame/folder-open.svg")),
    ("frame/icons/caret-right.svg", include_bytes!("../assets/frame/icons/caret-right.svg")),
    ("frame/icons/caret-left.svg", include_bytes!("../assets/frame/icons/caret-left.svg")),
    ("frame/icons/medal.svg", include_bytes!("../assets/frame/icons/medal.svg")),
    ("frame/icons/code.svg", include_bytes!("../assets/frame/icons/code.svg")),
    ("frame/icons/eye.svg", include_bytes!("../assets/frame/icons/eye.svg")),
    ("frame/icons/globe.svg", include_bytes!("../assets/frame/icons/globe.svg")),
    ("frame/icons/trophy.svg", include_bytes!("../assets/frame/icons/trophy.svg")),
    ("frame/icons/upload-simple.svg", include_bytes!("../assets/frame/icons/upload-simple.svg")),
    ("frame/icons/gear-six.svg", include_bytes!("../assets/frame/icons/gear-six.svg")),
    ("frame/icons/hash.svg", include_bytes!("../assets/frame/icons/hash.svg")),
    ("frame/icons/headphones-slash.svg", include_bytes!("../assets/frame/icons/headphones-slash.svg")),
    ("frame/icons/headphones.svg", include_bytes!("../assets/frame/icons/headphones.svg")),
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
    ("frame/icons/plus.svg", include_bytes!("../assets/frame/icons/plus.svg")),
    ("frame/icons/speaker-high.svg", include_bytes!("../assets/frame/icons/speaker-high.svg")),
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
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = FILES.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        gpui_kit_assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut list: Vec<SharedString> =
            FILES.iter().filter(|(p, _)| p.starts_with(path)).map(|(p, _)| SharedString::from(*p)).collect();
        list.extend(gpui_kit_assets::AllAssets.list(path)?);
        Ok(list)
    }
}
