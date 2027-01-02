//! The Look and Profile theme sections of the profile editor
//! (`UserProfileEditor.tsx` "Look", `LookShelf.tsx`, `StyleEditors.tsx`):
//! five rows that open in place (`LookItem`), one at a time. The design
//! rows open a shelf of the most popular few designs of their kind (None,
//! what you wear, seven designs, "All in Designs"); the name row opens the
//! name style form (font, colour mode, colours and presets, effect,
//! "Surprise me"); Profile theme has the two colours and twelve presets.
//!
//! Every pick changes the look being edited at once; the page's save bar
//! keeps it (`style` on `PATCH /users/@me`, via [`ProfileLook::sendable`]).
//!
//! Drawn as in GPUI: a name's gradient or spectrum as one colour per
//! letter; the name fonts by their weight (the web's font files are not
//! bundled); the name effects (halo, edge, lifted, sheen) are chosen and
//! saved but not drawn (GPUI text has no shadow or stroke).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, HighlightStyle, Hsla,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, StyledText, Window, div, img,
    linear_color_stop, linear_gradient, prelude::FluentBuilder as _, px, rgb,
};
use gpui_component::v_flex;
use serde_json::{Map, Value, json};
use zrzur_i18n::{t, t_ctx};

use super::parts::{self, Variant, hrow, section, text};
use crate::state::{AppState, Route};
use crate::ui::menus::icons::icon;
use crate::ui::pages::designs::data;
use crate::ui::profile::{name_style, worn};
use crate::ui::{api_call, colors, is_rtl, tf};

/// `SHOWN`: designs a shelf shows; the Designs page has the rest
const SHOWN: usize = 7;
/// `NAME_MAX_COLOURS`
const MAX_COLOURS: usize = 5;
/// `NAME_EFFECTS`
const EFFECTS: [&str; 5] = ["halo", "edge", "lifted", "jelly", "sheen"];
/// `NAME_SPECTRA`
const SPECTRA: &[&[u32]] = &[
    &[0xff5c8a, 0xffb347, 0x7ee081, 0x6dd5ed, 0xb794ff],
    &[0xff6b4a, 0xffb347, 0xffd200],
    &[0xff8ac4, 0xb794ff, 0x7fb8ff],
    &[0x38d39f, 0x6dd5ed, 0xa5b4ff],
    &[0xffd200, 0x7ee081, 0x5de0c8, 0x6dd5ed],
    &[0xff9a44, 0xff5c8a, 0xd58bff, 0x7fb8ff],
    &[0xf4e285, 0xffb3c7, 0xc6a6ff, 0xa5f3fc],
    &[0xff8a80, 0xffd180, 0xc5e86c, 0x6dd5ed, 0xd58bff],
];

/// The design rows: the row id, the list kind, the style field
const DESIGN_ROWS: [(&str, &str, &str); 4] = [
    ("decoration", "decorations", "decoration"),
    ("nameplate", "nameplates", "nameplate"),
    ("effect", "effects", "effect"),
    ("frame", "frames", "profile_frame"),
];

enum Shelf {
    Loading,
    Failed,
    Ready {
        items: Vec<Value>,
        creators: HashMap<String, String>,
    },
}

pub struct ProfileLook {
    state: Entity<AppState>,
    /// the style as saved
    saved: Value,
    /// the style being edited
    style: Value,
    /// the open row (`lookOpen`)
    open: Option<&'static str>,
    shelves: HashMap<&'static str, Shelf>,
    /// names of worn designs that are not on a shelf (`useDesignName`)
    names: HashMap<String, String>,
    /// a role's name style (proposal 0052), edited in Server settings ›
    /// Roles with this same form: only the name part, its own note
    role: bool,
    /// the colour a name without colours of its own is drawn in (a role's)
    pub ink: Option<Hsla>,
}

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `#rrggbb` only
fn colour_of(css: &str) -> Option<Hsla> {
    let h = css.strip_prefix('#')?;
    (h.len() == 6)
        .then(|| u32::from_str_radix(h, 16).ok())
        .flatten()
        .map(|v| rgb(v).into())
}

fn colours(style: &Value, key: &str) -> Vec<String> {
    style
        .get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter(|c| colour_of(c).is_some())
                .take(MAX_COLOURS)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

use crate::theme::tokens::mix_opaque; // (lane infra) color-mix, opaque

/// A name in its colours: one colour, or a gradient as one colour per letter
pub fn painted_name(name: &str, inks: &[Hsla], fallback: Hsla) -> StyledText {
    let letters: Vec<(usize, char)> = name.char_indices().collect();
    let text = StyledText::new(SharedString::from(name.to_owned()));
    match inks.len() {
        0 => text.with_highlights(vec![(
            0..name.len(),
            HighlightStyle {
                color: Some(fallback),
                ..Default::default()
            },
        )]),
        1 => text.with_highlights(vec![(
            0..name.len(),
            HighlightStyle {
                color: Some(inks[0]),
                ..Default::default()
            },
        )]),
        n => {
            let count = letters.len().max(2);
            let runs: Vec<(std::ops::Range<usize>, HighlightStyle)> = letters
                .iter()
                .enumerate()
                .map(|(i, (at, c))| {
                    let pos = i as f32 / (count - 1) as f32 * (n - 1) as f32;
                    let k = (pos.floor() as usize).min(n - 2);
                    let ink = mix_opaque(inks[k + 1], inks[k], pos - k as f32);
                    (
                        *at..*at + c.len_utf8(),
                        HighlightStyle {
                            color: Some(ink),
                            ..Default::default()
                        },
                    )
                })
                .collect();
            text.with_highlights(runs)
        }
    }
}

/// `display: grid; repeat(cols, 1fr); gap 8`: rows of equal cells
fn grid(cols: usize, cells: Vec<AnyElement>) -> gpui::Div {
    let _rtl = is_rtl();
    let mut out = v_flex().gap(px(8.));
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        let chunk: Vec<AnyElement> = cells.by_ref().take(cols).collect();
        let n = chunk.len();
        let mut line = crate::ui::kit::hrow().gap(px(8.));
        for c in chunk {
            line = line.child(div().flex_1().min_w_0().child(c));
        }
        for _ in n..cols {
            line = line.child(div().flex_1());
        }
        out = out.child(line);
    }
    out
}

fn font_weight(font: &str) -> FontWeight {
    data::NAME_FONTS
        .iter()
        .find(|(id, _)| *id == font)
        .map_or(FontWeight::BOLD, |(_, w)| FontWeight(*w as f32))
}

impl ProfileLook {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut look = ProfileLook {
            state,
            saved: json!({}),
            style: json!({}),
            open: None,
            shelves: HashMap::new(),
            names: HashMap::new(),
            role: false,
            ink: None,
        };
        look.load(cx);
        // debug builds: `ZRZUR_DEV_LOOK=<row>` opens that row (screenshots)
        #[cfg(debug_assertions)]
        if let Ok(row) = std::env::var("ZRZUR_DEV_LOOK")
            && let Some(id) = ["decoration", "name", "nameplate", "effect", "frame"]
                .into_iter()
                .find(|r| *r == row)
        {
            look.toggle(id, cx);
        }
        // debug builds: `ZRZUR_DEV_LOOK_STYLE=<json patch>` changes the look
        // as the editor would (null removes a key), for save tests
        #[cfg(debug_assertions)]
        if let Some(patch) = std::env::var("ZRZUR_DEV_LOOK_STYLE")
            .ok()
            .and_then(|j| serde_json::from_str::<Value>(&j).ok())
        {
            look.set(patch, cx);
        }
        look
    }

    /// The name style form for a role (proposal 0052): `style` is the role's
    /// `name_style` as saved (`{}` for none)
    pub fn for_role(state: Entity<AppState>, style: Value) -> Self {
        ProfileLook {
            state,
            saved: style.clone(),
            style,
            open: Some("name"),
            shelves: HashMap::new(),
            names: HashMap::new(),
            role: true,
            ink: None,
        }
    }

    /// Replaces the style being edited and the saved one (a role's, after
    /// it was saved or changed elsewhere)
    pub fn replace(&mut self, saved: Value, keep_edits: bool, cx: &mut Context<Self>) {
        if !keep_edits {
            self.style = saved.clone();
        }
        self.saved = saved;
        cx.notify();
    }

    /// The style you have on now (`userStyleOf`)
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let style = self
            .state
            .read(cx)
            .store
            .me()
            .and_then(|u| u.style.as_ref())
            .and_then(|s| serde_json::to_value(s).ok());
        let mut clean = Map::new();
        if let Some(Value::Object(o)) = style {
            for (k, v) in o {
                if !v.is_null() {
                    clean.insert(k, v);
                }
            }
        }
        self.saved = Value::Object(clean);
        self.style = self.saved.clone();
        // the closed rows name what you wear, not "Community frame"
        for (_, _, field) in DESIGN_ROWS.iter() {
            self.learn_name(field, cx);
        }
        cx.notify();
    }

    /// The name of a worn design that may not be on the shelf.
    fn learn_name(&mut self, field: &str, cx: &mut Context<Self>) {
        let Some(r) = self
            .str_of(field)
            .and_then(|r| r.strip_prefix("c:"))
            .filter(|r| safe_id(r))
            .map(str::to_owned)
        else {
            return;
        };
        if self.names.contains_key(&r) {
            return;
        }
        let id = r.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.community_item(&id).await },
            move |this: &mut Self, res, cx| {
                if let Some(name) = res.ok().and_then(|v| {
                    v.pointer("/item/name")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                }) {
                    this.names.insert(r, name);
                    cx.notify();
                }
            },
        );
    }

    /// The look as edited now (the card preview draws the name with it)
    pub fn style(&self) -> &Value {
        &self.style
    }

    pub fn dirty(&self) -> bool {
        data::sendable(&self.style) != data::sendable(&self.saved)
    }

    /// `sendableStyle`: what Save sends as `style`
    pub fn sendable(&self) -> Value {
        data::sendable(&self.style)
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.style = self.saved.clone();
        cx.notify();
    }

    /// After a save: the edited look is the saved one
    pub fn saved_now(&mut self, cx: &mut Context<Self>) {
        self.saved = self.style.clone();
        cx.notify();
    }

    /// `setStyle`: fields set, or taken off with `null`
    fn set(&mut self, patch: Value, cx: &mut Context<Self>) {
        let mut next = self.style.as_object().cloned().unwrap_or_default();
        if let Value::Object(p) = patch {
            for (k, v) in p {
                if v.is_null() {
                    next.remove(&k);
                } else {
                    next.insert(k, v);
                }
            }
        }
        self.style = Value::Object(next);
        cx.notify();
    }

    fn str_of(&self, key: &str) -> Option<&str> {
        self.style
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    }

    fn toggle(&mut self, id: &'static str, cx: &mut Context<Self>) {
        // (lane motion) the row that closes stays drawn while it collapses
        if let Some(prev) = self.open
            && !crate::ui::kit::presence::css_still()
        {
            let ms = crate::ui::kit::motion::slow(DRAWER_MS);
            DRAWER_CLOSING.with(|c| c.set(Some((prev, std::time::Instant::now(), ms))));
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(ms + 20))
                    .await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        self.open = if self.open == Some(id) {
            None
        } else {
            Some(id)
        };
        if let Some((_, kind, field)) = DESIGN_ROWS
            .iter()
            .find(|(row, _, _)| Some(*row) == self.open)
        {
            if !matches!(self.shelves.get(kind), Some(Shelf::Ready { .. })) {
                self.fetch(kind, cx);
            }
            self.learn_name(field, cx);
        }
        cx.notify();
    }

    fn fetch(&mut self, kind: &'static str, cx: &mut Context<Self>) {
        self.shelves.insert(kind, Shelf::Loading);
        api_call(
            &self.state,
            cx,
            move |api| async move { api.community_list(kind, "", false, 0, SHOWN).await },
            move |this: &mut Self, r, cx| {
                let shelf = match r {
                    Ok(page) => {
                        let items: Vec<Value> = page
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .filter(|i| safe_id(data::s(i, "_id")))
                                    .take(SHOWN)
                                    .cloned()
                                    .collect()
                            })
                            .unwrap_or_default();
                        let creators = page
                            .get("creators")
                            .and_then(Value::as_array)
                            .map(|a| {
                                a.iter()
                                    .map(|c| {
                                        (data::s(c, "_id").to_owned(), data::creator_name(Some(c)))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        Shelf::Ready { items, creators }
                    }
                    Err(_) => Shelf::Failed,
                };
                this.shelves.insert(kind, shelf);
                cx.notify();
            },
        );
    }

    fn media(&self, cx: &App) -> Option<String> {
        self.state
            .read(cx)
            .config
            .as_ref()?
            .files_url()
            .map(|b| b.trim_end_matches('/').to_owned())
    }

    // ------------------------------------------------------------ labels

    fn design_value(&self, field: &str) -> String {
        let worn = self.str_of(field).filter(|r| r.starts_with("c:"));
        if let Some(name) = worn.and_then(|r| self.names.get(&r[2..])) {
            return name.clone();
        }
        if let Some(r) = worn {
            for shelf in self.shelves.values() {
                if let Shelf::Ready { items, .. } = shelf
                    && let Some(item) = items.iter().find(|i| data::s(i, "_id") == &r[2..])
                {
                    return data::s(item, "name").to_owned();
                }
            }
        }
        match (field, worn.is_some()) {
            ("decoration", true) => t("Community decoration"),
            ("nameplate", true) => t("Community nameplate"),
            ("effect", true) => t("Community effect"),
            ("profile_frame", true) => t("Community frame"),
            ("effect", false) => t("No effect"),
            _ => t("None"),
        }
        .into_owned()
    }

    fn name_value(&self) -> String {
        let font = self.str_of("name_font").filter(|f| *f != "default");
        let font = if font.is_some() {
            t("Font ")
        } else {
            t("Default font")
        }
        .into_owned();
        let colour = match colours(&self.style, "name_colour").len() {
            0 => t("No colour"),
            1 => t("Solid colour"),
            2 => t("Gradient"),
            _ => t("Spectrum"),
        };
        let mut out = format!("{} · {}", font.trim(), colour);
        if let Some(e) = self.str_of("name_effect").and_then(effect_label) {
            out = format!("{out} · {e}");
        }
        out
    }
}

fn effect_label(id: &str) -> Option<String> {
    Some(
        match id {
            "halo" => t_ctx("name effect", "Neon"),
            "edge" => t_ctx("name effect", "Cartoon"),
            "lifted" => t_ctx("name effect", "Pop"),
            "jelly" => t_ctx("name effect", "Jelly"),
            "sheen" => t("Sheen"),
            _ => return None,
        }
        .into_owned(),
    )
}

// ------------------------------------------------------------------ render

thread_local! {
    /// (lane motion) each Look drawer's content height, measured as it draws
    static DRAWER_H: std::cell::RefCell<HashMap<&'static str, f32>> = std::cell::RefCell::new(HashMap::new());
    /// (lane motion) the row collapsing now: (row, since, ms)
    static DRAWER_CLOSING: std::cell::Cell<Option<(&'static str, std::time::Instant, u64)>> = const { std::cell::Cell::new(None) };
}

/// `Drawer`'s `grid-template-rows 220ms`
const DRAWER_MS: u64 = 220;

/// Is `row` collapsing (closed, but still drawn until the collapse ends)?
fn drawer_closing(row: &str) -> bool {
    DRAWER_CLOSING
        .with(|c| c.get())
        .is_some_and(|(r, at, ms)| r == row && at.elapsed().as_millis() < ms as u128)
}

impl ProfileLook {
    /// `LookItem`: the row, and its drawer when open
    fn item(
        &self,
        id: &'static str,
        glyph: &'static str,
        title: String,
        value: String,
        body: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let closing = self.open != Some(id) && body.is_some();
        let open = body.is_some() && !closing;
        v_flex()
            .when(open, |d| d.bg(p.boxed))
            .when(id == "decoration", |d| {
                d.rounded_t(px(crate::ui::kit::shape::card() - 1.))
            })
            .when(id == "frame", |d| {
                d.rounded_b(px(crate::ui::kit::shape::card() - 1.))
            })
            .child(
                hrow()
                    .id(SharedString::from(format!("look-{id}")))
                    .min_h(px(56.))
                    .px(px(16.))
                    .py(px(10.))
                    .gap(px(12.))
                    .items_center()
                    .cursor_pointer()
                    // (lane detailA) the panel's corners on the first / last row's hover fill
                    .when(id == "decoration", |d| {
                        d.rounded_t(px(crate::ui::kit::shape::card() - 1.))
                    })
                    .when(id == "frame" && !open, |d| {
                        d.rounded_b(px(crate::ui::kit::shape::card() - 1.))
                    })
                    .hover(|d| d.bg(p.hover))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(id, cx)))
                    .child(
                        div()
                            .size(px(24.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(glyph, 20., parts::icon_muted())),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .when(rtl, |d| d.items_end())
                            .child(text(title, 15., 20., FontWeight::MEDIUM, p.fg_primary))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(p.fg_secondary)
                                    .child(value),
                            ),
                    )
                    .child(icon(
                        if open { "caret-up" } else { "caret-down" },
                        16.,
                        parts::icon_muted(),
                    )),
            )
            // (lane motion) `Drawer`: grows open (grid rows 0fr -> 1fr, 220 ms
            // (0.2, 0, 0, 1)) to the content's measured height, and the
            // content fades in (`zFadeIn 220ms ease`), each time it opens
            .when_some(body, |d, b| {
                use crate::ui::kit::presence::{Curve, css_once};
                let content = css_once(
                    div().flex_none().px(px(16.)).pb(px(16.)).child(b),
                    SharedString::from(format!(
                        "look-drawer{}:{id}",
                        if closing { "-out" } else { "" }
                    )),
                    DRAWER_MS,
                    Curve::Ease,
                    move |d, t| d.opacity(if closing { 1. - t } else { t }.clamp(0., 1.)),
                );
                let clip = div()
                    .overflow_hidden()
                    .on_children_prepainted(move |bounds, window, _| {
                        let Some(b) = bounds.first() else { return };
                        let h = f32::from(b.size.height);
                        let old = DRAWER_H.with(|m| m.borrow_mut().insert(id, h));
                        if old.is_none_or(|o| (o - h).abs() > 0.5) {
                            window.refresh();
                        }
                    })
                    .child(content);
                // closing: the same collapse back to nothing (the row is drawn until it ends)
                let key = format!("look-drawer-h{}:{id}", if closing { "-out" } else { "" });
                d.child(css_once(
                    clip,
                    SharedString::from(key),
                    DRAWER_MS,
                    Curve::Standard,
                    move |d, t| {
                        let full = DRAWER_H.with(|m| m.borrow().get(id).copied().unwrap_or(0.));
                        let k = if closing { 1. - t } else { t };
                        d.h(px(full * k.clamp(0., 1.)))
                    },
                ))
            })
            .into_any_element()
    }

    /// `LookShelf`
    fn shelf(&self, kind: &'static str, field: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let media = self.media(cx);
        let (name, avatar) = {
            let s = self.state.read(cx);
            let me = s.store.me();
            (
                me.map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
                    .unwrap_or_default(),
                me.and_then(|u| crate::ui::avatar::user_avatar(s, &u.id, None)),
            )
        };
        let worn = self.str_of(field).map(str::to_owned);
        let file_key = format!(
            "{}_file",
            if field == "profile_frame" {
                "profile_frame"
            } else {
                field
            }
        );
        let worn_file = self.str_of(&file_key).map(str::to_owned);
        // as many columns as fill the card (a row of fixed tiles left a third
        // of it empty, and nameplates stood in one column)
        let cols = match kind {
            "nameplates" => 2,
            "frames" => 3,
            _ => 4,
        };
        let pic_h = match kind {
            "nameplates" => 48.,
            "effects" | "frames" => 120.,
            _ => 76.,
        };
        // the picture of a design on this person
        let motion = crate::ui::profile::looks::motion(cx);
        let art = |file: Option<&str>| -> AnyElement {
            let moving = motion
                && file.is_some_and(|f| crate::ui::profile::worn::hovered(&format!("shelf:{f}")));
            let file = file.filter(|f| safe_id(f));
            let url = match (media.as_deref(), file) {
                (Some(m), Some(f)) => Some(if kind == "effects" {
                    format!("{m}/effects/{f}")
                } else {
                    format!("{m}/decorations/{f}")
                }),
                _ => None,
            };
            match kind {
                "decorations" => div()
                    .relative()
                    .size(px(52. * 1.5))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::ui::avatar::avatar(avatar.clone(), 52., &p, None))
                    .when_some(url, |d, u| {
                        d.child(
                            worn::art(&u, 78., 78., ObjectFit::Contain, moving)
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                        )
                    })
                    .into_any_element(),
                "nameplates" => hrow()
                    .relative()
                    .w_full()
                    .h(px(44.))
                    .px(px(8.))
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(8.))
                    .overflow_hidden()
                    .when_some(url, |d, u| {
                        d.child(
                            worn::art(&u, 256., 44., ObjectFit::Cover, moving)
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full()
                                .rounded(px(8.)),
                        )
                    })
                    .child(crate::ui::avatar::avatar(avatar.clone(), 28., &p, None))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .child(name.clone()),
                    )
                    .into_any_element(),
                "effects" => match url {
                    Some(u) => worn::art(&u, pic_h * 9. / 16., pic_h, ObjectFit::Cover, moving)
                        .h_full()
                        .w(px(pic_h * 9. / 16.))
                        .rounded(px(8.))
                        .into_any_element(),
                    None => div().into_any_element(),
                },
                _ => match url {
                    Some(u) => worn::art(&u, 140., pic_h, ObjectFit::Contain, moving)
                        .size_full()
                        .rounded(px(8.))
                        .into_any_element(),
                    None => div().into_any_element(),
                },
            }
        };
        // the accent border marks the chosen one (Maher: no circled checks)
        let tile = |id: SharedString, picked: bool, dashed: bool| {
            v_flex()
                .id(id)
                .relative()
                .w_full()
                .gap(px(4.))
                .items_center()
                .pt(px(10.))
                .px(px(8.))
                .pb(px(8.))
                .rounded(px(12.))
                .border_1()
                .border_color(if picked {
                    p.accent
                } else {
                    parts::card_border()
                })
                .when(!dashed, |d| d.bg(p.bg_app))
                .when(dashed, |d| d.border_dashed())
                .cursor_pointer()
                .hover(move |d| {
                    let d = d.border_color(if picked { p.accent } else { p.fg_muted });
                    if dashed {
                        d.text_color(p.fg_primary)
                    } else {
                        d
                    }
                })
        };
        let label = |s: String| {
            div()
                .max_w_full()
                .truncate()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(s)
        };
        // always a line high, so the tiles of a row end together
        let maker = |s: String| {
            div()
                .max_w_full()
                .truncate()
                .mt(px(-2.))
                .text_size(px(12.))
                .text_color(p.fg_muted)
                .child(if s.is_empty() { "\u{a0}".to_owned() } else { s })
        };
        let picture = |child: AnyElement| {
            div()
                .w_full()
                .h(px(pic_h))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(child)
        };

        let mut cells: Vec<AnyElement> = Vec::new();
        // take it off
        cells.push(
            tile("shelf-none".into(), worn.is_none(), false)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set(json!({ field: null, format!("{field}_file"): null }), cx)
                }))
                .child(picture(
                    icon("prohibit", 24., p.fg_muted).into_any_element(),
                ))
                .child(label(t("None").into_owned()))
                .child(maker(String::new()))
                .into_any_element(),
        );
        let (items, creators, loading, failed) = match self.shelves.get(kind) {
            Some(Shelf::Ready { items, creators }) => {
                (items.clone(), creators.clone(), false, false)
            }
            Some(Shelf::Failed) => (vec![], HashMap::new(), false, true),
            _ => (vec![], HashMap::new(), true, false),
        };
        // what you wear, first, when it is not among the few
        if let Some(r) = worn.as_deref().filter(|r| r.starts_with("c:")) {
            if !items
                .iter()
                .any(|i| format!("c:{}", data::s(i, "_id")) == r)
            {
                let shown = self
                    .names
                    .get(&r[2..])
                    .cloned()
                    .unwrap_or_else(|| t("Wearing now").into_owned());
                cells.push(
                    tile("shelf-worn".into(), true, false)
                        .on_hover(worn::track_hover(
                            format!("shelf:{}", worn_file.as_deref().unwrap_or("")).into(),
                        ))
                        .child(picture(art(worn_file.as_deref())))
                        .child(label(shown))
                        .child(maker(t("Wearing now").into_owned()))
                        .into_any_element(),
                );
            }
        }
        for item in &items {
            let id = data::s(item, "_id").to_owned();
            let r = format!("c:{id}");
            let file = item
                .pointer("/file/_id")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let picked = worn.as_deref() == Some(r.as_str());
            let who = creators
                .get(data::s(item, "creator_id"))
                .cloned()
                .unwrap_or_default();
            let (r2, f2) = (r.clone(), file.clone());
            cells.push(
                tile(SharedString::from(format!("shelf-{id}")), picked, false)
                    .on_hover(worn::track_hover(
                        format!("shelf:{}", file.as_deref().unwrap_or("")).into(),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set(
                            json!({ field: r2.clone(), format!("{field}_file"): f2.clone() }),
                            cx,
                        )
                    }))
                    .child(picture(art(file.as_deref())))
                    .child(label(data::s(item, "name").to_owned()))
                    .child(maker(who))
                    .into_any_element(),
            );
        }
        if loading {
            for i in 0..3 {
                // `skeletonPulse 1.2s ease-in-out infinite` (lane motion)
                let ghost = div()
                    .id(("shelf-ghost", i as usize))
                    .w_full()
                    .h(px(pic_h + 46.))
                    .rounded(px(12.))
                    .bg(p.bg_app);
                cells.push(
                    crate::ui::kit::skeleton::pulse_with(
                        ghost,
                        ("shelf-ghost-pulse", i as usize),
                        1200,
                        0.55,
                    )
                    .into_any_element(),
                );
            }
        } else {
            let st = self.state.clone();
            cells.push(
                tile("shelf-more".into(), false, true)
                    .text_color(p.fg_secondary)
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| {
                            s.close_settings(cx);
                            s.navigate(
                                Route::Designs {
                                    path: vec![kind.to_owned()],
                                },
                                cx,
                            );
                        })
                    })
                    .child(picture(
                        icon(
                            if rtl { "arrow-left" } else { "arrow-right" },
                            22.,
                            p.fg_muted,
                        )
                        .into_any_element(),
                    ))
                    .child(label(t("All in Designs").into_owned()))
                    .child(maker(String::new()))
                    .into_any_element(),
            );
        }
        let status = if failed {
            Some(
                hrow()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(p.fg_muted)
                    .child(crate::ui::dir_text::says(t("Designs couldn't load.")))
                    .child(
                        div()
                            .id("shelf-retry")
                            .cursor_pointer()
                            .text_color(p.accent)
                            .on_click(cx.listener(move |this, _, _, cx| this.fetch(kind, cx)))
                            .child(t("Try again").into_owned()),
                    )
                    .into_any_element(),
            )
        } else if !loading && items.is_empty() {
            Some(
                div()
                    .text_size(px(13.))
                    .text_color(p.fg_muted)
                    .when(rtl, |d| d.text_right())
                    .child(crate::ui::dir_text::says(t(
                        "Nobody has published one yet.",
                    )))
                    .into_any_element(),
            )
        } else {
            None
        };
        v_flex()
            .gap(px(12.))
            .child(
                div()
                    .id(SharedString::from(format!("shelf-grid-{kind}")))
                    .max_h(px(440.))
                    .overflow_y_scroll()
                    .child(grid(cols, cells).p(px(2.))),
            )
            .children(status)
            .into_any_element()
    }

    /// `NameStyleForm` (also a role's, [`ProfileLook::for_role`])
    pub fn name_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let name = {
            let s = self.state.read(cx);
            s.store
                .me()
                .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
                .unwrap_or_default()
        };
        let font = self.str_of("name_font").unwrap_or("default").to_owned();
        let colour = colours(&self.style, "name_colour");
        let inks: Vec<Hsla> = colour.iter().filter_map(|c| colour_of(c)).collect();
        let effect = self.str_of("name_effect").map(str::to_owned);
        let sample = if zrzur_i18n::locale().code() == "ar" {
            "زر"
        } else {
            "Gg"
        };
        let mode = match colour.len() {
            0 => "none",
            1 => "solid",
            2 => "gradient",
            _ => "spectrum",
        };
        let label = |s: String| text(s, 13., 18., FontWeight::SEMIBOLD, p.fg_secondary);
        // `nsTile`
        let input_bg = p.bg_input;
        let pill = |id: SharedString, on: bool| {
            div()
                .id(id)
                .w_full()
                .px(px(4.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .border_1()
                .border_color(if on { p.accent } else { parts::card_border() })
                .bg(if on {
                    mix_opaque(p.accent, input_bg, 0.10)
                } else {
                    input_bg
                })
                .cursor_pointer()
                .hover(|d| d.border_color(if on { p.accent } else { p.fg_muted }))
        };

        // your name as it looks now, and Reset
        let line = hrow()
            .items_center()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(p.bg_app)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .when(rtl, |d| d.justify_end())
                    .child(
                        name_style::styled_name(
                            name.clone(),
                            name_style::NameLook::of_value(&self.style),
                            20.,
                            26.,
                            font_weight(&font),
                            self.ink.unwrap_or(p.fg_primary),
                        )
                        .moving(true),
                    ),
            )
            .child(
                div()
                    .id("ns-reset")
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(p.accent)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set(
                            json!({ "name_font": null, "name_colour": null, "name_effect": null }),
                            cx,
                        )
                    }))
                    .child(t("Reset").into_owned()),
            );

        let mut fonts: Vec<AnyElement> = Vec::new();
        for (id, weight) in
            std::iter::once(("default", 600u16)).chain(data::NAME_FONTS.iter().copied())
        {
            let on = font == id;
            fonts.push(
                pill(SharedString::from(format!("ns-font-{id}")), on)
                    .h(px(52.))
                    .tooltip(crate::ui::kit::tooltip::tooltip(data::font_label(id)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set(json!({ "name_font": if id == "default" { Value::Null } else { json!(id) } }), cx)
                    }))
                    .child(name_style::styled_name(sample, name_style::NameLook::default().with_font(id), 20., 26., FontWeight(weight as f32), p.fg_primary))
                    .into_any_element(),
            );
        }
        let fonts = grid(5, fonts);

        let mut modes: Vec<AnyElement> = Vec::new();
        for (id, word) in [
            ("none", t("None")),
            ("solid", t("Solid")),
            ("gradient", t("Gradient")),
            ("spectrum", t("Spectrum")),
        ] {
            let now = colour.clone();
            modes.push(
                pill(SharedString::from(format!("ns-mode-{id}")), mode == id)
                    .min_h(px(44.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let next: Vec<String> = match id {
                            "none" => vec![],
                            "solid" => vec![now.first().cloned().unwrap_or_else(|| data::hex(data::NAME_SOLIDS[0]))],
                            "gradient" if now.len() == 2 => now.clone(),
                            "gradient" => data::NAME_GRADIENTS[0].iter().map(|c| data::hex(*c)).collect(),
                            _ if now.len() >= 3 => now.clone(),
                            _ => SPECTRA[0].iter().map(|c| data::hex(*c)).collect(),
                        };
                        this.set(json!({ "name_colour": if next.is_empty() { Value::Null } else { json!(next) } }), cx)
                    }))
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_primary)
                    .child(div().truncate().child(word.into_owned()))
                    .into_any_element(),
            );
        }
        let modes = grid(4, modes);

        let mut colour_part = v_flex()
            .gap(px(10.))
            .child(label(t("Choose colour").into_owned()))
            .child(modes);
        if mode != "none" {
            let mut stops = crate::ui::kit::hrow()
                .gap(px(8.))
                .flex_wrap()
                .items_center();
            for (i, c) in colour.iter().enumerate() {
                let well_label = match i {
                    0 => t("Pick a colour").into_owned(),
                    1 => t("Second colour").into_owned(),
                    _ => tf("Colour {0}", &[zrzur_i18n::Arg::Int(i as i64 + 1)]),
                };
                let weak = cx.entity().downgrade();
                let title = well_label.clone();
                let current = c.clone();
                stops = stops.child(
                    crate::ui::kit::colour_well::ColourWell::new(
                        SharedString::from(format!("ns-stop-{i}")),
                        colour_of(c).unwrap_or(p.fg_primary),
                    )
                    .label(well_label)
                    .on_click(move |_, window, cx| {
                        let weak = weak.clone();
                        ask_colour(
                            window,
                            cx,
                            title.clone(),
                            current.clone(),
                            move |value, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    let mut list = colours(&this.style, "name_colour");
                                    if i < list.len() {
                                        list[i] = value;
                                    }
                                    this.set(json!({ "name_colour": list }), cx);
                                });
                            },
                        );
                    }),
                );
            }
            if mode == "spectrum" {
                if colour.len() > 3 {
                    let list = colour.clone();
                    stops = stops.child(
                        pill("ns-stop-minus".into(), false)
                            .size(px(44.))
                            .tooltip(crate::ui::kit::tooltip::tooltip(
                                t("Remove the last colour").into_owned(),
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set(
                                    json!({ "name_colour": list[..list.len() - 1].to_vec() }),
                                    cx,
                                )
                            }))
                            .child(icon("minus", 18., p.fg_primary)),
                    );
                }
                if colour.len() < MAX_COLOURS {
                    let list = colour.clone();
                    stops = stops.child(
                        pill("ns-stop-plus".into(), false)
                            .size(px(44.))
                            .tooltip(crate::ui::kit::tooltip::tooltip(
                                t("Add a colour").into_owned(),
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let mut next = list.clone();
                                next.push(data::hex(
                                    data::NAME_SOLIDS[(list.len() * 5) % data::NAME_SOLIDS.len()],
                                ));
                                this.set(json!({ "name_colour": next }), cx)
                            }))
                            .child(icon("plus", 18., p.fg_primary)),
                    );
                }
            }
            let presets: Vec<Vec<u32>> = match mode {
                "solid" => data::NAME_SOLIDS.iter().map(|c| vec![*c]).collect(),
                "gradient" => data::NAME_GRADIENTS.iter().map(|g| g.to_vec()).collect(),
                _ => SPECTRA.iter().map(|s| s.to_vec()).collect(),
            };
            let mut grid = crate::ui::kit::hrow().flex_wrap().gap(px(6.));
            for (i, preset) in presets.into_iter().enumerate() {
                let list: Vec<String> = preset.iter().map(|c| data::hex(*c)).collect();
                let on = list == colour;
                let swatch = if preset.len() >= 2 {
                    let (a, b) = (preset[0], preset[preset.len() - 1]);
                    div().bg(linear_gradient(
                        90.,
                        linear_color_stop(rgb(a), 0.),
                        linear_color_stop(rgb(b), 1.),
                    ))
                } else {
                    div().bg(rgb(preset[0]))
                };
                grid = grid.child(
                    div()
                        .id(("ns-preset", i))
                        .p(px(3.))
                        .rounded(px(10.))
                        .border_2()
                        .border_color(if on {
                            p.accent
                        } else {
                            gpui::transparent_black()
                        })
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set(json!({ "name_colour": list.clone() }), cx)
                        }))
                        .child(
                            swatch
                                .w(px(if mode == "solid" { 28. } else { 48. }))
                                .h(px(28.))
                                .rounded(px(7.)),
                        ),
                );
            }
            colour_part = colour_part.child(stops).child(grid);
        }

        let mut effects: Vec<AnyElement> = Vec::new();
        let demo: Vec<Hsla> = if inks.is_empty() {
            vec![rgb(0x6dd5ed).into(), rgb(0xb794ff).into()]
        } else {
            inks.clone()
        };
        for id in std::iter::once(None).chain(EFFECTS.iter().map(|e| Some(*e))) {
            let on = effect.as_deref() == id;
            let word = id
                .and_then(effect_label)
                .unwrap_or_else(|| t("No effect").into_owned());
            effects.push(
                pill(
                    SharedString::from(format!("ns-effect-{}", id.unwrap_or("none"))),
                    on,
                )
                .min_h(px(72.))
                .py(px(8.))
                .flex_col()
                .gap(px(4.))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.set(json!({ "name_effect": id }), cx)),
                )
                .child(name_style::styled_name(
                    sample,
                    name_style::NameLook {
                        inks: demo.clone(),
                        chosen: Vec::new(),
                        ..name_style::NameLook::of_value(&self.style)
                    }
                    .with_effect(id)
                    .readable(),
                    22.,
                    28.,
                    FontWeight::EXTRA_BOLD,
                    p.fg_primary,
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(if on { p.fg_primary } else { p.fg_secondary })
                        .child(word),
                )
                .into_any_element(),
            );
        }
        let effects = grid(3, effects);
        let note = |s: String| {
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(p.fg_muted)
                .when(rtl, |d| d.text_right())
                .child(s)
        };

        v_flex()
            .gap(px(16.))
            .child(line)
            .child(v_flex().gap(px(10.)).child(label(t("Choose font").into_owned())).child(fonts))
            .child(colour_part)
            .child(
                v_flex()
                    .gap(px(10.))
                    .child(label(t("Choose effect").into_owned()))
                    .child(effects)
                    .when((effect.as_deref() == Some("edge") && colour.len() >= 2) || (effect.as_deref() == Some("lifted") && colour.len() == 2), |d| {
                        d.child(note(t("The first colour fills the letters, the second draws the border or the shadow.").into_owned()))
                    }),
            )
            .child(
                parts::button(&p, "ns-surprise", t("Surprise me").into_owned(), Variant::Tonal)
                    .child(icon("sparkle", 18., p.fg_primary))
                    .on_click(cx.listener(|this, _, _, cx| this.surprise(cx))),
            )
            .map(|d| {
                if self.role {
                    d.child(note(
                        t("Members with this role show this name style in this server instead of their own. Without a colour here, the role colour shows.")
                            .into_owned(),
                    ))
                } else {
                    d.child(note(
                        t("In a server, a role colour wins over yours, but your font and effect stay. On light themes your colours are darkened a little so the name stays readable.")
                            .into_owned(),
                    ))
                    .child(note(t("A server role with its own name style replaces yours in that server.").into_owned()))
                }
            })
            .into_any_element()
    }

    /// `surprise`: a font, a colour and maybe an effect, at random
    fn surprise(&mut self, cx: &mut Context<Self>) {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(7);
        let mut n = seed as u64 ^ 0x9E37_79B9_7F4A_7C15;
        let mut next = move |m: usize| {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            (n % m.max(1) as u64) as usize
        };
        let font = data::NAME_FONTS[next(data::NAME_FONTS.len())].0;
        let roll = next(100);
        let colour: Vec<String> = if roll < 35 {
            vec![data::hex(data::NAME_SOLIDS[next(data::NAME_SOLIDS.len())])]
        } else if roll < 70 {
            data::NAME_GRADIENTS[next(data::NAME_GRADIENTS.len())]
                .iter()
                .map(|c| data::hex(*c))
                .collect()
        } else {
            SPECTRA[next(SPECTRA.len())]
                .iter()
                .map(|c| data::hex(*c))
                .collect()
        };
        let effect = (next(100) < 60).then(|| EFFECTS[next(EFFECTS.len())]);
        self.set(
            json!({ "name_font": font, "name_colour": colour, "name_effect": effect }),
            cx,
        );
    }

    /// `ThemePicker`
    fn theme(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let _rtl = is_rtl();
        let theme = colours(&self.style, "theme");
        let first = theme
            .first()
            .cloned()
            .unwrap_or_else(|| "#E0195F".to_owned());
        let second = theme.get(1).cloned();
        let well = |id: &'static str,
                    label: String,
                    value: String,
                    index: usize,
                    cx: &mut Context<Self>| {
            let weak = cx.entity().downgrade();
            let title = label.clone();
            let current = value.clone();
            crate::ui::kit::colour_well::ColourWell::new(id, colour_of(&value).unwrap_or(p.accent))
                .label(label)
                .on_click(move |_, window, cx| {
                    let weak = weak.clone();
                    ask_colour(
                        window,
                        cx,
                        title.clone(),
                        current.clone(),
                        move |picked, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                let mut list = colours(&this.style, "theme");
                                if list.is_empty() {
                                    list.push("#E0195F".to_owned());
                                }
                                if index < list.len() {
                                    list[index] = picked;
                                } else {
                                    list.push(picked);
                                }
                                this.set(json!({ "theme": list }), cx);
                            });
                        },
                    );
                })
        };
        let text_button = |id: &'static str| {
            div()
                .id(id)
                .h(px(34.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_secondary)
                .hover(|d| d.text_color(p.fg_primary).bg(p.hover))
        };
        let mut custom = hrow().gap(px(10.)).items_center().flex_wrap().child(well(
            "theme-main",
            t("Main colour").into_owned(),
            first.clone(),
            0,
            cx,
        ));
        custom = match second {
            Some(c) => custom.child(well(
                "theme-second",
                t("Second colour").into_owned(),
                c,
                1,
                cx,
            )),
            None => {
                let f = first.clone();
                custom.child(
                    text_button("theme-add-second")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set(json!({ "theme": [f.clone(), "#1d1f2b"] }), cx)
                        }))
                        .child(icon("plus", 14., p.fg_secondary))
                        .child(t("Second colour").into_owned()),
                )
            }
        };
        let has = !theme.is_empty();
        custom = custom.child(
            text_button("theme-none")
                .when(!has, |d| d.opacity(0.4).cursor_default())
                .when(has, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| this.set(json!({ "theme": null }), cx)))
                })
                .child(t("None").into_owned()),
        );
        let mut presets = crate::ui::kit::hrow().flex_wrap().gap(px(8.));
        for (id, [a, b]) in data::THEME_PRESETS.iter() {
            let list = vec![data::hex(*a), data::hex(*b)];
            let on = theme.iter().map(|c| c.to_lowercase()).collect::<Vec<_>>() == list;
            presets = presets.child(
                div()
                    .id(SharedString::from(format!("theme-{id}")))
                    .min_w(px(120.))
                    .flex_1()
                    .h(px(46.))
                    .rounded(px(10.))
                    .border_2()
                    .border_color(if on {
                        p.fg_primary
                    } else {
                        gpui::transparent_black()
                    })
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(rgb(*a), 0.),
                        linear_color_stop(rgb(*b), 1.),
                    ))
                    .flex()
                    .items_end()
                    .py(px(6.))
                    .px(px(9.))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set(json!({ "theme": list.clone() }), cx)
                    }))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(gpui::white())
                            .child(data::theme_label(id)),
                    ),
            );
        }
        v_flex()
            .gap(px(12.))
            .p(px(16.))
            .child(custom)
            .child(presets)
            .into_any_element()
    }
}

/// A colour by its `#rrggbb` (the web's colour input)
fn ask_colour(
    window: &mut Window,
    cx: &mut App,
    title: String,
    current: String,
    done: impl Fn(String, &mut App) + 'static,
) {
    let dialog = super::server::layout::confirm_input(
        window,
        cx,
        title,
        String::new(),
        t("Custom colour").into_owned(),
        "#ffffff",
        None,
        t("Save").into_owned(),
        false,
        |s| colour_of(s.trim()).is_some(),
        move |dialog, window, cx| {
            let value = dialog.read(cx).value(cx).trim().to_lowercase();
            done(value, cx);
            gpui_component::WindowExt::close_dialog(window, cx);
        },
    );
    dialog.update(cx, |d, cx| d.set_value(current, window, cx));
}

impl Render for ProfileLook {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bot = self
            .state
            .read(cx)
            .store
            .me()
            .is_some_and(|u| u.bot.is_some());
        if bot {
            return div().into_any_element();
        }
        let p = colors(cx);
        let open = self.open;
        let mut rows: Vec<AnyElement> = Vec::new();
        let design = |this: &Self, row: &'static str, cx: &mut Context<Self>| {
            let (_, kind, field) = *DESIGN_ROWS.iter().find(|(r, _, _)| *r == row).expect("row");
            (
                this.design_value(field),
                (open == Some(row) || drawer_closing(row)).then(|| this.shelf(kind, field, cx)),
            )
        };
        let (v, b) = design(self, "decoration", cx);
        rows.push(self.item(
            "decoration",
            "user-circle",
            t("Avatar decoration").into_owned(),
            v,
            b,
            cx,
        ));
        let body = (open == Some("name") || drawer_closing("name")).then(|| self.name_form(cx));
        rows.push(self.item(
            "name",
            "text-aa",
            t("Name style").into_owned(),
            self.name_value(),
            body,
            cx,
        ));
        let (v, b) = design(self, "nameplate", cx);
        rows.push(self.item(
            "nameplate",
            "identification-card",
            t("Nameplate").into_owned(),
            v,
            b,
            cx,
        ));
        let (v, b) = design(self, "effect", cx);
        rows.push(self.item(
            "effect",
            "sparkle",
            t("Profile effect").into_owned(),
            v,
            b,
            cx,
        ));
        let (v, b) = design(self, "frame", cx);
        rows.push(self.item(
            "frame",
            "user-focus",
            t("Profile frame").into_owned(),
            v,
            b,
            cx,
        ));

        let mut look = section(t("Look").into_owned());
        for r in rows {
            look = look.child(r);
        }
        let theme = self.theme(cx);
        v_flex()
            .gap(px(32.))
            .child(look.render(&p))
            .child(
                section(t("Profile theme").into_owned())
                    .child(theme)
                    .render(&p),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_kept_to_hex() {
        let style = json!({ "name_colour": ["#ff0000", "red", "#00ff00", 3] });
        assert_eq!(
            colours(&style, "name_colour"),
            vec!["#ff0000".to_owned(), "#00ff00".to_owned()]
        );
        assert!(!safe_id("../x"));
        assert!(safe_id("01HXYZ_a-b"));
    }
}
