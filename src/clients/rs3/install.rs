//! Download, verify and install a game client from the list that Jagex
//! publishes for macOS (an app folder) and Windows (a program, perhaps with a
//! library).
//!
//! Trust chain: every piece is pinned by a SHA-256 digest from the metafile
//! (over TLS), the assembled game must pass the strict code-signature
//! check, and only then does it replace the current install.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use url::Url;

use super::Rs3Error;
use super::manifest::{
    Metafile, decode_jwt_payload, https_url, parse_catalog, parse_metafile, parse_production,
};
use crate::clients::Rs3Installer;
use crate::clients::download::{HttpWeb, Web};
use crate::files::{patiently, remove};
use crate::platform;
use crate::verify::VerifyError;

const MAX_PIECE_DOWNLOAD: u64 = 16 * 1024 * 1024;
const MAX_DOCUMENT: u64 = 1024 * 1024;
const MAX_PIECE_DECOMPRESSED: u64 = 64 * 1024 * 1024;
const MAX_TOTAL: u64 = 200 * 1024 * 1024;
const PIECE_HEADER_LEN: usize = 6;
/// A new version while it is made.
const STAGING: &str = ".staging";
/// The same once it is checked, while its parts go to their place.
const SWAPPING: &str = ".swapping";

/// An app folder, program or library.
#[derive(Clone, Copy)]
pub struct Part {
    pub name: &'static str,
    /// Whether it is signed by its maker.
    pub verify: fn(&Path) -> Result<(), VerifyError>,
}

impl Part {
    fn old(&self, install_dir: &Path) -> PathBuf {
        install_dir.join(format!("{}.old", self.name))
    }
}

/// What differs per game and system.
#[derive(Clone, Copy)]
pub struct Layout {
    /// What Jagex's list holds, and nothing else.
    pub parts: &'static [Part],
    pub manifest_url: &'static str,
}

impl Layout {
    fn verify(&self, dir: &Path) -> Result<(), VerifyError> {
        let mut parts = self.parts.iter();
        parts.try_for_each(|part| (part.verify)(&dir.join(part.name)))
    }

    /// Where a file from Jagex's list goes: one of the parts or inside it.
    fn place(&self, name: &str) -> Result<PathBuf, Rs3Error> {
        let top = name.split('/').next();
        let part = self.parts.iter().find(|part| Some(part.name) == top);
        safe_relative_path(name, part.map_or("", |part| part.name))
    }
}

/// The real installer.
pub struct FetchInstaller<F> {
    pub fetch: F,
    pub layout: Layout,
}

impl<F: Fetch> Rs3Installer for FetchInstaller<F> {
    fn ensure(
        &self,
        dir: &Path,
        installed_id: Option<&str>,
        progress: &dyn Fn(f32),
    ) -> Result<InstallOutcome, Rs3Error> {
        ensure_installed(&self.fetch, &self.layout, dir, installed_id, progress)
    }
}

pub trait Fetch: Send + Sync {
    /// Calls `received` each time that data comes in.
    fn get(&self, url: &Url, received: &dyn Fn()) -> Result<Vec<u8>, Rs3Error>;
}

/// Everything comes from one host, so there `HttpWeb::without_redirects`.
impl Fetch for HttpWeb {
    fn get(&self, url: &Url, received: &dyn Fn()) -> Result<Vec<u8>, Rs3Error> {
        let limit = if url.path().ends_with(".solidpiece") {
            MAX_PIECE_DOWNLOAD
        } else {
            MAX_DOCUMENT
        };
        Ok(Web::get(self, url, limit, &|_| received())?.body)
    }
}

pub fn piece_url(base: &Url, piece_format: &str, digest: &[u8; 32]) -> Url {
    let full = crate::hex(digest);
    let rel = piece_format
        .replace("{SubString:0,2,{TargetDigest}}", &full[..2])
        .replace("{TargetDigest}", &full);
    base.join(&rel).unwrap_or_else(|_| base.clone())
}

/// Strip the 6-byte header, gunzip (bounded), and require
/// SHA-256(decompressed) == `digest`.
pub fn decode_piece(raw: &[u8], digest: &[u8; 32]) -> Result<Vec<u8>, Rs3Error> {
    let body = raw
        .get(PIECE_HEADER_LEN..)
        .ok_or_else(|| Rs3Error::Malformed("piece shorter than its header".into()))?;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(body)
        .take(MAX_PIECE_DECOMPRESSED + 1)
        .read_to_end(&mut out)
        .map_err(|e| Rs3Error::Malformed(format!("piece can't be unpacked: {e}")))?;
    if out.len() as u64 > MAX_PIECE_DECOMPRESSED {
        return Err(Rs3Error::TooLarge("decompressed piece".into()));
    }
    if Sha256::digest(&out).as_slice() != digest {
        return Err(Rs3Error::DigestMismatch);
    }
    Ok(out)
}

/// `entry` itself or something under it: only normal components, no `.`/`..`/
/// empty segments and no absolute paths.
pub fn safe_relative_path(name: &str, entry: &str) -> Result<PathBuf, Rs3Error> {
    let under_entry = !entry.is_empty()
        && name
            .strip_prefix(entry)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let bad = |s: &str| matches!(s, "" | "." | "..") || s.contains(['\0', '\\', ':']);
    if !under_entry || name.split('/').any(bad) {
        let shown: String = name
            .chars()
            .take(100)
            .map(|c| if c.is_ascii_graphic() { c } else { '?' })
            .collect();
        return Err(Rs3Error::UnsafePath(shown));
    }
    Ok(PathBuf::from(name))
}

fn total_size(meta: &Metafile) -> Result<u64, Rs3Error> {
    let mut total = 0u64;
    for f in &meta.files {
        total = total
            .checked_add(f.size)
            .filter(|t| *t <= MAX_TOTAL)
            .ok_or_else(|| Rs3Error::TooLarge("the game".into()))?;
    }
    Ok(total)
}

/// Write the files back-to-back from the concatenated pieces under `dest`.
/// Regular files only; existing paths and symlinks are never followed.
pub fn assemble(
    meta: &Metafile,
    layout: &Layout,
    pieces: &[Vec<u8>],
    dest: &Path,
) -> Result<(), Rs3Error> {
    let expected = total_size(meta)?;
    let actual: u64 = pieces.iter().map(|p| p.len() as u64).sum();
    if actual != expected {
        return Err(Rs3Error::SizeMismatch { expected, actual });
    }
    // Validate every path before touching the disk.
    let paths = meta
        .files
        .iter()
        .map(|f| layout.place(&f.name))
        .collect::<Result<Vec<_>, _>>()?;
    let data = pieces.concat();
    let mut offset = 0usize;
    for (f, rel) in meta.files.iter().zip(paths) {
        let size = usize::try_from(f.size).map_err(|_| Rs3Error::TooLarge(f.name.clone()))?;
        let bytes = &data[offset..offset + size];
        offset += size;
        let target = dest.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = platform::create_file(&target, f.attr & 4 != 0)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum InstallOutcome {
    UpToDate,
    Installed { id: String, version: String },
}

fn fetch_doc(fetch: &dyn Fetch, url: &Url) -> Result<serde_json::Value, Rs3Error> {
    let bytes = fetch.get(url, &|| {})?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| Rs3Error::Malformed("document is not UTF-8".into()))?;
    decode_jwt_payload(text)
}

fn is_hex_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn ensure_installed(
    fetch: &dyn Fetch,
    layout: &Layout,
    install_dir: &Path,
    installed_id: Option<&str>,
    progress: &dyn Fn(f32),
) -> Result<InstallOutcome, Rs3Error> {
    recover_interrupted_swap(layout, install_dir, &|a, b| fs::rename(a, b));
    let manifest_url = https_url(layout.manifest_url)?;
    let manifest = fetch_doc(fetch, &manifest_url)?;
    let prod = parse_production(
        manifest
            .pointer("/environments/production")
            .ok_or_else(|| Rs3Error::Malformed("no production environment".into()))?,
    )?;
    // The id comes from the network and names a directory: hex only.
    if !is_hex_id(&prod.id) {
        return Err(Rs3Error::Malformed("production id is not hex".into()));
    }
    // A damaged copy is downloaded again.
    if installed_id == Some(prod.id.as_str()) && layout.verify(install_dir).is_ok() {
        return Ok(InstallOutcome::UpToDate);
    }

    let catalog_url = manifest_url
        .join(&format!("catalog/{}/catalog.json", prod.id))
        .map_err(|e| Rs3Error::BadUrl(e.to_string()))?;
    let catalog_doc = fetch_doc(fetch, &catalog_url)?;
    if catalog_doc.get("id").and_then(|v| v.as_str()) != Some(prod.id.as_str()) {
        return Err(Rs3Error::Malformed(
            "catalog id differs from production".into(),
        ));
    }
    let catalog = parse_catalog(&catalog_doc)?;
    // Everything must come from the same CDN host as the manifest.
    for u in [&catalog.metafile, &catalog.base_url] {
        if u.host_str() != manifest_url.host_str() {
            return Err(Rs3Error::BadUrl(u.to_string()));
        }
    }
    let meta_doc = fetch_doc(fetch, &catalog.metafile)?;
    if meta_doc.get("id").and_then(|v| v.as_str()) != Some(prod.id.as_str()) {
        return Err(Rs3Error::Malformed(
            "metafile id differs from production".into(),
        ));
    }
    let meta = parse_metafile(&meta_doc)?;
    let total = total_size(&meta)?;

    let staging = install_dir.join(STAGING);
    let result = stage_and_swap(
        fetch,
        layout,
        &catalog,
        &meta,
        total,
        &staging,
        install_dir,
        progress,
    );
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result?;
    Ok(InstallOutcome::Installed {
        id: prod.id,
        version: prod.version,
    })
}

#[allow(clippy::too_many_arguments)]
fn stage_and_swap(
    fetch: &dyn Fetch,
    layout: &Layout,
    catalog: &super::manifest::Catalog,
    meta: &Metafile,
    total: u64,
    staging: &Path,
    install_dir: &Path,
    progress: &dyn Fn(f32),
) -> Result<(), Rs3Error> {
    let mut pieces = Vec::with_capacity(meta.digests.len());
    let mut done = 0u64;
    let share = |done: u64| (done as f32 / total.max(1) as f32).min(1.0);
    progress(0.0);
    for digest in &meta.digests {
        let url = piece_url(&catalog.base_url, &catalog.piece_format, digest);
        if url.scheme() != "https" || url.host_str() != catalog.base_url.host_str() {
            return Err(Rs3Error::BadUrl(url.to_string()));
        }
        // A piece counts when it is there. Until then this shows that data comes in.
        let piece = fetch.get(&url, &|| progress(share(done)))?;
        let piece = decode_piece(&piece, digest)?;
        done += piece.len() as u64;
        if done > total {
            return Err(Rs3Error::SizeMismatch {
                expected: total,
                actual: done,
            });
        }
        pieces.push(piece);
        progress(share(done));
    }

    if staging.exists() {
        fs::remove_dir_all(staging)?;
    }
    fs::create_dir_all(staging)?;
    assemble(meta, layout, &pieces, staging)?;
    layout.verify(staging)?;

    swap_into_place(layout, staging, install_dir)?;
    progress(1.0);
    Ok(())
}

fn swap_into_place(layout: &Layout, staging: &Path, install_dir: &Path) -> Result<(), Rs3Error> {
    swap_with(layout, staging, install_dir, &|a, b| fs::rename(a, b))
}

/// Replace the installed game with the one in `staging`, keeping the previous
/// install as `.old` until the new one is in place.
fn swap_with(
    layout: &Layout,
    staging: &Path,
    install_dir: &Path,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), Rs3Error> {
    for part in layout.parts {
        remove(&part.old(install_dir))?;
    }
    // From here on `recover_interrupted_swap` knows what was going on.
    let swapping = install_dir.join(SWAPPING);
    remove(&swapping)?;
    // Windows refuses while a virus scanner reads what was just written.
    patiently(|| fs::rename(staging, &swapping))?;
    let mut undo = vec![];
    let result = layout.parts.iter().try_for_each(|part| {
        let current = install_dir.join(part.name);
        if current.exists() {
            let old = part.old(install_dir);
            rename(&current, &old)?;
            undo.push((current.clone(), Some(old)));
        }
        rename(&swapping.join(part.name), &current)?;
        if undo.last().is_none_or(|(path, _)| *path != current) {
            undo.push((current, None));
        }
        Ok::<_, std::io::Error>(())
    });
    if let Err(e) = result {
        for (current, old) in undo.into_iter().rev() {
            let back = remove(&current).and_then(|()| match old {
                Some(old) => rename(&old, &current),
                None => Ok(()),
            });
            if let Err(r) = back {
                return Err(Rs3Error::RestoreFailed {
                    update: e.to_string(),
                    restore: r.to_string(),
                });
            }
        }
        let _ = remove(&swapping);
        return Err(e.into());
    }
    let _ = remove(&swapping);
    // Windows keeps a game that is still running; the next update removes it.
    for part in layout.parts {
        let _ = remove(&part.old(install_dir));
    }
    Ok(())
}

/// After a crash, all parts are those of one version again, and nothing stays
/// behind.
fn recover_interrupted_swap(
    layout: &Layout,
    install_dir: &Path,
    rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>,
) {
    let swapping = install_dir.join(SWAPPING);
    let waits = |part: &Part| swapping.join(part.name).exists();
    // When everything is back after a failure, a file that was in use can
    // still wait there.
    let has_moved =
        |part: &Part| part.old(install_dir).exists() || !install_dir.join(part.name).exists();
    let is_halfway = layout.parts.iter().any(waits) && layout.parts.iter().any(has_moved);
    // In the reverse order, so that a stop halfway here looks like an earlier
    // one in the swap itself.
    for part in layout.parts.iter().rev() {
        let current = install_dir.join(part.name);
        let old = part.old(install_dir);
        // A new part without an old one was moved in already.
        if is_halfway && (old.exists() || !waits(part)) {
            let _ = remove(&current);
        }
        if !current.exists() && old.exists() {
            let _ = rename(&old, &current);
        }
    }
    let _ = remove(&swapping);
    // Up to 0.5.0 the name had the version in it.
    for entry in fs::read_dir(install_dir).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(STAGING) {
            let _ = remove(&entry.path());
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::panic::AssertUnwindSafe;
    use std::sync::Mutex;

    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use serde_json::{Value, json};

    use super::*;
    use crate::clients::rs3::manifest::FileEntry;
    use crate::clients::rs3::manifest::tests::fixture;

    const OLD_DIR: &str = "RuneScape.app.old";
    const MANIFEST_URL: &str =
        "https://jagex.akamaized.net/direct6/runescape-mac/runescape-mac.json";

    fn refuse(app: &Path) -> Result<(), VerifyError> {
        Err(VerifyError::BadSignature {
            app: app.into(),
            detail: "test".into(),
        })
    }

    const LAYOUT: Layout = Layout {
        parts: &[Part {
            name: "RuneScape.app",
            verify: refuse,
        }],
        manifest_url: MANIFEST_URL,
    };

    /// Accepts only a game made by `dir_with(…, "old")`.
    const OLD_IS_SIGNED: Layout = Layout {
        parts: &[Part {
            name: "RuneScape.app",
            verify: |app| match fs::read(app.join("marker")) {
                Ok(marker) if marker == b"old" => Ok(()),
                _ => refuse(app),
            },
        }],
        ..LAYOUT
    };

    /// Installs today's version and finds nothing to do the second time.
    pub fn live(installer: &dyn Rs3Installer, wanted: &[&str]) {
        let dir = tempfile::tempdir().unwrap();
        let out = installer.ensure(dir.path(), None, &|_| {}).unwrap();
        let InstallOutcome::Installed { id, .. } = out else {
            panic!("{out:?}");
        };
        let files = fs::read_dir(dir.path()).unwrap();
        let mut files: Vec<_> = files.map(|f| f.unwrap().file_name()).collect();
        files.sort();
        let mut wanted = wanted.to_vec();
        wanted.sort();
        assert_eq!(files, wanted);
        let again = installer.ensure(dir.path(), Some(&id), &|_| {}).unwrap();
        assert_eq!(again, InstallOutcome::UpToDate);
    }

    fn gz(data: &[u8]) -> Vec<u8> {
        let mut e = GzEncoder::new(Vec::new(), Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    fn raw_piece(data: &[u8]) -> Vec<u8> {
        let mut v = vec![0x6e, 0x2b, 0x3b, 0x61, 0x00, 0x02];
        v.extend(gz(data));
        v
    }

    fn sha(data: &[u8]) -> [u8; 32] {
        Sha256::digest(data).into()
    }

    #[test]
    fn piece_url_format() {
        let base = Url::parse("https://jagex.akamaized.net/direct6/runescape-mac/").unwrap();
        let mut d = [0u8; 32];
        d[0] = 0xd6;
        d[1] = 0x3d;
        let u = piece_url(
            &base,
            "pieces/{SubString:0,2,{TargetDigest}}/{TargetDigest}.solidpiece",
            &d,
        );
        let full = crate::hex(&d);
        assert_eq!(
            u.as_str(),
            format!(
                "https://jagex.akamaized.net/direct6/runescape-mac/pieces/d6/{full}.solidpiece"
            )
        );
        assert!(full.starts_with("d63d"));
    }

    #[test]
    fn decode_piece_checks_decompressed_hash() {
        let raw = raw_piece(b"hello");
        assert_eq!(decode_piece(&raw, &sha(b"hello")).unwrap(), b"hello");
        assert!(matches!(
            decode_piece(&raw, &sha(&raw[6..])),
            Err(Rs3Error::DigestMismatch)
        ));
        assert!(decode_piece(&raw[..3], &sha(b"hello")).is_err());
    }

    #[test]
    fn safe_paths() {
        let ok = |name, entry| safe_relative_path(name, entry).is_ok();
        assert!(ok(
            "RuneScape.app/Contents/MacOS/RuneScape",
            "RuneScape.app"
        ));
        assert!(ok("RuneScape.exe", "RuneScape.exe"));
        for bad in [
            "../x",
            "RuneScape.app/../../x",
            "/etc/x",
            "RuneScape.app//x",
            "RuneScape.app/./x",
            "RuneScape.app/",
            "RuneScape.app/a\\..\\x",
            "RuneScape.app/C:x",
            "RuneScape.apple/x",
            "Other.app/x",
            "RuneScape.exe",
            "",
        ] {
            assert!(!ok(bad, "RuneScape.app"), "{bad}");
        }
    }

    fn meta2() -> Metafile {
        Metafile {
            files: vec![
                FileEntry {
                    name: "RuneScape.app/Contents/MacOS/RuneScape".into(),
                    size: 5,
                    attr: 5,
                },
                FileEntry {
                    name: "RuneScape.app/Contents/Info.plist".into(),
                    size: 4,
                    attr: 1,
                },
            ],
            digests: vec![[0; 32], [1; 32]],
        }
    }

    #[test]
    fn assemble_writes_files_and_modes() {
        let tmp = tempfile::tempdir().unwrap();
        // File 1 spans the two pieces.
        assemble(
            &meta2(),
            &LAYOUT,
            &[b"abc".to_vec(), b"defghi".to_vec()],
            tmp.path(),
        )
        .unwrap();
        let exe = tmp.path().join("RuneScape.app/Contents/MacOS/RuneScape");
        let plist = tmp.path().join("RuneScape.app/Contents/Info.plist");
        assert_eq!(fs::read(&exe).unwrap(), b"abcde");
        assert_eq!(fs::read(&plist).unwrap(), b"fghi");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&exe), 0o755);
            assert_eq!(mode(&plist), 0o644);
        }
    }

    #[test]
    fn assemble_rejects_size_mismatch_and_bad_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("d");
        fs::create_dir(&dest).unwrap();
        assert!(matches!(
            assemble(&meta2(), &LAYOUT, &[b"abc".to_vec()], &dest),
            Err(Rs3Error::SizeMismatch { .. })
        ));
        let mut m = meta2();
        m.files[1].name = "RuneScape.app/../../evil".into();
        assert!(assemble(&m, &LAYOUT, &[b"abcdefghi".to_vec()], &dest).is_err());
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn assemble_refuses_existing_symlink() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside");
        fs::write(&outside, b"keep").unwrap();
        let dest = tmp.path().join("d");
        fs::create_dir_all(dest.join("RuneScape.app/Contents/MacOS")).unwrap();
        std::os::unix::fs::symlink(
            &outside,
            dest.join("RuneScape.app/Contents/MacOS/RuneScape"),
        )
        .unwrap();
        assert!(assemble(&meta2(), &LAYOUT, &[b"abcdefghi".to_vec()], &dest).is_err());
        assert_eq!(fs::read(&outside).unwrap(), b"keep");
    }

    struct FakeFetch {
        docs: HashMap<String, Vec<u8>>,
        calls: Mutex<Vec<String>>,
    }

    impl Fetch for FakeFetch {
        fn get(&self, url: &Url, received: &dyn Fn()) -> Result<Vec<u8>, Rs3Error> {
            received();
            self.calls.lock().unwrap().push(url.to_string());
            self.docs
                .get(url.as_str())
                .cloned()
                .ok_or_else(|| Rs3Error::Http(format!("404 {url}")))
        }
    }

    fn jwt(v: &Value) -> Vec<u8> {
        format!("h.{}.s", URL_SAFE_NO_PAD.encode(v.to_string())).into_bytes()
    }

    fn wrap(prod: &Value) -> Value {
        json!({"environments": {"dev": {"id": "00", "version": "0"}, "production": prod}})
    }

    const ROOT: &str = "https://jagex.akamaized.net/direct6/runescape-mac/";

    fn fake_from(prod: Value, cat: Value, meta: Value, pieces: &[(String, Vec<u8>)]) -> FakeFetch {
        let id = prod["id"].as_str().unwrap().to_string();
        let mut docs = HashMap::new();
        docs.insert(MANIFEST_URL.to_string(), jwt(&wrap(&prod)));
        docs.insert(format!("{ROOT}catalog/{id}/catalog.json"), jwt(&cat));
        docs.insert(format!("{ROOT}metafile/{id}/metafile.json"), jwt(&meta));
        for (k, v) in pieces {
            docs.insert(k.clone(), v.clone());
        }
        FakeFetch {
            docs,
            calls: Mutex::new(vec![]),
        }
    }

    fn synthetic() -> FakeFetch {
        synthetic_with(|_, _| {})
    }

    /// The synthetic fixture with a hook to poison the catalog or metafile.
    fn synthetic_with(mutate: impl FnOnce(&mut Value, &mut Value)) -> FakeFetch {
        synthetic_from(b"not a real app", mutate)
    }

    fn synthetic_from(content: &[u8], mutate: impl FnOnce(&mut Value, &mut Value)) -> FakeFetch {
        let d = sha(content);
        let id = "ab12cd34";
        let prod = json!({"id": id, "version": "1.0"});
        let mut cat = json!({
            "id": id,
            "metafile": format!("http://jagex-akamai.aws.snxd.com/direct6/runescape-mac/metafile/{id}/metafile.json"),
            "config": {"remote": {
                "baseUrl": "http://jagex-akamai.aws.snxd.com/direct6/runescape-mac/",
                "flags": "gzip",
                "pieceFormat": "pieces/{SubString:0,2,{TargetDigest}}/{TargetDigest}.solidpiece"}}
        });
        let mut meta = json!({
            "id": id,
            "files": [{"attr": 1, "name": "RuneScape.app/Contents/Info.plist", "size": content.len()}],
            "pieces": {"algorithm": "sha256", "digests": [STANDARD.encode(d)]}
        });
        let url = piece_url(
            &Url::parse(ROOT).unwrap(),
            "pieces/{SubString:0,2,{TargetDigest}}/{TargetDigest}.solidpiece",
            &d,
        );
        mutate(&mut cat, &mut meta);
        fake_from(prod, cat, meta, &[(url.to_string(), raw_piece(content))])
    }

    #[test]
    fn ensure_installed_up_to_date_skips_download() {
        let f = fixture();
        let fake = fake_from(f["prod"].clone(), f["cat"].clone(), f["meta"].clone(), &[]);
        let tmp = tempfile::tempdir().unwrap();
        dir_with(tmp.path(), "RuneScape.app", "old");
        let id = f["prod"]["id"].as_str().unwrap();
        let ensure = || ensure_installed(&fake, &OLD_IS_SIGNED, tmp.path(), Some(id), &|_| {});
        assert_eq!(ensure().unwrap(), InstallOutcome::UpToDate);
        assert_eq!(fake.calls.lock().unwrap().len(), 1);
        // A damaged copy is fetched again; this fake has no pieces to give.
        dir_with(tmp.path(), "RuneScape.app", "damaged");
        assert!(matches!(ensure(), Err(Rs3Error::Http(_))));
    }

    #[test]
    fn failed_verify_keeps_old_install() {
        let fake = synthetic();
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("RuneScape.app");
        fs::create_dir(&old).unwrap();
        fs::write(old.join("marker"), b"old").unwrap();
        let err = ensure_installed(&fake, &LAYOUT, tmp.path(), Some("other"), &|_| {}).unwrap_err();
        assert!(matches!(err, Rs3Error::Verify(_)), "{err:?}");
        assert_eq!(fs::read(old.join("marker")).unwrap(), b"old");
        let names: Vec<_> = fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["RuneScape.app"]);
    }

    #[test]
    fn rejects_non_hex_production_id() {
        let mut fake = synthetic();
        fake.docs.insert(
            MANIFEST_URL.to_string(),
            jwt(&wrap(&json!({"id": "../evil", "version": "1"}))),
        );
        let tmp = tempfile::tempdir().unwrap();
        assert!(matches!(
            ensure_installed(&fake, &LAYOUT, tmp.path(), None, &|_| {}),
            Err(Rs3Error::Malformed(_))
        ));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_slow_piece_shows_that_data_still_comes_in() {
        let tmp = tempfile::tempdir().unwrap();
        let told = std::cell::RefCell::new(vec![]);
        let tell = |part| told.borrow_mut().push(part);
        let layout = Layout {
            parts: &[Part {
                name: "RuneScape.app",
                verify: |_| Ok(()),
            }],
            ..LAYOUT
        };
        ensure_installed(&synthetic(), &layout, tmp.path(), None, &tell).unwrap();
        let told = told.into_inner();
        // At the start, twice for each piece, and when it is in its place.
        let pieces = told.len() - 2;
        assert!(pieces >= 2 && pieces.is_multiple_of(2), "{told:?}");
        assert_eq!(told[..2], [0.0, 0.0], "the first piece isn't there yet");
        assert!(told.is_sorted() && told.ends_with(&[1.0, 1.0]), "{told:?}");
    }

    #[test]
    fn tampered_piece_is_rejected_before_staging() {
        let mut fake = synthetic();
        for v in fake.docs.values_mut() {
            if v.starts_with(&[0x6e, 0x2b]) {
                *v = raw_piece(b"tampered");
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        assert!(matches!(
            ensure_installed(&fake, &LAYOUT, tmp.path(), None, &|_| {}),
            Err(Rs3Error::DigestMismatch)
        ));
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    fn install_err(fake: &FakeFetch) -> Rs3Error {
        let tmp = tempfile::tempdir().unwrap();
        let err = ensure_installed(fake, &LAYOUT, tmp.path(), None, &|_| {}).unwrap_err();
        // Nothing is left behind on a refusal.
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
        err
    }

    fn fetched(fake: &FakeFetch, needle: &str) -> bool {
        fake.calls
            .lock()
            .unwrap()
            .iter()
            .any(|c| c.contains(needle))
    }

    #[test]
    fn metafile_on_another_host_is_refused_without_fetching_it() {
        let fake = synthetic_with(|cat, _| {
            cat["metafile"] = "https://evil.example/metafile/ab12cd34/metafile.json".into();
        });
        assert!(matches!(install_err(&fake), Rs3Error::BadUrl(_)));
        assert!(!fetched(&fake, "evil.example"));
    }

    #[test]
    fn base_url_on_another_host_is_refused() {
        let fake = synthetic_with(|cat, _| {
            cat["config"]["remote"]["baseUrl"] = "https://evil.example/".into();
        });
        assert!(matches!(install_err(&fake), Rs3Error::BadUrl(_)));
        assert!(!fetched(&fake, ".solidpiece"));
    }

    #[test]
    fn piece_url_on_another_host_is_refused_without_fetching_it() {
        // An absolute pieceFormat makes `join` leave the base host.
        let fake = synthetic_with(|cat, _| {
            cat["config"]["remote"]["pieceFormat"] =
                "https://evil.example/{TargetDigest}.solidpiece".into();
        });
        assert!(matches!(install_err(&fake), Rs3Error::BadUrl(_)));
        assert!(!fetched(&fake, "evil.example"));
    }

    #[test]
    fn plain_http_piece_url_is_refused() {
        let fake = synthetic_with(|cat, _| {
            cat["config"]["remote"]["pieceFormat"] =
                "http://jagex.akamaized.net/{TargetDigest}.solidpiece".into();
        });
        assert!(matches!(install_err(&fake), Rs3Error::BadUrl(_)));
    }

    #[test]
    fn catalog_id_must_match_production() {
        let fake = synthetic_with(|cat, _| cat["id"] = "ffff".into());
        let err = install_err(&fake);
        assert!(err.to_string().contains("catalog id"), "{err}");
        assert!(!fetched(&fake, "metafile.json"));
    }

    #[test]
    fn metafile_id_must_match_production() {
        let fake = synthetic_with(|_, meta| meta["id"] = "ffff".into());
        let err = install_err(&fake);
        assert!(err.to_string().contains("metafile id"), "{err}");
        assert!(!fetched(&fake, ".solidpiece"));
    }

    #[test]
    fn catalog_without_gzip_flag_is_refused_by_the_install() {
        let fake = synthetic_with(|cat, _| cat["config"]["remote"]["flags"] = "".into());
        assert!(matches!(install_err(&fake), Rs3Error::Malformed(_)));
        assert!(!fetched(&fake, ".solidpiece"));
    }

    #[test]
    fn non_sha256_metafile_is_refused_by_the_install() {
        let fake = synthetic_with(|_, meta| meta["pieces"]["algorithm"] = "md5".into());
        assert!(matches!(install_err(&fake), Rs3Error::Malformed(_)));
        assert!(!fetched(&fake, ".solidpiece"));
    }

    #[test]
    fn piece_larger_than_the_manifest_total_is_refused() {
        // The metafile declares 3 bytes; the (correctly hashed) piece has 14.
        let fake = synthetic_with(|_, meta| meta["files"][0]["size"] = 3.into());
        assert!(matches!(
            install_err(&fake),
            Rs3Error::SizeMismatch {
                expected: 3,
                actual: 14
            }
        ));
    }

    #[test]
    fn decompression_bomb_is_capped_before_hashing() {
        let bomb = raw_piece(&vec![0u8; (MAX_PIECE_DECOMPRESSED + 1) as usize]);
        assert!(bomb.len() < 1024 * 1024, "the bomb itself must be small");
        // The digest is irrelevant: the cap must trip first.
        assert!(matches!(
            decode_piece(&bomb, &[0; 32]),
            Err(Rs3Error::TooLarge(_))
        ));
    }

    #[test]
    fn total_size_cap_and_overflow_are_refused() {
        let entry = |size| FileEntry {
            name: "RuneScape.app/x".into(),
            size,
            attr: 1,
        };
        let meta = |sizes: &[u64]| Metafile {
            files: sizes.iter().map(|s| entry(*s)).collect(),
            digests: vec![[0; 32]],
        };
        assert_eq!(total_size(&meta(&[MAX_TOTAL])).unwrap(), MAX_TOTAL);
        assert!(matches!(
            total_size(&meta(&[MAX_TOTAL, 1])),
            Err(Rs3Error::TooLarge(_))
        ));
        assert!(matches!(
            total_size(&meta(&[u64::MAX, 1])),
            Err(Rs3Error::TooLarge(_))
        ));
    }

    fn dir_with(root: &Path, name: &str, marker: &str) {
        fs::create_dir_all(root.join(name)).unwrap();
        fs::write(root.join(name).join("marker"), marker).unwrap();
    }

    #[test]
    fn swap_replaces_existing_install() {
        let tmp = tempfile::tempdir().unwrap();
        dir_with(tmp.path(), "RuneScape.app", "old");
        dir_with(tmp.path(), ".staging-ab/RuneScape.app", "new");
        swap_into_place(&LAYOUT, &tmp.path().join(".staging-ab"), tmp.path()).unwrap();
        assert_eq!(
            fs::read(tmp.path().join("RuneScape.app/marker")).unwrap(),
            b"new"
        );
        assert!(!tmp.path().join(OLD_DIR).exists());
    }

    #[test]
    fn a_single_program_installs_and_updates() {
        let layout = Layout {
            parts: &[Part {
                name: "RuneScape.exe",
                verify: |_| Ok(()),
            }],
            ..LAYOUT
        };
        let game = |content: &[u8]| {
            synthetic_from(content, |_, meta| {
                meta["files"][0]["name"] = "RuneScape.exe".into();
            })
        };
        let tmp = tempfile::tempdir().unwrap();
        for content in [b"version 1", b"version 2"] {
            ensure_installed(&game(content), &layout, tmp.path(), None, &|_| {}).unwrap();
            assert_eq!(fs::read(tmp.path().join("RuneScape.exe")).unwrap(), content);
            assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
        }
        // The Mac's folder has no place on this system.
        assert!(matches!(
            ensure_installed(&synthetic(), &layout, tmp.path(), None, &|_| {}),
            Err(Rs3Error::UnsafePath(_))
        ));
    }

    /// A program with a library, as Old School has on Windows.
    const TWO: Layout = Layout {
        parts: &[
            Part {
                name: "game.exe",
                verify: |_| Ok(()),
            },
            Part {
                name: "library.dll",
                verify: |file| match fs::read(file) {
                    Ok(bytes) if bytes != b"bad" => Ok(()),
                    _ => refuse(file),
                },
            },
        ],
        ..LAYOUT
    };

    #[test]
    fn a_library_is_checked_and_replaced_together_with_its_program() {
        let game = |library: &[u8]| {
            let content = [b"program", library].concat();
            let size = library.len();
            synthetic_from(&content, |_, meta| {
                meta["files"] = json!([
                    {"name": "game.exe", "size": 7, "attr": 5},
                    {"name": "library.dll", "size": size, "attr": 5},
                ]);
            })
        };
        let tmp = tempfile::tempdir().unwrap();
        let install = |library| ensure_installed(&game(library), &TWO, tmp.path(), None, &|_| {});
        let library = || fs::read(tmp.path().join("library.dll")).unwrap();
        for version in [b"one".as_slice(), b"two"] {
            install(version).unwrap();
            assert_eq!(library(), version);
            assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
        }
        assert!(matches!(install(b"bad"), Err(Rs3Error::Verify(_))));
        assert_eq!(library(), b"two");
        fs::remove_file(tmp.path().join("library.dll")).unwrap();
        assert!(TWO.verify(tmp.path()).is_err());
    }

    #[test]
    fn a_failure_halfway_brings_every_part_back() {
        for (had_install, fails_at) in [(true, 2), (true, 3), (true, 4), (false, 2)] {
            let tmp = tempfile::tempdir().unwrap();
            let staging = tmp.path().join(".staging-ab");
            fs::create_dir(&staging).unwrap();
            for part in TWO.parts {
                fs::write(staging.join(part.name), "new").unwrap();
                if had_install {
                    fs::write(tmp.path().join(part.name), "old").unwrap();
                }
            }
            let n = std::cell::Cell::new(0);
            let rename = |a: &Path, b: &Path| {
                n.set(n.get() + 1);
                if n.get() == fails_at {
                    return Err(std::io::Error::other("boom"));
                }
                fs::rename(a, b)
            };
            swap_with(&TWO, &staging, tmp.path(), &rename).unwrap_err();
            for part in TWO.parts {
                let found = fs::read(tmp.path().join(part.name)).ok();
                assert_eq!(found, had_install.then(|| b"old".to_vec()), "{fails_at}");
                assert!(!part.old(tmp.path()).exists());
            }
        }
    }

    #[test]
    fn swap_failure_restores_old_install() {
        let tmp = tempfile::tempdir().unwrap();
        dir_with(tmp.path(), "RuneScape.app", "old");
        // Staging has no app, so the final rename fails.
        fs::create_dir(tmp.path().join(".staging-ab")).unwrap();
        assert!(swap_into_place(&LAYOUT, &tmp.path().join(".staging-ab"), tmp.path()).is_err());
        assert_eq!(
            fs::read(tmp.path().join("RuneScape.app/marker")).unwrap(),
            b"old"
        );
    }

    #[test]
    fn swap_rollback_failure_reports_both() {
        let tmp = tempfile::tempdir().unwrap();
        dir_with(tmp.path(), "RuneScape.app", "old");
        dir_with(tmp.path(), ".staging-ab/RuneScape.app", "new");
        let n = std::cell::Cell::new(0);
        let rename = |a: &Path, b: &Path| {
            n.set(n.get() + 1);
            if n.get() == 1 {
                fs::rename(a, b)
            } else {
                Err(std::io::Error::other("boom"))
            }
        };
        let err = swap_with(
            &LAYOUT,
            &tmp.path().join(".staging-ab"),
            tmp.path(),
            &rename,
        )
        .unwrap_err();
        assert!(matches!(err, Rs3Error::RestoreFailed { .. }), "{err:?}");
        assert!(err.to_string().contains("restoring"));
    }

    #[test]
    fn an_interrupted_swap_never_leaves_a_mix() {
        const PARTS: Layout = Layout {
            parts: &[
                Part {
                    name: "a",
                    verify: |_| Ok(()),
                },
                Part {
                    name: "b",
                    verify: |_| Ok(()),
                },
            ],
            ..LAYOUT
        };
        // What there is after every step, as (name, what it says).
        type Files = &'static [(&'static str, &'static str)];
        let steps: [(Files, &str); 7] = [
            (
                &[
                    ("a", "1"),
                    ("b", "1"),
                    (".swapping/a", "2"),
                    (".swapping/b", "2"),
                ],
                "1",
            ),
            (
                &[
                    ("a.old", "1"),
                    ("b", "1"),
                    (".swapping/a", "2"),
                    (".swapping/b", "2"),
                ],
                "1",
            ),
            (
                &[("a.old", "1"), ("a", "2"), ("b", "1"), (".swapping/b", "2")],
                "1",
            ),
            (
                &[
                    ("a.old", "1"),
                    ("a", "2"),
                    ("b.old", "1"),
                    (".swapping/b", "2"),
                ],
                "1",
            ),
            (
                &[("a.old", "1"), ("a", "2"), ("b.old", "1"), ("b", "2")],
                "2",
            ),
            // Everything is back after a failure, but one file was in use.
            (&[("a", "1"), ("b", "1"), (".swapping/b", "2")], "1"),
            // Done; a game that still runs keeps one of the old ones.
            (&[("a", "2"), ("b.old", "1"), ("b", "2")], "2"),
        ];
        for (files, version) in steps {
            let dir = tempfile::tempdir().unwrap();
            let path = |name: &str| dir.path().join(name);
            fs::create_dir(path(SWAPPING)).unwrap();
            fs::create_dir(path(".staging-ab")).unwrap();
            for (name, text) in files {
                fs::write(path(name), text).unwrap();
            }
            // The first time, the computer stops again halfway.
            let renamed = Cell::new(false);
            let stops = |from: &Path, to: &Path| {
                if renamed.replace(true) {
                    std::panic::resume_unwind(Box::new("stop"));
                }
                fs::rename(from, to)
            };
            let recover = || recover_interrupted_swap(&PARTS, dir.path(), &stops);
            let _ = std::panic::catch_unwind(AssertUnwindSafe(recover));
            recover_interrupted_swap(&PARTS, dir.path(), &|a, b| fs::rename(a, b));
            for part in ["a", "b"] {
                let says = fs::read_to_string(path(part)).unwrap();
                assert_eq!(says, version, "{part} of {files:?}");
            }
            assert!(!path(SWAPPING).exists() && !path(".staging-ab").exists());
        }
        // The very first install was interrupted: there is nothing yet.
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(SWAPPING)).unwrap();
        fs::write(dir.path().join(".swapping/b"), "1").unwrap();
        fs::write(dir.path().join("a"), "1").unwrap();
        recover_interrupted_swap(&PARTS, dir.path(), &|a, b| fs::rename(a, b));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn interrupted_swap_is_recovered() {
        let f = fixture();
        let fake = fake_from(f["prod"].clone(), f["cat"].clone(), f["meta"].clone(), &[]);
        let tmp = tempfile::tempdir().unwrap();
        dir_with(tmp.path(), OLD_DIR, "old");
        let id = f["prod"]["id"].as_str().unwrap();
        let out = ensure_installed(&fake, &OLD_IS_SIGNED, tmp.path(), Some(id), &|_| {}).unwrap();
        assert_eq!(out, InstallOutcome::UpToDate);
        assert_eq!(
            fs::read(tmp.path().join("RuneScape.app/marker")).unwrap(),
            b"old"
        );
    }

    #[test]
    fn unsafe_path_error_is_sanitised() {
        let name = format!("evil\n\u{1b}[31m{}", "x".repeat(500));
        let msg = safe_relative_path(&name, "RuneScape.app")
            .unwrap_err()
            .to_string();
        assert!(msg.len() < 200 && !msg.contains('\n') && !msg.contains('\u{1b}'));
    }
}
