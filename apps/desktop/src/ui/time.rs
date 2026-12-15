//! Dates and times in the person's language (the web's `dayjs` formats).

use chrono::{DateTime, Local, TimeZone, Utc};
use zrzur_markdown::TimestampStyle;

fn chrono_locale() -> chrono::Locale {
    use chrono::Locale as L;
    match zrzur_i18n::locale().code() {
        "ar" => L::ar_SA,
        "de" => L::de_DE,
        "fr" => L::fr_FR,
        "es" => L::es_ES,
        "ru" => L::ru_RU,
        "zh-Hans" => L::zh_CN,
        _ => L::en_US,
    }
}

fn local(unix: i64) -> DateTime<Local> {
    Local.timestamp_opt(unix, 0).single().unwrap_or_else(|| Utc::now().with_timezone(&Local))
}

fn fmt(t: DateTime<Local>, pattern: &str) -> String {
    // (lane setx) the long date in each language's own shape, as
    // pages/badges.rs ("14. Dezember 2026", "2026年12月14日")
    let long = match zrzur_i18n::locale().code() {
        "de" => "%-d. %B %Y",
        "es" => "%-d de %B de %Y",
        "ru" => "%-d %B %Y г.",
        "zh-Hans" => "%Y年%-m月%-d日",
        _ => "%-d %B %Y",
    };
    let pattern = pattern.replace("%e %B %Y", long);
    let pattern = intl_pattern(&pattern);
    // (lane setx) an Arabic date keeps its order ("14 ديسمبر 2026")
    crate::ui::dir_text::line(intl_tidy(t.format_localized(&pattern, chrono_locale()).to_string())).to_string()
}

/// A `<t:…>` timestamp in a message.
pub fn timestamp(unix: i64, style: TimestampStyle) -> String {
    let t = local(unix);
    match style {
        TimestampStyle::ShortTime => fmt(t, "%H:%M"),
        TimestampStyle::LongTime => fmt(t, "%H:%M:%S"),
        TimestampStyle::ShortDate => fmt(t, "%x"),
        TimestampStyle::LongDate => fmt(t, "%e %B %Y"),
        TimestampStyle::ShortDateTime | TimestampStyle::ShortDateShortTime => fmt(t, "%e %B %Y %H:%M"),
        TimestampStyle::LongDateTime => fmt(t, "%A, %e %B %Y %H:%M"),
        TimestampStyle::ShortDateLongTime => fmt(t, "%x %H:%M:%S"),
        TimestampStyle::Relative => relative(unix),
    }
}

/// "5 minutes ago" style, through the shared catalogue.
pub fn relative(unix: i64) -> String {
    let secs = Utc::now().timestamp() - unix;
    let mins = secs.abs() / 60;
    let t = local(unix);
    if mins < 60 * 24 { fmt(t, "%H:%M") } else { fmt(t, "%e %B %Y") }
}

/// Milliseconds since 1970 from a ULID (message and object ids).
pub fn ulid_ms(id: &str) -> i64 {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    id.bytes().take(10).fold(0i64, |acc, c| {
        let v = ALPHABET.iter().position(|a| *a == c.to_ascii_uppercase()).unwrap_or(0) as i64;
        acc * 32 + v
    })
}

/// Time shown next to a message: today "14:05", else the date and time.
pub fn message_time(id: &str) -> String {
    let t = local(ulid_ms(id) / 1000);
    if t.date_naive() == Local::now().date_naive() { fmt(t, "%H:%M") } else { fmt(t, "%x %H:%M") }
}

/// Short time on grouped messages (shown on hover).
pub fn short_time(id: &str) -> String {
    fmt(local(ulid_ms(id) / 1000), "%H:%M")
}

/// The date between two days of messages.
pub fn day_label(id: &str) -> String {
    fmt(local(ulid_ms(id) / 1000), "%e %B %Y").trim().to_owned()
}

pub fn same_day(a: &str, b: &str) -> bool {
    local(ulid_ms(a) / 1000).date_naive() == local(ulid_ms(b) / 1000).date_naive()
}

/// (lane rtlfix) A chrono pattern in the shape `Intl.DateTimeFormat` gives
/// Arabic: the weekday in full ("الجمعة", Intl's `weekday: "short"` is the
/// whole name in Arabic; chrono's `%a` is one letter) followed by the
/// Arabic comma, and "،" between the parts ("الجمعة، 20 نوفمبر، 18:00").
/// Other languages unchanged.
pub fn intl_pattern(pattern: &str) -> std::borrow::Cow<'_, str> {
    if zrzur_i18n::locale().code() != "ar" || !(pattern.contains("%a") || pattern.contains(", ")) {
        return std::borrow::Cow::Borrowed(pattern);
    }
    let p = pattern.replace("%a", "%A").replace(", ", "، ");
    // the weekday before the rest of the date takes a comma
    std::borrow::Cow::Owned(p.replace("%A %", "%A، %"))
}

/// (lane rtlfix) chrono's Arabic names as Intl writes them: no tatweel
/// ("الجمعـة" -> "الجمعة").
pub fn intl_tidy(s: String) -> String {
    if s.contains('\u{640}') { s.replace('\u{640}', "") } else { s }
}

/// (lane rtlfix) dayjs `ddd` in Arabic (dayjs/locale/ar weekdaysShort,
/// "جمعة"); `None` in the other languages (chrono's `%a` matches them).
pub fn dayjs_ar_ddd(weekday: chrono::Weekday) -> Option<&'static str> {
    if zrzur_i18n::locale().code() != "ar" {
        return None;
    }
    const SHORT: [&str; 7] = ["أحد", "إثنين", "ثلاثاء", "أربعاء", "خميس", "جمعة", "سبت"];
    Some(SHORT[weekday.num_days_from_sunday() as usize])
}
