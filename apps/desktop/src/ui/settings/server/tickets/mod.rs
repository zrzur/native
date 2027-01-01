//! Tickets, ported from the web's `pages.tsx` `TicketsPage` and
//! `TicketsSettings.tsx` with its parts in `tickets/`: `TicketRules`,
//! `TicketRooms`, `TicketPanels`, `WelcomeEditor`, `KindExtras`,
//! `FormBuilder` ([`form`]), `MessageStudio` ([`studio`], smaller), `perks`,
//! and the rules of `api.ts`, `design.ts`, `form.ts`, `templates.ts`
//! ([`model`]). Members open a private channel with the server's staff.
//! Where tickets go, who answers, the kinds, the forms, the messages and the
//! rules join the page's save bar; rooms and panels are made, changed and
//! deleted at once. Under it all, the tickets the viewer can see. The
//! server checks everything (tickets.rs).

pub mod form;
pub mod model;
pub mod studio;

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args};

use self::form::{FormBuilder, FormChanged};
use self::model::{
    Draft, DraftType, Kind, MESSAGES, body_of, draft_of, form_problems, place_of, sample_name,
    starter_form, templates,
};
use self::studio::{Studio, StudioChanged};
use super::applications::role_chips;
use super::channel::choose;
use super::layout::{
    Need, SaveBar, anchor, bits, error_text, field, have, helper, missing, page_stack, start,
};
use crate::state::{AppState, Route};
use crate::theme::Palette;
use crate::ui::pages::perks::{ServerPerks, level_lock, server_perks};
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, colors, tf};

const MAX_TYPES: usize = 25;
const MAX_PANELS: usize = 10;
const MAX_ROOMS: usize = 10;
const MAX_ROLES: usize = 10;
const NAME_PARTS: [&str; 3] = ["{number}", "{user}", "{kind}"];

/// The fields of one kind of ticket.
struct KindInputs {
    id: String,
    emoji: Entity<InputState>,
    name: Entity<InputState>,
    description: Entity<InputState>,
    form: Option<Entity<FormBuilder>>,
}

/// A panel being made or changed (`editing`).
struct PanelEdit {
    /// None: a new panel
    id: Option<String>,
    room: bool,
    channel: String,
    name: Entity<InputState>,
    studio: Entity<Studio>,
}

/// A panel to open in the studio once the page can make its fields.
struct PanelStart {
    id: Option<String>,
    name: String,
    channel: String,
    content: String,
    blocks: Value,
}

pub struct TicketsPage {
    state: Entity<AppState>,
    server: String,
    /// `GET /servers/{id}` → `tickets`: fresher than the server model
    raw: Option<Value>,
    draft: Draft,
    tab: &'static str,
    pending: bool,
    /// Take the saved settings as the draft at the next load (after a save)
    adopt: bool,
    error: Option<String>,
    /// The fields follow the draft (false: make them again)
    built: bool,
    label: Option<Entity<InputState>>,
    message: Option<Entity<TextareaState>>,
    name_format: Option<Entity<InputState>>,
    kinds: Vec<KindInputs>,
    form: Option<Entity<FormBuilder>>,
    /// Messages: which one, for which kind ("" every ticket)
    which_message: &'static str,
    which_kind: String,
    studio: Option<(String, Entity<Studio>)>,
    /// The server's bots (Rules): (id, name)
    bots: Option<Vec<(String, String)>>,
    // rooms
    room_name: Entity<InputState>,
    clear_room_name: bool,
    room_category: String,
    room_existing: String,
    rooms_busy: bool,
    rooms_error: Option<String>,
    // panels
    editing: Option<PanelEdit>,
    starting: Option<PanelStart>,
    confirm_panel: Option<String>,
    panels_busy: bool,
    panels_error: Option<String>,
}

fn str_of(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The server's categories: (id, title).
fn categories(s: &AppState, server: &str) -> Vec<(String, String)> {
    s.store
        .servers
        .get(server)
        .and_then(|sv| sv.categories.as_ref())
        .map(|c| c.iter().map(|c| (c.id.clone(), c.title.clone())).collect())
        .unwrap_or_default()
}

/// The server's text channels that are not tickets: (id, name).
fn plain_channels(s: &AppState, server: &str) -> Vec<(String, String)> {
    super::joining::text_channels(s, server)
        .into_iter()
        .filter(|(id, _)| crate::ui::pages::tickets::ticket_of(s, id).is_none())
        .collect()
}

fn channel_name(s: &AppState, id: &str) -> String {
    s.store
        .channels
        .get(id)
        .and_then(|c| c.name().map(str::to_owned))
        .unwrap_or_else(|| t("(deleted channel)").into_owned())
}

fn hash(name: &str) -> String {
    super::joining::channel_label(name, false)
}

impl TicketsPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tickets = state
            .read(cx)
            .store
            .servers
            .get(&server)
            .and_then(|sv| serde_json::to_value(&sv.tickets).ok())
            .unwrap_or(Value::Null);
        let draft = draft_of(&tickets);
        let room_name =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("open-a-ticket").into_owned()));
        cx.observe(&room_name, |_, _, cx| cx.notify()).detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `tickets-tab <settings|panels|form|welcome|rules>`,
        // `tickets-message <welcome|answers|…>`, `tickets-save`,
        // `tickets-reset`, `tickets-reload`, `tickets-new-panel`,
        // `tickets-add-kind`, `tickets-form` (switch), `tickets-design` (switch)
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let arg = cmd.arg.trim();
                    match cmd.name.as_str() {
                        "tickets-tab" => {
                            if let Some(tab) = ["settings", "panels", "form", "welcome", "rules"]
                                .into_iter()
                                .find(|x| *x == arg)
                            {
                                this.pick_tab(tab, cx);
                            }
                        }
                        "tickets-message" => {
                            if let Some(m) = MESSAGES.into_iter().find(|x| *x == arg) {
                                this.which_message = m;
                                cx.notify();
                            }
                        }
                        "tickets-save" => this.save(window, cx),
                        "tickets-reset" => this.reset(cx),
                        "tickets-reload" => this.reload(cx),
                        "tickets-new-panel" => this.start_panel(None, cx),
                        "tickets-add-kind" => this.add_kind(window, cx),
                        "tickets-form" => {
                            let on = this.draft.form.is_none();
                            this.set_form(on, window, cx);
                        }
                        "tickets-design" => {
                            let next = if this.design().is_some() {
                                None
                            } else {
                                templates(place_of(this.which_message), &[])
                                    .into_iter()
                                    .next()
                                    .map(|t| t.blocks)
                            };
                            this.set_design(next);
                            this.studio = None;
                            cx.notify();
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            server,
            raw: None,
            draft,
            tab: "settings",
            pending: false,
            adopt: false,
            error: None,
            built: false,
            label: None,
            message: None,
            name_format: None,
            kinds: vec![],
            form: None,
            which_message: "welcome",
            which_kind: String::new(),
            studio: None,
            bots: None,
            room_name,
            clear_room_name: false,
            room_category: String::new(),
            room_existing: String::new(),
            rooms_busy: false,
            rooms_error: None,
            editing: None,
            starting: None,
            confirm_panel: None,
            panels_busy: false,
            panels_error: None,
        };
        if this.can(cx) {
            this.reload(cx);
        }
        this
    }

    fn can(&self, cx: &App) -> bool {
        have(self.state.read(cx), &self.server, bits::MANAGE_SERVER)
    }

    /// The saved settings: the API's answer first, else the server model.
    fn stored_raw(&self, cx: &App) -> Value {
        match &self.raw {
            Some(v) => v.clone(),
            None => self
                .state
                .read(cx)
                .store
                .servers
                .get(&self.server)
                .and_then(|sv| serde_json::to_value(&sv.tickets).ok())
                .unwrap_or(Value::Null),
        }
    }

    fn stored(&self, cx: &App) -> Draft {
        draft_of(&self.stored_raw(cx))
    }

    fn on(&self, cx: &App) -> bool {
        self.stored_raw(cx).get("enabled").and_then(Value::as_bool) == Some(true)
    }

    fn rooms(&self, cx: &App) -> Vec<String> {
        self.stored_raw(cx)
            .get("rooms")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn panels(&self, cx: &App) -> Vec<Value> {
        self.stored_raw(cx)
            .get("panels")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    fn dirty(&self, cx: &App) -> bool {
        self.draft != self.stored(cx)
    }

    /// `typesReady`: every kind named, every form without problems.
    fn types_ready(&self) -> bool {
        let ok = |f: &Option<Value>| f.as_ref().is_none_or(|f| form_problems(f).is_empty());
        self.draft
            .types
            .iter()
            .all(|k| !k.name.trim().is_empty() && ok(&k.form))
            && ok(&self.draft.form)
    }

    fn pick_tab(&mut self, tab: &'static str, cx: &mut Context<Self>) {
        self.tab = tab;
        if tab == "rules" && self.bots.is_none() {
            self.load_bots(cx);
        }
        cx.notify();
    }

    // ------------------------------------------------------------ the API

    /// `reload()`: the saved settings, the draft following where nothing
    /// was changed yet.
    fn reload(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_json(&server).await },
            |this: &mut Self, r: Result<Value, String>, cx| {
                match r {
                    Ok(v) => {
                        let was_clean = !this.dirty(cx);
                        let tickets = v
                            .get("tickets")
                            .filter(|x| x.is_object())
                            .cloned()
                            .unwrap_or_else(|| json!({}));
                        this.raw = Some(tickets);
                        if was_clean || this.adopt {
                            this.adopt = false;
                            this.draft = this.stored(cx);
                            this.built = false;
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `send()`: the switch, the rooms and these values, as the server
    /// keeps them; then the saved settings again.
    fn send(&mut self, values: Draft, rooms: Vec<String>, cx: &mut Context<Self>) {
        if !self.can(cx) || self.pending {
            return;
        }
        self.pending = true;
        self.error = None;
        let body = json!({ "tickets": body_of(self.on(cx), &values, &rooms) });
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.edit_server_json(&server, &body).await },
            |this: &mut Self, r: Result<Value, String>, cx| {
                this.pending = false;
                match r {
                    Ok(_) => this.reload(cx),
                    Err(e) => {
                        this.adopt = false;
                        this.error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }

    fn save(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.types_ready() {
            return;
        }
        let rooms = self.rooms(cx);
        let values = self.draft.clone();
        // once saved, the draft is what the server keeps
        self.adopt = true;
        self.send(values, rooms, cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.draft = self.stored(cx);
        self.built = false;
        self.error = None;
        cx.notify();
    }

    /// `setRooms`: the saved settings with these rooms; changes not saved
    /// yet stay in the draft.
    fn set_rooms(&mut self, rooms: Vec<String>, cx: &mut Context<Self>) {
        let stored = self.stored(cx);
        self.send(stored, rooms, cx);
    }

    fn make_room(&mut self, cx: &mut Context<Self>) {
        let name = self.room_name.read(cx).value().trim().to_owned();
        if name.is_empty() || self.rooms_busy {
            return;
        }
        self.rooms_busy = true;
        self.rooms_error = None;
        let mut body = json!({ "name": name });
        if !self.room_category.is_empty() {
            body["category"] = self.room_category.clone().into();
        }
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.create_ticket_rooms(&server, &body).await },
            |this: &mut Self, r: Result<Value, String>, cx| {
                this.rooms_busy = false;
                match r {
                    Ok(_) => {
                        this.clear_room_name = true;
                        this.reload(cx);
                    }
                    Err(e) => this.rooms_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `fetchServerBots`: the server's members that are bots.
    fn load_bots(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut out: Vec<(String, String)> = vec![];
                let mut after: Option<String> = None;
                for _ in 0..20 {
                    let page: Value = api.members_page(&server, 1000, after.as_deref()).await?;
                    for u in page["users"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|u| !u["bot"].is_null())
                    {
                        let id = str_of(u, "_id");
                        let name = u["display_name"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .unwrap_or_else(|| str_of(u, "username"));
                        if !id.is_empty() {
                            out.push((id, name));
                        }
                    }
                    after = page["next"].as_str().map(str::to_owned);
                    if after.is_none() {
                        break;
                    }
                }
                Ok(out)
            },
            |this: &mut Self, r: Result<Vec<(String, String)>, String>, cx| {
                this.bots = Some(r.unwrap_or_default());
                cx.notify();
            },
        );
    }

    // ------------------------------------------------------------ panels

    /// `start(panel)`: a new panel from the help desk template, or a
    /// panel's own design (read from its message when it has none kept).
    fn start_panel(&mut self, panel: Option<Value>, cx: &mut Context<Self>) {
        self.panels_error = None;
        self.confirm_panel = None;
        let Some(panel) = panel else {
            let kinds = self.saved_kinds(cx);
            let blocks = templates("panel", &kinds)
                .into_iter()
                .next()
                .map(|t| t.blocks)
                .unwrap_or_else(|| json!([]));
            self.starting = Some(PanelStart {
                id: None,
                name: t("Support").into_owned(),
                channel: String::new(),
                content: String::new(),
                blocks,
            });
            cx.notify();
            return;
        };
        let id = str_of(&panel, "id");
        let name = str_of(&panel, "name");
        let channel = str_of(&panel, "channel");
        if panel["components"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
        {
            self.starting = Some(PanelStart {
                id: Some(id),
                name,
                channel,
                content: str_of(&panel, "content"),
                blocks: panel["components"].clone(),
            });
            cx.notify();
            return;
        }
        let message = str_of(&panel, "message");
        if message.is_empty() {
            self.starting = Some(PanelStart {
                id: Some(id),
                name,
                channel,
                content: String::new(),
                blocks: json!([]),
            });
            cx.notify();
            return;
        }
        self.panels_busy = true;
        let ch = channel.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.message_json(&ch, &message).await },
            move |this: &mut Self, r: Result<Value, String>, cx| {
                this.panels_busy = false;
                // removed by someone: the panel is designed anew
                let m = r.unwrap_or(Value::Null);
                let blocks = m
                    .get("components")
                    .filter(|c| c.is_array())
                    .cloned()
                    .unwrap_or_else(|| json!([]));
                this.starting = Some(PanelStart {
                    id: Some(id),
                    name,
                    channel,
                    content: str_of(&m, "content"),
                    blocks,
                });
                cx.notify();
            },
        );
    }

    /// The kinds as saved: a panel can only open kinds the server has.
    fn saved_kinds(&self, cx: &App) -> Vec<Kind> {
        self.stored(cx)
            .types
            .iter()
            .map(|k| Kind {
                id: k.id.clone(),
                name: k.name.clone(),
                emoji: (!k.emoji.is_empty()).then(|| k.emoji.clone()),
                description: (!k.description.is_empty()).then(|| k.description.clone()),
            })
            .collect()
    }

    fn open_panel(&mut self, st: PanelStart, window: &mut Window, cx: &mut Context<Self>) {
        let rooms = self.rooms(cx);
        let all = plain_channels(self.state.read(cx), &self.server);
        let in_rooms: Vec<String> = all
            .iter()
            .filter(|c| rooms.contains(&c.0))
            .map(|c| c.0.clone())
            .collect();
        // where a panel starts: its room, else the first room, else any channel
        let room = rooms.contains(&st.channel) || (st.channel.is_empty() && !in_rooms.is_empty());
        let channel = if !st.channel.is_empty() {
            st.channel.clone()
        } else if room {
            in_rooms[0].clone()
        } else {
            all.first().map(|c| c.0.clone()).unwrap_or_default()
        };
        let kinds = self.saved_kinds(cx);
        let has_bot = !self.stored(cx).bot.is_empty();
        let name_value = st.name.clone();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name_value));
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        let (content, blocks) = (st.content.clone(), st.blocks.clone());
        let studio = cx.new(|cx| {
            Studio::new(
                "ticket-panel-studio",
                "panel",
                kinds,
                Some(content),
                blocks,
                has_bot,
                window,
                cx,
            )
        });
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();
        self.editing = Some(PanelEdit {
            id: st.id,
            room,
            channel,
            name,
            studio,
        });
    }

    fn publish(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = &self.editing else { return };
        let name = edit.name.read(cx).value().trim().to_owned();
        let (content, blocks) = edit.studio.read(cx).value(cx);
        let mut body =
            json!({ "name": name, "channel": edit.channel, "components": model::clean(&blocks) });
        if !content.trim().is_empty() {
            body["content"] = content.into();
        }
        let server = self.server.clone();
        let id = edit.id.clone();
        self.panels_busy = true;
        self.panels_error = None;
        api_call(
            &self.state,
            cx,
            move |api| async move { api.save_ticket_panel(&server, id.as_deref(), &body).await },
            |this: &mut Self, r: Result<Value, String>, cx| {
                this.panels_busy = false;
                match r {
                    Ok(_) => {
                        this.editing = None;
                        this.reload(cx);
                    }
                    Err(e) => this.panels_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn delete_panel(&mut self, id: String, cx: &mut Context<Self>) {
        self.panels_busy = true;
        self.panels_error = None;
        let server = self.server.clone();
        let panel = id.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.delete_ticket_panel(&server, &panel).await },
            |this: &mut Self, r: Result<(), String>, cx| {
                this.panels_busy = false;
                match r {
                    Ok(()) => {
                        this.confirm_panel = None;
                        this.reload(cx);
                    }
                    Err(e) => this.panels_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    // ------------------------------------------------------------ fields

    fn line(
        value: &str,
        placeholder: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let v = value.to_owned();
        let input = cx.new(|cx| {
            let i = InputState::new(window, cx).default_value(v);
            match placeholder {
                Some(p) => i.placeholder(p),
                None => i,
            }
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        input
    }

    /// Typing in `input` sets the draft through `set`.
    fn follow(
        input: &Entity<InputState>,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Draft, String) + 'static,
    ) {
        cx.subscribe(input, move |this: &mut Self, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                let v = input.read(cx).value().to_string();
                set(&mut this.draft, v);
                cx.notify();
            }
        })
        .detach();
    }

    fn form_builder(
        &self,
        form: Value,
        id: String,
        kind: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<FormBuilder> {
        let disabled = !self.can(cx);
        let b = cx.new(|cx| FormBuilder::new(form, disabled, id, window, cx));
        cx.subscribe(&b, move |this: &mut Self, b, _: &FormChanged, cx| {
            let v = b.read(cx).value(cx);
            match &kind {
                None => this.draft.form = Some(v),
                Some(k) => {
                    if let Some(t) = this.draft.types.iter_mut().find(|t| &t.id == k) {
                        t.form = Some(v);
                    }
                }
            }
            cx.notify();
        })
        .detach();
        b
    }

    fn kind_inputs(
        &self,
        k: &DraftType,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> KindInputs {
        let emoji = Self::line(&k.emoji, Some("🎫".into()), window, cx);
        let name = Self::line(&k.name, Some(t("Support").into_owned()), window, cx);
        let description = Self::line(
            &k.description,
            Some(t("Questions, problems with your account…").into_owned()),
            window,
            cx,
        );
        for (input, which) in [(&emoji, 0), (&name, 1), (&description, 2)] {
            let id = k.id.clone();
            Self::follow(input, cx, move |d, v| {
                if let Some(t) = d.types.iter_mut().find(|t| t.id == id) {
                    match which {
                        0 => t.emoji = v,
                        1 => t.name = v,
                        _ => t.description = v,
                    }
                }
            });
        }
        let form = k.form.clone().map(|f| {
            self.form_builder(
                f,
                format!("ticket-kind-form-{}", k.id),
                Some(k.id.clone()),
                window,
                cx,
            )
        });
        KindInputs {
            id: k.id.clone(),
            emoji,
            name,
            description,
            form,
        }
    }

    /// Every field made again from the draft (after a load or a reset).
    fn build(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = self.draft.clone();
        let label = Self::line(&d.label, Some(t("Open a ticket").into_owned()), window, cx);
        Self::follow(&label, cx, |d, v| d.label = v);
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(2, 12)
                .default_value(d.message.clone())
                .placeholder(t("Tell us what you need and we will answer here.").into_owned())
        });
        cx.observe(&message, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&message, |this: &mut Self, input, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.draft.message = input.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();
        let name_format = Self::line(&d.name_format, Some("ticket-{number}".into()), window, cx);
        Self::follow(&name_format, cx, |d, v| d.name_format = v);
        let kinds: Vec<KindInputs> = d
            .types
            .iter()
            .map(|k| self.kind_inputs(k, window, cx))
            .collect();
        self.kinds = kinds;
        self.form = d
            .form
            .clone()
            .map(|f| self.form_builder(f, "ticket-form".into(), None, window, cx));
        self.label = Some(label);
        self.message = Some(message);
        self.name_format = Some(name_format);
        self.studio = None;
        self.built = true;
    }

    fn add_kind(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let k = DraftType {
            id: model::new_kind_id(),
            name: String::new(),
            staff_roles: vec![],
            emoji: String::new(),
            description: String::new(),
            welcome: None,
            category: String::new(),
            form: None,
        };
        let inputs = self.kind_inputs(&k, window, cx);
        self.kinds.push(inputs);
        self.draft.types.push(k);
        cx.notify();
    }

    fn remove_kind(&mut self, id: &str, cx: &mut Context<Self>) {
        self.draft.types.retain(|t| t.id != id);
        self.kinds.retain(|k| k.id != id);
        cx.notify();
    }

    fn set_form(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if on {
            let f = starter_form(&t("Tell us more"));
            self.form = Some(self.form_builder(f.clone(), "ticket-form".into(), None, window, cx));
            self.draft.form = Some(f);
        } else {
            self.form = None;
            self.draft.form = None;
        }
        cx.notify();
    }

    fn set_kind_form(&mut self, id: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(k) = self.draft.types.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        let form = on.then(|| {
            let name: String = k.name.chars().take(45).collect();
            let title = if name.is_empty() {
                t("Tell us more").into_owned()
            } else {
                name
            };
            starter_form(&title)
        });
        let builder = form.clone().map(|f| {
            self.form_builder(
                f,
                format!("ticket-kind-form-{id}"),
                Some(id.to_owned()),
                window,
                cx,
            )
        });
        if let Some(inputs) = self.kinds.iter_mut().find(|i| i.id == id) {
            inputs.form = builder;
        }
        if let Some(t) = self.draft.types.iter_mut().find(|t| t.id == id) {
            t.form = form;
        }
        cx.notify();
    }

    /// The design of the message being changed in Messages.
    fn design(&self) -> Option<Value> {
        if self.which_message == "welcome" && !self.which_kind.is_empty() {
            return self
                .draft
                .types
                .iter()
                .find(|t| t.id == self.which_kind)
                .and_then(|t| t.welcome.clone());
        }
        self.draft.design(self.which_message).cloned()
    }

    fn set_design(&mut self, next: Option<Value>) {
        if self.which_message == "welcome" && !self.which_kind.is_empty() {
            let id = self.which_kind.clone();
            if let Some(t) = self.draft.types.iter_mut().find(|t| t.id == id) {
                t.welcome = next;
            }
            return;
        }
        if let Some(slot) = self.draft.design_mut(self.which_message) {
            *slot = next;
        }
    }

    /// A studio for the message being changed: its own for each message.
    fn ensure_studio(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = format!("{}:{}", self.which_message, self.which_kind);
        let Some(blocks) = self.design() else {
            self.studio = None;
            return;
        };
        if self.studio.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let place = place_of(self.which_message);
        let has_bot = !self.draft.bot.is_empty();
        let id = format!("ticket-studio-{key}");
        let studio = cx.new(|cx| Studio::new(id, place, vec![], None, blocks, has_bot, window, cx));
        cx.subscribe(&studio, |this: &mut Self, s, _: &StudioChanged, cx| {
            let (_, blocks) = s.read(cx).value(cx);
            this.set_design(Some(blocks));
            cx.notify();
        })
        .detach();
        self.studio = Some((key, studio));
    }
}

// ---------------------------------------------------------------- pieces

/// `PerkNote`: a ticket feature the server's level does not include.
fn perk_note(
    p: &Palette,
    state: &Entity<AppState>,
    server: &str,
    perks: &ServerPerks,
    perk: &str,
    in_use: bool,
) -> Option<AnyElement> {
    if !perks.locked(perk) {
        return None;
    }
    let words = if in_use {
        t(
            "Paused until Level 3: what you saved here is kept and works again once the server is at Level 3.",
        )
    } else {
        t("This needs a server at Level 3.")
    };
    Some(
        hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(8.))
            .bg(p.card)
            .child(
                Icon::new(if in_use { L::Pause } else { L::Lock })
                    .size(px(14.))
                    .text_color(p.fg_secondary),
            )
            .child(div().flex_1().min_w_0().child(start(text(
                words.into_owned(),
                13.,
                18.,
                FontWeight::NORMAL,
                p.fg_secondary,
            ))))
            .child(level_lock(state, Some(server.to_owned()), None, None))
            .into_any_element(),
    )
}

/// `TicketCounter`: "3 of 5", and the lock when the level raises it.
fn counter(
    p: &Palette,
    state: &Entity<AppState>,
    server: &str,
    used: usize,
    max: usize,
    raised: bool,
) -> AnyElement {
    hrow()
        .w_full()
        .items_center()
        .gap(px(8.))
        .child(div().flex_1().min_w_0().child(start(text(
            tf("{0} of {1}", &[(used as i64).into(), (max as i64).into()]),
            13.,
            18.,
            FontWeight::NORMAL,
            if used >= max {
                p.warning
            } else {
                p.fg_secondary
            },
        ))))
        .when(raised && used >= max, |d| {
            d.child(level_lock(state, Some(server.to_owned()), None, None))
        })
        .into_any_element()
}

fn label(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(text(s, 12., 16., FontWeight::BOLD, p.fg_secondary))
}

fn inside() -> gpui::Div {
    v_flex().w_full().gap(px(16.)).p(px(16.))
}

/// A choice of the server's categories, with a first choice of its own.
fn category_options(first: String, cats: &[(String, String)]) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), first)];
    out.extend(cats.iter().cloned());
    out
}

/// A choice of 1 to `max` (`number()`).
fn number_choice(
    p: &Palette,
    id: &'static str,
    value: i64,
    max: i64,
    on_pick: impl Fn(i64, &mut App) + 'static,
) -> AnyElement {
    choose(
        p,
        id,
        None,
        &value,
        (1..=max).map(|n| (n, n.to_string())).collect(),
        120.,
        move |n, _, cx| on_pick(n, cx),
    )
    .into_any_element()
}

fn notice(p: &Palette, words: String) -> gpui::Div {
    hrow()
        .w_full()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(8.))
        .bg(p.accent.opacity(0.12))
        .child(Icon::new(L::Info).size(px(16.)).text_color(p.fg_primary))
        .child(div().flex_1().min_w_0().child(start(text(
            words,
            13.,
            18.,
            FontWeight::NORMAL,
            p.fg_primary,
        ))))
}

impl Render for TicketsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.built {
            self.build(window, cx);
        }
        if self.clear_room_name {
            self.clear_room_name = false;
            self.room_name
                .update(cx, |i, cx| i.set_value("", window, cx));
        }
        if let Some(st) = self.starting.take() {
            self.open_panel(st, window, cx);
        }
        if self.tab == "welcome" {
            self.ensure_studio(window, cx);
        }
        let p = colors(cx);
        let perks = server_perks(&self.state, &self.server, cx);
        let s = self.state.read(cx);
        let needs = missing(s, &self.server, Need::ManageServer);
        let can = have(s, &self.server, bits::MANAGE_SERVER);
        let cats = categories(s, &self.server);
        let on = self.on(cx);
        let page = cx.entity().downgrade();

        let mut body = v_flex().w_full().gap(px(32.));
        if !on {
            body = body.child(notice(
                &p,
                t("Tickets are switched off: members can't open any. Switch them on in Features.")
                    .into_owned(),
            ));
        }
        if self.tab == "settings" || !can {
            let pg = page.clone();
            body = body.child(
                parts::untitled()
                    .row(
                        row(
                            "tickets-category-row",
                            t("Category for new tickets").into_owned(),
                        )
                        .icon(L::Folder)
                        .description(
                            t("Where a new ticket appears in the channel list.").into_owned(),
                        )
                        .control(choose(
                            &p,
                            "tickets-category",
                            None,
                            &self.draft.category,
                            category_options(t("No category").into_owned(), &cats),
                            260.,
                            move |v, _, cx| {
                                let _ = pg.update(cx, |this, cx| {
                                    this.draft.category = v;
                                    cx.notify();
                                });
                            },
                        )),
                    )
                    .render(&p),
            );
        }
        if can {
            let pg = page.clone();
            let tabs = [
                ("settings", t("Settings").into_owned()),
                ("panels", t("Rooms and panels").into_owned()),
                ("form", t("Form").into_owned()),
                ("welcome", t("Messages").into_owned()),
                ("rules", t("Rules").into_owned()),
            ];
            body = body.child(parts::text_tabs(&p, &tabs, self.tab, move |tab, _, cx| {
                let _ = pg.update(cx, |this, cx| this.pick_tab(tab, cx));
            }));
            match self.tab {
                "rules" => body = body.child(self.render_rules(&p, &perks, &cats, window, cx)),
                "panels" => {
                    let rooms = self.render_rooms(&p, &cats, window, cx);
                    let panels = self.render_panels(&p, &perks, window, cx);
                    body = body.child(rooms).child(panels);
                }
                "form" => body = body.child(self.render_form(&p, &perks, cx)),
                "welcome" => body = body.child(self.render_messages(&p, &perks, cx)),
                _ => {}
            }
        }
        if self.tab == "settings" || !can {
            body = body.child(self.render_settings(&p, &perks, &cats, can, window, cx));
        }
        body = body.child(parts::note(
            &p,
            t("A ticket is a private channel: only the member who opened it, the roles you pick and the people who see every channel can read it.").into_owned(),
        ));
        if let Some(e) = self.error.clone() {
            body = body.child(error_text(&p, e));
        }
        body = body.child(self.render_board(&p, cx));

        let dirty = can && self.dirty(cx);
        let (p1, p2) = (page.clone(), page);
        let bar = SaveBar::new(dirty)
            .saving(self.pending)
            .error(self.error.clone())
            .can_save(self.types_ready())
            .render(
                &p,
                "tickets",
                move |_, cx| {
                    let _ = p1.update(cx, |this, cx| this.reset(cx));
                },
                move |w, cx| {
                    let _ = p2.update(cx, |this, cx| this.save(w, cx));
                },
            );
        page_stack()
            .child(anchor(&p, "tickets", None, None, needs, body))
            .children(bar)
    }
}

impl TicketsPage {
    fn render_settings(
        &mut self,
        p: &Palette,
        perks: &ServerPerks,
        cats: &[(String, String)],
        can: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let has_roles =
            !super::channel::ordered_roles(self.state.read(cx), &self.server).is_empty();

        // who answers
        let pg = page.clone();
        let staff: AnyElement = if has_roles {
            role_chips(
                p,
                self.state.read(cx),
                "tickets-staff",
                &self.server,
                &self.draft.staff_roles,
                Some(MAX_ROLES),
                None,
                !can,
                Rc::new(move |roles, _, cx| {
                    let _ = pg.update(cx, |this, cx| {
                        this.draft.staff_roles = roles;
                        cx.notify();
                    });
                }),
            )
        } else {
            parts::note(p, t("This server has no roles yet. Until it does, only people who can see every channel answer tickets.").into_owned()).into_any_element()
        };
        let who = parts::section(t("Who answers").into_owned())
            .description(t("The roles that see and answer tickets.").into_owned())
            .child(inside().child(staff))
            .render(p);

        // the kinds
        let (limit, raised) = perks.limit_of("ticket_types");
        let max = limit.map(|m| m as usize).unwrap_or(MAX_TYPES);
        let mut kinds = inside();
        for k in self.draft.types.clone() {
            let Some(inputs) = self.kinds.iter().find(|i| i.id == k.id) else {
                continue;
            };
            let id = k.id.clone();
            let (pg1, pg2, pg3, pg4) = (page.clone(), page.clone(), page.clone(), page.clone());
            let remove_id = id.clone();
            let head = hrow()
                .w_full()
                .items_end()
                .gap(px(8.))
                .child(div().w(px(80.)).flex_none().child(field(
                    p,
                    SharedString::from(format!("tickets-kind-emoji-{id}")),
                    Some(t("Emoji").into_owned().into()),
                    &inputs.emoji,
                    None,
                    window,
                    cx,
                )))
                .child(div().flex_1().min_w_0().child(field(
                    p,
                    SharedString::from(format!("tickets-kind-name-{id}")),
                    Some(t("Name").into_owned().into()),
                    &inputs.name,
                    Some(32),
                    window,
                    cx,
                )))
                .when(can, |d| {
                    let tip = t("Remove this kind").into_owned();
                    d.child(
                        parts::toolbar_button(
                            p,
                            SharedString::from(format!("tickets-kind-remove-{id}")),
                            L::Trash,
                            18.,
                        )
                        .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
                        .on_click(move |_, _, cx| {
                            let _ = pg1.update(cx, |this, cx| this.remove_kind(&remove_id, cx));
                        }),
                    )
                });
            let roles_id = id.clone();
            let chips: Option<AnyElement> = has_roles.then(|| {
                role_chips(
                    p,
                    self.state.read(cx),
                    &format!("tickets-kind-roles-{id}"),
                    &self.server,
                    &k.staff_roles,
                    Some(MAX_ROLES),
                    None,
                    !can,
                    Rc::new(move |roles, _, cx| {
                        let _ = pg2.update(cx, |this, cx| {
                            if let Some(t) = this.draft.types.iter_mut().find(|t| t.id == roles_id)
                            {
                                t.staff_roles = roles;
                            }
                            cx.notify();
                        });
                    }),
                )
            });
            // KindExtras: its category and its own form
            let cat_id = id.clone();
            let extras_cat = choose(
                p,
                SharedString::from(format!("tickets-kind-category-{id}")),
                Some(t("Its tickets go in").into_owned()),
                &k.category,
                category_options(t("The category for every ticket").into_owned(), cats),
                260.,
                move |v, _, cx| {
                    let _ = pg3.update(cx, |this, cx| {
                        if let Some(t) = this.draft.types.iter_mut().find(|t| t.id == cat_id) {
                            t.category = v;
                        }
                        cx.notify();
                    });
                },
            );
            let form_id = id.clone();
            let own_form = hrow()
                .w_full()
                .items_center()
                .gap(px(12.))
                .child(parts::toggle(
                    p,
                    SharedString::from(format!("tickets-kind-form-switch-{id}")),
                    k.form.is_some(),
                    move |on, w, cx| {
                        let _ = pg4.update(cx, |this, cx| this.set_kind_form(&form_id, on, w, cx));
                    },
                ))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(start(text(
                            t("Its own form when opening").into_owned(),
                            14.,
                            20.,
                            FontWeight::MEDIUM,
                            p.fg_primary,
                        )))
                        .child(helper(
                            p,
                            t("Off: the form for every ticket, if there is one.").into_owned(),
                        )),
                );
            let card = v_flex()
                .w_full()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(parts::border_subtle())
                .child(head)
                .child(field(
                    p,
                    SharedString::from(format!("tickets-kind-description-{id}")),
                    Some(t("Line under it in a menu (optional)").into_owned().into()),
                    &inputs.description,
                    Some(100),
                    window,
                    cx,
                ))
                .when_some(chips, |d, chips| {
                    d.child(label(
                        p,
                        t("Answered by (none: the roles above)").into_owned(),
                    ))
                    .child(chips)
                })
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(12.))
                        .pt(px(4.))
                        .child(extras_cat)
                        .child(own_form)
                        .when_some(inputs.form.clone(), |d, f| {
                            d.child(
                                div()
                                    .w_full()
                                    .p(px(12.))
                                    .rounded(px(8.))
                                    .bg(p.card)
                                    .child(f),
                            )
                        }),
                );
            kinds = kinds.child(card);
        }
        kinds = kinds.child(counter(
            p,
            &self.state,
            &self.server,
            self.draft.types.len(),
            max,
            raised,
        ));
        if self.draft.types.len() < max {
            kinds = kinds.child(
                hrow().child(
                    parts::button(
                        p,
                        "tickets-add-type",
                        t("Add a kind").into_owned(),
                        Variant::Tonal,
                    )
                    .h(px(32.))
                    .when(!can, |d| d.opacity(0.5))
                    .when(can, |d| {
                        d.on_click(cx.listener(|this, _, w, cx| this.add_kind(w, cx)))
                    }),
                ),
            );
        }
        let kinds = parts::section(t("Kinds of ticket").into_owned())
            .description(
                t("With kinds, a member chooses one when opening a ticket, and each kind can go to roles of its own. Without any, there is one kind of ticket.")
                    .into_owned(),
            )
            .child(kinds)
            .render(p);

        let entry = self.label.as_ref().map(|l| {
            parts::section(t("Name of the entry").into_owned())
                .description(
                    t("What members see in the server's menu. Empty: \"Open a ticket\".")
                        .into_owned(),
                )
                .child(inside().child(field(p, "tickets-label", None, l, Some(32), window, cx)))
                .render(p)
        });
        let first = self.message.as_ref().map(|m| {
            parts::section(t("First message in a ticket").into_owned())
                .child(inside().child(studio::area(
                    p,
                    "tickets-message".into(),
                    String::new(),
                    m,
                    500,
                    window,
                    cx,
                )))
                .render(p)
        });
        v_flex()
            .w_full()
            .gap(px(32.))
            .child(who)
            .child(kinds)
            .children(entry)
            .children(first)
            .into_any_element()
    }

    fn render_rules(
        &mut self,
        p: &Palette,
        perks: &ServerPerks,
        cats: &[(String, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let d = self.draft.clone();
        // ticket channels
        let mut names = inside();
        if let Some(input) = &self.name_format {
            names = names.child(field(
                p,
                "tickets-name-format",
                Some(t("Name of a new ticket").into_owned().into()),
                input,
                Some(32),
                window,
                cx,
            ));
            let mut fill = hrow().flex_wrap().items_center().gap(px(6.)).child(text(
                t("Fill in:").into_owned(),
                13.,
                18.,
                FontWeight::NORMAL,
                p.fg_secondary,
            ));
            for part in NAME_PARTS {
                let input = input.clone();
                fill = fill.child(
                    parts::button(
                        p,
                        SharedString::from(format!("tickets-name-part-{part}")),
                        part,
                        Variant::Outlined,
                    )
                    .h(px(26.))
                    .on_click(move |_, w, cx| {
                        input.update(cx, |i, cx| {
                            let v = format!("{}{part}", i.value());
                            i.set_value(v, w, cx);
                        });
                    }),
                );
            }
            names = names.child(fill).child(
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .child(Icon::new(L::Hash).size(px(16.)).text_color(p.fg_muted))
                    .child(text(
                        sample_name(&d.name_format, &t("support"), "sara"),
                        14.,
                        20.,
                        FontWeight::MEDIUM,
                        p.fg_secondary,
                    )),
            );
        }
        let channels = parts::section(t("Ticket channels").into_owned())
            .description(
                t("The name a new ticket's channel gets. Closed tickets are called closed-0042.")
                    .into_owned(),
            )
            .child(names)
            .render(p);

        // limits
        let number = |id: &'static str, value: i64, max: i64, set: fn(&mut Draft, i64)| {
            let pg = page.clone();
            number_choice(p, id, value, max, move |n, cx| {
                let _ = pg.update(cx, |this, cx| {
                    set(&mut this.draft, n);
                    cx.notify();
                });
            })
        };
        let limits = parts::section(t("Limits").into_owned())
            .row(
                row(
                    "tickets-max-open-row",
                    t("Open tickets per member").into_owned(),
                )
                .icon(L::Ticket)
                .description(
                    t("With one, opening again takes them to the ticket they have.").into_owned(),
                )
                .control(number("tickets-max-open", d.max_open, 5, |d, n| {
                    d.max_open = n
                })),
            )
            .row(
                row(
                    "tickets-per-hour-row",
                    t("New tickets per member in an hour").into_owned(),
                )
                .icon(L::Clock)
                .description(t("Keeps one member from filling the channel list.").into_owned())
                .control(number("tickets-per-hour", d.per_hour, 10, |d, n| {
                    d.per_hour = n
                })),
            )
            .render(p);

        // who can open
        let pg = page.clone();
        let openers: AnyElement =
            if super::channel::ordered_roles(self.state.read(cx), &self.server).is_empty() {
                parts::note(
                    p,
                    t("This server has no roles yet: every member can.").into_owned(),
                )
                .into_any_element()
            } else {
                role_chips(
                    p,
                    self.state.read(cx),
                    "tickets-open-roles",
                    &self.server,
                    &d.open_roles,
                    Some(MAX_ROLES),
                    None,
                    false,
                    Rc::new(move |roles, _, cx| {
                        let _ = pg.update(cx, |this, cx| {
                            this.draft.open_roles = roles;
                            cx.notify();
                        });
                    }),
                )
            };
        let who = parts::section(t("Who can open a ticket").into_owned())
            .description(
                t("No role chosen: every member. With roles: only members who have one of them.")
                    .into_owned(),
            )
            .child(inside().child(openers))
            .render(p);

        // closing
        let archive_locked = perks.locked("ticket_archive") && d.closed_category.is_empty();
        let pg = page.clone();
        let closed_to: AnyElement = if archive_locked {
            text(
                t("They stay where they are").into_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_muted,
            )
            .into_any_element()
        } else {
            choose(
                p,
                "tickets-closed-category",
                None,
                &d.closed_category,
                category_options(t("They stay where they are").into_owned(), cats),
                220.,
                move |v, _, cx| {
                    let _ = pg.update(cx, |this, cx| {
                        this.draft.closed_category = v;
                        cx.notify();
                    });
                },
            )
            .into_any_element()
        };
        let (pg1, pg2) = (page.clone(), page.clone());
        let mut closing = parts::section(t("Closing").into_owned());
        if let Some(n) = perk_note(
            p,
            &self.state,
            &self.server,
            perks,
            "ticket_archive",
            !d.closed_category.is_empty(),
        ) {
            closing = closing.child(div().p(px(12.)).child(n));
        }
        let closing = closing
            .row(
                row("tickets-closed-row", t("Closed tickets go to").into_owned())
                    .icon(L::Archive)
                    .description(t("Keeps open tickets apart from finished ones.").into_owned())
                    .control(closed_to),
            )
            .row(
                row(
                    "tickets-staff-close-row",
                    t("Only the team closes tickets").into_owned(),
                )
                .icon(L::ShieldCheck)
                .description(t("The member who opened it can't close it.").into_owned())
                .control(parts::toggle(
                    p,
                    "tickets-staff-close",
                    d.staff_close_only,
                    move |on, _, cx| {
                        let _ = pg1.update(cx, |this, cx| {
                            this.draft.staff_close_only = on;
                            cx.notify();
                        });
                    },
                )),
            )
            .row(
                row("tickets-rating-row", t("Ask how the help was").into_owned())
                    .icon(L::Star)
                    .description(
                        t("A member closing their ticket gives 1 to 5 stars.").into_owned(),
                    )
                    .control(parts::toggle(
                        p,
                        "tickets-rating",
                        !d.no_rating,
                        move |on, _, cx| {
                            let _ = pg2.update(cx, |this, cx| {
                                this.draft.no_rating = !on;
                                cx.notify();
                            });
                        },
                    )),
            )
            .render(p);

        // the log
        let mut logs = vec![(String::new(), t("No log").into_owned())];
        logs.extend(
            super::joining::text_channels(self.state.read(cx), &self.server)
                .into_iter()
                .map(|(id, name)| (id, hash(&name))),
        );
        let pg = page.clone();
        let log = parts::section(t("Ticket log").into_owned())
            .description(t("The server writes a line there when a ticket is opened, taken, closed or opened again, with who did it.").into_owned())
            .row(row("tickets-log-row", t("Log channel").into_owned()).icon(L::ScrollText).control(choose(
                p,
                "tickets-log",
                None,
                &d.log_channel,
                logs,
                220.,
                move |v, _, cx| {
                    let _ = pg.update(cx, |this, cx| {
                        this.draft.log_channel = v;
                        cx.notify();
                    });
                },
            )))
            .render(p);

        // the bot
        let bots = self.bots.clone().unwrap_or_default();
        let bot_locked = perks.locked("ticket_bot") && d.bot.is_empty();
        let mut options = vec![(String::new(), t("No bot").into_owned())];
        options.extend(bots.iter().cloned());
        if !d.bot.is_empty() && !bots.iter().any(|b| b.0 == d.bot) {
            options.push((d.bot.clone(), d.bot.clone()));
        }
        let pg = page.clone();
        let bot_control: AnyElement = if bot_locked {
            text(
                t("No bot").into_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_muted,
            )
            .into_any_element()
        } else {
            choose(
                p,
                "ticket-bot",
                None,
                &d.bot,
                options,
                220.,
                move |v, _, cx| {
                    let _ = pg.update(cx, |this, cx| {
                        this.draft.bot = v;
                        cx.notify();
                    });
                },
            )
            .into_any_element()
        };
        let mut bot_row = row("tickets-bot-row", t("Connected bot").into_owned())
            .icon(L::Bot)
            .control(bot_control);
        if self.bots.as_ref().is_some_and(|b| b.is_empty()) {
            bot_row = bot_row.description(t("Add a bot to the server first (Apps).").into_owned());
        }
        let mut bot = parts::section(t("Ticket bot").into_owned()).description(
            t("A bot of this server joins every ticket. It can open tickets for members, close, take and remind, and it answers the buttons and menus of your own on the ticket messages.")
                .into_owned(),
        );
        if let Some(n) = perk_note(
            p,
            &self.state,
            &self.server,
            perks,
            "ticket_bot",
            !d.bot.is_empty(),
        ) {
            bot = bot.child(div().p(px(12.)).child(n));
        }
        let bot = bot.row(bot_row).render(p);

        v_flex()
            .w_full()
            .gap(px(32.))
            .child(channels)
            .child(limits)
            .child(who)
            .child(closing)
            .child(log)
            .child(bot)
            .into_any_element()
    }

    fn render_rooms(
        &mut self,
        p: &Palette,
        cats: &[(String, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let rooms = self.rooms(cx);
        let busy = self.rooms_busy || self.pending;
        let mut section = parts::section(t("Ticket rooms").into_owned()).description(
            t("A ticket room is a channel only for opening tickets: it has a ticket icon, everyone reads it and nobody but the managers writes there. Put a panel in it. Panels can also go in any other channel.")
                .into_owned(),
        );
        let shown: Vec<(String, String)> = {
            let s = self.state.read(cx);
            rooms
                .iter()
                .filter(|id| s.store.channels.contains_key(*id))
                .map(|id| (id.clone(), channel_name(s, id)))
                .collect()
        };
        for (id, name) in &shown {
            let pg = page.clone();
            let (all, gone) = (rooms.clone(), id.clone());
            section = section.row(
                row(SharedString::from(format!("tickets-room-{id}")), hash(name))
                    .icon(L::Ticket)
                    .control(
                        parts::button(
                            p,
                            SharedString::from(format!("tickets-room-drop-{id}")),
                            t("Not a room any more").into_owned(),
                            Variant::Text,
                        )
                        .h(px(32.))
                        .when(busy, |d| d.opacity(0.5))
                        .when(!busy, |d| {
                            d.on_click(move |_, _, cx| {
                                let next: Vec<String> =
                                    all.iter().filter(|r| **r != gone).cloned().collect();
                                let _ = pg.update(cx, |this, cx| this.set_rooms(next, cx));
                            })
                        }),
                    ),
            );
        }
        let mut more = inside();
        if shown.is_empty() {
            more = more.child(parts::note(p, t("No ticket rooms yet.").into_owned()));
        }
        if rooms.len() < MAX_ROOMS {
            let pg = page.clone();
            let ready = !busy && !self.room_name.read(cx).value().trim().is_empty();
            more = more.child(
                hrow()
                    .w_full()
                    .flex_wrap()
                    .items_end()
                    .gap(px(12.))
                    .child(div().flex_1().min_w(px(200.)).child(field(
                        p,
                        "room-name",
                        Some(t("New ticket room").into_owned().into()),
                        &self.room_name,
                        Some(32),
                        window,
                        cx,
                    )))
                    .child(choose(
                        p,
                        "room-category",
                        Some(t("In category").into_owned()),
                        &self.room_category,
                        category_options(t("No category").into_owned(), cats),
                        200.,
                        move |v, _, cx| {
                            let _ = pg.update(cx, |this, cx| {
                                this.room_category = v;
                                cx.notify();
                            });
                        },
                    ))
                    .child(
                        parts::button(
                            p,
                            "room-create",
                            t("Make the room").into_owned(),
                            Variant::Filled,
                        )
                        .h(px(38.))
                        .when(!ready, |d| d.opacity(0.5))
                        .when(ready, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| this.make_room(cx)))
                        }),
                    ),
            );
            let others: Vec<(String, String)> = plain_channels(self.state.read(cx), &self.server)
                .into_iter()
                .filter(|c| !rooms.contains(&c.0))
                .collect();
            if !others.is_empty() {
                let mut options = vec![(String::new(), t("Choose a channel").into_owned())];
                options.extend(others.into_iter().map(|(id, n)| (id, hash(&n))));
                let pg = page.clone();
                let ready = !busy && !self.room_existing.is_empty();
                let (all, add) = (rooms.clone(), self.room_existing.clone());
                let pg2 = page.clone();
                more = more.child(
                    hrow()
                        .w_full()
                        .flex_wrap()
                        .items_end()
                        .gap(px(12.))
                        .child(choose(
                            p,
                            "room-existing",
                            Some(t("Or make a channel you have a ticket room").into_owned()),
                            &self.room_existing,
                            options,
                            260.,
                            move |v, _, cx| {
                                let _ = pg.update(cx, |this, cx| {
                                    this.room_existing = v;
                                    cx.notify();
                                });
                            },
                        ))
                        .child(
                            parts::button(
                                p,
                                "room-adopt",
                                t("Make it a room").into_owned(),
                                Variant::Tonal,
                            )
                            .h(px(38.))
                            .when(!ready, |d| d.opacity(0.5))
                            .when(ready, |d| {
                                d.on_click(move |_, _, cx| {
                                    let mut next = all.clone();
                                    next.push(add.clone());
                                    let _ = pg2.update(cx, |this, cx| {
                                        this.room_existing.clear();
                                        this.set_rooms(next, cx);
                                    });
                                })
                            }),
                        ),
                );
            }
        }
        if let Some(e) = self.rooms_error.clone() {
            more = more.child(error_text(p, e));
        }
        section.child(more).render(p)
    }

    fn render_panels(
        &mut self,
        p: &Palette,
        perks: &ServerPerks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let busy = self.panels_busy;
        let rooms = self.rooms(cx);
        if self.editing.is_some() {
            return self.render_panel_edit(p, &rooms, page, window, cx);
        }
        let panels = self.panels(cx);
        let any_channel = !plain_channels(self.state.read(cx), &self.server).is_empty();
        let mut section = parts::section(t("Panels").into_owned())
            .description(t("A panel is a message the server posts in a channel, designed by you, with buttons or a menu that open a ticket.").into_owned());
        for panel in &panels {
            let id = str_of(panel, "id");
            let name = str_of(panel, "name");
            let ch = channel_name(self.state.read(cx), &str_of(panel, "channel"));
            if self.confirm_panel.as_deref() == Some(id.as_str()) {
                let (pg1, pg2) = (page.clone(), page.clone());
                let gone = id.clone();
                section = section.child(
                    inside()
                        .child(start(text(
                            t_args(
                                "Delete “{0}” and its message in #{1}? Open tickets stay.",
                                &[("0", name.as_str().into()), ("1", ch.as_str().into())],
                            ),
                            13.,
                            18.,
                            FontWeight::NORMAL,
                            p.fg_primary,
                        )))
                        .child(
                            hrow()
                                .map(crate::ui::kit::justify_row_end)
                                .gap(px(8.))
                                .child(
                                    parts::button(
                                        p,
                                        SharedString::from(format!("panel-cancel-{id}")),
                                        t("Cancel").into_owned(),
                                        Variant::Text,
                                    )
                                    .h(px(32.))
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = pg1.update(cx, |this, cx| {
                                                this.confirm_panel = None;
                                                cx.notify();
                                            });
                                        },
                                    ),
                                )
                                .child(
                                    parts::button(
                                        p,
                                        SharedString::from(format!("panel-delete-{id}")),
                                        t("Delete panel").into_owned(),
                                        Variant::Danger,
                                    )
                                    .h(px(32.))
                                    .when(busy, |d| d.opacity(0.5))
                                    .when(!busy, |d| {
                                        d.on_click(move |_, _, cx| {
                                            let _ = pg2.update(cx, |this, cx| {
                                                this.delete_panel(gone.clone(), cx)
                                            });
                                        })
                                    }),
                                ),
                        ),
                );
                continue;
            }
            let (pg1, pg2) = (page.clone(), page.clone());
            let (open, ask) = (panel.clone(), id.clone());
            section = section.row(
                row(SharedString::from(format!("panel-{id}")), name)
                    .icon(L::Megaphone)
                    .description(hash(&ch))
                    .control(
                        hrow()
                            .gap(px(8.))
                            .child(
                                parts::button(
                                    p,
                                    SharedString::from(format!("panel-edit-{id}")),
                                    t("Edit").into_owned(),
                                    Variant::Tonal,
                                )
                                .h(px(32.))
                                .when(busy, |d| d.opacity(0.5))
                                .when(!busy, |d| {
                                    d.on_click(move |_, _, cx| {
                                        let _ = pg1.update(cx, |this, cx| {
                                            this.start_panel(Some(open.clone()), cx)
                                        });
                                    })
                                }),
                            )
                            .child(
                                parts::button(
                                    p,
                                    SharedString::from(format!("panel-ask-{id}")),
                                    t("Delete").into_owned(),
                                    Variant::Text,
                                )
                                .h(px(32.))
                                .on_click(move |_, _, cx| {
                                    let _ = pg2.update(cx, |this, cx| {
                                        this.confirm_panel = Some(ask.clone());
                                        cx.notify();
                                    });
                                }),
                            ),
                    ),
            );
        }
        let (limit, raised) = perks.limit_of("ticket_panels");
        let max = limit.map(|m| m as usize).unwrap_or(MAX_PANELS);
        let mut more = inside();
        if panels.is_empty() {
            more = more.child(parts::note(p, t("No panels yet.").into_owned()));
        }
        more = more.child(counter(
            p,
            &self.state,
            &self.server,
            panels.len(),
            max,
            raised,
        ));
        if panels.len() < max {
            let ready = !busy && any_channel;
            more = more.child(
                hrow().child(
                    parts::button(p, "panel-new", t("New panel").into_owned(), Variant::Filled)
                        .h(px(32.))
                        .when(!ready, |d| d.opacity(0.5))
                        .when(ready, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| this.start_panel(None, cx)))
                        }),
                ),
            );
        }
        if let Some(e) = self.panels_error.clone() {
            more = more.child(error_text(p, e));
        }
        section.child(more).render(p)
    }

    fn render_panel_edit(
        &self,
        p: &Palette,
        rooms: &[String],
        page: WeakEntity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(edit) = &self.editing else {
            return div().into_any_element();
        };
        let all = plain_channels(self.state.read(cx), &self.server);
        let channels: Vec<(String, String)> = all
            .iter()
            .filter(|c| !edit.room || rooms.contains(&c.0))
            .map(|(id, n)| (id.clone(), hash(n)))
            .collect();
        let kinds_unsaved = self.draft.types != self.stored(cx).types;
        let issues = edit.studio.read(cx).issues(cx);
        let ready = !self.panels_busy
            && !edit.name.read(cx).value().trim().is_empty()
            && !edit.channel.is_empty()
            && issues.is_empty()
            && !kinds_unsaved;
        let (pg1, pg2, pg3, pg4) = (page.clone(), page.clone(), page.clone(), page);
        let first_room: Option<String> = all
            .iter()
            .find(|c| rooms.contains(&c.0))
            .map(|c| c.0.clone());
        let first_any: Option<String> = all.first().map(|c| c.0.clone());
        let where_ = parts::segmented(
            p,
            "panel-where",
            &edit.room,
            vec![
                (true, t("A ticket room").into_owned().into(), None),
                (false, t("Any channel").into_owned().into(), None),
            ],
            move |room, _, cx| {
                let (fr, fa) = (first_room.clone(), first_any.clone());
                let _ = pg1.update(cx, |this, cx| {
                    let rooms = this.rooms(cx);
                    if let Some(e) = this.editing.as_mut() {
                        e.room = room;
                        if room && !rooms.contains(&e.channel) {
                            e.channel = fr.unwrap_or_default();
                        } else if e.channel.is_empty() {
                            e.channel = fa.unwrap_or_default();
                        }
                    }
                    cx.notify();
                });
            },
        );
        let picker: AnyElement = if channels.is_empty() {
            helper(
                p,
                t("No ticket room yet: make one above, or choose Any channel.").into_owned(),
            )
            .into_any_element()
        } else {
            choose(
                p,
                "panel-channel",
                None,
                &edit.channel,
                channels,
                260.,
                move |v, _, cx| {
                    let _ = pg2.update(cx, |this, cx| {
                        if let Some(e) = this.editing.as_mut() {
                            e.channel = v;
                        }
                        cx.notify();
                    });
                },
            )
            .into_any_element()
        };
        let mut col = inside().child(
            hrow()
                .w_full()
                .flex_wrap()
                .items_start()
                .gap(px(12.))
                .child(div().flex_1().min_w(px(220.)).child(field(
                    p,
                    "panel-name",
                    Some(t("Name (only managers see it)").into_owned().into()),
                    &edit.name,
                    Some(32),
                    window,
                    cx,
                )))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(220.))
                        .gap(px(8.))
                        .child(label(p, t("Channel to post it in").into_owned()))
                        .child(where_)
                        .child(picker),
                ),
        );
        if kinds_unsaved {
            col = col.child(notice(
                p,
                t("Save your kinds of ticket first: a panel opens the kinds the server has saved.")
                    .into_owned(),
            ));
        }
        col = col.child(edit.studio.clone());
        if let Some(e) = self.panels_error.clone() {
            col = col.child(error_text(p, e));
        }
        col = col.child(
            hrow()
                .map(crate::ui::kit::justify_row_end)
                .gap(px(8.))
                .child(
                    parts::button(p, "panel-cancel", t("Cancel").into_owned(), Variant::Text)
                        .h(px(36.))
                        .on_click(move |_, _, cx| {
                            let _ = pg3.update(cx, |this, cx| {
                                this.editing = None;
                                cx.notify();
                            });
                        }),
                )
                .child(
                    parts::button(
                        p,
                        "panel-publish",
                        if edit.id.is_none() {
                            t("Post the panel")
                        } else {
                            t("Save and update the message")
                        }
                        .into_owned(),
                        Variant::Filled,
                    )
                    .h(px(36.))
                    .when(!ready, |d| d.opacity(0.5))
                    .when(ready, |d| {
                        d.on_click(move |_, _, cx| {
                            let _ = pg4.update(cx, |this, cx| this.publish(cx));
                        })
                    }),
                ),
        );
        parts::section(
            if edit.id.is_none() {
                t("New panel")
            } else {
                t("Edit panel")
            }
            .into_owned(),
        )
        .child(col)
        .render(p)
    }

    fn render_form(
        &mut self,
        p: &Palette,
        perks: &ServerPerks,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let stored = self.stored(cx);
        let in_use = stored.form.is_some() || stored.types.iter().any(|t| t.form.is_some());
        let note = perk_note(p, &self.state, &self.server, perks, "ticket_forms", in_use);
        let pg = page.clone();
        let mut section = parts::section(t("Form when opening a ticket").into_owned())
            .description(
                t("What a member fills in before their ticket opens: short or long answers, menus, choices, checkboxes, members, roles or channels. The server posts it as a card in the ticket. A kind can have its own form (Settings, under the kind).")
                    .into_owned(),
            )
            .row(
                row("form-switch-row", t("Ask with a form").into_owned())
                    .icon(L::NotebookPen)
                    .description(t("Off: the ticket opens at once.").into_owned())
                    .control(parts::toggle(p, "form-switch", self.draft.form.is_some(), move |on, w, cx| {
                        let _ = pg.update(cx, |this, cx| this.set_form(on, w, cx));
                    })),
            );
        if let Some(f) = &self.form {
            section = section.child(inside().child(f.clone()));
        }
        v_flex()
            .w_full()
            .gap(px(12.))
            .children(note)
            .child(section.render(p))
            .into_any_element()
    }

    fn render_messages(
        &mut self,
        p: &Palette,
        perks: &ServerPerks,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let stored = self.stored(cx);
        let in_use = [
            &stored.reminder,
            &stored.answers,
            &stored.reopened,
            &stored.claimed,
            &stored.deleted,
        ]
        .iter()
        .any(|b| b.is_some());
        let note = perk_note(
            p,
            &self.state,
            &self.server,
            perks,
            "ticket_custom_messages",
            in_use,
        );
        let which = self.which_message;
        let names: Vec<(&'static str, String)> = vec![
            ("welcome", t("When it opens").into_owned()),
            ("answers", t("Filled-in form").into_owned()),
            ("reminder", t("Reminder").into_owned()),
            ("claimed", t("When it's taken").into_owned()),
            ("closed", t("When it closes").into_owned()),
            ("reopened", t("When it's reopened").into_owned()),
            ("deleted", t("When it's deleted").into_owned()),
        ];
        let pg = page.clone();
        let pick = choose(
            p,
            "tickets-which-message",
            None,
            &which,
            names,
            260.,
            move |m, _, cx| {
                let _ = pg.update(cx, |this, cx| {
                    this.which_message = m;
                    cx.notify();
                });
            },
        );
        let hint = match which {
            "welcome" => t("The first words in a new ticket. Its buttons close, take, save the ticket or remind the member.").into_owned(),
            "answers" => t_args("The card with what the member filled in on the form. Put {slot} where the answers go.", &[("slot", "{answers}".into())]),
            "reminder" => t("Written when the team presses Remind: the member is notified.").into_owned(),
            "closed" => t("Written when a ticket closes, for the team: reopen, save the conversation or delete the ticket.").into_owned(),
            "claimed" => t_args("Written in the ticket when a team member takes it. {staff} is who took it.", &[("staff", "{staff}".into())]),
            "reopened" => t_args("Written in the ticket when the team opens it again. {staff} is who reopened it.", &[("staff", "{staff}".into())]),
            _ => t_args(
                "Written in the log room when a ticket is deleted: the ticket itself is gone. {staff} is who deleted it.",
                &[("staff", "{staff}".into())],
            ),
        };
        let mut top = inside().child(pick).child(helper(p, hint));
        if which == "welcome" && !self.draft.types.is_empty() {
            let mut kinds = vec![(String::new(), t("Every ticket").into_owned())];
            kinds.extend(self.draft.types.iter().map(|k| {
                let name = if k.name.is_empty() {
                    t("(no name)").into_owned()
                } else {
                    k.name.clone()
                };
                (
                    k.id.clone(),
                    [k.emoji.as_str(), name.as_str()]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" "),
                )
            }));
            let pg = page.clone();
            top = top.child(choose(
                p,
                "tickets-which-kind",
                Some(t("For").into_owned()),
                &self.which_kind,
                kinds,
                260.,
                move |k, _, cx| {
                    let _ = pg.update(cx, |this, cx| {
                        this.which_kind = k;
                        cx.notify();
                    });
                },
            ));
        }
        let designed = self.design().is_some();
        let own = which == "welcome" && !self.which_kind.is_empty();
        let description = if which != "welcome" {
            t("Off: the server's own simple card.")
        } else if own {
            t("Off: tickets of this kind get the message for every ticket.")
        } else {
            t("Off: the plain message from Settings.")
        };
        let pg = page.clone();
        let flip: Rc<dyn Fn(&mut App)> = Rc::new(move |cx: &mut App| {
            let _ = pg.update(cx, |this, cx| {
                let next = if this.design().is_some() {
                    None
                } else {
                    templates(place_of(this.which_message), &[])
                        .into_iter()
                        .next()
                        .map(|t| t.blocks)
                };
                this.set_design(next);
                this.studio = None;
                cx.notify();
            });
        });
        let (f1, f2) = (flip.clone(), flip);
        let section = parts::section(t("Messages in a ticket").into_owned())
            .description(
                t("Design every message the server writes in a ticket: when it opens, what the member filled in, when the team reminds them, and when it is taken, closed, reopened or deleted.")
                    .into_owned(),
            )
            .child(top)
            .row(
                row("welcome-switch-row", if own { t("Its own message") } else { t("A designed message") }.into_owned())
                    .icon(L::Paintbrush)
                    .description(description.into_owned())
                    .on_click(move |_, cx| f1(cx))
                    .control(parts::toggle(p, "welcome-switch", designed, move |_, _, cx| f2(cx))),
            )
            .render(p);
        let studio = self
            .studio
            .as_ref()
            .map(|(_, s)| parts::untitled().child(inside().child(s.clone())).render(p));
        v_flex()
            .w_full()
            .gap(px(32.))
            .children(note)
            .child(section)
            .children(studio)
            .into_any_element()
    }

    /// `TicketBoard`: the tickets the viewer can see, newest first.
    fn render_board(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let Some(sv) = s.store.servers.get(&self.server) else {
            return div().into_any_element();
        };
        let mut tickets: Vec<(String, String, Value)> = sv
            .channels
            .iter()
            .filter_map(|id| {
                let v = serde_json::to_value(s.store.channels.get(id)?).ok()?;
                let tk = v.get("ticket").filter(|t| t.is_object())?.clone();
                Some((id.clone(), str_of(&v, "name"), tk))
            })
            .collect();
        if tickets.is_empty() {
            return div().into_any_element();
        }
        tickets.sort_by_key(|(_, _, tk)| std::cmp::Reverse(tk["number"].as_u64().unwrap_or(0)));
        let closed = |tk: &Value| tk["closed"].as_bool() == Some(true);
        let open = tickets.iter().filter(|x| !closed(&x.2)).count();
        let taken = tickets
            .iter()
            .filter(|x| !closed(&x.2) && x.2["claimed_by"].is_string())
            .count();
        let name_of = |id: &str| {
            s.store
                .user(id)
                .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                .unwrap_or_default()
        };
        let count = |n: usize, l: String| {
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(4.))
                .p(px(12.))
                .rounded(px(8.))
                .bg(p.card)
                .child(start(text(
                    n.to_string(),
                    20.,
                    26.,
                    FontWeight::BOLD,
                    p.fg_primary,
                )))
                .child(start(text(l, 12., 16., FontWeight::NORMAL, p.fg_secondary)))
        };
        let counts = hrow()
            .w_full()
            .gap(px(8.))
            .child(count(open, t("Open").into_owned()))
            .child(count(taken, t("Taken").into_owned()))
            .child(count(tickets.len() - open, t("Closed").into_owned()))
            .child(div().flex_1());
        let mut section = parts::section(t("Tickets you can see").into_owned())
            .description(t("Open, taken and closed tickets, newest first.").into_owned())
            .child(inside().child(counts));
        for (id, name, tk) in tickets.into_iter().take(50) {
            let state_word = if closed(&tk) {
                t("Closed").into_owned()
            } else if let Some(by) = tk["claimed_by"].as_str() {
                tf("Taken by {0}", &[name_of(by).as_str().into()])
            } else {
                t("Waiting").into_owned()
            };
            let line = [
                tk["kind"].as_str().unwrap_or_default().to_owned(),
                name_of(tk["opener"].as_str().unwrap_or_default()),
                state_word,
            ]
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            let (st, server, channel) = (self.state.clone(), self.server.clone(), id.clone());
            section = section.row(
                row(SharedString::from(format!("ticket-board-{id}")), name)
                    .icon(L::Ticket)
                    .description(line)
                    .navigational()
                    .on_click(move |_, cx| {
                        let (server, channel) = (server.clone(), channel.clone());
                        st.update(cx, |s, cx| {
                            s.close_settings(cx);
                            s.navigate(Route::Channel { server, channel }, cx);
                        });
                    }),
            );
        }
        section.render(p)
    }
}
