//! (lane devportal) The bot's General tab, ported from `BotGeneral` in
//! `settings/user/bots/ViewBot.tsx` with `UserProfileEditor.tsx` in its
//! `preview` form (bot: no About, no Username row, no Look): Images, then
//! the attached Account and Links sections, the save bar, and the profile
//! card beside them where the name, pronouns and bio are edited in place.
//! The Danger zone stays in `developers.rs` (it sits outside the editor).
//!
//! Save (`onSubmit`): the profile goes to `PATCH /users/:bot`, then
//! `public`, `show_creator` and the changed links to `PATCH /bots/:bot`
//! (`linkChanges`: emptied links are removed).

use std::rc::Rc;

use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage,
    Subscription, Window, div, img, linear_color_stop, linear_gradient, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Map, Value, json};
use zrzur_i18n::t;

use super::super::super::home_kit::{self as kit, js};
use super::super::super::settings::parts::{self, Variant, hrow, row, section, text};
use super::{BOT_LINKS, link_problem};
use crate::state::AppState;
use crate::ui::{colors, is_rtl};

#[derive(Clone, Copy, PartialEq)]
enum Editing {
    Name,
    Pronouns,
    Bio,
}

/// Called after a save, so the page reads the bot list again.
pub type OnSaved = Rc<dyn Fn(&mut gpui::App)>;

pub struct GeneralTab {
    state: Entity<AppState>,
    bot_id: String,
    user: Value,
    username: String,
    discriminator: String,
    display_name: Entity<InputState>,
    pronouns: Entity<InputState>,
    bio: Entity<TextareaState>,
    links: Vec<Entity<InputState>>,
    /// saved values: name, pronouns, bio
    saved: (String, String, String),
    saved_links: Vec<String>,
    saved_public: bool,
    saved_creator: bool,
    public: bool,
    creator: bool,
    /// the server's links arrive after the form was made: fields not
    /// touched yet take them at the next frame
    pending_links: Option<Vec<String>>,
    touched_links: Vec<bool>,
    pending_bio: Option<String>,
    /// the name after "Change bot name" (or the server's newer one)
    pending_name: Option<String>,
    editing: Option<Editing>,
    avatar_pick: Option<std::path::PathBuf>,
    banner_pick: Option<std::path::PathBuf>,
    /// the avatar is removed on save
    avatar_removed: bool,
    banner_removed: bool,
    banner_url: Option<String>,
    busy: bool,
    waiting: bool,
    error: Option<String>,
    on_saved: OnSaved,
    _subs: Vec<Subscription>,
}

/// `--z-bg-popover`
fn popover_bg() -> gpui::Hsla {
    crate::ui::frame::tok::current().bg_popover
}

/// `--z-border-strong`
fn border_strong() -> gpui::Hsla {
    crate::ui::frame::tok::current().border_strong
}

impl GeneralTab {
    pub fn new(
        state: Entity<AppState>,
        bot_id: String,
        bot: Value,
        user: Value,
        on_saved: OnSaved,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = js(&user, "display_name").unwrap_or("").to_owned();
        let said = js(&user, "pronouns").unwrap_or("").to_owned();
        let username = js(&user, "username").unwrap_or("").to_owned();
        let discriminator = js(&user, "discriminator").unwrap_or("").to_owned();
        let display_name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(name.clone())
                .placeholder(username.clone())
        });
        let pronouns = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(said.clone())
                .placeholder(t("e.g. she/her, they/them").into_owned())
        });
        let bio = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .rows(5)
                .placeholder(t("Something cool about me...").into_owned())
        });
        // the two links the bot list carries, until the server's copy arrives
        let first: Vec<String> = BOT_LINKS
            .iter()
            .map(|(k, _)| js(&bot, k).unwrap_or("").to_owned())
            .collect();
        let links: Vec<Entity<InputState>> = first
            .iter()
            .map(|v| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("https://")
                        .default_value(v.clone())
                })
            })
            .collect();
        let blur = |this: &mut Self, ev: &InputEvent, cx: &mut Context<Self>| {
            match ev {
                InputEvent::Blur => this.editing = None,
                InputEvent::PressEnter { .. } if this.editing != Some(Editing::Bio) => {
                    this.editing = None
                }
                _ => {}
            }
            cx.notify();
        };
        let mut subs = vec![
            cx.subscribe_in(
                &display_name,
                window,
                move |this, _, ev: &InputEvent, _, cx| blur(this, ev, cx),
            ),
            cx.subscribe_in(&pronouns, window, move |this, _, ev: &InputEvent, _, cx| {
                blur(this, ev, cx)
            }),
            cx.subscribe_in(&bio, window, move |this, _, ev: &InputEvent, _, cx| {
                blur(this, ev, cx)
            }),
        ];
        for (i, l) in links.iter().enumerate() {
            subs.push(cx.subscribe_in(
                l,
                window,
                move |this: &mut Self, _, ev: &InputEvent, _, cx| {
                    if matches!(ev, InputEvent::Change) {
                        this.touched_links[i] = true;
                        cx.notify();
                    }
                },
            ));
        }
        // debug: `general-name <text>`, `general-link <i> <url>`, `general-save` …
        subs.push(cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let (name, arg) = (cmd.name.clone(), cmd.arg.clone());
                    this.dev(&name, &arg, window, cx);
                }
            },
        ));
        let public = bot.get("public").and_then(Value::as_bool).unwrap_or(false);
        let creator = bot
            .get("show_creator")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let mut tab = Self {
            state,
            bot_id,
            user,
            username,
            discriminator,
            display_name,
            pronouns,
            bio,
            links,
            saved: (name, said, String::new()),
            saved_links: first,
            saved_public: public,
            saved_creator: creator,
            public,
            creator,
            pending_links: None,
            touched_links: vec![false; BOT_LINKS.len()],
            pending_bio: None,
            pending_name: None,
            editing: None,
            avatar_pick: None,
            banner_pick: None,
            avatar_removed: false,
            banner_removed: false,
            banner_url: None,
            busy: false,
            waiting: false,
            error: None,
            on_saved,
            _subs: subs,
        };
        tab.load(cx);
        tab
    }

    /// `useBotRecord` (the four links) and `createProfileResource` (bio, banner).
    fn load(&mut self, cx: &mut Context<Self>) {
        let bot = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.fetch_bot(&bot).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    let record = v.get("bot").cloned().unwrap_or(Value::Null);
                    if let Some(user) = v.get("user").filter(|u| u.is_object()) {
                        this.take_user(user.clone(), cx);
                    }
                    this.saved_links = BOT_LINKS
                        .iter()
                        .map(|(k, _)| js(&record, k).unwrap_or("").to_owned())
                        .collect();
                    this.pending_links = Some(this.saved_links.clone());
                    cx.notify();
                }
            },
        );
        let id = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.profile(&id).await },
            |this: &mut Self, r, cx| {
                if let Ok(profile) = r {
                    this.banner_url = profile
                        .background
                        .as_ref()
                        .and_then(|f| crate::ui::avatar::file_url(this.state.read(cx), f));
                    let content = profile.content.unwrap_or_default();
                    // a bio typed before the profile arrived stays
                    if this.bio.read(cx).value().trim() == this.saved.2.trim() {
                        this.pending_bio = Some(content.clone());
                    }
                    this.saved.2 = content;
                    cx.notify();
                }
            },
        );
    }

    /// The bot's account as the server has it now; a name typed here and
    /// not saved stays.
    fn take_user(&mut self, user: Value, cx: &mut Context<Self>) {
        self.username = js(&user, "username").unwrap_or("").to_owned();
        self.discriminator = js(&user, "discriminator").unwrap_or("").to_owned();
        let name = js(&user, "display_name").unwrap_or("").to_owned();
        if name != self.saved.0 {
            if self.values(cx).0 == self.saved.0.trim() {
                self.pending_name = Some(name.clone());
            }
            self.saved.0 = name;
        }
        self.user = user;
        cx.notify();
    }

    fn values(&self, cx: &gpui::App) -> (String, String, String) {
        (
            match &self.pending_name {
                Some(n) => n.trim().to_owned(),
                None => self.display_name.read(cx).value().trim().to_owned(),
            },
            self.pronouns.read(cx).value().trim().to_owned(),
            // the profile arrived but the field has not drawn it yet
            match &self.pending_bio {
                Some(b) => b.trim().to_owned(),
                None => self.bio.read(cx).value().trim().to_owned(),
            },
        )
    }

    fn link_values(&self, cx: &gpui::App) -> Vec<String> {
        self.links
            .iter()
            .enumerate()
            .map(|(i, l)| match &self.pending_links {
                Some(p) if !self.touched_links[i] => p.get(i).cloned().unwrap_or_default(),
                _ => l.read(cx).value().to_string(),
            })
            .collect()
    }

    fn profile_dirty(&self, cx: &gpui::App) -> bool {
        let (n, p, b) = self.values(cx);
        (n.as_str(), p.as_str(), b.as_str())
            != (
                self.saved.0.trim(),
                self.saved.1.trim(),
                self.saved.2.trim(),
            )
            || self.avatar_pick.is_some()
            || self.banner_pick.is_some()
            || self.avatar_removed
            || self.banner_removed
    }

    pub fn dirty(&self, cx: &gpui::App) -> bool {
        let links = self.link_values(cx);
        self.profile_dirty(cx)
            || self.public != self.saved_public
            || self.creator != self.saved_creator
            || links
                .iter()
                .zip(&self.saved_links)
                .any(|(a, b)| a.trim() != b.trim())
    }

    /// Picks a picture, crops it and keeps it for Save (`pickImage`).
    fn pick(&mut self, banner: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                if banner { t("Banner") } else { t("Avatar") }
                    .into_owned()
                    .into(),
            ),
        });
        let max = crate::ui::settings::server::layout::upload_limit(
            self.state.read(cx),
            if banner { "backgrounds" } else { "avatars" },
        );
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let weak = this.clone();
                let _ = this.update_in(cx, |_, window, cx| {
                    use crate::ui::modals::crop::{CropOptions, crop_then};
                    let options = if banner {
                        CropOptions::profile_banner()
                    } else {
                        CropOptions::avatar()
                    }
                    .max_size(max);
                    crop_then(path, options, window, cx, move |path, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            if banner {
                                this.banner_pick = Some(path);
                                this.banner_removed = false;
                            } else {
                                this.avatar_pick = Some(path);
                                this.avatar_removed = false;
                            }
                            this.error = None;
                            cx.notify();
                        });
                    });
                });
            }
        })
        .detach();
    }

    fn edit(&mut self, what: Editing, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = Some(what);
        match what {
            Editing::Name => self.display_name.update(cx, |s, cx| s.focus(window, cx)),
            Editing::Pronouns => self.pronouns.update(cx, |s, cx| s.focus(window, cx)),
            Editing::Bio => self.bio.update(cx, |s, cx| s.focus(window, cx)),
        }
        cx.notify();
    }

    /// `onReset`
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (n, p, b) = self.saved.clone();
        self.display_name
            .update(cx, |s, cx| s.set_value(n, window, cx));
        self.pronouns.update(cx, |s, cx| s.set_value(p, window, cx));
        self.bio.update(cx, |s, cx| s.set_value(b, window, cx));
        for (f, v) in self.links.clone().iter().zip(self.saved_links.clone()) {
            f.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        self.touched_links = vec![false; BOT_LINKS.len()];
        self.public = self.saved_public;
        self.creator = self.saved_creator;
        self.error = None;
        self.editing = None;
        self.avatar_pick = None;
        self.banner_pick = None;
        self.avatar_removed = false;
        self.banner_removed = false;
        cx.notify();
    }

    /// `save` → `onSubmit` (the profile) → `BotGeneral.onSubmit` (the bot).
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.dirty(cx) {
            return;
        }
        self.error = None;
        let links = self.link_values(cx);
        // `validate`
        if links.iter().any(|v| link_problem(v).is_some()) {
            self.error = Some(t("Check the links: each one starts with https://").into_owned());
            cx.notify();
            return;
        }
        // the profile (`DataEditUser`), only what changed
        let (name, pronouns, bio) = self.values(cx);
        // the server's limits (`DataEditUser`)
        let count = |s: &str| s.chars().count();
        let between = |label: &str, min: i64, max: i64| {
            let rule = zrzur_i18n::t_args(
                "Between {min} and {max} characters.",
                &[("min", min.into()), ("max", max.into())],
            );
            Some(format!("{}: {rule}", t(label)))
        };
        let problem =
            if name != self.saved.0.trim() && !name.is_empty() && !(2..=32).contains(&count(&name))
            {
                between("Display name", 2, 32)
            } else if pronouns != self.saved.1.trim() && count(&pronouns) > 24 {
                between("Pronouns", 1, 24)
            } else if bio != self.saved.2.trim() && count(&bio) > 2000 {
                between("Bio", 1, 2000)
            } else {
                None
            };
        if problem.is_some() {
            self.error = problem;
            cx.notify();
            return;
        }
        let profile_dirty = self.profile_dirty(cx);
        let mut user_body = json!({ "remove": [] });
        let mut remove: Vec<&str> = vec![];
        if name != self.saved.0.trim() {
            if name.is_empty() {
                remove.push("DisplayName");
            } else {
                user_body["display_name"] = name.clone().into();
            }
        }
        if pronouns != self.saved.1.trim() {
            if pronouns.is_empty() {
                remove.push("Pronouns");
            } else {
                user_body["pronouns"] = pronouns.clone().into();
            }
        }
        if bio != self.saved.2.trim() {
            if bio.is_empty() {
                remove.push("ProfileContent");
            } else {
                user_body["profile"] = json!({ "content": bio });
            }
        }
        if self.avatar_removed {
            remove.push("Avatar");
        }
        if self.banner_removed {
            remove.push("ProfileBackground");
        }
        user_body["remove"] = json!(remove);
        // the bot: `public`, `show_creator` and `linkChanges`
        let mut bot_body = Map::new();
        bot_body.insert("public".into(), self.public.into());
        bot_body.insert("show_creator".into(), self.creator.into());
        let mut gone = vec![];
        for (i, (key, field)) in BOT_LINKS.iter().enumerate() {
            let before = self.saved_links[i].trim();
            let after = links[i].trim();
            if before == after {
                continue;
            }
            if after.is_empty() {
                gone.push(Value::String((*field).to_owned()));
            } else {
                bot_body.insert((*key).to_owned(), Value::String(after.to_owned()));
            }
        }
        if !gone.is_empty() {
            bot_body.insert("remove".into(), Value::Array(gone));
        }
        let (avatar_pick, banner_pick) = (self.avatar_pick.clone(), self.banner_pick.clone());
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let bot = self.bot_id.clone();
        self.busy = true;
        cx.notify();
        // say so calmly instead of a silent wait
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1500))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    if v.busy {
                        v.waiting = true;
                        cx.notify();
                    }
                });
            },
        )
        .detach();
        let bot_body = Value::Object(bot_body);
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                if profile_dirty {
                    let mut body = user_body;
                    for (path, tag) in [(avatar_pick, "avatars"), (banner_pick, "backgrounds")] {
                        let Some(path) = path else { continue };
                        let bytes = std::fs::read(&path)
                            .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                        let filename = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "image.png".into());
                        let mime = crate::ui::settings::server::role_editor::mime_of(&filename);
                        let id = api.upload(&base, tag, &filename, &bytes, mime).await?;
                        if tag == "avatars" {
                            body["avatar"] = id.into();
                        } else {
                            if !body["profile"].is_object() {
                                body["profile"] = json!({});
                            }
                            body["profile"]["background"] = id.into();
                        }
                    }
                    api.edit_user_json(&bot, &body).await?;
                }
                api.edit_bot(&bot, &bot_body).await
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                this.waiting = false;
                match r {
                    Ok(answer) => {
                        this.saved = (name, pronouns, bio);
                        this.saved_links = links.iter().map(|l| l.trim().to_owned()).collect();
                        this.touched_links = vec![false; BOT_LINKS.len()];
                        this.saved_public = this.public;
                        this.saved_creator = this.creator;
                        this.avatar_pick = None;
                        this.banner_pick = None;
                        this.avatar_removed = false;
                        this.banner_removed = false;
                        // the bot comes flattened next to its user
                        if let Some(user) = answer.get("user").filter(|u| u.is_object()) {
                            this.user = user.clone();
                        }
                        this.load(cx);
                        (this.on_saved)(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// The account's own picture, or the pack's face (`withDefaultAvatar`).
    fn avatar_url(&self, cx: &gpui::App) -> (Option<String>, bool) {
        let own = if self.avatar_removed {
            None
        } else {
            self.user
                .get("avatar")
                .filter(|a| !a.is_null())
                .and_then(|a| kit::file_url_of(self.state.read(cx), a, "avatars"))
        };
        let has = own.is_some();
        (
            Some(own.unwrap_or_else(|| crate::ui::avatar::default_avatar_for(&self.bot_id))),
            has,
        )
    }

    /// "Change bot name", then the page shows the new one everywhere.
    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let done: super::super::super::modals::bots::OnDone = Rc::new(move |_, cx| {
            let _ = this.update(cx, |v, cx| {
                v.load(cx);
                (v.on_saved)(cx);
            });
        });
        super::super::super::modals::bots::open_edit_bot_username(
            window,
            cx,
            &self.state,
            &self.bot_id,
            Some(done),
        );
    }

    /// `dev general-*` (debug): fill a field or press a button.
    pub fn dev(
        &mut self,
        cmd: &str,
        arg: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match cmd {
            "general-rename" => self.rename(window, cx),
            "general-name" => self
                .display_name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "general-pronouns" => self
                .pronouns
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "general-bio" => {
                self.pending_bio = None;
                self.bio
                    .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx));
            }
            "general-link" => {
                let (i, v) = arg.split_once(' ').unwrap_or((arg, ""));
                let Some(f) = i
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.links.get(i).cloned())
                else {
                    return true;
                };
                f.update(cx, |s, cx| s.set_value(v.to_owned(), window, cx));
            }
            "general-public" => self.public = !self.public,
            "general-creator" => self.creator = !self.creator,
            "general-avatar" => {
                self.avatar_pick = Some(std::path::PathBuf::from(arg));
                self.avatar_removed = false;
            }
            "general-avatar-remove" => {
                self.avatar_pick = None;
                self.avatar_removed = true;
            }
            "general-save" => self.save(cx),
            "general-reset" => self.reset(window, cx),
            "general-edit" => {
                let what = match arg {
                    "pronouns" => Editing::Pronouns,
                    "bio" => Editing::Bio,
                    _ => Editing::Name,
                };
                self.edit(what, window, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }
}

/// `Inline`: text on the card that turns into a field when clicked.
fn inline(id: &'static str, small: bool) -> gpui::Stateful<gpui::Div> {
    let (m, pad_x, pad_y) = if small { (4., 3., 0.) } else { (6., 5., 1.) };
    div()
        .id(id)
        .mx(px(-m))
        .px(px(pad_x))
        .py(px(pad_y))
        .border_1()
        .border_color(gpui::transparent_black())
        .rounded(px(6.))
        .cursor(gpui::CursorStyle::IBeam)
        .hover(|d| d.border_color(border_strong()))
}

impl Render for GeneralTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(n) = self.pending_name.take() {
            let username = self.username.clone();
            self.display_name.update(cx, |s, cx| {
                s.set_placeholder(username, window, cx);
                s.set_value(n, window, cx);
            });
        }
        if let Some(b) = self.pending_bio.take() {
            self.bio.update(cx, |s, cx| s.set_value(b, window, cx));
        }
        if let Some(values) = self.pending_links.take() {
            for (i, (f, v)) in self.links.clone().iter().zip(values).enumerate() {
                if !self.touched_links[i] {
                    f.update(cx, |s, cx| s.set_value(v, window, cx));
                }
            }
            // setting a value is not the person's change
            self.touched_links = vec![false; BOT_LINKS.len()];
        }
        let p = colors(cx);
        let rtl = is_rtl();
        let dirty = self.dirty(cx);
        let tag = zrzur_logic::common::user_tag::user_tag(Some(self.discriminator.as_str()), false);
        let (typed, pronouns, bio) = self.values(cx);
        let shown = if typed.is_empty() {
            self.username.clone()
        } else {
            typed
        };
        let (avatar_url, own_avatar) = self.avatar_url(cx);
        let banner_src: Option<gpui::ImageSource> =
            match (&self.banner_pick, &self.banner_url, self.banner_removed) {
                (Some(path), _, _) => Some(path.clone().into()),
                (None, Some(url), false) => Some(SharedString::from(url.clone()).into()),
                _ => None,
            };
        let banner_img = |w: f32, h: f32| {
            banner_src.clone().map(|src| {
                img(src)
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            })
        };

        // ---- Images (`MediaRow` x2)
        let media_text = |title: String, lines: Vec<String>| {
            let mut col = v_flex().flex_1().min_w_0().gap(px(2.)).child(text(
                title,
                14.,
                20.,
                FontWeight::MEDIUM,
                p.fg_primary,
            ));
            for l in lines {
                // "512 × 512 px · up to 4 MB" mixes directions: laid out by `BidiText`
                col = col.child(
                    kit::start(div())
                        .min_w_0()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(p.fg_muted)
                        .child(super::para(l)),
                );
            }
            col
        };
        let slot = |w: f32, h: f32, round: bool, filled: Option<gpui::AnyElement>| {
            let filled_now = filled.is_some();
            div()
                .w(px(w))
                .h(px(h))
                .flex_none()
                .overflow_hidden()
                .when(round, |d| d.rounded_full())
                .when(!round, |d| d.rounded(px(crate::ui::kit::shape::field())))
                .bg(p.bg_input)
                .border_1()
                .border_color(border_strong())
                .when(!filled_now, |d| d.border_dashed())
                .flex()
                .items_center()
                .justify_center()
                .children(filled)
                .when(!filled_now, |d| {
                    d.child(Icon::new(L::Upload).size(px(20.)).text_color(p.fg_muted))
                })
        };
        let s = self.state.read(cx);
        let size_line = |key: &str, tag: &str| {
            let size = crate::ui::settings::server::layout::human_size(
                crate::ui::settings::server::layout::upload_limit(s, tag),
            );
            zrzur_i18n::t_args(key, &[("0", zrzur_i18n::Arg::Str(size.into()))])
        };
        let has_avatar = self.avatar_pick.is_some() || own_avatar;
        let has_banner = banner_src.is_some();
        let remove_btn =
            |id: &'static str, label: String| parts::button(&p, id, label, Variant::Text);
        let images =
            section(t("Images")).child(
                v_flex()
                    .child(
                        hrow()
                            .p(px(14.))
                            .gap(px(16.))
                            .items_center()
                            .child(
                                hrow()
                                    .w(px(176.))
                                    .flex_none()
                                    .gap(px(8.))
                                    .items_center()
                                    .child(
                                        div()
                                            .id("dev-avatar-slot")
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.pick(false, window, cx)
                                            }))
                                            .child(slot(
                                                72.,
                                                72.,
                                                true,
                                                match &self.avatar_pick {
                                                    Some(path) => Some(
                                                        img(path.clone())
                                                            .size(px(72.))
                                                            .rounded_full()
                                                            .object_fit(ObjectFit::Cover)
                                                            .into_any_element(),
                                                    ),
                                                    None => own_avatar.then(|| {
                                                        crate::ui::avatar::avatar(
                                                            avatar_url.clone(),
                                                            72.,
                                                            &p,
                                                            None,
                                                        )
                                                    }),
                                                },
                                            )),
                                    )
                                    .when(has_avatar, |d| {
                                        d.child(
                                            remove_btn(
                                                "dev-avatar-remove",
                                                t("Remove avatar").into_owned(),
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.avatar_pick = None;
                                                    this.avatar_removed = true;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                    }),
                            )
                            .child(media_text(
                                t("Avatar").into_owned(),
                                vec![size_line("512 × 512 px · up to {0}", "avatars")],
                            )),
                    )
                    .child(
                        hrow()
                            .p(px(14.))
                            .gap(px(16.))
                            .items_center()
                            .border_t_1()
                            .border_color(parts::border_subtle())
                            .child(
                                v_flex()
                                    .w(px(176.))
                                    .flex_none()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .id("dev-banner-slot")
                                            .cursor_pointer()
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.pick(true, window, cx)
                                            }))
                                            .child(slot(
                                                56. * 680. / 240.,
                                                56.,
                                                false,
                                                banner_img(56. * 680. / 240., 56.),
                                            )),
                                    )
                                    .when(has_banner, |d| {
                                        d.child(
                                            div().child(
                                                remove_btn(
                                                    "dev-banner-remove",
                                                    t("Remove banner").into_owned(),
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.banner_pick = None;
                                                    this.banner_removed = true;
                                                    cx.notify();
                                                })),
                                            ),
                                        )
                                    }),
                            )
                            .child(media_text(
                                t("Banner").into_owned(),
                                vec![
                                    size_line("680 × 240 px · up to {0}", "backgrounds"),
                                    t("A GIF or animated WebP plays.").into_owned(),
                                ],
                            )),
                    ),
            );

        // ---- Account (attached to the form)
        // the tag as everywhere else: `#0000` is not shown
        let handle = format!("{}{tag}", self.username);
        let renamer = cx.entity().downgrade();
        let account = section(t("Account"))
            .row(
                row("developers-username", t("Username"))
                    .icon(L::AtSign)
                    .description(handle)
                    .navigational()
                    .on_click(move |window, cx| {
                        let _ = renamer.update(cx, |v, cx| v.rename(window, cx));
                    }),
            )
            .row({
                let this = cx.entity().downgrade();
                let this2 = this.clone();
                row("developers-public", t("Public bot"))
                    .icon(L::Globe)
                    .description(kit::says(t(
                        "Anyone can add it to their servers. When off, only you can.",
                    )))
                    .on_click(move |_, cx| {
                        let _ = this2.update(cx, |v, cx| {
                            v.public = !v.public;
                            cx.notify();
                        });
                    })
                    .control(parts::toggle(
                        &p,
                        "developers-public-toggle",
                        self.public,
                        move |on, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                v.public = on;
                                cx.notify();
                            });
                        },
                    ))
            })
            .row({
                let this = cx.entity().downgrade();
                let this2 = this.clone();
                row("developers-creator", t("Show your name on the bot's page"))
                    .icon(L::User)
                    .on_click(move |_, cx| {
                        let _ = this2.update(cx, |v, cx| {
                            v.creator = !v.creator;
                            cx.notify();
                        });
                    })
                    .control(parts::toggle(
                        &p,
                        "developers-creator-toggle",
                        self.creator,
                        move |on, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                v.creator = on;
                                cx.notify();
                            });
                        },
                    ))
            });

        // ---- Links (`LinkGrid`: two columns when they fit)
        let labels = [
            t("Privacy policy"),
            t("Terms of service"),
            t("Website"),
            t("Support"),
        ];
        let helps = [
            t("What data the bot keeps, why and for how long."),
            t("The rules for using the bot."),
            t("A page or documentation about the bot."),
            t("Where people get help, e.g. a support server."),
        ];
        let values = self.link_values(cx);
        let mut grid = hrow().flex_wrap().gap(px(16.)).items_start();
        for (i, f) in self.links.iter().enumerate() {
            let err = link_problem(&values[i]);
            grid = grid.child(
                v_flex()
                    .flex_basis(px(240.))
                    .flex_grow(1.)
                    .min_w(px(240.))
                    .gap(px(6.))
                    .child(super::super::super::modals::frame::text_field(
                        window,
                        cx,
                        Some(labels[i].to_string().into()),
                        f,
                        None,
                    ))
                    .child(match err {
                        Some(e) => {
                            super::super::super::modals::frame::helper(&p, e).text_color(p.error)
                        }
                        None => {
                            super::super::super::modals::frame::helper(&p, helps[i].to_string())
                        }
                    }),
            );
        }
        let links = section(t("Links"))
            .description(kit::says(t(
                "Shown on the bot's page. You can change them at any time, also during and after verification. On a verified bot the team is told about changed links and may look again.",
            )))
            .child(v_flex().p(px(16.)).gap(px(18.)).child(grid));

        // ---- SaveBar
        let save_bar = (dirty || self.busy || self.error.is_some()).then(|| {
            let words = match &self.error {
                Some(e) => hrow()
                    .items_center()
                    .gap(px(8.))
                    .child(Icon::new(L::CircleAlert).size(px(18.)).text_color(p.error))
                    .child(text(e.clone(), 14., 20., FontWeight::NORMAL, p.error)),
                None if self.waiting => hrow().child(text(
                    t("Saving… one moment."),
                    14.,
                    20.,
                    FontWeight::NORMAL,
                    p.fg_secondary,
                )),
                None => hrow().child(text(
                    t("Unsaved changes"),
                    14.,
                    20.,
                    FontWeight::NORMAL,
                    p.fg_secondary,
                )),
            };
            hrow()
                .items_center()
                .gap(px(8.))
                .py(px(10.))
                .when(!rtl, |d| d.pl(px(16.)).pr(px(10.)))
                .when(rtl, |d| d.pr(px(16.)).pl(px(10.)))
                .rounded(px(10.))
                .border_1()
                .border_color(parts::card_border())
                .bg(popover_bg())
                .child(div().flex_1().min_w_0().child(words))
                .child(
                    parts::button(&p, "developers-general-reset", t("Reset"), Variant::Text)
                        .when(self.busy, |d| d.opacity(0.5))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if !this.busy {
                                this.reset(window, cx);
                            }
                        })),
                )
                .child(
                    parts::button(
                        &p,
                        "developers-general-save",
                        if self.busy {
                            t("Saving…")
                        } else {
                            t("Save changes")
                        },
                        Variant::Filled,
                    )
                    .when(self.busy || !dirty, |d| d.opacity(0.5))
                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                )
        });

        let column = v_flex()
            .flex_1()
            .min_w(px(360.))
            .gap(px(24.))
            .child(images.render(&p))
            .child(account.render(&p))
            .child(links.render(&p))
            .children(save_bar);

        // ---- the profile card, edited in place
        let editing = self.editing;
        let name_el = if editing == Some(Editing::Name) {
            // (lane inputs) the app's one field look
            div()
                .mx(px(-10.))
                .font_weight(FontWeight(650.))
                .child(crate::ui::kit::text_field::input_field(
                    "dev-edit-name",
                    &self.display_name,
                    crate::ui::kit::text_field::FieldLook::default()
                        .height(34.)
                        .text_size(18.),
                    false,
                    window,
                    cx,
                ))
                .into_any_element()
        } else {
            inline("dev-card-name", false)
                .on_click(cx.listener(|this, _, window, cx| this.edit(Editing::Name, window, cx)))
                .child(
                    kit::auto_dir(&shown)
                        .text_size(px(18.))
                        .line_height(px(24.))
                        .font_weight(FontWeight(650.))
                        .text_color(p.fg_primary),
                )
                .into_any_element()
        };
        let pronoun_el = if editing == Some(Editing::Pronouns) {
            div()
                .mx(px(-10.))
                .w(px(170.))
                .child(crate::ui::kit::text_field::input_field(
                    "dev-edit-pronouns",
                    &self.pronouns,
                    crate::ui::kit::text_field::FieldLook::default()
                        .height(28.)
                        .text_size(13.),
                    false,
                    window,
                    cx,
                ))
                .into_any_element()
        } else {
            let empty = pronouns.is_empty();
            inline("dev-card-pronouns", true)
                .on_click(
                    cx.listener(|this, _, window, cx| this.edit(Editing::Pronouns, window, cx)),
                )
                .child(
                    text(
                        if empty {
                            t("e.g. she/her, they/them").into_owned()
                        } else {
                            pronouns
                        },
                        13.,
                        18.,
                        FontWeight::NORMAL,
                        if empty { p.fg_muted } else { p.fg_secondary },
                    )
                    .when(empty, |d| d.italic()),
                )
                .into_any_element()
        };
        let bio_el = if editing == Some(Editing::Bio) {
            div()
                .mx(px(-14.))
                .child(crate::ui::kit::text_field::textarea_field(
                    "dev-edit-bio",
                    &self.bio,
                    crate::ui::kit::text_field::FieldLook::default()
                        .height(60.)
                        .text_size(13.),
                    window,
                    cx,
                ))
                .into_any_element()
        } else {
            let empty = bio.is_empty();
            inline("dev-card-bio", false)
                .on_click(cx.listener(|this, _, window, cx| this.edit(Editing::Bio, window, cx)))
                .child(if empty {
                    text(
                        t("Something cool about me...").into_owned(),
                        13.,
                        19.,
                        FontWeight::NORMAL,
                        p.fg_muted,
                    )
                    .into_any_element()
                } else {
                    let doc = zrzur_markdown::parse(&bio);
                    let ctx = crate::ui::markdown::Ctx {
                        store: &self.state.read(cx).store,
                        server: None,
                        p: &p,
                        key: "developers-bio",
                    };
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(p.fg_primary)
                        .child(crate::ui::markdown::render(&ctx, &doc))
                        .into_any_element()
                })
                .into_any_element()
        };
        let gradient = linear_gradient(
            120.,
            linear_color_stop(gpui::rgb(0x591A3B), 0.),
            linear_color_stop(gpui::rgb(0x261323), 1.),
        );
        let banner_h = 338. * 240. / 680.;
        // a pencil on the banner and the picture, on hover (`EditHint`)
        let hint = |small: bool| {
            div()
                .absolute()
                .when(!small, |d| d.top(px(8.)))
                .when(small, |d| d.bottom(px(4.)))
                .when(rtl, |d| d.left(px(if small { 4. } else { 8. })))
                .when(!rtl, |d| d.right(px(if small { 4. } else { 8. })))
                .size(px(if small { 24. } else { 28. }))
                .rounded(px(6.)) // (lane buttons) no icon in a circle
                .bg(gpui::rgba(0x0000008C))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(L::Pencil)
                        .size(px(if small { 14. } else { 16. }))
                        .text_color(gpui::white()),
                )
        };
        let card = v_flex()
            .w_full()
            .rounded(px(crate::ui::kit::shape::menu()))
            .overflow_hidden()
            .border_1()
            .border_color(parts::border_subtle())
            .bg(popover_bg())
            .child(
                div()
                    .id("dev-card-banner")
                    .group("dev-card-banner")
                    .relative()
                    .w_full()
                    .h(px(banner_h))
                    .overflow_hidden()
                    .bg(gradient)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, window, cx| this.pick(true, window, cx)))
                    .children(banner_img(338., banner_h))
                    .child(
                        hint(false)
                            .opacity(0.)
                            .group_hover("dev-card-banner", |d| d.opacity(1.)),
                    ),
            )
            .child(
                v_flex()
                    .px(px(16.))
                    .pb(px(16.))
                    .when(rtl, |d| d.items_end())
                    .child(
                        div()
                            .id("dev-card-avatar")
                            .group("dev-card-avatar")
                            .relative()
                            .when(!rtl, |d| d.self_start())
                            .when(rtl, |d| d.self_end())
                            .mt(px(-40.))
                            .mb(px(8.))
                            .p(px(4.))
                            .rounded_full()
                            .bg(popover_bg())
                            .cursor_pointer()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.pick(false, window, cx)),
                            )
                            .child(match &self.avatar_pick {
                                Some(path) => img(path.clone())
                                    .size(px(80.))
                                    .rounded_full()
                                    .object_fit(ObjectFit::Cover)
                                    .into_any_element(),
                                None => crate::ui::avatar::avatar(avatar_url, 80., &p, None),
                            })
                            .child(
                                hint(true)
                                    .opacity(0.)
                                    .group_hover("dev-card-avatar", |d| d.opacity(1.)),
                            ),
                    )
                    .child(name_el)
                    .child(
                        hrow()
                            .items_center()
                            // the handle is one Latin word: never mirrored (`<bdi>`)
                            .child(
                                gpui_component::h_flex() // ltr-ok: bdi handle, one Latin word
                                    .child(text(
                                        self.username.clone(),
                                        13.,
                                        18.,
                                        FontWeight::NORMAL,
                                        p.fg_secondary,
                                    ))
                                    .when(!tag.is_empty(), |d| {
                                        d.child(text(
                                            tag.clone(),
                                            13.,
                                            18.,
                                            FontWeight::NORMAL,
                                            p.fg_muted,
                                        ))
                                    }),
                            )
                            .child(text("·", 13., 18., FontWeight::NORMAL, p.fg_muted).mx(px(6.)))
                            .child(pronoun_el),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(1.))
                            .mt(px(14.))
                            .mb(px(12.))
                            .bg(parts::border_subtle()),
                    )
                    .child(
                        text(
                            t("About me"),
                            12.,
                            18.,
                            FontWeight::SEMIBOLD,
                            p.fg_secondary,
                        )
                        .mb(px(4.)),
                    )
                    .child(div().w_full().child(bio_el)),
            );
        let aside = v_flex().w(px(340.)).flex_none().gap(px(8.)).child(card);
        hrow().items_start().gap(px(24.)).child(column).child(aside)
    }
}
