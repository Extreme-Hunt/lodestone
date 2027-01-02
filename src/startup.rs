//! Opening Lodestone by itself when the user signs in to the computer. Every
//! system has a list for that. The list is what counts and nothing is kept
//! beside it, so a change made in the system's own settings shows here too. Only macOS
//! doesn't tell what is switched off under Login Items.

use std::io;

pub trait Startup {
    /// Whether this Lodestone is on the list and allowed to start.
    fn is_on(&self) -> bool;
    fn set(&self, on: bool) -> io::Result<()>;
}

/// For Linux and macOS, whose list is a folder with a file for each program.
#[cfg(unix)]
pub struct StartupFile {
    pub path: std::path::PathBuf,
    /// What belongs in the file, or why this Lodestone can't be on the list.
    pub text: Result<String, &'static str>,
}

#[cfg(target_os = "linux")]
impl StartupFile {
    /// Writes the file again when it has `other`, which was right for this
    /// Lodestone before.
    pub fn instead_of(self, other: &str) -> Self {
        let found = std::fs::read_to_string(&self.path).ok();
        if found.as_deref() == Some(other)
            && let Err(e) = self.set(true)
        {
            crate::log::note("starting when the user signs in", &e);
        }
        self
    }
}

#[cfg(unix)]
impl Startup for StartupFile {
    /// A desktop switches it off by changing the file. One that starts another
    /// Lodestone isn't ours either.
    fn is_on(&self) -> bool {
        let found = std::fs::read_to_string(&self.path).ok();
        found.is_some() && found.as_ref() == self.text.as_ref().ok()
    }

    fn set(&self, on: bool) -> io::Result<()> {
        if !on {
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let text = self.text.as_ref().map_err(|why| io::Error::other(*why))?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        crate::files::replace(&self.path, text.as_bytes())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_the_setting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/lodestone");
        let startup = |text| StartupFile {
            path: path.clone(),
            text,
        };
        let ours = startup(Ok("ours".into()));
        assert!(!ours.is_on());
        ours.set(false).unwrap();
        ours.set(true).unwrap();
        assert!(ours.is_on());
        assert!(!startup(Ok("moved".into())).is_on());
        // Switched off by the desktop, and on again here.
        std::fs::write(&path, "ours\nHidden=true").unwrap();
        assert!(!ours.is_on());
        ours.set(true).unwrap();
        assert!(ours.is_on());
        ours.set(false).unwrap();
        assert!(!path.exists());

        #[cfg(target_os = "linux")]
        {
            // Nothing is switched on or changed but what is right otherwise.
            let corrected = || startup(Ok("ours".into())).instead_of("before");
            assert!(!corrected().is_on());
            std::fs::write(&path, "before\nHidden=true").unwrap();
            assert!(!corrected().is_on());
            std::fs::write(&path, "before").unwrap();
            assert!(corrected().is_on());
            ours.set(false).unwrap();
        }

        let impossible = startup(Err("no"));
        assert!(!impossible.is_on());
        assert!(impossible.set(true).is_err());
        assert!(!path.exists());
    }
}
