//! RuneScape on Linux: Jagex's AppImage, one signed file.

use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use url::Url;

use super::{RS3_ENTRY, appdir, appimage, flatpak};
use crate::clients::Rs3Installer;
use crate::clients::ahead::Stopper;
use crate::clients::download::{HttpWeb, Reply, Web};
use crate::clients::launch::{LaunchError, LaunchIdentity, Running, Way, base_command};
use crate::clients::rs3::install::InstallOutcome;
use crate::clients::rs3::{Rs3Error, World};
use crate::files::remove;
use crate::platform;
use crate::verify::VerifyError;

/// The address Jagex's own Linux launcher downloads from.
const APPIMAGE_URL: &str =
    "https://files.publishing.production.jxp.jagex.com/v2/games/linux/x86_64/RuneScape.AppImage";
const MAX_SIZE: u64 = 200 * 1024 * 1024;
/// Start of the names of the folders that games unpack themselves in.
const UNPACKED: &str = ".unpacked-";
const STAGING: &str = ".staging-RuneScape.AppImage";

type Verify = fn(&[u8]) -> Result<(), &'static str>;

pub struct AppImageInstaller {
    web: Box<dyn Web>,
    verify: Verify,
}

impl AppImageInstaller {
    pub fn new(stopper: &Stopper) -> Self {
        Self {
            // No other host than Jagex's, so no redirects either.
            web: Box::new(HttpWeb::without_redirects().stopped_by(stopper)),
            verify: appimage::verify,
        }
    }
}

/// There is no version number, so the date stands in: "2026-12-11" from
/// "Fri, 11 Dec 2026 15:04:00 GMT".
fn version(reply: &Reply) -> String {
    let date = || {
        let mut words = reply.last_modified.as_deref()?.split(' ').skip(1);
        let day: u32 = words.next()?.parse().ok()?;
        let month = "JanFebMarAprMayJunJulAugSepOctNovDec".find(words.next()?)? / 3 + 1;
        let year: u32 = words.next()?.parse().ok()?;
        Some(format!("{year:04}-{month:02}-{day:02}"))
    };
    date().unwrap_or_else(|| "unknown date".into())
}

impl Rs3Installer for AppImageInstaller {
    fn ensure(
        &self,
        dir: &Path,
        installed_id: Option<&str>,
        progress: &dyn Fn(f32),
    ) -> Result<InstallOutcome, Rs3Error> {
        let url = Url::parse(APPIMAGE_URL).map_err(|_| Rs3Error::BadUrl(APPIMAGE_URL.into()))?;
        let current = dir.join(RS3_ENTRY);
        let newest = self.web.head(&url)?.etag;
        // A damaged copy is downloaded again.
        let intact = || fs::read(&current).is_ok_and(|file| (self.verify)(&file).is_ok());
        if newest.is_some() && newest.as_deref() == installed_id && intact() {
            return Ok(InstallOutcome::UpToDate);
        }
        progress(0.0);
        // About 8 MB; the exact size only matters for the progress bar.
        let reply = self.web.get(&url, MAX_SIZE, &|n| {
            progress((n as f32 / 8_200_000.0).min(1.0));
        })?;
        progress(1.0);
        platform::create_private_dir(dir)?;
        let staging = dir.join(STAGING);
        let result = self.install(&reply, &staging, &current);
        if result.is_err() {
            let _ = fs::remove_file(&staging);
        }
        result?;
        Ok(InstallOutcome::Installed {
            version: version(&reply),
            id: reply.etag.unwrap_or_default(),
        })
    }
}

impl AppImageInstaller {
    fn install(&self, reply: &Reply, staging: &Path, current: &Path) -> Result<(), Rs3Error> {
        (self.verify)(&reply.body).map_err(|why| refused(current, why))?;
        if staging.symlink_metadata().is_ok() {
            fs::remove_file(staging)?;
        }
        let mut file = platform::create_file(staging, true)?;
        file.write_all(&reply.body)?;
        file.sync_all()?;
        drop(file);
        // Replaces the old file in one step; a running game keeps the old one.
        Ok(fs::rename(staging, current)?)
    }
}

fn refused(app: &Path, why: &str) -> VerifyError {
    VerifyError::BadSignature {
        app: app.into(),
        detail: why.into(),
    }
}

/// AppImages mount themselves, which needs both of these.
fn has_fuse(device: &Path, path: Option<std::ffi::OsString>) -> bool {
    let on_path = |name: &str| {
        path.as_ref()
            .is_some_and(|p| std::env::split_paths(p).any(|d| d.join(name).is_file()))
    };
    device.exists() && (on_path("fusermount") || on_path("fusermount3"))
}

/// `unpack_in`: where the game must unpack itself because it can't mount.
/// `home`: where it keeps its files, if that isn't the user's own home folder.
fn command(
    app: &Path,
    id: &LaunchIdentity,
    world: World,
    unpack_in: Option<&Path>,
    home: Option<&Path>,
) -> Command {
    let mut cmd = base_command(app, id);
    // It knows that of the live game itself.
    if world != World::Live {
        cmd.args(["--configURI", world.config_uri()]);
    }
    if let Some(dir) = unpack_in {
        cmd.env("APPIMAGE_EXTRACT_AND_RUN", "1").env("TMPDIR", dir);
    }
    if let Some(home) = home {
        cmd.env("HOME", home);
    }
    cmd
}

/// A new private folder for one game. By default the game would unpack in a
/// folder in `/tmp` with a name that anyone can predict and fill beforehand,
/// and two games would share it.
fn unpack_dir(parent: &Path) -> std::io::Result<PathBuf> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = parent.join(format!("{UNPACKED}{now}"));
    platform::create_private_dir(&dir)?;
    Ok(dir)
}

/// Removes the folders of games that have ended.
fn remove_unpacked(parent: &Path) {
    for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(UNPACKED);
        if ours && !is_in_use(&entry.path()) {
            let _ = remove(&entry.path());
        }
    }
}

/// Whether a running program was started with this folder in its environment.
fn is_in_use(dir: &Path) -> bool {
    let wanted = [b"TMPDIR=", dir.as_os_str().as_bytes()].concat();
    let processes = fs::read_dir("/proc").into_iter().flatten().flatten();
    processes
        .filter_map(|p| fs::read(p.path().join("environ")).ok())
        .any(|vars| vars.split(|b| *b == 0).any(|var| var == wanted))
}

pub fn start(app: &Path, id: &LaunchIdentity, way: Way) -> Result<Running, LaunchError> {
    let file = match fs::read(app) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(LaunchError::Rs3NotInstalled);
        }
        Err(e) => return Err(refused(app, &e.kind().to_string()).into()),
    };
    appimage::verify(&file).map_err(|why| refused(app, why))?;
    let cant = |e: std::io::Error| LaunchError::Spawn(e.to_string());
    let sandbox = flatpak::id().map(|_| (flatpak::unpack_in(), flatpak::games_home()));
    let (parent, home) = match &sandbox {
        Some((parent, home)) => {
            platform::create_private_dir(home).map_err(cant)?;
            platform::create_private_dir(parent).map_err(cant)?;
            (parent.as_path(), Some(home.as_path()))
        }
        None => (app.parent().unwrap_or(Path::new("/")), None),
    };
    remove_unpacked(parent);
    // With the user's own variable for it, the game would unpack itself in the
    // folder that everybody shares.
    let can_mount =
        !appdir::is_unpacked() && has_fuse(Path::new("/dev/fuse"), std::env::var_os("PATH"));
    let unpack_in = match can_mount {
        true => None,
        false => Some(unpack_dir(parent).map_err(cant)?),
    };
    way.start(command(app, id, way.world, unpack_in.as_deref(), home))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    use super::*;
    use crate::clients::download::DownloadError;
    use crate::clients::download::tests::FakeWeb;
    use crate::clients::launch::tests::{env_of, id};

    struct Shared(Arc<FakeWeb>);
    impl Web for Shared {
        fn get(&self, u: &Url, l: u64, r: &dyn Fn(u64)) -> Result<Reply, DownloadError> {
            self.0.get(u, l, r)
        }
        fn head(&self, u: &Url) -> Result<Reply, DownloadError> {
            self.0.head(u)
        }
    }

    fn setup() -> (Arc<FakeWeb>, AppImageInstaller, tempfile::TempDir) {
        let web = Arc::new(FakeWeb::default());
        publish(&web, "good one", Some("\"1\""));
        let installer = AppImageInstaller {
            web: Box::new(Shared(web.clone())),
            verify: |f| {
                f.starts_with(b"good")
                    .then_some(())
                    .ok_or("not signed with Jagex's key")
            },
        };
        (web, installer, tempfile::tempdir().unwrap())
    }

    #[test]
    fn the_download_ends_at_all_of_it() {
        let (_web, installer, tmp) = setup();
        let last = std::cell::Cell::new(0.0);
        let tell = |part| last.set(part);
        installer.ensure(tmp.path(), None, &tell).unwrap();
        assert_eq!(last.get(), 1.0);
    }

    fn publish(web: &FakeWeb, body: &str, etag: Option<&str>) {
        let reply = Reply {
            body: body.into(),
            etag: etag.map(str::to_owned),
            last_modified: Some("Fri, 11 Dec 2026 15:04:00 GMT".into()),
        };
        let mut replies = web.replies.lock().unwrap();
        replies.insert(APPIMAGE_URL.into(), reply);
    }

    fn installed(id: &str) -> InstallOutcome {
        InstallOutcome::Installed {
            id: id.into(),
            version: "2026-12-11".into(),
        }
    }

    #[test]
    fn installs_then_only_looks_until_the_file_changes() {
        let (web, installer, dir) = setup();
        let ensure = |id| installer.ensure(dir.path(), id, &|_| {}).unwrap();
        assert_eq!(ensure(None), installed("\"1\""));
        let app = dir.path().join(RS3_ENTRY);
        let mode = fs::metadata(&app).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        web.take_calls();

        assert_eq!(ensure(Some("\"1\"")), InstallOutcome::UpToDate);
        assert_eq!(web.take_calls().len(), 1);

        publish(&web, "good two", Some("\"2\""));
        assert_eq!(ensure(Some("\"1\"")), installed("\"2\""));
        assert_eq!(fs::read(&app).unwrap(), b"good two");
        // A file that has gone or is damaged is downloaded again.
        fs::remove_file(&app).unwrap();
        assert_eq!(ensure(Some("\"2\"")), installed("\"2\""));
        fs::write(&app, "damaged").unwrap();
        assert_eq!(ensure(Some("\"2\"")), installed("\"2\""));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_refused_file_never_replaces_the_installed_one() {
        let (web, installer, dir) = setup();
        installer.ensure(dir.path(), None, &|_| {}).unwrap();
        publish(&web, "evil", Some("\"2\""));
        let result = installer.ensure(dir.path(), Some("\"1\""), &|_| {});
        assert!(matches!(result, Err(Rs3Error::Verify(_))), "{result:?}");
        assert_eq!(fs::read(dir.path().join(RS3_ENTRY)).unwrap(), b"good one");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn dates_are_read_or_admitted_unknown() {
        for bad in [None, Some(""), Some("yesterday"), Some("Fri, x Dec 2026")] {
            let reply = Reply {
                last_modified: bad.map(str::to_owned),
                ..Reply::default()
            };
            assert_eq!(version(&reply), "unknown date");
        }
    }

    #[test]
    fn only_a_test_world_needs_an_argument_and_it_unpacks_itself_without_fuse() {
        let app = Path::new("/g/RuneScape.AppImage");
        let with = command(app, &id(), World::Live, None, None);
        assert_eq!(with.get_args().count(), 0);
        assert_eq!(env_of(&with, "APPIMAGE_EXTRACT_AND_RUN"), None);
        assert_eq!(
            env_of(&with, "JX_SESSION_ID"),
            Some(Some("sess-123".into()))
        );
        assert_eq!(env_of(&with, "TMPDIR"), None);
        let without = command(
            app,
            &id(),
            World::PluginTest,
            Some(Path::new("/g/u")),
            Some(Path::new("/g/h")),
        );
        let address = "https://www.runescape.com/k=5/l=0/jav_config_beta.ws";
        assert!(without.get_args().eq(["--configURI", address]));
        assert_eq!(env_of(&without, "TMPDIR"), Some(Some("/g/u".into())));
        assert_eq!(env_of(&with, "HOME"), None);
        assert_eq!(env_of(&without, "HOME"), Some(Some("/g/h".into())));
        assert_eq!(
            env_of(&without, "APPIMAGE_EXTRACT_AND_RUN"),
            Some(Some("1".into()))
        );
    }

    #[test]
    fn unpack_folders_are_private_and_stay_while_in_use() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(RS3_ENTRY), "game").unwrap();
        let (used, ended) = (unpack_dir(dir.path()), unpack_dir(dir.path()));
        let (used, ended) = (used.unwrap(), ended.unwrap());
        assert_eq!(used.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        fs::write(ended.join("file"), "x").unwrap();
        let mut game = Command::new("sleep")
            .arg("60")
            .env("TMPDIR", &used)
            .spawn()
            .unwrap();
        // Just after the start, the system doesn't show its variables yet.
        let end = SystemTime::now() + std::time::Duration::from_secs(10);
        while !is_in_use(&used) && SystemTime::now() < end {
            std::thread::yield_now();
        }
        remove_unpacked(dir.path());
        assert!(used.exists() && !ended.exists());
        game.kill().unwrap();
        game.wait().unwrap();
        remove_unpacked(dir.path());
        assert!(!used.exists());
        assert!(dir.path().join(RS3_ENTRY).exists());
    }

    #[test]
    fn fuse_needs_the_device_and_a_mount_program() {
        let dir = tempfile::tempdir().unwrap();
        let path = || Some(dir.path().into());
        assert!(!has_fuse(dir.path(), path()));
        fs::write(dir.path().join("fusermount3"), "").unwrap();
        assert!(has_fuse(dir.path(), path()));
        assert!(!has_fuse(&dir.path().join("none"), path()));
        assert!(!has_fuse(dir.path(), None));
    }

    #[test]
    fn missing_and_unsigned_games_do_not_start() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join(RS3_ENTRY);
        assert!(matches!(
            start(&app, &id(), Way::PLAIN),
            Err(LaunchError::Rs3NotInstalled)
        ));
        fs::copy("/bin/true", &app).unwrap();
        assert!(matches!(
            start(&app, &id(), Way::PLAIN),
            Err(LaunchError::Verify(_))
        ));
    }

    #[test]
    #[ignore = "downloads ~8 MB from Jagex"]
    fn live_install_verifies() {
        let dir = tempfile::tempdir().unwrap();
        let installer = AppImageInstaller::new(&Stopper::default());
        let out = installer.ensure(dir.path(), None, &|_| {}).unwrap();
        let InstallOutcome::Installed { id, version } = out else {
            panic!("{out:?}");
        };
        assert!(version.starts_with("20"), "{version}");
        let again = installer.ensure(dir.path(), Some(&id), &|_| {}).unwrap();
        assert_eq!(again, InstallOutcome::UpToDate);
        let mut file = fs::read(dir.path().join(RS3_ENTRY)).unwrap();
        appimage::verify(&file).unwrap();
        let middle = file.len() / 2;
        file[middle] ^= 1;
        assert!(appimage::verify(&file).is_err());
    }
}
