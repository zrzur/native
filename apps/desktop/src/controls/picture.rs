//! The call's own icons as pictures for the system's buttons.

/// One icon in one colour, `side` pixels square, as PNG
pub fn png(name: &str, colour: &str, side: u32) -> Option<Vec<u8>> {
    use gpui::AssetSource as _;
    use image::ImageEncoder as _;
    let svg = crate::assets::Assets
        .load(&format!("frame/icons/{name}.svg"))
        .ok()??;
    let svg = std::str::from_utf8(&svg)
        .ok()?
        .replace("currentColor", colour);
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default()).ok()?;
    let mut map = resvg::tiny_skia::Pixmap::new(side, side)?;
    let k = side as f32 / tree.size().width();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(k, k),
        &mut map.as_mut(),
    );
    let rgba: Vec<u8> = map
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgba, side, side, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// Does the button say that something is off or running (shown in red)?
pub struct Look {
    pub icon: &'static str,
    pub red: bool,
    pub text: String,
}

pub fn look(action: super::Action, now: super::Now) -> Look {
    use super::Action;
    let (icon, red, text) = match action {
        Action::Mute if now.muted => ("call-mic-off", true, "Unmute"),
        Action::Mute => ("call-mic", false, "Mute"),
        Action::Deafen if now.deafened => ("call-headphones-off", true, "Undeafen"),
        Action::Deafen => ("call-headphones", false, "Deafen"),
        Action::Camera if now.camera => ("call-camera", false, "Stop camera"),
        Action::Camera => ("call-camera-off", false, "Start camera"),
        Action::Share if now.sharing => ("call-share", true, "Stop sharing"),
        Action::Share => ("call-share", false, "Share your screen"),
        _ => ("call-end", true, "Leave the call"),
    };
    Look {
        icon,
        red,
        text: zrzur_i18n::t(text).into_owned(),
    }
}

/// In the order of the call's own bar
pub const ORDER: [super::Action; 5] = [
    super::Action::Mute,
    super::Action::Deafen,
    super::Action::Camera,
    super::Action::Share,
    super::Action::Leave,
];

#[cfg(test)]
mod tests {
    use super::super::Now;
    use super::*;

    #[test]
    fn every_button_has_its_picture() {
        for bits in 0..16u8 {
            let now = Now {
                signed_in: true,
                in_call: true,
                muted: bits & 1 > 0,
                deafened: bits & 2 > 0,
                camera: bits & 4 > 0,
                sharing: bits & 8 > 0,
            };
            for action in ORDER {
                let l = look(action, now);
                assert!(
                    png(l.icon, "#FFFFFF", 24).is_some_and(|p| p.len() > 100),
                    "{}",
                    l.icon
                );
                assert!(!l.text.is_empty());
            }
        }
    }
}
