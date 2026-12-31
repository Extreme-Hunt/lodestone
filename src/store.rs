#[cfg(test)]
use std::{collections::HashMap, sync::Mutex};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::secret::Secret;

#[derive(Debug, Error)]
pub enum StoreError {
    /// The system's own error code, never its message text.
    #[error("the system's secure storage refused the request (code {0})")]
    Refused(i64),
    /// Nothing is wrong with the login, but the store can't be used right
    /// now. The text tells the user what to do.
    #[error("{0}")]
    Unavailable(&'static str),
    #[error("the stored account data could not be read; it may be corrupted")]
    Corrupt,
    #[error("the account data could not be prepared for storage")]
    Encode,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct AccountSecrets {
    pub refresh_token: Option<Secret>,
    pub session_id: Secret,
}

impl std::fmt::Debug for AccountSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccountSecrets(<redacted>)")
    }
}

pub trait SecretStore: Send + Sync {
    /// Whether a login could be saved right now, asked before the user goes
    /// through a sign-in.
    fn check(&self) -> Result<(), StoreError> {
        Ok(())
    }
    /// `None` also for one that is damaged: signing in again is the only fix,
    /// and that is what a missing login asks for.
    fn load(&self, sub: &str) -> Result<Option<AccountSecrets>, StoreError>;
    fn save(&self, sub: &str, s: &AccountSecrets) -> Result<(), StoreError>;
    fn delete(&self, sub: &str) -> Result<(), StoreError>;
}

#[cfg(test)]
#[derive(Default)]
pub struct MemoryStore {
    items: Mutex<HashMap<String, AccountSecrets>>,
}

#[cfg(test)]
impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[cfg(test)]
impl SecretStore for MemoryStore {
    fn load(&self, sub: &str) -> Result<Option<AccountSecrets>, StoreError> {
        Ok(self.items.lock().unwrap().get(sub).cloned())
    }

    fn save(&self, sub: &str, s: &AccountSecrets) -> Result<(), StoreError> {
        self.items.lock().unwrap().insert(sub.to_owned(), s.clone());
        Ok(())
    }

    fn delete(&self, sub: &str) -> Result<(), StoreError> {
        self.items.lock().unwrap().remove(sub);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> AccountSecrets {
        AccountSecrets {
            refresh_token: Some(Secret::new("refresh-xyz")),
            session_id: Secret::new("session-abc"),
        }
    }

    #[test]
    fn memory_store_roundtrip_and_delete() {
        let store = MemoryStore::new();
        assert_eq!(store.load("sub1").unwrap(), None);
        store.save("sub1", &sample()).unwrap();
        assert_eq!(store.load("sub1").unwrap(), Some(sample()));
        store.delete("sub1").unwrap();
        assert_eq!(store.load("sub1").unwrap(), None);
        store.delete("sub1").unwrap();
    }

    #[test]
    fn account_secrets_debug_is_redacted() {
        assert!(!format!("{:?}", sample()).contains("session-abc"));
    }
}
