//! The one select / dropdown of the app (`components/design/FloatingSelect.tsx`,
//! lane controls 2026-12-15). Every select of every screen draws through
//! here: [`Select`] with a list of [`SelectOption`]s, or [`Select::menu`]
//! with a [`SelectMenu`] builder (the old `PopupMenu` closures of
//! `settings::parts::select` and `modals::frame::select_field` build one).
//!
//! - Trigger: the value (and its icon or leading picture) and a chevron that
//!   turns half a turn as the list opens; field colours, radius
//!   `--z-shape-field`, at least 36 high, padding 7 12 (10 at the chevron
//!   side); hover `--z-field-border-hover`; open or focused: the accent
//!   border and the focus shadow; disabled 50 %.
//! - List: anchored under the trigger (above it when there is no room),
//!   at least as wide as the trigger, the popover surface, border and lift
//!   of the theme, radius `--z-shape-menu`, padding 8, rows 36 high with 12
//!   at the sides and radius `--z-shape-row`, a hover fill, the chosen row
//!   marked with an accent border (Maher: no check marks). Headers and
//!   separators. At most 320 high, then it scrolls. Opens with a short fade
//!   and a 6 px drop (GPUI cannot scale a div); still with reduced motion.
//! - Keyboard (the trigger keeps the focus): Enter / Space / Down open;
//!   Up / Down / Home / End move; Enter / Space choose; Esc and Tab close;
//!   typing letters jumps to the first row that starts with them.
//! - Right-to-left: the row, the text and the list's anchor mirror.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, KeyboardClickEvent, ParentElement, Pixels, RenderOnce, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred, div,
    point, prelude::FluentBuilder, px, radians,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;

use super::presence::{Curve, tween};
use super::{hrow, icon::icon, start, surface::popover, tokens, weight};

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Leading = Rc<dyn Fn(&App) -> AnyElement>;

// ------------------------------------------------------------ options

#[derive(Clone)]
pub struct SelectOption {
    pub value: SharedString,
    pub label: SharedString,
    pub icon: Option<&'static str>,
    pub disabled: bool,
    header: bool,
    leading: Option<Leading>,
}

impl SelectOption {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            icon: None,
            disabled: false,
            header: false,
            leading: None,
        }
    }
    /// A section header (not choosable).
    pub fn header(label: impl Into<SharedString>) -> Self {
        let mut o = Self::new("", label);
        o.header = true;
        o
    }
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    /// A picture before the label (a flag, an avatar), also on the trigger
    /// while this option is the value.
    pub fn leading(mut self, f: impl Fn(&App) -> AnyElement + 'static) -> Self {
        self.leading = Some(Rc::new(f));
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
}

// ------------------------------------------------------------ menu builder

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Item,
    Header,
    Separator,
}

enum RowIcon {
    Kit(&'static str),
    Comp(Icon),
}

/// One row of a [`SelectMenu`]: the same calls as gpui-component's
/// `PopupMenuItem` (`new`, `checked`, `on_click`, `disabled`, `icon`,
/// `danger`), so a menu closure moves over by renaming the type.
pub struct SelectItem {
    kind: Kind,
    label: SharedString,
    icon: Option<RowIcon>,
    leading: Option<Leading>,
    checked: bool,
    disabled: bool,
    danger: bool,
    handler: Option<Handler>,
}

impl SelectItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            kind: Kind::Item,
            label: label.into(),
            icon: None,
            leading: None,
            checked: false,
            disabled: false,
            danger: false,
            handler: None,
        }
    }
    /// A section header.
    pub fn label(label: impl Into<SharedString>) -> Self {
        let mut i = Self::new(label);
        i.kind = Kind::Header;
        i
    }
    pub fn separator() -> Self {
        let mut i = Self::new("");
        i.kind = Kind::Separator;
        i
    }
    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(RowIcon::Comp(icon.into()));
        self
    }
    pub fn leading(mut self, f: impl Fn(&App) -> AnyElement + 'static) -> Self {
        self.leading = Some(Rc::new(f));
        self
    }
    /// The chosen row (drawn with the accent border).
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.handler = Some(Rc::new(f));
        self
    }
}

/// The rows of a select, built each time the list draws.
#[derive(Default)]
pub struct SelectMenu {
    items: Vec<SelectItem>,
    max_h: Option<f32>,
    min_w: Option<f32>,
}

impl SelectMenu {
    pub fn item(mut self, item: SelectItem) -> Self {
        self.items.push(item);
        self
    }
    /// A section header.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.items.push(SelectItem::label(label));
        self
    }
    pub fn separator(mut self) -> Self {
        if self.items.last().is_some_and(|i| i.kind != Kind::Separator) {
            self.items.push(SelectItem::separator());
        }
        self
    }
    /// The list always scrolls past its height (kept for old callers).
    pub fn scrollable(self, _on: bool) -> Self {
        self
    }
    pub fn max_h(mut self, h: impl Into<Pixels>) -> Self {
        self.max_h = Some(f32::from(h.into()));
        self
    }
    pub fn min_w(mut self, w: impl Into<Pixels>) -> Self {
        self.min_w = Some(f32::from(w.into()));
        self
    }
}

type Builder = Rc<dyn Fn(SelectMenu, &mut Window, &mut App) -> SelectMenu>;
type TriggerFn = Rc<dyn Fn(TriggerState, &mut Window, &mut App) -> AnyElement>;

enum Source {
    Options(Vec<SelectOption>),
    Menu(Builder),
}

/// What a custom trigger draws from.
pub struct TriggerState {
    pub label: SharedString,
    /// 0 closed .. 1 open (the chevron's turn)
    pub open: f32,
    pub focused: bool,
    pub leading: Option<AnyElement>,
}

/// The chevron of a trigger: half a turn as `open` goes 0 → 1.
pub fn chevron(open: f32, size: f32, color: gpui::Hsla) -> Icon {
    Icon::new(L::ChevronDown)
        .size(px(size))
        .text_color(color)
        .rotate(radians(open.clamp(0., 1.) * std::f32::consts::PI))
}

// ------------------------------------------------------------ state

struct Entry {
    label: SharedString,
    enabled: bool,
    selected: bool,
    handler: Option<Handler>,
}

struct St {
    open: bool,
    hi: Option<usize>,
    init: bool,
    typed: String,
    typed_at: Option<Instant>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    entries: Rc<RefCell<Vec<Entry>>>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// the last input was a key (the focus ring shows, as `:focus-visible`)
    kb: bool,
    /// the trigger had the focus while open (Tab away closes the list)
    held: bool,
}

thread_local! {
    static DEV_OPEN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// (dev) `select-open <id>`: opens the select with that element id at its
/// next draw (screenshots of open lists).
pub fn dev_open(id: &str) {
    DEV_OPEN.with(|d| *d.borrow_mut() = Some(id.trim().to_owned()));
}

fn set_open(st: &gpui::Entity<St>, on: bool, cx: &mut App) {
    st.update(cx, |s, cx| {
        if s.open != on {
            s.open = on;
            s.init = on;
            s.hi = None;
            s.typed.clear();
            cx.notify();
        }
    });
}

fn activate(st: &gpui::Entity<St>, ix: usize, window: &mut Window, cx: &mut App) {
    let handler = {
        let s = st.read(cx);
        let e = s.entries.borrow();
        e.get(ix)
            .filter(|e| e.enabled)
            .and_then(|e| e.handler.clone())
    };
    set_open(st, false, cx);
    if let Some(h) = handler {
        h(
            &ClickEvent::Keyboard(KeyboardClickEvent::default()),
            window,
            cx,
        );
    }
    window.refresh();
}

gpui::actions!(
    zrzur_select,
    [
        SelectEscape,
        SelectDown,
        SelectUp,
        SelectHome,
        SelectEnd,
        SelectConfirm,
    ]
);

/// The key context of a select's trigger: its keys win over the page's
/// (Esc closes the list, not the settings).
const KEY_CONTEXT: &str = "ZrzurSelect";

fn bind_keys_once(cx: &mut App) {
    thread_local! {
        static BOUND: Cell<bool> = const { Cell::new(false) };
    }
    if BOUND.with(|b| b.replace(true)) {
        return;
    }
    let c = Some(KEY_CONTEXT);
    cx.bind_keys([
        gpui::KeyBinding::new("escape", SelectEscape, c),
        gpui::KeyBinding::new("down", SelectDown, c),
        gpui::KeyBinding::new("up", SelectUp, c),
        gpui::KeyBinding::new("home", SelectHome, c),
        gpui::KeyBinding::new("end", SelectEnd, c),
        gpui::KeyBinding::new("enter", SelectConfirm, c),
        gpui::KeyBinding::new("space", SelectConfirm, c),
    ]);
}

fn mark_keyboard(st: &gpui::Entity<St>, cx: &mut App) {
    if !st.read(cx).kb {
        st.update(cx, |s, cx| {
            s.kb = true;
            cx.notify();
        });
    }
}

/// One key on the trigger; false when the select has no use for it (the
/// key goes on to the page).
fn handle_key(
    st: &gpui::Entity<St>,
    key: &str,
    key_char: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    mark_keyboard(st, cx);
    let open = st.read(cx).open;
    if !open {
        if matches!(key, "enter" | "space" | "down" | "up") {
            set_open(st, true, cx);
            return true;
        }
        return false;
    }
    let (entries, hi) = {
        let s = st.read(cx);
        (s.entries.clone(), s.hi)
    };
    let enabled: Vec<usize> = entries
        .borrow()
        .iter()
        .enumerate()
        .filter(|(_, e)| e.enabled)
        .map(|(i, _)| i)
        .collect();
    let mv = |to: Option<usize>, cx: &mut App| {
        if let Some(to) = to {
            st.update(cx, |s, cx| {
                s.hi = Some(to);
                s.scroll.scroll_to_item(to);
                cx.notify();
            });
        }
    };
    match key {
        "escape" => {
            set_open(st, false, cx);
            true
        }
        "tab" => {
            set_open(st, false, cx);
            false
        }
        "down" => {
            let next = match hi {
                Some(h) => enabled.iter().copied().find(|&i| i > h).or(Some(h)),
                None => enabled.first().copied(),
            };
            mv(next, cx);
            true
        }
        "up" => {
            let prev = match hi {
                Some(h) => enabled.iter().rev().copied().find(|&i| i < h).or(Some(h)),
                None => enabled.last().copied(),
            };
            mv(prev, cx);
            true
        }
        "home" | "pageup" => {
            mv(enabled.first().copied(), cx);
            true
        }
        "end" | "pagedown" => {
            mv(enabled.last().copied(), cx);
            true
        }
        "enter" | "space" => {
            if let Some(h) = hi {
                activate(st, h, window, cx);
            } else {
                set_open(st, false, cx);
            }
            true
        }
        _ => {
            // type-ahead
            let Some(ch) = key_char.filter(|c| c.chars().count() == 1 && !c.trim().is_empty())
            else {
                return false;
            };
            let now = Instant::now();
            let typed = st.update(cx, |s, _| {
                let fresh = s
                    .typed_at
                    .is_none_or(|at| now.duration_since(at) > Duration::from_millis(800));
                if fresh {
                    s.typed.clear();
                }
                s.typed.push_str(&ch.to_lowercase());
                s.typed_at = Some(now);
                s.typed.clone()
            });
            let norm = |l: &str| {
                l.chars()
                    .filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{2066}'..='\u{2069}'))
                    .collect::<String>()
                    .trim_start()
                    .to_lowercase()
            };
            let hit = {
                let list = entries.borrow();
                // one letter again: the next row with it
                let single = typed.chars().count() == 1;
                let after = if single {
                    hi.map(|h| h + 1).unwrap_or(0)
                } else {
                    hi.unwrap_or(0)
                };
                enabled
                    .iter()
                    .copied()
                    .filter(|&i| i >= after)
                    .chain(enabled.iter().copied().filter(|&i| i < after))
                    .find(|&i| norm(&list[i].label).starts_with(&typed))
            };
            mv(hit, cx);
            true
        }
    }
}

/// Keys no binding took (Tab, letters for type-ahead).
fn on_key(st: &gpui::Entity<St>, ev: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let m = &ev.keystroke.modifiers;
    if m.control || m.alt || m.platform {
        return;
    }
    let key = ev.keystroke.key.as_str();
    // the typed character (a plain letter key when the platform gives none)
    let typed = ev
        .keystroke
        .key_char
        .as_deref()
        .or((key.chars().count() == 1).then_some(key));
    if handle_key(st, key, typed, window, cx) {
        cx.stop_propagation();
    }
}

/// A bound key: handled here, or passed on to the page's binding.
fn on_bound(st: &gpui::Entity<St>, key: &str, window: &mut Window, cx: &mut App) {
    if !handle_key(st, key, None, window, cx) {
        cx.propagate();
    }
}

// ------------------------------------------------------------ the select

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    value: Option<SharedString>,
    source: Source,
    label: Option<SharedString>,
    placeholder: Option<SharedString>,
    disabled: bool,
    full_width: bool,
    width: Option<f32>,
    min_h: f32,
    menu_min_w: Option<f32>,
    trigger: Option<TriggerFn>,
    on_change: Option<Rc<dyn Fn(SharedString, &mut Window, &mut App)>>,
}

impl Select {
    pub fn new(
        id: impl Into<ElementId>,
        value: Option<impl Into<SharedString>>,
        options: Vec<SelectOption>,
    ) -> Self {
        Self {
            id: id.into(),
            value: value.map(Into::into),
            source: Source::Options(options),
            label: None,
            placeholder: None,
            disabled: false,
            full_width: true,
            width: None,
            min_h: 36.,
            menu_min_w: None,
            trigger: None,
            on_change: None,
        }
    }
    /// A select whose rows a [`SelectMenu`] closure builds; `value` is the
    /// text the trigger shows (the row with that label is the chosen one
    /// unless a row is `checked`).
    pub fn menu(
        id: impl Into<ElementId>,
        value: impl Into<SharedString>,
        build: impl Fn(SelectMenu, &mut Window, &mut App) -> SelectMenu + 'static,
    ) -> Self {
        let mut s = Self::new(id, Some(value), vec![]);
        s.source = Source::Menu(Rc::new(build));
        s
    }
    pub fn label(mut self, l: impl Into<SharedString>) -> Self {
        self.label = Some(l.into());
        self
    }
    pub fn placeholder(mut self, p: impl Into<SharedString>) -> Self {
        self.placeholder = Some(p.into());
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    /// Only as wide as its text (the default fills the row).
    pub fn compact(mut self) -> Self {
        self.full_width = false;
        self
    }
    /// A fixed trigger width.
    pub fn width(mut self, w: f32) -> Self {
        self.width = Some(w);
        self.full_width = false;
        self
    }
    /// A taller trigger (the Language picker: 52).
    pub fn min_h(mut self, h: f32) -> Self {
        self.min_h = h;
        self
    }
    pub fn menu_min_w(mut self, w: f32) -> Self {
        self.menu_min_w = Some(w);
        self
    }
    /// Draw the trigger yourself (a heading word, the sign-in language
    /// button); the click, focus and keys stay here.
    pub fn trigger(
        mut self,
        f: impl Fn(TriggerState, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        self.trigger = Some(Rc::new(f));
        self
    }
    pub fn on_change(mut self, f: impl Fn(SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// The rows as one list, with the chosen row marked.
    fn rows(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) -> (Vec<SelectItem>, Option<f32>, Option<f32>) {
        match &self.source {
            Source::Options(opts) => {
                let items = opts
                    .iter()
                    .map(|o| {
                        if o.header {
                            return SelectItem::label(o.label.clone());
                        }
                        let mut i = SelectItem::new(o.label.clone())
                            .checked(Some(&o.value) == self.value.as_ref())
                            .disabled(o.disabled);
                        i.icon = o.icon.map(RowIcon::Kit);
                        i.leading = o.leading.clone();
                        if let Some(f) = self.on_change.clone() {
                            let v = o.value.clone();
                            i.handler = Some(Rc::new(move |_, w, cx| f(v.clone(), w, cx)));
                        }
                        i
                    })
                    .collect();
                (items, None, None)
            }
            Source::Menu(build) => {
                let m = build(SelectMenu::default(), window, cx);
                let mut items = m.items;
                if !items.iter().any(|i| i.checked) {
                    if let Some(v) = &self.value {
                        if let Some(i) = items
                            .iter_mut()
                            .find(|i| i.kind == Kind::Item && &i.label == v)
                        {
                            i.checked = true;
                        }
                    }
                }
                (items, m.max_h, m.min_w)
            }
        }
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let rtl = super::rtl();
        let st = window.use_keyed_state((self.id.clone(), "select"), cx, |_, cx| St {
            open: false,
            hi: None,
            init: false,
            typed: String::new(),
            typed_at: None,
            bounds: Rc::new(Cell::new(Bounds::default())),
            entries: Rc::new(RefCell::new(Vec::new())),
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            kb: false,
            held: false,
        });
        let enabled = !self.disabled;
        bind_keys_once(cx);

        // (dev) `select-open <id>`
        let want_dev = DEV_OPEN.with(|d| {
            let mut d = d.borrow_mut();
            if d.as_deref() == Some(self.id.to_string().as_str()) {
                d.take();
                true
            } else {
                false
            }
        });
        if want_dev && enabled {
            let fh = st.read(cx).focus.clone();
            window.focus(&fh, cx);
            set_open(&st, true, cx);
        }
        if !enabled && st.read(cx).open {
            st.update(cx, |s, _| s.open = false);
        }

        let (is_open, focus, bounds, entries, scroll) = {
            let s = st.read(cx);
            (
                s.open,
                s.focus.clone(),
                s.bounds.clone(),
                s.entries.clone(),
                s.scroll.clone(),
            )
        };
        let focused = focus.is_focused(window);
        // the focus left the trigger while the list was open (Tab): close
        if is_open {
            let held = st.read(cx).held;
            if focused && !held {
                st.update(cx, |s, _| s.held = true);
            } else if !focused && held {
                st.update(cx, |s, _| {
                    s.held = false;
                    s.open = false;
                });
                window.refresh();
            }
        } else if st.read(cx).held {
            st.update(cx, |s, _| s.held = false);
        }
        let shown = tween(
            (self.id.clone(), "select-t"),
            if is_open { 1. } else { 0. },
            140,
            Curve::Standard,
            window,
            cx,
        );

        // the rows: always for the trigger's label/leading, the list only while shown
        let (items, max_h, menu_min_w) = self.rows(window, cx);
        let chosen = items.iter().find(|i| i.kind == Kind::Item && i.checked);
        let label: SharedString = match &self.source {
            Source::Options(_) => chosen.map(|i| i.label.clone()),
            Source::Menu(_) => self.value.clone().filter(|v| !v.is_empty()),
        }
        .or(self.placeholder.clone())
        .unwrap_or_default();
        let has_value = match &self.source {
            Source::Options(_) => chosen.is_some(),
            Source::Menu(_) => self.value.as_ref().is_some_and(|v| !v.is_empty()),
        };
        let leading = chosen.and_then(|i| i.leading.clone()).map(|f| f(cx));
        let chosen_icon = chosen.and_then(|i| match &i.icon {
            Some(RowIcon::Kit(n)) => Some(*n),
            _ => None,
        });

        // keyboard entries (and the first highlight when it opened)
        {
            let mut e = entries.borrow_mut();
            e.clear();
            e.extend(items.iter().map(|i| Entry {
                label: i.label.clone(),
                enabled: i.kind == Kind::Item && !i.disabled,
                selected: i.kind == Kind::Item && i.checked,
                handler: i.handler.clone(),
            }));
        }
        if is_open && st.read(cx).init {
            let first = {
                let e = entries.borrow();
                e.iter()
                    .position(|e| e.selected && e.enabled)
                    .or_else(|| e.iter().position(|e| e.enabled))
            };
            st.update(cx, |s, _| {
                s.init = false;
                s.hi = first;
                if let Some(ix) = first {
                    s.scroll.scroll_to_item(ix);
                }
            });
        }
        let hi = st.read(cx).hi;

        // ---- trigger
        let ring = (is_open || (focused && st.read(cx).kb)) && enabled;
        let inner: AnyElement = if let Some(f) = self.trigger.clone() {
            f(
                TriggerState {
                    label: label.clone(),
                    open: shown,
                    focused,
                    leading,
                },
                window,
                cx,
            )
        } else {
            let hover_border = t.field_border_hover;
            hrow()
                .w_full()
                .min_h(px(self.min_h))
                .py(px(7.))
                .map(|d| {
                    if rtl {
                        d.pr(px(12.)).pl(px(10.))
                    } else {
                        d.pl(px(12.)).pr(px(10.))
                    }
                })
                .gap(px(if self.min_h > 40. { 12. } else { 8. }))
                .items_center()
                // (lane inputs) the text fields' corners and focus ring
                .rounded(px(crate::text_field::field_radius(self.min_h)))
                .bg(t.field_bg)
                .border_1()
                .border_color(if ring { t.accent } else { t.field_border })
                .when(ring, |d| {
                    d.shadow(crate::text_field::focus_glow(t.accent, 1.))
                })
                .when(!ring && enabled, move |d| {
                    d.hover(move |s| s.border_color(hover_border))
                })
                .text_size(px(14.))
                .text_color(if has_value { t.fg_primary } else { t.fg_muted })
                .when(self.min_h > 40., |d| d.font_weight(weight(500)))
                .children(leading)
                .when_some(chosen_icon, |d, n| d.child(icon(n, 18., t.icon_neutral)))
                .child(
                    start(div().flex_1().min_w_0().truncate())
                        .child(crate::dir_text::auto_line(label.clone())),
                )
                .child(chevron(shown, 16., t.icon_muted))
                .into_any_element()
        };
        let cell = bounds.clone();
        let toggle = st.clone();
        let keys = st.clone();
        let fh = focus.clone();
        let trigger = div()
            .id(self.id.clone())
            // (lane infra) a combo box to screen readers: its label, the
            // chosen value, open or closed
            .role(gpui::Role::ComboBox)
            .when_some(self.label.clone(), |d, l| d.aria_label(l))
            .aria_value(label.clone())
            .aria_expanded(is_open)
            .track_focus(&focus)
            .key_context(KEY_CONTEXT)
            .relative()
            .when(self.full_width, |d| d.w_full())
            // never past its box (a dialog in a narrow window)
            .when_some(self.width, |d, w| d.w(px(w)).max_w_full().flex_none())
            .when(enabled, |d| d.cursor_pointer())
            .when(!enabled, |d| d.opacity(t.disabled_opacity))
            .child(inner)
            .child(
                canvas(move |b, _, _| cell.set(b), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .when(enabled, move |d| {
                d.on_click(move |ev, window, cx| {
                    // Enter / Space are handled on key down (GPUI also clicks on key up)
                    if matches!(ev, ClickEvent::Keyboard(_)) {
                        return;
                    }
                    window.focus(&fh, cx);
                    toggle.update(cx, |s, _| s.kb = false);
                    let open = toggle.read(cx).open;
                    set_open(&toggle, !open, cx);
                })
                .on_key_down({
                    let st = keys.clone();
                    move |ev, window, cx| on_key(&st, ev, window, cx)
                })
                .on_action({
                    let st = keys.clone();
                    move |_: &SelectEscape, window, cx| on_bound(&st, "escape", window, cx)
                })
                .on_action({
                    let st = keys.clone();
                    move |_: &SelectDown, window, cx| on_bound(&st, "down", window, cx)
                })
                .on_action({
                    let st = keys.clone();
                    move |_: &SelectUp, window, cx| on_bound(&st, "up", window, cx)
                })
                .on_action({
                    let st = keys.clone();
                    move |_: &SelectHome, window, cx| on_bound(&st, "home", window, cx)
                })
                .on_action({
                    let st = keys.clone();
                    move |_: &SelectEnd, window, cx| on_bound(&st, "end", window, cx)
                })
                .on_action({
                    let st = keys.clone();
                    move |_: &SelectConfirm, window, cx| on_bound(&st, "enter", window, cx)
                })
            });

        // ---- list
        let menu = (shown > 0.001 && enabled && !items.is_empty()).then(|| {
            let b = bounds.get();
            let vp = window.viewport_size();
            let cap = max_h.unwrap_or(320.);
            let est: f32 = 16.
                + items
                    .iter()
                    .map(|i| match i.kind {
                        Kind::Item => 38.,
                        Kind::Header => 30.,
                        Kind::Separator => 11.,
                    })
                    .sum::<f32>();
            let est = est.min(cap);
            let below = f32::from(vp.height - b.bottom()) - 12.;
            let above_room = f32::from(b.top()) - 12.;
            let up = est > below && above_room > below;
            let x = if rtl { b.right() } else { b.left() };
            let y = if up {
                b.top() - px(4.)
            } else {
                b.bottom() + px(4.)
            };
            let corner = match (up, rtl) {
                (false, false) => gpui::Anchor::TopLeft,
                (false, true) => gpui::Anchor::TopRight,
                (true, false) => gpui::Anchor::BottomLeft,
                (true, true) => gpui::Anchor::BottomRight,
            };
            let min_w = f32::from(b.size.width)
                .max(menu_min_w.or(self.menu_min_w).unwrap_or(0.))
                .max(120.);
            let drop = (1. - shown) * if up { 6. } else { -6. };
            let hover = t.float_hover;
            let id = self.id.clone();
            let rows: Vec<AnyElement> = items
                .into_iter()
                .enumerate()
                .map(|(i, it)| -> AnyElement {
                    match it.kind {
                        Kind::Separator => div()
                            .mx(px(4.))
                            .my(px(4.))
                            .h(px(1.))
                            .rounded(px(1.))
                            .bg(t.float_divider)
                            .into_any_element(),
                        Kind::Header => start(div())
                            .px(px(12.))
                            .pt(px(8.))
                            .pb(px(4.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(weight(600))
                            .text_color(t.fg_muted)
                            .child(crate::dir_text::auto_line(it.label))
                            .into_any_element(),
                        Kind::Item => {
                            let ok = !it.disabled;
                            let on = it.checked;
                            let lit = hi == Some(i);
                            let pick = st.clone();
                            let over = st.clone();
                            let danger = it.danger;
                            let color = if danger { t.danger } else { t.fg_primary };
                            let lead = it.leading.map(|f| f(cx));
                            let row_icon = it.icon.map(|ic| match ic {
                                RowIcon::Kit(n) => icon(n, 18., t.float_icon),
                                RowIcon::Comp(c) => c
                                    .size(px(18.))
                                    .text_color(if danger { t.danger } else { t.float_icon })
                                    .into_any_element(),
                            });
                            hrow()
                                .id(super::sub(&id, i))
                                // (lane infra) an option to screen readers; the
                                // keyboard's row is the active one
                                .role(gpui::Role::ListBoxOption)
                                .aria_label(it.label.clone())
                                .aria_selected(on)
                                .when(lit, |d| d.aria_active_descendant())
                                .w_full()
                                .h(px(36.))
                                .flex_none()
                                .px(px(12.))
                                .gap(px(10.))
                                .items_center()
                                .rounded(px(t.shape_row()))
                                .border_1()
                                .border_color(if on {
                                    t.accent
                                } else {
                                    gpui::transparent_black()
                                })
                                .text_size(px(14.))
                                .text_color(color)
                                .when(on, |d| d.font_weight(weight(600)))
                                .when(lit && ok, |d| d.bg(hover))
                                .when(ok, move |d| d.cursor_pointer().hover(move |s| s.bg(hover)))
                                .when(!ok, |d| d.opacity(t.disabled_opacity))
                                .children(lead)
                                .children(row_icon)
                                .child(
                                    start(div().flex_1().min_w_0().truncate())
                                        .child(crate::dir_text::auto_line(it.label)),
                                )
                                .when(ok, move |d| {
                                    d.on_mouse_move(move |_, _, cx| {
                                        if over.read(cx).hi != Some(i) {
                                            over.update(cx, |s, cx| {
                                                s.hi = Some(i);
                                                cx.notify();
                                            });
                                        }
                                    })
                                    .on_click(
                                        move |_, window, cx| {
                                            if pick.read(cx).open {
                                                activate(&pick, i, window, cx);
                                            }
                                        },
                                    )
                                })
                                .into_any_element()
                        }
                    }
                })
                .collect();
            let close = st.clone();
            let tb = bounds.clone();
            deferred(
                anchored()
                    .anchor(corner)
                    .position(point(x, y))
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div().relative().top(px(drop)).opacity(shown).child(
                            popover(cx)
                                .id((self.id.clone(), "select-list"))
                                .role(gpui::Role::ListBox) // (lane infra)
                                .track_scroll(&scroll)
                                .min_w(px(min_w))
                                .max_w(px(min_w.max(420.)))
                                .max_h(px(cap))
                                .overflow_y_scroll()
                                .p(px(8.))
                                .gap(px(2.))
                                .occlude()
                                .on_mouse_down_out(move |e, _, cx| {
                                    // a press on the trigger toggles it itself
                                    if tb.get().contains(&e.position) {
                                        return;
                                    }
                                    set_open(&close, false, cx);
                                })
                                .children(rows),
                        ),
                    ),
            )
            // over a dialog (its surface is a deferred layer at 100) and under menus (200):
            // at 1 the list opened beneath the dialog, unseen (Maher 2026-12-20, invite dialog)
            .with_priority(150)
        });

        v_flex()
            .when(self.full_width, |d| d.w_full())
            // never past its box (a dialog in a narrow window)
            .when_some(self.width, |d, w| d.w(px(w)).max_w_full().flex_none())
            .gap(px(6.))
            .when_some(self.label, |d, l| {
                d.child(
                    start(div())
                        .text_size(px(12.))
                        .font_weight(weight(600))
                        .text_color(t.fg_secondary)
                        .child(l),
                )
            })
            .child(trigger)
            .children(menu)
    }
}
