//! One interactive login attempt: generates the per-attempt `state`/`nonce`/
//! PKCE values, and turns the helper's captured redirects into a verified
//! account, with every check that the sign-in needs.

use std::fmt;

use super::api::{AuthApi, Character, TokenSet};
use super::callback::{parse_consent_callback, parse_launcher_callback};
use super::consts::{CONSENT_CLIENT_ID, LAUNCHER_CLIENT_ID};
use super::idtoken::{JwksSource, verify_id_token};
use super::pkce::{Pkce, random_token};
use super::urls::{consent_auth_url, launcher_auth_url};
use super::{AuthError, Stage};
use crate::ipc::{HelperRequest, HelperResponse, sanitize_host};
use crate::secret::Secret;

/// A signed-in Jagex account, ready to store.
pub struct NewAccount {
    pub sub: String,
    pub nickname: String,
    pub refresh_token: Option<Secret>,
    pub session_id: Secret,
    pub characters: Vec<Character>,
}

impl fmt::Debug for NewAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewAccount")
            .field("sub", &self.sub)
            .field("nickname", &self.nickname)
            .field("characters", &self.characters)
            .finish_non_exhaustive()
    }
}

/// Per-attempt secrets. Created fresh for every login; never reused.
pub struct LoginAttempt {
    pub request: HelperRequest,
    state1: String,
    state2: String,
    nonce: String,
    pkce: Pkce,
}

impl LoginAttempt {
    pub fn new() -> LoginAttempt {
        let state1 = random_token(32);
        let state2 = random_token(32);
        let nonce = random_token(32);
        let pkce = Pkce::generate();
        let request = HelperRequest {
            launcher_auth_url: launcher_auth_url(&pkce.challenge, &state1).into(),
            consent_auth_url: consent_auth_url(&state2, &nonce).into(),
        };
        LoginAttempt {
            request,
            state1,
            state2,
            nonce,
            pkce,
        }
    }

    /// Validates the helper's captured redirects and completes the login.
    /// Every browser-side check (both states, the consent ID token and its
    /// nonce) passes before any network call, so a forged or replayed
    /// callback never reaches the token or session endpoints. If anything
    /// fails after the code exchange, the new tokens are revoked.
    pub fn finish(
        self,
        resp: HelperResponse,
        api: &dyn AuthApi,
        jwks: &dyn JwksSource,
        now: i64,
    ) -> Result<NewAccount, AuthError> {
        let (launcher_callback, consent_callback) = match resp {
            HelperResponse::Captured {
                launcher_callback,
                consent_callback,
            } => (launcher_callback, consent_callback),
            HelperResponse::Cancelled => return Err(AuthError::Cancelled),
            HelperResponse::BlockedHost { host } => {
                return Err(match sanitize_host(&host) {
                    Some(host) => AuthError::BlockedHost(host),
                    None => AuthError::Helper("it named no host".into()),
                });
            }
            HelperResponse::Failed { reason } => return Err(AuthError::Helper(reason)),
        };

        // Browser-side checks, all offline: both states, then a fully
        // verified consent ID token bound to our nonce.
        let launcher = parse_launcher_callback(launcher_callback.expose())?;
        check_state(launcher.state.as_deref(), &self.state1, Stage::Launcher)?;
        let consent = parse_consent_callback(consent_callback.expose())?;
        check_state(consent.state.as_deref(), &self.state2, Stage::Consent)?;
        let claims = verify_id_token(
            consent.id_token.expose(),
            CONSENT_CLIENT_ID,
            Some(&self.nonce),
            jwks,
            now,
        )?;

        let tokens = api.exchange_code(&launcher.code, &self.pkce.verifier)?;
        let (session_id, characters) =
            match after_exchange(&tokens, &claims.sub, &consent.id_token, api, jwks, now) {
                Ok(v) => v,
                Err(e) => {
                    // Best effort: a failed revoke must not mask the real error.
                    let token = tokens
                        .refresh_token
                        .as_ref()
                        .unwrap_or(&tokens.access_token);
                    let _ = api.revoke(token);
                    return Err(e);
                }
            };

        Ok(NewAccount {
            sub: claims.sub,
            nickname: claims
                .nickname
                .unwrap_or_else(|| DEFAULT_NICKNAME.to_owned()),
            refresh_token: tokens.refresh_token,
            session_id,
            characters,
        })
    }
}

/// Everything after the code exchange: the launcher ID token must be present,
/// valid and for the same account; then the game session and characters.
fn after_exchange(
    tokens: &TokenSet,
    consent_sub: &str,
    consent_id_token: &Secret,
    api: &dyn AuthApi,
    jwks: &dyn JwksSource,
    now: i64,
) -> Result<(Secret, Vec<Character>), AuthError> {
    let launcher_id_token = tokens
        .id_token
        .as_ref()
        .ok_or(AuthError::MissingField("id_token"))?;
    let launcher_claims = verify_id_token(
        launcher_id_token.expose(),
        LAUNCHER_CLIENT_ID,
        None,
        jwks,
        now,
    )?;
    if launcher_claims.sub != consent_sub {
        return Err(AuthError::SubjectMismatch);
    }
    let session_id = api.create_session(consent_id_token)?;
    let characters = api.list_characters(&session_id)?;
    Ok((session_id, characters))
}

const DEFAULT_NICKNAME: &str = "Jagex account";

/// The callback's `state` must be present and exactly the one we sent.
fn check_state(got: Option<&str>, expected: &str, stage: Stage) -> Result<(), AuthError> {
    match got {
        Some(s) if s == expected => Ok(()),
        _ => Err(AuthError::StateMismatch { stage }),
    }
}

impl Default for LoginAttempt {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use jsonwebtoken::Algorithm::RS256;
    use serde_json::{Value, json};

    use super::*;
    use crate::auth::Stage;
    use crate::auth::consts::{CONSENT_CLIENT_ID, LAUNCHER_CLIENT_ID, LAUNCHER_REDIRECT};
    use crate::auth::test_support::{FAKE_SESSION_ID, FakeApi, StaticJwks, sign};

    const NOW: i64 = 1500;

    fn claims(sub: &str, aud: &str, nonce: Option<&str>) -> Value {
        let mut c = json!({"sub":sub,"nickname":"Main","aud":aud,
                           "iss":"https://account.jagex.com/","exp":2000,"iat":1000});
        if let Some(n) = nonce {
            c["nonce"] = json!(n);
        }
        c
    }

    fn consent_token(a: &LoginAttempt) -> String {
        sign(
            claims("u1", CONSENT_CLIENT_ID, Some(&a.nonce)),
            "test-1",
            RS256,
        )
    }

    fn launcher_token(sub: &str) -> String {
        sign(claims(sub, LAUNCHER_CLIENT_ID, None), "test-1", RS256)
    }

    fn launcher_cb(state: Option<&str>) -> String {
        match state {
            Some(s) => format!("{LAUNCHER_REDIRECT}?code=C1&state={s}"),
            None => format!("{LAUNCHER_REDIRECT}?code=C1"),
        }
    }

    fn consent_cb(token: &str, state: Option<&str>) -> String {
        match state {
            Some(s) => format!("http://localhost#id_token={token}&state={s}"),
            None => format!("http://localhost#id_token={token}"),
        }
    }

    fn captured(launcher: String, consent: String) -> HelperResponse {
        HelperResponse::Captured {
            launcher_callback: Secret::new(launcher),
            consent_callback: Secret::new(consent),
        }
    }

    /// Callbacks with the attempt's own states and a valid consent token.
    fn good_response(a: &LoginAttempt) -> HelperResponse {
        captured(
            launcher_cb(Some(&a.state1)),
            consent_cb(&consent_token(a), Some(&a.state2)),
        )
    }

    fn run(a: LoginAttempt, resp: HelperResponse, api: &FakeApi) -> Result<NewAccount, AuthError> {
        a.finish(resp, api, &StaticJwks::fixture(), NOW)
    }

    #[test]
    fn new_attempt_has_fresh_distinct_values_in_its_urls() {
        let a = LoginAttempt::new();
        let b = LoginAttempt::new();
        for v in [&a.state1, &a.state2, &a.nonce] {
            assert_eq!(v.len(), 43, "32 random bytes, base64url");
        }
        assert_ne!(a.state1, a.state2);
        assert_ne!(a.state1, b.state1);
        assert_ne!(a.nonce, b.nonce);
        let launcher = url::Url::parse(&a.request.launcher_auth_url).unwrap();
        let consent = url::Url::parse(&a.request.consent_auth_url).unwrap();
        let q = |u: &url::Url, k: &str| {
            u.query_pairs()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.into_owned())
        };
        assert_eq!(q(&launcher, "state").as_ref(), Some(&a.state1));
        assert_eq!(
            q(&launcher, "code_challenge"),
            Some(a.pkce.challenge.clone())
        );
        assert_eq!(q(&consent, "state").as_ref(), Some(&a.state2));
        assert_eq!(q(&consent, "nonce").as_ref(), Some(&a.nonce));
    }

    #[test]
    fn happy_path_builds_account() {
        let a = LoginAttempt::new();
        let verifier = a.pkce.verifier.expose().to_owned();
        let consent = consent_token(&a);
        let resp = captured(
            launcher_cb(Some(&a.state1)),
            consent_cb(&consent, Some(&a.state2)),
        );
        let api = FakeApi::new(Some(launcher_token("u1")));
        let acct = run(a, resp, &api).unwrap();
        assert_eq!(acct.sub, "u1");
        assert_eq!(acct.nickname, "Main");
        assert_eq!(acct.characters.len(), 2);
        assert_eq!(acct.session_id.expose(), FAKE_SESSION_ID);
        assert_eq!(acct.refresh_token.as_ref().unwrap().expose(), "refresh");
        assert_eq!(
            api.calls(),
            ["exchange_code", "create_session", "list_characters"]
        );
        assert_eq!(api.exchanged(), Some(("C1".to_owned(), verifier)));
        assert_eq!(api.session_id_token(), Some(consent));
        assert!(api.revoked().is_empty());
    }

    /// The call log for a failure after a successful exchange: the refresh
    /// token is revoked and nothing after the failing step runs.
    fn assert_revoked_after(api: &FakeApi, calls: &[&str], token: &str) {
        assert_eq!(api.calls(), calls);
        assert_eq!(api.revoked(), [token]);
    }

    #[test]
    fn missing_launcher_id_token_is_rejected_and_revoked() {
        let a = LoginAttempt::new();
        let resp = good_response(&a);
        let api = FakeApi::new(None);
        assert!(matches!(
            run(a, resp, &api),
            Err(AuthError::MissingField("id_token"))
        ));
        assert_revoked_after(&api, &["exchange_code", "revoke"], "refresh");
    }

    #[test]
    fn revokes_access_token_when_no_refresh_token() {
        let a = LoginAttempt::new();
        let resp = good_response(&a);
        let mut api = FakeApi::new(Some(launcher_token("u2")));
        api.refresh_token = None;
        assert!(matches!(
            run(a, resp, &api),
            Err(AuthError::SubjectMismatch)
        ));
        assert_revoked_after(&api, &["exchange_code", "revoke"], "access");
    }

    #[test]
    fn create_session_failure_revokes() {
        let a = LoginAttempt::new();
        let resp = good_response(&a);
        let mut api = FakeApi::new(Some(launcher_token("u1")));
        api.fail_create_session = true;
        assert!(matches!(
            run(a, resp, &api),
            Err(AuthError::Http { status: 401, .. })
        ));
        assert_revoked_after(
            &api,
            &["exchange_code", "create_session", "revoke"],
            "refresh",
        );
    }

    #[test]
    fn nickname_defaults_when_claim_missing() {
        let a = LoginAttempt::new();
        let mut c = claims("u1", CONSENT_CLIENT_ID, Some(&a.nonce));
        c.as_object_mut().unwrap().remove("nickname");
        let resp = captured(
            launcher_cb(Some(&a.state1)),
            consent_cb(&sign(c, "test-1", RS256), Some(&a.state2)),
        );
        let api = FakeApi::new(Some(launcher_token("u1")));
        assert_eq!(run(a, resp, &api).unwrap().nickname, "Jagex account");
    }

    #[test]
    fn launcher_state_missing_is_rejected() {
        let a = LoginAttempt::new();
        let resp = captured(
            launcher_cb(None),
            consent_cb(&consent_token(&a), Some(&a.state2)),
        );
        let api = FakeApi::new(None);
        assert!(matches!(
            run(a, resp, &api),
            Err(AuthError::StateMismatch {
                stage: Stage::Launcher
            })
        ));
        assert!(api.calls().is_empty());
    }

    #[test]
    fn launcher_state_wrong_is_rejected() {
        let wrongs: [fn(&LoginAttempt) -> String; 4] = [
            |_| "wrong".into(),
            |_| String::new(),
            // The stage-2 state must not be accepted on stage 1.
            |a| a.state2.clone(),
            |a| format!("{}x", a.state1),
        ];
        for wrong in wrongs {
            let a = LoginAttempt::new();
            let resp = captured(
                launcher_cb(Some(&wrong(&a))),
                consent_cb(&consent_token(&a), Some(&a.state2)),
            );
            let api = FakeApi::new(None);
            assert!(matches!(
                run(a, resp, &api),
                Err(AuthError::StateMismatch {
                    stage: Stage::Launcher
                })
            ));
            assert!(api.calls().is_empty());
        }
    }

    #[test]
    fn consent_state_missing_or_wrong_is_rejected() {
        let wrongs: [fn(&LoginAttempt) -> Option<String>; 4] = [
            |_| None,
            |_| Some("wrong".into()),
            |_| Some(String::new()),
            // The stage-1 state must not be accepted on stage 2.
            |a| Some(a.state1.clone()),
        ];
        for wrong in wrongs {
            let a = LoginAttempt::new();
            let resp = captured(
                launcher_cb(Some(&a.state1)),
                consent_cb(&consent_token(&a), wrong(&a).as_deref()),
            );
            let api = FakeApi::new(None);
            assert!(matches!(
                run(a, resp, &api),
                Err(AuthError::StateMismatch {
                    stage: Stage::Consent
                })
            ));
            assert!(api.calls().is_empty(), "no network before checks pass");
        }
    }

    #[test]
    fn nonce_mismatch_is_rejected() {
        for nonce in [Some("other"), None] {
            let a = LoginAttempt::new();
            let token = sign(claims("u1", CONSENT_CLIENT_ID, nonce), "test-1", RS256);
            let resp = captured(
                launcher_cb(Some(&a.state1)),
                consent_cb(&token, Some(&a.state2)),
            );
            let api = FakeApi::new(None);
            assert!(matches!(run(a, resp, &api), Err(AuthError::NonceMismatch)));
            assert!(api.calls().is_empty(), "no network before checks pass");
        }
    }

    #[test]
    fn consent_token_for_launcher_client_is_rejected() {
        let a = LoginAttempt::new();
        let token = sign(
            claims("u1", LAUNCHER_CLIENT_ID, Some(&a.nonce)),
            "test-1",
            RS256,
        );
        let resp = captured(
            launcher_cb(Some(&a.state1)),
            consent_cb(&token, Some(&a.state2)),
        );
        let api = FakeApi::new(None);
        assert!(matches!(
            run(a, resp, &api),
            Err(AuthError::InvalidIdToken(_))
        ));
        assert!(api.calls().is_empty(), "no network before checks pass");
    }

    #[test]
    fn launcher_id_token_is_verified() {
        // Wrong audience (the consent client) and a forged signature.
        let forged = {
            let t = launcher_token("u1");
            let (head, _) = t.rsplit_once('.').unwrap();
            format!("{head}.AAAA")
        };
        for bad in [
            sign(claims("u1", CONSENT_CLIENT_ID, None), "test-1", RS256),
            forged,
        ] {
            let a = LoginAttempt::new();
            let resp = good_response(&a);
            let api = FakeApi::new(Some(bad));
            assert!(matches!(
                run(a, resp, &api),
                Err(AuthError::InvalidIdToken(_))
            ));
            assert_revoked_after(&api, &["exchange_code", "revoke"], "refresh");
        }
    }

    #[test]
    fn launcher_and_consent_subjects_must_match() {
        let a = LoginAttempt::new();
        let resp = good_response(&a);
        let api = FakeApi::new(Some(launcher_token("u2")));
        assert!(matches!(
            run(a, resp, &api),
            Err(AuthError::SubjectMismatch)
        ));
        assert_revoked_after(&api, &["exchange_code", "revoke"], "refresh");
    }

    #[test]
    fn cancelled_and_failed_pass_through() {
        let api = FakeApi::new(None);
        assert!(matches!(
            run(LoginAttempt::new(), HelperResponse::Cancelled, &api),
            Err(AuthError::Cancelled)
        ));
        let blocked = HelperResponse::BlockedHost {
            host: "a.example/?code=\n1".into(),
        };
        match run(LoginAttempt::new(), blocked, &api) {
            Err(AuthError::BlockedHost(host)) => assert_eq!(host, "a.examplecode1"),
            other => panic!("expected BlockedHost, got {other:?}"),
        }
        let failed = HelperResponse::Failed {
            reason: "boom".into(),
        };
        match run(LoginAttempt::new(), failed, &api) {
            Err(AuthError::Helper(r)) => assert_eq!(r, "boom"),
            other => panic!("expected Helper(\"boom\"), got {other:?}"),
        }
        assert!(api.calls().is_empty());
    }

    #[test]
    fn helper_response_debug_redacts() {
        let a = LoginAttempt::new();
        let resp = good_response(&a);
        let dbg = format!("{resp:?}");
        assert!(!dbg.contains("code="));
        assert!(!dbg.contains("id_token="));
        assert!(!dbg.contains(&a.state1));
    }

    #[test]
    fn new_account_debug_redacts() {
        let acct = NewAccount {
            sub: "u1".into(),
            nickname: "Main".into(),
            refresh_token: Some(Secret::new("refresh-secret")),
            session_id: Secret::new("session-secret"),
            characters: vec![],
        };
        let dbg = format!("{acct:?}");
        assert!(!dbg.contains("refresh-secret"));
        assert!(!dbg.contains("session-secret"));
    }
}
