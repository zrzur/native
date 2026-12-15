//! `ApplicationDetail.tsx` and `AnswerFiles.tsx`: one application as a
//! reviewer sees it. The applicant across the top; below it the answers and
//! the private notes, and beside them the decision and the votes.

use std::sync::Arc;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, Image, ImageFormat, InteractiveElement,
    IntoElement, ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, WeakEntity, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self, Variant};
use super::{
    AppsStore, Page, View, date, days, days_since, isolate, person_avatar, person_name, s, sent_at,
    stamp_ms, status_chip, store, tally, ulid_time,
};
use crate::state::AppState;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

/// `MAX_NOTE`, `MAX_REASON`
const MAX_NOTE: usize = 500;
const MAX_REASON: usize = 500;
/// `TOP_LEVEL` of `serverPerks.ts`
const TOP_LEVEL: i64 = 3;

/// Pictures shown as they are (no SVG: it is saved instead)
const PICTURE_TYPES: [&str; 5] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/avif",
];

// ------------------------------------------------------------- perks

/// `serverPerks` (the part the detail needs): `GET /servers/:id/perks`, once.
fn perks(state: &Entity<AppState>, server: &str, cx: &mut gpui::App) -> Option<Value> {
    let st = store(cx);
    if !st.read(cx).asked_perks.contains(server) {
        st.update(cx, |s: &mut AppsStore, _| {
            s.asked_perks.insert(server.to_owned());
        });
        let sv = server.to_owned();
        let st2 = st.clone();
        super::spawn_get(
            state,
            {
                let id = server.to_owned();
                move |api| async move { api.server_perks::<Value>(&id).await }
            },
            cx,
            move |r, cx| {
                st2.update(cx, |s, cx| {
                    match r {
                        Ok(v) => {
                            s.perks.insert(sv, v);
                        }
                        Err(_) => {
                            s.asked_perks.remove(&sv);
                        }
                    }
                    cx.notify();
                });
            },
        );
    }
    st.read(cx).perks.get(server).cloned()
}

/// `perkLocked(perks, key)`
fn perk_locked(perks: &Option<Value>, key: &str) -> bool {
    let Some(p) = perks else { return false };
    let limits = p.get("limits").filter(|l| l.is_object()).unwrap_or(p);
    match limits.get(key) {
        Some(Value::Bool(false)) => true,
        Some(Value::Number(n)) => n.as_f64() == Some(0.),
        _ => false,
    }
}

/// `belowTop(perks)`
pub fn below_top(perks: &Option<Value>) -> bool {
    perks
        .as_ref()
        .and_then(|p| p.get("level"))
        .and_then(Value::as_i64)
        .unwrap_or(TOP_LEVEL)
        < TOP_LEVEL
}

// ------------------------------------------------------------- parts

/// `Box`: the page's box surface, padding 16, gap 12.
fn box_() -> gpui::Div {
    v_flex()
        .w_full()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
}

/// `BoxTitle`: a small tinted icon and the 15/650 heading.
fn box_title(icon: L, text: String) -> gpui::Div {
    hrow()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .flex_none()
                .size(px(26.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .bg(tok::rgba(240, 241, 248, 0.07))
                .child(
                    Icon::new(icon)
                        .size(px(16.))
                        .text_color(tok::fg_secondary()),
                ),
        )
        .child(
            div()
                .text_size(px(15.))
                .line_height(px(22.))
                .font_weight(FontWeight(650.))
                .text_color(tok::fg_primary())
                .child(text),
        )
}

/// `Muted`
fn muted(text: impl Into<SharedString>) -> gpui::Div {
    kit::start(div())
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_secondary())
        .child(crate::ui::dir_text::says(text.into()))
}

/// One fact of the hero (`Facts`: dt above dd).
fn fact(label: String, value: String) -> gpui::Div {
    v_flex()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_muted())
                .child(label),
        )
        .child(
            kit::start(div())
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(tok::fg_primary())
                .child(value),
        )
}

/// `ApplicationDetail`
pub fn render(
    page: &mut Page,
    server: &str,
    view: &View,
    form: Option<&Value>,
    window: &mut Window,
    cx: &mut Context<Page>,
) -> AnyElement {
    let p = crate::ui::colors(cx);
    let state = page.state().clone();
    let application = &view.application;
    let id = s(application, "_id").to_owned();
    let user = s(application, "user").to_owned();
    let pending = s(application, "status") == "Pending";
    let perks = perks(&state, server, cx);
    let votes_locked = perk_locked(&perks, "application_votes");
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    let weak = cx.entity().downgrade();

    // the applicant
    let name = {
        let member_nick = view
            .member
            .as_ref()
            .map(|m| s(m, "nickname").to_owned())
            .filter(|n| !n.is_empty());
        let user_name = view
            .user
            .as_ref()
            .map(|u| {
                if s(u, "display_name").is_empty() {
                    s(u, "username")
                } else {
                    s(u, "display_name")
                }
                .to_owned()
            })
            .filter(|n| !n.is_empty());
        member_nick
            .or(user_name)
            .unwrap_or_else(|| page.name_of(server, &user, cx))
    };
    let name = if name.is_empty() {
        t("Someone").into_owned()
    } else {
        name
    };
    let account_days = days_since(ulid_time(&user));
    let member_days = days_since(stamp_ms(
        view.member.as_ref().and_then(|m| m.get("joined_at")),
    ));
    let role_ids: Vec<String> = view
        .member
        .as_ref()
        .and_then(|m| m.get("roles"))
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let (roles, role_names_of) = {
        let s_ = state.read(cx);
        let sv = s_.store.servers.get(server);
        let mut roles: Vec<(i64, String, Option<String>)> = role_ids
            .iter()
            .filter_map(|r| sv.and_then(|sv| sv.roles.get(r)))
            .map(|r| (r.rank, r.name.clone(), r.colour.clone()))
            .collect();
        roles.sort_by_key(|r| r.0);
        let give: Vec<String> = form
            .and_then(|f| f.get("roles_on_accept"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|r| sv.and_then(|sv| sv.roles.get(r)).map(|r| r.name.clone()))
            .collect();
        (roles, give.join(", "))
    };

    let avatar =
        crate::ui::avatar::avatar(person_avatar(state.read(cx), server, &user), 56., &p, None);
    let mut facts = hrow().flex_wrap().gap(px(24.)).child(fact(
        t_ctx("application sent", "Sent").into_owned(),
        isolate(&date(sent_at(application), true)),
    ));
    if let Some(d) = account_days {
        facts = facts.child(fact(
            t_ctx("application facts", "Account age").into_owned(),
            days(d),
        ));
    }
    facts = facts.child(fact(
        t_ctx("application facts", "In this server").into_owned(),
        member_days
            .map(days)
            .unwrap_or_else(|| t("Not a member of this server any more").into_owned()),
    ));
    let roles_el = (!roles.is_empty()).then(|| {
        hrow()
            .flex_wrap()
            .gap(px(6.))
            .children(roles.iter().map(|(_, n, c)| {
                let dot = c
                    .as_deref()
                    .and_then(crate::ui::chat::css_colour)
                    .unwrap_or_else(tok::fg_muted);
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .h(px(24.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .bg(tok::rgba(240, 241, 248, 0.07))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tok::fg_primary())
                    .child(div().size(px(10.)).rounded_full().bg(dot))
                    .child(n.clone())
            }))
    });
    let hero = box_()
        .child(
            hrow()
                .items_center()
                .gap(px(14.))
                .child(avatar)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            kit::auto_dir(&name)
                                .text_size(px(18.))
                                .font_weight(FontWeight(650.))
                                .text_color(tok::fg_primary())
                                .truncate(),
                        )
                        .when(!s(application, "title").is_empty(), |d| {
                            d.child(
                                kit::auto_dir(s(application, "title"))
                                    .text_size(px(13.))
                                    .text_color(tok::fg_secondary()),
                            )
                        }),
                )
                .child(status_chip(s(application, "status"))),
        )
        .child(facts)
        .children(roles_el);

    // the decision
    let decision = {
        let mut b = box_().child(box_title(L::Gavel, t("Decision").into_owned()));
        if pending {
            if !role_names_of.is_empty() {
                b = b.child(muted(crate::ui::tf(
                    "Accepting gives: {0}",
                    &[crate::ui::arg(role_names_of.clone())],
                )));
            }
            let (w1, w2) = (weak.clone(), weak.clone());
            let busy = page.busy;
            b = b.child(
                hrow()
                    .gap(px(8.))
                    .child(
                        parts::icon_button(
                            &p,
                            "application-accept",
                            L::Check,
                            t("Accept").into_owned(),
                            Variant::Filled,
                        )
                        .when(!busy, |d| {
                            d.on_click(move |_, window, cx| {
                                DecideDialog::open(w1.clone(), true, window, cx)
                            })
                        }),
                    )
                    .child(
                        parts::icon_button(
                            &p,
                            "application-refuse",
                            L::X,
                            t("Refuse").into_owned(),
                            Variant::Tonal,
                        )
                        .when(!busy, |d| {
                            d.on_click(move |_, window, cx| {
                                DecideDialog::open(w2.clone(), false, window, cx)
                            })
                        }),
                    ),
            );
        } else {
            let when = date(stamp_ms(application.get("decided_at")), true);
            let byline = match application
                .get("decided_by")
                .and_then(Value::as_str)
                .filter(|d| !d.is_empty())
            {
                None => {
                    if when.is_empty() {
                        String::new()
                    } else {
                        isolate(&when)
                    }
                }
                Some(decider) => {
                    let who = isolate(&person_name(state.read(cx), server, decider));
                    if when.is_empty() {
                        zrzur_i18n::t_args("By {who}", &[("who", crate::ui::arg(who))])
                    } else {
                        zrzur_i18n::t_args(
                            "By {who} · {at}",
                            &[
                                ("who", crate::ui::arg(who)),
                                ("at", crate::ui::arg(isolate(&when))),
                            ],
                        )
                    }
                }
            };
            b = b
                .child(status_chip(s(application, "status")))
                .child(muted(byline));
            let reason = s(application, "reason");
            if !reason.is_empty() {
                b = b.child(
                    kit::auto_dir(reason)
                        .pl(px(12.))
                        .border_l_2()
                        .border_color(tok::border_strong())
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(tok::fg_primary()),
                );
            }
        }
        b
    };

    // the votes
    let votes = {
        // `BoxHead`: the title, then `LevelLock` while the votes are locked
        // and the server is below the top level
        let lock = (votes_locked && below_top(&perks))
            .then(|| crate::ui::pages::perks::level_lock(&state, Some(server.to_owned()), None, None));
        let mut b = box_().child(
            hrow()
                .items_center()
                .gap(px(8.))
                .child(box_title(L::ListChecks, t("Votes").into_owned()).flex_1().min_w_0())
                .children(lock),
        );
        if votes_locked {
            b = b.child(muted(
                t("Reviewers' votes and private notes come with Level 3.").into_owned(),
            ));
        } else {
            let (yes, no) = tally(application);
            let mine = application
                .get("votes")
                .and_then(Value::as_array)
                .and_then(|l| l.iter().find(|v| s(v, "user") == me))
                .map(|v| s(v, "vote").to_owned());
            let vote_button =
                |id: &'static str, value: &'static str, icon: L, label: String, pressed: bool| {
                    let w = weak.clone();
                    let enabled = !page.busy && pending;
                    let (fg, bg, border) = match (value, pressed) {
                        ("Yes", true) => {
                            (tok::success(), tok::success().opacity(0.14), tok::success())
                        }
                        (_, true) => (tok::danger(), tok::danger().opacity(0.14), tok::danger()),
                        _ => (
                            tok::fg_primary(),
                            tok::rgba(240, 241, 248, 0.05),
                            tok::card_border(),
                        ),
                    };
                    hrow()
                        .id(id)
                        .flex_1()
                        .justify_center()
                        .items_center()
                        .gap(px(6.))
                        .h(px(36.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(border)
                        .bg(bg)
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .when(!enabled, |d| d.opacity(0.5))
                        .when(enabled, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(tok::rgba(240, 241, 248, 0.09)))
                                .on_click(move |_, _, cx| {
                                    let _ = w.update(cx, |v, cx| v.vote(value, cx));
                                })
                        })
                        .child(Icon::new(icon).size(px(18.)))
                        .child(label)
                };
            b = b.child(
                hrow()
                    .gap(px(8.))
                    .child(vote_button(
                        "application-vote-yes",
                        "Yes",
                        L::Check,
                        crate::ui::tf("Yes · {0}", &[(yes as i64).into()]),
                        mine.as_deref() == Some("Yes"),
                    ))
                    .child(vote_button(
                        "application-vote-no",
                        "No",
                        L::X,
                        crate::ui::tf("No · {0}", &[(no as i64).into()]),
                        mine.as_deref() == Some("No"),
                    )),
            );
            let list = application
                .get("votes")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !list.is_empty() {
                let line = list
                    .iter()
                    .map(|v| {
                        let voter = isolate(&person_name(state.read(cx), server, s(v, "user")));
                        if s(v, "vote") == "Yes" {
                            zrzur_i18n::t_args("{voter}: yes", &[("voter", crate::ui::arg(voter))])
                        } else {
                            zrzur_i18n::t_args("{voter}: no", &[("voter", crate::ui::arg(voter))])
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" · ");
                b = b.child(muted(line));
            }
        }
        b
    };

    // the answers
    let answers = {
        let mut list = v_flex().gap(px(16.));
        for (i, a) in application
            .get("answers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            let label = s(a, "label").to_owned();
            let files: Vec<Value> = a
                .get("files")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let value = s(a, "value").trim().to_owned();
            let body: AnyElement = if !files.is_empty() {
                answer_files(page, &files, &format!("{id}:{i}"), cx)
            } else if value.is_empty() {
                muted(t("No answer").into_owned()).into_any_element()
            } else {
                let s_ = state.read(cx);
                let ctx = crate::ui::markdown::Ctx {
                    store: &s_.store,
                    server: Some(server),
                    p: &p,
                    key: &format!("answer-{id}-{i}"),
                };
                crate::ui::markdown::render(&ctx, &zrzur_markdown::parse(&value))
            };
            list = list.child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        kit::auto_dir(&label)
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_secondary()),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(21.))
                            .text_color(tok::fg_primary())
                            .child(body),
                    ),
            );
        }
        box_()
            .child(box_title(L::MessageSquareText, t("Answers").into_owned()))
            .child(list)
    };

    // the private notes
    let notes = (!votes_locked).then(|| {
        let mut b = box_()
            .child(box_title(L::Lock, t("Private notes").into_owned()))
            .child(muted(
                t("Only reviewers see these. The applicant never does.").into_owned(),
            ));
        let list = application
            .get("notes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !list.is_empty() {
            let mut col = v_flex().gap(px(12.));
            for n in &list {
                let who = s(n, "user");
                let name = person_name(state.read(cx), server, who);
                let av = crate::ui::avatar::avatar(
                    person_avatar(state.read(cx), server, who),
                    28.,
                    &p,
                    None,
                );
                col = col.child(
                    hrow().items_start().gap(px(10.)).child(av).child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                hrow()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        kit::auto_dir(&name)
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(tok::fg_primary()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(tok::fg_muted())
                                            .child(date(stamp_ms(n.get("at")), true)),
                                    ),
                            )
                            .child(
                                kit::auto_dir(s(n, "text"))
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(tok::fg_primary()),
                            ),
                    ),
                );
            }
            b = b.child(col);
        }
        let typed = page.note.read(cx).value().to_string();
        let w = weak.clone();
        let busy = page.busy;
        b.child(
            v_flex()
                .gap(px(8.))
                .child(super::area(
                    "application-note",
                    &page.note,
                    None,
                    MAX_NOTE,
                    window,
                    cx,
                ))
                .child(
                    hrow().justify_end().child(
                        parts::button(
                            &p,
                            "application-note-add",
                            t("Add note").into_owned(),
                            if typed.trim().is_empty() {
                                Variant::Tonal
                            } else {
                                Variant::Filled
                            },
                        )
                        .when(!busy && !typed.trim().is_empty(), |d| {
                            d.on_click(move |_, _, cx| {
                                let text: String = typed.chars().take(MAX_NOTE).collect();
                                let _ = w.update(cx, |v, cx| v.add_note(text, cx));
                            })
                        }),
                    ),
                ),
        )
    });

    let problem = page.detail_error.clone().map(|e| {
        super::super::problem_box()
            .text_color(tok::danger())
            .child(e)
    });

    v_flex()
        .w_full()
        .gap(px(16.))
        .child(hero)
        .child(
            hrow()
                .w_full()
                .items_start()
                .gap(px(16.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(16.))
                        .child(answers)
                        .children(notes)
                        .children(problem),
                )
                .child(
                    v_flex()
                        .w(px(320.))
                        .flex_none()
                        .gap(px(16.))
                        .child(decision)
                        .child(votes),
                ),
        )
        .into_any_element()
}

// ------------------------------------------------------------- the files

fn file_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
    } else {
        format!("{:.1} kB", (bytes as f64 / 1024.).max(1.))
    }
}

fn file_icon(content_type: &str) -> L {
    if content_type.starts_with("video/") {
        L::Video
    } else if content_type.starts_with("audio/") {
        L::Music
    } else if content_type == "application/pdf" {
        L::FileText
    } else {
        L::File
    }
}

/// A file's bytes, asked for with the session: the server gives these
/// files only to the applicant and the reviewers.
async fn bytes_of(api: zrzur_core::Api, url: String) -> anyhow::Result<Vec<u8>> {
    let mut req = api.http().get(&url);
    if let Some(token) = api.token() {
        req = req.header("X-Session-Token", token);
    }
    let answer = req.send().await?.error_for_status()?;
    Ok(answer.bytes().await?.to_vec())
}

fn picture_format(content_type: &str) -> Option<ImageFormat> {
    Some(match content_type {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::Webp,
        _ => return None,
    })
}

/// A file name safe to save under (no folders, no reserved characters).
fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_owned();
    if cleaned.is_empty() {
        "file".into()
    } else {
        cleaned
    }
}

/// `AnswerFiles`: pictures as tiles that open larger in place, every other
/// file as a line with its kind, name and size that saves it.
pub fn answer_files(
    page: &mut Page,
    files: &[Value],
    key: &str,
    cx: &mut Context<Page>,
) -> AnyElement {
    let state = page.state().clone();
    let mut pictures = hrow().flex_wrap().gap(px(8.));
    let mut others = v_flex().gap(px(6.));
    let mut any_picture = false;
    for (i, f) in files.iter().enumerate() {
        let content_type = s(f, "content_type").to_ascii_lowercase();
        let filename = s(f, "filename").to_owned();
        let Some(url) = kit::file_url_of(state.read(cx), f, "attachments") else {
            continue;
        };
        if PICTURE_TYPES.contains(&content_type.as_str()) && picture_format(&content_type).is_some()
        {
            any_picture = true;
            let loaded = page.pictures.get(&url).cloned();
            if loaded.is_none() {
                // `PrivatePicture`: fetched once with the session, shown from memory
                page.pictures.insert(url.clone(), None);
                if let Some(api) = state.read(cx).api.clone() {
                    let (u, ct) = (url.clone(), content_type.clone());
                    cx.spawn(
                        async move |this: WeakEntity<Page>, cx: &mut gpui::AsyncApp| {
                            let fetch = u.clone();
                            let result =
                                crate::runtime::run(async move { bytes_of(api, fetch).await })
                                    .await;
                            if let Ok(Ok(bytes)) = result
                                && let Some(format) = picture_format(&ct)
                            {
                                let image = Arc::new(Image::from_bytes(format, bytes));
                                let _ = this.update(cx, |p, cx| {
                                    p.pictures.insert(u, Some(image));
                                    cx.notify();
                                });
                            }
                        },
                    )
                    .detach();
                }
            }
            let tile = div()
                .id(SharedString::from(format!("answer-picture-{key}-{i}")))
                .size(px(96.))
                .rounded(px(10.))
                .overflow_hidden()
                .bg(tok::bg_raised())
                .cursor_pointer();
            let tile = match loaded.flatten() {
                Some(image) => {
                    let w = cx.entity().downgrade();
                    let (name, im) = (filename.clone(), image.clone());
                    tile.on_click(move |_, _, cx| {
                        let (name, im) = (name.clone(), im.clone());
                        let _ = w.update(cx, |p, cx| {
                            p.picture = Some((name, im));
                            cx.notify();
                        });
                    })
                    .child(img(image).size_full().object_fit(ObjectFit::Cover))
                }
                None => tile,
            };
            pictures = pictures.child(tile);
        } else {
            let size = f.get("size").and_then(Value::as_u64).unwrap_or(0);
            let api = state.read(cx).api.clone();
            let name = safe_name(&filename);
            let st = state.downgrade();
            others = others.child(
                hrow()
                    .id(SharedString::from(format!("answer-file-{key}-{i}")))
                    .items_center()
                    .gap(px(10.))
                    .p(px(10.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(tok::card_border())
                    .bg(tok::rgba(240, 241, 248, 0.03))
                    .hover(|d| d.bg(tok::card_bg_hover()))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let Some(api) = api.clone() else { return };
                        let (url, name, st) = (url.clone(), name.clone(), st.clone());
                        let dir = std::env::var_os("USERPROFILE")
                            .or_else(|| std::env::var_os("HOME"))
                            .map(|h| std::path::PathBuf::from(h).join("Downloads"))
                            .unwrap_or_else(std::env::temp_dir);
                        let rx = cx.prompt_for_new_path(&dir, Some(&name));
                        cx.spawn(async move |cx| {
                            let Ok(Ok(Some(path))) = rx.await else { return };
                            let result = crate::runtime::run(async move {
                                let bytes = bytes_of(api, url).await?;
                                std::fs::write(&path, &bytes)?;
                                anyhow::Ok(())
                            })
                            .await;
                            if let Ok(Err(e)) = result {
                                let _ = st.update(cx, |s, cx| s.show_error(e.to_string(), cx));
                            }
                        })
                        .detach();
                    })
                    .child(
                        div()
                            .flex_none()
                            .size(px(32.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(tok::rgba(240, 241, 248, 0.07))
                            .child(
                                Icon::new(file_icon(&content_type))
                                    .size(px(18.))
                                    .text_color(tok::fg_secondary()),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                kit::auto_dir(&filename)
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_muted())
                                    .child(file_size(size)),
                            ),
                    )
                    .child(
                        Icon::new(L::Download)
                            .size(px(16.))
                            .text_color(tok::fg_muted()),
                    ),
            );
        }
    }
    v_flex()
        .gap(px(8.))
        .when(any_picture, |d| d.child(pictures))
        .child(others)
        .into_any_element()
}

/// The picture of an answer, large, over the page; a click closes it.
pub fn picture_overlay(page: &Page, cx: &mut Context<Page>) -> Option<AnyElement> {
    let (name, image) = page.picture.clone()?;
    let w = cx.entity().downgrade();
    Some(
        div()
            .id("answer-picture-large")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .p(px(32.))
            .bg(tok::rgba(0, 0, 0, 0.8))
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let _ = w.update(cx, |p, cx| {
                    p.picture = None;
                    cx.notify();
                });
            })
            .child(
                img(image)
                    .max_w_full()
                    .max_h_full()
                    .object_fit(ObjectFit::Contain),
            )
            .child(
                div()
                    .absolute()
                    .top(px(12.))
                    .left(px(16.))
                    .text_size(px(13.))
                    .text_color(gpui::white())
                    .child(name),
            )
            .into_any_element(),
    )
}

// ------------------------------------------------------------- the dialog

/// "Accept this application?" / "Refuse this application?" with a reason.
pub struct DecideDialog {
    page: WeakEntity<Page>,
    accept: bool,
    reason: Entity<TextareaState>,
    busy: bool,
    done: bool,
}

impl DecideDialog {
    pub fn open(page: WeakEntity<Page>, accept: bool, window: &mut Window, cx: &mut gpui::App) {
        let view = cx.new(|cx| {
            let reason = cx.new(|cx| TextareaState::new(window, cx).spell_checker(crate::ui::spellcheck::checker()).auto_grow(2, 6));
            cx.subscribe(&reason, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            DecideDialog {
                page,
                accept,
                reason,
                busy: false,
                done: false,
            }
        });
        frame::open(window, cx, Size::Sm, false, view);
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let reason: String = self
            .reason
            .read(cx)
            .value()
            .chars()
            .take(MAX_REASON)
            .collect();
        let me = cx.entity().downgrade();
        let me2 = me.clone();
        let accept = self.accept;
        let started = self.page.update(cx, move |p, cx| {
            p.decide(
                accept,
                reason,
                Box::new(move |_, cx| {
                    let _ = me.update(cx, |d, cx| {
                        d.done = true;
                        cx.notify();
                    });
                }),
                cx,
            );
            // a refused request leaves the dialog open, its button again
            p.busy
        });
        if !matches!(started, Ok(true)) {
            let _ = me2.update(cx, |d, cx| {
                d.busy = false;
                cx.notify();
            });
        }
    }
}

impl Render for DecideDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.done {
            window.defer(cx, |window, cx| frame::close(window, cx));
        }
        // the page's request ended with a problem: the button works again
        if self.busy && !self.done && self.page.upgrade().is_some_and(|p| !p.read(cx).busy) {
            self.busy = false;
        }
        let w = cx.entity().downgrade();
        let (title, description, label, variant) = if self.accept {
            (
                t("Accept this application?"),
                t("The roles of the form are given and the applicant gets a message."),
                t("Accept"),
                ActionVariant::Primary,
            )
        } else {
            (
                t("Refuse this application?"),
                t(
                    "The applicant gets a message with your reason, and must wait before applying again.",
                ),
                t("Refuse"),
                ActionVariant::Destructive,
            )
        };
        Frame::new("application-decide")
            .title(title.into_owned())
            .description(description.into_owned())
            .disabled(self.busy)
            .action(Action::new(t("Cancel").into_owned()))
            .action(
                Action::new(label.into_owned())
                    .variant(variant)
                    .loading(self.busy)
                    .on_click(move |_, cx| {
                        let _ = w.update(cx, |d, cx| d.confirm(cx));
                    }),
            )
            .child(super::area(
                "application-reason",
                &self.reason,
                Some(t("Reason (optional)").into_owned()),
                MAX_REASON,
                window,
                cx,
            ))
    }
}
