#!/usr/bin/env bash
# Opens the AppImage and its sign-in window. Only for an empty container, as root:
#
#   docker run --rm -v "$PWD:/lodestone:ro" ubuntu:24.04 /lodestone/packaging/linux/test-appimage.sh
#
# With --device /dev/fuse --cap-add SYS_ADMIN --security-opt apparmor:unconfined it
# also mounts itself, as on a desktop. With a folder as argument it leaves pictures in there.
set -euo pipefail

[[ -f /.dockerenv ]] || { echo "error: only run this in a container" >&2; exit 2; }
HERE="$(realpath "$(dirname "$0")")"
DIST="$(realpath "$HERE/../../dist")"
PICTURES="${1:-/tmp/pictures}"
. "$HERE/container.sh"

# Only what any desktop has, and a screen to draw on.
if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    get apt-get update -q
    get apt-get install -yq fuse3 procps xvfb x11-utils x11-apps dbus ca-certificates mesa-vulkan-drivers libgl1-mesa-dri libegl1 libgl1 \
        libgles2 libx11-xcb1 libwayland-client0 libfontconfig1 libharfbuzz0b libfribidi0 fonts-dejavu-core imagemagick
elif command -v dnf >/dev/null; then
    get dnf install -yq fuse3 xorg-x11-server-Xvfb xwininfo xwd dbus-daemon mesa-vulkan-drivers mesa-dri-drivers mesa-libEGL mesa-libGL \
        mesa-libgbm libglvnd-gles libX11-xcb libwayland-client fontconfig freetype harfbuzz fribidi dejavu-sans-fonts procps-ng ImageMagick util-linux
else
    get pacman -Syu --noconfirm --needed fuse3 procps-ng xorg-server-xvfb xorg-xauth xorg-xwininfo xorg-xwd dbus vulkan-swrast mesa libglvnd \
        libx11 wayland fontconfig freetype2 harfbuzz fribidi ttf-dejavu imagemagick
fi
useradd -m player
install -d -m777 "$PICTURES"
APP=/home/player/lodestone.AppImage
install -o player -m755 "$DIST"/lodestone-*.AppImage "$APP"

unpacks="APPIMAGE_EXTRACT_AND_RUN=1"
opens() {
    result="$(su player -c "export HOME=/home/player $unpacks LODESTONE_DEBUG=1; cd ~
        dbus-run-session -- xvfb-run -a -s '-screen 0 1280x1024x24' bash $HERE/open-window.sh $*" 2>&1)" || fail "it doesn't open: $result"
    [[ "$result" == *opened* ]] || fail "it doesn't stay open: $result"
}
opens Lodestone "$PICTURES/window.png" 5 "$APP"
say "it opens a window"
unpacks="" opens Lodestone "$PICTURES/asked.png" 1 "$APP" --appimage-extract-and-run
say "it also does when asked to unpack itself"
if [[ -c /dev/fuse ]]; then
    unpacks="" opens Lodestone "$PICTURES/mounted.png" 3 "$APP"
    say "it also does when it mounts itself"
fi

# Unpacked. The second one only says that Lodestone is open already. The AppImage cleans up after it.
cat > /tmp/twice.sh <<EOF
"$APP" &
until pgrep -x lodestone >/dev/null; do sleep 0.2; done
first=\$(pgrep -x lodestone)
until xwininfo -root -tree | grep -q '"Lodestone'; do sleep 0.2; done
"$APP" &
second=\$!
until other=\$(pgrep -x lodestone | grep -vx "\$first"); do sleep 0.2; done
sleep 3
kill \$other
wait \$second
there() { [[ -e \$(readlink /proc/\$first/exe) ]]; }
there && echo "the first keeps its files"
# A shortcut's, which passes on what it asks and ends.
"$APP" --start runelite 1 && echo "the end is no error"
folder=\$(readlink /proc/\$first/exe)
kill \$first
wait
[[ ! -e "\$folder" ]] && echo "nothing stays behind"
EOF
result="$(su player -c "export HOME=/home/player $unpacks; cd ~
    timeout 90 dbus-run-session -- xvfb-run -a -s '-screen 0 1280x1024x24' bash /tmp/twice.sh" 2>&1)" || fail "opening it twice: $result"
[[ "$result" == *"keeps its files"*"the end is no error"*"nothing stays behind"* ]] || fail "opening it twice: $result"
say "opening it again leaves the first one its files"

# As Lodestone does it itself, told where it is by the AppImage.
sum="$(sha256sum "$APP")"
echo changed >> "$APP"
su player -c "APPDIR=/mnt/x APPIMAGE=$APP $DIST/install_update /mnt/x/usr/bin/lodestone $(echo "$DIST"/lodestone-*.AppImage)" ||
    fail "updating"
sha256sum --check --status <<<"$sum" || fail "the update isn't there"
opens Lodestone "$PICTURES/updated.png" 1 "$APP"
say "it updates"

# Unpacked by hand, and through a link.
su player -c "cd ~ && $APP --appimage-extract >/dev/null && ln -s squashfs-root/AppRun linked" || fail "unpacking by hand"
unpacks="" opens Lodestone "$PICTURES/linked.png" 1 /home/player/linked
say "it opens when unpacked by hand"

# The page where signing in starts, opened as Lodestone does it. Nobody signs in.
# The program that does so needs the same libraries; Lodestone doesn't pass them on.
# From what was unpacked by hand, so without the variables of the AppImage.
cat > /tmp/helper.sh <<EOF
export LD_LIBRARY_PATH=/home/player/squashfs-root/usr/lib/x86_64-linux-gnu
exec "$DIST/sign_in_window" /home/player/squashfs-root/usr/bin/lodestone
EOF
opens Sign "$PICTURES/sign-in.png" 25 bash /tmp/helper.sh
[[ "$result" == *WebKitNetworkProcess*WebKitWebProcess* ]] || fail "WebKit doesn't work: $result"
say "the sign-in window opens"
