//! The key holder against itself: what the web's Worker does, natively.

use zrzur_e2ee_client::keys::{KeyError, Keys, Read};
use zrzur_e2ee_client::service::{new_device_id, safety_digits};

fn device(account: &str) -> (Keys, Vec<u8>, String) {
    let mut keys = Keys::new(account);
    let (words, wrap) = keys.create().unwrap();
    keys.new_device(&new_device_id()).unwrap();
    (keys, wrap, words.to_string())
}

#[test]
fn device_ids_are_the_webs_shape() {
    let id = new_device_id();
    assert_eq!(id.len(), 27);
    assert!(id.starts_with('D'));
    assert!(
        id[1..]
            .bytes()
            .all(|b| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&b))
    );
}

#[test]
fn words_unlock_and_wrong_words_are_refused() {
    let (keys, wrap, words) = device("01LAYLA");
    assert!(Keys::words_valid(&words));
    let mut again = Keys::new("01LAYLA");
    again.unlock_words(&words, &wrap).unwrap();
    assert!(again.unlocked());
    // other valid words: refused, not a crash
    let (_, _, other) = device("01LAYLA");
    assert_eq!(
        Keys::new("01LAYLA").unlock_words(&other, &wrap),
        Err(KeyError::Refused)
    );
    // the same words for another account: refused
    assert_eq!(
        Keys::new("01OMAR").unlock_words(&words, &wrap),
        Err(KeyError::Refused)
    );
    // a typo: not valid words
    assert!(!Keys::words_valid("abandon abandon"));
    drop(keys);
}

#[test]
fn a_device_survives_lock_and_open() {
    let (mut keys, wrap, words) = device("01LAYLA");
    keys.create_group("01CHAT").unwrap();
    let locked = keys.lock_device().unwrap();
    let id = keys.device_id().to_owned();
    let mut back = Keys::new("01LAYLA");
    back.unlock_words(&words, &wrap).unwrap();
    back.open_device(&locked, &id).unwrap();
    assert!(back.has_group("01CHAT"));
    // under another device id: refused
    let mut wrong = Keys::new("01LAYLA");
    wrong.unlock_words(&words, &wrap).unwrap();
    assert!(wrong.open_device(&locked, "DOTHER").is_err());
}

#[test]
fn two_people_talk_tampering_fails_and_the_archive_opens() {
    let (mut layla, _, _) = device("01LAYLA");
    let (mut omar, _, _) = device("01OMAR");
    layla.create_group("01CHAT").unwrap();
    let kp = omar.key_packages(1).unwrap();
    let change = layla.change("01CHAT", &kp, &[]).unwrap();
    layla.confirm("01CHAT").unwrap();
    let group = omar
        .join("01CHAT", change.welcome.as_ref().unwrap())
        .unwrap();
    assert_eq!(group, "01CHAT");
    assert_eq!(
        layla.epoch("01CHAT").unwrap(),
        omar.epoch("01CHAT").unwrap()
    );

    let body = r#"{"v":1,"c":"مرحبا Omar"}"#;
    let ct = layla.encrypt("01CHAT", body).unwrap();
    match omar.read("01CHAT", &ct).unwrap() {
        Read::Text { sender, text } => {
            assert!(sender.starts_with("01LAYLA:D"));
            assert_eq!(&*text, body);
        }
        other => panic!("expected text, got {other:?}"),
    }

    // one flipped byte: refused by MLS
    let mut bad = layla.encrypt("01CHAT", body).unwrap();
    let last = bad.len() - 5;
    bad[last] ^= 1;
    assert!(omar.read("01CHAT", &bad).is_err());

    // both see the same safety code; the call keys match
    let a = safety_digits(&layla.safety_code("01CHAT").unwrap()).unwrap();
    assert_eq!(
        Some(a.clone()),
        safety_digits(&omar.safety_code("01CHAT").unwrap())
    );
    assert_eq!(a.split(' ').count(), 12);
    assert_eq!(
        layla.call_key("01CHAT").unwrap().0,
        omar.call_key("01CHAT").unwrap().0
    );

    // the archive: a message id moved to another is refused
    let locked = layla.archive_lock("01MSG", "hello").unwrap();
    assert_eq!(&*layla.archive_open("01MSG", &locked).unwrap(), "hello");
    assert!(layla.archive_open("01OTHER", &locked).is_err());
}

#[test]
fn a_removed_member_reads_nothing_after() {
    let (mut layla, _, _) = device("01LAYLA");
    let (mut omar, _, _) = device("01OMAR");
    layla.create_group("01G").unwrap();
    let change = layla
        .change("01G", &omar.key_packages(1).unwrap(), &[])
        .unwrap();
    layla.confirm("01G").unwrap();
    omar.join("01G", change.welcome.as_ref().unwrap()).unwrap();
    let omar_id = omar
        .members("01G")
        .unwrap()
        .into_iter()
        .find(|m| m.starts_with("01OMAR"))
        .unwrap();
    let removal = layla.change("01G", &[], &[omar_id]).unwrap();
    layla.confirm("01G").unwrap();
    assert!(matches!(
        omar.read("01G", &removal.commit).unwrap(),
        Read::Removed
    ));
    let after = layla.encrypt("01G", "secret").unwrap();
    assert!(omar.read("01G", &after).is_err());
}
