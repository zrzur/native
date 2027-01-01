//! The rules of the slash command picker, without drawing (the web's
//! `CommandPicker.tsx` logic, `texteditor/commandText.ts`, `commandList.ts`,
//! `types.ts` `localized`): which commands are offered and in what order,
//! the text a pick writes, where each `name:value` option is in the message
//! box, the values suggested for an option, and how typed text becomes the
//! values sent to the bot. Tested below against the web's own tests.

use std::collections::HashMap;

use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_logic::common::arabic_fold::{any_text_matches, compare_names_in};

/// `localized(name, localizations, locale)` (types.ts): the exact locale,
/// then its language alone (`ar-SA` -> `ar`), then the name as registered.
pub fn localized_in(name: &str, l: Option<&HashMap<String, String>>, locale: &str) -> String {
    let Some(map) = l else { return name.to_owned() };
    if let Some(v) = map.get(locale) {
        return v.clone();
    }
    let base = locale.split(['-', '_']).next().unwrap_or(locale);
    map.get(base).cloned().unwrap_or_else(|| name.to_owned())
}

pub fn is_sub(o: &v0::ApplicationCommandOption) -> bool {
    matches!(
        o.kind,
        v0::CommandOptionType::SubCommand | v0::CommandOptionType::SubCommandGroup
    )
}

/// Names in the reader's language.
#[derive(Clone)]
pub struct Lang {
    pub locale: String,
}

impl Lang {
    pub fn command(&self, c: &v0::ApplicationCommand) -> String {
        localized_in(&c.name, c.name_localizations.as_ref(), &self.locale)
    }
    pub fn option(&self, o: &v0::ApplicationCommandOption) -> String {
        localized_in(&o.name, o.name_localizations.as_ref(), &self.locale)
    }
    pub fn choice(&self, c: &v0::CommandOptionChoice) -> String {
        localized_in(&c.name, c.name_localizations.as_ref(), &self.locale)
    }
    pub fn command_text(&self, c: &v0::ApplicationCommand) -> String {
        localized_in(
            &c.description,
            c.description_localizations.as_ref(),
            &self.locale,
        )
    }
    pub fn option_text(&self, o: &v0::ApplicationCommandOption) -> String {
        localized_in(
            &o.description,
            o.description_localizations.as_ref(),
            &self.locale,
        )
    }
}

// ------------------------------------------------------------- the list

/// `dedupeCommands`: one entry per bot, kind and name; the server's own copy
/// wins over a global one of the same name.
pub fn dedupe(commands: Vec<v0::ApplicationCommand>) -> Vec<v0::ApplicationCommand> {
    let mut kept: Vec<v0::ApplicationCommand> = Vec::new();
    for c in commands {
        let same = |k: &v0::ApplicationCommand| {
            k.application_id == c.application_id && k.kind == c.kind && k.name == c.name
        };
        match kept.iter().position(same) {
            Some(i) if kept[i].server_id.is_none() && c.server_id.is_some() => {
                kept.remove(i);
                kept.push(c);
            }
            Some(_) => {}
            None => kept.push(c),
        }
    }
    kept
}

/// `dmCommands`: a bot's commands that make sense in a DM (global, no
/// server permission needed, not age-restricted).
pub fn dm_commands(commands: Vec<v0::ApplicationCommand>) -> Vec<v0::ApplicationCommand> {
    commands
        .into_iter()
        .filter(|c| c.server_id.is_none() && c.default_member_permissions.is_none() && !c.nsfw)
        .collect()
}

/// `usable`: the commands typed as `/name` here, one copy each; an
/// age-restricted one only in a channel marked as mature. The ones that open
/// an activity are not commands for people: the launcher shows activities.
pub fn usable(
    commands: &[v0::ApplicationCommand],
    nsfw_channel: bool,
) -> Vec<v0::ApplicationCommand> {
    dedupe(
        commands
            .iter()
            .filter(|c| {
                matches!(c.kind, v0::ApplicationCommandType::ChatInput)
                    && !zrzur_core::room_app::is_entry(&c.id)
            })
            .filter(|c| !c.nsfw || nsfw_channel)
            .cloned()
            .collect(),
    )
}

/// `query()`: the command word typed after `/`, lowercased.
pub fn query(content: &str) -> String {
    content
        .strip_prefix('/')
        .unwrap_or("")
        .split(char::is_whitespace)
        .next()
        .unwrap_or("")
        .to_lowercase()
}

/// `matches`: the commands whose name (in the reader's language or as
/// registered) holds the query, those starting with it first, then by name;
/// all of one bot's, else the first 25.
pub fn matching(
    usable: &[v0::ApplicationCommand],
    q: &str,
    only: Option<&str>,
    lang: &Lang,
) -> Vec<(v0::ApplicationCommand, String)> {
    let mut out: Vec<(v0::ApplicationCommand, String)> = usable
        .iter()
        .filter(|c| only.is_none_or(|id| c.application_id == id))
        .map(|c| (c.clone(), lang.command(c)))
        .filter(|(c, name)| {
            q.is_empty() || any_text_matches(&[Some(name.as_str()), Some(c.name.as_str())], q)
        })
        .collect();
    let starts = |c: &v0::ApplicationCommand, name: &str| {
        name.to_lowercase().starts_with(q) || c.name.to_lowercase().starts_with(q)
    };
    out.sort_by(|a, b| {
        starts(&b.0, &b.1)
            .cmp(&starts(&a.0, &a.1))
            .then_with(|| compare_names_in(&lang.locale, &a.1, &b.1))
    });
    if only.is_none() {
        out.truncate(25);
    }
    out
}

/// `typedCommand`: the one command a draft names in full (`/close`, with or
/// without spaces after it), by its name in the reader's language or as
/// registered; none when no command or more than one has that name.
pub fn typed_in_full<'a>(
    text: &str,
    usable: &'a [v0::ApplicationCommand],
    lang: &Lang,
) -> Option<&'a v0::ApplicationCommand> {
    let rest = text.strip_prefix('/')?;
    let word = rest.trim_end();
    if word.is_empty() || word.contains(char::is_whitespace) {
        return None;
    }
    let found: Vec<&v0::ApplicationCommand> = usable
        .iter()
        .filter(|c| lang.command(c) == word || c.name == word)
        .collect();
    (found.len() == 1).then(|| found[0])
}

/// The command a draft `/name ` (a space after the word) names, for the
/// effect that chooses a command typed or pasted in full.
pub fn typed_with_space<'a>(
    text: &str,
    usable: &'a [v0::ApplicationCommand],
    lang: &Lang,
) -> Option<&'a v0::ApplicationCommand> {
    let rest = text.strip_prefix('/')?;
    let end = rest.find(char::is_whitespace)?;
    let word = &rest[..end];
    if word.is_empty() {
        return None;
    }
    let found: Vec<&v0::ApplicationCommand> = usable
        .iter()
        .filter(|c| lang.command(c) == word || c.name == word)
        .collect();
    (found.len() == 1).then(|| found[0])
}

/// `commandStart`: `/name sub ` and the first required option ready to
/// fill (`name:`), in the reader's language. `path` holds the sub-command
/// names as shown.
pub fn command_start(command: &v0::ApplicationCommand, path: &[String], lang: &Lang) -> String {
    let mut options: &[v0::ApplicationCommandOption] = &command.options;
    for name in path {
        options = options
            .iter()
            .find(|o| &lang.option(o) == name)
            .and_then(|o| o.options.as_deref())
            .unwrap_or_default();
    }
    let first = options.iter().find(|o| o.required && !is_sub(o));
    let mut words = vec![lang.command(command)];
    words.extend(path.iter().cloned());
    format!(
        "/{} {}",
        words.join(" "),
        first
            .map(|o| format!("{}:", lang.option(o)))
            .unwrap_or_default()
    )
}

// -------------------------------------------------- the chosen command

/// `level()`: the sub-command words after the command, the options of the
/// level reached, and where options may start (a byte index).
pub struct Level<'a> {
    pub path: Vec<&'a v0::ApplicationCommandOption>,
    pub options: &'a [v0::ApplicationCommandOption],
    pub prefix: usize,
}

impl Level<'_> {
    /// A sub-command must be chosen before any option.
    pub fn choosing_sub(&self) -> bool {
        self.options.iter().any(is_sub)
    }
    /// The options to fill in (none while a sub-command is to be chosen).
    pub fn fill(&self) -> &[v0::ApplicationCommandOption] {
        if self.choosing_sub() {
            &[]
        } else {
            self.options
        }
    }
}

/// Whether `text` still starts with this command's word, as shown or as
/// registered.
pub fn names_command(text: &str, command: &v0::ApplicationCommand, lang: &Lang) -> bool {
    let Some(rest) = text.strip_prefix('/') else {
        return false;
    };
    let word = rest.split(char::is_whitespace).next().unwrap_or_default();
    word == lang.command(command) || word == command.name
}

pub fn level<'a>(command: &'a v0::ApplicationCommand, text: &str, lang: &Lang) -> Level<'a> {
    let mut options: &[v0::ApplicationCommandOption] = &command.options;
    let mut path = vec![];
    // the command's word as typed: it may be its registered name while the
    // reader sees a translated one of another length
    let mut end = text.find(char::is_whitespace).unwrap_or(text.len());
    loop {
        // `\s+(\S+)` from `end`, anchored
        let rest = &text[end..];
        let spaces = rest.len() - rest.trim_start().len();
        if spaces == 0 {
            break;
        }
        let after = &rest[spaces..];
        let w_len = after.find(char::is_whitespace).unwrap_or(after.len());
        if w_len == 0 {
            break;
        }
        let name = &after[..w_len];
        let Some(sub) = options.iter().find(|o| is_sub(o) && lang.option(o) == name) else {
            break;
        };
        path.push(sub);
        options = sub.options.as_deref().unwrap_or_default();
        end += spaces + w_len;
    }
    Level {
        path,
        options,
        prefix: end + 1,
    }
}

/// `OptionSpan`: one `name:value` in the message box (byte indices).
#[derive(Clone, Debug, PartialEq)]
pub struct OptionSpan {
    pub name: String,
    pub from: usize,
    pub name_end: usize,
    pub value_from: usize,
    pub value_to: usize,
    pub end: usize,
    pub value: String,
}

/// `parseCommandOptions`: the options in `text` after `prefix`. An option
/// starts with its name and a colon at the start or after white space, and
/// its value runs to the next option; a name given twice counts once.
pub fn parse_options(text: &str, prefix: usize, names: &[String]) -> Vec<OptionSpan> {
    if names.is_empty() {
        return vec![];
    }
    let mut sorted: Vec<&String> = names.iter().collect();
    sorted.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let mut found: Vec<(String, usize, usize)> = vec![];
    let mut seen: Vec<&str> = vec![];
    let mut prev_space = true;
    for (i, ch) in text.char_indices() {
        if prev_space && i >= prefix {
            if let Some(name) = sorted
                .iter()
                .find(|n| text[i..].starts_with(n.as_str()) && text[i + n.len()..].starts_with(':'))
            {
                if !seen.contains(&name.as_str()) {
                    seen.push(name.as_str());
                    found.push(((*name).clone(), i, i + name.len() + 1));
                }
            }
        }
        prev_space = ch.is_whitespace();
    }
    let mut out = vec![];
    for (ix, (name, from, name_end)) in found.iter().enumerate() {
        let end = found.get(ix + 1).map_or(text.len(), |n| n.1);
        let raw = &text[*name_end..end];
        let lead = raw.len() - raw.trim_start().len();
        let value = raw.trim().to_owned();
        out.push(OptionSpan {
            name: name.clone(),
            from: *from,
            name_end: *name_end,
            value_from: name_end + lead,
            value_to: name_end + lead + value.len(),
            end,
            value,
        });
    }
    out
}

/// `spanAtCursor`: the option the cursor is in.
pub fn span_at_cursor(spans: &[OptionSpan], cursor: usize) -> Option<&OptionSpan> {
    spans.iter().find(|s| cursor > s.from && cursor <= s.end)
}

/// What a pick of a suggestion does to the text (`fill`): the replaced
/// range and the text put there (a space after it unless one follows).
pub fn fill(text: &str, span: &OptionSpan, insert: &str) -> (std::ops::Range<usize>, String) {
    let (from, to) = if span.value.is_empty() {
        (span.name_end, span.name_end)
    } else {
        (span.value_from, span.value_to)
    };
    let next_is_space = text
        .get(to..)
        .and_then(|rest| rest.chars().next())
        .is_some_and(char::is_whitespace);
    (
        from..to,
        if next_is_space {
            insert.to_owned()
        } else {
            format!("{insert} ")
        },
    )
}

/// `goTo`: where the cursor goes for an option already typed, or the text
/// to add at the end for one that is not (`name:` after a space).
pub enum GoTo {
    Cursor(usize),
    Append(String),
}

pub fn go_to(text: &str, span: Option<&OptionSpan>, label: &str) -> GoTo {
    match span {
        Some(s) => GoTo::Cursor(if s.value.is_empty() {
            s.name_end
        } else {
            s.value_to
        }),
        None => {
            let gap = if !text.is_empty() && !text.ends_with(char::is_whitespace) {
                " "
            } else {
                ""
            };
            GoTo::Append(format!("{gap}{label}:"))
        }
    }
}

// ---------------------------------------------------------- the values

/// What the app knows to suggest and resolve values from (the server's
/// channels the person can see, its members and roles), and the words for
/// Yes and No in the reader's language.
#[derive(Default, Clone)]
pub struct Directory {
    /// id, name, voice
    pub channels: Vec<(String, String, bool)>,
    /// user id, display name, username
    pub members: Vec<(String, String, Option<String>)>,
    /// id, name (in the server's order)
    pub roles: Vec<(String, String)>,
    pub yes: String,
    pub no: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub key: String,
    pub label: String,
    pub detail: Option<String>,
    pub insert: String,
}

fn mention_id<'a>(raw: &'a str, open: &str) -> Option<&'a str> {
    let id = raw.strip_prefix(open)?.strip_suffix('>')?;
    (id.len() == 26
        && id
            .chars()
            .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()))
    .then_some(id)
}

fn is_mention(raw: &str) -> bool {
    mention_id(raw, "<@").is_some()
        || mention_id(raw, "<%").is_some()
        || mention_id(raw, "<#").is_some()
}

/// `suggestions`: values offered for the option the cursor is in, at most
/// 12, those matching what is typed; none once a listed value is typed. A
/// bot's own suggestions (`auto`) are shown as they came.
pub fn suggestions(
    option: &v0::ApplicationCommandOption,
    typed: &str,
    dir: &Directory,
    auto: &[v0::CommandOptionChoice],
    lang: &Lang,
) -> Vec<Suggestion> {
    if is_mention(typed) {
        return vec![];
    }
    let q = typed.to_lowercase();
    let mut list: Vec<Suggestion> = vec![];
    let plain = |key: String, label: String| Suggestion {
        key,
        insert: label.clone(),
        label,
        detail: None,
    };
    if let Some(choices) = option.choices.as_ref().filter(|c| !c.is_empty()) {
        list = choices
            .iter()
            .map(|c| plain(value_key(&c.value), lang.choice(c)))
            .collect();
    } else if option.autocomplete {
        let auto: Vec<Suggestion> = auto
            .iter()
            .map(|c| plain(value_key(&c.value), lang.choice(c)))
            .collect();
        return if !q.is_empty() && auto.iter().any(|s| s.insert.to_lowercase() == q) {
            vec![]
        } else {
            auto
        };
    } else {
        match option.kind {
            v0::CommandOptionType::Boolean => {
                list = vec![
                    plain("true".into(), dir.yes.clone()),
                    plain("false".into(), dir.no.clone()),
                ]
            }
            v0::CommandOptionType::Channel => {
                list = dir
                    .channels
                    .iter()
                    .filter(|(_, _, voice)| {
                        option
                            .channel_types
                            .as_ref()
                            .filter(|t| !t.is_empty())
                            .is_none_or(|types| {
                                types.contains(if *voice {
                                    &v0::CommandChannelType::Voice
                                } else {
                                    &v0::CommandChannelType::Text
                                })
                            })
                    })
                    .map(|(id, name, _)| Suggestion {
                        key: id.clone(),
                        label: format!("#{name}"),
                        detail: None,
                        insert: format!("<#{id}>"),
                    })
                    .collect()
            }
            v0::CommandOptionType::User | v0::CommandOptionType::Mentionable => {
                list = dir
                    .members
                    .iter()
                    .map(|(id, name, user)| Suggestion {
                        key: id.clone(),
                        label: name.clone(),
                        detail: user.clone(),
                        insert: format!("<@{id}>"),
                    })
                    .collect()
            }
            _ => {}
        }
    }
    if matches!(
        option.kind,
        v0::CommandOptionType::Role | v0::CommandOptionType::Mentionable
    ) {
        list.extend(dir.roles.iter().map(|(id, name)| Suggestion {
            key: id.clone(),
            label: format!("@{name}"),
            detail: None,
            insert: format!("<%{id}>"),
        }));
    }
    if !q.is_empty() && list.iter().any(|s| s.insert.to_lowercase() == q) {
        return vec![];
    }
    list.into_iter()
        .filter(|s| {
            q.is_empty() || any_text_matches(&[Some(s.label.as_str()), s.detail.as_deref()], &q)
        })
        .take(12)
        .collect()
}

fn value_key(v: &v0::CommandOptionValue) -> String {
    match v {
        v0::CommandOptionValue::Integer(i) => i.to_string(),
        v0::CommandOptionValue::Number(n) => n.to_string(),
        v0::CommandOptionValue::String(s) => s.clone(),
    }
}

fn value_json(v: &v0::CommandOptionValue) -> Value {
    match v {
        v0::CommandOptionValue::Integer(i) => json!(i),
        v0::CommandOptionValue::Number(n) => json!(n),
        v0::CommandOptionValue::String(s) => json!(s),
    }
}

fn kind_name(k: v0::CommandOptionType) -> &'static str {
    match k {
        v0::CommandOptionType::SubCommand => "SubCommand",
        v0::CommandOptionType::SubCommandGroup => "SubCommandGroup",
        v0::CommandOptionType::String => "String",
        v0::CommandOptionType::Integer => "Integer",
        v0::CommandOptionType::Number => "Number",
        v0::CommandOptionType::Boolean => "Boolean",
        v0::CommandOptionType::User => "User",
        v0::CommandOptionType::Role => "Role",
        v0::CommandOptionType::Channel => "Channel",
        v0::CommandOptionType::Mentionable => "Mentionable",
        v0::CommandOptionType::Attachment => "Attachment",
    }
}

/// Values shown as one thing and sent as another: a bot's suggestion
/// (label -> value) and an uploaded file (file name -> upload id).
#[derive(Default, Clone)]
pub struct Held {
    pub auto: HashMap<String, Value>,
    pub uploads: HashMap<String, String>,
}

/// `resolve`: the value of one option from its text, or why it is not
/// valid (in the reader's language).
pub fn resolve(
    option: &v0::ApplicationCommandOption,
    raw: &str,
    dir: &Directory,
    held: &Held,
    lang: &Lang,
) -> Result<Value, String> {
    let name = lang.option(option);
    let lower = raw.to_lowercase();
    let listed = || {
        zrzur_i18n::t_args(
            "Choose one of the listed values for \"{name}\".",
            &[("name", zrzur_ui_kit::arg(name.clone()))],
        )
    };
    if let Some(choices) = option.choices.as_ref().filter(|c| !c.is_empty()) {
        return choices
            .iter()
            .find(|c| lang.choice(c).to_lowercase() == lower || value_key(&c.value) == raw)
            .map(|c| value_json(&c.value))
            .ok_or_else(listed);
    }
    if option.autocomplete
        && let Some(v) = held.auto.get(raw)
    {
        return Ok(v.clone());
    }
    let bare = lower.trim_start_matches(['@', '#']).to_owned();
    let pick = |id: Option<String>| {
        id.ok_or_else(|| {
            zrzur_i18n::t_args(
                "Choose \"{name}\" from the list.",
                &[("name", zrzur_ui_kit::arg(name.clone()))],
            )
        })
    };
    match option.kind {
        v0::CommandOptionType::Integer | v0::CommandOptionType::Number => {
            let n: f64 = raw
                .replacen(',', ".", 1)
                .trim()
                .parse()
                .map_err(|_| needs_number(&name))?;
            if !n.is_finite() {
                return Err(needs_number(&name));
            }
            if matches!(option.kind, v0::CommandOptionType::Integer) {
                if n.fract() != 0. {
                    return Err(needs_number(&name));
                }
                return Ok(json!(n as i64));
            }
            Ok(json!(n))
        }
        v0::CommandOptionType::Boolean => {
            if [dir.yes.to_lowercase(), "true".into(), "yes".into()].contains(&lower) {
                Ok(json!(true))
            } else if [dir.no.to_lowercase(), "false".into(), "no".into()].contains(&lower) {
                Ok(json!(false))
            } else {
                Err(listed())
            }
        }
        v0::CommandOptionType::User
        | v0::CommandOptionType::Role
        | v0::CommandOptionType::Mentionable
        | v0::CommandOptionType::Channel => {
            let k = option.kind;
            let user_like = matches!(
                k,
                v0::CommandOptionType::User | v0::CommandOptionType::Mentionable
            );
            let role_like = matches!(
                k,
                v0::CommandOptionType::Role | v0::CommandOptionType::Mentionable
            );
            let channel = matches!(k, v0::CommandOptionType::Channel);
            let id = (user_like.then(|| mention_id(raw, "<@")).flatten())
                .or_else(|| role_like.then(|| mention_id(raw, "<%")).flatten())
                .or_else(|| channel.then(|| mention_id(raw, "<#")).flatten())
                .map(str::to_owned)
                .or_else(|| {
                    channel
                        .then(|| {
                            dir.channels
                                .iter()
                                .find(|(_, n, _)| n.to_lowercase() == bare)
                                .map(|c| c.0.clone())
                        })
                        .flatten()
                })
                .or_else(|| {
                    user_like
                        .then(|| {
                            dir.members
                                .iter()
                                .find(|(_, d, u)| {
                                    d.to_lowercase() == bare
                                        || u.as_ref().is_some_and(|u| u.to_lowercase() == bare)
                                })
                                .map(|m| m.0.clone())
                        })
                        .flatten()
                })
                .or_else(|| {
                    role_like
                        .then(|| {
                            dir.roles
                                .iter()
                                .find(|(_, n)| n.to_lowercase() == bare)
                                .map(|r| r.0.clone())
                        })
                        .flatten()
                });
            pick(id).map(|id| json!(id))
        }
        v0::CommandOptionType::Attachment => {
            held.uploads.get(raw).map(|id| json!(id)).ok_or_else(|| {
                zrzur_i18n::t_args(
                    "Upload a file for \"{name}\".",
                    &[("name", zrzur_ui_kit::arg(name.clone()))],
                )
            })
        }
        _ => Ok(json!(raw)),
    }
}

fn needs_number(name: &str) -> String {
    zrzur_i18n::t_args(
        "\"{name}\" needs a number.",
        &[("name", zrzur_ui_kit::arg(name))],
    )
}

/// `collect`: every option with a value, in the bot's shape; the first one
/// missing or not valid stops it (its index and why), unless `lenient`.
pub fn collect(
    options: &[v0::ApplicationCommandOption],
    spans: &[OptionSpan],
    dir: &Directory,
    held: &Held,
    lang: &Lang,
    lenient: bool,
) -> Result<Vec<Value>, (String, usize)> {
    let mut leaf = vec![];
    for (i, o) in options.iter().enumerate() {
        let label = lang.option(o);
        let raw = spans
            .iter()
            .find(|s| s.name == label)
            .map(|s| s.value.as_str())
            .unwrap_or("");
        if raw.is_empty() {
            if o.required && !lenient {
                return Err((
                    zrzur_i18n::t_args("Fill in \"{0}\".", &[("0", zrzur_ui_kit::arg(label))]),
                    i,
                ));
            }
            continue;
        }
        match resolve(o, raw, dir, held, lang) {
            Ok(value) => {
                leaf.push(json!({ "name": o.name, "type": kind_name(o.kind), "value": value }))
            }
            Err(_) if lenient => {}
            Err(e) => return Err((e, i)),
        }
    }
    Ok(leaf)
}

/// `wrap`: the values inside the chosen sub-command and group.
pub fn wrap(path: &[&v0::ApplicationCommandOption], leaf: Vec<Value>) -> Vec<Value> {
    let mut out = leaf;
    for o in path.iter().rev() {
        out = vec![json!({ "name": o.name, "type": kind_name(o.kind), "options": out })];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opt(
        name: &str,
        kind: v0::CommandOptionType,
        required: bool,
    ) -> v0::ApplicationCommandOption {
        serde_json::from_value(json!({ "type": kind_name(kind), "name": name, "description": "", "required": required })).unwrap()
    }

    fn cmd(
        id: &str,
        app: &str,
        name: &str,
        options: Vec<v0::ApplicationCommandOption>,
    ) -> v0::ApplicationCommand {
        serde_json::from_value(json!({
            "_id": id, "application_id": app, "type": "ChatInput", "name": name,
            "description": format!("{name} it"), "options": options, "version": "1"
        }))
        .unwrap()
    }

    fn en() -> Lang {
        Lang {
            locale: "en".into(),
        }
    }

    /// Its registered name typed while the reader sees a longer or shorter
    /// translated one: the text was cut inside a letter and the app closed
    #[test]
    fn a_command_typed_by_its_registered_name() {
        let mut c = cmd(
            "1",
            "a",
            "ayah",
            vec![opt("surah", v0::CommandOptionType::String, true)],
        );
        c.name_localizations = serde_json::from_value(json!({ "ar": "آية" })).unwrap();
        let ar = Lang {
            locale: "ar".into(),
        };
        assert_eq!(ar.command(&c), "آية");
        for text in [
            "/ayah س",
            "/ayah surah:س",
            "/آية surah:س",
            "/ayah",
            "/a",
            "/",
        ] {
            let l = level(&c, text, &ar);
            assert!(l.prefix <= text.len() + 1);
            let _ = parse_options(text, l.prefix, &["surah".into()]);
        }
        assert_eq!(
            parse_options(
                "/ayah surah:س",
                level(&c, "/ayah surah:س", &ar).prefix,
                &["surah".into()]
            )[0]
            .value,
            "س"
        );
        assert!(names_command("/ayah س", &c, &ar) && names_command("/آية", &c, &ar));
        assert!(!names_command("/aya", &c, &ar) && !names_command("ayah", &c, &ar));
    }

    /// A value put in after the text got shorter (a file that took a while)
    #[test]
    fn filling_a_place_that_is_gone_does_not_crash() {
        let spans = parse_options("/play file:abc", 6, &["file".into()]);
        for text in ["/play fil", "/play سسسس", ""] {
            let _ = fill(text, &spans[0], "x.png");
        }
    }

    // ---- commandText.test.ts

    #[test]
    fn options_run_to_the_next_name() {
        let text = "/play game:Tic Tac Toe difficulty:hard";
        let spans = parse_options(text, 6, &["game".into(), "difficulty".into()]);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].value, "Tic Tac Toe");
        assert_eq!(spans[1].value, "hard");
        assert_eq!(&text[spans[0].value_from..spans[0].value_to], "Tic Tac Toe");
    }

    #[test]
    fn a_longer_name_is_not_shadowed() {
        let spans = parse_options(
            "/x game:a game_mode:b",
            3,
            &["game".into(), "game_mode".into()],
        );
        assert_eq!(
            spans
                .iter()
                .map(|s| (s.name.as_str(), s.value.as_str()))
                .collect::<Vec<_>>(),
            vec![("game", "a"), ("game_mode", "b")]
        );
    }

    #[test]
    fn a_name_inside_a_word_or_given_twice_is_value_text() {
        let spans = parse_options(
            "/x note:endgame:1 note:2",
            3,
            &["note".into(), "game".into()],
        );
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].value, "endgame:1 note:2");
    }

    #[test]
    fn options_before_the_prefix_do_not_count() {
        assert!(parse_options("/game:x", 7, &["game".into()]).is_empty());
    }

    #[test]
    fn arabic_option_names_and_values() {
        let text = "/آية سورة:البقرة رقم:٢٥٥";
        let spans = parse_options(text, "/آية ".len(), &["سورة".into(), "رقم".into()]);
        assert_eq!(spans[0].value, "البقرة");
        assert_eq!(spans[1].value, "٢٥٥");
        assert_eq!(
            span_at_cursor(&spans, text.len()).map(|s| s.name.as_str()),
            Some("رقم")
        );
    }

    #[test]
    fn the_cursor_is_in_an_option_up_to_the_next() {
        let text = "/x a:1 b:2";
        let spans = parse_options(text, 3, &["a".into(), "b".into()]);
        assert_eq!(span_at_cursor(&spans, 3), None);
        assert_eq!(
            span_at_cursor(&spans, 4).map(|s| s.name.as_str()),
            Some("a")
        );
        assert_eq!(
            span_at_cursor(&spans, 7).map(|s| s.name.as_str()),
            Some("a")
        );
        assert_eq!(
            span_at_cursor(&spans, 8).map(|s| s.name.as_str()),
            Some("b")
        );
    }

    // ---- commandList.test.ts

    #[test]
    fn the_servers_copy_wins_and_each_name_once() {
        let mut global = cmd("1", "bot", "close", vec![]);
        global.server_id = None;
        let mut local = cmd("2", "bot", "close", vec![]);
        local.server_id = Some("s".into());
        let other = cmd("3", "bot2", "close", vec![]);
        let kept = dedupe(vec![global, local, other]);
        assert_eq!(
            kept.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["2", "3"]
        );
    }

    #[test]
    fn a_draft_names_one_command_in_full() {
        let list = vec![
            cmd("1", "a", "close", vec![]),
            cmd("2", "a", "help", vec![]),
            cmd("3", "b", "help", vec![]),
        ];
        assert_eq!(
            typed_in_full("/close", &list, &en()).map(|c| c.id.as_str()),
            Some("1")
        );
        assert_eq!(
            typed_in_full("/close  ", &list, &en()).map(|c| c.id.as_str()),
            Some("1")
        );
        assert!(
            typed_in_full("/help", &list, &en()).is_none(),
            "two have it"
        );
        assert!(typed_in_full("/clo", &list, &en()).is_none());
        assert!(typed_in_full("/close now", &list, &en()).is_none());
    }

    #[test]
    fn a_dm_keeps_global_commands_anyone_may_use() {
        let mut a = cmd("1", "b", "a", vec![]);
        a.server_id = Some("s".into());
        let mut b = cmd("2", "b", "b", vec![]);
        b.default_member_permissions = Some(8);
        let mut c = cmd("3", "b", "c", vec![]);
        c.nsfw = true;
        let d = cmd("4", "b", "d", vec![]);
        assert_eq!(
            dm_commands(vec![a, b, c, d])
                .iter()
                .map(|c| c.id.as_str())
                .collect::<Vec<_>>(),
            vec!["4"]
        );
    }

    // ---- CommandPicker.tsx

    #[test]
    fn names_starting_with_the_query_first_then_by_name() {
        let list = vec![
            cmd("1", "a", "zahra", vec![]),
            cmd("2", "a", "ayah", vec![]),
            cmd("3", "a", "azkar", vec![]),
            cmd("4", "a", "help", vec![]),
        ];
        let found = matching(&list, "a", None, &en());
        assert_eq!(
            found
                .iter()
                .map(|(c, _)| c.name.as_str())
                .collect::<Vec<_>>(),
            vec!["ayah", "azkar", "zahra"]
        );
    }

    #[test]
    fn found_by_the_localized_name_with_arabic_folding() {
        let mut c = cmd("1", "a", "ayah", vec![]);
        c.name_localizations = Some(HashMap::from([("ar".to_owned(), "آية".to_owned())]));
        let ar = Lang {
            locale: "ar-SA".into(),
        };
        assert_eq!(
            matching(std::slice::from_ref(&c), "ايه", None, &ar).len(),
            1,
            "alef forms and ta marbuta fold"
        );
        assert_eq!(
            matching(&[c], "ayah", None, &ar).len(),
            1,
            "the registered name too"
        );
    }

    #[test]
    fn all_bots_at_most_25_one_bot_all() {
        let list: Vec<_> = (0..40)
            .map(|i| cmd(&i.to_string(), "a", &format!("c{i:02}"), vec![]))
            .collect();
        assert_eq!(matching(&list, "", None, &en()).len(), 25);
        assert_eq!(matching(&list, "", Some("a"), &en()).len(), 40);
    }

    #[test]
    fn age_restricted_only_in_a_mature_channel() {
        let mut c = cmd("1", "a", "x", vec![]);
        c.nsfw = true;
        assert!(usable(std::slice::from_ref(&c), false).is_empty());
        assert_eq!(usable(&[c], true).len(), 1);
    }

    #[test]
    fn a_pick_writes_the_first_required_option() {
        let c = cmd(
            "1",
            "a",
            "play",
            vec![
                opt("difficulty", v0::CommandOptionType::String, false),
                opt("game", v0::CommandOptionType::String, true),
            ],
        );
        assert_eq!(command_start(&c, &[], &en()), "/play game:");
        let plain = cmd("2", "a", "ping", vec![]);
        assert_eq!(command_start(&plain, &[], &en()), "/ping ");
    }

    #[test]
    fn what_opens_an_activity_is_no_command() {
        zrzur_core::room_app::note_entry("open-1");
        let list = [
            cmd("open-1", "a", "launch", vec![]),
            cmd("say-1", "a", "draw", vec![]),
        ];
        let left: Vec<_> = usable(&list, true).into_iter().map(|c| c.name).collect();
        assert_eq!(left, ["draw"], "the bot's own command stays");
        assert!(typed_in_full("/launch", &usable(&list, true), &en()).is_none());
        assert!(typed_with_space("/launch ", &usable(&list, true), &en()).is_none());
    }

    #[test]
    fn localized_falls_back_to_the_language() {
        let m = HashMap::from([
            ("ar".to_owned(), "آية".to_owned()),
            ("zh-Hans".to_owned(), "经文".to_owned()),
        ]);
        assert_eq!(localized_in("ayah", Some(&m), "ar-SA"), "آية");
        assert_eq!(localized_in("ayah", Some(&m), "zh-Hans"), "经文");
        assert_eq!(localized_in("ayah", Some(&m), "de"), "ayah");
    }

    fn with_subs() -> v0::ApplicationCommand {
        let mut show = opt("show", v0::CommandOptionType::SubCommand, false);
        show.options = Some(vec![
            opt("surah", v0::CommandOptionType::Integer, true),
            opt("verse", v0::CommandOptionType::Integer, false),
        ]);
        let random = opt("random", v0::CommandOptionType::SubCommand, false);
        cmd("1", "a", "ayah", vec![show, random])
    }

    #[test]
    fn sub_commands_then_their_options() {
        let c = with_subs();
        let l = level(&c, "/ayah ", &en());
        assert!(l.choosing_sub());
        let text = "/ayah show surah:2 verse:255";
        let l = level(&c, text, &en());
        assert!(!l.choosing_sub());
        assert_eq!(l.path.len(), 1);
        assert_eq!(l.prefix, "/ayah show ".len());
        let names: Vec<String> = l.fill().iter().map(|o| en().option(o)).collect();
        let spans = parse_options(text, l.prefix, &names);
        let leaf = collect(
            l.fill(),
            &spans,
            &Directory::default(),
            &Held::default(),
            &en(),
            false,
        )
        .unwrap();
        let sent = wrap(&l.path, leaf);
        assert_eq!(
            sent,
            vec![json!({ "name": "show", "type": "SubCommand", "options": [
                { "name": "surah", "type": "Integer", "value": 2 },
                { "name": "verse", "type": "Integer", "value": 255 }
            ]})]
        );
        assert_eq!(
            command_start(&c, &["show".into()], &en()),
            "/ayah show surah:"
        );
    }

    #[test]
    fn a_missing_required_option_is_named() {
        let c = with_subs();
        let l = level(&c, "/ayah show verse:3", &en());
        let spans = parse_options(
            "/ayah show verse:3",
            l.prefix,
            &["surah".into(), "verse".into()],
        );
        let err = collect(
            l.fill(),
            &spans,
            &Directory::default(),
            &Held::default(),
            &en(),
            false,
        )
        .unwrap_err();
        assert_eq!(err.1, 0);
        assert!(err.0.contains("surah"));
        // lenient (autocomplete): what is there
        assert_eq!(
            collect(
                l.fill(),
                &spans,
                &Directory::default(),
                &Held::default(),
                &en(),
                true
            )
            .unwrap()
            .len(),
            1
        );
    }

    fn dir() -> Directory {
        Directory {
            channels: vec![
                ("01HZZZZZZZZZZZZZZZZZZZZZZA".into(), "general".into(), false),
                ("01HZZZZZZZZZZZZZZZZZZZZZZB".into(), "lounge".into(), true),
            ],
            members: vec![(
                "01HZZZZZZZZZZZZZZZZZZZZZZC".into(),
                "Maher".into(),
                Some("maher".into()),
            )],
            roles: vec![("01HZZZZZZZZZZZZZZZZZZZZZZD".into(), "Mods".into())],
            yes: "Yes".into(),
            no: "No".into(),
        }
    }

    #[test]
    fn values_are_checked_like_the_web() {
        let (d, h, l) = (dir(), Held::default(), en());
        let int = opt("n", v0::CommandOptionType::Integer, true);
        assert_eq!(resolve(&int, "3", &d, &h, &l), Ok(json!(3)));
        assert_eq!(resolve(&int, "3.0", &d, &h, &l), Ok(json!(3)));
        assert!(resolve(&int, "3.5", &d, &h, &l).is_err());
        let num = opt("x", v0::CommandOptionType::Number, true);
        assert_eq!(resolve(&num, "2,5", &d, &h, &l), Ok(json!(2.5)));
        let b = opt("b", v0::CommandOptionType::Boolean, true);
        assert_eq!(resolve(&b, "Yes", &d, &h, &l), Ok(json!(true)));
        assert_eq!(resolve(&b, "false", &d, &h, &l), Ok(json!(false)));
        assert!(resolve(&b, "maybe", &d, &h, &l).is_err());
        let u = opt("u", v0::CommandOptionType::User, true);
        assert_eq!(
            resolve(&u, "@maher", &d, &h, &l),
            Ok(json!("01HZZZZZZZZZZZZZZZZZZZZZZC"))
        );
        assert_eq!(
            resolve(&u, "<@01HZZZZZZZZZZZZZZZZZZZZZZC>", &d, &h, &l),
            Ok(json!("01HZZZZZZZZZZZZZZZZZZZZZZC"))
        );
        assert!(resolve(&u, "nobody", &d, &h, &l).is_err());
        let ch = opt("c", v0::CommandOptionType::Channel, true);
        assert_eq!(
            resolve(&ch, "#general", &d, &h, &l),
            Ok(json!("01HZZZZZZZZZZZZZZZZZZZZZZA"))
        );
        let m = opt("m", v0::CommandOptionType::Mentionable, true);
        assert_eq!(
            resolve(&m, "<%01HZZZZZZZZZZZZZZZZZZZZZZD>", &d, &h, &l),
            Ok(json!("01HZZZZZZZZZZZZZZZZZZZZZZD"))
        );
        let f = opt("f", v0::CommandOptionType::Attachment, true);
        assert!(resolve(&f, "a.png", &d, &h, &l).is_err());
        let held = Held {
            uploads: HashMap::from([("a.png".to_owned(), "file1".to_owned())]),
            ..Default::default()
        };
        assert_eq!(resolve(&f, "a.png", &d, &held, &l), Ok(json!("file1")));
    }

    #[test]
    fn choices_by_their_shown_name_or_value() {
        let mut o = opt("level", v0::CommandOptionType::String, true);
        o.choices = Some(vec![
            serde_json::from_value(
                json!({ "name": "Hard", "name_localizations": { "ar": "صعب" }, "value": "h" }),
            )
            .unwrap(),
        ]);
        let ar = Lang {
            locale: "ar".into(),
        };
        assert_eq!(
            resolve(&o, "صعب", &dir(), &Held::default(), &ar),
            Ok(json!("h"))
        );
        assert_eq!(
            resolve(&o, "h", &dir(), &Held::default(), &ar),
            Ok(json!("h"))
        );
        assert!(resolve(&o, "easy", &dir(), &Held::default(), &ar).is_err());
        assert_eq!(suggestions(&o, "", &dir(), &[], &ar)[0].insert, "صعب");
        assert!(
            suggestions(&o, "صعب", &dir(), &[], &ar).is_empty(),
            "already chosen"
        );
    }

    #[test]
    fn suggestions_by_kind() {
        let (d, l) = (dir(), en());
        let mut ch = opt("c", v0::CommandOptionType::Channel, true);
        assert_eq!(suggestions(&ch, "", &d, &[], &l).len(), 2);
        ch.channel_types = Some(vec![v0::CommandChannelType::Voice]);
        let s = suggestions(&ch, "", &d, &[], &l);
        assert_eq!(
            (s.len(), s[0].label.as_str(), s[0].insert.as_str()),
            (1, "#lounge", "<#01HZZZZZZZZZZZZZZZZZZZZZZB>")
        );
        let m = opt("m", v0::CommandOptionType::Mentionable, true);
        assert_eq!(
            suggestions(&m, "", &d, &[], &l).len(),
            2,
            "members and roles"
        );
        assert_eq!(suggestions(&m, "ma", &d, &[], &l).len(), 1);
        let b = opt("b", v0::CommandOptionType::Boolean, true);
        assert_eq!(
            suggestions(&b, "", &d, &[], &l)
                .iter()
                .map(|s| s.insert.as_str())
                .collect::<Vec<_>>(),
            vec!["Yes", "No"]
        );
        assert!(
            suggestions(
                &opt("u", v0::CommandOptionType::User, true),
                "<@01HZZZZZZZZZZZZZZZZZZZZZZC>",
                &d,
                &[],
                &l
            )
            .is_empty()
        );
    }

    #[test]
    fn fill_and_go_to_edit_the_text_like_the_web() {
        let text = "/x a: b:2";
        let spans = parse_options(text, 3, &["a".into(), "b".into()]);
        let (range, insert) = fill(text, &spans[0], "one");
        assert_eq!((range, insert.as_str()), (5..5, "one"));
        let (range, insert) = fill(text, &spans[1], "3");
        assert_eq!((range, insert.as_str()), (8..9, "3 "));
        assert!(matches!(go_to(text, Some(&spans[1]), "b"), GoTo::Cursor(9)));
        assert!(matches!(go_to("/x", None, "c"), GoTo::Append(s) if s == " c:"));
        assert!(matches!(go_to("/x ", None, "c"), GoTo::Append(s) if s == "c:"));
    }
}
