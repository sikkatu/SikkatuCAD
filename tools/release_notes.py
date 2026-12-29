#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Print the text of a release on GitHub.

    python3 tools/release_notes.py > notes.md
    gh release create v1.6.0 ... --notes-file notes.md

It is the section of CHANGELOG.md for the version of `app/build.gradle.kts`, with its clips, under the animation of the README and with
the links to the beginner's guide; the short texts of the store in the other languages are folded below it.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROJECT = "https://github.com/sikkatu/SikkatuCAD"
GUIDES = {"en": "English", "ru": "Русский", "zh": "中文", "es": "Español", "th": "ไทย"}
STORE = {"Русский": "ru-RU", "中文": "zh-CN", "Español": "es-MX", "ไทย": "th"}


def main() -> int:
    gradle = (ROOT / "app" / "build.gradle.kts").read_text(encoding="utf-8")
    name = re.search(r'versionName\s*=\s*"([^"]+)"', gradle).group(1)
    code = re.search(r"versionCode\s*=\s*(\d+)", gradle).group(1)
    changes = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    section = re.search(rf"^## {re.escape(name)}\n(.*?)(?=^## |\Z)", changes, re.S | re.M)
    if section is None:
        print(f"release_notes: CHANGELOG.md has no section {name}", file=sys.stderr)
        return 1
    guides = " · ".join(
        f"[{word}]({PROJECT}/releases/download/v{name}/SikkatuCAD-guide-{lang}.pdf)" for lang, word in GUIDES.items()
    )
    print(f'<img src="{PROJECT}/raw/v{name}/docs/media/en/hero.avif" width="100%" alt="SikkatuCAD at work">\n')
    # a picture of the repository is seen in a release by its full address only
    text = re.sub(r'(?<=src=")(?=docs/)', f"{PROJECT}/raw/v{name}/", section.group(1).strip())
    # GitHub shows every line break of a release as one: the wrapped lines are joined
    print(re.sub(r"(?<=\S)\n(?: {2})?(?=[^\s#\-<])", " ", text))
    print(f"\n**Beginner's guide (PDF):** {guides}\n")
    for word, folder in STORE.items():
        short = (ROOT / "fastlane/metadata/android" / folder / "changelogs" / f"{code}.txt").read_text(encoding="utf-8").strip()
        print(f"<details>\n<summary>{word}</summary>\n\n{re.sub('(?m)^• ', '- ', short)}\n\n</details>")
    return 0


if __name__ == "__main__":
    sys.exit(main())
