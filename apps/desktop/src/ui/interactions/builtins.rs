//! (G-049) The app's own slash commands, there in every chat (the web's
//! `builtinCommands.ts`, as in Discord): they change the text of the message
//! before it is sent, nothing else.
//!
//! - `/shrug text`     text ¯\_(ツ)_/¯
//! - `/tableflip text` text (╯°□°)╯︵ ┻━┻
//! - `/unflip text`    text ┬─┬ノ( º _ ºノ)
//! - `/me text`        _text_ (said as an action, in italics)
//! - `/spoiler text`   ||text|| (hidden until clicked)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Builtin {
    pub name: &'static str,
    /// the face it adds, for the faces
    pub face: Option<&'static str>,
    /// what goes after the text: escaped, so arms and underscores are not
    /// read as Markdown
    sent_face: Option<&'static str>,
    /// needs text of its own (a face can be sent alone)
    pub needs_text: bool,
}

pub const BUILTINS: [Builtin; 5] = [
    Builtin {
        name: "shrug",
        face: Some("¯\\_(ツ)_/¯"),
        sent_face: Some("¯\\\\\\_(ツ)\\_/¯"),
        needs_text: false,
    },
    Builtin {
        name: "tableflip",
        face: Some("(╯°□°)╯︵ ┻━┻"),
        sent_face: Some("(╯°□°)╯︵ ┻━┻"),
        needs_text: false,
    },
    Builtin {
        name: "unflip",
        face: Some("┬─┬ノ( º _ ºノ)"),
        sent_face: Some("┬─┬ノ( º \\_ ºノ)"),
        needs_text: false,
    },
    Builtin {
        name: "me",
        face: None,
        sent_face: None,
        needs_text: true,
    },
    Builtin {
        name: "spoiler",
        face: None,
        sent_face: None,
        needs_text: true,
    },
];

impl Builtin {
    /// The message to send for the text after the command.
    pub fn apply(&self, text: &str) -> String {
        match (self.name, self.sent_face) {
            (_, Some(face)) if text.is_empty() => face.to_owned(),
            (_, Some(face)) => format!("{text} {face}"),
            ("me", None) => format!("_{text}_"),
            _ => format!("||{text}||"),
        }
    }

    /// The line under its name in the picker (`builtinText`).
    pub fn description(&self) -> String {
        match (self.name, self.face) {
            ("me", _) => {
                zrzur_i18n::t("Sends your message in italics, as something you do.").into_owned()
            }
            ("spoiler", _) => {
                zrzur_i18n::t("Hides your message until someone clicks it.").into_owned()
            }
            // the face isolated left to right (LRI … PDI)
            (_, face) => zrzur_i18n::t_args(
                "Adds {face} to your message.",
                &[(
                    "face",
                    crate::ui::arg(format!("\u{2066}{}\u{2069}", face.unwrap_or_default())),
                )],
            ),
        }
    }

    /// The picker's mark (`smiley`, `pencil-simple`, `eye-slash`).
    pub fn icon(&self) -> &'static str {
        match self.name {
            "me" => "pencil-simple",
            "spoiler" => "eye-slash",
            _ => "smiley",
        }
    }
}

/// `builtinMatches`: the commands whose name starts with what is typed.
pub fn matches(query: &str) -> Vec<Builtin> {
    let q = query.to_lowercase();
    BUILTINS
        .iter()
        .copied()
        .filter(|b| b.name.starts_with(&q))
        .collect()
}

/// `builtinCommand`: the command a draft starts with (`/shrug`, `/me waves`).
pub fn command(draft: &str) -> Option<Builtin> {
    let rest = draft.strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = &rest[..end];
    BUILTINS.iter().copied().find(|b| b.name == name)
}

/// `applyBuiltin`: what a draft becomes when sent; `Some("")` when a command
/// that needs text has none (nothing is sent), `None` when it is not one of
/// these (sent as it is).
pub fn apply(draft: &str) -> Option<String> {
    let command = command(draft)?;
    let text = draft[command.name.len() + 1..].trim();
    if command.needs_text && text.is_empty() {
        return Some(String::new());
    }
    Some(command.apply(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_web_texts() {
        assert_eq!(apply("/shrug").as_deref(), Some("¯\\\\\\_(ツ)\\_/¯"));
        assert_eq!(apply("/shrug ok").as_deref(), Some("ok ¯\\\\\\_(ツ)\\_/¯"));
        assert_eq!(
            apply("/tableflip  now ").as_deref(),
            Some("now (╯°□°)╯︵ ┻━┻")
        );
        assert_eq!(apply("/unflip").as_deref(), Some("┬─┬ノ( º \\_ ºノ)"));
        assert_eq!(apply("/me waves").as_deref(), Some("_waves_"));
        assert_eq!(apply("/spoiler the end").as_deref(), Some("||the end||"));
        assert_eq!(apply("/me").as_deref(), Some(""));
        assert_eq!(apply("/spoiler   ").as_deref(), Some(""));
        assert_eq!(apply("/shrugs"), None);
        assert_eq!(apply("hello /me"), None);
        assert_eq!(apply("/play x"), None);
    }

    #[test]
    fn matching_by_start() {
        let names = |q: &str| matches(q).into_iter().map(|b| b.name).collect::<Vec<_>>();
        assert_eq!(names(""), ["shrug", "tableflip", "unflip", "me", "spoiler"]);
        assert_eq!(names("s"), ["shrug", "spoiler"]);
        assert_eq!(names("TA"), ["tableflip"]);
        assert!(names("x").is_empty());
    }
}
