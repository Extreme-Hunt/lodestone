//! What RuneScape downloads while it is played. It can get all of it again.

use std::fs;
use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};

/// Next to these are files that must stay, such as `Settings.jcache`, which
/// has parts of the login. So this only knows what may go.
fn may_go(name: &str) -> bool {
    // A database, and what it has beside it for a moment.
    let endings = [".jcache", ".jcache-journal", ".jcache-wal", ".jcache-shm"];
    let Some(name) = endings.iter().find_map(|end| name.strip_suffix(end)) else {
        return false;
    };
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    matches!(name, "ObjCache" | "ShaderManager") || name.strip_prefix("js5-").is_some_and(is_number)
}

/// Those that may go, with their sizes.
fn downloaded(folder: &Path) -> Result<Vec<(PathBuf, u64)>> {
    let all = match fs::read_dir(folder) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        all => all?.collect::<Result<Vec<_>>>()?,
    };
    let all = all.into_iter();
    let found = all
        .filter(|entry| entry.file_name().to_str().is_some_and(may_go))
        .filter_map(|entry| {
            // Of the entry itself: never what a link points to.
            let meta = entry.metadata().ok()?;
            meta.is_file().then(|| (entry.path(), meta.len()))
        });
    Ok(found.collect())
}

/// In bytes. Nothing when it can't be read.
pub fn size(folder: &Path) -> u64 {
    let all = downloaded(folder).unwrap_or_default();
    all.iter().map(|(_, size)| size).sum()
}

/// Returns `false` when the game has them open. Then nothing is gone.
pub fn clear(folder: &Path, is_open: impl Fn(&[PathBuf]) -> bool) -> Result<bool> {
    let all: Vec<_> = downloaded(folder)?
        .into_iter()
        .map(|(file, _)| file)
        .collect();
    if is_open(&all) {
        return Ok(false);
    }
    let mut problem = None;
    for file in all {
        match fs::remove_file(&file) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                let name = file.file_name().unwrap_or_default().display();
                crate::log::note(&format!("clearing {name}"), &e);
                problem = Some(e);
            }
            _ => {}
        }
    }
    problem.map_or(Ok(true), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_game_downloads_again_goes() {
        let dir = tempfile::tempdir().unwrap();
        let go = [
            "js5-1.jcache",
            "js5-47.jcache",
            "js5-47.jcache-journal",
            "ObjCache.jcache",
            "ShaderManager.jcache",
        ];
        let stay = [
            "Settings.jcache",
            "Settings-1.jcache",
            "GlobalSettings.jcache",
            "js5-.jcache",
            "js5-x.jcache",
            "js5-1.jcache.bak",
            "js5-1",
            "random.dat",
        ];
        for name in go.iter().chain(&stay) {
            fs::write(dir.path().join(name), "1234").unwrap();
        }
        // Folders stay, whatever their name.
        fs::create_dir(dir.path().join("js5-2.jcache")).unwrap();
        fs::create_dir(dir.path().join("plugins")).unwrap();
        assert_eq!(size(dir.path()), 4 * go.len() as u64);

        // Not while the game runs.
        let asked = std::cell::Cell::new(0);
        let is_open = |files: &[PathBuf]| {
            asked.set(files.len());
            true
        };
        assert!(!clear(dir.path(), is_open).unwrap());
        assert_eq!(asked.get(), go.len());
        assert_eq!(size(dir.path()), 4 * go.len() as u64);

        assert!(clear(dir.path(), |_| false).unwrap());
        assert_eq!(size(dir.path()), 0);
        let mut left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        let mut expected = [&stay[..], &["js5-2.jcache", "plugins"]].concat();
        expected.sort();
        assert_eq!(left, expected);
    }

    #[cfg(unix)]
    #[test]
    fn what_a_link_points_to_stays() {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let file = other.path().join("mine");
        fs::write(&file, "1234").unwrap();
        std::os::unix::fs::symlink(&file, dir.path().join("js5-1.jcache")).unwrap();
        assert_eq!(size(dir.path()), 0);
        assert!(clear(dir.path(), |_| false).unwrap());
        assert!(file.exists());
    }

    #[test]
    fn without_the_game_there_is_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let none = dir.path().join("none");
        assert_eq!(size(&none), 0);
        assert!(clear(&none, |_| false).unwrap());
        // Something else went wrong there.
        fs::write(&none, "").unwrap();
        assert!(clear(&none, |_| false).is_err());
    }
}
