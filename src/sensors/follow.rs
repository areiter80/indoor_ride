//! Following a connected device by its id when the OS forgets it.
//!
//! On macOS, btleplug 0.11 forgets a device once the OS reports it disconnected: it drops
//! the device from its lists (`corebluetooth/internal.rs`, `on_peripheral_disconnect`, and
//! `common/adapter_manager.rs`, `emit`). Calls on the old handle are never answered after
//! that, so no reconnect through it can work. The device comes back only when a scan finds
//! it again, as a new handle. So the app talks to a connected device through a
//! [`FollowedPeripheral`], which uses whichever handle the adapter has for the device's id
//! now, and [`rescan`] keeps a scan running while a connected device is missing. btleplug
//! drops a disconnected device from the adapter's list on Windows too, so it's followed the
//! same way there.

use std::fmt;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use btleplug::api::{Central, Characteristic, ScanFilter, WriteType};
use btleplug::platform::{Adapter, Peripheral, PeripheralId};
use ftms::gatt::{GattPeripheral, NotificationStream};
use tokio::sync::Mutex;
use tokio::time::{self, Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

/// How long a connect waits for a forgotten device to be found again. The link supervisor
/// gives a whole connect 10 s, so this leaves time to connect once it's found.
const FIND_WAIT: Duration = Duration::from_secs(5);
/// How often a connect looks for the device while it waits.
const FIND_POLL: Duration = Duration::from_millis(250);
/// How often `rescan` checks for missing devices.
const RESCAN_CHECK: Duration = Duration::from_secs(1);
/// While a device is missing, `rescan` starts the scan again this often, in case something
/// else stopped it (the end of the rider's own scan stops the adapter's scan).
const RESCAN_RESTART: Duration = Duration::from_secs(10);

/// The id of a source's devices.
pub type IdOf<S> = <<S as PeripheralSource>::Peripheral as GattPeripheral>::Id;

/// The ids of the connected devices, which `rescan` looks for while they're missing.
pub type FollowedIds<Id> = Arc<StdMutex<Vec<Id>>>;

/// Where the current handle for a device comes from, and the scan that finds it again:
/// btleplug's adapter in the app, a fake in tests.
#[async_trait]
pub trait PeripheralSource: Clone + Send + Sync + fmt::Debug + 'static {
    type Peripheral: GattPeripheral;

    /// The adapter's handle for the device now. None once the OS forgot it, until a scan
    /// finds it again.
    async fn find(&self, id: &IdOf<Self>) -> Option<Self::Peripheral>;
    async fn start_scan(&self) -> Result<(), String>;
    async fn stop_scan(&self) -> Result<(), String>;
}

#[async_trait]
impl PeripheralSource for Adapter {
    type Peripheral = Peripheral;

    async fn find(&self, id: &PeripheralId) -> Option<Peripheral> {
        Central::peripheral(self, id).await.ok()
    }

    async fn start_scan(&self) -> Result<(), String> {
        // No filter, like the rider's scan (see `SensorManager::begin_discovery`).
        Central::start_scan(self, ScanFilter::default())
            .await
            .map_err(|e| e.to_string())
    }

    async fn stop_scan(&self) -> Result<(), String> {
        Central::stop_scan(self).await.map_err(|e| e.to_string())
    }
}

/// A device reached by its id: every call goes to the handle the source has for it now.
/// While the OS has forgotten it, it counts as disconnected, a disconnect has nothing to do,
/// a connect waits up to `FIND_WAIT` for a scan to find it, and other calls fail as not
/// connected, without touching the dead handle.
#[derive(Debug, Clone)]
pub struct FollowedPeripheral<S: PeripheralSource> {
    source: S,
    id: IdOf<S>,
}

impl<S: PeripheralSource> FollowedPeripheral<S> {
    pub fn new(source: S, id: IdOf<S>) -> Self {
        Self { source, id }
    }

    async fn handle(&self) -> Option<S::Peripheral> {
        self.source.find(&self.id).await
    }

    async fn linked_handle(&self) -> btleplug::Result<S::Peripheral> {
        self.handle().await.ok_or(btleplug::Error::NotConnected)
    }

    async fn wait_for_handle(&self) -> Option<S::Peripheral> {
        let deadline = Instant::now() + FIND_WAIT;
        loop {
            if let Some(handle) = self.handle().await {
                return Some(handle);
            }
            if Instant::now() >= deadline {
                return None;
            }
            time::sleep(FIND_POLL).await;
        }
    }
}

#[async_trait]
impl<S: PeripheralSource> GattPeripheral for FollowedPeripheral<S> {
    type Id = IdOf<S>;

    fn id(&self) -> IdOf<S> {
        self.id.clone()
    }

    async fn is_connected(&self) -> btleplug::Result<bool> {
        match self.handle().await {
            Some(handle) => handle.is_connected().await,
            None => Ok(false),
        }
    }

    async fn connect(&self) -> btleplug::Result<()> {
        let Some(handle) = self.wait_for_handle().await else {
            tracing::info!("{} has not been found again yet", self.id);
            return Err(btleplug::Error::DeviceNotFound);
        };
        handle.connect().await
    }

    async fn disconnect(&self) -> btleplug::Result<()> {
        match self.handle().await {
            Some(handle) => handle.disconnect().await,
            None => Ok(()),
        }
    }

    async fn subscribe(&self, characteristic: &Characteristic) -> btleplug::Result<()> {
        self.linked_handle().await?.subscribe(characteristic).await
    }

    async fn read(&self, characteristic: &Characteristic) -> btleplug::Result<Vec<u8>> {
        self.linked_handle().await?.read(characteristic).await
    }

    async fn write(
        &self,
        characteristic: &Characteristic,
        data: &[u8],
        write_type: WriteType,
    ) -> btleplug::Result<()> {
        self.linked_handle()
            .await?
            .write(characteristic, data, write_type)
            .await
    }

    async fn notifications(&self) -> btleplug::Result<NotificationStream> {
        self.linked_handle().await?.notifications().await
    }
}

/// Scans while a followed device is missing from the source, so it's found again when it
/// comes back, and stops the scan once none is missing, unless the rider is scanning
/// (`rider_scanning`). Ends with `token`, stopping a scan it started.
pub async fn rescan<S: PeripheralSource>(
    source: S,
    followed: FollowedIds<IdOf<S>>,
    rider_scanning: Arc<Mutex<bool>>,
    token: CancellationToken,
) {
    let mut check = time::interval(RESCAN_CHECK);
    check.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // When this last started the scan, while it wants one.
    let mut scanning_since: Option<Instant> = None;

    loop {
        tokio::select! {
            _ = token.cancelled() => break,
            _ = check.tick() => {}
        }
        let ids = followed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let mut missing = None;
        for id in ids {
            if source.find(&id).await.is_none() {
                missing = Some(id);
                break;
            }
        }

        match (missing, scanning_since) {
            (Some(id), None) => {
                tracing::info!("{id} was lost; scanning until it's found again");
                start_scan(&source).await;
                scanning_since = Some(Instant::now());
            }
            (Some(_), Some(since)) if since.elapsed() >= RESCAN_RESTART => {
                start_scan(&source).await;
                scanning_since = Some(Instant::now());
            }
            (None, Some(_)) => {
                tracing::info!("Every connected device was found; stopping the scan");
                stop_scan_unless_rider_scans(&source, &rider_scanning).await;
                scanning_since = None;
            }
            _ => {}
        }
    }
    if scanning_since.is_some() {
        stop_scan_unless_rider_scans(&source, &rider_scanning).await;
    }
}

async fn start_scan<S: PeripheralSource>(source: &S) {
    if let Err(e) = source.start_scan().await {
        tracing::warn!("Could not start scanning for a lost device: {e}");
    }
}

async fn stop_scan_unless_rider_scans<S: PeripheralSource>(
    source: &S,
    rider_scanning: &Mutex<bool>,
) {
    if *rider_scanning.lock().await {
        return;
    }
    if let Err(e) = source.stop_scan().await {
        tracing::warn!("Could not stop scanning: {e}");
    }
}

#[cfg(test)]
#[path = "follow_testing.rs"]
pub(crate) mod testing;

#[cfg(test)]
#[path = "follow_tests.rs"]
mod tests;
