//! A shortcut on the desktop.

use std::io::{Error, Result};
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{HSTRING, Interface};

use crate::shortcut::{START, Wish, place};

/// `exe` is this program. Returns what it is called.
pub fn make(exe: &Path, name: &str, wish: &Wish) -> Result<String> {
    make_in(&desktop()?, exe, name, wish)
}

/// The user can have it somewhere else, such as in OneDrive.
fn desktop() -> Result<PathBuf> {
    // SAFETY: Windows gives a text that ends with a zero, which is ours to free
    // and isn't used after that.
    unsafe {
        let found = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
        let text = found.to_string();
        CoTaskMemFree(Some(found.0.cast_const().cast()));
        text.map(PathBuf::from).map_err(Error::other)
    }
}

fn make_in(folder: &Path, exe: &Path, name: &str, wish: &Wish) -> Result<String> {
    let arguments = format!("{START} {}", wish.words());
    let (file, name) = place(folder, name, "lnk", |file| has_arguments(file, &arguments))?;
    let file = HSTRING::from(file.as_os_str());
    let program = HSTRING::from(exe.as_os_str());
    let arguments = HSTRING::from(arguments);
    // The window's own thread belongs to winit, which has its own rules for this.
    let work = std::thread::spawn(move || with_com(|| save(&file, &program, &arguments)));
    let done = work.join().map_err(|_| Error::other("Windows gave up"))?;
    done?;
    Ok(name)
}

/// In the file, each text has its length in front.
fn has_arguments(file: &Path, arguments: &str) -> bool {
    let text: Vec<u16> = arguments.encode_utf16().collect();
    let length = u16::try_from(text.len()).unwrap_or_default();
    let wanted = [length].into_iter().chain(text).flat_map(u16::to_le_bytes);
    let wanted: Vec<_> = wanted.collect();
    let all = std::fs::read(file).unwrap_or_default();
    all.windows(wanted.len()).any(|part| part == wanted)
}

fn save(file: &HSTRING, program: &HSTRING, arguments: &HSTRING) -> windows::core::Result<()> {
    // SAFETY: COM is ready on this thread, and the texts live longer than the
    // calls.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(program)?;
        link.SetArguments(arguments)?;
        link.cast::<IPersistFile>()?.Save(file, true)
    }
}

fn with_com<T>(work: impl FnOnce() -> windows::core::Result<T>) -> windows::core::Result<T> {
    // SAFETY: every time that this works is undone once, after the last use.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let done = work();
        CoUninitialize();
        done
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::STGM_READ;

    use super::*;
    use crate::clients::Client;

    /// What is in a shortcut: the program, and what it gets.
    fn read(file: &Path) -> (String, String) {
        let file = HSTRING::from(file.as_os_str());
        let look = move || unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.cast::<IPersistFile>()?.Load(&file, STGM_READ)?;
            let (mut path, mut arguments) = ([0; 1024], [0; 1024]);
            link.GetPath(&mut path, std::ptr::null_mut(), 0)?;
            link.GetArguments(&mut arguments)?;
            let text = |all: &[u16]| {
                let end = all.iter().position(|unit| *unit == 0).unwrap();
                String::from_utf16(&all[..end]).unwrap()
            };
            Ok((text(&path), text(&arguments)))
        };
        let work = std::thread::spawn(move || with_com(look));
        work.join().unwrap().unwrap()
    }

    #[test]
    fn a_shortcut_starts_lodestone_with_the_character() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Lodestone ü.exe");
        std::fs::write(&exe, "").unwrap();
        // The same one again, and another character with the same name.
        for (id, name) in [("12", ""), ("12", ""), ("1", " 2"), ("12", "")] {
            let wish = Wish::new(Client::RuneLite, id).unwrap();
            let made = make_in(dir.path(), &exe, "A (RuneLite)", &wish).unwrap();
            assert_eq!(made, format!("A (RuneLite){name}"));
            let (program, arguments) = read(&dir.path().join(format!("{made}.lnk")));
            let long = |path: &Path| std::fs::canonicalize(path).unwrap();
            assert_eq!(long(Path::new(&program)), long(&exe));
            assert_eq!(arguments, format!("--start runelite {id}"));
        }
        assert!(desktop().unwrap().is_absolute());
    }
}
