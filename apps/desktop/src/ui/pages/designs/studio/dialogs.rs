//! (lane studio) The studio's windows: delete many (`StudioHome`), specs and
//! templates with `SpecFacts` (`StudioHome`), withdraw and delete one
//! (`StudioDesign`). Each reads the studio as it is and closes itself when
//! the studio says its work is done (`close_asks`).

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::{Arg, t};

use super::parts::{self, num, s};
use super::{Studio, home};
use crate::ui::home_kit::{self as kit, hrow, tok};
use crate::ui::kit::{Button, ButtonSize, ButtonVariant};
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

#[derive(Clone, PartialEq)]
pub enum Ask {
    Specs,
    DeleteMany,
    Withdraw(String),
    Delete(String),
}

pub struct StudioAsk {
    studio: Entity<Studio>,
    ask: Ask,
    seen: u64,
    _watch: gpui::Subscription,
}

/// Opens one of the studio's windows (after the current update, so the
/// studio can be read).
pub fn open(window: &mut Window, cx: &mut App, studio: WeakEntity<Studio>, ask: Ask) {
    window.defer(cx, move |window, cx| {
        let Some(studio) = studio.upgrade() else {
            return;
        };
        let seen = studio.read(cx).close_asks;
        let size = if ask == Ask::Specs {
            Size::Lg
        } else {
            Size::Sm
        };
        let waits = ask != Ask::Specs;
        let view = cx.new(|cx| {
            let watch = cx.observe_in(
                &studio,
                window,
                |this: &mut StudioAsk, studio, window, cx| {
                    if studio.read(cx).close_asks != this.seen {
                        this.seen = studio.read(cx).close_asks;
                        frame::close(window, cx);
                    }
                    cx.notify();
                },
            );
            StudioAsk {
                studio: studio.clone(),
                ask,
                seen,
                _watch: watch,
            }
        });
        // a list to read closes with a press outside; a question waits for its answer
        frame::open(window, cx, size, waits, view);
    });
}

/// `SpecFacts`: what a type asks of its file, in numbers.
pub fn spec_facts(kind: &str, limits: Option<&Value>) -> AnyElement {
    let (w, h, base_bytes, must_move, base_secs) = match kind {
        "nameplates" => (1024, 192, 2_500_000, false, 12.),
        "effects" => (576, 1024, 2_000_000, true, 4.),
        "frames" => (800, 1020, 2_500_000, false, 0.),
        _ => (1024, 1024, 2_500_000, false, 12.),
    };
    let lim = |k: &str| limits.and_then(|l| l.get(k)).and_then(Value::as_f64);
    let bytes = if limits.is_some() {
        if kind == "effects" {
            lim("effect_max_bytes").unwrap_or(2_000_000.)
        } else {
            lim("max_bytes").unwrap_or(2_500_000.)
        }
    } else {
        base_bytes as f64
    };
    let secs = if limits.is_some() {
        if kind == "effects" {
            lim("effect_max_duration_ms").unwrap_or(4_000.) / 1000.
        } else {
            lim("max_duration_ms").unwrap_or(12_000.) / 1000.
        }
    } else {
        base_secs
    };
    let one = |v: f64| {
        let r = (v * 10.).round() / 10.;
        if r.fract() == 0. {
            num(r as i64)
        } else {
            zrzur_i18n::current().format_number(Arg::Float(r))
        }
    };
    let format = match kind {
        "frames" => t("PNG, animated PNG, WebP or GIF, with a transparent background"),
        _ if must_move => t("Animated PNG, GIF or WebP"),
        _ => t("PNG, animated PNG, GIF or WebP"),
    };
    let animation = match kind {
        "frames" => zrzur_i18n::t_args(
            "Allowed, any length, up to {FRAME_MAX_FRAMES} frames. People who turn motion off see it as a still picture.",
            &[("FRAME_MAX_FRAMES", Arg::Int(240))],
        ),
        _ if must_move => crate::ui::tf(
            "Plays once, up to {0} seconds, no flashing",
            &[kit::s(one(secs))],
        ),
        _ => crate::ui::tf("Optional, up to {0} seconds", &[kit::s(one(secs))]),
    };
    let safe = match kind {
        "decorations" => t("Leave the middle two thirds clear for the avatar"),
        "nameplates" => t("16 px are cropped at the top and bottom"),
        "frames" => t("Keep the card clear 20 px in from its edge"),
        _ => t("Keep at least half of each frame transparent"),
    };
    let text = |s: String| parts::says(s);
    parts::spec_list(vec![
        (
            t("Size").into_owned(),
            div().child(format!("{w} × {h} px")).into_any_element(),
            None,
        ),
        (t("Format").into_owned(), text(format.into_owned()), None),
        (
            t("File size").into_owned(),
            text(crate::ui::tf(
                "Up to {0} MB",
                &[kit::s(one(bytes / 1_000_000.))],
            )),
            None,
        ),
        (t("Animation").into_owned(), text(animation), None),
        (t("Safe area").into_owned(), text(safe.into_owned()), None),
    ])
}

/// `downloadFrameKit`: the kit is served by the web app under `frame-kit/`.
fn frame_kit(studio: &Studio, cx: &mut App) {
    let base = studio
        .state
        .read(cx)
        .config
        .as_ref()
        .map(|c| c.app.trim_end_matches('/').to_owned())
        .unwrap_or_default();
    if base.starts_with("https://") || base.starts_with("http://") {
        cx.open_url(&format!("{base}/frame-kit/zrzur-frame-kit.zip"));
    }
}

impl StudioAsk {
    fn specs(&self, cx: &mut Context<Self>) -> Frame {
        let studio = self.studio.read(cx);
        let limits = studio.limits();
        let kinds = home::kinds(studio, cx);
        let weak = self.studio.downgrade();
        let cards: Vec<AnyElement> = kinds
            .into_iter()
            .map(|kind| {
                let w = weak.clone();
                let button: AnyElement = if kind == "frames" {
                    Button::new("studio-specs-frame-kit")
                        .variant(ButtonVariant::Tonal)
                        .size(ButtonSize::Sm)
                        .icon("download-simple")
                        .label(t("Frame kit").into_owned())
                        .on_click(move |_, _, cx| {
                            if let Some(s) = w.upgrade() {
                                s.update(cx, |v, cx| frame_kit(v, cx));
                            }
                        })
                        .into_any_element()
                } else {
                    // the template pictures are drawn on a canvas on the web
                    // (`studioTemplates.ts`): not native yet, so no button
                    // that does nothing (inv/studio.md)
                    div().into_any_element()
                };
                let guide = (kind == "frames").then(|| {
                    let w = weak.clone();
                    Button::new("studio-specs-frame-guide")
                        .variant(ButtonVariant::Text)
                        .size(ButtonSize::Sm)
                        .icon("books")
                        .label(t("How to design a frame").into_owned())
                        .on_click(move |_, window, cx| {
                            frame::close(window, cx);
                            if let Some(s) = w.upgrade() {
                                s.update(cx, |v, cx| v.frame_guide(cx));
                            }
                        })
                });
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .p(px(16.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(tok::border_subtle())
                    .child(
                        hrow()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(12.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_primary())
                                    .child(parts::kind_word(kind)),
                            )
                            .child(button),
                    )
                    .child(spec_facts(kind, limits.as_ref()))
                    .children(guide)
                    .into_any_element()
            })
            .collect();
        Frame::new("studio-specs").title(t("Specs and templates").into_owned()).action(Action::close()).child(
            v_flex()
                .id("studio-specs-body")
                .gap(px(16.))
                .child(div().text_size(px(14.)).line_height(px(22.)).text_color(tok::fg_secondary()).child(parts::says(t(
                    "Templates are guides: draw on a copy, then export without the guide marks.",
                ))))
                .children(cards),
        )
    }

    fn delete_many(&self, cx: &mut Context<Self>) -> Frame {
        let studio = self.studio.read(cx);
        let items = home::picked_items(studio);
        let worn: i64 = items
            .iter()
            .filter(|i| s(i, "status") == "Published")
            .map(parts::popularity)
            .sum();
        let removing = studio.removing;
        let failed = studio.remove_failed;
        let weak = self.studio.downgrade();
        let n = items.len() as i64;
        Frame::new("studio-delete-picked-dialog")
            .title(crate::ui::tf("{0, plural, one {Delete # design for good?} other {Delete # designs for good?}}", &[kit::n(n)]))
            .disabled(removing.is_some())
            .action(Action::cancel())
            .action(Action::new(t("Delete for good").into_owned()).variant(ActionVariant::Destructive).loading(removing.is_some()).on_click(move |_, cx| {
                if let Some(s) = weak.upgrade() {
                    s.update(cx, |v, cx| home::remove_picked(v, cx));
                }
            }))
            .child(
                v_flex()
                    .gap(px(8.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(parts::says(t(
                        "They and their images are deleted for good. They leave Designs, and everyone wearing them loses them. This can't be undone.",
                    )))
                    .when(worn > 0, |d| {
                        d.child(parts::says(crate::ui::tf("{0, plural, one {# person wears them now.} other {# people wear them now.}}", &[kit::n(worn)])))
                    })
                    .children(removing.map(|(done, total)| {
                        parts::says(crate::ui::tf("Deleting {0} of {1}…", &[kit::s(num(done as i64)), kit::s(num(total as i64))]))
                    }))
                    .when(failed > 0 && removing.is_none(), |d| {
                        d.child(div().text_color(tok::danger()).child(parts::says(crate::ui::tf(
                            "{0, plural, one {# design couldn't be deleted. Try again.} other {# designs couldn't be deleted. Try again.}}",
                            &[kit::n(failed as i64)],
                        ))))
                    }),
            )
    }

    fn withdraw(&self, id: &str, cx: &mut Context<Self>) -> Frame {
        let studio = self.studio.read(cx);
        let busy = studio.busy;
        let error = studio.error.clone();
        let weak = self.studio.downgrade();
        let id = id.to_owned();
        Frame::new("studio-withdraw-dialog")
            .title(t("Withdraw this design?").into_owned())
            .disabled(busy)
            .action(Action::cancel())
            .action(Action::new(t("Withdraw").into_owned()).variant(ActionVariant::Primary).loading(busy).on_click(move |_, cx| {
                if let Some(s) = weak.upgrade() {
                    let id = id.clone();
                    s.update(cx, |v, cx| v.run_action("archive", id, cx));
                }
            }))
            .child(
                v_flex()
                    .text_size(px(14.))
                    .text_color(tok::fg_secondary())
                    .child(parts::says(t("It leaves Designs and everyone wearing it at once. We keep the file with your account, so you can take it back as a draft later.")))
                    .children(error.map(|e| div().mt(px(12.)).text_size(px(13.)).line_height(px(20.)).text_color(tok::danger()).child(e))),
            )
    }

    fn delete(&self, id: &str, cx: &mut Context<Self>) -> Frame {
        let studio = self.studio.read(cx);
        let busy = studio.busy;
        let failure = studio.delete_failure.clone();
        let worn = studio.find(id).map(parts::popularity).unwrap_or(0);
        let weak = self.studio.downgrade();
        let id = id.to_owned();
        Frame::new("studio-delete-dialog")
            .title(t("Delete this design for good?").into_owned())
            .disabled(busy)
            .action(Action::cancel())
            .action(Action::new(t("Delete").into_owned()).variant(ActionVariant::Destructive).loading(busy).on_click(move |_, cx| {
                if let Some(s) = weak.upgrade() {
                    let id = id.clone();
                    s.update(cx, |v, cx| {
                        v.delete_failure = None;
                        v.run_action("delete", id, cx)
                    });
                }
            }))
            .child(
                v_flex()
                    .gap(px(8.))
                    .text_size(px(14.))
                    .text_color(tok::fg_secondary())
                    .child(parts::says(t(
                        "The design and its image are deleted for good. It leaves Designs, and everyone wearing it loses it. This can't be undone; download your copy first if you want to keep it.",
                    )))
                    .when(worn > 0, |d| {
                        d.child(parts::says(crate::ui::tf("{0, plural, one {# person has used this design.} other {# people have used this design.}}", &[kit::n(worn)])))
                    })
                    .children(failure.map(|e| div().mt(px(4.)).text_size(px(13.)).line_height(px(20.)).text_color(tok::danger()).child(e))),
            )
    }
}

impl Render for StudioAsk {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.ask.clone() {
            Ask::Specs => self.specs(cx),
            Ask::DeleteMany => self.delete_many(cx),
            Ask::Withdraw(id) => self.withdraw(&id, cx),
            Ask::Delete(id) => self.delete(&id, cx),
        }
    }
}
