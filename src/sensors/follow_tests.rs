//! Tests for following a device the OS forgot, on Fiets' fake peripheral and a fake adapter
//! list that forgets it the way btleplug does on macOS.

use super::testing::{FakeSource, Scan};
use super::*;
use crate::sensors::devices::{ConnectedTrainer, EventSink};
use crate::sensors::types::{ConnectionState, SensorEvent};
use ftms::fitness_machine_service::FitnessMachineService;
use ftms::link_supervisor::LinkDrops;
use ftms::testing::{fitness_machine_service, Call, FakePeripheral};
use ftms::uuids::FMC_INDOOR_BIKE_DATA_UUID;
use futures::channel::mpsc;

/// More Data 0 (speed present), power present: 10 km/h, 200 W.
const BIKE_DATA: [u8; 6] = [0x40, 0x00, 0xE8, 0x03, 0xC8, 0x00];

fn some_characteristic() -> Characteristic {
    fitness_machine_service()
        .characteristics
        .into_iter()
        .next()
        .expect("the fixture has characteristics")
}

#[tokio::test(start_paused = true)]
async fn calls_go_to_the_handle_the_adapter_has_now() {
    let old = FakePeripheral::new();
    let source = FakeSource::with(old.clone());
    let followed = FollowedPeripheral::new(source.clone(), old.id());
    followed.connect().await.expect("connects");
    assert!(followed.is_connected().await.unwrap());
    assert_eq!(old.count(&Call::Connect), 1);

    // The OS forgets it: it counts as disconnected, and the dead handle is left alone.
    let dead = source.lose();
    let dead_calls = dead.calls().len();
    assert!(!followed.is_connected().await.unwrap());
    followed.disconnect().await.expect("nothing to disconnect");
    assert!(matches!(
        followed.subscribe(&some_characteristic()).await,
        Err(btleplug::Error::NotConnected)
    ));
    assert!(followed.notifications().await.is_err());
    assert_eq!(dead.calls().len(), dead_calls);

    // A scan finds it again: calls go to the new handle.
    let new = FakePeripheral::new();
    source.find_again(new.clone());
    followed.connect().await.expect("connects the new handle");
    let _stream = followed.notifications().await.expect("a stream");
    assert_eq!(new.calls(), [Call::Connect, Call::Notifications]);
    assert_eq!(dead.calls().len(), dead_calls);
}

#[tokio::test(start_paused = true)]
async fn a_connect_waits_for_the_device_to_be_found_again() {
    let old = FakePeripheral::new();
    let source = FakeSource::with(old.clone());
    let followed = FollowedPeripheral::new(source.clone(), old.id());
    source.lose();

    let connecting = tokio::spawn({
        let followed = followed.clone();
        async move { followed.connect().await }
    });
    time::sleep(Duration::from_secs(2)).await;
    let new = FakePeripheral::new();
    source.find_again(new.clone());

    time::timeout(FIND_POLL * 2, connecting)
        .await
        .expect("connects soon after it's found")
        .unwrap()
        .expect("connects");
    assert_eq!(new.count(&Call::Connect), 1);
}

#[tokio::test(start_paused = true)]
async fn a_connect_gives_up_while_the_device_is_not_found() {
    let old = FakePeripheral::new();
    let source = FakeSource::with(old.clone());
    let followed = FollowedPeripheral::new(source.clone(), old.id());
    source.lose();

    let started = Instant::now();
    let result = followed.connect().await;
    let waited = started.elapsed();

    assert!(matches!(result, Err(btleplug::Error::DeviceNotFound)));
    assert!(
        waited >= FIND_WAIT && waited <= FIND_WAIT + FIND_POLL,
        "{waited:?}"
    );
}

struct Rescan {
    source: FakeSource,
    rider_scanning: Arc<Mutex<bool>>,
    token: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

/// `rescan` following one device that's connected now.
fn start_rescan(followed: bool) -> Rescan {
    let device = FakePeripheral::new();
    let ids: FollowedIds<&'static str> = Arc::new(StdMutex::new(if followed {
        vec![device.id()]
    } else {
        vec![]
    }));
    let source = FakeSource::with(device);
    let rider_scanning = Arc::new(Mutex::new(false));
    let token = CancellationToken::new();
    let task = tokio::spawn(rescan(
        source.clone(),
        ids,
        rider_scanning.clone(),
        token.clone(),
    ));
    Rescan {
        source,
        rider_scanning,
        token,
        task,
    }
}

#[tokio::test(start_paused = true)]
async fn rescan_scans_while_a_device_is_missing_and_stops_once_it_is_found() {
    let rescan = start_rescan(true);
    time::sleep(Duration::from_millis(3500)).await;
    assert_eq!(rescan.source.scans(), []);

    rescan.source.lose();
    time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(rescan.source.scans(), [Scan::Start]);

    // Started again in case something else stopped it.
    time::sleep(RESCAN_RESTART).await;
    assert_eq!(rescan.source.scans(), [Scan::Start, Scan::Start]);

    rescan.source.find_again(FakePeripheral::new());
    time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(
        rescan.source.scans(),
        [Scan::Start, Scan::Start, Scan::Stop]
    );

    rescan.token.cancel();
    rescan.task.await.unwrap();
    assert_eq!(rescan.source.scans().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn rescan_leaves_the_riders_own_scan_running() {
    let rescan = start_rescan(true);
    *rescan.rider_scanning.lock().await = true;

    rescan.source.lose();
    time::sleep(Duration::from_millis(1500)).await;
    rescan.source.find_again(FakePeripheral::new());
    time::sleep(Duration::from_millis(1500)).await;
    rescan.token.cancel();
    rescan.task.await.unwrap();

    assert_eq!(rescan.source.scans(), [Scan::Start]);
}

#[tokio::test(start_paused = true)]
async fn rescan_stops_its_scan_when_it_ends() {
    let rescan = start_rescan(true);
    rescan.source.lose();
    time::sleep(Duration::from_millis(1500)).await;

    rescan.token.cancel();
    rescan.task.await.unwrap();

    assert_eq!(rescan.source.scans(), [Scan::Start, Scan::Stop]);
}

#[tokio::test(start_paused = true)]
async fn rescan_looks_only_for_connected_devices() {
    let rescan = start_rescan(false);
    rescan.source.lose();
    time::sleep(Duration::from_secs(5)).await;
    rescan.token.cancel();
    rescan.task.await.unwrap();

    assert_eq!(rescan.source.scans(), []);
}

/// Step 6 of the Phase 1 ride as macOS does it: the KICKR loses power, the OS reports the
/// link lost and forgets it, and a scan later finds it again as a new handle.
#[tokio::test(start_paused = true)]
async fn a_trainer_the_os_forgot_reconnects_on_its_new_handle_and_its_data_resumes() {
    let old = FakePeripheral::new();
    let source = FakeSource::with(old.clone());
    let fms = FitnessMachineService::new(
        FollowedPeripheral::new(source.clone(), old.id()),
        fitness_machine_service(),
    )
    .expect("the fixture has a control point");
    let (events_tx, events) = crossbeam::channel::unbounded();
    let sink = EventSink::new(Some(events_tx));
    let mut readings = sink.readings();
    let (report_drop, drops) = mpsc::unbounded();
    let drops: LinkDrops = Box::pin(drops);
    let trainer = ConnectedTrainer::setup(fms, "kickr".into(), drops, sink)
        .await
        .expect("sets up");

    let dead = source.lose();
    report_drop.unbounded_send(()).unwrap();
    let dead_calls = dead.calls().len();
    // Not found for a while: the rider sees it reconnecting.
    time::sleep(Duration::from_secs(20)).await;

    let new = FakePeripheral::new();
    source.find_again(new.clone());
    // The supervisor's back-off is at most 8 s by now, and a connect waits 5 s.
    time::sleep(Duration::from_secs(15)).await;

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
    assert_eq!(
        dead.calls().len(),
        dead_calls,
        "the dead handle is left alone"
    );
    assert_eq!(new.count(&Call::Connect), 1);
    assert!(new.count(&Call::Subscribe(FMC_INDOOR_BIKE_DATA_UUID)) >= 1);

    // Power and cadence come from the new handle.
    while readings.try_recv().is_ok() {}
    new.notify(FMC_INDOOR_BIKE_DATA_UUID, &BIKE_DATA);
    time::sleep(Duration::from_millis(10)).await;
    let reading = readings.try_recv().expect("a reading");
    assert_eq!(reading.power_watts, Some(200));

    trainer.shutdown().await;
    assert_eq!(new.calls().last(), Some(&Call::Disconnect));
}
