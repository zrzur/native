//! The real catalogues: lookups, plurals, fallbacks and a health check

use std::path::PathBuf;

use zrzur_i18n::{Arg, I18n, Locale, RichNode, available, parse_rich};

const LINES: &str = "{count, plural, one {# line} other {# lines}}";

#[test]
fn locales() {
    assert_eq!(available().len(), 7);
    let codes: Vec<&str> = available().iter().map(|l| l.code()).collect();
    assert_eq!(codes, ["en", "ar", "de", "fr", "es", "ru", "zh-Hans"]);
    assert!(Locale::Ar.is_rtl());
    assert!(available().iter().filter(|l| l.is_rtl()).count() == 1);
    assert_eq!(Locale::Ar.native_name(), "العربية");
    assert_eq!(Locale::from_tag("ar-SA"), Some(Locale::Ar));
    assert_eq!(Locale::from_tag("de_AT.UTF-8"), Some(Locale::De));
    assert_eq!(Locale::from_tag("zh-CN"), Some(Locale::ZhHans));
    assert_eq!(Locale::from_tag("zh-Hans-TW"), Some(Locale::ZhHans));
    assert_eq!(Locale::from_tag("zh-TW"), None);
    assert_eq!(Locale::from_tag("en-US"), Some(Locale::En));
    assert_eq!(Locale::from_tag("pt-BR"), None);
    assert_eq!("fr".parse::<Locale>(), Ok(Locale::Fr));
}

#[test]
fn real_keys_in_arabic_and_english() {
    let ar = I18n::get(Locale::Ar);
    let en = I18n::get(Locale::En);
    assert_eq!(ar.t("Settings"), "الإعدادات");
    assert_eq!(en.t("Settings"), "Settings");
    assert_eq!(I18n::get(Locale::De).t("Settings"), "Einstellungen");
    assert_eq!(I18n::get(Locale::ZhHans).t("Settings"), "设置");

    // explicit id (`#. js-lingui-explicit-id`)
    assert_eq!(ar.t("[Today at] LT"), "[اليوم الساعة] LT");
    assert_eq!(en.t("[Today at] LT"), "[Today at] LT");

    // context
    assert_eq!(ar.t_ctx("team request", "Accepted"), "مقبول");
    let de = I18n::get(Locale::De);
    assert_eq!(de.t_ctx("event answer", "Answer"), "Antworten");
    assert_eq!(de.t("Answer"), "Antwort");
    // an unknown context falls back to the plain key text, not another context
    assert_eq!(de.t_ctx("no such context", "Answer"), "Answer");

    // placeholders and Trans tags
    let text = ar.t_args(
        "{0} since <0/>, server errors {1}",
        &[("0", "99%".into()), ("1", 3.into())],
    );
    assert_eq!(text, "99% منذ <0/>، وأخطاء السيرفر 3");
    let rich = parse_rich(&text);
    assert!(matches!(
        rich[1],
        RichNode::Element {
            index: 0,
            self_closing: true,
            ..
        }
    ));
}

#[test]
fn arabic_has_six_plural_forms() {
    let ar = I18n::get(Locale::Ar);
    let forms: Vec<String> = [0, 1, 2, 3, 11, 100, 102]
        .into_iter()
        .map(|n| ar.t_args(LINES, &[("count", n.into())]))
        .collect();
    assert_eq!(
        forms,
        [
            "لا أسطر",   // zero
            "سطر واحد", // one
            "سطران",    // two
            "3 أسطر",   // few (3–10)
            "11 سطرًا",  // many (11–99)
            "100 سطر",  // other
            "102 سطر",  // other (n % 100 = 2)
        ]
    );
    // a catalogue plural without `zero`: 0 uses the CLDR category's case
    let age = "{min_account_age_days, plural, one {Your account is at least # day old.} other {Your account is at least # days old.}}";
    assert_eq!(
        ar.t_args(age, &[("min_account_age_days", 2.into())]),
        "عمر حسابك يومان على الأقل."
    );
    assert_eq!(
        ar.t_args(age, &[("min_account_age_days", 5.into())]),
        "عمر حسابك 5 أيام على الأقل."
    );
}

#[test]
fn english_and_russian_plurals() {
    let en = I18n::get(Locale::En);
    assert_eq!(en.t_args(LINES, &[("count", 1.into())]), "1 line");
    assert_eq!(en.t_args(LINES, &[("count", 1234.into())]), "1,234 lines");
    assert_eq!(en.t_args(LINES, &[("count", 1.5.into())]), "1.5 lines");
    let ru = I18n::get(Locale::Ru);
    let msg = "{n, plural, one {# файл} few {# файла} many {# файлов} other {# файла}}";
    let got: Vec<String> = [1, 2, 5, 21, 22, 25, 111]
        .into_iter()
        .map(|n| ru.format(msg, &[("n", n.into())]))
        .collect();
    assert_eq!(
        got,
        [
            "1 файл",
            "2 файла",
            "5 файлов",
            "21 файл",
            "22 файла",
            "25 файлов",
            "111 файлов"
        ]
    );
    let ord = "{n, selectordinal, one {#st} two {#nd} few {#rd} other {#th}}";
    let got: Vec<String> = [1, 2, 3, 4, 11, 22]
        .into_iter()
        .map(|n| en.format(ord, &[("n", n.into())]))
        .collect();
    assert_eq!(got, ["1st", "2nd", "3rd", "4th", "11th", "22nd"]);
}

#[test]
fn numbers_follow_the_language() {
    // the same strings Intl.NumberFormat gives (Node 24, CLDR 48)
    let cases = [
        (Locale::En, "1,234.5", "12,345"),
        (Locale::Ar, "1,234.5", "12,345"),
        (Locale::De, "1.234,5", "12.345"),
        (Locale::Fr, "1\u{202f}234,5", "12\u{202f}345"),
        (Locale::Es, "1234,5", "12.345"),
        (Locale::Ru, "1\u{a0}234,5", "12\u{a0}345"),
        (Locale::ZhHans, "1,234.5", "12,345"),
    ];
    for (locale, a, b) in cases {
        let i = I18n::get(locale);
        assert_eq!(i.format_number(1234.5), a, "{locale}");
        assert_eq!(i.format_number(12345), b, "{locale}");
    }
    let en = I18n::get(Locale::En);
    assert_eq!(en.format_number(1.23456), "1.235");
    assert_eq!(en.format_number(-0.0005), "-0.001");
    assert_eq!(en.format_number(f64::NAN), "NaN");
}

#[test]
fn fallbacks() {
    let ar = I18n::get(Locale::Ar);
    // unknown everywhere: the key itself, formatted
    assert_eq!(ar.t("Not a key {x}"), "Not a key ");
    assert_eq!(
        ar.t_args("Not a key {x}", &[("x", "!".into())]),
        "Not a key !"
    );
    assert_eq!(ar.lookup(None, "Not a key"), None);
    // English has no msgstr for these; the key is the text
    let en = I18n::get(Locale::En);
    assert_eq!(en.t("Your password"), "Your password");
    assert!(ar.is_translated(None, "Settings"));
    assert!(!ar.is_translated(None, "Not a key"));
}

#[test]
fn global_handle() {
    zrzur_i18n::set_locale(Locale::Ar);
    assert_eq!(zrzur_i18n::locale(), Locale::Ar);
    assert_eq!(zrzur_i18n::t("Settings"), "الإعدادات");
    let handles: Vec<_> = (0..4)
        .map(|_| std::thread::spawn(|| zrzur_i18n::t("Settings").into_owned()))
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap(), "الإعدادات");
    }
    zrzur_i18n::set_locale(Locale::En);
    assert_eq!(zrzur_i18n::t("Settings"), "Settings");
    assert_eq!(
        zrzur_i18n::t_args(LINES, &[("count", Arg::Int(2))]),
        "2 lines"
    );
}

/// Every translation must parse wherever its source parses, and must not
/// invent placeholders the source does not pass. Prints what it finds.
#[test]
fn catalogue_health() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/i18n");
    let mut broken = Vec::new();
    for locale in available() {
        let path = assets.join(locale.code()).join("messages.po");
        let source = std::fs::read_to_string(&path).unwrap();
        let entries = zrzur_i18n::po::parse(&source).unwrap();
        let mut untranslated = 0;
        let mut fuzzy = 0;
        let mut invalid_source = 0;
        let mut dropped = 0;
        for e in &entries {
            if e.is_header() {
                continue;
            }
            if e.is_fuzzy() {
                fuzzy += 1;
                continue;
            }
            let Some(msg) = e.translation() else {
                untranslated += 1;
                continue;
            };
            let parses = zrzur_i18n::message::is_valid;
            if !parses(&e.msgid) {
                invalid_source += 1;
                println!("{locale}: source shown as written: {:?}", e.msgid);
            }
            if parses(&e.msgid) && !parses(msg) {
                broken.push(format!("{locale}: does not parse: {msg:?}"));
            }
            let names = zrzur_i18n::message::argument_names;
            let (Some(theirs), Some(ours)) = (names(msg), names(&e.msgid)) else {
                continue;
            };
            let extra: Vec<_> = theirs.difference(&ours).collect();
            // a translation may leave a value out (e.g. Arabic "one"/"two"
            // cases spell the number); counted, not an error
            if ours.difference(&theirs).next().is_some() {
                dropped += 1;
            }
            if !extra.is_empty() {
                broken.push(format!("{locale}: unknown {extra:?} in {msg:?}"));
            }
        }
        println!(
            "{locale}: {} entries, {untranslated} untranslated, {fuzzy} fuzzy, \
             {invalid_source} invalid sources, {dropped} translations without some value",
            entries.len() - 1
        );
    }
    for b in &broken {
        println!("{b}");
    }
    assert!(broken.is_empty(), "{} problems, see output", broken.len());
}
