//! For the tests in packaging/: opens the sign-in window of a packed Lodestone
//! the way Lodestone does, until something ends it. Nobody signs in.
//!
//!     sign_in_window <program>

use std::path::PathBuf;

use lodestone::auth::login::LoginAttempt;
use lodestone::ipc::run_helper_process;

fn main() {
    let exe = std::env::args_os().nth(1).map(PathBuf::from);
    let exe = exe.expect("usage: sign_in_window <program>");
    // The reply could hold a login, so it isn't printed.
    let _ = run_helper_process(&exe, &LoginAttempt::new().request);
    println!("the window is closed");
}
