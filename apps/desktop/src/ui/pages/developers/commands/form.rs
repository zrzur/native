//! `commandForm.ts`: the form's drafts, the JSON the API takes, and the
//! rules the server checks (`validate_command` / `validate_command_set` of
//! the backend), every problem with the field it is in. Works on the JSON
//! itself, so a bot's own list and an import are checked the same way.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value, json};

/// `LIMITS`
pub mod limits {
    pub const CHAT_INPUT: usize = 100;
    pub const USER: usize = 5;
    pub const MESSAGE: usize = 5;
    pub const OPTIONS: usize = 25;
    pub const CHOICES: usize = 25;
    pub const LOCALIZATIONS: usize = 30;
    pub const NAME: usize = 32;
    pub const DESCRIPTION: usize = 100;
    pub const CHOICE_NAME: usize = 100;
    pub const CHOICE_VALUE: usize = 100;
    pub const STRING_LENGTH: usize = 6000;
    pub const TOTAL_CHARACTERS: usize = 8000;
    pub const SAFE_INTEGER: f64 = 9_007_199_254_740_991.;
}
use limits as L;

/// `FORM_LOCALES`
pub const FORM_LOCALES: [&str; 3] = ["ar", "en", "de"];

/// `OPTION_TYPES`
pub const OPTION_TYPES: [&str; 11] = [
    "String",
    "Integer",
    "Number",
    "Boolean",
    "User",
    "Role",
    "Channel",
    "Mentionable",
    "Attachment",
    "SubCommand",
    "SubCommandGroup",
];

pub fn is_subcommand(t: &str) -> bool {
    t == "SubCommand" || t == "SubCommandGroup"
}
pub fn takes_choices(t: &str) -> bool {
    t == "String" || t == "Integer" || t == "Number"
}
pub fn is_numeric(t: &str) -> bool {
    t == "Integer" || t == "Number"
}

fn limit_of(t: &str) -> usize {
    match t {
        "User" => L::USER,
        "Message" => L::MESSAGE,
        _ => L::CHAT_INPUT,
    }
}

/// A number field that is not a number: JSON has no NaN, so the draft's
/// data carries this mark; the rules treat it as a number that is not one
/// (it never reaches the server: it is always a problem).
pub const NAN_MARK: &str = "\u{0}NaN";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    NameLength,
    NameChars,
    MenuNameSpaces,
    DescriptionLength,
    ControlChars,
    TooManyLocalizations,
    BadLocale,
    SubcommandExtras,
    GroupNotTop,
    GroupEmpty,
    GroupOnlySubcommands,
    SubcommandTooDeep,
    SubcommandNested,
    OptionsOnlyForSubcommands,
    ChoicesNotAllowed,
    ChoicesAndAutocomplete,
    ChoiceCount,
    ChoiceNameLength,
    DuplicateChoice,
    ChoiceValueLength,
    ChoiceValueType,
    AutocompleteNotAllowed,
    MinMaxType,
    Bound,
    BoundWhole,
    MinAboveMax,
    LengthType,
    LengthRange,
    ChannelTypesType,
    ChannelTypes,
    TooManyOptions,
    MixedSubcommands,
    DuplicateOption,
    RequiredAfterOptional,
    MenuNoDescription,
    MenuNoOptions,
    TotalCharacters,
    NegativePermissions,
    DuplicateCommand,
    TooManyCommands,
    BadShape,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// `name`, `options.0.choices.2.value`, …
    pub path: String,
    pub rule: Rule,
    pub max: Option<usize>,
}

fn push(out: &mut Vec<Problem>, path: impl Into<String>, rule: Rule, max: Option<usize>) {
    out.push(Problem {
        path: path.into(),
        rule,
        max,
    });
}

/// `chars`: Unicode scalar values, as the server counts.
pub fn chars(s: &str) -> usize {
    s.chars().count()
}

/// `clip`
pub fn clip(s: &str, max: usize) -> String {
    if chars(s) > max {
        s.chars().take(max).collect()
    } else {
        s.to_owned()
    }
}

/// `rustTrim`: Unicode White_Space only (Rust's own `trim`).
pub fn rust_trim(s: &str) -> &str {
    s.trim()
}

/// `RE_COMMAND_NAME` (`[\p{Ll}\p{Lm}\p{Lo}\p{M}\p{N}_-]+`): letters that are
/// not capitals, marks, digits, `_` and `-`.
fn is_command_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| {
            c == '_' || c == '-' || c.is_numeric() || (c.is_alphabetic() && !c.is_uppercase())
        })
}

/// `RE_LOCALE`: `^[a-z]{2,3}(-[A-Za-z0-9]{2,8})?$`
fn is_locale(s: &str) -> bool {
    let (lang, rest) = match s.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    };
    let lang_ok = (2..=3).contains(&lang.len()) && lang.bytes().all(|b| b.is_ascii_lowercase());
    let rest_ok = rest
        .is_none_or(|r| (2..=8).contains(&r.len()) && r.bytes().all(|b| b.is_ascii_alphanumeric()));
    lang_ok && rest_ok
}

fn has_control(s: &str) -> bool {
    s.chars().any(char::is_control)
}

type Check = fn(&str, &str, &mut Vec<Problem>);

fn check_chat_name(path: &str, name: &str, out: &mut Vec<Problem>) {
    let n = chars(name);
    if n == 0 || n > L::NAME {
        push(out, path, Rule::NameLength, Some(L::NAME));
    } else if !is_command_name(name) {
        push(out, path, Rule::NameChars, None);
    }
}

fn check_menu_name(path: &str, name: &str, out: &mut Vec<Problem>) {
    let n = chars(name);
    if n == 0 || n > L::NAME {
        push(out, path, Rule::NameLength, Some(L::NAME));
    } else if rust_trim(name) != name || has_control(name) {
        push(out, path, Rule::MenuNameSpaces, None);
    }
}

fn check_description(path: &str, text: &str, out: &mut Vec<Problem>) {
    let n = chars(text);
    if n == 0 || n > L::DESCRIPTION {
        push(out, path, Rule::DescriptionLength, Some(L::DESCRIPTION));
    } else if has_control(text) {
        push(out, path, Rule::ControlChars, None);
    }
}

fn check_choice_name(path: &str, text: &str, out: &mut Vec<Problem>) {
    let n = chars(text);
    if n == 0 || n > L::CHOICE_NAME {
        push(out, path, Rule::ChoiceNameLength, Some(L::CHOICE_NAME));
    }
}

fn check_localizations(
    path: &str,
    map: Option<&Value>,
    check: Check,
    out: &mut Vec<Problem>,
) -> usize {
    let Some(Value::Object(map)) = map else {
        return 0;
    };
    if map.len() > L::LOCALIZATIONS {
        push(
            out,
            path,
            Rule::TooManyLocalizations,
            Some(L::LOCALIZATIONS),
        );
    }
    let mut total = 0;
    for (locale, value) in map {
        if !is_locale(locale) {
            push(out, path, Rule::BadLocale, None);
        }
        let v = value.as_str().unwrap_or("");
        check(&format!("{path}.{locale}"), v, out);
        total += chars(v);
    }
    total
}

/// The value as a number; the NaN mark is a number that is NaN.
fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) if s == NAN_MARK => Some(f64::NAN),
        _ => None,
    }
}

fn check_bound(path: &str, value: f64, integer: bool, out: &mut Vec<Problem>) {
    if !value.is_finite() || value.abs() > L::SAFE_INTEGER {
        push(out, path, Rule::Bound, None);
    } else if integer && value.fract() != 0. {
        push(out, path, Rule::BoundWhole, None);
    }
}

/// `given`: set and not null
fn given<'a>(o: &'a Value, key: &str) -> Option<&'a Value> {
    o.get(key).filter(|v| !v.is_null())
}
fn s<'a>(o: &'a Value, key: &str) -> &'a str {
    o.get(key).and_then(Value::as_str).unwrap_or("")
}
fn flag(o: &Value, key: &str) -> bool {
    o.get(key).and_then(Value::as_bool).unwrap_or(false)
}
fn list<'a>(o: &'a Value, key: &str) -> &'a [Value] {
    o.get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn validate_option(option: &Value, path: &str, depth: usize, out: &mut Vec<Problem>) -> usize {
    let mut total = 0;
    let (name, description) = (s(option, "name"), s(option, "description"));
    check_chat_name(&format!("{path}.name"), name, out);
    check_description(&format!("{path}.description"), description, out);
    total += chars(name) + chars(description);
    total += check_localizations(
        &format!("{path}.name_localizations"),
        option.get("name_localizations"),
        check_chat_name,
        out,
    );
    total += check_localizations(
        &format!("{path}.description_localizations"),
        option.get("description_localizations"),
        check_description,
        out,
    );

    let ty = s(option, "type");
    if is_subcommand(ty) {
        if flag(option, "required")
            || [
                "choices",
                "channel_types",
                "min_value",
                "max_value",
                "min_length",
                "max_length",
            ]
            .iter()
            .any(|k| given(option, k).is_some())
            || flag(option, "autocomplete")
        {
            push(out, path, Rule::SubcommandExtras, None);
        }
        let children = list(option, "options");
        if ty == "SubCommandGroup" {
            if depth != 0 {
                push(out, path, Rule::GroupNotTop, None);
            }
            if children.is_empty() {
                push(out, path, Rule::GroupEmpty, None);
            }
            if children.iter().any(|c| s(c, "type") != "SubCommand") {
                push(out, path, Rule::GroupOnlySubcommands, None);
            }
        } else {
            if depth > 1 {
                push(out, path, Rule::SubcommandTooDeep, None);
            }
            if children.iter().any(|c| is_subcommand(s(c, "type"))) {
                push(out, path, Rule::SubcommandNested, None);
            }
        }
        return total + validate_option_list(children, &format!("{path}.options"), depth + 1, out);
    }

    if given(option, "options").is_some() {
        push(
            out,
            format!("{path}.options"),
            Rule::OptionsOnlyForSubcommands,
            None,
        );
    }

    if let Some(choices) = given(option, "choices") {
        let choices_path = format!("{path}.choices");
        let choices = choices.as_array().map(Vec::as_slice).unwrap_or(&[]);
        if !takes_choices(ty) {
            push(out, &choices_path, Rule::ChoicesNotAllowed, None);
        } else {
            if flag(option, "autocomplete") {
                push(out, &choices_path, Rule::ChoicesAndAutocomplete, None);
            }
            if choices.is_empty() || choices.len() > L::CHOICES {
                push(out, &choices_path, Rule::ChoiceCount, Some(L::CHOICES));
            }
            let mut names = HashSet::new();
            for (i, choice) in choices.iter().enumerate() {
                let at = format!("{choices_path}.{i}");
                let cname = s(choice, "name");
                check_choice_name(&format!("{at}.name"), cname, out);
                if !names.insert(cname.to_owned()) {
                    push(out, format!("{at}.name"), Rule::DuplicateChoice, None);
                }
                total += chars(cname);
                total += check_localizations(
                    &format!("{at}.name_localizations"),
                    choice.get("name_localizations"),
                    check_choice_name,
                    out,
                );
                let value = choice.get("value").unwrap_or(&Value::Null);
                if ty == "String" {
                    match value {
                        Value::String(v) => {
                            if chars(v) == 0 || chars(v) > L::CHOICE_VALUE {
                                push(
                                    out,
                                    format!("{at}.value"),
                                    Rule::ChoiceValueLength,
                                    Some(L::CHOICE_VALUE),
                                );
                            }
                        }
                        _ => push(out, format!("{at}.value"), Rule::ChoiceValueType, None),
                    }
                } else {
                    match num(value) {
                        Some(n)
                            if !n.is_nan()
                                && (ty != "Integer" || (n.is_finite() && n.fract() == 0.)) =>
                        {
                            check_bound(&format!("{at}.value"), n, false, out)
                        }
                        _ => push(out, format!("{at}.value"), Rule::ChoiceValueType, None),
                    }
                }
            }
        }
    }

    if flag(option, "autocomplete") && !takes_choices(ty) {
        push(
            out,
            format!("{path}.autocomplete"),
            Rule::AutocompleteNotAllowed,
            None,
        );
    }

    let (min_v, max_v) = (given(option, "min_value"), given(option, "max_value"));
    if min_v.is_some() || max_v.is_some() {
        if !is_numeric(ty) {
            push(out, path, Rule::MinMaxType, None);
        } else {
            let integer = ty == "Integer";
            let lo = min_v.map(|v| num(v).unwrap_or(f64::NAN));
            let hi = max_v.map(|v| num(v).unwrap_or(f64::NAN));
            if let Some(v) = lo {
                check_bound(&format!("{path}.min_value"), v, integer, out);
            }
            if let Some(v) = hi {
                check_bound(&format!("{path}.max_value"), v, integer, out);
            }
            if let (Some(a), Some(b)) = (lo, hi)
                && a > b
            {
                push(out, format!("{path}.min_value"), Rule::MinAboveMax, None);
            }
        }
    }

    let (min_l, max_l) = (given(option, "min_length"), given(option, "max_length"));
    if min_l.is_some() || max_l.is_some() {
        if ty != "String" {
            push(out, path, Rule::LengthType, None);
        } else {
            let min = min_l.map(|v| num(v).unwrap_or(f64::NAN)).unwrap_or(0.);
            let max = max_l
                .map(|v| num(v).unwrap_or(f64::NAN))
                .unwrap_or(L::STRING_LENGTH as f64);
            let whole = |n: f64| n.is_finite() && n.fract() == 0.;
            if !whole(min)
                || !whole(max)
                || min < 0.
                || max == 0.
                || max > L::STRING_LENGTH as f64
                || min > max
            {
                push(
                    out,
                    format!("{path}.max_length"),
                    Rule::LengthRange,
                    Some(L::STRING_LENGTH),
                );
            }
        }
    }

    if let Some(types) = given(option, "channel_types") {
        if ty != "Channel" {
            push(out, path, Rule::ChannelTypesType, None);
        } else {
            let types = types.as_array().map(Vec::as_slice).unwrap_or(&[]);
            let unique: HashSet<String> = types.iter().map(|t| t.to_string()).collect();
            if types.is_empty() || unique.len() != types.len() {
                push(
                    out,
                    format!("{path}.channel_types"),
                    Rule::ChannelTypes,
                    None,
                );
            }
        }
    }
    total
}

fn validate_option_list(
    options: &[Value],
    path: &str,
    depth: usize,
    out: &mut Vec<Problem>,
) -> usize {
    if options.len() > L::OPTIONS {
        push(out, path, Rule::TooManyOptions, Some(L::OPTIONS));
    }
    if options.iter().any(|o| is_subcommand(s(o, "type")))
        && options.iter().any(|o| !is_subcommand(s(o, "type")))
    {
        push(out, path, Rule::MixedSubcommands, None);
    }
    let mut total = 0;
    let mut names = HashSet::new();
    let mut seen_optional = false;
    for (i, option) in options.iter().enumerate() {
        let at = format!("{path}.{i}");
        if !names.insert(s(option, "name").to_owned()) {
            push(out, format!("{at}.name"), Rule::DuplicateOption, None);
        }
        if !is_subcommand(s(option, "type")) {
            let required = flag(option, "required");
            if required && seen_optional {
                push(
                    out,
                    format!("{at}.required"),
                    Rule::RequiredAfterOptional,
                    None,
                );
            }
            seen_optional |= !required;
        }
        total += validate_option(option, &at, depth, out);
    }
    total
}

/// `validateCommand`
pub fn validate_command(command: &Value) -> Vec<Problem> {
    let mut out = vec![];
    let mut total = 0;
    let ty = command
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("ChatInput");
    let description = s(command, "description");
    let name = s(command, "name");
    if ty == "ChatInput" {
        check_chat_name("name", name, &mut out);
        check_description("description", description, &mut out);
        total += check_localizations(
            "name_localizations",
            command.get("name_localizations"),
            check_chat_name,
            &mut out,
        );
        total += check_localizations(
            "description_localizations",
            command.get("description_localizations"),
            check_description,
            &mut out,
        );
        total += validate_option_list(list(command, "options"), "options", 0, &mut out);
    } else {
        check_menu_name("name", name, &mut out);
        total += check_localizations(
            "name_localizations",
            command.get("name_localizations"),
            check_menu_name,
            &mut out,
        );
        if !description.is_empty() || given(command, "description_localizations").is_some() {
            push(&mut out, "description", Rule::MenuNoDescription, None);
        }
        if !list(command, "options").is_empty() {
            push(&mut out, "options", Rule::MenuNoOptions, None);
        }
    }
    total += chars(name) + chars(description);
    if total > L::TOTAL_CHARACTERS {
        push(
            &mut out,
            "",
            Rule::TotalCharacters,
            Some(L::TOTAL_CHARACTERS),
        );
    }
    if command
        .get("default_member_permissions")
        .and_then(Value::as_f64)
        .unwrap_or(0.)
        < 0.
    {
        push(
            &mut out,
            "default_member_permissions",
            Rule::NegativePermissions,
            None,
        );
    }
    out
}

/// `validateCommandSet`: every command, names unique per type, the limits.
pub fn validate_command_set(commands: &[Value]) -> Vec<Problem> {
    let mut out = vec![];
    let mut seen = HashSet::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (index, command) in commands.iter().enumerate() {
        if !is_command_shape(command) {
            push(&mut out, index.to_string(), Rule::BadShape, None);
            continue;
        }
        for p in validate_command(command) {
            out.push(Problem {
                path: format!("{index}.{}", p.path),
                ..p
            });
        }
        let ty = command
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("ChatInput")
            .to_owned();
        let key = format!("{ty}\u{0}{}", s(command, "name"));
        if !seen.insert(key) {
            push(
                &mut out,
                format!("{index}.name"),
                Rule::DuplicateCommand,
                None,
            );
        }
        let n = counts.entry(ty.clone()).or_default();
        *n += 1;
        if *n == limit_of(&ty) + 1 {
            push(
                &mut out,
                index.to_string(),
                Rule::TooManyCommands,
                Some(limit_of(&ty)),
            );
        }
    }
    out
}

// ------------------------------------------------------------- shape

fn optional(v: Option<&Value>, check: impl Fn(&Value) -> bool) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(v) => check(v),
    }
}
fn is_text_map(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|m| m.values().all(Value::is_string))
}
fn is_number(v: &Value) -> bool {
    num(v).is_some()
}

fn is_choice_shape(v: &Value) -> bool {
    v.is_object()
        && v.get("name").is_some_and(Value::is_string)
        && v.get("value")
            .is_some_and(|x| x.is_string() || x.is_number())
        && optional(v.get("name_localizations"), is_text_map)
}

fn is_option_shape(v: &Value) -> bool {
    v.is_object()
        && ["type", "name", "description"]
            .iter()
            .all(|k| v.get(*k).is_some_and(Value::is_string))
        && optional(v.get("name_localizations"), is_text_map)
        && optional(v.get("description_localizations"), is_text_map)
        && optional(v.get("required"), Value::is_boolean)
        && optional(v.get("autocomplete"), Value::is_boolean)
        && ["min_value", "max_value", "min_length", "max_length"]
            .iter()
            .all(|k| optional(v.get(*k), is_number))
        && optional(v.get("choices"), |l| {
            l.as_array().is_some_and(|a| a.iter().all(is_choice_shape))
        })
        && optional(v.get("channel_types"), |l| {
            l.as_array().is_some_and(|a| a.iter().all(Value::is_string))
        })
        && optional(v.get("options"), |l| {
            l.as_array().is_some_and(|a| a.iter().all(is_option_shape))
        })
}

/// `isCommandShape`
pub fn is_command_shape(v: &Value) -> bool {
    v.is_object()
        && v.get("name").is_some_and(Value::is_string)
        && optional(v.get("type"), Value::is_string)
        && optional(v.get("description"), Value::is_string)
        && optional(v.get("name_localizations"), is_text_map)
        && optional(v.get("description_localizations"), is_text_map)
        && optional(v.get("default_member_permissions"), Value::is_number)
        && optional(v.get("nsfw"), Value::is_boolean)
        && optional(v.get("options"), |l| {
            l.as_array().is_some_and(|a| a.iter().all(is_option_shape))
        })
}

pub enum ParseFail {
    NotJson,
    NotList,
    NotCommand,
    BadShape(usize),
}

/// `parseCommandList`
pub fn parse_command_list(source: &str) -> Result<Vec<Value>, ParseFail> {
    let value: Value = serde_json::from_str(source).map_err(|_| ParseFail::NotJson)?;
    let Value::Array(items) = value else {
        return Err(ParseFail::NotList);
    };
    if !items
        .iter()
        .all(|i| i.is_object() && i.get("name").is_some_and(Value::is_string))
    {
        return Err(ParseFail::NotCommand);
    }
    if let Some(i) = items.iter().position(|i| !is_command_shape(i)) {
        return Err(ParseFail::BadShape(i));
    }
    Ok(items)
}

/// `exportCommands`: JSON with two spaces.
pub fn export_commands(commands: &[Value]) -> String {
    serde_json::to_string_pretty(commands).unwrap_or_default()
}

// ------------------------------------------------------------- drafts

static KEYS: AtomicU64 = AtomicU64::new(0);
/// `newKey`
pub fn new_key() -> u64 {
    KEYS.fetch_add(1, Ordering::Relaxed) + 1
}

pub type Localizations = BTreeMap<String, String>;

#[derive(Clone, Debug)]
pub struct ChoiceDraft {
    pub key: u64,
    pub name: String,
    pub value: String,
    pub name_localizations: Localizations,
}

#[derive(Clone, Debug)]
pub struct OptionDraft {
    pub key: u64,
    pub ty: &'static str,
    pub name: String,
    pub description: String,
    pub name_localizations: Localizations,
    pub description_localizations: Localizations,
    pub required: bool,
    pub autocomplete: bool,
    pub choices: Vec<ChoiceDraft>,
    pub min_value: String,
    pub max_value: String,
    pub min_length: String,
    pub max_length: String,
    pub channel_types: Vec<&'static str>,
    pub options: Vec<OptionDraft>,
}

#[derive(Clone, Debug)]
pub struct CommandDraft {
    pub id: Option<String>,
    pub ty: &'static str,
    pub name: String,
    pub description: String,
    pub name_localizations: Localizations,
    pub description_localizations: Localizations,
    pub options: Vec<OptionDraft>,
    pub default_member_permissions: Option<i64>,
    pub nsfw: bool,
}

pub fn command_type(t: &str) -> &'static str {
    match t {
        "User" => "User",
        "Message" => "Message",
        _ => "ChatInput",
    }
}

pub fn option_type(t: &str) -> &'static str {
    OPTION_TYPES
        .iter()
        .copied()
        .find(|x| *x == t)
        .unwrap_or("String")
}

/// `blankCommand`
pub fn blank_command() -> CommandDraft {
    CommandDraft {
        id: None,
        ty: "ChatInput",
        name: String::new(),
        description: String::new(),
        name_localizations: Localizations::new(),
        description_localizations: Localizations::new(),
        options: vec![],
        default_member_permissions: None,
        nsfw: false,
    }
}

/// `blankOption`
pub fn blank_option(ty: &'static str) -> OptionDraft {
    OptionDraft {
        key: new_key(),
        ty,
        name: String::new(),
        description: String::new(),
        name_localizations: Localizations::new(),
        description_localizations: Localizations::new(),
        required: false,
        autocomplete: false,
        choices: vec![],
        min_value: String::new(),
        max_value: String::new(),
        min_length: String::new(),
        max_length: String::new(),
        channel_types: vec![],
        options: vec![],
    }
}

/// `blankChoice`
pub fn blank_choice() -> ChoiceDraft {
    ChoiceDraft {
        key: new_key(),
        name: String::new(),
        value: String::new(),
        name_localizations: Localizations::new(),
    }
}

fn locs(v: Option<&Value>) -> Localizations {
    v.and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// `String(value)` of a JSON number or text
fn text_of(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else {
                n.as_f64().map(|f| f.to_string()).unwrap_or_default()
            }
        }
        _ => String::new(),
    }
}

fn option_draft(o: &Value) -> OptionDraft {
    OptionDraft {
        name: s(o, "name").to_owned(),
        description: s(o, "description").to_owned(),
        name_localizations: locs(o.get("name_localizations")),
        description_localizations: locs(o.get("description_localizations")),
        required: flag(o, "required"),
        autocomplete: flag(o, "autocomplete"),
        choices: list(o, "choices")
            .iter()
            .map(|c| ChoiceDraft {
                key: new_key(),
                name: s(c, "name").to_owned(),
                value: text_of(c.get("value")),
                name_localizations: locs(c.get("name_localizations")),
            })
            .collect(),
        min_value: text_of(given(o, "min_value")),
        max_value: text_of(given(o, "max_value")),
        min_length: text_of(given(o, "min_length")),
        max_length: text_of(given(o, "max_length")),
        channel_types: list(o, "channel_types")
            .iter()
            .filter_map(Value::as_str)
            .filter_map(|t| match t {
                "Text" => Some("Text"),
                "Voice" => Some("Voice"),
                _ => None,
            })
            .collect(),
        options: list(o, "options").iter().map(option_draft).collect(),
        ..blank_option(option_type(s(o, "type")))
    }
}

/// `fromCommand`
pub fn from_command(c: &Value) -> CommandDraft {
    CommandDraft {
        id: c.get("_id").and_then(Value::as_str).map(str::to_owned),
        ty: command_type(c.get("type").and_then(Value::as_str).unwrap_or("ChatInput")),
        name: s(c, "name").to_owned(),
        description: s(c, "description").to_owned(),
        name_localizations: locs(c.get("name_localizations")),
        description_localizations: locs(c.get("description_localizations")),
        options: list(c, "options").iter().map(option_draft).collect(),
        default_member_permissions: c
            .get("default_member_permissions")
            .and_then(Value::as_i64)
            .filter(|v| *v != 0),
        nsfw: flag(c, "nsfw"),
    }
}

/// `filled`: typed localised texts, trimmed; none left is `None`.
fn filled(map: &Localizations) -> Option<Value> {
    let m: Map<String, Value> = map
        .iter()
        .map(|(k, v)| (k.clone(), rust_trim(v).to_owned()))
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| (k, Value::String(v)))
        .collect();
    (!m.is_empty()).then_some(Value::Object(m))
}

/// `number`: empty is not set; anything else is a number (or the NaN mark).
fn number(value: &str) -> Option<Value> {
    let t = rust_trim(value);
    if t.is_empty() {
        return None;
    }
    // `Number("")`-like: JavaScript also reads "0x10" and "Infinity"; the
    // server never takes those anyway
    let parsed = t.parse::<f64>().ok().filter(|f| f.is_finite());
    Some(match parsed {
        Some(f) if f.fract() == 0. && f.abs() <= L::SAFE_INTEGER => json!(f as i64),
        Some(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::String(NAN_MARK.into())),
        None => Value::String(NAN_MARK.into()),
    })
}

fn option_data(d: &OptionDraft) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!(d.ty));
    m.insert("name".into(), json!(rust_trim(&d.name)));
    m.insert("description".into(), json!(rust_trim(&d.description)));
    if let Some(v) = filled(&d.name_localizations) {
        m.insert("name_localizations".into(), v);
    }
    if let Some(v) = filled(&d.description_localizations) {
        m.insert("description_localizations".into(), v);
    }
    if is_subcommand(d.ty) {
        m.insert(
            "options".into(),
            Value::Array(d.options.iter().map(option_data).collect()),
        );
        return Value::Object(m);
    }
    if d.required {
        m.insert("required".into(), json!(true));
    }
    if takes_choices(d.ty) {
        if !d.choices.is_empty() {
            let choices: Vec<Value> = d
                .choices
                .iter()
                .map(|c| {
                    let mut o = Map::new();
                    o.insert("name".into(), json!(rust_trim(&c.name)));
                    let value = if d.ty == "String" {
                        json!(c.value)
                    } else {
                        number(&c.value).unwrap_or(Value::String(NAN_MARK.into()))
                    };
                    o.insert("value".into(), value);
                    if let Some(v) = filled(&c.name_localizations) {
                        o.insert("name_localizations".into(), v);
                    }
                    Value::Object(o)
                })
                .collect();
            m.insert("choices".into(), Value::Array(choices));
        } else if d.autocomplete {
            m.insert("autocomplete".into(), json!(true));
        }
    }
    if is_numeric(d.ty) {
        if let Some(v) = number(&d.min_value) {
            m.insert("min_value".into(), v);
        }
        if let Some(v) = number(&d.max_value) {
            m.insert("max_value".into(), v);
        }
    }
    if d.ty == "String" {
        if let Some(v) = number(&d.min_length) {
            m.insert("min_length".into(), v);
        }
        if let Some(v) = number(&d.max_length) {
            m.insert("max_length".into(), v);
        }
    }
    if d.ty == "Channel" && !d.channel_types.is_empty() {
        m.insert("channel_types".into(), json!(d.channel_types));
    }
    Value::Object(m)
}

/// `toData`: what the API takes for a draft; fields of other types are left out.
pub fn to_data(d: &CommandDraft) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!(d.ty));
    m.insert("name".into(), json!(rust_trim(&d.name)));
    if let Some(v) = filled(&d.name_localizations) {
        m.insert("name_localizations".into(), v);
    }
    if d.ty == "ChatInput" {
        m.insert("description".into(), json!(rust_trim(&d.description)));
        if let Some(v) = filled(&d.description_localizations) {
            m.insert("description_localizations".into(), v);
        }
        if !d.options.is_empty() {
            m.insert(
                "options".into(),
                Value::Array(d.options.iter().map(option_data).collect()),
            );
        }
    }
    if let Some(p) = d.default_member_permissions.filter(|p| *p != 0) {
        m.insert("default_member_permissions".into(), json!(p));
    }
    if d.nsfw {
        m.insert("nsfw".into(), json!(true));
    }
    Value::Object(m)
}

const DATA_FIELDS: [&str; 9] = [
    "type",
    "name",
    "name_localizations",
    "description",
    "description_localizations",
    "options",
    "default_member_permissions",
    "nsfw",
    "version",
];

/// `rawData`: a registered command as the server has it, without the
/// fields the server adds (`_id`, `version`, …).
pub fn raw_data(c: &Value) -> Value {
    let mut m = Map::new();
    for f in &DATA_FIELDS[..8] {
        if let Some(v) = c.get(*f).filter(|v| !v.is_null()) {
            m.insert((*f).to_owned(), v.clone());
        }
    }
    Value::Object(m)
}

/// `signatureOf`: every id with its revision.
pub fn signature_of(commands: &[Value]) -> String {
    let mut parts: Vec<String> = commands
        .iter()
        .map(|c| {
            format!(
                "{}:{}",
                s(c, "_id"),
                c.get("version")
                    .map(|v| v
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string()))
                    .unwrap_or_default()
            )
        })
        .collect();
    parts.sort();
    parts.join(",")
}

/// `hasPermission`
pub fn has_permission(value: Option<i64>, bit: i64) -> bool {
    value.unwrap_or(0) & bit != 0
}

/// `togglePermission`: none left means everyone (`None`).
pub fn toggle_permission(value: Option<i64>, bit: i64) -> Option<i64> {
    let v = value.unwrap_or(0);
    let next = if v & bit != 0 { v - bit } else { v + bit };
    (next != 0).then_some(next)
}

// ------------------------------------------------------- tree access

pub fn find_option<'a>(list: &'a mut [OptionDraft], key: u64) -> Option<&'a mut OptionDraft> {
    for o in list {
        if o.key == key {
            return Some(o);
        }
        if let Some(found) = find_option(&mut o.options, key) {
            return Some(found);
        }
    }
    None
}

pub fn find_choice<'a>(list: &'a mut [OptionDraft], key: u64) -> Option<&'a mut ChoiceDraft> {
    for o in list {
        if let Some(c) = o.choices.iter_mut().find(|c| c.key == key) {
            return Some(c);
        }
        if let Some(found) = find_choice(&mut o.options, key) {
            return Some(found);
        }
    }
    None
}

/// The list an option sits in (`listAt`): the top level for `None`.
pub fn list_of<'a>(
    d: &'a mut CommandDraft,
    parent: Option<u64>,
) -> Option<&'a mut Vec<OptionDraft>> {
    match parent {
        None => Some(&mut d.options),
        Some(k) => find_option(&mut d.options, k).map(|o| &mut o.options),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(is_command_name("hello"));
        assert!(is_command_name("مرحبا"));
        assert!(is_command_name("a-b_1"));
        assert!(!is_command_name("Hello"));
        assert!(!is_command_name("a b"));
        assert!(is_locale("ar") && is_locale("zh-Hans") && !is_locale("AR"));
    }

    #[test]
    fn rules() {
        let c = json!({"type":"ChatInput","name":"","description":""});
        let p = validate_command(&c);
        assert!(
            p.iter()
                .any(|p| p.rule == Rule::NameLength && p.path == "name")
        );
        let mut d = blank_command();
        d.name = "hi".into();
        d.description = "says hi".into();
        let mut o = blank_option("Integer");
        o.name = "n".into();
        o.description = "x".into();
        o.min_value = "abc".into();
        d.options.push(o);
        let p = validate_command_set(&[to_data(&d)]);
        assert_eq!(p.len(), 1, "{p:?}");
        assert_eq!(p[0].rule, Rule::Bound);
        assert_eq!(p[0].path, "0.options.0.min_value");
    }
}
