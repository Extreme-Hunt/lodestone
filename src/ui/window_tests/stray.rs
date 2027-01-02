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
fn a_click_elsewhere_right_after_closing_something_counts() {
    for gap in [0.1, 0.3, 0.5] {
        let mut w = quick_launch(vec2(720.0, 560.0));
        w.tell([Event::Error("Something went wrong".into()), Event::Idle]);
        w.settle();
        let card = place(&w, "Close message");
        let behind: Vec<_> = (1..=16)
            .map(|n| format!("Play RuneLite as Character {n}"))
            .filter_map(|name| Some(w.harness.query_by_label(&name)?.rect().center()))
            .collect();
        let near = behind.into_iter().min_by(|a, b| {
            let far = |p: &egui::Pos2| (p.y - card.y).abs();
            far(a).total_cmp(&far(b))
        });
        click(&mut w, card);
        pass(&mut w, gap);
        click(&mut w, near.unwrap());
        assert!(w.commands.try_recv().is_ok(), "message, {gap}");

        let web = FakeWeb::default();
        *web.notice.lock().unwrap() = r#"{"psaEnabled":true,"psaMessage":"Back at noon."}"#.into();
        let mut w = Window::with(web.clone(), web, SIZE).with_accounts();
        pass(&mut w, 1.0);
        let at = place(&w, "Close Old School notice");
        click(&mut w, at);
        pass(&mut w, gap);
        let play = place(&w, "Play");
        click(&mut w, play);
        assert!(w.commands.try_recv().is_ok(), "notice, {gap}");
    }
}

/// The next one takes its place.
#[test]
fn closing_a_bar_twice_leaves_the_next_one() {
    for gap in [0.1, 0.2, 0.3, 0.5] {
        let web = FakeWeb::default();
        *web.notice.lock().unwrap() = r#"{"psaEnabled":true,"psaMessage":"Back at noon."}"#.into();
        let mut w = Window::with(web.clone(), web, SIZE).with_accounts();
        w.harness.state_mut().newest = crate::feeds::update::parse(br#"{"tag_name":"v99.0.0"}"#);
        pass(&mut w, 1.0);
        let at = place(&w, "Close Old School notice");
        click_twice(&mut w, at, gap);
        pass(&mut w, 1.0);
        assert!(!w.sees("Back at noon."), "{gap}");
        assert!(w.sees("Lodestone 99.0.0 is available"), "{gap}");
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

/// Messages float, so the buttons beside them stay what they were.
#[test]
fn a_message_that_comes_or_goes_drops_no_click_beside_it() {
    let button = "Play RuneLite as Character 2";
    for wait in [0.1, 0.4] {
        let mut w = quick_launch(SIZE);
        let at = place(&w, button);
        w.harness.hover_at(at);
        w.harness.state_mut().say("Launched Character 1");
        pass(&mut w, wait);
        assert!(w.sees("Close message"));
        click(&mut w, at);
        assert!(w.commands.try_recv().is_ok(), "{wait} after it came");
    }
}

#[test]
fn a_message_that_comes_under_the_mouse_isnt_clicked() {
    let mut w = quick_launch(SIZE);
    w.tell([Event::Error("Something went wrong".into())]);
    w.settle();
    let at = place(&w, "Close message");
    w.harness.state_mut().message = None;
    pass(&mut w, 1.0);
    w.harness.state_mut().error("Something went wrong");
    pass(&mut w, 0.1);
    click(&mut w, at);
    assert!(w.sees("Close message"));
    // And that doesn't go on for ever.
    for _ in 0..3 {
        pass(&mut w, 0.2);
        click(&mut w, at);
    }
    assert!(!w.sees("Close message"));
}

#[test]
fn rows_that_become_one_dont_make_a_click_start_another_character() {
    let mut w = quick_launch(SIZE);
    let mut all = many();
    all[0].characters.truncate(3);
    w.tell([Event::AccountsChanged(all.clone())]);
    w.settle();
    pass(&mut w, 1.0);
    let at = place(&w, "Play RuneLite as Character 2");
    all[0].needs_sign_in = true;
    w.harness.hover_at(egui::pos2(5.0, 300.0));
    w.events.send(Event::AccountsChanged(all)).unwrap();
    pass(&mut w, 0.1);
    for y in [0.0, 54.0, 108.0, 162.0, 216.0] {
        click(&mut w, at + vec2(0.0, y));
    }
    assert!(w.commands.try_recv().is_err());
}

#[test]
fn a_sign_in_that_ends_under_the_mouse_starts_no_game() {
    let mut w = quick_launch(SIZE);
    let mut all = many();
    all.truncate(1);
    all[0].characters.truncate(1);
    let signed_in = all.clone();
    all[0].needs_sign_in = true;
    w.tell([Event::AccountsChanged(all)]);
    w.settle();
    pass(&mut w, 1.0);
    w.harness.hover_at(egui::pos2(5.0, 300.0));
    w.events.send(Event::AccountsChanged(signed_in)).unwrap();
    pass(&mut w, 0.1);
    let at = place(&w, "Play RuneLite as Character 1");
    click(&mut w, at);
    assert!(w.commands.try_recv().is_err());
}

#[test]
fn a_button_that_gets_another_meaning_is_clicked_once() {
    let mut w = Window::with_update();
    let at = place(&w, "Update Lodestone and open it again");
    click_twice(&mut w, at, 0.2);
    assert!(w.sees("Cancel the update"));
    pass(&mut w, 1.0);
    let at = place(&w, "Cancel the update");
    click_twice(&mut w, at, 0.2);
    assert!(!w.sees("Cancel the update"));

    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "General");
    let ahead = |state| Event::Ahead {
        client: Client::RuneScape,
        state,
    };
    w.tell([ahead(State::Downloading(0.42))]);
    w.stopper.begin(Client::RuneScape);
    let at = place(&w, "Pause the download of RuneScape");
    click(&mut w, at);
    w.events.send(ahead(State::Paused)).unwrap();
    pass(&mut w, 0.1);
    assert!(w.sees("Continue the download of RuneScape"));
    while w.commands.try_recv().is_ok() {}
    click(&mut w, at);
    assert!(w.commands.try_recv().is_err());
}
