//! Lodestone as an AppImage: one file with the libraries of the sign-in window
//! in it, which the system mounts somewhere while it is open
//! (packaging/linux/appimage.sh).

use std::path::{Path, PathBuf};
use std::process::Command;

/// Variables of the AppImage itself. A game that is one too would take them
/// for its own.
pub const VARS: [&str; 4] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD"];

/// Where it is mounted, if `exe`, which is this program, is in there.
pub fn mounted(exe: &Path) -> Option<PathBuf> {
    root(std::env::var_os("APPDIR")?.into(), exe)
}

fn root(dir: PathBuf, exe: &Path) -> Option<PathBuf> {
    (dir.is_absolute() && exe == dir.join("usr/bin/lodestone")).then_some(dir)
}

/// What the user opens and what must be replaced or opened again: the AppImage
/// if `exe`, which is this program, is in one, and else `exe`.
pub fn file(exe: &Path) -> PathBuf {
    let image = mounted(exe).and_then(|_| std::env::var_os("APPIMAGE"));
    let image = image.map(PathBuf::from).filter(|image| image.is_absolute());
    image.unwrap_or_else(|| exe.to_owned())
}

/// The sign-in window uses the libraries in `root` and what belongs to them.
/// The system's own could be of another version.
pub fn configure(helper: &mut Command, root: &Path) {
    let usr = root.join("usr");
    let lib = usr.join("lib/x86_64-linux-gnu");
    let empty = usr.join("share/lodestone/empty");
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
}
