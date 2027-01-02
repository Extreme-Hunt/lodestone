#!/usr/bin/env bash
# Builds dist/lodestone-<version>-linux-x86_64.AppImage from the .tar.gz that
# package.sh made: the same program, together with the libraries that not every
# system has, most of all WebKitGTK for the sign-in window.
#
#   packaging/linux/appimage.sh
#
# Run it where package.sh ran, on Ubuntu 22.04. Needs patchelf and squashfs-tools.
set -euo pipefail

cd "$(dirname "$0")/../.."
VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)"
NAME="lodestone-$VERSION-linux-x86_64"
LIB=/usr/lib/x86_64-linux-gnu
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
APP="$WORK/app"

tar -C "$WORK" -xzf "dist/$NAME.tar.gz"
install -Dm755 "$WORK/$NAME/lodestone" "$APP/usr/bin/lodestone"
install -Dm644 "$WORK/$NAME/lodestone.png" "$APP/lodestone.png"
install -Dm644 packaging/linux/lodestone.desktop "$APP/lodestone.desktop"
install -Dm644 "$WORK/$NAME/LICENSE" "$APP/usr/share/doc/lodestone/LICENSE"
install -Dm644 "$WORK/$NAME/Licences.html" "$APP/usr/share/doc/lodestone/Licences.html"
ln -s lodestone.png "$APP/.DirIcon"
install -m755 packaging/linux/AppRun "$APP/AppRun"

# ---- What WebKitGTK and GTK load by themselves ----
IN="$APP$LIB"
mkdir -p "$IN/webkit2gtk-4.1" "$IN/gio/modules" "$APP/usr/share/glib-2.0" "$APP/usr/share/lodestone"
cp "$LIB"/webkit2gtk-4.1/WebKit{Network,Web}Process "$IN/webkit2gtk-4.1/"
cp -r "$LIB/webkit2gtk-4.1/injected-bundle" "$IN/webkit2gtk-4.1/"
# Secure connections.
cp "$LIB/gio/modules/libgiognutls.so" "$IN/gio/modules/"
cp -r /usr/share/glib-2.0/schemas "$APP/usr/share/glib-2.0/"
: > "$APP/usr/share/lodestone/empty"

# ---- Libraries ----
# These must be the system's own: they belong to its kernel, graphics card, sound
# or fonts, and every desktop has them. From the AppImage project's list.
SYSTEM=" ld-linux-x86-64 libanl libc libdl libm libmvec libpthread libresolv librt libutil libstdc++ libgcc_s
 libGL libEGL libGLdispatch libGLX libOpenGL libGLESv2 libdrm libglapi libgbm libxcb libxcb-dri2 libxcb-dri3 libX11
 libX11-xcb libwayland-client libasound libjack libpipewire-0.3 libfontconfig libfreetype libharfbuzz libfribidi
 libcom_err libexpat libICE libSM libusb-1.0 libuuid libz libgmp "
SYSTEM="$(tr '\n' ' ' <<<"$SYSTEM")"
{
    find "$APP" -type f \( -path '*/bin/*' -o -name 'WebKit*Process' -o -name '*.so' \) -print0 | xargs -0 ldd
    # The window looks for these while starting.
    for name in libxkbcommon.so.0 libxkbcommon-x11.so.0 libXcursor.so.1 libXi.so.6; do
        echo "$name => $LIB/$name (0x0)"
        ldd "$LIB/$name"
    done
} | sed -n 's/^\s*\(\S*\) => \(\/\S*\) .*/\1 \2/p' | sort -u | while read -r name path; do
    [[ "$SYSTEM" == *" ${name%%.so*} "* ]] || install -Dm644 "$path" "$IN/$name"
done

# ---- Everything finds its libraries in here, without a variable that games would get too ----
find "$APP/usr" -type f -print0 | while IFS= read -r -d '' file; do
    head -c4 "$file" | grep -q ELF || continue
    up="$(realpath --relative-to="$(dirname "$file")" "$IN")"
    patchelf --set-rpath "\$ORIGIN/$up" "$file"
done
# WebKit has the full path of its other programs inside. As long a path, from
# the folder that src/platform/linux/appdir.rs starts it in.
grep -lF "$LIB/webkit2gtk-4.1" "$IN"/*.so.* | xargs perl -pi -e "s{\Q/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1\E}{././/lib/x86_64-linux-gnu/webkit2gtk-4.1}g"
if grep -rlF "$LIB/webkit2gtk-4.1" "$IN"; then echo "error: a full path is left" >&2; exit 1; fi

# ---- Whose libraries these are ----
find "$IN" -type f -printf '%f\n' | sort -u | while read -r name; do
    owner="$(dpkg -S "*/$name" 2>/dev/null | sed 's/[:,].*//' | head -n1 || true)"
    [[ -n "$owner" ]] || { echo "error: no package has $name" >&2; exit 1; }
    echo "$owner"
done | sort -u > "$WORK/packages"
DOC="$APP/usr/share/doc/libraries"
mkdir -p "$DOC"
{
    echo "The libraries in here are those of Ubuntu 22.04. Only the places changed where they look"
    echo "for each other, and WebKitGTK for its own programs. How: packaging/linux/appimage.sh in"
    echo "https://github.com/Extreme-Hunt/lodestone. Their source code: https://packages.ubuntu.com/source/jammy/<name>"
    echo
    while read -r package; do
        dpkg-query -W -f '${source:Package} ${source:Version} (${Package})\n' "$package"
        cp -L "/usr/share/doc/$package/copyright" "$DOC/$package.txt"
    done < "$WORK/packages"
} > "$DOC/README.txt"
cp packaging/licences/AppImageRuntime.txt "$DOC/appimage-runtime.txt"

# ---- One file ----
# The part that mounts it, by the AppImage project.
curl -sSfL -o "$WORK/runtime" https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
echo "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d  $WORK/runtime" | sha256sum --check --quiet
mksquashfs "$APP" "$WORK/files" -root-owned -noappend -no-progress -comp zstd -Xcompression-level 19 -quiet
cat "$WORK/runtime" "$WORK/files" > "dist/$NAME.AppImage"
chmod 755 "dist/$NAME.AppImage"
ls -l "dist/$NAME.AppImage"
