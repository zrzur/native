//! (lane devportal) The Commands tab of an application, ported from
//! `settings/user/bots/CommandManager.tsx`, `commandForm.ts` ([`form`]),
//! `commands.ts` and the `Commands` wrapper of `src/interface/Developers.tsx`.
//!
//! | web                         | here                                   |
//! |-----------------------------|----------------------------------------|
//! | `Commands`, `readCommands`, `commandCache` | [`CommandsTab`], `load`, `CACHE` |
//! | `CommandManager` (list)     | `render_list`                          |
//! | `CommandCard`               | `command_card`                         |
//! | `CommandEditor`             | `render_editor`                        |
//! | `Localized`                 | `localized`                            |
//! | `OptionList`, `OptionEditor`| `option_list`, `option_editor`         |
//! | `Choices`, `NumberField`    | `choices`, `field_el`                  |
//! | `Preview`                   | `preview`                              |
//! | `JsonTools`                 | `json_tools`                           |
//! | `useProblemText`            | [`problem_text`]                       |
//! | `usePermissionNames` (OAuth.tsx) | [`permission_names`]              |
//!
//! Saving sends the whole list with `PUT /applications/:id/commands`, as a
//! bot does at start-up, after checking nobody changed the list since it
//! was read; deleting uses `DELETE /applications/:id/commands/:command`.

pub mod form;

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::{Locale, t, t_args};

use self::form::{
    CommandDraft, FORM_LOCALES, OPTION_TYPES, OptionDraft, ParseFail, Problem, Rule, blank_choice,
    blank_command, blank_option, clip, from_command, has_permission, is_numeric, is_subcommand,
    limits, raw_data, signature_of, takes_choices, to_data, toggle_permission,
    validate_command_set,
};
use crate::state::{AppState, Route};
use crate::ui::home_kit::{self as kit, js, tok};
use crate::ui::modals::kit as fkit;
use crate::ui::settings::parts::{self, Variant, hrow, row, untitled};
use crate::ui::{arg, is_rtl, tf};

/// `commandCache`: each bot's commands as last read, shown at once while
/// the server is asked again.
static CACHE: LazyLock<Mutex<HashMap<String, Vec<Value>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// (lane accounts) The bots' commands read belong to the account left.
pub fn forget_cache() {
    if let Ok(mut c) = CACHE.lock() {
        c.clear();
    }
}

/// `usePermissionNames` (OAuth.tsx): the permissions a bot or a command asks for.
pub fn permission_names() -> Vec<(i64, String)> {
    [
        (0, "Manage channels"),
        (1, "Manage server"),
        (2, "Manage permissions"),
        (3, "Manage roles"),
        (6, "Kick members"),
        (7, "Ban members"),
        (8, "Time out members"),
        (9, "Assign roles"),
        (11, "Manage nicknames"),
        (20, "View channels"),
        (21, "Read message history"),
        (22, "Send messages"),
        (23, "Manage messages"),
        (24, "Manage webhooks"),
        (26, "Send embeds"),
        (27, "Upload files"),
        (29, "React"),
        (30, "Connect to voice"),
        (31, "Speak"),
        (37, "Mention everyone"),
    ]
    .into_iter()
    .map(|(n, key)| (1i64 << n, t(key).into_owned()))
    .collect()
}

/// `useOptionTypeNames`
fn option_type_name(ty: &str) -> String {
    match ty {
        "String" => t("Text"),
        "Integer" => t("Whole number"),
        "Number" => t("Number"),
        "Boolean" => t("Yes or no"),
        "User" => t("User"),
        "Role" => t("Role"),
        "Channel" => t("Channel"),
        "Mentionable" => t("User or role"),
        "Attachment" => t("File"),
        "SubCommand" => t("Sub-command"),
        _ => t("Sub-command group"),
    }
    .into_owned()
}

/// `useCommandTypeNames`
fn command_type_name(ty: &str) -> String {
    match ty {
        "User" => t("User menu"),
        "Message" => t("Message menu"),
        _ => t("Slash command"),
    }
    .into_owned()
}

/// `useProblemText`: a problem in plain words.
pub fn problem_text(p: &Problem) -> String {
    let max = || [("max", arg(p.max.unwrap_or(0).to_string()))];
    match p.rule {
        Rule::NameLength
        | Rule::DescriptionLength
        | Rule::ChoiceNameLength
        | Rule::ChoiceValueLength => t_args("Use 1 to {max} characters.", &max()),
        Rule::NameChars => {
            t("Use lowercase letters, digits, - and _ only, without spaces.").into_owned()
        }
        Rule::MenuNameSpaces => t("No spaces at the start or the end.").into_owned(),
        Rule::ControlChars => t("Remove the hidden control characters.").into_owned(),
        Rule::TooManyLocalizations => t_args("At most {max} languages.", &max()),
        Rule::BadLocale => t("A language tag is not valid.").into_owned(),
        Rule::SubcommandExtras => {
            t("A sub-command takes only a name, a description and options.").into_owned()
        }
        Rule::GroupNotTop => t("Groups can only be at the top level.").into_owned(),
        Rule::GroupEmpty => t("A group needs at least one sub-command.").into_owned(),
        Rule::GroupOnlySubcommands => t("A group holds only sub-commands.").into_owned(),
        Rule::SubcommandTooDeep => t("Sub-commands go at most one group deep.").into_owned(),
        Rule::SubcommandNested => t("A sub-command cannot hold sub-commands.").into_owned(),
        Rule::OptionsOnlyForSubcommands => {
            t("Only sub-commands and groups hold options.").into_owned()
        }
        Rule::ChoicesNotAllowed => t("Only text and number options take choices.").into_owned(),
        Rule::ChoicesAndAutocomplete => {
            t("Use choices or suggestions while typing, not both.").into_owned()
        }
        Rule::ChoiceCount => t_args("Give 1 to {max} choices.", &max()),
        Rule::DuplicateChoice => t("Two choices have this name.").into_owned(),
        Rule::ChoiceValueType => t("The value must fit the option type.").into_owned(),
        Rule::AutocompleteNotAllowed => {
            t("Only text and number options can suggest while typing.").into_owned()
        }
        Rule::MinMaxType | Rule::LengthType | Rule::ChannelTypesType => {
            t("This option type has no such limit.").into_owned()
        }
        Rule::Bound => {
            t("Enter a number between -9007199254740991 and 9007199254740991.").into_owned()
        }
        Rule::BoundWhole => t("Enter a whole number.").into_owned(),
        Rule::MinAboveMax => t("The minimum is larger than the maximum.").into_owned(),
        Rule::LengthRange => t_args(
            "Lengths go from 0 to {max}, and the minimum is not above the maximum.",
            &max(),
        ),
        Rule::ChannelTypes => t("Pick each channel type once.").into_owned(),
        Rule::TooManyOptions => t_args("At most {max} options on each level.", &max()),
        Rule::MixedSubcommands => {
            t("Sub-commands and plain options cannot be mixed on one level.").into_owned()
        }
        Rule::DuplicateOption => t("Two options have this name.").into_owned(),
        Rule::RequiredAfterOptional => {
            t("Required options come before optional ones.").into_owned()
        }
        Rule::MenuNoDescription | Rule::MenuNoOptions => {
            t("Menu commands have no description and no options.").into_owned()
        }
        Rule::TotalCharacters => t_args(
            "All names, descriptions and choices together have more than {max} characters.",
            &max(),
        ),
        Rule::NegativePermissions => t("Pick the permissions from the list.").into_owned(),
        Rule::DuplicateCommand => t("A command of this type already has this name.").into_owned(),
        Rule::BadShape => t("This entry has a field of the wrong type.").into_owned(),
        Rule::TooManyCommands => t_args("At most {max} commands of this type.", &max()),
    }
}

/// The save's answer: saved (the fresh list), or the list changed since
/// it was read (`ListChangedError`).
enum Saved {
    Done(Vec<Value>),
    Changed(String, Vec<Value>),
}

/// `CommandEditor`'s state
struct Editor {
    draft: CommandDraft,
    /// the command when the editor opened, to tell if it changed
    opened: String,
    others: Vec<Value>,
    leaving: bool,
    tried: bool,
    busy: bool,
    error: Option<String>,
    baseline: String,
    changed: bool,
    preview_lang: &'static str,
}

impl Editor {
    fn dirty(&self) -> bool {
        to_data(&self.draft).to_string() != self.opened
    }

    /// `nextList`: the whole list as it would be saved, this command in its place.
    fn next_list(&self) -> (Vec<Value>, usize) {
        let mine = to_data(&self.draft);
        let id = self.draft.id.as_deref();
        // commands nobody edits go back exactly as the server has them
        let mut list: Vec<Value> = self
            .others
            .iter()
            .filter(|c| id.is_none() || js(c, "_id") != id)
            .map(raw_data)
            .collect();
        let at = id.and_then(|id| self.others.iter().position(|c| js(c, "_id") == Some(id)));
        let index = at.unwrap_or(list.len()).min(list.len());
        list.insert(index, mine);
        (list, index)
    }

    /// `problems` (this command, paths inside it) and `otherProblems`.
    fn problems(&self) -> (Vec<Problem>, Vec<Problem>) {
        let (list, index) = self.next_list();
        let own = index.to_string();
        let prefix = format!("{index}.");
        let (mut mine, mut others) = (vec![], vec![]);
        for p in validate_command_set(&list) {
            if p.path == own {
                mine.push(Problem {
                    path: String::new(),
                    ..p
                });
            } else if let Some(rest) = p.path.strip_prefix(&prefix) {
                mine.push(Problem {
                    path: rest.to_owned(),
                    ..p.clone()
                });
            } else {
                others.push(p);
            }
        }
        (mine, others)
    }
}

/// `Commands` + `CommandManager`
pub struct CommandsTab {
    state: Entity<AppState>,
    bot_id: String,
    commands: Option<Vec<Value>>,
    editor: Option<Editor>,
    notice: Option<String>,
    error: Option<String>,
    confirming: Option<String>,
    /// the editor's text fields, by field key (see `set_field`)
    fields: HashMap<String, Entity<InputState>>,
    /// open "Names in other languages" boxes, by owner key (`cmd`, `o<key>`)
    open_locales: HashSet<String>,
    json_open: bool,
    import: Entity<TextareaState>,
    import_problem: Option<String>,
    import_error: Option<String>,
    import_confirm: bool,
    import_baseline: String,
    import_changed: bool,
    /// the import field empties on the next frame (a window is needed)
    import_clear: bool,
    copied: bool,
    /// the list could not be read (nothing to show yet)
    load_error: Option<String>,
}

impl CommandsTab {
    pub fn new(
        state: Entity<AppState>,
        bot_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let import = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(6)
                .placeholder(r#"[{ "name": "hello", "description": "Say hello" }]"#)
        });
        cx.subscribe_in(
            &import,
            window,
            |this: &mut Self, _, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.import_confirm = false;
                    cx.notify();
                }
            },
        )
        .detach();
        // debug: `cmd-new`, `cmd-edit <name>`, `cmd-delete <name>`, `cmd-field <key> <text>`
        // (keys: name, description, nl.ar, o0.name, o0.min_value, c0.1.value…), `cmd-type <ChatInput|User|Message>`,
        // `cmd-add-option`, `cmd-option-type <i> <type>`, `cmd-required <i>`, `cmd-add-choice <i>`, `cmd-perm <bit>`,
        // `cmd-locales`, `cmd-lang <ar|en|de>`, `cmd-save`, `cmd-cancel`, `cmd-json`, `cmd-import <json>`, `cmd-import-go`
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev
                    && cmd.name.starts_with("cmd-")
                {
                    this.dev(cmd.name.as_str(), cmd.arg.trim(), window, cx);
                }
            },
        )
        .detach();
        let cached = CACHE.lock().ok().and_then(|c| c.get(&bot_id).cloned());
        let mut this = Self {
            state,
            bot_id,
            commands: cached,
            editor: None,
            notice: None,
            error: None,
            confirming: None,
            fields: HashMap::new(),
            open_locales: HashSet::new(),
            json_open: false,
            import,
            import_problem: None,
            import_error: None,
            import_confirm: false,
            import_baseline: String::new(),
            import_changed: false,
            import_clear: false,
            copied: false,
            load_error: None,
        };
        // a failed refresh keeps what is shown
        this.load(cx);
        this
    }

    /// a command is being written, or a list waits in the import field
    pub fn has_unsaved(&self, cx: &gpui::App) -> bool {
        self.editor.is_some() || !self.import.read(cx).value().trim().is_empty()
    }

    fn keep(&mut self, list: Vec<Value>) {
        self.load_error = None;
        if let Ok(mut c) = CACHE.lock() {
            c.insert(self.bot_id.clone(), list.clone());
        }
        self.commands = Some(list);
    }

    /// `readCommands` / `load`
    fn load(&mut self, cx: &mut Context<Self>) {
        self.load_error = None;
        let app = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.app_global_commands(&app).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => this.keep(as_list(v)),
                    Err(e) => this.load_error = this.commands.is_none().then_some(e),
                }
                cx.notify();
            },
        );
    }

    /// `saveChecked`: reload, compare with `baseline`, `PUT`, reload.
    fn save_checked(
        &mut self,
        list: Vec<Value>,
        baseline: String,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<Saved, String>, &mut Context<Self>) + 'static,
    ) {
        let app = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                let fresh = as_list(api.app_global_commands(&app).await?);
                let now = signature_of(&fresh);
                if now != baseline {
                    return Ok(Saved::Changed(now, fresh));
                }
                api.set_app_global_commands(&app, Value::Array(list))
                    .await?;
                Ok(Saved::Done(as_list(api.app_global_commands(&app).await?)))
            },
            move |this: &mut Self, r, cx| {
                if let Ok(Saved::Done(l) | Saved::Changed(_, l)) = &r {
                    this.keep(l.clone());
                }
                done(this, r, cx);
                cx.notify();
            },
        );
    }

    fn open(&mut self, draft: CommandDraft, cx: &mut Context<Self>) {
        self.notice = None;
        self.error = None;
        self.fields.clear();
        self.open_locales.clear();
        let others = self.commands.clone().unwrap_or_default();
        let lang = match zrzur_i18n::locale() {
            Locale::Ar => "ar",
            Locale::De => "de",
            _ => "en",
        };
        self.editor = Some(Editor {
            opened: to_data(&draft).to_string(),
            baseline: signature_of(&others),
            others,
            draft,
            leaving: false,
            tried: false,
            busy: false,
            error: None,
            changed: false,
            preview_lang: lang,
        });
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        self.fields.clear();
        cx.notify();
    }

    /// `remove`: the first press asks, the second deletes.
    fn remove(&mut self, id: String, cx: &mut Context<Self>) {
        if self.confirming.as_deref() != Some(id.as_str()) {
            self.confirming = Some(id);
            cx.notify();
            return;
        }
        self.confirming = None;
        self.error = None;
        let app = self.bot_id.clone();
        let gone = id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                api.delete_app_global_command(&app, &id).await?;
                // deleted: a failed read after it is no failed delete
                Ok(api.app_global_commands(&app).await.ok().map(as_list))
            },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(l) => {
                        let left = || {
                            this.commands
                                .iter()
                                .flatten()
                                .filter(|c| js(c, "_id") != Some(gone.as_str()))
                                .cloned()
                                .collect()
                        };
                        let l = l.unwrap_or_else(left);
                        this.keep(l);
                        this.notice = Some(t("Command deleted.").into_owned());
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `CommandEditor.save`
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(ed) = &mut self.editor else { return };
        ed.tried = true;
        ed.error = None;
        let (mine, others) = ed.problems();
        if !mine.is_empty() || !others.is_empty() || ed.busy {
            cx.notify();
            return;
        }
        ed.busy = true;
        ed.changed = false;
        let (list, _) = ed.next_list();
        let baseline = ed.baseline.clone();
        cx.notify();
        self.save_checked(list, baseline, cx, |this, r, _| match r {
            Ok(Saved::Done(_)) => {
                this.editor = None;
                this.fields.clear();
                this.notice = Some(t("Saved. People see the change at once.").into_owned());
            }
            Ok(Saved::Changed(sig, fresh)) => {
                if let Some(ed) = &mut this.editor {
                    // reloaded: the next save checks against what is there now
                    ed.busy = false;
                    ed.baseline = sig;
                    ed.others = fresh;
                    ed.changed = true;
                }
            }
            Err(e) => {
                if let Some(ed) = &mut this.editor {
                    ed.busy = false;
                    ed.error = Some(e);
                }
            }
        });
    }

    /// `JsonTools.importList`
    fn import_list(&mut self, cx: &mut Context<Self>) {
        self.import_problem = None;
        self.import_error = None;
        let source = self.import.read(cx).value().to_string();
        let parsed = match form::parse_command_list(&source) {
            Ok(l) => l,
            Err(fail) => {
                self.import_confirm = false;
                self.import_problem = Some(match fail {
                    ParseFail::NotJson => t("This is not valid JSON.").into_owned(),
                    ParseFail::NotList => t("Paste a list: [ { … }, { … } ].").into_owned(),
                    ParseFail::BadShape(i) => tf(
                        "Entry {0} has a field of the wrong type. The Slash commands page shows each field.",
                        &[(i + 1).into()],
                    ),
                    ParseFail::NotCommand => t("Every entry needs at least a name.").into_owned(),
                });
                cx.notify();
                return;
            }
        };
        let problems = validate_command_set(&parsed);
        if let Some(first) = problems.first() {
            self.import_confirm = false;
            let index: usize = first
                .path
                .split('.')
                .next()
                .and_then(|i| i.parse().ok())
                .unwrap_or(0);
            let name = parsed.get(index).and_then(|c| js(c, "name")).unwrap_or("");
            let prefix = if name.is_empty() {
                String::new()
            } else {
                format!("{name}: ")
            };
            self.import_problem = Some(format!("{prefix}{}", problem_text(first)));
            cx.notify();
            return;
        }
        if !self.import_confirm {
            self.import_baseline = signature_of(self.commands.as_deref().unwrap_or(&[]));
            self.import_changed = false;
            self.import_confirm = true;
            cx.notify();
            return;
        }
        self.import_confirm = false;
        let baseline = self.import_baseline.clone();
        self.save_checked(parsed, baseline, cx, |this, r, _| match r {
            Ok(Saved::Done(_)) => {
                this.notice = Some(t("Commands imported and saved.").into_owned());
                this.import_clear = true;
            }
            Ok(Saved::Changed(..)) => this.import_changed = true,
            Err(e) => this.import_error = Some(e),
        });
    }

    fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (first, rest) = arg
            .split_once(' ')
            .map(|(a, b)| (a, b.trim()))
            .unwrap_or((arg, ""));
        let index = |s: &str| s.parse::<usize>().ok();
        let find = |this: &Self, name: &str| {
            this.commands
                .as_ref()
                .and_then(|l| l.iter().find(|c| js(c, "name") == Some(name)).cloned())
        };
        match name {
            "cmd-new" => self.open(blank_command(), cx),
            "cmd-edit" => {
                if let Some(c) = find(self, arg) {
                    self.open(from_command(&c), cx);
                }
            }
            "cmd-delete" => {
                if let Some(id) = find(self, arg).and_then(|c| js(&c, "_id").map(str::to_owned)) {
                    self.remove(id, cx);
                }
            }
            "cmd-field" => {
                // `o<i>` / `c<i>.<j>` address top-level options by index
                let key = {
                    let Some(ed) = &self.editor else { return };
                    let (head, tail) = first.split_once('.').unwrap_or((first, ""));
                    if let Some(i) = head.strip_prefix('o').and_then(index) {
                        match ed.draft.options.get(i) {
                            Some(o) => format!("o{}.{tail}", o.key),
                            None => return,
                        }
                    } else if let Some(i) = head.strip_prefix('c').and_then(index) {
                        let (j, field) = tail.split_once('.').unwrap_or((tail, "name"));
                        match ed
                            .draft
                            .options
                            .get(i)
                            .and_then(|o| o.choices.get(index(j).unwrap_or(0)))
                        {
                            Some(c) => format!("c{}.{field}", c.key),
                            None => return,
                        }
                    } else {
                        first.to_owned()
                    }
                };
                self.ensure_fields(window, cx);
                if let Some(input) = self.fields.get(&key).cloned() {
                    let v = rest.to_owned();
                    input.update(cx, |s, cx| s.set_value(v, window, cx));
                }
                self.set_field(&key, rest.to_owned());
            }
            _ => {
                let Some(ed) = &mut self.editor else {
                    match name {
                        "cmd-json" => self.json_open = !self.json_open,
                        "cmd-import" => {
                            let v = arg.to_owned();
                            self.import.update(cx, |s, cx| s.set_value(v, window, cx));
                            self.import_confirm = false;
                        }
                        "cmd-import-go" => self.import_list(cx),
                        _ => {}
                    }
                    cx.notify();
                    return;
                };
                match name {
                    "cmd-type" => ed.draft.ty = form::command_type(arg),
                    "cmd-add-option" => ed.draft.options.push(blank_option("String")),
                    "cmd-option-type" => {
                        if let Some(o) = index(first).and_then(|i| ed.draft.options.get_mut(i)) {
                            o.ty = form::option_type(rest);
                        }
                    }
                    "cmd-required" => {
                        if let Some(o) = index(first).and_then(|i| ed.draft.options.get_mut(i)) {
                            o.required = !o.required;
                        }
                    }
                    "cmd-add-choice" => {
                        if let Some(o) = index(first).and_then(|i| ed.draft.options.get_mut(i)) {
                            o.choices.push(blank_choice());
                        }
                    }
                    "cmd-perm" => {
                        if let Ok(bit) = arg.parse::<u32>() {
                            ed.draft.default_member_permissions =
                                toggle_permission(ed.draft.default_member_permissions, 1i64 << bit);
                        }
                    }
                    "cmd-lang" => {
                        ed.preview_lang = if arg == "ar" {
                            "ar"
                        } else if arg == "de" {
                            "de"
                        } else {
                            "en"
                        }
                    }
                    "cmd-locales" => {
                        if !self.open_locales.remove("cmd") {
                            self.open_locales.insert("cmd".into());
                        }
                    }
                    "cmd-save" => self.save(cx),
                    "cmd-cancel" => self.close(cx),
                    _ => {}
                }
                cx.notify();
            }
        }
    }

    // ------------------------------------------------------- fields

    /// Every text field the draft needs, with its key, first value and limit.
    fn field_specs(d: &CommandDraft) -> Vec<(String, String, Option<usize>)> {
        let mut out = vec![
            ("name".to_owned(), d.name.clone(), Some(limits::NAME)),
            (
                "description".to_owned(),
                d.description.clone(),
                Some(limits::DESCRIPTION),
            ),
        ];
        for l in FORM_LOCALES {
            out.push((
                format!("nl.{l}"),
                d.name_localizations.get(l).cloned().unwrap_or_default(),
                Some(limits::NAME),
            ));
            out.push((
                format!("dl.{l}"),
                d.description_localizations
                    .get(l)
                    .cloned()
                    .unwrap_or_default(),
                Some(limits::DESCRIPTION),
            ));
        }
        fn walk(list: &[OptionDraft], out: &mut Vec<(String, String, Option<usize>)>) {
            for o in list {
                let k = o.key;
                out.push((format!("o{k}.name"), o.name.clone(), Some(limits::NAME)));
                out.push((
                    format!("o{k}.description"),
                    o.description.clone(),
                    Some(limits::DESCRIPTION),
                ));
                for l in FORM_LOCALES {
                    out.push((
                        format!("o{k}.nl.{l}"),
                        o.name_localizations.get(l).cloned().unwrap_or_default(),
                        Some(limits::NAME),
                    ));
                    out.push((
                        format!("o{k}.dl.{l}"),
                        o.description_localizations
                            .get(l)
                            .cloned()
                            .unwrap_or_default(),
                        Some(limits::DESCRIPTION),
                    ));
                }
                out.push((format!("o{k}.min_length"), o.min_length.clone(), None));
                out.push((format!("o{k}.max_length"), o.max_length.clone(), None));
                out.push((format!("o{k}.min_value"), o.min_value.clone(), None));
                out.push((format!("o{k}.max_value"), o.max_value.clone(), None));
                for c in &o.choices {
                    out.push((
                        format!("c{}.name", c.key),
                        c.name.clone(),
                        Some(limits::CHOICE_NAME),
                    ));
                    out.push((
                        format!("c{}.value", c.key),
                        c.value.clone(),
                        Some(limits::CHOICE_VALUE),
                    ));
                }
                walk(&o.options, out);
            }
        }
        walk(&d.options, &mut out);
        out
    }

    /// Makes the fields that do not exist yet (needs the window).
    fn ensure_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let specs = match &self.editor {
            Some(ed) => Self::field_specs(&ed.draft),
            None => return,
        };
        for (key, value, max) in specs {
            if self.fields.contains_key(&key) {
                continue;
            }
            let input = cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                s.set_value(value, window, cx);
                s
            });
            let k = key.clone();
            cx.subscribe_in(
                &input,
                window,
                move |this: &mut Self, input, ev: &InputEvent, window, cx| {
                    if !matches!(ev, InputEvent::Change) {
                        return;
                    }
                    let typed = input.read(cx).value().to_string();
                    // cut at `max` characters as the server counts them (`clipInput`)
                    let value = max
                        .map(|m| clip(&typed, m))
                        .unwrap_or_else(|| typed.clone());
                    if value != typed {
                        let v = value.clone();
                        input.update(cx, |s, cx| s.set_value(v, window, cx));
                    }
                    this.set_field(&k, value);
                    cx.notify();
                },
            )
            .detach();
            self.fields.insert(key, input);
        }
    }

    /// Writes a typed value into the draft (`setDraft`).
    fn set_field(&mut self, key: &str, value: String) {
        let Some(ed) = &mut self.editor else { return };
        ed.leaving = false;
        let d = &mut ed.draft;
        if key == "name" {
            d.name = value;
        } else if key == "description" {
            d.description = value;
        } else if let Some(l) = key.strip_prefix("nl.") {
            d.name_localizations.insert(l.to_owned(), value);
        } else if let Some(l) = key.strip_prefix("dl.") {
            d.description_localizations.insert(l.to_owned(), value);
        } else if let Some(rest) = key.strip_prefix('o') {
            let Some((k, field)) = rest.split_once('.') else {
                return;
            };
            let Ok(k) = k.parse::<u64>() else { return };
            let Some(o) = form::find_option(&mut d.options, k) else {
                return;
            };
            match field {
                "name" => o.name = value,
                "description" => o.description = value,
                "min_length" => o.min_length = value,
                "max_length" => o.max_length = value,
                "min_value" => o.min_value = value,
                "max_value" => o.max_value = value,
                f => {
                    if let Some(l) = f.strip_prefix("nl.") {
                        o.name_localizations.insert(l.to_owned(), value);
                    } else if let Some(l) = f.strip_prefix("dl.") {
                        o.description_localizations.insert(l.to_owned(), value);
                    }
                }
            }
        } else if let Some(rest) = key.strip_prefix('c') {
            let Some((k, field)) = rest.split_once('.') else {
                return;
            };
            let Ok(k) = k.parse::<u64>() else { return };
            let Some(c) = form::find_choice(&mut d.options, k) else {
                return;
            };
            match field {
                "name" => c.name = value,
                _ => c.value = value,
            }
        }
    }

    // ------------------------------------------------------- render

    fn render_list(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let list = self.commands.clone().unwrap_or_default();
        let count = |ty: &str| {
            list.iter()
                .filter(|c| js(c, "type").unwrap_or("ChatInput") == ty)
                .count()
        };
        let this = cx.entity().downgrade();
        let head = hrow()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .flex_wrap()
            .child(muted(tf(
                "{0} of {1} slash commands · {2} menu commands",
                &[
                    count("ChatInput").into(),
                    limits::CHAT_INPUT.into(),
                    (count("User") + count("Message")).into(),
                ],
            )))
            .child(
                parts::button(
                    &p,
                    "commands-new",
                    t("New command").into_owned(),
                    Variant::Filled,
                )
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| v.open(blank_command(), cx));
                }),
            );
        let st = self.state.clone();
        let explain = hrow()
            .flex_wrap()
            .gap(px(4.))
            .child(muted(
                t("If your bot sends its list when it starts, that list replaces what you save here.").into_owned(),
            ))
            .child(
                div()
                    .id("commands-docs")
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::accent_text())
                    .underline()
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let path = vec!["docs".to_owned(), "commands".to_owned()];
                        st.update(cx, |s, cx| s.navigate(Route::Developers { path }, cx));
                    })
                    .child(t("How commands work").into_owned()),
            );
        let body: AnyElement = match &self.commands {
            None => match self.load_error.clone() {
                Some(e) => {
                    let this = cx.entity().downgrade();
                    untitled()
                        .row(
                            parts::row("commands-load-failed", t("This could not be loaded. Try again.").into_owned())
                                .icon(L::TriangleAlert)
                                .description(e)
                                .control(parts::button(&p, "commands-retry", t("Try again").into_owned(), Variant::Tonal).on_click(move |_, _, cx| {
                                    let _ = this.update(cx, |v, cx| v.load(cx));
                                })),
                        )
                        .render(&p)
                        .into_any_element()
                }
                None => muted(t("Loading…").into_owned()).into_any_element(),
            },
            Some(l) if l.is_empty() => kit::start(div())
                .p(px(16.))
                .rounded(px(10.))
                .border_1()
                .border_dashed()
                .border_color(tok::border_subtle())
                .text_size(px(14.))
                .text_color(tok::fg_secondary())
                .child(crate::ui::dir_text::says(t("No commands yet. Add one here, or let your bot register its list when it starts.")))
                .into_any_element(),
            Some(l) => {
                let rows: Vec<parts::Row> = l.iter().map(|c| self.command_card(c, cx)).collect();
                untitled().rows(rows).render(&p)
            }
        };
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(head)
            .child(explain)
            .children(
                self.notice
                    .clone()
                    .map(|n| side_box(text_el(n), tok::success())),
            )
            .children(
                self.error
                    .clone()
                    .map(|e| side_box(text_el(e), tok::danger())),
            )
            .child(body)
            .child(self.json_tools(&list, window, cx))
            .into_any_element()
    }

    /// `CommandCard`
    fn command_card(&self, c: &Value, cx: &mut Context<Self>) -> parts::Row {
        let p = crate::ui::colors(cx);
        let ty = js(c, "type").unwrap_or("ChatInput");
        let id = js(c, "_id").unwrap_or_default().to_owned();
        let name = js(c, "name").unwrap_or_default();
        let title = if ty == "ChatInput" {
            format!("\u{200E}/{name}")
        } else {
            name.to_owned()
        };
        let mut line = command_type_name(ty);
        let options = c
            .get("options")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        if options > 0 {
            line.push_str(" · ");
            line.push_str(&tf(
                "{0, plural, one {# option} other {# options}}",
                &[options.into()],
            ));
        }
        if c.get("default_member_permissions")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            != 0
        {
            line.push_str(" · ");
            line.push_str(&t("Limited by permissions"));
        }
        let desc = js(c, "description")
            .filter(|d| !d.is_empty())
            .map(str::to_owned);
        let confirming = self.confirming.as_deref() == Some(id.as_str());
        let (this, this2) = (cx.entity().downgrade(), cx.entity().downgrade());
        let draft = from_command(c);
        let id2 = id.clone();
        row(SharedString::from(format!("command-{id}")), title)
            .icon(if ty == "ChatInput" {
                L::SquareTerminal
            } else {
                L::List
            })
            .description_el(
                v_flex()
                    .children(desc.map(|d| kit::auto_dir(&d)))
                    .child(kit::start(div()).child(crate::ui::dir_text::says(line))),
            )
            .control(
                hrow()
                    .gap(px(8.))
                    .flex_none()
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("command-edit-{id}")),
                            t("Edit").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let d = draft.clone();
                            let _ = this.update(cx, |v, cx| v.open(d, cx));
                        }),
                    )
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("command-del-{id}")),
                            if confirming {
                                t("Confirm delete")
                            } else {
                                t("Delete")
                            }
                            .into_owned(),
                            if confirming {
                                Variant::Danger
                            } else {
                                Variant::Text
                            },
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this2.update(cx, |v, cx| v.remove(id2.clone(), cx));
                        }),
                    ),
            )
    }

    /// `JsonTools`
    fn json_tools(
        &self,
        list: &[Value],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let this = cx.entity().downgrade();
        let summary = disclosure_summary(
            "commands-json",
            t("Advanced: JSON import and export").into_owned(),
            self.json_open,
            move |cx| {
                let _ = this.update(cx, |v, cx| {
                    v.json_open = !v.json_open;
                    cx.notify();
                });
            },
        );
        let mut col = disclosure().child(summary);
        if !self.json_open {
            return col.into_any_element();
        }
        let json = form::export_commands(&list.iter().map(raw_data).collect::<Vec<_>>());
        let this = cx.entity().downgrade();
        let copy_json = json.clone();
        let copy = parts::button(
            &p,
            "commands-json-copy",
            if self.copied {
                t("Copied")
            } else {
                t("Copy JSON")
            }
            .into_owned(),
            Variant::Tonal,
        )
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copy_json.clone()));
            let _ = this.update(cx, |v, cx| {
                v.copied = true;
                cx.notify();
                cx.spawn(
                    async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(1500))
                            .await;
                        let _ = this.update(cx, |v, cx| {
                            v.copied = false;
                            cx.notify();
                        });
                    },
                )
                .detach();
            });
        });
        let empty = self.import.read(cx).value().trim().is_empty();
        let this = cx.entity().downgrade();
        let import_btn = parts::button(
            &p,
            "commands-json-import",
            if self.import_confirm {
                t("Replace all commands")
            } else {
                t("Check and import")
            }
            .into_owned(),
            if self.import_confirm {
                Variant::Danger
            } else {
                Variant::Tonal
            },
        )
        .when(empty, |d| d.opacity(0.5))
        .on_click(move |_, _, cx| {
            if empty {
                return;
            }
            let _ = this.update(cx, |v, cx| v.import_list(cx));
        });
        col = col
            .child(muted(
                t("The same list your bot sends with PUT to its commands route. Importing replaces every global command.").into_owned(),
            ))
            .child(
                v_flex().gap(px(8.)).child(field_label(t("Export").into_owned())).child(
                    div()
                        .id("commands-json-export")
                        .w_full()
                        .h(px(6. * 20. + 24.))
                        .overflow_y_scroll()
                        .px(px(14.))
                        .py(px(12.))
                        .rounded(px(crate::ui::kit::shape::field()))
                        .bg(p.field)
                        .border_1()
                        .border_color(parts::field_border())
                        .font_family(crate::ui::reading::code_font())
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(tok::fg_primary())
                        .child(json),
                ),
            )
            .child(div().child(copy))
            .child(
                v_flex()
                    .gap(px(8.))
                    .child(field_label(t("Import").into_owned()))
                    // (lane inputs) the app's one field look
                    .child(div().w_full().font_family(crate::ui::reading::code_font()).child(crate::ui::kit::text_field::textarea_field("cmd-import", &self.import, crate::ui::kit::text_field::FieldLook::default().invalid(self.import_problem.is_some()), window, cx)))
                    .children(self.import_problem.clone().map(field_error)),
            )
            .when(self.import_changed, |d| {
                d.child(side_box(
                    text_el(t("The list changed since you opened it. It was reloaded: check it and save again.").into_owned()),
                    tok::danger(),
                ))
            })
            .children(self.import_error.clone().map(|e| side_box(text_el(e), tok::danger())))
            .child(div().child(import_btn));
        col.into_any_element()
    }

    /// `CommandEditor`
    fn render_editor(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let Some(ed) = &self.editor else {
            return div().into_any_element();
        };
        let d = &ed.draft;
        let (mine, others) = ed.problems();
        let tried = ed.tried;
        let error_at = |path: &str| -> Option<String> {
            if !tried {
                return None;
            }
            let text: Vec<String> = mine
                .iter()
                .filter(|p| p.path == path)
                .map(problem_text)
                .collect();
            (!text.is_empty()).then(|| text.join(" "))
        };
        let this = cx.entity().downgrade();

        let head = hrow()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .flex_wrap()
            .child(
                kit::start(div())
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .child(
                        if d.id.is_some() {
                            t("Edit command")
                        } else {
                            t("New command")
                        }
                        .into_owned(),
                    ),
            )
            .child(muted(t("Ctrl+Enter saves · Esc goes back").into_owned()));

        let mut form_col = v_flex().flex_1().min_w_0().gap(px(16.));
        if d.id.is_some() {
            form_col = form_col.child(muted(tf(
                "Type: {0}. The type of a saved command cannot change.",
                &[arg(command_type_name(d.ty))],
            )));
        } else {
            let t1 = this.clone();
            form_col = form_col.child(
                v_flex()
                    .gap(px(8.))
                    .child(legend(t("Type").into_owned()))
                    .child(
                        hrow().child(parts::segmented(
                            &p,
                            "command-type",
                            &d.ty,
                            ["ChatInput", "User", "Message"]
                                .into_iter()
                                .map(|ty| (ty, SharedString::from(command_type_name(ty)), None))
                                .collect(),
                            move |ty, _, cx| {
                                let _ = t1.update(cx, |v, cx| {
                                    if let Some(ed) = &mut v.editor {
                                        ed.draft.ty = ty;
                                    }
                                    cx.notify();
                                });
                            },
                        )),
                    )
                    .child(muted(
                        match d.ty {
                            "ChatInput" => t("People type it after / in a server channel."),
                            "User" => t("Shown in the menu of a member, under Apps."),
                            _ => t("Shown in the menu of a message, under Apps."),
                        }
                        .into_owned(),
                    )),
            );
        }
        let name_help = if d.ty == "ChatInput" {
            t("Lowercase letters of any script, digits, - and _.")
        } else {
            t("Capitals and spaces are allowed.")
        };
        form_col = form_col.child(self.field_el(
            "name",
            t("Name").into_owned(),
            error_at("name"),
            Some(name_help.into_owned()),
            window,
            cx,
        ));
        if d.ty == "ChatInput" {
            form_col = form_col.child(self.field_el(
                "description",
                t("Description").into_owned(),
                error_at("description"),
                None,
                window,
                cx,
            ));
        }
        form_col = form_col.child(self.localized(
            "cmd",
            "",
            d.ty == "ChatInput",
            &|field: &str, l: &str| error_at(&format!("{field}.{l}")),
            window,
            cx,
        ));

        if d.ty == "ChatInput" {
            let mut section =
                section_box().child(section_head(t("Options").into_owned()).child(muted(tf(
                    "{0} of {1}",
                    &[d.options.len().into(), limits::OPTIONS.into()],
                ))));
            if let Some(e) = error_at("options") {
                section = section.child(field_error(e));
            }
            section = section.children(self.option_list(
                &d.options,
                None,
                None,
                "options".to_owned(),
                0,
                &error_at,
                window,
                cx,
            ));
            form_col = form_col.child(section);
        }

        // Who can use it
        let mut perms = hrow().w_full().flex_wrap().gap_x(px(16.)).gap_y(px(8.));
        for (bit, name) in permission_names() {
            let checked = has_permission(d.default_member_permissions, bit);
            let tp = this.clone();
            perms = perms.child(div().w(px(200.)).child(fkit::checkbox(
                SharedString::from(format!("command-perm-{bit}")),
                checked,
                false,
                name,
                cx,
                move |_, _, cx| {
                    let _ = tp.update(cx, |v, cx| {
                        if let Some(ed) = &mut v.editor {
                            ed.draft.default_member_permissions =
                                toggle_permission(ed.draft.default_member_permissions, bit);
                            ed.leaving = false;
                        }
                        cx.notify();
                    });
                },
            )));
        }
        let tn = this.clone();
        form_col = form_col.child(
            section_box()
                .child(section_head(t("Who can use it").into_owned()))
                .child(muted(
                    if d.default_member_permissions.is_some() {
                        t("Only members with all the permissions picked below see and use it. Your bot should still check them.")
                    } else {
                        t("Everyone who can write in the channel. Pick permissions to limit it.")
                    }
                    .into_owned(),
                ))
                .child(perms)
                .child(fkit::checkbox(
                    "command-nsfw",
                    d.nsfw,
                    false,
                    t("Only in channels marked for adults").into_owned(),
                    cx,
                    move |on, _, cx| {
                        let _ = tn.update(cx, |v, cx| {
                            if let Some(ed) = &mut v.editor {
                                ed.draft.nsfw = on;
                            }
                            cx.notify();
                        });
                    },
                )),
        );

        let columns = hrow()
            .w_full()
            .items_start()
            .gap(px(24.))
            .child(form_col)
            .child(self.preview(ed, cx));

        let all: Vec<Problem> = mine.iter().chain(others.iter()).cloned().collect();
        let fix = (tried && !all.is_empty()).then(|| {
            side_box(
                v_flex()
                    .child(
                        kit::start(div())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::ui::dir_text::says(t("Fix these before saving:"))),
                    )
                    .child(
                        v_flex()
                            .mt(px(8.))
                            .gap(px(2.))
                            .children(all.iter().map(|pr| bullet(problem_text(pr)))),
                    ),
                tok::danger(),
            )
        });

        let tc = this.clone();
        let ts = this.clone();
        let actions = hrow()
            .w_full()
            .map(crate::ui::kit::justify_row_end)
            .gap(px(8.))
            .flex_wrap()
            .child(
                parts::button(
                    &p,
                    "command-cancel",
                    t("Cancel").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| {
                    let _ = tc.update(cx, |v, cx| v.close(cx));
                }),
            )
            .child(
                parts::button(
                    &p,
                    "command-save",
                    if ed.busy {
                        t("Saving…")
                    } else {
                        t("Save command")
                    }
                    .into_owned(),
                    Variant::Filled,
                )
                .when(ed.busy, |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    let _ = ts.update(cx, |v, cx| v.save(cx));
                }),
            );

        v_flex()
            .id("command-editor")
            .w_full()
            .gap(px(16.))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let key = ev.keystroke.key.as_str();
                let m = &ev.keystroke.modifiers;
                if key == "enter" && (m.control || m.platform) {
                    cx.stop_propagation();
                    this.save(cx);
                } else if key == "escape" {
                    let Some(ed) = &mut this.editor else { return };
                    // Esc on a changed command asks first; a second Esc leaves
                    if ed.dirty() && !ed.leaving {
                        ed.leaving = true;
                        cx.notify();
                    } else {
                        this.close(cx);
                    }
                } else if key != "shift"
                    && let Some(ed) = &mut this.editor
                    && ed.leaving
                {
                    ed.leaving = false;
                    cx.notify();
                }
            }))
            .child(head)
            .child(columns)
            .children(fix)
            .when(ed.leaving, |d| {
                d.child(side_box(
                    text_el(t("Press Esc again to discard your changes.").into_owned()),
                    tok::danger(),
                ))
            })
            .when(ed.changed, |d| {
                d.child(side_box(
                    text_el(t("The list changed since you opened it. It was reloaded: check it and save again.").into_owned()),
                    tok::danger(),
                ))
            })
            .children(ed.error.clone().map(|e| side_box(text_el(e), tok::danger())))
            .child(actions)
            .into_any_element()
    }

    /// A `TextField` for a draft field: label, the field, then its error
    /// (danger) or helper (muted).
    fn field_el(
        &self,
        key: &str,
        label: String,
        error: Option<String>,
        helper: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(input) = self.fields.get(key) else {
            return div().into_any_element();
        };
        let field = fkit::field(SharedString::from(format!("field-{key}")), input)
            .label(label)
            .invalid(error.is_some())
            .render(window, cx);
        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(4.))
            .child(field)
            .children(match (error, helper) {
                (Some(e), _) => Some(field_error(e)),
                (None, Some(h)) => Some(
                    kit::start(div())
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(tok::fg_muted())
                        .child(crate::ui::dir_text::says(h))
                        .into_any_element(),
                ),
                _ => None,
            })
            .into_any_element()
    }

    /// `Localized`: names (and descriptions) in Arabic, English and German.
    /// `owner` is `cmd` or `o<key>`; `prefix` the field key prefix.
    fn localized(
        &self,
        owner: &str,
        prefix: &str,
        descriptions: bool,
        error_at: &dyn Fn(&str, &str) -> Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let open = self.open_locales.contains(owner);
        let this = cx.entity().downgrade();
        let o = owner.to_owned();
        let mut col = disclosure().child(disclosure_summary(
            SharedString::from(format!("locales-{owner}")),
            t("Names in other languages").into_owned(),
            open,
            move |cx| {
                let _ = this.update(cx, |v, cx| {
                    if !v.open_locales.remove(&o) {
                        v.open_locales.insert(o.clone());
                    }
                    cx.notify();
                });
            },
        ));
        if !open {
            return col.into_any_element();
        }
        col = col.child(muted(
            t("People see the name in their language. Your bot always gets the main name.")
                .into_owned(),
        ));
        for l in FORM_LOCALES {
            let language = match l {
                "ar" => t("Arabic"),
                "en" => t("English"),
                _ => t("German"),
            };
            let mut pair = hrow().w_full().flex_wrap().gap(px(12.)).child(
                div().flex_1().min_w(px(200.)).child(self.field_el(
                    &format!("{prefix}nl.{l}"),
                    format!("{language}: {}", t("name")),
                    error_at("name_localizations", l),
                    None,
                    window,
                    cx,
                )),
            );
            if descriptions {
                pair = pair.child(div().flex_1().min_w(px(200.)).child(self.field_el(
                    &format!("{prefix}dl.{l}"),
                    format!("{language}: {}", t("description")),
                    error_at("description_localizations", l),
                    None,
                    window,
                    cx,
                )));
            }
            col = col.child(pair);
        }
        col.into_any_element()
    }

    /// `OptionList`
    #[allow(clippy::too_many_arguments)]
    fn option_list(
        &self,
        options: &[OptionDraft],
        parent: Option<u64>,
        parent_type: Option<&str>,
        prefix: String,
        depth: usize,
        error_at: &dyn Fn(&str) -> Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        // a group holds only sub-commands, a sub-command no sub-commands
        let allowed: Vec<&'static str> = match parent_type {
            Some("SubCommandGroup") => vec!["SubCommand"],
            Some("SubCommand") => OPTION_TYPES
                .iter()
                .copied()
                .filter(|t| !is_subcommand(t))
                .collect(),
            _ => OPTION_TYPES.to_vec(),
        };
        let mut out = vec![];
        let n = options.len();
        for (i, o) in options.iter().enumerate() {
            out.push(self.option_editor(
                o,
                parent,
                &format!("{prefix}.{i}"),
                depth,
                i == 0,
                i + 1 == n,
                &allowed,
                error_at,
                window,
                cx,
            ));
        }
        if n < limits::OPTIONS {
            let p = crate::ui::colors(cx);
            let this = cx.entity().downgrade();
            let first = allowed[0];
            out.push(
                div()
                    .child(
                        parts::icon_button(
                            &p,
                            SharedString::from(format!("option-add-{}", parent.unwrap_or(0))),
                            L::Plus,
                            t("Add option").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                if let Some(ed) = &mut v.editor
                                    && let Some(list) = form::list_of(&mut ed.draft, parent)
                                {
                                    list.push(blank_option(first));
                                }
                                cx.notify();
                            });
                        }),
                    )
                    .into_any_element(),
            );
        }
        out
    }

    /// `OptionEditor`
    #[allow(clippy::too_many_arguments)]
    fn option_editor(
        &self,
        o: &OptionDraft,
        parent: Option<u64>,
        at: &str,
        depth: usize,
        first: bool,
        last: bool,
        allowed: &[&'static str],
        error_at: &dyn Fn(&str) -> Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let key = o.key;
        let ty = o.ty;
        let this = cx.entity().downgrade();
        let label = if o.name.is_empty() {
            t("New option").into_owned()
        } else {
            o.name.clone()
        };

        let te = this.clone();
        let allowed_v = allowed.to_vec();
        let type_select = v_flex()
            .gap(px(8.))
            .flex_1()
            .min_w(px(200.))
            .child(field_label(t("Option type").into_owned()))
            .child(parts::select(
                &p,
                SharedString::from(format!("option-type-{key}")),
                option_type_name(ty),
                260.,
                move |mut menu, _, _| {
                    for opt in allowed_v.clone() {
                        let te = te.clone();
                        menu = menu.item(
                            SelectItem::new(option_type_name(opt))
                                .checked(opt == ty)
                                .on_click(move |_, _, cx| {
                                    let _ = te.update(cx, |v, cx| {
                                        if let Some(ed) = &mut v.editor
                                            && let Some(o) =
                                                form::find_option(&mut ed.draft.options, key)
                                        {
                                            o.ty = opt;
                                        }
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                },
            ));
        let mv = |delta: isize, disabled: bool, icon: L, id: &str| {
            let tm = this.clone();
            parts::toolbar_button(
                &p,
                SharedString::from(format!("option-{id}-{key}")),
                icon,
                16.,
            )
            .when(disabled, |d| d.opacity(0.4))
            .on_click(move |_, _, cx| {
                if disabled {
                    return;
                }
                let _ = tm.update(cx, |v, cx| {
                    if let Some(ed) = &mut v.editor
                        && let Some(list) = form::list_of(&mut ed.draft, parent)
                        && let Some(i) = list.iter().position(|o| o.key == key)
                    {
                        let j = (i as isize + delta).clamp(0, list.len() as isize - 1) as usize;
                        let moved = list.remove(i);
                        list.insert(j, moved);
                    }
                    cx.notify();
                });
            })
        };
        let tr = this.clone();
        let remove_label: SharedString = tf("Remove option {0}", &[arg(label.clone())]).into();
        let buttons =
            hrow()
                .flex_none()
                .gap(px(4.))
                .child(
                    mv(-1, first, L::ChevronUp, "up")
                        .tooltip(crate::ui::kit::tooltip::tooltip(t("Move up").into_owned())),
                )
                .child(mv(1, last, L::ChevronDown, "down").tooltip(
                    crate::ui::kit::tooltip::tooltip(t("Move down").into_owned()),
                ))
                .child(
                    parts::toolbar_button(
                        &p,
                        SharedString::from(format!("option-remove-{key}")),
                        L::Trash,
                        16.,
                    )
                    .tooltip(crate::ui::kit::tooltip::tooltip(remove_label.clone()))
                    .on_click(move |_, _, cx| {
                        let _ = tr.update(cx, |v, cx| {
                            if let Some(ed) = &mut v.editor
                                && let Some(list) = form::list_of(&mut ed.draft, parent)
                            {
                                list.retain(|o| o.key != key);
                            }
                            cx.notify();
                        });
                    }),
                );
        let head = hrow()
            .w_full()
            .items_end()
            .justify_between()
            .gap(px(12.))
            .flex_wrap()
            .child(type_select)
            .child(buttons);

        let pair = |a: AnyElement, b: AnyElement| {
            hrow()
                .w_full()
                .flex_wrap()
                .gap(px(12.))
                .child(div().flex_1().min_w(px(180.)).child(a))
                .child(div().flex_1().min_w(px(180.)).child(b))
        };

        let mut col = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(crate::ui::kit::shape::card()))
            .bg(tok::box_bg())
            .border_1()
            .border_color(tok::rgba(160, 170, 255, 0.08))
            .child(head)
            .child(pair(
                self.field_el(
                    &format!("o{key}.name"),
                    t("Option name").into_owned(),
                    error_at(&format!("{at}.name")),
                    None,
                    window,
                    cx,
                ),
                self.field_el(
                    &format!("o{key}.description"),
                    t("Option description").into_owned(),
                    error_at(&format!("{at}.description")),
                    None,
                    window,
                    cx,
                ),
            ));
        if let Some(e) = error_at(at) {
            col = col.child(field_error(e));
        }
        let at2 = at.to_owned();
        col = col.child(self.localized(
            &format!("o{key}"),
            &format!("o{key}."),
            true,
            &|field: &str, l: &str| error_at(&format!("{at2}.{field}.{l}")),
            window,
            cx,
        ));

        let set = |f: Box<dyn Fn(&mut OptionDraft, bool)>| {
            let ts = this.clone();
            move |on: bool, _: &mut Window, cx: &mut App| {
                let _ = ts.update(cx, |v, cx| {
                    if let Some(ed) = &mut v.editor
                        && let Some(o) = form::find_option(&mut ed.draft.options, key)
                    {
                        f(o, on);
                    }
                    cx.notify();
                });
            }
        };

        if !is_subcommand(ty) {
            col = col.child(fkit::checkbox(
                SharedString::from(format!("option-required-{key}")),
                o.required,
                false,
                t("Required").into_owned(),
                cx,
                set(Box::new(|o: &mut OptionDraft, on: bool| o.required = on)),
            ));
            if let Some(e) = error_at(&format!("{at}.required")) {
                col = col.child(field_error(e));
            }
        }
        if ty == "String" {
            col = col.child(pair(
                self.field_el(
                    &format!("o{key}.min_length"),
                    t("Shortest text").into_owned(),
                    None,
                    None,
                    window,
                    cx,
                ),
                self.field_el(
                    &format!("o{key}.max_length"),
                    t("Longest text").into_owned(),
                    error_at(&format!("{at}.max_length")),
                    None,
                    window,
                    cx,
                ),
            ));
        }
        if is_numeric(ty) {
            col = col.child(pair(
                self.field_el(
                    &format!("o{key}.min_value"),
                    t("Smallest value").into_owned(),
                    error_at(&format!("{at}.min_value")),
                    None,
                    window,
                    cx,
                ),
                self.field_el(
                    &format!("o{key}.max_value"),
                    t("Largest value").into_owned(),
                    error_at(&format!("{at}.max_value")),
                    None,
                    window,
                    cx,
                ),
            ));
        }
        if ty == "Channel" {
            let mut inline = hrow().gap(px(16.)).flex_wrap();
            for kind in ["Text", "Voice"] {
                inline = inline.child(fkit::checkbox(
                    SharedString::from(format!("option-ch-{kind}-{key}")),
                    o.channel_types.contains(&kind),
                    false,
                    if kind == "Text" {
                        t("Text channels")
                    } else {
                        t("Voice channels")
                    }
                    .into_owned(),
                    cx,
                    set(Box::new(move |o: &mut OptionDraft, on: bool| {
                        if on {
                            if !o.channel_types.contains(&kind) {
                                o.channel_types.push(kind);
                            }
                        } else {
                            o.channel_types.retain(|k| *k != kind);
                        }
                    })),
                ));
            }
            col = col.child(
                v_flex()
                    .gap(px(8.))
                    .child(legend(t("Channel types").into_owned()))
                    .child(muted(t("None picked: every channel.").into_owned()))
                    .child(inline),
            );
        }
        if takes_choices(ty) {
            col = col.child(fkit::checkbox(
                SharedString::from(format!("option-auto-{key}")),
                o.autocomplete,
                !o.choices.is_empty(),
                t("Suggest values while people type (your bot answers)").into_owned(),
                cx,
                set(Box::new(|o: &mut OptionDraft, on: bool| {
                    o.autocomplete = on
                })),
            ));
            if !o.autocomplete {
                col = col.child(self.choices(o, at, error_at, window, cx));
            }
        }
        if is_subcommand(ty) {
            let nested = v_flex()
                .w_full()
                .gap(px(12.))
                .when(is_rtl(), |d| d.pr(px(12.)).border_r_2())
                .when(!is_rtl(), |d| d.pl(px(12.)).border_l_2())
                .border_color(tok::border_subtle())
                .children(self.option_list(
                    &o.options,
                    Some(key),
                    Some(ty),
                    format!("{at}.options"),
                    depth + 1,
                    error_at,
                    window,
                    cx,
                ));
            col = col.child(nested);
        }
        col.into_any_element()
    }

    /// `Choices`
    fn choices(
        &self,
        o: &OptionDraft,
        at: &str,
        error_at: &dyn Fn(&str) -> Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = crate::ui::colors(cx);
        let key = o.key;
        let mut col = v_flex()
            .w_full()
            .gap(px(8.))
            .child(legend(t("Choices").into_owned()))
            .child(muted(
                t("People pick one of these. None: they type any value.").into_owned(),
            ));
        if let Some(e) = error_at(&format!("{at}.choices")) {
            col = col.child(field_error(e));
        }
        for (i, c) in o.choices.iter().enumerate() {
            let this = cx.entity().downgrade();
            let ck = c.key;
            col = col.child(
                hrow()
                    .w_full()
                    .items_end()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(self.field_el(
                        &format!("c{ck}.name"),
                        t("Shown as").into_owned(),
                        error_at(&format!("{at}.choices.{i}.name")),
                        None,
                        window,
                        cx,
                    )))
                    .child(div().flex_1().min_w_0().child(self.field_el(
                        &format!("c{ck}.value"),
                        t("Value sent to the bot").into_owned(),
                        error_at(&format!("{at}.choices.{i}.value")),
                        None,
                        window,
                        cx,
                    )))
                    .child(
                        parts::toolbar_button(
                            &p,
                            SharedString::from(format!("choice-remove-{ck}")),
                            L::Trash,
                            16.,
                        )
                        .mb(px(6.))
                        .tooltip(crate::ui::kit::tooltip::tooltip(
                            t("Remove choice").into_owned(),
                        ))
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                if let Some(ed) = &mut v.editor
                                    && let Some(o) = form::find_option(&mut ed.draft.options, key)
                                {
                                    o.choices.retain(|c| c.key != ck);
                                }
                                cx.notify();
                            });
                        }),
                    ),
            );
        }
        if o.choices.len() < limits::CHOICES {
            let this = cx.entity().downgrade();
            col = col.child(
                div().child(
                    parts::icon_button(
                        &p,
                        SharedString::from(format!("choice-add-{key}")),
                        L::Plus,
                        t("Add choice").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| {
                            if let Some(ed) = &mut v.editor
                                && let Some(o) = form::find_option(&mut ed.draft.options, key)
                            {
                                o.choices.push(blank_choice());
                            }
                            cx.notify();
                        });
                    }),
                ),
            );
        }
        col.into_any_element()
    }

    /// `Preview`: how the command looks to people, in a language of choice.
    fn preview(&self, ed: &Editor, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let d = &ed.draft;
        let lang = ed.preview_lang;
        let loc = |m: &form::Localizations| {
            m.get(lang)
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
        };
        let name = loc(&d.name_localizations).unwrap_or_else(|| {
            if d.name.is_empty() {
                t("name").into_owned()
            } else {
                d.name.clone()
            }
        });
        let description =
            loc(&d.description_localizations).unwrap_or_else(|| d.description.clone());
        let this = cx.entity().downgrade();
        let langs = parts::segmented(
            &p,
            "preview-lang",
            &lang,
            vec![
                ("ar", "العربية".into(), None),
                ("en", "English".into(), None),
                ("de", "Deutsch".into(), None),
            ],
            move |l, _, cx| {
                let _ = this.update(cx, |v, cx| {
                    if let Some(ed) = &mut v.editor {
                        ed.preview_lang = l;
                    }
                    cx.notify();
                });
            },
        );
        // the stage reads in the preview's language (`dir` on PreviewStage)
        let rtl = lang == "ar";
        let flip = rtl != is_rtl();
        let line = move |d: gpui::Div| if rtl { d.text_right() } else { d };
        let small = move |s: String| {
            line(div())
                .text_size(px(12.))
                .text_color(tok::fg_muted())
                .child(s)
        };
        let mut stage = v_flex()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(6.))
            .bg(tok::bg_input())
            .min_w_0();
        if d.ty == "ChatInput" {
            stage = stage.child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        line(div())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            .child(format!("\u{200E}/{name}\u{200E}")),
                    )
                    .when(!description.is_empty(), |c| {
                        c.child(
                            line(div())
                                .text_color(tok::fg_secondary())
                                .child(description.clone()),
                        )
                    }),
            );
            if !d.options.is_empty() {
                let mut chips = hrow()
                    .flex_wrap()
                    .gap(px(8.))
                    .when(flip, |c| c.flex_row_reverse());
                for o in &d.options {
                    let oname = loc(&o.name_localizations).unwrap_or_else(|| {
                        if o.name.is_empty() {
                            "…".to_owned()
                        } else {
                            o.name.clone()
                        }
                    });
                    chips = chips.child(
                        hrow()
                            .items_baseline()
                            .gap(px(4.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded_full()
                            .border_1()
                            .border_color(if o.required {
                                tok::accent()
                            } else {
                                tok::border_strong()
                            })
                            .text_size(px(13.))
                            .text_color(tok::fg_primary())
                            .child(format!("{oname}{}", if o.required { " *" } else { "" }))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(tok::fg_muted())
                                    .child(option_type_name(o.ty)),
                            ),
                    );
                }
                stage = stage.child(chips);
            }
            if d.default_member_permissions.is_some() {
                stage = stage.child(small(
                    t("Members without the permissions do not see it.").into_owned(),
                ));
            }
        } else {
            stage = stage
                .child(small(
                    if d.ty == "User" {
                        t("Member menu · Apps")
                    } else {
                        t("Message menu · Apps")
                    }
                    .into_owned(),
                ))
                .child(
                    hrow()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(6.))
                        .bg(tok::nav_hover())
                        .text_color(tok::fg_primary())
                        .when(flip, |c| c.flex_row_reverse())
                        .child(Icon::new(L::Bot).size(px(16.)))
                        .child(name.clone()),
                );
        }
        v_flex()
            .flex_none()
            .w(px(300.))
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(tok::border_subtle())
            .child(section_head(t("Preview").into_owned()).child(langs))
            .child(stage)
            .into_any_element()
    }
}

/// The list as the API answers (an array, or `{ commands }`).
fn as_list(v: Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a,
        v => v
            .get("commands")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    }
}

/// `Muted`: 13/1.5 `--z-fg-muted`
fn muted(text: String) -> gpui::Div {
    kit::start(div())
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(tok::fg_muted())
        .child(crate::ui::dir_text::says(text))
}

fn legend(text: String) -> gpui::Div {
    kit::start(div())
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::fg_secondary())
        .child(crate::ui::dir_text::says(text))
}

fn field_label(text: String) -> gpui::Div {
    kit::start(div())
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tok::fg_secondary())
        .child(crate::ui::dir_text::says(text))
}

/// `FieldError`
fn field_error(text: String) -> AnyElement {
    kit::start(div())
        .text_size(px(13.))
        .text_color(tok::danger())
        .child(crate::ui::dir_text::says(text))
        .into_any_element()
}

fn text_el(text: String) -> gpui::Div {
    kit::start(div()).child(crate::ui::dir_text::says(text))
}

fn bullet(text: String) -> gpui::Div {
    hrow()
        .gap(px(8.))
        .items_start()
        .child(div().child("•"))
        .child(
            kit::start(div())
                .flex_1()
                .min_w_0()
                .child(crate::ui::dir_text::says(text)),
        )
}

/// `Notice` / `ErrorBox`: the box (`--z-box-*`) with a 4px line in `tone`
/// at its start side.
fn side_box(content: impl IntoElement, tone: gpui::Hsla) -> AnyElement {
    let rtl = is_rtl();
    hrow()
        .relative()
        .w_full()
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::rgba(160, 170, 255, 0.08))
        // the 4 px line takes the box's rounded corners
        .child(crate::ui::kit::shape::start_stripe(
            4.,
            tone,
            crate::ui::kit::shape::card(),
            1.,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .p(px(12.))
                .when(!rtl, |d| d.pl(px(16.)))
                .when(rtl, |d| d.pr(px(16.)))
                .text_size(px(14.))
                .text_color(tok::fg_primary())
                .child(content),
        )
        .into_any_element()
}

/// `Section` of the editor: 12 below a hairline.
fn section_box() -> gpui::Div {
    v_flex()
        .w_full()
        .gap(px(12.))
        .pt(px(12.))
        .border_t_1()
        .border_color(tok::border_subtle())
}

fn section_head(title: String) -> gpui::Div {
    hrow()
        .w_full()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .flex_wrap()
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(crate::ui::dir_text::says(title)),
        )
}

/// `Disclosure` (`details`): 12 padding, radius 10, subtle border.
fn disclosure() -> gpui::Div {
    v_flex()
        .w_full()
        .gap(px(12.))
        .p(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(tok::border_subtle())
}

fn disclosure_summary(
    id: impl Into<gpui::ElementId>,
    label: String,
    open: bool,
    toggle: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let caret = if open {
        L::ChevronDown
    } else if is_rtl() {
        L::ChevronLeft
    } else {
        L::ChevronRight
    };
    hrow()
        .id(id)
        .min_h(px(24.))
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::fg_primary())
        .on_click(move |_, _, cx| toggle(cx))
        .child(Icon::new(caret).size(px(14.)))
        .child(crate::ui::dir_text::says(label))
}

impl Render for CommandsTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.import_clear {
            self.import_clear = false;
            self.import.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.ensure_fields(window, cx);
        if self.editor.is_some() {
            self.render_editor(window, cx)
        } else {
            self.render_list(window, cx)
        }
    }
}
