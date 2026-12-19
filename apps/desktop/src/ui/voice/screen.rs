//! Sharing your screen (the web's `modals/ScreenSharePicker.tsx` with the
//! desktop app's own capture, as Zrzur Voice does it), laid out as Discord's
//! share window (fixK, Maher 2026-12-19): three tabs across the top
//! (windows, entire screen, devices) over two columns of live previews (one
//! is always chosen, so "Start sharing" works at once); along the bottom
//! the stream mode and its quality in words, SD / HD, Start, and the gear
//! with the stream settings (Gaming or Custom, the computer's sound). HD is
//! what the account allows (Zrzur Plus), never a banner. The capture itself
//! is `zrzur_voice::screen` (WebRTC's capturer: Windows Graphics Capture).
//!
//! "Share audio" (Windows): what the computer plays goes with the share,
//! this app's own sound left out (`zrzur_voice::loopback`).

use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render,
    RenderImage, SharedString, StatefulInteractiveElement, Styled, StyledImage as _, Window, div, img, prelude::FluentBuilder,
    px,
};
use gpui_component::{
    Disableable as _, WindowExt as _,
    button::{Button, ButtonVariants as _}, v_flex,
};
use zrzur_i18n::t;
use zrzur_voice::screen::{Content, Kind, Limit, Source};

use super::{icon, tok};
use crate::state::AppState;
use crate::ui::{arg, tf};
use crate::voice;

/// Share, or stop sharing (the call buttons and the voice card call this)
pub fn toggle(state: &Entity<AppState>, cx: &mut App) {
    if voice::get(cx).is_some_and(|v| v.read(cx).sharing()) {
        voice::stop_share(cx);
        return;
    }
    let state = state.clone();
    // (lane setx) "Ask every time" off (Settings › Screen share): no picker,
    // the main screen at the saved quality and content
    let saved = crate::ui::modals::voice_dialogs::screen_share_saved();
    if !saved.ask {
        let api = state.read(cx).api.clone();
        let cap = voice::share_cap(cx);
        cx.spawn(async move |cx| {
            // the commentary room's cap comes last
            let limit = voice::share_limit(api).await.capped(cap);
            let offered = limit.offered();
            let quality = crate::ui::settings::voice_prefs::resolve_quality(&offered, &saved.quality).unwrap_or(Limit::BASIC);
            let content = match saved.content {
                crate::ui::modals::voice_dialogs::ScreenShareContent::Detail => Content::Detail,
                crate::ui::modals::voice_dialogs::ScreenShareContent::Motion => Content::Motion,
            };
            let _ = cx.update(|cx| {
                // no picker: the computer's sound as Settings › Voice ›
                // "Share sound" says (off by default, K35)
                let audio = saved.audio && zrzur_voice::loopback::supported();
                voice::start_share_with(Kind::Screen, None, quality, content, audio, cx);
                // off: offered here, for this share
                if !audio && zrzur_voice::loopback::supported() {
                    // (lane motion) the app's one toast; the action closes it
                    let note = crate::ui::kit::snackbar::SnackbarItem::new(t("Share audio").into_owned())
                        .closeable()
                        .action(t("Turn on").into_owned(), |_, cx| voice::turn_on_share_audio(cx));
                    crate::ui::kit::snackbar::Snackbars::show(note, cx);
                }
            });
        })
        .detach();
        return;
    }
    cx.defer(move |cx| {
        let Some(window) = cx.active_window() else { return };
        let _ = window.update(cx, |_, window, cx| open(&state, window, cx));
    });
}

/// Open the picker
pub fn open(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> Entity<Picker> {
    open_with(state, false, window, cx)
}

/// (fixK) The picker, as Discord's "share your screen" window: no title and
/// no close button (Escape or a click outside closes it), the tabs across
/// the top, 960 wide. `preview`: a development look, its Start only closes.
fn open_with(state: &Entity<AppState>, preview: bool, window: &mut Window, cx: &mut App) -> Entity<Picker> {
    let view = cx.new(|cx| Picker::new(state.clone(), preview, cx));
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    let shown = view.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        let dialog = dialog.entrance(motion_entrance).w(px(crate::ui::screens::dialog_width(WIDTH, window)));
        crate::ui::modals::frame::shell(dialog, cx).close_button(false).child(shown.clone())
    });
    crate::ui::modals::dev_view(cx, &view, Picker::dev);
    view
}

/// Development only: the picker with nothing behind its Start button
/// (`voice-picker-preview`); the dialog commands (`dlg tab window|screen|devices`,
/// `dlg settings`, `dlg mode custom|gaming`, `dlg hd on|off`) drive it
pub fn open_preview(state: &Entity<AppState>, cx: &mut App) {
    let state = state.clone();
    cx.defer(move |cx| {
        let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) else { return };
        let _ = window.update(cx, |_, window, cx| open_with(&state, true, window, cx));
    });
}

/// Discord's share window: 960 px at 1920 wide
const WIDTH: f32 = 960.;
/// The previews' place (two columns of 16:9 cards, scrolling)
const GRID_H: f32 = 520.;

/// The picker's tabs (Discord: Applications, Entire Screen, Devices)
#[derive(Clone, Copy, PartialEq, Debug)]
enum Tab {
    Windows,
    Screens,
    Devices,
}

impl Tab {
    fn kind(self) -> Option<Kind> {
        match self {
            Tab::Windows => Some(Kind::Window),
            Tab::Screens => Some(Kind::Screen),
            Tab::Devices => None,
        }
    }
}

struct Shown {
    source: Source,
    thumb: Option<Arc<RenderImage>>,
}

pub struct Picker {
    sources: Option<Vec<Shown>>,
    chosen: Option<(Kind, u64)>,
    tab: Tab,
    qualities: Vec<Limit>,
    quality: usize,
    content: Content,
    /// "Share audio" (Windows: the computer's sound, this app left out)
    audio: bool,
    started: bool,
    /// (fixK) Stream mode: "Gaming" (smooth motion, SD or HD) or "Custom"
    /// (any quality the account allows, and what the picture is tuned for)
    custom: bool,
    /// (fixK) the stream settings card above the gear
    settings_open: bool,
    settings_closed_at: Option<std::time::Instant>,
    /// The tab was chosen by hand (the first list does not move it)
    tab_set: bool,
    preview: bool,
}

impl Picker {
    fn new(state: Entity<AppState>, preview: bool, cx: &mut Context<Self>) -> Self {
        // the screens and windows, with a picture of each (off the UI
        // thread), read again every few seconds while the picker is open:
        // the previews stay live and new windows appear
        cx.spawn(async move |this, cx| {
            loop {
                let list = cx.background_executor().spawn(async { zrzur_voice::screen::sources() }).await;
                let alive = this.update(cx, |p, cx| {
                    let shown: Vec<Shown> = list
                        .into_iter()
                        .map(|source| {
                            let thumb = source.thumb.as_ref().and_then(|(w, h, px)| {
                                image::RgbaImage::from_raw(*w, *h, px.clone()).map(|b| Arc::new(RenderImage::new(vec![image::Frame::new(b)])))
                            });
                            Shown { source: Source { thumb: None, ..source }, thumb }
                        })
                        .collect();
                    let first = p.sources.is_none();
                    let kept = p.chosen.filter(|(k, id)| shown.iter().any(|s| s.source.kind == *k && s.source.id == *id));
                    if first {
                        // Discord opens on the windows ("Applications"); none: the screens
                        if !p.tab_set {
                            p.tab = if shown.iter().any(|s| s.source.kind == Kind::Window) { Tab::Windows } else { Tab::Screens };
                        }
                        let kind = p.tab.kind().unwrap_or(Kind::Screen);
                        p.chosen = shown.iter().find(|s| s.source.kind == kind).or(shown.first()).map(|s| (s.source.kind, s.source.id));
                    } else if kept.is_none() {
                        // the chosen window closed: the first one of the tab
                        let kind = p.tab.kind().unwrap_or(Kind::Screen);
                        p.chosen = shown.iter().find(|s| s.source.kind == kind).or(shown.first()).map(|s| (s.source.kind, s.source.id));
                    }
                    for old in p.sources.replace(shown).unwrap_or_default() {
                        if let Some(t) = old.thumb {
                            cx.drop_image(t, None);
                        }
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
                cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
            }
        })
        .detach();
        // the qualities your account allows
        let api = state.read(cx).api.clone();
        let cap = voice::share_cap(cx);
        cx.spawn(async move |this, cx| {
            // the commentary room's cap comes last
            let limit = voice::share_limit(api).await.capped(cap);
            let _ = this.update(cx, |p, cx| {
                p.qualities = limit.offered();
                // `offeredQuality`: the saved one when offered, else the
                // nearest one below it (720p 30 when nothing was saved)
                let saved = crate::ui::modals::voice_dialogs::screen_share_saved().quality;
                let rank = |q: &Limit| (q.height, q.fps);
                let wanted = p.qualities.iter().position(|q| q.name() == saved);
                let below = || {
                    let target = saved.trim_end_matches(char::is_numeric).trim_end_matches('p').parse::<u32>().ok();
                    let fps = saved.rsplit('p').next().and_then(|f| f.parse::<u32>().ok());
                    match (target, fps) {
                        (Some(h), Some(f)) => p.qualities.iter().position(|q| rank(q) <= (h, f)),
                        _ => None,
                    }
                };
                p.quality = wanted.or_else(below).unwrap_or(p.qualities.len().saturating_sub(1));
                // Gaming keeps to its two steps (SD 720p 30, HD 1080p 60)
                if !p.custom {
                    p.set_hd(p.is_hd());
                }
                cx.notify();
            });
        })
        .detach();
        // the previews leave the GPU with the dialog
        cx.on_release(|p: &mut Self, cx| {
            for s in p.sources.take().unwrap_or_default() {
                if let Some(t) = s.thumb {
                    cx.drop_image(t, None);
                }
            }
        })
        .detach();
        let saved = crate::ui::modals::voice_dialogs::screen_share_saved();
        let content = match saved.content {
            crate::ui::modals::voice_dialogs::ScreenShareContent::Detail => Content::Detail,
            crate::ui::modals::voice_dialogs::ScreenShareContent::Motion => Content::Motion,
        };
        Self {
            sources: None,
            chosen: None,
            tab: Tab::Windows,
            qualities: vec![Limit::BASIC],
            quality: 0,
            // "Gaming" is smooth motion; a share tuned for text was "Custom"
            custom: content == Content::Detail,
            content,
            // "Share audio" starts at Settings › Voice › "Share sound" (off by
            // default, K35) and can be changed here for this share
            audio: saved.audio,
            started: false,
            settings_open: false,
            settings_closed_at: None,
            tab_set: false,
            preview,
        }
    }

    /// Development commands: `tab window|screen|devices`, `pick <n>`,
    /// `start`, `audio on|off`, `quality <720p30>`, `settings [off]`,
    /// `mode custom|gaming`, `hd on|off`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "tab" => self.open_tab(match arg {
                "window" => Tab::Windows,
                "devices" => Tab::Devices,
                _ => Tab::Screens,
            }),
            "pick" => {
                let n: usize = arg.parse().unwrap_or(0);
                if let Some(kind) = self.tab.kind()
                    && let Some(s) = self.list(kind).get(n)
                {
                    self.chosen = Some((kind, s.source.id));
                }
            }
            "start" => self.start(window, cx),
            "audio" => self.audio = arg != "off",
            "quality" => {
                if let Some(i) = self.qualities.iter().position(|q| q.name() == arg) {
                    self.quality = i;
                }
            }
            "settings" => self.settings_open = arg != "off",
            "mode" => self.set_custom(arg == "custom"),
            "hd" => self.set_hd(arg != "off"),
            _ => {}
        }
        cx.notify();
    }

    fn list(&self, kind: Kind) -> Vec<&Shown> {
        self.sources.iter().flatten().filter(|s| s.source.kind == kind).collect()
    }

    fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.tab_set = true;
        // a choice is always visible: the first one of the tab
        let Some(kind) = tab.kind() else { return };
        let first = self.list(kind).first().map(|s| s.source.id);
        if self.chosen.is_none_or(|(k, _)| k != kind)
            && let Some(id) = first
        {
            self.chosen = Some((kind, id));
        }
    }

    fn limit(&self) -> Limit {
        self.qualities.get(self.quality).copied().unwrap_or(Limit::BASIC)
    }

    fn is_hd(&self) -> bool {
        self.limit().height >= 1080
    }

    /// The HD step: 1080p at 60 when offered, else the first 1080p
    fn hd_index(&self) -> Option<usize> {
        self.qualities.iter().position(|q| q.height >= 1080 && q.fps == 60).or_else(|| self.qualities.iter().position(|q| q.height >= 1080))
    }

    fn sd_index(&self) -> Option<usize> {
        self.qualities.iter().position(|q| *q == Limit::BASIC).or_else(|| self.qualities.iter().position(|q| q.height <= 720))
    }

    fn set_hd(&mut self, hd: bool) {
        let i = if hd { self.hd_index() } else { self.sd_index() };
        if let Some(i) = i {
            self.quality = i;
        }
    }

    fn set_custom(&mut self, custom: bool) {
        self.custom = custom;
        if !custom {
            // Gaming: smooth motion, at the SD or HD step
            self.content = Content::Motion;
            self.set_hd(self.is_hd());
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((kind, id)) = self.chosen else { return };
        if self.started || self.tab == Tab::Devices {
            return;
        }
        if self.preview {
            window.close_dialog(cx);
            return;
        }
        self.started = true;
        let limit = self.limit();
        // the choice is kept for the next share (and Settings › Voice)
        let mut saved = crate::ui::modals::voice_dialogs::screen_share_saved();
        saved.quality = limit.name();
        saved.content = match self.content {
            Content::Detail => crate::ui::modals::voice_dialogs::ScreenShareContent::Detail,
            Content::Motion => crate::ui::modals::voice_dialogs::ScreenShareContent::Motion,
        };
        crate::ui::modals::voice_dialogs::save_screen_share(&saved);
        voice::start_share_with(kind, Some(id), limit, self.content, self.audio, cx);
        window.close_dialog(cx);
    }

    fn label(&self, s: &Source) -> String {
        match s.kind {
            Kind::Screen => {
                let screens = self.list(Kind::Screen);
                let n = screens.iter().position(|x| x.source.id == s.id).unwrap_or(0) + 1;
                // Discord: "Screen 1" even when there is one
                tf("Screen {0}", &[arg(n.to_string())])
            }
            Kind::Window if s.title.trim().is_empty() => t("Untitled window").into_owned(),
            Kind::Window => s.title.clone(),
        }
    }

    /// One window or screen: its live picture (16:9), and its name under it
    fn card(&self, s: &Shown, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.chosen == Some((s.source.kind, s.source.id));
        let glyph = if s.source.kind == Kind::Screen { "monitor" } else { "app-window" };
        let key = (s.source.kind, s.source.id);
        let group = SharedString::from(format!("share-card:{}", s.source.id));
        let preview = div()
            .relative()
            .w_full()
            .aspect_ratio(16. / 9.)
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(8.))
            .bg(tok::bg_app())
            .border_2()
            .border_color(gpui::transparent_black())
            .group_hover(group.clone(), |d| d.border_color(tok::border_strong()))
            // the chosen one shows by its accent border only: no check
            // circle (Maher's rule, docs/design/README.md)
            .when(chosen, |d| d.border_color(tok::accent()).group_hover(group.clone(), |d| d.border_color(tok::accent())))
            .child(match &s.thumb {
                Some(t) => img(t.clone()).size_full().rounded(px(6.)).object_fit(ObjectFit::Cover).into_any_element(),
                None => icon(glyph, 32., tok::fg_muted()).into_any_element(),
            });
        let fg = if chosen { tok::fg_primary() } else { tok::fg_secondary() };
        v_flex()
            .id(SharedString::from(format!("share-source:{}", s.source.id)))
            .group(group)
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .cursor_pointer()
            .text_color(fg)
            .hover(|d| d.text_color(tok::fg_primary()))
            .child(preview)
            .child(
                crate::ui::kit::hrow()
                    .min_w_0()
                    .gap(px(8.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(20.))
                    .child(icon(glyph, 16., fg))
                    .child(div().min_w_0().truncate().child(crate::ui::dir_text::auto_one(&self.label(&s.source)))),
            )
            .on_click(cx.listener(move |p, ev: &gpui::ClickEvent, window, cx| {
                p.chosen = Some(key);
                if ev.click_count() >= 2 {
                    p.start(window, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// The empty place of a tab: an icon, a line in bold and one under it
    fn empty(glyph: &'static str, title: String, body: String) -> AnyElement {
        v_flex()
            .h(px(GRID_H))
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(24.))
            .child(div().mb(px(8.)).child(icon(glyph, 32., tok::fg_muted())))
            .child(div().text_center().text_size(px(18.)).line_height(px(24.)).font_weight(FontWeight::BOLD).text_color(tok::fg_primary()).child(title))
            .child(div().max_w(px(520.)).text_center().text_size(px(14.)).line_height(px(20.)).text_color(tok::fg_secondary()).child(crate::ui::dir_text::says(body)))
            .into_any_element()
    }

    /// The tabs across the top: one strip, the open tab lit
    fn tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut tabs = crate::ui::kit::hrow().w_full().p(px(4.)).gap(px(4.)).rounded(px(12.)).bg(tok::bg_input());
        for (tab, name, glyph) in [(Tab::Windows, t("Windows"), "app-window"), (Tab::Screens, t("Entire screen"), "monitor"), (Tab::Devices, t("Devices"), "video-camera")] {
            let selected = self.tab == tab;
            let fg = if selected { tok::fg_primary() } else { tok::fg_secondary() };
            tabs = tabs.child(
                crate::ui::kit::hrow()
                    .id(SharedString::from(format!("share-tab:{tab:?}")))
                    .flex_1()
                    .min_w_0()
                    .h(px(32.))
                    .justify_center()
                    .gap(px(8.))
                    .rounded(px(8.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .cursor_pointer()
                    .when(selected, |d| d.bg(tok::nav_selected()))
                    .when(!selected, |d| d.hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary())))
                    .child(icon(glyph, 16., fg))
                    .child(div().truncate().child(name.into_owned()))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.open_tab(tab);
                        cx.notify();
                    })),
            );
        }
        tabs.into_any_element()
    }

    /// The previews of the open tab, two to a row
    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(kind) = self.tab.kind() else {
            // Devices: Zrzur streams screens and windows; a camera goes in
            // the call by its own button
            return Self::empty("video-camera", t("No capture devices to stream").into_owned(), t("To show your camera, use the camera button in the call.").into_owned());
        };
        if self.sources.is_none() {
            return div().h(px(GRID_H)).flex().items_center().justify_center().text_color(tok::fg_muted()).child(t("Loading…").into_owned()).into_any_element();
        }
        let shown = self.list(kind);
        if shown.is_empty() {
            return if kind == Kind::Screen {
                Self::empty("monitor", t("No screen can be shared right now.").into_owned(), String::new())
            } else {
                Self::empty("app-window", t("No open window can be shared right now. Open the app you want to show, then try again.").into_owned(), String::new())
            };
        }
        let ids: Vec<(Kind, u64)> = shown.iter().map(|s| (s.source.kind, s.source.id)).collect();
        let mut grid = v_flex().id("share-grid").h(px(GRID_H)).gap(px(20.)).overflow_y_scroll();
        for row in ids.chunks(2) {
            let mut r = crate::ui::kit::hrow().gap(px(16.)).items_start();
            for key in row {
                if let Some(s) = self.sources.iter().flatten().find(|s| (s.source.kind, s.source.id) == *key) {
                    r = r.child(self.card(s, cx));
                }
            }
            if row.len() < 2 {
                r = r.child(div().flex_1());
            }
            grid = grid.child(r);
        }
        if kind == Kind::Window {
            grid = grid.child(div().pb(px(4.)).text_color(tok::fg_muted()).text_size(px(13.)).line_height(px(18.)).child(crate::ui::dir_text::says(t("A minimised window is not listed. Open it first."))));
        }
        grid.into_any_element()
    }

    /// "720p · 30fps" and what the mode means, as the footer says it
    fn details(&self) -> Vec<String> {
        let q = self.limit();
        let what = if self.custom {
            match self.content {
                Content::Detail => t("Text and slides"),
                Content::Motion => t("Video and games"),
            }
        } else {
            t("Smoother video")
        };
        let mut parts = vec![what.into_owned(), format!("{}p", q.height), format!("{}fps", q.fps)];
        if self.audio && zrzur_voice::loopback::supported() {
            parts.push(t("Share audio").into_owned());
        }
        parts
    }

    /// Parts of a line side by side with a dot between, each its own text
    /// (Arabic words and "720p" in one text came out of order)
    fn parts_row(parts: Vec<String>) -> AnyElement {
        let mut row = crate::ui::kit::hrow().min_w_0().gap(px(6.)).overflow_hidden().text_size(px(12.)).line_height(px(16.)).text_color(tok::fg_muted());
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                row = row.child(div().flex_none().child("·"));
            }
            row = row.child(div().flex_none().whitespace_nowrap().child(part));
        }
        row.into_any_element()
    }

    /// SD and HD side by side; HD off when the account (or the room) does
    /// not allow 1080p, with the reason on hover
    fn sd_hd(&self, cx: &mut Context<Self>) -> AnyElement {
        let hd_ok = self.hd_index().is_some();
        let hd = self.is_hd();
        let why = if voice::share_cap(cx) == Some(720) { t("This room allows up to 720p.") } else { t("HD streaming comes with Zrzur Plus.") }.into_owned();
        let mut row = crate::ui::kit::hrow().flex_none().p(px(4.)).gap(px(4.)).rounded(px(12.)).bg(tok::bg_input());
        for (on, name) in [(false, "SD"), (true, "HD")] {
            let selected = hd == on;
            let disabled = on && !hd_ok;
            let item = div()
                .id(SharedString::from(format!("share-sd-hd:{name}")))
                .h(px(32.))
                .w(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if selected { tok::fg_primary() } else { tok::fg_secondary() })
                .when(selected, |d| d.bg(tok::nav_selected()))
                .when(disabled, |d| d.opacity(0.45).cursor_not_allowed())
                .when(!disabled && !selected, |d| d.cursor_pointer().hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary())))
                .child(name)
                .when(disabled, |d| d.tooltip(crate::ui::kit::tooltip::tooltip(why.clone())))
                .on_click(cx.listener(move |p, _, _, cx| {
                    if !disabled {
                        p.set_hd(on);
                        cx.notify();
                    }
                }));
            row = row.child(item);
        }
        row.into_any_element()
    }

    /// A row of the settings card: a radio dot at the end
    fn mode_row(&self, id: &'static str, title: String, sub: AnyElement, checked: bool, custom: bool, cx: &mut Context<Self>) -> AnyElement {
        let rtl = crate::ui::is_rtl();
        crate::ui::kit::hrow()
            .id(id)
            .gap(px(12.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(rtl, |d| d.items_end())
                    .child(div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(title))
                    .child(sub),
            )
            .child(crate::ui::kit::radio::radio_dot(checked, cx).size(px(20.)))
            .on_click(cx.listener(move |p, _, _, cx| {
                p.set_custom(custom);
                cx.notify();
            }))
            .into_any_element()
    }

    /// A small choice inside the card (quality, what the picture is for)
    fn chip(id: SharedString, selected: bool, label: String) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .h(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .px(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(if selected { tok::accent() } else { tok::border_subtle() })
            .bg(if selected { tok::nav_selected() } else { tok::bg_input() })
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if selected { tok::fg_primary() } else { tok::fg_secondary() })
            .cursor_pointer()
            .hover(|d| d.text_color(tok::fg_primary()))
            .child(div().truncate().child(label))
    }

    /// The stream settings card above the gear (Discord's: Stream mode,
    /// Gaming or Custom; the stream's sound; and for Custom, the quality
    /// and what the picture is tuned for)
    fn settings_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let rtl = crate::ui::is_rtl();
        let section = |s: String| div().when(rtl, |d| d.text_right()).px(px(10.)).pt(px(8.)).pb(px(4.)).text_size(px(12.)).line_height(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_muted()).child(s);
        let gaming_sub = {
            let steps = match self.hd_index().map(|i| self.qualities[i]) {
                Some(h) => format!("720p 30fps / {}p {}fps", h.height, h.fps),
                None => "720p 30fps".to_owned(),
            };
            Self::parts_row(vec![t("Smoother video").into_owned(), steps])
        };
        let custom_sub = div().when(rtl, |d| d.text_right()).text_size(px(12.)).line_height(px(16.)).text_color(tok::fg_muted()).child(crate::ui::dir_text::says(t("Choose the quality and what the picture is for."))).into_any_element();
        let mut card = v_flex()
            .id("share-settings")
            .w(px(320.))
            .p(px(6.))
            .rounded(px(crate::ui::kit::shape::menu()))
            .border_1()
            .border_color(tok::border_subtle())
            .bg(tok::bg_popover())
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|p, _, _, cx| {
                if p.settings_open {
                    p.settings_open = false;
                    p.settings_closed_at = Some(std::time::Instant::now());
                    cx.notify();
                }
            }))
            .child(section(t("Stream mode").into_owned()))
            .child(self.mode_row("share-mode-gaming", t("Gaming").into_owned(), gaming_sub, !self.custom, false, cx))
            .child(self.mode_row("share-mode-custom", t("Custom").into_owned(), custom_sub, self.custom, true, cx));
        if self.custom {
            let mut quality = crate::ui::kit::hrow().gap(px(6.)).px(px(10.)).pb(px(4.));
            for (i, q) in self.qualities.iter().enumerate() {
                quality = quality.child(Self::chip(SharedString::from(format!("share-q:{i}")), self.quality == i, format!("{}p {}", q.height, q.fps)).on_click(cx.listener(move |p, _, _, cx| {
                    p.quality = i;
                    cx.notify();
                })));
            }
            let mut contents = crate::ui::kit::hrow().gap(px(6.)).px(px(10.)).pb(px(6.));
            for (value, name) in [(Content::Detail, t("Text and slides")), (Content::Motion, t("Video and games"))] {
                contents = contents.child(Self::chip(SharedString::from(format!("share-c:{value:?}")), self.content == value, name.into_owned()).on_click(cx.listener(move |p, _, _, cx| {
                    p.content = value;
                    cx.notify();
                })));
            }
            card = card.child(section(t("Quality").into_owned())).child(quality).child(section(t("Optimise for").into_owned())).child(contents);
        }
        // the sound of the computer (Windows only: the system's loopback)
        if zrzur_voice::loopback::supported() {
            let me = cx.entity().downgrade();
            let p = crate::ui::colors(cx);
            card = card.child(div().my(px(6.)).mx(px(4.)).h(px(1.)).bg(tok::border_subtle())).child(
                crate::ui::kit::hrow()
                    .gap(px(12.))
                    .px(px(10.))
                    .py(px(6.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .when(rtl, |d| d.items_end())
                            .child(div().text_color(tok::fg_primary()).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).line_height(px(20.)).child(t("Share audio").into_owned()))
                            .child(div().text_color(tok::fg_muted()).text_size(px(12.)).line_height(px(16.)).child(crate::ui::dir_text::says(t("Others hear what plays on your computer.")))),
                    )
                    .child(crate::ui::settings::parts::toggle(&p, "share-audio", self.audio, move |on, _, cx| {
                        let _ = me.update(cx, |picker, cx| {
                            picker.audio = on;
                            cx.notify();
                        });
                    })),
            );
        }
        card.into_any_element()
    }
}

impl Render for Picker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rtl = crate::ui::is_rtl();
        let can_start = self.chosen.is_some() && !self.started && self.tab != Tab::Devices;
        let open = self.settings_open;
        let gear = div()
            .id("share-settings-open")
            .relative()
            .flex_none()
            .size(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .bg(if open { tok::nav_selected() } else { tok::bg_input() })
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            .child(icon("gear-six", 22., tok::fg_primary()))
            .tooltip(crate::ui::kit::tooltip::tooltip(t("Stream settings").into_owned()))
            .on_click(cx.listener(|p, _, _, cx| {
                // the click that closed the card (outside it, on the gear) does not open it again
                let just_closed = p.settings_closed_at.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(250));
                p.settings_open = !p.settings_open && !just_closed;
                cx.notify();
            }));
        // the card's lower corner 8 px above the gear's upper one, inside
        // the dialog (drawn after the previews, so on top); beside the gear,
        // not in it, so its clicks are its own
        let gear = div().relative().flex_none().child(gear).when(open, |d| {
            let at = div().absolute().bottom(px(48.));
            let at = if rtl { at.left_0() } else { at.right_0() };
            d.child(at.child(self.settings_card(cx)))
        });
        let footer = crate::ui::kit::hrow()
            .gap(px(12.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(rtl, |d| d.items_end())
                    .child(div().text_size(px(16.)).line_height(px(20.)).font_weight(FontWeight::BOLD).text_color(tok::fg_primary()).child(if self.custom { t("Custom") } else { t("Gaming") }.into_owned()))
                    .child(Self::parts_row(self.details())),
            )
            .child(self.sd_hd(cx))
            .child(
                Button::new("share-start")
                    .primary()
                    .h(px(40.))
                    .px(px(20.))
                    .label(t("Start sharing").into_owned())
                    .disabled(!can_start)
                    .on_click(cx.listener(|p, _, window, cx| p.start(window, cx))),
            )
            .child(gear);
        v_flex().gap(px(20.)).child(self.tabs(cx)).child(self.body(cx)).child(footer)
    }
}
