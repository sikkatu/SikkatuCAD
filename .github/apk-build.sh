#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
#
# Which build an APK is, as `git describe` tells it and as the app says in its settings (app/build.gradle.kts, AppBuild.kt):
#
#   bash .github/apk-build.sh name            the name of its file: SikkatuCAD-1.5.0.apk on a tag, SikkatuCAD-1.5.0-2-gf3e3c2d.apk after it
#   bash .github/apk-build.sh check FILE.apk  fails when the APK says anything else than git does, or, on a tag, another tag
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

build=$(git describe --tags --long --match "v[0-9]*" --abbrev=7 2> /dev/null || true)

case ${1:-} in
  name)
    if [ -z "$build" ]; then
      echo "SikkatuCAD-$(sed -n 's/.*versionName = "\([^"]*\)".*/\1/p' app/build.gradle.kts).apk"
    elif [[ $build =~ ^v(.+)-0-g[0-9a-f]+$ ]]; then
      echo "SikkatuCAD-${BASH_REMATCH[1]}.apk"
    else
      echo "SikkatuCAD-${build#v}.apk"
    fi
    ;;
  check)
    aapt2=$(find "$ANDROID_HOME/build-tools" -name aapt2 | sort -V | tail -1)
    said=$("$aapt2" dump resources "${2:?the APK}" | grep -A 1 ' string/build_git$' | sed -n 's/^[^"]*"\(.*\)".*$/\1/p')
    echo "the APK says \"$said\", git says \"$build\""
    [ -n "$build" ] || { echo "::error::git knows no tag here: the copy of the repository is a shallow one"; exit 1; }
    [ "$said" = "$build" ] || { echo "::error::The APK does not say which build it is"; exit 1; }
    if [ "${GITHUB_REF_TYPE:-}" = tag ]; then
      [[ $said == "$GITHUB_REF_NAME"-0-g* ]] || { echo "::error::The APK of the tag $GITHUB_REF_NAME says $said"; exit 1; }
    fi
    ;;
  *)
    echo "usage: $0 name | check FILE.apk" >&2
    exit 2
    ;;
esac
