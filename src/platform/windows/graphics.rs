//! Which graphics card a program uses: Windows keeps a list of programs for
//! that, which its own settings show under Display, Graphics.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{game_folders, games_home, registry, settings_dir};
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
        Graphics::Any | Graphics::NvidiaFix => None,
    };
    let mut programs = started_by_games();
    programs.push(game.get_program().into());
    if let Err(e) = list.choose(kind, &programs) {
        crate::log::note("choosing a graphics card", &e);
    }
}

/// Some games start another program, which then draws.
fn started_by_games() -> Vec<PathBuf> {
    let shared = game_folders().into_iter();
    let runescape = shared.map(|jagex| jagex.join(r"launcher\rs2client.exe"));
    let java = games_home().join(r"hdos\jre\bin");
    let hdos = ["java.exe", "javaw.exe"].map(|name| java.join(name));
    runescape.chain(hdos).filter(|p| p.is_file()).collect()
}

struct List {
    key: String,
    /// The file with what Lodestone wrote in the list. The rest is the user's.
    ours: PathBuf,
}

impl List {
    fn choose(&self, kind: Option<Kind>, programs: &[PathBuf]) -> io::Result<()> {
        let before = self.ours();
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
            let stays = wanted.is_some() && Path::new(program).is_file();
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
            {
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

    fn ours(&self) -> BTreeMap<String, String> {
        let file = std::fs::read(&self.ours).unwrap_or_default();
        serde_json::from_slice(&file).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: Option<&str> = Some("GpuPreference=2;");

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
        list.choose(Some(Kind::Fast), &[old.clone()]).unwrap();
        assert_eq!(now(&old).as_deref(), FAST);
        std::fs::remove_file(&old).unwrap();
        list.choose(Some(Kind::Fast), &[]).unwrap();
        assert_eq!(now(&old), None);
        // And so does every choice when the system chooses again.
        let other = program("other.exe");
        list.choose(Some(Kind::Fast), &[other.clone()]).unwrap();
        list.choose(None, &[]).unwrap();
        assert_eq!(now(&other), None);
        assert_eq!(now(&users).as_deref(), Some("GpuPreference=1;"));
    }
}
