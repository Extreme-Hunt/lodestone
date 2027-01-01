//! Texts in the part of the registry that belongs to the user.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

use super::wide;

fn check(status: u32) -> io::Result<()> {
    match status {
        ERROR_SUCCESS => Ok(()),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

pub fn text(key: &str, name: &OsStr) -> Option<OsString> {
    let bytes = read(key, name, RRF_RT_REG_SZ)?;
    let pairs = bytes.as_chunks::<2>().0.iter();
    let units = pairs.map(|pair| u16::from_le_bytes(*pair));
    let units: Vec<u16> = units.take_while(|unit| *unit != 0).collect();
    Some(OsString::from_wide(&units))
}

/// `kind` is one of `RRF_RT_…`.
pub fn read(key: &str, name: &OsStr, kind: u32) -> Option<Vec<u8>> {
    let (key, name) = (wide(OsStr::new(key)), wide(name));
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

pub fn set(key: &str, name: &OsStr, text: &OsStr) -> io::Result<()> {
    let (key, name, text) = (wide(OsStr::new(key)), wide(name), wide(text));
    // SAFETY: the texts end with a zero, and the size is that of `text`.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            text.as_ptr().cast(),
            size_of_val(text.as_slice()) as u32,
        )
    })
}

pub fn delete(key: &str, name: &OsStr) -> io::Result<()> {
    let (key, name) = (wide(OsStr::new(key)), wide(name));
    // SAFETY: both texts end with a zero.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        status => check(status),
    }
}

/// A key of its own for a test, so the user's real ones aren't touched.
#[cfg(test)]
pub struct Scratch(pub String);

#[cfg(test)]
impl Scratch {
    pub fn new(name: &str) -> Self {
        Self(format!(
            "Software\\Lodestone test {name} {}",
            std::process::id()
        ))
    }
}

#[cfg(test)]
impl Drop for Scratch {
    fn drop(&mut self) {
        let key = wide(OsStr::new(&self.0));
        // SAFETY: the text ends with a zero.
        unsafe {
            windows_sys::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr())
        };
    }
}
