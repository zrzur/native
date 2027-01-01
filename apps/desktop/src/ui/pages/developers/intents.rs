//! (lane devportal) `settings/user/bots/PrivilegedIntents.tsx` with
//! `useIntentsApi` (`ViewBot.tsx`), shown in the bot's Bot tab under
//! Connection.
//!
//! A switch is saved the moment it is flipped; the row shows the saved
//! state the server answers with (read back after every save), never only
//! what was clicked.

use gpui::{
    Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::verification::directed;
use crate::state::AppState;
use crate::ui::home_kit as kit;
use crate::ui::settings::parts::{self, Variant, row, section};

/// `PRIVILEGED_INTENTS`
pub const MESSAGE_CONTENT: i64 = 1 << 10;
pub const SERVER_MEMBERS: i64 = 1 << 11;
pub const PRESENCE: i64 = 1 << 12;

/// The intents' names, in the web's order, for a mask (`intentNames`).
pub fn intent_names(mask: i64) -> String {
    [
        (MESSAGE_CONTENT, t("Message content")),
        (SERVER_MEMBERS, t("Server members")),
        (PRESENCE, t("Presence")),
    ]
    .into_iter()
    .filter(|(bit, _)| mask & bit != 0)
    .map(|(_, name)| name.into_owned())
    .collect::<Vec<_>>()
    .join(", ")
}

struct Intent {
    bit: i64,
    icon: L,
    title: &'static str,
    text: &'static str,
}

/// `INTENTS`
const INTENTS: [Intent; 3] = [
    Intent {
        bit: MESSAGE_CONTENT,
        icon: L::MessageSquareText,
        title: "Message content",
        text: "Read the text, embeds and files of messages that don't mention the bot.",
    },
    Intent {
        bit: SERVER_MEMBERS,
        icon: L::UsersRound,
        title: "Server members",
        text: "See members join, leave and change, and load the member list.",
    },
    Intent {
        bit: PRESENCE,
        icon: L::Activity,
        title: "Presence",
        text: "See who is online and their status.",
    },
];

pub struct IntentsPanel {
    state: Entity<AppState>,
    bot_id: String,
    /// what the server saved; `None` until read
    intents: Option<i64>,
    load_error: Option<String>,
    /// the bit being saved
    saving: Option<i64>,
    error: Option<String>,
    saved: Option<String>,
    /// saved, but the read-back failed: (error, the intent's bit)
    unread: Option<(String, Option<i64>)>,
}

impl IntentsPanel {
    pub fn new(
        state: Entity<AppState>,
        bot_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // debug: `intents-flip <bit>` (1024 message content, 2048 members, 4096 presence)
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, _, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev
                    && cmd.name == "intents-flip"
                    && let Ok(bit) = cmd.arg.trim().parse::<i64>()
                {
                    this.flip(bit, cx);
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            bot_id,
            intents: None,
            load_error: None,
            saving: None,
            error: None,
            saved: None,
            unread: None,
        };
        this.load(cx);
        this
    }

    /// `load`: `GET /bots/{id}` → `bot.privileged_intents`
    fn load(&mut self, cx: &mut Context<Self>) {
        self.load_error = None;
        let bot = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.fetch_bot(&bot).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => this.intents = Some(read_intents(&v)),
                    Err(e) => this.load_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `flip`: the intended mask from what the server saved, then read back.
    fn flip(&mut self, bit: i64, cx: &mut Context<Self>) {
        let Some(current) = self.intents else { return };
        if self.saving.is_some() || self.unread.is_some() {
            return;
        }
        self.saving = Some(bit);
        self.error = None;
        self.saved = None;
        cx.notify();
        let intended = if current & bit != 0 {
            current & !bit
        } else {
            current | bit
        };
        let bot = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                api.edit_bot(&bot, &json!({ "privileged_intents": intended }))
                    .await
            },
            move |this: &mut Self, r, cx| match r {
                Ok(_) => this.read_back(Some(bit), cx),
                Err(e) => {
                    this.error = Some(e);
                    this.saving = None;
                    cx.notify();
                }
            },
        );
    }

    /// `readBack`: the screen shows what is stored, not what was sent.
    fn read_back(&mut self, bit: Option<i64>, cx: &mut Context<Self>) {
        self.unread = None;
        let bot = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.fetch_bot(&bot).await },
            move |this: &mut Self, r, cx| {
                this.saving = None;
                match r {
                    Ok(v) => {
                        let value = read_intents(&v);
                        this.intents = Some(value);
                        if let Some(intent) = bit.and_then(|b| INTENTS.iter().find(|i| i.bit == b))
                        {
                            let name = t(intent.title).into_owned();
                            let key = if value & intent.bit != 0 {
                                "Saved: {0} is on. It counts from the bot's next connection."
                            } else {
                                "Saved: {0} is off. It counts from the bot's next connection."
                            };
                            this.saved = Some(zrzur_i18n::t_args(
                                key,
                                &[("0", zrzur_i18n::Arg::Str(name.into()))],
                            ));
                        }
                    }
                    Err(e) => this.unread = Some((e, bit)),
                }
                cx.notify();
            },
        );
    }
}

fn read_intents(v: &Value) -> i64 {
    v.get("bot")
        .and_then(|b| b.get("privileged_intents"))
        .or_else(|| v.get("privileged_intents"))
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

impl Render for IntentsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let mut sec = section(t("Privileged intents").into_owned()).description(directed(&t(
            "Turn on only what your bot needs. A change applies from the bot's next connection.",
        )));
        if let Some(e) = self.load_error.clone() {
            let this = cx.entity().downgrade();
            sec = sec.row(
                row(
                    "intents-load-failed",
                    t("Couldn't load the saved intents.").into_owned(),
                )
                .icon(L::TriangleAlert)
                .description(e)
                .control(
                    parts::button(
                        &p,
                        "intents-retry",
                        t("Try again").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| v.load(cx));
                    }),
                ),
            );
        } else {
            let locked = self.intents.is_none() || self.saving.is_some() || self.unread.is_some();
            for intent in &INTENTS {
                let on = self.intents.unwrap_or(0) & intent.bit != 0;
                let state_text = if self.intents.is_none() {
                    t("Loading…")
                } else if self.saving == Some(intent.bit) {
                    t("Saving…")
                } else if on {
                    t("On (saved)")
                } else {
                    t("Off (saved)")
                };
                let bit = intent.bit;
                let t1 = cx.entity().downgrade();
                let t2 = cx.entity().downgrade();
                let toggle = parts::toggle(
                    &p,
                    SharedString::from(format!("intent-toggle-{bit}")),
                    on,
                    move |_, _, cx| {
                        let _ = t1.update(cx, |v, cx| v.flip(bit, cx));
                    },
                );
                sec = sec.row(
                    row(
                        SharedString::from(format!("intent-{bit}")),
                        t(intent.title).into_owned(),
                    )
                    .icon(intent.icon)
                    .description_el(
                        v_flex()
                            .child(crate::ui::dir_text::says(&t(intent.text)))
                            .child(
                                // `State`: block, 4px above, 12/600, success when on
                                div()
                                    .mt(px(4.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if on { p.success } else { p.fg_muted })
                                    .child(state_text.into_owned()),
                            ),
                    )
                    .on_click(move |_, cx| {
                        let _ = t2.update(cx, |v, cx| v.flip(bit, cx));
                    })
                    .control(if locked {
                        div().opacity(0.5).child(toggle)
                    } else {
                        div().child(toggle)
                    }),
                );
            }
        }
        let mut col = v_flex().w_full().gap(px(8.)).child(sec.render(&p));
        if let Some(s) = self.saved.clone() {
            col = col.child(edge_line(&p, false, div().child(s)));
        }
        if let Some((e, bit)) = self.unread.clone() {
            let this = cx.entity().downgrade();
            col = col.child(edge_line(
                &p,
                true,
                parts::hrow()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(crate::ui::dir_text::says(t(
                        "Saved, but couldn't read it back. The switches may be out of date.",
                    )))
                    .child(e)
                    .child(
                        parts::button(
                            &p,
                            "intents-readback",
                            t("Try again").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| v.read_back(bit, cx));
                        }),
                    ),
            ));
        }
        if let Some(e) = self.error.clone() {
            col = col.child(edge_line(
                &p,
                true,
                div().child(format!(
                    "{} {e}",
                    t("Not saved. The switch shows what is saved.")
                )),
            ));
        }
        col
    }
}

/// `Status` (`role=status|alert`): the text with a 4px edge at the start.
pub fn edge_line(
    p: &crate::theme::Palette,
    error: bool,
    content: impl IntoElement,
) -> gpui::AnyElement {
    // a free line beside the text, not a card's edge: round ends, no square corners
    let edge =
        div()
            .flex_none()
            .w(px(4.))
            .rounded(px(2.))
            .bg(if error { p.danger } else { p.success });
    let body = kit::start(div())
        .flex_1()
        .min_w_0()
        .p(px(12.))
        .text_size(px(13.))
        .text_color(p.fg_secondary)
        .child(content);
    // `hrow` puts the edge on the right in Arabic
    parts::hrow()
        .w_full()
        .items_stretch()
        .child(edge)
        .child(body)
        .into_any_element()
}
