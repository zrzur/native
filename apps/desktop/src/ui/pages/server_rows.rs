//! (lane pagesx) Rows at the top of a server's channel list:
//! `src/interface/tournaments/TournamentsLink.tsx` (beside Events and the
//! Lobby, while tournaments are on) and
//! `src/interface/navigation/channels/ServerStats.tsx` (the live counters
//! the managers chose, read-only rows with a lock).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};

use crate::state::{AppState, Route};
use crate::ui::home_kit::{hrow, tok};
use crate::ui::kit::icon::icon;

/// `Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits: 2 })`
/// for the app's seven languages.
pub fn compact(value: u64) -> String {
    let code = zrzur_i18n::locale().code();
    let v = value as f64;
    let num = |x: f64, comma: bool| {
        let s = format!("{:.2}", (x * 100.).round() / 100.);
        let s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
        if comma { s.replace('.', ",") } else { s }
    };
    // the plain number with the locale's grouping (de groups from 10 000)
    let plain = |sep: &str, min: u64| {
        let digits = value.to_string();
        if value < min {
            return digits;
        }
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push_str(sep);
            }
            out.push(c);
        }
        out
    };
    let scaled = |units: &[(f64, &str)], comma: bool, space: bool| -> Option<String> {
        units
            .iter()
            .find(|(n, _)| v >= *n)
            .map(|(n, u)| format!("{}{}{}", num(v / n, comma), if space { " " } else { "" }, u))
    };
    let r = match code {
        "ar" => scaled(&[(1e9, "مليار"), (1e6, "مليون"), (1e3, "ألف")], false, true),
        "de" => {
            scaled(&[(1e9, "Mrd."), (1e6, "Mio.")], true, true).or_else(|| Some(plain(".", 10_000)))
        }
        "fr" => scaled(&[(1e9, "Md"), (1e6, "M"), (1e3, "k")], true, true),
        "es" => scaled(&[(1e6, "M"), (1e3, "mil")], true, true),
        "ru" => scaled(&[(1e9, "млрд"), (1e6, "млн"), (1e3, "тыс.")], true, true),
        c if c.starts_with("zh") => scaled(&[(1e8, "亿"), (1e4, "万")], false, false),
        _ => scaled(
            &[(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")],
            false,
            false,
        ),
    };
    r.unwrap_or_else(|| value.to_string())
}

/// `ServerStats`: "Server stats", then one row per chosen counter.
pub fn server_stats(state: &Entity<AppState>, server: &str, cx: &App) -> Option<AnyElement> {
    let s = state.read(cx);
    let srv = s.store.servers.get(server)?;
    let stats = srv.stats.as_ref().filter(|v| !v.is_empty())?;
    let mut section = v_flex().flex_none().gap(px(2.)).child(
        // same look as a category title
        div()
            .pt(px(14.))
            .px(px(18.))
            .pb(px(4.))
            .text_size(px(14.))
            .line_height(px(18.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(tok::fg_muted())
            .child(t("Server stats").into_owned()),
    );
    let rtl = crate::ui::is_rtl();
    for (i, stat) in stats.iter().enumerate() {
        let (glyph, value, key) = match stat {
            v0::ServerStat::Members => {
                ("users", srv.approximate_member_count as u64, "Members: {0}")
            }
            v0::ServerStat::Channels => ("hash", srv.channels.len() as u64, "Channels: {0}"),
            v0::ServerStat::Roles => ("shield", srv.roles.len() as u64, "Roles: {0}"),
            v0::ServerStat::Wings => (
                "lightning",
                srv.supercharge
                    .as_ref()
                    .map(|w| w.count as u64)
                    .unwrap_or(0),
                "Wings: {0}",
            ),
        };
        let label = crate::ui::tf(key, &[crate::ui::arg(compact(value))]);
        section = section.child(
            hrow()
                .id(SharedString::from(format!("server-stat-{i}")))
                .items_center()
                .gap(px(10.))
                .min_h(px(crate::ui::sidebar::ROW))
                .mx(px(8.))
                .px(px(10.))
                .rounded(px(8.))
                .text_color(tok::fg_secondary())
                .text_size(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .tooltip(|window, cx| {
                    crate::ui::kit::tooltip::tooltip(
                        t("Updates by itself. Nobody can open it.").into_owned(),
                    )(window, cx)
                })
                .child(
                    // the icon with a small lock on its lower end corner
                    div()
                        .relative()
                        .flex_none()
                        .child(icon(glyph, 20., tok::fg_muted()))
                        .child(
                            div()
                                .absolute()
                                .bottom(px(-3.))
                                .when(!rtl, |d| d.right(px(-4.)))
                                .when(rtl, |d| d.left(px(-4.)))
                                .size(px(13.))
                                .rounded(px(4.)) // (lane buttons) no icon in a circle
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(tok::bg_page()) // `--z-bg-sidebar` (#11121C)
                                .child(icon("lock-simple", 10., tok::fg_muted())),
                        ),
                )
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(label),
                ),
        );
    }
    Some(section.into_any_element())
}

/// `useLiveMatches` for the row: whether a match of a running tournament is
/// being played, checked at most once a minute per server.
static LIVE: Mutex<Option<HashMap<String, (Instant, bool)>>> = Mutex::new(None);

/// A tournament or one of its matches changed: ask again at the next draw,
/// so LIVE goes as soon as the last match ends (not up to a minute later).
pub fn live_changed(server: &str) {
    if let Some(map) = LIVE.lock().unwrap().as_mut()
        && let Some(entry) = map.get_mut(server)
    {
        // stale, the last answer kept until the new one comes
        if let Some(at) = Instant::now().checked_sub(Duration::from_secs(120)) {
            entry.0 = at;
        }
    }
}

fn live_now(state: &Entity<AppState>, server: &str, cx: &App) -> bool {
    let mut guard = LIVE.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    let (stale, live) = match map.get(server) {
        Some((at, live)) => (at.elapsed() > Duration::from_secs(60), *live),
        None => (true, false),
    };
    if !stale {
        return live;
    }
    map.insert(server.to_owned(), (Instant::now(), live));
    drop(guard);
    let Some(api) = state.read(cx).api.clone() else {
        return live;
    };
    let (state, server) = (state.clone(), server.to_owned());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let sv = server.clone();
        let found = crate::runtime::run(async move {
            use super::tournaments::data::{TournamentCall as Tc, tref};
            let list = api
                .tournament(&Tc::List {
                    server: sv.clone(),
                    status: Some("Running".into()),
                    before: None,
                    limit: Some(50),
                })
                .await?;
            for t in super::tournaments::data::list_of(&list, "tournaments") {
                let id = super::tournaments::data::id(&t).to_owned();
                let answer = api.tournament(&Tc::Matches(tref(&sv, &id))).await?;
                // a bye is "Done" with one side: not a match
                if super::tournaments::data::list_of(&answer, "matches")
                    .iter()
                    .any(|m| m.get("status").and_then(Value::as_str) == Some("Running"))
                {
                    return Ok::<bool, zrzur_core::ApiError>(true);
                }
            }
            Ok(false)
        })
        .await;
        if let Ok(Ok(found)) = found {
            let changed = {
                let mut guard = LIVE.lock().unwrap();
                let map = guard.get_or_insert_with(HashMap::new);
                let before = map.get(&server).map(|e| e.1);
                map.insert(server.clone(), (Instant::now(), found));
                before != Some(found)
            };
            if changed {
                cx.update(|cx| state.update(cx, |_, cx| cx.notify()));
            }
        }
    })
    .detach();
    live
}

/// `TournamentsLink`: the trophy row, only while the server has tournaments
/// on; the small LIVE badge while a match is being played right now.
pub fn tournaments_link(state: &Entity<AppState>, server: &str, cx: &App) -> Option<AnyElement> {
    let s = state.read(cx);
    let srv = s.store.servers.get(server)?;
    if !srv.tournaments.as_ref().is_some_and(|t| t.enabled) {
        return None;
    }
    let live = live_now(state, server, cx);
    let current = matches!(&crate::ui::sidebar::list_route(s), Route::ServerTournaments { server: sv, .. } if sv == server);
    let (st, sv) = (state.clone(), server.to_owned());
    let fg = if current {
        tok::fg_primary()
    } else {
        tok::fg_secondary()
    };
    Some(
        crate::ui::sidebar::top_row(
            SharedString::from(format!("tournaments-link-{server}")),
            icon("trophy", 20., fg),
            t("Tournaments").into_owned(),
            current,
        )
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                s.navigate(
                    Route::ServerTournaments {
                        server: sv.clone(),
                        path: vec![],
                    },
                    cx,
                )
            })
        })
        .when(live, |d| {
            d.child(super::tournaments::parts::live_badge(
                t_ctx("tournament status", "Live").into_owned(),
                true,
            ))
        })
        .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_en() {
        zrzur_i18n::set_locale(zrzur_i18n::Locale::En);
        assert_eq!(compact(999), "999");
        assert_eq!(compact(3080), "3.08K");
        assert_eq!(compact(15400), "15.4K");
        assert_eq!(compact(2_500_000), "2.5M");
    }
}
