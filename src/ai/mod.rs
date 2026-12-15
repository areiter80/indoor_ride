//! The optional AI features, behind the AI on/off setting: writing a workout from a
//! request, and a short debrief after a workout ride. The app creates [`Ai`] only while
//! the setting is on, so with it off no request to Anthropic can be made.
//!
//! Claude's answers are text for the rider or workout shorthand for the builder's editor;
//! nothing here writes a file.

pub mod api;
pub mod client;
pub mod debrief;
pub mod writer;

use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::sync::oneshot;

use crate::secrets::{Keychain, NoKeychain, Secret, SecretName, SecretStore};
use crate::storage::settings::AiSettings;
use api::AiError;
use client::{Claude, Https, Transport};
use writer::{WorkoutAsk, WrittenWorkout};

/// The AI features, while they're on.
pub struct Ai {
    claude: Arc<Claude>,
    secrets: Arc<dyn SecretStore>,
    runtime: Handle,
}

impl Ai {
    /// Start the AI features: the OS keychain for the key, and HTTPS to Claude. Requests
    /// run on `runtime`.
    pub fn start(settings: &AiSettings, runtime: Handle) -> Result<Self, String> {
        let secrets: Arc<dyn SecretStore> = match Keychain::open() {
            Ok(keychain) => Arc::new(keychain),
            Err(e) => {
                tracing::warn!("No keychain for the Claude API key: {e}");
                Arc::new(NoKeychain(e))
            }
        };
        let transport = Arc::new(Https::new()?);
        Ok(Self::with_parts(
            transport,
            secrets,
            &settings.model,
            runtime,
        ))
    }

    /// The AI features over a given transport and key store (tests use fakes).
    pub fn with_parts(
        transport: Arc<dyn Transport>,
        secrets: Arc<dyn SecretStore>,
        model: &str,
        runtime: Handle,
    ) -> Self {
        Self {
            claude: Arc::new(Claude::new(transport, Arc::clone(&secrets), model)),
            secrets,
            runtime,
        }
    }

    pub fn model(&self) -> &str {
        self.claude.model()
    }

    /// Ask Claude to write a workout.
    pub fn write_workout(&self, ask: WorkoutAsk) -> Job<WrittenWorkout> {
        let claude = Arc::clone(&self.claude);
        self.spawn(async move { writer::write_workout(&claude, &ask).await })
    }

    /// Ask Claude for the debrief of a ride written out by `debrief::ride_report`.
    pub fn debrief(&self, report: String) -> Job<String> {
        let claude = Arc::clone(&self.claude);
        self.spawn(async move { debrief::debrief(&claude, &report).await })
    }

    /// Whether a Claude API key is saved.
    pub fn key_saved(&self) -> Job<bool> {
        let secrets = Arc::clone(&self.secrets);
        self.spawn_blocking(move || {
            secrets
                .get(SecretName::ClaudeApiKey)
                .map(|key| key.is_some())
        })
    }

    /// Save the Claude API key in the keychain.
    pub fn save_key(&self, key: Secret) -> Job<()> {
        let secrets = Arc::clone(&self.secrets);
        self.spawn_blocking(move || secrets.set(SecretName::ClaudeApiKey, &key))
    }

    /// Remove the Claude API key from the keychain.
    pub fn remove_key(&self) -> Job<()> {
        let secrets = Arc::clone(&self.secrets);
        self.spawn_blocking(move || secrets.remove(SecretName::ClaudeApiKey))
    }

    fn spawn<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, AiError>> + Send + 'static,
    ) -> Job<T> {
        let (sender, receiver) = oneshot::channel();
        self.runtime.spawn(async move {
            // The screen that asked may have gone; then the answer isn't needed.
            let _ = sender.send(work.await);
        });
        Job { receiver }
    }

    /// Keychain calls block, and macOS may ask the user first: kept off the UI thread.
    fn spawn_blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, crate::secrets::SecretError> + Send + 'static,
    ) -> Job<T> {
        let (sender, receiver) = oneshot::channel();
        self.runtime.spawn_blocking(move || {
            let _ = sender.send(work().map_err(AiError::Keychain));
        });
        Job { receiver }
    }
}

/// A request in progress. The screen that started it checks it each frame.
#[derive(Debug)]
pub struct Job<T> {
    receiver: oneshot::Receiver<Result<T, AiError>>,
}

impl<T> Job<T> {
    /// The result once it's in, or None while it runs.
    pub fn take(&mut self) -> Option<Result<T, AiError>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(oneshot::error::TryRecvError::Empty) => None,
            Err(oneshot::error::TryRecvError::Closed) => Some(Err(AiError::Unreadable(
                "the request stopped before it finished".to_string(),
            ))),
        }
    }

    /// A job that's already done, for tests.
    #[cfg(test)]
    pub fn done(result: Result<T, AiError>) -> Self {
        let (sender, receiver) = oneshot::channel();
        let _ = sender.send(result);
        Self { receiver }
    }
}

/// The pasted key, checked: a Claude API key starts with `sk-ant-` and has no spaces.
pub fn check_key(pasted: &str) -> Result<Secret, String> {
    let key = pasted.trim();
    if key.is_empty() {
        return Err("Paste the key first.".to_string());
    }
    if !key.starts_with("sk-ant-") || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(
            "That isn't a Claude API key: they start with sk-ant- and have no spaces.".to_string(),
        );
    }
    Ok(Secret::new(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::client::fake::{text, FakeTransport};
    use crate::secrets::{MemorySecrets, SecretError};

    fn ai(secrets: Arc<MemorySecrets>, transport: Arc<FakeTransport>) -> Ai {
        Ai::with_parts(transport, secrets, "claude-haiku-5-5", Handle::current())
    }

    async fn wait<T>(mut job: Job<T>) -> Result<T, AiError> {
        loop {
            if let Some(result) = job.take() {
                return result;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    #[tokio::test]
    async fn the_key_is_saved_checked_and_removed_through_the_store() {
        let secrets = Arc::new(MemorySecrets::default());
        let ai = ai(secrets.clone(), FakeTransport::answering(vec![]));
        assert_eq!(wait(ai.key_saved()).await, Ok(false));
        wait(ai.save_key(Secret::new("sk-ant-abc"))).await.unwrap();
        assert_eq!(wait(ai.key_saved()).await, Ok(true));
        assert_eq!(
            secrets.get(SecretName::ClaudeApiKey).unwrap(),
            Some(Secret::new("sk-ant-abc"))
        );
        wait(ai.remove_key()).await.unwrap();
        assert_eq!(wait(ai.key_saved()).await, Ok(false));

        *secrets.fail.lock().unwrap() = Some(SecretError::Unavailable);
        assert_eq!(
            wait(ai.key_saved()).await,
            Err(AiError::Keychain(SecretError::Unavailable))
        );
    }

    #[tokio::test]
    async fn a_debrief_job_brings_back_the_text() {
        let secrets = Arc::new(MemorySecrets::with(SecretName::ClaudeApiKey, "sk-ant-k"));
        let ai = ai(secrets, FakeTransport::answering(vec![text("Good work.")]));
        assert_eq!(
            wait(ai.debrief("ride".to_string())).await,
            Ok("Good work.".to_string())
        );
    }

    #[test]
    fn a_pasted_key_is_trimmed_and_checked() {
        assert_eq!(
            check_key("  sk-ant-api03-abc_DEF-123\n"),
            Ok(Secret::new("sk-ant-api03-abc_DEF-123"))
        );
        assert!(check_key("").is_err());
        assert!(check_key("sk-ant- abc").is_err());
        assert!(check_key("ghp_notaclaudekey").is_err());
    }
}
