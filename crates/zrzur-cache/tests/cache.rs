use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use zrzur_cache::{
    Cache, Cipher, Draft, Error, Options, OutboxEntry, Plain, SCHEMA_VERSION, Snapshot, XChaCha,
};
use zrzur_types::EventV1;
use zrzur_types::models::{Channel, Member, Message, ReplyIntent, Server, User};

const ACCOUNT: &str = "01HZZZACCOUNT0000000000000";

fn from<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> T {
    serde_json::from_value(value).expect("fixture")
}

/// A ULID-like id that sorts by `n`
fn id(prefix: char, n: usize) -> String {
    format!("01{prefix}{n:023}")
}

fn user(n: usize) -> User {
    from(json!({
        "_id": id('U', n),
        "username": format!("person{n}"),
        "discriminator": format!("{:04}", n % 10000),
        "display_name": format!("Person number {n}"),
        "avatar": {
            "_id": id('A', n), "tag": "avatars", "filename": "avatar.png",
            "metadata": { "type": "Image", "width": 256, "height": 256 },
            "content_type": "image/png", "size": 12345
        },
        "status": { "text": "Around", "presence": "Online" },
        "relationship": "None",
        "online": n.is_multiple_of(3)
    }))
}

fn server(n: usize, channels: &[String]) -> Server {
    from(json!({
        "_id": id('S', n),
        "owner": id('U', n),
        "name": format!("Server {n}"),
        "description": "A place to talk about things, with a longer description line.",
        "channels": channels,
        "categories": [{ "id": "cat", "title": "Text channels", "channels": channels }],
        "roles": {
            "R1": { "_id": "R1", "name": "Moderator", "permissions": { "a": 0, "d": 0 }, "colour": "#ff0000", "hoist": true, "rank": 1 }
        },
        "default_permissions": 0,
        "approximate_member_count": 50
    }))
}

fn channel(n: usize, server: usize) -> Channel {
    from(json!({
        "channel_type": "TextChannel",
        "_id": id('C', n),
        "server": id('S', server),
        "name": format!("channel-{n}"),
        "description": "What this channel is about",
        "last_message_id": id('M', n)
    }))
}

fn member(server: usize, user: usize) -> Member {
    from(json!({
        "_id": { "server": id('S', server), "user": id('U', user) },
        "joined_at": "2026-01-02T03:04:05.000Z",
        "roles": ["R1"]
    }))
}

fn message(channel: &str, n: usize) -> Message {
    from(json!({
        "_id": id('M', n),
        "channel": channel,
        "author": id('U', 1),
        "content": format!("message {n}: hello there, how are you doing today?")
    }))
}

fn small_snapshot() -> Snapshot {
    let channels = vec![id('C', 1), id('C', 2)];
    Snapshot {
        users: vec![user(1), user(2)],
        servers: vec![server(1, &channels)],
        channels: vec![channel(1, 1), channel(2, 1)],
        members: vec![member(1, 1), member(1, 2)],
        emojis: vec![],
        unreads: vec![from(json!({
            "_id": { "channel": id('C', 1), "user": id('U', 1) },
            "last_id": id('M', 5),
            "mentions": [id('M', 4)]
        }))],
        settings: [(
            "theme".to_owned(),
            (1700000000000i64, "{\"dark\":true}".to_owned()),
        )]
        .into_iter()
        .collect(),
    }
}

fn open(dir: &std::path::Path) -> Cache {
    Cache::open(dir, ACCOUNT).unwrap()
}

#[test]
fn snapshot_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = open(dir.path());
    assert!(cache.load_snapshot().unwrap().is_none());

    let before = SystemTime::now() - Duration::from_secs(1);
    let snapshot = small_snapshot();
    cache.save_snapshot(&snapshot).unwrap();
    drop(cache);

    let cache = open(dir.path());
    let saved = cache.load_snapshot().unwrap().expect("snapshot");
    assert_eq!(saved.snapshot, snapshot);
    assert!(saved.saved_at >= before);
}

#[test]
fn snapshot_from_ready_drops_voice_states() {
    let ready = small_snapshot().into_ready();
    let back = Snapshot::from_ready(&ready).unwrap();
    assert_eq!(back, small_snapshot());
    match ready {
        EventV1::Ready {
            voice_states,
            session_id,
            ..
        } => {
            assert_eq!(voice_states.map(|v| v.len()), Some(0));
            assert!(session_id.is_none());
        }
        _ => unreachable!(),
    }
    assert!(Snapshot::from_ready(&EventV1::Authenticated).is_none());
}

#[test]
fn messages_round_trip_prune_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = open(dir.path());
    let ch = id('C', 1);

    // 150 messages, saved out of order in two pages
    let all: Vec<Message> = (1..=150).map(|n| message(&ch, n)).collect();
    cache.save_messages(&ch, &all[75..]).unwrap();
    cache.save_messages(&ch, &all[..75]).unwrap();

    let kept = cache.load_messages(&ch, 1000).unwrap();
    assert_eq!(kept.len(), 100, "pruned to the newest 100");
    assert_eq!(kept.first().unwrap().id, id('M', 51));
    assert_eq!(kept.last().unwrap().id, id('M', 150));
    assert_eq!(kept, all[50..].to_vec(), "oldest first, unchanged");

    let last10 = cache.load_messages(&ch, 10).unwrap();
    assert_eq!(last10, all[140..].to_vec());

    // MessageDelete and BulkMessageDelete
    cache.delete_message(&ch, &id('M', 150)).unwrap();
    cache
        .delete_messages(&ch, &[id('M', 149), id('M', 148)])
        .unwrap();
    let kept = cache.load_messages(&ch, 1000).unwrap();
    assert_eq!(kept.len(), 97);
    assert_eq!(kept.last().unwrap().id, id('M', 147));

    // an edit through the live connection replaces in place
    let mut edited = message(&ch, 147);
    edited.content = Some("edited".into());
    assert!(cache.put_live_message(&edited).unwrap());
    assert_eq!(
        cache.load_messages(&ch, 1).unwrap()[0].content.as_deref(),
        Some("edited")
    );

    // a live message for a channel that is not kept is not stored
    let other = id('C', 9);
    assert!(!cache.put_live_message(&message(&other, 1)).unwrap());
    assert!(cache.load_messages(&other, 10).unwrap().is_empty());

    // a message of another channel is skipped
    cache.save_messages(&ch, &[message(&other, 500)]).unwrap();
    assert!(
        cache
            .load_messages(&ch, 1000)
            .unwrap()
            .iter()
            .all(|m| m.channel == ch)
    );

    // the fresh latest page replaces the window
    cache.replace_messages(&ch, &all[140..145]).unwrap();
    assert_eq!(
        cache.load_messages(&ch, 1000).unwrap(),
        all[140..145].to_vec()
    );

    // ChannelDelete
    cache
        .save_draft(
            &ch,
            &Draft {
                text: "hi".into(),
                replies: vec![],
            },
        )
        .unwrap();
    cache.forget_channel(&ch).unwrap();
    assert!(cache.load_messages(&ch, 1000).unwrap().is_empty());
    assert!(cache.load_draft(&ch).unwrap().is_none());
}

#[test]
fn least_recent_channels_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let options = Options {
        messages_per_channel: 5,
        channels_kept: 3,
    };
    let mut cache = Cache::open_with(dir.path(), ACCOUNT, options, Box::new(Plain)).unwrap();
    for c in 1..=4 {
        let ch = id('C', c);
        cache.save_messages(&ch, &[message(&ch, c)]).unwrap();
    }
    // channel 2 used again: channel 1 is the least recent one
    let ch2 = id('C', 2);
    cache.save_messages(&ch2, &[message(&ch2, 20)]).unwrap();
    let ch5 = id('C', 5);
    cache.save_messages(&ch5, &[message(&ch5, 5)]).unwrap();

    assert_eq!(
        cache.kept_channels().unwrap(),
        vec![id('C', 5), id('C', 2), id('C', 4)]
    );
    assert!(cache.load_messages(&id('C', 1), 10).unwrap().is_empty());
    assert!(cache.load_messages(&id('C', 3), 10).unwrap().is_empty());
    assert_eq!(cache.load_messages(&ch2, 10).unwrap().len(), 2);
}

#[test]
fn drafts_outbox_and_values() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = open(dir.path());
    let ch = id('C', 1);
    let draft = Draft {
        text: "مرحبا، half typed".into(),
        replies: vec![ReplyIntent {
            id: id('M', 3),
            mention: true,
            fail_if_not_exists: None,
        }],
    };
    cache.save_draft(&ch, &draft).unwrap();
    cache
        .save_draft(
            &id('C', 2),
            &Draft {
                text: "two".into(),
                replies: vec![],
            },
        )
        .unwrap();

    cache
        .outbox_put(&OutboxEntry {
            id: "n1".into(),
            channel: ch.clone(),
            payload: json!({"content": "first"}),
        })
        .unwrap();
    cache
        .outbox_put(&OutboxEntry {
            id: "n2".into(),
            channel: ch.clone(),
            payload: json!({"content": "second"}),
        })
        .unwrap();
    // updating n1 keeps its place in the queue
    cache
        .outbox_put(&OutboxEntry {
            id: "n1".into(),
            channel: ch.clone(),
            payload: json!({"content": "first, retried"}),
        })
        .unwrap();

    cache
        .set_value("window", &json!({"x": 10, "y": 20, "w": 1200, "h": 800}))
        .unwrap();
    cache
        .set_value("last_route", "/server/S/channel/C")
        .unwrap();
    cache.set_value("collapsed", &vec!["cat1", "cat2"]).unwrap();
    drop(cache);

    let mut cache = open(dir.path());
    assert_eq!(cache.load_draft(&ch).unwrap(), Some(draft.clone()));
    assert_eq!(cache.load_drafts().unwrap().len(), 2);
    // an empty draft removes it
    cache.save_draft(&ch, &Draft::default()).unwrap();
    assert!(cache.load_draft(&ch).unwrap().is_none());

    let outbox = cache.outbox_load().unwrap();
    assert_eq!(
        outbox.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
        ["n1", "n2"]
    );
    assert_eq!(outbox[0].payload["content"], "first, retried");
    cache.outbox_remove("n1").unwrap();
    assert_eq!(cache.outbox_load().unwrap().len(), 1);

    assert_eq!(
        cache.get_value::<String>("last_route").unwrap().as_deref(),
        Some("/server/S/channel/C")
    );
    assert_eq!(
        cache.get_value::<Vec<String>>("collapsed").unwrap(),
        Some(vec!["cat1".into(), "cat2".into()])
    );
    // another shape reads as absent, not as an error
    assert_eq!(cache.get_value::<u32>("last_route").unwrap(), None);
    cache.remove_value("last_route").unwrap();
    assert_eq!(cache.get_value::<String>("last_route").unwrap(), None);
}

#[test]
fn schema_version_mismatch_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = open(dir.path());
    let ch = id('C', 1);
    cache.save_snapshot(&small_snapshot()).unwrap();
    cache.save_messages(&ch, &[message(&ch, 1)]).unwrap();
    cache.set_value("k", &1).unwrap();
    let path = cache.path().to_owned();
    drop(cache);

    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute_batch(&format!("PRAGMA user_version = {};", SCHEMA_VERSION + 1))
        .unwrap();
    drop(raw);

    let cache = open(dir.path());
    assert!(cache.load_snapshot().unwrap().is_none());
    assert!(cache.load_messages(&ch, 10).unwrap().is_empty());
    assert_eq!(cache.get_value::<i32>("k").unwrap(), None);
}

#[test]
fn snapshot_version_mismatch_or_bad_part_loads_none() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = open(dir.path());
    cache.save_snapshot(&small_snapshot()).unwrap();
    let path = cache.path().to_owned();
    drop(cache);

    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute(
        "UPDATE meta SET value = '999' WHERE key = 'snapshot_version'",
        [],
    )
    .unwrap();
    drop(raw);
    assert!(open(dir.path()).load_snapshot().unwrap().is_none());

    // a part that no longer fits the models (a newer backend) is not an error
    let mut cache = open(dir.path());
    cache.save_snapshot(&small_snapshot()).unwrap();
    drop(cache);
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute(
        "UPDATE snapshot SET data = CAST('[{\"x\":1}]' AS BLOB) WHERE part = 'users'",
        [],
    )
    .unwrap();
    drop(raw);
    assert!(open(dir.path()).load_snapshot().unwrap().is_none());
}

#[test]
fn damaged_file_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = zrzur_cache::database_path(dir.path(), ACCOUNT).unwrap();
    std::fs::write(&path, vec![0x42u8; 8192]).unwrap();
    let mut cache = open(dir.path());
    cache.set_value("ok", &true).unwrap();
    assert_eq!(cache.get_value::<bool>("ok").unwrap(), Some(true));
}

#[test]
fn another_cipher_starts_empty() {
    struct Xor;
    impl Cipher for Xor {
        fn id(&self) -> &'static str {
            "xor-test"
        }
        fn seal(&self, plain: Vec<u8>) -> zrzur_cache::Result<Vec<u8>> {
            Ok(plain.into_iter().map(|b| b ^ 0x5a).collect())
        }
        fn open(&self, sealed: Vec<u8>) -> zrzur_cache::Result<Vec<u8>> {
            self.seal(sealed)
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let mut cache = open(dir.path());
    cache.set_value("k", "plain").unwrap();
    drop(cache);

    let mut sealed =
        Cache::open_with(dir.path(), ACCOUNT, Options::default(), Box::new(Xor)).unwrap();
    assert_eq!(
        sealed.get_value::<String>("k").unwrap(),
        None,
        "dropped on cipher change"
    );
    sealed.set_value("k", "sealed").unwrap();
    assert_eq!(
        sealed.get_value::<String>("k").unwrap().as_deref(),
        Some("sealed")
    );
    let path = sealed.path().to_owned();
    drop(sealed);
    let raw = rusqlite::Connection::open(&path).unwrap();
    let stored: Vec<u8> = raw
        .query_row("SELECT data FROM kv WHERE key = 'k'", [], |r| r.get(0))
        .unwrap();
    assert!(
        !stored.windows(6).any(|w| w == b"sealed"),
        "value goes through the cipher"
    );
}

#[test]
fn wipe_removes_the_files_and_accounts_are_separate() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = open(dir.path());
    let mut b = Cache::open(dir.path(), "01HZZZOTHERACCOUNT00000000").unwrap();
    a.save_snapshot(&small_snapshot()).unwrap();
    b.set_value("k", &1).unwrap();
    assert!(b.load_snapshot().unwrap().is_none());

    let path = a.path().to_owned();
    a.wipe().unwrap();
    assert!(!path.exists());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(ACCOUNT))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    assert_eq!(
        b.get_value::<i32>("k").unwrap(),
        Some(1),
        "other account untouched"
    );

    let a = open(dir.path());
    assert!(a.load_snapshot().unwrap().is_none());
    drop(a);
    Cache::wipe_account(dir.path(), ACCOUNT).unwrap();
}

#[test]
fn account_ids_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    for bad in ["", "../x", "a/b", "a b", &"x".repeat(65)] {
        assert!(
            matches!(Cache::open(dir.path(), bad), Err(Error::BadAccountId)),
            "{bad}"
        );
    }
}

/// 100 servers, 2000 channels, 5000 users (and 5000 memberships), timed.
/// `cargo test -p zrzur-cache --release -- --nocapture big_snapshot`
#[test]
fn big_snapshot_timings() {
    big_snapshot("plain", open);
}

/// The same with encryption at rest (compare: `-- --nocapture big_snapshot`)
#[test]
fn big_snapshot_timings_encrypted() {
    let key = XChaCha::new_key().unwrap();
    big_snapshot("xchacha", move |d| sealed(d, &key));
}

fn big_snapshot(label: &str, open: impl Fn(&std::path::Path) -> Cache) {
    let dir = tempfile::tempdir().unwrap();
    let users: Vec<User> = (0..5000).map(user).collect();
    let channels: Vec<Channel> = (0..2000).map(|n| channel(n, n / 20)).collect();
    let servers: Vec<Server> = (0..100)
        .map(|s| {
            server(
                s,
                &(s * 20..s * 20 + 20)
                    .map(|n| id('C', n))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    let members: Vec<Member> = (0..5000).map(|u| member(u % 100, u)).collect();
    let snapshot = Snapshot {
        users,
        servers,
        channels,
        members,
        ..small_snapshot()
    };

    let mut cache = open(dir.path());
    let t = Instant::now();
    cache.save_snapshot(&snapshot).unwrap();
    let save = t.elapsed();
    let wal_size = cache.disk_size();
    cache.checkpoint().unwrap();
    let file_size = cache.disk_size();
    drop(cache);

    let t = Instant::now();
    let cache = open(dir.path());
    let opened = t.elapsed();
    let t = Instant::now();
    let loaded = cache.load_snapshot().unwrap().unwrap();
    let load = t.elapsed();
    assert_eq!(loaded.snapshot, snapshot);
    drop(cache);

    // messages: 100 channels x 100 messages, then single live writes
    let mut cache = open(dir.path());
    let t = Instant::now();
    for c in 0..100 {
        let ch = id('C', c);
        let page: Vec<Message> = (0..100).map(|n| message(&ch, c * 1000 + n)).collect();
        cache.replace_messages(&ch, &page).unwrap();
    }
    let pages = t.elapsed();
    let ch = id('C', 0);
    let t = Instant::now();
    for n in 0..1000 {
        cache.put_live_message(&message(&ch, 500 + n)).unwrap();
    }
    let live = t.elapsed();
    let t = Instant::now();
    let page = cache.load_messages(&ch, 50).unwrap();
    let read_page = t.elapsed();
    assert_eq!(page.len(), 50);
    cache.checkpoint().unwrap();

    eprintln!(
        "{label} big snapshot: save {save:?}, open {opened:?}, load {load:?}; \
         {:.2} MB before checkpoint, {:.2} MB file",
        wal_size as f64 / 1e6,
        file_size as f64 / 1e6
    );
    eprintln!(
        "{label} messages: 100 pages of 100 in {pages:?} ({:?}/page), 1000 live writes {:?}/write, \
         read 50 in {read_page:?}; file with messages {:.2} MB",
        pages / 100,
        live / 1000,
        cache.disk_size() as f64 / 1e6
    );
}

fn sealed(dir: &std::path::Path, key: &[u8; 32]) -> Cache {
    Cache::open_with(
        dir,
        ACCOUNT,
        Options::default(),
        Box::new(XChaCha::new(key)),
    )
    .unwrap()
}

fn raw_bytes(path: &std::path::Path) -> Vec<u8> {
    let mut all = std::fs::read(path).unwrap_or_default();
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    all.extend(std::fs::read(std::path::PathBuf::from(wal)).unwrap_or_default());
    all
}

#[test]
fn xchacha_round_trip_and_nothing_readable_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let key = XChaCha::new_key().unwrap();
    let mut cache = sealed(dir.path(), &key);
    let snapshot = small_snapshot();
    cache.save_snapshot(&snapshot).unwrap();
    let ch = id('C', 1);
    let secret = "meet me at the old bridge";
    let mut msg = message(&ch, 7);
    msg.content = Some(secret.into());
    cache.replace_messages(&ch, &[msg.clone()]).unwrap();
    cache
        .save_draft(
            &ch,
            &Draft {
                text: "half typed secret draft".into(),
                replies: vec![],
            },
        )
        .unwrap();
    cache
        .outbox_put(&OutboxEntry {
            id: "n1".into(),
            channel: ch.clone(),
            payload: json!({"content": "queued secret outbox"}),
        })
        .unwrap();
    let path = cache.path().to_owned();
    drop(cache);

    let bytes = raw_bytes(&path);
    for needle in [
        secret,
        "half typed secret draft",
        "queued secret outbox",
        "Person number",
        "Text channels",
    ] {
        assert!(
            !bytes.windows(needle.len()).any(|w| w == needle.as_bytes()),
            "{needle:?} is readable in the file"
        );
    }

    let cache = sealed(dir.path(), &key);
    assert_eq!(cache.load_snapshot().unwrap().unwrap().snapshot, snapshot);
    assert_eq!(cache.load_messages(&ch, 10).unwrap(), vec![msg]);
    assert_eq!(
        cache.load_draft(&ch).unwrap().unwrap().text,
        "half typed secret draft"
    );
    assert_eq!(cache.outbox_load().unwrap().len(), 1);
}

#[test]
fn plain_cache_is_wiped_when_encryption_starts() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = open(dir.path());
    cache.set_value("route", "plain-era").unwrap();
    cache.save_snapshot(&small_snapshot()).unwrap();
    drop(cache);

    let key = XChaCha::new_key().unwrap();
    let cache = sealed(dir.path(), &key);
    assert_eq!(cache.get_value::<String>("route").unwrap(), None);
    assert!(cache.load_snapshot().unwrap().is_none());
    let path = cache.path().to_owned();
    drop(cache);
    let bytes = raw_bytes(&path);
    assert!(
        !bytes.windows(9).any(|w| w == b"plain-era"),
        "old plain rows are gone"
    );
}

#[test]
fn wrong_key_reads_as_absent() {
    let dir = tempfile::tempdir().unwrap();
    let key = XChaCha::new_key().unwrap();
    let mut cache = sealed(dir.path(), &key);
    cache.set_value("k", "v").unwrap();
    drop(cache);
    let other = XChaCha::new_key().unwrap();
    let cache = sealed(dir.path(), &other);
    assert_eq!(cache.get_value::<String>("k").unwrap(), None);
}

#[test]
fn xchacha_nonce_is_random_and_tamper_is_caught() {
    let key = XChaCha::new_key().unwrap();
    let c = XChaCha::new(&key);
    let a = c.seal(b"same".to_vec()).unwrap();
    let b = c.seal(b"same".to_vec()).unwrap();
    assert_ne!(a, b, "a fresh nonce per value");
    assert_eq!(a.len(), 24 + 4 + 16);
    assert_eq!(c.open(a.clone()).unwrap(), b"same");
    let mut bad = a;
    *bad.last_mut().unwrap() ^= 1;
    assert!(c.open(bad).is_err());
    assert!(c.open(vec![0; 10]).is_err());
}
