//! API keys and tokens, kept in the OS keychain: the macOS Keychain or the Windows
//! Credential Manager, through the keyring project's native stores. Never in the data
//! folder, `settings.toml`, environment variables or the log. Linux, which is for CI only,
//! has no store, and there is no in-memory fallback that would forget a key.
//!
//! A [`Secret`] never prints its value: its `Debug` is redacted and it has no `Display`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, OnceLock};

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
    pub const ALL: [SecretName; 4] = [
        SecretName::ClaudeApiKey,
        SecretName::IntervalsApiKey,
        SecretName::StravaClientSecret,
        SecretName::StravaConnection,
    ];

    /// The secret's name in the saved secrets, and the keychain account earlier versions
    /// saved it under on its own.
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

/// The OS keychain, as plain text items under [`SERVICE`].
pub struct Keychain {
    store: Arc<CredentialStore>,
}

impl Keychain {
    /// The keychain the whole app shares: every secret in one item, read once per launch.
    ///
    /// macOS asks the rider before an app reads a keychain item it hasn't been allowed,
    /// item by item, and a rebuilt app counts as a new one. One item read once keeps that
    /// to at most one question per launch, and the AI and uploads share it so they don't
    /// ask twice.
    pub fn shared() -> Result<Arc<dyn SecretStore>, SecretError> {
        static SHARED: OnceLock<Result<Arc<Vault<Keychain>>, SecretError>> = OnceLock::new();
        SHARED
            .get_or_init(|| Keychain::open().map(|keychain| Arc::new(Vault::new(keychain))))
            .clone()
            .map(|vault| vault as Arc<dyn SecretStore>)
    }

    /// The macOS Keychain or the Windows Credential Manager. Unavailable elsewhere.
    fn open() -> Result<Self, SecretError> {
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

    fn entry(&self, account: &str) -> Result<Entry, SecretError> {
        Entry::new_in_store(&self.store, SERVICE, account).map_err(refused)
    }
}

/// Text items by account name: the keychain, or a fake in tests.
pub trait Items: Send + Sync {
    fn read(&self, account: &str) -> Result<Option<String>, SecretError>;
    fn write(&self, account: &str, value: &str) -> Result<(), SecretError>;
    /// Removing an item that isn't there is not an error.
    fn delete(&self, account: &str) -> Result<(), SecretError>;
}

impl Items for Keychain {
    fn read(&self, account: &str) -> Result<Option<String>, SecretError> {
        match self.entry(account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(e) => Err(refused(e)),
        }
    }

    fn write(&self, account: &str, value: &str) -> Result<(), SecretError> {
        self.entry(account)?.set_password(value).map_err(refused)
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        match self.entry(account)?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(e) => Err(refused(e)),
        }
    }
}

/// The keychain account that holds every secret, as a JSON object from each secret's
/// [`SecretName::account`] to its value.
const VAULT_ACCOUNT: &str = "secrets";

/// Every secret in one keychain item, read on first use and kept for the rest of the
/// launch. Saving and removing write the item first and change the copy only once the
/// keychain took it, so nothing is kept that the keychain doesn't have. Secrets saved one
/// item each, as earlier versions did, move into it the first time it's read.
pub struct Vault<I: Items> {
    items: I,
    /// None until read. A failed read isn't kept: the next use asks the keychain again.
    loaded: Mutex<Option<HashMap<String, String>>>,
}

impl<I: Items> Vault<I> {
    pub fn new(items: I) -> Self {
        Self {
            items,
            loaded: Mutex::new(None),
        }
    }

    /// The secrets, read from the keychain the first time. The lock is held while
    /// reading, so two callers at once wait for one read instead of asking twice.
    fn with_loaded<T>(
        &self,
        f: impl FnOnce(&mut HashMap<String, String>) -> Result<T, SecretError>,
    ) -> Result<T, SecretError> {
        let mut loaded = self.loaded.lock().unwrap_or_else(|e| e.into_inner());
        if loaded.is_none() {
            *loaded = Some(self.read_all()?);
        }
        f(loaded.as_mut().expect("just loaded"))
    }

    fn read_all(&self) -> Result<HashMap<String, String>, SecretError> {
        if let Some(text) = self.items.read(VAULT_ACCOUNT)? {
            // serde_json's errors can quote the text, so its own message isn't used.
            return serde_json::from_str(&text).map_err(|_| {
                SecretError::Keychain(
                    "the saved secrets are malformed; remove the \"Indoor Ride\" item \"secrets\" \
                     in Keychain Access and save the keys again"
                        .into(),
                )
            });
        }
        let mut found = HashMap::new();
        for name in SecretName::ALL {
            if let Some(value) = self.items.read(name.account())? {
                found.insert(name.account().to_string(), value);
            }
        }
        if !found.is_empty() {
            self.save_all(&found)?;
            for name in SecretName::ALL {
                if let Err(e) = self.items.delete(name.account()) {
                    tracing::warn!(
                        "Couldn't remove the old keychain item {}: {e}",
                        name.account()
                    );
                }
            }
            tracing::info!("Moved {} secrets into one keychain item", found.len());
        }
        Ok(found)
    }

    fn save_all(&self, all: &HashMap<String, String>) -> Result<(), SecretError> {
        if all.is_empty() {
            return self.items.delete(VAULT_ACCOUNT);
        }
        let text = serde_json::to_string(all)
            .map_err(|_| SecretError::Keychain("the secrets couldn't be written out".into()))?;
        self.items.write(VAULT_ACCOUNT, &text)
    }
}

impl<I: Items> SecretStore for Vault<I> {
    fn get(&self, name: SecretName) -> Result<Option<Secret>, SecretError> {
        self.with_loaded(|all| Ok(all.get(name.account()).cloned().map(Secret)))
    }

    fn set(&self, name: SecretName, secret: &Secret) -> Result<(), SecretError> {
        self.with_loaded(|all| {
            let mut changed = all.clone();
            changed.insert(name.account().to_string(), secret.expose().to_string());
            self.save_all(&changed)?;
            *all = changed;
            Ok(())
        })
    }

    fn remove(&self, name: SecretName) -> Result<(), SecretError> {
        self.with_loaded(|all| {
            if !all.contains_key(name.account()) {
                return Ok(());
            }
            let mut changed = all.clone();
            changed.remove(name.account());
            self.save_all(&changed)?;
            *all = changed;
            Ok(())
        })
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
        other => SecretError::Keychain(format!("{other}. {TRY_AGAIN}")),
    }
}

/// What the rider can do when the OS keychain says no.
#[cfg(target_os = "macos")]
const TRY_AGAIN: &str = "If macOS asked for a password, try again: enter your Mac login password \
     and click Always Allow. If it still refuses, open Keychain Access and check that the login \
     keychain is unlocked";
#[cfg(not(target_os = "macos"))]
const TRY_AGAIN: &str = "Try again; if it still refuses, check the \"Indoor Ride\" entries in \
     Credential Manager";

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
            SecretError::Keychain(format!(
                "Couldn't access platform storage: locked. {TRY_AGAIN}"
            ))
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
        let names = SecretName::ALL;
        let mut accounts: Vec<_> = names.iter().map(|n| n.account()).collect();
        accounts.sort_unstable();
        accounts.dedup();
        assert_eq!(accounts.len(), names.len());
        // Renaming one would lose the rider's saved secret.
        assert_eq!(SecretName::ClaudeApiKey.account(), "claude-api-key");
    }

    /// Keychain items in memory, counting reads and able to refuse writes.
    #[derive(Default)]
    struct FakeItems {
        items: Mutex<HashMap<String, String>>,
        reads: Mutex<Vec<String>>,
        refuse_writes: Mutex<bool>,
    }

    impl FakeItems {
        fn with(items: &[(&str, &str)]) -> Self {
            let fake = Self::default();
            for (account, value) in items {
                fake.items
                    .lock()
                    .unwrap()
                    .insert(account.to_string(), value.to_string());
            }
            fake
        }

        fn item(&self, account: &str) -> Option<String> {
            self.items.lock().unwrap().get(account).cloned()
        }

        fn reads(&self) -> usize {
            self.reads.lock().unwrap().len()
        }
    }

    impl Items for FakeItems {
        fn read(&self, account: &str) -> Result<Option<String>, SecretError> {
            self.reads.lock().unwrap().push(account.to_string());
            Ok(self.item(account))
        }

        fn write(&self, account: &str, value: &str) -> Result<(), SecretError> {
            if *self.refuse_writes.lock().unwrap() {
                return Err(SecretError::Keychain("denied".into()));
            }
            self.items
                .lock()
                .unwrap()
                .insert(account.to_string(), value.to_string());
            Ok(())
        }

        fn delete(&self, account: &str) -> Result<(), SecretError> {
            self.items.lock().unwrap().remove(account);
            Ok(())
        }
    }

    #[test]
    fn the_vault_reads_the_keychain_once_per_launch() {
        let vault = Vault::new(FakeItems::with(&[(
            VAULT_ACCOUNT,
            r#"{"intervals-api-key":"abc"}"#,
        )]));
        for _ in 0..5 {
            assert_eq!(
                vault.get(SecretName::IntervalsApiKey).unwrap(),
                Some(Secret::new("abc"))
            );
            assert_eq!(vault.get(SecretName::ClaudeApiKey).unwrap(), None);
        }
        assert_eq!(vault.items.reads(), 1);
    }

    #[test]
    fn the_vault_saves_and_removes_in_one_item() {
        let vault = Vault::new(FakeItems::default());
        assert_eq!(vault.get(SecretName::ClaudeApiKey).unwrap(), None);
        // Nothing saved yet: the vault and the four old items were looked for.
        assert_eq!(vault.items.reads(), 5);
        vault
            .set(SecretName::ClaudeApiKey, &Secret::new("sk"))
            .unwrap();
        vault
            .set(SecretName::StravaConnection, &Secret::new("{}"))
            .unwrap();
        let saved: HashMap<String, String> =
            serde_json::from_str(&vault.items.item(VAULT_ACCOUNT).unwrap()).unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved["claude-api-key"], "sk");

        // A new launch reads what was saved.
        let next = Vault::new(FakeItems::with(&[(
            VAULT_ACCOUNT,
            &vault.items.item(VAULT_ACCOUNT).unwrap(),
        )]));
        assert_eq!(
            next.get(SecretName::ClaudeApiKey).unwrap(),
            Some(Secret::new("sk"))
        );

        vault.remove(SecretName::ClaudeApiKey).unwrap();
        vault.remove(SecretName::ClaudeApiKey).unwrap();
        vault.remove(SecretName::StravaConnection).unwrap();
        assert_eq!(
            vault.items.item(VAULT_ACCOUNT),
            None,
            "no empty item is left"
        );
        assert_eq!(vault.items.reads(), 5, "nothing is read again");
    }

    #[test]
    fn a_save_the_keychain_refuses_is_not_kept() {
        let vault = Vault::new(FakeItems::default());
        *vault.items.refuse_writes.lock().unwrap() = true;
        assert!(vault
            .set(SecretName::ClaudeApiKey, &Secret::new("sk"))
            .is_err());
        assert_eq!(vault.get(SecretName::ClaudeApiKey).unwrap(), None);
    }

    #[test]
    fn secrets_saved_one_item_each_move_into_the_vault() {
        let vault = Vault::new(FakeItems::with(&[
            ("intervals-api-key", "abc"),
            ("strava-connection", "{\"a\":1}"),
        ]));
        assert_eq!(
            vault.get(SecretName::IntervalsApiKey).unwrap(),
            Some(Secret::new("abc"))
        );
        assert_eq!(
            vault.get(SecretName::StravaConnection).unwrap(),
            Some(Secret::new("{\"a\":1}"))
        );
        assert_eq!(vault.items.item("intervals-api-key"), None);
        assert_eq!(vault.items.item("strava-connection"), None);
        let saved: HashMap<String, String> =
            serde_json::from_str(&vault.items.item(VAULT_ACCOUNT).unwrap()).unwrap();
        assert_eq!(saved["intervals-api-key"], "abc");
    }

    #[test]
    fn a_malformed_vault_says_so_without_its_text() {
        let vault = Vault::new(FakeItems::with(&[(VAULT_ACCOUNT, "\"sk-ant-secret\"")]));
        let error = vault.get(SecretName::ClaudeApiKey).unwrap_err();
        assert!(!format!("{error:?} {error}").contains("sk-ant"), "{error}");
        // A failed read isn't kept: the next use asks again.
        let _ = vault.get(SecretName::ClaudeApiKey);
        assert_eq!(vault.items.reads(), 2);
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    #[test]
    fn linux_has_no_keychain_and_no_fallback() {
        assert_eq!(Keychain::open().err(), Some(SecretError::Unavailable));
        assert_eq!(Keychain::shared().err(), Some(SecretError::Unavailable));
    }
}
