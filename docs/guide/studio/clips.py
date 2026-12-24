# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""The clips of the README and the animation at its top, from the filmed scenes.

`studio.py` calls it; the words are in captions.toml.
"""

import tomllib
from math import pi
from pathlib import Path

import cairocffi as cairo
import cv2
import numpy as np
from PIL import Image, ImageDraw

import film

HERE = Path(__file__).resolve().parent
MEDIA = HERE.parent.parent / "media"
FPS = 25

CLIP_WIDTH, BAND = 840, 118

# the first animation: the whole of it, and the glass of the tablet in it
WIDTH, HEIGHT = 1200, 846
GLASS_W, GLASS_H = 1024, 640
GLASS_X, GLASS_Y = (WIDTH - GLASS_W) // 2, HEIGHT - GLASS_H - 34


def make(studio, what: str, lang: str, names: list):
    """Films what is missing and makes `clips` or the `hero` of one language in docs/media."""
    texts = tomllib.loads((HERE / "captions.toml").read_text(encoding="utf-8"))
    folder, to = studio.films / lang, MEDIA / lang
    to.mkdir(parents=True, exist_ok=True)
    if what == "hero":
        missing = sorted({m["scene"] for m in texts["moment"]} - {f.stem for f in folder.glob("*.mkv")})
        if missing:
            studio.film(lang, "Clips", missing)
        _write(folder, to, "hero", moments(folder, texts["moment"], lang))
        return
    clips = [c for c in texts["clip"] if not names or c["name"] in names]
    unknown = set(names) - {c["name"] for c in clips}
    if unknown:
        raise SystemExit(f"clips: no clip {', '.join(sorted(unknown))} in captions.toml")
    studio.film(lang, "Clips", [s for c in clips for s in c["scenes"]])
    for c in clips:
        _write(folder, to, c["name"], clip(folder, c, lang))


def _write(folder: Path, to: Path, name: str, pictures):
    mp4 = folder / f"{name}.mp4" if name == "hero" else folder / f"clip-{name}.mp4"
    film.write(mp4, pictures, FPS)
    size = film.shrink(mp4, to / f"{name}.avif")
    print(f"clips: {to.name}/{name}.avif, {size // 1024} KB", flush=True)


def clip(folder: Path, about: dict, lang: str):
    """The scenes of a clip one after another; one melts into the next."""
    said = {k: v[lang] for k, v in about["said"].items()}
    words = film.Words(lang, CLIP_WIDTH, BAND, about["title"][lang], said)
    last = None
    for n, scene in enumerate(about["scenes"]):
        take = film.Take(folder, scene)
        begin = about.get("begin", [0] * (n + 1))[n]
        for i, (picture, ms) in enumerate(film.play(take, CLIP_WIDTH, FPS, begin, words=words)):
            if i == 0 and last is not None:
                for k in range(1, 7):
                    yield cv2.addWeighted(picture, k / 7, last, 1 - k / 7, 0), 1000 / FPS
            yield picture, ms
            last = picture
        take.close()


# ---------------------------------------------------------------- the animation at the top


def moments(folder: Path, list_: list, lang: str):
    """The moments of captions.toml on a drawn tablet, with a headline over it and a line that runs along the foot."""
    ground, glass = _ground(), cv2.merge([_glass()] * 3)
    whole = sum(m["length"] / m["speed"] for m in list_)
    done, last = 0.0, None
    for m in list_:
        take = film.Take(folder, m["scene"])
        begin = take.when(m["caption"]) + m["after"]
        page = _headed(ground, lang, m["about"][lang], m["said"][lang])
        melt = 0
        for screen, ms in film.play(take, GLASS_W, FPS / m["speed"], begin, begin + m["length"], size=0.024):
            picture = page.copy()
            place = picture[GLASS_Y : GLASS_Y + GLASS_H, GLASS_X : GLASS_X + GLASS_W]
            place[:] = np.where(glass > 250, screen[:GLASS_H], place)
            for _ in range(max(1, round(ms / (1000 * m["speed"] / FPS)))):
                now = picture.copy()
                now[HEIGHT - 5 :, : round(WIDTH * min(1, done / whole))] = film.GOLD
                done += 1000 / FPS
                if last is not None and melt < 7:
                    melt += 1
                    now = cv2.addWeighted(now, melt / 8, last, 1 - melt / 8, 0)
                yield now, 1000 / FPS
                shown = now
        last = shown
        take.close()


def _round(c, x, y, w, h, r):
    c.new_path()
    c.arc(x + w - r, y + r, r, -pi / 2, 0)
    c.arc(x + w - r, y + h - r, r, 0, pi / 2)
    c.arc(x + r, y + h - r, r, pi / 2, pi)
    c.arc(x + r, y + r, r, pi, 3 * pi / 2)
    c.close_path()


def _shade(kind, *stops):
    for at, *color in stops:
        kind.add_color_stop_rgba(at, *color)
    return kind


def _ground():
    """The night with the net of a drawing, and the tablet without its picture."""
    surface = cairo.ImageSurface(cairo.FORMAT_RGB24, WIDTH, HEIGHT)
    c = cairo.Context(surface)
    c.set_source(_shade(cairo.LinearGradient(0, 0, WIDTH * 0.35, HEIGHT), (0, 0.075, 0.125, 0.235, 1), (1, 0.03, 0.05, 0.1, 1)))
    c.paint()
    c.set_line_width(1)
    for i in range(0, WIDTH + 1, 40):
        c.move_to(i + 0.5, 0)
        c.line_to(i + 0.5, HEIGHT)
        c.set_source_rgba(0.55, 0.75, 1, 0.075 if i % 200 else 0.13)
        c.stroke()
    for i in range(6, HEIGHT + 1, 40):
        c.move_to(0, i + 0.5)
        c.line_to(WIDTH, i + 0.5)
        c.set_source_rgba(0.55, 0.75, 1, 0.075 if (i - 6) % 200 else 0.13)
        c.stroke()
    glow = cairo.RadialGradient(WIDTH / 2, HEIGHT * 0.55, 100, WIDTH / 2, HEIGHT * 0.55, WIDTH * 0.62)
    c.set_source(_shade(glow, (0, 0.18, 0.36, 0.75, 0.3), (1, 0.02, 0.03, 0.07, 0)))
    c.paint()
    m = 20  # the edge of the tablet around its glass
    x, y, w, h = GLASS_X - m, GLASS_Y - m, GLASS_W + 2 * m, GLASS_H + 2 * m
    for i in range(16):
        _round(c, x - i * 1.4, y + 6 - i * 0.6, w + i * 2.8, h + i * 2.4, 36 + i)
        c.set_source_rgba(0, 0, 0, 0.035)
        c.fill()
    _round(c, x, y, w, h, 34)
    c.set_source(
        _shade(
            cairo.LinearGradient(0, y, 0, y + h), (0, 0.23, 0.26, 0.32, 1), (0.5, 0.12, 0.14, 0.18, 1), (1, 0.17, 0.19, 0.24, 1)
        )
    )
    c.fill()
    _round(c, x + 2.5, y + 2.5, w - 5, h - 5, 32)
    c.set_source_rgb(0.015, 0.02, 0.035)
    c.fill()
    c.arc(WIDTH / 2, y + m / 2, 3, 0, 7)
    c.set_source_rgb(0.13, 0.16, 0.22)
    c.fill()
    return np.frombuffer(surface.get_data(), np.uint8).reshape(HEIGHT, WIDTH, 4)[..., 2::-1].copy()


def _glass():
    """Where the screen is seen: all of it but its round corners."""
    surface = cairo.ImageSurface(cairo.FORMAT_A8, GLASS_W, GLASS_H)
    c = cairo.Context(surface)
    _round(c, 0, 0, GLASS_W, GLASS_H, 14)
    c.set_source_rgba(1, 1, 1, 1)
    c.fill()
    return np.frombuffer(surface.get_data(), np.uint8).reshape(GLASS_H, surface.get_stride())[:, :GLASS_W].copy()


def _headed(ground, lang: str, about: str, said: str):
    im = Image.fromarray(ground)
    d = ImageDraw.Draw(im)
    d.text((WIDTH / 2, 38), about, font=film.font(lang, 29), fill=film.GOLD, anchor="mm")
    d.text((WIDTH / 2, 94), said, font=film.fitting(d, lang, said, 60, WIDTH - 80), fill=film.WHITE, anchor="mm")
    return np.array(im)
