//! `useApply.ts`, `rules.ts` `applyModal` and `MenuItems.tsx`: applying to
//! a server, and the server menu's Applications row.
//!
//! The web shows the form's questions in the same window as a bot's form
//! (`openLocalForm`). The native bot form ([`crate::ui::interactions`])
//! only answers bots, so the form is drawn here the same way: text fields,
//! one-choice and many-choice lists and checkboxes; its description and
//! what it asks of the person applying come first, as text.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::api::seg;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::{applications_on, pending_count, rules, s, server_forms, store};
use crate::state::{AppState, Route};
use crate::ui::menus::{Entry, Glyph, Item};
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

/// `useApply`: with one form (or a server with one open form) its questions
/// open at once; a server with several open forms asks which first.
pub fn apply(
    state: &Entity<AppState>,
    server: &str,
    form: Option<&str>,
    channel: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) {
    if !state.read(cx).store.servers.contains_key(server) {
        return;
    }
    let list = store(cx).read(cx).forms(server).cloned();
    let Some(list) = list else {
        // `loadForms`: ask, then go on once they are in
        server_forms(state, server, false, cx);
        let (st, sv, f, c) = (
            state.clone(),
            server.to_owned(),
            form.map(str::to_owned),
            channel.map(str::to_owned),
        );
        let store = store(cx);
        let handle = window.window_handle();
        let sub = Rc::new(std::cell::RefCell::new(None));
        let sub2 = sub.clone();
        *sub.borrow_mut() = Some(cx.observe(&store, move |store, cx| {
            if store.read(cx).forms(&sv).is_none() {
                return;
            }
            sub2.borrow_mut().take();
            let (st, sv, f, c) = (st.clone(), sv.clone(), f.clone(), c.clone());
            let _ = handle.update(cx, move |_, window, cx| {
                apply(&st, &sv, f.as_deref(), c.as_deref(), window, cx)
            });
        }));
        return;
    };
    let open = list.open();
    let chosen = form
        .map(str::to_owned)
        .or_else(|| (open.len() == 1).then(|| s(open[0], "_id").to_owned()));
    let Some(chosen) = chosen else {
        let (st, sv, c) = (state.clone(), server.to_owned(), channel.map(str::to_owned));
        let on_apply: crate::ui::modals::community::OnApply =
            Rc::new(move |form: String, window: &mut Window, cx: &mut App| {
                apply(&st, &sv, Some(&form), c.as_deref(), window, cx)
            });
        crate::ui::modals::community::open_apply_application(
            window,
            cx,
            state,
            server,
            Some(on_apply),
        );
        return;
    };
    let Some(form) = list.form(&chosen).cloned() else {
        state.update(cx, |s, cx| {
            s.show_error(t("This form is not there any more.").into_owned(), cx)
        });
        return;
    };
    if form.get("open").and_then(Value::as_bool) != Some(true) {
        state.update(cx, |s, cx| {
            s.show_error(t("This form is closed for now.").into_owned(), cx)
        });
        return;
    }
    let lines = rules(state.read(cx), server, &form);
    let st = state.clone();
    let sv = server.to_owned();
    let view = cx.new(|cx| ApplyForm::new(st, sv, form, lines, window, cx));
    frame::open(window, cx, Size::Md, true, view.clone());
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
    Area {
        id: String,
        label: String,
        required: bool,
        min: Option<u16>,
        max: usize,
        input: Entity<TextareaState>,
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
    /// Not supported natively yet (file questions): shown, not sent
    Unsupported {
        label: String,
    },
    Words(String),
}

/// `applyModal(form, rules)` in the form window.
pub struct ApplyForm {
    state: Entity<AppState>,
    server: String,
    form_id: String,
    title: String,
    fields: Vec<Field>,
    picked: HashMap<String, HashSet<String>>,
    checked: HashSet<String>,
    error: Option<String>,
    busy: bool,
}

impl ApplyForm {
    fn new(
        state: Entity<AppState>,
        server: String,
        form: Value,
        lines: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut fields = vec![];
        let mut picked = HashMap::new();
        let mut checked = HashSet::new();
        let description = s(&form, "description").trim().to_owned();
        if !description.is_empty() {
            fields.push(Field::Words(description));
        }
        if !lines.is_empty() {
            fields.push(Field::Words(
                lines
                    .iter()
                    .map(|l| format!("- {l}"))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ));
        }
        let blocks: Vec<v0::ComponentBlock> = form
            .get("form")
            .and_then(|f| f.get("components"))
            .cloned()
            .and_then(|c| serde_json::from_value(c).ok())
            .unwrap_or_default();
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
                ..
            } => {
                let multi = matches!(style, v0::TextInputStyle::Paragraph);
                let label = if label.is_empty() { l.clone() } else { label };
                if multi {
                    let input = cx.new(|cx| {
                        let mut i = TextareaState::new(window, cx).spell_checker(crate::ui::spellcheck::checker())
                            .auto_grow(3, 8)
                            .default_value(value.clone().unwrap_or_default());
                        if let Some(p) = placeholder {
                            i = i.placeholder(p.clone());
                        }
                        i
                    });
                    cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
                        .detach();
                    fields.push(Field::Area {
                        id: custom_id.clone(),
                        label,
                        required: *required,
                        min: *min_length,
                        max: max_length.map(|m| m as usize).unwrap_or(4000),
                        input,
                    });
                } else {
                    let input = cx.new(|cx| {
                        let mut i = InputState::new(window, cx)
                            .default_value(value.clone().unwrap_or_default());
                        if let Some(p) = placeholder {
                            i = i.placeholder(p.clone());
                        }
                        i
                    });
                    cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
                        .detach();
                    fields.push(Field::Text {
                        id: custom_id.clone(),
                        label,
                        required: *required,
                        min: *min_length,
                        input,
                    });
                }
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
        for b in &blocks {
            match b {
                v0::ComponentBlock::Field {
                    label, component, ..
                } => add(label.clone(), component, &mut fields, cx),
                v0::ComponentBlock::ActionRow { components } => {
                    for c in components {
                        add(String::new(), c, &mut fields, cx);
                    }
                }
                v0::ComponentBlock::Text { content } => fields.push(Field::Words(content.clone())),
                _ => {}
            }
        }
        let title: String = s(&form, "title").chars().take(45).collect();
        Self {
            state,
            server,
            form_id: s(&form, "_id").to_owned(),
            title,
            fields,
            picked,
            checked,
            error: None,
            busy: false,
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
                    let n = match f {
                        Field::Text { input, .. } => input.read(cx).value().trim().chars().count(),
                        Field::Area { input, .. } => input.read(cx).value().trim().chars().count(),
                        _ => 0,
                    };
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
        if self.busy {
            return;
        }
        if let Some(p) = self.problem(cx) {
            self.error = Some(p);
            cx.notify();
            return;
        }
        let answers: Vec<Value> = self
            .fields
            .iter()
            .filter_map(|f| match f {
                Field::Text { id, input, .. } => Some(json!({ "custom_id": id, "value": input.read(cx).value().to_string() })),
                Field::Area { id, input, .. } => Some(json!({ "custom_id": id, "value": input.read(cx).value().to_string() })),
                Field::Choice { id, .. } => {
                    Some(json!({ "custom_id": id, "values": self.picked.get(id).map(|s| s.iter().cloned().collect::<Vec<_>>()).unwrap_or_default() }))
                }
                Field::Check { id, .. } => Some(json!({ "custom_id": id, "checked": self.checked.contains(id) })),
                _ => None,
            })
            .collect();
        self.busy = true;
        self.error = None;
        cx.notify();
        let path = format!(
            "/servers/{}/member_applications/forms/{}/apply",
            seg(&self.server),
            seg(&self.form_id)
        );
        let body = json!({ "answers": answers });
        crate::ui::modals::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.post::<Value>(&path, &body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        window.push_notification(
                            gpui_component::notification::Notification::new()
                                .message(t("Your application was sent. You'll get a message when it's decided.").into_owned()),
                            cx,
                        );
                        frame::close(window, cx);
                    }
                    // the window shows the server's refusal as it is
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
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

impl Render for ApplyForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let mut body = v_flex().gap(px(16.));
        let p = crate::ui::colors(cx);
        let legend = |l: &str| {
            kit::start(div())
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_secondary())
                .child(l.to_owned())
        };
        for (i, f) in self.fields.iter().enumerate() {
            body = match f {
                Field::Text { label, input, .. } => body.child(
                    crate::ui::modals::kit::field(
                        SharedString::from(format!("apply-field-{i}")),
                        input,
                    )
                    .label(label.clone())
                    .render(window, cx),
                ),
                Field::Area {
                    label, input, max, ..
                } => body.child(super::area(
                    SharedString::from(format!("apply-area-{i}")),
                    input,
                    Some(label.clone()),
                    *max,
                    window,
                    cx,
                )),
                Field::Words(content) => {
                    let s_ = self.state.read(cx);
                    let ctx = crate::ui::markdown::Ctx {
                        store: &s_.store,
                        server: Some(&self.server),
                        p: &p,
                        key: &format!("apply-words-{i}"),
                    };
                    body.child(
                        div()
                            .text_size(px(14.))
                            .text_color(tok::fg_primary())
                            .child(crate::ui::markdown::render(
                                &ctx,
                                &zrzur_markdown::parse(content),
                            )),
                    )
                }
                Field::Unsupported { label } => body.child(
                    v_flex().gap(px(4.)).child(legend(label)).child(
                        div()
                            .text_size(px(13.))
                            .text_color(tok::fg_muted())
                            .child(t("Choose a file").into_owned()),
                    ),
                ),
                Field::Check { id, label } => {
                    let on = self.checked.contains(id);
                    let (w, id2) = (weak.clone(), id.clone());
                    body.child(
                        hrow()
                            .id(SharedString::from(format!("apply-check-{i}")))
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
                                div()
                                    .size(px(18.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(if on {
                                        tok::accent()
                                    } else {
                                        tok::border_strong()
                                    })
                                    .bg(if on { tok::accent() } else { tok::bg_raised() })
                                    .when(on, |d| {
                                        d.child(
                                            Icon::new(L::Check)
                                                .size(px(16.))
                                                .text_color(gpui::white()),
                                        )
                                    }),
                            )
                            .child(
                                kit::auto_dir(label)
                                    .text_size(px(14.))
                                    .text_color(tok::fg_primary()),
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
                                hrow()
                                    .id(SharedString::from(format!("apply-option-{i}-{}", o.value)))
                                    .items_center()
                                    .gap(px(8.))
                                    .px(px(10.))
                                    .py(px(6.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tok::nav_hover()))
                                    .when(on, |d| d.bg(tok::accent().opacity(0.16)))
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
                                                tok::accent()
                                            } else {
                                                tok::border_strong()
                                            })
                                            .bg(if on { tok::accent() } else { tok::bg_raised() }),
                                    )
                                    .child(
                                        v_flex()
                                            .min_w_0()
                                            .child(
                                                kit::auto_dir(&o.label)
                                                    .text_size(px(14.))
                                                    .text_color(tok::fg_primary()),
                                            )
                                            .children(o.description.clone().map(|d| {
                                                kit::auto_dir(&d)
                                                    .text_size(px(12.))
                                                    .text_color(tok::fg_muted())
                                            })),
                                    )
                            }))),
                    )
                }
            };
        }
        let w = weak.clone();
        Frame::new("apply-form")
            .title(self.title.clone())
            .error(self.error.clone())
            .disabled(self.busy)
            .action(Action::new(t("Cancel").into_owned()))
            .action(
                Action::new(t("Submit").into_owned())
                    .variant(ActionVariant::Primary)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        w.update(cx, |this, cx| this.submit(window, cx)).ok();
                    }),
            )
            .child(body)
    }
}

// ------------------------------------------------------------ the menu

/// `ApplicationMenuItems`: the server menu's Applications row, a submenu
/// with Apply (when a form is open), the review page (for reviewers) and
/// the person's own applications; the row carries the number waiting.
/// Nothing while applications are off, or with nothing to do in it.
pub fn menu_entries(state: &Entity<AppState>, server: &str, cx: &mut App) -> Vec<Entry> {
    if !applications_on(state.read(cx), server) {
        return vec![];
    }
    let Some(list) = server_forms(state, server, false, cx) else {
        return vec![];
    };
    let reviewer = list.reviewer();
    let open = !list.open().is_empty();
    if !(reviewer || open) {
        return vec![];
    }
    let waiting = if reviewer {
        pending_count(state, server, cx).unwrap_or(0)
    } else {
        0
    };
    let icon = |name: L| {
        Glyph::Any(Rc::new(move |color, _, _| {
            Icon::new(name)
                .size(px(20.))
                .text_color(color)
                .into_any_element()
        }))
    };
    let mut sub = vec![];
    if open {
        let (st, sv) = (state.clone(), server.to_owned());
        sub.push(
            Item::new(
                "applications-apply",
                t_ctx("server applications", "Apply").into_owned(),
            )
            .glyph(icon(L::Pencil))
            .on(move |w, cx| apply(&st, &sv, None, None, w, cx))
            .into(),
        );
    }
    if reviewer {
        let (st, sv) = (state.clone(), server.to_owned());
        sub.push(
            Item::new("applications-review", t("Review applications").into_owned())
                .glyph(icon(L::Inbox))
                .on(move |_, cx| {
                    let route = Route::ServerApplications {
                        server: sv.clone(),
                        application: None,
                    };
                    st.update(cx, |s, cx| s.navigate(route, cx));
                })
                .into(),
        );
    }
    let st = state.clone();
    sub.push(
        Item::new(
            "applications-mine",
            t_ctx("server applications", "My applications").into_owned(),
        )
        .glyph(icon(L::Clock))
        .on(move |w, cx| {
            crate::ui::modals::bots::open_my_applications(w, cx, &st);
        })
        .into(),
    );
    let mut row = Item::new(
        "applications-menu",
        t_ctx("server applications", "Applications").into_owned(),
    )
    .glyph(icon(L::FileUser));
    if waiting > 0 {
        row.action = Some(Glyph::Any(Rc::new(move |_, _, _| {
            kit::list_count(waiting).into_any_element()
        })));
    }
    vec![Entry::Sub(row, sub), Entry::Divider]
}

/// `applications-pending` text for a screen reader or a tooltip.
pub fn waiting_label(n: usize) -> String {
    crate::ui::tf(
        "{0, plural, one {# application waiting} other {# applications waiting}}",
        &[(n as i64).into()],
    )
}
