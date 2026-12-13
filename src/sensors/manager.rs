//! Bluetooth sensor discovery, connection and data streaming.
//!
//! Finds FTMS trainers, cycling power meters and heart-rate straps, connects to them,
//! subscribes to their measurement characteristics and turns notifications into
//! [`SensorEvent`]s. A dropped connection is retried with exponential backoff.
//!
//! This manager only reads data. It sends nothing to the trainer's FTMS Control Point:
//! trainer control arrives in Phase 1 with the `Trainer` trait and its command filter.

use crate::sensors::ftms::{
    parse_cycling_power_measurement, parse_heart_rate_measurement, parse_indoor_bike_data,
    CYCLING_POWER_MEASUREMENT_UUID, CYCLING_POWER_SERVICE_UUID, FTMS_SERVICE_UUID,
    HEART_RATE_MEASUREMENT_UUID, HEART_RATE_SERVICE_UUID, INDOOR_BIKE_DATA_UUID,
};
use crate::sensors::reconnection::{ExponentialBackoff, ExponentialBackoffConfig};
use crate::sensors::types::{
    ConnectionState, DiscoveredSensor, Protocol, SensorConfig, SensorError, SensorEvent,
    SensorReading, SensorState, SensorType,
};
use btleplug::api::{
    Central, CentralEvent, CentralState, Manager as _, Peripheral as _, ScanFilter,
};
use btleplug::platform::{Adapter, Manager, Peripheral, PeripheralId};
use crossbeam::channel::{Receiver, Sender};
use futures::stream::BoxStream;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Mutex;
use uuid::Uuid;

/// Characteristics this manager subscribes to.
const MEASUREMENT_UUIDS: [Uuid; 3] = [
    INDOOR_BIKE_DATA_UUID,
    CYCLING_POWER_MEASUREMENT_UUID,
    HEART_RATE_MEASUREMENT_UUID,
];

/// What the notification task for one connected peripheral needs.
struct NotificationContext {
    event_tx: Option<Sender<SensorEvent>>,
    sensor_states: Arc<Mutex<HashMap<String, SensorState>>>,
    device_id: String,
    backoff_config: ExponentialBackoffConfig,
    auto_reconnect: bool,
}

impl NotificationContext {
    fn send(&self, event: SensorEvent) {
        if let Some(tx) = &self.event_tx {
            let _ = tx.send(event);
        }
    }

    async fn set_state(&self, state: ConnectionState) {
        if let Some(s) = self.sensor_states.lock().await.get_mut(&self.device_id) {
            s.connection_state = state;
        }
        self.send(SensorEvent::ConnectionChanged {
            device_id: self.device_id.clone(),
            state,
        });
    }
}

/// Manages Bluetooth sensor discovery, connection, and data streaming.
pub struct SensorManager {
    config: SensorConfig,
    adapter: Option<Adapter>,
    event_tx: Option<Sender<SensorEvent>>,
    /// Discovered sensors (device_id -> DiscoveredSensor)
    discovered: Arc<Mutex<HashMap<String, DiscoveredSensor>>>,
    /// Connected peripherals (device_id -> Peripheral)
    connected: Arc<Mutex<HashMap<String, Peripheral>>>,
    /// Sensor states (device_id -> SensorState)
    sensor_states: Arc<Mutex<HashMap<String, SensorState>>>,
    is_scanning: Arc<Mutex<bool>>,
    /// Discovery timeout task (aborted when the scan stops early)
    discovery_timeout_handle: Arc<Mutex<Option<tokio::task::JoinHandle<()>>>>,
    backoff_config: ExponentialBackoffConfig,
}

impl SensorManager {
    /// Create a new sensor manager.
    pub fn new(config: SensorConfig) -> Self {
        let backoff_config = ExponentialBackoffConfig {
            initial_delay: std::time::Duration::from_secs(1),
            max_delay: std::time::Duration::from_secs(30),
            multiplier: 2.0,
            max_attempts: config.max_reconnect_attempts,
            jitter_factor: 0.0,
        };

        Self {
            config,
            adapter: None,
            event_tx: None,
            discovered: Arc::new(Mutex::new(HashMap::new())),
            connected: Arc::new(Mutex::new(HashMap::new())),
            sensor_states: Arc::new(Mutex::new(HashMap::new())),
            is_scanning: Arc::new(Mutex::new(false)),
            discovery_timeout_handle: Arc::new(Mutex::new(None)),
            backoff_config,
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

        let adapters = manager
            .adapters()
            .await
            .map_err(|e| SensorError::BleError(e.to_string()))?;

        let adapter = adapters
            .into_iter()
            .next()
            .ok_or(SensorError::AdapterNotFound)?;

        tracing::info!("BLE adapter initialized");
        self.adapter = Some(adapter);

        Ok(())
    }

    /// Get an event receiver for sensor events.
    pub fn event_receiver(&mut self) -> Receiver<SensorEvent> {
        let (tx, rx) = crossbeam::channel::unbounded();
        self.event_tx = Some(tx);
        rx
    }

    fn send_event(&self, event: SensorEvent) {
        if let Some(tx) = &self.event_tx {
            let _ = tx.send(event);
        }
    }

    /// Send an error to the event receiver, so the app can show it to the rider.
    pub fn report_error(&self, message: String) {
        self.send_event(SensorEvent::Error(message));
    }

    /// Start scanning for trainers, power meters and heart-rate straps.
    ///
    /// The scan stops by itself after `discovery_timeout_secs`.
    /// If the scan can't start, a `ScanStopped` event is sent so the screen leaves its
    /// scanning state, and the error is returned.
    pub async fn start_discovery(&mut self) -> Result<(), SensorError> {
        let result = self.begin_discovery().await;
        if result.is_err() {
            self.send_event(SensorEvent::ScanStopped);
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
            self.event_tx.clone(),
            self.is_scanning.clone(),
        ));

        self.send_event(SensorEvent::ScanStarted);

        let timeout_secs = self.config.discovery_timeout_secs;
        let is_scanning = self.is_scanning.clone();
        let event_tx = self.event_tx.clone();
        let adapter = adapter.clone();
        let handle = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(timeout_secs)).await;

            let mut scanning = is_scanning.lock().await;
            if *scanning {
                tracing::info!(
                    "Discovery timeout reached ({}s), stopping scan",
                    timeout_secs
                );
                *scanning = false;
                drop(scanning);

                if let Err(e) = adapter.stop_scan().await {
                    tracing::warn!("Failed to stop scan on timeout: {}", e);
                }
                if let Some(tx) = &event_tx {
                    let _ = tx.send(SensorEvent::ScanStopped);
                }
            }
        });
        *self.discovery_timeout_handle.lock().await = Some(handle);

        Ok(())
    }

    async fn process_discovery_events(
        adapter: Adapter,
        mut events: BoxStream<'static, CentralEvent>,
        discovered: Arc<Mutex<HashMap<String, DiscoveredSensor>>>,
        event_tx: Option<Sender<SensorEvent>>,
        is_scanning: Arc<Mutex<bool>>,
    ) {
        use futures::stream::StreamExt;

        let send = |event: SensorEvent| {
            if let Some(tx) = &event_tx {
                let _ = tx.send(event);
            }
        };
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
                    send(SensorEvent::Error(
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
                send(SensorEvent::DevicesSeen(seen.len()));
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
                send(SensorEvent::Discovered(sensor));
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

        self.send_event(SensorEvent::ScanStopped);
        Ok(())
    }

    /// Connect to a discovered sensor and start streaming its data.
    pub async fn connect(&mut self, device_id: &str) -> Result<(), SensorError> {
        let adapter = self.adapter.as_ref().ok_or(SensorError::AdapterNotFound)?;

        tracing::info!("Connecting to sensor: {}", device_id);
        self.send_event(SensorEvent::ConnectionChanged {
            device_id: device_id.to_string(),
            state: ConnectionState::Connecting,
        });

        let result = Self::open_peripheral(adapter, device_id).await;
        let peripheral = match result {
            Ok(p) => p,
            Err(e) => {
                self.send_event(SensorEvent::ConnectionChanged {
                    device_id: device_id.to_string(),
                    state: ConnectionState::Disconnected,
                });
                return Err(e);
            }
        };

        self.connected
            .lock()
            .await
            .insert(device_id.to_string(), peripheral.clone());

        if let Some(found) = self.discovered.lock().await.get(device_id) {
            let state = SensorState {
                id: Uuid::new_v4(),
                device_id: device_id.to_string(),
                name: found.name.clone(),
                sensor_type: found.sensor_type,
                protocol: found.protocol,
                connection_state: ConnectionState::Connected,
                signal_strength: found.signal_strength,
                battery_level: None,
                last_data_at: None,
                is_primary: false,
            };
            self.sensor_states
                .lock()
                .await
                .insert(device_id.to_string(), state);
        }

        self.send_event(SensorEvent::ConnectionChanged {
            device_id: device_id.to_string(),
            state: ConnectionState::Connected,
        });

        let ctx = NotificationContext {
            event_tx: self.event_tx.clone(),
            sensor_states: self.sensor_states.clone(),
            device_id: device_id.to_string(),
            backoff_config: self.backoff_config.clone(),
            auto_reconnect: self.config.auto_reconnect,
        };
        tokio::spawn(Self::handle_notifications(peripheral, ctx));

        tracing::info!("Connected to sensor: {}", device_id);
        Ok(())
    }

    /// Find a peripheral, connect, discover services and subscribe to its measurements.
    async fn open_peripheral(
        adapter: &Adapter,
        device_id: &str,
    ) -> Result<Peripheral, SensorError> {
        let peripheral = adapter
            .peripherals()
            .await
            .map_err(|e| SensorError::BleError(e.to_string()))?
            .into_iter()
            .find(|p| p.id().to_string() == device_id)
            .ok_or_else(|| SensorError::SensorNotFound(device_id.to_string()))?;

        peripheral
            .connect()
            .await
            .map_err(|e| SensorError::ConnectionFailed(e.to_string()))?;
        Self::subscribe(&peripheral).await?;
        Ok(peripheral)
    }

    /// Discover services and subscribe to the measurement characteristics.
    async fn subscribe(peripheral: &Peripheral) -> Result<(), SensorError> {
        peripheral
            .discover_services()
            .await
            .map_err(|e| SensorError::ConnectionFailed(e.to_string()))?;

        for characteristic in peripheral.characteristics() {
            if MEASUREMENT_UUIDS.contains(&characteristic.uuid) {
                peripheral
                    .subscribe(&characteristic)
                    .await
                    .map_err(|e| SensorError::SubscriptionFailed(e.to_string()))?;
                tracing::debug!("Subscribed to characteristic: {}", characteristic.uuid);
            }
        }
        Ok(())
    }

    /// Forward notifications as events; on disconnect, retry with backoff.
    async fn handle_notifications(peripheral: Peripheral, ctx: NotificationContext) {
        use futures::stream::StreamExt;

        let mut backoff = ExponentialBackoff::with_config(ctx.backoff_config.clone());

        loop {
            match peripheral.notifications().await {
                Ok(mut stream) => {
                    while let Some(notification) = stream.next().await {
                        let Some(reading) =
                            Self::parse_notification(notification.uuid, &notification.value)
                        else {
                            continue;
                        };
                        if let Some(state) = ctx.sensor_states.lock().await.get_mut(&ctx.device_id)
                        {
                            state.last_data_at = Some(Instant::now());
                        }
                        backoff.reset();
                        ctx.send(SensorEvent::Data(reading));
                    }
                }
                Err(e) => tracing::error!("Failed to get notification stream: {}", e),
            }

            tracing::warn!("Sensor {} disconnected", ctx.device_id);

            // An intentional disconnect removes the sensor state, so there is nothing to retry.
            if !ctx.auto_reconnect || !ctx.sensor_states.lock().await.contains_key(&ctx.device_id) {
                break;
            }

            if !Self::reconnect(&peripheral, &ctx, &mut backoff).await {
                ctx.send(SensorEvent::Error(format!(
                    "Lost connection to {} and could not reconnect after {} attempts",
                    ctx.device_id, ctx.backoff_config.max_attempts
                )));
                break;
            }
        }

        ctx.set_state(ConnectionState::Disconnected).await;
    }

    /// Try to reconnect until it works or the attempts run out.
    async fn reconnect(
        peripheral: &Peripheral,
        ctx: &NotificationContext,
        backoff: &mut ExponentialBackoff,
    ) -> bool {
        while !backoff.is_exhausted() {
            let delay = backoff.record_attempt();
            tracing::info!(
                "Reconnect attempt {}/{} for {} in {:?}",
                backoff.current_attempt(),
                ctx.backoff_config.max_attempts,
                ctx.device_id,
                delay
            );
            ctx.set_state(ConnectionState::Reconnecting).await;
            tokio::time::sleep(delay).await;

            let result = match peripheral.connect().await {
                Ok(()) => Self::subscribe(peripheral).await,
                Err(e) => Err(SensorError::ConnectionFailed(e.to_string())),
            };
            match result {
                Ok(()) => {
                    tracing::info!("Reconnected to sensor {}", ctx.device_id);
                    ctx.set_state(ConnectionState::Connected).await;
                    return true;
                }
                Err(e) => tracing::warn!("Reconnection failed for {}: {}", ctx.device_id, e),
            }
        }
        false
    }

    /// Turn one notification into a reading, if it is a measurement we understand.
    fn parse_notification(uuid: Uuid, data: &[u8]) -> Option<SensorReading> {
        let mut reading = SensorReading {
            sensor_id: Uuid::nil(),
            timestamp: Instant::now(),
            power_watts: None,
            cadence_rpm: None,
            heart_rate_bpm: None,
            speed_kmh: None,
            distance_delta_m: None,
        };

        if uuid == INDOOR_BIKE_DATA_UUID {
            let parsed = parse_indoor_bike_data(data)?;
            reading.power_watts = parsed.power_watts.map(|p| p as u16);
            reading.cadence_rpm = parsed.cadence_rpm.map(|c| c as u8);
            reading.heart_rate_bpm = parsed.heart_rate_bpm;
            reading.speed_kmh = parsed.speed_kmh;
        } else if uuid == CYCLING_POWER_MEASUREMENT_UUID {
            let parsed = parse_cycling_power_measurement(data)?;
            reading.power_watts = Some(parsed.power_watts as u16);
        } else if uuid == HEART_RATE_MEASUREMENT_UUID {
            let parsed = parse_heart_rate_measurement(data)?;
            reading.heart_rate_bpm = Some(parsed.heart_rate_bpm as u8);
        } else {
            return None;
        }
        Some(reading)
    }

    /// Disconnect from a sensor.
    pub async fn disconnect(&mut self, device_id: &str) -> Result<(), SensorError> {
        tracing::info!("Disconnecting from sensor: {}", device_id);

        // Remove the state first so the notification task doesn't try to reconnect.
        self.sensor_states.lock().await.remove(device_id);

        let peripheral = self.connected.lock().await.remove(device_id);
        if let Some(peripheral) = peripheral {
            peripheral
                .disconnect()
                .await
                .map_err(|e| SensorError::BleError(e.to_string()))?;
        }

        self.send_event(SensorEvent::ConnectionChanged {
            device_id: device_id.to_string(),
            state: ConnectionState::Disconnected,
        });
        Ok(())
    }

    /// Sensors found by the current or last scan.
    pub async fn get_discovered(&self) -> Vec<DiscoveredSensor> {
        self.discovered.lock().await.values().cloned().collect()
    }

    /// States of the sensors that are connected now.
    pub async fn get_connected(&self) -> Vec<SensorState> {
        self.sensor_states
            .lock()
            .await
            .values()
            .filter(|s| s.connection_state == ConnectionState::Connected)
            .cloned()
            .collect()
    }

    /// Whether a scan is running.
    pub async fn is_scanning(&self) -> bool {
        *self.is_scanning.lock().await
    }

    /// Stop scanning and disconnect every sensor.
    pub async fn shutdown(&mut self) {
        tracing::info!("Shutting down SensorManager");

        let _ = self.stop_discovery().await;

        let device_ids: Vec<String> = self.connected.lock().await.keys().cloned().collect();
        for device_id in device_ids {
            let _ = self.disconnect(&device_id).await;
        }
    }
}

/// Decide what kind of sensor a device is from the services it advertises.
///
/// A KICKR advertises both FTMS and Cycling Power; it counts as a trainer.
fn classify_services(services: &[Uuid]) -> Option<(SensorType, Protocol)> {
    if services.contains(&FTMS_SERVICE_UUID) {
        Some((SensorType::Trainer, Protocol::BleFtms))
    } else if services.contains(&CYCLING_POWER_SERVICE_UUID) {
        Some((SensorType::PowerMeter, Protocol::BleCyclingPower))
    } else if services.contains(&HEART_RATE_SERVICE_UUID) {
        Some((SensorType::HeartRate, Protocol::BleHeartRate))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trainer_advertising_ftms_and_power_is_a_trainer() {
        let services = [CYCLING_POWER_SERVICE_UUID, FTMS_SERVICE_UUID];
        assert_eq!(
            classify_services(&services),
            Some((SensorType::Trainer, Protocol::BleFtms))
        );
    }

    #[test]
    fn classifies_power_meter_and_heart_rate_strap() {
        assert_eq!(
            classify_services(&[CYCLING_POWER_SERVICE_UUID]),
            Some((SensorType::PowerMeter, Protocol::BleCyclingPower))
        );
        assert_eq!(
            classify_services(&[HEART_RATE_SERVICE_UUID]),
            Some((SensorType::HeartRate, Protocol::BleHeartRate))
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
    fn parses_heart_rate_notification() {
        // Flags 0x00: 8-bit heart rate value
        let reading =
            SensorManager::parse_notification(HEART_RATE_MEASUREMENT_UUID, &[0x00, 142]).unwrap();
        assert_eq!(reading.heart_rate_bpm, Some(142));
        assert_eq!(reading.power_watts, None);
    }

    #[test]
    fn ignores_unknown_characteristic() {
        assert!(SensorManager::parse_notification(Uuid::nil(), &[0x00, 142]).is_none());
    }
}
