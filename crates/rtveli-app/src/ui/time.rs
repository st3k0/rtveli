//! Times as the window shows them, in this computer's time zone: "09:12" today, "Yesterday",
//! "Mon 9 Nov".

use jiff::civil::Date;
use jiff::tz::TimeZone;
use rtveli_core::model::{Schedule, Timestamp, Weekday};
use rtveli_i18n::{mark, tr, trf};

/// Days of the week, short, Monday first.
const WEEKDAYS: [&str; 7] = [mark("Mon"), mark("Tue"), mark("Wed"), mark("Thu"), mark("Fri"), mark("Sat"), mark("Sun")];
/// Months, short.
const MONTHS: [&str; 12] = [
    mark("Jan"),
    mark("Feb"),
    mark("Mar"),
    mark("Apr"),
    mark("May"),
    mark("Jun"),
    mark("Jul"),
    mark("Aug"),
    mark("Sep"),
    mark("Oct"),
    mark("Nov"),
    mark("Dec"),
];

fn zoned(at: Timestamp) -> Option<jiff::ZonedDateTime> {
    jiff::Timestamp::from_millisecond(at.0).ok().map(|t| t.to_zoned_datetime(TimeZone::system()))
}

/// The day a time falls on here.
pub fn date(at: Timestamp) -> Option<Date> {
    zoned(at).map(|z| z.date())
}

/// "09:12"
pub fn clock(at: Timestamp) -> String {
    zoned(at).map(|z| z.strftime("%H:%M").to_string()).unwrap_or_default()
}

/// A day separator: "Today", "Yesterday", "Mon 9 Nov".
pub fn day(at: Timestamp, now: Timestamp) -> String {
    match (date(at), date(now)) {
        (Some(day), Some(today)) if day == today => tr("Today"),
        (Some(day), Some(today)) if today.yesterday().ok() == Some(day) => tr("Yesterday"),
        (Some(day), _) => weekday_day_month(day),
        _ => String::new(),
    }
}

/// A day a report names ("2026-11-09") as a date. It is the workspace's civil date already, so
/// no time zone comes into reading it: the day it names is the day shown, wherever this window is.
pub fn civil(date: &str) -> Option<Date> {
    date.parse().ok()
}

/// A date's weekday, short: "Mon".
pub fn weekday_of(day: Date) -> String {
    WEEKDAYS.get(usize::try_from(day.weekday().to_monday_zero_offset()).unwrap_or(0)).map(|w| tr(w)).unwrap_or_default()
}

fn month_of(day: Date) -> String {
    MONTHS.get(usize::try_from(day.month() - 1).unwrap_or(0)).map(|m| tr(m)).unwrap_or_default()
}

/// "9 Nov"
pub fn day_month(day: Date) -> String {
    trf("{day} {month}", &[("day", &day.day().to_string()), ("month", &month_of(day))])
}

/// "Mon 9 Nov"
pub fn weekday_day_month(day: Date) -> String {
    trf(
        "{weekday} {day} {month}",
        &[("weekday", &weekday_of(day)), ("day", &day.day().to_string()), ("month", &month_of(day))],
    )
}

/// When something last happened, short, for a list: the time today, else the day.
pub fn short(at: Timestamp, now: Timestamp) -> String {
    if date(at).is_some() && date(at) == date(now) { clock(at) } else { day(at, now) }
}

/// How long ago something happened, for a line that says so: "just now", "3 min ago", "2 h ago",
/// then the day.
pub fn ago(at: Timestamp, now: Timestamp) -> String {
    const MINUTE: i64 = 60_000;
    let minutes = (now.0 - at.0).max(0) / MINUTE;
    match minutes {
        0 => tr("just now"),
        1..60 => trf("{n} min ago", &[("n", &minutes.to_string())]),
        60..1440 => trf("{n} h ago", &[("n", &(minutes / 60).to_string())]),
        _ => day(at, now),
    }
}

/// When something waiting will go on: "09:12" today, "Thu 09:00" on another day.
pub fn until(at: Timestamp, now: Timestamp) -> String {
    match (date(at), date(now)) {
        (Some(day), Some(today)) if day != today => {
            let weekday = WEEKDAYS.get(usize::try_from(day.weekday().to_monday_zero_offset()).unwrap_or(0));
            trf("{weekday} {time}", &[("weekday", &weekday.map(|w| tr(w)).unwrap_or_default()), ("time", &clock(at))])
        }
        _ => clock(at),
    }
}

/// A time on a day that may be weeks off, where the weekday alone wouldn't say which:
/// "Thu 12 Nov, 09:00".
pub fn day_and_time(at: Timestamp) -> String {
    let Some(day) = date(at) else { return String::new() };
    trf(
        "{weekday} {day} {month}, {time}",
        &[
            ("weekday", &weekday_of(day)),
            ("day", &day.day().to_string()),
            ("month", &month_of(day)),
            ("time", &clock(at)),
        ],
    )
}

/// A day's short name: "Mon".
pub fn weekday_short(day: Weekday) -> String {
    tr(WEEKDAYS[monday_zero(day)])
}

fn monday_zero(day: Weekday) -> usize {
    Weekday::ALL.iter().position(|d| *d == day).unwrap_or(0)
}

/// When a schedule runs, in this person's words: "Mondays at 09:00", "Weekdays at 09:00",
/// "Mon, Wed, Fri at 08:15". The same keys as the web's `describe()`; `Schedule::describe` stays
/// English for logs and agents.
pub fn schedule(schedule: &Schedule) -> String {
    const EVERY: [&str; 7] = [
        mark("Mondays at {time}"),
        mark("Tuesdays at {time}"),
        mark("Wednesdays at {time}"),
        mark("Thursdays at {time}"),
        mark("Fridays at {time}"),
        mark("Saturdays at {time}"),
        mark("Sundays at {time}"),
    ];
    let time = format!("{:02}:{:02}", schedule.hour, schedule.minute);
    let days: Vec<Weekday> = Weekday::ALL.into_iter().filter(|d| schedule.days.contains(d)).collect();
    match days.as_slice() {
        [] | [_, _, _, _, _, _, _] => trf("Every day at {time}", &[("time", &time)]),
        [day] => trf(EVERY[monday_zero(*day)], &[("time", &time)]),
        many if many == &Weekday::ALL[..5] => trf("Weekdays at {time}", &[("time", &time)]),
        many => {
            let names: Vec<String> = many.iter().map(|d| weekday_short(*d)).collect();
            trf("{days} at {time}", &[("days", &names.join(", ")), ("time", &time)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;

    #[test]
    fn days_read_relative_to_now() {
        let now = Timestamp::now();
        assert_eq!(day(now, now), "Today");
        assert_eq!(day(Timestamp(now.0 - 24 * HOUR), now), "Yesterday");
        let long_ago = day(Timestamp(now.0 - 24 * 10 * HOUR), now);
        assert!(long_ago.len() >= 8 && long_ago != "Yesterday", "{long_ago}");
        assert_eq!(short(now, now), clock(now));
        assert_eq!(clock(now).len(), 5);
    }

    #[test]
    fn a_time_weeks_off_names_its_date() {
        let at = Timestamp::now();
        let day = date(at).unwrap();
        assert_eq!(day_and_time(at), format!("{}, {}", weekday_day_month(day), clock(at)));
    }

    #[test]
    fn a_reports_day_reads_as_the_date_it_names() {
        let day = civil("2026-11-09").unwrap();
        assert_eq!(
            (weekday_of(day), day_month(day), weekday_day_month(day)),
            ("Mon".into(), "9 Nov".into(), "Mon 9 Nov".into())
        );
        assert_eq!(day_month(civil("2026-01-31").unwrap()), "31 Jan");
        assert_eq!((civil(""), civil("Nov 9")), (None, None));
    }

    #[test]
    fn older_days_read_as_weekday_day_and_month() {
        let now = Timestamp::now();
        for days in [3, 10, 40, 100, 200, 300] {
            let at = Timestamp(now.0 - days * 24 * HOUR);
            let expected = date(at).map(|d| d.strftime("%a %-d %b").to_string()).unwrap_or_default();
            assert_eq!(day(at, now), expected);
        }
    }

    #[test]
    fn schedules_read_as_the_model_describes_them() {
        use Weekday::*;
        let at = |days: &[Weekday]| Schedule { days: days.to_vec(), hour: 8, minute: 5 };
        for days in
            [&[][..], &[Tuesday], &[Monday, Tuesday, Wednesday, Thursday, Friday], &[Friday, Monday], &Weekday::ALL]
        {
            assert_eq!(schedule(&at(days)), at(days).describe());
        }
    }

    #[test]
    fn a_wait_says_just_the_time_today_and_the_weekday_on_another_day() {
        let now = Timestamp::now();
        assert_eq!(until(now, now), clock(now));
        let later = Timestamp(now.0 + 2 * 24 * 60 * 60 * 1000);
        let words = until(later, now);
        assert!(words.ends_with(&clock(later)) && words.len() > clock(later).len(), "{words}");
    }
}
