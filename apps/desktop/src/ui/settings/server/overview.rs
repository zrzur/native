//! The Overview page, ported from the web's `pages.tsx` `OverviewPage`:
//! `Overview.tsx` (icon, name, description, banner), `ServerPreview.tsx`
//! (the live card beside it), `ServerDefaultNotifications.tsx` and
//! `ServerOwnership.tsx` (transfer ownership, delete the server), with the
//! page's one save bar (`pageSave.tsx`).

use std::path::PathBuf;

use gpui::Focusable as _;
use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::layout::{
    self, Need, SaveBar, anchor, error_text, field, is_owner, missing, page_stack, start,
    with_aside,
};
use super::role_editor::mime_of;
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, colors, is_rtl};

/// A picture field: stored (its address, or none), a picked file, or one
/// of the ready-made banners.
#[derive(Clone, PartialEq)]
enum Pic {
    Stored(Option<String>),
    Picked(PathBuf),
    Preset(usize),
}

impl Pic {
    fn element(&self) -> Option<gpui::Img> {
        match self {
            Pic::Stored(Some(u)) => Some(img(SharedString::from(u.clone()))),
            Pic::Picked(p) => Some(img(p.clone())),
            Pic::Preset(i) => Some(img(preset_image_of(*i, false))),
            Pic::Stored(None) => None,
        }
    }
}

/// `bannerPresets.ts` `BANNER_PRESETS`: the ready-made scenes (the web's
/// `public/banners`, 1920 × 1080) with their loading colour. Shipped as
/// ready pictures, drawn once offline from the web's SVGs: a 1920 × 1080
/// WebP to upload (and to show once picked) and a 480 × 270 one for the
/// picker. Nothing is rasterised at run time (an SVG picture costs GPUI
/// 2× its own size: ~33 MB a scene).
macro_rules! preset {
    ($name:literal, $colour:literal) => {
        (
            $name,
            $colour,
            include_bytes!(concat!("../../../../assets/banners/", $name, ".webp")) as &[u8],
            include_bytes!(concat!("../../../../assets/banners/", $name, "-thumb.webp")) as &[u8],
        )
    };
}
const PRESETS: [(&str, u32, &[u8], &[u8]); 8] = [
    preset!("aurora", 0x0a1d38),
    preset!("dunes", 0xff9a5c),
    preset!("ocean", 0x6b3a7d),
    preset!("mist", 0x7aaba7),
    preset!("city", 0x24114a),
    preset!("space", 0x1a0f3d),
    preset!("rose", 0x3a0c2a),
    preset!("lake", 0xbcd3f0),
];

thread_local! {
    static PRESET_IMAGES: std::cell::RefCell<Vec<Option<std::sync::Arc<gpui::Image>>>> = std::cell::RefCell::new(vec![None; PRESETS.len() * 2]);
}

/// A preset as a GPUI picture: the small one for the picker (`thumb`), the
/// large one for the picked banner's preview. Made once; decoded on first use.
fn preset_image_of(i: usize, thumb: bool) -> std::sync::Arc<gpui::Image> {
    let i = i % PRESETS.len();
    let slot = i * 2 + usize::from(thumb);
    PRESET_IMAGES.with(|cache| {
        cache.borrow_mut()[slot]
            .get_or_insert_with(|| {
                let bytes = if thumb { PRESETS[i].3 } else { PRESETS[i].2 };
                std::sync::Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Webp,
                    bytes.to_vec(),
                ))
            })
            .clone()
    })
}

/// The picker's small picture of a preset.
fn preset_image(i: usize) -> std::sync::Arc<gpui::Image> {
    preset_image_of(i, true)
}

/// `presetFile`: the preset at 1920 × 1080, uploaded like any banner (a
/// WebP, as the web draws it).
fn preset_file(i: usize) -> (Vec<u8>, String) {
    let (name, _, full, _) = PRESETS[i % PRESETS.len()];
    (full.to_vec(), format!("banner-{name}.webp"))
}

pub struct OverviewPage {
    state: Entity<AppState>,
    server: String,
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    stored: (String, String),
    icon: Pic,
    stored_icon: Pic,
    banner: Pic,
    stored_banner: Pic,
    saving: bool,
    error: Option<String>,
    notify_pending: bool,
    notify_error: Option<String>,
}

fn stored_of(s: &AppState, server: &str) -> (String, String, Pic, Pic) {
    let sv = s.store.servers.get(server);
    let name = sv.map(|v| v.name.clone()).unwrap_or_default();
    let description = sv.and_then(|v| v.description.clone()).unwrap_or_default();
    let icon = Pic::Stored(
        sv.and_then(|v| v.icon.as_ref())
            .and_then(|f| crate::ui::avatar::file_url(s, f)),
    );
    let banner = Pic::Stored(
        sv.and_then(|v| v.banner.as_ref())
            .and_then(|f| crate::ui::avatar::file_url(s, f)),
    );
    (name, description, icon, banner)
}

impl OverviewPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (n, d, icon, banner) = stored_of(state.read(cx), &server);
        let name = cx.new(|cx| InputState::new(window, cx).default_value(n.clone()));
        // `TextField autosize min-rows={3}`
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(3, 20)
                .default_value(d.clone())
                .placeholder(t("This server is about...").into_owned())
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.observe(&description, |_, _, cx| cx.notify()).detach();
        cx.observe_in(&state, window, |this: &mut Self, _, window, cx| {
            this.follow(window, cx);
            cx.notify();
        })
        .detach();
        // debug: `overview-name <text>`, `overview-save`, `overview-reset`,
        // `overview-notify all|mentions`, `overview-delete`, `overview-transfer`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "overview-name" => {
                            let v = cmd.arg.clone();
                            this.name.update(cx, |i, cx| i.set_value(v, window, cx));
                        }
                        "overview-save" => this.save(cx),
                        "overview-reset" => this.reset(window, cx),
                        "overview-notify" => {
                            this.choose(if cmd.arg == "all" { "All" } else { "Mentions" }, cx)
                        }
                        "overview-delete" => this.open_delete(window, cx),
                        "overview-banner-preset" => {
                            this.banner = Pic::Preset(
                                cmd.arg.trim().parse::<usize>().unwrap_or(0) % PRESETS.len(),
                            );
                            cx.notify();
                        }
                        "overview-transfer" => this.open_transfer(window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            name,
            description,
            stored: (n, d),
            icon: icon.clone(),
            stored_icon: icon,
            banner: banner.clone(),
            stored_banner: banner,
            saving: false,
            error: None,
            notify_pending: false,
            notify_error: None,
        }
    }

    /// Fields that are not being edited follow the server.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (n, d, icon, banner) = stored_of(self.state.read(cx), &self.server);
        if self.name.read(cx).value() == self.stored.0.as_str() && n != self.stored.0 {
            let v = n.clone();
            self.name.update(cx, |i, cx| i.set_value(v, window, cx));
        }
        if self.description.read(cx).value() == self.stored.1.as_str() && d != self.stored.1 {
            let v = d.clone();
            self.description
                .update(cx, |i, cx| i.set_value(v, window, cx));
        }
        self.stored = (n, d);
        if self.icon == self.stored_icon {
            self.icon = icon.clone();
        }
        self.stored_icon = icon;
        if self.banner == self.stored_banner {
            self.banner = banner.clone();
        }
        self.stored_banner = banner;
    }

    fn values(&self, cx: &App) -> (String, String) {
        (
            self.name.read(cx).value().to_string(),
            self.description.read(cx).value().to_string(),
        )
    }

    fn dirty(&self, cx: &App) -> bool {
        let (n, d) = self.values(cx);
        n != self.stored.0
            || d != self.stored.1
            || self.icon != self.stored_icon
            || self.banner != self.stored_banner
    }

    fn can_save(&self, cx: &App) -> bool {
        let (n, d) = self.values(cx);
        let len = n.trim().chars().count();
        (1..=32).contains(&len) && d.chars().count() <= 1024
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (n, d) = self.stored.clone();
        self.name.update(cx, |i, cx| i.set_value(n, window, cx));
        self.description
            .update(cx, |i, cx| i.set_value(d, window, cx));
        self.icon = self.stored_icon.clone();
        self.banner = self.stored_banner.clone();
        self.error = None;
        cx.notify();
    }

    /// `onSubmit()`: only what changed; empty description and removed
    /// pictures go in `remove`; picked pictures are uploaded first.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving || !self.dirty(cx) || !self.can_save(cx) {
            return;
        }
        let (n, d) = self.values(cx);
        let mut body = json!({});
        let mut remove: Vec<&str> = vec![];
        if n != self.stored.0 {
            body["name"] = n.trim().into();
        }
        if d != self.stored.1 {
            let d = d.trim();
            if d.is_empty() {
                remove.push("Description");
            } else {
                body["description"] = d.into();
            }
        }
        let mut uploads: Vec<(&'static str, &'static str, Pic)> = vec![];
        if self.icon != self.stored_icon {
            match &self.icon {
                Pic::Stored(None) => remove.push("Icon"),
                p @ (Pic::Picked(_) | Pic::Preset(_)) => uploads.push(("icon", "icons", p.clone())),
                _ => {}
            }
        }
        if self.banner != self.stored_banner {
            match &self.banner {
                Pic::Stored(None) => remove.push("Banner"),
                p @ (Pic::Picked(_) | Pic::Preset(_)) => {
                    uploads.push(("banner", "banners", p.clone()))
                }
                _ => {}
            }
        }
        body["remove"] = json!(remove);
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let id = self.server.clone();
        self.saving = true;
        self.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut body = body;
                for (key, tag, pic) in uploads {
                    let (bytes, filename) = match pic {
                        Pic::Preset(i) => preset_file(i),
                        Pic::Picked(path) => {
                            let bytes = std::fs::read(&path)
                                .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                            let filename = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_else(|| "image.png".into());
                            (bytes, filename)
                        }
                        Pic::Stored(_) => continue,
                    };
                    let file = api
                        .upload(&base, tag, &filename, &bytes, mime_of(&filename))
                        .await?;
                    body[key] = file.into();
                }
                let data: v0::DataEditServer = serde_json::from_value(body)
                    .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                api.edit_server(&id, &data).await
            },
            |this: &mut Self, r, cx| {
                this.saving = false;
                match r {
                    Ok(server) => {
                        let s = this.state.read(cx);
                        this.stored = (
                            server.name.clone(),
                            server.description.clone().unwrap_or_default(),
                        );
                        let icon = Pic::Stored(
                            server
                                .icon
                                .as_ref()
                                .and_then(|f| crate::ui::avatar::file_url(s, f)),
                        );
                        let banner = Pic::Stored(
                            server
                                .banner
                                .as_ref()
                                .and_then(|f| crate::ui::avatar::file_url(s, f)),
                        );
                        this.icon = icon.clone();
                        this.stored_icon = icon;
                        this.banner = banner.clone();
                        this.stored_banner = banner;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn pick(&mut self, banner: bool, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = if banner {
            t("Change server banner")
        } else {
            t("Change server icon")
        };
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into_owned().into()),
        });
        let max = super::layout::upload_limit(
            self.state.read(cx),
            if banner { "banners" } else { "icons" },
        );
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                // `cropProcess`: the icon round and square, the banner 16:9
                let weak = this.clone();
                let _ = this.update_in(cx, |_, window, cx| {
                    use crate::ui::modals::crop::{CropOptions, crop_then};
                    let options = if banner {
                        CropOptions::server_banner()
                    } else {
                        CropOptions::server_icon()
                    }
                    .max_size(max);
                    crop_then(path, options, window, cx, move |path, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if banner {
                                this.banner = Pic::Picked(path);
                            } else {
                                this.icon = Pic::Picked(path);
                            }
                            cx.notify();
                        });
                    });
                });
            }
        })
        .detach();
    }

    /// `ServerDefaultNotifications` `choose(level)`.
    fn choose(&mut self, level: &'static str, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let current = self.current_level(s);
        if !layout::have(s, &self.server, layout::bits::MANAGE_SERVER)
            || self.notify_pending
            || level == current
        {
            return;
        }
        self.notify_pending = true;
        self.notify_error = None;
        cx.notify();
        let id = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.edit_server_json(&id, &json!({ "default_notifications": level }))
                    .await
            },
            |this: &mut Self, r, cx| {
                this.notify_pending = false;
                if let Err(e) = r {
                    this.notify_error = Some(e);
                }
                cx.notify();
            },
        );
    }

    fn current_level(&self, s: &AppState) -> &'static str {
        let v = s
            .store
            .servers
            .get(&self.server)
            .and_then(|v| v.default_notifications.as_ref())
            .and_then(|l| serde_json::to_value(l).ok());
        match v.as_ref().and_then(|v| v.as_str()) {
            Some("All") => "All",
            _ => "Mentions",
        }
    }

    // ------------------------------------------------------------ ownership

    /// The "Delete {name}?" dialog: the name typed to confirm, then the
    /// password (the server's MFA step).
    fn open_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let name = s
            .store
            .servers
            .get(&self.server)
            .map(|v| v.name.clone())
            .unwrap_or_default();
        let view = cx.new(|cx| {
            OwnerDialog::new(
                self.state.clone(),
                self.server.clone(),
                name,
                OwnerAction::Delete,
                window,
                cx,
            )
        });
        open_dialog(window, cx, view);
    }

    fn open_transfer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let name = s
            .store
            .servers
            .get(&self.server)
            .map(|v| v.name.clone())
            .unwrap_or_default();
        let view = cx.new(|cx| {
            OwnerDialog::new(
                self.state.clone(),
                self.server.clone(),
                name,
                OwnerAction::Transfer,
                window,
                cx,
            )
        });
        open_dialog(window, cx, view);
    }

    // ------------------------------------------------------------ parts

    /// The profile box: icon beside the name, description under them.
    fn profile(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let icon_pic = self.icon.element();
        let has_icon = icon_pic.is_some();
        let name_initials =
            crate::ui::dir_text::auto_line(crate::ui::avatar::initials(&self.stored.0)); // (lane sweep) "Nز" kept in order
        let icon = div()
            .id("server-icon-picker")
            .relative()
            .flex_none()
            .size(px(72.))
            .mb(px(-14.))
            // the server's rounded square, as everywhere it shows
            .rounded(crate::ui::frame::server_radius(72.))
            .bg(p.field)
            .border_1()
            .border_color(parts::field_border())
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, window, cx| this.pick(false, window, cx)))
            .map(|d| match icon_pic {
                Some(i) => d.child(
                    i.size_full()
                        .rounded(crate::ui::frame::server_radius(72.))
                        .object_fit(ObjectFit::Cover),
                ),
                None => d.child(text(
                    name_initials,
                    22.,
                    28.,
                    FontWeight::SEMIBOLD,
                    p.fg_secondary,
                )),
            })
            .when(has_icon, |d| {
                d.child(remove_corner(
                    "server-icon-remove",
                    p,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.icon = Pic::Stored(None);
                        cx.notify();
                    }),
                ))
            });
        let name = div().flex_1().min_w_0().child(field(
            p,
            "server-name",
            Some(t("Server name").into_owned().into()),
            &self.name,
            Some(32),
            window,
            cx,
        ));
        let description = textarea_field(
            p,
            "server-description",
            t("Description").into_owned(),
            &self.description,
            1024,
            window,
            cx,
        );
        v_flex()
            .w_full()
            .gap(px(20.))
            .p(px(16.))
            .child(
                hrow()
                    .w_full()
                    .items_end()
                    .gap(px(16.))
                    .child(icon)
                    .child(name),
            )
            .child(description)
    }

    /// The banner box: the picture and its size line (presets: see report).
    fn banner_box(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let pic = self.banner.element();
        let has = pic.is_some();
        let limit = layout::human_size(layout::upload_limit(self.state.read(cx), "banners"));
        let picker = div()
            .id("server-banner-picker")
            .relative()
            .flex_none()
            .h(px(112.))
            .w(px(199.))
            // (lane detailA) a field's radius; the picture inside it too
            .rounded(px(crate::ui::kit::shape::field()))
            .bg(p.field)
            .border_1()
            .border_color(parts::field_border())
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, window, cx| this.pick(true, window, cx)))
            .map(|d| match pic {
                Some(i) => d.child(
                    i.size_full()
                        .rounded(px(crate::ui::kit::shape::field() - 1.))
                        .object_fit(ObjectFit::Cover),
                ),
                None => d.child(Icon::new(L::ImagePlus).size(px(24.)).text_color(p.fg_muted)),
            })
            .when(has, |d| {
                d.child(remove_corner(
                    "server-banner-remove",
                    p,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.banner = Pic::Stored(None);
                        cx.notify();
                    }),
                ))
            });
        // "Or pick one of ours": four to a row, 16:9, the scene's colour while it loads
        let mut grid = v_flex().w_full().gap(px(8.));
        for line in 0..PRESETS.len().div_ceil(4) {
            let mut r = hrow().w_full().gap(px(8.));
            for i in line * 4..(line * 4 + 4).min(PRESETS.len()) {
                let border = parts::border_subtle();
                let hover = p.fg_muted;
                r = r.child(
                    div()
                        .id(SharedString::from(format!("banner-preset-{i}")))
                        .flex_1()
                        .min_w_0()
                        .h(px(64.))
                        .rounded(px(6.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(if self.banner == Pic::Preset(i) {
                            p.accent
                        } else {
                            border
                        })
                        .bg(gpui::rgb(PRESETS[i].1))
                        .cursor_pointer()
                        .hover(move |d| d.border_color(hover))
                        .tooltip(crate::ui::kit::tooltip::tooltip(zrzur_i18n::t_args(
                            "Use banner {0}",
                            &[("0", (i + 1).to_string().into())],
                        )))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.banner = Pic::Preset(i);
                            cx.notify();
                        }))
                        .child(
                            img(preset_image(i))
                                .size_full()
                                .rounded(px(6.))
                                .object_fit(ObjectFit::Cover),
                        ),
                );
            }
            grid = grid.child(r);
        }
        v_flex()
            .w_full()
            .gap(px(12.))
            .p(px(16.))
            .child(
                hrow()
                    .items_center()
                    .gap(px(16.))
                    .flex_wrap()
                    .child(picker)
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(start(text(
                                t("Upload your own picture").into_owned(),
                                13.,
                                20.,
                                FontWeight::SEMIBOLD,
                                p.fg_secondary,
                            )))
                            .child(start(
                                text(
                                    zrzur_i18n::t_args(
                                        "1920 × 1080 px · up to {0}",
                                        &[("0", limit.into())],
                                    ),
                                    12.,
                                    16.,
                                    FontWeight::NORMAL,
                                    p.fg_muted,
                                )
                                .whitespace_nowrap(),
                            )),
                    ),
            )
            .child(
                start(text(
                    t("Or pick one of ours").into_owned(),
                    12.,
                    16.,
                    FontWeight::NORMAL,
                    p.fg_muted,
                ))
                .mt(px(4.)),
            )
            .child(grid)
    }

    /// `ServerPreview`: how the server looks in an invite and in Discover.
    fn preview(&self, p: &Palette, cx: &App) -> impl IntoElement {
        let (name, description) = self.values(cx);
        let name = if name.is_empty() {
            self.stored.0.clone()
        } else {
            name
        };
        let banner = self.banner.element();
        let icon = self.icon.element();
        let initials = crate::ui::dir_text::auto_line(crate::ui::avatar::initials(&name)); // (lane sweep) "Nز" kept in order
        v_flex()
            .w_full()
            .overflow_hidden()
            .rounded(px(14.))
            .bg(p.card)
            .border_1()
            .border_color(p.border_soft)
            .child(div().pt(px(12.)).px(px(16.)).pb(px(8.)).child(start(text(
                t("Preview").into_owned(),
                12.,
                16.,
                FontWeight::SEMIBOLD,
                p.fg_muted,
            ))))
            .child(
                div()
                    .h(px(96.))
                    .w_full()
                    .bg(crate::ui::frame::tok::current().bg_input)
                    .overflow_hidden()
                    .when_some(banner, |d, b| {
                        d.child(b.size_full().object_fit(ObjectFit::Cover))
                    }),
            )
            .child(
                v_flex()
                    .gap(px(4.))
                    .px(px(16.))
                    .pb(px(16.))
                    .child(
                        hrow().child(
                            div()
                                .mt(px(-28.))
                                // the server's rounded square (as the rail's Zrzur button); the
                                // card's ring is a padding of its colour (one clean edge)
                                .rounded(crate::ui::frame::server_radius(56.) + px(3.))
                                .p(px(3.))
                                .bg(p.card)
                                .child(
                                    div()
                                        .size(px(56.))
                                        .rounded(crate::ui::frame::server_radius(56.))
                                        .overflow_hidden()
                                        .bg(p.boxed)
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .map(|d| match icon {
                                            Some(i) => d.child(
                                                i.size_full()
                                                    .rounded(crate::ui::frame::server_radius(56.))
                                                    .object_fit(ObjectFit::Cover),
                                            ),
                                            None => d.child(text(
                                                initials,
                                                18.,
                                                22.,
                                                FontWeight::SEMIBOLD,
                                                p.fg_primary,
                                            )),
                                        }),
                                ),
                        ),
                    )
                    .child(start(text(
                        crate::ui::dir_text::auto_line(&name),
                        16.,
                        22.,
                        FontWeight::BOLD,
                        p.fg_primary,
                    )))
                    .when(!description.trim().is_empty(), |d| {
                        d.child(start(
                            div()
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_color(p.fg_muted)
                                .text_ellipsis()
                                .line_clamp(3)
                                .child(crate::ui::dir_text::auto(&description)),
                        ))
                    }),
            )
    }
}

/// The small red "x" on a picture's corner (`removeCorner`).
fn remove_corner(
    id: &'static str,
    p: &Palette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .absolute()
        .top(px(-4.))
        .when(is_rtl(), |d| d.left(px(-4.)))
        .when(!is_rtl(), |d| d.right(px(-4.)))
        .size(px(22.))
        .rounded(px(6.)) // (lane buttons) no icon in a circle
        .bg(crate::ui::frame::tok::danger_strong())
        .border_2()
        .border_color(p.card)
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_click(on_click)
        .child(Icon::new(L::X).size(px(12.)).text_color(gpui::white()))
}

/// A `TextField` with `autosize` rows: the same frame as [`field`] with a
/// multi-line input.
fn textarea_field(
    p: &Palette,
    id: &'static str,
    label: String,
    input: &Entity<TextareaState>,
    max: usize,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let focus = input.read(cx).focus_handle(cx).is_focused(window);
    let len = input.read(cx).value().chars().count();
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(
            hrow()
                .w_full()
                .justify_between()
                .items_end()
                .gap(px(12.))
                .child(text(
                    label,
                    13.,
                    20.,
                    FontWeight::SEMIBOLD,
                    if focus { p.fg_primary } else { p.fg_secondary },
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(if len * 10 >= max * 9 {
                            p.warning
                        } else {
                            p.fg_muted
                        })
                        .child(format!("{len}/{max}")),
                ),
        )
        .child(crate::ui::kit::text_field::textarea_field(
            id,
            input,
            crate::ui::kit::text_field::FieldLook::default(),
            window,
            cx,
        ))
}

fn open_dialog(window: &mut Window, cx: &mut App, view: Entity<OwnerDialog>) {
    // MotionPresence area "modals": follows the Animations switch
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, _, cx| {
        let dialog = dialog.entrance(motion_entrance);
        // (lane kit, review item 2) the web Dialog surface, in the theme in effect
        crate::ui::modals::frame::shell(dialog.w(px(380.)).p_0().close_button(false), cx)
            .child(view.clone())
    });
}

impl Render for OverviewPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let needs = missing(s, &self.server, Need::ManageServer);
        let owner = is_owner(s, &self.server);
        let level = self.current_level(s);
        let can_manage = layout::have(s, &self.server, layout::bits::MANAGE_SERVER);

        let profile = self.profile(&p, window, cx).into_any_element();
        let banner = self.banner_box(&p, cx).into_any_element();
        let profile_sections = v_flex()
            .w_full()
            .gap(px(32.))
            .child(parts::untitled().child(profile).render(&p))
            .child(anchor(
                &p,
                "banner",
                Some(t("Server banner").into_owned().into()),
                Some(
                    t("Shown at the top of your server's channel list.")
                        .into_owned()
                        .into(),
                ),
                None,
                parts::untitled().child(banner).render(&p),
            ));

        let pending = self.notify_pending;
        let entity = cx.entity().downgrade();
        let choices = parts::choices(
            &p,
            "default-notifications",
            t("Notify members about").into_owned(),
            &level,
            vec![
                (
                    "All",
                    t("All messages").into_owned().into(),
                    t("Members are notified about every message.")
                        .into_owned()
                        .into(),
                ),
                (
                    "Mentions",
                    t("Mentions only").into_owned().into(),
                    t("Members are notified only when someone mentions them.")
                        .into_owned()
                        .into(),
                ),
            ],
            move |level, _, cx| {
                let _ = entity.update(cx, |this, cx| this.choose(level, cx));
            },
        );
        let notifications = v_flex()
            .w_full()
            .gap(px(15.))
            .child(
                div()
                    .when(!can_manage || pending, |d| d.opacity(0.6))
                    .child(choices),
            )
            .when_some(self.notify_error.clone(), |d, e| d.child(error_text(&p, e)));

        let mut stack = page_stack()
            .child(anchor(
                &p,
                "profile",
                Some(t("Server profile").into_owned().into()),
                None,
                needs,
                profile_sections,
            ))
            .child(anchor(
                &p,
                "notifications",
                Some(t("Default notifications").into_owned().into()),
                Some(
                    t("What members are notified about until they choose for themselves.")
                        .into_owned()
                        .into(),
                ),
                needs,
                notifications,
            ));
        if owner {
            let danger = v_flex()
                .w_full()
                .gap(px(32.))
                .child(
                    parts::section(t("Owner").into_owned())
                        .row(
                            row("transfer-ownership", t("Transfer ownership").into_owned())
                                .icon(L::Crown)
                                .description(
                                    t("Give the server to a member. You stay a member.")
                                        .into_owned(),
                                )
                                .control(
                                    parts::row_button(
                                        &p,
                                        "transfer-btn",
                                        t("Transfer").into_owned(),
                                        Variant::Tonal,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.open_transfer(window, cx),
                                    )),
                                ),
                        )
                        .render(&p),
                )
                .child(
                    parts::section(t("Delete").into_owned())
                        .row(
                            row("delete-server", t("Delete server").into_owned())
                                .danger(true)
                                .icon(L::Trash)
                                .description(
                                    t("Removes every channel and message. It can't be undone.")
                                        .into_owned(),
                                )
                                .control(
                                    parts::row_button(
                                        &p,
                                        "delete-server-btn",
                                        t("Delete").into_owned(),
                                        Variant::Danger,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.open_delete(window, cx),
                                    )),
                                ),
                        )
                        .render(&p),
                );
            stack = stack.child(anchor(
                &p,
                "danger",
                Some(t("Danger zone").into_owned().into()),
                None,
                None,
                danger,
            ));
        }

        let entity = cx.entity().downgrade();
        let entity2 = entity.clone();
        let bar = SaveBar::new(self.dirty(cx))
            .saving(self.saving)
            .error(self.error.clone())
            .can_save(self.can_save(cx))
            .render(
                &p,
                "overview",
                move |w, cx| {
                    let _ = entity.update(cx, |this, cx| this.reset(w, cx));
                },
                move |_, cx| {
                    let _ = entity2.update(cx, |this, cx| this.save(cx));
                },
            );
        let preview = self.preview(&p, cx);
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(with_aside(stack, preview, true))
            .children(bar)
    }
}

// ---------------------------------------------------------------- ownership

#[derive(Clone, Copy, PartialEq)]
enum OwnerAction {
    Delete,
    Transfer,
}

/// The owner's dialogs of `ServerOwnership.tsx`: delete (type the name),
/// transfer (find a member, type the name); then the password.
pub struct OwnerDialog {
    state: Entity<AppState>,
    server: String,
    server_name: String,
    action: OwnerAction,
    query: Entity<InputState>,
    typed: Entity<InputState>,
    password: Entity<InputState>,
    results: Vec<(String, String, String)>,
    searching: bool,
    chosen: Option<(String, String)>,
    asking_password: bool,
    busy: bool,
    error: Option<String>,
    search_seq: u64,
}

/// `confirmsName`: case and spaces aside.
fn confirms_name(typed: &str, name: &str) -> bool {
    let fold = |v: &str| {
        v.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    !fold(typed).is_empty() && fold(typed) == fold(name)
}

impl OwnerDialog {
    fn new(
        state: Entity<AppState>,
        server: String,
        server_name: String,
        action: OwnerAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Type a name").into_owned()));
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder(server_name.clone()));
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        cx.observe(&typed, |this: &mut Self, _, cx| {
            this.error = None;
            cx.notify();
        })
        .detach();
        cx.observe(&password, |_, _, cx| cx.notify()).detach();
        cx.observe(&query, |this: &mut Self, q, cx| {
            let text = q.read(cx).value().trim().to_owned();
            this.search(text, cx);
        })
        .detach();
        Self {
            state,
            server,
            server_name,
            action,
            query,
            typed,
            password,
            results: vec![],
            searching: false,
            chosen: None,
            asking_password: false,
            busy: false,
            error: None,
            search_seq: 0,
        }
    }

    /// Members by name (two letters at least), never a bot or the owner.
    fn search(&mut self, text: String, cx: &mut Context<Self>) {
        self.search_seq += 1;
        if text.chars().count() < 2 {
            self.results.clear();
            cx.notify();
            return;
        }
        let seq = self.search_seq;
        let server = self.server.clone();
        self.searching = true;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.query_members(&server, &text).await },
            move |this: &mut Self, r, cx| {
                if seq != this.search_seq {
                    return;
                }
                this.searching = false;
                match r {
                    Ok(found) => {
                        let s = this.state.read(cx);
                        let owner = s
                            .store
                            .servers
                            .get(&this.server)
                            .map(|v| v.owner.clone())
                            .unwrap_or_default();
                        this.results = found
                            .users
                            .iter()
                            .filter(|u| u.bot.is_none() && u.id != owner)
                            .take(8)
                            .map(|u| {
                                (
                                    u.id.clone(),
                                    u.display_name.clone().unwrap_or_else(|| u.username.clone()),
                                    u.username.clone(),
                                )
                            })
                            .collect();
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let typed = self.typed.read(cx).value().to_string();
        if !confirms_name(&typed, &self.server_name) {
            return;
        }
        if !self.asking_password {
            // the server asks for the password first
            self.asking_password = true;
            self.password.update(cx, |i, cx| i.focus(window, cx));
            cx.notify();
            return;
        }
        let password = self.password.read(cx).value().to_string();
        if password.is_empty() {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        let action = self.action;
        let user = self.chosen.as_ref().map(|c| c.0.clone());
        let handle = window.window_handle();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let ticket = api
                    .mfa_ticket(&v0::MFAResponse::Password { password })
                    .await?;
                match action {
                    OwnerAction::Delete => api.delete_server(&server, &ticket.token).await,
                    OwnerAction::Transfer => {
                        api.transfer_server(
                            &server,
                            user.as_deref().unwrap_or_default(),
                            &ticket.token,
                        )
                        .await
                    }
                }
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        let _ = handle.update(cx, |_, w, cx| w.close_dialog(cx));
                        if action == OwnerAction::Delete {
                            this.state.update(cx, |s, cx| s.close_settings(cx));
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for OwnerDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let typed = self.typed.read(cx).value().to_string();
        let ok = confirms_name(&typed, &self.server_name)
            && (self.action == OwnerAction::Delete || self.chosen.is_some())
            && (!self.asking_password || !self.password.read(cx).value().is_empty());
        let title = match self.action {
            OwnerAction::Delete => {
                zrzur_i18n::t_args("Delete {0}?", &[("0", self.server_name.clone().into())])
            }
            OwnerAction::Transfer => t("Transfer ownership").into_owned(),
        };
        let action = match self.action {
            OwnerAction::Delete => t("Delete server").into_owned(),
            OwnerAction::Transfer => t("Transfer").into_owned(),
        };
        let mut body = v_flex().w_full().gap(px(8.));
        match self.action {
            OwnerAction::Delete => {
                body = body
                    .child(start(text(
                        t("Every channel and message is removed and it can't be undone. Type the server name to confirm. If you use two-step sign-in, you will be asked for your code next.")
                            .into_owned(),
                        14.,
                        20.,
                        FontWeight::NORMAL,
                        p.fg_secondary,
                    )))
                    .child(field(&p, "delete-name", Some(t("Server name").into_owned().into()), &self.typed, None, window, cx));
            }
            OwnerAction::Transfer => match self.chosen.clone() {
                None => {
                    body = body.child(field(
                        &p,
                        "transfer-query",
                        Some(t("Member").into_owned().into()),
                        &self.query,
                        None,
                        window,
                        cx,
                    ));
                    if self.searching {
                        body = body.child(start(text(
                            t("Searching…").into_owned(),
                            13.,
                            18.,
                            FontWeight::NORMAL,
                            p.fg_muted,
                        )));
                    }
                    for (id, name, username) in self.results.clone() {
                        let pic = crate::ui::avatar::user_avatar(
                            self.state.read(cx),
                            &id,
                            Some(&self.server),
                        );
                        let chosen = (id.clone(), name.clone());
                        body = body.child(
                            row(SharedString::from(format!("transfer-{id}")), name)
                                .icon_el(crate::ui::avatar::avatar(pic, 24., &p, None))
                                .description(format!("@{username}"))
                                .navigational()
                                .on_click({
                                    let me = cx.entity().downgrade();
                                    move |_, cx| {
                                        let chosen = chosen.clone();
                                        let _ = me.update(cx, |this, cx| {
                                            this.chosen = Some(chosen);
                                            cx.notify();
                                        });
                                    }
                                }),
                        );
                    }
                }
                Some((_, name)) => {
                    body = body
                        .child(start(text(
                            zrzur_i18n::t_args("{0} becomes the owner and can remove you. Type the server name to confirm.", &[("0", name.into())]),
                            14.,
                            20.,
                            FontWeight::NORMAL,
                            p.fg_secondary,
                        )))
                        .child(field(&p, "transfer-name", Some(t("Server name").into_owned().into()), &self.typed, None, window, cx));
                }
            },
        }
        if self.asking_password {
            body = body.child(field(
                &p,
                "owner-password",
                Some(t("Current password").into_owned().into()),
                &self.password,
                None,
                window,
                cx,
            ));
        }
        let busy = self.busy;
        v_flex()
            .w_full()
            .p(px(24.))
            .gap(px(16.))
            .child(start(text(title, 24., 32., FontWeight::BOLD, p.fg_primary)))
            .child(body)
            .when_some(self.error.clone(), |d, e| d.child(error_text(&p, e)))
            .child(
                hrow()
                    .w_full()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .child(
                        parts::button(&p, "owner-cancel", t("Cancel").into_owned(), Variant::Text)
                            .h(px(40.))
                            .min_w(px(100.))
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        parts::button(&p, "owner-ok", action, Variant::Danger)
                            .h(px(40.))
                            .min_w(px(100.))
                            .when(!ok || busy, |d| d.opacity(0.5))
                            .when(ok && !busy, |d| {
                                d.on_click(
                                    cx.listener(|this, _, window, cx| this.confirm(window, cx)),
                                )
                            }),
                    ),
            )
    }
}
