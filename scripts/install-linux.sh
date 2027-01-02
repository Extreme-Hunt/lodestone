#!/usr/bin/env bash
# Install Lodestone for the current user. No root needed. Run it again to update.
#   scripts/install-linux.sh               build and install
#   scripts/install-linux.sh --uninstall   remove the program only
# In the .tar.gz from GitHub this is install.sh, with the finished program next
# to it, and nothing is built.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
BIN="$HOME/.local/bin/lodestone"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}"
ICON="$DATA/icons/hicolor/512x512/apps/lodestone.png"
ENTRY="$DATA/applications/lodestone.desktop"

refresh_menu() {
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database -q "$DATA/applications" || true
    fi
}

case "${1:-}" in
    "") ;;
    --uninstall)
        rm -f "$BIN" "$ICON" "$ENTRY"
        rm -f "$CONFIG/autostart/lodestone.desktop"
        # Shortcuts for characters.
        rm -f "$DATA/applications/"lodestone-start-*.desktop
        # Only copies of news pictures.
        rm -rf "${XDG_CACHE_HOME:-$HOME/.cache}/lodestone"
        refresh_menu
        cat <<EOF
Lodestone is removed. These are kept; delete them yourself if you want to:
  settings:                          $CONFIG/lodestone
  games and Java:                    $DATA/lodestone
  what the games keep, also several GB: $HOME/.runelite, $HOME/hdos and $HOME/Jagex
  RuneLite folders of version 0.5.0 and older: $HOME/Games/Jagex-Profiles
  logins: in your password store, named "Lodestone: Jagex account"
Removing the accounts in Lodestone before uninstalling also signs them out.
EOF
        exit 0
        ;;
    *) echo "usage: $0 [--uninstall]" >&2; exit 2 ;;
esac

fail() { echo "error: $*" >&2; exit 1; }

# The window loads this one while starting, so nothing else misses it.
has_xkb() { grep -q 'libxkbcommon-x11\.so\.0' <<<"$(PATH="$PATH:/sbin:/usr/sbin" ldconfig -p)"; }

[[ "$(uname -m)" == x86_64 ]] || fail "Lodestone on Linux needs an x86-64 computer."
if [[ -f "$HERE/lodestone" ]]; then
    PROGRAM="$HERE/lodestone"
    PICTURE="$HERE/lodestone.png"
    missing="$(ldd "$PROGRAM" 2>&1 | grep 'not found' || true)"
    [[ -z "$missing" ]] && has_xkb || fail "missing libraries. Install them first:
  Debian, Ubuntu: use the .deb instead
  Fedora:         sudo dnf install webkit2gtk4.1 gtk3 libxkbcommon-x11
  Arch:           sudo pacman -S webkit2gtk-4.1 gtk3 libxkbcommon-x11
$missing"
else
    command -v cargo >/dev/null || fail "Rust is not installed. Get it from https://rustup.rs"
    if ! command -v cc >/dev/null || ! pkg-config --exists webkit2gtk-4.1 gtk+-3.0 libudev 2>/dev/null || ! has_xkb; then
        fail "missing libraries. Install them first:
  Debian, Ubuntu: sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libudev-dev libxkbcommon-x11-0
  Fedora:         sudo dnf install gcc pkgconf webkit2gtk4.1-devel gtk3-devel systemd-devel libxkbcommon-x11
  Arch:           sudo pacman -S base-devel webkit2gtk-4.1 gtk3 libxkbcommon-x11"
    fi

    cd "$HERE/.."
    cargo build --release --locked
    PROGRAM="${CARGO_TARGET_DIR:-target}/release/lodestone"
    PICTURE=assets/icon/AppIcon.png
fi

install -Dm755 "$PROGRAM" "$BIN.new"
mv -f "$BIN.new" "$BIN"   # also works while Lodestone is open
install -Dm644 "$PICTURE" "$ICON"
mkdir -p "$(dirname "$ENTRY")"
cat > "$ENTRY" <<EOF
[Desktop Entry]
Type=Application
Name=Lodestone
Comment=Launcher for your Jagex accounts
Exec="$BIN"
Icon=lodestone
Categories=Game;
StartupWMClass=lodestone
EOF
refresh_menu

echo "Installed $BIN. If Lodestone is open, close it to use the new version."
echo "Open Lodestone from your applications menu."
