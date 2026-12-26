#!/usr/bin/env bash
# Builds the Linux downloads in dist/: a .deb for Debian and Ubuntu, and a
# .tar.gz with an install script for everything else.
#
#   packaging/linux/package.sh <Licences.html>
#
# The page comes from packaging/licences/collect.ps1. Build on the oldest system
# that must run it: programs don't start with an older glibc than they were
# built with. Needs what scripts/install-linux.sh needs, and dpkg-dev.
set -euo pipefail

LICENCES="$(realpath "${1:?usage: packaging/linux/package.sh <Licences.html>}")"
cd "$(dirname "$0")/../.."
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)"
[[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "error: no version in Cargo.toml" >&2; exit 1; }
TARGET="${CARGO_TARGET_DIR:-target}"
mkdir -p dist
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

# Rust puts the paths of source files in the program, and with them your user name.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"
# So that Lodestone may replace itself by a newer download (src/update.rs).
export LODESTONE_PACKAGED=1
cargo build --release --locked
PROGRAM="$TARGET/release/lodestone"
if grep -qF "$HOME" "$PROGRAM"; then
    echo "error: the program contains $HOME" >&2
    exit 1
fi

# ---- .tar.gz ----
NAME="lodestone-$VERSION-linux-x86_64"
install -Dm755 "$PROGRAM" "$WORK/$NAME/lodestone"
install -Dm755 scripts/install-linux.sh "$WORK/$NAME/install.sh"
install -Dm644 assets/icon/AppIcon.png "$WORK/$NAME/lodestone.png"
install -Dm644 LICENSE "$WORK/$NAME/LICENSE"
install -Dm644 "$LICENCES" "$WORK/$NAME/Licences.html"
tar -C "$WORK" --owner=0 --group=0 -czf "dist/$NAME.tar.gz" "$NAME"

# ---- .deb ----
ROOT="$WORK/deb"
install -Dm755 "$PROGRAM" "$ROOT/usr/bin/lodestone"
install -Dm644 packaging/linux/lodestone.desktop "$ROOT/usr/share/applications/lodestone.desktop"
install -Dm644 assets/icon/AppIcon.png "$ROOT/usr/share/icons/hicolor/512x512/apps/lodestone.png"
install -Dm644 LICENSE "$ROOT/usr/share/doc/lodestone/copyright"
install -Dm644 "$LICENCES" "$ROOT/usr/share/doc/lodestone/Licences.html"
install -Dm755 packaging/linux/install-update "$ROOT/usr/lib/lodestone/install-update"
install -Dm644 assets/keys/lodestone-update.der "$ROOT/usr/lib/lodestone/update-key.der"
install -Dm644 packaging/linux/lodestone.policy \
    "$ROOT/usr/share/polkit-1/actions/io.github.extreme-hunt.lodestone.policy"
# It wants to be in a source package.
mkdir -p "$WORK/debian"
printf 'Source: lodestone\n\nPackage: lodestone\nArchitecture: amd64\n' > "$WORK/debian/control"
LINKED="$(cd "$WORK" && dpkg-shlibdeps -O "$ROOT/usr/bin/lodestone")"
LINKED="${LINKED#shlibs:Depends=}"
[[ "$LINKED" == *webkit2gtk* ]] || { echo "error: unexpected libraries: $LINKED" >&2; exit 1; }
mkdir -p "$ROOT/DEBIAN"
# The second line of libraries is what the window loads while starting.
cat > "$ROOT/DEBIAN/control" <<EOF
Package: lodestone
Version: $VERSION
Architecture: amd64
Section: games
Priority: optional
Maintainer: Extreme-Hunt <10193417+Extreme-Hunt@users.noreply.github.com>
Homepage: https://github.com/Extreme-Hunt/lodestone
Installed-Size: $(du -sk "$ROOT/usr" | cut -f1)
Depends: $LINKED,
 openssl,
 libegl1, libwayland-client0, libx11-xcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: libasound2, pkexec | policykit-1, libvulkan1, xdg-desktop-portal, xdg-utils
Suggests: gnome-keyring
Description: unofficial launcher for RuneScape with several Jagex accounts
 Sign in once per account, then start any of your characters with one click.
 Starts RuneLite and RuneScape 3. Not made or endorsed by Jagex.
EOF
dpkg-deb --build --root-owner-group -Zxz "$ROOT" "dist/lodestone-$VERSION-linux-amd64.deb"
ls -l dist
