//! Test-only helpers shared by the auth tests: a fixture RSA key, a token
//! signer, a JWKS double that counts forced refreshes and an `AuthApi` double.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, EncodingKey, Header};

use super::AuthError;
use super::api::{AuthApi, Character, TokenSet};
use super::idtoken::JwksSource;
use crate::secret::Secret;

/// RSA-2048 private key used only by tests (kid `test-1` in `JWKS_JSON`).
pub(crate) const TEST_KEY_PEM: &[u8] = include_bytes!("../../tests/fixtures/jwt/test_key.pem");
/// The public half of `TEST_KEY_PEM` as SPKI PEM.
pub(crate) const TEST_PUB_PEM: &[u8] = include_bytes!("../../tests/fixtures/jwt/test_pub.pem");
/// The public half of `TEST_KEY_PEM` as a JWK set.
pub(crate) const JWKS_JSON: &str = include_str!("../../tests/fixtures/jwt/jwks.json");

/// RSA-1024 private key (too weak to accept) and its JWK set, also kid `test-1`.
pub(crate) const WEAK_KEY_PEM: &[u8] = include_bytes!("../../tests/fixtures/jwt/weak_key.pem");
pub(crate) const WEAK_JWKS_JSON: &str = include_str!("../../tests/fixtures/jwt/weak_jwks.json");

pub(crate) fn fixture_jwks() -> JwkSet {
    serde_json::from_str(JWKS_JSON).expect("fixture JWKS parses")
}

/// Signs `claims` with the fixture RSA key. `alg` must be an RSA algorithm.
pub(crate) fn sign(claims: serde_json::Value, kid: &str, alg: Algorithm) -> String {
    sign_with(TEST_KEY_PEM, claims, kid, alg)
}

/// Signs `claims` with the RSA private key in `pem`.
pub(crate) fn sign_with(
    pem: &[u8],
    claims: serde_json::Value,
    kid: &str,
    alg: Algorithm,
) -> String {
    let mut header = Header::new(alg);
    header.kid = Some(kid.to_owned());
    let key = EncodingKey::from_rsa_pem(pem).expect("fixture key parses");
    jsonwebtoken::encode(&header, &claims, &key).expect("signing succeeds")
}

/// Builds `base64url(header).base64url(claims).signature` by hand, for headers
/// that `jsonwebtoken` refuses to produce (e.g. `alg: none`).
pub(crate) fn raw_token(
    header: &serde_json::Value,
    claims: &serde_json::Value,
    sig: &[u8],
) -> String {
    let h = URL_SAFE_NO_PAD.encode(serde_json::to_vec(header).unwrap());
    let c = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
    let s = URL_SAFE_NO_PAD.encode(sig);
    format!("{h}.{c}.{s}")
}

/// Signs `claims` as HS256 with `secret` (for algorithm-confusion tests).
pub(crate) fn sign_hs256(claims: serde_json::Value, kid: &str, secret: &[u8]) -> String {
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some(kid.to_owned());
    let key = EncodingKey::from_secret(secret).expect("HMAC key accepted");
    jsonwebtoken::encode(&header, &claims, &key).expect("signing succeeds")
}

/// A fixed JWK set that records how often a forced refresh was requested.
pub(crate) struct StaticJwks {
    set: JwkSet,
    refreshes: AtomicUsize,
}

impl StaticJwks {
    pub(crate) fn new(set: JwkSet) -> Self {
        Self {
            set,
            refreshes: AtomicUsize::new(0),
        }
    }

    /// The fixture set containing only `test-1`.
    pub(crate) fn fixture() -> Self {
        Self::new(fixture_jwks())
    }

    pub(crate) fn force_refreshes(&self) -> usize {
        self.refreshes.load(Ordering::SeqCst)
    }
}

impl JwksSource for StaticJwks {
    fn jwks(&self, force_refresh: bool) -> Result<JwkSet, AuthError> {
        if force_refresh {
            self.refreshes.fetch_add(1, Ordering::SeqCst);
        }
        Ok(self.set.clone())
    }
}

/// An `AuthApi` double: records each call in order and returns canned values.
pub(crate) struct FakeApi {
    /// `id_token` returned in the token set from `exchange_code`.
    pub(crate) launcher_id_token: Option<String>,
    /// `refresh_token` returned in the token set from `exchange_code`.
    pub(crate) refresh_token: Option<String>,
    pub(crate) characters: Vec<Character>,
    /// When set, `create_session` fails with HTTP 401.
    pub(crate) fail_create_session: bool,
    /// When set, `create_session` fails with this HTTP status.
    pub(crate) create_session_status: Option<u16>,
    /// When set, `revoke` fails with `Offline` (after recording the token).
    pub(crate) fail_revoke: bool,
    /// When set, `list_characters` fails with `Offline`.
    pub(crate) list_offline: bool,
    /// When set, `list_characters` with a valid session fails with this status.
    pub(crate) list_status: Option<u16>,
    /// Status `list_characters` fails with for a stale session (default 401).
    pub(crate) stale_list_status: Option<u16>,
    /// When set, `create_session` answers like a garbled 200 (`MissingField`).
    pub(crate) create_session_garbled: bool,
    /// When set, `list_characters` with a valid session answers like a
    /// garbled 200 (`MissingField`).
    pub(crate) list_garbled: bool,
    /// Result of the next `refresh` call; `None` means `Offline`.
    refresh_response: Mutex<Option<Result<TokenSet, AuthError>>>,
    calls: Mutex<Vec<&'static str>>,
    /// Tokens passed to `revoke`, in order.
    revoked: Mutex<Vec<String>>,
    /// `(code, verifier)` passed to `exchange_code`.
    exchanged: Mutex<Option<(String, String)>>,
    /// ID token passed to `create_session`.
    session_id_token: Mutex<Option<String>>,
}

/// Session ID returned by `FakeApi::create_session`.
pub(crate) const FAKE_SESSION_ID: &str = "session-1";

impl FakeApi {
    pub(crate) fn new(launcher_id_token: Option<String>) -> Self {
        Self {
            launcher_id_token,
            refresh_token: Some("refresh".into()),
            fail_create_session: false,
            create_session_status: None,
            fail_revoke: false,
            list_offline: false,
            list_status: None,
            stale_list_status: None,
            create_session_garbled: false,
            list_garbled: false,
            refresh_response: Mutex::new(None),
            revoked: Mutex::new(Vec::new()),
            characters: vec![
                Character {
                    account_id: "a1".into(),
                    display_name: "Zezima".into(),
                },
                Character {
                    account_id: "a2".into(),
                    display_name: "Alt".into(),
                },
            ],
            calls: Mutex::new(Vec::new()),
            exchanged: Mutex::new(None),
            session_id_token: Mutex::new(None),
        }
    }

    pub(crate) fn calls(&self) -> Vec<&'static str> {
        self.calls.lock().unwrap().clone()
    }

    pub(crate) fn exchanged(&self) -> Option<(String, String)> {
        self.exchanged.lock().unwrap().clone()
    }

    pub(crate) fn session_id_token(&self) -> Option<String> {
        self.session_id_token.lock().unwrap().clone()
    }

    pub(crate) fn revoked(&self) -> Vec<String> {
        self.revoked.lock().unwrap().clone()
    }

    /// Scripts the result of the next `refresh` call.
    pub(crate) fn set_refresh_response(&self, r: Result<TokenSet, AuthError>) {
        *self.refresh_response.lock().unwrap() = Some(r);
    }

    fn record(&self, call: &'static str) {
        self.calls.lock().unwrap().push(call);
    }
}

impl AuthApi for FakeApi {
    fn exchange_code(&self, code: &Secret, verifier: &Secret) -> Result<TokenSet, AuthError> {
        self.record("exchange_code");
        *self.exchanged.lock().unwrap() =
            Some((code.expose().to_owned(), verifier.expose().to_owned()));
        Ok(TokenSet {
            access_token: Secret::new("access"),
            refresh_token: self.refresh_token.clone().map(Secret::new),
            id_token: self.launcher_id_token.clone().map(Secret::new),
            expires_in: Some(3600),
        })
    }

    fn refresh(&self, _refresh_token: &Secret) -> Result<TokenSet, AuthError> {
        self.record("refresh");
        self.refresh_response
            .lock()
            .unwrap()
            .take()
            .unwrap_or(Err(AuthError::Offline))
    }

    fn revoke(&self, token: &Secret) -> Result<(), AuthError> {
        self.record("revoke");
        self.revoked.lock().unwrap().push(token.expose().to_owned());
        if self.fail_revoke {
            return Err(AuthError::Offline);
        }
        Ok(())
    }

    fn create_session(&self, id_token: &Secret) -> Result<Secret, AuthError> {
        self.record("create_session");
        *self.session_id_token.lock().unwrap() = Some(id_token.expose().to_owned());
        if let Some(status) = self.create_session_status {
            return Err(AuthError::Http {
                what: "creating a game session",
                status,
            });
        }
        if self.create_session_garbled {
            return Err(AuthError::MissingField("sessionId"));
        }
        if self.fail_create_session {
            return Err(AuthError::Http {
                what: "creating a game session",
                status: 401,
            });
        }
        Ok(Secret::new(FAKE_SESSION_ID))
    }

    fn list_characters(&self, session_id: &Secret) -> Result<Vec<Character>, AuthError> {
        self.record("list_characters");
        if self.list_offline {
            return Err(AuthError::Offline);
        }
        let status = if session_id.expose() != FAKE_SESSION_ID {
            Some(self.stale_list_status.unwrap_or(401))
        } else {
            self.list_status
        };
        if let Some(status) = status {
            return Err(AuthError::Http {
                what: "listing characters",
                status,
            });
        }
        if self.list_garbled {
            return Err(AuthError::MissingField("accountId"));
        }
        Ok(self.characters.clone())
    }
}
