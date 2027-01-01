//! The account menu that opens from your own card in the dock
//! (`src/interface/navigation/servers/UserMenu.tsx`): the five statuses
//! (the choice shows at once and is saved quietly), your status text and
//! "Clear status", "Edit profile", "User settings", then "Switch accounts"
//! with the accounts of this device, "Add an account" and "Manage accounts".
//!
//! It opens above the card, its start edge on the card's (`top-start`,
//! 10 px off). The web's menu has no sign-out row: signing out lives in
//! "Manage accounts" and in the settings.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_i18n::{t, t_args};

use super::{Entry, Menu, icons, look};
use crate::state::{AppState, SettingsTarget};

/// What the menu remembers while it is open (the web's signals)
#[derive(Default)]
struct Local {
    /// The status being saved (`pending`): it shows at once
    pending: Option<&'static str>,
    error: Option<String>,
    clearing: bool,
    accounts_open: bool,
    /// The account being opened (`switching`)
    switching: bool,
}

thread_local! {
    static LOCAL: RefCell<Local> = RefCell::new(Local::default());
}

fn with<R>(f: impl FnOnce(&mut Local) -> R) -> R {
    LOCAL.with(|l| f(&mut l.borrow_mut()))
}

/// (lane accounts) A switch is over: the menu's own state starts again
/// (not "switching", the accounts group folded).
pub fn forget_local() {
    with(|l| *l = Local::default());
}

/// The statuses, in the web's order: value, label msgid, hint msgid
const CHOICES: [(&str, &str, Option<&str>); 5] = [
    ("Online", "Online", None),
    ("Idle", "Idle", None),
    ("Focus", "Focus", Some("Only mentions notify you")),
    ("Busy", "Do not disturb", Some("No notifications or sounds")),
    ("Invisible", "Invisible", None),
];

/// Opens the menu. `at` is the top-start corner of your card in the dock
/// (window coordinates): the menu's bottom sits 10 px above it.
pub fn open_account_menu(
    state: &Entity<AppState>,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    with(|l| *l = Local::default());
    let st = state.clone();
    let build: super::Build = Rc::new(move |_, cx| build(&st, cx));
    super::open_at(
        gpui::point(at.x, at.y - px(10.)),
        Some(state),
        build,
        window,
        cx,
    );
}

fn build(state: &Entity<AppState>, cx: &mut App) -> Menu {
    let s = state.read(cx);
    let Some(me) = s.store.me().cloned() else {
        return Menu::new(vec![]);
    };
    let current: &'static str = me
        .status
        .as_ref()
        .and_then(|x| x.presence.as_ref())
        .map(|p| match format!("{p:?}").as_str() {
            "Online" => "Online",
            "Idle" => "Idle",
            "Focus" => "Focus",
            "Busy" => "Busy",
            _ => "Invisible",
        })
        // no presence saved: online shows as Online (the dock says the same)
        .unwrap_or(if me.online { "Online" } else { "Invisible" });
    let (pending, error, clearing, accounts_open, switching) = with(|l| {
        (
            l.pending,
            l.error.clone(),
            l.clearing,
            l.accounts_open,
            l.switching,
        )
    });
    let shown = pending.unwrap_or(current);
    let status_text = me
        .status
        .as_ref()
        .and_then(|x| x.text.clone())
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty());
    let status_emoji = me
        .status
        .as_ref()
        .and_then(|x| x.emoji.clone())
        .filter(|e| !e.is_empty());
    let files = s
        .config
        .as_ref()
        .and_then(|c| c.files_url())
        .map(|f| f.trim_end_matches('/').to_owned());
    // (lane accounts) the open one first (`getAccounts`); the others as the
    // list last saw them (`SavedAccount`), never from this account's store
    let open_id = s.store.me.clone();
    // (secfix) accounts are told apart by `Account::key` (server and user)
    let open_key = s.open_account_key();
    let accounts: Vec<(String, String, Option<String>, Option<String>)> = s
        .accounts
        .ordered()
        .iter()
        .map(|a| {
            let own = open_id.as_deref() == Some(a.user_id.as_str())
                && open_key.as_deref() == Some(a.key());
            let user = own.then(|| s.store.users.get(&a.user_id)).flatten();
            let name = user
                .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                .or_else(|| (!a.name.is_empty()).then(|| a.name.clone()))
                .or_else(|| (!a.username.is_empty()).then(|| a.username.clone()))
                .unwrap_or_else(|| "…".to_owned());
            let pic = if user.is_some() {
                crate::ui::avatar::user_avatar(s, &a.user_id, None)
            } else {
                a.avatar.clone()
            }
            .or_else(|| Some(crate::ui::avatar::default_avatar_for(&a.user_id)));
            (a.key().to_owned(), name, pic, a.elsewhere())
        })
        .collect();
    let active = s.accounts.current.clone();
    let can_add = s.accounts.list.len() < crate::ui::modals::account::MAX_ACCOUNTS;

    let mut entries: Vec<Entry> = Vec::new();
    // the status choices first: the card under the menu already shows who you are
    for (value, label, hint) in CHOICES {
        let st = state.clone();
        let colour = crate::ui::kit::badge::Presence::from_api(value).color(cx);
        let selected = shown == value;
        entries.push(custom(move |_, _| {
            let st = st.clone();
            status_row(value, label, hint, colour, selected, clearing, move |cx| {
                select(&st, value, cx)
            })
            .into_any_element()
        }));
    }
    if let Some(e) = error {
        entries.push(custom(move |_, _| {
            notice(e.clone(), true).into_any_element()
        }));
    }
    entries.push(Entry::Divider);
    // the status text, or "Add status text"
    {
        let st = state.clone();
        let busy = pending.is_some() || clearing;
        let line = status_text.clone();
        let emoji = status_emoji.clone();
        let files = files.clone();
        entries.push(custom(move |_, _| {
            let st = st.clone();
            let text: AnyElement = match (&emoji, &line) {
                (None, None) => div()
                    .truncate()
                    .child(t("Add status text").into_owned())
                    .into_any_element(),
                _ => crate::ui::kit::hrow()
                    .min_w_0()
                    .gap(px(4.))
                    .when_some(emoji.clone(), |d, e| {
                        d.child(emoji_mark(&e, files.as_deref(), 16.))
                    })
                    .when_some(line.clone(), |d, l| d.child(div().truncate().child(l)))
                    .into_any_element(),
            };
            action_row(
                "menu-edit-status",
                "pencil-simple",
                text,
                busy,
                move |window, cx| {
                    super::close(cx);
                    crate::ui::modals::account::open_custom_status(window, cx, &st);
                },
            )
            .into_any_element()
        }));
    }
    if status_text.is_some() || status_emoji.is_some() {
        let st = state.clone();
        let busy = pending.is_some() || clearing;
        entries.push(custom(move |_, _| {
            let st = st.clone();
            action_row(
                "menu-clear-status",
                "trash",
                label_text(t("Clear status").into_owned()),
                busy,
                move |_, cx| clear_status(&st, cx),
            )
            .into_any_element()
        }));
    }
    entries.push(Entry::Divider);
    {
        let st = state.clone();
        entries.push(custom(move |_, _| {
            let st = st.clone();
            action_row(
                "menu-edit-profile",
                "user-circle",
                label_text(t("Edit profile").into_owned()),
                false,
                move |_, cx| {
                    super::close(cx);
                    st.update(cx, |s, cx| {
                        s.open_settings(SettingsTarget::User("profile".into()), cx)
                    });
                },
            )
            .into_any_element()
        }));
        let st = state.clone();
        entries.push(custom(move |_, _| {
            let st = st.clone();
            action_row(
                "menu-settings",
                "gear-six",
                label_text(t("User settings").into_owned()),
                false,
                move |_, cx| {
                    super::close(cx);
                    st.update(cx, |s, cx| {
                        s.open_settings(SettingsTarget::User("account".into()), cx)
                    });
                },
            )
            .into_any_element()
        }));
    }
    entries.push(Entry::Divider);
    // other accounts on this device
    entries.push(custom(move |_, _| {
        let words = crate::ui::kit::hrow()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .child(t("Switch accounts").into_owned()),
            )
            // the caret turns over when open
            .child(div().flex_none().child(icons::icon(
                if accounts_open {
                    "caret-up"
                } else {
                    "caret-down"
                },
                14.,
                look::fg_secondary(),
            )))
            .into_any_element();
        action_row(
            "menu-switch-accounts",
            "users",
            words,
            false,
            move |_, cx| {
                with(|l| l.accounts_open = !l.accounts_open);
                super::refresh(cx);
            },
        )
        .into_any_element()
    }));
    if accounts_open {
        let p = crate::ui::colors(cx);
        let st = state.clone();
        entries.push(custom(move |_, _| {
            let rtl = crate::ui::is_rtl();
            let mut group = v_flex()
                .when(!rtl, |d| d.ml(px(14.)).pl(px(6.)).border_l_1())
                .when(rtl, |d| d.mr(px(14.)).pr(px(6.)).border_r_1())
                .border_color(crate::ui::frame::tok::border_subtle());
            for (id, name, pic, host) in &accounts {
                let is_active = active.as_deref() == Some(id.as_str());
                let (st, uid) = (st.clone(), id.clone());
                let picture = crate::ui::avatar::avatar(pic.clone(), 24., &p, None);
                let words = crate::ui::kit::hrow()
                    .flex_1()
                    .min_w_0()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .when(crate::ui::dir_text::has_arabic(&name), |d| {
                                d.flex().when(rtl, |d| d.justify_end())
                            })
                            .child(crate::ui::dir_text::auto_one(&name)),
                    )
                    // an account on another server says where it is
                    .children(host.clone().map(|h| {
                        div()
                            .flex_none()
                            .max_w(px(120.))
                            .truncate()
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .child(h)
                    }))
                    .into_any_element();
                group = group.child(
                    row_with(
                        SharedString::from(format!("menu-account-{id}")),
                        picture,
                        words,
                        switching,
                        move |_, cx| {
                            if is_active {
                                super::close(cx);
                                return;
                            }
                            with(|l| l.switching = true);
                            super::close(cx);
                            let uid = uid.clone();
                            st.update(cx, |s, cx| s.switch_account(&uid, cx));
                        },
                    )
                    // (lane sweep) Maher's rule: the open account wears the accent
                    // border, no check
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if is_active {
                        crate::ui::frame::tok::accent()
                    } else {
                        gpui::transparent_black()
                    }),
                );
            }
            if can_add {
                let st = st.clone();
                group = group.child(action_row(
                    "menu-add-account",
                    "plus",
                    label_text(t("Add an account").into_owned()),
                    switching,
                    move |_, cx| {
                        with(|l| l.switching = true);
                        super::close(cx);
                        st.update(cx, |s, cx| s.add_account(cx));
                    },
                ));
            } else {
                group = group.child(notice(
                    t_args(
                        "You can be signed in to up to {MAX_ACCOUNTS} accounts on one device.",
                        &[(
                            "MAX_ACCOUNTS",
                            zrzur_i18n::Arg::from(crate::ui::modals::account::MAX_ACCOUNTS),
                        )],
                    ),
                    false,
                ));
            }
            let st = st.clone();
            group = group.child(action_row(
                "menu-manage-accounts",
                "gear-six",
                label_text(t("Manage accounts").into_owned()),
                false,
                move |window, cx| {
                    super::close(cx);
                    crate::ui::modals::account::open_switch_accounts(window, cx, &st);
                },
            ));
            group.into_any_element()
        }));
    }

    let mut menu = Menu::new(entries);
    // `width: min(280px, 100vw - 24px)`
    menu.min_w = 280.;
    menu.max_w = Some(280.);
    menu.anchor = if crate::ui::is_rtl() {
        gpui::Anchor::BottomRight
    } else {
        gpui::Anchor::BottomLeft
    };
    menu
}

fn custom(f: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Entry {
    Entry::Custom(Rc::new(f))
}

/// `select`: the choice shows at once; saving happens quietly and only a
/// real failure is shown (the menu opens again with it).
fn select(state: &Entity<AppState>, value: &'static str, cx: &mut App) {
    with(|l| l.error = None);
    let current = state
        .read(cx)
        .store
        .me()
        .and_then(|u| u.status.as_ref())
        .and_then(|x| x.presence.as_ref())
        .map(|p| format!("{p:?}"))
        .or_else(|| {
            state
                .read(cx)
                .store
                .me()
                .filter(|u| u.online)
                .map(|_| "Online".to_owned())
        });
    super::close(cx);
    if current.as_deref() == Some(value) {
        return;
    }
    with(|l| l.pending = Some(value));
    let body = serde_json::json!({ "status": { "presence": value } });
    let Ok(data) = serde_json::from_value::<zrzur_core::models::DataEditUser>(body.clone()) else {
        return;
    };
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    // (lane people) the dot changes everywhere at once (optimistic); a
    // failure puts the old one back
    let before = state.update(cx, |s, cx| {
        let b = crate::ui::people::apply_my_status(s, &body);
        cx.notify();
        b
    });
    let st = state.downgrade();
    cx.spawn(async move |cx| {
        let result = crate::runtime::run(async move { api.edit_me(&data).await }).await;
        with(|l| l.pending = None);
        let _ = st.update(cx, |s, cx| match result {
            Ok(Ok(user)) => {
                s.store.upsert_user(user);
                cx.notify();
            }
            Ok(Err(e)) => {
                crate::ui::people::restore_me(s, before);
                let text = crate::errors::error_text(&e);
                s.show_error(
                    if text.is_empty() {
                        t("Couldn't update your status. Please try again.").into_owned()
                    } else {
                        text
                    },
                    cx,
                );
            }
            Err(_) => {
                crate::ui::people::restore_me(s, before);
                s.show_error(
                    t("Couldn't update your status. Please try again.").into_owned(),
                    cx,
                )
            }
        });
    })
    .detach();
}

/// `clearStatus`: removes the status text; the menu stays open until it is done.
fn clear_status(state: &Entity<AppState>, cx: &mut App) {
    let body = serde_json::json!({ "remove": ["StatusText"] });
    let Ok(data) = serde_json::from_value::<zrzur_core::models::DataEditUser>(body.clone()) else {
        return;
    };
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    // (lane people) gone at once everywhere; back when it fails
    let before = state.update(cx, |s, cx| {
        let b = crate::ui::people::apply_my_status(s, &body);
        cx.notify();
        b
    });
    with(|l| {
        l.clearing = true;
        l.error = None;
    });
    super::refresh(cx);
    let st = state.downgrade();
    cx.spawn(async move |cx| {
        let result = crate::runtime::run(async move { api.edit_me(&data).await }).await;
        with(|l| l.clearing = false);
        let ok = matches!(result, Ok(Ok(_)));
        let failed = match &result {
            Ok(Err(e)) => Some(crate::errors::error_text(e)),
            Err(_) => Some(String::new()),
            Ok(Ok(_)) => None,
        };
        let _ = st.update(cx, |s, cx| {
            if let Ok(Ok(user)) = result {
                s.store.upsert_user(user);
            } else {
                crate::ui::people::restore_me(s, before);
            }
            cx.notify();
        });
        let _ = cx.update(|cx| {
            if ok {
                super::close(cx);
            } else if let Some(text) = failed {
                with(|l| {
                    l.error = Some(if text.is_empty() {
                        t("Couldn't clear your status. Please try again.").into_owned()
                    } else {
                        text
                    })
                });
                super::refresh(cx);
            }
        });
    })
    .detach();
}

/// `StatusButton`: dot, label (and hint); the chosen one has an accent border
fn status_row(
    value: &'static str,
    label: &'static str,
    hint: Option<&'static str>,
    colour: Hsla,
    selected: bool,
    disabled: bool,
    on: impl Fn(&mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let rtl = crate::ui::is_rtl();
    crate::ui::kit::hrow()
        .id(SharedString::from(format!("menu-status-{value}")))
        .w_full()
        .items_center()
        .gap(px(12.))
        .min_h(px(36.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .text_color(if selected {
            look::fg_primary()
        } else {
            look::fg_secondary()
        })
        .cursor_pointer()
        .hover(|d| d.bg(look::float_hover()).text_color(look::fg_primary()))
        .when(disabled, |d| d.opacity(0.5).cursor_default())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(!disabled, |d| d.on_click(move |_, _, cx| on(cx)))
        // `UserStatus size="14"` in an 18 px slot
        .child(
            div()
                .w(px(18.))
                .flex_none()
                .flex()
                .justify_center()
                .child(div().size(px(10.)).rounded_full().bg(colour)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .when(rtl, |d| d.items_end())
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .child(t(label).into_owned()),
                )
                .when_some(hint, |d, h| {
                    d.child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(look::fg_muted())
                            .child(t(h).into_owned()),
                    )
                }),
        )
        // (lane sweep, Maher: no check marks) the chosen status is a selected
        // row: accent border, no check
        .border_1()
        .border_color(if selected {
            crate::ui::frame::tok::accent()
        } else {
            gpui::transparent_black()
        })
}

fn label_text(text: String) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .child(text)
        .into_any_element()
}

/// `Action`: a 26 px icon tile and its words
fn action_row(
    id: &'static str,
    glyph: &'static str,
    words: AnyElement,
    disabled: bool,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    // (lane fixQ) the settings gear turns on hover, as every gear does
    if crate::ui::kit::alive::is_gear(glyph) {
        let picture =
            crate::ui::kit::alive::gear(id, 16., look::fg_secondary(), look::fg_primary())
                .into_any_element();
        return row_with(SharedString::from(id), picture, words, disabled, on)
            .relative()
            .when(!disabled, |d| d.child(crate::ui::kit::alive::sensor(id)));
    }
    let picture = icons::icon(glyph, 16., look::fg_secondary()).into_any_element();
    row_with(SharedString::from(id), picture, words, disabled, on)
}

fn row_with(
    id: SharedString,
    picture: AnyElement,
    words: AnyElement,
    disabled: bool,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let rtl = crate::ui::is_rtl();
    crate::ui::kit::hrow()
        .id(id)
        .w_full()
        .items_center()
        .gap(px(12.))
        .min_h(px(38.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .text_size(px(13.))
        .when(rtl, |d| d.text_right())
        .text_color(look::fg_secondary())
        .cursor_pointer()
        .hover(|d| d.bg(look::float_hover()).text_color(look::fg_primary()))
        .when(disabled, |d| d.opacity(0.5).cursor_default())
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .when(!disabled, |d| {
            d.on_click(move |_, window, cx| on(window, cx))
        })
        .child(
            div()
                .flex_none()
                .size(px(26.))
                .when(!rtl, |d| d.ml(px(-4.)))
                .when(rtl, |d| d.mr(px(-4.)))
                .flex()
                .items_center()
                .justify_center()
                .child(picture),
        )
        .child(words)
}

/// `Notice`: a quiet box, red for an error
fn notice(text: String, error: bool) -> gpui::Div {
    div()
        .mx(px(8.))
        .my(px(4.))
        .px(px(10.))
        .py(px(9.))
        .rounded(px(8.))
        .bg(look::fg_primary().opacity(0.04))
        .border_1()
        .border_color(crate::ui::frame::tok::border_subtle())
        .text_size(px(12.))
        .text_color(if error {
            look::danger()
        } else {
            look::fg_secondary()
        })
        .when(crate::ui::is_rtl(), |d| d.text_right())
        .child(text)
}

/// The status emoji: a custom emoji (a 26-letter id) as its picture,
/// otherwise the character itself
pub fn emoji_mark(emoji: &str, files: Option<&str>, size: f32) -> AnyElement {
    let custom = emoji.len() == 26 && emoji.chars().all(|c| c.is_ascii_alphanumeric());
    match files.filter(|_| custom) {
        Some(base) => img(SharedString::from(format!("{base}/emojis/{emoji}")))
            .size(px(size))
            .flex_none()
            .into_any_element(),
        None => crate::ui::emoji_box::unicode(emoji, size),
    }
}

thread_local! {
    static CARD: std::cell::Cell<Option<gpui::Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
}

/// Drawn inside the card the menu opens from (absolute, full size): it
/// remembers where the card is, for [`card_corner`].
pub fn card_probe() -> impl IntoElement {
    gpui::canvas(
        |bounds, _, _| CARD.with(|c| c.set(Some(bounds))),
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The card's top-start corner (top-right in Arabic), or the pointer.
pub fn card_corner(window: &Window) -> Point<Pixels> {
    match CARD.with(|c| c.get()) {
        Some(b) if crate::ui::is_rtl() => gpui::point(b.origin.x + b.size.width, b.origin.y),
        Some(b) => b.origin,
        None => window.mouse_position(),
    }
}

/// Unfolds "Switch accounts" (the dev command `menu-account open`).
pub fn unfold(cx: &mut App) {
    with(|l| l.accounts_open = true);
    super::refresh(cx);
}
