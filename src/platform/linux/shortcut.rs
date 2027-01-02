//! A shortcut: a line of its own in the desktop's menu.

use std::io::{Error, Result};
use std::path::Path;

use super::{appdir, entry, icon_file, menu_dir};
use crate::shortcut::{START, Wish};

/// `exe` is this program. scripts/install-linux.sh removes it.
/// Returns what it is called.
pub fn make(exe: &Path, name: &str, wish: &Wish) -> Result<String> {
    let data_home = std::env::var_os("XDG_DATA_HOME");
    let menu = menu_dir(data_home.clone());
    let first = appdir::first_argument(exe);
    make_in(&menu, &appdir::file(exe), first, name, wish)?;
    // Every other package puts it somewhere itself.
    if appdir::libraries(exe).is_some()
        && let Err(e) = add_icon(&icon_file(data_home))
    {
        crate::log::note("the icon of a shortcut", &e);
    }
    Ok(name.to_owned())
}

fn add_icon(file: &Path) -> Result<()> {
    std::fs::create_dir_all(file.parent().unwrap_or(file))?;
    crate::files::replace(file, crate::ui::APP_ICON_PNG)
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
    fn the_icon_is_where_the_install_script_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = icon_file(Some(dir.path().into()));
        add_icon(&file).unwrap();
        assert!(image::open(&file).is_ok());
        let script = include_str!("../../../scripts/install-linux.sh");
        let place = file.strip_prefix(dir.path()).unwrap().to_str().unwrap();
        assert!(script.contains(&format!("ICON=\"$DATA/{place}\"")));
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
