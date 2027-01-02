//! Stopping games, and what happened to them.

use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::clients::launch::LaunchIdentity;
use crate::secret::Secret;

/// A game that counts how often it is stopped.
pub(super) struct Game {
    id: u64,
    of: (&'static str, &'static str),
    client: Client,
    stopped: Arc<AtomicUsize>,
    log: Option<String>,
}

impl Game {
    pub(super) fn new(id: u64, sub: &'static str, character: &'static str, client: Client) -> Self {
        Self {
            id,
            of: (sub, character),
            client,
            stopped: Arc::default(),
            log: None,
        }
    }

    pub(super) fn started(&self) -> Event {
        let (sub, character) = self.of;
        let stopped = self.stopped.clone();
        Event::GameStarted {
            id: self.id,
            character_id: format!("{sub}-{character}"),
            character: character.into(),
            client: self.client.name(),
            front: None,
            stop: Stop::new(move || {
                stopped.fetch_add(1, Ordering::Relaxed);
            }),
            log: self.log.clone(),
        }
    }

    pub(super) fn stops(&self) -> usize {
        self.stopped.load(Ordering::Relaxed)
    }
}

fn three() -> [Game; 3] {
    [
        Game::new(1, "a", "Stonecutter", Client::RuneLite),
        Game::new(2, "a", "Copperling", Client::RuneScape),
        Game::new(3, "b", "Lone Pine", Client::Hdos),
    ]
}

/// Adds a start with this log, and how it ended.
pub(super) fn logged(
    w: &Window,
    game: &mut Game,
    said: &str,
    ended: Option<(Ending, Option<Cause>)>,
) {
    let logs = Logs::new(w.dir.path().join("logs"), w.dir.path());
    let (sub, character) = game.of;
    let who = LaunchIdentity {
        session_id: Secret::new("session"),
        character_id: format!("{sub}-{character}"),
        display_name: character.into(),
    };
    let log = logs.begin(game.client, &who, character).unwrap();
    std::fs::write(logs.dir().join(log.file()), said).unwrap();
    game.log = Some(log.file().to_owned());
    if let Some((ending, cause)) = ended {
        log.finish(|_| End {
            seconds: 750,
            ending,
            cause,
        });
    }
}

#[test]
fn a_game_only_stops_after_a_question() {
    let mut w = Window::new().with_accounts();
    let games = three();
    w.tell(games.iter().map(Game::started));
    assert!(w.sees("Running now: 3"));
    w.click("Stop RuneLite as Stonecutter");
    assert!(w.sees("Stop RuneLite? Stonecutter stops playing at once."));
    w.click("Keep playing");
    assert!(!w.sees("Keep playing") && games[0].stops() == 0);

    w.click("Stop RuneLite as Stonecutter");
    w.click("Stop game");
    assert_eq!(games.each_ref().map(Game::stops), [1, 0, 0]);
    w.click("Stop all games");
    assert!(w.sees("Stop both games?"));
    w.click("Keep playing");
    // It takes a moment, and can't be stopped twice.
    assert!(!w.sees("Stop RuneLite") && w.sees("Stonecutter, RuneLite"));
    w.tell([ended(1, Ending::Stopped, None)]);
    assert!(!w.sees("Stonecutter, RuneLite") && !w.sees("by itself"));
}

#[test]
fn all_games_can_be_stopped_at_once() {
    let mut w = Window::new().with_accounts();
    let games = three();
    w.tell([games[0].started()]);
    assert!(!w.sees("Stop all"));
    w.tell([games[1].started(), games[2].started()]);
    w.click("Stop all games");
    assert!(w.sees("Stop all 3 games?"));
    // One that closes meanwhile is no longer asked about.
    w.tell([closed(2)]);
    assert!(w.sees("Stop both games?"));
    w.click("Stop both");
    assert_eq!(games.each_ref().map(Game::stops), [1, 0, 1]);
}

/// Clicks twice at the same place, with this many seconds between them.
pub(super) fn click_twice(w: &mut Window, at: egui::Pos2, gap: f64) {
    for _ in 0..2 {
        for (pressed, after) in [(true, 0.05), (false, gap - 0.05)] {
            w.harness.hover_at(at);
            w.harness.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            pass(w, after);
        }
    }
}

/// Windows and macOS count clicks as two up to half a second.
const GAPS: [f64; 3] = [0.1, 0.3, 0.5];

/// An answer appears where the cross was.
#[test]
fn two_quick_clicks_only_ask() {
    for name in ["Stop RuneScape as Copperling", "Stop all games"] {
        for gap in GAPS {
            let mut w = Window::new().with_accounts();
            let games = three();
            w.tell(games.iter().map(Game::started));
            let at = w.harness.get_by_label(name).rect().center();
            click_twice(&mut w, at, gap);
            assert!(games.iter().all(|game| game.stops() == 0), "{name}, {gap}");
            assert!(w.sees("Keep playing"), "{name}, {gap}");
        }
    }
}

/// The buttons that start a game come back where the answers were.
#[test]
fn an_answer_that_is_clicked_twice_starts_no_game() {
    for (name, stops) in [("Stop game", 1), ("Keep playing", 0)] {
        for gap in GAPS {
            let mut w = simple(FakeWeb::default());
            let [game, ..] = three();
            w.tell([game.started()]);
            w.click("Stop Stonecutter");
            let at = w.harness.get_by_label(name).rect().center();
            click_twice(&mut w, at, gap);
            assert!(w.commands.try_recv().is_err(), "{name}, {gap}");
            assert!(!w.sees("Keep playing"), "{name}, {gap}");
            assert_eq!(game.stops(), stops, "{name}, {gap}");
            // A click of its own does.
            pass(&mut w, 1.0);
            click_twice(&mut w, at, 0.1);
            assert!(w.commands.try_recv().is_ok(), "{name}, {gap}");
        }
    }
}

/// On Home, a row comes back there.
#[test]
fn an_answer_that_is_clicked_twice_shows_no_game() {
    for name in ["Stop game", "Keep playing"] {
        let mut w = Window::new().with_accounts();
        let shown = Arc::new(AtomicUsize::new(0));
        w.tell(three().iter().map(Game::started));
        for game in &mut w.harness.state_mut().running {
            let shown = shown.clone();
            game.front = Some(Front::new(move || {
                shown.fetch_add(1, Ordering::Relaxed);
                true
            }));
        }
        w.harness.run_steps(2);
        w.click("Stop RuneLite as Stonecutter");
        let at = w.harness.get_by_label(name).rect().center();
        click_twice(&mut w, at, 0.2);
        assert_eq!(shown.load(Ordering::Relaxed), 0, "{name}");
    }
}

#[test]
fn a_click_on_an_answer_that_just_went_away_starts_nothing() {
    let mut w = simple(FakeWeb::default());
    w.tell([three()[0].started()]);
    w.click("Stop Stonecutter");
    let at = w.harness.get_by_label("Keep playing").rect().center();
    w.harness.hover_at(at);
    pass(&mut w, 0.1);
    w.events.send(closed(1)).unwrap();
    pass(&mut w, 0.1);
    assert!(!w.sees("Keep playing"));
    click_twice(&mut w, at, 0.1);
    assert!(w.commands.try_recv().is_err());
}

#[test]
fn quick_launch_names_what_stop_would_stop() {
    let mut w = simple(FakeWeb::default());
    let mut games = three();
    games[1].of = ("a", "Stonecutter");
    w.tell([games[0].started()]);
    w.click("Stop Stonecutter");
    w.click("Stop game");
    w.tell([games[1].started()]);
    assert!(w.sees("Stonecutter, RuneScape running"));
    let again = Game::new(4, "a", "Stonecutter", Client::RuneScape);
    w.tell([again.started()]);
    assert!(w.sees("Stonecutter, 2 games running"));
    // A click brings up both.
    let shown = Arc::new(AtomicUsize::new(0));
    for game in &mut w.harness.state_mut().running {
        let shown = shown.clone();
        game.front = Some(Front::new(move || {
            shown.fetch_add(1, Ordering::Relaxed);
            true
        }));
    }
    w.harness.run_steps(2);
    w.click("Show the games of Stonecutter");
    assert_eq!(shown.load(Ordering::Relaxed), 2);
}

/// Only RuneLite asks whether it must close.
#[test]
fn only_runelite_comes_to_the_front_when_it_stops() {
    let mut w = Window::new().with_accounts();
    let shown = Arc::new(Mutex::new(vec![]));
    w.tell(three().iter().map(Game::started));
    for game in &mut w.harness.state_mut().running {
        let (shown, client) = (shown.clone(), game.client);
        game.front = Some(Front::new(move || {
            shown.lock().unwrap().push(client);
            true
        }));
    }
    w.harness.run_steps(2);
    w.click("Stop all games");
    w.click("Stop all");
    pass(&mut w, 2.0);
    assert_eq!(*shown.lock().unwrap(), ["RuneLite"]);
    assert!(w.sees("If RuneLite asks whether to close"));
}

#[test]
fn a_game_that_asks_something_first_comes_to_the_front() {
    let mut w = Window::new().with_accounts();
    let shown = Arc::new(AtomicUsize::new(0));
    let Event::GameStarted { mut front, .. } = three()[0].started() else {
        unreachable!();
    };
    assert!(front.is_none());
    let count = shown.clone();
    front = Some(Front::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
        true
    }));
    w.tell([three()[0].started()]);
    w.harness.state_mut().running[0].front = front;
    w.harness.run_steps(2);
    w.click("Stop RuneLite as Stonecutter");
    w.click("Stop game");
    assert_eq!(shown.load(Ordering::Relaxed), 0);
    pass(&mut w, 2.0);
    assert_eq!(shown.load(Ordering::Relaxed), 1);
    assert!(w.sees("If RuneLite asks whether to close, choose OK."));
}

#[test]
fn a_question_does_not_go_along_to_the_other_view() {
    let mut w = Window::new().with_accounts();
    w.tell(three().iter().map(Game::started));
    w.click("Stop all games");
    w.click("Quick launch");
    assert!(!w.sees("Stop all") && !w.sees("Keep playing"));
}

#[test]
fn a_game_that_starts_is_in_the_list_at_once() {
    let mut w = Window::new().with_accounts();
    let [mut first, mut again, _] = three();
    logged(&w, &mut first, "one\n", Some((Ending::ByItself, None)));
    w.tell([first.started(), ended(1, Ending::ByItself, None)]);
    w.click("See what happened");
    w.settle();
    w.click("Play again");
    again.of = first.of;
    again.client = first.client;
    logged(&w, &mut again, "two\n", None);
    w.harness.state_mut().history.is_old = true;
    w.settle();
    assert!(w.sees("Stonecutter, RuneLite. Starting"));
    w.tell([again.started(), Event::Idle]);
    w.settle();
    assert!(w.sees("RuneLite is running") && w.sees("two"));
    assert!(w.sees("can have it until the game ends"));
    w.tell([closed(2)]);
    w.settle();
    assert!(w.sees("isn’t in it"));
}

#[test]
fn a_log_scrolls_with_the_keyboard() {
    let mut w = Window::new().with_accounts();
    let [mut game, ..] = three();
    let said: String = (1..=300).map(|n| format!("line {n}.\n")).collect();
    logged(&w, &mut game, &said, Some((Ending::ByItself, None)));
    w.tell([game.started(), ended(1, Ending::ByItself, None)]);
    w.click("See what happened");
    w.settle();
    assert!(w.sees("line 300.") && !w.sees("line 1."));
    w.harness.get_by_label_contains("Log. Scroll").focus();
    w.harness.run_steps(2);
    w.press(Key::ArrowUp);
    w.press(Key::ArrowUp);
    assert!(!w.sees("line 300."));
    w.press(Key::Home);
    assert!(w.sees("line 1."));
    w.press(Key::PageDown);
    assert!(!w.sees("line 1."));
    w.press(Key::End);
    assert!(w.sees("line 300."));
}

#[test]
fn a_log_keeps_the_keyboard_when_another_game_closes() {
    let mut w = Window::new().with_accounts();
    let [mut game, other, _] = three();
    let said: String = (1..=300).map(|n| format!("line {n}.\n")).collect();
    logged(&w, &mut game, &said, Some((Ending::ByItself, None)));
    w.tell([
        game.started(),
        other.started(),
        ended(1, Ending::ByItself, None),
    ]);
    w.click("See what happened");
    w.settle();
    w.harness.get_by_label_contains("Log. Scroll").focus();
    w.harness.run_steps(2);
    w.press(Key::Home);
    assert!(w.sees("line 1."));
    w.tell([closed(2)]);
    w.settle();
    assert!(w.sees("line 1."));
    w.press(Key::End);
    assert!(w.sees("line 300."));
}

#[test]
fn a_question_about_a_game_that_closes_goes_away() {
    let mut w = Window::new().with_accounts();
    w.tell([three()[0].started()]);
    w.click("Stop RuneLite as Stonecutter");
    w.tell([closed(1)]);
    assert!(!w.sees("Keep playing") && !w.sees("Running now"));
}

#[test]
fn stopping_works_with_the_keyboard() {
    let mut w = Window::new().with_accounts();
    let games = three();
    w.tell(games.iter().map(Game::started));
    for name in ["Stop RuneLite as Stonecutter", "Stop all games"] {
        w.harness.get_by_label(name).focus();
        w.press(Key::Enter);
        let keep = w.harness.get_by_label("Keep playing");
        assert!(keep.accesskit_node().is_focused(), "{name}");
        w.press(Key::Enter);
        w.harness.run_steps(3);
        let back = w.harness.get_by_label(name);
        assert!(back.accesskit_node().is_focused(), "{name}");
    }
    assert!(games.iter().all(|game| game.stops() == 0));
    w.harness
        .get_by_label("Stop RuneLite as Stonecutter")
        .focus();
    w.press(Key::Enter);
    w.harness.get_by_label("Stop game").focus();
    w.press(Key::Enter);
    w.harness.run_steps(3);
    let now = w.harness.get_by_label("Stopping RuneLite as Stonecutter");
    assert!(now.accesskit_node().is_focused() && games[0].stops() == 1);
}

#[test]
fn a_log_that_is_gone_is_not_that_of_another_game() {
    let mut w = Window::new().with_accounts();
    let [mut gone, mut other, _] = three();
    logged(&w, &mut other, "of another\n", Some((Ending::Normal, None)));
    gone.log = Some("RuneLite 1-1.log".into());
    w.tell([gone.started(), ended(1, Ending::ByItself, None)]);
    w.click("See what happened");
    w.settle();
    assert!(w.sees("no longer there") && !w.sees("of another"));
}

#[test]
fn many_games_scroll_and_leave_the_rest_in_place() {
    let mut w = Window::new().with_accounts();
    let play = |w: &Window| w.harness.get_by_label("Play").rect();
    let before = play(&w);
    w.tell((1..=20).map(game_started));
    assert_eq!(play(&w), before);
    let heading = w.harness.get_by_label("Running now: 20").rect();
    let screen = w.harness.ctx.content_rect();
    assert!(screen.contains_rect(heading));
    w.harness
        .hover_at(heading.center_bottom() + vec2(0.0, 40.0));
    w.harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -2000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    w.harness.run_steps(30);
    assert_eq!(play(&w), before);
    assert_eq!(w.harness.get_by_label("Running now: 20").rect(), heading);
    let rows = w.harness.query_all_by_label("Stop RuneLite as Lone Pine");
    let last = rows.map(|row| row.rect().bottom()).fold(0.0, f32::max);
    assert!(last <= screen.bottom(), "{last}");
}

#[test]
fn quick_launch_stops_the_games_of_a_character() {
    let mut w = simple(FakeWeb::default());
    let mut games = three();
    games[1].of = ("a", "Stonecutter");
    w.tell(games.iter().map(Game::started));
    w.click("Stop Stonecutter");
    let question = "Stop RuneLite and RuneScape?, Stonecutter stops playing at once.";
    assert!(w.sees(question));
    w.click("Keep playing");
    w.click("Stop Stonecutter");
    w.click("Stop both");
    assert_eq!(games.each_ref().map(Game::stops), [1, 1, 0]);
    assert!(w.sees("Stopping RuneLite, RuneScape…") && !w.sees("Stop Stonecutter"));
}

#[test]
fn nothing_about_running_games_is_cut_off() {
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for (size, simple_view) in [
            (SIZE, false),
            (vec2(720.0, 560.0), false),
            (vec2(650.0, 656.0), true),
        ] {
            let prefs = Preferences {
                theme,
                simple_view,
                buttons: Some(Client::ALL.into()),
                ..Default::default()
            };
            let web = FakeWeb::default();
            let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
            let check = |w: &Window, when: &str| {
                let cut = cut_off(w);
                assert!(cut.is_empty(), "{theme:?}, {size}, {when}: {cut:?}");
            };
            w.tell(three().iter().map(Game::started));
            check(&w, "running");
            let (one, name) = match simple_view {
                true => ("Stop Stonecutter", "Stonecutter"),
                false => ("Stop RuneLite as Stonecutter", "RuneLite"),
            };
            w.scroll_and_click(one);
            w.settle();
            check(&w, name);
            if !simple_view {
                let left = |name: &str| w.harness.get_by_label(name).rect().left();
                assert!(left("Keep playing") > left("Running now: 3"), "{size}");
                let next = w.harness.get_by_label("Stop RuneScape as Copperling");
                let answer = w.harness.get_by_label("Stop game").rect();
                assert!(next.rect().top() > answer.bottom(), "{size}");
                assert!(answer.bottom() < size.y, "{size}: {answer}");
            }
            w.click("Stop game");
            check(&w, "stopping");
            if !simple_view {
                w.scroll_and_click("Stop all games");
                w.settle();
                check(&w, "all");
                let left = |name: &str| w.harness.get_by_label(name).rect().left();
                let edge = left("Keep playing") - left("Running now: 3");
                assert!(edge >= 6.0, "{theme:?}, {size}: {edge}");
                w.click("Keep playing");
            }
            w.tell([2, 3].map(|id| ended(id, Ending::ByItself, Some(Cause::NoGraphicsCard))));
            check(&w, "two stopped by themselves");
        }
    }
}

/// A character that plays all over, with names as wide as they come.
#[test]
fn many_games_of_one_character_are_not_cut_off() {
    use Client::{Hdos, OldSchool, RuneLite, RuneScape};
    let sets: [&[Client]; 5] = [
        &[RuneLite, RuneScape],
        &[RuneLite, RuneLite],
        &[RuneScape, OldSchool],
        &[RuneLite, Hdos, RuneScape],
        &[RuneLite, Hdos, OldSchool, RuneScape],
    ];
    let name = "Mommy Hammer";
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for (size, simple_view) in [
            (SIZE, false),
            (vec2(720.0, 560.0), false),
            (vec2(650.0, 656.0), true),
            (vec2(720.0, 656.0), true),
        ] {
            let prefs = Preferences {
                theme,
                simple_view,
                buttons: Some(Client::ALL.into()),
                ..Default::default()
            };
            let web = FakeWeb::default();
            let mut w = Window::remembering(web.clone(), web, size, &prefs);
            let mut account = accounts().remove(0);
            account.nickname = "Lord Maximus#12345".into();
            account.characters[0].display_name = name.into();
            account.characters[0].account_id = format!("a-{name}");
            w.tell([Event::AccountsChanged(vec![account]), Event::Idle]);
            for set in sets {
                let games = (1..).zip(set);
                let games: Vec<_> = games.map(|(n, c)| Game::new(n, "a", name, *c)).collect();
                w.tell(games.iter().map(Game::started));
                let check = |w: &Window, when: &str| {
                    let cut = cut_off(w);
                    assert!(
                        cut.is_empty(),
                        "{theme:?}, {size}, {set:?}, {when}: {cut:?}"
                    );
                };
                check(&w, "running");
                let stop = match simple_view {
                    true => "Stop Mommy Hammer",
                    false => "Stop all games",
                };
                w.scroll_and_click(stop);
                check(&w, "asked");
                w.click(match set.len() {
                    2 => "Stop both",
                    _ => "Stop all",
                });
                check(&w, "stopping");
                w.tell(games.iter().map(|game| closed(game.id)));
            }
        }
    }
}

/// The letters of Old School have one size.
#[test]
fn a_name_that_does_not_fit_shows_when_you_point_at_it() {
    let prefs = Preferences {
        theme: Theme::OldSchool,
        ..Default::default()
    };
    let web = FakeWeb::default();
    let size = vec2(720.0, 560.0);
    let mut w = Window::remembering(web.clone(), web, size, &prefs);
    let long = "Woodcutmommy#12345";
    let mut account = accounts().remove(0);
    account.nickname = long.into();
    w.tell([Event::AccountsChanged(vec![account]), Event::Idle]);
    assert!(cut_off(&w).iter().any(|text| text == long));
    let field = w.harness.get_by_label_contains("Character: Stonecutter");
    let at = field.rect().center();
    w.harness.hover_at(at);
    pass(&mut w, 2.0);
    assert!(
        w.harness
            .query_by_label(&format!("Stonecutter, {long}"))
            .is_some()
    );
}

#[test]
fn the_list_of_what_happened_is_not_cut_off() {
    const HOUR: u64 = 60 * 60;
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for ago in [59 * 60, 23 * HOUR, 40 * 24 * HOUR] {
            let prefs = Preferences {
                theme,
                ..Default::default()
            };
            let web = FakeWeb::default();
            let size = vec2(720.0, 560.0);
            let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
            for ending in [Ending::ByItself, Ending::Stopped, Ending::Normal] {
                let [mut game, ..] = three();
                logged(&w, &mut game, "on\n", Some((ending, None)));
            }
            let list = w.dir.path().join("logs/starts.json");
            let text = std::fs::read(&list).unwrap();
            let mut starts: Vec<serde_json::Value> = serde_json::from_slice(&text).unwrap();
            for start in &mut starts {
                start["at"] = (start["at"].as_u64().unwrap() - ago - 750).into();
            }
            std::fs::write(&list, serde_json::to_vec(&starts).unwrap()).unwrap();
            open_settings(&mut w, "Old School");
            w.scroll_and_click("Show logs");
            w.settle();
            assert!(w.sees("Stopped by itself, "));
            let cut = cut_off(&w);
            assert!(cut.is_empty(), "{theme:?}, {ago}: {cut:?}");
        }
    }
}

#[test]
fn a_game_that_stops_by_itself_says_why_and_plays_again() {
    let mut w = Window::new().with_accounts();
    let [game, ..] = three();
    w.tell([game.started()]);
    w.tell([ended(1, Ending::ByItself, Some(Cause::OutOfMemory))]);
    let text = "Stonecutter, 12 minutes after the start. It ran out of memory.";
    assert!(w.sees("RuneLite stopped by itself") && w.sees(text));
    w.click("Play again");
    assert_eq!(w.commands.try_recv(), Ok(start("a", "Stonecutter")));
    assert!(!w.sees("RuneLite stopped by itself"));
    w.tell([Event::Idle]);

    // Of more than one it tells how many.
    let others = three();
    w.tell([others[1].started(), others[2].started()]);
    w.tell([2, 3].map(|id| ended(id, Ending::ByItself, None)));
    assert!(w.sees("2 games stopped by themselves. Copperling, Lone Pine"));
    assert!(!w.sees("Play again") && !w.sees("See what happened"));
    w.click("Close message");
    assert!(!w.sees("stopped by themselves"));
}

#[test]
fn what_happened_shows_the_log_of_the_game() {
    let mut w = Window::new().with_accounts();
    let [mut older, mut newer, _] = three();
    let said = "INFO started\nWARN slow\nERROR too full\n\tat Pathing\n";
    logged(
        &w,
        &mut older,
        said,
        Some((Ending::ByItself, Some(Cause::OutOfMemory))),
    );
    logged(&w, &mut newer, "", Some((Ending::Stopped, None)));
    w.tell([older.started()]);
    w.tell([ended(1, Ending::ByItself, Some(Cause::OutOfMemory))]);
    w.click("See what happened");
    w.settle();
    assert!(w.sees("RuneLite ran out of memory"));
    assert!(w.sees("INFO started") && w.sees("at Pathing"));
    w.click("Lines of the log: Only problems");
    assert!(!w.sees("INFO started") && w.sees("WARN slow") && w.sees("at Pathing"));
    w.click("Copy log");
    assert!(w.sees("Copied"));
    w.click("Open the folder with logs");
    let logs = w.dir.path().join("logs").to_string_lossy().into_owned();
    assert_eq!(w.opened(1), [logs]);
    w.click("Give RuneLite more memory");
    assert_eq!(w.commands.try_recv(), Ok(Command::ConfigureRuneLite));
    w.tell([Event::Idle]);

    let other = "Copperling, RuneScape. Stopped by you";
    w.harness.get_by_label_contains(other).click();
    w.settle();
    assert!(w.sees("You stopped RuneScape") && w.sees("The game said nothing."));
    assert!(!w.sees("Play again"));
    w.press(Key::Escape);
    assert!(!w.sees("You stopped RuneScape"));
}

#[test]
fn a_copied_log_does_not_say_who_played() {
    let mut w = Window::new();
    let [mut game, ..] = three();
    logged(&w, &mut game, "INFO on\n", Some((Ending::ByItself, None)));
    let start = Logs::new(w.dir.path().join("logs"), w.dir.path()).starts();
    let text = crate::ui::what_happened::for_others(&start[0], "INFO on\n");
    assert!(text.starts_with("RuneLite stopped by itself after 12 minutes. Lodestone "));
    assert!(text.ends_with("\n\nINFO on\n") && !text.contains("Stonecutter"));
    w.tell([Event::Idle]);
}

#[test]
fn the_settings_lead_to_the_logs_and_the_folders_that_are_there() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "Old School");
    w.settle();
    // It looked at what there is.
    let there: Vec<_> = crate::ui::settings::folders();
    let there = there.into_iter().filter(|folder| folder.is_dir());
    assert_eq!(w.harness.state().folders, there.collect::<Vec<_>>());
    w.harness.state_mut().folders.clear();
    w.harness.run_steps(2);
    assert!(!w.sees("Screenshots"));
    let screenshots = crate::ui::settings::folders().remove(0);
    w.harness.state_mut().folders = vec![screenshots.clone()];
    w.harness.run_steps(2);
    assert!(!w.sees("RuneLite’s own logs"));
    w.scroll_and_click("Open folder: Screenshots");
    assert_eq!(w.opened(1), [screenshots.to_string_lossy()]);
    w.scroll_and_click("Show logs");
    w.settle();
    assert!(w.sees("What happened") && w.sees("Nothing yet."));
    w.press(Key::Escape);
    open_settings(&mut w, "RuneScape");
    assert!(w.sees("Show logs") && !w.sees("Screenshots"));
}

#[test]
#[ignore = "writes pictures"]
fn pictures_of_running_games() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    let folder = PathBuf::from(folder);
    let said: String = (1..90)
        .map(|n| match n % 17 {
            0 => format!("2027-01-01 20:{n:02}:07 [Client] WARN  RuneLite - Slow frame {n}\n"),
            5 => format!("2027-01-01 20:{n:02}:07 [Client] ERROR RuneLite - Plugin {n}\n\tat net.runelite.client.plugins.Pathing.load(Pathing.java:{n})\n"),
            _ => format!("2027-01-01 20:{n:02}:07 [Client] INFO  RuneLite - Loaded plugin number {n}\n"),
        })
        .collect();
    for (theme, god) in [
        (Theme::RuneScape, None),
        (Theme::OldSchool, None),
        (Theme::RuneScape, Some(God::Saradomin)),
    ] {
        for (size, simple_view) in [
            (SIZE, false),
            (vec2(720.0, 560.0), false),
            (SIMPLE_SIZE, true),
        ] {
            let prefs = Preferences {
                theme,
                god,
                simple_view,
                ..Default::default()
            };
            let web = FakeWeb::default();
            let mut w = Window::remembering(web.clone(), web, size, &prefs).with_accounts();
            let shoot = |w: &mut Window, name: &str| {
                w.settle();
                w.harness.run_steps(10);
                let picture = w.harness.render().unwrap();
                let god = god.map_or(String::new(), |god| format!("-{god:?}"));
                let name = format!("{theme:?}{god}-{}-{name}.png", size.y);
                picture.save(folder.join(name)).unwrap();
            };
            let [mut first, mut second, mut third] = three();
            let full = Some(Cause::OutOfMemory);
            logged(&w, &mut third, "", Some((Ending::Normal, None)));
            logged(&w, &mut second, "", Some((Ending::Stopped, None)));
            logged(&w, &mut first, &said, Some((Ending::ByItself, full)));
            w.tell([&first, &second, &third].map(Game::started));
            shoot(&mut w, "running");
            w.scroll_and_click(match simple_view {
                true => "Stop Stonecutter",
                false => "Stop RuneLite as Stonecutter",
            });
            shoot(&mut w, "stop");
            w.click("Stop game");
            shoot(&mut w, "stopping");
            if !simple_view {
                w.tell((4..=15).map(game_started));
                shoot(&mut w, "many");
                w.scroll_and_click("Stop all games");
                shoot(&mut w, "stop-all");
                w.click("Keep playing");
            }
            w.tell([ended(1, Ending::ByItself, full)]);
            w.tell([Event::Error("The news can’t be loaded".into())]);
            shoot(&mut w, "crash");
            w.click("See what happened");
            shoot(&mut w, "what-happened");
            w.press(Key::Escape);
            w.harness.state_mut().folders = crate::ui::settings::folders();
            open_settings(&mut w, "Old School");
            w.harness.state_mut().folders = crate::ui::settings::folders();
            shoot(&mut w, "folders");
        }
    }
}
