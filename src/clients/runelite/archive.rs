//! Unpacks the Java download (zip on Windows, tar.gz on Linux).

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::RuneLiteError;
use crate::platform;

/// Java 17 is about 140 MB in 380 files.
const MAX_UNPACKED: u64 = 500 * 1024 * 1024;
const MAX_FILES: usize = 5000;

/// SHA-256 of every file, by its path under the folder, with `/`.
pub type Files = BTreeMap<String, String>;

/// The part below the archive's single top folder. `None` for that folder
/// itself. Only names that mean the same on every system are accepted.
fn inner_path(name: &str) -> Result<Option<&str>, RuneLiteError> {
    let safe = |part: &str| {
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && part
                .chars()
                .all(|c| (c.is_ascii_graphic() || c == ' ') && !"\\:*?\"<>|".contains(c))
            && !platform::is_reserved_name(part)
    };
    let trimmed = name.strip_suffix('/').unwrap_or(name);
    if !trimmed.split('/').all(safe) {
        return Err(RuneLiteError::UnsafePath(
            name.escape_default().take(100).collect(),
        ));
    }
    Ok(trimmed.split_once('/').map(|(_, rest)| rest))
}

struct Unpacker<'a> {
    dest: &'a Path,
    files: Files,
    left: u64,
}

impl Unpacker<'_> {
    fn add(
        &mut self,
        name: &str,
        executable: bool,
        from: &mut dyn Read,
    ) -> Result<(), RuneLiteError> {
        // A file next to the top folder has no place to go.
        let Some(path) = inner_path(name)? else {
            return Err(RuneLiteError::Archive("file outside its folder".into()));
        };
        if self.files.len() >= MAX_FILES {
            return Err(RuneLiteError::Archive("too many files".into()));
        }
        let target = self.dest.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = platform::create_file(&target, executable)?;
        let mut hash = Sha256::new();
        let mut from = from.take(self.left + 1);
        let mut chunk = vec![0; 256 * 1024];
        loop {
            let n = from.read(&mut chunk).map_err(broken)?;
            if n == 0 {
                break;
            }
            self.left = self
                .left
                .checked_sub(n as u64)
                .ok_or_else(|| RuneLiteError::Archive("too large".into()))?;
            hash.update(&chunk[..n]);
            file.write_all(&chunk[..n])?;
        }
        self.files
            .insert(path.to_owned(), crate::hex(&hash.finalize()));
        Ok(())
    }

    /// Java's Linux archive links duplicate licence texts to each other.
    /// Those are left out; no other link belongs in it.
    fn skip_link(name: &str) -> Result<(), RuneLiteError> {
        match inner_path(name)? {
            Some(path) if path.starts_with("legal/") => Ok(()),
            _ => Err(RuneLiteError::Archive("unexpected link".into())),
        }
    }
}

fn broken(e: impl std::fmt::Display) -> RuneLiteError {
    RuneLiteError::Archive(e.to_string())
}

/// Unpacks into `dest`, which must be new and empty.
pub fn unpack(data: &[u8], dest: &Path) -> Result<Files, RuneLiteError> {
    let mut out = Unpacker {
        dest,
        files: Files::new(),
        left: MAX_UNPACKED,
    };
    if data.starts_with(b"PK") {
        unpack_zip(data, &mut out)?;
    } else {
        unpack_tar_gz(data, &mut out)?;
    }
    Ok(out.files)
}

fn unpack_zip(data: &[u8], out: &mut Unpacker) -> Result<(), RuneLiteError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).map_err(broken)?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(broken)?;
        let name = file.name().map_err(broken)?.into_owned();
        if file.is_symlink() {
            Unpacker::skip_link(&name)?;
        } else if file.is_dir() {
            inner_path(&name)?;
        } else {
            let executable = file.unix_mode().is_some_and(|m| m & 0o111 != 0);
            out.add(&name, executable, &mut file)?;
        }
    }
    Ok(())
}

fn unpack_tar_gz(data: &[u8], out: &mut Unpacker) -> Result<(), RuneLiteError> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(data));
    for entry in tar.entries().map_err(broken)? {
        let mut entry = entry.map_err(broken)?;
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        let kind = entry.header().entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            Unpacker::skip_link(&name)?;
        } else if kind.is_dir() {
            inner_path(&name)?;
        } else if kind.is_file() {
            let executable = entry.header().mode().map_err(broken)? & 0o111 != 0;
            out.add(&name, executable, &mut entry)?;
        } else {
            return Err(RuneLiteError::Archive("unexpected entry".into()));
        }
    }
    Ok(())
}

/// Hashes every file under `dir`. Anything that isn't a plain file or folder
/// is an error, as it could point elsewhere.
pub fn hash_folder(dir: &Path) -> io::Result<Files> {
    fn walk(dir: &Path, prefix: &str, files: &mut Files) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(&entry.path(), &format!("{name}/"), files)?;
            } else if kind.is_file() {
                files.insert(name, hash_file(&entry.path())?);
            } else {
                return Err(io::Error::other("unexpected link"));
            }
        }
        Ok(())
    }
    let mut files = Files::new();
    walk(dir, "", &mut files)?;
    Ok(files)
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 256 * 1024];
    loop {
        match file.read(&mut chunk)? {
            0 => return Ok(crate::hex(&hash.finalize())),
            n => hash.update(&chunk[..n]),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use tar::{EntryType, Header};

    use super::*;

    pub enum Entry<'a> {
        File(&'a str, u32, &'a [u8]),
        Dir(&'a str),
        Link(&'a str, &'a str),
        Fifo(&'a str),
    }
    use Entry::*;

    /// Written by hand where needed, since the crate refuses unsafe names.
    pub fn tar_gz(entries: &[Entry]) -> Vec<u8> {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        for entry in entries {
            let mut h = Header::new_ustar();
            let (name, mode, data, kind, link) = match entry {
                File(n, m, d) => (n, *m, *d, EntryType::Regular, ""),
                Dir(n) => (n, 0o755, &b""[..], EntryType::Directory, ""),
                Link(n, to) => (n, 0o777, &b""[..], EntryType::Symlink, *to),
                Fifo(n) => (n, 0o644, &b""[..], EntryType::Fifo, ""),
            };
            h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            h.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
            h.set_entry_type(kind);
            h.set_mode(mode);
            h.set_size(data.len() as u64);
            h.set_cksum();
            tar.append(&h, data).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    pub fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn unpacked(data: &[u8]) -> (tempfile::TempDir, Result<Files, RuneLiteError>) {
        let dir = tempfile::tempdir().unwrap();
        let result = unpack(data, dir.path());
        (dir, result)
    }

    #[test]
    fn tar_and_zip_unpack_without_their_top_folder() {
        let tar = tar_gz(&[
            Dir("jre/"),
            File("jre/bin/java", 0o755, b"java"),
            File("jre/lib/a b", 0o600, b""),
            Link("jre/legal/x/LICENSE", "../y/LICENSE"),
        ]);
        let zip = zip_of(&[("jre/bin/java", b"java"), ("jre/lib/a b", b"")]);
        for data in [tar, zip] {
            let (dir, files) = unpacked(&data);
            let files = files.unwrap();
            assert_eq!(files.keys().collect::<Vec<_>>(), ["bin/java", "lib/a b"]);
            assert_eq!(fs::read(dir.path().join("bin/java")).unwrap(), b"java");
            // What was recorded is what a later check computes.
            assert_eq!(hash_folder(dir.path()).unwrap(), files);
        }
    }

    #[cfg(unix)]
    #[test]
    fn programs_stay_executable() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, files) = unpacked(&tar_gz(&[
            File("jre/bin/java", 0o700, b"java"),
            File("jre/lib/x", 0o666, b""),
        ]));
        files.unwrap();
        let mode = |p| {
            let meta = fs::metadata(dir.path().join(p)).unwrap();
            meta.permissions().mode() & 0o777
        };
        assert_eq!((mode("bin/java"), mode("lib/x")), (0o755, 0o644));
    }

    #[test]
    fn unsafe_names_are_refused_and_nothing_leaves_the_folder() {
        for bad in [
            "../evil",
            "jre/../../evil",
            "/evil",
            "jre//x",
            "jre/./x",
            "jre/a\\b",
            "jre/C:x",
            "jre/x.",
            "jre/x ",
            "jre/NUL",
            "jre/con.txt",
            "jre/\u{1b}x",
        ] {
            let outer = tempfile::tempdir().unwrap();
            let dest = outer.path().join("in");
            fs::create_dir(&dest).unwrap();
            for data in [tar_gz(&[File(bad, 0o644, b"x")]), zip_of(&[(bad, b"x")])] {
                assert!(
                    matches!(unpack(&data, &dest), Err(RuneLiteError::UnsafePath(_))),
                    "{bad:?}"
                );
            }
            assert_eq!(fs::read_dir(outer.path()).unwrap().count(), 1);
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
        }
    }

    #[test]
    fn links_repeats_and_odd_entries_are_refused() {
        for entries in [
            &[Link("jre/lib", "/etc")][..],
            &[Fifo("jre/x")],
            &[File("loose", 0o644, b"x")],
            &[File("jre/x", 0o644, b"1"), File("jre/x", 0o644, b"2")],
            &[File("jre/x", 0o644, b"1"), File("jre/x/y", 0o644, b"2")],
        ] {
            assert!(unpacked(&tar_gz(entries)).1.is_err());
        }
    }

    #[test]
    fn damaged_archives_are_errors() {
        let tar = tar_gz(&[File("jre/x", 0o644, &[7; 5000])]);
        for bad in [
            &b""[..],
            b"PK",
            b"PK\x03\x04junk",
            b"junk",
            &tar[..tar.len() / 2],
        ] {
            assert!(unpacked(bad).1.is_err());
        }
    }

    #[test]
    fn unpacked_size_is_limited() {
        let dir = tempfile::tempdir().unwrap();
        let mut out = Unpacker {
            dest: dir.path(),
            files: Files::new(),
            left: 10,
        };
        out.add("jre/a", false, &mut &[0; 10][..]).unwrap();
        assert!(matches!(
            out.add("jre/b", false, &mut &[0; 1][..]),
            Err(RuneLiteError::Archive(_))
        ));
    }
}
