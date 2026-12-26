//! For the tests in packaging/: replaces an installed Lodestone by a download,
//! the way Lodestone does it after its own checks.
//!
//!     install_update <installed program> <download>

use std::path::PathBuf;

use lodestone::feeds::update::Version;
use lodestone::platform::update::way;
use lodestone::update::Update;

fn main() {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(exe), Some(file)) = (args.next(), args.next()) else {
        panic!("usage: install_update <installed program> <download>");
    };
    let way = way(&exe).expect("this one can't be replaced");
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    assert!(name.ends_with(way.file()), "{name} isn't for it");
    // Next to a copy, as Lodestone has it in its own folder.
    let update = Update {
        version: Version::this(),
        sha256: String::new(),
        file: file.clone(),
    };
    way.install(&update).unwrap_or_else(|e| panic!("{e}"));
    println!("installed");
}
