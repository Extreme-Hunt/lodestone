//! With a controller.

use super::running::Game as Running;
use super::*;

/// Lodestone in Quick launch.
fn quick_launch(size: Vec2, theme: Theme) -> Window {
    let prefs = Preferences {
        simple_view: true,
        theme,
        ..Default::default()
    };
    let web = FakeWeb::default();
    Window::remembering(web.clone(), web, size, &prefs).with_accounts()
}

fn in_quick_launch() -> Window {
    quick_launch(SIMPLE_SIZE, Theme::RuneScape)
}

impl Window {
    fn pad(&mut self, presses: impl IntoIterator<Item = Press>) {
        self.gamepad.1.lock().unwrap().extend(presses);
        self.harness.run_steps(8);
    }

    fn is_on(&self, name: &str) -> bool {
        self.harness.get_by_label(name).is_focused()
    }

    fn started(&self) -> usize {
        let is_start = |c: &Command| matches!(c, Command::LaunchRuneLite { .. });
        self.commands.try_iter().filter(is_start).count()
    }
}

const FIRST: &str = "Play RuneLite as Stonecutter";
const BELOW: &str = "Play RuneLite as Copperling";

#[test]
fn a_game_starts_with_a_controller() {
    let mut w = in_quick_launch();
    assert!(!w.sees("A: Choose"));
    w.pad([Press::Down]);
    assert!(w.sees("B: Back") && w.sees("Y: Settings") && !w.sees("X: Stop game"));
    assert!(w.sees(&format!("A: {FIRST}")));
    w.pad([Press::Down]);
    assert!(w.is_on(BELOW));
    w.pad([Press::Up]);
    assert!(w.is_on(FIRST));
    w.pad([Press::Choose]);
    assert_eq!(w.started(), 1);
}

#[test]
fn on_home_it_starts_at_play() {
    let mut w = Window::new().with_accounts();
    w.pad([Press::Choose]);
    assert!(w.is_on("Play") && w.started() == 0);
    // No bar here.
    assert!(!w.sees("B: Back"));
    w.pad([Press::Choose]);
    assert_eq!(w.started(), 1);
}

#[test]
fn the_settings_open_and_close_with_a_controller() {
    let mut w = in_quick_launch();
    w.pad([Press::Down]);
    let before = w.harness.ctx.memory(|m| m.focused());
    w.pad([Press::Settings]);
    assert!(w.is_on("Close Launcher settings"));
    // Nothing else opens over it.
    w.pad([Press::Settings, Press::Stop]);
    w.pad([Press::Back]);
    assert!(!w.sees("Close Launcher settings"));
    assert_eq!(w.harness.ctx.memory(|m| m.focused()), before);
    // Without anything open, B leaves the focus where it is.
    w.pad([Press::Back]);
    assert_eq!(w.harness.ctx.memory(|m| m.focused()), before);
}

#[test]
fn a_dialog_that_was_opened_with_the_mouse_works_too() {
    let mut w = Window::new().with_accounts();
    w.click("Settings");
    w.pad([Press::Down]);
    let on = w.harness.ctx.memory(|m| m.focused()).unwrap();
    let on = w.harness.ctx.read_response(on).unwrap().layer_id;
    let dialog = w.harness.ctx.memory(|m| m.top_modal_layer());
    assert_eq!(Some(on), dialog);
}

#[test]
fn a_game_stops_after_a_question() {
    let mut w = in_quick_launch();
    let game = Running::new(1, "a", "Stonecutter", Client::RuneLite);
    w.tell([game.started()]);
    w.pad([Press::Down]);
    assert!(w.sees("X: Stop game"));
    w.pad([Press::Stop]);
    assert!(w.sees("Stop RuneLite?") && w.is_on("Keep playing"));
    w.pad([Press::Back]);
    assert!(!w.sees("Stop RuneLite?"));
    w.pad([Press::Stop, Press::Right]);
    assert!(w.is_on("Stop game") || w.sees("Stop RuneLite?"));
    while !w.is_on("Stop game") {
        w.pad([Press::Left]);
    }
    w.pad([Press::Choose]);
    assert!(w.harness.state().running[0].stopping);
    assert!(!w.sees("X: Stop game"));
}

#[test]
fn of_several_games_it_is_the_one_of_who_has_the_focus() {
    let mut w = in_quick_launch();
    w.tell([
        Running::new(1, "a", "Stonecutter", Client::RuneLite).started(),
        Running::new(2, "a", "Copperling", Client::Hdos).started(),
    ]);
    w.harness.get_by_label("Settings").focus();
    w.harness.run_steps(2);
    w.pad([Press::Stop]);
    assert!(w.sees("Go to the character whose game you want to stop"));
    w.harness.get_by_label(BELOW).focus();
    w.harness.run_steps(2);
    w.pad([Press::Stop]);
    assert!(w.sees("Stop HDOS?"));
}

#[test]
fn on_home_it_is_the_row_that_has_the_focus() {
    let mut w = Window::new().with_accounts();
    w.tell([
        Running::new(1, "a", "Stonecutter", Client::RuneLite).started(),
        Running::new(2, "a", "Copperling", Client::Hdos).started(),
    ]);
    w.harness.get_by_label("Stop HDOS as Copperling").focus();
    w.harness.run_steps(2);
    w.pad([Press::Stop]);
    assert!(w.sees("Stop HDOS?"));
}

/// There would be no place for the question.
#[test]
fn a_game_of_a_hidden_character_is_not_stopped_from_quick_launch() {
    let mut w = in_quick_launch();
    w.harness
        .state_mut()
        .prefs
        .toggle_character("a", "a-Stonecutter");
    w.tell([Running::new(1, "a", "Stonecutter", Client::RuneLite).started()]);
    w.pad([Press::Down, Press::Stop]);
    assert!(w.harness.state().asked_to_stop.is_none() && !w.sees("X: Stop game"));
}

#[test]
fn the_mouse_and_the_keyboard_take_the_bar_away() {
    let mut w = in_quick_launch();
    for event in [
        egui::Event::PointerMoved(egui::pos2(9.0, 9.0)),
        egui::Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        },
    ] {
        w.pad([Press::Down]);
        assert!(w.sees("B: Back"));
        w.harness.event(event);
        w.harness.run_steps(3);
        assert!(!w.sees("B: Back"));
    }
}

#[test]
fn it_listens_only_when_it_may_and_has_the_focus() {
    let mut w = in_quick_launch();
    let listens = |w: &Window| w.gamepad.0.load(Ordering::SeqCst);
    assert!(listens(&w));
    w.harness.input_mut().focused = false;
    w.harness.run_steps(2);
    assert!(!listens(&w));
    w.harness.input_mut().focused = true;
    w.harness.run_steps(2);
    assert!(listens(&w));
    open_settings(&mut w, "Startup and closing");
    w.scroll_and_click("Use Lodestone with a controller");
    assert!(!listens(&w));
    assert!(!w.harness.state().prefs.controller);
}

#[test]
fn the_bar_fits_in_every_window() {
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for size in [SIMPLE_SIZE, vec2(650.0, 460.0), vec2(720.0, 560.0)] {
            let mut w = quick_launch(size, theme);
            w.tell([Running::new(1, "a", "Stonecutter", Client::RuneLite).started()]);
            w.pad([Press::Down]);
            assert!(w.sees("X: Stop game"));
            assert_eq!(cut_off(&w), Vec::<String>::new(), "{theme:?}, {size}");
        }
    }
}

/// Makes `controller-*.png` in the folder `LODESTONE_PICTURES`.
#[test]
#[ignore = "writes pictures"]
fn pictures_with_a_controller() {
    let Ok(folder) = std::env::var("LODESTONE_PICTURES") else {
        return;
    };
    for theme in [Theme::RuneScape, Theme::OldSchool] {
        for size in [SIMPLE_SIZE, vec2(650.0, 460.0), vec2(1280.0, 800.0)] {
            let mut w = quick_launch(size, theme);
            std::fs::create_dir_all(w.dir.path().join("Steam/userdata/7")).unwrap();
            w.tell([Running::new(1, "a", "Stonecutter", Client::RuneLite).started()]);
            w.pad([Press::Down]);
            let save = |w: &mut Window, name: &str| {
                w.settle();
                let name = format!("controller-{name}-{theme:?}-{}.png", size.x);
                let picture = w.harness.render().unwrap();
                picture.save(PathBuf::from(&folder).join(name)).unwrap();
            };
            save(&mut w, "bar");
            open_settings(&mut w, "Startup and closing");
            save(&mut w, "settings");
        }
    }
}
