//! Account lifecycle: add (with re-auth subject check), validate/renew the
//! game session, and remove. Secrets live only in the `SecretStore`.

use std::path::{Path, PathBuf};

use crate::auth::AuthError;
use crate::auth::api::{AuthApi, Character};
use crate::auth::consts::{LAUNCHER_CLIENT_ID, PROFILES_DIR};
use crate::auth::idtoken::{JwksSource, verify_id_token};
use crate::auth::login::NewAccount;
use crate::log;
use crate::secret::Secret;
use crate::settings::{AccountEntry, Settings};
use crate::store::{AccountSecrets, SecretStore, StoreError};

pub enum SessionStatus {
    Ready {
        session_id: Secret,
        characters: Vec<Character>,
    },
    NeedsSignIn,
    Offline,
}

impl std::fmt::Debug for SessionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready { characters, .. } => f
                .debug_struct("Ready")
                .field("characters", characters)
                .finish_non_exhaustive(),
            Self::NeedsSignIn => f.write_str("NeedsSignIn"),
            Self::Offline => f.write_str("Offline"),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("signed in as a different account (expected {expected}, got {got})")]
    WrongAccount { expected: String, got: String },
    #[error("no such account")]
    NotFound,
    #[error("secure storage failed: {0}")]
    Store(StoreError),
    #[error(transparent)]
    Auth(AuthError),
}

pub struct Accounts<'a> {
    pub store: &'a dyn SecretStore,
    pub api: &'a dyn AuthApi,
    pub jwks: &'a dyn JwksSource,
    /// The user's home folder: the first account's RuneLite home, and where
    /// `PROFILES_DIR` lives. Injected so tests never look at the real one.
    pub home: &'a Path,
}

/// Keeps `[A-Za-z0-9 _-]`.
fn sanitise(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
        .collect()
}

/// Where a new account's RuneLite runs from.
#[derive(Debug, PartialEq)]
pub enum DefaultHome {
    /// A folder chosen by the usual rules (real home, or one named after the account).
    Fresh(PathBuf),
    /// An existing RuneLite profile folder that no account uses yet.
    Reused(PathBuf),
}

/// The first account uses the real home. A later one reuses the single
/// folder in `<home>/PROFILES_DIR` that holds a `.runelite` folder and is
/// not already an account's RuneLite home (e.g. an existing `alt` folder);
/// with none or several such folders it gets its own folder, named after the
/// nickname (or `sub` when the nickname sanitises to nothing). That name is
/// valid on every system and differs from the other accounts' in more than
/// upper and lower case.
pub fn default_runelite_home(
    home: &Path,
    settings: &Settings,
    nickname: &str,
    sub: &str,
) -> DefaultHome {
    if settings.accounts.is_empty() {
        return DefaultHome::Fresh(home.to_path_buf());
    }
    let profiles = home.join(PROFILES_DIR.iter().collect::<PathBuf>());
    if let [only] = unused_profiles(&profiles, settings).as_slice() {
        return DefaultHome::Reused(only.clone());
    }
    let mut name = sanitise(nickname);
    if name.trim().is_empty() {
        name = sanitise(&sub.chars().take(8).collect::<String>());
    }
    let mut name = name.trim_end().to_owned();
    if crate::platform::is_reserved_name(&name) {
        name.push('_');
    }
    let taken = |path: &Path| {
        let same = |a: &AccountEntry| {
            same_folder(&a.runelite_home, path)
                || a.runelite_home.to_string_lossy().to_lowercase()
                    == path.to_string_lossy().to_lowercase()
        };
        settings.accounts.iter().any(same)
    };
    let mut path = profiles.join(&name);
    let mut n = 2;
    while taken(&path) {
        path = profiles.join(format!("{name} {n}"));
        n += 1;
    }
    DefaultHome::Fresh(path)
}

/// Whether `path` is a real directory; a symlink never counts.
fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir())
}

/// Immediate subfolders of `profiles` that contain a `.runelite` folder and
/// are no account's RuneLite home. Only real folders count (never symlinks,
/// for either the subfolder or its `.runelite`), so a link can't steer a new
/// account somewhere else. A missing or unreadable `profiles` has none.
fn unused_profiles(profiles: &Path, settings: &Settings) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(profiles) else {
        return vec![];
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| is_real_dir(&p.join(".runelite")))
        .filter(|p| {
            !settings
                .accounts
                .iter()
                .any(|a| same_folder(&a.runelite_home, p))
        })
        .collect()
}

/// Equal paths, or both resolve to the same folder (trailing slashes, `..`, symlinks).
fn same_folder(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
}

enum Renewal {
    Done {
        session_id: Secret,
        characters: Vec<Character>,
    },
    Offline,
    Rejected,
}

impl Renewal {
    /// Only definitive rejections count; anything else (outages, 5xx, 429,
    /// JWKS trouble) means "can't tell right now", not "signed out". So does a
    /// 403: it also comes from what stands in front of Jagex's servers, which
    /// may only dislike the user's VPN.
    fn from_error(e: AuthError) -> Self {
        match e {
            AuthError::Http { status: 401, .. }
            | AuthError::InvalidIdToken(_)
            | AuthError::SubjectMismatch
            | AuthError::NonceMismatch
            | AuthError::MissingField(_) => Self::Rejected,
            _ => Self::Offline,
        }
    }
}

impl Renewal {
    /// For the calls made with the freshly refreshed credentials
    /// (`create_session` and the follow-up `list_characters`): any client
    /// error other than 403, 408 and 429 means Jagex refused us, so the account
    /// needs signing in again. A garbled 200 (`MissingField`) is a server
    /// response problem, not a verdict on the account. Everything else is
    /// "can't tell right now".
    fn from_session_error(e: AuthError) -> Self {
        match e {
            AuthError::Http { status, .. }
                if (400..500).contains(&status) && ![403, 408, 429].contains(&status) =>
            {
                Self::Rejected
            }
            AuthError::MissingField(_) => Self::Offline,
            other => Self::from_error(other),
        }
    }
}

impl Accounts<'_> {
    /// Saves the account's secrets and records it (or updates an existing
    /// entry). Returns the folder when a new account reuses an existing
    /// RuneLite profile folder, so the user can be told.
    pub fn add(
        &self,
        settings: &mut Settings,
        new: NewAccount,
        reauth_of: Option<&str>,
    ) -> Result<Option<PathBuf>, AccountError> {
        if let Some(expected) = reauth_of
            && new.sub != expected
        {
            return Err(AccountError::WrongAccount {
                expected: expected.to_owned(),
                got: new.sub,
            });
        }
        let secrets = AccountSecrets {
            refresh_token: new.refresh_token,
            session_id: new.session_id,
        };
        if let Err(e) = self.store.save(&new.sub, &secrets) {
            // Nobody could sign it out later.
            if let Some(unsaved) = &secrets.refresh_token {
                let _ = self.api.revoke(unsaved);
            }
            return Err(AccountError::Store(e));
        }
        match settings.accounts.iter_mut().find(|a| a.sub == new.sub) {
            Some(entry) => {
                entry.nickname = new.nickname;
                entry.characters = new.characters;
                entry.needs_sign_in = false;
                Ok(None)
            }
            None => {
                let (runelite_home, reused) =
                    match default_runelite_home(self.home, settings, &new.nickname, &new.sub) {
                        DefaultHome::Fresh(p) => (p, None),
                        DefaultHome::Reused(p) => (p.clone(), Some(p)),
                    };
                settings.accounts.push(AccountEntry {
                    sub: new.sub,
                    nickname: new.nickname,
                    runelite_home,
                    characters: new.characters,
                    needs_sign_in: false,
                });
                Ok(reused)
            }
        }
    }

    pub fn ensure_session(
        &self,
        settings: &mut Settings,
        sub: &str,
        now: i64,
    ) -> Result<SessionStatus, AccountError> {
        let entry = settings
            .accounts
            .iter_mut()
            .find(|a| a.sub == sub)
            .ok_or(AccountError::NotFound)?;
        let Some(secrets) = self.store.load(sub).map_err(AccountError::Store)? else {
            entry.needs_sign_in = true;
            return Ok(SessionStatus::NeedsSignIn);
        };

        match self.api.list_characters(&secrets.session_id) {
            Ok(characters) => {
                entry.characters = characters.clone();
                entry.needs_sign_in = false;
                return Ok(SessionStatus::Ready {
                    session_id: secrets.session_id,
                    characters,
                });
            }
            Err(AuthError::Offline) => return Ok(SessionStatus::Offline),
            // Timeouts, rate limits and server trouble say nothing about the
            // session: report offline and mark nothing.
            Err(AuthError::Http {
                status: 408 | 429 | 500..=599,
                ..
            }) => return Ok(SessionStatus::Offline),
            // 401/403 mean the session is stale, so try to renew it. Other
            // errors (e.g. a malformed response) are surfaced as they are.
            Err(AuthError::Http {
                status: 401 | 403, ..
            }) => {}
            Err(e) => return Err(AccountError::Auth(e)),
        }

        match self.renew(sub, secrets, now)? {
            Renewal::Done {
                session_id,
                characters,
            } => {
                entry.characters = characters.clone();
                entry.needs_sign_in = false;
                Ok(SessionStatus::Ready {
                    session_id,
                    characters,
                })
            }
            Renewal::Offline => Ok(SessionStatus::Offline),
            Renewal::Rejected => {
                entry.needs_sign_in = true;
                Ok(SessionStatus::NeedsSignIn)
            }
        }
    }

    fn renew(
        &self,
        sub: &str,
        mut secrets: AccountSecrets,
        now: i64,
    ) -> Result<Renewal, AccountError> {
        let Some(refresh) = secrets.refresh_token.clone() else {
            return Ok(Renewal::Rejected);
        };
        // The answer may be the only login that still works, so first make sure
        // that it can be kept.
        self.store.check().map_err(AccountError::Store)?;
        let tokens = match self.api.refresh(&refresh) {
            Ok(t) => t,
            // RFC 6749 §5.2: a dead refresh token is answered with 400 invalid_grant.
            Err(AuthError::Http { status: 400, .. }) => return Ok(Renewal::Rejected),
            // Not an answer from Jagex's sign-in at all.
            Err(AuthError::MissingField(_)) => return Ok(Renewal::Offline),
            Err(e) => return Ok(Renewal::from_error(e)),
        };

        // Persist a rotated refresh token at once: Jagex may already have
        // invalidated the old one, so losing this one to a JWKS outage, a
        // crash or a later failure would force an interactive sign-in. It came
        // from the TLS-authenticated token endpoint for our stored token; the
        // subject check below still gates session creation.
        let previous = secrets.clone();
        // Only a token that differs from the stored one counts as rotated: an
        // identical one is the token we already hold and must never be revoked.
        let rotated = tokens
            .refresh_token
            .filter(|new| new.expose() != refresh.expose());
        if let Some(new_refresh) = &rotated {
            secrets.refresh_token = Some(new_refresh.clone());
            self.store
                .save(sub, &secrets)
                .map_err(AccountError::Store)?;
        }

        let checked = match tokens.id_token {
            None => Err(AuthError::MissingField("id_token")),
            Some(id) => {
                match verify_id_token(id.expose(), LAUNCHER_CLIENT_ID, None, self.jwks, now) {
                    Ok(claims) if claims.sub == sub => Ok(id),
                    Ok(_) => Err(AuthError::SubjectMismatch),
                    Err(e) => Err(e),
                }
            }
        };
        let id_token = match checked {
            Ok(id) => id,
            // Says nothing about the account, and keeps the new refresh token.
            Err(e @ AuthError::WrongClock) => return Err(AccountError::Auth(e)),
            Err(e) => {
                let outcome = Renewal::from_error(e);
                if matches!(outcome, Renewal::Rejected)
                    && let Some(new_refresh) = &rotated
                {
                    // The response failed its identity checks, so its refresh
                    // token is not trusted to belong to this account: revoke
                    // it and put the stored item back as it was (best effort).
                    let _ = self.api.revoke(new_refresh);
                    let _ = self.store.save(sub, &previous);
                }
                // Offline/JWKS trouble keeps the persisted rotated token.
                return Ok(outcome);
            }
        };

        let session_id = match self.api.create_session(&id_token) {
            Ok(s) => s,
            Err(e) => return Ok(Renewal::from_session_error(e)),
        };
        let characters = match self.api.list_characters(&session_id) {
            Ok(c) => c,
            Err(e) => return Ok(Renewal::from_session_error(e)),
        };
        secrets.session_id = session_id.clone();
        // The game can start without this: the next start renews again.
        if let Err(e) = self.store.save(sub, &secrets) {
            log::note("saving a renewed session", &e);
        }
        Ok(Renewal::Done {
            session_id,
            characters,
        })
    }

    pub fn remove(&self, settings: &mut Settings, sub: &str) -> Result<(), AccountError> {
        if let Ok(Some(secrets)) = self.store.load(sub)
            && let Some(rt) = &secrets.refresh_token
        {
            let _ = self.api.revoke(rt);
        }
        self.store.delete(sub).map_err(AccountError::Store)?;
        settings.accounts.retain(|a| a.sub != sub);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use jsonwebtoken::Algorithm::RS256;
    use serde_json::json;

    use super::*;
    use crate::auth::api::TokenSet;
    use crate::auth::test_support::{FAKE_SESSION_ID, FakeApi, StaticJwks, sign};
    use crate::store::MemoryStore;

    const NOW: i64 = 1500;

    /// A fake home folder with the given profile folders under PROFILES_DIR;
    /// those marked `true` contain a `.runelite` folder.
    fn fake_home(profiles: &[(&str, bool)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, runelite) in profiles {
            let p = dir.path().join("Games/Jagex-Profiles").join(name);
            std::fs::create_dir_all(&p).unwrap();
            if *runelite {
                std::fs::create_dir(p.join(".runelite")).unwrap();
            }
        }
        dir
    }

    fn id_token(sub: &str) -> String {
        sign(
            json!({"sub":sub,"nickname":"Main","aud":LAUNCHER_CLIENT_ID,
                   "iss":"https://account.jagex.com/","exp":2000,"iat":1000}),
            "test-1",
            RS256,
        )
    }

    fn new_account(sub: &str, nick: &str) -> NewAccount {
        NewAccount {
            sub: sub.into(),
            nickname: nick.into(),
            refresh_token: Some(Secret::new("r1")),
            session_id: Secret::new(FAKE_SESSION_ID),
            characters: vec![],
        }
    }

    fn tokens(id: Option<String>, refresh: Option<&str>) -> TokenSet {
        TokenSet {
            access_token: Secret::new("access"),
            refresh_token: refresh.map(Secret::new),
            id_token: id.map(Secret::new),
            expires_in: Some(3600),
        }
    }

    fn stored(store: &MemoryStore, sub: &str) -> Option<AccountSecrets> {
        store.load(sub).unwrap()
    }

    struct Fixture {
        store: MemoryStore,
        api: FakeApi,
        jwks: StaticJwks,
        home: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Self::with_profiles(&[])
        }

        fn with_profiles(profiles: &[(&str, bool)]) -> Self {
            Self {
                store: MemoryStore::new(),
                api: FakeApi::new(None),
                jwks: StaticJwks::fixture(),
                home: fake_home(profiles),
            }
        }

        fn home(&self) -> &Path {
            self.home.path()
        }

        fn accounts(&self) -> Accounts<'_> {
            Accounts {
                store: &self.store,
                api: &self.api,
                jwks: &self.jwks,
                home: self.home(),
            }
        }

        /// Settings with account "u1" whose stored session is stale ("old").
        fn stale(&self) -> Settings {
            let mut s = Settings::default();
            let mut n = new_account("u1", "Main");
            n.session_id = Secret::new("old");
            self.accounts().add(&mut s, n, None).unwrap();
            s
        }
    }

    #[test]
    fn add_new_account_first_gets_real_home() {
        // Even with a single unused profile folder around.
        let f = Fixture::with_profiles(&[("alt", true)]);
        let mut s = Settings::default();
        let reused = f
            .accounts()
            .add(&mut s, new_account("u1", "Main"), None)
            .unwrap();
        assert_eq!(s.accounts[0].runelite_home, f.home());
        assert_eq!(reused, None);
    }

    #[test]
    fn second_account_reuses_the_only_unused_profile_folder() {
        // `empty` has no `.runelite` folder and `stray` is a file: neither counts.
        let f = Fixture::with_profiles(&[("alt", true), ("empty", false)]);
        std::fs::write(f.home().join("Games/Jagex-Profiles/stray"), "").unwrap();
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        let reused = acc.add(&mut s, new_account("u2", "Second"), None).unwrap();
        let alt = f.home().join("Games/Jagex-Profiles/alt");
        assert_eq!(s.accounts[1].runelite_home, alt);
        assert_eq!(reused, Some(alt));
    }

    #[test]
    fn two_unused_profile_folders_fall_back_to_the_nickname() {
        let f = Fixture::with_profiles(&[("alt", true), ("alt2", true)]);
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        let reused = acc.add(&mut s, new_account("u2", "Second"), None).unwrap();
        assert_eq!(
            s.accounts[1].runelite_home,
            f.home().join("Games/Jagex-Profiles/Second")
        );
        assert_eq!(reused, None);
    }

    #[test]
    fn a_profile_folder_already_in_use_is_not_reused() {
        let f = Fixture::with_profiles(&[("alt", true)]);
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        // Recorded with a trailing slash: still the same folder.
        let mut alt = f.home().join("Games/Jagex-Profiles/alt").into_os_string();
        alt.push("/");
        s.accounts[0].runelite_home = alt.into();
        let reused = acc.add(&mut s, new_account("u2", "Second"), None).unwrap();
        assert_eq!(
            s.accounts[1].runelite_home,
            f.home().join("Games/Jagex-Profiles/Second")
        );
        assert_eq!(reused, None);
    }

    #[cfg(unix)]
    /// Adds `<profiles>/linked` (a symlink to a folder with `.runelite`) and
    /// `<profiles>/fake` (a real folder whose `.runelite` is a symlink).
    fn add_symlinked_candidates(f: &Fixture) {
        use std::os::unix::fs::symlink;
        let elsewhere = f.home().join("elsewhere");
        std::fs::create_dir_all(elsewhere.join(".runelite")).unwrap();
        let profiles = f.home().join("Games/Jagex-Profiles");
        std::fs::create_dir_all(profiles.join("fake")).unwrap();
        symlink(&elsewhere, profiles.join("linked")).unwrap();
        symlink(elsewhere.join(".runelite"), profiles.join("fake/.runelite")).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_profile_folders_are_never_reused() {
        for (name, setup) in [("linked", "fake/.runelite"), ("fake", "linked")] {
            // Only one symlinked candidate at a time: it must still not be chosen.
            let f = Fixture::new();
            add_symlinked_candidates(&f);
            std::fs::remove_file(f.home().join("Games/Jagex-Profiles").join(setup)).unwrap();
            let acc = f.accounts();
            let mut s = Settings::default();
            acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
            let reused = acc.add(&mut s, new_account("u2", "Second"), None).unwrap();
            assert_eq!(reused, None, "{name}");
            assert_eq!(
                s.accounts[1].runelite_home,
                f.home().join("Games/Jagex-Profiles/Second"),
                "{name}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_candidates_do_not_count_against_a_real_one() {
        let f = Fixture::with_profiles(&[("alt", true)]);
        add_symlinked_candidates(&f);
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        let reused = acc.add(&mut s, new_account("u2", "Second"), None).unwrap();
        assert_eq!(reused, Some(f.home().join("Games/Jagex-Profiles/alt")));
    }

    #[test]
    fn a_reused_folder_is_taken_for_later_accounts() {
        let f = Fixture::with_profiles(&[("alt", true)]);
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        acc.add(&mut s, new_account("u2", "Second"), None).unwrap();
        let reused = acc.add(&mut s, new_account("u3", "Third"), None).unwrap();
        assert_eq!(reused, None);
        assert_eq!(
            s.accounts[2].runelite_home,
            f.home().join("Games/Jagex-Profiles/Third")
        );
    }

    #[test]
    fn missing_profiles_folder_means_nickname_default() {
        let home = tempfile::tempdir().unwrap();
        let mut s = Settings::default();
        s.accounts.push(AccountEntry {
            sub: "u1".into(),
            nickname: "Main".into(),
            runelite_home: home.path().into(),
            characters: vec![],
            needs_sign_in: false,
        });
        assert_eq!(
            default_runelite_home(home.path(), &s, "Alt", "u2"),
            DefaultHome::Fresh(home.path().join("Games/Jagex-Profiles/Alt"))
        );
    }

    #[test]
    fn add_second_account_gets_profiles_dir() {
        let f = Fixture::new();
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        acc.add(&mut s, new_account("u2", "Alt Acc/../x"), None)
            .unwrap();
        assert_eq!(
            s.accounts[1].runelite_home,
            f.home().join("Games/Jagex-Profiles/Alt Accx")
        );
        acc.add(&mut s, new_account("abcdefghijk", "../.."), None)
            .unwrap();
        assert_eq!(
            s.accounts[2].runelite_home,
            f.home().join("Games/Jagex-Profiles/abcdefgh")
        );
    }

    #[test]
    fn no_two_accounts_share_a_runelite_folder() {
        let f = Fixture::new();
        let mut s = Settings::default();
        let nicknames = ["Main", "Alt", "alt", "Alt ", "ALT 2", "con", "Alt"];
        for (i, nickname) in nicknames.into_iter().enumerate() {
            let new = new_account(&format!("u{i}"), nickname);
            f.accounts().add(&mut s, new, None).unwrap();
        }
        let names: Vec<_> = s.accounts[1..]
            .iter()
            .map(|a| a.runelite_home.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["Alt", "alt 2", "Alt 3", "ALT 2 2", "con_", "Alt 4"]);
    }

    #[test]
    fn add_same_sub_twice_updates_not_duplicates() {
        let f = Fixture::new();
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        s.accounts[0].runelite_home = "/custom".into();
        s.accounts[0].needs_sign_in = true;
        let mut again = new_account("u1", "Main2");
        again.characters = f.api.characters.clone();
        acc.add(&mut s, again, Some("u1")).unwrap();
        assert_eq!(s.accounts.len(), 1);
        assert_eq!(s.accounts[0].characters.len(), 2);
        assert_eq!(s.accounts[0].runelite_home, PathBuf::from("/custom"));
        assert!(!s.accounts[0].needs_sign_in);
    }

    #[test]
    fn reauth_with_different_sub_is_refused_and_untouched() {
        let f = Fixture::new();
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        let before = stored(&f.store, "u1");
        let err = acc
            .add(&mut s, new_account("u2", "Other"), Some("u1"))
            .unwrap_err();
        assert!(matches!(err, AccountError::WrongAccount { .. }));
        assert_eq!(s.accounts.len(), 1);
        assert_eq!(stored(&f.store, "u2"), None);
        assert_eq!(stored(&f.store, "u1"), before);
    }

    #[test]
    fn ensure_session_ready_refreshes_characters() {
        let f = Fixture::new();
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        let st = acc.ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Ready { ref characters, .. } if characters.len() == 2));
        assert_eq!(s.accounts[0].characters.len(), 2);
        assert_eq!(f.api.calls(), vec!["list_characters"]);
    }

    #[test]
    fn ensure_session_unknown_sub_is_not_found() {
        let f = Fixture::new();
        let err = f
            .accounts()
            .ensure_session(&mut Settings::default(), "nope", NOW)
            .unwrap_err();
        assert!(matches!(err, AccountError::NotFound));
    }

    #[test]
    fn ensure_session_renews_on_401() {
        let f = Fixture::new();
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), Some("r2"))));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        match st {
            SessionStatus::Ready { session_id, .. } => {
                assert_eq!(session_id.expose(), FAKE_SESSION_ID)
            }
            other => panic!("{other:?}"),
        }
        let got = stored(&f.store, "u1").unwrap();
        assert_eq!(got.session_id.expose(), FAKE_SESSION_ID);
        assert_eq!(got.refresh_token.unwrap().expose(), "r2");
        assert_eq!(s.accounts[0].characters.len(), 2);
        assert_eq!(
            f.api.calls(),
            vec![
                "list_characters",
                "refresh",
                "create_session",
                "list_characters"
            ]
        );
    }

    #[test]
    fn renewal_without_rotation_keeps_old_refresh_token() {
        let f = Fixture::new();
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), None)));
        f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        let got = stored(&f.store, "u1").unwrap();
        assert_eq!(got.refresh_token.unwrap().expose(), "r1");
    }

    #[test]
    fn renewal_with_wrong_sub_needs_sign_in() {
        let f = Fixture::new();
        let mut s = f.stale();
        let before = stored(&f.store, "u1");
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u9")), Some("r2"))));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert!(s.accounts[0].needs_sign_in);
        assert_eq!(stored(&f.store, "u1"), before);
        assert!(!f.api.calls().contains(&"create_session"));
        // The rotated token belongs to someone else: it is revoked, not kept.
        assert_eq!(f.api.revoked(), vec!["r2".to_owned()]);
    }

    /// A JWKS source that is always unreachable.
    struct DownJwks;
    impl JwksSource for DownJwks {
        fn jwks(&self, _: bool) -> Result<jsonwebtoken::jwk::JwkSet, AuthError> {
            Err(AuthError::JwksUnavailable)
        }
    }

    #[test]
    fn rotated_refresh_token_survives_jwks_outage() {
        let f = Fixture::new();
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), Some("r2"))));
        let acc = Accounts {
            store: &f.store,
            api: &f.api,
            jwks: &DownJwks,
            home: f.home(),
        };
        let st = acc.ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Offline));
        assert!(!s.accounts[0].needs_sign_in);
        let got = stored(&f.store, "u1").unwrap();
        assert_eq!(got.refresh_token.unwrap().expose(), "r2");
        assert_eq!(got.session_id.expose(), "old", "session untouched");
        assert!(f.api.revoked().is_empty());
        assert!(!f.api.calls().contains(&"create_session"));
    }

    #[test]
    fn invalid_id_token_after_rotation_revokes_new_token() {
        let f = Fixture::new();
        let mut s = f.stale();
        let before = stored(&f.store, "u1");
        let foreign = sign(
            json!({"sub":"u1","aud":"another client",
                   "iss":"https://account.jagex.com/","exp":2000,"iat":1000}),
            "test-1",
            RS256,
        );
        f.api
            .set_refresh_response(Ok(tokens(Some(foreign), Some("r2"))));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert!(s.accounts[0].needs_sign_in);
        assert_eq!(f.api.revoked(), vec!["r2".to_owned()]);
        assert_eq!(stored(&f.store, "u1"), before);
    }

    #[test]
    fn a_wrong_clock_is_said_and_costs_no_login() {
        let f = Fixture::new();
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), Some("r2"))));
        let r = f.accounts().ensure_session(&mut s, "u1", 100);
        assert!(matches!(r, Err(AccountError::Auth(AuthError::WrongClock))));
        assert!(!s.accounts[0].needs_sign_in);
        assert!(f.api.revoked().is_empty());
        // Then the clock is right again.
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), Some("r3"))));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Ready { .. }));
    }

    #[test]
    fn same_refresh_token_with_invalid_id_token_is_never_revoked() {
        let f = Fixture::new();
        let mut s = f.stale();
        let before = stored(&f.store, "u1");
        let foreign = sign(
            json!({"sub":"u1","aud":"another client",
                   "iss":"https://account.jagex.com/","exp":2000,"iat":1000}),
            "test-1",
            RS256,
        );
        // Jagex returns the very token we already hold ("r1").
        f.api
            .set_refresh_response(Ok(tokens(Some(foreign), Some("r1"))));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert!(f.api.revoked().is_empty());
        assert_eq!(stored(&f.store, "u1"), before);
    }

    #[test]
    fn missing_id_token_after_rotation_revokes_new_token() {
        let f = Fixture::new();
        let mut s = f.stale();
        let before = stored(&f.store, "u1");
        f.api.set_refresh_response(Ok(tokens(None, Some("r2"))));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert_eq!(f.api.revoked(), vec!["r2".to_owned()]);
        assert_eq!(stored(&f.store, "u1"), before);
    }

    #[test]
    fn wrong_sub_without_rotation_revokes_nothing() {
        let f = Fixture::new();
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u9")), None)));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert!(f.api.revoked().is_empty());
    }

    #[test]
    fn renewal_without_id_token_needs_sign_in() {
        let f = Fixture::new();
        let mut s = f.stale();
        f.api.set_refresh_response(Ok(tokens(None, Some("r2"))));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert!(s.accounts[0].needs_sign_in);
    }

    #[test]
    fn refresh_offline_is_offline_but_rejection_needs_sign_in() {
        let f = Fixture::new();
        let mut s = f.stale();
        let acc = f.accounts();
        // The unscripted refresh answers Offline.
        let st = acc.ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Offline));
        assert!(!s.accounts[0].needs_sign_in);
        f.api.set_refresh_response(Err(AuthError::Http {
            what: "refreshing",
            status: 401,
        }));
        let st = acc.ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert!(s.accounts[0].needs_sign_in);
    }

    fn http(status: u16) -> AuthError {
        AuthError::Http {
            what: "test",
            status,
        }
    }

    #[test]
    fn a_block_or_a_garbled_answer_does_not_sign_out() {
        for answer in [http(403), AuthError::MissingField("access_token")] {
            let f = Fixture::new();
            let mut s = f.stale();
            f.api.set_refresh_response(Err(answer));
            let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
            assert!(matches!(st, SessionStatus::Offline));
            assert!(!s.accounts[0].needs_sign_in);
        }
    }

    /// Like a disk that got full.
    struct FullStore<'a> {
        store: &'a MemoryStore,
        check_tells: bool,
    }

    impl SecretStore for FullStore<'_> {
        fn check(&self) -> Result<(), StoreError> {
            if self.check_tells {
                Err(StoreError::Unavailable("full"))
            } else {
                Ok(())
            }
        }
        fn load(&self, sub: &str) -> Result<Option<AccountSecrets>, StoreError> {
            self.store.load(sub)
        }
        fn save(&self, _: &str, _: &AccountSecrets) -> Result<(), StoreError> {
            Err(StoreError::Refused(112))
        }
        fn delete(&self, sub: &str) -> Result<(), StoreError> {
            self.store.delete(sub)
        }
    }

    #[test]
    fn a_login_is_not_renewed_when_the_new_one_cannot_be_saved() {
        let f = Fixture::new();
        let mut s = f.stale();
        let store = FullStore {
            store: &f.store,
            check_tells: true,
        };
        let acc = Accounts {
            store: &store,
            ..f.accounts()
        };
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), Some("r2"))));
        let e = acc.ensure_session(&mut s, "u1", NOW).unwrap_err();
        assert!(matches!(e, AccountError::Store(_)));
        assert!(!f.api.calls().contains(&"refresh"));
        assert!(!s.accounts[0].needs_sign_in);
    }

    #[test]
    fn a_session_that_cannot_be_saved_still_starts_the_game() {
        let f = Fixture::new();
        let mut s = f.stale();
        let store = FullStore {
            store: &f.store,
            check_tells: false,
        };
        let acc = Accounts {
            store: &store,
            ..f.accounts()
        };
        // Without a new refresh token only the session is left to save.
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), None)));
        let st = acc.ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Ready { .. }));
    }

    #[test]
    fn a_new_login_that_cannot_be_saved_is_given_back() {
        let f = Fixture::new();
        let store = FullStore {
            store: &f.store,
            check_tells: false,
        };
        let acc = Accounts {
            store: &store,
            ..f.accounts()
        };
        let mut s = Settings::default();
        assert!(acc.add(&mut s, new_account("u1", "Main"), None).is_err());
        assert_eq!(f.api.revoked(), ["r1"]);
        assert!(s.accounts.is_empty());
    }

    #[test]
    fn refresh_5xx_is_offline_and_changes_nothing() {
        let f = Fixture::new();
        let mut s = f.stale();
        let before = stored(&f.store, "u1");
        f.api.set_refresh_response(Err(http(503)));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Offline));
        assert!(!s.accounts[0].needs_sign_in);
        assert_eq!(stored(&f.store, "u1"), before);
    }

    #[test]
    fn refresh_400_invalid_grant_needs_sign_in() {
        let f = Fixture::new();
        let mut s = f.stale();
        f.api.set_refresh_response(Err(http(400)));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert!(s.accounts[0].needs_sign_in);
    }

    #[test]
    fn create_session_other_4xx_needs_sign_in() {
        for status in [400, 404, 422] {
            let mut f = Fixture::new();
            f.api.create_session_status = Some(status);
            let mut s = f.stale();
            f.api
                .set_refresh_response(Ok(tokens(Some(id_token("u1")), None)));
            let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
            assert!(matches!(st, SessionStatus::NeedsSignIn), "{status}");
            assert!(s.accounts[0].needs_sign_in);
        }
    }

    #[test]
    fn create_session_403_408_and_429_are_offline() {
        for status in [403, 408, 429] {
            let mut f = Fixture::new();
            f.api.create_session_status = Some(status);
            let mut s = f.stale();
            f.api
                .set_refresh_response(Ok(tokens(Some(id_token("u1")), None)));
            let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
            assert!(matches!(st, SessionStatus::Offline), "{status}");
            assert!(!s.accounts[0].needs_sign_in);
        }
    }

    #[test]
    fn list_characters_after_renewal_404_needs_sign_in_but_429_is_offline() {
        for (status, rejected) in [(404, true), (403, false), (429, false), (503, false)] {
            let mut f = Fixture::new();
            f.api.list_status = Some(status);
            let mut s = f.stale();
            f.api
                .set_refresh_response(Ok(tokens(Some(id_token("u1")), None)));
            let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
            assert_eq!(
                matches!(st, SessionStatus::NeedsSignIn),
                rejected,
                "{status}"
            );
            assert_eq!(s.accounts[0].needs_sign_in, rejected, "{status}");
        }
    }

    #[test]
    fn first_list_characters_5xx_429_408_are_offline_and_mark_nothing() {
        for status in [408, 429, 500, 503] {
            let mut f = Fixture::new();
            f.api.stale_list_status = Some(status);
            let mut s = f.stale();
            let before = stored(&f.store, "u1");
            let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
            assert!(matches!(st, SessionStatus::Offline), "{status}");
            assert!(!s.accounts[0].needs_sign_in);
            assert_eq!(stored(&f.store, "u1"), before);
            assert_eq!(f.api.calls(), vec!["list_characters"], "no renewal");
        }
    }

    #[test]
    fn create_session_5xx_is_offline() {
        let mut f = Fixture::new();
        f.api.create_session_status = Some(502);
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), None)));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Offline));
        assert!(!s.accounts[0].needs_sign_in);
    }

    #[test]
    fn create_session_401_needs_sign_in() {
        let mut f = Fixture::new();
        f.api.create_session_status = Some(401);
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), None)));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::NeedsSignIn));
        assert!(s.accounts[0].needs_sign_in);
    }

    #[test]
    fn jwks_unavailable_during_renewal_is_offline() {
        let f = Fixture::new();
        let mut s = f.stale();
        f.api.set_refresh_response(Err(AuthError::JwksUnavailable));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Offline));
        assert!(!s.accounts[0].needs_sign_in);
    }

    #[test]
    fn garbled_create_session_during_renewal_is_offline() {
        let mut f = Fixture::new();
        f.api.create_session_garbled = true;
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), Some("r2"))));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Offline));
        assert!(!s.accounts[0].needs_sign_in);
        let got = stored(&f.store, "u1").unwrap();
        assert_eq!(got.refresh_token.unwrap().expose(), "r2");
        assert!(f.api.revoked().is_empty());
    }

    #[test]
    fn garbled_list_characters_during_renewal_is_offline() {
        let mut f = Fixture::new();
        f.api.list_garbled = true;
        let mut s = f.stale();
        f.api
            .set_refresh_response(Ok(tokens(Some(id_token("u1")), None)));
        let st = f.accounts().ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Offline));
        assert!(!s.accounts[0].needs_sign_in);
    }

    #[test]
    fn offline_changes_nothing() {
        struct OfflineApi;
        impl AuthApi for OfflineApi {
            fn exchange_code(&self, _: &Secret, _: &Secret) -> Result<TokenSet, AuthError> {
                unreachable!()
            }
            fn refresh(&self, _: &Secret) -> Result<TokenSet, AuthError> {
                unreachable!()
            }
            fn revoke(&self, _: &Secret) -> Result<(), AuthError> {
                unreachable!()
            }
            fn create_session(&self, _: &Secret) -> Result<Secret, AuthError> {
                unreachable!()
            }
            fn list_characters(&self, _: &Secret) -> Result<Vec<Character>, AuthError> {
                Err(AuthError::Offline)
            }
        }
        let (store, jwks) = (MemoryStore::new(), StaticJwks::fixture());
        let home = tempfile::tempdir().unwrap();
        let acc = Accounts {
            store: &store,
            api: &OfflineApi,
            jwks: &jwks,
            home: home.path(),
        };
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        let before = stored(&store, "u1");
        let st = acc.ensure_session(&mut s, "u1", NOW).unwrap();
        assert!(matches!(st, SessionStatus::Offline));
        assert!(!s.accounts[0].needs_sign_in);
        assert_eq!(stored(&store, "u1"), before);
    }

    #[test]
    fn remove_revokes_then_deletes_even_if_revoke_fails() {
        let mut f = Fixture::new();
        f.api.fail_revoke = true;
        let acc = f.accounts();
        let mut s = Settings::default();
        acc.add(&mut s, new_account("u1", "Main"), None).unwrap();
        acc.remove(&mut s, "u1").unwrap();
        assert_eq!(f.api.revoked(), vec!["r1".to_owned()]);
        assert_eq!(stored(&f.store, "u1"), None);
        assert!(s.accounts.is_empty());
    }
}
