//! Uploading rides to intervals.icu and Strava, and reading today's planned workout from
//! intervals.icu. Each service has its own switch in settings; while a switch is off, the
//! app sends nothing to that service. Keys and tokens are read from the OS keychain only
//! when a request needs them.

pub mod error;
pub mod http;
pub mod intervals;
pub mod oauth;
pub mod queue;
pub mod service;
pub mod strava;

use std::sync::Arc;

use chrono::NaiveDate;
use tokio::sync::oneshot;

use crate::secrets::{Secret, SecretName, SecretStore};
pub use error::{Retry, Service, SyncError};

/// A ride to upload.
#[derive(Debug, Clone, PartialEq)]
pub struct RideUpload {
    /// The activity's name: the ride's title.
    pub name: String,
    /// Stable for the ride, from its start time.
    pub external_id: String,
    pub file_name: String,
    pub fit: Vec<u8>,
    /// The intervals.icu planned workout this ride was, if it came from there.
    pub paired_event_id: Option<i64>,
    /// The day the ride started, on this computer's clock.
    pub local_date: NaiveDate,
}

/// A secret from the keychain, read off the async threads (the keychain can block, e.g.
/// while macOS asks the rider to allow access).
pub(crate) async fn read_secret(
    secrets: &Arc<dyn SecretStore>,
    name: SecretName,
) -> Result<Option<Secret>, SyncError> {
    let secrets = Arc::clone(secrets);
    tokio::task::spawn_blocking(move || secrets.get(name))
        .await
        .map_err(|_| SyncError::Stopped)?
        .map_err(SyncError::Keychain)
}

/// Save a secret in the keychain, off the async threads.
pub(crate) async fn write_secret(
    secrets: &Arc<dyn SecretStore>,
    name: SecretName,
    secret: Option<Secret>,
) -> Result<(), SyncError> {
    let secrets = Arc::clone(secrets);
    tokio::task::spawn_blocking(move || match secret {
        Some(secret) => secrets.set(name, &secret),
        None => secrets.remove(name),
    })
    .await
    .map_err(|_| SyncError::Stopped)?
    .map_err(SyncError::Keychain)
}

/// A request running in the background, for a screen to poll each frame.
#[derive(Debug)]
pub struct Job<T> {
    receiver: oneshot::Receiver<Result<T, SyncError>>,
}

impl<T> Job<T> {
    /// A job and the sender that finishes it.
    pub fn channel() -> (oneshot::Sender<Result<T, SyncError>>, Self) {
        let (sender, receiver) = oneshot::channel();
        (sender, Self { receiver })
    }

    /// The result, once it's in.
    pub fn take(&mut self) -> Option<Result<T, SyncError>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(oneshot::error::TryRecvError::Empty) => None,
            Err(oneshot::error::TryRecvError::Closed) => Some(Err(SyncError::Stopped)),
        }
    }

    /// A job that has already finished, for screen tests.
    pub fn done(result: Result<T, SyncError>) -> Self {
        let (sender, job) = Self::channel();
        let _ = sender.send(result);
        job
    }
}
