//! Jagex HTTP API: token exchange/refresh/revoke, game sessions, characters.
//!
//! Errors never carry response bodies; secrets are `Secret` from the moment
//! they are parsed.

use serde::{Deserialize, Serialize};
use ureq::Agent;
use ureq::http::Response;
use url::Url;

use super::AuthError;
use super::consts::{
    ACCOUNTS_URL, LAUNCHER_CLIENT_ID, LAUNCHER_REDIRECT, REVOKE_URL, SESSIONS_URL, TOKEN_URL,
};
use crate::log;
use crate::secret::Secret;

/// Largest response body accepted from any Jagex endpoint.
const BODY_LIMIT: u64 = 1 << 20;

/// Tokens returned by the token endpoint.
pub struct TokenSet {
    pub access_token: Secret,
    pub refresh_token: Option<Secret>,
    pub id_token: Option<Secret>,
    pub expires_in: Option<u64>,
}

impl std::fmt::Debug for TokenSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenSet")
            .field("expires_in", &self.expires_in)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Character {
    pub account_id: String,
    /// Empty for a character that has no name yet.
    pub display_name: String,
}

impl Character {
    /// What to call it on screen.
    pub fn name(&self) -> &str {
        match self.display_name.trim() {
            "" => "New character",
            name => name,
        }
    }
}

pub trait AuthApi: Send + Sync {
    fn exchange_code(&self, code: &Secret, verifier: &Secret) -> Result<TokenSet, AuthError>;
    fn refresh(&self, refresh_token: &Secret) -> Result<TokenSet, AuthError>;
    fn revoke(&self, token: &Secret) -> Result<(), AuthError>;
    fn create_session(&self, id_token: &Secret) -> Result<Secret, AuthError>;
    fn list_characters(&self, session_id: &Secret) -> Result<Vec<Character>, AuthError>;
}

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub token: Url,
    pub revoke: Url,
    pub sessions: Url,
    pub accounts: Url,
}

impl Endpoints {
    pub fn jagex() -> Self {
        let parse = |s: &str| Url::parse(s).expect("constant URL is valid");
        Self {
            token: parse(TOKEN_URL),
            revoke: parse(REVOKE_URL),
            sessions: parse(SESSIONS_URL),
            accounts: parse(ACCOUNTS_URL),
        }
    }
}

pub struct HttpAuthApi {
    agent: Agent,
    ep: Endpoints,
}

impl HttpAuthApi {
    pub fn new(agent: Agent, ep: Endpoints) -> Self {
        // Plain HTTP is only ever allowed for the localhost mock in tests.
        #[cfg(not(test))]
        for url in [&ep.token, &ep.revoke, &ep.sessions, &ep.accounts] {
            assert_eq!(url.scheme(), "https", "Jagex endpoints must be HTTPS");
        }
        Self { agent, ep }
    }

    fn token_request(&self, form: &[(&str, &str)]) -> Result<TokenSet, AuthError> {
        let resp = self
            .agent
            .post(self.ep.token.as_str())
            .send_form(form.iter().copied());
        let mut resp = check("token request", resp)?;
        #[derive(Deserialize)]
        struct Raw {
            access_token: Option<Secret>,
            refresh_token: Option<Secret>,
            id_token: Option<Secret>,
            expires_in: Option<u64>,
        }
        let raw: Raw = read_json(&mut resp, "access_token")?;
        Ok(TokenSet {
            access_token: raw
                .access_token
                .ok_or(AuthError::MissingField("access_token"))?,
            refresh_token: raw.refresh_token,
            id_token: raw.id_token,
            expires_in: raw.expires_in,
        })
    }
}

/// Maps a transport failure to `Offline` and a non-2xx status to `Http`.
fn check(
    what: &'static str,
    resp: Result<Response<ureq::Body>, ureq::Error>,
) -> Result<Response<ureq::Body>, AuthError> {
    let resp = resp.map_err(|e| {
        log::note(what, &e);
        AuthError::Offline
    })?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        log::note(what, &format_args!("HTTP {status}"));
        return Err(AuthError::Http { what, status });
    }
    Ok(resp)
}

/// Reads a size-capped JSON body. A body that cannot be read is `Offline`; one
/// that does not parse is reported as a missing `field`.
fn read_json<T: serde::de::DeserializeOwned>(
    resp: &mut Response<ureq::Body>,
    field: &'static str,
) -> Result<T, AuthError> {
    let bytes = resp
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_vec()
        .map_err(|_| AuthError::Offline)?;
    serde_json::from_slice(&bytes).map_err(|_| AuthError::MissingField(field))
}

impl AuthApi for HttpAuthApi {
    fn exchange_code(&self, code: &Secret, verifier: &Secret) -> Result<TokenSet, AuthError> {
        self.token_request(&[
            ("grant_type", "authorization_code"),
            ("client_id", LAUNCHER_CLIENT_ID),
            ("code", code.expose()),
            ("redirect_uri", LAUNCHER_REDIRECT),
            ("code_verifier", verifier.expose()),
        ])
    }

    fn refresh(&self, refresh_token: &Secret) -> Result<TokenSet, AuthError> {
        self.token_request(&[
            ("grant_type", "refresh_token"),
            ("client_id", LAUNCHER_CLIENT_ID),
            ("refresh_token", refresh_token.expose()),
        ])
    }

    fn revoke(&self, token: &Secret) -> Result<(), AuthError> {
        let resp = self
            .agent
            .post(self.ep.revoke.as_str())
            .send_form([("token", token.expose()), ("client_id", LAUNCHER_CLIENT_ID)]);
        check("token revocation", resp).map(drop)
    }

    fn create_session(&self, id_token: &Secret) -> Result<Secret, AuthError> {
        #[derive(Serialize)]
        struct Req<'a> {
            #[serde(rename = "idToken")]
            id_token: &'a str,
        }
        #[derive(Deserialize)]
        struct Raw {
            #[serde(rename = "sessionId")]
            session_id: Option<Secret>,
        }
        let body = serde_json::to_vec(&Req {
            id_token: id_token.expose(),
        })
        .map_err(|_| AuthError::MissingField("idToken"))?;
        let resp = self
            .agent
            .post(self.ep.sessions.as_str())
            .header("Content-Type", "application/json")
            .send(&body);
        let mut resp = check("game session creation", resp)?;
        let raw: Raw = read_json(&mut resp, "sessionId")?;
        raw.session_id.ok_or(AuthError::MissingField("sessionId"))
    }

    fn list_characters(&self, session_id: &Secret) -> Result<Vec<Character>, AuthError> {
        #[derive(Deserialize)]
        struct Raw {
            #[serde(rename = "accountId")]
            account_id: Option<String>,
            #[serde(rename = "displayName")]
            display_name: Option<String>,
        }
        let resp = self
            .agent
            .get(self.ep.accounts.as_str())
            .header(
                "Authorization",
                format!("Bearer {}", session_id.expose()).as_str(),
            )
            .call();
        let mut resp = check("character listing", resp)?;
        let raw: Vec<Raw> = read_json(&mut resp, "accountId")?;
        raw.into_iter()
            .map(|r| {
                Ok(Character {
                    account_id: r.account_id.ok_or(AuthError::MissingField("accountId"))?,
                    // One without a name mustn't stop the others.
                    display_name: r.display_name.unwrap_or_default(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use httpmock::prelude::*;

    use super::*;

    /// Same settings as `http::agent()` but allowing the mock's plain HTTP.
    fn test_agent() -> Agent {
        Agent::config_builder()
            .https_only(false)
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .build()
            .into()
    }

    fn api_for(base: &str) -> HttpAuthApi {
        let u = |p: &str| Url::parse(&format!("{base}{p}")).unwrap();
        HttpAuthApi::new(
            test_agent(),
            Endpoints {
                token: u("/token"),
                revoke: u("/revoke"),
                sessions: u("/sessions"),
                accounts: u("/accounts"),
            },
        )
    }

    fn s(v: &str) -> Secret {
        Secret::new(v)
    }

    #[test]
    fn exchange_code_posts_exact_form_and_parses_tokens() {
        let server = MockServer::start();
        let m = server.mock(|when, then| {
            when.method(POST)
                .path("/token")
                .form_urlencoded_tuple("grant_type", "authorization_code")
                .form_urlencoded_tuple("client_id", LAUNCHER_CLIENT_ID)
                .form_urlencoded_tuple("code", "the-code")
                .form_urlencoded_tuple("redirect_uri", LAUNCHER_REDIRECT)
                .form_urlencoded_tuple("code_verifier", "the-verifier");
            then.status(200).json_body(serde_json::json!({
                "access_token":"A","refresh_token":"R","id_token":"I",
                "expires_in":3600,"token_type":"bearer","scope":"openid"
            }));
        });
        let t = api_for(&server.base_url())
            .exchange_code(&s("the-code"), &s("the-verifier"))
            .unwrap();
        m.assert();
        assert_eq!(t.access_token.expose(), "A");
        assert_eq!(t.refresh_token.unwrap().expose(), "R");
        assert_eq!(t.id_token.unwrap().expose(), "I");
        assert_eq!(t.expires_in, Some(3600));
    }

    #[test]
    fn missing_expires_in_is_accepted() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/token");
            then.status(200)
                .json_body(serde_json::json!({"access_token":"A"}));
        });
        let t = api_for(&server.base_url()).refresh(&s("R")).unwrap();
        assert_eq!(t.expires_in, None);
    }

    #[test]
    fn refresh_posts_refresh_grant() {
        let server = MockServer::start();
        let m = server.mock(|when, then| {
            when.method(POST)
                .path("/token")
                .form_urlencoded_tuple("grant_type", "refresh_token")
                .form_urlencoded_tuple("client_id", LAUNCHER_CLIENT_ID)
                .form_urlencoded_tuple("refresh_token", "R");
            then.status(200)
                .json_body(serde_json::json!({"access_token":"A2","expires_in":60}));
        });
        let t = api_for(&server.base_url()).refresh(&s("R")).unwrap();
        m.assert();
        assert_eq!(t.access_token.expose(), "A2");
        assert!(t.refresh_token.is_none() && t.id_token.is_none());
    }

    #[test]
    fn revoke_posts_token_and_client_id() {
        let server = MockServer::start();
        let m = server.mock(|when, then| {
            when.method(POST)
                .path("/revoke")
                .form_urlencoded_tuple("token", "R")
                .form_urlencoded_tuple("client_id", LAUNCHER_CLIENT_ID);
            then.status(200);
        });
        api_for(&server.base_url()).revoke(&s("R")).unwrap();
        m.assert();
    }

    #[test]
    fn create_session_sends_id_token_json() {
        let server = MockServer::start();
        let m = server.mock(|when, then| {
            when.method(POST)
                .path("/sessions")
                .header("content-type", "application/json")
                .json_body(serde_json::json!({"idToken":"I"}));
            then.status(200)
                .json_body(serde_json::json!({"sessionId":"S"}));
        });
        let sess = api_for(&server.base_url()).create_session(&s("I")).unwrap();
        m.assert();
        assert_eq!(sess.expose(), "S");
    }

    #[test]
    fn list_characters_uses_bearer_and_maps_fields() {
        let server = MockServer::start();
        let m = server.mock(|when, then| {
            when.method(GET)
                .path("/accounts")
                .header("authorization", "Bearer S");
            then.status(200).json_body(serde_json::json!(
                [{"accountId":"1","displayName":"Lone Pine"}]));
        });
        let chars = api_for(&server.base_url())
            .list_characters(&s("S"))
            .unwrap();
        m.assert();
        assert_eq!(
            chars,
            vec![Character {
                account_id: "1".into(),
                display_name: "Lone Pine".into()
            }]
        );
    }

    #[test]
    fn a_character_without_a_name_does_not_stop_the_others() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/accounts");
            then.status(200).json_body(serde_json::json!([
                {"accountId":"1","displayName":"Lone Pine"},
                {"accountId":"2","displayName":null},
                {"accountId":"3"},
                {"accountId":"4","displayName":""}]));
        });
        let characters = api_for(&server.base_url())
            .list_characters(&s("S"))
            .unwrap();
        let names: Vec<_> = characters.iter().map(Character::name).collect();
        let new = "New character";
        assert_eq!(names, ["Lone Pine", new, new, new]);
    }

    #[test]
    fn missing_fields_map_to_missing_field() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/sessions");
            then.status(200).json_body(serde_json::json!({}));
        });
        server.mock(|when, then| {
            when.path("/token");
            then.status(200)
                .json_body(serde_json::json!({"expires_in":1}));
        });
        let api = api_for(&server.base_url());
        assert!(matches!(
            api.create_session(&s("I")),
            Err(AuthError::MissingField("sessionId"))
        ));
        assert!(matches!(
            api.refresh(&s("R")),
            Err(AuthError::MissingField("access_token"))
        ));
    }

    #[test]
    fn status_401_maps_to_http_401() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/accounts");
            then.status(401);
        });
        let r = api_for(&server.base_url()).list_characters(&s("S"));
        assert!(
            matches!(r, Err(AuthError::Http { status: 401, .. })),
            "{r:?}"
        );
    }

    #[test]
    fn connection_refused_maps_to_offline() {
        let port = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let r = api_for(&format!("http://127.0.0.1:{port}")).list_characters(&s("S"));
        assert!(matches!(r, Err(AuthError::Offline)), "{r:?}");
    }

    #[test]
    fn errors_never_contain_body() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.any_request();
            then.status(500).body("SECRET-BODY");
        });
        let api = api_for(&server.base_url());
        let errs = [
            api.refresh(&s("R")).unwrap_err(),
            api.revoke(&s("R")).unwrap_err(),
            api.create_session(&s("I")).unwrap_err(),
            api.list_characters(&s("S")).unwrap_err(),
        ];
        for err in errs {
            assert!(matches!(err, AuthError::Http { status: 500, .. }));
            assert!(!format!("{err}").contains("SECRET-BODY"));
            assert!(!format!("{err:?}").contains("SECRET-BODY"));
        }
    }

    #[test]
    fn oversized_body_is_rejected() {
        let server = MockServer::start();
        server.mock(|when, then| {
            when.path("/accounts");
            then.status(200)
                .body("x".repeat((BODY_LIMIT as usize) + 10));
        });
        assert!(
            api_for(&server.base_url())
                .list_characters(&s("S"))
                .is_err()
        );
    }

    #[test]
    fn token_set_debug_hides_tokens() {
        let t = TokenSet {
            access_token: s("AAA"),
            refresh_token: Some(s("RRR")),
            id_token: None,
            expires_in: Some(1),
        };
        let d = format!("{t:?}");
        assert!(!d.contains("AAA") && !d.contains("RRR"));
    }
}
