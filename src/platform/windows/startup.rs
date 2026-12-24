//! The registry's list of programs that start when the user signs in, and
//! Task Manager's note next to it about which of them are switched off.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};

use super::wide;
use crate::startup::Startup;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const SWITCHES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// packaging\windows\lodestone.wxs and scripts\install-windows.ps1 remove it.
const NAME: &str = "Lodestone";
/// Windows ignores longer ones.
const LONGEST: usize = 260;

pub struct RunList {
    run: String,
    switches: String,
    command: OsString,
}

impl RunList {
    pub fn new(exe: &Path) -> Self {
        let mut command = OsString::from("\"");
        command.push(exe);
        command.push("\"");
        Self {
            run: RUN.into(),
            switches: SWITCHES.into(),
            command,
        }
    }
}

impl Startup for RunList {
    fn is_on(&self) -> bool {
        let Some(found) = read(&self.run, RRF_RT_REG_SZ) else {
            return false;
        };
        let units: Vec<u16> = found
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|unit| *unit != 0)
            .collect();
        // Its first byte is odd for a program that was switched off.
        let switch = read(&self.switches, RRF_RT_REG_BINARY);
        let is_off = switch.is_some_and(|bytes| bytes.first().is_some_and(|b| b % 2 == 1));
        !is_off && OsString::from_wide(&units).eq_ignore_ascii_case(&self.command)
    }

    fn set(&self, on: bool) -> io::Result<()> {
        delete(&self.switches)?;
        if !on {
            return delete(&self.run);
        }
        let command = wide(&self.command);
        if command.len() > LONGEST {
            return Err(io::Error::other("Lodestone’s folder has too long a name"));
        }
        let (key, name) = (wide(OsStr::new(&self.run)), wide(OsStr::new(NAME)));
        // SAFETY: the texts end with a zero, and the size is that of `command`.
        check(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(command.as_slice()) as u32,
            )
        })
    }
}

fn check(status: u32) -> io::Result<()> {
    match status {
        ERROR_SUCCESS => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

fn read(key: &str, kind: u32) -> Option<Vec<u8>> {
    let (key, name) = (wide(OsStr::new(key)), wide(OsStr::new(NAME)));
    let mut value = vec![0; 2048];
    let mut size = value.len() as u32;
    // SAFETY: the texts end with a zero; `size` is that of `value`, and Windows
    // sets it to how much it wrote.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            kind,
            null_mut(),
            value.as_mut_ptr().cast(),
            &mut size,
        )
    };
    value.truncate(size as usize);
    (status == ERROR_SUCCESS).then_some(value)
}

fn delete(key: &str) -> io::Result<()> {
    let (key, name) = (wide(OsStr::new(key)), wide(OsStr::new(NAME)));
    // SAFETY: both texts end with a zero.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        status => check(status),
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    use super::*;

    /// In a key of its own, so the user's real list isn't touched.
    struct Scratch(String);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let key = wide(OsStr::new(&self.0));
            // SAFETY: the text ends with a zero.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
        }
    }

    #[test]
    fn follows_the_list_and_task_managers_switch() {
        let scratch = Scratch(format!("Software\\Lodestone test {}", std::process::id()));
        let list = |exe: &str| RunList {
            run: format!("{}\\Run", scratch.0),
            switches: format!("{}\\Switches", scratch.0),
            ..RunList::new(Path::new(exe))
        };
        let ours = list(r"C:\Some folder\Lodestone.exe");
        assert_eq!(ours.command, r#""C:\Some folder\Lodestone.exe""#);
        assert!(!ours.is_on());
        ours.set(false).unwrap();
        ours.set(true).unwrap();
        assert!(ours.is_on());
        assert!(!list(r"C:\Other\Lodestone.exe").is_on());

        let switch = |first: u8| {
            let (key, name) = (wide(OsStr::new(&ours.switches)), wide(OsStr::new(NAME)));
            let value = [first, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
            // SAFETY: the texts end with a zero, and the size is that of `value`.
            check(unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_BINARY,
                    value.as_ptr().cast(),
                    value.len() as u32,
                )
            })
            .unwrap();
        };
        switch(2);
        assert!(ours.is_on());
        switch(3);
        assert!(!ours.is_on(), "switched off in Task Manager");
        ours.set(true).unwrap();
        assert!(ours.is_on());
        ours.set(false).unwrap();
        assert!(!ours.is_on());
        assert!(list(&"x".repeat(300)).set(true).is_err());
    }
}
