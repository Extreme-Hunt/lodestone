//! Lodestone as an AppImage: one file with the libraries of the sign-in window
//! in it, which the system mounts somewhere while it is open
//! (packaging/linux/appimage.sh).

use std::path::{Path, PathBuf};
use std::process::Command;

/// Variables of the AppImage itself. A game that is one too would take them
/// for its own.
pub const VARS: [&str; 5] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD", UNPACKED];

/// Set by packaging/linux/AppRun when the AppImage unpacked itself, because the
/// system can't mount it.
const UNPACKED: &str = "LODESTONE_UNPACKED";
/// What makes it do that.
pub const UNPACK: &str = "--appimage-extract-and-run";

/// Where it is mounted, if `exe`, which is this program, is in there.
pub fn mounted(exe: &Path) -> Option<PathBuf> {
    root(std::env::var_os("APPDIR")?.into(), exe)
}

fn root(dir: PathBuf, exe: &Path) -> Option<PathBuf> {
    (dir.is_absolute() && is_at(exe, &dir.join("usr/bin/lodestone"))).then_some(dir)
}

/// Whether `exe`, which is this program, is at `place`. The system gives its
/// path without links, and one of the folders may be a link. A link in place
/// of the program itself leads to another one.
pub fn is_at(exe: &Path, place: &Path) -> bool {
    let folder = |path: &Path| path.parent()?.canonicalize().ok();
    exe == place
        || exe.file_name() == place.file_name()
            && folder(exe).is_some_and(|there| Some(there) == folder(place))
}

/// What the user opens and what must be replaced or opened again: the AppImage
/// if `exe`, which is this program, is in one, and else `exe`.
pub fn file(exe: &Path) -> PathBuf {
    let image = mounted(exe).and_then(|_| std::env::var_os("APPIMAGE"));
    let image = image.map(PathBuf::from).filter(|image| image.is_absolute());
    image.unwrap_or_else(|| exe.to_owned())
}

/// What has to come first when something opens [`file`].
pub fn first_argument(exe: &Path) -> Option<&'static str> {
    (is_unpacked() && file(exe) != exe).then_some(UNPACK)
}

/// Whether AppImages can't mount themselves here, or aren't meant to. The
/// second variable is the user's own.
pub fn is_unpacked() -> bool {
    [UNPACKED, "APPIMAGE_EXTRACT_AND_RUN"]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
}

/// What the AppImage has and no other package does (packaging/linux/appimage.sh).
const EMPTY: &str = "usr/share/lodestone/empty";

/// The folder with the libraries that came with `exe`, which is this program.
/// Also there when the user unpacked the AppImage by hand: nothing sets the
/// variables then.
pub fn libraries(exe: &Path) -> Option<&Path> {
    let root = exe.ancestors().nth(3)?;
    root.join(EMPTY).is_file().then_some(root)
}

/// The sign-in window uses the libraries in `root` and what belongs to them.
/// The system's own could be of another version.
pub fn configure(helper: &mut Command, root: &Path) {
    let usr = root.join("usr");
    let lib = usr.join("lib/x86_64-linux-gnu");
    let empty = root.join(EMPTY);
    // Modules made for the system's own GTK.
    for name in [
        "GIO_EXTRA_MODULES",
        "GTK_PATH",
        "GTK_EXE_PREFIX",
        "GDK_PIXBUF_MODULEDIR",
    ] {
        helper.env_remove(name);
    }
    helper
        // WebKit finds its other programs from here (packaging/linux/appimage.sh).
        .current_dir(&usr)
        .env("GIO_MODULE_DIR", lib.join("gio/modules"))
        .env("GSETTINGS_SCHEMA_DIR", usr.join("share/glib-2.0/schemas"))
        .env("GDK_PIXBUF_MODULE_FILE", &empty)
        .env("GTK_IM_MODULE_FILE", &empty)
        .env("GST_PLUGIN_SYSTEM_PATH_1_0", "")
        .env("GST_REGISTRY_1_0", "/dev/null");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_program_in_the_appimage_counts() {
        let dir = PathBuf::from("/tmp/.mount_x");
        let ours = Path::new("/tmp/.mount_x/usr/bin/lodestone");
        assert_eq!(root(dir.clone(), ours), Some(dir.clone()));
        // Started from within another AppImage, such as a terminal.
        assert_eq!(root(dir, Path::new("/usr/bin/lodestone")), None);
        assert_eq!(root("".into(), Path::new("usr/bin/lodestone")), None);
    }

    #[test]
    fn its_libraries_are_found_without_its_variables() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("usr/bin/lodestone");
        assert_eq!(libraries(&exe), None);
        std::fs::create_dir_all(dir.path().join("usr/share/lodestone")).unwrap();
        std::fs::write(dir.path().join(EMPTY), "").unwrap();
        assert_eq!(libraries(&exe), Some(dir.path()));
    }

    #[test]
    fn a_folder_may_be_a_link() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().canonicalize().unwrap().join(name);
        std::fs::create_dir_all(path("real/usr/bin")).unwrap();
        std::fs::write(path("real/usr/bin/lodestone"), "").unwrap();
        symlink(path("real"), path("link")).unwrap();
        let exe = path("real/usr/bin/lodestone");
        assert_eq!(root(path("link"), &exe), Some(path("link")));
        // Someone's own build, which an update may not touch.
        symlink(&exe, path("lodestone")).unwrap();
        assert!(!is_at(&exe, &path("lodestone")));
    }
}
