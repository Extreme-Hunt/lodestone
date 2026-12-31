//! Replacing Lodestone by a newer one. Every release has a signed list of its
//! files, so changing the files of a release isn't enough to get something
//! installed. GitHub only gives the key to the build of a release. How a file
//! is installed is per system, in `platform`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Sign, PublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::clients::download::{DownloadError, Web, sha256_hex};
use crate::feeds::update::Version;
use crate::{files, platform};

const RELEASES: &str = "https://github.com/Extreme-Hunt/lodestone/releases/download";
/// Made by packaging/signing/new-key.ps1.
const KEY: &[u8] = include_bytes!("../assets/keys/lodestone-update.der");
const MAX_LIST: u64 = 64 * 1024;
const MAX_FILE: u64 = 200 * 1024 * 1024;

/// Only what packaging/ makes can be replaced by what packaging/ makes. A
/// Lodestone that someone built themselves stays as it is.
pub const IS_PACKAGED: bool = option_env!("LODESTONE_PACKAGED").is_some();

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error("the download failed — check your internet connection")]
    Download(#[from] DownloadError),
    #[error("it isn’t signed by the maker of Lodestone, so it wasn’t installed")]
    NotSigned,
    #[error("it couldn’t be saved — check your free disk space")]
    Save(#[from] std::io::Error),
    #[error("{0}")]
    Install(String),
}

/// A checked file, ready to be installed.
#[derive(Debug, Clone, PartialEq)]
pub struct Update {
    pub version: Version,
    pub file: PathBuf,
    pub sha256: String,
    /// What the maker signed, for who doesn't take our word for it.
    pub list: PathBuf,
}

/// How this Lodestone gets a newer one in its place.
pub trait Updater: Send + Sync {
    /// Downloads and checks it. `received` gets a part from 0 to 1.
    fn fetch(&self, version: Version, received: &dyn Fn(f32)) -> Result<Update, UpdateError>;
    /// Whatever can be done while Lodestone is open. After this only
    /// closing and opening it again is left.
    fn install(&self, update: &Update) -> Result<(), UpdateError>;
}

/// One way of installing, such as the .deb.
pub trait Way: Send + Sync {
    /// What the file is called after the version.
    fn file(&self) -> &'static str;
    fn install(&self, update: &Update) -> Result<(), UpdateError>;
}

pub struct SignedUpdater {
    pub web: Box<dyn Web>,
    pub way: Box<dyn Way>,
    /// Every download gets a folder of its own in here.
    pub dir: PathBuf,
}

impl Updater for SignedUpdater {
    fn fetch(&self, version: Version, received: &dyn Fn(f32)) -> Result<Update, UpdateError> {
        self.fetch_signed(KEY, version, received)
    }

    /// It may have waited for a while, so it is checked again.
    fn install(&self, update: &Update) -> Result<(), UpdateError> {
        if sha256_hex(&std::fs::read(&update.file)?) != update.sha256 {
            return Err(UpdateError::NotSigned);
        }
        self.way.install(update)
    }
}

impl SignedUpdater {
    fn fetch_signed(
        &self,
        key: &[u8],
        version: Version,
        received: &dyn Fn(f32),
    ) -> Result<Update, UpdateError> {
        if version <= Version::this() {
            return Err(UpdateError::NotSigned);
        }
        let get = |name: &str, limit: u64, received: &dyn Fn(u64)| {
            let address = format!("{RELEASES}/v{version}/{name}");
            let url = Url::parse(&address).map_err(|_| DownloadError::BadUrl(address))?;
            self.web.get(&url, limit, received).map(|reply| reply.body)
        };
        let signed = get(
            &format!("lodestone-{version}-update.txt"),
            MAX_LIST,
            &|_| {},
        )
        .map_err(|e| match e {
            // A release that nobody signed.
            DownloadError::NotFound(_) => UpdateError::NotSigned,
            e => e.into(),
        })?;
        let list = read_list(key, &signed).ok_or(UpdateError::NotSigned)?;
        let name = format!("lodestone-{version}-{}", self.way.file());
        let entry = list
            .files
            .iter()
            .find(|file| file.name == name)
            // An older list stays signed, so the version in it counts.
            .filter(|file| list.version == version.to_string() && file.size <= MAX_FILE)
            .ok_or(UpdateError::NotSigned)?;
        let total = entry.size.max(1) as f32;
        let body = get(&name, entry.size, &|n| received(n as f32 / total));
        let body = match body {
            Err(DownloadError::TooLarge) => return Err(UpdateError::NotSigned),
            body => body?,
        };
        if sha256_hex(&body) != entry.sha256 {
            return Err(UpdateError::NotSigned);
        }
        // A cancelled download may still be at work in another one.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = self.dir.join(format!("{}-{number}", std::process::id()));
        files::remove(&dir)?;
        platform::create_private_dir(&dir)?;
        let (file, list_file) = (dir.join(&name), dir.join("update.txt"));
        files::replace(&file, &body)?;
        files::replace(&list_file, &signed)?;
        Ok(Update {
            version,
            file,
            sha256: entry.sha256.clone(),
            list: list_file,
        })
    }
}

#[derive(Deserialize)]
struct List {
    version: String,
    files: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    size: u64,
    sha256: String,
}

/// On the first line the signature of everything after it. Nothing is read
/// before that is right.
fn read_list(key: &[u8], signed: &[u8]) -> Option<List> {
    use base64::Engine as _;
    let end = signed.iter().position(|b| *b == b'\n')?;
    let (signature, list) = (&signed[..end], &signed[end + 1..]);
    let signature = base64::engine::general_purpose::STANDARD
        .decode(signature)
        .ok()?;
    let key = PublicKey::from_public_key_der(key).ok()?;
    key.verify(
        Pkcs1v15Sign::new::<Sha256>(),
        &Sha256::digest(list),
        &signature,
    )
    .ok()?;
    serde_json::from_slice(list).ok()
}

/// Left behind when Lodestone closes for an update, for the one that opens.
#[derive(Debug, Serialize, Deserialize)]
struct Note {
    to: String,
    failure: Option<String>,
}

fn note_path(dir: &Path) -> PathBuf {
    dir.join("update.json")
}

/// `dir` is the settings folder. Best effort: it only is a message.
pub fn leave_note(dir: &Path, version: &str, failure: Option<String>) {
    let to = version.to_owned();
    if let Ok(note) = serde_json::to_vec(&Note { to, failure }) {
        let _ = files::replace(&note_path(dir), &note);
    }
}

/// What came of the update that Lodestone was closed for, once.
pub fn take_note(dir: &Path) -> Option<Result<String, String>> {
    let path = note_path(dir);
    let note = std::fs::read(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    let note: Note = serde_json::from_slice(&note).ok()?;
    Some(match note.failure {
        Some(why) => Err(why),
        None if note.to == Version::this().to_string() => Ok(note.to),
        None => Err("it didn’t finish".into()),
    })
}

#[cfg(test)]
pub mod tests {
    use std::sync::{Arc, Mutex};

    use rsa::PrivateKey;
    use rsa::pkcs8::{DecodePrivateKey, EncodePublicKey};

    use super::*;
    use crate::auth::test_support::{TEST_KEY_PEM, WEAK_KEY_PEM};
    use crate::clients::download::Reply;
    use crate::clients::download::tests::FakeWeb;

    const FILE: &[u8] = b"the new Lodestone";

    struct AnyWay;

    impl Way for AnyWay {
        fn file(&self) -> &'static str {
            "test.pkg"
        }
        fn install(&self, _: &Update) -> Result<(), UpdateError> {
            Ok(())
        }
    }

    struct Setup {
        web: Arc<FakeWeb>,
        updater: SignedUpdater,
        key: Vec<u8>,
        dir: tempfile::TempDir,
    }

    fn private(pem: &[u8]) -> PrivateKey {
        PrivateKey::from_pkcs8_pem(std::str::from_utf8(pem).unwrap()).unwrap()
    }

    fn sign(pem: &[u8], list: &str) -> Vec<u8> {
        use base64::Engine as _;
        let hash = Sha256::digest(list.as_bytes());
        let signature = private(pem)
            .sign(Pkcs1v15Sign::new::<Sha256>(), &hash)
            .unwrap();
        let signature = base64::engine::general_purpose::STANDARD.encode(signature);
        format!("{signature}\n{list}").into_bytes()
    }

    fn list(version: &str, file: &[u8]) -> String {
        let (size, sha256) = (file.len(), sha256_hex(file));
        format!(
            r#"{{"version":"{version}","files":[{{"name":"lodestone-{version}-test.pkg","size":{size},"sha256":"{sha256}"}}]}}"#
        )
    }

    fn url(version: &str, name: &str) -> String {
        format!("{RELEASES}/v{version}/lodestone-{version}-{name}")
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().unwrap();
        let web = Arc::new(FakeWeb::default());
        let public = private(TEST_KEY_PEM).to_public_key();
        web.set(&url("99.0.0", "test.pkg"), FILE);
        web.set(
            &url("99.0.0", "update.txt"),
            sign(TEST_KEY_PEM, &list("99.0.0", FILE)),
        );
        Setup {
            updater: SignedUpdater {
                web: Box::new(web.clone()),
                way: Box::new(AnyWay),
                dir: dir.path().join("update"),
            },
            web,
            key: public.to_public_key_der().unwrap().into_vec(),
            dir,
        }
    }

    fn version(text: &str) -> Version {
        let json = format!(r#"{{"tag_name":"v{text}"}}"#);
        crate::feeds::update::parse(json.as_bytes()).unwrap()
    }

    impl Setup {
        fn fetch(&self, to: &str) -> Result<Update, UpdateError> {
            self.updater.fetch_signed(&self.key, version(to), &|_| {})
        }
    }

    #[test]
    fn a_signed_file_is_downloaded_and_kept() {
        let s = setup();
        let seen = Mutex::new(0.0);
        let update = s
            .updater
            .fetch_signed(&s.key, version("99.0.0"), &|part| {
                *seen.lock().unwrap() = part;
            })
            .unwrap();
        assert_eq!(*seen.lock().unwrap(), 1.0);
        assert_eq!(std::fs::read(&update.file).unwrap(), FILE);
        assert_eq!(update.sha256, sha256_hex(FILE));
        s.updater.install(&update).unwrap();
        // Another program had time to change it.
        std::fs::write(&update.file, "another").unwrap();
        assert!(matches!(
            s.updater.install(&update),
            Err(UpdateError::NotSigned)
        ));
        std::fs::write(&update.file, FILE).unwrap();
        assert!(std::fs::read(&update.list).unwrap().ends_with(b"}"));
        // One that was cancelled can't touch the files of the next.
        let next = s.fetch("99.0.0").unwrap();
        assert_ne!(update.file.parent(), next.file.parent());
        assert!(update.file.exists());
    }

    #[test]
    fn anything_that_is_not_right_is_refused() {
        let refused = |change: &dyn Fn(&Setup), to: &str| {
            let s = setup();
            change(&s);
            let got = s.fetch(to);
            assert!(matches!(got, Err(UpdateError::NotSigned)), "{got:?}");
            assert!(!s.updater.dir.exists(), "nothing is kept");
        };
        let set_list = |s: &Setup, text: Vec<u8>| s.web.set(&url("99.0.0", "update.txt"), text);
        // The file was changed: same size, shorter, longer.
        for file in ["the bad Lodestone", "the", "the new Lodestone and more"] {
            refused(&|s| s.web.set(&url("99.0.0", "test.pkg"), file), "99.0.0");
        }
        // Another key signed it, or nobody.
        let good = list("99.0.0", FILE);
        refused(&|s| set_list(s, sign(WEAK_KEY_PEM, &good)), "99.0.0");
        refused(&|s| set_list(s, good.clone().into_bytes()), "99.0.0");
        refused(&|s| set_list(s, format!("\n{good}").into_bytes()), "99.0.0");
        // The list was changed after signing.
        let mut changed = sign(TEST_KEY_PEM, &good);
        *changed.last_mut().unwrap() = b' ';
        refused(&|s| set_list(s, changed.clone()), "99.0.0");
        // A signed list of another version, put in place of the right one.
        let other = sign(TEST_KEY_PEM, &list("98.0.0", FILE));
        refused(&|s| set_list(s, other.clone()), "99.0.0");
        // Signed, but without a file for this system.
        let empty = sign(TEST_KEY_PEM, r#"{"version":"99.0.0","files":[]}"#);
        refused(&|s| set_list(s, empty.clone()), "99.0.0");
        // Not newer, although all of it is signed.
        for old in ["0.0.1", env!("CARGO_PKG_VERSION")] {
            let old_release = |s: &Setup| {
                s.web.set(&url(old, "test.pkg"), FILE);
                let list = sign(TEST_KEY_PEM, &list(old, FILE));
                s.web.set(&url(old, "update.txt"), list);
            };
            refused(&old_release, old);
        }
    }

    #[test]
    fn a_release_that_nobody_signed_is_not_a_problem_of_the_internet() {
        struct Missing;
        impl Web for Missing {
            fn get(&self, _: &Url, _: u64, _: &dyn Fn(u64)) -> Result<Reply, DownloadError> {
                Err(DownloadError::NotFound("github.com".into()))
            }
            fn head(&self, _: &Url) -> Result<Reply, DownloadError> {
                unreachable!()
            }
        }
        let mut s = setup();
        s.updater.web = Box::new(Missing);
        assert!(matches!(s.fetch("99.0.0"), Err(UpdateError::NotSigned)));
    }

    #[test]
    fn without_internet_or_room_it_says_so() {
        let s = setup();
        s.web.go_offline();
        assert!(matches!(s.fetch("99.0.0"), Err(UpdateError::Download(_))));
        // No folder can be made below a file.
        let mut s = setup();
        std::fs::write(s.dir.path().join("file"), "").unwrap();
        s.updater.dir = s.dir.path().join("file/update");
        let got = s.fetch("99.0.0");
        assert!(matches!(got, Err(UpdateError::Save(_))), "{got:?}");
    }

    #[test]
    fn the_key_in_lodestone_is_a_strong_one() {
        use rsa::traits::PublicKeyParts;
        let key = PublicKey::from_public_key_der(KEY).unwrap();
        assert!(key.size() >= 384, "{} bytes", key.size());
    }

    #[test]
    fn the_note_is_read_once() {
        let dir = tempfile::tempdir().unwrap();
        let this = env!("CARGO_PKG_VERSION");
        assert!(take_note(dir.path()).is_none());
        leave_note(dir.path(), this, None);
        assert_eq!(take_note(dir.path()), Some(Ok(this.into())));
        assert!(take_note(dir.path()).is_none());
        leave_note(dir.path(), "99.0.0", None);
        assert!(take_note(dir.path()).unwrap().is_err(), "still the old one");
        leave_note(dir.path(), "99.0.0", Some("no room".into()));
        assert_eq!(take_note(dir.path()), Some(Err("no room".into())));
        std::fs::write(dir.path().join("update.json"), "{").unwrap();
        assert!(take_note(dir.path()).is_none());
        assert!(!dir.path().join("update.json").exists());
    }
}
