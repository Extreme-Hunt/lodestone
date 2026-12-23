//! Secrets in the macOS login keychain.

use core_foundation::data::CFData;
use security_framework::item::{ItemAddOptions, ItemAddValue, ItemClass};
use security_framework::passwords::{delete_generic_password, get_generic_password};
use zeroize::Zeroizing;

use crate::store::{AccountSecrets, SecretStore, StoreError};

/// errSecItemNotFound
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

/// Secrets in the file-based login keychain, keyed by (service, account = sub).
///
/// `kSecAttrAccessible…WhenUnlockedThisDeviceOnly` is deliberately not used: it only
/// applies to the data-protection keychain, which requires Apple-issued entitlements
/// that a self-signed app cannot have. In the file-based keychain the protection is
/// the per-app access rule (ACL) tied to the app's stable signing identity.
pub struct KeychainStore {
    service: String,
}

impl KeychainStore {
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }
}

fn map_err(e: security_framework::base::Error) -> StoreError {
    refused(e.code())
}

fn refused(code: i32) -> StoreError {
    StoreError::Refused(code.into())
}

/// The two keychain calls `save` is built from, so their order can be tested.
trait ItemOps {
    fn delete(&self, service: &str, account: &str) -> Result<(), i32>;
    /// Adds a new item; fails (errSecDuplicateItem) if one already exists.
    fn add(&self, service: &str, account: &str, data: &[u8]) -> Result<(), i32>;
}

struct SystemItems;

impl ItemOps for SystemItems {
    fn delete(&self, service: &str, account: &str) -> Result<(), i32> {
        delete_generic_password(service, account).map_err(|e| e.code())
    }

    fn add(&self, service: &str, account: &str, data: &[u8]) -> Result<(), i32> {
        let mut options = ItemAddOptions::new(ItemAddValue::Data {
            class: ItemClass::generic_password(),
            data: CFData::from_buffer(data),
        });
        options.set_service(service).set_account_name(account);
        options.add().map_err(|e| e.code())
    }
}

/// Deletes any existing item, then adds a fresh one, so Lodestone always
/// creates the item and its access rule. Updating in place would keep the
/// rule of an item another process planted under our service and account.
/// If the delete fails for any reason other than "not found", nothing is
/// written; if something re-plants the item in between, the add fails.
fn replace_item(
    ops: &dyn ItemOps,
    service: &str,
    account: &str,
    data: &[u8],
) -> Result<(), StoreError> {
    match ops.delete(service, account) {
        Ok(()) => {}
        Err(code) if code == ERR_SEC_ITEM_NOT_FOUND => {}
        Err(code) => return Err(refused(code)),
    }
    ops.add(service, account, data).map_err(refused)
}

impl SecretStore for KeychainStore {
    fn load(&self, sub: &str) -> Result<Option<AccountSecrets>, StoreError> {
        match get_generic_password(&self.service, sub) {
            Ok(bytes) => {
                let bytes = Zeroizing::new(bytes);
                serde_json::from_slice(&bytes)
                    .map(Some)
                    .map_err(|_| StoreError::Corrupt)
            }
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    fn save(&self, sub: &str, s: &AccountSecrets) -> Result<(), StoreError> {
        let json = Zeroizing::new(serde_json::to_vec(s).map_err(|_| StoreError::Encode)?);
        replace_item(&SystemItems, &self.service, sub, &json)
    }

    fn delete(&self, sub: &str) -> Result<(), StoreError> {
        match delete_generic_password(&self.service, sub) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::*;
    use crate::secret::Secret;

    fn sample() -> AccountSecrets {
        AccountSecrets {
            refresh_token: Some(Secret::new("refresh-xyz")),
            session_id: Secret::new("session-abc"),
        }
    }

    /// A keychain double: each item remembers who created it (and so whose
    /// access rule it carries). `add` refuses duplicates like `SecItemAdd`.
    /// (service, account) -> (creator, data).
    type Items = HashMap<(String, String), (&'static str, Vec<u8>)>;

    #[derive(Default)]
    struct FakeItems {
        items: Mutex<Items>,
        calls: Mutex<Vec<&'static str>>,
        delete_fails_with: Option<i32>,
        add_fails_with: Option<i32>,
    }

    impl FakeItems {
        fn plant(&self, service: &str, account: &str) {
            self.items.lock().unwrap().insert(
                (service.into(), account.into()),
                ("attacker", b"planted".to_vec()),
            );
        }
        fn owner(&self, service: &str, account: &str) -> Option<&'static str> {
            let items = self.items.lock().unwrap();
            items.get(&(service.into(), account.into())).map(|i| i.0)
        }
    }

    impl ItemOps for FakeItems {
        fn delete(&self, service: &str, account: &str) -> Result<(), i32> {
            self.calls.lock().unwrap().push("delete");
            if let Some(code) = self.delete_fails_with {
                return Err(code);
            }
            let key = (service.to_owned(), account.to_owned());
            match self.items.lock().unwrap().remove(&key) {
                Some(_) => Ok(()),
                None => Err(ERR_SEC_ITEM_NOT_FOUND),
            }
        }
        fn add(&self, service: &str, account: &str, data: &[u8]) -> Result<(), i32> {
            self.calls.lock().unwrap().push("add");
            if let Some(code) = self.add_fails_with {
                return Err(code);
            }
            let key = (service.to_owned(), account.to_owned());
            let mut items = self.items.lock().unwrap();
            if items.contains_key(&key) {
                return Err(-25299); // errSecDuplicateItem
            }
            items.insert(key, ("lodestone", data.to_vec()));
            Ok(())
        }
    }

    #[test]
    fn replace_never_reuses_a_planted_item() {
        let ops = FakeItems::default();
        ops.plant("svc", "sub1");
        replace_item(&ops, "svc", "sub1", b"new").unwrap();
        assert_eq!(ops.owner("svc", "sub1"), Some("lodestone"));
        assert_eq!(*ops.calls.lock().unwrap(), vec!["delete", "add"]);
    }

    #[test]
    fn replace_adds_when_nothing_is_stored() {
        let ops = FakeItems::default();
        replace_item(&ops, "svc", "sub1", b"new").unwrap();
        replace_item(&ops, "svc", "sub1", b"newer").unwrap();
        let items = ops.items.lock().unwrap();
        let item = &items[&("svc".to_owned(), "sub1".to_owned())];
        assert_eq!(item, &("lodestone", b"newer".to_vec()));
    }

    #[test]
    fn replace_refuses_to_write_when_delete_fails() {
        let ops = FakeItems {
            delete_fails_with: Some(-25293), // errSecAuthFailed
            ..Default::default()
        };
        let err = replace_item(&ops, "svc", "sub1", b"new").unwrap_err();
        assert!(matches!(err, StoreError::Refused(-25293)));
        assert_eq!(*ops.calls.lock().unwrap(), vec!["delete"]);
    }

    #[test]
    fn replace_reports_an_add_failure_after_a_successful_delete() {
        let ops = FakeItems {
            add_fails_with: Some(-25293),
            ..Default::default()
        };
        ops.plant("svc", "sub1");
        let err = replace_item(&ops, "svc", "sub1", b"new").unwrap_err();
        assert!(matches!(err, StoreError::Refused(-25293)), "{err:?}");
        assert_eq!(*ops.calls.lock().unwrap(), vec!["delete", "add"]);
        // The old item is gone and nothing replaced it.
        assert_eq!(ops.owner("svc", "sub1"), None);
    }

    struct Cleanup(KeychainStore, &'static str);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self.0.delete(self.1);
        }
    }

    #[test]
    #[ignore]
    fn keychain_roundtrip_real() {
        let guard = Cleanup(KeychainStore::new("local.lodestone.test"), "roundtrip-sub");
        let store = &guard.0;
        store.delete("roundtrip-sub").unwrap();
        assert_eq!(store.load("roundtrip-sub").unwrap(), None);
        store.save("roundtrip-sub", &sample()).unwrap();
        assert_eq!(store.load("roundtrip-sub").unwrap(), Some(sample()));
        // A second save replaces the item (delete + add) rather than updating it.
        let mut other = sample();
        other.session_id = Secret::new("session-def");
        store.save("roundtrip-sub", &other).unwrap();
        assert_eq!(store.load("roundtrip-sub").unwrap(), Some(other));
        store.delete("roundtrip-sub").unwrap();
        assert_eq!(store.load("roundtrip-sub").unwrap(), None);
    }
}
