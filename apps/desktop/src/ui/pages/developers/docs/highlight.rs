//! `CodeBlock.tsx`'s colours: the web runs highlight.js (lowlight, common
//! languages) and colours each token kind with one theme colour. This is a
//! small tokenizer for the languages the docs use (JavaScript/TypeScript,
//! JSON, bash/PowerShell, Python, INI, HTTP) that finds the same kinds.

use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    /// keyword, built_in, literal, meta → `--z-accent-text`
    Keyword,
    /// string, regexp, attr → `--z-status-success`
    String,
    /// number, symbol, bullet → `--z-status-warning`
    Number,
    /// title, name, variable, params → `--z-link`
    Title,
    /// comment, quote → `--z-fg-muted`, italic
    Comment,
}

/// `ALIASES` and the languages lowlight knows; None: plain text
fn language(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "js" | "mjs" | "javascript" | "jsx" => "js",
        "ts" | "typescript" | "tsx" => "js",
        "json" => "json",
        "sh" | "shell" | "bash" | "zsh" => "bash",
        "powershell" | "ps1" => "powershell",
        "python" | "py" => "python",
        "ini" | "toml" | "env" => "ini",
        "http" => "http",
        _ => return None,
    })
}

const JS_KEYWORDS: &[&str] = &[
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "interface",
    "let",
    "new",
    "of",
    "return",
    "static",
    "switch",
    "throw",
    "try",
    "type",
    "typeof",
    "var",
    "void",
    "while",
    "with",
    "yield",
    "enum",
    "implements",
    "private",
    "public",
    "readonly",
];
const JS_BUILTINS: &[&str] = &[
    "console",
    "process",
    "JSON",
    "Math",
    "Object",
    "Array",
    "Promise",
    "Error",
    "Date",
    "Number",
    "String",
    "Boolean",
    "Map",
    "Set",
    "fetch",
    "setTimeout",
    "setInterval",
    "clearTimeout",
    "clearInterval",
    "require",
    "module",
    "globalThis",
    "Buffer",
    "URL",
    "WebSocket",
    "this",
    "super",
    "Symbol",
    "BigInt",
    "FormData",
    "Blob",
    "crypto",
];
const LITERALS: &[&str] = &[
    "true",
    "false",
    "null",
    "undefined",
    "NaN",
    "Infinity",
    "None",
    "True",
    "False",
];
const PY_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "finally", "for", "from", "global", "if", "import", "in", "is", "lambda",
    "nonlocal", "not", "or", "pass", "raise", "return", "try", "while", "with", "yield", "print",
];
const BASH_KEYWORDS: &[&str] = &[
    "if", "then", "else", "elif", "fi", "for", "while", "in", "do", "done", "case", "esac",
    "function", "return",
];
const BASH_BUILTINS: &[&str] = &[
    "echo", "cd", "export", "set", "unset", "source", "exit", "read", "printf", "test", "eval",
    "exec", "alias",
];

pub fn highlight(lang: Option<&str>, code: &str) -> Vec<(Range<usize>, Tok)> {
    let Some(lang) = lang.and_then(language) else {
        return vec![];
    };
    let b = code.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    let hash_comments = matches!(lang, "bash" | "powershell" | "python" | "ini");
    let slash_comments = lang == "js";
    let mut line_start = true;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            line_start = true;
            i += 1;
            continue;
        }
        let start = i;
        // comments
        if (hash_comments && c == b'#') || (lang == "ini" && c == b';' && line_start) {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            out.push((start..i, Tok::Comment));
            continue;
        }
        if slash_comments && c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            out.push((start..i, Tok::Comment));
            continue;
        }
        if slash_comments && c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(b.len());
            out.push((start..i, Tok::Comment));
            continue;
        }
        if lang == "ini" && line_start && c == b'[' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            out.push((start..i, Tok::Title));
            continue;
        }
        if lang == "http" && line_start {
            // the request line and header names
            let end = code[i..].find('\n').map(|n| i + n).unwrap_or(b.len());
            let line = &code[i..end];
            match (line.find(':'), line.find(' ')) {
                (Some(colon), Some(sp)) if colon < sp => out.push((i..i + colon, Tok::Keyword)),
                (Some(colon), None) => out.push((i..i + colon, Tok::Keyword)),
                (_, Some(sp)) if !line.starts_with(['{', '[', ' ']) => {
                    out.push((i..i + sp, Tok::Keyword))
                }
                _ => {}
            }
            i = end;
            line_start = false;
            continue;
        }
        line_start = false;
        // strings
        if c == b'"' || c == b'\'' || (c == b'`' && lang == "js") {
            i += 1;
            while i < b.len() && b[i] != c {
                if b[i] == b'\\' {
                    i += 1;
                }
                if c != b'`' && b.get(i) == Some(&b'\n') {
                    break;
                }
                i += 1;
            }
            i = (i + 1).min(b.len());
            // a JSON key (`attr`) has the colour of a string
            out.push((start..i, Tok::String));
            continue;
        }
        // variables in shells
        if (lang == "bash" || lang == "powershell") && c == b'$' {
            i += 1;
            if b.get(i) == Some(&b'{') {
                while i < b.len() && b[i] != b'}' {
                    i += 1;
                }
                i = (i + 1).min(b.len());
            } else {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b':')
                {
                    i += 1;
                }
            }
            out.push((start..i, Tok::Title));
            continue;
        }
        // numbers
        if c.is_ascii_digit()
            && (start == 0
                || !(b[start - 1].is_ascii_alphanumeric()
                    || b[start - 1] == b'_'
                    || b[start - 1] == b'-' && lang == "bash"))
        {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.' || b[i] == b'_') {
                i += 1;
            }
            out.push((start..i, Tok::Number));
            continue;
        }
        // words
        if c.is_ascii_alphabetic()
            || c == b'_'
            || (c == b'-'
                && lang == "powershell"
                && b.get(i + 1).is_some_and(u8::is_ascii_alphabetic))
        {
            i += 1;
            while i < b.len()
                && (b[i].is_ascii_alphanumeric()
                    || b[i] == b'_'
                    || (lang == "powershell" && b[i] == b'-'))
            {
                i += 1;
            }
            let word = &code[start..i];
            let kind = match lang {
                "js" if JS_KEYWORDS.contains(&word)
                    || JS_BUILTINS.contains(&word)
                    || LITERALS.contains(&word) =>
                {
                    Some(Tok::Keyword)
                }
                "js" if b.get(i) == Some(&b'(') => Some(Tok::Title),
                "json" if LITERALS.contains(&word) => Some(Tok::Keyword),
                "python" if PY_KEYWORDS.contains(&word) || LITERALS.contains(&word) => {
                    Some(Tok::Keyword)
                }
                "python" if b.get(i) == Some(&b'(') => Some(Tok::Title),
                "bash" if BASH_KEYWORDS.contains(&word) || BASH_BUILTINS.contains(&word) => {
                    Some(Tok::Keyword)
                }
                "powershell" if word.starts_with('-') => Some(Tok::Keyword),
                "powershell"
                    if word.contains('-')
                        && word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) =>
                {
                    Some(Tok::Keyword)
                }
                "ini" if LITERALS.contains(&word) => Some(Tok::Keyword),
                _ => None,
            };
            if let Some(k) = kind {
                out.push((start..i, k));
            }
            continue;
        }
        // advance one character (keep char boundaries)
        i += code[i..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    out
}
