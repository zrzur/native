//! Emoji, ported from the web's `pages.tsx` `EmojiPage`,
//! `emojis/EmojiList.tsx` (upload panel, then every emoji as a row) and the
//! `edit_emoji` / `delete_emoji` modals (`modal/modals/EditEmoji.tsx`,
//! `DeleteEmoji.tsx`).
//!
//! Not ported: the square crop before upload (`cropProcess`), the
//! `emoji_preview` modal a row opens, and the supercharge / billing slot
//! counts (the instance's global limit is used, as with billing off).

use std::path::PathBuf;

use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::layout::{
    self, Need, anchor, element_row, error_text, field, missing, page_stack, upload_limit,
};
use super::role_editor::mime_of;
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, section, text};
use crate::ui::{api_call, colors};

/// `RE_EMOJI` (the backend's rule for emoji names)
pub fn emoji_name_valid(name: &str) -> bool {
    let n = name.chars().count();
    (1..=32).contains(&n)
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// A toolbar icon button that turns red on hover (`Danger`, colour only).
pub fn danger_tool(
    p: &crate::theme::Palette,
    id: impl Into<gpui::ElementId>,
    icon: L,
) -> gpui::Stateful<gpui::Div> {
    let (hover, danger) = (p.hover, p.error);
    div()
        .id(id)
        .flex_none()
        .size(px(32.))
        .rounded(px(crate::ui::kit::shape::button())) // (lane buttons) no icon in a circle
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(parts::icon_muted())
        .hover(move |d| d.bg(hover).text_color(danger))
        .child(Icon::new(icon).size(px(18.)))
}

pub struct EmojiPage {
    state: Entity<AppState>,
    server: String,
    name: Entity<InputState>,
    file: Option<PathBuf>,
    uploading: bool,
    error: Option<String>,
    /// Empty the name field on the next frame (after an upload).
    clear_name: bool,
}

impl EmojiPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("party_parrot").into_owned()));
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `emoji-name <text>`, `emoji-file <path>`, `emoji-upload`,
        // `emoji-rename [name]` and `emoji-delete` (the newest emoji)
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "emoji-name" => {
                            let v = cmd.arg.clone();
                            this.name.update(cx, |i, cx| i.set_value(v, window, cx));
                        }
                        "emoji-file" => {
                            this.file = Some(PathBuf::from(cmd.arg.trim()));
                            this.error = None;
                            cx.notify();
                        }
                        "emoji-upload" => this.create(cx),
                        "emoji-rename" => {
                            if let Some(e) = this.emojis(this.state.read(cx)).into_iter().next() {
                                let dialog = this.open_rename(e, window, cx);
                                if !cmd.arg.is_empty() {
                                    let v = cmd.arg.clone();
                                    dialog.update(cx, |d, cx| d.set_value(v, window, cx));
                                }
                            }
                        }
                        "emoji-delete" => {
                            if let Some(e) = this.emojis(this.state.read(cx)).into_iter().next() {
                                this.open_delete(e, window, cx);
                            }
                        }
                        // the dialogs' own calls, without the dialog
                        "emoji-rename-now" | "emoji-delete-now" => {
                            if let Some(e) = this.emojis(this.state.read(cx)).into_iter().next() {
                                let name = (cmd.name == "emoji-rename-now")
                                    .then(|| cmd.arg.trim().to_owned());
                                this.dev_call(e.id, name, cx);
                            }
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            name,
            file: None,
            uploading: false,
            error: None,
            clear_name: false,
        }
    }

    /// The server's emoji, newest first (`toSorted` by id, descending).
    fn emojis(&self, s: &AppState) -> Vec<v0::Emoji> {
        let mut list: Vec<v0::Emoji> = s
            .store
            .emojis
            .values()
            .filter(|e| matches!(&e.parent, v0::EmojiParent::Server { id } if *id == self.server))
            .cloned()
            .collect();
        list.sort_by(|a, b| b.id.cmp(&a.id));
        list
    }

    /// `limit()`: the instance's emoji slots per server.
    fn limit(s: &AppState) -> usize {
        s.config
            .as_ref()
            .and_then(|c| c.features.pointer("/limits/global/server_emoji"))
            .and_then(|v| v.as_u64())
            .unwrap_or(100) as usize
    }

    fn name_value(&self, cx: &gpui::App) -> String {
        self.name.read(cx).value().to_string()
    }

    /// `canCreate()`
    fn can_create(&self, cx: &gpui::App) -> bool {
        let s = self.state.read(cx);
        self.emojis(s).len() < Self::limit(s)
            && !self.uploading
            && self.file.is_some()
            && emoji_name_valid(&self.name_value(cx))
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Choose emoji image").into_owned().into()),
        });
        let max = upload_limit(self.state.read(cx), "emojis");
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                // `cropProcess({ ratio: 1, ratioLabel: Square, dialogTitle: Crop emoji })`
                let weak = this.clone();
                let _ = this.update_in(cx, |_, window, cx| {
                    let options = crate::ui::modals::crop::CropOptions::emoji().max_size(max);
                    crate::ui::modals::crop::crop_then(path, options, window, cx, move |path, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.file = Some(path);
                            this.error = None;
                            cx.notify();
                        });
                    });
                });
            }
        })
        .detach();
    }

    /// `create()`: upload to `emojis`, then `PUT /custom/emoji/:id`.
    fn create(&mut self, cx: &mut Context<Self>) {
        if !self.can_create(cx) {
            return;
        }
        let Some(path) = self.file.clone() else {
            return;
        };
        let s = self.state.read(cx);
        let base = s
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let max = upload_limit(s, "emojis");
        let name = self.name_value(cx);
        let server = self.server.clone();
        let too_large = t("File too large").into_owned();
        self.error = None;
        self.uploading = true;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let bytes = std::fs::read(&path)
                    .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                if max > 0 && bytes.len() as u64 > max {
                    return Err(zrzur_core::ApiError::Decode(too_large));
                }
                let filename = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "emoji.png".into());
                let id = api
                    .upload(&base, "emojis", &filename, &bytes, mime_of(&filename))
                    .await?;
                let data = v0::DataCreateEmoji {
                    name,
                    parent: v0::EmojiParent::Server { id: server },
                    nsfw: false,
                };
                api.create_emoji(&id, &data).await
            },
            |this: &mut Self, r, cx| {
                this.uploading = false;
                match r {
                    Ok(emoji) => {
                        this.state.update(cx, |s, cx| {
                            s.store.emojis.insert(emoji.id.clone(), emoji);
                            cx.notify();
                        });
                        this.file = None;
                        this.clear_name = true;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// The `edit_emoji` modal: "Rename emoji", one field, "Change".
    fn open_rename(
        &mut self,
        emoji: v0::Emoji,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<layout::Confirm> {
        let state = self.state.clone();
        let current = emoji.name.clone();
        let dialog = layout::confirm_input(
            window,
            cx,
            t("Rename emoji").into_owned(),
            String::new(),
            t("Emoji name").into_owned(),
            String::new(),
            Some(32),
            t("Change").into_owned(),
            false,
            emoji_name_valid,
            move |dialog, window, cx| {
                let name = dialog.read(cx).value(cx);
                let id = emoji.id.clone();
                let (st, id2, name2) = (state.clone(), id.clone(), name.clone());
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move {
                        api.edit_emoji(&id, &v0::DataEditEmoji { name: Some(name) })
                            .await
                    },
                    move |cx| {
                        st.update(cx, |s, cx| {
                            if let Some(e) = s.store.emojis.get_mut(&id2) {
                                e.name = name2;
                            }
                            cx.notify();
                        })
                    },
                );
            },
        );
        dialog.update(cx, |d, cx| d.set_value(current, window, cx));
        dialog
    }

    /// What the rename (`Some(name)`) or delete dialog sends.
    fn dev_call(&mut self, id: String, name: Option<String>, cx: &mut Context<Self>) {
        let id2 = id.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                match name {
                    Some(name) => api
                        .edit_emoji(&id, &v0::DataEditEmoji { name: Some(name) })
                        .await
                        .map(Some),
                    None => api.delete_emoji(&id).await.map(|_| None),
                }
            },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(Some(e)) => this.state.update(cx, |s, cx| {
                        s.store.emojis.insert(e.id.clone(), e);
                        cx.notify();
                    }),
                    Ok(None) => this.state.update(cx, |s, cx| {
                        s.store.emojis.remove(&id2);
                        cx.notify();
                    }),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// The `delete_emoji` modal.
    fn open_delete(&mut self, emoji: v0::Emoji, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        layout::confirm(
            window,
            cx,
            t_args("Delete :{0}:?", &[("0", emoji.name.clone().into())]),
            t("Deleting this emoji will disallow future use. All past uses will remain.")
                .into_owned(),
            t("Delete").into_owned(),
            true,
            move |dialog, window, cx| {
                let id = emoji.id.clone();
                let (st, id2) = (state.clone(), id.clone());
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move { api.delete_emoji(&id).await },
                    move |cx| {
                        st.update(cx, |s, cx| {
                            s.store.emojis.remove(&id2);
                            cx.notify();
                        })
                    },
                );
            },
        );
    }
}

impl Render for EmojiPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.clear_name {
            self.clear_name = false;
            self.name.update(cx, |i, cx| i.set_value("", window, cx));
        }
        let p = colors(cx);
        let s = self.state.read(cx);
        let needs = missing(s, &self.server, Need::ManageCustomisation);
        let emojis = self.emojis(s);
        let limit = Self::limit(s);
        let files = s.config.as_ref().and_then(|c| c.files_url());
        let creators: Vec<Option<String>> = emojis
            .iter()
            .map(|e| {
                s.store
                    .user(&e.creator_id)
                    .map(|_| crate::ui::people::name_in(&s.store, &e.creator_id, None))
            })
            .collect();
        let can_create = self.can_create(cx);
        let name = self.name_value(cx);

        // [image] [name ............] [Upload]
        //  hint or error
        let tile = div()
            .id("emoji-file")
            .flex_none()
            .size(px(44.))
            .rounded(px(crate::ui::kit::shape::field()))
            .overflow_hidden()
            .bg(p.field)
            .border_1()
            .border_color(parts::field_border())
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_color(p.fg_muted)
            .hover(|d| d.border_color(parts::field_border_hover()))
            .child(match &self.file {
                Some(path) => img(path.clone())
                    .size_full()
                    .rounded(px(crate::ui::kit::shape::field()))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => Icon::new(L::ImagePlus).size(px(20.)).into_any_element(),
            })
            .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)));
        let upload_label = if self.uploading {
            t("Uploading…")
        } else {
            t("Upload")
        };
        let submit = parts::button(
            &p,
            "emoji-upload",
            upload_label.into_owned(),
            Variant::Filled,
        )
        .h(px(44.))
        .px(px(16.))
        .when(!can_create, |d| d.opacity(0.5))
        .when(can_create, |d| {
            d.on_click(cx.listener(|this, _, _, cx| this.create(cx)))
        });
        let hint = match &self.error {
            Some(e) => error_text(&p, e.clone()).into_any_element(),
            None if !name.is_empty() && !emoji_name_valid(&name) => error_text(
                &p,
                t("Use lowercase letters, numbers and underscores.").into_owned(),
            )
            .into_any_element(),
            None => layout::start(text(
                t("A square image, then a name with lowercase letters, numbers and underscores.")
                    .into_owned(),
                13.,
                18.,
                FontWeight::NORMAL,
                p.fg_muted,
            ))
            .into_any_element(),
        };
        let upload = v_flex()
            .w_full()
            .gap(px(10.))
            .py(px(16.))
            .px(px(20.))
            .child(
                hrow()
                    .w_full()
                    .items_end()
                    .gap(px(16.))
                    .child(tile)
                    .child(div().flex_1().min_w_0().child(field(
                        &p,
                        "emoji-name",
                        Some(t("Name").into_owned().into()),
                        &self.name,
                        Some(32),
                        window,
                        cx,
                    )))
                    .child(submit),
            )
            .child(hint);
        let left = limit.saturating_sub(emojis.len());
        let upload_section = section(t("Upload emoji").into_owned())
            .description(t_args(
                "{0} of {1} slots left. Members use them as :name:.",
                &[("0", (left as i64).into()), ("1", (limit as i64).into())],
            ))
            .child(upload)
            .render(&p);

        let mut list = section(t_args(
            "{0} uploaded",
            &[("0", (emojis.len() as i64).into())],
        ));
        if emojis.is_empty() {
            list = list.row(
                parts::row("emoji-none", t("No custom emojis yet").into_owned())
                    .icon(L::FaceSlightlySmiling)
                    .description(t("Upload one above to get started.").into_owned()),
            );
        } else {
            for (emoji, creator) in emojis.into_iter().zip(creators) {
                let picture = match &files {
                    Some(base) => img(SharedString::from(format!(
                        "{}/emojis/{}",
                        base.trim_end_matches('/'),
                        emoji.id
                    )))
                    .size(px(32.))
                    .rounded(px(8.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                    None => div().size(px(32.)).into_any_element(),
                };
                let title = text(
                    format!("\u{2066}:{}:\u{2069}", emoji.name),
                    14.,
                    20.,
                    FontWeight::MEDIUM,
                    p.fg_primary,
                )
                .into_any_element();
                let description =
                    creator.map(|c| SharedString::from(t_args("Added by {0}", &[("0", c.into())])));
                let (e1, e2) = (emoji.clone(), emoji.clone());
                let edit = parts::toolbar_button(
                    &p,
                    SharedString::from(format!("emoji-edit-{}", emoji.id)),
                    L::Pencil,
                    18.,
                )
                .tooltip(|w, cx| {
                    crate::ui::kit::tooltip::tooltip(t("Edit emoji").into_owned())(w, cx)
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.open_rename(e1.clone(), window, cx);
                }));
                let delete =
                    danger_tool(
                        &p,
                        SharedString::from(format!("emoji-delete-{}", emoji.id)),
                        L::Trash,
                    )
                    .tooltip(|w, cx| {
                        crate::ui::kit::tooltip::tooltip(t("Delete emoji").into_owned())(w, cx)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_delete(e2.clone(), window, cx)
                    }));
                // (lane gaps) EmojiList.tsx: the row opens `emoji_preview`
                let preview: std::rc::Rc<dyn Fn(&mut Window, &mut gpui::App)> = {
                    let (st, id, name) = (self.state.clone(), emoji.id.clone(), emoji.name.clone());
                    std::rc::Rc::new(move |window, cx| {
                        crate::ui::modals::misc::open_emoji_preview(window, cx, &st, &id, &name);
                    })
                };
                list = list.row_el(
                    element_row(
                        &p,
                        SharedString::from(format!("emoji-{}", emoji.id)),
                        Some(picture),
                        title,
                        description,
                        false,
                        Some(preview),
                    )
                    .child(
                        hrow()
                            .flex_none()
                            .gap(px(4.))
                            .items_center()
                            .child(edit)
                            .child(delete),
                    ),
                );
            }
        }

        page_stack().child(anchor(
            &p,
            "emoji",
            None,
            None,
            needs,
            v_flex()
                .w_full()
                .gap(px(24.))
                .child(upload_section)
                .child(list.render(&p)),
        ))
    }
}
