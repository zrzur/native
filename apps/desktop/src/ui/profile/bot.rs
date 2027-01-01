//! A bot's parts of the profile: `ProfileCommands.tsx` (its slash commands
//! in this server, else its global ones), `ProfileBotAbout.tsx` (servers,
//! privacy policy and terms, support server, "Not verified by Zrzur"),
//! `ProfileOwner.tsx` (who made it) and `usePublicBot.ts` /
//! `officialInvite.ts` (`GET /bots/{id}/invite`).

use gpui::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::sections::{row, section};
use crate::state::AppState;
use crate::ui::menus::icons;
use crate::ui::{arg, tf};

/// Commands shown before "and N more"
const SHOWN: usize = 6;

/// What the profile knows about a bot.
#[derive(Default)]
pub struct Bot {
    /// `GET /bots/{id}/invite`: the public page; `None` while loading or
    /// for a private bot the reader cannot see
    pub public: Option<Value>,
    pub loading: bool,
    /// (name, description), by name
    pub commands: Vec<(String, String)>,
    /// (0067) it has an activity that can be opened from here
    pub activity: bool,
}

fn text(c: &Value, field: &str) -> String {
    let base = c
        .get(field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let code = zrzur_i18n::locale().code();
    let short = code.split('-').next().unwrap_or(code);
    c.get(format!("{field}_localizations"))
        .and_then(|l| l.get(code).or_else(|| l.get(short)))
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .unwrap_or(base)
}

/// Loads the public page and the commands, into the view that holds a [`Bot`].
pub fn load<V: 'static>(
    state: &Entity<AppState>,
    bot: &str,
    server: Option<&str>,
    window: &mut Window,
    cx: &mut Context<V>,
    get: fn(&mut V) -> &mut Bot,
) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let id = bot.to_owned();
    let a = api.clone();
    let b2 = id.clone();
    cx.spawn_in(window, async move |this, cx| {
        let result = crate::runtime::run(async move { a.discover_public_bot(&b2).await }).await;
        let _ = this.update(cx, |view, cx| {
            let b = get(view);
            b.loading = false;
            b.public = match result {
                Ok(Ok(v)) => Some(v),
                _ => None,
            };
            cx.notify();
        });
    })
    .detach();
    // (lane core) the server's commands, else the bot's own
    let (dm, sv) = match server {
        Some(sv) => (None, sv.to_owned()),
        None => (Some(bot.to_owned()), String::new()),
    };
    let from_server = server.is_some();
    let entries = crate::ui::room_apps::offered(state.read(cx));
    cx.spawn_in(window, async move |this, cx| {
        let result = crate::runtime::run(async move {
            if entries {
                api.commands_with_entries(dm.as_deref(), &sv, None).await
            } else {
                api.commands_for(dm.as_deref(), &sv, None).await
            }
        })
        .await;
        let Ok(Ok(v)) = result else { return };
        let list = if from_server {
            v.get("commands").cloned().unwrap_or_default()
        } else {
            v
        };
        let activity = entries
            && list.as_array().is_some_and(|l| {
                l.iter().any(|c| {
                    c["type"] == "EntryPoint" && c["application_id"].as_str() == Some(id.as_str())
                })
            });
        #[cfg(debug_assertions)]
        let activity = activity || crate::ui::room_apps::dev::on();
        let mut commands: Vec<(String, String)> = list
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|c| c.get("application_id").and_then(|x| x.as_str()) == Some(id.as_str()))
            .filter(|c| {
                c.get("type")
                    .and_then(|x| x.as_str())
                    .is_none_or(|t| t == "ChatInput")
            })
            .map(|c| (text(c, "name"), text(c, "description")))
            .collect();
        commands.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        commands.dedup_by(|a, b| a.0 == b.0);
        let _ = this.update(cx, |view, cx| {
            get(view).commands = commands;
            get(view).activity = activity;
            cx.notify();
        });
    })
    .detach();
}

/// Whether the bot can be added (its public page answered): "Add bot".
pub fn is_public(bot: &Bot) -> bool {
    bot.public.is_some()
}

/// `ProfileCommands`
pub fn commands(bot: &Bot) -> Option<gpui::Div> {
    if bot.commands.is_empty() {
        return None;
    }
    let more = bot.commands.len().saturating_sub(SHOWN);
    let list = v_flex()
        .gap(px(6.))
        .children(bot.commands.iter().take(SHOWN).map(|(name, description)| {
            row()
                .items_start()
                .gap(px(8.))
                .min_w(px(0.))
                .child(
                    div()
                        .flex_shrink_0()
                        .font_family(crate::ui::reading::code_font())
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(super::tone::fg_primary())
                        .child(format!("\u{200E}/{name}\u{200E}")),
                )
                .when(!description.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(13.))
                            .text_color(super::tone::fg_muted())
                            .child(crate::ui::dir_text::auto_one(description)),
                    )
                })
        }));
    Some(
        section(Some(t("Commands").into_owned()))
            .child(list)
            .when(more > 0, |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(super::tone::fg_muted())
                        .child(crate::ui::dir_text::says(tf(
                            "and {0} more — type / in a channel to see them all",
                            &[arg(more.to_string())],
                        ))),
                )
            }),
    )
}

/// `safeLink`: ordinary web addresses only.
fn safe_link(url: Option<&str>) -> Option<String> {
    let url = url?.trim();
    let lower = url.to_ascii_lowercase();
    ((lower.starts_with("https://") || lower.starts_with("http://"))
        && !url.chars().any(char::is_whitespace))
    .then(|| url.to_owned())
}

fn link(id: &'static str, label: String, url: String) -> gpui::Stateful<gpui::Div> {
    let tip = url.clone();
    div()
        .id(id)
        .cursor_pointer()
        .text_size(px(13.))
        .line_height(px(20.))
        // `--z-link` (the ink on a theme)
        .text_color(super::tone::current().map_or_else(
            || crate::ui::frame::tok::current().link,
            |_| super::tone::fg_primary(),
        ))
        .hover(|d| d.underline())
        .tooltip(crate::ui::profile::glass::tooltip(tip.clone()))
        .on_click(move |_, window, cx| crate::ui::interactions::open_link(&url, window, cx))
        .child(label)
}

/// `ProfileBotAbout`
pub fn about(state: &Entity<AppState>, bot: &Bot, official: bool) -> Option<gpui::Div> {
    let public = bot.public.as_ref()?;
    let verified = public
        .get("verified")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let unverified = !official && !verified;
    let servers = public.get("server_count").and_then(|v| v.as_i64());
    let privacy = safe_link(public.get("privacy_policy_url").and_then(|v| v.as_str()));
    let terms = safe_link(public.get("terms_of_service_url").and_then(|v| v.as_str()));
    // the official server's invite, only for a verified bot
    let support = verified
        .then(|| {
            public
                .get("official_server_invite")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .flatten()
        .filter(|c| !c.is_empty() && c.chars().all(|ch| ch.is_ascii_alphanumeric()));
    if !(unverified
        || servers.is_some()
        || privacy.is_some()
        || terms.is_some()
        || support.is_some())
    {
        return None;
    }
    let fact = |icon: &'static str, text: String, colour: gpui::Hsla| {
        row()
            .items_center()
            .gap(px(8.))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(colour)
            .child(icons::icon(icon, 16., colour))
            .child(text)
    };
    let mut facts = v_flex().gap(px(4.));
    if unverified {
        facts = facts.child(fact(
            "info",
            t("Not verified by Zrzur").into_owned(),
            super::tone::ink2(),
        ));
    }
    if let Some(n) = servers {
        let text = zrzur_i18n::t_args(
            "{0, plural, =0 {Not in any servers yet} one {In # server} other {In # servers}}",
            &[("0", zrzur_i18n::Arg::from(n))],
        );
        facts = facts.child(fact("users-three", text, super::tone::ink2()));
    }
    let mut out = section(Some(t("About this bot").into_owned())).child(facts);
    if privacy.is_some() || terms.is_some() {
        out = out.child(
            row()
                .flex_wrap()
                .gap_x(px(16.))
                .gap_y(px(4.))
                .when_some(privacy, |d, url| {
                    d.child(link("bot-privacy", t("Privacy policy").into_owned(), url))
                })
                .when_some(terms, |d, url| {
                    d.child(link("bot-terms", t("Terms of service").into_owned(), url))
                }),
        );
    }
    if let Some(code) = support {
        let st = state.clone();
        out = out.child(
            // `Button size="sm" variant="tonal"`, 4 px under the facts
            row().mt(px(4.)).child(super::text_button(
                "bot-support-server",
                Some("headset"),
                t("Support server").into_owned(),
                false,
                move |_, window, cx| {
                    super::close_shown(window, cx);
                    crate::ui::modals::server::invite_preview(window, cx, &st, &code);
                },
            )),
        );
    }
    Some(out)
}

/// `ProfileOwner`: you always see yourself here; anyone else only when the
/// owner chose to be shown (the public page then names them).
pub fn owner(
    state: &Entity<AppState>,
    s: &AppState,
    bot: &Bot,
    owner_id: Option<&str>,
    p: &crate::theme::Palette,
) -> Option<gpui::Div> {
    let me = s.store.me.clone().unwrap_or_default();
    let (id, name, pic): (Option<String>, String, Option<String>) =
        if owner_id.is_some_and(|o| o == me) {
            (
                Some(me.clone()),
                crate::ui::people::name_in(&s.store, &me, None),
                crate::ui::avatar::user_avatar(s, &me, None),
            )
        } else {
            let creator = bot.public.as_ref()?.get("creator")?;
            let username = creator
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            let name = creator
                .get("display_name")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .unwrap_or(username);
            let id = creator
                .get("_id")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            let pic = creator
                .get("avatar")
                .and_then(|v| v.as_str())
                .filter(|a| !a.is_empty())
                .and_then(|a| {
                    s.config
                        .as_ref()?
                        .files_url()
                        .map(|base| format!("{}/avatars/{a}", base.trim_end_matches('/')))
                });
            (id, name, pic)
        };
    let face = row()
        .items_center()
        .gap(px(8.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(super::tone::fg_primary())
        .child(crate::ui::avatar::avatar(pic, 24., p, None))
        .child(
            div()
                .min_w(px(0.))
                .truncate()
                .child(crate::ui::dir_text::auto_one(&name)),
        );
    let face: gpui::AnyElement = match id {
        Some(id) => {
            let st = state.clone();
            face.id("bot-creator")
                .cursor_pointer()
                .hover(|d| d.underline())
                .on_click(move |_, window, cx| {
                    super::close_shown(window, cx);
                    super::open(window, cx, &st, &id, None);
                })
                .into_any_element()
        }
        None => face.into_any_element(),
    };
    Some(section(Some(t("Created by").into_owned())).child(face))
}
