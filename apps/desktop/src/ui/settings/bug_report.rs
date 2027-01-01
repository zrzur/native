//! (lane setx) The bug report form (`feedback/report`, "Report a bug"),
//! ported from the web's `settings/user/badges/BugReportDialog.tsx`
//! (`BugReportForm`, `useBugStatus`): type (bug / private security issue /
//! beta feedback), what happened, steps, expected and actual, the device,
//! up to four screenshots, then "My reports" with their review status.
//! `POST /bugs/`, `GET /bugs/@me`; screenshots go to the file server's
//! `attachments` bucket first, like the web.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::path::PathBuf;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement,
    PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, section, select, text};
use super::server::layout;
use super::setx_kit::{self as kit, Load, start, tn, tx};
use crate::state::AppState;
use crate::ui::colors;

const MAX_SHOTS: usize = 4;

fn status_label(s: &str) -> String {
    match s {
        "Open" => t("Open"),
        "Triaged" => t("Triaged"),
        "NeedsInfo" => t("Needs more info"),
        "Confirmed" => t("Confirmed"),
        "Fixed" => t("Fixed"),
        "Duplicate" => t("Duplicate"),
        _ => t("Not a bug"),
    }
    .into_owned()
}

/// `currentPlatform`
fn platform() -> &'static str {
    if cfg!(windows) {
        "desktop-windows"
    } else if cfg!(target_os = "macos") {
        "desktop-macos"
    } else if cfg!(target_os = "linux") {
        "desktop-linux"
    } else {
        "other"
    }
}

pub struct BugReportPage {
    state: Entity<AppState>,
    kind: &'static str,
    feature: String,
    beta: Vec<String>,
    title: Entity<InputState>,
    description: Entity<TextareaState>,
    steps: Entity<TextareaState>,
    expected: Entity<TextareaState>,
    actual: Entity<TextareaState>,
    device: Entity<InputState>,
    shots: Vec<PathBuf>,
    error: Option<String>,
    sent: bool,
    busy: bool,
    mine: Load,
    /// a report went out: empty the fields on the next frame (`reset`)
    pending_reset: bool,
}

impl BugReportPage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let title = cx.new(|cx| InputState::new(window, cx));
        let device = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("For example: Windows 11, Firefox").into_owned())
        });
        let area = |rows: usize, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                TextareaState::new(window, cx)
                    .spell_checker(crate::ui::spellcheck::checker())
                    .rows(rows)
            })
        };
        let description = area(4, window, cx);
        let steps = area(3, window, cx);
        let expected = area(2, window, cx);
        let actual = area(2, window, cx);
        for e in [&title, &device] {
            cx.observe(e, |_, _, cx| cx.notify()).detach();
        }
        for e in [&description, &steps, &expected, &actual] {
            cx.observe(e, |_, _, cx| cx.notify()).detach();
        }
        let mut this = Self {
            state,
            kind: "bug",
            feature: String::new(),
            beta: vec![],
            title,
            description,
            steps,
            expected,
            actual,
            device,
            shots: vec![],
            error: None,
            sent: false,
            busy: false,
            mine: Load::Loading,
            pending_reset: false,
        };
        this.refetch(cx);
        // the beta features open to you (`MyBadges` passes them on the web)
        kit::load(
            &this.state,
            cx,
            |api| async move { api.badges_mine().await },
            |this: &mut Self, l| {
                if let Load::Ready(v) = l
                    && v["beta"]["status"].as_str() == Some("Active")
                {
                    this.beta = v["beta"]["features"]
                        .as_array()
                        .map(|f| {
                            f.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                }
            },
        );
        this
    }

    fn refetch(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move { api.bugs_mine().await },
            |this: &mut Self, l| this.mine = l,
        );
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.shots = paths
                        .into_iter()
                        .filter(|p| {
                            let ext = p
                                .extension()
                                .and_then(|e| e.to_str())
                                .unwrap_or("")
                                .to_ascii_lowercase();
                            matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif")
                        })
                        .take(MAX_SHOTS)
                        .collect();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let title = self.title.read(cx).value().trim().to_owned();
        let description = self.description.read(cx).value().trim().to_owned();
        // `required`, `minlength` 5 and 10 (the browser checks these first)
        if title.chars().count() < 5 || description.chars().count() < 10 {
            self.error = Some(t("Please fill in this field.").into_owned());
            cx.notify();
            return;
        }
        let opt = |s: String| (!s.is_empty()).then_some(s);
        let steps = opt(self.steps.read(cx).value().trim().to_owned());
        let expected = opt(self.expected.read(cx).value().trim().to_owned());
        let actual = opt(self.actual.read(cx).value().trim().to_owned());
        let device = opt(self.device.read(cx).value().trim().to_owned()).unwrap_or_else(|| {
            format!(
                "Zrzur desktop {} {}",
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        });
        let feature =
            (self.kind == "feedback" && !self.feature.is_empty()).then(|| self.feature.clone());
        let kind = self.kind;
        let shots = self.shots.clone();
        let files = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url());
        self.busy = true;
        self.error = None;
        self.sent = false;
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut attachments: Vec<String> = vec![];
                for path in shots {
                    let Some(base) = files.as_deref() else { break };
                    let bytes = std::fs::read(&path)
                        .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("screenshot.png")
                        .to_owned();
                    let mime = match path
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "jpg" | "jpeg" => "image/jpeg",
                        "webp" => "image/webp",
                        "gif" => "image/gif",
                        _ => "image/png",
                    };
                    attachments.push(api.upload(base, "attachments", &name, &bytes, mime).await?);
                }
                api.bug_report(json!({
                    "kind": kind,
                    "title": title,
                    "description": description,
                    "steps": steps,
                    "expected": expected,
                    "actual": actual,
                    "platform": platform(),
                    "device": device,
                    "app_version": crate::platform::identity::VERSION,
                    "feature": feature,
                    "attachments": attachments,
                }))
                .await
            },
            |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        this.sent = true;
                        this.shots.clear();
                        this.refetch(cx);
                        this.pending_reset = true;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
        let _ = window;
        cx.notify();
    }
}

/// A labelled multi-line field (`TextField rows`): label 13/20 600, a box
/// in the field colours, radius 10.
fn area_field(
    p: &crate::theme::Palette,
    label: String,
    state: &Entity<TextareaState>,
    window: &Window,
    cx: &gpui::App,
) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(start(text(
            label,
            13.,
            20.,
            FontWeight::SEMIBOLD,
            p.fg_secondary,
        )))
        .child(crate::ui::kit::text_field::textarea_field(
            ("ta", (state).entity_id()),
            state,
            crate::ui::kit::text_field::FieldLook::default(),
            window,
            cx,
        ))
        .into_any_element()
}

impl Render for BugReportPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.pending_reset) {
            self.title.update(cx, |s, cx| s.set_value("", window, cx));
            for a in [&self.description, &self.steps, &self.expected, &self.actual] {
                a.update(cx, |s, cx| s.set_value("", window, cx));
            }
        }
        let p = colors(cx);
        let view = cx.entity().downgrade();
        let kind_label = match self.kind {
            "security" => t("Security issue (private)"),
            "feedback" => t("Beta feedback"),
            _ => t("Bug"),
        };
        let with_feedback = !self.beta.is_empty() || self.kind == "feedback";
        let current = self.kind;
        let kind_select = {
            let view = view.clone();
            select(&p, "bug-kind-s", kind_label, 240., move |mut menu, _, _| {
                let mut kinds = vec![
                    ("bug", t("Bug")),
                    ("security", t("Security issue (private)")),
                ];
                if with_feedback {
                    kinds.push(("feedback", t("Beta feedback")));
                }
                for (k, label) in kinds {
                    let v = view.clone();
                    menu = menu.item(
                        SelectItem::new(label.into_owned())
                            .checked(current == k)
                            .on_click(move |_, _, cx| {
                                let _ = v.update(cx, |this, cx| {
                                    this.kind = k;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            })
        };
        let mut kind_sec = section("").row(
            row("bug-kind", t("Type"))
                .icon(L::Bug)
                .description(if self.kind == "security" {
                    t("Only you and Zrzur's security reviewers can read it.").into_owned()
                } else {
                    String::new()
                })
                .control(kind_select),
        );
        if self.kind == "feedback" {
            let beta = self.beta.clone();
            let chosen = self.feature.clone();
            let view = view.clone();
            kind_sec = kind_sec.row(
                row("bug-feature", t("Beta feature"))
                    .icon(L::FlaskConical)
                    .control(select(
                        &p,
                        "bug-feature-s",
                        if chosen.is_empty() {
                            t("General").into_owned()
                        } else {
                            chosen.clone()
                        },
                        240.,
                        move |mut menu, _, _| {
                            for f in std::iter::once(String::new()).chain(beta.iter().cloned()) {
                                let v = view.clone();
                                let label = if f.is_empty() {
                                    t("General").into_owned()
                                } else {
                                    f.clone()
                                };
                                menu = menu.item(
                                    SelectItem::new(label).checked(f == chosen).on_click(
                                        move |_, _, cx| {
                                            let f = f.clone();
                                            let _ = v.update(cx, |this, cx| {
                                                this.feature = f;
                                                cx.notify();
                                            });
                                        },
                                    ),
                                );
                            }
                            menu
                        },
                    )),
            );
        }

        let form = layout::form_panel()
            .child(layout::field(
                &p,
                "bug-title",
                Some(t("Title").into_owned().into()),
                &self.title,
                Some(120),
                window,
                cx,
            ))
            .child(area_field(
                &p,
                t("What happened?").into_owned(),
                &self.description,
                window,
                cx,
            ))
            .child(area_field(
                &p,
                t("Steps to reproduce").into_owned(),
                &self.steps,
                window,
                cx,
            ))
            .child(
                hrow()
                    .w_full()
                    .gap(px(16.))
                    .child(div().flex_1().child(area_field(
                        &p,
                        t("Expected").into_owned(),
                        &self.expected,
                        window,
                        cx,
                    )))
                    .child(div().flex_1().child(area_field(
                        &p,
                        t("Actual").into_owned(),
                        &self.actual,
                        window,
                        cx,
                    ))),
            )
            .child(layout::field(
                &p,
                "bug-device",
                Some(t("Device (optional)").into_owned().into()),
                &self.device,
                None,
                window,
                cx,
            ));
        let pick_view = view.clone();
        let what = section(t("What happened?")).child(form).row(
            row(
                "bug-shots",
                tn(
                    "Screenshots (up to {MAX_SHOTS})",
                    &[("MAX_SHOTS", &MAX_SHOTS.to_string())],
                ),
            )
            .icon(L::Image)
            .description(if self.shots.is_empty() {
                String::new()
            } else {
                tx("Chosen: {0}", &[&self.shots.len().to_string()])
            })
            .control(
                parts::button(&p, "bug-shots-b", t("Choose images"), Variant::Tonal).on_click(
                    move |_, w, cx| {
                        let _ = pick_view.update(cx, |this, cx| this.pick(w, cx));
                    },
                ),
            ),
        );

        let mut col = v_flex()
            .w_full()
            .gap(px(32.))
            .child(kind_sec.render(&p))
            .child(what.render(&p));
        if let Some(e) = &self.error {
            col = col.child(start(div().text_size(px(13.)).text_color(p.danger)).child(e.clone()));
        }
        if self.sent {
            col = col.child(
                hrow()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(p.success)
                    .child(
                        div()
                            .flex_none()
                            .size(px(16.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().size(px(6.)).rounded_full().bg(p.success)),
                    ) // (lane sweep) status dot
                    .child(crate::ui::dir_text::says(t(
                        "Thanks! Your report was sent. Reviewers will look at it.",
                    ))),
            );
        }
        let submit_view = view.clone();
        col = col.child(
            hrow().map(crate::ui::kit::justify_row_end).child(
                parts::button(
                    &p,
                    "bug-send",
                    if self.busy {
                        t("Sending…")
                    } else {
                        t("Send report")
                    },
                    Variant::Filled,
                )
                .h(px(36.))
                .px(px(16.))
                .when(self.busy, |d| d.opacity(0.5))
                .on_click(move |_, w, cx| {
                    let _ = submit_view.update(cx, |this, cx| this.submit(w, cx));
                }),
            ),
        );

        let mut mine = section(t("My reports"));
        let list = self
            .mine
            .value()
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if list.is_empty() {
            mine = mine.row(row("bug-none", t("You haven't sent any reports yet.")).icon(L::Inbox));
        }
        for r in &list {
            let id = kit::s(r, "_id");
            let mut desc = kit::long_date(kit::ms(&r["created_at"]).unwrap_or(0));
            if let Some(note) = r["reviewer_note"].as_str().filter(|n| !n.is_empty()) {
                desc.push_str(&format!(" · “{note}”"));
            }
            let verified = r["verified"].as_bool() == Some(true);
            mine = mine.row(
                row(
                    SharedString::from(format!("bug-{id}")),
                    kit::s(r, "title").to_owned(),
                )
                .icon(if kit::s(r, "kind") == "Security" {
                    L::Lock
                } else {
                    L::Bug
                })
                .description(desc)
                .control(kit::pill(
                    &p,
                    status_label(kit::s(r, "status")),
                    verified.then_some(p.accent),
                )),
            );
        }
        col.child(mine.render(&p))
    }
}
