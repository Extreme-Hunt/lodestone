#!/usr/bin/env bash
# Copies the app from the .dmg to a folder of its own, checks it and opens it.
# Needs dist/install_update (examples/install_update.rs). Its settings are in your home folder: only for a Mac without a Lodestone.
set -euo pipefail

cd "$(dirname "$0")/../.."
if [[ -e "$HOME/Library/Application Support/Lodestone" ]]; then
    echo "error: this Mac has settings of Lodestone; they could change" >&2
    exit 2
fi
WORK="$(mktemp -d)"
trap 'hdiutil detach -quiet "$WORK/disk" 2>/dev/null || true; rm -rf "$WORK"' EXIT
hdiutil attach -quiet -nobrowse -readonly -mountpoint "$WORK/disk" dist/lodestone-*-macos-universal.dmg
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
echo "ok    it opens"

# As Lodestone does it itself, while it is open.
echo old > "$APP/Contents/Resources/old"
hdiutil detach -quiet "$WORK/disk"
mkdir "$WORK/update"
cp dist/lodestone-*-macos-universal.dmg "$WORK/update/"
dist/install_update "$APP/Contents/MacOS/lodestone" "$WORK"/update/*.dmg
[[ ! -e "$APP/Contents/Resources/old" ]] || { echo "WRONG the old one is still there" >&2; exit 1; }
codesign --verify --strict "$APP"
[[ "$(ls -A "$WORK" | grep -c '\.app$')" == 1 ]] || { echo "WRONG something is left behind" >&2; exit 1; }
kill -0 "$PROCESS" || { echo "WRONG the open one stopped" >&2; exit 1; }
echo "ok    it updates while it is open"
kill "$PROCESS"
sleep 2
open -n "$APP"
sleep 10
PROCESS="$(pgrep -f "$APP/Contents/MacOS/lodestone")" || { echo "WRONG the new one doesn't stay open" >&2; exit 1; }
kill "$PROCESS"
echo "ok    the new one opens"
