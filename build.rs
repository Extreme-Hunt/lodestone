//! Windows only: gives the program its icon and version details, and puts the
//! library it needs next to it.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/AppIcon.ico");
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set_icon("assets/icon/AppIcon.ico")
            .set("ProductName", "Lodestone")
            .set("FileDescription", "Lodestone")
            .compile()
            .expect("adding the icon with windres");
        webview2_loader::copy();
    }
}

/// A program built with the GNU toolchain doesn't start without
/// `WebView2Loader.dll`. The `webview2-com-sys` crate contains it, but Cargo
/// doesn't put it next to the program.
#[cfg(windows)]
mod webview2_loader {
    use std::env;
    use std::path::{Path, PathBuf};

    const DLL: &str = "WebView2Loader.dll";

    pub fn copy() {
        let folder = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
            Ok("aarch64") => "arm64",
            _ => "x64",
        };
        let from = crate_dir("webview2-com-sys").join(folder).join(DLL);
        let to = program_dir().join(DLL);
        std::fs::copy(&from, &to)
            .unwrap_or_else(|e| panic!("copying {} to {}: {e}", from.display(), to.display()));
        println!("cargo:rerun-if-changed=Cargo.lock");
        // Also puts it back when it is gone.
        println!("cargo:rerun-if-changed={}", to.display());
    }

    /// Where Cargo keeps the source of the version in `Cargo.lock`.
    fn crate_dir(name: &str) -> PathBuf {
        let lock = std::fs::read_to_string("Cargo.lock").expect("reading Cargo.lock");
        let version = lock
            .split("[[package]]")
            .find(|package| package.contains(&format!("name = \"{name}\"")))
            .and_then(|package| package.split("version = \"").nth(1)?.split('"').next())
            .unwrap_or_else(|| panic!("{name} is not in Cargo.lock"));
        // Cargo runs build scripts with CARGO_HOME set.
        let home = PathBuf::from(env::var_os("CARGO_HOME").expect("set by Cargo"));
        std::fs::read_dir(home.join("registry/src"))
            .expect("reading Cargo's package folder")
            .filter_map(Result::ok)
            .map(|index| index.path().join(format!("{name}-{version}")))
            .find(|dir| dir.is_dir())
            .unwrap_or_else(|| panic!("{name} {version} is not in Cargo's package folder"))
    }

    /// `target/release`, from `target/release/build/…/out`.
    fn program_dir() -> PathBuf {
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by Cargo"));
        out.ancestors()
            .find(|dir| dir.ends_with("build"))
            .and_then(Path::parent)
            .expect("OUT_DIR is in Cargo's build folder")
            .to_owned()
    }
}
