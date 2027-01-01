//! Interests (`ProfileInterests.tsx`, `ProfileGames.tsx`,
//! `ProfileConnections.tsx`, `linkedGames.ts`, `linkedServices.ts`,
//! `SteamTile.tsx`): what the person's linked accounts show, Games (Steam)
//! first, then Twitch, GitHub, Battle.net and the rest; tabs when there is
//! more than one. Everything comes from Zrzur's own copy and pictures load
//! through Zrzur's media proxy; links open only the service's own pages,
//! through the link warning.

use std::rc::Rc;

use gpui::{
    App, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::sections::{row, section};
use crate::state::AppState;
use crate::ui::frame::tok;
use crate::ui::menus::icons;
use crate::ui::{arg, tf};

/// Games shown before "Show all"
const FIRST_GAMES: usize = 3;
/// Achievements on the full profile (`achievementsShown("full")`)
const ACHIEVEMENTS: usize = 2 * 10;

/// The open tab and what is unfolded.
#[derive(Clone, Default, PartialEq)]
pub struct Ui {
    pub tab: Option<String>,
    pub all_games: bool,
    pub more: bool,
    pub copied: bool,
}

pub type Set = Rc<dyn Fn(Box<dyn FnOnce(&mut Ui)>, &mut App)>;

/// A proper name, the same in every language
fn service_name(service: &str) -> Option<&'static str> {
    Some(match service {
        "twitch" => "Twitch",
        "github" => "GitHub",
        "battlenet" => "Battle.net",
        "spotify" => "Spotify",
        "xbox" => "Xbox",
        "playstation" => "PlayStation",
        "bluesky" => "Bluesky",
        _ => return None,
    })
}

fn https_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@')
        || authority.contains(':')
        || authority.is_empty()
        || url.chars().any(char::is_whitespace)
    {
        return None;
    }
    Some(authority.to_ascii_lowercase())
}

/// `serviceUrl`: only the service's own pages.
fn service_url(service: &str, url: &str) -> Option<String> {
    let host = match service {
        "twitch" => "www.twitch.tv",
        "github" => "github.com",
        "spotify" => "open.spotify.com",
        "xbox" => "www.xbox.com",
        "bluesky" => "bsky.app",
        _ => return None,
    };
    (https_host(url)? == host).then(|| url.to_owned())
}

/// (privacy lane) `proxyFile`, with the proxy ticket
fn proxied(s: &AppState, url: &str) -> Option<String> {
    crate::ui::avatar::proxy_file(s, url)
}

/// `steamImage`
pub(crate) fn steam_image(s: &AppState, url: Option<&String>) -> Option<String> {
    let url = url?;
    let host = https_host(url)?;
    ["media.steampowered.com", "cdn.cloudflare.steamstatic.com"]
        .contains(&host.as_str())
        .then(|| proxied(s, url))
        .flatten()
}

/// `serviceImage`
fn service_image(s: &AppState, service: &str, url: Option<&String>) -> Option<String> {
    let url = url?;
    let host = match service {
        "twitch" => "static-cdn.jtvnw.net",
        "github" => "avatars.githubusercontent.com",
        "spotify" => "i.scdn.co",
        "bluesky" => "cdn.bsky.app",
        _ => return None,
    };
    (https_host(url)? == host)
        .then(|| proxied(s, url))
        .flatten()
}

fn number(n: u32) -> String {
    zrzur_i18n::current().format_number(n as i64)
}

/// `SteamTile`: the picture, or the first letter.
pub(crate) fn tile(src: Option<String>, name: &str, size: f32, round: bool) -> gpui::Div {
    let letter: String = name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into());
    let radius = if round { size / 2. } else { 6. };
    let base = div()
        .flex_shrink_0()
        .size(px(size))
        .rounded(px(radius))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center();
    match src {
        Some(url) => base.child(
            img(SharedString::from(url))
                .size(px(size))
                .object_fit(ObjectFit::Cover),
        ),
        None => base.bg(super::tone::bg_raised()).child(
            div()
                .text_size(px((size * 0.45).round()))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(super::tone::fg_secondary())
                .child(letter),
        ),
    }
}

fn panel() -> gpui::Div {
    v_flex()
        .gap(px(12.))
        .min_w(px(0.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(super::tone::bg_raised())
}

fn facts(text: String) -> gpui::Div {
    div()
        .truncate()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(super::tone::fg_muted())
        .child(text)
}

fn plain(text: String) -> gpui::Div {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(super::tone::fg_secondary())
        .child(text)
}

fn chip_button(
    id: SharedString,
    label: String,
    tip: Option<String>,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    row()
        .id(id)
        .flex_shrink_0()
        .h(px(28.))
        .px(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(super::tone::border_subtle())
        .bg(super::tone::bg_raised())
        .cursor_pointer()
        .hover(|d| d.bg(super::tone::nav_hover()))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(super::tone::fg_primary())
        .when_some(tip, |d, tip| {
            d.tooltip(crate::ui::profile::glass::tooltip(tip.clone()))
        })
        .on_click(move |_, window, cx| on(window, cx))
        .child(label)
}

fn more_button(
    id: &'static str,
    label: String,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .cursor_pointer()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(super::tone::fg_secondary())
        .hover(|d| d.text_color(super::tone::fg_primary()))
        .on_click(move |_, window, cx| on(window, cx))
        .child(label)
}

/// The name, a link to the service when it has a safe one.
fn name_line(id: SharedString, name: String, url: Option<String>, tip: String) -> gpui::AnyElement {
    let base = div()
        .truncate()
        .text_size(px(14.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(super::tone::fg_primary());
    match url {
        Some(url) => base
            .id(id)
            .cursor_pointer()
            .hover(|d| d.underline())
            .tooltip(crate::ui::profile::glass::tooltip(tip.clone()))
            .on_click(move |_, window, cx| crate::ui::interactions::open_link(&url, window, cx))
            .child(name)
            .into_any_element(),
        None => base.child(name).into_any_element(),
    }
}

fn list_row(pic: gpui::AnyElement, name: gpui::AnyElement, right: String) -> gpui::Div {
    row()
        .items_center()
        .gap(px(8.))
        .min_w(px(0.))
        .child(pic)
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(super::tone::fg_primary())
                .child(name),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(px(12.))
                .text_color(super::tone::fg_muted())
                .child(right),
        )
}

/// `ProfileGamesPanel`
fn games_panel(
    state: &gpui::Entity<AppState>,
    s: &AppState,
    g: &v0::ProfileGames,
    ui: &Ui,
    set: &Set,
) -> gpui::Div {
    let mut out = panel();
    if g.private {
        return out.child(plain(t("This Steam account is private.").into_owned()));
    }
    let link = https_host(&g.profile_url)
        .filter(|h| h == "steamcommunity.com")
        .map(|_| g.profile_url.clone());
    let mut fact = String::new();
    if let Some(count) = g.game_count {
        fact = format!(
            "{} · {} · ",
            tf("{0} games", &[arg(number(count))]),
            tf("{0} h", &[arg(number(g.total_hours.unwrap_or(0)))])
        );
    }
    fact.push_str(&t("From Steam"));
    let (st, games_json) = (state.clone(), serde_json::to_value(g).unwrap_or_default());
    out = out.child(
        row()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.))
            .child(tile(None, &g.display_name, 36., true))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .child(name_line(
                        "games-name".into(),
                        g.display_name.clone(),
                        link,
                        t("Open Steam profile").into_owned(),
                    ))
                    .child(facts(fact)),
            )
            .child(chip_button(
                "games-view".into(),
                t("View").into_owned(),
                None,
                move |window, cx| {
                    crate::ui::modals::community::open_steam_games(
                        window,
                        cx,
                        &st,
                        games_json.clone(),
                    );
                },
            )),
    );
    let shown: Vec<&v0::LinkedGame> = if ui.all_games {
        g.games.iter().collect()
    } else {
        g.games.iter().take(FIRST_GAMES).collect()
    };
    let strip: Vec<&v0::LinkedAchievement> = g.achievements.iter().take(ACHIEVEMENTS).collect();
    if shown.is_empty() {
        if strip.is_empty() {
            out = out.child(plain(t("No games to show.").into_owned()));
        }
    } else {
        out = out.child(v_flex().gap(px(8.)).children(shown.into_iter().map(|game| {
            list_row(
                tile(
                    steam_image(s, game.icon_url.as_ref()),
                    &game.name,
                    24.,
                    false,
                )
                .into_any_element(),
                div().truncate().child(game.name.clone()).into_any_element(),
                tf("{0} h", &[arg(number(game.hours))]),
            )
        })));
    }
    let many = g.games.len() > FIRST_GAMES;
    if many || !strip.is_empty() {
        let mut toggles = row().gap(px(16.));
        if many {
            let set = set.clone();
            let label = if ui.all_games {
                t("Show less").into_owned()
            } else {
                tf("Show all {0}", &[arg(g.games.len().to_string())])
            };
            toggles = toggles.child(more_button("games-all", label, move |_, cx| {
                set(Box::new(|u| u.all_games = !u.all_games), cx)
            }));
        }
        if !strip.is_empty() {
            let set = set.clone();
            let label = if ui.more {
                t("Show less")
            } else {
                t("Show more")
            }
            .into_owned();
            toggles = toggles.child(more_button("games-more", label, move |_, cx| {
                set(Box::new(|u| u.more = !u.more), cx)
            }));
        }
        out = out.child(toggles);
    }
    if ui.more && !strip.is_empty() {
        out =
            out.child(
                v_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(super::tone::fg_muted())
                            .child(t("Latest achievements").into_owned()),
                    )
                    .child(row().flex_wrap().gap(px(6.)).children(
                        strip.into_iter().enumerate().map(|(i, a)| {
                            let tip = format!("{} · {}", a.name, a.game);
                            div()
                                .id(SharedString::from(format!("achievement-{i}")))
                                .tooltip(crate::ui::profile::glass::tooltip(tip.clone()))
                                .child(tile(
                                    steam_image(s, a.icon_url.as_ref()),
                                    &a.name,
                                    32.,
                                    false,
                                ))
                        }),
                    )),
            );
    }
    out
}

/// `ServiceHead`: picture, name (opens the service), facts, View.
fn service_head(s: &AppState, c: &v0::ProfileConnection, fact: String) -> gpui::Div {
    let service = service_name(&c.service).unwrap_or("");
    let link = service_url(&c.service, &c.profile_url);
    row()
        .items_center()
        .gap(px(8.))
        .min_w(px(0.))
        .child(tile(
            service_image(s, &c.service, c.avatar_url.as_ref()),
            &c.display_name,
            36.,
            true,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .child(name_line(
                    SharedString::from(format!("service-name-{}", c.service)),
                    c.display_name.clone(),
                    link.clone(),
                    tf("Open on {0}", &[arg(service)]),
                ))
                .child(facts(fact)),
        )
        .when_some(link, |d, url| {
            d.child(chip_button(
                SharedString::from(format!("service-view-{}", c.service)),
                t("View").into_owned(),
                Some(tf("View on {0}", &[arg(service)])),
                move |window, cx| crate::ui::interactions::open_link(&url, window, cx),
            ))
        })
}

fn bio(text: &Option<String>) -> Option<gpui::Div> {
    text.as_ref().filter(|b| !b.trim().is_empty()).map(|b| {
        div()
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(super::tone::fg_secondary())
            .text_ellipsis()
            .line_clamp(2)
            .child(b.clone())
    })
}

/// `ProfileConnectionPanel`
fn connection_panel(s: &AppState, c: &v0::ProfileConnection, ui: &Ui, set: &Set) -> gpui::Div {
    let mut out = panel();
    match c.service.as_str() {
        "twitch" => {
            let kind = match c.kind.as_deref() {
                Some("partner") => Some(t("Partner").into_owned()),
                Some("affiliate") => Some(t("Affiliate").into_owned()),
                _ => None,
            };
            let fact = kind
                .into_iter()
                .chain([t("From Twitch").into_owned()])
                .collect::<Vec<_>>()
                .join(" · ");
            out = out.child(service_head(s, c, fact)).children(bio(&c.bio));
            if c.live == Some(true) {
                out = out.child(
                    v_flex()
                        .gap(px(4.))
                        .min_w(px(0.))
                        .p(px(12.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(super::tone::border_subtle())
                        .child(
                            row().child(
                                row()
                                    .items_center()
                                    .gap(px(6.))
                                    .px(px(8.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(tok::danger())
                                    .text_size(px(12.))
                                    .line_height(px(18.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tok::danger())
                                    .child(div().size(px(6.)).rounded_full().bg(tok::danger()))
                                    .child(t("Live now").into_owned()),
                            ),
                        )
                        .when_some(c.live_title.clone().filter(|x| !x.is_empty()), |d, x| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(super::tone::fg_primary())
                                    .child(x),
                            )
                        })
                        .when_some(c.game.clone().filter(|x| !x.is_empty()), |d, x| {
                            d.child(facts(x))
                        }),
                );
            } else if let Some(game) = c.game.clone().filter(|x| !x.is_empty()) {
                out = out.child(list_row(
                    div().into_any_element(),
                    div()
                        .truncate()
                        .child(t("Last stream").into_owned())
                        .into_any_element(),
                    game,
                ));
            }
        }
        "github" => {
            let mut parts = Vec::new();
            if let Some(f) = c.followers {
                parts.push(tf("{0} followers", &[arg(number(f))]));
            }
            if let Some(r) = c.public_repos {
                parts.push(tf("{0} repositories", &[arg(number(r))]));
            }
            parts.push(t("From GitHub").into_owned());
            out = out
                .child(service_head(s, c, parts.join(" · ")))
                .children(bio(&c.bio));
            // the full profile lists every repository the person picked
            if !c.repos.is_empty() {
                out = out.child(v_flex().gap(px(8.)).children(c.repos.iter().map(|repo| {
                    let url = service_url("github", &repo.url);
                    let name = div()
                        .truncate()
                        .font_family(crate::ui::reading::code_font())
                        .child(repo.name.clone());
                    let name: gpui::AnyElement = match url {
                        Some(url) => name
                            .id(SharedString::from(format!("repo-{}", repo.id)))
                            .cursor_pointer()
                            .hover(|d| d.underline())
                            .on_click(move |_, window, cx| {
                                crate::ui::interactions::open_link(&url, window, cx)
                            })
                            .into_any_element(),
                        None => name.into_any_element(),
                    };
                    let stars = tf("{0} stars", &[arg(number(repo.stars))]);
                    let right = match &repo.language {
                        Some(lang) => format!("{lang} · {stars}"),
                        None => stars,
                    };
                    let pic = div()
                        .flex_shrink_0()
                        .size(px(24.))
                        // bare icon, no tile (Maher 2026-12-15)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon("code", 14., super::tone::fg_secondary()));
                    list_row(pic.into_any_element(), name, right)
                })));
            }
        }
        "battlenet" => {
            let tag = c.display_name.clone();
            let (name, number_part) = match tag.rfind('#') {
                Some(at) if at > 0 => (tag[..at].to_owned(), tag[at..].to_owned()),
                _ => (tag.clone(), String::new()),
            };
            let copied = ui.copied;
            let set = set.clone();
            let tip = if copied {
                t("Copied")
            } else {
                t("Copy BattleTag")
            }
            .into_owned();
            out = out.child(
                row()
                    .items_center()
                    .gap(px(8.))
                    .min_w(px(0.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(px(36.))
                            // bare icon, no filled circle (Maher 2026-12-15)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(
                                "identification-badge",
                                20.,
                                super::tone::fg_secondary(),
                            )),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                gpui_component::h_flex() // ltr-ok: one left-to-right string, name#number
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(super::tone::fg_primary())
                                    .child(name)
                                    .child(
                                        div()
                                            .text_color(super::tone::fg_muted())
                                            .child(number_part),
                                    ),
                            )
                            .child(facts(t("From Battle.net").into_owned())),
                    )
                    .child(
                        div()
                            .id("battletag-copy")
                            .flex_shrink_0()
                            .size(px(32.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|d| d.bg(super::tone::nav_hover()))
                            .tooltip(crate::ui::profile::glass::tooltip(tip.clone()))
                            .on_click(move |_, _, cx| {
                                crate::ui::modals::copy(cx, tag.clone());
                                set(Box::new(|u| u.copied = true), cx);
                            })
                            .child(icons::icon(
                                if copied { "check" } else { "copy" },
                                16.,
                                super::tone::fg_secondary(),
                            )),
                    ),
            );
        }
        other => {
            if let Some(name) = service_name(other) {
                out = out.child(service_head(s, c, tf("From {0}", &[arg(name)])));
            }
        }
    }
    out
}

/// `ProfileInterests`, drawn where the first of "games" or "connections"
/// sits.
pub fn render(
    state: &gpui::Entity<AppState>,
    s: &AppState,
    profile: &v0::UserProfile,
    ui: &Ui,
    set: Set,
) -> Option<gpui::Div> {
    let mut tabs: Vec<(String, String)> = Vec::new();
    if profile.games.is_some() {
        tabs.push(("games".into(), t("Games").into_owned()));
    }
    for c in &profile.connections {
        tabs.push((
            c.service.clone(),
            service_name(&c.service).unwrap_or(&c.service).to_owned(),
        ));
    }
    if tabs.is_empty() {
        return None;
    }
    let current = ui
        .tab
        .clone()
        .filter(|id| tabs.iter().any(|(t, _)| t == id))
        .unwrap_or_else(|| tabs[0].0.clone());
    let mut out = section(Some(t("Interests").into_owned()));
    if tabs.len() > 1 {
        out = out.child(
            row()
                .flex_wrap()
                .gap(px(8.))
                .children(tabs.iter().map(|(id, label)| {
                    let on = *id == current;
                    let (set, pick) = (set.clone(), id.clone());
                    row()
                        .id(SharedString::from(format!("interest-tab-{id}")))
                        .h(px(28.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(if on {
                            gpui::transparent_black()
                        } else {
                            super::tone::border_subtle()
                        })
                        .bg(if on {
                            super::tone::fg_primary()
                        } else {
                            super::tone::bg_raised()
                        })
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        // the picked tab's words in the theme's top colour (`--profile-ring`)
                        .text_color(if on {
                            super::tone::current()
                                .map_or_else(|| tok::current().bg_floating, |t| t.top)
                        } else {
                            super::tone::fg_primary()
                        })
                        .when(!on, |d| d.hover(|d| d.bg(super::tone::nav_hover())))
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let pick = pick.clone();
                            set(Box::new(move |u| u.tab = Some(pick)), cx)
                        })
                        .child(label.clone())
                })),
        );
    }
    let body = if current == "games" {
        profile
            .games
            .as_ref()
            .map(|g| games_panel(state, s, g, ui, &set))
    } else {
        profile
            .connections
            .iter()
            .find(|c| c.service == current)
            .map(|c| connection_panel(s, c, ui, &set))
    };
    Some(out.children(body))
}
