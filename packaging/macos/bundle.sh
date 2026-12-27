#!/usr/bin/env bash
# Build target/Lodestone.app, sign it, verify it; with --install copy it to
# ~/Applications. LODESTONE_SIGN_IDENTITY overrides the identity ("-" = ad-hoc,
# for local validation only: it has no stable identity, so keychain grants
# will not survive rebuilds). With LODESTONE_UNIVERSAL=1 it runs on Intel Macs
# too; without it only on a Mac like this one.
set -euo pipefail

cd "$(dirname "$0")/../.."
IDENTITY="${LODESTONE_SIGN_IDENTITY:-Lodestone Local Signing}"
INSTALL=0
case "${1:-}" in
    "") ;;
    --install) INSTALL=1 ;;
    *) echo "usage: packaging/macos/bundle.sh [--install]" >&2; exit 2 ;;
esac
[[ $# -le 1 ]] || { echo "usage: packaging/macos/bundle.sh [--install]" >&2; exit 2; }

valid_identities="$(security find-identity -v -p codesigning)"
if [[ "$IDENTITY" != "-" ]] && ! grep -qF "$IDENTITY" <<<"$valid_identities"; then
    echo "error: signing identity '$IDENTITY' not found." >&2
    echo "Run packaging/macos/create-signing-identity.sh first (one-time)." >&2
    echo "(If you already did and cancelled its trust prompt, run it again.)" >&2
    exit 1
fi

VERSION="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n1)"
[[ -n "$VERSION" ]] || { echo "error: no version in Cargo.toml" >&2; exit 1; }

BUILT="${CARGO_TARGET_DIR:-target}"
if [[ "${LODESTONE_UNIVERSAL:-}" == 1 ]]; then
    PROGRAMS=()
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --locked --target "$target"
        PROGRAMS+=("$BUILT/$target/release/lodestone")
    done
else
    cargo build --release --locked
    PROGRAMS=("$BUILT/release/lodestone")
fi

APP="target/Lodestone.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create "${PROGRAMS[@]}" -output "$APP/Contents/MacOS/lodestone"
sed "s/@VERSION@/$VERSION/g" assets/Info.plist > "$APP/Contents/Info.plist"
cp assets/icon/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
# From package.sh.
if [[ -n "${LODESTONE_LICENCES:-}" ]]; then
    cp "$LODESTONE_LICENCES" "$APP/Contents/Resources/Licences.html"
fi

if [[ "$IDENTITY" != "-" ]]; then
    echo "macOS will ask to use the '$IDENTITY' key: click \"Allow\", not \"Always Allow\"."
fi
codesign --force --options runtime --sign "$IDENTITY" "$APP"
codesign --verify --strict "$APP"
echo "Built and signed $APP (version $VERSION, identity '$IDENTITY')."

if [[ $INSTALL -eq 1 ]]; then
    DEST="$HOME/Applications/Lodestone.app"
    TMPDEST="$HOME/Applications/.Lodestone.app.tmp-$$"
    mkdir -p "$HOME/Applications"
    rm -rf "$TMPDEST"
    cp -R "$APP" "$TMPDEST"
    if ! codesign --verify --strict "$TMPDEST"; then
        rm -rf "$TMPDEST"
        echo "error: copied app failed signature verification; install aborted." >&2
        exit 1
    fi
    rm -rf "$DEST"
    mv "$TMPDEST" "$DEST"
    # Drop the build copy so Spotlight/Finder don't list a second Lodestone.
    rm -rf "$APP"
    echo "Installed $DEST"
    echo "Next: open it, add your accounts, and see docs/smoke-test.md."
else
    echo "Next: packaging/macos/bundle.sh --install to put it in ~/Applications."
fi
