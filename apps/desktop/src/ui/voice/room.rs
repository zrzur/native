//! The call itself (the web's `callCard/VoiceCallCardActiveRoom.tsx`): the
//! weak-network sign, the tiles in a grid (or one large with the others in
//! a strip under it, `CallFocus.tsx`), and the row under the call: the
//! notices (`VoiceCallCardStatus.tsx`), the call buttons on the whole window
//! only (`VoiceCallCardActions.tsx`: on desktop they are in the voice card
//! of the channel list), "Hide others" and full screen.
//!
//! Used by the voice channel page and by a direct message or group call.

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder,
    px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;
use zrzur_voice::{Signal, VideoSource};

use super::tile::{self, TileData};
use super::{icon, tok};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::user_avatar;
use crate::ui::kit::alive;
use crate::voice::{self, Notice, Phase, VoiceState};

thread_local! {
    /// The call area's size (`--vc-w`, `--vc-h`), measured when drawn
    /// (0058) by window: the call can be open in its own window too, and one
    /// place for both had each draw at the other's size
    static AREA: Areas = Default::default();
    /// (lane perffix) the place of a shared screen shown alone
    static FULL_AREA: Areas = Default::default();
}

type Areas = std::cell::RefCell<std::collections::HashMap<gpui::WindowId, (f32, f32)>>;

/// The size last measured in this window
fn area_of(slot: &'static std::thread::LocalKey<Areas>, window: &Window) -> (f32, f32) {
    slot.with(|a| a.borrow().get(&window.window_handle().window_id()).copied())
        .unwrap_or((800., 450.))
}

/// Measures the element it fills; a new size draws the window again
fn measure() -> impl IntoElement {
    measure_into(&AREA)
}

fn measure_into(slot: &'static std::thread::LocalKey<Areas>) -> impl IntoElement {
    canvas(
        move |bounds, window, cx| {
            let size = (bounds.size.width / px(1.), bounds.size.height / px(1.));
            if slot.with(|a| {
                a.borrow_mut()
                    .insert(window.window_handle().window_id(), size)
            }) != Some(size)
            {
                crate::ui::kit::remeasure::redraw(window, cx);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// The largest `ratio`-shaped box inside `w` x `h`
fn fit_in(w: f32, h: f32, ratio: f32) -> (f32, f32) {
    let (w, h) = (w.max(1.), h.max(1.));
    if w / h > ratio {
        (h * ratio, h)
    } else {
        (w, w / ratio)
    }
}

/// The tiles of the call: each person (you first), and right after them
/// their shared screen
fn member_of<'a>(s: &'a AppState, server: Option<&str>, user: &str) -> Option<&'a v0::Member> {
    s.store.member(server?, user)
}

pub fn tiles(state: &Entity<AppState>, vs: &VoiceState, cx: &App) -> Vec<TileData> {
    view_options(
        everyone(state, vs, cx),
        vs.hide_own_camera,
        vs.hide_without_video,
    )
}

/// Everybody in the call, whatever the call's menu leaves out
pub fn everyone(state: &Entity<AppState>, vs: &VoiceState, cx: &App) -> Vec<TileData> {
    let s = state.read(cx);
    let Some(channel) = vs.channel.clone() else {
        return Vec::new();
    };
    let server = match s.store.channels.get(&channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    let me = vs.me.clone().unwrap_or_default();
    let from_server = |id: &str| {
        s.store
            .voice
            .get(&channel)
            .and_then(|l| l.iter().find(|v| v.id == id).cloned())
    };
    let mut ids = vec![me.clone()];
    ids.extend(vs.people.iter().map(|p| p.id.clone()));
    let mut out = Vec::new();
    for id in ids {
        let is_me = id == me;
        let media = vs.media_of(&id);
        let (muted, deafened) = if is_me {
            (vs.muted() || vs.deafened() || !vs.can_speak, vs.deafened())
        } else {
            let p = vs.people.iter().find(|p| p.id == id);
            (
                p.is_some_and(|p| p.muted),
                from_server(&id).is_some_and(|v| !v.is_receiving),
            )
        };
        let person = TileData {
            key: (id.clone(), VideoSource::Camera),
            name: crate::ui::people::name_in(&s.store, &id, server.as_deref()),
            look: crate::ui::profile::name_style::member_look(s, server.as_deref(), &id).on_plate(),
            avatar: user_avatar(s, &id, server.as_deref()),
            frame: crate::ui::profile::worn::still_of(s, &id),
            me: is_me,
            speaking: vs.is_speaking(&id),
            muted,
            deafened,
            muted_by_you: !is_me && vs.volume(&id) == 0.0,
            // server-wide voice mute and deafen: yours from the call, others' from their member
            server_muted: if is_me {
                !vs.can_speak
            } else {
                member_of(s, server.as_deref(), &id).is_some_and(|m| !m.can_publish)
            },
            server_deafened: if is_me {
                !vs.can_hear
            } else {
                member_of(s, server.as_deref(), &id).is_some_and(|m| !m.can_receive)
            },
            camera: media.camera,
            sharing: media.screen,
            quality: if is_me {
                vs.signal
            } else {
                vs.quality.get(&id).copied()
            },
            image: if media.camera {
                vs.images.get(&(id.clone(), VideoSource::Camera)).cloned()
            } else {
                None
            },
            stream_audio: false,
            stream_muted: false,
            focused: vs.focus.as_ref() == Some(&(id.clone(), VideoSource::Camera)),
            screen_full: false,
            live: None,
            watchers: Vec::new(),
            joined: true,
            ask: None,
            menu: Some((state.clone(), channel.clone())),
        };
        let screen = media.screen.then(|| {
            let key = (id.clone(), VideoSource::Screen);
            let image = vs.images.get(&key).cloned();
            let live = if is_me {
                vs.share_info()
                    .map(|((w, h), l)| format!("{}p {}", h.min(w), l.fps))
                    .filter(|_| image.is_some())
            } else {
                image.as_ref().map(|i| {
                    let size = i.size(0);
                    format!("{}p", size.height.0.min(size.width.0))
                })
            };
            TileData {
                key: key.clone(),
                image,
                stream_audio: media.screen_audio,
                stream_muted: vs.stream_muted.contains(&id),
                focused: vs.focus.as_ref() == Some(&key),
                screen_full: vs.screen_full.as_ref() == Some(&key),
                live,
                watchers: watchers(
                    s.store
                        .voice
                        .get(&channel)
                        .map(Vec::as_slice)
                        .unwrap_or_default(),
                    &id,
                )
                .map(|v| crate::ui::people::name_in(&s.store, v, server.as_deref()))
                .collect(),
                ask: vs.unwatched(&id).then(|| {
                    crate::ui::activity::shown::on_tile(&channel)
                        .unwrap_or_else(|| (zrzur_i18n::t("Activities").into_owned(), false))
                }),
                speaking: false,
                ..person.clone()
            }
        });
        out.push(person);
        out.extend(screen);
    }
    out
}

/// Who has `sharer`'s screen open, as each one's app told the server
fn watchers<'a>(seats: &'a [v0::UserVoiceState], sharer: &'a str) -> impl Iterator<Item = &'a str> {
    seats
        .iter()
        .filter(move |v| v.id != sharer && v.watching.iter().any(|w| w == sharer))
        .map(|v| v.id.as_str())
}

/// The call's "More" options on the tiles: your own camera shows your
/// picture instead; people without a camera (and not sharing) leave the
/// tiles. If that would leave nothing, everyone stays.
pub(crate) fn view_options(
    mut tiles: Vec<TileData>,
    hide_own_camera: bool,
    hide_without_video: bool,
) -> Vec<TileData> {
    if hide_own_camera {
        for t in tiles
            .iter_mut()
            .filter(|t| t.me && t.key.1 == VideoSource::Camera)
        {
            t.image = None;
            t.camera = false;
        }
    }
    if hide_without_video {
        let kept: Vec<TileData> = tiles
            .iter()
            .filter(|t| t.key.1 == VideoSource::Screen || t.camera)
            .cloned()
            .collect();
        if !kept.is_empty() {
            return kept;
        }
    }
    tiles
}

/// The call's "More" menu (Discord's "..."): the grid, your own camera,
/// people without video, and the voice settings.
pub(crate) fn more_menu(
    state: &Entity<AppState>,
    at: gpui::Point<gpui::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    use crate::ui::menus::{self, Entry, Item, Menu};
    let st = state.clone();
    let build: menus::Build = std::rc::Rc::new(move |_, cx| {
        let Some(v) = voice::get(cx) else {
            return Menu::new(vec![]);
        };
        let vs = v.read(cx);
        let (grid, own, without) = (
            vs.focus.is_none(),
            !vs.hide_own_camera,
            !vs.hide_without_video,
        );
        let check = |item: Item, on: bool| if on { item.action("check") } else { item };
        let (st, st2) = (st.clone(), st.clone());
        let mut menu = Menu::new(vec![
            Entry::from(check(
                Item::new("vc-more-grid", t("Grid view").into_owned())
                    .keep_open()
                    .on(|_, cx| {
                        voice::update(cx, |vs, _| vs.focus = None);
                        menus::refresh(cx);
                    }),
                grid,
            )),
            Entry::from(check(
                Item::new("vc-more-own", t("Show my own camera").into_owned())
                    .keep_open()
                    .on(|_, cx| {
                        voice::update(cx, |vs, _| vs.hide_own_camera = !vs.hide_own_camera);
                        menus::refresh(cx);
                    }),
                own,
            )),
            Entry::from(check(
                Item::new(
                    "vc-more-without",
                    t("Show people without video").into_owned(),
                )
                .keep_open()
                .on(|_, cx| {
                    voice::update(cx, |vs, _| vs.hide_without_video = !vs.hide_without_video);
                    menus::refresh(cx);
                }),
                without,
            )),
            Entry::Divider,
            Item::new("vc-more-settings", t("Voice settings").into_owned())
                .icon("sliders-horizontal")
                .on(move |_, cx| {
                    st.update(cx, |s, cx| {
                        s.open_settings(crate::state::SettingsTarget::User("voice".into()), cx)
                    })
                })
                .into(),
        ]);
        if let Some((name, report)) = crate::ui::activity::to_report(&st2, cx) {
            menu.entries.push(
                Item::new(
                    "vc-more-report",
                    zrzur_i18n::t_args("Report {0}", &[("0", name.into())]),
                )
                .icon("flag")
                .on(report)
                .into(),
            );
        }
        menu.min_w = 260.;
        menu
    });
    menus::open_at(at, Some(state), build, window, cx);
}

/// The speaking ring's glow reaches 3 px outside a tile (kit presence
/// `Ring`): the tiles keep that much room from the scrolled area's edges,
/// which cut it otherwise
const RING_ROOM: f32 = 4.;
/// People side by side under a large tile
const PER_ROW: usize = 4;
const TOGGLE_H: f32 = 28.;

/// (Maher 2026-12-21) The people under a large tile: never more than four in
/// a row and always four whole ones, the rest four by four beneath. Two rows
/// at once (one in a low call); with more, a part of the next one shows and
/// the wheel goes on. Gives a tile's width and height and the rows' height.
pub(super) fn others_rows(n: usize, w: f32, h: f32) -> (f32, f32, f32) {
    let gap = 8.;
    let total = n.div_ceil(PER_ROW).max(1);
    let shown = total.min(if h < 420. { 1 } else { 2 });
    let share = if shown == 1 { 0.2 } else { 0.34 };
    let by_h = ((h * share - gap * (shown as f32 - 1.)) / shown as f32).max(72.) * 16. / 9.;
    let tile_w = by_h
        .min((w - gap * (PER_ROW as f32 - 1.)) / PER_ROW as f32)
        .max(1.);
    let tile_h = tile_w * 9. / 16.;
    let more = if total > shown {
        gap + tile_h * 0.3
    } else {
        0.
    };
    (
        tile_w,
        tile_h,
        shown as f32 * tile_h + (shown as f32 - 1.) * gap + more,
    )
}

/// The people of [`others_rows`], everyone but `big`
pub(super) fn others_grid(
    list: &[TileData],
    big: &TileData,
    (tile_w, tile_h, height): (f32, f32, f32),
    p: &Palette,
) -> AnyElement {
    let gap = 8.;
    let row_w = PER_ROW as f32 * tile_w + (PER_ROW as f32 - 1.) * gap + 1.;
    let mut rows = crate::ui::kit::hrow()
        .flex_none()
        .w(px(row_w))
        .flex_wrap()
        .justify_center()
        .gap(px(gap));
    for d in list.iter().filter(|d| d.key != big.key) {
        rows = rows.child(div().flex_none().child(tile::render(d, tile_w, tile_h, p)));
    }
    v_flex()
        .id("vc-others-rows")
        .flex_none()
        .w_full()
        .h(px(height + RING_ROOM * 2.))
        .p(px(RING_ROOM))
        .items_center()
        .overflow_y_scroll()
        .child(rows)
        .into_any_element()
}

/// Hides the people under a large tile and brings them back: right above
/// them, with how many they are
fn others_toggle(shown: bool, n: usize) -> AnyElement {
    let label = if shown {
        t("Hide others")
    } else {
        t("Show others")
    }
    .into_owned();
    crate::ui::kit::hrow()
        .flex_none()
        .w_full()
        .h(px(TOGGLE_H))
        .justify_center()
        .child(
            crate::ui::kit::hrow()
                .id("vc-others")
                .h(px(TOGGLE_H))
                .px(px(10.))
                .gap(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_secondary())
                .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                .active(|d| d.opacity(0.8))
                .on_click(|_, _, cx| voice::toggle_show_bar(cx))
                .child(icon("users", 16., tok::fg_secondary()))
                .child(label)
                .child(div().text_color(tok::fg_muted()).child(n.to_string()))
                .child(icon(
                    if shown { "caret-down" } else { "caret-up" },
                    14.,
                    tok::fg_muted(),
                )),
        )
        .into_any_element()
}

/// `Participants`: the grid, or the focus and the others under it
fn participants(
    list: &[TileData],
    gone: &[(String, TileData, f32)],
    vs: &VoiceState,
    p: &Palette,
    window: &Window,
) -> AnyElement {
    let (aw, ah) = area_of(&AREA, window);
    let (aw, ah) = ((aw - RING_ROOM * 2.).max(1.), (ah - RING_ROOM * 2.).max(1.));
    let gap = 8.;
    let focused = vs
        .focus
        .as_ref()
        .and_then(|k| list.iter().find(|d| &d.key == k));
    let call = v_flex()
        .id("vc-call")
        .relative()
        .flex_1()
        .min_h_0()
        .gap(px(4.))
        .child(measure());
    match focused {
        None => {
            // (fixK) Discord's grid: the rows and columns that give the
            // largest 16:9 tiles in the place (two people in a tall call sit
            // one above the other, not side by side and small)
            let n = (list.len() + gone.len()).max(1);
            let (cols, w) = best_grid(n, aw, ah, gap);
            // whole pixels: rounded up one by one, the last tile of a full
            // row went to a row of its own and was cut
            let w = w.max(160.).min(aw).max(1.).floor();
            let h = w * 9. / 16.;
            let grid_w = (cols as f32 * w + (cols as f32 - 1.) * gap + 1.).min(aw.max(1.));
            // as high as the place, in px: `min_h_full` had no height to go by,
            // and beside the chat the tiles stuck to the top
            let mut grid = crate::ui::kit::hrow()
                .w(px(grid_w))
                .self_center()
                .flex_wrap()
                .justify_center()
                .content_center()
                .min_h(px((ah - 1.).max(0.).floor()))
                .gap(px(gap));
            for d in list {
                grid = grid.child(tile::render(d, w, h, p));
            }
            for (_, d, t) in gone {
                let e = crate::ui::kit::presence::Curve::Bezier(0.4, 0., 1., 1.).ease(*t);
                let ghost = crate::ui::kit::pop::as_ghost(|| tile::render(d, w, h, p));
                grid = grid.child(
                    div()
                        .flex_none()
                        .opacity(1. - e)
                        .relative()
                        .top(px(8. * e))
                        .child(ghost),
                );
            }
            call.overflow_y_scroll()
                .child(
                    div()
                        .flex_none()
                        .w_full()
                        .flex()
                        .justify_center()
                        .p(px(RING_ROOM))
                        .child(grid),
                )
                .into_any_element()
        }
        Some(big) => {
            let others = list.iter().filter(|d| d.key != big.key).count();
            let row = others_rows(others, aw, ah);
            let strip_h = if vs.show_bar && others > 0 {
                row.2 + 4. + RING_ROOM * 2.
            } else {
                0.
            };
            let bar_h = if others > 0 { TOGGLE_H + 4. } else { 0. };
            let fh = (ah - strip_h - bar_h - RING_ROOM * 2.).max(60.);
            // a picture keeps its own shape; a person 16:9
            let (w, h) = match &big.image {
                Some(img) => {
                    let s = img.size(0);
                    let r = (s.width.0 as f32 / s.height.0.max(1) as f32).max(0.1);
                    let w = aw.min(fh * r);
                    (w, w / r)
                }
                None => {
                    let h = fh.min(aw * 9. / 16.);
                    (h * 16. / 9., h)
                }
            };
            let focus_box = div()
                .h_0()
                .flex_1()
                .flex()
                .flex_col()
                .justify_center()
                .items_center()
                .min_w_0()
                .max_w_full()
                .p(px(RING_ROOM))
                .child(tile::render(big, w, h, p));
            let strip = (vs.show_bar && others > 0).then(|| others_grid(list, big, row, p));
            call.child(focus_box)
                .children((others > 0).then(|| others_toggle(vs.show_bar, others)))
                .children(strip)
                .into_any_element()
        }
    }
}

/// (fixK) The columns, and the tile width, that make `n` 16:9 tiles as
/// large as `w` x `h` allows with `gap` between them
pub(crate) fn best_grid(n: usize, w: f32, h: f32, gap: f32) -> (usize, f32) {
    let n = n.max(1);
    let mut best = (1, 0.);
    for cols in 1..=n {
        let rows = n.div_ceil(cols);
        let by_w = (w - gap * (cols as f32 - 1.)) / cols as f32;
        let by_h = (h - gap * (rows as f32 - 1.)) / rows as f32 * 16. / 9.;
        let tile = by_w.min(by_h);
        if tile > best.1 + 0.5 {
            best = (cols, tile);
        }
    }
    best
}

/// `WeakNetworkSign`: only on a weak or lost connection
fn weak_network(vs: &VoiceState) -> Option<AnyElement> {
    let bad = match vs.signal {
        Some(Signal::Poor) => false,
        Some(Signal::Lost) => true,
        _ => return None,
    };
    let text = if bad {
        t("Very weak connection. Video is paused, sound stays on.")
    } else {
        t("Weak connection. Video is lowered to keep the call.")
    };
    Some(
        crate::ui::kit::hrow()
            .flex_none()
            .gap(px(8.))
            .min_h(px(36.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(10.))
            .border_1()
            .border_color(tok::border_subtle())
            .bg(tok::bg_sidebar())
            .text_color(tok::fg_primary())
            .child(icon("wifi-slash", 18., tok::status_warning()))
            .child(
                div()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(text.into_owned()),
            )
            .into_any_element(),
    )
}

fn notice_text(n: Notice) -> String {
    match n {
        Notice::Reconnected => t("Reconnected"),
        Notice::InputFallback => t("Microphone unplugged. Using the default microphone."),
        Notice::InputRestored => t("Your microphone is back."),
        Notice::OutputFallback => t("Speaker unplugged. Using the default speaker."),
        Notice::OutputRestored => t("Your speaker is back."),
    }
    .into_owned()
}

/// `VoiceCallCardStatus`; `notices_only` on desktop (the voice card in the
/// channel list already says "Connected")
pub fn status(vs: &VoiceState, notices_only: bool, state: &Entity<AppState>) -> AnyElement {
    let (text, color) = match vs.phase {
        Phase::Connected => (t("Connected"), tok::presence_online()),
        Phase::Connecting => (t("Connecting"), tok::fg_muted()),
        Phase::Reconnecting => (t("Connection lost. Reconnecting…"), tok::fg_muted()),
        Phase::Idle | Phase::Disconnected => (t("Disconnected"), tok::fg_muted()),
    };
    let mut row = crate::ui::kit::hrow()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w_0()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color);
    if let Some(e) = &vs.error {
        row = row.child(
            div()
                .min_w_0()
                .when(!crate::ui::is_rtl(), |d| d.mr(px(8.)))
                .when(crate::ui::is_rtl(), |d| d.ml(px(8.)))
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(tok::status_warning())
                .child(call_error_text(e)),
        );
    }
    if !notices_only {
        row = row
            .child(crate::ui::voice_panel::signal_bars(
                vs.phase, vs.signal, 18.,
            ))
            // "Connected" fades after a few seconds on the web: kept short here
            .when(vs.phase != Phase::Connected, |r| {
                r.child(
                    div()
                        .when(!crate::ui::is_rtl(), |d| d.pl(px(8.)))
                        .when(crate::ui::is_rtl(), |d| d.pr(px(8.)))
                        .child(text.into_owned()),
                )
            });
    }
    // (security M1) `CallEncryptionLock warningsOnly`: a call that should be
    // encrypted says so when someone is not, or cannot be decrypted
    if let Some((text, _)) = call_encryption_text(vs.encryption, true) {
        row = row.child(
            crate::ui::kit::hrow()
                .min_w_0()
                .items_start()
                .gap(px(4.))
                .when(!crate::ui::is_rtl(), |d| d.ml(px(8.)))
                .when(crate::ui::is_rtl(), |d| d.mr(px(8.)))
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tok::status_warning())
                .child(div().h(px(18.)).flex().items_center().child(icon(
                    "lock-simple-open",
                    14.,
                    tok::status_warning(),
                )))
                .child(crate::ui::dir_text::says(text)),
        );
    }
    if let Some(n) = vs.notice {
        row = row.child(
            div()
                .min_w_0()
                .space_start(px(8.))
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tok::fg_secondary())
                .child(notice_text(n)),
        );
    }
    // (fixU) after reconnecting failed (or the room closed): one press
    // joins the same channel again (`RejoinSlot`)
    if vs.phase == Phase::Disconnected && vs.channel.is_some() && vs.session.can_rejoin {
        let st = state.clone();
        row = row.child(
            div()
                .flex_none()
                .when(!crate::ui::is_rtl(), |d| d.ml(px(8.)))
                .when(crate::ui::is_rtl(), |d| d.mr(px(8.)))
                .child(
                    crate::ui::kit::Button::new("voice-rejoin")
                        .size(crate::ui::kit::ButtonSize::Sm)
                        .label(t("Rejoin").into_owned())
                        .on_click(move |_, _, cx| crate::voice::rejoin(&st, cx)),
                ),
        );
    }
    row.into_any_element()
}

/// Beside more buttons there may be no room for this one: then it goes
/// whole (it wraps out of sight), not a slice of it.
fn whole_or_none(button: AnyElement) -> gpui::Div {
    div()
        .flex()
        .flex_wrap()
        .w(px(36.))
        .h(px(36.))
        .min_w_0()
        .overflow_hidden()
        .child(div().w(px(0.)).h(px(36.)))
        .child(button)
}

/// `IconButton size="sm" variant="toolbar"` (36 px, toolbar colours)
/// (fixL) `on` gets the window the click came from: a handler that asked
/// `cx.active_window()` for it and called `update` got nothing back, as that
/// window is the one handling the click (the call bar's invite did nothing)
fn toolbar_button(
    id: &'static str,
    glyph: &'static str,
    label: String,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .size(px(36.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .relative()
        .rounded(px(10.))
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        // (lane fixJ) the icon gives in on a press
        .child(crate::ui::kit::alive::layer(
            id,
            crate::ui::kit::alive::Feel::press(),
            move |pose| {
                super::vector_icon(glyph, 20., tok::icon_neutral())
                    .with_transformation(pose.transformation())
                    .into_any_element()
            },
        ))
        .child(crate::ui::kit::alive::sensor(id))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(move |_, window, cx| {
            log::info!("call bar: {id}");
            on(window, cx)
        })
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tone {
    Neutral,
    Off,
    On,
    Danger,
}

/// `ControlButton size="sm"`: a 48 px rounded square
pub(crate) fn control(
    id: &'static str,
    glyph: &'static str,
    label: String,
    tone: Tone,
    disabled: bool,
    on: impl Fn(&mut App) + 'static,
) -> AnyElement {
    control_in(id, glyph, label, tone, disabled, move |_, cx| on(cx))
}

/// The same button for one that opens something in the window
pub(crate) fn control_in(
    id: &'static str,
    glyph: &'static str,
    label: String,
    tone: Tone,
    disabled: bool,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let raised = tok::bg_raised();
    let (fg, bg, hover) = match tone {
        Tone::Neutral => (
            tok::fg_primary(),
            crate::ui::frame::mix(tok::fg_primary(), raised, 0.10),
            crate::ui::frame::mix(tok::fg_primary(), raised, 0.18),
        ),
        Tone::Off => (
            tok::danger(),
            tok::danger_muted(),
            crate::ui::frame::mix(tok::danger(), raised, 0.30),
        ),
        Tone::On => (
            tok::on_accent(),
            crate::ui::frame::tok::current().accent_fill,
            tok::accent_hover(),
        ),
        Tone::Danger => (
            tok::on_accent(),
            tok::danger_strong(),
            crate::ui::frame::mix(gpui::black(), tok::danger_strong(), 0.12),
        ),
    };
    // (trial, Maher) the kit's edge on the tile: the neutral one, muted in
    // its red, and the solid fills (camera on, hang up) as the kit's buttons
    let edge = {
        use crate::ui::kit::{ButtonVariant, button};
        let t = crate::ui::frame::tok::current();
        match tone {
            _ if disabled || !button::neutral_on() => vec![],
            Tone::Neutral => button::neutral_edge(None, &t),
            Tone::Off => button::neutral_edge(Some(fg), &t),
            Tone::On => button::lift(ButtonVariant::Filled, None, &t),
            Tone::Danger => button::lift(ButtonVariant::Error, None, &t),
        }
    };
    // (lane fixJ) Discord's call buttons: the tile gives in on a press and
    // springs back, the icon rises a little on hover; hang up wiggles
    let feel = if tone == Tone::Danger {
        alive::Feel::wiggle()
    } else {
        alive::Feel::lift()
    };
    div()
        .id(id)
        .relative()
        .h(px(48.))
        // compoundVariants: sm + danger is 64 wide
        .w(px(if tone == Tone::Danger { 64. } else { 48. }))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(14.))
        .when(disabled, |d| d.opacity(0.4).cursor_not_allowed())
        .when(!disabled, |d| d.cursor_pointer())
        .child(alive::layer(id, feel, move |pose| {
            let k = alive::give(48., pose.press);
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .top(px(k))
                        .bottom(px(k))
                        .left(px(k))
                        .right(px(k))
                        .rounded(px(14. - k))
                        .bg(crate::ui::kit::presence::lerp_color(bg, hover, pose.hover))
                        .shadow(edge),
                )
                .child(
                    super::vector_icon(glyph, 24., fg).with_transformation(pose.transformation()),
                )
                .into_any_element()
        }))
        .when(!disabled, |d| d.child(alive::sensor(id)))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(move |_, window, cx| {
            if !disabled {
                log::info!("call bar: {id}");
                on(window, cx)
            }
        })
        .into_any_element()
}

/// `VoiceCallCardActions size="sm"`: on the whole window, the call's own
/// buttons
pub fn actions(
    state: &Entity<AppState>,
    vs: &VoiceState,
    server_call: bool,
    cx: &App,
) -> AnyElement {
    let _ = server_call;
    let unmuted = !(vs.muted() || vs.deafened()) && vs.can_speak;
    let connected = vs.phase == Phase::Connected;
    let st = state.clone();
    let mic_label = if !vs.can_speak {
        t("Server muted")
    } else if unmuted {
        t("Mute")
    } else {
        t("Unmute")
    };
    let st2 = state.clone();
    let deaf = vs.deafened() || !vs.can_hear;
    let deaf_label = if !vs.can_hear {
        t("Server deafened")
    } else if vs.deafened() {
        t("Undeafen")
    } else {
        t("Deafen")
    };
    let sharing = vs.sharing();
    let st3 = state.clone();
    crate::ui::kit::hrow()
        .gap(px(8.))
        .flex_none()
        .child(control(
            "vc-mic",
            if unmuted { "call-mic" } else { "call-mic-off" },
            mic_label.into_owned(),
            if unmuted { Tone::Neutral } else { Tone::Off },
            !vs.can_speak,
            move |cx| voice::toggle_mute(&st, cx),
        ))
        .child(control(
            "vc-deafen",
            if deaf { "call-headphones-off" } else { "call-headphones" },
            deaf_label.into_owned(),
            if deaf { Tone::Off } else { Tone::Neutral },
            !vs.can_hear,
            move |cx| voice::toggle_deafen(&st2, cx),
        ))
        // the camera (Media Foundation; none found: the start says so)
        .child(control(
            "vc-camera",
            if vs.camera_on() { "call-camera" } else { "call-camera-off" },
            if vs.camera_on() { t("Stop camera") } else { t("Start camera") }.into_owned(),
            if vs.camera_on() { Tone::On } else { Tone::Neutral },
            !connected || vs.camera_busy,
            |cx| voice::toggle_camera(cx),
        ))
        .child(control(
            "vc-share",
            "call-share",
            if sharing { t("Stop sharing") } else { t("Share screen") }.into_owned(),
            if sharing { Tone::On } else { Tone::Neutral },
            !connected || vs.share_busy,
            move |cx| super::screen::toggle(&st3, cx),
        ))
        // (0067) only where activities are switched on, ours or of bots
        .children(crate::ui::room_apps::button(state, vs, cx))
        // (lane buttons, Maher) no soundboard here: it is in the voice panel
        // on the left already, so it never shows twice
        // your own temporary room (or one you moderate): its controls
        .when(vs.channel.as_deref().is_some_and(|c| crate::ui::modals::voice_dialogs::controls_room(state.read(cx), c)), |r| {
            let locked = vs.channel.as_deref().is_some_and(|c| {
                matches!(state.read(cx).store.channels.get(c), Some(v0::Channel::TextChannel { voice: Some(v), .. }) if v.locked)
            });
            let st5 = state.clone();
            let raised = tok::bg_raised();
            let (fg, bg) = if locked { (tok::on_accent(), tok::accent()) } else { (tok::fg_primary(), crate::ui::frame::mix(tok::fg_primary(), raised, 0.10)) };
            r.child(
                div()
                    .id("vc-room")
                    .relative()
                    .size(px(48.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(14.))
                    .bg(bg)
                    .cursor_pointer()
                    .child(alive::layer("vc-room", alive::Feel::lift(), move |pose| {
                        super::vector_icon(if locked { "call-lock" } else { "call-lock-open" }, 24., fg)
                            .with_transformation(pose.transformation())
                            .into_any_element()
                    }))
                    .child(alive::sensor("vc-room"))
                    .tooltip(crate::ui::kit::tooltip::tooltip(t("Room controls").into_owned()))
                    .on_click(move |_, window, cx| crate::ui::modals::voice_dialogs::open_call_room_controls(&st5, window, cx)),
            )
        })
        // a server before 27.1 passes none on
        .children(crate::ui::modals::thread_follow::known(state.read(cx)).then(|| {
            let st = state.clone();
            control_in("vc-react", "call-react", t("React").into_owned(), Tone::Neutral, !connected, move |window, cx| super::reactions::open(&st, window, cx))
        }))
        .child(leave_control("vc-leave", state))
        .into_any_element()
}

/// The red button: out of the activity while you are in one, the call goes on
/// (0072); else out of the call
pub(crate) fn leave_control(id: &'static str, state: &Entity<AppState>) -> AnyElement {
    if crate::ui::activity::joined::inside() {
        let st = state.clone();
        return control(
            id,
            "sign-out",
            t("Leave the activity").into_owned(),
            Tone::Danger,
            false,
            move |cx| crate::ui::activity::leave(&st, cx),
        );
    }
    // a second press on "Leave the activity" must not hang up
    let settling = crate::ui::activity::just_left();
    control(
        id,
        "call-end",
        t("Disconnect").into_owned(),
        Tone::Danger,
        settling,
        |cx| {
            if !crate::ui::activity::just_left() {
                voice::leave(cx)
            }
        },
    )
}

/// (0072) Alone in the call: whom to bring and what to do, two words under
/// the one tile
fn alone(
    state: &Entity<AppState>,
    vs: &VoiceState,
    may_invite: bool,
    cx: &App,
) -> Option<AnyElement> {
    let room = vs.channel.clone()?;
    if vs.phase != Phase::Connected
        || !vs.people.is_empty()
        || vs.sharing()
        || crate::ui::activity::shown::runs_in(&room).is_some()
    {
        return None;
    }
    let choose = crate::ui::room_apps::press(state, vs, cx).map(|(_, press)| press);
    if !may_invite && choose.is_none() {
        return None;
    }
    let word = |id: &'static str, glyph: &'static str, label: String| {
        crate::ui::kit::hrow()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .h(px(40.))
            .px(px(16.))
            .gap(px(8.))
            .rounded(px(12.))
            .bg(tok::bg_raised())
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            .text_size(px(14.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(tok::fg_primary())
            .child(crate::ui::kit::icon(glyph, 20., tok::fg_primary()))
            .child(crate::ui::dir_text::says_line(label))
    };
    Some(
        crate::ui::kit::hrow()
            .flex_none()
            .w_full()
            .flex_wrap()
            .justify_center()
            .gap(px(8.))
            .when(may_invite, |r| {
                let (st, room) = (state.clone(), room.clone());
                r.child(
                    word(
                        "vc-alone-invite",
                        "user-plus",
                        t("Invite to voice").into_owned(),
                    )
                    .on_click(move |_, window, cx| {
                        crate::ui::modals::create_invite(window, cx, &st, &room);
                    }),
                )
            })
            .children(choose.map(|press| {
                word(
                    "vc-alone-activity",
                    crate::ui::room_apps::SIGN,
                    t("Choose an activity").into_owned(),
                )
                .on_click(move |_, _, cx| press(cx))
            }))
            .into_any_element(),
    )
}

/// Which of the call's button rows goes under the call (one at most, so
/// the buttons never show twice)
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum CallRow {
    /// a shared screen in focus: mute, deafen, "More", hang up
    Essentials,
    /// every button (`VoiceCallCardActions`)
    Actions,
}

/// The row for the call view: every call button under the call, as
/// Discord's call bar (fixK, Maher 2026-12-19: the channel page too, not
/// only the call's own window, full screen and phones); a shared screen in
/// focus always gets the short row.
pub(crate) fn call_row(screen_focus: bool) -> CallRow {
    if screen_focus {
        CallRow::Essentials
    } else {
        CallRow::Actions
    }
}

/// The active call: what goes in the voice channel's stage
pub fn render(
    state: &Entity<AppState>,
    vs: &VoiceState,
    p: &Palette,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    render_in(state, vs, p, false, window, cx)
}

/// The active call; `own_window`: drawn in the call's own window
/// (`parity/popout.rs`), which has no voice panel, so the one row of call
/// buttons is always here (the window adds none of its own: it showed the
/// buttons twice, Maher 2026-12-18)
pub fn render_in(
    state: &Entity<AppState>,
    vs: &VoiceState,
    p: &Palette,
    own_window: bool,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let list = tiles(state, vs, cx);
    let fullscreen = vs.fullscreen;
    let server_call = vs.channel.as_ref().is_some_and(|c| {
        matches!(
            state.read(cx).store.channels.get(c),
            Some(v0::Channel::TextChannel { .. })
        )
    });
    // a shared screen alone on the whole window
    if let Some(key) = &vs.screen_full
        && let Some(d) = list.iter().find(|d| &d.key == key)
    {
        // (lane perffix) the picture fits the place the call has, in its own
        // shape (was: window-sized from the stage's corner, so it covered
        // the channel list and was cut at the right and bottom)
        let (aw, ah) = area_of(&FULL_AREA, window);
        let r = d.image.as_ref().map(|img| {
            let s = img.size(0);
            (s.width.0 as f32 / s.height.0.max(1) as f32).max(0.1)
        });
        // (Maher 2026-12-16) room around it, as Discord: it ran edge to
        // edge on black, pressed against the window's sides and corners
        const GAP: f32 = 16.;
        let (w, h) = fit_in(
            (aw - 2. * GAP).max(1.),
            (ah - 2. * GAP).max(1.),
            r.unwrap_or(16. / 9.),
        );
        let picture = div()
            .id("vc-screen-full")
            .relative()
            .w_full()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .child(measure_into(&FULL_AREA))
            .child(tile::render(d, w, h, p));
        // the call's own window keeps its one row of buttons under the
        // picture (Escape brings the rest back)
        return v_flex()
            .size_full()
            .min_h_0()
            .child(picture)
            .when(own_window, |v| {
                v.child(
                    crate::ui::kit::hrow()
                        .flex_none()
                        .w_full()
                        .justify_center()
                        .pb(px(12.))
                        .child(actions(state, vs, server_call, cx)),
                )
            })
            .into_any_element();
    }
    let full_label = if fullscreen {
        t("Exit full screen")
    } else {
        t("Full screen")
    }
    .into_owned();
    let channel = vs.channel.clone();
    let st = state.clone();
    // (lane screens) a shared screen in focus: only the essential buttons,
    // fading in while the pointer moves (ui/screens/call_bar.rs)
    let screen_focus = crate::ui::screens::call_bar::screen_in_focus(vs);
    let fade = if screen_focus {
        crate::ui::screens::call_bar::opacity(window, cx)
    } else {
        1.
    };
    let phone = crate::ui::screens::phone();
    // (lane screens) phones: the dock with the call buttons is behind the
    // menu, so the call view carries them, as the web's phone call
    let middle = match call_row(screen_focus) {
        CallRow::Essentials => crate::ui::screens::call_bar::faded(
            crate::ui::screens::call_bar::essentials(state, vs, server_call, cx),
            fade,
        ),
        CallRow::Actions => Some(actions(state, vs, server_call, cx)),
    };
    // (fixK) Discord's call bar ends: invite at the start, the call in a
    // window of its own and full screen at the end
    let can_invite = server_call
        && channel.as_deref().is_some_and(|c| {
            zrzur_core::permissions::can(
                &state.read(cx).store,
                c,
                zrzur_core::permissions::Permission::InviteOthers,
            )
        });
    let invite = can_invite.then(|| {
        let (st, ch) = (state.clone(), channel.clone().unwrap_or_default());
        toolbar_button(
            "vc-invite",
            "user-plus",
            t("Invite to voice").into_owned(),
            move |window, cx| {
                crate::ui::modals::create_invite(window, cx, &st, &ch);
            },
        )
    });
    let invite = invite.map(whole_or_none).map(IntoElement::into_any_element);
    let invite = if screen_focus {
        invite.and_then(|i| crate::ui::screens::call_bar::faded(i, fade))
    } else {
        invite
    };
    // (fixS) in the tall layout the call sits in a part: the call in its
    // own window and full screen (which filled only the part) are not
    // designed there yet, so they wait (Maher 2026-12-19)
    let in_parts = !own_window && crate::ui::screen_parts::on();
    let popout = (!own_window && !in_parts && !fullscreen && !crate::parity::popout::is_open())
        .then(|| {
            let st = state.clone();
            toolbar_button(
                "vc-popout",
                "arrow-square-out",
                t("Open in a new window").into_owned(),
                move |_, cx| crate::parity::popout::open(&st, cx),
            )
        });
    let st_more = state.clone();
    let more = toolbar_button(
        "vc-more",
        "dots-three",
        t("More").into_owned(),
        move |window, cx| more_menu(&st_more, window.mouse_position(), window, cx),
    );
    let end = crate::ui::kit::hrow()
        .flex_1()
        .self_center()
        .gap(px(8.))
        .p(px(8.))
        .map(crate::ui::kit::justify_row_end)
        .child(more)
        .children(popout.map(whole_or_none))
        // what you play has its own, for the whole screen, in its head
        .when(
            fullscreen
                || !in_parts
                    && !vs
                        .channel
                        .as_deref()
                        .is_some_and(crate::ui::activity::inside),
            |r| {
                r.child(toolbar_button(
                    "vc-fullscreen",
                    if fullscreen {
                        "arrows-in"
                    } else {
                        "arrows-out"
                    },
                    full_label,
                    |_, cx| voice::toggle_fullscreen(cx),
                ))
            },
        )
        .into_any_element();
    let end = if screen_focus {
        crate::ui::screens::call_bar::faded(end, fade)
    } else {
        Some(end)
    };
    // (0067) the activity you are in takes the large place, in the call's own
    // window while there is one; notices lie over it and move nothing
    let mut notes: Vec<AnyElement> = weak_network(vs)
        .into_iter()
        .chain(crate::ui::activity::banner(state, vs, p, cx))
        .collect();
    let whole = fullscreen && !own_window;
    let activity = (own_window == crate::parity::popout::is_open())
        .then(|| {
            crate::ui::activity::stage(
                state,
                vs,
                &list,
                &mut notes,
                (own_window, whole),
                p,
                window,
                cx,
            )
        })
        .flatten();
    let playing = activity.is_some();
    v_flex()
        .size_full()
        .min_h_0()
        .justify_center()
        .gap(px(8.))
        .map(|v| match (playing, whole) {
            // under the head of the room: no gap twice
            (true, false) => v.px(px(16.)).pb(px(8.)),
            (true, true) => v,
            _ => v.p(px(8.)),
        })
        .when(screen_focus, |v| {
            v.on_mouse_move(|_, _, cx| crate::ui::screens::call_bar::touch(cx))
        })
        .children(super::stage::render(state, vs, p, cx))
        .children(notes)
        .child(activity.unwrap_or_else(|| {
            // (lane motion) someone leaving fades out in place (220 ms) before the
            // grid closes up (kit/pop.rs exit hold); joining plays in tile.rs
            let gone = crate::ui::kit::pop::keep_leaving(
                "vc-tiles-leave",
                list.iter()
                    .map(|d| (format!("{}:{:?}", d.key.0, d.key.1), d.clone()))
                    .collect(),
                220,
                window,
            );
            for (k, _, _) in &gone {
                crate::ui::kit::pop::forget("vc-tiles", k);
            }
            participants(&list, &gone, vs, p, window)
        }))
        // (its head invites; the row would push the place when somebody comes)
        .children(
            (!phone && !playing)
                .then(|| alone(state, vs, can_invite, cx))
                .flatten(),
        )
        .when(
            vs.soundboard_open && (fullscreen || screen_focus) && server_call,
            |v| {
                v.children(
                    channel
                        .as_ref()
                        .map(|c| super::soundboard::render(&st, c, cx)),
                )
            },
        )
        .child(
            crate::ui::kit::hrow()
                .flex_none()
                // the row keeps its height while faded out (the stream does not jump)
                .min_h(px(64.))
                .overflow_hidden()
                .when(phone, |r| r.justify_center())
                .when(!phone, |r| {
                    r.child(
                        crate::ui::kit::hrow()
                            .flex_1()
                            .self_center()
                            .min_w_0()
                            .overflow_hidden()
                            .gap(px(8.))
                            .p(px(8.))
                            .map(crate::ui::kit::justify_row_start)
                            .children(invite)
                            .child(status(vs, !fullscreen, state)),
                    )
                })
                .children(middle)
                .when(!phone, |r| {
                    r.child(
                        crate::ui::kit::hrow()
                            .flex_1()
                            .map(crate::ui::kit::justify_row_end)
                            .children(end),
                    )
                }),
        )
        .into_any_element()
}

/// Escape leaves a shared screen on the whole window, then full screen
pub fn on_escape(cx: &mut App) -> bool {
    let Some(v) = voice::get(cx) else {
        return false;
    };
    let (sf, fs) = {
        let vs = v.read(cx);
        (vs.screen_full.is_some(), vs.fullscreen)
    };
    if sf {
        voice::toggle_screen_full(None, cx);
        true
    } else if fs {
        voice::toggle_fullscreen(cx);
        true
    } else {
        false
    }
}

#[allow(dead_code)]
fn id(s: String) -> SharedString {
    SharedString::from(s)
}

/// A failed join in words (the kinds the call layer gives; anything else as it came)
/// (fixU) every call error in the person's language (`voice::error_text`:
/// the web's `useVoiceError`, and the native E2EE and address refusals);
/// never the raw text
fn call_error_text(e: &str) -> String {
    crate::voice::error_text(e)
}

/// `CallEncryptionLock`: what to say of the call's encryption, and whether
/// it is the good news (`On`); `warnings_only` leaves `On` unsaid
pub fn call_encryption_text(
    e: zrzur_voice::CallEncryption,
    warnings_only: bool,
) -> Option<(String, bool)> {
    use zrzur_voice::CallEncryption as E;
    match e {
        E::On if !warnings_only => Some((t("End-to-end encrypted").into_owned(), true)),
        E::Partial => Some((
            t("Not everyone in this call is encrypted").into_owned(),
            false,
        )),
        E::Failing => Some((
            t("Can't decrypt someone in this call. They may need to update the app.").into_owned(),
            false,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{CallRow, best_grid, call_row};

    #[test]
    fn the_call_carries_one_row_of_buttons() {
        // every button under the call (Discord's call bar), or the short row
        // on a shared screen
        assert_eq!(call_row(false), CallRow::Actions);
        assert_eq!(call_row(true), CallRow::Essentials);
    }

    #[test]
    fn four_whole_people_in_a_row_under_a_large_tile() {
        for (w, h) in [(1180., 850.), (700., 850.), (1900., 900.), (480., 400.)] {
            for n in 1..=16 {
                let (tw, th, height) = super::others_rows(n, w, h);
                assert!(4. * tw + 3. * 8. <= w + 0.5, "{n} in {w}: {tw}");
                assert!(height >= th && height < h * 0.6, "{n} in {w}x{h}: {height}");
            }
        }
        // the fifth goes beneath, nobody of eight is hidden, of nine some are
        let rows = |n| {
            let (_, th, height) = super::others_rows(n, 1180., 850.);
            (height + 8.) / (th + 8.)
        };
        assert!(
            (rows(4) - 1.).abs() < 0.01
                && (rows(5) - 2.).abs() < 0.01
                && (rows(8) - 2.).abs() < 0.01
        );
        assert!(rows(9) > 2.1 && rows(9) < 3.);
    }

    #[test]
    fn more_menu_options_filter_the_tiles() {
        use super::view_options;
        let tile = |id: &str, me: bool, camera: bool, screen: bool| {
            let mut t = super::TileData::test(id);
            t.me = me;
            t.camera = camera;
            if screen {
                t.key.1 = zrzur_voice::VideoSource::Screen;
            }
            t
        };
        let all = vec![
            tile("me", true, true, false),
            tile("a", false, false, false),
            tile("b", false, true, false),
            tile("a", false, false, true),
        ];
        // nothing hidden: all four
        assert_eq!(view_options(all.clone(), false, false).len(), 4);
        // your own camera off: your tile stays, without its video
        let own = view_options(all.clone(), true, false);
        assert_eq!(own.len(), 4);
        assert!(!own[0].camera);
        // without video left out; shares stay
        let kept: Vec<_> = view_options(all.clone(), false, true)
            .into_iter()
            .map(|t| (t.key.0, t.key.1 == zrzur_voice::VideoSource::Screen))
            .collect();
        assert_eq!(
            kept,
            vec![
                ("me".to_string(), false),
                ("b".to_string(), false),
                ("a".to_string(), true)
            ]
        );
        // nobody with video: everyone stays rather than an empty call
        assert_eq!(
            view_options(vec![tile("a", false, false, false)], false, true).len(),
            1
        );
    }

    #[test]
    fn the_watchers_of_one_shared_screen() {
        let seat = |id: &str, watching: &[&str]| -> super::v0::UserVoiceState {
            serde_json::from_value(serde_json::json!({
                "id": id, "joined_at": "2026-12-01T12:00:00Z", "is_receiving": true, "is_publishing": true,
                "screensharing": id == "s", "camera": false, "watching": watching,
            }))
            .unwrap()
        };
        let seats = [
            seat("s", &["s"]),
            seat("a", &["s", "x"]),
            seat("b", &[]),
            seat("c", &["x"]),
            seat("d", &["s"]),
        ];
        assert_eq!(super::watchers(&seats, "s").collect::<Vec<_>>(), ["a", "d"]);
        // an older server names nobody
        let old: super::v0::UserVoiceState =
            serde_json::from_value(serde_json::json!({"id": "a", "joined_at": "2026-12-01T12:00:00Z", "is_receiving": true, "is_publishing": true, "screensharing": false, "camera": false})).unwrap();
        assert_eq!(super::watchers(&[old], "s").count(), 0);
    }

    #[test]
    fn tiles_take_the_largest_grid() {
        // two people in a tall call (Discord at 1920 with the chat open): one
        // above the other, 16:9 and as large as the height allows
        let (cols, w) = best_grid(2, 1040., 860., 8.);
        assert_eq!(cols, 1);
        assert!((w - (860. - 8.) / 2. * 16. / 9.).abs() < 0.5);
        // a wide, low place: side by side
        assert_eq!(best_grid(2, 1600., 400., 8.).0, 2);
        // four in a square place: two by two
        assert_eq!(best_grid(4, 1000., 563., 8.).0, 2);
        assert_eq!(best_grid(1, 800., 450., 8.).0, 1);
    }
}
