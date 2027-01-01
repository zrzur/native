//! Everything that opens beside a conversation on desktop, ported from the
//! web client: `src/interface/channels/SidePanel.tsx` (the frame: one card
//! from the top of the window, one header with icon, title, extra buttons
//! and close), and the panels that use it: pinned messages and search
//! results (`text/TextSearchSidebar.tsx`, `search.rs`), the list of threads
//! (`text/ThreadsPanel.tsx`, `threads.rs`) and a thread beside its channel
//! (`text/ThreadBeside.tsx`, `threads.rs`).
//!
//! Which panel is open lives in one entity per window (the web keeps it in
//! the channel's `sidebarState`): [`entity`]. The chat view asks it for the
//! panel to draw beside the conversation with [`beside`], and its header
//! buttons call [`toggle`] / [`open_search`].

pub mod pins;
pub mod search;
pub mod threads;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, FontWeight, Global, Hsla, Image,
    ImageFormat, Img, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::colors;
use super::markdown::{self, Ctx};
use crate::state::{AppState, Route};
use crate::theme::Palette;

// ------------------------------------------------------------------ icons

/// The web's Hugeicons drawings this area needs (`components/ui/icons`),
/// outline style, stroke 1.5, one colour.
pub mod icons {
    use super::*;

    macro_rules! drawing {
        ($name:literal) => {
            (
                $name,
                include_str!(concat!("../../../assets/panels/", $name, ".svg")),
            )
        };
    }

    const DRAWINGS: &[(&str, &str)] = &[
        drawing!("x"),
        drawing!("push-pin"),
        drawing!("chat-circle"),
        drawing!("magnifying-glass"),
        drawing!("warning-circle"),
        drawing!("warning"),
        drawing!("hash"),
        drawing!("plus"),
        drawing!("lock-simple"),
        drawing!("users"),
        drawing!("dots-three"),
        drawing!("caret-right"),
        drawing!("caret-down"),
        // an open select menu (interactions/components.rs)
        drawing!("caret-up"),
        drawing!("caret-left"),
        drawing!("arrow-square-out"),
        drawing!("archive"),
        drawing!("note-pencil"),
        drawing!("check"),
        drawing!("shield-check"),
        drawing!("play"),
        drawing!("arrow-bend-up-right"),
        drawing!("arrow-clockwise"),
        drawing!("copy"),
        drawing!("trash"),
        drawing!("eye-slash"),
        drawing!("eye"),
        drawing!("smiley"),
        drawing!("pencil-simple"),
        drawing!("squares-four"),
        drawing!("clock"),
        drawing!("bell-slash"),
        drawing!("user-circle"),
        drawing!("prohibit"),
    ];

    thread_local! {
        static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
    }

    use crate::theme::tokens::css_hex_alpha as hex; // (lane infra)

    fn inner(svg: &str) -> &str {
        let start = svg
            .find("<svg")
            .and_then(|i| svg[i..].find('>').map(|j| i + j + 1))
            .unwrap_or(0);
        let end = svg.rfind("</svg>").unwrap_or(svg.len());
        &svg[start..end]
    }

    fn picture(name: &str, size: f32, color: Hsla, filled: bool) -> Arc<Image> {
        let (color, alpha) = hex(color);
        let key = format!("{name}|{size}|{color}|{alpha}|{filled}");
        CACHE.with(|c| {
            let mut c = c.borrow_mut();
            crate::ui::kit::icon::room(&mut c);
            c.entry(key)
                .or_insert_with(|| {
                    let drawing = DRAWINGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).unwrap_or("<svg></svg>");
                    let mut body = inner(drawing).replace("currentColor", &color);
                    let stroke = if filled { 2.0 } else { 1.5 };
                    if filled {
                        body = body.replace(
                            "class=\"z-shape\"",
                            &format!("class=\"z-shape\" fill=\"{color}\" fill-opacity=\"0.32\""),
                        );
                    }
                    // at its own size: GPUI draws SVG pictures at 2x (smooth edges)
                    let s = size; // GPUI draws an SVG picture at 2x its own size already
                    let body = if name == "plus" { crate::ui::kit::icon::plus(s, &color) } else { body };
                    let svg = format!(
                        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="none" opacity="{alpha}"><g stroke-width="{stroke}">{body}</g></svg>"#
                    );
                    Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
                })
                .clone()
        })
    }

    /// An outline icon, `size` px, in `color`.
    pub fn icon(name: &str, size: f32, color: Hsla) -> Img {
        img(picture(name, size, color, false))
            .size(px(size))
            .flex_none()
    }

    /// A filled icon (`<Icon filled>`).
    pub fn filled(name: &str, size: f32, color: Hsla) -> Img {
        img(picture(name, size, color, true))
            .size(px(size))
            .flex_none()
    }
}

pub use icons::icon;

// ----------------------------------------------------------------- tokens

/// The web's `--z-*` values this area uses beyond `Palette`
/// (`components/ui/themes/zrzurTheme.ts`; lane kit: read from the theme in effect).
pub mod z {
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
    /// `--z-bg-shell` (= `--z-bg-chat`)
    pub fn bg_shell() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_shell
    }
    /// `--z-border-subtle`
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
    /// `--z-box-bg`, `--z-box-solid`
    pub fn box_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.box_solid()
    }
    /// the colour of `--z-box-border` (1px)
    pub fn box_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.box_border()
    }
    /// `--z-box-radius`: 10 + 6
    pub const BOX_RADIUS: f32 = 16.;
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
    /// `--z-bg-raised`
    pub fn bg_raised() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_raised
    }
    /// `--z-bg-input` (the field colour)
    pub fn bg_input() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_input
    }
    /// `--z-slate-1`, also `--z-tab-active-bg`
    pub fn slate1() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.slate1
    }
    /// `--z-slate-2`
    pub fn slate2() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.slate2
    }
    /// `--z-slate-3`
    pub fn slate3() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.slate3
    }
    /// `--z-link`
    pub fn link() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.link
    }
    /// `--z-accent`, `--z-focus`, `--z-accent-fill`
    pub fn accent() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent
    }
    /// `--z-accent-hover`
    pub fn accent_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent_hover
    }
    /// `--z-accent-pressed`
    pub fn accent_pressed() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent_pressed
    }
    /// `--z-accent-muted`: accent 16%
    pub fn accent_muted() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent_muted
    }
    /// `--z-fg-primary`
    pub fn fg_primary() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.fg_primary
    }
    /// `--z-fg-secondary`, also `--z-icon-neutral`
    pub fn fg_secondary() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.fg_secondary
    }
    /// `--z-fg-muted`
    pub fn fg_muted() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.fg_muted
    }
    /// `--z-icon-muted`
    pub fn icon_muted() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.icon_muted
    }
    /// `--z-danger`, `--z-status-error`
    pub fn danger() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.danger
    }
    /// `--z-danger-strong`
    pub fn danger_strong() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.danger_strong
    }
    /// `--z-danger-hover`
    pub fn danger_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.danger_hover
    }
    /// `--z-status-success`, `--z-live`
    pub fn success() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.status_success
    }
    /// `--z-status-warning`
    pub fn warning() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.status_warning
    }
    /// `--z-popover-bg`
    pub fn popover_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.popover_bg.flat()
    }
    /// `--z-popover-border`
    pub fn popover_border() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.popover_border
    }
    /// `--z-float-hover`
    pub fn float_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.float_hover
    }
    /// `--z-card-bg-hover`
    pub fn card_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.card_bg_hover.flat()
    }
    /// `--z-message-hover`
    pub fn message_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.message_hover
    }
    /// `--z-btn-surface-bg` (top of its gradient) and hover
    pub fn button_bg() -> (Hsla, Hsla) {
        let t = crate::ui::frame::tok::current();
        (t.btn_surface_bg.top, t.btn_surface_bg.bottom)
    }
    pub fn button_hover() -> (Hsla, Hsla) {
        let t = crate::ui::frame::tok::current();
        (t.btn_surface_hover.top, t.btn_surface_hover.bottom)
    }
    /// `--z-mention-badge`
    pub fn mention_badge() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.mention_badge
    }
    /// `--z-unread` (header primary)
    pub fn unread() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.unread
    }
    /// `--z-bg-app`
    pub fn bg_app() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_app
    }
    /// `--z-bg-chat`
    pub fn bg_chat() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_chat
    }
}

/// Whether the interface is right to left.
pub fn rtl() -> bool {
    super::is_rtl()
}

/// A row that runs from the start edge (mirrored in Arabic).
pub fn row() -> gpui::Div {
    crate::ui::kit::hrow()
}

/// Text that starts at the start edge.
pub fn start_text(d: gpui::Div) -> gpui::Div {
    d.when(rtl(), |d| d.text_right())
}

// ----------------------------------------------------------- the network

/// Why a request failed: the server's error type and status, and the
/// sentence to show (`errors.rs`).
#[derive(Clone, Debug)]
pub struct Failure {
    pub kind: Option<String>,
    pub status: Option<u16>,
    pub text: String,
}

/// Runs an API call on the core runtime and folds both error kinds into
/// a [`Failure`].
pub async fn call<T, F>(future: F) -> Result<T, Failure>
where
    T: Send + 'static,
    F: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    match crate::runtime::run(future).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(Failure {
            kind: e.kind(),
            status: e.status(),
            text: crate::errors::error_text(&e),
        }),
        Err(e) => Err(Failure {
            kind: None,
            status: None,
            text: e.to_string(),
        }),
    }
}

/// The signed-in API client.
pub fn api(state: &Entity<AppState>, cx: &App) -> Option<zrzur_core::Api> {
    state.read(cx).api.clone()
}

/// Users and members an answer brought along, into the store, so names
/// and avatars show.
pub fn absorb(
    state: &Entity<AppState>,
    users: Vec<v0::User>,
    members: Vec<v0::Member>,
    cx: &mut App,
) {
    if users.is_empty() && members.is_empty() {
        return;
    }
    state.update(cx, |s, cx| {
        for u in users {
            s.store.upsert_user(u);
        }
        for m in members {
            s.store
                .members
                .insert((m.id.server.clone(), m.id.user.clone()), m);
        }
        cx.notify();
    });
}

// ---------------------------------------------------------------- buttons

/// The web's `Button` variants (`components/ui/components/design/Button.tsx`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    Filled,
    Tonal,
    Text,
    Error,
}

/// The web's `Button` sizes: xs 28 px (13 px text), sm 32 px, md 36 px.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Xs,
    Sm,
    Md,
}

/// A web `Button`: flat fill, 10 px corners, 600 weight, `gap 8`.
pub fn button(
    id: impl Into<SharedString>,
    variant: Variant,
    size: Size,
    disabled: bool,
    content: impl IntoElement,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let (h, pad, font) = match size {
        Size::Xs => (28., 10., 13.),
        Size::Sm => (32., 12., 15.),
        Size::Md => (36., 16., 15.),
    };
    let (bg, hover, pressed, fg, hover_fg): (Option<Hsla>, Hsla, Hsla, Hsla, Hsla) = match variant {
        Variant::Filled => (
            Some(z::accent()),
            z::accent_hover(),
            z::accent_pressed(),
            gpui::white(),
            gpui::white(),
        ),
        Variant::Tonal => (
            Some(z::button_bg().1),
            z::button_hover().1,
            z::slate3(),
            z::fg_primary(),
            z::fg_primary(),
        ),
        Variant::Text => (
            None,
            z::nav_hover(),
            z::nav_selected(),
            z::fg_secondary(),
            z::fg_primary(),
        ),
        Variant::Error => (
            Some(z::danger_strong()),
            z::danger_hover(),
            z::danger_hover(),
            gpui::white(),
            gpui::white(),
        ),
    };
    crate::ui::kit::hrow()
        .id(id.into())
        .flex_none()
        .h(px(h))
        .px(px(pad))
        .gap(px(8.))
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .border_color(gpui::transparent_black())
        .text_size(px(font))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .when_some(bg, |d, bg| {
            if variant == Variant::Tonal {
                let (top, bottom) = z::button_bg();
                d.bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(top, 0.),
                    gpui::linear_color_stop(bottom, 1.),
                ))
            } else {
                d.bg(bg)
            }
        })
        .when(disabled, |d| d.opacity(0.5).cursor_not_allowed())
        .when(!disabled, move |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(hover).text_color(hover_fg))
                .active(move |s| s.bg(pressed))
                .on_click(on_click)
        })
        .child(content)
}

/// The web's `Segmented` (`design/Segmented.tsx`): choices in a row, 30 px
/// tall, the chosen one on `--z-tab-active-bg`.
pub fn segmented<T: Clone + PartialEq + 'static>(
    id: &str,
    value: &T,
    options: Vec<(T, String)>,
    on_change: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> gpui::Div {
    row()
        .flex_wrap()
        .gap(px(4.))
        .children(options.into_iter().enumerate().map(|(i, (v, label))| {
            let chosen = &v == value;
            let on_change = on_change.clone();
            crate::ui::kit::hrow()
                .id(SharedString::from(format!("{id}-{i}")))
                .h(px(30.))
                .px(px(12.))
                .gap(px(6.))
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .text_color(if chosen {
                    z::fg_primary()
                } else {
                    z::fg_secondary()
                })
                .when(chosen, |d| d.bg(z::slate1()))
                .when(!chosen, |d| {
                    d.hover(|s| {
                        s.text_color(z::fg_primary())
                            .bg(z::rgba(240, 241, 248, 0.05))
                    })
                })
                .on_click(move |_, window, cx| on_change(v.clone(), window, cx))
                .child(label)
        }))
}

/// The web's `LineTabs` (`design/LineTabs.tsx`): words 36 px tall, 20 px
/// apart, the chosen one with a 2 px accent line under it.
pub fn line_tabs<T: Clone + PartialEq + 'static>(
    id: &str,
    value: &T,
    options: Vec<(T, String)>,
    on_change: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> gpui::Div {
    row()
        .gap(px(20.))
        .children(options.into_iter().enumerate().map(|(i, (v, label))| {
            let chosen = &v == value;
            let on_change = on_change.clone();
            v_flex()
                .id(SharedString::from(format!("{id}-{i}")))
                .relative()
                .h(px(36.))
                .justify_center()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .text_color(if chosen {
                    z::fg_primary()
                } else {
                    z::fg_muted()
                })
                .hover(|s| s.text_color(z::fg_primary()))
                .on_click(move |_, window, cx| on_change(v.clone(), window, cx))
                .child(label)
                .when(chosen, |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .h(px(2.))
                            .rounded_t(px(2.))
                            .bg(z::accent()),
                    )
                })
        }))
}

/// A square header button (`SidePanelButton`, ThreadBeside's `TopButton`):
/// 36 px, 10 px corners, the icon 18 px in fg-secondary, nav-hover behind
/// it on hover.
pub fn top_button(
    id: impl Into<SharedString>,
    glyph: &'static str,
    label: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let group = id.clone();
    div()
        .id(id)
        .group(group.clone())
        .flex_none()
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .cursor_pointer()
        .hover(|s| s.bg(z::nav_hover()))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(on_click)
        .child(
            div()
                .relative()
                .size(px(18.))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(icon(glyph, 18., z::fg_secondary())),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .opacity(0.)
                        .group_hover(group, |s| s.opacity(1.))
                        .child(icon(glyph, 18., z::fg_primary())),
                ),
        )
}

// ------------------------------------------------------------- the frame

/// `SidePanel.tsx`: the card beside the conversation. `width` is
/// `--z-wide-sidebar` (min(380px, 100%)) for pins, threads and search.
pub fn side_panel(
    id: &str,
    glyph: &'static str,
    title: String,
    close_label: String,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    actions: Option<AnyElement>,
    body: AnyElement,
) -> gpui::Div {
    frame(
        px(380.),
        id,
        glyph,
        title,
        None,
        actions,
        close_label,
        on_close,
        body,
    )
}

/// The shared frame of `SidePanel` and `ThreadBeside`: rounded 16 px only
/// where it meets the conversation, no outline; a 56 px header with a
/// line under it; the body scrolls on its own.
#[allow(clippy::too_many_arguments)]
pub fn frame(
    width: gpui::Pixels,
    id: &str,
    glyph: &'static str,
    title: String,
    badge: Option<AnyElement>,
    actions: Option<AnyElement>,
    close_label: String,
    on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    body: AnyElement,
) -> gpui::Div {
    let r = rtl();
    let radius = px(16.);
    let top = row()
        .flex_none()
        .h(px(56.))
        .items_center()
        .gap(px(10.))
        .when(!r, |d| d.pl(px(16.)).pr(px(8.)))
        .when(r, |d| d.pr(px(16.)).pl(px(8.)))
        .border_b_1()
        .border_color(z::border_subtle())
        .text_color(z::fg_primary())
        .child(icon(glyph, 20., z::fg_muted()))
        .child(
            start_text(div())
                .flex_1()
                .min_w_0()
                .text_size(px(15.))
                .line_height(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .truncate()
                .child(title),
        )
        .children(badge)
        .children(actions)
        .child(top_button(
            SharedString::from(format!("{id}-close")),
            "x",
            close_label,
            on_close,
        ));
    v_flex()
        .flex_none()
        .min_h_0()
        .h_full()
        .w(width)
        .bg(z::bg_shell())
        .when(!r, |d| d.rounded_tl(radius).rounded_bl(radius))
        .when(r, |d| d.rounded_tr(radius).rounded_br(radius))
        .overflow_hidden()
        .child(top)
        .child({
            // (scrolling) the panel's scrollbar (ui/scrolling.rs)
            let handle = crate::ui::scrolling::handle(&format!("{id}-body"));
            div().relative().flex_1().min_h_0().child(
                div()
                    .id(SharedString::from(format!("{id}-body")))
                    .size_full()
                    .overflow_y_scroll()
                    .overflow_x_hidden()
                    .track_scroll(&handle)
                    .child(body),
            )
            // (fixI) no scrollbar on the panel itself: a thread's chat
            // inside draws its own (ui/scrolling.rs, chat and members only)
        })
}

/// A centred notice: icon over words (`Empty` in TextSearchSidebar).
pub fn empty_state(
    glyph: &'static str,
    size: f32,
    lines: Vec<String>,
    color: Hsla,
    icon_color: Hsla,
) -> gpui::Div {
    v_flex()
        .items_center()
        .gap(px(8.))
        .py(px(40.))
        .px(px(16.))
        .text_size(px(14.))
        .text_color(color)
        .child(icon(glyph, size, icon_color))
        .children(
            lines
                .into_iter()
                .map(|l| div().text_center().child(crate::ui::dir_text::says(l))),
        )
}

/// The box a notice sits in (`Reason`, `Notice`, `ThreadNotice`): box
/// background and border, 16 px corners, 12/16 padding, 14 px secondary.
pub fn notice_box(text: String) -> gpui::Div {
    start_text(div())
        .py(px(12.))
        .px(px(16.))
        .rounded(px(z::BOX_RADIUS))
        .bg(z::box_bg())
        .border_1()
        .border_color(z::box_border())
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(z::fg_secondary())
        .child(text)
}

// ------------------------------------------------- a message in a result

/// Parsed message texts, kept between frames (parsing is the slow part).
#[derive(Default)]
pub struct Docs(HashMap<String, (String, zrzur_markdown::Document)>);

impl Docs {
    pub fn get(&mut self, id: &str, content: &str) -> &zrzur_markdown::Document {
        let stale = self.0.get(id).is_none_or(|(c, _)| c != content);
        if stale {
            self.0.insert(
                id.to_owned(),
                (content.to_owned(), zrzur_markdown::parse(content)),
            );
        }
        &self.0[id].1
    }
}

/// A message as a link (`<Message message isLink />` in a result list): the
/// avatar, the name in its role colour, the time, the text and the names
/// of its files. A click opens the message's channel.
pub fn message_link(
    state: &Entity<AppState>,
    m: &v0::Message,
    docs: &mut Docs,
    p: &Palette,
    cx: &App,
) -> AnyElement {
    let s = state.read(cx);
    let server = match s.store.channels.get(&m.channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    // `Message.username` / `Message.avatarURL`: masquerade, webhook, person
    // (lane people: never the id)
    let name = match crate::ui::people::carried_name(m) {
        Some(n) => n,
        None if m.webhook.is_some() => {
            crate::ui::people::message_name(&s.store, m, server.as_deref())
        }
        None => crate::ui::people::name(s, &m.author, server.as_deref()),
    };
    let picture = super::avatar::message_avatar(s, m, server.as_deref());
    let colour = server
        .as_deref()
        .and_then(|sv| role_colour(s, sv, &m.author))
        .unwrap_or(p.fg_primary);
    let content = m.content.clone().unwrap_or_default();
    let body = (!content.is_empty()).then(|| {
        let doc = docs.get(&m.id, &content);
        let ctx = Ctx {
            store: &s.store,
            server: server.as_deref(),
            p,
            key: &m.id,
        };
        markdown::render(&ctx, doc)
    });
    let files: Vec<String> = m
        .attachments
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|f| f.filename)
        .collect();
    let route = match &server {
        Some(sv) => Route::Channel {
            server: sv.clone(),
            channel: m.channel.clone(),
        },
        None => Route::Conversation(m.channel.clone()),
    };
    let st = state.clone();
    let label = t("Jump to message").into_owned();
    row()
        .id(SharedString::from(format!("result-{}", m.id)))
        .items_start()
        .gap(px(12.))
        .px(px(12.))
        .py(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(z::message_hover()))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        // (lane routes) to the message itself, with the highlight (ui/jump.rs)
        .on_click({
            let (ch, id) = (m.channel.clone(), m.id.clone());
            let _ = route;
            move |_, _, cx| crate::ui::jump::jump_to(&st, &ch, &id, cx)
        })
        .child(crate::ui::profile::worn::around_author(
            s,
            m,
            36.,
            &format!("result:{}", m.id),
            super::avatar::avatar(picture, 36., p, None).into_any_element(),
            cx,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    row()
                        .gap(px(8.))
                        .items_center()
                        .child(crate::ui::profile::name_style::name_in_look(
                            name,
                            crate::ui::profile::name_style::author_look(s, server.as_deref(), m),
                            15.,
                            20.,
                            FontWeight::SEMIBOLD,
                            colour,
                        ))
                        // Message.tsx: the webhook mark beside a webhook's name
                        .when(m.webhook.is_some(), |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("result-webhook-{}", m.id)))
                                    .flex_none()
                                    .tooltip(crate::ui::kit::tooltip::tooltip(
                                        t("Webhook").into_owned(),
                                    ))
                                    .child(crate::ui::menus::icons::filled(
                                        "webhook",
                                        16.,
                                        z::fg_muted(),
                                    )),
                            )
                        })
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(z::fg_muted())
                                .child(super::chat::calendar_time(&m.id)),
                        ),
                )
                .children(body)
                .children(files.into_iter().map(|f| {
                    start_text(div())
                        .text_size(px(13.))
                        .text_color(z::fg_secondary())
                        .truncate()
                        .child(f)
                })),
        )
        .into_any_element()
}

/// A member's role colour in a server (the highest coloured role).
pub fn role_colour(s: &AppState, server: &str, user: &str) -> Option<Hsla> {
    let member = s.store.member(server, user)?;
    let srv = s.store.servers.get(server)?;
    let mut best: Option<(i64, &String)> = None;
    for id in &member.roles {
        let Some(role) = srv.roles.get(id) else {
            continue;
        };
        let Some(colour) = &role.colour else { continue };
        if best.is_none_or(|(rank, _)| role.rank < rank) {
            best = Some((role.rank, colour));
        }
    }
    // as dark or as light as it takes to read on the page (pale role colours
    // were lost in a light theme)
    best.and_then(|(_, c)| super::chat::css_colour(c))
        .map(crate::ui::profile::tone::on_page)
}

/// The stops of a member's role colour when it is a gradient (two or
/// more colours), else none: the name is then drawn in [`role_colour`]
pub fn role_inks(s: &AppState, server: &str, user: &str) -> Vec<Hsla> {
    let Some(member) = s.store.member(server, user) else {
        return vec![];
    };
    let Some(srv) = s.store.servers.get(server) else {
        return vec![];
    };
    let best = member
        .roles
        .iter()
        .filter_map(|r| srv.roles.get(r))
        .filter(|r| r.colour.is_some())
        .min_by_key(|r| r.rank);
    let inks = best
        .and_then(|r| r.colour.as_deref())
        .map(super::chat::css_colours)
        .unwrap_or_default();
    if inks.len() >= 2 {
        inks.into_iter()
            .map(crate::ui::profile::tone::on_page)
            .take(5)
            .collect()
    } else {
        vec![]
    }
}

// ----------------------------------------------------- which panel is open

/// What opens beside a channel (`SidebarState` of TextChannel.tsx, the
/// desktop half: pins, threads and search open beside the conversation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Panel {
    Pins,
    Threads,
    Search(String),
}

/// The open side panel and thread of the window.
pub struct Panels {
    state: Entity<AppState>,
    /// The channel the panel belongs to; another channel closes it
    channel: Option<String>,
    panel: Option<Panel>,
    search: Option<Entity<search::SearchResults>>,
    threads: Option<Entity<threads::ThreadsPanel>>,
    /// A thread beside its channel (`threadPanel` store of the web)
    beside: Option<Entity<threads::ThreadBeside>>,
}

struct PanelsGlobal(Entity<Panels>);
impl Global for PanelsGlobal {}

/// The window's panels, made on first use.
pub fn entity(state: &Entity<AppState>, cx: &mut App) -> Entity<Panels> {
    if let Some(g) = cx.try_global::<PanelsGlobal>() {
        return g.0.clone();
    }
    let st = state.clone();
    let e = cx.new(|cx: &mut Context<Panels>| {
        cx.observe(&st, |this: &mut Panels, _, cx| this.follow_route(cx))
            .detach();
        Panels {
            state: st.clone(),
            channel: None,
            panel: None,
            search: None,
            threads: None,
            beside: None,
        }
    });
    cx.set_global(PanelsGlobal(e.clone()));
    e
}

/// The panels if any was opened yet (for render fns with only `&App`).
pub fn get(cx: &App) -> Option<Entity<Panels>> {
    cx.try_global::<PanelsGlobal>().map(|g| g.0.clone())
}

/// The open panel of a channel, for the header buttons' pressed state.
pub fn open_panel(channel: &str, cx: &App) -> Option<Panel> {
    let p = get(cx)?.read(cx);
    (p.channel.as_deref() == Some(channel))
        .then(|| p.panel.clone())
        .flatten()
}

/// Opens a panel beside `channel`, or closes it when it is the open one
/// (the header's pins and threads buttons).
pub fn toggle(
    state: &Entity<AppState>,
    channel: &str,
    panel: Panel,
    window: &mut Window,
    cx: &mut App,
) {
    let e = entity(state, cx);
    e.update(cx, |this, cx| {
        if this.channel.as_deref() == Some(channel) && this.panel.as_ref() == Some(&panel) {
            this.close(cx);
        } else {
            this.open(channel, panel, window, cx);
        }
    });
}

/// Opens search results beside `channel` (the search field's Enter).
pub fn open_search(
    state: &Entity<AppState>,
    channel: &str,
    query: String,
    window: &mut Window,
    cx: &mut App,
) {
    let e = entity(state, cx);
    e.update(cx, |this, cx| {
        this.open(channel, Panel::Search(query), window, cx)
    });
}

/// Closes the side panel (Escape, the close button, an empty search).
pub fn close(cx: &mut App) {
    if let Some(e) = get(cx) {
        e.update(cx, |this, cx| this.close(cx));
    }
}

/// Opens a thread beside its channel (the thread card under a message,
/// a row of the threads list). Opening a thread closes the other panels.
pub fn open_thread(
    state: &Entity<AppState>,
    parent: &str,
    thread: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let e = entity(state, cx);
    e.update(cx, |this, cx| {
        this.panel = None;
        this.search = None;
        this.threads = None;
        this.channel = Some(parent.to_owned());
        let st = this.state.clone();
        let id = thread.to_owned();
        this.beside = Some(cx.new(|cx| threads::ThreadBeside::new(st, id, window, cx)));
        cx.notify();
        cx.refresh_windows();
    });
}

/// What to draw beside the conversation of `channel` on the right (start
/// edge in Arabic): a thread, or pins, threads or search results. The chat
/// view puts it after its column, inside the row that holds both.
pub fn beside(channel: &str, cx: &App) -> Option<AnyElement> {
    let e = get(cx)?;
    let p = e.read(cx);
    if p.channel.as_deref() != Some(channel) || (p.panel.is_none() && p.beside.is_none()) {
        return None;
    }
    Some(e.into_any_element())
}

impl Panels {
    fn open(&mut self, channel: &str, panel: Panel, window: &mut Window, cx: &mut Context<Self>) {
        // a panel closes the thread beside the channel (TextChannel.tsx)
        self.beside = None;
        self.channel = Some(channel.to_owned());
        match &panel {
            Panel::Pins => {
                let st = self.state.clone();
                let ch = channel.to_owned();
                self.search =
                    Some(cx.new(|cx| search::SearchResults::new(st, ch, search::Query::Pins, cx)));
                self.threads = None;
            }
            Panel::Search(q) => {
                let query = search::Query::Text(q.clone());
                match &self.search {
                    Some(s) if s.read(cx).channel() == channel && !s.read(cx).is_pins() => {
                        s.update(cx, |s, cx| s.set_query(query, cx));
                    }
                    _ => {
                        let st = self.state.clone();
                        let ch = channel.to_owned();
                        self.search =
                            Some(cx.new(|cx| search::SearchResults::new(st, ch, query, cx)));
                    }
                }
                self.threads = None;
            }
            Panel::Threads => {
                let st = self.state.clone();
                let ch = channel.to_owned();
                self.threads = Some(cx.new(|cx| threads::ThreadsPanel::new(st, ch, window, cx)));
                self.search = None;
            }
        }
        self.panel = Some(panel);
        cx.notify();
        // the chat view lays out around the panel (and hides the member
        // list): it draws again too, not only the panel
        cx.refresh_windows();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.panel = None;
        self.search = None;
        self.threads = None;
        self.beside = None;
        cx.notify();
        cx.refresh_windows();
    }

    /// Another channel closes the panel (TextChannel.tsx: a new channel id
    /// sets the sidebar back to default).
    fn follow_route(&mut self, cx: &mut Context<Self>) {
        let now = self.state.read(cx).current_channel();
        if self.channel.is_some() && now != self.channel {
            self.channel = None;
            self.close(cx);
        }
    }
}

impl Render for Panels {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let close = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            weak.update(cx, |this, cx| this.close(cx)).ok();
        };
        if let Some(thread) = &self.beside {
            return div()
                .h_full()
                .flex_none()
                .child(thread.clone())
                .into_any_element();
        }
        match (&self.panel, &self.search, &self.threads) {
            (Some(Panel::Pins), Some(results), _) => side_panel(
                "side-panel-pins",
                "push-pin",
                t("Pinned messages").into_owned(),
                t("Close pinned messages").into_owned(),
                close,
                None,
                results.clone().into_any_element(),
            )
            .into_any_element(),
            (Some(Panel::Threads), _, Some(list)) => side_panel(
                "side-panel-threads",
                "chat-circle",
                t("Threads").into_owned(),
                t("Close threads").into_owned(),
                close,
                None,
                list.clone().into_any_element(),
            )
            .into_any_element(),
            (Some(Panel::Search(_)), Some(results), _) => side_panel(
                "side-panel-search",
                "magnifying-glass",
                t("Search results").into_owned(),
                t("Close search").into_owned(),
                close,
                None,
                results.clone().into_any_element(),
            )
            .into_any_element(),
            _ => div().into_any_element(),
        }
    }
}

// ------------------------------------------------------------------- dev

/// Development commands of this area (debug builds; `devtools.rs`):
///
/// - `panel-pins` · `panel-threads` · `panel-search <query>` · `panel-close`
/// - `panel-thread <thread id>` (a thread beside the open channel)
/// - `panel-preview <what> [arg]`: a window with one part alone
///   (`search <query>`, `pins`, `threads`, `forum <channel>`, `gates`,
///   `interactions`, `extras`, `markdown [text]`, `embed-progress`)
pub fn dev(state: &Entity<AppState>, name: &str, arg: &str, cx: &mut App) -> bool {
    let channel = state.read(cx).current_channel();
    match name {
        "panel-pins" | "panel-threads" | "panel-search" | "panel-thread" => {
            let Some(channel) = channel else { return true };
            let st = state.clone();
            let name = name.to_owned();
            let arg = arg.to_owned();
            with_window(cx, move |window, cx| match name.as_str() {
                "panel-pins" => open_with(&st, &channel, Panel::Pins, window, cx),
                "panel-threads" => open_with(&st, &channel, Panel::Threads, window, cx),
                "panel-search" => open_search(&st, &channel, arg.clone(), window, cx),
                _ => open_thread(&st, &channel, &arg, window, cx),
            });
            true
        }
        "panel-close" => {
            close(cx);
            true
        }
        // moderators' message selection in the open channel: `panel-select
        // [message]`; `panel-select-all`; `panel-select-off`
        "panel-select" | "panel-select-all" | "panel-select-off" => {
            let channel = state.read(cx).current_channel().unwrap_or_default();
            match name {
                "panel-select" => crate::ui::message_extras::start_selection(
                    &channel,
                    (!arg.is_empty()).then_some(arg),
                    cx,
                ),
                "panel-select-all" => {
                    let mut ids: Vec<String> = state
                        .read(cx)
                        .store
                        .messages
                        .get(&channel)
                        .map(|l| l.by_id.keys().cloned().collect())
                        .unwrap_or_default();
                    ids.sort();
                    crate::ui::message_extras::select_all(&channel, &ids, cx);
                }
                _ => crate::ui::message_extras::cancel_selection(cx),
            }
            true
        }
        "panel-preview" => {
            preview(state.clone(), arg.to_owned(), cx);
            true
        }
        _ => false,
    }
}

fn open_with(
    state: &Entity<AppState>,
    channel: &str,
    panel: Panel,
    window: &mut Window,
    cx: &mut App,
) {
    let e = entity(state, cx);
    e.update(cx, |this, cx| this.open(channel, panel, window, cx));
}

/// Runs `f` with the app's main window, the biggest one (dev commands
/// come without one; the overlay and pop-outs are smaller and may come first).
pub fn with_window(cx: &mut App, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    let mut best: Option<(gpui::AnyWindowHandle, f32)> = None;
    for w in cx.windows() {
        if let Ok(area) = w.update(cx, |_, window, _| {
            let s = window.viewport_size();
            f32::from(s.width) * f32::from(s.height)
        }) && best.as_ref().is_none_or(|b| area > b.1)
        {
            best = Some((w, area));
        }
    }
    let Some((handle, _)) = best else {
        return;
    };
    let mut f = Some(f);
    let _ = handle.update(cx, |_, window, cx| {
        if let Some(f) = f.take() {
            f(window, cx);
        }
    });
}

/// A window with one part of this area alone, beside nothing (until the
/// chat view wires them in).
fn preview(state: Entity<AppState>, what: String, cx: &mut App) {
    struct Preview {
        state: Entity<AppState>,
        what: String,
        body: Option<gpui::AnyView>,
    }
    impl Render for Preview {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = colors(cx);
            let channel = self.state.read(cx).current_channel().unwrap_or_default();
            let (kind, arg) = self
                .what
                .split_once(' ')
                .unwrap_or((self.what.as_str(), ""));
            let content: AnyElement = match kind {
                "gates" => crate::ui::gates::dev_preview(&self.state, &channel, &p, window, cx),
                "extras" => crate::ui::message_extras::dev_preview(&self.state, &channel, &p, cx),
                _ => match &self.body {
                    Some(v) => v.clone().into_any_element(),
                    None => div().into_any_element(),
                },
            };
            let _ = arg;
            div()
                .size_full()
                .bg(p.bg_app)
                .text_color(p.fg_primary)
                .font_family(crate::ui::reading::ui_font())
                .child(content)
        }
    }
    let bounds = gpui::Bounds::centered(None, gpui::size(px(1000.), px(700.)), cx);
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx: &mut Context<Preview>| {
            cx.observe(&state, |_, _, cx| cx.notify()).detach();
            let channel = state.read(cx).current_channel().unwrap_or_default();
            let (kind, arg) = what
                .split_once(' ')
                .map(|(a, b)| (a.to_owned(), b.to_owned()))
                .unwrap_or((what.clone(), String::new()));
            let body: Option<gpui::AnyView> = match kind.as_str() {
                "search" | "pins" => {
                    let q = if kind == "pins" {
                        search::Query::Pins
                    } else {
                        search::Query::Text(arg.clone())
                    };
                    let results = cx.new(|cx| {
                        search::SearchResults::new(state.clone(), channel.clone(), q, cx)
                    });
                    let title = if kind == "pins" {
                        t("Pinned messages")
                    } else {
                        t("Search results")
                    }
                    .into_owned();
                    let glyph = if kind == "pins" {
                        "push-pin"
                    } else {
                        "magnifying-glass"
                    };
                    Some(
                        cx.new(|_| Framed {
                            glyph,
                            title,
                            body: results.into(),
                        })
                        .into(),
                    )
                }
                "searchbox" => {
                    let st = state.clone();
                    let ch = channel.clone();
                    Some(
                        cx.new(|cx| search::SearchBox::new(st, ch, String::new(), window, cx))
                            .into(),
                    )
                }
                "threads" => {
                    let list = cx.new(|cx| {
                        threads::ThreadsPanel::new(state.clone(), channel.clone(), window, cx)
                    });
                    Some(
                        cx.new(|_| Framed {
                            glyph: "chat-circle",
                            title: t("Threads").into_owned(),
                            body: list.into(),
                        })
                        .into(),
                    )
                }
                "thread" => Some(
                    cx.new(|cx| threads::ThreadBeside::new(state.clone(), arg.clone(), window, cx))
                        .into(),
                ),
                "forum" => {
                    let ch = if arg.is_empty() {
                        channel.clone()
                    } else {
                        arg.clone()
                    };
                    Some(
                        cx.new(|cx| {
                            crate::ui::forum::ForumView::new(state.clone(), ch, window, cx)
                        })
                        .into(),
                    )
                }
                // every text style a message can have (ui/markdown.rs)
                "markdown" => Some(crate::ui::markdown::dev_preview(
                    state.clone(),
                    arg.clone(),
                    cx,
                )),
                // bot cards with text and live progress bars (ui/progress_bar.rs),
                // local only, never sent
                "embed-progress" => {
                    Some(crate::ui::embeds::dev_progress_preview(state.clone(), cx))
                }
                "embed-narrow" => Some(crate::ui::embeds::dev_narrow_preview(state.clone(), cx)),
                "embed-cards" => Some(crate::ui::embeds::dev_cards_preview(state.clone(), cx)),
                "interactions" => Some(crate::ui::interactions::dev_preview(
                    state.clone(),
                    channel.clone(),
                    window,
                    cx,
                )),
                _ => None,
            };
            Preview {
                state: state.clone(),
                what: what.clone(),
                body,
            }
        });
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    })
    .detach();

    struct Framed {
        glyph: &'static str,
        title: String,
        body: gpui::AnyView,
    }
    impl Render for Framed {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            row().size_full().child(div().flex_1()).child(side_panel(
                "preview",
                self.glyph,
                self.title.clone(),
                t("Close").into_owned(),
                |_, _, _| {},
                None,
                self.body.clone().into_any_element(),
            ))
        }
    }
}
