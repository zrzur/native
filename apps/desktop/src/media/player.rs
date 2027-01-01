//! A minimal player element on the engine: `MediaPlayer.tsx` +
//! `media-player.css` (video: the picture, the big play button while
//! paused, the seek bar and the toolbar on a dark fade that hides after
//! 2.5 s still while playing; audio: one quiet row), with the web's keys
//! (Space/K, arrows, M, F) and full screen in a window of its own sharing
//! the same engine. The chat's players are lane msgx's
//! (`ui/messages/media.rs`); this one is for `media-test <url-or-path>`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, BoxShadow, ClickEvent, Context,
    Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement as _, Render, ScrollWheelEvent, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, WindowBounds, WindowOptions,
    canvas, div, linear_color_stop, linear_gradient, point, px,
};
use zrzur_i18n::t;

use super::keys::{self, Act};
use super::{Engine, Kind, State, media_time};
use crate::ui::chat::tokens;
use crate::ui::menus::icons;

pub struct Player {
    src: String,
    engine: Engine,
    /// the file's name, along the top full screen
    title: Option<String>,
    fullscreen: bool,
    /// opened from a private page (ui/stream_privacy.rs)
    private: bool,
    idle: bool,
    _idle_timer: Option<Task<()>>,
    volume_open: bool,
    dragging: Option<Drag>,
    seek_box: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    volume_box: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    focus: FocusHandle,
    focused_once: bool,
    /// where the pointer is on the seek bar (0..1 from the left)
    seek_hover: Option<f32>,
    /// "80%", "+10 s": what a key or the wheel just did, shown for a moment
    said: Option<String>,
    _said_timer: Option<Task<()>>,
    /// wheel travel not yet a volume step
    wheel: f32,
    _release: Option<gpui::Subscription>,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Seek,
    Volume,
}

/// Audio files by name (the rest open as video; a file without a picture
/// shows the audio row once opened)
fn kind_of(src: &str) -> Kind {
    match zrzur_media::extension(None, src) {
        "mp3" | "ogg" | "wav" | "m4a" | "flac" => Kind::Audio,
        _ => Kind::Video,
    }
}

impl Player {
    pub fn new(
        src: String,
        title: Option<String>,
        kind: Kind,
        fullscreen: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        super::sync_output(cx);
        let engine = super::engine(&src, kind);
        // duration and the first picture, as `preload="metadata"`
        engine.preload();
        super::wake(cx);
        if fullscreen {
            // the inline view of the same file stops steering the frame size
            super::set_fullscreen_src(Some(src.clone()), cx);
        }
        let release =
            fullscreen.then(|| cx.on_release(|_, cx| super::set_fullscreen_src(None, cx)));
        Player {
            src,
            engine,
            title,
            fullscreen,
            private: false,
            idle: false,
            _idle_timer: None,
            volume_open: false,
            dragging: None,
            seek_box: Rc::new(Cell::new(Default::default())),
            volume_box: Rc::new(Cell::new(Default::default())),
            focus: cx.focus_handle(),
            focused_once: false,
            seek_hover: None,
            said: None,
            _said_timer: None,
            wheel: 0.,
            _release: release,
        }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }

    fn video(&self) -> bool {
        // (lane media) full screen is only ever a video: drawn as one before
        // the engine has opened the file (else the audio row showed)
        self.fullscreen || self.engine.has_video()
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        // (lane xplat) no decoder on this system: the system's own player
        if !zrzur_media::supported() && self.engine.state() == State::Failed {
            cx.open_url(&self.src);
            return;
        }
        self.engine.toggle();
        super::wake(cx);
        self.wake_controls(cx);
        cx.notify();
    }

    fn seek_to(&mut self, secs: f64, cx: &mut Context<Self>) {
        if self.engine.duration() > 0.0 {
            self.engine.seek(secs);
            super::wake(cx);
            cx.notify();
        }
    }

    /// `wake()`: the controls show, then fade after 2.5 s still
    fn wake_controls(&mut self, cx: &mut Context<Self>) {
        if self.idle {
            self.idle = false;
            cx.notify();
        }
        self._idle_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2500))
                .await;
            let _ = this.update(cx, |p, cx| {
                p.idle = true;
                // a film full screen: the pointer goes with the controls
                if p.fullscreen && p.engine.state() == State::Playing && p.dragging.is_none() {
                    cx.hide_cursor_until_mouse_moves();
                }
                cx.notify();
            });
        }));
    }

    /// Say what a key or the wheel did, for a moment
    fn say(&mut self, what: String, cx: &mut Context<Self>) {
        self.said = Some(what);
        self._said_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(900))
                .await;
            let _ = this.update(cx, |p, cx| {
                p.said = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn step_volume(&mut self, step: f32, cx: &mut Context<Self>) {
        let from = if self.engine.muted() {
            0.
        } else {
            self.engine.volume()
        };
        let v = keys::volume_after(from, step);
        self.engine.set_volume(v);
        self.engine.set_muted(false);
        self.say(format!("{}%", (v * 100.).round()), cx);
    }

    /// Full screen: the same engine in a borderless window over the whole
    /// display; from there, back.
    pub fn toggle_fullscreen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fullscreen {
            window.remove_window();
            return;
        }
        let bounds = window
            .display(cx)
            .map(|d| d.bounds())
            .unwrap_or_else(|| window.bounds());
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Fullscreen(bounds)),
            titlebar: None,
            ..Default::default()
        };
        let src = self.src.clone();
        let title = self.title.clone();
        let kind = if self.video() {
            Kind::Video
        } else {
            Kind::Audio
        };
        // the task must live on: dropping it cancels the window
        let private = self.private || crate::ui::stream_privacy::page_private(window);
        let opening = cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| Player {
                private,
                ..Player::new(src, title, kind, true, cx)
            });
            view.read(cx).focus.clone().focus(window, cx);
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        });
        cx.spawn(async move |_, _| {
            if let Ok(w) = opening.await {
                FULL_WINDOW.with(|f| f.set(Some(w.into())));
            }
        })
        .detach();
    }

    fn seek_at(&mut self, x: gpui::Pixels, cx: &mut Context<Self>) {
        let b = self.seek_box.get();
        let w = f32::from(b.size.width).max(1.0);
        let mut f = ((f32::from(x) - f32::from(b.origin.x)) / w).clamp(0.0, 1.0);
        if crate::ui::is_rtl() {
            f = 1.0 - f;
        }
        let d = self.engine.duration();
        self.seek_to(d * f as f64, cx);
    }

    fn volume_at(&mut self, y: gpui::Pixels, cx: &mut Context<Self>) {
        // the vertical slider: 10 px padding top and bottom, top is loud
        let b = self.volume_box.get();
        let h = (f32::from(b.size.height) - 20.0).max(1.0);
        let v = 1.0 - ((f32::from(y) - f32::from(b.origin.y) - 10.0) / h).clamp(0.0, 1.0);
        self.engine.set_volume(v);
        self.engine.set_muted(false);
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        let key = ev.keystroke.key.as_str();
        if key == "escape" && self.fullscreen {
            window.remove_window();
            cx.stop_propagation();
            return;
        }
        let Some(act) = keys::act(key) else { return };
        match act {
            Act::Toggle => self.toggle_play(cx),
            Act::By(_) | Act::To(_) => {
                if let Some(to) = keys::target(act, self.engine.position(), self.engine.duration())
                {
                    self.seek_to(to, cx);
                    self.say(media_time(to), cx);
                }
            }
            Act::Mute => {
                self.engine.set_muted(!self.engine.muted());
                let v = if self.engine.muted() {
                    0.
                } else {
                    self.engine.volume()
                };
                self.say(format!("{}%", (v * 100.).round()), cx);
            }
            Act::Volume(step) if self.fullscreen => self.step_volume(step, cx),
            Act::Full if self.video() => self.toggle_fullscreen(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// A measure in a window, and full screen (seen from further away)
    fn scaled(&self, inline: f32, full: f32) -> f32 {
        if self.fullscreen { full } else { inline }
    }

    /// `.z-media-player button` (the web's aria-label is not drawn)
    fn button(
        &self,
        id: &str,
        icon: &'static str,
        filled: bool,
        fg: gpui::Hsla,
    ) -> gpui::Stateful<gpui::Div> {
        let hover = tokens::rgba(134, 143, 190, 0.2);
        div()
            .id(SharedString::from(format!("{id}:{}", self.src)))
            .flex_none()
            .size(px(self.scaled(30., 42.)))
            .rounded(px(self.scaled(6., 10.)))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |d| d.bg(hover))
            .child(if filled {
                icons::filled(icon, self.scaled(18., 24.), fg)
            } else {
                icons::icon(icon, self.scaled(18., 24.), fg)
            })
    }

    fn seek_bar(&self, accent: gpui::Hsla, cx: &mut Context<Self>) -> AnyElement {
        let d = self.engine.duration();
        let known = d.is_finite() && d > 0.0;
        let progress = if known {
            (self.engine.position() / d).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        let rtl = crate::ui::is_rtl();
        let track = tokens::rgba(169, 177, 200, 0.25);
        let bx = self.seek_box.clone();
        let (bar, thumb, tall) = (
            self.scaled(3., 5.),
            self.scaled(9., 14.),
            self.scaled(18., 26.),
        );
        let bar = if self.fullscreen && self.seek_hover.is_some() {
            bar + 2.
        } else {
            bar
        };
        let loaded = self.engine.buffered().clamp(0., 1.) as f32;
        let end = move |d: gpui::Div, at: f32| {
            if rtl {
                d.right(gpui::relative(at))
            } else {
                d.left(gpui::relative(at))
            }
        };
        // the time under the pointer, over the bar
        let bubble = self.seek_hover.filter(|_| known).map(|x| {
            let share = if rtl { 1. - x } else { x } as f64;
            div()
                .absolute()
                .bottom(px(tall + 2.))
                .left(gpui::relative(x))
                .ml(px(-36.))
                .w(px(72.))
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .bg(tokens::hex(0x161922))
                        .text_size(px(self.scaled(11., 13.)))
                        .child(media_time(share * d)),
                )
        });
        div()
            .id(SharedString::from(format!("media-seek:{}", self.src)))
            .relative()
            .w_full()
            .h(px(tall))
            .flex()
            .items_center()
            .when(known, |d| d.cursor_pointer())
            .when(!known, |d| d.opacity(0.4))
            .child(
                canvas(move |b, _, _| bx.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(bar))
                    .rounded(px(10.))
                    .bg(track)
                    // the part already fetched
                    .child(
                        end(div().absolute().top_0().bottom_0(), 0.)
                            .w(gpui::relative(loaded))
                            .rounded(px(10.))
                            .bg(track),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .when(!rtl, |d| d.left_0())
                            .when(rtl, |d| d.right_0())
                            .w(gpui::relative(progress))
                            .rounded(px(10.))
                            .bg(accent),
                    ),
            )
            .child(
                // the thumb: 9 px (14 full screen), #c8cede
                div()
                    .absolute()
                    .top(px((tall - thumb) / 2.))
                    .size(px(thumb))
                    .rounded_full()
                    .bg(tokens::hex(0xC8CEDE))
                    .when(!rtl, |d| {
                        d.left(gpui::relative(progress)).ml(px(-thumb / 2.))
                    })
                    .when(rtl, |d| {
                        d.right(gpui::relative(progress)).mr(px(-thumb / 2.))
                    }),
            )
            .children(bubble)
            .on_hover(cx.listener(|p, on: &bool, _, cx| {
                if !*on && p.seek_hover.take().is_some() {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|p, ev: &MouseMoveEvent, _, cx| {
                let b = p.seek_box.get();
                let x = (f32::from(ev.position.x) - f32::from(b.origin.x))
                    / f32::from(b.size.width).max(1.);
                p.seek_hover = Some(x.clamp(0., 1.));
                cx.notify();
            }))
            .when(known, |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, ev: &MouseDownEvent, _, cx| {
                        p.dragging = Some(Drag::Seek);
                        p.seek_at(ev.position.x, cx);
                    }),
                )
            })
            .into_any_element()
    }

    fn volume(&self, fg: gpui::Hsla, cx: &mut Context<Self>) -> AnyElement {
        let muted = self.engine.muted() || self.engine.volume() == 0.0;
        let level = if self.engine.muted() {
            0.0
        } else {
            self.engine.volume()
        };
        let bx = self.volume_box.clone();
        let popup = div()
            .id(SharedString::from(format!("media-volume:{}", self.src)))
            .absolute()
            .bottom_full()
            .right_0()
            .w(px(self.scaled(28., 42.)))
            .h(px(self.scaled(86., 130.)))
            .py(px(10.))
            .rounded(px(6.))
            .bg(tokens::hex(0x161922))
            .flex()
            .justify_center()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| bx.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(
                div()
                    .relative()
                    .w(px(3.))
                    .h_full()
                    .rounded(px(10.))
                    .bg(tokens::rgba(169, 177, 200, 0.25))
                    .child(
                        div()
                            .absolute()
                            .bottom(gpui::relative(level))
                            .mb(px(-4.5))
                            .left(px(-3.))
                            .size(px(9.))
                            .rounded_full()
                            .bg(tokens::hex(0xC8CEDE)),
                    ),
            )
            .on_hover(cx.listener(|p, on: &bool, _, cx| {
                if !*on && p.dragging != Some(Drag::Volume) {
                    p.volume_open = false;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, ev: &MouseDownEvent, _, cx| {
                    p.dragging = Some(Drag::Volume);
                    p.volume_at(ev.position.y, cx);
                    cx.stop_propagation();
                }),
            );
        div()
            .id(SharedString::from(format!(
                "media-volume-group:{}",
                self.src
            )))
            .relative()
            .flex()
            .items_center()
            .gap(px(2.))
            // (lane media) the popup sits above the group's own box: moving
            // up onto it left the group and closed it before it could be
            // reached (full screen), so the popup's box counts as inside
            .on_hover(cx.listener(|p, on: &bool, window, cx| {
                let on_popup =
                    p.volume_open && p.volume_box.get().contains(&window.mouse_position());
                p.volume_open = *on || on_popup || p.dragging == Some(Drag::Volume);
                cx.notify();
            }))
            .child(
                self.button(
                    "media-mute",
                    if muted {
                        "speaker-slash"
                    } else {
                        "speaker-high"
                    },
                    false,
                    fg,
                )
                .on_click(cx.listener(|p, _, _, cx| {
                    p.engine.set_muted(!p.engine.muted());
                    cx.notify();
                })),
            )
            .when(self.volume_open, |d| d.child(popup))
            .into_any_element()
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fullscreen && !self.focused_once {
            // the keys (Escape, Space, F) work at once in the fullscreen window
            self.focused_once = true;
            self.focus.clone().focus(window, cx);
            // opened with the pointer still: the controls fade by themselves
            self.wake_controls(cx);
        }
        if self.fullscreen {
            use crate::ui::stream_privacy::{Private, begin};
            begin(
                if self.private {
                    &[Private::Conversations]
                } else {
                    &[]
                },
                window,
            );
            super::set_fullscreen_window(window, cx);
        }
        let p = crate::ui::colors(cx);
        let state = self.engine.state();
        let ended = state == State::Ended;
        let playing = self.engine.wants_play() && matches!(state, State::Playing | State::Loading);
        let failed = state == State::Failed;
        let video = self.video();
        let idle = playing && self.idle && video && self.dragging.is_none();
        let current = self.engine.position();
        let duration = self.engine.duration();
        let fg = if video {
            tokens::hex(0xF5F6FF)
        } else {
            p.fg_primary
        };

        let play_btn = self
            .button(
                "media-play",
                if failed {
                    "arrow-clockwise"
                } else if playing {
                    "pause"
                } else if ended {
                    "arrow-counter-clockwise"
                } else {
                    "play"
                },
                !failed && !ended,
                fg,
            )
            .when(!video, |d| {
                // audio: the round play button
                d.size(px(32.))
                    .rounded_full()
                    .border_1()
                    .border_color(p.border_soft)
                    .bg(p.card)
            })
            .on_click(cx.listener(|p, _, _, cx| p.toggle_play(cx)));
        let rtl = crate::ui::is_rtl();
        let time = div()
            .flex_none()
            .when(video, |d| d.flex_1())
            // the text starts at the inline start (the right in Arabic)
            .when(video && rtl, |d| d.justify_end())
            .min_w_0()
            .whitespace_nowrap()
            .text_size(px(self.scaled(11., 14.)))
            .flex()
            .when(failed, |d| {
                d.child(
                    if zrzur_media::supported() {
                        t("Try again")
                    } else {
                        t("Open file")
                    }
                    .into_owned(),
                )
            })
            .when(!failed && !rtl, |d| {
                d.child(media_time(current)).child(
                    div()
                        .opacity(0.65)
                        .child(format!(" / {}", media_time(duration))),
                )
            })
            // (lane media) as the inline player (lane rtlfix) and the web:
            // `{current}<span> / {duration}</span>` in a right-to-left
            // paragraph runs its numbers right to left, "0:19 / 0:08"
            .when(!failed && rtl, |d| {
                d.child(
                    div()
                        .opacity(0.65)
                        .child(format!("{} / ", media_time(duration))),
                )
                .child(media_time(current))
            });
        let seek = self.seek_bar(p.accent, cx);
        let volume = self.volume(fg, cx);
        let full = video.then(|| {
            self.button(
                "media-full",
                if self.fullscreen {
                    "arrows-in"
                } else {
                    "arrows-out"
                },
                false,
                fg,
            )
            .tooltip(crate::ui::kit::tooltip::tooltip(
                if self.fullscreen {
                    t("Exit fullscreen")
                } else {
                    t("Fullscreen")
                }
                .into_owned(),
            ))
            .on_click(cx.listener(|p, _, window, cx| p.toggle_fullscreen(window, cx)))
        });

        let root = div()
            .id(SharedString::from(format!("media-player:{}", self.src)))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .text_color(fg)
            .on_mouse_move(cx.listener(|p, ev: &MouseMoveEvent, _, cx| {
                match (p.dragging, ev.pressed_button) {
                    (Some(Drag::Seek), Some(MouseButton::Left)) => p.seek_at(ev.position.x, cx),
                    (Some(Drag::Volume), Some(MouseButton::Left)) => p.volume_at(ev.position.y, cx),
                    (Some(_), _) => p.dragging = None,
                    _ => {}
                }
                p.wake_controls(cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|p, _, _, _| p.dragging = None),
            );

        if !video {
            // `.z-media-player--audio`: one row, transparent
            return root
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .py(px(2.))
                        .min_h(px(36.))
                        .when(rtl, |d| d.flex_row_reverse())
                        .child(play_btn)
                        .child(time)
                        .child(div().flex_1().min_w(px(28.)).child(seek))
                        .child(volume),
                )
                .into_any_element();
        }

        let picture = super::surface(&self.src, window, cx);
        let big_play = (!playing && !failed).then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id(SharedString::from(format!("media-bigplay:{}", self.src)))
                        .size(px(60.))
                        .rounded(px(12.)) // (lane buttons) no icon in a circle
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(p.accent)
                        .hover(|d| d.bg(p.accent_hover))
                        .shadow(vec![BoxShadow {
                            color: gpui::black().opacity(0.45),
                            offset: point(px(0.), px(8.)),
                            blur_radius: px(28.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                        .cursor_pointer()
                        // (lane media) the picture under it toggles on a click
                        // too: both together played and paused at once, so
                        // the button seemed to do nothing
                        .occlude()
                        .child(if ended {
                            icons::icon("arrow-counter-clockwise", 26., gpui::white())
                        } else {
                            icons::filled("play", 26., gpui::white())
                        })
                        .on_click(cx.listener(|p, _, _, cx| p.toggle_play(cx))),
                )
        });
        let fade = tokens::rgba(8, 10, 18, 0.92);
        let clear = gpui::transparent_black();
        // over controls faded out: a press there only brings them back (the
        // bar kept its presses while unseen, so it jumped or muted blindly)
        let shield = || {
            idle.then(|| {
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_move(cx.listener(|p, _: &MouseMoveEvent, _, cx| p.wake_controls(cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| p.wake_controls(cx)),
                    )
            })
        };
        let bar = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .pt(px(self.scaled(24., 72.)))
            .px(px(self.scaled(10., 28.)))
            .pb(px(self.scaled(6., 18.)))
            // (lane media) a press on the bar is the bar's: it does
            // not also reach the picture's play/pause under it (the
            // two toggles cancelled out). Not `occlude`: the root's
            // mouse moves (seek drag, waking the controls) go on.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .bg(linear_gradient(
                180.,
                linear_color_stop(clear, 0.),
                linear_color_stop(fade, 1.),
            ))
            .flex()
            .flex_col()
            .child(seek)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(self.scaled(6., 10.)))
                    .min_h(px(self.scaled(32., 48.)))
                    .when(rtl, |d| d.flex_row_reverse())
                    .child(play_btn)
                    .child(time)
                    .child(volume)
                    .children(full),
            )
            .children(shield());
        let top = self.title.clone().filter(|_| self.fullscreen).map(|name| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top_0()
                .pt(px(22.))
                .pb(px(64.))
                .px(px(32.))
                .flex()
                .when(rtl, |d| d.flex_row_reverse())
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(tokens::rgba(8, 10, 18, 0.7), 0.),
                    linear_color_stop(clear, 1.),
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(18.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(name),
                )
        });
        // the controls come quickly and leave gently
        let shown = |el: gpui::Div, id: &'static str| {
            let ms = crate::ui::kit::motion::slow(if idle { 260 } else { 120 });
            el.with_animation(
                SharedString::from(format!("{id}:{idle}")),
                Animation::new(Duration::from_millis(ms.max(1))),
                move |d, k| d.opacity(if idle { 1. - k } else { k }),
            )
        };
        let said = self.said.clone().map(|what| {
            div()
                .absolute()
                .top(px(self.scaled(16., 72.)))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(16.))
                        .py(px(8.))
                        .rounded(px(12.))
                        .bg(gpui::black().opacity(0.62))
                        .text_size(px(self.scaled(13., 18.)))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(what),
                )
        });
        root.size_full()
            .bg(if self.fullscreen {
                gpui::black()
            } else {
                tokens::hex(0x080A10)
            })
            .when(!self.fullscreen, |d| d.rounded(px(12.)))
            .when(self.fullscreen, |d| {
                // the wheel is the volume: 5 % for each 40 px of travel
                d.on_scroll(cx.listener(|p, ev: &ScrollWheelEvent, _, cx| {
                    p.wheel += f32::from(ev.delta.pixel_delta(px(20.)).y);
                    let steps = (p.wheel / 40.).trunc();
                    if steps != 0. {
                        p.wheel -= steps * 40.;
                        p.step_volume(0.05 * steps.clamp(-4., 4.), cx);
                    }
                }))
            })
            .child(
                div()
                    .id(SharedString::from(format!("media-surface:{}", self.src)))
                    .absolute()
                    .inset_0()
                    .child(picture)
                    // twice: full screen or back (the second press undoes the
                    // first one's play or pause)
                    .on_click(cx.listener(|p, ev: &ClickEvent, window, cx| {
                        p.toggle_play(cx);
                        if ev.click_count() == 2 {
                            p.toggle_fullscreen(window, cx);
                        }
                    })),
            )
            .children(big_play)
            .children(top.map(|d| shown(d, "media-top")))
            .child(shown(bar, "media-bar"))
            .children(said)
            .into_any_element()
    }
}

/// `media-test <url-or-path>`: a window with the player (720 x 460 for a
/// video, 480 x 120 for a sound), playing at once.
pub fn open_test(src: String, cx: &mut App) {
    let kind = kind_of(&src);
    let size = if kind == Kind::Video {
        gpui::size(px(720.), px(460.))
    } else {
        gpui::size(px(480.), px(120.))
    };
    let bounds = gpui::Bounds::centered(None, size, cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("media-test".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    log::info!("media-test {src}");
    *LAST_TEST.lock() = src.clone();
    // the task must live on: dropping it cancels the window
    let opening = cx.open_window(options, move |window, cx| {
        let view: Entity<Player> = cx.new(|cx| Player::new(src, None, kind, false, cx));
        view.read(cx).focus.clone().focus(window, cx);
        TEST_PLAYER.with(|t| *t.borrow_mut() = Some(view.downgrade()));
        let shell = cx.new(|_| TestShell {
            player: view.clone(),
        });
        cx.new(|cx| gpui_component::Root::new(shell, window, cx))
    });
    cx.spawn(async move |_| {
        if let Ok(w) = opening.await {
            TEST_WINDOW.with(|f| f.set(Some(w.into())));
        }
    })
    .detach();
}

thread_local! {
    /// the last `media-test` window and its player, for `media-test-cmd full`
    static TEST_WINDOW: Cell<Option<gpui::AnyWindowHandle>> = const { Cell::new(None) };
    static TEST_PLAYER: std::cell::RefCell<Option<gpui::WeakEntity<Player>>> = const { std::cell::RefCell::new(None) };
    /// the last full-screen player window opened
    static FULL_WINDOW: Cell<Option<gpui::AnyWindowHandle>> = const { Cell::new(None) };
}

/// `media-test-cmd full`: the test player full screen, or, when a
/// full-screen player is open, that one closed (its Escape)
fn test_full(cx: &mut App) {
    if let Some(w) = FULL_WINDOW.with(|f| f.take())
        && w.update(cx, |_, window, _| window.remove_window()).is_ok()
    {
        log::info!("media-test: full screen closed");
        return;
    }
    let (Some(w), Some(p)) = (
        TEST_WINDOW.with(|f| f.get()),
        TEST_PLAYER.with(|t| t.borrow().as_ref().and_then(|p| p.upgrade())),
    ) else {
        log::info!("media-test: no test player for full screen");
        return;
    };
    let r = w.update(cx, |_, window, cx| {
        p.update(cx, |p, cx| p.toggle_fullscreen(window, cx))
    });
    log::info!(
        "media-test: full screen opened ({})",
        if r.is_ok() { "ok" } else { "window gone" }
    );
}

/// The file of the last `media-test` window
static LAST_TEST: parking_lot::Mutex<String> = parking_lot::Mutex::new(String::new());

/// The file of the last `media-test` window (its engine is never collected)
pub(super) fn last_test() -> String {
    LAST_TEST.lock().clone()
}

/// `media-test-cmd play|pause|seek <s>|mute|vol <0..1>|full`: drives the
/// last test player opened (for the lane's checks)
pub fn test_cmd(rest: &str, cx: &mut App) {
    let mut it = rest.split_whitespace();
    let what = it.next().unwrap_or("");
    let arg = it.next().and_then(|a| a.parse::<f64>().ok()).unwrap_or(0.0);
    let last = LAST_TEST.lock().clone();
    if let Some(e) = super::peek(&last) {
        match what {
            "play" => e.play(),
            "pause" => e.pause(),
            "seek" => e.seek(arg),
            "mute" => e.set_muted(!e.muted()),
            "vol" => e.set_volume(arg as f32),
            "full" => test_full(cx),
            "info" => log::info!(
                "media-test: {:?} at {:.2} / {:.2} s, serial {}, volume {} muted {}, video {:?}",
                e.state(),
                e.position(),
                e.duration(),
                e.serial(),
                e.volume(),
                e.muted(),
                e.video_size()
            ),
            _ => {}
        }
    }
    super::wake(cx);
    cx.refresh_windows();
}

struct TestShell {
    player: Entity<Player>,
}

impl Render for TestShell {
    fn render(&mut self, _w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let video = self.player.read(cx).video();
        div()
            .size_full()
            .bg(p.bg_chat)
            .p(px(16.))
            .flex()
            .flex_col()
            .justify_center()
            .child(
                div()
                    .when(video, |d| d.flex_1())
                    .w_full()
                    .child(self.player.clone()),
            )
    }
}
