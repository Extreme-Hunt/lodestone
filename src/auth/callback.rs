use url::Url;

use super::AuthError;
use super::consts::LOGIN_ALLOWED_HOSTS;
use crate::secret::Secret;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Launcher,
    Consent,
}

#[derive(Debug, PartialEq)]
pub enum NavDecision {
    Allow,
    Block,
    /// Blocked because the URL is `https` on a host that is not in
    /// `LOGIN_ALLOWED_HOSTS`. Carries the host as parsed (never the URL), so
    /// the login window can explain a dead end instead of showing a blank page.
    BlockHost(String),
    Capture,
}

fn is_listed_host(host: &str) -> bool {
    LOGIN_ALLOWED_HOSTS.contains(&host)
}

/// Exactly one of `LOGIN_ALLOWED_HOSTS`, default port, no userinfo.
fn is_allowed_https(u: &Url) -> bool {
    u.scheme() == "https"
        && u.host_str().is_some_and(is_listed_host)
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
}

fn is_launcher_https_redirect(u: &Url) -> bool {
    u.scheme() == "https"
        && u.host_str() == Some("secure.runescape.com")
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && u.path() == "/m=weblogin/launcher-redirect"
}

fn is_launcher_redirect(u: &Url) -> bool {
    u.scheme() == "jagex" || is_launcher_https_redirect(u)
}

fn is_consent_redirect(u: &Url) -> bool {
    u.scheme() == "http"
        && u.host_str() == Some("localhost")
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && matches!(u.path(), "" | "/")
}

pub fn classify_navigation(url: &str, stage: Stage) -> NavDecision {
    // The Cloudflare check on the Jagex login page builds iframes from
    // `about:blank` / `about:srcdoc` and stalls forever if they are cancelled.
    // Both are local, inert documents, so only these exact URLs are allowed.
    if matches!(url, "about:blank" | "about:srcdoc") {
        return NavDecision::Allow;
    }
    let Ok(u) = Url::parse(url) else {
        return NavDecision::Block;
    };
    let captured = match stage {
        Stage::Launcher => is_launcher_redirect(&u),
        Stage::Consent => is_consent_redirect(&u),
    };
    if captured {
        NavDecision::Capture
    } else if stage == Stage::Consent && is_launcher_redirect(&u) {
        // A late or replayed launcher redirect must never load (it carries a code).
        NavDecision::Block
    } else if is_allowed_https(&u) {
        NavDecision::Allow
    } else if u.scheme() == "https"
        && let Some(host) = u.host_str().filter(|h| !is_listed_host(h))
    {
        NavDecision::BlockHost(host.to_owned())
    } else {
        // Includes a listed host on another port or with userinfo.
        NavDecision::Block
    }
}

pub struct LauncherCallback {
    pub code: Secret,
    pub state: Option<String>,
}

pub struct ConsentCallback {
    pub id_token: Secret,
    pub state: Option<String>,
}

/// Returns the single value for `key`; a repeated key is an error so an
/// attacker-injected duplicate can never shadow the real value.
///
/// Values are form-decoded, so a plus sign becomes a space. This is harmless:
/// Jagex codes, states and JWTs are base64url/hex and never contain either,
/// and one that did appear would simply fail later validation.
fn unique(pairs: &[(String, String)], key: &'static str) -> Result<Option<String>, AuthError> {
    let mut it = pairs.iter().filter(|(k, _)| k == key).map(|(_, v)| v);
    let first = it.next().cloned();
    if it.next().is_some() {
        return Err(AuthError::DuplicateParam(key));
    }
    Ok(first)
}

pub fn parse_launcher_callback(url: &str) -> Result<LauncherCallback, AuthError> {
    let u = Url::parse(url).map_err(|_| AuthError::WrongRedirect)?;
    let pairs: Vec<(String, String)> = if u.scheme() == "jagex" {
        // jagex:code=C,state=S,intent=social_auth
        url::form_urlencoded::parse(u.path().replace(',', "&").as_bytes())
            .into_owned()
            .collect()
    } else if is_launcher_https_redirect(&u) {
        u.query_pairs().into_owned().collect()
    } else {
        return Err(AuthError::WrongRedirect);
    };
    let code = unique(&pairs, "code")?.ok_or(AuthError::MissingField("code"))?;
    let state = unique(&pairs, "state")?;
    Ok(LauncherCallback {
        code: Secret::new(code),
        state,
    })
}

pub fn parse_consent_callback(url: &str) -> Result<ConsentCallback, AuthError> {
    let u = Url::parse(url).map_err(|_| AuthError::WrongRedirect)?;
    if !is_consent_redirect(&u) {
        return Err(AuthError::WrongRedirect);
    }
    let pairs: Vec<(String, String)> =
        url::form_urlencoded::parse(u.fragment().unwrap_or_default().as_bytes())
            .into_owned()
            .collect();
    let id_token = unique(&pairs, "id_token")?.ok_or(AuthError::MissingField("id_token"))?;
    let state = unique(&pairs, "state")?;
    Ok(ConsentCallback {
        id_token: Secret::new(id_token),
        state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_policy() {
        use NavDecision::*;
        use Stage::*;
        let host = |h: &str| BlockHost(h.to_owned());
        let cases = [
            (
                "https://secure.runescape.com/m=weblogin/launcher-redirect?code=a&state=b",
                Launcher,
                Capture,
            ),
            ("jagex:code=a,state=b,intent=social_auth", Launcher, Capture),
            (
                "https://secure.runescape.com.evil.example/m=weblogin/launcher-redirect?code=a",
                Launcher,
                host("secure.runescape.com.evil.example"),
            ),
            ("http://localhost#id_token=x&state=y", Consent, Capture),
            ("http://localhost/#id_token=x", Consent, Capture),
            ("http://localhost:8080/#id_token=x", Consent, Block),
            ("http://localhost.evil.example/#id_token=x", Consent, Block),
            ("http://localhost#id_token=x", Launcher, Block),
            ("jagex:code=a", Consent, Block),
            ("https://account.jagex.com/login", Consent, Allow),
            ("https://account.jagex.com/login", Launcher, Allow),
            (
                "https://account.jagex.com/oauth2/auth?x=1#y",
                Launcher,
                Allow,
            ),
            ("https://ACCOUNT.JAGEX.COM/login", Launcher, Allow),
            ("https://account.jagex.com:443/login", Launcher, Allow),
            ("https://challenges.cloudflare.com/x", Launcher, Allow),
            ("https://challenges.cloudflare.com/x", Consent, Allow),
            ("https://www.jagex.com/", Launcher, host("www.jagex.com")),
            ("https://jagex.com/", Consent, host("jagex.com")),
            ("https://evil.example/", Launcher, host("evil.example")),
            ("https://evil.example/", Consent, host("evil.example")),
            (
                "https://account.jagex.com.evil.example/",
                Launcher,
                host("account.jagex.com.evil.example"),
            ),
            (
                "https://sub.account.jagex.com/",
                Launcher,
                host("sub.account.jagex.com"),
            ),
            (
                "https://account.jagex.com./",
                Launcher,
                host("account.jagex.com."),
            ),
            ("https://account.jagex.com:8443/", Launcher, Block),
            ("https://user@account.jagex.com/", Launcher, Block),
            ("https://user:pw@challenges.cloudflare.com/", Consent, Block),
            ("https://192.0.2.1/", Launcher, host("192.0.2.1")),
            ("http://account.jagex.com/login", Launcher, Block),
            ("wss://account.jagex.com/", Launcher, Block),
            ("http://example.com/", Launcher, Block),
            ("javascript:alert(1)", Launcher, Block),
            ("not a url", Launcher, Block),
            ("http://LOCALHOST/#id_token=x", Consent, Capture),
            ("http://localhost./#id_token=x", Consent, Block),
            ("http://localhost:80/#id_token=x", Consent, Capture),
            ("http://user@localhost/#id_token=x", Consent, Block),
            ("http://user:pw@localhost/#id_token=x", Consent, Block),
            (
                "https://SECURE.RUNESCAPE.COM/m=weblogin/launcher-redirect?code=a",
                Launcher,
                Capture,
            ),
            (
                "https://secure.runescape.com/m=weblogin/launcher-redirect/?code=a",
                Launcher,
                host("secure.runescape.com"),
            ),
            (
                "https://secure.runescape.com:8443/m=weblogin/launcher-redirect?code=a",
                Launcher,
                host("secure.runescape.com"),
            ),
            (
                "https://user@secure.runescape.com/m=weblogin/launcher-redirect?code=a",
                Launcher,
                host("secure.runescape.com"),
            ),
            ("file:///etc/passwd", Launcher, Block),
            ("file:///etc/passwd", Consent, Block),
            ("data:text/html,x", Launcher, Block),
            ("data:text/html,x", Consent, Block),
            (
                "https://secure.runescape.com/m=weblogin/launcher-redirect?code=a",
                Consent,
                Block,
            ),
            ("jagex:client_id=x,code=a", Consent, Block),
            (
                "https://secure.runescape.com/m=weblogin/launcher-redirect/?code=a",
                Consent,
                host("secure.runescape.com"),
            ),
            ("about:blank", Launcher, Allow),
            ("about:srcdoc", Consent, Allow),
            ("about:blank?x", Launcher, Block),
            ("about:blank#x", Launcher, Block),
            ("about:config", Consent, Block),
            ("ABOUT:BLANK", Launcher, Block),
            ("blob:https://account.jagex.com/x", Launcher, Block),
        ];
        for (u, st, want) in cases {
            assert_eq!(classify_navigation(u, st), want, "{u} in {st:?}");
        }
    }
    #[test]
    fn parse_launcher_callback_both_forms() {
        let a = parse_launcher_callback(
            "https://secure.runescape.com/m=weblogin/launcher-redirect?code=C1&state=S1",
        )
        .unwrap();
        assert_eq!((a.code.expose(), a.state.as_deref()), ("C1", Some("S1")));
        let b = parse_launcher_callback("jagex:code=C2,state=S2,intent=social_auth").unwrap();
        assert_eq!((b.code.expose(), b.state.as_deref()), ("C2", Some("S2")));
        let c = parse_launcher_callback(
            "https://secure.runescape.com/m=weblogin/launcher-redirect?code=C3",
        )
        .unwrap();
        assert_eq!(c.state, None);
        assert!(matches!(
            parse_launcher_callback(
                "https://secure.runescape.com/m=weblogin/launcher-redirect?state=S"
            ),
            Err(AuthError::MissingField("code"))
        ));
    }
    #[test]
    fn parse_consent_callback_reads_fragment_percent_decoded() {
        let c =
            parse_consent_callback("http://localhost#id_token=a.b.c&state=S%2BT&code=z").unwrap();
        assert_eq!(
            (c.id_token.expose(), c.state.as_deref()),
            ("a.b.c", Some("S+T"))
        );
        assert!(matches!(
            parse_consent_callback("http://localhost#state=S"),
            Err(AuthError::MissingField("id_token"))
        ));
    }

    const LR: &str = "https://secure.runescape.com/m=weblogin/launcher-redirect";

    #[test]
    fn duplicate_params_are_rejected() {
        let dup = |r: Result<LauncherCallback, AuthError>, f: &str| {
            assert!(matches!(r, Err(AuthError::DuplicateParam(n)) if n == f))
        };
        dup(
            parse_launcher_callback(&format!("{LR}?code=A&code=B")),
            "code",
        );
        dup(
            parse_launcher_callback(&format!("{LR}?code=A&state=1&state=2")),
            "state",
        );
        dup(parse_launcher_callback("jagex:code=A,code=B"), "code");
        dup(
            parse_launcher_callback("jagex:code=A,state=1,state=2"),
            "state",
        );
        let c = parse_consent_callback("http://localhost#id_token=X&id_token=Y");
        assert!(matches!(c, Err(AuthError::DuplicateParam("id_token"))));
        let c = parse_consent_callback("http://localhost#id_token=X&state=1&state=2");
        assert!(matches!(c, Err(AuthError::DuplicateParam("state"))));
    }

    #[test]
    fn parsers_require_the_real_redirect() {
        assert!(matches!(
            parse_consent_callback("https://evil.example/#id_token=x"),
            Err(AuthError::WrongRedirect)
        ));
        assert!(matches!(
            parse_consent_callback("http://localhost:8080/#id_token=x"),
            Err(AuthError::WrongRedirect)
        ));
        assert!(matches!(
            parse_consent_callback("http://user@localhost/#id_token=x"),
            Err(AuthError::WrongRedirect)
        ));
        for u in [
            "https://secure.runescape.com:8443/m=weblogin/launcher-redirect?code=a",
            "https://evil.example/m=weblogin/launcher-redirect?code=a",
            "https://secure.runescape.com/other?code=a",
            "http://localhost/?code=a",
            "not a url",
        ] {
            assert!(
                matches!(parse_launcher_callback(u), Err(AuthError::WrongRedirect)),
                "{u}"
            );
        }
    }
}
