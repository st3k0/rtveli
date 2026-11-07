//! How much of their plans providers say is used: Codex's rate-limit snapshots and Claude Code's
//! rate-limit events, as [`UsageWindow`]s.

use rtveli_model::{Timestamp, UsageWindow};
use serde_json::Value;

/// Codex's `rateLimits` snapshot: its primary and secondary windows, labelled by their length.
pub(crate) fn from_codex(snapshot: &Value) -> Vec<UsageWindow> {
    ["primary", "secondary"]
        .iter()
        .filter_map(|which| {
            let window = snapshot.get(*which)?;
            let used = window.get("usedPercent")?.as_f64()?;
            let label = window.get("windowDurationMins").and_then(Value::as_i64).map_or_else(
                || if *which == "primary" { "Short".to_string() } else { "Long".to_string() },
                window_label,
            );
            Some(UsageWindow { label, used_percent: percent(used), resets_at: seconds(window.get("resetsAt")) })
        })
        .collect()
}

/// Claude Code's `rate_limit_info` (an `SDKRateLimitInfo`, passed on in a usage update's `_meta`).
pub(crate) fn from_claude(info: &Value) -> Option<UsageWindow> {
    let label = match info.get("rateLimitType").and_then(Value::as_str)? {
        "five_hour" => "5-hour",
        "seven_day" => "Weekly",
        "seven_day_opus" => "Weekly Opus",
        "seven_day_sonnet" => "Weekly Sonnet",
        "overage" | "seven_day_overage_included" => "Extra usage",
        _ => return None,
    };
    // Reported as a share (0..1); a refusal is a full window.
    let used = match info.get("utilization").and_then(Value::as_f64) {
        Some(share) if share <= 1.0 => share * 100.0,
        Some(percent) => percent,
        None if info.get("status").and_then(Value::as_str) == Some("rejected") => 100.0,
        None => return None,
    };
    Some(UsageWindow { label: label.into(), used_percent: percent(used), resets_at: seconds(info.get("resetsAt")) })
}

fn window_label(minutes: i64) -> String {
    const DAY: i64 = 1_440;
    match minutes {
        DAY => "Daily".into(),
        m if m == 7 * DAY => "Weekly".into(),
        m if (28 * DAY..=31 * DAY).contains(&m) => "Monthly".into(),
        m if m % DAY == 0 => format!("{}-day", m / DAY),
        m if m % 60 == 0 => format!("{}-hour", m / 60),
        m => format!("{m}-minute"),
    }
}

#[allow(clippy::cast_possible_truncation)]
fn percent(value: f64) -> f32 {
    value.clamp(0.0, 100.0) as f32
}

/// A time in seconds since 1970 (or milliseconds, if it's that big).
fn seconds(value: Option<&Value>) -> Option<Timestamp> {
    let n = value?.as_i64()?;
    Some(Timestamp(if n > 100_000_000_000 { n } else { n * 1000 }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn codex_windows_are_named_by_their_length() {
        let snapshot = json!({
            "primary": { "usedPercent": 42, "windowDurationMins": 300, "resetsAt": 1_800_000_000 },
            "secondary": { "usedPercent": 7, "windowDurationMins": 10_080 },
        });
        let windows = from_codex(&snapshot);
        assert_eq!(
            windows[0],
            UsageWindow { label: "5-hour".into(), used_percent: 42.0, resets_at: Some(Timestamp(1_800_000_000_000)) }
        );
        assert_eq!((windows[1].label.as_str(), windows[1].used_percent), ("Weekly", 7.0));
        assert!(from_codex(&json!({ "primary": null })).is_empty());
        let monthly = from_codex(&json!({ "primary": { "usedPercent": 1, "windowDurationMins": 43_200 } }));
        assert_eq!(monthly[0].label, "Monthly", "as a Plus plan reports it");
    }

    #[test]
    fn claude_shares_become_percents() {
        let info = json!({ "status": "allowed_warning", "rateLimitType": "five_hour", "utilization": 0.83, "resetsAt": 1_800_000_000 });
        let window = from_claude(&info).unwrap();
        assert_eq!((window.label.as_str(), window.used_percent.round()), ("5-hour", 83.0));
        let full = json!({ "status": "rejected", "rateLimitType": "seven_day" });
        assert_eq!(from_claude(&full).map(|w| w.used_percent), Some(100.0));
        assert_eq!(from_claude(&json!({ "status": "allowed", "rateLimitType": "five_hour" })), None, "nothing to show");
    }

    #[test]
    fn a_window_replaces_the_one_with_its_label() {
        let mut windows = from_codex(&json!({ "primary": { "usedPercent": 10, "windowDurationMins": 300 } }));
        UsageWindow::merge(
            &mut windows,
            from_codex(&json!({ "secondary": { "usedPercent": 3, "windowDurationMins": 10_080 } })),
        );
        UsageWindow::merge(
            &mut windows,
            from_codex(&json!({ "primary": { "usedPercent": 55, "windowDurationMins": 300 } })),
        );
        let shown: Vec<(&str, f32)> = windows.iter().map(|w| (w.label.as_str(), w.used_percent)).collect();
        assert_eq!(shown, [("5-hour", 55.0), ("Weekly", 3.0)]);
    }
}
