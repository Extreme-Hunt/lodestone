#!/usr/bin/env bash
# Build Lodestone and install it for the current user. No root needed. Run it
# again to update.
#   scripts/install-linux.sh               build and install
#   scripts/install-linux.sh --uninstall   remove the program only
set -euo pipefail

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
        # Only copies of news pictures.
        rm -rf "${XDG_CACHE_HOME:-$HOME/.cache}/lodestone"
        refresh_menu
        cat <<EOF
Lodestone is removed. These are kept; delete them yourself if you want to:
  settings:                          $CONFIG/lodestone
  games and Java:                    $DATA/lodestone
  RuneLite folders of your accounts: $HOME/.runelite
                                     $HOME/Games/Jagex-Profiles
  logins: in your password store, named "Lodestone: Jagex account"
Removing the accounts in Lodestone before uninstalling also signs them out.
EOF
        exit 0
        ;;
    *) echo "usage: scripts/install-linux.sh [--uninstall]" >&2; exit 2 ;;
esac

fail() { echo "error: $*" >&2; exit 1; }

[[ "$(uname -m)" == x86_64 ]] || fail "Lodestone on Linux needs an x86-64 computer."
command -v cargo >/dev/null || fail "Rust is not installed. Get it from https://rustup.rs"
# The window loads this one while starting, so the build doesn't miss it.
has_xkb() { grep -q 'libxkbcommon-x11\.so\.0' <<<"$(PATH="$PATH:/sbin:/usr/sbin" ldconfig -p)"; }
if ! command -v cc >/dev/null || ! pkg-config --exists webkit2gtk-4.1 gtk+-3.0 2>/dev/null || ! has_xkb; then
    fail "missing libraries. Install them first:
  Debian, Ubuntu: sudo apt install build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libxkbcommon-x11-0
  Fedora:         sudo dnf install gcc pkgconf webkit2gtk4.1-devel gtk3-devel libxkbcommon-x11
  Arch:           sudo pacman -S base-devel webkit2gtk-4.1 gtk3 libxkbcommon-x11"
fi

cd "$(dirname "$0")/.."
cargo build --release --locked

install -Dm755 "${CARGO_TARGET_DIR:-target}/release/lodestone" "$BIN.new"
mv -f "$BIN.new" "$BIN"   # also works while Lodestone is open
install -Dm644 assets/icon/AppIcon.png "$ICON"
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
