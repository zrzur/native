//! (lane setx) Voice & Video → Camera (`camera`), ported from the web's
//! `settings/user/voice/CameraTestOptions.tsx` (the camera choice and "Check
//! your camera" with a live preview) and `CameraBackgroundOptions.tsx` (the
//! background tiles).
//!
//! Native backend: the preview is the real native camera
//! (`zrzur_voice::camera::test`, Media Foundation, the same reader a call
//! uses), shown here and never sent. The camera list is
//! `zrzur_voice::camera::devices`; the call's camera button opens the
//! chosen one (`voice::toggle_camera`). Background blur / pictures have no native backend (no
//! segmentation in the native camera path): the choice is kept, the tiles
//! other than "Off" are shown disabled.

use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
#[allow(unused_imports)]
use crate::ui::side::Side as _;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Context, Entity, Image, ImageFormat, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, RenderImage, SharedString, StatefulInteractiveElement, Styled,
    StyledImage as _, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;
use zrzur_voice::{VideoSource, Videos};

use super::parts::{self, Variant, card_border, row, row_button, section, select};
use super::setx_kit::start;
use super::voice_prefs;
use crate::state::AppState;
use crate::ui::colors;

const PREVIEW_KEY: &str = "settings-camera-test";

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Off,
    Starting,
    On,
    Failed,
}

pub struct CameraPage {
    devices: Vec<String>,
    status: Status,
    test: Option<zrzur_voice::camera::CameraTest>,
    videos: Arc<Videos>,
    frame: Option<Arc<RenderImage>>,
    serial: u64,
    size: Option<(u32, u32)>,
}

/// The built-in scenes' picker pictures: 320 × 180 WebP drawn once from the
/// web's SVGs (an SVG picture costs GPUI 2× its 1280 × 720 size).
const BUILT_IN: [(&str, &[u8]); 4] = [
    (
        "dusk",
        include_bytes!("../../../assets/camera-backgrounds/dusk-thumb.webp"),
    ),
    (
        "raspberry",
        include_bytes!("../../../assets/camera-backgrounds/raspberry-thumb.webp"),
    ),
    (
        "aurora",
        include_bytes!("../../../assets/camera-backgrounds/aurora-thumb.webp"),
    ),
    (
        "studio",
        include_bytes!("../../../assets/camera-backgrounds/studio-thumb.webp"),
    ),
];

impl CameraPage {
    pub fn new(_state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_executor()
                .spawn(async { zrzur_voice::camera::devices() })
                .await;
            let _ = this.update(cx, |p, cx| {
                p.devices = list;
                cx.notify();
            });
        })
        .detach();
        cx.on_release(|p: &mut Self, cx| {
            p.test = None;
            if let Some(f) = p.frame.take() {
                cx.drop_image(f, None);
            }
        })
        .detach();
        Self {
            devices: vec![],
            status: Status::Off,
            test: None,
            videos: Videos::new(),
            frame: None,
            serial: 0,
            size: None,
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.status = Status::Starting;
        let device = voice_prefs::get().preferred_video_device;
        let videos = self.videos.clone();
        cx.spawn(async move |this, cx| {
            let started =
                cx.background_executor()
                    .spawn(async move {
                        zrzur_voice::camera::test(&device, videos, PREVIEW_KEY.to_owned())
                    })
                    .await;
            let _ = this.update(cx, |p, cx| {
                match started {
                    Ok(test) if p.status == Status::Starting => {
                        p.test = Some(test);
                        p.status = Status::On;
                        p.pump(cx);
                    }
                    Ok(_) => {}
                    Err(e) => {
                        log::warn!("[camera test] {e:#}");
                        p.status = Status::Failed;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.test = None;
        self.status = Status::Off;
        self.size = None;
        if let Some(f) = self.frame.take() {
            cx.drop_image(f, None);
        }
        cx.notify();
    }

    /// Takes the newest picture about 30 times a second while the test runs.
    fn pump(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                let go = this
                    .update(cx, |p, cx| {
                        let Some(test) = &p.test else { return false };
                        if test.ended() {
                            p.stop(cx);
                            p.status = Status::Failed;
                            return false;
                        }
                        let serial = p.videos.serial();
                        if serial != p.serial
                            && let Some(pic) = p.videos.get(PREVIEW_KEY, VideoSource::Camera)
                        {
                            p.serial = serial;
                            // BGRA, as GPUI keeps pictures (the call's tiles do the same)
                            if let Some(buf) =
                                image::RgbaImage::from_raw(pic.width, pic.height, pic.bgra)
                            {
                                let next = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
                                if let Some(old) = p.frame.replace(next) {
                                    cx.drop_image(old, None);
                                }
                                p.size.get_or_insert((pic.width, pic.height));
                                cx.notify();
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !go {
                    break;
                }
            }
        })
        .detach();
    }
}

/// `Tile` of `CameraBackgroundOptions`: a 16:9 frame (radius 12, a 2px rim
/// in the accent when chosen) and its name under it.
fn tile(
    p: &crate::theme::Palette,
    id: &'static str,
    label: String,
    checked: bool,
    disabled: bool,
    body: AnyElement,
) -> AnyElement {
    let accent = p.accent;
    v_flex()
        .id(SharedString::from(format!("cam-bg-{id}")))
        .flex_1()
        .min_w_0()
        .gap(px(6.))
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| {
            d.cursor_pointer().on_click(move |_, _, cx| {
                voice_prefs::update(|v| {
                    if id == "off" || id == "blur" {
                        v.camera_background = id.into();
                    } else {
                        v.camera_background_image = id.into();
                        v.camera_background = "image".into();
                    }
                });
                cx.refresh_windows();
            })
        })
        .child(
            div()
                .w_full()
                .h(px(72.))
                .rounded(px(12.))
                .overflow_hidden()
                .border_2()
                .border_color(if checked { accent } else { card_border() })
                .bg(p.bg_input)
                .flex()
                .items_center()
                .justify_center()
                .child(body),
        )
        .child(
            start(
                div()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(if checked {
                        p.fg_primary
                    } else {
                        p.fg_secondary
                    })
                    .truncate(),
            )
            .child(label),
        )
        .into_any_element()
}

impl Render for CameraPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let prefs = voice_prefs::get();
        let view = cx.entity().downgrade();

        // `SelectInput kind="videoinput"`
        let devices = self.devices.clone();
        let chosen = prefs.preferred_video_device.clone();
        let shown = if chosen.is_empty() {
            t("Default").into_owned()
        } else {
            chosen.clone()
        };
        let device_select = {
            let view = view.clone();
            select(&p, "cam-device-s", shown, 280., move |mut menu, _, _| {
                let v = view.clone();
                menu = menu.item(
                    SelectItem::new(t("Default").into_owned())
                        .checked(chosen.is_empty())
                        .on_click(move |_, _, cx| {
                            voice_prefs::update(|p| p.preferred_video_device.clear());
                            let _ = v.update(cx, |_, cx| cx.notify());
                        }),
                );
                for name in &devices {
                    let (n, v) = (name.clone(), view.clone());
                    menu = menu.item(
                        SelectItem::new(name.clone())
                            .checked(*name == chosen)
                            .on_click(move |_, _, cx| {
                                let n = n.clone();
                                voice_prefs::update(|p| p.preferred_video_device = n);
                                let _ = v.update(cx, |_, cx| cx.notify());
                            }),
                    );
                }
                menu
            })
        };
        let description = match self.status {
            Status::Failed => t("The camera could not be opened. Check that the browser may use it and that no other app holds it.").into_owned(),
            Status::On => match self.size {
                Some((w, h)) => super::setx_kit::tx("What others see in a call: {0}.", &[&format!("{w} × {h}")]),
                None => t("See yourself as others do in a call.").into_owned(),
            },
            _ => t("See yourself as others do in a call.").into_owned(),
        };
        let running = matches!(self.status, Status::On | Status::Starting);
        let button = row_button(
            &p,
            "cam-test",
            if running { t("Stop") } else { t("Start") },
            if running {
                Variant::Tonal
            } else {
                Variant::Filled
            },
        )
        .h(px(32.))
        .on_click(cx.listener(|this, _, _, cx| {
            if matches!(this.status, Status::Off | Status::Failed) {
                this.start(cx)
            } else {
                this.stop(cx)
            }
        }));
        let mut test = section("")
            .description(t("Nothing is recorded or sent."))
            .row(
                row("cam-device", t("Camera"))
                    .icon(L::Video)
                    .description(t("Device names appear after you allow access once."))
                    .control(device_select),
            )
            .row(
                row("cam-check", t("Check your camera"))
                    .icon(L::Video)
                    .description(description)
                    .control(button),
            );
        if self.status == Status::On {
            // `Preview`: max 480 wide, 16:9, cover, radius 16, 16px in
            let picture = match &self.frame {
                Some(f) => img(f.clone())
                    .size_full()
                    .rounded(px(16.))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => div().into_any_element(),
            };
            test = test.child(
                div().from_start().px(px(16.)).pb(px(16.)).child(
                    div()
                        .w_full()
                        .max_w(px(480.))
                        .h(px(270.))
                        .rounded(px(16.))
                        .overflow_hidden()
                        .bg(p.bg_input)
                        .child(picture),
                ),
            );
        }

        // `CameraBackgroundOptions`
        let selected = |id: &str| {
            if id == "off" || id == "blur" {
                prefs.camera_background == id
            } else {
                prefs.camera_background == "image" && prefs.camera_background_image == id
            }
        };
        let names = [
            ("dusk", t("Dusk")),
            ("raspberry", t("Raspberry")),
            ("aurora", t("Aurora")),
            ("studio", t("Studio")),
        ];
        let mut tiles: Vec<AnyElement> = vec![
            tile(
                &p,
                "off",
                t("Off").into_owned(),
                selected("off"),
                false,
                Icon::new(L::Ban)
                    .size(px(24.))
                    .text_color(p.fg_secondary)
                    .into_any_element(),
            ),
            tile(
                &p,
                "blur",
                t("Blur").into_owned(),
                selected("blur"),
                true,
                Icon::new(L::ScanFace)
                    .size(px(24.))
                    .text_color(p.fg_secondary)
                    .into_any_element(),
            ),
        ];
        for (id, svg) in BUILT_IN {
            let name = names
                .iter()
                .find(|(n, _)| *n == id)
                .map(|(_, l)| l.clone().into_owned())
                .unwrap_or_default();
            let pic = Arc::new(Image::from_bytes(ImageFormat::Webp, svg.to_vec()));
            // (lane detailA) the tile's inner corners (12 less its 2 px border)
            tiles.push(tile(
                &p,
                id,
                name,
                selected(id),
                true,
                img(pic)
                    .size_full()
                    .rounded(px(10.))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
            ));
        }
        // a grid of 4 columns, 12 apart, rows 16 apart, 16 padding
        let mut grid = v_flex().w_full().p(px(16.)).gap(px(16.));
        let mut tiles = tiles.into_iter().peekable();
        while tiles.peek().is_some() {
            let mut r = parts::hrow().w_full().gap(px(12.));
            for _ in 0..4 {
                r = r.child(match tiles.next() {
                    Some(t) => t,
                    None => div().flex_1().into_any_element(),
                });
            }
            grid = grid.child(r);
        }
        let background = section(t("Background"))
            .description(t("Blur your room or replace it in calls. Done on this device; your own picture stays here too."))
            .child(grid);
        parts::page()
            .child(test.render(&p))
            .child(background.render(&p))
    }
}
