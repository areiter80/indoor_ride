//! Tests for device setup, on Fiets' fake peripheral, and for turning FTMS data into
//! readings.

use super::*;
use crossbeam::channel::Receiver;
use ftms::link_supervisor::no_link_drops;
use ftms::testing::{
    fitness_machine_service, heart_rate_service, open_bike_control_service, Call, FakePeripheral,
};
use ftms::uuids::{
    FMC_CONTROL_POINT_UUID, FMC_FEATURES_UUID, FMC_INDOOR_BIKE_DATA_UUID,
    FMC_SUPPORTED_POWER_RANGE_UUID, FMC_SUPPORTED_RESISTANCE_RANGE_UUID, HRC_MEASUREMENT_UUID,
    OBC_APP_INFO_UUID, OBC_BUTTON_STATE_UUID,
};
use std::time::Duration;

/// Measures cadence (bit 1) and power (bit 14); accepts resistance (2), power (3),
/// simulation (13), wheel circumference (14) and spin down (15).
const MACHINE: u32 = 0x0000_4002;
const TARGETS: u32 = 0x0000_E00C;

/// More Data 0 (speed present), power present: 10 km/h, 200 W.
const BIKE_DATA: [u8; 6] = [0x40, 0x00, 0xE8, 0x03, 0xC8, 0x00];

fn sink() -> (EventSink, Receiver<SensorEvent>) {
    let (tx, rx) = crossbeam::channel::unbounded();
    (EventSink::new(Some(tx)), rx)
}

fn features_bytes() -> Vec<u8> {
    let mut bytes = MACHINE.to_le_bytes().to_vec();
    bytes.extend(TARGETS.to_le_bytes());
    bytes
}

fn range_bytes(min: i16, max: i16, increment: u16) -> Vec<u8> {
    let mut bytes = min.to_le_bytes().to_vec();
    bytes.extend(max.to_le_bytes());
    bytes.extend(increment.to_le_bytes());
    bytes
}

fn kickr_like() -> FakePeripheral {
    let peripheral = FakePeripheral::new();
    peripheral.set_value(FMC_FEATURES_UUID, &features_bytes());
    peripheral.set_value(FMC_SUPPORTED_POWER_RANGE_UUID, &range_bytes(0, 2000, 1));
    peripheral.set_value(
        FMC_SUPPORTED_RESISTANCE_RANGE_UUID,
        &range_bytes(0, 1000, 10),
    );
    peripheral
}

fn info() -> TrainerInfo {
    TrainerInfo {
        features: Some((MACHINE, TARGETS)),
        power_range: Some(ReportedRange {
            min: 0,
            max: 2000,
            increment: 1,
        }),
        resistance_range: Some(ReportedRange {
            min: 0,
            max: 1000,
            increment: 10,
        }),
    }
}

async fn settle() {
    tokio::time::sleep(Duration::from_secs(1)).await;
}

#[test]
fn the_report_names_what_the_trainer_supports() {
    assert_eq!(
        info().report(),
        vec![
            "Feature (0x2ACC): 0x00004002 0x0000e00c",
            "Measures: cadence, power measurement",
            "Accepts: resistance target, power target, indoor bike simulation parameters, \
             wheel circumference, spin down control",
            "Power range (0x2AD8): 0 to 2000 W in steps of 1 W",
            "Resistance range (0x2AD6): 0.0 to 100.0 in steps of 1.0",
        ]
    );
    assert_eq!(
        TrainerInfo::default().report(),
        vec![
            "Feature (0x2ACC): not readable",
            "Power range (0x2AD8): not readable",
            "Resistance range (0x2AD6): not readable",
        ]
    );
}

#[test]
fn the_power_range_becomes_the_filters_range() {
    assert_eq!(info().ranges().power_watts, Some((0, 2000)));
    assert_eq!(info().supports_power_target(), Some(true));
    assert_eq!(TrainerInfo::default().ranges().power_watts, None);
    assert_eq!(TrainerInfo::default().supports_power_target(), None);
}

#[test]
fn bike_data_becomes_a_reading() {
    let data = IndoorBikeData {
        power: Some(-5),
        cadence: Some(89.6),
        speed: Some(31.5),
        ..IndoorBikeData::default()
    };
    let reading = reading_from_bike_data(&data);
    assert_eq!(reading.power_watts, Some(0));
    assert_eq!(reading.cadence_rpm, Some(90));
    assert_eq!(reading.speed_kmh, Some(31.5));
    assert_eq!(reading.heart_rate_bpm, None);

    let odd = IndoorBikeData {
        cadence: Some(f32::NAN),
        speed: Some(-1.0),
        ..IndoorBikeData::default()
    };
    let reading = reading_from_bike_data(&odd);
    assert_eq!(reading.cadence_rpm, None);
    assert_eq!(reading.speed_kmh, None);
    assert_eq!(reading.power_watts, None);
}

#[test]
fn heart_rate_without_skin_contact_is_no_reading() {
    let mut measurement = HeartRateMeasurement {
        heart_rate: 142,
        ..HeartRateMeasurement::default()
    };
    assert_eq!(
        reading_from_heart_rate(&measurement).and_then(|r| r.heart_rate_bpm),
        Some(142)
    );
    measurement.sensor_contact = Some(false);
    assert!(reading_from_heart_rate(&measurement).is_none());
}

#[tokio::test(start_paused = true)]
async fn a_trainer_reports_its_features_and_data_and_reconnects() {
    let peripheral = kickr_like();
    let fms = FitnessMachineService::new(peripheral.clone(), fitness_machine_service())
        .expect("the fixture has a control point");
    let (sink, events) = sink();
    let mut ride_readings = sink.readings();

    let trainer = ConnectedTrainer::setup(fms, "kickr".into(), no_link_drops(), sink)
        .await
        .expect("sets up");

    assert_eq!(trainer.info(), info());
    assert!(matches!(
        events.try_recv(),
        Ok(SensorEvent::TrainerInfo { device_id, info: reported })
            if device_id == "kickr" && reported == info()
    ));

    peripheral.notify(FMC_INDOOR_BIKE_DATA_UUID, &BIKE_DATA);
    settle().await;
    let reading: SensorReading = ride_readings.try_recv().expect("a reading");
    assert_eq!(reading.power_watts, Some(200));
    assert_eq!(reading.speed_kmh, Some(10.0));
    assert!(ride_readings.try_recv().is_err());
    // Readings don't go to the app's event channel.
    assert!(!events.try_iter().any(|e| matches!(e, SensorEvent::Data(_))));

    // Setting up writes nothing to the control point.
    assert!(!peripheral
        .calls()
        .iter()
        .any(|call| matches!(call, Call::Write(uuid, _) if *uuid == FMC_CONTROL_POINT_UUID)));

    peripheral.drop_link();
    // The supervisor checks every 2 s and reconnects.
    tokio::time::sleep(Duration::from_secs(5)).await;
    let states: Vec<ConnectionState> = events
        .try_iter()
        .filter_map(|e| match e {
            SensorEvent::ConnectionChanged { state, .. } => Some(state),
            _ => None,
        })
        .collect();
    assert_eq!(
        states,
        [ConnectionState::Reconnecting, ConnectionState::Connected]
    );

    trainer.shutdown().await;
    assert_eq!(peripheral.calls().last(), Some(&Call::Disconnect));
}

#[tokio::test(start_paused = true)]
async fn a_trainer_without_feature_reads_is_still_set_up() {
    let peripheral = FakePeripheral::new();
    let fms = FitnessMachineService::new(peripheral, fitness_machine_service())
        .expect("the fixture has a control point");
    let (sink, _events) = sink();

    let trainer = ConnectedTrainer::setup(fms, "kickr".into(), no_link_drops(), sink)
        .await
        .expect("sets up");

    assert_eq!(trainer.info(), TrainerInfo::default());
}

#[tokio::test(start_paused = true)]
async fn a_strap_sends_heart_rate_to_the_app_and_to_rides() {
    let peripheral = FakePeripheral::new();
    let hrs = HeartRateService::new(peripheral.clone(), heart_rate_service())
        .expect("the fixture has a measurement");
    let (sink, events) = sink();
    let mut ride_readings = sink.readings();

    let strap = ConnectedHeartRate::setup(hrs, "strap".into(), no_link_drops(), sink)
        .await
        .expect("sets up");
    peripheral.notify(HRC_MEASUREMENT_UUID, &[0x00, 142]);
    settle().await;

    assert!(!events.try_iter().any(|e| matches!(e, SensorEvent::Data(_))));
    assert_eq!(
        ride_readings.try_recv().map(|r| r.heart_rate_bpm),
        Ok(Some(142))
    );

    strap.shutdown().await;
    assert_eq!(peripheral.calls().last(), Some(&Call::Disconnect));
}

#[test]
fn only_a_button_going_down_is_a_press() {
    let change = |id, state| ButtonChange { id, state };
    let mut held = HeldButtons::default();

    assert_eq!(
        held.presses(&[change(1, 1), change(0x30, 1)]),
        vec![1, 0x30]
    );
    // Still down when another button changes, and an analog move, aren't new presses.
    assert_eq!(held.presses(&[change(1, 1), change(2, 0x40)]), vec![2]);
    assert_eq!(held.presses(&[change(2, 0x80)]), Vec::<u8>::new());
    assert_eq!(
        held.presses(&[change(1, 0), change(0x30, 0)]),
        Vec::<u8>::new()
    );
    assert_eq!(held.presses(&[change(1, 1)]), vec![1]);

    held.clear();
    assert_eq!(held.presses(&[change(2, 0x80)]), vec![2]);
}

#[tokio::test(start_paused = true)]
async fn a_controller_reports_each_press_once_and_is_told_the_apps_buttons() {
    let peripheral = FakePeripheral::new();
    let obc = OpenBikeControlService::new(peripheral.clone(), open_bike_control_service())
        .expect("the fixture has Button State");
    let (sink, events) = sink();
    let app_info = vec![0x04, 0x01, 0x00, 0x00, 0x01, 0x01];

    let controller =
        ConnectedController::setup(obc, "phone".into(), no_link_drops(), sink, app_info.clone())
            .await
            .expect("sets up");
    settle().await;
    peripheral.notify(OBC_BUTTON_STATE_UUID, &[0x01, 0x01, 0x01, 0x30, 0x01]);
    peripheral.notify(OBC_BUTTON_STATE_UUID, &[0x01, 0x01, 0x00, 0x30, 0x00]);
    peripheral.notify(OBC_BUTTON_STATE_UUID, &[0x01, 0x02, 0x01]);
    settle().await;

    let presses: Vec<Vec<u8>> = events
        .try_iter()
        .filter_map(|e| match e {
            SensorEvent::Buttons(ids) => Some(ids),
            _ => None,
        })
        .collect();
    assert_eq!(presses, vec![vec![0x01, 0x30], vec![0x02]]);
    assert_eq!(
        peripheral.count(&Call::Write(OBC_APP_INFO_UUID, app_info)),
        1
    );

    controller.shutdown().await;
    assert_eq!(peripheral.calls().last(), Some(&Call::Disconnect));
}
