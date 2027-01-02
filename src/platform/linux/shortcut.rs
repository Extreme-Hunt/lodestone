//! A shortcut: a line of its own in the desktop's menu.

use std::io::{Error, Result};
use std::path::Path;

use super::{appdir, entry, menu_dir};
use crate::shortcut::{START, Wish};

/// `exe` is this program. scripts/install-linux.sh removes it.
/// Returns what it is called.
pub fn make(exe: &Path, name: &str, wish: &Wish) -> Result<String> {
    let menu = menu_dir(std::env::var_os("XDG_DATA_HOME"));
    let first = appdir::first_argument(exe);
    make_in(&menu, &appdir::file(exe), first, name, wish)?;
    Ok(name.to_owned())
}

fn make_in(menu: &Path, exe: &Path, first: Option<&str>, name: &str, wish: &Wish) -> Result<()> {
    let words = wish.words();
    let text = entry(exe, first, name, &format!(" {START} {words}")).map_err(Error::other)?;
    std::fs::create_dir_all(menu)?;
    let file = format!("lodestone-start-{}.desktop", words.replace(' ', "-"));
    crate::files::replace(
        &menu.join(file),
        format!("{text}Categories=Game;\n").as_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::Client;

    /// As scripts/install-linux.sh has it.
    #[test]
    fn the_menu_is_the_one_of_the_desktop() {
        let menu = menu_dir(Some("/data".into()));
        assert_eq!(menu, Path::new("/data/applications"));
        let home = std::env::home_dir().unwrap();
        assert_eq!(menu_dir(None), home.join(".local/share/applications"));
    }

    #[test]
    fn a_shortcut_is_a_line_in_the_menu() {
        let dir = tempfile::tempdir().unwrap();
        let menu = dir.path().join("applications");
        let wish = Wish::new(Client::RuneLite, "12").unwrap();
        make_in(
            &menu,
            Path::new("/opt/my games/lodestone"),
            None,
            "A (RuneLite)",
            &wish,
        )
        .unwrap();
        let text = std::fs::read_to_string(menu.join("lodestone-start-runelite-12.desktop"));
        let text = text.unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert!(lines.contains(&"Name=A (RuneLite)"));
        assert!(lines.contains(&r#"Exec="/opt/my games/lodestone" --start runelite 12"#));
        assert!(lines.contains(&"TryExec=/opt/my games/lodestone"));
    }
}
