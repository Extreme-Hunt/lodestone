//! Messages on the main process <-> login helper pipe (stdin/stdout JSON).
//!
//! Secrets cross this boundary only inside `Secret`, which serialises as a
//! plain string on the pipe but never shows up in `Debug` output.

use std::fmt;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::platform::login;
use crate::secret::Secret;

/// Sent by the main process: the two authorisation URLs to load, in order.
#[derive(Serialize, Deserialize, Debug)]
pub struct HelperRequest {
    pub launcher_auth_url: String,
    pub consent_auth_url: String,
}

/// The helper's single reply.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum HelperResponse {
    /// Both intercepted redirect URLs, verbatim. They carry the auth code and
    /// the ID token, so both are `Secret`.
    Captured {
        launcher_callback: Secret,
        consent_callback: Secret,
    },
    /// The user closed the window.
    Cancelled,
    /// The helper could not complete. `reason` must never contain a secret.
    Failed { reason: String },
}

impl fmt::Debug for HelperResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Captured { .. } => f.debug_struct("Captured").finish_non_exhaustive(),
            Self::Cancelled => f.write_str("Cancelled"),
            Self::Failed { reason } => f.debug_struct("Failed").field("reason", reason).finish(),
        }
    }
}

/// The one `Failed` reason the main process shows to the user: the login page
/// tried to load a host outside `LOGIN_ALLOWED_HOSTS` (spec §6.3). It carries a
/// host name only, never a URL; every other `Failed` reason stays hidden.
const BLOCKED_HOST_PREFIX: &str = "The sign-in page needed ";
const BLOCKED_HOST_SUFFIX: &str = ", which Lodestone doesn't allow yet";
/// The longest DNS name.
const MAX_HOST_LEN: usize = 253;

/// Characters a parsed host can show: DNS names, IPv4, and bracketed IPv6.
fn is_host_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']')
}

/// `host` reduced to host characters and capped in length, so it is safe to
/// print and show. `None` if nothing is left.
pub fn sanitize_host(host: &str) -> Option<String> {
    let clean: String = host
        .chars()
        .filter(|&c| is_host_char(c))
        .take(MAX_HOST_LEN)
        .collect();
    (!clean.is_empty()).then_some(clean)
}

/// The user-facing reason for a sign-in that stopped at a blocked host.
/// `host` must come from `sanitize_host`.
pub fn blocked_host_reason(host: &str) -> String {
    format!("{BLOCKED_HOST_PREFIX}{host}{BLOCKED_HOST_SUFFIX}")
}

/// The host in a reason made by `blocked_host_reason`, if `reason` is exactly
/// that shape with a sanitised host; `None` for any other text.
pub fn blocked_host_in(reason: &str) -> Option<&str> {
    let host = reason
        .strip_prefix(BLOCKED_HOST_PREFIX)?
        .strip_suffix(BLOCKED_HOST_SUFFIX)?;
    let valid = !host.is_empty() && host.len() <= MAX_HOST_LEN && host.chars().all(is_host_char);
    valid.then_some(host)
}

/// Upper bound on the helper's reply. A real `Captured` line is a few KiB.
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// Runs `exe --login-helper`, sends `req` on its stdin and returns its single
/// reply line. Blocks until the helper exits; there is deliberately no timeout,
/// because the user may take minutes to sign in.
///
/// Any protocol violation (no reply, extra output, non-zero exit, unparsable
/// JSON) becomes `Failed`. The reason never includes the helper's output, which
/// may contain secrets.
pub fn run_helper_process(exe: &Path, req: &HelperRequest) -> HelperResponse {
    match exchange(exe, req) {
        Ok(resp) => resp,
        Err(reason) => HelperResponse::Failed {
            reason: reason.into(),
        },
    }
}

fn exchange(exe: &Path, req: &HelperRequest) -> Result<HelperResponse, &'static str> {
    let mut line = serde_json::to_string(req).map_err(|_| "could not encode the login request")?;
    line.push('\n');

    let mut cmd = Command::new(exe);
    login::configure(&mut cmd);
    let mut child = cmd
        .arg("--login-helper")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|_| "could not start the login helper")?;
    // The helper waits for the request, so it is tied to us before it opens
    // anything. Held until this exchange is over.
    let Ok(_tie) = login::tie_to_us(&child) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("could not tie the login helper to Lodestone");
    };

    // Dropping stdin after the write closes the pipe, so the helper sees EOF.
    // A write error (helper already gone) is reported after the helper is reaped.
    let wrote = match child.stdin.take() {
        Some(mut stdin) => stdin.write_all(line.as_bytes()).is_ok(),
        None => false,
    };

    // Pre-sized so the buffer never reallocates and leaves unzeroized copies.
    let mut out = Zeroizing::new(Vec::with_capacity(MAX_RESPONSE_BYTES + 1));
    let read = match child.stdout.take() {
        Some(stdout) => stdout
            .take(MAX_RESPONSE_BYTES as u64 + 1)
            .read_to_end(&mut out)
            .is_ok(),
        None => false,
    };
    let oversized = out.len() > MAX_RESPONSE_BYTES;
    if oversized || !read {
        // The helper may be blocked writing into a pipe nobody reads.
        let _ = child.kill();
    }
    let status = child
        .wait()
        .map_err(|_| "could not wait for the login helper")?;

    if oversized {
        return Err("login helper reply was too large");
    }
    if !read {
        return Err("could not read the login helper reply");
    }
    if !wrote {
        return Err("could not send the request to the login helper");
    }
    if !status.success() {
        return Err("login helper exited with an error");
    }
    let body = out
        .strip_suffix(b"\n")
        .ok_or("login helper exited without a complete reply")?;
    if body.contains(&b'\n') {
        return Err("login helper wrote more than one line");
    }
    serde_json::from_slice(body).map_err(|_| "login helper reply was malformed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_response_round_trips_with_kind_tag() {
        let r = HelperResponse::Captured {
            launcher_callback: Secret::new("L"),
            consent_callback: Secret::new("C"),
        };
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(
            json,
            r#"{"kind":"Captured","launcher_callback":"L","consent_callback":"C"}"#
        );
        let back: HelperResponse = serde_json::from_str(&json).unwrap();
        assert!(matches!(back, HelperResponse::Captured { .. }));
        let c: HelperResponse = serde_json::from_str(r#"{"kind":"Cancelled"}"#).unwrap();
        assert!(matches!(c, HelperResponse::Cancelled));
    }

    #[test]
    fn sanitize_host_keeps_only_short_printable_host_text() {
        assert_eq!(
            sanitize_host("evil.example").as_deref(),
            Some("evil.example")
        );
        assert_eq!(sanitize_host("[::1]").as_deref(), Some("[::1]"));
        assert_eq!(
            sanitize_host("a b\n\u{1b}[31mc/d?e=f\u{e9}").as_deref(),
            Some("ab[31mcdef")
        );
        assert_eq!(sanitize_host(""), None);
        assert_eq!(sanitize_host(" /\n\u{e9}"), None);
        let long = "a".repeat(400);
        assert_eq!(sanitize_host(&long).unwrap().len(), MAX_HOST_LEN);
    }

    #[test]
    fn blocked_host_reason_round_trips_and_rejects_other_text() {
        let reason = blocked_host_reason("www.jagex.com");
        assert_eq!(
            reason,
            "The sign-in page needed www.jagex.com, which Lodestone doesn't allow yet"
        );
        assert_eq!(blocked_host_in(&reason), Some("www.jagex.com"));
        for other in [
            "could not load the consent page",
            "The sign-in page needed , which Lodestone doesn't allow yet",
            "The sign-in page needed https://x.example/?code=SECRET, which Lodestone doesn't allow yet",
            "The sign-in page needed a b, which Lodestone doesn't allow yet",
            "The sign-in page needed x.example, which Lodestone doesn't allow yet!",
            "Hi. The sign-in page needed x.example, which Lodestone doesn't allow yet",
        ] {
            assert_eq!(blocked_host_in(other), None, "{other}");
        }
        let too_long = blocked_host_reason(&"a".repeat(MAX_HOST_LEN + 1));
        assert_eq!(blocked_host_in(&too_long), None);
    }

    /// A helper that records its arguments and input, then prints `reply` and
    /// exits with `code`.
    fn fake_helper(dir: &tempfile::TempDir, reply: &str, code: i32) -> std::path::PathBuf {
        std::fs::write(dir.path().join("reply"), reply).unwrap();
        #[cfg(windows)]
        {
            let path = dir.path().join("fake-helper.cmd");
            let script = format!(
                "@echo off\r\n\
                 echo %*>\"%~dp0argv\"\r\n\
                 findstr \"^\" >\"%~dp0stdin\"\r\n\
                 type \"%~dp0reply\"\r\n\
                 exit /b {code}\r\n"
            );
            std::fs::write(&path, script).unwrap();
            path
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.path().join("fake-helper");
            let script = format!(
                "#!/bin/sh\ncd '{}'\necho \"$@\" >argv\ncat >stdin\ncat reply\nexit {code}\n",
                dir.path().display()
            );
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            path
        }
    }

    fn request() -> HelperRequest {
        HelperRequest {
            launcher_auth_url: "https://account.jagex.com/oauth2/auth?a=1".into(),
            consent_auth_url: "https://account.jagex.com/oauth2/auth?b=2".into(),
        }
    }

    fn assert_failed_without(resp: HelperResponse, needle: &str) {
        match resp {
            HelperResponse::Failed { reason } => assert!(!reason.contains(needle), "{reason}"),
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    const CANCELLED: &str = "{\"kind\":\"Cancelled\"}\n";

    #[test]
    fn returns_parsed_response() {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake_helper(&dir, CANCELLED, 0);
        assert!(matches!(
            run_helper_process(&exe, &request()),
            HelperResponse::Cancelled
        ));
    }

    #[test]
    fn anything_but_one_clean_reply_is_failed_without_echo() {
        let big = "SECRET".repeat(40_000);
        for (reply, code) in [
            ("SECRET garbage\n", 0),
            ("{\"kind\":\"Failed\",\"reason\":\"SECRET\"}\n", 2),
            ("", 3),
            ("", 0),
            ("{\"kind\":\"Cancelled\"}", 0),
            ("{\"kind\":\"Cancelled\"}\nSECRET more\n", 0),
            (&big, 0),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let exe = fake_helper(&dir, reply, code);
            assert_failed_without(run_helper_process(&exe, &request()), "SECRET");
        }
    }

    #[test]
    fn missing_executable_is_failed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("does-not-exist");
        assert_failed_without(run_helper_process(&exe, &request()), "SECRET");
    }

    #[test]
    fn helper_receives_request_on_stdin_not_argv() {
        let dir = tempfile::tempdir().unwrap();
        let exe = fake_helper(&dir, CANCELLED, 0);
        run_helper_process(&exe, &request());
        let read = |name| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("argv").trim_end(), "--login-helper");
        let got = read("stdin");
        assert_eq!(got.lines().count(), 1);
        let parsed: HelperRequest = serde_json::from_str(got.trim_end()).unwrap();
        assert_eq!(parsed.launcher_auth_url, request().launcher_auth_url);
        assert_eq!(parsed.consent_auth_url, request().consent_auth_url);
    }
}
