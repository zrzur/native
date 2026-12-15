//! (lane pagesx) Small design parts of `components/ui/components/design`:
//! `RollingCount.tsx` (a number that rolls to its new value) and
//! `BrandName.tsx` (the product name as text). `FlockDots.tsx` is
//! `kit::presence::flock_dots`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled,
    div, px,
};
use zrzur_i18n::t;

use crate::ui::kit::motion;

/// `ROLL_MS`
const ROLL_MS: u64 = 260;

struct Change {
    now: u64,
    was: u64,
    up: Option<bool>,
    generation: u64,
}

static COUNTS: Mutex<Option<HashMap<String, Change>>> = Mutex::new(None);

/// `RollingCount`: going up, the old digits leave upward and the new ones
/// come in from below; going down, the other way. Only digits that changed
/// move. `id` names this counter (one per place on screen); `size` and
/// `line` are `--roll-size` (13) and `--roll-line` (18).
pub fn rolling_count(id: &str, value: u64, size: f32, line: f32, color: Hsla, cx: &App) -> AnyElement {
    let (now, was, up, generation) = {
        let mut guard = COUNTS.lock().unwrap();
        let map = guard.get_or_insert_with(HashMap::new);
        let c = map.entry(id.to_owned()).or_insert(Change { now: value, was: value, up: None, generation: 0 });
        if c.now != value {
            c.was = c.now;
            c.up = Some(value > c.now);
            c.now = value;
            c.generation += 1;
        }
        (c.now.to_string(), c.was.to_string(), c.up, c.generation)
    };
    let still = motion::still(cx);
    let width = now.len().max(was.len());
    let now: Vec<char> = format!("{now:>width$}").chars().collect();
    let was: Vec<char> = format!("{was:>width$}").chars().collect();
    // `1ch` of the tabular digits
    let ch = size * 0.6;
    let mut count = div()
        .flex()
        .flex_none()
        .justify_center()
        .min_w(px(ch))
        .h(px(line))
        .overflow_hidden()
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color);
    for (i, (digit, old)) in now.iter().zip(was.iter()).enumerate() {
        let moving = up.is_some() && digit != old && !still;
        let dir = if up == Some(true) { 1. } else { -1. };
        let mut cell = div().relative().flex_none().w(px(if *digit == ' ' { 0. } else { ch })).h(px(line));
        let face = |c: char| div().absolute().left_0().top_0().w(px(ch)).h(px(line)).flex().justify_center().child(SharedString::from(c.to_string()));
        if moving && *old != ' ' {
            let ease = motion::cubic_bezier(motion::EASE_MICRO.0, motion::EASE_MICRO.1, motion::EASE_MICRO.2, motion::EASE_MICRO.3);
            cell = cell.child(face(*old).with_animation(
                SharedString::from(format!("roll-{id}-{generation}-{i}-out")),
                Animation::new(Duration::from_millis(motion::slow(ROLL_MS))).with_easing(ease),
                move |el, d| el.top(px(-dir * line * d)).opacity(1. - d),
            ));
        }
        if *digit != ' ' {
            if moving {
                let ease = motion::cubic_bezier(motion::EASE_MICRO.0, motion::EASE_MICRO.1, motion::EASE_MICRO.2, motion::EASE_MICRO.3);
                cell = cell.child(face(*digit).with_animation(
                    SharedString::from(format!("roll-{id}-{generation}-{i}-in")),
                    Animation::new(Duration::from_millis(motion::slow(ROLL_MS))).with_easing(ease),
                    move |el, d| el.top(px(dir * line * (1. - d))).opacity(d),
                ));
            } else {
                cell = cell.child(face(*digit));
            }
        }
        count = count.child(cell);
    }
    count.into_any_element()
}

/// `BrandName`: «زرزور» in Arabic, "Zrzur" in every other language; 22/700,
/// line 30, `--z-header-primary`.
pub fn brand_name(color: Hsla) -> impl IntoElement {
    div()
        .flex_none()
        .text_size(px(22.))
        .font_weight(FontWeight::BOLD)
        .line_height(px(30.))
        .text_color(color)
        .whitespace_nowrap()
        .child(t("Zrzur").into_owned())
}
