//! (lane setx) Connections → Accounts (`connections`), ported from the
//! web's `settings/user/connections/Connections.tsx` (the page and Steam),
//! `ServiceCards.tsx` (Twitch, GitHub, Battle.net, Spotify, Xbox,
//! PlayStation: consent, sign-in on the service's own page, the linked
//! card with "Show on my profile", repositories, refresh, confirm,
//! disconnect, the updated-consent step) and `BlueskyCard.tsx` (a code put
//! where only the handle's owner can, then Check).
//!
//! Signing in: the service's page opens in the system browser. Steam,
//! Twitch and Battle.net take only web addresses, so the sign-in starts
//! with the web app's origin and `desktop: true` (K46): the server marks
//! its state, the service sends people back to the web's
//! `/connections/<service>/return`, which hands the answer on as a
//! `zrzur://app/connections/<service>/return` link that lane pagesx's
//! `pages::service_return` finishes with this app's session. While a
//! sign-in is open this page asks the server again every few seconds, so
//! the card turns linked by itself.
//!
//! Steam (`SteamLinked`) also lists its most played games with a tick
//! each (hidden ones show nowhere) and "Open preview" (`SteamGames`).

use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::parts::{self, Variant, card_border, hrow, row, section};
use super::setx_kit::{self as kit, start, tn, tx};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::colors;

/// The app's own return origin: Discord's sign-in (Move from Discord) comes
/// back to it directly; the other services go through the web (K46).
pub const ORIGIN: &str = "zrzur://app";

/// The web app whose return page hands a sign-in on to this app (K46):
/// app.zrzur.com, where `/connections/<service>/return` lives (zrzur.com is
/// the website). A development build may name another one
/// (`ZRZUR_WEB_ORIGIN`, such as the local stack's `http://localhost:5173`).
fn web_origin() -> String {
    std::env::var("ZRZUR_WEB_ORIGIN")
        .ok()
        .filter(|s| cfg!(debug_assertions) && !s.trim().is_empty())
        .unwrap_or_else(|| "https://app.zrzur.com".into())
}
const PRIVACY_URL: &str = "https://zrzur.com/legal/privacy#linked-accounts";
const CONSENT_VERSION: u32 = 3;
const MAX_SHOWN_REPOS: usize = 6;

const SERVICES: [&str; 6] = [
    "twitch",
    "github",
    "battlenet",
    "spotify",
    "xbox",
    "playstation",
];
const US_TRANSFER: [&str; 3] = ["twitch", "battlenet", "playstation"];

/// `number`: `Intl.NumberFormat` in the app's language.
fn fmt(n: i64) -> String {
    zrzur_i18n::current().format_number(n)
}

fn service_name(s: &str) -> &'static str {
    match s {
        "steam" => "Steam",
        "twitch" => "Twitch",
        "github" => "GitHub",
        "battlenet" => "Battle.net",
        "spotify" => "Spotify",
        "xbox" => "Xbox",
        "playstation" => "PlayStation",
        _ => "Bluesky",
    }
}

fn service_icon(s: &str) -> L {
    match s {
        "twitch" => L::Video,
        "github" => L::Code,
        "battlenet" => L::IdCard,
        "spotify" => L::Music,
        "bluesky" => L::AtSign,
        _ => L::Gamepad2,
    }
}

fn what_we_copy(s: &str) -> String {
    t(match s {
        "steam" => {
            "your Steam name and link, your game count, hours played, your 10 most played games with their achievement counts, and up to 60 of your latest achievements in those games with their name, description and the day you unlocked them (no time of day). We take this from what Steam shows publicly and keep it in the EU. Game pictures and achievement icons come from Steam and load through Zrzur's servers, so Steam does not see who views your profile."
        }
        "twitch" => {
            "your Twitch name, picture, bio and channel link, whether you are a partner or affiliate, the category of your last stream, and whether you are live now with the stream title, and keep them in the EU."
        }
        "github" => {
            "your GitHub username, name, picture, bio and link, your follower and repository counts, and up to 12 of your most starred own public repositories with their description, language and stars, and keep them in the EU."
        }
        "battlenet" => "your BattleTag, and nothing else, and keep it in the EU.",
        "spotify" => "your Spotify display name, picture and profile link, and nothing about what you listen to, and keep them in the EU.",
        "xbox" => "your gamertag, and nothing else, and keep it in the EU.",
        "playstation" => "your PSN online ID, and nothing else, and keep it in the EU.",
        _ => "your handle, its account id, your display name and picture, and keep them in the EU.",
    })
    .into_owned()
}

fn how_it_updates(s: &str) -> String {
    t(match s {
        "twitch" => {
            "We give Twitch your channel id so it tells us when you go live or offline; people who can see your profile then see that you are live. We read your name again once a day and keep nothing from Twitch older than 24 hours. We keep no Twitch sign-in."
        }
        "github" => "we read your repositories again only when you press Refresh. We keep no GitHub sign-in.",
        "battlenet" => {
            "Battle.net lets us keep it for 30 days. Confirm on Battle.net before then to keep it; otherwise we delete it. We keep no Battle.net sign-in."
        }
        _ => "we read it once, when you link. Link again to update it. We keep no sign-in.",
    })
    .into_owned()
}

fn connect_line(s: &str) -> String {
    t(match s {
        "steam" => "Your Steam name, games and achievements.",
        "twitch" => "Your Twitch channel, and when you are live.",
        "github" => "Your GitHub account and your best public repositories.",
        "battlenet" => "Your BattleTag, so friends can add you.",
        "spotify" => "Your Spotify profile.",
        "xbox" => "Your gamertag, so friends can add you.",
        "playstation" => "Your PSN online ID, so friends can add you.",
        _ => "Your Bluesky handle.",
    })
    .into_owned()
}

fn consent_again(s: &str) -> Option<String> {
    Some(
        t(match s {
            "steam" => {
                "We have updated what you agree to when you link Steam: it now covers game pictures and up to 60 of your latest achievements with the day you unlocked them (no time of day), and it names where your data goes. Until you agree, Refresh stays off and nothing new shows."
            }
            "twitch" => {
                "We have updated what you agree to when you link Twitch: it now names where your data goes. Until you agree, your channel does not show on your profile and we exchange no data with Twitch about it."
            }
            "github" => {
                "We have updated what you agree to when you link GitHub: it now names where your data goes. Until you agree, your GitHub account does not show on your profile and Refresh stays off."
            }
            "battlenet" => {
                "We have updated what you agree to when you link Battle.net: it now names where your data goes. You agree to it the next time you confirm on Battle.net."
            }
            _ => return None,
        })
        .into_owned(),
    )
}

/// `KeepInMind` (and Steam's, Bluesky's): the tie, the US transfer, Art. 9.
fn keep_in_mind(s: &str) -> String {
    let name = service_name(s);
    let mut parts: Vec<String> = vec![];
    match s {
        "steam" => parts.push(t("this ties your Steam account to your Zrzur account. The unlock days show when you played.").into_owned()),
        "bluesky" => {}
        _ => parts.push(tx("This ties your {0} account to your Zrzur account.", &[name])),
    }
    if s == "steam" || s == "bluesky" || US_TRANSFER.contains(&s) {
        parts.push(tn(
            "{name} is a US company: what we send it and read from it goes to the United States, where your data may be less protected than in the EU (for example, US authorities may be able to access it).",
            &[("name", name)],
        ));
    }
    parts.push(
        t("What you play or post there can say something about your beliefs, health or sexuality.")
            .into_owned(),
    );
    parts.join(" ")
}

fn consent_label(s: &str) -> String {
    if s == "spotify" {
        t("I agree that Zrzur copies this and shows it on my profile, including anything it may reveal about me.").into_owned()
    } else {
        tn(
            "I agree that Zrzur copies this and shows it on my profile, including anything it may reveal about me, and exchanges this data with {name} in the United States.",
            &[("name", service_name(s))],
        )
    }
}

/// The steps of one card (the web's signals per card).
#[derive(Default)]
struct Card {
    asking: bool,
    agreed: bool,
    busy: bool,
    error: Option<String>,
    /// the browser was opened: waiting for the return
    waiting: bool,
    not_now: bool,
    agree_new: bool,
    // Bluesky
    handle: Option<Entity<InputState>>,
    challenge: Option<Value>,
    copied: bool,
    /// Steam: the game list open (None: open while it is a preview)
    games_open: Option<bool>,
}

pub struct ConnectionsPage {
    state: Entity<AppState>,
    data: kit::Load,
    cards: HashMap<&'static str, Card>,
    _poll: Option<gpui::Task<()>>,
}

/// One change to a linked account (`run`)
enum Change {
    /// `PATCH` (shown, consent, lists…)
    Edit(Value),
    /// `POST …/refresh`
    Refresh,
    /// `DELETE` (disconnect)
    Remove,
}

impl ConnectionsPage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            data: kit::Load::Loading,
            cards: HashMap::new(),
            _poll: None,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move { api.connections().await },
            |this: &mut Self, l| {
                // a failed poll keeps what is shown
                if matches!(l, kit::Load::Ready(_)) || this.data.value().is_none() {
                    this.data = l;
                }
                // linked now: the waiting ends
                if let Some(v) = this.data.value().cloned() {
                    for (id, card) in this.cards.iter_mut() {
                        if card.waiting && !v[*id]["account"].is_null() {
                            card.waiting = false;
                            card.busy = false;
                            card.asking = false;
                        }
                    }
                }
            },
        );
    }

    fn card(&mut self, id: &'static str) -> &mut Card {
        self.cards.entry(id).or_default()
    }

    /// Ask the server again every 3 s while a sign-in is open (5 minutes).
    fn poll(&mut self, cx: &mut Context<Self>) {
        self._poll = Some(cx.spawn(async move |this, cx| {
            for _ in 0..100 {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let go_on = this
                    .update(cx, |this, cx| {
                        let waiting = this.cards.values().any(|c| c.waiting);
                        if waiting {
                            this.load(cx);
                        }
                        waiting
                    })
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
        }));
    }

    /// `go` / `confirmAgain`: the service's sign-in page in the browser.
    fn sign_in(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let card = self.card(id);
        card.busy = true;
        card.error = None;
        let origin = web_origin();
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move { api.start_connection_from_desktop(id, &origin).await },
            move |this: &mut Self, r, cx| {
                match r.map(|v| v["url"].as_str().map(str::to_owned)) {
                    Ok(Some(url)) if url.starts_with("https://") => {
                        // (secfix) its return link is accepted once, for a while
                        crate::ui::pages::service_return::started(id, &url);
                        cx.open_url(&url);
                        this.card(id).waiting = true;
                        this.poll(cx);
                    }
                    Ok(_) => {
                        let c = this.card(id);
                        c.busy = false;
                        c.error = Some(t("That did not work.").into_owned());
                    }
                    Err(e) => {
                        let c = this.card(id);
                        c.busy = false;
                        c.error = Some(e);
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    /// `run`: a change to a linked account, then the list again.
    fn run(&mut self, id: &'static str, change: Change, cx: &mut Context<Self>) {
        let card = self.card(id);
        if card.busy {
            return;
        }
        card.busy = true;
        card.error = None;
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move {
                match change {
                    Change::Edit(body) => api.edit_connection(id, &body).await,
                    Change::Remove => api.remove_connection(id).await.map(|_| Value::Null),
                    Change::Refresh => api.refresh_connection(id).await,
                }
            },
            move |this: &mut Self, r, cx| {
                let c = this.card(id);
                c.busy = false;
                if let Err(e) = r {
                    c.error = Some(e);
                }
                this.load(cx);
                cx.notify();
            },
        );
        cx.notify();
    }
}

/// A web `Checkbox`: an 18px box and its label, wrapping.
fn check(
    p: &Palette,
    id: SharedString,
    on: bool,
    disabled: bool,
    label: String,
    f: impl Fn(&mut gpui::App) + 'static,
) -> AnyElement {
    let accent = p.accent;
    hrow()
        .id(id)
        .w_full()
        .items_start()
        .gap(px(10.))
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| {
            d.cursor_pointer().on_click(move |_, _, cx| f(cx))
        })
        .child(
            div()
                .flex_none()
                .mt(px(1.))
                .size(px(18.))
                .rounded(px(4.))
                .border_2()
                .border_color(if on { accent } else { parts::field_border() })
                .when(on, |d| d.bg(accent))
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| {
                    d.child(Icon::new(L::Check).size(px(12.)).text_color(gpui::white()))
                }),
        )
        .child(
            start(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(p.fg_primary),
            )
            .child(label),
        )
        .into_any_element()
}

/// A web `Checkbox` whose label is an element (Steam's game rows).
fn check_el(
    p: &Palette,
    id: SharedString,
    on: bool,
    disabled: bool,
    label: AnyElement,
    f: impl Fn(&mut gpui::App) + 'static,
) -> AnyElement {
    let accent = p.accent;
    hrow()
        .id(id)
        .w_full()
        .items_center()
        .gap(px(10.))
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| {
            d.cursor_pointer().on_click(move |_, _, cx| f(cx))
        })
        .child(
            div()
                .flex_none()
                .size(px(18.))
                .rounded(px(4.))
                .border_2()
                .border_color(if on { accent } else { parts::field_border() })
                .when(on, |d| d.bg(accent))
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| {
                    d.child(Icon::new(L::Check).size(px(12.)).text_color(gpui::white()))
                }),
        )
        .child(div().flex_1().min_w_0().child(label))
        .into_any_element()
}

/// A paragraph of the consent box, its lead word bold.
fn para(p: &Palette, lead: Option<String>, body: String) -> AnyElement {
    let mut d = start(
        div()
            .w_full()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(p.fg_secondary),
    );
    if let Some(l) = lead {
        d = d.child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(p.fg_primary)
                .child(crate::ui::dir_text::says(l)),
        );
    }
    // (fixE) `says`: an Arabic sentence ends on the left (full stop, colon)
    // and wraps in reading order; a plain string read left to right
    d.child(crate::ui::dir_text::says(body)).into_any_element()
}

fn link(p: &Palette, id: &'static str, label: String, url: &'static str) -> AnyElement {
    let c = p.link;
    hrow()
        .child(
            div()
                .id(id)
                .text_size(px(14.))
                .text_color(c)
                .cursor_pointer()
                .hover(|d| d.underline())
                .on_click(move |_, _, cx| cx.open_url(url))
                .child(label),
        )
        .into_any_element()
}

fn error_line(p: &Palette, s: String) -> AnyElement {
    start(
        div()
            .w_full()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(p.danger),
    )
    .child(crate::ui::dir_text::says(s))
    .into_any_element()
}

/// `Consent` box (the web's bordered group).
fn consent_box(p: &Palette, title: String, children: Vec<AnyElement>) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(12.))
        .border_1()
        .border_color(card_border())
        .bg(p.bg_input)
        .child(
            start(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_primary),
            )
            .child(title),
        )
        .children(children)
        .into_any_element()
}

fn status_pill(p: &Palette, shown: bool) -> AnyElement {
    kit::pill(
        p,
        if shown {
            t("On your profile")
        } else {
            t("Not on your profile")
        },
        shown.then_some(p.success),
    )
}

impl ConnectionsPage {
    /// `ServiceConnect` / `SteamConnect`: not linked yet.
    fn connect_card(
        &mut self,
        p: &Palette,
        id: &'static str,
        available: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = service_name(id);
        let view = cx.entity().downgrade();
        let card = self.card(id);
        let (asking, agreed, busy, waiting, error) = (
            card.asking,
            card.agreed,
            card.busy,
            card.waiting,
            card.error.clone(),
        );
        let connect_label = if id == "steam" {
            t("Connect Steam").into_owned()
        } else {
            tx("Connect {0}", &[name])
        };
        let mut r = row(
            SharedString::from(format!("cn-{id}")),
            if id == "steam" {
                connect_label.clone()
            } else {
                t("Not linked").into_owned()
            },
        )
        .icon(service_icon(id))
        .description(if available {
            connect_line(id)
        } else {
            tx("{0} can't be linked on this server yet.", &[name])
        });
        if available && !asking {
            let v = view.clone();
            r = r.control(
                parts::button(
                    p,
                    SharedString::from(format!("cn-{id}-go")),
                    connect_label.clone(),
                    Variant::Filled,
                )
                .on_click(move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.card(id).asking = true;
                        cx.notify();
                    });
                }),
            );
        }
        let mut sec = section(if id == "steam" {
            t("Steam").into_owned()
        } else {
            name.to_owned()
        })
        .row(r);
        if asking {
            let mut body: Vec<AnyElement> = vec![];
            if id == "bluesky" {
                body.push(para(p, None, t("You prove the handle is yours by putting a code where only you can. Bluesky never asks you to sign in for this.").into_owned()));
            } else {
                body.push(para(
                    p,
                    None,
                    if id == "steam" {
                        t("You will sign in on Steam's own page. Zrzur never sees that password.")
                            .into_owned()
                    } else {
                        tx(
                            "You will sign in on {0}'s own page. Zrzur never sees that password.",
                            &[name],
                        )
                    },
                ));
            }
            body.push(para(
                p,
                Some(t("We will copy:").into_owned()),
                what_we_copy(id),
            ));
            body.push(para(
                p,
                Some(t("Who sees it:").into_owned()),
                if id == "steam" {
                    t("anyone who can open your Zrzur profile. If you are under 18, or we do not know your age, only your friends. You see a preview first and can hide any game; a hidden game and its achievements show nowhere.")
                } else {
                    t("nobody until you switch it on. Then anyone who can open your Zrzur profile. If you are under 18, or we do not know your age, only your friends.")
                }
                .into_owned(),
            ));
            if id == "steam" {
                body.push(para(
                    p,
                    Some(t("Keep in mind:").into_owned()),
                    keep_in_mind(id),
                ));
                body.push(para(
                    p,
                    Some(t("Updates:").into_owned()),
                    t("we copy it again only when you press Refresh. Private on Steam means nothing shows here. You can hide or disconnect at any time in Settings; disconnecting deletes this copy.").into_owned(),
                ));
            } else if id == "bluesky" {
                body.push(para(
                    p,
                    Some(t("Keep in mind:").into_owned()),
                    keep_in_mind(id),
                ));
            } else {
                body.push(para(
                    p,
                    Some(t("Updates:").into_owned()),
                    format!(
                        "{} {}",
                        how_it_updates(id),
                        t("Disconnecting deletes everything we copied.")
                    ),
                ));
                body.push(para(
                    p,
                    Some(t("Keep in mind:").into_owned()),
                    keep_in_mind(id),
                ));
            }
            body.push(link(
                p,
                "cn-privacy",
                t("Privacy Policy: linked accounts").into_owned(),
                PRIVACY_URL,
            ));
            let v = view.clone();
            body.push(check(
                p,
                SharedString::from(format!("cn-{id}-agree")),
                agreed,
                busy,
                consent_label(id),
                move |cx| {
                    let _ = v.update(cx, |this, cx| {
                        let c = this.card(id);
                        c.agreed = !c.agreed;
                        cx.notify();
                    });
                },
            ));
            // Bluesky: the handle, then the code and where to put it
            let challenge = self.card(id).challenge.clone();
            if id == "bluesky" {
                match &challenge {
                    None => {
                        if let Some(input) = self.card(id).handle.clone() {
                            // (lane inputs) the app's one field look; a handle reads left to right
                            body.push(crate::ui::kit::text_field::input_field(
                                "bluesky-handle",
                                &input,
                                crate::ui::kit::text_field::FieldLook::default()
                                    .height(40.)
                                    .disabled(!agreed || busy),
                                true,
                                window,
                                cx,
                            ));
                        }
                    }
                    Some(proof) => {
                        let code = kit::s(proof, "code").to_owned();
                        body.push(para(
                            p,
                            None,
                            t("Put this code in one of these places, then press Check:")
                                .into_owned(),
                        ));
                        let (v, c2) = (view.clone(), code.clone());
                        let copied = self.card(id).copied;
                        body.push(
                            hrow()
                                .w_full()
                                .gap(px(8.))
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(card_border())
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(13.))
                                        .text_color(p.fg_primary)
                                        .child(code),
                                )
                                .child(
                                    parts::button(
                                        p,
                                        "bsky-copy",
                                        if copied { t("Copied") } else { t("Copy") },
                                        Variant::Outlined,
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                c2.clone(),
                                            ));
                                            let _ = v.update(cx, |this, cx| {
                                                this.card("bluesky").copied = true;
                                                cx.notify();
                                            });
                                        },
                                    ),
                                )
                                .into_any_element(),
                        );
                        for line in [
                            format!(
                                "• {} {}",
                                t("A DNS TXT record named"),
                                kit::s(proof, "dns_name")
                            ),
                            format!("• {} {}", t("A text file at"), kit::s(proof, "file_url")),
                            format!("• {}", t("Anywhere in your Bluesky profile description")),
                        ] {
                            body.push(para(p, None, line));
                        }
                        body.push(para(
                            p,
                            None,
                            t("You can remove the code again once the link is made.").into_owned(),
                        ));
                    }
                }
            }
            if let Some(e) = error {
                let lead = if id == "bluesky" {
                    t("We could not find the code for this handle yet. Changes to DNS can take a few minutes.").into_owned()
                } else if id == "steam" {
                    t("Steam could not be opened.").into_owned()
                } else {
                    tx("{0} could not be opened.", &[name])
                };
                body.push(error_line(p, format!("{lead} {e}")));
            }
            if waiting {
                body.push(para(
                    p,
                    None,
                    if id == "steam" {
                        t("Linking your Steam account…")
                    } else {
                        t("Linking your account…")
                    }
                    .into_owned(),
                ));
            }
            let (v1, v2) = (view.clone(), view.clone());
            let main: AnyElement = if id == "bluesky" {
                let has_handle = self
                    .card(id)
                    .handle
                    .as_ref()
                    .is_some_and(|h| !h.read(cx).value().trim().is_empty());
                if challenge.is_none() {
                    let ok = agreed && !busy && has_handle;
                    parts::button(p, "bsky-get", t("Get code"), Variant::Filled)
                        .when(!ok, |d| d.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            if !ok {
                                return;
                            }
                            let _ = v2.update(cx, |this, cx| {
                                let handle = this
                                    .card("bluesky")
                                    .handle
                                    .as_ref()
                                    .map(|h| h.read(cx).value().trim().to_owned())
                                    .unwrap_or_default();
                                let c = this.card("bluesky");
                                c.busy = true;
                                c.error = None;
                                crate::ui::api_call(
                                    &this.state,
                                    cx,
                                    move |api| async move {
                                        api.bluesky_connection(false, &handle).await
                                    },
                                    |this: &mut Self, r, cx| {
                                        let c = this.card("bluesky");
                                        c.busy = false;
                                        match r {
                                            Ok(v) => c.challenge = Some(v),
                                            Err(e) => c.error = Some(e),
                                        }
                                        cx.notify();
                                    },
                                );
                                cx.notify();
                            });
                        })
                        .into_any_element()
                } else {
                    let handle = challenge
                        .as_ref()
                        .map(|c| kit::s(c, "handle").to_owned())
                        .unwrap_or_default();
                    parts::button(p, "bsky-check", t("Check"), Variant::Filled)
                        .when(busy, |d| d.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            let handle = handle.clone();
                            let _ = v2.update(cx, |this, cx| {
                                let c = this.card("bluesky");
                                if c.busy {
                                    return;
                                }
                                c.busy = true;
                                c.error = None;
                                crate::ui::api_call(
                                    &this.state,
                                    cx,
                                    move |api| async move {
                                        api.bluesky_connection(true, &handle).await
                                    },
                                    |this: &mut Self, r, cx| {
                                        let c = this.card("bluesky");
                                        c.busy = false;
                                        match r {
                                            Ok(_) => {
                                                *c = Card::default();
                                                this.load(cx);
                                            }
                                            Err(e) => c.error = Some(e),
                                        }
                                        cx.notify();
                                    },
                                );
                                cx.notify();
                            });
                        })
                        .into_any_element()
                }
            } else {
                let ok = agreed && !busy;
                let label = if id == "steam" {
                    t("Continue to Steam").into_owned()
                } else {
                    tx("Continue to {0}", &[name])
                };
                parts::button(
                    p,
                    SharedString::from(format!("cn-{id}-continue")),
                    label,
                    Variant::Filled,
                )
                .when(!ok, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    if ok {
                        let _ = v2.update(cx, |this, cx| this.sign_in(id, cx));
                    }
                })
                .into_any_element()
            };
            let actions = hrow()
                .w_full()
                .map(crate::ui::kit::justify_row_end)
                .gap(px(8.))
                .child(
                    parts::button(
                        p,
                        SharedString::from(format!("cn-{id}-notnow")),
                        t("Not now"),
                        Variant::Outlined,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = v1.update(cx, |this, cx| {
                            let handle = this.card(id).handle.take();
                            *this.card(id) = Card {
                                handle,
                                ..Card::default()
                            };
                            cx.notify();
                        });
                    }),
                )
                .child(main);
            body.push(actions.into_any_element());
            let title = if id == "steam" {
                t("Connect Steam").into_owned()
            } else {
                tx("Connect {0}", &[name])
            };
            sec = sec.child(
                div()
                    .w_full()
                    .px(px(16.))
                    .pb(px(16.))
                    .child(consent_box(p, title, body)),
            );
        }
        sec.render(p)
    }

    /// `ServiceLinked` / `SteamLinked`: a linked account.
    fn linked_card(
        &mut self,
        p: &Palette,
        id: &'static str,
        account: &Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = service_name(id);
        let view = cx.entity().downgrade();
        let now = chrono::Utc::now().timestamp_millis();
        let card = self.card(id);
        let (busy, error, not_now, agree_new, waiting) = (
            card.busy,
            card.error.clone(),
            card.not_now,
            card.agree_new,
            card.waiting,
        );
        let needs_consent = account["consent_current"].as_bool() == Some(false);
        let asking = needs_consent && !not_now;
        let shown = account["shown"].as_bool() == Some(true);
        let expires = kit::ms(&account["expires_at"]);
        let expired = expires.is_some_and(|e| now >= e);
        let on_profile = shown && !expired && !(id != "battlenet" && needs_consent);
        let days = expires
            .map(|e| ((e - now).max(0) as f64 / 86_400_000.).ceil() as i64)
            .unwrap_or(0);
        let display = account["display_name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(name)
            .to_owned();
        let desc = match id {
            "steam" if account["private"].as_bool() == Some(true) => {
                t("This Steam account or its game details are private. Make them public on Steam, then press Refresh.").into_owned()
            }
            "steam" => format!(
                "{} · {}",
                tx("{0} games", &[&fmt(account["game_count"].as_i64().unwrap_or(0))]),
                tx("{0} hours played", &[&fmt(account["total_hours"].as_f64().unwrap_or(0.).round() as i64)])
            ),
            "twitch" if account["display_name"].as_str().is_none_or(str::is_empty) => t("Waiting for Twitch: the name shows again once Twitch answers.").into_owned(),
            "twitch" if account["live"].as_bool() == Some(true) => {
                format!("{} {}", t("Live now"), account["live_title"].as_str().unwrap_or_default())
            }
            "twitch" => t("Not live right now.").into_owned(),
            "github" => tx("{0} public repositories", &[&fmt(account["repos"].as_array().map(Vec::len).unwrap_or(0) as i64)]),
            "battlenet" => tx("Confirm within {0} days", &[&fmt(days)]),
            "spotify" => t("Spotify profile").into_owned(),
            "xbox" => t("Gamertag").into_owned(),
            "playstation" => t("PSN online ID").into_owned(),
            _ => t("Bluesky handle").into_owned(),
        };
        let v = view.clone();
        let mut sec = section(if id == "steam" {
            t("Steam").into_owned()
        } else {
            name.to_owned()
        })
        .aside(status_pill(p, on_profile))
        .row(
            row(SharedString::from(format!("cl-{id}")), display)
                .icon(service_icon(id))
                .description(desc)
                .control(parts::toggle(
                    p,
                    SharedString::from(format!("cl-{id}-shown")),
                    shown,
                    move |on, _, cx| {
                        let _ = v.update(cx, |this, cx| {
                            this.run(id, Change::Edit(json!({ "shown": on })), cx)
                        });
                    },
                )),
        );
        let mut body: Vec<AnyElement> = vec![];
        if asking {
            let mut c: Vec<AnyElement> = vec![];
            if let Some(line) = consent_again(id) {
                c.push(para(p, None, line));
            }
            c.push(para(
                p,
                Some(t("We will copy:").into_owned()),
                what_we_copy(id),
            ));
            if id != "steam" && id != "bluesky" {
                c.push(para(
                    p,
                    Some(t("Updates:").into_owned()),
                    format!(
                        "{} {}",
                        how_it_updates(id),
                        t("Disconnecting deletes everything we copied.")
                    ),
                ));
            }
            c.push(para(
                p,
                Some(t("Keep in mind:").into_owned()),
                keep_in_mind(id),
            ));
            c.push(link(
                p,
                "cl-privacy",
                t("Privacy Policy: linked accounts").into_owned(),
                PRIVACY_URL,
            ));
            let v = view.clone();
            c.push(check(
                p,
                SharedString::from(format!("cl-{id}-agree")),
                agree_new,
                busy,
                consent_label(id),
                move |cx| {
                    let _ = v.update(cx, |this, cx| {
                        let c = this.card(id);
                        c.agree_new = !c.agree_new;
                        cx.notify();
                    });
                },
            ));
            let (v1, v2) = (view.clone(), view.clone());
            let ok = agree_new && !busy;
            let save: AnyElement = if id == "battlenet" {
                parts::button(
                    p,
                    "cl-bn-continue",
                    tx("Continue to {0}", &[name]),
                    Variant::Filled,
                )
                .when(!ok, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    if ok {
                        let _ = v2.update(cx, |this, cx| this.sign_in(id, cx));
                    }
                })
                .into_any_element()
            } else {
                parts::button(
                    p,
                    SharedString::from(format!("cl-{id}-save")),
                    t("Save"),
                    Variant::Filled,
                )
                .when(!ok, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    if ok {
                        let _ = v2.update(cx, |this, cx| {
                            this.run(id, Change::Edit(json!({ "consent": CONSENT_VERSION })), cx)
                        });
                    }
                })
                .into_any_element()
            };
            c.push(
                hrow()
                    .w_full()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .child(
                        parts::button(
                            p,
                            SharedString::from(format!("cl-{id}-notnow")),
                            if id == "steam" {
                                t("Keep it as it is")
                            } else {
                                t("Not now")
                            },
                            Variant::Outlined,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = v1.update(cx, |this, cx| {
                                this.card(id).not_now = true;
                                cx.notify();
                            });
                        }),
                    )
                    .child(save)
                    .into_any_element(),
            );
            body.push(consent_box(p, tx("Updated consent for {0}", &[name]), c));
        }
        if !shown {
            body.push(para(
                p,
                None,
                if id == "steam" {
                    t("A preview: nothing shows on your profile until you turn it on. Untick any game you want to keep to yourself.")
                } else {
                    t("This is a preview. Nothing shows on your profile until you switch it on.")
                }
                .into_owned(),
            ));
        }
        // Steam: the most played games, each with its own tick (`hidden_titles`)
        if id == "steam" {
            let games: Vec<Value> = account["games"].as_array().cloned().unwrap_or_default();
            if !games.is_empty() {
                let hidden: Vec<i64> = account["hidden_titles"]
                    .as_array()
                    .map(|a| a.iter().filter_map(Value::as_i64).collect())
                    .unwrap_or_default();
                let open = self.card(id).games_open.unwrap_or(!shown);
                let showing = games
                    .iter()
                    .filter(|g| !hidden.contains(&g["appid"].as_i64().unwrap_or(-1)))
                    .count();
                let v = view.clone();
                body.push(
                    hrow()
                        .id("steam-games-toggle")
                        .w_full()
                        .justify_between()
                        .items_center()
                        .py(px(6.))
                        .cursor_pointer()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(crate::ui::dir_text::says_line(tx(
                            "Games on your profile: {0} of {1}",
                            &[&fmt(showing as i64), &fmt(games.len() as i64)],
                        )))
                        .child(
                            Icon::new(if open { L::ChevronUp } else { L::ChevronDown })
                                .size(px(16.))
                                .text_color(p.fg_secondary),
                        )
                        .on_click(move |_, _, cx| {
                            let _ = v.update(cx, |this, cx| {
                                let c = this.card("steam");
                                c.games_open = Some(!open);
                                cx.notify();
                            });
                        })
                        .into_any_element(),
                );
                if open {
                    let st = self.state.read(cx);
                    let mut list = v_flex().w_full().gap(px(8.));
                    for game in &games {
                        let appid = game["appid"].as_i64().unwrap_or(-1);
                        let on = !hidden.contains(&appid);
                        let name = kit::s(game, "name").to_owned();
                        let mut facts = tx(
                            "{0} h",
                            &[&fmt(game["hours"].as_f64().unwrap_or(0.).round() as i64)],
                        );
                        if let Some(total) = game["achievements_total"].as_i64().filter(|n| *n > 0)
                        {
                            facts = format!(
                                "{facts} · {}",
                                tx(
                                    "{0} of {1} achievements",
                                    &[
                                        &fmt(game["achievements_unlocked"].as_i64().unwrap_or(0)),
                                        &fmt(total)
                                    ]
                                )
                            );
                        }
                        let icon = crate::ui::profile::interests::steam_image(
                            st,
                            game["icon_url"].as_str().map(str::to_owned).as_ref(),
                        );
                        let next: Vec<i64> = if on {
                            hidden.iter().copied().chain([appid]).collect()
                        } else {
                            hidden.iter().copied().filter(|x| *x != appid).collect()
                        };
                        let v = view.clone();
                        list = list.child(check_el(
                            p,
                            SharedString::from(format!("steam-game-{appid}")),
                            on,
                            busy,
                            hrow()
                                .gap(px(10.))
                                .items_center()
                                .min_w_0()
                                .child(crate::ui::profile::interests::tile(icon, &name, 28., false))
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(14.))
                                                .text_color(p.fg_primary)
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(p.fg_muted)
                                                .child(facts),
                                        ),
                                )
                                .into_any_element(),
                            move |cx| {
                                let next = next.clone();
                                let _ = v.update(cx, |this, cx| {
                                    this.run(
                                        "steam",
                                        Change::Edit(json!({ "hidden_titles": next })),
                                        cx,
                                    )
                                });
                            },
                        ));
                    }
                    body.push(list.into_any_element());
                }
            }
        }
        // GitHub: the repositories to show
        let repos = if id == "github" {
            account["repos"]
                .as_array()
                .filter(|r| !r.is_empty())
                .cloned()
        } else {
            None
        };
        if let Some(repos) = repos {
            let shown_repos: Vec<u64> = account["shown_repos"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_u64).collect())
                .unwrap_or_default();
            // the catalogues' key names its argument (`{MAX_SHOWN_REPOS}`, as
            // the web extracts it): a `{0}` key found no translation
            body.push(para(p, None, repos_heading()));
            for repo in &repos {
                let rid = repo["id"].as_u64().unwrap_or(0);
                let on = shown_repos.contains(&rid);
                let full = !on && shown_repos.len() >= MAX_SHOWN_REPOS;
                let mut facts = vec![];
                if let Some(d) = repo["description"].as_str().filter(|d| !d.is_empty()) {
                    facts.push(d.to_owned());
                }
                let mut tail = String::new();
                if let Some(l) = repo["language"].as_str() {
                    tail.push_str(&format!("{l} · "));
                }
                tail.push_str(&tx(
                    "{0} stars",
                    &[&fmt(repo["stars"].as_i64().unwrap_or(0))],
                ));
                facts.push(tail);
                let label = format!("{} — {}", kit::s(repo, "name"), facts.join(" · "));
                let v = view.clone();
                let list = shown_repos.clone();
                body.push(check(
                    p,
                    SharedString::from(format!("repo-{rid}")),
                    on,
                    busy || full,
                    label,
                    move |cx| {
                        // `toggleRepo`
                        let next: Vec<u64> = if on {
                            list.iter().copied().filter(|x| *x != rid).collect()
                        } else {
                            list.iter().copied().chain([rid]).collect()
                        };
                        let _ = v.update(cx, |this, cx| {
                            this.run("github", Change::Edit(json!({ "shown_repos": next })), cx)
                        });
                    },
                ));
            }
        }
        if let Some(e) = error {
            body.push(error_line(p, format!("{} {e}", t("That did not work."))));
        }
        if waiting {
            body.push(para(p, None, t("Linking your account…").into_owned()));
        }
        // footer: the small line and the buttons
        let small = t(match id {
            "steam" => "Disconnecting deletes everything Zrzur copied from Steam at once.",
            "battlenet" => "BattleTag from Battle.net. Disconnecting deletes it at once.",
            "github" => "Only public repositories. Refresh reads GitHub again; it never runs by itself.",
            "twitch" => "Live status updates by itself. Disconnecting deletes everything Zrzur copied from Twitch at once.",
            _ => "Read once when you linked. Disconnecting deletes it at once, and takes back any server roles it gave you.",
        })
        .into_owned();
        let mut actions = hrow()
            .gap(px(8.))
            .flex_wrap()
            .map(crate::ui::kit::justify_row_end);
        let can_refresh = kit::ms(&account["refresh_after"]).is_none_or(|r| now >= r);
        // Steam: "Open preview", what others would see (`SteamGames`)
        if id == "steam" && account["private"].as_bool() != Some(true) {
            let hidden: Vec<i64> = account["hidden_titles"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default();
            let keep = |list: &Value| -> Value {
                Value::Array(
                    list.as_array()
                        .into_iter()
                        .flatten()
                        .filter(|g| !hidden.contains(&g["appid"].as_i64().unwrap_or(-1)))
                        .cloned()
                        .collect(),
                )
            };
            let games = json!({
                "service": account["service"],
                "display_name": account["display_name"],
                "profile_url": account["profile_url"],
                "private": account["private"],
                "game_count": account["game_count"],
                "total_hours": account["total_hours"],
                "games": keep(&account["games"]),
                "achievements": keep(&account["achievements"]),
            });
            let st = self.state.clone();
            actions = actions.child(
                parts::button(p, "cl-steam-preview", t("Open preview"), Variant::Outlined)
                    .on_click(move |_, window, cx| {
                        crate::ui::modals::community::open_steam_games(
                            window,
                            cx,
                            &st,
                            games.clone(),
                        );
                    }),
            );
        }
        if id == "github" || id == "steam" {
            let v = view.clone();
            let ok = !busy && can_refresh;
            actions = actions.child(
                parts::button(
                    p,
                    SharedString::from(format!("cl-{id}-refresh")),
                    t("Refresh"),
                    Variant::Outlined,
                )
                .when(!ok, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    if !ok {
                        return;
                    }
                    let _ = v.update(cx, |this, cx| {
                        if needs_consent {
                            this.card(id).not_now = false;
                            cx.notify();
                        } else {
                            this.run(id, Change::Refresh, cx);
                        }
                    });
                }),
            );
        }
        if id == "battlenet" {
            let v = view.clone();
            actions = actions.child(
                parts::button(
                    p,
                    "cl-bn-confirm",
                    t("Confirm on Battle.net"),
                    Variant::Outlined,
                )
                .when(busy, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| {
                        if needs_consent {
                            this.card(id).not_now = false;
                            cx.notify();
                        } else {
                            this.sign_in(id, cx);
                        }
                    });
                }),
            );
        }
        let v = view.clone();
        actions = actions.child(
            parts::button(
                p,
                SharedString::from(format!("cl-{id}-off")),
                t("Disconnect"),
                Variant::Outlined,
            )
            .when(busy, |d| d.opacity(0.5))
            .on_click(move |_, _, cx| {
                let _ = v.update(cx, |this, cx| this.run(id, Change::Remove, cx));
            }),
        );
        body.push(
            v_flex()
                .w_full()
                .gap(px(10.))
                .child(
                    start(
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(p.fg_muted),
                    )
                    .child(crate::ui::dir_text::says(small)),
                )
                .child(actions)
                .into_any_element(),
        );
        sec = sec.child(
            v_flex()
                .w_full()
                .gap(px(12.))
                .px(px(16.))
                .pb(px(16.))
                .children(body),
        );
        sec.render(p)
    }
}

impl Render for ConnectionsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let data = match self.data.clone() {
            kit::Load::Loading => return parts::page().child(kit::progress(&p)).into_any_element(),
            kit::Load::Failed(e) => {
                let view = cx.entity().downgrade();
                return parts::page()
                    .child(kit::failure_box(
                        &p,
                        "cn-retry",
                        format!("{} {e}", t("We could not load your connections.")),
                        move |_, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.data = kit::Load::Loading;
                                this.load(cx);
                            });
                        },
                    ))
                    .into_any_element();
            }
            kit::Load::Ready(v) => v,
        };
        // the Bluesky handle field, made once
        if self.card("bluesky").handle.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("name.bsky.social"));
            cx.observe(&input, |_, _, cx| cx.notify()).detach();
            self.card("bluesky").handle = Some(input);
        }
        let mut page = parts::page();
        for id in std::iter::once("steam").chain(SERVICES).chain(["bluesky"]) {
            let entry = &data[id];
            let available = entry["available"].as_bool().unwrap_or(false);
            let el = if entry["account"].is_object() {
                let account = entry["account"].clone();
                self.linked_card(&p, id, &account, cx)
            } else {
                self.connect_card(&p, id, available, window, cx)
            };
            page = page.child(el);
        }
        // (lane dmove) Discord: only to get roles back in moved servers
        if let Some(el) =
            crate::ui::discord_move::member::card(&self.state, &data["discord"], window, cx)
        {
            page = page.child(el);
        }
        for line in [
            "From Steam. Steam is a trademark of Valve Corporation; Zrzur is not affiliated with Valve. Game pictures, achievement names and icons belong to their owners.",
            "Twitch, GitHub and Battle.net are trademarks of their owners. Zrzur is not affiliated with them or endorsed by them.",
        ] {
            page = page.child(
                start(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(p.fg_muted),
                )
                .child(crate::ui::dir_text::says(t(line))),
            );
        }
        page.into_any_element()
    }
}

/// "Repositories to show (up to 6)", by the catalogues' own key.
fn repos_heading() -> String {
    zrzur_i18n::t_args(
        "Repositories to show (up to {MAX_SHOWN_REPOS})",
        &[(
            "MAX_SHOWN_REPOS",
            crate::ui::arg(MAX_SHOWN_REPOS.to_string()),
        )],
    )
}

#[cfg(test)]
mod repos_heading_tests {
    use super::*;

    #[test]
    fn the_heading_is_translated_and_filled() {
        let key = "Repositories to show (up to {MAX_SHOWN_REPOS})";
        for locale in zrzur_i18n::available() {
            assert!(
                zrzur_i18n::I18n::get(*locale).is_translated(None, key),
                "{locale:?}"
            );
        }
        let shown = repos_heading();
        assert!(shown.contains('6') && !shown.contains('{'), "{shown}");
    }
}
