//! A shortcut: a line of its own in the desktop's menu.

use std::io::{Error, Result};
use std::path::Path;

use super::{appdir, data_dir, entry};
use crate::shortcut::{START, Wish};

/// `exe` is this program. scripts/install-linux.sh removes it.
pub fn make(exe: &Path, name: &str, wish: &Wish) -> Result<()> {
    let menu = data_dir().with_file_name("applications");
    make_in(&menu, &appdir::file(exe), name, wish)
}

fn make_in(menu: &Path, exe: &Path, name: &str, wish: &Wish) -> Result<()> {
    let words = wish.words();
    let text = entry(exe, name, &format!(" {START} {words}")).map_err(Error::other)?;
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

    #[test]
    fn a_shortcut_is_a_line_in_the_menu() {
        let dir = tempfile::tempdir().unwrap();
        let menu = dir.path().join("applications");
        let wish = Wish::new(Client::RuneLite, "12").unwrap();
        make_in(
            &menu,
            Path::new("/opt/my games/lodestone"),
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
