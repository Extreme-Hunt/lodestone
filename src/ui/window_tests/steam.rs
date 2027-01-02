//! Adding Lodestone to Steam.

use super::*;

const LIST: &str = "Steam/userdata/7/config/shortcuts.vdf";

/// The settings of somebody who uses Steam.
fn settings() -> Window {
    let mut w = Window::new();
    std::fs::create_dir_all(w.dir.path().join("Steam/userdata/7")).unwrap();
    open_settings(&mut w, "Startup and closing");
    w.settle();
    w
}

#[test]
fn lodestone_is_added_to_steam_and_removed() {
    let mut w = settings();
    assert!(w.sees("Close Steam first"));
    w.click("Add to Steam");
    w.until("Added to Steam");
    assert!(w.sees("Lodestone is in your Steam library"));
    assert!(w.dir.path().join(LIST).exists());
    // Time for a click that isn't the second of two.
    w.harness.run_steps(4);
    w.click("Remove from Steam");
    w.until("Removed from Steam");
    assert!(w.sees("Close Steam first"));
}

#[test]
fn an_open_steam_has_to_be_closed() {
    let mut w = settings();
    w.has_steam_open.store(true, Ordering::Relaxed);
    w.click("Add to Steam");
    w.until("Steam is still open. Close it and try again.");
    assert!(w.sees("Add to Steam") && !w.dir.path().join(LIST).exists());
}

#[test]
fn a_list_that_lodestone_doesnt_know_is_not_changed() {
    let mut w = settings();
    let list = w.dir.path().join(LIST);
    std::fs::create_dir(list.parent().unwrap()).unwrap();
    std::fs::write(&list, "new").unwrap();
    w.click("Add to Steam");
    w.until("is not what Lodestone expects");
    assert_eq!(std::fs::read(list).unwrap(), b"new");
}

#[test]
fn without_steam_there_is_nothing_about_it() {
    let mut w = Window::new();
    open_settings(&mut w, "Startup and closing");
    w.settle();
    assert!(!w.sees("Add Lodestone to Steam"));
}
