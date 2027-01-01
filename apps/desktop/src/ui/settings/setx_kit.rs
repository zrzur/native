//! (lane setx) Small shared parts of the setx settings pages: message
//! filling, the boxed empty / failure states (`Empty`, `Failure` styled
//! divs of `ConnectedApps.tsx`, `MyBadges` `parts.tsx`), the `Pill`, and a
//! helper that loads JSON once for a page.

use gpui::{
    AnyElement, Context, Entity, FontWeight, Hsla, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use gpui_component::{Icon, Sizable as _, spinner::Spinner, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::t;

use super::parts::{self, Variant, card_border, hrow, icon_muted, text};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::is_rtl;

/// A message with `{0}`, `{1}` … filled and Lingui's `<0>…</0>` tags
/// dropped (their words stay).
pub fn tx(key: &str, args: &[&str]) -> String {
    let a: Vec<zrzur_i18n::Arg<'_>> = args.iter().map(|s| crate::ui::arg(*s)).collect();
    let filled = if a.is_empty() {
        t(key).into_owned()
    } else {
        crate::ui::tf(key, &a)
    };
    crate::ui::modals::plain(&filled)
}

/// Text aligned to the start side.
pub fn start(d: gpui::Div) -> gpui::Div {
    if is_rtl() { d.text_right() } else { d }
}

/// `Empty` of `ConnectedApps.tsx`: icon and line in one box (padding 16,
/// gap 12, `--z-box-*`, 13px secondary text, the icon muted).
pub fn empty_box(p: &Palette, icon: L, line: impl Into<SharedString>) -> AnyElement {
    hrow()
        .w_full()
        .items_center()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(card_border())
        .bg(p.card)
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(p.fg_secondary)
        .child(Icon::new(icon).size(px(24.)).text_color(icon_muted()))
        .child(start(div().flex_1().min_w_0()).child(line.into()))
        .into_any_element()
}

/// `Failure`: the reason, then "Try again" (padding 12/16, gap 12).
pub fn failure_box(
    p: &Palette,
    id: &'static str,
    line: impl Into<SharedString>,
    retry: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(12.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(card_border())
        .bg(p.card)
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(p.fg_primary)
        .child(start(div()).child(line.into()))
        .child(
            hrow().child(
                parts::button(p, id, t("Try again"), Variant::Outlined)
                    .on_click(move |_, w, cx| retry(w, cx)),
            ),
        )
        .into_any_element()
}

/// `CircularProgress`, centred.
pub fn progress(p: &Palette) -> AnyElement {
    div()
        .w_full()
        .py(px(24.))
        .flex()
        .justify_center()
        .child(Spinner::new().large().color(p.accent))
        .into_any_element()
}

/// `Pill` (`parts.tsx`): 20 high, 8px padding, 11/600, radius 999;
/// `tone` accent / warn / plain.
pub fn pill(p: &Palette, label: impl Into<SharedString>, tone: Option<Hsla>) -> AnyElement {
    let (bg, fg) = match tone {
        Some(c) => (c.opacity(0.16), c),
        None => (p.fg_primary.opacity(0.08), p.fg_secondary),
    };
    div()
        .flex_none()
        .h(px(20.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(999.))
        .bg(bg)
        .text_size(px(11.))
        .line_height(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .child(label.into())
        .into_any_element()
}

/// A small heading inside a page (`h3` of `parts.tsx` `Section`): 13/20
/// semibold secondary, like a `SettingsSection` title.
pub fn heading(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(text(s, 13., 20., FontWeight::SEMIBOLD, p.fg_secondary).px(px(2.)))
}

/// Loaded JSON: not yet, failed (the error text), or here.
#[derive(Clone, Default)]
pub enum Load {
    #[default]
    Loading,
    Failed(String),
    Ready(Value),
}

impl Load {
    pub fn value(&self) -> Option<&Value> {
        match self {
            Load::Ready(v) => Some(v),
            _ => None,
        }
    }
}

/// Run one API call and store its answer with `put` on the view.
pub fn load<V: 'static, Fut>(
    state: &Entity<AppState>,
    cx: &mut Context<V>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    put: impl FnOnce(&mut V, Load) + 'static,
) where
    Fut: std::future::Future<Output = Result<Value, zrzur_core::ApiError>> + Send + 'static,
{
    crate::ui::api_call(state, cx, call, move |view: &mut V, r, cx| {
        put(
            view,
            match r {
                Ok(v) => Load::Ready(v),
                Err(e) => Load::Failed(e),
            },
        );
        cx.notify();
    });
}

/// A date in the person's language, long style (`dateStyle: "long"`).
pub fn long_date(ms: i64) -> String {
    crate::ui::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::LongDate)
        .trim()
        .to_owned()
}

/// A JSON number as milliseconds (the API sends int64 ms).
pub fn ms(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
}

/// A string field, empty when missing.
pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// `Avatar` with a fallback: the file's picture, else the name's initials
/// on the field colour. `file` is the API's File object (`_id`, `tag`).
pub fn avatar_of(
    state: &AppState,
    file: Option<&Value>,
    name: &str,
    size: f32,
    p: &Palette,
) -> AnyElement {
    let url = file.and_then(|f| {
        let id = f.get("_id").and_then(Value::as_str)?;
        let tag = f.get("tag").and_then(Value::as_str).unwrap_or("avatars");
        let base = state.config.as_ref()?.files_url()?;
        Some(format!("{}/{tag}/{id}", base.trim_end_matches('/')))
    });
    match url {
        Some(u) => crate::ui::avatar::avatar(Some(u), size, p, None),
        None => div()
            .flex_none()
            .size(px(size))
            .rounded_full()
            .bg(p.field)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px((size * 0.4).round()))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_primary)
            .child(crate::ui::dir_text::auto_line(crate::ui::avatar::initials(
                name,
            )))
            .into_any_element(),
    }
}

/// A message with named `{name}` arguments, Lingui tags dropped.
pub fn tn(key: &str, args: &[(&str, &str)]) -> String {
    let a: Vec<(&str, zrzur_i18n::Arg<'_>)> =
        args.iter().map(|(k, v)| (*k, crate::ui::arg(*v))).collect();
    crate::ui::modals::plain(&zrzur_i18n::t_args(key, &a))
}
