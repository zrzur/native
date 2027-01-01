//! (lane studio) `studio/parts.tsx`, `studio/PickBox.tsx` and the
//! `studioModel.ts` helpers the pages share: the studio's words, the state
//! mark, the callout, the panel, the label/value list, the crumbs, the
//! page head and the square pick box.

use gpui::{
    AnyElement, App, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use crate::ui::home_kit::{self as kit, hrow, tok};

pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn num(v: i64) -> String {
    zrzur_i18n::current().format_number(v)
}

/// `dateStyle: "medium"` (`useDate`)
pub fn date(ms: Option<i64>) -> String {
    match ms {
        Some(ms) if ms > 0 => {
            crate::ui::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::LongDate)
                .trim()
                .to_owned()
        }
        _ => String::new(),
    }
}

/// `dateStyle: "medium", timeStyle: "short"`
pub fn when(ms: i64) -> String {
    crate::ui::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::ShortDateTime)
        .trim()
        .to_owned()
}

pub fn ms(v: Option<&Value>) -> Option<i64> {
    v.and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
}

// ------------------------------------------------------------- words

/// `useStudioWords().status`
pub fn status_word(status: &str) -> String {
    match status {
        "Draft" => t("Draft"),
        "PendingReview" => t("In review"),
        "ChangesRequested" => t("Changes needed"),
        "Published" => t("Published"),
        "Rejected" => t("Rejected"),
        "Suspended" => t("Taken down"),
        "Archived" => t("Withdrawn"),
        other => return other.to_owned(),
    }
    .into_owned()
}

/// `useStudioWords().kind`
pub fn kind_word(kind: &str) -> String {
    match kind {
        "decorations" => t("Avatar decoration"),
        "nameplates" => t("Nameplate"),
        "effects" => t("Profile effect"),
        "frames" => t("Profile frame"),
        other => return other.to_owned(),
    }
    .into_owned()
}

/// `useStudioWords().action`
pub fn action_word(action: &str) -> String {
    match action {
        "Submit" => t("Sent for review"),
        "Publish" => t("You published it"),
        "Approve" => t("A reviewer approved it"),
        "Reject" => t("A reviewer rejected it"),
        "RequestChanges" => t("A reviewer asked for changes"),
        "Suspend" => t("A reviewer took it down"),
        "Archive" => t("Withdrawn"),
        "Restore" => t("Taken back as a draft"),
        "Override" => t("Reopened for review"),
        other => return other.to_owned(),
    }
    .into_owned()
}

// ------------------------------------------------------------- model

/// `kindOf`
pub fn kind_of(item: &Value) -> &'static str {
    match s(item, "kind") {
        "Nameplate" => "nameplates",
        "Effect" => "effects",
        "Frame" => "frames",
        _ => "decorations",
    }
}

fn pending(item: &Value) -> Option<&Value> {
    item.get("pending").filter(|p| p.is_object())
}

/// `item.pending?.name ?? item.name`
pub fn title(item: &Value) -> String {
    pending(item)
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(s(item, "name"))
        .to_owned()
}

/// `item.pending?.revision ?? item.revision`
pub fn revision(item: &Value) -> i64 {
    pending(item)
        .and_then(|p| p.get("revision"))
        .and_then(Value::as_i64)
        .or_else(|| item.get("revision").and_then(Value::as_i64))
        .unwrap_or(1)
}

pub fn popularity(item: &Value) -> i64 {
    item.get("popularity").and_then(Value::as_i64).unwrap_or(0)
}

/// `shownStatus`
pub fn shown_status(item: &Value) -> String {
    if s(item, "status") == "Published"
        && let Some(p) = pending(item)
    {
        return s(p, "status").to_owned();
    }
    s(item, "status").to_owned()
}

/// `filtersOf`
pub fn filters_of(item: &Value) -> Vec<&'static str> {
    let mut tabs = vec![];
    let mut add = |status: &str| {
        let tab = match status {
            "Draft" => "drafts",
            "PendingReview" => "review",
            "ChangesRequested" | "Rejected" | "Suspended" => "attention",
            "Published" => "published",
            "Archived" => "withdrawn",
            _ => return,
        };
        if !tabs.contains(&tab) {
            tabs.push(tab);
        }
    };
    add(s(item, "status"));
    if s(item, "status") == "Published"
        && let Some(p) = pending(item)
    {
        add(s(p, "status"));
    }
    tabs
}

/// `reviewNote`
pub fn review_note(item: &Value) -> Option<String> {
    let from_pending = (s(item, "status") == "Published")
        .then(|| pending(item))
        .flatten()
        .and_then(|p| p.get("review_note"))
        .and_then(Value::as_str);
    from_pending
        .or_else(|| item.get("review_note").and_then(Value::as_str))
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
}

/// `actionsOf`
#[derive(Clone, Copy, Default)]
pub struct Can {
    pub edit: bool,
    pub publish: bool,
    pub withdraw: bool,
    pub restore: bool,
    pub remove: bool,
    pub download: bool,
}

pub fn actions_of(item: &Value, read_only: bool) -> Can {
    if read_only {
        return Can {
            download: true,
            ..Default::default()
        };
    }
    let status = s(item, "status");
    let shown = shown_status(item);
    Can {
        edit: status != "Suspended" && status != "Archived",
        publish: matches!(shown.as_str(), "Draft" | "ChangesRequested" | "Rejected"),
        withdraw: status != "Archived" && status != "Suspended",
        restore: status == "Archived",
        remove: status != "Suspended",
        download: true,
    }
}

/// `fold`: `normalize("NFKD")`, then Arabic marks, the tatweel and Latin
/// accents are dropped, and the case. The app has no Unicode normaliser, so
/// the letters a search meets are decomposed by [`decompose`] (Latin and
/// Cyrillic accents, Arabic hamza and madda, ligatures, full-width forms).
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match decompose(c) {
            Some(base) => out.push_str(base),
            None => {
                let u = c as u32;
                // full-width ASCII (NFKD: the plain letter)
                if (0xFF01..=0xFF5E).contains(&u) {
                    out.extend(char::from_u32(u - 0xFEE0));
                } else {
                    out.push(c);
                }
            }
        }
    }
    out.chars()
        .filter(|c| {
            let u = *c as u32;
            !((0x300..=0x36F).contains(&u)
                || (0x64B..=0x65F).contains(&u)
                || u == 0x670
                || u == 0x640)
        })
        .collect::<String>()
        .to_lowercase()
}

/// The NFKD base of the letters [`fold`] meets (its marks are dropped after).
fn decompose(c: char) -> Option<&'static str> {
    match c {
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' => Some("A"),
        'Ç' => Some("C"),
        'È' | 'É' | 'Ê' | 'Ë' => Some("E"),
        'Ì' | 'Í' | 'Î' | 'Ï' => Some("I"),
        'Ñ' => Some("N"),
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' => Some("O"),
        'Ù' | 'Ú' | 'Û' | 'Ü' => Some("U"),
        'Ý' => Some("Y"),
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => Some("a"),
        'ç' => Some("c"),
        'è' | 'é' | 'ê' | 'ë' => Some("e"),
        'ì' | 'í' | 'î' | 'ï' => Some("i"),
        'ñ' => Some("n"),
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' => Some("o"),
        'ù' | 'ú' | 'û' | 'ü' => Some("u"),
        'ý' | 'ÿ' => Some("y"),
        'Ā' | 'Ă' | 'Ą' => Some("A"),
        'ā' | 'ă' | 'ą' => Some("a"),
        'Ć' | 'Ĉ' | 'Ċ' | 'Č' => Some("C"),
        'ć' | 'ĉ' | 'ċ' | 'č' => Some("c"),
        'Ď' => Some("D"),
        'ď' => Some("d"),
        'Ē' | 'Ĕ' | 'Ė' | 'Ę' | 'Ě' => Some("E"),
        'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => Some("e"),
        'Ĝ' | 'Ğ' | 'Ġ' | 'Ģ' => Some("G"),
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => Some("g"),
        'Ĥ' => Some("H"),
        'ĥ' => Some("h"),
        'Ĩ' | 'Ī' | 'Ĭ' | 'Į' | 'İ' => Some("I"),
        'ĩ' | 'ī' | 'ĭ' | 'į' => Some("i"),
        'Ĵ' => Some("J"),
        'ĵ' => Some("j"),
        'Ķ' => Some("K"),
        'ķ' => Some("k"),
        'Ĺ' | 'Ļ' | 'Ľ' => Some("L"),
        'ĺ' | 'ļ' | 'ľ' => Some("l"),
        'Ń' | 'Ņ' | 'Ň' => Some("N"),
        'ń' | 'ņ' | 'ň' => Some("n"),
        'Ō' | 'Ŏ' | 'Ő' => Some("O"),
        'ō' | 'ŏ' | 'ő' => Some("o"),
        'Ŕ' | 'Ŗ' | 'Ř' => Some("R"),
        'ŕ' | 'ŗ' | 'ř' => Some("r"),
        'Ś' | 'Ŝ' | 'Ş' | 'Š' => Some("S"),
        'ś' | 'ŝ' | 'ş' | 'š' => Some("s"),
        'Ţ' | 'Ť' => Some("T"),
        'ţ' | 'ť' => Some("t"),
        'Ũ' | 'Ū' | 'Ŭ' | 'Ů' | 'Ű' | 'Ų' => Some("U"),
        'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => Some("u"),
        'Ŵ' => Some("W"),
        'ŵ' => Some("w"),
        'Ŷ' => Some("Y"),
        'ŷ' => Some("y"),
        'Ÿ' => Some("Y"),
        'Ź' | 'Ż' | 'Ž' => Some("Z"),
        'ź' | 'ż' | 'ž' => Some("z"),
        'Ǎ' => Some("A"),
        'ǎ' => Some("a"),
        'Ǐ' => Some("I"),
        'ǐ' => Some("i"),
        'Ǒ' => Some("O"),
        'ǒ' => Some("o"),
        'Ǔ' => Some("U"),
        'ǔ' => Some("u"),
        'Ș' => Some("S"),
        'ș' => Some("s"),
        'Ț' => Some("T"),
        'ț' => Some("t"),
        'Ё' => Some("Е"),
        'ё' => Some("е"),
        'Й' => Some("И"),
        'й' => Some("и"),
        // Arabic: madda and hamza above or below decompose to the bare letter
        'آ' | 'أ' | 'إ' => Some("ا"),
        'ؤ' => Some("و"),
        'ئ' => Some("ي"),
        'ۀ' => Some("ە"),
        'ۂ' => Some("ہ"),
        'ۓ' => Some("ے"),
        // compatibility forms
        'ﬀ' => Some("ff"),
        'ﬁ' => Some("fi"),
        'ﬂ' => Some("fl"),
        'ﬃ' => Some("ffi"),
        'ﬄ' => Some("ffl"),
        'ß' => None,
        '\u{a0}' => Some(" "),
        _ => None,
    }
}

/// `studioList`
pub fn studio_list<'a>(
    items: &'a [Value],
    filter: &str,
    kind: &str,
    query: &str,
) -> Vec<&'a Value> {
    let q = fold(query);
    let words: Vec<&str> = q.split_whitespace().collect();
    items
        .iter()
        .filter(|item| {
            if filter != "all" && !filters_of(item).contains(&filter) {
                return false;
            }
            if kind != "all" && kind_of(item) != kind {
                return false;
            }
            if words.is_empty() {
                return true;
            }
            let mut parts = vec![s(item, "name").to_owned()];
            if let Some(p) = pending(item) {
                parts.push(s(p, "name").to_owned());
            }
            parts.push(s(item, "description").to_owned());
            for tag in item
                .get("tags")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                parts.push(tag.as_str().unwrap_or("").to_owned());
            }
            let text = fold(&parts.join(" "));
            words.iter().all(|w| text.contains(w))
        })
        .collect()
}

// ------------------------------------------------------------- parts

/// `StatusMark`: a dot and a word; the colour says whose move it is.
pub fn status_mark(status: &str, p: &crate::theme::Palette) -> AnyElement {
    let color = match status {
        "Published" => tok::success(),
        "PendingReview" => p.link,
        "ChangesRequested" => tok::warning(),
        "Rejected" | "Suspended" => tok::danger(),
        "Archived" => tok::fg_muted(),
        _ => tok::fg_secondary(),
    };
    hrow()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .text_size(px(13.))
        .line_height(px(20.))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .text_color(color)
        .child(div().size(px(8.)).rounded_full().bg(color))
        .child(status_word(status))
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Warning,
    Error,
    Info,
}

/// `Callout`: something that waits for the creator, or went wrong.
pub fn callout(
    tone: Tone,
    title: Option<AnyElement>,
    body: Option<AnyElement>,
    action: Option<AnyElement>,
) -> AnyElement {
    let (edge, icon_color, icon) = match tone {
        Tone::Warning => (tok::warning(), tok::warning(), "warning-circle"),
        Tone::Error => (tok::danger(), tok::danger(), "warning-circle"),
        Tone::Info => (tok::border_strong(), tok::fg_secondary(), "info"),
    };
    let rtl = crate::ui::is_rtl();
    let r = crate::ui::modals::frame::box_radius();
    hrow()
        .w_full()
        .flex_wrap()
        .items_start()
        .gap(px(12.))
        .px(px(20.))
        .py(px(16.))
        .rounded(px(r))
        .border_1()
        .border_color(crate::ui::modals::frame::box_border())
        // `borderInlineStart: 3px`: the stripe overlay below; the content
        // keeps its place 2 px further in
        .when(!rtl, |d| d.pl(px(22.)))
        .when(rtl, |d| d.pr(px(22.)))
        .bg(tok::box_bg())
        .child(
            div()
                .flex_none()
                .mt(px(2.))
                .child(crate::ui::kit::icon(icon, 20., icon_color)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(px(240.))
                .children(title.map(|t| {
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .child(t)
                }))
                .children(body.map(|b| {
                    div()
                        .text_size(px(14.))
                        .line_height(px(22.))
                        .text_color(tok::fg_secondary())
                        .child(b)
                })),
        )
        .children(action)
        // the 3 px edge in its tone (GPUI draws one border colour: the
        // start edge is laid over the frame)
        .relative()
        .child(crate::ui::kit::shape::start_stripe(3., edge, r, 1.))
        .into_any_element()
}

/// Plain text in its own direction (`dir="auto"`).
pub fn says(text: impl AsRef<str>) -> AnyElement {
    crate::ui::dir_text::says(text)
}

/// `Panel`: 20 padding, the box look, 12 apart; `h2` 15/24 semibold.
pub fn panel(title: impl Into<SharedString>) -> gpui::Div {
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(12.))
        .p(px(20.))
        .rounded(px(crate::ui::modals::frame::box_radius()))
        .border_1()
        .border_color(crate::ui::modals::frame::box_border())
        .bg(tok::box_bg())
        .child(
            kit::start(div())
                .text_size(px(15.))
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(title.into()),
        )
}

/// `Panel > p`: 13/20 secondary.
pub fn panel_text(text: impl AsRef<str>) -> AnyElement {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(says(text))
        .into_any_element()
}

/// `SpecList`: label on one side, value on the other, a hairline between.
pub fn spec_list(rows: Vec<(String, AnyElement, Option<Hsla>)>) -> AnyElement {
    let count = rows.len();
    v_flex()
        .w_full()
        .children(
            rows.into_iter()
                .enumerate()
                .map(|(i, (label, value, color))| {
                    hrow()
                        .w_full()
                        .items_start()
                        .justify_between()
                        .gap(px(16.))
                        .when(i > 0, |d| {
                            d.pt(px(8.)).border_t_1().border_color(tok::border_subtle())
                        })
                        .when(i + 1 < count, |d| d.pb(px(8.)))
                        .text_size(px(14.))
                        .line_height(px(22.))
                        .child(
                            div()
                                .flex_none()
                                .text_color(tok::fg_secondary())
                                .child(label),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color.unwrap_or(tok::fg_primary()))
                                .when(!crate::ui::is_rtl(), |d| d.text_right())
                                .child(value),
                        )
                }),
        )
        .into_any_element()
}

/// `Crumbs`: links in secondary, `/` between, the place in bold.
pub fn crumbs(
    links: Vec<(SharedString, String, Box<dyn Fn(&mut Window, &mut App)>)>,
    here: String,
) -> AnyElement {
    let mut row = hrow()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_muted());
    for (id, label, go) in links {
        row = row
            .child(
                div()
                    .id(id)
                    .cursor_pointer()
                    .text_color(tok::fg_secondary())
                    .hover(|d| d.text_color(tok::fg_primary()))
                    .on_click(move |_, w, cx| go(w, cx))
                    .child(label),
            )
            .child("/");
    }
    row.child(
        div()
            .max_w(px(13. * 12.))
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .font_weight(FontWeight::MEDIUM)
            .text_color(tok::fg_secondary())
            .child(kit::rtl_line(&here)),
    )
    .into_any_element()
}

/// `PageHead`: the title (28/36 bold) and what is under it, the actions
/// at the end, wrapping under on a narrow page.
pub fn page_head(
    title: impl AsRef<str>,
    under: Option<AnyElement>,
    actions: Vec<AnyElement>,
) -> AnyElement {
    hrow()
        .w_full()
        .flex_wrap()
        .items_end()
        .justify_between()
        .gap(px(16.))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(320.))
                .child(
                    div()
                        .text_size(px(28.))
                        .line_height(px(36.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                        .child(says(title)),
                )
                .children(under),
        )
        .child(
            hrow()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .children(actions),
        )
        .into_any_element()
}

/// `PickBox`: a square box with a check (or a dash for "some").
pub fn pick_box(
    id: impl Into<gpui::ElementId>,
    checked: bool,
    some: bool,
    disabled: bool,
    label: Option<AnyElement>,
    on: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let lit = checked || some;
    let border = if lit {
        tok::accent()
    } else {
        tok::rgba(0xff, 0xff, 0xff, 0.38)
    };
    let square = div()
        .flex_none()
        .size(px(20.))
        .rounded(px(6.))
        .border(px(1.5))
        .border_color(border)
        .bg(if lit {
            tok::accent()
        } else {
            crate::ui::frame::tok::current().field_bg
        })
        .flex()
        .items_center()
        .justify_center()
        .when(checked, |d| {
            d.child(crate::ui::kit::icon("check", 14., gpui::white()))
        })
        .when(!checked && some, |d| {
            d.child(div().w(px(8.)).h(px(2.)).rounded(px(1.)).bg(gpui::white()))
        });
    hrow()
        .id(id)
        .flex_none()
        .items_center()
        .gap(px(10.))
        .text_color(tok::fg_primary())
        .when(disabled, |d| d.opacity(0.45))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .on_click(move |_, w, cx| on(!checked, w, cx))
        })
        .child(square)
        .children(label)
        .into_any_element()
}

/// The quiet tonal chip of a count (`Tabs i`).
pub fn count_chip(n: usize) -> AnyElement {
    div()
        .text_size(px(12.))
        .line_height(px(20.))
        .px(px(8.))
        .rounded(px(999.))
        .bg(tok::bg_raised())
        .text_color(tok::fg_muted())
        .child(num(n as i64))
        .into_any_element()
}

#[cfg(test)]
mod fold_tests {
    use super::fold;

    #[test]
    fn folds_like_nfkd() {
        assert_eq!(fold("Café"), "cafe");
        assert_eq!(fold("وَرْد"), "ورد");
        assert_eq!(fold("أحمد"), "احمد");
        assert_eq!(fold("ﬁne ＡＢ"), "fine ab");
        assert_eq!(fold("Ёлка"), "елка");
    }
}
