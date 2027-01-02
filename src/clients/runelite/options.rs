//! What may reach the Java that RuneLite runs in. Its launcher keeps the
//! user's launch options in a file that can also hold Java's own.
//!
//! To allow a new Java option, edit [`vmarg_allowed`]: it is the only place
//! that decides which may reach the JVM.

use std::path::{Path, PathBuf};

use crate::verify::VerifyError;

pub const NO_ATTACH: &str = "-XX:+DisableAttachMechanism";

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
    if arg == NO_ATTACH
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
pub fn display_arg(arg: &str) -> String {
    arg.chars()
        .take(80)
        .map(|c| if (' '..='~').contains(&c) { c } else { '?' })
        .collect()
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

/// The folder in `home` with the options that the user chose for RuneLite's
/// launcher. It reads them from the folder it starts in or, when it can't
/// write there, from this one.
pub fn folder(home: &Path) -> PathBuf {
    home.join(".runelite").join("launcher")
}

/// Guard on `settings.json` in that folder, which can inject JVM or client
/// arguments. Call right before launch.
pub fn check(home: &Path) -> Result<(), VerifyError> {
    let text = match std::fs::read_to_string(folder(home).join("settings.json")) {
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
                || matches!(value.as_str(), Some("AUTO" | "FORK" | "JVM" | "REFLECT"))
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

    #[test]
    fn shown_arguments_are_plain_text() {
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
            // As RuneLite writes it after Save, with nothing changed.
            Some(
                r#"{"lastUpdateAttemptTime":0,"lastUpdateAttemptNum":0,"debug":false,"nodiffs":false,
                "skipTlsVerification":false,"noupdates":false,"safemode":false,"ipv4":false,"clientArguments":[],
                "jvmArguments":[],"hardwareAccelerationMode":"AUTO","launchMode":"AUTO"}"#,
            ),
        ] {
            let d = home_with(ok);
            assert!(check(d.path()).is_ok(), "{ok:?}");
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
                    check(d.path()),
                    Err(VerifyError::UnsafeLauncherSetting { .. })
                ),
                "{bad}"
            );
        }
        let d = home_with(Some(r#"{"debug":true}"#));
        match check(d.path()) {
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
                matches!(check(d.path()), Err(VerifyError::ConfigUnreadable(_))),
                "{bad}"
            );
        }
    }
}
