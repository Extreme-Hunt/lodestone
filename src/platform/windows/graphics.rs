//! Which graphics card a program uses: Windows keeps a list of programs for
//! that, which its own settings show under Display, Graphics.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{RS3_ENTRY, game_folders, games_home, registry, settings_dir};
use crate::clients::hdos;
use crate::files;
use crate::graphics::{Card, Found, Graphics, Kind};

const LIST: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

pub fn graphics(cards: Vec<Card>) -> Found {
    let has = |kind| cards.iter().any(|card| card.kind == kind);
    Found {
        can_choose: has(Kind::Fast) && has(Kind::Economical),
        cards,
        ..Found::default()
    }
}

/// A game starts without it too.
pub fn use_graphics(game: &mut Command, graphics: Graphics) {
    // A test must not touch the user's list.
    if cfg!(test) {
        return;
    }
    let list = List {
        key: LIST.into(),
        ours: settings_dir().join("graphics.json"),
    };
    let kind = match graphics {
        Graphics::Card(kind) => Some(kind),
        Graphics::NvidiaFix(kind) => kind,
        Graphics::Any => None,
    };
    let programs = programs(game, &games_home().join("hdos"), &game_folders());
    if let Err(e) = list.choose(kind, &programs) {
        crate::log::note("choosing a graphics card", &e);
    }
}

/// The game, and what it starts to draw with. That may not be there yet: both
/// download it the first time.
fn programs(game: &Command, hdos_home: &Path, jagex: &[PathBuf]) -> Vec<PathBuf> {
    let program = Path::new(game.get_program());
    let mut all = vec![program.to_owned()];
    if program.file_name() == Some(OsStr::new(RS3_ENTRY)) {
        all.extend(jagex.iter().map(|dir| dir.join(r"launcher\rs2client.exe")));
    }
    let launcher = Some(OsStr::new(hdos::LAUNCHER));
    if game
        .get_args()
        .any(|arg| Path::new(arg).file_name() == launcher)
    {
        all.extend(["java.exe", "javaw.exe"].map(|name| hdos_home.join(r"jre\bin").join(name)));
    }
    // Windows compares the text, and only writes `\`.
    all.iter().map(|path| path.components().collect()).collect()
}

struct List {
    key: String,
    /// The file with what Lodestone wrote in the list. The rest is the user's.
    ours: PathBuf,
}

impl List {
    fn choose(&self, kind: Option<Kind>, programs: &[PathBuf]) -> io::Result<()> {
        let before = self.ours()?;
        let now = |program: &str| registry::text(&self.key, OsStr::new(program));
        let mut ours = before.clone();
        // What changed since then, the user did.
        ours.retain(|program, text| now(program).is_some_and(|now| now == text.as_str()));
        let wanted = kind.map(|kind| match kind {
            Kind::Economical => "GpuPreference=1;",
            Kind::Fast => "GpuPreference=2;",
        });
        let mut gone = vec![];
        ours.retain(|program, _| {
            // One that is still to be downloaded keeps its line.
            let path = Path::new(program);
            let stays = wanted.is_some() && (path.is_file() || programs.iter().any(|p| p == path));
            if !stays {
                gone.push(program.clone());
            }
            stays
        });
        for program in &gone {
            registry::delete(&self.key, OsStr::new(program))?;
        }
        let mut new = vec![];
        for program in programs.iter().filter_map(|program| program.to_str()) {
            if let Some(wanted) = wanted
                && (ours.contains_key(program) || now(program).is_none())
                && ours.get(program).is_none_or(|text| text != wanted)
            {
                // With the old text it would count as the user's when Lodestone
                // stops before the new one is there.
                registry::delete(&self.key, OsStr::new(program))?;
                ours.insert(program.to_owned(), wanted.to_owned());
                new.push((program, wanted));
            }
        }
        // First, or it would count as the user's when Lodestone stops here.
        if ours != before {
            files::replace(&self.ours, &serde_json::to_vec_pretty(&ours)?)?;
        }
        for (program, wanted) in new {
            registry::set(&self.key, OsStr::new(program), OsStr::new(wanted))?;
        }
        Ok(())
    }

    fn ours(&self) -> io::Result<BTreeMap<String, String>> {
        let file = match std::fs::read(&self.ours) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            // Perhaps only for a moment. It must not be written over.
            file => file?,
        };
        Ok(serde_json::from_slice(&file).unwrap_or_else(|e| {
            crate::log::note("reading graphics.json", &e);
            BTreeMap::new()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: Option<&str> = Some("GpuPreference=2;");

    #[test]
    fn the_programs_that_draw_are_named_as_windows_does() {
        let hdos = Path::new(r"C:\games\hdos");
        let jagex = [PathBuf::from(r"C:\ProgramData\Jagex")];
        let all = |game: &Command| -> Vec<String> {
            let all = programs(game, hdos, &jagex).into_iter();
            all.map(|p| p.into_os_string().into_string().unwrap())
                .collect()
        };
        let mut java = Command::new(Path::new(r"C:\games\java").join("bin/java.exe"));
        assert_eq!(all(&java), [r"C:\games\java\bin\java.exe"]);
        java.arg("-jar").arg(r"C:\other\hdos-launcher.jar");
        let hdos = [
            r"C:\games\java\bin\java.exe",
            r"C:\games\hdos\jre\bin\java.exe",
            r"C:\games\hdos\jre\bin\javaw.exe",
        ];
        assert_eq!(all(&java), hdos);
        let runescape = [
            r"C:\games\RuneScape.exe",
            r"C:\ProgramData\Jagex\launcher\rs2client.exe",
        ];
        assert_eq!(all(&Command::new(runescape[0])), runescape);
    }

    #[test]
    fn only_what_lodestone_wrote_is_changed() {
        let scratch = registry::Scratch::new("graphics");
        let dir = tempfile::tempdir().unwrap();
        let list = List {
            key: scratch.0.clone(),
            ours: dir.path().join("graphics.json"),
        };
        let program = |name: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, "").unwrap();
            path
        };
        let (java, users) = (program("java.exe"), program("users.exe"));
        let set = |path: &Path, text: &str| {
            registry::set(&list.key, path.as_os_str(), OsStr::new(text)).unwrap();
        };
        let now = |path: &Path| {
            let text = registry::text(&list.key, path.as_os_str());
            text.map(|text| text.into_string().unwrap())
        };
        set(&users, "GpuPreference=1;");
        let both = [java.clone(), users.clone()];

        list.choose(None, &both).unwrap();
        assert_eq!(now(&java), None, "nothing without a choice");
        list.choose(Some(Kind::Fast), &both).unwrap();
        assert_eq!(now(&java).as_deref(), FAST);
        assert_eq!(now(&users).as_deref(), Some("GpuPreference=1;"));
        list.choose(Some(Kind::Economical), &both).unwrap();
        assert_eq!(now(&java).as_deref(), Some("GpuPreference=1;"));

        // Changed in Windows itself.
        set(&java, "GpuPreference=2;");
        list.choose(Some(Kind::Economical), &both).unwrap();
        assert_eq!(now(&java).as_deref(), FAST);
        list.choose(None, &both).unwrap();
        assert_eq!(now(&java).as_deref(), FAST);

        // An older Java goes with its choice.
        let old = program("old.exe");
        list.choose(Some(Kind::Fast), std::slice::from_ref(&old))
            .unwrap();
        assert_eq!(now(&old).as_deref(), FAST);
        std::fs::remove_file(&old).unwrap();
        list.choose(Some(Kind::Fast), &[]).unwrap();
        assert_eq!(now(&old), None);
        // One that is still to be downloaded gets its choice before that.
        let later = dir.path().join("later.exe");
        for _ in 0..2 {
            list.choose(Some(Kind::Fast), std::slice::from_ref(&later))
                .unwrap();
            assert_eq!(now(&later).as_deref(), FAST);
        }
        list.choose(Some(Kind::Fast), &[]).unwrap();
        assert_eq!(now(&later), None);
        // And so does every choice when the system chooses again.
        let other = program("other.exe");
        list.choose(Some(Kind::Fast), std::slice::from_ref(&other))
            .unwrap();
        list.choose(None, &[]).unwrap();
        assert_eq!(now(&other), None);
        assert_eq!(now(&users).as_deref(), Some("GpuPreference=1;"));

        // A record that can't be read isn't an empty one.
        let record = std::fs::read(&list.ours).unwrap();
        std::fs::remove_file(&list.ours).unwrap();
        std::fs::create_dir(&list.ours).unwrap();
        assert!(list.choose(Some(Kind::Fast), &both).is_err());
        std::fs::remove_dir(&list.ours).unwrap();
        std::fs::write(&list.ours, record).unwrap();

        // When the record can't be written, nothing stays that looks like the
        // user's own.
        list.choose(Some(Kind::Fast), std::slice::from_ref(&other))
            .unwrap();
        std::fs::create_dir(files::unfinished(&list.ours)).unwrap();
        let failed = list.choose(Some(Kind::Economical), std::slice::from_ref(&other));
        assert!(failed.is_err());
        assert_eq!(now(&other), None);
    }
}
