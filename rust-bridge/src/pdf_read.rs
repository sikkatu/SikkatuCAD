// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A page of a PDF as a drawing: lines, arcs, fills and texts that can be measured, snapped to and edited, and not a
//! picture. The page is read by hayro-interpret; what it draws becomes objects of a drawing here.
//!
//! * A path of straight pieces is a line or a polyline, the curves of a PDF that are arcs of circles are arcs again.
//! * Letters that stand in the file as letters are texts; letters that were printed as curves stay curves.
//! * A white fill is a mask (WIPEOUT): it hides what lies under it, as on the page.
//! * The layers are those of the file (a program for drawings writes them); without them the lines go by the width and
//!   the colour of the pen, because that is what tells walls from dimensions on paper.
//! * The scale is read from the words on the page ("1:100", the one nearest to the stamp) or given.

use std::collections::{BTreeMap, HashMap};

use acadrust::entities::{Arc, BoundaryEdge, BoundaryPath, Circle, EntityType, Hatch, Line, LwPolyline, LwVertex, PolylineEdge, Text, Wipeout};
use acadrust::tables::{Layer, LineType, LineTypeElement};
use acadrust::types::{Color, LineWeight, Vector2, Vector3};
use acadrust::CadDocument;
use hayro_interpret::font::{Glyph, GlyphRun};
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::object::Dict;
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::hayro_syntax::Pdf;
use hayro_interpret::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape};
use hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, Paint, SoftMask, StrokeProps,
};
use serde_json::{json, Value};

use crate::ifc_doc::ApiErr;
use crate::refusal::Refusal;

/// Millimetres in a point.
const MM: f64 = 25.4 / 72.0;
/// How far a flattened curve may be from the true one, millimetres of paper.
const FINE: f64 = 0.02;
/// What the numbers of a file are off because they are written short, millimetres of paper.
const ROUNDED: f64 = 0.002;
/// The most pieces that are taken from one page.
const MOST: usize = 2_000_000;

type P = [f64; 2];

/// A piece of a path; the paper counts in millimetres from its lower left corner.
#[derive(Clone, Debug)]
enum Piece {
    To(P),
    /// centre, the angle it goes through (radians, against the clock positive), the end
    Bow(P, f64, P),
}

#[derive(Clone, Debug)]
struct Run {
    from: P,
    pieces: Vec<Piece>,
    closed: bool,
}

#[derive(Clone, Debug)]
enum What {
    Stroke { runs: Vec<Run>, width: f64, dash: Vec<f64> },
    Fill(Vec<Run>),
    Words(Words),
}

#[derive(Clone, Debug)]
struct Item {
    what: What,
    rgb: [u8; 3],
    layer: Option<usize>,
}

/// One row of letters.
#[derive(Clone, Debug)]
struct Words {
    s: String,
    at: P,
    /// The direction of the row, of length one.
    along: P,
    /// The size of the font and the height of its capitals.
    em: f64,
    cap: f64,
    /// Where the row ends, along it from `at`.
    long: f64,
}

/// What a page has, before it becomes a drawing.
pub(crate) struct Sheet {
    /// Width and height, millimetres.
    pub size: P,
    items: Vec<Item>,
    layers: Vec<String>,
    pub pictures: usize,
    /// Fills with a pattern or a gradient: only their outline is taken.
    pub patterns: usize,
    whole: bool,
}

struct Taker {
    out: Sheet,
    to_mm: Affine,
    clips: Vec<Rect>,
    /// The layers of the marked content that is open; `None`: marked for something else.
    marks: Vec<Option<usize>>,
    pieces: usize,
}

impl Taker {
    fn layer(&self) -> Option<usize> {
        self.marks.iter().rev().find_map(|m| *m)
    }

    fn add(&mut self, what: What, rgb: [u8; 3]) {
        self.pieces += match &what {
            What::Stroke { runs, .. } | What::Fill(runs) => runs.iter().map(|r| r.pieces.len()).sum(),
            What::Words(_) => 1,
        };
        if self.pieces > MOST {
            self.out.whole = false;
            return;
        }
        let layer = self.layer();
        self.out.items.push(Item { what, rgb, layer });
    }

    fn clip(&self) -> Rect {
        *self.clips.last().expect("the page itself")
    }

    fn stroke(&mut self, path: &BezPath, to: Affine, s: &StrokeProps, rgb: [u8; 3]) {
        let k = to.determinant().abs().sqrt();
        let runs: Vec<Run> = runs_of(path, to).into_iter().flat_map(|r| kept(r, self.clip())).collect();
        if runs.is_empty() {
            return;
        }
        let dash: Vec<f64> = s.dash_array.iter().map(|d| f64::from(*d) * k).collect();
        let dash = if dash.iter().sum::<f64>() > 0.0 { dash } else { Vec::new() };
        self.add(What::Stroke { runs, width: f64::from(s.line_width) * k, dash }, rgb);
    }

    fn fill(&mut self, path: &BezPath, to: Affine, rgb: [u8; 3]) {
        let clip = self.clip();
        let runs: Vec<Run> = runs_of(path, to).into_iter().filter(|r| r.pieces.len() > 1 && bounds(r).overlaps(clip)).collect();
        if !runs.is_empty() {
            self.add(What::Fill(runs), rgb);
        }
    }

    /// The solid colour of a paint. A pattern has none: then `None`.
    fn rgb(paint: &Paint<'_>) -> Option<([u8; 3], u8)> {
        match paint {
            Paint::Color(c) => {
                let [r, g, b, a] = c.to_rgba().to_rgba8();
                Some(([r, g, b], a))
            }
            Paint::Pattern(_) => None,
        }
    }
}

impl<'a> Device<'a> for Taker {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        let to = self.to_mm * props.transform;
        let paint = Self::rgb(&props.paint);
        if matches!(paint, Some((_, 0))) {
            return;
        }
        let rgb = paint.map(|p| p.0);
        match mode {
            DrawMode::Fill(_) | DrawMode::FillAndStroke(..) => match rgb {
                Some(rgb) => self.fill(path, to, rgb),
                None => {
                    self.out.patterns += 1;
                    self.stroke(path, to, &StrokeProps { line_width: 0.0, ..StrokeProps::default() }, [128; 3]);
                }
            },
            _ => {}
        }
        if let DrawMode::Stroke(s) | DrawMode::FillAndStroke(_, s) = mode {
            self.stroke(path, to, s, rgb.unwrap_or([0; 3]));
        }
    }

    fn push_clip_path(&mut self, clip: &ClipPath) {
        // the frame of the path: a drawing is cut by rectangles, the windows of its sheets
        let b = (self.to_mm * clip.path.clone()).bounding_box();
        let now = self.clip().intersect(b);
        self.clips.push(now);
    }

    fn pop_clip(&mut self) {
        if self.clips.len() > 1 {
            self.clips.pop();
        }
    }

    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        if matches!(mode, DrawMode::Invisible) {
            return;
        }
        let Some((rgb, a)) = Self::rgb(&props.paint) else { return };
        if a == 0 {
            return;
        }
        let to = self.to_mm * props.transform;
        for g in run.glyphs() {
            let t = to * g.transform();
            let o = t * Point::ZERO;
            if !self.clip().inflate(1.0, 1.0).contains(o) {
                continue;
            }
            let (word, wide, outline) = match &**g {
                Glyph::Outline(g) => (g.as_unicode(), g.advance_width(), Some(g.outline())),
                Glyph::Type3(g) => (g.as_unicode(), g.advance_width(), None),
            };
            let word = match word {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => String::new(),
            };
            let word: String = word.chars().filter(|c| !c.is_control() && *c != '\u{FFFD}').collect();
            // a private sign of a font says nothing to others
            let known = !word.is_empty() && !word.chars().any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c));
            if !known {
                if let Some(p) = &outline {
                    self.fill(p, t, rgb);
                }
                continue;
            }
            self.letter(&word, t, f64::from(wide.unwrap_or(500.0)), outline.as_ref(), rgb);
        }
    }

    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {
        self.out.pictures += 1;
    }

    fn begin_marked_content(&mut self, tag: &[u8], properties: Option<&Dict<'_>>) {
        let name = (tag == b"OC").then_some(properties).flatten().and_then(name_of);
        let n = name.map(|name| {
            self.out.layers.iter().position(|l| *l == name).unwrap_or_else(|| {
                self.out.layers.push(name);
                self.out.layers.len() - 1
            })
        });
        self.marks.push(n);
    }

    fn end_marked_content(&mut self) {
        self.marks.pop();
    }
}

/// The name of a layer, which a PDF keeps as UTF-16 or in its own table of letters.
fn name_of(d: &Dict<'_>) -> Option<String> {
    use hayro_interpret::hayro_syntax::object::String as Bytes;
    let s = d.get::<Bytes<'_>>(b"Name" as &[u8])?;
    let b: &[u8] = &s;
    let out = match b {
        [0xFE, 0xFF, rest @ ..] => {
            let wide: Vec<u16> = rest.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&wide)
        }
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        b => std::str::from_utf8(b).map_or_else(|_| b.iter().map(|c| char::from(*c)).collect(), str::to_string),
    };
    Some(out).filter(|s| !s.trim().is_empty())
}

impl Taker {
    /// One letter: it goes on with the row before it when it stands where that one ends.
    fn letter(&mut self, word: &str, t: Affine, wide: f64, outline: Option<&BezPath>, rgb: [u8; 3]) {
        let o = t * Point::ZERO;
        let x = t * Point::new(1000.0, 0.0) - o;
        let y = t * Point::new(0.0, 1000.0) - o;
        let (kx, em) = (x.hypot(), y.hypot());
        if !(em > 0.01 && kx > 0.0 && em.is_finite()) {
            return;
        }
        let along = [x.x / kx, x.y / kx];
        let step = wide / 1000.0 * kx;
        let capital = word.chars().next().is_some_and(|c| c.is_uppercase() || c.is_ascii_digit());
        let cap = outline.filter(|_| capital).map(|p| p.bounding_box().y1 / 1000.0 * em).filter(|h| (0.4..1.0).contains(&(h / em)));
        let layer = self.layer();
        if let Some(Item { what: What::Words(w), rgb: c, layer: l }) = self.out.items.last_mut() {
            let d = [o.x - w.at[0], o.y - w.at[1]];
            let (on, off) = (d[0] * w.along[0] + d[1] * w.along[1], d[1] * w.along[0] - d[0] * w.along[1]);
            let gap = on - w.long;
            let same = *c == rgb && *l == layer && (w.em - em).abs() < 0.02 * em && (w.along[0] - along[0]).hypot(w.along[1] - along[1]) < 0.02;
            // a wide gap is the next column of a table and not a space
            if same && off.abs() < 0.1 * em && gap > -0.35 * em && gap < 1.2 * em {
                let blank = word.trim().is_empty() || w.s.ends_with(char::is_whitespace);
                if gap > 0.22 * em && !blank {
                    w.s.push(' ');
                }
                w.s.push_str(word);
                w.long = on + step;
                if let Some(cap) = cap {
                    w.cap = w.cap.max(cap);
                }
                return;
            }
        }
        if word.trim().is_empty() {
            return;
        }
        self.add(What::Words(Words { s: word.into(), at: [o.x, o.y], along, em, cap: cap.unwrap_or(0.0), long: step }), rgb);
    }
}

// --------------------------------------------------------------------------------------------------------------- paths

fn bounds(r: &Run) -> Rect {
    let mut b = Rect::new(r.from[0], r.from[1], r.from[0], r.from[1]);
    let mut at = r.from;
    for p in &r.pieces {
        match p {
            Piece::To(q) => {
                b = b.union_pt(Point::new(q[0], q[1]));
                at = *q;
            }
            Piece::Bow(c, _, q) => {
                let radius = (at[0] - c[0]).hypot(at[1] - c[1]);
                b = b.union(Rect::new(c[0] - radius, c[1] - radius, c[0] + radius, c[1] + radius));
                at = *q;
            }
        }
    }
    b
}

/// The pieces of a run that lie inside of the frame. Only lines are cut, an arc is there or not.
fn kept(r: Run, clip: Rect) -> Vec<Run> {
    let b = bounds(&r);
    let clip = clip.inflate(1e-6, 1e-6);
    if clip.x0 <= b.x0 && clip.y0 <= b.y0 && clip.x1 >= b.x1 && clip.y1 >= b.y1 {
        return vec![r];
    }
    if !b.overlaps(clip) {
        return Vec::new();
    }
    let mut out: Vec<Run> = Vec::new();
    let mut at = r.from;
    let last = r.closed.then_some(Piece::To(r.from));
    let mut open = false;
    for p in r.pieces.iter().cloned().chain(last) {
        let (from, piece, whole) = match p {
            Piece::To(q) => {
                let Some((a, z)) = cut(at, q, clip) else {
                    open = false;
                    at = q;
                    continue;
                };
                at = q;
                (a, Piece::To(z), z == q)
            }
            Piece::Bow(c, turn, q) => {
                let there = clip.contains(Point::new(q[0], q[1])) || clip.contains(Point::new(at[0], at[1]));
                let from = at;
                at = q;
                if !there {
                    open = false;
                    continue;
                }
                (from, Piece::Bow(c, turn, q), true)
            }
        };
        match out.last_mut() {
            Some(run) if open => run.pieces.push(piece),
            _ => out.push(Run { from, pieces: vec![piece], closed: false }),
        }
        open = whole;
    }
    out
}

/// The part of a straight piece inside of a frame.
fn cut(a: P, b: P, r: Rect) -> Option<(P, P)> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (k, lo, hi) in [(0, r.x0, r.x1), (1, r.y0, r.y1)] {
        if d[k] == 0.0 {
            if a[k] < lo || a[k] > hi {
                return None;
            }
            continue;
        }
        let (u, v) = ((lo - a[k]) / d[k], (hi - a[k]) / d[k]);
        t0 = t0.max(u.min(v));
        t1 = t1.min(u.max(v));
    }
    if t0 > t1 {
        return None;
    }
    let at = |t: f64| if t == 0.0 { a } else if t == 1.0 { b } else { [a[0] + d[0] * t, a[1] + d[1] * t] };
    Some((at(t0), at(t1)))
}

fn runs_of(path: &BezPath, to: Affine) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    let mut at: P = [0.0; 2];
    let mut start: P = [0.0; 2];
    let pt = |p: Point| {
        let q = to * p;
        [q.x, q.y]
    };
    let mut open = false;
    let piece = |out: &mut Vec<Run>, open: &mut bool, from: P, p: Piece| {
        if !*open {
            out.push(Run { from, pieces: Vec::new(), closed: false });
            *open = true;
        }
        let run = out.last_mut().expect("just made");
        // arcs of one circle go on into each other
        if let (Some(Piece::Bow(c0, a0, _)), Piece::Bow(c1, a1, end)) = (run.pieces.last().cloned(), &p) {
            let r = (from[0] - c0[0]).hypot(from[1] - c0[1]);
            if (c0[0] - c1[0]).hypot(c0[1] - c1[1]) < 0.003 * r + 2.0 * ROUNDED && a0 * a1 > 0.0 && (a0 + a1).abs() < std::f64::consts::TAU + 1e-6 {
                *run.pieces.last_mut().expect("there") = Piece::Bow(c0, a0 + a1, *end);
                return;
            }
        }
        run.pieces.push(p);
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                at = pt(p);
                start = at;
                open = false;
            }
            PathEl::LineTo(p) => {
                let q = pt(p);
                if q != at {
                    piece(&mut out, &mut open, at, Piece::To(q));
                }
                at = q;
            }
            PathEl::QuadTo(c, p) => {
                let (c, q) = (pt(c), pt(p));
                let mix = |a: P| [a[0] + (c[0] - a[0]) * 2.0 / 3.0, a[1] + (c[1] - a[1]) * 2.0 / 3.0];
                curve(at, mix(at), mix(q), q, &mut |from, p| piece(&mut out, &mut open, from, p));
                at = q;
            }
            PathEl::CurveTo(a, b, p) => {
                let (a, b, q) = (pt(a), pt(b), pt(p));
                curve(at, a, b, q, &mut |from, p| piece(&mut out, &mut open, from, p));
                at = q;
            }
            PathEl::ClosePath => {
                if open {
                    out.last_mut().expect("open").closed = true;
                }
                at = start;
                open = false;
            }
        }
    }
    for r in &mut out {
        // a path that comes back to its start by itself
        let end = match r.pieces.last() {
            Some(Piece::To(q) | Piece::Bow(_, _, q)) => *q,
            None => continue,
        };
        let same = (end[0] - r.from[0]).hypot(end[1] - r.from[1]) < 1e-4;
        if same && r.pieces.len() > 2 {
            r.closed = true;
            if matches!(r.pieces.last(), Some(Piece::To(_))) {
                r.pieces.pop();
            }
        }
    }
    out.retain(|r| !r.pieces.is_empty());
    out
}

/// A curve of the page as an arc when it is one, else as straight pieces.
fn curve(a: P, b: P, c: P, d: P, put: &mut dyn FnMut(P, Piece)) {
    let at = |t: f64| -> P {
        let u = 1.0 - t;
        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        [0, 1].map(|k| w[0] * a[k] + w[1] * b[k] + w[2] * c[k] + w[3] * d[k])
    };
    if let Some((o, turn)) = arc_of(a, b, c, d, &at) {
        put(a, Piece::Bow(o, turn, d));
        return;
    }
    let bend = |p: P, q: P, r: P| (p[0] - 2.0 * q[0] + r[0]).hypot(p[1] - 2.0 * q[1] + r[1]);
    let n = ((bend(a, b, c).max(bend(b, c, d)) * 0.75 / FINE).sqrt().ceil() as usize).clamp(1, 64);
    let mut from = a;
    for i in 1..=n {
        let q = if i == n { d } else { at(i as f64 / n as f64) };
        if q != from {
            put(from, Piece::To(q));
        }
        from = q;
    }
}

/// The centre and the turn of the circle that a curve is an arc of.
fn arc_of(a: P, b: P, c: P, d: P, at: &dyn Fn(f64) -> P) -> Option<(P, f64)> {
    let t0 = [b[0] - a[0], b[1] - a[1]];
    let t1 = [d[0] - c[0], d[1] - c[1]];
    let cross = t0[0] * t1[1] - t0[1] * t1[0];
    let (l0, l1) = (t0[0].hypot(t0[1]), t1[0].hypot(t1[1]));
    if !(l0 > 0.0 && l1 > 0.0) || cross.abs() < 1e-6 * l0 * l1 {
        return None;
    }
    // where the lines across the ends meet
    let (n0, n1) = ([-t0[1], t0[0]], [-t1[1], t1[0]]);
    let s = [d[0] - a[0], d[1] - a[1]];
    let k = (s[0] * n1[1] - s[1] * n1[0]) / (n0[0] * n1[1] - n0[1] * n1[0]);
    let o = [a[0] + n0[0] * k, a[1] + n0[1] * k];
    let far = |p: P| (p[0] - o[0]).hypot(p[1] - o[1]);
    let r = far(a);
    if !(r.is_finite() && r < 1.0e6 && r > 0.0) {
        return None;
    }
    let round = [0.25, 0.5, 0.75, 1.0].iter().all(|t| (far(at(*t)) - r).abs() < 0.0008 * r + ROUNDED);
    let angle = |p: P| (p[1] - o[1]).atan2(p[0] - o[0]);
    let turn = (angle(d) - angle(a)).rem_euclid(std::f64::consts::TAU);
    let turn = if cross > 0.0 { turn } else { turn - std::f64::consts::TAU };
    // a curve of a PDF is never more than half a circle
    (round && turn.abs() < std::f64::consts::PI + 0.1).then_some((o, turn))
}

// ---------------------------------------------------------------------------------------------------------------- pages

fn open(bytes: Vec<u8>) -> Result<Pdf, ApiErr> {
    use hayro_interpret::hayro_syntax::LoadPdfError;
    Pdf::new(bytes).map_err(|e| match e {
        LoadPdfError::Decryption(_) => Refusal::bad("pdf_locked", "the PDF is locked with a password").into(),
        LoadPdfError::Invalid => Refusal::bad("not_a_pdf", "the file is not a PDF that can be read").into(),
    })
}

fn take(page: &Page<'_>, pdf: &Pdf) -> Sheet {
    let (w, h) = page.render_dimensions();
    let size = [f64::from(w) * MM, f64::from(h) * MM];
    let cache = InterpreterCache::new();
    let first = Affine::new(page.initial_transform(false).as_coeffs());
    let mut cx = Context::new(first, Rect::new(0.0, 0.0, f64::from(w), f64::from(h)), &cache, pdf.xref(), InterpreterSettings::default());
    let mut taker = Taker {
        out: Sheet { size, items: Vec::new(), layers: Vec::new(), pictures: 0, patterns: 0, whole: true },
        to_mm: Affine::scale(MM),
        clips: vec![Rect::new(0.0, 0.0, size[0], size[1])],
        marks: Vec::new(),
        pieces: 0,
    };
    interpret_page(page, &mut cx, &mut taker);
    let mut out = taker.out;
    for i in &mut out.items {
        if let What::Words(w) = &mut i.what {
            let blank = w.s.len() - w.s.trim_end().len();
            w.s.truncate(w.s.len() - blank);
            if w.cap <= 0.0 {
                w.cap = 0.7 * w.em;
            }
        }
    }
    out
}

/// A page of the file; `n` counts from one. Also how many there are.
fn page(bytes: Vec<u8>, n: usize) -> Result<(Sheet, usize), ApiErr> {
    let pdf = open(bytes)?;
    let count = pdf.pages().len();
    let Some(p) = n.checked_sub(1).and_then(|i| pdf.pages().get(i)) else {
        return Err(Refusal::bad("no_such_page", format!("the PDF has {count} pages, there is no page {n}")).param("page").into());
    };
    let sheet = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| take(p, &pdf)));
    let sheet = sheet.map_err(|_| ApiErr::from(Refusal::bad("not_a_pdf", "the file is not a PDF that can be read")))?;
    if !sheet.whole {
        return Err(Refusal::bad("pdf_page_too_large", format!("the page has more than {MOST} pieces of lines")).param("page").into());
    }
    Ok((sheet, count))
}

impl Sheet {
    /// The scales that are written on the page, the one nearest to the stamp (the lower right corner) first.
    pub fn scales(&self) -> Vec<(f64, String)> {
        let mut found: Vec<(f64, f64, String)> = Vec::new();
        for i in &self.items {
            let What::Words(w) = &i.what else { continue };
            let Some(scale) = scale_in(&w.s) else { continue };
            let far = (self.size[0] - w.at[0]).hypot(w.at[1]);
            match found.iter_mut().find(|f| f.0 == scale) {
                Some(f) => f.1 = f.1.min(far),
                None => found.push((scale, far, w.s.trim().to_string())),
            }
        }
        found.sort_by(|a, b| a.1.total_cmp(&b.1));
        found.into_iter().map(|(s, _, w)| (s, w)).collect()
    }

    fn count(&self) -> (usize, usize, usize) {
        let mut n = (0, 0, 0);
        for i in &self.items {
            match &i.what {
                What::Stroke { runs, .. } => n.0 += runs.len(),
                What::Fill(_) => n.1 += 1,
                What::Words(_) => n.2 += 1,
            }
        }
        n
    }

    pub fn told(&self) -> Value {
        let (lines, fills, texts) = self.count();
        json!({
            "size_mm": self.size.map(|x| (x * 10.0).round() / 10.0), "lines": lines, "fills": fills, "texts": texts,
            "pictures": self.pictures, "patterns": self.patterns,
            "scales": self.scales().iter().map(|(s, w)| json!({"scale": s, "said": w})).collect::<Vec<_>>(),
        })
    }
}

/// The scale that a text tells of: "1:100", "M 1 : 50", "Scale 1/200". A time or a ratio of another kind is none.
fn scale_in(s: &str) -> Option<f64> {
    let b: Vec<char> = s.chars().collect();
    for i in 0..b.len() {
        if b[i] != '1' || (i > 0 && (b[i - 1].is_ascii_digit() || matches!(b[i - 1], ':' | '.' | ',' | '/' | '-'))) {
            continue;
        }
        let mut j = i + 1;
        while b.get(j) == Some(&' ') {
            j += 1;
        }
        let slash = b.get(j) == Some(&'/');
        if !(slash || matches!(b.get(j), Some(':' | '\u{2236}' | '\u{FF1A}'))) {
            continue;
        }
        j += 1;
        while b.get(j) == Some(&' ') {
            j += 1;
        }
        let digits: String = b[j..].iter().take_while(|c| c.is_ascii_digit()).collect();
        let after = b.get(j + digits.len());
        if after.is_some_and(|c| c.is_alphabetic() || matches!(c, ':' | '/' | '.' | ',') && b.get(j + digits.len() + 1).is_some_and(char::is_ascii_digit)) {
            continue;
        }
        let n: f64 = digits.parse().ok()?;
        // the scales of drawings; a slope of a ramp is written as 1:12
        let usual = [1.0, 2.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 60.0, 75.0, 100.0, 125.0, 150.0, 200.0, 250.0, 300.0, 400.0, 500.0, 750.0];
        let known = usual.contains(&n) || (n >= 1000.0 && n % 250.0 == 0.0);
        let words = s.to_lowercase();
        let named = ["scale", "масштаб", "escala", "比例", "m 1", "м 1", "m1", "м1"].iter().any(|k| words.contains(k));
        // 1/2 is as often half of something
        if known && (named || (!slash && b.len() < 24)) {
            return Some(n);
        }
    }
    None
}

// ------------------------------------------------------------------------------------------------------------ a drawing

/// Letters that a name of a layer cannot have.
fn layer_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || "<>/\\\":;?*|=,`".contains(c) { '_' } else { c }).collect();
    let s = s.trim();
    if s.is_empty() { "PDF".into() } else { s.chars().take(200).collect() }
}

fn color(rgb: [u8; 3]) -> Color {
    // black ink is the colour that is black on paper and white on a dark screen
    if rgb.iter().all(|c| *c < 40) { Color::Index(7) } else { Color::Rgb { r: rgb[0], g: rgb[1], b: rgb[2] } }
}

struct Maker {
    doc: CadDocument,
    /// Millimetres of the building to one of the paper.
    k: f64,
    own_layers: bool,
    dashes: HashMap<String, String>,
}

impl Maker {
    fn at(&self, p: P) -> Vector3 {
        Vector3::new(p[0] * self.k, p[1] * self.k, 0.0)
    }

    fn layer(&mut self, name: &str) -> String {
        if !self.doc.layers.contains(name) {
            let _ = self.doc.layers.add(Layer::new(name));
        }
        name.to_string()
    }

    fn put(&mut self, mut e: EntityType, layer: &str, rgb: [u8; 3], weight: LineWeight, dash: &str) {
        let c = e.common_mut();
        c.layer = layer.to_string();
        c.color = color(rgb);
        c.line_weight = weight;
        if !dash.is_empty() {
            c.linetype = dash.to_string();
        }
        let _ = self.doc.add_entity(e);
    }

    /// The linetype of a pattern of dashes, made once.
    fn dash(&mut self, dash: &[f64]) -> String {
        if dash.is_empty() {
            return String::new();
        }
        // a pattern of an odd number of parts goes through twice, now dashes and now gaps
        let twice: Vec<f64> = if dash.len() % 2 == 1 { dash.iter().chain(dash).copied().collect() } else { dash.to_vec() };
        let key = twice.iter().map(|d| format!("{d:.2}")).collect::<Vec<_>>().join(" ");
        if let Some(n) = self.dashes.get(&key) {
            return n.clone();
        }
        let name = format!("PDF_DASH_{}", self.dashes.len() + 1);
        let mut lt = LineType::new(name.clone());
        lt.description = key.clone();
        for (i, d) in twice.iter().enumerate() {
            let d = d * self.k;
            lt.elements.push(if i % 2 == 1 { LineTypeElement::space(d) } else if d > 0.0 { LineTypeElement::dash(d) } else { LineTypeElement::dot() });
        }
        lt.pattern_length = twice.iter().sum::<f64>() * self.k;
        let _ = self.doc.line_types.add(lt);
        self.dashes.insert(key, name.clone());
        name
    }

    fn run(&self, r: &Run) -> EntityType {
        if let [Piece::To(q)] = r.pieces.as_slice() {
            return EntityType::Line(Line::from_points(self.at(r.from), self.at(*q)));
        }
        if let [Piece::Bow(c, turn, _)] = r.pieces.as_slice() {
            let radius = (r.from[0] - c[0]).hypot(r.from[1] - c[1]) * self.k;
            if turn.abs() > std::f64::consts::TAU - 1e-3 {
                return EntityType::Circle(Circle::from_center_radius(self.at(*c), radius));
            }
            let a = (r.from[1] - c[1]).atan2(r.from[0] - c[0]);
            let (a, z) = if *turn > 0.0 { (a, a + turn) } else { (a + turn, a) };
            let tau = std::f64::consts::TAU;
            return EntityType::Arc(Arc::from_center_radius_angles(self.at(*c), radius, a.rem_euclid(tau), z.rem_euclid(tau)));
        }
        let mut pl = LwPolyline::new();
        let mut vertex = |p: P, bulge: f64| {
            let mut v = LwVertex::new(Vector2::new(p[0] * self.k, p[1] * self.k));
            v.bulge = bulge;
            pl.vertices.push(v);
        };
        let mut at = r.from;
        for p in &r.pieces {
            match p {
                Piece::To(q) => {
                    vertex(at, 0.0);
                    at = *q;
                }
                Piece::Bow(c, turn, q) if turn.abs() > std::f64::consts::PI * 1.5 => {
                    // a bulge of a whole circle has no end: two halves
                    let (s, co) = (turn / 2.0).sin_cos();
                    let d = [at[0] - c[0], at[1] - c[1]];
                    let mid = [c[0] + d[0] * co - d[1] * s, c[1] + d[0] * s + d[1] * co];
                    let b = (turn / 8.0).tan();
                    vertex(at, b);
                    vertex(mid, b);
                    at = *q;
                }
                Piece::Bow(_, turn, q) => {
                    vertex(at, (turn / 4.0).tan());
                    at = *q;
                }
            }
        }
        if (at[0] - r.from[0]).hypot(at[1] - r.from[1]) > 1e-6 || !r.closed {
            vertex(at, 0.0);
        }
        pl.is_closed = r.closed;
        EntityType::LwPolyline(pl)
    }

    /// The corners of a run, its arcs as straight pieces.
    fn corners(&self, r: &Run) -> Vec<Vector2> {
        let mut out = vec![Vector2::new(r.from[0] * self.k, r.from[1] * self.k)];
        let mut at = r.from;
        for p in &r.pieces {
            let q = match p {
                Piece::To(q) => *q,
                Piece::Bow(c, turn, q) => {
                    let d = [at[0] - c[0], at[1] - c[1]];
                    let radius = d[0].hypot(d[1]);
                    let step = 2.0 * (1.0 - (FINE / radius.max(FINE)).min(1.0)).acos();
                    let n = ((turn.abs() / step.max(0.05)).ceil() as usize).max(2);
                    for i in 1..n {
                        let (s, co) = (turn * i as f64 / n as f64).sin_cos();
                        out.push(Vector2::new((c[0] + d[0] * co - d[1] * s) * self.k, (c[1] + d[0] * s + d[1] * co) * self.k));
                    }
                    *q
                }
            };
            out.push(Vector2::new(q[0] * self.k, q[1] * self.k));
            at = q;
        }
        if out.len() > 1 && (out[0].x - out[out.len() - 1].x).hypot(out[0].y - out[out.len() - 1].y) < 1e-6 * self.k {
            out.pop();
        }
        out
    }
}

/// The widths that a line of a drawing can have, in hundredths of a millimetre.
fn weight(mm: f64) -> LineWeight {
    const OF: [i16; 24] = [0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211];
    let w = mm * 100.0;
    LineWeight::Value(*OF.iter().min_by(|a, b| (f64::from(**a) - w).abs().total_cmp(&(f64::from(**b) - w).abs())).expect("some"))
}

impl Sheet {
    /// The page as a drawing in millimetres of the building; `scale`: how many times smaller the paper is.
    pub fn drawing(&self, scale: f64) -> CadDocument {
        let mut doc = CadDocument::new();
        doc.header.insertion_units = 4;
        doc.header.linetype_scale = 1.0;
        let own_layers = self.items.iter().any(|i| i.layer.is_some());
        let mut m = Maker { doc, k: scale, own_layers, dashes: HashMap::new() };
        m.doc.set_wipeout_frame(0);
        let whole = self.size[0] * self.size[1];
        let mut masks = 0;
        for i in &self.items {
            let own = i.layer.map(|l| layer_name(&self.layers[l]));
            let ink = if i.rgb.iter().all(|c| *c < 40) { String::new() } else { format!(" #{:02X}{:02X}{:02X}", i.rgb[0], i.rgb[1], i.rgb[2]) };
            match &i.what {
                What::Stroke { runs, width, dash } => {
                    let name = own.unwrap_or_else(|| if m.own_layers { "0".into() } else { format!("PDF {width:.2} mm{ink}") });
                    let layer = m.layer(&name);
                    let lt = m.dash(dash);
                    for r in runs {
                        let e = m.run(r);
                        m.put(e, &layer, i.rgb, weight(*width), &lt);
                    }
                }
                What::Fill(runs) => {
                    let white = i.rgb.iter().all(|c| *c > 250);
                    let name = own.unwrap_or_else(|| if m.own_layers { "0".into() } else { format!("PDF fill{ink}") });
                    if white {
                        // the sheet itself, or a ground under words
                        for r in runs {
                            let b = bounds(r);
                            if b.area() > 0.9 * whole || b.area() <= 0.0 {
                                continue;
                            }
                            let layer = m.layer("PDF mask");
                            let c = m.corners(r);
                            if c.len() > 2 {
                                m.put(EntityType::Wipeout(Wipeout::polygonal(&c, 0.0)), &layer, [0; 3], LineWeight::ByLayer, "");
                                masks += 1;
                            }
                        }
                        continue;
                    }
                    let layer = m.layer(&name);
                    let mut h = Hatch::solid();
                    for (n, r) in runs.iter().enumerate() {
                        let c = m.corners(r);
                        if c.len() < 3 {
                            continue;
                        }
                        let mut p = BoundaryPath::new();
                        p.flags.set_polyline(true);
                        p.flags.set_external(n == 0);
                        p.edges.push(BoundaryEdge::Polyline(PolylineEdge::new(c, true)));
                        h.paths.push(p);
                    }
                    if !h.paths.is_empty() {
                        m.put(EntityType::Hatch(Box::new(h)), &layer, i.rgb, LineWeight::ByLayer, "");
                    }
                }
                What::Words(w) => {
                    if w.s.trim().is_empty() {
                        continue;
                    }
                    let name = own.unwrap_or_else(|| if m.own_layers { "0".into() } else { "PDF text".into() });
                    let layer = m.layer(&name);
                    let mut t = Text::with_value(w.s.as_str(), m.at(w.at));
                    t.height = w.cap * scale;
                    t.rotation = w.along[1].atan2(w.along[0]);
                    let natural = crate::font::text_width(&w.s, w.cap);
                    if natural > 0.0 && w.long > 0.0 {
                        t.width_factor = (w.long / natural).clamp(0.2, 5.0);
                    }
                    m.put(EntityType::Text(t), &layer, i.rgb, LineWeight::ByLayer, "");
                }
            }
        }
        let _ = masks;
        let (a, b) = (Vector3::ZERO, Vector3::new(self.size[0] * scale, self.size[1] * scale, 0.0));
        m.doc.header.model_space_extents_min = a;
        m.doc.header.model_space_extents_max = b;
        m.doc
    }
}

/// A page as a drawing of the size of the paper, for a drawing that has it under itself.
pub(crate) fn plain_page(bytes: Vec<u8>, n: usize) -> Option<CadDocument> {
    page(bytes, n).ok().map(|(s, _)| s.drawing(1.0))
}

// ------------------------------------------------------------------------------------------------------------------ ops

/// `{"op": "pdf_pages", "path"}`: what the pages have and the scales that are written on them.
pub(crate) fn op_pages(bytes: Vec<u8>) -> Result<Value, ApiErr> {
    let pdf = open(bytes)?;
    let count = pdf.pages().len();
    let mut out = Vec::new();
    for (i, p) in pdf.pages().iter().enumerate().take(200) {
        let sheet = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| take(p, &pdf)));
        let mut v = match sheet {
            Ok(s) => s.told(),
            Err(_) => json!({"broken": true}),
        };
        v["page"] = json!(i + 1);
        out.push(v);
    }
    Ok(json!({"count": count, "pages": out}))
}

/// The drawing of a page: `{"page": 1, "scale": 100}`. Without a scale it is the one that the page says; `known`
/// (`{"p": [x1, y1, x2, y2], "length": 6000}`) is a length between two points of the paper, both in millimetres.
pub(crate) fn op_drawing(bytes: Vec<u8>, v: &Value) -> Result<(CadDocument, Value), ApiErr> {
    let n = match v.get("page") {
        None | Some(Value::Null) => 1,
        Some(x) => x.as_u64().ok_or_else(|| Refusal::bad("page_not_whole", "\"page\" is a whole number, the first page is 1").param("page"))? as usize,
    };
    let (sheet, count) = page(bytes, n)?;
    let (lines, fills, texts) = sheet.count();
    if lines + fills + texts == 0 {
        return Err(Refusal::bad("pdf_page_is_picture", format!("page {n} has no lines and no letters: it is a picture ({} on it)", sheet.pictures)).param("page").into());
    }
    let given = |x: f64| (x.is_finite() && (1e-3..=1e6).contains(&x)).then_some(x);
    let wrong = || ApiErr::from(Refusal::bad("bad_scale", "\"scale\" says how many times smaller the paper is: 100 for 1:100").param("scale"));
    let (scale, from) = if let Some(x) = v.get("scale").filter(|x| !x.is_null()) {
        (x.as_f64().and_then(given).ok_or_else(wrong)?, "given")
    } else if let Some(k) = v.get("known").filter(|x| !x.is_null()) {
        let p: Vec<f64> = k["p"].as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
        let long = k["length"].as_f64().unwrap_or(0.0);
        let on_paper = if let [a, b, c, d] = p[..] { (c - a).hypot(d - b) } else { 0.0 };
        ((on_paper > 0.0).then(|| long / on_paper).and_then(given).ok_or_else(wrong)?, "known")
    } else if let Some((s, _)) = sheet.scales().first() {
        (*s, "page")
    } else {
        (1.0, "none")
    };
    let doc = sheet.drawing(scale);
    let mut layers: BTreeMap<String, usize> = BTreeMap::new();
    for e in doc.model_space_entities() {
        *layers.entry(e.common().layer.clone()).or_insert(0) += 1;
    }
    let mut told = sheet.told();
    told["page"] = json!(n);
    told["pages"] = json!(count);
    told["scale"] = json!(scale);
    told["scale_from"] = json!(from);
    told["layers"] = json!(layers);
    Ok((doc, told))
}
