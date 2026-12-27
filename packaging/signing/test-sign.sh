#!/usr/bin/env bash
# Tries sign.sh with keys that are made here and thrown away.
set -euo pipefail
SIGN="$(realpath "$(dirname "$0")/sign.sh")"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
cd "$WORK"
say() { echo "ok    $*"; }
fail() { echo "WRONG $*" >&2; exit 1; }

export UPDATE_KEY_PASSWORD='with spaces, "quotes" and $'
for key in right other; do
    openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:3072 -aes256 -pass env:UPDATE_KEY_PASSWORD \
        -out "$key.pem" 2>/dev/null
done
openssl pkey -in right.pem -passin env:UPDATE_KEY_PASSWORD -pubout -outform DER -out right.der
export UPDATE_PUBLIC_KEY="$WORK/right.der"
UPDATE_KEY="$(cat right.pem)"
export UPDATE_KEY
mkdir files
echo one > files/lodestone-1.2.3-linux-amd64.deb
echo three > files/lodestone-1.2.3-linux-x86_64.tar.gz

# Twice: a release can be tried again.
for _ in 1 2; do "$SIGN" 1.2.3 files >/dev/null; done
signed=files/lodestone-1.2.3-update.txt
head -n 1 "$signed" | base64 -d > signature
tail -n +2 "$signed" > list
openssl dgst -sha256 -verify <(openssl pkey -pubin -inform DER -in right.der) -signature signature list >/dev/null ||
    fail "the signature"
expected='{"version":"1.2.3","files":['
expected+='{"name":"lodestone-1.2.3-linux-amd64.deb","size":4,"sha256":"2c8b08da5ce60398e1f19af0e5dccc744df274b826abe585eaba68c525434806"},'
expected+='{"name":"lodestone-1.2.3-linux-x86_64.tar.gz","size":6,"sha256":"f6936912184481f5edd4c304ce27c5a1a827804fc7f329f43d273b8621870776"}]}'
[[ "$(cat list)" == "$expected" ]] || { cat list; fail "the list"; }
say "it signs every file"

refused() {
    if "$SIGN" "$1" files 2>error.log >/dev/null; then fail "it signs: $2"; fi
    grep -qF "error: $2" error.log || { cat error.log; fail "it doesn't say: $2"; }
    [[ ! -e "$signed" ]] || fail "a signed list stays behind"
}
rm "$signed"
refused 1.2.4 "lodestone-1.2.3-linux-amd64.deb isn't a file of 1.2.4"
UPDATE_KEY="$(cat other.pem)" refused 1.2.3 "this key doesn't belong"
UPDATE_KEY_PASSWORD=wrong refused 1.2.3 "the key or its password is wrong"
UPDATE_KEY="" refused 1.2.3 "UPDATE_KEY or"
touch files/notes.txt
refused 1.2.3 "notes.txt isn't a file"
say "it refuses another key, a wrong password and other files"
