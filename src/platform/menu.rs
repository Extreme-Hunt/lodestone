//! The menu of Lodestone's icon, next to the clock or in the Dock.

#[cfg(target_os = "macos")]
use muda::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Result, Submenu};
#[cfg(windows)]
use tray_icon::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Result, Submenu};

use crate::shortcut::Wish;
use crate::tray::{Asked, Offer};

const OPEN: &str = "open";
const QUIT: &str = "quit";

/// Puts these lines in `menu` instead of what it had.
pub fn fill(menu: &Menu, offers: &[Offer], opens: bool) -> Result<()> {
    while menu.remove_at(0).is_some() {}
    let mut lines: Vec<Box<dyn IsMenuItem>> = vec![];
    for offer in offers {
        lines.push(match offer {
            Offer::Group { text, wishes } => line(text, &name_of(wishes)),
            Offer::Character { name, wishes } => {
                let clients = Submenu::new(plain(name), true);
                for wish in wishes {
                    clients.append(&*line(wish.client().name(), &wish.words()))?;
                }
                Box::new(clients)
            }
        });
    }
    if opens {
        if !lines.is_empty() {
            lines.push(Box::new(PredefinedMenuItem::separator()));
        }
        lines.push(line("Open Lodestone", OPEN));
        lines.push(line("Quit Lodestone", QUIT));
    }
    lines.iter().try_for_each(|line| menu.append(&**line))
}

fn line(text: &str, name: &str) -> Box<dyn IsMenuItem> {
    Box::new(MenuItem::with_id(name, plain(text), true, None))
}

/// A single `&` would underline the letter behind it.
fn plain(text: &str) -> String {
    text.replace('&', "&&")
}

/// The name of a line says all there is to know. The menu may have changed
/// before the click arrives.
fn name_of(wishes: &[Wish]) -> String {
    wishes.iter().map(Wish::words).collect::<Vec<_>>().join(",")
}

/// What a click on the line with this name asks.
pub fn asked(name: &str) -> Option<Asked> {
    match name {
        OPEN => Some(Asked::Open),
        QUIT => Some(Asked::Quit),
        wishes => {
            let all: Option<Vec<_>> = wishes.split(',').map(Wish::from_words).collect();
            all.map(Asked::Start)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clients::Client;

    #[test]
    fn a_line_says_what_it_starts() {
        let wish = |client, id| Wish::new(client, id).unwrap();
        let both = vec![wish(Client::RuneLite, "1"), wish(Client::Hdos, "2")];
        assert_eq!(asked(&name_of(&both)), Some(Asked::Start(both.clone())));
        assert_eq!(
            asked(&name_of(&both[..1])),
            Some(Asked::Start(vec![both[0].clone()]))
        );
        assert_eq!(asked(OPEN), Some(Asked::Open));
        assert_eq!(asked(QUIT), Some(Asked::Quit));
        assert_eq!(asked("something else"), None);
        assert_eq!(plain("Tom & Jerry"), "Tom && Jerry");
    }
}
