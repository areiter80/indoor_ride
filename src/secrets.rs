//! API keys and tokens, kept in the OS keychain: the macOS Keychain or the Windows
//! Credential Manager, through the keyring project's native stores. Never in the data
//! folder, `settings.toml`, environment variables or the log. Linux, which is for CI only,
//! has no store, and there is no in-memory fallback that would forget a key.
//!
//! A [`Secret`] never prints its value: its `Debug` is redacted and it has no `Display`.

use std::fmt;
use std::sync::Arc;

use keyring_core::api::CredentialStore;
use keyring_core::{Entry, Error as KeyringError};
use thiserror::Error;

/// The keychain item's service name; each secret is an account under it.
const SERVICE: &str = "Indoor Ride";

/// The secrets the app keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SecretName {
    /// The rider's own Claude API key, for the AI features.
    ClaudeApiKey,
    /// The rider's intervals.icu API key, for uploads and the planned workout.
    IntervalsApiKey,
    /// The client secret of the rider's own Strava API application.
    StravaClientSecret,
    /// The Strava connection: its access and refresh tokens, as JSON.
    StravaConnection,
}

impl SecretName {
    /// The keychain account the secret is saved under.
    pub fn account(self) -> &'static str {
        match self {
            SecretName::ClaudeApiKey => "claude-api-key",
            SecretName::IntervalsApiKey => "intervals-api-key",
            SecretName::StravaClientSecret => "strava-client-secret",
            SecretName::StravaConnection => "strava-connection",
        }
    }
}

/// A key or token. Its value is only read through [`Secret::expose`].
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value, to send where it belongs. Never log or show it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(redacted)")
    }
}

/// Why the keychain couldn't be used. The messages never hold a secret.
#[derive(Debug, Clone, Error, PartialEq)]
pub enum SecretError {
    #[error("this computer has no keychain the app can use")]
    Unavailable,
    #[error("the keychain refused: {0}")]
    Keychain(String),
}

/// Where secrets are saved: the OS keychain, or a fake in tests.
pub trait SecretStore: Send + Sync {
    /// The secret, or None if none is saved.
    fn get(&self, name: SecretName) -> Result<Option<Secret>, SecretError>;
    /// Save the secret, replacing any saved before.
    fn set(&self, name: SecretName, secret: &Secret) -> Result<(), SecretError>;
    /// Remove the secret. Removing one that isn't saved is not an error.
    fn remove(&self, name: SecretName) -> Result<(), SecretError>;
}

/// The OS keychain.
pub struct Keychain {
    store: Arc<CredentialStore>,
}

impl Keychain {
    /// The macOS Keychain or the Windows Credential Manager. Unavailable elsewhere.
    pub fn open() -> Result<Self, SecretError> {
        #[cfg(target_os = "macos")]
        {
            let store = apple_native_keyring_store::keychain::Store::new().map_err(refused)?;
            Ok(Self { store })
        }
        #[cfg(windows)]
        {
            let store = windows_native_keyring_store::Store::new().map_err(refused)?;
            Ok(Self { store })
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        {
            Err(SecretError::Unavailable)
        }
    }

    fn entry(&self, name: SecretName) -> Result<Entry, SecretError> {
        Entry::new_in_store(&self.store, SERVICE, name.account()).map_err(refused)
    }
}

impl SecretStore for Keychain {
    fn get(&self, name: SecretName) -> Result<Option<Secret>, SecretError> {
        match self.entry(name)?.get_password() {
            Ok(value) => Ok(Some(Secret(value))),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(e) => Err(refused(e)),
        }
    }

    fn set(&self, name: SecretName, secret: &Secret) -> Result<(), SecretError> {
        self.entry(name)?
            .set_password(secret.expose())
            .map_err(refused)
    }

    fn remove(&self, name: SecretName) -> Result<(), SecretError> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(e) => Err(refused(e)),
        }
    }
}

/// No keychain: every call fails with why.
pub struct NoKeychain(pub SecretError);

impl SecretStore for NoKeychain {
    fn get(&self, _: SecretName) -> Result<Option<Secret>, SecretError> {
        Err(self.0.clone())
    }

    fn set(&self, _: SecretName, _: &Secret) -> Result<(), SecretError> {
        Err(self.0.clone())
    }

    fn remove(&self, _: SecretName) -> Result<(), SecretError> {
        Err(self.0.clone())
    }
}

/// A keychain error as text. Only its `Display` is used: the `Debug` of some errors
/// (a password that isn't UTF-8) holds the secret's bytes.
fn refused(error: KeyringError) -> SecretError {
    match error {
        KeyringError::BadEncoding(_) => {
            SecretError::Keychain("the saved value isn't text; remove it and save it again".into())
        }
        KeyringError::BadDataFormat(..) => SecretError::Keychain(
            "the saved value is malformed; remove it and save it again".into(),
        ),
        other => SecretError::Keychain(other.to_string()),
    }
}

/// An in-memory store for tests.
#[cfg(test)]
#[derive(Default)]
pub struct MemorySecrets {
    saved: std::sync::Mutex<std::collections::HashMap<SecretName, Secret>>,
    /// When set, every call fails with this.
    pub fail: std::sync::Mutex<Option<SecretError>>,
}

#[cfg(test)]
impl MemorySecrets {
    pub fn with(name: SecretName, value: &str) -> Self {
        let store = Self::default();
        store.set(name, &Secret::new(value)).unwrap();
        store
    }

    fn check(&self) -> Result<(), SecretError> {
        match self.fail.lock().unwrap().clone() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
impl SecretStore for MemorySecrets {
    fn get(&self, name: SecretName) -> Result<Option<Secret>, SecretError> {
        self.check()?;
        Ok(self.saved.lock().unwrap().get(&name).cloned())
    }

    fn set(&self, name: SecretName, secret: &Secret) -> Result<(), SecretError> {
        self.check()?;
        self.saved.lock().unwrap().insert(name, secret.clone());
        Ok(())
    }

    fn remove(&self, name: SecretName) -> Result<(), SecretError> {
        self.check()?;
        self.saved.lock().unwrap().remove(&name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_never_prints_its_value() {
        let secret = Secret::new("sk-ant-api03-very-secret");
        assert_eq!(format!("{secret:?}"), "Secret(redacted)");
        assert_eq!(
            format!("{:?}", Some(secret.clone())),
            "Some(Secret(redacted))"
        );
        assert_eq!(secret.expose(), "sk-ant-api03-very-secret");
    }

    #[test]
    fn keychain_errors_never_carry_the_value() {
        let error = refused(KeyringError::BadEncoding(b"sk-ant-secret\xff".to_vec()));
        assert!(!format!("{error:?} {error}").contains("sk-ant"), "{error}");
        assert_eq!(
            refused(KeyringError::NoStorageAccess("locked".into())),
            SecretError::Keychain("Couldn't access platform storage: locked".into())
        );
    }

    #[test]
    fn the_memory_store_saves_replaces_and_removes() {
        let store = MemorySecrets::default();
        let name = SecretName::ClaudeApiKey;
        assert_eq!(store.get(name).unwrap(), None);
        store.set(name, &Secret::new("one")).unwrap();
        store.set(name, &Secret::new("two")).unwrap();
        assert_eq!(store.get(name).unwrap(), Some(Secret::new("two")));
        store.remove(name).unwrap();
        store.remove(name).unwrap();
        assert_eq!(store.get(name).unwrap(), None);
    }

    #[test]
    fn each_secret_has_its_own_keychain_account() {
        let names = [
            SecretName::ClaudeApiKey,
            SecretName::IntervalsApiKey,
            SecretName::StravaClientSecret,
            SecretName::StravaConnection,
        ];
        let mut accounts: Vec<_> = names.iter().map(|n| n.account()).collect();
        accounts.sort_unstable();
        accounts.dedup();
        assert_eq!(accounts.len(), names.len());
        // Renaming one would lose the rider's saved secret.
        assert_eq!(SecretName::ClaudeApiKey.account(), "claude-api-key");
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    #[test]
    fn linux_has_no_keychain_and_no_fallback() {
        assert_eq!(Keychain::open().err(), Some(SecretError::Unavailable));
    }
}
