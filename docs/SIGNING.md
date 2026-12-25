# The signing key

Android installs an update over an app only when both are signed with the same key. Up to 1.3.5 every build on GitHub made
itself a debug key and threw it away, so each new version asked to remove the old one, with the drawings in it. From 1.4.0
on there is one key, and each version installs over the one before.

## Where it is

| What | Where | Secret |
| --- | --- | --- |
| the key, `sikkatucad.p12` (PKCS #12, RSA 4096, 50 years) | the owner's copies; the repository secret `SIGNING_KEYSTORE` (base64) | yes |
| its password, `password.txt` | the owner's copies; the repository secret `SIGNING_PASSWORD` | yes |
| the fingerprint of its certificate | [`signing-certificate.sha256`](signing-certificate.sha256) | no |

GitHub does not show a secret again, so **the owner's copies are the only ones that can be moved anywhere else**. Two
copies in two places, one of them not on the device where the key was made. Nobody who works on the app needs the key.

## How an APK gets signed

`Build APK` builds the release APK without a signature. Its job `sign` runs on a computer of its own, where no code of
another project is built, and calls `.github/sign-apk.sh`: it signs, compares the certificate with
`signing-certificate.sha256` and fails if they differ. The artifact `SikkatuCAD-apk` has `SikkatuCAD-<version>.apk`: from the run on the tag
of a release this is the file for the GitHub release, between two releases its name also has the commit. A fork has no secrets and gets no signed APK; its builds are green all the same.

## Making the key (once)

```bash
bash tools/make_signing_key.sh
git add docs/signing-certificate.sha256
```

It needs `openssl` and `gh`, signed in as the owner of the repository. It makes the key in `~/sikkatucad-signing-key`,
gives it to GitHub and writes the fingerprint. It prints neither the key nor the password, and never replaces a key.

## Checking an APK

```bash
apksigner verify --print-certs SikkatuCAD-1.4.0.apk
```

The `certificate SHA-256 digest` has to be the line in `signing-certificate.sha256`. What stands before these words depends
on the version of `apksigner`: `Signer #1` up to build tools 36, `V3.0 Signer:` in 37.

## If something happens

- **The secrets are gone from GitHub, or the repository moved**: put a copy of the folder at `~/sikkatucad-signing-key` and
  run `tools/make_signing_key.sh` again (`SIGNING_REPO=owner/name` for another repository). It hands over the same key.
- **All copies of the owner are lost** while GitHub still has the secrets: releases go on. Do not delete the secrets.
- **The key is lost everywhere**: a new one means that everybody has to remove the app once more. Remove
  `signing-certificate.sha256`, make a new key, and say so in the release.
- **Somebody else got the key and the password**: they can make an APK that installs over SikkatuCAD. Delete the two
  secrets, tell the users, and change to a new key with `apksigner rotate` (Android 9 and newer take it as an update).
