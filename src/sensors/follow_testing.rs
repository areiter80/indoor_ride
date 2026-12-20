//! A fake `PeripheralSource` that forgets its device the way btleplug does on macOS.

use std::sync::{Arc, Mutex as StdMutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use ftms::gatt::GattPeripheral;
use ftms::testing::{ConnectBehaviour, FakePeripheral};

use super::PeripheralSource;

/// A scan call made on a `FakeSource`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scan {
    Start,
    Stop,
}

/// The adapter's list, holding one device's handle, or none while the OS has forgotten it.
/// Clones share their state.
#[derive(Debug, Clone, Default)]
pub(crate) struct FakeSource {
    handle: Arc<StdMutex<Option<FakePeripheral>>>,
    scans: Arc<StdMutex<Vec<Scan>>>,
}

impl FakeSource {
    pub(crate) fn with(handle: FakePeripheral) -> Self {
        let source = Self::default();
        *source.slot() = Some(handle);
        source
    }

    /// The link drops and the OS forgets the device, as macOS does: the old handle is dead
    /// (a connect on it is never answered) and there's no handle until `find_again`.
    /// Returns the dead handle.
    pub(crate) fn lose(&self) -> FakePeripheral {
        let handle = self.slot().take().expect("the device is in the list");
        handle.drop_link();
        handle.set_connect(ConnectBehaviour::Hang);
        handle
    }

    /// A scan found the device again, with a new handle.
    pub(crate) fn find_again(&self, handle: FakePeripheral) {
        *self.slot() = Some(handle);
    }

    pub(crate) fn scans(&self) -> Vec<Scan> {
        self.scans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn slot(&self) -> MutexGuard<'_, Option<FakePeripheral>> {
        self.handle.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn record(&self, scan: Scan) {
        self.scans
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(scan);
    }
}

#[async_trait]
impl PeripheralSource for FakeSource {
    type Peripheral = FakePeripheral;

    async fn find(&self, id: &&'static str) -> Option<FakePeripheral> {
        self.slot().clone().filter(|handle| handle.id() == *id)
    }

    async fn start_scan(&self) -> Result<(), String> {
        self.record(Scan::Start);
        Ok(())
    }

    async fn stop_scan(&self) -> Result<(), String> {
        self.record(Scan::Stop);
        Ok(())
    }
}
