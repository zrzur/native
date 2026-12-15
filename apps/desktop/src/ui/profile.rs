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

mod activity;
mod badges;
mod bot;
mod designs;
mod interests;
mod sections;
mod tone;

use std::cell::RefCell;
use std::collections::HashSet;

use gpui::{
    App, AppContext, ClickEvent, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton, ObjectFit,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_component::{WindowExt as _, h_flex, v_flex};
use zrzur_core::models::{self as v0, RelationshipStatus as R};
use zrzur_i18n::t;

use super::avatar::{avatar, file_url, presence_of, user_avatar};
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
pub fn open(window: &mut Window, cx: &mut App, state: &Entity<AppState>, user: &str, server: Option<String>) {
    crate::ui::menus::close(cx);
    let view = cx.new(|cx| ProfileView::new(state.clone(), user.to_owned(), server, window, cx));
    window.open_dialog(cx, move |dialog, _, _| dialog.w(px(460.)).centered().p_0().close_button(false).child(view.clone()));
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
    _subs: Vec<Subscription>,
}

impl Drop for ProfileView {
    fn drop(&mut self) {
        let u = self.user.clone();
        OPEN.with(|o| o.borrow_mut().remove(&u));
    }
}

impl ProfileView {
    fn new(state: Entity<AppState>, user: String, server: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        OPEN.with(|o| o.borrow_mut().insert(user.clone()));
        let name = state.read(cx).store.user(&user).map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone())).unwrap_or_default();
        let message = cx.new(|cx| InputState::new(window, cx).placeholder(tf("Message @{0}", &[arg(name)])));
        let note_input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 6).placeholder(t("Add a note").into_owned()));
        let mut subs = vec![cx.observe(&state, |_, _, cx| cx.notify())];
        subs.push(cx.subscribe_in(&message, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = ev {
                this.send(window, cx);
            }
        }));
        subs.push(cx.subscribe_in(&note_input, window, |this: &mut Self, input, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                let text = input.read(cx).value().to_string();
                this.note.write(&this.state, &this.user, text, cx);
            }
            InputEvent::Blur => this.note.flush(&this.state, &this.user, cx),
            _ => {}
        }));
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
            hints: Default::default(),
            asked: None,
            interests: Default::default(),
            bot: Default::default(),
            designs: Default::default(),
            _subs: subs,
        };
        this.load(window, cx);
        this
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        let user = self.user.clone();
        let (me, known, bot) = {
            let s = state.read(cx);
            (
                s.store.me.clone().unwrap_or_default(),
                s.store.users.contains_key(&user),
                s.store.user(&user).is_some_and(|u| u.bot.is_some()),
            )
        };
        if !known {
            let u = user.clone();
            super::modals::call(&state, window, cx, move |api| async move { api.user(&u).await }, |this: &mut Self, r, _, cx| {
                if let Ok(user) = r {
                    this.state.update(cx, |s, cx| {
                        s.store.upsert_user(user);
                        cx.notify();
                    });
                }
            });
        }
        if let Some(sv) = self.server.clone()
            && state.read(cx).store.member(&sv, &user).is_none()
        {
            let u = user.clone();
            super::modals::call(&state, window, cx, move |api| async move { api.member(&sv, &u).await }, |this: &mut Self, r, _, cx| {
                match r {
                    Ok(member) => this.state.update(cx, |s, cx| {
                        s.store.members.insert((member.id.server.clone(), member.id.user.clone()), member);
                        cx.notify();
                    }),
                    // not a member (any more): the profile without the server
                    Err(_) => this.server = None,
                }
            });
        }
        let u = user.clone();
        super::modals::call(&state, window, cx, move |api| async move { api.profile(&u).await }, |this: &mut Self, r, window, cx| {
            match r {
                Ok(profile) => {
                    if profile.creator
                        && let Some(user) = this.state.read(cx).store.user(&this.user).cloned()
                    {
                        let state = this.state.clone();
                        designs::load(&state, &user, window, cx, |v: &mut Self| &mut v.designs);
                    }
                    this.bio = profile.content.as_deref().filter(|c| !c.trim().is_empty()).map(zrzur_markdown::parse);
                    this.profile = Load::Ready(profile);
                }
                Err(_) => this.profile = Load::Failed,
            }
            cx.notify();
        });
        if bot {
            bot::load(&state, &user, self.server.as_deref(), window, cx, |v: &mut Self| &mut v.bot);
        }
        if me != user && !bot {
            let u = user.clone();
            super::modals::call(&state, window, cx, move |api| async move { api.mutual(&u).await }, |this: &mut Self, r, _, cx| {
                if let Ok(m) = r {
                    this.mutual = Some(m);
                    cx.notify();
                }
            });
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
        let Some(api) = self.state.read(cx).api.clone() else { return };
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
                        window.close_dialog(cx);
                    }
                    Ok(Err(e)) => state.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx)),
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
        let Some(url) = file_url(self.state.read(cx), file) else { return };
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
            menu: Some(crate::ui::menus::message::MenuFile::Attachment(file.clone())),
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
            cx.background_executor().timer(std::time::Duration::from_millis(1500)).await;
            let _ = this.update(cx, |this, cx| {
                if this.copied == Some(what) {
                    this.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

/// Small square buttons on the banner's edge (`edgeButton`) and the filled
/// or tonal text buttons (`Button size="sm" shape="square"`).
fn edge_button(id: &'static str, icon: &'static str, tip: String, on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> gpui::Stateful<gpui::Div> {
    let colour = tone::fg_secondary();
    div()
        .id(id)
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .border_1()
        .border_color(tone::border_subtle())
        .bg(tone::bg_raised())
        .cursor_pointer()
        .hover(|d| d.bg(tone::nav_hover()))
        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
        .on_click(on)
        .child(icons::icon(icon, 18., colour))
}

fn text_button(id: &'static str, icon: Option<&'static str>, label: String, filled: bool, on: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> gpui::Stateful<gpui::Div> {
    let (bg, hover, fg) = if filled {
        (tok::accent(), super::frame::mix(tok::accent(), gpui::white(), 0.9), gpui::white())
    } else {
        (tone::bg_raised(), tone::nav_hover(), tone::fg_primary())
    };
    h_flex()
        .id(id)
        .h(px(32.))
        .px(px(12.))
        .gap(px(6.))
        .rounded(px(8.))
        .bg(bg)
        .hover(move |d| d.bg(hover))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .on_click(on)
        .when_some(icon, |d, i| d.child(icons::icon(i, 16., fg)))
        .child(label)
}

impl Render for ProfileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let state = self.state.clone();
        let s = state.read(cx);
        let uid = self.user.clone();
        let server = self.server.clone().filter(|sv| s.store.member(sv, &uid).is_some());
        let user = s.store.user(&uid).cloned();
        let me_id = s.store.me.clone().unwrap_or_default();
        let is_self = uid == me_id;
        let relation = user.as_ref().map(|u| u.relationship.clone()).unwrap_or(R::None);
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
        let theme = if locked { None } else { user.as_ref().and_then(tone::of) };
        tone::set(theme);
        let member = server.as_ref().and_then(|sv| s.store.member(sv, &uid)).cloned();
        let name = s.store.display_name(&uid, server.as_deref());
        let surface = p.boxed;

        // ---- banner (ProfileBanner, size full)
        let banner_h = 152.;
        let ring = 92.;
        let inset = 16.;
        let banner_url = if locked { None } else { profile.as_ref().and_then(|pr| pr.background.as_ref()).and_then(|f| file_url(s, f)) };
        let banner = {
            let base = div().id("profile-banner").w_full().h(px(banner_h)).overflow_hidden();
            let base = match &banner_url {
                Some(url) => base.child(img(SharedString::from(url.clone())).w_full().h(px(banner_h)).object_fit(ObjectFit::Cover)),
                // a themed profile's banner is a faint band over its gradient
                None if theme.is_some() => base.bg(gpui::white().opacity(0.04)),
                None => base.bg(gpui::linear_gradient(
                    135.,
                    gpui::linear_color_stop(tok::bg_raised(), 0.),
                    gpui::linear_color_stop(tok::bg_frame(), 1.),
                )),
            };
            let file = if locked { None } else { profile.as_ref().and_then(|pr| pr.background.clone()) };
            let entity = cx.entity().downgrade();
            base.when_some(file, |d, file| {
                d.cursor_pointer().on_click(move |_, window, cx| {
                    let _ = entity.update(cx, |this, cx| this.view(&file, window, cx));
                })
            })
        };
        let no_dot = official || locked;
        let avatar_url = user_avatar(s, &uid, server.as_deref());
        let avatar_file = user.as_ref().and_then(|u| u.avatar.clone());
        // `communityFileUrl`: the moving original of a `c:<id>` decoration
        let decoration = if locked {
            None
        } else {
            user.as_ref()
                .and_then(|u| u.style.as_ref())
                .filter(|st| st.decoration.as_deref().is_some_and(|d| d.starts_with("c:")))
                .and_then(|st| st.decoration_file.clone())
                .filter(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .and_then(|f| s.config.as_ref()?.files_url().map(|base| format!("{}/decorations/{f}/original", base.trim_end_matches('/'))))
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
            .bg(theme.map_or(surface, |t| t.top))
            .flex()
            .items_center()
            .justify_center()
            .when_some(avatar_file, |d, file| {
                d.cursor_pointer().on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = entity.update(cx, |this, cx| this.view(&file, window, cx));
                })
            })
            .child(avatar(avatar_url, 84., &p, (!no_dot).then(|| presence_of(&p, user.as_ref()))))
            // AvatarDecoration: a creator's picture, 1.5x the avatar, centred on it
            .when_some(decoration, |d, url| {
                let size = 84. * 1.5;
                d.child(
                    img(SharedString::from(url))
                        .absolute()
                        .top(px((ring - size) / 2.))
                        .left(px((ring - size) / 2.))
                        .size(px(size))
                        .object_fit(ObjectFit::Contain),
                )
            });

        // ---- edge: status bubble and actions
        let status = if locked { None } else { user.as_ref().and_then(|u| u.status.as_ref()).and_then(|st| st.text.clone()).filter(|t| !t.trim().is_empty()) };
        let mut actions = h_flex().gap(px(8.)).flex_wrap().when(rtl, |d| d.flex_row_reverse());
        if is_self {
            let (st, sv) = (state.clone(), server.clone());
            actions = actions.child(text_button("edit-profile", Some("pencil-simple"), t("Edit profile").into_owned(), false, move |_, window, cx| {
                window.close_dialog(cx);
                match &sv {
                    Some(sv) => crate::ui::menus::hooks::open(
                        crate::ui::menus::hooks::Dialog::ServerIdentity { server: sv.clone(), user: st.read(cx).store.me.clone().unwrap_or_default() },
                        window,
                        cx,
                        &st,
                    ),
                    None => st.update(cx, |s, cx| s.open_settings(SettingsTarget::User("profile".into()), cx)),
                }
            }));
        } else {
            let public_bot = bot::is_public(&self.bot);
            if public_bot {
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button("add-bot", Some("plus"), t("Add bot").into_owned(), false, move |_, window, cx| {
                    crate::ui::modals::bots::open_add_bot(window, cx, &st, &u, None);
                }));
            }
            if relation != R::Blocked {
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button("message", Some("chat-circle"), t("Message").into_owned(), !public_bot, move |_, window, cx| {
                    window.close_dialog(cx);
                    st.update(cx, |s, cx| s.open_dm(&u, cx));
                }));
            }
            if relation == R::Incoming {
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button("accept", Some("check"), t("Accept request").into_owned(), false, move |_, _, cx| {
                    st.update(cx, |s, cx| s.relation(Relation::Accept, &u, cx))
                }));
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button("ignore", None, t("Ignore").into_owned(), false, move |_, _, cx| {
                    st.update(cx, |s, cx| s.relation(Relation::Remove, &u, cx))
                }));
            }
            if relation == R::Outgoing {
                let (st, u) = (state.clone(), uid.clone());
                actions = actions.child(text_button("cancel", None, t("Cancel request").into_owned(), false, move |_, _, cx| {
                    st.update(cx, |s, cx| s.relation(Relation::Remove, &u, cx))
                }));
            }
            if relation == R::None && !bot {
                let (st, tag) = (state.clone(), user.as_ref().map(|u| format!("{}#{}", u.username, u.discriminator)).unwrap_or_default());
                actions = actions.child(edge_button("add-friend", "user-plus", t("Add friend").into_owned(), move |_, _, cx| {
                    st.update(cx, |s, cx| s.relation(Relation::Request, &tag, cx))
                }));
            }
            let (st, u, sv) = (state.clone(), uid.clone(), server.clone());
            actions = actions.child(edge_button("more", "dots-three", t("More").into_owned(), move |ev, window, cx| {
                let target = UserMenuTarget { user: u.clone(), server: sv.clone(), from_profile: true, ..Default::default() };
                open_user_menu(&st, target, ev.position(), window, cx);
            }));
        }
        let edge = h_flex()
            .w_full()
            .items_start()
            .gap(px(8.))
            .pt(px(8.))
            .min_h(px(ring / 2. + 8.))
            .when(!rtl, |d| d.pl(px(inset + ring + 8.)).pr(px(inset)))
            .when(rtl, |d| d.pr(px(inset + ring + 8.)).pl(px(inset)).flex_row_reverse())
            .child(div().flex_1().min_w(px(0.)).when_some(status, |d, text| {
                d.child(
                    div()
                        .mt(px(-24.))
                        .max_w_full()
                        .py(px(4.))
                        .px(px(12.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(gpui::white().opacity(0.18))
                        .bg(gpui::black().opacity(0.42))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(gpui::white())
                        .truncate()
                        .child(text),
                )
            }))
            .child(actions);

        // ---- identity (ProfileIdentity, size full)
        let pronouns = if locked {
            None
        } else {
            member.as_ref().and_then(|m| m.pronouns.clone()).or_else(|| user.as_ref().and_then(|u| u.pronouns.clone())).filter(|x| !x.is_empty())
        };
        let badge_list: Vec<String> = if locked { vec![] } else { user.as_ref().map(badges::badge_ids).unwrap_or_default() };
        let name_colour = if locked {
            None
        } else {
            user.as_ref().and_then(|u| tone::name_colour(u, theme.as_ref()))
        }
        .unwrap_or(if theme.is_some() { tone::fg_primary() } else { p.header_primary });
        let mut name_group = h_flex().gap(px(6.)).min_w(px(0.)).when(rtl, |d| d.flex_row_reverse()).child(
            div().min_w(px(0.)).truncate().text_size(px(22.)).line_height(px(28.)).font_weight(FontWeight::BOLD).text_color(name_colour).child(name.clone()),
        );
        if official {
            name_group = name_group.child(
                div()
                    .id("official-mark")
                    .tooltip(|window, cx| gpui_component::tooltip::Tooltip::new(t("Official").into_owned()).build(window, cx))
                    .child(icons::icon("shield-check", 18., tone::fg_primary())),
            );
        }
        if bot {
            if let Some(u) = &user {
                name_group = name_group.child(sections::bot_label_for(u));
            }
        }
        let name_row = h_flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.))
            .when(rtl, |d| d.flex_row_reverse())
            .child(name_group)
            .when(!badge_list.is_empty(), |d| {
                d.child(
                    h_flex()
                        .flex_wrap()
                        .gap(px(4.))
                        .when(!rtl, |d| d.ml_auto())
                        .when(rtl, |d| d.mr_auto())
                        .children(badge_list.iter().filter_map(|id| badges::mark(id, 22., "profile"))),
                )
            });
        let server_tag = if locked { None } else { user.as_ref().and_then(|u| u.server_tag.clone()).filter(|w| !w.tag.is_empty()) };
        let handle = user.as_ref().map(|u| (u.username.clone(), format!("#{}", u.discriminator))).unwrap_or_default();
        let copy_text = format!("{}{}", handle.0, handle.1);
        let copied_name = self.copied == Some("username");
        let entity = cx.entity().downgrade();
        let meta = h_flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(tone::fg_secondary())
            .when(rtl, |d| d.flex_row_reverse())
            .child(
                h_flex()
                    .id("profile-username")
                    .cursor_pointer()
                    .tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(if copied_name { t("Copied!") } else { t("Copy username") }.into_owned()).build(window, cx)
                    })
                    .on_click(move |_, _, cx| {
                        let text = copy_text.clone();
                        let _ = entity.update(cx, |this, cx| this.copy("username", text, cx));
                    })
                    .child(handle.0)
                    .child(div().text_color(tone::fg_muted()).child(handle.1)),
            )
            .when_some(pronouns, |d, pr| d.child("•").child(div().truncate().child(pr)))
            // the server tag they wear, on the username's line (`ServerTag`)
            .when_some(server_tag, |d, worn| {
                let look = crate::ui::settings::server::server_tag::Look { tag: worn.tag.clone(), badge: worn.badge.clone(), colour: worn.colour.clone() };
                let label = tf("Server tag {0}", &[arg(worn.tag.clone())]);
                let (st, sid) = (state.clone(), worn.server.clone());
                let member_of = s.store.servers.contains_key(&worn.server);
                d.child(
                    div()
                        .id("profile-server-tag")
                        .tooltip(move |window, cx| gpui_component::tooltip::Tooltip::new(label.clone()).build(window, cx))
                        // the web's card about the server: here a server you are in opens
                        .when(member_of, |d| {
                            d.cursor_pointer().on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                st.update(cx, |s, cx| s.open_server(&sid, cx));
                            })
                        })
                        .child(crate::ui::settings::server::server_tag::pill(&p, &look)),
                )
            });
        let identity = v_flex().gap(px(4.)).min_w(px(0.)).child(name_row).child(meta);

        // ---- body (ProfileBody)
        let mut body = v_flex().gap(px(12.)).min_w(px(0.));
        let mut parts: Vec<gpui::AnyElement> = Vec::new();
        match &self.profile {
            Load::Loading => parts.push(sections::skeleton().into_any_element()),
            Load::Failed => parts.push(sections::plain(t("Couldn't load this profile.").into_owned()).into_any_element()),
            Load::Ready(_) => {}
        }
        if locked {
            parts.push(
                sections::lock_notice(Some(t("This account is private").into_owned()), t("Only their friends see more.").into_owned())
                    .into_any_element(),
            );
        } else if let Some(pr) = &profile {
            // what they are doing right now, above everything else
            if let Some(u) = &user {
                let (st, them, weak) = (state.clone(), uid.clone(), cx.entity().downgrade());
                let on_ask: std::rc::Rc<dyn Fn(&mut Window, &mut App)> = std::rc::Rc::new(move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.asked = Some(activity::Asked::Waiting);
                        cx.notify();
                    });
                    let weak = weak.clone();
                    activity::ask_to_join(&st, &them, cx, move |ok, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.asked = Some(if ok { activity::Asked::Sent } else { activity::Asked::Failed });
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
                            let ctx = super::markdown::Ctx { store: &s.store, server: server.as_deref(), p: &p, key: "profile-bio" };
                            parts.push(
                                sections::section(Some(t("About me").into_owned()))
                                    .child(div().text_size(px(14.)).text_color(tone::fg_primary()).child(super::markdown::render(&ctx, doc)))
                                    .into_any_element(),
                            );
                        }
                    }
                    "links" => {
                        if let Some(links) = sections::links(&pr.links) {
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
                        if let Some(part) = designs::creations(&state, s, &self.designs, toggle) {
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
                            && let Some(part) = designs::wearing(&state, s, u, &self.designs, toggle)
                        {
                            parts.push(part.into_any_element());
                        }
                    }
                    // Interests draw once, where the first of its two sections sits
                    "games" | "connections" if visible.iter().find(|x| *x == "games" || *x == "connections") == Some(section) => {
                        let weak = cx.entity().downgrade();
                        let set: interests::Set = std::rc::Rc::new(move |change, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                change(&mut this.interests);
                                cx.notify();
                            });
                        });
                        if let Some(panel) = interests::render(&state, s, pr, &self.interests, set) {
                            parts.push(panel.into_any_element());
                        }
                    }
                    _ => {}
                }
            }
            if bot && let Some(commands) = bot::commands(&self.bot) {
                parts.push(commands.into_any_element());
            }
            if let (Some(sv), Some(m)) = (&server, &member)
                && let Some(roles) = sections::roles(&state, s, sv, m, window)
            {
                parts.push(roles.into_any_element());
            }
            if !is_self && let Some(m) = &self.mutual {
                parts.push(sections::mutuals(&state, s, m, &p).into_any_element());
            }
            // the facts about the account go last: what a bot is and who
            // made it, then since when they are here
            if bot {
                if let Some(about) = bot::about(&state, &self.bot, user.as_ref().is_some_and(|u| u.official_bot)) {
                    parts.push(about.into_any_element());
                }
                let owner_id = user.as_ref().and_then(|u| u.bot.as_ref()).map(|b| b.owner_id.clone());
                if let Some(owner) = bot::owner(&state, s, &self.bot, owner_id.as_deref(), &p) {
                    parts.push(owner.into_any_element());
                }
            }
            if visible.iter().any(|x| x == "member_since") {
                parts.push(sections::joined(s, &uid, server.as_deref(), member.as_ref()).into_any_element());
            }
        }
        if !is_self {
            parts.push(self.note.render().into_any_element());
        }
        // a line between sections, never before the first
        for (i, part) in parts.into_iter().enumerate() {
            body = body.child(
                div()
                    .when(i > 0, |d| d.pt(px(12.)).border_t_1().border_color(tone::border_subtle()))
                    .child(part),
            );
        }

        // ---- foot: message box and the user ID
        let copied_id = self.copied == Some("id");
        let entity = cx.entity().downgrade();
        let id_text = uid.clone();
        let foot = v_flex()
            .flex_shrink_0()
            .gap(px(8.))
            .pt(px(12.))
            .px(px(16.))
            .pb(px(16.))
            .border_t_1()
            .border_color(tone::border_subtle())
            .when(!is_self && relation != R::Blocked, |d| {
                d.child(
                    h_flex()
                        .gap(px(8.))
                        .child(div().flex_1().child(Input::new(&self.message).disabled(self.sending)))
                        .child({
                            let entity = cx.entity().downgrade();
                            edge_button("send", "paper-plane-tilt", t("Send").into_owned(), move |_, window, cx| {
                                let _ = entity.update(cx, |this, cx| this.send(window, cx));
                            })
                        }),
                )
            })
            .child(
                h_flex()
                    .id("profile-user-id")
                    .flex_wrap()
                    .gap(px(4.))
                    .min_h(px(24.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(tone::fg_muted())
                    .hover(|d| d.text_color(tone::fg_primary()))
                    .tooltip(|window, cx| gpui_component::tooltip::Tooltip::new(t("Copy user ID").into_owned()).build(window, cx))
                    .on_click(move |_, _, cx| {
                        let text = id_text.clone();
                        let _ = entity.update(cx, |this, cx| this.copy("id", text, cx));
                    })
                    .child(t("User ID").into_owned())
                    .child(div().font_family("monospace").child(uid.clone()))
                    .child(icons::icon("copy", 12., tone::fg_muted()))
                    .when(copied_id, |d| d.child(t("Copied!").into_owned())),
            );

        let close = div()
            .id("profile-close")
            .absolute()
            .top(px(12.))
            .when(rtl, |d| d.left(px(12.)))
            .when(!rtl, |d| d.right(px(12.)))
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .border_1()
            .border_color(gpui::white().opacity(0.18))
            .bg(gpui::black().opacity(0.42))
            .hover(|d| d.bg(gpui::black().opacity(0.58)))
            .cursor_pointer()
            .tooltip(|window, cx| gpui_component::tooltip::Tooltip::new(t("Close (Esc)").into_owned()).build(window, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, window, cx| window.close_dialog(cx))
            .child(icons::icon("x", 18., gpui::white()));

        let _: Hsla = surface;
        // the placeholders follow a language change while the profile is open
        let message_hint: SharedString = tf("Message @{0}", &[arg(name.clone())]).into();
        let note_hint: SharedString = t("Add a note").into_owned().into();
        if self.hints != (message_hint.clone(), note_hint.clone()) {
            self.hints = (message_hint.clone(), note_hint.clone());
            self.message.update(cx, |i, cx| i.set_placeholder(message_hint, window, cx));
            self.note.input().update(cx, |i, cx| i.set_placeholder(note_hint, window, cx));
        }
        let out = div()
            .relative()
            .when(rtl, |d| d.text_right())
            .w_full()
            .rounded(px(12.))
            .overflow_hidden()
            .bg(surface)
            .when_some(theme, |d, t| d.bg(gpui::linear_gradient(180., gpui::linear_color_stop(t.top, 0.), gpui::linear_color_stop(t.bottom, 1.))))
            .child(
                v_flex()
                    .id("profile-main")
                    .w_full()
                    .max_h(px(760.).min(window.viewport_size().height - px(98.)))
                    .overflow_y_scroll()
                    // the web's `& > * { flex-shrink: 0 }`: the column scrolls, its parts never squeeze
                    .child(div().flex_shrink_0().relative().w_full().child(banner).child(pic))
                    .child(edge.flex_shrink_0())
                    .child(v_flex().flex_shrink_0().gap(px(12.)).pt(px(4.)).px(px(16.)).pb(px(12.)).child(identity).child(body))
                    .child(foot),
            )
            .child(close)
            .when_some(self.viewer.as_ref(), |d, v| {
                let weak = cx.weak_entity();
                d.child(super::image_viewer::render(v, &self.viewer_focus, &p, window, move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.viewer = None;
                        cx.notify();
                    });
                }))
            });
        tone::set(None);
        out
    }
}
