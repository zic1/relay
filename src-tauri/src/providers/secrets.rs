//! API keys live in the OS credential store (Windows Credential Manager, macOS Keychain,
//! Secret Service on Linux), never in SQLite, logs or IPC responses.
//!
//! The WebView can write or remove a key; nothing returns one to it. Rust reads a key only
//! to put it in a request header for the provider it belongs to.

use crate::AppError;

/// Service name for every entry Relay creates in the credential store.
pub const SERVICE: &str = "relay";
const MAX_KEY_LEN: usize = 4096;

pub trait SecretStore: Send + Sync {
    fn set(&self, account: &str, secret: &str) -> Result<(), AppError>;
    fn get(&self, account: &str) -> Result<Option<String>, AppError>;
    /// Removing an entry that does not exist is not an error.
    fn delete(&self, account: &str) -> Result<(), AppError>;
}

/// Credential store account for a provider's API key.
pub fn provider_account(provider_id: &str) -> String {
    format!("provider/{provider_id}")
}

/// The reference shown in the UI and docs: `relay/provider/<id>`. Not a secret.
pub fn provider_secret_ref(provider_id: &str) -> String {
    format!("{SERVICE}/{}", provider_account(provider_id))
}

/// Checks a key's shape before it is stored. The error never echoes the key.
pub fn validate_key(key: &str) -> Result<String, AppError> {
    let key = key.trim();
    if key.is_empty() {
        return Err(AppError::InvalidInput("the API key is empty".into()));
    }
    if key.len() > MAX_KEY_LEN {
        return Err(AppError::InvalidInput("the API key is too long".into()));
    }
    if key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::InvalidInput(
            "the API key contains spaces or line breaks".into(),
        ));
    }
    Ok(key.to_string())
}

/// The real store, backed by the `keyring` crate.
pub struct KeyringStore;

fn store_error(err: keyring::Error) -> AppError {
    // keyring errors describe the platform failure, never the secret.
    AppError::CredentialStore(err.to_string())
}

impl SecretStore for KeyringStore {
    fn set(&self, account: &str, secret: &str) -> Result<(), AppError> {
        keyring::Entry::new(SERVICE, account)
            .and_then(|e| e.set_password(secret))
            .map_err(store_error)
    }

    fn get(&self, account: &str) -> Result<Option<String>, AppError> {
        match keyring::Entry::new(SERVICE, account).and_then(|e| e.get_password()) {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(store_error(err)),
        }
    }

    fn delete(&self, account: &str) -> Result<(), AppError> {
        match keyring::Entry::new(SERVICE, account).and_then(|e| e.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(store_error(err)),
        }
    }
}

/// In-memory store for tests.
#[cfg(test)]
#[derive(Default)]
pub struct MemoryStore(std::sync::Mutex<std::collections::HashMap<String, String>>);

#[cfg(test)]
impl SecretStore for MemoryStore {
    fn set(&self, account: &str, secret: &str) -> Result<(), AppError> {
        self.0
            .lock()
            .unwrap()
            .insert(account.to_string(), secret.to_string());
        Ok(())
    }
    fn get(&self, account: &str) -> Result<Option<String>, AppError> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn delete(&self, account: &str) -> Result<(), AppError> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_key_shape_without_echoing_it() {
        assert_eq!(validate_key("  sk-abc123  ").unwrap(), "sk-abc123");
        for bad in ["", "   ", "sk-abc 123", "sk-abc\n123"] {
            let err = validate_key(bad).unwrap_err().to_string();
            assert!(!err.contains("abc"), "{err}");
        }
        assert!(validate_key(&"x".repeat(MAX_KEY_LEN + 1)).is_err());
    }

    #[test]
    fn refs_are_stable() {
        assert_eq!(provider_account("p1"), "provider/p1");
        assert_eq!(provider_secret_ref("p1"), "relay/provider/p1");
    }

    /// Touches the real OS credential store, so it only runs when asked:
    /// `cargo test -- --ignored keyring_round_trip`
    #[test]
    #[ignore]
    fn keyring_round_trip() {
        let account = format!("test/{}", uuid::Uuid::new_v4());
        let store = KeyringStore;
        assert_eq!(store.get(&account).unwrap(), None);
        store.set(&account, "relay-keyring-test-value").unwrap();
        assert_eq!(
            store.get(&account).unwrap().as_deref(),
            Some("relay-keyring-test-value")
        );
        store.delete(&account).unwrap();
        store.delete(&account).unwrap();
        assert_eq!(store.get(&account).unwrap(), None);
    }

    #[test]
    fn memory_store_round_trip() {
        let s = MemoryStore::default();
        assert_eq!(s.get("a").unwrap(), None);
        s.set("a", "secret").unwrap();
        assert_eq!(s.get("a").unwrap().as_deref(), Some("secret"));
        s.delete("a").unwrap();
        s.delete("a").unwrap();
        assert_eq!(s.get("a").unwrap(), None);
    }
}
