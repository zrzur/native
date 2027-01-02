//! Profile → Edit profile, ported from the web's
//! `settings/user/profile/UserProfileEditor.tsx` (`Layout`, `Sections`:
//! Username, Images, Look; the save bar) beside the profile preview card.
//! With the card shown the web hides the About section: the display name,
//! pronouns and bio are edited on the card itself (`Inline`, `InlineField`,
//! `InlineArea`). They save via `edit_me`.

use gpui::{
    AppContext, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    StyledImage, Subscription, Window, div, img, linear_color_stop, linear_gradient,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, Sizable as _,
    input::{InputEvent, InputState, RopeExt as _, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, section, text};
use crate::state::AppState;
use crate::ui::avatar::{avatar, avatar_on, presence_of, user_avatar};
use crate::ui::profile::{looks, tone};
use crate::ui::{api_call, colors, is_rtl};

#[derive(Clone, Copy, PartialEq)]
enum Editing {
    Name,
    Pronouns,
    Bio,
}

/// What saving does to the bio
#[derive(Clone, Copy, PartialEq, Debug)]
enum Bio {
    Keep,
    Write,
    Remove,
}

/// `known`: the saved bio was loaded into the field. Before that an empty
/// field means nothing: saving the name then took the bio off the profile.
fn bio_change(known: bool, written: &str, saved: &str) -> Bio {
    match written.trim() {
        w if !known || w == saved.trim() => Bio::Keep,
        "" => Bio::Remove,
        _ => Bio::Write,
    }
}

pub struct ProfilePage {
    state: Entity<AppState>,
    display_name: Entity<InputState>,
    pronouns: Entity<InputState>,
    bio: Entity<TextareaState>,
    /// what was saved, to tell a change (`editGroup.isDirty`)
    saved: (String, String, String),
    editing: Option<Editing>,
    /// the bio from the server, put into the field at the next frame
    pending_bio: Option<String>,
    /// the saved bio and banner are here: before that an empty bio means
    /// nothing, and Save must not send it (it took the saved bio off)
    ready: bool,
    /// they could not be loaded
    failed: bool,
    /// When the worn frame's file arrived (its clock)
    frame_clock: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
    busy: bool,
    error: Option<String>,
    /// A new avatar and banner, cropped, uploaded on Save (`cropProcess`)
    avatar_pick: Option<std::path::PathBuf>,
    banner_pick: Option<std::path::PathBuf>,
    /// the saved banner's address
    banner_url: Option<String>,
    /// Profile sections and links under the editor (`ProfileExtras`)
    extras: Entity<super::profile_extras::ProfileExtras>,
    /// The server tag you wear (`ServerTagSetting`), after the links
    server_tag: Entity<super::server_tag_wear::ServerTagWear>,
    /// Look and Profile theme (`LookShelf`, `StyleEditors`)
    look: Entity<super::profile_look::ProfileLook>,
    _subs: Vec<Subscription>,
    _look_sub: Subscription,
}

/// `--z-bg-popover`: the card's colour, and the ring round its picture
fn popover_bg() -> gpui::Hsla {
    crate::ui::frame::tok::current().bg_popover
}

/// `--z-border-strong`
fn border_strong() -> gpui::Hsla {
    crate::ui::frame::tok::current().border_strong
}

impl ProfilePage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (name, said_pronouns, username) = {
            let s = state.read(cx);
            let me = s.store.me();
            (
                me.and_then(|u| u.display_name.clone()).unwrap_or_default(),
                me.and_then(|u| u.pronouns.clone()).unwrap_or_default(),
                me.map(|u| u.username.clone()).unwrap_or_default(),
            )
        };
        let display_name = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(name.clone())
                .placeholder(username)
        });
        let pronouns = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(said_pronouns.clone())
                .placeholder(t("e.g. she/her, they/them").into_owned())
        });
        let bio = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                // as tall as its words: opening it moves nothing
                .auto_grow(1, 12)
                .placeholder(t("Something cool about me...").into_owned())
        });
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
        let subs = vec![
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
        let extras = cx.new(|cx| super::profile_extras::ProfileExtras::new(state.clone(), cx));
        let server_tag = cx.new(|cx| super::server_tag_wear::ServerTagWear::new(state.clone(), cx));
        let look = cx.new(|cx| super::profile_look::ProfileLook::new(state.clone(), cx));
        let look_sub = cx.observe(&look, |_, _, cx| cx.notify());
        let mut page = Self {
            avatar_pick: None,
            banner_pick: None,
            banner_url: None,
            extras,
            server_tag,
            look,
            state,
            display_name,
            pronouns,
            bio,
            saved: (name, said_pronouns, String::new()),
            editing: None,
            pending_bio: None,
            ready: false,
            failed: false,
            frame_clock: Default::default(),
            busy: false,
            error: None,
            _subs: subs,
            _look_sub: look_sub,
        };
        page.load_bio(cx);
        // debug builds: `ZRZUR_DEV_SAVE=1` presses Save once the page is up
        // (lane profilex: the look save test)
        #[cfg(debug_assertions)]
        if std::env::var("ZRZUR_DEV_SAVE").is_ok_and(|v| v == "1") {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let _ = this.update_in(cx, |this, window, cx| {
                    log::info!("dev save: dirty={}", this.dirty(cx));
                    this.save(&ClickEvent::default(), window, cx)
                });
            })
            .detach();
        }
        page
    }

    /// The bio lives on the profile (`GET /users/@me/profile`).
    fn load_bio(&mut self, cx: &mut Context<Self>) {
        let Some(me) = self.state.read(cx).store.me().map(|u| u.id.clone()) else {
            return;
        };
        // a profile seen before shows at once, as the profile card does
        crate::ui::profile::warm::restore(&self.state, cx);
        if !self.ready
            && let Some(profile) = crate::ui::profile::cached_profile(&me)
        {
            self.take_profile(&profile, cx);
        }
        self.failed = false;
        let who = me.clone();
        let asked_by = crate::ui::profile::warm::asker(&self.state, cx);
        api_call(
            &self.state,
            cx,
            move |api| async move { api.profile(&who).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(profile) => {
                        crate::ui::profile::warm::keep(
                            &this.state,
                            asked_by.as_deref(),
                            &me,
                            &profile,
                            cx,
                        );
                        this.take_profile(&profile, cx);
                    }
                    Err(_) => this.failed = !this.ready,
                }
                cx.notify();
            },
        );
    }

    /// The saved banner and bio; a bio being written now stays.
    fn take_profile(&mut self, profile: &v0::UserProfile, cx: &mut Context<Self>) {
        self.banner_url = profile
            .background
            .as_ref()
            .and_then(|f| crate::ui::avatar::file_url(self.state.read(cx), f));
        let content = profile.content.clone().unwrap_or_default();
        let written =
            self.pending_bio.is_none() && self.bio.read(cx).value().trim() != self.saved.2.trim();
        if !self.ready || !written {
            self.pending_bio = Some(content.clone());
        }
        self.saved.2 = content;
        self.ready = true;
    }

    fn username(&self, cx: &Context<Self>) -> String {
        self.state
            .read(cx)
            .store
            .me()
            .map(|u| u.username.clone())
            .unwrap_or_default()
    }

    fn values(&self, cx: &Context<Self>) -> (String, String, String) {
        let name = self.display_name.read(cx).value().trim().to_owned();
        // the username stands in the field of somebody without a display
        // name (see `edit`); left as it is, it is none
        let none = self.saved.0.trim().is_empty() && self.username(cx) == name;
        (
            if none { String::new() } else { name },
            self.pronouns.read(cx).value().trim().to_owned(),
            self.bio.read(cx).value().trim().to_owned(),
        )
    }

    fn dirty(&self, cx: &Context<Self>) -> bool {
        let (n, p, b) = self.values(cx);
        (n.as_str(), p.as_str()) != (self.saved.0.trim(), self.saved.1.trim())
            || bio_change(self.ready && self.pending_bio.is_none(), &b, &self.saved.2) != Bio::Keep
            || self.avatar_pick.is_some()
            || self.banner_pick.is_some()
            || self.look.read(cx).dirty()
    }

    /// Picks a picture, crops it (`CropOptions::avatar` / `profile_banner`)
    /// and keeps it for Save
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
        let max = super::server::layout::upload_limit(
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
                            } else {
                                this.avatar_pick = Some(path);
                            }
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
        // the name the card shows is the one to change, never an empty field
        if what == Editing::Name && self.display_name.read(cx).value().trim().is_empty() {
            let name = self.username(cx);
            self.display_name
                .update(cx, |s, cx| s.set_value(name, window, cx));
        }
        // to write on where the text ends, not in front of it
        macro_rules! at_the_end {
            ($field:expr) => {
                $field.update(cx, |s, cx| {
                    let end = s.text().offset_to_position(s.text().len());
                    s.set_cursor_position(end, window, cx);
                })
            };
        }
        match what {
            Editing::Name => at_the_end!(self.display_name),
            Editing::Pronouns => at_the_end!(self.pronouns),
            Editing::Bio => at_the_end!(self.bio),
        }
        cx.notify();
    }

    fn reset(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (n, p, b) = self.saved.clone();
        self.display_name
            .update(cx, |s, cx| s.set_value(n, window, cx));
        self.pronouns.update(cx, |s, cx| s.set_value(p, window, cx));
        self.bio.update(cx, |s, cx| s.set_value(b, window, cx));
        self.error = None;
        self.editing = None;
        self.avatar_pick = None;
        self.banner_pick = None;
        self.look.update(cx, |l, cx| l.reset(cx));
        cx.notify();
    }

    fn save(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.dirty(cx) {
            return;
        }
        let (name, pronouns, bio) = self.values(cx);
        let mut remove = vec![];
        if name.is_empty() {
            remove.push("DisplayName");
        }
        if pronouns.is_empty() {
            remove.push("Pronouns");
        }
        let known = self.ready && self.pending_bio.is_none();
        let bio_change = bio_change(known, &bio, &self.saved.2);
        if bio_change == Bio::Remove {
            remove.push("ProfileContent");
        }
        let mut body = serde_json::json!({ "remove": remove });
        if !name.is_empty() {
            body["display_name"] = name.clone().into();
        }
        if !pronouns.is_empty() {
            body["pronouns"] = pronouns.clone().into();
        }
        if bio_change == Bio::Write {
            body["profile"] = serde_json::json!({ "content": bio });
        }
        // `sendableStyle`: the whole look; an empty one takes it off
        if self.look.read(cx).dirty() {
            body["style"] = self.look.read(cx).sendable();
        }
        let (avatar_pick, banner_pick) = (self.avatar_pick.clone(), self.banner_pick.clone());
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        self.busy = true;
        self.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut body = body;
                // a picked picture is uploaded first (`avatars`, `backgrounds`)
                for (path, tag) in [(avatar_pick, "avatars"), (banner_pick, "backgrounds")] {
                    let Some(path) = path else { continue };
                    let bytes = std::fs::read(&path)
                        .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                    let filename = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "image.png".into());
                    let mime = super::server::role_editor::mime_of(&filename);
                    let id = api.upload(&base, tag, &filename, &bytes, mime).await?;
                    if tag == "avatars" {
                        body["avatar"] = id.into();
                    } else {
                        if !body["profile"].is_object() {
                            body["profile"] = serde_json::json!({});
                        }
                        body["profile"]["background"] = id.into();
                    }
                }
                let data: v0::DataEditUser = serde_json::from_value(body)
                    .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                api.edit_me(&data).await
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(user) => {
                        log::info!(
                            "profile saved; style now {:?}",
                            user.style.as_ref().map(|s| (
                                &s.name_font,
                                &s.name_colour,
                                &s.name_effect,
                                &s.decoration
                            ))
                        );
                        this.saved.0 = name;
                        this.saved.1 = pronouns;
                        if known {
                            this.saved.2 = bio;
                        }
                        this.banner_pick = None;
                        this.avatar_pick = None;
                        this.load_bio(cx);
                        this.look.update(cx, |l, cx| l.saved_now(cx));
                        this.state.update(cx, |s, cx| {
                            s.store.upsert_user(user);
                            cx.notify();
                        });
                    }
                    Err(e) => {
                        log::warn!("profile save failed: {e}");
                        this.error = Some(e)
                    }
                }
                cx.notify();
            },
        );
    }
}

/// `Inline`: text on the card that turns into a field when clicked; a
/// strong-border ring on hover (the 1px border stands in for the inset
/// shadow, so the padding is one less).
fn inline(id: &'static str, small: bool) -> gpui::Stateful<gpui::Div> {
    inline_box(id, small)
        .border_color(gpui::transparent_black())
        .hover(|d| d.border_color(border_strong()))
}

/// The measures of [`inline`] and [`in_place`]: one box for both
fn inline_box(id: &'static str, small: bool) -> gpui::Stateful<gpui::Div> {
    let (m, pad_x, pad_y) = if small { (4., 3., 0.) } else { (6., 5., 1.) };
    div()
        .id(id)
        .mx(px(-m))
        .px(px(pad_x))
        .py(px(pad_y))
        .border_1()
        .rounded(px(6.))
        .cursor(gpui::CursorStyle::IBeam)
}

/// The same place while it is written in: see-through, so the profile's own
/// colours stay, with a thin line in the text's colour round it. Nothing
/// moves, because the measures are those of [`inline`].
fn in_place(id: &'static str, small: bool, ink: gpui::Hsla) -> gpui::Stateful<gpui::Div> {
    inline_box(id, small)
        .border_color(ink.opacity(0.4))
        .text_color(ink)
}

/// The text box inside [`in_place`], in `ink`, without a look or a padding of
/// its own (the smallest size has none), and as high as the line it stands
/// for: the card must not grow under the pointer.
fn on_card(state: &Entity<InputState>, size: f32, line: f32, ink: gpui::Hsla) -> gpui::Div {
    div().h(px(line)).child(
        gpui_component::input::Input::new(state)
            .xsmall()
            .appearance(false)
            .w_full()
            .h(px(line))
            .p_0()
            .text_size(px(size))
            .line_height(px(line))
            .text_color(ink),
    )
}

impl Render for ProfilePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(b) = self.pending_bio.take() {
            self.bio.update(cx, |s, cx| s.set_value(b, window, cx));
        }
        let p = colors(cx);
        let rtl = is_rtl();
        let dirty = self.dirty(cx);
        let s = self.state.read(cx);
        let me = s.store.me();
        let username = me.map(|u| u.username.clone()).unwrap_or_default();
        let tag = me
            .map(|u| zrzur_logic::common::user_tag::user_tag(Some(u.discriminator.as_str()), false))
            .unwrap_or_default();
        let handle = format!("{username}{tag}");
        let (typed, pronouns, bio) = self.values(cx);
        let shown = if typed.is_empty() {
            username.clone()
        } else {
            typed
        };
        let own_avatar = me.is_some_and(|u| u.avatar.is_some());
        // the banner picked now, else the saved one
        let banner_src: Option<gpui::ImageSource> = match (&self.banner_pick, &self.banner_url) {
            (Some(path), _) => Some(path.clone().into()),
            (None, Some(url)) => Some(SharedString::from(url.clone()).into()),
            _ => None,
        };
        // a picture is not cut by its box's corners: it needs its own
        let banner_img = |w: f32, h: f32, corner: gpui::Pixels| {
            banner_src.clone().map(|src| {
                img(src)
                    .w(px(w))
                    .h(px(h))
                    .rounded(corner)
                    .object_fit(ObjectFit::Cover)
                    .into_any_element()
            })
        };
        let my_avatar = me.and_then(|u| user_avatar(s, &u.id, None));
        let presence = presence_of(&p, me);

        let st = self.state.clone();
        let username_row = parts::untitled().row(
            row("pf-username", t("Username"))
                .icon(L::AtSign)
                .description(crate::ui::tf(
                    "{0}. Change it in My Account.",
                    &[crate::ui::arg(handle.clone())],
                ))
                .navigational()
                .on_click(move |_, cx| {
                    st.update(cx, |s, cx| {
                        s.open_settings(crate::state::SettingsTarget::User("account".into()), cx)
                    })
                }),
        );

        // `MediaRow` x2: the picture slot (176 wide) and its words
        let media_text = |title: String, lines: Vec<String>| {
            let mut col = v_flex().flex_1().min_w_0().gap(px(2.)).child(text(
                title,
                14.,
                20.,
                FontWeight::MEDIUM,
                p.fg_primary,
            ));
            for l in lines {
                col = col.child(text(l, 13., 18., FontWeight::NORMAL, p.fg_muted));
            }
            col
        };
        // `ImagePreview` (empty: dashed, the upload arrow always shown)
        let slot = |w: f32, h: f32, round: bool, filled: Option<gpui::AnyElement>| {
            let filled_now = filled.is_some();
            div()
                .w(px(w))
                .h(px(h))
                .flex_none()
                .overflow_hidden()
                .when(round, |d| d.rounded_full())
                .when(!round, |d| d.rounded(px(crate::ui::kit::shape::field())))
                // a line only round an empty one: inside it the round picture
                // lost its top and bottom
                .when(!filled_now, |d| {
                    d.bg(p.bg_input)
                        .border_1()
                        .border_color(border_strong())
                        .border_dashed()
                })
                .flex()
                .items_center()
                .justify_center()
                .children(filled)
                .when(!filled_now, |d| {
                    d.child(Icon::new(L::Upload).size(px(20.)).text_color(p.fg_muted))
                })
        };
        // the number and its unit stay together in Arabic ("4 MB", not "MB 4")
        let size_line = |key: &str, size: &str| {
            zrzur_i18n::t_args(
                key,
                &[(
                    "0",
                    zrzur_i18n::Arg::Str(
                        format!(
                            "\u{2068}{}\u{2069}",
                            crate::ui::composer_files::with_unit(size.to_owned())
                        )
                        .into(),
                    ),
                )],
            )
        };
        let images = section(t("Images")).child(
            v_flex()
                .child(
                    hrow()
                        .p(px(14.))
                        .gap(px(16.))
                        .items_center()
                        .child(
                            div()
                                .id("pf-avatar-slot")
                                .w(px(176.))
                                .flex_none()
                                .flex()
                                .when(rtl, |d| d.justify_end())
                                .cursor_pointer()
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.pick(false, window, cx)),
                                )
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
                                            avatar(my_avatar.clone(), 72., &p, None)
                                                .into_any_element()
                                        }),
                                    },
                                )),
                        )
                        .child(media_text(
                            t("Avatar").into_owned(),
                            vec![size_line("512 × 512 px · up to {0}", "4 MB")],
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
                            div()
                                .id("pf-banner-slot")
                                .w(px(176.))
                                .flex_none()
                                .flex()
                                .when(rtl, |d| d.justify_end())
                                .cursor_pointer()
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.pick(true, window, cx)),
                                )
                                .child(slot(
                                    56. * 680. / 240.,
                                    56.,
                                    false,
                                    // still loading: no upload arrow over a banner that is there
                                    banner_img(
                                        56. * 680. / 240.,
                                        56.,
                                        px(crate::ui::kit::shape::field()),
                                    )
                                    .or_else(|| {
                                        (!self.ready && !self.failed)
                                            .then(|| div().size_full().into_any_element())
                                    }),
                                )),
                        )
                        .child(media_text(
                            t("Banner").into_owned(),
                            vec![
                                size_line("680 × 240 px · up to {0}", "6 MB"),
                                t("A GIF or animated WebP plays.").into_owned(),
                            ],
                        )),
                ),
        );
        // Look and Profile theme: ui/settings/profile_look.rs
        let look = self.look.clone();

        // `SaveBar`: only with a change, while saving, or after an error
        // (lane setx) the unsaved-changes guard and its nudge
        super::leave_guard::report("profile-save", dirty || self.busy);
        let save_bar = (dirty || self.busy || self.error.is_some()).then(|| {
            let words = match &self.error {
                Some(e) => {
                    text(e.clone(), 14., 20., FontWeight::NORMAL, p.error).into_any_element()
                }
                None if self.busy => text(
                    t("Saving… one moment."),
                    14.,
                    20.,
                    FontWeight::NORMAL,
                    p.fg_secondary,
                )
                .into_any_element(),
                None => super::leave_guard::nudge_text(&p).unwrap_or_else(|| {
                    text(
                        t("Unsaved changes"),
                        14.,
                        20.,
                        FontWeight::NORMAL,
                        p.fg_secondary,
                    )
                    .into_any_element()
                }),
            };
            let bar = hrow()
                .items_center()
                .gap(px(8.))
                .py(px(10.))
                .when(!rtl, |d| d.pl(px(16.)).pr(px(10.)))
                .when(rtl, |d| d.pr(px(16.)).pl(px(10.)))
                .rounded(px(10.))
                .border_1()
                .border_color(parts::card_border())
                .bg(popover_bg())
                .shadow(parts::card_lift())
                .child(div().flex_1().min_w_0().child(words))
                .child(
                    parts::button(&p, "reset-profile", t("Reset"), Variant::Text)
                        .on_click(cx.listener(Self::reset)),
                )
                .child(
                    parts::button(
                        &p,
                        "save-profile",
                        if self.busy {
                            t("Saving…")
                        } else {
                            t("Save changes")
                        },
                        Variant::Filled,
                    )
                    .when(self.busy || !dirty, |d| d.opacity(0.5))
                    .on_click(cx.listener(Self::save)),
                );
            // (lane features) `SaveBar` is `position: sticky; bottom: 16px`:
            // pinned at the window's foot while its place is below it
            super::server::layout::sticky(
                "profile-save",
                div()
                    .w_full()
                    .child(super::leave_guard::bar(&p, bar.w_full(), "profile-save")),
            )
        });

        let column = v_flex()
            .flex_1()
            .min_w(px(360.))
            .gap(px(24.))
            .child(username_row.render(&p))
            .child(images.render(&p))
            .child(look)
            .children(save_bar);

        // ---- the profile card, edited in place, in the look as it is edited
        // now: its theme, name colours, decoration and frame (web `PreviewCard`)
        let editing = self.editing;
        let style: Option<v0::UserStyle> =
            serde_json::from_value(self.look.read(cx).style().clone()).ok();
        let theme = style.as_ref().and_then(tone::of_style);
        tone::set(theme);
        let (ink, ink2, muted, line) = if theme.is_some() {
            (
                tone::fg_primary(),
                tone::ink2(),
                tone::fg_muted(),
                tone::border_subtle(),
            )
        } else {
            (
                p.fg_primary,
                p.fg_secondary,
                p.fg_muted,
                parts::border_subtle(),
            )
        };
        tone::set(None);
        let ground = theme.map_or(popover_bg(), |t| t.top);
        let name_look = {
            let mut look =
                crate::ui::profile::name_style::NameLook::of_value(self.look.read(cx).style());
            let inks = style
                .as_ref()
                .map(|st| tone::style_name_colours(st, theme.as_ref(), popover_bg()))
                .unwrap_or_default();
            if !look.inks.is_empty() && !inks.is_empty() {
                look.inks = inks.into_iter().take(look.inks.len()).collect();
                look.chosen = look.inks.clone();
            }
            look.plate = theme.is_some();
            look
        };
        let name_el = if editing == Some(Editing::Name) {
            // on the card itself: the name's own font and first colour, no box
            let (family, weight) = name_look
                .font
                .map_or((None, 650.), |f| (Some(f.family), f.weight as f32));
            let first = name_look.inks.first().copied().unwrap_or(ink);
            in_place("pf-edit-name", false, first)
                .self_stretch()
                .text_size(px(18.))
                .line_height(px(24.))
                .font_weight(FontWeight(weight))
                .when_some(family, |d, f| d.font_family(f))
                .child(on_card(&self.display_name, 18., 24., first))
                .into_any_element()
        } else {
            inline("pf-card-name", false)
                .on_click(cx.listener(|this, _, window, cx| this.edit(Editing::Name, window, cx)))
                .child(crate::ui::profile::name_style::styled_name(
                    shown,
                    name_look,
                    18.,
                    24.,
                    FontWeight(650.),
                    ink,
                ))
                .into_any_element()
        };
        let pronoun_el = if editing == Some(Editing::Pronouns) {
            in_place("pf-edit-pronouns", true, ink2)
                .flex_1()
                .min_w_0()
                .text_size(px(13.))
                .line_height(px(18.))
                .child(on_card(&self.pronouns, 13., 18., ink2))
                .into_any_element()
        } else {
            let empty = pronouns.is_empty();
            inline("pf-card-pronouns", true)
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
                        if empty { muted } else { ink2 },
                    )
                    .when(empty, |d| d.italic()),
                )
                .into_any_element()
        };
        let bio_el = if editing == Some(Editing::Bio) {
            in_place("pf-edit-bio", false, ink2)
                .text_size(px(13.))
                .line_height(px(19.))
                .child(
                    // the smallest size keeps 4 px at each side, which the text does not have
                    div().mx(px(-4.)).child(
                        gpui_component::input::Textarea::new(&self.bio)
                            .xsmall()
                            .appearance(false)
                            .w_full()
                            .p_0()
                            .text_size(px(13.))
                            .line_height(px(19.))
                            .text_color(ink2),
                    ),
                )
                .into_any_element()
        } else if self.failed {
            v_flex()
                .gap(px(8.))
                .child(text(
                    t("Couldn't load this profile."),
                    13.,
                    19.,
                    FontWeight::NORMAL,
                    muted,
                ))
                .child(hrow().child(
                    parts::button(&p, "pf-bio-retry", t("Try again"), Variant::Tonal).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.load_bio(cx);
                            cx.notify();
                        }),
                    ),
                ))
                .into_any_element()
        } else if !self.ready {
            div()
                .h(px(12.))
                .my(px(4.))
                .w(gpui::relative(0.6))
                .rounded(px(6.))
                .bg(line)
                .into_any_element()
        } else {
            let empty = bio.is_empty();
            inline("pf-card-bio", false)
                .on_click(cx.listener(|this, _, window, cx| this.edit(Editing::Bio, window, cx)))
                .child(if empty {
                    text(
                        t("Something cool about me...").into_owned(),
                        13.,
                        19.,
                        FontWeight::NORMAL,
                        muted,
                    )
                    .into_any_element()
                } else {
                    // the bio as everyone sees it: Markdown (ui/markdown.rs)
                    let doc = zrzur_markdown::parse(&bio);
                    let ctx = crate::ui::markdown::Ctx {
                        store: &self.state.read(cx).store,
                        server: None,
                        p: &p,
                        key: "settings-bio",
                    };
                    div()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(ink2)
                        .child(crate::ui::markdown::render(&ctx, &doc))
                        .into_any_element()
                })
                .into_any_element()
        };
        // color-mix(accent 32%, raised) → color-mix(accent 10%, sidebar), 120deg
        let banner = linear_gradient(
            120.,
            linear_color_stop(gpui::rgb(0x591A3B), 0.),
            linear_color_stop(gpui::rgb(0x261323), 1.),
        );
        // the frame stands past the card, so a framed card is narrower: both
        // fit the column (the template is 400 wide, its card 340)
        let moving = looks::motion(cx);
        let s = self.state.read(cx);
        let frame = looks::frame_url(s, style.as_ref(), moving);
        let card_w = if frame.is_some() {
            340. * 340. / 400.
        } else {
            340.
        };
        let (room_x, room_top, room_bottom) = if frame.is_some() {
            looks::frame_room(style.as_ref(), card_w)
        } else {
            (0., 0., 0.)
        };
        let decoration = crate::ui::profile::worn::live_decoration(s, style.as_ref(), 80., moving);
        let banner_h = (card_w - 2.) * 240. / 680.;
        let card = v_flex()
            .w_full()
            .rounded(px(crate::ui::kit::shape::menu()))
            .overflow_hidden()
            .border_1()
            .border_color(parts::border_subtle())
            .bg(popover_bg())
            .when_some(theme, |d, t| {
                d.bg(linear_gradient(
                    180.,
                    linear_color_stop(t.top, 0.),
                    linear_color_stop(t.bottom, 1.),
                ))
            })
            // `PreviewBanner`: 680:240 of the card's width; without a picture
            // the theme shows through, as on the profile itself
            .child(
                div()
                    .w_full()
                    .h(px(banner_h))
                    .overflow_hidden()
                    .rounded_t(px((crate::ui::kit::shape::menu() - 1.).max(0.)))
                    .when(theme.is_none(), |d| d.bg(banner))
                    .children(banner_img(card_w - 2., banner_h, px(0.))),
            )
            .child(
                v_flex()
                    .px(px(16.))
                    .pb(px(16.))
                    .when(rtl, |d| d.items_end())
                    .child(
                        // `width: fit-content`: not stretched across the card
                        div()
                            .when(!rtl, |d| d.self_start())
                            .when(rtl, |d| d.self_end())
                            .mt(px(-40.))
                            .mb(px(8.))
                            .p(px(4.))
                            .rounded_full()
                            .relative()
                            .bg(ground)
                            .child(match &self.avatar_pick {
                                Some(path) => img(path.clone())
                                    .size(px(80.))
                                    .rounded_full()
                                    .object_fit(ObjectFit::Cover)
                                    .into_any_element(),
                                None => avatar_on(
                                    my_avatar,
                                    80.,
                                    &p,
                                    Some(presence),
                                    crate::ui::avatar::Ring::on(ground),
                                )
                                .into_any_element(),
                            })
                            // 1.5x the picture (80), centred on it inside the 4 px ring
                            .when_some(decoration, |d, art| {
                                d.child(art.absolute().top(px(-16.)).left(px(-16.)))
                            }),
                    )
                    .child(name_el)
                    .child(
                        hrow()
                            .items_center()
                            .when(editing == Some(Editing::Pronouns), |d| d.w_full())
                            .child(text(username, 13., 18., FontWeight::NORMAL, ink2))
                            .when(!tag.is_empty(), |d| {
                                d.child(text(tag.clone(), 13., 18., FontWeight::NORMAL, muted))
                            })
                            .child(text("·", 13., 18., FontWeight::NORMAL, muted).mx(px(6.)))
                            .child(pronoun_el),
                    )
                    // `PreviewDivider`: 14 above, 12 below
                    .child(div().w_full().h(px(1.)).mt(px(14.)).mb(px(12.)).bg(line))
                    .child(text(t("About me"), 12., 18., FontWeight::SEMIBOLD, ink2).mb(px(4.)))
                    .child(div().w_full().child(bio_el)),
            );
        // `PreviewColumn`: 340 at the far side, no title of its own
        let aside = v_flex()
            .w(px(340.))
            .flex_none()
            .px(px(room_x))
            .pt(px(room_top))
            .pb(px(room_bottom))
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(card)
                    .when_some(frame, |d, url| {
                        d.child(looks::frame_slices(url, self.frame_clock.clone()))
                    }),
            );

        // `EditProfile`: the editor, then the sections, the links and the
        // server tag you wear (gap xl)
        v_flex()
            .gap(px(32.))
            .child(hrow().items_start().gap(px(24.)).child(column).child(aside))
            .child(self.extras.clone())
            .child(self.server_tag.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bio_that_was_not_loaded_is_never_touched() {
        assert_eq!(bio_change(false, "", ""), Bio::Keep);
        assert_eq!(bio_change(false, "new", ""), Bio::Keep);
        assert_eq!(bio_change(true, "same ", "same"), Bio::Keep);
        assert_eq!(bio_change(true, "new", "old"), Bio::Write);
        assert_eq!(bio_change(true, " ", "old"), Bio::Remove);
        assert_eq!(bio_change(true, "", ""), Bio::Keep);
    }
}
