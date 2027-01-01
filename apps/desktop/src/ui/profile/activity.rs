//! What the person is doing right now (`activity/ProfileActivity.tsx`,
//! `activityText.ts`, `ActivityArt.tsx`): one panel per source, the main
//! one first, each with its picture (only from Zrzur's own servers; a
//! the kind's icon without one), what it is, since when, and its links through
//! the link warning; "Ask to join" when the game takes people in.

use std::rc::Rc;

use gpui::{
    App, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};

use super::sections::{row, section};
use crate::state::AppState;
use crate::ui::frame::tok;
use crate::ui::menus::icons;
use crate::ui::pages::relative::{Unit, format as relative};
use crate::ui::{arg, tf};

/// The answer to "Ask to join".
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Asked {
    Waiting,
    Sent,
    Failed,
}

fn order(source: &v0::ActivitySource) -> usize {
    match source {
        v0::ActivitySource::Rpc => 0,
        v0::ActivitySource::Desktop => 1,
        v0::ActivitySource::Steam => 2,
        #[allow(unreachable_patterns)]
        _ => 3,
    }
}

/// `shownActivities`: by source, one per name.
pub fn shown(activities: &[v0::UserActivity]) -> Vec<v0::UserActivity> {
    let mut sorted: Vec<v0::UserActivity> = activities.to_vec();
    sorted.sort_by_key(|a| order(&a.source));
    let mut seen = std::collections::HashSet::new();
    sorted.retain(|a| {
        let key = a.name.trim().to_lowercase();
        !key.is_empty() && seen.insert(key)
    });
    sorted
}

/// `useActivityKind`
fn kind(a: &v0::UserActivity) -> String {
    let key = match a.kind {
        v0::ActivityType::Listening => "Listening",
        v0::ActivityType::Watching => "Watching",
        v0::ActivityType::Streaming => "Streaming",
        v0::ActivityType::Competing => "Competing",
        v0::ActivityType::Using => "Using",
        _ => "Playing",
    };
    t_ctx("activity", key).into_owned()
}

/// `relativeTime`: past times never in the future; a future one only ahead.
fn relative_time(ms: Option<i64>, future: bool) -> Option<String> {
    let ms = ms?;
    let mut seconds = (ms - chrono::Utc::now().timestamp_millis()) / 1000;
    if future {
        if seconds <= 0 {
            return None;
        }
    } else {
        seconds = seconds.min(0);
    }
    let size = seconds.abs();
    Some(if size < 3600 {
        relative(seconds / 60, Unit::Minute)
    } else if size < 86400 {
        relative(seconds / 3600, Unit::Hour)
    } else {
        relative(seconds / 86400, Unit::Day)
    })
}

fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    Some(format!(
        "{}://{}",
        scheme.to_ascii_lowercase(),
        host.to_ascii_lowercase()
    ))
}

/// `ownPicture`: a picture only from the media proxy or the file server.
fn own_picture(s: &AppState, url: Option<&String>) -> Option<String> {
    let url = url?;
    let at = origin(url)?;
    let config = s.config.as_ref()?;
    [config.proxy_url(), config.files_url()]
        .into_iter()
        .flatten()
        .any(|host| origin(&host).as_deref() == Some(at.as_str()))
        .then(|| url.clone())
}

/// `safeButtonUrl`: https without a user name.
fn safe_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty() && !authority.contains('@') && !url.chars().any(char::is_whitespace))
        .then(|| url.to_owned())
}

/// The kind's own icon, bare, for an activity without a picture (it was a
/// letter on a pale pink disc, which no coloured profile could carry)
fn kind_icon(kind: &v0::ActivityType) -> &'static str {
    match kind {
        v0::ActivityType::Listening => "headphones",
        v0::ActivityType::Watching => "monitor",
        v0::ActivityType::Streaming => "monitor-arrow-up",
        v0::ActivityType::Competing => "trophy",
        v0::ActivityType::Using => "app-window",
        _ => "game-controller",
    }
}

/// `ActivityArt` (card): the picture, or the kind's icon, and the small
/// picture on the end corner.
fn art(kind: &v0::ActivityType, large: Option<String>, badge: Option<String>) -> gpui::Div {
    let rtl = crate::ui::is_rtl();
    let mut tile = div()
        .relative()
        .flex_shrink_0()
        .size(px(56.))
        .flex()
        .items_center()
        .justify_center();
    tile = match large {
        Some(url) => tile.child(
            img(SharedString::from(url))
                .size(px(56.))
                .rounded(px(12.))
                .object_fit(ObjectFit::Contain),
        ),
        None => tile.child(icons::icon(kind_icon(kind), 36., super::tone::fg_primary())),
    };
    tile.when_some(badge, |d, url| {
        d.child(
            div()
                .absolute()
                .bottom(px(-4.))
                .when(rtl, |d| d.left(px(-4.)))
                .when(!rtl, |d| d.right(px(-4.)))
                .size(px(20.))
                .rounded_full()
                .border_2()
                .border_color(super::tone::bg_raised())
                .bg(super::tone::bg_raised())
                .overflow_hidden()
                .child(
                    img(SharedString::from(url))
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                ),
        )
    })
}

fn link_chip(id: SharedString, label: String, url: String, ltr: bool) -> gpui::Stateful<gpui::Div> {
    let tip = url.clone();
    row()
        .id(id)
        .flex_1()
        .justify_center()
        .gap(px(6.))
        .min_w(px(0.))
        .h(px(32.))
        .px(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(super::tone::border_subtle())
        .bg(super::tone::bg_raised())
        .cursor_pointer()
        .hover(|d| d.bg(super::tone::nav_hover()))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(super::tone::fg_primary())
        .tooltip(crate::ui::profile::glass::tooltip(tip.clone()))
        .on_click(move |_, window, cx| crate::ui::interactions::open_link(&url, window, cx))
        .child(icons::icon(
            "arrow-square-out",
            14.,
            super::tone::fg_primary(),
        ))
        .child(div().truncate().when(ltr, |d| d.text_left()).child(label))
}

/// `ProfileActivity`: nothing without an activity.
pub fn render(
    s: &AppState,
    user: &v0::User,
    is_self: bool,
    asked: Option<Asked>,
    on_ask: Rc<dyn Fn(&mut Window, &mut App)>,
) -> Option<gpui::Div> {
    let list = shown(&user.activities);
    if list.is_empty() {
        return None;
    }
    let mut out = section(Some(t("Activity").into_owned()));
    for (i, a) in list.iter().enumerate() {
        let large = own_picture(s, a.large_image.as_ref());
        let small = own_picture(s, a.small_image.as_ref());
        let (main, badge) = match (large, small) {
            (Some(l), small) => (Some(l), small),
            (None, small) => (small, None),
        };
        let steam = matches!(a.source, v0::ActivitySource::Steam);
        let source = match a.source {
            v0::ActivitySource::Steam => t("From Steam"),
            v0::ActivitySource::Desktop => t("Seen by the Zrzur desktop app"),
            v0::ActivitySource::Rpc => t("Reported by the app"),
            #[allow(unreachable_patterns)]
            _ => t("Set by the bot"),
        }
        .into_owned();
        #[allow(deprecated)]
        let (ends_ms, started_ms) = (
            a.ends_at.as_ref().map(|x| x.to_unix_timestamp_ms()),
            a.started_at.as_ref().map(|x| x.to_unix_timestamp_ms()),
        );
        let when = match relative_time(ends_ms, true) {
            Some(time) => tf("Ends {0}", &[arg(time)]),
            None => match relative_time(started_ms, false) {
                Some(time) => {
                    zrzur_i18n::t_ctx_args("activity", "Started {0}", &[("0", arg(time))])
                }
                None => source.clone(),
            },
        };
        let has_pic = main.is_some();
        let fact = |text: String| {
            div()
                .truncate()
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(super::tone::ink2())
                .child(text)
        };
        let head = row()
            .items_center()
            .gap(px(12.))
            .min_w(px(0.))
            .child(art(&a.kind, main, badge))
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(super::tone::ink2())
                            .child(kind(a)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(super::tone::fg_primary())
                            .child(a.name.clone()),
                    )
                    .when_some(a.details.clone().filter(|d| !d.is_empty()), |d, x| {
                        d.child(fact(x))
                    })
                    .when_some(a.state.clone().filter(|d| !d.is_empty()), |d, x| {
                        d.child(fact(x))
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("activity-time-{i}")))
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(super::tone::fg_muted())
                            .tooltip(crate::ui::profile::glass::tooltip(source.clone()))
                            .child(when),
                    ),
            );
        let mut panel = v_flex()
            .gap(px(12.))
            .min_w(px(0.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(super::tone::panel())
            .child(head);

        // canAskToJoin: never your own; "Mutual" for anyone who sees it, "Friends" for friends
        let askable = !is_self
            && match &a.join_requests {
                Some(v0::JoinAudience::Mutual) => true,
                Some(v0::JoinAudience::Friends) => {
                    user.relationship == v0::RelationshipStatus::Friend
                }
                None => false,
            };
        if askable {
            let label = match asked {
                Some(Asked::Sent) => t("Asked. Waiting for an answer…"),
                Some(Asked::Failed) => t("Couldn't ask. Try again"),
                _ => t("Ask to join"),
            }
            .into_owned();
            let busy = matches!(asked, Some(Asked::Waiting | Asked::Sent));
            let ask = on_ask.clone();
            panel = panel.child(
                row().child(
                    row()
                        .id(SharedString::from(format!("activity-ask-{i}")))
                        .flex_1()
                        .justify_center()
                        .gap(px(6.))
                        .h(px(32.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(super::tone::border_subtle())
                        .bg(super::tone::bg_raised())
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if busy {
                            super::tone::fg_muted()
                        } else {
                            super::tone::fg_primary()
                        })
                        .when(!busy, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(super::tone::nav_hover()))
                                .on_click(move |_, window, cx| ask(window, cx))
                        })
                        .child(icons::icon("user-plus", 14., super::tone::fg_primary()))
                        .child(label),
                ),
            );
        }

        // pageLink: a program the desktop saw has its official page; else
        // the app's own buttons (two at most)
        let page = matches!(a.source, v0::ActivitySource::Desktop)
            .then(|| a.buttons.first().and_then(|b| safe_url(&b.url)))
            .flatten();
        let mut links: Vec<gpui::AnyElement> = Vec::new();
        if let Some(url) = &page {
            let host = url
                .trim_start_matches("https://")
                .split(['/', '?', '#', ':'])
                .next()
                .unwrap_or("")
                .trim_start_matches("www.")
                .to_owned();
            links.push(
                link_chip(
                    SharedString::from(format!("activity-page-{i}")),
                    host,
                    url.clone(),
                    true,
                )
                .into_any_element(),
            );
        } else {
            for (j, b) in a
                .buttons
                .iter()
                .filter_map(|b| safe_url(&b.url).map(|u| (b.label.clone(), u)))
                .take(2)
                .enumerate()
            {
                links.push(
                    link_chip(
                        SharedString::from(format!("activity-button-{i}-{j}")),
                        b.0,
                        b.1,
                        false,
                    )
                    .into_any_element(),
                );
            }
        }
        if !links.is_empty() {
            panel = panel.child(row().gap(px(8.)).min_w(px(0.)).children(links));
        }
        if steam && has_pic {
            panel = panel.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(super::tone::fg_muted())
                    .child(crate::ui::dir_text::says(t("From Steam. Steam is a trademark of Valve Corporation; Zrzur is not affiliated with Valve. Game pictures, achievement names and icons belong to their owners."))),
            );
        }
        out = out.child(panel);
    }
    Some(out)
}

/// `askToJoin`: POST `/game-invites/requests/{user}`.
pub fn ask_to_join(
    state: &gpui::Entity<AppState>,
    user: &str,
    cx: &mut App,
    done: impl FnOnce(bool, &mut gpui::AsyncApp) + 'static,
) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let who = user.to_owned();
    cx.spawn(async move |cx| {
        let result = crate::runtime::run(async move { api.ask_game_invite(&who).await }).await;
        done(matches!(result, Ok(Ok(_))), cx);
    })
    .detach();
}

/// (lane gaps) `useActivityLabel`: "Playing Star Kebab", in the reader's language.
pub fn label(a: &v0::UserActivity) -> String {
    let key = match a.kind {
        v0::ActivityType::Listening => "Listening to {name}",
        v0::ActivityType::Watching => "Watching {name}",
        v0::ActivityType::Streaming => "Streaming {name}",
        v0::ActivityType::Competing => "Competing in {name}",
        v0::ActivityType::Using => "Using {name}",
        _ => "Playing {name}",
    };
    zrzur_i18n::t_args(key, &[("name", crate::ui::arg(a.name.clone()))])
}

/// (lane gaps) `ActivityLine` / `ActivityLineBody`: one line under a name in
/// the member list and the DM list, the main activity's own small picture
/// (16, `ActivityArt size="line"`; the kind's icon without one)
/// and "Playing <name>", 12/16 secondary. Nothing without an activity.
pub fn line(s: &AppState, user: &v0::User) -> Option<gpui::AnyElement> {
    let a = shown(&user.activities).into_iter().next()?;
    let picture =
        own_picture(s, a.large_image.as_ref()).or_else(|| own_picture(s, a.small_image.as_ref()));
    let art = div()
        .flex_shrink_0()
        .size(px(16.))
        .flex()
        .items_center()
        .justify_center();
    let art = match picture {
        // `picture` contain + 22 % corners
        Some(url) => art.child(
            img(SharedString::from(url))
                .size(px(16.))
                .rounded(px(3.5))
                .object_fit(ObjectFit::Contain),
        ),
        None => art.child(icons::icon(kind_icon(&a.kind), 14., tok::fg_secondary())),
    };
    let text = label(&a);
    Some(
        row()
            .id(SharedString::from(format!("activity-line:{}", user.id)))
            .min_w(px(0.))
            .gap(px(6.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(tok::fg_secondary())
            .tooltip(crate::ui::profile::glass::tooltip(text.clone()))
            .child(art)
            .child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .child(crate::ui::dir_text::auto_one(&text)),
            )
            .into_any_element(),
    )
}

/// Debug builds: `activity me <playing|listening|watching|none>` puts made-up
/// activities on a user in this window's memory only (nothing is sent), to
/// look at the panel and the line.
#[cfg(debug_assertions)]
pub fn dev(state: &gpui::Entity<AppState>, who: &str, what: &str, cx: &mut App) {
    let now = chrono::Utc::now();
    let ago = |minutes: i64| {
        (now - chrono::Duration::minutes(minutes))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    };
    let list = match what {
        "none" => serde_json::json!([]),
        "listening" => {
            serde_json::json!([{ "source": "Rpc", "type": "Listening", "name": "Test music", "details": "A track with a rather long name to cut off", "state": "An artist", "started_at": ago(2) }])
        }
        "watching" => {
            serde_json::json!([{ "source": "Rpc", "type": "Watching", "name": "Test film", "started_at": ago(75) }])
        }
        _ => serde_json::json!([
            { "source": "Rpc", "type": "Playing", "name": "Test game", "details": "Level 4", "state": "In a group (2 of 4)", "started_at": ago(42), "join_requests": "Mutual" },
            { "source": "Desktop", "type": "Using", "name": "Test editor", "started_at": ago(190), "buttons": [{ "label": "Page", "url": "https://example.test/" }] },
        ]),
    };
    let list: Vec<v0::UserActivity> = match serde_json::from_value(list) {
        Ok(list) => list,
        Err(e) => return log::warn!("activity: {e}"),
    };
    state.update(cx, |s, cx| {
        if let Some(mut user) = s.store.user(who).cloned() {
            user.activities = list;
            s.store.upsert_user(user);
            cx.notify();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_icon() {
        use v0::ActivityType::*;
        for kind in [Playing, Listening, Watching, Streaming, Competing, Using] {
            assert!(icons::exists(kind_icon(&kind)), "{kind:?}");
        }
    }
}
