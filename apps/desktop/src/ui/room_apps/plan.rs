//! What stands where in the shelf, worked out from the server's answer and
//! what this computer keeps, without drawing anything.

use zrzur_core::room_activity::RoomActivityKind as Kind;
use zrzur_core::room_app::{RoomAppAd, RoomAppAdKind, RoomAppCard, RoomAppList, RoomAppShelf};

use serde_json::Value;

use super::local::Local;
use super::words;

/// From this many activities on there are rows by kind
const MANY: usize = 6;
/// So many are cards then, the others are in the rows
const CARDS: usize = 4;
/// Of a kind, before "Show more"
const OF_KIND: usize = 3;
const ADS: usize = 2;

/// Something of the shelf that has a card of its own
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Own(Kind),
    App(Box<RoomAppCard>),
    Ad(Box<RoomAppAd>),
}

impl Entry {
    /// As the row "Recently used" keeps it; an ad has none
    pub fn id(&self) -> Option<&str> {
        match self {
            Entry::Own(k) => Some(k.path()),
            Entry::App(a) => Some(&a.app_id),
            Entry::Ad(_) => None,
        }
    }
    fn kind(&self) -> Option<&str> {
        match self {
            Entry::App(a) => a.kind.as_deref(),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Looks {
    Icons,
    Cards,
    Lines,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Title {
    Recent,
    Ads,
    Activities,
    Kind(String),
    Developers,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: Title,
    pub looks: Looks,
    pub entries: Vec<Entry>,
    /// there are more of this kind
    pub more: bool,
}

/// The ads a person sees: two of those they did not hide. The server sends
/// more of them, in an order of chance, and never hears which are hidden.
pub fn ads(all: &[RoomAppAd], hidden: &[String]) -> Vec<RoomAppAd> {
    let leads = |a: &RoomAppAd| match &a.what {
        RoomAppAdKind::Outside(o) => o.url.starts_with("https://"),
        RoomAppAdKind::Activity { .. } => true,
    };
    all.iter()
        .filter(|a| !hidden.contains(&a.id) && leads(a))
        .take(ADS)
        .cloned()
        .collect()
}

/// What runs in a room: the bot (or `watch`, `draw`, our own), its session
/// and how many people
pub fn runs_in(activity: Option<&Value>) -> Option<(String, String, usize)> {
    let a = activity?;
    let app = match a.get("app").and_then(|x| x.get("app_id")) {
        Some(id) => id.as_str()?,
        None => a.get("kind")?.as_str()?,
    };
    let people = a
        .get("people")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    Some((app.to_owned(), a.get("_id")?.as_str()?.to_owned(), people))
}

/// Another activity runs there. One of a chat that nobody is in waits a little
/// for somebody to come back, but not against the next one.
pub fn in_the_way(runs: &(String, String, usize), wanted: &str) -> bool {
    runs.0 != wanted && runs.2 > 0
}

/// An older server's list of one room, in the shelf's words
pub fn from_list(list: RoomAppList) -> RoomAppShelf {
    let (testing, apps) = list.apps.into_iter().partition(|a| a.test);
    RoomAppShelf {
        can_start: true,
        apps,
        testing,
        activity: list.activity,
        tests: list.tests,
        ..Default::default()
    }
}

/// `found`: whether these words are in it (nothing typed: always)
pub fn sections(
    stock: &RoomAppShelf,
    own: &[Kind],
    local: &Local,
    open: &[String],
    searching: bool,
    found: impl Fn(&Entry) -> bool,
) -> Vec<Section> {
    let apps = |l: &[RoomAppCard]| {
        l.iter()
            .cloned()
            .map(|a| Entry::App(Box::new(a)))
            .collect::<Vec<_>>()
    };
    let mut all: Vec<Entry> = own
        .iter()
        .map(|k| Entry::Own(*k))
        .chain(apps(&stock.apps))
        .collect();
    let testing = apps(&stock.testing);
    let mut out = vec![];
    let mut put = |title, looks, entries: Vec<Entry>, more| {
        if !entries.is_empty() {
            out.push(Section {
                title,
                looks,
                entries,
                more,
            });
        }
    };
    if searching {
        all.retain(&found);
        put(Title::Activities, Looks::Cards, all, false);
        put(
            Title::Developers,
            Looks::Cards,
            testing.into_iter().filter(&found).collect(),
            false,
        );
        return out;
    }
    all.retain(|e| {
        e.id()
            .is_none_or(|id| !local.hidden.iter().any(|h| h == id))
    });
    let recent = local
        .recent
        .iter()
        .filter_map(|id| {
            all.iter()
                .chain(&testing)
                .find(|e| e.id() == Some(id.as_str()))
                .cloned()
        })
        .collect();
    put(Title::Recent, Looks::Icons, recent, false);
    put(
        Title::Ads,
        Looks::Cards,
        ads(&stock.ads, &local.hidden_ads)
            .into_iter()
            .map(|a| Entry::Ad(Box::new(a)))
            .collect(),
        false,
    );
    let rest = if all.len() >= MANY {
        all.split_off(CARDS)
    } else {
        vec![]
    };
    put(Title::Activities, Looks::Cards, all, false);
    for kind in words::KINDS {
        // a word of a newer server stands with "something else"
        let is = |e: &&Entry| {
            e.kind()
                .filter(|k| words::kind(k).is_some())
                .unwrap_or("other")
                == kind
        };
        let of: Vec<Entry> = rest.iter().filter(is).cloned().collect();
        let all_of = open.iter().any(|o| o == kind);
        let more = !all_of && of.len() > OF_KIND;
        put(
            Title::Kind(kind.to_owned()),
            Looks::Lines,
            if more { of[..OF_KIND].to_vec() } else { of },
            more,
        );
    }
    put(Title::Developers, Looks::Cards, testing, false);
    out
}

/// Where an arrow goes; `rows`: how many stand beside each other, row by row
pub fn step(at: usize, rows: &[usize], key: &str, rtl: bool) -> usize {
    let mut start = 0;
    let Some(row) = rows.iter().position(|n| {
        let here = at < start + n;
        if !here {
            start += n;
        }
        here
    }) else {
        return at;
    };
    let place = at - start;
    let (n, next) = (rows[row], |r: usize| rows[..r].iter().sum::<usize>());
    // as near above or below as it can
    let over = |r: usize| next(r) + (place * rows[r] / n).min(rows[r].saturating_sub(1));
    match key {
        "down" if row + 1 < rows.len() => over(row + 1),
        "up" if row > 0 => over(row - 1),
        "left" | "right" if n > 1 => {
            if (key == "right") != rtl {
                start + (place + 1).min(n - 1)
            } else {
                start + place.saturating_sub(1)
            }
        }
        _ => at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app(id: &str, kind: &str) -> serde_json::Value {
        json!({"app_id": id, "name": id, "kind": kind})
    }

    fn stock(apps: usize) -> RoomAppShelf {
        let kinds = ["puzzle", "drawing", "puzzle", "space"];
        let apps: Vec<_> = (0..apps)
            .map(|i| app(&format!("A{i}"), kinds[i % 4]))
            .collect();
        serde_json::from_value(json!({
            "place": "somewhere", "can_start": true, "ours": ["watch"], "apps": apps, "testing": [{"app_id": "T", "name": "T", "test": true}],
            "ads": [
                {"_id": "1", "kind": "activity", "advertiser": "a", "app": app("A0", "word")},
                {"_id": "x", "kind": "hologram", "advertiser": "a"},
                {"_id": "2", "kind": "outside", "advertiser": "b", "name": "Owls", "shop": "steam", "url": "https://a.example/", "host": "a.example"},
                {"_id": "0", "kind": "outside", "advertiser": "c", "name": "Nowhere", "url": "http://a.example/"},
                {"_id": "3", "kind": "outside", "advertiser": "c", "name": "Nest", "url": "https://b.example/"}
            ]
        }))
        .unwrap()
    }

    fn told(l: &[Section]) -> Vec<String> {
        let id = |e: &Entry| match e {
            Entry::Ad(a) => format!("ad{}", a.id),
            e => e.id().unwrap().to_owned(),
        };
        l.iter()
            .map(|s| {
                format!(
                    "{:?}: {}{}",
                    s.title,
                    s.entries.iter().map(id).collect::<Vec<_>>().join(" "),
                    if s.more { " +" } else { "" }
                )
            })
            .collect()
    }

    #[test]
    fn few_stand_together_and_many_by_kind() {
        let local = Local {
            recent: vec!["A1".into(), "gone".into(), "T".into(), "watch".into()],
            ..Default::default()
        };
        let go = |n: usize, open: &[String]| {
            told(&sections(
                &stock(n),
                &[Kind::Watch],
                &local,
                open,
                false,
                |_| true,
            ))
        };
        assert_eq!(
            go(4, &[]),
            [
                "Recent: A1 T watch",
                "Ads: ad1 ad2",
                "Activities: watch A0 A1 A2 A3",
                "Developers: T"
            ]
        );
        let many = go(16, &[]);
        assert_eq!(
            many[2..],
            [
                "Activities: watch A0 A1 A2",
                "Kind(\"drawing\"): A5 A9 A13",
                "Kind(\"puzzle\"): A4 A6 A8 +",
                "Kind(\"other\"): A3 A7 A11 +",
                "Developers: T"
            ]
        );
        assert_eq!(
            go(16, &["puzzle".into()])[4],
            "Kind(\"puzzle\"): A4 A6 A8 A10 A12 A14"
        );
        assert!(
            sections(&RoomAppShelf::default(), &[], &local, &[], false, |_| true).is_empty(),
            "nothing: no empty headings"
        );
    }

    #[test]
    fn hidden_ones_are_away_but_can_be_found() {
        let local = Local {
            recent: vec!["A1".into()],
            hidden_ads: vec!["1".into(), "2".into()],
            hidden: vec!["A1".into()],
        };
        assert_eq!(
            told(&sections(&stock(2), &[], &local, &[], false, |_| true)),
            ["Ads: ad3", "Activities: A0", "Developers: T"]
        );
        let one = |e: &Entry| e.id() == Some("A1");
        assert_eq!(
            told(&sections(&stock(2), &[], &local, &[], true, one)),
            ["Activities: A1"],
            "no ads while one searches"
        );
        let all: Vec<String> = ["1", "2", "3"].map(str::to_owned).to_vec();
        assert!(ads(&stock(0).ads, &all).is_empty());
    }

    #[test]
    fn what_runs_is_a_bots_or_ours() {
        let a = json!({"_id": "S", "kind": "app", "people": ["u", "v"], "app": {"app_id": "B"}});
        assert_eq!(runs_in(Some(&a)), Some(("B".into(), "S".into(), 2)));
        assert_eq!(
            runs_in(Some(&json!({"_id": "S", "kind": "watch"}))),
            Some(("watch".into(), "S".into(), 0))
        );
        assert_eq!(runs_in(Some(&json!({"kind": "watch"}))), None);
        let runs = |people| ("B".to_owned(), "S".to_owned(), people);
        assert!(
            in_the_way(&runs(1), "C") && !in_the_way(&runs(1), "B") && !in_the_way(&runs(0), "C")
        );
    }

    #[test]
    fn the_answer_of_a_newer_server_is_understood() {
        let s = stock(1);
        assert_eq!((s.place, s.ads.len()), (None, 4));
        let old: RoomAppList = serde_json::from_value(json!({"enabled": true, "apps": [{"app_id": "a", "name": "a"}, {"app_id": "b", "name": "b", "test": true}]})).unwrap();
        let s = from_list(old);
        assert_eq!((s.apps.len(), s.testing[0].app_id.as_str()), (1, "b"));
    }

    #[test]
    fn the_arrows_know_the_rows() {
        // 6 icons, cards 2 2 1, lines
        let rows = [6, 2, 2, 1, 1, 1];
        let go = |at, key| step(at, &rows, key, false);
        assert_eq!(
            [go(0, "down"), go(5, "down"), go(6, "up"), go(7, "up")],
            [6, 7, 0, 3]
        );
        assert_eq!(
            [
                go(6, "down"),
                go(7, "down"),
                go(9, "down"),
                go(10, "down"),
                go(12, "down")
            ],
            [8, 9, 10, 11, 12]
        );
        assert_eq!(
            [
                go(10, "up"),
                go(0, "up"),
                go(5, "right"),
                go(6, "right"),
                go(6, "left"),
                go(11, "right")
            ],
            [8, 0, 5, 7, 6, 11]
        );
        assert_eq!(
            [step(0, &rows, "left", true), step(1, &rows, "right", true)],
            [1, 0],
            "from the right to the left"
        );
        assert_eq!(
            [step(0, &[], "down", false), step(3, &[2], "up", false)],
            [0, 3]
        );
    }
}
