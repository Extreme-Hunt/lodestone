//! ID-token verification: RS256 signature against Jagex's JWKS plus the
//! OIDC claim checks.

use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::errors::ErrorKind;
use jsonwebtoken::jwk::{AlgorithmParameters, Jwk, JwkSet, KeyAlgorithm, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde::{Deserialize, Deserializer};

use super::AuthError;
use super::consts::{ISSUER, JWKS_URL};
use crate::http;

#[derive(Debug, Deserialize)]
pub struct Claims {
    pub sub: String,
    pub nickname: Option<String>,
    pub nonce: Option<String>,
    #[serde(deserialize_with = "one_or_many")]
    pub aud: Vec<String>,
    pub exp: i64,
    pub iat: i64,
    pub iss: String,
}

fn one_or_many<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match OneOrMany::deserialize(d)? {
        OneOrMany::One(s) => vec![s],
        OneOrMany::Many(v) => v,
    })
}

/// Where signing keys come from. `force_refresh` bypasses any cache.
pub trait JwksSource {
    fn jwks(&self, force_refresh: bool) -> Result<JwkSet, AuthError>;
}

/// Fetches Jagex's JWKS over HTTPS and caches it in memory.
/// The cache lives for the process lifetime (no TTL); it is refetched only on an unknown `kid`.
#[derive(Default)]
pub struct HttpJwks {
    cache: Mutex<Option<JwkSet>>,
}

impl HttpJwks {
    pub fn new() -> Self {
        Self::default()
    }

    fn fetch() -> Result<JwkSet, AuthError> {
        // No HTTP status at all (DNS, connect, TLS, timeout): offline.
        let mut resp = http::agent().get(JWKS_URL).call().map_err(|e| {
            crate::log::note("reading Jagex's signing keys", &e);
            AuthError::Offline
        })?;
        let status = resp.status().as_u16();
        // A key set is a few KiB; refuse anything over 1 MiB.
        let body = resp
            .body_mut()
            .with_config()
            .limit(JWKS_BODY_LIMIT)
            .read_to_string();
        jwks_from_response(status, body)
    }
}

/// Turns a JWKS response that did arrive into a key set. A bad status, an
/// oversized or truncated body, or unparsable JSON is `JwksUnavailable`.
fn jwks_from_response(status: u16, body: Result<String, ureq::Error>) -> Result<JwkSet, AuthError> {
    let unavailable = |why: &dyn std::fmt::Display| {
        crate::log::note("reading Jagex's signing keys", why);
        AuthError::JwksUnavailable
    };
    if status != 200 {
        return Err(unavailable(&format_args!("HTTP {status}")));
    }
    let body = body.map_err(|e| unavailable(&e))?;
    serde_json::from_str(&body).map_err(|e| unavailable(&e))
}

impl JwksSource for HttpJwks {
    fn jwks(&self, force_refresh: bool) -> Result<JwkSet, AuthError> {
        // Holding the lock across the fetch serialises refreshes.
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if !force_refresh && let Some(set) = cache.as_ref() {
            return Ok(set.clone());
        }
        let set = Self::fetch()?;
        *cache = Some(set.clone());
        Ok(set)
    }
}

/// Allowed clock skew for `exp` and `iat`, in seconds.
const LEEWAY: i64 = 60;
/// Smallest accepted RSA modulus: 2048 bits.
const MIN_RSA_MODULUS_BYTES: usize = 256;
/// Largest JWKS response body read.
const JWKS_BODY_LIMIT: u64 = 1 << 20;

fn invalid(why: &str) -> AuthError {
    AuthError::InvalidIdToken(why.to_owned())
}

/// Finds the signing key for `kid`, refetching the key set once on a miss.
fn find_key(jwks: &dyn JwksSource, kid: &str) -> Result<Jwk, AuthError> {
    if let Some(k) = jwks.jwks(false)?.find(kid) {
        return Ok(k.clone());
    }
    jwks.jwks(true)?
        .find(kid)
        .cloned()
        .ok_or_else(|| invalid("it was signed with an unknown key"))
}

/// The key must be an RSA signing key of at least 2048 bits and, if it names
/// an algorithm, RS256.
fn decoding_key(jwk: &Jwk) -> Result<DecodingKey, AuthError> {
    let AlgorithmParameters::RSA(rsa) = &jwk.algorithm else {
        return Err(invalid("the signing key is not an RSA key"));
    };
    let modulus = URL_SAFE_NO_PAD
        .decode(&rsa.n)
        .map_err(|_| invalid("the signing key could not be loaded"))?;
    let significant = modulus.iter().skip_while(|b| **b == 0).count();
    if significant < MIN_RSA_MODULUS_BYTES {
        return Err(invalid("the signing key is shorter than 2048 bits"));
    }
    if jwk
        .common
        .key_algorithm
        .is_some_and(|a| a != KeyAlgorithm::RS256)
    {
        return Err(invalid("the signing key is not published for RS256"));
    }
    if jwk
        .common
        .public_key_use
        .as_ref()
        .is_some_and(|u| *u != PublicKeyUse::Signature)
    {
        return Err(invalid("the signing key is not published for signatures"));
    }
    DecodingKey::from_jwk(jwk).map_err(|_| invalid("the signing key could not be loaded"))
}

/// Verifies an ID token's RS256 signature against `jwks`, then checks `iss`,
/// `aud`, `exp` and `iat` (60 s leeway against the injected `now`) and, when
/// `expected_nonce` is given, `nonce`. Error messages never contain the token.
pub fn verify_id_token(
    token: &str,
    expected_aud: &str,
    expected_nonce: Option<&str>,
    jwks: &dyn JwksSource,
    now: i64,
) -> Result<Claims, AuthError> {
    // Algorithms jsonwebtoken does not know, such as "none", fail to parse here.
    let header = decode_header(token).map_err(|_| invalid("its header could not be read"))?;
    if header.alg != Algorithm::RS256 {
        return Err(invalid("it was not signed with RS256"));
    }
    let kid = header
        .kid
        .ok_or_else(|| invalid("its header has no key id"))?;
    let key = decoding_key(&find_key(jwks, &kid)?)?;

    // Signature only here: the claims are checked below against `now`, because
    // jsonwebtoken's own exp check reads the system clock.
    let mut validation = Validation::new(Algorithm::RS256);
    validation.required_spec_claims.clear();
    validation.validate_exp = false;
    validation.validate_nbf = false;
    validation.validate_aud = false;
    let claims = decode::<Claims>(token, &key, &validation)
        .map_err(|e| match e.kind() {
            ErrorKind::InvalidSignature => invalid("its signature did not verify"),
            ErrorKind::InvalidAlgorithm => invalid("it was not signed with RS256"),
            _ => invalid("it could not be decoded"),
        })?
        .claims;

    if claims.iss != ISSUER {
        return Err(invalid("it was not issued by Jagex"));
    }
    if !claims.aud.iter().any(|a| a == expected_aud) {
        return Err(invalid("it was issued for a different client"));
    }
    // It has just been made for us, so the clock here is what's wrong.
    if claims.exp <= now.saturating_sub(LEEWAY) {
        return Err(AuthError::WrongClock);
    }
    if claims.iat > now.saturating_add(LEEWAY) {
        return Err(AuthError::WrongClock);
    }
    if let Some(n) = expected_nonce
        && claims.nonce.as_deref() != Some(n)
    {
        return Err(AuthError::NonceMismatch);
    }
    Ok(claims)
}

#[cfg(test)]
mod tests {
    use jsonwebtoken::Algorithm::RS256;
    use serde_json::{Value, json};

    use super::*;
    use crate::auth::consts::CONSENT_CLIENT_ID as AUD;
    use crate::auth::test_support::{
        JWKS_JSON, StaticJwks, TEST_PUB_PEM, raw_token, sign, sign_hs256,
    };

    fn good() -> Value {
        json!({"sub":"u1","nickname":"Main","nonce":"N","aud":AUD,
               "iss":"https://account.jagex.com/","exp":2000,"iat":1000})
    }

    fn with(mut v: Value, key: &str, val: Value) -> Value {
        v[key] = val;
        v
    }

    fn verify(token: &str, nonce: Option<&str>, now: i64) -> Result<Claims, AuthError> {
        verify_id_token(token, AUD, nonce, &StaticJwks::fixture(), now)
    }

    fn assert_invalid(r: Result<Claims, AuthError>, token: &str) {
        match r {
            Err(AuthError::InvalidIdToken(msg)) => {
                assert!(!msg.contains(token), "error message leaks the token");
                for seg in token.split('.').filter(|s| s.len() > 8) {
                    assert!(!msg.contains(seg), "error message leaks a token segment");
                }
            }
            other => panic!("expected InvalidIdToken, got {other:?}"),
        }
    }

    #[test]
    fn accepts_valid_token() {
        let c = verify(&sign(good(), "test-1", RS256), Some("N"), 1500).unwrap();
        assert_eq!(c.sub, "u1");
        assert_eq!(c.nickname.as_deref(), Some("Main"));
        assert_eq!(c.aud, vec![AUD.to_string()]);
    }

    #[test]
    fn accepts_aud_array() {
        let t = sign(with(good(), "aud", json!([AUD, "other"])), "test-1", RS256);
        let c = verify(&t, Some("N"), 1500).unwrap();
        assert_eq!(c.aud.len(), 2);
    }

    #[test]
    fn ignores_nonce_when_not_expected() {
        let t = sign(with(good(), "nonce", json!("whatever")), "test-1", RS256);
        assert!(verify(&t, None, 1500).is_ok());
    }

    #[test]
    fn rejects_wrong_nonce() {
        let t = sign(good(), "test-1", RS256);
        assert!(matches!(
            verify(&t, Some("X"), 1500),
            Err(AuthError::NonceMismatch)
        ));
    }

    #[test]
    fn rejects_missing_nonce_when_expected() {
        let mut claims = good();
        claims.as_object_mut().unwrap().remove("nonce");
        let t = sign(claims, "test-1", RS256);
        assert!(matches!(
            verify(&t, Some("N"), 1500),
            Err(AuthError::NonceMismatch)
        ));
    }

    #[test]
    fn rejects_wrong_aud() {
        let t = sign(with(good(), "aud", json!("someone-else")), "test-1", RS256);
        assert_invalid(verify(&t, Some("N"), 1500), &t);
        let t = sign(with(good(), "aud", json!(["a", "b"])), "test-1", RS256);
        assert_invalid(verify(&t, Some("N"), 1500), &t);
    }

    #[test]
    fn rejects_wrong_iss() {
        let t = sign(
            with(good(), "iss", json!("https://evil.example/")),
            "test-1",
            RS256,
        );
        assert_invalid(verify(&t, Some("N"), 1500), &t);
    }

    #[test]
    fn rejects_expired() {
        let t = sign(good(), "test-1", RS256);
        for now in [2061, 2060] {
            // The second: exp == now - leeway.
            let r = verify(&t, Some("N"), now);
            assert!(matches!(r, Err(AuthError::WrongClock)), "{r:?}");
        }
        assert!(verify(&t, Some("N"), 2059).is_ok(), "60 s leeway");
    }

    #[test]
    fn rejects_rsa_key_under_2048_bits() {
        use crate::auth::test_support::{WEAK_JWKS_JSON, WEAK_KEY_PEM, sign_with};
        let jwks = StaticJwks::new(serde_json::from_str(WEAK_JWKS_JSON).unwrap());
        let t = sign_with(WEAK_KEY_PEM, good(), "test-1", RS256);
        assert_invalid(verify_id_token(&t, AUD, Some("N"), &jwks, 1500), &t);
    }

    #[test]
    fn jwks_response_errors_are_jwks_unavailable() {
        let unavailable = |r: Result<JwkSet, AuthError>| {
            assert!(matches!(r, Err(AuthError::JwksUnavailable)), "got {r:?}")
        };
        unavailable(jwks_from_response(500, Ok(JWKS_JSON.to_owned())));
        unavailable(jwks_from_response(404, Ok(JWKS_JSON.to_owned())));
        unavailable(jwks_from_response(
            200,
            Err(ureq::Error::BodyExceedsLimit(1 << 20)),
        ));
        unavailable(jwks_from_response(200, Ok("{\"keys\": [".to_owned())));
        unavailable(jwks_from_response(200, Ok("<html>".to_owned())));
        let set = jwks_from_response(200, Ok(JWKS_JSON.to_owned())).unwrap();
        assert_eq!(set.keys.len(), 1);
    }

    #[test]
    fn rejects_future_iat() {
        let t = sign(with(good(), "iat", json!(1500)), "test-1", RS256);
        let r = verify(&t, Some("N"), 1400);
        assert!(matches!(r, Err(AuthError::WrongClock)), "{r:?}");
        assert!(verify(&t, Some("N"), 1440).is_ok(), "60 s leeway");
    }

    #[test]
    fn rejects_hs256_and_none() {
        // alg "none", with and without a signature segment.
        let none = json!({"alg":"none","typ":"JWT","kid":"test-1"});
        for t in [
            raw_token(&none, &good(), b""),
            raw_token(&none, &good(), b"x"),
        ] {
            assert_invalid(verify(&t, Some("N"), 1500), &t);
        }
        // Lower/upper case variants that a lax parser might accept.
        let none_upper = json!({"alg":"None","typ":"JWT","kid":"test-1"});
        let t = raw_token(&none_upper, &good(), b"");
        assert_invalid(verify(&t, Some("N"), 1500), &t);

        // HS256 with an arbitrary secret.
        let t = sign_hs256(good(), "test-1", b"secret");
        assert_invalid(verify(&t, Some("N"), 1500), &t);

        // Algorithm confusion: HS256 MAC'd with the public key bytes the
        // verifier knows (PEM, JWKS document, raw modulus string).
        let jwks: Value = serde_json::from_str(JWKS_JSON).unwrap();
        let n = jwks["keys"][0]["n"].as_str().unwrap();
        for secret in [TEST_PUB_PEM, JWKS_JSON.as_bytes(), n.as_bytes()] {
            let t = sign_hs256(good(), "test-1", secret);
            assert_invalid(verify(&t, Some("N"), 1500), &t);
        }

        // Other families must be rejected too, even when hand-built.
        for alg in ["ES256", "PS256", "RS512", "EdDSA"] {
            let h = json!({"alg":alg,"typ":"JWT","kid":"test-1"});
            let t = raw_token(&h, &good(), &[0u8; 256]);
            assert_invalid(verify(&t, Some("N"), 1500), &t);
        }
    }

    #[test]
    fn rejects_rs512_signed_with_the_right_key() {
        let t = sign(good(), "test-1", jsonwebtoken::Algorithm::RS512);
        assert_invalid(verify(&t, Some("N"), 1500), &t);
    }

    #[test]
    fn rejects_tampered_payload() {
        let t = sign(good(), "test-1", RS256);
        let evil = sign(with(good(), "sub", json!("attacker")), "test-1", RS256);
        let p: Vec<&str> = t.split('.').collect();
        let e: Vec<&str> = evil.split('.').collect();
        let swapped = format!("{}.{}.{}", p[0], e[1], p[2]);
        assert_invalid(verify(&swapped, Some("N"), 1500), &swapped);
    }

    #[test]
    fn rejects_garbage() {
        for t in ["", "a", "a.b", "a.b.c", "a.b.c.d", "...."] {
            assert!(matches!(
                verify(t, Some("N"), 1500),
                Err(AuthError::InvalidIdToken(_))
            ));
        }
    }

    #[test]
    fn rejects_missing_kid() {
        let h = jsonwebtoken::Header::new(RS256);
        let key = jsonwebtoken::EncodingKey::from_rsa_pem(crate::auth::test_support::TEST_KEY_PEM)
            .unwrap();
        let t = jsonwebtoken::encode(&h, &good(), &key).unwrap();
        assert_invalid(verify(&t, Some("N"), 1500), &t);
    }

    #[test]
    fn rejects_key_published_for_another_alg_or_use() {
        for (field, val) in [("alg", "RS512"), ("use", "enc")] {
            let mut doc: Value = serde_json::from_str(JWKS_JSON).unwrap();
            doc["keys"][0][field] = json!(val);
            let jwks = StaticJwks::new(serde_json::from_value(doc).unwrap());
            let t = sign(good(), "test-1", RS256);
            assert_invalid(verify_id_token(&t, AUD, Some("N"), &jwks, 1500), &t);
        }
    }

    #[test]
    fn does_not_refetch_on_known_kid() {
        let jwks = StaticJwks::fixture();
        verify_id_token(&sign(good(), "test-1", RS256), AUD, Some("N"), &jwks, 1500).unwrap();
        assert_eq!(jwks.force_refreshes(), 0);
    }

    #[test]
    fn refetches_once_on_unknown_kid() {
        let jwks = StaticJwks::fixture();
        let t = sign(good(), "test-2", RS256);
        assert_invalid(verify_id_token(&t, AUD, Some("N"), &jwks, 1500), &t);
        assert_eq!(jwks.force_refreshes(), 1);
    }

    #[test]
    #[ignore = "needs network: fetches Jagex's live JWKS"]
    fn http_jwks_fetches_live_rsa_keys() {
        let jwks = HttpJwks::new();
        let set = jwks.jwks(false).unwrap();
        assert!(!set.keys.is_empty());
        assert!(
            set.keys
                .iter()
                .any(|k| matches!(k.algorithm, AlgorithmParameters::RSA(_)))
        );
        assert_eq!(jwks.jwks(false).unwrap().keys.len(), set.keys.len());
    }

    #[test]
    fn claims_aud_accepts_string_or_array() {
        let c: Claims = serde_json::from_value(good()).unwrap();
        assert_eq!(c.aud, vec![AUD.to_string()]);
        let c: Claims = serde_json::from_value(with(good(), "aud", json!(["x", "y"]))).unwrap();
        assert_eq!(c.aud, vec!["x".to_string(), "y".to_string()]);
    }
}
