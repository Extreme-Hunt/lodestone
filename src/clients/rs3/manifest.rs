//! Decoding of Jagex's three-document RS3 manifest chain.
//! Documents are JWT-shaped; the signature is not checked because integrity
//! comes from piece digests plus the code-signature check after assembly.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::Value;
use url::Url;

use super::Rs3Error;

fn bad(msg: impl Into<String>) -> Rs3Error {
    Rs3Error::Malformed(msg.into())
}

/// Decode the middle (payload) segment of `header.payload.signature`.
pub fn decode_jwt_payload(doc: &str) -> Result<Value, Rs3Error> {
    let mut parts = doc.trim().split('.');
    let (Some(_), Some(payload), Some(_), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad("document is not header.payload.signature"));
    };
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|e| bad(format!("payload is not base64url: {e}")))?;
    serde_json::from_slice(&bytes).map_err(|e| bad(format!("payload is not JSON: {e}")))
}

/// Upgrade a manifest URL to HTTPS (mapping Jagex's `*-akamai.aws.snxd.com`
/// hosts to their `akamaized.net` equivalents) and reject anything not HTTPS.
pub fn https_url(raw: &str) -> Result<Url, Rs3Error> {
    let mut s = raw.to_string();
    if let Some(rest) = s.strip_prefix("http://")
        && let Some((host, tail)) = rest.split_once('/')
        && let Some(label) = host.strip_suffix("-akamai.aws.snxd.com")
        && label.chars().count() == 5
    {
        s = format!("https://{label}.akamaized.net/{tail}");
    }
    if let Some(rest) = s.strip_prefix("http://") {
        s = format!("https://{rest}");
    }
    let url = Url::parse(&s).map_err(|_| Rs3Error::BadUrl(raw.to_string()))?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err(Rs3Error::BadUrl(raw.to_string()));
    }
    Ok(url)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Production {
    pub id: String,
    pub version: String,
}

#[derive(Debug, Clone)]
pub struct Catalog {
    pub metafile: Url,
    pub base_url: Url,
    pub piece_format: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub size: u64,
    pub attr: u32,
}

#[derive(Debug, Clone)]
pub struct Metafile {
    pub files: Vec<FileEntry>,
    pub digests: Vec<[u8; 32]>,
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> Result<&'a str, Rs3Error> {
    let mut cur = v;
    for k in path {
        cur = cur.get(*k).ok_or_else(|| bad(format!("missing {k}")))?;
    }
    cur.as_str()
        .ok_or_else(|| bad(format!("{} is not a string", path.join("."))))
}

pub fn parse_production(v: &Value) -> Result<Production, Rs3Error> {
    Ok(Production {
        id: str_at(v, &["id"])?.to_string(),
        version: str_at(v, &["version"])?.to_string(),
    })
}

pub fn parse_catalog(v: &Value) -> Result<Catalog, Rs3Error> {
    let remote = |k: &'static str| ["config", "remote", k];
    // Pieces must be gzip (the decoder assumes it).
    if !str_at(v, &remote("flags")).is_ok_and(|f| f.split(',').any(|x| x.trim() == "gzip")) {
        return Err(bad("catalog does not declare gzip pieces"));
    }
    Ok(Catalog {
        metafile: https_url(str_at(v, &["metafile"])?)?,
        base_url: https_url(str_at(v, &remote("baseUrl"))?)?,
        piece_format: str_at(v, &remote("pieceFormat"))?.to_string(),
    })
}

fn decode_digest(s: &str) -> Result<[u8; 32], Rs3Error> {
    let bytes = STANDARD
        .decode(s)
        .or_else(|_| URL_SAFE_NO_PAD.decode(s.trim_end_matches('=')))
        .map_err(|_| bad("digest is not base64"))?;
    bytes.try_into().map_err(|_| bad("digest is not 32 bytes"))
}

pub fn parse_metafile(v: &Value) -> Result<Metafile, Rs3Error> {
    let files = v
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing files"))?
        .iter()
        .map(|f| {
            Ok(FileEntry {
                name: str_at(f, &["name"])?.to_string(),
                size: f
                    .get("size")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| bad("file size"))?,
                attr: f
                    .get("attr")
                    .and_then(Value::as_u64)
                    .and_then(|a| u32::try_from(a).ok())
                    .ok_or_else(|| bad("file attr"))?,
            })
        })
        .collect::<Result<Vec<_>, Rs3Error>>()?;
    let pieces = v.get("pieces").ok_or_else(|| bad("missing pieces"))?;
    if pieces.get("algorithm").and_then(Value::as_str) != Some("sha256") {
        return Err(bad("piece algorithm is not sha256"));
    }
    let digests = pieces
        .get("digests")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing digests"))?
        .iter()
        .map(|d| decode_digest(d.as_str().ok_or_else(|| bad("digest type"))?))
        .collect::<Result<Vec<_>, _>>()?;
    if digests.is_empty() {
        return Err(bad("no piece digests"));
    }
    Ok(Metafile { files, digests })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/rs3/manifest-951.1.json"
        ))
        .unwrap()
    }

    #[test]
    fn parses_real_fixture() {
        let f = fixture();
        assert_eq!(parse_production(&f["prod"]).unwrap().version, "951.1");
        let cat = parse_catalog(&f["cat"]).unwrap();
        assert_eq!(cat.base_url.host_str(), Some("jagex.akamaized.net"));
        let m = parse_metafile(&f["meta"]).unwrap();
        assert_eq!(m.files.len(), 6);
        assert_eq!(m.digests.len(), 5);
        assert_eq!(m.files.iter().map(|f| f.size).sum::<u64>(), 14_746_521);
        assert_eq!(
            m.files[0].name,
            "RuneScape.app/Contents/_CodeSignature/CodeResources"
        );
    }

    #[test]
    fn https_url_rewrites_akamai() {
        assert_eq!(
            https_url("http://jagex-akamai.aws.snxd.com/direct6/runescape-mac/")
                .unwrap()
                .as_str(),
            "https://jagex.akamaized.net/direct6/runescape-mac/"
        );
        assert_eq!(
            https_url("http://example.com/x").unwrap().as_str(),
            "https://example.com/x"
        );
    }

    #[test]
    fn https_url_rejects_other_schemes() {
        assert!(https_url("ftp://x/").is_err());
        assert!(https_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn jwt_payload_padding_optional_and_shape_checked() {
        let p = URL_SAFE_NO_PAD.encode(br#"{"a":1}"#);
        assert_eq!(decode_jwt_payload(&format!("h.{p}.s")).unwrap()["a"], 1);
        assert_eq!(decode_jwt_payload(&format!("h.{p}==.s")).unwrap()["a"], 1);
        assert!(decode_jwt_payload("nodots").is_err());
        assert!(decode_jwt_payload("a.b.c.d").is_err());
    }

    #[test]
    fn catalog_requires_the_gzip_flag() {
        for flags in [serde_json::json!(""), "zip".into(), "gzipx".into()] {
            let mut c = fixture()["cat"].clone();
            c["config"]["remote"]["flags"] = flags.clone();
            assert!(parse_catalog(&c).is_err(), "{flags}");
        }
        let mut c = fixture()["cat"].clone();
        c["config"]["remote"]
            .as_object_mut()
            .unwrap()
            .remove("flags");
        assert!(parse_catalog(&c).is_err());
        let mut c = fixture()["cat"].clone();
        c["config"]["remote"]["flags"] = "x, gzip".into();
        assert!(parse_catalog(&c).is_ok());
    }

    #[test]
    fn metafile_requires_digests_and_sha256() {
        let mut m = fixture()["meta"].clone();
        m["pieces"]["digests"] = serde_json::json!([]);
        assert!(parse_metafile(&m).is_err());
        let mut m = fixture()["meta"].clone();
        m["pieces"]["algorithm"] = "md5".into();
        assert!(parse_metafile(&m).is_err());
    }
}
