//! Where the newest RuneLite and Java are, with their published checksums.

use serde_json::Value;
use url::Url;

use super::RuneLiteError;

pub const RUNELITE_RELEASE_URL: &str =
    "https://api.github.com/repos/runelite/launcher/releases/latest";
const RUNELITE_FILES: &str = "/runelite/launcher/releases/download/";
/// RuneLite itself ships Java 11; Temurin 17 is the oldest that is still
/// supported everywhere and that its client runs on.
const JAVA_RELEASE_URL: &str =
    "https://api.adoptium.net/v3/assets/latest/17/hotspot?image_type=jre&vendor=eclipse";
const JAVA_FILES: &str = "/adoptium/temurin17-binaries/releases/download/";

pub const RUNELITE: &str = "RuneLite";
pub const JAVA: &str = "Java";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub url: Url,
    /// Lowercase hex.
    pub sha256: String,
    pub size: u64,
    /// For display only.
    pub version: String,
}

/// `os` and `arch` as Adoptium names them.
pub fn java_release_url(os: &str, arch: &str) -> String {
    format!("{JAVA_RELEASE_URL}&os={os}&architecture={arch}")
}

/// For Windows and Linux, where Lodestone itself is also only made for Intel's
/// processors. `std::env::consts::OS` has Adoptium's names for these.
pub fn java_url() -> String {
    java_release_url(std::env::consts::OS, "x64")
}

fn parse(json: &[u8], what: &'static str) -> Result<Value, RuneLiteError> {
    serde_json::from_slice(json).map_err(|_| RuneLiteError::Malformed(what))
}

/// Both projects publish on GitHub; nothing else is accepted.
fn github_url(url: &Value, folder: &str, what: &'static str) -> Result<Url, RuneLiteError> {
    url.as_str()
        .and_then(|u| Url::parse(u).ok())
        .filter(|u| {
            u.scheme() == "https"
                && u.host_str() == Some("github.com")
                && u.path().starts_with(folder)
        })
        .ok_or(RuneLiteError::Malformed(what))
}

fn checksum(hex: Option<&str>, what: &'static str) -> Result<String, RuneLiteError> {
    hex.filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
        .ok_or(RuneLiteError::NoChecksum(what))
}

fn version(text: &Value) -> String {
    text.as_str()
        .unwrap_or("unknown")
        .chars()
        .filter(|c| c.is_ascii_graphic())
        .take(40)
        .collect()
}

/// Reads GitHub's answer for [`RUNELITE_RELEASE_URL`].
pub fn latest_runelite(json: &[u8]) -> Result<Release, RuneLiteError> {
    latest_runelite_file(json, "RuneLite.jar")
}

/// The same for another file of the release.
pub fn latest_runelite_file(json: &[u8], name: &str) -> Result<Release, RuneLiteError> {
    let release = parse(json, RUNELITE)?;
    let file = release["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"] == name))
        .ok_or(RuneLiteError::Malformed(RUNELITE))?;
    Ok(Release {
        url: github_url(&file["browser_download_url"], RUNELITE_FILES, RUNELITE)?,
        sha256: checksum(
            file["digest"]
                .as_str()
                .and_then(|d| d.strip_prefix("sha256:")),
            RUNELITE,
        )?,
        size: file["size"].as_u64().unwrap_or(0),
        version: version(&release["tag_name"]),
    })
}

/// Reads Adoptium's answer for [`java_release_url`].
pub fn latest_java(json: &[u8]) -> Result<Release, RuneLiteError> {
    let releases = parse(json, JAVA)?;
    let package = &releases[0]["binary"]["package"];
    Ok(Release {
        url: github_url(&package["link"], JAVA_FILES, JAVA)?,
        sha256: checksum(package["checksum"].as_str(), JAVA)?,
        size: package["size"].as_u64().unwrap_or(0),
        version: version(&releases[0]["version"]["openjdk_version"]),
    })
}

#[cfg(test)]
pub mod tests {
    use serde_json::json;

    use super::*;

    pub const JAR_URL: &str =
        "https://github.com/runelite/launcher/releases/download/2.8.1/RuneLite.jar";
    pub const JAVA_URL: &str = "https://github.com/adoptium/temurin17-binaries/releases/download/jdk-17.0.21.1%2B2/jre.tar.gz";

    pub fn runelite_json(sha: &str, size: usize, version: &str) -> Value {
        json!({"tag_name": version, "assets": [
            {"name": "RuneLiteSetup.exe", "size": 1, "digest": null,
             "browser_download_url": "https://github.com/runelite/launcher/releases/download/2.8.1/RuneLiteSetup.exe"},
            {"name": "RuneLite.jar", "size": size, "digest": format!("sha256:{sha}"),
             "browser_download_url": JAR_URL},
        ]})
    }

    pub fn java_json(sha: &str, size: usize) -> Value {
        json!([{"binary": {"package": {"checksum": sha, "link": JAVA_URL, "size": size}},
                "version": {"openjdk_version": "17.0.21.1+2"}}])
    }

    fn sha() -> String {
        "aB".repeat(32)
    }

    fn runelite(v: &Value) -> Result<Release, RuneLiteError> {
        latest_runelite(v.to_string().as_bytes())
    }

    fn java(v: &Value) -> Result<Release, RuneLiteError> {
        latest_java(v.to_string().as_bytes())
    }

    #[test]
    fn reads_both_answers() {
        let r = runelite(&runelite_json(&sha(), 5, "2.8.1")).unwrap();
        assert_eq!(r.url.as_str(), JAR_URL);
        assert_eq!(r.sha256, "ab".repeat(32));
        assert_eq!((r.size, r.version.as_str()), (5, "2.8.1"));
        let j = java(&java_json(&sha(), 6)).unwrap();
        assert_eq!(j.url.as_str(), JAVA_URL);
        assert_eq!((j.size, j.version.as_str()), (6, "17.0.21.1+2"));
    }

    #[test]
    fn the_dmg_is_found_by_its_name() {
        let mut v = runelite_json(&sha(), 5, "2.8.1");
        let files = "https://github.com/runelite/launcher/releases/download/2.8.1/";
        for (name, size) in [("RuneLite-aarch64.dmg", 7), ("RuneLite-x64.dmg", 8)] {
            let asset = json!({"name": name, "size": size, "digest": format!("sha256:{}", sha()),
                "browser_download_url": format!("{files}{name}")});
            v["assets"].as_array_mut().unwrap().push(asset);
            let found = latest_runelite_file(v.to_string().as_bytes(), name).unwrap();
            assert_eq!(found.url.as_str(), format!("{files}{name}"));
            assert_eq!((found.size, found.version.as_str()), (size, "2.8.1"));
        }
        let missing = latest_runelite_file(v.to_string().as_bytes(), "RuneLite.dmg");
        assert!(matches!(missing, Err(RuneLiteError::Malformed(_))));
    }

    #[test]
    fn a_missing_or_odd_checksum_is_refused() {
        for bad in [
            json!(null),
            json!("sha256:"),
            json!("sha256:abc"),
            json!(sha()),
            json!(format!("md5:{}", sha())),
            json!(format!("sha256:{}", "zz".repeat(32))),
        ] {
            let mut v = runelite_json(&sha(), 5, "1");
            v["assets"][1]["digest"] = bad.clone();
            assert!(
                matches!(runelite(&v), Err(RuneLiteError::NoChecksum(_))),
                "{bad}"
            );
        }
        let mut v = java_json(&sha(), 5);
        v[0]["binary"]["package"]["checksum"] = json!(null);
        assert!(matches!(java(&v), Err(RuneLiteError::NoChecksum(_))));
    }

    #[test]
    fn downloads_from_elsewhere_are_refused() {
        for bad in [
            "https://evil.example/runelite/launcher/releases/download/1/RuneLite.jar",
            "http://github.com/runelite/launcher/releases/download/1/RuneLite.jar",
            "https://github.com/someone/launcher/releases/download/1/RuneLite.jar",
            "https://github.com/runelite/launcher/releases/download/../../../../x/RuneLite.jar",
            "not a url",
        ] {
            let mut v = runelite_json(&sha(), 5, "1");
            v["assets"][1]["browser_download_url"] = json!(bad);
            assert!(
                matches!(runelite(&v), Err(RuneLiteError::Malformed(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn unexpected_answers_are_errors() {
        for bad in ["", "null", "[]", "{}", r#"{"assets":[]}"#, "<html>"] {
            assert!(latest_runelite(bad.as_bytes()).is_err(), "{bad}");
            assert!(latest_java(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
