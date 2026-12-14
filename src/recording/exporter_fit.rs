//! FIT file export functionality for ride data.
//!
//! Implements FIT (Flexible and Interoperable Data Transfer) binary format export
//! according to the Garmin FIT SDK specification. Includes support for:
//! - File header and CRC
//! - Activity, session, lap, and record messages
//! - Multiple laps based on workout segments/intervals
//! - Workout structure integration for automatic lap boundaries

use crate::recording::types::{seconds_since_start, ClockStop, ExportError, Ride, RideSample};
use crate::workouts::Workout;
use chrono::{DateTime, Duration, Utc};
use std::io::{Cursor, Write};

/// Statistics for a single lap/segment within a ride.
#[derive(Debug, Clone)]
pub struct LapData {
    /// Start time of this lap
    pub start_time: DateTime<Utc>,
    /// End time of this lap
    pub end_time: DateTime<Utc>,
    /// Seconds of riding (the lap's timer time)
    pub duration_seconds: u32,
    /// Seconds inside the lap when the clock stood still (a pause): elapsed time is
    /// `duration_seconds` plus this
    pub paused_seconds: u32,
    /// Distance covered in this lap (meters)
    pub distance_meters: f64,
    /// Calories burned in this lap
    pub calories: u32,
    /// Average heart rate (bpm)
    pub avg_hr: Option<u8>,
    /// Maximum heart rate (bpm)
    pub max_hr: Option<u8>,
    /// Average cadence (rpm)
    pub avg_cadence: Option<u8>,
    /// Average power (watts)
    pub avg_power: Option<u16>,
    /// Maximum power (watts)
    pub max_power: Option<u16>,
    /// Start index in the samples array (inclusive)
    pub start_sample_index: usize,
    /// End index in the samples array (exclusive)
    pub end_sample_index: usize,
}

impl LapData {
    /// Compute lap statistics from a range of samples.
    pub fn from_samples(
        samples: &[RideSample],
        start_index: usize,
        end_index: usize,
        ride_start_time: DateTime<Utc>,
    ) -> Option<Self> {
        if start_index >= end_index || end_index > samples.len() || samples.is_empty() {
            return None;
        }

        let lap_samples = &samples[start_index..end_index];
        if lap_samples.is_empty() {
            return None;
        }

        let first_sample = &lap_samples[0];
        let last_sample = &lap_samples[lap_samples.len() - 1];

        // Calculate times
        let start_time = ride_start_time + Duration::seconds(first_sample.elapsed_seconds as i64);
        let end_time = ride_start_time + Duration::seconds(last_sample.elapsed_seconds as i64);
        let duration_seconds = last_sample.elapsed_seconds - first_sample.elapsed_seconds + 1;

        // Calculate distance (difference between end and start)
        let start_distance = if start_index > 0 {
            samples[start_index - 1].distance_meters
        } else {
            0.0
        };
        let distance_meters = last_sample.distance_meters - start_distance;

        // Calculate calories (difference between end and start)
        let start_calories = if start_index > 0 {
            samples[start_index - 1].calories
        } else {
            0
        };
        let calories = last_sample.calories.saturating_sub(start_calories);

        // Calculate averages and maximums
        let mut hr_sum: u32 = 0;
        let mut hr_count: u32 = 0;
        let mut max_hr: Option<u8> = None;

        let mut cadence_sum: u32 = 0;
        let mut cadence_count: u32 = 0;

        let mut power_sum: u32 = 0;
        let mut power_count: u32 = 0;
        let mut max_power: Option<u16> = None;

        for sample in lap_samples {
            if let Some(hr) = sample.heart_rate_bpm {
                hr_sum += hr as u32;
                hr_count += 1;
                max_hr = Some(max_hr.map_or(hr, |m| m.max(hr)));
            }
            if let Some(cadence) = sample.cadence_rpm {
                cadence_sum += cadence as u32;
                cadence_count += 1;
            }
            if let Some(power) = sample.power_watts {
                power_sum += power as u32;
                power_count += 1;
                max_power = Some(max_power.map_or(power, |m| m.max(power)));
            }
        }

        let avg_hr = hr_sum.checked_div(hr_count).map(|v| v as u8);

        let avg_cadence = cadence_sum.checked_div(cadence_count).map(|v| v as u8);

        let avg_power = power_sum.checked_div(power_count).map(|v| v as u16);

        Some(LapData {
            start_time,
            end_time,
            duration_seconds,
            paused_seconds: 0,
            distance_meters,
            calories,
            avg_hr,
            max_hr,
            avg_cadence,
            avg_power,
            max_power,
            start_sample_index: start_index,
            end_sample_index: end_index,
        })
    }

    /// Create lap data from workout segment boundaries.
    ///
    /// Given a list of segment durations (in seconds), this function computes
    /// lap boundaries by matching elapsed time to segment boundaries.
    pub fn from_segment_durations(
        samples: &[RideSample],
        segment_durations: &[u32],
        ride_start_time: DateTime<Utc>,
    ) -> Vec<LapData> {
        if samples.is_empty() || segment_durations.is_empty() {
            return vec![];
        }

        let mut laps = Vec::new();
        let mut current_index = 0;
        let mut accumulated_duration: u32 = 0;

        for &duration in segment_durations {
            let segment_end_time = accumulated_duration + duration;

            // Find the end index for this segment
            let end_index = samples
                .iter()
                .position(|s| s.elapsed_seconds >= segment_end_time)
                .unwrap_or(samples.len());

            // Only create a lap if we have samples in this range
            if current_index < end_index {
                if let Some(lap) =
                    LapData::from_samples(samples, current_index, end_index, ride_start_time)
                {
                    laps.push(lap);
                }
            }

            current_index = end_index;
            accumulated_duration = segment_end_time;

            // Stop if we've processed all samples
            if current_index >= samples.len() {
                break;
            }
        }

        // If there are remaining samples after the last segment, create a final lap
        if current_index < samples.len() {
            if let Some(lap) =
                LapData::from_samples(samples, current_index, samples.len(), ride_start_time)
            {
                laps.push(lap);
            }
        }

        laps
    }
}

/// FIT epoch offset: FIT timestamps are seconds since 1989-12-31 00:00:00 UTC
const FIT_EPOCH_OFFSET: i64 = 631065600;

/// FIT file header size (14 bytes for header + protocol version)
const FIT_HEADER_SIZE: u8 = 14;

/// FIT protocol version
const FIT_PROTOCOL_VERSION: u8 = 0x20; // 2.0

/// FIT profile version (21.00)
const FIT_PROFILE_VERSION: u16 = 2100;

/// FIT message types
mod message_type {
    pub const FILE_ID: u16 = 0;
    pub const DEVICE_INFO: u16 = 23;
    pub const FILE_CREATOR: u16 = 49;
    pub const ACTIVITY: u16 = 34;
    pub const SESSION: u16 = 18;
    pub const LAP: u16 = 19;
    pub const RECORD: u16 = 20;
    pub const EVENT: u16 = 21;
}

/// FIT field types
mod field_type {
    pub const TIMESTAMP: u8 = 253;
    pub const POWER: u8 = 7;
    pub const HEART_RATE: u8 = 3;
    pub const CADENCE: u8 = 4;
    pub const DISTANCE: u8 = 5;
    pub const SPEED: u8 = 6;
    pub const _CALORIES: u8 = 33; // Reserved for future use
}

/// FIT base types
mod base_type {
    pub const UINT8: u8 = 0x02;
    pub const _SINT8: u8 = 0x01; // Reserved for future use
    pub const UINT16: u8 = 0x84;
    pub const _SINT16: u8 = 0x83; // Reserved for future use
    pub const UINT32: u8 = 0x86;
    pub const _SINT32: u8 = 0x85;
    pub const STRING: u8 = 0x07;
    pub const ENUM: u8 = 0x00;
}

/// FIT file writer
struct FitWriter {
    buffer: Cursor<Vec<u8>>,
    data_size: u32,
}

impl FitWriter {
    fn new() -> Self {
        Self {
            buffer: Cursor::new(Vec::new()),
            data_size: 0,
        }
    }

    /// Write the FIT file header
    fn write_header(&mut self) -> Result<(), ExportError> {
        // Header size (14 bytes)
        self.buffer
            .write_all(&[FIT_HEADER_SIZE])
            .map_err(ExportError::IoError)?;

        // Protocol version
        self.buffer
            .write_all(&[FIT_PROTOCOL_VERSION])
            .map_err(ExportError::IoError)?;

        // Profile version (little endian)
        self.buffer
            .write_all(&FIT_PROFILE_VERSION.to_le_bytes())
            .map_err(ExportError::IoError)?;

        // Data size placeholder (will be updated later)
        self.buffer
            .write_all(&0u32.to_le_bytes())
            .map_err(ExportError::IoError)?;

        // Data type signature ".FIT"
        self.buffer
            .write_all(b".FIT")
            .map_err(ExportError::IoError)?;

        // Header CRC (for 14-byte header)
        let header_crc = calculate_crc(&self.buffer.get_ref()[0..12]);
        self.buffer
            .write_all(&header_crc.to_le_bytes())
            .map_err(ExportError::IoError)?;

        Ok(())
    }

    /// Write a definition message
    fn write_definition(
        &mut self,
        local_mesg_num: u8,
        global_mesg_num: u16,
        fields: &[(u8, u8, u8)], // (field_def_num, size, base_type)
    ) -> Result<(), ExportError> {
        // Record header: definition message (bit 6 set), local message num in bits 0-3
        let header = 0x40 | (local_mesg_num & 0x0F);
        self.write_byte(header)?;

        // Reserved byte
        self.write_byte(0)?;

        // Architecture: 0 = little endian
        self.write_byte(0)?;

        // Global message number (little endian)
        self.write_u16(global_mesg_num)?;

        // Number of fields
        self.write_byte(fields.len() as u8)?;

        // Field definitions
        for (field_num, size, base_type) in fields {
            self.write_byte(*field_num)?;
            self.write_byte(*size)?;
            self.write_byte(*base_type)?;
        }

        Ok(())
    }

    /// Write a data message header
    fn write_data_header(&mut self, local_mesg_num: u8) -> Result<(), ExportError> {
        // Record header: data message (bit 6 clear), local message num in bits 0-3
        let header = local_mesg_num & 0x0F;
        self.write_byte(header)?;
        Ok(())
    }

    fn write_byte(&mut self, value: u8) -> Result<(), ExportError> {
        self.buffer
            .write_all(&[value])
            .map_err(ExportError::IoError)?;
        self.data_size += 1;
        Ok(())
    }

    fn write_u16(&mut self, value: u16) -> Result<(), ExportError> {
        self.buffer
            .write_all(&value.to_le_bytes())
            .map_err(ExportError::IoError)?;
        self.data_size += 2;
        Ok(())
    }

    fn write_u32(&mut self, value: u32) -> Result<(), ExportError> {
        self.buffer
            .write_all(&value.to_le_bytes())
            .map_err(ExportError::IoError)?;
        self.data_size += 4;
        Ok(())
    }

    #[allow(dead_code)]
    fn write_bytes(&mut self, bytes: &[u8]) -> Result<(), ExportError> {
        self.buffer.write_all(bytes).map_err(ExportError::IoError)?;
        self.data_size += bytes.len() as u32;
        Ok(())
    }

    /// Convert DateTime to FIT timestamp
    fn datetime_to_fit_timestamp(dt: DateTime<Utc>) -> u32 {
        (dt.timestamp() - FIT_EPOCH_OFFSET) as u32
    }

    /// Finalize the file (update data size and append CRC)
    fn finalize(self) -> Result<Vec<u8>, ExportError> {
        let data_size = self.data_size;
        let mut data = self.buffer.into_inner();

        // Update data size in header (bytes 4-7)
        let data_size_bytes = data_size.to_le_bytes();
        data[4..8].copy_from_slice(&data_size_bytes);

        // The header CRC covers the data size, so recompute it now that the size is known
        let header_crc = calculate_crc(&data[0..12]);
        data[12..14].copy_from_slice(&header_crc.to_le_bytes());

        // Calculate CRC for the entire file (excluding the final CRC itself)
        let file_crc = calculate_crc(&data[..]);
        data.extend_from_slice(&file_crc.to_le_bytes());

        Ok(data)
    }
}

/// Calculate CRC-16 for FIT file (standalone function)
fn calculate_crc(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    let crc_table: [u16; 16] = [
        0x0000, 0xCC01, 0xD801, 0x1400, 0xF001, 0x3C00, 0x2800, 0xE401, 0xA001, 0x6C00, 0x7800,
        0xB401, 0x5000, 0x9C01, 0x8801, 0x4400,
    ];

    for byte in data {
        let tmp = crc_table[(crc & 0xF) as usize];
        crc = (crc >> 4) & 0x0FFF;
        crc = crc ^ tmp ^ crc_table[(*byte & 0xF) as usize];

        let tmp = crc_table[(crc & 0xF) as usize];
        crc = (crc >> 4) & 0x0FFF;
        crc = crc ^ tmp ^ crc_table[((*byte >> 4) & 0xF) as usize];
    }

    crc
}

/// Export a ride to FIT format, as one lap.
pub fn export_fit(ride: &Ride, samples: &[RideSample]) -> Result<Vec<u8>, ExportError> {
    write_file(ride, samples, &[], &[], 0)
}

/// Export a finished ride the way the app saves it: a lap ending at each of `lap_ends`
/// (the riding second of a lap's last sample) and one after the last (one lap if there
/// are none), `clock_stops` (pauses and lost links) as timer stops with the records after
/// each one at their real times, and `utc_offset_seconds` (the rider's time zone at the
/// start) in the activity's local timestamp, which tells apps like intervals.icu the local
/// start time.
pub fn export_ride_fit(
    ride: &Ride,
    samples: &[RideSample],
    clock_stops: &[ClockStop],
    lap_ends: &[u32],
    utc_offset_seconds: i32,
) -> Result<Vec<u8>, ExportError> {
    let mut laps = laps_ending_at(samples, lap_ends, ride.started_at);
    for lap in &mut laps {
        place_lap(lap, samples, clock_stops);
    }
    write_file(ride, samples, clock_stops, &laps, utc_offset_seconds)
}

/// Laps of `samples` ending at each of `lap_ends`, then one with the rest. None if that
/// would be a single lap (the whole ride is then written as one).
fn laps_ending_at(
    samples: &[RideSample],
    lap_ends: &[u32],
    ride_start_time: DateTime<Utc>,
) -> Vec<LapData> {
    let mut laps = Vec::new();
    let mut start = 0;
    for &end in lap_ends {
        let stop = start + samples[start..].partition_point(|s| s.elapsed_seconds <= end);
        if let Some(lap) = LapData::from_samples(samples, start, stop, ride_start_time) {
            laps.push(lap);
        }
        start = stop;
    }
    if let Some(lap) = LapData::from_samples(samples, start, samples.len(), ride_start_time) {
        laps.push(lap);
    }
    if laps.len() < 2 {
        laps.clear();
    }
    laps
}

/// Move a lap's times past the clock stops before it, and count the stops inside it.
fn place_lap(lap: &mut LapData, samples: &[RideSample], clock_stops: &[ClockStop]) {
    let stopped_before = |index: usize| {
        let elapsed = samples[index].elapsed_seconds;
        seconds_since_start(elapsed, clock_stops) - elapsed
    };
    let first = stopped_before(lap.start_sample_index);
    let last = stopped_before(lap.end_sample_index - 1);
    lap.start_time += Duration::seconds(first.into());
    lap.end_time += Duration::seconds(last.into());
    lap.paused_seconds = last - first;
}

/// Seconds between two moments as FIT writes them (whole seconds).
fn fit_seconds_between(start: DateTime<Utc>, end: DateTime<Utc>) -> u32 {
    FitWriter::datetime_to_fit_timestamp(end)
        .saturating_sub(FitWriter::datetime_to_fit_timestamp(start))
}

/// Write the file: `laps`, or one lap for the whole ride if there are none.
fn write_file(
    ride: &Ride,
    samples: &[RideSample],
    clock_stops: &[ClockStop],
    laps: &[LapData],
    utc_offset_seconds: i32,
) -> Result<Vec<u8>, ExportError> {
    if samples.is_empty() {
        return Err(ExportError::NoData);
    }

    let mut writer = FitWriter::new();
    writer.write_header()?;
    write_file_id(&mut writer, ride)?;
    write_file_creator(&mut writer)?;
    write_device_info(&mut writer, ride)?;
    write_event(&mut writer, ride.started_at, 0, 0)?; // timer start
    write_records(&mut writer, ride.started_at, samples, clock_stops)?;
    let end_time = ride.ended_at.unwrap_or(ride.started_at);
    write_event(&mut writer, end_time, 0, 1)?; // timer stop

    if laps.is_empty() {
        write_lap(&mut writer, ride)?;
        write_session_with_laps(&mut writer, ride, 1)?;
    } else {
        for (i, lap) in laps.iter().enumerate() {
            write_lap_from_data(&mut writer, lap, i == 0)?;
        }
        write_session_with_laps(&mut writer, ride, laps.len() as u16)?;
    }
    write_activity(&mut writer, ride, utc_offset_seconds)?;

    writer.finalize()
}

/// Export a ride to FIT format with multiple laps.
///
/// This function allows exporting a ride with explicit lap boundaries,
/// which is useful for structured workouts with multiple intervals.
///
/// # Arguments
/// * `ride` - The ride metadata
/// * `samples` - All ride samples
/// * `laps` - Precomputed lap data for each segment
///
/// # Returns
/// The FIT file as a byte vector
pub fn export_fit_with_laps(
    ride: &Ride,
    samples: &[RideSample],
    laps: &[LapData],
) -> Result<Vec<u8>, ExportError> {
    write_file(ride, samples, &[], laps, 0)
}

/// Export a ride to FIT format using workout segment durations as lap boundaries.
///
/// This is a convenience function that computes lap data from segment durations
/// and then exports the ride with those laps.
///
/// # Arguments
/// * `ride` - The ride metadata
/// * `samples` - All ride samples
/// * `segment_durations` - Duration of each workout segment in seconds
///
/// # Returns
/// The FIT file as a byte vector
pub fn export_fit_with_segments(
    ride: &Ride,
    samples: &[RideSample],
    segment_durations: &[u32],
) -> Result<Vec<u8>, ExportError> {
    if samples.is_empty() {
        return Err(ExportError::NoData);
    }

    // If no segments provided, fall back to single lap export
    if segment_durations.is_empty() {
        return export_fit(ride, samples);
    }

    // Compute lap data from segment durations
    let laps = LapData::from_segment_durations(samples, segment_durations, ride.started_at);

    // If no laps could be computed, fall back to single lap export
    if laps.is_empty() {
        return export_fit(ride, samples);
    }

    export_fit_with_laps(ride, samples, &laps)
}

/// Export a ride to FIT format using workout structure for lap boundaries.
///
/// If a workout is provided and has segments, each workout segment becomes
/// a lap in the FIT file. This preserves interval structure when uploading
/// to platforms like Garmin Connect or TrainingPeaks.
///
/// # Arguments
/// * `ride` - The ride metadata
/// * `samples` - All ride samples
/// * `workout` - Optional workout structure to use for lap boundaries
///
/// # Returns
/// The FIT file as a byte vector
///
/// # Example
/// ```ignore
/// // With workout structure
/// let fit_data = export_fit_with_workout(&ride, &samples, Some(&workout))?;
///
/// // Without workout (falls back to single lap)
/// let fit_data = export_fit_with_workout(&ride, &samples, None)?;
/// ```
pub fn export_fit_with_workout(
    ride: &Ride,
    samples: &[RideSample],
    workout: Option<&Workout>,
) -> Result<Vec<u8>, ExportError> {
    let laps = match workout {
        Some(workout) => LapData::from_segment_durations(
            samples,
            &extract_workout_segment_durations(workout),
            ride.started_at,
        ),
        None => Vec::new(),
    };
    write_file(ride, samples, &[], &laps, 0)
}

/// Extract segment durations from a workout structure.
///
/// This helper function extracts the duration of each segment in a workout,
/// which can then be used to create lap boundaries in the FIT file.
///
/// # Arguments
/// * `workout` - The workout to extract durations from
///
/// # Returns
/// A vector of segment durations in seconds
pub fn extract_workout_segment_durations(workout: &Workout) -> Vec<u32> {
    workout
        .segments
        .iter()
        .map(|segment| segment.duration_seconds)
        .collect()
}

/// Write File ID message
fn write_file_id(writer: &mut FitWriter, ride: &Ride) -> Result<(), ExportError> {
    // Define File ID message (local message 0)
    let fields = [
        (0, 1, base_type::ENUM),                 // type (activity = 4)
        (1, 2, base_type::UINT16),               // manufacturer
        (2, 2, base_type::UINT16),               // product
        (3, 4, base_type::UINT32),               // serial_number
        (4, 4, base_type::UINT32),               // time_created
        (8, NAME_SIZE as u8, base_type::STRING), // product_name
    ];
    writer.write_definition(0, message_type::FILE_ID, &fields)?;

    // Write File ID data
    writer.write_data_header(0)?;
    writer.write_byte(4)?; // type = activity
                           // Manufacturer "development" (255), the FIT id for software that isn't a registered
                           // device. (1 would claim a Garmin, and product 1 a Garmin heart-rate strap.)
    writer.write_u16(255)?;
    writer.write_u16(0)?; // product
    writer.write_u32(1)?; // serial_number
    writer.write_u32(FitWriter::datetime_to_fit_timestamp(ride.started_at))?;
    write_name(writer)?;

    Ok(())
}

/// The name the app records rides under, so apps like intervals.icu show where a ride
/// came from instead of guessing from the manufacturer id.
pub const APP_NAME: &str = "Indoor Ride";

/// Bytes of a FIT name field: the name, then zeros (at least one, ending the string).
const NAME_SIZE: usize = 16;

/// Write `APP_NAME` as a FIT string field of `NAME_SIZE` bytes.
fn write_name(writer: &mut FitWriter) -> Result<(), ExportError> {
    const _: () = assert!(APP_NAME.len() < NAME_SIZE);
    let mut bytes = [0u8; NAME_SIZE];
    bytes[..APP_NAME.len()].copy_from_slice(APP_NAME.as_bytes());
    writer.write_bytes(&bytes)
}

/// Write the Device Info message for the device that recorded the ride (the creator):
/// this app.
fn write_device_info(writer: &mut FitWriter, ride: &Ride) -> Result<(), ExportError> {
    let fields = [
        (field_type::TIMESTAMP, 4, base_type::UINT32), // timestamp
        (0, 1, base_type::UINT8),                      // device_index (creator = 0)
        (2, 2, base_type::UINT16),                     // manufacturer
        (4, 2, base_type::UINT16),                     // product
        (5, 2, base_type::UINT16),                     // software_version (100 * version)
        (27, NAME_SIZE as u8, base_type::STRING),      // product_name
    ];
    writer.write_definition(7, message_type::DEVICE_INFO, &fields)?;

    writer.write_data_header(7)?;
    writer.write_u32(FitWriter::datetime_to_fit_timestamp(ride.started_at))?;
    writer.write_byte(0)?; // device_index = creator
    writer.write_u16(255)?; // manufacturer = development, as in the File ID
    writer.write_u16(0)?; // product
    writer.write_u16(100)?; // software_version = 1.00, as in the File Creator
    write_name(writer)?;

    Ok(())
}

/// Write File Creator message
fn write_file_creator(writer: &mut FitWriter) -> Result<(), ExportError> {
    let fields = [
        (0, 2, base_type::UINT16), // software_version
    ];
    writer.write_definition(1, message_type::FILE_CREATOR, &fields)?;

    writer.write_data_header(1)?;
    writer.write_u16(100)?; // software_version = 1.00

    Ok(())
}

/// Write Event message
fn write_event(
    writer: &mut FitWriter,
    timestamp: DateTime<Utc>,
    event: u8,
    event_type: u8,
) -> Result<(), ExportError> {
    let fields = [
        (field_type::TIMESTAMP, 4, base_type::UINT32), // timestamp
        (0, 1, base_type::ENUM),                       // event
        (1, 1, base_type::ENUM),                       // event_type
    ];
    writer.write_definition(2, message_type::EVENT, &fields)?;

    writer.write_data_header(2)?;
    writer.write_u32(FitWriter::datetime_to_fit_timestamp(timestamp))?;
    writer.write_byte(event)?; // event = timer (0)
    writer.write_byte(event_type)?; // event_type = start(0) or stop(1)

    Ok(())
}

/// Write Record messages, each at its time since the start (riding time plus the clock
/// stops before it), with a timer stop and start around each clock stop.
fn write_records(
    writer: &mut FitWriter,
    start_time: DateTime<Utc>,
    samples: &[RideSample],
    clock_stops: &[ClockStop],
) -> Result<(), ExportError> {
    let fields = [
        (field_type::TIMESTAMP, 4, base_type::UINT32), // timestamp
        (field_type::POWER, 2, base_type::UINT16),     // power (watts)
        (field_type::HEART_RATE, 1, base_type::UINT8), // heart_rate (bpm)
        (field_type::CADENCE, 1, base_type::UINT8),    // cadence (rpm)
        (field_type::DISTANCE, 4, base_type::UINT32),  // distance (scaled, 100 * m)
        (field_type::SPEED, 2, base_type::UINT16),     // speed (scaled, 1000 * m/s)
    ];

    writer.write_definition(3, message_type::RECORD, &fields)?;
    let mut stops = clock_stops.iter().peekable();

    // Write each sample
    for sample in samples {
        while let Some(stop) = stops.next_if(|s| s.after_seconds < sample.elapsed_seconds) {
            let stopped_at = start_time
                + Duration::seconds(seconds_since_start(stop.after_seconds, clock_stops).into());
            write_event(writer, stopped_at, 0, 4)?; // timer stop_all
            write_event(
                writer,
                stopped_at + Duration::seconds(stop.seconds.into()),
                0,
                0,
            )?; // timer start
        }
        writer.write_data_header(3)?;

        // Timestamp
        let since_start = seconds_since_start(sample.elapsed_seconds, clock_stops);
        let sample_time = start_time + Duration::seconds(since_start.into());
        writer.write_u32(FitWriter::datetime_to_fit_timestamp(sample_time))?;

        // Power (watts, 0xFFFF = invalid)
        writer.write_u16(sample.power_watts.unwrap_or(0xFFFF))?;

        // Heart rate (bpm, 0xFF = invalid)
        writer.write_byte(sample.heart_rate_bpm.unwrap_or(0xFF))?;

        // Cadence (rpm, 0xFF = invalid)
        writer.write_byte(sample.cadence_rpm.unwrap_or(0xFF))?;

        // Distance (100 * meters for scaling)
        writer.write_u32((sample.distance_meters * 100.0) as u32)?;

        // Speed (1000 * m/s, convert from km/h)
        let speed_ms = sample.speed_kmh.map(|s| (s / 3.6 * 1000.0) as u16);
        writer.write_u16(speed_ms.unwrap_or(0xFFFF))?;
    }

    Ok(())
}

/// Write Lap message from LapData
fn write_lap_from_data(
    writer: &mut FitWriter,
    lap: &LapData,
    define_message: bool,
) -> Result<(), ExportError> {
    if define_message {
        let fields = [
            (field_type::TIMESTAMP, 4, base_type::UINT32), // timestamp
            (2, 4, base_type::UINT32),                     // start_time
            (7, 4, base_type::UINT32),                     // total_elapsed_time (1000 * s)
            (8, 4, base_type::UINT32),                     // total_timer_time (1000 * s)
            (9, 4, base_type::UINT32),                     // total_distance (100 * m)
            (11, 2, base_type::UINT16),                    // total_calories
            (15, 1, base_type::UINT8),                     // avg_heart_rate
            (16, 1, base_type::UINT8),                     // max_heart_rate
            (17, 1, base_type::UINT8),                     // avg_cadence
            (19, 2, base_type::UINT16),                    // avg_power
            (20, 2, base_type::UINT16),                    // max_power
            (0, 1, base_type::ENUM),                       // event (lap = 9)
            (1, 1, base_type::ENUM),                       // event_type (stop = 1)
            (25, 1, base_type::ENUM),                      // sport (cycling = 2)
            (39, 1, base_type::ENUM),                      // sub_sport (indoor_cycling = 6)
        ];
        writer.write_definition(4, message_type::LAP, &fields)?;
    }

    let timer_ms = lap.duration_seconds * 1000;
    let elapsed_ms = (lap.duration_seconds + lap.paused_seconds) * 1000;
    let total_distance_scaled = (lap.distance_meters * 100.0) as u32;

    writer.write_data_header(4)?;
    writer.write_u32(FitWriter::datetime_to_fit_timestamp(lap.end_time))?;
    writer.write_u32(FitWriter::datetime_to_fit_timestamp(lap.start_time))?;
    writer.write_u32(elapsed_ms)?;
    writer.write_u32(timer_ms)?;
    writer.write_u32(total_distance_scaled)?;
    writer.write_u16(lap.calories as u16)?;
    writer.write_byte(lap.avg_hr.unwrap_or(0xFF))?;
    writer.write_byte(lap.max_hr.unwrap_or(0xFF))?;
    writer.write_byte(lap.avg_cadence.unwrap_or(0xFF))?;
    writer.write_u16(lap.avg_power.unwrap_or(0xFFFF))?;
    writer.write_u16(lap.max_power.unwrap_or(0xFFFF))?;
    writer.write_byte(9)?; // event = lap
    writer.write_byte(1)?; // event_type = stop
    writer.write_byte(2)?; // sport = cycling
    writer.write_byte(6)?; // sub_sport = indoor_cycling

    Ok(())
}

/// Write Lap message (legacy helper for single-lap export from Ride)
fn write_lap(writer: &mut FitWriter, ride: &Ride) -> Result<(), ExportError> {
    let end_time = ride.ended_at.unwrap_or(ride.started_at);
    let lap = LapData {
        start_time: ride.started_at,
        end_time,
        duration_seconds: ride.duration_seconds,
        paused_seconds: fit_seconds_between(ride.started_at, end_time)
            .saturating_sub(ride.duration_seconds),
        distance_meters: ride.distance_meters,
        calories: ride.calories,
        avg_hr: ride.avg_hr,
        max_hr: ride.max_hr,
        avg_cadence: ride.avg_cadence,
        avg_power: ride.avg_power,
        max_power: ride.max_power,
        start_sample_index: 0,
        end_sample_index: 0,
    };
    write_lap_from_data(writer, &lap, true)
}

/// Write Session message with configurable lap count
fn write_session_with_laps(
    writer: &mut FitWriter,
    ride: &Ride,
    num_laps: u16,
) -> Result<(), ExportError> {
    let fields = [
        (field_type::TIMESTAMP, 4, base_type::UINT32), // timestamp
        (2, 4, base_type::UINT32),                     // start_time
        (5, 1, base_type::ENUM),                       // sport (cycling = 2)
        (6, 1, base_type::ENUM),                       // sub_sport (indoor_cycling = 6)
        (7, 4, base_type::UINT32),                     // total_elapsed_time
        (8, 4, base_type::UINT32),                     // total_timer_time
        (9, 4, base_type::UINT32),                     // total_distance
        (11, 2, base_type::UINT16),                    // total_calories
        (16, 1, base_type::UINT8),                     // avg_heart_rate
        (17, 1, base_type::UINT8),                     // max_heart_rate
        (18, 1, base_type::UINT8),                     // avg_cadence
        (20, 2, base_type::UINT16),                    // avg_power
        (21, 2, base_type::UINT16),                    // max_power
        (0, 1, base_type::ENUM),                       // event (session = 8)
        (1, 1, base_type::ENUM),                       // event_type (stop = 1)
        (25, 2, base_type::UINT16),                    // first_lap_index
        (26, 2, base_type::UINT16),                    // num_laps
        (28, 1, base_type::ENUM),                      // trigger (activity_end = 0)
        (34, 2, base_type::UINT16),                    // normalized_power
        (45, 2, base_type::UINT16),                    // threshold_power (FTP)
    ];
    writer.write_definition(5, message_type::SESSION, &fields)?;

    let end_time = ride.ended_at.unwrap_or(ride.started_at);
    let timer_ms = ride.duration_seconds * 1000;
    // From start to end on the clock, pauses included (never less than the riding time).
    let elapsed_ms =
        fit_seconds_between(ride.started_at, end_time).max(ride.duration_seconds) * 1000;
    let total_distance_scaled = (ride.distance_meters * 100.0) as u32;

    writer.write_data_header(5)?;
    writer.write_u32(FitWriter::datetime_to_fit_timestamp(end_time))?;
    writer.write_u32(FitWriter::datetime_to_fit_timestamp(ride.started_at))?;
    writer.write_byte(2)?; // sport = cycling
    writer.write_byte(6)?; // sub_sport = indoor_cycling
    writer.write_u32(elapsed_ms)?;
    writer.write_u32(timer_ms)?;
    writer.write_u32(total_distance_scaled)?;
    writer.write_u16(ride.calories as u16)?;
    writer.write_byte(ride.avg_hr.unwrap_or(0xFF))?;
    writer.write_byte(ride.max_hr.unwrap_or(0xFF))?;
    writer.write_byte(ride.avg_cadence.unwrap_or(0xFF))?;
    writer.write_u16(ride.avg_power.unwrap_or(0xFFFF))?;
    writer.write_u16(ride.max_power.unwrap_or(0xFFFF))?;
    writer.write_byte(8)?; // event = session
    writer.write_byte(1)?; // event_type = stop
    writer.write_u16(0)?; // first_lap_index
    writer.write_u16(num_laps)?;
    writer.write_byte(0)?; // trigger = activity_end
    writer.write_u16(ride.normalized_power.unwrap_or(0xFFFF))?;
    writer.write_u16(ride.ftp_at_ride)?;

    Ok(())
}

/// Write Activity message
fn write_activity(
    writer: &mut FitWriter,
    ride: &Ride,
    utc_offset_seconds: i32,
) -> Result<(), ExportError> {
    let fields = [
        (field_type::TIMESTAMP, 4, base_type::UINT32), // timestamp
        (0, 4, base_type::UINT32),                     // total_timer_time
        (1, 2, base_type::UINT16),                     // num_sessions
        (2, 1, base_type::ENUM),                       // type (manual = 0)
        (3, 1, base_type::ENUM),                       // event (activity = 26)
        (4, 1, base_type::ENUM),                       // event_type (stop = 1)
        (5, 4, base_type::UINT32),                     // local_timestamp
    ];
    writer.write_definition(6, message_type::ACTIVITY, &fields)?;

    let end_time = ride.ended_at.unwrap_or(ride.started_at);
    let total_time_ms = ride.duration_seconds * 1000;

    writer.write_data_header(6)?;
    writer.write_u32(FitWriter::datetime_to_fit_timestamp(end_time))?;
    writer.write_u32(total_time_ms)?;
    writer.write_u16(1)?; // num_sessions = 1
    writer.write_byte(0)?; // type = manual
    writer.write_byte(26)?; // event = activity
    writer.write_byte(1)?; // event_type = stop
                           // The same moment on the rider's clock: FIT's local_timestamp.
    let local =
        FitWriter::datetime_to_fit_timestamp(end_time).wrapping_add_signed(utc_offset_seconds);
    writer.write_u32(local)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use uuid::Uuid;

    fn create_test_ride() -> Ride {
        let user_id = Uuid::new_v4();
        let start = Utc.with_ymd_and_hms(2026, 1, 15, 7, 30, 0).unwrap();
        let mut ride = Ride::new(user_id, 200, start);
        ride.ended_at = Some(start + chrono::Duration::seconds(10));
        ride.duration_seconds = 3600;
        ride.distance_meters = 30000.0;
        ride.avg_power = Some(180);
        ride.max_power = Some(350);
        ride.avg_hr = Some(145);
        ride.max_hr = Some(175);
        ride.avg_cadence = Some(85);
        ride.calories = 720;
        ride
    }

    fn create_test_samples(count: usize) -> Vec<RideSample> {
        (0..count)
            .map(|i| RideSample {
                elapsed_seconds: i as u32,
                power_watts: Some(180 + (i % 30) as u16),
                cadence_rpm: Some(85),
                heart_rate_bpm: Some(145),
                speed_kmh: Some(30.0),
                distance_meters: i as f64 * 8.33,
                calories: (i as f64 * 0.2) as u32,
                resistance_level: None,
                target_power: None,
                trainer_grade: None,
            })
            .collect()
    }

    /// Decode a FIT file with `fitparser` and return its messages.
    fn decode(bytes: &[u8]) -> Vec<fitparser::FitDataRecord> {
        fitparser::from_bytes(bytes).expect("the exported file must decode")
    }

    fn of_kind(
        records: &[fitparser::FitDataRecord],
        kind: fitparser::profile::MesgNum,
    ) -> Vec<&fitparser::FitDataRecord> {
        records.iter().filter(|r| r.kind() == kind).collect()
    }

    fn field<'a>(record: &'a fitparser::FitDataRecord, name: &str) -> &'a fitparser::Value {
        record
            .fields()
            .iter()
            .find(|f| f.name() == name)
            .map(|f| f.value())
            .unwrap_or_else(|| panic!("no {name} in {:?}", record.kind()))
    }

    fn workout_with_two_steps() -> Workout {
        use crate::workouts::types::{PowerTarget, SegmentType, WorkoutSegment};
        let step = |seconds, percent| WorkoutSegment {
            segment_type: SegmentType::SteadyState,
            duration_seconds: seconds,
            power_target: PowerTarget::percent_ftp(percent),
            cadence_target: None,
            text_event: None,
        };
        Workout::new("Two steps".to_string(), vec![step(4, 50), step(6, 80)])
    }

    #[test]
    fn every_export_decodes_with_its_records_and_uint8_fields_intact() {
        use fitparser::profile::MesgNum;
        use fitparser::Value;

        let ride = create_test_ride();
        let samples = create_test_samples(10);
        let workout = workout_with_two_steps();
        let laps = LapData::from_segment_durations(&samples, &[4, 6], ride.started_at);
        let exports = [
            ("export_fit", export_fit(&ride, &samples).unwrap(), 1),
            (
                "export_fit_with_laps",
                export_fit_with_laps(&ride, &samples, &laps).unwrap(),
                2,
            ),
            (
                "export_fit_with_segments",
                export_fit_with_segments(&ride, &samples, &[4, 6]).unwrap(),
                2,
            ),
            (
                "export_fit_with_workout",
                export_fit_with_workout(&ride, &samples, Some(&workout)).unwrap(),
                2,
            ),
            (
                "export_fit_with_workout (free ride)",
                export_fit_with_workout(&ride, &samples, None).unwrap(),
                1,
            ),
        ];

        for (name, bytes, lap_count) in exports {
            let records = decode(&bytes);
            let points = of_kind(&records, MesgNum::Record);
            assert_eq!(points.len(), samples.len(), "{name}: records");
            for (point, sample) in points.iter().zip(&samples) {
                assert_eq!(
                    field(point, "power"),
                    &Value::UInt16(sample.power_watts.unwrap()),
                    "{name}"
                );
                assert_eq!(field(point, "heart_rate"), &Value::UInt8(145), "{name}");
                assert_eq!(field(point, "cadence"), &Value::UInt8(85), "{name}");
            }
            assert_eq!(
                of_kind(&records, MesgNum::Lap).len(),
                lap_count,
                "{name}: laps"
            );
            let sessions = of_kind(&records, MesgNum::Session);
            assert_eq!(sessions.len(), 1, "{name}: sessions");
            assert_eq!(
                field(sessions[0], "avg_heart_rate"),
                &Value::UInt8(145),
                "{name}"
            );
            assert_eq!(of_kind(&records, MesgNum::Activity).len(), 1, "{name}");
        }
    }

    #[test]
    fn the_summary_messages_use_the_profiles_field_numbers() {
        use fitparser::profile::MesgNum;

        let ride = create_test_ride();
        let samples = create_test_samples(10);
        let bytes = export_ride_fit(&ride, &samples, &[], &[3], -5 * 3600).unwrap();
        let records = decode(&bytes);
        let text = |record, name| field(record, name).to_string();

        let file_id = of_kind(&records, MesgNum::FileId)[0];
        assert_eq!(text(file_id, "type"), "activity");
        assert_eq!(text(file_id, "manufacturer"), "development");
        assert_eq!(text(file_id, "product_name"), APP_NAME);

        let device = of_kind(&records, MesgNum::DeviceInfo)[0];
        assert_eq!(text(device, "device_index"), "creator");
        assert_eq!(text(device, "manufacturer"), "development");
        assert_eq!(text(device, "product_name"), APP_NAME);

        let laps = of_kind(&records, MesgNum::Lap);
        assert_eq!(laps.len(), 2);
        for lap in laps {
            assert_eq!(text(lap, "event"), "lap");
            assert_eq!(text(lap, "event_type"), "stop");
            assert_eq!(text(lap, "avg_heart_rate"), "145");
            assert_eq!(text(lap, "max_heart_rate"), "145");
            assert_eq!(text(lap, "avg_cadence"), "85");
            assert_eq!(text(lap, "sport"), "cycling");
            assert_eq!(text(lap, "sub_sport"), "indoor_cycling");
        }

        let session = of_kind(&records, MesgNum::Session)[0];
        assert_eq!(text(session, "event"), "session");
        assert_eq!(text(session, "event_type"), "stop");
        assert_eq!(text(session, "first_lap_index"), "0");
        assert_eq!(text(session, "num_laps"), "2");
        assert_eq!(text(session, "trigger"), "activity_end");
        assert_eq!(text(session, "avg_power"), "180");
        assert_eq!(text(session, "max_power"), "350");
        assert_eq!(text(session, "threshold_power"), "200");

        let activity = of_kind(&records, MesgNum::Activity)[0];
        match (
            field(activity, "timestamp"),
            field(activity, "local_timestamp"),
        ) {
            (fitparser::Value::Timestamp(utc), fitparser::Value::Timestamp(local)) => {
                assert_eq!(*utc - *local, chrono::Duration::hours(5), "UTC-5");
            }
            other => panic!("timestamps expected, got {other:?}"),
        }
    }

    #[test]
    fn a_pause_is_a_timer_stop_and_later_records_keep_their_real_times() {
        use fitparser::profile::MesgNum;
        use fitparser::Value;

        // 10 seconds of riding, with the clock stopped for 20 s after the 6th.
        let start = Utc.with_ymd_and_hms(2026, 12, 14, 2, 0, 0).unwrap();
        let mut ride = Ride::new(Uuid::nil(), 200, start);
        ride.ended_at = Some(start + chrono::Duration::seconds(30));
        ride.duration_seconds = 10;
        let samples: Vec<RideSample> = (1..=10)
            .map(|s| {
                let mut sample = RideSample::new(s);
                sample.power_watts = Some(150);
                sample
            })
            .collect();
        let stops = [ClockStop {
            after_seconds: 6,
            seconds: 20,
        }];
        let bytes = export_ride_fit(&ride, &samples, &stops, &[4], 0).unwrap();
        let records = decode(&bytes);
        let seconds = |record, name| match field(record, name) {
            Value::Timestamp(t) => (t.with_timezone(&Utc) - start).num_seconds(),
            other => panic!("{name}: a timestamp expected, got {other:?}"),
        };
        let number = |record, name| match field(record, name) {
            Value::Float64(v) => *v,
            other => panic!("{name}: a number expected, got {other:?}"),
        };

        let times: Vec<i64> = of_kind(&records, MesgNum::Record)
            .into_iter()
            .map(|r| seconds(r, "timestamp"))
            .collect();
        assert_eq!(times, [1, 2, 3, 4, 5, 6, 27, 28, 29, 30]);

        let timer: Vec<(i64, String)> = of_kind(&records, MesgNum::Event)
            .into_iter()
            .map(|e| (seconds(e, "timestamp"), field(e, "event_type").to_string()))
            .collect();
        let timer: Vec<(i64, &str)> = timer.iter().map(|(t, k)| (*t, k.as_str())).collect();
        assert_eq!(
            timer,
            [(0, "start"), (6, "stop_all"), (26, "start"), (30, "stop")]
        );

        // The second lap (riding seconds 5 to 10) holds the pause.
        let laps = of_kind(&records, MesgNum::Lap);
        assert_eq!(laps.len(), 2);
        assert_eq!(seconds(laps[1], "start_time"), 5);
        assert_eq!(seconds(laps[1], "timestamp"), 30);
        assert_eq!(number(laps[1], "total_timer_time"), 6.0);
        assert_eq!(number(laps[1], "total_elapsed_time"), 26.0);
        assert_eq!(number(laps[0], "total_elapsed_time"), 4.0);

        let session = of_kind(&records, MesgNum::Session)[0];
        assert_eq!(number(session, "total_timer_time"), 10.0);
        assert_eq!(number(session, "total_elapsed_time"), 30.0);
    }

    #[test]
    fn test_export_fit_generates_valid_header() {
        let ride = create_test_ride();
        let samples = create_test_samples(10);

        let result = export_fit(&ride, &samples);
        assert!(result.is_ok());

        let data = result.unwrap();
        // Check header size
        assert_eq!(data[0], 14);
        // Check protocol version
        assert_eq!(data[1], 0x20);
        // Check .FIT signature
        assert_eq!(&data[8..12], b".FIT");
    }

    #[test]
    fn test_export_fit_empty_samples_error() {
        let ride = create_test_ride();
        let samples: Vec<RideSample> = vec![];

        let result = export_fit(&ride, &samples);
        assert!(result.is_err());
    }

    #[test]
    fn test_export_fit_header_crc_covers_data_size() {
        let ride = create_test_ride();
        let samples = create_test_samples(10);

        let data = export_fit(&ride, &samples).unwrap();
        let data_size = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        assert_eq!(data_size as usize, data.len() - 14 - 2);
        let stored = u16::from_le_bytes([data[12], data[13]]);
        assert_eq!(stored, calculate_crc(&data[0..12]));
    }

    #[test]
    fn test_datetime_to_fit_timestamp() {
        use chrono::TimeZone;
        // FIT epoch is 1989-12-31 00:00:00 UTC
        let dt = Utc.with_ymd_and_hms(1989, 12, 31, 0, 0, 0).unwrap();
        assert_eq!(FitWriter::datetime_to_fit_timestamp(dt), 0);

        // One day later
        let dt = Utc.with_ymd_and_hms(1990, 1, 1, 0, 0, 0).unwrap();
        assert_eq!(FitWriter::datetime_to_fit_timestamp(dt), 86400);
    }

    #[test]
    fn test_fit_crc_calculation() {
        // Test with known data
        let data = b"test";
        let crc = calculate_crc(data);
        // CRC should be non-zero for non-empty data
        assert_ne!(crc, 0);
    }

    #[test]
    fn test_lap_data_from_samples() {
        let ride = create_test_ride();
        let samples = create_test_samples(100);

        // Test creating lap data from first 50 samples
        let lap = LapData::from_samples(&samples, 0, 50, ride.started_at);
        assert!(lap.is_some());

        let lap = lap.unwrap();
        assert_eq!(lap.duration_seconds, 50);
        assert!(lap.avg_power.is_some());
        assert!(lap.avg_hr.is_some());
        assert!(lap.avg_cadence.is_some());
    }

    #[test]
    fn test_lap_data_from_samples_invalid_range() {
        let ride = create_test_ride();
        let samples = create_test_samples(10);

        // Start >= end should return None
        let lap = LapData::from_samples(&samples, 5, 5, ride.started_at);
        assert!(lap.is_none());

        // End > samples.len() should return None
        let lap = LapData::from_samples(&samples, 0, 100, ride.started_at);
        assert!(lap.is_none());
    }

    #[test]
    fn test_lap_data_from_segment_durations() {
        let ride = create_test_ride();
        let samples = create_test_samples(120); // 2 minutes of samples

        // Create 3 segments: 30s, 30s, 30s
        let segment_durations = vec![30, 30, 30];
        let laps = LapData::from_segment_durations(&samples, &segment_durations, ride.started_at);

        // Should have 4 laps (3 segments + remaining samples)
        assert_eq!(laps.len(), 4);

        // First lap should cover ~30 seconds
        assert!(laps[0].duration_seconds >= 29 && laps[0].duration_seconds <= 31);
    }

    #[test]
    fn test_lap_data_from_segment_durations_empty() {
        let ride = create_test_ride();
        let samples = create_test_samples(60);

        // Empty segments should return empty laps
        let laps = LapData::from_segment_durations(&samples, &[], ride.started_at);
        assert!(laps.is_empty());

        // Empty samples should return empty laps
        let laps = LapData::from_segment_durations(&[], &[30, 30], ride.started_at);
        assert!(laps.is_empty());
    }

    #[test]
    fn test_export_fit_with_laps() {
        let ride = create_test_ride();
        let samples = create_test_samples(120);

        // Create 3 laps
        let laps = vec![
            LapData::from_samples(&samples, 0, 40, ride.started_at).unwrap(),
            LapData::from_samples(&samples, 40, 80, ride.started_at).unwrap(),
            LapData::from_samples(&samples, 80, 120, ride.started_at).unwrap(),
        ];

        let result = export_fit_with_laps(&ride, &samples, &laps);
        assert!(result.is_ok());

        let data = result.unwrap();
        // Check valid FIT header
        assert_eq!(data[0], 14);
        assert_eq!(data[1], 0x20);
        assert_eq!(&data[8..12], b".FIT");

        // File should be larger than single-lap export due to multiple lap messages
        let single_lap_result = export_fit(&ride, &samples).unwrap();
        assert!(data.len() > single_lap_result.len());
    }

    #[test]
    fn test_export_fit_with_laps_empty_laps_fallback() {
        let ride = create_test_ride();
        let samples = create_test_samples(60);

        // Empty laps should fall back to single-lap export
        let result = export_fit_with_laps(&ride, &samples, &[]);
        assert!(result.is_ok());

        // Should produce the same result as export_fit
        let expected = export_fit(&ride, &samples).unwrap();
        let actual = result.unwrap();
        assert_eq!(actual.len(), expected.len());
    }

    #[test]
    fn test_export_fit_with_segments() {
        let ride = create_test_ride();
        let samples = create_test_samples(120);

        // Create a workout with 3 segments
        let segment_durations = vec![40, 40, 40];

        let result = export_fit_with_segments(&ride, &samples, &segment_durations);
        assert!(result.is_ok());

        let data = result.unwrap();
        // Check valid FIT header
        assert_eq!(data[0], 14);
        assert_eq!(data[1], 0x20);
        assert_eq!(&data[8..12], b".FIT");
    }

    #[test]
    fn test_export_fit_with_segments_empty_fallback() {
        let ride = create_test_ride();
        let samples = create_test_samples(60);

        // Empty segments should fall back to single-lap export
        let result = export_fit_with_segments(&ride, &samples, &[]);
        assert!(result.is_ok());

        // Should produce the same result as export_fit
        let expected = export_fit(&ride, &samples).unwrap();
        let actual = result.unwrap();
        assert_eq!(actual.len(), expected.len());
    }

    #[test]
    fn test_export_fit_with_laps_preserves_header_format() {
        let ride = create_test_ride();
        let samples = create_test_samples(100);

        let laps = vec![
            LapData::from_samples(&samples, 0, 50, ride.started_at).unwrap(),
            LapData::from_samples(&samples, 50, 100, ride.started_at).unwrap(),
        ];

        let result = export_fit_with_laps(&ride, &samples, &laps);
        assert!(result.is_ok());

        let data = result.unwrap();

        // Verify FIT header structure
        assert_eq!(data[0], 14); // Header size
        assert_eq!(data[1], 0x20); // Protocol version 2.0

        // Profile version (bytes 2-3, little endian)
        let profile_version = u16::from_le_bytes([data[2], data[3]]);
        assert_eq!(profile_version, 2100); // 21.00

        // Data type signature
        assert_eq!(&data[8..12], b".FIT");
    }

    fn create_test_workout() -> Workout {
        use crate::workouts::{PowerTarget, SegmentType, WorkoutSegment};

        let segments = vec![
            WorkoutSegment {
                segment_type: SegmentType::Warmup,
                duration_seconds: 30,
                power_target: PowerTarget::percent_ftp(50),
                cadence_target: None,
                text_event: Some("Warm up!".to_string()),
            },
            WorkoutSegment {
                segment_type: SegmentType::SteadyState,
                duration_seconds: 60,
                power_target: PowerTarget::percent_ftp(90),
                cadence_target: None,
                text_event: None,
            },
            WorkoutSegment {
                segment_type: SegmentType::Intervals,
                duration_seconds: 30,
                power_target: PowerTarget::percent_ftp(120),
                cadence_target: None,
                text_event: Some("Push!".to_string()),
            },
            WorkoutSegment {
                segment_type: SegmentType::Cooldown,
                duration_seconds: 30,
                power_target: PowerTarget::percent_ftp(40),
                cadence_target: None,
                text_event: None,
            },
        ];

        Workout::new("Test Workout".to_string(), segments)
    }

    #[test]
    fn test_extract_workout_segment_durations() {
        let workout = create_test_workout();
        let durations = extract_workout_segment_durations(&workout);

        assert_eq!(durations.len(), 4);
        assert_eq!(durations[0], 30); // Warmup
        assert_eq!(durations[1], 60); // Steady state
        assert_eq!(durations[2], 30); // Intervals
        assert_eq!(durations[3], 30); // Cooldown
    }

    #[test]
    fn test_extract_workout_segment_durations_empty() {
        let workout = Workout::new("Empty Workout".to_string(), vec![]);
        let durations = extract_workout_segment_durations(&workout);

        assert!(durations.is_empty());
    }

    #[test]
    fn test_export_fit_with_workout() {
        let ride = create_test_ride();
        let samples = create_test_samples(150); // 2.5 minutes of samples
        let workout = create_test_workout();

        let result = export_fit_with_workout(&ride, &samples, Some(&workout));
        assert!(result.is_ok());

        let data = result.unwrap();
        // Check valid FIT header
        assert_eq!(data[0], 14);
        assert_eq!(data[1], 0x20);
        assert_eq!(&data[8..12], b".FIT");

        // File should be larger than single-lap export due to multiple lap messages
        let single_lap_result = export_fit(&ride, &samples).unwrap();
        assert!(data.len() > single_lap_result.len());
    }

    #[test]
    fn test_export_fit_with_workout_none_fallback() {
        let ride = create_test_ride();
        let samples = create_test_samples(60);

        // None workout should fall back to single-lap export
        let result = export_fit_with_workout(&ride, &samples, None);
        assert!(result.is_ok());

        // Should produce the same result as export_fit
        let expected = export_fit(&ride, &samples).unwrap();
        let actual = result.unwrap();
        assert_eq!(actual.len(), expected.len());
    }

    #[test]
    fn test_export_fit_with_workout_empty_segments_fallback() {
        let ride = create_test_ride();
        let samples = create_test_samples(60);
        let workout = Workout::new("Empty Workout".to_string(), vec![]);

        // Workout with no segments should fall back to single-lap export
        let result = export_fit_with_workout(&ride, &samples, Some(&workout));
        assert!(result.is_ok());

        // Should produce the same result as export_fit
        let expected = export_fit(&ride, &samples).unwrap();
        let actual = result.unwrap();
        assert_eq!(actual.len(), expected.len());
    }

    #[test]
    fn test_export_fit_with_workout_preserves_header() {
        let ride = create_test_ride();
        let samples = create_test_samples(150);
        let workout = create_test_workout();

        let result = export_fit_with_workout(&ride, &samples, Some(&workout));
        assert!(result.is_ok());

        let data = result.unwrap();

        // Verify FIT header structure
        assert_eq!(data[0], 14); // Header size
        assert_eq!(data[1], 0x20); // Protocol version 2.0

        // Profile version (bytes 2-3, little endian)
        let profile_version = u16::from_le_bytes([data[2], data[3]]);
        assert_eq!(profile_version, 2100); // 21.00

        // Data type signature
        assert_eq!(&data[8..12], b".FIT");
    }
}
