//! `.po` reader edge cases

use zrzur_i18n::po::{PoEntry, parse};

#[test]
fn header_multiline_escapes_and_context() {
    let src = r#"msgid ""
msgstr ""
"Language: ar\n"
"Plural-Forms: nplurals=6;\n"

#. js-lingui-explicit-id
#: components/i18n/dayjs.tsx
msgid "[Today at] LT"
msgstr "[اليوم الساعة] LT"

# translator comment
#: a.tsx
#: b.tsx
msgctxt "team request"
msgid "Accepted"
msgstr "مقبول"

msgid ""
"Line one\n"
"Line \"two\"\t\\ end"
msgstr ""
"Zeile eins\n"
"Zeile \"zwei\"\t\\ Ende \x41\101\?"
"#;
    let entries = parse(src).unwrap();
    assert_eq!(entries.len(), 4);
    assert!(entries[0].is_header());
    assert_eq!(
        entries[0].translation(),
        Some("Language: ar\nPlural-Forms: nplurals=6;\n")
    );
    assert!(entries[1].is_explicit_id());
    assert_eq!(entries[1].msgid, "[Today at] LT");
    assert_eq!(entries[2].msgctxt.as_deref(), Some("team request"));
    assert_eq!(entries[2].translation(), Some("مقبول"));
    assert!(!entries[2].is_explicit_id());
    assert_eq!(entries[3].msgid, "Line one\nLine \"two\"\t\\ end");
    assert_eq!(
        entries[3].translation(),
        Some("Zeile eins\nZeile \"zwei\"\t\\ Ende AA?")
    );
}

#[test]
fn plurals_fuzzy_obsolete_and_empty() {
    let src = r#"#, fuzzy, c-format
msgid "Old"
msgstr "Alt"

#. placeholder {0}: x
#: gone.tsx
#~ msgid "Removed"
#~ msgstr "Entfernt"

msgid "file"
msgid_plural "files"
msgstr[0] "Datei"
msgstr[1] ""
"Dateien"

msgid "Untranslated"
msgstr ""
msgid "No blank line before me"
msgstr "Ohne Leerzeile"
"#;
    let entries = parse(src).unwrap();
    let ids: Vec<&str> = entries.iter().map(|e| e.msgid.as_str()).collect();
    assert_eq!(
        ids,
        ["Old", "file", "Untranslated", "No blank line before me"]
    );
    assert!(entries[0].is_fuzzy());
    assert_eq!(entries[0].flags, ["fuzzy", "c-format"]);
    assert_eq!(
        entries[1],
        PoEntry {
            msgid: "file".into(),
            msgid_plural: Some("files".into()),
            msgstr: vec!["Datei".into(), "Dateien".into()],
            ..PoEntry::default()
        }
    );
    assert_eq!(entries[2].translation(), None);
    assert_eq!(entries[3].translation(), Some("Ohne Leerzeile"));
}

#[test]
fn crlf_and_bom() {
    let src = "\u{feff}msgid \"a\"\r\nmsgstr \"b\"\r\n\r\nmsgid \"c\"\r\nmsgstr \"d\"\r\n";
    let entries = parse(src).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[1].translation(), Some("d"));
}

#[test]
fn errors_name_the_line() {
    let bad = [
        ("msgid \"a\"\nmsgstr \"b", 2),               // unterminated
        ("msgid \"a\"\n\"x\" \"y\"\nmsgstr \"\"", 2), // two strings on one line
        ("msgid \"a\"\nmsgstr \"\\z\"", 2),           // unknown escape
        ("msgid \"a\"\nmsgstr[0] \"b\"", 2),          // index without plural
        ("msgid \"a\"\nmsgid_plural \"b\"\nmsgstr \"c\"", 3),
        ("msgstr \"b\"", 1), // no msgid
        ("msgid \"a\"\nbogus \"b\"", 2),
        ("msgid \"a\"\n\nmsgstr \"b\"", 2), // entry cut by a blank line
    ];
    for (src, line) in bad {
        let err = parse(src).expect_err(src);
        assert_eq!(err.line, line, "{src:?}: {err}");
    }
}
