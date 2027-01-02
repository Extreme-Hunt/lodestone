//! What a game prints, one file for each start, for when it stops by itself.
//! The game writes to the file itself, so that it can go on when Lodestone
//! closes. No login stays in one, and none leaves this module.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::Client;
use super::download::sha256_hex;
use super::launch::LaunchIdentity;
use crate::secret::Secret;
use crate::{files, log, platform};

/// How many starts are kept.
const KEPT: usize = 10;
const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// The end of a log is enough to look at.
const SHOWN_BYTES: u64 = 1024 * 1024;
/// Java's report goes on with everything about the computer.
const REPORT_BYTES: u64 = 4 * 1024;
/// Java writes its report right before it ends.
const REPORT_AGE: Duration = Duration::from_secs(20);
const LIST: &str = "starts.json";
const HIDDEN: &str = "<hidden>";

/// Why a game stopped, when its log leaves no doubt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cause {
    OutOfMemory,
    NoGraphicsCard,
    GraphicsDriver,
    Java,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ending {
    /// Or nothing shows that it was not.
    Normal,
    /// By the user, in Lodestone.
    Stopped,
    ByItself,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    /// After the start.
    pub seconds: u64,
    pub ending: Ending,
    pub cause: Option<Cause>,
}

/// One start of a game.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub file: String,
    pub client: Client,
    pub character_id: String,
    pub character: String,
    /// In seconds since 1970.
    pub at: u64,
    /// `None` while it runs, and when Lodestone closed before the game.
    pub end: Option<End>,
    /// How long RuneLite's own log was, where its launcher keeps what the game
    /// says to itself.
    #[serde(default)]
    client_log: Option<u64>,
    /// When that log was made: RuneLite starts a new one every day.
    #[serde(default)]
    client_log_made: Option<SystemTime>,
    /// Until its log is clean for good.
    #[serde(default)]
    login: Option<Print>,
}

/// Enough to find a login again, but not to know it: after a restart only its
/// traces may be left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Print {
    length: usize,
    /// Of its bytes. Most of a log is passed over by this alone.
    sum: u32,
    sha256: String,
}

impl Print {
    fn of(login: &[u8]) -> Self {
        Self {
            length: login.len(),
            sum: login.iter().map(|byte| u32::from(*byte)).sum(),
            sha256: sha256_hex(login),
        }
    }

    /// The login itself, when it is in `text`.
    fn find(&self, text: &str) -> Option<Secret> {
        let text = text.as_bytes();
        let mut sum = 0;
        for (end, byte) in text.iter().enumerate() {
            sum += u32::from(*byte);
            let Some(start) = (end + 1).checked_sub(self.length) else {
                continue;
            };
            let part = &text[start..=end];
            if sum == self.sum && sha256_hex(part) == self.sha256 {
                return std::str::from_utf8(part).ok().map(Secret::new);
            }
            sum -= u32::from(*part.first()?);
        }
        None
    }
}

/// The folder with the logs.
#[derive(Clone)]
pub struct Logs(Arc<Inner>);

struct Inner {
    dir: PathBuf,
    /// The folder that RuneLite writes its own logs to.
    runelite: PathBuf,
    /// The logins that can be in the logs of games that run, by file. Also held
    /// while the list changes.
    known: Mutex<Known>,
    /// Java's reports that were about a game already. Also held shortly.
    told: Mutex<BTreeSet<PathBuf>>,
}

#[derive(Default)]
struct Known {
    running: BTreeMap<String, Vec<Secret>>,
    /// Of all that ran before: RuneLite's own log, which all of them share on
    /// macOS, can still have them.
    past: Vec<Secret>,
}

impl Known {
    fn runs(&self, file: &str) -> bool {
        self.running.contains_key(file)
    }

    fn ended(&mut self, file: &str) {
        self.past
            .extend(self.running.remove(file).into_iter().flatten());
    }
}

/// The log of a game that is started now.
pub struct GameLog {
    logs: Logs,
    file: String,
}

impl Logs {
    /// `home` is where RuneLite has its folder.
    pub fn new(dir: PathBuf, home: &Path) -> Self {
        Self(Arc::new(Inner {
            dir,
            runelite: home.join(".runelite/logs"),
            known: Mutex::default(),
            told: Mutex::default(),
        }))
    }

    pub fn dir(&self) -> &Path {
        &self.0.dir
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The last ones, the newest first.
    pub fn starts(&self) -> Vec<Start> {
        let _held = self.known();
        self.list()
    }

    fn list(&self) -> Vec<Start> {
        self.load().unwrap_or_default()
    }

    /// Without those that are damaged.
    fn load(&self) -> Result<Vec<Start>> {
        let text = match fs::read(self.0.dir.join(LIST)) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e),
        };
        let all: Vec<serde_json::Value> = serde_json::from_slice(&text).unwrap_or_default();
        let starts = all.into_iter().map(serde_json::from_value);
        Ok(starts.filter_map(std::result::Result::ok).collect())
    }

    /// Changes the list, and removes the files that are no longer in it, unless
    /// their game runs.
    fn change(&self, known: &Known, change: impl FnOnce(&mut Vec<Start>)) -> Result<()> {
        let dir = &self.0.dir;
        let mut list = self.load()?;
        change(&mut list);
        files::replace(&dir.join(LIST), &serde_json::to_vec(&list)?)?;
        for file in fs::read_dir(dir)?.flatten() {
            let name = file.file_name();
            let is_log = name.to_string_lossy().ends_with(".log");
            let is_known = known.running.keys().any(|file| **file == *name);
            if is_log && !is_known && !list.iter().any(|start| *start.file == *name) {
                let _ = files::remove(&file.path());
            }
        }
        Ok(())
    }

    /// Makes the file. Call this right before the start.
    pub fn begin(&self, client: Client, who: &LaunchIdentity, name: &str) -> Result<GameLog> {
        let dir = &self.0.dir;
        platform::create_private_dir(dir)?;
        let mut known = self.known();
        let at = UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
        let names = (1..).map(|n| format!("{} {at}-{n}.log", client.name()));
        let file = names
            .into_iter()
            .find(|name| !dir.join(name).exists())
            .unwrap_or_default();
        platform::create_private_file(&dir.join(&file))?;
        let keeps_to_itself = client == Client::RuneLite && platform::CHOOSES_RUNELITE;
        let start = Start {
            file: file.clone(),
            client,
            character_id: who.character_id.clone(),
            character: name.to_owned(),
            at,
            end: None,
            client_log: keeps_to_itself.then(|| length(&self.client_log())),
            client_log_made: made(&self.client_log()),
            login: Some(Print::of(who.session_id.expose().as_bytes())),
        };
        let logins = vec![who.session_id.clone(), Secret::new(&who.character_id)];
        known.running.insert(file.clone(), logins);
        let changed = self.change(&known, |list| {
            list.insert(0, start);
            while list.len() > KEPT {
                let oldest = list.iter().rposition(|s| !known.runs(&s.file));
                let Some(oldest) = oldest else { break };
                list.remove(oldest);
            }
        });
        if let Err(e) = changed {
            known.ended(&file);
            let _ = files::remove(&dir.join(&file));
            return Err(e);
        }
        Ok(GameLog {
            logs: self.clone(),
            file,
        })
    }

    /// Cleans what an earlier Lodestone left: the games went on after it
    /// closed.
    pub fn clean_left(&self) {
        let known = self.known();
        for start in self.list() {
            if start.end.is_none() && !known.runs(&start.file) {
                self.clean_file(&start, &known, "");
            }
        }
    }

    /// Empties those that got too large, of games that an earlier Lodestone
    /// started and that may still run.
    pub fn limit_left(&self) {
        let known = self.known();
        for start in self.list() {
            if start.end.is_none() && !known.runs(&start.file) {
                self.limit(&start.file);
            }
        }
    }

    fn limit(&self, file: &str) {
        let path = self.0.dir.join(file);
        if length(&path) > MAX_BYTES
            && let Ok(file) = OpenOptions::new().write(true).open(path)
        {
            let _ = file.set_len(0);
        }
    }

    /// Removes the logs of characters that aren't there any more.
    pub fn keep_only(&self, character_ids: &[String]) {
        let mut known = self.known();
        let is_gone = |start: &Start| !character_ids.contains(&start.character_id);
        let list = self.list();
        let gone: Vec<_> = list.iter().filter(|start| is_gone(start)).collect();
        if gone.is_empty() {
            return;
        }
        for start in gone {
            known.ended(&start.file);
        }
        if let Err(e) = self.change(&known, |list| list.retain(|start| !is_gone(start))) {
            log::note("removing the logs of games", &e);
        }
    }

    /// All logins that can be in `text`. On macOS that has those of every
    /// RuneLite that ran, also from before Lodestone was last closed.
    fn logins(&self, known: &Known, text: &str) -> Vec<Secret> {
        let running = known.running.values().flatten();
        let mut all: Vec<_> = running.chain(&known.past).cloned().collect();
        for start in self.list() {
            all.extend(start.login.and_then(|login| login.find(text)));
            all.push(Secret::new(&start.character_id));
        }
        all
    }

    /// The end of a log, without logins or the user's name.
    pub fn read(&self, file: &str) -> Option<String> {
        let known = self.known();
        let start = self.list().into_iter().find(|start| start.file == file)?;
        let mut text = tail(&self.0.dir.join(file), 0, SHOWN_BYTES).ok()?;
        if known.runs(file) {
            text += &self.runelite_said(&start);
        }
        Some(clean(&text, &self.logins(&known, &text)))
    }

    /// On which graphics card the last RuneLite drew. It only tells when its
    /// plugin for that is on.
    pub fn card_of_runelite(&self) -> Option<String> {
        let all = self.list().into_iter();
        let last = all
            .filter(|s| s.client == Client::RuneLite)
            .max_by_key(|s| s.at)?;
        let named = |text: &str| {
            let (_, rest) = text.rsplit_once("Using device: ")?;
            rest.lines().next().map(|name| name.trim().to_owned())
        };
        // It says so when it starts, which a long evening leaves far behind.
        named(&self.read(&last.file)?).or_else(|| {
            let mut first = vec![];
            let file = File::open(self.0.dir.join(&last.file)).ok()?;
            file.take(SHOWN_BYTES).read_to_end(&mut first).ok()?;
            named(&String::from_utf8_lossy(&first))
        })
    }

    fn client_log(&self) -> PathBuf {
        self.0.runelite.join("client.log")
    }

    /// What RuneLite wrote to its own log since the start.
    fn runelite_said(&self, start: &Start) -> String {
        let is_same = made(&self.client_log()) == start.client_log_made;
        if let Some(before) = start
            .client_log
            .map(|length| if is_same { length } else { 0 })
            && let Ok(more) = tail(&self.client_log(), before, SHOWN_BYTES / 2)
            && !more.is_empty()
        {
            return format!("\nFrom RuneLite's own log, which all its windows share:\n{more}");
        }
        String::new()
    }

    /// Whether no other RuneLite ran at the same time.
    fn was_alone(&self, start: &Start, known: &Known) -> bool {
        const DAY: u64 = 24 * 60 * 60;
        !self.list().iter().any(|other| {
            // Without a known end it may have gone on for a while.
            let until = other.end.map_or(DAY, |end| end.seconds);
            other.file != start.file
                && other.client == Client::RuneLite
                && (known.runs(&other.file) || other.at + until >= start.at)
        })
    }

    /// Java's own report, when one was just made. Each is about one game: the
    /// first that ends after it.
    fn report(&self, start: &Start) -> Option<String> {
        if start.client != Client::RuneLite {
            return None;
        }
        let since = UNIX_EPOCH + Duration::from_secs(start.at);
        let recent = since.max(SystemTime::now() - REPORT_AGE);
        let reports = fs::read_dir(&self.0.runelite).ok()?.flatten();
        let mut told = self.0.told.lock().unwrap_or_else(PoisonError::into_inner);
        let (_, newest) = reports
            .filter(|f| {
                f.file_name()
                    .to_string_lossy()
                    .starts_with("jvm_crash_pid_")
            })
            .filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path())))
            .filter(|(made, path)| *made >= recent && !told.contains(path))
            .max()?;
        let mut text = vec![];
        let file = File::open(&newest).ok()?;
        told.insert(newest);
        file.take(REPORT_BYTES).read_to_end(&mut text).ok()?;
        Some(String::from_utf8_lossy(&text).into_owned() + "\n")
    }

    /// Written in the same file: the game may still have it open.
    /// Adds `more` to it.
    fn clean_file(&self, start: &Start, known: &Known, more: &str) {
        let path = self.0.dir.join(&start.file);
        let cleaned = (|| {
            let text = tail(&path, 0, MAX_BYTES)?;
            let text = text + more;
            let text = clean(&text, &self.logins(known, &text));
            let mut file = OpenOptions::new().write(true).truncate(true).open(&path)?;
            file.write_all(text.as_bytes())
        })();
        if let Err(e) = cleaned {
            log::note("cleaning the log of a game", &e);
            // Better none than one with a login in it.
            let _ = files::remove(&path);
        }
    }
}

impl GameLog {
    pub fn file(&self) -> &str {
        &self.file
    }

    fn path(&self) -> PathBuf {
        self.logs.0.dir.join(&self.file)
    }

    /// Where the game writes to: for what it prints, and for its errors.
    pub fn output(&self) -> Result<(File, File)> {
        // Always at the end, also after it was emptied.
        let file = OpenOptions::new().append(true).open(self.path())?;
        Ok((file.try_clone()?, file))
    }

    /// Empties it when it got too large.
    pub fn limit(&self) {
        self.logs.limit(&self.file);
    }

    /// The game has ended. `end` gets the cause when the log is clear about it.
    pub fn finish(&self, end: impl FnOnce(Option<Cause>) -> End) -> End {
        let mut known = self.logs.known();
        known.ended(&self.file);
        let list = self.logs.list();
        let Some(start) = list.into_iter().find(|s| s.file == self.file) else {
            // The account was removed.
            return end(None);
        };
        let report = self.logs.report(&start).unwrap_or_default();
        let own = tail(&self.path(), 0, SHOWN_BYTES).unwrap_or_default();
        let mut more = self.logs.runelite_said(&start);
        // The game can go on after this, but not well.
        let is_full = |text: &str| text.contains("java.lang.OutOfMemoryError");
        let is_full = is_full(&own) || is_full(&more) && self.logs.was_alone(&start, &known);
        let mut end = end(cause(start.client, &(own + &report)));
        end.cause = end.cause.or(is_full.then_some(Cause::OutOfMemory));
        if !report.is_empty() {
            more += "\nFrom Java's report of the crash:\n";
            more += &report;
        }
        self.logs.clean_file(&start, &known, &more);
        let changed = self.logs.change(&known, |list| {
            for start in list.iter_mut().filter(|s| s.file == self.file) {
                start.end = Some(end);
                start.login = None;
            }
        });
        if let Err(e) = changed {
            log::note("keeping how a game ended", &e);
        }
        end
    }

    /// The game didn't start.
    pub fn discard(&self) {
        let mut known = self.logs.known();
        known.ended(&self.file);
        let _ = self
            .logs
            .change(&known, |list| list.retain(|start| start.file != self.file));
    }
}

fn made(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.created().ok()
}

fn length(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |file| file.len())
}

/// The last whole lines of what comes after `from`.
fn tail(path: &Path, from: u64, at_most: u64) -> Result<String> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let from = if from > length { 0 } else { from };
    let start = from.max(length.saturating_sub(at_most));
    file.seek(SeekFrom::Start(start))?;
    let mut text = vec![];
    file.take(at_most).read_to_end(&mut text)?;
    if start > from {
        let line = text.iter().position(|b| *b == b'\n').map_or(0, |n| n + 1);
        text.drain(..line);
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// Only what Java or the game itself says right before it ends.
fn cause(client: Client, text: &str) -> Option<Cause> {
    /// What the libraries of NVIDIA, AMD, Intel and Mesa start with.
    const DRIVERS: [&str; 13] = [
        "nvoglv",
        "libglx_nvidia",
        "libnvidia",
        "atio",
        "atig",
        "amdvlk",
        "ig",
        "libgallium",
        "libgl.so",
        "libglx",
        "libegl",
        "swrast",
        "iris_dri",
    ];
    let no_card = |line: &str| line.contains("Failed to init") && line.contains("GL context");
    // Jagex's own say this, and then nothing else can work.
    if matches!(client, Client::RuneScape | Client::OldSchool) && text.lines().any(no_card) {
        return Some(Cause::NoGraphicsCard);
    }
    if text.contains("There is insufficient memory for the Java Runtime Environment") {
        return Some(Cause::OutOfMemory);
    }
    let crash = text.find("A fatal error has been detected by the Java Runtime Environment")?;
    let report = &text[crash..];
    if report.contains("OutOfMemory") || report.contains("Out of Memory Error") {
        return Some(Cause::OutOfMemory);
    }
    // Such as "# C  [libGLX_nvidia.so.0+0x1]".
    let frame = report.split("Problematic frame:").nth(1).unwrap_or("");
    let library = frame.lines().nth(1).and_then(|line| line.split('[').nth(1));
    let library = library.unwrap_or("").to_ascii_lowercase();
    let is_driver = DRIVERS.iter().any(|name| library.starts_with(name));
    Some(if is_driver {
        Cause::GraphicsDriver
    } else {
        Cause::Java
    })
}

/// Hides the logins that are known, and everything with the shape of one.
fn clean(text: &str, known: &[Secret]) -> String {
    let mut text = log::without_home(text);
    for login in known.iter().map(Secret::expose).filter(|l| !l.is_empty()) {
        text = text.replace(login, HIDDEN);
    }
    let in_word = |c: char| c.is_ascii_alphanumeric() || "-_.~+/".contains(c);
    let mut cleaned = String::with_capacity(text.len());
    let mut after_name = false;
    let mut rest = text.as_str();
    while let Some(first) = rest.chars().next() {
        let is_word = in_word(first);
        let end = rest.find(|c| in_word(c) != is_word).unwrap_or(rest.len());
        let (part, next) = rest.split_at(end);
        rest = next;
        if !is_word {
            cleaned += part;
            // "JX_SESSION_ID=..." or "JX_SESSION_ID: ...", but not further on.
            after_name &= part.len() <= 4 && !part.contains(['\n', '<']);
        } else if after_name || is_login(part) {
            cleaned += HIDDEN;
            after_name = false;
        } else {
            cleaned += part;
            after_name = part.starts_with("JX_");
        }
    }
    cleaned
}

/// A long run of mixed letters and digits, as in Jagex's sessions, or a token.
fn is_login(word: &str) -> bool {
    const LEAST: usize = 20;
    if word.len() < LEAST {
        return false;
    }
    if word.starts_with("eyJ") {
        return true;
    }
    word.split(['.', '/', '~', '+']).any(|part| {
        let has = |kind: fn(&u8) -> bool| part.bytes().filter(kind).count() > 1;
        part.len() >= LEAST
            && has(u8::is_ascii_uppercase)
            && has(u8::is_ascii_lowercase)
            && has(u8::is_ascii_digit)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::clients::launch::tests::id;

    const SESSION: &str = "sess-123";
    const CHARACTER: &str = "char-9";
    const TOKEN: &str = "eyJhbGciOiJub25lIn0.eyJzdWIiOiI5In0.c2lnbmF0dXJl";

    struct Setup {
        dir: tempfile::TempDir,
        logs: Logs,
    }

    impl Setup {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let logs = Logs::new(dir.path().join("logs"), dir.path());
            fs::create_dir_all(dir.path().join(".runelite/logs")).unwrap();
            Self { dir, logs }
        }

        /// As when Lodestone is opened again.
        fn again(&self) -> Logs {
            Logs::new(self.dir.path().join("logs"), self.dir.path())
        }

        fn begin(&self, client: Client) -> GameLog {
            self.logs.begin(client, &id(), "Stonecutter").unwrap()
        }

        fn in_runelite(&self, name: &str) -> PathBuf {
            self.dir.path().join(".runelite/logs").join(name)
        }

        fn on_disk(&self, log: &GameLog) -> String {
            fs::read_to_string(self.logs.dir().join(&log.file)).unwrap()
        }
    }

    fn print(log: &GameLog, text: &str) {
        let (mut out, _) = log.output().unwrap();
        out.write_all(text.as_bytes()).unwrap();
    }

    fn normal(cause: Option<Cause>) -> End {
        End {
            seconds: 61,
            ending: Ending::Normal,
            cause,
        }
    }

    #[test]
    fn a_start_is_in_the_list_with_how_it_ended() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        print(&log, "hello\n");
        let [start] = setup.logs.starts().try_into().unwrap();
        assert_eq!(start.client, Client::Hdos);
        assert_eq!(start.character, "Stonecutter");
        assert_eq!(start.end, None);
        assert_eq!(setup.logs.read(&start.file).unwrap(), "hello\n");
        log.finish(normal);
        let [start] = setup.again().starts().try_into().unwrap();
        assert_eq!(start.end, Some(normal(None)));
        assert_eq!(setup.again().read(&start.file).unwrap(), "hello\n");
    }

    #[test]
    fn runelite_tells_which_graphics_card_it_used() {
        let setup = Setup::new();
        assert_eq!(setup.logs.card_of_runelite(), None);
        print(&setup.begin(Client::Hdos), "Using device: Another\n");
        let log = setup.begin(Client::RuneLite);
        assert_eq!(setup.logs.card_of_runelite(), None);
        print(
            &log,
            "INFO GpuPlugin - Using device: NVIDIA GeForce RTX 4060/PCIe/SSE2\nmore\n",
        );
        let card = setup.logs.card_of_runelite();
        assert_eq!(card.as_deref(), Some("NVIDIA GeForce RTX 4060/PCIe/SSE2"));
        print(&log, &"more\n".repeat(SHOWN_BYTES as usize / 4));
        assert_eq!(setup.logs.card_of_runelite(), card);
    }

    #[test]
    fn both_outputs_go_to_the_end_of_the_file() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        let (mut out, mut errors) = log.output().unwrap();
        out.write_all(b"one\n").unwrap();
        errors.write_all(b"two\n").unwrap();
        out.write_all(b"three\n").unwrap();
        assert_eq!(setup.on_disk(&log), "one\ntwo\nthree\n");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_them() {
        use std::os::unix::fs::PermissionsExt;
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(setup.logs.dir()), 0o700);
        assert_eq!(mode(&setup.logs.dir().join(&log.file)), 0o600);
    }

    #[test]
    fn no_login_is_shown_or_stays() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        print(&log, &format!("as {CHARACTER} with {SESSION}, {TOKEN}\n"));
        let shown = setup.logs.read(&log.file).unwrap();
        assert_eq!(shown, "as <hidden> with <hidden>, <hidden>\n");
        log.finish(normal);
        assert_eq!(setup.on_disk(&log), shown);
    }

    #[test]
    fn what_a_closed_lodestone_left_is_cleaned_too() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        let session = "aB3dE6gH9jK2mN5pQ8sT1v";
        let text = format!("{CHARACTER} {session} JX_SESSION_ID=short;\n");
        print(&log, &text);
        let later = setup.again();
        let clean = "<hidden> <hidden> JX_SESSION_ID=<hidden>;\n";
        assert_eq!(later.read(&log.file).unwrap(), clean);
        assert_eq!(setup.on_disk(&log), text);
        later.clean_left();
        assert_eq!(setup.on_disk(&log), clean);
        // The game may still write to it.
        print(&log, "more\n");
        assert_eq!(setup.on_disk(&log), format!("{clean}more\n"));
    }

    #[test]
    fn ordinary_lines_stay_as_they_are() {
        let text = "2027-01-01 03:54:14 CET [Client] INFO  n.r.client.plugins.gpu.GpuPlugin - Using \
                    device: Apple M6\n\tat net.runelite.client.plugins.VeryLongNameOfAPluginConfig.run\
                    (SomeFile.java:59870)\nsha 3a7bd3e2360a3d29eea436fcfb7e44c735d117c4";
        assert_eq!(clean(text, &[]), text);
    }

    #[test]
    fn the_users_folder_is_not_named() {
        let home = std::env::home_dir().unwrap();
        let text = clean(&format!("in {}", home.join("x").display()), &[]);
        assert_eq!(text, format!("in {}", Path::new("~").join("x").display()));
    }

    #[test]
    fn only_the_last_ten_are_kept_but_never_one_of_a_running_game() {
        let setup = Setup::new();
        let running = setup.begin(Client::Hdos);
        for _ in 0..12 {
            setup.begin(Client::RuneLite).finish(normal);
        }
        let starts = setup.logs.starts();
        assert_eq!(starts.len(), KEPT);
        assert!(starts.iter().any(|s| s.file == running.file));
        let files = fs::read_dir(setup.logs.dir()).unwrap().count();
        assert_eq!(files, KEPT + 1, "and the list");
    }

    #[test]
    fn a_log_that_grows_is_emptied_and_goes_on() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        let (mut out, _) = log.output().unwrap();
        out.write_all(&vec![b'x'; MAX_BYTES as usize]).unwrap();
        log.limit();
        assert_eq!(setup.on_disk(&log).len() as u64, MAX_BYTES);
        out.write_all(b"x").unwrap();
        log.limit();
        out.write_all(b"after\n").unwrap();
        assert_eq!(setup.on_disk(&log), "after\n");
    }

    #[test]
    fn a_long_log_shows_its_end_from_a_whole_line() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        print(&log, &"a line\n".repeat(SHOWN_BYTES as usize / 5));
        let shown = setup.logs.read(&log.file).unwrap();
        assert!(shown.len() as u64 <= SHOWN_BYTES);
        assert!(shown.starts_with("a line\n") && shown.ends_with("a line\n"));
    }

    #[test]
    fn a_removed_account_leaves_no_log_behind() {
        let setup = Setup::new();
        let (running, ended) = (setup.begin(Client::Hdos), setup.begin(Client::Hdos));
        ended.finish(normal);
        setup.logs.keep_only(&[CHARACTER.to_owned()]);
        assert_eq!(setup.logs.starts().len(), 2);
        setup.logs.keep_only(&[]);
        assert_eq!(setup.logs.starts(), []);
        running.finish(normal);
        assert_eq!(setup.logs.starts(), []);
        let left: Vec<_> = fs::read_dir(setup.logs.dir()).unwrap().collect();
        assert_eq!(left.len(), 1, "only the list");
    }

    #[test]
    fn a_start_that_failed_leaves_nothing() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        log.discard();
        assert_eq!(setup.logs.starts(), []);
        assert!(!setup.logs.dir().join(&log.file).exists());
    }

    #[test]
    fn a_damaged_list_starts_over() {
        let setup = Setup::new();
        setup.begin(Client::Hdos).finish(normal);
        fs::write(setup.logs.dir().join(LIST), "{").unwrap();
        assert_eq!(setup.again().starts(), []);
        setup.begin(Client::Hdos).finish(normal);
        assert_eq!(setup.logs.starts().len(), 1);
        let files = fs::read_dir(setup.logs.dir()).unwrap().count();
        assert_eq!(files, 2, "the log that nobody knows is gone");
    }

    #[test]
    fn a_name_can_not_point_outside_the_folder() {
        let setup = Setup::new();
        fs::create_dir_all(setup.logs.dir()).unwrap();
        fs::write(setup.dir.path().join("secret"), "x").unwrap();
        assert_eq!(setup.logs.read("../secret"), None);
    }

    /// As on macOS.
    #[test]
    fn what_runelite_keeps_to_itself_is_added() {
        let setup = Setup::new();
        let own = setup.in_runelite("client.log");
        fs::write(&own, "yesterday\n").unwrap();
        let log = setup.begin(Client::RuneLite);
        fs::write(&own, format!("yesterday\ntoday {SESSION}\n")).unwrap();
        print(&log, "launcher\n");
        let shown = setup.logs.read(&log.file).unwrap();
        if platform::CHOOSES_RUNELITE {
            assert!(shown.starts_with("launcher\n"), "{shown}");
            assert!(shown.ends_with("\ntoday <hidden>\n"), "{shown}");
            assert!(!shown.contains("yesterday"));
        } else {
            assert_eq!(shown, "launcher\n");
        }
        log.finish(normal);
        fs::remove_file(own).unwrap();
        assert_eq!(setup.logs.read(&log.file).unwrap(), shown);
    }

    #[test]
    fn a_report_of_java_tells_why_runelite_stopped() {
        let report = "#\n# A fatal error has been detected by the Java Runtime Environment:\n#\n\
                      #  SIGSEGV (0xb) at pc=0x1, pid=7, tid=8\n# Problematic frame:\n\
                      # C  [libGLX_nvidia.so.0+0x1]\n";
        let setup = Setup::new();
        // Of an earlier crash.
        let old = setup.in_runelite("jvm_crash_pid_1.log");
        fs::write(&old, "# OutOfMemory").unwrap();
        let hour_ago = SystemTime::now() - Duration::from_secs(3600);
        let file = File::options().write(true).open(&old).unwrap();
        file.set_modified(hour_ago).unwrap();
        let log = setup.begin(Client::RuneLite);
        assert_eq!(log.finish(normal).cause, None);
        let log = setup.begin(Client::RuneLite);
        fs::write(setup.in_runelite("jvm_crash_pid_7.log"), report).unwrap();
        assert_eq!(log.finish(normal).cause, Some(Cause::GraphicsDriver));
        assert!(setup.logs.read(&log.file).unwrap().contains("SIGSEGV"));
    }

    #[test]
    fn a_report_of_java_is_about_one_game() {
        let setup = Setup::new();
        let (first, second) = (setup.begin(Client::RuneLite), setup.begin(Client::RuneLite));
        let report = "# A fatal error has been detected by the Java Runtime Environment:\n";
        fs::write(setup.in_runelite("jvm_crash_pid_7.log"), report).unwrap();
        assert_eq!(first.finish(normal).cause, Some(Cause::Java));
        assert_eq!(second.finish(normal).cause, None);
        assert!(!setup.on_disk(&second).contains("fatal error"));
    }

    /// RuneLite's own log on macOS is that of all its windows.
    #[test]
    fn a_full_memory_is_not_blamed_on_another_runelite() {
        let setup = Setup::new();
        let (first, second) = (setup.begin(Client::RuneLite), setup.begin(Client::RuneLite));
        let own = setup.in_runelite("client.log");
        fs::write(&own, "java.lang.OutOfMemoryError: Java heap space\n").unwrap();
        assert_eq!(first.finish(normal).cause, None);
        assert_eq!(second.finish(normal).cause, None);
    }

    /// As on macOS, where all RuneLites write to one log.
    #[test]
    fn the_login_of_another_runelite_is_hidden_too() {
        let setup = Setup::new();
        let other = LaunchIdentity {
            session_id: Secret::new("another-session"),
            character_id: "another-one".into(),
            display_name: "Copperling".into(),
        };
        let other = setup.logs.begin(Client::RuneLite, &other, "Copperling");
        let log = setup.begin(Client::RuneLite);
        print(&log, "another-session another-one\n");
        assert_eq!(setup.logs.read(&log.file).unwrap(), "<hidden> <hidden>\n");
        log.finish(normal);
        assert!(setup.on_disk(&log).starts_with("<hidden> <hidden>\n"));
        drop(other);
    }

    /// Whatever became of it, it can still write to that log.
    #[test]
    fn so_is_the_login_of_one_from_before() {
        type Then = fn(&Setup, &GameLog) -> Logs;
        let cases: [(&str, Then); 3] = [
            ("closed", |setup, other| {
                other.finish(normal);
                setup.logs.clone()
            }),
            ("its account was removed", |setup, _| {
                setup.logs.keep_only(&["char-9".into()]);
                setup.logs.clone()
            }),
            ("Lodestone closed", |setup, _| setup.again()),
        ];
        for (when, then) in cases {
            let setup = Setup::new();
            let who = LaunchIdentity {
                session_id: Secret::new("another-session"),
                character_id: "another-one".into(),
                display_name: "Copperling".into(),
            };
            let other = setup.logs.begin(Client::RuneLite, &who, "Copperling");
            let logs = then(&setup, &other.unwrap());
            let log = logs.begin(Client::RuneLite, &id(), "Stonecutter").unwrap();
            print(&log, "another-session another-one\n");
            let hidden = "<hidden> <hidden>\n";
            assert_eq!(logs.read(&log.file).unwrap(), hidden, "{when}");
            log.finish(normal);
            assert!(setup.on_disk(&log).starts_with(hidden), "{when}");
        }
    }

    #[test]
    fn a_new_log_of_runelite_is_read_from_its_start() {
        let setup = Setup::new();
        let own = setup.in_runelite("client.log");
        fs::write(&own, "yesterday\n").unwrap();
        let log = setup.begin(Client::RuneLite);
        fs::rename(&own, setup.in_runelite("client-old.log")).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        fs::write(&own, "the first of today\nand more\n").unwrap();
        let shown = setup.logs.read(&log.file).unwrap();
        assert_eq!(
            shown.contains("the first of today\nand more"),
            platform::CHOOSES_RUNELITE
        );
    }

    #[test]
    fn a_long_log_is_searched_for_a_login_in_no_time() {
        let line = "at net.runelite.client.plugins.Pathing.load(Pathing.java:73)\n";
        let text = line.repeat(MAX_BYTES as usize / line.len());
        let print = Print::of(b"aB3dE6gH9jK2mN5pQ8sT1v");
        let started = std::time::Instant::now();
        assert!(print.find(&text).is_none());
        // Also in a build for tests, on a slow computer.
        assert!(started.elapsed() < Duration::from_secs(10));
        let found = print.find(&format!("{text}é/aB3dE6gH9jK2mN5pQ8sT1v"));
        assert_eq!(found.unwrap().expose(), "aB3dE6gH9jK2mN5pQ8sT1v");
    }

    #[test]
    fn a_left_log_does_not_grow_at_every_start() {
        let setup = Setup::new();
        let log = setup.begin(Client::RuneLite);
        print(&log, "launcher\n");
        fs::write(setup.in_runelite("client.log"), "of another one\n").unwrap();
        for _ in 0..3 {
            let later = setup.again();
            later.clean_left();
            assert_eq!(setup.on_disk(&log), "launcher\n");
            assert_eq!(later.read(&log.file).unwrap(), "launcher\n");
        }
    }

    #[test]
    fn a_game_that_goes_on_without_lodestone_cannot_fill_the_disk() {
        let setup = Setup::new();
        let [small, large, ours] = [(); 3].map(|()| setup.begin(Client::RuneLite));
        print(&small, "hello\n");
        let grow = |log: &GameLog| {
            let file = OpenOptions::new().write(true).open(log.path()).unwrap();
            file.set_len(MAX_BYTES + 1).unwrap();
        };
        grow(&large);
        let later = setup.again();
        later.limit_left();
        assert_eq!(setup.on_disk(&small), "hello\n");
        assert_eq!(setup.on_disk(&large), "");
        // Who watches it does that, and it may just be read.
        grow(&ours);
        setup.logs.limit_left();
        assert_eq!(length(&ours.path()), MAX_BYTES + 1);
    }

    #[test]
    fn a_login_without_the_usual_shape_is_cleaned_after_a_restart_too() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        print(&log, &format!("with /{SESSION}?x\n"));
        let later = setup.again();
        assert_eq!(later.read(&log.file).unwrap(), "with /<hidden>?x\n");
        later.clean_left();
        assert_eq!(setup.on_disk(&log), "with /<hidden>?x\n");
        let list = fs::read_to_string(setup.logs.dir().join(LIST)).unwrap();
        assert!(!list.contains(SESSION));
        log.finish(normal);
        let list = fs::read_to_string(setup.logs.dir().join(LIST)).unwrap();
        assert!(list.contains("\"login\":null"), "{list}");
    }

    #[test]
    fn a_damaged_start_takes_no_other_along() {
        let setup = Setup::new();
        setup.begin(Client::Hdos).finish(normal);
        let path = setup.logs.dir().join(LIST);
        let list = fs::read_to_string(&path).unwrap();
        fs::write(&path, list.replacen('[', "[{\"file\": 7},", 1)).unwrap();
        setup.begin(Client::Hdos).finish(normal);
        assert_eq!(setup.logs.starts().len(), 2);

        // Nor does a damaged list take the log of a game that runs.
        let running = setup.begin(Client::Hdos);
        fs::write(&path, "{").unwrap();
        setup.begin(Client::Hdos);
        assert_eq!(setup.on_disk(&running), "");
    }

    #[test]
    fn a_game_that_went_on_with_a_full_memory_says_so_later() {
        let setup = Setup::new();
        let log = setup.begin(Client::Hdos);
        print(&log, "java.lang.OutOfMemoryError: Java heap space\n");
        let end = log.finish(|clear| {
            assert_eq!(clear, None);
            normal(clear)
        });
        assert_eq!(end.cause, Some(Cause::OutOfMemory));
    }

    #[test]
    fn only_a_clear_cause_is_one() {
        let crash = "# A fatal error has been detected by the Java Runtime Environment:\n";
        let cases = [
            ("", None),
            ("java.lang.OutOfMemoryError: Java heap space\n", None),
            ("Exception in render callback\n", None),
            (
                "# There is insufficient memory for the Java Runtime Environment to continue.\n",
                Some(Cause::OutOfMemory),
            ),
            (
                &format!("{crash}#  Internal Error, fatal error: OutOfMemory encountered: Java\n"),
                Some(Cause::OutOfMemory),
            ),
            (
                &format!("{crash}# Problematic frame:\n# C  [nvoglv64.dll+0x7f]\n"),
                Some(Cause::GraphicsDriver),
            ),
            (
                &format!("{crash}# Problematic frame:\n# V  [libjvm.so+0x7f]\n"),
                Some(Cause::Java),
            ),
            (
                &format!("{crash}# Problematic frame:\n# C  [libglib-2.0.so.0+0x7f]\n"),
                Some(Cause::Java),
            ),
            (
                &format!("{crash}# Problematic frame:\n# C  [libGL.so.1+0x7f]\n"),
                Some(Cause::GraphicsDriver),
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(cause(Client::RuneLite, text), expected, "{text}");
        }
        let (whole, loose) = (
            "Failed to init CGL context\n",
            "Failed to initialise a plugin\nNew GL context\n",
        );
        let card = Some(Cause::NoGraphicsCard);
        assert_eq!(cause(Client::RuneScape, whole), card);
        assert_eq!(cause(Client::RuneScape, loose), None);
        assert_eq!(cause(Client::RuneLite, whole), None);
    }
}
