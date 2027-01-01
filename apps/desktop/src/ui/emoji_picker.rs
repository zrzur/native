//! The emoji picker (the web's `composition/picker/EmojiPicker.tsx`):
//! search, each server's custom emoji, then every standard emoji by
//! category. Rows are a virtual list, so only the rows on screen exist and
//! only their custom emoji images load.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ObjectFit, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription,
    UniformListScrollHandle, Window, div, img, prelude::FluentBuilder, px, uniform_list,
};
use gpui_component::{
    Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Escape, Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::colors;
use super::emoji_data::{CATEGORIES, EMOJI};
use crate::state::AppState;

/// Width and height of the panel (the web's `.z-media-picker`).
pub const WIDTH: f32 = 360.;
pub const HEIGHT: f32 = 420.;
/// Height of every row (heading or cells) and the side of a cell.
const ROW: f32 = 40.;
const CELL: f32 = 36.;

/// The panel in this window: its usual size, or what a small window has
/// room for (Zrzur Voice, a short window): it never covers the title bar.
fn fit(window: &Window) -> (f32, f32) {
    let s = window.viewport_size();
    let (vw, vh) = (f32::from(s.width), f32::from(s.height));
    (WIDTH.min(vw - 40.), HEIGHT.min(vh - 320.).max(220.))
}

/// How many cells fit in a row: the width less 8 px on each side
fn columns(width: f32) -> usize {
    (((width - 18.) / CELL).floor() as usize).clamp(4, 9)
}
/// Search results are capped so typing never builds thousands of cells.
const SEARCH_LIMIT: usize = 120;

/// What was chosen.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Custom { id: String, name: String },
    Unicode(&'static str),
}

impl Pick {
    /// The text the composer gets: `:id:` for a custom emoji (what the
    /// markdown turns into the picture, as the web inserts it), the
    /// character for Unicode (flags behind a ZWNJ, like the web).
    pub fn composer_text(&self) -> String {
        match self {
            Pick::Custom { id, .. } => format!(":{id}:"),
            Pick::Unicode(text) => {
                let regional = text
                    .chars()
                    .next()
                    .is_some_and(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(&c));
                if regional {
                    format!("\u{200C}{text}")
                } else {
                    (*text).to_owned()
                }
            }
        }
    }

    /// The reaction key: the emoji id or the character.
    pub fn reaction(&self) -> String {
        match self {
            Pick::Custom { id, .. } => id.clone(),
            Pick::Unicode(text) => (*text).to_owned(),
        }
    }

    fn name(&self) -> String {
        match self {
            Pick::Custom { name, .. } => name.clone(),
            Pick::Unicode(text) => EMOJI
                .iter()
                .find(|e| e.0 == *text)
                .and_then(|e| e.1.split(' ').next())
                .unwrap_or_default()
                .to_owned(),
        }
    }
}

pub enum PickerEvent {
    Picked(Pick),
    Dismiss,
}

enum PickerRow {
    Heading(String),
    Cells(Vec<Pick>),
}

pub struct EmojiPicker {
    state: Entity<AppState>,
    search: Entity<InputState>,
    rows: Rc<Vec<PickerRow>>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
    size: (f32, f32),
}

impl EventEmitter<PickerEvent> for EmojiPicker {}

impl Focusable for EmojiPicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EmojiPicker {
    pub fn height(&self) -> f32 {
        self.size.1
    }

    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Find the perfect emoji").into_owned())
        });
        let subs = vec![cx.subscribe(&search, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.rebuild(cx);
                this.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            }
        })];
        search.update(cx, |s, cx| s.focus(window, cx));
        let mut this = Self {
            state,
            search,
            rows: Rc::new(vec![]),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            _subs: subs,
            size: fit(window),
        };
        this.rebuild(cx);
        this
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let needle = self.search.read(cx).value().trim().to_lowercase();
        let columns = columns(self.size.0);
        let s = self.state.read(cx);
        let custom_of = |server: &str| -> Vec<Pick> {
            let mut list: Vec<&v0::Emoji> = s
                .store
                .emojis
                .values()
                .filter(|e| matches!(&e.parent, v0::EmojiParent::Server { id } if id == server))
                .collect();
            list.sort_by(|a, b| a.id.cmp(&b.id));
            list.into_iter()
                .map(|e| Pick::Custom {
                    id: e.id.clone(),
                    name: e.name.clone(),
                })
                .collect()
        };
        let mut rows = Vec::new();
        if needle.is_empty() {
            let mut add = |title: String, entries: Vec<Pick>| {
                if entries.is_empty() {
                    return;
                }
                rows.push(PickerRow::Heading(title));
                for chunk in entries.chunks(columns) {
                    rows.push(PickerRow::Cells(chunk.to_vec()));
                }
            };
            // (lane parity) the web's favourites, then the emoji used most
            add(
                t("Favorites").into_owned(),
                super::emoji_prefs::favourites(),
            );
            add(
                t("Most used").into_owned(),
                super::emoji_prefs::most_used(super::emoji_prefs::MOST_USED),
            );
            for server in s.store.ordered_servers() {
                add(server.name.clone(), custom_of(&server.id));
            }
            for (ci, id) in CATEGORIES.iter().enumerate() {
                let entries = EMOJI
                    .iter()
                    .filter(|e| e.2 as usize == ci)
                    .map(|e| Pick::Unicode(e.0))
                    .collect();
                add(category_title(id), entries);
            }
        } else {
            let mut list: Vec<Pick> = Vec::new();
            for server in s.store.ordered_servers() {
                list.extend(
                    custom_of(&server.id)
                        .into_iter()
                        .filter(|p| p.name().to_lowercase().contains(&needle)),
                );
            }
            for e in EMOJI.iter() {
                if list.len() >= SEARCH_LIMIT {
                    break;
                }
                if e.1.to_lowercase().split(' ').any(|n| n.contains(&needle)) {
                    list.push(Pick::Unicode(e.0));
                }
            }
            list.truncate(SEARCH_LIMIT);
            for chunk in list.chunks(columns) {
                rows.push(PickerRow::Cells(chunk.to_vec()));
            }
        }
        self.rows = Rc::new(rows);
        cx.notify();
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = colors(cx);
        let files = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url());
        let rows = self.rows.clone();
        range
            .filter_map(|ix| rows.get(ix).map(|r| (ix, r)))
            .map(|(ix, row)| match row {
                PickerRow::Heading(title) => crate::ui::kit::hrow()
                    .h(px(ROW))
                    .px_1()
                    .pt_2()
                    .items_end()
                    .pb_1()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_muted)
                    .child(div().truncate().child(title.clone()))
                    .into_any_element(),
                PickerRow::Cells(cells) => crate::ui::kit::hrow()
                    .h(px(ROW))
                    .items_center()
                    .children(cells.iter().enumerate().map(|(ci, pick)| {
                        let pick2 = pick.clone();
                        let glyph: AnyElement = match pick {
                            Pick::Custom { id, .. } => match &files {
                                Some(base) => {
                                    img(SharedString::from(format!("{base}/emojis/{id}")))
                                        .size(px(28.))
                                        .object_fit(ObjectFit::Contain)
                                        .into_any_element()
                                }
                                None => div().into_any_element(),
                            },
                            // (G-004) flags as pictures, as in messages
                            Pick::Unicode(text) => {
                                super::emoji_box::unicode(super::emoji_prefs::toned(text), 28.)
                            }
                        };
                        let pick3 = pick.clone();
                        div()
                            .id(ElementId::NamedInteger(
                                "emoji-cell".into(),
                                (ix * 9 + ci) as u64,
                            ))
                            .size(px(CELL))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(p.box_top))
                            .tooltip({
                                let name = format!(":{}:", pick.name());
                                move |window, cx| {
                                    crate::ui::kit::tooltip::tooltip(name.clone())(window, cx)
                                }
                            })
                            // (lane parity) counted for "Most used", sent in the chosen skin tone
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                super::emoji_prefs::record(&pick2);
                                cx.emit(PickerEvent::Picked(super::emoji_prefs::toned_pick(&pick2)))
                            }))
                            // the web's right-click: add to or remove from Favorites
                            .on_mouse_down(
                                gpui::MouseButton::Right,
                                cx.listener(move |this, _, _, cx| {
                                    super::emoji_prefs::toggle_favourite(&pick3);
                                    this.rebuild(cx);
                                }),
                            )
                            .child(glyph)
                    }))
                    .into_any_element(),
            })
            .collect()
    }
}

/// The web's `categoryTitle`.
fn category_title(id: &str) -> String {
    t(match id {
        "people" => "Smileys & people",
        "nature" => "Animals & nature",
        "food" => "Food & drink",
        "travel" => "Travel & places",
        "activities" => "Activities",
        "objects" => "Objects",
        "symbols" => "Symbols",
        _ => "Flags",
    })
    .into_owned()
}

impl Render for EmojiPicker {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let searching = !self.search.read(cx).value().trim().is_empty();
        let empty = self.rows.is_empty();
        let search = self.search.clone();
        let list: AnyElement = if searching && empty {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(t("No emoji found").into_owned()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(p.fg_muted)
                        .child(t("Try another search.").into_owned()),
                )
                .into_any_element()
        } else {
            uniform_list(
                "emoji-rows",
                self.rows.len(),
                cx.processor(|this, range, window, cx| {
                    // rows' pictures in the app's bounded cache (image_cache.rs)
                    let rows = this.render_rows(range, window, cx);
                    crate::image_cache::held_rows(rows, cx)
                }),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .px_2()
            .pb_2()
            .into_any_element()
        };
        let root =
            v_flex()
                .id("emoji-picker")
                .track_focus(&self.focus)
                .w(px(self.size.0))
                .h(px(self.size.1))
                .overflow_hidden()
                .rounded(px(12.))
                .border_1()
                .border_color(p.float_border)
                .bg(p.boxed)
                .shadow_lg()
                .occlude()
                .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.emit(PickerEvent::Dismiss);
                    }
                }))
                .capture_action(cx.listener(|_, _: &Escape, _, cx| cx.emit(PickerEvent::Dismiss)))
                .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(PickerEvent::Dismiss)))
                .child(
                    crate::ui::kit::hrow()
                        .flex_none()
                        .m_3()
                        .mb_1()
                        .h(px(34.))
                        .when(!crate::ui::is_rtl(), |d| d.pl_3().pr_1())
                        .when(crate::ui::is_rtl(), |d| d.pr_3().pl_1())
                        .gap_2()
                        .rounded(px(7.))
                        .border_1()
                        .border_color(p.float_border)
                        .bg(p.bg_input)
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.search).appearance(false).small()),
                        )
                        // (lane parity) the skin tone for people and hands: each press the next
                        .child(
                            div()
                                .id("emoji-tone")
                                .size(px(26.))
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(|d| d.bg(p.box_top))
                                .child(super::emoji_box::unicode(
                                    super::emoji_prefs::tone_sample(),
                                    20.,
                                ))
                                .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                                    super::emoji_prefs::next_tone();
                                    cx.notify();
                                })),
                        )
                        .child(if searching {
                            Button::new("emoji-clear")
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(L::X))
                                .tooltip(t("Clear search").into_owned())
                                .on_click(move |_, window, cx| {
                                    search.update(cx, |s, cx| s.clean(window, cx))
                                })
                                .into_any_element()
                        } else {
                            Icon::new(L::Search)
                                .size(px(16.))
                                .text_color(p.fg_muted)
                                .into_any_element()
                        })
                        // little room beside it for a press outside
                        .when(crate::ui::screens::phone(), |d| {
                            d.child(
                                crate::ui::settings::parts::toolbar_button(
                                    &p,
                                    "emoji-close",
                                    L::X,
                                    18.,
                                )
                                .tooltip(crate::ui::kit::tooltip::tooltip(t("Close").into_owned()))
                                .on_click(cx.listener(
                                    |_, _: &ClickEvent, _, cx| cx.emit(PickerEvent::Dismiss),
                                )),
                            )
                        }),
                )
                .child(list);
        // the picker is a popout (MotionPresence area "popouts"): it plays
        // in once per opening (a new picker each time)
        crate::ui::kit::motion::enter(
            root,
            ("emoji-picker-in", cx.entity_id().as_u64() as usize),
            crate::ui::kit::motion::MotionArea::Popouts,
            cx,
        )
    }
}

impl EmojiPicker {
    /// Sets the search (development commands).
    pub fn set_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |s, cx| s.set_value(query.to_owned(), window, cx));
        self.rebuild(cx);
    }

    /// The first emoji on show (development commands).
    pub fn first(&self) -> Option<Pick> {
        self.rows.iter().find_map(|r| match r {
            PickerRow::Cells(c) => c.first().cloned(),
            _ => None,
        })
    }
}
