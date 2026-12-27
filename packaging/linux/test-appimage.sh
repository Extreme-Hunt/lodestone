#!/usr/bin/env bash
# Opens the AppImage and its sign-in window. Only for an empty container, as root:
#
#   docker run --rm -v "$PWD:/lodestone:ro" ubuntu:24.04 /lodestone/packaging/linux/test-appimage.sh
#
# With --device /dev/fuse --cap-add SYS_ADMIN --security-opt apparmor:unconfined it
# also mounts itself, as on a desktop. With a folder as argument it leaves pictures in there.
set -euo pipefail

[[ -f /.dockerenv ]] || { echo "error: only run this in a container" >&2; exit 2; }
DIST="$(realpath "$(dirname "$0")/../../dist")"
PICTURES="${1:-/tmp/pictures}"
say() { echo "ok    $*"; }
fail() { echo "WRONG $*" >&2; exit 1; }

# Only what any desktop has, and a screen to draw on.
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q >/dev/null
    apt-get install -yq fuse3 procps xvfb x11-utils x11-apps dbus ca-certificates mesa-vulkan-drivers libgl1-mesa-dri libegl1 libgl1 \
        libgles2 libx11-xcb1 libwayland-client0 libfontconfig1 libharfbuzz0b libfribidi0 fonts-dejavu-core imagemagick >/tmp/get.log 2>&1
elif command -v dnf >/dev/null; then
    dnf install -yq fuse3 xorg-x11-server-Xvfb xwininfo xwd dbus-daemon mesa-vulkan-drivers mesa-dri-drivers mesa-libEGL mesa-libGL \
        mesa-libgbm libglvnd-gles libX11-xcb libwayland-client fontconfig freetype harfbuzz fribidi dejavu-sans-fonts procps-ng ImageMagick util-linux >/tmp/get.log 2>&1
else
    pacman -Syu --noconfirm --needed fuse3 procps-ng xorg-server-xvfb xorg-xauth xorg-xwininfo xorg-xwd dbus vulkan-swrast mesa libglvnd \
        libx11 wayland fontconfig freetype2 harfbuzz fribidi ttf-dejavu imagemagick >/tmp/get.log 2>&1
fi || { tail -20 /tmp/get.log; fail "preparing"; }
useradd -m player
install -d -m777 "$PICTURES"
APP=/home/player/lodestone.AppImage
install -o player -m755 "$DIST"/lodestone-*.AppImage "$APP"

cat > /tmp/open.sh <<'EOF'
# <start of the title> <picture> <seconds to wait> <command...>
title="$1" picture="$2" seconds="$3"
shift 3
"$@" >/tmp/window.log 2>&1 &
for _ in $(seq 60); do
    sleep 1
    kill -0 $! 2>/dev/null || { echo "it ended"; break; }
    if xwininfo -root -tree | grep -q "\"$title"; then
        sleep "$seconds"
        xwd -root -silent | convert xwd:- "$picture"
        ps -eo args | grep -o '[W]ebKit[A-Za-z]*Process' | sort -u
        kill -0 $! 2>/dev/null && echo opened
        kill $!
        cat /tmp/window.log
        exit
    fi
done
xwininfo -root -tree
cat /tmp/window.log
exit 1
EOF
unpacks="APPIMAGE_EXTRACT_AND_RUN=1"
opens() {
    result="$(su player -c "export HOME=/home/player $unpacks LODESTONE_DEBUG=1; cd ~
        dbus-run-session -- xvfb-run -a -s '-screen 0 1280x1024x24' bash /tmp/open.sh $*" 2>&1)" || fail "it doesn't open: $result"
    [[ "$result" == *opened* ]] || fail "it doesn't stay open: $result"
}
opens Lodestone "$PICTURES/window.png" 5 "$APP"
say "it opens a window"
if [[ -c /dev/fuse ]]; then
    unpacks="" opens Lodestone "$PICTURES/mounted.png" 3 "$APP"
    say "it also does when it mounts itself"
fi

# As Lodestone does it itself, told where it is by the AppImage.
sum="$(sha256sum "$APP")"
echo changed >> "$APP"
su player -c "APPDIR=/mnt/x APPIMAGE=$APP $DIST/install_update /mnt/x/usr/bin/lodestone $(echo "$DIST"/lodestone-*.AppImage)" ||
    fail "updating"
sha256sum --check --status <<<"$sum" || fail "the update isn't there"
opens Lodestone "$PICTURES/updated.png" 1 "$APP"
say "it updates"

# The page where signing in starts, opened as Lodestone does it. Nobody signs in.
# The program that does so needs the same libraries; Lodestone doesn't pass them on.
cat > /tmp/helper.sh <<EOF
cd /home/player && "$APP" --appimage-extract >/dev/null
export APPDIR=/home/player/squashfs-root
export LD_LIBRARY_PATH="\$APPDIR/usr/lib/x86_64-linux-gnu"
exec "$DIST/sign_in_window" "\$APPDIR/usr/bin/lodestone"
EOF
opens Sign "$PICTURES/sign-in.png" 25 bash /tmp/helper.sh
[[ "$result" == *WebKitNetworkProcess*WebKitWebProcess* ]] || fail "WebKit doesn't work: $result"
say "the sign-in window opens"
