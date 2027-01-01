//! One tile of a call (the web's `callCard/ParticipantTile.tsx`): a person
//! with their avatar or camera, or a shared screen; the speaking ring; the
//! name plate at the bottom with the weak-connection sign, the stream's
//! live size, the stream's sound and full-screen buttons, or the person's
//! voice icons (`VoiceStatefulUserIcons.tsx`). A click shows the tile large
//! (or back); a large shared screen goes on the whole window on the next
//! click. Right click: the participant menu (ui/menus).

use std::sync::Arc;

use gpui::{
    AnyElement, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, RenderImage,
    SharedString, StatefulInteractiveElement, Styled, StyledImage as _, div, img,
    prelude::FluentBuilder, px, rgba,
};
use zrzur_i18n::t;
use zrzur_voice::{Signal, VideoSource};

use super::{icon, tok};
use crate::theme::Palette;
use crate::ui::avatar::avatar;
use crate::voice::{self, VideoKey};

/// Everything a tile shows
#[derive(Clone)]
pub struct TileData {
    pub key: VideoKey,
    pub name: String,
    /// Their name style, as everywhere in the server
    pub look: crate::ui::profile::name_style::NameLook,
    pub avatar: Option<String>,
    /// Their avatar decoration ([`crate::ui::profile::worn::still_of`])
    pub frame: Option<String>,
    pub me: bool,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
    /// You turned this person down to nothing (`getUserMuted`)
    pub muted_by_you: bool,
    pub server_muted: bool,
    pub server_deafened: bool,
    pub camera: bool,
    /// They share a screen (an icon on their own tile)
    pub sharing: bool,
    pub quality: Option<Signal>,
    /// The picture (camera or screen), when it arrived
    pub image: Option<Arc<RenderImage>>,
    /// The shared screen has sound / you muted it
    pub stream_audio: bool,
    pub stream_muted: bool,
    pub focused: bool,
    pub screen_full: bool,
    /// The stream's size now: "1080p 60" style
    pub live: Option<String>,
    /// The names of those who have this shared screen open
    pub watchers: Vec<String>,
    /// In the call (the menu needs it)
    pub joined: bool,
    /// A streamed activity you have not asked for yet: its name, and
    /// whether there is a place in it
    pub ask: Option<(String, bool)>,
    /// For the participant menu (`VoiceParticipantContextMenu`): the app
    /// and the call's channel
    pub menu: Option<(gpui::Entity<crate::state::AppState>, String)>,
}

impl TileData {
    pub fn is_screen(&self) -> bool {
        self.key.1 == VideoSource::Screen
    }

    /// A plain camera tile for tests
    #[cfg(test)]
    pub fn test(id: &str) -> Self {
        TileData {
            key: (id.to_owned(), VideoSource::Camera),
            name: id.to_owned(),
            look: Default::default(),
            avatar: None,
            frame: None,
            me: false,
            speaking: false,
            muted: false,
            deafened: false,
            muted_by_you: false,
            server_muted: false,
            server_deafened: false,
            camera: false,
            sharing: false,
            quality: None,
            image: None,
            stream_audio: false,
            stream_muted: false,
            focused: false,
            screen_full: false,
            live: None,
            watchers: Vec::new(),
            joined: true,
            ask: None,
            menu: None,
        }
    }
}

/// The names in the watchers' tooltip: the first ten, then "+N"
fn names_line(names: &[String]) -> String {
    const MOST: usize = 10;
    let comma = if zrzur_i18n::locale().code() == "ar" {
        "، "
    } else {
        ", "
    };
    let mut line = names
        .iter()
        .take(MOST)
        .cloned()
        .collect::<Vec<_>>()
        .join(comma);
    if names.len() > MOST {
        line.push_str(&format!(" +{}", names.len() - MOST));
    }
    line
}

/// The plate's small round button (`StreamSoundButton`, 28 px)
fn plate_button(
    id: SharedString,
    glyph: &'static str,
    label: String,
    off: bool,
    on_click: impl Fn(&mut gpui::App) + 'static,
) -> AnyElement {
    let color = if off { tok::danger() } else { gpui::white() };
    div()
        .id(id)
        .size(px(28.))
        .my(px(-4.))
        .mr(px(-6.))
        .flex()
        .items_center()
        .justify_center()
        // (lane buttons) no icon in a circle (Maher)
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|d| d.bg(rgba(0xffffff29)))
        .child(icon(glyph, 18., color))
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            on_click(cx);
        })
        .into_any_element()
}

/// `VoiceStatefulUserIcons`: server mute/deafen, muted (by them or you),
/// deafened, camera, screen share; 16 px
pub fn user_icons(d: &TileData, color: gpui::Hsla) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if d.server_muted {
        out.push(icon("call-mic-off", 16., tok::danger()).into_any_element());
    }
    if d.server_deafened {
        out.push(icon("call-headphones-off", 16., tok::danger()).into_any_element());
    }
    if (d.muted || d.muted_by_you) && !d.server_muted {
        // "You muted this user." in the error colour
        let c = if d.muted_by_you { tok::danger() } else { color };
        out.push(icon("call-mic-off", 16., c).into_any_element());
    }
    if d.deafened && !d.server_deafened {
        out.push(icon("call-headphones-off", 16., color).into_any_element());
    }
    if d.camera {
        out.push(icon("call-camera", 16., color).into_any_element());
    }
    if d.sharing {
        // one more small grey icon was not seen among the others
        let live = zrzur_i18n::t_ctx("tournament status", "Live").into_owned();
        out.push(crate::ui::pages::tournaments::parts::live_badge(live, true).into_any_element());
    }
    out
}

/// A tile `w` × `h` px. `focus`: the large one.
pub fn render(d: &TileData, w: f32, h: f32, p: &Palette) -> AnyElement {
    let screen = d.is_screen();
    let video = d.image.is_some();
    let key = d.key.clone();
    // (lane callvideo) on screen at this size: the layer it is received at
    // (your own tiles too: they keep the "drawn now" clock going)
    if d.ask.is_none() {
        super::views::shown(&d.key, w, h);
    }
    let id = SharedString::from(format!("vc-tile:{}:{:?}", d.key.0, d.key.1));
    let group = SharedString::from(format!("vc-group:{}:{:?}", d.key.0, d.key.1));

    // the picture, or the avatar (min(30%, 112 px), at least 48)
    let body = match &d.image {
        // (lane detailA) the tile's inner corners (12 less its 1 px border):
        // GPUI clips the frame square
        Some(image) => img(image.clone())
            .size_full()
            .rounded(px(11.))
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => {
            // a low tile (four in a row in a narrow call): the picture stays
            // clear of the name beneath it
            let low = h < 110.;
            let size = if low {
                (h * 0.4).clamp(20., 40.)
            } else {
                (h * 0.3).min(112.).max(48.)
            };
            // over it who plays what, and two buttons: the picture stays above them
            let words = d.ask.is_some() && h >= WORDS;
            let size = if words { size.min(h - 124.) } else { size };
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .when(low, |d| d.items_start().pt(px(h * 0.12)))
                .when(words, |d| d.pb(px(92.)))
                .child(crate::ui::profile::worn::with_still(
                    d.frame.as_deref(),
                    size,
                    avatar(d.avatar.clone(), size, p, None).into_any_element(),
                ))
                .into_any_element()
        }
    };

    // the name plate
    let weak = !screen && matches!(d.quality, Some(Signal::Poor) | Some(Signal::Lost));
    let mut row: Vec<AnyElement> = Vec::new();
    if weak {
        let lost = d.quality == Some(Signal::Lost);
        let label = if lost {
            t("Connection lost")
        } else {
            t("Weak connection")
        }
        .into_owned();
        row.push(
            div()
                .id(SharedString::from(format!("vc-weak:{}", d.key.0)))
                .child(icon(
                    if lost { "wifi-slash" } else { "warning" },
                    16.,
                    tok::status_warning(),
                ))
                .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
                .into_any_element(),
        );
    }
    if let Some(live) = &d.live {
        row.push(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .opacity(0.85)
                .whitespace_nowrap()
                .child(live.clone())
                .into_any_element(),
        );
    }
    if screen && !d.watchers.is_empty() {
        let label = crate::ui::tf(
            "Watching: {0}",
            &[zrzur_i18n::Arg::Str(names_line(&d.watchers).into())],
        );
        row.push(
            crate::ui::kit::hrow()
                .id(SharedString::from(format!("vc-watchers:{}", d.key.0)))
                .gap(px(4.))
                .items_center()
                .child(icon("eye", 16., gpui::white()))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(d.watchers.len().to_string()),
                )
                .tooltip(crate::ui::kit::tooltip::tooltip(label))
                .into_any_element(),
        );
    }
    if screen {
        if !d.me && d.stream_audio {
            let who = d.key.0.clone();
            let label = if d.stream_muted {
                t("Unmute stream sound")
            } else {
                t("Mute stream sound")
            }
            .into_owned();
            row.push(plate_button(
                SharedString::from(format!("vc-sound:{}", d.key.0)),
                if d.stream_muted {
                    "speaker-slash"
                } else {
                    "speaker-high"
                },
                label,
                d.stream_muted,
                move |cx| voice::toggle_stream_sound(&who, cx),
            ));
        }
        let label = if d.screen_full {
            t("Exit full screen")
        } else {
            t("Full screen")
        }
        .into_owned();
        let k = key.clone();
        row.push(plate_button(
            SharedString::from(format!("vc-full:{}", d.key.0)),
            if d.screen_full {
                "arrows-in"
            } else {
                "arrows-out"
            },
            label,
            false,
            move |cx| voice::toggle_screen_full(Some(k.clone()), cx),
        ));
    } else {
        // who hears nothing says nothing: one sign is enough where there is
        // hardly room for the name
        let quiet = TileData {
            muted: d.muted && !(h < 110. && d.deafened),
            ..d.clone()
        };
        row.extend(user_icons(&quiet, gpui::white()));
    }
    let plate = crate::ui::kit::hrow()
        .min_w_0()
        .max_w_full()
        .gap(px(8.))
        .px(px(if h < 110. { 7. } else { 10. }))
        .py(px(if h < 110. { 1. } else { 4. }))
        .rounded(px(if h < 110. { 7. } else { 10. }))
        .text_size(px(if h < 110. { 11.5 } else { 13. }))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(gpui::white())
        .bg(rgba(0x000000a6))
        .child(crate::ui::profile::name_style::name_in_look(
            d.name.clone(),
            d.look.clone(),
            if h < 110. { 11.5 } else { 13. },
            if h < 110. { 16. } else { 20. },
            FontWeight::SEMIBOLD,
            gpui::white(),
        ))
        // nothing to show, nothing there: an empty row left a gap after the name
        .when(!row.is_empty(), |d| {
            d.child(
                crate::ui::kit::hrow()
                    .flex_none()
                    .gap(px(8.))
                    .items_center()
                    .children(row),
            )
        });
    let overlay = div()
        .absolute()
        .inset_0()
        .p(px(if h < 110. { 5. } else { 10. }))
        .flex()
        .items_end()
        // the side the interface reads from
        .when(crate::ui::is_rtl(), |d| d.justify_end())
        .child(plate)
        // a shared screen shows its plate on hover only; your own keeps it
        // while somebody watches
        .when(screen && !(d.me && !d.watchers.is_empty()), |o| {
            o.opacity(0.).group_hover(group.clone(), |s| s.opacity(1.))
        });

    let overlay = match &d.ask {
        Some((name, place)) => ask(d, name, *place, h),
        None => overlay,
    };
    let speaking = !screen && d.speaking;
    let online = tok::presence_online();
    let tile = div()
        .id(id)
        .group(group.clone())
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(h))
        .overflow_hidden()
        .rounded(px(12.))
        .cursor_pointer()
        .text_color(tok::fg_primary())
        .bg(if d.screen_full {
            gpui::black()
        } else {
            tok::bg_raised()
        })
        .border_1()
        .border_color(tok::border_subtle())
        .when(video, |s| s.bg(gpui::black()))
        .child(body)
        .child(overlay)
        // the emoji they just sent (their own tile, not their screen's)
        .children(
            d.menu
                .as_ref()
                .filter(|_| !screen)
                .and_then(|(_, channel)| super::reactions::on_tile(channel, &d.key.0, h)),
        )
        .when(d.ask.is_none(), |tile| {
            tile.on_click({
                let key = key.clone();
                let (screen, focused, full) = (screen, d.focused, d.screen_full);
                move |_, _, cx| {
                    // on the whole window a click no longer moves the tile
                    if full {
                        return;
                    }
                    // a shared screen already large: the next click puts it on the whole window
                    if screen && focused {
                        voice::toggle_screen_full(Some(key.clone()), cx);
                        return;
                    }
                    voice::toggle_focus(key.clone(), cx);
                }
            })
        });
    // the speaking ring lights at once (90 ms) and fades slowly (300 ms)
    let ring_id = SharedString::from(format!("vc-ring:{}:{:?}", d.key.0, d.key.1));
    // (lane motion) someone joining fades in and settles (kit/pop.rs live_enter)
    let join_key = format!("{}:{:?}", d.key.0, d.key.1);
    let Some((state, channel)) = d.menu.clone().filter(|_| d.joined && !d.me) else {
        return crate::ui::kit::pop::live_enter(
            crate::ui::kit::presence::ring(
                border_hover(tile, &ring_id),
                ring_id,
                speaking,
                12.,
                online,
            ),
            "vc-tiles",
            &join_key,
        );
    };
    // the participant menu (ui/menus): local volume, mute for me, and with
    // the right permissions server mute, deafen, move and disconnect
    let who = d.key.0.clone();
    let tile = tile.on_mouse_down(gpui::MouseButton::Right, move |ev, window, cx| {
        cx.stop_propagation();
        crate::ui::menus::open_voice_participant_menu(
            &state,
            &channel,
            &who,
            screen,
            ev.position,
            window,
            cx,
        );
    });
    crate::ui::kit::pop::live_enter(
        crate::ui::kit::presence::ring(
            border_hover(tile, &ring_id),
            ring_id,
            speaking,
            12.,
            online,
        ),
        "vc-tiles",
        &join_key,
    )
}

/// So high has a streamed activity room for words over its buttons
const WORDS: f32 = 172.;

/// Over a streamed activity until "Watch": who plays what, and the way in.
/// Nothing of it is asked of the voice server before.
fn ask(d: &TileData, name: &str, place: bool, h: f32) -> gpui::Div {
    use crate::ui::kit::button::{Button, ButtonSize, ButtonVariant};
    let low = h < WORDS;
    let who = d.key.0.clone();
    let size = if low { ButtonSize::Xs } else { ButtonSize::Sm };
    let join = d.menu.clone().filter(|_| place).map(|(state, room)| {
        Button::new(SharedString::from(format!("vc-join:{}", d.key.0)))
            .label(t("Join").into_owned())
            .variant(ButtonVariant::Tonal)
            .size(size)
            .on_click(move |_, _, cx| crate::ui::activity::shown::join_shown(&state, &room, cx))
    });
    let line = zrzur_i18n::t_args(
        "{0} is playing {1}",
        &[("0", d.name.clone().into()), ("1", name.to_owned().into())],
    );
    // no room for the words there: they would lie under the sign
    let line = (!low).then_some(line);
    let live = crate::ui::pages::tournaments::parts::live_badge(
        zrzur_i18n::t_ctx("tournament status", "Live").into_owned(),
        true,
    );
    div()
        .absolute()
        .inset_0()
        .p(px(if low { 6. } else { 16. }))
        .flex()
        .flex_col()
        .items_center()
        .justify_end()
        .gap(px(if low { 4. } else { 12. }))
        .bg(rgba(0x00000066))
        .text_color(gpui::white())
        .child(div().absolute().top(px(8.)).left(px(8.)).child(live))
        .children(line.map(|line| {
            div()
                .max_w_full()
                .truncate()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(crate::ui::dir_text::says_one(line))
        }))
        .child(
            crate::ui::kit::hrow()
                .flex_none()
                .gap(px(8.))
                .child(
                    Button::new(SharedString::from(format!("vc-watch:{}", d.key.0)))
                        .label(t("Watch").into_owned())
                        .size(size)
                        .on_click(move |_, _, cx| voice::watch(&who, cx)),
                )
                .children(join),
        )
}

/// (lane motion) `transition: border-color .3s ease`: the tile's border
/// eases to the strong colour while pointed at.
fn border_hover(tile: gpui::Stateful<gpui::Div>, key: &SharedString) -> AnyElement {
    let id = SharedString::from(format!("{key}:hover"));
    crate::ui::kit::presence::hovered(id, 300, move |t| {
        tile.border_color(crate::ui::kit::presence::lerp_color(
            tok::border_subtle(),
            tok::border_strong(),
            t,
        ))
        .into_any_element()
    })
    .into_any_element()
}

/// The tile of someone whose picture would show (save data): kept for
/// parity, the desktop app always receives (no "Show camera" hold)
#[allow(dead_code)]
pub fn held_label(screen: bool) -> String {
    if screen {
        t("Show screen")
    } else {
        t("Show camera")
    }
    .into_owned()
}
