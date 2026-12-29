# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""From a filmed scene to the pictures of a clip: the eye of the camera, the finger, and the words under the screen.

`scenes/Studio.kt` leaves two files of each scene: its frames without loss (NAME.mkv; what did not change is there once), and
NAME.json, the course of the scene: how long each frame stays, where the finger goes, when it presses, what the eye of the
camera looks at, and which caption comes up. Time is in milliseconds, places in pixels of the tablet.
"""

import json
import re
import subprocess
from pathlib import Path

import cairocffi as cairo
import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont

INK, GOLD, WHITE = (11, 18, 32), (245, 166, 35), (255, 255, 255)
LATIN = "/usr/share/fonts/opentype/inter/InterDisplay-SemiBold.otf"
CHINESE = "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc"
THAI = "/usr/share/fonts/truetype/noto/NotoSansThai-Bold.ttf"  # it has no letters but the Thai ones


def _runs(lang: str, text: str, size: int) -> list:
    """The parts of a line, each with a font that has its letters."""
    if lang == "zh":
        return [(text, ImageFont.truetype(CHINESE, size, index=2))]
    parts = [p for p in re.split("([\u0e00-\u0e7f]+)", text) if p]
    return [(p, ImageFont.truetype(THAI if "\u0e00" <= p[0] <= "\u0e7f" else LATIN, size)) for p in parts]


def line(draw, lang: str, at: tuple, text: str, size: int, fill, room: float = 1e9, middle: bool = False):
    """A line of words at its left end or its middle, not above `size` and no wider than `room`."""
    while (long := sum(draw.textlength(p, font=f) for p, f in _runs(lang, text, size))) > room:
        size -= 1
    x, y = at[0] - (long / 2 if middle else 0), at[1]
    runs = _runs(lang, text, size)
    up, down = (runs[0][1] if lang == "zh" else ImageFont.truetype(LATIN, size)).getmetrics()
    for p, f in runs:
        draw.text((x, y + (up - down) / 2), p, font=f, fill=fill, anchor="ls")
        x += draw.textlength(p, font=f)


def smooth(k: float) -> float:
    """Slowly off, slowly on."""
    k = min(1.0, max(0.0, k))
    return k * k * (3 - 2 * k)


class Take:
    """A filmed scene: its frames in order, and what happens when."""

    def __init__(self, folder: Path, name: str):
        course = json.loads((folder / f"{name}.json").read_text(encoding="utf-8"))
        self.name, self.w, self.h = name, course["w"], course["h"]
        self._reader = subprocess.Popen(
            ["ffmpeg", "-loglevel", "error", "-i", folder / f"{name}.mkv", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
            stdout=subprocess.PIPE,
            bufsize=1 << 24,
        )
        self._at = -1
        self.frames = []  # (when, number of the picture)
        self.finger = []  # (when, x, y)
        self.presses = []  # (from, to); to is None: until it is let go
        self.looks = []  # (when, how long it takes, [x, y, w, h] or None for the whole screen)
        self.captions = []  # (when, name)
        now, away = 0, True
        for e in course["log"]:
            what, ms = e["t"], e.get("ms", 0)
            if what == "frame":
                self.frames.append((now, e["i"]))
            elif what == "to":
                if away:
                    self.finger.append((now, e["x"], e["y"]))
                self.finger.append((now + ms, e["x"], e["y"]))
                away = False
            elif what in ("press", "release"):
                if self.presses and self.presses[-1][1] is None:
                    self.presses[-1] = (self.presses[-1][0], now)
                if what == "press":
                    self.presses.append((now, None))
            elif what == "cam":
                self.looks.append((now, ms, e.get("r")))
                ms = 0  # the scene goes on meanwhile
            elif what == "cap":
                self.captions.append((now, e["k"]))
            now += ms
        self.length = now

    def when(self, caption: str) -> int:
        return next(t for t, name in self.captions if name == caption)

    def picture(self, number: int):
        """The picture with this number, and the same half as large. Numbers only grow."""
        while self._at < number:
            data = self._reader.stdout.read(self.w * self.h * 3)
            if len(data) < self.w * self.h * 3:
                raise SystemExit(f"film: {self.name} has no picture {self._at + 1}")
            self._full = np.frombuffer(data, np.uint8).reshape(self.h, self.w, 3)
            self._half, self._at = None, self._at + 1
        if self._half is None:
            self._half = cv2.resize(self._full, (self.w // 2, self.h // 2), interpolation=cv2.INTER_AREA)
        return self._full, self._half

    def close(self):
        self._reader.stdout.close()
        self._reader.kill()
        self._reader.wait()

    # ---- what is to be seen at a time

    def eye(self):
        """A function: the part of the screen that is seen at a time. Each journey starts where the last one has come to."""
        whole, ratio = [0, 0, self.w, self.h], self.w / self.h

        def part(r):
            """The part `r`, widened to the shape of the screen and moved into it."""
            if r is None:
                return whole
            x, y, w, h = r
            if w / h < ratio:
                x, w = x - (h * ratio - w) / 2, h * ratio
            else:
                y, h = y - (w / ratio - h) / 2, w / ratio
            if w > self.w:
                return whole
            return [min(max(0, x), self.w - w), min(max(0, y), self.h - h), w, h]

        journeys, here = [], whole
        for n, (start, long, r) in enumerate(self.looks):
            journeys.append((start, long, here, part(r)))
            until = self.looks[n + 1][0] if n + 1 < len(self.looks) else float("inf")
            here = _between(journeys[-1], until)
        return lambda t: next((_between(j, t) for j in reversed(journeys) if t >= j[0]), whole)

    def hand(self, t: float):
        """(x, y, how well it is seen) of the finger, or None."""
        before = next((p for p in reversed(self.finger) if p[0] <= t), None)
        if before is None:
            return None
        after = next((p for p in self.finger if p[0] > t), None)
        if after is not None:
            k = smooth((t - before[0]) / (after[0] - before[0]))
            return before[1] + (after[1] - before[1]) * k, before[2] + (after[2] - before[2]) * k, 1.0
        # nothing more is touched: it goes away
        return before[1], before[2], 1.0 - max(0, min(1, (t - before[0] - 900) / 250))

    def is_down(self, t: float) -> bool:
        return any(a <= t and (b is None or t < b) for a, b in self.presses)


def _between(journey, t):
    start, long, a, b = journey
    k = smooth((t - start) / long) if long else 1
    return [p + (q - p) * k for p, q in zip(a, b)]


def seen(full, half, part, width: int, height: int):
    """The part `[x, y, w, h]` of a screen as a picture of width x height; the smaller one of its pictures is used where it will do."""
    x, y, w, _ = part
    zoom = w / width
    source, k = (half, 0.5) if zoom >= 1.9 else (full, 1.0)
    a = zoom * k
    m = np.float32([[a, 0, x * k + a / 2 - 0.5], [0, a, y * k + a / 2 - 0.5]])
    return cv2.warpAffine(
        source, m, (width, height), flags=cv2.INTER_LINEAR | cv2.WARP_INVERSE_MAP, borderMode=cv2.BORDER_REPLICATE
    )


def finger(r: float, down: bool):
    """The finger as a disc: white over the screen, gold and smaller when it touches it."""
    n = int(r * 3) | 1
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, n, n)
    c = cairo.Context(surface)
    for i in range(6):
        c.arc(n / 2, n / 2 + r * 0.08, r * (1 + i * 0.06), 0, 7)
        c.set_source_rgba(0, 0, 0, 0.05)
        c.fill()
    c.arc(n / 2, n / 2, r * (0.86 if down else 1), 0, 7)
    c.set_source_rgba(*((0.96, 0.65, 0.14) if down else (1, 1, 1)), 0.62)
    c.fill_preserve()
    c.set_source_rgba(0.04, 0.07, 0.13, 0.8)
    c.set_line_width(r * 0.12)
    c.stroke()
    return np.frombuffer(surface.get_data(), np.uint8).reshape(n, n, 4).copy()


def lay(picture, disc, x: float, y: float, clear: float):
    """Lays the disc over the picture, its middle at x, y."""
    n = disc.shape[0]
    x0, y0 = round(x - n / 2), round(y - n / 2)
    h, w = picture.shape[:2]
    left, top, right, bottom = max(0, x0), max(0, y0), min(w, x0 + n), min(h, y0 + n)
    if left >= right or top >= bottom:
        return
    d = disc[top - y0 : bottom - y0, left - x0 : right - x0].astype(np.float32)
    under = picture[top:bottom, left:right].astype(np.float32)
    picture[top:bottom, left:right] = np.clip(under * (1 - d[..., 3:4] / 255 * clear) + d[..., 2::-1] * clear, 0, 255).astype(
        np.uint8
    )


class Words:
    """The band under the screen: the name of the clip in gold, and what is said now in white."""

    def __init__(self, lang: str, width: int, height: int, title: str, said: dict):
        self.lang, self.w, self.h, self.title, self.said, self._made = lang, width, height, title, said, {}

    def band(self, name):
        if name not in self._made:
            im = Image.new("RGB", (self.w, self.h), INK)
            d = ImageDraw.Draw(im)
            pad = round(self.w * 0.034)
            d.rectangle([0, 0, self.w, max(3, round(self.w * 0.0045))], fill=GOLD)
            line(d, self.lang, (pad, self.h * 0.31), self.title, 25, GOLD)
            if name:
                line(d, self.lang, (pad, self.h * 0.685), self.said[name], 35, WHITE, self.w - 2 * pad)
            self._made[name] = np.array(im)
        return self._made[name]

    def at(self, captions: list, t: float):
        """The band at a time; one caption melts into the next."""
        n = max((i for i, c in enumerate(captions) if c[0] <= t + 1), default=-1)
        if n < 0:
            return self.band(None)
        k = min(1, (t - captions[n][0]) / 220)
        now = self.band(captions[n][1])
        return cv2.addWeighted(now, k, self.band(captions[n - 1][1]), 1 - k, 0) if n > 0 and k < 1 else now


def play(
    take: Take,
    width: int,
    fps: float,
    begin: float = 0,
    end: float | None = None,
    words: Words | None = None,
    size: float = 0.021,
):
    """Yields (picture, milliseconds) of a take, `width` pixels wide. `size`: half of the finger, of the width."""
    height = round(width * take.h / take.w / 2) * 2
    up, down = finger(size * width, False), finger(size * width, True)
    eye, end, step = take.eye(), take.length if end is None else end, 1000 / fps
    n = frame = stays = 0
    last = picture = None
    while begin + n * step < end:
        t = begin + n * step
        while frame + 1 < len(take.frames) and take.frames[frame + 1][0] <= t:
            frame += 1
        number, part, hand, pressed = take.frames[frame][1], eye(t), take.hand(t), take.is_down(t)
        band = words.at(take.captions, t) if words else None
        state = (
            number,
            [round(v, 1) for v in part],
            hand and hand[2] > 0 and ([round(v, 2) for v in hand], pressed),
            None if band is None else band.tobytes(),
        )
        if state != last:
            if picture is not None:
                yield picture, stays
            picture = seen(*take.picture(number), part, width, height).copy()
            if hand and hand[2] > 0:
                k = width / part[2]
                lay(picture, down if pressed else up, (hand[0] - part[0]) * k, (hand[1] - part[1]) * k, hand[2])
            if band is not None:
                picture = np.vstack([picture, band])
            last, stays = state, 0
        stays += step
        n += 1
    if picture is not None:
        yield picture, stays


def write(path: Path, pictures, fps: int):
    """The pictures as an MP4 film, nearly without loss: the AVIF is made from it, and it can be sent where no AVIF is shown."""
    coder, part = None, path.with_suffix(".part.mp4")
    for picture, ms in pictures:
        if coder is None:
            h, w = picture.shape[:2]
            coder = subprocess.Popen(
                [
                    "ffmpeg",
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgb24",
                    "-s",
                    f"{w}x{h}",
                    "-r",
                    str(fps),
                    "-i",
                    "-",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "veryfast",
                    "-crf",
                    "8",
                    "-pix_fmt",
                    "yuv420p",
                    "-movflags",
                    "+faststart",
                    part,
                ],
                stdin=subprocess.PIPE,
            )
        data = picture.tobytes()
        for _ in range(max(1, round(ms * fps / 1000))):
            coder.stdin.write(data)
    coder.stdin.close()
    if coder.wait():
        raise SystemExit(f"film: {path.name} could not be written")
    part.replace(path)


def shrink(film: Path, to: Path) -> int:
    """The film as an animated AVIF of 15 pictures a second, which GitHub plays in a README. Its size in bytes."""
    part = to.with_suffix(".part.avif")
    subprocess.run(
        [
            "ffmpeg",
            "-y",
            "-loglevel",
            "error",
            "-i",
            film,
            "-r",
            "15",
            "-c:v",
            "libsvtav1",
            "-preset",
            "4",
            "-crf",
            "50",
            "-svtav1-params",
            "tune=0:enable-overlays=1:scm=1",
            "-pix_fmt",
            "yuv420p10le",
            "-g",
            "300",
            "-f",
            "avif",
            part,
        ],
        check=True,
        stderr=subprocess.DEVNULL,
    )
    part.replace(to)
    return to.stat().st_size
