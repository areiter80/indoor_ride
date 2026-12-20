//! Whether to suggest a new FTP from intervals.icu's estimate (eFTP).

use crate::storage::UserProfile;

/// The FTP (watts) to suggest, if any: the eFTP rounded, when it's at least
/// `above_percent` above the current FTP, within the FTP range settings allow, and not
/// the estimate the rider already declined. Only increases are suggested.
pub fn ftp_suggestion(
    current_watts: u16,
    eftp_watts: f64,
    above_percent: u8,
    declined_watts: Option<u16>,
) -> Option<u16> {
    if !eftp_watts.is_finite() {
        return None;
    }
    let suggested = eftp_watts.round();
    if suggested < 1.0 || suggested > f64::from(u16::MAX) {
        return None;
    }
    let suggested = suggested as u16;
    let threshold = f64::from(current_watts) * (1.0 + f64::from(above_percent) / 100.0);
    if eftp_watts < threshold || suggested <= current_watts {
        return None;
    }
    if !UserProfile::validate_ftp(suggested) || declined_watts == Some(suggested) {
        return None;
    }
    Some(suggested)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_only_a_big_enough_increase() {
        assert_eq!(ftp_suggestion(250, 255.0, 2, None), Some(255));
        assert_eq!(ftp_suggestion(250, 254.9, 2, None), None);
        assert_eq!(ftp_suggestion(250, 240.0, 2, None), None);
        assert_eq!(ftp_suggestion(250, 262.6, 5, None), Some(263));
    }

    #[test]
    fn a_declined_estimate_is_not_suggested_again_until_it_changes() {
        assert_eq!(ftp_suggestion(250, 258.0, 2, Some(258)), None);
        assert_eq!(ftp_suggestion(250, 261.0, 2, Some(258)), Some(261));
    }

    #[test]
    fn nothing_outside_the_ftp_range() {
        assert_eq!(ftp_suggestion(590, 700.0, 2, None), None);
        assert_eq!(ftp_suggestion(250, f64::NAN, 2, None), None);
        assert_eq!(ftp_suggestion(250, 1.0e9, 2, None), None);
    }
}
