//! Code-signature verification of the game binaries, and an allow-list guard on
//! the JVM arguments RuneLite's launcher would load from its bundle config.
//!
//! To allow a new RuneLite JVM option, edit [`vmarg_allowed`]: it is the only
//! place that decides which `vmArgs` may reach the JVM.

use std::path::{Path, PathBuf};

use super::consts::{
    JAGEX_TEAM_ID, OLD_SCHOOL_BUNDLE_ID, RS3_BUNDLE_ID, RUNELITE_BUNDLE_ID, RUNELITE_TEAM_ID,
};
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
const REQUIRED_VMARG: &str = "-XX:+DisableAttachMechanism";
const CONFIG_REL: &str = "Contents/Resources/config.json";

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

fn is_size(s: &str) -> bool {
    let digits = s.strip_suffix(['k', 'K', 'm', 'M', 'g', 'G']).unwrap_or(s);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

/// `<module>/<package>=ALL-UNNAMED`
fn is_module_grant(s: &str) -> bool {
    let Some(spec) = s.strip_suffix("=ALL-UNNAMED") else {
        return false;
    };
    matches!(spec.split_once('/'), Some((m, p)) if is_ident(m) && is_ident(p))
}

/// Allow-list: only these exact argument shapes may reach the JVM.
pub fn vmarg_allowed(arg: &str) -> bool {
    if arg == REQUIRED_VMARG
        || arg == "-Drunelite.launcher.nojvm=true"
        || arg == "-Drunelite.launcher.nojvm=false"
    {
        return true;
    }
    if let Some(v) = arg
        .strip_prefix("-Xmx")
        .or_else(|| arg.strip_prefix("-Xms"))
        .or_else(|| arg.strip_prefix("-Xss"))
    {
        return is_size(v);
    }
    if let Some(v) = arg.strip_prefix("-XX:CompileThreshold=") {
        return !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(v) = arg
        .strip_prefix("--add-opens=")
        .or_else(|| arg.strip_prefix("--add-exports="))
    {
        return is_module_grant(v);
    }
    false
}

/// Cap and sanitise an untrusted argument for display.
fn display_arg(arg: &str) -> String {
    arg.chars()
        .take(80)
        .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
        .collect()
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
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(VerifyError::MissingRequiredVmArg(REQUIRED_VMARG));
        }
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
    let Some(args) = cfg.vm_args else {
        return Err(VerifyError::MissingRequiredVmArg(REQUIRED_VMARG));
    };
    let mut has_required = false;
    for a in args {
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
        has_required |= s == REQUIRED_VMARG;
    }
    if has_required {
        Ok(())
    } else {
        Err(VerifyError::MissingRequiredVmArg(REQUIRED_VMARG))
    }
}

/// Top-level JSON object that refuses duplicate keys.
struct UniqueMap(Vec<(String, serde_json::Value)>);

impl<'de> serde::Deserialize<'de> for UniqueMap {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = UniqueMap;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut m: A,
            ) -> Result<UniqueMap, A::Error> {
                let mut out: Vec<(String, serde_json::Value)> = Vec::new();
                while let Some((k, v)) = m.next_entry::<String, serde_json::Value>()? {
                    if out.iter().any(|(e, _)| *e == k) {
                        return Err(serde::de::Error::custom("duplicate key"));
                    }
                    out.push((k, v));
                }
                Ok(UniqueMap(out))
            }
        }
        d.deserialize_map(V)
    }
}

fn is_empty_value(v: &serde_json::Value) -> bool {
    use serde_json::Value::*;
    match v {
        Null => true,
        String(s) => s.trim().is_empty(),
        Array(a) => a.is_empty(),
        Object(o) => o.is_empty(),
        _ => false,
    }
}

/// Every entry (a string, or a list of strings) must be allow-listed; entries
/// are split on whitespace the way a launcher command line would be.
fn jvm_arguments_allowed(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Null => true,
        serde_json::Value::String(s) => s.split_whitespace().all(vmarg_allowed),
        serde_json::Value::Array(a) => a.iter().all(|e| match e {
            serde_json::Value::String(s) => s.split_whitespace().all(vmarg_allowed),
            _ => false,
        }),
        _ => false,
    }
}

/// Guard on `<home>/.runelite/launcher/settings.json`, which RuneLite's launcher
/// reads when it can't write to the folder it starts in, and which can inject JVM
/// or client arguments. Call right before launch.
pub fn check_runelite_launcher_settings(home: &Path) -> Result<(), VerifyError> {
    let text = match std::fs::read_to_string(home.join(".runelite/launcher/settings.json")) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(VerifyError::ConfigUnreadable(e.kind().to_string())),
    };
    let UniqueMap(entries) = serde_json::from_str(&text).map_err(|_| {
        VerifyError::ConfigUnreadable("launcher settings.json is not a valid object".into())
    })?;
    for (key, value) in &entries {
        let safe = if key == "jvmArguments" {
            jvm_arguments_allowed(value)
        } else if key.to_lowercase().contains("argument") {
            is_empty_value(value)
        } else if key == "skipTlsVerification" || key == "debug" {
            matches!(
                value,
                serde_json::Value::Bool(false) | serde_json::Value::Null
            )
        } else if key == "launchMode" {
            matches!(value, serde_json::Value::Null)
                || matches!(value.as_str(), Some("FORK" | "JVM" | "REFLECT"))
        } else {
            true
        };
        if !safe {
            return Err(VerifyError::UnsafeLauncherSetting {
                key: display_arg(key),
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

    const TODAY: [&str; 6] = [
        "-XX:+DisableAttachMechanism",
        "-Drunelite.launcher.nojvm=true",
        "-Xmx768m",
        "-Xss2m",
        "-XX:CompileThreshold=1500",
        "--add-opens=java.desktop/com.apple.eawt=ALL-UNNAMED",
    ];

    #[test]
    fn todays_config_passes() {
        for a in TODAY {
            assert!(vmarg_allowed(a), "{a}");
        }
    }

    #[test]
    fn other_allowed_shapes() {
        for a in [
            "-Drunelite.launcher.nojvm=false",
            "-Xms64M",
            "-Xmx2g",
            "-Xss512",
            "--add-exports=java.base/sun.nio.ch=ALL-UNNAMED",
        ] {
            assert!(vmarg_allowed(a), "{a}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        for a in [
            "-javaagent:/tmp/x.jar",
            "-agentlib:jdwp=transport=dt_socket",
            "-agentpath:/tmp/a.dylib",
            "-Xbootclasspath/a:/tmp/x.jar",
            "--patch-module=java.base=/tmp/p",
            "-Djava.system.class.loader=Evil",
            "-Djava.security.manager=allow",
            "-XX:+EnableDynamicAgentLoading",
            "-Djava.class.path=/x",
            "-Dfoo=/Users/x/evil.jar",
            "-XX:OnOutOfMemoryError=sh -c x",
            "-XX:OnError=sh -c x",
            "-XX:VMOptionsFile=tmp/o",
            "-XX:Flags=tmp/f",
            "-Djava.library.path=tmp",
            "@args",
            "-p",
            "--module-path=tmp/m",
            "-Xmx",
            "-Xmxabc",
            "-Xmx12x",
            "-XX:CompileThreshold=",
            "-XX:CompileThreshold=1;x",
            "--add-opens=java.desktop/com.apple.eawt=SomeModule",
            "--add-opens=java.desktop=ALL-UNNAMED",
            "--add-opens=a/b/c=ALL-UNNAMED",
            "--add-opens=a b/c=ALL-UNNAMED",
            "-Drunelite.launcher.nojvm=maybe",
            "-XX:+DisableAttachMechanism ",
            "",
        ] {
            assert!(!vmarg_allowed(a), "{a}");
        }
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
    fn missing_required_arg_is_refused() {
        for cfg in [
            Some(r#"{"vmArgs":["-Xmx768m"]}"#),
            Some(r#"{"vmArgs":[]}"#),
            Some("{}"),
            None,
        ] {
            let d = bundle_with(cfg);
            assert!(
                matches!(
                    check_runelite_vmargs(d.path()),
                    Err(VerifyError::MissingRequiredVmArg(_))
                ),
                "{cfg:?}"
            );
        }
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
        assert_eq!(display_arg("\u{e9}\u{202e}x\n"), "??x?");
    }

    fn home_with(settings: Option<&str>) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        if let Some(c) = settings {
            std::fs::create_dir_all(d.path().join(".runelite/launcher")).unwrap();
            std::fs::write(d.path().join(".runelite/launcher/settings.json"), c).unwrap();
        }
        d
    }

    #[test]
    fn launcher_settings_guard() {
        for ok in [
            None,
            Some("{}"),
            Some(r#"{"jvmArguments":"-Xmx512m -Xss2m","clientArguments":"","debug":false}"#),
            Some(r#"{"jvmArguments":["-Xmx512m"],"launchMode":"JVM","skipTlsVerification":false}"#),
            Some(r#"{"theme":"dark","clientArguments":[]}"#),
        ] {
            let d = home_with(ok);
            assert!(check_runelite_launcher_settings(d.path()).is_ok(), "{ok:?}");
        }
        for bad in [
            r#"{"jvmArguments":"-javaagent:/x"}"#,
            r#"{"jvmArguments":"-Xmx512m -javaagent:/x"}"#,
            r#"{"jvmArguments":["-Xmx1g -javaagent:/x"]}"#,
            r#"{"jvmArguments":5}"#,
            r#"{"clientArguments":"--insecure-write-credentials"}"#,
            r#"{"ClientArguments":["--insecure-write-credentials"]}"#,
            r#"{"skipTlsVerification":true}"#,
            r#"{"debug":true}"#,
            r#"{"launchMode":"EVIL"}"#,
        ] {
            let d = home_with(Some(bad));
            assert!(
                matches!(
                    check_runelite_launcher_settings(d.path()),
                    Err(VerifyError::UnsafeLauncherSetting { .. })
                ),
                "{bad}"
            );
        }
        let d = home_with(Some(r#"{"debug":true}"#));
        match check_runelite_launcher_settings(d.path()) {
            Err(VerifyError::UnsafeLauncherSetting { key }) => assert_eq!(key, "debug"),
            other => panic!("{other:?}"),
        }
        for bad in [
            "{bad",
            "[]",
            "5",
            r#"{"clientArguments":"","clientArguments":"--x"}"#,
        ] {
            let d = home_with(Some(bad));
            assert!(
                matches!(
                    check_runelite_launcher_settings(d.path()),
                    Err(VerifyError::ConfigUnreadable(_))
                ),
                "{bad}"
            );
        }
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
