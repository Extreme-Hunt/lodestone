//! Manual smoke test for the real login helper window. Needs a display and a
//! human, so it is ignored by default:
//!
//!     cargo test --test helper_smoke -- --ignored --nocapture
//!
//! Check: the window is 500x800 and centred, the menu bar has an Edit menu,
//! ⌘V pastes into the email field, and closing the window ends the test with
//! `Cancelled`. Do not complete a login here: a `Captured` reply would only
//! be reported as such, never printed.

use std::path::Path;

use lodestone::auth::login::LoginAttempt;
use lodestone::ipc::{HelperResponse, run_helper_process};

#[test]
#[ignore = "opens a real window; needs a human"]
fn helper_window_closes_as_cancelled() {
    let attempt = LoginAttempt::new();
    let resp = run_helper_process(Path::new(env!("CARGO_BIN_EXE_lodestone")), &attempt.request);
    eprintln!("helper replied: {resp:?}");
    assert!(matches!(resp, HelperResponse::Cancelled));
}
