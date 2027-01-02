//! The official RuneLite.app, from which the copies are made.
//!
//! It comes from the .dmg of RuneLite's release and is never started itself:
//! RuneLite changes a file of its own app, and macOS refuses a copy of an app
//! that was changed.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use url::Url;

use super::copies::put_in_place;
use super::disk::{Disk, run};
use crate::clients::Step;
use crate::clients::download::{DownloadError, Web, sha256_hex};
use crate::clients::runelite::RuneLiteError;
use crate::clients::runelite::release::{RUNELITE, RUNELITE_RELEASE_URL, latest_runelite_file};
use crate::files::{remove, replace};
use crate::verify::VerifyError;
use crate::{log, platform};

pub const APP: &str = "RuneLite.app";
const RECORD: &str = "installed.json";
const DAY: i64 = 24 * 60 * 60;
const MAX_ANSWER: u64 = 4 * 1024 * 1024;
const MAX_DMG: u64 = 100 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Record {
    /// When the newest version was last looked up.
    checked: i64,
    version: String,
    /// Of the .dmg it came from.
    sha256: String,
    /// For which processor. Someone may move to a new Mac. Older records don't
    /// tell.
    #[serde(default)]
    is_arm: Option<bool>,
}

impl Record {
    fn read(dir: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(dir.join(RECORD)).ok()?).ok()
    }

    fn write(&self, dir: &Path) -> Result<(), RuneLiteError> {
        let json = serde_json::to_vec(self).map_err(std::io::Error::from)?;
        Ok(replace(&dir.join(RECORD), &json)?)
    }
}

/// For display. Doesn't check anything.
pub fn installed_version(dir: &Path) -> Option<String> {
    Record::read(dir).map(|r| r.version)
}

pub fn original(dir: &Path) -> PathBuf {
    dir.join("original").join(APP)
}

/// Whether this Mac has Apple's own processor, also when Lodestone runs as a
/// program for Intel.
pub fn is_arm() -> bool {
    Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.optional.arm64"])
        .output()
        .is_ok_and(|o| o.stdout.trim_ascii() == b"1")
}

fn file_for(is_arm: bool) -> &'static str {
    if is_arm {
        "RuneLite-aarch64.dmg"
    } else {
        "RuneLite-x64.dmg"
    }
}

pub struct Getting<'a> {
    pub web: &'a dyn Web,
    pub dir: &'a Path,
    pub check: fn(&Path) -> Result<(), VerifyError>,
    pub is_arm: bool,
}

impl Getting<'_> {
    /// The checked original. Downloads it when it is missing, damaged or, at
    /// most once a day, outdated.
    pub fn ensure(&self, now: i64, tell: &dyn Fn(Step)) -> Result<PathBuf, RuneLiteError> {
        let original = original(self.dir);
        let is_usable = (self.check)(&original).is_ok();
        match self.look(now, is_usable, true, tell) {
            Ok(()) => Ok(original),
            Err(e) if is_usable => {
                log::note("updating RuneLite", &e);
                tell(Step::Note(format!(
                    "Couldn't update RuneLite ({}); using the installed version",
                    e.reason()
                )));
                Ok(original)
            }
            Err(e) => Err(e),
        }
    }

    /// The same before anybody starts it. Tells when there is no answer, also
    /// when there is a copy that works.
    pub fn update_ahead(
        &self,
        at_once: bool,
        now: i64,
        tell: &dyn Fn(Step),
    ) -> Result<(), RuneLiteError> {
        let is_usable = (self.check)(&original(self.dir)).is_ok();
        self.look(now, is_usable, !at_once, tell)
    }

    /// `may_wait` when it looked less than a day ago.
    fn look(
        &self,
        now: i64,
        is_usable: bool,
        may_wait: bool,
        tell: &dyn Fn(Step),
    ) -> Result<(), RuneLiteError> {
        let record = Record::read(self.dir);
        // A clock that was set back must not postpone updates.
        let is_recent =
            |r: &Record| r.is_arm == Some(self.is_arm) && (0..DAY).contains(&(now - r.checked));
        if is_usable && may_wait && record.as_ref().is_some_and(is_recent) {
            return Ok(());
        }
        if !is_usable && original(self.dir).exists() {
            tell(Step::Note(
                "RuneLite's files were damaged or changed; downloading them again".into(),
            ));
        }
        let known = record.filter(|_| is_usable);
        self.update(now, known, tell)
    }

    /// The record is written last, so an interrupted update is done again.
    fn update(
        &self,
        now: i64,
        known: Option<Record>,
        tell: &dyn Fn(Step),
    ) -> Result<(), RuneLiteError> {
        let url = Url::parse(RUNELITE_RELEASE_URL)
            .map_err(|_| DownloadError::BadUrl(RUNELITE_RELEASE_URL.into()))?;
        let answer = self.web.get(&url, MAX_ANSWER, &|_| {})?.body;
        let release = latest_runelite_file(&answer, file_for(self.is_arm))?;
        if known.is_none_or(|r| r.sha256 != release.sha256) {
            tell(Step::Downloading {
                bytes: release.size,
            });
            let progress = |n: u64| {
                let part = n as f32 / release.size.max(1) as f32;
                tell(Step::Progress(part.min(1.0)));
            };
            let dmg = self.web.get(&release.url, MAX_DMG, &progress)?.body;
            if sha256_hex(&dmg) != release.sha256 {
                return Err(RuneLiteError::WrongChecksum(RUNELITE));
            }
            self.install(&dmg)?;
        }
        let record = Record {
            checked: now,
            version: release.version,
            sha256: release.sha256,
            is_arm: Some(self.is_arm),
        };
        record.write(self.dir)
    }

    fn install(&self, dmg: &[u8]) -> Result<(), RuneLiteError> {
        let original = original(self.dir);
        let new = original.with_file_name(format!(".new-{APP}"));
        let (file, opened) = (self.dir.join("new.dmg"), self.dir.join("new.disk"));
        platform::create_private_dir(self.dir)?;
        platform::create_private_dir(&self.dir.join("original"))?;
        let installed = (|| {
            remove(&new)?;
            std::fs::write(&file, dmg)?;
            let disk = Disk::open(&file)?;
            let mut copy = Command::new("/usr/bin/ditto");
            run(copy.arg(disk.path().join(APP)).arg(&new))?;
            (self.check)(&new)?;
            Ok(put_in_place(&new, &original)?)
        })();
        for left in [&new, &file, &opened] {
            let _ = remove(left);
        }
        installed
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::cell::RefCell;
    use std::sync::OnceLock;

    use serde_json::json;

    use super::*;
    use crate::clients::download::tests::FakeWeb;
    use crate::clients::runelite::release::tests::runelite_json;
    use crate::platform::macos::copies::tests::signature;
    use crate::platform::macos::update::tests::{app, dmg};

    const NOW: i64 = 1_000_000;
    pub const DMG_URL: &str =
        "https://github.com/runelite/launcher/releases/download/2.8.1/RuneLite-aarch64.dmg";

    /// A .dmg with a RuneLite.app that says `text`.
    fn image(text: &str) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let (source, file) = (dir.path().join("source"), dir.path().join("a.dmg"));
        app(&source.join("RuneLite.app"), text);
        dmg(&source, &file);
        std::fs::read(file).unwrap()
    }

    /// The same file for both processors.
    pub fn publish(web: &FakeWeb, version: &str, image: &[u8]) {
        let mut answer = runelite_json(&"0".repeat(64), 1, version);
        for name in ["RuneLite-aarch64.dmg", "RuneLite-x64.dmg"] {
            let asset = json!({"name": name, "size": image.len(),
                "digest": format!("sha256:{}", sha256_hex(image)), "browser_download_url": DMG_URL});
            answer["assets"].as_array_mut().unwrap().push(asset);
        }
        web.set(RUNELITE_RELEASE_URL, answer.to_string());
        web.set(DMG_URL, image);
    }

    pub fn first() -> &'static [u8] {
        static IMAGE: OnceLock<Vec<u8>> = OnceLock::new();
        IMAGE.get_or_init(|| image("first"))
    }

    struct Setup {
        web: FakeWeb,
        dir: tempfile::TempDir,
        steps: RefCell<Vec<Step>>,
        check: fn(&Path) -> Result<(), VerifyError>,
    }

    impl Setup {
        fn new() -> Self {
            let s = Self {
                web: FakeWeb::default(),
                dir: tempfile::tempdir().unwrap(),
                steps: RefCell::default(),
                check: signature,
            };
            s.publish("2.8.1", first());
            s
        }

        fn publish(&self, version: &str, image: &[u8]) {
            publish(&self.web, version, image);
        }

        fn home(&self) -> PathBuf {
            self.dir.path().join("runelite")
        }

        fn ensure(&self, now: i64) -> Result<PathBuf, RuneLiteError> {
            self.steps.borrow_mut().clear();
            self.web.take_calls();
            let getting = Getting {
                web: &self.web,
                dir: &self.home(),
                check: self.check,
                is_arm: true,
            };
            getting.ensure(now, &|s| self.steps.borrow_mut().push(s))
        }

        fn notes(&self) -> Vec<String> {
            let note = |s: &Step| match s {
                Step::Note(text) => Some(text.clone()),
                _ => None,
            };
            self.steps.borrow().iter().filter_map(note).collect()
        }

        fn names(&self, folder: &str) -> Vec<String> {
            let mut names: Vec<_> = std::fs::read_dir(self.home().join(folder))
                .into_iter()
                .flatten()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    fn says(app: &Path) -> String {
        std::fs::read_to_string(app.join("Contents/Resources/text")).unwrap()
    }

    #[test]
    fn each_processor_gets_its_own_dmg() {
        assert_eq!(file_for(true), "RuneLite-aarch64.dmg");
        assert_eq!(file_for(false), "RuneLite-x64.dmg");
        if cfg!(target_arch = "aarch64") {
            assert!(is_arm());
        }
    }

    #[test]
    fn the_first_time_it_is_downloaded_with_progress() {
        let s = Setup::new();
        let got = s.ensure(NOW).unwrap();
        assert_eq!(got, s.home().join("original/RuneLite.app"));
        assert_eq!(says(&got), "first");
        assert_eq!(installed_version(&s.home()).as_deref(), Some("2.8.1"));
        let bytes = first().len() as u64;
        let steps = s.steps.borrow().clone();
        assert_eq!(steps.first(), Some(&Step::Downloading { bytes }));
        assert_eq!(steps.last(), Some(&Step::Progress(1.0)));
        assert_eq!(s.names(""), ["installed.json", "original"]);
        assert_eq!(s.names("original"), ["RuneLite.app"]);
    }

    #[test]
    fn within_a_day_nothing_is_asked() {
        let s = Setup::new();
        s.ensure(NOW).unwrap();
        s.ensure(NOW + DAY - 1).unwrap();
        assert!(s.web.take_calls().is_empty());
        // After a day it looks again, and downloads nothing new.
        s.ensure(NOW + DAY).unwrap();
        assert_eq!(s.web.take_calls().len(), 1);
        s.ensure(NOW + DAY + 5).unwrap();
        assert!(s.web.take_calls().is_empty(), "the look was recorded");
        // The clock was set back: look again.
        s.ensure(NOW).unwrap();
        assert_eq!(s.web.take_calls().len(), 1);
    }

    #[test]
    fn on_a_mac_with_another_processor_it_looks_at_once() {
        let s = Setup::new();
        s.ensure(NOW).unwrap();
        s.web.take_calls();
        for (is_arm, looks) in [(true, 0), (false, 1), (false, 0), (true, 1)] {
            let getting = Getting {
                web: &s.web,
                dir: &s.home(),
                check: s.check,
                is_arm,
            };
            getting.ensure(NOW + 1, &|_| {}).unwrap();
            assert_eq!(s.web.take_calls().len(), looks, "{is_arm}");
        }
    }

    #[test]
    fn ahead_of_time_it_looks_once_a_day_or_when_told() {
        let s = Setup::new();
        s.ensure(NOW).unwrap();
        let update = |at_once, now| {
            s.web.take_calls();
            let getting = Getting {
                web: &s.web,
                dir: &s.home(),
                check: s.check,
                is_arm: true,
            };
            getting.update_ahead(at_once, now, &|_| {})
        };
        update(false, NOW + 1).unwrap();
        assert!(s.web.take_calls().is_empty());
        update(true, NOW + 1).unwrap();
        assert_eq!(s.web.take_calls().len(), 1);
        // Nobody would know otherwise.
        s.web.go_offline();
        assert!(update(false, NOW + 1 + DAY).is_err());
        assert!(s.ensure(NOW + 1 + DAY).is_ok());
    }

    #[test]
    fn a_wrong_checksum_leaves_nothing() {
        let s = Setup::new();
        s.web.set(DMG_URL, "something else");
        let refused = s.ensure(NOW);
        assert!(matches!(refused, Err(RuneLiteError::WrongChecksum(_))));
        assert!(s.names("").is_empty());
        assert_eq!(installed_version(&s.home()), None);
    }

    #[test]
    fn a_wrong_signature_leaves_nothing() {
        let mut s = Setup::new();
        s.check = |app| {
            Err(VerifyError::BadSignature {
                app: app.into(),
                detail: "test".into(),
            })
        };
        let refused = s.ensure(NOW);
        assert!(matches!(refused, Err(RuneLiteError::Options(_))));
        assert!(s.names("original").is_empty());
        assert_eq!(s.names(""), ["original"]);
    }

    #[test]
    fn a_newer_release_takes_its_place() {
        let s = Setup::new();
        s.ensure(NOW).unwrap();
        s.publish("2.8.2", &image("second"));
        assert_eq!(says(&s.ensure(NOW + DAY).unwrap()), "second");
        assert_eq!(installed_version(&s.home()).as_deref(), Some("2.8.2"));
        assert_eq!(s.names("original"), ["RuneLite.app"]);
    }

    #[test]
    fn without_internet_the_installed_one_is_used_with_a_note() {
        let s = Setup::new();
        s.web.go_offline();
        let failed = s.ensure(NOW);
        assert!(matches!(failed, Err(RuneLiteError::Download(_))));
        s.publish("2.8.1", first());
        s.ensure(NOW).unwrap();
        s.web.go_offline();
        assert_eq!(says(&s.ensure(NOW + DAY).unwrap()), "first");
        let note = "Couldn't update RuneLite (network problem); using the installed version";
        assert_eq!(s.notes(), [note]);
    }

    #[test]
    fn a_release_without_a_dmg_for_this_mac_uses_the_installed_one() {
        let s = Setup::new();
        s.ensure(NOW).unwrap();
        let answer = runelite_json(&"0".repeat(64), 1, "2.9.0").to_string();
        s.web.set(RUNELITE_RELEASE_URL, answer);
        assert_eq!(says(&s.ensure(NOW + DAY).unwrap()), "first");
        assert_eq!(s.notes().len(), 1);
        assert_eq!(installed_version(&s.home()).as_deref(), Some("2.8.1"));
    }

    #[test]
    fn a_damaged_original_is_downloaded_again() {
        let s = Setup::new();
        let original = s.ensure(NOW).unwrap();
        std::fs::write(original.join("Contents/Resources/text"), "changed").unwrap();
        assert_eq!(says(&s.ensure(NOW + 5).unwrap()), "first");
        let note = "RuneLite's files were damaged or changed; downloading them again";
        assert_eq!(s.notes(), [note]);
    }
}
