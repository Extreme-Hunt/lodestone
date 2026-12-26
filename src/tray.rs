//! Lodestone in the system tray, where it stays when its window closes.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Asked {
    /// By the icon, or because Lodestone was started again.
    Open,
    Quit,
}

pub trait Tray {
    /// Puts the icon there. Without it the window must stay reachable.
    fn show(&mut self) -> bool;
    fn hide(&mut self);
    fn asked(&mut self) -> Option<Asked>;
}
