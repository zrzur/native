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
    Local
        .timestamp_opt(unix, 0)
        .single()
        .unwrap_or_else(|| Utc::now().with_timezone(&Local))
}

fn fmt(t: DateTime<Local>, pattern: &str) -> String {
    let pattern = intl_pattern(pattern);
    // (lane setx) an Arabic date keeps its order ("14 ديسمبر 2026")
    crate::ui::dir_text::line(intl_tidy(
        t.format_localized(&pattern, chrono_locale()).to_string(),
    ))
    .to_string()
}

/// A `<t:…>` timestamp in a message.
pub fn timestamp(unix: i64, style: TimestampStyle) -> String {
    let t = local(unix);
    match style {
        TimestampStyle::ShortTime => fmt(t, "%H:%M"),
        TimestampStyle::LongTime => fmt(t, "%H:%M:%S"),
        TimestampStyle::ShortDate => fmt(t, "%x"),
        TimestampStyle::LongDate => fmt(t, "%e %B %Y"),
        TimestampStyle::ShortDateTime | TimestampStyle::ShortDateShortTime => {
            fmt(t, "%e %B %Y %H:%M")
        }
        TimestampStyle::LongDateTime => fmt(t, "%A, %e %B %Y %H:%M"),
        TimestampStyle::ShortDateLongTime => fmt(t, "%x %H:%M:%S"),
        TimestampStyle::Relative => from_now(unix),
    }
}

/// "5 minutes ago" style, through the shared catalogue.
pub fn relative(unix: i64) -> String {
    let secs = Utc::now().timestamp() - unix;
    let mins = secs.abs() / 60;
    let t = local(unix);
    if mins < 60 * 24 {
        fmt(t, "%H:%M")
    } else {
        fmt(t, "%e %B %Y")
    }
}

/// dayjs `fromNow()` (the web's `<t:…:R>` and "New messages since …"):
/// "a year ago", "in 3 days", with dayjs's own steps and each language's
/// words from its dayjs locale.
pub fn from_now(unix: i64) -> String {
    from_now_at(unix, Utc::now().timestamp(), zrzur_i18n::locale().code())
}

fn from_now_at(unix: i64, now: i64, lang: &str) -> String {
    let secs = (now - unix) as f64;
    let past = secs >= 0.;
    let s = secs.abs();
    let (m, h, d) = (s / 60., s / 3600., s / 86400.);
    // dayjs relativeTime thresholds
    let (key, n) = if s < 45. {
        ("s", 0)
    } else if s < 90. {
        ("m", 1)
    } else if m < 45. {
        ("mm", m.round() as i64)
    } else if m < 90. {
        ("h", 1)
    } else if h < 22. {
        ("hh", h.round() as i64)
    } else if h < 36. {
        ("d", 1)
    } else if d < 26. {
        ("dd", d.round() as i64)
    } else if d < 46. {
        ("M", 1)
    } else if d < 320. {
        ("MM", (d / 30.4).round().max(2.) as i64)
    } else if d < 548. {
        ("y", 1)
    } else {
        ("yy", (d / 365.).round().max(2.) as i64)
    };
    let word = unit_words(lang, key, n);
    let (future, ago) = match lang {
        "de" => ("in %s", "vor %s"),
        "fr" => ("dans %s", "il y a %s"),
        "es" => ("en %s", "hace %s"),
        "ru" => ("через %s", "%s назад"),
        "ar" => ("بعد %s", "منذ %s"),
        "zh-Hans" => ("%s内", "%s前"),
        _ => ("in %s", "%s ago"),
    };
    (if past { ago } else { future }).replace("%s", &word)
}

fn unit_words(lang: &str, key: &str, n: i64) -> String {
    // Russian counts with three forms (dayjs ru `plural`)
    let ru = |one: &str, few: &str, many: &str| {
        let form = if n % 10 == 1 && n % 100 != 11 {
            one
        } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
            few
        } else {
            many
        };
        format!("{n} {form}")
    };
    let w = |x: &str| x.replace("%d", &n.to_string());
    match (lang, key) {
        ("de", "s") => w("ein paar Sekunden"),
        ("de", "m") => w("einer Minute"),
        ("de", "mm") => w("%d Minuten"),
        ("de", "h") => w("einer Stunde"),
        ("de", "hh") => w("%d Stunden"),
        ("de", "d") => w("einem Tag"),
        ("de", "dd") => w("%d Tagen"),
        ("de", "M") => w("einem Monat"),
        ("de", "MM") => w("%d Monaten"),
        ("de", "y") => w("einem Jahr"),
        ("de", _) => w("%d Jahren"),
        ("fr", "s") => w("quelques secondes"),
        ("fr", "m") => w("une minute"),
        ("fr", "mm") => w("%d minutes"),
        ("fr", "h") => w("une heure"),
        ("fr", "hh") => w("%d heures"),
        ("fr", "d") => w("un jour"),
        ("fr", "dd") => w("%d jours"),
        ("fr", "M") => w("un mois"),
        ("fr", "MM") => w("%d mois"),
        ("fr", "y") => w("un an"),
        ("fr", _) => w("%d ans"),
        ("es", "s") => w("unos segundos"),
        ("es", "m") => w("un minuto"),
        ("es", "mm") => w("%d minutos"),
        ("es", "h") => w("una hora"),
        ("es", "hh") => w("%d horas"),
        ("es", "d") => w("un día"),
        ("es", "dd") => w("%d días"),
        ("es", "M") => w("un mes"),
        ("es", "MM") => w("%d meses"),
        ("es", "y") => w("un año"),
        ("es", _) => w("%d años"),
        ("ru", "s") => w("несколько секунд"),
        ("ru", "m") => w("минуту"),
        ("ru", "mm") => ru("минуту", "минуты", "минут"),
        ("ru", "h") => w("час"),
        ("ru", "hh") => ru("час", "часа", "часов"),
        ("ru", "d") => w("день"),
        ("ru", "dd") => ru("день", "дня", "дней"),
        ("ru", "M") => w("месяц"),
        ("ru", "MM") => ru("месяц", "месяца", "месяцев"),
        ("ru", "y") => w("год"),
        ("ru", _) => ru("год", "года", "лет"),
        ("ar", "s") => w("ثانية واحدة"),
        ("ar", "m") => w("دقيقة واحدة"),
        ("ar", "mm") => w("%d دقائق"),
        ("ar", "h") => w("ساعة واحدة"),
        ("ar", "hh") => w("%d ساعات"),
        ("ar", "d") => w("يوم واحد"),
        ("ar", "dd") => w("%d أيام"),
        ("ar", "M") => w("شهر واحد"),
        ("ar", "MM") => w("%d أشهر"),
        ("ar", "y") => w("عام واحد"),
        ("ar", _) => w("%d أعوام"),
        ("zh-Hans", "s") => w("几秒"),
        ("zh-Hans", "m") => w("1 分钟"),
        ("zh-Hans", "mm") => w("%d 分钟"),
        ("zh-Hans", "h") => w("1 小时"),
        ("zh-Hans", "hh") => w("%d 小时"),
        ("zh-Hans", "d") => w("1 天"),
        ("zh-Hans", "dd") => w("%d 天"),
        ("zh-Hans", "M") => w("1 个月"),
        ("zh-Hans", "MM") => w("%d 个月"),
        ("zh-Hans", "y") => w("1 年"),
        ("zh-Hans", _) => w("%d 年"),
        (_, "s") => w("a few seconds"),
        (_, "m") => w("a minute"),
        (_, "mm") => w("%d minutes"),
        (_, "h") => w("an hour"),
        (_, "hh") => w("%d hours"),
        (_, "d") => w("a day"),
        (_, "dd") => w("%d days"),
        (_, "M") => w("a month"),
        (_, "MM") => w("%d months"),
        (_, "y") => w("a year"),
        (_, _) => w("%d years"),
    }
}

#[cfg(test)]
mod from_now_tests {
    use super::from_now_at;

    #[test]
    fn dayjs_steps_and_words() {
        let now = 1_800_000_000;
        assert_eq!(from_now_at(now - 10, now, "en"), "a few seconds ago");
        assert_eq!(from_now_at(now - 5 * 60, now, "en"), "5 minutes ago");
        assert_eq!(from_now_at(now - 375 * 86400, now, "de"), "vor einem Jahr");
        assert_eq!(from_now_at(now + 3 * 86400, now, "fr"), "dans 3 jours");
        assert_eq!(from_now_at(now - 2 * 3600, now, "ar"), "منذ 2 ساعات");
        assert_eq!(from_now_at(now - 5 * 86400, now, "ru"), "5 дней назад");
        assert_eq!(from_now_at(now - 22 * 86400, now, "ru"), "22 дня назад");
        assert_eq!(from_now_at(now - 3 * 365 * 86400, now, "zh-Hans"), "3 年前");
    }
}

/// Milliseconds since 1970 from a ULID (message and object ids).
pub fn ulid_ms(id: &str) -> i64 {
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    id.bytes().take(10).fold(0i64, |acc, c| {
        let v = ALPHABET
            .iter()
            .position(|a| *a == c.to_ascii_uppercase())
            .unwrap_or(0) as i64;
        acc * 32 + v
    })
}

/// Time shown next to a message: today "14:05", else the date and time.
pub fn message_time(id: &str) -> String {
    let t = local(ulid_ms(id) / 1000);
    if t.date_naive() == Local::now().date_naive() {
        fmt(t, "%H:%M")
    } else {
        fmt(t, "%x %H:%M")
    }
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
///
/// Every language's own order and marks too, whatever the caller wrote:
/// "24. Dez 2026", "24 de diciembre de 2026", "2026年12月24日 周四".
pub fn intl_pattern(pattern: &str) -> std::borrow::Cow<'_, str> {
    shaped(pattern, zrzur_i18n::locale().code())
}

fn shaped<'a>(pattern: &'a str, lang: &str) -> std::borrow::Cow<'a, str> {
    let pattern = if pattern.contains("%e") {
        std::borrow::Cow::Owned(pattern.replace("%e", "%-d"))
    } else {
        std::borrow::Cow::Borrowed(pattern)
    };
    match lang {
        "ar" => {}
        "de" => return pattern.replace("%-d %", "%-d. %").into(),
        "es" => {
            return pattern
                .replace("%-d %B %Y", "%-d de %B de %Y")
                .replace("%-d %B", "%-d de %B")
                .into();
        }
        "ru" => {
            return pattern
                .replace("%-d %B %Y", "%-d %B %Y г.")
                .replace("г. г.", "г.")
                .into();
        }
        "zh-Hans" => {
            // the day of the week after the date, then the time
            let mut p = pattern.into_owned();
            for (from, to) in [
                ("%-d %B %Y", "%Y年%-m月%-d日"),
                ("%-d %b %Y", "%Y年%-m月%-d日"),
                ("%-d %b", "%-m月%-d日"),
                ("%-d %B", "%-m月%-d日"),
                ("%B %Y", "%Y年%-m月"),
                ("%b %Y", "%Y年%-m月"),
            ] {
                p = p.replace(from, to);
            }
            for day in ["%a", "%A"] {
                for sep in [", ", " "] {
                    if let Some(rest) = p.strip_prefix(&format!("{day}{sep}")) {
                        let (date, time) = match rest.find("%H") {
                            Some(i) => (
                                rest[..i].trim_end_matches([',', ' ']),
                                format!(" {}", &rest[i..]),
                            ),
                            None => (rest, String::new()),
                        };
                        p = format!("{date} {day}{time}");
                    }
                }
            }
            // chrono's short day is one character ("四")
            return p.replace("%a", "周%a").into();
        }
        _ => return pattern,
    }
    if !(pattern.contains("%a") || pattern.contains(", ")) {
        return pattern;
    }
    let p = pattern.replace("%a", "%A").replace(", ", "، ");
    // the weekday before the rest of the date takes a comma
    std::borrow::Cow::Owned(p.replace("%A %", "%A، %"))
}

/// A month over a calendar: "December 2026", "diciembre de 2026",
/// "Декабрь 2026" (chrono only knows the form after a day, "декабря").
pub fn month_title(year: i32, month: u32) -> String {
    let name = crate::ui::settings::birth_month::month_name(month);
    match zrzur_i18n::locale().code() {
        "zh-Hans" => format!("{year}年{month}月"),
        "es" => format!("{name} de {year}"),
        _ => format!("{name} {year}"),
    }
}

/// (lane rtlfix) chrono's Arabic names as Intl writes them: no tatweel
/// ("الجمعـة" -> "الجمعة").
pub fn intl_tidy(s: String) -> String {
    if s.contains('\u{640}') {
        s.replace('\u{640}', "")
    } else {
        s
    }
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

#[cfg(test)]
mod shape_tests {
    use super::shaped;

    fn say(pattern: &str, lang: &str, locale: chrono::Locale) -> String {
        let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 24)
            .unwrap()
            .and_hms_opt(21, 0, 0)
            .unwrap()
            .and_utc();
        at.format_localized(&shaped(pattern, lang), locale)
            .to_string()
    }

    #[test]
    fn dates_in_each_language() {
        use chrono::Locale as L;
        assert_eq!(say("%e %B %Y", "de", L::de_DE), "24. Dezember 2026");
        assert_eq!(say("%a, %-d %b %Y", "de", L::de_DE), "Do, 24. Dez 2026");
        assert_eq!(
            say("%A, %-d. %B", "de", L::de_DE),
            "Donnerstag, 24. Dezember"
        );
        assert_eq!(say("%e %B %Y", "es", L::es_ES), "24 de diciembre de 2026");
        assert_eq!(
            say("%A, %-d de %B", "es", L::es_ES),
            "jueves, 24 de diciembre"
        );
        assert_eq!(say("%e %B %Y", "ru", L::ru_RU), "24 декабря 2026 г.");
        assert_eq!(say("%e %B %Y", "en", L::en_US), "24 December 2026");
        assert_eq!(say("%e %B %Y", "ar", L::ar_SA), "24 ديسمبر 2026");
        assert_eq!(
            say("%a, %-d %b %Y", "zh-Hans", L::zh_CN),
            "2026年12月24日 周四"
        );
        assert_eq!(
            say("%a, %-d %b, %H:%M", "zh-Hans", L::zh_CN),
            "12月24日 周四 21:00"
        );
        assert_eq!(say("%-m月%-d日%a", "zh-Hans", L::zh_CN), "12月24日周四");
        assert_eq!(
            say("%A, %e %B %Y %H:%M", "zh-Hans", L::zh_CN),
            "2026年12月24日 星期四 21:00"
        );
    }
}
