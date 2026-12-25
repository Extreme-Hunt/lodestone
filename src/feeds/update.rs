//! Whether there is a newer Lodestone.

use std::fmt;

use serde_json::Value;

pub const LATEST: &str = "https://api.github.com/repos/Extreme-Hunt/lodestone/releases/latest";
/// Fixed, so that no answer can send the user to another page.
pub const PAGE: &str = "https://github.com/Extreme-Hunt/lodestone/releases/latest";
pub const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn this() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }

    /// Only like "1.2.3".
    fn parse(text: &str) -> Option<Self> {
        let parts: Vec<u32> = text
            .split('.')
            .map(|part| part.parse().ok())
            .collect::<Option<_>>()?;
        parts.try_into().ok().map(Self)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// Reads GitHub's answer for [`LATEST`], which never is a draft.
pub fn parse(json: &[u8]) -> Option<Version> {
    let release: Value = serde_json::from_slice(json).ok()?;
    Version::parse(release["tag_name"].as_str()?.strip_prefix('v')?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        let read = |tag: &str| parse(format!(r#"{{"tag_name":"{tag}"}}"#).as_bytes());
        assert_eq!(read("v0.2.7").unwrap().to_string(), "0.2.7");
        assert!(read("v0.2.10") > read("v0.2.9"));
        assert!(read("v1.0.0") > read("v0.99.99"));
        assert!(Version::this() > Version([0; 3]));
        for wrong in ["0.2.7", "v0.2", "v0.2.7.1", "v0.2.7-beta", "v", "v0.2.x"] {
            assert_eq!(read(wrong), None, "{wrong}");
        }
        assert_eq!(parse(b"<html>"), None);
        assert_eq!(parse(br#"{"message":"rate limit"}"#), None);
    }

    #[test]
    #[ignore = "uses the internet"]
    fn github_tells_the_newest_version() {
        use crate::clients::download::{HttpWeb, Web};
        let url = url::Url::parse(LATEST).unwrap();
        let web = HttpWeb::without_redirects();
        let answer = web.get(&url, MAX_BYTES, &|_| {}).unwrap();
        assert!(parse(&answer.body).unwrap() >= Version([0, 2, 6]));
    }
}
