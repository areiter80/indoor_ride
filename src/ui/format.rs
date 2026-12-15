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
    fn a_missing_value_is_a_dash() {
        assert_eq!(with_unit(Some(190), "W"), "190 W");
        assert_eq!(with_unit(None::<u16>, "W"), "--");
    }
}
