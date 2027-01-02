#!/usr/bin/env bash
# Installs the Flatpak for this user, updates it, opens it and its sign-in window, and
# removes it with everything it kept. Only for a computer that is thrown away
# afterwards, such as GitHub's. Needs what flatpak.sh needs, and xvfb, x11-utils,
# x11-apps, imagemagick and dbus. With a folder as argument it leaves pictures in there.
set -euo pipefail

[[ -n "${GITHUB_ACTIONS:-}" ]] || { echo "error: this removes the Lodestone you have; only run it on GitHub" >&2; exit 2; }
HERE="$(realpath "$(dirname "$0")")"
DIST="$(realpath "$HERE/../../dist")"
PICTURES="${1:-/tmp/pictures}"
ID=io.github.extreme_hunt.lodestone
mkdir -p "$PICTURES"
say() { echo "ok    $*"; }
fail() { echo "WRONG $*" >&2; exit 1; }

opens() {
    result="$(LODESTONE_DEBUG=1 dbus-run-session -- xvfb-run -a -s '-screen 0 1280x1024x24' \
        bash "$HERE/open-window.sh" "$@" 2>&1)" || fail "it doesn't open: $result"
    [[ "$result" == *opened* ]] || fail "it doesn't stay open: $result"
    flatpak kill "$ID" 2>/dev/null || true
}
commit() { flatpak info --user --show-commit "$ID"; }

flatpak install --user --noninteractive "$DIST/old.flatpak"
old="$(commit)"
opens Lodestone "$PICTURES/window.png" 5 flatpak run "$ID"
say "it installs and opens a window"

flatpak install --user --noninteractive "$DIST"/lodestone-*.flatpak
[[ "$(commit)" != "$old" ]] || fail "it's still the old version"
opens Lodestone "$PICTURES/updated.png" 1 flatpak run "$ID"
say "it updates"

linked="$(flatpak run --command=ldd "$ID" /app/bin/lodestone)"
[[ "$linked" == *libwebkit2gtk-4.1.so* && "$linked" != *"not found"* ]] || fail "libraries are missing: $linked"
# So that a RuneScape that still runs keeps its files (src/platform/linux/flatpak.rs).
flatpak run --command=grep "$ID" -Eqx 'instance-id=[0-9]+' /.flatpak-info || fail "the sandbox has no number"
# What RuneScape needs from the system (readelf -d), and Java for RuneLite and HDOS.
libraries="$(flatpak run --command=ldconfig "$ID" -p)"
for name in libSM.so.6 libXxf86vm.so.1 libXcomposite.so.1 libXdamage.so.1 libXinerama.so.1 libatk-1.0.so.0 \
    libcap.so.2 libgdk_pixbuf-2.0.so.0 libpangoft2-1.0.so.0 libXtst.so.6 libXrender.so.1 libXi.so.6 libGL.so.1 libasound.so.2; do
    [[ "$libraries" == *"$name "* ]] || fail "the sandbox has no $name"
done
say "it has the libraries that games need"

# The page where signing in starts, opened as Lodestone does it. Nobody signs in.
opens Sign "$PICTURES/sign-in.png" 25 flatpak run --filesystem="$DIST:ro" --command="$DIST/sign_in_window" "$ID" /app/bin/lodestone
[[ "$result" == *WebKitNetworkProcess*WebKitWebProcess* ]] || fail "WebKit doesn't work: $result"
say "the sign-in window opens"

[[ -f ~/.var/app/$ID/config/lodestone/lock ]] || fail "its files aren't where docs/files.md says"
flatpak uninstall --user --noninteractive --delete-data "$ID"
[[ ! -e ~/.var/app/$ID ]] || fail "files stay behind"
[[ ! -e ~/.config/lodestone && ! -e ~/.runelite ]] || fail "it writes outside its sandbox"
say "removing leaves nothing behind"
