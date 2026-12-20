//! The whole Phase 1 path without hardware: a workout file in the data folder, ridden in
//! ERG on a fake KICKR through the Bluetooth trainer task and the ride driver, then saved
//! to `rides/` as a `.fit` file.

use std::time::{Duration, Instant};

use ftms::fitness_machine_service::FitnessMachineService;
use ftms::gatt::GattPeripheral;
use ftms::link_supervisor::supervise_link;
use ftms::testing::{fitness_machine_service, Call, FakePeripheral};
use ftms::uuids::FMC_CONTROL_POINT_UUID;
use futures::channel::mpsc;
use tokio::sync::broadcast;
use tokio::time;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::driver;
use super::plan::{power_limits, ride_settings, RideChoice};
use super::RideController;
use crate::ride::plan::step_limits;
use crate::sensors::follow::testing::FakeSource;
use crate::sensors::follow::FollowedPeripheral;
use crate::sensors::trainer::{spawn, TrainerSetup};
use crate::sensors::types::SensorReading;
use crate::storage::data_folder::DataFolder;
use crate::storage::ride_files::save_ride_file;
use crate::storage::settings::Settings;
use crate::storage::workout_files::{import_files, load_library, plan_import, ImportReport};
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
    // Dropped into workouts/ in Finder, then imported as the library screen does.
    let limits = step_limits(&settings);
    std::fs::write(folder.workouts_dir().join("Two steps.mrc"), TWO_STEPS).unwrap();
    let mut report = ImportReport::default();
    let files = plan_import(&folder, &[folder.workouts_dir()], &mut report);
    import_files(&folder, files, None, limits, &mut report, |_| {});
    assert_eq!(report.imported.len(), 1, "{report:?}");
    let library = load_library(&folder, limits, &settings.zones.bounds()).unwrap();
    let loaded = &library.workouts[0];
    assert_eq!(loaded.relative, "Two steps.txt");
    let choice = RideChoice::Workout(loaded.workout.clone().expect("the file parses"));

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
    let workout = choice.workout(&settings);
    let controller =
        RideController::new(Box::new(trainer), ride_settings(&settings), workout.clone()).unwrap();
    let (readings, readings_rx) = broadcast::channel(64);
    let handle = driver::start(controller, readings_rx, Box::new(|_| {})).unwrap();
    for _ in 0..130 {
        let _ = readings.send(reading(150));
        time::sleep(Duration::from_secs(1)).await;
    }
    let view = handle.view();
    assert!(view.controls_trainer);
    assert!(view.workout.is_some_and(|w| w.complete));
    let finished = handle.end_and_wait().await.expect("a ride was recorded");

    // The file.
    let path = save_ride_file(
        &folder,
        &finished.ride,
        &finished.samples,
        &finished.clock_stops,
        &finished.lap_ends,
        &choice.title(),
    )
    .unwrap()
    .expect("a file");
    assert!(path.starts_with(folder.rides_dir()));
    assert!(path.to_string_lossy().ends_with("Two steps.fit"));
    let bytes = std::fs::read(&path).unwrap();
    let records = fitparser::from_bytes(&bytes).expect("the file decodes");
    let count = |kind| records.iter().filter(|r| r.kind() == kind).count();
    let seconds = count(fitparser::profile::MesgNum::Record);
    // The clock starts once the rider has pedaled for 2 s.
    assert!((125..=129).contains(&seconds), "{seconds} records");
    // One lap per step, and one for the seconds after the workout ended.
    assert_eq!(count(fitparser::profile::MesgNum::Lap), 3);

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
    // Waiting for pedaling: a light resistance (Set Target Resistance, 10% of the range).
    assert!(
        matches!(&writes[2], Write::Other(bytes) if bytes[0] == 0x04),
        "{:?}",
        writes[2]
    );
    // Then ERG: the rider already makes 150 W, more than 50% of 200 W, so there's no
    // ramp up to it.
    assert_eq!(writes[3], Write::Target(100), "{writes:?}");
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

/// Step 6 of the Phase 1 ride: the KICKR loses power mid-ride and comes back. As on
/// macOS, the OS reports the link lost and forgets the KICKR, and a scan finds it again as
/// a new handle; the link supervisor reconnects, as in the app.
#[tokio::test(start_paused = true)]
async fn after_a_lost_link_the_ride_takes_control_again_starts_low_and_ramps_up() {
    let settings = Settings::default();
    let low = settings.power_limits.low_target_watts;
    let peripheral = FakePeripheral::new().with_control_point_responder();
    let source = FakeSource::with(peripheral.clone());
    let fms = FitnessMachineService::new(
        FollowedPeripheral::new(source.clone(), peripheral.id()),
        fitness_machine_service(),
    )
    .expect("the fixture has a control point");
    fms.connect().await.expect("the fake connects");
    let (report_drop, drops) = mpsc::unbounded();
    let supervising = CancellationToken::new();
    tokio::spawn(supervise_link(
        fms.clone(),
        Box::pin(drops),
        supervising.clone(),
    ));
    let (trainer, _task) = spawn(
        fms.clone(),
        TrainerSetup {
            limits: power_limits(&settings),
            ranges: TrainerRanges::default(),
            low_target_watts: low,
        },
    );
    let choice = RideChoice::FixedPower(200);
    let controller = RideController::new(
        Box::new(trainer),
        ride_settings(&settings),
        choice.workout(&settings),
    )
    .unwrap();
    let (readings, readings_rx) = broadcast::channel(64);
    let handle = driver::start(controller, readings_rx, Box::new(|_| {})).unwrap();
    for _ in 0..20 {
        let _ = readings.send(reading(200));
        time::sleep(Duration::from_secs(1)).await;
    }
    let before = control_writes(&peripheral).len();

    // Unplugged: nothing more is written, the clock stops, and the rider is told.
    let dead = source.lose();
    report_drop.unbounded_send(()).unwrap();
    time::sleep(Duration::from_secs(10)).await;
    let view = handle.view();
    assert_eq!(view.phase, super::RidePhase::LinkLost);
    let stopped_at = view.elapsed_seconds;
    // The clock started after 2 s of pedaling.
    assert!((16..=19).contains(&stopped_at), "{stopped_at}");
    assert!(view.messages.iter().any(|m| m.is_error));
    time::sleep(Duration::from_secs(5)).await;
    assert_eq!(handle.view().elapsed_seconds, stopped_at);
    assert_eq!(control_writes(&dead).len(), before);

    // Back: a scan finds it again, and the link supervisor reconnects within one attempt.
    let peripheral = FakePeripheral::new().with_control_point_responder();
    source.find_again(peripheral.clone());
    for _ in 0..25 {
        let _ = readings.send(reading(200));
        time::sleep(Duration::from_secs(1)).await;
    }
    let view = handle.view();
    assert_eq!(view.phase, super::RidePhase::Riding);
    assert!(view.elapsed_seconds > stopped_at + 15);
    assert!(
        !view.messages.iter().any(|m| m.is_error),
        "no red message once it's back: {:?}",
        view.messages
    );

    assert_eq!(control_writes(&dead).len(), before);
    let after: Vec<Write> = control_writes(&peripheral);
    assert_eq!(
        after[..3],
        [
            Write::Other(REQUEST_CONTROL.to_vec()),
            Write::Other(START.to_vec()),
            Write::Target(low),
        ],
        "{after:?}"
    );
    let targets: Vec<u16> = after
        .iter()
        .filter_map(|w| match w {
            Write::Target(watts) => Some(*watts),
            Write::Other(_) => None,
        })
        .collect();
    assert!(
        targets.windows(2).all(|pair| pair[0] < pair[1]),
        "the ramp only goes up: {targets:?}"
    );
    assert!(targets.len() >= 5, "a ramp, not a jump: {targets:?}");
    assert_eq!(targets.last(), Some(&200));

    // The saved ride keeps the gap as a clock stop.
    let finished = handle.end_and_wait().await.expect("a ride was recorded");
    assert_eq!(finished.clock_stops.len(), 1, "{:?}", finished.clock_stops);
    assert!(finished.clock_stops[0].seconds >= 14);
    supervising.cancel();
}
