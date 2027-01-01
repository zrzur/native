//! (lane dlgmsg) small dialogs from `components/modal/modals`, and the
//! development dispatcher for every dialog of this lane.
//!
//! | web (`components/modal/modals/…`)             | here                                   |
//! |-----------------------------------------------|----------------------------------------|
//! | `LinkWarning.tsx` (in `ui/link_open.rs`)      | [`open_link_warning`], [`open_link`]   |
//! | `ownLink.ts` (invite links)                   | [`own_invite_code`]                    |
//! | `EmojiPreview.tsx`                            | [`open_emoji_preview`]                 |
//! | `Changelog.tsx`, `changelogFeed.ts`           | [`open_changelog`], [`Changelog`]      |
//! | `Error2.tsx`                                  | [`open_error2`]                        |
//! | `PolicyChange.tsx`                            | [`open_policy_change`]                 |
//! | `StartCall.tsx`                               | [`open_start_call`]                    |

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::{Icon, WindowExt as _, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use url::Url;
use zrzur_i18n::t;

use super::frame::{self, Action, Frame, Size};
use super::kit;
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::settings::parts;

/// A callback after a dialog did its work.
pub type OnDone = Rc<dyn Fn(&mut Window, &mut App)>;

/// `modal <name> [args]` for the dialogs of lane dlgmsg (moderation,
/// message, poll, events, bots, community, schedule, misc). `.` as an
/// argument is the channel on screen, `@` the server on screen. Returns
/// whether the name was one of them.
pub fn dev_modal(
    name: &str,
    rest: &str,
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let (channel, server) = {
        let s = state.read(cx);
        (
            s.current_channel().unwrap_or_default(),
            s.current_server().unwrap_or_default().to_owned(),
        )
    };
    let args: Vec<String> = rest
        .split_whitespace()
        .map(|a| match a {
            "." => channel.clone(),
            "@" => server.clone(),
            other => other.to_owned(),
        })
        .collect();
    super::moderation::dev_modal(name, &args, window, cx, state)
        || super::message::dev_modal(name, &args, window, cx, state)
        || super::poll::dev_modal(name, &args, window, cx, state)
        || super::events::dev_modal(name, &args, window, cx, state)
        || super::bots::dev_modal(name, &args, window, cx, state)
        || super::community::dev_modal(name, &args, window, cx, state)
        || super::schedule::dev_modal(name, &args, window, cx, state)
        || own_dev_modal(name, &args, window, cx, state)
}

/// `modal link-warning <url> [shown text…]`, `modal open-link <url>`,
/// `modal emoji-preview <id>`, `modal changelog [yyyy-mm-dd markdown…]`,
/// `modal error2 <text…>`, `modal policy-change [url description…]`,
/// `modal start-call <channel> [video]`.
fn own_dev_modal(
    name: &str,
    args: &[String],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let first = args.first().cloned().unwrap_or_default();
    let rest = args.get(1..).map(|a| a.join(" ")).filter(|s| !s.is_empty());
    match name {
        "link-warning" => {
            if let Ok(url) = Url::parse(&first) {
                let display = rest.unwrap_or_else(|| url.to_string());
                open_link_warning(window, cx, url, &display);
            }
        }
        "open-link" => open_link(window, cx, state, &first, None),
        "emoji-preview" => {
            let name = state
                .read(cx)
                .store
                .emojis
                .get(&first)
                .map(|e| e.name.clone())
                .unwrap_or_else(|| first.clone());
            open_emoji_preview(window, cx, state, &first, &name);
        }
        "changelog" => {
            let published = chrono::NaiveDate::parse_from_str(&first, "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(12, 0, 0))
                .map(|d| d.and_utc().timestamp_millis())
                .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
            let markdown = rest.unwrap_or_default().replace("\\n", "\n");
            open_changelog(
                window,
                cx,
                state,
                Changelog {
                    published_at: published,
                    markdown,
                },
            );
        }
        "error2" => {
            open_error2(window, cx, None, args.join(" "));
        }
        "policy-change" => {
            let changes = match rest {
                Some(description) => vec![PolicyItem {
                    description,
                    url: first,
                    effective_ms: chrono::Utc::now().timestamp_millis() + 7 * 86_400_000,
                    translations: HashMap::new(),
                }],
                None => vec![],
            };
            open_policy_change(window, cx, state, changes);
        }
        "start-call" => {
            let video = args.get(1).is_some_and(|a| a == "video");
            let s = state.clone();
            let ch = first.clone();
            open_start_call(
                window,
                cx,
                state,
                &first,
                video,
                Rc::new(move |_, cx| {
                    if video {
                        crate::voice::join_with_video(&s, &ch, cx)
                    } else {
                        crate::voice::join(&s, &ch, cx)
                    }
                }),
            );
        }
        _ => return false,
    }
    true
}

fn body_text(s: impl Into<SharedString>) -> gpui::Div {
    div().child(crate::ui::dir_text::says(s.into()))
}

// =============================================================== links
//
// `LinkWarning.tsx`, `openableUrl.ts`, `isOwnDomain` and the trusted
// origins are ported in `ui/link_open.rs` on `zrzur_logic::common::
// link_safety` (the chat lane's); these two are the dialog lane's doors to
// it, plus our invite links, which open in the app (`parseOwnLink`).

fn plain_host(host: &str) -> String {
    host.to_ascii_lowercase()
        .trim_end_matches('.')
        .trim_start_matches("www.")
        .to_owned()
}

fn hosts_of(origins: &[String]) -> Vec<String> {
    origins
        .iter()
        .filter_map(|o| Url::parse(o).ok())
        .filter_map(|u| u.host_str().map(plain_host))
        .collect()
}

/// An invite of ours (`parseOwnLink`'s invite forms): the short origin
/// (zrzur.cc or the invite origin) `/{code}`, or `/invite/{code}` on an
/// app origin. Lookalike hosts stay normal links.
pub fn own_invite_code(url: &Url) -> Option<String> {
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = plain_host(url.host_str()?);
    let short_hosts = hosts_of(&["https://zrzur.cc".to_owned(), super::invite_origin()]);
    let app_hosts = hosts_of(&[
        "https://app.zrzur.com".to_owned(),
        "https://beta.zrzur.com".to_owned(),
        super::app_origin(),
    ]);
    let segments: Vec<&str> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    let trailing = url.path().ends_with('/') && url.path() != "/";
    if short_hosts.contains(&host) && segments.len() == 1 && !trailing {
        return super::parse_invite_code(segments[0]);
    }
    if app_hosts.contains(&host) && segments.len() == 2 && segments[0] == "invite" {
        return super::parse_invite_code(segments[1]);
    }
    None
}

/// The web's `openLink`: our invite links open the invite in the app,
/// everything else goes through `link_open::open_user_link` (own pages and
/// trusted sites at once, any other site after the warning). `display` is
/// the text that was clicked (the address itself when none).
pub fn open_link(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    href: &str,
    display: Option<String>,
) {
    let href = href.trim();
    if let Some(code) = Url::parse(href).ok().as_ref().and_then(own_invite_code) {
        super::invite_preview(window, cx, state, &code);
        return;
    }
    let display = display
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| href.to_owned());
    crate::ui::link_open::open_user_link(href, &display, window, cx);
}

/// "External links can be dangerous!" for `url`, shown as `display`.
pub fn open_link_warning(window: &mut Window, cx: &mut App, url: Url, display: &str) {
    crate::ui::link_open::open_link_warning(url, display, window, cx);
}

// ======================================================== emoji preview

/// `:name:` and the emoji picture.
pub fn open_emoji_preview(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    id: &str,
    name: &str,
) -> Entity<EmojiPreview> {
    let files = state.read(cx).config.as_ref().and_then(|c| c.files_url());
    let url = files.map(|base| format!("{}/emojis/{}", base.trim_end_matches('/'), id));
    let view = cx.new(|_| EmojiPreview {
        name: name.to_owned(),
        url,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    view
}

pub struct EmojiPreview {
    name: String,
    url: Option<String>,
}

impl Render for EmojiPreview {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // `<Avatar shape="rounded-square">` without a size: the body's width
        let mut f = Frame::new("emoji-preview").title(format!(":{}:", self.name));
        if let Some(url) = self.url.clone() {
            f = f.child(
                img(SharedString::from(url))
                    .w_full()
                    .h(px(400.))
                    .rounded(px(10.))
                    .object_fit(gpui::ObjectFit::Contain),
            );
        }
        f.action(Action::close())
    }
}

// ============================================================ changelog

/// `ChangelogResponse`: what the window needs. The web's changelog service
/// does not exist yet (`CHANGELOG_ENDPOINT` is empty), so
/// [`fetch_latest_changelog`] answers nothing, as the web's does; "What's
/// new" reads the blog's feed instead ([`open_whats_new`]).
#[derive(Clone, Debug)]
pub struct Changelog {
    pub published_at: i64,
    pub markdown: String,
}

/// `fetchLatestChangelog`: off (no endpoint yet).
pub fn fetch_latest_changelog() -> Option<Changelog> {
    None
}

/// The blog's languages besides English (`zrzur.com/<lang>/blog`), as the
/// web's `whatsNew.ts`
const BLOG_LANGUAGES: [&str; 6] = ["ar", "de", "fr", "es", "ru", "zh"];
/// Posts shown in the window
const WHATS_NEW_POSTS: usize = 3;

/// `whatsNewUrl`: the blog in the app's language when the website has it,
/// otherwise in English
pub fn whats_new_url(lang: &str) -> String {
    let code = lang.to_ascii_lowercase();
    let base = code.split(['-', '_']).next().unwrap_or_default();
    let prefix = if BLOG_LANGUAGES.contains(&base) {
        format!("/{base}")
    } else {
        String::new()
    };
    format!("https://zrzur.com{prefix}/blog")
}

/// Text from the feed as plain Markdown text (no links, emphasis or code
/// of its own)
fn plain(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('[', "(")
        .replace(']', ")")
        .chars()
        .filter(|c| !matches!(c, '*' | '_' | '`' | '~' | '|' | '<' | '>' | '#'))
        .collect()
}

/// The blog's RSS feed as the window's entry: the newest posts (title as a
/// link to the post, the summary), dated by the newest. Only posts on
/// zrzur.com are taken.
pub fn changelog_from_feed(xml: &str, blog: &str) -> Option<Changelog> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let mut published_at = None;
    let mut markdown = String::new();
    let items = doc.descendants().filter(|n| n.has_tag_name("item"));
    for item in items.take(WHATS_NEW_POSTS) {
        let field = |name: &str| {
            item.children()
                .find(|c| c.has_tag_name(name))
                .and_then(|c| c.text())
                .map(str::trim)
        };
        let (Some(title), Some(link)) = (field("title"), field("link")) else {
            continue;
        };
        if !link.starts_with("https://zrzur.com/") || link.contains([' ', '(', ')']) {
            continue;
        }
        if published_at.is_none() {
            published_at = field("pubDate")
                .and_then(|d| chrono::DateTime::parse_from_rfc2822(d).ok())
                .map(|d| d.timestamp_millis());
        }
        markdown.push_str(&format!("### [{}]({link})\n", plain(title)));
        if let Some(text) = field("description").filter(|d| !d.is_empty()) {
            markdown.push_str(&plain(text));
            markdown.push('\n');
        }
        markdown.push('\n');
    }
    if markdown.is_empty() {
        return None;
    }
    markdown.push_str(&format!("[{}]({blog})", plain(&t("More on the blog"))));
    Some(Changelog {
        published_at: published_at.unwrap_or_else(|| chrono::Utc::now().timestamp_millis()),
        markdown,
    })
}

/// Settings > "What's New": the blog's newest posts in a window of the
/// app (the web opens the blog in a tab of the same browser); the blog in
/// the browser only when the feed cannot be read.
pub fn open_whats_new(window: &mut Window, cx: &mut App, state: &Entity<AppState>) {
    let blog = whats_new_url(zrzur_i18n::locale().code());
    let feed = format!("{blog}/feed.xml");
    let state = state.clone();
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let got = crate::runtime::run(async move {
            zrzur_core::net_policy::get_capped(&feed, 1_000_000).await
        })
        .await;
        let changelog = match got {
            Ok(Ok(bytes)) => String::from_utf8(bytes)
                .ok()
                .and_then(|xml| changelog_from_feed(&xml, &blog)),
            _ => None,
        };
        let _ = handle.update(cx, |_, window, cx| match changelog {
            Some(changelog) => {
                open_changelog(window, cx, &state, changelog);
            }
            None => cx.open_url(&blog),
        });
    })
    .detach();
}

/// "What's new": the date, then the entry's Markdown.
pub fn open_changelog(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    changelog: Changelog,
) -> Entity<ChangelogView> {
    let view = cx.new(|_| ChangelogView {
        state: state.clone(),
        changelog,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    view
}

pub struct ChangelogView {
    state: Entity<AppState>,
    changelog: Changelog,
}

impl Render for ChangelogView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let doc = zrzur_markdown::parse(&self.changelog.markdown);
        let ctx = crate::ui::markdown::Ctx {
            store: &s.store,
            server: None,
            p: &p,
            key: "changelog",
        };
        let at =
            chrono::TimeZone::timestamp_millis_opt(&chrono::Local, self.changelog.published_at)
                .single();
        let date = at
            .map(|d| {
                crate::ui::dir_text::line(
                    d.format_localized(
                        &crate::ui::time::intl_pattern("%e %B %Y"),
                        super::events::chrono_locale(),
                    )
                    .to_string()
                    .trim(),
                )
                .to_string()
            })
            .unwrap_or_default();
        Frame::new("changelog")
            .title(t("What's new").into_owned())
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        div()
                            .mb(px(8.))
                            .text_size(px(14.))
                            .text_color(p.fg_secondary)
                            .child(date),
                    )
                    .child(div().child(crate::ui::markdown::render(&ctx, &doc))),
            )
            .action(Action::close())
    }
}

// =============================================================== error2

/// "An error occurred." (or the error's own name as the title), its words,
/// and OK.
pub fn open_error2(
    window: &mut Window,
    cx: &mut App,
    title: Option<String>,
    text: String,
) -> Entity<Error2> {
    let view = cx.new(|_| Error2 { title, text });
    frame::open(window, cx, Size::Md, false, view.clone());
    view
}

/// [`open_error2`] for an API error.
pub fn open_api_error(
    window: &mut Window,
    cx: &mut App,
    error: &zrzur_core::ApiError,
) -> Entity<Error2> {
    open_error2(window, cx, None, super::error_message(error))
}

pub struct Error2 {
    title: Option<String>,
    text: String,
}

impl Render for Error2 {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Frame::new("error2")
            .title(
                self.title
                    .clone()
                    .unwrap_or_else(|| t("An error occurred.").into_owned()),
            )
            .description(self.text.clone())
            .action(
                Action::new(t("OK").into_owned()).on_click(|window, cx| window.close_dialog(cx)),
            )
    }
}

// ======================================================== policy change

/// One policy change (`PolicyChange` of the Ready event).
#[derive(Clone, Debug)]
pub struct PolicyItem {
    pub description: String,
    pub url: String,
    pub effective_ms: i64,
    pub translations: HashMap<String, String>,
}

impl PolicyItem {
    /// From the server's JSON (`{ description, url, effective_time, translations }`).
    pub fn from_value(v: &Value) -> Option<Self> {
        let effective = v.get("effective_time").and_then(|x| x.as_str())?;
        Some(Self {
            description: v
                .get("description")
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_owned(),
            url: v
                .get("url")
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_owned(),
            effective_ms: chrono::DateTime::parse_from_rfc3339(effective)
                .ok()?
                .timestamp_millis(),
            translations: v
                .get("translations")
                .and_then(|x| serde_json::from_value::<HashMap<String, String>>(x.clone()).ok())
                .unwrap_or_default(),
        })
    }

    /// The change in the reader's language, else the default text.
    fn message(&self) -> String {
        let short: String = zrzur_i18n::locale().code().chars().take(2).collect();
        self.translations
            .get(&short)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| self.description.clone())
    }
}

/// Shown once per run (`shownForSession`).
#[derive(Default)]
struct PolicyShown(bool);
impl gpui::Global for PolicyShown {}

/// "Review policy changes": each opens its page; "Acknowledge" once read.
/// Shown once per run, as on the web.
pub fn open_policy_change(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    changes: Vec<PolicyItem>,
) -> Option<Entity<PolicyChange>> {
    let shown = cx.default_global::<PolicyShown>();
    if shown.0 {
        return None;
    }
    shown.0 = true;
    let view = cx.new(|_| PolicyChange {
        state: state.clone(),
        changes,
        confirm: false,
        busy: false,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, PolicyChange::dev);
    Some(view)
}

pub struct PolicyChange {
    state: Entity<AppState>,
    changes: Vec<PolicyItem>,
    confirm: bool,
    busy: bool,
}

impl PolicyChange {
    /// `check`, `ok`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "check" => self.confirm = !self.confirm,
            "ok" => self.acknowledge(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn acknowledge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.confirm || self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            |api| async move { api.acknowledge_policy().await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }
}

/// "Effective <0/> (<1/>)" with the date and how far off it is.
fn effective_line(ms: i64) -> String {
    let iso = chrono::TimeZone::timestamp_millis_opt(&chrono::Local, ms)
        .single()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_default();
    let relative = crate::ui::time::relative(ms / 1000);
    let mut slot = 0;
    let mut out = String::new();
    for n in zrzur_i18n::parse_rich(&t("Effective <0/> (<1/>)")) {
        match n {
            zrzur_i18n::RichNode::Text(t) => out.push_str(&t),
            zrzur_i18n::RichNode::Element { .. } => {
                out.push_str(if slot == 0 { &iso } else { &relative });
                slot += 1;
            }
        }
    }
    out
}

impl Render for PolicyChange {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity().downgrade();
        let hover = frame::float_hover();
        let mut list = v_flex().w_full().gap(px(4.)).my(px(8.));
        for (i, change) in self.changes.iter().enumerate() {
            let url = change.url.clone();
            let lower = url.to_ascii_lowercase();
            // the URL comes from the server: never open javascript: etc.
            let openable = lower.starts_with("https://") || lower.starts_with("http://");
            list = list.child(
                parts::hrow()
                    .id(("policy-change", i))
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(move |d| d.bg(hover))
                    .when(openable, |d| d.on_click(move |_, _, cx| cx.open_url(&url)))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .child(change.message()),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_secondary)
                                    .child(effective_line(change.effective_ms)),
                            ),
                    )
                    .child(
                        Icon::new(L::ExternalLink)
                            .size(px(20.))
                            .text_color(p.fg_muted),
                    ),
            );
        }
        let w = me.clone();
        let check = kit::checkbox(
            "policy-confirm",
            self.confirm,
            false,
            t("I've read and reviewed the changes.").into_owned(),
            cx,
            move |on, _, cx| {
                let _ = w.update(cx, |v, cx| {
                    v.confirm = on;
                    cx.notify();
                });
            },
        );
        let w = me.clone();
        Frame::new("policy-change")
            .title(t("Review policy changes").into_owned())
            .disabled(self.busy)
            .description(
                t("Click on the items below to learn more about different changes!").into_owned(),
            )
            .child(list)
            .child(check)
            .action(Action::cancel())
            .action(
                Action::new(t("Acknowledge").into_owned())
                    .disabled(!self.confirm)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = w.update(cx, |v, cx| v.acknowledge(window, cx));
                    }),
            )
    }
}

// =========================================================== start call

/// The conversation's name (`conversationName`): the other person of a DM,
/// else the channel's own name.
fn conversation_name(state: &AppState, channel: &str) -> String {
    let Some(c) = state.store.channels.get(channel) else {
        return String::new();
    };
    if let Some(u) = state.store.dm_partner(c) {
        return crate::ui::people::name_in(&state.store, &u.id, None);
    }
    serde_json::to_value(c)
        .ok()
        .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(str::to_owned))
        .unwrap_or_default()
}

/// Asked before a call in a DM or group rings anyone. `on_start` starts it.
pub fn open_start_call(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    video: bool,
    on_start: OnDone,
) -> Entity<StartCall> {
    let name = conversation_name(state.read(cx), channel);
    let view = cx.new(|_| StartCall {
        name,
        video,
        on_start,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, StartCall::dev);
    view
}

pub struct StartCall {
    name: String,
    video: bool,
    on_start: OnDone,
}

impl StartCall {
    /// `ok`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            (self.on_start.clone())(window, cx);
            window.close_dialog(cx);
        }
    }
}

impl Render for StartCall {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(
            crate::ui::stream_privacy::Private::Conversations,
            window,
        );
        let start = self.on_start.clone();
        let label = if self.video {
            t("Start a video call")
        } else {
            t("Start a call")
        };
        Frame::new("start-call")
            .title(self.name.clone())
            .description(t("No one is here yet. Start the call and others can join.").into_owned())
            .action(Action::cancel())
            .action(
                Action::new(label.into_owned())
                    .variant(frame::ActionVariant::Primary)
                    .on_click(move |window, cx| {
                        start(window, cx);
                        window.close_dialog(cx);
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invites() {
        assert_eq!(
            own_invite_code(&Url::parse("https://zrzur.cc/abc123").unwrap()).as_deref(),
            Some("abc123")
        );
        assert_eq!(
            own_invite_code(&Url::parse("https://app.zrzur.com/invite/abc123").unwrap()).as_deref(),
            Some("abc123")
        );
        assert_eq!(
            own_invite_code(&Url::parse("https://zrzur.cc.evil.com/abc123").unwrap()),
            None
        );
        assert_eq!(
            own_invite_code(&Url::parse("https://example.com/invite/abc").unwrap()),
            None
        );
    }
}

#[cfg(test)]
mod whats_new_tests {
    use super::*;

    #[test]
    fn blog_in_the_app_language() {
        assert_eq!(whats_new_url("ar"), "https://zrzur.com/ar/blog");
        assert_eq!(whats_new_url("zh-Hans"), "https://zrzur.com/zh/blog");
        assert_eq!(whats_new_url("en"), "https://zrzur.com/blog");
        assert_eq!(whats_new_url("pt-BR"), "https://zrzur.com/blog");
    }

    #[test]
    fn feed_to_entry() {
        let xml = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>Blog</title>
<item><title>Zrzur 26.3.3: everything [new]</title><link>https://zrzur.com/blog/zrzur-26-3-3</link>
<pubDate>Sun, 29 Nov 2026 12:00:00 GMT</pubDate><description>Profiles *coloured* by their banner.</description></item>
<item><title>Elsewhere</title><link>https://example.com/x</link></item>
<item><title>Why</title><link>https://zrzur.com/blog/why</link></item>
</channel></rss>"#;
        let c = changelog_from_feed(xml, "https://zrzur.com/blog").unwrap();
        assert_eq!(c.published_at, 1_795_953_600_000);
        assert!(c.markdown.starts_with("### [Zrzur 26.3.3: everything (new)](https://zrzur.com/blog/zrzur-26-3-3)\nProfiles coloured by their banner.\n"));
        assert!(c.markdown.contains("### [Why](https://zrzur.com/blog/why)"));
        assert!(!c.markdown.contains("example.com"));
        assert!(c.markdown.ends_with("(https://zrzur.com/blog)"));
        assert!(
            changelog_from_feed("<rss><channel></channel></rss>", "https://zrzur.com/blog")
                .is_none()
        );
        assert!(changelog_from_feed("not xml", "https://zrzur.com/blog").is_none());
    }
}
