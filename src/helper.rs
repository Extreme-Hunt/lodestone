//! `lodestone --login-helper`: the short-lived login window process.
//!
//! Protocol: read exactly one `HelperRequest` JSON line from stdin, run the
//! two-stage browser login, write exactly one `HelperResponse` JSON line to
//! stdout, exit 0. Nothing else is ever written to stdout. Debug output
//! (`LODESTONE_DEBUG=1`) goes to stderr and contains hosts only, never URLs.

use std::io::{self, BufRead, Read, Write};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use tao::dpi::{LogicalSize, PhysicalPosition};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, Window, WindowBuilder};
use url::Url;
use wry::{NewWindowResponse, WebViewBuilder};
use zeroize::Zeroizing;

use crate::auth::callback::{NavDecision, Stage, classify_navigation};
use crate::ipc::{HelperRequest, HelperResponse, blocked_host_reason, sanitize_host};
use crate::platform::login;
use crate::secret::Secret;

const MAX_REQUEST_BYTES: u64 = 64 * 1024;
const WINDOW_TITLE: &str = "Sign in to Jagex";
const WINDOW_SIZE: LogicalSize<f64> = LogicalSize::new(500.0, 800.0);

/// Login progress, shared between the navigation handler and the event loop.
/// `DONE` blocks every navigation once both callbacks are captured.
const LAUNCHER: u8 = 0;
const CONSENT: u8 = 1;
const DONE: u8 = 2;

/// A captured redirect URL, sent from the navigation handler to the event loop.
enum UserEvent {
    LauncherCaptured(Secret),
    ConsentCaptured(Secret),
}

/// Entry point for `lodestone --login-helper`. Writes exactly one
/// `HelperResponse` line to stdout and exits 0. If it panics or cannot
/// serialize the response, it exits without writing a line (non-zero), and
/// the parent's `run_helper_process` maps that to `Failed`.
pub fn run() -> ! {
    login::watch_parent();
    let req = match read_request() {
        Ok(req) => req,
        Err(reason) => respond(HelperResponse::Failed {
            reason: reason.into(),
        }),
    };
    match run_window(req) {
        Err(reason) => respond(HelperResponse::Failed { reason }),
    }
}

/// Which error it is, with Windows's number for it. Not its text: that can
/// quote the address, and with it the sign-in.
fn kind_of(e: &wry::Error) -> String {
    let text = format!("{e:?}");
    let kind = text.split(['(', '{', ' ']).next().unwrap_or_default();
    let code = text
        .split_once("HRESULT(")
        .and_then(|(_, rest)| rest.split_once(')'));
    let code = code.map_or(String::new(), |(code, _)| format!(" {code}"));
    format!("{kind}{code}")
}

/// Writes the single response line and exits. Never returns.
fn respond(resp: HelperResponse) -> ! {
    let json = match serde_json::to_string(&resp) {
        Ok(json) => Zeroizing::new(json),
        Err(_) => std::process::exit(1),
    };
    drop(resp);
    // Two writes, so the secret-bearing JSON is never reallocated to append
    // the newline (which would leave an unzeroized copy behind).
    let mut out = io::stdout().lock();
    let ok = out
        .write_all(json.as_bytes())
        .and_then(|()| out.write_all(b"\n"))
        .and_then(|()| out.flush());
    std::process::exit(if ok.is_ok() { 0 } else { 1 });
}

fn read_request() -> Result<HelperRequest, &'static str> {
    let mut line = String::new();
    io::stdin()
        .lock()
        .take(MAX_REQUEST_BYTES)
        .read_line(&mut line)
        .map_err(|_| "could not read the login request")?;
    if !line.ends_with('\n') {
        return Err("login request was truncated or too large");
    }
    serde_json::from_str(&line).map_err(|_| "login request was malformed")
}

fn stage_of(value: u8) -> Option<Stage> {
    match value {
        LAUNCHER => Some(Stage::Launcher),
        CONSENT => Some(Stage::Consent),
        _ => None,
    }
}

/// Lodestone's own icon, so the window is recognisable in the taskbar.
fn window_icon() -> Option<Icon> {
    let icon = crate::ui::app_icon()?;
    Icon::from_rgba(icon.rgba, icon.width, icon.height).ok()
}

/// The reply when the window closes (or the app quits) before sign-in
/// completes: `Cancelled`, unless a host outside the allowlist was blocked,
/// in which case the user learns which one (no silent dead end).
fn closed_response(blocked_host: Option<String>) -> HelperResponse {
    match blocked_host {
        Some(host) => HelperResponse::Failed {
            reason: blocked_host_reason(&host),
        },
        None => HelperResponse::Cancelled,
    }
}

/// Records a blocked host (sanitised) if none was recorded yet; returns the
/// sanitised host for debug output.
fn note_blocked_host(first: &mut Option<String>, host: &str) -> Option<String> {
    let host = sanitize_host(host)?;
    first.get_or_insert_with(|| host.clone());
    Some(host)
}

fn center(window: &Window) {
    let Some(monitor) = window
        .current_monitor()
        .or_else(|| window.primary_monitor())
    else {
        return;
    };
    let (screen, origin, size) = (monitor.size(), monitor.position(), window.outer_size());
    let x = origin.x + (i64::from(screen.width) - i64::from(size.width)).max(0) as i32 / 2;
    let y = origin.y + (i64::from(screen.height) - i64::from(size.height)).max(0) as i32 / 2;
    window.set_outer_position(PhysicalPosition::new(x, y));
}

/// Runs the login window. Only returns on a setup error; every other outcome
/// ends the process through `respond`.
fn run_window(req: HelperRequest) -> Result<std::convert::Infallible, String> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let menu = login::install_menu()?;

    let window = WindowBuilder::new()
        .with_title(WINDOW_TITLE)
        .with_inner_size(WINDOW_SIZE)
        .with_resizable(true)
        .with_visible(false)
        .with_window_icon(window_icon())
        .build(&event_loop)
        .map_err(|_| "could not open the login window")?;
    center(&window);
    window.set_visible(true);

    let stage = Arc::new(AtomicU8::new(LAUNCHER));
    let debug = crate::debug_enabled();
    let handler_stage = Arc::clone(&stage);
    let proxy = event_loop.create_proxy();
    let blocked_host: Arc<Mutex<Option<String>>> = Arc::default();
    let handler_blocked_host = Arc::clone(&blocked_host);
    let navigation_handler = move |url: String| -> bool {
        let current = handler_stage.load(Ordering::SeqCst);
        let Some(stage) = stage_of(current) else {
            return false;
        };
        match classify_navigation(&url, stage) {
            NavDecision::Allow => {
                // Host only: the full URL may carry codes or tokens.
                // `about:blank`/`about:srcdoc` have no host and are not logged.
                if debug
                    && let Ok(u) = Url::parse(&url)
                    && let Some(host) = u.host_str()
                {
                    eprintln!("allowed host: {host}");
                }
                true
            }
            NavDecision::Block => false,
            NavDecision::BlockHost(host) => {
                let mut first = handler_blocked_host
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                // Host only, sanitised: never the URL.
                if let Some(host) = note_blocked_host(&mut first, &host)
                    && debug
                {
                    eprintln!("blocked host: {host}");
                }
                false
            }
            NavDecision::Capture => {
                // Advance the stage here, synchronously, so a second redirect
                // racing the event loop can never be captured twice.
                let next = if stage == Stage::Launcher {
                    CONSENT
                } else {
                    DONE
                };
                if handler_stage
                    .compare_exchange(current, next, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
                {
                    let url = Secret::new(url);
                    let event = match stage {
                        Stage::Launcher => UserEvent::LauncherCaptured(url),
                        Stage::Consent => UserEvent::ConsentCaptured(url),
                    };
                    // A closed loop means the process is already exiting.
                    let _ = proxy.send_event(event);
                }
                false
            }
        }
    };

    let mut context = login::web_context();
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(&req.launcher_auth_url)
        .with_incognito(true)
        .with_devtools(false)
        .with_navigation_handler(navigation_handler)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny);
    let webview = login::build(builder, &window)
        .map_err(|e| format!("could not create the login webview: {}", kind_of(&e)))?;

    let consent_auth_url = req.consent_auth_url;
    let mut launcher_callback: Option<Secret> = None;
    let closed = move || {
        let host = blocked_host
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        respond(closed_response(host))
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        // Keep the menu alive for the lifetime of the loop.
        let _ = &menu;
        match event {
            Event::UserEvent(UserEvent::LauncherCaptured(url)) => {
                launcher_callback = Some(url);
                if webview.load_url(&consent_auth_url).is_err() {
                    respond(HelperResponse::Failed {
                        reason: "could not load the consent page".into(),
                    });
                }
            }
            Event::UserEvent(UserEvent::ConsentCaptured(consent_callback)) => {
                match launcher_callback.take() {
                    Some(launcher_callback) => respond(HelperResponse::Captured {
                        launcher_callback,
                        consent_callback,
                    }),
                    None => respond(HelperResponse::Failed {
                        reason: "consent redirect arrived before the launcher redirect".into(),
                    }),
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => closed(),
            // ⌘Q / app menu Quit terminates NSApp, which ends the loop here.
            Event::LoopDestroyed => closed(),
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_without_a_blocked_host_is_cancelled() {
        assert!(matches!(closed_response(None), HelperResponse::Cancelled));
    }

    #[test]
    fn closing_after_a_blocked_host_names_it() {
        match closed_response(Some("www.jagex.com".into())) {
            HelperResponse::Failed { reason } => assert_eq!(
                reason,
                "The sign-in page needed www.jagex.com, which Lodestone doesn't allow yet"
            ),
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn an_error_of_the_webview_is_named_without_its_text() {
        let secret = "https://a.example/?state=SEKRIT".to_owned();
        let e = wry::Error::RpcScriptError(secret, String::new());
        assert_eq!(kind_of(&e), "RpcScriptError");
    }

    #[test]
    fn only_the_first_blocked_host_is_kept_and_it_is_sanitised() {
        let mut first = None;
        assert_eq!(note_blocked_host(&mut first, " /\n"), None);
        assert_eq!(first, None);
        assert_eq!(
            note_blocked_host(&mut first, "evil.example\n").as_deref(),
            Some("evil.example")
        );
        assert_eq!(
            note_blocked_host(&mut first, "other.example").as_deref(),
            Some("other.example")
        );
        assert_eq!(first.as_deref(), Some("evil.example"));
        let mut long = None;
        note_blocked_host(&mut long, &"a".repeat(1000));
        assert_eq!(long.unwrap().len(), 253);
    }
}
