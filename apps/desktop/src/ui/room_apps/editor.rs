//! The card in which a developer sets up the activity of a bot: seven steps in
//! the one creation card. Nothing is sent before Save.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models::RelationshipStatus;
use zrzur_core::room_app::{
    RoomAppAge, RoomAppMapping, RoomAppOrientation, RoomAppOwned, RoomAppPermission,
    RoomAppPermissionAsk, RoomAppPlace, RoomAppPlatform,
};
use zrzur_i18n::{t, t_args, t_ctx};

use super::rules::{
    self, Draft, MAX_ADDRESSES, MAX_DESCRIPTION, MAX_DEVELOPER, MAX_PEOPLE, MAX_REASON,
    MAX_TESTERS, PERMISSIONS, STEPS, Step,
};
use super::{call, cover, made_by, people, permission_name, words};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::colors;
use crate::ui::dir_text::{name_one, says_one};
use crate::ui::home_kit::js;
use crate::ui::kit::hrow;
use crate::ui::kit::select::{SelectItem, SelectMenu};
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame};
use crate::ui::modals::{event_parts, kit};
use crate::ui::settings::parts::{self, Variant};

/// The bot as its owner's page has it
#[derive(Clone)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub terms: String,
    pub privacy: String,
    pub support: String,
}

enum Cover {
    None,
    Stored,
    Picked(PathBuf),
}

pub struct Editor {
    state: Entity<AppState>,
    bot: Bot,
    old: Option<RoomAppOwned>,
    draft: Draft,
    step: Step,
    developer: Entity<InputState>,
    line: Entity<InputState>,
    terms: Entity<InputState>,
    privacy: Entity<InputState>,
    support: Entity<InputState>,
    page: Entity<InputState>,
    /// path and address of the others
    more: Vec<(Entity<InputState>, Entity<InputState>)>,
    asked: [bool; 4],
    reasons: [Entity<InputState>; 4],
    cover: Cover,
    /// a picture or a silent video
    preview: Cover,
    colour: Entity<InputState>,
    test: Entity<InputState>,
    search: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    saved: OnSaved,
}

/// The word over a step, and in the list on the tab
pub(super) fn step_word(s: Step) -> String {
    match s {
        Step::About => t_ctx("activity", "About"),
        Step::Sort => t("Kind"),
        Step::Address => t("Address"),
        Step::Places => t("Where it runs"),
        Step::Asks => t("What it asks for"),
        Step::Looks => t("Cover"),
        Step::Try => t("Testers"),
    }
    .into_owned()
}

fn most(mime: &str) -> u64 {
    if mime.starts_with("video") {
        8_000_000
    } else {
        6_000_000
    }
}

fn too_large(limit: u64) -> String {
    t_args(
        "This file is too large. {0} MB at most.",
        &[("0", ((limit / 1_000_000).max(1) as i64).into())],
    )
}

/// The activity as it is now, and its bot: the two links belong to that
pub(super) type OnSaved = std::rc::Rc<dyn Fn(RoomAppOwned, Bot, &mut App)>;

pub(super) fn open(
    state: &Entity<AppState>,
    bot: Bot,
    old: Option<RoomAppOwned>,
    step: Step,
    saved: OnSaved,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| Editor::new(state.clone(), bot, old, step, saved, window, cx));
    frame::open(window, cx, frame::CARD, true, view.clone());
    crate::ui::modals::dev_view(cx, &view, Editor::dev);
}

impl Editor {
    fn new(
        state: Entity<AppState>,
        bot: Bot,
        old: Option<RoomAppOwned>,
        step: Step,
        saved: OnSaved,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let me = {
            let s = state.read(cx);
            s.store
                .me
                .as_deref()
                .map(|id| s.store.display_name(id, None))
                .unwrap_or_default()
        };
        let app = old.as_ref().map(|o| &o.app);
        let draft = Draft::of(app, &me);
        let test = if Self::here(&state, cx) {
            "http://localhost:3000"
        } else {
            "https://test.example.com"
        };
        let mut field = |value: &str, hint: String| Self::field(value, hint, window, cx);
        let d = &draft.data;
        let reason = |p: RoomAppPermission| {
            d.permissions
                .iter()
                .find(|a| a.id == p)
                .map(|a| a.reason.clone())
                .unwrap_or_default()
        };
        let why = t("Why? People read this line").into_owned();
        let this = Self {
            developer: field(&d.developer, String::new()),
            line: field(&d.description, String::new()),
            terms: field(&bot.terms, "https://".into()),
            privacy: field(&bot.privacy, "https://".into()),
            support: field(&bot.support, "https://".into()),
            page: field(&d.mappings[0].target, "https://draw.example.com".into()),
            more: d.mappings[1..]
                .iter()
                .map(|m| {
                    (
                        field(&m.prefix, "/api".into()),
                        field(&m.target, "https://api.example.com".into()),
                    )
                })
                .collect(),
            asked: PERMISSIONS.map(|p| d.permissions.iter().any(|a| a.id == p)),
            reasons: PERMISSIONS.map(|p| field(&reason(p), why.clone())),
            cover: if d.cover.is_some() {
                Cover::Stored
            } else {
                Cover::None
            },
            preview: if d.preview.is_some() {
                Cover::Stored
            } else {
                Cover::None
            },
            colour: field(d.colour.as_deref().unwrap_or_default(), "#dc6b07".into()),
            test: field(d.test_target.as_deref().unwrap_or_default(), test.into()),
            search: field("", t("Search friends").into_owned()),
            state,
            bot,
            old,
            draft,
            step,
            busy: false,
            error: None,
            saved,
        };
        cx.notify();
        this
    }

    fn field(
        value: &str,
        hint: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let i = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(hint)
                .default_value(value.to_owned())
        });
        cx.subscribe(&i, |this: &mut Self, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                this.error = None;
                cx.notify();
            }
        })
        .detach();
        i
    }

    /// `step <n>`, `next`, `more`, `ask <n>`, `type <field> <text>`, `save`
    fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "step" => {
                self.step = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| STEPS.get(i))
                    .copied()
                    .unwrap_or(self.step)
            }
            "next" => self.next(window, cx),
            "more" => self.add_address(window, cx),
            "cover" => self.take_cover(arg.into(), cx),
            "preview" => self.preview = Cover::Picked(arg.into()),
            "kind" => self.draft.data.kind = Some(arg.to_owned()),
            "tag" => self.turn_tag(arg),
            "ask" => {
                if let Some(a) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.asked.get_mut(i))
                {
                    *a = !*a;
                }
            }
            "type" => {
                let (which, text) = arg.split_once(' ').unwrap_or((arg, ""));
                let input = match which {
                    "developer" => &self.developer,
                    "line" => &self.line,
                    "page" => &self.page,
                    "test" => &self.test,
                    "search" => &self.search,
                    "why" => &self.reasons[0],
                    "colour" => &self.colour,
                    _ => return,
                };
                input.update(cx, |i, cx| i.set_value(text.to_owned(), window, cx));
            }
            _ => {}
        }
        cx.notify();
    }

    /// The fields as they are now
    fn gather(&self, cx: &App) -> Draft {
        let read = |i: &Entity<InputState>| i.read(cx).value().trim().to_owned();
        let mut d = self.draft.clone();
        d.data.developer = read(&self.developer);
        d.data.description = read(&self.line);
        d.data.mappings = std::iter::once(RoomAppMapping {
            prefix: "/".into(),
            target: read(&self.page),
        })
        .chain(self.more.iter().map(|(path, to)| RoomAppMapping {
            prefix: read(path),
            target: read(to),
        }))
        // a row left empty is no address
        .filter(|m| m.prefix == "/" || !(m.prefix.is_empty() && m.target.is_empty()))
        .collect();
        d.data.permissions = PERMISSIONS
            .iter()
            .enumerate()
            .filter(|(i, _)| self.asked[*i])
            .map(|(i, id)| RoomAppPermissionAsk {
                id: *id,
                reason: read(&self.reasons[i]),
            })
            .collect();
        d.data.colour = Some(read(&self.colour)).filter(|c| !c.is_empty());
        d.data.test_target = Some(read(&self.test)).filter(|x| !x.is_empty());
        d
    }

    fn bad_link(&self, cx: &App) -> bool {
        [&self.terms, &self.privacy, &self.support].iter().any(|i| {
            let v = i.read(cx).value().trim().to_owned();
            !v.is_empty()
                && !url::Url::parse(&v)
                    .is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some())
        })
    }

    /// Developing against a Zrzur on this computer: its pages may be here too
    fn local(&self, cx: &App) -> bool {
        Self::here(&self.state, cx)
    }

    fn here(state: &Entity<AppState>, cx: &App) -> bool {
        state
            .read(cx)
            .api
            .as_ref()
            .and_then(|a| url::Url::parse(a.base()).ok())
            .is_some_and(|u| u.host_str().is_some_and(rules::is_local))
    }

    /// What is wrong up to this step is said, and its step shown
    fn stop_at(&mut self, until: Step, cx: &mut Context<Self>) -> bool {
        let local = self.local(cx);
        let wrong = self.gather(cx).wrong_until(until, local);
        if let Some(w) = wrong {
            (self.step, self.error) = (w.step, Some(w.text));
        } else if self.bad_link(cx) {
            (self.step, self.error) = (
                Step::About,
                Some(
                    t("Terms, Privacy and Support each need a link that starts with https://.")
                        .into_owned(),
                ),
            );
        } else {
            self.error = None;
            return false;
        }
        cx.notify();
        true
    }

    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.stop_at(self.step, cx) {
            return;
        }
        match STEPS.get(self.step as usize + 1) {
            Some(s) => self.step = *s,
            None => self.save(window, cx),
        }
        cx.notify();
    }

    fn add_address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.more.len() + 1 < MAX_ADDRESSES {
            let row = (
                Self::field("", "/api".into(), window, cx),
                Self::field("", "https://api.example.com".into(), window, cx),
            );
            self.more.push(row);
            cx.notify();
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.stop_at(Step::Try, cx) {
            return;
        }
        let mut data = self.gather(cx).sent();
        let picture = match &self.cover {
            Cover::Picked(path) => match std::fs::read(path)
                .ok()
                .and_then(|b| picture_kind(&b).map(|k| (b, k)))
            {
                Some(p) => Some(p),
                None => {
                    self.error = Some(
                        t("This picture can't be read. Choose a PNG, JPEG, WebP or GIF.")
                            .into_owned(),
                    );
                    self.step = Step::Looks;
                    return cx.notify();
                }
            },
            Cover::None => {
                data.cover = None;
                None
            }
            Cover::Stored => None,
        };
        let preview = match &self.preview {
            Cover::Picked(path) => match std::fs::read(path)
                .ok()
                .and_then(|b| preview_kind(&b).map(|k| (b, k)))
            {
                Some(p) => Some(p),
                None => {
                    self.error = Some(
                        t("This file can't be used. Choose a PNG, JPEG, WebP, MP4 or WebM.")
                            .into_owned(),
                    );
                    self.step = Step::Looks;
                    return cx.notify();
                }
            },
            Cover::None => {
                data.preview = None;
                None
            }
            Cover::Stored => None,
        };
        // the three pages belong to the bot, not to its activity
        let mut links = json!({});
        for (key, input, old) in [
            ("terms_of_service_url", &self.terms, &self.bot.terms),
            ("privacy_policy_url", &self.privacy, &self.bot.privacy),
            ("support_url", &self.support, &self.bot.support),
        ] {
            let now = input.read(cx).value().trim().to_owned();
            if now != *old {
                links[key] = json!(now);
            }
        }
        let files = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let read = |i: &Entity<InputState>| i.read(cx).value().trim().to_owned();
        let now = Bot {
            terms: read(&self.terms),
            privacy: read(&self.privacy),
            support: read(&self.support),
            ..self.bot.clone()
        };
        let bot = self.bot.id.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move {
                if links.as_object().is_some_and(|o| !o.is_empty()) {
                    api.edit_bot(&bot, &links_body(&links)).await?;
                }
                if let Some((bytes, (mime, ext))) = picture {
                    data.cover = Some(
                        api.upload(&files, "banners", &format!("cover.{ext}"), &bytes, mime)
                            .await?,
                    );
                }
                if let Some((bytes, (mime, ext))) = preview {
                    data.preview = Some(
                        api.upload(&files, "previews", &format!("preview.{ext}"), &bytes, mime)
                            .await?,
                    );
                }
                api.save_bot_room_app(&bot, &data).await
            },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(owned) => {
                        (this.saved)(owned, now, cx);
                        frame::close(window, cx);
                    }
                    Err((e, what)) => {
                        // to the step where it can be put right
                        if let Some(w) = what.and_then(|w| rules::told(&w)) {
                            this.step = w.step;
                        }
                        this.error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }

    fn pick_cover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Upload a picture").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.take_cover(path, cx));
        })
        .detach();
    }

    fn take_cover(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        let kind = std::fs::File::open(&path).ok().and_then(|mut f| {
            let mut head = [0u8; 16];
            std::io::Read::read(&mut f, &mut head)
                .ok()
                .and_then(|n| picture_kind(&head[..n]))
        });
        let small = image::ImageReader::open(&path)
            .ok()
            .and_then(|r| r.with_guessed_format().ok()?.into_dimensions().ok())
            .is_some_and(|(w, h)| w < 1280 || h < 720);
        let limit =
            crate::ui::settings::server::layout::upload_limit(self.state.read(cx), "banners");
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        self.error = if kind.is_none() {
            Some(t("This picture can't be read. Choose a PNG, JPEG, WebP or GIF.").into_owned())
        } else if limit > 0 && size > limit {
            Some(too_large(limit))
        } else if small {
            rules::told("cover_size").map(|p| p.text)
        } else {
            self.cover = Cover::Picked(path);
            None
        };
        cx.notify();
    }

    fn pick_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Choose a file").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let kind = std::fs::File::open(&path).ok().and_then(|mut f| {
                    let mut head = [0u8; 16];
                    std::io::Read::read(&mut f, &mut head)
                        .ok()
                        .and_then(|n| preview_kind(&head[..n]))
                });
                let size = std::fs::metadata(&path).map_or(0, |m| m.len());
                this.error = match kind {
                    None => Some(
                        t("This file can't be used. Choose a PNG, JPEG, WebP, MP4 or WebM.")
                            .into_owned(),
                    ),
                    Some((mime, _)) if size > most(mime) => Some(too_large(most(mime))),
                    Some(_) => {
                        this.preview = Cover::Picked(path);
                        None
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn turn_tag(&mut self, word: &str) {
        let tags = &mut self.draft.data.tags;
        if let Some(i) = tags.iter().position(|x| x == word) {
            tags.remove(i);
        } else if tags.len() < words::MAX_TAGS {
            tags.push(word.to_owned());
        }
        self.error = None;
    }

    // ---------------------------------------------------------- the steps

    /// Its kind, a few words about it, and whether one can buy something
    fn sort(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let d = &self.draft.data;
        let kinds = words::KINDS
            .iter()
            .filter_map(|k| Some((Some((*k).to_owned()), words::kind(k)?)))
            .collect();
        let now = d
            .kind
            .as_deref()
            .and_then(words::kind)
            .unwrap_or_else(|| t("Not chosen yet").into_owned());
        let full = d.tags.len() >= words::MAX_TAGS;
        let chips = words::KINDS
            .iter()
            .chain(&words::MORE_TAGS)
            .filter_map(|w| Some((*w, words::tag(w)?)))
            .map(|(word, text)| {
                let on = d.tags.iter().any(|x| x == word);
                div()
                    .id(SharedString::from(format!("room-app-tag-{word}")))
                    .role(gpui::Role::Button)
                    .aria_label(text.clone())
                    .flex_none()
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if on { p.accent } else { parts::field_border() })
                    .bg(p.field)
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(if on { p.fg_primary } else { p.fg_secondary })
                    .when(full && !on, |d| d.opacity(0.5))
                    .when(on || !full, |d| {
                        d.cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.turn_tag(word);
                                cx.notify();
                            }))
                    })
                    .child(says_one(text))
            });
        let chips: Vec<_> = chips.collect();
        let buys = {
            let me = me.clone();
            parts::untitled().row(
                parts::row(
                    "room-app-buys",
                    t("There is something to buy in it").into_owned(),
                )
                .icon(L::ShoppingBag)
                .control(parts::toggle(
                    p,
                    "room-app-buys-toggle",
                    d.purchases,
                    move |on, _, cx| {
                        let _ = me.update(cx, |this, cx| {
                            this.draft.data.purchases = on;
                            cx.notify();
                        });
                    },
                )),
            )
        };
        v_flex()
            .w_full()
            .gap(px(20.))
            .child(frame::select_field(
                p,
                "room-app-kind",
                Some(t("What kind it is").into_owned().into()),
                now,
                event_parts::INNER,
                menu(&me, kinds, d.kind.clone(), |this, v| {
                    this.draft.data.kind = v;
                    this.error = None;
                }),
            ))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(frame::field_label(
                        p,
                        t_args(
                            "Words that fit, {0} at most",
                            &[("0", (words::MAX_TAGS as i64).into())],
                        ),
                    ))
                    .child(hrow().w_full().flex_wrap().gap(px(8.)).children(chips)),
            )
            .child(buys.render(p))
            .into_any_element()
    }

    fn about(&self, window: &Window, cx: &App) -> AnyElement {
        let link = |id: &'static str, name: String, i: &Entity<InputState>| {
            div()
                .w(px(event_parts::half()))
                .child(kit::field(id, i).label(name).ltr().render(window, cx))
        };
        v_flex()
            .w_full()
            .gap(px(20.))
            .child(frame::card_field(window, cx, t("Who makes it"), &self.developer, MAX_DEVELOPER))
            .child(frame::card_field(window, cx, t("One line about it"), &self.line, MAX_DESCRIPTION))
            .child(
                hrow()
                    .w_full()
                    .flex_wrap()
                    .gap(px(16.))
                    .child(link("room-app-terms", t("Terms").into_owned(), &self.terms))
                    .child(link("room-app-privacy", t("Privacy").into_owned(), &self.privacy))
                    .child(div().w_full().child(kit::field("room-app-support", &self.support).label(t("Support").into_owned()).ltr().render(window, cx))),
            )
            .child(event_parts::hint(&colors(cx), t("Three pages of yours. They are needed before everyone can open it, not for testing.").into_owned()))
            .into_any_element()
    }

    fn address(
        &self,
        p: &Palette,
        room: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut rows = v_flex().w_full().gap(px(8.));
        for (i, (path, to)) in self.more.iter().enumerate() {
            rows = rows.child(
                // a path, then where it goes: read left to right
                gpui_component::h_flex() // ltr-ok: addresses
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div().flex_none().w(px(112.)).child(
                            kit::field(("room-app-path", i), path)
                                .ltr()
                                .render(window, cx),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(kit::field(("room-app-to", i), to).ltr().render(window, cx)),
                    )
                    .child(
                        parts::icon_button(
                            p,
                            ("room-app-address-gone", i),
                            L::Trash,
                            t_ctx("activity", "Remove").into_owned(),
                            Variant::Text,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.more.remove(i);
                            this.error = None;
                            cx.notify();
                        })),
                    ),
            );
        }
        let full = self.more.len() + 1 >= MAX_ADDRESSES;
        v_flex()
            .w_full()
            .gap(px(20.))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(kit::field("room-app-page", &self.page).label(t("Address of your page")).ltr().render(window, cx))
                    .child(event_parts::hint(p, t("An https address of a folder. You prove later that it is yours.").into_owned())),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(event_parts::label(p, t("More addresses").into_owned(), false))
                    .child(event_parts::hint(p, t("Your page may load nothing from elsewhere. Give each other server a path here.").into_owned()))
                    .when(!self.more.is_empty(), |d| d.child(event_parts::own_list("room-app-addresses", (room - 240.).max(96.), rows)))
                    .when(!full, |d| {
                        d.child(hrow().w_full().child(
                            parts::button(p, "room-app-address-add", t("Add address").into_owned(), Variant::Tonal)
                                .on_click(cx.listener(|this, _, window, cx| this.add_address(window, cx))),
                        ))
                    }),
            )
            .into_any_element()
    }

    fn chats(&self, cx: &App) -> bool {
        super::in_chats(self.state.read(cx))
    }

    fn places(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let d = &self.draft.data;
        let mut list = parts::untitled();
        for (id, what, icon, word) in [
            (
                "room-app-on-desktop",
                RoomAppPlatform::Desktop,
                L::Monitor,
                t("On the computer"),
            ),
            (
                "room-app-on-phone",
                RoomAppPlatform::Phone,
                L::Smartphone,
                t("On the phone"),
            ),
            (
                "room-app-on-web",
                RoomAppPlatform::Web,
                L::Globe,
                t("In the browser"),
            ),
        ] {
            let me = me.clone();
            list = list.row(
                parts::row(id, word.into_owned())
                    .icon(icon)
                    .control(parts::toggle(
                        p,
                        SharedString::from(format!("{id}-toggle")),
                        d.platforms.contains(&what),
                        move |on, _, cx| {
                            let _ = me.update(cx, |this, cx| {
                                let l = &mut this.draft.data.platforms;
                                l.retain(|x| *x != what);
                                if on {
                                    l.push(what);
                                }
                                this.error = None;
                                cx.notify();
                            });
                        },
                    )),
            );
        }
        // which conversations have it: a choice where chats can have one at all
        let rooms = self.chats(cx).then(|| {
            let mut list = parts::untitled();
            for (id, what, icon, word) in [
                (
                    "room-app-in-voice",
                    RoomAppPlace::Voice,
                    L::Volume2,
                    t("Voice rooms"),
                ),
                (
                    "room-app-in-chat",
                    RoomAppPlace::Chat,
                    L::Hash,
                    t("Text channels"),
                ),
                (
                    "room-app-in-private",
                    RoomAppPlace::Private,
                    L::Users,
                    t("Direct messages and groups"),
                ),
            ] {
                let me = me.clone();
                list = list.row(parts::row(id, word.into_owned()).icon(icon).control(
                    parts::toggle(
                        p,
                        SharedString::from(format!("{id}-toggle")),
                        d.places.contains(&what),
                        move |on, _, cx| {
                            let _ = me.update(cx, |this, cx| {
                                let l = &mut this.draft.data.places;
                                l.retain(|x| *x != what);
                                if on {
                                    l.push(what);
                                    // off and on again is no change
                                    l.sort_by_key(|x| *x as u8);
                                }
                                this.error = None;
                                cx.notify();
                            });
                        },
                    ),
                ));
            }
            list
        });
        let half = event_parts::half();
        let mut sizes = vec![1, 2, 4, 6, 8, 10, 12, 16, 20, 25, 50, MAX_PEOPLE];
        if !sizes.contains(&d.max_people) {
            sizes.push(d.max_people);
            sizes.sort();
        }
        let sizes = sizes.into_iter().map(|n| (n, n.to_string())).collect();
        let ages = vec![
            (RoomAppAge::All, age_word(RoomAppAge::All)),
            (RoomAppAge::Sixteen, age_word(RoomAppAge::Sixteen)),
            (RoomAppAge::Adult, age_word(RoomAppAge::Adult)),
        ];
        let turns = [
            RoomAppOrientation::Any,
            RoomAppOrientation::Portrait,
            RoomAppOrientation::Landscape,
        ]
        .map(|o| (o, turn_word(o)))
        .to_vec();
        let phone = d.platforms.contains(&RoomAppPlatform::Phone);
        v_flex()
            .w_full()
            .gap(px(20.))
            .children(rooms.map(|l| l.render(p)))
            .child(list.render(p))
            .child(
                hrow()
                    .w_full()
                    .flex_wrap()
                    .gap(px(16.))
                    .child(div().w(px(half)).child(frame::select_field(
                        p,
                        "room-app-people",
                        Some(t_ctx("activity", "People at most").into_owned().into()),
                        d.max_people.to_string(),
                        half,
                        menu(&me, sizes, d.max_people, |this, v| {
                            let d = &mut this.draft.data;
                            d.max_people = v;
                            d.min_people = d.min_people.map(|n| n.min(v));
                        }),
                    )))
                    .child(
                        div().w(px(half)).child(frame::select_field(
                            p,
                            "room-app-people-least",
                            Some(t_ctx("activity", "People at least").into_owned().into()),
                            d.min_people.unwrap_or(1).to_string(),
                            half,
                            menu(
                                &me,
                                (1..=d.max_people.clamp(1, 12))
                                    .map(|n| (n, n.to_string()))
                                    .collect(),
                                d.min_people.unwrap_or(1),
                                |this, v| this.draft.data.min_people = Some(v),
                            ),
                        )),
                    )
                    .child(div().w(px(half)).child(frame::select_field(
                        p,
                        "room-app-age",
                        Some(t("For whom").into_owned().into()),
                        age_word(d.age),
                        half,
                        menu(&me, ages, d.age, |this, v| this.draft.data.age = v),
                    )))
                    .when(phone, |r| {
                        r.child(div().w(px(half)).child(frame::select_field(
                            p,
                            "room-app-turn",
                            Some(t("How the phone is held").into_owned().into()),
                            turn_word(d.orientation),
                            half,
                            menu(&me, turns, d.orientation, |this, v| {
                                this.draft.data.orientation = v
                            }),
                        )))
                    }),
            )
            .into_any_element()
    }

    fn asks(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        let mut all = v_flex().w_full().gap(px(12.));
        for (i, what) in PERMISSIONS.iter().enumerate() {
            let me = me.clone();
            let on = self.asked[i];
            all = all.child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(kit::checkbox(
                        ("room-app-asks", i),
                        on,
                        false,
                        permission_name(*what),
                        cx,
                        move |v, _, cx| {
                            let _ = me.update(cx, |this, cx| {
                                this.asked[i] = v;
                                this.error = None;
                                cx.notify();
                            });
                        },
                    ))
                    .when(on, |d| {
                        d.child(
                            kit::field(("room-app-why", i), &self.reasons[i])
                                .counter(MAX_REASON)
                                .render(window, cx),
                        )
                    }),
            );
        }
        all.into_any_element()
    }

    /// What plays on its card in the shelf
    fn preview_row(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let there = !matches!(self.preview, Cover::None);
        let line = match &self.preview {
            Cover::Picked(path) => path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            Cover::Stored => t("Your own file").into_owned(),
            Cover::None => {
                t("A picture, or a video of up to 15 seconds without sound").into_owned()
            }
        };
        let row = parts::row("room-app-preview", t("Preview").into_owned())
            .description(line)
            .control(
                hrow()
                    .flex_none()
                    .gap(px(8.))
                    .child(
                        parts::button(
                            p,
                            "room-app-preview-pick",
                            if there {
                                t("Change")
                            } else {
                                t("Choose a file")
                            }
                            .into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.pick_preview(window, cx))),
                    )
                    .when(there, |d| {
                        d.child(
                            parts::icon_button(
                                p,
                                "room-app-preview-gone",
                                L::Trash,
                                t_ctx("activity", "Remove").into_owned(),
                                Variant::Text,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.preview = Cover::None;
                                cx.notify();
                            })),
                        )
                    }),
            );
        parts::untitled().row(row).render(p).into_any_element()
    }

    fn looks(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let (w, h) = (event_parts::INNER, event_parts::INNER * 9. / 16.);
        let stored = self.old.as_ref().and_then(|o| o.app.cover.as_ref());
        let picture = match &self.cover {
            Cover::Picked(path) => {
                let r = crate::ui::kit::shape::field();
                div()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(r))
                    .overflow_hidden()
                    .child(
                        img(path.clone())
                            .size_full()
                            .rounded(px(r))
                            .object_fit(ObjectFit::Cover),
                    )
            }
            Cover::Stored => cover(s, stored, &self.bot.id, w, h),
            Cover::None => cover(s, None, &self.bot.id, w, h),
        };
        let own = !matches!(self.cover, Cover::None);
        let developer = self.developer.read(cx).value().to_string();
        v_flex()
            .w_full()
            .gap(px(12.))
            .child(picture.w_full())
            .child(
                v_flex()
                    .w_full()
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .child(name_one(self.bot.name.clone())),
                    )
                    .child(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(p.fg_secondary)
                            .child(says_one(format!(
                                "{} · {}",
                                made_by(&developer),
                                people(self.draft.data.max_people)
                            ))),
                    ),
            )
            .child(
                hrow()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        parts::button(
                            p,
                            "room-app-cover",
                            if own {
                                t("Change picture")
                            } else {
                                t("Upload a picture")
                            }
                            .into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.pick_cover(window, cx))),
                    )
                    .when(own, |d| {
                        d.child(
                            parts::icon_button(
                                p,
                                "room-app-cover-gone",
                                L::Trash,
                                t_ctx("activity", "Remove").into_owned(),
                                Variant::Text,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cover = Cover::None;
                                cx.notify();
                            })),
                        )
                    }),
            )
            .child(self.preview_row(p, cx))
            .child(
                kit::field("room-app-colour", &self.colour)
                    .label(t("Colour of its card").into_owned())
                    .ltr()
                    .render(window, cx),
            )
            .into_any_element()
    }

    fn trying(
        &self,
        p: &Palette,
        room: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = self.state.read(cx);
        let words = self.search.read(cx).value().trim().to_lowercase();
        let chosen = &self.draft.data.testers;
        let full = chosen.len() >= MAX_TESTERS;
        let mut friends: Vec<(String, String)> = s
            .store
            .users
            .values()
            .filter(|u| u.relationship == RelationshipStatus::Friend && u.bot.is_none())
            .map(|u| (u.id.clone(), s.store.display_name(&u.id, None)))
            .collect();
        // a tester who is no friend any more can still be taken out
        for id in chosen {
            if !friends.iter().any(|f| f.0 == *id) {
                friends.push((id.clone(), crate::ui::people::name(s, id, None)));
            }
        }
        friends.retain(|f| words.is_empty() || f.1.to_lowercase().contains(&words));
        friends.sort_by_key(|f| (!chosen.contains(&f.0), f.1.to_lowercase()));
        let (hover, none) = (p.hover, friends.is_empty());
        let mut list = v_flex().w_full();
        // a long list is searched, not scrolled through
        for (id, name) in friends.into_iter().take(50) {
            let on = chosen.contains(&id);
            let off = full && !on;
            let pick = id.clone();
            list = list.child(
                hrow()
                    .id(SharedString::from(format!("room-app-tester-{id}")))
                    .w_full()
                    .h(px(44.))
                    .px(px(8.))
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(8.))
                    .when(off, |d| d.opacity(0.5))
                    .when(!off, |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(hover))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let l = &mut this.draft.data.testers;
                                match l.iter().position(|x| *x == pick) {
                                    Some(at) => {
                                        l.remove(at);
                                    }
                                    None => l.push(pick.clone()),
                                }
                                cx.notify();
                            }))
                    })
                    .child(crate::ui::avatar::avatar(
                        crate::ui::avatar::user_avatar(s, &id, None),
                        28.,
                        p,
                        None,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .text_color(p.fg_primary)
                            .child(name_one(name)),
                    )
                    // drawn only; the whole row is the switch
                    .child(crate::ui::kit::checkbox::eased_track(
                        SharedString::from(format!("room-app-tester-on-{id}")),
                        on,
                    )),
            );
        }
        v_flex()
            .w_full()
            .gap(px(20.))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(kit::field("room-app-test", &self.test).label(t("Address while testing")).ltr().render(window, cx))
                    .child(event_parts::hint(
                        p,
                        if self.local(cx) { t("Until you send it to review, you and your testers get this instead of your page. Once it is published, it is your test version beside it. This computer works too.").into_owned() } else { format!("{} {}", t("Until you send it to review, you and your testers get this instead of your page. Once it is published, it is your test version beside it."), rules::needs_public()) },
                    )),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(event_parts::label(p, t_args("Testers ({0} of {1})", &[("0", (chosen.len() as i64).into()), ("1", (MAX_TESTERS as i64).into())]), false))
                    .child(kit::field("room-app-friends", &self.search).prefix(crate::ui::kit::icon("magnifying-glass", 16., p.fg_muted)).render(window, cx))
                    .child(event_parts::own_list("room-app-testers", (room - 210.).clamp(88., 220.), list))
                    .when(none, |d| d.child(event_parts::hint(p, t("Testers have to be your friends on Zrzur.").into_owned()))),
            )
            .into_any_element()
    }
}

/// `{}` in a cleared link: the server takes a link away by its name
fn links_body(links: &Value) -> Value {
    let mut body = json!({});
    let mut gone = vec![];
    for (key, name) in [
        ("privacy_policy_url", "PrivacyPolicyURL"),
        ("terms_of_service_url", "TermsOfServiceURL"),
        ("support_url", "SupportURL"),
    ] {
        match js(links, key) {
            Some("") => gone.push(name),
            Some(v) => body[key] = json!(v),
            None => {}
        }
    }
    if !gone.is_empty() {
        body["remove"] = json!(gone);
    }
    body
}

/// A picture as the file server takes it for a preview, or a video
fn preview_kind(b: &[u8]) -> Option<(&'static str, &'static str)> {
    match b {
        _ if b.len() >= 8 && &b[4..8] == b"ftyp" => Some(("video/mp4", "mp4")),
        _ if b.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) => Some(("video/webm", "webm")),
        _ => picture_kind(b).filter(|k| k.1 != "gif"),
    }
}

pub(super) fn picture_kind(b: &[u8]) -> Option<(&'static str, &'static str)> {
    Some(match b {
        _ if b.starts_with(b"\x89PNG\r\n\x1a\n") => ("image/png", "png"),
        _ if b.starts_with(&[0xff, 0xd8, 0xff]) => ("image/jpeg", "jpg"),
        _ if b.starts_with(b"GIF8") => ("image/gif", "gif"),
        _ if b.len() >= 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" => {
            ("image/webp", "webp")
        }
        _ => return None,
    })
}

pub(super) fn age_word(a: RoomAppAge) -> String {
    match a {
        RoomAppAge::All => t_ctx("activity", "Everyone"),
        RoomAppAge::Sixteen => t("From 16"),
        RoomAppAge::Adult => t("Adults, in age-restricted rooms"),
    }
    .into_owned()
}

fn turn_word(o: RoomAppOrientation) -> String {
    match o {
        RoomAppOrientation::Any => t("Either way"),
        RoomAppOrientation::Portrait => t("Upright"),
        RoomAppOrientation::Landscape => t("Sideways"),
    }
    .into_owned()
}

fn menu<T: Clone + PartialEq + 'static>(
    me: &gpui::WeakEntity<Editor>,
    options: Vec<(T, String)>,
    now: T,
    pick: fn(&mut Editor, T),
) -> impl Fn(SelectMenu, &mut Window, &mut App) -> SelectMenu + 'static {
    let me = me.clone();
    move |menu, _, _| {
        let mut menu = menu.scrollable(true).max_h(px(320.));
        for (value, label) in options.iter().cloned() {
            let me = me.clone();
            menu = menu.item(SelectItem::new(label).checked(value == now).on_click(
                move |_, _, cx| {
                    let value = value.clone();
                    let _ = me.update(cx, |this, cx| {
                        pick(this, value);
                        cx.notify();
                    });
                },
            ));
        }
        menu
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let room = frame::creation_room(f32::from(window.viewport_size().height));
        let me = cx.entity().downgrade();
        let now = self.step;
        let (title, line) = match now {
            Step::About => (
                t("What is your activity?"),
                t("People read this before they open it."),
            ),
            Step::Sort => (
                t("What kind is it?"),
                t("So that people find it in the list."),
            ),
            Step::Address => (
                t("Where is your page?"),
                t("Zrzur stands between, so your server never sees anyone's IP address."),
            ),
            Step::Places if self.chats(cx) => (
                t("Where does it run?"),
                t("On a server only where it is allowed."),
            ),
            Step::Places => (
                t("Where does it run?"),
                t("In voice rooms of servers that allow it."),
            ),
            Step::Asks => (
                t("What does it ask for?"),
                t("Everyone decides for themselves; at first all of it is off."),
            ),
            Step::Looks => (
                t("What does it look like?"),
                t("A wide picture, at least 1280 × 720. People see it like this."),
            ),
            Step::Try => (
                t("Who tries it first?"),
                t("Only you and your testers can open it until it is published."),
            ),
        };
        let body = match now {
            Step::About => self.about(window, cx),
            Step::Address => self.address(&p, room, window, cx),
            Step::Places => self.places(&p, cx),
            Step::Asks => self.asks(window, cx),
            Step::Sort => self.sort(&p, cx),
            Step::Looks => self.looks(&p, window, cx),
            Step::Try => self.trying(&p, room, window, cx),
        };
        // a stored one can be looked through and saved from any step
        let old = self.old.is_some();
        let reached = if old { STEPS.len() - 1 } else { now as usize };
        let go = me.clone();
        let steps = event_parts::steps_line(
            &p,
            STEPS.map(step_word).to_vec(),
            now as usize,
            reached,
            move |i, _, cx| {
                let _ = go.update(cx, |this, cx| {
                    (this.step, this.error) = (STEPS[i], None);
                    cx.notify();
                });
            },
        );
        let last = now == Step::Try;
        let again = self
            .old
            .as_ref()
            .is_some_and(|o| rules::needs_review_again(&o.app, &self.gather(cx).sent()));
        let (back, forward, save) = (me.clone(), me.clone(), me);
        let mut frame = Frame::new("room-app-editor")
            .title(title.into_owned())
            .description(line.into_owned())
            .creation()
            .steps(steps)
            .error(self.error.clone())
            .disabled(self.busy);
        if !old && now != Step::About {
            frame = frame.action(
                Action::new(t("Back").into_owned())
                    .start()
                    .variant(ActionVariant::Text)
                    .on_click(move |_, cx| {
                        let _ = back.update(cx, |this, cx| {
                            (this.step, this.error) = (STEPS[this.step as usize - 1], None);
                            cx.notify();
                        });
                    }),
            );
        }
        frame = frame.action(Action::cancel());
        frame = if old || last {
            frame.action(
                Action::new(t("Save").into_owned())
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = save.update(cx, |this, cx| this.save(window, cx));
                    }),
            )
        } else {
            frame.action(
                Action::new(t("Next").into_owned()).on_click(move |window, cx| {
                    let _ = forward.update(cx, |this, cx| this.next(window, cx));
                }),
            )
        };
        frame.child(v_flex().w_full().gap(px(16.)).child(body).when(again, |d| {
            d.child(
                hrow()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(Icon::new(L::Info).size(px(16.)).text_color(p.warning))
                    .child(event_parts::hint(
                        &p,
                        t("After this change it goes back to your testers and needs a new review.")
                            .into_owned(),
                    )),
            )
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_set_and_taken_away() {
        assert_eq!(
            links_body(
                &json!({"terms_of_service_url": "https://a.example/t", "privacy_policy_url": ""})
            ),
            json!({"terms_of_service_url": "https://a.example/t", "remove": ["PrivacyPolicyURL"]})
        );
        assert_eq!(links_body(&json!({})), json!({}));
    }

    #[test]
    fn only_pictures() {
        assert_eq!(
            picture_kind(b"RIFF\0\0\0\0WEBPVP8 ").map(|k| k.1),
            Some("webp")
        );
        assert_eq!(picture_kind(b"<svg>"), None);
        let kinds = [
            &b"\0\0\0\x20ftypisom"[..],
            &[0x1a, 0x45, 0xdf, 0xa3, 0],
            b"GIF89a",
            b"RIFF\0\0\0\0WEBPVP8 ",
            b"MZ",
        ]
        .map(|b| preview_kind(b).map(|k| k.1));
        assert_eq!(kinds, [Some("mp4"), Some("webm"), None, Some("webp"), None]);
    }
}
