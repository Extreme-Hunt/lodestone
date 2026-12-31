//! Logins in the desktop's password store (Secret Service): GNOME Keyring,
//! KDE Wallet and others. There is no fallback to a plain file.

use std::collections::HashMap;
use std::sync::LazyLock;

use secret_service::blocking::{Item, SecretService};
use secret_service::{EncryptionType, Error};
use zeroize::Zeroizing;

use super::flatpak;
use crate::auth::consts::STORE_SERVICE;
use crate::store::{AccountSecrets, SecretStore, StoreError};

/// Connects for every action: a password store that was started or unlocked
/// meanwhile then simply works.
pub struct PasswordStore;

const NO_STORE: &str = "Lodestone keeps logins in your desktop's password store, but none is running — set up GNOME Keyring or KDE Wallet and try again";
const NO_KEYRING: &str = "Your password store has no open keyring — make one, or open your KeePassXC database and share a group in its Secret Service settings, and try again";
const LOCKED: &str = "Your password store is locked — unlock it when asked, then try again";
const NO_ANSWER: &str =
    "Your password store didn't answer or couldn't save — check your free disk space and try again";

fn store_error(e: Error) -> StoreError {
    crate::log::note("asking the password store", &e);
    StoreError::Unavailable(match e {
        Error::Unavailable => NO_STORE,
        Error::NoResult => NO_KEYRING,
        Error::Locked | Error::Prompt | Error::PromptDisconnected => LOCKED,
        _ => NO_ANSWER,
    })
}

/// Secrets cross D-Bus encrypted, never as plain text. Failing here means that
/// there is no D-Bus session or nothing in it that stores passwords.
fn connect<'a>() -> Result<SecretService<'a>, StoreError> {
    SecretService::connect(EncryptionType::Dh).map_err(|e| {
        crate::log::note("connecting to the password store", &e);
        StoreError::Unavailable(NO_STORE)
    })
}

/// A Flatpak uses the same password store as a Lodestone outside it. Each has
/// logins of its own: removing or renewing one would end the other's.
fn service(flatpak: Option<String>) -> String {
    match flatpak {
        Some(id) => format!("{STORE_SERVICE}.{id}"),
        None => STORE_SERVICE.into(),
    }
}

fn attributes(sub: &str) -> HashMap<&str, &str> {
    static SERVICE: LazyLock<String> = LazyLock::new(|| service(flatpak::id()));
    HashMap::from([("service", SERVICE.as_str()), ("account", sub)])
}

/// This account's items, the ones that are already unlocked first.
fn items<'a>(service: &'a SecretService<'a>, sub: &str) -> Result<Vec<Item<'a>>, StoreError> {
    let found = service.search_items(attributes(sub)).map_err(store_error)?;
    Ok(found.unlocked.into_iter().chain(found.locked).collect())
}

/// The same, but not finding any is only an answer when the keyring that logins
/// are saved in is open: KeePassXC doesn't tell what a closed one has.
fn find<'a>(service: &'a SecretService<'a>, sub: &str) -> Result<Vec<Item<'a>>, StoreError> {
    let default = service.get_default_collection();
    if let Ok(keyring) = &default {
        keyring.unlock().map_err(store_error)?;
    }
    let found = items(service, sub)?;
    if found.is_empty() {
        default.map_err(store_error)?;
    }
    Ok(found)
}

/// Does nothing if it is unlocked; else the desktop asks for the password.
fn unlock(item: &Item<'_>) -> Result<(), StoreError> {
    item.unlock().map_err(store_error)
}

impl SecretStore for PasswordStore {
    fn check(&self) -> Result<(), StoreError> {
        let service = connect()?;
        let keyring = service.get_default_collection().map_err(store_error)?;
        keyring.unlock().map_err(store_error)?;
        // Unlocking works on a full disk too, so write as much as a login takes.
        // KDE Wallet writes later and can't tell. It stays, and the next one
        // replaces it: KeePassXC would ask the user about every removal.
        let (label, zeros) = ("Lodestone: empty, checks saving", [0; 16 * 1024]);
        keyring
            .create_item(label, attributes("check"), &zeros, true, "text/plain")
            .map_err(store_error)?;
        Ok(())
    }

    /// Something unreadable counts as missing: signing in again replaces it.
    fn load(&self, sub: &str) -> Result<Option<AccountSecrets>, StoreError> {
        let service = connect()?;
        let Some(item) = find(&service, sub)?.into_iter().next() else {
            return Ok(None);
        };
        unlock(&item)?;
        let json = Zeroizing::new(item.get_secret().map_err(store_error)?);
        Ok(serde_json::from_slice(&json).ok())
    }

    fn save(&self, sub: &str, s: &AccountSecrets) -> Result<(), StoreError> {
        let json = Zeroizing::new(serde_json::to_vec(s).map_err(|_| StoreError::Encode)?);
        let service = connect()?;
        let keyring = service.get_default_collection().map_err(store_error)?;
        keyring.unlock().map_err(store_error)?;
        let new = keyring
            .create_item(
                "Lodestone: Jagex account",
                attributes(sub),
                &json,
                true,
                "application/json",
            )
            .map_err(store_error)?;
        // An older login in another keyring must not be read instead. The new
        // one is saved, so failing here, such as on a keyring that the user
        // can't unlock any more, is no reason to refuse it.
        for old in items(&service, sub).unwrap_or_default() {
            if old != new {
                let _ = old.unlock().and_then(|()| old.delete());
            }
        }
        Ok(())
    }

    fn delete(&self, sub: &str) -> Result<(), StoreError> {
        let service = connect()?;
        for item in find(&service, sub)? {
            unlock(&item)?;
            item.delete().map_err(store_error)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secret::Secret;

    /// Another name would lose everyone's logins.
    #[test]
    fn logins_keep_their_names() {
        assert_eq!(service(None), "local.lodestone.account");
        assert_eq!(service(Some("a.b".into())), "local.lodestone.account.a.b");
    }

    #[test]
    fn every_failure_tells_what_to_do() {
        for (error, message) in [
            (Error::Unavailable, NO_STORE),
            (Error::NoResult, NO_KEYRING),
            (Error::Locked, LOCKED),
            (Error::Prompt, LOCKED),
            (Error::Crypto("detail"), NO_ANSWER),
        ] {
            assert_eq!(store_error(error).to_string(), message);
        }
    }

    /// Such as KeePassXC without an open database. Taken for a missing login,
    /// it would ask the user to sign in again, and a removed one would stay.
    #[test]
    #[ignore = "needs a running password store without a keyring"]
    fn without_a_keyring_no_login_counts_as_missing() {
        assert!(PasswordStore.load("test").is_err());
        assert!(PasswordStore.delete("test").is_err());
    }

    #[test]
    #[ignore = "needs a running, unlocked password store"]
    fn live_roundtrip() {
        let store = PasswordStore;
        let sub = "lodestone-test-account";
        let secrets = |session: &str| AccountSecrets {
            refresh_token: Some(Secret::new("refresh")),
            session_id: Secret::new(session),
        };
        store.check().unwrap();
        store.check().unwrap();
        let service = connect().unwrap();
        assert_eq!(items(&service, "check").unwrap().len(), 1);
        store.delete(sub).unwrap();
        assert_eq!(store.load(sub).unwrap(), None);
        store.save(sub, &secrets("one")).unwrap();
        store.save(sub, &secrets("two")).unwrap();
        assert_eq!(store.load(sub).unwrap(), Some(secrets("two")));
        assert_eq!(store.load("lodestone-test-other").unwrap(), None);
        store.delete(sub).unwrap();
        assert_eq!(store.load(sub).unwrap(), None);
    }
}
