//! Pure, security-critical parts of the Jagex login flow.

pub mod api;
pub mod callback;
pub mod consts;
pub mod idtoken;
pub mod login;
pub mod pkce;
pub mod urls;

#[cfg(test)]
pub(crate) mod test_support;

pub use callback::Stage;

/// Failures in the login flow. Messages never include response bodies.
#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("the {stage:?} sign-in response had a missing or unexpected state value")]
    StateMismatch { stage: Stage },
    #[error("the ID token nonce did not match")]
    NonceMismatch,
    #[error("the ID token subject did not match")]
    SubjectMismatch,
    #[error("the ID token was invalid: {0}")]
    InvalidIdToken(String),
    #[error("the time on this computer is wrong; set the clock and try again")]
    WrongClock,
    #[error("the response was missing the {0} field")]
    MissingField(&'static str),
    #[error("the {0} parameter appeared more than once in the sign-in response")]
    DuplicateParam(&'static str),
    #[error("the sign-in response did not come from the expected redirect address")]
    WrongRedirect,
    #[error("{what} failed with HTTP status {status}")]
    Http { what: &'static str, status: u16 },
    #[error("could not load Jagex's signing keys; try again later")]
    JwksUnavailable,
    #[error(
        "could not reach Jagex; check your internet connection, any VPN and your computer's clock"
    )]
    Offline,
    #[error("sign-in was cancelled")]
    Cancelled,
    #[error("The sign-in page needed {0}, which Lodestone doesn't allow yet")]
    BlockedHost(String),
    #[error("the helper failed: {0}")]
    Helper(String),
}
