#!/usr/bin/env bash
# Builds dist/lodestone-<version>-linux-x86_64.flatpak from the .tar.gz that
# package.sh made: the same program, in a sandbox.
#
#   packaging/linux/flatpak.sh
#
# Needs flatpak and flatpak-builder. Installs GNOME's runtime and SDK for this
# user, from Flathub.
set -euo pipefail

cd "$(dirname "$0")/../.."
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)"
NAME="lodestone-$VERSION-linux-x86_64"
ID=io.github.extreme_hunt.lodestone
FLATHUB=https://dl.flathub.org/repo/flathub.flatpakrepo
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

mkdir "$WORK/files"
tar -C "$WORK/files" --strip-components=1 -xzf "dist/$NAME.tar.gz"
cp packaging/linux/flatpak/"$ID".{desktop,metainfo.xml} "$WORK/files/"
cp "packaging/linux/flatpak/$ID.yml" "$WORK/"

flatpak remote-add --user --if-not-exists flathub "$FLATHUB"
flatpak-builder --user --install-deps-from=flathub --disable-rofiles-fuse --state-dir="$WORK/state" \
    --default-branch=stable --repo="$WORK/repo" "$WORK/app" "$WORK/$ID.yml"
cmp "$WORK/files/lodestone" "$WORK/app/files/bin/lodestone"

# With the address of the runtime, for who doesn't have it yet.
bundle() { flatpak build-bundle --runtime-repo="$FLATHUB" "$WORK/repo" "$1" "$ID" stable; }
# For test-flatpak.sh, to update from.
bundle dist/old.flatpak
flatpak build-export "$WORK/repo" "$WORK/app" stable
bundle "dist/$NAME.flatpak"
ls -l dist/*.flatpak
