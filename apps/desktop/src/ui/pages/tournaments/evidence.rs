//! (lane tourney) Screenshots with a match report (`MatchView`'s evidence):
//! up to four pictures uploaded to the `attachments` bucket before the
//! report goes out, and the pictures of each report shown under its line.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, ObjectFit, SharedString, Window, div, img, px};
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::super::super::home_kit::{self as kit, hrow, tok};
use super::super::super::settings::parts::{self as sp, Variant};
use super::data;
use super::detail::Detail;
use super::parts;

/// `MAX_EVIDENCE`
pub const MAX_EVIDENCE: usize = 4;

/// PNG, JPEG or WebP, as the web's file input accepts
fn picture_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

impl Detail {
    /// "Add screenshots": the system's file picker, several at once.
    pub(super) fn pick_evidence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Add screenshots").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |v, cx| {
                    for path in paths {
                        v.add_evidence(path, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// `addEvidence`: one file to the file server; its id joins the report.
    pub(super) fn add_evidence(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        if self.mv.evidence.len() + self.mv.uploading >= MAX_EVIDENCE {
            return;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let Some(kind) = picture_type(&bytes) else {
            return;
        };
        let Some(base) = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
        else {
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "screenshot".into());
        self.mv.uploading += 1;
        self.mv.error = None;
        cx.notify();
        let label = name.clone();
        data::fetch(
            &self.state,
            cx,
            move |api| async move {
                api.upload(&base, "attachments", &name, &bytes, kind)
                    .await
                    .map(Value::String)
            },
            move |v: &mut Self, r, cx| {
                v.mv.uploading = v.mv.uploading.saturating_sub(1);
                match r {
                    Ok(Value::String(id)) => v.mv.evidence.push((id, label)),
                    Ok(_) => {}
                    Err(e) => v.mv.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// The ids sent with the report
    pub(super) fn evidence_ids(&self) -> Value {
        json!(
            self.mv
                .evidence
                .iter()
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>()
        )
    }

    /// `Field` "Screenshots (optional)": the button, the note, the files picked.
    pub(super) fn render_evidence_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let uploading = self.mv.uploading > 0;
        let full = self.mv.evidence.len() >= MAX_EVIDENCE;
        let mut files = v_flex().gap(px(4.)).text_size(px(13.));
        for (id, name) in &self.mv.evidence {
            let (this, id) = (this.clone(), id.clone());
            files = files.child(
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .child(kit::icon("image", 14., tok::icon_neutral()))
                    .child(
                        kit::start(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap(),
                        )
                        .child(crate::ui::dir_text::auto_one(name.clone())),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("evidence-remove-{id}")))
                            .flex_none()
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(tok::nav_hover()))
                            .on_click(move |_, _, cx| {
                                let _ = this.update(cx, |v, cx| {
                                    v.mv.evidence.retain(|(x, _)| *x != id);
                                    cx.notify();
                                });
                            })
                            // the web's `x`; a bin here (no cross shapes, Maher 2026-12-11)
                            .child(parts::any_icon("trash", 14., tok::fg_secondary())),
                    ),
            );
        }
        let label = if uploading {
            t("Uploading…")
        } else {
            t("Add screenshots")
        }
        .into_owned();
        v_flex()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_secondary())
                    .child(t("Screenshots (optional)").into_owned()),
            )
            .child(
                v_flex()
                    // `align-items: flex-start`: the start side, the right one in Arabic
                    .when(!crate::ui::is_rtl(), |d| d.items_start())
                    .when(crate::ui::is_rtl(), |d| d.items_end())
                    .gap(px(8.))
                    .child(
                        sp::button(&p, "report-add-files", label, Variant::Tonal)
                            .when(uploading || full, |b| b.opacity(0.5))
                            .on_click(move |_, window, cx| {
                                if uploading || full {
                                    return;
                                }
                                let _ = this.update(cx, |v, cx| v.pick_evidence(window, cx));
                            }),
                    )
                    .child(div().text_size(px(12.)).text_color(tok::fg_muted()).child(
                        crate::ui::dir_text::says(kit::plain(&zrzur_i18n::t_args(
                            "Up to {MAX_EVIDENCE}. They help a referee if the reports differ.",
                            &[("MAX_EVIDENCE", (MAX_EVIDENCE as i64).into())],
                        ))),
                    )),
            )
            .when(!self.mv.evidence.is_empty(), |d| d.child(files))
            .into_any_element()
    }
}

/// `Shots`: a report's pictures, 96 × 64, each opens full size in the browser.
pub fn shots(state: &crate::state::AppState, report: &Value) -> Option<AnyElement> {
    let list = report
        .get("evidence")
        .and_then(Value::as_array)
        .filter(|l| !l.is_empty())?;
    let mut row = div()
        .w_full()
        .flex()
        .flex_wrap()
        .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
        .gap(px(8.));
    for (i, file) in list.iter().enumerate() {
        let Some(url) = kit::file_url_of(state, file, "attachments") else {
            continue;
        };
        let open = url.clone();
        row = row.child(
            div()
                .id(SharedString::from(format!("evidence-{i}-{url}")))
                .cursor_pointer()
                .on_click(move |_, _, cx| cx.open_url(&open))
                .child(
                    img(url)
                        .w(px(96.))
                        .h(px(64.))
                        .object_fit(ObjectFit::Cover)
                        .rounded(px(6.))
                        .border_1()
                        .border_color(tok::border_subtle()),
                ),
        );
    }
    Some(row.into_any_element())
}
