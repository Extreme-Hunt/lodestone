//! The world of RuneScape, and clearing what it downloaded.

use super::*;
use crate::preferences::Group;

/// On Home, with the tab of RuneScape open.
fn home() -> Window {
    let mut w = Window::new().with_accounts();
    w.click("RuneScape");
    w
}

/// Those in which RuneScape was started.
fn worlds(w: &Window) -> Vec<World> {
    let started = w.commands.try_iter().filter_map(|command| match command {
        Command::LaunchRs3 { world, .. } => Some(world),
        _ => None,
    });
    started.collect()
}

#[test]
fn play_on_home_goes_to_the_chosen_world() {
    let mut w = home();
    assert!(!w.sees("its own save"));
    w.click("World: Plugin test");
    assert!(w.sees("nothing you do there changes Stonecutter"));
    w.click("Play");
    assert_eq!(worlds(&w), [World::PluginTest]);
    w.tell([Event::Idle]);
    w.click("World: Live game");
    assert!(!w.sees("its own save"));
    w.click("Play");
    assert_eq!(worlds(&w), [World::Live]);
}

#[test]
fn only_play_on_home_goes_to_a_test_world() {
    let mut w = home();
    w.click("World: Plugin test");
    w.harness.state_mut().prefs.simple_view = true;
    w.harness.state_mut().prefs.groups = vec![Group {
        name: "Evening".into(),
        starts: vec![crate::preferences::Start {
            client: Client::RuneScape,
            sub: "a".into(),
            character_id: "a-Stonecutter".into(),
            world: World::Live,
        }],
    }];
    w.settle();
    w.click("Play RuneScape as Copperling");
    w.tell([Event::Idle]);
    w.click("Evening: Start");
    assert_eq!(worlds(&w), [World::Live; 2]);
}

#[test]
fn the_choice_is_only_there_for_runescape() {
    let mut w = Window::new().with_accounts();
    assert!(!w.sees("World: Live game"));
    w.click("RuneScape");
    assert!(w.sees("World: Live game") && !w.sees("Game client"));
    w.click("Dragonwilds");
    assert!(!w.sees("World: Live game"));
}

/// The settings of RuneScape, after it downloaded 3 MB.
fn settings() -> Window {
    let mut w = Window::new().with_accounts();
    let folder = w.game_files();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("js5-1.jcache"), vec![0; 3_000_000]).unwrap();
    std::fs::write(folder.join("Settings.jcache"), "login").unwrap();
    open_settings(&mut w, "RuneScape");
    w
}

impl Window {
    fn game_files(&self) -> PathBuf {
        self.dir.path().join("RuneScape")
    }

    fn has_game_files(&self) -> bool {
        assert!(self.game_files().join("Settings.jcache").exists());
        self.game_files().join("js5-1.jcache").exists()
    }
}

const CLEAR: &str = "Clear the downloaded files of RuneScape";

#[test]
fn downloaded_files_are_cleared_after_a_question() {
    let mut w = settings();
    assert!(w.sees("Downloaded game files") && w.sees("3 MB"));
    w.click(CLEAR);
    assert!(w.sees("Clear 3 MB of RuneScape’s files?"));
    w.click("Keep them");
    assert!(w.has_game_files() && !w.sees("files?"));
    w.click(CLEAR);
    w.click("Clear 3 MB");
    w.until("Cleared 3 MB of RuneScape’s files");
    assert!(!w.has_game_files());
    assert!(!w.sees("Downloaded game files"));
}

#[test]
fn a_double_click_on_clear_is_no_answer() {
    let mut w = settings();
    let at = w.harness.get_by_label(CLEAR).rect().center();
    super::running::click_twice(&mut w, at, 0.2);
    assert!(w.sees("files?") && w.has_game_files());
}

#[test]
fn files_of_an_open_game_stay() {
    let mut w = settings();
    // By Jagex's own launcher.
    w.has_rs3_open.store(true, Ordering::Relaxed);
    w.click(CLEAR);
    w.click("Clear 3 MB");
    w.until("RuneScape is still open");
    assert!(w.has_game_files());
    // By Lodestone, which knows it.
    w.tell([Event::GameStarted {
        character_id: "a-Stonecutter".into(),
        id: 1,
        character: "Stonecutter".into(),
        client: "RuneScape",
        front: None,
        stop: Stop::new(|| {}),
        log: None,
    }]);
    assert!(w.sees("Close RuneScape to clear them"));
}

#[test]
fn without_files_there_is_nothing_to_clear() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "RuneScape");
    assert!(!w.sees("Downloaded game files"));
}

/// Makes `runescape-*.png` in the folder `LODESTONE_PICTURES`.
#[test]
#[ignore = "writes pictures"]
fn pictures_of_runescape() {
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
            let save = |w: &mut Window, name: &str| {
                w.settle();
                let name = format!("runescape-{name}-{theme:?}-{}.png", size.y);
                let picture = w.harness.render().unwrap();
                picture.save(PathBuf::from(&folder).join(name)).unwrap();
            };
            w.click("RuneScape");
            save(&mut w, "live");
            w.click("World: Plugin test");
            save(&mut w, "test");
            std::fs::create_dir(w.game_files()).unwrap();
            let file = std::fs::File::create(w.game_files().join("js5-1.jcache")).unwrap();
            file.set_len(14_200_000_000).unwrap();
            open_settings(&mut w, "RuneScape");
            save(&mut w, "files");
            w.click(CLEAR);
            save(&mut w, "question");
        }
    }
}
