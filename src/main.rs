// Without a console window; debug builds keep one for their output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // As the system gives them: they need not be valid text.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--login-helper") {
        lodestone::helper::run();
    }
    if lodestone::platform::run_helper(&args) {
        return;
    }
    if lodestone::platform::update::finish(&args) {
        return;
    }
    lodestone::ui::run(lodestone::shortcut::Wish::from_args(&args));
}
