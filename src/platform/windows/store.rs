//! Logins encrypted by Windows itself (DPAPI) for the current Windows user,
//! one file per account.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER, GetLastError, LocalFree,
    NTE_BAD_DATA, NTE_BAD_KEY, NTE_BAD_KEY_STATE, WIN32_ERROR,
};
use windows_sys::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use zeroize::{Zeroize, Zeroizing};

use crate::files::{patiently, remove, replace, unfinished};
use crate::store::{AccountSecrets, SecretStore, StoreError};

pub struct DpapiStore {
    dir: PathBuf,
}

fn io_error(e: std::io::Error) -> StoreError {
    StoreError::Refused(e.raw_os_error().unwrap_or(-1).into())
}

fn blob(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB, StoreError> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| StoreError::Encode)?,
        pbData: data.as_ptr().cast_mut(),
    })
}

/// Copies Windows' output buffer, then wipes and frees it.
///
/// # Safety
/// `out` must be a buffer DPAPI returned, not used again afterwards.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
    // SAFETY: DPAPI returned `cbData` valid bytes at `pbData`.
    let bytes = unsafe { std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize) };
    let copy = Zeroizing::new(bytes.to_vec());
    bytes.zeroize();
    // SAFETY: DPAPI allocates with LocalAlloc and leaves freeing to us.
    unsafe { LocalFree(out.pbData.cast()) };
    copy
}

/// `sub` is mixed in, so one account's file can't stand in for another's.
fn protect(plain: &[u8], sub: &str) -> Result<Vec<u8>, StoreError> {
    let (input, entropy) = (blob(plain)?, blob(sub.as_bytes())?);
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: both inputs outlive the call; `out` is written on success only.
    unsafe {
        if CryptProtectData(
            &input,
            null(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        ) == 0
        {
            return Err(StoreError::Refused(GetLastError().into()));
        }
        Ok(take(out).to_vec())
    }
}

/// `None`: not something this Windows user encrypted for `sub`.
fn unprotect(data: &[u8], sub: &str) -> Result<Option<Zeroizing<Vec<u8>>>, StoreError> {
    let (input, entropy) = (blob(data)?, blob(sub.as_bytes())?);
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: as in `protect`.
    unsafe {
        if CryptUnprotectData(
            &input,
            null_mut(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        ) == 0
        {
            return match GetLastError() {
                code if is_unreadable(code) => Ok(None),
                code => Err(StoreError::Refused(code.into())),
            };
        }
        Ok(Some(take(out)))
    }
}

/// Errors that trying again won't change: the data is damaged, or its key is
/// another user's or gone. Anything else may be Windows having a bad moment.
fn is_unreadable(code: WIN32_ERROR) -> bool {
    matches!(
        code,
        ERROR_INVALID_DATA | ERROR_INVALID_PARAMETER | ERROR_FILE_NOT_FOUND
    ) || [NTE_BAD_KEY_STATE, NTE_BAD_DATA, NTE_BAD_KEY].contains(&(code as i32))
}

impl DpapiStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The hash keeps the account id out of the file name and is always a
    /// valid name.
    fn path(&self, sub: &str) -> PathBuf {
        let name = crate::hex(&Sha256::digest(sub.as_bytes()));
        self.dir.join(format!("{name}.bin"))
    }
}

impl SecretStore for DpapiStore {
    /// Writes as much as a login takes.
    fn check(&self) -> Result<(), StoreError> {
        let probe = self.dir.join("check");
        let written = fs::create_dir_all(&self.dir).and_then(|()| replace(&probe, &[0; 16 * 1024]));
        let _ = fs::remove_file(probe);
        written.map_err(|e| {
            crate::log::note("checking whether a login can be saved", &e);
            StoreError::Unavailable(
                "Lodestone can't save logins right now — check your free disk space and try again",
            )
        })
    }

    /// A damaged or foreign file reads as "nothing stored": signing in again
    /// is the only fix, and that is what a missing login asks for.
    fn load(&self, sub: &str) -> Result<Option<AccountSecrets>, StoreError> {
        let path = self.path(sub);
        let data = match patiently(|| fs::read(&path)) {
            Ok(data) => data,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_error(e)),
        };
        Ok(unprotect(&data, sub)?.and_then(|plain| serde_json::from_slice(&plain).ok()))
    }

    fn save(&self, sub: &str, s: &AccountSecrets) -> Result<(), StoreError> {
        let json = Zeroizing::new(serde_json::to_vec(s).map_err(|_| StoreError::Encode)?);
        let data = protect(&json, sub)?;
        fs::create_dir_all(&self.dir).map_err(io_error)?;
        replace(&self.path(sub), &data).map_err(io_error)
    }

    fn delete(&self, sub: &str) -> Result<(), StoreError> {
        let path = self.path(sub);
        for file in [unfinished(&path), path] {
            patiently(|| remove(&file)).map_err(io_error)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;
    use crate::secret::Secret;

    fn sample() -> AccountSecrets {
        AccountSecrets {
            refresh_token: Some(Secret::new("refresh-xyz")),
            session_id: Secret::new("session-abc"),
        }
    }

    fn store() -> (tempfile::TempDir, DpapiStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = DpapiStore::new(dir.path().join("accounts"));
        (dir, store)
    }

    #[test]
    fn check_leaves_nothing_and_tells_when_saving_would_fail() {
        let (dir, store) = store();
        store.check().unwrap();
        assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 0);
        // A folder can't be made inside a file.
        fs::write(dir.path().join("file"), "x").unwrap();
        let store = DpapiStore::new(dir.path().join("file/accounts"));
        assert!(matches!(store.check(), Err(StoreError::Unavailable(_))));
    }

    #[test]
    fn roundtrip_replace_and_delete() {
        let (_dir, store) = store();
        assert_eq!(store.load("sub1").unwrap(), None);
        store.delete("sub1").unwrap();
        store.save("sub1", &sample()).unwrap();
        assert_eq!(store.load("sub1").unwrap(), Some(sample()));
        let mut other = sample();
        other.session_id = Secret::new("session-def");
        store.save("sub1", &other).unwrap();
        assert_eq!(store.load("sub1").unwrap(), Some(other));
        // The temporary file is gone.
        assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 1);
        // Left behind when the computer stopped in the middle of saving.
        fs::write(unfinished(&store.path("sub1")), "login").unwrap();
        store.delete("sub1").unwrap();
        assert_eq!(store.load("sub1").unwrap(), None);
        assert_eq!(fs::read_dir(&store.dir).unwrap().count(), 0);
    }

    #[test]
    fn file_swapped_between_accounts_reads_as_missing() {
        let (_dir, store) = store();
        store.save("sub1", &sample()).unwrap();
        fs::copy(store.path("sub1"), store.path("sub2")).unwrap();
        assert_eq!(store.load("sub2").unwrap(), None);
    }

    #[test]
    fn damaged_file_reads_as_missing() {
        let (_dir, store) = store();
        store.save("sub1", &sample()).unwrap();
        let mut data = fs::read(store.path("sub1")).unwrap();
        *data.last_mut().unwrap() ^= 1;
        for bad in [data, b"junk".to_vec(), vec![]] {
            fs::write(store.path("sub1"), bad).unwrap();
            assert_eq!(store.load("sub1").unwrap(), None);
        }
    }

    #[test]
    fn a_passing_problem_is_not_a_missing_login() {
        use windows_sys::Win32::Foundation::{ERROR_NOT_ENOUGH_MEMORY, ERROR_SERVICE_NOT_ACTIVE};
        assert!(is_unreadable(NTE_BAD_KEY_STATE as u32));
        for code in [ERROR_NOT_ENOUGH_MEMORY, ERROR_SERVICE_NOT_ACTIVE] {
            assert!(!is_unreadable(code));
        }
    }

    #[test]
    fn file_and_name_hold_no_plain_text() {
        let (_dir, store) = store();
        store.save("sub1", &sample()).unwrap();
        let data = fs::read(store.path("sub1")).unwrap();
        for secret in ["session-abc", "refresh-xyz", "session_id"] {
            assert!(!data.windows(secret.len()).any(|w| w == secret.as_bytes()));
        }
        assert!(!store.path("sub1").to_string_lossy().contains("sub1"));
    }

    #[test]
    fn a_file_that_a_scanner_holds_for_a_moment_is_waited_for() {
        let (_dir, store) = store();
        store.save("sub1", &sample()).unwrap();
        let hold = || {
            let held = fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(store.path("sub1"))
                .unwrap();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(200));
                drop(held);
            })
        };
        hold();
        assert_eq!(store.load("sub1").unwrap(), Some(sample()));
        hold();
        store.delete("sub1").unwrap();
        assert!(!store.path("sub1").exists());
    }

    #[test]
    fn locked_file_is_an_error_not_a_missing_login() {
        let (_dir, store) = store();
        store.save("sub1", &sample()).unwrap();
        let _held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(store.path("sub1"))
            .unwrap();
        assert!(matches!(store.load("sub1"), Err(StoreError::Refused(_))));
        assert!(store.save("sub1", &sample()).is_err());
    }
}
