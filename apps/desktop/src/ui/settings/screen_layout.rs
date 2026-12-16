//! (lane setx) Appearance → Screen layout (`screen-layout`), ported from
//! the web's `settings/user/appearance/ScreenLayoutSettings.tsx`, with the
//! store logic of `state/stores/screenLayoutLogic.ts` (presets, setups,
//! split / move / remove a part) and `ScreenLayout.ts` (saved on this
//! device under the web's key, `<data dir>/state/screenLayout.json`).
//!
//! The frame reads these choices with [`get`]: `ui/screen_parts/` draws
//! the parts and `ui/screens/` the windows (lane gaps: this said "no native
//! backend yet", which stopped being true).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use zrzur_i18n::t;

use super::parts::{self, border_subtle, hrow, row, section, text};
use super::setx_kit::start;
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::colors;

pub const MAX_SETUPS: usize = 6;
pub const MAX_SETUP_NAME: usize = 32;
pub const MIN_PARTS: usize = 2;
pub const MAX_PARTS: usize = 4;

pub const PART_KINDS: [&str; 5] = ["here", "place", "channels", "members", "call"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Part {
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub size: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Setup {
    pub id: String,
    pub name: String,
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// `ScreenLayoutState`
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Layout {
    pub mode: String,
    pub parts: Vec<Part>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setups: Vec<Setup>,
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// `partId`
fn part_id() -> String {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    format!("p{}{}", radix36(ms), radix36(COUNTER.fetch_add(1, AtomicOrdering::Relaxed)))
}

fn radix36(mut n: u64) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    if n == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while n > 0 {
        out.push(D[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

fn make(kind: &str, size: f64, path: Option<String>) -> Part {
    Part { id: part_id(), kind: kind.into(), path, size, folded: false }
}

/// `preset`
pub fn preset(id: &str, second: Option<String>) -> Vec<Part> {
    match id {
        "rooms" => vec![make("here", 46., None), make("place", 38., second), make("members", 16., None)],
        "call" => vec![make("members", 18., None), make("here", 50., None), make("place", 32., second)],
        "stream" => vec![make("call", 22., None), make("here", 56., None), make("channels", 22., None)],
        _ => vec![make("channels", 24., None), make("here", 52., None), make("members", 24., None)],
    }
}

impl Default for Layout {
    fn default() -> Self {
        // (lane screens, Maher 2026-12-15) the channel list keeps its side
        // (beside the rail; the right in Arabic) until an arrangement that
        // moves it is picked: the first parts are the page and the members
        Self { mode: "off".into(), parts: vec![make("here", 66., None), make("members", 34., None)], text: None, setups: vec![] }
    }
}

/// `cleanScreenLayout` (the parts of it a saved file needs)
fn clean(mut l: Layout) -> Layout {
    l.mode = if l.mode == "auto" || l.mode == "tall" { "auto".into() } else { "off".into() };
    if !matches!(l.text.as_deref(), Some("large" | "larger")) {
        l.text = None;
    }
    l.parts.retain(|p| PART_KINDS.contains(&p.kind.as_str()));
    let mut seen = false;
    l.parts.retain(|p| if p.kind == "here" { !std::mem::replace(&mut seen, true) } else { true });
    if !seen {
        l.parts.insert(0, make("here", 50., None));
    }
    l.parts.truncate(MAX_PARTS);
    if l.parts.len() < MIN_PARTS {
        l.parts = preset("chat", None);
    }
    l.setups.truncate(MAX_SETUPS);
    l
}

fn file() -> std::path::PathBuf {
    crate::session::data_dir().join("state").join("screenLayout.json")
}

static LAYOUT: Mutex<Option<Layout>> = Mutex::new(None);

/// The saved layout (read once from disk).
pub fn get() -> Layout {
    let mut g = LAYOUT.lock();
    g.get_or_insert_with(|| {
        std::fs::read(file()).ok().and_then(|b| serde_json::from_slice::<Layout>(&b).ok()).map(clean).unwrap_or_default()
    })
    .clone()
}

pub fn set(l: Layout) {
    let l = clean(l);
    if let Ok(json) = serde_json::to_vec_pretty(&l) {
        let path = file();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, json);
    }
    *LAYOUT.lock() = Some(l);
}

pub fn change(f: impl FnOnce(&mut Layout)) {
    let mut l = get();
    f(&mut l);
    set(l);
}

/// `setKind`
fn set_kind(parts: &[Part], id: &str, kind: &str) -> Vec<Part> {
    let Some(target) = parts.iter().find(|p| p.id == id).cloned() else { return parts.to_vec() };
    if kind == "here" && target.kind != "here" {
        return parts
            .iter()
            .map(|p| {
                if p.id == id {
                    Part { kind: "here".into(), path: None, ..p.clone() }
                } else if p.kind == "here" {
                    Part { kind: target.kind.clone(), path: target.path.clone(), ..p.clone() }
                } else {
                    p.clone()
                }
            })
            .collect();
    }
    if target.kind == "here" && kind != "here" {
        let other = parts.iter().find(|p| p.id != id).map(|p| p.id.clone()).unwrap_or_default();
        return parts
            .iter()
            .map(|p| {
                if p.id == id {
                    Part { kind: kind.into(), ..p.clone() }
                } else if p.id == other {
                    Part { kind: "here".into(), path: None, ..p.clone() }
                } else {
                    p.clone()
                }
            })
            .collect();
    }
    parts
        .iter()
        .map(|p| if p.id == id { Part { kind: kind.into(), path: if kind == "place" { p.path.clone() } else { None }, ..p.clone() } } else { p.clone() })
        .collect()
}

/// `splitPart`
fn split_part(parts: &[Part], id: &str, kind: &str) -> Vec<Part> {
    if parts.len() >= MAX_PARTS {
        return parts.to_vec();
    }
    let Some(at) = parts.iter().position(|p| p.id == id) else { return parts.to_vec() };
    let half = parts[at].size / 2.;
    let mut next = parts.to_vec();
    next[at] = Part { size: half, folded: false, ..parts[at].clone() };
    next.insert(at + 1, make(if kind == "here" { "members" } else { kind }, half, None));
    next
}

/// `removePart`
fn remove_part(parts: &[Part], id: &str) -> Vec<Part> {
    if parts.len() <= MIN_PARTS {
        return parts.to_vec();
    }
    let Some(at) = parts.iter().position(|p| p.id == id) else { return parts.to_vec() };
    if parts[at].kind == "here" {
        return parts.to_vec();
    }
    let mut next: Vec<Part> = parts.iter().filter(|p| p.id != id).cloned().collect();
    let heir = at.saturating_sub(1);
    next[heir].size += parts[at].size;
    next
}

/// `movePart`
fn move_part(parts: &[Part], id: &str, by: isize) -> Vec<Part> {
    let Some(at) = parts.iter().position(|p| p.id == id) else { return parts.to_vec() };
    let to = at as isize + by;
    if to < 0 || to as usize >= parts.len() {
        return parts.to_vec();
    }
    let mut next = parts.to_vec();
    next.swap(at, to as usize);
    next
}

/// `saveSetup`
fn save_setup(l: &mut Layout, name: &str) {
    let clean: String = name.trim().chars().take(MAX_SETUP_NAME).collect();
    if clean.is_empty() {
        return;
    }
    let same = l.setups.iter().position(|s| s.name.to_lowercase() == clean.to_lowercase());
    let setup = Setup {
        id: same.map(|i| l.setups[i].id.clone()).unwrap_or_else(part_id),
        name: clean,
        parts: l.parts.clone(),
        text: l.text.clone(),
    };
    match same {
        Some(i) => l.setups[i] = setup,
        None if l.setups.len() < MAX_SETUPS => l.setups.push(setup),
        None => {}
    }
}

/// `applySetup`
pub fn apply_setup(l: &mut Layout, id: &str) {
    if let Some(s) = l.setups.iter().find(|s| s.id == id).cloned() {
        l.parts = s.parts.into_iter().map(|p| Part { id: part_id(), ..p }).collect();
        l.text = s.text;
    }
}

fn kind_name(kind: &str) -> String {
    match kind {
        "here" => t("Where I am"),
        "place" => t("A place of its own"),
        "channels" => t("Channel list"),
        "members" => t("Members"),
        _ => t("The call"),
    }
    .into_owned()
}

pub struct ScreenLayoutPage {
    _state: Entity<AppState>,
    draft: Entity<InputState>,
}

impl ScreenLayoutPage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.new(|cx| InputState::new(window, cx).placeholder(t("Name, such as Stream").into_owned()));
        cx.subscribe_in(&draft, window, |this, _, ev: &InputEvent, window, cx| {
            match ev {
                InputEvent::PressEnter { .. } => this.save(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }
        })
        .detach();
        Self { _state: state, draft }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.draft.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        change(|l| save_setup(l, &name));
        self.draft.update(cx, |d, cx| d.set_value("", window, cx));
        cx.notify();
    }
}

/// `presetCard`'s little picture (`mini`): the parts as rows by size.
fn mini(p: &Palette, sizes: &[f64]) -> AnyElement {
    let total: f64 = sizes.iter().sum::<f64>().max(1.);
    let mut col = v_flex().h(px(84.)).p(px(4.)).gap(px(3.)).rounded(px(6.)).bg(p.bg_input);
    for s in sizes {
        col = col.child(div().w_full().h(relative((*s / total) as f32 * 0.93)).rounded(px(3.)).bg(p.card_hover));
    }
    col.into_any_element()
}

/// `iconButton`: 30px, radius 6, muted, hover nav colour; disabled 0.35.
fn icon_btn(p: &Palette, id: SharedString, icon: L, disabled: bool, on: impl Fn(&mut gpui::App) + 'static) -> AnyElement {
    let hover = p.hover;
    let fg = p.fg_primary;
    div()
        .id(id)
        .flex_none()
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .text_color(p.fg_muted)
        .when(disabled, |d| d.opacity(0.35))
        .when(!disabled, |d| d.cursor_pointer().hover(move |d| d.bg(hover).text_color(fg)).on_click(move |_, _, cx| on(cx)))
        .child(Icon::new(icon).size(px(16.)))
        .into_any_element()
}

/// `addButton`: accent text, 14/600, underline on hover.
fn add_btn(p: &Palette, id: &'static str, label: String, disabled: bool, on: impl Fn(&mut Window, &mut gpui::App) + 'static) -> AnyElement {
    div()
        .id(id)
        .flex_none()
        .py(px(6.))
        .px(px(2.))
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.accent_text)
        .when(disabled, |d| d.opacity(0.4))
        .when(!disabled, |d| d.cursor_pointer().hover(|d| d.underline()).on_click(move |_, w, cx| on(w, cx)))
        .child(label)
        .into_any_element()
}

/// `PartRow`: padding 8/12, gap 10, radius 6, subtle border, card colour.
fn part_row(p: &Palette) -> gpui::Div {
    hrow()
        .w_full()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(8.))
        .mb(px(8.))
        .rounded(px(6.))
        .border_1()
        .border_color(border_subtle())
        .bg(p.card)
}

/// `Note`: 13px muted, 1.5 line height, 4px above and 8 below.
fn note(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(div().mt(px(4.)).mb(px(8.)).text_size(px(13.)).line_height(px(19.5)).text_color(p.fg_muted).child(s.into()))
}

impl Render for ScreenLayoutPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let l = get();
        let view = cx.entity().downgrade();

        let mode = l.mode.clone();
        let text_size = l.text.clone().unwrap_or_else(|| "normal".into());
        let mut first = section(t("Screen layout")).row(
            row("sl-mode", t("Parts on top of each other"))
                .icon(L::Columns2)
                .description(t("For a screen turned on its side or a tall window: the window in parts on top of each other, each showing what you choose. Saved on this device only."))
                .control(parts::segmented(
                    &p,
                    "sl-mode-s",
                    &mode,
                    vec![("off".to_owned(), t("Off").into_owned().into(), None), ("auto".to_owned(), t("When the screen is tall").into_owned().into(), None)],
                    {
                        let view = view.clone();
                        move |m, _, cx| {
                            change(|l| l.mode = m);
                            let _ = view.update(cx, |_, cx| cx.notify());
                        }
                    },
                )),
        );
        if l.mode == "auto" {
            first = first.child(div().px(px(16.)).child(note(&p, t("Turn the screen on its side, or make the window taller than wide, and the parts appear at once. Turn it back and the usual layout returns."))));
        }
        first = first.row(
            row("sl-text", t("Text size in the parts"))
                .icon(L::CaseSensitive)
                .description(t("Larger text and pictures, to read the screen from further away."))
                .control(parts::segmented(
                    &p,
                    "sl-text-s",
                    &text_size,
                    vec![
                        ("normal".to_owned(), t("Normal").into_owned().into(), None),
                        ("large".to_owned(), t("Large").into_owned().into(), None),
                        ("larger".to_owned(), t("Larger").into_owned().into(), None),
                    ],
                    {
                        let view = view.clone();
                        move |v, _, cx| {
                            change(|l| l.text = (v != "normal").then_some(v));
                            let _ = view.update(cx, |_, cx| cx.notify());
                        }
                    },
                )),
        );

        // Ready arrangements: cards in a grid (min 170, gap 10)
        let presets = [
            ("chat", t("Chat"), t("Channel list, where you are, members")),
            ("rooms", t("Two places"), t("Where you are, a second place under it, members")),
            ("call", t("Call"), t("Members, the call in the middle, a channel under it")),
            ("stream", t("Streaming"), t("For a screen beside the game: who speaks, the chat, the channel list")),
        ];
        let accent = p.accent;
        let mut grid = hrow().w_full().flex_wrap().items_stretch().gap(px(10.));
        for (id, name, about) in presets {
            let sizes: Vec<f64> = preset(id, None).iter().map(|x| x.size).collect();
            let view = view.clone();
            grid = grid.child(
                v_flex()
                    .id(SharedString::from(format!("sl-preset-{id}")))
                    .flex_1()
                    .min_w(px(170.))
                    .gap(px(6.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(border_subtle())
                    .bg(p.card)
                    .cursor_pointer()
                    .hover(move |d| d.border_color(accent))
                    .on_click(move |_, _, cx| {
                        change(|l| {
                            let second = l.parts.iter().find(|x| x.kind == "place").and_then(|x| x.path.clone());
                            l.parts = preset(id, second);
                        });
                        let _ = view.update(cx, |_, cx| cx.notify());
                    })
                    .child(mini(&p, &sizes))
                    .child(start(text(name, 14., 20., FontWeight::BOLD, p.fg_primary)))
                    .child(start(text(about, 12., 17., FontWeight::NORMAL, p.fg_muted))),
            );
        }
        let ready = section(t("Ready arrangements")).bare().child(grid);

        // Your setups
        let mut setups = section(t("Your setups")).bare().child(note(&p, t("Save the parts as they are now under a name, such as Stream or Moderation, and switch back with one click. Each part's menu lists them too.")));
        for s in &l.setups {
            let (use_id, rm_id) = (s.id.clone(), s.id.clone());
            let (v1, v2) = (view.clone(), view.clone());
            setups = setups.child(
                part_row(&p)
                    .child(Icon::new(L::LayoutGrid).size(px(16.)).text_color(p.fg_secondary))
                    .child(crate::ui::settings::parts::text_one(s.name.clone(), 14., 20., FontWeight::BOLD, p.fg_primary).truncate())
                    .child(div().flex_1())
                    .child(add_btn(&p, "sl-use", t("Use").into_owned(), false, move |_, cx| {
                        change(|l| apply_setup(l, &use_id));
                        let _ = v1.update(cx, |_, cx| cx.notify());
                    }))
                    .child(icon_btn(&p, SharedString::from(format!("sl-forget-{}", s.id)), L::Trash, false, move |cx| {
                        change(|l| l.setups.retain(|x| x.id != rm_id));
                        let _ = v2.update(cx, |_, cx| cx.notify());
                    })),
            );
        }
        let draft = self.draft.read(cx).value().trim().to_owned();
        let full = l.setups.len() >= MAX_SETUPS && !l.setups.iter().any(|s| s.name.to_lowercase() == draft.to_lowercase());
        let save_view = view.clone();
        setups = setups.child(
            hrow()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(px(12.))
                .child(div().flex_1().min_w(px(200.)).child(crate::ui::kit::TextField::new("screen-layout-draft", &self.draft)))
                .child(add_btn(&p, "sl-save", t("Save the parts as a setup").into_owned(), draft.is_empty() || full, move |w, cx| {
                    let _ = save_view.update(cx, |this, cx| this.save(w, cx));
                })),
        );
        if l.setups.len() >= MAX_SETUPS {
            setups = setups.child(note(&p, t("Six setups is the most. Forget one to save another, or save under the same name to replace it.")));
        }

        // Parts, top to bottom
        let mut list = section(t("Parts, top to bottom")).bare().child(note(&p, t("Each part has a bar at its top: choose there what it shows (a channel of any server, a conversation, a voice room…), split it, move it or fold it. Drag the line between two parts to resize them.")));
        let n = l.parts.len();
        for (i, part) in l.parts.iter().enumerate() {
            let pid = part.id.clone();
            let current = part.kind.clone();
            let menu_view = view.clone();
            let select = parts::select(&p, SharedString::from(format!("sl-kind-{pid}")), kind_name(&part.kind), 220., {
                let pid = pid.clone();
                move |mut menu, _, _| {
                    for k in PART_KINDS {
                        let (pid, v) = (pid.clone(), menu_view.clone());
                        menu = menu.item(SelectItem::new(kind_name(k)).checked(current == k).on_click(move |_, _, cx| {
                            change(|l| l.parts = set_kind(&l.parts, &pid, k));
                            let _ = v.update(cx, |_, cx| cx.notify());
                        }));
                    }
                    menu
                }
            });
            let (up, down, rm) = (pid.clone(), pid.clone(), pid.clone());
            let (v1, v2, v3) = (view.clone(), view.clone(), view.clone());
            list = list.child(
                part_row(&p)
                    .child(div().w(px(20.)).font_weight(FontWeight::BOLD).text_color(p.accent_text).child(format!("{}", i + 1)))
                    .child(select)
                    .child(div().flex_1())
                    .child(icon_btn(&p, SharedString::from(format!("sl-up-{pid}")), L::ChevronUp, i == 0, move |cx| {
                        change(|l| l.parts = move_part(&l.parts, &up, -1));
                        let _ = v1.update(cx, |_, cx| cx.notify());
                    }))
                    .child(icon_btn(&p, SharedString::from(format!("sl-down-{pid}")), L::ChevronDown, i + 1 == n, move |cx| {
                        change(|l| l.parts = move_part(&l.parts, &down, 1));
                        let _ = v2.update(cx, |_, cx| cx.notify());
                    }))
                    .child(icon_btn(&p, SharedString::from(format!("sl-rm-{pid}")), L::Trash, n <= MIN_PARTS || part.kind == "here", move |cx| {
                        change(|l| l.parts = remove_part(&l.parts, &rm));
                        let _ = v3.update(cx, |_, cx| cx.notify());
                    })),
            );
        }
        if n < MAX_PARTS {
            let v = view.clone();
            list = list.child(add_btn(&p, "sl-add", t("Add a part").into_owned(), false, move |_, cx| {
                change(|l| {
                    if let Some(last) = l.parts.last().map(|x| x.id.clone()) {
                        l.parts = split_part(&l.parts, &last, "place");
                    }
                });
                let _ = v.update(cx, |_, cx| cx.notify());
            }));
        }
        v_flex().w_full().gap(px(24.)).child(first.render(&p)).child(ready.render(&p)).child(setups.render(&p)).child(list.render(&p))
    }
}
