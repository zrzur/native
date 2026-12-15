//! Sharing your screen (the web's `modals/ScreenSharePicker.tsx` with the
//! desktop app's own capture, as Zrzur Voice does it): choose a screen or a
//! window from two tabs of previews (one is always chosen, so "Start
//! sharing" works at once); below, in one panel, the quality your account
//! allows and what the picture is tuned for. The capture itself is
//! `zrzur_voice::screen` (WebRTC's capturer: Windows Graphics Capture).
//!
//! "Share audio" (Windows): what the computer plays goes with the share,
//! this app's own sound left out (`zrzur_voice::loopback`).

use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render,
    RenderImage, SharedString, StatefulInteractiveElement, Styled, StyledImage as _, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    Disableable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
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
        cx.spawn(async move |cx| {
            let limit = voice::share_limit(api).await;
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
                if !audio
                    && zrzur_voice::loopback::supported()
                    && let Some(window) = cx.active_window()
                {
                    struct ShareAudioNote;
                    let _ = window.update(cx, |_, window, cx| {
                        let note = gpui_component::notification::Notification::new()
                            .id::<ShareAudioNote>()
                            .message(t("Share audio").into_owned())
                            .action(|_, _, _| {
                                Button::new("share-audio-on").label(t("Turn on").into_owned()).on_click(|_, window, cx| {
                                    voice::turn_on_share_audio(cx);
                                    window.remove_notification::<ShareAudioNote>(cx);
                                })
                            });
                        window.push_notification(note, cx);
                    });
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
    let view = cx.new(|cx| Picker::new(state.clone(), cx));
    // the title is drawn by the picker itself, at the reading start (the
    // dialog's own title sat under its close button in Arabic)
    crate::ui::modals::show(window, cx, None, 760., view.clone());
    crate::ui::modals::dev_view(cx, &view, Picker::dev);
    view
}

struct Shown {
    source: Source,
    thumb: Option<Arc<RenderImage>>,
}

pub struct Picker {
    sources: Option<Vec<Shown>>,
    chosen: Option<(Kind, u64)>,
    tab: Kind,
    qualities: Vec<Limit>,
    quality: usize,
    content: Content,
    /// "Share audio" (Windows: the computer's sound, this app left out)
    audio: bool,
    started: bool,
}

impl Picker {
    fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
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
                        p.chosen = shown.first().map(|s| (s.source.kind, s.source.id));
                        if let Some((k, _)) = p.chosen {
                            p.tab = k;
                        }
                    } else if kept.is_none() {
                        // the chosen window closed: the first one of the tab
                        p.chosen = shown.iter().find(|s| s.source.kind == p.tab).or(shown.first()).map(|s| (s.source.kind, s.source.id));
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
        cx.spawn(async move |this, cx| {
            let limit = voice::share_limit(api).await;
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
        Self { sources: None, chosen: None, tab: Kind::Screen, qualities: vec![Limit::BASIC], quality: 0, content: match crate::ui::modals::voice_dialogs::screen_share_saved().content {
            crate::ui::modals::voice_dialogs::ScreenShareContent::Detail => Content::Detail,
            crate::ui::modals::voice_dialogs::ScreenShareContent::Motion => Content::Motion,
        // "Share audio" starts at Settings › Voice › "Share sound" (off by
        // default, K35) and can be changed here for this share
        }, audio: crate::ui::modals::voice_dialogs::screen_share_saved().audio, started: false }
    }

    /// Development commands: `tab screen|window`, `pick <n>`, `start`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "tab" => self.open_tab(if arg == "window" { Kind::Window } else { Kind::Screen }),
            "pick" => {
                let n: usize = arg.parse().unwrap_or(0);
                let kind = self.tab;
                if let Some(s) = self.list(kind).get(n) {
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
            _ => {}
        }
        cx.notify();
    }

    fn list(&self, kind: Kind) -> Vec<&Shown> {
        self.sources.iter().flatten().filter(|s| s.source.kind == kind).collect()
    }

    fn open_tab(&mut self, kind: Kind) {
        self.tab = kind;
        // a choice is always visible: the first one of the tab
        let first = self.list(kind).first().map(|s| s.source.id);
        if self.chosen.is_none_or(|(k, _)| k != kind)
            && let Some(id) = first
        {
            self.chosen = Some((kind, id));
        }
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((kind, id)) = self.chosen else { return };
        if self.started {
            return;
        }
        self.started = true;
        let limit = self.qualities.get(self.quality).copied().unwrap_or(Limit::BASIC);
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
                if screens.len() > 1 {
                    let n = screens.iter().position(|x| x.source.id == s.id).unwrap_or(0) + 1;
                    tf("Screen {0}", &[arg(n.to_string())])
                } else {
                    t("Entire screen").into_owned()
                }
            }
            Kind::Window if s.title.trim().is_empty() => t("Untitled window").into_owned(),
            Kind::Window => s.title.clone(),
        }
    }

    fn card(&self, s: &Shown, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.chosen == Some((s.source.kind, s.source.id));
        let glyph = if s.source.kind == Kind::Screen { "monitor" } else { "squares-four" };
        let key = (s.source.kind, s.source.id);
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
            .border_1()
            .border_color(tok::border_subtle())
            .when(chosen, |d| d.border_2().border_color(tok::accent()))
            .child(match &s.thumb {
                Some(t) => img(t.clone()).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                None => icon(glyph, 32., tok::fg_muted()).into_any_element(),
            });
        // (lane polish3) the chosen one shows by its accent border only: no
        // check circle (Maher's rule, docs/design/README.md)
        let fg = if chosen { tok::fg_primary() } else { tok::fg_secondary() };
        v_flex()
            .id(SharedString::from(format!("share-source:{}", s.source.id)))
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .p(px(6.))
            .rounded(px(12.))
            .cursor_pointer()
            .text_color(fg)
            .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
            .child(preview)
            .child(
                crate::ui::kit::hrow()
                    .min_w_0()
                    .gap(px(8.))
                    .px(px(2.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(px(20.))
                    .child(icon(glyph, 16., fg))
                    .child(div().min_w_0().truncate().child(self.label(&s.source))),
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

    fn choice(id: SharedString, selected: bool, child: AnyElement) -> gpui::Stateful<gpui::Div> {
        let mut tint = tok::accent();
        tint.a = 0.12;
        div()
            .id(id)
            .flex_1()
            .min_w_0()
            .min_h(px(44.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(crate::ui::kit::shape::field()))
            .border_1()
            .border_color(tok::border_subtle())
            .bg(tok::bg_input())
            .text_color(tok::fg_secondary())
            .cursor_pointer()
            .hover(|d| d.text_color(tok::fg_primary()))
            .when(selected, move |d| d.border_color(tok::accent()).bg(tint).text_color(tok::fg_primary()))
            .child(child)
    }
}

impl Render for Picker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rtl = crate::ui::is_rtl();
        // tabs
        let mut tabs = crate::ui::kit::hrow().gap(px(24.)).border_b_1().border_color(tok::border_subtle());
        for (kind, name, glyph) in [(Kind::Screen, t("Screens"), "monitor"), (Kind::Window, t("Windows"), "squares-four")] {
            let selected = self.tab == kind;
            let fg = if selected { tok::fg_primary() } else { tok::fg_muted() };
            let count = self.list(kind).len();
            tabs = tabs.child(
                crate::ui::kit::hrow()
                    .id(SharedString::from(format!("share-tab:{kind:?}")))
                    .relative()
                    .min_h(px(40.))
                    .gap(px(8.))
                    .px(px(2.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .cursor_pointer()
                    .hover(|d| d.text_color(tok::fg_secondary()))
                    .child(icon(glyph, 18., fg))
                    .child(name.into_owned())
                    .child(
                        div()
                            .min_w(px(20.))
                            .px(px(6.))
                            .rounded_full()
                            .bg(tok::nav_hover())
                            .text_color(tok::fg_muted())
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_center()
                            .child(count.to_string()),
                    )
                    .when(selected, |d| d.child(div().absolute().left_0().right_0().bottom(px(-1.)).h(px(2.)).rounded_t(px(2.)).bg(tok::accent())))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.open_tab(kind);
                        cx.notify();
                    })),
            );
        }

        // the previews
        let shown = self.list(self.tab);
        let body = if self.sources.is_none() {
            div().h(px(356.)).flex().items_center().justify_center().text_color(tok::fg_muted()).child(t("Loading…").into_owned()).into_any_element()
        } else if shown.is_empty() {
            let text = if self.tab == Kind::Screen {
                t("No screen can be shared right now.")
            } else {
                t("No open window can be shared right now. Open the app you want to show, then try again.")
            };
            v_flex()
                .h(px(356.))
                .items_center()
                .justify_center()
                .gap(px(12.))
                .p(px(24.))
                .rounded(px(12.))
                .bg(tok::box_bg())
                .text_color(tok::fg_muted())
                .text_size(px(14.))
                .line_height(px(20.))
                .child(
                    div()
                        .size(px(48.))
                        .flex()
                        .items_center()
                        .justify_center()
                        // bare icon, no filled circle (Maher 2026-12-15)
                        .child(icon(if self.tab == Kind::Screen { "monitor" } else { "squares-four" }, 24., tok::fg_muted())),
                )
                .child(div().text_center().child(text.into_owned()))
                .into_any_element()
        } else {
            let cols = if shown.len() <= 2 { 2 } else { 3 };
            let ids: Vec<(Kind, u64)> = shown.iter().map(|s| (s.source.kind, s.source.id)).collect();
            let mut grid = v_flex().id("share-grid").h(px(356.)).gap(px(8.)).overflow_y_scroll();
            for row in ids.chunks(cols) {
                let mut r = crate::ui::kit::hrow().gap(px(8.)).items_start();
                for key in row {
                    if let Some(s) = self.sources.iter().flatten().find(|s| (s.source.kind, s.source.id) == *key) {
                        r = r.child(self.card(s, cx));
                    }
                }
                for _ in row.len()..cols {
                    r = r.child(div().flex_1());
                }
                grid = grid.child(r);
            }
            if self.tab == Kind::Window {
                grid = grid.child(
                    div().px(px(8.)).pt(px(4.)).pb(px(2.)).text_color(tok::fg_muted()).text_size(px(13.)).line_height(px(18.)).child(crate::ui::dir_text::says(t("A minimised window is not listed. Open it first."))),
                );
            }
            grid.into_any_element()
        };

        // quality and "optimise for"
        let label = |s: &str| div().when(rtl, |d| d.text_right()).text_color(tok::fg_muted()).text_size(px(12.)).font_weight(FontWeight::SEMIBOLD).line_height(px(16.)).child(t(s).into_owned());
        let quality = if self.qualities.len() > 1 {
            let mut row = crate::ui::kit::hrow().gap(px(6.));
            for (i, q) in self.qualities.iter().enumerate() {
                let name = q.label();
                let (size, rate) = name.split_once(" · ").map(|(a, b)| (a.to_owned(), Some(b.to_owned()))).unwrap_or((name.clone(), None));
                let child = v_flex()
                    .items_center()
                    .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).child(size))
                    .children(rate.map(|r| div().text_size(px(11.)).child(r)))
                    .into_any_element();
                row = row.child(Self::choice(SharedString::from(format!("share-q:{i}")), self.quality == i, child).on_click(cx.listener(move |p, _, _, cx| {
                    p.quality = i;
                    cx.notify();
                })));
            }
            row.into_any_element()
        } else {
            crate::ui::kit::hrow()
                .gap(px(8.))
                .min_h(px(44.))
                .text_color(tok::fg_secondary())
                .text_size(px(13.))
                .child(icon("monitor", 16., tok::fg_muted()))
                .child(self.qualities.first().map(|q| q.label()).unwrap_or_default())
                .into_any_element()
        };
        let mut contents = crate::ui::kit::hrow().gap(px(6.));
        for (value, name, glyph) in [(Content::Detail, t("Text and slides"), "text-aa"), (Content::Motion, t("Video and games"), "game-controller")] {
            let selected = self.content == value;
            let child = crate::ui::kit::hrow()
                .gap(px(6.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(icon(glyph, 18., tok::fg_muted()))
                .child(div().truncate().child(name.into_owned()))
                .into_any_element();
            contents = contents.child(Self::choice(SharedString::from(format!("share-c:{value:?}")), selected, child).on_click(cx.listener(move |p, _, _, cx| {
                p.content = value;
                cx.notify();
            })));
        }
        // the sound of the computer (Windows only: the system's loopback)
        let sound = zrzur_voice::loopback::supported().then(|| {
            let me = cx.entity().downgrade();
            let p = crate::ui::colors(cx);
            crate::ui::kit::hrow()
                .gap(px(12.))
                .px(px(16.))
                .py(px(12.))
                .border_t_1()
                .border_color(tok::border_subtle())
                .child(div().flex_none().size(px(36.)).flex().items_center().justify_center().child(icon("speaker-high", 18., tok::fg_secondary())))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .when(rtl, |d| d.items_end())
                        .child(div().text_color(tok::fg_primary()).text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).line_height(px(20.)).child(t("Share audio").into_owned()))
                        .child(div().text_color(tok::fg_muted()).text_size(px(13.)).line_height(px(18.)).child(crate::ui::dir_text::says(t("Others hear what plays on your computer.")))),
                )
                .child(crate::ui::settings::parts::toggle(&p, "share-audio", self.audio, move |on, _, cx| {
                    let _ = me.update(cx, |picker, cx| {
                        picker.audio = on;
                        cx.notify();
                    });
                }))
        });
        let panel = v_flex().rounded(px(crate::ui::kit::shape::card())).bg(tok::box_bg()).border_1().border_color(tok::border_subtle()).child(
            crate::ui::kit::hrow()
                .gap(px(16.))
                .px(px(16.))
                .py(px(14.))
                .items_start()
                .child(v_flex().flex_1().min_w_0().gap(px(8.)).child(label("Quality")).child(quality))
                .child(v_flex().flex_1().min_w_0().gap(px(8.)).child(label("Optimise for")).child(contents)),
        )
        .children(sound);

        let can_start = self.chosen.is_some() && !self.started;
        v_flex()
            .gap(px(16.))
            .child(
                div()
                    .w_full()
                    .when(rtl, |d| d.text_right().pl(px(32.)))
                    .when(!rtl, |d| d.pr(px(32.)))
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_primary())
                    .child(t("Share your screen").into_owned()),
            )
            .child(tabs)
            .child(body)
            .child(panel)
            .child(
                crate::ui::kit::hrow()
                    .justify_end()
                    .gap(px(8.))
                    .child(Button::new("share-cancel").ghost().label(t("Cancel").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("share-start")
                            .primary()
                            .label(t("Start sharing").into_owned())
                            .disabled(!can_start)
                            .on_click(cx.listener(|p, _, window, cx| p.start(window, cx))),
                    ),
            )
    }
}
