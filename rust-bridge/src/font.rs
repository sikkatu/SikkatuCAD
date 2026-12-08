// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The font of the raster views: DejaVu Sans cut down to Latin, Cyrillic and the signs a drawing needs (see
//! `assets/README.md` for the cut and the licence). Text becomes filled triangles: the outline of every glyph is
//! flattened and triangulated once and kept; a text is those triangles moved along the baseline.
//!
//! Sizes are given as the height of a capital letter, which is what the height of a TEXT entity means.
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use ttf_parser::{Face, GlyphId, OutlineBuilder};

use crate::fill::{self, Loop};

static FONT: &[u8] = include_bytes!("../assets/DejaVuSans-subset.ttf");

/// Flattening steps of a quadratic or cubic curve of a glyph.
const CURVE_STEPS: usize = 6;

/// One glyph in units of the font (y up), triangulated, and its advance.
pub struct Glyph {
    pub verts: Vec<[f32; 2]>,
    pub tris: Vec<u32>,
    pub advance: f32,
}

struct Metrics {
    cap: f32,
    em: f32,
}

fn face() -> &'static Face<'static> {
    static FACE: OnceLock<Face<'static>> = OnceLock::new();
    FACE.get_or_init(|| Face::parse(FONT, 0).expect("the embedded font is a valid TrueType file"))
}

fn metrics() -> &'static Metrics {
    static M: OnceLock<Metrics> = OnceLock::new();
    M.get_or_init(|| {
        let f = face();
        let em = f.units_per_em() as f32;
        let cap = f.capital_height().map(|c| c as f32).filter(|c| *c > 0.0).unwrap_or(0.729 * em);
        Metrics { cap, em }
    })
}

struct Flatten {
    loops: Vec<Loop>,
    cur: Loop,
    last: [f64; 2],
}

impl OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.last = [x as f64, y as f64];
        self.cur.push(self.last);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.last = [x as f64, y as f64];
        self.cur.push(self.last);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (self.last, [x1 as f64, y1 as f64], [x as f64, y as f64]);
        for i in 1..=CURVE_STEPS {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            self.cur.push([u * u * p0[0] + 2.0 * u * t * p1[0] + t * t * p2[0], u * u * p0[1] + 2.0 * u * t * p1[1] + t * t * p2[1]]);
        }
        self.last = p2;
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.last, [x1 as f64, y1 as f64], [x2 as f64, y2 as f64], [x as f64, y as f64]);
        for i in 1..=CURVE_STEPS {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.cur.push([a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]]);
        }
        self.last = p3;
    }
    fn close(&mut self) {
        if self.cur.len() >= 3 {
            self.loops.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
}

fn build_glyph(gid: GlyphId) -> Glyph {
    let f = face();
    let advance = f.glyph_hor_advance(gid).unwrap_or(0) as f32;
    let mut b = Flatten { loops: vec![], cur: vec![], last: [0.0, 0.0] };
    let has_outline = f.outline_glyph(gid, &mut b).is_some();
    b.close();
    if !has_outline || b.loops.is_empty() {
        return Glyph { verts: vec![], tris: vec![], advance };
    }
    match fill::triangulate(&b.loops) {
        Some((v, t)) => Glyph { verts: v.into_iter().map(|p| [p[0] as f32, p[1] as f32]).collect(), tris: t, advance },
        None => Glyph { verts: vec![], tris: vec![], advance },
    }
}

fn glyph_of(ch: char) -> Arc<Glyph> {
    static CACHE: OnceLock<Mutex<HashMap<u16, Arc<Glyph>>>> = OnceLock::new();
    let f = face();
    let gid = f.glyph_index(ch).or_else(|| f.glyph_index('?')).unwrap_or(GlyphId(0));
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    c.entry(gid.0).or_insert_with(|| Arc::new(build_glyph(gid))).clone()
}

/// Width of a one-line text whose capital letters are `cap_height` high.
pub fn text_width(s: &str, cap_height: f64) -> f64 {
    let k = cap_height / metrics().cap as f64;
    s.chars().filter(|c| !c.is_control()).map(|c| glyph_of(c).advance as f64 * k).sum()
}

/// The triangles of a one-line text with its left end of the baseline at the origin, y up, capital letters
/// `cap_height` high: vertices and indices.
pub fn text_triangles(s: &str, cap_height: f64) -> (Vec<[f64; 2]>, Vec<u32>) {
    let k = cap_height / metrics().cap as f64;
    let mut verts: Vec<[f64; 2]> = Vec::new();
    let mut tris: Vec<u32> = Vec::new();
    let mut x = 0.0f64;
    for ch in s.chars().filter(|c| !c.is_control()) {
        let g = glyph_of(ch);
        let base = verts.len() as u32;
        verts.extend(g.verts.iter().map(|v| [x + v[0] as f64 * k, v[1] as f64 * k]));
        tris.extend(g.tris.iter().map(|i| base + i));
        x += g.advance as f64 * k;
    }
    (verts, tris)
}

/// Units per em over the height of a capital: a font size for a given capital height is `cap_height * em_per_cap()`.
pub fn em_per_cap() -> f64 {
    (metrics().em / metrics().cap) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_font_has_what_a_drawing_needs() {
        let f = face();
        for ch in "Спальня 12,5 м²°±×Ø№%ёЁABCabc0123456789".chars() {
            assert!(f.glyph_index(ch).is_some(), "no glyph for {ch:?}");
        }
        assert!(FONT.len() < 200_000, "{} bytes", FONT.len());
    }

    #[test]
    fn widths_grow_with_the_text_and_the_height() {
        let a = text_width("A", 10.0);
        assert!(a > 5.0 && a < 12.0, "{a}");
        assert!((text_width("AA", 10.0) - 2.0 * a).abs() < 1e-9);
        assert!((text_width("A", 20.0) - 2.0 * a).abs() < 1e-9);
        assert_eq!(text_width("", 10.0), 0.0);
    }

    #[test]
    fn a_capital_is_as_high_as_asked_and_a_hole_stays_a_hole() {
        let (v, t) = text_triangles("H", 10.0);
        let top = v.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!((top - 10.0).abs() < 0.2, "{top}");
        assert!(!t.is_empty() && t.len() % 3 == 0);
        // the area of an "O" is smaller than the box around it, because of the counter
        let (v, t) = text_triangles("O", 10.0);
        let area: f64 = t
            .chunks_exact(3)
            .map(|c| {
                let (a, b, d) = (v[c[0] as usize], v[c[1] as usize], v[c[2] as usize]);
                ((b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum();
        let (w, h) = (text_width("O", 10.0), 10.0 * 1.04);
        assert!(area > 0.3 * w * h && area < 0.8 * w * h, "{area} of {}", w * h);
    }

    #[test]
    fn missing_characters_do_not_break_a_text() {
        let (v, t) = text_triangles("a\u{4e2d}b", 5.0);
        assert!(!v.is_empty() && !t.is_empty());
    }
}
