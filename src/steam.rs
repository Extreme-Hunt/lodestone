//! Lodestone in the user's Steam library, as a game from elsewhere. Steam keeps
//! those in a file for each of its users.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::files;

const NAME: &str = "Lodestone";
/// Steam knows games from elsewhere by a number with the highest bit set.
const ID: [u8; 4] = 0xEC1A_5704_u32.to_le_bytes();
/// The number of somebody's folder is that of their account, minus this.
const FIRST_ACCOUNT: u64 = 76_561_197_960_265_728;

/// Steam on this computer, and what it has to start.
pub struct Steam {
    /// Steam's own folder. The first one that somebody uses counts.
    pub folders: Vec<PathBuf>,
    pub exe: PathBuf,
    /// What has to come after it, if anything.
    pub options: &'static str,
    /// Where the icon goes.
    pub settings: PathBuf,
    pub is_open: Box<dyn Fn() -> bool + Send + Sync>,
}

#[derive(Debug, thiserror::Error)]
pub enum SteamError {
    /// It would write its own list over ours.
    #[error("Steam is still open. Close it and try again")]
    Open,
    #[error("Steam’s list of games is not what Lodestone expects, so it stays as it is")]
    Unknown,
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl Steam {
    /// Whether this Lodestone is in the library. `None` without Steam, or when
    /// nobody has signed in to it yet.
    pub fn has_us(&self) -> Option<bool> {
        // Whoever tries to add it hears what is wrong with the list.
        let list = read(&self.list()?).unwrap_or_default();
        let exe = self.quoted_exe()?;
        let can_start = |game: &Game| {
            self.options.is_empty()
                || text(game, "LaunchOptions").is_some_and(|text| !text.is_empty())
        };
        let is_this =
            |game: &Game| is_ours(game) && text(game, "exe") == Some(&exe) && can_start(game);
        Some(list.games.iter().any(is_this))
    }

    pub fn set(&self, on: bool) -> Result<(), SteamError> {
        let file = self.list().ok_or(ErrorKind::NotFound).map_err(io_error)?;
        if (self.is_open)() {
            return Err(SteamError::Open);
        }
        let mut list = read(&file)?;
        let ours = list.games.iter().position(is_ours);
        match ours {
            // Of one that was moved, what the user changed in Steam stays.
            Some(at) if on => {
                for (key, value) in self.place()? {
                    put(&mut list.games[at], &key, value);
                }
                let key = "LaunchOptions";
                if text(&list.games[at], key).is_none_or(Vec::is_empty) {
                    let options = Value::Text(self.options.into());
                    put(&mut list.games[at], key.as_bytes(), options);
                }
            }
            None if on => list.games.push(self.game()?),
            Some(at) => drop(list.games.remove(at)),
            None => {}
        }
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        Ok(files::replace(&file, &list.bytes())?)
    }

    fn list(&self) -> Option<PathBuf> {
        let users = self.folders.iter().find_map(|folder| user(folder));
        Some(users?.join("config").join("shortcuts.vdf"))
    }

    /// Steam wants it in quotes.
    fn quoted_exe(&self) -> Option<Vec<u8>> {
        quoted(&self.exe)
    }

    /// Where it is.
    fn place(&self) -> Result<Game, SteamError> {
        let (Some(exe), Some(folder)) = (self.quoted_exe(), self.exe.parent().and_then(quoted))
        else {
            return Err(io_error(ErrorKind::InvalidFilename).into());
        };
        Ok(vec![
            (b"Exe".to_vec(), Value::Text(exe)),
            (b"StartDir".to_vec(), Value::Text(folder)),
        ])
    }

    fn game(&self) -> Result<Game, SteamError> {
        let icon = self.settings.join("steam.png");
        files::replace(&icon, crate::ui::APP_ICON_PNG)?;
        let icon = icon.to_str().unwrap_or_default().as_bytes().to_vec();
        let text = |key: &str, text: &[u8]| (key.as_bytes().to_vec(), Value::Text(text.to_vec()));
        let number = |key: &str, number| (key.as_bytes().to_vec(), Value::Other(NUMBER, number));
        let yes = 1_u32.to_le_bytes().to_vec();
        let mut game = vec![
            number("appid", ID.to_vec()),
            text("AppName", NAME.as_bytes()),
        ];
        game.extend(self.place()?);
        game.extend([
            text("icon", &icon),
            text("LaunchOptions", self.options.as_bytes()),
            number("AllowDesktopConfig", yes.clone()),
            number("AllowOverlay", yes),
            (b"tags".to_vec(), Value::Map(vec![])),
        ]);
        Ok(game)
    }
}

fn io_error(kind: ErrorKind) -> io::Error {
    kind.into()
}

fn quoted(path: &Path) -> Option<Vec<u8>> {
    let path = path.to_str().filter(|path| !path.contains(['"', '\0']))?;
    Some(format!("\"{path}\"").into_bytes())
}

/// The folder of who used Steam last.
fn user(steam: &Path) -> Option<PathBuf> {
    let users = steam.join("userdata");
    let known = fs::read_to_string(steam.join("config").join("loginusers.vdf"));
    let last = known.ok().and_then(|known| last_user(&known));
    if let Some(last) = last {
        return Some(users.join(last.to_string())).filter(|folder| folder.is_dir());
    }
    // "0" and "anonymous" are nobody's.
    let is_somebody = |name: &str| name.parse::<u32>().is_ok_and(|id| id > 0);
    let all = fs::read_dir(users).ok()?.flatten();
    let mut all = all.filter(|entry| entry.file_name().to_str().is_some_and(is_somebody));
    let only = all.next()?;
    all.next().is_none().then(|| only.path())
}

/// From `"<number>" { "MostRecent" "1" … }`.
fn last_user(known: &str) -> Option<u64> {
    // Somebody's own name can have a quote in it.
    let known = known.replace(r"\\", "").replace(r#"\""#, "");
    let mut words = known.split('"').skip(1).step_by(2);
    let (mut user, mut last) = (None, None);
    while let Some(word) = words.next() {
        if let Some(id) = word.parse::<u64>().ok().filter(|id| *id > FIRST_ACCOUNT) {
            user = Some(id - FIRST_ACCOUNT);
        } else if word.eq_ignore_ascii_case("MostRecent") && words.next() == Some("1") {
            last = user;
        }
    }
    last
}

/// What Steam writes: names with values, each with its kind before it.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Map(Map),
    Text(Vec<u8>),
    /// Numbers of any kind, as they are in the file.
    Other(u8, Vec<u8>),
}

type Map = Vec<(Vec<u8>, Value)>;
type Game = Map;

const MAP: u8 = 0;
const TEXT: u8 = 1;
const NUMBER: u8 = 2;
const END: u8 = 8;

#[derive(Default)]
struct List {
    games: Vec<Game>,
}

fn read(file: &Path) -> Result<List, SteamError> {
    let bytes = match fs::read(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(List::default()),
        bytes => bytes?,
    };
    List::from_bytes(&bytes).ok_or(SteamError::Unknown)
}

impl List {
    /// Only when writing it again gives exactly the same file. So nothing of
    /// other games can get lost.
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes;
        let [(name, Value::Map(games))] = <[_; 1]>::try_from(map(&mut rest, 0)?).ok()? else {
            return None;
        };
        let games = games.into_iter().map(|(_, game)| match game {
            Value::Map(game) => Some(game),
            _ => None,
        });
        let list = Self {
            games: games.collect::<Option<_>>()?,
        };
        (name == b"shortcuts" && list.bytes() == bytes).then_some(list)
    }

    fn bytes(&self) -> Vec<u8> {
        let games = self.games.iter().enumerate();
        let games = games.map(|(at, game)| (at.to_string().into(), Value::Map(game.clone())));
        let mut all = vec![];
        write(
            &mut all,
            &[(b"shortcuts".to_vec(), Value::Map(games.collect()))],
        );
        all
    }
}

fn map(rest: &mut &[u8], depth: usize) -> Option<Map> {
    let mut all = vec![];
    loop {
        let (kind, after) = rest.split_first()?;
        *rest = after;
        if *kind == END {
            return Some(all);
        }
        let key = word(rest)?;
        let value = match *kind {
            MAP if depth < 8 => Value::Map(map(rest, depth + 1)?),
            TEXT => Value::Text(word(rest)?),
            // Whole and broken numbers, a colour and a pointer.
            NUMBER | 3 | 4 | 6 => Value::Other(*kind, bytes(rest, 4)?),
            7 | 10 => Value::Other(*kind, bytes(rest, 8)?),
            _ => return None,
        };
        all.push((key, value));
    }
}

fn word(rest: &mut &[u8]) -> Option<Vec<u8>> {
    let end = rest.iter().position(|byte| *byte == 0)?;
    let word = bytes(rest, end);
    *rest = &rest[1..];
    word
}

fn bytes(rest: &mut &[u8], count: usize) -> Option<Vec<u8>> {
    let (these, after) = rest.split_at_checked(count)?;
    *rest = after;
    Some(these.to_vec())
}

fn write(all: &mut Vec<u8>, map: &[(Vec<u8>, Value)]) {
    for (key, value) in map {
        all.push(match value {
            Value::Map(_) => MAP,
            Value::Text(_) => TEXT,
            Value::Other(kind, _) => *kind,
        });
        all.extend(key);
        all.push(0);
        match value {
            Value::Map(map) => write(all, map),
            Value::Text(text) => {
                all.extend(text);
                all.push(0);
            }
            Value::Other(_, bytes) => all.extend(bytes),
        }
    }
    all.push(END);
}

/// Steam has written the same names with and without capitals.
fn get<'a>(game: &'a Game, key: &str) -> Option<&'a Value> {
    let found = game
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key.as_bytes()));
    found.map(|(_, value)| value)
}

fn text<'a>(game: &'a Game, key: &str) -> Option<&'a Vec<u8>> {
    match get(game, key)? {
        Value::Text(text) => Some(text),
        _ => None,
    }
}

fn put(game: &mut Game, key: &[u8], value: Value) {
    match game.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
        Some((_, old)) => *old = value,
        None => game.push((key.to_vec(), value)),
    }
}

fn is_ours(game: &Game) -> bool {
    get(game, "appid") == Some(&Value::Other(NUMBER, ID.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Steam writes it, with one game and a kind of number that Lodestone
    /// never uses.
    const THEIRS: &[u8] = b"\0shortcuts\0\
        \x000\0\
        \x02appid\0\x01\x02\x03\x84\
        \x01AppName\0Some game\0\
        \x01Exe\0\"/games/some game\"\0\
        \x02LastPlayTime\0\x08\x00\x01\x08\
        \x07Size\0\x01\x02\x03\x04\x05\x06\x07\x08\
        \0tags\0\x010\0favourite\0\x08\
        \x08\x08\x08";

    struct Setup {
        dir: tempfile::TempDir,
        steam: Steam,
    }

    impl Setup {
        /// With Steam, and two people who use it. The second did so last.
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let folder = dir.path().join("Steam");
            for user in ["0", "11", "22", "anonymous"] {
                fs::create_dir_all(folder.join("userdata").join(user)).unwrap();
            }
            fs::create_dir(folder.join("config")).unwrap();
            let users = [11, 22].map(|id| {
                let last = u8::from(id == 22);
                let id = FIRST_ACCOUNT + id;
                format!("\t\"{id}\"\n\t{{\n\t\t\"PersonaName\"\t\t\"me \\\" and {{\"\n\t\t\"MostRecent\"\t\t\"{last}\"\n\t}}\n")
            });
            let users = format!("\"users\"\n{{\n{}}}\n", users.concat());
            fs::write(folder.join("config/loginusers.vdf"), users).unwrap();
            let steam = Steam {
                folders: vec![dir.path().join("none"), folder],
                exe: dir.path().join("Lodestone.exe"),
                options: "",
                settings: dir.path().join("settings"),
                is_open: Box::new(|| false),
            };
            fs::create_dir(&steam.settings).unwrap();
            Self { dir, steam }
        }

        fn list(&self) -> PathBuf {
            let user = self.dir.path().join("Steam/userdata/22");
            user.join("config").join("shortcuts.vdf")
        }

        fn write(&self, bytes: &[u8]) {
            fs::create_dir_all(self.list().parent().unwrap()).unwrap();
            fs::write(self.list(), bytes).unwrap();
        }
    }

    #[test]
    fn lodestone_comes_in_the_library_and_goes_again() {
        let s = Setup::new();
        assert_eq!(s.steam.has_us(), Some(false));
        s.steam.set(true).unwrap();
        assert_eq!(s.steam.has_us(), Some(true));
        let list = read(&s.list()).unwrap();
        let game = &list.games[0];
        assert_eq!(text(game, "appname").unwrap(), b"Lodestone");
        let exe = format!("\"{}\"", s.steam.exe.display());
        assert_eq!(text(game, "exe").unwrap(), exe.as_bytes());
        let icon = text(game, "icon").unwrap();
        assert!(image::open(std::str::from_utf8(icon).unwrap()).is_ok());
        s.steam.set(true).unwrap();
        assert_eq!(read(&s.list()).unwrap().games.len(), 1, "once is enough");
        s.steam.set(false).unwrap();
        assert_eq!(s.steam.has_us(), Some(false));
        s.steam.set(false).unwrap();
    }

    #[test]
    fn what_lodestone_needs_to_start_is_there_unless_the_user_changed_it() {
        let mut s = Setup::new();
        let options = |s: &Setup| {
            let list = read(&s.list()).unwrap();
            String::from_utf8(text(&list.games[0], "LaunchOptions").unwrap().clone()).unwrap()
        };
        s.steam.set(true).unwrap();
        assert_eq!(options(&s), "");
        assert_eq!(s.steam.has_us(), Some(true));
        // One that wouldn't start can be added again.
        s.steam.options = "--first";
        assert_eq!(s.steam.has_us(), Some(false));
        s.steam.set(true).unwrap();
        assert_eq!(s.steam.has_us(), Some(true));
        assert_eq!(options(&s), "--first");
        s.steam.options = "--second";
        s.steam.set(true).unwrap();
        assert_eq!(options(&s), "--first", "it may be the user's own");
        s.steam.set(false).unwrap();
        s.steam.set(true).unwrap();
        assert_eq!(options(&s), "--second");
    }

    #[test]
    fn other_games_stay_as_they_are() {
        let s = Setup::new();
        s.write(THEIRS);
        s.steam.set(true).unwrap();
        let list = read(&s.list()).unwrap();
        assert_eq!(list.games.len(), 2);
        assert_eq!(list.games[0], List::from_bytes(THEIRS).unwrap().games[0]);
        s.steam.set(false).unwrap();
        assert_eq!(fs::read(s.list()).unwrap(), THEIRS);
    }

    #[test]
    fn a_list_that_lodestone_doesnt_know_stays() {
        let s = Setup::new();
        let cut = &THEIRS[..THEIRS.len() - 1];
        let more = [THEIRS, b"more"].concat();
        let kind = b"\0shortcuts\0\x000\0\x05a\0b\0\0\x08\x08\x08";
        for bytes in [&b""[..], b"text", cut, &more, kind] {
            s.write(bytes);
            assert_eq!(s.steam.has_us(), Some(false));
            assert!(matches!(s.steam.set(true), Err(SteamError::Unknown)));
            assert_eq!(fs::read(s.list()).unwrap(), bytes);
        }
        // Without an end.
        s.write(&[&b"\0shortcuts\0"[..], &b"\0a\0".repeat(100_000)].concat());
        assert!(s.steam.set(true).is_err());
    }

    #[test]
    fn nothing_changes_while_steam_is_open() {
        let mut s = Setup::new();
        s.steam.is_open = Box::new(|| true);
        assert!(matches!(s.steam.set(true), Err(SteamError::Open)));
        assert!(!s.list().exists());
    }

    #[test]
    fn a_lodestone_that_was_moved_is_added_again_in_its_place() {
        let mut s = Setup::new();
        s.steam.set(true).unwrap();
        let mut list = read(&s.list()).unwrap();
        let favourite = Value::Map(vec![(b"0".to_vec(), Value::Text(b"favourite".to_vec()))]);
        let theirs = [
            ("tags", favourite),
            ("AppName", Value::Text(b"Mine".to_vec())),
            ("LaunchOptions", Value::Text(b"mangohud %command%".to_vec())),
            ("icon", Value::Text(b"/my/icon.png".to_vec())),
            ("AllowOverlay", Value::Other(NUMBER, vec![0; 4])),
        ];
        for (key, value) in &theirs {
            put(&mut list.games[0], key.as_bytes(), value.clone());
        }
        s.write(&list.bytes());
        s.steam.exe = s.dir.path().join("new/Lodestone.exe");
        assert_eq!(s.steam.has_us(), Some(false));
        s.steam.set(true).unwrap();
        assert_eq!(s.steam.has_us(), Some(true));
        let list = read(&s.list()).unwrap();
        assert_eq!(list.games.len(), 1);
        for (key, value) in &theirs {
            assert_eq!(get(&list.games[0], key), Some(value));
        }
    }

    #[test]
    fn the_folder_of_somebody_else_is_never_used() {
        let s = Setup::new();
        fs::remove_dir(s.dir.path().join("Steam/userdata/22")).unwrap();
        assert_eq!(s.steam.has_us(), None);
        assert!(s.steam.set(true).is_err());
    }

    #[test]
    fn without_somebody_who_uses_steam_there_is_nothing_to_add_to() {
        let s = Setup::new();
        let known = s.dir.path().join("Steam/config/loginusers.vdf");
        fs::remove_file(known).unwrap();
        // Which of the two it is can't be known.
        assert_eq!(s.steam.has_us(), None);
        assert!(s.steam.set(true).is_err());
        fs::remove_dir(s.dir.path().join("Steam/userdata/11")).unwrap();
        assert_eq!(s.steam.has_us(), Some(false));
        fs::remove_dir_all(s.dir.path().join("Steam")).unwrap();
        assert_eq!(s.steam.has_us(), None);
    }
}
