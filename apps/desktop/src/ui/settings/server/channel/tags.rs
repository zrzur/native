//! A forum's tags, ported from the web's `channel/ForumTags.tsx` and
//! `tagEmoji.ts`: posts carry up to five tags, and the forum can ask for at
//! least one on every post.

use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, anchored, deferred,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, input::InputState};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::super::layout::{SaveBar, field, page_stack};
use crate::state::AppState;
use crate::ui::emoji_picker::{EmojiPicker, PickerEvent};
use crate::ui::settings::parts::{self, Variant, hrow, row};
use crate::ui::{api_call, arg, colors, tf};

/// The API takes at most this many tags.
const MAX_TAGS: usize = 20;
/// Longest tag name the API takes.
const MAX_NAME: usize = 20;

/// `validTagEmoji`: a custom emoji id, or a short Unicode emoji; plain text
/// saved before that rule shows no emoji.
pub fn valid_tag_emoji(emoji: Option<&str>) -> Option<String> {
    let e = emoji?;
    if e.is_empty() {
        return None;
    }
    let ulid = e.len() == 26
        && e.chars().all(
            |c| matches!(c, '0'..='9' | 'A'..='H' | 'J' | 'K' | 'M' | 'N' | 'P'..='T' | 'V'..='Z'),
        );
    if ulid {
        return Some(e.to_owned());
    }
    let ok = e.chars().count() <= 16
        && e.chars().any(|c| !c.is_ascii())
        && !e
            .chars()
            .any(|c| c.is_ascii_alphabetic() || c.is_whitespace() || c.is_control());
    ok.then(|| e.to_owned())
}

/// `tagEmojiFromPicker`: a custom emoji by its id, a Unicode one bare.
fn tag_emoji_from_pick(pick: &crate::ui::emoji_picker::Pick) -> String {
    pick.reaction()
        .chars()
        .filter(|c| !matches!(*c as u32, 0xE0E0..=0xE0E6 | 0x200C))
        .collect()
}

/// A new tag's id (`ulid().slice(-12)`): twelve Crockford letters.
fn new_id(n: usize) -> String {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut v = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        ^ ((n as u128) << 64);
    let mut out = String::new();
    for _ in 0..12 {
        out.push(ALPHABET[(v % 32) as usize] as char);
        v /= 32;
    }
    out
}

struct Tag {
    id: String,
    name: Entity<InputState>,
    emoji: Option<String>,
}

pub struct ForumTagsPage {
    state: Entity<AppState>,
    channel: String,
    tags: Vec<Tag>,
    require_tag: bool,
    saving: bool,
    error: Option<String>,
    /// the tag waiting for "Remove?" to be confirmed
    removing: Option<String>,
    picker: Option<(String, Entity<EmojiPicker>, Subscription)>,
    added: usize,
}

/// The tags as saved (emoji cleaned up).
fn stored(s: &AppState, channel: &str) -> (Vec<(String, String, Option<String>)>, bool) {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { forum: Some(f), .. }) => (
            f.tags
                .iter()
                .map(|t| {
                    (
                        t.id.clone(),
                        t.name.clone(),
                        valid_tag_emoji(t.emoji.as_deref()),
                    )
                })
                .collect(),
            f.require_tag,
        ),
        _ => (vec![], false),
    }
}

impl ForumTagsPage {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `tags-add <name>`, `tags-require on|off`, `tags-save`, `tags-reset`
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "tags-add" => {
                            this.add(window, cx);
                            if let Some(tag) = this.tags.last() {
                                let v = cmd.arg.clone();
                                tag.name.update(cx, |i, cx| i.set_value(v, window, cx));
                            }
                        }
                        "tags-require" => {
                            this.require_tag = cmd.arg != "off";
                            cx.notify();
                        }
                        "tags-save" => this.save(cx),
                        "tags-reset" => this.reset(window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            channel,
            tags: vec![],
            require_tag: false,
            saving: false,
            error: None,
            removing: None,
            picker: None,
            added: 0,
        };
        this.reset(window, cx);
        this
    }

    fn input(value: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Tag name").into_owned())
                .default_value(value.to_owned())
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input
    }

    /// `reset()`: the editor takes what is saved again.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tags, require) = stored(self.state.read(cx), &self.channel);
        self.tags = tags
            .into_iter()
            .map(|(id, name, emoji)| Tag {
                id,
                name: Self::input(&name, window, cx),
                emoji,
            })
            .collect();
        self.require_tag = require;
        self.removing = None;
        self.error = None;
        self.picker = None;
        cx.notify();
    }

    fn current(&self, cx: &gpui::App) -> Vec<(String, String, Option<String>)> {
        self.tags
            .iter()
            .map(|t| {
                (
                    t.id.clone(),
                    t.name.read(cx).value().to_string(),
                    t.emoji.clone(),
                )
            })
            .collect()
    }

    fn dirty(&self, cx: &gpui::App) -> bool {
        let (tags, require) = stored(self.state.read(cx), &self.channel);
        self.current(cx) != tags || self.require_tag != require
    }

    fn valid(&self, cx: &gpui::App) -> bool {
        self.current(cx)
            .iter()
            .all(|(_, name, _)| !name.trim().is_empty() && name.chars().count() <= MAX_NAME)
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tags.len() >= MAX_TAGS {
            return;
        }
        self.added += 1;
        let input = Self::input("", window, cx);
        input.update(cx, |i, cx| i.focus(window, cx));
        self.tags.push(Tag {
            id: new_id(self.added),
            name: input,
            emoji: None,
        });
        cx.notify();
    }

    fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tags.retain(|t| t.id != id);
        self.removing = None;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving || !self.valid(cx) {
            return;
        }
        let tags: Vec<serde_json::Value> = self
            .current(cx)
            .into_iter()
            .map(|(id, name, emoji)| {
                let mut v = json!({ "id": id, "name": name.trim() });
                if let Some(e) = emoji {
                    v["emoji"] = e.into();
                }
                v
            })
            .collect();
        let body = json!({ "forum_tags": tags, "require_tag": self.require_tag });
        let channel = self.channel.clone();
        self.saving = true;
        self.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.patch::<serde_json::Value>(
                    &format!("/channels/{}", zrzur_core::api::seg(&channel)),
                    &body,
                )
                .await
            },
            |this: &mut Self, r, cx| {
                this.saving = false;
                if let Err(e) = r {
                    this.error = Some(e);
                }
                cx.notify();
            },
        );
    }

    fn toggle_picker(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.as_ref().is_some_and(|(i, _, _)| *i == id) {
            self.picker = None;
            cx.notify();
            return;
        }
        let state = self.state.clone();
        let picker = cx.new(|cx| EmojiPicker::new(state, window, cx));
        let sub = cx.subscribe_in(
            &picker,
            window,
            |this: &mut Self, _, ev: &PickerEvent, _, cx| {
                if let PickerEvent::Picked(pick) = ev
                    && let Some((id, _, _)) = &this.picker
                    && let Some(tag) = this.tags.iter_mut().find(|t| &t.id == id)
                {
                    tag.emoji = Some(tag_emoji_from_pick(pick));
                }
                this.picker = None;
                cx.notify();
            },
        );
        self.picker = Some((id, picker, sub));
        cx.notify();
    }
}

impl Render for ForumTagsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let dirty = self.dirty(cx);
        let valid = self.valid(cx);
        let s = self.state.read(cx);

        let mut list = parts::section(t("Tags").into_owned()).description(
            t("Members pick up to five tags for each post, and everyone can filter posts by tag.")
                .into_owned(),
        );
        if self.tags.is_empty() {
            list = list.row(
                row("tags-empty", t("No tags yet.").into_owned())
                    .icon(L::Bookmark)
                    .description(t("Add one so members can sort posts.").into_owned()),
            );
        }
        for tag in &self.tags {
            let id = tag.id.clone();
            let name = tag.name.read(cx).value().to_string();
            let tag_row = hrow()
                .relative()
                .w_full()
                .min_h(px(52.))
                .py(px(8.))
                .px(px(16.))
                .gap(px(8.))
                .items_center();
            if self.removing.as_deref() == Some(id.as_str()) {
                let shown = if name.is_empty() {
                    t("this tag").into_owned()
                } else {
                    name.clone()
                };
                let (w1, w2, rid) = (weak.clone(), weak.clone(), id.clone());
                list = list.child(
                    tag_row
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(14.))
                                .text_color(p.fg_primary)
                                .child(crate::ui::dir_text::says_line(tf("Remove “{0}”?", &[arg(shown)]))),
                        )
                        .child(
                            parts::button(
                                &p,
                                SharedString::from(format!("tag-keep-{id}")),
                                t("Keep").into_owned(),
                                Variant::Text,
                            )
                            .on_click(move |_, _, cx| {
                                let _ = w1.update(cx, |this, cx| {
                                    this.removing = None;
                                    cx.notify();
                                });
                            }),
                        )
                        .child(
                            parts::button(
                                &p,
                                SharedString::from(format!("tag-remove-{id}")),
                                t("Remove").into_owned(),
                                Variant::Danger,
                            )
                            .on_click(move |_, _, cx| {
                                let _ = w2.update(cx, |this, cx| this.remove(&rid, cx));
                            }),
                        ),
                );
                continue;
            }
            let (w1, w2, w3) = (weak.clone(), weak.clone(), weak.clone());
            let (pid, eid, tid) = (id.clone(), id.clone(), id.clone());
            let hover = p.hover;
            let emoji_button = div()
                .id(SharedString::from(format!("tag-emoji-{id}")))
                .flex_none()
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .border_1()
                .border_color(parts::field_border())
                .bg(p.field)
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .on_click(move |_, window, cx| {
                    let _ = w1.update(cx, |this, cx| this.toggle_picker(pid.clone(), window, cx));
                })
                .child(match &tag.emoji {
                    Some(e) => crate::ui::poll::emoji(s, e, 22.),
                    None => Icon::new(L::FaceSlightlySmiling)
                        .size(px(20.))
                        .text_color(parts::icon_muted())
                        .into_any_element(),
                });
            let picker = self
                .picker
                .as_ref()
                .filter(|(i, _, _)| *i == id)
                .map(|(_, picker, _)| {
                    deferred(
                        anchored()
                            .snap_to_window_with_margin(px(8.))
                            .child(div().mt(px(44.)).occlude().child(picker.clone())),
                    )
                    .with_priority(2)
                });
            let len = name.chars().count();
            list = list.child(
                tag_row
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .child(emoji_button)
                            .children(picker),
                    )
                    .child(div().flex_1().min_w_0().child(field(
                        &p,
                        SharedString::from(format!("tag-name-{id}")),
                        None,
                        &tag.name,
                        None,
                        window,
                        cx,
                    )))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .child(format!("{len}/{MAX_NAME}")),
                    )
                    .when(tag.emoji.is_some(), |d| {
                        d.child(
                            parts::toolbar_button(
                                &p,
                                SharedString::from(format!("tag-emoji-clear-{id}")),
                                L::X,
                                16.,
                            )
                            .on_click(move |_, _, cx| {
                                let _ = w2.update(cx, |this, cx| {
                                    if let Some(t) = this.tags.iter_mut().find(|t| t.id == eid) {
                                        t.emoji = None;
                                    }
                                    cx.notify();
                                });
                            }),
                        )
                    })
                    .child(
                        parts::toolbar_button(
                            &p,
                            SharedString::from(format!("tag-trash-{id}")),
                            L::Trash,
                            18.,
                        )
                        .text_color(p.error)
                        .on_click(move |_, _, cx| {
                            let _ = w3.update(cx, |this, cx| {
                                this.removing = Some(tid.clone());
                                cx.notify();
                            });
                        }),
                    ),
            );
        }
        let full = self.tags.len() >= MAX_TAGS;
        let w = weak.clone();
        let mut add = row("tags-add", t("Add tag").into_owned())
            .icon(L::Plus)
            .navigational()
            .disabled(full)
            .on_click(move |window, cx| {
                let _ = w.update(cx, |this, cx| this.add(window, cx));
            });
        if full {
            add = add.description(zrzur_i18n::t_args(
                "A forum has at most {MAX_TAGS} tags.",
                &[("MAX_TAGS", (MAX_TAGS as i64).into())],
            ));
        }
        list = list.row(add);

        let (w1, w2) = (weak.clone(), weak.clone());
        let require = self.require_tag;
        let posting = parts::section(t("Posting").into_owned()).row(
            row("tags-require", t("Every post needs a tag").into_owned())
                .icon(L::ListChecks)
                .description(t("New posts need at least one of the tags above.").into_owned())
                .on_click(move |_, cx| {
                    let _ = w1.update(cx, |this, cx| {
                        this.require_tag = !this.require_tag;
                        cx.notify();
                    });
                })
                .control(parts::toggle(
                    &p,
                    "tags-require-toggle",
                    require,
                    move |on, _, cx| {
                        let _ = w2.update(cx, |this, cx| {
                            this.require_tag = on;
                            cx.notify();
                        });
                    },
                )),
        );

        let (w1, w2) = (weak.clone(), weak);
        let bar = SaveBar::new(dirty)
            .saving(self.saving)
            .error(self.error.clone())
            .can_save(valid)
            .render(
                &p,
                "tags",
                move |window, cx| {
                    let _ = w1.update(cx, |this, cx| this.reset(window, cx));
                },
                move |_, cx| {
                    let _ = w2.update(cx, |this, cx| this.save(cx));
                },
            );
        page_stack()
            .child(list.render(&p))
            .child(posting.render(&p))
            .children(bar)
    }
}
