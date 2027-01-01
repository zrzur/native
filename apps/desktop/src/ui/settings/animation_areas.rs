//! Appearance → Animations, the part under the two switches
//! (`AnimationSettings.tsx`): "Separate opening and closing", the part
//! picker chips, the live preview with "Play preview", "Animate this part"
//! and, per phase, Style / Direction / Duration / Speed curve, then the two
//! resets. Everything edits the saved `motion` store (the web's
//! `state.motion.setPhase / setEnabled / setAdvanced / reset`) and puts the
//! result in effect at once.
//!
//! The preview plays the part's opening, holds 700 ms, plays its closing,
//! rests 250 ms and opens again (the web's `play()`), as ONE animation keyed
//! by the settings, so it replays when a setting changes and stops drawing
//! when it is done. Scale and blur play as fades with the small rise
//! `motion::enter` uses, until GPUI can scale a subtree (K29).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::borrow::Cow;
use std::cell::Cell;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Div, ElementId, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, div, prelude::FluentBuilder as _, px, relative,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Row, Section, Variant, hrow, row, select, slider, toggle};
use crate::theme::Palette;
use crate::ui::is_rtl;
use crate::ui::kit::motion::{
    self, MAX_DURATION, MOTION_AREAS, MotionArea, MotionDirection, MotionEasing, MotionPhase,
    MotionStyle, ResolvedMotion,
};
use crate::ui::kit::presence::{self, lerp_color};

thread_local! {
    /// The part being edited (the web starts on "popouts").
    static SELECTED: Cell<MotionArea> = const { Cell::new(MotionArea::Popouts) };
    /// Bumped by "Play preview".
    static ROUND: Cell<u64> = const { Cell::new(0) };
}

const PREVIEW_HOLD_MS: u64 = 700;
const PREVIEW_REST_MS: u64 = 250;

const STYLES: [MotionStyle; 9] = [
    MotionStyle::None,
    MotionStyle::Fade,
    MotionStyle::Slide,
    MotionStyle::Scale,
    MotionStyle::Blur,
    MotionStyle::Rise,
    MotionStyle::Glide,
    MotionStyle::Pop,
    MotionStyle::Unfold,
];
const DIRECTIONS: [MotionDirection; 4] = [
    MotionDirection::Up,
    MotionDirection::Down,
    MotionDirection::Start,
    MotionDirection::End,
];
const EASINGS: [MotionEasing; 6] = [
    MotionEasing::Smooth,
    MotionEasing::Settle,
    MotionEasing::Accelerate,
    MotionEasing::Even,
    MotionEasing::Bouncy,
    MotionEasing::Linear,
];

fn key(a: MotionArea) -> &'static str {
    match a {
        MotionArea::Servers => "servers",
        MotionArea::Channels => "channels",
        MotionArea::Settings => "settings",
        MotionArea::Popouts => "popouts",
        MotionArea::ContextMenus => "contextMenus",
        MotionArea::Tooltips => "tooltips",
        MotionArea::Messages => "messages",
        MotionArea::ChannelList => "channelList",
        MotionArea::Modals => "modals",
        MotionArea::Backdrop => "backdrop",
        MotionArea::Panels => "panels",
    }
}

/// `areaText(area)`: (name, description)
fn area_text(a: MotionArea) -> (Cow<'static, str>, Cow<'static, str>) {
    match a {
        MotionArea::Servers => (
            t("Switching servers"),
            t("The channel list and page when you open another server."),
        ),
        MotionArea::Channels => (
            t("Switching channels"),
            t("The page when you open another channel or conversation."),
        ),
        MotionArea::Settings => (t("Settings pages"), t("Each settings page as it opens.")),
        MotionArea::Popouts => (
            t("Popouts"),
            t("Profile cards and suggestions while you type."),
        ),
        MotionArea::ContextMenus => (t("Context menus"), t("Menus that open with a right-click.")),
        MotionArea::Tooltips => (
            t("Tooltips"),
            t("Small labels that appear when you point at a button."),
        ),
        MotionArea::Messages => (
            t("New and deleted messages"),
            t("Messages from others as they arrive, and messages as they are removed."),
        ),
        MotionArea::ChannelList => (
            t("Channel categories"),
            t("Channel rows when you open or close a category."),
        ),
        MotionArea::Modals => (t("Dialogs"), t("Windows that open on top of the app.")),
        MotionArea::Backdrop => (
            t("Dialog background"),
            t("The dimmed page behind a dialog."),
        ),
        MotionArea::Panels => (
            t("Side panels"),
            t("Member list, search results and pinned messages."),
        ),
    }
}

fn style_name(s: MotionStyle) -> Cow<'static, str> {
    match s {
        MotionStyle::None => t("None"),
        MotionStyle::Fade => t("Fade"),
        MotionStyle::Slide => t("Slide"),
        MotionStyle::Scale => t("Scale"),
        MotionStyle::Blur => t("Blur"),
        MotionStyle::Rise => t("Rise"),
        MotionStyle::Glide => t("Glide"),
        MotionStyle::Pop => t("Pop"),
        MotionStyle::Unfold => t("Unfold"),
    }
}

fn easing_name(e: MotionEasing) -> Cow<'static, str> {
    match e {
        MotionEasing::Smooth => t("Smooth"),
        MotionEasing::Settle => t("Soft landing"),
        MotionEasing::Accelerate => t("Speed up"),
        MotionEasing::Even => t("Even"),
        MotionEasing::Bouncy => t("Bouncy"),
        MotionEasing::Linear => t("Steady"),
    }
}

fn direction_name(d: MotionDirection) -> Cow<'static, str> {
    match d {
        MotionDirection::Up => t("From below"),
        MotionDirection::Down => t("From above"),
        MotionDirection::Start => t("From the start"),
        MotionDirection::End => t("From the end"),
    }
}

/// The store's spelling of a kit enum ("rise", "settle", "up" …).
fn word(v: impl std::fmt::Debug) -> String {
    format!("{v:?}").to_lowercase()
}

/// Changes the saved `motion` store and puts it in effect.
fn edit(cx: &mut App, f: impl FnOnce(&mut zrzur_logic::state::motion::Motion)) {
    let s = {
        let mut st = crate::logic::stores().lock();
        st.update("motion", |st| f(&mut st.motion));
        motion::from_store(&st.motion)
    };
    cx.set_global(s);
    cx.refresh_windows();
}

fn advanced() -> bool {
    crate::logic::stores().lock().motion.advanced
}

/// The rows after "Reduce motion" (only while animations are not off).
pub fn editor(mut s: Section, p: &Palette, cx: &App) -> Section {
    let m = motion::settings(cx);
    let area = SELECTED.with(Cell::get);
    let settings = m.area(area);
    let (enter_only, _, _) = motion::area_definition(area);
    let adv = advanced();
    let (name, description) = area_text(area);

    s = s.row(
        row("anim-advanced", t("Separate opening and closing"))
            .icon(L::SlidersHorizontal)
            .description(t("Set how things appear and how they leave on their own.").into_owned())
            .on_click(move |_, cx| edit(cx, |m| m.advanced = !adv))
            .control(toggle(p, "anim-advanced-t", adv, |v, _, cx| {
                edit(cx, |m| m.advanced = v)
            })),
    );

    // the editor: chips, stage, preview bar
    let mut chips = div()
        .flex()
        .flex_wrap()
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .gap(px(8.));
    for (i, a) in MOTION_AREAS.iter().copied().enumerate() {
        let on = a == area;
        let off = !m.area(a).enabled;
        chips = chips.child(chip(p, i, a, on, off));
    }
    let note: Cow<'static, str> = if !m.active() {
        t("Animations are off on this device, so the preview stays still.")
    } else if m.reduced() {
        t("Motion is reduced, so the preview shows a short fade.")
    } else {
        description.clone()
    };
    let play = parts::button(
        p,
        "anim-play",
        t("Play preview").into_owned(),
        Variant::Tonal,
    )
    .on_click(|_, _, cx| {
        ROUND.with(|r| r.set(r.get() + 1));
        cx.refresh_windows();
    });
    let bar = hrow()
        .w_full()
        .gap(px(12.))
        .items_center()
        .justify_between()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .text_color(p.fg_secondary)
                .when(is_rtl(), |d| d.text_right())
                .child(parts::rtl_sentence(note.into_owned().into())),
        )
        .child(play);
    s = s.child(
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(16.))
            .child(chips)
            .child(stage(p, area, &m))
            .child(bar),
    );

    s = s.row(
        row("anim-enabled", t("Animate this part"))
            .icon(L::Eye)
            .description(name.into_owned())
            .on_click(move |_, cx| edit(cx, |m| m.set_enabled(key(area), !settings.enabled)))
            .control(toggle(
                p,
                "anim-enabled-t",
                settings.enabled,
                move |v, _, cx| edit(cx, |m| m.set_enabled(key(area), v)),
            )),
    );

    if adv {
        s = s.child(phase_title(p, t("Opening")));
        s = s.rows(phase_rows(
            p,
            area,
            "enter",
            settings.enter,
            settings.enabled,
        ));
        s = s.child(phase_title(p, t("Closing")));
        if enter_only {
            s = s.child(
                div()
                    .px(px(16.))
                    .pb(px(12.))
                    .text_size(px(13.))
                    .text_color(p.fg_muted)
                    .when(is_rtl(), |d| d.text_right())
                    .child(parts::rtl_sentence(
                        t("This part only animates as it opens.")
                            .into_owned()
                            .into(),
                    )),
            );
        } else {
            s = s.rows(phase_rows(p, area, "exit", settings.exit, settings.enabled));
        }
    } else {
        s = s.rows(phase_rows(
            p,
            area,
            "both",
            settings.enter,
            settings.enabled,
        ));
    }

    let reset_one = parts::button(
        p,
        "anim-reset-one",
        t("Reset this part").into_owned(),
        Variant::Text,
    )
    .on_click(move |_, _, cx| edit(cx, |m| m.reset(Some(key(area)))));
    let reset_all = parts::button(
        p,
        "anim-reset-all",
        t("Reset all animations").into_owned(),
        Variant::Text,
    )
    .on_click(|_, _, cx| edit(cx, |m| m.reset(None)));
    s.child(
        hrow()
            .w_full()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .flex_wrap()
            .child(reset_one)
            .child(reset_all),
    )
}

/// `PhaseTitle`
fn phase_title(p: &Palette, s: Cow<'static, str>) -> Div {
    div()
        .px(px(16.))
        .pt(px(12.))
        .pb(px(4.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg_secondary)
        .when(is_rtl(), |d| d.text_right())
        .child(s.into_owned())
}

/// One chip of `AreaPicker` (a radio): 32 high, pill, 13px; accent when
/// chosen; an "Off" tag on parts that do not animate. Background and text
/// colour ease over 120 ms.
fn chip(p: &Palette, i: usize, a: MotionArea, on: bool, off: bool) -> AnyElement {
    let (name, _) = area_text(a);
    let name = name.into_owned();
    let (rest_bg, hover_bg, accent) = (p.card, p.hover, p.accent);
    let (fg, fg_hover) = (p.fg_secondary, p.fg_primary);
    let border = parts::btn_border();
    let tag_bg = p.field;
    presence::hovered(("anim-chip", i), 120, move |ht| {
        let ht = if on { 0. } else { ht };
        let bg = if on {
            accent
        } else {
            lerp_color(rest_bg, hover_bg, ht)
        };
        let color = if on {
            gpui::white()
        } else {
            lerp_color(fg, fg_hover, ht)
        };
        hrow()
            .id(("anim-chip-b", i))
            .min_h(px(32.))
            .px(px(12.))
            .gap(px(6.))
            .items_center()
            .rounded(px(999.))
            .border_1()
            .border_color(if on { accent } else { border })
            .bg(bg)
            .text_size(px(13.))
            .text_color(color)
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                SELECTED.with(|c| c.set(a));
                cx.refresh_windows();
            })
            .child(name)
            .when(off, |d| {
                d.child(
                    div()
                        .px(px(6.))
                        .rounded(px(999.))
                        .bg(tag_bg)
                        .text_size(px(11.))
                        .text_color(fg)
                        .child(t("Off").into_owned()),
                )
            })
            .into_any_element()
    })
    .into_any_element()
}

/// Style / Direction / Duration / Speed curve for one phase ("both" edits
/// every phase the part animates, as the web's simple view).
fn phase_rows(
    p: &Palette,
    area: MotionArea,
    phase: &'static str,
    v: motion::PhaseSettings,
    enabled: bool,
) -> Vec<Row> {
    let k = key(area);
    let lock = |e: AnyElement| -> AnyElement {
        if enabled {
            e
        } else {
            // `disabled`: shown, not usable
            div()
                .relative()
                .child(e)
                .child(
                    div()
                        .id("anim-lock")
                        .absolute()
                        .size_full()
                        .top_0()
                        .left_0()
                        .occlude(),
                )
                .into_any_element()
        }
    };
    let mut rows = Vec::new();

    let cur = v.style;
    rows.push(
        row(
            SharedString::from(format!("anim-style-{phase}")),
            t("Style"),
        )
        .icon(L::Sparkles)
        .disabled(!enabled)
        .control(lock(select(
            p,
            SharedString::from(format!("anim-style-{phase}-s")),
            style_name(cur).into_owned(),
            220.,
            move |mut menu, _, _| {
                for s in STYLES {
                    menu = menu.item(
                        SelectItem::new(style_name(s).into_owned())
                            .checked(s == cur)
                            .on_click(move |_, _, cx| {
                                edit(cx, |m| m.set_phase(k, phase, |x| x.style = word(s)))
                            }),
                    );
                }
                menu
            },
        ))),
    );

    if matches!(v.style, MotionStyle::Slide | MotionStyle::Glide) {
        let cur = v.direction;
        rows.push(
            row(
                SharedString::from(format!("anim-dir-{phase}")),
                t("Direction"),
            )
            .icon(L::Compass)
            .disabled(!enabled)
            .control(lock(select(
                p,
                SharedString::from(format!("anim-dir-{phase}-s")),
                direction_name(cur).into_owned(),
                220.,
                move |mut menu, _, _| {
                    for d in DIRECTIONS {
                        menu = menu.item(
                            SelectItem::new(direction_name(d).into_owned())
                                .checked(d == cur)
                                .on_click(move |_, _, cx| {
                                    edit(cx, |m| m.set_phase(k, phase, |x| x.direction = word(d)))
                                }),
                        );
                    }
                    menu
                },
            ))),
        );
    }

    let ms = v.duration;
    rows.push(
        row(
            SharedString::from(format!("anim-dur-{phase}")),
            t("Duration"),
        )
        .icon(L::Timer)
        .disabled(!enabled)
        .control(lock(
            hrow()
                .items_center()
                .gap(px(12.))
                .child(slider(
                    p,
                    SharedString::from(format!("anim-dur-{phase}-s")),
                    ms as f32 / MAX_DURATION as f32,
                    188.,
                    move |f, _, cx| {
                        let d = ((f.clamp(0., 1.) * MAX_DURATION as f32) / 10.).round() * 10.;
                        if (d as u32) != ms {
                            edit(cx, |m| m.set_phase(k, phase, |x| x.duration = d as f64))
                        }
                    },
                ))
                // `labelFormatter`: "{v} ms" on one line
                .child(
                    div()
                        .w(px(56.))
                        .whitespace_nowrap()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(p.fg_secondary)
                        .when(!is_rtl(), |d| d.text_right())
                        .when(is_rtl(), |d| d.text_left())
                        .child(crate::ui::dir_text::says_line(zrzur_i18n::t_args(
                            "{v} ms",
                            &[("v", zrzur_i18n::Arg::Int(ms as i64))],
                        ))),
                )
                .into_any_element(),
        )),
    );

    let cur = v.easing;
    rows.push(
        row(
            SharedString::from(format!("anim-ease-{phase}")),
            t("Speed curve"),
        )
        .icon(L::AudioWaveform)
        .disabled(!enabled)
        .control(lock(select(
            p,
            SharedString::from(format!("anim-ease-{phase}-s")),
            easing_name(cur).into_owned(),
            220.,
            move |mut menu, _, _| {
                for e in EASINGS {
                    menu = menu.item(
                        SelectItem::new(easing_name(e).into_owned())
                            .checked(e == cur)
                            .on_click(move |_, _, cx| {
                                edit(cx, |m| m.set_phase(k, phase, |x| x.easing = word(e)))
                            }),
                    );
                }
                menu
            },
        ))),
    );
    rows
}

// ------------------------------------------------------------ preview

/// The preview's timeline: open, hold, close, rest, open.
#[derive(Clone, Copy)]
struct Plan {
    enter: ResolvedMotion,
    exit: Option<ResolvedMotion>,
    hold: f32,
    rest: f32,
    rtl: bool,
}

impl Plan {
    fn total(&self) -> f32 {
        let e = self.enter.duration as f32;
        match self.exit {
            Some(x) => e + self.hold + x.duration as f32 + self.rest + e,
            None => e,
        }
    }

    /// (opacity, x, y) at `ms` into the timeline.
    fn at(&self, ms: f32) -> (f32, f32, f32) {
        let pose = |m: &ResolvedMotion, shown: f32| {
            let h = motion::hidden_pose(m.style, m.direction, self.rtl);
            let k = 1. - shown;
            let o = h.opacity.map(|o| o + (1. - o) * shown).unwrap_or(1.);
            // scale reads as a little extra rise, as `motion::enter` (K29)
            (o, h.x * k, (h.y + (1. - h.scale) * 40.) * k)
        };
        let ease = |m: &ResolvedMotion, t: f32| match m.easing.curve() {
            Some((a, b, c, d)) => motion::cubic_bezier(a, b, c, d)(t.clamp(0., 1.)),
            None => t.clamp(0., 1.),
        };
        let e = self.enter.duration.max(1) as f32;
        if ms < e {
            return pose(&self.enter, ease(&self.enter, ms / e));
        }
        let Some(x) = self.exit else {
            return (1., 0., 0.);
        };
        let mut at = ms - e;
        if at < self.hold {
            return (1., 0., 0.);
        }
        at -= self.hold;
        let xd = x.duration.max(1) as f32;
        if at < xd {
            return pose(&x, 1. - ease(&x, at / xd));
        }
        at -= xd;
        if at < self.rest {
            return pose(&x, 0.);
        }
        at -= self.rest;
        pose(&self.enter, ease(&self.enter, at / e))
    }
}

/// Wraps the preview's moving part in the timeline (still when nothing
/// plays).
fn mover(d: Div, area: MotionArea, m: &motion::MotionSettings) -> AnyElement {
    let Some(enter) = m.resolve(area, MotionPhase::Enter) else {
        return d.into_any_element();
    };
    let plan = Plan {
        enter,
        exit: m.resolve(area, MotionPhase::Exit),
        hold: motion::slow(PREVIEW_HOLD_MS) as f32,
        rest: motion::slow(PREVIEW_REST_MS) as f32,
        rtl: is_rtl(),
    };
    let total = plan.total();
    // a new id replays: the part, the settings, "Play preview"
    let id = ElementId::Name(
        format!(
            "anim-preview:{}:{}:{:?}:{:?}",
            key(area),
            ROUND.with(Cell::get),
            enter,
            plan.exit
        )
        .into(),
    );
    d.relative()
        .with_animation(
            id,
            Animation::new(Duration::from_millis(total.max(1.) as u64)),
            move |d, t| {
                let (o, x, y) = plan.at(t * total);
                d.opacity(o).left(px(x)).top(px(y))
            },
        )
        .into_any_element()
}

fn line(c: Hsla, w: f32) -> Div {
    div().h(px(8.)).w(relative(w)).rounded(px(999.)).bg(c)
}

fn message(p: &Palette, short: bool, highlight: bool) -> Div {
    hrow()
        .gap(px(10.))
        .items_start()
        .p(px(6.))
        .rounded(px(8.))
        .when(highlight, |d| d.bg(p.hover))
        .child(div().flex_none().size(px(22.)).rounded_full().bg(p.card))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(line(p.fg_muted, 0.3))
                .child(line(p.slate2, if short { 0.45 } else { 0.8 })),
        )
}

fn list(p: &Palette, widths: &[f32], active: Option<usize>) -> Div {
    let mut l = div()
        .w(relative(0.34))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(12.))
        .py(px(14.))
        .bg(p.bg_sidebar);
    for (i, w) in widths.iter().enumerate() {
        l = l.child(line(
            if Some(i) == active {
                p.accent
            } else {
                p.slate2
            },
            *w,
        ));
    }
    l
}

fn chat(p: &Palette) -> Div {
    div()
        .flex_1()
        .h_full()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(14.))
        .bg(p.bg_chat)
}

fn card(p: &Palette, w: f32) -> Div {
    div()
        .w(px(w))
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(12.))
        .border_1()
        .border_color(p.float_border)
        .bg(p.card)
}

/// `Stage` + `Preview`: a small drawing of the part made of plain shapes.
fn stage(p: &Palette, area: MotionArea, m: &motion::MotionSettings) -> AnyElement {
    let frame = || {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .overflow_hidden()
    };
    let centre = || div().size_full().flex().items_center().justify_center();
    let body: AnyElement = match area {
        MotionArea::Servers => {
            let dot = |on: bool| {
                div()
                    .size(px(26.))
                    .rounded(px(8.))
                    .bg(if on { p.accent } else { p.card })
            };
            frame()
                .child(
                    div()
                        .w(px(44.))
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.))
                        .pt(px(12.))
                        .bg(p.bg_rail)
                        .child(dot(false))
                        .child(dot(true))
                        .child(dot(false)),
                )
                .child(mover(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .child(list(p, &[0.7, 0.55, 0.62], Some(1)))
                        .child(
                            chat(p)
                                .child(message(p, false, false))
                                .child(message(p, true, false)),
                        ),
                    area,
                    m,
                ))
                .into_any_element()
        }
        MotionArea::Channels => frame()
            .child(list(p, &[0.6, 0.72, 0.5], Some(1)))
            .child(mover(
                chat(p)
                    .child(message(p, false, false))
                    .child(message(p, true, false))
                    .child(message(p, false, false)),
                area,
                m,
            ))
            .into_any_element(),
        MotionArea::Settings => frame()
            .child(list(p, &[0.64, 0.52, 0.7], Some(1)))
            .child(mover(
                chat(p)
                    .child(
                        div()
                            .h(px(10.))
                            .w(relative(0.4))
                            .rounded(px(999.))
                            .bg(p.slate2),
                    )
                    .child(
                        card(p, 200.)
                            .w_full()
                            .child(line(p.slate2, 0.8))
                            .child(line(p.slate2, 0.65)),
                    ),
                area,
                m,
            ))
            .into_any_element(),
        MotionArea::Popouts => centre()
            .child(mover(
                card(p, 160.)
                    .child(div().size(px(28.)).rounded_full().bg(p.accent))
                    .child(line(p.slate2, 0.7))
                    .child(line(p.slate2, 0.5)),
                area,
                m,
            ))
            .into_any_element(),
        MotionArea::ContextMenus => {
            let item = |on: bool, w: f32| {
                div()
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .when(on, |d| d.bg(p.hover))
                    .child(line(p.slate2, w))
            };
            centre()
                .child(mover(
                    card(p, 150.)
                        .p(px(6.))
                        .gap(px(2.))
                        .child(item(false, 0.7))
                        .child(item(true, 0.55))
                        .child(item(false, 0.62)),
                    area,
                    m,
                ))
                .into_any_element()
        }
        MotionArea::Tooltips => centre()
            .flex_col()
            .gap(px(8.))
            .child(mover(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.float_border)
                    .bg(p.card)
                    .child(
                        div()
                            .h(px(8.))
                            .w(px(64.))
                            .rounded(px(999.))
                            .bg(p.fg_secondary),
                    ),
                area,
                m,
            ))
            .child(
                div()
                    .size(px(32.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.float_border)
                    .bg(p.card),
            )
            .into_any_element(),
        MotionArea::Messages => chat(p)
            .size_full()
            .justify_end()
            .child(message(p, true, false))
            .child(message(p, false, false))
            .child(mover(message(p, false, true), area, m))
            .into_any_element(),
        MotionArea::ChannelList => centre()
            .child(
                div()
                    .w_full()
                    .max_w(px(220.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(14.))
                    .bg(p.bg_sidebar)
                    .child(
                        div()
                            .h(px(6.))
                            .w(relative(0.45))
                            .rounded(px(999.))
                            .bg(p.slate2)
                            .opacity(0.7),
                    )
                    .child(mover(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(line(p.slate2, 0.7))
                            .child(line(p.accent, 0.58))
                            .child(line(p.slate2, 0.66)),
                        area,
                        m,
                    )),
            )
            .into_any_element(),
        MotionArea::Modals | MotionArea::Backdrop => {
            let dialog = || {
                card(p, 150.)
                    .child(
                        div()
                            .h(px(10.))
                            .w(relative(0.6))
                            .rounded(px(999.))
                            .bg(p.slate2),
                    )
                    .child(line(p.slate2, 0.9))
                    .child(div().h(px(22.)).w(px(64.)).rounded(px(8.)).bg(p.accent))
            };
            let overlay = || {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
            };
            let page = frame().child(list(p, &[0.6, 0.7], None)).child(
                chat(p)
                    .child(message(p, false, false))
                    .child(message(p, true, false)),
            );
            if area == MotionArea::Backdrop {
                // the dimmed layer is what moves; its box stays put over the page
                let dim = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(gpui::hsla(220. / 360., 0.33, 0.035, 0.6))
                    .child(dialog());
                page.child(overlay().child(mover(dim, area, m)))
                    .into_any_element()
            } else {
                page.child(overlay().child(mover(dialog(), area, m)))
                    .into_any_element()
            }
        }
        MotionArea::Panels => {
            let mut panel = div()
                .w(relative(0.32))
                .h_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(12.))
                .bg(p.bg_sidebar);
            for _ in 0..4 {
                panel = panel.child(
                    hrow()
                        .gap(px(8.))
                        .items_center()
                        .child(div().flex_none().size(px(22.)).rounded_full().bg(p.card))
                        .child(line(p.slate2, 0.6)),
                );
            }
            frame()
                .child(
                    chat(p)
                        .child(message(p, false, false))
                        .child(message(p, true, false))
                        .child(message(p, false, false)),
                )
                .child(mover(panel, area, m))
                .into_any_element()
        }
    };
    div()
        .relative()
        .w_full()
        .h(px(176.))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(px(10.))
        .border_1()
        .border_color(parts::border_subtle())
        .bg(p.bg_chat)
        .p(px(12.))
        .child(body)
        .into_any_element()
}

/// Dev command `kit-motion-area-<key>` (e.g. `kit-motion-area-modals`).
pub fn dev_select(k: &str) {
    if let Some(a) = MOTION_AREAS
        .iter()
        .find(|a| key(**a).eq_ignore_ascii_case(k))
    {
        SELECTED.with(|c| c.set(*a));
    }
}

/// Dev command `kit-motion-play`: "Play preview".
pub fn dev_play() {
    ROUND.with(|r| r.set(r.get() + 1));
}
