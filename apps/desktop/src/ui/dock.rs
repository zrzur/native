//! The account card floating over the bottom of the rail and the channel
//! list (the web's `navigation/channels/AccountBar.tsx`: `Bar`,
//! `AccountRow`, `identity`, `Meta`/`Name`/`StatusLine`, `Controls`,
//! `controlButton`, `chevronButton`, `MentionCount`), with the call's
//! voice section above the account row while in a call.

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::avatar::{presence_of, user_avatar};
use super::frame::{icon, tok};
use crate::state::{AppState, SettingsTarget};
use crate::ui::kit::alive::{self, Feel};

/// `--z-dock-gap`
pub const GAP: f32 = 8.;
/// (lane detailA) The bottom bars' one height: the account card here and
/// the message box beside it (chat.rs) are both 56, border included, and
/// both sit `GAP` above the window's bottom, so their edges line up.
pub const BAR_H: f32 = 56.;

/// The card, placed by the caller (absolute, `GAP` from the bottom and
/// both sides of the rail + list).
pub fn render(state: &Entity<AppState>, cx: &App) -> AnyElement {
    let p = super::colors(cx);
    let s = state.read(cx);
    let rtl = super::is_rtl();
    let me = s.store.me();
    let name = me
        .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
        .unwrap_or_default();
    let status = me.map(status_line).unwrap_or_default();
    let picture = me.and_then(|u| user_avatar(s, &u.id, None));
    let presence = me.map(|u| presence_of(&p, Some(u)));
    let my_style = me.and_then(|u| u.style.as_ref());
    // unread mentions in every channel
    let mentions: usize = s
        .store
        .channels
        .keys()
        .map(|c| s.store.mention_count(c))
        .sum();

    let vs = crate::voice::get(cx).map(|v| v.read(cx));
    let off_call = vs.is_none_or(|v| v.channel.is_none());
    let muted = vs.is_some_and(|v| v.muted() || v.deafened());
    let deafened = vs.is_some_and(|v| v.deafened());
    let can_speak = vs.is_none_or(|v| v.can_speak);
    let can_hear = vs.is_none_or(|v| v.can_hear);

    let st = state.clone();
    let mute_label = if !muted || off_call {
        t("Mute")
    } else {
        t("Unmute")
    }
    .into_owned();
    let mute_tip = if off_call {
        t("Not connected to voice").into_owned()
    } else {
        mute_label.clone()
    };
    let deafen_label = if deafened && !off_call {
        t("Undeafen")
    } else {
        t("Deafen")
    }
    .into_owned();
    let deafen_tip = if off_call {
        t("Not connected to voice").into_owned()
    } else {
        deafen_label
    };

    let controls = crate::ui::kit::hrow()
        .flex_none()
        .gap(px(2.))
        // Zrzur Voice is only for talking: no mentions there
        .when(!super::voice_mode::on(), |d| {
            d.child(
                control(
                    "dock-mentions",
                    "at",
                    t("Mentions").into_owned(),
                    false,
                    false,
                    Feel::press(),
                )
                .on_mouse_move({
                    let st = state.clone();
                    move |_, _, cx| super::inbox::warm(&st, cx)
                })
                .on_click({
                    let st = state.clone();
                    move |_, window, cx| {
                        super::inbox::open(window, cx, &st, super::inbox::View::Mentions)
                    }
                })
                .child(
                    // AccountBar.tsx MentionCount: 16 px pill at top -3 / end -4
                    // with a 2 px ring of the dock (one clean edge; lane detailA)
                    div().when(mentions > 0, |d| {
                        d.absolute()
                            .top(px(-5.))
                            .when(!rtl, |d| d.right(px(-6.)))
                            .when(rtl, |d| d.left(px(-6.)))
                            .child(crate::ui::kit::badge::ringed(
                                crate::ui::kit::badge::count_pill(
                                    if mentions > 99 {
                                        "99+".to_string()
                                    } else {
                                        mentions.to_string()
                                    },
                                    tok::mention_badge(),
                                    16.,
                                    4.,
                                    11.,
                                ),
                                2.,
                                tok::bg_dock(),
                            ))
                    }),
                ),
            )
        })
        .child(
            crate::ui::kit::hrow()
                .child({
                    let st = st.clone();
                    control(
                        "dock-mute",
                        if off_call || !muted {
                            "microphone"
                        } else {
                            "microphone-slash"
                        },
                        mute_tip,
                        !off_call && muted,
                        !can_speak,
                        Feel::press(),
                    )
                    .when(can_speak && !off_call, |d| {
                        d.on_click(move |_, _, cx| crate::voice::toggle_mute(&st, cx))
                    })
                })
                .child(chevron(
                    "dock-mic-settings",
                    t("Microphone settings").into_owned(),
                    state,
                    cx,
                )),
        )
        .child(
            crate::ui::kit::hrow()
                .child({
                    let st = st.clone();
                    control(
                        "dock-deafen",
                        if !off_call && (deafened || !can_hear) {
                            "headphones-slash"
                        } else {
                            "headphones"
                        },
                        deafen_tip,
                        !off_call && (deafened || !can_hear),
                        !can_hear,
                        Feel::press(),
                    )
                    .when(can_hear && !off_call, |d| {
                        d.on_click(move |_, _, cx| crate::voice::toggle_deafen(&st, cx))
                    })
                })
                .child(chevron(
                    "dock-sound-settings",
                    t("Sound settings").into_owned(),
                    state,
                    cx,
                )),
        )
        .child({
            let st = st.clone();
            // (lane fixJ) the gear turns as the pointer arrives, as Discord's
            control(
                "dock-settings",
                "gear-six",
                t("User settings").into_owned(),
                false,
                false,
                alive::GEAR,
            )
            .on_click(move |_, _, cx| {
                // Zrzur Voice: the short list of what a voice window needs
                let small = super::voice_mode::on();
                st.update(cx, |s, cx| {
                    s.open_settings(
                        SettingsTarget::User(if small { "voice" } else { "account" }.into()),
                        cx,
                    )
                });
                if small {
                    super::screens::settings_page(false, cx);
                }
            })
        });

    // identity: picture, name and status; it opens the profile menu
    let identity = crate::ui::kit::hrow()
        .id("dock-identity")
        .group("dock-identity")
        .flex_1()
        .min_w_0()
        .gap(px(8.))
        .px(px(6.))
        .py(px(4.))
        .when(!rtl, |d| d.ml(px(-6.)))
        .when(rtl, |d| d.mr(px(-6.)))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|d| d.bg(tok::fg_primary().opacity(0.06)))
        .tooltip(crate::ui::kit::tooltip::tooltip(
            t("Profile and status").into_owned(),
        ))
        // (lane menus) the account menu (`UserMenu`) opens above it
        .relative()
        .child(crate::ui::menus::account::card_probe())
        .on_click({
            let st = state.clone();
            move |_, window, cx| {
                let at = crate::ui::menus::account::card_corner(window);
                crate::ui::menus::open_account_menu(&st, at, window, cx);
            }
        })
        // the web's `AccountBar`: 40 px in the card (44 only when compact),
        // so the round picture keeps 8 px of card around it and does not
        // fill the card's rounded corner
        // (lane worn) `AvatarDecoration`: your decoration round the picture
        .child(crate::ui::profile::worn::decorated(
            s,
            my_style,
            40.,
            "dock",
            avatar_in_dock(picture, 40., presence, &p, tok::bg_dock()),
            cx,
        ))
        .child(
            v_flex()
                .min_w_0()
                .gap(px(1.))
                .when(rtl, |d| d.items_end())
                .child(
                    div()
                        .truncate()
                        .text_size(px(15.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        // (lane worn) `nameStyle(user.style)`: your name in your style
                        .map(|d| {
                            let look = crate::ui::profile::name_style::NameLook::of(my_style, true);
                            if look.font.is_some() || look.has_own_colour() || look.effect.is_some()
                            {
                                d.overflow_hidden().child(
                                    crate::ui::profile::name_style::styled_name(
                                        name,
                                        look,
                                        15.,
                                        20.,
                                        FontWeight::SEMIBOLD,
                                        tok::fg_primary(),
                                    ),
                                )
                            } else {
                                d.child(name)
                            }
                        }),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(13.))
                        .line_height(px(16.))
                        .text_color(tok::fg_secondary())
                        .child(status),
                ),
        );

    v_flex()
        .relative()
        .justify_end()
        .min_h(px(BAR_H))
        .rounded(px(12.))
        .border_1()
        .border_color(tok::dock_border())
        .bg(tok::bg_dock())
        // (0072) without a call an activity of a chat has its line here
        .children(
            super::voice_panel::render(state, cx)
                .or_else(|| super::activity::chat::dock(state, &super::colors(cx), cx)),
        )
        // AccountRow: 54 px (the bar less its border), 8 px at the start and 6 at the end
        .child(
            crate::ui::kit::hrow()
                .h(px(BAR_H - 2.))
                .gap(px(8.))
                .when(!rtl, |d| d.pl(px(8.)).pr(px(6.)))
                .when(rtl, |d| d.pr(px(8.)).pl(px(6.)))
                .child(identity)
                .child(controls),
        )
        // the card sits over the channel list: a click on it never reaches
        // the row under it (the row's invite and settings buttons)
        .occlude()
        .into_any_element()
}

/// `data-compact`: the channel list is hidden (Discover, Designs, the
/// Developer Portal), so no card is squeezed into the rail: just the
/// picture, centred like the server icons above it, on no fill.
pub fn render_compact(state: &Entity<AppState>, cx: &App) -> AnyElement {
    let p = super::colors(cx);
    let s = state.read(cx);
    let me = s.store.me();
    let picture = me.and_then(|u| user_avatar(s, &u.id, None));
    let presence = me.map(|u| presence_of(&p, Some(u)));
    crate::ui::kit::hrow()
        .h(px(56.))
        .justify_center()
        .child(
            div()
                .id("dock-identity")
                .group("dock-identity")
                .flex_none()
                .p(px(4.))
                .rounded(px(12.))
                .cursor_pointer()
                .hover(|d| d.bg(tok::fg_primary().opacity(0.06)))
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Profile and status").into_owned(),
                ))
                // (lane menus) the account menu (`UserMenu`) opens above it
                .relative()
                .child(crate::ui::menus::account::card_probe())
                .on_click({
                    let st = state.clone();
                    move |_, window, cx| {
                        let at = crate::ui::menus::account::card_corner(window);
                        crate::ui::menus::open_account_menu(&st, at, window, cx);
                    }
                })
                // no card under it: the dot is cut out of the frame colour
                .child(crate::ui::profile::worn::decorated(
                    s,
                    me.and_then(|u| u.style.as_ref()),
                    44.,
                    "dock",
                    avatar_in_dock(picture, 44., presence, &p, tok::bg_frame()),
                    cx,
                )),
        )
        // the card sits over the channel list: a click on it never reaches
        // the row under it (the row's invite and settings buttons)
        .occlude()
        .into_any_element()
}

/// The dock's picture (`size` px) with its status dot cut out of the dock colour.
fn avatar_in_dock(
    picture: Option<String>,
    size: f32,
    presence: Option<super::avatar::Presence>,
    p: &crate::theme::Palette,
    cut: gpui::Hsla,
) -> AnyElement {
    // the status dot's cut-out matches what is under it, not the channel
    // list, and the card's hover fill over it
    let ring = super::avatar::Ring::on(cut).hover("dock-identity", tok::fg_primary().opacity(0.06));
    super::avatar::avatar_on(picture, size, p, presence, ring)
}

/// `controlButton`: 32 x 32, radius 8, `--z-icon-neutral`; hover only
/// brightens it; red when muted or deafened; half strength when not
/// allowed.
fn control(
    id: &'static str,
    glyph: &'static str,
    label: String,
    danger: bool,
    disabled: bool,
    feel: Feel,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .size(px(32.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .text_color(if danger {
            tok::danger()
        } else {
            tok::icon_neutral()
        })
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| d.cursor_pointer())
        .when(!danger && !disabled, |d| {
            d.hover(|d| d.text_color(tok::icon_active()))
        })
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        // a new glyph (muted, deafened) arrives with a small turn
        // (zIconSwap), inside the button's own press / spin (lane fixJ)
        .child(alive::layer(id, feel, move |pose| {
            crate::ui::kit::presence::css_once(
                icon(glyph, 20.),
                gpui::ElementId::Name(format!("{id}-swap-{glyph}").into()),
                240,
                crate::ui::kit::presence::Curve::Bouncy,
                move |i, t| i.transform(alive::swap_pose(t).then(pose).transformation()),
            )
        }))
        .when(!disabled, |d| d.child(alive::sensor(id)))
}

/// `chevronButton`: the 16 x 32 arrow beside the microphone and the
/// headphones; it opens the voice settings. (lane fixJ) It turns over
/// while its menu is open and nudges toward the menu on hover.
fn chevron(
    id: &'static str,
    label: String,
    state: &Entity<AppState>,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let st = state.clone();
    let kind = if id == "dock-mic-settings" {
        crate::ui::pages::device_menu::DeviceKind::Input
    } else {
        crate::ui::pages::device_menu::DeviceKind::Output
    };
    let open = crate::ui::pages::device_menu::is_open(kind, cx);
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(16.))
        .h(px(32.))
        .space_start(px(-4.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_color(tok::fg_muted())
        .hover(|d| {
            d.text_color(tok::fg_primary())
                .bg(tok::fg_primary().opacity(0.08))
        })
        .when(open, |d| {
            d.text_color(tok::fg_primary())
                .bg(tok::fg_primary().opacity(0.08))
        })
        .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
        // (lane pagesx) `DeviceMenu`: the device, the volume, the voice settings
        .on_click(move |ev, window, cx| {
            // a second click closes the open menu, as the arrow shows
            if crate::ui::pages::device_menu::is_open(kind, cx) {
                crate::ui::menus::close(cx);
                window.refresh();
                return;
            }
            crate::ui::pages::device_menu::open(kind, ev.position(), &st, window, cx)
        })
        .child(alive::layer(id, Feel::chevron(open), |pose| {
            icon("caret-up", 12.)
                .transform(pose.transformation())
                .into_any_element()
        }))
        .child(alive::sensor(id))
}

/// The status line: the person's own text, else their presence in words.
fn status_line(u: &v0::User) -> String {
    // `statusLine` (zrzur_logic): the emoji, then the text. A custom emoji
    // would show as its `:id:` code in plain text, so only a Unicode one.
    let emoji = u
        .status
        .as_ref()
        .and_then(|s| s.emoji.as_deref())
        .filter(|e| !e.chars().all(|c| c.is_ascii_alphanumeric()));
    if let Some(line) = zrzur_logic::common::status_write::status_line(
        emoji,
        u.status.as_ref().and_then(|s| s.text.as_deref()),
    ) {
        return line;
    }
    let presence = u
        .status
        .as_ref()
        .and_then(|s| s.presence.as_ref())
        .map(|p| format!("{p:?}"));
    match (u.online, presence.as_deref()) {
        (false, _) => t("Offline"),
        (true, Some("Busy")) => t("Do not disturb"),
        (true, Some("Focus")) => t("Focus"),
        (true, Some("Idle")) => t("Idle"),
        (true, Some("Invisible")) => t("Invisible"),
        (true, _) => t("Online"),
    }
    .into_owned()
}
