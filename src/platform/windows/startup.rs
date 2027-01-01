//! The registry's list of programs that start when the user signs in, and
//! Task Manager's note next to it about which of them are switched off.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

use windows_sys::Win32::System::Registry::RRF_RT_REG_BINARY;

use super::registry;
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
        let Some(found) = registry::text(&self.run, OsStr::new(NAME)) else {
            return false;
        };
        // Its first byte is odd for a program that was switched off.
        let switch = registry::read(&self.switches, OsStr::new(NAME), RRF_RT_REG_BINARY);
        let is_off = switch.is_some_and(|bytes| bytes.first().is_some_and(|b| b % 2 == 1));
        !is_off && found.eq_ignore_ascii_case(&self.command)
    }

    fn set(&self, on: bool) -> io::Result<()> {
        let name = OsStr::new(NAME);
        registry::delete(&self.switches, name)?;
        if !on {
            return registry::delete(&self.run, name);
        }
        // With the zero at its end.
        if super::wide(&self.command).len() > LONGEST {
            return Err(io::Error::other("Lodestone’s folder has too long a name"));
        }
        registry::set(&self.run, name, &self.command)
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_BINARY, RegSetKeyValueW};

    use super::super::wide;
    use super::*;

    #[test]
    fn follows_the_list_and_task_managers_switch() {
        let scratch = registry::Scratch::new("startup");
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
            let status = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_BINARY,
                    value.as_ptr().cast(),
                    value.len() as u32,
                )
            };
            assert_eq!(status, 0);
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
