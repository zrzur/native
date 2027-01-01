//! What an activity must be, in plain functions: the server's rules
//! (`change_room_app`, `clean_target`), said before anything is sent. The
//! server checks all of it again.

use url::{Host, Url};
use zrzur_core::room_app::{
    DataRoomApp, RoomApp, RoomAppMapping, RoomAppPermission, RoomAppPlace, RoomAppPlatform,
    RoomAppState,
};
use zrzur_i18n::{t, t_args};

pub const MAX_ADDRESSES: usize = 10;
pub const MAX_TESTERS: usize = 10;
pub const MAX_PEOPLE: i32 = 99;
pub const MAX_DEVELOPER: usize = 64;
pub const MAX_DESCRIPTION: usize = 200;
pub const MAX_REASON: usize = 120;

pub const PERMISSIONS: [RoomAppPermission; 4] = [
    RoomAppPermission::VoiceRead,
    RoomAppPermission::PlaceRead,
    RoomAppPermission::PresenceWrite,
    RoomAppPermission::FriendsRead,
];

fn plain_path(path: &str) -> bool {
    path.split('/').skip(1).all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~'))
            && !part.bytes().all(|b| b == b'.')
    })
}

/// The host of an address as somebody typed it: https, a name, a folder.
/// `local`: this computer is allowed too (the test address).
pub fn host_of(raw: &str, local: bool) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains(['\\', '%', '?', '#', '@']) {
        return None;
    }
    let full = if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    };
    let written = full.split_once("://")?.1;
    let written = written
        .find('/')
        .map_or("", |at| &written[at..])
        .trim_end_matches('/');
    let url = Url::parse(&full).ok()?;
    let host = match url.host()? {
        Host::Domain(name) => name.trim_end_matches('.').to_ascii_lowercase(),
        Host::Ipv4(ip) if ip.is_loopback() => "127.0.0.1".to_owned(),
        _ => return None,
    };
    let here = is_local(&host);
    let good = if here {
        local && matches!(url.scheme(), "http" | "https")
    } else {
        url.scheme() == "https" && url.port().is_none() && host.contains('.')
    };
    let file = written
        .rsplit('/')
        .next()
        .is_some_and(|last| last.contains('.'));
    (good && plain_path(written) && !file).then_some(host)
}

pub fn is_local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1")
}

/// A path in the activity's own address, or `None`
pub fn prefix_of(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw == "/" {
        return Some("/".into());
    }
    let path = raw.trim_end_matches('/');
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    let first = path[1..].split('/').next()?;
    (path.len() <= 100 && plain_path(&path) && !first.starts_with('.')).then_some(path)
}

/// The seven steps of the card
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    About,
    Sort,
    Address,
    Places,
    Asks,
    Looks,
    Try,
}

pub const STEPS: [Step; 7] = [
    Step::About,
    Step::Sort,
    Step::Address,
    Step::Places,
    Step::Asks,
    Step::Looks,
    Step::Try,
];

/// What is wrong, and in which step it can be put right
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub step: Step,
    pub text: String,
}

fn at(step: Step, text: String) -> Problem {
    Problem { step, text }
}

/// The server's word for what is wrong, in the person's language
pub fn told(what: &str) -> Option<Problem> {
    Some(match what {
        "developer" => at(Step::About, t("This developer name can't be used.").into_owned()),
        "description" => at(Step::About, t("The line about it can't be used as it is.").into_owned()),
        "target" => at(Step::Address, bad_address()),
        "prefix" => at(Step::Address, t("A path is used twice or can't be used.").into_owned()),
        "no_root_mapping" => at(Step::Address, t("Enter the address of your page.").into_owned()),
        "too_many_mappings" => at(Step::Address, t_args("At most {0} addresses.", &[("0", (MAX_ADDRESSES as i64).into())])),
        "colour" => at(Step::Looks, t("This colour can't be used.").into_owned()),
        "duration" => at(Step::Looks, t("The preview can be 15 seconds long at most.").into_owned()),
        "resolution" => at(Step::Looks, t("The size of the preview does not fit: a picture at least 1280 × 720, a video 640 to 1920 pixels wide.").into_owned()),
        "video" | "video_slow" => at(Step::Looks, t("This video can't be used. Try an MP4 or WebM file.").into_owned()),
        "preview" => at(Step::Looks, t("This preview can't be used.").into_owned()),
        "kind" => at(Step::Sort, t("Choose what kind of activity it is.").into_owned()),
        "tags" => at(Step::Sort, t_args("At most {0} words.", &[("0", (super::words::MAX_TAGS as i64).into())])),
        "min_people" | "max_people" | "platforms" | "places" => at(Step::Places, t("Choose at least one place, and 1 to 99 people.").into_owned()),
        "permissions" | "reason" => at(Step::Asks, t("Say in one line why your activity asks for this.").into_owned()),
        "testers" => at(Step::Try, t_args("At most {0} testers.", &[("0", (MAX_TESTERS as i64).into())])),
        "unproved_hosts" => at(Step::Try, t("Prove first that the addresses are yours.").into_owned()),
        "cover_size" => at(Step::Looks, t("The cover has to be a picture of at least 1280 × 720.").into_owned()),
        "cover_gone" | "preview_gone" | "icon_gone" => at(Step::Looks, t("The upload is no longer there. Choose the picture again.").into_owned()),
        "changed_meanwhile" => at(Step::About, t("It was changed somewhere else at the same moment. Open it again and repeat your change.").into_owned()),
        "host" => at(Step::Try, t("This address is not one of your activity. Save it there first.").into_owned()),
        "terms_of_service_url" | "privacy_policy_url" | "support_url" => at(Step::About, t("Add the pages with your terms, about privacy and for support.").into_owned()),
        "link_title" => at(Step::About, t("Give the link a title of one line, 60 letters at most.").into_owned()),
        "link_description" => at(Step::About, t("The line about it can't be used as it is.").into_owned()),
        "link_picture" => at(Step::Looks, t("The picture has to be at least 640 × 360.").into_owned()),
        "custom_id" => at(Step::About, t("The custom_id can only have letters from A to Z, digits and . _ ~ -").into_owned()),
        "too_many_links" => at(Step::About, t("There are too many links. Delete one you don't need any more.").into_owned()),
        "bot_off" => at(Step::About, t("This bot is switched off or suspended. The message from Zrzur says why.").into_owned()),
        "nothing_new" | "new_look" => at(Step::About, t("There is nothing new to look at. Change something first, or the bot's name or picture.").into_owned()),
        "state" => at(Step::About, t("Let testers in first.").into_owned()),
        "proof_not_found" => at(Step::Try, t("The proof was not found there yet. A new DNS record can take a while.").into_owned()),
        _ => return None,
    })
}

/// Where Zrzur does not run on this computer it cannot reach a page here
pub fn needs_public() -> std::borrow::Cow<'static, str> {
    t(
        "Needs a public https address. To try it on your own computer first, use the test room from the SDK.",
    )
}

pub fn bad_address() -> String {
    t("Use an https address of a folder, for example https://draw.example.com.").into_owned()
}

/// What is wrong with an address [`host_of`] does not take, and what to
/// write instead
pub fn why_bad(raw: &str, local: bool) -> String {
    let raw = raw.trim();
    let (scheme, rest) = raw.split_once("://").unwrap_or(("https", raw));
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    let name = name.to_ascii_lowercase();
    let here = is_local(&name) || name.ends_with(".localhost");
    if here && !local {
        needs_public().into_owned()
    } else if !here && scheme.eq_ignore_ascii_case("http") {
        t("This address starts with http://. Your server needs https.").into_owned()
    } else if !here
        && (host.starts_with('[')
            || !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
    {
        t("This is an IP address. Use a name with a certificate, like draw.example.com.")
            .into_owned()
    } else if !here && !port.is_empty() && port != "443" {
        t("Leave out the port. Zrzur reaches your server only at the usual one of https, 443.")
            .into_owned()
    } else if path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .is_some_and(|last| last.contains('.') && !last.contains(['?', '#']))
    {
        t("Leave out the file at the end. The folder it is in is enough.").into_owned()
    } else {
        bad_address()
    }
}

/// `#rrggbb`, as the server takes it
pub fn colour_of(raw: &str) -> Option<String> {
    let hex = raw.trim().trim_start_matches('#').to_ascii_lowercase();
    (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("#{hex}"))
}

/// What the card holds
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub data: DataRoomApp,
}

impl Draft {
    /// The stored one, or a new one named after its maker
    pub fn of(app: Option<&RoomApp>, developer: &str) -> Self {
        let Some(a) = app else {
            return Self {
                data: DataRoomApp {
                    state: None,
                    developer: developer.chars().take(MAX_DEVELOPER).collect(),
                    description: String::new(),
                    cover: None,
                    max_people: 8,
                    mappings: vec![RoomAppMapping {
                        prefix: "/".into(),
                        target: String::new(),
                    }],
                    test_target: None,
                    testers: vec![],
                    platforms: vec![RoomAppPlatform::Desktop],
                    places: vec![RoomAppPlace::Voice],
                    orientation: Default::default(),
                    permissions: vec![],
                    age: Default::default(),
                    colour: None,
                    preview: None,
                    kind: None,
                    tags: vec![],
                    min_people: None,
                    purchases: false,
                },
            };
        };
        let mut mappings = a.mappings.clone();
        // the page itself is always the first
        mappings.sort_by_key(|m| m.prefix != "/");
        if mappings.first().is_none_or(|m| m.prefix != "/") {
            mappings.insert(
                0,
                RoomAppMapping {
                    prefix: "/".into(),
                    target: String::new(),
                },
            );
        }
        Self {
            data: DataRoomApp {
                state: None,
                developer: a.developer.clone(),
                description: a.description.clone(),
                cover: cover_id(a),
                max_people: a.max_people.clamp(1, MAX_PEOPLE),
                mappings,
                test_target: a.test_target.clone(),
                testers: a.testers.clone(),
                platforms: a.platforms.clone(),
                // other places were chosen elsewhere: they stay
                places: if a.places.is_empty() {
                    vec![RoomAppPlace::Voice]
                } else {
                    a.places.clone()
                },
                orientation: a.orientation,
                permissions: a.permissions.clone(),
                age: a.age,
                colour: a.colour.clone(),
                preview: file_id(a.preview.as_ref()),
                kind: a.kind.clone(),
                tags: a.tags.clone(),
                min_people: a.min_people,
                purchases: a.purchases,
            },
        }
    }

    /// The first thing wrong in this step
    pub fn wrong(&self, step: Step, local: bool) -> Option<Problem> {
        let d = &self.data;
        match step {
            Step::About => {
                if d.developer.trim().is_empty() {
                    return Some(at(step, t("Enter who makes it.").into_owned()));
                }
                (d.developer.chars().count() > MAX_DEVELOPER
                    || d.description.chars().count() > MAX_DESCRIPTION)
                    .then(|| at(step, t("This text is too long.").into_owned()))
            }
            Step::Address => {
                let page = d
                    .mappings
                    .first()
                    .map(|m| m.target.as_str())
                    .unwrap_or_default();
                if page.trim().is_empty() {
                    return told("no_root_mapping");
                }
                if let Some(bad) = d
                    .mappings
                    .iter()
                    .find(|m| host_of(&m.target, local).is_none())
                {
                    return Some(at(step, why_bad(&bad.target, local)));
                }
                let mut seen = vec![];
                for m in &d.mappings {
                    match prefix_of(&m.prefix) {
                        Some(p) if !seen.contains(&p) => seen.push(p),
                        _ => return told("prefix"),
                    }
                }
                None
            }
            Step::Places => (d.platforms.is_empty()
                || d.places.is_empty()
                || !(1..=MAX_PEOPLE).contains(&d.max_people))
            .then(|| told("places"))
            .flatten(),
            Step::Asks => d
                .permissions
                .iter()
                .any(|p| p.reason.trim().is_empty() || p.reason.chars().count() > MAX_REASON)
                .then(|| told("reason"))
                .flatten(),
            Step::Sort => None,
            Step::Looks => d
                .colour
                .as_ref()
                .is_some_and(|c| colour_of(c).is_none())
                .then(|| told("colour"))
                .flatten(),
            Step::Try => d
                .test_target
                .as_ref()
                .is_some_and(|x| host_of(x, local).is_none())
                .then(|| {
                    at(
                        step,
                        if local {
                            t("Use an https address, or http://localhost with its port.")
                        } else {
                            needs_public()
                        }
                        .into_owned(),
                    )
                }),
        }
    }

    /// The first thing wrong up to and with this step
    pub fn wrong_until(&self, step: Step, local: bool) -> Option<Problem> {
        STEPS
            .iter()
            .take_while(|s| **s as usize <= step as usize)
            .find_map(|s| self.wrong(*s, local))
    }

    /// As it is sent: trimmed, paths with their slash
    pub fn sent(&self) -> DataRoomApp {
        let mut d = self.data.clone();
        d.developer = d.developer.trim().to_owned();
        d.description = d.description.trim().to_owned();
        for m in &mut d.mappings {
            m.target = m.target.trim().to_owned();
            if let Some(p) = prefix_of(&m.prefix) {
                m.prefix = p;
            }
        }
        for p in &mut d.permissions {
            p.reason = p.reason.trim().to_owned();
        }
        d.colour = d.colour.and_then(|c| colour_of(&c));
        d.min_people = d
            .min_people
            .map(|n| n.clamp(1, d.max_people.max(1)))
            .filter(|n| *n > 1);
        d.test_target = d
            .test_target
            .map(|x| x.trim().to_owned())
            .filter(|x| !x.is_empty());
        d
    }
}

pub fn cover_id(a: &RoomApp) -> Option<String> {
    file_id(a.cover.as_ref())
}

pub fn file_id(file: Option<&serde_json::Value>) -> Option<String> {
    file?.get("_id")?.as_str().map(str::to_owned)
}

/// A saved change that takes a published activity back to its testers
pub fn needs_review_again(old: &RoomApp, new: &DataRoomApp) -> bool {
    let public = matches!(old.state, RoomAppState::Review | RoomAppState::Published);
    let mut before = old.mappings.clone();
    let mut now = new.mappings.clone();
    before.sort_by(|a, b| a.prefix.cmp(&b.prefix));
    now.sort_by(|a, b| a.prefix.cmp(&b.prefix));
    public
        && (before != now
            || old.places != new.places
            || old.description != new.description
            || cover_id(old) != new.cover
            || old.permissions != new.permissions
            || old.age != new.age
            || old.developer != new.developer
            || (&old.colour, &old.kind, &old.tags) != (&new.colour, &new.kind, &new.tags)
            || file_id(old.preview.as_ref()) != new.preview
            || old.min_people.unwrap_or(1) != new.min_people.unwrap_or(1)
            || old.purchases != new.purchases)
}

/// Before the review: what is there and what is missing
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Proof,
    Kind,
    Terms,
    Privacy,
    Support,
    Cover,
    Description,
}

pub fn needs(
    app: &RoomApp,
    unproved: &[String],
    terms: &str,
    privacy: &str,
    support: &str,
) -> Vec<(Need, bool)> {
    vec![
        (Need::Proof, unproved.is_empty()),
        (Need::Description, !app.description.trim().is_empty()),
        (Need::Kind, app.kind.is_some()),
        (Need::Cover, app.cover.is_some()),
        (Need::Terms, !terms.trim().is_empty()),
        (Need::Privacy, !privacy.trim().is_empty()),
        (Need::Support, !support.trim().is_empty()),
    ]
}

/// What the person has to be asked: nothing new, no card. `None`: the list
/// is what the card shows.
pub fn asks_new(wanted: &[RoomAppPermission], answered: Option<&[RoomAppPermission]>) -> bool {
    answered.is_none_or(|a| wanted.iter().any(|p| !a.contains(p)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zrzur_core::room_app::RoomAppPermissionAsk;

    fn draft(target: &str) -> Draft {
        let mut d = Draft::of(None, "Bird Games");
        d.data.mappings[0].target = target.into();
        d
    }

    #[test]
    fn addresses() {
        for (raw, host) in [
            ("https://draw.example.com", "draw.example.com"),
            ("Draw.Example.com/v1/", "draw.example.com"),
        ] {
            assert_eq!(host_of(raw, false).as_deref(), Some(host), "{raw}");
        }
        for raw in [
            "",
            "http://draw.example.com",
            "https://draw.example.com:8443",
            "https://10.0.0.1",
            "https://a.example.com/x.html",
            "https://localhost",
            "https://a.com/?x",
            "draw",
        ] {
            assert_eq!(host_of(raw, false), None, "{raw}");
        }
        assert_eq!(
            host_of("http://localhost:3000", true).as_deref(),
            Some("localhost")
        );
        assert_eq!(host_of("http://draw.example.com", true), None);
    }

    /// The words of the server's own table (`help`, `room_apps/model.rs`)
    #[test]
    fn every_refusal_says_what_to_do() {
        for word in [
            "too_many_mappings",
            "prefix",
            "no_root_mapping",
            "target",
            "max_people",
            "min_people",
            "testers",
            "platforms",
            "places",
            "permissions",
            "reason",
            "developer",
            "description",
            "colour",
            "tags",
            "kind",
            "cover_size",
            "cover_gone",
            "preview",
            "preview_gone",
            "icon_gone",
            "changed_meanwhile",
            "unproved_hosts",
            "host",
            "proof_not_found",
            "terms_of_service_url",
            "privacy_policy_url",
            "support_url",
            "bot_off",
            "nothing_new",
            "new_look",
            "state",
            "link_title",
            "link_description",
            "link_picture",
            "custom_id",
            "too_many_links",
        ] {
            assert!(told(word).is_some(), "{word}");
        }
    }

    #[test]
    fn every_bad_address_says_why() {
        let said: Vec<_> = [
            "http://localhost:4180",
            "http://draw.example.com",
            "https://10.0.0.1",
            "https://draw.example.com:8443",
            "https://draw.example.com/index.html",
            "draw",
        ]
        .map(|raw| why_bad(raw, false))
        .into();
        assert_eq!(
            said.iter().collect::<std::collections::BTreeSet<_>>().len(),
            6,
            "{said:?}"
        );
        assert_eq!(
            (&said[0], &said[5]),
            (&needs_public().into_owned(), &bad_address())
        );
    }

    #[test]
    fn paths() {
        assert_eq!(prefix_of("api/").as_deref(), Some("/api"));
        assert_eq!(prefix_of("/").as_deref(), Some("/"));
        for raw in ["", "/.proxy", "/.zrzur/x", "/a//b", "/a b"] {
            assert_eq!(prefix_of(raw), None, "{raw}");
        }
    }

    #[test]
    fn steps_say_what_is_wrong() {
        assert_eq!(
            draft("").wrong_until(Step::Try, false).unwrap().step,
            Step::Address
        );
        let mut d = draft("https://draw.example.com");
        assert_eq!(d.wrong_until(Step::Try, false), None);
        // a page on this computer only while the app talks to a Zrzur on this computer
        let here = draft("http://127.0.0.1:4180");
        assert_eq!(
            (
                here.wrong_until(Step::Try, true),
                here.wrong(Step::Address, false)
            ),
            (None, Some(at(Step::Address, needs_public().into_owned())))
        );
        d.data.mappings.push(RoomAppMapping {
            prefix: "/".into(),
            target: "https://api.example.com".into(),
        });
        assert_eq!(d.wrong(Step::Address, false), told("prefix"));
        d.data.mappings[1].prefix = "api".into();
        assert_eq!(d.sent().mappings[1].prefix, "/api");
        d.data.permissions.push(RoomAppPermissionAsk {
            id: RoomAppPermission::VoiceRead,
            reason: " ".into(),
        });
        assert_eq!(d.wrong_until(Step::Looks, false).unwrap().step, Step::Asks);
        // a step that comes later does not stop an earlier one
        assert_eq!(d.wrong_until(Step::Places, false), None);
        d.data.places.clear();
        assert_eq!(d.wrong(Step::Places, false), told("places"));
    }

    #[test]
    fn the_page_comes_first_and_the_cover_stays() {
        let app = RoomApp {
            mappings: vec![
                RoomAppMapping {
                    prefix: "/api".into(),
                    target: "a".into(),
                },
                RoomAppMapping {
                    prefix: "/".into(),
                    target: "b".into(),
                },
            ],
            cover: Some(serde_json::json!({"_id": "C1"})),
            max_people: 4,
            places: vec![RoomAppPlace::Voice],
            state: RoomAppState::Published,
            ..Default::default()
        };
        let d = Draft::of(Some(&app), "");
        assert_eq!(
            (d.data.mappings[0].target.as_str(), d.data.cover.as_deref()),
            ("b", Some("C1"))
        );
        // the order alone is no change
        assert!(!needs_review_again(&app, &d.data));
        for change in [
            (|n| n.places.push(RoomAppPlace::Chat)) as fn(&mut DataRoomApp),
            |n| n.description = "Something else".into(),
            |n| n.cover = Some("C2".into()),
        ] {
            let mut new = d.data.clone();
            change(&mut new);
            assert!(needs_review_again(&app, &new), "{new:?}");
        }
        let mut other = d.data.clone();
        other.max_people = 5;
        assert!(!needs_review_again(&app, &other));
        other.mappings[0].target = "c".into();
        assert!(needs_review_again(&app, &other));
    }

    #[test]
    fn asked_only_for_something_new() {
        use RoomAppPermission::*;
        assert!(asks_new(&[], None));
        assert!(!asks_new(&[VoiceRead], Some(&[VoiceRead, PlaceRead])));
        assert!(asks_new(&[VoiceRead, PresenceWrite], Some(&[VoiceRead])));
    }
}
