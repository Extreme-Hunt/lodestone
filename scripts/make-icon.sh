#!/usr/bin/env bash
# Regenerate AppIcon.icns, AppIcon.ico and AppIcon.png in assets/icon from
# AppIcon.svg. Runs on macOS; the .ico needs ImageMagick (brew install imagemagick).
# Needs resvg (https://github.com/linebender/resvg): on PATH, or RESVG=/path/to/resvg.
# Install: cargo install resvg
set -euo pipefail

cd "$(dirname "$0")/.."

RESVG="${RESVG:-resvg}"
if ! command -v "$RESVG" >/dev/null 2>&1; then
    echo "error: resvg not found. Install it with 'cargo install resvg', or set RESVG=/path/to/resvg." >&2
    exit 1
fi

SRC="assets/icon/AppIcon.svg"
OUT="assets/icon/AppIcon.icns"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
SET="$WORK/AppIcon.iconset"
mkdir -p "$SET"

# Name and pixel size for every image macOS expects in an .icns.
for spec in \
    icon_16x16:16 icon_16x16@2x:32 \
    icon_32x32:32 icon_32x32@2x:64 \
    icon_128x128:128 icon_128x128@2x:256 \
    icon_256x256:256 icon_256x256@2x:512 \
    icon_512x512:512 icon_512x512@2x:1024; do
    name="${spec%%:*}"
    px="${spec##*:}"
    "$RESVG" --width "$px" --height "$px" "$SRC" "$SET/$name.png"
done

iconutil --convert icns --output "$OUT" "$SET"
# The running app sets its Dock/window icon from this PNG (embedded in the binary),
# otherwise eframe would replace the bundle icon with its own default at runtime.
cp "$SET/icon_512x512.png" assets/icon/AppIcon.png
# Windows icons have no empty margin around them.
magick assets/icon/AppIcon.png -shave 44x44 \
    -define icon:auto-resize=256,128,64,48,32,24,16 assets/icon/AppIcon.ico
echo "Wrote $OUT, assets/icon/AppIcon.ico and assets/icon/AppIcon.png"
