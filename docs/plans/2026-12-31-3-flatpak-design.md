# A Flatpak with every release

Date: 31 December 2026. Status: asked for by the owner as "a `.flatpak` file with every release".

## What

`lodestone-<version>-linux-x86_64.flatpak` on the release page, next to the other Linux downloads. Lodestone already knew how
to behave inside a Flatpak (its folders, starting by itself, RuneScape's unpacking); only the package was missing.

## Choices

- **The same program as the other downloads.** The recipe takes it from the `.tar.gz` and doesn't build it again.
  Building it in the SDK would give a second, slightly different program to test. Flathub will want that; this file doesn't.
- **GNOME's runtime.** The freedesktop one has no WebKitGTK, which the sign-in window needs.
- **X11 also on Wayland.** RuneLite, HDOS and RuneScape only know X11.
- **No access to the home folder.** What games keep there goes to a folder of the Flatpak. So it doesn't share plugins with a
  RuneLite outside it. Access to `~/.runelite` would share them, but the sandbox would then guard less.
- **The password store directly** (`org.freedesktop.secrets`), as outside a Flatpak. This lets it see the whole store, which
  Flatpak can't limit. The logins of an uninstalled Flatpak stay there.
- **No GTK2 or old OpenSSL.** Jagex's RuneScape file brings its own.

## Newer versions

A downloaded `.flatpak` is one file: `flatpak update` never finds a newer one, and a program can't replace itself in the
sandbox. So Lodestone tells about a new version there and offers Download, as in any copy that can't update itself. A Flatpak that
someone else builds, such as Flathub, isn't made by `package.sh` and leaves that to the store, as before.

An own place for updates would be possible, but needs a server with a signed list that must keep working for years.

## Tests

`test-flatpak.sh`, on GitHub: install, open, update, the sign-in window, the libraries that the games need, and that removing leaves
nothing. Signing in and playing needs a person with Linux (smoke test P50 to P55).
