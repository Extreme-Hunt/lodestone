//! Clicks that land on something else than what they were meant for.

use super::running::{Game as Running, click_twice};
use super::*;
use crate::auth::api::Character;

/// So many that the list runs on behind every message.
fn many() -> Vec<AccountEntry> {
    let mut all = accounts();
    all[0].characters = (1..=16)
        .map(|n| Character {
            account_id: format!("a-{n}"),
            display_name: format!("Character {n}"),
        })
        .collect();
    all
}

fn quick_launch(size: Vec2) -> Window {
    let mut w = simple(FakeWeb::default());
    w.harness.set_size(size);
    w.tell([Event::AccountsChanged(many()), Event::Idle]);
    w.settle();
    w
}

fn place(w: &Window, name: &str) -> egui::Pos2 {
    w.harness.get_by_label(name).rect().center()
}

fn click(w: &mut Window, at: egui::Pos2) {
    w.harness.hover_at(at);
    w.harness.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    w.harness.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    pass(w, 0.05);
}

const SIZES: [Vec2; 3] = [SIMPLE_SIZE, vec2(720.0, 560.0), SIZE];

#[test]
fn closing_a_message_twice_starts_nothing() {
    for size in SIZES {
        let crash = Running::new(1, "b", "Lone Pine", Client::RuneLite).started();
        for events in [
            vec![Event::Error("Something went wrong".into()), Event::Idle],
            vec![crash, ended(1, Ending::ByItself, None)],
        ] {
            let mut w = quick_launch(size);
            w.tell(events);
            w.settle();
            let at = place(&w, "Close message");
            click_twice(&mut w, at, 0.2);
            assert!(!w.sees("Close message"));
            assert!(w.commands.try_recv().is_err(), "{size}");
            // One that is meant for the button works.
            pass(&mut w, 1.0);
            click_twice(&mut w, at, 0.2);
            assert!(w.commands.try_recv().is_ok(), "nothing was behind it");
        }
    }
}

#[test]
fn choosing_a_character_twice_changes_nothing_else() {
    for size in [vec2(720.0, 560.0), SIZE] {
        for name in ["Stonecutter", "Copperling", "Lone Pine"] {
            let mut w = Window::new().with_accounts();
            w.harness.set_size(size);
            w.settle();
            w.click("Character: Stonecutter, Main#1234");
            w.settle();
            let rows = w.harness.query_all_by_label_contains(name);
            let at = rows.last().unwrap().rect().center();
            let before = w.preferences().old_school_client;
            click_twice(&mut w, at, 0.2);
            assert!(w.sees(&format!("Character: {name}")));
            assert_eq!(w.preferences().old_school_client, before, "{size} {name}");
            assert!(w.commands.try_recv().is_err(), "{size} {name}");
        }
    }
}

/// The mouse is already on its way to a button.
#[test]
fn a_bar_that_appears_doesnt_make_a_click_start_another_character() {
    let button = "Play RuneLite as Character 5";
    for moved in [0.0, 200.0] {
        let mut w = quick_launch(SIMPLE_SIZE);
        let at = place(&w, button);
        w.harness.hover_at(at + vec2(0.0, moved));
        pass(&mut w, 0.1);
        let newer = crate::feeds::update::parse(br#"{"tag_name":"v99.0.0"}"#);
        w.harness.state_mut().newest = newer;
        pass(&mut w, 0.1);
        assert!(place(&w, button).y > at.y + 40.0);
        click_twice(&mut w, at, 0.2);
        assert!(w.commands.try_recv().is_err());
        pass(&mut w, 1.0);
        w.click(button);
        assert!(w.commands.try_recv().is_ok());
    }
}

/// Another click on the chosen one takes it away, also when its picture came
/// between the two clicks of one double click.
#[test]
fn choosing_a_background_twice_keeps_it() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Background");
    let tiles = w.harness.query_all_by_label_contains("Castle wall");
    let at = tiles.last().unwrap().rect().center();
    for (between, chosen) in [(0.1, Background::Castle), (1.0, Background::Plain)] {
        click(&mut w, at);
        // The picture comes, in no time of the window's own.
        std::thread::sleep(Duration::from_millis(400));
        pass(&mut w, between);
        click(&mut w, at);
        w.settle();
        assert_eq!(w.preferences().background, chosen);
        pass(&mut w, 1.0);
        w.harness.state_mut().prefs.background = Background::Plain;
        w.settle();
    }
}
