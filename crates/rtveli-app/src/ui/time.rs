//! Times as the window shows them, in this computer's time zone: "09:12" today, "Yesterday",
//! "Mon 9 Nov".

use jiff::civil::Date;
use jiff::tz::TimeZone;
use rtveli_core::model::Timestamp;

fn zoned(at: Timestamp) -> Option<jiff::Zoned> {
    jiff::Timestamp::from_millisecond(at.0).ok().map(|t| t.to_zoned(TimeZone::system()))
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
        (Some(day), Some(today)) if day == today => "Today".into(),
        (Some(day), Some(today)) if today.yesterday().ok() == Some(day) => "Yesterday".into(),
        (Some(day), _) => day.strftime("%a %-d %b").to_string(),
        _ => String::new(),
    }
}

/// When something last happened, short, for a list: the time today, else the day.
pub fn short(at: Timestamp, now: Timestamp) -> String {
    if date(at).is_some() && date(at) == date(now) { clock(at) } else { day(at, now) }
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
}
