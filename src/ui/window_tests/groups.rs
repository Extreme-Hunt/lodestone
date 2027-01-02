//! Groups in Quick launch.

use super::running::{Game as Running, click_twice};
use super::*;
use crate::preferences::{Group, Start};

fn of(client: Client, sub: &str, character: &str) -> Start {
    Start {
        client,
        sub: sub.into(),
        character_id: format!("{sub}-{character}"),
        world: World::Live,
    }
}

pub(super) fn evening() -> Group {
    Group {
        name: "Evening".into(),
        starts: vec![
            of(Client::RuneLite, "a", "Stonecutter"),
            of(Client::RuneLite, "a", "Copperling"),
            of(Client::Hdos, "b", "Lone Pine"),
        ],
    }
}

fn with(groups: Vec<Group>, accounts: Vec<AccountEntry>) -> Window {
    let prefs = Preferences {
        simple_view: true,
        groups,
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIMPLE_SIZE, &prefs);
    w.tell([Event::AccountsChanged(accounts), Event::Idle]);
    w
}

fn started(w: &Window) -> Vec<String> {
    let all = w.commands.try_iter().filter_map(|command| match command {
        Command::LaunchRuneLite { character_id, .. }
        | Command::LaunchHdos { character_id, .. }
        | Command::LaunchRs3 { character_id, .. } => Some(character_id),
        _ => None,
    });
    all.collect()
}

#[test]
fn a_group_starts_one_after_the_other() {
    let mut w = with(vec![evening()], accounts());
    assert!(w.sees("Stonecutter, Copperling and Lone Pine"));
    w.click("Evening: Start all 3");
    assert!(w.sees("Evening: Starting 1 of 3…") && w.sees("One after the other"));
    assert_eq!(started(&w), ["a-Stonecutter"]);
    // Nothing more comes of another click.
    w.click("Evening: Starting 1 of 3…");
    let games = [
        Running::new(1, "a", "Stonecutter", Client::RuneLite),
        Running::new(2, "a", "Copperling", Client::RuneLite),
        Running::new(3, "b", "Lone Pine", Client::Hdos),
    ];
    w.tell([games[0].started(), Event::Idle]);
    assert!(w.sees("Evening: Starting 2 of 3…"));
    // One that fails doesn't hold up the next.
    w.tell([Event::Error("No luck".into()), Event::Idle]);
    assert_eq!(started(&w), ["a-Copperling", "b-Lone Pine"]);
    w.tell([games[2].started(), Event::Idle]);
    assert!(w.sees("2 of 3 running"));
    w.click("Evening: Start 1 more");
    assert_eq!(started(&w), ["a-Copperling"]);
}

#[test]
fn a_group_stops_after_one_question() {
    let mut w = with(vec![evening()], accounts());
    let games = [
        Running::new(1, "a", "Stonecutter", Client::RuneLite),
        Running::new(2, "a", "Copperling", Client::RuneLite),
        Running::new(3, "b", "Lone Pine", Client::Hdos),
        Running::new(4, "b", "Lone Pine", Client::RuneScape),
    ];
    w.tell(games.iter().map(Running::started));
    assert!(w.sees("3 of 3 running"));
    w.click("Evening: Stop all 3");
    assert!(w.sees("Stop all 3 games?"));
    assert_eq!(w.harness.query_all_by_label("Keep playing").count(), 1);
    w.click("Keep playing");
    assert!(games.iter().all(|game| game.stops() == 0));
    w.click("Evening: Stop all 3");
    w.click("Stop all");
    // The other game of Lone Pine isn't in the group.
    assert_eq!(games.each_ref().map(Running::stops), [1, 1, 1, 0]);
    assert!(w.sees("Evening: Stopping…"));
}

#[test]
fn who_cant_start_is_skipped() {
    let mut all = accounts();
    all[1].needs_sign_in = true;
    let mut w = with(vec![evening()], all);
    assert!(w.sees("Ironman#5678 has to sign in again"));
    w.click("Evening: Start all 2");
    w.tell([Event::Idle, Event::Idle]);
    assert_eq!(started(&w), ["a-Stonecutter", "a-Copperling"]);
}

#[test]
fn a_group_is_made_changed_and_deleted() {
    let mut w = with(vec![], accounts());
    w.scroll_and_click("Make a group");
    w.click("Lone Pine (Ironman#5678)");
    w.click("Lone Pine: HDOS");
    w.click("Stonecutter (Main#1234)");
    w.click("Save, with 2 characters");
    let made = Group {
        name: "Group 1".into(),
        // As in the list, not as they were clicked.
        starts: vec![
            of(Client::RuneLite, "a", "Stonecutter"),
            of(Client::Hdos, "b", "Lone Pine"),
        ],
    };
    assert_eq!(w.preferences().groups, std::slice::from_ref(&made));
    assert!(w.sees("Group 1: Start all 2"));

    w.scroll_and_click("Change Group 1");
    w.click("Lone Pine (Ironman#5678)");
    w.click("Cancel");
    assert_eq!(w.preferences().groups, [made]);
    w.scroll_and_click("Change Group 1");
    w.click("Lone Pine (Ironman#5678)");
    w.click("Save, with 1 character");
    assert_eq!(w.preferences().groups[0].starts.len(), 1);

    w.scroll_and_click("Make another group");
    assert!(!w.sees("Delete group"));
    w.click("Save");
    assert!(w.sees("Who starts"), "a group without characters");
    w.click("Cancel");
    w.scroll_and_click("Change Group 1");
    w.click("Delete group");
    w.click("Keep it");
    w.click("Delete group");
    w.click("Delete");
    assert!(w.preferences().groups.is_empty());
}

#[test]
fn the_keyboard_stays_in_the_question() {
    let mut w = with(vec![evening()], accounts());
    w.click("Change Evening");
    w.harness.get_by_label("Delete group").focus();
    w.harness.run_steps(2);
    w.press(Key::Enter);
    assert!(w.harness.get_by_label("Keep it").is_focused());
    w.press(Key::Enter);
    assert!(w.harness.get_by_label("Delete group").is_focused());
}

#[test]
fn a_group_keeps_a_name() {
    for (typed, name) in [("", "Evening"), ("  Morning ", "Morning")] {
        let mut w = with(vec![evening()], accounts());
        w.click("Change Evening");
        w.harness.get_by_role(Role::TextInput).click();
        w.harness.run_steps(2);
        w.harness
            .key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        w.harness.key_press(Key::Backspace);
        w.harness.run_steps(2);
        if !typed.is_empty() {
            w.harness.event(egui::Event::Text(typed.into()));
        }
        w.harness.run_steps(2);
        w.click("Save, with 3 characters");
        assert_eq!(w.preferences().groups[0].name, name);
    }
}

#[test]
fn who_leaves_also_leaves_the_group() {
    let second = Group {
        name: "Alone".into(),
        starts: vec![of(Client::Hdos, "b", "Lone Pine")],
    };
    let mut w = with(vec![evening(), second], accounts());
    let mut all = accounts();
    all.retain(|account| account.sub != "b");
    w.tell([Event::AccountsChanged(all)]);
    let groups = w.preferences().groups;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].starts, evening().starts[..2]);
}

/// Alone in front of the group whose window is open.
fn with_open_window() -> Window {
    let alone = Group {
        name: "Alone".into(),
        starts: vec![of(Client::Hdos, "b", "Lone Pine")],
    };
    let third = Group {
        name: "Third".into(),
        starts: vec![of(Client::RuneScape, "a", "Copperling")],
    };
    let mut w = with(vec![alone, evening(), third], accounts());
    w.click("Change Evening");
    let mut fewer = accounts();
    fewer.retain(|account| account.sub != "b");
    w.tell([Event::AccountsChanged(fewer)]);
    w
}

#[test]
fn an_account_can_leave_while_a_group_is_open() {
    let names = |w: &Window| -> Vec<_> {
        let groups = w.preferences().groups.into_iter();
        groups.map(|g| (g.name, g.starts.len())).collect()
    };
    let mut w = with_open_window();
    w.click("Save, with 2 characters");
    assert_eq!(names(&w), [("Evening".into(), 2), ("Third".into(), 1)]);
    let mut w = with_open_window();
    w.click("Delete group");
    w.click("Delete");
    assert_eq!(names(&w), [("Third".into(), 1)]);

    // And when its own group is gone with it.
    let mut w = with(vec![evening()], accounts());
    w.click("Change Evening");
    w.tell([Event::AccountsChanged(vec![])]);
    assert!(names(&w).is_empty());
    w.click("Cancel");
    assert!(names(&w).is_empty());
}

/// Accounts with many characters, so that there is a button at every height.
#[test]
fn a_double_click_on_save_starts_nothing() {
    let mut all = accounts();
    let more = (0..12).map(|n| Character {
        account_id: format!("a-{n}"),
        display_name: format!("Copperling {n}"),
    });
    all[0].characters.extend(more);
    let mut above_buttons = 0;
    for height in [560.0, 656.0, 700.0, 740.0, 780.0] {
        let prefs = Preferences {
            simple_view: true,
            groups: vec![evening()],
            ..Default::default()
        };
        let web = FakeWeb::default();
        let mut w = Window::remembering(web.clone(), web, vec2(720.0, height), &prefs);
        w.tell([Event::AccountsChanged(all.clone()), Event::Idle]);
        let buttons: Vec<_> = w.harness.query_all_by_label_contains("Play ").collect();
        let buttons: Vec<_> = buttons.iter().map(|button| button.rect()).collect();
        w.click("Change Evening");
        let save = w.harness.get_by_label("Save, with 3 characters");
        let at = save.rect().center();
        above_buttons += usize::from(buttons.iter().any(|button| button.contains(at)));
        click_twice(&mut w, at, 0.2);
        assert!(!w.sees("Save, with"));
        assert!(started(&w).is_empty(), "{height}");
    }
    assert!(above_buttons > 0, "nothing was behind the window");
}

#[test]
fn a_double_click_changes_nothing_in_the_window_that_opens() {
    let another = Group {
        name: "Morning".into(),
        ..evening()
    };
    for (button, clue) in [
        ("Change Morning", "Save, with 3 characters"),
        ("Change Third", "Save, with 3 characters"),
        ("Make another group", "Save"),
    ] {
        for size in [SIMPLE_SIZE, vec2(1180.0, 900.0)] {
            let third = Group {
                name: "Third".into(),
                ..evening()
            };
            let prefs = Preferences {
                simple_view: true,
                groups: vec![evening(), another.clone(), third],
                ..Default::default()
            };
            let web = FakeWeb::default();
            let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
            w.harness.get_by_label(button).scroll_to_me();
            w.harness.run_steps(4);
            let at = w.harness.get_by_label(button).rect().center();
            click_twice(&mut w, at, 0.2);
            assert!(w.harness.query_by_label(clue).is_some(), "{button} {size}");
        }
    }
}

#[test]
fn a_double_click_on_keep_it_keeps_the_window() {
    let mut w = with(vec![evening()], accounts());
    w.click("Change Evening");
    w.click("Delete group");
    let at = w.harness.get_by_label("Keep it").rect().center();
    click_twice(&mut w, at, 0.2);
    assert!(w.sees("Save, with 3 characters"));
}

#[test]
fn what_went_wrong_with_one_stays_readable() {
    let commands = [(Client::RuneLite, "a program without the game".to_owned())];
    let prefs = Preferences {
        simple_view: true,
        groups: vec![evening()],
        launch_commands: commands.into(),
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIMPLE_SIZE, &prefs).with_accounts();
    w.click("Evening: Start all 3");
    assert_eq!(started(&w), ["b-Lone Pine"]);
    assert!(w.sees("The launch command in Settings can’t be used"));
}

#[test]
fn only_who_is_there_counts() {
    let mut group = evening();
    group.starts.push(of(Client::RuneLite, "a", "Gone"));
    let mut w = with(vec![group], accounts());
    w.tell([Running::new(1, "a", "Stonecutter", Client::RuneLite).started()]);
    assert!(w.sees("1 of 3 running"));
}

#[test]
fn a_group_that_left_while_open_becomes_a_new_one() {
    let alone = Group {
        name: "Alone".into(),
        starts: vec![of(Client::Hdos, "b", "Lone Pine")],
    };
    let mut w = with(vec![alone, evening()], accounts());
    w.click("Change Alone");
    let mut fewer = accounts();
    fewer.retain(|account| account.sub != "b");
    w.tell([Event::AccountsChanged(fewer)]);
    w.click("Copperling (Main#1234)");
    w.click("Save, with 1 character");
    let groups = w.preferences().groups.into_iter();
    let groups: Vec<_> = groups.map(|g| (g.name, g.starts.len())).collect();
    assert_eq!(groups, [("Evening".into(), 2), ("Alone".into(), 1)]);
}

#[test]
fn who_plays_twice_stops_twice() {
    let mut w = with(vec![evening()], accounts());
    let games = [1, 2].map(|id| Running::new(id, "b", "Lone Pine", Client::Hdos));
    w.tell(games.iter().map(Running::started));
    assert!(w.sees("1 of 3 running"));
    w.click("Evening: Start 2 more");
    w.tell([
        Running::new(3, "a", "Stonecutter", Client::RuneLite).started(),
        Event::Idle,
        Running::new(4, "a", "Copperling", Client::RuneLite).started(),
        Event::Idle,
    ]);
    w.click("Evening: Stop all 3");
    w.click("Stop all");
    assert_eq!(games.each_ref().map(Running::stops), [1, 1]);
}

#[test]
fn the_keyboard_finds_its_way_back_from_the_window() {
    let mut w = with(vec![], accounts());
    let use_key = |w: &mut Window, name: &str| {
        w.harness.get_by_label(name).focus();
        w.harness.run_steps(2);
        w.press(Key::Enter);
    };
    use_key(&mut w, "Make a group");
    use_key(&mut w, "Stonecutter (Main#1234)");
    use_key(&mut w, "Save, with 1 character");
    let is_focused = |w: &Window, name| w.harness.get_by_label(name).is_focused();
    assert!(is_focused(&w, "Make another group"));
    use_key(&mut w, "Change Group 1");
    use_key(&mut w, "Save, with 1 character");
    assert!(is_focused(&w, "Change Group 1"));
    use_key(&mut w, "Change Group 1");
    use_key(&mut w, "Delete group");
    use_key(&mut w, "Delete");
    assert!(is_focused(&w, "Make a group"));
}

#[test]
fn the_keyboard_finds_its_way_back_when_an_account_leaves() {
    let alone = Group {
        name: "Alone".into(),
        starts: vec![of(Client::Hdos, "b", "Lone Pine")],
    };
    let mut w = with(vec![alone, evening()], accounts());
    w.harness.get_by_label("Change Evening").focus();
    w.harness.run_steps(2);
    w.press(Key::Enter);
    let mut fewer = accounts();
    fewer.retain(|account| account.sub != "b");
    w.tell([Event::AccountsChanged(fewer.clone())]);
    w.press(Key::Escape);
    let is_focused = |w: &Window, name| w.harness.get_by_label(name).is_focused();
    assert!(is_focused(&w, "Make another group"));

    // Not much later, when that button comes back.
    fewer.truncate(1);
    fewer[0].characters.truncate(1);
    w.tell([Event::AccountsChanged(fewer.clone())]);
    w.harness.get_by_label("Change Evening").focus();
    w.harness.run_steps(2);
    w.press(Key::Enter);
    for name in ["Delete group", "Delete"] {
        w.harness.get_by_label(name).focus();
        w.harness.run_steps(2);
        w.press(Key::Enter);
    }
    w.tell([Event::AccountsChanged(accounts())]);
    assert!(!is_focused(&w, "Make a group"));
}

#[test]
fn who_isnt_there_is_said_and_kept() {
    let mut group = evening();
    group.starts.push(of(Client::RuneLite, "a", "Gone"));
    let mut w = with(vec![group.clone()], accounts());
    w.click("Evening: Start all 3");
    w.tell([Event::Idle, Event::Idle, Event::Idle]);
    w.scroll_and_click("Change Evening");
    assert!(w.sees("A character that isn’t in your list now"));
    w.click("Save, with 4 characters");
    assert_eq!(w.preferences().groups[0].starts.len(), 4);
    group.starts.drain(..3);
    let w = with(vec![group], accounts());
    assert!(w.sees("Nobody in it can start here"));
}

#[test]
fn a_group_follows_the_order_of_the_list() {
    let prefs = Preferences {
        simple_view: true,
        groups: vec![evening()],
        account_order: vec!["b".into(), "a".into()],
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIMPLE_SIZE, &prefs).with_accounts();
    assert!(w.sees("Lone Pine, Stonecutter and Copperling"));
    w.click("Evening: Start all 3");
    assert_eq!(started(&w), ["b-Lone Pine"]);
}

#[test]
#[ignore = "writes pictures"]
fn pictures_of_groups() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for size in [SIMPLE_SIZE, vec2(720.0, 560.0)] {
            let prefs = Preferences {
                theme,
                simple_view: true,
                groups: vec![evening()],
                ..Default::default()
            };
            let web = FakeWeb::default();
            let mut w = Window::remembering(web.clone(), web, size, &prefs);
            w.tell([Event::AccountsChanged(accounts()), Event::Idle]);
            let shoot = |w: &mut Window, name: &str| {
                w.settle();
                let picture = w.harness.render().unwrap();
                let name = format!("groups-{theme:?}-{}-{name}.png", size.y);
                picture.save(PathBuf::from(&folder).join(name)).unwrap();
            };
            shoot(&mut w, "idle");
            w.click("Change Evening");
            shoot(&mut w, "window");
            w.click("Delete group");
            shoot(&mut w, "delete");
            w.click("Keep it");
            w.click("Cancel");
            w.click("Evening: Start all 3");
            shoot(&mut w, "starting");
        }
    }
}
