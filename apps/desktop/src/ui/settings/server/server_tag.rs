//! Server tag (proposal 0025), ported from the web's
//! `ServerTagSettings.tsx` (turn the tag on, then its text, badge and
//! colour, and managing it), `ServerTagPreview.tsx` (the live preview
//! beside it), `serverTagLabels.tsx` (badge and group names) and the pill
//! and badge of `profiles/ServerTag.tsx` / `ServerTagBadge.tsx`.
//!
//! The rules and routes are those of `components/client/serverTags.ts`
//! (ported in `zrzur-logic/src/client/server_tags.rs`, which the desktop app
//! does not link; the few pieces this page needs are copied here). The
//! badge drawings are in [`pixels`].
//!
//! "Give Wings" opens the web's `supercharge_server` modal, which the
//! native app does not have yet: the button is drawn but does nothing.

mod pixels;

use crate::ui::side::Side as _;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, Hsla, Image, ImageFormat,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, linear_color_stop,
    linear_gradient, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args, t_ctx};

use super::layout::{
    self, Need, SaveBar, anchor, box_bg, error_text, field, missing, page_stack, success,
    with_aside,
};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::colors;
use crate::ui::settings::parts::{self, Variant, hrow, text};

// ------------------------------------------------------------- the rules

/// The longest tag (`SERVER_TAG_MAX`)
pub const SERVER_TAG_MAX: usize = 4;
const SYMBOLS: &str = "!?&+-_.#@$*^~=:";
const PERK_SERVER_TAG: &str = "server_tag";

/// The base badges (the team badges, `TEAM_BADGES`), in order
const BASE_BADGES: &[&str] = &[
    "sword",
    "shield",
    "crown",
    "flame",
    "star",
    "bolt",
    "skull",
    "dragon",
    "wolf",
    "falcon",
    "lion",
    "bird",
    "trophy",
    "target",
    "rocket",
    "gem",
    "heart",
    "moon",
    "sun",
    "leaf",
    "wave",
    "mountain",
    "ghost",
    "controller",
];

/// The badges beyond the base ones, in groups (`SERVER_TAG_GROUPS`)
const GROUPS: &[(&str, &[&str])] = &[
    (
        "animals",
        &[
            "cat",
            "dog",
            "rabbit",
            "hamster",
            "fox",
            "panda",
            "owl",
            "parrot",
            "duck",
            "penguin",
            "frog",
            "turtle",
            "fish",
            "whale",
            "shark",
            "octopus",
            "beetle",
            "spider",
            "butterfly",
            "snail",
            "bee",
            "ant",
        ],
    ),
    (
        "food",
        &[
            "rose",
            "tulip",
            "cactus",
            "mushroom",
            "clover",
            "tree",
            "apple",
            "cherry",
            "watermelon",
            "pizza",
            "burger",
            "donut",
            "cake",
            "icecream",
            "coffee",
        ],
    ),
    (
        "things",
        &[
            "medal",
            "laurel",
            "ring",
            "coin",
            "key",
            "sparkles",
            "dice",
            "note",
            "headphones",
            "guitar",
            "book",
            "camera",
            "palette",
            "balloon",
            "bulb",
            "hourglass",
            "bell",
            "feather",
        ],
    ),
    ("sky", &["planet", "comet", "rainbow", "cloud", "umbrella"]),
];

/// The colours offered after the badge's own one (`SERVER_TAG_COLOURS`)
const COLOURS: &[&str] = &[
    "#ff6fae", "#ff9a3c", "#ffc531", "#57c28b", "#6aa7c4", "#8a6cff", "#b07cff", "#d68fc9",
    "#ef7a6e", "#c49a6c", "#a8ad7e", "#b89aa8", "#a9a9b3",
];

fn is_tag_char(c: char) -> bool {
    c.is_ascii_uppercase()
        || c.is_ascii_digit()
        || ('\u{0621}'..='\u{064A}').contains(&c)
        || ('\u{0660}'..='\u{0669}').contains(&c)
        || SYMBOLS.contains(c)
}

/// `normaliseServerTag`: no spaces, capitals.
pub fn normalise_server_tag(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{FEFF}')
        .collect::<String>()
        .to_uppercase()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Problem {
    Length,
    Characters,
}

/// `serverTagProblem`
fn tag_problem(value: &str) -> Option<Problem> {
    let chars: Vec<char> = normalise_server_tag(value).chars().collect();
    if chars.is_empty() || chars.len() > SERVER_TAG_MAX {
        return Some(Problem::Length);
    }
    (!chars.iter().all(|c| is_tag_char(*c))).then_some(Problem::Characters)
}

/// `isTagColour`: `#rrggbb`
pub fn is_tag_colour(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn badge_entry(name: &str) -> &'static (&'static str, &'static str, &'static str) {
    pixels::BADGES
        .iter()
        .find(|b| b.0 == name)
        .or_else(|| pixels::BADGES.iter().find(|b| b.0 == "shield"))
        .expect("shield badge")
}

/// `serverTagBadgeOf`: a badge the app can draw, else the shield.
pub fn badge_of(name: &str) -> &'static str {
    badge_entry(name).0
}

/// `naturalBadgeColour`: a badge's own colour.
pub fn natural_colour(name: &str) -> &'static str {
    badge_entry(name).1
}

fn hex_rgb(hex: &str) -> (u8, u8, u8) {
    let ch = |at: usize| u8::from_str_radix(hex.get(at..at + 2).unwrap_or("00"), 16).unwrap_or(0);
    (ch(1), ch(3), ch(5))
}

/// `mix`: `#rrggbb` moved towards another colour by `amount`.
fn mix(from: &str, to: &str, amount: f32) -> String {
    let (a, b) = (hex_rgb(from), hex_rgb(to));
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * amount).round() as u8;
    format!("#{:02x}{:02x}{:02x}", m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

fn hsla_of(hex: &str) -> Hsla {
    let (r, g, b) = hex_rgb(hex);
    gpui::rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32).into()
}

thread_local! {
    static BADGES: RefCell<HashMap<(String, String), Arc<Image>>> = RefCell::new(HashMap::new());
}

/// `ServerTagBadge`: the 16 × 16 pixel drawing, its body in the tag's
/// colour (a light and a dark tone worked out from it). Drawn once per
/// badge and colour, as an SVG image.
pub fn badge_image(name: &str, colour: Option<&str>) -> Arc<Image> {
    let (badge, own, runs) = *badge_entry(name);
    let main = colour
        .filter(|c| is_tag_colour(c))
        .map(str::to_lowercase)
        .unwrap_or_else(|| own.to_owned());
    BADGES.with(|cache| {
        let mut c = cache.borrow_mut();
        crate::ui::kit::icon::room(&mut c);
        c.entry((badge.to_owned(), main.clone()))
            .or_insert_with(|| {
                let (m0, m2) = (mix(&main, "#ffffff", 0.42), mix(&main, "#000000", 0.38));
                let mut svg = String::from(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 16 16" shape-rendering="crispEdges">"#,
                );
                for run in runs.split(';') {
                    let mut it = run.split(',');
                    let (Some(y), Some(x), Some(w), Some(key)) = (it.next(), it.next(), it.next(), it.next()) else { continue };
                    let fill = match key {
                        "m0" => m0.as_str(),
                        "m1" => main.as_str(),
                        "m2" => m2.as_str(),
                        "o" => "#140f1c",
                        other => other,
                    };
                    svg.push_str(&format!(r#"<rect x="{x}" y="{y}" width="{w}" height="1" fill="{fill}"/>"#));
                }
                svg.push_str("</svg>");
                Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
            })
            .clone()
    })
}

thread_local! {
    /// (lane profile) the badges as pixel-exact bitmaps, per badge, colour
    /// and size on screen in device pixels (a few kB each)
    static RASTERS: RefCell<HashMap<(&'static str, String, u32), Arc<gpui::RenderImage>>> = RefCell::new(HashMap::new());
}

/// (lane profile) `shape-rendering="crispEdges"` done by hand: the 16 × 16
/// drawing painted straight into a bitmap of exactly the badge's size on
/// screen (nearest pixel, no smoothing), so the pixels stay sharp at 100 %,
/// 125 %, 150 % and 200 % alike. The SVG route drew it at 128 px and let the
/// GPU shrink it, which blurred it at every scale that is not a power of two.
fn badge_raster(name: &str, colour: Option<&str>, device: u32) -> Arc<gpui::RenderImage> {
    let (badge, own, runs) = *badge_entry(name);
    let main = colour.filter(|c| is_tag_colour(c)).map(str::to_lowercase).unwrap_or_else(|| own.to_owned());
    let device = device.clamp(8, 256);
    RASTERS.with(|cache| {
        cache
            .borrow_mut()
            .entry((badge, main.clone(), device))
            .or_insert_with(|| {
                let (m0, m2) = (mix(&main, "#ffffff", 0.42), mix(&main, "#000000", 0.38));
                // the 16 × 16 cells, BGRA
                let mut cells = [[0u8; 4]; 256];
                for run in runs.split(';') {
                    let mut it = run.split(',');
                    let (Some(y), Some(x), Some(w), Some(key)) = (it.next(), it.next(), it.next(), it.next()) else { continue };
                    let (Ok(y), Ok(x), Ok(w)) = (y.trim().parse::<usize>(), x.trim().parse::<usize>(), w.trim().parse::<usize>()) else { continue };
                    let fill = match key {
                        "m0" => m0.as_str(),
                        "m1" => main.as_str(),
                        "m2" => m2.as_str(),
                        "o" => "#140f1c",
                        other => other,
                    };
                    let (r, g, b) = hex_rgb(fill);
                    for cx in x..(x + w).min(16) {
                        if y < 16 {
                            cells[y * 16 + cx] = [b, g, r, 255];
                        }
                    }
                }
                let n = device as usize;
                let mut buf = Vec::with_capacity(n * n * 4);
                for py in 0..n {
                    let cy = (py * 16) / n;
                    for px_ in 0..n {
                        let cx = (px_ * 16) / n;
                        buf.extend_from_slice(&cells[cy * 16 + cx]);
                    }
                }
                let frame = image::RgbaImage::from_raw(device, device, buf).expect("badge bitmap size");
                Arc::new(gpui::RenderImage::new(vec![image::Frame::new(frame)]))
            })
            .clone()
    })
}

/// The badge at a size: pixel-exact at the window's scale.
pub fn badge(name: &str, colour: Option<&str>, size: f32) -> impl IntoElement {
    let (name, colour) = (name.to_owned(), colour.map(str::to_owned));
    let source = move |window: &mut Window, _: &mut gpui::App| -> Option<Result<Arc<gpui::RenderImage>, gpui::ImageCacheError>> {
        let device = (size * window.scale_factor()).round().max(1.) as u32;
        Some(Ok(badge_raster(&name, colour.as_deref(), device)))
    };
    img(source).flex_none().size(px(size)).object_fit(ObjectFit::Fill)
}

/// A server tag's look (`ServerTag`)
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub tag: String,
    pub badge: String,
    pub colour: String,
}

impl Look {
    fn example(tag: &str, badge: &str) -> Self {
        Look {
            tag: tag.into(),
            badge: badge.into(),
            colour: natural_colour(badge).into(),
        }
    }
}

/// `ServerTag` (inert): the pill after a name. A calm neutral pill, the
/// badge in the tag's colour and the tag, left to right in every language.
pub fn pill(p: &Palette, look: &Look) -> impl IntoElement {
    pill_in(p.fg_primary, look)
}

/// (lane profile) [`pill`] in a given ink: a themed profile draws it in its
/// own light ink (`--z-fg-primary` there), the pill 8 % of it.
pub fn pill_in(ink: Hsla, look: &Look) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        // (lane badges) an inline-flex row follows the reading direction: the badge at the start
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .flex_none()
        .items_center()
        .gap(px(4.))
        .h(px(20.))
        // `paddingInline: 4px 7px`
        .map(|d| if crate::ui::is_rtl() { d.pr(px(4.)).pl(px(7.)) } else { d.pl(px(4.)).pr(px(7.)) })
        .rounded(px(6.))
        .bg(ink.opacity(0.08))
        .text_size(px(12.))
        // `lineHeight: 1` with the letters centred in the pill
        .line_height(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink)
        .whitespace_nowrap()
        .child(badge(&look.badge, Some(&look.colour), 16.))
        .child(look.tag.clone())
}

/// `serverTagOfServer`: the stored tag of a full server object.
fn tag_of_server(server: &Value) -> Option<Look> {
    let tag = server.get("tag").filter(|t| t.is_object())?;
    Some(Look {
        tag: tag.get("tag")?.as_str()?.to_owned(),
        badge: tag
            .get("badge")
            .and_then(Value::as_str)
            .unwrap_or("shield")
            .to_owned(),
        colour: tag
            .get("colour")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
    })
}

// ------------------------------------------------------------- labels

/// `useServerTagLabels().badge`
fn badge_label(value: &str) -> String {
    let team = |s: &'static str| t_ctx("team badge", s).into_owned();
    let own = |s: &'static str| t_ctx("server tag badge", s).into_owned();
    match value {
        "sword" => team("Sword"),
        "shield" => team("Shield"),
        "crown" => team("Crown"),
        "flame" => team("Flame"),
        "star" => team("Star"),
        "bolt" => team("Lightning"),
        "skull" => team("Skull"),
        "dragon" => team("Dragon"),
        "wolf" => team("Wolf"),
        "falcon" => team("Falcon"),
        "lion" => team("Lion"),
        "bird" => team("Bird"),
        "trophy" => team("Trophy"),
        "target" => team("Target"),
        "rocket" => team("Rocket"),
        "gem" => team("Gem"),
        "heart" => team("Heart"),
        "moon" => team("Moon"),
        "sun" => team("Sun"),
        "leaf" => team("Leaf"),
        "wave" => team("Wave"),
        "mountain" => team("Mountain"),
        "ghost" => team("Ghost"),
        "controller" => team("Controller"),
        "beetle" => own("Beetle"),
        "spider" => own("Spider"),
        "butterfly" => own("Butterfly"),
        "snail" => own("Snail"),
        "bee" => own("Bee"),
        "ant" => own("Ant"),
        "cat" => own("Cat"),
        "dog" => own("Dog"),
        "rabbit" => own("Rabbit"),
        "fish" => own("Fish"),
        "hamster" => own("Hamster"),
        "parrot" => own("Parrot"),
        "rose" => own("Rose"),
        "cactus" => own("Cactus"),
        "mushroom" => own("Mushroom"),
        "clover" => own("Clover"),
        "tulip" => own("Tulip"),
        "tree" => own("Tree"),
        "medal" => own("Medal"),
        "ring" => own("Ring"),
        "sparkles" => own("Sparkles"),
        "key" => own("Key"),
        "coin" => own("Coin"),
        "laurel" => own("Laurel"),
        "fox" => own("Fox"),
        "owl" => own("Owl"),
        "panda" => own("Panda"),
        "penguin" => own("Penguin"),
        "turtle" => own("Turtle"),
        "frog" => own("Frog"),
        "whale" => own("Whale"),
        "octopus" => own("Octopus"),
        "duck" => own("Duck"),
        "shark" => own("Shark"),
        "apple" => own("Apple"),
        "cherry" => own("Cherry"),
        "pizza" => own("Pizza"),
        "donut" => own("Donut"),
        "coffee" => own("Coffee"),
        "icecream" => own("Ice cream"),
        "watermelon" => own("Watermelon"),
        "burger" => own("Burger"),
        "cake" => own("Cake"),
        "dice" => own("Dice"),
        "note" => own("Music note"),
        "headphones" => own("Headphones"),
        "guitar" => own("Guitar"),
        "book" => own("Book"),
        "camera" => own("Camera"),
        "palette" => own("Palette"),
        "balloon" => own("Balloon"),
        "planet" => own("Planet"),
        "comet" => own("Comet"),
        "rainbow" => own("Rainbow"),
        "cloud" => own("Cloud"),
        "umbrella" => own("Umbrella"),
        "bulb" => own("Light bulb"),
        "hourglass" => own("Hourglass"),
        "bell" => own("Bell"),
        "feather" => own("Feather"),
        other => other.to_owned(),
    }
}

/// `useServerTagLabels().group`
fn group_label(id: &str) -> String {
    let g = |s: &'static str| t_ctx("badge group", s).into_owned();
    match id {
        "animals" => g("Animals"),
        "food" => g("Plants and food"),
        "things" => g("Things"),
        "sky" => g("Sky and weather"),
        other => other.to_owned(),
    }
}

/// `useServerTagLabels().perk`
fn perk_label(id: &str) -> String {
    if id == PERK_SERVER_TAG {
        t("Server tag").into_owned()
    } else {
        id.to_owned()
    }
}

// ------------------------------------------------------------- perks

/// `GET /servers/:id/perks`, as `read_perk_state` reads it.
#[derive(Clone, Debug, Default)]
struct Perks {
    chosen: Vec<String>,
    active: Vec<String>,
    /// The tag's price in Wings (free when the server names none)
    price: f64,
    free: f64,
}

fn read_perks(answer: &Value) -> Perks {
    let strings = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let num = |v: Option<&Value>| v.and_then(Value::as_f64);
    let price = answer
        .get("catalog")
        .and_then(Value::as_array)
        .and_then(|c| {
            c.iter()
                .find(|p| p.get("id").and_then(Value::as_str) == Some(PERK_SERVER_TAG))
        })
        .and_then(|p| num(p.get("wings")))
        .unwrap_or(0.);
    let wings = answer.get("wings");
    let count = num(wings.and_then(|w| w.get("count")))
        .or_else(|| num(answer.pointer("/supercharge/count")))
        .unwrap_or(0.);
    let used = num(wings.and_then(|w| w.get("used"))).unwrap_or(0.);
    let free = num(wings.and_then(|w| w.get("free"))).unwrap_or((count - used).max(0.));
    Perks {
        chosen: strings(answer.get("chosen")),
        active: strings(answer.get("active")),
        price,
        free,
    }
}

/// An API error as the server sent it (for the tag's own error types) and
/// in words.
fn error_parts(e: &zrzur_core::ApiError) -> (Value, String) {
    let value = match e {
        zrzur_core::ApiError::Server { error, .. } => {
            serde_json::to_value(&error.error_type).unwrap_or(Value::Null)
        }
        zrzur_core::ApiError::Status { body, .. } => {
            serde_json::from_str(body).unwrap_or(Value::Null)
        }
        _ => Value::Null,
    };
    (value, crate::errors::error_text(e))
}

// ------------------------------------------------------------- the page

pub struct ServerTagPage {
    state: Entity<AppState>,
    server: String,
    loaded: bool,
    stored: Option<Look>,
    perks: Perks,
    text: Entity<InputState>,
    badge: String,
    colour: String,
    busy: bool,
    error: Option<(Value, String)>,
    saved: bool,
    confirm_off: bool,
    /// Put this text in the field on the next frame (needs a window).
    refill: Option<String>,
    /// Ignore the field's own change while it is being filled.
    filling: bool,
}

impl ServerTagPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let text = cx.new(|cx| InputState::new(window, cx).placeholder("ZRZ"));
        // `onInput`: the field keeps the normalised text
        cx.observe_in(&text, window, |this: &mut Self, input, window, cx| {
            if this.filling {
                return;
            }
            let value = input.read(cx).value().to_string();
            let normal: String = normalise_server_tag(&value)
                .chars()
                .take(SERVER_TAG_MAX)
                .collect();
            if normal != value {
                this.filling = true;
                input.update(cx, |i, cx| i.set_value(normal, window, cx));
                this.filling = false;
            }
            this.saved = false;
            cx.notify();
        })
        .detach();
        // debug: `tag-on`, `tag-off`, `tag-text <t>`, `tag-badge <b>`,
        // `tag-colour <#hex>`, `tag-save`, `tag-reset`, `tag-remove`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "tag-on" => this.turn_on(cx),
                        "tag-off" => this.turn_off(cx),
                        "tag-text" => {
                            let v = cmd.arg.clone();
                            this.text.update(cx, |i, cx| i.set_value(v, window, cx));
                        }
                        "tag-badge" => this.pick_badge(cmd.arg.trim(), cx),
                        "tag-colour" => {
                            if is_tag_colour(cmd.arg.trim()) {
                                this.colour = cmd.arg.trim().to_lowercase();
                                cx.notify();
                            }
                        }
                        "tag-save" => this.save(cx),
                        "tag-reset" => this.fill(this.stored.clone(), cx),
                        "tag-remove" => this.remove(cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut page = Self {
            state,
            server,
            loaded: false,
            stored: None,
            perks: Perks::default(),
            text,
            badge: "shield".into(),
            colour: natural_colour("shield").into(),
            busy: false,
            error: None,
            saved: false,
            confirm_off: false,
            refill: None,
            filling: false,
        };
        page.load(cx);
        page.load_perks(cx);
        page
    }

    /// Run a call; the answer, or the error as sent and in words.
    fn call<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        fut: impl std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<T, (Value, String)>, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let r = match crate::runtime::run(fut).await {
                Ok(Ok(v)) => Ok(v),
                Ok(Err(e)) => Err(error_parts(&e)),
                Err(e) => Err((Value::Null, e.to_string())),
            };
            let _ = this.update(cx, |view, cx| done(view, r, cx));
        })
        .detach();
    }

    fn api(&self, cx: &gpui::App) -> Option<zrzur_core::Api> {
        self.state.read(cx).api.clone()
    }

    /// The stored tag (only the full server object carries it).
    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api(cx) else { return };
        let server = self.server.clone();
        self.call(
            cx,
            async move { api.server_json(&server).await },
            |this, r, cx| {
                this.loaded = true;
                let tag = r.ok().as_ref().and_then(tag_of_server);
                this.stored = tag.clone();
                this.fill(tag, cx);
            },
        );
    }

    fn load_perks(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.api(cx) else { return };
        let server = self.server.clone();
        self.call(
            cx,
            async move { api.server_perks::<Value>(&server).await },
            |this, r, cx| {
                if let Ok(v) = r {
                    this.perks = read_perks(&v);
                }
                cx.notify();
            },
        );
    }

    /// The draft from a stored tag, else a new one.
    fn fill(&mut self, tag: Option<Look>, cx: &mut Context<Self>) {
        let badge = badge_of(tag.as_ref().map(|t| t.badge.as_str()).unwrap_or("shield")).to_owned();
        self.colour = match &tag {
            Some(t) if is_tag_colour(&t.colour) => t.colour.to_lowercase(),
            _ => natural_colour(&badge).to_owned(),
        };
        self.badge = badge;
        self.refill = Some(tag.map(|t| t.tag).unwrap_or_default());
        cx.notify();
    }

    /// A new badge comes in its own colour.
    fn pick_badge(&mut self, value: &str, cx: &mut Context<Self>) {
        self.badge = badge_of(value).to_owned();
        self.colour = natural_colour(&self.badge).to_owned();
        self.saved = false;
        cx.notify();
    }

    fn tag_on(&self) -> bool {
        self.perks.active.iter().any(|p| p == PERK_SERVER_TAG)
    }

    fn chosen(&self) -> bool {
        self.perks.chosen.iter().any(|p| p == PERK_SERVER_TAG)
    }

    fn draft(&self, cx: &gpui::App) -> Look {
        Look {
            tag: normalise_server_tag(&self.text.read(cx).value()),
            badge: self.badge.clone(),
            colour: self.colour.to_lowercase(),
        }
    }

    fn changed(&self, cx: &gpui::App) -> bool {
        let next = self.draft(cx);
        match &self.stored {
            None => true,
            Some(now) => {
                now.tag != next.tag
                    || now.badge != next.badge
                    || now.colour.to_lowercase() != next.colour
            }
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) -> Option<zrzur_core::Api> {
        let api = self.api(cx)?;
        self.busy = true;
        self.error = None;
        self.saved = false;
        cx.notify();
        Some(api)
    }

    fn finish<T>(&mut self, r: &Result<T, (Value, String)>, cx: &mut Context<Self>) -> bool {
        self.busy = false;
        cx.notify();
        match r {
            Ok(_) => true,
            Err(e) => {
                self.error = Some(e.clone());
                false
            }
        }
    }

    /// `turnOn`: `PUT /servers/:id/perks/server_tag`
    fn turn_on(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.start(cx) else { return };
        let server = self.server.clone();
        self.call(
            cx,
            async move { api.server_perk_on(&server, PERK_SERVER_TAG).await.map(|_| ()) },
            |this, r, cx| {
                if this.finish(&r, cx) {
                    this.load_perks(cx);
                }
            },
        );
    }

    /// `turnOff`: `DELETE /servers/:id/perks/server_tag`; the stored tag is kept.
    fn turn_off(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.start(cx) else { return };
        let server = self.server.clone();
        self.call(cx, async move { api.server_perk_off(&server, PERK_SERVER_TAG).await.map(|_| ()) }, |this, r, cx| {
            if this.finish(&r, cx) {
                this.confirm_off = false;
                this.load_perks(cx);
            }
        });
    }

    /// `save`: `PATCH /servers/:id` `{ tag }`
    fn save(&mut self, cx: &mut Context<Self>) {
        if tag_problem(&self.text.read(cx).value()).is_some() {
            return;
        }
        let draft = self.draft(cx);
        let Some(api) = self.start(cx) else { return };
        let server = self.server.clone();
        let tag = json!({ "tag": draft.tag, "badge": draft.badge, "colour": draft.colour });
        self.call(
            cx,
            async move { api.server_set_tag::<Value>(&server, &tag).await },
            move |this, r, cx| {
                if this.finish(&r, cx) {
                    this.stored = r.ok().as_ref().and_then(tag_of_server).or(Some(draft));
                    this.saved = true;
                }
            },
        );
    }

    /// `remove`: `PATCH /servers/:id` `{ remove: ["Tag"] }`
    fn remove(&mut self, cx: &mut Context<Self>) {
        let Some(api) = self.start(cx) else { return };
        let server = self.server.clone();
        self.call(
            cx,
            async move { api.server_remove_tag::<Value>(&server).await },
            |this, r, cx| {
                if this.finish(&r, cx) {
                    this.stored = None;
                    this.fill(None, cx);
                }
            },
        );
    }

    /// `problemText`: what the server said, in words.
    fn problem_text(&self) -> Option<String> {
        let (value, words) = self.error.as_ref()?;
        let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
        let num = |k: &str| value.get(k).and_then(Value::as_f64).unwrap_or(0.);
        let text = match kind {
            "ServerTagCooldown" => {
                let minutes = (num("retry_after_secs") / 60.).ceil().max(1.);
                t_args(
                    "You changed the tag recently. You can change it again in {0} min.",
                    &[("0", minutes.into())],
                )
            }
            "NotEnoughWings" if num("needed") == 1. => t_args(
                "This needs 1 Wing. The server has {0} free.",
                &[("0", num("free").into())],
            ),
            "NotEnoughWings" => t_args(
                "This needs {0} Wings. The server has {1} free.",
                &[("0", num("needed").into()), ("1", num("free").into())],
            ),
            "PerkRequired" => {
                let perk = value
                    .get("perk")
                    .and_then(Value::as_str)
                    .unwrap_or(PERK_SERVER_TAG);
                t_args("Turn on {0} first.", &[("0", perk_label(perk).into())])
            }
            "ServerTagInvalid" => match value.get("field").and_then(Value::as_str) {
                Some("badge") => t("This badge isn't unlocked.").into_owned(),
                Some("colour") => t("Choose a colour.").into_owned(),
                _ => t("This tag can't be used. Try other characters.").into_owned(),
            },
            _ => words.clone(),
        };
        Some(text)
    }

    fn error_box(&self, p: &Palette) -> Option<AnyElement> {
        self.problem_text().map(|s| {
            layout::start(text(s, 13., 18., FontWeight::NORMAL, p.error)).into_any_element()
        })
    }

    /// `ColourWell`: any `#rrggbb`.
    fn custom_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let current = self.colour.clone();
        let dialog = layout::confirm_input(
            window,
            cx,
            t("Tag colour").into_owned(),
            String::new(),
            t("Custom colour").into_owned(),
            "#ffffff",
            None,
            t("Save").into_owned(),
            false,
            |s| is_tag_colour(s.trim()),
            move |dialog, window, cx| {
                let value = dialog.read(cx).value(cx).trim().to_lowercase();
                let _ = page.update(cx, |this, cx| {
                    this.colour = value;
                    this.saved = false;
                    cx.notify();
                });
                gpui_component::WindowExt::close_dialog(window, cx);
            },
        );
        dialog.update(cx, |d, cx| d.set_value(current, window, cx));
    }

    /// `previewLook`: the draft while it is valid, else the saved tag, else
    /// an example.
    fn preview_look(&self, cx: &gpui::App) -> Look {
        let draft = self.draft(cx);
        if self.tag_on() && !draft.tag.is_empty() && tag_problem(&draft.tag).is_none() {
            return draft;
        }
        self.stored
            .clone()
            .unwrap_or_else(|| Look::example("ZRZ", "shield"))
    }

    /// One badge to pick (44 square, the tag colour when chosen).
    fn badge_choice(&self, p: &Palette, value: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let checked = self.badge == value;
        let tint = hsla_of(&self.colour);
        let label = badge_label(value);
        choice_box(
            p,
            SharedString::from(format!("tag-badge-{value}")),
            checked,
            tint,
        )
        .child(badge(value, None, 32.))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(cx.listener(move |this, _, _, cx| this.pick_badge(value, cx)))
        .into_any_element()
    }

    fn intro(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let price = self.perks.price;
        let free = self.perks.free;
        let chosen = self.chosen();
        let price_line = if price > 0. {
            t_args(
                "{0, plural, one {Costs # Wing} other {Costs # Wings}}",
                &[("0", price.into())],
            )
        } else {
            t("Free").into_owned()
        };
        let small = (price > 0.).then(|| {
            if chosen {
                t("Turned on, but the server's Wings don't pay for it now. Give Wings to bring it back.").into_owned()
            } else {
                t_args("{0, plural, one {The server has # Wing free.} other {The server has # Wings free.}}", &[("0", free.into())])
            }
        });
        let can_turn_on = !chosen && free >= price;
        let action = if can_turn_on {
            parts::button(
                p,
                "server-tag-turn-on",
                t("Turn on").into_owned(),
                Variant::Filled,
            )
            .h(px(36.))
            .px(px(16.))
            .when(self.busy, |d| d.opacity(0.5))
            .when(!self.busy, |d| {
                d.on_click(cx.listener(|this, _, _, cx| this.turn_on(cx)))
            })
        } else {
            parts::icon_button(
                p,
                "server-tag-give",
                L::Feather,
                t("Give Wings").into_owned(),
                Variant::Filled,
            )
            .h(px(36.))
            .px(px(16.))
            // web `give`: openModal({ type: "supercharge_server" })
            .on_click({
                let (st, sv) = (self.state.clone(), self.server.clone());
                move |_, window, cx| {
                    crate::ui::modals::plus_wings::open_supercharge_server(window, cx, &st, &sv);
                }
            })
        };
        let examples = [
            Look::example("ZRZ", "shield"),
            Look::example("GG", "flame"),
            Look::example("CAFE", "heart"),
        ];
        v_flex()
            .w_full()
            .gap(px(16.))
            .p(px(20.))
            .rounded(px(14.))
            .border_1()
            .border_color(p.border_soft)
            .bg(linear_gradient(160., linear_color_stop(p.card.blend(p.accent.opacity(0.10)), 0.), linear_color_stop(p.card, 0.6)))
            .child(hrow().flex_wrap().gap(px(8.)).children(examples.iter().map(|l| pill(p, l))))
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(layout::start(text(t("Give your server a tag").into_owned(), 18., 24., FontWeight::BOLD, p.fg_primary)))
                    .child(layout::start(text(
                        t("Up to 4 characters with a badge and a colour. Members can wear it beside their names.").into_owned(),
                        14.,
                        20.,
                        FontWeight::NORMAL,
                        p.fg_secondary,
                    ))),
            )
            .child(
                hrow()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(parts::border_subtle())
                    .child(
                        hrow()
                            .min_w_0()
                            .gap(px(8.))
                            .items_start()
                            .child(Icon::new(L::Feather).size(px(16.)).text_color(p.accent).mt(px(2.)))
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(layout::start(text(price_line, 14., 20., FontWeight::SEMIBOLD, p.fg_primary)))
                                    .when_some(small, |d, s| d.child(layout::start(text(s, 13., 18., FontWeight::NORMAL, p.fg_muted)))),
                            ),
                    )
                    .child(action),
            )
            .into_any_element()
    }

    fn manage_row(
        p: &Palette,
        title: String,
        line: String,
        control: AnyElement,
        first: bool,
    ) -> AnyElement {
        hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .when(!first, |d| {
                d.pt(px(16.))
                    .border_t_1()
                    .border_color(parts::border_subtle())
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(220.))
                    .gap(px(2.))
                    .child(layout::start(text(
                        title,
                        14.,
                        20.,
                        FontWeight::SEMIBOLD,
                        p.fg_primary,
                    )))
                    .child(layout::start(text(
                        line,
                        13.,
                        18.,
                        FontWeight::NORMAL,
                        p.fg_muted,
                    ))),
            )
            .child(control)
            .into_any_element()
    }
}

/// A 44 square choice (badge or colour), framed in the tag colour when chosen.
fn choice_box(
    p: &Palette,
    id: SharedString,
    checked: bool,
    tint: Hsla,
) -> gpui::Stateful<gpui::Div> {
    let hover = p.fg_primary;
    div()
        .id(id)
        .flex_none()
        .size(px(44.))
        .rounded(px(10.))
        .border_1()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(p.fg_secondary)
        .hover(move |d| d.text_color(hover))
        .when(checked, |d| d.border_color(tint).bg(tint.opacity(0.14)))
        .when(!checked, |d| {
            d.border_color(parts::btn_border())
                .bg(crate::ui::modals::frame::box_bg()) // (lane sweep) real surface, not a pale wash
        })
}

/// `Panel`: a box around a group of choices (16 padding, gap 16).
fn panel(p: &Palette) -> gpui::Div {
    let _ = p;
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(16.))
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(parts::card_border())
        .bg(box_bg())
}

/// `ServerTagPreview`: the tag on a profile card, beside a name in chat and
/// in the member list.
fn preview(p: &Palette, s: &AppState, look: &Look) -> AnyElement {
    let me = s.store.me();
    let id = me.map(|u| u.id.clone()).unwrap_or_default();
    let name = if id.is_empty() {
        String::new()
    } else {
        crate::ui::people::name_in(&s.store, &id, None)
    };
    let username = me.map(|u| u.username.clone()).unwrap_or_default();
    let url = (!id.is_empty())
        .then(|| crate::ui::avatar::user_avatar(s, &id, None))
        .flatten();
    let name_line = |size: f32| {
        hrow()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .text_size(px(size))
            .line_height(px(20.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_primary)
            .child(name.clone())
            .child(pill(p, look))
    };
    let part_label = |s: String| {
        layout::start(text(
            s.to_uppercase(),
            11.,
            14.,
            FontWeight::BOLD,
            p.fg_muted,
        ))
    };
    let banner_tint = hsla_of(if is_tag_colour(&look.colour) {
        &look.colour
    } else {
        "#7d6cff"
    });
    v_flex()
        .w_full()
        .overflow_hidden()
        .rounded(px(14.))
        .bg(p.card)
        .border_1()
        .border_color(p.border_soft)
        .child(layout::start(
            text(
                t("Preview").into_owned(),
                12.,
                16.,
                FontWeight::SEMIBOLD,
                p.fg_muted,
            )
            .pt(px(12.))
            .px(px(16.))
            .pb(px(8.)),
        ))
        .child(
            v_flex()
                .child(div().h(px(64.)).bg(linear_gradient(
                    135.,
                    linear_color_stop(p.bg_input.blend(banner_tint.opacity(0.55)), 0.),
                    linear_color_stop(p.bg_input.blend(banner_tint.opacity(0.20)), 1.),
                )))
                .child(
                    v_flex()
                        .gap(px(2.))
                        .px(px(16.))
                        .pb(px(14.))
                        .child(
                            div()
                                .mt(px(-32.))
                                .mb(px(6.))
                                .w(px(72.))
                                .self_on_start()
                                .rounded_full()
                                .border(px(4.))
                                .border_color(p.card)
                                .bg(p.card)
                                .child(crate::ui::avatar::avatar(url.clone(), 64., p, None)),
                        )
                        .child(name_line(15.))
                        .child(layout::start(text(
                            format!("@{username}"),
                            13.,
                            18.,
                            FontWeight::NORMAL,
                            p.fg_muted,
                        ))),
                ),
        )
        .child(
            v_flex()
                .gap(px(8.))
                .pt(px(12.))
                .px(px(16.))
                .pb(px(14.))
                .border_t_1()
                .border_color(parts::border_subtle())
                .child(part_label(t("In chat").into_owned()))
                .child(
                    hrow()
                        .gap(px(10.))
                        .items_start()
                        .child(crate::ui::avatar::avatar(url.clone(), 32., p, None))
                        .child(v_flex().min_w_0().flex_1().child(name_line(15.)).child(
                            layout::start(text(
                                t("Hello everyone!").into_owned(),
                                14.,
                                20.,
                                FontWeight::NORMAL,
                                p.fg_secondary,
                            )),
                        )),
                ),
        )
        .child(
            v_flex()
                .gap(px(8.))
                .pt(px(12.))
                .px(px(16.))
                .pb(px(14.))
                .border_t_1()
                .border_color(parts::border_subtle())
                .child(part_label(t("Members").into_owned()))
                .child(
                    hrow()
                        .items_center()
                        .gap(px(10.))
                        .py(px(6.))
                        .px(px(8.))
                        .mx(px(-8.))
                        .rounded(px(8.))
                        .bg(p.hover)
                        .child(crate::ui::avatar::avatar(url, 24., p, None))
                        .child(name_line(14.)),
                ),
        )
        .into_any_element()
}

impl Render for ServerTagPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(v) = self.refill.take() {
            self.filling = true;
            self.text.update(cx, |i, cx| i.set_value(v, window, cx));
            self.filling = false;
        }
        let p = colors(cx);
        let needs = missing(self.state.read(cx), &self.server, Need::ManageServer);
        let look = self.preview_look(cx);
        let aside = preview(&p, self.state.read(cx), &look);
        let tag_on = self.tag_on();

        if !tag_on {
            let intro = v_flex()
                .w_full()
                .gap(px(12.))
                .child(self.intro(&p, cx))
                .children(self.error_box(&p));
            return page_stack()
                .child(with_aside(
                    anchor(&p, "server-tag", None, None, needs, intro),
                    aside,
                    false,
                ))
                .into_any_element();
        }

        // Tag
        let value = self.text.read(cx).value().to_string();
        let problem = tag_problem(&value);
        let tag_field = v_flex()
            .w_full()
            .gap(px(6.))
            .child(field(
                &p,
                "server-tag-text",
                None,
                &self.text,
                Some(SERVER_TAG_MAX),
                window,
                cx,
            ))
            .when(!value.is_empty() && problem.is_some(), |d| {
                d.child(error_text(
                    &p,
                    if problem == Some(Problem::Length) {
                        t("Use 1 to 4 characters.").into_owned()
                    } else {
                        t("Use letters, digits and ! ? & + - _ . # @ $ * ^ ~ = : only.")
                            .into_owned()
                    },
                ))
            });
        let tag_anchor = anchor(
            &p,
            "server-tag",
            Some(t("Tag").into_owned().into()),
            Some(
                t("Up to 4 letters, digits or signs. Members wear it beside their names.")
                    .into_owned()
                    .into(),
            ),
            needs,
            tag_field,
        );

        // Badge: the base badges, then the groups
        let mut badges = panel(&p).child(
            hrow().w_full().flex_wrap().gap(px(6.)).children(
                BASE_BADGES
                    .iter()
                    .map(|b| self.badge_choice(&p, *b, cx))
                    .collect::<Vec<_>>(),
            ),
        );
        for (id, group) in GROUPS {
            badges = badges.child(
                v_flex()
                    .w_full()
                    .gap(px(10.))
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(parts::border_subtle())
                    .child(layout::start(text(
                        group_label(id),
                        13.,
                        18.,
                        FontWeight::SEMIBOLD,
                        p.fg_secondary,
                    )))
                    .child(
                        hrow().w_full().flex_wrap().gap(px(6.)).children(
                            group
                                .iter()
                                .map(|b| self.badge_choice(&p, *b, cx))
                                .collect::<Vec<_>>(),
                        ),
                    ),
            );
        }
        let badge_anchor = anchor(
            &p,
            "server-tag-badge",
            Some(t("Badge").into_owned().into()),
            Some(
                t("Shown before the tag. Every badge is free.")
                    .into_owned()
                    .into(),
            ),
            needs,
            badges,
        );

        // Tag colour: the badge's own first, then the others, then any colour
        let own = natural_colour(&self.badge);
        let mut colours: Vec<String> = vec![own.to_owned()];
        colours.extend(
            COLOURS
                .iter()
                .filter(|c| **c != own)
                .map(|c| (*c).to_owned()),
        );
        let current = self.colour.to_lowercase();
        let tint = hsla_of(&current);
        let mut wells: Vec<AnyElement> = colours
            .into_iter()
            .map(|c| {
                let checked = current == c;
                let pick = c.clone();
                choice_box(
                    &p,
                    SharedString::from(format!("tag-colour-{c}")),
                    checked,
                    tint,
                )
                .child(badge(&self.badge, Some(&c), 32.))
                .tooltip({
                    let c = c.clone();
                    move |w, cx| crate::ui::kit::tooltip::tooltip(c.clone())(w, cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.colour = pick.clone();
                    this.saved = false;
                    cx.notify();
                }))
                .into_any_element()
            })
            .collect();
        let custom = !COLOURS.contains(&current.as_str()) && current != own;
        wells.push(
            choice_box(&p, "tag-colour-well".into(), custom, tint)
                .child(
                    div()
                        .size(px(24.))
                        .rounded_full()
                        .border_2()
                        .border_color(p.fg_primary.opacity(0.3))
                        .bg(tint),
                )
                .tooltip(|w, cx| {
                    crate::ui::kit::tooltip::tooltip(t("Tag colour").into_owned())(w, cx)
                })
                .on_click(cx.listener(|this, _, window, cx| this.custom_colour(window, cx)))
                .into_any_element(),
        );
        let colour_body = v_flex()
            .w_full()
            .gap(px(16.))
            .child(panel(&p).child(hrow().w_full().flex_wrap().gap(px(6.)).children(wells)))
            .child(
                hrow()
                    .gap(px(8.))
                    .items_start()
                    .child(Icon::new(L::Info).size(px(16.)).text_color(p.fg_muted).mt(px(1.)))
                    .child(layout::start(text(
                        t("Every change takes the tag off everyone wearing it; they choose it again to show the new look. After a change, the tag can't be changed again for a while.").into_owned(),
                        13.,
                        18.,
                        FontWeight::NORMAL,
                        p.fg_muted,
                    ).flex_1())),
            )
            .children(self.error_box(&p))
            .when(self.saved, |d| d.child(layout::start(text(t("Saved.").into_owned(), 13., 18., FontWeight::NORMAL, success()))));
        let colour_anchor = anchor(
            &p,
            "server-tag-colour",
            Some(t("Tag colour").into_owned().into()),
            Some(
                t("The badge takes this colour. The first is its own.")
                    .into_owned()
                    .into(),
            ),
            needs,
            colour_body,
        );

        // Manage the tag
        let manage = (self.stored.is_some() || self.chosen()).then(|| {
            let mut rows: Vec<AnyElement> = vec![];
            let busy = self.busy;
            if self.stored.is_some() {
                let remove = parts::button(&p, "server-tag-remove", t("Remove tag").into_owned(), Variant::Tonal)
                    .when(busy, |d| d.opacity(0.5))
                    .when(!busy, |d| d.on_click(cx.listener(|this, _, _, cx| this.remove(cx))))
                    .into_any_element();
                rows.push(Self::manage_row(
                    &p,
                    t("Remove tag").into_owned(),
                    t("Takes the tag off everyone. The perk stays on.").into_owned(),
                    remove,
                    true,
                ));
            }
            if self.chosen() {
                let line = if self.confirm_off {
                    t("Turn off the server tag? Everyone wearing it loses it, and its badge packs turn off too.")
                } else {
                    t("Frees its Wings for other perks.")
                };
                let control = if self.confirm_off {
                    hrow()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(parts::button(&p, "server-tag-off-cancel", t("Cancel").into_owned(), Variant::Text).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.confirm_off = false;
                                cx.notify();
                            },
                        )))
                        .child(
                            parts::button(&p, "server-tag-turn-off-confirm", t("Turn off").into_owned(), Variant::Danger)
                                .when(busy, |d| d.opacity(0.5))
                                .when(!busy, |d| d.on_click(cx.listener(|this, _, _, cx| this.turn_off(cx)))),
                        )
                        .into_any_element()
                } else {
                    parts::button(&p, "server-tag-turn-off", t("Turn off").into_owned(), Variant::Tonal)
                        .when(busy, |d| d.opacity(0.5))
                        .when(!busy, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| {
                                this.confirm_off = true;
                                cx.notify();
                            }))
                        })
                        .into_any_element()
                };
                let first = rows.is_empty();
                rows.push(Self::manage_row(&p, t("Turn off").into_owned(), line.into_owned(), control, first));
            }
            anchor(&p, "server-tag-manage", Some(t("Manage the tag").into_owned().into()), None, needs, panel(&p).children(rows))
        });

        let main = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(32.))
            .child(tag_anchor)
            .child(badge_anchor)
            .child(colour_anchor)
            .children(manage);
        let show = !value.is_empty() && self.changed(cx);
        let entity = cx.entity().downgrade();
        let e2 = entity.clone();
        let bar = SaveBar::new(show)
            .saving(self.busy)
            .can_save(problem.is_none())
            .render(
                &p,
                "server-tag",
                move |_, cx| {
                    let _ = entity.update(cx, |this, cx| {
                        let stored = this.stored.clone();
                        this.fill(stored, cx);
                    });
                },
                move |_, cx| {
                    let _ = e2.update(cx, |this, cx| this.save(cx));
                },
            );
        page_stack()
            .child(with_aside(main, aside, true))
            .children(bar)
            .into_any_element()
    }
}
