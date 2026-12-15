//! Port of `components/app/interface/saved/savedModel.ts`: saved messages
//! and reminders, the parts that decide without drawing. "Tonight" and
//! "tomorrow morning" are worked out on the person's own clock (pass
//! `chrono::Local::now()`), then sent to the server as one instant.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use serde_json::Value;

/// `TONIGHT_HOUR`: when "tonight" is.
pub const TONIGHT_HOUR: u32 = 20;
/// `MORNING_HOUR`: when "tomorrow morning" is.
pub const MORNING_HOUR: u32 = 9;
/// `TONIGHT_LEAD_MS`: "tonight" is offered until this long before it.
const TONIGHT_LEAD_MS: i64 = 30 * 60_000;
/// `NIGHT_OWL_HOUR`: before this hour, "tomorrow morning" is today's.
const NIGHT_OWL_HOUR: u32 = 4;
/// `MAX_DAYS_AHEAD`: furthest ahead a reminder can be set.
pub const MAX_DAYS_AHEAD: i64 = 366;

/// `ReminderPreset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReminderPreset {
    In20m,
    In1h,
    Tonight,
    Morning,
}

impl ReminderPreset {
    /// The web's id: "20m", "1h", "tonight", "morning".
    pub fn id(self) -> &'static str {
        match self {
            Self::In20m => "20m",
            Self::In1h => "1h",
            Self::Tonight => "tonight",
            Self::Morning => "morning",
        }
    }
}

/// `PresetTime`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetTime<Tz: TimeZone> {
    pub preset: ReminderPreset,
    pub at: DateTime<Tz>,
    /// "morning" only: the morning is today's (up past midnight)
    pub same_day: bool,
}

/// `savedRemindersEnabled`: `features.saved_reminders === true` in the
/// server's configuration (`GET /`); anything else is off.
pub fn saved_reminders_enabled(configuration: Option<&Value>) -> bool {
    configuration
        .and_then(|c| c.get("features"))
        .and_then(|f| f.get("saved_reminders"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// A wall time on the given local day, as JavaScript's local setters give
/// it (in a skipped hour, the time after the gap).
fn local_at<Tz: TimeZone>(tz: &Tz, date: NaiveDate, hour: u32, minute: u32) -> DateTime<Tz> {
    let naive: NaiveDateTime = date.and_hms_opt(hour, minute, 0).unwrap_or_default();
    tz.from_local_datetime(&naive)
        .earliest()
        .or_else(|| {
            tz.from_local_datetime(&(naive + Duration::hours(1)))
                .earliest()
        })
        .unwrap_or_else(|| tz.from_utc_datetime(&naive))
}

/// `presetTimes`: the ready-made times for "Remind me", on the device's own
/// clock: in 20 minutes, in 1 hour, tonight (until half an hour before),
/// tomorrow morning (today's morning before 04:00).
pub fn preset_times<Tz: TimeZone>(now: &DateTime<Tz>) -> Vec<PresetTime<Tz>> {
    let tz = now.timezone();
    let mut list = vec![
        PresetTime {
            preset: ReminderPreset::In20m,
            at: now.clone() + Duration::minutes(20),
            same_day: false,
        },
        PresetTime {
            preset: ReminderPreset::In1h,
            at: now.clone() + Duration::minutes(60),
            same_day: false,
        },
    ];
    let today = now.date_naive();
    let tonight = local_at(&tz, today, TONIGHT_HOUR, 0);
    if tonight.timestamp_millis() - now.timestamp_millis() >= TONIGHT_LEAD_MS {
        list.push(PresetTime {
            preset: ReminderPreset::Tonight,
            at: tonight,
            same_day: false,
        });
    }
    let same_day = now.hour() < NIGHT_OWL_HOUR;
    let day = if same_day {
        today
    } else {
        today.succ_opt().unwrap_or(today)
    };
    list.push(PresetTime {
        preset: ReminderPreset::Morning,
        at: local_at(&tz, day, MORNING_HOUR, 0),
        same_day,
    });
    list
}

/// `DueProblem`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueProblem {
    /// `"past"`
    Past,
    /// `"too-far"`
    TooFar,
}

/// `dueProblem`: what is wrong with a picked time (ms), if anything.
pub fn due_problem(at_ms: Option<i64>, now_ms: i64) -> Option<DueProblem> {
    match at_ms {
        None => Some(DueProblem::Past),
        Some(at) if at <= now_ms => Some(DueProblem::Past),
        Some(at) if at > now_ms + MAX_DAYS_AHEAD * 24 * 60 * 60_000 => Some(DueProblem::TooFar),
        _ => None,
    }
}

/// `suggestedCustomTime`: the time first shown in "Pick a time": the next
/// half hour, an hour on.
pub fn suggested_custom_time<Tz: TimeZone>(now: &DateTime<Tz>) -> DateTime<Tz> {
    let at = now.clone() + Duration::minutes(60);
    let minutes = at.minute();
    let hour_start = at.clone()
        - Duration::minutes(minutes as i64)
        - Duration::seconds(at.second() as i64)
        - Duration::nanoseconds(at.nanosecond() as i64);
    let add = if minutes == 0 {
        0
    } else if minutes <= 30 {
        30
    } else {
        60
    };
    hour_start + Duration::minutes(add)
}

/// `ReminderLike`: `due_at` and `delivered_at` (ms).
pub trait ReminderLike {
    fn due_at(&self) -> i64;
    fn delivered_at(&self) -> Option<i64>;
}

/// `splitReminders`: `(waiting, due)`: waiting soonest first, delivered
/// newest first.
pub fn split_reminders<T: ReminderLike + Clone>(list: &[T]) -> (Vec<T>, Vec<T>) {
    let mut waiting: Vec<T> = list
        .iter()
        .filter(|r| r.delivered_at().is_none())
        .cloned()
        .collect();
    waiting.sort_by_key(|r| r.due_at());
    let mut due: Vec<T> = list
        .iter()
        .filter(|r| r.delivered_at().is_some())
        .cloned()
        .collect();
    due.sort_by_key(|r| std::cmp::Reverse(r.delivered_at()));
    (waiting, due)
}

/// `canAddReminder`: whether another reminder fits under the limit.
pub fn can_add_reminder(waiting: usize, max: Option<usize>) -> bool {
    max.is_none_or(|m| waiting < m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, FixedOffset};
    use serde_json::json;

    /// A moment on the device's clock (Vienna in winter, +01:00).
    fn local(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .unwrap()
    }
    fn by(now: &DateTime<FixedOffset>, p: ReminderPreset) -> Option<PresetTime<FixedOffset>> {
        preset_times(now).into_iter().find(|t| t.preset == p)
    }
    use ReminderPreset::*;

    #[test]
    fn feature_switch_only_clear_yes() {
        assert!(saved_reminders_enabled(Some(
            &json!({"features": {"saved_reminders": true}})
        )));
        for c in [
            None,
            Some(json!(null)),
            Some(json!({})),
            Some(json!({"features": {}})),
            Some(json!({"features": {"saved_reminders": false}})),
            Some(json!({"features": {"saved_reminders": "yes"}})),
        ] {
            assert!(!saved_reminders_enabled(c.as_ref()));
        }
    }

    #[test]
    fn minutes_from_now() {
        let now = local(2026, 11, 19, 14, 10);
        assert_eq!(
            (by(&now, In20m).unwrap().at - now).num_milliseconds(),
            20 * 60_000
        );
        assert_eq!(
            (by(&now, In1h).unwrap().at - now).num_milliseconds(),
            60 * 60_000
        );
    }

    #[test]
    fn tonight_is_20() {
        assert_eq!(
            by(&local(2026, 11, 19, 14, 10), Tonight).unwrap().at,
            local(2026, 11, 19, 20, 0)
        );
        assert!(by(&local(2026, 11, 19, 19, 30), Tonight).is_some());
        assert!(by(&local(2026, 11, 19, 19, 31), Tonight).is_none());
        assert!(by(&local(2026, 11, 19, 22, 0), Tonight).is_none());
    }

    #[test]
    fn morning_next_day() {
        let m = by(&local(2026, 11, 19, 23, 50), Morning).unwrap();
        assert_eq!(m.at, local(2026, 11, 20, 9, 0));
        assert!(!m.same_day);
        assert_eq!(
            by(&local(2026, 11, 30, 12, 0), Morning).unwrap().at,
            local(2026, 12, 1, 9, 0)
        );
        assert_eq!(
            by(&local(2026, 12, 31, 12, 0), Morning).unwrap().at,
            local(2027, 1, 1, 9, 0)
        );
    }

    #[test]
    fn after_midnight_same_day() {
        let m = by(&local(2026, 11, 20, 1, 30), Morning).unwrap();
        assert_eq!(m.at, local(2026, 11, 20, 9, 0));
        assert!(m.same_day);
        assert_eq!(
            by(&local(2026, 11, 20, 4, 0), Morning).unwrap().at,
            local(2026, 11, 21, 9, 0)
        );
    }

    #[test]
    fn every_time_ahead_in_order() {
        for hour in [0, 3, 4, 9, 12, 19, 20, 23] {
            let now = local(2026, 3, 28, hour, 45);
            let list = preset_times(&now);
            assert_eq!(list[0].preset, In20m);
            assert_eq!(list[1].preset, In1h);
            assert!(list.iter().all(|t| t.at > now));
        }
    }

    #[test]
    fn morning_is_nine_on_the_wall() {
        for now in [local(2026, 3, 28, 22, 0), local(2026, 3, 7, 22, 0)] {
            let m = by(&now, Morning).unwrap().at;
            assert_eq!((m.hour(), m.minute()), (9, 0));
            assert_eq!(m.day(), now.day() + 1);
        }
    }

    #[test]
    fn picked_time_rules() {
        let now = local(2026, 11, 19, 12, 0).timestamp_millis();
        let ms = |d: DateTime<FixedOffset>| Some(d.timestamp_millis());
        assert_eq!(due_problem(None, now), Some(DueProblem::Past));
        assert_eq!(due_problem(Some(now), now), Some(DueProblem::Past));
        assert_eq!(
            due_problem(ms(local(2026, 11, 19, 11, 59)), now),
            Some(DueProblem::Past)
        );
        assert_eq!(due_problem(ms(local(2026, 11, 19, 12, 1)), now), None);
        assert_eq!(due_problem(ms(local(2027, 11, 19, 12, 0)), now), None);
        assert_eq!(
            due_problem(ms(local(2027, 11, 21, 12, 0)), now),
            Some(DueProblem::TooFar)
        );
    }

    #[test]
    fn suggested_half_hours() {
        assert_eq!(
            suggested_custom_time(&local(2026, 11, 19, 12, 10)),
            local(2026, 11, 19, 13, 30)
        );
        assert_eq!(
            suggested_custom_time(&local(2026, 11, 19, 12, 40)),
            local(2026, 11, 19, 14, 0)
        );
        assert_eq!(
            suggested_custom_time(&local(2026, 11, 19, 12, 0)),
            local(2026, 11, 19, 13, 0)
        );
        assert_eq!(
            suggested_custom_time(&local(2026, 11, 19, 23, 50)),
            local(2026, 11, 20, 1, 0)
        );
    }

    #[derive(Clone)]
    struct R(&'static str, i64, Option<i64>);
    impl ReminderLike for R {
        fn due_at(&self) -> i64 {
            self.1
        }
        fn delivered_at(&self) -> Option<i64> {
            self.2
        }
    }

    #[test]
    fn reminders_list() {
        let (waiting, due) = split_reminders(&[
            R("a", 30, None),
            R("b", 10, Some(11)),
            R("c", 20, None),
            R("d", 5, Some(40)),
            R("e", 25, None),
        ]);
        assert_eq!(
            waiting.iter().map(|r| r.0).collect::<Vec<_>>(),
            ["c", "e", "a"]
        );
        assert_eq!(due.iter().map(|r| r.0).collect::<Vec<_>>(), ["d", "b"]);
        assert!(can_add_reminder(9, Some(10)));
        assert!(!can_add_reminder(10, Some(10)));
        assert!(can_add_reminder(3, None));
    }
}
