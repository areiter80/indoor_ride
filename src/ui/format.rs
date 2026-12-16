//! Numbers and times as the screens show them.

/// `m:ss`, or `h:mm:ss` from an hour.
pub fn clock(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Rounded to the minute: `45 min`, `1 h`, `1 h 30 min`.
pub fn format_duration_short(seconds: u32) -> String {
    let minutes = (seconds + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// A value with its unit, or "--" without one.
pub fn with_unit<T: std::fmt::Display>(value: Option<T>, unit: &str) -> String {
    value.map_or_else(|| "--".to_string(), |v| format!("{v} {unit}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formats_minutes_and_hours() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(65), "1:05");
        assert_eq!(clock(3600), "1:00:00");
        assert_eq!(clock(36_061), "10:01:01");
    }

    #[test]
    fn short_durations_round_to_the_minute() {
        assert_eq!(format_duration_short(2700), "45 min");
        assert_eq!(format_duration_short(3590), "1 h");
        assert_eq!(format_duration_short(5400), "1 h 30 min");
    }

    #[test]
    fn a_missing_value_is_a_dash() {
        assert_eq!(with_unit(Some(190), "W"), "190 W");
        assert_eq!(with_unit(None::<u16>, "W"), "--");
    }
}
