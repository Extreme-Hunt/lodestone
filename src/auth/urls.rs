use url::Url;

use super::consts::*;

pub fn launcher_auth_url(challenge: &str, state: &str) -> Url {
    Url::parse_with_params(
        AUTH_URL,
        &[
            ("client_id", LAUNCHER_CLIENT_ID),
            ("redirect_uri", LAUNCHER_REDIRECT),
            ("response_type", "code"),
            ("scope", LAUNCHER_SCOPE),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("state", state),
        ],
    )
    .expect("AUTH_URL is a valid URL")
}

pub fn consent_auth_url(state: &str, nonce: &str) -> Url {
    Url::parse_with_params(
        AUTH_URL,
        &[
            ("client_id", CONSENT_CLIENT_ID),
            ("redirect_uri", CONSENT_REDIRECT),
            ("response_type", "id_token code"),
            ("scope", CONSENT_SCOPE),
            ("state", state),
            ("nonce", nonce),
        ],
    )
    .expect("AUTH_URL is a valid URL")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn params(u: &Url) -> HashMap<String, String> {
        u.query_pairs().into_owned().collect()
    }

    #[test]
    fn launcher_url_has_exact_params() {
        let u = launcher_auth_url("CH", "ST");
        let q = params(&u);
        assert_eq!(
            u.as_str().split('?').next().unwrap(),
            "https://account.jagex.com/oauth2/auth"
        );
        assert_eq!(q["client_id"], "com_jagex_auth_desktop_launcher");
        assert_eq!(
            q["redirect_uri"],
            "https://secure.runescape.com/m=weblogin/launcher-redirect"
        );
        assert_eq!(q["response_type"], "code");
        assert_eq!(
            q["scope"],
            "openid offline gamesso.token.create user.profile.read"
        );
        assert_eq!(
            (
                q["code_challenge"].as_str(),
                q["code_challenge_method"].as_str(),
                q["state"].as_str()
            ),
            ("CH", "S256", "ST")
        );
    }
    #[test]
    fn consent_url_has_exact_params() {
        let u = consent_auth_url("ST", "NO");
        let q = params(&u);
        assert_eq!(
            u.as_str().split('?').next().unwrap(),
            "https://account.jagex.com/oauth2/auth"
        );
        assert_eq!(q["client_id"], "1fddee4e-b100-4f4e-b2b0-097f9088f9d2");
        assert_eq!(q["redirect_uri"], "http://localhost");
        assert_eq!(q["response_type"], "id_token code");
        assert_eq!(q["scope"], "openid offline");
        assert_eq!((q["state"].as_str(), q["nonce"].as_str()), ("ST", "NO"));
    }
}
