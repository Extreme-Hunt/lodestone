//! Whether the game servers answer. Jagex's status page is kept by hand, so
//! Lodestone asks the servers themselves.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use super::Game;

/// The list of worlds that Old School itself reads.
pub const WORLD_LIST: &str = "https://www.runescape.com/g=oldscape/slr.ws?order=LPWM";
/// How many people play both games: "jQuery…(133589);". It only answers to a name
/// of this form.
pub const TOTAL: &str = "https://www.runescape.com/player_count.js?varname=iPlayerCount\
                         &callback=jQuery000000000000000_0000000000&_=0";
pub const MAX_BYTES: u64 = 512 * 1024;
const PORT: u16 = 43594;
const PATIENCE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Servers {
    /// With how many people are playing, when that is known.
    Online(Option<u32>),
    Offline,
    /// The check itself doesn't work, for example without internet.
    Unknown,
}

#[derive(Debug, PartialEq)]
struct World {
    host: String,
    /// Negative when the world is off.
    players: i16,
}

/// `list` and `total` are the files at `WORLD_LIST` and `TOTAL`. `answers` says
/// whether the server with that name does.
pub fn check(
    game: Game,
    list: Option<&[u8]>,
    total: Option<&[u8]>,
    answers: impl Fn(&str) -> bool,
) -> Servers {
    let worlds = list.and_then(parse);
    let old_school = worlds.as_deref().map(count);
    let mut hosts = usual_hosts(game);
    let mut players = old_school;
    if game != Game::OldSchool {
        // RuneScape has no list, but Jagex does count both games together.
        let both = total.and_then(parse_total);
        players = both
            .zip(old_school)
            .and_then(|(all, os)| all.checked_sub(os));
    } else if let Some(worlds) = worlds {
        let on: Vec<&World> = worlds.iter().filter(|w| w.players >= 0).collect();
        if on.is_empty() {
            return Servers::Offline;
        }
        // Far apart in the list, so one broken machine doesn't decide.
        let some = [0, on.len() / 2, on.len() - 1];
        hosts = some.map(|n| on[n].host.clone()).to_vec();
        hosts.dedup();
    }
    let any = |hosts: Vec<String>| hosts.iter().any(|host| answers(host));
    if any(hosts) {
        return Servers::Online(players);
    }
    // A firewall can block all games. When the other one answers, it's them.
    let other = match game {
        Game::OldSchool => Game::RuneScape,
        _ => Game::OldSchool,
    };
    if any(usual_hosts(other)) {
        Servers::Offline
    } else {
        Servers::Unknown
    }
}

fn usual_hosts(game: Game) -> Vec<String> {
    let names = match game {
        Game::OldSchool => ["oldschool2", "oldschool70", "oldschool93"],
        Game::RuneScape => ["lobby1", "world1", "world2"],
        // Its players run the servers.
        Game::Dragonwilds => return vec![],
    };
    names.map(|n| format!("{n}.runescape.com")).to_vec()
}

/// Opens a connection and closes it again.
pub fn answers(host: &str) -> bool {
    let Ok(addresses) = (host, PORT).to_socket_addrs() else {
        return false;
    };
    addresses
        .take(2)
        .any(|address| TcpStream::connect_timeout(&address, PATIENCE).is_ok())
}

fn count(worlds: &[World]) -> u32 {
    let players = worlds.iter().filter_map(|w| u32::try_from(w.players).ok());
    players.sum()
}

fn parse_total(bytes: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    let (_, number) = text.strip_suffix(");")?.split_once('(')?;
    number.parse().ok()
}

/// `None` when this isn't a list of worlds.
fn parse(bytes: &[u8]) -> Option<Vec<World>> {
    let mut rest = bytes;
    let length = u32::from_be_bytes(take(&mut rest)?);
    rest = rest.get(..usize::try_from(length).ok()?)?;
    let count = u16::from_be_bytes(take(&mut rest)?);
    let worlds: Option<Vec<World>> = (0..count).map(|_| world(&mut rest)).collect();
    worlds.filter(|worlds| !worlds.is_empty())
}

fn world(rest: &mut &[u8]) -> Option<World> {
    let _number: [u8; 2] = take(rest)?;
    let _kind: [u8; 4] = take(rest)?;
    let host = text(rest)?;
    let _activity = text(rest)?;
    let _country: [u8; 1] = take(rest)?;
    let players = i16::from_be_bytes(take(rest)?);
    // Lodestone connects to these, so only to Jagex.
    let name = host.strip_suffix(".runescape.com")?;
    let is_plain = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric());
    is_plain.then_some(World { host, players })
}

fn take<const N: usize>(rest: &mut &[u8]) -> Option<[u8; N]> {
    let (first, after) = rest.split_first_chunk()?;
    *rest = after;
    Some(*first)
}

/// Ends with a zero.
fn text(rest: &mut &[u8]) -> Option<String> {
    let end = rest.iter().position(|b| *b == 0)?;
    let text = rest[..end].iter().map(|b| char::from(*b)).collect();
    *rest = &rest[end + 1..];
    Some(text)
}

/// A list as Jagex sends it.
#[cfg(test)]
pub(crate) fn world_list(worlds: &[(&str, i16)]) -> Vec<u8> {
    let mut list = u16::try_from(worlds.len()).unwrap().to_be_bytes().to_vec();
    for (host, players) in worlds {
        list.extend([1, 0x89, 0, 0, 0, 0x80]);
        list.extend(host.bytes().chain([0]));
        list.extend(b"Trade - Members\0\x07");
        list.extend(players.to_be_bytes());
    }
    let mut file = u32::try_from(list.len()).unwrap().to_be_bytes().to_vec();
    file.extend(list);
    file.extend([0; 50]);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "oldschool1.runescape.com";
    const B: &str = "oldschool5.runescape.com";

    #[test]
    fn online_when_one_server_answers() {
        let list = world_list(&[(A, 1200), (B, 34), ("oldschool6.runescape.com", -1)]);
        let old_school = |host: &'static str| {
            check(Game::OldSchool, Some(&list), None, move |asked| {
                asked == host
            })
        };
        assert_eq!(old_school(A), Servers::Online(Some(1234)));
        assert_eq!(old_school(B), Servers::Online(Some(1234)));
        let runescape = check(Game::RuneScape, None, None, |h| h == "world2.runescape.com");
        assert_eq!(runescape, Servers::Online(None));
        let not_its_list = check(Game::RuneScape, Some(&list), None, |h| h == A);
        assert_eq!(not_its_list, Servers::Unknown);
        // Without a list the usual servers are asked.
        let blind = check(Game::OldSchool, None, None, |h| {
            h == "oldschool2.runescape.com"
        });
        assert_eq!(blind, Servers::Online(None));
    }

    #[test]
    fn offline_only_when_the_check_itself_works() {
        let list = world_list(&[(A, 1200), (B, 34)]);
        let only_runescape = |host: &str| !host.starts_with("oldschool");
        let only_old_school = |host: &str| host.starts_with("oldschool");
        let check = |game, answers: fn(&str) -> bool| check(game, Some(&list), None, answers);
        assert_eq!(check(Game::OldSchool, only_runescape), Servers::Offline);
        assert_eq!(check(Game::OldSchool, |_| false), Servers::Unknown);
        assert_eq!(
            super::check(Game::RuneScape, None, None, only_old_school),
            Servers::Offline
        );
        assert_eq!(
            super::check(Game::RuneScape, None, None, |_| false),
            Servers::Unknown
        );
        let off = world_list(&[(A, -1), (B, -1)]);
        let nobody = |_: &str| panic!("no need to ask");
        assert_eq!(
            super::check(Game::OldSchool, Some(&off), None, nobody),
            Servers::Offline
        );
    }

    #[test]
    fn runescape_is_what_old_school_leaves_of_the_total() {
        let list = world_list(&[(A, 1200), (B, 34), ("oldschool6.runescape.com", -1)]);
        let runescape =
            |list, total: &str| check(Game::RuneScape, list, Some(total.as_bytes()), |_| true);
        let count = |total: &str| runescape(Some(&list[..]), total);
        assert_eq!(count("jQuery00_00(5000);"), Servers::Online(Some(3766)));
        assert_eq!(count("jQuery00_00(1234);\n"), Servers::Online(Some(0)));
        // Not counted at the same moment, or something else entirely.
        for total in ["jQuery00_00(1000);", "jQuery00_00(-5);", "", "<html>(9)"] {
            assert_eq!(count(total), Servers::Online(None), "{total}");
        }
        assert_eq!(runescape(None, "a(5000);"), Servers::Online(None));
    }

    #[test]
    fn a_damaged_or_foreign_list_is_refused() {
        let list = world_list(&[(A, 1200), (B, 34)]);
        assert_eq!(parse(&list).unwrap().len(), 2);
        for end in 0..list.len() - 50 {
            assert_eq!(parse(&list[..end]), None, "{end}");
        }
        for host in [
            "example.com",
            "runescape.com",
            ".runescape.com",
            "a.b.runescape.com",
            "127.0.0.1",
            "evil.com/.runescape.com",
        ] {
            assert_eq!(parse(&world_list(&[(host, 1)])), None, "{host}");
        }
        assert_eq!(parse(&world_list(&[])), None);
        assert_eq!(parse(b"<html>Something else entirely</html>"), None);
    }

    #[test]
    #[ignore = "waits for servers that don't exist"]
    fn live_silence() {
        // The second address is reserved for examples; nothing is there.
        for host in ["nothing.invalid", "192.0.2.1"] {
            let start = std::time::Instant::now();
            assert!(!answers(host), "{host}");
            assert!(start.elapsed() < PATIENCE * 2, "{host}");
        }
    }

    #[test]
    #[ignore = "asks the real game servers"]
    fn live_servers() {
        use crate::clients::download::{HttpWeb, Web};
        let web = HttpWeb::without_redirects();
        let get = |url| {
            let url = url::Url::parse(url).unwrap();
            web.get(&url, MAX_BYTES, &|_| {}).unwrap().body
        };
        let (list, total) = (get(WORLD_LIST), get(TOTAL));
        println!("{} worlds", parse(&list).unwrap().len());
        for game in [Game::OldSchool, Game::RuneScape] {
            let servers = check(game, Some(&list), Some(&total), answers);
            println!("{}: {servers:?}", game.name());
            assert!(matches!(servers, Servers::Online(Some(1..))));
        }
    }
}
