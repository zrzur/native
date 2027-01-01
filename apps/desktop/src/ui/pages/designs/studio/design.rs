//! (lane studio) `studio/StudioDesign.tsx`: one design, for its creator:
//! where it stands, what a reviewer said, all that happened to it, what was
//! promised with it, and what can be done next.

use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::parts::{self, Tone, num, s};
use super::{Load, Place, Studio, dialogs, sid};
use crate::ui::home_kit::{self as kit, hrow, tok};
use crate::ui::kit::{Button, ButtonVariant};

/// `CREATOR_TERMS_VERSION`
pub const TERMS: &str = "2026-11-15";

fn key_of(item: &Value) -> String {
    let pending = item.get("pending").map(|p| s(p, "status")).unwrap_or("");
    format!("{}|{}|{}", s(item, "_id"), s(item, "status"), pending)
}

impl Studio {
    /// `details`: again after every change (the history grows).
    fn ensure_details(&mut self, item: &Value, cx: &mut Context<Self>) {
        let key = key_of(item);
        if self.details.as_ref().map(|d| &d.0) == Some(&key) {
            return;
        }
        self.details = Some((key.clone(), Load::Loading));
        let id = s(item, "_id").to_owned();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.community_item(&id).await },
            move |this: &mut Self, r, cx| {
                if this.details.as_ref().map(|d| &d.0) == Some(&key) {
                    this.details = Some((key, r.map(Load::Done).unwrap_or_else(Load::Failed)));
                    cx.notify();
                }
            },
        );
    }

    /// `history()`: newest first.
    pub(crate) fn history(&self) -> Vec<Value> {
        let mut h: Vec<Value> = match &self.details {
            Some((_, Load::Done(d))) => d
                .get("history")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            _ => vec![],
        };
        h.sort_by_key(|e| std::cmp::Reverse(parts::ms(e.get("created_at")).unwrap_or(0)));
        h
    }

    /// `run`: one action, busy while it goes; a refusal over the rank
    /// reads the rank again.
    pub(crate) fn run_action(&mut self, which: &'static str, id: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let gone = which == "delete";
        let id2 = id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                match which {
                    "archive" => api.archive_community_item(&id).await.map(Some),
                    "restore" => api.restore_community_item(&id).await.map(Some),
                    "submit" => api.submit_community_item(&id).await.map(Some),
                    _ => api.delete_community_item(&id).await.map(|_| None),
                }
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(item) => {
                        this.close_asks += 1;
                        this.changed(if gone { None } else { item }, &id2, cx);
                    }
                    Err(e) => {
                        if gone {
                            this.delete_failure = Some(e.clone());
                        }
                        // `isRankRefusal`: the words say it; read the rank again
                        this.refresh_perms(cx);
                        this.error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }

    /// `publish`: nothing goes out without the creator's promise on this
    /// version (under older terms they are asked again).
    fn publish(&mut self, item: &Value, cx: &mut Context<Self>) {
        let terms = item
            .get("rights")
            .and_then(|r| r.get("terms_version"))
            .and_then(Value::as_str);
        let id = s(item, "_id").to_owned();
        if terms != Some(TERMS) {
            self.go(Place::Edit(id, Some("rights".into())), cx);
            return;
        }
        self.run_action("submit", id, cx);
    }

    /// `communityApi.download`: the creator's own copy, saved where they choose.
    /// `into`: debug builds write there instead of asking (`studio-download`)
    pub(crate) fn download(
        &mut self,
        id: String,
        into: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let dir = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let fetched = crate::runtime::run(async move {
                    let copy = api.community_download(&id).await?;
                    let url = s(&copy, "url").to_owned();
                    let name = s(&copy, "filename").to_owned();
                    let bytes = api.private_file(&url).await?;
                    Ok::<_, zrzur_core::ApiError>((name, bytes))
                })
                .await;
                let Ok(Ok((name, bytes))) = fetched else {
                    let _ = this.update(cx, |v, cx| {
                        v.error = Some(t("The copy could not be downloaded.").into_owned());
                        cx.notify();
                    });
                    return;
                };
                // a name safe on every system (no device names, no invisible
                // characters); into a folder: a new file, never over one there
                let clean = zrzur_logic::common::file_name::safe_file_name(&name, "design.png");
                let path = match into {
                    Some(dir) => {
                        zrzur_logic::common::file_name::create_unique(&dir, &clean, "design.png")
                            .ok()
                            .map(|(p, _)| p)
                    }
                    None => {
                        let rx = cx.update(|cx| cx.prompt_for_new_path(&dir, Some(&clean)));
                        rx.await.ok().and_then(Result::ok).flatten()
                    }
                };
                let written = path.map(|path| {
                    let ok = std::fs::write(&path, &bytes).is_ok();
                    if ok {
                        // (a drive without streams keeps the file unmarked)
                        let _ = zrzur_logic::common::file_name::mark_from_internet(&path);
                    }
                    ok
                });
                if written == Some(false) {
                    let _ = this.update(cx, |v, cx| {
                        v.error = Some(t("The copy could not be downloaded.").into_owned());
                        cx.notify();
                    });
                }
            },
        )
        .detach();
    }
}

/// `Timeline` dot colour of a history entry.
fn dot(action: &str, p: &crate::theme::Palette) -> gpui::Hsla {
    match action {
        "Publish" | "Approve" => tok::success(),
        "Submit" => p.link,
        "RequestChanges" => tok::warning(),
        "Reject" | "Suspend" => tok::danger(),
        _ => tok::fg_muted(),
    }
}

pub fn render(
    studio: &mut Studio,
    item: Value,
    window: &mut Window,
    cx: &mut Context<Studio>,
) -> AnyElement {
    studio.ensure_details(&item, cx);
    let p = crate::ui::colors(cx);
    let me = cx.entity().downgrade();
    let id = s(&item, "_id").to_owned();
    let read_only = studio.read_only();
    let can = parts::actions_of(&item, read_only);
    let status = parts::shown_status(&item);
    let real = s(&item, "status").to_owned();
    let title = parts::title(&item);
    let busy = studio.busy;
    let history = studio.history();
    let details_loading = matches!(studio.details, Some((_, Load::Loading)) | None);
    let details_here = matches!(studio.details, Some((_, Load::Done(_))));
    let my_id = studio.state.read(cx).store.me.clone().unwrap_or_default();
    let last_archive = history
        .iter()
        .find(|e| s(e, "action") == "Archive")
        .cloned();
    // who withdrew it: the creator, or staff (unknown until the history is here)
    let withdrawn_by = (real == "Archived" && details_here).then(|| {
        if last_archive
            .as_ref()
            .is_some_and(|e| s(e, "actor_id") == my_id)
        {
            "you"
        } else {
            "staff"
        }
    });
    let staff_reason = last_archive
        .as_ref()
        .and_then(|e| e.get("reason"))
        .and_then(Value::as_str)
        .filter(|r| !r.is_empty())
        .map(str::to_owned);
    let narrow = f32::from(window.viewport_size().width) - 72. - 64. < 900.;

    // ---- crumbs
    let (leave, back) = (me.clone(), me.clone());
    let crumbs = parts::crumbs(
        vec![
            (
                "studio-crumb-designs".into(),
                t("Designs").into_owned(),
                Box::new(move |_: &mut Window, cx: &mut App| {
                    let _ = leave.update(cx, |v, cx| v.leave(cx));
                }),
            ),
            (
                "studio-back".into(),
                t("Creator Studio").into_owned(),
                Box::new(move |_: &mut Window, cx: &mut App| {
                    let _ = back.update(cx, |v, cx| v.go(Place::Home, cx));
                }),
            ),
        ],
        title.clone(),
    );

    // ---- head and its actions
    let meta = hrow()
        .flex_wrap()
        .items_center()
        .gap_x(px(12.))
        .gap_y(px(4.))
        .mt(px(4.))
        .text_size(px(14.))
        .line_height(px(22.))
        .text_color(tok::fg_secondary())
        .child(parts::status_mark(&status, &p))
        .child(parts::kind_word(parts::kind_of(&item)))
        .child(crate::ui::tf(
            "Version {0}",
            &[kit::s(num(parts::revision(&item)))],
        ));
    let mut actions: Vec<AnyElement> = vec![];
    if can.download {
        let m = me.clone();
        let did = id.clone();
        actions.push(
            Button::new("studio-download")
                .variant(ButtonVariant::Tonal)
                .icon("download-simple")
                .label(t("Download your copy").into_owned())
                .disabled(busy)
                .on_click(move |_, _, cx| {
                    let did = did.clone();
                    let _ = m.update(cx, |v, cx| v.download(did, None, cx));
                })
                .into_any_element(),
        );
    }
    if can.remove {
        let m = me.clone();
        let did = id.clone();
        actions.push(
            Button::new("studio-delete")
                .variant(ButtonVariant::Tonal)
                .icon("trash")
                .label(t("Delete").into_owned())
                .disabled(busy)
                .on_click(move |_, window, cx| {
                    let _ = m.update(cx, |v, _cx| {
                        v.delete_failure = None;
                        v.error = None;
                    });
                    dialogs::open(window, cx, m.clone(), dialogs::Ask::Delete(did.clone()));
                })
                .into_any_element(),
        );
    }
    if can.withdraw {
        let m = me.clone();
        let did = id.clone();
        actions.push(
            Button::new("studio-withdraw")
                .variant(ButtonVariant::Tonal)
                .icon("archive")
                .label(t("Withdraw").into_owned())
                .disabled(busy)
                .on_click(move |_, window, cx| {
                    let _ = m.update(cx, |v, _| v.error = None);
                    dialogs::open(window, cx, m.clone(), dialogs::Ask::Withdraw(did.clone()));
                })
                .into_any_element(),
        );
    }
    if can.restore && withdrawn_by == Some("you") {
        let m = me.clone();
        let did = id.clone();
        actions.push(
            Button::new("studio-restore")
                .variant(ButtonVariant::Filled)
                .label(t("Take back as a draft").into_owned())
                .disabled(busy)
                .on_click(move |_, _, cx| {
                    let did = did.clone();
                    let _ = m.update(cx, |v, cx| v.run_action("restore", did, cx));
                })
                .into_any_element(),
        );
    }
    if can.edit {
        let m = me.clone();
        let did = id.clone();
        actions.push(
            Button::new("studio-edit")
                .variant(if can.publish {
                    ButtonVariant::Tonal
                } else {
                    ButtonVariant::Filled
                })
                .icon("pencil-simple")
                .label(
                    if real == "Published" {
                        t("Make a new version")
                    } else {
                        t("Edit")
                    }
                    .into_owned(),
                )
                .disabled(busy)
                .on_click(move |_, _, cx| {
                    let _ = m.update(cx, |v, cx| v.go(Place::Edit(did.clone(), None), cx));
                })
                .into_any_element(),
        );
    }
    if can.publish {
        let m = me.clone();
        let it = item.clone();
        actions.push(
            Button::new("studio-publish")
                .variant(ButtonVariant::Filled)
                .label(t("Publish").into_owned())
                .disabled(busy)
                .on_click(move |_, _, cx| {
                    let it = it.clone();
                    let _ = m.update(cx, |v, cx| v.publish(&it, cx));
                })
                .into_any_element(),
        );
    }
    let head = parts::page_head(&title, Some(meta.into_any_element()), actions);
    let error = studio
        .error
        .clone()
        .map(|e| parts::callout(Tone::Error, None, Some(parts::says(e)), None));

    // ---- what stands
    let note = || parts::review_note(&item).unwrap_or_else(|| t("No note was left.").into_owned());
    let standing: Option<AnyElement> = match status.as_str() {
        "ChangesRequested" | "Rejected" | "Suspended" => {
            let tone = if status == "ChangesRequested" {
                Tone::Warning
            } else {
                Tone::Error
            };
            let title = match status.as_str() {
                "ChangesRequested" => t("A reviewer asked for changes"),
                "Rejected" => t("A reviewer rejected this design"),
                _ => t("A reviewer took this design down"),
            };
            let body = v_flex().child(parts::says(note())).when(real == "Suspended", |d| {
                d.child(div().mt(px(8.)).child(parts::says(t("You can't delete it while the review is on. It stays until a reviewer decides."))))
            });
            Some(parts::callout(
                tone,
                Some(div().child(title.into_owned()).into_any_element()),
                Some(body.into_any_element()),
                None,
            ))
        }
        "PendingReview" => Some(parts::callout(
            Tone::Info,
            Some(
                div()
                    .child(t("Waiting for a reviewer").into_owned())
                    .into_any_element(),
            ),
            Some(parts::says(if real == "Published" {
                t("The live version stays up until a reviewer approves the new one.")
            } else {
                t(
                    "It goes live when a reviewer approves it. Editing it takes it out of the queue until you send it again.",
                )
            })),
            None,
        )),
        "Archived" if withdrawn_by == Some("staff") => {
            let body = v_flex()
                .children(staff_reason.clone().map(|r| div().mb(px(4.)).font_weight(FontWeight::MEDIUM).text_color(tok::fg_primary()).child(parts::says(r))))
                .child(parts::says(t(
                    "Nobody sees or wears it, and you can't take it back yourself. The reason and how to appeal are in your settings, under Reports & standing.",
                )));
            Some(parts::callout(
                Tone::Error,
                Some(
                    div()
                        .child(t("Zrzur staff withdrew this design").into_owned())
                        .into_any_element(),
                ),
                Some(body.into_any_element()),
                None,
            ))
        }
        "Archived" if withdrawn_by == Some("you") => Some(parts::callout(
            Tone::Info,
            Some(
                div()
                    .child(t("You withdrew this design").into_owned())
                    .into_any_element(),
            ),
            Some(parts::says(t(
                "Nobody sees or wears it. We keep the file with your account so you can take it back as a draft and publish it again, until you delete it.",
            ))),
            None,
        )),
        _ if real == "Published" && item.get("pending").is_some_and(Value::is_object) => {
            let live = item.get("revision").and_then(Value::as_i64).unwrap_or(1);
            Some(parts::callout(
                Tone::Info,
                Some(
                    div()
                        .child(t("A new version is saved as a draft").into_owned())
                        .into_any_element(),
                ),
                Some(parts::says(crate::ui::tf(
                    "People still see version {0}. Publish the new one when it is ready.",
                    &[kit::s(num(live))],
                ))),
                None,
            ))
        }
        _ => None,
    };

    // ---- history
    let rtl = crate::ui::is_rtl();
    let count = history.len();
    let timeline: AnyElement = if details_loading {
        parts::panel_text(t("Loading…"))
    } else if history.is_empty() {
        parts::panel_text(t(
            "Nothing yet. Saving a draft is not recorded; sending, publishing and reviewers' decisions are.",
        ))
    } else {
        v_flex()
            .id("studio-history")
            .w_full()
            .children(history.iter().enumerate().map(|(i, e)| {
                let action = s(e, "action");
                let at = parts::ms(e.get("created_at")).unwrap_or(0);
                let rev = e.get("revision").and_then(Value::as_i64).unwrap_or(1);
                let reason = e
                    .get("reason")
                    .and_then(Value::as_str)
                    .filter(|r| !r.is_empty())
                    .map(str::to_owned);
                let last = i + 1 == count;
                div()
                    .relative()
                    .w_full()
                    .when(!rtl, |d| d.pl(px(28.)))
                    .when(rtl, |d| d.pr(px(28.)))
                    .when(!last, |d| d.pb(px(20.)))
                    .text_size(px(14.))
                    .line_height(px(22.))
                    // the dot, and the line down to the next
                    .child(
                        div()
                            .absolute()
                            .top(px(6.))
                            .size(px(10.))
                            .rounded_full()
                            .bg(dot(action, &p))
                            .when(!rtl, |d| d.left(px(3.)))
                            .when(rtl, |d| d.right(px(3.))),
                    )
                    .when(!last, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(22.))
                                .bottom(px(2.))
                                .w(px(2.))
                                .bg(tok::border_subtle())
                                .when(!rtl, |d| d.left(px(7.)))
                                .when(rtl, |d| d.right(px(7.))),
                        )
                    })
                    .child(
                        v_flex()
                            .child(
                                kit::start(div())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_primary())
                                    .child(parts::action_word(action)),
                            )
                            .child(
                                kit::start(div())
                                    .text_size(px(12.))
                                    .line_height(px(20.))
                                    .text_color(tok::fg_muted())
                                    .child(format!(
                                        "{} · {}",
                                        parts::when(at),
                                        crate::ui::tf("Version {0}", &[kit::s(num(rev))])
                                    )),
                            )
                            .children(reason.map(|r| {
                                div()
                                    .mt(px(4.))
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(10.))
                                    .bg(tok::bg_raised())
                                    .text_size(px(13.))
                                    .line_height(px(20.))
                                    .text_color(tok::fg_secondary())
                                    .child(parts::says(r))
                            })),
                    )
            }))
            .into_any_element()
    };
    let history_panel = parts::panel(t("History").into_owned()).child(timeline);
    let main = v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(16.))
        .children(standing)
        .child(history_panel);

    // ---- beside: the art, numbers, the promise, details
    let big = super::home::thumb(studio, &item, true, cx);
    let worn = if real == "Published" {
        num(parts::popularity(&item))
    } else {
        "—".into()
    };
    let first = parts::ms(item.get("published_at"))
        .map(parts::when)
        .unwrap_or_else(|| "—".into());
    let reports = item.get("reports").and_then(Value::as_i64).unwrap_or(0);
    let mut numbers = vec![
        (
            t("Worn by").into_owned(),
            div().child(worn).into_any_element(),
            None,
        ),
        (
            t("First published").into_owned(),
            div().child(first).into_any_element(),
            None,
        ),
    ];
    if reports > 0 {
        numbers.push((
            t("Reports").into_owned(),
            div().child(num(reports)).into_any_element(),
            None,
        ));
    }
    let numbers_panel = parts::panel(t("Numbers").into_owned()).child(parts::spec_list(numbers));
    let rights = item.get("rights").filter(|r| r.is_object());
    let none = || t("None").into_owned();
    let rights_panel = parts::panel(t("What you declared").into_owned())
        .id("studio-rights-kept")
        .child(match rights {
            None => parts::panel_text(t(
                "Nothing yet. You are asked before this version is published.",
            )),
            Some(r) => parts::spec_list(vec![
                (
                    t("Parts made by others").into_owned(),
                    parts::says(
                        r.get("third_party")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .unwrap_or_else(none),
                    ),
                    None,
                ),
                (
                    t("Parts made with AI tools").into_owned(),
                    parts::says(
                        r.get("ai_parts")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .unwrap_or_else(none),
                    ),
                    None,
                ),
                (
                    t("Creator Terms").into_owned(),
                    div()
                        .child(s(r, "terms_version").to_owned())
                        .into_any_element(),
                    None,
                ),
                (
                    t("Confirmed on").into_owned(),
                    div()
                        .child(
                            parts::ms(r.get("confirmed_at"))
                                .map(parts::when)
                                .unwrap_or_default(),
                        )
                        .into_any_element(),
                    None,
                ),
            ]),
        });
    let pending = item.get("pending").filter(|p| p.is_object());
    let description = pending
        .and_then(|p| p.get("description"))
        .and_then(Value::as_str)
        .or_else(|| item.get("description").and_then(Value::as_str))
        .filter(|d| !d.is_empty())
        .map(str::to_owned);
    let tags: Vec<String> = pending
        .and_then(|p| p.get("tags"))
        .or_else(|| item.get("tags"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|t| t.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let has_details = item
        .get("description")
        .and_then(Value::as_str)
        .is_some_and(|d| !d.is_empty())
        || item
            .get("tags")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty());
    let details_panel = has_details.then(|| {
        parts::panel(t("Details").into_owned())
            .children(description.map(parts::panel_text))
            .when(!tags.is_empty(), |d| {
                d.child(
                    hrow()
                        .flex_wrap()
                        .gap(px(8.))
                        .children(tags.iter().map(|tag| {
                            div()
                                .px(px(10.))
                                .rounded(px(999.))
                                .bg(tok::bg_raised())
                                .text_size(px(13.))
                                .line_height(px(24.))
                                .text_color(tok::fg_secondary())
                                .child(kit::rtl_line(tag))
                        })),
                )
            })
    });
    let side = v_flex()
        .when(!narrow, |d| d.w(px(380.)).flex_none())
        .when(narrow, |d| d.w_full())
        .min_w_0()
        .gap(px(16.))
        .child(big)
        .child(numbers_panel)
        .child(rights_panel)
        .children(details_panel);
    let columns = if narrow {
        v_flex().w_full().gap(px(24.)).child(main).child(side)
    } else {
        hrow()
            .w_full()
            .items_start()
            .gap(px(24.))
            .child(main)
            .child(side)
    };

    v_flex()
        .id(sid("studio-design", &id))
        .w_full()
        .gap(px(24.))
        .child(crumbs)
        .child(head)
        .children(error)
        .child(columns)
        .into_any_element()
}
