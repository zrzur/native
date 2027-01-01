//! A channel's overview, ported from the web's `channel/Overview.tsx` (the
//! icon, name and description; Voice: the user limit slider of
//! `UserLimitSlider.tsx`, the room maker and the room's chat; Chat: slow
//! mode and announcement; Mark as Mature) and `ChannelCard.tsx`.

use crate::ui::side::Side as _;
use std::path::PathBuf;

use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, PathPromptOptions, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::super::layout::{self, bits, error_text, field, form_panel, page_stack};
use super::super::role_editor::mime_of;
use super::{choose, duration, form_buttons, have, hint, info, server_of, textarea_field};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, arg, colors, is_rtl, tf};

/// `MAX_VOICE_USER_LIMIT`
const MAX_USERS: u64 = 99;
/// What stands for the member in a room maker's name template.
const NAME_TOKEN: &str = "{name}";
/// The slow mode steps of the select, in seconds.
const SLOWMODE: [u64; 11] = [0, 5, 10, 30, 60, 300, 600, 1800, 3600, 7200, 21600];

/// A picture field: stored (its address, or none) or a picked file.
#[derive(Clone, PartialEq)]
enum Pic {
    Stored(Option<String>),
    Picked(PathBuf),
}

/// What is saved, to compare with and to reset to.
#[derive(Clone, PartialEq, Default)]
struct Stored {
    name: String,
    description: String,
    slowmode: u64,
    user_limit: u64,
    announcement: bool,
    /// Minutes before new threads here are archived
    quiet: u32,
    room_name: String,
    chat: String,
}

fn quiet_of(channel: &str) -> u32 {
    zrzur_core::thread_extra::of(channel)
        .default_quiet
        .unwrap_or(zrzur_core::thread_extra::DEFAULT_QUIET)
}

fn stored_of(s: &AppState, channel: &str) -> (Stored, Pic) {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel {
            name,
            description,
            icon,
            slowmode,
            announcement,
            voice,
            ..
        }) => (
            Stored {
                name: name.clone(),
                description: description.clone().unwrap_or_default(),
                slowmode: slowmode.unwrap_or(0),
                user_limit: voice.as_ref().and_then(|v| v.max_users).unwrap_or(0) as u64,
                announcement: *announcement,
                quiet: quiet_of(channel),
                room_name: voice
                    .as_ref()
                    .and_then(|v| v.room_name.clone())
                    .unwrap_or_default(),
                chat: voice
                    .as_ref()
                    .and_then(|v| v.chat.clone())
                    .unwrap_or_default(),
            },
            Pic::Stored(
                icon.as_ref()
                    .and_then(|f| crate::ui::avatar::file_url(s, f)),
            ),
        ),
        Some(v0::Channel::Group {
            name,
            description,
            icon,
            ..
        }) => (
            Stored {
                name: name.clone(),
                description: description.clone().unwrap_or_default(),
                ..Stored::default()
            },
            Pic::Stored(
                icon.as_ref()
                    .and_then(|f| crate::ui::avatar::file_url(s, f)),
            ),
        ),
        _ => (Stored::default(), Pic::Stored(None)),
    }
}

pub struct ChannelOverviewPage {
    state: Entity<AppState>,
    channel: String,
    name: Entity<InputState>,
    description: Entity<TextareaState>,
    room_name: Entity<InputState>,
    stored: Stored,
    stored_icon: Pic,
    icon: Pic,
    slowmode: u64,
    user_limit: u64,
    announcement: bool,
    quiet: u32,
    chat: String,
    saving: bool,
    error: Option<String>,
}

impl ChannelOverviewPage {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (st, icon) = stored_of(state.read(cx), &channel);
        let name = cx.new(|cx| InputState::new(window, cx).default_value(st.name.clone()));
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(2, 12)
                .default_value(st.description.clone())
                .placeholder(t("This channel is about...").into_owned())
        });
        let room_name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(st.room_name.clone())
                .placeholder(NAME_TOKEN)
        });
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        cx.observe(&description, |_, _, cx| cx.notify()).detach();
        cx.observe(&room_name, |_, _, cx| cx.notify()).detach();
        cx.observe_in(&state, window, |this: &mut Self, _, window, cx| {
            this.follow(window, cx);
            cx.notify();
        })
        .detach();
        // debug: `chov-name <text>`, `chov-limit <n>`, `chov-slowmode <s>`,
        // `chov-announce`, `chov-maker`, `chov-save`, `chov-reset`, `chov-mature`
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "chov-name" => {
                            let v = cmd.arg.clone();
                            this.name.update(cx, |i, cx| i.set_value(v, window, cx));
                        }
                        "chov-limit" => {
                            this.user_limit = cmd.arg.parse().unwrap_or(0).min(MAX_USERS);
                            cx.notify();
                        }
                        "chov-slowmode" => {
                            this.slowmode = cmd.arg.parse().unwrap_or(0);
                            cx.notify();
                        }
                        "chov-announce" => {
                            this.announcement = !this.announcement;
                            cx.notify();
                        }
                        "chov-maker" => this.toggle_room_maker(cx),
                        "chov-save" => this.save(cx),
                        "chov-reset" => this.reset(window, cx),
                        "chov-mature" => this.open_mature(window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            channel,
            name,
            description,
            room_name,
            slowmode: st.slowmode,
            user_limit: st.user_limit,
            announcement: st.announcement,
            quiet: st.quiet,
            chat: st.chat.clone(),
            stored: st,
            stored_icon: icon.clone(),
            icon,
            saving: false,
            error: None,
        }
    }

    /// Fields that are not being edited follow the channel.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (st, icon) = stored_of(self.state.read(cx), &self.channel);
        if st == self.stored && icon == self.stored_icon {
            return;
        }
        let old = self.stored.clone();
        if self.name.read(cx).value() == old.name.as_str() {
            let v = st.name.clone();
            self.name.update(cx, |i, cx| i.set_value(v, window, cx));
        }
        if self.description.read(cx).value() == old.description.as_str() {
            let v = st.description.clone();
            self.description
                .update(cx, |i, cx| i.set_value(v, window, cx));
        }
        if self.room_name.read(cx).value() == old.room_name.as_str() {
            let v = st.room_name.clone();
            self.room_name
                .update(cx, |i, cx| i.set_value(v, window, cx));
        }
        if self.slowmode == old.slowmode {
            self.slowmode = st.slowmode;
        }
        if self.user_limit == old.user_limit {
            self.user_limit = st.user_limit;
        }
        if self.announcement == old.announcement {
            self.announcement = st.announcement;
        }
        if self.quiet == old.quiet {
            self.quiet = st.quiet;
        }
        if self.chat == old.chat {
            self.chat = st.chat.clone();
        }
        if self.icon == self.stored_icon {
            self.icon = icon.clone();
        }
        self.stored = st;
        self.stored_icon = icon;
    }

    fn texts(&self, cx: &gpui::App) -> (String, String, String) {
        (
            self.name.read(cx).value().to_string(),
            self.description.read(cx).value().to_string(),
            self.room_name.read(cx).value().to_string(),
        )
    }

    fn dirty(&self, cx: &gpui::App) -> bool {
        let (n, d, r) = self.texts(cx);
        n != self.stored.name
            || d != self.stored.description
            || r != self.stored.room_name
            || self.icon != self.stored_icon
            || self.slowmode != self.stored.slowmode
            || self.user_limit != self.stored.user_limit
            || self.announcement != self.stored.announcement
            || self.quiet != self.stored.quiet
            || self.chat != self.stored.chat
    }

    fn valid(&self, cx: &gpui::App) -> bool {
        let (n, d, r) = self.texts(cx);
        (1..=32).contains(&n.trim().chars().count())
            && d.chars().count() <= 1024
            && r.chars().count() <= 32
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let st = self.stored.clone();
        self.name
            .update(cx, |i, cx| i.set_value(st.name.clone(), window, cx));
        self.description
            .update(cx, |i, cx| i.set_value(st.description.clone(), window, cx));
        self.room_name
            .update(cx, |i, cx| i.set_value(st.room_name.clone(), window, cx));
        self.icon = self.stored_icon.clone();
        self.slowmode = st.slowmode;
        self.user_limit = st.user_limit;
        self.announcement = st.announcement;
        self.quiet = st.quiet;
        self.chat = st.chat;
        self.error = None;
        cx.notify();
    }

    /// `onSubmit()`: only what changed.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving || !self.dirty(cx) || !self.valid(cx) {
            return;
        }
        let i = info(self.state.read(cx), &self.channel);
        let (n, d, r) = self.texts(cx);
        let mut body = json!({});
        let mut remove: Vec<&str> = vec![];
        if n != self.stored.name {
            body["name"] = n.trim().into();
        }
        if d != self.stored.description {
            let d = d.trim();
            if d.is_empty() {
                remove.push("Description");
            } else {
                body["description"] = d.into();
            }
        }
        let mut upload = None;
        if self.icon != self.stored_icon {
            match &self.icon {
                Pic::Stored(None) => remove.push("Icon"),
                Pic::Picked(path) => upload = Some(path.clone()),
                _ => {}
            }
        }
        if self.slowmode != self.stored.slowmode {
            body["slowmode"] = self.slowmode.into();
        }
        if self.announcement != self.stored.announcement {
            body["announcement"] = self.announcement.into();
        }
        if self.quiet != self.stored.quiet {
            body["default_auto_archive_minutes"] = self.quiet.into();
        }
        let mut voice = serde_json::Map::new();
        if i.voice && self.user_limit != self.stored.user_limit {
            // `userLimitChange`: 0 takes the limit away
            voice.insert("max_users".into(), self.user_limit.into());
        }
        if i.maker && r != self.stored.room_name {
            voice.insert("room_name".into(), r.trim().into());
        }
        // the room's chat: a channel id links it, an empty text clears it
        if has_chat_setting(i) && self.chat != self.stored.chat {
            voice.insert("chat".into(), self.chat.clone().into());
        }
        if !voice.is_empty() {
            body["voice"] = voice.into();
        }
        body["remove"] = json!(remove);
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let channel = self.channel.clone();
        self.saving = true;
        self.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut body = body;
                if let Some(path) = upload {
                    let bytes = std::fs::read(&path)
                        .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                    let filename = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "image.png".into());
                    body["icon"] = api
                        .upload(&base, "icons", &filename, &bytes, mime_of(&filename))
                        .await?
                        .into();
                }
                api.edit_channel_json(&channel, &body).await
            },
            |this: &mut Self, r, cx| {
                this.saving = false;
                if let Err(e) = r {
                    this.error = Some(e);
                }
                cx.notify();
            },
        );
    }

    /// The room maker switch saves at once, apart from the form.
    fn toggle_room_maker(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        if !have(s, &self.channel, bits::MANAGE_CHANNEL) {
            return;
        }
        let maker = info(s, &self.channel).maker;
        let channel = self.channel.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.edit_channel_json(&channel, &json!({ "voice": { "maker": !maker } }))
                    .await
            },
            |this: &mut Self, r, cx| {
                if let Err(e) = r {
                    this.state.update(cx, |s, cx| s.show_error(e, cx));
                }
            },
        );
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Change channel icon").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.icon = Pic::Picked(path);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The `channel_toggle_mature` modal.
    fn open_mature(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.state.clone();
        crate::ui::modals::manage::open_channel_toggle_mature(window, cx, &state, &self.channel);
    }

    /// `SettingsIdentityPanel`: the icon picker with its caption, beside the
    /// name and the description.
    fn identity(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let limit = layout::human_size(layout::upload_limit(self.state.read(cx), "icons"));
        let pic = match &self.icon {
            Pic::Stored(Some(u)) => Some(img(SharedString::from(u.clone()))),
            Pic::Picked(path) => Some(img(path.clone())),
            Pic::Stored(None) => None,
        };
        let has = pic.is_some();
        let picker = div()
            .id("channel-icon-picker")
            .relative()
            .flex_none()
            .size(px(96.))
            .rounded(px(16.))
            .bg(p.field)
            .border_1()
            .border_color(parts::field_border())
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)))
            .map(|d| match pic {
                Some(i) => d.child(i.size_full().rounded(px(16.)).object_fit(ObjectFit::Cover)),
                None => d.child(Icon::new(L::ImagePlus).size(px(24.)).text_color(p.fg_muted)),
            })
            .when(has, |d| {
                d.child(
                    div()
                        .id("channel-icon-remove")
                        .absolute()
                        .top(px(-4.))
                        .when(is_rtl(), |d| d.left(px(-4.)))
                        .when(!is_rtl(), |d| d.right(px(-4.)))
                        .size(px(22.))
                        .rounded(px(6.)) // (lane buttons) no icon in a circle
                        .bg(crate::ui::frame::tok::danger_strong())
                        .border_2()
                        .border_color(p.card)
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.icon = Pic::Stored(None);
                            cx.notify();
                        }))
                        .child(Icon::new(L::X).size(px(12.)).text_color(gpui::white())),
                )
            });
        // the picture's size line, each part (split at " · ") a line of its own
        let caption = tf("512 × 512 px · up to {0}", &[arg(limit)]);
        let mut cap = v_flex().items_center();
        for part in caption.split(" · ") {
            cap = cap.child(
                text(part.to_owned(), 12., 16., FontWeight::NORMAL, p.fg_muted).whitespace_nowrap(),
            );
        }
        hrow()
            .w_full()
            .items_start()
            .gap(px(24.))
            .p(px(16.))
            .child(
                v_flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .child(picker)
                    .child(cap),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(16.))
                    .child(field(
                        p,
                        "channel-name",
                        Some(t("Channel name").into_owned().into()),
                        &self.name,
                        Some(32),
                        window,
                        cx,
                    ))
                    .child(textarea_field(
                        p,
                        "channel-description",
                        t("Channel description").into_owned(),
                        &self.description,
                        1024,
                        window,
                        cx,
                    )),
            )
            .into_any_element()
    }

    /// `UserLimitSlider`: ∞ at the far left, 99 at the far right.
    fn limit_slider(
        &self,
        p: &Palette,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let value = self.user_limit.min(MAX_USERS);
        let label = if value == 0 {
            t("No limit").into_owned()
        } else {
            tf("{0} users", &[(value as i64).into()])
        };
        let pill = div()
            .min_w(px(64.))
            .px(px(10.))
            .h(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(999.))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .when(value == 0, |d| {
                d.text_color(p.fg_secondary).bg(p.fg_primary.opacity(0.08))
            })
            .when(value != 0, |d| d.text_color(gpui::white()).bg(p.accent))
            .child(label);
        let weak = cx.entity().downgrade();
        let slider = parts::slider(
            p,
            "voice-user-limit",
            value as f32 / MAX_USERS as f32,
            520.,
            move |f, _, cx| {
                let n = (f * MAX_USERS as f32).round() as u64;
                let _ = weak.update(cx, |this, cx| {
                    this.user_limit = n;
                    cx.notify();
                });
            },
        );
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                hrow()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(text(
                        t("User limit").into_owned(),
                        13.,
                        20.,
                        FontWeight::SEMIBOLD,
                        p.fg_secondary,
                    ))
                    .child(pill),
            )
            .child(
                div()
                    .from_start()
                    .w_full()
                    .relative()
                    .child(slider)
                    .when(disabled, |d| {
                        d.opacity(0.5)
                            .child(div().absolute().size_full().top_0().left_0().occlude())
                    }),
            )
            .child(
                hrow()
                    .w(px(520.))
                    .self_on_start()
                    .justify_between()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_muted)
                    .child("∞")
                    .child(MAX_USERS.to_string()),
            )
            .into_any_element()
    }
}

/// `hasChatSetting`: a server voice room that is not a room maker's room.
fn has_chat_setting(i: super::Info) -> bool {
    i.text && i.voice && !i.temporary
}

impl Render for ChannelOverviewPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let dirty = self.dirty(cx);
        let valid = self.valid(cx);
        let identity = self.identity(&p, window, cx);
        let state = self.state.clone();
        let s = state.read(cx);
        let i = info(s, &self.channel);
        let can_manage = have(s, &self.channel, bits::MANAGE_CHANNEL);

        let mut form = v_flex().w_full().gap(px(24.)).child(
            parts::section(t("Channel info").into_owned())
                .child(identity)
                .render(&p),
        );

        if i.text && i.voice {
            let slider = self.limit_slider(&p, !can_manage, cx);
            let s = state.read(cx);
            let mut sec = parts::section(t("Voice").into_owned()).child(
                form_panel().child(slider).child(hint(&p, t("Slide all the way left for no limit. Lowering the limit does not disconnect anyone.").into_owned())),
            );
            // not for a stage, nor for a room a room maker made
            if !i.stage && !i.temporary {
                let (w1, w2) = (weak.clone(), weak.clone());
                let mut toggle =
                    parts::toggle(&p, "room-maker-switch", i.maker, move |_, _, cx| {
                        let _ = w1.update(cx, |this, cx| this.toggle_room_maker(cx));
                    })
                    .into_any_element();
                if !can_manage {
                    toggle = div()
                        .relative()
                        .opacity(0.5)
                        .child(toggle)
                        .child(div().absolute().size_full().top_0().left_0().occlude())
                        .into_any_element();
                }
                let mut r = row("room-maker", t("Room maker").into_owned())
                    .icon(L::AudioLines)
                    .description(t("Whoever joins this channel gets a voice room of their own next to it. The room is removed when everyone has left it.").into_owned())
                    .disabled(!can_manage)
                    .control(toggle);
                if can_manage {
                    r = r.on_click(move |_, cx| {
                        let _ = w2.update(cx, |this, cx| this.toggle_room_maker(cx));
                    });
                }
                sec = sec.row(r);
                if i.maker {
                    sec = sec.child(
                        form_panel()
                            .child(field(&p, "room-name", Some(t("Name of the rooms").into_owned().into()), &self.room_name, Some(32), window, cx))
                            .child(hint(&p, zrzur_i18n::t_args("{NAME_TOKEN} stands for the member. Empty: the room carries the member's name alone.", &[("NAME_TOKEN", NAME_TOKEN.into())]))),
                    );
                }
            }
            // temporary rooms follow the chat of their room maker
            if has_chat_setting(i) {
                let server = server_of(s, &self.channel).unwrap_or_default();
                let mut options: Vec<(String, String)> =
                    vec![(String::new(), t("This room's messages").into_owned())];
                if let Some(sv) = s.store.servers.get(&server) {
                    for (_, list) in s.store.server_layout(sv) {
                        for id in list {
                            if let Some(v0::Channel::TextChannel {
                                name,
                                voice: None,
                                parent: None,
                                forum: None,
                                ..
                            }) = s.store.channels.get(&id)
                                && id != self.channel
                                && have(s, &id, bits::VIEW_CHANNEL)
                            {
                                options.push((id.clone(), format!("\u{2068}#{name}\u{2069}")));
                            }
                        }
                    }
                }
                // a saved chat this editor cannot see: kept, and named as such
                if !self.chat.is_empty() && !options.iter().any(|(id, _)| id == &self.chat) {
                    options.push((self.chat.clone(), t("A channel you can't see").into_owned()));
                }
                let w = weak.clone();
                let mut panel = form_panel().child(choose(
                    &p,
                    "voice-room-chat",
                    Some(t("Chat in Zrzur Voice").into_owned()),
                    &self.chat,
                    options,
                    360.,
                    move |v, _, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.chat = v;
                            cx.notify();
                        });
                    },
                ));
                panel = panel.child(hint(
                    &p,
                    t("The chat everyone in the call sees: in Zrzur Voice and beside the room here. Pick a text channel to share one chat between several rooms.").into_owned(),
                ));
                if i.maker {
                    panel = panel.child(hint(
                        &p,
                        t("Rooms made here use the same chat.").into_owned(),
                    ));
                }
                sec = sec.child(panel);
            }
            form = form.child(sec.render(&p));
        }

        // slowmode and announcement are for text channels: not for a voice
        // room's own messages
        if i.text && !i.voice {
            let mut steps: Vec<u64> = SLOWMODE.to_vec();
            if !steps.contains(&self.slowmode) {
                steps.push(self.slowmode);
                steps.sort();
            }
            let options: Vec<(u64, String)> = steps
                .into_iter()
                .map(|s| {
                    (
                        s,
                        if s == 0 {
                            t("Slowmode off").into_owned()
                        } else {
                            duration(s)
                        },
                    )
                })
                .collect();
            let (w1, w2, w3) = (weak.clone(), weak.clone(), weak.clone());
            let announce = self.announcement;
            let sec = parts::section(t("Chat").into_owned())
                .child(form_panel().child(choose(
                    &p,
                    "channel-slowmode",
                    Some(t("Channel slowmode").into_owned()),
                    &self.slowmode,
                    options,
                    360.,
                    move |v, _, cx| {
                        let _ = w1.update(cx, |this, cx| {
                            this.slowmode = v;
                            cx.notify();
                        });
                    },
                )))
                .row(
                    row(
                        "channel-announcement",
                        t("Announcement channel").into_owned(),
                    )
                    .icon(L::Megaphone)
                    .description(
                        t("Only people who can manage messages post here. Everyone else reads.")
                            .into_owned(),
                    )
                    .on_click(move |_, cx| {
                        let _ = w2.update(cx, |this, cx| {
                            this.announcement = !this.announcement;
                            cx.notify();
                        });
                    })
                    .control(parts::toggle(
                        &p,
                        "channel-announcement-toggle",
                        announce,
                        move |on, _, cx| {
                            let _ = w3.update(cx, |this, cx| {
                                this.announcement = on;
                                cx.notify();
                            });
                        },
                    )),
                );
            form = form.child(sec.render(&p));

            // the threads people start here, or the posts of a forum
            if crate::ui::modals::thread_follow::known(self.state.read(cx)) {
                let w = weak.clone();
                form = form.child(
                    parts::section(t("Threads").into_owned())
                        .child(
                            form_panel().child(choose(
                                &p,
                                "channel-quiet",
                                Some(t("Archive when quiet for").into_owned()),
                                &self.quiet,
                                zrzur_core::thread_extra::QUIET
                                    .iter()
                                    .map(|m| {
                                        (*m, crate::ui::modals::thread_follow::quiet_label(*m))
                                    })
                                    .collect(),
                                360.,
                                move |v, _, cx| {
                                    let _ = w.update(cx, |this, cx| {
                                        this.quiet = v;
                                        cx.notify();
                                    });
                                },
                            )),
                        )
                        .render(&p),
                );
            }
        }

        let (w1, w2) = (weak.clone(), weak.clone());
        form = form.child(form_buttons(
            &p,
            "channel-overview",
            t("Save").into_owned(),
            dirty,
            valid,
            self.saving,
            move |window, cx| {
                let _ = w1.update(cx, |this, cx| this.reset(window, cx));
            },
            move |_, cx| {
                let _ = w2.update(cx, |this, cx| this.save(cx));
            },
        ));
        if let Some(e) = &self.error {
            form = form.child(error_text(&p, e.clone()));
        }

        // ------------------------------------------------ mature
        let s = state.read(cx);
        let mature = match s.store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { nsfw, .. } | v0::Channel::Group { nsfw, .. }) => *nsfw,
            _ => false,
        };
        let paused = !mature
            && matches!(
                crate::ui::gates::mature_access(cx),
                crate::ui::gates::Mature::VerificationRequired
            );
        let mut mature_row = hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(px(16.))
            .gap_y(px(12.))
            .py(px(14.))
            .px(px(16.));
        if paused {
            mature_row = mature_row.child(hint(&p, t("Mature channels are paused: nobody can open mature content until Zrzur offers an age check.").into_owned()));
        } else {
            let w = weak.clone();
            mature_row = mature_row
                .child(hint(
                    &p,
                    t("Users will be asked to confirm their age before opening this channel.")
                        .into_owned(),
                ))
                .child(
                    parts::button(
                        &p,
                        "channel-mature",
                        if mature {
                            t("Unmark as Mature")
                        } else {
                            t("Mark as Mature")
                        }
                        .into_owned(),
                        Variant::Filled,
                    )
                    .h(px(36.))
                    .px(px(16.))
                    .on_click(move |_, window, cx| {
                        let _ = w.update(cx, |this, cx| this.open_mature(window, cx));
                    }),
                );
        }
        page_stack().child(form).child(
            parts::section(t("Mark as Mature").into_owned())
                .child(mature_row)
                .render(&p),
        )
    }
}
