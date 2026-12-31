//! Secrets in the macOS login keychain.
//!
//! All accounts are in one item. macOS lets a program read an item without
//! asking only when that very build made it or was allowed to: apps without a
//! certificate from Apple have no lasting name there. So after every update it
//! asks, and with one item it asks once.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use core_foundation::data::CFData;
use security_framework::item::{ItemAddOptions, ItemAddValue, ItemClass};
use security_framework::passwords::{delete_generic_password, get_generic_password};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::log;
use crate::store::{AccountSecrets, SecretStore, StoreError};

/// errSecItemNotFound
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

/// The item has one of these names, in turn. A new one is there before the old
/// one goes, so nothing is lost when that fails halfway.
const NAMES: [&str; 2] = ["all-accounts-1", "all-accounts-2"];

/// No account is called this: theirs are made by Jagex and longer.
const PROBE: &str = "check";
const CANNOT_SAVE: &str = "Lodestone can't save logins right now — allow it when macOS asks, check your free disk space and try again";

/// Secrets in the file-based login keychain. Up to 0.5.0 every account had an
/// item of its own, named after its `sub`; those are taken over when they are
/// used.
///
/// `kSecAttrAccessible…WhenUnlockedThisDeviceOnly` is deliberately not used: it only
/// applies to the data-protection keychain, which requires Apple-issued entitlements
/// that a self-signed app cannot have. In the file-based keychain the protection is
/// the per-app access rule (ACL).
pub struct KeychainStore {
    service: String,
    items: Box<dyn ItemOps>,
    /// A change reads, adds and deletes.
    changing: Mutex<()>,
}

impl KeychainStore {
    pub fn new(service: &str) -> Self {
        Self::with(service, Box::new(SystemItems))
    }

    fn with(service: &str, items: Box<dyn ItemOps>) -> Self {
        Self {
            service: service.to_owned(),
            items,
            changing: Mutex::new(()),
        }
    }
}

/// What is in the item.
#[derive(Serialize, Deserialize, Default)]
struct All {
    /// Higher in every newer one.
    number: u64,
    accounts: BTreeMap<String, AccountSecrets>,
}

fn refused(code: i32) -> StoreError {
    StoreError::Refused(code.into())
}

/// The keychain calls, so their order can be tested.
trait ItemOps: Send + Sync {
    fn get(&self, service: &str, account: &str) -> Result<Vec<u8>, i32>;
    fn delete(&self, service: &str, account: &str) -> Result<(), i32>;
    /// Adds a new item; fails (errSecDuplicateItem) if one already exists.
    fn add(&self, service: &str, account: &str, data: &[u8]) -> Result<(), i32>;
}

struct SystemItems;

impl ItemOps for SystemItems {
    fn get(&self, service: &str, account: &str) -> Result<Vec<u8>, i32> {
        get_generic_password(service, account).map_err(|e| e.code())
    }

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

impl KeychainStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
        match self.items.get(&self.service, name) {
            Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
            Err(ERR_SEC_ITEM_NOT_FOUND) => Ok(None),
            Err(code) => Err(refused(code)),
        }
    }

    fn remove(&self, name: &str) -> Result<(), StoreError> {
        match self.items.delete(&self.service, name) {
            Ok(()) | Err(ERR_SEC_ITEM_NOT_FOUND) => Ok(()),
            Err(code) => Err(refused(code)),
        }
    }

    /// The newest one, and which name it has.
    fn read(&self) -> Result<Option<(usize, All)>, StoreError> {
        let mut newest: Option<(usize, All)> = None;
        let mut is_corrupt = false;
        for (at, name) in NAMES.into_iter().enumerate() {
            let Some(bytes) = self.get(name)? else {
                continue;
            };
            match serde_json::from_slice::<All>(&bytes) {
                Ok(all) if newest.as_ref().is_none_or(|(_, n)| n.number < all.number) => {
                    newest = Some((at, all));
                }
                Ok(_) => {}
                Err(_) => is_corrupt = true,
            }
        }
        if newest.is_none() && is_corrupt {
            return Err(StoreError::Corrupt);
        }
        Ok(newest)
    }

    /// Always a new item, so that Lodestone creates it and its access rule.
    /// Updating in place would keep the rule of an item that another process
    /// planted under our name.
    fn write(&self, old: Option<usize>, mut all: All) -> Result<(), StoreError> {
        let new = old.map_or(0, |at| 1 - at);
        if all.accounts.is_empty() {
            self.remove(NAMES[new])?;
            return self.remove(NAMES[1 - new]);
        }
        all.number += 1;
        let json = Zeroizing::new(serde_json::to_vec(&all).map_err(|_| StoreError::Encode)?);
        self.remove(NAMES[new])?;
        let added = self.items.add(&self.service, NAMES[new], &json);
        added.map_err(refused)?;
        // When this fails, the higher number still tells which one counts.
        if let Err(e) = self.remove(NAMES[1 - new]) {
            log::note("removing the older saved logins", &e);
        }
        Ok(())
    }

    fn change(&self, change: impl FnOnce(&mut All)) -> Result<(), StoreError> {
        let (old, mut all) = match self.read() {
            Ok(Some((at, all))) => (Some(at), all),
            // Nobody can use what is there, and signing in again must work.
            Ok(None) | Err(StoreError::Corrupt) => (None, All::default()),
            // Never leave out accounts that just can't be read now.
            Err(e) => return Err(e),
        };
        change(&mut all);
        self.write(old, all)
    }
}

impl SecretStore for KeychainStore {
    /// macOS asks for access now, and not after a sign-in. Reading works on a
    /// full disk too, so this also writes as much as many logins take.
    fn check(&self) -> Result<(), StoreError> {
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        match self.read() {
            Ok(_) | Err(StoreError::Corrupt) => {}
            Err(e) => return Err(e),
        }
        let written = self.remove(PROBE).and_then(|()| {
            let added = self.items.add(&self.service, PROBE, &[0; 16 * 1024]);
            added.map_err(refused)
        });
        written.map_err(|e| {
            log::note("checking whether a login can be saved", &e);
            StoreError::Unavailable(CANNOT_SAVE)
        })?;
        // The next time removes it otherwise.
        if let Err(e) = self.remove(PROBE) {
            log::note("removing what checked the keychain", &e);
        }
        Ok(())
    }

    fn load(&self, sub: &str) -> Result<Option<AccountSecrets>, StoreError> {
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let all = match self.read() {
            Err(e @ StoreError::Corrupt) => {
                log::note("reading the saved logins", &e);
                None
            }
            all => all?,
        };
        if let Some(found) = all.and_then(|(_, mut all)| all.accounts.remove(sub)) {
            return Ok(Some(found));
        }
        let Some(bytes) = self.get(sub)? else {
            return Ok(None);
        };
        let Ok(found) = serde_json::from_slice::<AccountSecrets>(&bytes) else {
            log::note("reading a saved login", &StoreError::Corrupt);
            return Ok(None);
        };
        // The login works also when this fails; then the next time does it.
        let moved = self.change(|all| {
            all.accounts.insert(sub.to_owned(), found.clone());
        });
        if let Err(e) = moved.and_then(|()| self.remove(sub)) {
            log::note("putting the saved logins together", &e);
        }
        Ok(Some(found))
    }

    fn save(&self, sub: &str, s: &AccountSecrets) -> Result<(), StoreError> {
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        self.change(|all| {
            all.accounts.insert(sub.to_owned(), s.clone());
        })?;
        // One of an older version. The new one counts, also when this fails.
        if let Err(e) = self.remove(sub) {
            log::note("removing an older saved login", &e);
        }
        Ok(())
    }

    fn delete(&self, sub: &str) -> Result<(), StoreError> {
        let _one = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        self.remove(sub)?;
        match self.read() {
            Ok(Some((at, mut all))) => {
                let mut old = NAMES[1 - at];
                if all.accounts.remove(sub).is_some() {
                    self.write(Some(at), all)?;
                    old = NAMES[at];
                }
                // An older one, also from an earlier try, may still have it.
                self.remove(old)
            }
            Ok(None) => Ok(()),
            // Nothing in it can be used any more.
            Err(StoreError::Corrupt) => self.write(None, All::default()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;
    use crate::secret::Secret;

    fn login(session: &str) -> AccountSecrets {
        AccountSecrets {
            refresh_token: Some(Secret::new("refresh-xyz")),
            session_id: Secret::new(session),
        }
    }

    /// errSecAuthFailed
    const REFUSED: i32 = -25293;

    /// A keychain double: each item remembers who created it, and so whose
    /// access rule it carries. `add` refuses duplicates like `SecItemAdd`.
    #[derive(Default)]
    struct FakeItems {
        items: Mutex<HashMap<String, (&'static str, Vec<u8>)>>,
        calls: Mutex<Vec<String>>,
        /// These calls fail.
        fails: Mutex<Vec<String>>,
    }

    impl FakeItems {
        fn call(&self, what: &str, account: &str) -> Result<(), i32> {
            let call = format!("{what} {account}");
            self.calls.lock().unwrap().push(call.clone());
            let fails = self.fails.lock().unwrap().contains(&call);
            if fails { Err(REFUSED) } else { Ok(()) }
        }

        fn plant(&self, name: &str, by: &'static str, data: &[u8]) {
            let mut items = self.items.lock().unwrap();
            items.insert(name.into(), (by, data.to_vec()));
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = self.items.lock().unwrap().keys().cloned().collect();
            names.sort();
            names
        }

        fn fail(&self, calls: &[&str]) {
            *self.fails.lock().unwrap() = calls.iter().map(|c| (*c).to_owned()).collect();
        }

        fn take_calls(&self) -> Vec<String> {
            std::mem::take(&mut self.calls.lock().unwrap())
        }
    }

    impl ItemOps for Arc<FakeItems> {
        fn get(&self, _: &str, account: &str) -> Result<Vec<u8>, i32> {
            self.call("get", account)?;
            let items = self.items.lock().unwrap();
            items
                .get(account)
                .map(|(_, data)| data.clone())
                .ok_or(ERR_SEC_ITEM_NOT_FOUND)
        }

        fn delete(&self, _: &str, account: &str) -> Result<(), i32> {
            self.call("delete", account)?;
            let found = self.items.lock().unwrap().remove(account);
            found.map(drop).ok_or(ERR_SEC_ITEM_NOT_FOUND)
        }

        fn add(&self, _: &str, account: &str, data: &[u8]) -> Result<(), i32> {
            self.call("add", account)?;
            let mut items = self.items.lock().unwrap();
            if items.contains_key(account) {
                return Err(-25299); // errSecDuplicateItem
            }
            items.insert(account.into(), ("lodestone", data.to_vec()));
            Ok(())
        }
    }

    fn store() -> (Arc<FakeItems>, KeychainStore) {
        let items = Arc::new(FakeItems::default());
        let store = KeychainStore::with("svc", Box::new(items.clone()));
        (items, store)
    }

    #[test]
    fn all_accounts_are_in_one_item() {
        let (items, store) = store();
        for (sub, session) in [("a", "1"), ("b", "2"), ("a", "3")] {
            store.save(sub, &login(session)).unwrap();
            assert_eq!(items.names().len(), 1);
        }
        assert_eq!(store.load("a").unwrap(), Some(login("3")));
        assert_eq!(store.load("b").unwrap(), Some(login("2")));
        assert_eq!(store.load("c").unwrap(), None);
        store.delete("a").unwrap();
        assert_eq!(store.load("a").unwrap(), None);
        assert_eq!(store.load("b").unwrap(), Some(login("2")));
        store.delete("b").unwrap();
        store.delete("b").unwrap();
        assert!(items.names().is_empty());
    }

    #[test]
    fn logins_of_an_older_version_are_put_together_when_used() {
        let (items, store) = store();
        for (sub, session) in [("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")] {
            let old = serde_json::to_vec(&login(session)).unwrap();
            items.plant(sub, "lodestone", &old);
        }
        assert_eq!(store.load("a").unwrap(), Some(login("1")));
        assert_eq!(items.names(), ["all-accounts-1", "b", "c", "d"]);
        // It works also when it can't be moved now.
        items.fail(&["add all-accounts-2"]);
        assert_eq!(store.load("b").unwrap(), Some(login("2")));
        assert_eq!(items.names(), ["all-accounts-1", "b", "c", "d"]);
        items.fail(&[]);
        assert_eq!(store.load("b").unwrap(), Some(login("2")));
        store.save("c", &login("new")).unwrap();
        store.delete("d").unwrap();
        assert_eq!(items.names().len(), 1);
        for (sub, session) in [("a", "1"), ("b", "2"), ("c", "new")] {
            assert_eq!(store.load(sub).unwrap(), Some(login(session)));
        }
        items.take_calls();
        store.load("a").unwrap();
        // So macOS has only one thing to ask for.
        assert_eq!(items.take_calls().len(), 2, "one for each name");
    }

    #[test]
    fn a_save_that_fails_costs_nothing() {
        for broken in ["add all-accounts-2", "delete all-accounts-2"] {
            let (items, store) = store();
            store.save("a", &login("1")).unwrap();
            items.fail(&[broken]);
            let failed = store.save("b", &login("2"));
            assert!(
                matches!(failed, Err(StoreError::Refused(-25293))),
                "{broken}"
            );
            assert_eq!(store.load("a").unwrap(), Some(login("1")));
        }
        // The new one is there, and the old one can't be removed.
        let (items, store) = store();
        store.save("a", &login("1")).unwrap();
        items.fail(&["delete all-accounts-1"]);
        store.save("a", &login("2")).unwrap();
        assert_eq!(items.names().len(), 2);
        assert_eq!(store.load("a").unwrap(), Some(login("2")));
        items.fail(&[]);
        store.save("a", &login("3")).unwrap();
        assert_eq!(items.names().len(), 1);
        assert_eq!(store.load("a").unwrap(), Some(login("3")));
    }

    #[test]
    fn a_removed_login_is_gone_or_it_is_an_error() {
        let (items, store) = store();
        store.save("a", &login("SEKRIT")).unwrap();
        store.save("b", &login("2")).unwrap();
        items.fail(&["delete all-accounts-2"]);
        assert!(store.delete("a").is_err());
        assert!(store.delete("a").is_err(), "it is still in the older one");
        items.fail(&[]);
        store.delete("a").unwrap();
        for (_, data) in items.items.lock().unwrap().values() {
            assert!(!String::from_utf8_lossy(data).contains("SEKRIT"));
        }
        assert_eq!(store.load("b").unwrap(), Some(login("2")));
    }

    #[test]
    fn without_access_nothing_is_overwritten() {
        let (items, store) = store();
        store.save("a", &login("1")).unwrap();
        items.fail(&["get all-accounts-1"]);
        for refused in [
            store.check(),
            store.save("b", &login("2")),
            store.load("a").map(drop),
            store.delete("a"),
        ] {
            assert!(matches!(refused, Err(StoreError::Refused(-25293))));
        }
        items.fail(&[]);
        assert_eq!(store.load("a").unwrap(), Some(login("1")));
    }

    #[test]
    fn a_planted_item_is_replaced_and_never_reused() {
        let (items, store) = store();
        for name in NAMES {
            items.plant(name, "attacker", b"planted");
        }
        // Signing in again is the way out.
        assert_eq!(store.load("a").unwrap(), None);
        store.check().unwrap();
        store.save("a", &login("1")).unwrap();
        let all = items.items.lock().unwrap();
        assert_eq!(all.len(), 1);
        assert!(all.values().all(|(by, _)| *by == "lodestone"));
    }

    #[test]
    fn check_tells_when_saving_would_fail_and_leaves_nothing() {
        let (items, store) = store();
        store.save("a", &login("1")).unwrap();
        let before = items.names();
        store.check().unwrap();
        assert_eq!(items.names(), before);
        // Such as on a full disk.
        items.fail(&["add check"]);
        assert!(matches!(store.check(), Err(StoreError::Unavailable(_))));
        assert_eq!(store.load("a").unwrap(), Some(login("1")));
        // One that stayed behind is no problem.
        items.fail(&[]);
        items.plant("check", "an older lodestone", b"");
        store.check().unwrap();
        assert_eq!(items.names(), before);
    }

    struct Cleanup(KeychainStore);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            for name in NAMES.into_iter().chain(["a", "b"]) {
                let _ = self.0.remove(name);
            }
        }
    }

    #[test]
    #[ignore]
    fn keychain_roundtrip_real() {
        let guard = Cleanup(KeychainStore::new("local.lodestone.test"));
        let store = &guard.0;
        assert_eq!(store.load("a").unwrap(), None);
        // As an older version left it.
        let old = serde_json::to_vec(&login("old")).unwrap();
        SystemItems.add(&store.service, "a", &old).unwrap();
        assert_eq!(store.load("a").unwrap(), Some(login("old")));
        assert!(store.get("a").unwrap().is_none());
        store.save("b", &login("b")).unwrap();
        store.save("a", &login("new")).unwrap();
        assert_eq!(store.load("a").unwrap(), Some(login("new")));
        assert_eq!(store.load("b").unwrap(), Some(login("b")));
        store.delete("a").unwrap();
        store.delete("b").unwrap();
        assert!(store.read().unwrap().is_none());
    }
}
