//! What the system shows of Lodestone outside its window, and what is asked
//! there: the icon in the system tray, where it stays when its window closes,
//! the menu of that icon or of the one in the Dock, and shortcuts.

use crate::shortcut::Wish;

#[derive(Debug, Clone, PartialEq)]
pub enum Asked {
    /// By the icon, or because Lodestone was started again.
    Open,
    Quit,
    /// These characters, one after the other.
    Start(Vec<Wish>),
}

/// A line in the menu.
#[derive(Debug, Clone, PartialEq)]
pub enum Offer {
    Group {
        text: String,
        wishes: Vec<Wish>,
    },
    /// With a menu of its own, for the client.
    Character {
        name: String,
        wishes: Vec<Wish>,
    },
}

pub trait Tray {
    /// Whether the window can go into an icon of its own.
    fn has_icon(&self) -> bool {
        true
    }
    /// Puts the icon there. Without it the window must stay reachable.
    fn show(&mut self) -> bool;
    fn hide(&mut self);
    /// What the menu has from now on.
    fn offer(&mut self, all: Vec<Offer>);
    fn asked(&mut self) -> Option<Asked>;
}
