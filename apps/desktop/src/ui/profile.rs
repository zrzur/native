//! The full profile (`modal/modals/UserProfile.tsx` with the parts of
//! `components/ui/components/features/profiles/*` it draws):
//!
//! ```text
//! [ banner                              x ]
//! [ (avatar) (status)  [Message] [+] [...] ]
//! [ Name  (official) (bot)         badges ]
//! [ username#tag • pronouns               ]
//! [ sections, roles in the server         ]
//! [ in common, member since, note         ]
//! [ message box, user ID                  ]
//! ```
//!
//! Open it from anywhere with [`open`]. Its "..." is the user menu
//! (`crate::ui::menus::open_user_menu` with `from_profile`).

pub mod activity;
pub mod badges;
mod bot;
mod card;
pub(crate) mod chip_row;
mod designs;
#[cfg(debug_assertions)]
pub mod dev_avatar;
#[cfg(debug_assertions)]
pub mod dev_seed;
#[cfg(debug_assertions)]
pub mod dev_tag;
pub(crate) mod interests;
pub mod looks;
mod marks;
#[cfg(test)]
mod motion_tests;
pub mod worn;
// (lane profile) the colour of the picture for a profile without a banner
pub(crate) mod avatar_tone;
// (lane profile) the profile's glass: the wash, the panel, its lines
pub(crate) mod glass;
pub mod name_style;
pub(crate) mod sections;
pub mod server_card;
pub mod tone;
pub mod warm;

pub use card::{close as close_card, is_open as card_is_open, overlay as card_overlay};
#[allow(unused_imports)]
pub use marks::{bot_label, official_label, server_mark_id, server_status_badges, server_tag};

use std::cell::RefCell;
use std::collections::HashSet;

use gpui::{
    App, AppContext, ClickEvent, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, Subscription, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_component::{WindowExt as _, h_flex, v_flex};
use zrzur_core::models::{self as v0, RelationshipStatus as R};
use zrzur_i18n::t;

use super::avatar::{Ring, avatar_on, file_url, presence_of, user_avatar};
use super::frame::tok;
use super::menus::{UserMenuTarget, icons, open_user_menu};
use super::{arg, colors, is_rtl, tf};
use crate::state::{AppState, Relation, Route, SettingsTarget};

#[allow(unused_imports)]
pub use badges::{badge_ids, mark as badge_mark};

thread_local! {
    /// People whose profile is open now (`isProfileOpen`)
    static OPEN: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Whether this person's profile is open now (the user menu then has no
/// "Profile" row).
pub fn is_open_for(user: &str, _cx: &App) -> bool {
    OPEN.with(|o| o.borrow().contains(user))
}

/// Opens the profile of `user`, as a member of `server` when given.
pub fn open(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    user: &str,
    server: Option<String>,
) {
    #[cfg(windows)]
    if crate::ui::activity::full::here(window) {
        let (state, user) = (state.clone(), user.to_owned());
        return crate::ui::activity::full::leave_first(window, cx, move |window, cx| {
            open(window, cx, &state, &user, server)
        });
    }
    crate::ui::menus::close(cx);
    card::close(cx);
    let view =
        cx.new(|cx| ProfileView::new(state.clone(), user.to_owned(), server, false, window, cx));
    let focus = view.read(cx).focus.clone();
    // MotionPresence area "modals": follows the Animations switch
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, window, cx| {
        // a framed profile keeps its frame's sides on screen too
        let (x, _, _) = view.read(cx).frame_room(cx);
        let room = if x > 0. { 2. * (x + 12.) } else { 0. };
        let width = px(full_width(f32::from(window.viewport_size().width), room));
        crate::ui::modals::frame::enter_answers_nothing(dialog)
            .entrance(motion_entrance)
            .w(width)
            .centered()
            .p_0()
            .close_button(false)
            .child(view.clone())
    });
    // a dialog whose own handle has the focus moves it to its first field:
    // right for a form, but a profile opened with its note or message box
    // ready to type in. The profile holds the focus itself
    window.focus(&focus, cx);
}

/// Opens the profile card (`UserCard`) of `user` at `at` (window
/// coordinates: beside the name or picture that was clicked), as a member of
/// `server` when given. Needs [`card_overlay`] in the window root.
pub fn open_card(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    user: &str,
    server: Option<String>,
    at: gpui::Point<gpui::Pixels>,
) {
    open_card_at(window, cx, state, user, server, at, gpui::Anchor::TopLeft)
}

/// [`open_card`] with the card's corner that sits at `at`: the member list
/// opens it on the reading start side of the row (`left-start`), so
/// `TopRight` there (`TopLeft` in Arabic).
pub fn open_card_at(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    user: &str,
    server: Option<String>,
    at: gpui::Point<gpui::Pixels>,
    anchor: gpui::Anchor,
) {
    crate::ui::menus::close(cx);
    // official accounts are not people: no card (`floatingUserMenus`)
    if state.read(cx).store.user(user).is_some_and(|u| u.official) {
        return;
    }
    let view =
        cx.new(|cx| ProfileView::new(state.clone(), user.to_owned(), server, true, window, cx));
    card::show(view, at, anchor, window, cx);
}

/// The card's width
const CARD_WIDTH: f32 = 360.;

/// The full profile's width in a window `viewport` wide, `room` kept free
/// for its frame.
fn full_width(viewport: f32, room: f32) -> f32 {
    460_f32.min(viewport - room).max(280.)
}

/// The card beside an element (`UserCard`, `right-start`, 5 px off): on
/// its right, top lined up with it, or on its left when there is no room
pub fn open_card_beside(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    user: &str,
    server: Option<String>,
    el: gpui::Bounds<gpui::Pixels>,
) {
    let room = window.viewport_size().width - el.right() - gpui::px(5. + 12.);
    let (at, anchor) = if room >= gpui::px(CARD_WIDTH) {
        (
            gpui::point(el.right() + gpui::px(5.), el.top()),
            gpui::Anchor::TopLeft,
        )
    } else {
        (
            gpui::point(el.left() - gpui::px(5.), el.top()),
            gpui::Anchor::TopRight,
        )
    };
    open_card_at(window, cx, state, user, server, at, anchor);
}

/// A request's answer.
enum Load<T> {
    Loading,
    Ready(T),
    Failed,
}

pub struct ProfileView {
    state: Entity<AppState>,
    user: String,
    server: Option<String>,
    profile: Load<v0::UserProfile>,
    bio: Option<zrzur_markdown::Document>,
    mutual: Option<v0::MutualResponse>,
    note: sections::Note,
    message: Entity<InputState>,
    sending: bool,
    copied: Option<&'static str>,
    /// The banner or the avatar in the image viewer
    viewer: Option<super::image_viewer::Viewer>,
    viewer_focus: gpui::FocusHandle,
    /// The full profile's own focus, see [`open`]
    focus: gpui::FocusHandle,
    /// The placeholders shown (message box, note), redone on a language change
    hints: (SharedString, SharedString),
    /// "Ask to join" on their game
    asked: Option<activity::Asked>,
    /// The Interests tab and what is unfolded there
    interests: interests::Ui,
    /// A bot's public page and commands
    bot: bot::Bot,
    /// A creator's designs and what they wear
    designs: designs::Designs,
    /// The small card beside a name (`UserCard`) instead of the full profile
    card: bool,
    /// About me opened past its four lines (`ProfileBio` Show more)
    bio_open: bool,
    /// chip rows opened past "+N more" (`ProfileChipRow`): links, roles
    chips_open: (bool, bool),
    /// When it opened: the second click of a double-click lands on the card
    /// and must not go on to the full profile
    opened: std::time::Instant,
    /// When the frame's and the effect's files arrived (their clocks)
    frame_clock: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
    effect_clock: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
    /// `ProfilePreview` (Designs): this card wearing another style, and
    /// whether its effect plays (`effectPlay` given)
    preview: Option<v0::UserStyle>,
    preview_effect: bool,
    /// `LiveProfiles`: the person's profile generation this view loaded
    generation: u64,
    _subs: Vec<Subscription>,
}

impl Drop for ProfileView {
    fn drop(&mut self) {
        if !self.card {
            let u = self.user.clone();
            OPEN.with(|o| o.borrow_mut().remove(&u));
        }
    }
}

impl ProfileView {
    fn new(
        state: Entity<AppState>,
        user: String,
        server: Option<String>,
        card: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // the card's "..." still offers View full profile
        if !card {
            OPEN.with(|o| o.borrow_mut().insert(user.clone()));
        }
        let name = state
            .read(cx)
            .store
            .user(&user)
            .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
            .unwrap_or_default();
        let message =
            cx.new(|cx| InputState::new(window, cx).placeholder(tf("Message @{0}", &[arg(name)])));
        let note_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(2, 6)
                .placeholder(t("Add a note").into_owned())
        });
        let mut subs = vec![cx.observe(&state, |_, _, cx| cx.notify())];
        subs.push(cx.subscribe_in(
            &message,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { shift: false, .. } = ev {
                    this.send(window, cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &note_input,
            window,
            |this: &mut Self, input, ev: &InputEvent, _, cx| match ev {
                InputEvent::Change => {
                    let text = input.read(cx).value().to_string();
                    this.note.write(&this.state, &this.user, text, cx);
                }
                InputEvent::Blur => this.note.flush(&this.state, &this.user, cx),
                _ => {}
            },
        ));
        let mut this = Self {
            state: state.clone(),
            user: user.clone(),
            server,
            profile: Load::Loading,
            bio: None,
            mutual: None,
            note: sections::Note::new(note_input),
            message,
            sending: false,
            copied: None,
            viewer: None,
            viewer_focus: cx.focus_handle(),
            focus: cx.focus_handle(),
            hints: Default::default(),
            asked: None,
            interests: Default::default(),
            bot: Default::default(),
            designs: Default::default(),
            card,
            bio_open: false,
            chips_open: (false, false),
            opened: std::time::Instant::now(),
            frame_clock: Default::default(),
            effect_clock: Default::default(),
            preview: None,
            preview_effect: false,
            generation: crate::ui::pages::live_profiles::generation(&user),
            _subs: subs,
        };
        this.load(window, cx);
        this
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let user = self.user.clone();
        warm::restore(&state, cx);
        let (me, known, bot) = {
            let s = state.read(cx);
            (
                s.store.me.clone().unwrap_or_default(),
                s.store.users.contains_key(&user),
                s.store.user(&user).is_some_and(|u| u.bot.is_some()),
            )
        };
        // (perf) a profile opened before shows at once from its last copy;
        // the fresh one below replaces it when it comes
        if let Some(profile) = cached_profile(&user) {
            self.bio = profile
                .content
                .as_deref()
                .filter(|c| !c.trim().is_empty())
                .map(zrzur_markdown::parse);
            self.profile = Load::Ready(profile);
        }
        if let Some(m) = cached_mutual(&me, &user) {
            self.mutual = Some(m);
        }
        if !known {
            let u = user.clone();
            super::modals::call(
                &state,
                window,
                cx,
                move |api| async move { api.user(&u).await },
                |this: &mut Self, r, _, cx| {
                    if let Ok(user) = r {
                        this.state.update(cx, |s, cx| {
                            s.store.upsert_user(user);
                            cx.notify();
                        });
                    }
                },
            );
        }
        if let Some(sv) = self.server.clone()
            && state.read(cx).store.member(&sv, &user).is_none()
        {
            let u = user.clone();
            super::modals::call(
                &state,
                window,
                cx,
                move |api| async move { api.member(&sv, &u).await },
                |this: &mut Self, r, _, cx| {
                    match r {
                        Ok(member) => this.state.update(cx, |s, cx| {
                            s.store
                                .members
                                .insert((member.id.server.clone(), member.id.user.clone()), member);
                            cx.notify();
                        }),
                        // not a member (any more): the profile without the server
                        Err(_) => this.server = None,
                    }
                },
            );
        }
        let u = user.clone();
        let asked_by = warm::asker(&state, cx);
        super::modals::call(
            &state,
            window,
            cx,
            move |api| async move { api.profile(&u).await },
            move |this: &mut Self, r, window, cx| {
                match r {
                    Ok(profile) => {
                        if profile.creator
                            && let Some(user) = this.state.read(cx).store.user(&this.user).cloned()
                        {
                            let state = this.state.clone();
                            designs::load(&state, &user, window, cx, |v: &mut Self| &mut v.designs);
                        }
                        this.bio = profile
                            .content
                            .as_deref()
                            .filter(|c| !c.trim().is_empty())
                            .map(zrzur_markdown::parse);
                        warm::keep(&this.state, asked_by.as_deref(), &this.user, &profile, cx);
                        this.profile = Load::Ready(profile);
                    }
                    // the last copy stays when there is one
                    Err(_) if matches!(this.profile, Load::Ready(_)) => {}
                    Err(_) => this.profile = Load::Failed,
                }
                cx.notify();
            },
        );
        if bot {
            bot::load(
                &state,
                &user,
                self.server.as_deref(),
                window,
                cx,
                |v: &mut Self| &mut v.bot,
            );
        }
        if me != user && !bot {
            let u = user.clone();
            let (asked_by, my_id) = (warm::asker(&state, cx), me.clone());
            super::modals::call(
                &state,
                window,
                cx,
                move |api| async move { api.mutual(&u).await },
                move |this: &mut Self, r, _, cx| {
                    if let Ok(m) = r {
                        // kept only while the account that asked is the open one
                        if asked_by == warm::asker(&this.state, cx) {
                            keep_mutual(&my_id, &this.user, &m);
                        }
                        this.mutual = Some(m);
                        cx.notify();
                    }
                },
            );
        }
        if me != user {
            self.note.load(&state, &user, window, cx);
        }
    }

    /// `ProfileMessage`: Enter opens the DM, sends there, and goes to it.
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let content = self.message.read(cx).value().trim().to_owned();
        if content.is_empty() || self.sending {
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.sending = true;
        let user = self.user.clone();
        let state = self.state.clone();
        let message = self.message.clone();
        cx.spawn_in(window, async move |this, cx| {
            let result = crate::runtime::run(async move { api.open_dm(&user).await }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.sending = false;
                match result {
                    Ok(Ok(channel)) => {
                        let id = channel.id().to_owned();
                        state.update(cx, |s, cx| {
                            s.store.channels.insert(id.clone(), channel);
                            s.send_message(&id, &content, vec![], cx);
                            s.navigate(Route::Conversation(id), cx);
                        });
                        message.update(cx, |m, cx| m.set_value("", window, cx));
                        this.dismiss(window, cx);
                    }
                    Ok(Err(e)) => {
                        state.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx))
                    }
                    Err(e) => state.update(cx, |s, cx| s.show_error(e.to_string(), cx)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// `openModal({ type: "image_viewer", file })`
    fn view(&mut self, file: &v0::File, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = file_url(self.state.read(cx), file) else {
            return;
        };
        let (width, height) = match &file.metadata {
            v0::Metadata::Image { width, height, .. } => (*width as f32, *height as f32),
            _ => (800., 600.),
        };
        self.viewer = Some(super::image_viewer::Viewer {
            original: format!("{url}/original"),
            url,
            name: file.filename.clone(),
            size: super::composer_files::human_size(file.size as u64),
            width,
            height,
            menu: Some(crate::ui::menus::message::MenuFile::Attachment(
                file.clone(),
            )),
            ..Default::default()
        });
        self.viewer_focus.focus(window, cx);
        cx.notify();
    }

    fn copy(&mut self, what: &'static str, text: String, cx: &mut Context<Self>) {
        super::modals::copy(cx, text);
        self.copied = Some(what);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.copied == Some(what) {
                    this.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Closes the card or the dialog (`onClose`)
    fn dismiss(&self, window: &mut Window, cx: &mut App) {
        if self.card {
            card::close(cx);
        } else {
            window.close_dialog(cx);
        }
    }

    /// The card's banner or picture: the full profile (`openFull`), never
    /// on the second click of the double-click that opened the card
    fn open_full(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let v = this.read(cx);
        if v.opened.elapsed() < std::time::Duration::from_millis(450) {
            return;
        }
        let (state, user, server) = (v.state.clone(), v.user.clone(), v.server.clone());
        card::close(cx);
        open(window, cx, &state, &user, server);
    }

    /// `ProfilePreview`: the small card of `user` wearing `style` (Designs'
    /// mirror and design page). Draw it under something that takes the clicks.
    pub fn preview(
        state: &Entity<AppState>,
        user: &str,
        style: v0::UserStyle,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let mut v = Self::new(state.clone(), user.to_owned(), None, true, window, cx);
            v.preview = Some(style);
            v
        })
    }

    /// Wear another style in the preview; a new effect plays again
    pub fn set_preview(&mut self, style: v0::UserStyle, effect: bool, cx: &mut Context<Self>) {
        if self.preview.as_ref().map(|p| (&p.effect, &p.profile_frame))
            != Some((&style.effect, &style.profile_frame))
        {
            self.effect_clock.set(None);
            self.frame_clock.set(None);
        }
        self.preview = Some(style);
        self.preview_effect = effect;
        cx.notify();
    }

    /// `effectPlay` changed: the effect plays once more
    pub fn replay_effect(&mut self, cx: &mut Context<Self>) {
        self.effect_clock.set(None);
        cx.notify();
    }

    /// The room the worn frame takes round this profile (`FramedCard fit`)
    fn frame_room(&self, cx: &App) -> (f32, f32, f32) {
        let s = self.state.read(cx);
        let locked = matches!(&self.profile, Load::Ready(pr) if pr.private)
            && s.store.me.as_deref() != Some(self.user.as_str());
        if locked {
            return (0., 0., 0.);
        }
        let style = self
            .preview
            .as_ref()
            .or_else(|| s.store.user(&self.user).and_then(|u| u.style.as_ref()));
        looks::frame_room(style, if self.card { 360. } else { 460. })
    }
}

/// Closes the card or the full profile's dialog
/// Whatever shows this profile goes: the card when one is open (it sits
/// above any dialog), else the dialog (`props.onClose` on the web)
pub(super) fn close_shown(window: &mut Window, cx: &mut App) {
    if card::is_open(cx) {
        card::close(cx);
    } else {
        window.close_dialog(cx);
    }
}

fn close_profile(card: bool, window: &mut Window, cx: &mut App) {
    if card {
        card::close(cx);
    } else {
        window.close_dialog(cx);
    }
}

/// Small square buttons on the banner's edge (`edgeButton`) and the filled
/// or tonal text buttons (`Button size="sm" shape="square"`).
fn edge_button(
    id: &'static str,
    icon: &'static str,
    tip: String,
    on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    // (lane people) `edgeButton`: `color: var(--profile-ink)` (the card's
    // primary ink), so the icon reads on a coloured profile too
    let colour = tone::fg_primary();
    // (lane profile) `edgeButton`: 32 px, radius 10, the chip's colours
    div()
        .id(id)
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .border_color(tone::border_subtle())
        .bg(tone::bg_raised())
        .cursor_pointer()
        .hover(|d| d.bg(tone::nav_hover()))
        // pressed: `--profile-chip-hover`, else `--z-nav-selected`
        .active(|d| {
            d.bg(if tone::current().is_some() {
                tone::nav_hover()
            } else {
                tok::nav_selected()
            })
        })
        .tooltip(crate::ui::profile::glass::tooltip(tip.clone()))
        .on_click(on)
        .child(icons::icon(icon, 18., colour))
}

fn text_button(
    id: &'static str,
    icon: Option<&'static str>,
    label: String,
    filled: bool,
    on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    // the web's `Button size="sm"`: filled (the default) in the accent,
    // tonal in `--z-btn-tonal-*`; on a profile theme the tonal button takes
    // the chip made solid and a line of the ink (profileTheme.ts)
    let tk = crate::ui::frame::tok::current();
    let (bg, hover, pressed, edge, fg): (
        gpui::Background,
        gpui::Background,
        gpui::Hsla,
        gpui::Hsla,
        gpui::Hsla,
    ) = if filled {
        (
            tk.accent_fill.into(),
            tk.accent_hover.into(),
            tk.accent_pressed,
            gpui::transparent_black(),
            tk.on_accent,
        )
    } else if let Some(t) = tone::current() {
        (
            tone::chip_solid(&t).into(),
            tone::nav_hover().into(),
            tone::nav_hover(),
            tone::fg_primary().opacity(0.10),
            tone::fg_primary(),
        )
    } else {
        (
            tk.btn_tonal_bg.into(),
            tk.btn_tonal_hover.into(),
            tk.btn_tonal_pressed,
            tk.btn_tonal_border,
            tk.fg_primary,
        )
    };
    crate::ui::kit::hrow()
        .id(id)
        .h(px(32.))
        .px(px(12.))
        .gap(px(8.))
        .rounded(px(10.))
        .border_1()
        .border_color(edge)
        .bg(bg)
        .hover(move |d| d.bg(hover))
        .active(move |d| d.bg(pressed))
        .cursor_pointer()
        .text_size(px(15.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .on_click(on)
        .when_some(icon, |d, i| d.child(icons::icon(i, 16., fg)))
        .child(label)
}

impl Render for ProfileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // (LiveProfiles) the person changed their picture, banner, bio or
        // names while this is open: load again
        let generation = crate::ui::pages::live_profiles::generation(&self.user);
        if generation != self.generation {
            self.generation = generation;
            self.load(window, cx);
        }
        // a note about the person is for you alone
        if self.note.written(cx) {
            crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        }
        let p = colors(cx);
        let rtl = is_rtl();
        let state = self.state.clone();
        // (lane profile) `avatarTone`: no banner and no colours of their own,
        // so the banner (and, natively, the card) take the picture's colour
        let picture_tone = {
            let s = state.read(cx);
            let me = s.store.me.as_deref() == Some(self.user.as_str());
            let plain = matches!(&self.profile, Load::Ready(pr) if pr.background.is_none() && (me || !pr.private));
            let mut u = s.store.user(&self.user).cloned();
            if let (Some(u), Some(st)) = (u.as_mut(), self.preview.as_ref()) {
                u.style = Some(st.clone());
            }
            let themed = u.as_ref().and_then(tone::of).is_some();
            let sv = self.server.as_deref().filter(|sv| s.store.member(sv, &self.user).is_some());
            if plain && !themed { avatar_tone::picture_of(s, &self.user, sv) } else { None }
        }
        .and_then(|(key, url)| avatar_tone::tone(&state, &key, &url, window, cx));
        // (lane profile, beyond the web) a banner picture's colour washes the
        // body under the glass too, gently (the picture stays the star)
        let banner_tone = {
            let s = state.read(cx);
            let me = s.store.me.as_deref() == Some(self.user.as_str());
            match &self.profile {
                Load::Ready(pr) if me || !pr.private => pr.background.as_ref().and_then(|f| {
                    file_url(s, f).map(|url| (SharedString::from(format!("banner:{}", f.id)), url))
                }),
                _ => None,
            }
        }
        .and_then(|(key, url)| avatar_tone::tone(&state, &key, &url, window, cx));
        let s = state.read(cx);
        let uid = self.user.clone();
        let server = self
            .server
            .clone()
            .filter(|sv| s.store.member(sv, &uid).is_some());
        let mut user = s.store.user(&uid).cloned();
        if let (Some(u), Some(style)) = (user.as_mut(), self.preview.as_ref()) {
            u.style = Some(style.clone());
        }
        let me_id = s.store.me.clone().unwrap_or_default();
        let is_self = uid == me_id;
        let relation = user
            .as_ref()
            .map(|u| u.relationship.clone())
            .unwrap_or(R::None);
        let bot = user.as_ref().is_some_and(|u| u.bot.is_some());
        let official = user.as_ref().is_some_and(|u| u.official);
        let profile = match &self.profile {
            Load::Ready(pr) => Some(pr.clone()),
            _ => None,
        };
        // a private profile seen from outside: plain, without the person's looks
        let locked = !is_self && profile.as_ref().is_some_and(|pr| pr.private);
        // the colours they chose, readable (`createProfileTheme`); every part
        // below asks `tone` for its colours while this render runs
        // with none of their own and no banner, their picture's colour
        // (`createProfileTheme`'s `picture`: `bannerTheme` of that colour);
        // `ProfilePreview` (a look tried on) passes no picture
        // (lane profile) `createProfileTheme`: `banner() ?? picture()`, the
        // banner's colour first
        let from_picture = picture_tone
            .or(banner_tone)
            .filter(|_| self.preview.is_none())
            .map(tone::from_picture);
        // Zrzur Voice is plain, a profile opened there too
        let theme = if locked || crate::ui::voice_mode::on() {
            None
        } else {
            user.as_ref().and_then(tone::of).or(from_picture)
        };
        tone::set(theme);
        let member = server
            .as_ref()
            .and_then(|sv| s.store.member(sv, &uid))
            .cloned();
        let name = if user.is_none() && matches!(self.profile, Load::Failed) {
            // the name's own wait is over too
            t("Unknown user").into_owned()
        } else {
            crate::ui::people::name_in(&s.store, &uid, server.as_deref())
        };
        let surface = p.boxed;
        // the card's own surface (`--z-bg-popover`), the picture's colour in it
        let base_bg = if self.card {
            super::menus::look::popover_bg()
        } else {
            surface
        };
        let card_bg = picture_tone.map_or(base_bg, |t| avatar_tone::surface(t, base_bg));
        // (lane profile) `--profile-top`/`--profile-bottom`: the theme's
        // gradient, else the card's own surface
        let (wash_top, wash_bottom) = theme.map_or((card_bg, card_bg), |t| (t.top, t.bottom));
        // (lane profile) the "..." menu wears this glass too
        let menu_tint = glass::menu_tint(glass::float_look());
        let card = self.card;
        let style = if locked {
            None
        } else {
            user.as_ref().and_then(|u| u.style.clone())
        };
        let moving = looks::motion(cx);

        // ---- banner (ProfileBanner: the card's 3:1 of 360 px, the full 3:1 of 460)
        let (banner_h, ring, pic_size) = if card {
            (120., 88., 80.)
        } else {
            (152., 92., 84.)
        };
        // the card's corner inside its 1 px border; the banner is cut to it
        // (GPUI's overflow clip is square, so the banner rounds itself)
        let corner = if card { 13. } else { 12. };
        let inset = 16.;
        let banner_url = if locked {
            None
        } else {
            profile
                .as_ref()
                .and_then(|pr| pr.background.as_ref())
                .and_then(|f| file_url(s, f))
        };
        let banner = {
            let base = div()
                .id("profile-banner")
                .w_full()
                .h(px(banner_h))
                .rounded_t(px(corner))
                .overflow_hidden();
            let base = match &banner_url {
                // decoded at the size it is drawn (3:1 of the card's width): a
                // moving banner kept at its file's size held every frame at 1920 px
                Some(url) => base.child(
                    img(SharedString::from(crate::image_cache::fit_shown(
                        url,
                        banner_h * 3.,
                        banner_h,
                    )))
                    .w_full()
                    .h(px(banner_h))
                    .rounded_t(px(corner))
                    .object_fit(ObjectFit::Cover),
                ),
                // `toneBanner`: 160deg, the colour lit at the top corner, deeper below
                None if picture_tone.is_some() => {
                    let (from, to) = avatar_tone::banner(picture_tone.unwrap_or_default());
                    base.bg(gpui::linear_gradient(
                        160.,
                        gpui::linear_color_stop(from, 0.),
                        gpui::linear_color_stop(to, 1.),
                    ))
                }
                // a themed profile's banner: its gradient shows through (lane
                // sweep, Maher: no washed-out bands)
                None if theme.is_some() => base,
                // ProfileBanner `fallback`: an accent wash, not grey
                None => base.bg(gpui::linear_gradient(
                    135.,
                    gpui::linear_color_stop(
                        super::frame::mix(tok::accent(), tok::bg_raised(), 0.55),
                        0.,
                    ),
                    gpui::linear_color_stop(
                        super::frame::mix(
                            tok::accent(),
                            crate::ui::frame::tok::current().bg_app,
                            0.18,
                        ),
                        1.,
                    ),
                )),
            };
            let file = if locked {
                None
            } else {
                profile.as_ref().and_then(|pr| pr.background.clone())
            };
            let entity = cx.entity().downgrade();
            if card {
                // the card's banner opens the full profile (`clickBanner`)
                base.cursor_pointer().on_click(move |_, window, cx| {
                    if let Some(this) = entity.upgrade() {
                        Self::open_full(&this, window, cx);
                    }
                })
            } else {
                base.when_some(file, |d, file| {
                    d.cursor_pointer().on_click(move |_, window, cx| {
                        let _ = entity.update(cx, |this, cx| this.view(&file, window, cx));
                    })
                })
            }
        };
        let no_dot = official || locked;
        let avatar_url = user_avatar(s, &uid, server.as_deref());
        let avatar_file = user.as_ref().and_then(|u| u.avatar.clone());
        let decoration = if locked {
            None
        } else {
            worn::live_decoration(
                s,
                user.as_ref().and_then(|u| u.style.as_ref()),
                pic_size,
                moving,
            )
        };
        let entity = cx.entity().downgrade();
        let pic = div()
            .id("profile-avatar")
            .absolute()
            .top(px(banner_h - ring / 2.))
            .when(rtl, |d| d.right(px(inset)))
            .when(!rtl, |d| d.left(px(inset)))
            .size(px(ring))
            .rounded_full()
            .bg(theme.map_or(card_bg, |t| t.top))
            .flex()
            .items_center()
            .justify_center()
            .when(card, |d| {
                let entity = entity.clone();
                d.cursor_pointer().on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    if let Some(this) = entity.upgrade() {
                        Self::open_full(&this, window, cx);
                    }
                })
            })
            .when_some(avatar_file.filter(|_| !card), |d, file| {
                d.cursor_pointer().on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = entity.update(cx, |this, cx| this.view(&file, window, cx));
                })
            })
            // the dot's hole in the card's own colour behind the picture
            .child(avatar_on(
                avatar_url,
                pic_size,
                &p,
                (!no_dot).then(|| presence_of(&p, user.as_ref())),
                Ring::on(theme.map_or(card_bg, |t| t.top)),
            ))
            // AvatarDecoration: a creator's picture, 1.5x the avatar, centred on it
            .when_some(decoration, |d, picture| {
                let at = px((ring - pic_size * 1.5) / 2.);
                let inset = px((ring - pic_size) / 2.);
                let dot = (!no_dot).then(|| {
                    crate::ui::avatar::dot_above(presence_of(&p, user.as_ref()), pic_size, &p)
                });
                d.child(picture.absolute().top(at).left(at)).child(
                    div()
                        .absolute()
                        .top(inset)
                        .left(inset)
                        .size(px(pic_size))
                        .children(dot),
                )
            });

        // ---- edge: status bubble and actions
        // `statusLine`: the emoji as a picture, then the words
        let status_mark = user
            .as_ref()
            .filter(|_| !locked)
            .and_then(|u| crate::ui::sidebar::status_emoji(s, u, 14.));
        let status = user
            .as_ref()
            .filter(|_| !locked)
            .and_then(|u| u.status.as_ref())
            .and_then(|st| st.text.as_deref())
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .or_else(|| status_mark.is_some().then(String::new));
        // someone who could not be found (yet): nothing to do with them
        let unknown = user.is_none();
        let mut actions = crate::ui::kit::hrow().gap(px(8.)).flex_wrap();
        if unknown {
            // no Message or Add friend to nobody
        } else if is_self {
            let (st, sv) = (state.clone(), server.clone());
            actions = actions.child(text_button(
                "edit-profile",
                Some("pencil-simple"),
                t("Edit profile").into_owned(),
                true,
                move |_, window, cx| {
                    close_profile(card, window, cx);
                    match &sv {
                        Some(sv) => crate::ui::menus::hooks::open(
                            crate::ui::menus::hooks::Dialog::ServerIdentity {
                                server: sv.clone(),
                                user: st.read(cx).store.me.clone().unwrap_or_default(),
                            },
                            window,
                            cx,
                            &st,
                        ),
                        None => st.update(cx, |s, cx| {
                            s.open_settings(SettingsTarget::User("profile".into()), cx)
                        }),
                    }
                },
            ));
        } else {
            let public_bot = bot::is_public(&self.bot);
            if public_bot {
                let (st, u) = (state.clone(), uid.clone());
                // (Maher 2026-12-18) Add bot in the profile's own colours on a
                // coloured profile, our accent on a plain one
                actions = actions.child(text_button(
                    "add-bot",
                    Some("plus"),
                    t("Add bot").into_owned(),
                    tone::current().is_none(),
                    move |_, window, cx| {
                        crate::ui::modals::bots::open_add_bot(window, cx, &st, &u, None);
                    },
                ));
            }
            if relation != R::Blocked {
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button(
                    "message",
                    Some("chat-circle"),
                    t("Message").into_owned(),
                    !public_bot,
                    move |_, window, cx| {
                        close_profile(card, window, cx);
                        st.update(cx, |s, cx| s.open_dm(&u, cx));
                    },
                ));
            }
            if relation == R::Incoming {
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button(
                    "accept",
                    Some("check"),
                    t("Accept request").into_owned(),
                    false,
                    move |_, _, cx| st.update(cx, |s, cx| s.relation(Relation::Accept, &u, cx)),
                ));
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button(
                    "ignore",
                    None,
                    t("Ignore").into_owned(),
                    false,
                    move |_, _, cx| st.update(cx, |s, cx| s.relation(Relation::Remove, &u, cx)),
                ));
            }
            if relation == R::Outgoing {
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button(
                    "cancel",
                    None,
                    t("Cancel request").into_owned(),
                    false,
                    move |_, _, cx| st.update(cx, |s, cx| s.relation(Relation::Remove, &u, cx)),
                ));
            }
            if relation == R::None && !bot {
                let (st, tag) = (
                    state.clone(),
                    user.as_ref()
                        .map(|u| format!("{}#{}", u.username, u.discriminator))
                        .unwrap_or_default(),
                );
                actions = actions.child(edge_button(
                    "add-friend",
                    "user-plus",
                    t("Add friend").into_owned(),
                    move |_, _, cx| st.update(cx, |s, cx| s.relation(Relation::Request, &tag, cx)),
                ));
            }
            let (st, u, sv) = (state.clone(), uid.clone(), server.clone());
            let more = edge_button(
                "more",
                "dots-three",
                t("More").into_owned(),
                move |ev, window, cx| {
                    let target = UserMenuTarget {
                        user: u.clone(),
                        server: sv.clone(),
                        from_profile: true,
                        ..Default::default()
                    };
                    crate::ui::menus::look::tint_next(menu_tint);
                    open_user_menu(&st, target, ev.position(), window, cx);
                },
            );
            // long words (German, Russian, Spanish) take a second line; the
            // "…" button stays on the first instead of standing alone below
            actions = crate::ui::kit::hrow()
                .items_start()
                .gap(px(8.))
                .child(actions.min_w_0())
                .child(more);
        }
        // the card's edge has Add friend alone (`ProfileAddFriend`); the rest
        // is in its corner and its foot
        if card {
            actions = crate::ui::kit::hrow().gap(px(8.));
            if relation == R::None && !bot && !is_self && !unknown {
                let (st, tag) = (
                    state.clone(),
                    user.as_ref()
                        .map(|u| format!("{}#{}", u.username, u.discriminator))
                        .unwrap_or_default(),
                );
                actions = actions.child(edge_button(
                    "add-friend",
                    "user-plus",
                    t("Add friend").into_owned(),
                    move |_, _, cx| st.update(cx, |s, cx| s.relation(Relation::Request, &tag, cx)),
                ));
            }
        }
        // (Maher 2026-12-18) a bot's Add bot is in the card's foot, full
        // width over Message (was a small pink pill at the end of the name's
        // line, before that a grey button under the name and on the edge)
        let add_bot = card && bot && !is_self && bot::is_public(&self.bot);
        // in a narrow window the buttons do not fit beside the picture ("Edit
        // profile" ran over the edge in Arabic): a row of their own
        let tight = !card && {
            let (x, _, _) = self.frame_room(cx);
            full_width(
                crate::ui::screens::width(),
                if x > 0. { 2. * (x + 12.) } else { 0. },
            ) < 420.
        };
        let (actions, own_row) = if tight {
            (None, Some(actions))
        } else {
            (Some(actions), None)
        };
        let edge = crate::ui::kit::hrow()
            .w_full()
            .items_start()
            .gap(px(8.))
            .pt(px(8.))
            .min_h(px(ring / 2. + 8.))
            .when(!rtl, |d| d.pl(px(inset + ring + 8.)).pr(px(inset)))
            .when(rtl, |d| d.pr(px(inset + ring + 8.)).pl(px(inset)))
            // (lane profile) a speech bubble, as wide as its words, its tail
            // toward the picture
            // over the whole row, the full profile's up on the banner: the
            // buttons beside it left a bot's status one "…" wide
            .relative()
            .child(crate::ui::kit::hrow().flex_1().min_w(px(0.)))
            .when_some(status, |d, text| {
                let place = if card {
                    div().absolute().top(px(8.))
                } else {
                    div().absolute().top(px(2.))
                };
                // the whole status in a tooltip (`title`), as the web
                d.child(
                    place
                        .left(px(if rtl { inset } else { inset + ring + 8. }))
                        .right(px(if rtl { inset + ring + 8. } else { inset }))
                        .child(
                            crate::ui::kit::hrow().w_full().child(
                                div()
                                    .id("profile-status-bubble")
                                    .flex()
                                    .min_w(px(0.))
                                    .max_w_full()
                                    .when(!text.is_empty(), |d| {
                                        d.tooltip(glass::tooltip(text.clone()))
                                    })
                                    .child(glass::status_bubble(
                                        status_mark,
                                        text,
                                        theme.map(|t| t.top),
                                        rtl,
                                    )),
                            ),
                        ),
                )
            })
            .children(actions);

        // ---- identity (ProfileIdentity, size full)
        let pronouns = if locked {
            None
        } else {
            member
                .as_ref()
                .and_then(|m| m.pronouns.clone())
                .or_else(|| user.as_ref().and_then(|u| u.pronouns.clone()))
                .filter(|x| !x.is_empty())
        };
        let badge_list: Vec<String> = if locked {
            vec![]
        } else {
            user.as_ref().map(badges::badge_ids).unwrap_or_default()
        };
        let name_colours = if locked {
            vec![]
        } else {
            user.as_ref()
                .map(|u| tone::name_colours(u, theme.as_ref(), card_bg))
                .unwrap_or_default()
        };
        let name_colour = name_colours.first().copied().unwrap_or(if theme.is_some() {
            tone::fg_primary()
        } else {
            p.header_primary
        });
        let mut name_group = crate::ui::kit::hrow().gap(px(6.)).min_w(px(0.)).child(
            // their font, colours and effect (`profileNameStyle`); the colour
            // that reads on their theme stays the fill when they chose one
            {
                let mut look = if locked {
                    name_style::NameLook::default()
                } else {
                    name_style::NameLook::of(user.as_ref().and_then(|u| u.style.as_ref()), true)
                };
                // each ink in its shade that reads here (a gradient's kept
                // its raw colours, and some were lost in the theme)
                if !look.inks.is_empty() && !name_colours.is_empty() {
                    look.inks = name_colours.iter().copied().take(look.inks.len()).collect();
                    look.chosen = look.inks.clone();
                }
                // a themed profile is a dark surface in a light app too
                look.plate = theme.is_some();
                let (size, lh) = if card { (18., 24.) } else { (22., 28.) };
                div().min_w(px(0.)).flex().child(
                    name_style::styled_name(
                        name.clone(),
                        look,
                        size,
                        lh,
                        FontWeight::BOLD,
                        name_colour,
                    )
                    .moving(true),
                )
            },
        );
        if official {
            name_group = name_group.child(
                div()
                    .id("official-mark")
                    .tooltip(crate::ui::profile::glass::tooltip(
                        t("Official").into_owned(),
                    ))
                    .child(icons::icon("shield-check", 18., tone::fg_primary())),
            );
        }
        if bot {
            if let Some(u) = &user {
                name_group = name_group.child(sections::bot_label_for(u));
            }
        }
        let name_row = crate::ui::kit::hrow()
            .flex_wrap()
            .items_center()
            // `NameRow`: gap 4px 8px
            .gap_x(px(8.))
            .gap_y(px(4.))
            .min_w(px(0.))
            .child(name_group)
            .when(!badge_list.is_empty(), |d| {
                d.child(
                    crate::ui::kit::hrow()
                        .flex_wrap()
                        .flex_shrink_0()
                        .gap(px(4.))
                        .when(!rtl, |d| d.justify_end())
                        .when(rtl, |d| d.justify_start())
                        .when(!rtl, |d| d.ml_auto())
                        .when(rtl, |d| d.mr_auto())
                        .children(
                            badge_list
                                .iter()
                                .filter_map(|id| badges::mark(id, 20., "profile")),
                        ),
                )
            });
        let server_tag = if locked {
            None
        } else {
            user.as_ref()
                .and_then(|u| u.server_tag.clone())
                .filter(|w| !w.tag.is_empty())
        };
        let handle = user
            .as_ref()
            .map(|u| {
                (
                    u.username.clone(),
                    zrzur_logic::common::user_tag::user_tag(Some(u.discriminator.as_str()), false),
                )
            })
            .unwrap_or_default();
        let copy_text = format!("{}{}", handle.0, handle.1);
        let copied_name = self.copied == Some("username");
        let entity = cx.entity().downgrade();
        let meta = crate::ui::kit::hrow()
            .items_center()
            .min_w(px(0.))
            .gap(px(4.))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(tone::ink2())
            .child(
                h_flex() // ltr-ok: one left-to-right string, name#tag
                    .id("profile-username")
                    .min_w(px(0.))
                    .overflow_hidden()
                    .text_color(tone::fg_primary())
                    .hover(|d| d.underline())
                    .cursor_pointer()
                    .tooltip(glass::tooltip(
                        if copied_name {
                            t("Copied!")
                        } else {
                            t("Copy username")
                        }
                        .into_owned(),
                    ))
                    .on_click(move |_, _, cx| {
                        let text = copy_text.clone();
                        let _ = entity.update(cx, |this, cx| this.copy("username", text, cx));
                    })
                    .child(div().min_w(px(0.)).truncate().child(handle.0))
                    .child(div().text_color(tone::fg_muted()).child(handle.1)),
            )
            .when_some(pronouns, |d, pr| {
                d.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(tone::fg_muted())
                        .child("•"),
                )
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .child(crate::ui::dir_text::auto_one(&pr)),
                )
            })
            // the server tag they wear, on the username's line (`ServerTag`)
            // (lane profile) the same pill as in chat and the member list (hover,
            // focus ring, the server's card), in the profile's own ink, and
            // `marginInlineStart: 6px` on top of the row's 6 px gap
            .when(server_tag.is_some(), |d| {
                d.children(
                    user.as_ref()
                        .and_then(|u| {
                            marks::server_tag_in(&state, tone::fg_primary(), u, "profile")
                        })
                        .map(|tag| {
                            div()
                                .flex_none()
                                .when(rtl, |d| d.mr(px(6.)))
                                .when(!rtl, |d| d.ml(px(6.)))
                                .child(tag)
                        }),
                )
            });
        let identity = v_flex()
            .gap(px(4.))
            .min_w(px(0.))
            .child(name_row)
            .child(meta);

        // ---- body (ProfileBody)
        let mut body = v_flex().gap(px(12.)).min_w(px(0.));
        let mut parts: Vec<gpui::AnyElement> = Vec::new();
        match &self.profile {
            Load::Loading => parts.push(sections::skeleton().into_any_element()),
            Load::Failed => {
                let weak = cx.entity().downgrade();
                parts.push(
                    v_flex()
                        .gap(px(8.))
                        .child(sections::plain(
                            t("Couldn't load this profile.").into_owned(),
                        ))
                        .child(crate::ui::kit::hrow().child(text_button(
                            "profile-retry",
                            Some("arrow-clockwise"),
                            t("Try again").into_owned(),
                            false,
                            move |_, window, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.profile = Load::Loading;
                                    this.load(window, cx);
                                    cx.notify();
                                });
                            },
                        )))
                        .into_any_element(),
                )
            }
            Load::Ready(_) => {}
        }
        if locked {
            parts.push(
                sections::lock_notice(
                    Some(t("This account is private").into_owned()),
                    t("Only their friends see more.").into_owned(),
                )
                .into_any_element(),
            );
        } else if let Some(pr) = &profile {
            // what they are doing right now, above everything else
            if let Some(u) = &user {
                let (st, them, weak) = (state.clone(), uid.clone(), cx.entity().downgrade());
                let on_ask: std::rc::Rc<dyn Fn(&mut Window, &mut App)> =
                    std::rc::Rc::new(move |_, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.asked = Some(activity::Asked::Waiting);
                            cx.notify();
                        });
                        let weak = weak.clone();
                        activity::ask_to_join(&st, &them, cx, move |ok, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.asked = Some(if ok {
                                    activity::Asked::Sent
                                } else {
                                    activity::Asked::Failed
                                });
                                cx.notify();
                            });
                        });
                    });
                if let Some(panel) = activity::render(s, u, is_self, self.asked, on_ask) {
                    parts.push(panel.into_any_element());
                }
            }
            let visible = sections::visible_sections(pr.sections.as_deref());
            for section in &visible {
                match section.as_str() {
                    "about" => {
                        if let Some(doc) = &self.bio {
                            let ctx = super::markdown::Ctx {
                                store: &s.store,
                                server: server.as_deref(),
                                p: &p,
                                key: "profile-bio",
                            };
                            // `ProfileBio`: 13/20 in the second ink, four whole
                            // lines until Show more; how many lines the text
                            // takes is reckoned from its length at this width
                            let per_line = if card { 50 } else { 66 };
                            let lines: usize = pr
                                .content
                                .as_deref()
                                .unwrap_or_default()
                                .lines()
                                .map(|l| l.chars().count().div_ceil(per_line).max(1))
                                .sum();
                            let long = lines > 4;
                            let open = self.bio_open;
                            let weak = cx.entity().downgrade();
                            parts.push(
                                sections::section(Some(t("About me").into_owned()))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .line_height(px(20.))
                                            .text_color(tone::ink2())
                                            .when(long && !open, |d| {
                                                d.max_h(px(80.)).overflow_hidden()
                                            })
                                            .child(super::markdown::render(&ctx, doc)),
                                    )
                                    .when(long, |d| {
                                        d.child(
                                            div()
                                                .min_h(px(24.))
                                                .flex()
                                                .items_center()
                                                .when(rtl, |d| d.justify_end())
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(tone::fg_primary())
                                                // only the words take the click, underlined on hover
                                                .child(
                                                    div()
                                                        .id("profile-bio-more")
                                                        .cursor_pointer()
                                                        .hover(|d| d.underline())
                                                        .on_click(move |_, _, cx| {
                                                            let _ = weak.update(cx, |this, cx| {
                                                                this.bio_open = !this.bio_open;
                                                                cx.notify();
                                                            });
                                                        })
                                                        .child(
                                                            if open {
                                                                t("Show less")
                                                            } else {
                                                                t("Show more")
                                                            }
                                                            .into_owned(),
                                                        ),
                                                ),
                                        )
                                    })
                                    .into_any_element(),
                            );
                        }
                    }
                    "links" => {
                        let weak = cx.entity().downgrade();
                        let fit = chip_row::Fit {
                            room: if card { 328. } else { 428. },
                            open: self.chips_open.0,
                            on_more: std::rc::Rc::new(move |cx: &mut App| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.chips_open.0 = true;
                                    cx.notify();
                                });
                            }),
                        };
                        if let Some(links) = sections::links(&pr.links, window, fit) {
                            parts.push(links.into_any_element());
                        }
                    }
                    "creations" if pr.creator => {
                        let weak = cx.entity().downgrade();
                        let toggle = move |cx: &mut App| {
                            let _ = weak.update(cx, |this, cx| {
                                this.designs.all_creations = !this.designs.all_creations;
                                cx.notify();
                            });
                        };
                        if let Some(part) =
                            designs::creations(&state, s, &self.designs, is_self, cx, toggle)
                        {
                            parts.push(part.into_any_element());
                        }
                    }
                    "wearing" if pr.creator => {
                        let weak = cx.entity().downgrade();
                        let toggle = move |cx: &mut App| {
                            let _ = weak.update(cx, |this, cx| {
                                this.designs.all_wearing = !this.designs.all_wearing;
                                cx.notify();
                            });
                        };
                        if let Some(u) = &user
                            && let Some(part) =
                                designs::wearing(&state, s, u, &self.designs, &p, cx, toggle)
                        {
                            parts.push(part.into_any_element());
                        }
                    }
                    // Interests draw once, where the first of its two sections sits
                    "games" | "connections"
                        if visible
                            .iter()
                            .find(|x| *x == "games" || *x == "connections")
                            == Some(section) =>
                    {
                        let weak = cx.entity().downgrade();
                        let set: interests::Set = std::rc::Rc::new(move |change, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                change(&mut this.interests);
                                cx.notify();
                            });
                        });
                        if let Some(panel) = interests::render(&state, s, pr, &self.interests, set)
                        {
                            parts.push(panel.into_any_element());
                        }
                    }
                    _ => {}
                }
            }
            // (0067) its activity, in the voice room this person is in. Not in
            // the foot: a long profile hides that in the small card
            if bot && self.bot.activity {
                let (st, u) = (state.clone(), uid.clone());
                parts.push(
                    text_button(
                        "play",
                        Some(crate::ui::room_apps::SIGN),
                        crate::ui::room_apps::play().into_owned(),
                        tone::current().is_none(),
                        move |_, window, cx| {
                            close_profile(card, window, cx);
                            crate::ui::room_apps::launch(&st, &u, cx);
                        },
                    )
                    .w_full()
                    .min_h(px(36.))
                    .justify_center()
                    .into_any_element(),
                );
            }
            if bot && let Some(commands) = bot::commands(&self.bot) {
                parts.push(commands.into_any_element());
            }
            if let (Some(sv), Some(m)) = (&server, &member)
                && let Some(roles) = sections::roles(
                    &state,
                    s,
                    sv,
                    m,
                    window,
                    card.then(|| {
                        let weak = cx.entity().downgrade();
                        chip_row::Fit {
                            room: 328.,
                            open: self.chips_open.1,
                            on_more: std::rc::Rc::new(move |cx: &mut App| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.chips_open.1 = true;
                                    cx.notify();
                                });
                            }),
                        }
                    }),
                )
            {
                parts.push(roles.into_any_element());
            }
            if !is_self && let Some(m) = &self.mutual {
                parts.push(sections::mutuals(&state, s, m, &p).into_any_element());
            }
            // the facts about the account go last: what a bot is and who
            // made it, then since when they are here
            if bot {
                if let Some(about) = bot::about(
                    &state,
                    &self.bot,
                    user.as_ref().is_some_and(|u| u.official_bot),
                ) {
                    parts.push(about.into_any_element());
                } else if self.bot.loading {
                    // ProfileBotAbout keeps 96 px while the bot's page loads,
                    // so the owner below does not jump
                    parts.push(div().min_h(px(96.)).into_any_element());
                }
                let owner_id = user
                    .as_ref()
                    .and_then(|u| u.bot.as_ref())
                    .map(|b| b.owner_id.clone());
                if let Some(owner) = bot::owner(&state, s, &self.bot, owner_id.as_deref(), &p) {
                    parts.push(owner.into_any_element());
                }
            }
            if visible.iter().any(|x| x == "member_since") {
                parts.push(
                    sections::joined(s, &uid, server.as_deref(), member.as_ref())
                        .into_any_element(),
                );
            }
        }
        // the full profile adds the note after the sections; the card has
        // none, and none shows while the profile loads (the web's note is
        // part of the loaded card)
        if !is_self && !card && !unknown && !matches!(self.profile, Load::Loading) {
            parts.push(self.note.render().into_any_element());
        }
        // a line between sections, never before the first (`ProfileSection`:
        // 12 px above, `--profile-line`; lane profile: faded at both ends)
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                body = body.child(glass::hairline(tone::border_subtle()));
            }
            body = body.child(part);
        }

        // ---- foot: message box and the user ID
        let copied_id = self.copied == Some("id");
        let entity = cx.entity().downgrade();
        let id_text = uid.clone();
        // a bot where bot DMs are on: one full-width Message button in place
        // of the box (ProfileActions `botDms() && user.bot`)
        let bot_dm = bot
            && !is_self
            && relation != R::Blocked
            && self
                .state
                .read(cx)
                .config
                .as_ref()
                .is_some_and(|c| c.feature("bot_dms"));
        // `Foot`: 12 16 16, the line over it (lane profile: faded)
        let foot = v_flex()
            .flex_shrink_0()
            .gap(px(8.))
            .pt(px(12.))
            .px(px(16.))
            .pb(px(16.))
            // (Maher 2026-12-18) Add bot: full width, in the profile's own
            // colours on a coloured card (the chip made solid, its ink), our
            // accent only on a plain card
            .when(add_bot, |d| {
                let (st, u) = (self.state.clone(), uid.clone());
                d.child(
                    text_button(
                        "add-bot",
                        Some("plus"),
                        t("Add bot").into_owned(),
                        tone::current().is_none(),
                        move |_, window, cx| {
                            crate::ui::modals::bots::open_add_bot(window, cx, &st, &u, None);
                        },
                    )
                    .w_full()
                    .min_h(px(36.))
                    .justify_center(),
                )
            })
            .when(bot_dm, |d| {
                let (st, u) = (self.state.clone(), uid.clone());
                d.child(
                    // beside Add bot the bot's own action is tonal (web)
                    text_button(
                        "bot-dm",
                        Some("chat-circle"),
                        t("Message").into_owned(),
                        !add_bot,
                        move |_, window, cx| {
                            close_profile(card, window, cx);
                            st.update(cx, |s, cx| s.open_dm(&u, cx));
                        },
                    )
                    .w_full()
                    .min_h(px(36.))
                    .justify_center(),
                )
            })
            .when(
                !is_self && !unknown && relation != R::Blocked && !bot_dm,
                |d| {
                    // `MessageBox`: the input and its send button in one 40 px box
                    let empty = self.message.read(cx).value().trim().is_empty() || self.sending;
                    let focused =
                        gpui::Focusable::focus_handle(self.message.read(cx), cx).is_focused(window);
                    d.child(
                        crate::ui::kit::hrow()
                            .h(px(40.))
                            .gap(px(4.))
                            // the input keeps its own 12 px inline padding
                            .pr(px(4.))
                            .rounded(px(10.))
                            .bg(tone::bg_raised())
                            .border_1()
                            .border_color(if focused {
                                super::menus::look::focus()
                            } else {
                                tone::border_subtle()
                            })
                            .child(
                                div().flex_1().min_w(px(0.)).text_size(px(13.)).child(
                                    Input::new(&self.message)
                                        .appearance(false)
                                        .text_color(tone::fg_primary())
                                        .disabled(self.sending),
                                ),
                            )
                            .child({
                                let entity = cx.entity().downgrade();
                                let muted = tok::icon_muted();
                                div()
                                    .id("send")
                                    .group("profile-send")
                                    .relative()
                                    .size(px(32.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(6.))
                                    .when(empty, |d| d.opacity(0.4))
                                    .when(!empty, |d| d.cursor_pointer())
                                    .tooltip(crate::ui::profile::glass::tooltip(
                                        t("Send").into_owned(),
                                    ))
                                    .on_click(move |_, window, cx| {
                                        let _ = entity.update(cx, |this, cx| this.send(window, cx));
                                    })
                                    // `--z-icon-muted`, the accent only under the pointer
                                    .child(icons::icon("paper-plane-tilt", 18., muted))
                                    .when(!empty, |d| {
                                        d.child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .opacity(0.)
                                                .group_hover("profile-send", |s| s.opacity(1.))
                                                .child(icons::icon(
                                                    "paper-plane-tilt",
                                                    18.,
                                                    tone::accent_text(),
                                                )),
                                        )
                                    })
                            }),
                    )
                },
            )
            .when(!card, |d| {
                d.child(
                    crate::ui::kit::hrow()
                        .id("profile-user-id")
                        .flex_wrap()
                        .gap(px(4.))
                        .min_h(px(24.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(tone::fg_muted())
                        .hover(|d| d.text_color(tone::fg_primary()))
                        .tooltip(crate::ui::profile::glass::tooltip(
                            t("Copy user ID").into_owned(),
                        ))
                        .on_click(move |_, _, cx| {
                            let text = id_text.clone();
                            let _ = entity.update(cx, |this, cx| this.copy("id", text, cx));
                        })
                        .child(t("User ID").into_owned())
                        .child(
                            div()
                                .font_family(crate::ui::reading::code_font())
                                .child(uid.clone()),
                        )
                        .child(icons::icon("copy", 12., tone::fg_muted()))
                        .when(copied_id, |d| d.child(t("Copied!").into_owned())),
                )
            });
        // your own card has no foot (Edit profile is in its "..." menu)
        let show_foot = !card || add_bot || (!is_self && !unknown && relation != R::Blocked);

        // `cornerButton`: white on dark glass, readable on any banner
        // (lane profile) round smoked glass, never a square
        let corner_button = glass::corner_button;
        // the card's corner: edit (someone else's server identity you may
        // change), "...", close (`ProfileCornerActions`)
        let mut close = crate::ui::kit::hrow()
            .absolute()
            .top(px(12.))
            .gap(px(8.))
            .when(rtl, |d| d.left(px(12.)))
            .when(!rtl, |d| d.right(px(12.)));
        if card {
            if !is_self
                && let Some(sv) = &server
                && member.is_some()
                && {
                    use crate::ui::menus::perm;
                    use zrzur_core::permissions::Permission as P;
                    (perm::server(s, sv, P::ManageNicknames)
                        || perm::server(s, sv, P::RemoveAvatars))
                        && perm::inferior_to_me(s, sv, &uid)
                }
            {
                let (st, sv, u) = (state.clone(), sv.clone(), uid.clone());
                close = close.child(
                    corner_button(
                        "profile-edit",
                        "pencil-simple",
                        t("Edit profile").into_owned(),
                    )
                    .on_click(move |_, window, cx| {
                        card::close(cx);
                        crate::ui::menus::hooks::open(
                            crate::ui::menus::hooks::Dialog::ServerIdentity {
                                server: sv.clone(),
                                user: u.clone(),
                            },
                            window,
                            cx,
                            &st,
                        );
                    }),
                );
            }
            let (st, u, sv) = (state.clone(), uid.clone(), server.clone());
            close = close.child(
                corner_button("profile-more", "dots-three", t("More").into_owned()).on_click(
                    move |ev, window, cx| {
                        let target = UserMenuTarget {
                            user: u.clone(),
                            server: sv.clone(),
                            from_profile: true,
                            ..Default::default()
                        };
                        crate::ui::menus::look::tint_next(menu_tint);
                        open_user_menu(&st, target, ev.position(), window, cx);
                    },
                ),
            );
        }
        close = close.child(
            corner_button("profile-close", "x", t("Close (Esc)").into_owned())
                .on_click(move |_, window, cx| close_profile(card, window, cx)),
        );
        // a creator's frame round the profile and the effect that plays once
        // over it when it opens
        let frame = looks::frame_url(s, style.as_ref(), moving)
            .map(|url| looks::frame_layer(url, self.frame_clock.clone()));
        let effect = looks::effect_url(
            s,
            style.as_ref(),
            moving && (self.preview.is_none() || self.preview_effect),
        )
        .map(|url| {
            looks::effect_layer(url, if card { 14. } else { 12. }, self.effect_clock.clone())
        });
        let (_, room_top, room_bottom) =
            looks::frame_room(style.as_ref(), if card { 360. } else { 460. });

        let _: Hsla = surface;
        // the placeholders follow a language change while the profile is open
        let message_hint: SharedString = tf("Message @{0}", &[arg(name.clone())]).into();
        let note_hint: SharedString = t("Add a note").into_owned().into();
        if self.hints != (message_hint.clone(), note_hint.clone()) {
            self.hints = (message_hint.clone(), note_hint.clone());
            self.message
                .update(cx, |i, cx| i.set_placeholder(message_hint, window, cx));
            self.note
                .input()
                .update(cx, |i, cx| i.set_placeholder(note_hint, window, cx));
        }
        let viewport_h = window.viewport_size().height;
        // the profile and its frame fit the window (`FramedCard fit`)
        let max_h = if card {
            px(640.).min(viewport_h - px(room_top.max(4.) + room_bottom.max(4.) + 24.))
        } else {
            // `UserProfile` Base: centred, so each side keeps the larger
            // room and 12 px; no frame: 98 px
            let framed = room_top > 0. || room_bottom > 0.;
            let room = if framed {
                2. * room_top.max(room_bottom) + 24.
            } else {
                98.
            };
            px(760.).min(viewport_h - px(room)).max(px(160.))
        };
        let inner = div()
            .relative()
            .when(rtl, |d| d.text_right())
            .w_full()
            .rounded(px(corner))
            .overflow_hidden()
            // (lane profile) the profile's gradient (`background-image`)
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(wash_top, 0.),
                gpui::linear_color_stop(wash_bottom, 1.),
            ))
            .child(
                v_flex()
                    .id("profile-main")
                    .w_full()
                    .max_h(max_h)
                    .overflow_y_scroll()
                    // the web's `& > * { flex-shrink: 0 }`: the column scrolls, its parts never squeeze
                    .child(
                        div()
                            .flex_shrink_0()
                            .relative()
                            .w_full()
                            .child(banner)
                            .child(pic),
                    )
                    .child(edge.flex_shrink_0())
                    .child(
                        v_flex()
                            .flex_shrink_0()
                            .gap(px(12.))
                            .pt(px(4.))
                            .px(px(16.))
                            .pb(px(if card { 16. } else { 12. }))
                            .child(identity)
                            .children(own_row)
                            .child(body),
                    )
                    .when(show_foot, |d| {
                        d.child(
                            div()
                                .px(px(16.))
                                .flex_shrink_0()
                                .child(glass::hairline(tone::border_subtle())),
                        )
                        .child(foot)
                    }),
            )
            // the effect over the content (z-index 1), under the corner (2)
            .when_some(effect, |d, e| d.child(e))
            .child(close)
            .when_some(self.viewer.as_ref(), |d, v| {
                let weak = cx.weak_entity();
                // the full profile is a dialog: the viewer goes above it
                d.child(super::image_viewer::render_over_dialog(
                    v,
                    &self.viewer_focus,
                    &p,
                    window,
                    move |_, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.viewer = None;
                            cx.notify();
                        });
                    },
                ))
            });
        // the card: 360 px on the popover's surface, its border and lift;
        // the frame beside it, never clipped by it
        let out = div()
            .relative()
            .when(card, |d| {
                d.w(px(360.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(super::menus::look::popover_border())
                    .shadow(super::menus::look::shadow())
            })
            .when(!card, |d| d.w_full().track_focus(&self.focus))
            .child(inner)
            .when_some(frame, |d, f| d.child(f));
        tone::set(None);
        out
    }
}

thread_local! {
    /// (perf) the profiles opened this run, and the mutual friends and
    /// servers per (signed-in account, person); the newest 200 of each
    static PROFILES: std::cell::RefCell<Vec<(String, v0::UserProfile)>> = const { std::cell::RefCell::new(Vec::new()) };
    static MUTUALS: std::cell::RefCell<Vec<(String, v0::MutualResponse)>> = const { std::cell::RefCell::new(Vec::new()) };
}

const KEPT: usize = 200;

fn keep<T: Clone>(list: &std::cell::RefCell<Vec<(String, T)>>, key: String, value: &T) {
    let mut list = list.borrow_mut();
    list.retain(|(k, _)| *k != key);
    list.push((key, value.clone()));
    if list.len() > KEPT {
        list.remove(0);
    }
}

pub(crate) fn cached_profile(user: &str) -> Option<v0::UserProfile> {
    PROFILES.with(|l| {
        l.borrow()
            .iter()
            .find(|(k, _)| k == user)
            .map(|(_, v)| v.clone())
    })
}

fn keep_profile(user: &str, profile: &v0::UserProfile) {
    PROFILES.with(|l| keep(l, user.to_owned(), profile));
}

/// The kept profiles of another account go, these come (`warm.rs`)
fn replace_profiles(list: Vec<(String, v0::UserProfile)>) {
    PROFILES.with(|l| *l.borrow_mut() = list);
}

/// The account is being left (`warm::forget`)
fn forget_mutuals() {
    MUTUALS.with(|l| l.borrow_mut().clear());
}

/// The newest `n`, the newest last
fn newest_profiles(n: usize) -> Vec<(String, v0::UserProfile)> {
    PROFILES.with(|l| {
        let l = l.borrow();
        l[l.len().saturating_sub(n)..].to_vec()
    })
}

fn cached_mutual(me: &str, user: &str) -> Option<v0::MutualResponse> {
    let key = format!("{me}\u{0}{user}");
    MUTUALS.with(|l| {
        l.borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
    })
}

fn keep_mutual(me: &str, user: &str, m: &v0::MutualResponse) {
    MUTUALS.with(|l| keep(l, format!("{me}\u{0}{user}"), m));
}
