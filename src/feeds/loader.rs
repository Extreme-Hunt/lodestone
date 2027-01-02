//! Background threads that fetch and decode what the window shows, apart from
//! the worker that signs in and starts games.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use image::{RgbImage, RgbaImage};
use url::Url;

use super::news::{self, Post};
use super::notice::{self, Notice};
use super::servers::{self, Servers};
use super::update::{self, Version};
use super::{Game, pictures};
use crate::clients::download::{Reply, Web, sha256_hex};
use crate::clients::game_log::{Logs, Start};
use crate::clients::rs3;
use crate::gods::{God, GodWall};
use crate::graphics::Found;
use crate::preferences::Background;
use crate::steam::{Steam, SteamError};
use crate::{files, log, platform};

const THREADS: usize = 4;
/// Twice the size of the large story, for sharp screens.
const NEWS_WIDTH: u32 = 900;
const WALL_WIDTH: u32 = 2560;
const PREVIEW_WIDTH: u32 = 400;

/// The wall on Jagex's own site. Never shipped with Lodestone.
const OFFICIAL_WALL: &str = "https://framerusercontent.com/images/iDdQcdrgp08o0GsvjyA11iCg2c.jpg";
const OFFICIAL_PREVIEW: &str =
    "https://framerusercontent.com/images/iDdQcdrgp08o0GsvjyA11iCg2c.jpg?scale-down-to=512";
/// Small enough to be its own preview.
const OFFICIAL_TORCHES: &str =
    "https://rs.runescape.com/community-app/images/rs/backgrounds/rs-bg.webp";
const CASTLE: &[u8] = include_bytes!("../../assets/backgrounds/castle.jpg");
const RUIN: &[u8] = include_bytes!("../../assets/backgrounds/ruin.jpg");
/// Grey: each god gives them its colours when they are painted.
const CLOTH: &[u8] = include_bytes!("../../assets/gods/cloth.webp");
const SMOOTH: &[u8] = include_bytes!("../../assets/gods/wall_smooth.webp");
const STONE: &[u8] = include_bytes!("../../assets/gods/wall_stone.webp");
const ROUGH: &[u8] = include_bytes!("../../assets/gods/wall_rough.webp");
/// Twice as wide as a banner in the settings.
const SMALL_CLOTH: u32 = 170;
/// Twice as wide as a symbol there.
const SMALL_SYMBOL: u32 = 112;

/// What the banner of a god is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Piece {
    Wall(GodWall),
    Cloth,
    Symbol(God),
    /// For the settings. A large picture looks rough when it is made this small.
    SmallCloth,
    SmallSymbol(God),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Want {
    News(Game),
    Notice(Game),
    Servers(Game),
    /// The newest Lodestone.
    Update,
    /// A picture in the news.
    Picture(Url),
    Wall(Background),
    /// A small version for the settings.
    Preview(Background),
    /// The user's own picture: copies it, then answers with the wall.
    NewWall(PathBuf),
    God(Piece),
    /// The last starts of games.
    Starts,
    /// What a game said, by the name of its file.
    GameLog(String),
    /// Which of these are there.
    Folders(Vec<PathBuf>),
    /// How much RuneScape has downloaded.
    GameFiles,
    ClearGameFiles,
    /// Whether Lodestone is in the user's library.
    Steam,
    SetSteam(bool),
    Graphics,
}

pub enum Got {
    News(Vec<Post>),
    Notice(Notice),
    Servers(Servers),
    Update(Version),
    Picture(RgbImage),
    /// With a transparent background.
    Symbol(RgbaImage),
    /// The user's own picture is fine, but there is no room for a copy.
    NotSaved,
    Starts(Vec<Start>),
    GameLog(String),
    Folders(Vec<PathBuf>),
    /// In bytes.
    GameFiles(u64),
    Cleared {
        left: u64,
        /// See `rs3::files::clear`.
        result: std::io::Result<bool>,
    },
    Steam {
        /// See `Steam::has_us`.
        has_us: Option<bool>,
        result: Result<(), SteamError>,
    },
    Graphics {
        found: Found,
        /// On which card RuneLite ran the last time.
        runelite: Option<String>,
    },
}

/// What was asked, and what came of it. `None` when it failed.
pub type Answer = (Want, Option<Got>);

pub struct Loader {
    /// For the internet, which can take long.
    wants: Sender<Want>,
    /// For what is on this computer, so it never waits for that.
    local: Sender<Want>,
    /// For graphics cards: a driver can hang.
    cards: Sender<Want>,
    answers: Receiver<Answer>,
    /// Asked for and not answered yet.
    waiting: RefCell<Vec<Want>>,
}

impl Loader {
    /// `wake` is called after every answer.
    pub fn new(sources: Sources, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (wants, todo) = channel::<Want>();
        let (local, local_todo) = channel::<Want>();
        let (cards, cards_todo) = channel::<Want>();
        let (done, answers) = channel::<Answer>();
        let [todo, local_todo, cards_todo] =
            [todo, local_todo, cards_todo].map(|todo| Arc::new(Mutex::new(todo)));
        let shared = Arc::new((sources, wake));
        let threads = std::iter::repeat_n(&todo, THREADS).chain([&local_todo, &cards_todo]);
        for (n, todo) in threads.enumerate() {
            let (todo, done, shared) = (todo.clone(), done.clone(), shared.clone());
            let work = move || {
                if n == 0 {
                    pictures::remove_old(&shared.0.cache, SystemTime::now());
                }
                loop {
                    // The lock is let go before the work starts.
                    let next = todo.lock().unwrap_or_else(PoisonError::into_inner).recv();
                    let Ok(want) = next else { return };
                    // A bug in reading one picture must not stop the others.
                    let got = catch_unwind(AssertUnwindSafe(|| shared.0.get(&want)));
                    if done.send((want, got.ok().flatten())).is_err() {
                        return;
                    }
                    (shared.1)();
                }
            };
            std::thread::Builder::new()
                .name("lodestone-loader".into())
                .spawn(work)
                .expect("starting a thread");
        }
        Self {
            wants,
            local,
            cards,
            answers,
            waiting: RefCell::default(),
        }
    }

    /// Asking again before the answer is there changes nothing. Otherwise the
    /// questions would pile up on a connection where every one takes long.
    pub fn ask(&self, want: Want) {
        let mut waiting = self.waiting.borrow_mut();
        // The file behind the user's own picture may have changed.
        let own = matches!(
            want,
            Want::NewWall(_) | Want::Wall(Background::Own) | Want::Preview(Background::Own)
        );
        if waiting.contains(&want) && !own {
            return;
        }
        waiting.push(want.clone());
        // Fails only when all threads are gone; then nothing can be loaded.
        let to = match &want {
            Want::Wall(wall) | Want::Preview(wall) if wall.is_official() => &self.wants,
            Want::Wall(_)
            | Want::Preview(_)
            | Want::NewWall(_)
            | Want::God(_)
            | Want::Starts
            | Want::GameLog(_)
            | Want::Folders(_)
            | Want::GameFiles
            | Want::ClearGameFiles
            | Want::Steam
            | Want::SetSteam(_) => &self.local,
            Want::Graphics => &self.cards,
            Want::News(_)
            | Want::Notice(_)
            | Want::Servers(_)
            | Want::Update
            | Want::Picture(_) => &self.wants,
        };
        let _ = to.send(want);
    }

    pub fn answer(&self) -> Option<Answer> {
        let answer = self.answers.try_recv().ok()?;
        let mut waiting = self.waiting.borrow_mut();
        if let Some(at) = waiting.iter().position(|want| *want == answer.0) {
            waiting.swap_remove(at);
        }
        Some(answer)
    }

    #[cfg(test)]
    pub fn waits_for(&self, want: &Want) -> bool {
        self.waiting.borrow().contains(want)
    }

    #[cfg(test)]
    pub fn is_waiting(&self) -> bool {
        !self.waiting.borrow().is_empty()
    }
}

/// Whether somebody uses these files.
pub type IsOpen = Box<dyn Fn(&[PathBuf]) -> bool + Send + Sync>;

/// Where everything comes from.
pub struct Sources {
    pub web: Box<dyn Web>,
    /// Whether the game server with this name answers.
    pub answers: Box<dyn Fn(&str) -> bool + Send + Sync>,
    /// Small copies of news pictures.
    pub cache: PathBuf,
    /// The official backgrounds and the user's own picture.
    pub walls: PathBuf,
    pub failing: Failing,
    pub logs: Logs,
    /// Where RuneScape keeps what it downloads.
    pub game_files: PathBuf,
    /// Whether the game runs, and may use these files of it.
    pub has_rs3_open: IsOpen,
    pub steam: Steam,
    /// Looks for the graphics cards.
    pub graphics: Box<dyn Fn() -> Found + Send + Sync>,
}

/// Which addresses fail, and why. Only something new goes to the log: without
/// internet these questions fail all evening.
#[derive(Default)]
pub struct Failing(Mutex<BTreeMap<String, String>>);

impl Failing {
    /// Returns whether it is new.
    fn note(&self, url: &str, why: Option<String>) -> bool {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(why) = why else {
            all.remove(url);
            return false;
        };
        let is_new = all.get(url) != Some(&why);
        if is_new {
            log::note(&format!("loading {url}"), &why);
            all.insert(url.to_owned(), why);
        }
        is_new
    }
}

const UNEXPECTED: &str = "it is not the answer that was expected";

impl Sources {
    fn get(&self, want: &Want) -> Option<Got> {
        match want {
            Want::News(game) => {
                let parse = |reply: Reply| news::parse(&reply.body);
                self.read(game.news_feed(), news::MAX_BYTES, parse)
                    .map(Got::News)
            }
            Want::Notice(game) => {
                let parse = |file: Reply| notice::parse(&file.body, file.last_modified.as_deref());
                self.read(game.notice(), notice::MAX_BYTES, parse)
                    .map(Got::Notice)
            }
            Want::Servers(game) => {
                let get = |url| self.download(url, servers::MAX_BYTES);
                let list = get(servers::WORLD_LIST);
                let total = (*game == Game::RuneScape).then(|| get(servers::TOTAL));
                let (list, total) = (list.as_deref(), total.flatten());
                let servers = servers::check(*game, list, total.as_deref(), &self.answers);
                Some(Got::Servers(servers))
            }
            Want::Update => {
                let parse = |release: Reply| update::parse(&release.body);
                self.read(update::LATEST, update::MAX_BYTES, parse)
                    .map(Got::Update)
            }
            Want::Picture(url) => self.news_picture(url).map(Got::Picture),
            Want::Wall(wall) => self.wall(*wall, WALL_WIDTH).map(Got::Picture),
            Want::Preview(wall) => self.wall(*wall, PREVIEW_WIDTH).map(Got::Picture),
            Want::NewWall(path) => self.copy_wall(path),
            Want::God(piece) => god(*piece),
            Want::Starts => Some(Got::Starts(self.logs.starts())),
            Want::GameLog(file) => self.logs.read(file).map(Got::GameLog),
            Want::Folders(all) => {
                let there = all.iter().filter(|folder| folder.is_dir());
                Some(Got::Folders(there.cloned().collect()))
            }
            Want::GameFiles => Some(Got::GameFiles(rs3::files::size(&self.game_files))),
            Want::ClearGameFiles => {
                let result = rs3::files::clear(&self.game_files, &self.has_rs3_open);
                let left = rs3::files::size(&self.game_files);
                Some(Got::Cleared { left, result })
            }
            Want::Steam => Some(self.steam(Ok(()))),
            Want::SetSteam(on) => Some(self.steam(self.steam.set(*on))),
            Want::Graphics => Some(Got::Graphics {
                found: (self.graphics)(),
                runelite: self.logs.card_of_runelite(),
            }),
        }
    }

    fn steam(&self, result: Result<(), SteamError>) -> Got {
        let has_us = self.steam.has_us();
        Got::Steam { has_us, result }
    }

    fn download(&self, url: &str, limit: u64) -> Option<Vec<u8>> {
        self.read(url, limit, |reply| Some(reply.body))
    }

    /// `parse` gives nothing for an answer that isn't what it should be, such
    /// as the login page of a hotel's network.
    fn read<T>(&self, url: &str, limit: u64, parse: impl FnOnce(Reply) -> Option<T>) -> Option<T> {
        let address = Url::parse(url).ok()?;
        let reply = self.web.get(&address, limit, &|_| {});
        let read = reply
            .map_err(|e| e.to_string())
            .and_then(|reply| parse(reply).ok_or_else(|| UNEXPECTED.to_owned()));
        self.failing.note(url, read.as_ref().err().cloned());
        read.ok()
    }

    /// The pictures can be megabytes each, so a small copy is kept.
    fn news_picture(&self, url: &Url) -> Option<RgbImage> {
        let name = format!("{}.jpg", sha256_hex(url.as_str().as_bytes()));
        let kept = self.cache.join(name);
        if let Some(picture) = read_file(&kept, NEWS_WIDTH) {
            return Some(picture);
        }
        let bytes = self.download(url.as_str(), pictures::MAX_BYTES)?;
        let picture = pictures::read(&bytes, NEWS_WIDTH)?;
        if let Some(jpeg) = pictures::to_jpeg(&picture) {
            // Without a copy it is downloaded again next time.
            let _ = save(&kept, &jpeg);
        }
        Some(picture)
    }

    fn wall(&self, wall: Background, width: u32) -> Option<RgbImage> {
        let kept = |name: &str| self.walls.join(name);
        match wall {
            Background::Plain => None,
            Background::Castle => pictures::read(CASTLE, width),
            Background::Ruin => pictures::read(RUIN, width),
            Background::GreenRuin => ruin_in(100, width),
            Background::TealRuin => ruin_in(150, width),
            Background::BlueRuin => ruin_in(200, width),
            Background::PurpleRuin => ruin_in(250, width),
            Background::PinkRuin => ruin_in(300, width),
            Background::Own => read_file(&kept("own.jpg"), width),
            Background::Official if width == PREVIEW_WIDTH => {
                read_file(&kept("official.jpg"), width).or_else(|| {
                    let bytes = self.download(OFFICIAL_PREVIEW, pictures::MAX_BYTES)?;
                    pictures::read(&bytes, width)
                })
            }
            Background::Official => self.keep(&kept("official.jpg"), OFFICIAL_WALL, width),
            Background::OfficialTorches => {
                self.keep(&kept("official-torches.webp"), OFFICIAL_TORCHES, width)
            }
        }
    }

    /// Downloads a picture only once.
    fn keep(&self, kept: &Path, url: &str, width: u32) -> Option<RgbImage> {
        if let Some(picture) = read_file(kept, width) {
            return Some(picture);
        }
        let bytes = self.download(url, pictures::MAX_BYTES)?;
        let picture = pictures::read(&bytes, width)?;
        let _ = save(kept, &bytes);
        Some(picture)
    }

    /// Copied, so moving or deleting the original changes nothing.
    fn copy_wall(&self, from: &Path) -> Option<Got> {
        let picture = read_file(from, WALL_WIDTH)?;
        let copy = pictures::to_jpeg(&picture)?;
        Some(match save(&self.walls.join("own.jpg"), &copy) {
            Ok(()) => Got::Picture(picture),
            Err(e) => {
                log::note("saving the user's own background", &e);
                Got::NotSaved
            }
        })
    }
}

fn read_file(path: &Path, width: u32) -> Option<RgbImage> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > pictures::MAX_BYTES * 4 {
        return None;
    }
    pictures::read(&std::fs::read(path).ok()?, width)
}

fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        platform::create_private_dir(dir)?;
    }
    files::replace(path, bytes)
}

fn god(piece: Piece) -> Option<Got> {
    let symbol = |god: God, side: u32| {
        let symbol = image::load_from_memory(god.symbol());
        let symbol = symbol.inspect_err(|e| log::note("reading the symbol of a god", e));
        let symbol = symbol.ok()?.into_rgba8();
        if symbol.width().max(symbol.height()) <= side {
            return Some(Got::Symbol(symbol));
        }
        let symbol = image::DynamicImage::from(symbol);
        let small = symbol.resize(side, side, image::imageops::FilterType::Triangle);
        Some(Got::Symbol(small.into_rgba8()))
    };
    match piece {
        Piece::Wall(wall) => {
            let bytes = match wall {
                GodWall::Smooth => SMOOTH,
                GodWall::Stone => STONE,
                GodWall::Rough => ROUGH,
            };
            pictures::read(bytes, WALL_WIDTH).map(Got::Picture)
        }
        Piece::Cloth => pictures::read(CLOTH, WALL_WIDTH).map(Got::Picture),
        Piece::SmallCloth => pictures::read(CLOTH, SMALL_CLOTH).map(Got::Picture),
        Piece::Symbol(god) => symbol(god, u32::MAX),
        Piece::SmallSymbol(god) => symbol(god, SMALL_SYMBOL),
    }
}

/// The ruin with its colours turned by some degrees.
fn ruin_in(degrees: i32, width: u32) -> Option<RgbImage> {
    let mut ruin = pictures::read(RUIN, width)?;
    image::imageops::colorops::huerotate_in_place(&mut ruin, degrees);
    Some(ruin)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::clients::download::DownloadError;

    /// Answers every address with the same bytes and counts the questions.
    struct FakeWeb(Vec<u8>, Arc<AtomicUsize>);

    impl Web for FakeWeb {
        fn get(&self, _: &Url, limit: u64, _: &dyn Fn(u64)) -> Result<Reply, DownloadError> {
            self.1.fetch_add(1, Ordering::SeqCst);
            assert!(limit <= pictures::MAX_BYTES);
            if self.0.is_empty() {
                return Err(DownloadError::Http("offline".into()));
            }
            Ok(Reply {
                body: self.0.clone(),
                ..Default::default()
            })
        }
        fn head(&self, _: &Url) -> Result<Reply, DownloadError> {
            unreachable!()
        }
    }

    fn sources(dir: &Path, body: &[u8]) -> (Sources, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let sources = Sources {
            web: Box::new(FakeWeb(body.to_vec(), asked.clone())),
            answers: Box::new(|_| true),
            graphics: Box::new(Found::default),
            cache: dir.join("cache"),
            walls: dir.join("walls"),
            logs: Logs::new(dir.join("logs"), dir),
            game_files: dir.join("none"),
            has_rs3_open: Box::new(|_| false),
            steam: Steam {
                folders: vec![],
                exe: dir.join("lodestone"),
                options: "",
                settings: dir.to_owned(),
                is_open: Box::new(|| false),
            },
            failing: Failing::default(),
        };
        (sources, asked)
    }

    #[test]
    fn only_a_new_cause_goes_to_the_log() {
        let failing = Failing::default();
        let offline = || Some("offline".to_owned());
        assert!(failing.note("a", offline()));
        assert!(!failing.note("a", offline()));
        assert!(failing.note("b", offline()));
        assert!(failing.note("a", Some("HTTP 500".into())));
        failing.note("a", None);
        assert!(failing.note("a", Some("HTTP 500".into())));
    }

    #[test]
    fn an_answer_that_makes_no_sense_goes_to_the_log_once() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, _) = sources(dir.path(), b"<html>please log in to this wifi");
        let game = Game::OldSchool;
        for _ in 0..2 {
            for want in [Want::News(game), Want::Notice(game), Want::Update] {
                assert!(sources.get(&want).is_none());
            }
            for url in [game.news_feed(), game.notice(), update::LATEST] {
                assert!(!sources.failing.note(url, Some(UNEXPECTED.into())), "{url}");
            }
        }
    }

    #[test]
    fn a_picture_that_cannot_be_saved_is_not_called_a_bad_picture() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, _) = sources(dir.path(), b"");
        let picture = dir.path().join("mine.jpg");
        std::fs::write(&picture, jpeg()).unwrap();
        // No folder can be made there.
        std::fs::write(dir.path().join("walls"), "").unwrap();
        let got = sources.get(&Want::NewWall(picture));
        assert!(matches!(got, Some(Got::NotSaved)));
    }

    fn jpeg() -> Vec<u8> {
        pictures::to_jpeg(&RgbImage::new(1200, 600)).unwrap()
    }

    fn size(got: Option<Got>) -> Option<(u32, u32)> {
        match got? {
            Got::Picture(p) => Some(p.dimensions()),
            _ => None,
        }
    }

    #[test]
    fn news_picture_is_downloaded_once() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, asked) = sources(dir.path(), &jpeg());
        let want = Want::Picture(Url::parse("https://example.com/../a?b=../c").unwrap());
        for _ in 0..2 {
            assert_eq!(size(sources.get(&want)), Some((900, 450)));
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert_eq!(
            std::fs::read_dir(dir.path().join("cache")).unwrap().count(),
            1
        );
    }

    #[test]
    fn damaged_copy_is_downloaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, asked) = sources(dir.path(), &jpeg());
        let want = Want::Picture(Url::parse("https://example.com/a").unwrap());
        sources.get(&want).unwrap();
        let copy = std::fs::read_dir(dir.path().join("cache")).unwrap().next();
        std::fs::write(copy.unwrap().unwrap().path(), "half a pic").unwrap();
        assert!(sources.get(&want).is_some());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn built_in_walls_need_no_internet() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, asked) = sources(dir.path(), b"");
        let has_file = |wall: &Background| {
            wall.is_official() || matches!(wall, Background::Own | Background::Plain)
        };
        let mut seen: Vec<RgbImage> = Vec::new();
        for wall in Background::ALL.into_iter().filter(|wall| !has_file(wall)) {
            let Some(Got::Picture(picture)) = sources.get(&Want::Preview(wall)) else {
                panic!("{wall:?}");
            };
            assert_eq!(picture.dimensions(), (400, 250));
            assert!(!seen.contains(&picture), "{wall:?} looks like another");
            seen.push(picture);
        }
        for wall in [
            Background::Official,
            Background::OfficialTorches,
            Background::Own,
        ] {
            assert!(sources.get(&Want::Wall(wall)).is_none());
        }
        assert_eq!(asked.load(Ordering::SeqCst), 2, "only the official ones");
    }

    #[test]
    fn a_banner_needs_no_internet() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, asked) = sources(dir.path(), b"");
        let size = |piece| match sources.get(&Want::God(piece)) {
            Some(Got::Picture(picture)) => picture.dimensions(),
            Some(Got::Symbol(symbol)) => symbol.dimensions(),
            _ => panic!("{piece:?}"),
        };
        for wall in [GodWall::Smooth, GodWall::Stone, GodWall::Rough] {
            assert_eq!(size(Piece::Wall(wall)), (1600, 770), "{wall:?}");
        }
        assert_eq!(size(Piece::Cloth), (584, 1556));
        assert_eq!(size(Piece::SmallCloth).0, SMALL_CLOTH);
        let (width, height) = size(Piece::Symbol(God::Saradomin));
        assert_eq!(width.max(height), 320);
        let (width, height) = size(Piece::SmallSymbol(God::Saradomin));
        assert_eq!(width.max(height), SMALL_SYMBOL);
        assert_eq!(asked.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn official_wall_is_kept_and_its_preview_uses_that_copy() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, asked) = sources(dir.path(), &jpeg());
        assert!(sources.get(&Want::Preview(Background::Official)).is_some());
        assert!(sources.get(&Want::Wall(Background::Official)).is_some());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        for want in [Want::Wall, Want::Preview] {
            assert!(sources.get(&want(Background::Official)).is_some());
        }
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        for want in [Want::Preview, Want::Wall] {
            assert!(sources.get(&want(Background::OfficialTorches)).is_some());
        }
        assert_eq!(asked.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn own_wall_is_a_copy_and_a_bad_file_keeps_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, _) = sources(dir.path(), b"");
        let original = dir.path().join("holiday.jpg");
        std::fs::write(&original, jpeg()).unwrap();
        assert!(sources.get(&Want::NewWall(original.clone())).is_some());
        std::fs::write(&original, "not a picture").unwrap();
        assert!(sources.get(&Want::NewWall(original)).is_none());
        assert!(sources.get(&Want::NewWall(dir.path().into())).is_none());
        let own = Want::Wall(Background::Own);
        assert_eq!(size(sources.get(&own)), Some((1200, 600)));
    }

    #[test]
    fn answers_come_back_and_wake_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let (sources, _) = sources(dir.path(), b"");
        let (woken, wakes) = channel();
        let woken = Mutex::new(woken);
        let loader = Loader::new(sources, move || {
            let _ = woken.lock().unwrap().send(());
        });
        for game in Game::ALL {
            loader.ask(Want::News(game));
            loader.ask(Want::News(game));
        }
        for _ in Game::ALL {
            wakes.recv_timeout(Duration::from_secs(10)).unwrap();
            let (want, got) = loader.answer().unwrap();
            assert!(matches!(want, Want::News(_)) && got.is_none());
        }
        // Each was asked for once.
        assert!(!loader.is_waiting());
        assert!(wakes.recv_timeout(Duration::from_millis(50)).is_err());
        assert!(loader.answer().is_none());
        loader.ask(Want::News(Game::OldSchool));
        assert!(loader.is_waiting());
    }
}
