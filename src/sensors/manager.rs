//! Bluetooth sensor discovery and connection.
//!
//! Finds FTMS trainers, heart-rate straps and OpenBikeControl controllers, and connects
//! them through the FTMS crate (`crates/ftms`, copied from Fiets). Their measurements, button
//! presses and link changes arrive as [`SensorEvent`]s; the crate's link supervisor
//! reconnects a dropped device with back-off, sooner when the OS reports the drop.
//!
//! Nothing here writes to the trainer's Control Point. A ride does that through
//! [`SensorManager::start_trainer_task`], whose every write passes the command filter.

use crate::sensors::devices::{
    ConnectedController, ConnectedHeartRate, ConnectedTrainer, EventSink, TrainerInfo,
};
use crate::sensors::follow::{rescan, FollowedIds, FollowedPeripheral};
use crate::sensors::trainer::{self, BleTrainer, TrainerSetup, TrainerTask};
use crate::sensors::types::{
    ConnectionState, DiscoveredSensor, Protocol, SensorConfig, SensorError, SensorEvent,
    SensorReading, SensorType,
};
use crate::trainer::PowerLimits;
use btleplug::api::{
    Central, CentralEvent, CentralState, Manager as _, Peripheral as _, ScanFilter,
};
use btleplug::platform::{Adapter, Manager, Peripheral, PeripheralId};
use crossbeam::channel::Receiver;
use ftms::fitness_machine_service::FitnessMachineService;
use ftms::heart_rate_service::HeartRateService;
use ftms::link_supervisor::LinkDrops;
use ftms::open_bike_control::encode_app_info;
use ftms::open_bike_control_service::OpenBikeControlService;
use ftms::uuids::{
    FITNESS_MACHINE_SERVICE_UUID, HEART_RATE_SERVICE_UUID, OPEN_BIKE_CONTROL_SERVICE_UUID,
};
use futures::stream::{BoxStream, StreamExt};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{broadcast, Mutex};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// OS reports of lost links that a slow supervisor can fall behind by.
const LINK_DROP_BUFFER: usize = 16;

/// Manages Bluetooth sensor discovery and connections.
pub struct SensorManager {
    config: SensorConfig,
    adapter: Option<Adapter>,
    sink: EventSink,
    /// Discovered sensors (device_id -> DiscoveredSensor)
    discovered: Arc<Mutex<HashMap<String, DiscoveredSensor>>>,
    trainer: Option<(String, ConnectedTrainer<FollowedPeripheral<Adapter>>)>,
    heart_rate: Option<(String, ConnectedHeartRate<FollowedPeripheral<Adapter>>)>,
    controller: Option<(String, ConnectedController<FollowedPeripheral<Adapter>>)>,
    /// The button ids the app uses, which a controller is told when it connects.
    controller_buttons: Vec<u8>,
    /// The connected devices, which `rescan` scans for while the OS has forgotten them.
    followed: FollowedIds<PeripheralId>,
    rescan: Option<(CancellationToken, JoinHandle<()>)>,
    /// The adapter's disconnect reports, for the link supervisors.
    link_drops: broadcast::Sender<PeripheralId>,
    adapter_events: Option<JoinHandle<()>>,
    is_scanning: Arc<Mutex<bool>>,
    /// Discovery timeout task (aborted when the scan stops early)
    discovery_timeout_handle: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl SensorManager {
    /// Create a new sensor manager.
    pub fn new(config: SensorConfig) -> Self {
        Self {
            config,
            adapter: None,
            sink: EventSink::new(None),
            discovered: Arc::new(Mutex::new(HashMap::new())),
            trainer: None,
            heart_rate: None,
            controller: None,
            controller_buttons: Vec::new(),
            followed: FollowedIds::default(),
            rescan: None,
            link_drops: broadcast::channel(LINK_DROP_BUFFER).0,
            adapter_events: None,
            is_scanning: Arc::new(Mutex::new(false)),
            discovery_timeout_handle: Arc::new(Mutex::new(None)),
        }
    }

    /// Create a new sensor manager with default configuration.
    pub fn with_defaults() -> Self {
        Self::new(SensorConfig::default())
    }

    /// Initialize the BLE adapter. Call this before any other operation.
    pub async fn initialize(&mut self) -> Result<(), SensorError> {
        tracing::info!("Initializing SensorManager");

        let manager = Manager::new()
            .await
            .map_err(|e| SensorError::BleError(e.to_string()))?;
        let adapter = manager
            .adapters()
            .await
            .map_err(|e| SensorError::BleError(e.to_string()))?
            .into_iter()
            .next()
            .ok_or(SensorError::AdapterNotFound)?;

        // The OS's reports of lost links reach the supervisors sooner than their checks.
        let mut events = adapter
            .events()
            .await
            .map_err(|e| SensorError::BleError(e.to_string()))?;
        let drops = self.link_drops.clone();
        self.adapter_events = Some(tokio::spawn(async move {
            while let Some(event) = events.next().await {
                if let CentralEvent::DeviceDisconnected(id) = event {
                    tracing::debug!("The OS reported {id} disconnected");
                    // Fails only without supervisors.
                    let _ = drops.send(id);
                }
            }
        }));

        // A device the OS forgot after its link dropped comes back only through a scan.
        let token = CancellationToken::new();
        let task = tokio::spawn(rescan(
            adapter.clone(),
            self.followed.clone(),
            self.is_scanning.clone(),
            token.clone(),
        ));
        self.rescan = Some((token, task));

        tracing::info!("BLE adapter initialized");
        self.adapter = Some(adapter);
        Ok(())
    }

    /// Get an event receiver for sensor events.
    pub fn event_receiver(&mut self) -> Receiver<SensorEvent> {
        let (tx, rx) = crossbeam::channel::unbounded();
        self.sink.set_events(tx);
        rx
    }

    /// Every reading from now on, for a ride.
    pub fn readings(&self) -> broadcast::Receiver<SensorReading> {
        self.sink.readings()
    }

    /// The button ids the app uses (`ControllerSettings::used_ids`), told to a controller
    /// when it next connects.
    pub fn set_controller_buttons(&mut self, ids: Vec<u8>) {
        self.controller_buttons = ids;
    }

    /// Send an error to the event receiver, so the app can show it to the rider.
    pub fn report_error(&self, message: String) {
        self.sink.send(SensorEvent::Error(message));
    }

    /// Start scanning for trainers and heart-rate straps.
    ///
    /// The scan stops by itself after `discovery_timeout_secs`.
    /// If the scan can't start, a `ScanStopped` event is sent so the screen leaves its
    /// scanning state, and the error is returned.
    pub async fn start_discovery(&mut self) -> Result<(), SensorError> {
        let result = self.begin_discovery().await;
        if result.is_err() {
            self.sink.send(SensorEvent::ScanStopped);
        }
        result
    }

    async fn begin_discovery(&mut self) -> Result<(), SensorError> {
        let adapter = self.adapter.as_ref().ok_or(SensorError::AdapterNotFound)?;

        {
            let mut is_scanning = self.is_scanning.lock().await;
            if *is_scanning {
                return Ok(());
            }
            *is_scanning = true;
        }

        tracing::info!("Starting sensor discovery");
        self.discovered.lock().await.clear();

        // Subscribe before scanning so no advertisement is missed.
        let events = match adapter.events().await {
            Ok(events) => events,
            Err(e) => {
                *self.is_scanning.lock().await = false;
                return Err(SensorError::ScanFailed(e.to_string()));
            }
        };

        // Scan without a service filter. On Windows a filter with several services only
        // matches devices that advertise all of them, so it would find nothing. Devices
        // are sorted by their advertised services in `process_discovery_events` instead.
        if let Err(e) = adapter.start_scan(ScanFilter::default()).await {
            *self.is_scanning.lock().await = false;
            return Err(SensorError::ScanFailed(e.to_string()));
        }

        tokio::spawn(Self::process_discovery_events(
            adapter.clone(),
            events,
            self.discovered.clone(),
            self.sink.clone(),
            self.is_scanning.clone(),
        ));

        self.sink.send(SensorEvent::ScanStarted);

        let timeout_secs = self.config.discovery_timeout_secs;
        let is_scanning = self.is_scanning.clone();
        let sink = self.sink.clone();
        let adapter = adapter.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(timeout_secs)).await;

            let mut scanning = is_scanning.lock().await;
            if *scanning {
                tracing::info!("Discovery timeout reached ({timeout_secs}s), stopping scan");
                *scanning = false;
                drop(scanning);

                if let Err(e) = adapter.stop_scan().await {
                    tracing::warn!("Failed to stop scan on timeout: {e}");
                }
                sink.send(SensorEvent::ScanStopped);
            }
        });
        *self.discovery_timeout_handle.lock().await = Some(handle);

        Ok(())
    }

    async fn process_discovery_events(
        adapter: Adapter,
        mut events: BoxStream<'static, CentralEvent>,
        discovered: Arc<Mutex<HashMap<String, DiscoveredSensor>>>,
        sink: EventSink,
        is_scanning: Arc<Mutex<bool>>,
    ) {
        // Services last logged for each device, so the log shows changes, not every packet.
        let mut seen: HashMap<PeripheralId, Vec<Uuid>> = HashMap::new();

        while let Some(event) = events.next().await {
            if !*is_scanning.lock().await {
                break;
            }

            // A device's advertised services can arrive after the device is first
            // reported (always on macOS; on Windows they may come in a later packet), so
            // look at the device again on every advertisement.
            let id = match event {
                CentralEvent::DeviceDiscovered(id)
                | CentralEvent::DeviceUpdated(id)
                | CentralEvent::ServicesAdvertisement { id, .. } => id,
                CentralEvent::StateUpdate(CentralState::PoweredOff) => {
                    sink.send(SensorEvent::Error(
                        "Bluetooth is turned off. Turn it on and scan again.".to_string(),
                    ));
                    continue;
                }
                _ => continue,
            };
            let Ok(peripheral) = adapter.peripheral(&id).await else {
                continue;
            };
            let Ok(Some(properties)) = peripheral.properties().await else {
                continue;
            };

            let is_new = !seen.contains_key(&id);
            if seen.get(&id) != Some(&properties.services) {
                tracing::debug!(
                    "Bluetooth device {:?} ({}) advertises {:?}",
                    properties.local_name,
                    id,
                    properties.services
                );
                seen.insert(id.clone(), properties.services.clone());
            }
            if is_new {
                sink.send(SensorEvent::DevicesSeen(seen.len()));
            }

            let Some((sensor_type, protocol)) = classify_services(&properties.services) else {
                continue;
            };
            let sensor = DiscoveredSensor {
                device_id: peripheral.id().to_string(),
                name: properties
                    .local_name
                    .unwrap_or_else(|| format!("Unnamed {sensor_type}")),
                sensor_type,
                protocol,
                signal_strength: properties.rssi,
                last_seen: Instant::now(),
            };

            // Report a sensor when it first appears and again if its name arrives later.
            let previous = discovered
                .lock()
                .await
                .insert(sensor.device_id.clone(), sensor.clone());
            if previous.is_none_or(|p| p.name != sensor.name) {
                tracing::info!("Found {}: {}", sensor.sensor_type, sensor.name);
                sink.send(SensorEvent::Discovered(sensor));
            }
        }
    }

    /// Stop scanning.
    pub async fn stop_discovery(&mut self) -> Result<(), SensorError> {
        let adapter = self.adapter.as_ref().ok_or(SensorError::AdapterNotFound)?;

        {
            let mut is_scanning = self.is_scanning.lock().await;
            if !*is_scanning {
                return Ok(());
            }
            *is_scanning = false;
        }

        if let Some(handle) = self.discovery_timeout_handle.lock().await.take() {
            handle.abort();
        }

        tracing::info!("Stopping sensor discovery");
        adapter
            .stop_scan()
            .await
            .map_err(|e| SensorError::ScanFailed(e.to_string()))?;

        self.sink.send(SensorEvent::ScanStopped);
        Ok(())
    }

    /// Connect to a discovered trainer or heart-rate strap and start its data.
    pub async fn connect(&mut self, device_id: &str) -> Result<(), SensorError> {
        tracing::info!("Connecting to sensor: {device_id}");
        self.connection_changed(device_id, ConnectionState::Connecting);
        let result = self.open(device_id).await;
        let state = match result {
            Ok(()) => ConnectionState::Connected,
            Err(_) => ConnectionState::Disconnected,
        };
        self.connection_changed(device_id, state);
        result
    }

    fn connection_changed(&self, device_id: &str, state: ConnectionState) {
        self.sink.send(SensorEvent::ConnectionChanged {
            device_id: device_id.to_string(),
            state,
        });
    }

    /// Connect, find the device's services and set it up as a trainer or a strap.
    async fn open(&mut self, device_id: &str) -> Result<(), SensorError> {
        let adapter = self.adapter.as_ref().ok_or(SensorError::AdapterNotFound)?;
        let peripheral = adapter
            .peripherals()
            .await
            .map_err(|e| SensorError::BleError(e.to_string()))?
            .into_iter()
            .find(|p| p.id().to_string() == device_id)
            .ok_or_else(|| SensorError::SensorNotFound(device_id.to_string()))?;

        let timeout = Duration::from_secs(self.config.connection_timeout_secs);
        match tokio::time::timeout(timeout, peripheral.connect()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(SensorError::ConnectionFailed(e.to_string())),
            Err(_) => {
                // Dropping the connect doesn't cancel it on every platform.
                let _ = peripheral.disconnect().await;
                return Err(SensorError::ConnectionTimeout);
            }
        }

        let result = self.set_up(device_id, &peripheral).await;
        if result.is_err() {
            let _ = peripheral.disconnect().await;
        }
        result
    }

    async fn set_up(
        &mut self,
        device_id: &str,
        peripheral: &Peripheral,
    ) -> Result<(), SensorError> {
        let adapter = self.adapter.clone().ok_or(SensorError::AdapterNotFound)?;
        let services = ftms::gatt::discover_services(peripheral)
            .await
            .map_err(|e| SensorError::ConnectionFailed(e.to_string()))?;
        let drops = drops_of(self.link_drops.subscribe(), peripheral.id());
        // The device by its id, so it's found again if the OS forgets it.
        let followed = FollowedPeripheral::new(adapter, peripheral.id());

        // First: a phone running BikeControl may offer other services too.
        if let Some(service) = services
            .iter()
            .find(|s| s.uuid == OPEN_BIKE_CONTROL_SERVICE_UUID)
        {
            if self.controller.is_some() {
                return Err(SensorError::ConnectionFailed(
                    "a controller is already connected; disconnect it first".to_string(),
                ));
            }
            let obc = OpenBikeControlService::new(followed, service.clone()).ok_or(
                SensorError::ConnectionFailed(
                    "the controller doesn't send its button presses".to_string(),
                ),
            )?;
            let app_info = encode_app_info(
                "indoor-ride",
                env!("CARGO_PKG_VERSION"),
                &self.controller_buttons,
            );
            let controller = ConnectedController::setup(
                obc,
                device_id.to_string(),
                drops,
                self.sink.clone(),
                app_info,
            )
            .await?;
            self.controller = Some((device_id.to_string(), controller));
            self.follow(peripheral.id());
            return Ok(());
        }

        if let Some(service) = services
            .iter()
            .find(|s| s.uuid == FITNESS_MACHINE_SERVICE_UUID)
        {
            if self.trainer.is_some() {
                return Err(SensorError::ConnectionFailed(
                    "a trainer is already connected; disconnect it first".to_string(),
                ));
            }
            let fms = FitnessMachineService::new(followed, service.clone()).ok_or(
                SensorError::ConnectionFailed(
                    "the trainer has no FTMS Control Point, so it can't be controlled".to_string(),
                ),
            )?;
            let trainer =
                ConnectedTrainer::setup(fms, device_id.to_string(), drops, self.sink.clone())
                    .await?;
            self.trainer = Some((device_id.to_string(), trainer));
            self.follow(peripheral.id());
            return Ok(());
        }

        if let Some(service) = services.iter().find(|s| s.uuid == HEART_RATE_SERVICE_UUID) {
            if self.heart_rate.is_some() {
                return Err(SensorError::ConnectionFailed(
                    "a heart-rate strap is already connected; disconnect it first".to_string(),
                ));
            }
            let hrs = HeartRateService::new(followed, service.clone()).ok_or(
                SensorError::ConnectionFailed(
                    "the strap doesn't send heart-rate measurements".to_string(),
                ),
            )?;
            let strap =
                ConnectedHeartRate::setup(hrs, device_id.to_string(), drops, self.sink.clone())
                    .await?;
            self.heart_rate = Some((device_id.to_string(), strap));
            self.follow(peripheral.id());
            return Ok(());
        }

        Err(SensorError::Unsupported)
    }

    /// Disconnect from a sensor. A ride's trainer task must have released the trainer
    /// first.
    pub async fn disconnect(&mut self, device_id: &str) -> Result<(), SensorError> {
        tracing::info!("Disconnecting from sensor: {device_id}");
        // First, so the disconnect doesn't start a scan for it.
        self.unfollow(device_id);
        if self.trainer.as_ref().is_some_and(|(id, _)| id == device_id) {
            if let Some((_, trainer)) = self.trainer.take() {
                trainer.shutdown().await;
            }
        } else if self
            .heart_rate
            .as_ref()
            .is_some_and(|(id, _)| id == device_id)
        {
            if let Some((_, strap)) = self.heart_rate.take() {
                strap.shutdown().await;
            }
        } else if self
            .controller
            .as_ref()
            .is_some_and(|(id, _)| id == device_id)
        {
            if let Some((_, controller)) = self.controller.take() {
                controller.shutdown().await;
            }
        }
        self.connection_changed(device_id, ConnectionState::Disconnected);
        Ok(())
    }

    fn follow(&self, id: PeripheralId) {
        self.followed_ids().push(id);
    }

    fn unfollow(&self, device_id: &str) {
        self.followed_ids().retain(|id| id.to_string() != device_id);
    }

    fn followed_ids(&self) -> std::sync::MutexGuard<'_, Vec<PeripheralId>> {
        self.followed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether a scan is running.
    pub async fn is_scanning(&self) -> bool {
        *self.is_scanning.lock().await
    }

    /// Whether a trainer is connected (its link may be down and reconnecting).
    pub fn has_trainer(&self) -> bool {
        self.trainer.is_some()
    }

    /// What the connected trainer reported about itself.
    pub fn trainer_info(&self) -> Option<TrainerInfo> {
        self.trainer.as_ref().map(|(_, trainer)| trainer.info())
    }

    /// Start a ride's trainer task on the connected trainer. Needs a tokio runtime.
    pub fn start_trainer_task(
        &self,
        limits: PowerLimits,
        low_target_watts: u16,
    ) -> Option<(BleTrainer, TrainerTask)> {
        let (_, connected) = self.trainer.as_ref()?;
        Some(trainer::spawn(
            connected.service().clone(),
            TrainerSetup {
                limits,
                ranges: connected.info().ranges(),
                low_target_watts,
            },
        ))
    }

    /// Stop scanning and disconnect every sensor. A ride's trainer task must have
    /// released the trainer first.
    pub async fn shutdown(&mut self) {
        tracing::info!("Shutting down SensorManager");
        // First, so the disconnects don't start a scan; it stops a scan it started.
        self.followed_ids().clear();
        if let Some((token, task)) = self.rescan.take() {
            token.cancel();
            let _ = task.await;
        }
        let _ = self.stop_discovery().await;
        if let Some((id, trainer)) = self.trainer.take() {
            trainer.shutdown().await;
            self.connection_changed(&id, ConnectionState::Disconnected);
        }
        if let Some((id, strap)) = self.heart_rate.take() {
            strap.shutdown().await;
            self.connection_changed(&id, ConnectionState::Disconnected);
        }
        if let Some((id, controller)) = self.controller.take() {
            controller.shutdown().await;
            self.connection_changed(&id, ConnectionState::Disconnected);
        }
        if let Some(task) = self.adapter_events.take() {
            task.abort();
        }
    }
}

/// The adapter's reports that `id` disconnected, as the link supervisor wants them.
/// After Fiets' `drops_of` (`src-tauri/src/bluetooth/device_context.rs`, commit `1cf6eaa`,
/// MIT, see `crates/ftms/LICENSE`).
fn drops_of(drops: broadcast::Receiver<PeripheralId>, id: PeripheralId) -> LinkDrops {
    Box::pin(futures::stream::unfold(
        (drops, id),
        |(mut drops, id)| async move {
            loop {
                match drops.recv().await {
                    Ok(dropped) if dropped == id => return Some(((), (drops, id))),
                    Ok(_) => {}
                    // Missed some: one of them may have been this device.
                    Err(broadcast::error::RecvError::Lagged(_)) => return Some(((), (drops, id))),
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            }
        },
    ))
}

/// Decide what kind of sensor a device is from the services it advertises.
///
/// A KICKR advertises both FTMS and Cycling Power; it counts as a trainer. A device that
/// advertises OpenBikeControl is a controller whatever else it offers. Devices with none
/// of FTMS, Heart Rate and OpenBikeControl aren't listed.
fn classify_services(services: &[Uuid]) -> Option<(SensorType, Protocol)> {
    if services.contains(&OPEN_BIKE_CONTROL_SERVICE_UUID) {
        Some((SensorType::Controller, Protocol::BleOpenBikeControl))
    } else if services.contains(&FITNESS_MACHINE_SERVICE_UUID) {
        Some((SensorType::Trainer, Protocol::BleFtms))
    } else if services.contains(&HEART_RATE_SERVICE_UUID) {
        Some((SensorType::HeartRate, Protocol::BleHeartRate))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cycling Power Service (0x1818), which the KICKR also advertises.
    const CYCLING_POWER: Uuid = Uuid::from_u128(0x0000_1818_0000_1000_8000_0080_5f9b_34fb);

    #[test]
    fn trainer_advertising_ftms_and_power_is_a_trainer() {
        let services = [CYCLING_POWER, FITNESS_MACHINE_SERVICE_UUID];
        assert_eq!(
            classify_services(&services),
            Some((SensorType::Trainer, Protocol::BleFtms))
        );
    }

    #[test]
    fn a_heart_rate_strap_is_listed_and_a_power_meter_is_not() {
        assert_eq!(
            classify_services(&[HEART_RATE_SERVICE_UUID]),
            Some((SensorType::HeartRate, Protocol::BleHeartRate))
        );
        assert_eq!(classify_services(&[CYCLING_POWER]), None);
    }

    #[test]
    fn an_open_bike_control_device_is_a_controller_even_with_ftms() {
        assert_eq!(
            classify_services(&[FITNESS_MACHINE_SERVICE_UUID, OPEN_BIKE_CONTROL_SERVICE_UUID]),
            Some((SensorType::Controller, Protocol::BleOpenBikeControl))
        );
    }

    #[test]
    fn device_without_known_services_is_not_a_sensor() {
        // Before macOS delivers the advertised services, the list is empty.
        assert_eq!(classify_services(&[]), None);
        assert_eq!(classify_services(&[Uuid::nil()]), None);
    }

    #[tokio::test]
    async fn a_scan_that_cannot_start_reports_scan_stopped() {
        // No adapter: initialize() was never called, as when Bluetooth is unavailable.
        let mut manager = SensorManager::with_defaults();
        let events = manager.event_receiver();

        assert!(manager.start_discovery().await.is_err());
        assert!(matches!(events.try_recv(), Ok(SensorEvent::ScanStopped)));
        assert!(!manager.is_scanning().await);
    }

    #[test]
    fn no_trainer_task_without_a_trainer() {
        let manager = SensorManager::with_defaults();
        let limits = PowerLimits {
            ceiling_watts: 800,
            steady_max_watts: 300,
        };
        assert!(manager.start_trainer_task(limits, 50).is_none());
        assert!(!manager.has_trainer());
    }
}
