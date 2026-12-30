use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::auth::api::Character;

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("could not read or write the settings file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the settings file is not valid; fix or delete {0}")]
    Invalid(PathBuf),
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Settings {
    pub accounts: Vec<AccountEntry>,
    pub runelite_app: Option<PathBuf>,
    pub rs3_installed_id: Option<String>,
    pub rs3_installed_version: Option<String>,
    pub old_school_installed_id: Option<String>,
    pub old_school_installed_version: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AccountEntry {
    pub sub: String,
    pub nickname: String,
    /// Only when the user chose one. Up to 0.5.0 every account had its own, in
    /// `runelite_home`; that isn't read any more.
    #[serde(default)]
    pub runelite_folder: Option<PathBuf>,
    pub characters: Vec<Character>,
    pub needs_sign_in: bool,
}

impl AccountEntry {
    /// The folder that RuneLite sees as the home folder, and puts `.runelite`
    /// in. `home` is the user's own.
    pub fn runelite_home<'a>(&'a self, home: &'a Path) -> &'a Path {
        self.runelite_folder.as_deref().unwrap_or(home)
    }
}

impl Settings {
    pub fn default_path() -> PathBuf {
        crate::platform::settings_dir().join("settings.json")
    }

    pub fn load(path: &Path) -> Result<Settings, SettingsError> {
        match fs::read(path) {
            Ok(bytes) => {
                serde_json::from_slice(&bytes).map_err(|_| SettingsError::Invalid(path.into()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let dir = path.parent().unwrap_or(Path::new("."));
        if !dir.exists() {
            crate::platform::create_private_dir(dir)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::from)?;
        Ok(crate::files::replace(path, &json)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry() -> AccountEntry {
        AccountEntry {
            sub: "sub-1".into(),
            nickname: "Main".into(),
            runelite_folder: Some("/tmp/home".into()),
            characters: vec![Character {
                account_id: "a1".into(),
                display_name: "Zezima".into(),
            }],
            needs_sign_in: false,
        }
    }

    #[test]
    fn every_account_of_older_settings_uses_the_home_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let account = |sub: &str, home: &str| {
            format!(
                r#"{{"sub":"{sub}","nickname":"Main","runelite_home":"{home}","characters":[],"needs_sign_in":false}}"#
            )
        };
        let (first, second) = (account("1", "/home/me"), account("2", "/old/Alt"));
        let old = format!(
            r#"{{"accounts":[{first},{second}],"runelite_app":null,"rs3_installed_id":null,
            "rs3_installed_version":null,"old_school_installed_id":null,"old_school_installed_version":null}}"#
        );
        std::fs::write(&path, old).unwrap();
        let mut settings = Settings::load(&path).unwrap();
        let home = Path::new("/home/me");
        for account in &settings.accounts {
            assert_eq!(account.runelite_home(home), home);
        }
        // One that is chosen from now on counts, also after a restart.
        settings.accounts[1].runelite_folder = Some("/old/Alt".into());
        settings.save(&path).unwrap();
        let settings = Settings::load(&path).unwrap();
        assert_eq!(settings.accounts[0].runelite_home(home), home);
        assert_eq!(
            settings.accounts[1].runelite_home(home),
            Path::new("/old/Alt")
        );
    }

    #[test]
    fn settings_missing_file_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings::load(&dir.path().join("nope.json")).unwrap();
        assert!(s.accounts.is_empty());
    }

    #[test]
    fn settings_roundtrip_and_no_secret_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/settings.json");
        let s = Settings {
            accounts: vec![entry()],
            rs3_installed_version: Some("1.2".into()),
            ..Default::default()
        };
        s.save(&path).unwrap();
        let back = Settings::load(&path).unwrap();
        assert_eq!(back.accounts, vec![entry()]);
        assert_eq!(back.rs3_installed_version.as_deref(), Some("1.2"));
        let raw = std::fs::read_to_string(&path).unwrap().to_lowercase();
        for word in ["token", "session", "secret"] {
            assert!(!raw.contains(word), "found {word}");
        }
    }

    #[test]
    fn settings_save_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        Settings::default().save(&path).unwrap();
        Settings::default().save(&path).unwrap();
        let names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec!["settings.json"]);
    }

    #[test]
    fn settings_invalid_error_hides_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{\"accounts\": \"SECRETVALUE\"}").unwrap();
        let err = Settings::load(&path).map(|_| ()).unwrap_err();
        assert!(!err.to_string().contains("SECRETVALUE"));
    }
}
