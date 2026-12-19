//! (lane dmove) Canned data for the page's dev commands (`dmove <step>`):
//! every screen can be checked without Discord. Shaped like the backend's
//! mock (`util/discord_move/mock.rs`). Nothing is sent while it shows.

use gpui::Context;
use serde_json::json;
use zrzur_core::types::discord_move::{DiscordAnnounceChannel, DiscordMove, DiscordMoveLink};

use super::flow::{MovePage, Stage};

pub const MOVE_ID: &str = "01JFDEMO0000000000000000";
pub const BOT_URL: &str = "https://discord.com/oauth2/authorize?client_id=0&scope=bot";

pub fn link() -> DiscordMoveLink {
    serde_json::from_value(json!({
        "discord_user": { "id": "800000000000000001", "name": "maher" },
        "guilds": [
            { "id": "900000000000000001", "name": "Zrzur Lounge", "icon_url": null, "role": "owner" },
            { "id": "900000000000000003", "name": "مجتمع الألعاب", "icon_url": null, "role": "admin" },
            { "id": "900000000000000005", "name": "Pixel Art Club", "icon_url": null, "role": "owner" }
        ],
        "hidden": 12
    }))
    .unwrap_or_default()
}

fn preview() -> serde_json::Value {
    json!({
        "name": "Zrzur Lounge",
        "structure": { "roles": [
            { "key": "r910000000000000001", "colour": "#e74c3c" },
            { "key": "r910000000000000002", "colour": "#3498db" },
            { "key": "r910000000000000003", "colour": "#2ecc71" },
            { "key": "r910000000000000005", "colour": "#f1c40f" }
        ] },
        "report": { "categories": 3, "channels": 9, "roles": 4, "skipped_channels": [], "unmatched_permissions": ["x", "y"] },
        "groups": {
            "channels": { "count": 9, "items": [
                { "id": "c920000000000000002", "name": "rules", "kind": "text" },
                { "id": "c920000000000000008", "name": "announcements", "kind": "announcement" },
                { "id": "c920000000000000003", "name": "general", "kind": "text" },
                { "id": "c920000000000000009", "name": "عام", "kind": "text" },
                { "id": "c920000000000000004", "name": "staff", "kind": "text" },
                { "id": "c920000000000000007", "name": "help-forum", "kind": "forum" },
                { "id": "c920000000000000005", "name": "Lounge", "kind": "voice" },
                { "id": "c920000000000000006", "name": "Stage", "kind": "stage" },
                { "id": "c920000000000000010", "name": "Music", "kind": "voice" }
            ] },
            "roles": { "count": 4, "items": [
                { "id": "r910000000000000001", "name": "Admin", "held_back": true },
                { "id": "r910000000000000002", "name": "Mods", "held_back": true },
                { "id": "r910000000000000003", "name": "Members" },
                { "id": "r910000000000000005", "name": "مبدعون" }
            ] },
            "emoji": { "count": 120, "fits": 100, "items": [
                { "id": "930000000000000001", "name": "wave", "kind": "still" },
                { "id": "930000000000000002", "name": "party", "kind": "animated" },
                { "id": "930000000000000003", "name": "zrzur", "kind": "still" }
            ] },
            "stickers": { "count": 3, "fits": 3, "items": [
                { "id": "940000000000000001", "name": "hello", "kind": "png" },
                { "id": "940000000000000003", "name": "gg", "kind": "gif" }
            ] },
            "look": { "icon": true, "banner": true, "description": true },
            "welcome": { "rules_channel": "c920000000000000002", "welcome_screen": true, "onboarding_questions": 2 },
            "safety": { "automod_rules": 3, "read": true },
            "events": { "count": 2, "items": [
                { "id": "950000000000000001", "name": "Game night", "starts_at": "2026-12-20T19:00:00Z" },
                { "id": "950000000000000002", "name": "ليلة الأفلام", "starts_at": "2026-12-27T19:00:00Z" }
            ] }
        },
        "warnings": ["emoji_over_limit", "lottie_stickers_skipped", "stage_channels_as_voice", "member_overwrites_dropped", "held_back_roles"]
    })
}

pub fn a_move(state: &str) -> Option<DiscordMove> {
    let mut v = json!({
        "_id": MOVE_ID,
        "guild_id": "900000000000000001",
        "guild_name": "Zrzur Lounge",
        "role": "owner",
        "manage_server": true,
        "state": state,
        "progress": { "done": 0, "total": 0 },
        "bot_in_guild": state != "awaiting_bot",
    });
    match state {
        "reading" => {
            v["phase"] = json!("channels");
            v["progress"] = json!({ "done": 5, "total": 9 });
        }
        "preview_ready" => v["preview"] = preview(),
        "building" => {
            v["phase"] = json!("emoji");
            v["progress"] = json!({ "done": 37, "total": 100 });
            v["preview"] = preview();
        }
        "failed" => {
            v["phase"] = json!("stickers");
            v["error"] = json!({ "code": "rate_limited", "resumable": true });
        }
        "announcing" | "done" => {
            v["server"] = json!("01JFDEMOSERVER00000000000");
            v["preview"] = preview();
            v["result"] = json!({
                "server": "01JFDEMOSERVER00000000000", "emoji": 98, "stickers": 2, "events": 2, "automod_rules": 3,
                "skipped": [
                    { "kind": "emoji", "id": "930000000000000099", "name": "huge_dance", "reason": "too_large" },
                    { "kind": "sticker", "id": "940000000000000002", "name": "spin", "reason": "over_limit" }
                ]
            });
        }
        _ => {}
    }
    serde_json::from_value(v).ok()
}

pub fn channels() -> Vec<DiscordAnnounceChannel> {
    serde_json::from_value(json!([
        { "id": "920000000000000008", "name": "announcements", "kind": "announcement", "category": "Info" },
        { "id": "920000000000000003", "name": "general", "kind": "text", "category": "Chat" },
        { "id": "920000000000000009", "name": "عام", "kind": "text", "category": null }
    ]))
    .unwrap_or_default()
}

/// `dmove <step>`: intro, pick, pick-none, bot, reading, preview, building,
/// failed, announce, done, cancelled
pub fn stage(page: &mut MovePage, step: &str, cx: &mut Context<MovePage>) {
    page.demo = true;
    page.failure = None;
    page.notice = None;
    page.busy = false;
    page.open = None;
    page.mv = None;
    page.choices = None;
    page.posted_in = None;
    page.channels = None;
    match step {
        "intro" => page.stage = Stage::Intro,
        "pick" | "pick-none" => {
            let mut l = link();
            if step == "pick-none" {
                l.guilds.clear();
            }
            page.link = Some(l);
            page.stage = Stage::Pick;
        }
        _ => {
            let state = match step {
                "bot" => "awaiting_bot",
                "reading" => "reading",
                "preview" => "preview_ready",
                "building" => "building",
                "failed" => "failed",
                "announce" => "announcing",
                "done" => "done",
                "cancelled" => "cancelled",
                _ => return,
            };
            page.link = Some(link());
            page.pending = Some((MOVE_ID.into(), BOT_URL.into()));
            if step == "done" {
                page.posted_in = Some("announcements".into());
                page.invite = Some(crate::ui::modals::invite_link("zrzurLounge"));
            }
            if let Some(m) = a_move(state) {
                page.show_move(m, cx);
            }
        }
    }
}

/// `dmove open <group>`
pub fn group_key(arg: &str) -> Option<&'static str> {
    ["channels", "roles"].into_iter().find(|k| *k == arg)
}
