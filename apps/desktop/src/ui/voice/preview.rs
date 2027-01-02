//! Who is in a voice channel, under its row in the server sidebar (the
//! web's `features/voice/VoiceChannelPreview.tsx` with its live variant
//! `LiveVoiceChannelPreview.tsx`, and the still of a shared screen shown
//! on hover, `StreamPreviewCard.tsx` with `streamPreviewHover.ts` and
//! `streamPreviewCache.ts`).
//!
//! Outside the call the server's voice states are the truth (`VariantPreview`);
//! in your own call the voice server's live list, mute and speaking take
//! over (`VariantLive`, `InRoom`). Each row: the 24 px avatar with the
//! speaking ring (lights at once, fades slowly), the name, and the voice
//! icons (`VoiceStatefulUserIcons`). A click opens the person's card, a
//! right click the participant menu (local volume, and moderation with the
//! rights).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    Anchor, AnyElement, App, Entity, Image, ImageFormat, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage as _,
    anchored, deferred, div, img, point, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;
use zrzur_voice::VideoSource;

use super::tile::{TileData, user_icons};
use super::tok;
use crate::state::AppState;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::{colors, is_rtl};
use crate::voice::{self, Phase};

/// `streamPreviewCache.ts`: a still is good for 30 seconds
const FRESH: Duration = Duration::from_secs(30);

enum Still {
    Loading,
    Ready(Arc<Image>),
    None,
}

thread_local! {
    /// The row the pointer is on: (channel, user)
    static HOVER: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
    /// Stills already fetched, by (channel, user)
    static STILLS: RefCell<HashMap<(String, String), (Instant, Still)>> = RefCell::new(HashMap::new());
}

/// One row's facts
struct Row {
    id: String,
    speaking: bool,
    muted: bool,
    deafened: bool,
    camera: bool,
    screenshare: bool,
    /// From the live call (no still on hover: you see the screen itself)
    live: bool,
}

/// The rows of `channel`: live while you are in its call, else from the
/// server's voice states
fn rows(state: &Entity<AppState>, channel: &str, cx: &App) -> Vec<Row> {
    let s = state.read(cx);
    let server_list = s.store.voice.get(channel);
    let from_server = |id: &str| server_list.and_then(|l| l.iter().find(|v| v.id == id));
    if let Some(v) = voice::get(cx) {
        let vs = v.read(cx);
        // (fixU) a Disconnected call shows the server's list, not yours
        if vs.in_call(channel) && matches!(vs.phase, Phase::Connected | Phase::Reconnecting) {
            let me = vs.me.clone().unwrap_or_default();
            let mut ids = vec![me.clone()];
            ids.extend(vs.people.iter().map(|p| p.id.clone()));
            return ids
                .into_iter()
                .map(|id| {
                    let media = vs.media_of(&id);
                    let is_me = id == me;
                    let muted = if is_me {
                        vs.muted() || vs.deafened() || !vs.can_speak
                    } else {
                        vs.people
                            .iter()
                            .find(|p| p.id == id)
                            .is_some_and(|p| p.muted)
                    };
                    let deafened = if is_me {
                        vs.deafened()
                    } else {
                        from_server(&id).is_some_and(|v| !v.is_receiving)
                    };
                    Row {
                        speaking: vs.is_speaking(&id),
                        muted,
                        deafened,
                        camera: media.camera,
                        screenshare: media.screen,
                        live: true,
                        id,
                    }
                })
                .collect();
        }
    }
    server_list
        .map(|l| {
            l.iter()
                .map(|v: &v0::UserVoiceState| Row {
                    id: v.id.clone(),
                    speaking: false,
                    muted: !v.is_publishing,
                    deafened: !v.is_receiving,
                    camera: v.camera,
                    screenshare: v.screensharing,
                    live: false,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn server_of(s: &AppState, channel: &str) -> Option<String> {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

/// `mayPreviewStream`: only someone who could walk in sees a still (a
/// locked room shows nothing of what is shared in it)
fn may_preview(s: &AppState, channel: &str) -> bool {
    zrzur_core::permissions::can(
        &s.store,
        channel,
        zrzur_core::permissions::Permission::Connect,
    )
}

/// `VoiceChannelPreview`: the people under the channel's row, or nothing
pub fn render(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<AnyElement> {
    let list = rows(state, channel, cx);
    if list.is_empty() {
        return None;
    }
    let p = colors(cx);
    let s = state.read(cx);
    let server = server_of(s, channel);
    let you_muted = |id: &str| voice::get(cx).is_some_and(|v| v.read(cx).volume(id) == 0.0);
    let hovered = HOVER.with(|h| h.borrow().clone());
    let previewable = may_preview(s, channel);
    // Base: margin-block 4, inline-start 32 (gap-xl), inline-end 8; outline colour
    let mut col = v_flex()
        .min_w_0()
        .my(px(4.))
        .text_color(p.channels_default)
        .rounded(px(10.));
    col = if is_rtl() {
        col.mr(px(32.)).ml(px(8.))
    } else {
        col.ml(px(32.)).mr(px(8.))
    };
    // what they say they are doing, over the people as in the room's head
    if let Some(status) = s.store.voice_status.get(channel) {
        col = col.child(
            div()
                .id(SharedString::from(format!("vc-side-status:{channel}")))
                .min_w_0()
                .truncate()
                .px(px(4.))
                .pb(px(2.))
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(p.fg_muted)
                .when(is_rtl(), |d| d.text_right())
                .child(crate::ui::dir_text::auto_one(status))
                .tooltip(crate::ui::kit::tooltip::tooltip(status.clone())),
        );
    }
    for row in list {
        let member = server.as_deref().and_then(|sv| s.store.member(sv, &row.id));
        let name = crate::ui::people::name_in(&s.store, &row.id, server.as_deref());
        let icons = TileData {
            key: (row.id.clone(), VideoSource::Camera),
            name: String::new(),
            look: Default::default(),
            avatar: None,
            frame: None,
            me: false,
            speaking: row.speaking,
            muted: row.muted,
            deafened: row.deafened,
            muted_by_you: you_muted(&row.id),
            server_muted: member.is_some_and(|m| !m.can_publish),
            server_deafened: member.is_some_and(|m| !m.can_receive),
            camera: row.camera,
            sharing: row.screenshare,
            quality: None,
            image: None,
            stream_audio: false,
            stream_muted: false,
            focused: false,
            screen_full: false,
            live: None,
            watchers: Vec::new(),
            joined: false,
            ask: None,
            menu: None,
        };
        let key = (channel.to_owned(), row.id.clone());
        let hover_card =
            row.screenshare && !row.live && previewable && hovered.as_ref() == Some(&key);
        // the speaking ring: md primary, 2 px, 1 px off the avatar; on at
        // once (90 ms), off slowly (.3 s) — the frame rate shows it at once
        let ring = if row.speaking {
            p.accent_text
        } else {
            gpui::transparent_black()
        };
        let (st, uid, sid) = (state.clone(), row.id.clone(), server.clone());
        let (st2, ch2, uid2) = (state.clone(), channel.to_owned(), row.id.clone());
        let hover_key = key.clone();
        let sharing = row.screenshare && !row.live && previewable;
        let (st3, ch3, uid3) = (state.clone(), channel.to_owned(), row.id.clone());
        col = col.child(
            crate::ui::kit::hrow()
                .id(SharedString::from(format!(
                    "vc-side:{}:{}",
                    channel, row.id
                )))
                .relative()
                .min_w_0()
                .min_h(px(34.))
                .p(px(4.))
                .gap(px(8.))
                .rounded(px(10.))
                .when(row.speaking, |d| d.text_color(p.fg_primary))
                .hover(|d| d.bg(tok::nav_hover()))
                .cursor_pointer()
                .child(
                    div()
                        .flex_none()
                        .size(px(30.))
                        .rounded_full()
                        .border_2()
                        .border_color(ring)
                        .p(px(1.))
                        .m(px(-3.))
                        .child(crate::ui::profile::worn::around(
                            s,
                            &row.id,
                            24.,
                            &format!("vc-side:{channel}"),
                            avatar(user_avatar(s, &row.id, server.as_deref()), 24., &p, None)
                                .into_any_element(),
                            cx,
                        )),
                )
                .child(div().flex_1().min_w_0().overflow_hidden().map(crate::ui::profile::name_style::room).child(
                    crate::ui::profile::name_style::name_in_look(
                        name.clone(),
                        crate::ui::profile::name_style::member_look(s, server.as_deref(), &row.id),
                        15.,
                        22.4,
                        gpui::FontWeight::NORMAL,
                        if row.speaking {
                            p.fg_primary
                        } else {
                            p.channels_default
                        },
                    ),
                ))
                .child(
                    crate::ui::kit::hrow()
                        .flex_none()
                        .gap(px(4.))
                        .children(user_icons(&icons, p.channels_default))
                        // (0072) plays the room's activity
                        .children(
                            crate::ui::activity::shown::plays(channel, &row.id).then(|| {
                                div()
                                    .id(SharedString::from(format!("vc-side-plays:{}", row.id)))
                                    .flex_none()
                                    .child(crate::ui::kit::icon(
                                        crate::ui::room_apps::SIGN,
                                        16.,
                                        p.channels_default,
                                    ))
                                    .tooltip(crate::ui::kit::tooltip::tooltip(
                                        crate::ui::activity::shown::runs_in(channel)
                                            .unwrap_or_default(),
                                    ))
                            }),
                        ),
                )
                .on_hover(move |inside, _, cx| {
                    let changed = HOVER.with(|h| {
                        let mut h = h.borrow_mut();
                        let next = if *inside {
                            Some(hover_key.clone())
                        } else if h.as_ref() == Some(&hover_key) {
                            None
                        } else {
                            h.clone()
                        };
                        let changed = *h != next;
                        *h = next;
                        changed
                    });
                    if changed && sharing {
                        if *inside {
                            fetch_still(&st3, &ch3, &uid3, cx);
                        }
                        cx.refresh_windows();
                    }
                })
                // the small user card at the pointer, as the web's voice preview
                .on_click(move |ev, window, cx| {
                    crate::ui::profile::open_card(window, cx, &st, &uid, sid.clone(), ev.position())
                })
                .on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
                    cx.stop_propagation();
                    crate::ui::menus::open_voice_participant_menu(
                        &st2,
                        &ch2,
                        &uid2,
                        false,
                        ev.position,
                        window,
                        cx,
                    );
                })
                .when(hover_card, |d| d.child(card(&key))),
        );
    }
    // (fixL) inviting is the call bar's button only (Maher 2026-12-19)
    Some(col.into_any_element())
}

thread_local! {
    /// (fixK) the windows (by native handle) with a redraw on its way for the
    /// call timers they show: the main window, and "open in a new window"
    /// side windows, which draw the channel list too (`tabs/side.rs`)
    static TICKING: std::cell::RefCell<std::collections::HashSet<isize>> = std::cell::RefCell::new(Default::default());
}

/// (fixK) Discord's call timer on a voice channel's row: how long the call
/// has been going, from the first person still in it (`joined_at` of the
/// server's voice states); nothing while the room is empty. Redraws itself
/// once a second while it is on screen.
pub fn call_timer(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<AnyElement> {
    let s = state.read(cx);
    let first = s
        .store
        .voice
        .get(channel)?
        .iter()
        .map(|v| v.joined_at.to_unix_timestamp_ms())
        .min()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let ms = now.saturating_sub(first).max(0) as u64;
    Some(timer_text(ms))
}

/// A redraw in a second, asked for while this is drawn: a running time on
/// screen ticks, and nothing wakes once it is gone (one redraw for every
/// timer on screen; the tab bar's call time uses it too).
///
/// (0058) While the window cannot be seen (under the window in front, on no
/// screen, on another desktop) the second passes without a redraw, and the
/// time catches up once it shows again. A room that always has someone in it
/// (a bot in the Listening room) had the whole window drawn once a second
/// behind other windows: 1-2 % of a core for a time nobody saw. Each window
/// waits for itself and redraws only itself; a window that is closed ends
/// its wait (`sight::keep_waiting`).
pub fn tick_each_second() -> gpui::Canvas<()> {
    gpui::canvas(
        |_, window, cx: &mut App| {
            let hwnd = crate::overlay::win::hwnd_of(window);
            if TICKING.with(|t| t.borrow_mut().insert(hwnd)) {
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(1000))
                            .await;
                        if !crate::platform::sight::keep_waiting(hwnd) {
                            break;
                        }
                    }
                    TICKING.with(|t| t.borrow_mut().remove(&hwnd));
                    // gone with its window: nothing to redraw
                    let _ = cx.update(|cx| handle.update(cx, |_, window, _| window.refresh()));
                })
                .detach();
            }
        },
        |_, _, _, _| {},
    )
}

/// The timer's look, with its once-a-second redraw
pub fn timer_text(ms: u64) -> AnyElement {
    let tick = tick_each_second().absolute().size_0();
    crate::ui::kit::tabular(div())
        .relative()
        .flex_none()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(tok::fg_muted())
        .child(tick)
        // digits read left to right in Arabic too
        .child(format!("\u{2066}{}\u{2069}", call_time_text(ms)))
        .into_any_element()
}

/// "0:18", "12:05", "790:39:28" (hours keep counting, as Discord)
pub fn call_time_text(ms: u64) -> String {
    crate::ui::tabs::strip::call_time(ms)
}

/// Ask the server for the still of `user`'s screen (once per 30 s)
fn fetch_still(state: &Entity<AppState>, channel: &str, user: &str, cx: &mut App) {
    let key = (channel.to_owned(), user.to_owned());
    let fresh = STILLS.with(|m| {
        m.borrow()
            .get(&key)
            .is_some_and(|(at, _)| at.elapsed() < FRESH)
    });
    if fresh {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    STILLS.with(|m| {
        m.borrow_mut()
            .insert(key.clone(), (Instant::now(), Still::Loading))
    });
    let (ch, who) = (channel.to_owned(), user.to_owned());
    cx.spawn(async move |cx| {
        let got = crate::runtime::run(async move { api.stream_preview(&ch, &who).await }).await;
        let still = match got {
            Ok(Ok(v)) => {
                let kind = v
                    .get("content_type")
                    .and_then(|c| c.as_str())
                    .unwrap_or("image/jpeg")
                    .to_owned();
                let bytes = v.get("image").and_then(|i| i.as_str()).and_then(base64);
                let format = match kind.as_str() {
                    "image/png" => Some(ImageFormat::Png),
                    "image/webp" => Some(ImageFormat::Webp),
                    "image/jpeg" | "image/jpg" => Some(ImageFormat::Jpeg),
                    _ => None,
                };
                match (bytes, format) {
                    (Some(b), Some(f)) => Still::Ready(Arc::new(Image::from_bytes(f, b))),
                    _ => Still::None,
                }
            }
            _ => Still::None,
        };
        // no still (yet): ask again next time instead of remembering nothing
        STILLS.with(|m| {
            let mut m = m.borrow_mut();
            match still {
                Still::None => {
                    m.insert(key, (Instant::now() - FRESH, Still::None));
                }
                s => {
                    m.insert(key, (Instant::now(), s));
                }
            }
        });
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// `StreamPreviewCard`: above the row, inside the sidebar's column
fn card(key: &(String, String)) -> AnyElement {
    let body = STILLS.with(|m| match m.borrow().get(key).map(|(_, s)| s) {
        Some(Still::Ready(image)) => img(image.clone())
            .w_full()
            .h(px(126.))
            .object_fit(ObjectFit::Contain)
            .rounded(px(8.))
            .bg(tok::bg_input())
            .into_any_element(),
        other => div()
            .w_full()
            .h(px(126.))
            .flex()
            .items_center()
            .justify_center()
            .p(px(12.))
            .rounded(px(12.))
            .bg(tok::box_bg())
            .border_1()
            .border_color(tok::border_subtle())
            .text_size(px(13.))
            .text_color(tok::fg_muted())
            .text_center()
            .child(
                if matches!(other, Some(Still::Loading)) {
                    t("Loading…")
                } else {
                    t("No preview yet")
                }
                .into_owned(),
            )
            .into_any_element(),
    });
    let at = div().absolute().top_0();
    let at = if is_rtl() { at.right_0() } else { at.left_0() };
    at.child(
        deferred(
            anchored()
                .anchor(if is_rtl() {
                    Anchor::BottomRight
                } else {
                    Anchor::BottomLeft
                })
                .offset(point(px(if is_rtl() { -8. } else { 8. }), px(-4.)))
                .child(
                    v_flex()
                        .w(px(240.))
                        .p(px(8.))
                        .gap(px(8.))
                        .rounded(px(crate::ui::kit::shape::menu()))
                        .border_1()
                        .border_color(tok::border_subtle())
                        .bg(tok::bg_popover())
                        .shadow_md()
                        .child(body)
                        .child(
                            div()
                                .px(px(4.))
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(tok::fg_secondary())
                                .child(t("Sharing their screen").into_owned()),
                        ),
                ),
        )
        .with_priority(2),
    )
    .into_any_element()
}

/// Standard base64 (the still comes as text)
fn base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in text.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn call_timer_reads_as_discord() {
        assert_eq!(super::call_time_text(18_000), "0:18");
        assert_eq!(super::call_time_text(2_846_368_000), "790:39:28");
    }

    #[test]
    fn base64_decodes() {
        assert_eq!(super::base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(super::base64("aGk").unwrap(), b"hi");
    }
}
