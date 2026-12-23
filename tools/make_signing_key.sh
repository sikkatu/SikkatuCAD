#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
#
# Makes the key that the APKs of SikkatuCAD are signed with and hands it to GitHub Actions (docs/SIGNING.md).
#
#   bash tools/make_signing_key.sh
#
# Needed once in the life of the app. The key is made on this device. It goes to two places: the encrypted secrets of the
# repository (SIGNING_KEYSTORE, SIGNING_PASSWORD) and the folder ~/sikkatucad-signing-key, which the owner keeps a copy
# of. Neither the key nor its password is printed. What everybody may know, the fingerprint of its certificate, is written
# to docs/signing-certificate.sha256, to be committed.
#
# Safe to run again: a key that is there is never replaced, it is only handed to GitHub once more.
set -euo pipefail
umask 077

repo=${SIGNING_REPO:-sikkatu/SikkatuCAD}
dir=${SIGNING_DIR:-$HOME/sikkatucad-signing-key}
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
record=$root/docs/signing-certificate.sha256
store=$dir/sikkatucad.p12
word=$dir/password.txt

stop() {
  echo "STOP: $*" >&2
  exit 1
}

command -v openssl > /dev/null || stop "openssl is not installed (Termux: pkg install openssl-tool; Debian: apt install openssl)"
command -v gh > /dev/null || stop "gh is not installed (Termux: pkg install gh)"
secrets=$(gh secret list --repo "$repo") || stop "gh may not see the secrets of $repo: sign in as its owner with 'gh auth login' and run this again"

if [ -e "$store" ] || [ -e "$word" ]; then
  if [ ! -s "$store" ] || [ ! -s "$word" ]; then
    stop "$dir has only one half of the key; do not delete it, ask"
  fi
  echo "The key is there already: $dir"
else
  # a second key would cut everybody who has the app off from its updates
  [ ! -e "$record" ] || stop "SikkatuCAD has a key (docs/signing-certificate.sha256) and it is not in $dir: put the owner's copy there"
  if grep -q '^SIGNING_KEYSTORE[[:space:]]' <<< "$secrets"; then
    stop "GitHub has a key already and it is not in $dir: put the owner's copy there"
  fi
  rmdir "$dir" 2> /dev/null || [ ! -e "$dir" ] || stop "$dir has other files in it"
  mkdir -p "$(dirname "$dir")"
  new=$(mktemp -d "$dir.XXXXXX")
  trap 'rm -rf "$new"' EXIT
  password=$(openssl rand -hex 32)
  export password
  echo "Making the key, this takes up to a minute..."
  openssl req -x509 -newkey rsa:4096 -sha256 -days 18250 -subj "/O=Sikkatu/CN=SikkatuCAD" \
    -keyout "$new/key.pem" -passout env:password -out "$new/cert.pem" 2> "$new/log" || { cat "$new/log" >&2; stop "openssl made no key"; }
  openssl pkcs12 -export -name sikkatucad -inkey "$new/key.pem" -in "$new/cert.pem" -passin env:password -passout env:password -out "$new/sikkatucad.p12"
  printf '%s' "$password" > "$new/password.txt"
  rm "$new/key.pem" "$new/cert.pem" "$new/log"
  # the folder appears whole or not at all
  mv "$new" "$dir"
  trap - EXIT
  echo "The key is made: $dir"
fi

password=$(tr -d '\r\n' < "$word")
export password
certificate=$(openssl pkcs12 -in "$store" -nokeys -passin env:password) || stop "the password in $word does not open $store"
fingerprint=$(openssl x509 -outform DER <<< "$certificate" | openssl dgst -sha256 -r | cut -d ' ' -f 1)
[ "${#fingerprint}" = 64 ] || stop "no certificate in $store"
if [ -e "$record" ] && [ "$(tr -d '[:space:]' < "$record")" != "$fingerprint" ]; then
  stop "the key in $dir is not the one of SikkatuCAD (docs/signing-certificate.sha256)"
fi

refused="GitHub did not take the secrets. The key is safe in $dir: let gh write secrets of $repo ('gh auth login') and run this again"
openssl base64 -A -in "$store" | gh secret set SIGNING_KEYSTORE --repo "$repo" || stop "$refused"
printf '%s' "$password" | gh secret set SIGNING_PASSWORD --repo "$repo" || stop "$refused"
(umask 022 && printf '%s\n' "$fingerprint" > "$record")

echo "GitHub has the key. Fingerprint of the certificate: $fingerprint"
echo "Next: commit docs/signing-certificate.sha256, and give the owner a copy of $dir"
