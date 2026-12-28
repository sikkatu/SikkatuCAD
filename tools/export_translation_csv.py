#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Writes every text of the app with its English and its translation to a CSV for a native speaker (stage С31).

Columns: source, key, en, <lang>, review. The reviewer writes a better text in `review` and leaves it empty where the
translation is right; the fixes go back in a commit of their own.

Sources:
  res        app/src/main/res/values*/strings*.xml (the key is the file and the name of the string; a text that counts
             something has a row for every form of its language: NAME#one, NAME#few ...)
  core       app/src/main/java/.../CoreMessages.kt: the refusals of the core said on the screen (the key is the
             English the core sends; {1}, {2} ... are the numbers taken from it)
  palette    rust-bridge/assets/palette.json: names of elements, materials, wall types and sleeves

Usage:  python3 tools/export_translation_csv.py [--lang es] [--out strings-es-MX.csv]
"""
import argparse
import csv
import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RES = ROOT / "app" / "src" / "main" / "res"
CORE = ROOT / "app" / "src" / "main" / "java" / "com" / "sikkatu" / "sikkatucad" / "CoreMessages.kt"
PALETTE = ROOT / "rust-bridge" / "assets" / "palette.json"
# the order of the languages of a Rule in CoreMessages.kt after the English of the core
RULE_LANGS = ["ru", "zh", "es", "th"]


def strings(folder):
    out = {}
    for f in sorted(folder.glob("strings*.xml")):
        for e in ET.parse(f).getroot():
            if e.tag == "string" and e.get("translatable") != "false":
                out[(f.name, e.get("name"))] = "".join(e.itertext())
    return out


def counts(folder):
    """{(file, name): {quantity: text}} of the `<plurals>`."""
    out = {}
    for f in sorted(folder.glob("strings*.xml")):
        for e in ET.parse(f).getroot().iter("plurals"):
            out[(f.name, e.get("name"))] = {i.get("quantity"): "".join(i.itertext()) for i in e}
    return out


def kotlin_string(s):
    return json.loads('"' + s + '"')


def core_rules():
    text = CORE.read_text(encoding="utf-8")
    lit = r'"((?:[^"\\]|\\.)*)"'
    for m in re.finditer(r"Rule\(\s*" + r",\s*".join([lit] * 4) + r"\s*\)", text):
        yield [kotlin_string(x) for x in m.groups()]


def palette_texts():
    seen = set()

    def walk(v):
        if isinstance(v, dict):
            if isinstance(v.get("en"), str) and "ru" in v:
                if v["en"] not in seen:
                    seen.add(v["en"])
                    yield v
                return
            for x in v.values():
                yield from walk(x)
        elif isinstance(v, list):
            for x in v:
                yield from walk(x)

    yield from walk(json.loads(PALETTE.read_text(encoding="utf-8")))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--lang", default="es")
    ap.add_argument("--out", default="-")
    args = ap.parse_args()
    lang = args.lang
    rows = []
    en = strings(RES / "values")
    tr = strings(RES / f"values-{lang}")
    for (file, name), text in en.items():
        rows.append(["res", f"{file}:{name}", text, tr.get((file, name), ""), ""])
    translated = counts(RES / f"values-{lang}")
    for (file, name), forms in counts(RES / "values").items():
        for quantity, text in translated.get((file, name), {"other": ""}).items():
            rows.append(["res", f"{file}:{name}#{quantity}", forms.get(quantity, forms["other"]), text, ""])
    if lang in RULE_LANGS:
        i = RULE_LANGS.index(lang) + 1
        for rule in core_rules():
            rows.append(["core", rule[0], rule[0], rule[i], ""])
    for t in palette_texts():
        rows.append(["palette", t["en"], t["en"], t.get(lang, ""), ""])
    out = sys.stdout if args.out == "-" else open(args.out, "w", encoding="utf-8-sig", newline="")
    w = csv.writer(out)
    w.writerow(["source", "key", "en", lang, "review"])
    w.writerows(rows)
    missing = sum(1 for r in rows if not r[3])
    print(f"{len(rows)} texts, {missing} without {lang}", file=sys.stderr)
    return 1 if missing else 0


if __name__ == "__main__":
    sys.exit(main())
