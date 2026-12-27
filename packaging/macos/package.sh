#!/usr/bin/env bash
# Builds dist/lodestone-<version>-macos-universal.dmg, for Apple Silicon and Intel.
#
#   packaging/macos/package.sh <Licences.html>
#
# The page comes from packaging/licences/collect.ps1. Apple doesn't know who made
# the app: that takes a paid Apple account. So macOS warns at the first start, and
# asks for access to the saved logins after every update.
set -euo pipefail

LICENCES="$(cd "$(dirname "${1:?usage: packaging/macos/package.sh <Licences.html>}")" && pwd)/$(basename "$1")"
cd "$(dirname "$0")/../.."
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)"
MINIMUM="$(plutil -extract LSMinimumSystemVersion raw assets/Info.plist)"

# Rust puts the paths of source files in the program, and with them your user name.
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=~"
# So that Lodestone may replace itself by a newer download (src/update.rs).
export LODESTONE_PACKAGED=1 LODESTONE_UNIVERSAL=1
MACOSX_DEPLOYMENT_TARGET="$MINIMUM" LODESTONE_SIGN_IDENTITY=- LODESTONE_LICENCES="$LICENCES" \
    packaging/macos/bundle.sh
if grep -qF "$HOME" target/Lodestone.app/Contents/MacOS/lodestone; then
    echo "error: the program contains $HOME" >&2
    exit 1
fi

lipo target/Lodestone.app/Contents/MacOS/lodestone -verify_arch arm64 x86_64

DISK="$(mktemp -d)"
trap 'rm -rf "$DISK"' EXIT
cp -R target/Lodestone.app "$DISK/"
ln -s /Applications "$DISK/Applications"
mkdir -p dist
OUT="dist/lodestone-$VERSION-macos-universal.dmg"
# It sometimes says that the disk is busy.
for try in 1 2 3; do
    hdiutil create -quiet -volname Lodestone -fs HFS+ -format UDZO -srcfolder "$DISK" -ov "$OUT" && break
    [[ $try -lt 3 ]] || { echo "error: making the .dmg failed" >&2; exit 1; }
    sleep 5
done
echo "Built $OUT"
