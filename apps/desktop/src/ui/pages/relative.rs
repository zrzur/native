//! `Intl.RelativeTimeFormat(locale, { numeric: "auto" })` for minutes,
//! hours and days in the app's seven languages: the browser's own words
//! (CLDR), which the web uses without a catalogue entry. Plurals go
//! through the catalogue's ICU formatter, so each language counts its own way.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Minute,
    Hour,
    Day,
}

/// CLDR "long" patterns, future and past, as ICU plural messages.
fn patterns(lang: &str, unit: Unit) -> (&'static str, &'static str) {
    use Unit::*;
    match (lang, unit) {
        ("de", Minute) => (
            "{0, plural, one {in # Minute} other {in # Minuten}}",
            "{0, plural, one {vor # Minute} other {vor # Minuten}}",
        ),
        ("de", Hour) => (
            "{0, plural, one {in # Stunde} other {in # Stunden}}",
            "{0, plural, one {vor # Stunde} other {vor # Stunden}}",
        ),
        ("de", Day) => (
            "{0, plural, one {in # Tag} other {in # Tagen}}",
            "{0, plural, one {vor # Tag} other {vor # Tagen}}",
        ),
        ("fr", Minute) => (
            "{0, plural, one {dans # minute} other {dans # minutes}}",
            "{0, plural, one {il y a # minute} other {il y a # minutes}}",
        ),
        ("fr", Hour) => (
            "{0, plural, one {dans # heure} other {dans # heures}}",
            "{0, plural, one {il y a # heure} other {il y a # heures}}",
        ),
        ("fr", Day) => (
            "{0, plural, one {dans # jour} other {dans # jours}}",
            "{0, plural, one {il y a # jour} other {il y a # jours}}",
        ),
        ("es", Minute) => (
            "{0, plural, one {dentro de # minuto} other {dentro de # minutos}}",
            "{0, plural, one {hace # minuto} other {hace # minutos}}",
        ),
        ("es", Hour) => (
            "{0, plural, one {dentro de # hora} other {dentro de # horas}}",
            "{0, plural, one {hace # hora} other {hace # horas}}",
        ),
        ("es", Day) => (
            "{0, plural, one {dentro de # día} other {dentro de # días}}",
            "{0, plural, one {hace # día} other {hace # días}}",
        ),
        ("ru", Minute) => (
            "{0, plural, one {через # минуту} few {через # минуты} many {через # минут} other {через # минуты}}",
            "{0, plural, one {# минуту назад} few {# минуты назад} many {# минут назад} other {# минуты назад}}",
        ),
        ("ru", Hour) => (
            "{0, plural, one {через # час} few {через # часа} many {через # часов} other {через # часа}}",
            "{0, plural, one {# час назад} few {# часа назад} many {# часов назад} other {# часа назад}}",
        ),
        ("ru", Day) => (
            "{0, plural, one {через # день} few {через # дня} many {через # дней} other {через # дня}}",
            "{0, plural, one {# день назад} few {# дня назад} many {# дней назад} other {# дня назад}}",
        ),
        ("ar", Minute) => (
            "{0, plural, zero {خلال # دقيقة} one {خلال دقيقة واحدة} two {خلال دقيقتين} few {خلال # دقائق} many {خلال # دقيقة} other {خلال # دقيقة}}",
            "{0, plural, zero {قبل # دقيقة} one {قبل دقيقة واحدة} two {قبل دقيقتين} few {قبل # دقائق} many {قبل # دقيقة} other {قبل # دقيقة}}",
        ),
        ("ar", Hour) => (
            "{0, plural, zero {خلال # ساعة} one {خلال ساعة واحدة} two {خلال ساعتين} few {خلال # ساعات} many {خلال # ساعة} other {خلال # ساعة}}",
            "{0, plural, zero {قبل # ساعة} one {قبل ساعة واحدة} two {قبل ساعتين} few {قبل # ساعات} many {قبل # ساعة} other {قبل # ساعة}}",
        ),
        ("ar", Day) => (
            "{0, plural, zero {خلال # يوم} one {خلال يوم واحد} two {خلال يومين} few {خلال # أيام} many {خلال # يومًا} other {خلال # يوم}}",
            "{0, plural, zero {قبل # يوم} one {قبل يوم واحد} two {قبل يومين} few {قبل # أيام} many {قبل # يومًا} other {قبل # يوم}}",
        ),
        ("zh-Hans", Minute) => (
            "{0, plural, other {#分钟后}}",
            "{0, plural, other {#分钟前}}",
        ),
        ("zh-Hans", Hour) => (
            "{0, plural, other {#小时后}}",
            "{0, plural, other {#小时前}}",
        ),
        ("zh-Hans", Day) => ("{0, plural, other {#天后}}", "{0, plural, other {#天前}}"),
        (_, Minute) => (
            "{0, plural, one {in # minute} other {in # minutes}}",
            "{0, plural, one {# minute ago} other {# minutes ago}}",
        ),
        (_, Hour) => (
            "{0, plural, one {in # hour} other {in # hours}}",
            "{0, plural, one {# hour ago} other {# hours ago}}",
        ),
        (_, Day) => (
            "{0, plural, one {in # day} other {in # days}}",
            "{0, plural, one {# day ago} other {# days ago}}",
        ),
    }
}

/// The `numeric: "auto"` words for 0 and ±1 (CLDR "relative-type").
fn auto_word(lang: &str, unit: Unit, value: i64) -> Option<&'static str> {
    use Unit::*;
    Some(match (lang, unit, value) {
        ("de", Minute, 0) => "in dieser Minute",
        ("de", Hour, 0) => "in dieser Stunde",
        ("de", Day, 0) => "heute",
        ("de", Day, 1) => "morgen",
        ("de", Day, -1) => "gestern",
        ("fr", Minute, 0) => "cette minute-ci",
        ("fr", Hour, 0) => "cette heure-ci",
        ("fr", Day, 0) => "aujourd’hui",
        ("fr", Day, 1) => "demain",
        ("fr", Day, -1) => "hier",
        ("es", Minute, 0) => "este minuto",
        ("es", Hour, 0) => "esta hora",
        ("es", Day, 0) => "hoy",
        ("es", Day, 1) => "mañana",
        ("es", Day, -1) => "ayer",
        ("ru", Minute, 0) => "в эту минуту",
        ("ru", Hour, 0) => "в этот час",
        ("ru", Day, 0) => "сегодня",
        ("ru", Day, 1) => "завтра",
        ("ru", Day, -1) => "вчера",
        ("ar", Minute, 0) => "هذه الدقيقة",
        ("ar", Hour, 0) => "الساعة الحالية",
        ("ar", Day, 0) => "اليوم",
        ("ar", Day, 1) => "غدًا",
        ("ar", Day, -1) => "أمس",
        ("zh-Hans", Minute, 0) => "此刻",
        ("zh-Hans", Hour, 0) => "这一时间 / 此时",
        ("zh-Hans", Day, 0) => "今天",
        ("zh-Hans", Day, 1) => "明天",
        ("zh-Hans", Day, -1) => "昨天",
        (_, Minute, 0) => "this minute",
        (_, Hour, 0) => "this hour",
        (_, Day, 0) => "today",
        (_, Day, 1) => "tomorrow",
        (_, Day, -1) => "yesterday",
        _ => return None,
    })
}

/// `format.format(value, unit)` with `numeric: "auto"`.
pub fn format(value: i64, unit: Unit) -> String {
    let lang = zrzur_i18n::locale().code();
    if let Some(word) = auto_word(lang, unit, value) {
        return word.to_owned();
    }
    let (future, past) = patterns(lang, unit);
    let message = if value < 0 { past } else { future };
    zrzur_i18n::current().format(message, &[("0", zrzur_i18n::Arg::from(value.abs()))])
}

/// `startsIn`: "in 3 hours", "tomorrow", "in 5 days" (or "… ago").
pub fn starts_in(starts_at_ms: i64, now_ms: i64) -> String {
    let minutes = ((starts_at_ms - now_ms) as f64 / 60_000.).round() as i64;
    if minutes.abs() < 60 {
        return format(minutes, Unit::Minute);
    }
    let hours = (minutes as f64 / 60.).round() as i64;
    if hours.abs() < 24 {
        return format(hours, Unit::Hour);
    }
    format((hours as f64 / 24.).round() as i64, Unit::Day)
}
