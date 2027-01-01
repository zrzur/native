//! (lane setx) Badge programs: ported from the web's
//! `settings/user/badges/useProgramText.ts` (the words), `ProgramChecklist.tsx`
//! (what the server measured), `ProgramDialog.tsx` (apply: pick the server
//! or bot, the checklist, the statement and links, Content Creator's channel
//! and its code, Verified Server's proof that it is officially its own: the
//! domain check, or verified elsewhere on Discord or another platform, K36;
//! save a draft, send) and
//! `MyApplications.tsx` `ApplicationsSection` (where each application
//! stands: continue, appeal, withdraw) with its `AppealDialog`. The API is
//! `programsApi.ts` (`/badges/programs/…`, `/badges/applications/…`).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_core::routes_core::BadgeStep;
use zrzur_i18n::t;

use super::parts::{self, Variant, card_border, hrow, row, section};
use super::setx_kit::{self as kit, Load, start, tn, tx};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::colors;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

/// `PROGRAM_BADGE`
pub fn badge_of(program: &str) -> &'static str {
    match program {
        "partner" => "partner",
        "verified_server" => "server_verified",
        "verified_bot" => "verified_bot_developer",
        _ => "content_creator",
    }
}

fn program_key(program: &str) -> &'static str {
    match program {
        "partner" => "partner",
        "verified_server" => "verified_server",
        "verified_bot" => "verified_bot",
        _ => "content_creator",
    }
}

// ------------------------------------------------------------ the words

/// `words.program`
pub fn program_name(id: &str) -> String {
    match id {
        "partner" => t("Zrzur Partner").into_owned(),
        "verified_server" => t("Verified Server").into_owned(),
        "verified_bot" => t("Verified Bot Developer").into_owned(),
        "content_creator" => t("Content Creator").into_owned(),
        _ => id.to_owned(),
    }
}

const PLATFORMS: [&str; 8] = [
    "youtube",
    "tiktok",
    "twitch",
    "instagram",
    "x",
    "kick",
    "facebook",
    "other",
];
const CATEGORIES: [&str; 11] = [
    "education",
    "technology",
    "gaming",
    "livestream",
    "tutorials",
    "creative",
    "comedy",
    "art",
    "film",
    "commentary",
    "other",
];

/// `words.platform`
pub fn platform_name(id: &str, name: Option<&str>) -> String {
    match (id, name.filter(|n| !n.is_empty())) {
        ("other", Some(n)) => n.to_owned(),
        ("youtube", _) => "YouTube".into(),
        ("tiktok", _) => "TikTok".into(),
        ("twitch", _) => "Twitch".into(),
        ("instagram", _) => "Instagram".into(),
        ("x", _) => "X".into(),
        ("kick", _) => "Kick".into(),
        ("facebook", _) => "Facebook".into(),
        ("other", _) => t("Another platform").into_owned(),
        _ => id.to_owned(),
    }
}

/// `words.category`
fn category_name(id: &str) -> String {
    t(match id {
        "education" => "Education",
        "technology" => "Technology and programming",
        "gaming" => "Gaming",
        "livestream" => "Livestreaming",
        "tutorials" => "Tutorials",
        "creative" => "Creative production",
        "comedy" => "Comedy and entertainment",
        "art" => "Art",
        "film" => "Film",
        "commentary" => "Commentary",
        "other" => "Something else",
        _ => return id.to_owned(),
    })
    .into_owned()
}

/// `words.status`
pub fn status_name(s: &str) -> String {
    t(match s {
        "Draft" => "Draft",
        "Submitted" => "Sent",
        "InReview" => "In review",
        "MoreInfo" => "More information needed",
        "Approved" => "Approved",
        "Refused" => "Not approved",
        "Withdrawn" => "Withdrawn",
        "Ended" => "Ended",
        _ => return s.to_owned(),
    })
    .into_owned()
}

/// `words.reason`
fn reason(code: &str) -> String {
    t(match code {
        "criteria_met" => "The published criteria are met.",
        "more_information" => "Some information is missing to decide.",
        "purpose_unclear" => "The server's purpose is not clear from what the team saw.",
        "rules_missing" => "The server has no published rules, or they are too thin.",
        "moderation" => "The team did not see active, accountable moderation.",
        "security_measures" => "Anti-spam, anti-raid or account-security measures are missing.",
        "safety_violations" => "There are unresolved serious safety violations.",
        "fake_engagement" => "The team found signs of bought members or fake activity.",
        "metrics_not_met" => "The numbers on the badge page are not met any more.",
        "other" => "Another reason, written below.",
        "ownership_not_proven" => "Control of the named website, domain or account was not proven.",
        "not_official" => "The team could not confirm that the server officially represents the entity.",
        "branding" => "The name or branding is not the entity's own.",
        "description_inaccurate" => "The bot's description is not clear or not accurate.",
        "no_working_feature" => "The team could not use a working feature of the bot.",
        "privacy_policy" => "The bot processes user data but its privacy policy is missing or unclear.",
        "permissions" => "The bot asks for permissions it does not need for what it does.",
        "malicious" => "The bot has harmful commands, collects data it may not, or deceives people.",
        "inflated_installs" => "The bot's servers were inflated with servers that do not count.",
        "followers_not_met" => "The follower number the team saw on that one platform is below the published minimum.",
        "activity_not_met" => "The channel has not been active for long enough.",
        "works_not_met" => "The team did not find enough substantial original works in the last 90 days, or an equivalent regular livestream schedule.",
        "originality" => "Originality: most of the work is reposted or copied without an original contribution.",
        "effort" => "Effort: the works show little real effort, for example repetitive content made to collect views.",
        "consistency" => "Consistency: the channel rests on one viral upload rather than regular work.",
        "authenticity" => "Authenticity: the review found signs of bought followers or coordinated fake engagement.",
        "safety" => "Safety and legality: the content breaks the law or Zrzur's rules.",
        "honesty" => "Honesty: systematic misleading clickbait, impersonation or false claims.",
        "rights" => "Rights: repeated infringement, stolen content or unauthorised reuploads.",
        _ => return code.to_owned(),
    })
    .into_owned()
}

/// `words.ended`
fn ended(code: &str) -> String {
    t(match code {
        "ownership_transferred" => "The server or bot has a new owner.",
        "server_deleted" => "The server was deleted.",
        "bot_deleted" => "The bot was deleted.",
        "bot_suspended" => "The bot was suspended.",
        "mark_removed" => "The team took the mark away.",
        "recheck" => "A new check found the conditions are no longer met.",
        "badge_removed" => "The team took the badge away.",
        _ => return String::new(),
    })
    .into_owned()
}

/// `words.failure`
fn failure(code: &str) -> Option<String> {
    if code.starts_with("not_eligible:") {
        return Some(t("Not every line of the checklist is met yet.").into_owned());
    }
    Some(
        t(match code {
            "open_application" => "There is already an open application for this.",
            "already_approved" => "This already has the badge or mark.",
            "reapply_wait" => "After a refusal, a new application has to wait.",
            "too_many_open" => "You have three open applications. Finish or withdraw one first.",
            "not_authorized" => "Confirm that you may represent it before you send.",
            "challenge_not_found" => "The code was not found yet. DNS changes can take a while; try again later.",
            "challenge_expired" => "This code has expired. Ask for a new one.",
            "domain" => "Enter a domain name such as example.com, without https:// or a path.",
            "https_link" => "Links must start with https:// and point to a public website.",
            "too_many_links" => "Add at most five links.",
            "not_editable" => "This application can't be changed now.",
            "appeal_window_closed" => "The 30 days to appeal have passed.",
            "already_appealed" => "You already appealed this decision.",
            "changed_meanwhile" => "Something changed meanwhile. Reload and try again.",
            "platform" => "Choose the platform of your channel.",
            "platform_name" => "Write the name of the platform (at most 40 characters).",
            "category" => "Choose the kind of content you make.",
            "too_many_works" => "Add at most ten links to works.",
            "schedule" => "Describe your livestream schedule in at most 500 characters.",
            "channel_needed" => "Add the address of your channel first.",
            "checked_by_reviewer" => "A person on the team looks for the code after you send the application.",
            "discord_invite" => "Enter a Discord invite link such as discord.gg/yourserver.",
            "discord_invite_not_found" => "Discord does not know this invite, or it has expired. Use an invite that does not expire.",
            "discord_unavailable" => "Discord could not be reached. Try again in a minute.",
            "discord_too_many_checks" => "Too many checks. Wait ten minutes and try again.",
            "discord_not_verified" => "Discord does not mark this server as verified or partnered. Use the official domain or a verified account instead.",
            "no_ownership_check" => "This way of proving it is not available for this program.",
            _ => return None,
        })
        .into_owned(),
    )
}

/// `failureCode` + `words.failure`: a validation code becomes its line,
/// anything else stays the error text.
fn error_text(e: String) -> String {
    let code = serde_json::from_str::<Value>(&e).ok().and_then(|v| {
        (v["type"] == "FailedValidation")
            .then(|| v["error"].as_str().map(str::to_owned))
            .flatten()
    });
    code.and_then(|c| failure(&c)).unwrap_or(e)
}

const CREATOR_LINES: [&str; 5] = ["channel", "followers", "active_days", "works", "quality"];

fn num(n: i64) -> String {
    n.to_string()
}

/// `count`: `toLocaleString()` (grouped digits in the app's language).
fn count(n: i64) -> String {
    zrzur_i18n::current().format_number(n)
}

/// `words.check`
fn check_line(line: &Value, program: &str) -> String {
    let code = kit::s(line, "code");
    let value = line["value"].as_i64().unwrap_or(0);
    let needed = line["needed"].as_i64().unwrap_or(0);
    let met = line["met"].as_bool();
    let (v, n) = (num(value), num(needed));
    let vn = [("value", v.as_str()), ("needed", n.as_str())];
    if program == "content_creator" || CREATOR_LINES.contains(&code) {
        match code {
            "channel" => {
                return tx(
                    "Your channel, its kind of content and {0} recent works or a livestream schedule are filled in",
                    &[&num(if needed == 0 { 5 } else { needed })],
                );
            }
            "ownership" => {
                return if met == Some(true) {
                    t("A reviewer found your code on the channel").into_owned()
                } else {
                    t("Your code is in the channel's description or a pinned post").into_owned()
                };
            }
            "followers" => {
                return if met.is_none() {
                    tx(
                        "At least {0} real followers on that one platform",
                        &[&count(needed)],
                    )
                } else {
                    tx(
                        "Followers the reviewer saw: {0} of {1}",
                        &[&count(value), &count(needed)],
                    )
                };
            }
            "active_days" => {
                return if met.is_none() {
                    tn("At least {needed} days of active publishing", &vn)
                } else {
                    tn("Days active: {value} of {needed}", &vn)
                };
            }
            "works" => {
                return if met.is_none() {
                    tn(
                        "At least {needed} substantial original works in the last 90 days, or a regular livestream schedule",
                        &vn,
                    )
                } else {
                    tn(
                        "Original works in the last 90 days: {value} of {needed}",
                        &vn,
                    )
                };
            }
            "quality" => {
                return if met.is_none() {
                    t("The team's quality review: originality, effort, consistency, authenticity, safety, honesty, rights").into_owned()
                } else {
                    tn("Quality criteria met: {value} of {needed}", &vn)
                };
            }
            _ => {}
        }
    }
    match code {
        "owner" => t("You are its owner").into_owned(),
        // Verified Server (K36): members and age are information only
        "members" if informational(line, program) => tn("Genuine human members: {value}", &vn),
        "members" => tn("Genuine human members: {value} of {needed}", &vn),
        "age" if informational(line, program) => tn("Days since the server was made: {value}", &vn),
        "age" => tn("Days since the server was made: {value} of {needed}", &vn),
        "no_burst" => t("No sudden burst of joins or new accounts").into_owned(),
        "activity_weeks" => tn("Weeks of activity measured: {value} of {needed}", &vn),
        "weekly_active" => tn("Weekly active members on average: {value} of {needed}", &vn),
        "weekly_contributors" => tn("Weekly contributors on average: {value} of {needed}", &vn),
        "retention" if met.is_none() => t("New members still here after their first week: not enough joins yet, a person checks it").into_owned(),
        "retention" => tn("New members still here after their first week: {value}% of {needed}%", &vn),
        "ownership" if program == "verified_server" => {
            t("It is officially yours: the official domain, or a server or account verified elsewhere").into_owned()
        }
        "ownership" => t("Control of the official website or domain is proven").into_owned(),
        "bot_active" => t("The bot is not suspended").into_owned(),
        "bot_age" => tn("Days since the bot was made: {value} of {needed}", &vn),
        "legit_servers" => tn("Servers that count: {value} of {needed}", &vn),
        "email" => t("Your e-mail address is confirmed").into_owned(),
        "adult" => t("You are 16 or older").into_owned(),
        "target" => t("The server or bot exists").into_owned(),
        _ => code.to_owned(),
    }
}

// ------------------------------------------------------------ ProgramChecklist

/// `informational`: a line that is only information for the reviewer
/// (Verified Server's members and age since K36), never a condition; also
/// when an older API still sends a target and `met: false`
fn informational(line: &Value, program: &str) -> bool {
    matches!(kit::s(line, "code"), "members" | "age")
        && (program == "verified_server" || (line["met"].is_null() && line["needed"].is_null()))
}

/// `ProgramChecklist`: each line met, not met, or checked by a person; and
/// why applying is blocked, if it is.
pub fn checklist(p: &Palette, program: &str, eligibility: &Value) -> AnyElement {
    // Status is a small coloured dot before the line, a hairline between
    // rows (Maher 2026-12-15: no check marks for status).
    let lines: Vec<&Value> = eligibility["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    // two side by side (Maher 2026-12-15), a hairline between the pairs
    let cell = |line: &Value| {
        let met = line["met"].as_bool();
        let info = informational(line, program);
        let color = match met {
            _ if info => p.fg_muted,
            None => p.warning,
            Some(true) => p.success,
            Some(false) => p.danger,
        };
        let text = check_line(line, program);
        // the note under the line, small and muted, so every row reads the
        // same way: dot, line, note (Maher 2026-12-15: all on one level)
        let note = if info {
            Some(t("information for the reviewer, not a condition").into_owned())
        } else if met.is_none() && kit::s(line, "code") != "retention" {
            Some(t("a person checks it").into_owned())
        } else {
            None
        };
        hrow()
            .flex_1()
            .min_w_0()
            .items_start()
            .gap(px(10.))
            // the dot sits on the middle of the first line (20 high)
            .child(
                div()
                    .flex_none()
                    .h(px(20.))
                    .flex()
                    .items_center()
                    .child(div().size(px(6.)).rounded_full().bg(color)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(p.fg_primary)
                            .child(crate::ui::dir_text::says(text)),
                    )
                    .children(note.map(|n| {
                        div()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(p.fg_muted)
                            .child(crate::ui::dir_text::says(n))
                    })),
            )
    };
    let pairs: Vec<&[&Value]> = lines.chunks(2).collect();
    let count = pairs.len();
    let mut list = v_flex().w_full();
    for (i, pair) in pairs.into_iter().enumerate() {
        let mut r = hrow()
            .w_full()
            .items_start()
            .gap(px(24.))
            .when(i > 0, |d| {
                d.pt(px(12.)).border_t_1().border_color(frame::box_border())
            })
            .when(i + 1 < count, |d| d.pb(px(12.)))
            .child(cell(pair[0]));
        r = match pair.get(1) {
            Some(second) => r.child(cell(second)),
            None => r.child(div().flex_1()),
        };
        list = list.child(r);
    }
    if let Some(blocked) = eligibility["blocked"].as_str() {
        let mut line = failure(blocked).unwrap_or_else(|| blocked.to_owned());
        if let Some(until) = kit::ms(&eligibility["blocked_until"]) {
            line = format!(
                "{line} {}",
                tx("You can apply again from {0}.", &[&kit::long_date(until)])
            );
        }
        list = list.child(
            start(
                div()
                    .w_full()
                    .pt(px(10.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(p.danger),
            )
            .child(line),
        );
    }
    list.into_any_element()
}

/// The checklist in the box look (like Creator Studio's side boxes): title
/// inside, 20 padding, box surface, border and radius.
pub fn checklist_box(
    p: &Palette,
    title: String,
    program: &str,
    eligibility: &Value,
    action: Option<AnyElement>,
) -> AnyElement {
    checklist_box_with(p, title, None, program, eligibility, action)
}

/// `checklist_box` with an intro paragraph under the title, in the same box
/// (Verified Server: one box, title, what it takes, the list).
pub fn checklist_box_with(
    p: &Palette,
    title: String,
    intro: Option<String>,
    program: &str,
    eligibility: &Value,
    action: Option<AnyElement>,
) -> AnyElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(12.))
        .p(px(20.))
        .rounded(px(frame::box_radius()))
        .border_1()
        .border_color(frame::box_border())
        .bg(frame::box_bg())
        .child(
            // title at the start, the action (e.g. "Check and apply") at the far end (Maher 2026-12-15)
            hrow()
                .w_full()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    start(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(15.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary),
                    )
                    .child(title),
                )
                .children(action),
        )
        .children(intro.map(|i| {
            start(
                div()
                    .w_full()
                    .mt(px(-4.))
                    .pb(px(4.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(p.fg_secondary),
            )
            .child(crate::ui::dir_text::says(i))
        }))
        .child(checklist(p, program, eligibility))
        .into_any_element()
}

fn heading(p: &Palette, s: String) -> AnyElement {
    start(
        div()
            .w_full()
            .text_size(px(15.))
            .font_weight(FontWeight::BOLD)
            .text_color(p.fg_primary),
    )
    .child(s)
    .into_any_element()
}

fn hint(p: &Palette, s: String) -> AnyElement {
    // `says`: an Arabic hint naming Discord wraps in reading order
    start(
        div()
            .w_full()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(p.fg_secondary),
    )
    .child(crate::ui::dir_text::says(s))
    .into_any_element()
}

/// A web `Checkbox` (box and wrapping label).
/// (lane icons) ProgramDialog.tsx uses `@revolt/ui` `Checkbox`: the switch
/// track of kit/checkbox.rs, not a box with a "✓" character.
fn checkbox(
    _p: &Palette,
    id: &'static str,
    on: bool,
    disabled: bool,
    label: String,
    f: impl Fn(&mut App) + 'static,
) -> AnyElement {
    crate::ui::kit::checkbox::Checkbox::new(id, on)
        .label(label)
        .disabled(disabled)
        .on_change(move |_, _, cx| f(cx))
        .into_any_element()
}

/// A labelled field around any input element.
fn labelled(
    p: &Palette,
    label: String,
    input: AnyElement,
    _tall: bool,
    _disabled: bool,
) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(6.))
        .child(crate::ui::modals::frame::field_label(&p, label))
        // (lane inputs) `input` is the whole field, in the app's one look
        .child(input)
        .into_any_element()
}

fn code_box(p: &Palette, lead: String, code: String, until: Option<i64>) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(6.))
        .p(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(card_border())
        .child(
            start(div().text_size(px(13.)).text_color(p.fg_secondary))
                .child(crate::ui::dir_text::says(lead)),
        )
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_primary)
                .child(code),
        )
        .when_some(until, |d, u| {
            d.child(hint(
                p,
                tx(
                    "It is shown only now and works until {0}.",
                    &[&kit::long_date(u)],
                ),
            ))
        })
        .into_any_element()
}

// ------------------------------------------------------------ ProgramDialog

pub type Changed = Rc<dyn Fn(&mut App)>;

pub struct ProgramDialog {
    state: Entity<AppState>,
    program: &'static str,
    /// a target given by the caller (server settings): no picker
    fixed_target: bool,
    target: String,
    application: Option<Value>,
    exception: bool,
    authorized: bool,
    method: &'static str,
    /// the method the domain field's placeholder was set for
    placeholder_for: &'static str,
    platform: String,
    category: String,
    code: Option<String>,
    profile_code: Option<String>,
    error: Option<String>,
    busy: bool,
    sent: bool,
    targets: Load,
    checks: Option<Value>,
    statement: Entity<TextareaState>,
    links: Entity<TextareaState>,
    platform_name: Entity<InputState>,
    channel_url: Entity<InputState>,
    works: Entity<TextareaState>,
    schedule: Entity<TextareaState>,
    domain: Entity<InputState>,
    changed: Changed,
}

/// Opens the dialog (`ProgramDialog`). `changed` runs after every change
/// the server took, so the page behind can load again.
pub fn open_program_dialog(
    state: &Entity<AppState>,
    program: &str,
    application: Option<Value>,
    target: Option<String>,
    changed: Changed,
    window: &mut Window,
    cx: &mut App,
) {
    let state = state.clone();
    let program = program_key(program);
    let view =
        cx.new(|cx| ProgramDialog::new(state, program, application, target, changed, window, cx));
    frame::open(window, cx, Size::Lg, true, view);
}

impl ProgramDialog {
    fn new(
        state: Entity<AppState>,
        program: &'static str,
        application: Option<Value>,
        target: Option<String>,
        changed: Changed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let a = application.clone().unwrap_or(Value::Null);
        let creator = &a["creator"];
        let area = |text: String, window: &mut Window, cx: &mut Context<Self>| {
            let s = cx.new(|cx| {
                let mut s = TextareaState::new(window, cx)
                    .spell_checker(crate::ui::spellcheck::checker())
                    .auto_grow(3, 8);
                s.set_value(text, window, cx);
                s
            });
            cx.subscribe(&s, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            s
        };
        let line =
            |text: String, placeholder: &str, window: &mut Window, cx: &mut Context<Self>| {
                let placeholder = placeholder.to_owned();
                let s = cx.new(|cx| {
                    let mut s = InputState::new(window, cx).placeholder(placeholder);
                    s.set_value(text, window, cx);
                    s
                });
                cx.subscribe(&s, |_, _, _: &InputEvent, cx| cx.notify())
                    .detach();
                s
            };
        let join = |v: &Value| {
            v.as_array()
                .map(|l| {
                    l.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default()
        };
        let fixed_target = target.is_some();
        let mut target = a["target_id"]
            .as_str()
            .map(str::to_owned)
            .or(target)
            .unwrap_or_default();
        if program == "content_creator" && target.is_empty() {
            target = "@me".into();
        }
        let mut this = Self {
            program,
            fixed_target,
            target,
            exception: a["exception"].as_bool().unwrap_or(false),
            authorized: a["authorized"].as_bool().unwrap_or(false),
            method: match a["ownership"]["method"].as_str() {
                Some("website") => "website",
                Some("discord") => "discord",
                Some("account") => "account",
                _ => "dns",
            },
            placeholder_for: "dns",
            platform: creator["platform"].as_str().unwrap_or_default().to_owned(),
            category: creator["category"].as_str().unwrap_or_default().to_owned(),
            code: None,
            profile_code: None,
            error: None,
            busy: false,
            sent: false,
            targets: Load::Loading,
            checks: None,
            statement: area(kit::s(&a, "statement").to_owned(), window, cx),
            links: area(join(&a["links"]), window, cx),
            platform_name: line(kit::s(creator, "platform_name").to_owned(), "", window, cx),
            channel_url: line(kit::s(creator, "url").to_owned(), "https://", window, cx),
            works: area(join(&creator["works"]), window, cx),
            schedule: area(kit::s(creator, "schedule").to_owned(), window, cx),
            domain: line(
                a["ownership"]["url"]
                    .as_str()
                    .or(a["ownership"]["domain"].as_str())
                    .unwrap_or_default()
                    .to_owned(),
                "example.com",
                window,
                cx,
            ),
            application,
            state,
            changed,
        };
        if program != "content_creator" && !fixed_target {
            let kind = if program == "verified_bot" {
                "bot"
            } else {
                "server"
            };
            crate::ui::api_call(
                &this.state,
                cx,
                |api| async move { api.badge_program_targets().await },
                move |this: &mut Self, r, cx| {
                    this.targets = match r {
                        Ok(v) => {
                            let list: Vec<Value> = v
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter(|e| e["kind"] == kind)
                                .cloned()
                                .collect();
                            // one server or bot: chosen for you
                            if this.target.is_empty() && list.len() == 1 {
                                this.target = kit::s(&list[0], "id").to_owned();
                                this.measure(cx);
                            }
                            Load::Ready(Value::Array(list))
                        }
                        Err(e) => Load::Failed(e),
                    };
                    cx.notify();
                },
            );
        }
        this.measure(cx);
        this
    }

    fn creator(&self) -> bool {
        self.program == "content_creator"
    }

    fn editable(&self) -> bool {
        self.application
            .as_ref()
            .is_none_or(|a| matches!(a["status"].as_str(), Some("Draft" | "MoreInfo")))
    }

    fn proven(&self) -> bool {
        self.application
            .as_ref()
            .is_some_and(|a| !a["ownership"]["verified_at"].is_null())
    }

    /// `accountWaits`: a verified account elsewhere; a person looks for the
    /// code once the application is sent (K36)
    fn account_waits(&self) -> bool {
        self.application
            .as_ref()
            .is_some_and(|a| a["ownership"]["method"] == "account")
            && !self.proven()
    }

    /// `issuedHere`: the code was asked for the chosen way of proving it
    fn issued_here(&self) -> bool {
        self.application
            .as_ref()
            .is_some_and(|a| a["ownership"]["method"] == self.method)
    }

    /// The checklist for the chosen target (`checklist` resource).
    fn measure(&mut self, cx: &mut Context<Self>) {
        if self.target.is_empty() {
            self.checks = None;
            return;
        }
        let (program, target, exception) = (self.program, self.target.clone(), self.exception);
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.badge_eligibility(&program, &target, exception).await },
            |this: &mut Self, l| {
                this.checks = l.value().cloned();
            },
        );
    }

    fn val(&self, e: &Entity<InputState>, cx: &App) -> String {
        e.read(cx).value().trim().to_owned()
    }

    fn area_val(&self, e: &Entity<TextareaState>, cx: &App) -> String {
        e.read(cx).value().trim().to_owned()
    }

    fn lines(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    /// `channelFields`
    fn channel_fields(&self, cx: &App) -> Option<Value> {
        if !self.creator() || self.platform.is_empty() || self.category.is_empty() {
            return None;
        }
        let schedule = self.area_val(&self.schedule, cx);
        let mut c = json!({
            "platform": self.platform,
            "url": self.val(&self.channel_url, cx),
            "category": self.category,
            "works": Self::lines(&self.area_val(&self.works, cx)),
        });
        if self.platform == "other" {
            c["platform_name"] = json!(self.val(&self.platform_name, cx));
        }
        if !schedule.is_empty() {
            c["schedule"] = json!(schedule);
        }
        Some(c)
    }

    fn fields(&self, cx: &App) -> Value {
        let mut f = json!({
            "statement": self.statement.read(cx).value().to_string(),
            "links": Self::lines(&self.area_val(&self.links, cx)),
            "authorized": self.authorized,
        });
        if let Some(c) = self.channel_fields(cx) {
            f["creator"] = c;
        }
        f
    }

    /// `channelReady`
    fn channel_ready(&self, cx: &App) -> bool {
        !self.creator()
            || (self.channel_fields(cx).is_some()
                && !self.val(&self.channel_url, cx).is_empty()
                && (Self::lines(&self.area_val(&self.works, cx)).len() >= 5
                    || !self.area_val(&self.schedule, cx).is_empty())
                && self
                    .application
                    .as_ref()
                    .is_some_and(|a| !a["ownership"].is_null()))
    }

    /// `run(draft → then)`: the draft made or brought up to date, then
    /// `then` (a code, a check, sending), all in one task.
    fn run(&mut self, then: Then, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let id = self
            .application
            .as_ref()
            .map(|a| kit::s(a, "_id").to_owned());
        let fields = self.fields(cx);
        let create = {
            let mut b = fields.clone();
            b["program"] = json!(self.program);
            b["target_id"] = json!(self.target);
            if self.exception {
                b["exception"] = json!(true);
            }
            b
        };
        let (method, domain) = (self.method, self.val(&self.domain, cx));
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move {
                // `verifyOwnership` does not save the form first
                if let Then::Verify = then {
                    let id = id.unwrap_or_default();
                    return api
                        .badge_application_step(&id, BadgeStep::VerifyOwnership)
                        .await
                        .map(|a| (a, None));
                }
                let draft = match &id {
                    Some(id) => api.edit_badge_application(id, &fields).await?,
                    None => api.create_badge_application(&create).await?,
                };
                let id = kit::s(&draft, "_id").to_owned();
                match then {
                    Then::Save | Then::Verify => Ok((draft, None)),
                    Then::Code { profile } => {
                        let (method, domain) = if profile {
                            ("profile", String::new())
                        } else {
                            (method, domain)
                        };
                        let issued = api.badge_ownership_code(&id, method, &domain).await?;
                        let value = issued["value"].as_str().map(str::to_owned);
                        Ok((issued["application"].clone(), value))
                    }
                    Then::Send => api
                        .badge_application_step(&id, BadgeStep::Submit)
                        .await
                        .map(|a| (a, None)),
                }
            },
            move |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok((application, value)) => {
                        this.application = Some(application);
                        match then {
                            Then::Code { profile: true } => this.profile_code = value,
                            Then::Code { profile: false } => this.code = value,
                            Then::Send => {
                                this.sent = true;
                                this.measure(cx);
                            }
                            _ => {}
                        }
                        (this.changed)(cx);
                    }
                    Err(e) => this.error = Some(error_text(e)),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn pick_menu<F>(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        value: String,
        width: f32,
        options: Vec<(String, String)>,
        disabled: bool,
        set: F,
    ) -> AnyElement
    where
        F: Fn(&mut Self, String, &mut Context<Self>) + Clone + 'static,
    {
        let p = colors(cx);
        let shown = options
            .iter()
            .find(|(v, _)| *v == value)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| t("Choose…").into_owned());
        if disabled {
            return div()
                .opacity(0.5)
                .child(parts::select(&p, id, shown, width, |m, _, _| m))
                .into_any_element();
        }
        let me = cx.entity();
        parts::select(&p, id, shown, width, move |mut menu, _, _| {
            for (v, l) in options.iter().cloned() {
                let (me, set, checked) = (me.clone(), set.clone(), v == value);
                menu = menu.item(
                    SelectItem::new(l)
                        .checked(checked)
                        .on_click(move |_, _, cx| {
                            let (v, set) = (v.clone(), set.clone());
                            me.update(cx, |this, cx| {
                                set(this, v, cx);
                                cx.notify();
                            });
                        }),
                );
            }
            menu
        })
    }
}

#[derive(Clone, Copy)]
enum Then {
    Save,
    Code { profile: bool },
    Verify,
    Send,
}

impl Render for ProgramDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let creator = self.creator();
        let editable = self.editable();
        let busy = self.busy;
        let mut body = v_flex().w_full().gap(px(16.));
        body = body.child(
            hrow()
                .w_full()
                .items_start()
                .gap(px(12.))
                .child(super::my_badges::mark(badge_of(self.program), 32., false))
                .child(div().flex_1().min_w_0().child(hint(
                    &p,
                    if self.program == "verified_server" {
                        t("Who you are counts, not size: the mark is for real studios, companies, creators and projects. Show that the server is officially yours. A server already verified on Discord gets the mark right away; a person on the team reviews the others.")
                    } else {
                        t("Meeting the numbers only lets you apply. A person on the Zrzur team reviews every application. Zrzur is run by volunteers, so we can't promise when.")
                    }
                    .into_owned(),
                ))),
        );
        let mut frame = Frame::new("program-dialog")
            .title(tx("Apply for {0}", &[&program_name(self.program)]))
            .disabled(busy)
            .error(self.error.clone());
        if self.sent {
            let approved = self
                .application
                .as_ref()
                .is_some_and(|a| a["status"] == "Approved");
            body = body.child(hint(
                &p,
                if approved {
                    t("Verified. The mark is on your server now.")
                } else {
                    t("Sent. A volunteer on the team reviews it when they can; you will get a message with the decision and its reasons.")
                }
                .into_owned(),
            ));
            frame = frame.action(
                Action::new(t("Done").into_owned()).on_click(|window, cx| frame::close(window, cx)),
            );
            return frame.child(body);
        }
        // the server or bot
        if !creator && !self.fixed_target {
            let bot = self.program == "verified_bot";
            let label = if bot { t("Your bot") } else { t("Your server") }.into_owned();
            let el: AnyElement = match &self.targets {
                Load::Loading => hint(&p, t("Loading…").into_owned()),
                Load::Failed(e) => hint(&p, e.clone()),
                Load::Ready(v) if v.as_array().is_none_or(Vec::is_empty) => hint(
                    &p,
                    if bot {
                        t("Only the owner of a bot can apply. You don't own a bot yet.")
                    } else {
                        t("Only the owner of a server can apply. You don't own a server yet.")
                    }
                    .into_owned(),
                ),
                Load::Ready(v) => {
                    let options: Vec<(String, String)> = v
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|e| (kit::s(e, "id").to_owned(), kit::s(e, "name").to_owned()))
                        .collect();
                    let target = self.target.clone();
                    self.pick_menu(
                        cx,
                        "program-target",
                        target,
                        320.,
                        options,
                        self.application.is_some(),
                        |this, v, cx| {
                            this.target = v;
                            this.measure(cx);
                        },
                    )
                }
            };
            body = body.child(
                v_flex()
                    .w_full()
                    .gap(px(6.))
                    .child(crate::ui::modals::frame::field_label(&p, label))
                    .child(el),
            );
        }
        // Verified Server's members and age are information since K36: the
        // official-entity exception is no longer asked for
        if let Some(checks) = self.checks.as_ref().filter(|_| !self.target.is_empty()) {
            body = body.child(checklist_box(
                &p,
                t("What the server measured").into_owned(),
                self.program,
                checks,
                None,
            ));
        }
        let can_apply = self
            .checks
            .as_ref()
            .is_some_and(|c| c["can_apply"].as_bool() == Some(true));
        let open = self.application.is_some() || (can_apply && !self.target.is_empty());
        if open {
            if creator {
                let mut sec = v_flex()
                    .w_full()
                    .gap(px(12.))
                    .child(heading(&p, t("Your channel").into_owned()))
                    .child(hint(&p, t("One channel or profile on one platform: followers on different platforms are not added together. Any kind of legitimate content counts; a genre is never a reason to refuse.").into_owned()));
                let platforms: Vec<(String, String)> = PLATFORMS
                    .iter()
                    .map(|id| ((*id).to_owned(), platform_name(id, None)))
                    .collect();
                let categories: Vec<(String, String)> = CATEGORIES
                    .iter()
                    .map(|id| ((*id).to_owned(), category_name(id)))
                    .collect();
                let platform = self.pick_menu(
                    cx,
                    "program-platform",
                    self.platform.clone(),
                    200.,
                    platforms,
                    !editable,
                    |this, v, _| this.platform = v,
                );
                let category = self.pick_menu(
                    cx,
                    "program-category",
                    self.category.clone(),
                    240.,
                    categories,
                    !editable,
                    |this, v, _| this.category = v,
                );
                let mut grid = hrow().w_full().flex_wrap().gap(px(12.)).child(
                    v_flex()
                        .gap(px(6.))
                        .child(
                            start(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.fg_secondary),
                            )
                            .child(t("Platform").into_owned()),
                        )
                        .child(platform),
                );
                if self.platform == "other" {
                    grid = grid.child(
                        div().min_w(px(180.)).flex_1().child(labelled(
                            &p,
                            t("Name of the platform").into_owned(),
                            crate::ui::kit::text_field::input_field(
                                ("field", (&self.platform_name).entity_id()),
                                &self.platform_name,
                                crate::ui::kit::text_field::FieldLook::default()
                                    .height(40.)
                                    .disabled(!editable),
                                false,
                                window,
                                cx,
                            ),
                            false,
                            !editable,
                        )),
                    );
                }
                grid = grid.child(
                    v_flex()
                        .gap(px(6.))
                        .child(
                            start(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.fg_secondary),
                            )
                            .child(t("Kind of content").into_owned()),
                        )
                        .child(category),
                );
                sec = sec
                    .child(grid)
                    .child(labelled(
                        &p,
                        t("Address of the channel or profile").into_owned(),
                        crate::ui::kit::text_field::input_field(
                            ("field", (&self.channel_url).entity_id()),
                            &self.channel_url,
                            crate::ui::kit::text_field::FieldLook::default()
                                .height(40.)
                                .disabled(!editable),
                            true,
                            window,
                            cx,
                        ),
                        false,
                        !editable,
                    ))
                    .child(labelled(
                        &p,
                        t("Links to at least 5 original works from the last 90 days, one per line")
                            .into_owned(),
                        crate::ui::kit::text_field::textarea_field(
                            ("area", (&self.works).entity_id()),
                            &self.works,
                            crate::ui::kit::text_field::FieldLook::default()
                                .height(80.)
                                .disabled(!editable),
                            window,
                            cx,
                        ),
                        true,
                        !editable,
                    ))
                    .child(labelled(
                        &p,
                        t("Or, if you stream: your regular livestream schedule").into_owned(),
                        crate::ui::kit::text_field::textarea_field(
                            ("area", (&self.schedule).entity_id()),
                            &self.schedule,
                            crate::ui::kit::text_field::FieldLook::default()
                                .height(80.)
                                .disabled(!editable),
                            window,
                            cx,
                        ),
                        true,
                        !editable,
                    ));
                body = body.child(sec);
            }
            body = body.child(labelled(
                &p,
                if creator {
                    t("What do you make, and for whom?")
                } else {
                    t("What is it, and why does it fit this program?")
                }
                .into_owned(),
                crate::ui::kit::text_field::textarea_field(
                    ("area", (&self.statement).entity_id()),
                    &self.statement,
                    crate::ui::kit::text_field::FieldLook::default()
                        .height(80.)
                        .disabled(!editable),
                    window,
                    cx,
                ),
                true,
                !editable,
            ));
            if !creator {
                body = body.child(labelled(
                    &p,
                    t("Public links, one per line (website, rules page)").into_owned(),
                    crate::ui::kit::text_field::textarea_field(
                        ("area", (&self.links).entity_id()),
                        &self.links,
                        crate::ui::kit::text_field::FieldLook::default()
                            .height(80.)
                            .disabled(!editable),
                        window,
                        cx,
                    ),
                    true,
                    !editable,
                ));
            }
            let w = weak.clone();
            body = body.child(checkbox(
                &p,
                "program-authorized",
                self.authorized,
                !editable,
                if creator {
                    t("This channel is mine and everything I write is true.")
                } else {
                    t("I may represent this and everything I write is true.")
                }
                .into_owned(),
                move |cx| {
                    let _ = w.update(cx, |this, cx| {
                        this.authorized = !this.authorized;
                        cx.notify();
                    });
                },
            ));
            body = body.child(hint(&p, t("Never send identity documents. Only you and the reviewers see what you write here; it is never published, and it is deleted 90 days after the final decision.").into_owned()));
            let ownership = self
                .application
                .as_ref()
                .map(|a| a["ownership"].clone())
                .filter(|o| o.is_object());
            // Content Creator: the code on the channel
            if creator && editable {
                let mut sec = v_flex()
                    .w_full()
                    .gap(px(10.))
                    .child(heading(&p, t("Show that the channel is yours").into_owned()))
                    .child(hint(&p, t("Put the code in your channel's description or a pinned post and leave it there until the team has decided. A person on the team looks for it; Zrzur never connects to the platform or reads your followers itself.").into_owned()));
                if let (Some(code), Some(o)) = (self.profile_code.clone(), ownership.as_ref()) {
                    sec = sec.child(code_box(
                        &p,
                        t("Your code:").into_owned(),
                        code,
                        kit::ms(&o["expires_at"]),
                    ));
                } else if ownership.is_some() {
                    sec = sec.child(hint(&p, t("You have a code. If you lost it, ask for a new one and replace it on the channel.").into_owned()));
                }
                let ok = !busy
                    && self.channel_fields(cx).is_some()
                    && !self.val(&self.channel_url, cx).is_empty();
                let w = weak.clone();
                sec = sec.child(
                    hrow().child(
                        parts::button(
                            &p,
                            "program-profile-code",
                            if ownership.is_some() {
                                t("Get a new code")
                            } else {
                                t("Get a code")
                            },
                            Variant::Tonal,
                        )
                        .when(!ok, |d| d.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            if ok {
                                let _ = w.update(cx, |this, cx| {
                                    this.run(Then::Code { profile: true }, cx)
                                });
                            }
                        }),
                    ),
                );
                body = body.child(sec);
            }
            // Verified Server: officially yours (the domain, or verified elsewhere, K36)
            if self.program == "verified_server" && editable {
                let mut sec = v_flex().w_full().gap(px(10.)).child(heading(
                    &p,
                    t("Show that it is officially yours").into_owned(),
                ));
                if self.proven() {
                    let o = ownership.clone().unwrap_or(Value::Null);
                    let guild = kit::s(&o, "guild_name").to_owned();
                    let line = match (kit::s(&o, "method"), kit::s(&o, "elsewhere")) {
                        ("discord", "partnered") => tx(
                            "Discord shows your code on {0}, a Discord partner server.",
                            &[&guild],
                        ),
                        ("discord", _) => tx(
                            "Discord shows your code on {0}, a server Discord has verified.",
                            &[&guild],
                        ),
                        _ => tx("Control of {0} is proven.", &[kit::s(&o, "domain")]),
                    };
                    sec = sec.child(hint(&p, line));
                } else {
                    if self.placeholder_for != self.method {
                        self.placeholder_for = self.method;
                        let ph = match self.method {
                            "discord" => "https://discord.gg/",
                            "account" => "https://",
                            _ => "example.com",
                        };
                        self.domain
                            .update(cx, |s, cx| s.set_placeholder(ph, window, cx));
                    }
                    let methods = vec![
                        ("dns".to_owned(), t("A DNS TXT record").into_owned()),
                        (
                            "website".to_owned(),
                            t("A file on the website").into_owned(),
                        ),
                        (
                            "discord".to_owned(),
                            t("Verified elsewhere: a Discord server").into_owned(),
                        ),
                        (
                            "account".to_owned(),
                            t("Verified elsewhere: an account on another platform").into_owned(),
                        ),
                    ];
                    let how = self.pick_menu(
                        cx,
                        "program-method",
                        self.method.to_owned(),
                        320.,
                        methods,
                        false,
                        |this, v, _| {
                            this.method = match v.as_str() {
                                "website" => "website",
                                "discord" => "discord",
                                "account" => "account",
                                _ => "dns",
                            };
                            this.code = None;
                        },
                    );
                    let field = match self.method {
                        "discord" => t("Discord invite link"),
                        "account" => t("Link to the verified account"),
                        _ => t("Domain"),
                    }
                    .into_owned();
                    sec = sec.child(
                        hrow()
                            .w_full()
                            .flex_wrap()
                            .items_end()
                            .gap(px(12.))
                            .child(
                                v_flex()
                                    .gap(px(6.))
                                    .child(
                                        start(
                                            div()
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(p.fg_secondary),
                                        )
                                        .child(t("How").into_owned()),
                                    )
                                    .child(how),
                            )
                            .child(div().min_w(px(200.)).flex_1().child(labelled(
                                &p,
                                field,
                                crate::ui::kit::text_field::input_field(
                                    ("field", (&self.domain).entity_id()),
                                    &self.domain,
                                    crate::ui::kit::text_field::FieldLook::default().height(40.),
                                    true,
                                    window,
                                    cx,
                                ),
                                false,
                                false,
                            ))),
                    );
                    match self.method {
                        "discord" => {
                            sec = sec.child(hint(&p, t("Discord must mark the server as verified or partnered. Put the code in the server's description (Server Settings, Overview or Discovery; Discord shows it with invites), then press Check now. When it matches, the mark is given as soon as you send the application. Use an invite that does not expire.").into_owned()));
                        }
                        "account" => {
                            sec = sec.child(hint(&p, t("A verified account of the same brand on another platform. Put the code in its description and leave it there until the team has decided. A person on the team looks for it, before applications without one; Zrzur never connects to the platform.").into_owned()));
                        }
                        _ => {}
                    }
                    let issued = self.issued_here();
                    if let (Some(code), Some(o)) =
                        (self.code.clone().filter(|_| issued), ownership.as_ref())
                    {
                        let lead = match kit::s(o, "method") {
                            "dns" => tx(
                                "Add a TXT record named {0} with this value:",
                                &[kit::s(o, "record_name")],
                            ),
                            "website" => {
                                tx("Put this value in a file at {0}:", &[kit::s(o, "file_url")])
                            }
                            "discord" => {
                                t("Put this code in the Discord server's description:").into_owned()
                            }
                            _ => t("Put this code in the account's description:").into_owned(),
                        };
                        sec = sec.child(code_box(&p, lead, code, kit::ms(&o["expires_at"])));
                    }
                    if self.account_waits() && issued {
                        sec =
                            sec.child(hint(&p, failure("checked_by_reviewer").unwrap_or_default()));
                    }
                    let ok =
                        !busy && !self.val(&self.domain, cx).is_empty() && !self.target.is_empty();
                    let (w1, w2) = (weak.clone(), weak.clone());
                    let get = if issued {
                        t("Get a new code")
                    } else {
                        t("Get a code")
                    };
                    let mut actions = hrow().gap(px(8.)).child(
                        parts::button(&p, "program-domain-code", get, Variant::Tonal)
                            .when(!ok, |d| d.opacity(0.5))
                            .on_click(move |_, _, cx| {
                                if ok {
                                    let _ = w1.update(cx, |this, cx| {
                                        this.run(Then::Code { profile: false }, cx)
                                    });
                                }
                            }),
                    );
                    if issued && self.method != "account" {
                        actions = actions.child(
                            parts::button(
                                &p,
                                "program-domain-check",
                                t("Check now"),
                                Variant::Tonal,
                            )
                            .when(busy, |d| d.opacity(0.5))
                            .on_click(move |_, _, cx| {
                                let _ = w2.update(cx, |this, cx| this.run(Then::Verify, cx));
                            }),
                        );
                    }
                    sec = sec.child(actions);
                }
                body = body.child(sec);
            }
        }
        if editable && (self.application.is_some() || can_apply) {
            let can_send = !busy
                && !self.target.is_empty()
                && self.authorized
                && self.statement.read(cx).value().trim().chars().count() >= 20
                && (self.program != "verified_server" || self.proven() || self.account_waits())
                && self.channel_ready(cx);
            let (w1, w2) = (weak.clone(), weak.clone());
            frame = frame
                .action(
                    Action::new(t("Save draft").into_owned())
                        .variant(ActionVariant::Secondary)
                        .disabled(busy || self.target.is_empty())
                        .on_click(move |_, cx| {
                            let _ = w1.update(cx, |this, cx| this.run(Then::Save, cx));
                        }),
                )
                .action(
                    Action::new(t("Send application").into_owned())
                        .disabled(!can_send)
                        .loading(busy)
                        .on_click(move |_, cx| {
                            let _ = w2.update(cx, |this, cx| this.run(Then::Send, cx));
                        }),
                );
        } else {
            frame = frame.action(Action::close());
        }
        let _ = window;
        frame.child(body)
    }
}

// ------------------------------------------------------------ ApplicationsSection

/// `ApplicationsSection`: where each application stands, with Continue
/// (a draft, or one the team asked more of) and Withdraw.
pub fn applications_section<V: 'static>(
    p: &Palette,
    state: &Entity<AppState>,
    applications: &[Value],
    changed: Changed,
    cx: &mut Context<V>,
) -> AnyElement {
    let now = chrono::Utc::now().timestamp_millis();
    let mut sec = section(t("Your applications").into_owned())
        .description(t("Reviews happen when a volunteer is free; there is no promised date. Only you and the reviewers see what you sent.").into_owned());
    for a in applications {
        let id = kit::s(a, "_id").to_owned();
        let program = kit::s(a, "program").to_owned();
        let status = kit::s(a, "status").to_owned();
        let tone = match status.as_str() {
            "Approved" => Some(p.accent),
            "Refused" | "MoreInfo" => Some(p.warning),
            _ => None,
        };
        let mut title = program_name(&program);
        if let Some(n) = a["target_name"]
            .as_str()
            .filter(|n| !n.is_empty() && program != "content_creator")
        {
            title = format!("{title} · {n}");
        }
        let mut lines: Vec<String> = vec![];
        if a["creator"].is_object() {
            lines.push(format!(
                "{} · {}",
                platform_name(
                    kit::s(&a["creator"], "platform"),
                    a["creator"]["platform_name"].as_str()
                ),
                kit::s(&a["creator"], "url")
            ));
        }
        for r in a["reasons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            lines.push(format!("• {}", reason(r)));
        }
        if let Some(n) = a["note"].as_str().filter(|n| !n.is_empty()) {
            lines.push(n.to_owned());
        }
        if status == "Ended" {
            let e = ended(kit::s(a, "end_reason"));
            if !e.is_empty() {
                lines.push(e);
            }
        }
        let mut meta: Vec<String> = vec![];
        if let Some(d) = kit::ms(&a["decided_at"]) {
            meta.push(tx("Decided {0}", &[&kit::long_date(d)]));
        } else if let Some(d) = kit::ms(&a["submitted_at"]) {
            meta.push(tx("Sent {0}", &[&kit::long_date(d)]));
        }
        let appeal_until = kit::ms(&a["appeal_until"]);
        if status == "Refused" && a["appeal"].is_null() && appeal_until.is_some_and(|u| u > now) {
            meta.push(tx(
                "You can appeal until {0}",
                &[&kit::long_date(appeal_until.unwrap_or(0))],
            ));
        }
        if status == "Refused"
            && let Some(r) = kit::ms(&a["reapply_after"])
        {
            meta.push(tx("Apply again from {0}", &[&kit::long_date(r)]));
        }
        match a["appeal"]["status"].as_str() {
            Some("Open") => meta.push(t("Appeal sent").into_owned()),
            Some("Upheld") => meta.push(t("Appeal accepted").into_owned()),
            Some(_) => meta.push(t("Appeal not accepted").into_owned()),
            None => {}
        }
        if status == "Approved"
            && let Some(r) = kit::ms(&a["next_review_at"])
        {
            meta.push(tx("Next check around {0}", &[&kit::long_date(r)]));
        }
        if !meta.is_empty() {
            lines.push(meta.join(" · "));
        }
        let mut controls = hrow().gap(px(8.));
        if matches!(status.as_str(), "Draft" | "MoreInfo") {
            let (st, a2, ch, program) =
                (state.clone(), a.clone(), changed.clone(), program.clone());
            let target = a["target_id"].as_str().map(str::to_owned);
            controls = controls.child(
                parts::button(
                    p,
                    SharedString::from(format!("app-go-{id}")),
                    t("Continue"),
                    Variant::Tonal,
                )
                .on_click(move |_, window, cx| {
                    open_program_dialog(
                        &st,
                        &program,
                        Some(a2.clone()),
                        target.clone(),
                        ch.clone(),
                        window,
                        cx,
                    );
                }),
            );
        }
        // `canAppeal`
        if status == "Refused" && a["appeal"].is_null() && appeal_until.is_some_and(|u| u > now) {
            let (st, ch, id2) = (state.clone(), changed.clone(), id.clone());
            controls = controls.child(
                parts::button(
                    p,
                    SharedString::from(format!("app-appeal-{id}")),
                    t("Appeal"),
                    Variant::Tonal,
                )
                .on_click(move |_, window, cx| {
                    open_appeal_dialog(&st, &id2, ch.clone(), window, cx);
                }),
            );
        }
        if matches!(
            status.as_str(),
            "Draft" | "Submitted" | "InReview" | "MoreInfo"
        ) {
            let (st, ch, id2) = (state.clone(), changed.clone(), id.clone());
            controls = controls.child(
                parts::button(
                    p,
                    SharedString::from(format!("app-off-{id}")),
                    t("Withdraw"),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| {
                    let Some(api) = st.read(cx).api.clone() else {
                        return;
                    };
                    let (ch, id2) = (ch.clone(), id2.clone());
                    cx.spawn(async move |cx| {
                        let _ = crate::runtime::run(async move {
                            api.badge_application_step(&id2, BadgeStep::Withdraw).await
                        })
                        .await;
                        cx.update(|cx| ch(cx));
                    })
                    .detach();
                }),
            );
        }
        let _ = cx;
        sec = sec.row(
            row(SharedString::from(format!("app-{id}")), title)
                .icon_el(super::my_badges::mark(badge_of(&program), 32., false))
                .title_extra(kit::pill(p, status_name(&status), tone))
                .description(lines.join("\n"))
                .control(controls),
        );
    }
    sec.render(p)
}

// ------------------------------------------------------------ AppealDialog

/// `AppealDialog`: one appeal against a refusal, with your reasons.
pub struct AppealDialog {
    state: Entity<AppState>,
    id: String,
    text: Entity<TextareaState>,
    busy: bool,
    error: Option<String>,
    changed: Changed,
}

pub fn open_appeal_dialog(
    state: &Entity<AppState>,
    id: &str,
    changed: Changed,
    window: &mut Window,
    cx: &mut App,
) {
    let (state, id) = (state.clone(), id.to_owned());
    let view = cx.new(|cx| {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(4, 10)
        });
        cx.subscribe(&text, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        AppealDialog {
            state,
            id,
            text,
            busy: false,
            error: None,
            changed,
        }
    });
    frame::open(window, cx, Size::Md, false, view);
}

impl AppealDialog {
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text: String = self.text.read(cx).value().chars().take(2000).collect();
        let id = self.id.clone();
        self.busy = true;
        self.error = None;
        crate::ui::modals::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.appeal_badge_application(&id, &text).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        (this.changed)(cx);
                        frame::close(window, cx);
                    }
                    Err(e) => this.error = Some(error_text(e)),
                }
                cx.notify();
            },
        );
        cx.notify();
    }
}

impl Render for AppealDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let ok = !self.busy && self.text.read(cx).value().trim().chars().count() >= 20;
        let w = cx.entity().downgrade();
        Frame::new("appeal-dialog")
            .title(t("Appeal the decision").into_owned())
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::new(t("Send appeal").into_owned()).disabled(!ok).loading(self.busy).on_click(move |window, cx| {
                let _ = w.update(cx, |this, cx| this.send(window, cx));
            }))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .child(hint(&p, t("You can appeal once. Say what the team missed or what changed; a person reads it.").into_owned()))
                    .child(labelled(&p, t("Your appeal").into_owned(), crate::ui::kit::text_field::textarea_field(("area", (&self.text).entity_id()), &self.text, crate::ui::kit::text_field::FieldLook::default().height(80.), window, cx), true, false)),
            )
    }
}
