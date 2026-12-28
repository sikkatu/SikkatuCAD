#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Make the README that the app shows (the string `ui_readme_full`) from README.md, README.ru.md, README.zh.md,
README.es.md and README.th.md.

    python3 tools/sync_readme.py           rewrite the string in the five strings_i18n.xml files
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
    "README.md": RES / "values" / "strings_i18n.xml",
    "README.ru.md": RES / "values-ru" / "strings_i18n.xml",
    "README.zh.md": RES / "values-zh" / "strings_i18n.xml",
    "README.es.md": RES / "values-es" / "strings_i18n.xml",
    "README.th.md": RES / "values-th" / "strings_i18n.xml",
}
SKIPPED_SECTIONS = {
    "See it at work", "Посмотрите в деле", "看看实际效果", "Míralo en acción", "ดูการทำงานจริง",
    "Building", "Сборка", "编译", "Compilación", "การคอมไพล์",
}
LINK = r"(?:\*\*)?\[[^\]]+\]\([^)]+\)(?:\*\*)?"
ONLY_LINKS = re.compile(rf"{LINK}(?: [·|] {LINK})*")
STRING = re.compile(r'(<string name="ui_readme_full">)(.*?)(</string>)', re.S)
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


def xml_text(text: str) -> str:
    """The text as the body of an Android string resource (one line: line breaks are written \\n)."""
    for bad in ("%", "\\", "@"):
        if bad in text:
            raise SystemExit(f"sync_readme: the character {bad!r} cannot go into the string unescaped; reword the README")
    text = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
    text = text.replace("'", "\\'").replace('"', '\\"')
    return text.replace("\n", "\\n")


def main() -> int:
    check = "--check" in sys.argv[1:]
    stale = []
    for readme, target in TARGETS.items():
        body = xml_text(app_text((ROOT / readme).read_text(encoding="utf-8")))
        old = target.read_text(encoding="utf-8")
        new, count = STRING.subn(lambda m: m.group(1) + body + m.group(3), old)
        if count != 1:
            raise SystemExit(f"sync_readme: {target.relative_to(ROOT)} must hold exactly one ui_readme_full")
        if new != old:
            stale.append(target.relative_to(ROOT))
            if not check:
                target.write_text(new, encoding="utf-8")
    if stale and check:
        print("The README of the app is out of date for: " + ", ".join(map(str, stale)))
        print("Run: python3 tools/sync_readme.py   and commit the result")
        return 1
    print("README of the app: " + ("rewritten " + ", ".join(map(str, stale)) if stale else "up to date"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
