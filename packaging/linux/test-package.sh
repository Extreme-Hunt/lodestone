#!/usr/bin/env bash
# Installs a download, opens Lodestone, and removes it again. Only for an empty
# container, as root:
#
#   docker run --rm -v "$PWD:/lodestone:ro" ubuntu:24.04 /lodestone/packaging/linux/test-package.sh
set -euo pipefail

[[ -f /.dockerenv ]] || { echo "error: only run this in a container" >&2; exit 2; }
DIST="$(realpath "$(dirname "$0")/../../dist")"
say() { echo "ok    $*"; }
fail() { echo "WRONG $*" >&2; exit 1; }
as_player() { su player -c "$*"; }

# Until its window is there. The container has no graphics card, so it draws in software.
opens() {
    if ldd "$1" | grep "not found"; then fail "libraries are missing"; fi
    cat > /tmp/open.sh <<EOF
"$1" >/tmp/lodestone.log 2>&1 &
for _ in \$(seq 40); do
    sleep 1
    kill -0 \$! 2>/dev/null || { echo "it ended"; break; }
    if xwininfo -root -tree | grep -q '"Lodestone"'; then sleep 3; kill \$! && echo opened; exit; fi
done
cat /tmp/lodestone.log
exit 1
EOF
    result="$(as_player dbus-run-session -- xvfb-run -a -s "'-screen 0 1280x1024x24'" bash /tmp/open.sh 2>&1)" ||
        fail "it doesn't open: $result"
    [[ "$result" == *opened* ]] || fail "it doesn't open: $result"
    say "it opens a window"
}

if command -v apt-get >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -q >/dev/null
    apt-get install -yq "$DIST"/lodestone-*.deb >/tmp/apt.log 2>&1 || { tail -20 /tmp/apt.log; fail "installing"; }
    say "the .deb installs"
    apt-get install -yq xvfb x11-utils dbus mesa-vulkan-drivers libgl1-mesa-dri >/dev/null 2>&1
    useradd -m player
    opens /usr/bin/lodestone
    # As Lodestone does after the password question, which a container doesn't
    # have. Signed with a key of its own: the real one isn't here.
    cd /tmp
    openssl genrsa -out test.key 3072 2>/dev/null
    openssl rsa -in test.key -pubout -outform DER -out test.der 2>/dev/null
    sign() { { openssl dgst -sha256 -sign test.key "$1" | base64 -w0; echo; cat "$1"; } > "$1.signed"; }
    cp "$DIST"/lodestone-*.deb new.deb
    name="$(basename "$DIST"/lodestone-*.deb)"
    entry() { printf '{"version":"1.2.3","files":[{"name":"%s","size":1,"sha256":"%s"}]}' "$name" "$1"; }
    entry "$(sha256sum new.deb | cut -d' ' -f1)" > good
    entry "$(printf '0%.0s' $(seq 64))" > other
    sign good; sign other
    refused() {
        if /usr/lib/lodestone/install-update new.deb "$1" 2>update.log; then fail "it installs with $1"; fi
        grep -q "error: the update $2" update.log || { cat update.log; fail "it doesn't say why"; }
    }
    sum="$(sha256sum /usr/bin/lodestone)"
    echo changed >> /usr/bin/lodestone
    refused good.signed "isn't signed"
    cp test.der /usr/lib/lodestone/update-key.der
    refused good "isn't signed"
    refused other.signed "was changed"
    /usr/lib/lodestone/install-update new.deb good.signed >update.log 2>&1 || { cat update.log; fail "updating"; }
    sha256sum --check --status <<<"$sum" || fail "the update isn't there"
    cmp -s test.der /usr/lib/lodestone/update-key.der && fail "the key isn't the one of the package"
    say "it updates, and refuses what is changed or not signed"
    opens /usr/bin/lodestone
    apt-get remove -yq lodestone >/dev/null 2>&1
    [[ -z "$(find /usr -iname '*lodestone*')" ]] || fail "files stay behind"
    say "removing leaves nothing in /usr"
    exit
fi

if command -v dnf >/dev/null; then
    dnf install -yq webkit2gtk4.1 gtk3 libxkbcommon-x11 \
        xorg-x11-server-Xvfb xwininfo dbus-daemon mesa-vulkan-drivers mesa-dri-drivers >/tmp/dnf.log 2>&1 ||
        { tail -20 /tmp/dnf.log; fail "the libraries in the README"; }
else
    pacman -Syu --noconfirm --needed webkit2gtk-4.1 gtk3 libxkbcommon-x11 \
        xorg-server-xvfb xorg-xauth xorg-xwininfo dbus vulkan-swrast mesa >/tmp/pacman.log 2>&1 ||
        { tail -20 /tmp/pacman.log; fail "the libraries in the README"; }
fi
useradd -m player
as_player "tar -C ~ -xzf $(realpath "$DIST")/lodestone-*.tar.gz && ~/lodestone-*/install.sh"
say "the .tar.gz installs"
opens /home/player/.local/bin/lodestone
# As Lodestone does it itself.
sum="$(sha256sum /home/player/.local/bin/lodestone)"
echo changed >> /home/player/.local/bin/lodestone
install -d -o player /tmp/update
cp "$DIST"/lodestone-*.tar.gz /tmp/update/
as_player "$(realpath "$DIST")/install_update ~/.local/bin/lodestone /tmp/update/lodestone-*.tar.gz" ||
    fail "updating"
sha256sum --check --status <<<"$sum" || fail "the update isn't there"
say "it updates"
opens /home/player/.local/bin/lodestone
as_player "~/lodestone-*/install.sh --uninstall" >/dev/null
[[ -z "$(find /home/player/.local -iname '*lodestone*' -type f)" ]] || fail "files stay behind"
say "removing leaves nothing behind"
