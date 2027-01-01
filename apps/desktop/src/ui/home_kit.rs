//! Shared parts of the home lane's pages (Home, Friends, the inbox,
//! Discover, Teams), ported from the web one to one:
//!
//! | web (packages/client/…)                                   | here               |
//! |-----------------------------------------------------------|--------------------|
//! | components/ui/icons/Icon.tsx (Hugeicons, outline 1.5)     | [`icon`]           |
//! | components/ui/components/design/EmptyState.tsx            | [`empty_state`]    |
//! | src/interface/common/CommonHeader.tsx `HeaderIcon`        | [`page_header`]    |
//! | src/interface/common/ListPageHeader.tsx `ListCount`       | [`list_count`]     |
//! | src/interface/channels/text/SearchBox.tsx `SearchField`   | [`search_field`]   |
//! | components/ui `CircularProgress`                          | [`progress`]       |
//!
//! Colours are the web's `--z-*` tokens in the default theme (Midnight
//! Pulse, dark), as the browser resolves them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, BoxShadow, FontWeight, Hsla, Image, ImageFormat, Img, InteractiveElement,
    IntoElement, ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::{Sizable as _, spinner::Spinner, v_flex};
use zrzur_i18n::t;

use crate::ui::is_rtl;
pub use crate::ui::settings::parts::hrow;

/// The web's `--z-*` values these pages use, as the browser resolves them.
pub mod tok {
    // (lane kit, review item 5) every colour below follows the theme in
    // effect (`crate::ui::frame::tok::current()`), not the dark values.
    use gpui::{Hsla, Rgba};

    pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Hsla {
        Rgba {
            r: r as f32 / 255.,
            g: g as f32 / 255.,
            b: b as f32 / 255.,
            a,
        }
        .into()
    }
    pub use crate::theme::tokens::hex; // (lane infra) one hex helper
    /// `--z-bg-page` / `--z-bg-chat`
    pub fn bg_page() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_chat
    }
    /// `--z-box-bg` (= `--z-card-bg`, `--z-card-solid`)
    pub fn box_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.box_solid()
    }
    /// `--z-card-bg-hover`
    pub fn card_bg_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.card_bg_hover.flat()
    }
    /// `--z-card-border` / `--z-box-border`: rgb(160 170 255 / 0.08)
    pub fn card_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.card_border
    }
    /// `--z-bg-raised`
    pub fn bg_raised() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_raised
    }
    /// `--z-bg-modal` / `--z-dialog-bg`
    pub fn bg_modal() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_modal
    }
    /// `--z-popover-border`
    pub fn popover_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.popover_border
    }
    /// `--z-nav-hover`
    pub fn nav_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.nav_hover
    }
    /// `--z-nav-selected`
    pub fn nav_selected() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.nav_selected
    }
    /// `--z-border-subtle`: rgb(255 255 255 / 0.06)
    pub fn border_subtle() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.border_subtle
    }
    /// `--z-border-soft`
    pub fn border_soft() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.border_soft
    }
    /// `--z-border-strong` (slate 2)
    pub fn border_strong() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.border_strong
    }
    /// `--z-slate-1` (= `--z-tab-active-bg`, `--z-btn-surface-bg`)
    pub fn slate1() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.slate1
    }
    /// `--z-slate-2`
    pub fn slate2() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.slate2
    }
    /// `--z-bg-input` / `--z-field-bg`
    pub fn bg_input() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_input
    }
    /// `--z-field-border`
    pub fn field_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.field_border
    }
    /// `--z-btn-surface-border`
    pub fn btn_surface_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.btn_surface_border
    }
    pub fn fg_primary() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.fg_primary
    }
    pub fn fg_secondary() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.fg_secondary
    }
    pub fn fg_muted() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.fg_muted
    }
    /// `--z-header-primary`
    pub fn header_primary() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.header_primary
    }
    /// `--z-icon-muted`
    pub fn icon_muted() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.icon_muted
    }
    /// `--z-icon-neutral`
    pub fn icon_neutral() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.icon_neutral
    }
    /// `--z-icon-hover`
    pub fn icon_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.icon_hover
    }
    /// `--z-accent` / `--z-accent-fill`
    pub fn accent() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent
    }
    pub fn accent_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent_hover
    }
    /// `--z-accent-text`
    pub fn accent_text() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent_text
    }
    /// `--z-focus`
    pub fn focus() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.focus
    }
    /// `--z-unread` (header primary)
    pub fn unread() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.unread
    }
    /// `--z-danger`
    pub fn danger() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.danger
    }
    /// `--z-status-success`
    pub fn success() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.status_success
    }
    /// `--z-status-warning`
    pub fn warning() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.status_warning
    }
    /// `color-mix(in srgb, var(--z-accent) 14%, transparent)`
    pub fn accent_14() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent.opacity(0.14)
    }
    /// `color-mix(in srgb, var(--z-fg-primary) 5%, transparent)`
    pub fn fg_5() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.fg_primary.opacity(0.05)
    }
}

/// `--z-card-lift` / `--z-box-shadow`: 0 10px 28px -18px rgb(0 0 0 / .7)
/// (the inset sheen on top is left out: GPUI draws no inset shadows).
pub fn card_lift() -> Vec<BoxShadow> {
    // (lane kit, review item 5) the theme in effect (none in light mode for cards)
    crate::ui::frame::tok::current().card_lift()
}

/// `--z-popover-lift`
pub fn popover_lift() -> Vec<BoxShadow> {
    // (lane kit, review item 5) the theme in effect (none in light mode for cards)
    crate::ui::frame::tok::current().popover_lift()
}

// --------------------------------------------------------------- icons

macro_rules! mood_file {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../../assets/home/moods/", $name, ".svg")),
        )
    };
}

/// The controller face's moods (`public/brand/moods`), one per kind of
/// empty place.
const MOODS: &[(&str, &str)] = &[
    mood_file!("alert"),
    mood_file!("cheerful"),
    mood_file!("excited"),
    mood_file!("focused"),
    mood_file!("look-down"),
    mood_file!("look-up"),
    mood_file!("relaxed"),
    mood_file!("sleepy"),
];

thread_local! {
    static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

fn css_hex(c: Hsla) -> (String, f32) {
    let c: Rgba = c.into();
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    (format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b)), c.a)
}

fn inner(svg: &str) -> &str {
    let start = svg
        .find("<svg")
        .and_then(|i| svg[i..].find('>').map(|j| i + j + 1))
        .unwrap_or(0);
    let end = svg.rfind("</svg>").unwrap_or(svg.len());
    &svg[start..end]
}

fn cached(key: String, make: impl FnOnce() -> String) -> Arc<Image> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        crate::ui::kit::icon::room(&mut c);
        c.entry(key)
            .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, make().into_bytes())))
            .clone()
    })
}

/// Whether the web draws this icon mirrored in right-to-left (`rtlMirror`):
/// arrows and carets that point along the line.
fn mirrors(name: &str) -> bool {
    matches!(name, "caret-right" | "caret-left")
}

/// One of the web's icons (Hugeicons, outline weight 1.5), `size` px, in
/// `color`. Carets point the other way in right-to-left.
pub fn icon(name: &str, size: f32, color: Hsla) -> Img {
    let name = if mirrors(name) && is_rtl() {
        if name == "caret-right" {
            "caret-left"
        } else {
            "caret-right"
        }
    } else {
        name
    };
    // the app's one icon registry (the same drawings; reply, send, sign-in…
    // mirror in right-to-left like the web's styles.css)
    crate::ui::menus::icons::icon(name, size, color)
}

/// An empty place's mood, painted in `color` (the web masks the white
/// drawing with `--z-header-primary`).
pub fn mood(name: &str, size: f32, color: Hsla) -> Img {
    let (c, alpha) = css_hex(color);
    let pic = cached(format!("mood|{name}|{size}|{c}|{alpha}"), || {
        let svg = MOODS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, s)| *s)
            .unwrap_or("<svg></svg>");
        let s = size; // GPUI draws an SVG picture at 2x its own size already
        svg.replacen(
            "<svg ",
            &format!(r#"<svg width="{s}" height="{s}" opacity="{alpha}" "#),
            1,
        )
        .replace("#FFFFFF", &c)
        .replace("#ffffff", &c)
    });
    img(pic).size(px(size)).flex_none()
}

// --------------------------------------------------------- empty state

/// Which mood an empty place shows (`EmptyArt`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Art {
    Friends,
    Online,
    Pending,
    Blocked,
    Chats,
    Communities,
    Search,
    Offline,
}

impl Art {
    fn mood(self) -> &'static str {
        match self {
            Art::Friends => "relaxed",
            Art::Online => "sleepy",
            Art::Pending => "look-up",
            Art::Blocked => "focused",
            Art::Chats | Art::Communities => "cheerful",
            Art::Search => "look-down",
            Art::Offline => "alert",
        }
    }
}

/// `EmptyState`: the mood (64 px, 12 below it), the title (15/24 semibold),
/// a line (13/20 secondary) and one action (12 above it), centred, at most
/// 420 wide, padding 40 24.
pub fn empty_state(
    art: Art,
    title: impl Into<SharedString>,
    description: Option<String>,
    action: Option<AnyElement>,
) -> gpui::Div {
    v_flex()
        .items_center()
        .gap(px(4.))
        .py(px(40.))
        .px(px(24.))
        .mx_auto()
        .max_w(px(420.))
        .child(
            div()
                .mb(px(12.))
                .child(mood(art.mood(), 64., tok::header_primary())),
        )
        .child(
            div()
                .text_center()
                .text_size(px(15.))
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(says(title.into().to_string())),
        )
        .when_some(description, |d, text| {
            d.child(
                div()
                    .text_center()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(says(text)),
            )
        })
        .when_some(action, |d, a| d.child(div().mt(px(12.)).child(a)))
}

/// An empty state in the middle of a page that shows nothing else
pub fn centered(d: gpui::Div) -> gpui::Div {
    v_flex()
        .w_full()
        .flex_1()
        .min_h(px(360.))
        .justify_center()
        .child(d)
}

/// Equal columns that start on the reading side: in Arabic the first item
/// stands on the right (the engine's own grid always fills from the left).
pub struct Cells {
    columns: usize,
    gap_x: f32,
    gap_y: f32,
    items: Vec<AnyElement>,
}

pub fn cells(columns: usize, gap_x: f32, gap_y: f32) -> Cells {
    Cells {
        columns: columns.max(1),
        gap_x,
        gap_y,
        items: Vec::new(),
    }
}

impl Cells {
    pub fn child(mut self, item: impl IntoElement) -> Self {
        self.items.push(item.into_any_element());
        self
    }

    pub fn done(self) -> gpui::Div {
        let Self {
            columns,
            gap_x,
            gap_y,
            items,
        } = self;
        let mut out = v_flex().w_full().gap(px(gap_y));
        let mut items = items.into_iter().peekable();
        while items.peek().is_some() {
            let mut row = hrow().w_full().items_stretch().gap(px(gap_x));
            for _ in 0..columns {
                // one stretched cell; an empty one keeps the last row's widths
                row = row.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .grid()
                        .grid_cols(1)
                        .children(items.next()),
                );
            }
            out = out.child(row);
        }
        out
    }
}

/// `CircularProgress`: the app's spinner.
pub fn progress() -> impl IntoElement {
    Spinner::new().color(tok::accent()).large()
}

// --------------------------------------------------------------- header

/// The page header (`Header placement="primary"`): 56 high, padding 0 20,
/// a hairline under it, gap 10; first the sidebar toggle (`HeaderIcon`)
/// holding the page's icon, then whatever the page adds.
pub fn page_header(icon_name: &'static str) -> gpui::Div {
    let rtl = is_rtl();
    let toggle = hrow()
        .id("page-header-toggle")
        .group("page-header-toggle")
        .flex_none()
        .gap(px(2.))
        .p(px(4.))
        .when(!rtl, |d| d.ml(px(-6.)))
        .when(rtl, |d| d.mr(px(-6.)))
        .rounded(px(6.))
        .cursor_pointer()
        .tooltip(crate::ui::kit::tooltip::tooltip(
            t("Toggle main sidebar").into_owned(),
        ))
        // (lane tall) it had no click: the list in or out (the tall
        // layout's lists over the page)
        .on_click(|_, _, cx| crate::ui::screens::toggle_sidebar(cx))
        .child(
            div()
                .opacity(0.45)
                .group_hover("page-header-toggle", |s| s.opacity(1.))
                .child(icon("caret-left", 20., tok::fg_muted())),
        )
        .child(icon(icon_name, 22., tok::icon_muted()));
    hrow()
        .flex_none()
        .h(px(56.))
        .px(px(20.))
        .gap(px(10.))
        .items_center()
        .bg(tok::bg_page())
        .border_b_1()
        .border_color(tok::border_subtle())
        .child(toggle)
}

/// A page title in the header (15/600, or 16/600 for list pages).
pub fn header_title(text: impl Into<SharedString>, size: f32) -> gpui::Div {
    div()
        .flex_none()
        .text_size(px(size))
        .line_height(px(if size >= 16. { 24. } else { 22.5 }))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::fg_primary())
        .child(text.into())
}

/// `ListCount`: a round raspberry badge (20 high, 12/700 white digits).
pub fn list_count(n: usize) -> impl IntoElement {
    div()
        .flex_none()
        .min_w(px(20.))
        .h(px(20.))
        .px(px(6.))
        .rounded(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .bg(tok::accent())
        .text_size(px(12.))
        .line_height(px(20.))
        .font_weight(FontWeight::BOLD)
        .text_color(gpui::white())
        .child(if n > 99 {
            "99+".to_owned()
        } else {
            n.to_string()
        })
}

/// The field box of a search (`SearchField`): 32 high, radius 10, the
/// field's colour with its sheen, a 9% frame, the magnifier at the start.
pub fn search_box(id: &'static str) -> gpui::Stateful<gpui::Div> {
    let rtl = is_rtl();
    hrow()
        .id(id)
        .flex_none()
        .h(px(32.))
        .gap(px(8.))
        .items_center()
        .when(!rtl, |d| d.pl(px(12.)).pr(px(4.)))
        .when(rtl, |d| d.pr(px(12.)).pl(px(4.)))
        .rounded(px(crate::ui::kit::shape::field()))
        // (lane kit, review item 5) the field colours of the theme in effect
        .bg(crate::ui::frame::tok::current().field_bg)
        .border_1()
        .border_color(tok::field_border())
        .child(icon("magnifying-glass", 16., tok::fg_muted()))
}

/// Text aligned to the start of the line (right in Arabic).
pub fn start(d: gpui::Div) -> gpui::Div {
    if is_rtl() { d.text_right() } else { d }
}

/// Wraps a string for the reading direction of its own words (the web's
/// `dir="auto"`, `<bdi>`): first strong letter decides the order.
/// (fixE) The interface decides the side it starts on (Maher 2026-12-18):
/// an Arabic description in the English interface starts on the left, an
/// English one in the Arabic interface on the right. It used to follow its
/// own letters (an Arabic Discover card sat at the right in English).
pub fn auto_dir(text: &str) -> gpui::Div {
    // (lane kit) the web's dir="auto": a Latin-first name with Arabic in it
    // ("Native زرزور") is put in visual order too, else GPUI turns it round
    start(div().child(crate::ui::dir_text::name_one(text)))
}

/// A name in a row (a person, a team): its own reading direction like
/// [`auto_dir`], but placed at the row's start like the web's `<bdi>` in
/// a line, never pushed to the far side by its letters (an Arabic name in a
/// German inbox sat at the right, away from its picture, Maher 2026-12-17)
pub fn auto_name(text: &str) -> gpui::Div {
    start(div().child(crate::ui::dir_text::name_one(text)))
}

/// A line read right to left: GPUI lays a line out with a left-to-right
/// base, so a Latin name or the full stop of an Arabic sentence lands at
/// the wrong end. RIGHT-TO-LEFT MARKs at both ends make the shaper
/// resolve the neutrals at its edges (the full stop, `?`) to right to left,
/// as `bidi_text` does for its pieces. A line that mixes in Latin words
/// needs [`super::bidi_text::BidiText`].
pub fn rtl_line(text: &str) -> String {
    format!("\u{200F}{text}\u{200F}")
}

/// UI words in the app's language, ordered for its direction.
pub fn says(text: impl Into<String>) -> String {
    let text = text.into();
    if is_rtl() { rtl_line(&text) } else { text }
}

/// Removes Lingui's `<0>…</0>` markers from a translated message (the
/// words inside stay), for texts drawn in one run.
pub fn plain(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        match after.find('>') {
            Some(j)
                if after[1..j]
                    .trim_start_matches('/')
                    .chars()
                    .all(|c| c.is_ascii_digit()) =>
            {
                rest = &after[j + 1..]
            }
            _ => {
                out.push('<');
                rest = &after[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A positional message: `{0}`, `{1}` … (the web's `t` with values).
pub fn tf(key: &str, args: Vec<zrzur_i18n::Arg<'static>>) -> String {
    crate::ui::tf(key, &args)
}

/// A named message argument.
pub fn s(v: impl Into<String>) -> zrzur_i18n::Arg<'static> {
    zrzur_i18n::Arg::Str(std::borrow::Cow::Owned(v.into()))
}

/// A number argument.
pub fn n(v: i64) -> zrzur_i18n::Arg<'static> {
    zrzur_i18n::Arg::Int(v)
}

/// A quiet round "toolbar" icon button (`IconButton variant="toolbar"`),
/// used for the friend row actions: 34 round, surface fill and frame; the
/// icon takes `hover` on hover.
pub fn round_action(
    id: impl Into<gpui::ElementId>,
    name: &'static str,
    hover: Hsla,
) -> gpui::Stateful<gpui::Div> {
    let id: gpui::ElementId = id.into();
    let group: SharedString = format!("{id:?}").into();
    div()
        .id(id)
        .group(group.clone())
        .flex_none()
        .size(px(34.))
        .rounded(px(crate::ui::kit::shape::button())) // (lane buttons) no icon in a circle
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(tok::slate1())
        .border_1()
        .border_color(tok::btn_surface_border())
        .hover(|d| d.bg(tok::slate2()))
        .child(
            div()
                .relative()
                .size(px(18.))
                .child(icon(name, 18., tok::icon_neutral()))
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .opacity(0.)
                        .group_hover(group, |s| s.opacity(1.))
                        .child(icon(name, 18., hover)),
                ),
        )
}

/// Runs an API call on the core runtime and hands the answer (or the error
/// in the person's language) back to a view.
pub fn load<V, T, Fut>(
    state: &gpui::Entity<crate::state::AppState>,
    cx: &mut gpui::Context<V>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut V, Result<T, String>, &mut gpui::Context<V>) + 'static,
) where
    V: 'static,
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = call(api);
    cx.spawn(
        async move |this: gpui::WeakEntity<V>, cx: &mut gpui::AsyncApp| {
            let result = match crate::runtime::run(fut).await {
                Ok(Ok(v)) => Ok(v),
                Ok(Err(e)) => Err(crate::ui::modals::error_message(&e)),
                Err(e) => Err(e.to_string()),
            };
            let _ = this.update(cx, |view, cx| done(view, result, cx));
        },
    )
    .detach();
}

/// The users and messages an answer carries along go into the store, as
/// the web's `keep` puts them into the SDK's caches.
pub fn keep_users(state: &mut crate::state::AppState, answer: &serde_json::Value) {
    if let Some(users) = answer.get("users").and_then(|u| u.as_array()) {
        for u in users {
            if let Ok(user) = serde_json::from_value::<zrzur_core::models::User>(u.clone()) {
                if !state.store.users.contains_key(&user.id) {
                    state.store.users.insert(user.id.clone(), user);
                }
            }
        }
    }
}

/// A string field of a JSON object.
pub fn js<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

/// A file object's address on the file server (`{ _id, tag }`), or an id
/// alone under a bucket.
pub fn file_url_of(
    state: &crate::state::AppState,
    file: &serde_json::Value,
    bucket: &str,
) -> Option<String> {
    let base = state.config.as_ref()?.files_url()?;
    let base = base.trim_end_matches('/');
    match file {
        serde_json::Value::String(id) if !id.is_empty() => Some(format!("{base}/{bucket}/{id}")),
        serde_json::Value::Object(o) => {
            let id = o.get("_id")?.as_str()?;
            let tag = o.get("tag").and_then(|t| t.as_str()).unwrap_or(bucket);
            Some(format!("{base}/{tag}/{id}"))
        }
        _ => None,
    }
}
