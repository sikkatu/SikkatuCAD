#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Make the beginner's guide: one PDF file for each language.

    python3 docs/guide/build.py              English, Russian, Chinese, Spanish and Thai, into docs/guide/out
    python3 docs/guide/build.py ru zh        only these
    python3 docs/guide/build.py --check      make nothing, only look whether every word and picture is there
    python3 docs/guide/build.py --preview    also the picture of the guide in the READMEs, docs/media/LANG/guide.avif

The words are in `texts.toml`, the pictures of the screens in `pictures/LANG`, the look of the pages in `guide.css`. The
names of the buttons and the number of the version are not written there: they are read from the app, so a button that got
another name has it in the guide too. README.md tells how to change a page and how the pictures are made.

Needs Python 3.11, the packages of requirements.txt, Chrome or Chromium, qpdf, and the fonts Inter, Noto Sans CJK and Noto Sans Thai.
"""

import argparse
import html
import json
import logging
import os
import re
import shutil
import subprocess
import sys
import tomllib
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
RES = ROOT / "app" / "src" / "main" / "res"
LANGUAGES = {"en": "values", "ru": "values-ru", "zh": "values-zh", "es": "values-es", "th": "values-th"}
TAGS = {"en": "en", "ru": "ru", "zh": "zh-CN", "es": "es-MX", "th": "th"}

WIDE, NARROW = 1440, 1100  # the width of a picture in pixels: alone on its page, or one of two
FIRST_PAGE = 3  # the cover and the contents come before
PREVIEW = ("measure", "section")  # the pages that the READMEs show beside the cover


def version() -> str:
    gradle = (ROOT / "app" / "build.gradle.kts").read_text(encoding="utf-8")
    return re.search(r'versionName\s*=\s*"([^"]+)"', gradle).group(1)


def app_strings(lang: str) -> dict:
    """The texts of the app in one language; what is not translated is taken from the English ones."""
    found = {}
    for folder in dict.fromkeys(("values", LANGUAGES[lang])):
        for file in sorted((RES / folder).glob("strings*.xml")):
            for s in ET.parse(file).getroot().iter("string"):
                text = "".join(s.itertext()).strip()
                if len(text) > 1 and text[0] == text[-1] == '"':
                    text = text[1:-1]
                text = re.sub(r"\\u([0-9a-fA-F]{4})", lambda m: chr(int(m.group(1), 16)), text)
                found[s.get("name")] = text.replace("\\n", "\n").replace("\\'", "'").replace('\\"', '"').replace("%%", "%")
    return found


class Guide:
    def __init__(self, texts: dict, lang: str, out: Path):
        self.texts, self.lang = texts, lang
        self.strings = app_strings(lang)
        self.pictures = HERE / "pictures" / lang
        self.marks = json.loads((self.pictures / "marks.json").read_text(encoding="utf-8"))
        self.work = out.resolve() / f"work-{lang}"
        self.version = version()

    # ---- words

    def say(self, name: str) -> str:
        """One of the words of the guide itself."""
        return self.texts["guide"][name][self.lang].replace("{version}", self.version)

    def button(self, key: str) -> str:
        key, _, inside = key.partition("|")
        name = self.strings[key]
        return re.sub(r"%\d\$[sd]", inside, name) if inside else name

    def words(self, text: str) -> str:
        """The little markup of texts.toml as HTML."""
        text = html.escape(text, quote=False)
        text = re.sub(r"\[\[([^\]]+)\]\]", lambda m: f'<b class="key">{html.escape(self.button(m.group(1)))}</b>', text)
        text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
        return re.sub(r"(github\.com/[\w./-]+[\w/])", r'<a class="url" href="https://\1">\1</a>', text)

    # ---- pictures

    def jpeg(self, name: str, width: int) -> str:
        """The picture as a PDF holds it; the way to it from the page."""
        from PIL import Image

        file = self.work / f"{name}-{width}.jpg"
        with Image.open(self.pictures / f"{name}.avif") as im:
            im = im.convert("RGB")
            if im.width != width:
                im = im.resize((width, round(im.height * width / im.width)), Image.Resampling.LANCZOS)
            im.save(file, quality=72, subsampling=2, optimize=True, progressive=True)
        return file.name

    def picture(self, name: str, marks: list, first: int, alone: bool) -> str:
        """A screen with the numbers of the steps on it. The places are in pixels of the tablet."""
        about = self.marks[name]
        w, h = about["size"]
        half = (0.016 if alone else 0.021) * w  # half a number
        across = lambda v: f"{100 * v / w:.3f}%"
        down = lambda v: f"{100 * v / h:.3f}%"
        out = [f'<div class="picture"><img src="{self.jpeg(name, WIDE if alone else NARROW)}" alt="">']
        for n, mark in enumerate(marks):
            x, y, mw, mh = about["marks"][mark]
            x0, y0 = max(3, x - 7), max(3, y - 7)
            x1, y1 = min(w - 3, x + mw + 7), min(h - 3, y + mh + 7)
            # the number stands on the corner, a little outside of it when two pictures share the page
            aside = 0 if alone else half / 2
            cx = min(max(x0 - aside, half), w - half)
            cy = min(max(y0 - aside * 0.6, half), h - half)
            out.append(
                f'<i class="box" style="left:{across(x0)};top:{down(y0)};width:{across(x1 - x0)};height:{down(y1 - y0)}"></i>'
            )
            out.append(f'<i class="number on" style="left:{across(cx)};top:{down(cy)}">{first + n}</i>')
        return "".join(out) + "</div>"

    # ---- pages

    def steps(self, steps: list, first: int, numbered: bool) -> str:
        out = []
        for n, step in enumerate(steps):
            sign = f'<i class="number">{first + n}</i>' if numbered else '<i class="dot"></i>'
            out.append(f'<div class="step">{sign}<p>{self.words(step[self.lang])}</p></div>')
        return '<div class="steps">' + "".join(out) + "</div>"

    def body(self, page: dict) -> str:
        kind = page.get("kind")
        if kind == "fingers":
            cards = [
                f'<div class="card">{drawn}<p>{self.words(step[self.lang])}</p></div>'
                for drawn, step in zip(fingers(), page["step"])
            ]
            return '<div class="fingers">' + "".join(cards) + "</div>"
        if kind == "faq":
            return (
                '<div class="faq">'
                + "".join(f'<div class="card"><p>{self.words(s[self.lang])}</p></div>' for s in page["step"])
                + "</div>"
            )
        out, first, alone = [], 1, len(page["picture"]) == 1
        for p in page["picture"]:
            steps = p.get("step", [])
            out.append(
                f'<div>{self.picture(p["name"], p["marks"], first, alone)}</div>'
                if alone
                else "<div>" + self.picture(p["name"], p["marks"], first, alone)
            )
            out.append(self.steps(steps, first, bool(p["marks"])) + ("" if alone else "</div>"))
            first += len(steps)
        return f'<div class="{"one" if alone else "two"}">' + "".join(out) + "</div>"

    def page(self, number: int, page: dict) -> str:
        chapter = next(c for c in self.texts["chapter"] if c["id"] == page["chapter"])
        out = [
            f'<section class="page" id="p{number}"><header><span>{html.escape(chapter[self.lang])}</span><span>SikkatuCAD {self.version}</span></header>'
        ]
        out.append(f'<h2>{html.escape(page["title"][self.lang])}</h2>')
        if "before" in page:
            out.append(f'<p class="before">{self.words(page["before"][self.lang])}</p>')
        out.append(self.body(page))
        if "tip" in page:
            out.append(f'<div class="tip"><b>{html.escape(self.say("tip"))}{":" if self.lang == "th" else "."}</b> {self.words(page["tip"][self.lang])}</div>')
        out.append(f'<footer><a href="#contents">↑ {html.escape(self.say("back"))}</a><span>{number}</span></footer></section>')
        return "".join(out)

    def cover(self) -> str:
        """The house cut open on a tablet."""
        lines = "".join(f'<path d="M{v} 0V210"/>' for v in range(9, 297, 10)) + "".join(
            f'<path d="M0 {v}H297"/>' for v in range(9, 210, 10)
        )
        shadow = "".join(
            f'<rect x="{31.5 - i * 0.4}" y="{60.5 - i * 0.2}" width="{234 + i * 0.8}" height="{150 + i}" rx="{8 + i * 0.3}"/>'
            for i in range(14)
        )
        return f"""<section class="page cover"><svg viewBox="0 0 297 210"><defs>
<linearGradient id="night" x2=".35" y2="1"><stop stop-color="#13203c"/><stop offset="1" stop-color="#080d1a"/></linearGradient>
<radialGradient id="glow" cx=".5" cy=".7" r=".62"><stop stop-color="#2e5cbf" stop-opacity=".34"/><stop offset="1" stop-color="#050812" stop-opacity="0"/></radialGradient>
<linearGradient id="edge" x2="0" y2="1"><stop stop-color="#3d4554"/><stop offset="1" stop-color="#212633"/></linearGradient>
<clipPath id="glass"><rect x="38.5" y="65" width="220" height="137.5" rx="3"/></clipPath></defs>
<rect width="297" height="210" fill="url(#night)"/><g stroke="#8cbfff" stroke-opacity=".07" stroke-width=".25">{lines}</g><rect width="297" height="210" fill="url(#glow)"/>
<g fill="#000" fill-opacity=".04">{shadow}</g><rect x="34" y="60.5" width="229" height="146.5" rx="7.5" fill="url(#edge)"/><rect x="34.5" y="61" width="228" height="145.5" rx="7" fill="#040509"/>
<image href="{self.jpeg("section", WIDE)}" x="38.5" y="65" width="220" height="137.5" preserveAspectRatio="none" clip-path="url(#glass)"/></svg>
<div class="name">SikkatuCAD</div><div class="version">{html.escape(self.say("version"))}</div>
<h1>{html.escape(self.say("title"))}</h1><p>{html.escape(self.say("sub"))}</p></section>"""

    def contents(self) -> str:
        out = []
        for chapter in self.texts["chapter"]:
            rows = [
                f'<a href="#p{n}"><span>{html.escape(p["title"][self.lang])}</span><span>{n}</span></a>'
                for n, p in enumerate(self.texts["page"], FIRST_PAGE)
                if p["chapter"] == chapter["id"]
            ]
            out.append(f"<div><h3>{html.escape(chapter[self.lang])}</h3>{''.join(rows)}</div>")
        between = {"zh": "。", "th": " · "}.get(self.lang, ". ")
        about = html.escape(self.say("how") + between + self.say("free"))
        return (
            f'<section class="page contents" id="contents"><h1>{html.escape(self.say("contents"))}</h1><div class="chapters">{"".join(out)}</div>'
            f'<div class="about">{about}</div><footer><span></span><span>2</span></footer></section>'
        )

    def document(self) -> str:
        pages = "".join(self.page(n, p) for n, p in enumerate(self.texts["page"], FIRST_PAGE))
        style = (HERE / "guide.css").read_text(encoding="utf-8")
        title = f'SikkatuCAD: {html.escape(self.say("title"))}'
        return (
            f'<!doctype html><html lang="{TAGS[self.lang]}" class="{self.lang}"><head><meta charset="utf-8"><title>{title}</title>'
            f"<style>{style}</style></head><body>{self.cover()}{self.contents()}{pages}</body></html>"
        )

    def build(self, pdf: Path) -> int:
        """Writes the PDF; returns the number of its pages."""
        from pypdf import PdfReader, PdfWriter
        from pypdf.generic import NameObject, create_string_object

        shutil.rmtree(self.work, ignore_errors=True)
        self.work.mkdir(parents=True)
        page = self.work / "guide.html"
        page.write_text(self.document(), encoding="utf-8")
        raw = self.work / "raw.pdf"
        subprocess.run(
            [
                chrome(),
                "--headless=new",
                "--no-sandbox",
                "--disable-gpu",
                "--allow-file-access-from-files",
                "--no-pdf-header-footer",
                "--generate-pdf-document-outline",
                "--virtual-time-budget=8000",
                f"--print-to-pdf={raw}",
                page.as_uri(),
            ],
            check=True,
            stderr=subprocess.DEVNULL,
        )
        logging.getLogger("pypdf").setLevel(logging.ERROR)  # it wonders that Chrome counts its objects otherwise
        reader = PdfReader(raw)
        writer = PdfWriter(clone_from=reader)
        writer.add_metadata(
            {
                "/Title": "SikkatuCAD: " + self.say("title"),
                "/Author": "Sikkatu",
                "/Subject": self.say("sub"),
                "/Keywords": "SikkatuCAD, DXF, DWG, IFC, BIM, CAD",
            }
        )
        writer.root_object[NameObject("/Lang")] = create_string_object(TAGS[self.lang])
        named = self.work / "named.pdf"
        writer.write(named)
        subprocess.run(
            ["qpdf", "--object-streams=generate", "--recompress-flate", "--compression-level=9", named, pdf], check=True
        )
        return len(reader.pages)

    def preview(self, pdf: Path, to: Path):
        """The cover and two pages side by side, for the README."""
        from PIL import Image, ImageDraw

        numbers = [1, *(n for n, p in enumerate(self.texts["page"], FIRST_PAGE) if p["id"] in PREVIEW)]
        w, h, gap = 552, 390, 18
        strip = Image.new("RGBA", (len(numbers) * (w + gap) - gap, h))
        glass, edge = Image.new("L", (4 * w, 4 * h)), Image.new("L", (4 * w, 4 * h))  # drawn four times as large, to be smooth
        ImageDraw.Draw(glass).rounded_rectangle([0, 0, 4 * w - 1, 4 * h - 1], 40, fill=255)
        ImageDraw.Draw(edge).rounded_rectangle([0, 0, 4 * w - 1, 4 * h - 1], 40, outline=255, width=8)
        glass, edge = (m.resize((w, h), Image.Resampling.LANCZOS) for m in (glass, edge))
        for i, n in enumerate(numbers):
            page = self.work / f"page-{n}"
            subprocess.run(
                ["pdftoppm", "-r", "200", "-f", str(n), "-l", str(n), "-png", "-singlefile", pdf, page],
                check=True,
                stderr=subprocess.DEVNULL,
            )
            with Image.open(f"{page}.png") as im:
                strip.paste(im.convert("RGB").resize((w, h), Image.Resampling.LANCZOS), (i * (w + gap), 0), glass)
            strip.paste((176, 188, 204), (i * (w + gap), 0, i * (w + gap) + w, h), edge)
        to.parent.mkdir(parents=True, exist_ok=True)
        strip.save(to, quality=60, speed=4, subsampling="4:4:4")


def fingers() -> list:
    """What the fingers do on the screen, drawn: one of them, two, two quick taps, one tap."""
    finger = lambda x, y: f'<circle cx="{x}" cy="{y}" r="11" fill="#fff" fill-opacity=".85" stroke="#0b1220" stroke-width="1.6"/>'
    arrow = (
        lambda x0, y0, x1, y1: f'<path d="M{x0} {y0}L{x1} {y1}" stroke="#f5a623" stroke-width="3.2" stroke-linecap="round" marker-end="url(#tip)"/>'
    )
    ring = (
        lambda x, y, r, w, o: f'<circle cx="{x}" cy="{y}" r="{r}" fill="none" stroke="#f5a623" stroke-width="{w}" opacity="{o}"/>'
    )
    plan = '<path d="M46 34h70v56H46zM80 34v30M80 64h36M46 66h18" stroke="#5e79a8" stroke-width="1.4" fill="none" opacity=".8"/>'
    screen = lambda what: (
        '<svg viewBox="0 0 160 124"><defs><marker id="tip" markerWidth="5" markerHeight="5" refX="2.2" refY="2.5" orient="auto">'
        '<path d="M0 0L5 2.5L0 5z" fill="#f5a623"/></marker></defs><rect x="6" y="8" width="148" height="108" rx="11" fill="#0b1220"/>'
        f'<rect x="11" y="13" width="138" height="98" rx="7" fill="#14223c"/>{plan}{what}</svg>'
    )
    return [
        screen(arrow(80, 62, 122, 62) + arrow(80, 62, 38, 62) + arrow(80, 62, 80, 28) + arrow(80, 62, 80, 96) + finger(80, 62)),
        screen(arrow(70, 70, 40, 92) + arrow(90, 54, 120, 32) + finger(68, 72) + finger(92, 52)),
        screen(
            ring(80, 62, 24, 3, 1)
            + ring(80, 62, 33, 2.2, 0.6)
            + finger(80, 62)
            + '<text x="126" y="102" font-size="19" font-weight="700" fill="#f5a623" text-anchor="middle">×2</text>'
        ),
        screen('<path d="M80 64h36" stroke="#7fe3ff" stroke-width="4.5"/>' + ring(98, 64, 19, 3, 1) + finger(98, 64)),
    ]


def chrome() -> str:
    names = [os.environ.get("CHROME", ""), "google-chrome", "google-chrome-stable", "chromium", "chromium-browser"]
    found = next((path for path in map(shutil.which, filter(None, names)) if path), None)
    if not found:
        raise SystemExit("guide: no Chrome or Chromium; name it in the variable CHROME")
    return found


def faults(texts: dict) -> list:
    """What is missing or does not fit together, in words."""
    wrong = []
    chapters = {c["id"] for c in texts["chapter"]}
    strings = {lang: app_strings(lang) for lang in LANGUAGES}
    marks = {lang: json.loads((HERE / "pictures" / lang / "marks.json").read_text(encoding="utf-8")) for lang in LANGUAGES}

    def told(where: str, said: dict):
        for lang in LANGUAGES:
            text = said.get(lang)
            if not text:
                wrong.append(f"{where}: no words in {lang}")
                continue
            for key in re.findall(r"\[\[([^\]|]+)", text):
                if key not in strings[lang]:
                    wrong.append(f"{where}, {lang}: the app has no string {key}")

    for name, said in texts["guide"].items():
        told(name, said)
    for c in texts["chapter"]:
        told(f"chapter {c['id']}", c)
    used = {"section"}  # the cover shows it
    for p in texts["page"]:
        where = f"page {p['id']}"
        if p["chapter"] not in chapters:
            wrong.append(f"{where}: no chapter {p['chapter']}")
        for part in ("title", "before", "tip"):
            if part in p:
                told(f"{where}, {part}", p[part])
        for n, step in enumerate(p.get("step", []), 1):
            told(f"{where}, step {n}", step)
        for picture in p.get("picture", []):
            name, steps = picture["name"], picture.get("step", [])
            used.add(name)
            for n, step in enumerate(steps, 1):
                told(f"{where}, {name}, step {n}", step)
            if picture["marks"] and len(picture["marks"]) != len(steps):
                wrong.append(f"{where}, {name}: {len(picture['marks'])} marks for {len(steps)} steps")
            for lang in LANGUAGES:
                if not (HERE / "pictures" / lang / f"{name}.avif").is_file() or name not in marks[lang]:
                    wrong.append(f"{where}: no picture pictures/{lang}/{name}.avif, or it is not in marks.json")
                elif picture["marks"] and max(picture["marks"]) >= len(marks[lang][name]["marks"]):
                    wrong.append(f"{where}, {name}, {lang}: no mark {max(picture['marks'])}")
    for lang in LANGUAGES:
        for file in sorted((HERE / "pictures" / lang).glob("*.avif")):
            if file.stem not in used:
                wrong.append(f"pictures/{lang}/{file.name} is on no page")
    return wrong


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    ap.add_argument("language", nargs="*", choices=[*LANGUAGES, []], help="en, ru, zh, es, th; without one: all five")
    ap.add_argument("--check", action="store_true", help="only look whether every word and picture is there")
    ap.add_argument("--preview", action="store_true", help="also docs/media/LANG/guide.avif for the READMEs (needs pdftoppm)")
    ap.add_argument("--out", type=Path, default=HERE / "out", help="the folder for the PDF files")
    args = ap.parse_args()
    texts = tomllib.loads((HERE / "texts.toml").read_text(encoding="utf-8"))
    wrong = faults(texts)
    for line in wrong:
        print("guide:", line, file=sys.stderr)
    if wrong:
        return 1
    if args.check:
        print(f"guide: {len(texts['page']) + FIRST_PAGE - 1} pages, every word and picture is there")
        return 0
    args.out.mkdir(parents=True, exist_ok=True)
    for lang in args.language or LANGUAGES:
        pdf = args.out / f"SikkatuCAD-guide-{lang}.pdf"
        guide = Guide(texts, lang, args.out)
        pages = guide.build(pdf)
        expected = len(texts["page"]) + FIRST_PAGE - 1
        if pages != expected:
            raise SystemExit(f"guide: {pdf.name} has {pages} pages instead of {expected}: something does not fit on its page")
        print(f"{pdf}: {pages} pages, {pdf.stat().st_size / 1e6:.1f} MB")
        if args.preview:
            guide.preview(pdf, ROOT / "docs" / "media" / lang / "guide.avif")
    return 0


if __name__ == "__main__":
    sys.exit(main())
