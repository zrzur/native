//! (lane gaps) `src/interface/VoiceSignIn.tsx`: `/voice-sign-in?code=…`
//! (`zrzur://voice-sign-in?code=…` for this app). Zrzur Voice (or another
//! Zrzur app on this computer) asks to be signed in with this account.
//! Allow gives it a session of its own; nothing of this session is shared
//! with it. The parts are the consent dialogs' (`consentParts`).
//!
//! The web's Zrzur Voice mark sits on a raised square; here the headphones
//! stand alone (Maher's rule: no icons inside a coloured box).

use gpui::{
    App, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::frame::{self, Action, ActionVariant, Frame, Size};
use crate::state::AppState;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::settings::parts::hrow;
use crate::ui::{arg, colors, tf};

/// What the dialog shows.
enum Step {
    /// no code, or the server does not know it (any more)
    Expired,
    Loading,
    /// `{ name, same_network }` of the waiting request
    Ask {
        name: String,
        same_network: bool,
    },
    Done,
}

pub struct VoiceSignIn {
    state: Entity<AppState>,
    code: Option<String>,
    step: Step,
    busy: bool,
    error: Option<String>,
}

/// `handoffCode`: only a code as the server makes them (24 of
/// `A-Za-z0-9_-`); anything else is never sent.
pub fn code_of(query: &str) -> Option<String> {
    zrzur_logic::text::voice_sign_in_code::handoff_code(query)
}

/// Opens the page's dialog for `code` (None: "This request has expired").
pub fn open(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    code: Option<String>,
) -> Entity<VoiceSignIn> {
    let view = cx.new(|cx| VoiceSignIn::new(state.clone(), code, window, cx));
    frame::open(window, cx, Size::Sm, false, view.clone());
    view
}

impl VoiceSignIn {
    fn new(
        state: Entity<AppState>,
        code: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let step = if code.is_some() {
            Step::Loading
        } else {
            Step::Expired
        };
        if let Some(code) = code.clone() {
            super::call(
                &state,
                window,
                cx,
                move |api| async move { api.handoff_info(&code).await },
                |this: &mut Self, r, _, cx| {
                    this.step = match r {
                        Ok(v) => Step::Ask {
                            name: v
                                .get("name")
                                .and_then(|n| n.as_str())
                                .unwrap_or_default()
                                .to_owned(),
                            same_network: v
                                .get("same_network")
                                .and_then(|s| s.as_bool())
                                .unwrap_or(false),
                        },
                        Err(_) => Step::Expired,
                    };
                    cx.notify();
                },
            );
        }
        Self {
            state,
            code,
            step,
            busy: false,
            error: None,
        }
    }

    /// `allow`
    fn allow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(code) = self.code.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.handoff_allow(&code).await },
            |this: &mut Self, r, _, cx| {
                this.busy = false;
                match r {
                    Ok(()) => this.step = Step::Done,
                    Err(_) => {
                        this.error = Some(
                            t("This request has expired. Start again in Zrzur Voice.").into_owned(),
                        )
                    }
                }
                cx.notify();
            },
        );
    }
}

/// `Who`: a column, centred, 4 apart.
fn who() -> gpui::Div {
    v_flex()
        .w_full()
        .min_w_0()
        .items_center()
        .gap(px(4.))
        .text_center()
}

/// `BotName`: 20/28, bold.
fn headline(s: impl Into<SharedString>, color: gpui::Hsla) -> gpui::Div {
    div()
        .text_size(px(20.))
        .line_height(px(28.))
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(s.into())
}

/// `Lead`: 14/20 secondary.
fn lead(s: impl IntoElement, color: gpui::Hsla) -> gpui::Div {
    div()
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(color)
        .child(s)
}

/// `Hint`: 12/16 muted.
fn hint(s: impl IntoElement, color: gpui::Hsla) -> gpui::Div {
    div()
        .w_full()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(color)
        .child(s)
}

impl Render for VoiceSignIn {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let says = crate::ui::dir_text::says;
        match &self.step {
            Step::Expired => Frame::new("voice-sign-in")
                .child(
                    who()
                        .child(Icon::new(L::TriangleAlert).size(px(28.)).text_color(p.fg_secondary))
                        .child(headline(t("This request has expired").into_owned(), p.fg_primary))
                        .child(lead(
                            says(t("Requests last five minutes and work once. Choose “Continue with Zrzur” in Zrzur Voice again.")),
                            p.fg_secondary,
                        )),
                )
                .action(Action::close()),
            Step::Loading => Frame::new("voice-sign-in").child(lead(SharedString::from(t("Loading…").into_owned()), p.fg_secondary)),
            Step::Done => Frame::new("voice-sign-in")
                .child(
                    who()
                        .child(Icon::new(L::Headphones).size(px(28.)).text_color(p.success))
                        .child(headline(t("You're signed in to Zrzur Voice").into_owned(), p.fg_primary))
                        .child(lead(says(t("You can go back to Zrzur Voice now.")), p.fg_secondary)),
                )
                .action(Action::new(t("Done").into_owned()).variant(ActionVariant::Primary)),
            Step::Ask { name, same_network } => {
                let same_network = *same_network;
                let s = self.state.read(cx);
                let me = s.store.me.clone().unwrap_or_default();
                let me_name = crate::ui::people::name_in(&s.store, &me, None);
                let face = avatar(user_avatar(s, &me, None), 64., &p, None);
                let dots = hrow()
                    .gap(px(5.))
                    .children([1.0f32, 0.7, 0.45].map(|o| div().size(px(5.)).rounded_full().bg(p.accent.opacity(0.7 * o))));
                // `Pair`: Zrzur Voice's mark beside your picture
                let pair = hrow()
                    .w_full()
                    .justify_center()
                    .items_center()
                    .gap(px(16.))
                    .pt(px(8.))
                    .child(div().size(px(64.)).flex().items_center().justify_center().child(Icon::new(L::Headphones).size(px(34.)).text_color(p.accent)))
                    .child(dots)
                    .child(face);
                // the headline is fixed: the name below is chosen by whoever
                // asked, so it never stands in for the program
                let body = v_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(16.))
                    .child(pair)
                    .child(
                        who()
                            .child(headline("Zrzur Voice", p.fg_primary))
                            .child(lead(crate::ui::dir_text::says(tf("wants to sign in as {0}", &[arg(me_name)])), p.fg_secondary))
                            .child(lead(crate::ui::dir_text::auto_line(format!("“{name}”")), p.fg_secondary)),
                    )
                    .child(hint(
                        says(if same_network {
                            t("Allow only if you just chose “Continue with Zrzur” in Zrzur Voice on this computer. It gets a sign-in of its own, which you can remove in Settings → Sessions.")
                        } else {
                            t("This request comes from another network. Open it on the computer where Zrzur Voice is running.")
                        }),
                        p.fg_muted,
                    ))
                    .when_some(self.error.clone(), |d, e| d.child(hint(crate::ui::dir_text::says(e), p.error)));
                let me_view = cx.entity();
                Frame::new("voice-sign-in")
                    .disabled(self.busy)
                    .child(body)
                    .action(Action::cancel())
                    .action(
                        Action::new(t("Allow").into_owned())
                            .variant(ActionVariant::Primary)
                            .disabled(self.busy || !same_network)
                            .loading(self.busy)
                            .on_click(move |window, cx| me_view.update(cx, |this, cx| this.allow(window, cx))),
                    )
            }
        }
    }
}
