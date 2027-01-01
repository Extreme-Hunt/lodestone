//! Whether the desktop is set to show less movement.

use zbus::{Connection, OwnedVariant, Proxy, Variant};

/// Asks the desktop's portal, which also answers inside a sandbox. No answer
/// means that movement is fine.
pub fn wants_less_motion() -> bool {
    zbus::block_on(async {
        let bus = Connection::session().await.ok()?;
        let settings = Proxy::new(
            &bus,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
        );
        let settings = settings.await.ok()?;
        let newer = read(&settings, "org.freedesktop.appearance", "reduced-motion").await;
        if let Some(wish) = newer {
            return Some(says_less(&wish));
        }
        let older = read(
            &settings,
            "org.gnome.desktop.interface",
            "enable-animations",
        )
        .await;
        older.map(|wish| says_less(&wish))
    })
    .unwrap_or(false)
}

/// `Read` is the older way, and the only one that every portal has.
async fn read(settings: &Proxy<'_>, group: &str, key: &str) -> Option<OwnedVariant> {
    settings.call("Read", &(group, key)).await.ok()
}

/// 1 for less movement, or whether there are animations at all. `Read` may
/// pack its answer twice.
fn says_less(wish: &Variant<'_>) -> bool {
    match wish {
        Variant::Variant(inner) => says_less(inner),
        Variant::U32(wish) => *wish == 1,
        Variant::Bool(has_animations) => !has_animations,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_to_say_it_are_understood() {
        for (wish, less) in [
            (Variant::from(1_u32), true),
            (Variant::from(0_u32), false),
            (Variant::from(false), true),
            (Variant::from(true), false),
            (Variant::from("no"), false),
        ] {
            assert_eq!(says_less(&wish), less, "{wish:?}");
            assert_eq!(says_less(&Variant::Variant(Box::new(wish))), less);
        }
    }
}
