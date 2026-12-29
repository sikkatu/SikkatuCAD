#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Make the README that the app shows (the raw resource `readme`) from README.md, README.ru.md, README.zh.md,
README.es.md and README.th.md.

    python3 tools/sync_readme.py           rewrite it in the five languages
    python3 tools/sync_readme.py --check   change nothing, exit 1 if a file is out of date (the CI runs this)

The app shows the same README as GitHub, in the little Markdown of `MiniMarkdown` (headings, `- ` bullets, paragraphs,
`**bold**`, `code`). So the title, the pictures and clips, every line of HTML, the rows that hold nothing but links, the code
blocks, and the sections with the clips and about building are left out; hard-wrapped lines are joined; `[text](https://...)`
becomes `text (https://...)` and a link to a file of the repository becomes its text.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RES = ROOT / "app" / "src" / "main" / "res"
TARGETS = {
    "README.md": RES / "raw" / "readme.md",
    "README.ru.md": RES / "raw-ru" / "readme.md",
    "README.zh.md": RES / "raw-zh" / "readme.md",
    "README.es.md": RES / "raw-es" / "readme.md",
    "README.th.md": RES / "raw-th" / "readme.md",
}
SKIPPED_SECTIONS = {
    "See it at work", "Посмотрите в деле", "看看实际效果", "Míralo en acción", "ดูการทำงานจริง",
    "Building", "Сборка", "编译", "Compilación", "การคอมไพล์",
}
LINK = r"(?:\*\*)?\[[^\]]+\]\([^)]+\)(?:\*\*)?"
ONLY_LINKS = re.compile(rf"{LINK}(?: [·|] {LINK})*")
CJK = re.compile(r"[　-鿿＀-￯]")


def join(a: str, b: str) -> str:
    """Join two wrapped lines: a space, except next to Chinese characters."""
    if CJK.match(a[-1]) or CJK.match(b[0]):
        return a + b
    return a + " " + b


def inline(text: str) -> str:
    text = re.sub(
        r"\[([^\]]+)\]\(([^)]+)\)",
        lambda m: f"{m.group(1)} ({m.group(2)})" if m.group(2).startswith("http") and m.group(1) != m.group(2) else m.group(1),
        text,
    )
    text = text.replace("**", "\0")
    text = re.sub(r"\*([^*\n]+)\*", r"\1", text)  # *italic* -> plain (the bold is hidden in \0 meanwhile)
    return text.replace("\0", "**")


def blocks_of(markdown: str):
    """[(kind, text)] with kind in 'h1', 'h2', 'h3', 'bullet', 'para'; the parts that the app leaves out are dropped."""
    blocks = []
    cur = None  # [kind, text] of the paragraph or bullet being collected
    in_code = False
    skipping = False

    def flush():
        nonlocal cur
        if cur is not None:
            blocks.append((cur[0], inline(cur[1])))
            cur = None

    for raw in markdown.splitlines():
        line = raw.rstrip()
        if line.lstrip().startswith("```"):
            in_code = not in_code
            flush()
            continue
        if in_code:
            continue
        stripped = line.strip()
        if not stripped:
            flush()
            continue
        heading = re.match(r"(#{1,3}) (.*)", stripped)
        if heading:
            flush()
            level, title = len(heading.group(1)), heading.group(2).strip()
            if level == 1:
                continue  # the dialog has its own title
            if level == 2:
                skipping = title in SKIPPED_SECTIONS
            if not skipping:
                blocks.append((f"h{level}", title))
            continue
        if skipping or stripped.startswith(("![", "<")) or ONLY_LINKS.fullmatch(stripped):
            flush()
            continue
        if stripped.startswith("- "):
            flush()
            cur = ["bullet", stripped[2:].strip()]
        elif cur is None:
            cur = ["para", stripped]
        else:
            cur[1] = join(cur[1], stripped)
    flush()
    return blocks


def app_text(markdown: str) -> str:
    out = []
    previous = None
    for kind, text in blocks_of(markdown):
        if previous is not None:
            out.append("\n" if previous.startswith("h") and kind in ("bullet", "para") or previous == kind == "bullet" else "\n\n")
        out.append(("#" * int(kind[1]) + " " + text) if kind.startswith("h") else (("- " + text) if kind == "bullet" else text))
        previous = kind
    return "".join(out)


def main() -> int:
    check = "--check" in sys.argv[1:]
    stale = []
    for readme, target in TARGETS.items():
        new = app_text((ROOT / readme).read_text(encoding="utf-8")) + "\n"
        if not target.is_file() or target.read_text(encoding="utf-8") != new:
            stale.append(target.relative_to(ROOT))
            if not check:
                target.parent.mkdir(exist_ok=True)
                target.write_text(new, encoding="utf-8")
    if stale and check:
        print("The README of the app is out of date for: " + ", ".join(map(str, stale)))
        print("Run: python3 tools/sync_readme.py   and commit the result")
        return 1
    print("README of the app: " + ("rewritten " + ", ".join(map(str, stale)) if stale else "up to date"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
