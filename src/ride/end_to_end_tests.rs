//! The whole Phase 1 path without hardware: a workout file in the data folder, ridden in
//! ERG on a fake KICKR through the Bluetooth trainer task and the ride driver, then saved
//! to `rides/` as a `.fit` file.

use std::time::{Duration, Instant};

use ftms::fitness_machine_service::FitnessMachineService;
use ftms::testing::{fitness_machine_service, Call, FakePeripheral};
use ftms::uuids::FMC_CONTROL_POINT_UUID;
use tokio::sync::broadcast;
use tokio::time;
use uuid::Uuid;

use super::driver;
use super::plan::{power_limits, ride_settings, RideChoice};
use super::RideController;
use crate::sensors::trainer::{spawn, TrainerSetup};
use crate::sensors::types::SensorReading;
use crate::storage::data_folder::DataFolder;
use crate::storage::ride_files::save_ride_file;
use crate::storage::settings::Settings;
use crate::storage::workout_files::load_workouts;
use crate::trainer::TrainerRanges;

/// One minute at 50% FTP, then one at 100%.
const TWO_STEPS: &str = "[COURSE HEADER]
VERSION = 2
UNITS = ENGLISH
DESCRIPTION = Test
FILE NAME = Two steps
MINUTES PERCENT
[END COURSE HEADER]
[COURSE DATA]
0.00\t50
1.00\t50
1.00\t100
2.00\t100
[END COURSE DATA]
";

const REQUEST_CONTROL: [u8; 1] = [0x00];
const RESET: [u8; 1] = [0x01];
const START: [u8; 1] = [0x07];

/// The watts of every Set Target Power write, and every other write as it was.
#[derive(Debug, PartialEq)]
enum Write {
    Target(u16),
    Other(Vec<u8>),
}

fn control_writes(peripheral: &FakePeripheral) -> Vec<Write> {
    peripheral
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            Call::Write(uuid, bytes) if uuid == FMC_CONTROL_POINT_UUID => {
                Some(match bytes.as_slice() {
                    [0x05, low, high] => Write::Target(u16::from_le_bytes([*low, *high])),
                    _ => Write::Other(bytes),
                })
            }
            _ => None,
        })
        .collect()
}

fn reading(watts: u16) -> SensorReading {
    SensorReading {
        sensor_id: Uuid::nil(),
        timestamp: Instant::now(),
        power_watts: Some(watts),
        cadence_rpm: Some(90),
        heart_rate_bpm: None,
        speed_kmh: Some(30.0),
        distance_delta_m: None,
    }
}

#[tokio::test(start_paused = true)]
async fn a_workout_file_is_ridden_in_erg_saved_as_fit_and_the_trainer_released() {
    // The data folder, with the workout in it.
    let dir = tempfile::tempdir().unwrap();
    let (folder, settings) = DataFolder::open(dir.path(), Settings::default).unwrap();
    assert_eq!(settings.rider.ftp_watts, 200);
    std::fs::write(folder.workouts_dir().join("two steps.mrc"), TWO_STEPS).unwrap();
    let loaded = load_workouts(&folder).unwrap();
    let choice = RideChoice::Workout(loaded[0].workout.clone().expect("the file parses"));

    // A KICKR that accepts every write.
    let peripheral = FakePeripheral::new().with_control_point_responder();
    let fms = FitnessMachineService::new(peripheral.clone(), fitness_machine_service())
        .expect("the fixture has a control point");
    fms.connect().await.expect("the fake connects");
    let (trainer, task) = spawn(
        fms,
        TrainerSetup {
            limits: power_limits(&settings),
            ranges: TrainerRanges::default(),
            low_target_watts: settings.power_limits.low_target_watts,
        },
    );

    // Ride it, sending a reading a second, then end it a little after the workout.
    let workout = choice.workout();
    let controller =
        RideController::new(Box::new(trainer), ride_settings(&settings), workout.clone()).unwrap();
    let (readings, readings_rx) = broadcast::channel(64);
    let handle = driver::start(controller, readings_rx).unwrap();
    for _ in 0..130 {
        let _ = readings.send(reading(150));
        time::sleep(Duration::from_secs(1)).await;
    }
    let view = handle.view();
    assert!(view.erg);
    assert!(view.workout.is_some_and(|w| w.complete));
    let finished = handle.end_and_wait().await.expect("a ride was recorded");

    // The file.
    let path = save_ride_file(
        &folder,
        &finished.ride,
        &finished.samples,
        &finished.clock_stops,
        &choice.title(),
        workout.as_ref(),
    )
    .unwrap()
    .expect("a file");
    assert!(path.starts_with(folder.rides_dir()));
    assert!(path.to_string_lossy().ends_with("Two steps.fit"));
    let bytes = std::fs::read(&path).unwrap();
    let records = fitparser::from_bytes(&bytes).expect("the file decodes");
    let count = |kind| records.iter().filter(|r| r.kind() == kind).count();
    let seconds = count(fitparser::profile::MesgNum::Record);
    assert!((128..=131).contains(&seconds), "{seconds} records");
    assert!(count(fitparser::profile::MesgNum::Lap) >= 2);

    // The trainer: control, start, the two steps' targets, then a low target and Reset.
    time::timeout(Duration::from_secs(30), async {
        while !task.is_finished() {
            time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the trainer task ends once the ride lets go of it");
    let writes = control_writes(&peripheral);
    assert_eq!(
        writes[..2],
        [
            Write::Other(REQUEST_CONTROL.to_vec()),
            Write::Other(START.to_vec())
        ]
    );
    assert_eq!(writes[2], Write::Target(100), "50% of 200 W first");
    assert!(writes.contains(&Write::Target(200)), "then 100%");
    assert!(writes
        .iter()
        .all(|w| !matches!(w, Write::Target(watts) if *watts > 200)));
    assert_eq!(
        writes[writes.len() - 2..],
        [
            Write::Target(settings.power_limits.low_target_watts),
            Write::Other(RESET.to_vec())
        ]
    );
}
