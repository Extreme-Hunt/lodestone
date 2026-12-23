#!/usr/bin/env bash
# Copies the app from the .dmg to a folder of its own, checks it and opens it.
# Its settings are in your home folder: only for a Mac without a Lodestone.
set -euo pipefail

cd "$(dirname "$0")/../.."
if [[ -e "$HOME/Library/Application Support/Lodestone" ]]; then
    echo "error: this Mac has settings of Lodestone; they could change" >&2
    exit 2
fi
WORK="$(mktemp -d)"
trap 'hdiutil detach -quiet "$WORK/disk" 2>/dev/null || true; rm -rf "$WORK"' EXIT
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$WORK/disk" dist/lodestone-*-macos-arm64.dmg
[[ "$(readlink "$WORK/disk/Applications")" == /Applications ]]
cp -R "$WORK/disk/Lodestone.app" "$WORK/"
APP="$WORK/Lodestone.app"
codesign --verify --strict "$APP"
[[ -s "$APP/Contents/Resources/Licences.html" ]]
echo "ok    the app in the .dmg is whole"

# The way Finder does it, which also checks the least version of macOS.
open -n "$APP"
sleep 10
PROCESS="$(pgrep -f "$APP/Contents/MacOS/lodestone")" || { echo "WRONG it doesn't stay open" >&2; exit 1; }
kill "$PROCESS"
echo "ok    it opens"
