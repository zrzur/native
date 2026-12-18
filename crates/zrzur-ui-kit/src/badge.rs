//! `components/design/Badge.tsx` (large: 18 high, at least 18 wide,
//! padding 0 5, a pill, accent fill with `--z-on-accent` text 11px bold;
//! small: an 8px dot), `Unreads.tsx` (a 10px circle: with mentions the
//! `--z-mention-badge` count, 10px semibold, smaller for 2 and 3 digits,
//! "99+" over 99; unread only: the `--z-unread` dot) and `UserStatus.tsx`
//! (the presence shapes of `Masks.tsx`: online a dot, idle a crescent,
//! busy a dot with a bar cut out, focus a ring around a dot, offline and
//! invisible a ring).

use gpui::{
    App, FontWeight, Hsla, Img, IntoElement, ParentElement, SharedString, Styled, div, img, px,
};

use super::{
    icon::{cached, css_hex},
    tokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BadgeSize {
    #[default]
    Large,
    Small,
}

/// `<Badge>`: a count or a word on the accent, or a dot.
pub struct Badge;

impl Badge {
    pub fn large(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
        let t = tokens(cx);
        div()
            .flex_none()
            .h(px(18.))
            .min_w(px(18.))
            .px(px(5.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.accent_fill)
            .text_color(t.on_accent)
            .text_size(px(11.))
            .line_height(px(18.))
            .font_weight(FontWeight::BOLD)
            .child(text.into())
    }
    pub fn small(cx: &App) -> gpui::Div {
        div()
            .flex_none()
            .size(px(8.))
            .rounded_full()
            .bg(tokens(cx).accent_fill)
    }
    /// With a colour of its own (`--md-sys-color-error` style badges).
    pub fn colored(text: impl Into<SharedString>, bg: Hsla, fg: Hsla, cx: &App) -> gpui::Div {
        Self::large(text, cx).bg(bg).text_color(fg)
    }
}

/// (lane detailA) A badge with a cut-out ring in the surface colour (the
/// web's `box-shadow: 0 0 0 Npx <surface>` or SVG holepunch). GPUI paints a
/// border over the fill, and the fill's anti-aliased edge then shows as a
/// second thin outline outside the ring; here the ring is its own pill of
/// the surface colour with the badge inside it, so there is one clean edge.
/// `badge` is the inner pill (its size without the ring); the result is
/// `ring` px larger on every side: place it with `top/end = web offset - ring`.
pub fn ringed(badge: gpui::Div, ring: f32, surface: Hsla) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .p(px(ring))
        .bg(surface)
        .child(badge.rounded_full())
}

/// A count pill (mentions, requests): `h` px high, at least `h` wide,
/// `pad` px at the sides, white `size` px bold text on `fill`.
pub fn count_pill(text: impl Into<SharedString>, fill: Hsla, h: f32, pad: f32, size: f32) -> gpui::Div {
    div()
        .flex_none()
        .min_w(px(h))
        .h(px(h))
        .px(px(pad))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(fill)
        .text_color(gpui::white())
        .text_size(px(size))
        .line_height(px(size))
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}

/// `<Unreads size>`: a circle `size` px across (the 10-unit SVG of
/// Unreads.tsx scaled), the mention count in it, or the unread dot.
pub struct Unreads;

impl Unreads {
    /// `count` mentions, `unread` messages; None when there is nothing.
    pub fn new(count: u32, unread: bool, size: f32, cx: &App) -> Option<gpui::Div> {
        Self::with_id(None, count, unread, size, cx)
    }

    /// (lane pagesx) With an id the count rolls when it changes (`<RollingCount>`
    /// inside `UnreadCounter`, under 100 only); the id names the counter
    /// (one per server or channel).
    pub fn with_id(id: Option<&str>, count: u32, unread: bool, size: f32, cx: &App) -> Option<gpui::Div> {
        let t = tokens(cx);
        let dot = div()
            .flex_none()
            .size(px(size))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center();
        if count > 0 {
            let text = if count > 99 {
                "99+".to_string()
            } else {
                count.to_string()
            };
            let scale = match text.len() {
                1 => 1.,
                2 => 0.7,
                _ => 0.55,
            };
            let face: gpui::AnyElement = match id.filter(|_| count < 100) {
                Some(id) => crate::rolling::rolling_count(
                    &format!("unreads:{id}"),
                    u64::from(count),
                    size * scale,
                    size,
                    t.on_mention_badge,
                    cx,
                ),
                None => text.into_any_element(),
            };
            return Some(
                dot.bg(t.mention_badge)
                    .text_color(t.on_mention_badge)
                    .text_size(px(size * scale))
                    .line_height(px(size))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(face),
            );
        }
        unread.then(|| dot.bg(t.unread))
    }
}

/// A presence (`Presence` of the API, plus focus).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Presence {
    Online,
    Idle,
    Busy,
    Focus,
    Invisible,
    #[default]
    Offline,
}

impl Presence {
    pub fn from_api(s: &str) -> Self {
        match s {
            "Online" => Presence::Online,
            "Idle" => Presence::Idle,
            "Busy" => Presence::Busy,
            "Focus" => Presence::Focus,
            "Invisible" => Presence::Invisible,
            _ => Presence::Offline,
        }
    }
    pub fn color(self, cx: &App) -> Hsla {
        let t = tokens(cx);
        match self {
            Presence::Online => t.presence_online,
            Presence::Idle => t.presence_idle,
            Presence::Busy => t.presence_dnd,
            Presence::Focus => t.presence_focus,
            Presence::Invisible | Presence::Offline => t.presence_offline,
        }
    }
    /// The msgid of its name.
    pub fn label(self) -> &'static str {
        match self {
            Presence::Online => "Online",
            Presence::Idle => "Idle",
            Presence::Busy => "Busy",
            Presence::Focus => "Focus",
            Presence::Invisible => "Invisible",
            Presence::Offline => "Offline",
        }
    }
}

/// The presence shape in a 10×10 box: `Masks.tsx` moved from the 32 box
/// (the dot is `cx=27 cy=27 r=5`) to 0..10, so 1:1 with the web: offline
/// and invisible a ring r5−r3; idle the dot minus a circle r4 at (3,3);
/// busy the dot minus a bar 6×2 with square ends; focus a ring r5−r4
/// around a centre dot r2; online the plain dot.
pub fn presence_svg(p: Presence, color: Hsla) -> String {
    let (c, a) = css_hex(color);
    let body = match p {
        Presence::Online => format!(r#"<circle cx="5" cy="5" r="5" fill="{c}"/>"#),
        Presence::Idle => format!(
            r##"<mask id="m"><rect width="10" height="10" fill="#fff"/><circle cx="3" cy="3" r="4" fill="#000"/></mask><circle cx="5" cy="5" r="5" fill="{c}" mask="url(#m)"/>"##
        ),
        Presence::Busy => format!(
            r##"<mask id="m"><rect width="10" height="10" fill="#fff"/><rect x="2" y="4" width="6" height="2" fill="#000"/></mask><circle cx="5" cy="5" r="5" fill="{c}" mask="url(#m)"/>"##
        ),
        Presence::Focus => format!(
            r#"<circle cx="5" cy="5" r="4.5" fill="none" stroke="{c}" stroke-width="1"/><circle cx="5" cy="5" r="2" fill="{c}"/>"#
        ),
        Presence::Invisible | Presence::Offline => {
            format!(r#"<circle cx="5" cy="5" r="4" fill="none" stroke="{c}" stroke-width="2"/>"#)
        }
    };
    // drawn at 64 px so a profile's 16 px dot stays sharp at 2x and more
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 10 10" opacity="{a}">{body}</svg>"#
    )
}

/// `<UserStatus status size>`: the presence shape, `size` px.
pub fn user_status(p: Presence, size: f32, cx: &App) -> Img {
    user_status_in(p, p.color(cx), size)
}

/// The presence shape in a given colour (for callers with their own
/// palette and no `App` at hand).
pub fn user_status_in(p: Presence, color: Hsla, size: f32) -> Img {
    let (c, a) = css_hex(color);
    img(cached(format!("presence|{p:?}|{c}|{a}"), || {
        presence_svg(p, color)
    }))
    .size(px(size))
    .flex_none()
}

/// Kept for the re-export name: `UserStatus::new(presence, size, cx)`.
pub struct UserStatus;

impl UserStatus {
    pub fn new(p: Presence, size: f32, cx: &App) -> impl IntoElement {
        user_status(p, size, cx)
    }
}
