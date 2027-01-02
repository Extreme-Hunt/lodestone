//! Game updates before the user presses Play.

use super::*;

fn ahead(client: Client, state: State) -> Event {
    Event::Ahead { client, state }
}

/// Every client is there.
fn window() -> Window {
    let mut w = Window::new().with_accounts();
    w.tell([installed()]);
    w
}

fn installed() -> Event {
    Event::SettingsChanged {
        runelite_app: None,
        runelite_found: None,
        runelite_version: Some("2.8.1".into()),
        rs3_version: Some("1.2".into()),
        old_school_version: Some("3.4".into()),
    }
}

fn commands(w: &Window) -> Vec<Command> {
    w.commands.try_iter().collect()
}

#[test]
fn home_says_when_the_newest_version_is_ready() {
    let mut w = window();
    assert!(!w.sees("is ready"));
    w.tell([ahead(Client::RuneLite, State::Downloading(0.42))]);
    assert!(w.sees("Downloading the update, 42%"));
    w.tell([ahead(Client::RuneLite, State::Newest { new: true })]);
    assert!(w.sees("Newest version is ready"));
    // That is about RuneLite.
    w.click("Game client: HDOS");
    assert!(!w.sees("is ready"));
}

#[test]
fn settings_tell_how_it_goes() {
    let mut w = window();
    open_settings(&mut w, "General");
    w.tell([
        ahead(Client::RuneLite, State::Newest { new: false }),
        ahead(Client::RuneScape, State::Downloading(0.42)),
    ]);
    assert!(w.sees("Newest version") && w.sees("Downloading, 42%"));
    w.stopper.begin(Client::RuneScape);
    w.click("Pause the download of RuneScape");
    assert_eq!(w.stopper.asked(), Some(Why::Pause));
    w.tell([ahead(Client::RuneScape, State::Paused)]);
    w.click("Continue the download of RuneScape");
    assert_eq!(commands(&w), [Command::GetReady(Some(Client::RuneScape))]);
    w.click("Check for game updates now");
    assert_eq!(commands(&w), [Command::GetReady(None)]);
}

#[test]
fn what_is_not_there_can_be_installed() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "General");
    assert!(w.sees("Not installed"));
    w.click("Install RuneScape");
    assert_eq!(commands(&w), [Command::GetReady(Some(Client::RuneScape))]);
}

#[test]
fn switching_it_off_also_stops_what_is_going_on() {
    let mut w = window();
    open_settings(&mut w, "General");
    w.stopper.begin(Client::RuneLite);
    w.click("Download game updates ahead of time");
    assert_eq!(commands(&w), [Command::KeepReady(false)]);
    assert_eq!(w.stopper.asked(), Some(Why::MakeRoom));
    assert!(!w.harness.state().prefs.updates_ahead);
}

#[test]
fn play_does_not_wait_for_another_client() {
    let mut w = window();
    w.stopper.begin(Client::RuneScape);
    w.tell([ahead(Client::RuneScape, State::Downloading(0.4))]);
    assert_eq!(w.stopper.asked(), None);
    w.click("Play");
    assert_eq!(w.stopper.asked(), Some(Why::MakeRoom));
    // Nor for what the worker just went on with.
    w.stopper.begin(Client::OldSchool);
    assert_eq!(w.stopper.asked(), Some(Why::MakeRoom));
}

#[test]
fn there_is_something_to_check_once_a_client_is_there() {
    let can_check = |w: &Window| {
        let button = w.harness.get_by_label("Check for game updates now");
        !button.accesskit_node().is_disabled()
    };
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "General");
    assert!(!can_check(&w));
    w.tell([installed()]);
    assert!(can_check(&w));
}

#[test]
fn only_what_was_downloaded_today_says_so() {
    let mut w = window();
    open_settings(&mut w, "General");
    w.tell([ahead(Client::RuneLite, State::Newest { new: true })]);
    assert!(w.sees("downloaded today"));
    w.today.set(w.today.get() + 1);
    w.settle();
    assert!(!w.sees("downloaded today") && w.sees("Newest version"));
}

#[test]
fn what_waits_says_so_only_when_it_goes_on_by_itself() {
    let mut w = Window::new().with_accounts();
    open_settings(&mut w, "General");
    w.tell([ahead(Client::RuneScape, State::Later)]);
    assert!(w.sees("Stopped") && w.sees("Install RuneScape"));
    w.tell([installed()]);
    assert!(w.sees("Waits until Lodestone is free"));
}

#[test]
fn play_goes_on_with_a_download_of_its_own_client() {
    let mut w = window();
    w.stopper.begin(Client::RuneLite);
    w.tell([ahead(Client::RuneLite, State::Downloading(0.4))]);
    w.click("Play");
    assert_eq!(w.stopper.asked(), None);
    assert!(w.sees("Downloading 40%"));
    w.tell([ahead(Client::RuneLite, State::Downloading(0.6))]);
    assert!(w.sees("Downloading 60%"));
    w.tell([ahead(Client::RuneLite, State::Newest { new: true })]);
    assert!(w.sees("Starting…"));
}

/// Makes `ready-*.png` in the folder `LODESTONE_PICTURES`.
#[test]
#[ignore = "makes pictures"]
fn pictures_of_updates_ahead() {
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
            w.tell([
                installed(),
                ahead(Client::RuneLite, State::Newest { new: false }),
                ahead(Client::RuneScape, State::Downloading(0.42)),
                ahead(Client::OldSchool, State::Newest { new: true }),
            ]);
            let save = |w: &mut Window, name: &str| {
                w.settle();
                let name = format!("ready-{name}-{theme:?}-{}.png", size.y);
                let picture = w.harness.render().unwrap();
                picture.save(PathBuf::from(&folder).join(name)).unwrap();
            };
            save(&mut w, "home");
            open_settings(&mut w, "General");
            save(&mut w, "general");
        }
    }
}
