//! (lane dmove) Settings › Connections, the Discord card, ported from the
//! web's `settings/user/connections/DiscordCard.tsx` (proposal 0047): a
//! member links Discord only to get their roles back in servers their
//! owner moved from Discord. Nothing shows on the profile; Zrzur reads the
//! roles once, keeps only their ids per moved server, and keeps no Discord
//! sign-in. The sign-in opens in the system browser and comes back to
//! `zrzur://app/connections/discord/return` (`pages::service_return`).
//!
//! "Your roles in servers moved from Discord" comes from
//! `GET /users/@me/discord_roles` (contract v1.2).

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement,
    StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::{t, t_args};

use crate::state::AppState;
use crate::ui::home_kit::tok;
use crate::ui::kit::icon::icon;
use crate::ui::settings::parts::{self, Variant, hrow};
use crate::ui::{arg, colors, tf};

const ORIGIN: &str = zrzur_core::routes_dmove::DISCORD_MOVE_ORIGIN;
const PRIVACY_URL: &str = "https://zrzur.com/legal/privacy#linked-accounts";
const NAME: &str = "Discord";

#[derive(Default)]
pub struct Card {
    /// the account after a change here (Some(Null): disconnected)
    account: Option<Value>,
    asking: bool,
    agreed: bool,
    busy: bool,
    stuck: bool,
    error: Option<String>,
    /// (v1.2) the moved servers and the roles brought there
    servers: Option<Vec<zrzur_core::types::discord_move::DiscordMemberServer>>,
    asked: bool,
}

fn load_servers(model: &Entity<Card>, state: &Entity<AppState>, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    model.update(cx, |m, cx| {
        m.asked = true;
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(async move { api.my_discord_roles().await }).await;
            let _ = this.update(cx, |m, _| {
                m.servers = Some(r.ok().and_then(Result::ok).unwrap_or_default())
            });
            let _ = cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    });
}

fn go(model: &Entity<Card>, state: &Entity<AppState>, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    model.update(cx, |m, cx| {
        m.busy = true;
        m.error = None;
        m.stuck = false;
        cx.spawn(async move |this, cx| {
            let r =
                crate::runtime::run(async move { api.start_connection("discord", ORIGIN).await })
                    .await;
            let _ = cx.update(|cx| {
                let _ = this.update(cx, |m, cx| {
                    m.busy = false;
                    match r {
                        Ok(Ok(v)) => match v["url"].as_str().filter(|u| {
                            u.starts_with("https://")
                                || crate::platform::update::is_loopback_http(u)
                        }) {
                            Some(url) => {
                                // its return link is accepted once, for a while
                                crate::ui::pages::service_return::started("discord", url);
                                super::open_discord(url, cx);
                            }
                            None => m.stuck = true,
                        },
                        Ok(Err(e)) => m.error = Some(crate::ui::modals::error_message(&e)),
                        Err(e) => m.error = Some(e.to_string()),
                    }
                });
                cx.refresh_windows();
            });
        })
        .detach();
    });
}

fn disconnect(model: &Entity<Card>, state: &Entity<AppState>, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    model.update(cx, |m, cx| {
        m.busy = true;
        m.error = None;
        cx.spawn(async move |this, cx| {
            let r =
                crate::runtime::run(async move { api.remove_connection("discord").await }).await;
            let _ = this.update(cx, |m, _| {
                m.busy = false;
                match r {
                    Ok(Ok(())) => {
                        m.account = Some(Value::Null);
                        m.servers = None;
                        m.asked = false;
                    }
                    Ok(Err(e)) => m.error = Some(crate::ui::modals::error_message(&e)),
                    Err(e) => m.error = Some(e.to_string()),
                }
            });
            let _ = cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    });
}

/// `Note`: 13/20 muted
fn note(s: impl AsRef<str>) -> AnyElement {
    div()
        .w_full()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_muted())
        .child(crate::ui::dir_text::says_wrap(s))
        .into_any_element()
}

fn error_line(s: impl AsRef<str>) -> AnyElement {
    div()
        .w_full()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::danger())
        .child(crate::ui::dir_text::says_wrap(s))
        .into_any_element()
}

/// `SignInStuck`
fn stuck_line() -> AnyElement {
    let s = tf(
        "{0}'s sign-in page did not open. If you use the Zrzur desktop app, install the latest version from <0>zrzur.com/download</0>, then try again.",
        &[arg(NAME)],
    );
    error_line(s.replace("<0>", "").replace("</0>", ""))
}

/// `Body`: the part under the row, 16 in
fn body(children: Vec<AnyElement>) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(12.))
        .px(px(16.))
        .pb(px(16.))
        .children(children)
        .into_any_element()
}

/// The Discord card for `entry` (`GET /users/@me/connections` → `discord`),
/// or None when the server does not list it.
pub fn card(
    state: &Entity<AppState>,
    entry: &Value,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if !entry.is_object() {
        return None;
    }
    let available = entry["available"].as_bool().unwrap_or(false);
    let model = window.use_keyed_state("dm-member-card", cx, |_, _| Card::default());
    let (over, asking, agreed, busy, stuck, error) = {
        let m = model.read(cx);
        (
            m.account.clone(),
            m.asking,
            m.agreed,
            m.busy,
            m.stuck,
            m.error.clone(),
        )
    };
    let account = over.unwrap_or_else(|| entry["account"].clone());
    let linked = account.is_object();
    let p = colors(cx);

    let title = account["display_name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|n| format!("\u{2068}{n}\u{2069}"));
    let description = if !available {
        t("Discord can't be linked on this server yet.")
    } else if linked {
        t("Linked. In servers moved from Discord, you get the roles you held there.")
    } else {
        t("Get your roles back in servers that moved here from Discord.")
    };
    let mut row = parts::row(
        "dm-member-row",
        title.unwrap_or_else(|| t("Not linked").into_owned()),
    )
    .icon_el(icon("users", 20., tok::icon_neutral()))
    .description(description.into_owned());
    if available && !linked && !asking {
        let m = model.clone();
        row = row.control(
            parts::row_button(
                &p,
                "dm-member-connect",
                tf("Connect {0}", &[arg(NAME)]),
                Variant::Filled,
            )
            .on_click(move |_, _, cx| {
                m.update(cx, |m, cx| {
                    m.asking = true;
                    cx.notify();
                });
                cx.refresh_windows();
            }),
        );
    }
    let mut sec = parts::section(NAME).row(row);

    if linked {
        if !model.read(cx).asked {
            load_servers(&model, state, cx);
        }
        let (m1, s1, m2, s2) = (model.clone(), state.clone(), model.clone(), state.clone());
        let mut c: Vec<AnyElement> = vec![];
        match model.read(cx).servers.clone() {
            Some(list) if !list.is_empty() => {
                c.push(note(t("Your roles in servers moved from Discord:")));
                let s = state.read(cx);
                for sv in list {
                    let colour = |id: &str| {
                        s.store
                            .servers
                            .get(&sv.server)
                            .and_then(|x| x.roles.get(id))
                            .and_then(|r| r.colour.as_deref())
                            .and_then(crate::ui::chat::css_colour)
                            .unwrap_or(tok::fg_muted())
                    };
                    let roles: AnyElement = if sv.roles.is_empty() {
                        div().text_size(px(13.)).text_color(tok::fg_muted()).child(crate::ui::dir_text::says(t("No role from there"))).into_any_element()
                    } else {
                        hrow()
                            .flex_wrap()
                            .gap(px(6.))
                            .children(sv.roles.iter().map(|r| {
                                hrow()
                                    .gap(px(6.))
                                    .px(px(8.))
                                    .h(px(24.))
                                    .rounded(px(999.))
                                    .border_1()
                                    .border_color(crate::ui::modals::frame::box_border())
                                    .bg(crate::ui::modals::frame::box_bg())
                                    .text_size(px(12.))
                                    .text_color(tok::fg_primary())
                                    .child(div().size(px(8.)).rounded_full().bg(colour(&r.id)))
                                    .child(crate::ui::dir_text::says_one(&r.name))
                            }))
                            .into_any_element()
                    };
                    c.push(
                        v_flex()
                            .w_full()
                            .gap(px(6.))
                            .child(
                                hrow().child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tok::fg_primary())
                                        .child(crate::ui::dir_text::says_one(&sv.server_name)),
                                ),
                            )
                            .child(roles)
                            .when_some(
                                match (sv.carry_over, sv.carry_until.as_deref().and_then(super::long_date)) {
                                    (true, Some(day)) => Some(tf("Roles are given until {0}.", &[arg(day)])),
                                    (true, None) => None,
                                    (false, _) => Some(t("This server no longer gives roles.").into_owned()),
                                },
                                |d, line| d.child(div().text_size(px(12.)).text_color(tok::fg_muted()).child(crate::ui::dir_text::says(line))),
                            )
                            .into_any_element(),
                    );
                }
            }
            Some(_) => c.push(note(t(
                "You are in no server moved from Discord yet. When you join one, you get your roles there at once.",
            ))),
            None => {}
        }
        c.push(note(t(
            "Read once, when you linked: link again after a server moves, to get your roles there too. Disconnecting takes back the roles you got this way.",
        )));
        if let Some(e) = error.clone() {
            c.push(error_line(e));
        }
        if stuck {
            c.push(stuck_line());
        }
        c.push(
            hrow()
                .w_full()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    parts::button(
                        &p,
                        "dm-member-again",
                        t("Link again").into_owned(),
                        Variant::Outlined,
                    )
                    .when(busy, |d| d.opacity(0.5))
                    .on_click(move |_, _, cx| {
                        let idle = !m1.read(cx).busy;
                        if idle {
                            go(&m1, &s1, cx)
                        }
                    }),
                )
                .child(
                    parts::button(
                        &p,
                        "dm-member-remove",
                        t("Disconnect").into_owned(),
                        Variant::Outlined,
                    )
                    .when(busy, |d| d.opacity(0.5))
                    .on_click(move |_, _, cx| {
                        let idle = !m2.read(cx).busy;
                        if idle {
                            disconnect(&m2, &s2, cx)
                        }
                    }),
                )
                .into_any_element(),
        );
        sec = sec.child(body(c));
    } else if asking {
        let (m1, m2, m3, s3) = (model.clone(), model.clone(), model.clone(), state.clone());
        let mut c: Vec<AnyElement> = vec![
            div()
                .text_size(px(15.))
                .line_height(px(20.))
                .font_weight(FontWeight::BOLD)
                .text_color(tok::fg_primary())
                .child(crate::ui::dir_text::says(tf("Connect {0}", &[arg(NAME)])))
                .into_any_element(),
            note(tf("You will sign in on {0}'s own page. Zrzur never sees that password.", &[arg(NAME)])),
            div()
                .w_full()
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(tok::fg_secondary())
                .child(crate::ui::dir_text::says_wrap(format!(
                    "{} {}",
                    t("We will read:"),
                    t("your Discord id and name, the servers you are in, and your roles in the ones moved to Zrzur. We keep only the ids of those roles, in the EU, and nothing shows on your profile. We keep no Discord sign-in.")
                )))
                .into_any_element(),
            note(t_args(
                "{name} is a US company: what we send it and read from it goes to the United States, where your data may be less protected than in the EU (for example, US authorities may be able to access it).",
                &[("name", arg(NAME))],
            )),
            div()
                .id("dm-member-privacy")
                .text_size(px(13.))
                .text_color(p.link)
                .underline()
                .cursor_pointer()
                .on_click(|_, _, cx| cx.open_url(PRIVACY_URL))
                .child(crate::ui::dir_text::says(t("Privacy Policy: linked accounts")))
                .into_any_element(),
            parts::row(
                "dm-member-agree",
                t("I agree that Zrzur reads this to give me my roles, and exchanges this data with Discord in the United States.")
                    .into_owned(),
            )
            .on_click(move |_, cx| {
                m1.update(cx, |m, cx| {
                    m.agreed = !m.agreed;
                    cx.notify();
                });
                cx.refresh_windows();
            })
            .control(parts::toggle(&p, "dm-member-agree-t", agreed, move |on, _, cx| {
                m2.update(cx, |m, cx| {
                    m.agreed = on;
                    cx.notify();
                });
                cx.refresh_windows();
            }))
            .into_any_element(),
        ];
        if let Some(e) = error.clone() {
            c.push(error_line(format!(
                "{} {e}",
                tf("{0} could not be opened.", &[arg(NAME)])
            )));
        }
        if stuck {
            c.push(stuck_line());
        }
        let m4 = model.clone();
        c.push(
            hrow()
                .w_full()
                .map(crate::ui::kit::justify_row_end)
                .flex_wrap()
                .gap(px(8.))
                .child(
                    parts::button(
                        &p,
                        "dm-member-notnow",
                        t("Not now").into_owned(),
                        Variant::Outlined,
                    )
                    .on_click(move |_, _, cx| {
                        m4.update(cx, |m, cx| {
                            m.asking = false;
                            m.agreed = false;
                            m.error = None;
                            m.stuck = false;
                            cx.notify();
                        });
                        cx.refresh_windows();
                    }),
                )
                .child(
                    parts::button(
                        &p,
                        "dm-member-continue",
                        tf("Continue to {0}", &[arg(NAME)]),
                        Variant::Filled,
                    )
                    .when(!agreed || busy, |d| d.opacity(0.5))
                    .on_click(move |_, _, cx| {
                        let ok = m3.read(cx).agreed && !m3.read(cx).busy;
                        if ok {
                            go(&m3, &s3, cx)
                        }
                    }),
                )
                .into_any_element(),
        );
        sec = sec.child(body(c));
    }
    Some(sec.render(&p))
}
