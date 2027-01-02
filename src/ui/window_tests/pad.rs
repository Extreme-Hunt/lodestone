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
    pub(super) fn pad(&mut self, presses: impl IntoIterator<Item = Press>) {
        self.gamepad.1.lock().unwrap().extend(presses);
        self.harness.run_steps(8);
    }

    fn is_on(&self, name: &str) -> bool {
        self.harness.get_by_label(name).is_focused()
    }

    /// The focus, in a menu or a dialog.
    fn is_in_front(&self) -> bool {
        let on = self.harness.ctx.memory(|m| m.focused()).unwrap();
        let on = self.harness.ctx.read_response(on).unwrap();
        on.layer_id.order != egui::Order::Background
    }

    /// As from the system, which egui_kittest skips.
    fn type_at(&mut self, time: f64, key: Key, pressed: bool) {
        let mut event = self::key(key);
        if let egui::Event::Key { pressed: it, .. } = &mut event {
            *it = pressed;
        }
        let mut input = egui::RawInput {
            time: Some(time),
            events: vec![event],
            ..Default::default()
        };
        let ctx = self.harness.ctx.clone();
        eframe::App::raw_input_hook(self.harness.state_mut(), &ctx, &mut input);
        let ours = self.harness.input_mut();
        ours.time = Some(time);
        ours.events.extend(input.events);
        self.harness.step();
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
    assert!(w.sees("Y: Settings") && !w.sees("X: Stop game") && !w.sees("B: Back"));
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
    assert!(!w.sees("Y: Settings"));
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

fn key(key: Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }
}

const ACCOUNTS: &str = "Accounts";
const ADD: &str = "Add Jagex account";

#[test]
fn a_menu_closes_when_the_focus_leaves_it() {
    let mut w = Window::new().with_accounts();
    w.harness.get_by_label(ACCOUNTS).focus();
    w.harness.run_steps(2);
    w.pad([Press::Choose]);
    assert!(w.sees(ADD) && w.is_on(ACCOUNTS));
    w.pad([Press::Down]);
    assert!(w.is_on("Main#1234: Manage"));
    // Up and down stay in it.
    for _ in 0..9 {
        w.pad([Press::Down]);
        assert!(w.sees(ADD) && w.is_in_front());
    }
    w.pad([Press::Left]);
    assert!(!w.sees(ADD) && !w.is_in_front());
    // Back with B.
    w.harness.get_by_label(ACCOUNTS).focus();
    w.harness.run_steps(2);
    w.pad([Press::Choose, Press::Down, Press::Back]);
    assert!(!w.sees(ADD) && w.is_on(ACCOUNTS));
}

#[test]
fn a_menu_of_the_mouse_makes_way() {
    let mut w = Window::new().with_accounts();
    w.click(ACCOUNTS);
    w.harness.ctx.memory_mut(|m| m.stop_text_input());
    w.harness.run_steps(2);
    assert!(w.sees(ADD));
    w.pad([Press::Down]);
    assert_eq!(w.sees(ADD), w.is_in_front());
}

/// Its log has the focus.
fn with_a_log() -> Window {
    let mut w = Window::new().with_accounts();
    let mut game = Running::new(1, "a", "Stonecutter", Client::RuneLite);
    let said: String = (1..=300).map(|n| format!("line {n}.\n")).collect();
    let end = Some((Ending::ByItself, None));
    super::running::logged(&w, &mut game, &said, end);
    w.tell([game.started(), ended(1, Ending::ByItself, None)]);
    w.click("See what happened");
    w.settle();
    w.harness.get_by_label_contains("Log. Scroll").focus();
    w.harness.run_steps(2);
    w
}

#[test]
fn up_and_down_scroll_a_log() {
    let mut w = with_a_log();
    w.pad([Press::Up, Press::Up]);
    assert!(w.sees("What happened") && !w.sees("line 300."));
    w.pad([Press::Down, Press::Down]);
    assert!(w.sees("line 300."));
    // The way out.
    w.pad([Press::Right]);
    assert!(!w.harness.get_by_label_contains("Log. Scroll").is_focused());
}

/// Steam does that on its desktop.
#[test]
fn a_press_that_is_typed_too_counts_once() {
    for key_is_first in [true, false] {
        for (later, counts) in [(0.05, false), (0.2, true)] {
            let mut w = in_quick_launch();
            w.harness.get_by_label(BELOW).focus();
            w.harness.run_steps(2);
            let now = w.harness.ctx.input(|i| i.time) + 1.0;
            for (is_key, at) in [(key_is_first, now), (!key_is_first, now + later)] {
                if is_key {
                    w.type_at(at, Key::ArrowUp, true);
                    if key_is_first {
                        w.type_at(at + 0.02, Key::ArrowUp, false);
                    }
                } else {
                    w.gamepad.1.lock().unwrap().push(Press::Up);
                    w.harness.input_mut().time = Some(at);
                    w.harness.step();
                }
            }
            let now = now + later;
            if !key_is_first && !counts {
                // While it is held, and after.
                w.type_at(now + 0.5, Key::ArrowUp, true);
                w.type_at(now + 0.6, Key::ArrowUp, false);
                assert!(w.is_on(FIRST));
                w.type_at(now + 0.7, Key::ArrowUp, true);
                w.harness.step();
                assert!(!w.is_on(FIRST));
                continue;
            }
            w.harness.input_mut().time = Some(now + 0.01);
            w.harness.step();
            assert_eq!(w.is_on(FIRST), !counts, "{key_is_first}, {later}");
        }
    }
}

/// The key comes first, or at the same time, but does nothing there.
#[test]
fn a_press_counts_when_its_key_does_nothing() {
    let mut w = in_quick_launch();
    let both = |w: &mut Window, press, key| {
        let now = w.harness.ctx.input(|i| i.time) + 1.0;
        w.gamepad.1.lock().unwrap().push(press);
        w.type_at(now, key, true);
        w.type_at(now + 0.02, key, false);
        w.harness.run_steps(3);
    };
    // Nothing has the focus yet.
    both(&mut w, Press::Down, Key::ArrowDown);
    assert!(w.is_on(FIRST));
    w.tell([Running::new(1, "a", "Stonecutter", Client::RuneLite).started()]);
    both(&mut w, Press::Stop, Key::F35);
    assert!(w.sees("Stop RuneLite?"));
    both(&mut w, Press::Back, Key::Escape);
    assert!(!w.sees("Stop RuneLite?"));

    let mut w = with_a_log();
    both(&mut w, Press::Right, Key::ArrowRight);
    assert!(!w.harness.get_by_label_contains("Log. Scroll").is_focused());
}

#[test]
fn a_key_that_was_let_go_elsewhere_works_again() {
    let mut w = in_quick_launch();
    let now = w.harness.ctx.input(|i| i.time) + 1.0;
    w.gamepad.1.lock().unwrap().push(Press::Down);
    w.harness.input_mut().time = Some(now);
    w.harness.step();
    w.type_at(now + 0.02, Key::ArrowDown, true);
    assert!(w.is_on(FIRST));
    let mut away = egui::RawInput {
        focused: false,
        ..Default::default()
    };
    let ctx = w.harness.ctx.clone();
    eframe::App::raw_input_hook(w.harness.state_mut(), &ctx, &mut away);
    w.type_at(now + 1.0, Key::ArrowDown, true);
    w.harness.step();
    assert!(w.is_on(BELOW));
}

/// A direction that is held presses again by itself.
#[test]
fn a_press_doesnt_count_while_its_key_is_held() {
    let mut w = in_quick_launch();
    w.harness.get_by_label(BELOW).focus();
    w.harness.run_steps(2);
    let now = w.harness.ctx.input(|i| i.time) + 1.0;
    w.type_at(now, Key::ArrowUp, true);
    w.gamepad.1.lock().unwrap().push(Press::Up);
    w.harness.input_mut().time = Some(now + 0.4);
    w.harness.run_steps(2);
    assert!(w.is_on(FIRST));
}

/// The window is hidden before it could draw itself without the focus.
#[test]
fn a_hidden_window_doesnt_listen() {
    let mut w = in_quick_launch();
    let input = egui::RawInput {
        focused: false,
        ..Default::default()
    };
    w.gamepad.1.lock().unwrap().push(Press::Settings);
    let ctx = w.harness.ctx.clone();
    let _ = ctx.run_logic(&input, |ctx| w.harness.state_mut().follow_gamepad(ctx));
    assert!(!w.gamepad.0.load(Ordering::SeqCst));
}

#[test]
fn signing_in_works_with_a_controller() {
    for simple_view in [false, true] {
        let prefs = Preferences {
            simple_view,
            ..Default::default()
        };
        let web = FakeWeb::default();
        let mut w = Window::remembering(web.clone(), web, SIMPLE_SIZE, &prefs);
        w.tell([Event::AccountsChanged(vec![]), Event::Idle]);
        w.pad([Press::Down]);
        assert!(w.is_on("Sign in to Jagex"), "{simple_view}");
        w.pad([Press::Choose]);
        assert_eq!(w.commands.try_recv(), Ok(Command::AddAccount));
    }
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
    assert!(w.sees("B: Back") && !w.sees("X: Stop game") && !w.sees("Y: Settings"));
    w.pad([Press::Back]);
    assert!(!w.sees("Stop RuneLite?"));
    w.pad([Press::Stop, Press::Right]);
    assert!(w.is_on("Stop game"));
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
        key(Key::Tab),
    ] {
        w.pad([Press::Down]);
        assert!(w.sees("Y: Settings"));
        w.harness.event(event);
        w.harness.run_steps(3);
        assert!(!w.sees("Y: Settings"));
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
