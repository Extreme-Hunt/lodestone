//! `log.txt` in the settings folder: the causes that the window leaves out,
//! for when somebody reports a problem. It never leaves the computer by
//! itself. Nothing with a login or a name in it may be passed here.

use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

const MAX_BYTES: u64 = 200 * 1024;
const MAX_LINE: usize = 300;

static FILE: OnceLock<PathBuf> = OnceLock::new();
/// One line at a time.
static WRITING: Mutex<()> = Mutex::new(());

/// Until this is called, such as in tests, nothing is written.
pub fn start(dir: &Path) {
    if FILE.set(dir.join("log.txt")).is_err() {
        return;
    }
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Without the message: that can hold anything.
        if let Some(at) = info.location() {
            note("a bug in Lodestone", &at);
        }
        print(info);
    }));
}

/// `what` was being done, and what came in the way.
pub fn note(what: &str, cause: &dyn Display) {
    if let Some(path) = FILE.get() {
        let _one = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        // The log must never be a problem of its own.
        let _ = write(path, &line(what, &cause.to_string()));
    }
}

fn line(what: &str, cause: &str) -> String {
    let when = httpdate::fmt_http_date(SystemTime::now());
    let (version, os) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS);
    format!("{when}, {version} {os}, {what}: {}\n", clean(cause))
}

/// On one line, without the user's name in a path, and without what follows a
/// "?" or "#" in an address.
fn clean(text: &str) -> String {
    let words = without_home(text);
    let words = words
        .split_whitespace()
        .map(|word| word.split(['?', '#']).next().unwrap_or_default());
    let text = words.collect::<Vec<_>>().join(" ");
    let printable = text.chars().filter(|c| !c.is_control());
    printable.take(MAX_LINE).collect()
}

/// A cause may be written in Rust's own way, which doubles a "\\".
pub fn without_home(text: &str) -> String {
    let home = std::env::home_dir().filter(|home| home.file_name().is_some());
    let Some(home) = home else {
        return text.to_owned();
    };
    let doubled = format!("{home:?}");
    text.replace(doubled.trim_matches('"'), "~")
        .replace(&*home.to_string_lossy(), "~")
}

fn write(path: &Path, line: &str) -> std::io::Result<()> {
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        // The newer half stays.
        let old = fs::read(path)?;
        let half = &old[old.len() / 2..];
        let start = half.iter().position(|b| *b == b'\n').map_or(0, |n| n + 1);
        crate::files::replace(path, &half[start..])?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_holds_the_cause_but_no_query() {
        let line = line(
            "updating",
            "bad\nanswer from https://a.example/b?code=SEKRIT ok",
        );
        assert!(line.ends_with(", updating: bad answer from https://a.example/b ok\n"));
        assert!(line.contains(env!("CARGO_PKG_VERSION")));
        assert_eq!(clean(&"x".repeat(999)).len(), MAX_LINE);
    }

    #[test]
    fn a_line_does_not_name_the_user() {
        let file = std::env::home_dir().unwrap().join("Games").join("a.txt");
        let short = Path::new("~").join("Games").join("a.txt");
        let plain = format!("can't write {}", file.display());
        assert_eq!(clean(&plain), format!("can't write {}", short.display()));
        assert_eq!(clean(&format!("Io({file:?})")), format!("Io({short:?})"));
    }

    #[test]
    fn the_file_stays_small_and_keeps_the_newest_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.txt");
        for n in 0..5000 {
            write(&path, &format!("line {n} {}\n", "x".repeat(80))).unwrap();
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.len() as u64 <= MAX_BYTES + 200);
        assert!(text.starts_with("line ") && text.contains("line 4999 "));
        assert!(!text.contains("line 0 "));
    }
}
