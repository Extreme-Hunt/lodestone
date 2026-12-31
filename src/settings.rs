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
    pub characters: Vec<Character>,
    pub needs_sign_in: bool,
}

impl Settings {
    pub fn default_path() -> PathBuf {
        crate::platform::settings_dir().join("settings.json")
    }

    pub fn load(path: &Path) -> Result<Settings, SettingsError> {
        match crate::files::patiently(|| fs::read(path)) {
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
            characters: vec![Character {
                account_id: "a1".into(),
                display_name: "Zezima".into(),
            }],
            needs_sign_in: false,
        }
    }

    #[test]
    fn settings_of_0_5_0_load() {
        // Every account had a RuneLite folder of its own.
        let old = r#"{"accounts":[{"sub":"1","nickname":"Main","runelite_home":"/old/Alt",
            "characters":[],"needs_sign_in":false}],"runelite_app":null,"rs3_installed_id":null,
            "rs3_installed_version":null,"old_school_installed_id":null,"old_school_installed_version":null}"#;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, old).unwrap();
        assert_eq!(Settings::load(&path).unwrap().accounts[0].sub, "1");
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
    fn settings_invalid_error_hides_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{\"accounts\": \"SECRETVALUE\"}").unwrap();
        let err = Settings::load(&path).map(|_| ()).unwrap_err();
        assert!(!err.to_string().contains("SECRETVALUE"));
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_is_held_for_a_moment_is_read_after_all() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = Settings {
            accounts: vec![entry()],
            ..Settings::default()
        };
        settings.save(&path).unwrap();
        let allow = |mode| {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(&path, mode).unwrap();
        };
        allow(0o000);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(100));
                allow(0o600);
            });
            assert_eq!(Settings::load(&path).unwrap().accounts.len(), 1);
        });
    }
}
