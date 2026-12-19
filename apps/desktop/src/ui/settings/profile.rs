//! Profile → Edit profile, ported from the web's
//! `settings/user/profile/UserProfileEditor.tsx` (`Layout`, `Sections`:
//! Username, Images, Look; the save bar) beside the profile preview card.
//! With the card shown the web hides the About section: the display name,
//! pronouns and bio are edited on the card itself (`Inline`, `InlineField`,
//! `InlineArea`). They save via `edit_me`.

use gpui::{
    AppContext, ClickEvent, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription, Window, div, img, linear_color_stop, linear_gradient,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, section, text};
use crate::state::AppState;
use crate::ui::avatar::{avatar, avatar_on, presence_of, user_avatar};
use crate::ui::{api_call, colors, is_rtl};

#[derive(Clone, Copy, PartialEq)]
enum Editing {
    Name,
    Pronouns,
    Bio,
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
        let display_name = cx.new(|cx| InputState::new(window, cx).default_value(name.clone()).placeholder(username));
        let pronouns = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(said_pronouns.clone())
                .placeholder(t("e.g. she/her, they/them").into_owned())
        });
        let bio = cx.new(|cx| {
            TextareaState::new(window, cx).spell_checker(crate::ui::spellcheck::checker())
                .rows(5)
                .placeholder(t("Something cool about me...").into_owned())
        });
        let blur = |this: &mut Self, ev: &InputEvent, cx: &mut Context<Self>| {
            match ev {
                InputEvent::Blur => this.editing = None,
                InputEvent::PressEnter { .. } if this.editing != Some(Editing::Bio) => this.editing = None,
                _ => {}
            }
            cx.notify();
        };
        let subs = vec![
            cx.subscribe_in(&display_name, window, move |this, _, ev: &InputEvent, _, cx| blur(this, ev, cx)),
            cx.subscribe_in(&pronouns, window, move |this, _, ev: &InputEvent, _, cx| blur(this, ev, cx)),
            cx.subscribe_in(&bio, window, move |this, _, ev: &InputEvent, _, cx| blur(this, ev, cx)),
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
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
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
        api_call(
            &self.state,
            cx,
            move |api| async move { api.profile(&me).await },
            |this: &mut Self, r, cx| {
                if let Ok(profile) = r {
                    this.banner_url = profile.background.as_ref().and_then(|f| crate::ui::avatar::file_url(this.state.read(cx), f));
                    let content = profile.content.unwrap_or_default();
                    this.saved.2 = content.clone();
                    this.pending_bio = Some(content);
                    cx.notify();
                }
            },
        );
    }

    fn values(&self, cx: &Context<Self>) -> (String, String, String) {
        (
            self.display_name.read(cx).value().trim().to_owned(),
            self.pronouns.read(cx).value().trim().to_owned(),
            self.bio.read(cx).value().trim().to_owned(),
        )
    }

    fn dirty(&self, cx: &Context<Self>) -> bool {
        let (n, p, b) = self.values(cx);
        (n.as_str(), p.as_str(), b.as_str()) != (self.saved.0.trim(), self.saved.1.trim(), self.saved.2.trim())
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
            prompt: Some(if banner { t("Banner") } else { t("Avatar") }.into_owned().into()),
        });
        let max = super::server::layout::upload_limit(self.state.read(cx), if banner { "backgrounds" } else { "avatars" });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let weak = this.clone();
                let _ = this.update_in(cx, |_, window, cx| {
                    use crate::ui::modals::crop::{CropOptions, crop_then};
                    let options = if banner { CropOptions::profile_banner() } else { CropOptions::avatar() }.max_size(max);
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
        match what {
            Editing::Name => self.display_name.update(cx, |s, cx| s.focus(window, cx)),
            Editing::Pronouns => self.pronouns.update(cx, |s, cx| s.focus(window, cx)),
            Editing::Bio => self.bio.update(cx, |s, cx| s.focus(window, cx)),
        }
        cx.notify();
    }

    fn reset(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (n, p, b) = self.saved.clone();
        self.display_name.update(cx, |s, cx| s.set_value(n, window, cx));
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
        if bio.is_empty() {
            remove.push("ProfileContent");
        }
        let mut body = serde_json::json!({ "remove": remove });
        if !name.is_empty() {
            body["display_name"] = name.clone().into();
        }
        if !pronouns.is_empty() {
            body["pronouns"] = pronouns.clone().into();
        }
        if !bio.is_empty() {
            body["profile"] = serde_json::json!({ "content": bio });
        }
        // `sendableStyle`: the whole look; an empty one takes it off
        if self.look.read(cx).dirty() {
            body["style"] = self.look.read(cx).sendable();
        }
        let (avatar_pick, banner_pick) = (self.avatar_pick.clone(), self.banner_pick.clone());
        let base = self.state.read(cx).config.as_ref().and_then(|c| c.files_url()).unwrap_or_default();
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
                    let bytes = std::fs::read(&path).map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                    let filename = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "image.png".into());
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
                let data: v0::DataEditUser = serde_json::from_value(body).map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                api.edit_me(&data).await
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(user) => {
                        log::info!("profile saved; style now {:?}", user.style.as_ref().map(|s| (&s.name_font, &s.name_colour, &s.name_effect, &s.decoration)));
                        this.saved = (name, pronouns, bio);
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
        let shown = if typed.is_empty() { username.clone() } else { typed };
        let own_avatar = me.is_some_and(|u| u.avatar.is_some());
        // the banner picked now, else the saved one
        let banner_src: Option<gpui::ImageSource> = match (&self.banner_pick, &self.banner_url) {
            (Some(path), _) => Some(path.clone().into()),
            (None, Some(url)) => Some(SharedString::from(url.clone()).into()),
            _ => None,
        };
        let banner_img = |w: f32, h: f32| {
            banner_src.clone().map(|src| img(src).w(px(w)).h(px(h)).object_fit(ObjectFit::Cover).into_any_element())
        };
        let my_avatar = me.and_then(|u| user_avatar(s, &u.id, None));
        let presence = presence_of(&p, me);

        let st = self.state.clone();
        let username_row = parts::untitled().row(
            row("pf-username", t("Username"))
                .icon(L::AtSign)
                .description(crate::ui::tf("{0}. Change it in My Account.", &[crate::ui::arg(handle.clone())]))
                .navigational()
                .on_click(move |_, cx| {
                    st.update(cx, |s, cx| {
                        s.open_settings(crate::state::SettingsTarget::User("account".into()), cx)
                    })
                }),
        );

        // `MediaRow` x2: the picture slot (176 wide) and its words
        let media_text = |title: String, lines: Vec<String>| {
            let mut col = v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(text(title, 14., 20., FontWeight::MEDIUM, p.fg_primary));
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
                .bg(p.bg_input)
                .border_1()
                .border_color(border_strong())
                .when(!filled_now, |d| d.border_dashed())
                .flex()
                .items_center()
                .justify_center()
                .children(filled)
                .when(!filled_now, |d| d.child(Icon::new(L::Upload).size(px(20.)).text_color(p.fg_muted)))
        };
        let size_line = |key: &str, size: &str| zrzur_i18n::t_args(key, &[("0", zrzur_i18n::Arg::Str(size.to_owned().into()))]);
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
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| this.pick(false, window, cx)))
                                .child(slot(
                                    72.,
                                    72.,
                                    true,
                                    match &self.avatar_pick {
                                        Some(path) => Some(img(path.clone()).size(px(72.)).rounded_full().object_fit(ObjectFit::Cover).into_any_element()),
                                        None => own_avatar.then(|| avatar(my_avatar.clone(), 72., &p, None).into_any_element()),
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
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, window, cx| this.pick(true, window, cx)))
                                .child(slot(56. * 680. / 240., 56., false, banner_img(56. * 680. / 240., 56.))),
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
                Some(e) => text(e.clone(), 14., 20., FontWeight::NORMAL, p.error).into_any_element(),
                None if self.busy => text(t("Saving… one moment."), 14., 20., FontWeight::NORMAL, p.fg_secondary).into_any_element(),
                None => super::leave_guard::nudge_text(&p)
                    .unwrap_or_else(|| text(t("Unsaved changes"), 14., 20., FontWeight::NORMAL, p.fg_secondary).into_any_element()),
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
                .child(parts::button(&p, "reset-profile", t("Reset"), Variant::Text).on_click(cx.listener(Self::reset)))
                .child(
                    parts::button(
                        &p,
                        "save-profile",
                        if self.busy { t("Saving…") } else { t("Save changes") },
                        Variant::Filled,
                    )
                    .when(self.busy || !dirty, |d| d.opacity(0.5))
                    .on_click(cx.listener(Self::save)),
                );
            // (lane features) `SaveBar` is `position: sticky; bottom: 16px`:
            // pinned at the window's foot while its place is below it
            super::server::layout::sticky("profile-save", div().w_full().child(super::leave_guard::bar(&p, bar.w_full(), "profile-save")))
        });

        let column = v_flex()
            .flex_1()
            .min_w(px(360.))
            .gap(px(24.))
            .child(username_row.render(&p))
            .child(images.render(&p))
            .child(look)
            .children(save_bar);

        // ---- the profile card, edited in place
        let editing = self.editing;
        let name_el = if editing == Some(Editing::Name) {
            // (lane inputs) the app's one field look, text where the card shows it
            div().mx(px(-10.)).font_weight(FontWeight(650.)).child(crate::ui::kit::text_field::input_field("pf-edit-name", &self.display_name, crate::ui::kit::text_field::FieldLook::default().height(34.).text_size(18.), false, window, cx))
                .into_any_element()
        } else {
            inline("pf-card-name", false)
                .on_click(cx.listener(|this, _, window, cx| this.edit(Editing::Name, window, cx)))
                .child(crate::ui::profile::name_style::styled_name(
                    shown,
                    crate::ui::profile::name_style::NameLook::of_value(self.look.read(cx).style()),
                    18.,
                    24.,
                    FontWeight(650.),
                    p.fg_primary,
                ))
                .into_any_element()
        };
        let pronoun_el = if editing == Some(Editing::Pronouns) {
            div().mx(px(-10.)).w(px(170.)).child(crate::ui::kit::text_field::input_field("pf-edit-pronouns", &self.pronouns, crate::ui::kit::text_field::FieldLook::default().height(28.).text_size(13.), false, window, cx))
                .into_any_element()
        } else {
            let empty = pronouns.is_empty();
            inline("pf-card-pronouns", true)
                .on_click(cx.listener(|this, _, window, cx| this.edit(Editing::Pronouns, window, cx)))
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
            div().mx(px(-14.)).child(crate::ui::kit::text_field::textarea_field("pf-edit-bio", &self.bio, crate::ui::kit::text_field::FieldLook::default().height(60.).text_size(13.), window, cx))
                .into_any_element()
        } else {
            let empty = bio.is_empty();
            inline("pf-card-bio", false)
                .on_click(cx.listener(|this, _, window, cx| this.edit(Editing::Bio, window, cx)))
                .child(if empty {
                    text(t("Something cool about me...").into_owned(), 13., 19., FontWeight::NORMAL, p.fg_muted).into_any_element()
                } else {
                    // the bio as everyone sees it: Markdown (ui/markdown.rs)
                    let doc = zrzur_markdown::parse(&bio);
                    let ctx = crate::ui::markdown::Ctx { store: &self.state.read(cx).store, server: None, p: &p, key: "settings-bio" };
                    div().text_size(px(13.)).line_height(px(19.)).text_color(p.fg_primary).child(crate::ui::markdown::render(&ctx, &doc)).into_any_element()
                })
                .into_any_element()
        };
        // color-mix(accent 32%, raised) → color-mix(accent 10%, sidebar), 120deg
        let banner = linear_gradient(
            120.,
            linear_color_stop(gpui::rgb(0x591A3B), 0.),
            linear_color_stop(gpui::rgb(0x261323), 1.),
        );
        let card = v_flex()
            .w_full()
            .rounded(px(crate::ui::kit::shape::menu()))
            .overflow_hidden()
            .border_1()
            .border_color(parts::border_subtle())
            .bg(popover_bg())
            // `PreviewBanner`: 680:240 of the card's width
            .child(div().w_full().h(px(338. * 240. / 680.)).overflow_hidden().bg(banner).children(banner_img(338., 338. * 240. / 680.)))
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
                            .bg(popover_bg())
                            .child(match &self.avatar_pick {
                                Some(path) => img(path.clone()).size(px(80.)).rounded_full().object_fit(ObjectFit::Cover).into_any_element(),
                                None => avatar_on(my_avatar, 80., &p, Some(presence), crate::ui::avatar::Ring::on(popover_bg())).into_any_element(),
                            }),
                    )
                    .child(name_el)
                    .child(
                        hrow()
                            .items_center()
                            .child(text(username, 13., 18., FontWeight::NORMAL, p.fg_secondary))
                            .when(!tag.is_empty(), |d| {
                                d.child(text(tag.clone(), 13., 18., FontWeight::NORMAL, p.fg_muted))
                            })
                            .child(text("·", 13., 18., FontWeight::NORMAL, p.fg_muted).mx(px(6.)))
                            .child(pronoun_el),
                    )
                    // `PreviewDivider`: 14 above, 12 below
                    .child(div().w_full().h(px(1.)).mt(px(14.)).mb(px(12.)).bg(parts::border_subtle()))
                    .child(text(t("About me"), 12., 18., FontWeight::SEMIBOLD, p.fg_secondary).mb(px(4.)))
                    .child(div().w_full().child(bio_el)),
            );
        // `PreviewColumn`: 340 at the far side, no title of its own
        let aside = v_flex().w(px(340.)).flex_none().gap(px(8.)).child(card);

        // `EditProfile`: the editor, then the sections, the links and the
        // server tag you wear (gap xl)
        v_flex()
            .gap(px(32.))
            .child(hrow().items_start().gap(px(24.)).child(column).child(aside))
            .child(self.extras.clone())
            .child(self.server_tag.clone())
    }
}
