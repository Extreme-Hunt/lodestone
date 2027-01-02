//! Settings, Graphics.

use super::*;
use crate::clients::launch::LaunchIdentity;
use crate::graphics::{Card, Driver, Graphics, Kind};
use crate::secret::Secret;

fn laptop() -> Found {
    let card = |name: &str, kind| Card {
        name: name.into(),
        kind,
    };
    Found {
        cards: vec![
            card("NVIDIA GeForce RTX 4060 Laptop GPU", Kind::Fast),
            card("Intel UHD Graphics 630", Kind::Economical),
        ],
        can_choose: true,
        ..Found::default()
    }
}

fn flatpak() -> Found {
    let command = "flatpak install flathub org.freedesktop.Platform.GL.nvidia-580-95-05";
    Found {
        driver: Some(Driver::Missing {
            command: command.into(),
        }),
        needs_fix: true,
        ..laptop()
    }
}

/// A RuneLite that said on which card it ran.
fn played(w: &Window, card: &str) {
    let who = LaunchIdentity {
        session_id: Secret::new("session"),
        character_id: "u1-Stonecutter".into(),
        display_name: "Stonecutter".into(),
    };
    let logs = Logs::new(w.dir.path().join("logs"), w.dir.path());
    let log = logs.begin(Client::RuneLite, &who, "Stonecutter").unwrap();
    let text = format!("[Client] INFO GpuPlugin - Using device: {card}\n");
    std::fs::write(w.dir.path().join("logs").join(log.file()), text).unwrap();
}

fn open(found: Found) -> Window {
    let mut w = Window::new().with_accounts();
    *w.graphics.lock().unwrap() = found;
    open_settings(&mut w, "Graphics");
    w.settle();
    w
}

const FAST: &str = "NVIDIA GeForce RTX 4060 Laptop GPU. Faster. Uses more battery";

/// How the next game of this client starts.
fn starts(w: &mut Window, client: Client) -> Graphics {
    w.harness.state_mut().start(crate::preferences::Start {
        client,
        sub: "u1".into(),
        character_id: "u1-a".into(),
        world: World::Live,
    });
    let command = w.commands.try_iter().last().unwrap();
    w.events.send(Event::Idle).unwrap();
    w.harness.run_steps(2);
    match command {
        Command::LaunchRuneLite { wrapper, .. } | Command::LaunchRs3 { wrapper, .. } => {
            wrapper.graphics()
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn games_start_on_the_chosen_card() {
    let mut w = open(laptop());
    assert!(w.sees("Two graphics cards found"));
    assert_eq!(starts(&mut w, Client::RuneLite), Graphics::Any);
    w.scroll_and_click(FAST);
    assert_eq!(w.preferences().graphics_card, Some(Kind::Fast));
    for client in [Client::RuneLite, Client::RuneScape] {
        assert_eq!(starts(&mut w, client), Graphics::Card(Kind::Fast));
    }
}

#[test]
fn with_one_card_there_is_nothing_to_choose() {
    let mut found = laptop();
    found.cards.truncate(1);
    found.can_choose = false;
    let w = open(found);
    assert!(w.sees("One graphics card found"));
    assert!(!w.sees("Graphics card for games"));
    assert!(!w.sees("Use the fix for NVIDIA on Wayland"));
}

#[test]
fn a_choice_that_isnt_possible_is_explained() {
    let mut w = open(Found {
        can_choose: false,
        ..laptop()
    });
    assert!(w.sees("Graphics card for games"));
    assert!(w.sees("switcheroo-control"));
    assert!(!w.sees(FAST));
    // Such as after a card was taken out. It can still be undone.
    w.harness.state_mut().prefs.graphics_card = Some(Kind::Fast);
    w.harness.run_steps(2);
    assert!(w.sees("The one that you chose can’t be used now"));
    assert!(!w.sees(FAST));
    w.scroll_and_click("Let the system choose. As it goes without Lodestone");
    assert_eq!(w.preferences().graphics_card, None);
}

#[test]
fn the_fix_is_only_for_runescape() {
    let mut w = open(flatpak());
    w.scroll_and_click(FAST);
    w.scroll_and_click("Use the fix for NVIDIA on Wayland");
    assert!(w.preferences().nvidia_fix);
    let fix = Graphics::NvidiaFix(Some(Kind::Fast));
    assert_eq!(starts(&mut w, Client::RuneScape), fix);
    let other = starts(&mut w, Client::RuneLite);
    assert_eq!(other, Graphics::Card(Kind::Fast));
}

#[test]
fn a_missing_driver_comes_with_the_command_for_it() {
    let mut w = open(flatpak());
    assert!(w.sees("Warning: The NVIDIA driver for Flatpak is missing"));
    w.click("Copy command");
    assert!(w.sees("Copied"));
    w.harness.run_steps(12);
    assert!(w.sees("Copy command"));
}

#[test]
fn checking_again_finds_what_changed() {
    let mut w = open(flatpak());
    *w.graphics.lock().unwrap() = laptop();
    w.harness.get_by_label("Check graphics again").click();
    w.harness.run_steps(3);
    assert!(w.sees("Checking…"), "also when the answer comes at once");
    w.harness.run_steps(8);
    w.settle();
    assert!(w.sees("Two graphics cards found"));
    assert!(!w.sees("Warning: The NVIDIA driver for Flatpak is missing"));
}

#[test]
fn a_driver_that_hangs_doesnt_take_the_page_along() {
    let mut w = open(laptop());
    let cards = w.graphics.clone();
    let hangs = cards.lock().unwrap();
    w.harness.get_by_label("Check graphics again").click();
    w.harness.run_steps(20);
    assert!(w.sees("Checking…") && !w.sees("Two graphics cards found"));
    w.harness.run_steps(30);
    assert!(w.sees("Two graphics cards found"), "what was known");
    assert!(w.sees("Warning: Your graphics driver doesn’t answer"));
    // And everything else still loads.
    let folders = crate::feeds::loader::Want::Folders(vec![]);
    w.harness.state().loader.ask(folders.clone());
    let end = Instant::now() + Duration::from_secs(10);
    while w.harness.state().loader.waits_for(&folders) {
        assert!(Instant::now() < end, "the folders wait for the driver");
        w.harness.run_steps(1);
    }
    drop(hangs);
    w.settle();
    assert!(!w.sees("doesn’t answer"));
}

#[test]
fn a_choice_stays_possible_when_the_first_check_hangs() {
    let prefs = Preferences {
        graphics_card: Some(Kind::Fast),
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIZE, &prefs).with_accounts();
    let cards = w.graphics.clone();
    let hangs = cards.lock().unwrap();
    w.click("Settings");
    w.harness.run_steps(4);
    w.click("Graphics");
    w.harness.run_steps(50);
    assert!(w.sees("Warning: Your graphics driver doesn’t answer"));
    assert!(!w.sees("can’t be used now") && !w.sees("can’t see which"));
    assert!(w.sees("The economical graphics card"));
    drop(hangs);
    w.settle();
}

#[test]
fn the_card_of_the_last_runelite_is_shown_each_time_the_settings_open() {
    let mut w = open(laptop());
    assert!(!w.sees("RuneLite used Intel UHD Graphics 630"));
    w.click("Close Launcher settings");
    w.harness.run_steps(2);
    played(&w, "Intel(R) UHD Graphics 630");
    open_settings(&mut w, "Graphics");
    w.settle();
    assert!(w.sees("Warning: RuneLite used Intel UHD Graphics 630"));
}

#[test]
fn a_system_without_a_choice_has_no_page() {
    let mut w = Window::new().with_accounts();
    w.harness.state_mut().has_graphics = false;
    w.click("Settings");
    w.harness.run_steps(4);
    assert!(w.sees("Old School"));
    assert!(!w.sees("Graphics"));
}

#[test]
#[ignore = "writes pictures"]
fn pictures_of_graphics() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for size in [SIZE, vec2(720.0, 560.0)] {
            let prefs = Preferences {
                theme,
                ..Default::default()
            };
            let web = FakeWeb::default();
            let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
            *w.graphics.lock().unwrap() = flatpak();
            played(&w, "llvmpipe (LLVM 21)");
            open_settings(&mut w, "Graphics");
            w.settle();
            let picture = w.harness.render().unwrap();
            let name = format!("graphics-{theme:?}-{}.png", size.y);
            picture.save(PathBuf::from(&folder).join(name)).unwrap();
        }
    }
}
