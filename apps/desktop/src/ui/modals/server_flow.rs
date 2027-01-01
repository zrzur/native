//! (lane pagesx) "Make your server", ported from
//! `components/modal/lib/CreateServerFlow.tsx` with its parts
//! (`ServerFlowParts.tsx`: `Row`, `SectionTitle`, `Rows`, `IconPicker`,
//! `PlusBadge`, `Rules`, `Progress`, `Failure`), its pictures
//! (`ServerFlowArt.tsx`) and the templates (`serverTemplates.ts`,
//! `serverTemplateText.ts`). Three steps in one dialog: pick a start, say who
//! it is for, make it yours; the server is made in one request with its
//! blueprint (channels, categories, roles).
//!
//! The "Copy a server setup" row opens the import steps
//! (`ServerImportFlow.tsx`, in `server_import.rs`) inside this dialog, which
//! then grows to the wider size, as the web's `size="md"`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{
    App, AppContext, Context, Entity, FontWeight, Image, ImageFormat, InteractiveElement,
    IntoElement, ParentElement, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Subscription, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::call;
use super::frame::{self, Action, ActionVariant, Frame};
use crate::state::{AppState, Route};
use crate::ui::home_kit::tok;
use crate::ui::kit::icon::icon;
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{colors, is_rtl};

const NAME_LIMIT: usize = 32;
const SERVER_RULES: &str = "https://zrzur.com/legal/server-owner-rules";

// --------------------------------------------------------- templates

/// `ServerTemplateId` (only the ones the create screen offers)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateId {
    Custom,
    Gaming,
    Friends,
}

/// `ServerAnswer`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Community,
    Friends,
    Skip,
}

#[derive(Clone)]
struct Room {
    key: &'static str,
    name: &'static str,
    voice: bool,
}

#[derive(Clone)]
struct Group {
    name: &'static str,
    rooms: Vec<Room>,
}

#[derive(Clone)]
struct Role {
    name: &'static str,
    colour: &'static str,
    allow: u64,
    hoist: bool,
    posts: bool,
}

#[derive(Clone, Default)]
struct Template {
    flat: bool,
    groups: Vec<Group>,
    roles: Vec<Role>,
    read_only: Vec<&'static str>,
    rules: Option<&'static str>,
}

const fn text(key: &'static str, name: &'static str) -> Room {
    Room {
        key,
        name,
        voice: false,
    }
}
const fn voice(key: &'static str, name: &'static str) -> Room {
    Room {
        key,
        name,
        voice: true,
    }
}

// Permission bits (revolt-permissions `ChannelPermission`)
const KICK_MEMBERS: u64 = 1 << 6;
const TIMEOUT_MEMBERS: u64 = 1 << 8;
const ASSIGN_ROLES: u64 = 1 << 9;
const MANAGE_MESSAGES: u64 = 1 << 23;

fn moderators() -> Role {
    Role {
        name: "Moderators",
        colour: "#8b5cf6",
        allow: MANAGE_MESSAGES | TIMEOUT_MEMBERS | KICK_MEMBERS | ASSIGN_ROLES,
        hoist: true,
        posts: true,
    }
}
fn members() -> Role {
    Role {
        name: "Members",
        colour: "#93c5fd",
        allow: 0,
        hoist: false,
        posts: false,
    }
}
fn start_here() -> Group {
    Group {
        name: "Start here",
        rooms: vec![
            text("rules", "rules"),
            text("announcements", "announcements"),
        ],
    }
}
/// `staffed`: the rooms everyone reads, and the one shown as the rules
fn staffed(mut t: Template) -> Template {
    t.read_only = vec!["rules", "announcements"];
    t.rules = Some("rules");
    t
}

fn gaming() -> Template {
    staffed(Template {
        groups: vec![
            start_here(),
            Group {
                name: "Community",
                rooms: vec![text("general", "General"), text("clips", "clips")],
            },
            Group {
                name: "Gaming rooms",
                rooms: vec![voice("lobby", "Lobby"), voice("squad", "Squad")],
            },
        ],
        roles: vec![moderators(), members()],
        ..Default::default()
    })
}
fn friends() -> Template {
    Template {
        groups: vec![
            Group {
                name: "Friends",
                rooms: vec![text("general", "General"), text("photos", "photos")],
            },
            Group {
                name: "Hang out",
                rooms: vec![voice("hangout", "Hangout")],
            },
        ],
        ..Default::default()
    }
}

/// `scratchTemplate`: the answer alone decides what is in it
fn scratch(answer: Answer) -> Template {
    let general = text("general", "General");
    if answer == Answer::Community {
        staffed(Template {
            groups: vec![
                start_here(),
                Group {
                    name: "Community",
                    rooms: vec![general],
                },
                Group {
                    name: "Hang out",
                    rooms: vec![voice("lobby", "Lobby")],
                },
            ],
            roles: vec![moderators(), members()],
            ..Default::default()
        })
    } else {
        Template {
            flat: true,
            groups: vec![Group {
                name: "",
                rooms: vec![general, voice("hangout", "Hangout")],
            }],
            ..Default::default()
        }
    }
}

/// `tailorServerTemplate`: what a choice really builds
fn tailor(id: TemplateId, answer: Answer) -> Template {
    match (id, answer) {
        (TemplateId::Custom, a) => scratch(a),
        (TemplateId::Gaming, Answer::Friends) => {
            let mut t = gaming();
            t.groups.retain(|g| g.name != "Start here");
            Template {
                groups: t.groups,
                ..Default::default()
            }
        }
        (TemplateId::Gaming, _) => gaming(),
        (TemplateId::Friends, Answer::Community) => {
            let mut t = friends();
            t.groups.insert(0, start_here());
            t.roles = vec![moderators()];
            staffed(t)
        }
        (TemplateId::Friends, _) => friends(),
    }
}

/// `useLocalisedTemplate`: every name in the app's language
fn local(name: &str) -> String {
    if name.is_empty() {
        String::new()
    } else {
        t(name).into_owned()
    }
}

/// `openingRoom`: the first text room a member can write in
fn opening_room(t: &Template) -> Option<&Room> {
    let texts: Vec<&Room> = t
        .groups
        .iter()
        .flat_map(|g| g.rooms.iter())
        .filter(|r| !r.voice)
        .collect();
    texts
        .iter()
        .find(|r| !t.read_only.contains(&r.key))
        .or(texts.first())
        .copied()
}

/// `serverBlueprint`
fn blueprint(t: &Template, icon: Option<String>) -> Value {
    let channel = |r: &Room| {
        json!({
            "name": local(r.name),
            "type": if r.voice { "Voice" } else { "Text" },
            "read_only": t.read_only.contains(&r.key),
            "rules": t.rules == Some(r.key),
        })
    };
    let mut b = json!({
        "channels": if t.flat { t.groups.iter().flat_map(|g| g.rooms.iter().map(channel)).collect::<Vec<_>>() } else { vec![] },
        "categories": if t.flat { vec![] } else {
            t.groups.iter().map(|g| json!({ "title": local(g.name), "channels": g.rooms.iter().map(channel).collect::<Vec<_>>() })).collect::<Vec<_>>()
        },
        "roles": t.roles.iter().map(|r| json!({
            "name": local(r.name),
            "colour": r.colour,
            "hoist": r.hoist,
            "allow": r.allow,
            "posts_in_read_only": r.posts,
        })).collect::<Vec<_>>(),
    });
    if let Some(icon) = icon {
        b["icon"] = icon.into();
    }
    b
}

// ------------------------------------------------------------- art

/// `ServerFlowArtName`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    Scratch,
    Gaming,
    Friends,
    Community,
    People,
    Copy,
    /// (lane dmove) "Move from Discord": a box with its lid and an arrow
    Move,
}

const LIGHT: &str = "#F0F1F8";
/// The same part in a light theme
const INK: &str = "#2A2E42";
const ACCENT: &str = "#E0195F";

fn art_body(a: Art, dark: bool) -> String {
    let (l, c) = (if dark { LIGHT } else { INK }, ACCENT);
    match a {
        // a blank page and a pencil (a thick plus reads as a cross)
        Art::Scratch => format!(
            r#"<rect x="6.5" y="6" width="15.5" height="20" rx="3.4" fill="{l}"/><rect x="9.9" y="10.6" width="8.7" height="2" rx="1" fill="{c}"/><rect x="9.9" y="14.6" width="5" height="2" rx="1" fill="{c}"/><path d="M24.1 13.1a1.9 1.9 0 0 1 2.7 0l.6.6a1.9 1.9 0 0 1 0 2.7l-6.9 6.9c-.2.2-.5.4-.8.5l-2.9.8a.7.7 0 0 1-.9-.9l.8-2.9c.1-.3.3-.6.5-.8Z" fill="{c}"/>"#
        ),
        Art::Gaming => format!(
            r#"<path d="M11.6 9.5h8.8c1 0 1.9.4 2.6 1.1l3.2 3.4a4.4 4.4 0 0 1 .1 6l-.6.7a3.4 3.4 0 0 1-5 .1L19 19.4a2 2 0 0 0-1.4-.6h-3.2a2 2 0 0 0-1.4.6l-1.8 1.9a3.4 3.4 0 0 1-5-.1l-.6-.7a4.4 4.4 0 0 1 .1-6L9 10.6a3.6 3.6 0 0 1 2.6-1.1Z" fill="{l}"/><circle cx="12.2" cy="14.2" r="1.7" fill="{c}"/><circle cx="19.8" cy="14.2" r="1.7" fill="{c}"/>"#
        ),
        Art::Friends => format!(
            r#"<circle cx="20.6" cy="12.4" r="3.4" fill="{c}"/><path d="M14.5 22.8c.6-3.5 2.9-5.6 6.1-5.6 3.2 0 5.5 2.1 6.1 5.6.1.7-.4 1.2-1 1.2H15.5c-.6 0-1.1-.5-1-1.2Z" fill="{c}"/><circle cx="12.4" cy="12" r="4" fill="{l}"/><path d="M5.3 22.6c.7-4 3.4-6.4 7.1-6.4s6.4 2.4 7.1 6.4c.1.8-.5 1.4-1.2 1.4H6.5c-.7 0-1.3-.6-1.2-1.4Z" fill="{l}"/>"#
        ),
        Art::Community => format!(
            r#"<circle cx="8.4" cy="13.2" r="2.9" fill="{c}"/><circle cx="23.6" cy="13.2" r="2.9" fill="{c}"/><path d="M3.4 22.6c.4-3 2.4-4.8 5-4.8 2.7 0 4.6 1.8 5 4.8.1.7-.4 1.4-1.1 1.4H4.5c-.7 0-1.2-.7-1.1-1.4ZM18.6 22.6c.4-3 2.3-4.8 5-4.8 2.6 0 4.6 1.8 5 4.8.1.7-.4 1.4-1.1 1.4h-7.8c-.7 0-1.2-.7-1.1-1.4Z" fill="{c}"/><circle cx="16" cy="11.6" r="3.9" fill="{l}"/><path d="M9.2 23.5c.5-4.1 3.2-6.7 6.8-6.7s6.3 2.6 6.8 6.7c.1.8-.5 1.5-1.3 1.5H10.5c-.8 0-1.4-.7-1.3-1.5Z" fill="{l}"/>"#
        ),
        Art::Copy => format!(
            r#"<rect x="12.5" y="7" width="12.5" height="14.5" rx="3" fill="{c}"/><rect x="7" y="11" width="12.5" height="14.5" rx="3" fill="{l}"/><rect x="9.8" y="15" width="7" height="2" rx="1" fill="{c}"/><rect x="9.8" y="19" width="4.6" height="2" rx="1" fill="{c}"/>"#
        ),
        Art::Move => format!(
            r#"<rect x="5" y="12.5" width="15" height="13" rx="3" fill="{l}"/><rect x="4" y="8.5" width="17" height="5" rx="2.2" fill="{c}"/><path d="M21.6 17.8h3.1l-1.1-1.1a1.25 1.25 0 0 1 1.8-1.8l3.3 3.3c.5.5.5 1.3 0 1.8l-3.3 3.3a1.25 1.25 0 0 1-1.8-1.8l1.1-1.1h-3.1a1.3 1.3 0 0 1 0-2.6Z" fill="{c}"/>"#
        ),
        Art::People => format!(
            r#"<path d="M9.5 7.5h13A4.5 4.5 0 0 1 27 12v7a4.5 4.5 0 0 1-4.5 4.5h-6.3l-4.3 3.3c-.7.5-1.6 0-1.6-.8v-2.5h-.8A4.5 4.5 0 0 1 5 19v-7a4.5 4.5 0 0 1 4.5-4.5Z" fill="{l}"/><path d="M16 20c-3.1-2.2-5-3.8-5-5.9a2.6 2.6 0 0 1 5-.9 2.6 2.6 0 0 1 5 .9c0 2.1-1.9 3.7-5 5.9Z" fill="{c}"/>"#
        ),
    }
}

/// `ServerFlowArt`: 32 px, the drawing alone (the web's accent-22% tile is
/// left out: Maher 2026-12-15, no icon tiles).
pub fn art(a: Art, size: f32) -> impl IntoElement {
    static CACHE: OnceLock<Mutex<HashMap<(Art, bool), Arc<Image>>>> = OnceLock::new();
    let dark = crate::ui::frame::tok::current().dark;
    let pic = CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .entry((a, dark))
        .or_insert_with(|| {
            // drawn at four times the size so the edges stay smooth
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 32 32">{}</svg>"#,
                art_body(a, dark)
            );
            Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
        })
        .clone();
    img(pic).size(px(size)).flex_none()
}

// ------------------------------------------------------------- parts

/// `Row`: one choice (52 high, the app's box, 15/600, a caret at the end).
fn row(
    id: &'static str,
    a: Art,
    label: impl Into<SharedString>,
    on_pick: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let accent = tok::accent();
    let hover_border = accent.opacity(0.45);
    hrow()
        .id(id)
        .w_full()
        .min_h(px(52.))
        .py(px(8.))
        .px(px(12.))
        .gap(px(12.))
        .items_center()
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .text_color(tok::fg_primary())
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(move |d| d.bg(tok::card_bg_hover()).border_color(hover_border))
        .active(move |d| d.bg(mix(accent, tok::box_bg(), 0.07)))
        .on_click(move |_, window, cx| on_pick(window, cx))
        .child(art(a, 32.))
        .child(div().flex_1().min_w_0().child(label.into()))
        .child(icon(
            if is_rtl() {
                "caret-left"
            } else {
                "caret-right"
            },
            16.,
            tok::icon_muted(),
        ))
}

use crate::theme::tokens::mix_opaque as mix; // (lane infra) color-mix, opaque

/// `SectionTitle`: 13/600, muted, 16 above and 8 below.
fn section_title(s: impl Into<SharedString>) -> impl IntoElement {
    div()
        .mt(px(16.))
        .mb(px(8.))
        .text_size(px(13.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::fg_muted())
        .child(s.into())
}

// ------------------------------------------------------------- flow

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Start,
    Audience,
    Yours,
    /// "Copy a server setup"
    Copy,
}

/// Opens the flow (the web's `create_server` and `create_or_join_server`).
pub fn open(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<CreateServerFlow> {
    let view = cx.new(|cx| CreateServerFlow::new(state.clone(), window, cx));
    frame::open(window, cx, frame::CARD, false, view.clone());
    super::dev_view(cx, &view, CreateServerFlow::dev);
    view
}

pub struct CreateServerFlow {
    state: Entity<AppState>,
    step: Step,
    picked: Option<TemplateId>,
    answer: Option<Answer>,
    name: Entity<InputState>,
    icon: Option<PathBuf>,
    agreed: bool,
    busy: bool,
    error: Option<String>,
    import: Option<Entity<super::server_import::ServerImport>>,
    _subs: Vec<Subscription>,
}

impl CreateServerFlow {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = {
            let s = state.read(cx);
            s.store
                .me
                .clone()
                .map(|id| crate::ui::people::name_in(&s.store, &id, None))
                .unwrap_or_default()
        };
        // `defaultName`: "<name>'s server", the name cut to fit
        let empty = t_args("{name}'s server", &[("name", "".into())]);
        let room = NAME_LIMIT.saturating_sub(empty.chars().count());
        let clipped: String = me.chars().take(room).collect();
        let default = t_args(
            "{name}'s server",
            &[("name", clipped.trim().to_owned().into())],
        )
        .trim()
        .to_owned();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(default));
        let subs = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.create(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        Self {
            state,
            step: Step::Start,
            picked: None,
            answer: None,
            name,
            icon: None,
            agreed: false,
            busy: false,
            error: None,
            import: None,
            _subs: subs,
        }
    }

    /// Development commands: `pick <custom|gaming|friends>`,
    /// `reply <community|friends|skip>`, `back`, `type <name>`, `check`, `ok`,
    /// `copy` (the import steps) and the import's own `import-…` commands.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd.starts_with("import-") {
            if let Some(import) = self.import.clone() {
                import.update(cx, |v, cx| v.dev(cmd, arg, window, cx));
            }
            return;
        }
        match cmd {
            "copy" => self.copy(window, cx),
            "pick" => self.pick(
                match arg {
                    "gaming" => TemplateId::Gaming,
                    "friends" => TemplateId::Friends,
                    _ => TemplateId::Custom,
                },
                cx,
            ),
            "reply" => self.reply(
                match arg {
                    "community" => Answer::Community,
                    "friends" => Answer::Friends,
                    _ => Answer::Skip,
                },
                window,
                cx,
            ),
            "back" => {
                self.step = match self.step {
                    Step::Yours => Step::Audience,
                    _ => Step::Start,
                }
            }
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "check" => self.agreed = !self.agreed,
            "ok" => self.create(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The "Copy a server setup" row: the import steps, in the wider dialog
    fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picked = None;
        let import = match self.import.clone() {
            Some(i) => i,
            None => {
                let state = self.state.clone();
                let i = cx.new(|cx| super::server_import::ServerImport::new(state, window, cx));
                self._subs.push(cx.observe(&i, |_, _, cx| cx.notify()));
                self._subs.push(cx.subscribe_in(
                    &i,
                    window,
                    |this: &mut Self, _, ev: &super::server_import::ImportEvent, window, cx| {
                        use super::server_import::ImportEvent;
                        match ev {
                            ImportEvent::Leave => {
                                this.step = Step::Start;
                                this.resize(false, window, cx);
                                cx.notify();
                            }
                            ImportEvent::Open { server, channel } => {
                                let (server, channel) = (server.clone(), channel.clone());
                                this.state.update(cx, |s, cx| match channel {
                                    Some(channel) => {
                                        s.navigate(Route::Channel { server, channel }, cx)
                                    }
                                    None => s.open_server(&server, cx),
                                });
                                frame::close(window, cx);
                            }
                        }
                    },
                ));
                self.import = Some(i.clone());
                i
            }
        };
        self.step = Step::Copy;
        self.resize(true, window, cx);
        import.update(cx, |v, cx| v.focus(window, cx));
        cx.notify();
    }

    /// Copying a setup must not close by a click beside it: the same view
    /// opens again.
    fn resize(&self, persistent: bool, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity();
        window.defer(cx, move |window, cx| {
            frame::close(window, cx);
            frame::open(window, cx, frame::CARD, persistent, view.clone());
            super::dev_view(cx, &view, CreateServerFlow::dev);
        });
    }

    fn pick(&mut self, id: TemplateId, cx: &mut Context<Self>) {
        self.picked = Some(id);
        self.step = Step::Audience;
        cx.notify();
    }

    fn reply(&mut self, a: Answer, window: &mut Window, cx: &mut Context<Self>) {
        self.answer = Some(a);
        self.step = Step::Yours;
        // the name field takes the focus, its text selected
        self.name.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    fn template(&self) -> Template {
        tailor(
            self.picked.unwrap_or(TemplateId::Custom),
            self.answer.unwrap_or(Answer::Skip),
        )
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn can_create(&self, cx: &App) -> bool {
        !self.busy && self.agreed && !self.typed(cx).is_empty()
    }

    fn pick_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Add a server icon").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let weak = this.clone();
                let _ = this.update_in(cx, |_, window, cx| {
                    // `cropProcess`: square, round mask, "Crop server icon"
                    let options = super::crop::CropOptions::server_icon();
                    super::crop::crop_then(path, options, window, cx, move |path, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.icon = Some(path);
                            cx.notify();
                        });
                    });
                });
            }
        })
        .detach();
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.typed(cx);
        if !self.can_create(cx) || name.chars().count() > NAME_LIMIT {
            return;
        }
        let plan = self.template();
        let opening = opening_room(&plan).map(|r| local(r.name));
        let icon = self.icon.clone();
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
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                // upload the picture, then make the whole server in one request
                let icon = match icon {
                    Some(path) => {
                        let bytes = std::fs::read(&path)
                            .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                        let filename = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "icon.png".into());
                        let mime = crate::ui::settings::server::role_editor::mime_of(&filename);
                        Some(api.upload(&base, "icons", &filename, &bytes, mime).await?)
                    }
                    None => None,
                };
                let body: v0::DataCreateServer = serde_json::from_value(json!({
                    "name": name,
                    "access": "Open",
                    "blueprint": blueprint(&plan, icon),
                }))
                .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                api.create_server(&body).await
            },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(created) => {
                        let server = created.server.id.clone();
                        // `openingChannel`: the room by name, else the first channel
                        let room = created
                            .channels
                            .iter()
                            .find(|c| {
                                opening
                                    .as_deref()
                                    .is_some_and(|n| channel_name(c) == Some(n))
                            })
                            .or(created.channels.first())
                            .map(|c| channel_id(c).to_owned());
                        this.state.update(cx, |s, cx| {
                            s.joined_server(created.server, created.channels, cx);
                            if let Some(channel) = room {
                                s.navigate(Route::Channel { server, channel }, cx);
                            }
                        });
                        frame::close(window, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    // ---------------------------------------------------------- steps

    fn start(&self, cx: &mut Context<Self>) -> gpui::Div {
        let weak = cx.entity().downgrade();
        let pick = |id: TemplateId| {
            let weak = weak.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |v, cx| v.pick(id, cx));
            }
        };
        let state = self.state.clone();
        let p = colors(cx);
        let importing = super::server_import::availability(&self.state, cx).0;
        // (lane dmove) `moveAvailability(client).open`
        let moving = crate::ui::discord_move::available(&self.state, cx);
        let w = weak.clone();
        let move_state = self.state.clone();
        v_flex()
            .child(row(
                "flow-custom",
                Art::Scratch,
                t("Start from scratch").into_owned(),
                pick(TemplateId::Custom),
            ))
            .child(section_title(t("Or start ready-made").into_owned()))
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(row(
                        "flow-gaming",
                        Art::Gaming,
                        t("Gaming community").into_owned(),
                        pick(TemplateId::Gaming),
                    ))
                    .child(row(
                        "flow-friends",
                        Art::Friends,
                        t("Friends").into_owned(),
                        pick(TemplateId::Friends),
                    )),
            )
            // "Move from Discord" and "Copy a server setup", 16 apart
            // (`Apart`), each when the server has it (`Rows`)
            .when(importing || moving, |d| {
                d.child(div().h(px(16.))).child(
                    v_flex()
                        .gap(px(8.))
                        .when(moving, |d| {
                            d.child(row(
                                "flow-discord-move",
                                Art::Move,
                                t("Move from Discord").into_owned(),
                                move |window, cx| {
                                    frame::close(window, cx);
                                    crate::ui::discord_move::open(window, cx, &move_state, None);
                                },
                            ))
                        })
                        .when(importing, |d| {
                            // the only way from Discord until the full move
                            // is open: it says so (Maher 2026-12-22)
                            let (art, name) = if moving {
                                (Art::Copy, t("Copy a server setup"))
                            } else {
                                (Art::Move, t("Move from Discord"))
                            };
                            d.child(row(
                                "flow-copy",
                                art,
                                name.into_owned(),
                                move |window, cx| {
                                    let _ = w.update(cx, |v, cx| v.copy(window, cx));
                                },
                            ))
                        }),
                )
            })
            // `Join`: one line at the foot, the question then the button
            .child(
                hrow()
                    .mt(px(20.))
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(tok::fg_primary().opacity(0.07))
                    .items_center()
                    .justify_between()
                    // a long language in a narrow window: the button under
                    .flex_wrap()
                    .gap(px(12.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(div().child(t("Got an invite?").into_owned()))
                    .child(
                        parts::button(
                            &p,
                            "join-instead",
                            t("Join with an invite").into_owned(),
                            parts::Variant::Tonal,
                        )
                        // as wide and high as the box's own buttons under it
                        .min_w(px(100.))
                        .h(px(40.))
                        .on_click(move |_, window, cx| {
                            frame::close(window, cx);
                            super::server::join_server(window, cx, &state);
                        }),
                    ),
            )
    }

    fn audience(&self, cx: &mut Context<Self>) -> gpui::Div {
        let weak = cx.entity().downgrade();
        let reply = |a: Answer| {
            let weak = weak.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |v, cx| v.reply(a, window, cx));
            }
        };
        let skip = reply(Answer::Skip);
        let link = colors(cx).link;
        v_flex()
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(row(
                        "flow-community",
                        Art::Community,
                        t("A wider community").into_owned(),
                        reply(Answer::Community),
                    ))
                    .child(row(
                        "flow-just-friends",
                        Art::People,
                        t("Just friends").into_owned(),
                        reply(Answer::Friends),
                    )),
            )
            // `Skip`: a quiet link, centred under the rows
            .child(
                div().flex().justify_center().mt(px(12.)).child(
                    div()
                        .id("flow-skip")
                        .min_h(px(24.))
                        .py(px(4.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(link)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .on_click(move |_, window, cx| skip(window, cx))
                        .child(t("Decide later").into_owned()),
                ),
            )
    }

    fn yours(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let weak = cx.entity().downgrade();
        let busy = self.busy;
        let p = colors(cx);
        // `IconPicker`: the 80 px picture in the shape of a server icon (dashed while empty), the
        // upload sign over it (no plus badge: a cross shape in a coloured
        // box, and it took no click; Maher 2026-12-20)
        let empty = self.icon.is_none();
        let w = weak.clone();
        let picture = div()
            .id("flow-icon")
            .relative()
            .size(px(80.))
            .flex_none()
            .rounded(crate::ui::frame::server_radius(80.))
            .overflow_hidden()
            .bg(tok::bg_input())
            .border_1()
            .border_color(tok::border_strong())
            .when(empty, |d| d.border_dashed())
            .cursor_pointer()
            .on_click(move |_, window, cx| {
                let _ = w.update(cx, |v, cx| v.pick_icon(window, cx));
            })
            .when_some(self.icon.clone(), |d, path| {
                d.child(
                    img(path)
                        .size_full()
                        .rounded(crate::ui::frame::server_radius(80.))
                        .object_fit(gpui::ObjectFit::Cover),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!empty, |d| {
                        d.bg(gpui::rgba(0x080a0e80))
                            .opacity(0.)
                            .hover(|d| d.opacity(1.))
                    })
                    .child(icon(
                        "upload-simple",
                        20.,
                        if empty {
                            tok::fg_muted()
                        } else {
                            gpui::white()
                        },
                    )),
            );
        let w = weak.clone();
        let remove = (!empty && !busy).then(|| {
            parts::icon_button(
                &p,
                "flow-icon-remove",
                gpui_kit_assets::IconName::Trash,
                t("Remove server icon").into_owned(),
                parts::Variant::Text,
            )
            .on_click(move |_, _, cx| {
                let _ = w.update(cx, |v, cx| {
                    v.icon = None;
                    cx.notify();
                });
            })
        });
        let picker = div().relative().self_center().min_h(px(80.)).child(
            hrow()
                .items_center()
                .gap(px(8.))
                .child(picture)
                .children(remove),
        );

        // `Rules`: the whole row is the target; the link stays its own
        let w = weak.clone();
        let agreed = self.agreed;
        let rules = super::event_parts::agree_row(
            &p,
            "flow-rules",
            &t("I agree to <0>Zrzur's rules for server owners</0>"),
            SERVER_RULES,
            agreed,
            move |on, _, cx| {
                let _ = w.update(cx, |v, cx| {
                    if !v.busy {
                        v.agreed = on;
                        cx.notify();
                    }
                });
            },
        );

        frame::column()
            .gap(px(12.))
            .child(picker)
            .child(frame::card_field(
                window,
                cx,
                t("Server name").into_owned(),
                &self.name,
                NAME_LIMIT,
            ))
            .child(rules)
            .when(busy, |d| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .text_color(tok::fg_secondary())
                        .child(t("Setting up your server…").into_owned()),
                )
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .p(px(12.))
                        .rounded(px(crate::ui::kit::shape::card()))
                        .bg(tok::box_bg())
                        .border_1()
                        .border_color(tok::card_border())
                        .text_color(p.danger)
                        .text_size(px(13.))
                        .child(e),
                )
            })
    }
}

pub(super) fn channel_id(c: &v0::Channel) -> &str {
    match c {
        v0::Channel::TextChannel { id, .. }
        | v0::Channel::SavedMessages { id, .. }
        | v0::Channel::DirectMessage { id, .. }
        | v0::Channel::Group { id, .. } => id,
    }
}

fn channel_name(c: &v0::Channel) -> Option<&str> {
    match c {
        v0::Channel::TextChannel { name, .. } => Some(name),
        _ => None,
    }
}

impl Render for CreateServerFlow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let weak = cx.entity().downgrade();
        let busy = self.busy || self.import.as_ref().is_some_and(|i| i.read(cx).busy);
        let back = |to: Step| {
            let weak = weak.clone();
            Action::new(t("Back").into_owned())
                .variant(ActionVariant::Text)
                .start()
                .disabled(busy)
                .on_click(move |_, cx| {
                    let _ = weak.update(cx, |v, cx| {
                        v.step = to;
                        cx.notify();
                    });
                })
        };
        let title = match self.step {
            Step::Start => t("Make your server"),
            Step::Audience => t("Who will gather here?"),
            Step::Yours => t("Make it yours"),
            Step::Copy => self
                .import
                .as_ref()
                .map(|i| i.read(cx).title())
                .unwrap_or_default()
                .into(),
        };
        let line = match self.step {
            Step::Start => t("Start with a template, or with an empty server."),
            Step::Audience => t("So the channels and roles fit the people."),
            Step::Yours => t("Give it a name and a picture. Both can change later."),
            Step::Copy => "".into(),
        };
        let mut f = Frame::new("create-server-flow")
            .title(title.into_owned())
            .description(line.into_owned())
            .creation()
            .disabled(busy);
        let now = match self.step {
            Step::Start => Some(0),
            Step::Audience => Some(1),
            Step::Yours => Some(2),
            Step::Copy => None,
        };
        if let Some(now) = now {
            let w = weak.clone();
            f = f.steps(super::event_parts::steps_line(
                &colors(cx),
                vec![
                    t("Template").into_owned(),
                    t("Members").into_owned(),
                    t("Details").into_owned(),
                ],
                now,
                now,
                move |to, _, cx| {
                    let _ = w.update(cx, |v, cx| {
                        if !v.busy {
                            v.step = if to == 0 { Step::Start } else { Step::Audience };
                            cx.notify();
                        }
                    });
                },
            ));
        }
        match self.step {
            Step::Start => {
                f = f
                    .action(
                        Action::cancel()
                            .disabled(busy)
                            .variant(ActionVariant::Secondary),
                    )
                    .child(self.start(cx))
            }
            Step::Copy => {
                if let Some(import) = self.import.clone() {
                    let (description, actions, body, error) = import.update(cx, |v, cx| {
                        (
                            v.description(),
                            v.actions(cx),
                            v.body(window, cx),
                            v.frame_error(),
                        )
                    });
                    if let Some(d) = description {
                        f = f.description(d);
                    }
                    f = f.actions(actions).error(error).child(body);
                }
            }
            Step::Audience => {
                f = f
                    .action(back(Step::Start))
                    .action(Action::cancel().variant(ActionVariant::Secondary))
                    .child(self.audience(cx))
            }
            Step::Yours => {
                let can = self.can_create(cx);
                let w = weak.clone();
                f = f
                    .action(back(Step::Audience))
                    .action(Action::cancel().variant(ActionVariant::Secondary))
                    .action(
                        Action::new(
                            if busy {
                                t("Setting up…")
                            } else {
                                t("Create")
                            }
                            .into_owned(),
                        )
                        .loading(busy)
                        .disabled(!can)
                        .on_click(move |window, cx| {
                            let _ = w.update(cx, |v, cx| v.create(window, cx));
                        }),
                    )
                    .child(self.yours(window, cx));
            }
        }
        f
    }
}
