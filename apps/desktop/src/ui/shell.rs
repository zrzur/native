//! The signed-in layout: rail | sidebar | conversation | members, or the
//! friends page at home (the web's `ClientLayout`).

use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::WindowExt as _;

use super::{chat::ChatView, dock, friends::FriendsView, members, modals, rail, sidebar};
use crate::state::{AppState, Route, SettingsTarget, StateEvent};

pub struct Shell {
    state: Entity<AppState>,
    chat: Entity<ChatView>,
    friends: Entity<FriendsView>,
    home: Entity<super::home::HomeView>,
    discover: Entity<super::discover::DiscoverView>,
    teams: Entity<super::teams::TeamsView>,
    pages: Entity<super::pages::Pages>,
    /// The server rail and the channel list, each a view of its own ([`SidePart`])
    rail: Entity<SidePart>,
    list: Entity<SidePart>,
    /// The chat beside a voice call: the room's linked text channel
    /// (`ChatView::for_channel`), kept while the call page shows that room
    room_chat: Option<(String, Entity<ChatView>)>,
    /// Held while nothing inside has focus, so the shortcuts reach the shell
    focus: gpui::FocusHandle,
}

/// (perf) The server rail or the channel list as a view of its own: a frame
/// that changes neither (the chat scrolls, a dialog slides in, the caret
/// blinks) keeps its last drawing. Together they were almost half the work
/// of every frame. GPUI draws one again when it, or anything it read
/// (`AppState`, the call), was notified, when the window is refreshed, and
/// after a second at the latest; [`Shell`] adds clicks and shortcuts.
struct SidePart {
    state: Entity<AppState>,
    rail: bool,
}

impl Render for SidePart {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.rail {
            rail::render(&self.state, cx).into_any_element()
        } else {
            sidebar::render(&self.state, cx).into_any_element()
        }
    }
}

impl Shell {
    /// The rail or the channel list for this frame: its last drawing if
    /// nothing in it changed. While something is dragged, and on phones
    /// (its width is the screen's), it is drawn every time.
    fn side_part(&self, part: &Entity<SidePart>, width: f32, cx: &gpui::App) -> gpui::AnyElement {
        if cx.has_active_drag() || super::dnd::channels::dragging() || crate::ui::screens::phone() {
            return part.clone().into_any_element();
        }
        gpui::AnyView::from(part.clone())
            .cached(
                gpui::StyleRefinement::default()
                    .flex_none()
                    .w(px(width))
                    .h_full(),
            )
            .into_any_element()
    }

    /// A click or a shortcut may change what the rail and the list show
    /// without telling them: they are drawn again after it.
    fn touch_side(&self, cx: &mut gpui::App) {
        cx.notify(self.rail.entity_id());
        cx.notify(self.list.entity_id());
    }

    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let v = crate::voice::entity(cx);
        cx.observe(&v, |_, _, cx| cx.notify()).detach();
        let chat = cx.new(|cx| ChatView::new(state.clone(), window, cx));
        let friends = cx.new(|cx| FriendsView::new(state.clone(), window, cx));
        let home = cx.new(|cx| super::home::HomeView::new(state.clone(), window, cx));
        let discover = cx.new(|cx| super::discover::DiscoverView::new(state.clone(), window, cx));
        let teams = cx.new(|cx| super::teams::TeamsView::new(state.clone(), window, cx));
        let pages = cx.new(|cx| super::pages::Pages::new(state.clone(), window, cx));
        let rail = cx.new(|_| SidePart {
            state: state.clone(),
            rail: true,
        });
        let list = cx.new(|_| SidePart {
            state: state.clone(),
            rail: false,
        });
        super::pages::support::start_notices(&state, window, cx);
        #[cfg(debug_assertions)]
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &StateEvent, window, cx| {
                if let StateEvent::Dev(d) = ev {
                    this.dev(&d.name, &d.arg, window, cx);
                }
            },
        )
        .detach();
        // (lane voicex) in-app tabs follow the app
        crate::ui::tabs::start(&state, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            state,
            chat,
            friends,
            home,
            discover,
            teams,
            pages,
            rail,
            list,
            room_chat: None,
            focus,
        }
    }

    /// Development commands for dialogs and menus (debug builds):
    /// `modal <name> [args]`, `dlg <cmd> [arg]` (to the dialog opened last),
    /// `profile <user> [server]`, `ack-server <id>`, `ack-channel <id>`,
    /// `close-dialog`.
    #[cfg(debug_assertions)]
    fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let mut it = arg.split_whitespace();
        let first = it.next().unwrap_or_default().to_owned();
        let second = it.next().map(str::to_owned);
        match name {
            "small" => window.defer(cx, move |window, cx| {
                super::voice_mode::set(true, &state, window, cx)
            }),
            // Zrzur Voice as turned on in Settings (a test keeps nothing)
            "tools-voice" => {
                let mut c = crate::desktop::current();
                c.voice_tools = first == "on";
                crate::desktop::keep(&c);
                cx.refresh_windows();
            }
            "modal" => {
                let rest = arg
                    .split_once(' ')
                    .map(|(_, r)| r.trim().to_owned())
                    .unwrap_or_default();
                let mut a = rest
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_owned();
                // "." is the server (or channel) on screen
                if a == "." {
                    let s = state.read(cx);
                    a = match first.as_str() {
                        "leave" | "create-channel" | "event-editor" | "events-window" => {
                            s.current_server().map(str::to_owned)
                        }
                        _ => s.current_channel(),
                    }
                    .unwrap_or_default();
                }
                let b = rest.split_whitespace().nth(1).map(str::to_owned);
                match first.as_str() {
                    "add-server" => {
                        modals::add_server(window, cx, &state);
                    }
                    "join" => {
                        modals::join_server(window, cx, &state);
                    }
                    "invite" => modals::invite_preview(window, cx, &state, &a),
                    "create-invite" => {
                        modals::create_invite(window, cx, &state, &a);
                    }
                    "leave" => {
                        modals::leave_server(window, cx, &state, &a);
                    }
                    "create-channel" => {
                        modals::create_channel(window, cx, &state, &a, b);
                    }
                    "edit-channel" => {
                        modals::edit_channel(window, cx, &state, &a);
                    }
                    "delete-channel" => {
                        modals::delete_channel(window, cx, &state, &a);
                    }
                    "create-group" => {
                        modals::create_group(window, cx, &state);
                    }
                    // lane routes: `modal profile-roles <server> <user>`
                    "profile-roles" => {
                        modals::profile_roles::open_user_profile_roles(
                            window,
                            cx,
                            &state,
                            &a,
                            b.as_deref().unwrap_or_default(),
                        );
                    }
                    // lane dlgmsg: moderation, message, poll, event, bot dialogs
                    other if modals::misc::dev_modal(other, &rest, window, cx, &state) => {}
                    // lane dlgsrv: server, channel, account, switcher, voice dialogs
                    other
                        if modals::dev_open(
                            other,
                            &rest.split_whitespace().collect::<Vec<_>>(),
                            window,
                            cx,
                            &state,
                        ) => {}
                    _ => {}
                }
            }
            "dlg" => {
                let rest = arg
                    .split_once(' ')
                    .map(|(_, r)| r.trim())
                    .unwrap_or_default();
                modals::dev_dialog(&first, rest, window, cx);
            }
            // (lane dmove) `dmove [step|open <group>|agree|return <q>|bot-return <q>]`
            "dmove" => super::discord_move::dev(&state, arg, window, cx),
            "profile" => {
                // (lane screens) `profile me`: the own profile
                // (lane profile) `profile @name` too
                let who = if first == "me" {
                    state
                        .read(cx)
                        .store
                        .me()
                        .map(|u| u.id.clone())
                        .unwrap_or_default()
                } else {
                    super::people::dev_user(&state, &first, cx)
                };
                super::profile::open(window, cx, &state, &who, second)
            }
            // lane profilex: the profile card (`UserCard`) at a fixed spot
            // (lane people) `card me` / `card @username` too
            "card" => {
                let who = super::people::dev_user(&state, &first, cx);
                super::profile::open_card(
                    window,
                    cx,
                    &state,
                    &who,
                    second,
                    gpui::point(gpui::px(320.), gpui::px(90.)),
                )
            }
            "server-card" => super::profile::server_card::open(
                &state,
                &first,
                gpui::point(gpui::px(420.), gpui::px(120.)),
                window,
                cx,
            ),
            #[cfg(debug_assertions)]
            "activity" => {
                let who = super::people::dev_user(&state, &first, cx);
                super::profile::activity::dev(
                    &state,
                    &who,
                    second.as_deref().unwrap_or_default(),
                    cx,
                );
            }
            // lane profilex: one community design on the local stack, and away again
            #[cfg(debug_assertions)]
            "seed-design" => super::profile::dev_seed::seed(
                &state,
                &first,
                second.as_deref().unwrap_or_default(),
                it.next().unwrap_or("Test design"),
                cx,
            ),
            #[cfg(debug_assertions)]
            "unseed-design" => super::profile::dev_seed::unseed(&state, &first, cx),
            // (lane badges) a worn server tag on the local stack: `wear-tag <server> <TAG> [badge] [#colour]`
            #[cfg(debug_assertions)]
            "wear-tag" => super::profile::dev_tag::wear(
                &state,
                &first,
                second.as_deref().unwrap_or_default(),
                it.next().unwrap_or("shield"),
                it.next().unwrap_or("#e0195f"),
                cx,
            ),
            #[cfg(debug_assertions)]
            "unwear-tag" => super::profile::dev_tag::unwear(&state, cx),
            // (lane profile) a test picture for the signed-in account: `dev-avatar <path>|clear`
            #[cfg(debug_assertions)]
            "dev-avatar" => super::profile::dev_avatar::set(&state, &first, cx),
            // (lane sweep) the profile and server cards too, so a sweep of
            // dialogs starts clean
            // `list-scroll top|bottom`: the rail and the list beside it
            "list-scroll" => {
                let to = if first == "top" {
                    gpui::px(0.)
                } else {
                    gpui::px(-100_000.)
                };
                let list = match state.read(cx).current_server() {
                    Some(sv) => super::messages::unread_callout::handle(sv),
                    None => super::scrolling::handle("home-list"),
                };
                for h in [list, super::scrolling::handle("rail")] {
                    h.set_offset(gpui::point(gpui::px(0.), to));
                }
                window.refresh();
            }
            "close-dialog" => {
                window.close_all_dialogs(cx);
                super::profile::close_card(cx);
                super::profile::server_card::close(cx);
            }
            // lane routes: a link clicked in a message
            "open-link" => super::link_open::open_user_link(&first, &first, window, cx),
            // lane routes: `jump <channel> <message>` (ui/jump.rs)
            "jump" => match second.as_deref() {
                Some("old") => super::jump::dev_jump_old(&state, &first, cx),
                m => super::jump::jump_to(&state, &first, m.unwrap_or_default(), cx),
            },
            "home" => state.update(cx, |s, cx| s.navigate(Route::Home, cx)),
            "ack-server" => state.update(cx, |s, cx| s.ack_server(&first, cx)),
            "whereami" => {
                let s = state.read(cx);
                log::warn!("dev whereami: route={:?}", s.route);
            }
            "ack-channel" => state.update(cx, |s, cx| s.ack_channel(&first, cx)),
            _ => {}
        }
    }
}

impl Shell {
    /// The shortcuts the web hears anywhere in the app (`rtc/state.tsx`
    /// global keys, `MentionsPanel`, `ServerList` and `ServerSidebar`
    /// keybinds); the rest go on to the view that owns them.
    fn shortcut(
        &mut self,
        a: &crate::logic::keys::Shortcut,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use zrzur_logic::keybinds::keymap::ShortcutId as K;
        let Some(id) = a.id() else {
            cx.propagate();
            return;
        };
        let state = self.state.clone();
        let in_call = crate::voice::current_channel(cx).is_some();
        let dialog = window.has_active_dialog(cx);
        match id {
            K::OpenQuickSwitcher if !dialog => {
                modals::switcher::open_quick_switcher(window, cx, &state);
            }
            K::OpenShortcuts => {
                state.update(cx, |s, cx| {
                    s.open_settings(SettingsTarget::User("keybinds".into()), cx)
                });
            }
            K::ViewMentions if !dialog => {
                super::inbox::open(window, cx, &state, super::inbox::View::Mentions)
            }
            K::ViewSaved if !dialog => {
                super::inbox::open(window, cx, &state, super::inbox::View::Saved)
            }
            K::ViewReminders if !dialog => {
                super::inbox::open(window, cx, &state, super::inbox::View::Reminders)
            }
            K::LeaveCall if in_call => crate::voice::leave(cx),
            K::ToggleMute if in_call => crate::voice::toggle_mute(&state, cx),
            K::ToggleDeafen if in_call => crate::voice::toggle_deafen(&state, cx),
            K::ToggleSoundboard if in_call => {
                let channel = crate::voice::current_channel(cx).unwrap_or_default();
                let s = state.read(cx);
                let in_server = matches!(
                    s.store.channels.get(&channel),
                    Some(zrzur_core::models::Channel::TextChannel { .. })
                );
                if in_server
                    && zrzur_core::permissions::can(
                        &s.store,
                        &channel,
                        zrzur_core::permissions::Permission::UseSoundboard,
                    )
                {
                    super::voice::soundboard::toggle(&state, cx);
                }
            }
            // ServerList: the server above or below, wrapping; above the first is Home
            K::NavigationServerUp | K::NavigationServerDown => {
                let step: isize = if id == K::NavigationServerUp { -1 } else { 1 };
                let s = state.read(cx);
                let order: Vec<String> = s
                    .store
                    .ordered_servers()
                    .iter()
                    .map(|sv| sv.id.clone())
                    .collect();
                let Some(current) = s.current_server().map(str::to_owned) else {
                    return;
                };
                let Some(at) = order.iter().position(|id| *id == current) else {
                    return;
                };
                let next = at as isize + step;
                if next == -1 {
                    state.update(cx, |s, cx| s.navigate(Route::Home, cx));
                } else if let Some(id) = order.get(next as usize % order.len()).cloned() {
                    state.update(cx, |s, cx| s.open_server(&id, cx));
                }
            }
            // ServerSidebar: the channel above or below, or the nearest unread one
            K::NavigationChannelUp
            | K::NavigationChannelDown
            | K::NavigationUnreadUp
            | K::NavigationUnreadDown => {
                let s = state.read(cx);
                let (Some(server), Some(current)) =
                    (s.current_server().map(str::to_owned), s.current_channel())
                else {
                    return;
                };
                let list = sidebar::visible_channels(s, &server);
                if list.is_empty() {
                    return;
                }
                let n = list.len() as isize;
                let at = list
                    .iter()
                    .position(|c| *c == current)
                    .map(|i| i as isize)
                    .unwrap_or(-1);
                let step: isize = if matches!(id, K::NavigationChannelUp | K::NavigationUnreadUp) {
                    -1
                } else {
                    1
                };
                let target = if matches!(id, K::NavigationChannelUp | K::NavigationChannelDown) {
                    Some((at + step).rem_euclid(n) as usize)
                } else {
                    (1..=n)
                        .map(|k| (at + step * k).rem_euclid(n) as usize)
                        .find(|i| s.store.is_unread(&list[*i]))
                };
                if let Some(i) = target {
                    let channel = list[i].clone();
                    state.update(cx, |s, cx| {
                        s.navigate(Route::Channel { server, channel }, cx)
                    });
                }
            }
            K::ChatMarkServerAsRead => {
                if let Some(server) = state.read(cx).current_server().map(str::to_owned) {
                    state.update(cx, |s, cx| s.ack_server(&server, cx));
                }
            }
            // (lane parity) Composition.tsx and SearchBox.tsx: Ctrl+E, Ctrl+Shift+U,
            // Ctrl+Shift+8 and Ctrl+F for the conversation on screen
            K::OpenEmojiPicker | K::UploadFile | K::CreatePoll | K::SearchChannel if !dialog => {
                let in_chat = matches!(
                    state.read(cx).route,
                    Route::Channel { .. } | Route::Conversation(_)
                );
                if !in_chat
                    || !self
                        .chat
                        .update(cx, |c, cx| c.parity_shortcut(id, window, cx))
                {
                    cx.propagate();
                }
            }
            K::OpenEvents if !dialog => {
                if !crate::parity::shortcuts::open_events(&state, cx) {
                    cx.propagate();
                }
            }
            // (0058 tabs) Alt+Shift+T, W, arrows, P, \, O, X, Z, D: the tab shortcuts
            K::TabNew
            | K::TabClose
            | K::TabNext
            | K::TabPrevious
            | K::TabPin
            | K::TabSplit
            | K::TabSplitFocus
            | K::TabSwap
            | K::TabReopen
            | K::TabDuplicate => {
                if !super::tabs::shortcut(id, window, cx) {
                    cx.propagate();
                }
            }
            K::ToggleStreamer => crate::parity::shortcuts::toggle_streamer(cx),
            K::SaveClip if in_call => crate::parity::shortcuts::save_clip(window, cx),
            _ => cx.propagate(),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // (lane buttons) the soundboard above the voice card hides under a dialog
        crate::ui::voice::soundboard::note_dialog(window.has_active_dialog(cx));
        // what you play, over the whole screen: only it, and who calls you
        #[cfg(windows)]
        if let Some(game) = crate::ui::activity::full::layer(&self.state, window, cx) {
            let ringing = crate::ui::voice::ringing::render(&self.state, window, cx);
            return div()
                .relative()
                .size_full()
                .child(game)
                .children(ringing)
                .into_any_element();
        }
        let route = self.state.read(cx).route.clone();
        let route_now = route.clone();
        // (lane screens) the web's phone / tablet / desktop layouts, read once
        // per frame; a phone shows the page or the menu (ui/screens)
        crate::ui::screens::set_window(window);
        crate::ui::screen_parts::set_window(window, cx);
        let phone = crate::ui::screens::phone();
        // (lane tall) Text size in the parts: the tall layout reads from afar
        {
            let want = self.state.read(cx).text_size * crate::ui::screen_parts::text_factor();
            if (f32::from(gpui_component::Theme::global(cx).font_size) - want).abs() > 0.05 {
                gpui_component::Theme::global_mut(cx).font_size = px(want);
                gpui_component::Theme::sync_base(cx);
                window.refresh();
            }
        }
        {
            let s = self.state.read(cx);
            let server = s.current_server().unwrap_or("home").to_owned();
            crate::ui::screens::follow_place(&server, &crate::ui::tabs::route_path(&route_now));
        }
        let menu = crate::ui::screens::menu_shown(matches!(route_now, Route::Home));
        let list_shown = phone || crate::ui::screens::sidebar_shown();
        // "View server as role" ends on leaving that server (the web's
        // stopViewingAs on navigation)
        if let Some(v) = crate::ui::settings::server::layout::view_as() {
            if self.state.read(cx).current_server() != Some(v.server_id.as_str()) {
                crate::ui::settings::server::layout::clear_view_as();
            }
        }
        // a voice room's chat is kept only while it is open on screen
        let mut room_chat_shown = false;
        let main = match route {
            Route::Friends => self.friends.clone().into_any_element(),
            Route::Home => self.home.clone().into_any_element(),
            Route::Discover => self.discover.clone().into_any_element(),
            Route::Teams => self.teams.clone().into_any_element(),
            // (lane pagesx) `ServerHome`: the lobby, the first channel, or the empty state
            Route::Server(id) => {
                super::pages::server_home::render(&self.state, &id, window, cx).into_any_element()
            }
            Route::Channel { channel, .. }
                if super::voice_channel::is_voice(self.state.read(cx), &channel) =>
            {
                room_chat_shown = super::voice_channel::chat_open();
                let chat = super::voice_channel::chat_open().then(|| {
                    let linked =
                        super::voice_channel::room_chat_of(self.state.read(cx), &channel).0;
                    if self.room_chat.as_ref().is_none_or(|(c, _)| c != &linked) {
                        let st = self.state.clone();
                        let ch = linked.clone();
                        self.room_chat =
                            Some((linked, cx.new(|cx| ChatView::room_chat(st, ch, window, cx))));
                    }
                    self.room_chat
                        .as_ref()
                        .map(|(_, v)| v.clone().into_any_element())
                        .unwrap_or_else(|| self.chat.clone().into_any_element())
                });
                super::voice_channel::render(&self.state, &channel, chat, window, cx)
            }
            r if super::pages::owns(&r) => self.pages.clone().into_any_element(),
            _ => self.chat.clone().into_any_element(),
        };
        if !room_chat_shown {
            self.room_chat = None;
        }
        // Interface.tsx: a new server rises the page and the channel list in
        // ("servers"), a new channel fades the page in ("channels")
        let (page_motion, bar_motion) = {
            let s = self.state.read(cx);
            let server = s.current_server().unwrap_or("home").to_owned();
            let channel = match &route_now {
                Route::Channel { channel, .. } => channel.clone(),
                other => format!("{other:?}"),
            };
            crate::ui::kit::presence::place(&server, &channel)
        };
        let main = match page_motion {
            Some((round, area)) => crate::ui::kit::motion::enter(
                div().size_full().child(main),
                ("route-page-motion", round as usize),
                area,
                cx,
            ),
            None => main,
        };
        let members = members::render(&self.state, cx);
        // ServerSidebar.tsx: a server's first visit asks the role questions once
        if let Some(server) = self.state.read(cx).current_server().map(str::to_owned) {
            let st = self.state.clone();
            window.defer(cx, move |window, cx| {
                crate::ui::modals::switcher::maybe_ask_interests(window, cx, &st, &server);
            });
        }
        let rtl = super::is_rtl();
        // MainBar (the web's Sidebar.tsx): the rail and the channel list,
        // with the account card floating over both, 8 px from their edges
        // (Maher 2026-12-18) the video tab is the video alone: no channel
        // or conversation list beside it
        let full_page = matches!(
            route_now,
            Route::Discover
                | Route::Designs { .. }
                | Route::Developers { .. }
                | Route::Badges
                | Route::Video { .. }
        );
        let main_bar = div()
            .relative()
            .flex()
            .flex_none()
            // (lane screens) phones: the menu is the whole screen
            .when(phone, |d| d.flex_1().min_w_0())
            .h_full()
            .when(rtl, |d| d.flex_row_reverse())
            .child(self.side_part(&self.rail, crate::theme::sizes::RAIL, cx))
            // full pages (Discover, Designs, the Developer Portal) bring their
            // own menu: no channel list, and the card shrinks to the picture
            // (lane voicex) Screen layout: a part shows the channel list instead
            // (lane screens) or the header's toggle folded it away
            .when(
                !full_page && list_shown && !crate::ui::screen_parts::list_in_parts(),
                |d| match bar_motion {
                    Some(round) => d.child(crate::ui::kit::motion::enter(
                        div()
                            .flex_none()
                            .when(phone, |d| d.flex_1().flex())
                            .h_full()
                            .child(self.side_part(&self.list, crate::theme::sizes::SIDEBAR, cx)),
                        ("route-bar-motion", round as usize),
                        crate::ui::kit::motion::MotionArea::Servers,
                        cx,
                    )),
                    None => d.child(self.side_part(&self.list, crate::theme::sizes::SIDEBAR, cx)),
                },
            )
            // (lane voicex) Screen layout's channel-list part: no list beside
            // the rail for the card to sit over (Sidebar.tsx `compact`)
            .child(
                if full_page || !list_shown || crate::ui::screen_parts::list_in_parts() {
                    rail::dock_small();
                    // on the frame's own colour: a server or Discover under it in a
                    // low window does not look out beside the picture
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .py(px(dock::GAP))
                        .bg(crate::ui::frame::tok::bg_frame())
                        .child(dock::render_compact(&self.state, cx))
                } else {
                    // under the card the lists do not look out again, in a window
                    // too low for them
                    let under = div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(dock::GAP + 24.))
                        .flex()
                        .when(rtl, |d| d.flex_row_reverse())
                        .child(
                            div()
                                .flex_none()
                                .w(px(crate::theme::sizes::RAIL))
                                .h_full()
                                .bg(crate::ui::frame::tok::bg_frame()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .bg(crate::ui::frame::tok::bg_sidebar())
                                .border_l_1()
                                .border_r_1()
                                .border_color(crate::ui::frame::tok::border_subtle()),
                        );
                    let card = div()
                        .absolute()
                        .left(px(dock::GAP))
                        .right(px(dock::GAP))
                        .bottom(px(dock::GAP))
                        .child(dock::render(&self.state, cx))
                        // the lists under it end above it, as tall as it is now
                        .child(rail::dock_probe());
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h_0()
                        .child(under)
                        .child(card)
                },
            );
        // the quieter notice (web snackbar) over the bottom centre of the main area
        // the call's card, unless its own page is on screen
        // (fixL) or a part / split view's side shows the call already
        let on_call_page = matches!(&route_now, Route::Channel { channel, .. } | Route::Conversation(channel) if crate::voice::current_channel(cx).as_deref() == Some(channel.as_str()))
            || crate::ui::voice::float::call_shown_elsewhere(&route_now, cx);
        let float = crate::ui::voice::float::render(&self.state, on_call_page, window, cx);
        // (0072) the activity of a chat, while another place is open
        let playing =
            crate::ui::activity::chat::card(&self.state, &route_now, float.is_some(), window, cx);
        // (lane voicex) Screen layout's parts on a tall window, else split view's side
        crate::ui::screen_parts::set_window(window, cx);
        crate::ui::tabs::set_wide(window.viewport_size().width >= px(crate::ui::tabs::WIDE));
        // the call's card lives in the page's top-end corner (as on the web),
        // never over the sidebar, nor over split view's side or another part
        let main = div()
            .relative()
            .size_full()
            .min_w_0()
            .child(main)
            .child(crate::ui::voice::float::area_probe())
            .children(float)
            .children(playing)
            .into_any_element();
        let main = if crate::ui::screen_parts::framed(&route_now) {
            crate::ui::screen_parts::render(&self.state, main, window, cx)
        } else {
            crate::ui::tabs::side::beside(&self.state, main, window, cx)
        };
        // (lane detailA) the channel list folded away: the page takes the
        // list's rounded top-start corner and its hairline, as the list had
        // (the video tab, no list beside it, takes the same corner)
        // (lane tall) the tall layout brings its own frame: no rail beside it
        let tall = crate::ui::screen_parts::framed(&route_now);
        let folded = !phone
            && !tall
            && (matches!(route_now, Route::Video { .. })
                || (!full_page && !(list_shown && !crate::ui::screen_parts::list_in_parts())));
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(folded, |d| d.overflow_hidden())
            .child(main)
            .when(folded, |d| {
                d.children(crate::ui::kit::shape::top_start_corner(
                    10.,
                    0.,
                    super::frame::tok::bg_frame(),
                    super::frame::tok::border_subtle(),
                    rtl,
                ))
            })
            .children(super::pages::support::notice_offer(cx).map(|n| {
                div()
                    .absolute()
                    .bottom(px(16.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(n)
            }));
        // (lane detailA) the line between the rail and the page stays when
        // the channel list is folded away or a full page has none: one
        // straight 1 px divider down the whole height, at every width
        let list_beside = !full_page && list_shown && !crate::ui::screen_parts::list_in_parts();
        let divider = (!phone && !tall && !list_beside && !folded).then(|| {
            div()
                .flex_none()
                .w(px(1.))
                .h_full()
                .bg(super::frame::tok::border_subtle())
        });
        let ringing = crate::ui::voice::ringing::render(&self.state, window, cx);
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::shortcut))
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.touch_side(cx)))
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| this.touch_side(cx)))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let m = &ev.keystroke.modifiers;
                if m.control || m.alt || m.platform || ev.keystroke.key == "escape" {
                    this.touch_side(cx);
                }
            }))
            // (lane parity) the mouse's back and forward buttons
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _, _, cx| crate::parity::history::back(&this.state, cx)),
            )
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _, _, cx| crate::parity::history::forward(&this.state, cx)),
            )
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, window, cx| {
                // (lane voicex) Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+1…9 while tabs are on
                if crate::ui::tabs::on_key(ev, window, cx) {
                    cx.stop_propagation();
                    return;
                }
                #[cfg(windows)]
                if crate::ui::activity::full::on_key(ev, cx) {
                    cx.stop_propagation();
                    return;
                }
                // (lane tall) Ctrl+Shift+Y: wide to tall or back on this screen
                if crate::ui::screen_parts::is_toggle_key(&ev.keystroke) {
                    crate::ui::screen_parts::toggle(cx);
                    cx.stop_propagation();
                    return;
                }
                if ev.keystroke.key == "escape"
                    && !window.has_active_dialog(cx)
                    && (crate::ui::screen_parts::tower::close_list(cx)
                        || crate::ui::screen_parts::arrange::escape(cx))
                {
                    cx.stop_propagation();
                    return;
                }
                if ev.keystroke.key == "escape" && crate::ui::voice::room::on_escape(cx) {
                    cx.stop_propagation();
                }
            }))
            .child(
                crate::ui::kit::hrow()
                    .size_full()
                    .bg(super::frame::tok::bg_frame())
                    // (lane screens) phones: the menu or the page, not both
                    .when((!phone || menu) && !tall, |d| d.child(main_bar))
                    .children(divider)
                    .when(!phone || !menu, |d| d.child(main))
                    .when(!phone, |d| d.children(members)),
            )
            // drawn last: on top of everything
            .children(ringing)
            .into_any_element()
    }
}
