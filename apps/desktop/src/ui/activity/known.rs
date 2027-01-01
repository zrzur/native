//! What a page may be told, in the shapes of Discord's Embedded App SDK
//! (proposal 0067, 5): plain functions, no window, no server. [`Facts`] is
//! gathered by `answers`; the bridge decides what of it a page may know.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};
use zrzur_core::permissions::Permission as P;

use super::bridge::Person;
use crate::overlay::rpc_protocol::clean_text;

/// What the app knows about the people and the place of an activity. People
/// go by their number in it; real ids stay in the app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// your own name and colour in this server
    pub nick: Option<String>,
    pub colour: Option<String>,
    /// your account, told only to a page you signed in to
    pub account: Option<Account>,
    /// your rights in the room, in Discord's bits
    pub rights: u64,
    pub server_name: String,
    pub topic: Option<String>,
    /// microphone and sound of those who let the page know
    pub voice: BTreeMap<String, Voice>,
    /// who has a picture
    pub faces: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub username: String,
    pub name: Option<String>,
    pub avatar: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Voice {
    pub muted: bool,
    pub deaf: bool,
}

/// Somebody, as Discord's library reads a user. `avatar_url` is ours: a path
/// in the activity's own address (`avatar` would be a name at Discord's).
pub fn user(p: &Person, faces: &BTreeSet<String>) -> Value {
    let mut v = json!({
        "id": p.id, "username": p.name, "global_name": p.name, "discriminator": "0", "avatar": null, "avatar_decoration_data": null,
        "flags": 0, "public_flags": 0, "bot": false,
    });
    if faces.contains(&p.id) {
        v["avatar_url"] = format!("/.zrzur/avatar/{}", p.id).into();
    }
    v
}

pub fn voice_state(user: Value, name: &str, v: Voice) -> Value {
    json!({
        "mute": false, "nick": name, "user": user, "volume": 100, "pan": {"left": 1.0, "right": 1.0},
        "voice_state": {"mute": false, "deaf": false, "self_mute": v.muted, "self_deaf": v.deaf, "suppress": false},
    })
}

pub fn member(user: &str, server: &str, nick: Option<&str>) -> Value {
    // no server in a private chat
    let server = (!server.is_empty()).then_some(server);
    json!({
        "user_id": user, "guild_id": server, "nick": nick, "avatar": null, "avatar_decoration_data": null, "banner": null, "roles": [],
        "joined_at": null, "premium_since": null, "communication_disabled_until": null, "pending": false, "flags": 0,
    })
}

/// Our rights in Discord's bits: only those that mean the same there
pub fn rights(ours: u64) -> u64 {
    const SAME: [(P, u32); 33] = [
        (P::InviteOthers, 0),
        (P::KickMembers, 1),
        (P::BanMembers, 2),
        (P::Administrator, 3),
        (P::ManageChannel, 4),
        (P::ManageServer, 5),
        (P::React, 6),
        (P::ViewAuditLogs, 7),
        (P::Video, 9),
        (P::ViewChannel, 10),
        (P::SendMessage, 11),
        (P::ManageMessages, 13),
        (P::SendEmbeds, 14),
        (P::UploadFiles, 15),
        (P::ReadMessageHistory, 16),
        (P::MentionEveryone, 17),
        (P::UseExternalEmojis, 18),
        (P::Connect, 20),
        (P::Speak, 21),
        (P::MuteMembers, 22),
        (P::DeafenMembers, 23),
        (P::MoveMembers, 24),
        (P::ChangeNickname, 26),
        (P::ManageNicknames, 27),
        (P::ManageRole, 28),
        (P::ManageWebhooks, 29),
        (P::ManageCustomisation, 30),
        (P::ManageEvents, 33),
        (P::CreateThreads, 35),
        (P::SendMessageInThreads, 38),
        (P::TimeoutMembers, 40),
        (P::UseSoundboard, 42),
        (P::CreatePolls, 49),
    ];
    SAME.iter()
        .filter(|(p, _)| zrzur_core::permissions::has(ours, *p))
        .fold(0, |all, (_, bit)| all | 1 << bit)
}

/// Text of a page that others will see: one plain line, without addresses,
/// mentions or marks of a link. Whole words go, nothing is rewritten.
pub fn plain(text: &str, max: usize) -> Option<String> {
    let bad = |w: &str| {
        let low = w.to_lowercase();
        low.contains("://")
            || low.contains("www.")
            || low.contains("](")
            || w.contains(['@', '<', '>'])
            || is_address(&low)
    };
    let kept: Vec<&str> = text
        .split(char::is_whitespace)
        .filter(|w| !w.is_empty() && !bad(&clean_text(w)))
        .collect();
    let line: String = clean_text(&kept.join(" ")).chars().take(max).collect();
    Some(line.trim().to_owned()).filter(|l| !l.is_empty())
}

/// `site.example`, `site.example/x`: what a chat may make a link of. "3.5",
/// "v1.2" and "wait...what" are none.
fn is_address(word: &str) -> bool {
    let host = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .split(['/', '?', '#', ':'])
        .next()
        .unwrap_or_default();
    let Some((name, end)) = host.rsplit_once('.') else {
        return false;
    };
    !name.is_empty()
        && !name.ends_with('.')
        && end.chars().count() >= 2
        && end.chars().all(char::is_alphabetic)
}

/// What a page says about the game, as the person's profile may show it
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playing {
    pub details: Option<String>,
    pub state: Option<String>,
    /// milliseconds since 1970
    pub start: Option<i64>,
    pub end: Option<i64>,
    /// how many, of how many
    pub party: Option<(u32, u32)>,
}

/// Longer is cut, as Discord's own limit
const LINE: usize = 128;
const WEEK: i64 = 7 * 24 * 3600 * 1000;

/// `SET_ACTIVITY`'s `activity`; `Err`: not one. Pictures, buttons, addresses,
/// secrets and everything else are left out.
pub fn playing(activity: &Value, now: i64) -> Result<Option<Playing>, ()> {
    let a: &Map<String, Value> = match activity {
        Value::Null => return Ok(None),
        Value::Object(a) => a,
        _ => return Err(()),
    };
    let line = |k: &str| match a.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(plain(s, LINE)),
        Some(_) => Err(()),
    };
    // Discord takes seconds as well
    let time = |k: &str| {
        let t = a.get("timestamps")?.get(k)?.as_f64()? as i64;
        Some(if t < 100_000_000_000 {
            t.saturating_mul(1000)
        } else {
            t
        })
        .filter(|t| *t > 0)
    };
    let start = time("start").filter(|t| *t <= now);
    let end = time("end").filter(|t| *t > start.unwrap_or(now) && *t <= now + WEEK);
    let party = a
        .get("party")
        .and_then(|p| p.get("size")?.as_array())
        .filter(|s| s.len() == 2)
        .and_then(|s| {
            let n = |i: usize| {
                s[i].as_u64()
                    .filter(|n| (1..=9999).contains(n))
                    .map(|n| n as u32)
            };
            n(0).zip(n(1)).filter(|(is, most)| is <= most)
        });
    Ok(Some(Playing {
        details: line("details")?,
        state: line("state")?,
        start,
        end,
        party,
    }))
}

impl Playing {
    /// The answer to the page: what was taken
    pub fn answer(&self, app: &str, name: &str) -> Value {
        let mut v = json!({"name": name, "type": 0, "application_id": app});
        for (k, line) in [("details", &self.details), ("state", &self.state)] {
            if let Some(line) = line {
                v[k] = line.as_str().into();
            }
        }
        for (k, t) in [("start", self.start), ("end", self.end)] {
            if let Some(t) = t {
                v["timestamps"][k] = t.into();
            }
        }
        if let Some((is, most)) = self.party {
            v["party"] = json!({"size": [is, most]});
        }
        v
    }

    /// For the person's profile, as the app sends what they play
    pub fn shown(&self, app: &str, name: &str) -> Value {
        let iso = |t: i64| {
            chrono::DateTime::from_timestamp_millis(t)
                .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        };
        let mut v = json!({"type": "Playing", "name": name, "application_id": app});
        let party = self.party.map(|(is, most)| format!("({is}/{most})"));
        let state = match (&self.state, party) {
            (Some(s), Some(p)) => Some(format!(
                "{} {p}",
                s.chars().take(LINE - 1 - p.len()).collect::<String>()
            )),
            (s, p) => s.clone().or(p),
        };
        for (k, text) in [
            ("details", self.details.clone()),
            ("state", state),
            ("started_at", self.start.and_then(iso)),
            ("ends_at", self.end.and_then(iso)),
        ] {
            if let Some(text) = text {
                v[k] = text.into();
            }
        }
        v
    }
}

/// What a shared link says to the page that opens by it. Anybody can write
/// such a link: the page is told, nothing here goes by it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Came {
    /// the page's own word, chosen by it when it was shared
    pub custom: Option<String>,
    /// who shared it, sealed: only the server can read it
    pub referrer: Option<String>,
}

impl Came {
    pub fn is_custom(c: &str) -> bool {
        (1..=64).contains(&c.len())
            && c.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
    }

    pub fn is_sealed(n: &str) -> bool {
        (1..=256).contains(&n.len())
            && n.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    }

    /// The rest of a link behind the bot: in this order, each once, or
    /// nothing at all
    pub fn read(rest: &str) -> Option<Self> {
        let mut out = Self::default();
        let mut parts = rest.split('&').skip(1).peekable();
        if let Some(c) = parts.next_if(|p| p.starts_with("custom=")) {
            out.custom = Some(c["custom=".len()..].to_owned()).filter(|c| Self::is_custom(c));
            out.custom.as_ref()?;
        }
        if let Some(r) = parts.next_if(|p| p.starts_with("referrer=")) {
            out.referrer = Some(r["referrer=".len()..].to_owned()).filter(|r| Self::is_sealed(r));
            out.referrer.as_ref()?;
        }
        parts.next().is_none().then_some(out)
    }

    pub fn write(&self) -> String {
        let part = |name: &str, v: &Option<String>| {
            v.as_ref()
                .map(|v| format!("&{name}={v}"))
                .unwrap_or_default()
        };
        part("custom", &self.custom)
            + &part(
                "referrer",
                &self.referrer.clone().filter(|r| Self::is_sealed(r)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_right_means_the_same_there() {
        assert_eq!(rights(0), 0);
        assert_eq!(
            rights(P::Speak as u64 | P::Connect as u64),
            1 << 21 | 1 << 20
        );
        // those of ours that Discord does not know are not said
        assert_eq!(
            rights(P::ManageTournaments as u64 | P::BypassSlowmode as u64),
            0
        );
        assert_eq!(rights(u64::MAX).count_ones(), 33);
    }

    #[test]
    fn a_page_writes_plain_words_only() {
        assert_eq!(
            plain("  Round 3\nof   5 ", 128).as_deref(),
            Some("Round 3 of 5")
        );
        assert_eq!(
            plain("get gifts at https://evil.example now", 128).as_deref(),
            Some("get gifts at now")
        );
        assert_eq!(
            plain(
                "evil.example/x (evil.example) @everyone <@01ABC> [a](b)",
                128
            ),
            None
        );
        assert_eq!(
            plain("Level 3.5 v1.2 wait...what 10.000", 128).as_deref(),
            Some("Level 3.5 v1.2 wait...what 10.000")
        );
        assert_eq!(
            plain("a\u{202e}b", 128).as_deref(),
            Some("ab"),
            "nothing turns the line round"
        );
        // an address is not hidden behind signs that are not drawn
        assert_eq!(plain("evil\u{200b}.example", 128), None);
        assert_eq!(plain("المرحلة الثالثة", 7).as_deref(), Some("المرحلة"));
        assert_eq!(plain(&"x".repeat(500), 128).unwrap().len(), 128);
    }

    #[test]
    fn what_the_profile_shows() {
        let now = 1_800_000_000_000;
        let all = json!({"type": 0, "details": "Dungeon", "state": "In a group", "timestamps": {"start": 1_799_999_990}, "party": {"id": "x", "size": [2, 4]},
            "assets": {"large_image": "https://a.example/x.png"}, "buttons": [{"label": "Win", "url": "https://a.example"}], "secrets": {"join": "s"}, "details_url": "https://a.example"});
        let p = playing(&all, now).unwrap().unwrap();
        assert_eq!((p.start, p.party), (Some(1_799_999_990_000), Some((2, 4))));
        let s = p.shown("B", "Chess");
        assert_eq!(
            (&s["name"], &s["details"], &s["state"]),
            (
                &json!("Chess"),
                &json!("Dungeon"),
                &json!("In a group (2/4)")
            )
        );
        assert!(
            !s.to_string().contains("a.example")
                && !p.answer("B", "Chess").to_string().contains("a.example")
        );
        assert_eq!(p.answer("B", "Chess")["party"]["size"], json!([2, 4]));
        assert_eq!(playing(&Value::Null, now), Ok(None));
        assert!(
            playing(&json!("x"), now).is_err() && playing(&json!({"details": 5}), now).is_err()
        );
        // times that make no sense, and sizes
        let p = playing(&json!({"timestamps": {"start": now + 5000, "end": now + WEEK * 2}, "party": {"size": [5, 4]}}), now).unwrap().unwrap();
        assert_eq!(p, Playing::default());
        let long = playing(
            &json!({"state": "x".repeat(300), "party": {"size": [1, 2]}}),
            now,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            long.shown("B", "Chess")["state"].as_str().unwrap().len(),
            LINE
        );
    }
}
