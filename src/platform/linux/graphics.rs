//! Which graphics card a program uses: variables that the driver reads. What
//! they are, the system's own service says.

use std::path::Path;
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::Duration;

use zbus::{Connection, OwnedVariant, Proxy};

use super::flatpak;
use crate::graphics::{Card, Driver, Found, Graphics, Kind};

const SERVICE: &str = "net.hadess.SwitcherooControl";
/// A game shouldn't wait for a service that doesn't answer.
const AT_MOST: Duration = Duration::from_secs(3);
/// What the service may set. A variable can also load code into a program.
const KNOWN: [&str; 7] = [
    "DRI_PRIME",
    "MESA_VK_DEVICE_SELECT",
    "VK_LOADER_DRIVERS_SELECT",
    "__GLX_VENDOR_LIBRARY_NAME",
    "__NV_PRIME_RENDER_OFFLOAD",
    "__NV_PRIME_RENDER_OFFLOAD_PROVIDER",
    "__VK_LAYER_NV_optimus",
];
/// Jagex's own advice: OpenGL by way of Vulkan.
const FIX: [(&str, &str); 2] = [
    ("MESA_LOADER_DRIVER_OVERRIDE", "zink"),
    ("GALLIUM_DRIVER", "zink"),
];
/// The driver in the kernel, which a sandbox shares.
const NVIDIA: &str = "/proc/driver/nvidia/version";
/// The drivers of a Flatpak.
const DRIVERS: &str = "/usr/lib/x86_64-linux-gnu/GL";

#[derive(Debug, Clone, PartialEq)]
struct Way {
    kind: Kind,
    variables: Vec<(String, String)>,
}

pub fn graphics(cards: Vec<Card>) -> Found {
    let ways = ways();
    let has = |kind| ways.iter().any(|way| way.kind == kind);
    let nvidia = nvidia_version();
    Found {
        can_choose: has(Kind::Fast) && has(Kind::Economical),
        driver: nvidia
            .as_deref()
            .filter(|_| flatpak::id().is_some())
            .map(|version| driver(version, Path::new(DRIVERS))),
        needs_fix: needs_fix(nvidia.as_deref()),
        cards,
    }
}

pub fn use_graphics(game: &mut Command, graphics: Graphics) {
    let needs_fix = || needs_fix(nvidia_version().as_deref());
    use_with(game, graphics, needs_fix, ways);
}

fn use_with(
    game: &mut Command,
    graphics: Graphics,
    needs_fix: impl Fn() -> bool,
    ways: impl Fn() -> Vec<Way>,
) {
    let kind = match graphics {
        Graphics::NvidiaFix(_) if needs_fix() => {
            game.envs(FIX);
            return;
        }
        // The same settings can be used on another computer or desktop.
        Graphics::NvidiaFix(kind) => kind,
        Graphics::Card(kind) => Some(kind),
        Graphics::Any => None,
    };
    if let Some(kind) = kind {
        put_on(game, kind, ways());
    }
}

fn put_on(game: &mut Command, kind: Kind, ways: Vec<Way>) {
    let Some(way) = ways.into_iter().find(|way| way.kind == kind) else {
        let why = "the system doesn't offer it";
        return crate::log::note("choosing a graphics card", &why);
    };
    // Lodestone itself may have been started on the other card.
    for name in KNOWN {
        game.env_remove(name);
    }
    game.envs(way.variables);
}

fn needs_fix(nvidia: Option<&str>) -> bool {
    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty());
    nvidia.is_some() && is_wayland
}

fn nvidia_version() -> Option<String> {
    version_in(&std::fs::read_to_string(NVIDIA).ok()?)
}

/// "580.95.05" from a line with much more.
fn version_in(text: &str) -> Option<String> {
    let line = text.lines().find(|line| line.starts_with("NVRM"))?;
    let is_version = |word: &&str| {
        let parts = word.split('.');
        word.contains('.') && { parts }
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    };
    line.split_whitespace().find(is_version).map(str::to_owned)
}

/// Flatpak has a package for every version, and games only work with the same.
fn driver(version: &str, drivers: &Path) -> Driver {
    let name = format!("nvidia-{}", version.replace('.', "-"));
    if drivers.join(&name).is_dir() {
        Driver::Fits {
            version: version.into(),
        }
    } else {
        Driver::Missing {
            command: format!("flatpak install flathub org.freedesktop.Platform.GL.{name}"),
        }
    }
}

/// Empty without the service.
fn ways() -> Vec<Way> {
    let (tell, told) = channel();
    std::thread::spawn(move || {
        let answer = zbus::block_on(async { ask(&Connection::system().await?).await });
        let _ = tell.send(answer);
    });
    let why: &dyn std::fmt::Display = match &told.recv_timeout(AT_MOST) {
        Ok(Ok(ways)) => return ways.clone(),
        Ok(Err(e)) => &e.to_string(),
        Err(e) => &e.to_string(),
    };
    crate::log::note("asking which graphics cards can be chosen", why);
    vec![]
}

type Properties = std::collections::HashMap<String, OwnedVariant>;

async fn ask(bus: &Connection) -> zbus::Result<Vec<Way>> {
    let service = Proxy::new(bus, SERVICE, "/net/hadess/SwitcherooControl", SERVICE).await?;
    let cards: Vec<Properties> = service.get_property("GPUs").await?;
    Ok(ways_of(&cards))
}

fn ways_of(cards: &[Properties]) -> Vec<Way> {
    let has_nvidia = cards
        .iter()
        .filter_map(words)
        .any(|words| is_nvidia(&words));
    let all = cards.iter();
    all.filter_map(|card| way(card, has_nvidia)).collect()
}

fn words(card: &Properties) -> Option<Vec<String>> {
    let words = card.get("Environment")?.try_clone().ok()?;
    Vec::try_from(words).ok()
}

fn is_nvidia(words: &[String]) -> bool {
    words.iter().any(|word| word == "__NV_PRIME_RENDER_OFFLOAD")
}

fn way(card: &Properties, has_nvidia: bool) -> Option<Way> {
    let is = |name: &str| card.get(name).and_then(|value| bool::try_from(value).ok());
    let words = words(card)?;
    let pairs = words.as_chunks::<2>().0.iter();
    let known = pairs.filter(|[name, _]| KNOWN.contains(&name.as_str()));
    // Older versions only tell which one the desktop uses. That can be the fast
    // one, and NVIDIA's has a variable of its own.
    let otherwise = || match has_nvidia {
        true => Some(is_nvidia(&words)),
        false => is("Default").map(|is_default| !is_default),
    };
    let is_fast = is("Discrete").or_else(otherwise)?;
    Some(Way {
        kind: if is_fast {
            Kind::Fast
        } else {
            Kind::Economical
        },
        variables: known
            .map(|[name, value]| (name.clone(), value.clone()))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use zbus::Variant;

    use super::*;

    fn card(about: &[(&str, bool)], environment: &[&str]) -> Properties {
        let environment: Vec<String> = environment.iter().map(|word| (*word).into()).collect();
        let about = about.iter().map(|(name, is)| (*name, Variant::from(*is)));
        about
            .chain([("Environment", Variant::from(environment))])
            .map(|(name, value)| (name.to_owned(), value.try_into().unwrap()))
            .collect()
    }

    #[test]
    fn only_known_variables_are_taken_from_the_service() {
        let found = way(
            &card(
                &[("Default", false), ("Discrete", true)],
                &[
                    "__NV_PRIME_RENDER_OFFLOAD",
                    "1",
                    "LD_PRELOAD",
                    "/evil.so",
                    "DRI_PRIME",
                ],
            ),
            true,
        );
        let wanted = Way {
            kind: Kind::Fast,
            variables: vec![("__NV_PRIME_RENDER_OFFLOAD".into(), "1".into())],
        };
        assert_eq!(found, Some(wanted));
    }

    #[test]
    fn an_older_service_only_tells_which_one_the_desktop_uses() {
        let kind = |is_default| {
            let card = card(&[("Default", is_default)], &[]);
            way(&card, false).unwrap().kind
        };
        assert_eq!(kind(true), Kind::Economical);
        assert_eq!(kind(false), Kind::Fast);
        assert_eq!(way(&card(&[], &[]), false), None);
        let nvidia = card(&[("Default", true)], &["__NV_PRIME_RENDER_OFFLOAD", "1"]);
        // Also when the desktop runs on NVIDIA's.
        let intel = card(&[("Default", false)], &["DRI_PRIME", "1"]);
        let kinds: Vec<_> = ways_of(&[intel, nvidia]).iter().map(|w| w.kind).collect();
        assert_eq!(kinds, [Kind::Economical, Kind::Fast]);
    }

    #[test]
    fn without_a_need_for_the_fix_the_chosen_card_counts() {
        let fast = || {
            vec![Way {
                kind: Kind::Fast,
                variables: vec![("DRI_PRIME".into(), "1".into())],
            }]
        };
        let sets = |needs_fix, name: &str| {
            let mut game = Command::new("game");
            let fix = Graphics::NvidiaFix(Some(Kind::Fast));
            use_with(&mut game, fix, || needs_fix, fast);
            game.get_envs()
                .any(|(set, value)| set == name && value.is_some())
        };
        assert!(sets(true, "GALLIUM_DRIVER") && !sets(true, "DRI_PRIME"));
        assert!(!sets(false, "GALLIUM_DRIVER") && sets(false, "DRI_PRIME"));
    }

    #[test]
    fn a_game_only_gets_the_variables_of_its_card() {
        let way = |kind, name: &str| Way {
            kind,
            variables: vec![(name.into(), "1".into())],
        };
        let ways = vec![
            way(Kind::Fast, "__NV_PRIME_RENDER_OFFLOAD"),
            way(Kind::Economical, "DRI_PRIME"),
        ];
        let mut game = Command::new("game");
        put_on(&mut game, Kind::Economical, ways.clone());
        let value = |name: &str| {
            let (_, value) = game.get_envs().find(|(set, _)| *set == name).unwrap();
            value.map(|value| value.to_str().unwrap().to_owned())
        };
        assert_eq!(value("DRI_PRIME").as_deref(), Some("1"));
        // Not the one that Lodestone may have itself.
        assert_eq!(value("__NV_PRIME_RENDER_OFFLOAD"), None);
        let mut game = Command::new("game");
        put_on(&mut game, Kind::Economical, ways[..1].to_vec());
        assert_eq!(game.get_envs().count(), 0);
    }

    #[test]
    fn the_version_of_nvidias_driver_is_found() {
        for line in [
            "NVRM version: NVIDIA UNIX x86_64 Kernel Module  580.95.05  Tue Sep 23 10:11:16 UTC 2025",
            "NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  580.95.05  Release Build",
        ] {
            let text = format!("{line}\nGCC version:  gcc version 14.2.1\n");
            assert_eq!(version_in(&text).as_deref(), Some("580.95.05"));
        }
        assert_eq!(version_in("GCC version:  gcc version 14.2.1"), None);
        assert_eq!(version_in(""), None);
    }

    #[test]
    fn a_sandbox_needs_the_same_driver() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nvidia-570-10")).unwrap();
        let command = "flatpak install flathub org.freedesktop.Platform.GL.nvidia-580-95-05";
        let missing = Driver::Missing {
            command: command.into(),
        };
        assert_eq!(driver("580.95.05", dir.path()), missing);
        let fits = Driver::Fits {
            version: "570.10".into(),
        };
        assert_eq!(driver("570.10", dir.path()), fits);
    }

    #[test]
    fn a_game_gets_nothing_unless_it_is_asked_for() {
        let mut game = Command::new("game");
        use_graphics(&mut game, Graphics::Any);
        assert_eq!(game.get_envs().count(), 0);
    }

    struct Service;

    #[zbus::interface(name = "net.hadess.SwitcherooControl")]
    impl Service {
        #[zbus(property, name = "GPUs")]
        fn gpus(&self) -> Vec<Properties> {
            vec![
                card(&[("Discrete", false)], &["DRI_PRIME", "pci-0000_00_02_0"]),
                card(&[("Discrete", true)], &["DRI_PRIME", "pci-0000_01_00_0"]),
            ]
        }
    }

    /// `dbus-run-session -- cargo test --lib platform::linux -- --ignored`
    #[test]
    #[ignore = "needs an empty D-Bus session"]
    fn the_service_is_understood() {
        let found = zbus::block_on(async {
            let builder = zbus::connection::Builder::session().name(SERVICE);
            let builder = builder.serve_at("/net/hadess/SwitcherooControl", Service);
            let _service = builder.build().await?;
            ask(&Connection::session().await?).await
        });
        let fast = found
            .unwrap()
            .into_iter()
            .find(|way| way.kind == Kind::Fast);
        let wanted = [("DRI_PRIME".to_owned(), "pci-0000_01_00_0".to_owned())];
        assert_eq!(fast.unwrap().variables, wanted);
    }
}
