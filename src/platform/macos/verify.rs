//! Code-signature verification of the game binaries, and an allow-list guard on
//! the JVM arguments RuneLite's launcher would load from its bundle config.

use std::path::{Path, PathBuf};

use super::consts::{
    JAGEX_TEAM_ID, OLD_SCHOOL_BUNDLE_ID, RS3_BUNDLE_ID, RUNELITE_BUNDLE_ID, RUNELITE_TEAM_ID,
};
use crate::clients::runelite::options::{display_arg, vmarg_allowed};
use crate::verify::VerifyError;
use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFRelease, CFType, CFTypeRef, TCFType};
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::error::CFErrorRef;
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::url::CFURL;
use security_framework::os::macos::code_signing::{Flags, SecRequirement, SecStaticCode};

/// Requirement text: this bundle id, signed by this Apple team (Developer ID).
fn requirement(bundle_id: &str, team_id: &str) -> String {
    format!(
        r#"identifier "{bundle_id}" and anchor apple generic and certificate leaf[subject.OU] = "{team_id}""#
    )
}
pub const CONFIG_REL: &str = "Contents/Resources/config.json";
/// The launch options that RuneLite saves in its own app.
pub const SETTINGS_REL: &str = "Contents/Resources/settings.json";

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecStaticCodeCheckValidityWithErrors(
        code: CFTypeRef,
        flags: u32,
        requirement: CFTypeRef,
        errors: *mut CFErrorRef,
    ) -> i32;
    static kSecCFErrorResourceAdded: CFStringRef;
    static kSecCFErrorResourceAltered: CFStringRef;
    static kSecCFErrorResourceMissing: CFStringRef;
}

unsafe extern "C" {
    fn CFErrorCopyUserInfo(err: CFErrorRef) -> CFDictionaryRef;
}

/// Resource problems reported by a failed strict validation.
#[derive(Debug, Default)]
struct ResourceProblems {
    modified: Vec<PathBuf>,
    added: Vec<PathBuf>,
    missing: Vec<PathBuf>,
    /// Any other reported problem key (seal, sideband, ...): never tolerated.
    other: bool,
}

const ERR_SEC_CS_BAD_RESOURCE: i32 = -67054;

/// Tolerate only a bad-resource failure whose sole problem is config.json.
fn tolerable(status: i32, p: &ResourceProblems, app: &Path) -> bool {
    status == ERR_SEC_CS_BAD_RESOURCE && only_config_modified(p, app)
}

/// Resolves symlinks in the directories leading to `path`, but not in its
/// last component, so `/tmp/x/config.json` and `/private/tmp/x/config.json`
/// compare equal while another file that links to config.json does not.
fn canonical_dir_path(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => std::fs::canonicalize(dir)
            .map(|d| d.join(name))
            .unwrap_or_else(|_| path.to_path_buf()),
        _ => path.to_path_buf(),
    }
}

/// The only tolerated problem: `Contents/Resources/config.json` modified.
/// Security reports paths in whichever form it resolved, which may differ
/// from the form `app` was given in, so both sides are canonicalised.
fn only_config_modified(p: &ResourceProblems, app: &Path) -> bool {
    let config = canonical_dir_path(&app.join(CONFIG_REL));
    !p.other
        && p.added.is_empty()
        && p.missing.is_empty()
        && !p.modified.is_empty()
        && p.modified.iter().all(|m| canonical_dir_path(m) == config)
}

/// The same, with or without an added `Contents/Resources/settings.json`.
fn only_by_runelite(p: &ResourceProblems, app: &Path) -> bool {
    let is =
        |rel: &str, found: &Path| canonical_dir_path(found) == canonical_dir_path(&app.join(rel));
    !p.other
        && p.missing.is_empty()
        && !(p.modified.is_empty() && p.added.is_empty())
        && p.modified.iter().all(|m| is(CONFIG_REL, m))
        && p.added.iter().all(|a| is(SETTINGS_REL, a))
}

fn urls_of(value: &CFType) -> Vec<PathBuf> {
    if value.type_of() != CFArray::<CFType>::type_id() {
        return vec![PathBuf::from("?")];
    }
    // SAFETY: the type ID was checked just above.
    let arr: CFArray<CFType> =
        unsafe { CFArray::wrap_under_get_rule(value.as_CFTypeRef() as CFArrayRef) };
    arr.iter()
        .map(|item| {
            item.downcast::<CFURL>()
                .and_then(|u| u.absolute().to_path())
                .unwrap_or_else(|| PathBuf::from("?"))
        })
        .collect()
}

/// Read the resource problems out of the CFError's userInfo.
///
/// SAFETY: `err` must be a valid, owned CFError; it is released here.
unsafe fn problems_from_error(err: CFErrorRef) -> ResourceProblems {
    let mut out = ResourceProblems::default();
    // SAFETY: err is valid; CFErrorCopyUserInfo follows the create rule.
    let info = unsafe { CFErrorCopyUserInfo(err) };
    if info.is_null() {
        out.other = true;
    } else {
        // SAFETY: info is a +1 CFDictionary.
        let dict: CFDictionary<CFString, CFType> =
            unsafe { CFDictionary::wrap_under_create_rule(info) };
        // SAFETY: the extern statics are valid CFStrings for the process lifetime.
        let (added, altered, missing) = unsafe {
            (
                CFString::wrap_under_get_rule(kSecCFErrorResourceAdded),
                CFString::wrap_under_get_rule(kSecCFErrorResourceAltered),
                CFString::wrap_under_get_rule(kSecCFErrorResourceMissing),
            )
        };
        let (keys, values) = dict.get_keys_and_values();
        for (k, v) in keys.iter().zip(values.iter()) {
            // SAFETY: dictionary entries are valid CF objects.
            let (key, value) = unsafe {
                (
                    CFString::wrap_under_get_rule(*k as CFStringRef),
                    CFType::wrap_under_get_rule(*v as CFTypeRef),
                )
            };
            if key == altered {
                out.modified.extend(urls_of(&value));
            } else if key == added {
                out.added.extend(urls_of(&value));
            } else if key == missing {
                out.missing.extend(urls_of(&value));
            } else {
                out.other = true;
            }
        }
    }
    // SAFETY: we own the error returned by the Security call.
    unsafe { CFRelease(err as CFTypeRef) };
    out
}

fn bad(app: &Path, detail: impl Into<String>) -> VerifyError {
    VerifyError::BadSignature {
        app: app.to_path_buf(),
        detail: detail.into(),
    }
}

/// Only the OSStatus code is reported, never Apple's message text.
fn status_detail(code: i32) -> String {
    format!("OSStatus {code}")
}

fn verify(
    app: &Path,
    requirement: &str,
    flags: Flags,
    tolerate: impl Fn(i32, &ResourceProblems) -> bool,
) -> Result<(), VerifyError> {
    let url = CFURL::from_path(app, true).ok_or_else(|| bad(app, "path is not a valid URL"))?;
    let req: SecRequirement = requirement
        .parse()
        .map_err(|e: security_framework::base::Error| bad(app, status_detail(e.code())))?;
    let code = SecStaticCode::from_path(&url, Flags::NONE)
        .map_err(|e| bad(app, status_detail(e.code())))?;
    let mut err: CFErrorRef = std::ptr::null_mut();
    // SAFETY: code and req are live CF objects; err is a valid out-pointer.
    let status = unsafe {
        SecStaticCodeCheckValidityWithErrors(
            code.as_CFTypeRef(),
            flags.bits(),
            req.as_CFTypeRef(),
            &mut err,
        )
    };
    if status == 0 {
        if !err.is_null() {
            // SAFETY: we own any returned error.
            unsafe { CFRelease(err as CFTypeRef) };
        }
        return Ok(());
    }
    if err.is_null() {
        return Err(bad(app, status_detail(status)));
    }
    // SAFETY: err is a valid owned CFError.
    let problems = unsafe { problems_from_error(err) };
    if !tolerate(status, &problems) {
        return Err(bad(app, status_detail(status)));
    }
    // The resource failure stops validation early, so the requirement and the
    // structural checks have not run yet: run them now, with no tolerance.
    code.check_validity(
        Flags::STRICT_VALIDATE | Flags::CHECK_ALL_ARCHITECTURES | Flags::DO_NOT_VALIDATE_RESOURCES,
        &req,
    )
    .map_err(|e| bad(app, status_detail(e.code())))
}

fn full_check() -> Flags {
    Flags::STRICT_VALIDATE | Flags::CHECK_NESTED_CODE | Flags::CHECK_ALL_ARCHITECTURES
}

/// Full strict check. RuneLite's own launcher rewrites `config.json`, so a
/// modified `config.json` (and nothing else) is tolerated; its contents are
/// guarded separately by [`check_runelite_vmargs`].
pub fn verify_runelite(app: &Path) -> Result<(), VerifyError> {
    verify(
        app,
        &requirement(RUNELITE_BUNDLE_ID, RUNELITE_TEAM_ID),
        full_check(),
        |st, p| tolerable(st, p, app),
    )
}

/// The same for the user's own one: its settings window adds `settings.json`,
/// which has to be checked separately too.
pub fn verify_own_runelite(app: &Path) -> Result<(), VerifyError> {
    verify(
        app,
        &requirement(RUNELITE_BUNDLE_ID, RUNELITE_TEAM_ID),
        full_check(),
        |st, p| st == ERR_SEC_CS_BAD_RESOURCE && only_by_runelite(p, app),
    )
}

/// The same for one that was never started: nothing may differ.
pub fn verify_runelite_original(app: &Path) -> Result<(), VerifyError> {
    verify(
        app,
        &requirement(RUNELITE_BUNDLE_ID, RUNELITE_TEAM_ID),
        full_check(),
        |_, _| false,
    )
}

pub fn verify_rs3(app: &Path) -> Result<(), VerifyError> {
    verify(
        app,
        &requirement(RS3_BUNDLE_ID, JAGEX_TEAM_ID),
        full_check(),
        |_, _| false,
    )
}

pub fn verify_old_school(app: &Path) -> Result<(), VerifyError> {
    verify(
        app,
        &requirement(OLD_SCHOOL_BUNDLE_ID, JAGEX_TEAM_ID),
        full_check(),
        |_, _| false,
    )
}

/// Derived structs reject duplicate fields, so a repeated `vmArgs` cannot
/// show one list to this check and another to RuneLite's parser.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RuneLiteConfig {
    #[serde(rename = "vmArgs")]
    vm_args: Option<Vec<serde_json::Value>>,
}

pub fn check_runelite_vmargs(app: &Path) -> Result<(), VerifyError> {
    let path = app.join(CONFIG_REL);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => return Err(VerifyError::ConfigUnreadable(e.kind().to_string())),
    };
    if !text.trim_start().starts_with('{') {
        return Err(VerifyError::ConfigUnreadable(
            "config.json is not a JSON object".into(),
        ));
    }
    let cfg: RuneLiteConfig = serde_json::from_str(&text).map_err(|e| {
        let msg = e.to_string();
        VerifyError::ConfigUnreadable(if msg.contains("unknown field") {
            "unexpected setting in RuneLite config".into()
        } else if msg.contains("duplicate field") {
            "duplicate setting in RuneLite config".into()
        } else {
            "config.json is not valid".into()
        })
    })?;
    for a in cfg.vm_args.unwrap_or_default() {
        let Some(s) = a.as_str() else {
            return Err(VerifyError::ConfigUnreadable(
                "vmArgs contains a non-string entry".into(),
            ));
        };
        if !vmarg_allowed(s) {
            return Err(VerifyError::ForbiddenVmArg {
                arg: display_arg(s),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirement_text_is_unchanged() {
        assert_eq!(
            requirement(RUNELITE_BUNDLE_ID, RUNELITE_TEAM_ID),
            r#"identifier "net.runelite.launcher" and anchor apple generic and certificate leaf[subject.OU] = "3LYSNN53H8""#
        );
        assert_eq!(
            requirement(RS3_BUNDLE_ID, JAGEX_TEAM_ID),
            r#"identifier "com.jagex.RuneScape" and anchor apple generic and certificate leaf[subject.OU] = "UG2BR73SV5""#
        );
    }

    fn bundle_with(config: Option<&str>) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let res = d.path().join("Contents/Resources");
        std::fs::create_dir_all(&res).unwrap();
        if let Some(c) = config {
            std::fs::write(res.join("config.json"), c).unwrap();
        }
        d
    }

    #[test]
    fn check_reads_config_json() {
        let d = bundle_with(Some(
            r#"{"vmArgs":["-XX:+DisableAttachMechanism","-javaagent:/tmp/x.jar"]}"#,
        ));
        match check_runelite_vmargs(d.path()) {
            Err(VerifyError::ForbiddenVmArg { arg }) => assert_eq!(arg, "-javaagent:/tmp/x.jar"),
            other => panic!("{other:?}"),
        }
        let d = bundle_with(Some(
            r#"{"vmArgs":["-XX:+DisableAttachMechanism","-Xmx768m"]}"#,
        ));
        assert!(check_runelite_vmargs(d.path()).is_ok());
        let d = bundle_with(Some("{bad"));
        assert!(matches!(
            check_runelite_vmargs(d.path()),
            Err(VerifyError::ConfigUnreadable(_))
        ));
    }

    #[test]
    fn a_runelite_that_was_never_started_is_accepted() {
        for config in [
            r#"{"vmArgs":["-Xmx768m","-Xss2m","-XX:CompileThreshold=1500"]}"#,
            r#"{"vmArgs":[]}"#,
            "{}",
        ] {
            let d = bundle_with(Some(config));
            assert!(check_runelite_vmargs(d.path()).is_ok(), "{config}");
        }
        let without = check_runelite_vmargs(bundle_with(None).path());
        assert!(matches!(without, Err(VerifyError::ConfigUnreadable(_))));
    }

    #[test]
    fn unexpected_top_level_key_is_refused() {
        let d = bundle_with(Some(
            r#"{"vmArgs":["-XX:+DisableAttachMechanism"],"jvmPath":"/tmp/evil"}"#,
        ));
        match check_runelite_vmargs(d.path()) {
            Err(VerifyError::ConfigUnreadable(m)) => {
                assert_eq!(m, "unexpected setting in RuneLite config")
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn non_object_config_is_refused() {
        for cfg in [
            r#"[["-XX:+DisableAttachMechanism"]]"#,
            r#"["-XX:+DisableAttachMechanism"]"#,
        ] {
            let d = bundle_with(Some(cfg));
            assert!(matches!(
                check_runelite_vmargs(d.path()),
                Err(VerifyError::ConfigUnreadable(_))
            ));
        }
    }

    #[test]
    fn duplicate_vmargs_key_is_refused() {
        let d = bundle_with(Some(
            r#"{"vmArgs":["-XX:+DisableAttachMechanism","-javaagent:/tmp/x.jar"],"vmArgs":["-XX:+DisableAttachMechanism"]}"#,
        ));
        assert!(matches!(
            check_runelite_vmargs(d.path()),
            Err(VerifyError::ConfigUnreadable(_))
        ));
    }

    #[test]
    fn forbidden_arg_message_is_capped_and_sanitised() {
        let d = bundle_with(Some(&format!(
            r#"{{"vmArgs":["-XX:+DisableAttachMechanism","-Dx=\u001b[31m{}"]}}"#,
            "a".repeat(500)
        )));
        let Err(VerifyError::ForbiddenVmArg { arg }) = check_runelite_vmargs(d.path()) else {
            panic!("expected ForbiddenVmArg");
        };
        assert_eq!(arg.chars().count(), 80);
        assert!(arg.chars().all(|c| (' '..='~').contains(&c)));
    }

    fn app() -> PathBuf {
        PathBuf::from("/Applications/RuneLite.app")
    }

    fn p(rel: &str) -> PathBuf {
        app().join(rel)
    }

    #[test]
    fn tolerance_decision() {
        let ok = ResourceProblems {
            modified: vec![p(CONFIG_REL)],
            ..Default::default()
        };
        assert!(only_config_modified(&ok, &app()));
        let jar = ResourceProblems {
            modified: vec![p(CONFIG_REL), p("Contents/Resources/RuneLite.jar")],
            ..Default::default()
        };
        assert!(!only_config_modified(&jar, &app()));
        let added = ResourceProblems {
            modified: vec![p(CONFIG_REL)],
            added: vec![p("Contents/Resources/evil.dylib")],
            ..Default::default()
        };
        assert!(!only_config_modified(&added, &app()));
        let missing = ResourceProblems {
            modified: vec![p(CONFIG_REL)],
            missing: vec![p("Contents/Resources/RuneLite.jar")],
            ..Default::default()
        };
        assert!(!only_config_modified(&missing, &app()));
        let other = ResourceProblems {
            modified: vec![p(CONFIG_REL)],
            other: true,
            ..Default::default()
        };
        assert!(!only_config_modified(&other, &app()));
        assert!(!only_config_modified(&ResourceProblems::default(), &app()));
    }

    #[test]
    fn what_runelite_saves_in_its_own_app_is_accepted() {
        let with = |modified: &[&str], added: &[&str]| ResourceProblems {
            modified: modified.iter().map(|rel| p(rel)).collect(),
            added: added.iter().map(|rel| p(rel)).collect(),
            ..Default::default()
        };
        let (config, settings) = (CONFIG_REL, SETTINGS_REL);
        for good in [
            with(&[config], &[]),
            with(&[], &[settings]),
            with(&[config], &[settings]),
        ] {
            assert!(only_by_runelite(&good, &app()), "{good:?}");
        }
        let jar = "Contents/Resources/RuneLite.jar";
        for bad in [
            with(&[], &[]),
            with(&[settings], &[]),
            with(&[], &[config]),
            with(&[config, jar], &[settings]),
            with(&[], &[settings, "Contents/Resources/evil.dylib"]),
            with(&[], &["Contents/MacOS/settings.json"]),
            ResourceProblems {
                missing: vec![p(jar)],
                ..with(&[], &[settings])
            },
            ResourceProblems {
                other: true,
                ..with(&[], &[settings])
            },
        ] {
            assert!(!only_by_runelite(&bad, &app()), "{bad:?}");
        }
    }

    #[test]
    fn tolerance_requires_bad_resource_status() {
        let ok = ResourceProblems {
            modified: vec![p(CONFIG_REL)],
            ..Default::default()
        };
        assert!(tolerable(ERR_SEC_CS_BAD_RESOURCE, &ok, &app()));
        for st in [-67062, -67050, -67061, 1, -1] {
            assert!(!tolerable(st, &ok, &app()), "{st}");
        }
    }

    /// `<tmp>/real/RuneLite.app` with a config.json, and `<tmp>/link` -> `real`.
    fn symlinked_bundle() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real/RuneLite.app");
        std::fs::create_dir_all(real.join("Contents/Resources")).unwrap();
        std::fs::write(real.join(CONFIG_REL), "{}").unwrap();
        std::os::unix::fs::symlink(d.path().join("real"), d.path().join("link")).unwrap();
        let via_link = d.path().join("link/RuneLite.app");
        (d, real, via_link)
    }

    #[test]
    fn tolerance_matches_config_through_a_symlinked_path() {
        let (_d, real, via_link) = symlinked_bundle();
        let real = std::fs::canonicalize(real).unwrap();
        // Security reports the path one way, the app was given the other way.
        for (reported, given) in [(&real, &via_link), (&via_link, &real)] {
            let ok = ResourceProblems {
                modified: vec![reported.join(CONFIG_REL)],
                ..Default::default()
            };
            assert!(
                tolerable(ERR_SEC_CS_BAD_RESOURCE, &ok, given),
                "{reported:?} vs {given:?}"
            );
            let jar = ResourceProblems {
                modified: vec![
                    reported.join(CONFIG_REL),
                    reported.join("Contents/Resources/RuneLite.jar"),
                ],
                ..Default::default()
            };
            assert!(!tolerable(ERR_SEC_CS_BAD_RESOURCE, &jar, given));
        }
    }

    #[test]
    fn tolerance_does_not_resolve_a_symlink_named_config_json_elsewhere() {
        // A modified file elsewhere in the bundle that is a symlink to
        // config.json is still a different resource: not tolerated.
        let (_d, real, _) = symlinked_bundle();
        let alias = real.join("Contents/Resources/alias.json");
        std::os::unix::fs::symlink(real.join(CONFIG_REL), &alias).unwrap();
        let p = ResourceProblems {
            modified: vec![alias],
            ..Default::default()
        };
        assert!(!tolerable(ERR_SEC_CS_BAD_RESOURCE, &p, &real));
    }

    #[test]
    fn unsigned_dir_is_bad_signature() {
        let d = bundle_with(None);
        match verify_runelite(d.path()) {
            Err(VerifyError::BadSignature { detail, .. }) => {
                assert!(detail.starts_with("OSStatus "), "{detail}")
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    #[ignore]
    fn real_runelite_verifies() {
        verify_runelite(Path::new("/Applications/RuneLite.app")).unwrap();
    }

    #[test]
    #[ignore = "needs an app from RuneLite's .dmg in LODESTONE_TEST_RUNELITE_APP"]
    fn an_original_may_not_have_a_changed_config() {
        let original = std::env::var("LODESTONE_TEST_RUNELITE_APP").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("RuneLite.app");
        let copied = std::process::Command::new("/bin/cp")
            .arg("-Rcp")
            .args([Path::new(&original), &app])
            .status();
        assert!(copied.unwrap().success());
        verify_runelite(&app).unwrap();
        verify_runelite_original(&app).unwrap();
        let config = app.join(CONFIG_REL);
        let text = std::fs::read_to_string(&config).unwrap();
        std::fs::write(&config, text + " ").unwrap();
        verify_runelite(&app).unwrap();
        assert!(matches!(
            verify_runelite_original(&app),
            Err(VerifyError::BadSignature { .. })
        ));
    }

    #[test]
    #[ignore]
    fn real_runelite_fails_rs3_requirement() {
        assert!(verify_rs3(Path::new("/Applications/RuneLite.app")).is_err());
    }

    #[test]
    #[ignore]
    fn real_rs3_verifies() {
        let p = std::env::var("LODESTONE_TEST_RS3_APP").expect("set LODESTONE_TEST_RS3_APP");
        verify_rs3(Path::new(&p)).unwrap();
        assert!(verify_runelite(Path::new(&p)).is_err());
    }

    #[test]
    #[ignore]
    fn real_runelite_config_passes_guard() {
        check_runelite_vmargs(Path::new("/Applications/RuneLite.app")).unwrap();
    }
}
