# F-Droid

F-Droid builds the app itself, from source, at a release tag, and signs it with its own key.
Everything it needs is in this repository; the build recipe for the F-Droid data repository is in
[`docs/fdroid/com.sikkatu.sikkatucad.yml`](fdroid/com.sikkatu.sikkatucad.yml).

## What F-Droid builds

| Item | Value |
| --- | --- |
| Application id | `com.sikkatu.sikkatucad` |
| Source | tag `vX.Y.Z` on `main`; the tag must equal `v` + `versionName` in `app/build.gradle.kts` |
| JDK / Gradle | 17 / wrapper (8.7) |
| Rust | exactly the version in `rust-bridge/rust-toolchain.toml` (now 1.99.0; `openbim-ifc` needs >= 1.99) |
| cargo-ndk | 4.1.2, installed from source with `--locked` |
| NDK | r28c (`28.2.13676358`) |
| Native ABI | `arm64-v8a` only (the only ABI that is tested) |
| Permissions | `INTERNET` (the optional local API listens on `127.0.0.1`), `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_DATA_SYNC`, `POST_NOTIFICATIONS`, `WAKE_LOCK`, `RECORD_AUDIO` (spoken notes on a drawing, asked for when the person records the first one; photographs are taken by the camera app); no outgoing connections |
| Network libraries, trackers, ads | none |

The recipe installs Rust with `rustup toolchain install`, which reads `rust-toolchain.toml`.
**When you change the toolchain, change only that file**; the recipe follows it.

## Checks that run in CI

`.github/workflows/fdroid-check.yml` runs on `fdroid*` and `release*` branches, on tags `v*` and
manually. It performs the same steps as the recipe and then verifies the unsigned release APK:

- `tools/check_licenses.py`: every crate of the Android build graph has a free licence alternative.
- `tools/check_fdroid_metadata.py`: lengths and files of `fastlane/metadata/android/*`
  (`--release` also requires `changelogs/<versionCode>.txt`).
- the APK asks for no permission outside the list above (a surprise permission fails the check) and has only `lib/arm64-v8a/libcadbridge.so` as native code.
- the APK says which build it is, as `git describe` tells it (`.github/apk-build.sh`); on a tag: the tag equals `v<versionName>`.

Run the two scripts locally (no Android SDK needed):

```bash
python3 tools/check_fdroid_metadata.py --release
python3 tools/check_licenses.py          # needs cargo and the pinned toolchain
```

## Metadata

Store text lives in `fastlane/metadata/android/<locale>/` (`title.txt`, `short_description.txt`,
`full_description.txt`, `changelogs/<versionCode>.txt`, `images/icon.png`,
`images/phoneScreenshots/*.png`). F-Droid reads it from the tag. A changelog `N.txt` is shown for the
build whose `versionCode` is `N`, so add `changelogs/<versionCode>.txt` **before** tagging a release.

## Release checklist

1. Bump `versionCode` and `versionName` in `app/build.gradle.kts`.
2. Add `fastlane/metadata/android/en-US/changelogs/<versionCode>.txt` (<= 500 characters; ru-RU and
   zh-CN are optional) and a section for the version in `CHANGELOG.md` (the full list). If a `README*.md`
   changed, run `python3 tools/sync_readme.py`: the README shown in the app is made from them (CI checks it).
3. Update `docs/fdroid/com.sikkatu.sikkatucad.yml` (`versionName`, `versionCode`, `commit`, `CurrentVersion`,
   `CurrentVersionCode`).
4. Merge to `main`, then tag: `git tag vX.Y.Z && git push origin vX.Y.Z`.
5. Check the green "F-Droid build check" run for the tag.
6. Create the GitHub Release `vX.Y.Z` with these files:
   - `SikkatuCAD-X.Y.Z.apk` from the artifact `SikkatuCAD-apk` of the run of `Build APK` **on the tag** (signed: see
     [`SIGNING.md`](SIGNING.md)). Not the one of the run on `main` before it: that was built without the tag, so it calls itself
     `vX.Y.(Z-1) + N` in the settings, and its file is named so;
   - the four `SikkatuCAD-guide-*.pdf` from the artifact `SikkatuCAD-guide` of the run of `Guide` on the tag: the READMEs link to
     them ([`guide/README.md`](guide/README.md)).

   Its text is `release-notes.md` from the same artifact: the section of `CHANGELOG.md` and the links to the guide, as
   `python3 tools/release_notes.py` prints them.
7. F-Droid's `checkupdates` runs daily, finds the new tag by itself (`UpdateCheckMode: Tags`,
   `AutoUpdateMode: Version`), updates the metadata and opens a merge request in the data repository.
   Watch that merge request (and its build log) if the new version does not appear.

## Notes

- APKs from F-Droid are signed with F-Droid's key; APKs of the GitHub releases, from 1.4.0 on, with the key of
  SikkatuCAD ([`SIGNING.md`](SIGNING.md)). They are different signatures: Android will not update one over the other.
  Uninstall first. The debug APK of `Build APK` has a throwaway key and is for tests only.
- Versions up to 1.0.3 were released under a previous source-available licence and are not offered to
  F-Droid; the first F-Droid version is 1.1.0 (AGPL-3.0-or-later).
- Third-party licences: see [`NOTICE.md`](../NOTICE.md).
