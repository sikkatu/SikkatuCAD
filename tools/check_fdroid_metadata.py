#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Checks the F-Droid / fastlane metadata that lives in this repository.

Limits are the ones fdroidserver enforces (char_limits): name 50, summary 80, description 4000,
whatsNew 500 characters.

Usage:  python3 tools/check_fdroid_metadata.py [--release]
  --release   additionally require fastlane/metadata/android/en-US/changelogs/<versionCode>.txt
              for the versionCode in app/build.gradle.kts (used for release branches and tags)
"""
import argparse
import re
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
META = ROOT / "fastlane" / "metadata" / "android"
LIMITS = {"title.txt": 50, "short_description.txt": 80, "full_description.txt": 4000}
errors = []


def err(msg):
    errors.append(msg)
    print("ERROR:", msg, file=sys.stderr)


def read(path):
    return path.read_text(encoding="utf-8")


def png_size(path):
    data = path.read_bytes()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    return struct.unpack(">II", data[16:24])


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--release", action="store_true")
    args = ap.parse_args()

    gradle = read(ROOT / "app" / "build.gradle.kts")
    code = int(re.search(r"versionCode\s*=\s*(\d+)", gradle).group(1))
    name = re.search(r'versionName\s*=\s*"([^"]+)"', gradle).group(1)
    print(f"app/build.gradle.kts: versionName={name} versionCode={code}")

    locales = sorted(p for p in META.iterdir() if p.is_dir())
    if not any(p.name == "en-US" for p in locales):
        err("fastlane/metadata/android/en-US is missing")
    for loc in locales:
        for fname, limit in LIMITS.items():
            f = loc / fname
            if not f.is_file():
                err(f"{loc.name}/{fname} is missing")
                continue
            text = read(f).rstrip("\n")
            if len(text) > limit:
                err(f"{loc.name}/{fname}: {len(text)} characters, limit {limit}")
            if fname == "short_description.txt":
                if "\n" in text:
                    err(f"{loc.name}/{fname}: must be a single line")
                if text.endswith((".", "。")):
                    err(f"{loc.name}/{fname}: must not end with a period")
        for ch in sorted((loc / "changelogs").glob("*")) if (loc / "changelogs").is_dir() else []:
            if not re.fullmatch(r"\d+\.txt", ch.name):
                err(f"{loc.name}/changelogs/{ch.name}: name must be <versionCode>.txt")
                continue
            n = len(read(ch).rstrip("\n"))
            if n > 500:
                err(f"{loc.name}/changelogs/{ch.name}: {n} characters, limit 500")
        for img in sorted((loc / "images").rglob("*")) if (loc / "images").is_dir() else []:
            if img.is_file() and img.suffix.lower() not in (".png", ".jpg", ".jpeg"):
                err(f"{img.relative_to(ROOT)}: only png/jpg are allowed in images/")

    icon = META / "en-US" / "images" / "icon.png"
    if not icon.is_file():
        err("en-US/images/icon.png is missing")
    elif png_size(icon) != (512, 512):
        err(f"en-US/images/icon.png must be a 512x512 PNG, found {png_size(icon)}")

    shots = list((META / "en-US" / "images" / "phoneScreenshots").glob("*")) \
        if (META / "en-US" / "images" / "phoneScreenshots").is_dir() else []
    print(f"phone screenshots: {len(shots)}" + ("" if shots else "  (none yet; optional but recommended)"))

    if args.release:
        for loc in locales:
            if loc.name == "en-US" and not (loc / "changelogs" / f"{code}.txt").is_file():
                err(f"en-US/changelogs/{code}.txt is missing for versionCode {code}")

    if errors:
        return 1
    print("fastlane metadata OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
