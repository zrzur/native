//! The web's `useDurationFormat()` (`Intl.DurationFormat(locale, { style:
//! "long" })`) for one unit: the browser's own words (CLDR), which the web
//! uses without a catalogue entry. Plurals go through the catalogue's ICU
//! formatter, so each language counts its own way.

#[derive(Clone, Copy)]
enum Unit {
    Second,
    Minute,
    Hour,
}

fn pattern(lang: &str, unit: Unit) -> &'static str {
    use Unit::*;
    match (lang, unit) {
        ("de", Second) => "{0, plural, one {# Sekunde} other {# Sekunden}}",
        ("de", Minute) => "{0, plural, one {# Minute} other {# Minuten}}",
        ("de", Hour) => "{0, plural, one {# Stunde} other {# Stunden}}",
        ("fr", Second) => "{0, plural, one {# seconde} other {# secondes}}",
        ("fr", Minute) => "{0, plural, one {# minute} other {# minutes}}",
        ("fr", Hour) => "{0, plural, one {# heure} other {# heures}}",
        ("es", Second) => "{0, plural, one {# segundo} other {# segundos}}",
        ("es", Minute) => "{0, plural, one {# minuto} other {# minutos}}",
        ("es", Hour) => "{0, plural, one {# hora} other {# horas}}",
        ("ru", Second) => {
            "{0, plural, one {# секунда} few {# секунды} many {# секунд} other {# секунды}}"
        }
        ("ru", Minute) => {
            "{0, plural, one {# минута} few {# минуты} many {# минут} other {# минуты}}"
        }
        ("ru", Hour) => "{0, plural, one {# час} few {# часа} many {# часов} other {# часа}}",
        ("ar", Second) => {
            "{0, plural, zero {# ثانية} one {ثانية واحدة} two {ثانيتان} few {# ثوانٍ} many {# ثانية} other {# ثانية}}"
        }
        ("ar", Minute) => {
            "{0, plural, zero {# دقيقة} one {دقيقة واحدة} two {دقيقتان} few {# دقائق} many {# دقيقة} other {# دقيقة}}"
        }
        ("ar", Hour) => {
            "{0, plural, zero {# ساعة} one {ساعة واحدة} two {ساعتان} few {# ساعات} many {# ساعة} other {# ساعة}}"
        }
        ("zh-Hans", Second) => "{0, plural, other {#秒钟}}",
        ("zh-Hans", Minute) => "{0, plural, other {#分钟}}",
        ("zh-Hans", Hour) => "{0, plural, other {#小时}}",
        (_, Second) => "{0, plural, one {# second} other {# seconds}}",
        (_, Minute) => "{0, plural, one {# minute} other {# minutes}}",
        (_, Hour) => "{0, plural, one {# hour} other {# hours}}",
    }
}

/// A number of seconds in the largest whole unit: 600 → "10 minutes",
/// 7200 → "2 hours", 30 → "30 seconds" (`ChannelsSettings` `seconds()`).
pub fn duration(seconds: u64) -> String {
    let (n, unit) = if seconds != 0 && seconds % 3600 == 0 {
        (seconds / 3600, Unit::Hour)
    } else if seconds != 0 && seconds % 60 == 0 {
        (seconds / 60, Unit::Minute)
    } else {
        (seconds, Unit::Second)
    };
    let lang = zrzur_i18n::locale().code();
    zrzur_i18n::current().format(
        pattern(lang, unit),
        &[("0", zrzur_i18n::Arg::from(n as i64))],
    )
}
