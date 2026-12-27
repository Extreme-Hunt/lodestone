#!/usr/bin/env bash
# Signs the list of the files of a release, so that Lodestone can update itself
# to it (src/update.rs). Only for release.yml, which has the key:
#
#   UPDATE_KEY=<text of update-key.pem> UPDATE_KEY_PASSWORD=<its password> \
#       packaging/signing/sign.sh <version> <folder with the files>
#
# Adds lodestone-<version>-update.txt to the folder: on the first line the
# signature of everything after it.
set -euo pipefail
fail() { echo "error: $*" >&2; exit 1; }
[[ $# -eq 2 && -d "$2" ]] || fail "usage: packaging/signing/sign.sh <version> <folder with the files>"
[[ -n "${UPDATE_KEY:-}" && -n "${UPDATE_KEY_PASSWORD:-}" ]] ||
    fail "UPDATE_KEY or UPDATE_KEY_PASSWORD is empty; see docs/developing.md"
VERSION="$1"
# Another one is only for test-sign.sh.
PUBLIC="${UPDATE_PUBLIC_KEY:-$(realpath "$(dirname "$0")/../../assets/keys/lodestone-update.der")}"
cd "$2"
SIGNED="lodestone-$VERSION-update.txt"
rm -f "$SIGNED"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

entries=()
for file in *; do
    [[ "$file" =~ ^lodestone-"$VERSION"-[A-Za-z0-9_-]+(\.[A-Za-z]+)+$ ]] || fail "$file isn't a file of $VERSION"
    entries+=("{\"name\":\"$file\",\"size\":$(stat -c %s "$file"),\"sha256\":\"$(sha256sum "$file" | cut -d' ' -f1)\"}")
done
# packaging/linux/install-update reads it too: no spaces, and in this order.
(IFS=,; printf '{"version":"%s","files":[%s]}' "$VERSION" "${entries[*]}") > "$WORK/list"

export UPDATE_KEY_PASSWORD
openssl dgst -sha256 -sign <(printf '%s\n' "$UPDATE_KEY") -passin env:UPDATE_KEY_PASSWORD \
    -out "$WORK/signature" "$WORK/list" 2>/dev/null || fail "the key or its password is wrong"
# With another key nobody could update to this release.
openssl pkey -pubin -inform DER -in "$PUBLIC" -out "$WORK/public"
openssl dgst -sha256 -verify "$WORK/public" -signature "$WORK/signature" "$WORK/list" >/dev/null 2>&1 ||
    fail "this key doesn't belong to the one in Lodestone"
{ base64 -w0 "$WORK/signature"; echo; cat "$WORK/list"; } > "$SIGNED"
echo "Signed ${#entries[@]} files of $VERSION"
