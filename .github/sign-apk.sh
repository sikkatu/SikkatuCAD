#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
#
# Signs an APK with the key of SikkatuCAD (docs/SIGNING.md):
#
#   bash .github/sign-apk.sh UNSIGNED.apk SIGNED.apk
#
# The key comes in SIGNING_KEYSTORE (a PKCS #12 file in base64) and SIGNING_PASSWORD. A copy of the repository that has
# neither, a fork, gets no signed APK, and that is no error. What is signed has to have the certificate that
# docs/signing-certificate.sha256 names: an APK with any other one would not install over the app that people have.
set -euo pipefail
umask 077

in=${1:?the APK to sign}
out=${2:?where the signed APK goes}
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
record=$root/docs/signing-certificate.sha256
export SIGNING_PASSWORD=${SIGNING_PASSWORD:-}
keystore=${SIGNING_KEYSTORE:-}
unset SIGNING_KEYSTORE

fail() {
  echo "::error::$*"
  exit 1
}

if [ -z "$keystore" ] && [ -z "$SIGNING_PASSWORD" ]; then
  [ ! -e "$record" ] || [ "${GITHUB_REPOSITORY:-}" != sikkatu/SikkatuCAD ] || fail "SikkatuCAD has a key, but the secrets SIGNING_KEYSTORE and SIGNING_PASSWORD are gone (docs/SIGNING.md)"
  echo "::notice::No signing key in this repository: no signed APK is made (docs/SIGNING.md)"
  exit 0
fi
if [ -z "$keystore" ] || [ -z "$SIGNING_PASSWORD" ]; then
  fail "One of the secrets SIGNING_KEYSTORE and SIGNING_PASSWORD is missing (docs/SIGNING.md)"
fi
[ -s "$record" ] || fail "docs/signing-certificate.sha256 is missing: tools/make_signing_key.sh writes it, commit it"
[ -s "$in" ] || fail "There is no $in"

# the newest build tools of the Android SDK, or those of the system
if [ -d "${ANDROID_HOME:-}/build-tools" ]; then
  newest=$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 -type d -name '[0-9]*' ! -name '*-*' | sort -V | tail -1)
  PATH=$newest:$PATH
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf '%s' "$keystore" | openssl base64 -d -A > "$tmp/key.p12"
SIGNING_PASSWORD=$(printf '%s' "$SIGNING_PASSWORD" | tr -d '\r\n')

# The right key? Asked of the key itself, before anything is signed
openssl pkcs12 -in "$tmp/key.p12" -nokeys -passin env:SIGNING_PASSWORD -out "$tmp/cert.pem" 2> "$tmp/log" || {
  cat "$tmp/log"
  fail "SIGNING_PASSWORD does not open SIGNING_KEYSTORE (docs/SIGNING.md)"
}
openssl x509 -in "$tmp/cert.pem" -outform DER -out "$tmp/cert.der"
got=$(openssl dgst -sha256 -r "$tmp/cert.der" | cut -d ' ' -f 1)
want=$(tr -d '[:space:]' < "$record")
[ "$got" = "$want" ] || fail "The key in the secrets is not the one of SikkatuCAD: its certificate is $got, docs/signing-certificate.sha256 says $want"

# Gradle lays the files of an APK where Android wants them; only one that is not laid so is laid again
if ! zipalign -c -p 4 "$in" > /dev/null; then
  zipalign -p 4 "$in" "$tmp/aligned.apk"
  in=$tmp/aligned.apk
fi

mkdir -p "$(dirname "$out")"
apksigner sign --ks "$tmp/key.p12" --ks-type PKCS12 --ks-key-alias sikkatucad --ks-pass env:SIGNING_PASSWORD --key-pass env:SIGNING_PASSWORD \
  --v4-signing-enabled false --out "$tmp/signed.apk" "$in"
# Is it signed, and by that key? The words that apksigner prints about a certificate change with its version (build tools
# 37 say "V3.0 Signer:" for "Signer #1"), so they are only shown when something is wrong. A signature carries the
# certificate as it is, byte for byte: that is looked for.
if ! apksigner verify --print-certs "$tmp/signed.apk" > "$tmp/verify" 2>&1; then
  cat "$tmp/verify"
  fail "apksigner does not accept the signed APK"
fi
if ! python3 -c 'import sys; sys.exit(open(sys.argv[1], "rb").read() not in open(sys.argv[2], "rb").read())' "$tmp/cert.der" "$tmp/signed.apk"; then
  cat "$tmp/verify"
  fail "The signed APK does not have the certificate of SikkatuCAD"
fi
(umask 022 && cat "$tmp/signed.apk" > "$out")
echo "Signed: $(basename "$out"), $(stat -c %s "$out") bytes"
echo "SHA-256 of the file: $(sha256sum "$out" | cut -d ' ' -f 1)"
echo "SHA-256 of the certificate: $got"
