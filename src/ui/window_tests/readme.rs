//! The pictures in README.md.

use image::RgbaImage;

use super::groups::evening;
use super::running::{Game as Running, logged};
use super::*;
use crate::clients::ahead::State;

type Make = fn() -> Window;

fn save(picture: &RgbaImage, file: &str) {
    let docs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs");
    picture.save(docs.join(file)).unwrap();
}

fn picture(w: &mut Window) -> RgbaImage {
    w.settle();
    w.harness.render().unwrap()
}

fn quick_launch() -> Window {
    let prefs = Preferences {
        simple_view: true,
        groups: vec![evening()],
        ..Default::default()
    };
    let web = FakeWeb::default();
    let mut w = Window::remembering(web.clone(), web, SIMPLE_SIZE, &prefs).with_accounts();
    w.tell([Running::new(1, "a", "Stonecutter", Client::RuneLite).started()]);
    w
}

/// With a banner, and everything ready to play.
fn home() -> Window {
    let mut w = with_god(God::Saradomin, GodStyle::Subtle, Preferences::default());
    let installed = Event::SettingsChanged {
        runelite_app: None,
        runelite_found: None,
        runelite_version: Some("2.8.1".into()),
        rs3_version: None,
        old_school_version: None,
    };
    let ready = Event::Ahead {
        client: Client::RuneLite,
        state: State::Newest { new: true },
    };
    w.tell([installed, ready]);
    w
}

fn old_school() -> Window {
    let prefs = Preferences {
        theme: Theme::OldSchool,
        ..Default::default()
    };
    let mut w = Window::remembering(FakeWeb::default(), ExampleWeb, SIZE, &prefs).with_accounts();
    w.settle();
    w.click("Character: Stonecutter, Main#1234");
    w
}

fn makeover_mage() -> Window {
    let mut w = with_god(God::Zamorak, GodStyle::Subtle, Preferences::default());
    open_settings(&mut w, "Banner");
    w.harness.run_steps(40);
    w.harness
        .hover_at(w.harness.get_by_label("Banner: Zamorak").rect().center());
    w
}

/// A game that ran out of memory.
fn what_happened() -> Window {
    const SAID: &[&str] = &[
        "INFO  RuneLite - RuneLite 2.8.1 is starting",
        "INFO  ClientLoader - Loading the game",
        "INFO  PluginManager - Started 64 plugins",
        "INFO  RuneLite - Started in 9214 ms",
        "WARN  ClientThread - That took 1840 ms",
        "WARN  ClientThread - That took 3127 ms",
        "ERROR RuneLite - Uncaught exception:",
    ];
    let prefs = Preferences::default();
    let mut w = Window::remembering(FakeWeb::default(), ExampleWeb, SIZE, &prefs).with_accounts();
    let mut said = String::new();
    for (n, line) in SAID.iter().enumerate() {
        said += &format!("20:{:02}:07 [Client] {line}\n", 12 + n);
    }
    said += "java.lang.OutOfMemoryError: Java heap space\n";
    said += "\tat net.runelite.client.game.ItemManager.load(ItemManager.java:212)\n";
    let full = Some(Cause::OutOfMemory);
    let mut others = [
        Running::new(3, "b", "Lone Pine", Client::Hdos),
        Running::new(2, "a", "Copperling", Client::RuneScape),
    ];
    for other in &mut others {
        logged(&w, other, "", Some((Ending::Normal, None)));
    }
    let mut game = Running::new(1, "a", "Stonecutter", Client::RuneLite);
    logged(&w, &mut game, &said, Some((Ending::ByItself, full)));
    w.tell([game.started(), ended(1, Ending::ByItself, full)]);
    w.click("See what happened");
    w.harness.event(egui::Event::PointerGone);
    w
}

/// The names and the news in them are made up, and the pictures of the news are
/// Lodestone's own.
#[test]
#[ignore = "writes the pictures in docs"]
fn readme_images() {
    // One at a time: they share the colours of the theme.
    let all: [(Make, &str); 5] = [
        (home, "full-view.png"),
        (quick_launch, "simple-view.png"),
        (makeover_mage, "makeover-mage.png"),
        (old_school, "full-view-old-school.png"),
        (what_happened, "what-happened.png"),
    ];
    for (window, file) in all {
        save(&picture(&mut window()), file);
    }

    let mut w = quick_launch();
    w.pad([Press::Down, Press::Down, Press::Down]);
    let whole = picture(&mut w);
    // Only the bottom, with the bar.
    let top = whole.height() - 250;
    let bottom = image::imageops::crop_imm(&whole, 0, top, whole.width(), 250).to_image();
    save(&bottom, "controller.png");
}
