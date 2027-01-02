//! Authenticode: is a program validly signed, and by whom?

use std::fs::{File, OpenOptions};
use std::mem::size_of;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{
    CERT_E_CHAINING, CERT_E_EXPIRED, CERT_E_REVOCATION_FAILURE, CERT_E_UNTRUSTEDROOT,
    CRYPT_E_NO_REVOCATION_CHECK, CRYPT_E_REVOCATION_OFFLINE, HWND, INVALID_HANDLE_VALUE,
    TRUST_E_COUNTER_SIGNER, TRUST_E_TIME_STAMP,
};
use windows_sys::Win32::Security::Cryptography::{
    CERT_NAME_ATTR_TYPE, CertGetNameStringW, szOID_ORGANIZATION_NAME,
};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_REVOKE_WHOLECHAIN,
    WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::wide;
use crate::verify::VerifyError;

const JAGEX: &str = "Jagex Limited";
const DISCORD: &str = "Discord Inc.";

pub fn verify_jagex(exe: &Path) -> Result<(), VerifyError> {
    open_jagex(exe).map(drop)
}

pub fn verify_discord(dll: &Path) -> Result<(), VerifyError> {
    open_discord(dll).map(drop)
}

/// Checks `exe` and returns it held open: while the handle lives, nobody can
/// change, replace or delete the file, so what was checked is what starts.
pub fn open_jagex(exe: &Path) -> Result<File, VerifyError> {
    open_checked(exe, JAGEX)
}

/// The same for the library by Discord that comes with Old School.
pub fn open_discord(dll: &Path) -> Result<File, VerifyError> {
    open_checked(dll, DISCORD)
}

fn bad(exe: &Path, detail: impl Into<String>) -> VerifyError {
    VerifyError::BadSignature {
        app: exe.to_path_buf(),
        detail: detail.into(),
    }
}

/// The file must be validly signed by exactly this organisation.
fn open_checked(exe: &Path, organisation: &str) -> Result<File, VerifyError> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(exe)
        .map_err(|e| bad(exe, e.kind().to_string()))?;
    let check = |source| match signer(exe, &file, WTD_REVOKE_WHOLECHAIN, source) {
        // A certificate known to be withdrawn is still refused above.
        Err(
            CERT_E_REVOCATION_FAILURE | CRYPT_E_REVOCATION_OFFLINE | CRYPT_E_NO_REVOCATION_CHECK,
        ) => signer(exe, &file, WTD_REVOKE_NONE, source),
        other => other,
    };
    // Normally only what Windows has cached is used, so a launch works offline.
    let signer = match check(WTD_CACHE_ONLY_URL_RETRIEVAL) {
        // Windows gets most root certificates when it first needs them. Without
        // that of the timestamp, a signature can also count as expired.
        Err(
            CERT_E_UNTRUSTEDROOT
            | CERT_E_CHAINING
            | CERT_E_EXPIRED
            | TRUST_E_TIME_STAMP
            | TRUST_E_COUNTER_SIGNER,
        ) => check(0),
        other => other,
    }
    .map_err(|code| bad(exe, format!("Windows error {code:#010x}")))?;
    if signer.as_deref() != Some(organisation) {
        return Err(bad(exe, format!("not signed by {organisation}")));
    }
    Ok(file)
}

/// The organisation that signed the file, or Windows' error code when the
/// signature is missing or not valid.
fn signer(exe: &Path, file: &File, revocation: u32, source: u32) -> Result<Option<String>, i32> {
    let path = wide(exe.as_os_str());
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        hFile: file.as_raw_handle(),
        pgKnownSubject: null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: revocation,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: source,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let no_window = INVALID_HANDLE_VALUE as HWND;
    // SAFETY: `data` and everything it points to outlive both calls; the
    // state from the first call is read before the second one frees it.
    unsafe {
        let status = WinVerifyTrust(no_window, &mut action, (&raw mut data).cast());
        let result = if status == 0 {
            Ok(organisation(&data))
        } else {
            Err(status)
        };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(no_window, &mut action, (&raw mut data).cast());
        result
    }
}

/// # Safety
/// `data` must hold the state of a successful `WinVerifyTrust` call.
unsafe fn organisation(data: &WINTRUST_DATA) -> Option<String> {
    // SAFETY: each pointer comes from the verified state and is checked
    // before use; the name is read into a buffer of the size Windows asked.
    unsafe {
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        if signer.is_null() {
            return None;
        }
        let cert = WTHelperGetProvCertFromChain(signer, 0);
        if cert.is_null() || (*cert).pCert.is_null() {
            return None;
        }
        let name = |buffer: *mut u16, len: u32| {
            CertGetNameStringW(
                (*cert).pCert,
                CERT_NAME_ATTR_TYPE,
                0,
                szOID_ORGANIZATION_NAME.cast(),
                buffer,
                len,
            )
        };
        let mut text = vec![0u16; name(null_mut(), 0) as usize];
        let len = name(text.as_mut_ptr(), text.len() as u32) as usize;
        // The length includes the closing zero; 1 means "no such name".
        (len > 1).then(|| String::from_utf16_lossy(&text[..len - 1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Signed by Microsoft inside the file itself.
    fn explorer() -> std::path::PathBuf {
        Path::new(&std::env::var_os("SystemRoot").unwrap()).join("explorer.exe")
    }

    fn detail(r: Result<File, VerifyError>) -> String {
        match r {
            Err(VerifyError::BadSignature { detail, .. }) => detail,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn valid_signature_counts_only_for_its_own_organisation() {
        open_checked(&explorer(), "Microsoft Corporation").unwrap();
        for other in [JAGEX, "Microsoft", "microsoft corporation", ""] {
            let d = detail(open_checked(&explorer(), other));
            assert!(d.starts_with("not signed by"), "{d}");
        }
        assert!(verify_jagex(&explorer()).is_err());
    }

    #[test]
    fn one_changed_byte_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("copy.exe");
        let mut bytes = std::fs::read(explorer()).unwrap();
        std::fs::write(&copy, &bytes).unwrap();
        open_checked(&copy, "Microsoft Corporation").unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        std::fs::write(&copy, &bytes).unwrap();
        let d = detail(open_checked(&copy, "Microsoft Corporation"));
        assert!(d.starts_with("Windows error"), "{d}");
    }

    #[test]
    fn unsigned_and_missing_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("RuneScape.exe");
        assert!(verify_jagex(&exe).is_err());
        std::fs::write(&exe, b"MZ not a program").unwrap();
        assert!(verify_jagex(&exe).is_err());
        // This test program itself is a real, unsigned one.
        assert!(verify_jagex(&std::env::current_exe().unwrap()).is_err());
    }

    #[test]
    fn a_checked_file_cannot_be_changed_while_held() {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("copy.exe");
        std::fs::copy(explorer(), &copy).unwrap();
        let held = open_checked(&copy, "Microsoft Corporation").unwrap();
        assert!(OpenOptions::new().write(true).open(&copy).is_err());
        assert!(std::fs::remove_file(&copy).is_err());
        assert!(std::fs::rename(&copy, dir.path().join("x.exe")).is_err());
        drop(held);
        std::fs::remove_file(&copy).unwrap();
    }
}
