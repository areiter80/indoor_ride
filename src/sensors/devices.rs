//! A connected trainer, heart-rate strap or controller, over the FTMS crate.
//!
//! Setting one up connects it, starts its measurements and starts the crate's link
//! supervisor, which reconnects with back-off whenever the link drops (found by a check or
//! reported by the OS). Its link changes and measurements become [`SensorEvent`]s. The
//! code is generic over the GATT peripheral so tests can run it on Fiets' fake.

use ftms::feature::{FitnessMachineFeatures, SupportedPowerRange, SupportedResistanceRange};
use ftms::fitness_machine_service::FitnessMachineService;
use ftms::gatt::GattPeripheral;
use ftms::heart_rate::HeartRateMeasurement;
use ftms::heart_rate_service::HeartRateService;
use ftms::indoor_bike_data::IndoorBikeData;
use ftms::link_supervisor::{supervise_link, LinkDrops};
use ftms::open_bike_control::ButtonChange;
use ftms::open_bike_control_service::OpenBikeControlService;
use std::collections::BTreeSet;
use std::time::Instant;
use tokio::sync::{broadcast, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::sensors::types::{ConnectionState, SensorError, SensorEvent, SensorReading};
use crate::trainer::TrainerRanges;

/// Readings the ride driver can fall behind by before it misses some.
const READING_BUFFER: usize = 64;

/// Where a device's events go: the app's event channel, and readings also to every ride
/// that subscribed. Clones share both.
#[derive(Debug, Clone)]
pub struct EventSink {
    events: Option<crossbeam::channel::Sender<SensorEvent>>,
    readings: broadcast::Sender<SensorReading>,
}

impl EventSink {
    pub fn new(events: Option<crossbeam::channel::Sender<SensorEvent>>) -> Self {
        Self {
            events,
            readings: broadcast::channel(READING_BUFFER).0,
        }
    }

    pub fn send(&self, event: SensorEvent) {
        if let SensorEvent::Data(reading) = event {
            // Readings go only to rides. The app's event channel is drained when the
            // window redraws, which macOS stops doing while it's hidden, so a ride's
            // readings would pile up there. Fails only without subscribers.
            let _ = self.readings.send(reading);
            return;
        }
        if let Some(events) = &self.events {
            let _ = events.send(event);
        }
    }

    /// Every reading from now on.
    pub fn readings(&self) -> broadcast::Receiver<SensorReading> {
        self.readings.subscribe()
    }

    /// Send events to `events` from now on (the app asked for a new receiver).
    pub fn set_events(&mut self, events: crossbeam::channel::Sender<SensorEvent>) {
        self.events = Some(events);
    }
}

/// An inclusive range a trainer reported, with its smallest step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportedRange {
    pub min: i16,
    pub max: i16,
    pub increment: u16,
}

/// What the trainer reported about itself when it connected.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrainerInfo {
    /// Fitness Machine Feature (0x2ACC): machine features, then target setting features.
    pub features: Option<(u32, u32)>,
    /// Supported Power Range (0x2AD8), in watts.
    pub power_range: Option<ReportedRange>,
    /// Supported Resistance Level Range (0x2AD6), in steps of 0.1.
    pub resistance_range: Option<ReportedRange>,
}

/// Fitness Machine Feature, machine features field (FTMS 1.0, §4.3.1.1).
const MACHINE_FEATURES: [&str; 17] = [
    "average speed",
    "cadence",
    "total distance",
    "inclination",
    "elevation gain",
    "pace",
    "step count",
    "resistance level",
    "stride count",
    "expended energy",
    "heart rate",
    "metabolic equivalent",
    "elapsed time",
    "remaining time",
    "power measurement",
    "force on belt and power output",
    "user data retention",
];

/// Fitness Machine Feature, target setting features field (FTMS 1.0, §4.3.1.2).
const TARGET_SETTINGS: [&str; 17] = [
    "speed target",
    "inclination target",
    "resistance target",
    "power target",
    "heart rate target",
    "expended energy target",
    "step number target",
    "stride number target",
    "distance target",
    "training time target",
    "time in two heart rate zones target",
    "time in three heart rate zones target",
    "time in five heart rate zones target",
    "indoor bike simulation parameters",
    "wheel circumference",
    "spin down control",
    "cadence target",
];

fn named_bits(bits: u32, names: &[&str]) -> String {
    let named: Vec<String> = names
        .iter()
        .enumerate()
        .filter(|(bit, _)| bits & (1 << bit) != 0)
        .map(|(_, name)| (*name).to_string())
        .collect();
    if named.is_empty() {
        String::from("none")
    } else {
        named.join(", ")
    }
}

impl TrainerInfo {
    pub fn from_reads(
        features: Option<FitnessMachineFeatures>,
        power_range: Option<SupportedPowerRange>,
        resistance_range: Option<SupportedResistanceRange>,
    ) -> Self {
        Self {
            features: features.map(|f| (f.machine_features, f.target_setting_features)),
            power_range: power_range.map(|r| ReportedRange {
                min: r.min,
                max: r.max,
                increment: r.increment,
            }),
            resistance_range: resistance_range.map(|r| ReportedRange {
                min: r.min,
                max: r.max,
                increment: r.increment,
            }),
        }
    }

    /// What the command filter clamps targets to.
    pub fn ranges(&self) -> TrainerRanges {
        TrainerRanges {
            power_watts: self.power_range.map(|r| (r.min, r.max)),
            resistance: self.resistance_range.map(|r| (r.min, r.max, r.increment)),
        }
    }

    /// Whether the trainer said it takes power targets (ERG). None if it said nothing.
    pub fn supports_power_target(&self) -> Option<bool> {
        self.features.map(|(_, targets)| targets & (1 << 3) != 0)
    }

    /// A plain-text report for the log, the screen and `docs/kickr-ftms.md`.
    pub fn report(&self) -> Vec<String> {
        let mut lines = Vec::new();
        match self.features {
            Some((machine, targets)) => {
                lines.push(format!("Feature (0x2ACC): {machine:#010x} {targets:#010x}"));
                lines.push(format!(
                    "Measures: {}",
                    named_bits(machine, &MACHINE_FEATURES)
                ));
                lines.push(format!(
                    "Accepts: {}",
                    named_bits(targets, &TARGET_SETTINGS)
                ));
            }
            None => lines.push(String::from("Feature (0x2ACC): not readable")),
        }
        match self.power_range {
            Some(r) => lines.push(format!(
                "Power range (0x2AD8): {} to {} W in steps of {} W",
                r.min, r.max, r.increment
            )),
            None => lines.push(String::from("Power range (0x2AD8): not readable")),
        }
        match self.resistance_range {
            Some(r) => lines.push(format!(
                "Resistance range (0x2AD6): {:.1} to {:.1} in steps of {:.1}",
                f32::from(r.min) / 10.0,
                f32::from(r.max) / 10.0,
                f32::from(r.increment) / 10.0
            )),
            None => lines.push(String::from("Resistance range (0x2AD6): not readable")),
        }
        lines
    }
}

/// Read the trainer's features and ranges, logging each. A failed read leaves that part
/// out; it doesn't stop the trainer being used.
pub async fn read_trainer_info<P: GattPeripheral>(fms: &FitnessMachineService<P>) -> TrainerInfo {
    let features = fms
        .read_features()
        .await
        .inspect_err(|e| tracing::warn!("Could not read the trainer's features: {e}"))
        .ok();
    let power_range = fms
        .read_supported_power_range()
        .await
        .inspect_err(|e| tracing::warn!("Could not read the trainer's power range: {e}"))
        .ok();
    let resistance_range = fms
        .read_supported_resistance_range()
        .await
        .inspect_err(|e| tracing::warn!("Could not read the trainer's resistance range: {e}"))
        .ok();
    let info = TrainerInfo::from_reads(features, power_range, resistance_range);
    for line in info.report() {
        tracing::info!("Trainer {line}");
    }
    info
}

fn empty_reading() -> SensorReading {
    SensorReading {
        sensor_id: Uuid::nil(),
        timestamp: Instant::now(),
        power_watts: None,
        cadence_rpm: None,
        heart_rate_bpm: None,
        speed_kmh: None,
        distance_delta_m: None,
    }
}

/// A trainer's Indoor Bike Data record as a reading.
pub fn reading_from_bike_data(data: &IndoorBikeData) -> SensorReading {
    SensorReading {
        // A negative power (coasting, on some trainers) counts as 0 W.
        power_watts: data.power.map(|w| u16::try_from(w).unwrap_or(0)),
        cadence_rpm: data
            .cadence
            .filter(|c| c.is_finite())
            .map(|c| c.round().clamp(0.0, 255.0) as u8),
        heart_rate_bpm: data.heart_rate,
        speed_kmh: data.speed.filter(|s| s.is_finite() && *s >= 0.0),
        ..empty_reading()
    }
}

/// A heart-rate measurement as a reading. None while the strap has no contact.
pub fn reading_from_heart_rate(measurement: &HeartRateMeasurement) -> Option<SensorReading> {
    let bpm = measurement.current_heart_rate()?;
    Some(SensorReading {
        heart_rate_bpm: Some(u8::try_from(bpm).unwrap_or(u8::MAX)),
        ..empty_reading()
    })
}

/// Reports a device's link going down and coming back.
async fn report_link(
    mut link_up: watch::Receiver<bool>,
    device_id: String,
    sink: EventSink,
    token: CancellationToken,
) {
    // The receiver counts the state it was made in as seen, so a change made before this
    // task first runs is still reported.
    loop {
        tokio::select! {
            _ = token.cancelled() => break,
            changed = link_up.changed() => {
                if changed.is_err() {
                    break;
                }
                let state = if *link_up.borrow_and_update() {
                    tracing::info!("{device_id}: link up");
                    ConnectionState::Connected
                } else {
                    tracing::warn!("{device_id}: link down, reconnecting");
                    ConnectionState::Reconnecting
                };
                sink.send(SensorEvent::ConnectionChanged {
                    device_id: device_id.clone(),
                    state,
                });
            }
        }
    }
}

/// A connected trainer.
#[derive(Debug)]
pub struct ConnectedTrainer<P: GattPeripheral> {
    fms: FitnessMachineService<P>,
    info: TrainerInfo,
    token: CancellationToken,
    tasks: Vec<JoinHandle<()>>,
}

impl<P: GattPeripheral> ConnectedTrainer<P> {
    /// Connect (if needed), read what the trainer supports, start its Indoor Bike Data and
    /// keep its link up. No control point write is made here.
    pub async fn setup(
        fms: FitnessMachineService<P>,
        device_id: String,
        drops: LinkDrops,
        sink: EventSink,
    ) -> Result<Self, SensorError> {
        if let Err(e) = fms.connect().await {
            fms.close();
            return Err(SensorError::ConnectionFailed(e.to_string()));
        }
        let info = read_trainer_info(&fms).await;
        sink.send(SensorEvent::TrainerInfo {
            device_id: device_id.clone(),
            info,
        });

        let token = CancellationToken::new();
        let mut tasks = Vec::new();
        let data_sink = sink.clone();
        match fms
            .get_indoor_bike_data(
                move |data| data_sink.send(SensorEvent::Data(reading_from_bike_data(&data))),
                token.child_token(),
            )
            .await
        {
            Ok(task) => tasks.push(task),
            Err(e) => {
                tracing::warn!("No Indoor Bike Data from the trainer: {e}");
                sink.send(SensorEvent::Error(format!(
                    "The trainer sends no power or cadence: {e}"
                )));
            }
        }
        tasks.push(tokio::spawn(supervise_link(
            fms.clone(),
            drops,
            token.child_token(),
        )));
        tasks.push(tokio::spawn(report_link(
            fms.link_up_changes(),
            device_id,
            sink,
            token.child_token(),
        )));
        Ok(Self {
            fms,
            info,
            token,
            tasks,
        })
    }

    pub fn service(&self) -> &FitnessMachineService<P> {
        &self.fms
    }

    pub fn info(&self) -> TrainerInfo {
        self.info
    }

    /// Stop its tasks, close the service and disconnect. A ride's trainer task must have
    /// released the trainer first.
    pub async fn shutdown(self) {
        self.token.cancel();
        for task in self.tasks {
            let _ = task.await;
        }
        self.fms.close();
        if let Err(e) = self.fms.disconnect().await {
            tracing::warn!("Trainer did not disconnect cleanly: {e}");
        }
    }
}

/// A connected heart-rate strap.
#[derive(Debug)]
pub struct ConnectedHeartRate<P: GattPeripheral> {
    hrs: HeartRateService<P>,
    token: CancellationToken,
    tasks: Vec<JoinHandle<()>>,
}

impl<P: GattPeripheral> ConnectedHeartRate<P> {
    /// Connect (if needed), subscribe to the heart rate and keep the link up.
    pub async fn setup(
        hrs: HeartRateService<P>,
        device_id: String,
        drops: LinkDrops,
        sink: EventSink,
    ) -> Result<Self, SensorError> {
        // Taken before subscribing, so the first measurement isn't missed.
        let mut measurements = hrs.measurements();
        let subscribed = async {
            hrs.connect().await.map_err(|e| e.to_string())?;
            hrs.ensure_session().await.map_err(|e| e.to_string())
        };
        if let Err(e) = subscribed.await {
            hrs.close();
            return Err(SensorError::SubscriptionFailed(e));
        }

        let token = CancellationToken::new();
        let forward_token = token.child_token();
        let forward_sink = sink.clone();
        let forwarder = tokio::spawn(async move {
            loop {
                let received = tokio::select! {
                    _ = forward_token.cancelled() => break,
                    received = measurements.recv() => received,
                };
                match received {
                    Ok(measurement) => {
                        if let Some(reading) = reading_from_heart_rate(&measurement) {
                            forward_sink.send(SensorEvent::Data(reading));
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let tasks = vec![
            forwarder,
            tokio::spawn(supervise_link(hrs.clone(), drops, token.child_token())),
            tokio::spawn(report_link(
                hrs.link_up_changes(),
                device_id,
                sink,
                token.child_token(),
            )),
        ];
        Ok(Self { hrs, token, tasks })
    }

    /// Stop its tasks, close the service and disconnect.
    pub async fn shutdown(self) {
        self.token.cancel();
        for task in self.tasks {
            let _ = task.await;
        }
        self.hrs.close();
        if let Err(e) = self.hrs.disconnect().await {
            tracing::warn!("Heart-rate strap did not disconnect cleanly: {e}");
        }
    }
}

/// Which buttons a controller holds down, to tell a new press from a repeat: the protocol
/// sends a button again when another changes, and an analog input on every move.
#[derive(Debug, Default)]
pub struct HeldButtons {
    down: BTreeSet<u8>,
}

impl HeldButtons {
    /// The buttons `changes` pressed that weren't already down, in the message's order.
    pub fn presses(&mut self, changes: &[ButtonChange]) -> Vec<u8> {
        let mut pressed = Vec::new();
        for change in changes {
            if change.is_down() {
                if self.down.insert(change.id) {
                    pressed.push(change.id);
                }
            } else {
                self.down.remove(&change.id);
            }
        }
        pressed
    }

    /// Forget every held button: a release sent while the link was down is lost.
    pub fn clear(&mut self) {
        self.down.clear();
    }
}

/// A connected controller: BikeControl on a phone, or a controller that speaks
/// OpenBikeControl itself.
#[derive(Debug)]
pub struct ConnectedController<P: GattPeripheral> {
    obc: OpenBikeControlService<P>,
    token: CancellationToken,
    tasks: Vec<JoinHandle<()>>,
}

impl<P: GattPeripheral> ConnectedController<P> {
    /// Connect (if needed), subscribe to its buttons, tell it which buttons the app uses
    /// (`app_info`, on every link: it forgets on a disconnect) and keep the link up. Each
    /// new press becomes a [`SensorEvent::Buttons`].
    pub async fn setup(
        obc: OpenBikeControlService<P>,
        device_id: String,
        drops: LinkDrops,
        sink: EventSink,
        app_info: Vec<u8>,
    ) -> Result<Self, SensorError> {
        // Taken before subscribing, so the first press isn't missed.
        let mut buttons = obc.buttons();
        let subscribed = async {
            obc.connect().await.map_err(|e| e.to_string())?;
            obc.ensure_session().await.map_err(|e| e.to_string())
        };
        if let Err(e) = subscribed.await {
            obc.close();
            return Err(SensorError::SubscriptionFailed(e));
        }

        let token = CancellationToken::new();
        let forward_token = token.child_token();
        let forward_sink = sink.clone();
        let mut link_up = obc.link_up_changes();
        let info_obc = obc.clone();
        let forwarder = tokio::spawn(async move {
            let mut held = HeldButtons::default();
            send_app_info(&info_obc, &app_info).await;
            loop {
                tokio::select! {
                    _ = forward_token.cancelled() => break,
                    changed = link_up.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        held.clear();
                        if *link_up.borrow_and_update() {
                            send_app_info(&info_obc, &app_info).await;
                        }
                    }
                    received = buttons.recv() => match received {
                        Ok(changes) => {
                            let pressed = held.presses(&changes);
                            if !pressed.is_empty() {
                                forward_sink.send(SensorEvent::Buttons(pressed));
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => held.clear(),
                        Err(broadcast::error::RecvError::Closed) => break,
                    },
                }
            }
        });
        let tasks = vec![
            forwarder,
            tokio::spawn(supervise_link(obc.clone(), drops, token.child_token())),
            tokio::spawn(report_link(
                obc.link_up_changes(),
                device_id,
                sink,
                token.child_token(),
            )),
        ];
        Ok(Self { obc, token, tasks })
    }

    /// Stop its tasks, close the service and disconnect.
    pub async fn shutdown(self) {
        self.token.cancel();
        for task in self.tasks {
            let _ = task.await;
        }
        self.obc.close();
        if let Err(e) = self.obc.disconnect().await {
            tracing::warn!("Controller did not disconnect cleanly: {e}");
        }
    }
}

/// Tell the controller which buttons the app uses. It still works without, so a failure
/// is only logged.
async fn send_app_info<P: GattPeripheral>(obc: &OpenBikeControlService<P>, app_info: &[u8]) {
    if let Err(e) = obc.send_app_info(app_info).await {
        tracing::warn!("Could not tell the controller which buttons the app uses: {e}");
    }
}

#[cfg(test)]
#[path = "devices_tests.rs"]
mod tests;
