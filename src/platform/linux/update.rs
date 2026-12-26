//! Updating the .deb with the system's own package manager, and the .tar.gz
//! with the script that is in it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use crate::update::{Update, UpdateError, Way};

/// Runs as root: checks the signature itself and installs the file. In the .deb, with
/// the text of the password question (packaging/linux).
const INSTALL: &str = "/usr/lib/lodestone/install-update";
const PKEXEC: &str = "/usr/bin/pkexec";

/// `exe` is this program. Only for where our own packages put it.
pub fn way(exe: &Path) -> Option<Box<dyn Way>> {
    let home = std::env::home_dir().unwrap_or_default();
    if exe == Path::new("/usr/bin/lodestone") {
        let there = [INSTALL, PKEXEC]
            .iter()
            .all(|path| Path::new(path).exists());
        return there.then(|| Box::new(Deb) as Box<dyn Way>);
    }
    (exe == home.join(".local/bin/lodestone")).then(|| Box::new(Archive) as Box<dyn Way>)
}

struct Deb;

impl Way for Deb {
    fn file(&self) -> &'static str {
        "linux-amd64.deb"
    }

    fn install(&self, update: &Update) -> Result<(), UpdateError> {
        let done = Command::new(PKEXEC)
            .arg(INSTALL)
            .arg(&update.file)
            .arg(&update.list)
            .stdin(Stdio::null())
            .output()?;
        deb_result(&done)
    }
}

fn deb_result(done: &Output) -> Result<(), UpdateError> {
    // The first two are pkexec's own.
    match done.status.code() {
        Some(126) => Err(UpdateError::Install("it was cancelled".into())),
        Some(127) => Err(UpdateError::Install(
            "your system gave no permission to install it".into(),
        )),
        _ => script_result(done),
    }
}

fn script_result(done: &Output) -> Result<(), UpdateError> {
    if done.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&done.stderr);
    let mut lines = said.lines().map(str::trim).filter(|line| !line.is_empty());
    let why = lines
        .clone()
        .find_map(|line| line.strip_prefix("error: ").or(line.strip_prefix("E: ")))
        .or_else(|| lines.next_back())
        .unwrap_or("the installation stopped halfway");
    Err(UpdateError::Install(why.to_owned()))
}

struct Archive;

impl Way for Archive {
    fn file(&self) -> &'static str {
        "linux-x86_64.tar.gz"
    }

    fn install(&self, update: &Update) -> Result<(), UpdateError> {
        let script = unpack(update)?;
        let done = Command::new(script).stdin(Stdio::null()).output()?;
        script_result(&done)
    }
}

/// Returns the install script, next to the new program.
fn unpack(update: &Update) -> Result<PathBuf, UpdateError> {
    let to = update.file.with_extension("unpacked");
    let file = std::fs::File::open(&update.file)?;
    tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(&to)?;
    let name = format!("lodestone-{}-linux-x86_64", update.version);
    Ok(to.join(name).join("install.sh"))
}

/// The last thing that Lodestone does. `exe` is this program.
pub fn reopen(exe: &Path, _: &Update) -> std::io::Result<()> {
    let mut lodestone = Command::new(exe);
    lodestone
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    super::detach(&mut lodestone);
    lodestone.spawn().map(drop)
}

/// Only Windows needs a second program for this.
pub fn finish(_: &[std::ffi::OsString]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::ExitStatus;

    use super::*;
    use crate::feeds::update::Version;

    fn output(code: i32, stderr: &str) -> Output {
        Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: vec![],
            stderr: stderr.into(),
        }
    }

    #[test]
    fn only_our_own_packages_can_be_replaced() {
        for exe in ["/opt/lodestone", "/src/target/release/lodestone", ""] {
            assert!(way(Path::new(exe)).is_none(), "{exe}");
        }
        let home = std::env::home_dir().unwrap();
        let way = way(&home.join(".local/bin/lodestone")).unwrap();
        assert_eq!(way.file(), "linux-x86_64.tar.gz");
    }

    #[test]
    fn what_went_wrong_is_told() {
        let why = |done: Output| deb_result(&done).unwrap_err().to_string();
        assert!(deb_result(&output(0, "warning: x")).is_ok());
        assert_eq!(why(output(126, "")), "it was cancelled");
        assert!(why(output(127, "")).contains("permission"));
        assert_eq!(why(output(100, "W: a\nE: no room\nE: b\n")), "no room");
        assert_eq!(
            why(output(1, "error: missing libraries\nmore")),
            "missing libraries"
        );
        assert_eq!(why(output(1, "one\ntwo\n")), "two");
        assert!(why(output(1, "")).contains("halfway"));
    }

    #[test]
    fn the_script_of_the_new_version_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let version = Version::this();
        let file = dir.path().join("new.tar.gz");
        let gz = flate2::write::GzEncoder::new(
            std::fs::File::create(&file).unwrap(),
            flate2::Compression::fast(),
        );
        let mut tar = tar::Builder::new(gz);
        let text = b"#!/bin/sh\necho error: it ran >&2\nexit 1\n";
        let mut header = tar::Header::new_gnu();
        header.set_size(text.len() as u64);
        header.set_mode(0o755);
        let name = format!("lodestone-{version}-linux-x86_64/install.sh");
        tar.append_data(&mut header, name, text.as_slice()).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
        let update = Update {
            version,
            file,
            sha256: String::new(),
            list: PathBuf::new(),
        };
        let why = Archive.install(&update).unwrap_err();
        assert_eq!(why.to_string(), "it ran");
    }
}
