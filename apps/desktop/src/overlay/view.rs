//! What the overlay window draws: a 1:1 port of the desktop app's
//! `pages/overlay.html` (its colours, sizes and layout), in GPUI.
//!
//! Closed: only the pinned widgets with something to show. Open: the
//! screen dims (a click there goes back to the game), the call's bar at the
//! top, the way back in the top corner with the key under it, and every
//! widget with its label chip (drag it) and pin.

use gpui::{
    AnyElement, AppContext as _, Context, DispatchPhase, Entity, FocusHandle, Focusable as _,
    FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement,
    Pixels, Point, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::FluentBuilder, px, rgb, rgba,
};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
    slider::{Slider, SliderEvent, SliderState},
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::config::{HEAD, places_with};
use super::{Overlay, Person, Toast};
use crate::ui::is_rtl;

/// The person's own theme, so the overlay looks like their Zrzur. A light
/// theme gets the usual dark one: light boxes over a game blind.
fn tk() -> std::sync::Arc<crate::theme::Tokens> {
    static DARK: std::sync::LazyLock<std::sync::Arc<crate::theme::Tokens>> =
        std::sync::LazyLock::new(|| {
            std::sync::Arc::new(crate::theme::Tokens::compute(&Default::default()))
        });
    let now = crate::ui::frame::tok::current();
    if now.dark { now } else { DARK.clone() }
}
fn surface() -> Hsla {
    tk().bg_sidebar.opacity(0.95)
}
fn surface_soft() -> Hsla {
    tk().bg_app.opacity(0.80)
}
/// Lists and menus: over the widgets
fn solid() -> Hsla {
    tk().bg_popover
}
/// Buttons and boxes in a box: the theme's own field, never a grey
fn raised() -> Hsla {
    tk().field_bg
}
fn raised_hover() -> Hsla {
    crate::ui::frame::mix(tk().fg_secondary, tk().field_bg, 0.14)
}
fn line() -> Hsla {
    gpui::white().opacity(0.08)
}
fn fg() -> Hsla {
    tk().fg_primary
}
fn fg2() -> Hsla {
    tk().fg_secondary
}
fn fg3() -> Hsla {
    tk().fg_muted
}
fn green() -> Hsla {
    tk().presence_online
}
fn red() -> Hsla {
    tk().danger
}
fn accent() -> Hsla {
    tk().accent_fill
}

/// The overlay's boxes: one radius, a hairline, light from above, depth
const ROUND: f32 = 14.;
fn plate(bg: Hsla) -> gpui::Div {
    let shadow = |color: Hsla, y: f32, blur: f32, inset: bool| gpui::BoxShadow {
        color,
        offset: gpui::point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset,
    };
    div()
        .rounded(px(ROUND))
        .bg(bg)
        .border_1()
        .border_color(line())
        .shadow(vec![
            shadow(gpui::white().opacity(0.07), 1., 0., true),
            shadow(gpui::black().opacity(0.42), 10., 28., false),
        ])
}

/// A key as it looks on the keyboard
fn keycap(text: String) -> gpui::Div {
    div()
        .flex_none()
        .px(px(7.))
        .h(px(20.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .bg(raised())
        .shadow(crate::ui::kit::button::neutral_edge(None, &tk()))
        .text_color(fg())
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .whitespace_nowrap()
        .child(format!("\u{2066}{text}\u{2069}"))
}

/// Which corners a button of the bar rounds: alone, or one half of two
#[derive(Clone, Copy, PartialEq)]
enum Half {
    Whole,
    /// the button, with its arrow after it
    First,
    /// the arrow
    Second,
}
impl Half {
    fn round<E: Styled>(self, e: E) -> E {
        let (out, inner) = (px(11.), px(3.));
        // after = the right side, except in right-to-left
        match (self, is_rtl()) {
            (Half::Whole, _) => e.rounded(out),
            (Half::First, false) | (Half::Second, true) => e.rounded_l(out).rounded_r(inner),
            _ => e.rounded_r(out).rounded_l(inner),
        }
    }
}

/// A row that mirrors in right-to-left
fn hrow() -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .when(is_rtl(), |d| d.flex_row_reverse())
}

fn label_of(name: &str) -> String {
    match name {
        "voice" => t("Voice").into_owned(),
        "notifications" => t("Notifications").into_owned(),
        "activity" => t("Activity").into_owned(),
        "video" => t("Video").into_owned(),
        "streams" => t("Screen share").into_owned(),
        "bar" => String::new(),
        _ => t("Chat").into_owned(),
    }
}

/// What opens from the bar's arrows
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pop {
    Input,
    Output,
    Camera,
    Share,
}

/// A widget held by the mouse
#[derive(Clone, Copy)]
struct Drag {
    name: &'static str,
    /// where in the widget it was taken, and where that was on the screen
    grab: Point<Pixels>,
    from: Point<Pixels>,
    at: Point<Pixels>,
    /// it moved: a mere click leaves the widget where it is
    moved: bool,
}

/// The mouse moves this far before a widget follows it
const DRAG_FROM: f32 = 4.;

/// Each widget's size on screen
type Sizes = std::rc::Rc<std::cell::RefCell<std::collections::BTreeMap<&'static str, (f32, f32)>>>;
type Action = std::rc::Rc<dyn Fn(&mut gpui::App)>;

pub struct OverlayView {
    overlay: Entity<Overlay>,
    focus: FocusHandle,
    want_focus: bool,
    input: Entity<InputState>,
    input_channel: Option<String>,
    scroll: ScrollHandle,
    /// The widget being dragged and where the mouse grabbed it
    drag: Option<Drag>,
    /// Each widget's size on screen (with its label), as last drawn
    sizes: Sizes,
    /// The bar's open list, and the cameras found for it
    pop: Option<Pop>,
    /// Where its arrow was pressed: the list opens there
    pop_x: Option<Pixels>,
    cameras: Option<Vec<String>>,
    /// The widget whose settings are open (the gear), with its opacity slider
    menu: Option<(&'static str, Entity<SliderState>, gpui::Subscription)>,
    /// Someone's volume (a click on them, open): who, their name, where, the slider
    volume: Option<(
        String,
        String,
        Point<Pixels>,
        Entity<SliderState>,
        gpui::Subscription,
    )>,
    /// The minute shown for what you play (drawn again when it moves)
    _subs: Vec<gpui::Subscription>,
    /// The widgets that came with this opening: they rise in
    enter: Vec<&'static str>,
    /// Where every widget was last drawn: a held one goes to their edges
    last: std::cell::RefCell<Vec<(&'static str, super::config::Rect)>>,
}

impl OverlayView {
    pub fn new(overlay: Entity<Overlay>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![cx.subscribe_in(
            &input,
            window,
            |this: &mut Self, input, ev: &InputEvent, window, cx| {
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
            },
        )];
        Self {
            overlay,
            focus: cx.focus_handle(),
            want_focus: false,
            input,
            input_channel: None,
            scroll: ScrollHandle::new(),
            drag: None,
            sizes: Default::default(),
            pop: None,
            pop_x: None,
            cameras: None,
            menu: None,
            volume: None,
            _subs: subs,
            enter: Vec::new(),
            last: Default::default(),
        }
    }

    /// The overlay opened or closed: the keyboard to the chat line
    pub fn opened(&mut self, open: bool, cx: &mut Context<Self>) {
        self.want_focus = open;
        let c = &self.overlay.read(cx).config;
        self.enter = super::config::WIDGETS
            .into_iter()
            .filter(|n| open && !c.widget(n).pinned)
            .collect();
        self.drag = None;
        self.menu = None;
        self.volume = None;
        self.pop = None;
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Esc or a click beside them: the open list or menu goes first. False
    /// when nothing was open.
    fn close_pops(&mut self, cx: &mut Context<Self>) -> bool {
        let sounds = crate::voice::get(cx).is_some_and(|v| v.read(cx).soundboard_open);
        if self.menu.is_none() && self.volume.is_none() && self.pop.is_none() && !sounds {
            return false;
        }
        self.menu = None;
        self.volume = None;
        self.pop = None;
        if sounds {
            crate::voice::set_soundboard_open(false, cx);
        }
        cx.notify();
        true
    }

    fn toggle_pop(&mut self, pop: Pop, cx: &mut Context<Self>) {
        let open = self.pop != Some(pop);
        self.close_pops(cx);
        if open {
            self.pop = Some(pop);
            match pop {
                Pop::Input | Pop::Output => cx.defer(crate::voice::refresh_devices),
                Pop::Camera => {
                    // asking for the cameras can take a moment
                    cx.spawn(
                        async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                            let found = cx
                                .background_executor()
                                .spawn(async { zrzur_voice::camera::devices() })
                                .await;
                            let _ = this.update(cx, |v, cx| {
                                v.cameras = Some(found);
                                cx.notify();
                            });
                        },
                    )
                    .detach();
                }
                Pop::Share => {}
            }
        }
        cx.notify();
    }

    /// `overlay pop input|output|camera|share`, for test pictures
    #[allow(dead_code)]
    pub(super) fn dev_pop(&mut self, which: &str, cx: &mut Context<Self>) {
        let pop = match which {
            "input" => Pop::Input,
            "output" => Pop::Output,
            "camera" => Pop::Camera,
            _ => Pop::Share,
        };
        self.toggle_pop(pop, cx);
    }

    /// A button of the bar; `off`: it cannot be used now
    fn ctl(
        &self,
        id: &'static str,
        icon: L,
        tip: String,
        tone: Option<(Hsla, Hsla)>,
        half: Half,
        off: bool,
        on: impl Fn(&mut Overlay, &mut Context<Overlay>) + 'static,
    ) -> AnyElement {
        let o = self.overlay.clone();
        let (bg, color) = tone.unwrap_or((raised(), fg2()));
        let hover = if tone.is_some() {
            bg.opacity(1.0).blend(rgba(0x0000001f).into())
        } else {
            raised_hover()
        };
        let t = tk();
        let edge = match id {
            "leave" => crate::ui::kit::button::lift(crate::ui::kit::ButtonVariant::Error, None, &t),
            _ => crate::ui::kit::button::neutral_edge(tone.map(|t| t.1), &t),
        };
        half.round(div().id(id))
            .w(px(if id == "leave" { 58. } else { 44. }))
            .h(px(42.))
            .shadow(edge)
            .flex()
            .items_center()
            .justify_center()
            .bg(bg)
            .text_color(color)
            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
            // the bar itself is dragged, its buttons are not
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when(off, |d| d.opacity(0.45))
            .when(!off, |d| {
                d.cursor_pointer()
                    .hover(move |d| {
                        d.bg(hover)
                            .text_color(if tone.is_some() { color } else { fg() })
                    })
                    .active(|d| d.opacity(0.8))
                    .on_click(move |_, _, cx| o.update(cx, |o, cx| on(o, cx)))
            })
            .child(Icon::new(icon).size(px(21.)))
            .into_any_element()
    }

    /// The arrow beside a button: its devices
    fn arrow(
        &self,
        id: &'static str,
        pop: Pop,
        tip: String,
        tone: Option<(Hsla, Hsla)>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let open = self.pop == Some(pop);
        let (bg, color) = tone.unwrap_or((raised(), fg2()));
        Half::Second
            .round(div().id(id))
            .w(px(24.))
            .h(px(42.))
            .shadow(crate::ui::kit::button::neutral_edge(
                tone.map(|t| t.1),
                &tk(),
            ))
            .flex()
            .items_center()
            .justify_center()
            .bg(if open && tone.is_none() {
                raised_hover()
            } else {
                bg
            })
            .text_color(if open { fg() } else { color })
            .cursor_pointer()
            .hover(|d| d.bg(raised_hover()).text_color(fg()))
            // not over its own open list
            .when(!open, |d| d.tooltip(crate::ui::kit::tooltip::tooltip(tip)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |v, ev: &gpui::ClickEvent, _, cx| {
                v.pop_x = Some(ev.position().x);
                v.toggle_pop(pop, cx);
            }))
            .child(Icon::new(if open { L::ChevronUp } else { L::ChevronDown }).size(px(14.)))
            .into_any_element()
    }

    /// The call's bar (open): controls and "Voice connected · where"
    fn bar(&self, o: &Overlay, cx: &Context<Self>) -> AnyElement {
        let s = &o.snap;
        let red_tone: (Hsla, Hsla) = (red().opacity(0.18), red());
        let green_tone: (Hsla, Hsla) = (green().opacity(0.20), green());
        let state = o.state().clone();
        let st2 = state.clone();
        // muted by the server: said so, and not yours to change
        let mic_off = s.muted || s.deafened || !s.can_speak;
        let deaf = s.deafened || !s.can_hear;
        let mic_tone = mic_off.then_some(red_tone);
        let ear_tone = deaf.then_some(red_tone);
        let mute = self.ctl(
            "mute",
            if mic_off { L::MicOff } else { L::Mic },
            if !s.can_speak {
                t("Server muted")
            } else if mic_off {
                t("Unmute")
            } else {
                t("Mute")
            }
            .into_owned(),
            mic_tone,
            Half::First,
            !s.can_speak,
            move |_, cx| crate::voice::toggle_mute(&state, cx),
        );
        let deafen = self.ctl(
            "deafen",
            if deaf { L::HeadphoneOff } else { L::Headphones },
            if !s.can_hear {
                t("Server deafened")
            } else if s.deafened {
                t("Undeafen")
            } else {
                t("Deafen")
            }
            .into_owned(),
            ear_tone,
            Half::First,
            !s.can_hear,
            move |_, cx| crate::voice::toggle_deafen(&st2, cx),
        );
        let cam_tone = s.camera.then_some(green_tone);
        let camera = self.ctl(
            "camera",
            if s.camera { L::Video } else { L::VideoOff },
            if s.camera {
                t("Stop camera")
            } else {
                t("Start camera")
            }
            .into_owned(),
            cam_tone,
            Half::First,
            s.busy || !s.connected,
            |_, cx| crate::voice::toggle_camera(cx),
        );
        let sharing = s.sharing;
        let game = o
            .game_to_share()
            .and_then(|_| o.running_game())
            .map(|g| g.name.clone());
        let share_tone = sharing.then_some(green_tone);
        let share_tip = match (&game, sharing) {
            (_, true) => t("Stop sharing").into_owned(),
            (Some(g), _) => crate::ui::tf("Share {0}", &[crate::ui::arg(g)]).to_string(),
            _ => t("Share screen").into_owned(),
        };
        let share = self.ctl(
            "share",
            if sharing {
                L::ScreenShareOff
            } else {
                L::ScreenShare
            },
            share_tip,
            share_tone,
            Half::First,
            s.busy || !s.connected,
            move |o, cx| {
                if sharing {
                    crate::voice::stop_share(cx)
                } else {
                    o.share_game(cx)
                }
            },
        );
        let has_sounds = s
            .channel
            .as_deref()
            .is_some_and(|c| crate::ui::voice::soundboard::has(o.state().read(cx), c));
        let sounds_open = crate::voice::get(cx).is_some_and(|v| v.read(cx).soundboard_open);
        let st3 = o.state().clone();
        let v = cx.entity();
        let sounds = has_sounds.then(|| {
            self.ctl(
                "sounds",
                L::PartyPopper,
                t("Soundboard").into_owned(),
                sounds_open.then(|| (raised_hover(), fg())),
                Half::Whole,
                false,
                move |_, cx| {
                    v.update(cx, |v, cx| {
                        v.pop = None;
                        v.menu = None;
                        v.volume = None;
                        cx.notify();
                    });
                    let st = st3.clone();
                    cx.defer(move |cx| crate::ui::voice::soundboard::toggle(&st, cx));
                },
            )
        });
        let open_app = self.ctl(
            "open-app",
            L::ExternalLink,
            t("Open Zrzur").into_owned(),
            None,
            Half::Whole,
            false,
            |o, cx| o.open_app(cx),
        );
        let leave = self.ctl(
            "leave",
            L::PhoneOff,
            t("Disconnect").into_owned(),
            Some((tk().danger_strong, gpui::white())),
            Half::Whole,
            false,
            |_, cx| crate::voice::leave(cx),
        );
        let connected = if s.connected {
            t("Voice connected")
        } else {
            t("Connecting…")
        };
        // a button and its arrow: one piece with a seam
        let pair = |a: AnyElement, b: AnyElement| hrow().gap(px(1.)).child(a).child(b);
        plate(surface())
            .id("bar")
            .w(px(super::config::BAR.0 - 12.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(9.))
            .pt(px(11.))
            .pb(px(10.))
            .rounded(px(18.))
            .cursor_grab()
            .child(
                hrow()
                    .gap(px(7.))
                    .child(pair(
                        mute,
                        self.arrow(
                            "mute-more",
                            Pop::Input,
                            t("Microphone").into_owned(),
                            mic_tone,
                            cx,
                        ),
                    ))
                    .child(pair(
                        deafen,
                        self.arrow(
                            "deafen-more",
                            Pop::Output,
                            t("Speaker").into_owned(),
                            ear_tone,
                            cx,
                        ),
                    ))
                    .child(pair(
                        camera,
                        self.arrow(
                            "camera-more",
                            Pop::Camera,
                            t("Camera").into_owned(),
                            cam_tone,
                            cx,
                        ),
                    ))
                    .child(pair(
                        share,
                        self.arrow(
                            "share-more",
                            Pop::Share,
                            t("Share screen").into_owned(),
                            share_tone,
                            cx,
                        ),
                    ))
                    .children(sounds)
                    .child(open_app)
                    .child(leave),
            )
            .child(
                hrow()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg3())
                    .whitespace_nowrap()
                    .max_w(px(super::config::BAR.0 - 48.))
                    .map(|d| match &s.error {
                        // a camera or a share that did not start
                        Some(e) if s.connected => d.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(red())
                                .child(e.clone()),
                        ),
                        // the room and the server apart: each name reads in
                        // its own direction, their order is the language's
                        _ => d
                            .child(
                                hrow()
                                    .flex_none()
                                    .gap(px(5.))
                                    .text_color(if s.connected {
                                        green()
                                    } else {
                                        tk().status_warning
                                    })
                                    .child(Icon::new(L::Signal).size(px(14.)))
                                    .child(connected.into_owned()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(1.))
                                    .h(px(12.))
                                    .bg(gpui::white().opacity(0.14)),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(fg())
                                    .child(s.call_name.clone()),
                            )
                            .when(!s.server_name.is_empty(), |d| {
                                d.child(div().min_w_0().truncate().child(s.server_name.clone()))
                            }),
                    }),
            )
            .into_any_element()
    }

    /// The list under (or over) the bar: a device to use, what to share,
    /// or the sounds
    fn bar_pop(
        &self,
        o: &Overlay,
        bar: super::config::Rect,
        screen_h: f32,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let below = bar.y + bar.h / 2. < screen_h / 2.;
        // under the arrow that opened it, within the bar's two ends
        let middle = match (self.pop, self.pop_x) {
            (Some(_), Some(x)) => f32::from(x),
            _ => bar.x + bar.w / 2.,
        };
        let place = |w: f32, body: AnyElement| {
            div()
                .id("bar-pop")
                .absolute()
                .left(px((middle - w / 2.).min(bar.x + bar.w - w).max(bar.x)))
                .when(below, |d| d.top(px(bar.y + bar.h + 4.)))
                .when(!below, |d| d.bottom(px(screen_h - bar.y + 4.)))
                .w(px(w))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(body)
                .into_any_element()
        };
        let voice = crate::voice::get(cx)?;
        let v = voice.read(cx);
        if v.soundboard_open {
            let ch = o.snap.channel.clone()?;
            return Some(place(
                340.,
                crate::ui::voice::soundboard::over_game(o.state(), &ch, cx)?,
            ));
        }
        let pop = self.pop?;
        let clean = crate::ui::pages::device_menu::clean_device_name;
        let row = |id: String, label: String, chosen: bool, on: Action| {
            let this = cx.entity();
            hrow()
                .id(SharedString::from(id))
                .w_full()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(7.))
                .border_1()
                // the chosen one: the accent's border (no check mark)
                .border_color(if chosen {
                    accent()
                } else {
                    gpui::transparent_black()
                })
                .text_color(if chosen { fg() } else { fg2() })
                .cursor_pointer()
                .hover(|d| d.bg(raised_hover()).text_color(fg()))
                .on_click(move |_, _, cx| {
                    on(cx);
                    this.update(cx, |v, cx| {
                        v.pop = None;
                        cx.notify();
                    });
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(is_rtl(), |d| d.text_right())
                        .child(label),
                )
                .into_any_element()
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        let title = match pop {
            Pop::Input | Pop::Output => {
                let input = pop == Pop::Input;
                let now = if input {
                    v.settings().input.clone()
                } else {
                    v.settings().output.clone()
                };
                let names = if input {
                    v.inputs.clone()
                } else {
                    v.outputs.clone()
                };
                for name in std::iter::once(String::new()).chain(names) {
                    let label = if name.is_empty() {
                        t("Default").into_owned()
                    } else {
                        clean(&name)
                    };
                    let pick = name.clone();
                    let act: Action = std::rc::Rc::new(move |cx| {
                        let pick = pick.clone();
                        crate::voice::update_settings(cx, move |s| {
                            if input {
                                s.input = pick
                            } else {
                                s.output = pick
                            }
                        });
                    });
                    rows.push(row(format!("dev-{name}"), label, name == now, act));
                }
                if input { t("Microphone") } else { t("Speaker") }.into_owned()
            }
            Pop::Camera => {
                let now = crate::ui::settings::voice_prefs::get().preferred_video_device;
                match &self.cameras {
                    None => rows.push(
                        div()
                            .px(px(10.))
                            .py(px(7.))
                            .text_color(fg3())
                            .child(t("Loading…").into_owned())
                            .into_any_element(),
                    ),
                    Some(found) => {
                        for name in std::iter::once(String::new()).chain(found.iter().cloned()) {
                            let label = if name.is_empty() {
                                t("Default").into_owned()
                            } else {
                                clean(&name)
                            };
                            let pick = name.clone();
                            // the next start of the camera uses it
                            let act: Action = std::rc::Rc::new(move |_| {
                                let pick = pick.clone();
                                crate::ui::settings::voice_prefs::update(|p| {
                                    p.preferred_video_device = pick
                                });
                            });
                            rows.push(row(format!("cam-{name}"), label, name == now, act));
                        }
                    }
                }
                t("Camera").into_owned()
            }
            Pop::Share => {
                let ov = self.overlay.clone();
                if o.snap.sharing {
                    rows.push(row(
                        "share-stop".into(),
                        t("Stop sharing").into_owned(),
                        false,
                        std::rc::Rc::new(crate::voice::stop_share),
                    ));
                } else {
                    if let Some(g) = o.game_to_share().and_then(|_| o.running_game()) {
                        let ov = ov.clone();
                        let label =
                            crate::ui::tf("Share {0}", &[crate::ui::arg(&g.name)]).to_string();
                        rows.push(row(
                            "share-game".into(),
                            label,
                            false,
                            std::rc::Rc::new(move |cx| ov.update(cx, |o, cx| o.share_game(cx))),
                        ));
                    }
                    rows.push(row(
                        "share-pick".into(),
                        t("Choose what to share").into_owned(),
                        false,
                        std::rc::Rc::new(move |cx| ov.update(cx, |o, cx| o.share_pick(cx))),
                    ));
                }
                t("Share screen").into_owned()
            }
        };
        Some(place(
            280.,
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .p(px(8.))
                .rounded(px(ROUND))
                .bg(solid())
                .border_1()
                .border_color(line())
                .shadow_lg()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .child(
                    div()
                        .px(px(10.))
                        .pb(px(4.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(fg3())
                        .when(is_rtl(), |d| d.text_right())
                        .child(title.to_uppercase()),
                )
                .child(
                    div()
                        .id("bar-pop-list")
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .max_h(px(280.))
                        .overflow_y_scroll()
                        .children(rows),
                )
                .into_any_element(),
        ))
    }

    /// Back to the game (top corner), the key under it
    fn exit(&self, o: &Overlay) -> AnyElement {
        let ov = self.overlay.clone();
        plate(surface())
            .id("back")
            .occlude()
            .flex()
            .items_center()
            .when(is_rtl(), |d| d.flex_row_reverse())
            .gap(px(9.))
            .h(px(42.))
            .px(px(12.))
            .text_color(fg2())
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|d| d.bg(raised_hover()).text_color(fg()))
            .active(|d| d.opacity(0.85))
            .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.set_open(false, cx)))
            .child(Icon::new(L::Undo2).size(px(17.)))
            .child(t("Back to the game").into_owned())
            .child(keycap(
                super::win::key_label(&o.config.overlay_key).to_string(),
            ))
            .into_any_element()
    }

    /// What the parts can do, at the foot of the open overlay
    fn hint(&self) -> AnyElement {
        div()
            .absolute()
            .bottom(px(22.))
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .child(
                hrow()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg2())
                    .child(Icon::new(L::Pin).size(px(14.)).text_color(accent()))
                    .child(
                        t("Drag a part to move it. Pinned parts stay over the game.").into_owned(),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn pic(url: Option<&String>, name: &str, size: f32, ring: bool) -> AnyElement {
        let inner: AnyElement = match url {
            Some(u) => img(SharedString::from(crate::ui::avatar::with_default_avatar(
                u.clone(),
            )))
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
            .border_color(if ring {
                green()
            } else {
                gpui::transparent_black()
            })
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .size(px(size))
                    .rounded_full()
                    .bg(raised())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(inner),
            )
            .into_any_element()
    }

    /// Who is in the call. Closed: only while someone else is there, only
    /// who speaks with "Only who is speaking".
    ///
    /// Faces stand along the screen's edge the list is on (`end`: the right
    /// one) and names grow away from it, whatever the language: nobody moves
    /// when a longer name starts to speak.
    fn voice(&self, o: &Overlay, open: bool, end: bool) -> Option<AnyElement> {
        let c = &o.config;
        if !o.snap.in_call {
            return open
                .then(|| empty_note(L::Headphones, t("You are not in a call").into_owned()));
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
            div()
                .id(SharedString::from(format!("person-{}", p.id)))
                .flex()
                .items_center()
                .when(end, |d| d.flex_row_reverse())
                .gap(px(6.))
                .max_w(px(270.))
                .rounded(px(10.))
                .when(open && !me, |d| {
                    let name = p.name.clone();
                    d.cursor_pointer()
                        .hover(|d| d.bg(raised()))
                        .on_click(move |ev, _, cx| {
                            // their volume for you (the overlay page's `#volume`)
                            let _ = &state;
                            open_volume(id.clone(), name.clone(), ev.position(), cx);
                        })
                })
                // over the game, whoever is quiet steps back a little
                .when(!open && !p.speaking, |d| d.opacity(0.78))
                .child(crate::ui::kit::presence::ring(
                    Self::pic(p.avatar.as_ref(), &p.name, size, false),
                    SharedString::from(format!("speak-{}", p.id)),
                    p.speaking,
                    (size + 4.) / 2.,
                    green(),
                ))
                .when(show_name, |d| d.child(name_tag(p, size, end, open)))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .map(|d| if end { d.items_end() } else { d.items_start() })
                .gap(px(5.))
                .children(rows)
                .into_any_element(),
        )
    }

    fn toasts(&self, o: &Overlay, open: bool, end: bool) -> Option<AnyElement> {
        if o.toasts.is_empty() {
            return open.then(|| empty_note(L::Bell, t("Nothing right now.").into_owned()));
        }
        let rows = o.toasts.iter().map(|t: &Toast| {
            let ov = self.overlay.clone();
            let id = t.id;
            // closed: how to answer
            let key = super::win::key_label(&o.config.overlay_key);
            let hint = (!open && !t.channel.is_empty()).then(|| {
                let text = if o.config.overlay_click {
                    "Click here or press {0} to reply"
                } else {
                    "Press {0} to reply"
                };
                // "Shift+`" ends in signs of no direction: kept together
                crate::ui::dir_text::says_line(crate::ui::tf(
                    text,
                    &[crate::ui::arg(format!("\u{2066}{key}\u{2069}"))],
                ))
            });
            let clickable = open || o.config.overlay_click;
            let card = plate(if open { raised() } else { surface() })
                .id(SharedString::from(format!("toast-{}", t.id)))
                .flex()
                .when(is_rtl(), |d| d.flex_row_reverse())
                .items_start()
                .gap(px(11.))
                .w(px(312.))
                .px(px(12.))
                .py(px(11.))
                .when(clickable, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(raised_hover()))
                        .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.answer(id, cx)))
                })
                .child(Self::pic(t.avatar.as_ref(), &t.title, 36., false))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(is_rtl(), |d| d.text_right())
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(fg())
                                .truncate()
                                .child(t.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(fg2())
                                .text_ellipsis()
                                .line_clamp(2)
                                .child(t.body.clone()),
                        )
                        .children(hint.map(|h| {
                            div()
                                .mt(px(5.))
                                .text_size(px(11.))
                                .text_color(fg3())
                                .truncate()
                                .child(h)
                        })),
                );
            // it slides in from the side of the screen it stands at
            let from = if end { 18. } else { -18. };
            crate::ui::kit::presence::css_once(
                div().relative().child(card),
                SharedString::from(format!("toast-in-{id}")),
                220,
                crate::ui::kit::presence::Curve::Standard,
                move |d, v| d.opacity(v).left(px(from * (1. - v))),
            )
        });
        // where they are, for the clicks while the overlay is closed
        let area = o.toast_area.clone();
        Some(
            div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(rows)
                .child(
                    gpui::canvas(
                        move |b, window, _| area.set(Some((b, window.scale_factor()))),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .into_any_element(),
        )
    }

    /// What you play (the activity of `activity.rs`)
    fn activity(&self, o: &Overlay, open: bool, cx: &gpui::App) -> Option<AnyElement> {
        let Some((name, secs, icon)) = o.activity(cx) else {
            return open.then(|| {
                empty_note(
                    L::Gamepad2,
                    t("Detecting now: nothing running").into_owned(),
                )
            });
        };
        let elapsed = super::game::clock(secs);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .w(px(312.))
                .relative()
                .overflow_hidden()
                .px(px(12.))
                .py(px(11.))
                .rounded(px(if open { 10. } else { ROUND }))
                .bg(if open { raised() } else { surface() })
                .when(!open, |d| d.border_1().border_color(line()))
                // the game's picture again, large and faint, off the far edge
                .children(icon.clone().map(|i| {
                    div()
                        .absolute()
                        .top(px(-16.))
                        .map(|d| {
                            if is_rtl() {
                                d.left(px(-22.))
                            } else {
                                d.right(px(-22.))
                            }
                        })
                        .opacity(0.12)
                        .child(img(i).size(px(124.)).object_fit(ObjectFit::Contain))
                }))
                .when(is_rtl(), |d| d.text_right())
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(fg2())
                        .child(zrzur_i18n::t_ctx("activity", "Playing").into_owned()),
                ) // (lane sweep) the web msgid has the "activity" context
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
                                // the game's own picture; none: the bare pad, no tile (Maher 2026-12-15)
                                .map(|d| match icon {
                                    Some(i) => {
                                        d.child(img(i).size(px(44.)).object_fit(ObjectFit::Contain))
                                    }
                                    None => d.child(Icon::new(L::Gamepad2).size(px(24.))),
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(fg())
                                        .truncate()
                                        .child(name),
                                )
                                .child(
                                    hrow()
                                        .gap(px(4.))
                                        .mt(px(2.))
                                        .text_color(green())
                                        .font_family(crate::ui::reading::code_font())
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
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, String, bool)> {
        let (title, server, empty) = {
            let st = state.read(cx);
            let (title, server) = match st.store.channels.get(&ch) {
                Some(zrzur_core::models::Channel::TextChannel { name, server, .. }) => {
                    (name.clone(), Some(server.clone()))
                }
                Some(zrzur_core::models::Channel::Group { name, .. }) => (name.clone(), None),
                // a direct message: the other person, not the call's room
                Some(zrzur_core::models::Channel::DirectMessage { recipients, .. }) => {
                    let other = recipients
                        .iter()
                        .find(|r| Some(*r) != st.store.me.as_ref())
                        .cloned()
                        .unwrap_or_default();
                    (st.store.display_name(&other, None), None)
                }
                _ => (call_name, None),
            };
            (
                title,
                server,
                st.store
                    .messages
                    .get(&ch)
                    .is_none_or(|m| m.by_id.is_empty()),
            )
        };
        if empty && !open {
            return None;
        }
        if self.input_channel.as_deref() != Some(ch.as_str()) {
            let ph = crate::ui::tf("Message {0}", &[crate::ui::arg(&title)]).to_string();
            self.input
                .update(cx, |s, cx| s.set_placeholder(ph, window, cx));
            self.input_channel = Some(ch.clone());
            self.scroll.scroll_to_bottom();
            if open {
                let f = self.input.read(cx).focus_handle(cx);
                f.focus(window, cx);
            }
        }
        let st = state.read(cx);
        let msgs: Vec<&zrzur_core::models::Message> = st
            .store
            .messages
            .get(&ch)
            .map(|m| {
                m.by_id
                    .values()
                    .rev()
                    .take(40)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect()
            })
            .unwrap_or_default();
        let me = st.store.me.clone();
        let mut last_author: Option<&str> = None;
        let mut rows: Vec<AnyElement> = Vec::new();
        for m in &msgs {
            // names and emoji read as words, a file or picture says so
            let mut text = zrzur_core::notify::markdown_to_text(
                &st.store,
                m.content.as_deref().unwrap_or_default(),
            );
            for f in m.attachments.iter().flatten() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&f.filename);
            }
            if text.is_empty() {
                continue;
            }
            let cont = last_author == Some(m.author.as_str());
            last_author = Some(m.author.as_str());
            // `Message.username`: masquerade, webhook, person
            let name = crate::ui::people::message_name(&st.store, m, server.as_deref());
            let mine = me.as_deref() == Some(m.author.as_str());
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
                        Self::pic(
                            crate::ui::avatar::message_avatar(st, m, server.as_deref()).as_ref(),
                            &name,
                            32.,
                            false,
                        )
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
                                        .text_color(if mine { tk().accent_text } else { fg() })
                                        .child(name),
                                )
                            })
                            .child(div().text_size(px(13.)).text_color(fg()).child(text)),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .p(px(12.))
                    .text_size(px(12.))
                    .text_color(fg3())
                    .child(t("No messages yet").into_owned())
                    .into_any_element(),
            );
        }
        let back = {
            let o = self.overlay.read(cx);
            o.chat_channel.is_some() && o.snap.channel.is_some() && o.chat_channel != o.snap.channel
        };
        let name = title.clone();
        let body = div()
            .flex()
            .flex_col()
            .w(px(380.))
            .h(px(height))
            .rounded(px(if open { 10. } else { ROUND }))
            .bg(if open {
                tk().bg_app.opacity(0.55)
            } else {
                surface()
            })
            .overflow_hidden()
            .when(!open, |d| {
                d.child(
                    div()
                        .w_full()
                        .px(px(14.))
                        .pt(px(10.))
                        .pb(px(6.))
                        .truncate()
                        .when(is_rtl(), |d| d.text_right())
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(13.))
                        .child(title),
                )
            })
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
                            .rounded(px(10.))
                            .bg(tk().field_bg)
                            .border_1()
                            .border_color(tk().field_border)
                            .px(px(12.))
                            .py(px(6.))
                            .text_color(fg())
                            .child(Input::new(&self.input).appearance(false)),
                    ),
                )
            })
            .into_any_element();
        Some((body, name, back))
    }
}

fn empty_note(icon: L, text: String) -> AnyElement {
    hrow()
        .justify_center()
        .gap(px(8.))
        .min_w(px(200.))
        .px(px(16.))
        .py(px(13.))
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
            // the chat's line, or the overlay itself (Esc works either way)
            let f = if overlay.read(cx).chat_target().is_some() {
                self.input.read(cx).focus_handle(cx)
            } else {
                self.focus.clone()
            };
            f.focus(window, cx);
        }
        let o = overlay.read(cx);
        let open = o.open;
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let rects = places_with(&o.config, w, h, &self.sizes.borrow());
        *self.last.borrow_mut() = rects.clone();
        let mut root = div()
            .id("overlay")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .font_family(crate::ui::reading::ui_font())
            .text_size(px(13.))
            .text_color(fg())
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" && !this.close_pops(cx) {
                    this.overlay.update(cx, |o, cx| o.set_open(false, cx));
                }
            }));
        if self.drag.is_some() {
            root = root.child(self.drag_listener(cx));
        }
        if open {
            root = root.child(
                div()
                    .id("shade")
                    .absolute()
                    .inset_0()
                    // darker along the top, behind the call's bar
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(tk().bg_app.opacity(0.78), 0.),
                        gpui::linear_color_stop(tk().bg_app.opacity(0.46), 0.45),
                    ))
                    // an open list or menu closes first
                    .on_click(cx.listener(|this, _, _, cx| {
                        if !this.close_pops(cx) {
                            this.overlay.update(cx, |o, cx| o.set_open(false, cx));
                        }
                    })),
            );
        }
        let chat_info = (o.open || o.config.widget("chat").pinned)
            .then(|| {
                o.chat_target()
                    .map(|ch| (ch, o.snap.call_name.clone(), o.state().clone()))
            })
            .flatten();
        let mut widgets: Vec<AnyElement> = Vec::new();
        for (name, r) in &rects {
            let wd = o.config.widget(name);
            if !open && !wd.pinned {
                continue;
            }
            let body = match *name {
                "voice" => self.voice(o, open, r.end),
                "notifications" => self.toasts(o, open, r.end),
                "activity" => self.activity(o, open, cx),
                "bar" => (open && o.snap.in_call).then(|| self.bar(o, cx)),
                "video" => self.videos(o, false, open, cx),
                "streams" => self.videos(o, true, open, cx),
                _ => None,
            };
            if let Some(body) = body {
                widgets.push(self.frame(name, *r, (w, h), wd.pinned, wd.opacity, open, None, body));
            }
        }
        // the chat (it needs `&mut self` for its line)
        if let Some((ch, call_name, state)) = chat_info
            && let Some((_, r)) = rects.iter().find(|(n, _)| *n == "chat")
        {
            let wd = overlay.read(cx).config.widget("chat");
            if let Some((body, title, back)) = self.chat(
                ch,
                call_name,
                state,
                open,
                super::config::chat_height(w, h),
                window,
                cx,
            ) {
                widgets.push(self.frame(
                    "chat",
                    *r,
                    (w, h),
                    wd.pinned,
                    wd.opacity,
                    open,
                    Some((title, back)),
                    body,
                ));
            }
        }
        let o = overlay.read(cx);
        root = root.children(widgets);
        if open {
            if let Some(menu) = self.widget_menu(o, &rects, (w, h), cx) {
                root = root.child(menu);
            }
            if let Some(vol) = self.volume_pop((w, h), cx) {
                root = root.child(vol);
            }
            if o.snap.in_call
                && let Some(r) = rects.iter().find(|(n, _)| *n == "bar").map(|(_, r)| *r)
                && let Some(pop) = self.bar_pop(o, r, h, cx)
            {
                root = root.child(pop);
            }
            // the lines a held widget goes to
            if let Some(d) = self.drag.filter(|d| d.moved) {
                let (_, _, gx, gy) = self.dragged_to(&d, (w, h));
                let ink = accent().opacity(0.85);
                root = root
                    .children(gx.map(|x| {
                        div()
                            .absolute()
                            .top_0()
                            .left(px(x))
                            .w(px(1.))
                            .h_full()
                            .bg(ink)
                    }))
                    .children(gy.map(|y| {
                        div()
                            .absolute()
                            .left_0()
                            .top(px(y))
                            .h(px(1.))
                            .w_full()
                            .bg(ink)
                    }));
            }
            root = root
                .child(
                    div()
                        .absolute()
                        .top(px(20.))
                        .right(px(22.))
                        .child(self.exit(o)),
                )
                .child(self.hint());
        }
        root
    }
}

impl OverlayView {
    /// A widget. Open: a box with its head (hold it to move the widget; pin
    /// and settings at the far end) over the body. Closed: the body alone,
    /// at its opacity and in the very same place.
    #[allow(clippy::too_many_arguments)]
    fn frame(
        &self,
        name: &'static str,
        r: super::config::Rect,
        screen: (f32, f32),
        pinned: bool,
        opacity: f32,
        open: bool,
        // the chat's own name, and whether it is a message's chat to leave
        chat: Option<(String, bool)>,
        body: AnyElement,
    ) -> AnyElement {
        let held = self.drag.filter(|d| d.name == name && d.moved);
        let dragging = held.is_some();
        // the bar has no head: it is held by its own ground
        let is_bar = name == "bar";
        let sizes = self.sizes.clone();
        let known = self.sizes.borrow().contains_key(name);
        let (rx, ry) = (r.x, r.y);
        // a bare icon of the head
        let tool = |id: String, color: Hsla| {
            div()
                .id(SharedString::from(id))
                .relative()
                .flex_none()
                .size(px(22.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(color)
                .cursor_pointer()
                .hover(|d| d.bg(raised_hover()).text_color(fg()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let back = chat.as_ref().is_some_and(|c| c.1).then(|| {
            let ov = self.overlay.clone();
            tool("chat-back".into(), fg2())
                .tooltip(crate::ui::kit::tooltip::tooltip(t("Back").into_owned()))
                .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.chat_of_call(cx)))
                .child(
                    Icon::new(if is_rtl() {
                        L::ArrowRight
                    } else {
                        L::ArrowLeft
                    })
                    .size(px(15.)),
                )
        });
        let in_app = chat.is_some().then(|| {
            let ov = self.overlay.clone();
            tool("chat-open".into(), fg3())
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Open Zrzur").into_owned(),
                ))
                .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.open_app(cx)))
                .child(Icon::new(L::ExternalLink).size(px(14.)))
        });
        let ov = self.overlay.clone();
        let pin = tool(
            format!("pin-{name}"),
            if pinned { tk().accent_bright } else { fg3() },
        )
        .tooltip(move |window, cx| {
            crate::ui::kit::tooltip::tooltip(
                if pinned { t("Unpin") } else { t("Pin") }.into_owned(),
            )(window, cx)
        })
        .on_click(move |_, _, cx| {
            ov.update(cx, |o, cx| {
                o.change(|c| c.change_widget(name, |w| w.pinned = !w.pinned), cx)
            })
        })
        .child(Icon::new(L::Pin).size(px(14.)));
        let ov = self.overlay.clone();
        let gear_id = SharedString::from(format!("overlay-gear-{name}"));
        let gear = tool(format!("gear-{name}"), fg3())
            .when(self.menu.as_ref().is_none_or(|(n, ..)| *n != name), |d| {
                d.tooltip(crate::ui::kit::tooltip::tooltip(t("Settings").into_owned()))
            })
            .on_click(move |_, window, cx| {
                let Some(v) = ov.read(cx).view.clone() else {
                    return;
                };
                v.update(cx, |v, cx| v.toggle_menu(name, window, cx));
            })
            // (lane fixQ) the settings gear turns on hover, as every gear does
            .child(crate::ui::kit::alive::layer(
                gear_id.clone(),
                crate::ui::kit::alive::GEAR,
                |pose| {
                    Icon::new(L::Settings)
                        .size(px(14.))
                        .transform(pose.transformation())
                        .into_any_element()
                },
            ))
            .child(crate::ui::kit::alive::sensor(gear_id));
        let head = hrow()
            .id(SharedString::from(format!("head-{name}")))
            .w_full()
            .min_w(px(200.))
            .h(px(HEAD - 6.))
            .gap(px(2.))
            .cursor_grab()
            .on_mouse_down(MouseButton::Left, grab(name, rx, ry))
            .children(back)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px(px(5.))
                    .truncate()
                    .when(is_rtl(), |d| d.text_right())
                    .text_color(fg2())
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(chat.map_or_else(|| label_of(name), |c| c.0)),
            )
            .children(in_app)
            .child(pin)
            .child(gear);
        let boxed = open && !is_bar;
        let outer = if boxed {
            plate(surface())
        } else {
            div()
                .rounded(px(ROUND))
                .border_1()
                .border_color(gpui::transparent_black())
        };
        let widget = outer
            .id(SharedString::from(format!("widget-{name}")))
            .absolute()
            // by the edge it keeps (`config::places_with`)
            .map(|d| match held {
                Some(h) => {
                    let (x, y, ..) = self.dragged_to(&h, screen);
                    d.left(px(x)).top(px(y))
                }
                None => {
                    let d = if r.end {
                        d.right(px(screen.0 - r.x - r.w))
                    } else {
                        d.left(px(r.x))
                    };
                    if r.up {
                        d.bottom(px(screen.1 - r.y - r.h))
                    } else {
                        // closed, the head's room stays free: nothing jumps
                        d.top(px(if open || is_bar { r.y } else { r.y + HEAD }))
                    }
                }
            })
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(5.))
            .when(open, |d| d.occlude())
            .when(dragging, |d| d.border_color(accent()))
            .when(boxed, |d| d.child(head))
            .when(open && is_bar, |d| {
                d.on_mouse_down(MouseButton::Left, grab(name, rx, ry))
            })
            // the first drawing only measures it
            .when(!known, |d| d.opacity(0.))
            .child(
                // how big it is now: an edge is reached whatever is in it
                gpui::canvas(
                    move |b, window, _| {
                        let head = if open || is_bar { 0. } else { HEAD };
                        let now = (
                            f32::from(b.size.width) + 2.,
                            f32::from(b.size.height) + 2. + head,
                        );
                        let was = sizes.borrow_mut().insert(name, now);
                        if was
                            .is_none_or(|w| (w.0 - now.0).abs() > 0.5 || (w.1 - now.1).abs() > 0.5)
                        {
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .map(|d| {
                        if r.end {
                            d.items_end()
                        } else {
                            d.items_start()
                        }
                    })
                    .opacity(if open { 1. } else { opacity })
                    .child(body),
            );
        if known && self.enter.contains(&name) {
            return crate::ui::kit::presence::css_once(
                widget,
                SharedString::from(format!("enter-{name}")),
                170,
                crate::ui::kit::presence::Curve::Standard,
                |d, v| d.opacity(v).mt(px(8. * (1. - v))),
            );
        }
        widget.into_any_element()
    }
}

/// Start dragging a widget by its label (open)
fn grab(
    name: &'static str,
    rx: f32,
    ry: f32,
) -> impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static {
    move |ev, _window, cx| {
        let Some(o) = super::get(cx) else { return };
        let Some(v) = o.read(cx).view.clone() else {
            return;
        };
        let grab = gpui::point(ev.position.x - px(rx), ev.position.y - px(ry));
        v.update(cx, |v, cx| {
            v.drag = Some(Drag {
                name,
                grab,
                from: ev.position,
                at: ev.position,
                moved: false,
            });
            cx.notify();
        });
    }
}

/// Open someone's volume next to the mouse
pub(super) fn open_volume(id: String, name: String, at: Point<Pixels>, cx: &mut gpui::App) {
    let Some(o) = super::get(cx) else { return };
    let Some(v) = o.read(cx).view.clone() else {
        return;
    };
    let now = crate::voice::get(cx)
        .map(|v| v.read(cx).volume(&id))
        .unwrap_or(1.);
    v.update(cx, |v, cx| {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(200.)
                .step(5.)
                .default_value((now * 100.).round())
        });
        let who = id.clone();
        let sub = cx.subscribe(&slider, move |_, _, ev: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = ev {
                crate::voice::set_volume(&who, val.start() / 100., cx);
                cx.notify();
            }
        });
        v.menu = None;
        v.pop = None;
        v.volume = Some((id, name, at, slider, sub));
        cx.notify();
    });
}

impl OverlayView {
    /// Where a held widget is, wholly on the screen and at a near line (the
    /// margins, the middle, another widget's edge), with those lines
    fn dragged_to(&self, d: &Drag, (w, h): (f32, f32)) -> (f32, f32, Option<f32>, Option<f32>) {
        let (ww, wh) = self
            .sizes
            .borrow()
            .get(d.name)
            .copied()
            .unwrap_or((60., 40.));
        let at = |v: Pixels, max: f32| f32::from(v).clamp(0., max.max(0.));
        let (x, y) = (at(d.at.x - d.grab.x, w - ww), at(d.at.y - d.grab.y, h - wh));
        let last = self.last.borrow();
        let others = |f: fn(&super::config::Rect) -> (f32, f32)| -> Vec<(f32, f32)> {
            let sizes = self.sizes.borrow();
            last.iter()
                .filter(|(n, _)| *n != d.name && sizes.contains_key(n))
                .map(|(_, r)| f(r))
                .collect()
        };
        let (sx, sy) = (
            super::config::snap(x, ww, w, &others(|r| (r.x, r.w))),
            super::config::snap(y, wh, h, &others(|r| (r.y, r.h))),
        );
        (
            sx.map_or(x, |s| s.0),
            sy.map_or(y, |s| s.0),
            sx.map(|s| s.1),
            sy.map(|s| s.1),
        )
    }

    /// The mouse of a held widget, wherever it is: the widget under it
    /// keeps the moves from the overlay's own ground
    fn drag_listener(&self, cx: &Context<Self>) -> AnyElement {
        let this = cx.entity();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let v = this.clone();
                window.on_mouse_event(move |ev: &gpui::MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    v.update(cx, |v, cx| {
                        let Some(d) = &mut v.drag else { return };
                        cx.notify();
                        // let go outside the window
                        if ev.pressed_button != Some(MouseButton::Left) {
                            v.drag = None;
                            return;
                        }
                        d.at = ev.position;
                        let gone = ev.position - d.from;
                        if !d.moved && f32::from(gone.x).hypot(f32::from(gone.y)) >= DRAG_FROM {
                            d.moved = true;
                            v.menu = None;
                            v.volume = None;
                            v.pop = None;
                        }
                    });
                });
                let v = this.clone();
                window.on_mouse_event(move |ev: &gpui::MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || ev.button != MouseButton::Left {
                        return;
                    }
                    let size = window.viewport_size();
                    let (w, h) = (f32::from(size.width), f32::from(size.height));
                    v.update(cx, |v, cx| {
                        let Some(d) = v.drag.take() else { return };
                        cx.notify();
                        if !d.moved {
                            return;
                        }
                        let (x, y, ..) = v.dragged_to(&d, (w, h));
                        let (ww, wh) = v.sizes.borrow().get(d.name).copied().unwrap_or_default();
                        // it keeps the edge it is nearer to
                        let (end, up) = (x + ww / 2. > w / 2. + 1., y + wh / 2. > h / 2. + 1.);
                        v.overlay.update(cx, |o, cx| {
                            o.change(
                                |c| {
                                    c.change_widget(d.name, |wd| {
                                        wd.x = (if end { x + ww } else { x }) / w.max(1.);
                                        wd.y = (if up { y + wh } else { y }) / h.max(1.);
                                        wd.end = end;
                                        wd.up = up;
                                    })
                                },
                                cx,
                            )
                        });
                    });
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    pub(super) fn toggle_menu(
        &mut self,
        name: &'static str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.volume = None;
        self.pop = None;
        if self.menu.as_ref().is_some_and(|(n, ..)| *n == name) {
            self.menu = None;
            cx.notify();
            return;
        }
        let now = self.overlay.read(cx).config.widget(name).opacity;
        let slider = cx.new(|_| {
            SliderState::new()
                .min(20.)
                .max(100.)
                .step(5.)
                .default_value((now * 100.).round())
        });
        let ov = self.overlay.clone();
        let sub = cx.subscribe(&slider, move |_, _, ev: &SliderEvent, cx| {
            if let SliderEvent::Change(val) = ev {
                let op = (val.start() / 100.).clamp(0.2, 1.);
                ov.update(cx, |o, cx| {
                    o.change(|c| c.change_widget(name, |w| w.opacity = op), cx)
                });
            }
        });
        self.menu = Some((name, slider, sub));
        cx.notify();
    }

    /// The gear's menu (`drawMenu`): the voice list's choices, new
    /// messages on or off, the video size, the opacity (not the chat), and
    /// everything back to its usual place
    fn widget_menu(
        &self,
        o: &Overlay,
        rects: &[(&'static str, super::config::Rect)],
        (sw, sh): (f32, f32),
        cx: &gpui::App,
    ) -> Option<AnyElement> {
        let (name, slider, _) = self.menu.as_ref()?;
        let name: &'static str = name;
        let r = rects.iter().find(|(n, _)| *n == name)?.1;
        let c = &o.config;
        let ov = self.overlay.clone();
        let palette = crate::ui::colors(cx);
        let check = |id: &'static str,
                     label: String,
                     on: bool,
                     f: fn(&mut super::config::OverlayConfig)| {
            let ov = ov.clone();
            hrow()
                .w_full()
                .gap(px(8.))
                .py(px(2.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(is_rtl(), |d| d.text_right())
                        .child(label),
                )
                .child(crate::ui::settings::parts::toggle(
                    &palette,
                    id,
                    on,
                    move |_, _, cx| ov.update(cx, |o, cx| o.change(f, cx)),
                ))
                .into_any_element()
        };
        let seg =
            |items: Vec<(u8, String)>, now: u8, set: std::rc::Rc<dyn Fn(u8, &mut gpui::App)>| {
                hrow()
                    .w_full()
                    .gap(px(4.))
                    .children(items.into_iter().map(move |(v, label)| {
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
        let caption = |text: String| {
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(fg3())
                .child(text.to_uppercase())
        };
        let mut menu = div()
            .id("widget-menu")
            .absolute()
            // beside its widget, so a change shows at once; on the other side
            // where the screen ends
            .left(px({
                let (after, before) = (r.x + r.w + 8., r.x - 258.);
                let fits = |x: f32| x >= 8. && x + 258. <= sw;
                let (first, second) = if r.end {
                    (before, after)
                } else {
                    (after, before)
                };
                if fits(first) {
                    first
                } else if fits(second) {
                    second
                } else {
                    (sw - 258.).max(0.)
                }
            }))
            .map(|d| {
                if r.up {
                    d.bottom(px((sh - r.y - r.h).max(8.)))
                } else {
                    d.top(px(r.y.min(sh - 290.).max(8.)))
                }
            })
            .w(px(250.))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .rounded(px(ROUND))
            .bg(solid())
            .border_1()
            .border_color(line())
            .occlude()
            .text_size(px(12.))
            .text_color(fg())
            .when(is_rtl(), |d| d.items_end())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(13.))
                    .child(label_of(name)),
            );
        if name == "voice" {
            let ov2 = ov.clone();
            menu = menu
                .child(caption(t("Names").into_owned()))
                .child(seg(
                    vec![
                        (0, t("Always").into_owned()),
                        (1, t("While speaking").into_owned()),
                        (2, t("Never").into_owned()),
                    ],
                    c.overlay_names,
                    std::rc::Rc::new(move |v, cx| {
                        ov2.update(cx, |o, cx| o.change(|c| c.overlay_names = v, cx))
                    }),
                ))
                .child(check(
                    "m-speaking",
                    t("Only who is speaking").into_owned(),
                    c.overlay_speaking_only,
                    |c| c.overlay_speaking_only = !c.overlay_speaking_only,
                ))
                .child(check(
                    "m-big",
                    t("Large pictures").into_owned(),
                    c.overlay_big_avatars,
                    |c| c.overlay_big_avatars = !c.overlay_big_avatars,
                ));
        }
        if name == "notifications" {
            menu = menu.child(check(
                "m-notes",
                t("New messages over the game").into_owned(),
                c.overlay_notifications,
                |c| c.overlay_notifications = !c.overlay_notifications,
            ));
        }
        if name == "video" || name == "streams" {
            let ov2 = ov.clone();
            menu = menu.child(caption(t("Size").into_owned())).child(seg(
                vec![(0, t("Medium").into_owned()), (1, t("Large").into_owned())],
                c.widget(name).size,
                std::rc::Rc::new(move |v, cx| {
                    ov2.update(cx, |o, cx| {
                        o.change(|c| c.change_widget(name, |w| w.size = v), cx)
                    })
                }),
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
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .px(px(6.))
                            .child(Slider::new(slider)),
                    )
                    .child(
                        div()
                            .w(px(40.))
                            .text_color(fg2())
                            .child(format!("\u{2066}{pct} %\u{2069}")),
                    ),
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
                .on_click(move |_, _, cx| {
                    ov3.update(cx, |o, cx| {
                        o.change(|c| c.moved_back(&super::config::WIDGETS), cx)
                    })
                })
                .child(t("Reset").into_owned()),
        );
        Some(menu.into_any_element())
    }

    /// Someone's volume (`#volume`): their name, "Volume" and the percentage, the slider
    fn volume_pop(&self, (sw, sh): (f32, f32), cx: &gpui::App) -> Option<AnyElement> {
        let (id, name, at, slider, _) = self.volume.as_ref()?;
        let now = crate::voice::get(cx)
            .map(|v| v.read(cx).volume(id))
            .unwrap_or(1.);
        Some(
            div()
                .id("volume-pop")
                .absolute()
                .left((at.x + px(8.)).min(px(sw - 238.)))
                .top((at.y + px(8.)).min(px(sh - 110.)))
                .w(px(230.))
                .px(px(14.))
                .py(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(ROUND))
                .bg(solid())
                .border_1()
                .border_color(line())
                .occlude()
                .text_color(fg())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .when(is_rtl(), |d| d.text_right())
                        .child(name.clone()),
                )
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

    /// Cameras (`video`): everyone's that is on, a face until its picture
    /// arrives. Shared screens (`streams`): open, everyone who shares, each
    /// with "Watch"; closed, only the ones watched here (nothing else is
    /// received while you play).
    fn videos(&self, o: &Overlay, screens: bool, open: bool, cx: &gpui::App) -> Option<AnyElement> {
        let name = if screens { "streams" } else { "video" };
        let big = o.config.widget(name).size == 1;
        let (w, h) = super::config::video_tile(name, big);
        let voice = crate::voice::get(cx)?;
        let v = voice.read(cx);
        let src = if screens {
            zrzur_voice::VideoSource::Screen
        } else {
            zrzur_voice::VideoSource::Camera
        };
        let tiles: Vec<AnyElement> = o
            .snap
            .people
            .iter()
            .filter(|p| {
                if screens {
                    p.live && !p.me && (open || o.watching.contains(&p.id))
                } else {
                    p.camera
                }
            })
            .take(if screens { 2 } else { 4 })
            .map(|p| {
                let watched = !screens || o.watching.contains(&p.id);
                let key = (p.id.clone(), src);
                if watched {
                    // (lane callvideo) on screen in the overlay at this size:
                    // this is what asks the call for the picture
                    crate::ui::voice::views::shown(&key, w, h);
                }
                let picture = watched.then(|| v.images.get(&key).cloned()).flatten();
                self.tile(o, p, screens, watched, picture, (w, h), open)
            })
            .collect();
        if tiles.is_empty() {
            return open.then(|| {
                empty_note(
                    if screens { L::Monitor } else { L::Video },
                    t("Nothing right now.").into_owned(),
                )
            });
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(tiles)
                .into_any_element(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn tile(
        &self,
        o: &Overlay,
        p: &Person,
        screen: bool,
        watched: bool,
        picture: Option<std::sync::Arc<gpui::RenderImage>>,
        (w, h): (f32, f32),
        open: bool,
    ) -> AnyElement {
        let (ov, id) = (self.overlay.clone(), p.id.clone());
        let small = |id: String, icon: L, tip: String, on: Action| {
            div()
                .id(SharedString::from(id))
                .size(px(26.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .bg(surface())
                .text_color(fg2())
                .cursor_pointer()
                .hover(|d| d.bg(raised_hover()).text_color(fg()))
                .tooltip(crate::ui::kit::tooltip::tooltip(tip))
                .on_click(move |_, _, cx| on(cx))
                .child(Icon::new(icon).size(px(15.)))
        };
        let quiet = o.snap.quiet.contains(&p.id);
        let waiting = picture.is_none();
        let ground: Hsla = if waiting {
            surface()
        } else {
            rgb(0x000000).into()
        };
        div()
            .relative()
            .w(px(w))
            .h(px(h))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(ground)
            .when(p.speaking && !screen, |d| {
                d.border_2().border_color(green())
            })
            .when_some(picture, |d, i| {
                d.child(
                    img(i)
                        .size_full()
                        .rounded(px(8.))
                        .object_fit(ObjectFit::Contain),
                )
            })
            .when(waiting, |d| {
                d.flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(if screen && !watched {
                        // not received until asked for
                        let (ov, id) = (ov.clone(), id.clone());
                        hrow()
                            .id(SharedString::from(format!("watch-{id}")))
                            .gap(px(6.))
                            .h(px(34.))
                            .px(px(14.))
                            .rounded(px(8.))
                            .bg(raised())
                            .text_color(fg())
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .cursor_pointer()
                            .hover(|d| d.bg(raised_hover()))
                            .active(|d| d.opacity(0.8))
                            .on_click(move |_, _, cx| ov.update(cx, |o, cx| o.watch(&id, cx)))
                            .child(t("Watch").into_owned())
                            .child(Icon::new(L::Eye).size(px(16.)))
                            .into_any_element()
                    } else {
                        Self::pic(p.avatar.as_ref(), &p.name, 48., false)
                    })
            })
            .when(screen, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .when(is_rtl(), |d| d.left(px(6.)))
                        .when(!is_rtl(), |d| d.right(px(6.)))
                        .child(live_badge()),
                )
            })
            .child(
                hrow()
                    .absolute()
                    .bottom(px(6.))
                    .when(is_rtl(), |d| d.right(px(6.)))
                    .when(!is_rtl(), |d| d.left(px(6.)))
                    .gap(px(5.))
                    .max_w(px(w - if screen && watched && open { 80. } else { 12. }))
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .bg(surface_soft())
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(screen, |d| d.child(Icon::new(L::Monitor).size(px(12.))))
                    .child(div().min_w_0().truncate().child(p.name.clone())),
            )
            .when(open && screen && watched, |d| {
                let (id2, id3) = (id.clone(), id.clone());
                d.child(
                    hrow()
                        .absolute()
                        .bottom(px(6.))
                        .when(is_rtl(), |d| d.left(px(6.)))
                        .when(!is_rtl(), |d| d.right(px(6.)))
                        .gap(px(4.))
                        .child(small(
                            format!("sound-{id}"),
                            if quiet { L::VolumeX } else { L::Volume2 },
                            if quiet {
                                t("Unmute stream sound")
                            } else {
                                t("Mute stream sound")
                            }
                            .into_owned(),
                            std::rc::Rc::new(move |cx| crate::voice::toggle_stream_sound(&id2, cx)),
                        ))
                        .child(small(
                            format!("unwatch-{id}"),
                            L::EyeOff,
                            t("Stop watching").into_owned(),
                            std::rc::Rc::new(move |cx| ov.update(cx, |o, cx| o.watch(&id3, cx))),
                        )),
                )
            })
            .into_any_element()
    }
}

/// Someone's name in the voice list, with what is off or on
pub(super) fn name_tag(p: &Person, size: f32, end: bool, plain: bool) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .when(end, |d| d.flex_row_reverse())
        .gap(px(6.))
        .min_w_0()
        .h(px(size - 1.))
        .px(px(9.))
        .rounded(px(9.))
        // in the open list the names stand on its own box
        .when(!plain, |d| d.bg(surface_soft()))
        .text_size(px(12.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if p.speaking { gpui::white() } else { fg() })
        .child(div().min_w_0().truncate().child(p.name.clone()))
        .when(p.muted, |d| {
            d.child(Icon::new(L::MicOff).size(px(13.)).text_color(red()))
        })
        .when(p.deafened, |d| {
            d.child(Icon::new(L::HeadphoneOff).size(px(13.)).text_color(red()))
        })
        .when(p.camera, |d| {
            d.child(Icon::new(L::Video).size(px(13.)).text_color(fg2()))
        })
        .when(p.live, |d| d.child(live_badge()))
}

/// "LIVE" beside whoever shares their screen
fn live_badge() -> gpui::Div {
    div()
        .flex_none()
        .px(px(5.))
        .py(px(1.))
        .rounded(px(4.))
        .bg(rgb(0xed2b42))
        .text_color(gpui::white())
        .text_size(px(10.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .child(zrzur_i18n::t_ctx("tournament status", "Live").to_uppercase()) // (lane sweep) the web msgid with Arabic
}
