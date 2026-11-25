//! When a schedule next runs, in a time zone (daylight saving included).

use jiff::civil::{Date, Weekday as CivilWeekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp as Instant, ToSpan};
use rtveli_model::{Schedule, Timestamp, Weekday};

/// A run missed by more than this (the computer was off, or Rtveli closed) is skipped, not run late.
pub const GRACE_MS: i64 = 24 * 60 * 60 * 1000;

/// The schedule's first time strictly after `after`, in `tz`.
pub fn next_after(schedule: &Schedule, after: Timestamp, tz: &TimeZone) -> Option<Timestamp> {
    let start = Instant::from_millisecond(after.0).ok()?.to_zoned_datetime(tz.clone()).date();
    // Eight days covers a weekly schedule whose day is today but whose time has passed.
    (0..=7).find_map(|offset| {
        let date: Date = start.checked_add(offset.days()).ok()?;
        if !schedule.runs_on(weekday(date.weekday())) {
            return None;
        }
        let time = date.at(i8::try_from(schedule.hour).ok()?, i8::try_from(schedule.minute).ok()?, 0, 0);
        // In a spring-forward gap the time moves later; in a fall-back fold the first one counts.
        let when = tz.to_ambiguous_zoned_datetime(time).compatible().ok()?.timestamp().as_millisecond();
        (when > after.0).then_some(Timestamp(when))
    })
}

/// What a scheduled workflow should do now.
#[derive(Debug, PartialEq, Eq)]
pub enum Due {
    /// Nothing until `next`.
    Later(Timestamp),
    /// It was due at this time (possibly a little while ago): run it.
    Now(Timestamp),
    /// It was due so long ago that running it now would surprise; skip to the next time.
    Missed(Timestamp),
}

/// Whether a schedule last fired at `since` is due at `now`.
pub fn due(schedule: &Schedule, since: Timestamp, now: Timestamp, tz: &TimeZone) -> Option<Due> {
    let next = next_after(schedule, since, tz)?;
    Some(if next > now {
        Due::Later(next)
    } else if now.0 - next.0 <= GRACE_MS {
        Due::Now(next)
    } else {
        Due::Missed(next)
    })
}

fn weekday(day: CivilWeekday) -> Weekday {
    match day {
        CivilWeekday::Monday => Weekday::Monday,
        CivilWeekday::Tuesday => Weekday::Tuesday,
        CivilWeekday::Wednesday => Weekday::Wednesday,
        CivilWeekday::Thursday => Weekday::Thursday,
        CivilWeekday::Friday => Weekday::Friday,
        CivilWeekday::Saturday => Weekday::Saturday,
        CivilWeekday::Sunday => Weekday::Sunday,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tz: &TimeZone, text: &str) -> Timestamp {
        let civil: jiff::civil::DateTime = text.parse().unwrap();
        Timestamp(tz.to_ambiguous_zoned_datetime(civil).compatible().unwrap().timestamp().as_millisecond())
    }

    fn mondays_at_nine() -> Schedule {
        Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 }
    }

    #[test]
    fn the_next_monday_at_nine() {
        let tz = TimeZone::get("Asia/Tbilisi").unwrap();
        // 2026-11-07 is a Saturday.
        assert_eq!(next_after(&mondays_at_nine(), at(&tz, "2026-11-07T15:00"), &tz), Some(at(&tz, "2026-11-09T09:00")));
        // On a Monday after nine, it's next week's.
        assert_eq!(next_after(&mondays_at_nine(), at(&tz, "2026-11-09T09:00"), &tz), Some(at(&tz, "2026-11-16T09:00")));
        // On a Monday before nine, it's today's.
        assert_eq!(next_after(&mondays_at_nine(), at(&tz, "2026-11-09T08:59"), &tz), Some(at(&tz, "2026-11-09T09:00")));
    }

    #[test]
    fn every_day_and_daylight_saving() {
        let tz = TimeZone::get("Europe/Berlin").unwrap();
        let daily = Schedule { days: vec![], hour: 2, minute: 30 };
        // 2027-03-28 02:30 doesn't exist in Berlin (clocks jump from 02:00 to 03:00): it runs at 03:30.
        let next = next_after(&daily, at(&tz, "2027-03-28T00:00"), &tz).unwrap();
        assert_eq!(next, at(&tz, "2027-03-28T03:30"));
    }

    #[test]
    fn due_now_late_or_missed() {
        let tz = TimeZone::UTC;
        let schedule = mondays_at_nine();
        let since = at(&tz, "2026-11-07T12:00");
        assert_eq!(
            due(&schedule, since, at(&tz, "2026-11-08T12:00"), &tz),
            Some(Due::Later(at(&tz, "2026-11-09T09:00")))
        );
        assert_eq!(
            due(&schedule, since, at(&tz, "2026-11-09T09:00"), &tz),
            Some(Due::Now(at(&tz, "2026-11-09T09:00")))
        );
        // The laptop slept through nine; it runs when it wakes, that day.
        assert_eq!(
            due(&schedule, since, at(&tz, "2026-11-09T13:30"), &tz),
            Some(Due::Now(at(&tz, "2026-11-09T09:00")))
        );
        // Rtveli was closed for days: skip it.
        assert_eq!(
            due(&schedule, since, at(&tz, "2026-11-11T10:00"), &tz),
            Some(Due::Missed(at(&tz, "2026-11-09T09:00")))
        );
    }
}
