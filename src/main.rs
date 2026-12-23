// Without a console window; debug builds keep one for their output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--login-helper") {
        lodestone::helper::run();
    }
    lodestone::ui::run();
}
