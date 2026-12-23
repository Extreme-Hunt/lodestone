//! The login window's Windows side: WebView2 with its own short-lived folder,
//! and a job that ends the window when Lodestone ends.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr::null;
use std::time::Duration;

use tao::window::Window;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use wry::{WebContext, WebView, WebViewBuilder};

/// WebView2 reads these to swap the browser, move its data or open a
/// debugging port into the login page.
fn is_browser_var(name: &str) -> bool {
    name.starts_with("WEBVIEW2_") || name == "COREWEBVIEW2_FORCED_HOSTING_MODE"
}

pub fn configure(helper: &mut Command) {
    remove_browser_vars(helper, std::env::vars_os().map(|(name, _)| name));
}

fn remove_browser_vars(helper: &mut Command, names: impl Iterator<Item = OsString>) {
    for name in names {
        if is_browser_var(&name.to_string_lossy().to_ascii_uppercase()) {
            helper.env_remove(name);
        }
    }
}

/// Windows ends the helper and its browser processes when the last handle to
/// this job closes, also when Lodestone crashes.
pub fn tie_to_us(helper: &Child) -> io::Result<OwnedHandle> {
    // SAFETY: plain calls with valid handles; `limits` outlives its call.
    unsafe {
        let job = CreateJobObjectW(null(), null());
        if job.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = OwnedHandle::from_raw_handle(job);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
            || AssignProcessToJobObject(job.as_raw_handle(), helper.as_raw_handle()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }
}

/// The job does this from outside.
pub fn watch_parent() {}

fn browser_dirs() -> PathBuf {
    super::settings_dir().join("sign-in")
}

/// Private mode keeps logins out of this folder, but WebView2 insists on
/// having one, and would otherwise put it next to Lodestone.exe.
pub fn web_context() -> WebContext {
    WebContext::new(Some(browser_dirs().join(std::process::id().to_string())))
}

/// Removes the folders of finished sign-ins. The browser needs a moment to let
/// go of the last one; what is still in use after that goes at the next start.
pub fn remove_leftovers() {
    for _ in 0..15 {
        if remove_unused(&browser_dirs()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether nothing is left.
fn remove_unused(parent: &Path) -> bool {
    let Ok(entries) = fs::read_dir(parent) else {
        return true;
    };
    let mut all = true;
    for dir in entries.flatten().map(|e| e.path()) {
        // A folder in use can't be renamed, so another Lodestone's open
        // sign-in window is left alone.
        let unused = dir.with_extension("old");
        all &= fs::rename(&dir, &unused).is_ok() && fs::remove_dir_all(unused).is_ok();
    }
    all
}

pub fn build(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
    builder.build(window)
}

/// Copy and paste work in WebView2 without a menu.
pub struct NoMenu;

pub fn install_menu() -> Result<NoMenu, &'static str> {
    Ok(NoMenu)
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;
    use std::time::Instant;

    use super::*;

    #[test]
    fn browser_vars_are_removed_from_the_helper() {
        let remove = [
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
            // Windows ignores case in names.
            "WebView2_User_Data_Folder",
        ];
        let names = remove.into_iter().chain(["PATH", "TEMP"]);
        let mut helper = Command::new("x");
        remove_browser_vars(&mut helper, names.map(OsString::from));
        let mut removed: Vec<_> = helper.get_envs().map(|(name, _)| name).collect();
        let mut expected = remove.to_vec();
        removed.sort();
        expected.sort();
        assert_eq!(removed, expected);
    }

    #[test]
    fn closing_the_job_ends_the_helper() {
        let mut child = Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let job = tie_to_us(&child).unwrap();
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < Duration::from_secs(5), "still running");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn only_unused_folders_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["1", "2"] {
            fs::create_dir(dir.path().join(name)).unwrap();
            fs::write(dir.path().join(name).join("f"), "x").unwrap();
        }
        let held = fs::File::open(dir.path().join("2/f")).unwrap();
        assert!(!remove_unused(dir.path()));
        assert!(!dir.path().join("1").exists());
        assert!(dir.path().join("2/f").exists());
        drop(held);
        assert!(remove_unused(dir.path()));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
