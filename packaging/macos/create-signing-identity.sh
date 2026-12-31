#!/usr/bin/env bash
# One-time: create a self-signed code-signing identity "Lodestone Local Signing"
# in the login keychain, so every rebuild is signed with the same identity, which
# is how macOS and an update recognise Lodestone. macOS still asks after every
# build whether that one may read the saved logins. Idempotent. macOS will ask
# for your password once (to trust the certificate).
#
# The private key is imported with an empty trusted-application list, so every
# use (each `codesign` in bundle.sh) shows a keychain prompt: click "Allow",
# never "Always Allow". A key that codesign may use silently would let any
# process running as you sign its own binary as Lodestone and read Lodestone's
# keychain items. (Importing with no -T at all is not enough: it trusts
# /usr/bin/security, which any process can run.)
set -euo pipefail

NAME="Lodestone Local Signing"
KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"

# `find-identity -v` lists only trusted identities. Capture output first so
# grep -q cannot SIGPIPE the producer under pipefail.
valid_identities="$(security find-identity -v -p codesigning)"
if grep -qF "$NAME" <<<"$valid_identities"; then
    echo "Identity '$NAME' already present; nothing to do."
    echo "Next: packaging/macos/bundle.sh --install (click \"Allow\", not \"Always Allow\")."
    echo "If it was created by an older version of this script, codesign may use"
    echo "its key without asking. To fix that, delete it and run this script again:"
    echo "    security delete-identity -t -c \"$NAME\" \"$KEYCHAIN\""
    exit 0
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# A certificate may already exist but be untrusted (e.g. the trust prompt was
# cancelled on an earlier run). Reuse it instead of importing a duplicate.
if existing="$(security find-certificate -c "$NAME" -p "$KEYCHAIN" 2>/dev/null)" &&
    [[ -n "$existing" ]]; then
    echo "Found existing '$NAME' certificate; re-running trust only."
    echo "(If an older version of this script created it, see the delete hint printed"
    echo "when the identity is already present, and start over.)"
    printf '%s\n' "$existing" > "$TMP/cert.pem"
else
    printf '%s\n' \
        '[req]' 'distinguished_name = dn' 'x509_extensions = ext' 'prompt = no' \
        '[dn]' "CN = $NAME" \
        '[ext]' 'basicConstraints = critical,CA:false' \
        'keyUsage = critical,digitalSignature' \
        'extendedKeyUsage = critical,codeSigning' > "$TMP/openssl.cnf"

    openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
        -config "$TMP/openssl.cnf" \
        -keyout "$TMP/key.pem" -out "$TMP/cert.pem" 2>/dev/null

    # Random passphrase, never printed.
    P12_PASS="$(openssl rand -base64 24)"
    export P12_PASS

    # macOS `security import` cannot read the AES-based PKCS#12 that OpenSSL 3+
    # writes by default; -legacy (3DES/RC2) is needed when OpenSSL supports it.
    LEGACY=()
    pkcs12_help="$(openssl pkcs12 -help 2>&1 || true)"
    if grep -qF -- '-legacy' <<<"$pkcs12_help"; then
        LEGACY=(-legacy)
    fi
    openssl pkcs12 -export ${LEGACY[@]+"${LEGACY[@]}"} \
        -inkey "$TMP/key.pem" -in "$TMP/cert.pem" \
        -name "$NAME" -passout env:P12_PASS -out "$TMP/id.p12"

    # `security import` has no env-var passphrase option, so the passphrase is in
    # argv of this one short-lived local process. The p12 exists only in $TMP.
    # -T "" = no application may use the key without a prompt (see header).
    security import "$TMP/id.p12" -k "$KEYCHAIN" -P "$P12_PASS" -T "" >/dev/null
    unset P12_PASS
fi

echo "Trusting the certificate for code signing (macOS will ask for your password)..."
if ! security add-trusted-cert -p codeSign -k "$KEYCHAIN" "$TMP/cert.pem"; then
    echo "error: the trust step failed or was cancelled." >&2
    echo "Run this script again to retry; it reuses the certificate already imported." >&2
    exit 1
fi

valid_identities="$(security find-identity -v -p codesigning)"
if grep -qF "$NAME" <<<"$valid_identities"; then
    echo "Created identity '$NAME'."
    echo "Next: packaging/macos/bundle.sh --install"
    echo "Each build asks for access to its key: click \"Allow\", not \"Always Allow\"."
else
    echo "error: identity '$NAME' not listed as valid after trust." >&2
    echo "If you cancelled the trust prompt, run this script again: it reuses the" >&2
    echo "existing certificate and only repeats the trust step." >&2
    exit 1
fi
