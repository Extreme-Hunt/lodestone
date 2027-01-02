//! Every fixed identifier in one place: Jagex endpoints and client ids
//! (verbatim) and Lodestone's own names. What differs per system is in
//! `platform`.

pub const AUTH_URL: &str = "https://account.jagex.com/oauth2/auth";
pub const TOKEN_URL: &str = "https://account.jagex.com/oauth2/token";
pub const REVOKE_URL: &str = "https://account.jagex.com/oauth2/revoke";
pub const JWKS_URL: &str = "https://account.jagex.com/.well-known/jwks.json";
pub const ISSUER: &str = "https://account.jagex.com/";

pub const LAUNCHER_CLIENT_ID: &str = "com_jagex_auth_desktop_launcher";
pub const LAUNCHER_REDIRECT: &str = "https://secure.runescape.com/m=weblogin/launcher-redirect";
pub const LAUNCHER_SCOPE: &str = "openid offline gamesso.token.create user.profile.read";

/// The only `https` hosts the login window may load . Recorded from a
/// real sign-in with `LODESTONE_DEBUG=1` on 2026-12-02: the Jagex login and
/// consent pages, and the Cloudflare check they embed. Matched exactly (no
/// subdomains, default port, no userinfo). If Jagex starts using another host,
/// sign-in fails with "The sign-in page needed <host>…" (and `LODESTONE_DEBUG=1`
/// prints `blocked host: <host>`): find out what that host is, then add it here.
/// On Windows this covers the page itself, not the frames that it embeds.
pub const LOGIN_ALLOWED_HOSTS: &[&str] = &["account.jagex.com", "challenges.cloudflare.com"];

pub const CONSENT_CLIENT_ID: &str = "1fddee4e-b100-4f4e-b2b0-097f9088f9d2";
pub const CONSENT_REDIRECT: &str = "http://localhost";
pub const CONSENT_SCOPE: &str = "openid offline";

pub const SESSIONS_URL: &str = "https://auth.jagex.com/game-session/v1/sessions";
pub const ACCOUNTS_URL: &str = "https://auth.jagex.com/game-session/v1/accounts";

/// Where RuneScape reads which worlds there are.
pub const RS3_CONFIG_URI: &str = "https://www.runescape.com/k=5/l=0/jav_config.ws";
/// The same for the worlds that Jagex tests on. In January 2027 these were the
/// worlds for plugins that aren't finished.
pub const RS3_TEST_CONFIG_URI: &str = "https://www.runescape.com/k=5/l=0/jav_config_beta.ws";

/// The service name saved logins are kept under (macOS keychain, Linux
/// password store).
pub const STORE_SERVICE: &str = "local.lodestone.account";
