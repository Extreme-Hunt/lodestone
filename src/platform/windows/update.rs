//! Updating with the installer. It refuses to run while a Lodestone.exe is
//! open, so a copy with another name waits until Lodestone has closed, runs
//! the installer, and opens Lodestone again.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

use super::{detach, settings_dir, wide};
use crate::log;
use crate::update::{self, Update, UpdateError, Way};

/// The first argument of the copy.
const FINISH: &str = "--finish-update";
const COPY: &str = "lodestone-update.exe";
/// Next to every Lodestone.exe, which doesn't start without it.
const LIBRARY: &str = "WebView2Loader.dll";
/// How long Lodestone may take to close.
const CLOSING_MS: u32 = 60_000;

/// `exe` is this program. Only for the one that the installer put there.
pub fn way(exe: &Path) -> Option<Box<dyn Way>> {
    is_in(exe, &installed_in()?).then(|| Box::new(Msi(exe.into())) as Box<dyn Way>)
}

fn is_in(exe: &Path, dir: &Path) -> bool {
    let same = |dir: &Path| dir.canonicalize().ok();
    exe.parent()
        .and_then(same)
        .is_some_and(|here| Some(here) == same(dir))
}

/// The installer writes this down (packaging/windows/lodestone.wxs).
fn installed_in() -> Option<PathBuf> {
    let (key, name) = (
        wide(r"Software\Lodestone".as_ref()),
        wide("InstallDir".as_ref()),
    );
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: both names end with a zero, and `size` is that of `text`.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let text = text.split(|c| *c == 0).next()?;
    (result == 0 && !text.is_empty()).then(|| String::from_utf16_lossy(text).into())
}

struct Msi(PathBuf);

impl Way for Msi {
    fn file(&self) -> &'static str {
        "windows-x64.msi"
    }

    /// Only the copy: the rest has to wait until Lodestone has closed.
    fn install(&self, update: &Update) -> Result<(), UpdateError> {
        let to = update.file.with_file_name(COPY);
        std::fs::copy(&self.0, &to)?;
        std::fs::copy(self.0.with_file_name(LIBRARY), to.with_file_name(LIBRARY))?;
        Ok(())
    }
}

/// The last thing that Lodestone does. `exe` is this program.
pub fn reopen(exe: &Path, update: &Update) -> std::io::Result<()> {
    let mut copy = Command::new(update.file.with_file_name(COPY));
    copy.arg(FINISH)
        .arg(std::process::id().to_string())
        .arg(exe)
        .arg(&update.file)
        .arg(&update.sha256)
        .arg(update.version.to_string());
    detach(&mut copy);
    copy.spawn().map(drop)
}

/// The whole work of the copy, when this is it.
pub fn finish(args: &[OsString]) -> bool {
    let [flag, pid, exe, msi, sha256, version] = args else {
        return args.first().is_some_and(|arg| arg == FINISH);
    };
    if flag != FINISH {
        return false;
    }
    let dir = settings_dir();
    log::start(&dir);
    let done = (|| {
        let pid = pid.to_str().and_then(|pid| pid.parse().ok());
        if !pid.is_some_and(has_closed) {
            return Err("Lodestone didn’t close".to_owned());
        }
        run_installer(Path::new(msi), sha256)
    })();
    if let Err(why) = done {
        log::note("updating Lodestone", &why);
        update::leave_note(&dir, &version.to_string_lossy(), Some(why));
    }
    // The new one, or the old one when that didn't work.
    let mut lodestone = Command::new(exe);
    detach(&mut lodestone);
    if let Err(e) = lodestone.spawn() {
        log::note("opening Lodestone after an update", &e);
    }
    true
}

fn has_closed(pid: u32) -> bool {
    // SAFETY: plain calls; the handle is closed by its owner.
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return true;
        }
        let process = OwnedHandle::from_raw_handle(process);
        WaitForSingleObject(process.as_raw_handle(), CLOSING_MS) == WAIT_OBJECT_0
    }
}

fn run_installer(msi: &Path, sha256: &OsStr) -> Result<(), String> {
    // Kept open, so nobody can change it between this check and the end.
    let _held = hold(msi, sha256)
        .map_err(|e| format!("the installer couldn’t be read: {e}"))?
        .ok_or("the installer was changed after its download")?;
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let status = Command::new(Path::new(&system).join(r"System32\msiexec.exe"))
        .arg("/i")
        .arg(real_path(msi))
        .args(["/passive", "/norestart"])
        .status()
        .map_err(|e| format!("Windows couldn’t start the installer: {e}"))?;
    match status.code() {
        // The last two ask to restart Windows some time.
        Some(0 | 1641 | 3010) => Ok(()),
        Some(1602) => Err("it was cancelled".into()),
        Some(1618) => {
            Err("Windows is installing something else — try again when that is done".into())
        }
        code => Err(format!(
            "the installer stopped with error {}",
            code.unwrap_or(-1)
        )),
    }
}

/// `None` when it isn't the file with this hash.
fn hold(path: &Path, sha256: &OsStr) -> std::io::Result<Option<File>> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 256 * 1024];
    loop {
        match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => hash.update(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    let same = sha256 == OsStr::new(&crate::hex(&hash.finalize()));
    Ok(same.then_some(file))
}

/// Windows Installer opens nothing through a folder that is a link to another
/// one, and doesn't know the `\\?\` way of writing a path.
fn real_path(path: &Path) -> PathBuf {
    let Ok(real) = path.canonicalize() else {
        return path.into();
    };
    match real.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => plain.into(),
        _ => path.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::download::sha256_hex;

    #[test]
    fn only_the_installed_one_can_be_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Lodestone.exe");
        std::fs::write(&exe, "").unwrap();
        // As the installer writes it: with a backslash at the end.
        let mut installed = dir.path().as_os_str().to_ascii_uppercase();
        installed.push("\\");
        assert!(is_in(&exe, Path::new(&installed)));
        assert!(!is_in(&exe, dir.path().parent().unwrap()));
        assert!(!is_in(&exe, &dir.path().join("gone")));
    }

    #[test]
    fn a_checked_installer_cannot_be_changed_any_more() {
        let dir = tempfile::tempdir().unwrap();
        let msi = dir.path().join("a.msi");
        std::fs::write(&msi, "installer").unwrap();
        assert!(hold(&msi, "00".as_ref()).unwrap().is_none());
        let held = hold(&msi, sha256_hex(b"installer").as_ref()).unwrap();
        assert!(held.is_some());
        assert!(std::fs::write(&msi, "other").is_err());
        assert!(std::fs::remove_file(&msi).is_err());
        assert_eq!(std::fs::read(&msi).unwrap(), b"installer");
        drop(held);
        std::fs::write(&msi, "other").unwrap();
    }

    #[test]
    fn a_changed_installer_never_runs() {
        let dir = tempfile::tempdir().unwrap();
        let msi = dir.path().join("a.msi");
        std::fs::write(&msi, "installer").unwrap();
        let why = run_installer(&msi, "00".as_ref()).unwrap_err();
        assert!(why.contains("changed"), "{why}");
        assert!(run_installer(&dir.path().join("b"), "00".as_ref()).is_err());
    }

    #[test]
    fn paths_are_written_the_plain_way() {
        let dir = tempfile::tempdir().unwrap();
        let plain = real_path(dir.path());
        assert!(!plain.to_str().unwrap().starts_with(r"\\"));
        assert!(plain.is_dir());
        assert_eq!(real_path(Path::new(r"C:\gone\x")), Path::new(r"C:\gone\x"));
    }

    #[test]
    fn other_arguments_are_not_for_the_copy() {
        assert!(!finish(&[]));
        assert!(!finish(&["--login-helper".into()]));
        // Nothing to go by, but certainly not a normal start.
        assert!(finish(&[FINISH.into()]));
        assert!(has_closed(u32::MAX));
    }
}
