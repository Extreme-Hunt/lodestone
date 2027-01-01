//! Groups in Quick launch.

use super::running::Game as Running;
use super::*;
use crate::preferences::{Group, Start};

fn of(client: Client, sub: &str, character: &str) -> Start {
    Start {
        client,
        sub: sub.into(),
        character_id: format!("{sub}-{character}"),
    }
}

fn evening() -> Group {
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
        Command::LaunchRuneLite { character_id, .. } | Command::LaunchHdos { character_id, .. } => {
            Some(character_id)
        }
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
