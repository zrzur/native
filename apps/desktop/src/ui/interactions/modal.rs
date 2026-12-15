//! `InteractionModal.tsx` and `InteractionModalForm.tsx`: a form a bot
//! opened for this person. Text fields, one-choice and many-choice lists
//! and checkboxes; Submit sends a `ModalSubmit` interaction.

use std::collections::{HashMap, HashSet};

use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{input::InputState, v_flex};
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::{OpenModal, store, store_mut, submit_modal};
use crate::state::AppState;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame};
use crate::ui::panels::{self, icon, row, z};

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
    Choice {
        id: String,
        label: String,
        options: Vec<v0::SelectOption>,
        multi: bool,
        min: u8,
        max: u8,
        required: bool,
    },
    Check {
        id: String,
        label: String,
    },
    /// Not supported natively yet (file pickers): shown, not sent
    Unsupported {
        label: String,
    },
    Text2(String),
}

pub struct ModalForm {
    state: Entity<AppState>,
    modal: OpenModal,
    fields: Vec<Field>,
    picked: HashMap<String, HashSet<String>>,
    checked: HashSet<String>,
    error: Option<String>,
    sent: bool,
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
                let multi = matches!(style, v0::TextInputStyle::Paragraph);
                let input = cx.new(|cx| {
                    let mut i = InputState::new(window, cx)
                        .default_value(value.clone().unwrap_or_default());
                    if let Some(p) = placeholder {
                        i = i.placeholder(p.clone());
                    }
                    let _ = (multi, max_length);
                    i
                });
                fields.push(Field::Text {
                    id: custom_id.clone(),
                    label: if label.is_empty() { l.clone() } else { label },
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
                    options: options.clone(),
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
                    options: options.clone(),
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
                    options: options.clone(),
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
                    input,
                    ..
                } => {
                    let n = input.read(cx).value().trim().chars().count();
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
                _ => {}
            }
        }
        None
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sent {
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
                Field::Text { id, input, .. } => Some(json!({ "custom_id": id, "value": input.read(cx).value().to_string() })),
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
                Field::Unsupported { label } => body.child(
                    v_flex().gap(px(4.)).child(legend(label)).child(
                        div()
                            .text_size(px(13.))
                            .text_color(z::fg_muted())
                            .child(t("Choose a file").into_owned()),
                    ),
                ),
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
                Field::Choice {
                    id,
                    label,
                    options,
                    multi,
                    max,
                    ..
                } => {
                    let chosen = self.picked.get(id).cloned().unwrap_or_default();
                    body.child(
                        v_flex()
                            .gap(px(8.))
                            .when(!label.is_empty(), |d| d.child(legend(label)))
                            .child(v_flex().gap(px(4.)).children(options.iter().map(|o| {
                                let on = chosen.contains(&o.value);
                                let (w, id2, v, multi, max) =
                                    (weak.clone(), id.clone(), o.value.clone(), *multi, *max);
                                row()
                                    .id(SharedString::from(format!("modal-option-{i}-{}", o.value)))
                                    .items_center()
                                    .gap(px(8.))
                                    .px(px(10.))
                                    .py(px(6.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(z::float_hover()))
                                    .when(on, |d| d.bg(z::accent_muted()))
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
                                            }
                                            cx.notify();
                                        })
                                        .ok();
                                    })
                                    .child(
                                        div()
                                            .size(px(16.))
                                            .when(multi, |d| d.rounded(px(4.)))
                                            .when(!multi, |d| d.rounded_full())
                                            .border_1()
                                            .border_color(if on {
                                                z::accent()
                                            } else {
                                                z::border_strong()
                                            })
                                            .bg(if on { z::accent() } else { z::bg_raised() }),
                                    )
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .child(
                                                div()
                                                    .text_size(px(14.))
                                                    .text_color(z::fg_primary())
                                                    .child(o.label.clone()),
                                            )
                                            .children(o.description.clone().map(|d| {
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(z::fg_muted())
                                                    .child(d)
                                            })),
                                    )
                            }))),
                    )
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
                    .disabled(self.sent)
                    .on_click(move |window, cx| {
                        w.update(cx, |this, cx| this.submit(window, cx)).ok();
                    }),
            )
            .child(body)
    }
}
