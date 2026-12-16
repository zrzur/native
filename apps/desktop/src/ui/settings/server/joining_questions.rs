//! Welcome questions, ported from the web's `roles/RoleQuestions.tsx` and
//! `LobbyRoleQuestionsEditor.tsx`: roles by interest, the questions new
//! members see when they first open the server. Saved in the lobby
//! (`lobby.onboarding`); the rest of the lobby stays as it is.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args};

use super::super::layout::{
    self, SaveBar, bits, box_bg, error_text, field, have, is_owner, my_ranking,
};
use super::edit_server;
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::settings::parts::{self, hrow, text};

/// Only ordinary member permissions may be offered (`PUBLIC_ROLE_BITS`).
const PUBLIC_ROLE_BITS: [u32; 14] = [10, 12, 20, 21, 22, 25, 26, 27, 29, 30, 31, 32, 36, 41];
const MAX_QUESTIONS: usize = 5;
const MAX_ANSWERS: usize = 8;

fn public_mask() -> u64 {
    PUBLIC_ROLE_BITS.iter().fold(0u64, |m, b| m | (1u64 << b))
}

/// A new id for a question or an answer (the web's `ulid()`): the time
/// and some noise in Crockford base 32, 26 characters.
fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let ms = now.as_millis() as u64;
    let mut seed =
        (now.as_nanos() as u64) ^ COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
    let mut out = String::with_capacity(26);
    for i in (0..10).rev() {
        out.push(ALPHABET[((ms >> (i * 5)) & 31) as usize] as char);
    }
    for _ in 0..16 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        out.push(ALPHABET[(seed & 31) as usize] as char);
    }
    out
}

struct Answer {
    id: String,
    label: Entity<InputState>,
    role: String,
}

struct Question {
    id: String,
    question: Entity<InputState>,
    description: Entity<InputState>,
    answers: Vec<Answer>,
}

pub struct RoleQuestions {
    state: Entity<AppState>,
    server: String,
    questions: Vec<Question>,
    saving: bool,
    error: Option<String>,
    show_errors: bool,
    /// What was saved last: the draft compares with it until the server's
    /// own lobby comes back.
    saved: Option<Value>,
}

impl RoleQuestions {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // debug: `questions-add`, `questions-answer <question no.> <role id>`,
        // `questions-text <question no.> <text>`, `questions-save`, `questions-reset`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let mut parts = cmd.arg.trim().splitn(2, ' ');
                    let n = parts
                        .next()
                        .and_then(|n| n.parse::<usize>().ok())
                        .unwrap_or(1)
                        .saturating_sub(1);
                    let rest = parts.next().unwrap_or_default().to_owned();
                    match cmd.name.as_str() {
                        "questions-add" => this.add_question(window, cx),
                        "questions-text" => {
                            if let Some(q) = this.questions.get(n) {
                                let input = q.question.clone();
                                input.update(cx, |i, cx| i.set_value(rest, window, cx));
                            }
                        }
                        "questions-answer" => {
                            if let Some(q) = this.questions.get_mut(n)
                                && let Some(a) = q.answers.last_mut()
                            {
                                a.role = rest;
                                let label = a.label.clone();
                                if label.read(cx).value().is_empty() {
                                    label.update(cx, |i, cx| {
                                        i.set_value(t("Gaming").into_owned(), window, cx)
                                    });
                                }
                                cx.notify();
                            }
                        }
                        "questions-save" => this.save(cx),
                        "questions-reset" => this.reset(window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            state,
            server,
            questions: vec![],
            saving: false,
            error: None,
            show_errors: false,
            saved: None,
        };
        this.reset(window, cx);
        this
    }

    /// `props.server.lobby?.onboarding ?? []` as the API stores it.
    fn stored(&self, cx: &gpui::App) -> Value {
        if let Some(v) = &self.saved {
            return v.clone();
        }
        let s = self.state.read(cx);
        let list = s
            .store
            .servers
            .get(&self.server)
            .and_then(|sv| sv.lobby.as_ref())
            .map(|l| serde_json::to_value(&l.onboarding).unwrap_or(json!([])));
        list.unwrap_or(json!([]))
    }

    fn input(
        window: &mut Window,
        cx: &mut Context<Self>,
        value: &str,
        placeholder: String,
    ) -> Entity<InputState> {
        let v = value.to_owned();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(placeholder)
                .default_value(v)
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input
    }

    fn answer(
        window: &mut Window,
        cx: &mut Context<Self>,
        id: String,
        label: &str,
        role: String,
    ) -> Answer {
        Answer {
            id,
            label: Self::input(window, cx, label, t("Gaming").into_owned()),
            role,
        }
    }

    fn question_of(window: &mut Window, cx: &mut Context<Self>, v: &Value) -> Question {
        let s = |k: &str| {
            v.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let answers = v
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|o| {
                let g = |k: &str| {
                    o.get(k)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                };
                Self::answer(window, cx, g("id"), &g("label"), g("role"))
            })
            .collect();
        Question {
            id: s("id"),
            question: Self::input(
                window,
                cx,
                &s("question"),
                t("What brings you here?").into_owned(),
            ),
            description: Self::input(
                window,
                cx,
                &s("description"),
                t("Optional: one line under the question.").into_owned(),
            ),
            answers,
        }
    }

    /// The draft as the API stores it (trimmed, `description` left out when empty).
    fn draft(&self, cx: &gpui::App) -> Value {
        Value::Array(
            self.questions
                .iter()
                .map(|q| {
                    let mut v = json!({
                        "id": q.id,
                        "question": q.question.read(cx).value().trim(),
                        "options": q.answers.iter().map(|a| json!({ "id": a.id, "label": a.label.read(cx).value().trim(), "role": a.role })).collect::<Vec<_>>(),
                    });
                    let d = q.description.read(cx).value().trim().to_owned();
                    if !d.is_empty() {
                        v["description"] = json!(d);
                    }
                    v
                })
                .collect(),
        )
    }

    /// Equal as saved: the server sends `null` where the draft has nothing.
    fn dirty(&self, cx: &gpui::App) -> bool {
        fn flat(v: &Value) -> Value {
            match v {
                Value::Object(m) => Value::Object(
                    m.iter()
                        .filter(|(_, x)| !x.is_null())
                        .map(|(k, x)| (k.clone(), flat(x)))
                        .collect(),
                ),
                Value::Array(a) => Value::Array(a.iter().map(flat).collect()),
                x => x.clone(),
            }
        }
        flat(&self.draft(cx)) != flat(&self.stored(cx))
    }

    fn role_exists(&self, role: &str, cx: &gpui::App) -> bool {
        self.state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .is_some_and(|sv| sv.roles.contains_key(role))
    }

    fn invalid(&self, cx: &gpui::App) -> bool {
        self.questions.iter().any(|q| {
            q.question.read(cx).value().trim().is_empty()
                || q.answers.is_empty()
                || q.answers.iter().any(|a| {
                    a.label.read(cx).value().trim().is_empty()
                        || a.role.is_empty()
                        || !self.role_exists(&a.role, cx)
                })
        })
    }

    /// Roles an answer may give (`eligible()`): not managed, only ordinary
    /// member permissions, and below your own best role.
    fn eligible(&self, cx: &gpui::App) -> Vec<(String, String, Option<String>)> {
        let s = self.state.read(cx);
        let Some(sv) = s.store.servers.get(&self.server) else {
            return vec![];
        };
        let owner = is_owner(s, &self.server);
        let rank = my_ranking(s, &self.server);
        let mask = public_mask();
        let mut all: Vec<_> = sv
            .roles
            .iter()
            .filter(|(_, r)| {
                r.owner.is_none()
                    && (r.permissions.a as u64) & !mask == 0
                    && (owner || r.rank > rank)
            })
            .map(|(id, r)| (id.clone(), r.name.clone(), r.colour.clone(), r.rank))
            .collect();
        all.sort_by(|a, b| a.3.cmp(&b.3).then(a.0.cmp(&b.0)));
        all.into_iter().map(|r| (r.0, r.1, r.2)).collect()
    }

    fn add_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.questions.len() >= MAX_QUESTIONS {
            return;
        }
        let answer = Self::answer(window, cx, new_id(), "", String::new());
        let q = Question {
            id: new_id(),
            question: Self::input(window, cx, "", t("What brings you here?").into_owned()),
            description: Self::input(
                window,
                cx,
                "",
                t("Optional: one line under the question.").into_owned(),
            ),
            answers: vec![answer],
        };
        self.questions.push(q);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving || !self.dirty(cx) {
            return;
        }
        if self.invalid(cx) {
            self.show_errors = true;
            self.error = Some(
                t("Complete every role question and choose a role for each answer.").into_owned(),
            );
            cx.notify();
            return;
        }
        let onboarding = self.draft(cx);
        let s = self.state.read(cx);
        let lobby = s
            .store
            .servers
            .get(&self.server)
            .and_then(|sv| sv.lobby.as_ref());
        let enabled = lobby.is_some_and(|l| l.enabled);
        let mut body = lobby
            .and_then(|l| serde_json::to_value(l).ok())
            .unwrap_or(json!({}));
        body["enabled"] = json!(enabled);
        body["onboarding"] = onboarding.clone();
        self.saving = true;
        self.error = None;
        cx.notify();
        edit_server(
            &self.state,
            cx,
            &self.server.clone(),
            json!({ "lobby": body }),
            move |this: &mut Self, r, cx| {
                this.saving = false;
                match r {
                    Ok(()) => {
                        this.saved = Some(onboarding);
                        this.show_errors = false;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.saved = None;
        let stored = self.stored(cx);
        self.questions = stored
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|q| Self::question_of(window, cx, q))
            .collect();
        self.show_errors = false;
        self.error = None;
        cx.notify();
    }

    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Vec<Question>)) {
        f(&mut self.questions);
        cx.notify();
    }
}

/// `Tools` button: 36×36, radius 8, muted; hover lifts it.
fn tool(
    p: &crate::theme::Palette,
    id: String,
    icon: L,
    enabled: bool,
    danger: bool,
) -> gpui::Stateful<gpui::Div> {
    let hover = p.hover;
    let fg = p.fg_primary;
    let red = p.danger;
    div()
        .id(SharedString::from(id))
        .size(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .text_color(p.fg_muted)
        .when(!enabled, |d| d.opacity(0.35))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |d| d.bg(hover).text_color(if danger { red } else { fg }))
        })
        .child(Icon::new(icon).size(px(18.)))
}

impl Render for RoleQuestions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        let editable = have(self.state.read(cx), &self.server, bits::ASSIGN_ROLES);
        let eligible = self.eligible(cx);
        let count = self.questions.len();
        let show_errors = self.show_errors;

        let note = |icon: L, s: String, colour| {
            hrow()
                .w_full()
                .items_start()
                .gap(px(8.))
                .child(
                    Icon::new(icon)
                        .size(px(16.))
                        .text_color(colour)
                        .mt(px(2.))
                        .flex_none(),
                )
                .child(layout::start(
                    text(s, 13., 20., FontWeight::NORMAL, colour).flex_1(),
                ))
        };
        let mut builder = v_flex().w_full().p(px(16.)).gap(px(16.)).child(note(
            L::Info,
            t("Only ordinary member roles can be offered: no managed roles and none with moderation or admin permissions.").into_owned(),
            p.fg_muted,
        ));
        if !editable {
            builder = builder.child(note(
                L::TriangleAlert,
                t("You need Assign Roles permission to change these questions.").into_owned(),
                p.warning,
            ));
        }

        let mut fieldset = v_flex().w_full().gap(px(16.));
        for (qi, q) in self.questions.iter().enumerate() {
            let missing_q = show_errors && q.question.read(cx).value().trim().is_empty();
            let (pu, pd, pr) = (page.clone(), page.clone(), page.clone());
            let head = hrow()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(text(
                    t_args("Question {0}", &[("0", (qi + 1).into())]),
                    14.,
                    20.,
                    FontWeight::BOLD,
                    p.fg_primary,
                ))
                .child(
                    hrow()
                        .gap(px(4.))
                        .child(
                            tool(&p, format!("q-up-{qi}"), L::ChevronUp, qi > 0, false).when(
                                qi > 0,
                                |d| {
                                    d.on_click(move |_, _, cx| {
                                        pu.update(cx, |this, cx| {
                                            this.edit(cx, |l| l.swap(qi, qi - 1))
                                        })
                                    })
                                },
                            ),
                        )
                        .child(
                            tool(
                                &p,
                                format!("q-down-{qi}"),
                                L::ChevronDown,
                                qi + 1 < count,
                                false,
                            )
                            .when(qi + 1 < count, |d| {
                                d.on_click(move |_, _, cx| {
                                    pd.update(cx, |this, cx| this.edit(cx, |l| l.swap(qi, qi + 1)))
                                })
                            }),
                        )
                        .child(
                            tool(&p, format!("q-remove-{qi}"), L::Trash, true, true).on_click(
                                move |_, _, cx| {
                                    pr.update(cx, |this, cx| {
                                        this.edit(cx, |l| {
                                            l.remove(qi);
                                        })
                                    })
                                },
                            ),
                        ),
                );
            let mut card = v_flex()
                .w_full()
                .p(px(16.))
                .gap(px(16.))
                .rounded(px(crate::ui::kit::shape::card()))
                .border_1()
                .border_color(parts::card_border())
                .bg(box_bg())
                .child(head)
                .child(field(
                    &p,
                    SharedString::from(format!("q-text-{qi}")),
                    Some(t("Question").into_owned().into()),
                    &q.question,
                    None,
                    window,
                    cx,
                ))
                .when(missing_q, |d| {
                    d.child(error_text(&p, t("Write the question.").into_owned()))
                })
                .child(field(
                    &p,
                    SharedString::from(format!("q-desc-{qi}")),
                    Some(t("Description").into_owned().into()),
                    &q.description,
                    None,
                    window,
                    cx,
                ));

            // answers: label | role | tools (116)
            let mut answers = v_flex().w_full().gap(px(8.)).child(
                hrow()
                    .w_full()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(text(
                        t("Answers").into_owned(),
                        12.,
                        16.,
                        FontWeight::BOLD,
                        p.fg_secondary,
                    )))
                    .child(div().flex_1().min_w_0().child(text(
                        t("Role it gives").into_owned(),
                        12.,
                        16.,
                        FontWeight::BOLD,
                        p.fg_secondary,
                    )))
                    .child(div().w(px(116.)).flex_none()),
            );
            let n = q.answers.len();
            for (oi, a) in q.answers.iter().enumerate() {
                let missing_label = show_errors && a.label.read(cx).value().trim().is_empty();
                let missing_role = show_errors && !self.role_exists(&a.role, cx);
                let err = if missing_label {
                    Some(t("Write the answer.").into_owned())
                } else if missing_role {
                    Some(t("Choose the role this answer gives.").into_owned())
                } else {
                    None
                };
                // a role that is gone (or not eligible) stays visible, unavailable
                let shown = if a.role.is_empty() {
                    t("Choose a role").into_owned()
                } else {
                    eligible
                        .iter()
                        .find(|r| r.0 == a.role)
                        .map(|r| r.1.clone())
                        .unwrap_or_else(|| t("Role unavailable").into_owned())
                };
                let menu_roles = eligible.clone();
                let current = a.role.clone();
                let ps = page.clone();
                let select = parts::select(
                    &p,
                    SharedString::from(format!("q-role-{qi}-{oi}")),
                    shown,
                    220.,
                    move |mut menu, _, _| {
                        let p0 = ps.clone();
                        menu = menu.item(
                            SelectItem::new(t("Choose a role").into_owned())
                                .checked(current.is_empty())
                                .on_click(move |_, _, cx| {
                                    p0.update(cx, |this, cx| {
                                        this.edit(cx, |l| l[qi].answers[oi].role.clear())
                                    })
                                }),
                        );
                        if !current.is_empty() && !menu_roles.iter().any(|r| r.0 == current) {
                            menu = menu.item(
                                SelectItem::new(t("Role unavailable").into_owned())
                                    .checked(true)
                                    .disabled(true),
                            );
                        }
                        for (id, name, _) in menu_roles.clone() {
                            let ps = ps.clone();
                            let checked = id == current;
                            menu = menu.item(SelectItem::new(name).checked(checked).on_click(
                                move |_, _, cx| {
                                    ps.update(cx, |this, cx| {
                                        this.edit(cx, |l| l[qi].answers[oi].role = id.clone())
                                    })
                                },
                            ));
                        }
                        menu
                    },
                );
                let (pu, pd, px_) = (page.clone(), page.clone(), page.clone());
                answers =
                    answers.child(
                        v_flex()
                            .w_full()
                            .gap(px(4.))
                            .child(
                                hrow()
                                    .w_full()
                                    .gap(px(12.))
                                    .items_center()
                                    .child(div().flex_1().min_w_0().child(field(
                                        &p,
                                        SharedString::from(format!("q-answer-{qi}-{oi}")),
                                        None,
                                        &a.label,
                                        None,
                                        window,
                                        cx,
                                    )))
                                    .child(div().flex_1().min_w_0().child(select))
                                    .child(
                                        hrow()
                                            .w(px(116.))
                                            .flex_none()
                                            .gap(px(4.))
                                            .child(
                                                tool(
                                                    &p,
                                                    format!("a-up-{qi}-{oi}"),
                                                    L::ChevronUp,
                                                    oi > 0,
                                                    false,
                                                )
                                                .when(oi > 0, |d| {
                                                    d.on_click(move |_, _, cx| {
                                                        pu.update(cx, |this, cx| {
                                                            this.edit(cx, |l| {
                                                                l[qi].answers.swap(oi, oi - 1)
                                                            })
                                                        })
                                                    })
                                                }),
                                            )
                                            .child(
                                                tool(
                                                    &p,
                                                    format!("a-down-{qi}-{oi}"),
                                                    L::ChevronDown,
                                                    oi + 1 < n,
                                                    false,
                                                )
                                                .when(oi + 1 < n, |d| {
                                                    d.on_click(move |_, _, cx| {
                                                        pd.update(cx, |this, cx| {
                                                            this.edit(cx, |l| {
                                                                l[qi].answers.swap(oi, oi + 1)
                                                            })
                                                        })
                                                    })
                                                }),
                                            )
                                            .child(
                                                tool(
                                                    &p,
                                                    format!("a-remove-{qi}-{oi}"),
                                                    L::X,
                                                    n > 1,
                                                    true,
                                                )
                                                .when(n > 1, |d| {
                                                    d.on_click(move |_, _, cx| {
                                                        px_.update(cx, |this, cx| {
                                                            this.edit(cx, |l| {
                                                                l[qi].answers.remove(oi);
                                                            })
                                                        })
                                                    })
                                                }),
                                            ),
                                    ),
                            )
                            .when_some(err, |d, e| d.child(error_text(&p, e))),
                    );
            }
            if n < MAX_ANSWERS {
                let pa = page.clone();
                let accent = p.accent_text;
                let wash = p.accent.opacity(0.10);
                answers = answers.child(
                    hrow()
                        .id(SharedString::from(format!("a-add-{qi}")))
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .min_h(px(36.))
                        .pl(px(8.))
                        .pr(px(12.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .text_color(accent)
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(move |d| d.bg(wash))
                        .on_click(move |_, w, cx| {
                            pa.update(cx, |this, cx| {
                                let a = Self::answer(w, cx, new_id(), "", String::new());
                                this.questions[qi].answers.push(a);
                                cx.notify();
                            })
                        })
                        .child(Icon::new(L::Plus).size(px(16.)))
                        .child(t("Add an answer").into_owned()),
                );
            }
            card = card.child(answers);
            fieldset = fieldset.child(card);
        }
        if count < MAX_QUESTIONS {
            let pa = page.clone();
            let hover_bg = p.accent.opacity(0.06);
            let hover_border = p.accent.opacity(0.45);
            fieldset = fieldset.child(
                hrow()
                    .id("q-add")
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .p(px(16.))
                    .min_h(px(64.))
                    .rounded(px(12.))
                    .border_1()
                    .border_dashed()
                    .border_color(p.fg_primary.opacity(0.22))
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover_bg).border_color(hover_border))
                    .on_click(move |_, w, cx| pa.update(cx, |this, cx| this.add_question(w, cx)))
                    .child(Icon::new(L::CirclePlus).size(px(20.)).text_color(p.accent))
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(layout::start(text(
                                t("Add a role question").into_owned(),
                                14.,
                                20.,
                                FontWeight::SEMIBOLD,
                                p.fg_primary,
                            )))
                            .child(layout::start(text(
                                t("Up to five questions with up to eight answers each.")
                                    .into_owned(),
                                13.,
                                18.,
                                FontWeight::NORMAL,
                                p.fg_muted,
                            ))),
                    ),
            );
        }
        let fieldset = div()
            .relative()
            .w_full()
            .child(fieldset)
            .when(!editable, |d| {
                d.opacity(0.65).child(
                    div()
                        .id("q-inert")
                        .absolute()
                        .size_full()
                        .top_0()
                        .left_0()
                        .occlude(),
                )
            });
        builder = builder.child(fieldset);

        let section = parts::section(t("Roles by interest").into_owned())
            .description(t("Asked once, when a new member first opens the server.").into_owned())
            .child(builder);

        let (pr, ps) = (page.clone(), page.clone());
        let bar = SaveBar::new(self.dirty(cx))
            .saving(self.saving)
            .error(self.error.clone())
            .render(
                &p,
                "questions",
                move |w, cx| pr.update(cx, |this, cx| this.reset(w, cx)),
                move |_, cx| ps.update(cx, |this, cx| this.save(cx)),
            );
        v_flex()
            .w_full()
            .gap(px(32.))
            .child(section.render(&p))
            .children(bar)
    }
}
