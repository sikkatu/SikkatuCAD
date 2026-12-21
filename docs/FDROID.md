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
| Native ABI | `arm64-v8a` only |
| Permissions | `INTERNET` (the optional local API listens on `127.0.0.1`), `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_DATA_SYNC`, `POST_NOTIFICATIONS`, `WAKE_LOCK`; no outgoing connections |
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
- on a tag: the tag equals `v<versionName>`.

Run the two scripts locally (no Android SDK needed):

```bash
python3 tools/check_fdroid_metadata.py --release
python3 tools/check_licenses.py          # needs cargo and the pinned toolchain
```

## Testing on 32-bit ARM devices

In **Actions → Build APK → Run workflow**, select **Include the 32-bit ARM library alongside arm64-v8a**.
The debug APK includes both ABIs. CI checks the JNI exports and the packaged library for each ABI.
Push builds and the F-Droid release recipe remain ARM64-only.

For a local ARMv7 build, start in a clean checkout with the tools listed above:

```bash
cd rust-bridge
rustup target add armv7-linux-androideabi
cargo ndk -t armeabi-v7a -p 24 -o ../app/src/main/jniLibs build --release --locked
cd ..
./gradlew :app:assembleDebug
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
6. Create the GitHub Release `vX.Y.Z` with the section of `CHANGELOG.md` as its text.
7. F-Droid's `checkupdates` runs daily, finds the new tag by itself (`UpdateCheckMode: Tags`,
   `AutoUpdateMode: Version`), updates the metadata and opens a merge request in the data repository.
   Watch that merge request (and its build log) if the new version does not appear.

## Notes

- APKs from F-Droid are signed with F-Droid's key; APKs from GitHub Actions are signed with a debug
  key. They are different signatures: Android will not update one over the other. Uninstall first.
- Versions up to 1.0.3 were released under a previous source-available licence and are not offered to
  F-Droid; the first F-Droid version is 1.1.0 (AGPL-3.0-or-later).
- Third-party licences: see [`NOTICE.md`](../NOTICE.md).
