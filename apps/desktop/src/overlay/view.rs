//! What the overlay window draws: a 1:1 port of the desktop app's
//! `pages/overlay.html` (its colours, sizes and layout), in GPUI.
//!
//! Closed: only the pinned widgets with something to show. Open: the
//! screen dims (a click there goes back to the game), the call's bar at the
//! top, the way back in the top corner with the key under it, and every
//! widget with its label chip (drag it) and pin.

use gpui::{
    AppContext as _, Focusable as _, AnyElement, Context, Entity, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ObjectFit,
    ParentElement, Point, Pixels, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    Window, div, img, prelude::FluentBuilder, px, rgb, rgba,
};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
    slider::{Slider, SliderEvent, SliderState},
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::config::{HEAD, places};
use super::{Overlay, Person, Toast};
use crate::ui::is_rtl;

// the overlay page's colours (dark, quiet, never louder than the game)
fn surface() -> Hsla {
    rgba(0x111214eb).into()
}
fn surface_soft() -> Hsla {
    rgba(0x111214c7).into()
}
fn raised() -> Hsla {
    rgb(0x2b2d31).into()
}
fn raised_hover() -> Hsla {
    rgb(0x35373c).into()
}
fn line() -> Hsla {
    rgba(0xffffff12).into()
}
fn outline() -> Hsla {
    rgba(0xffffff52).into()
}
fn fg() -> Hsla {
    rgb(0xf2f3f5).into()
}
fn fg2() -> Hsla {
    rgb(0xb5bac1).into()
}
fn fg3() -> Hsla {
    rgb(0x949ba4).into()
}
fn green() -> Hsla {
    rgb(0x23a55a).into()
}
fn red() -> Hsla {
    rgb(0xf23f42).into()
}
fn accent() -> Hsla {
    rgb(0xe0195f).into()
}

/// A row that mirrors in right-to-left
fn hrow() -> gpui::Div {
    div().flex().flex_row().items_center().when(is_rtl(), |d| d.flex_row_reverse())
}

fn label_of(name: &str) -> String {
    match name {
        "voice" => t("Voice").into_owned(),
        "notifications" => t("Notifications").into_owned(),
        "activity" => t("Activity").into_owned(),
        "video" => t("Video").into_owned(),
        "streams" => t("Screen share").into_owned(),
        _ => t("Chat").into_owned(),
    }
}

pub struct OverlayView {
    overlay: Entity<Overlay>,
    focus: FocusHandle,
    want_focus: bool,
    input: Entity<InputState>,
    input_channel: Option<String>,
    scroll: ScrollHandle,
    /// The widget being dragged and where the mouse grabbed it
    drag: Option<(&'static str, Point<Pixels>)>,
    drag_at: Option<Point<Pixels>>,
    /// The widget whose settings are open (the gear), with its opacity slider
    menu: Option<(&'static str, Entity<SliderState>, gpui::Subscription)>,
    /// Someone's volume (a click on them, open): who, their name, where, the slider
    volume: Option<(String, String, Point<Pixels>, Entity<SliderState>, gpui::Subscription)>,
    /// The minute shown for what you play (drawn again when it moves)
    _subs: Vec<gpui::Subscription>,
}

impl OverlayView {
    pub fn new(overlay: Entity<Overlay>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![cx.subscribe_in(&input, window, |this: &mut Self, input, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                let text = input.read(cx).value().trim().to_owned();
                if text.is_empty() {
                    return;
                }
                let o = this.overlay.read(cx);
                if let Some(ch) = o.chat_target() {
                    let state = o.state().clone();
                    state.update(cx, |s, cx| s.send_message(&ch, &text, vec![], cx));
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                    this.scroll.scroll_to_bottom();
                }
            }
        })];
        Self {
            overlay,
            focus: cx.focus_handle(),
            want_focus: false,
            input,
            input_channel: None,
            scroll: ScrollHandle::new(),
            drag: None,
            drag_at: None,
            menu: None,
            volume: None,
            _subs: subs,
        }
    }

    /// The overlay opened or closed: the keyboard to the chat line
    pub fn opened(&mut self, open: bool, cx: &mut Context<Self>) {
        self.want_focus = open;
        self.drag = None;
        self.menu = None;
        self.volume = None;
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    fn ctl(
        &self,
        id: &'static str,
        icon: L,
        tip: String,
        tone: Option<(Hsla, Hsla)>,
        on: impl Fn(&mut Overlay, &mut Context<Overlay>) + 'static,
    ) -> AnyElement {
        let o = self.overlay.clone();
        let (bg, color) = tone.unwrap_or((raised(), fg2()));
        let hover = if tone.is_some() { bg.opacity(1.0).blend(rgba(0x0000001f).into()) } else { raised_hover() };
        div()
            .id(id)
            .w(px(if id == "leave" { 52. } else { 44. }))
            .h(px(36.))
            .rounded(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .bg(bg)
            .text_color(color)
            .cursor_pointer()
            .hover(move |d| d.bg(hover).text_color(if tone.is_some() { color } else { fg() }))
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
            .on_click(move |_, _, cx| o.update(cx, |o, cx| on(o, cx)))
            .child(Icon::new(icon).size(px(20.)))
            .into_any_element()
    }

    /// The call's bar (open): controls and "Voice connected · where"
    fn bar(&self, o: &Overlay) -> AnyElement {
        let s = &o.snap;
        let state = o.state().clone();
        let st2 = state.clone();
        let mute = self.ctl(
            "mute",
            if s.muted { L::MicOff } else { L::Mic },
            if s.muted { t("Unmute") } else { t("Mute") }.into_owned(),
            s.muted.then(|| (rgba(0xf23f4224).into(), red())),
            move |_, cx| crate::voice::toggle_mute(&state, cx),
        );
        let deafen = self.ctl(
            "deafen",
            if s.deafened { L::HeadphoneOff } else { L::Headphones },
            if s.deafened { t("Undeafen") } else { t("Deafen") }.into_owned(),
            s.deafened.then(|| (rgba(0xf23f4224).into(), red())),
            move |_, cx| crate::voice::toggle_deafen(&st2, cx),
        );
        let sharing = s.sharing;
        let st3 = o.state().clone();
        let share = self.ctl(
            "share",
            if sharing { L::ScreenShareOff } else { L::ScreenShare },
            if sharing { t("Stop sharing") } else { t("Share screen") }.into_owned(),
            sharing.then(|| (rgba(0x23a55a29).into(), rgb(0x4bd27f).into())),
            move |o, cx| {
                if sharing {
                    crate::voice::stop_share(cx);
                } else {
                    // the screen picker lives in the main window
                    o.open_app(cx);
                    crate::ui::voice::screen::toggle(&st3, cx);
                }
            },
        );
        let open_app = self.ctl("open-app", L::ExternalLink, t("Open Zrzur").into_owned(), None, |o, cx| o.open_app(cx));
        let leave = self.ctl(
            "leave",
            L::PhoneOff,
            t("Disconnect").into_owned(),
            Some((rgb(0xda373c).into(), gpui::white())),
            |_, cx| crate::voice::leave(cx),
        );
        let group = |a: Vec<AnyElement>| hrow().gap(px(2.)).p(px(2.)).rounded(px(9.)).bg(rgba(0xffffff08)).children(a);
        let connected = if s.connected { t("Voice connected") } else { t("Connecting…") };
        let where_ = if s.server_name.is_empty() { s.call_name.clone() } else { format!("{} / {}", s.call_name, s.server_name) };
        div()
            .id("bar")
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .pt(px(8.))
            .px(px(8.))
            .pb(px(7.))
            .rounded(px(12.))
            .bg(surface())
            .border_1()
            .border_color(line())
            .shadow_lg()
            .child(
                hrow()
                    .gap(px(6.))
                    .child(group(vec![mute, deafen]))
                    .child(group(vec![share]))
                    .child(group(vec![open_app]))
                    .child(leave),
            )
            .child(
                hrow()
                    .gap(px(10.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg3())
                    .whitespace_nowrap()
                    .max_w(px(420.))
                    .child(
                        hrow()
                            .gap(px(4.))
                            .text_color(if s.connected { green() } else { rgb(0xf0b232).into() })
                            .child(Icon::new(L::Signal).size(px(13.)))
                            .child(connected.into_owned()),
                    )
                    .child(div().size(px(3.)).rounded_full().bg(fg3()).opacity(0.6))
                    .child(
                        hrow()
                            .gap(px(4.))
                            .min_w_0()
                            .child(Icon::new(L::Volume2).size(px(12.)).text_color(fg3()))
                            .child(div().min_w_0().truncate().child(where_)),
                    ),
            )
            .into_any_element()
    }

    /// Back to the game (top corner), the key under it
    fn exit(&self, o: &Overlay) -> AnyElement {
        let ov = self.overlay.clone();
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(5.))
            .child(
                div()
                    .id("back")
                    .occlude()
                    .size(px(40.))
                    .rounded(px(crate::ui::kit::shape::button())) // (lane buttons) no icon in a circle
                    .bg(surface())
                    .border_1()
                    .border_color(line())
                    .text_color(fg2())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|d| d.bg(raised_hover()).text_color(fg()))
                    .tooltip(crate::ui::kit::tooltip::tooltip(t("Back").into_owned()))
                    .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.set_open(false, cx)))
                    .child(Icon::new(L::Undo2).size(px(20.))),
            )
            .child(
                div()
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .bg(surface())
                    .text_color(fg2())
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .child(super::win::key_label(&o.config.overlay_key).to_uppercase()),
            )
            .into_any_element()
    }

    fn pic(url: Option<&String>, name: &str, size: f32, ring: bool) -> AnyElement {
        let inner: AnyElement = match url {
            Some(u) => img(SharedString::from(crate::ui::avatar::with_default_avatar(u.clone())))
                .size(px(size))
                .rounded_full()
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .text_size(px(size * 0.42))
                .font_weight(FontWeight::BOLD)
                .text_color(fg())
                .child(crate::ui::avatar::initials(name))
                .into_any_element(),
        };
        div()
            .flex_none()
            .size(px(size + 4.))
            .rounded_full()
            .border_2()
            .border_color(if ring { green() } else { gpui::transparent_black() })
            .flex()
            .items_center()
            .justify_center()
            .child(div().size(px(size)).rounded_full().bg(rgb(0x3f4147)).flex().items_center().justify_center().child(inner))
            .into_any_element()
    }

    /// Who is in the call. Closed: only while someone else is there, only
    /// who speaks with "Only who is speaking".
    fn voice(&self, o: &Overlay, open: bool) -> Option<AnyElement> {
        let c = &o.config;
        if !o.snap.in_call {
            return open.then(|| empty_note(L::Headphones, t("You are not in a call").into_owned()));
        }
        let mut list: Vec<&Person> = o.snap.people.iter().collect();
        if !open {
            if !o.snap.people.iter().any(|p| !p.me) && !o.preview {
                return None;
            }
            if c.overlay_speaking_only {
                list.retain(|p| p.speaking);
            }
        }
        let size = if c.overlay_big_avatars { 32. } else { 24. };
        let names = c.overlay_names;
        let rows = list.into_iter().take(25).map(|p| {
            let show_name = open || names == 0 || (names == 1 && p.speaking);
            let state = o.state().clone();
            let id = p.id.clone();
            let me = p.me;
            hrow()
                .id(SharedString::from(format!("person-{}", p.id)))
                .gap(px(6.))
                .max_w(px(260.))
                .when(open && !me, |d| {
                    let name = p.name.clone();
                    d.cursor_pointer().on_click(move |ev, _, cx| {
                        // their volume for you (the overlay page's `#volume`)
                        let _ = &state;
                        open_volume(id.clone(), name.clone(), ev.position(), cx);
                    })
                })
                .child(Self::pic(p.avatar.as_ref(), &p.name, size, p.speaking))
                .when(show_name, |d| {
                    d.child(
                        hrow()
                            .gap(px(5.))
                            .min_w_0()
                            .h(px(size - 2.))
                            .px(px(8.))
                            .rounded(px(6.))
                            .bg(surface_soft())
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if p.speaking { gpui::white() } else { fg() })
                            .child(div().min_w_0().truncate().child(p.name.clone()))
                            .when(p.muted, |d| d.child(Icon::new(L::MicOff).size(px(13.)).text_color(red())))
                            .when(p.deafened, |d| d.child(Icon::new(L::HeadphoneOff).size(px(13.)).text_color(red())))
                            .when(p.camera, |d| d.child(Icon::new(L::Video).size(px(13.)).text_color(fg2())))
                            .when(p.live, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .px(px(5.))
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(rgb(0xed2b42))
                                        .text_color(gpui::white())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::EXTRA_BOLD)
                                        .child(zrzur_i18n::t_ctx("tournament status", "Live").to_uppercase()), // (lane sweep) the web msgid with Arabic
                                )
                            }),
                    )
                })
        });
        Some(div().flex().flex_col().gap(px(4.)).children(rows).into_any_element())
    }

    fn toasts(&self, o: &Overlay, open: bool) -> Option<AnyElement> {
        if o.toasts.is_empty() {
            return open.then(|| empty_note(L::Bell, t("Nothing right now.").into_owned()));
        }
        let rows = o.toasts.iter().map(|t: &Toast| {
            let ov = self.overlay.clone();
            let id = t.id;
            hrow()
                .id(SharedString::from(format!("toast-{}", t.id)))
                .items_start()
                .gap(px(10.))
                .w(px(300.))
                .px(px(11.))
                .py(px(9.))
                .rounded(px(8.))
                .bg(surface())
                .shadow_md()
                .when(open, |d| {
                    d.cursor_pointer().hover(|d| d.bg(rgb(0x1e1f22))).on_click(move |_, _, cx| ov.update(cx, |o, cx| o.open_toast(id, cx)))
                })
                .child(Self::pic(t.avatar.as_ref(), &t.title, 32., false))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(is_rtl(), |d| d.text_right())
                        .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(fg()).truncate().child(t.title.clone()))
                        .child(div().text_size(px(12.5)).text_color(fg2()).text_ellipsis().line_clamp(2).child(t.body.clone())),
                )
        });
        Some(div().flex().flex_col().gap(px(6.)).children(rows).into_any_element())
    }

    /// What you play (the activity of `activity.rs`)
    fn activity(&self, open: bool, cx: &gpui::App) -> Option<AnyElement> {
        let a = super::activity::get(cx)?;
        let a = a.read(cx);
        let Some(game) = a.detected.as_ref() else {
            return open.then(|| empty_note(L::Gamepad2, t("Detecting now: nothing running").into_owned()));
        };
        let mins = a.since.as_ref().map(|s| s.1.elapsed().as_secs() / 60).unwrap_or(0);
        let elapsed = format!("{}:{:02}", mins / 60, mins % 60);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .w(px(260.))
                .pt(px(10.))
                .px(px(12.))
                .pb(px(12.))
                .rounded(px(10.))
                .bg(surface())
                .when(is_rtl(), |d| d.text_right())
                .child(div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(fg2()).child(zrzur_i18n::t_ctx("activity", "Playing").into_owned())) // (lane sweep) the web msgid has the "activity" context
                .child(
                    hrow()
                        .gap(px(10.))
                        .child(
                            div()
                                .size(px(44.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(fg2())
                                // no game picture: the bare pad, no tile (Maher 2026-12-15)
                                .child(Icon::new(L::Gamepad2).size(px(24.))),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .child(div().text_size(px(13.5)).font_weight(FontWeight::BOLD).text_color(fg()).truncate().child(game.name.clone()))
                                .child(
                                    hrow()
                                        .gap(px(4.))
                                        .mt(px(2.))
                                        .text_color(green())
                                        .font_family(crate::theme::MONO_FONT)
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(Icon::new(L::Gamepad2).size(px(13.)))
                                        .child(elapsed),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The call's room (or a clicked message's chat): the last 40 messages
    /// and a line to write in (open)
    fn chat(
        &mut self,
        ch: String,
        call_name: String,
        state: Entity<crate::state::AppState>,
        open: bool,
        screen_h: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (title, server, empty) = {
            let st = state.read(cx);
            let (title, server) = match st.store.channels.get(&ch) {
                Some(zrzur_core::models::Channel::TextChannel { name, server, .. }) => (name.clone(), Some(server.clone())),
                Some(zrzur_core::models::Channel::Group { name, .. }) => (name.clone(), None),
                _ => (call_name, None),
            };
            (title, server, st.store.messages.get(&ch).is_none_or(|m| m.by_id.is_empty()))
        };
        if empty && !open {
            return None;
        }
        if self.input_channel.as_deref() != Some(ch.as_str()) {
            let ph = crate::ui::tf("Message {0}", &[crate::ui::arg(&title)]).to_string();
            self.input.update(cx, |s, cx| s.set_placeholder(ph, window, cx));
            self.input_channel = Some(ch.clone());
        }
        let st = state.read(cx);
        let msgs: Vec<&zrzur_core::models::Message> = st
            .store
            .messages
            .get(&ch)
            .map(|m| m.by_id.values().rev().take(40).collect::<Vec<_>>().into_iter().rev().collect())
            .unwrap_or_default();
        let me = st.store.me.clone();
        let mut last_author: Option<&str> = None;
        let mut rows: Vec<AnyElement> = Vec::new();
        for m in &msgs {
            let cont = last_author == Some(m.author.as_str());
            last_author = Some(m.author.as_str());
            // `Message.username`: masquerade, webhook, person
            let name = crate::ui::people::message_name(&st.store, m, server.as_deref());
            let mine = me.as_deref() == Some(m.author.as_str());
            let text = m.content.clone().unwrap_or_default();
            rows.push(
                hrow()
                    .items_start()
                    .gap(px(10.))
                    .px(px(4.))
                    .pt(px(if cont { 0. } else { 4. }))
                    .pb(px(4.))
                    .rounded(px(6.))
                    .child(if cont {
                        div().w(px(36.)).flex_none().into_any_element()
                    } else {
                        Self::pic(crate::ui::avatar::message_avatar(st, m, server.as_deref()).as_ref(), &name, 32., false)
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(is_rtl(), |d| d.text_right())
                            .when(!cont, |d| {
                                d.child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .text_size(px(13.))
                                        .truncate()
                                        .text_color(if mine { rgb(0xff7aa6).into() } else { fg() })
                                        .child(name),
                                )
                            })
                            .child(div().text_size(px(13.)).text_color(rgb(0xdbdee1)).child(text)),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(div().p(px(12.)).text_size(px(12.)).text_color(fg3()).child(t("No messages yet").into_owned()).into_any_element());
        }
        let ov = self.overlay.clone();
        let height = (520f32).min(screen_h * 0.62);
        Some(
            div()
                .flex()
                .flex_col()
                .w(px(380.))
                .h(px(height))
                .rounded(px(10.))
                .bg(surface())
                .overflow_hidden()
                .child(
                    hrow()
                        .gap(px(8.))
                        .h(px(40.))
                        .px(px(10.))
                        .border_b_1()
                        .border_color(line())
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(13.))
                        .text_color(fg())
                        .child(div().flex_1().min_w_0().truncate().when(is_rtl(), |d| d.text_right()).child(title))
                        .when(open, |d| {
                            d.child(
                                div()
                                    .id("chat-open")
                                    .size(px(28.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(fg2())
                                    .cursor_pointer()
                                    .hover(|d| d.bg(raised_hover()).text_color(fg()))
                                    .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.open_app(cx)))
                                    .child(Icon::new(L::ExternalLink).size(px(16.))),
                            )
                        }),
                )
                .child(
                    div()
                        .id("messages")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .px(px(10.))
                        .py(px(8.))
                        .flex()
                        .flex_col()
                        .children(rows),
                )
                .when(open, |d| {
                    d.child(
                        div().px(px(10.)).pb(px(10.)).child(
                            div()
                                .rounded(px(8.))
                                .bg(rgb(0x383a40))
                                .px(px(12.))
                                .py(px(6.))
                                .text_color(fg())
                                .child(Input::new(&self.input).appearance(false)),
                        ),
                    )
                })
                .into_any_element(),
        )
    }
}

fn empty_note(icon: L, text: String) -> AnyElement {
    hrow()
        .justify_center()
        .gap(px(8.))
        .min_w(px(200.))
        .px(px(16.))
        .py(px(14.))
        .rounded(px(10.))
        .border_1()
        .border_dashed()
        .border_color(rgba(0xffffff2e))
        .bg(surface_soft())
        .text_color(fg3())
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(Icon::new(icon).size(px(16.)))
        .child(text)
        .into_any_element()
}

/// How often the overlay was drawn (`overlay state`; a closed overlay
/// should only draw when what it shows changes)
pub static RENDERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        RENDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let overlay = self.overlay.clone();
        if self.want_focus && overlay.read(cx).open {
            self.want_focus = false;
            let f = self.input.read(cx).focus_handle(cx);
            f.focus(window, cx);
        }
        let o = overlay.read(cx);
        let open = o.open;
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let rects = places(&o.config, w, h);
        let mut root = div()
            .id("overlay")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .font_family(crate::theme::UI_FONT)
            .text_size(px(13.))
            .text_color(fg())
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    this.overlay.update(cx, |o, cx| o.set_open(false, cx));
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, _, cx| {
                if this.drag.is_some() {
                    this.drag_at = Some(ev.position);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseUpEvent, window, cx| {
                    let Some((name, grab)) = this.drag.take() else { return };
                    this.drag_at = None;
                    let size = window.viewport_size();
                    let (w, h) = (f32::from(size.width), f32::from(size.height));
                    let x = f32::from(ev.position.x - grab.x).max(0.) / w.max(1.);
                    let y = f32::from(ev.position.y - grab.y).max(0.) / h.max(1.);
                    this.overlay.update(cx, |o, cx| {
                        o.change(
                            |c| {
                                c.change_widget(name, |wd| {
                                    wd.x = x;
                                    wd.y = y;
                                })
                            },
                            cx,
                        )
                    });
                    cx.notify();
                }),
            );
        if open {
            let ov = overlay.clone();
            root = root.child(
                div()
                    .id("shade")
                    .absolute()
                    .inset_0()
                    .bg(rgba(0x0000006b))
                    .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.set_open(false, cx))),
            );
        }
        let chat_info = (o.open || o.config.widget("chat").pinned)
            .then(|| o.chat_target().map(|ch| (ch, o.snap.call_name.clone(), o.state().clone())))
            .flatten();
        let mut widgets: Vec<AnyElement> = Vec::new();
        for (name, r) in &rects {
            let wd = o.config.widget(name);
            if !open && !wd.pinned {
                continue;
            }
            let body = match *name {
                "voice" => self.voice(o, open),
                "notifications" => self.toasts(o, open),
                "activity" => self.activity(open, cx),
                "video" => self.videos(o, false, open, cx),
                "streams" => self.videos(o, true, open, cx),
                _ => None,
            };
            if let Some(body) = body {
                widgets.push(self.frame(name, *r, wd.pinned, wd.opacity, open, body));
            }
        }
        // the chat (it needs `&mut self` for its line)
        if let Some((ch, call_name, state)) = chat_info
            && let Some((_, r)) = rects.iter().find(|(n, _)| *n == "chat")
        {
            let wd = overlay.read(cx).config.widget("chat");
            if let Some(body) = self.chat(ch, call_name, state, open, h, window, cx) {
                widgets.push(self.frame("chat", *r, wd.pinned, wd.opacity, open, body));
            }
        }
        let o = overlay.read(cx);
        root = root.children(widgets);
        if open {
            if let Some(menu) = self.widget_menu(o, &rects) {
                root = root.child(menu);
            }
            if let Some(vol) = self.volume_pop(cx) {
                root = root.child(vol);
            }
            if o.snap.in_call {
                root = root.child(div().absolute().top(px(20.)).left_0().right_0().flex().justify_center().child(self.bar(o)));
            }
            root = root.child(div().absolute().top(px(20.)).right(px(22.)).child(self.exit(o)));
        }
        root
    }
}

impl OverlayView {
    /// A widget: its label chip and pin (open), the body at its opacity
    fn frame(&self, name: &'static str, r: super::config::Rect, pinned: bool, opacity: f32, open: bool, body: AnyElement) -> AnyElement {
        let (x, y) = match (self.drag, self.drag_at) {
            (Some((n, grab)), Some(at)) if n == name => (f32::from(at.x - grab.x), f32::from(at.y - grab.y)),
            _ => (r.x, r.y),
        };
        let dragging = self.drag.is_some_and(|(n, _)| n == name);
        let ov = self.overlay.clone();
        let rx = r.x;
        let ry = r.y;
        let label = hrow()
            .gap(px(4.))
            .h(px(HEAD - 6.))
            .child(
                div()
                    .id(SharedString::from(format!("chip-{name}")))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded_full()
                    .bg(surface())
                    .text_color(fg())
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .whitespace_nowrap()
                    .cursor_grab()
                    .child(label_of(name)),
            )
            .child(
                div()
                    .id(SharedString::from(format!("pin-{name}")))
                    .size(px(22.))
                    .rounded(px(6.)) // (lane buttons) no icon in a circle
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(if pinned { accent() } else { surface() })
                    .text_color(if pinned { gpui::white() } else { fg2() })
                    .cursor_pointer()
                    .tooltip(move |window, cx| {
                        crate::ui::kit::tooltip::tooltip(if pinned { t("Unpin") } else { t("Pin") }.into_owned())(window, cx)
                    })
                    .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.change(|c| c.change_widget(name, |w| w.pinned = !w.pinned), cx)))
                    .child(Icon::new(if pinned { L::PinOff } else { L::Pin }).size(px(13.))),
            )
            .child({
                // its settings (the overlay page's gear)
                let ov2 = self.overlay.clone();
                let gear_id = SharedString::from(format!("overlay-gear-{name}"));
                div()
                    .id(SharedString::from(format!("gear-{name}")))
                    .relative()
                    .size(px(22.))
                    .rounded(px(6.)) // (lane buttons) no icon in a circle
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(surface())
                    .text_color(fg2())
                    .cursor_pointer()
                    .hover(|d| d.text_color(fg()))
                    .tooltip(crate::ui::kit::tooltip::tooltip(t("Settings").into_owned()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        let Some(v) = ov2.read(cx).view.clone() else { return };
                        v.update(cx, |v, cx| v.toggle_menu(name, window, cx));
                    })
                    // (lane fixQ) the settings gear turns on hover, as every gear does
                    .child(crate::ui::kit::alive::layer(gear_id.clone(), crate::ui::kit::alive::GEAR, |pose| {
                        Icon::new(L::Settings).size(px(13.)).transform(pose.transformation()).into_any_element()
                    }))
                    .child(crate::ui::kit::alive::sensor(gear_id))
            });
        let label = label.on_mouse_down(MouseButton::Left, grab(name, rx, ry));
        div()
            .id(SharedString::from(format!("widget-{name}")))
            .absolute()
            .left(px(x))
            .top(px(y))
            .flex()
            .flex_col()
            .when(is_rtl(), |d| d.items_end())
            .gap(px(6.))
            .p(px(5.))
            .rounded(px(12.))
            .border_1()
            .when(open, |d| d.occlude().border_dashed().border_color(if dragging { fg() } else { outline() }))
            .when(!open, |d| d.border_color(gpui::transparent_black()))
            .when(open, |d| d.child(label))
            .child(div().opacity(if open { 1. } else { opacity }).child(body))
            .into_any_element()
    }
}

/// Start dragging a widget by its label (open)
fn grab(name: &'static str, rx: f32, ry: f32) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
    move |ev, _window, cx| {
        let Some(o) = super::get(cx) else { return };
        let Some(v) = o.read(cx).view.clone() else { return };
        let grab = gpui::point(ev.position.x - px(rx), ev.position.y - px(ry));
        v.update(cx, |v, cx| {
            v.drag = Some((name, grab));
            v.drag_at = Some(ev.position);
            cx.notify();
        });
    }
}

/// Open someone's volume next to the mouse
pub(super) fn open_volume(id: String, name: String, at: Point<Pixels>, cx: &mut gpui::App) {
    let Some(o) = super::get(cx) else { return };
    let Some(v) = o.read(cx).view.clone() else { return };
    let now = crate::voice::get(cx).map(|v| v.read(cx).volume(&id)).unwrap_or(1.);
    v.update(cx, |v, cx| {
        let slider = cx.new(|_| SliderState::new().min(0.).max(200.).step(5.).default_value((now * 100.).round()));
        let who = id.clone();
        let sub = cx.subscribe(&slider, move |_, _, ev: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = ev {
                crate::voice::set_volume(&who, val.start() / 100., cx);
                cx.notify();
            }
        });
        v.menu = None;
        v.volume = Some((id, name, at, slider, sub));
        cx.notify();
    });
}

impl OverlayView {
    pub(super) fn toggle_menu(&mut self, name: &'static str, _window: &mut Window, cx: &mut Context<Self>) {
        self.volume = None;
        if self.menu.as_ref().is_some_and(|(n, ..)| *n == name) {
            self.menu = None;
            cx.notify();
            return;
        }
        let now = self.overlay.read(cx).config.widget(name).opacity;
        let slider = cx.new(|_| SliderState::new().min(20.).max(100.).step(5.).default_value((now * 100.).round()));
        let ov = self.overlay.clone();
        let sub = cx.subscribe(&slider, move |_, _, ev: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = ev {
                let op = (val.start() / 100.).clamp(0.2, 1.);
                ov.update(cx, |o, cx| o.change(|c| c.change_widget(name, |w| w.opacity = op), cx));
            }
        });
        self.menu = Some((name, slider, sub));
        cx.notify();
    }

    /// The gear's menu (`drawMenu`): the voice list's choices, new
    /// messages on or off, the video size, the opacity (not the chat), and
    /// everything back to its usual place
    fn widget_menu(&self, o: &Overlay, rects: &[(&'static str, super::config::Rect)]) -> Option<AnyElement> {
        let (name, slider, _) = self.menu.as_ref()?;
        let name: &'static str = name;
        let r = rects.iter().find(|(n, _)| *n == name)?.1;
        let c = &o.config;
        let ov = self.overlay.clone();
        let check = |id: &'static str, label: String, on: bool, f: fn(&mut super::config::OverlayConfig)| {
            let ov = ov.clone();
            hrow()
                .id(id)
                .gap(px(8.))
                .py(px(4.))
                .cursor_pointer()
                .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.change(f, cx)))
                .child(
                    div()
                        .size(px(16.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(if on { accent() } else { outline() })
                        .bg(if on { accent() } else { gpui::transparent_black() })
                        .when(on, |d| d.child(Icon::new(L::Check).size(px(12.)).text_color(gpui::white()))),
                )
                .child(div().flex_1().min_w_0().child(label))
                .into_any_element()
        };
        let seg = |items: Vec<(u8, String)>, now: u8, set: std::rc::Rc<dyn Fn(u8, &mut gpui::App)>| {
            hrow().w_full().gap(px(4.)).children(items.into_iter().map(move |(v, label)| {
                let set = set.clone();
                div()
                    .id(SharedString::from(format!("seg-{v}")))
                    .flex_1()
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .text_center()
                    .bg(if v == now { accent() } else { raised() })
                    .text_color(if v == now { gpui::white() } else { fg2() })
                    .cursor_pointer()
                    .on_click(move |_, _, cx| set(v, cx))
                    .child(label)
            }))
        };
        let caption = |text: String| div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(fg3()).child(text.to_uppercase());
        let mut menu = div()
            .id("widget-menu")
            .absolute()
            .left(px(r.x))
            .top(px(r.y + HEAD))
            .w(px(250.))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .rounded(px(10.))
            .bg(rgb(0x111214))
            .border_1()
            .border_color(line())
            .occlude()
            .text_size(px(12.))
            .text_color(fg())
            .when(is_rtl(), |d| d.items_end())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().font_weight(FontWeight::BOLD).text_size(px(13.)).child(label_of(name)));
        if name == "voice" {
            let ov2 = ov.clone();
            menu = menu
                .child(caption(t("Names").into_owned()))
                .child(seg(
                    vec![(0, t("Always").into_owned()), (1, t("While speaking").into_owned()), (2, t("Never").into_owned())],
                    c.overlay_names,
                    std::rc::Rc::new(move |v, cx| ov2.update(cx, |o, cx| o.change(|c| c.overlay_names = v, cx))),
                ))
                .child(check("m-speaking", t("Only who is speaking").into_owned(), c.overlay_speaking_only, |c| {
                    c.overlay_speaking_only = !c.overlay_speaking_only
                }))
                .child(check("m-big", t("Large pictures").into_owned(), c.overlay_big_avatars, |c| c.overlay_big_avatars = !c.overlay_big_avatars));
        }
        if name == "notifications" {
            menu = menu.child(check("m-notes", t("New messages over the game").into_owned(), c.overlay_notifications, |c| {
                c.overlay_notifications = !c.overlay_notifications
            }));
        }
        if name == "video" || name == "streams" {
            let ov2 = ov.clone();
            menu = menu.child(caption(t("Size").into_owned())).child(seg(
                vec![(0, t("Medium").into_owned()), (1, t("Large").into_owned())],
                c.widget(name).size,
                std::rc::Rc::new(move |v, cx| ov2.update(cx, |o, cx| o.change(|c| c.change_widget(name, |w| w.size = v), cx))),
            ));
        }
        if name != "chat" {
            // how see-through it is while closed: an eye and the percentage
            let pct = (c.widget(name).opacity * 100.).round() as i32;
            menu = menu.child(
                hrow()
                    .w_full()
                    .gap(px(8.))
                    .child(Icon::new(L::Eye).size(px(14.)).text_color(fg2()))
                    .child(div().flex_1().child(Slider::new(slider)))
                    .child(div().w(px(40.)).text_color(fg2()).child(format!("\u{2066}{pct} %\u{2069}"))),
            );
        }
        let ov3 = ov.clone();
        menu = menu.child(div().h(px(1.)).w_full().bg(line())).child(
            div()
                .id("m-reset")
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(fg2())
                .hover(|d| d.bg(raised_hover()).text_color(fg()))
                .on_click(move |_, _, cx| ov3.update(cx, |o, cx| o.change(|c| c.moved_back(&super::config::WIDGETS), cx)))
                .child(t("Reset").into_owned()),
        );
        Some(menu.into_any_element())
    }

    /// Someone's volume (`#volume`): their name, "Volume" and the percentage, the slider
    fn volume_pop(&self, cx: &gpui::App) -> Option<AnyElement> {
        let (id, name, at, slider, _) = self.volume.as_ref()?;
        let now = crate::voice::get(cx).map(|v| v.read(cx).volume(id)).unwrap_or(1.);
        Some(
            div()
                .id("volume-pop")
                .absolute()
                .left(at.x + px(8.))
                .top(at.y + px(8.))
                .w(px(230.))
                .px(px(14.))
                .py(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(10.))
                .bg(rgb(0x111214))
                .border_1()
                .border_color(line())
                .occlude()
                .text_color(fg())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().font_weight(FontWeight::BOLD).truncate().when(is_rtl(), |d| d.text_right()).child(name.clone()))
                .child(
                    hrow()
                        .justify_between()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(fg3())
                        .child(t("Volume").to_uppercase())
                        .child(format!("\u{2066}{} %\u{2069}", (now * 100.).round() as i32)),
                )
                .child(Slider::new(slider))
                .into_any_element(),
        )
    }

    /// Cameras (`video`) or shared screens (`streams`): the pictures that
    /// arrived, each with its name; open and empty, a quiet note
    fn videos(&self, o: &Overlay, screens: bool, open: bool, cx: &gpui::App) -> Option<AnyElement> {
        let name = if screens { "streams" } else { "video" };
        let big = o.config.widget(name).size == 1;
        let (w, h) = super::config::video_tile(name, big);
        let voice = crate::voice::get(cx)?;
        let v = voice.read(cx);
        let src = if screens { zrzur_voice::VideoSource::Screen } else { zrzur_voice::VideoSource::Camera };
        let tiles: Vec<AnyElement> = o
            .snap
            .people
            .iter()
            .filter_map(|p| v.images.get(&(p.id.clone(), src)).map(|img| (p, img.clone())))
            .take(if screens { 2 } else { 4 })
            // (lane callvideo) on screen in the overlay at this size
            .inspect(|(p, _)| crate::ui::voice::views::shown(&(p.id.clone(), src), w, h))
            .map(|(p, image)| {
                div()
                    .relative()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(rgb(0x000000))
                    .when(p.speaking && !screens, |d| d.border_2().border_color(green()))
                    .child(img(image).size_full().rounded(px(8.)).object_fit(ObjectFit::Contain))
                    .child(
                        div()
                            .absolute()
                            .bottom(px(6.))
                            .when(is_rtl(), |d| d.right(px(6.)))
                            .when(!is_rtl(), |d| d.left(px(6.)))
                            .max_w(px(w - 12.))
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(surface_soft())
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(p.name.clone()),
                    )
                    .into_any_element()
            })
            .collect();
        if tiles.is_empty() {
            return open.then(|| empty_note(if screens { L::Monitor } else { L::Video }, t("Nothing right now.").into_owned()));
        }
        Some(div().flex().flex_col().gap(px(6.)).children(tiles).into_any_element())
    }
}
