//! Read the totals back from a `.fit` ride file's session message: what the ride
//! summary and the ride history show. Works on the bytes; reading the file is the
//! storage layer's job.
//!
//! TSS and IF aren't in the file; they come from its normalized power, FTP and timer
//! time, the same way the workout library works them out.

use chrono::{DateTime, Local};
use fitparser::profile::MesgNum;
use fitparser::{FitDataRecord, Value};

/// A ride's totals.
#[derive(Debug, Clone, PartialEq)]
pub struct RideSummary {
    pub started_at: Option<DateTime<Local>>,
    /// Riding time: pauses and lost-link stops left out.
    pub timer_seconds: u32,
    /// From start to end on the clock.
    pub elapsed_seconds: u32,
    pub distance_meters: f64,
    pub avg_power: Option<u16>,
    pub max_power: Option<u16>,
    pub normalized_power: Option<u16>,
    pub avg_heart_rate: Option<u8>,
    pub max_heart_rate: Option<u8>,
    pub avg_cadence: Option<u8>,
    pub calories: Option<u16>,
    /// The FTP when the ride was ridden.
    pub ftp_watts: Option<u16>,
    pub laps: u16,
}

impl RideSummary {
    /// Normalized power over FTP.
    pub fn intensity_factor(&self) -> Option<f64> {
        let np = f64::from(self.normalized_power?);
        let ftp = f64::from(self.ftp_watts.filter(|&ftp| ftp > 0)?);
        Some(np / ftp)
    }

    /// Training stress: riding hours × IF² × 100.
    pub fn tss(&self) -> Option<f64> {
        let factor = self.intensity_factor()?;
        Some(f64::from(self.timer_seconds) * factor * factor / 3600.0 * 100.0)
    }

    /// Work done, in kJ: average power over the riding time.
    pub fn work_kilojoules(&self) -> Option<f64> {
        Some(f64::from(self.avg_power?) * f64::from(self.timer_seconds) / 1000.0)
    }
}

/// The summary of the ride in `bytes`, from its (first) session message.
pub fn summary_from_fit(bytes: &[u8]) -> Result<RideSummary, String> {
    let records = fitparser::from_bytes(bytes).map_err(|e| format!("not a readable .fit: {e}"))?;
    let session = records
        .iter()
        .find(|r| r.kind() == MesgNum::Session)
        .ok_or_else(|| "the .fit has no session (no ride totals)".to_string())?;
    let timer_seconds = seconds(session, "total_timer_time").unwrap_or(0);
    Ok(RideSummary {
        started_at: timestamp(session, "start_time"),
        timer_seconds,
        elapsed_seconds: seconds(session, "total_elapsed_time").unwrap_or(timer_seconds),
        distance_meters: number(session, "total_distance").unwrap_or(0.0),
        avg_power: whole(session, "avg_power"),
        max_power: whole(session, "max_power"),
        normalized_power: whole(session, "normalized_power"),
        avg_heart_rate: whole(session, "avg_heart_rate"),
        max_heart_rate: whole(session, "max_heart_rate"),
        avg_cadence: whole(session, "avg_cadence"),
        calories: whole(session, "total_calories"),
        ftp_watts: whole(session, "threshold_power"),
        laps: whole(session, "num_laps").unwrap_or(1),
    })
}

fn value<'a>(record: &'a FitDataRecord, name: &str) -> Option<&'a Value> {
    record
        .fields()
        .iter()
        .find(|f| f.name() == name)
        .map(|f| f.value())
}

/// A numeric field, scaled as the FIT profile says (fitparser does that).
fn number(record: &FitDataRecord, name: &str) -> Option<f64> {
    match value(record, name)? {
        Value::UInt8(v) | Value::UInt8z(v) | Value::Byte(v) | Value::Enum(v) => Some(f64::from(*v)),
        Value::UInt16(v) | Value::UInt16z(v) => Some(f64::from(*v)),
        Value::UInt32(v) | Value::UInt32z(v) => Some(f64::from(*v)),
        Value::SInt8(v) => Some(f64::from(*v)),
        Value::SInt16(v) => Some(f64::from(*v)),
        Value::SInt32(v) => Some(f64::from(*v)),
        Value::Float32(v) => Some(f64::from(*v)),
        Value::Float64(v) => Some(*v),
        _ => None,
    }
}

/// A whole number that fits `T`.
fn whole<T: TryFrom<i64>>(record: &FitDataRecord, name: &str) -> Option<T> {
    let v = number(record, name)?;
    T::try_from(v.round() as i64).ok()
}

fn seconds(record: &FitDataRecord, name: &str) -> Option<u32> {
    whole(record, name)
}

fn timestamp(record: &FitDataRecord, name: &str) -> Option<DateTime<Local>> {
    match value(record, name)? {
        Value::Timestamp(at) => Some(*at),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::exporter_fit::export_ride_fit;
    use crate::recording::types::{ClockStop, Ride, RideSample};
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    fn ride() -> (Ride, Vec<RideSample>) {
        let started = Utc.with_ymd_and_hms(2026, 12, 14, 18, 0, 0).unwrap();
        let mut ride = Ride::new(Uuid::nil(), 250, started);
        ride.ended_at = Some(started + chrono::Duration::seconds(3700));
        ride.duration_seconds = 3600;
        ride.distance_meters = 30_123.4;
        ride.avg_power = Some(190);
        ride.max_power = Some(420);
        ride.normalized_power = Some(200);
        ride.avg_hr = Some(141);
        ride.max_hr = Some(171);
        ride.avg_cadence = Some(89);
        ride.calories = 684;
        let samples = (0..3600)
            .map(|s| {
                let mut sample = RideSample::new(s);
                sample.power_watts = Some(190);
                sample
            })
            .collect();
        (ride, samples)
    }

    #[test]
    fn the_totals_come_back_from_a_saved_ride() {
        let (ride, samples) = ride();
        let stop = [ClockStop {
            after_seconds: 1800,
            seconds: 100,
        }];
        let bytes = export_ride_fit(&ride, &samples, &stop, &[1800], 3600).unwrap();
        let summary = summary_from_fit(&bytes).unwrap();
        assert_eq!(
            summary.started_at.map(|at| at.with_timezone(&Utc)),
            Some(ride.started_at)
        );
        assert_eq!(summary.timer_seconds, 3600);
        assert_eq!(summary.elapsed_seconds, 3700);
        assert!((summary.distance_meters - 30_123.4).abs() < 0.01);
        assert_eq!(summary.avg_power, Some(190));
        assert_eq!(summary.max_power, Some(420));
        assert_eq!(summary.normalized_power, Some(200));
        assert_eq!(summary.avg_heart_rate, Some(141));
        assert_eq!(summary.max_heart_rate, Some(171));
        assert_eq!(summary.avg_cadence, Some(89));
        assert_eq!(summary.calories, Some(684));
        assert_eq!(summary.ftp_watts, Some(250));
        assert_eq!(summary.laps, 2);

        // An hour at IF 0.8 is 64 TSS; 190 W for an hour is 684 kJ.
        assert!((summary.intensity_factor().unwrap() - 0.8).abs() < 1e-9);
        assert!((summary.tss().unwrap() - 64.0).abs() < 1e-9);
        assert!((summary.work_kilojoules().unwrap() - 684.0).abs() < 1e-9);
    }

    #[test]
    fn missing_values_stay_missing() {
        let (mut ride, samples) = ride();
        ride.avg_hr = None;
        ride.max_hr = None;
        ride.normalized_power = None;
        let bytes = export_ride_fit(&ride, &samples, &[], &[], 0).unwrap();
        let summary = summary_from_fit(&bytes).unwrap();
        assert_eq!(summary.avg_heart_rate, None);
        assert_eq!(summary.max_heart_rate, None);
        assert_eq!(summary.normalized_power, None);
        assert_eq!(summary.intensity_factor(), None);
        assert_eq!(summary.tss(), None);
    }

    #[test]
    fn a_file_that_is_not_a_ride_is_an_error() {
        assert!(summary_from_fit(b"not a fit file").is_err());
        assert!(summary_from_fit(&[]).is_err());
    }
}
