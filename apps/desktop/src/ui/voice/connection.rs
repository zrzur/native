//! The call's connection, the way "Voice connected" opens it (the web's
//! `voice/connection/ConnectionDetailsPanel.tsx`, `VoiceRegionName.tsx`,
//! `voiceRegion.ts`, `rtc/voiceNodes.ts`): the voice server, how long the
//! call is on, ping with a line of the last minute, loss, jitter and a
//! verdict by the server's weak-connection numbers (three bars), how it is
//! connected, and what is sent and received. The statistics are read once a
//! second, only while the panel is open. It opens above the voice card of
//! the channel list, as wide as it.
//!
//! Voice server       Frankfurt (fra)
//! Connected for      12:04
//! Ping   ▁▂▁▁▃▁▁     34 ms
//! Packet loss        0.0 %
//! Jitter             3 ms
//! Connection type    UDP

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    PathBuilder, Pixels, StatefulInteractiveElement, Styled, Task, anchored, canvas, deferred, div,
    point, prelude::FluentBuilder as _, px, rgba,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::{Arg, t, t_args};
use zrzur_voice::Signal;
use zrzur_voice::stats::{
    self, Connection, Details, Kind, Label, Level, Shortfall, Snapshot, Source, Stream, Thresholds,
};

use super::{icon, tok};
use crate::state::AppState;
use crate::ui::{arg, is_rtl, tf};
use crate::voice::{self, Phase};

/// Round trip times kept for the little graph (one a second)
const HISTORY: usize = 60;

#[derive(Default)]
struct Ui {
    open: bool,
    details: Option<Details>,
    history: Vec<f64>,
    /// The raw pings of the last readings (the shown one is their average)
    recent: Vec<f64>,
    before: Option<Snapshot>,
    labels: HashMap<String, Label>,
    _watch: Option<Task<()>>,
    /// The voice card's place in the window (the panel opens above it)
    card: Option<Bounds<Pixels>>,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}

/// Is the panel open?
pub fn is_open() -> bool {
    UI.with(|u| u.borrow().open)
}

/// Close it (a new call, the sounds or room controls opening)
pub fn close(cx: &mut App) {
    let was = UI.with(|u| {
        let mut u = u.borrow_mut();
        let was = u.open;
        *u = Ui {
            card: u.card,
            ..Ui::default()
        };
        was
    });
    if was {
        cx.refresh_windows();
    }
}

/// "Voice connected" pressed: open, or close again
pub fn toggle(state: &Entity<AppState>, cx: &mut App) {
    if is_open() {
        close(cx);
        return;
    }
    // one thing above the card at a time
    crate::ui::modals::voice_dialogs::close_room_panel(cx);
    if voice::get(cx).is_some_and(|v| v.read(cx).soundboard_open) {
        voice::set_soundboard_open(false, cx);
    }
    let thresholds = thresholds(state, cx);
    let watch = cx.spawn(async move |cx| {
        loop {
            let reading = cx.update(|cx| voice::get(cx).and_then(|v| v.read(cx).read_stats()));
            let Some(reading) = reading else { break };
            if let Ok(Some((snapshot, labels))) = crate::runtime::run(reading).await {
                let open = UI.with(|u| {
                    let mut u = u.borrow_mut();
                    if !u.open {
                        return false;
                    }
                    let details =
                        stats::summarize(u.before.as_ref(), &snapshot, &labels, &thresholds);
                    let raw = details.rtt_ms;
                    let details = stats::with_average_ping(details, &u.recent, &thresholds);
                    if let Some(rtt) = raw {
                        u.recent.push(rtt);
                        let n = u.recent.len();
                        if n > stats::PING_AVERAGE_OF {
                            u.recent.drain(..n - stats::PING_AVERAGE_OF);
                        }
                        // the graph shows every reading; the number is their average
                        u.history.push(rtt);
                        let n = u.history.len();
                        if n > HISTORY {
                            u.history.drain(..n - HISTORY);
                        }
                    }
                    u.details = Some(details);
                    u.before = Some(snapshot);
                    u.labels = labels;
                    true
                });
                if !open {
                    break;
                }
                let _ = cx.update(|cx| cx.refresh_windows());
            }
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    });
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.open = true;
        u._watch = Some(watch);
    });
    cx.refresh_windows();
}

/// `weakNetworkSettings`: the server's numbers where they make sense
fn thresholds(state: &Entity<AppState>, cx: &App) -> Thresholds {
    let mut t = Thresholds::default();
    let Some(from) = state
        .read(cx)
        .config
        .as_ref()
        .and_then(|c| c.features.get("voice_weak_network").cloned())
    else {
        return t;
    };
    let get = |k: &str| {
        from.get(k)
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite() && *v > 0.)
    };
    if let Some(v) = get("weak_loss_percent") {
        t.weak_loss_percent = v;
    }
    if let Some(v) = get("bad_loss_percent") {
        t.bad_loss_percent = v;
    }
    if let Some(v) = get("weak_rtt_ms") {
        t.weak_rtt_ms = v;
    }
    if let Some(v) = get("bad_rtt_ms") {
        t.bad_rtt_ms = v;
    }
    // "bad" is never easier to reach than "weak"
    t.bad_loss_percent = t.bad_loss_percent.max(t.weak_loss_percent);
    t.bad_rtt_ms = t.bad_rtt_ms.max(t.weak_rtt_ms);
    t
}

/// `nodeCity`: the city key of a node ("fra" -> "frankfurt")
fn node_city(name: &str) -> Option<&'static str> {
    let code: String = name
        .to_lowercase()
        .chars()
        .take_while(|c| c.is_ascii_lowercase())
        .collect();
    Some(match code.as_str() {
        "fra" => "frankfurt",
        "ams" => "amsterdam",
        "lon" => "london",
        "par" => "paris",
        "vie" => "vienna",
        "nyc" => "new_york",
        "sgp" => "singapore",
        "dxb" => "dubai",
        _ => return None,
    })
}

fn city(key: &str) -> String {
    match key {
        "frankfurt" => t("Frankfurt"),
        "amsterdam" => t("Amsterdam"),
        "london" => t("London"),
        "paris" => t("Paris"),
        "vienna" => t("Vienna"),
        "new_york" => t("New York"),
        "singapore" => t("Singapore"),
        _ => t("Dubai"),
    }
    .into_owned()
}

/// The host of an address (`new URL(value).host`)
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// `useVoiceRegion`: (the node's name, "Frankfurt" or "FRA")
fn region(state: &AppState, url: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(url) = url else { return (None, None) };
    let nodes = state
        .config
        .as_ref()
        .map(|c| c.voice_nodes())
        .unwrap_or_default();
    let Some(node) = nodes.into_iter().find(|n| host(&n.public_url) == host(url)) else {
        return (None, None);
    };
    let region = node_city(&node.name)
        .map(city)
        .unwrap_or_else(|| node.name.to_uppercase());
    (Some(node.name), Some(region))
}

/// `VoiceRegionName`: "· Frankfurt" beside "Voice connected"
pub fn region_name(state: &Entity<AppState>, cx: &App) -> Option<AnyElement> {
    let vs = voice::get(cx)?.read(cx);
    if vs.phase != Phase::Connected {
        return None;
    }
    let (_, region) = region(state.read(cx), vs.call_url().as_deref());
    let region = region?;
    Some(
        crate::ui::kit::hrow()
            .min_w_0()
            .overflow_hidden()
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_muted())
            .child(
                div()
                    .flex_none()
                    .when(!is_rtl(), |d| d.mr(px(6.)))
                    .when(is_rtl(), |d| d.ml(px(6.)))
                    .child("·"),
            )
            .child(div().min_w_0().truncate().child(region))
            .into_any_element(),
    )
}

/// (lane functest) where the voice card sits in the window (for the
/// soundboard card above it)
pub fn card_bounds() -> Option<Bounds<Pixels>> {
    UI.with(|u| u.borrow().card)
}

/// Put inside the voice card: notes its place in the window for the panel
pub fn probe() -> AnyElement {
    canvas(
        |bounds, _, _| {
            UI.with(|u| u.borrow_mut().card = Some(bounds));
        },
        |_, _, _, _| {},
    )
    // (lane buttons) pinned to the card's own corner: without an inset the
    // box sat at the padding's start (8 px in and down), so what opened
    // above it stuck out past the card's end and touched its top
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

fn ms(v: Option<f64>) -> String {
    v.map(|v| format!("{} ms", v.round() as i64))
        .unwrap_or_else(|| "—".to_owned())
}

fn join(parts: Vec<Option<String>>) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A `dt` / `dd` pair of the grid: the label at the start, the value at the end
fn row(label: String, value: AnyElement) -> AnyElement {
    let rtl = is_rtl();
    crate::ui::kit::hrow()
        .w_full()
        .items_start()
        .gap(px(12.))
        // the label keeps its words ("Your screen" was cut to "Dein
        // Bildsc..." by the value's hint below it, Maher 2026-12-16): only a
        // long name is cut, at 150; the value takes the rest and its hint wraps
        .child(
            div()
                .flex_none()
                .max_w(px(150.))
                .truncate()
                .text_color(tok::fg_secondary())
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .when(!rtl, |d| d.items_end().text_right())
                .when(rtl, |d| d.items_start())
                .child(value),
        )
        .into_any_element()
}

fn text(s: String) -> AnyElement {
    div().whitespace_nowrap().child(s).into_any_element()
}

fn rows(items: Vec<AnyElement>) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(6.))
        .children(items)
        .into_any_element()
}

/// The section heads ("AUDIO")
fn section(label: String) -> AnyElement {
    div()
        .mt(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(tok::fg_muted())
        .when(is_rtl(), |d| d.text_right())
        .child(label.to_uppercase())
        .into_any_element()
}

/// Three bars that fill with the connection's quality
fn bars(level: Option<Level>) -> AnyElement {
    let dim = tok::fg_muted().opacity(0.35);
    let (lit, color) = match level {
        Some(Level::Good) => (3, tok::presence_online()),
        Some(Level::Weak) => (2, tok::status_warning()),
        Some(Level::Bad) => (1, tok::danger()),
        None => (0, dim),
    };
    let mut b = crate::ui::kit::hrow().items_end().gap(px(2.)).h(px(12.));
    b = if is_rtl() { b.mr(px(8.)) } else { b.ml(px(8.)) };
    b.children([5., 8., 12.].into_iter().enumerate().map(|(i, h)| {
        div()
            .w(px(3.))
            .h(px(h))
            .rounded(px(1.))
            .bg(if i < lit { color } else { dim })
    }))
    .into_any_element()
}

/// Ping over the last minute, as one line (60 × 18)
fn sparkline(values: Vec<f64>) -> AnyElement {
    let rtl = is_rtl();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if values.len() < 2 {
                return;
            }
            let top = values.iter().cloned().fold(100f64, f64::max);
            let mut path = PathBuilder::stroke(px(1.5));
            for (i, v) in values.iter().enumerate() {
                let mut x = i as f32 / (HISTORY - 1) as f32 * 60.;
                if rtl {
                    x = 60. - x;
                }
                let y = 16. - (*v / top) as f32 * 14.;
                let p = point(bounds.origin.x + px(x), bounds.origin.y + px(y));
                if i == 0 {
                    path.move_to(p);
                } else {
                    path.line_to(p);
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, tok::presence_online());
            }
        },
    )
    .w(px(60.))
    .h(px(18.))
    .flex_none()
    .into_any_element()
}

fn name_of(state: &AppState, server: Option<&str>, label: &Label) -> String {
    let who = label
        .who
        .as_deref()
        .map(|u| crate::ui::people::name_in(&state.store, u, server))
        .unwrap_or_default();
    let mine = label.who.is_none();
    let named = |key: &str| t_args(key, &[("who", Arg::Str(who.clone().into()))]);
    match label.source {
        Source::Camera if mine => t("Your camera").into_owned(),
        Source::Camera => named("{who}'s camera"),
        Source::Screen if mine => t("Your screen").into_owned(),
        Source::Screen => named("{who}'s screen"),
        _ if mine => t("Your video").into_owned(),
        _ => named("{who}'s video"),
    }
}

fn shortfall_text(s: &Stream, weak: bool) -> Option<String> {
    Some(
        match s.shortfall? {
            Shortfall::Upload => t("Lower: your upload is too slow for this quality."),
            Shortfall::Cpu => t("Lower: your computer can't encode this quality fast enough."),
            Shortfall::Static => t("Fewer frames: the screen hardly changes, so fewer are sent. This is normal."),
            // on a weak connection the call lowers others' video itself
            Shortfall::Connection if weak => t("Lower: your connection is weak, so the call receives video at a lower quality."),
            Shortfall::Connection => {
                t("Lower: your connection can't take the full quality right now, so the server sends a smaller version.")
            }
            Shortfall::Sender => t("Fewer frames: the screen hardly changes, or the sharer's upload or computer is short."),
        }
        .into_owned(),
    )
}

fn hint(s: String, warn: bool) -> AnyElement {
    div()
        .mt(px(2.))
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(if warn {
            tok::status_warning()
        } else {
            tok::fg_muted()
        })
        .child(s)
        .into_any_element()
}

/// The panel, above the voice card, or nothing while closed. Put it in the
/// voice card (it draws in the window's top layer).
pub fn render(state: &Entity<AppState>, cx: &App) -> Option<AnyElement> {
    let (open, card) = UI.with(|u| (u.borrow().open, u.borrow().card));
    if !open {
        return None;
    }
    let v = voice::get(cx)?;
    let vs = v.read(cx);
    if vs.phase != Phase::Connected || vs.fullscreen {
        return None;
    }
    let card = card?;
    let s = state.read(cx);
    let channel = vs.channel.clone().unwrap_or_default();
    let server = match s.store.channels.get(&channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    let weak = matches!(vs.signal, Some(Signal::Poor) | Some(Signal::Lost));
    let (node, region) = region(s, vs.call_url().as_deref());
    let since = vs
        .joined_at
        .map(|at| stats::format_duration(at.elapsed().as_secs()))
        .unwrap_or_else(|| "—".to_owned());
    let (details, history) = UI.with(|u| (u.borrow().details.clone(), u.borrow().history.clone()));
    let d = details.clone().unwrap_or_default();

    let level_text = match d.level {
        Some(Level::Good) => t("Good"),
        Some(Level::Weak) => t("Weak"),
        Some(Level::Bad) => t("Bad"),
        None => t("Measuring…"),
    }
    .into_owned();
    let connection = match d.connection {
        Some(Connection::Udp) => Some("UDP".to_owned()),
        Some(Connection::Tcp) => Some("TCP".to_owned()),
        Some(Connection::Relay) => Some(match &d.relay_protocol {
            Some(p) if !p.is_empty() => t_args(
                "Relay (TURN, {protocol})",
                &[("protocol", Arg::Str(p.clone().into()))],
            ),
            _ => t("Relay (TURN)").into_owned(),
        }),
        None => None,
    };
    let server_text = {
        let mut parts = Vec::new();
        if let Some(r) = &region {
            parts.push(r.clone());
        }
        if let Some(n) = &node
            && region.as_deref() != Some(n.to_uppercase().as_str())
        {
            parts.push(format!("({n})"));
        }
        if parts.is_empty() {
            "—".to_owned()
        } else {
            parts.join(" ")
        }
    };
    let audio = |out: bool| {
        let list: Vec<&Stream> = d
            .streams
            .iter()
            .filter(|s| s.kind == Kind::Audio && s.out == out)
            .collect();
        if list.is_empty() {
            return "—".to_owned();
        }
        let bitrate = list
            .iter()
            .any(|s| s.bitrate.is_some())
            .then(|| list.iter().map(|s| s.bitrate.unwrap_or(0.)).sum());
        let codec = list.iter().find_map(|s| s.codec.clone());
        let line = join(vec![stats::format_bitrate(bitrate), codec]);
        if line.is_empty() {
            "—".to_owned()
        } else {
            line
        }
    };
    let videos: Vec<&Stream> = d.streams.iter().filter(|s| s.kind == Kind::Video).collect();

    let loss = d
        .loss_percent
        .map(|l| format!("{l:.1} %"))
        .unwrap_or_else(|| "—".to_owned());
    let ping = crate::ui::kit::hrow()
        .gap(px(8.))
        .items_center()
        .child(sparkline(history))
        .child(div().child(ms(d.rtt_ms)))
        .into_any_element();

    let mut body = v_flex()
        .id("connection-details")
        .w(card.size.width)
        .max_h(px(560.))
        .overflow_y_scroll()
        .gap(px(10.))
        .p(px(12.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(rgba(0xa0aaff14))
        .bg(tok::box_bg())
        .shadow(vec![
            gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.7),
                offset: point(px(0.), px(10.)),
                blur_radius: px(28.),
                spread_radius: px(-18.),
                inset: false,
            },
            gpui::BoxShadow {
                color: gpui::hsla(0., 0., 1., 0.05),
                offset: point(px(0.), px(1.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
                inset: true,
            },
        ])
        .text_color(tok::fg_primary())
        .text_size(px(13.))
        // the head: the title with the bars, and close
        .child(
            crate::ui::kit::hrow()
                .gap(px(8.))
                .child(
                    crate::ui::kit::hrow()
                        .flex_1()
                        .items_center()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .child(t("Connection details").into_owned())
                        .child(div().id("connection-level").child(bars(d.level)).tooltip({
                            let level_text = level_text.clone();
                            move |window, cx| {
                                crate::ui::kit::tooltip::tooltip(level_text.clone())(window, cx)
                            }
                        })),
                )
                .child(
                    div()
                        .id("connection-close")
                        .size(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::nav_hover()))
                        .child(icon("x", 16., tok::fg_secondary()))
                        .on_click(|_, _, cx| close(cx)),
                ),
        )
        .child(rows(vec![
            row(t("Voice server").into_owned(), text(server_text)),
            row(t("Connected for").into_owned(), text(since)),
            row(t("Ping").into_owned(), ping),
            row(t("Packet loss").into_owned(), text(loss)),
            row(t("Jitter").into_owned(), text(ms(d.jitter_ms))),
            row(
                t("Connection type").into_owned(),
                text(connection.unwrap_or_else(|| "—".to_owned())),
            ),
        ]))
        .child(section(t("Audio").into_owned()))
        .child(rows(vec![
            row(t("Sending").into_owned(), text(audio(true))),
            row(t("Receiving").into_owned(), text(audio(false))),
        ]));
    if !videos.is_empty() {
        let mut items = Vec::new();
        for stream in videos {
            let line = join(vec![
                stream
                    .width
                    .zip(stream.height)
                    .map(|(w, h)| crate::ui::dir_text::w_by_h(w, h)),
                stream.fps.map(|f| format!("{} fps", f.round() as i64)),
                stats::format_bitrate(stream.bitrate),
                stream.codec.clone(),
            ]);
            let line = if line.is_empty() {
                t("Paused").into_owned()
            } else {
                line
            };
            let value = v_flex()
                .when(!is_rtl(), |d| d.items_end())
                .when(is_rtl(), |d| d.items_start())
                .child(div().whitespace_nowrap().child(line));
            // the notes under the whole row, at its full width (in the value's
            // narrow column "60 fps" fell onto a line of its own)
            let mut notes = v_flex()
                .w_full()
                .when(!is_rtl(), |d| d.items_end().text_right())
                .when(is_rtl(), |d| d.items_start());
            let mut any = false;
            if let Some(target) = stream.label.target {
                let target_line = join(vec![
                    Some(crate::ui::dir_text::w_by_h(target.width, target.height)),
                    target.fps.map(|f| format!("{f} fps")),
                ]);
                let words = if stream.out {
                    tf("Chosen quality: {0}", &[arg(target_line)])
                } else {
                    tf("Sent at up to: {0}", &[arg(target_line)])
                };
                notes = notes.child(hint(words, false));
                any = true;
            }
            if let Some(why) = shortfall_text(stream, weak) {
                notes = notes.child(hint(why, true));
                any = true;
            }
            let r = row(
                name_of(s, server.as_deref(), &stream.label),
                value.into_any_element(),
            );
            items.push(if any {
                v_flex().w_full().child(r).child(notes).into_any_element()
            } else {
                r
            });
        }
        body = body
            .child(section(t("Video and screen share").into_owned()))
            .child(rows(items));
    }
    // (lane e2ee, security M1) `CallEncryptionLock footer`: the last line
    // says the call is end-to-end encrypted, in green as Discord does
    // (security M1) or a warning in its colour while someone does not
    // encrypt or cannot be decrypted
    if let Some((text, ok)) =
        crate::ui::voice::room::call_encryption_text(vs.session.encryption, false)
    {
        let tok = crate::ui::kit::tokens(cx);
        let green = if ok {
            tok.status_success
        } else {
            tok.status_warning
        };
        let lock = if ok {
            "lock-simple"
        } else {
            "lock-simple-open"
        };
        body = body.child(
            crate::ui::kit::hrow()
                .id("connection-e2ee")
                .w_full()
                .items_start()
                .gap(px(4.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(green.opacity(0.12))
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(green)
                .child(
                    div()
                        .h(px(18.))
                        .flex()
                        .items_center()
                        .child(icon(lock, 14., green)),
                )
                .child(crate::ui::dir_text::says(text)),
        );
    }
    // just above the card, at its reading-start edge
    let at = point(
        if is_rtl() {
            card.origin.x + card.size.width
        } else {
            card.origin.x
        },
        card.origin.y - px(8.),
    );
    let anchor = if is_rtl() {
        gpui::Anchor::BottomRight
    } else {
        gpui::Anchor::BottomLeft
    };
    Some(
        deferred(
            anchored()
                .position(at)
                .anchor(anchor)
                .position_mode(gpui::AnchoredPositionMode::Window)
                .child(body.occlude()),
        )
        .with_priority(3)
        .into_any_element(),
    )
}
