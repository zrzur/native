//! `InteractionModal.tsx` and `InteractionModalForm.tsx`: a form a bot
//! opened for this person. Text fields, one-choice and many-choice lists
//! and checkboxes; Submit sends a `ModalSubmit` interaction.

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{
    input::{InputState, TextareaState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::{OpenModal, store, store_mut, submit_modal};
use crate::state::AppState;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame};
use crate::ui::panels::{self, icon, row, z};

/// Development: `bot-form [channel]` opens a form with every field kind
/// (sending it fails: there is no such interaction).
pub fn dev_form(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let current = state.read(cx).current_channel();
    let channel = if let (true, Some(c)) = (channel.is_empty(), current) {
        c
    } else if channel.is_empty() {
        let s = state.read(cx);
        let mut text: Vec<&String> = s
            .store
            .channels
            .iter()
            .filter(|(_, c)| matches!(c, v0::Channel::TextChannel { .. }))
            .map(|(id, _)| id)
            .collect();
        text.sort();
        text.first().map(|c| c.to_string()).unwrap_or_default()
    } else {
        channel.to_owned()
    };
    let Ok(modal) = serde_json::from_value::<v0::Modal>(json!({
        "custom_id": "dev", "title": "Apply for the team",
        "components": [
            { "type": "Text", "content": "Tell us a little about yourself." },
            { "type": "Field", "label": "Name", "component": { "type": "TextInput", "custom_id": "name", "style": "Short", "label": "Name", "placeholder": "Your name" } },
            { "type": "Field", "label": "Why do you want to join?", "component": { "type": "TextInput", "custom_id": "why", "style": "Paragraph", "label": "Why", "min_length": 10 } },
            { "type": "Field", "label": "Class", "component": { "type": "RadioGroup", "custom_id": "class", "options": [ { "label": "Mage", "value": "m", "emoji": "🔮" }, { "label": "Knight", "value": "k", "emoji": "🛡️" } ] } },
            { "type": "Field", "label": "Favourite game", "component": { "type": "StringSelect", "custom_id": "game", "options": [ { "label": "Connect Four", "value": "c4", "emoji": "🟡", "description": "Four in a row wins" }, { "label": "Memory Pairs", "value": "mp", "emoji": "🃏" }, { "label": "Bingo", "value": "b", "emoji": "🎱" } ] } },
            { "type": "Field", "label": "Your role", "component": { "type": "RoleSelect", "custom_id": "role" } },
            { "type": "Field", "label": "Who invited you?", "component": { "type": "UserSelect", "custom_id": "who" } },
            { "type": "Field", "label": "Screenshot", "component": { "type": "FileUpload", "custom_id": "shot", "max_values": 2 } },
            { "type": "Field", "label": "I accept the rules", "component": { "type": "Checkbox", "custom_id": "rules" } }
        ]
    })) else {
        return;
    };
    store_mut(cx).modal = Some(OpenModal {
        id: "dev".into(),
        channel,
        modal,
        application: None,
    });
    open_pending(state, cx);
}

/// Opens the form the gateway brought, in the active window.
pub fn open_pending(state: &Entity<AppState>, cx: &mut App) {
    let Some(m) = store(cx).and_then(|s| s.modal.clone()) else {
        return;
    };
    let Some(handle) = cx.active_window().or_else(|| cx.windows().first().copied()) else {
        return;
    };
    let st = state.clone();
    let _ = handle.update(cx, move |_, window, cx| {
        let view = cx.new(|cx| ModalForm::new(st, m, window, cx));
        frame::open(window, cx, frame::Size::Md, true, view.clone());
        crate::ui::modals::dev_view(cx, &view, ModalForm::dev);
    });
}

/// One field of the form, as drawn.
enum Field {
    Text {
        id: String,
        label: String,
        required: bool,
        min: Option<u16>,
        input: Entity<InputState>,
    },
    /// `TextInput` with the `Paragraph` style: a box of several lines
    Area {
        id: String,
        label: String,
        required: bool,
        min: Option<u16>,
        input: Entity<TextareaState>,
    },
    Choice {
        id: String,
        label: String,
        options: Vec<super::components::Opt>,
        /// `RadioGroup`: sent as one `value`, not `values`
        radio: bool,
        /// a select menu (Discord draws a closed field with a list); radio
        /// and checkbox groups show every choice
        dropdown: bool,
        multi: bool,
        min: u8,
        max: u8,
        required: bool,
    },
    Check {
        id: String,
        label: String,
    },
    /// `FileUpload`: files are uploaded when picked and sent by id
    Files {
        id: String,
        label: String,
        min: u8,
        max: u8,
        /// (id, name)
        files: Vec<(String, String)>,
    },
    /// Anything a form cannot hold (a button): shown, not sent
    Unsupported {
        label: String,
    },
    Text2(String),
}

/// A bot's choices with their emoji (`SelectOption`), as the menus draw them.
fn opts(options: &[v0::SelectOption]) -> Vec<super::components::Opt> {
    options
        .iter()
        .map(|o| super::components::Opt {
            value: o.value.clone(),
            label: o.label.clone(),
            description: o.description.clone(),
            mark: o.emoji.clone().map(super::components::Mark::Emoji).unwrap_or(super::components::Mark::None),
        })
        .collect()
}

pub struct ModalForm {
    state: Entity<AppState>,
    modal: OpenModal,
    fields: Vec<Field>,
    picked: HashMap<String, HashSet<String>>,
    checked: HashSet<String>,
    error: Option<String>,
    sent: bool,
    /// a file is being uploaded: Submit waits
    uploading: bool,
    /// the select menu whose list is open (its field's index)
    open: Option<usize>,
}

impl ModalForm {
    fn new(
        state: Entity<AppState>,
        modal: OpenModal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut fields = vec![];
        let mut picked = HashMap::new();
        let mut checked = HashSet::new();
        let server = match state.read(cx).store.channels.get(&modal.channel) {
            Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
            _ => None,
        };
        let mut add = |label: String,
                       c: &v0::Component,
                       fields: &mut Vec<Field>,
                       cx: &mut Context<Self>| match c {
            v0::Component::TextInput {
                custom_id,
                style,
                label: l,
                placeholder,
                required,
                min_length,
                max_length,
                value,
            } => {
                let label = if label.is_empty() { l.clone() } else { label };
                if matches!(style, v0::TextInputStyle::Paragraph) {
                    let input = cx.new(|cx| {
                        let mut i = TextareaState::new(window, cx)
                            .spell_checker(crate::ui::spellcheck::checker())
                            .auto_grow(3, 8)
                            .default_value(value.clone().unwrap_or_default());
                        if let Some(p) = placeholder {
                            i = i.placeholder(p.clone());
                        }
                        i
                    });
                    fields.push(Field::Area {
                        id: custom_id.clone(),
                        label,
                        required: *required,
                        min: *min_length,
                        input,
                    });
                    return;
                }
                let input = cx.new(|cx| {
                    let mut i = InputState::new(window, cx)
                        .default_value(value.clone().unwrap_or_default());
                    if let Some(p) = placeholder {
                        i = i.placeholder(p.clone());
                    }
                    let _ = max_length;
                    i
                });
                fields.push(Field::Text {
                    id: custom_id.clone(),
                    label,
                    required: *required,
                    min: *min_length,
                    input,
                });
            }
            v0::Component::StringSelect {
                custom_id,
                options,
                min_values,
                max_values,
                ..
            } => {
                let d: HashSet<String> = options
                    .iter()
                    .filter(|o| o.default)
                    .map(|o| o.value.clone())
                    .collect();
                picked.insert(custom_id.clone(), d);
                fields.push(Field::Choice {
                    id: custom_id.clone(),
                    label,
                    options: opts(options),
                    radio: false,
                    dropdown: true,
                    multi: max_values.unwrap_or(1) > 1,
                    min: min_values.unwrap_or(1),
                    max: max_values.unwrap_or(1),
                    required: min_values.unwrap_or(1) > 0,
                });
            }
            v0::Component::RadioGroup {
                custom_id,
                options,
                required,
            } => {
                let d: HashSet<String> = options
                    .iter()
                    .filter(|o| o.default)
                    .map(|o| o.value.clone())
                    .take(1)
                    .collect();
                picked.insert(custom_id.clone(), d);
                fields.push(Field::Choice {
                    id: custom_id.clone(),
                    label,
                    options: opts(options),
                    radio: true,
                    dropdown: false,
                    multi: false,
                    min: 1,
                    max: 1,
                    required: *required,
                });
            }
            v0::Component::CheckboxGroup {
                custom_id,
                options,
                min_values,
                max_values,
                required,
            } => {
                let d: HashSet<String> = options
                    .iter()
                    .filter(|o| o.default)
                    .map(|o| o.value.clone())
                    .collect();
                picked.insert(custom_id.clone(), d);
                fields.push(Field::Choice {
                    id: custom_id.clone(),
                    label,
                    options: opts(options),
                    radio: false,
                    dropdown: false,
                    multi: true,
                    min: min_values.unwrap_or(0),
                    max: max_values.unwrap_or(options.len() as u8),
                    required: *required,
                });
            }
            v0::Component::Checkbox { custom_id, default } => {
                if *default {
                    checked.insert(custom_id.clone());
                }
                fields.push(Field::Check {
                    id: custom_id.clone(),
                    label,
                });
            }
            v0::Component::UserSelect {
                custom_id,
                min_values,
                max_values,
                ..
            }
            | v0::Component::RoleSelect {
                custom_id,
                min_values,
                max_values,
                ..
            }
            | v0::Component::MentionableSelect {
                custom_id,
                min_values,
                max_values,
                ..
            }
            | v0::Component::ChannelSelect {
                custom_id,
                min_values,
                max_values,
                ..
            } => {
                let options = super::components::entity_options(state.read(cx), server.as_deref(), c);
                fields.push(Field::Choice {
                    id: custom_id.clone(),
                    label,
                    options,
                    radio: false,
                    dropdown: true,
                    multi: max_values.unwrap_or(1) > 1,
                    min: min_values.unwrap_or(1),
                    max: max_values.unwrap_or(1),
                    required: min_values.unwrap_or(1) > 0,
                });
            }
            v0::Component::FileUpload {
                custom_id,
                min_values,
                max_values,
                required,
                ..
            } => {
                fields.push(Field::Files {
                    id: custom_id.clone(),
                    label,
                    min: min_values.unwrap_or(if *required { 1 } else { 0 }),
                    max: max_values.unwrap_or(1),
                    files: vec![],
                });
            }
            _ => fields.push(Field::Unsupported { label }),
        };
        for b in &modal.modal.components {
            match b {
                v0::ComponentBlock::Field {
                    label, component, ..
                } => add(label.clone(), component, &mut fields, cx),
                v0::ComponentBlock::ActionRow { components } => {
                    for c in components {
                        add(String::new(), c, &mut fields, cx);
                    }
                }
                v0::ComponentBlock::Text { content } => fields.push(Field::Text2(content.clone())),
                _ => {}
            }
        }
        Self {
            state,
            modal,
            fields,
            picked,
            checked,
            error: None,
            sent: false,
            uploading: false,
            open: None,
        }
    }

    /// The first thing missing, in words (`validate`).
    fn problem(&self, cx: &App) -> Option<String> {
        for f in &self.fields {
            match f {
                Field::Text {
                    label,
                    required,
                    min,
                    ..
                }
                | Field::Area {
                    label,
                    required,
                    min,
                    ..
                } => {
                    let n = f.value(cx).unwrap_or_default().trim().chars().count();
                    if *required && n == 0 {
                        return Some(zrzur_i18n::t_args(
                            "Fill in \"{0}\".",
                            &[("0", crate::ui::arg(label.clone()))],
                        ));
                    }
                    if let Some(m) = min
                        && n > 0
                        && n < *m as usize
                    {
                        return Some(zrzur_i18n::t_args(
                            "\"{label}\" needs at least {0} characters.",
                            &[
                                ("label", crate::ui::arg(label.clone())),
                                ("0", zrzur_i18n::Arg::from(*m as i64)),
                            ],
                        ));
                    }
                }
                Field::Choice {
                    id,
                    label,
                    min,
                    required,
                    multi,
                    ..
                } => {
                    let n = self.picked.get(id).map(|s| s.len()).unwrap_or(0);
                    if *required && n == 0 {
                        return Some(zrzur_i18n::t_args(
                            "Choose an option for \"{label}\".",
                            &[("label", crate::ui::arg(label.clone()))],
                        ));
                    }
                    if *multi && n < *min as usize && *required {
                        return Some(zrzur_i18n::t_args(
                            "Choose at least {min} for \"{label}\".",
                            &[
                                ("min", zrzur_i18n::Arg::from(*min as i64)),
                                ("label", crate::ui::arg(label.clone())),
                            ],
                        ));
                    }
                }
                Field::Files {
                    label, min, files, ..
                } => {
                    if files.len() < *min as usize {
                        return Some(zrzur_i18n::t_args(
                            "Add a file to \"{label}\".",
                            &[("label", crate::ui::arg(label.clone()))],
                        ));
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// `upload`: picks files and uploads each to `attachments`; their ids
    /// go with the form.
    fn pick_files(&mut self, field: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Field::Files { max, files, .. }) = self.fields.get(field) else {
            return;
        };
        let room = (*max as usize).saturating_sub(files.len());
        if room == 0 || self.uploading {
            return;
        }
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: room > 1,
            prompt: Some(t("Choose a file").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let picked: Vec<(String, Vec<u8>)> = paths
                .into_iter()
                .take(room)
                .filter_map(|p| {
                    let name = p.file_name()?.to_string_lossy().into_owned();
                    Some((name, std::fs::read(&p).ok()?))
                })
                .collect();
            if picked.is_empty() {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.uploading = true;
                cx.notify();
                let files_url = this
                    .state
                    .read(cx)
                    .config
                    .as_ref()
                    .and_then(|c| c.files_url())
                    .unwrap_or_default();
                crate::ui::modals::call(
                    &this.state,
                    window,
                    cx,
                    move |api| async move {
                        let mut done = vec![];
                        for (name, bytes) in picked {
                            let mime = zrzur_core::client::content_type_of(&name);
                            let id = api
                                .upload(&files_url, "attachments", &name, &bytes, mime)
                                .await?;
                            done.push((id, name));
                        }
                        Ok(done)
                    },
                    move |this: &mut Self, r, _, cx| {
                        this.uploading = false;
                        match r {
                            Ok(done) => {
                                if let Some(Field::Files { files, .. }) = this.fields.get_mut(field)
                                {
                                    files.extend(done);
                                }
                                this.error = None;
                            }
                            Err(e) => this.error = Some(e),
                        }
                        cx.notify();
                    },
                );
            });
        })
        .detach();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sent || self.uploading {
            return;
        }
        if let Some(p) = self.problem(cx) {
            self.error = Some(p);
            cx.notify();
            return;
        }
        let fields: Vec<Value> = self
            .fields
            .iter()
            .filter_map(|f| match f {
                Field::Text { id, .. } | Field::Area { id, .. } => Some(json!({ "custom_id": id, "value": f.value(cx).unwrap_or_default() })),
                Field::Choice { id, radio: true, .. } => {
                    Some(json!({ "custom_id": id, "value": self.picked.get(id).and_then(|s| s.iter().next().cloned()) }))
                }
                Field::Files { id, files, .. } => {
                    Some(json!({ "custom_id": id, "values": files.iter().map(|(i, _)| i.clone()).collect::<Vec<_>>() }))
                }
                Field::Choice { id, .. } => {
                    Some(json!({ "custom_id": id, "values": self.picked.get(id).map(|s| s.iter().cloned().collect::<Vec<_>>()).unwrap_or_default() }))
                }
                Field::Check { id, .. } => Some(json!({ "custom_id": id, "checked": self.checked.contains(id) })),
                _ => None,
            })
            .collect();
        self.sent = true;
        submit_modal(
            &self.state,
            &self.modal.id,
            &self.modal.channel,
            &self.modal.modal.custom_id,
            fields,
            cx,
        );
        store_mut(cx).modal = None;
        frame::close(window, cx);
    }

    /// Development commands: `type <n> <text>`, `pick <id> <value>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => {
                let (n, text) = arg.split_once(' ').unwrap_or((arg, ""));
                let n: usize = n.parse().unwrap_or(0);
                if let Some(Field::Text { input, .. }) = self
                    .fields
                    .iter()
                    .filter(|f| matches!(f, Field::Text { .. }))
                    .nth(n)
                {
                    input.update(cx, |i, cx| i.set_value(text.to_owned(), window, cx));
                }
            }
            "pick" => {
                let (id, v) = arg.split_once(' ').unwrap_or((arg, ""));
                self.picked
                    .entry(id.to_owned())
                    .or_default()
                    .insert(v.to_owned());
            }
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }
}

impl Field {
    /// The typed text of a text field
    fn value(&self, cx: &App) -> Option<String> {
        match self {
            Field::Text { input, .. } => Some(input.read(cx).value().to_string()),
            Field::Area { input, .. } => Some(input.read(cx).value().to_string()),
            _ => None,
        }
    }
}

impl Render for ModalForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let mut body = v_flex().gap(px(16.));
        for (i, f) in self.fields.iter().enumerate() {
            let legend = |l: &str| {
                panels::start_text(div())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(z::fg_secondary())
                    .child(l.to_owned())
            };
            body = match f {
                Field::Text { label, input, .. } => body.child(
                    crate::ui::modals::kit::field(
                        SharedString::from(format!("modal-field-{i}")),
                        input,
                    )
                    .label(label.clone())
                    .render(window, cx),
                ),
                Field::Text2(content) => body.child(
                    panels::start_text(div())
                        .text_size(px(14.))
                        .text_color(z::fg_primary())
                        .child(content.clone()),
                ),
                Field::Area { label, input, .. } => body.child(
                    crate::ui::modals::manage::textarea_field(window, cx, label.clone(), input),
                ),
                Field::Unsupported { label } => {
                    body.child(v_flex().gap(px(4.)).child(legend(label)))
                }
                Field::Files {
                    label, max, files, ..
                } => {
                    let uploading = self.uploading;
                    let list = files.iter().enumerate().map(|(n, (fid, name))| {
                        let (w, fid) = (weak.clone(), fid.clone());
                        row()
                            .items_center()
                            .gap(px(8.))
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(8.))
                            .bg(z::bg_raised())
                            .child(crate::ui::chat::icons::icon("file", 16., z::fg_secondary()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.))
                                    .text_color(z::fg_primary())
                                    .child(name.clone()),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("modal-file-x-{i}-{n}")))
                                    .flex_none()
                                    .cursor_pointer()
                                    .rounded(px(6.))
                                    .hover(|s| s.bg(z::float_hover()))
                                    .child(icon("x", 16., z::fg_muted()))
                                    .on_click(move |_, _, cx| {
                                        let fid = fid.clone();
                                        w.update(cx, |this, cx| {
                                            if let Some(Field::Files { files, .. }) =
                                                this.fields.get_mut(i)
                                            {
                                                files.retain(|(x, _)| *x != fid);
                                            }
                                            cx.notify();
                                        })
                                        .ok();
                                    }),
                            )
                    });
                    let w = weak.clone();
                    let zone = (files.len() < *max as usize).then(|| {
                        row()
                            .id(SharedString::from(format!("modal-files-{i}")))
                            .items_center()
                            .justify_center()
                            .gap(px(8.))
                            .py(px(14.))
                            .rounded(px(10.))
                            .border_1()
                            .border_dashed()
                            .border_color(z::border_strong())
                            .text_size(px(14.))
                            .text_color(z::fg_secondary())
                            .when(!uploading, |d| {
                                d.cursor_pointer().hover(|s| s.bg(z::float_hover()))
                            })
                            .child(crate::ui::chat::icons::icon(
                                "upload-simple",
                                18.,
                                z::fg_secondary(),
                            ))
                            .child(
                                if uploading {
                                    t("Uploading…")
                                } else {
                                    t("Choose a file")
                                }
                                .into_owned(),
                            )
                            .on_click(move |_, window, cx| {
                                w.update(cx, |this, cx| this.pick_files(i, window, cx)).ok();
                            })
                    });
                    body.child(
                        v_flex()
                            .gap(px(8.))
                            .child(legend(label))
                            .children(list)
                            .children(zone),
                    )
                }
                Field::Check { id, label } => {
                    let on = self.checked.contains(id);
                    let (w, id2) = (weak.clone(), id.clone());
                    body.child(
                        row()
                            .id(SharedString::from(format!("modal-check-{i}")))
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let id2 = id2.clone();
                                w.update(cx, |this, cx| {
                                    if !this.checked.remove(&id2) {
                                        this.checked.insert(id2);
                                    }
                                    cx.notify();
                                })
                                .ok();
                            })
                            .child(
                                // (lane icons) InteractionModalForm.tsx Mark: 16 px box, 12 px check
                                div()
                                    .size(px(16.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if on { z::accent() } else { z::border_strong() })
                                    .bg(if on { z::accent() } else { z::bg_raised() })
                                    .when(on, |d| d.child(icon("check", 12., gpui::white()))),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(z::fg_primary())
                                    .child(label.clone()),
                            ),
                    )
                }
                Field::Choice { id, label, options, multi, max, dropdown, .. } => {
                    let chosen = self.picked.get(id).cloned().unwrap_or_default();
                    let (multi, max) = (*multi, *max);
                    let open = self.open == Some(i);
                    // one choice: Discord's row (mark, label, description);
                    // the chosen ones in the accent, never a check mark
                    let option_row = |o: &super::components::Opt, boxed: bool| {
                        let on = chosen.contains(&o.value);
                        let (w, id2, v, dropdown) = (weak.clone(), id.clone(), o.value.clone(), *dropdown);
                        row()
                            .id(SharedString::from(format!("modal-option-{i}-{}", o.value)))
                            .items_center()
                            .gap(px(10.))
                            .px(px(10.))
                            .py(px(8.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(if on { z::accent() } else { gpui::transparent_black() })
                            .when(on, |d| d.bg(z::accent_muted()))
                            .when(!on, |d| d.hover(|s| s.bg(z::float_hover())))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let (id2, v) = (id2.clone(), v.clone());
                                w.update(cx, |this, cx| {
                                    let set = this.picked.entry(id2).or_default();
                                    if multi {
                                        if !set.remove(&v) && set.len() < max as usize {
                                            set.insert(v);
                                        }
                                    } else {
                                        set.clear();
                                        set.insert(v);
                                        if dropdown {
                                            this.open = None;
                                        }
                                    }
                                    cx.notify();
                                })
                                .ok();
                            })
                            // a radio or checkbox group keeps its round or
                            // square mark, filled when chosen
                            .when(boxed, |d| {
                                d.child(
                                    div()
                                        .size(px(16.))
                                        .flex_none()
                                        .when(multi, |d| d.rounded(px(4.)))
                                        .when(!multi, |d| d.rounded_full())
                                        .border_1()
                                        .border_color(if on { z::accent() } else { z::border_strong() })
                                        .bg(if on { z::accent() } else { z::bg_raised() }),
                                )
                            })
                            .children(super::components::mark_element(&o.mark))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().text_size(px(14.)).font_weight(FontWeight::MEDIUM).text_color(z::fg_primary()).child(o.label.clone()))
                                    .children(o.description.clone().map(|d| div().truncate().text_size(px(12.)).text_color(z::fg_muted()).child(d))),
                            )
                    };
                    let field: AnyElement = if *dropdown {
                        let picked_opts: Vec<&super::components::Opt> = options.iter().filter(|o| chosen.contains(&o.value)).collect();
                        let shown: AnyElement = match picked_opts.as_slice() {
                            [] => div().truncate().text_color(z::fg_muted()).child(t("Make a selection").into_owned()).into_any_element(),
                            [one] => row()
                                .min_w_0()
                                .gap(px(8.))
                                .items_center()
                                .children(super::components::mark_element(&one.mark))
                                .child(div().min_w_0().truncate().text_color(z::fg_primary()).child(one.label.clone()))
                                .into_any_element(),
                            many => div()
                                .min_w_0()
                                .truncate()
                                .text_color(z::fg_primary())
                                .child(many.iter().map(|o| o.label.as_str()).collect::<Vec<_>>().join(", "))
                                .into_any_element(),
                        };
                        let w = weak.clone();
                        let trigger = row()
                            .id(SharedString::from(format!("modal-select-{i}")))
                            .w_full()
                            .min_h(px(40.))
                            .px(px(12.))
                            .py(px(8.))
                            .gap(px(8.))
                            .items_center()
                            .justify_between()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(if open { z::accent() } else { z::border_soft() })
                            .when(!open, |d| d.hover(|s| s.border_color(z::border_strong())))
                            .bg(z::bg_input())
                            .text_size(px(14.))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                w.update(cx, |this, cx| {
                                    this.open = if this.open == Some(i) { None } else { Some(i) };
                                    cx.notify();
                                })
                                .ok();
                            })
                            .child(shown)
                            .child(
                                div()
                                    .flex_none()
                                    .when(open, |d| d.child(icon("caret-up", 16., z::fg_primary())))
                                    .when(!open, |d| d.child(icon("caret-down", 16., z::icon_muted()))),
                            );
                        let list = open.then(|| {
                            v_flex()
                                .id(SharedString::from(format!("modal-list-{i}")))
                                .max_h(px(240.))
                                .overflow_y_scroll()
                                .p(px(4.))
                                .gap(px(2.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(z::popover_border())
                                .bg(z::popover_bg())
                                .shadow_lg()
                                .children(options.iter().map(|o| option_row(o, false)))
                                .when(options.is_empty(), |d| {
                                    d.child(div().px(px(10.)).py(px(8.)).text_size(px(14.)).text_color(z::fg_muted()).child(t("No results").into_owned()))
                                })
                        });
                        v_flex().gap(px(4.)).child(trigger).children(list).into_any_element()
                    } else {
                        v_flex().gap(px(4.)).children(options.iter().map(|o| option_row(o, true))).into_any_element()
                    };
                    body.child(v_flex().gap(px(8.)).when(!label.is_empty(), |d| d.child(legend(label))).child(field))
                }
            };
        }
        let w = weak.clone();
        Frame::new("interaction-modal")
            .title(self.modal.modal.title.clone())
            .error(self.error.clone())
            .action(
                Action::new(t("Cancel").into_owned()).on_click(|window, cx| {
                    store_mut(cx).modal = None;
                    frame::close(window, cx);
                }),
            )
            .action(
                Action::new(t("Submit").into_owned())
                    .variant(ActionVariant::Primary)
                    .disabled(self.sent || self.uploading)
                    .on_click(move |window, cx| {
                        w.update(cx, |this, cx| this.submit(window, cx)).ok();
                    }),
            )
            .child(body)
    }
}
