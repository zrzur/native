//! Profile badges (`profiles/badges/*`: catalog, `BadgeGlyph`, `BadgeMark`,
//! `useBadgeText`). The art is the web's version 2 (`badgeArt.ts`), copied
//! into `assets/badges/` as 48 px SVGs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, Image, ImageFormat, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, img, prelude::FluentBuilder, px,
};
use zrzur_core::models as v0;
use zrzur_i18n::t;

/// (id, bit, priority, retired). `BADGES` of `catalog.ts`.
const BADGES: &[(&str, u32, u32, bool)] = &[
    ("founder", 16, 5, false),
    ("staff", 262144, 10, false),
    ("developer", 1, 20, false),
    ("platform_moderator", 32, 25, false),
    ("partner", 524288, 30, false),
    ("super_creator", 8192, 40, false),
    ("content_creator", 268435456, 44, false),
    ("creator", 4096, 45, false),
    ("verified_server_owner", 16777216, 46, true),
    ("verified_bot_developer", 33554432, 47, false),
    ("elite_bug_hunter", 32768, 50, false),
    ("community_helper", 134217728, 52, false),
    ("bug_hunter", 16384, 55, false),
    ("big_community", 8388608, 57, false),
    ("community_builder", 4194304, 58, false),
    ("beta_tester", 65536, 60, false),
    ("beta_veteran", 131072, 65, false),
    ("plus", 2048, 70, false),
    ("early_supporter", 4, 75, false),
    ("early_adopter", 256, 80, false),
    ("translator", 2, 90, true),
    ("responsible_disclosure", 8, 91, true),
    ("supporter", 64, 92, true),
    ("reserved_1", 512, 94, true),
    ("reserved_2", 1024, 95, true),
];

const ONE_YEAR: u32 = 1048576;
const THREE_YEARS: u32 = 2097152;
const MAX_YEARS: i64 = 10;

macro_rules! art {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_str!(concat!("../../../assets/badges/", $id, ".svg")))),*]
    };
}

const ART: &[(&str, &str)] = art!(
    "beta_tester",
    "beta_veteran",
    "big_community",
    "bot_verified",
    "bug_hunter",
    "community_builder",
    "community_helper",
    "content_creator",
    "creator",
    "developer",
    "early_adopter",
    "early_supporter",
    "elite_bug_hunter",
    "founder",
    "one_year",
    "partner",
    "platform_moderator",
    "plus",
    "reserved_1",
    "reserved_2",
    "responsible_disclosure",
    "server_official",
    "server_owner",
    "server_verified",
    "staff",
    "super_creator",
    "supporter",
    "three_years",
    "translator",
    "verified_bot_developer",
    "verified_server_owner",
    "years_10",
    "years_2",
    "years_4",
    "years_5",
    "years_6",
    "years_7",
    "years_8",
    "years_9",
);

/// Full calendar years since `created_ms` (UTC; `fullYears`).
fn full_years(created_ms: i64, now_ms: i64) -> i64 {
    use chrono::{Datelike, TimeZone, Timelike, Utc};
    if now_ms <= created_ms {
        return 0;
    }
    let (Some(made), Some(now)) = (
        Utc.timestamp_millis_opt(created_ms).single(),
        Utc.timestamp_millis_opt(now_ms).single(),
    ) else {
        return 0;
    };
    let mut years = (now.year() - made.year()) as i64;
    let leap = |y: i32| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let mut day = made.day();
    if made.month() == 2 && day == 29 && !leap(now.year()) {
        day = 28;
    }
    let before = now.month() < made.month()
        || (now.month() == made.month()
            && (now.day() < day
                || (now.day() == day
                    && now.num_seconds_from_midnight() < made.num_seconds_from_midnight())));
    if before {
        years -= 1;
    }
    years.max(0)
}

/// `anniversaryYears` then `anniversaryBadge`.
fn anniversary(bits: u32, created_ms: Option<i64>) -> Option<String> {
    if bits & ONE_YEAR == 0 {
        return None;
    }
    let three = bits & THREE_YEARS != 0;
    let counted = created_ms
        .map(|c| full_years(c, chrono::Utc::now().timestamp_millis()))
        .unwrap_or(0);
    let (low, high) = if three { (3, MAX_YEARS) } else { (1, 2) };
    let years = counted.max(low).min(high);
    Some(match years {
        1 => "one_year".into(),
        3 => "three_years".into(),
        n => format!("years_{n}"),
    })
}

/// `profileBadgeIds`: a person's badges, most important first; bots none.
pub fn badge_ids(user: &v0::User) -> Vec<String> {
    if user.bot.is_some() {
        return vec![];
    }
    let created = Some(crate::ui::time::ulid_ms(&user.id)).filter(|ms| *ms > 0);
    let mut list: Vec<(u32, String)> = BADGES
        .iter()
        .filter(|(_, bit, ..)| user.badges & bit != 0)
        .map(|(id, _, prio, _)| (*prio, (*id).to_owned()))
        .collect();
    if let Some(id) = anniversary(user.badges, created) {
        list.push((if id == "one_year" { 83 } else { 82 }, id));
    }
    list.sort_by_key(|(p, _)| *p);
    list.into_iter().map(|(_, id)| id).collect()
}

/// `useBadgeText`: the badge's name and one line about it.
pub fn text(id: &str) -> (String, String) {
    let (n, d) = match id {
        "founder" => ("Zrzur Founder", "Founded Zrzur."),
        "staff" => (
            "Zrzur Staff",
            "A member of the official Zrzur team. Server moderators don't get this badge.",
        ),
        "developer" => ("Zrzur Developer", "Builds Zrzur itself."),
        "platform_moderator" => ("Platform Moderator", "Keeps Zrzur safe for everyone."),
        "partner" => (
            "Zrzur Partner",
            "An established community with long-term activity, quality and responsible moderation.",
        ),
        "super_creator" => (
            "Super Creator",
            "An outstanding Zrzur Designs creator, chosen by the team.",
        ),
        "creator" => (
            "Creator",
            "Designs and publishes profile designs in Zrzur Designs.",
        ),
        "content_creator" => (
            "Content Creator",
            "Awarded to established creators of original, high-quality content who meet Zrzur's verification and quality standards.",
        ),
        "elite_bug_hunter" => (
            "Elite Bug Hunter",
            "Exceptional bug and security contributions, recognised by the team.",
        ),
        "bug_hunter" => (
            "Bug Hunter",
            "Found a real bug that the Zrzur team verified.",
        ),
        "beta_tester" => ("Beta Tester", "Tries Zrzur features before everyone else."),
        "beta_veteran" => (
            "Beta Veteran",
            "Completed a Zrzur beta cycle with real contributions.",
        ),
        "plus" => (
            "Zrzur Feather",
            "Supports Zrzur with an active Feather subscription.",
        ),
        "early_supporter" => ("Early Supporter", "Supported Zrzur in its early days."),
        "early_adopter" => ("Early Adopter", "Joined Zrzur in its first days."),
        "one_year" => ("One Year on Zrzur", "Has been on Zrzur for a year."),
        "years_2" => ("Two Years on Zrzur", "Has been on Zrzur for two years."),
        "three_years" => ("Three Years on Zrzur", "Has been on Zrzur for three years."),
        "years_4" => ("Four Years on Zrzur", "Has been on Zrzur for four years."),
        "years_5" => ("Five Years on Zrzur", "Has been on Zrzur for five years."),
        "years_6" => ("Six Years on Zrzur", "Has been on Zrzur for six years."),
        "years_7" => ("Seven Years on Zrzur", "Has been on Zrzur for seven years."),
        "years_8" => ("Eight Years on Zrzur", "Has been on Zrzur for eight years."),
        "years_9" => ("Nine Years on Zrzur", "Has been on Zrzur for nine years."),
        "years_10" => ("Ten Years on Zrzur", "Has been on Zrzur for ten years."),
        "community_builder" => (
            "Community Builder",
            "Owns a server that reached 100 genuine human members.",
        ),
        "big_community" => (
            "Big Community",
            "Owns a server that reached 1,000 genuine human members.",
        ),
        "verified_server_owner" => (
            "Verified Server Owner",
            "Owns a server the Zrzur team verified.",
        ),
        "verified_bot_developer" => (
            "Verified Bot Developer",
            "Owns or develops a bot that passed Zrzur's verification review.",
        ),
        "community_helper" => ("Community Helper", "Helped people with support."),
        "translator" => ("Translator", "Helped translate Zrzur."),
        "responsible_disclosure" => (
            "Responsible Disclosure",
            "Reported a security issue responsibly.",
        ),
        "supporter" => ("Supporter", "Supported Zrzur."),
        "reserved_1" | "reserved_2" => ("Special badge", "A one-off badge."),
        "server_owner" => ("Server owner", "Owns this server."),
        "server_official" => ("Official Zrzur server", "Run by the Zrzur team."),
        "server_verified" => (
            "Verified server",
            "The Zrzur team confirmed who runs this server.",
        ),
        "bot_verified" => ("Verified bot", "The Zrzur team reviewed this bot."),
        other => return (other.to_owned(), String::new()),
    };
    (t(n).into_owned(), t(d).into_owned())
}

/// `BadgeMark` `mode`: `art` only the picture; `hover` a tooltip on hover;
/// `press` its own control (24 px target, brighter on hover, darker pressed).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeMode {
    Art,
    Hover,
    Press,
}

/// `BadgeMark` `state`: `locked` not earned yet; `quiet` hidden from the
/// profile, or in the past.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeState {
    Locked,
    Quiet,
}

/// The CSS filter drawn into the art.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Plain,
    /// `[data-state='locked']`: grayscale(0.85) brightness(0.9)
    Locked,
    /// `[data-state='quiet']`: grayscale(0.7)
    Quiet,
    /// pressable `_hover`: brightness(1.15)
    Hover,
    /// pressable `_active`: brightness(0.9)
    Active,
}

impl Look {
    fn key(self) -> &'static str {
        match self {
            Look::Plain => "",
            Look::Locked => "|locked",
            Look::Quiet => "|quiet",
            Look::Hover => "|hover",
            Look::Active => "|active",
        }
    }

    /// (grayscale amount, brightness)
    fn filter(self) -> Option<(f32, f32)> {
        match self {
            Look::Plain => None,
            Look::Locked => Some((0.85, 0.9)),
            Look::Quiet => Some((0.7, 1.)),
            Look::Hover => Some((0., 1.15)),
            Look::Active => Some((0., 0.9)),
        }
    }
}

/// `grayscale(g) brightness(b)` as one `feColorMatrix` (Filter Effects 1,
/// in sRGB like CSS filters).
fn filter_matrix(g: f32, b: f32) -> String {
    let a = 1. - g;
    let rows = [
        [
            0.2126 + 0.7874 * a,
            0.7152 - 0.7152 * a,
            0.0722 - 0.0722 * a,
        ],
        [
            0.2126 - 0.2126 * a,
            0.7152 + 0.2848 * a,
            0.0722 - 0.0722 * a,
        ],
        [
            0.2126 - 0.2126 * a,
            0.7152 - 0.7152 * a,
            0.0722 + 0.9278 * a,
        ],
    ];
    let mut out = String::new();
    for r in rows {
        out.push_str(&format!("{} {} {} 0 0 ", r[0] * b, r[1] * b, r[2] * b));
    }
    out.push_str("0 0 0 1 0");
    out
}

thread_local! {
    static PICTURES: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// The art for a badge in one look; above 24 px drawn from a 96 px
/// document (GPUI rasterises SVG at 2x its own size: 4x at 48 px).
fn picture_look(id: &str, look: Look, big: bool) -> Option<Arc<Image>> {
    let svg = ART.iter().find(|(n, _)| *n == id)?.1;
    let key = format!("{id}{}{}", look.key(), if big { "|2x" } else { "" });
    Some(PICTURES.with(|p| {
        let mut p = p.borrow_mut();
        crate::ui::kit::icon::room(&mut p);
        p.entry(key)
            .or_insert_with(|| {
                let open_end = svg.find('>').map(|i| i + 1).unwrap_or(0);
                let body = svg[open_end..].trim_end().trim_end_matches("</svg>");
                let side = if big { 96 } else { 48 };
                let mut doc = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 48 48">"#);
                match look.filter() {
                    Some((g, b)) => doc.push_str(&format!(
                        r#"<defs><filter id="zlook" filterUnits="userSpaceOnUse" x="0" y="0" width="48" height="48" color-interpolation-filters="sRGB"><feColorMatrix type="matrix" values="{}"/></filter></defs><g filter="url(#zlook)">{body}</g>"#,
                        filter_matrix(g, b)
                    )),
                    None => doc.push_str(body),
                }
                doc.push_str("</svg>");
                Arc::new(Image::from_bytes(ImageFormat::Svg, doc.into_bytes()))
            })
            .clone()
    }))
}

/// The badge's picture (`BadgeGlyph`), cached.
pub fn picture(id: &str) -> Option<Arc<Image>> {
    picture_look(id, Look::Plain, false)
}

/// `BadgeGlyph` at a size, in a state (`locked`/`quiet` drawn into the art).
pub fn glyph(id: &str, size: f32, state: Option<BadgeState>) -> Option<gpui::Img> {
    let look = match state {
        Some(BadgeState::Locked) => Look::Locked,
        Some(BadgeState::Quiet) => Look::Quiet,
        None => Look::Plain,
    };
    Some(
        img(picture_look(id, look, size > 24.)?)
            .size(px(size))
            .flex_none(),
    )
}

/// `BadgeTip`: the name (13/600) over the description (12/16, secondary),
/// 2 px apart, at most 240 wide, in the tooltip's sheet.
struct BadgeTip {
    name: SharedString,
    line: SharedString,
    serial: usize,
    /// (lane profile) inside a profile: its frosted glass and inks
    look: Option<super::glass::FloatLook>,
}

static TIP_SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl gpui::Render for BadgeTip {
    fn render(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        use crate::ui::home_kit::start;
        let t = crate::ui::kit::tokens(cx);
        let body = gpui_component::v_flex()
            .max_w(px(240.))
            .gap(px(2.))
            .child(
                start(div())
                    .text_size(px(13.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(crate::ui::dir_text::says(&self.name)),
            )
            .when(!self.line.is_empty(), |d| {
                d.child(
                    start(div())
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .font_weight(gpui::FontWeight::NORMAL)
                        .text_color(self.look.map_or(t.fg_secondary, |l| l.ink2))
                        .child(crate::ui::dir_text::says(&self.line)),
                )
            });
        // the kit tooltip's sheet (`TooltipBase`) and placement: top, 5 px off;
        // (lane profile) in a profile, its glass
        let card = match self.look {
            Some(look) => super::glass::float_sheet(look, t.radius)
                .max_w(px(260.))
                .py(px(6.))
                .px(px(10.))
                .text_size(px(13.))
                .line_height(px(20.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .child(body),
            None => div()
                .max_w(px(260.))
                .py(px(6.))
                .px(px(10.))
                .rounded(px(t.radius))
                .text_size(px(13.))
                .line_height(px(20.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(t.fg_primary)
                .bg(t.popover_bg)
                .border_1()
                .border_color(t.popover_border)
                .shadow(t.popover_lift())
                .child(body),
        };
        let m = window.mouse_position();
        let band = gpui::Bounds::new(gpui::point(m.x, m.y - px(12.)), gpui::size(px(0.), px(24.)));
        div().size_0().child(
            gpui::anchored()
                .attach(band, gpui::Anchor::TopCenter)
                .anchor(gpui::Anchor::BottomCenter)
                .offset(gpui::point(px(0.), px(-crate::ui::kit::tooltip::TIP_GAP)))
                .snap_to_window_with_margin(px(8.))
                .child(crate::ui::kit::motion::enter(
                    card,
                    ("badge-tip", self.serial),
                    crate::ui::kit::motion::MotionArea::Tooltips,
                    cx,
                )),
        )
    }
}

/// The tooltip builder for a badge (`BadgeTextTip`).
pub fn tip(id: &str) -> impl Fn(&mut gpui::Window, &mut gpui::App) -> gpui::AnyView + 'static {
    let (name, line) = text(id);
    let (name, line): (SharedString, SharedString) = (name.into(), line.into());
    let look = super::glass::float_look();
    move |_, cx| {
        let serial = TIP_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        gpui::AppContext::new(cx, |_| BadgeTip {
            name: name.clone(),
            line: line.clone(),
            serial,
            look,
        })
        .into()
    }
}

/// `BadgeMark`: the one way to show a badge. Unknown ids draw nothing.
pub fn badge_mark(
    id: &str,
    size: f32,
    mode: BadgeMode,
    state: Option<BadgeState>,
    key: &str,
) -> Option<AnyElement> {
    let art = glyph(id, size, state)?;
    // `[data-state]`: 0.6 opacity over the filtered art
    let faded = state.is_some();
    let el_id = SharedString::from(format!("badge-{key}-{id}"));
    Some(match mode {
        BadgeMode::Art => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(size))
            .when(faded, |d| d.opacity(0.6))
            .child(art)
            .into_any_element(),
        BadgeMode::Hover => div()
            .id(el_id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(size))
            .when(faded, |d| d.opacity(0.6))
            .tooltip(tip(id))
            .child(art)
            .into_any_element(),
        BadgeMode::Press => {
            // pressable: at least a 24 px target, brighter on hover
            // (brightness 1.15), darker while pressed (0.9)
            let group = SharedString::from(format!("badge-press-{key}-{id}"));
            let big = size > 24.;
            let layer = |look: Look| {
                picture_look(id, look, big).map(|p| {
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .opacity(0.)
                        .child(img(p).size(px(size)))
                })
            };
            let (hover, active) = if state.is_none() {
                (layer(Look::Hover), layer(Look::Active))
            } else {
                (None, None)
            };
            let g_hover = group.clone();
            let g_active = group.clone();
            let active_id = SharedString::from(format!("badge-active-{key}-{id}"));
            div()
                .id(el_id)
                .group(group)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(size.max(24.)))
                .rounded_full()
                .cursor_pointer()
                // `_focusVisible`: a Tab stop with the focus ring (kit/focus.rs);
                // a mouse press leaves the focus where it is, as on buttons
                .tab_index(0)
                .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
                .focus_visible({
                    let ring = crate::ui::frame::tok::current().focus;
                    move |s| s.shadow(crate::ui::kit::surface::focus_ring(ring))
                })
                .when(faded, |d| d.opacity(0.6))
                .tooltip(tip(id))
                .child(art)
                .children(hover.map(|l| l.group_hover(g_hover, |s| s.opacity(1.))))
                .children(active.map(|l| l.id(active_id).group_active(g_active, |s| s.opacity(1.))))
                .into_any_element()
        }
    })
}

/// `BadgeMark mode="press"` (the profile's badge row).
pub fn mark(id: &str, size: f32, key: &str) -> Option<AnyElement> {
    badge_mark(id, size, BadgeMode::Press, None, key)
}

/// `BadgeMark mode="hover"` (member rows, the server header, cards).
pub fn mark_hover(id: &str, size: f32, key: &str) -> Option<AnyElement> {
    badge_mark(id, size, BadgeMode::Hover, None, key)
}
