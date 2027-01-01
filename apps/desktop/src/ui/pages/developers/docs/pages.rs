//! `pageOrder.ts`, `pages.ts`, `links.ts` (in-app part), `markdownTree.ts`,
//! `examples.ts`, `reference.ts`: which pages there are, in what order,
//! their text in a language, and the headings search and anchors use.

use std::sync::Arc;

use zrzur_i18n::t;

use super::bundle;

/// `PAGE_ORDER`
pub const PAGE_ORDER: [(&str, &[&str]); 7] = [
    ("start", &["overview", "getting-started", "applications"]),
    (
        "concepts",
        &[
            "authentication",
            "gateway",
            "events",
            "oauth2",
            "errors",
            "rate-limits",
        ],
    ),
    (
        "interactions",
        &[
            "commands",
            "interactions",
            "components",
            "bots-in-dms",
            "http-interactions",
        ],
    ),
    (
        "resources",
        &[
            "messages",
            "channels",
            "webhooks",
            "servers",
            "users",
            "roles",
            "moderation",
            "files",
            "voice",
            "rich-presence",
        ],
    ),
    ("going-live", &["security", "production"]),
    (
        "tutorials",
        &[
            "tutorial-full-bot",
            "tutorial-sdk-bot",
            "tutorial-hello",
            "tutorial-commands",
            "tutorial-events",
            "tutorial-moderation",
            "tutorial-welcome",
            "tutorial-games",
            "tutorial-multi-server",
            "tutorial-upload",
            "tutorial-voice",
            "tutorial-deploy",
        ],
    ),
    ("reference", &["raw-http", "sdk", "coverage", "changelog"]),
];

pub const DEFAULT_PAGE: &str = "overview";

/// `PAGES`: every page with its group, in order
pub fn pages() -> impl Iterator<Item = (&'static str, &'static str)> {
    PAGE_ORDER
        .iter()
        .flat_map(|(g, ids)| ids.iter().map(move |id| (*id, *g)))
}

pub fn group_of(id: &str) -> Option<&'static str> {
    pages().find(|(p, _)| *p == id).map(|(_, g)| g)
}

/// `titles()`
pub fn title(id: &str) -> String {
    let key = match id {
        "overview" => "Overview",
        "getting-started" => "Start your bot",
        "applications" => "Applications and tokens",
        "authentication" => "Authentication",
        "gateway" => "Gateway",
        "events" => "Event reference",
        "commands" => "Slash commands",
        "interactions" => "Answering interactions",
        "components" => "Buttons, menus and forms",
        "bots-in-dms" => "Bots in direct messages",
        "http-interactions" => "Interactions over HTTP",
        "messages" => "Messages",
        "channels" => "Channels",
        "webhooks" => "Webhooks",
        "servers" => "Servers",
        "users" => "Users and members",
        "roles" => "Roles and permissions",
        "moderation" => "Moderation",
        "files" => "Files",
        "voice" => "Voice",
        "oauth2" => "OAuth2",
        "errors" => "Errors",
        "rate-limits" => "Rate limits",
        "security" => "Keeping tokens safe",
        "production" => "Running in production",
        "tutorial-full-bot" => "Build a complete bot",
        "tutorial-sdk-bot" => "A complete bot with the SDK",
        "tutorial-hello" => "Hello World",
        "tutorial-commands" => "Commands with options",
        "tutorial-events" => "Events",
        "tutorial-moderation" => "Moderation bot",
        "tutorial-welcome" => "Welcome messages",
        "tutorial-games" => "Games with buttons",
        "rich-presence" => "Rich presence for games and apps",
        "tutorial-multi-server" => "One bot, many servers",
        "tutorial-upload" => "File upload",
        "tutorial-voice" => "Voice bot",
        "tutorial-deploy" => "Deployment",
        "raw-http" => "Without a library",
        "sdk" => "SDKs",
        "coverage" => "Status and coverage",
        "changelog" => "API changelog",
        other => return other.to_owned(),
    };
    t(key).into_owned()
}

/// `groups()`: label and icon of a group
pub fn group(id: &str) -> (String, &'static str) {
    let (key, icon) = match id {
        "start" => ("Start here", "rocket-launch"),
        "concepts" => ("Core concepts", "books"),
        "interactions" => ("Commands and interactions", "terminal"),
        "resources" => ("Working with the API", "code"),
        "going-live" => ("Going live", "shield-check"),
        "tutorials" => ("Tutorials", "graduation-cap"),
        _ => ("Reference", "notebook"),
    };
    (t(key).into_owned(), icon)
}

/// `docsLocale`: the two languages with translated pages
pub fn docs_locale(language: &str) -> Option<&'static str> {
    if language.starts_with("ar") {
        Some("ar")
    } else if language.starts_with("de") {
        Some("de")
    } else {
        None
    }
}

/// The app's language, as the web's `i18n().locale`
pub fn language() -> &'static str {
    zrzur_i18n::locale().code()
}

/// Fenced blocks of a page (`FENCE`: a line starting with ``` up to the
/// next line that is exactly ```), as written.
fn fences(english: &str) -> Vec<String> {
    let mut out = vec![];
    let mut open: Option<String> = None;
    for line in english.split('\n') {
        match &mut open {
            None if line.starts_with("```") => open = Some(line.to_owned()),
            None => {}
            Some(block) => {
                block.push('\n');
                block.push_str(line);
                if line == "```" {
                    out.push(open.take().unwrap_or_default());
                }
            }
        }
    }
    out
}

/// `withEnglishCode`: `@@3` stands for the fourth fenced block of the English page
pub fn with_english_code(translated: &str, english: &str) -> String {
    let blocks = fences(english);
    translated
        .split('\n')
        .map(|line| {
            match line
                .strip_prefix("@@")
                .and_then(|n| n.parse::<usize>().ok())
            {
                Some(i) => blocks.get(i).cloned().unwrap_or_default(),
                None => line.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `loadSource`: a page in a language; English when there is no translation
pub fn load_source(id: &str, language: &str) -> Option<Arc<str>> {
    let english = bundle::text(&format!("en/{id}"));
    if let Some(locale) = docs_locale(language)
        && let Some(tr) = bundle::text(&format!("{locale}/{id}"))
    {
        return Some(with_english_code(&tr, english.as_deref().unwrap_or("")).into());
    }
    english
}

/// `examples.ts` `exampleSource`
pub fn example_source(file: &str) -> Option<Arc<str>> {
    bundle::text(&format!("ex/{file}"))
}

/// `reference.ts`: translated reference text of the language; empty for English
pub fn reference(language: &str) -> serde_json::Value {
    bundle::json(&format!("ref/{}", &language[..language.len().min(2)]))
        .map(|v| (*v).clone())
        .unwrap_or(serde_json::Value::Null)
}

// ------------------------------------------------------------ markdownTree

/// `FIXED_ANCHOR`: `## عنوان {#intents}` → ("## عنوان", "intents")
fn fixed_anchor(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim_end();
    let body = trimmed.strip_suffix('}')?;
    let at = body.rfind("{#")?;
    let id = &body[at + 2..];
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return None;
    }
    Some((text[..at].trim_end(), id))
}

/// `slugify`
pub fn slugify(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in text.to_lowercase().chars() {
        if matches!(c, '`' | '\'' | '"') {
            continue;
        }
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c);
        } else {
            dash = true;
        }
    }
    out
}

/// `headingId`: the fixed `{#id}` of a heading, or its slug
pub fn heading_id(text: &str) -> String {
    fixed_anchor(text)
        .map(|(_, id)| id.to_owned())
        .unwrap_or_else(|| slugify(text))
}

/// `headingText`: without its fixed anchor
pub fn heading_text(text: &str) -> String {
    fixed_anchor(text)
        .map(|(t, _)| t.to_owned())
        .unwrap_or_else(|| text.to_owned())
}

/// Parse a page as the web's remark + GFM does
pub fn parse(source: &str) -> markdown::mdast::Node {
    markdown::to_mdast(source, &markdown::ParseOptions::gfm()).unwrap_or(
        markdown::mdast::Node::Root(markdown::mdast::Root {
            children: vec![],
            position: None,
        }),
    )
}

/// `textOf`
pub fn text_of(node: &markdown::mdast::Node) -> String {
    use markdown::mdast::Node;
    match node {
        Node::Text(t) => t.value.clone(),
        Node::InlineCode(c) => c.value.clone(),
        Node::Code(c) => c.value.clone(),
        Node::Html(h) => h.value.clone(),
        other => other
            .children()
            .map(|c| c.iter().map(text_of).collect())
            .unwrap_or_default(),
    }
}

/// `headingsOf`: the second-level headings (text, id)
pub fn headings_of(tree: &markdown::mdast::Node) -> Vec<(String, String)> {
    use markdown::mdast::Node;
    tree.children()
        .map(|c| {
            c.iter()
                .filter_map(|n| match n {
                    Node::Heading(h) if h.depth == 2 => {
                        let text = text_of(n);
                        Some((heading_text(&text), heading_id(&text)))
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `docsLinkFromApp` + the in-app part of `resolveDocsHref`: where a docs
/// link goes. `Page(page, anchor)` inside the portal, `Portal(rest)` for
/// `/developers…` app pages, `Outside(url)` for sites and files.
pub enum Target {
    Page(String, Option<String>),
    Anchor(String),
    Portal(Vec<String>),
    Outside(String),
}

pub fn target(href: &str) -> Target {
    if let Some(anchor) = href.strip_prefix('#') {
        return Target::Anchor(anchor.to_owned());
    }
    if href.starts_with("http://") || href.starts_with("https://") || href.starts_with("mailto:") {
        return Target::Outside(href.to_owned());
    }
    let (path, anchor) = match href.split_once('#') {
        Some((p, a)) => (p, Some(a.to_owned())),
        None => (href, None),
    };
    let path = path.split('?').next().unwrap_or(path);
    // `leavesHere`: files (the Bot API document, the feed) open in the browser
    let file = path
        .rsplit('/')
        .next()
        .is_some_and(|last| last.ends_with(".json") || last.ends_with(".xml"));
    if file {
        return Target::Outside(crate::ui::own_links::web_page(href));
    }
    if let Some(rest) = path.strip_prefix("/developers/docs") {
        let page = rest
            .trim_start_matches('/')
            .split('/')
            .next()
            .unwrap_or("")
            .to_owned();
        return Target::Page(
            if page.is_empty() {
                DEFAULT_PAGE.to_owned()
            } else {
                page
            },
            anchor,
        );
    }
    if let Some(rest) = path.strip_prefix("/developers") {
        return Target::Portal(
            rest.split('/')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
        );
    }
    Target::Outside(crate::ui::own_links::web_page(href))
}
