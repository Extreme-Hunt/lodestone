//! Lodestone in a Flatpak: a sandbox with its own folders for settings and
//! data, and with a home folder that can be a new one at every start.

use std::path::{Path, PathBuf};

/// The name that the Flatpak has on this system, if this is one.
pub fn id() -> Option<String> {
    let inside = Path::new("/.flatpak-info").exists();
    std::env::var("FLATPAK_ID").ok().filter(|_| inside)
}

/// For what the games keep in the home folder. This one stays.
pub fn games_home() -> PathBuf {
    super::data_dir().with_file_name("home")
}

/// Where RuneScape unpacks itself. All sandboxes of Lodestone share one `/tmp`,
/// but none sees the programs of another. So each has a folder of its own there:
/// a Lodestone that is opened later must not clear away a game that still runs.
pub fn unpack_in() -> PathBuf {
    let info = std::fs::read_to_string("/.flatpak-info").unwrap_or_default();
    let sandbox = instance(&info).unwrap_or("0");
    std::env::temp_dir().join(format!("lodestone-{sandbox}"))
}

/// The number of this sandbox.
fn instance(info: &str) -> Option<&str> {
    let mut lines = info.lines();
    let id = lines.find_map(|line| line.strip_prefix("instance-id="))?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_of_the_sandbox_is_read() {
        let info = "[Application]\nname=x\n\n[Instance]\ninstance-id=1234\ninstance-path=/a\n";
        assert_eq!(instance(info), Some("1234"));
        for wrong in ["", "instance-id=", "instance-id=../x"] {
            assert_eq!(instance(wrong), None);
        }
    }
}
