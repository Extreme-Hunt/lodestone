//! Asking the desktop to open Lodestone by itself, for a Lodestone in a
//! sandbox (flatpak.rs): the desktop's own list isn't in there.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

use futures_util::StreamExt;
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

use crate::startup::Startup;

const DESKTOP: &str = "org.freedesktop.portal.Desktop";
/// Mostly it answers at once. When it asks the user first, the window
/// shouldn't stand still for as long as that takes.
const AT_MOST: Duration = Duration::from_secs(3);

/// The desktop doesn't tell whether Lodestone is on its list, so what it last
/// answered is kept. A change in the desktop's own settings doesn't show here.
pub struct PortalStartup {
    pub mark: PathBuf,
}

impl Startup for PortalStartup {
    fn is_on(&self) -> bool {
        self.mark.exists()
    }

    fn set(&self, on: bool) -> io::Result<()> {
        let mark = self.mark.clone();
        let (tell, told) = channel();
        std::thread::spawn(move || {
            let answer = zbus::block_on(request(on)).map_err(|e| {
                crate::log::note("asking the desktop to start Lodestone", &e);
                io::Error::other("your desktop can’t do that")
            });
            let done = answer.and_then(|is_allowed| {
                if !is_allowed {
                    let why = "your desktop didn’t allow it — let Lodestone run in the background in its settings for apps, then try again";
                    return Err(io::Error::other(why));
                }
                if !on {
                    return crate::files::remove(&mark);
                }
                if let Some(dir) = mark.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                crate::files::replace(&mark, b"")
            });
            // Too late if nobody waits any more; the mark is right then too.
            let _ = tell.send(done);
        });
        told.recv_timeout(AT_MOST).unwrap_or_else(|_| {
            let why =
                "your desktop hasn’t answered yet — answer its question, then look here again";
            Err(io::Error::other(why))
        })
    }
}

/// Returns whether it was allowed. If not, Lodestone may still be on the list, also
/// after switching it off: some desktops leave it there, and all say the same.
async fn request(on: bool) -> zbus::Result<bool> {
    let bus = Connection::session().await?;
    // The answer comes as a signal from an object that is named after us and
    // this word. Listening starts first, so that it can't be missed.
    let word = "lodestone";
    let us = bus.unique_name().map(ToString::to_string);
    let us = us.unwrap_or_default().replace(':', "").replace('.', "_");
    let path = format!("/org/freedesktop/portal/desktop/request/{us}/{word}");
    let answer = Proxy::new(&bus, DESKTOP, path, "org.freedesktop.portal.Request").await?;
    let mut answers = answer.receive_signal("Response").await?;

    let portal = Proxy::new(
        &bus,
        DESKTOP,
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.Background",
    )
    .await?;
    // It starts what the menu entry of the Flatpak starts.
    let options = HashMap::from([
        ("handle_token", Variant::from(word)),
        ("autostart", Variant::from(on)),
    ]);
    let _: OwnedObjectPath = portal.call("RequestBackground", &("", options)).await?;
    let Some(message) = answers.next().await else {
        return Ok(false);
    };
    let (code, results): (u32, HashMap<String, OwnedVariant>) = message.body().deserialize()?;
    let is_on = results.get("autostart").map(bool::try_from);
    Ok(code == 0 && matches!(is_on, Some(Ok(now)) if now == on))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use zbus::message::Header;

    use super::*;

    /// Allows it or not.
    struct Desktop(&'static AtomicBool);

    #[zbus::interface(name = "org.freedesktop.portal.Background")]
    impl Desktop {
        async fn request_background(
            &self,
            _window: &str,
            options: HashMap<String, OwnedVariant>,
            #[zbus(header)] header: Header<'_>,
            #[zbus(connection)] bus: &Connection,
        ) -> OwnedObjectPath {
            let us = header.sender().unwrap().to_string();
            let word = <&str>::try_from(&options["handle_token"]).unwrap();
            let path = format!(
                "/org/freedesktop/portal/desktop/request/{}/{word}",
                us.replace(':', "").replace('.', "_")
            );
            let on = bool::try_from(&options["autostart"]).unwrap();
            let answer = match self.0.load(Ordering::SeqCst) {
                true => (0u32, HashMap::from([("autostart", Variant::from(on))])),
                false => (1, HashMap::new()),
            };
            let request = "org.freedesktop.portal.Request";
            bus.emit_signal(
                Some(us.as_str()),
                path.as_str(),
                request,
                "Response",
                &answer,
            )
            .await
            .unwrap();
            OwnedObjectPath::try_from(path).unwrap()
        }
    }

    /// `dbus-run-session -- cargo test --lib portal -- --ignored`: on the user's
    /// own bus the real desktop would answer.
    #[test]
    #[ignore = "needs an empty D-Bus session"]
    fn the_desktop_is_asked_and_its_answer_kept() {
        static ALLOWS: AtomicBool = AtomicBool::new(true);
        let _desktop = zbus::block_on(async {
            let builder = zbus::connection::Builder::session().name(DESKTOP);
            let path = "/org/freedesktop/portal/desktop";
            builder.serve_at(path, Desktop(&ALLOWS)).build().await
        })
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let startup = PortalStartup {
            mark: dir.path().join("new/mark"),
        };
        for on in [true, false, true] {
            startup.set(on).unwrap();
            assert_eq!(startup.is_on(), on);
        }
        ALLOWS.store(false, Ordering::SeqCst);
        assert!(startup.set(false).is_err());
        assert!(startup.is_on());
    }
}
