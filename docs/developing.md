# Developing Lodestone

Lodestone is written in Rust, with egui for the window.

- `src/controller.rs` does the work on a thread of its own: accounts, downloads, starting games. The window in
  `src/ui/` sends it commands and shows its events, so it never waits.
- Signing in happens in a second process with only a web view (`src/helper.rs`), which hands the result over and
  ends. `src/auth/` checks everything that comes back.
- What differs per system is in `src/platform/`.

## Building

### Windows

1. Install [Rust](https://rustup.rs). You can skip the Visual Studio tools it asks
   for; Lodestone doesn't use them.
2. `rustup toolchain install stable-x86_64-pc-windows-gnu`, and in the Lodestone folder
   `rustup override set stable-x86_64-pc-windows-gnu`. Without the second, `rust-toolchain.toml` decides.
3. Install [MSYS2](https://www.msys2.org), run `pacman -S mingw-w64-x86_64-gcc` in
   its window, and add `C:\msys64\mingw64\bin` to `PATH`.
4. In the Lodestone folder:

       powershell -ExecutionPolicy Bypass -File scripts\install-windows.ps1

Installs to `%LOCALAPPDATA%\Programs\Lodestone` with a Start menu entry. Add
`-Uninstall` to remove it.

An error about `link.exe` means that the Microsoft (MSVC) toolchain was used. To
always use GNU here, see step 2. After a plain `cargo build --release`, start
`target\release\lodestone.exe`; it needs the `WebView2Loader.dll` next to it.

### Linux

`scripts/install-linux.sh` builds and installs it, and says which packages are missing.

### macOS

Needs the Xcode Command Line Tools (`xcode-select --install`) and
[Rust](https://rustup.rs).

One-time, create the stable local signing identity (macOS asks for your
password once to trust it):

    packaging/macos/create-signing-identity.sh

Then build, sign and install `~/Applications/Lodestone.app`:

    packaging/macos/bundle.sh --install

Every build asks for permission to use the signing key ("codesign wants to
sign using key …"). Click **Allow**, never **Always Allow**: a key that codesign
may use without asking would let any program running as you sign itself as
Lodestone and read Lodestone's saved logins. This prompt is about the signing
key only. The saved logins are another matter: without a certificate from Apple,
macOS remembers the very build that may read them, so it asks again after every
build. All accounts are in one keychain item, so that is one question; there
"Always Allow" is right, and only counts for that build.
Without `--install` the app is left at `target/Lodestone.app`.
`LODESTONE_SIGN_IDENTITY=-` signs ad-hoc for local validation only.

Identities created by older versions of the script let codesign use the key
without asking. To remove that, delete the identity and create it again:

    security delete-identity -t -c "Lodestone Local Signing" ~/Library/Keychains/login.keychain-db
    packaging/macos/create-signing-identity.sh
    packaging/macos/bundle.sh --install


Needs macOS 15 or newer, on Apple Silicon or Intel.

## Why every character has its own copy on macOS

When the Dock restarts, it finds the running programs again and shows one icon for all that run from the same app. It
goes by the place of the app, not by its name or contents. So each character's client runs from
`characters/<id>/` in Lodestone's folder. A copy keeps the name and the signature of the original. The original of
RuneLite is never started: RuneLite changes a file of its own app, and macOS refuses a copy of a changed app.
RuneScape's launcher starts a loose program, so a small helper starts it again from an app: see `rs3_game.rs`. The
measurements are in [the design](plans/2026-12-30-1-dock-icons-design.md).

## Testing and changing

    cargo test
    cargo clippy --all-targets -- -D warnings
    cargo test --lib live -- --ignored     # real downloads and password store

GitHub refuses code that `cargo fmt --check` or `cargo clippy --all-targets -- -D warnings` complains about. What
Lodestone aims for is in [quality.md](quality.md).

Pictures of every state of the window, with today's news, in the folder that you name:

    LODESTONE_PICTURES=<folder> cargo test --lib pictures -- --ignored

The pictures in the README, with made-up accounts and news:

    cargo test --lib readme_images -- --ignored

GitHub builds with the Rust of `rust-toolchain.toml`, which Dependabot raises once a month. GitHub runs the checks for every change (`.github/workflows/ci.yml`).
Those on a Mac only run for a release, with `[mac]` in the commit message, or with
`gh workflow run ci.yml --ref <branch>`; without them they count as passed.

| To change | Edit |
|-----------|------|
| Anything that differs per system | `src/platform/<system>/` |
| Allow a new option for RuneLite's Java | `vmarg_allowed` in `src/clients/runelite/options.rs` (read what the option does first) |
| Jagex endpoints and client ids | `src/auth/consts.rs` |
| RuneLite and Java downloads (Windows, Linux; Java also for HDOS on macOS) | `src/clients/runelite/` |
| HDOS: its launcher and checksum, and how it gets the login | `src/clients/hdos.rs` |
| The app around HDOS (macOS) | `src/platform/macos/hdos_app.rs` |
| RuneLite for macOS: getting it, and the copies per character | `src/platform/macos/runelite.rs`, `copies.rs`, `disk.rs` |
| Running RS3 from an app per character (macOS) | `src/platform/macos/rs3_game.rs` |
| Download of Jagex's own clients: RS3 and Old School (Windows, macOS) | `src/clients/rs3/` |
| RS3 download and Jagex's key (Linux) | `src/platform/linux/rs3.rs`, `appimage.rs` |
| Graphics cards: finding and choosing them | `src/graphics.rs`, and `graphics.rs` per system |
| Controllers: what the buttons do | `src/gamepad.rs`, `src/ui/pad.rs` |
| Steam's list of games | `src/steam.rs`, and `steam_folders` per system |
| Updates before Play | `src/clients/ahead.rs`, "Updates ahead of time" in `src/controller.rs`, `src/ui/ready.rs` |
| What a shortcut asks, and the menus of the icon | `src/shortcut.rs`, `src/tray.rs`, `src/platform/menu.rs`, `inbox.rs`, and `shortcut.rs` per system |
| The Flatpak | `packaging/linux/flatpak.sh`, with `test-flatpak.sh` and the recipe in `flatpak/`; `src/platform/linux/flatpak.rs`, `portal.rs` |
| What is removed from the game's environment | `src/clients/launch.rs`, `is_injection_var` per system |
| Allow another host in the sign-in window (the error names it) | `LOGIN_ALLOWED_HOSTS` in `src/auth/consts.rs`. First check what the named host is: the first blocked host may be an unrelated frame, not the cause. Only add hosts the Jagex sign-in genuinely needs |
| Updating itself | `src/update.rs`, and `update.rs` per system. Only copies made by `packaging/` do it, and only with a list signed by the key in `assets/keys/lodestone-update.der` |
| Windows installer and `.zip` | `packaging/windows/lodestone.wxs`, `package.ps1` |
| The AppImage | `packaging/linux/appimage.sh`, with `test-appimage.sh`; `src/platform/linux/appdir.rs` |
| Linux and macOS downloads | `packaging/linux/package.sh`, `packaging/macos/package.sh`, each with a `test-package.sh` |
| Window look | `src/ui/theme.rs`, and one file per part of the window in `src/ui/` |
| Addresses of news, notices and links | `src/feeds/mod.rs` |

By hand: [smoke-test.md](smoke-test.md).

### Publishing a version

1. Raise `version` in `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, write what is new in `CHANGELOG.md`,
   add the version and the date to `packaging/linux/flatpak/*.metainfo.xml`, and get that into `main`. Make the
   pictures in the README again when the window changed, and let the addresses of the two in that `.xml` point to a commit
   on `main` that has them.
2. `git push origin main:release`
3. GitHub runs the checks, builds and tries out the downloads for every system, signs them, and publishes them as
   the newest [release](https://github.com/Extreme-Hunt/lodestone/releases) (`.github/workflows/release.yml`). If
   anything goes wrong, nothing is published.

There is no draft to look at, so try the files first: `gh workflow run release.yml --ref <branch>` builds them without
publishing, and keeps them with that run.

When a job hangs or a server of others fails, such as one of a Linux system: cancel the run if it still goes, and
`gh run rerun <id> --failed` does only what failed again.

### When a release is bad

Lodestone only updates itself to a higher version, and takes the newest release. So:

1. Make the one before the newest again, so that nobody else gets the bad one:
   `gh release edit v<the one before> --latest`. A Lodestone that was open may know the bad one already. So also remove
   its list, without which nothing installs itself: `gh release delete-asset v<bad> lodestone-<bad>-update.txt`.
   Leave its other files.
2. Publish a higher version without the fault. If that takes long, take the code of the good version and only raise
   its number. Who has the bad one then gets it by itself.
3. Write in the notes of the bad one what is wrong, and how to go back by hand: download the one before and install
   it. On Windows, first remove Lodestone under Apps, because the installer refuses an older one. That keeps
   the logins, the settings and the games.

Don't go back further than 0.6.0: 0.5.0 can't read the settings of newer ones, so there you add your accounts again.

The signature is for Lodestone, which refuses to update itself without one. GitHub needs the key of
`packaging/signing/new-key.ps1` for that, as two secrets of the environment `release`, which only the branch `release`
can use. Once, in PowerShell; the second one asks for the password:

    Get-Content ~\lodestone-signing\update-key.pem -Raw | gh secret set UPDATE_KEY --env release --repo Extreme-Hunt/lodestone
    gh secret set UPDATE_KEY_PASSWORD --env release --repo Extreme-Hunt/lodestone

Whoever can push to `release` can send an update to everyone who has Lodestone. So protect the GitHub account with
two-factor sign-in, and look at what goes to `release`.

### The AppImage after March 2027

The AppImage takes WebKitGTK along from the system it is built on. Ubuntu 22.04 gets no more security fixes after
that, so `release.yml` then refuses to build. GitHub also [takes its machines with Ubuntu 22.04 away](https://github.com/actions/runner-images/issues/14254)
on 17 April 2027, and lets what runs on them fail on 23 and 30 March and on 6 and 13 April. So move it before 23 March:

1. In `release.yml`, build it in the oldest system that still gets fixes. Debian 12 gets them until the middle of 2028
   and keeps everything working except Ubuntu 22.04; a newer Ubuntu would leave out Debian 12 too. The `.deb`, the
   `.rpm` and the `.tar.gz` use the WebKitGTK of the user's system, so they can stay on an older one. Both need
   `container:` on a newer machine of GitHub, which has no `sudo`, `rustup` or `pwsh` in it.
2. In `packaging/linux/appimage.sh`, change the name and the address of the system, and compare its list of system libraries with
   [the one of AppImage](https://github.com/AppImageCommunity/pkg2appimage/blob/master/excludelist).
3. Programs don't start on systems with an older glibc than they were built with. Take those systems out of the
   tests in `release.yml`, the README and the text of the release.
4. Change the date in `release.yml` to the end of support of the new one.

### The runtime of the Flatpak

The Flatpak uses the libraries of a GNOME version, `runtime-version` in `packaging/linux/flatpak/*.yml`. GNOME fixes each
version for about a year; version 51 came out in September 2026. After that Flatpak warns everyone who has it. So raise it
once a year, and look whether the new one still has WebKitGTK 4.1: `test-flatpak.sh` fails without it.

### Making the Windows installer yourself

    powershell -ExecutionPolicy Bypass -File packaging\windows\package.ps1
    powershell -ExecutionPolicy Bypass -File packaging\windows\test-installer.ps1

The first makes `dist\lodestone-<version>-windows-x64.msi` and the portable `.zip`; the top of the script says
what it needs. The second installs, updates and removes a copy with another name, so
your own Lodestone isn't touched.

`LODESTONE_DEBUG=1` prints which hosts the login window visits, never addresses or logins. On Windows, use a
debug build (`cargo run`) to see the output.
