// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The frame of a TOLERANCE: rows of cells with the sign of what is measured, the value and the datums. The file keeps it
//! as one string: `^J` begins a row, `%%v` a cell, `{\Fgdt;j}` is a sign of the font of such signs. Few fonts have them,
//! so they are drawn here from lines and circles.

use acadrust::entities::Tolerance;
use acadrust::types::{Matrix3, Vector3};

use crate::scene::{Meta, Prim};

/// A piece of what stands in a cell.
#[derive(Debug, PartialEq)]
enum Piece {
    Sign(char),
    Words(String),
}

/// The cells of every row.
fn cells(text: &str) -> Vec<Vec<Vec<Piece>>> {
    let rows = text.replace("^J", "\n").replace("\\P", "\n");
    rows.split('\n')
        .map(|row| {
            let mut cells: Vec<Vec<Piece>> = row.replace("%%V", "%%v").split("%%v").map(pieces).collect();
            while cells.last().is_some_and(Vec::is_empty) {
                cells.pop();
            }
            cells
        })
        .filter(|r| !r.is_empty())
        .collect()
}

fn pieces(cell: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut rest = cell;
    let mut signs = false;
    while let Some(c) = rest.chars().next() {
        if let Some(tail) = rest.strip_prefix("\\F").or_else(|| rest.strip_prefix("\\f")) {
            let (font, after) = tail.split_once(';').unwrap_or((tail, ""));
            signs = font.to_lowercase().starts_with("gdt");
            rest = after;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '{' => {}
            '}' => signs = false,
            c if signs => out.push(Piece::Sign(c.to_ascii_lowercase())),
            c => match out.last_mut() {
                Some(Piece::Words(w)) => w.push(c),
                _ if c.is_whitespace() => {}
                _ => out.push(Piece::Words(c.into())),
            },
        }
    }
    out
}

/// A stroke of a sign, in a square of one by one around its middle.
enum Stroke {
    Path(&'static [[f64; 2]], bool),
    Ring([f64; 2], f64),
    /// centre, radius, from, to in degrees
    Bow([f64; 2], f64, f64, f64),
    Letter(&'static str),
}

/// How a sign of the font "gdt" is drawn.
fn sign(c: char) -> Vec<Stroke> {
    use Stroke::{Bow, Letter, Path, Ring};
    const O: [f64; 2] = [0.0, 0.0];
    match c {
        // angularity
        'a' => vec![Path(&[[0.5, 0.3], [-0.5, -0.3], [0.5, -0.3]], false)],
        // perpendicularity
        'b' => vec![Path(&[[-0.5, -0.4], [0.5, -0.4]], false), Path(&[[0.0, -0.4], [0.0, 0.5]], false)],
        // flatness
        'c' => vec![Path(&[[-0.5, -0.25], [0.2, -0.25], [0.5, 0.25], [-0.2, 0.25]], true)],
        // profile of a surface
        'd' => vec![Bow([0.0, -0.25], 0.5, 0.0, 180.0), Path(&[[-0.5, -0.25], [0.5, -0.25]], false)],
        // roundness
        'e' => vec![Ring(O, 0.4)],
        // parallelism
        'f' => vec![Path(&[[-0.4, -0.4], [0.05, 0.4]], false), Path(&[[-0.05, -0.4], [0.4, 0.4]], false)],
        // cylindricity
        'g' => vec![Ring(O, 0.25), Path(&[[-0.5, -0.4], [-0.1, 0.4]], false), Path(&[[0.1, -0.4], [0.5, 0.4]], false)],
        // circular runout
        'h' => vec![Path(&[[-0.35, -0.4], [0.35, 0.4]], false), Path(&[[0.08, 0.25], [0.35, 0.4], [0.3, 0.1]], false)],
        // symmetry
        'i' => vec![Path(&[[-0.3, 0.25], [0.3, 0.25]], false), Path(&[[-0.5, 0.0], [0.5, 0.0]], false), Path(&[[-0.3, -0.25], [0.3, -0.25]], false)],
        // position
        'j' => vec![Ring(O, 0.3), Path(&[[-0.5, 0.0], [0.5, 0.0]], false), Path(&[[0.0, -0.5], [0.0, 0.5]], false)],
        // profile of a line
        'k' => vec![Bow([0.0, -0.25], 0.5, 0.0, 180.0)],
        'l' => vec![Ring(O, 0.5), Letter("L")],
        'm' => vec![Ring(O, 0.5), Letter("M")],
        // diameter
        'n' => vec![Ring(O, 0.35), Path(&[[-0.3, -0.5], [0.3, 0.5]], false)],
        'p' => vec![Ring(O, 0.5), Letter("P")],
        // concentricity
        'r' => vec![Ring(O, 0.22), Ring(O, 0.42)],
        's' => vec![Ring(O, 0.5), Letter("S")],
        // total runout
        't' => vec![
            Path(&[[-0.5, -0.4], [0.0, 0.35]], false),
            Path(&[[-0.2, 0.2], [0.0, 0.35], [0.02, 0.08]], false),
            Path(&[[0.0, -0.4], [0.5, 0.35]], false),
            Path(&[[0.3, 0.2], [0.5, 0.35], [0.52, 0.08]], false),
            Path(&[[-0.5, -0.4], [0.0, -0.4]], false),
        ],
        // straightness
        'u' => vec![Path(&[[-0.5, 0.0], [0.5, 0.0]], false)],
        _ => vec![Letter("?")],
    }
}

/// The primitives of the frame: `high` is the height of its letters when the object does not say it.
pub(crate) fn prims(t: &Tolerance, high: f64, meta: &Meta) -> Vec<Prim> {
    let h = [t.text_height, high].into_iter().find(|h| *h > 0.0 && h.is_finite()).unwrap_or(2.5);
    let rows = cells(&t.text);
    let ocs = Matrix3::arbitrary_axis(t.normal);
    let mut along = ocs.transpose() * t.direction;
    along.z = 0.0;
    let turn = if along.length() > 0.0 { along.y.atan2(along.x) } else { 0.0 };
    let (sn, cs) = turn.sin_cos();
    // a point of the frame, whose origin is the middle of the left side of the first row
    let at = |x: f64, y: f64| {
        let q = t.insertion_point + ocs * Vector3::new(x * cs - y * sn, x * sn + y * cs, 0.0);
        [q.x, q.y, q.z]
    };
    let mut out = Vec::new();
    let mut path = |p: Vec<[f64; 2]>, closed: bool| out.push(Prim::Poly { p: p.iter().flat_map(|q| at(q[0], q[1])).collect(), closed, meta: meta.clone() });
    let (tall, gap, size) = (h * 2.0, h * 0.5, h * 1.4);
    let wide = |p: &Piece| match p {
        Piece::Sign(_) => size,
        Piece::Words(w) => crate::font::text_width(w.trim_end(), h),
    };
    let mut words: Vec<([f64; 2], String, f64)> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let mid = -(r as f64) * tall;
        let mut x = 0.0;
        for cell in row {
            let inner: f64 = cell.iter().map(wide).sum::<f64>() + gap * 0.5 * cell.len().saturating_sub(1) as f64;
            let end = x + (inner + 2.0 * gap).max(tall);
            path(vec![[x, mid - h], [end, mid - h], [end, mid + h], [x, mid + h]], true);
            let mut pen = (x + end - inner) / 2.0;
            for p in cell {
                match p {
                    Piece::Words(w) => words.push(([pen, mid - h / 2.0], w.trim_end().to_string(), h)),
                    Piece::Sign(c) => {
                        let c0 = [pen + size / 2.0, mid];
                        let put = |q: [f64; 2]| [c0[0] + q[0] * size, c0[1] + q[1] * size];
                        let bow = |c: [f64; 2], r: f64, a: f64, b: f64, n: usize| -> Vec<[f64; 2]> {
                            (0..=n).map(|i| (a + (b - a) * i as f64 / n as f64).to_radians()).map(|t| put([c[0] + r * t.cos(), c[1] + r * t.sin()])).collect()
                        };
                        for s in sign(*c) {
                            match s {
                                Stroke::Path(p, closed) => path(p.iter().map(|q| put(*q)).collect(), closed),
                                Stroke::Ring(c, r) => path(bow(c, r, 0.0, 360.0, 32)[..32].to_vec(), true),
                                Stroke::Bow(c, r, a, b) => path(bow(c, r, a, b, 24), false),
                                Stroke::Letter(l) => {
                                    let cap = size * 0.55;
                                    words.push(([c0[0] - crate::font::text_width(l, cap) / 2.0, mid - cap / 2.0], l.into(), cap));
                                }
                            }
                        }
                    }
                }
                pen += wide(p) + gap * 0.5;
            }
            x = end;
        }
    }
    let x = at(1.0, 0.0);
    let rot = (x[1] - t.insertion_point.y).atan2(x[0] - t.insertion_point.x).to_degrees();
    out.extend(words.into_iter().map(|(p, s, cap)| {
        let w = crate::font::text_width(&s, cap);
        Prim::Text { p: at(p[0], p[1]), s, h: cap, rot, w: Some(w), meta: meta.clone() }
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_read_as_rows_of_cells() {
        let rows = cells("{\\Fgdt;j}%%v{\\Fgdt;n}0.05{\\Fgdt;m}%%vA%%vB%%v%%v^J{\\Fgdt;f}%%v0.1%%v%%v");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].iter().map(Vec::len).collect::<Vec<_>>(), [1, 3, 1, 1]);
        assert_eq!(rows[0][1], [Piece::Sign('n'), Piece::Words("0.05".into()), Piece::Sign('m')]);
        assert_eq!(rows[1], [vec![Piece::Sign('f')], vec![Piece::Words("0.1".into())]]);
    }
}
