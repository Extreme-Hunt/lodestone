//! Shortcuts, and the menu of Lodestone's icon.

use super::running::Game as Running;
use super::*;
use crate::preferences::{Group, Start};

fn wish(client: Client, character: &str) -> Wish {
    Wish::new(client, character).unwrap()
}

/// Ids as Jagex has them, and two accounts that can play.
fn numbered() -> Vec<AccountEntry> {
    let mut all = accounts();
    let mut number = 0;
    for character in all.iter_mut().flat_map(|a| &mut a.characters) {
        number += 1;
        character.account_id = number.to_string();
    }
    all
}

fn window() -> Window {
    let mut w = Window::new();
    w.tell([Event::AccountsChanged(numbered()), Event::Idle]);
    w
}

fn ask(w: &mut Window, wishes: &[Wish]) {
    w.tray.1.lock().unwrap().push(Asked::Start(wishes.to_vec()));
    w.harness.run_steps(3);
}

/// Whether the window comes to the front after this.
fn comes(w: &mut Window, events: impl IntoIterator<Item = Event>) -> bool {
    for event in events {
        w.events.send(event).unwrap();
    }
    (0..3).fold(false, |came, _| {
        w.harness.step();
        let output = &w.harness.output().viewport_output[&ViewportId::ROOT];
        came | output.commands.contains(&ViewportCommand::Focus)
    })
}

fn asked(w: &Window, wishes: &[Wish]) {
    w.tray.1.lock().unwrap().push(Asked::Start(wishes.to_vec()));
}

/// With its window in the tray.
fn in_tray() -> Window {
    let prefs = Preferences {
        close_to_tray: true,
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIZE, &prefs);
    w.tell([Event::AccountsChanged(numbered()), Event::Idle]);
    w.after(ViewportEvent::Close);
    w.harness.run_steps(2);
    assert!(w.harness.state().in_tray);
    w
}

fn running(character: &str) -> Event {
    let mut game = Running::new(1, "a", "Stonecutter", Client::RuneLite).started();
    if let Event::GameStarted { character_id, .. } = &mut game {
        *character_id = character.into();
    }
    game
}

fn started(w: &Window) -> Vec<String> {
    let all = w.commands.try_iter().filter_map(|command| match command {
        Command::LaunchRuneLite { character_id, .. } => Some(format!("runelite {character_id}")),
        Command::LaunchHdos { character_id, .. } => Some(format!("hdos {character_id}")),
        _ => None,
    });
    all.collect()
}

#[test]
fn a_shortcut_starts_its_character() {
    let mut w = window();
    ask(&mut w, &[wish(Client::Hdos, "2")]);
    assert_eq!(started(&w), ["hdos 2"]);
}

#[test]
fn what_is_asked_too_early_waits_for_the_accounts() {
    let mut w = Window::new();
    ask(&mut w, &[wish(Client::RuneLite, "1")]);
    assert!(started(&w).is_empty() && !w.sees("any more") && !w.sees("starts when"));
    w.tell([Event::AccountsChanged(numbered()), Event::Idle]);
    assert_eq!(started(&w), ["runelite 1"]);
}

#[test]
fn a_shortcut_without_a_character_says_so() {
    let mut w = window();
    ask(&mut w, &[wish(Client::RuneLite, "99")]);
    assert!(w.sees("Lodestone doesn’t have that character"));
    ask(&mut w, &[wish(Client::RuneLite, "4")]);
    assert!(w.sees("Old one#9012 has to sign in again"));
    assert!(started(&w).is_empty());
}

#[test]
fn a_game_that_runs_isnt_started_again() {
    let mut w = window();
    let mut running = Running::new(1, "a", "Stonecutter", Client::RuneLite).started();
    if let Event::GameStarted { character_id, .. } = &mut running {
        *character_id = "1".into();
    }
    w.tell([running]);
    ask(&mut w, &[wish(Client::RuneLite, "1")]);
    assert!(started(&w).is_empty());
    ask(
        &mut w,
        &[wish(Client::RuneLite, "1"), wish(Client::RuneLite, "2")],
    );
    assert_eq!(started(&w), ["runelite 2"]);
    w.tell([Event::Idle]);
    // A whole group that plays.
    let twice = [wish(Client::RuneLite, "1"), wish(Client::RuneLite, "1")];
    ask(&mut w, &twice);
    assert!(started(&w).is_empty() && w.sees("Everyone in that group is playing already"));
    // One that is going away starts again.
    w.harness.state_mut().running[0].stopping = true;
    ask(&mut w, &[wish(Client::RuneLite, "1")]);
    assert_eq!(started(&w), ["runelite 1"]);
}

#[test]
fn what_went_wrong_stays_when_another_starts() {
    let mut w = window();
    for id in ["1", "99"] {
        let asked = Asked::Start(vec![wish(Client::RuneLite, id)]);
        // The last one is taken first.
        w.tray.1.lock().unwrap().push(asked);
    }
    w.harness.run_steps(3);
    assert_eq!(started(&w), ["runelite 1"]);
    assert!(w.sees("Lodestone doesn’t have that character"));
}

#[test]
fn a_game_that_has_to_wait_says_so() {
    let mut w = Window::new();
    w.tell([Event::AccountsChanged(numbered()), Event::Idle]);
    w.harness.state_mut().task = Some(Task::Other);
    ask(&mut w, &[wish(Client::RuneLite, "1")]);
    assert!(started(&w).is_empty());
    assert!(w.sees("Your game starts when Lodestone is done"));
    w.tell([Event::Idle]);
    assert_eq!(started(&w), ["runelite 1"]);
}

/// In the tray nobody would see it.
#[test]
fn what_goes_wrong_opens_the_window() {
    let prefs = Preferences {
        close_to_tray: true,
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIZE, &prefs);
    w.tell([Event::AccountsChanged(numbered()), Event::Idle]);
    w.tell([Event::Error("An older one".into())]);
    w.after(ViewportEvent::Close);
    w.harness.run_steps(2);
    assert!(w.harness.state().in_tray);
    ask(&mut w, &[wish(Client::RuneLite, "1")]);
    assert!(w.harness.state().in_tray);
    w.tell([Event::Error("No luck".into()), Event::Idle]);
    assert!(!w.harness.state().in_tray && w.sees("No luck"));
}

#[test]
fn an_error_that_nobody_read_stays_when_a_shortcut_starts() {
    let mut w = Window::new();
    ask(&mut w, &[wish(Client::RuneLite, "1")]);
    w.tell([
        Event::Error("Signing in failed".into()),
        Event::AccountsChanged(numbered()),
        Event::Idle,
    ]);
    assert_eq!(started(&w), ["runelite 1"]);
    assert!(w.sees("Signing in failed"));
}

#[test]
fn what_a_waiting_game_said_goes_when_it_starts() {
    let mut w = window();
    w.harness.state_mut().task = Some(Task::Other);
    asked(&w, &[wish(Client::RuneLite, "1")]);
    assert!(comes(&mut w, []));
    assert!(!comes(&mut w, []), "once is enough");
    w.tell([Event::Idle]);
    assert!(!w.sees("Your game starts when"));
}

#[test]
fn a_shortcut_that_fails_brings_the_window() {
    let mut w = window();
    let failed = || [Event::Error("No luck".into()), Event::Idle];
    // Who clicked in the window has it open.
    let start = || Start {
        client: Client::RuneLite,
        sub: "a".into(),
        character_id: "1".into(),
        world: Default::default(),
    };
    w.harness.state_mut().start(start());
    assert!(!comes(&mut w, failed()));
    for _ in 0..2 {
        ask(&mut w, &[wish(Client::RuneLite, "1")]);
        assert!(comes(&mut w, failed()));
    }
    ask(&mut w, &[wish(Client::RuneLite, "1")]);
    assert!(!comes(&mut w, [Event::Idle]));
    w.harness.state_mut().start(start());
    assert!(!comes(&mut w, failed()), "this one was clicked here");
    // It doesn't even get to the start.
    let commands = [(Client::RuneLite, "no command".into())];
    w.harness.state_mut().prefs.launch_commands = commands.into();
    asked(&w, &[wish(Client::RuneLite, "1")]);
    assert!(comes(&mut w, []) && w.sees("The launch command in Settings"));
    w.harness.state_mut().prefs.launch_commands.clear();
    w.harness.state_mut().start(start());
    assert!(!comes(&mut w, failed()));
}

#[test]
fn a_failed_game_isnt_hidden_by_the_next() {
    let mut w = window();
    w.harness.state_mut().prefs.minimise_on_launch = true;
    let both = [wish(Client::RuneLite, "1"), wish(Client::RuneLite, "2")];
    ask(&mut w, &both);
    w.tell([Event::Error("No luck".into()), Event::Idle]);
    let hides = |w: &mut Window| {
        w.events.send(running("2")).unwrap();
        w.harness.step();
        let output = &w.harness.output().viewport_output[&ViewportId::ROOT];
        let hide = ViewportCommand::Minimized(true);
        output.commands.contains(&hide)
    };
    assert!(!hides(&mut w) && w.sees("No luck"));
    w.tell([closed(1)]);
    w.harness.state_mut().message = None;
    assert!(hides(&mut w));
}

#[test]
fn nothing_else_replaces_an_error() {
    let mut w = window();
    w.tell([Event::Error("No luck".into()), running("1")]);
    asked(&w, &vec![wish(Client::RuneLite, "1"); 2]);
    assert!(comes(&mut w, []) && w.sees("No luck"));
    w.harness.state_mut().task = Some(Task::Other);
    asked(&w, &[wish(Client::RuneLite, "2")]);
    assert!(comes(&mut w, []) && w.sees("No luck"));
}

#[test]
fn a_worker_that_stops_during_a_start_brings_the_window() {
    let mut w = window();
    ask(&mut w, &[wish(Client::RuneLite, "1")]);
    w.events = std::sync::mpsc::channel().0;
    assert!(comes(&mut w, []) && w.sees("Something stopped working"));
}

/// It starts once, in the world that was asked for first.
#[test]
fn a_shortcut_for_what_starts_in_another_world_counts_too() {
    let mut w = window();
    w.harness.state_mut().start(Start {
        client: Client::RuneScape,
        sub: "a".into(),
        character_id: "1".into(),
        world: crate::clients::rs3::World::PluginTest,
    });
    ask(&mut w, &[wish(Client::RuneScape, "1")]);
    assert!(comes(&mut w, [Event::Error("No luck".into()), Event::Idle]));
    assert!(w.harness.state().outside.started.is_empty());
}

#[test]
fn what_cannot_start_brings_the_window() {
    let mut w = window();
    asked(&w, &[wish(Client::RuneLite, "99")]);
    assert!(comes(&mut w, []));
    w.tell([running("1")]);
    asked(&w, &vec![wish(Client::RuneLite, "1"); 2]);
    assert!(comes(&mut w, []));
}

#[test]
fn a_game_that_crashes_opens_the_window_from_the_tray() {
    let mut w = in_tray();
    w.tell([running("1")]);
    assert!(w.harness.state().in_tray);
    assert!(comes(&mut w, [ended(1, Ending::ByItself, None)]));
    assert!(!w.harness.state().in_tray && w.sees("RuneLite stopped by itself"));
}

#[test]
fn without_a_worker_a_shortcut_says_so() {
    let mut w = in_tray();
    w.harness.state_mut().worker_gone = true;
    asked(&w, &[wish(Client::RuneLite, "1")]);
    assert!(comes(&mut w, []) && w.sees("Something stopped working"));
    assert!(!comes(&mut w, []), "it isn’t tried again and again");
}

#[test]
fn without_a_list_of_accounts_no_shortcut_is_blamed() {
    let mut w = Window::new();
    w.tell([Event::Idle]);
    asked(&w, &[wish(Client::RuneLite, "1")]);
    assert!(comes(&mut w, []));
    assert!(w.sees("couldn’t read its accounts") && !w.sees("Remove it"));
    w.tell([Event::AccountsChanged(numbered()), Event::Idle]);
    assert!(started(&w).is_empty());
}

#[test]
fn without_an_icon_closing_closes() {
    let prefs = Preferences {
        close_to_tray: true,
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIZE, &prefs);
    w.tray.3.store(true, Ordering::SeqCst);
    assert!(
        !w.after(ViewportEvent::Close)
            .contains(&ViewportCommand::CancelClose)
    );
}

#[test]
fn the_menu_has_the_groups_and_who_can_play() {
    let prefs = Preferences {
        buttons: Some([Client::RuneLite, Client::Hdos].into()),
        groups: vec![Group {
            name: "Evening".into(),
            starts: [("b", "3"), ("a", "1"), ("c", "4"), ("a", "gone")]
                .map(|(sub, id)| Start {
                    client: Client::Hdos,
                    sub: sub.into(),
                    character_id: id.into(),
                    world: World::Live,
                })
                .into(),
        }],
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIZE, &prefs);
    w.tell([Event::AccountsChanged(numbered()), Event::Idle]);
    let character = |name: &str, id| Offer::Character {
        name: name.into(),
        wishes: vec![wish(Client::RuneLite, id), wish(Client::Hdos, id)],
    };
    // "Gone" is in the group, but not in the list.
    let group = Offer::Group {
        text: "Evening (2 characters)".into(),
        wishes: vec![wish(Client::Hdos, "1"), wish(Client::Hdos, "3")],
    };
    let all = [
        group,
        character("Stonecutter", "1"),
        character("Copperling", "2"),
        character("Lone Pine", "3"),
    ];
    assert_eq!(*w.tray.2.lock().unwrap(), all);
    // Who is hidden isn't in it either.
    w.harness.state_mut().prefs.toggle_character("a", "2");
    w.harness.state_mut().save_preferences();
    assert_eq!(w.tray.2.lock().unwrap().len(), 3);
}

#[test]
fn a_shortcut_is_made_in_the_settings() {
    let mut w = window();
    open_settings(&mut w, "Characters");
    assert!(!w.sees("Make a shortcut"));
    w.click("Shortcut for Copperling");
    assert!(w.sees("It doesn’t hold your login"));
    w.click("Make a shortcut: RuneLite as Copperling");
    let made = (
        "Copperling (RuneLite)".to_owned(),
        wish(Client::RuneLite, "2"),
    );
    w.until("Copperling (RuneLite) 2");
    assert_eq!(*w.made.lock().unwrap(), [made]);
    w.click("Close shortcut for Copperling");
    assert!(!w.sees("Make a shortcut"));
    w.click("Shortcut for Lone Pine");
    w.click("Make a shortcut: HDOS as Lone Pine");
    w.until("Couldn’t make the shortcut: no room");
    w.click("Close Launcher settings");
    open_settings(&mut w, "Characters");
    assert!(!w.sees("Make a shortcut"));
}

#[test]
#[ignore = "writes pictures"]
fn pictures_of_shortcuts() {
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
            let mut w = Window::remembering(web.clone(), web, size, &prefs);
            w.tell([Event::AccountsChanged(numbered()), Event::Idle]);
            open_settings(&mut w, "Characters");
            w.click("Shortcut for Stonecutter");
            w.click("Make a shortcut: RuneLite as Stonecutter");
            w.until("(RuneLite) 2");
            w.settle();
            let picture = w.harness.render().unwrap();
            let name = format!("shortcuts-{theme:?}-{}.png", size.y);
            picture.save(PathBuf::from(&folder).join(name)).unwrap();
        }
    }
}
