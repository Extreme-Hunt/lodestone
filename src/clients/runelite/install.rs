//! Keeps one checked RuneLite and one checked Java in a folder.
//!
//! Every download goes to a new name and `installed.json` says which one
//! counts. Replacing that file is what makes an update take effect, so an
//! interrupted update changes nothing, and a RuneLite that is still running
//! keeps the files it was started with.

use std::cell::Cell;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use url::Url;

use super::RuneLiteError;
use super::archive::{Files, hash_file, hash_folder, unpack};
use super::release::{
    JAVA, RUNELITE, RUNELITE_RELEASE_URL, Release, java_url, latest_java, latest_runelite,
};
use crate::clients::Step;
use crate::clients::download::{DownloadError, Web, sha256_hex};
use crate::files::remove;
use crate::log;
use crate::platform::{self, JAVA_PROGRAM};

const RECORD: &str = "installed.json";
/// Where RuneLite was started up to 0.2.6.
const OLD_WORK_DIR: &str = "work";
const DAY: i64 = 24 * 60 * 60;
/// How long a replaced Java stays. A game that is left open on it still reads
/// parts of it from time to time.
const KEEP_JAVA: i64 = 14 * DAY;
const MAX_ANSWER: u64 = 4 * 1024 * 1024;
const MAX_JAR: u64 = 50 * 1024 * 1024;
const MAX_JAVA: u64 = 200 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Record {
    /// When the newest versions were last looked up.
    checked: i64,
    /// Not there when only another client needed Java.
    #[serde(default)]
    runelite: Option<Jar>,
    java: Java,
    /// When only the newest Java was last looked up.
    #[serde(default)]
    java_checked: i64,
    /// Where it was looked up, which differs per processor: someone may move to
    /// a new Mac. Older records don't tell.
    #[serde(default)]
    java_url: String,
    /// Replaced ones that a running game may still use.
    #[serde(default)]
    old_javas: Vec<OldJava>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct OldJava {
    name: String,
    replaced: i64,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Jar {
    /// Name in the folder.
    name: String,
    version: String,
    sha256: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Java {
    /// Name in the folder.
    name: String,
    /// Of the archive it came from.
    sha256: String,
    files: Files,
}

/// What is needed: RuneLite comes with Java.
#[derive(Clone, Copy, PartialEq)]
enum What {
    RuneLite,
    Java,
}

/// What for.
#[derive(Clone, Copy, PartialEq)]
enum When {
    /// A game is about to start: any copy that works will do.
    Start,
    /// Nobody waits for it. `at_once` looks also when it looked today.
    Ahead { at_once: bool },
}

/// Paths that were just checked and are ready to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub jar: PathBuf,
    pub java: PathBuf,
}

impl Record {
    fn read(dir: &Path) -> Option<Self> {
        let record: Self = serde_json::from_slice(&fs::read(dir.join(RECORD)).ok()?).ok()?;
        // The names become paths: accept only the kind Lodestone writes.
        let plain = |n: &str| {
            n.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
        };
        let is_jar = |jar: &Jar| jar.name.starts_with("runelite-") && plain(&jar.name);
        let ours = record.runelite.as_ref().is_none_or(is_jar)
            && record.java.name.starts_with("java-")
            && plain(&record.java.name);
        ours.then_some(record)
    }

    fn write(&self, dir: &Path) -> Result<(), RuneLiteError> {
        let json = serde_json::to_vec(self).map_err(std::io::Error::from)?;
        Ok(crate::files::replace(&dir.join(RECORD), &json)?)
    }

    /// The program.
    fn java(&self, dir: &Path) -> PathBuf {
        dir.join(&self.java.name).join(JAVA_PROGRAM)
    }

    /// Whether the last look for updates is less than a day ago.
    fn is_recent(&self, what: What, java_url: &str, now: i64) -> bool {
        // A clock that was set back must not postpone updates.
        let is_recent = |checked: i64| (0..DAY).contains(&(now - checked));
        self.java_url == java_url
            && (is_recent(self.checked) || (what == What::Java && is_recent(self.java_checked)))
    }
}

impl Jar {
    fn is_intact(&self, dir: &Path) -> bool {
        hash_file(&dir.join(&self.name)).is_ok_and(|h| h == self.sha256)
    }
}

impl Java {
    fn is_intact(&self, dir: &Path) -> bool {
        hash_folder(&dir.join(&self.name)).is_ok_and(|f| f == self.files)
    }
}

/// The version for display. Doesn't check anything.
pub fn version(dir: &Path) -> Option<String> {
    Some(Record::read(dir)?.runelite?.version)
}

/// Checks the installed files, and downloads what is missing, damaged or, at
/// most once a day, outdated. Without a connection the installed copy is
/// used, but only if it is intact.
pub fn ensure(
    web: &dyn Web,
    dir: &Path,
    now: i64,
    tell: &dyn Fn(Step),
) -> Result<Installed, RuneLiteError> {
    let record = look(
        web,
        dir,
        What::RuneLite,
        &java_url(),
        now,
        When::Start,
        tell,
    )?;
    let jar = record.runelite.as_ref();
    let jar = jar.ok_or(RuneLiteError::Malformed(RUNELITE))?;
    Ok(Installed {
        jar: dir.join(&jar.name),
        java: record.java(dir),
    })
}

/// The same before anybody starts it. Tells when there is no answer, also when
/// there is a copy that works.
pub fn update_ahead(
    web: &dyn Web,
    dir: &Path,
    at_once: bool,
    now: i64,
    tell: &dyn Fn(Step),
) -> Result<(), RuneLiteError> {
    let when = When::Ahead { at_once };
    look(web, dir, What::RuneLite, &java_url(), now, when, tell).map(drop)
}

/// The same for only Java, for other clients. Gives the program. RuneLite, if
/// it is there, stays as it is.
pub fn ensure_java(
    web: &dyn Web,
    dir: &Path,
    java_url: &str,
    now: i64,
    tell: &dyn Fn(Step),
) -> Result<PathBuf, RuneLiteError> {
    Ok(look(web, dir, What::Java, java_url, now, When::Start, tell)?.java(dir))
}

fn look(
    web: &dyn Web,
    dir: &Path,
    what: What,
    java_url: &str,
    now: i64,
    when: When,
    tell: &dyn Fn(Step),
) -> Result<Record, RuneLiteError> {
    let record = Record::read(dir);
    let jar = record.as_ref().and_then(|r| r.runelite.as_ref());
    // Nobody waits for a check of what isn't started.
    let good_jar = jar.filter(|j| what == What::Java || j.is_intact(dir));
    let good_java = record.as_ref().map(|r| &r.java);
    let good_java = good_java.filter(|j| j.is_intact(dir));
    let usable = record
        .as_ref()
        .filter(|_| good_java.is_some() && (what == What::Java || good_jar.is_some()));

    let may_wait = when != When::Ahead { at_once: true };
    if let Some(r) = usable.filter(|r| may_wait && r.is_recent(what, java_url, now)) {
        return Ok(r.clone());
    }
    let name = match what {
        What::RuneLite => RUNELITE,
        What::Java => JAVA,
    };
    if record.is_some() && (good_java.is_none() || good_jar != jar) {
        tell(Step::Note(format!(
            "{name}'s files were damaged or changed; downloading them again"
        )));
    }
    let known = Known {
        checked: record.as_ref().map_or(0, |r| r.checked),
        jar: good_jar,
        java: good_java,
        old_javas: record.as_ref().map_or(&[], |r| &r.old_javas),
    };
    match update(web, dir, what, java_url, now, known, tell) {
        Ok(new) => {
            // A game that is still running may use the previous version, so
            // that one stays until the next look for updates.
            remove_others(dir, &[Some(&new), usable]);
            Ok(new)
        }
        Err(e) => match usable {
            Some(r) => {
                remove_others(dir, &[usable]);
                if when != When::Start {
                    return Err(e);
                }
                log::note(&format!("updating {name}"), &e);
                tell(Step::Note(format!(
                    "Couldn't update {name} ({}); using the installed version",
                    e.reason()
                )));
                Ok(r.clone())
            }
            None => {
                // On a full disk, what this attempt left would block the next.
                // A record that is there but can't be read, perhaps only for a
                // moment, may name files that are still good.
                if record.is_some() || !dir.join(RECORD).exists() {
                    remove_others(dir, &[record.as_ref()]);
                }
                Err(e)
            }
        },
    }
}

/// What is there and doesn't need to be downloaded again.
struct Known<'a> {
    checked: i64,
    jar: Option<&'a Jar>,
    java: Option<&'a Java>,
    old_javas: &'a [OldJava],
}

fn update(
    web: &dyn Web,
    dir: &Path,
    what: What,
    java_url: &str,
    now: i64,
    known: Known,
    tell: &dyn Fn(Step),
) -> Result<Record, RuneLiteError> {
    let answer = |url: &str| -> Result<Vec<u8>, RuneLiteError> {
        let url = Url::parse(url).map_err(|_| DownloadError::BadUrl(url.into()))?;
        Ok(web.get(&url, MAX_ANSWER, &|_| {})?.body)
    };
    let new_jar = match what {
        What::RuneLite => Some(latest_runelite(&answer(RUNELITE_RELEASE_URL)?)?),
        What::Java => None,
    };
    // What isn't asked for stays as it is.
    let is_current = |j: &&Jar| new_jar.as_ref().is_none_or(|new| j.sha256 == new.sha256);
    let keep_jar = known.jar.filter(is_current);
    let new_jar = new_jar.filter(|_| keep_jar.is_none());
    let new_java = latest_java(&answer(java_url)?)?;
    let keep_java = known.java.filter(|j| j.sha256 == new_java.sha256);

    let total = new_jar.as_ref().map_or(0, |new| new.size) + keep_java.map_or(new_java.size, |_| 0);
    if new_jar.is_some() || keep_java.is_none() {
        tell(Step::Downloading { bytes: total });
    }
    let done = Cell::new(0);
    let fetch = |release: &Release, limit: u64, what| -> Result<Vec<u8>, RuneLiteError> {
        let before = done.get();
        let body = web
            .get(&release.url, limit, &|n| {
                done.set(before + n);
                tell(Step::Progress(
                    (done.get() as f32 / total.max(1) as f32).min(1.0),
                ));
            })?
            .body;
        if sha256_hex(&body) != release.sha256 {
            return Err(RuneLiteError::WrongChecksum(what));
        }
        Ok(body)
    };

    platform::create_private_dir(dir)?;
    let runelite = match new_jar {
        None => keep_jar.cloned(),
        Some(new_jar) => {
            let body = fetch(&new_jar, MAX_JAR, RUNELITE)?;
            let name = format!("runelite-{now}.jar");
            let mut file = new_file(&dir.join(&name))?;
            file.write_all(&body)?;
            file.sync_all()?;
            Some(Jar {
                name,
                version: new_jar.version,
                sha256: new_jar.sha256,
            })
        }
    };
    let java = match keep_java {
        Some(java) => java.clone(),
        None => {
            let body = fetch(&new_java, MAX_JAVA, JAVA)?;
            let name = format!("java-{now}");
            let folder = dir.join(&name);
            remove(&folder)?;
            fs::create_dir(&folder)?;
            let files = unpack(&body, &folder)?;
            Java {
                name,
                sha256: new_java.sha256,
                files,
            }
        }
    };
    let (checked, java_checked) = match what {
        What::RuneLite => (now, 0),
        What::Java => (known.checked, now),
    };
    let mut old_javas = known.old_javas.to_vec();
    old_javas.retain(|old| now - old.replaced < KEEP_JAVA);
    if let Some(old) = known.java.filter(|old| old.name != java.name) {
        old_javas.push(OldJava {
            name: old.name.clone(),
            replaced: now,
        });
    }
    let record = Record {
        checked,
        runelite,
        java,
        java_checked,
        java_url: java_url.to_owned(),
        old_javas,
    };
    if !record.java(dir).is_file() {
        return Err(RuneLiteError::Archive("no java program in it".into()));
    }
    record.write(dir)?;
    Ok(record)
}

fn new_file(path: &Path) -> std::io::Result<fs::File> {
    remove(path)?;
    platform::create_file(path, false)
}

/// Old versions and unfinished downloads. What a running game still uses may
/// not be removable; the next update tries again.
fn remove_others(dir: &Path, keep: &[Option<&Record>]) {
    let kept = |name: &str| {
        let mut records = keep.iter().flatten();
        records.any(|r| {
            r.runelite.as_ref().is_some_and(|jar| jar.name == name)
                || r.java.name == name
                || r.old_javas.iter().any(|old| old.name == name)
        })
    };
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let ours =
            name.starts_with("runelite-") || name.starts_with("java-") || name == OLD_WORK_DIR;
        if ours && !kept(&name) {
            let _ = remove(&entry.path());
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::RefCell;

    use super::super::archive::tests::{Entry, tar_gz};
    use super::super::release::tests::{JAR_URL, JAVA_URL, java_json, runelite_json};
    use super::*;
    use crate::clients::download::tests::FakeWeb;

    const NOW: i64 = 1_000_000;

    fn java_program() -> String {
        format!("jre/{JAVA_PROGRAM}")
    }

    fn java_archive(text: &[u8]) -> Vec<u8> {
        tar_gz(&[
            Entry::File(&java_program(), 0o755, text),
            Entry::File("jre/lib/modules", 0o644, b"modules"),
        ])
    }

    fn publish(web: &FakeWeb, version: &str, jar: &[u8], java: &[u8]) {
        let java = java_archive(java);
        let answer = runelite_json(&sha256_hex(jar), jar.len(), version);
        web.set(RUNELITE_RELEASE_URL, answer.to_string());
        web.set(
            &java_url(),
            java_json(&sha256_hex(&java), java.len()).to_string(),
        );
        web.set(JAR_URL, jar);
        web.set(JAVA_URL, java);
    }

    pub fn published() -> FakeWeb {
        let web = FakeWeb::default();
        publish(&web, "1.0", b"jar 1", b"java 1");
        web
    }

    pub fn only_java() -> FakeWeb {
        let web = published();
        for url in [RUNELITE_RELEASE_URL, JAR_URL] {
            web.set(url, "gone");
        }
        web
    }

    struct Setup {
        web: FakeWeb,
        dir: tempfile::TempDir,
        steps: RefCell<Vec<Step>>,
    }

    impl Setup {
        fn new() -> Self {
            Self {
                web: published(),
                dir: tempfile::tempdir().unwrap(),
                steps: RefCell::default(),
            }
        }

        fn ensure(&self, now: i64) -> Result<Installed, RuneLiteError> {
            self.steps.borrow_mut().clear();
            self.web.take_calls();
            ensure(&self.web, self.dir.path(), now, &|s| {
                self.steps.borrow_mut().push(s)
            })
        }

        fn update_ahead(&self, at_once: bool, now: i64) -> Result<(), RuneLiteError> {
            self.web.take_calls();
            update_ahead(&self.web, self.dir.path(), at_once, now, &|_| {})
        }

        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(self.dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }

        fn notes(&self) -> usize {
            let steps = self.steps.borrow();
            steps.iter().filter(|s| matches!(s, Step::Note(_))).count()
        }
    }

    #[test]
    fn ahead_of_time_it_looks_once_a_day_or_when_told() {
        let s = Setup::new();
        s.ensure(NOW).unwrap();
        publish(&s.web, "2.0", b"jar 2", b"java 1");
        s.update_ahead(false, NOW + 1).unwrap();
        assert!(s.web.take_calls().is_empty());
        s.update_ahead(true, NOW + 1).unwrap();
        assert_eq!(version(s.dir.path()).as_deref(), Some("2.0"));
        // Play has nothing left to do.
        s.ensure(NOW + 2).unwrap();
        assert!(s.web.take_calls().is_empty());
        // Nobody would know otherwise.
        s.web.go_offline();
        assert!(s.update_ahead(false, NOW + DAY + 1).is_err());
        assert!(s.ensure(NOW + DAY + 1).is_ok());
    }

    #[test]
    fn first_install_then_no_network_for_a_day() {
        let s = Setup::new();
        let got = s.ensure(NOW).unwrap();
        assert_eq!(fs::read(&got.jar).unwrap(), b"jar 1");
        assert_eq!(fs::read(&got.java).unwrap(), b"java 1");
        assert_eq!(version(s.dir.path()).as_deref(), Some("1.0"));
        assert_eq!(s.notes(), 0);
        let steps = s.steps.borrow().clone();
        assert!(matches!(steps[0], Step::Downloading { bytes } if bytes > 5));
        assert_eq!(steps.last(), Some(&Step::Progress(1.0)));

        assert_eq!(s.ensure(NOW + DAY - 1).unwrap(), got);
        assert!(s.web.take_calls().is_empty());
        // After a day it looks again, and downloads nothing new.
        assert_eq!(s.ensure(NOW + DAY).unwrap(), got);
        assert_eq!(s.web.take_calls().len(), 2);
        assert!(s.steps.borrow().is_empty());
        s.ensure(NOW + DAY + 5).unwrap();
        assert!(s.web.take_calls().is_empty(), "the look was recorded");
        // The clock was set back: look again.
        s.ensure(NOW).unwrap();
        assert_eq!(s.web.take_calls().len(), 2);
    }

    #[test]
    fn update_replaces_only_what_changed() {
        let s = Setup::new();
        let old = s.ensure(NOW).unwrap();
        publish(&s.web, "1.1", b"jar 2", b"java 1");
        let new = s.ensure(NOW + DAY).unwrap();
        assert_eq!(fs::read(&new.jar).unwrap(), b"jar 2");
        assert_eq!(new.java, old.java);
        assert_eq!(version(s.dir.path()).as_deref(), Some("1.1"));
        assert!(old.jar.exists(), "a running game may still use it");
        s.ensure(NOW + 2 * DAY).unwrap();
        assert!(!old.jar.exists());
        assert_eq!(s.names().len(), 3, "{:?}", s.names());
    }

    #[test]
    fn a_replaced_java_stays_for_a_game_that_is_left_open() {
        let s = Setup::new();
        let old = s.ensure(NOW).unwrap();
        publish(&s.web, "1.0", b"jar 1", b"java 2");
        let new = s.ensure(NOW + DAY).unwrap();
        assert_ne!(new.java, old.java);
        for day in 2..=10 {
            s.ensure(NOW + day * DAY).unwrap();
            assert!(old.java.exists(), "after {day} days");
        }
        for day in 11..=20 {
            s.ensure(NOW + day * DAY).unwrap();
        }
        assert!(!old.java.exists());
    }

    #[test]
    fn failed_update_keeps_the_installed_version() {
        let s = Setup::new();
        let got = s.ensure(NOW).unwrap();
        s.web.go_offline();
        assert_eq!(s.ensure(NOW + DAY).unwrap(), got);
        assert_eq!(s.notes(), 1);
        // The new file doesn't match what GitHub says about it.
        publish(&s.web, "1.1", b"jar 2", b"java 1");
        s.web.set(JAR_URL, "tampered");
        assert_eq!(s.ensure(NOW + DAY).unwrap(), got);
        assert_eq!(version(s.dir.path()).as_deref(), Some("1.0"));
    }

    #[test]
    fn wrong_checksum_stops_a_first_install() {
        for url in [JAR_URL, JAVA_URL] {
            let s = Setup::new();
            s.web.set(url, "tampered");
            assert!(matches!(
                s.ensure(NOW),
                Err(RuneLiteError::WrongChecksum(_))
            ));
            assert_eq!(version(s.dir.path()), None);
            assert!(s.names().is_empty(), "{:?}", s.names());
        }
    }

    #[test]
    fn java_without_a_java_program_is_refused() {
        let s = Setup::new();
        let empty = tar_gz(&[Entry::File("jre/readme", 0o644, b"x")]);
        s.web.set(
            &java_url(),
            java_json(&sha256_hex(&empty), empty.len()).to_string(),
        );
        s.web.set(JAVA_URL, empty);
        assert!(s.ensure(NOW).is_err());
    }

    impl Setup {
        fn java(&self, now: i64) -> Result<PathBuf, RuneLiteError> {
            self.steps.borrow_mut().clear();
            self.web.take_calls();
            let tell = |s| self.steps.borrow_mut().push(s);
            ensure_java(&self.web, self.dir.path(), &java_url(), now, &tell)
        }
    }

    #[test]
    fn on_a_computer_with_another_processor_java_is_looked_up_at_once() {
        let s = Setup::new();
        s.java(NOW).unwrap();
        let body = java_archive(b"other java");
        let other = "https://api.adoptium.net/other";
        let answer = java_json(&sha256_hex(&body), body.len()).to_string();
        s.web.set(other, answer);
        s.web.set(JAVA_URL, body);
        let java = ensure_java(&s.web, s.dir.path(), other, NOW + 1, &|_| {}).unwrap();
        assert_eq!(fs::read(java).unwrap(), b"other java");
    }

    #[test]
    fn java_comes_without_runelite_and_runelite_then_uses_it() {
        let s = Setup::new();
        let java = s.java(NOW).unwrap();
        assert_eq!(fs::read(&java).unwrap(), b"java 1");
        assert_eq!(version(s.dir.path()), None);
        assert_eq!(s.names().len(), 2, "{:?}", s.names());
        s.java(NOW + 1).unwrap();
        assert!(s.web.take_calls().is_empty(), "only once a day");
        // RuneLite isn't damaged, just not there yet.
        let got = s.ensure(NOW + 1).unwrap();
        assert_eq!((got.java, s.notes()), (java, 0));
        assert_eq!(fs::read(&got.jar).unwrap(), b"jar 1");
    }

    #[test]
    fn a_look_for_java_leaves_runelite_and_its_next_look_alone() {
        let s = Setup::new();
        let got = s.ensure(NOW).unwrap();
        // RuneLite's look counts for Java too.
        s.java(NOW + 1).unwrap();
        assert!(s.web.take_calls().is_empty());
        publish(&s.web, "1.1", b"jar 2", b"java 2");
        let java = s.java(NOW + DAY).unwrap();
        assert_eq!(fs::read(&java).unwrap(), b"java 2");
        assert_eq!(fs::read(&got.jar).unwrap(), b"jar 1");
        assert_eq!(version(s.dir.path()).as_deref(), Some("1.0"));
        let new = s.ensure(NOW + DAY + 1).unwrap();
        assert_eq!(fs::read(&new.jar).unwrap(), b"jar 2");
        assert_eq!(new.java, java);
    }

    #[test]
    fn a_java_that_a_running_game_may_use_stays_through_other_looks() {
        let s = Setup::new();
        s.ensure(NOW).unwrap();
        let running = s.ensure(NOW + DAY - 60).unwrap();
        publish(&s.web, "1.0", b"jar 1", b"java 2");
        s.java(NOW + DAY + 60).unwrap();
        // RuneLite's own look, and more after it.
        for (at, java) in [(120, "java 2"), (DAY - 60, "java 3")] {
            publish(&s.web, "1.0", b"jar 1", java.as_bytes());
            s.ensure(NOW + DAY + at).unwrap();
            s.java(NOW + DAY + at).unwrap();
            assert!(running.java.exists(), "{at}");
        }
        for days in [17, 32, 33] {
            s.ensure(NOW + days * DAY).unwrap();
        }
        assert!(!running.java.exists());
        assert_eq!(s.names().len(), 3, "{:?}", s.names());
    }

    #[test]
    fn a_clock_that_was_set_back_costs_one_look_for_java() {
        let s = Setup::new();
        s.ensure(NOW + 9 * DAY).unwrap();
        s.java(NOW).unwrap();
        assert!(!s.web.take_calls().is_empty());
        s.java(NOW + 1).unwrap();
        assert!(s.web.take_calls().is_empty());
    }

    #[test]
    fn the_record_of_an_older_lodestone_still_counts() {
        let s = Setup::new();
        let got = s.ensure(NOW).unwrap();
        let path = s.dir.path().join(RECORD);
        let mut old: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        old.as_object_mut().unwrap().remove("java_checked");
        fs::write(&path, old.to_string()).unwrap();
        assert_eq!(s.ensure(NOW + 1).unwrap(), got);
        assert!(s.web.take_calls().is_empty());
        assert_eq!(s.java(NOW + 1).unwrap(), got.java);
    }

    type Damage = fn(&Path, &Installed);

    #[test]
    fn any_change_is_repaired_online_and_refused_offline() {
        let changes: [(&str, Damage); 6] = [
            ("changed jar", |_, i| fs::write(&i.jar, "x").unwrap()),
            ("missing jar", |_, i| fs::remove_file(&i.jar).unwrap()),
            ("changed java", |_, i| fs::write(&i.java, "x").unwrap()),
            ("missing java", |_, i| fs::remove_file(&i.java).unwrap()),
            ("extra file", |_, i| {
                fs::write(i.java.with_file_name("extra.dll"), "x").unwrap()
            }),
            ("damaged record", |d, _| {
                fs::write(d.join(RECORD), "{").unwrap()
            }),
        ];
        for (what, change) in changes {
            let s = Setup::new();
            let got = s.ensure(NOW).unwrap();
            change(s.dir.path(), &got);
            let answers = s.web.replies.lock().unwrap().clone();
            s.web.go_offline();
            assert!(s.ensure(NOW + 1).is_err(), "{what}");
            *s.web.replies.lock().unwrap() = answers;
            let fixed = s.ensure(NOW + 1).unwrap();
            assert_eq!(fs::read(&fixed.jar).unwrap(), b"jar 1", "{what}");
            assert_eq!(fs::read(&fixed.java).unwrap(), b"java 1", "{what}");
            assert_eq!(s.names().len(), 3, "{what}: {:?}", s.names());
        }
    }

    #[test]
    fn failing_with_an_unreadable_record_keeps_the_files() {
        let s = Setup::new();
        let got = s.ensure(NOW).unwrap();
        let record = s.dir.path().join(RECORD);
        let good = fs::read(&record).unwrap();
        fs::write(&record, "{").unwrap();
        s.web.go_offline();
        assert!(s.ensure(NOW + 1).is_err());
        fs::write(&record, good).unwrap();
        assert_eq!(s.ensure(NOW + 1).unwrap(), got);
    }

    #[test]
    fn record_naming_another_place_is_ignored() {
        let s = Setup::new();
        s.ensure(NOW).unwrap();
        let path = s.dir.path().join(RECORD);
        let good = fs::read_to_string(&path).unwrap();
        for bad in ["../runelite-1.jar", "runelite-1/../../x", "elsewhere.jar"] {
            let changed = good.replace(&format!("runelite-{NOW}.jar"), bad);
            assert_ne!(changed, good);
            fs::write(&path, changed).unwrap();
            assert!(Record::read(s.dir.path()).is_none(), "{bad}");
        }
    }

    #[test]
    #[ignore = "downloads ~50 MB from GitHub"]
    fn live_download_runs() {
        let dir = tempfile::tempdir().unwrap();
        let web = crate::clients::download::HttpWeb::new();
        let got = ensure(&web, dir.path(), NOW, &|_| {}).unwrap();
        let out = std::process::Command::new(&got.java)
            .arg("-version")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && text.contains("Temurin"), "{text}");
        // Running it changes nothing that the check would trip over.
        assert_eq!(ensure(&web, dir.path(), NOW, &|_| {}).unwrap(), got);
    }
}
