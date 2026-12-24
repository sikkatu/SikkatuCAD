#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Writes HanTest-Regular.otf: two Chinese letters made of plain bars, with outlines of CFF like the Chinese font of Android.

The tests take it for a font of the device, so that they do not depend on the fonts of the computer they run on.
Needs fontTools; run it only to change the font: python3 make_font.py
"""
import os

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.t2CharStringPen import T2CharStringPen

# left, bottom, right, top of each bar, in units of 1000 to the em
LETTERS = {
    "chu": (0x53A8, [(100, 740, 920, 800), (100, -60, 160, 740), (230, 600, 540, 650), (260, 340, 510, 520), (220, 120, 560, 170), (580, 470, 900, 520), (760, -40, 820, 680), (620, 240, 680, 400)]),
    "fang": (0x623F, [(420, 780, 560, 840), (140, 660, 860, 720), (140, -60, 200, 660), (800, 520, 860, 660), (200, 500, 860, 550), (280, 340, 900, 390), (470, 0, 530, 340), (530, 200, 780, 250), (720, -40, 780, 200)]),
}


def outline(bars, width):
    pen = T2CharStringPen(width, None)
    for x0, y0, x1, y1 in bars:
        pen.moveTo((x0, y0))
        for p in ((x1, y0), (x1, y1), (x0, y1)):
            pen.lineTo(p)
        pen.closePath()
    return pen.getCharString()


def main():
    fb = FontBuilder(1000, isTTF=False)
    fb.setupGlyphOrder([".notdef", *LETTERS])
    fb.setupCharacterMap({code: name for name, (code, _) in LETTERS.items()})
    glyphs = {".notdef": outline([(100, 0, 900, 50)], 1000), **{n: outline(b, 1000) for n, (_, b) in LETTERS.items()}}
    fb.setupCFF("HanTest-Regular", {"FullName": "Han Test Regular"}, glyphs, {})
    fb.setupHorizontalMetrics({n: (1000, 100) for n in glyphs})
    fb.setupHorizontalHeader(ascent=880, descent=-120)
    fb.setupNameTable({"familyName": "Han Test", "styleName": "Regular", "copyright": "2026 Sikkatu, AGPL-3.0-or-later"})
    fb.setupOS2(sTypoAscender=880, sTypoDescender=-120, sCapHeight=733)
    fb.setupPost()
    # the same bytes on every run
    fb.font["head"].created = fb.font["head"].modified = 3_849_379_200
    fb.font.recalcTimestamp = False
    fb.save(os.path.join(os.path.dirname(os.path.abspath(__file__)), "HanTest-Regular.otf"))


if __name__ == "__main__":
    main()
