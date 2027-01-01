//! (lane pagesx) `src/interface/designs/Dock.tsx` (you, in what you try
//! on: beside the gallery on a wide page, a bar along the bottom that opens
//! upward on a narrow one; Save is the one action), with
//! `designs/Mirror.tsx` (the profile, a chat line and a member row, one
//! under the other) drawn from `designs/Scenes.tsx` (`WornAvatar`,
//! `ChatLine`, `ListMember`, `ChatScene`, `MembersScene`), and
//! `FlockStage.tsx` `flyToDock` (a copy flies from the tap to you).
//!
//! The profile in the mirror is the card's look (the theme's colours, the
//! avatar in its decoration, the name in its colour and weight, a frame
//! round it), not the whole profile card with your games.

use std::cell::Cell;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Context, FontWeight, Hsla,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, anchored, canvas, deferred, div, img,
    linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use crate::image_cache::fit_shown;

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self, Variant};
use super::Page;
use super::data;

/// `LOOK_SIDE_PX`: how wide the page has to be for you to stand beside it.
pub(super) const LOOK_SIDE_PX: f32 = 1100.;

thread_local! {
    /// where the ring with you was last drawn (`[data-dock-ring]`)
    static RING: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
    /// the flight under way: where it started, and its number
    static FLIGHT: Cell<Option<(Point<Pixels>, u64, Instant)>> = const { Cell::new(None) };
    static FLIGHTS: Cell<u64> = const { Cell::new(0) };
    /// the bottom sheet is open
    static OPEN: Cell<bool> = const { Cell::new(false) };
}

const FLY_MS: u64 = 560;

/// Opens or closes the bar's preview (development command).
pub fn toggle_open() {
    OPEN.with(|c| c.set(!c.get()));
}

/// `flyToDock`: a copy flies from `at` to you (not with reduced motion).
pub fn fly(at: Point<Pixels>, cx: &mut App) {
    if crate::ui::kit::motion::reduced(cx) || RING.with(Cell::get).is_none() {
        return;
    }
    let n = FLIGHTS.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    FLIGHT.with(|c| c.set(Some((at, n, Instant::now()))));
}

fn hex(v: &Value) -> Option<Hsla> {
    let s = v.as_str()?.trim_start_matches('#');
    let n = u32::from_str_radix(s.get(..6)?, 16).ok()?;
    Some(gpui::rgb(n).into())
}

fn colours(style: &Value, key: &str) -> Vec<Hsla> {
    style
        .get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(hex).collect())
        .unwrap_or_default()
}

/// `nameStyle`: the name's colour (the first of a gradient: GPUI paints
/// text in one colour) and the font's weight.
fn name_look(style: &Value) -> (Option<Hsla>, FontWeight) {
    let colour = colours(style, "name_colour").first().copied();
    let font = style
        .get("name_font")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let weight = data::NAME_FONTS
        .iter()
        .find(|f| f.0 == font)
        .map(|f| FontWeight(f32::from(f.1)))
        .unwrap_or(FontWeight::SEMIBOLD);
    (colour, weight)
}

impl Page {
    pub(super) fn style_file(&self, style: &Value, field: &str, cx: &App) -> Option<String> {
        let worn = style
            .get(field)
            .and_then(Value::as_str)
            .is_some_and(|v| v.starts_with("c:"));
        let file = style
            .get(format!("{field}_file"))
            .and_then(Value::as_str)
            .filter(|f| !f.is_empty() && worn)?;
        let base = self.state.read(cx).config.as_ref()?.files_url()?;
        Some(format!("{}/decorations/{file}", base.trim_end_matches('/')))
    }

    /// `WornAvatar`: you in the style's decoration.
    pub(super) fn worn_avatar(
        &self,
        style: &Value,
        size: f32,
        online: bool,
        cx: &App,
    ) -> AnyElement {
        self.worn_avatar_in(style, size, online, false, cx)
    }

    /// [`Self::worn_avatar`]; `moving`: the decoration plays.
    pub(super) fn worn_avatar_in(
        &self,
        style: &Value,
        size: f32,
        online: bool,
        moving: bool,
        cx: &App,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let (url, _) = self.wearer(cx);
        let decoration = self.style_file(style, "decoration", cx);
        div()
            .relative()
            .size(px(size))
            .flex_none()
            .child(crate::ui::avatar::avatar(url, size, &p, None))
            // `AvatarDecoration`: the art 1.5x the avatar, centred on it
            .children(decoration.map(|u| {
                let room = size * 0.25;
                crate::ui::profile::worn::art(
                    &u,
                    size + room * 2.,
                    size + room * 2.,
                    ObjectFit::Contain,
                    moving,
                )
                .absolute()
                .top(px(-room))
                .left(px(-room))
                .size(px(size + room * 2.))
            }))
            .when(online, |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .when(!crate::ui::is_rtl(), |d| d.right_0())
                        .when(crate::ui::is_rtl(), |d| d.left_0())
                        .size(px(12.))
                        .rounded_full()
                        .border_2()
                        .border_color(tok::bg_page())
                        .bg(crate::ui::frame::tok::current().presence_online),
                )
            })
            .into_any_element()
    }

    pub(super) fn styled_name(&self, style: &Value, size: f32, cx: &App) -> gpui::Div {
        let (_, name) = self.wearer(cx);
        let (colour, weight) = name_look(style);
        kit::auto_dir(&name)
            .min_w_0()
            .truncate()
            .text_size(px(size))
            .font_weight(weight)
            .text_color(colour.unwrap_or(tok::fg_primary()))
    }

    /// `ProfilePreview`: your own card as people see it, wearing `style`;
    /// it takes no clicks (`inert`). Before you are known: the old drawing.
    fn mirror_profile(&self, style: &Value, cx: &App) -> AnyElement {
        let worn: Option<zrzur_core::models::UserStyle> =
            serde_json::from_value(style.clone()).ok();
        let (_, room_top, room_bottom) = crate::ui::profile::looks::frame_room(worn.as_ref(), 360.);
        match &self.card {
            Some(card) => div()
                .id("designs-card")
                .relative()
                .w_full()
                .flex()
                .justify_center()
                // the frame stands past the card: its room above (over the
                // heading) and below (over the chat scene)
                .pt(px(room_top))
                .pb(px(room_bottom))
                .child(card.clone())
                .child(
                    div()
                        .id("designs-card-inert")
                        .absolute()
                        .inset_0()
                        .occlude(),
                )
                .into_any_element(),
            None => self.mirror_sample(style, cx),
        }
    }

    /// Gives the preview card the style it shows (only when that changed:
    /// a new style draws the card again)
    pub(super) fn sync_card(&self, style: &Value, effect: bool, cx: &mut gpui::Context<Self>) {
        let Some(card) = self.card.clone() else {
            return;
        };
        {
            let last = self.card_style.borrow();
            if last.0 == *style && last.1 == effect {
                return;
            }
        }
        *self.card_style.borrow_mut() = (style.clone(), effect);
        let parsed = serde_json::from_value(style.clone()).unwrap_or_default();
        card.update(cx, |v, cx| v.set_preview(parsed, effect, cx));
    }

    /// `setReplay(n + 1)`: the effect over the card plays once more
    pub(super) fn play_again(&mut self, cx: &mut gpui::Context<Self>) {
        self.replay = self.replay.wrapping_add(1);
        if let Some(card) = self.card.clone() {
            card.update(cx, |v, cx| v.replay_effect(cx));
        }
    }

    /// `shown`: what you try on, with what a resting pointer peeks at
    pub(super) fn mirror_style(&self) -> Value {
        let mut v = self.style();
        if let (Some(o), Some(Value::Object(add))) = (v.as_object_mut(), self.peek.as_ref()) {
            for (k, val) in add {
                o.insert(k.clone(), val.clone());
            }
        }
        v
    }

    /// `useRest`: the pointer rested 200 ms on tile `index`: its effect plays
    /// and the mirror peeks at it
    pub(super) fn rest_on(&mut self, index: usize, wear: Value, cx: &mut gpui::Context<Self>) {
        let wait = cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    v.peek = wear.is_object().then_some(wear);
                    v.start_play(index);
                    cx.notify();
                });
            },
        );
        self.rest = Some((index, wait));
    }

    /// The pointer left tile `index`
    pub(super) fn rest_off(&mut self, index: usize, cx: &mut gpui::Context<Self>) {
        // only its own: tiles hear of the pointer in their order in the wall,
        // so a tile left after the next was entered stopped that one too
        if self.rest.as_ref().is_some_and(|(at, _)| *at == index) {
            self.rest = None;
            self.peek = None;
        }
        if self.playing == Some(index) {
            self.playing = None;
            self.peek = None;
        }
        cx.notify();
    }

    /// `start`: the tile's effect plays from its beginning
    pub(super) fn start_play(&mut self, index: usize) {
        self.playing = Some(index);
        self.play_clock.set(None);
    }

    /// The sample card (`SampleStage`), until your own account is known.
    fn mirror_sample(&self, style: &Value, cx: &App) -> AnyElement {
        let theme = colours(style, "theme");
        let handle = {
            let s = self.state.read(cx);
            let me = s.store.me.clone().unwrap_or_default();
            s.store
                .users
                .get(&me)
                .map(|u| u.username.clone())
                .unwrap_or_default()
        };
        let banner = match theme.as_slice() {
            [a, b, ..] => div().h(px(120.)).bg(linear_gradient(
                180.,
                linear_color_stop(*a, 0.),
                linear_color_stop(*b, 1.),
            )),
            [a] => div().h(px(120.)).bg(*a),
            [] => div().h(px(120.)).bg(tok::bg_raised()),
        };
        let card = v_flex()
            .w_full()
            .rounded(px(14.))
            .overflow_hidden()
            .bg(tok::box_bg())
            .border_1()
            .border_color(tok::card_border())
            .child(banner)
            .child(
                v_flex()
                    .px(px(16.))
                    .pb(px(16.))
                    .gap(px(4.))
                    .child(
                        hrow().child(
                            div()
                                .mt(px(-44.))
                                .p(px(4.))
                                .rounded_full()
                                .bg(tok::box_bg())
                                .w(px(88.))
                                .child(self.worn_avatar(style, 80., true, cx)),
                        ),
                    )
                    .child(
                        self.styled_name(style, 20., cx)
                            .line_height(px(26.))
                            .mt(px(8.)),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(tok::fg_secondary())
                            .child(handle),
                    ),
            );
        // a community frame stands round the card (`frameRoomOf`: the
        // template is 400 x 510 with the card at 30, 70 .. 470, 340 wide)
        match self.style_file(style, "profile_frame", cx) {
            Some(url) => {
                let k = 360. / 340.;
                div()
                    .relative()
                    .pl(px(30. * k))
                    .pr(px(30. * k))
                    .pt(px(70. * k))
                    .pb(px(40. * k))
                    .child(card)
                    .child(
                        img(fit_shown(&url, 360. + 60. * k, 510. * k))
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    )
                    .into_any_element()
            }
            None => card.into_any_element(),
        }
    }

    /// `ChannelPanel` / the member list's panel: a bar, then the rows.
    fn scene_panel(icon: &str, title: String, body: impl IntoElement) -> gpui::Div {
        v_flex()
            .w_full()
            .rounded(px(14.))
            .overflow_hidden()
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::bg_page())
            .child(
                hrow()
                    .h(px(44.))
                    .px(px(16.))
                    .gap(px(8.))
                    .items_center()
                    .border_b_1()
                    .border_color(tok::card_border())
                    .bg(tok::box_bg())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_secondary())
                    .child(crate::ui::menus::icons::icon(icon, 16., tok::fg_muted()))
                    .child(title),
            )
            .child(body)
    }

    /// `Mirror`: the profile, in a chat, in the member list.
    pub(super) fn mirror(&self, style: &Value, cx: &App) -> AnyElement {
        let caption = |text: String| {
            kit::start(div())
                .mt(px(8.))
                .px(px(2.))
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_muted())
                .child(text)
        };
        // the two small scenes play as your card above them does
        let moving = crate::ui::profile::looks::motion(cx);
        // `ChatScene`: your own message
        let chat = hrow()
            .px(px(16.))
            .py(px(12.))
            .gap(px(14.))
            .items_start()
            .child(self.worn_avatar_in(style, 36., false, moving, cx))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .child(
                        hrow()
                            .gap(px(8.))
                            .items_center()
                            .child(self.styled_name(style, 15., cx))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_muted())
                                    .child("20:14"),
                            ),
                    )
                    .child(
                        kit::start(div())
                            .text_size(px(15.))
                            .line_height(px(22.))
                            .text_color(tok::fg_primary())
                            .child(t("Count me in. Give me ten minutes.").into_owned()),
                    ),
            );
        // `ListMember`: your row on the style's nameplate
        let plate = self.style_file(style, "nameplate", cx);
        let row = div()
            .relative()
            .mx(px(8.))
            .h(px(42.))
            .rounded(px(8.))
            .overflow_hidden()
            .children(plate.clone().map(|u| {
                crate::ui::profile::worn::art(&u, 448., 42., ObjectFit::Cover, moving)
                    .absolute()
                    .inset_0()
                    .size_full()
            }))
            .child(
                hrow()
                    .absolute()
                    .inset_0()
                    .px(px(8.))
                    .gap(px(12.))
                    .items_center()
                    .child(self.worn_avatar_in(style, 32., true, moving, cx))
                    .child(
                        self.styled_name(style, 15., cx)
                            .when(plate.is_some(), |d| d.text_color(gpui::white())),
                    ),
            );
        v_flex()
            .w_full()
            .max_w(px(360.))
            .mx_auto()
            .gap(px(6.))
            .child(self.mirror_profile(style, cx))
            .child(caption(t("In a chat").into_owned()))
            .child(Self::scene_panel("hash", t("general").into_owned(), chat))
            .child(caption(t("In the member list").into_owned()))
            .child(Self::scene_panel(
                "users-three",
                t("Online").into_owned(),
                div().py(px(8.)).child(row),
            ))
            .into_any_element()
    }

    /// `Status`: saved (with Undo), or why not.
    fn dock_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(e) = &self.try_on.error {
            return Some(
                div()
                    .px(px(8.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::danger())
                    .child(e.clone())
                    .into_any_element(),
            );
        }
        if self.try_on.saved.is_some() && !self.try_on_changed() {
            let me = cx.entity().downgrade();
            let online: Hsla = crate::ui::frame::tok::current().presence_online;
            return Some(
                hrow()
                    .px(px(8.))
                    .gap(px(8.))
                    .items_center()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::fg_primary())
                    // a 6 px dot says it went well (Maher: no circled checks as status)
                    .child(div().flex_none().size(px(6.)).rounded_full().bg(online))
                    .child(
                        div()
                            .flex_1()
                            .child(crate::ui::dir_text::says(t("Saved to your profile."))),
                    )
                    .child(
                        div()
                            .id("designs-undo")
                            .min_h(px(32.))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .font_weight(FontWeight::SEMIBOLD)
                            .underline()
                            .text_color(tok::fg_primary())
                            .on_click(move |_, _, cx| {
                                let _ = me.update(cx, |v, cx| v.try_on_undo(cx));
                            })
                            .child(t("Undo").into_owned()),
                    )
                    .into_any_element(),
            );
        }
        None
    }

    fn hint(&self) -> String {
        match &self.try_on.last_name {
            Some(n) => n.clone(),
            None if self.try_on_changed() => t("Not saved yet").into_owned(),
            None => t("Tap any design to try it on").into_owned(),
        }
    }

    fn save_button(&self, id: &'static str, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let p = crate::ui::colors(cx);
        let me = cx.entity().downgrade();
        let label = if self.try_on.saving {
            t("Saving…")
        } else {
            t("Save")
        }
        .into_owned();
        parts::button(&p, id, label, Variant::Filled)
            .when(self.try_on.saving, |d| d.opacity(0.6))
            .on_click(move |_, _, cx| {
                let _ = me.update(cx, |v, cx| v.try_on_save(cx));
            })
    }

    /// The ring you stand in: where a flight lands.
    fn ring(&self, style: &Value, cx: &App) -> AnyElement {
        div()
            .relative()
            .size(px(48.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(self.worn_avatar(style, 40., false, cx))
            .child(
                canvas(
                    |bounds, _, _| RING.with(|c| c.set(Some(bounds))),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    /// `Side`: always open, the preview and Save.
    pub(super) fn render_dock_side(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let _style = self.style();
        self.sync_card(&self.mirror_style(), false, cx);
        let me = cx.entity().downgrade();
        let changed = self.try_on_changed();
        RING.with(|c| c.set(None));
        let head = hrow()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .pb(px(4.))
            .child(
                v_flex()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_primary())
                            .child(t("Your look").into_owned()),
                    )
                    .child(
                        kit::auto_dir(&self.hint())
                            .truncate()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(tok::fg_muted()),
                    ),
            )
            .when(changed, |d| {
                d.child(
                    hrow()
                        .id("designs-reset")
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .h(px(32.))
                        .px(px(10.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(tok::border_subtle())
                        .bg(tok::bg_raised())
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_secondary())
                        .cursor_pointer()
                        .hover(|d| d.text_color(tok::fg_primary()).bg(tok::nav_selected()))
                        .on_click(move |_, _, cx| {
                            let _ = me.update(cx, |v, cx| v.try_on_reset(cx));
                        })
                        .child(crate::ui::menus::icons::icon(
                            "arrow-counter-clockwise",
                            14.,
                            tok::fg_secondary(),
                        ))
                        .child(t("Reset").into_owned()),
                )
            });
        let status = self.dock_status(cx);
        let foot = (changed || status.is_some()).then(|| {
            v_flex()
                .flex_none()
                .gap(px(8.))
                .pt(px(12.))
                .border_t_1()
                .border_color(tok::border_subtle())
                .children(status)
                .when(changed, |d| {
                    d.child(self.save_button("designs-save", cx).w_full())
                })
        });
        // `SidePanel`: no box round it; the head and foot stay, only the
        // preview between them scrolls (its place and height: the page's)
        v_flex()
            .size_full()
            .min_h_0()
            .child(head)
            .child(
                div()
                    .id("designs-look-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb(px(16.))
                    .child(self.mirror(&self.mirror_style(), cx)),
            )
            .children(foot)
            .into_any_element()
    }

    /// `Bottom`: you, small, opening upward into the preview.
    pub(super) fn render_dock_bottom(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let style = self.style();
        self.sync_card(&self.mirror_style(), false, cx);
        let me = cx.entity().downgrade();
        let open = OPEN.with(Cell::get);
        let changed = self.try_on_changed();
        let status = self.dock_status(cx);
        let toggle_me = me.clone();
        let you = hrow()
            .id("designs-you")
            .flex_1()
            .min_w_0()
            .min_h(px(48.))
            .pl(px(4.))
            .pr(px(8.))
            .gap(px(12.))
            .items_center()
            .rounded(px(10.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::bg_raised()))
            .tooltip(move |window, cx| {
                crate::ui::kit::tooltip::tooltip(
                    if open {
                        t("Hide preview")
                    } else {
                        t("Show preview")
                    }
                    .into_owned(),
                )(window, cx)
            })
            .on_click(move |_, _, cx| {
                OPEN.with(|c| c.set(!c.get()));
                let _ = toggle_me.update(cx, |_, cx| cx.notify());
            })
            .child(self.ring(&style, cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(self.styled_name(&style, 15., cx).line_height(px(20.)))
                    .child(
                        kit::auto_dir(&self.hint())
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(tok::fg_muted()),
                    ),
            )
            .child(crate::ui::menus::icons::icon(
                if open { "caret-down" } else { "caret-up" },
                16.,
                tok::fg_muted(),
            ));
        let p = crate::ui::colors(cx);
        let sheet = open.then(|| {
            let reset_me = me.clone();
            v_flex()
                .id("designs-sheet")
                .max_h(px(560.))
                .overflow_y_scroll()
                .p(px(4.))
                .gap(px(12.))
                .child(self.mirror(&self.mirror_style(), cx))
                .when(changed, |d| {
                    d.child(
                        parts::button(
                            &p,
                            "designs-sheet-reset",
                            t("Reset").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = reset_me.update(cx, |v, cx| v.try_on_reset(cx));
                        }),
                    )
                })
        });
        let bar = v_flex()
            .id("designs-dock")
            .w(px(480.))
            .max_w_full()
            .gap(px(8.))
            .p(px(8.))
            .rounded(px(14.))
            .border_1()
            .border_color(tok::border_subtle())
            // a step darker than the other floating boxes
            .bg(tok::box_bg().blend(super::designs_page().opacity(0.35)))
            .shadow(crate::ui::frame::tok::current().popover_lift())
            .children(sheet)
            .children(status)
            .child(
                hrow()
                    .gap(px(8.))
                    .items_center()
                    .min_w_0()
                    .child(you)
                    .when(changed, |d| d.child(self.save_button("designs-save", cx))),
            );
        div()
            .absolute()
            .bottom(px(12.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .px(px(12.))
            .child(bar)
            .into_any_element()
    }

    /// The copy on its way to you (`flyToDock`), above everything.
    pub(super) fn render_flight(&self, cx: &App) -> Option<AnyElement> {
        let (from, n, started) = FLIGHT.with(Cell::get)?;
        if started.elapsed() > Duration::from_millis(FLY_MS + 100) {
            FLIGHT.with(|c| c.set(None));
            return None;
        }
        let ring = RING.with(Cell::get)?;
        let style = self.style();
        let size = 56.;
        let end = point(
            ring.center().x - px(size / 2.),
            ring.center().y - px(size / 2.),
        );
        let start = point(from.x - px(size / 2.), from.y - px(size / 2.));
        // a short arc up, then the dive
        let mid = point((start.x + end.x) / 2., start.y.min(end.y) - px(64.));
        let copy = self.worn_avatar(&style, size, false, cx);
        Some(
            deferred(
                anchored()
                    .position(start)
                    .child(div().size(px(size)).child(copy).with_animation(
                        SharedString::from(format!("designs-fly-fade-{n}")),
                        Animation::new(Duration::from_millis(FLY_MS)),
                        // it gives way to you in the ring as it lands
                        |el, d| {
                            el.opacity(if d > 0.85 {
                                ((1. - d) / 0.15).max(0.)
                            } else {
                                1.
                            })
                        },
                    ))
                    .with_animation(
                        SharedString::from(format!("designs-fly-{n}")),
                        Animation::new(Duration::from_millis(FLY_MS))
                            .with_easing(crate::ui::kit::motion::cubic_bezier(0.2, 0., 0., 1.)),
                        move |a, d| {
                            let lerp = |a: Point<Pixels>, b: Point<Pixels>, k: f32| {
                                point(a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k)
                            };
                            let at = if d < 0.35 {
                                lerp(start, mid, d / 0.35)
                            } else {
                                lerp(mid, end, (d - 0.35) / 0.65)
                            };
                            a.position(at)
                        },
                    ),
            )
            .with_priority(10)
            .into_any_element(),
        )
    }
}
