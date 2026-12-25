// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What is drawn on a page of a PDF: the primitives of a scene as lines, curves, fills and letters. An arc stays a curve
//! and a text a text; a line has the weight that the drawing gives it, in millimetres of the paper.

use super::letters::Letters;
use super::{num, text, MM};
use crate::scene::{Meta, Prim};

/// The colours of a drawing on white paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Colors {
    /// As in the drawing. A drawing is made on a dark sheet: what is white there is black here, and lines too light to be
    /// seen on paper are darker.
    Own,
    /// Lines and letters are black, fills grey.
    Black,
    Grey,
}

/// What a colour is used for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Use {
    Line,
    Fill,
}

/// How bright the eye sees a colour, 0 to 1.
fn luminance(c: [f64; 3]) -> f64 {
    let l = c.map(|x| (x / 255.0).powf(2.2));
    0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
}

/// The brightest that a line may be: three to one against the paper, what the rules for legible print ask of it.
const LIGHTEST: f64 = 0.3;

impl Colors {
    pub fn of(self, rgb: u32, used: Use) -> u32 {
        let c = [(rgb >> 16 & 255) as f64, (rgb >> 8 & 255) as f64, (rgb & 255) as f64];
        let l = luminance(c);
        let white = c.iter().all(|x| *x >= 250.0);
        let grey = |v: f64| ((v.powf(1.0 / 2.2) * 255.0).round().clamp(0.0, 255.0) as u32) * 0x01_0101;
        match (self, used) {
            (_, Use::Line) if white => 0,
            (Colors::Black, Use::Line) => 0,
            (Colors::Own, Use::Line) if l > LIGHTEST => c.iter().fold(0, |v, x| v << 8 | (x * (LIGHTEST / l).powf(1.0 / 2.2)).round() as u32),
            (Colors::Grey, Use::Line) => grey(l.min(LIGHTEST)),
            (Colors::Own, _) => rgb,
            (Colors::Black | Colors::Grey, Use::Fill) => grey(l),
        }
    }
}

/// Where a drawing lies on the page: `(a x - b y + x0, b x + a y + y0)`, points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub a: f64,
    pub b: f64,
    pub x: f64,
    pub y: f64,
}

impl Place {
    pub fn at(&self, x: f64, y: f64) -> [f64; 2] {
        [self.a * x - self.b * y + self.x, self.b * x + self.a * y + self.y]
    }

    /// Points on the page to a unit of the drawing.
    pub fn k(&self) -> f64 {
        self.a.hypot(self.b)
    }

    /// This place on a page where `then` puts it.
    pub fn then(&self, then: &Place) -> Place {
        let [x, y] = then.at(self.x, self.y);
        Place { a: then.a * self.a - then.b * self.b, b: then.b * self.a + then.a * self.b, x, y }
    }
}

/// How the lines of a scene come out.
#[derive(Clone, Copy)]
pub(crate) struct Style {
    pub colors: Colors,
    /// A sheet that is printed smaller than it is has thinner lines too.
    pub weight: f64,
    /// Points to a unit of the patterns of linetypes; `None`: the same as of the drawing.
    pub dashes: Option<f64>,
    /// A pattern that is too fine to be seen at this scale is made larger: a hidden line must not look like a whole one.
    pub stretch: bool,
}

#[derive(Clone, PartialEq)]
struct Stroke {
    rgb: u32,
    width: i64,
    dash: Vec<i64>,
    /// Round ends and corners; a polyline with a width of its own has straight ones.
    round: bool,
}

/// The most stretches of one path.
const PATH: usize = 400;

/// The content of a page while it is written.
pub(crate) struct Ink<'a> {
    out: Vec<u8>,
    pub letters: &'a mut Letters,
    stroke: Option<Stroke>,
    fill: Option<u32>,
    /// Stretches that are written and not yet drawn.
    open: usize,
    layer: Option<usize>,
}

impl<'a> Ink<'a> {
    pub fn new(letters: &'a mut Letters) -> Ink<'a> {
        Ink { out: Vec::new(), letters, stroke: None, fill: None, open: 0, layer: None }
    }

    pub fn finish(self) -> Vec<u8> {
        self.finish_with().0
    }

    /// The content, and the letters for the next page.
    pub fn finish_with(mut self) -> (Vec<u8>, &'a mut Letters) {
        self.on_layer(None);
        self.flush();
        (self.out, self.letters)
    }

    fn op(&mut self, points: &[[f64; 2]], op: &str) {
        for p in points {
            num(&mut self.out, p[0]);
            self.out.push(b' ');
            num(&mut self.out, p[1]);
            self.out.push(b' ');
        }
        self.out.extend_from_slice(op.as_bytes());
        self.out.push(b'\n');
    }

    fn flush(&mut self) {
        if self.open > 0 {
            self.out.extend_from_slice(b"S\n");
            self.open = 0;
        }
    }

    /// What follows belongs to this layer of the file (`None`: to none).
    pub fn on_layer(&mut self, layer: Option<usize>) {
        if self.layer == layer {
            return;
        }
        self.flush();
        if self.layer.is_some() {
            self.out.extend_from_slice(b"EMC\n");
        }
        if let Some(n) = layer {
            self.out.extend_from_slice(format!("/OC/L{n} BDC\n").as_bytes());
        }
        self.layer = layer;
    }

    /// From here to [`Ink::unclip`] only what lies in `r` is seen.
    pub fn clip(&mut self, r: [f64; 4]) {
        self.on_layer(None);
        self.flush();
        self.out.extend_from_slice(b"q\n");
        self.rectangle(r, "re W n");
    }

    /// Of what [`Ink::clip`] leaves only what lies in this outline.
    pub fn clip_to(&mut self, edge: &[[f64; 2]]) {
        self.outline(edge);
        self.out.extend_from_slice(b"h W n\n");
    }

    pub fn unclip(&mut self) {
        self.on_layer(None);
        self.flush();
        self.out.extend_from_slice(b"Q\n");
        self.stroke = None;
        self.fill = None;
    }

    fn rectangle(&mut self, r: [f64; 4], op: &str) {
        self.op(&[[r[0], r[1]], [r[2] - r[0], r[3] - r[1]]], op);
    }

    fn color(&mut self, rgb: u32, op: &str) {
        for shift in [16, 8, 0] {
            num(&mut self.out, f64::from(rgb >> shift & 255) / 255.0);
            self.out.push(b' ');
        }
        self.out.extend_from_slice(op.as_bytes());
        self.out.push(b'\n');
    }

    fn filled(&mut self, rgb: u32) {
        self.flush();
        if self.fill != Some(rgb) {
            self.color(rgb, "rg");
            self.fill = Some(rgb);
        }
    }

    fn stroked(&mut self, s: Stroke) {
        if self.stroke.as_ref() == Some(&s) && self.open < PATH {
            return;
        }
        self.flush();
        let was = self.stroke.take();
        let differs = |f: &dyn Fn(&Stroke) -> bool| was.as_ref().is_none_or(f);
        if differs(&|w| w.rgb != s.rgb) {
            self.color(s.rgb, "RG");
        }
        if differs(&|w| w.width != s.width) {
            num(&mut self.out, s.width as f64 / 1000.0);
            self.out.extend_from_slice(b" w\n");
        }
        if differs(&|w| w.round != s.round) {
            self.out.extend_from_slice(if s.round { b"1 J 1 j\n" } else { b"0 J 0 j\n" });
        }
        if differs(&|w| w.dash != s.dash) {
            self.out.push(b'[');
            for d in &s.dash {
                num(&mut self.out, *d as f64 / 1000.0);
                self.out.push(b' ');
            }
            self.out.extend_from_slice(b"]0 d\n");
        }
        self.stroke = Some(s);
    }

    /// A line of the app itself: a frame, a mark. `width` in millimetres.
    pub fn line(&mut self, points: &[[f64; 2]], closed: bool, rgb: u32, width: f64) {
        self.stroked(Stroke { rgb, width: (width * MM * 1000.0) as i64, dash: Vec::new(), round: true });
        self.path(points, closed);
    }

    /// A line in dashes; `width` and `dash` in millimetres.
    pub fn dashed(&mut self, ends: [[f64; 2]; 2], rgb: u32, width: f64, dash: [f64; 2]) {
        self.stroked(Stroke { rgb, width: (width * MM * 1000.0) as i64, dash: dash.iter().map(|d| (d * MM * 1000.0) as i64).collect(), round: false });
        self.path(&ends, false);
    }

    /// Picture `n` of the file in this box, points.
    pub fn picture(&mut self, n: usize, r: [f64; 4]) {
        self.flush();
        let [w, h] = [r[2] - r[0], r[3] - r[1]].map(super::n);
        self.out.extend_from_slice(format!("q {w} 0 0 {h} {} {} cm/P{n} Do Q\n", super::n(r[0]), super::n(r[1])).as_bytes());
    }

    /// Picture `n` with its lower left, lower right and upper left corners in these places, cut to `edge`.
    pub fn laid(&mut self, n: usize, at: [[f64; 2]; 3], edge: &[[f64; 2]]) {
        self.flush();
        self.out.extend_from_slice(b"q\n");
        self.clip_to(edge);
        let [o, x, y] = at;
        let m = [x[0] - o[0], x[1] - o[1], y[0] - o[0], y[1] - o[1], o[0], o[1]].map(super::n).join(" ");
        self.out.extend_from_slice(format!("{m} cm/P{n} Do Q\n").as_bytes());
    }

    pub fn area(&mut self, points: &[[f64; 2]], rgb: u32) {
        self.filled(rgb);
        self.outline(points);
        self.out.extend_from_slice(b"h f\n");
    }

    pub fn disc(&mut self, c: [f64; 2], r: f64, rgb: u32) {
        self.filled(rgb);
        self.arc_path(c, r, 0.0, 360.0);
        self.out.extend_from_slice(b"h f\n");
    }

    fn outline(&mut self, points: &[[f64; 2]]) {
        for (i, p) in points.iter().enumerate() {
            self.op(&[*p], if i == 0 { "m" } else { "l" });
        }
    }

    fn path(&mut self, points: &[[f64; 2]], closed: bool) {
        self.outline(points);
        if closed {
            self.out.extend_from_slice(b"h\n");
        }
        self.open += points.len();
    }

    /// A part of a circle as curves of a quarter at most: they are off the circle by less than 0.03 % of its radius.
    fn arc_path(&mut self, c: [f64; 2], r: f64, a0: f64, sweep: f64) {
        let n = (sweep.abs() / 90.0 - 1e-9).ceil().max(1.0) as usize;
        let step = (sweep / n as f64).to_radians();
        let h = 4.0 / 3.0 * (step / 4.0).tan() * r;
        let on = |a: f64| [c[0] + r * a.cos(), c[1] + r * a.sin()];
        let mut a = a0.to_radians();
        self.op(&[on(a)], "m");
        for _ in 0..n {
            let b = a + step;
            let (p, q) = (on(a), on(b));
            self.op(&[[p[0] - h * a.sin(), p[1] + h * a.cos()], [q[0] + h * b.sin(), q[1] - h * b.cos()], q], "c");
            a = b;
        }
        self.open += n;
    }

    /// Letters that stand at `at` (the left end of their line), `cap` points high, turned by `turn` degrees. `width`: they
    /// are stretched to it.
    pub fn text(&mut self, s: &str, at: [f64; 2], cap: f64, turn: f64, width: Option<f64>, rgb: u32) {
        if s.trim().is_empty() || !(cap > 0.0) || !cap.is_finite() {
            return;
        }
        let row = self.letters.row(s);
        if row.glyphs.is_empty() {
            return;
        }
        let wide = width.filter(|w| w.is_finite() && *w > 0.0 && row.width > 0.0).map_or(1.0, |w| w / (row.width * cap));
        self.filled(rgb);
        if let Some(said) = &row.said {
            self.out.extend_from_slice(format!("/Span<</ActualText{}>>BDC\n", text(said)).as_bytes());
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        self.out.extend_from_slice(b"BT\n");
        // the matrix keeps more places than a number of the page: a long row would lean else
        self.out.extend_from_slice(format!("{:.6} {:.6} {:.6} {:.6} ", wide * cos, wide * sin, -sin, cos).as_bytes());
        self.op(&[at], "Tm");
        let (mut font, mut rise, mut pen, mut open) = (String::new(), 0.0, 0.0, false);
        for g in &row.glyphs {
            let size = g.size * cap;
            let up = g.at[1] * cap;
            if g.font != font || (up - rise).abs() > 1e-4 {
                if open {
                    self.out.extend_from_slice(b">]TJ\n");
                    open = false;
                }
                if g.font != font {
                    self.out.extend_from_slice(format!("/{} {size:.4} Tf\n", g.font).as_bytes());
                    font.clone_from(&g.font);
                }
                if (up - rise).abs() > 1e-4 {
                    num(&mut self.out, up);
                    self.out.extend_from_slice(b" Ts\n");
                    rise = up;
                }
            }
            let shift = (pen - g.at[0] * cap) / size * 1000.0;
            if !open {
                self.out.push(b'[');
            }
            if shift.abs() >= 0.5 {
                if open {
                    self.out.push(b'>');
                }
                num(&mut self.out, shift);
                self.out.push(b'<');
                pen = g.at[0] * cap;
            } else if !open {
                self.out.push(b'<');
            }
            open = true;
            self.out.extend_from_slice(g.code.as_bytes());
            pen += g.advance * size;
        }
        self.out.extend_from_slice(b">]TJ\n");
        if rise != 0.0 {
            self.out.extend_from_slice(b"0 Ts\n");
        }
        self.out.extend_from_slice(b"ET\n");
        if row.said.is_some() {
            self.out.extend_from_slice(b"EMC\n");
        }
    }

    // ---- the primitives of a drawing

    fn pen_of(&mut self, m: &Meta, place: &Place, style: &Style) {
        let k = place.k();
        let rgb = style.colors.of(m.col, Use::Line);
        if m.gw > 0.0 {
            self.stroked(Stroke { rgb, width: (m.gw * k * 1000.0).round().max(100.0) as i64, dash: Vec::new(), round: false });
            return;
        }
        // nothing thinner than 0.05 mm: a printer may leave it out
        let width = (f64::from(m.lw.max(0)) / 100.0 * style.weight).max(0.05) * MM;
        self.stroked(Stroke { rgb, width: (width * 1000.0).round() as i64, dash: dashes(&m.lt, style.dashes.unwrap_or(k), width, style.stretch), round: true });
    }

    /// One primitive. `white`: its fill is meant to be white and not the black of a dark sheet.
    pub fn prim(&mut self, p: &Prim, place: &Place, style: &Style, white: bool) {
        let points = |flat: &[f64]| -> Vec<[f64; 2]> { flat.chunks_exact(3).map(|c| place.at(c[0], c[1])).collect() };
        let fill = |m: &Meta| if m.col == 0xFFFFFF && !white { 0 } else { style.colors.of(m.col, Use::Fill) };
        match p {
            Prim::Line { p, meta } => {
                self.pen_of(meta, place, style);
                self.path(&points(p), false);
            }
            Prim::Poly { p, closed, meta } => {
                self.pen_of(meta, place, style);
                let pts = points(p);
                self.path(&pts, *closed && pts.len() > 2);
            }
            Prim::Circle { c, r, meta } => {
                self.pen_of(meta, place, style);
                self.arc_path(place.at(c[0], c[1]), r * place.k(), 0.0, 360.0);
                self.out.extend_from_slice(b"h\n");
            }
            Prim::Arc { c, r, a0, a1, meta } => {
                self.pen_of(meta, place, style);
                let sweep = (a1 - a0).rem_euclid(360.0);
                let turn = place.b.atan2(place.a).to_degrees();
                self.arc_path(place.at(c[0], c[1]), r * place.k(), a0 + turn, if sweep < 1e-9 { 360.0 } else { sweep });
            }
            Prim::Text { p, s, h, rot, w, meta } => {
                let turn = rot + place.b.atan2(place.a).to_degrees();
                let k = place.k();
                let (sin, cos) = turn.to_radians().sin_cos();
                let at = place.at(p[0], p[1]);
                let rgb = style.colors.of(meta.col, Use::Line);
                for (n, line) in s.lines().enumerate() {
                    let down = n as f64 * crate::font::LINE_STEP * h * k;
                    self.text(line, [at[0] + down * sin, at[1] - down * cos], h * k, turn, w.filter(|_| n == 0).map(|w| w * k), rgb);
                }
            }
            Prim::Point { p, meta } => {
                let rgb = style.colors.of(meta.col, Use::Line);
                self.disc(place.at(p[0], p[1]), 0.2 * MM, rgb);
            }
            Prim::Face { p, fill: true, meta, .. } => self.area(&points(p), fill(meta)),
            Prim::Face { p, inv, meta, .. } => {
                self.pen_of(meta, place, style);
                let pts = points(p);
                for i in (0..pts.len()).filter(|i| *i >= 4 || inv >> i & 1 == 0) {
                    self.path(&[pts[i], pts[(i + 1) % pts.len()]], false);
                }
            }
            // a picture is put in by whoever has its file ([`Ink::laid`])
            Prim::Mesh { .. } | Prim::Image { .. } => {}
            Prim::Fill { loops, meta } => {
                // a mask has the colour of the paper
                self.filled(if p.is_mask() { 0xFFFFFF } else { fill(meta) });
                for l in loops {
                    self.outline(&points(l));
                    self.out.extend_from_slice(b"h\n");
                }
                self.out.extend_from_slice(b"f*\n");
            }
        }
    }
}

/// The pattern of a linetype as the dashes and gaps of a page, thousandths of a point; empty for a line that is whole.
/// A dot is a dash of no length with a round end, and the ends of every dash are round, so the pen is taken off its
/// length. A pattern too fine for paper is a whole line, or with `stretch` one that can be seen.
fn dashes(lt: &[f64], k: f64, width: f64, stretch: bool) -> Vec<i64> {
    let whole: f64 = lt.iter().map(|x| x.abs() * k).sum();
    if lt.len() < 2 || !whole.is_finite() || whole <= 0.0 {
        return Vec::new();
    }
    let k = match whole / MM {
        mm if stretch && mm < 2.0 => k * 3.0 * lt.len() as f64 / mm,
        mm if mm < 0.5 => return Vec::new(),
        _ => k,
    };
    let mut pairs: Vec<[f64; 2]> = Vec::new();
    let first = lt.iter().position(|x| *x >= 0.0).unwrap_or(0);
    for x in lt[first..].iter().chain(&lt[..first]) {
        let l = x.abs() * k;
        match pairs.last_mut() {
            Some(p) if *x < 0.0 => p[1] += l,
            Some(p) if p[1] == 0.0 => p[0] += l,
            _ => pairs.push([l, 0.0]),
        }
    }
    if pairs.iter().all(|p| p[1] == 0.0) {
        return Vec::new();
    }
    pairs.iter().flat_map(|[dash, gap]| [(dash - width).max(0.0), gap + width.min(*dash)]).map(|v| (v * 1000.0).round() as i64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_seen_on_white_paper() {
        let own = |c| Colors::Own.of(c, Use::Line);
        assert_eq!(own(0xFFFFFF), 0);
        assert_eq!(own(0xFF0000), 0xFF0000);
        let yellow = own(0xFFFF00);
        assert!(yellow >> 16 < 200 && yellow >> 16 == (yellow >> 8 & 255) && yellow & 255 == 0, "{yellow:06X}");
        assert_eq!(Colors::Black.of(0xFFFF00, Use::Line), 0);
        assert_eq!(Colors::Own.of(0xFFFF00, Use::Fill), 0xFFFF00);
        let grey = Colors::Grey.of(0xFFFF00, Use::Line);
        assert_eq!(grey, 0x949494);
    }

    #[test]
    fn a_pattern_begins_with_a_dash() {
        // centre line at one point to a unit, a pen of half a point
        assert_eq!(dashes(&[12.0, -3.0, 0.0, -3.0], 1.0, 0.5, false), [11500, 3500, 0, 3000]);
        assert_eq!(dashes(&[-2.0, 6.0], 1.0, 0.5, false), [5500, 2500]);
        assert!(dashes(&[1.0, -1.0], 0.1, 0.5, false).is_empty(), "too fine");
        // of two parts: six millimetres long
        let seen: i64 = dashes(&[1.0, -1.0], 0.1, 0.5, true).iter().sum();
        assert_eq!(seen, (6.0 * MM * 1000.0).round() as i64);
        assert!(dashes(&[], 1.0, 0.5, true).is_empty());
    }

    #[test]
    fn a_place_on_a_place() {
        let turn = Place { a: 0.0, b: 2.0, x: 10.0, y: 0.0 };
        let p = Place { a: 3.0, b: 0.0, x: 1.0, y: 1.0 };
        assert_eq!(p.then(&turn).at(1.0, 0.0), turn.at(4.0, 1.0));
        assert_eq!(turn.k(), 2.0);
    }
}
