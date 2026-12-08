// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A hatch as the scene shows it: the filled region of a solid or gradient hatch, or the line segments of a
//! pattern hatch clipped by its boundary. Everything here is 2D in the coordinate system of the hatch (its OCS,
//! at its elevation); the caller moves the points to the world.
//!
//! The lines of a pattern (angle, base point, offset, dashes) are used as the file gives them: DXF and DWG store
//! them already multiplied by the scale and turned by the angle of the hatch (checked on a file with scale 2: the
//! offsets and dashes there are twice the ones of the pattern library), so the scale is not applied a second time.
use acadrust::entities::{BoundaryEdge, BoundaryPath, Hatch, HatchStyleType};

use crate::fill::{self, Loop};

/// At most this many line segments for one hatch; a denser pattern falls back to the outline and a light fill.
pub const MAX_SEGMENTS: usize = 20_000;

#[derive(Debug, Default)]
pub struct Built {
    /// The boundary loops, by the style of the hatch (even-odd rule).
    pub loops: Vec<Loop>,
    /// The region is filled (solid or gradient hatch, or the light fill of a fallback).
    pub fill: bool,
    /// A gradient hatch gives its first colour (0xRRGGBB).
    pub fill_rgb: Option<u32>,
    /// Pattern segments `[x0, y0, x1, y1]`.
    pub segments: Vec<[f64; 4]>,
    /// The loops are drawn as lines too (the pattern could not be built).
    pub outline: bool,
    pub warnings: Vec<String>,
}

type P2 = [f64; 2];

fn arc_points(c: P2, r: f64, a0: f64, a1: f64, ccw: bool) -> Vec<P2> {
    let tau = std::f64::consts::TAU;
    let mut sweep = if ccw { (a1 - a0).rem_euclid(tau) } else { -((a0 - a1).rem_euclid(tau)) };
    if sweep.abs() < 1e-12 && (a1 - a0).abs() > 1e-9 {
        sweep = if ccw { tau } else { -tau };
    }
    let steps = ((sweep.abs().to_degrees() / 5.0).ceil() as usize).clamp(1, 400);
    (0..=steps)
        .map(|i| {
            let a = a0 + sweep * i as f64 / steps as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin()]
        })
        .collect()
}

fn ellipse_points(c: P2, major: P2, ratio: f64, a0: f64, a1: f64, ccw: bool) -> Vec<P2> {
    let tau = std::f64::consts::TAU;
    // Some readers keep these two numbers in degrees, others in radians: more than a full turn can only be degrees.
    let (mut a0, mut a1) = (a0, a1);
    if a0.abs() > tau + 1e-6 || a1.abs() > tau + 1e-6 {
        a0 = a0.to_radians();
        a1 = a1.to_radians();
    }
    let mut sweep = if ccw { (a1 - a0).rem_euclid(tau) } else { -((a0 - a1).rem_euclid(tau)) };
    if sweep.abs() < 1e-12 {
        sweep = if ccw { tau } else { -tau };
    }
    let steps = ((sweep.abs().to_degrees() / 5.0).ceil() as usize).clamp(2, 400);
    let minor = [-major[1] * ratio, major[0] * ratio];
    (0..=steps)
        .map(|i| {
            let t = a0 + sweep * i as f64 / steps as f64;
            [c[0] + major[0] * t.cos() + minor[0] * t.sin(), c[1] + major[1] * t.cos() + minor[1] * t.sin()]
        })
        .collect()
}

/// Points along a bulged segment from `a` to `b` (without `a`, with `b`).
fn bulge_points(a: P2, b: P2, bulge: f64, out: &mut Vec<P2>) {
    let chord = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    if chord < 1e-12 || bulge.abs() < 1e-12 {
        out.push(b);
        return;
    }
    let theta = 4.0 * bulge.atan();
    let r = chord / (2.0 * (theta / 2.0).sin().abs());
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    // the centre lies on the side of the bulge for an arc of more than a half turn and on the other side for less
    let left = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
    let h = r * (theta / 2.0).cos() * theta.signum();
    let c = [mid[0] + left[0] * h, mid[1] + left[1] * h];
    let a0 = (a[1] - c[1]).atan2(a[0] - c[0]);
    let steps = ((theta.abs().to_degrees() / 5.0).ceil() as usize).clamp(1, 400);
    for i in 1..=steps {
        if i == steps {
            out.push(b);
        } else {
            let t = a0 + theta * i as f64 / steps as f64;
            out.push([c[0] + r * t.cos(), c[1] + r * t.sin()]);
        }
    }
}

fn spline_points(degree: i32, knots: &[f64], cps: &[acadrust::types::Vector3], rational: bool, fit: &[acadrust::types::Vector2]) -> Vec<P2> {
    let n = cps.len();
    let p = degree.max(1) as usize;
    if n < 2 {
        return fit.iter().map(|q| [q.x, q.y]).collect();
    }
    if n <= p || knots.len() != n + p + 1 || knots.windows(2).any(|w| w[1] < w[0]) {
        // not a spline we can evaluate: the control polygon
        return cps.iter().map(|q| [q.x, q.y]).collect();
    }
    let (lo, hi) = (knots[p], knots[n]);
    if !(hi > lo) {
        return cps.iter().map(|q| [q.x, q.y]).collect();
    }
    let samples = (n * 8).clamp(16, 400);
    let mut out = Vec::with_capacity(samples + 1);
    for s in 0..=samples {
        let u = if s == samples { hi } else { lo + (hi - lo) * s as f64 / samples as f64 };
        // span: knots[k] <= u < knots[k+1], p <= k < n
        let mut k = p;
        while k + 1 < n && u >= knots[k + 1] {
            k += 1;
        }
        // Cox-de Boor on the homogeneous points
        let w_of = |i: usize| if rational && cps[i].z.abs() > 1e-12 { cps[i].z } else { 1.0 };
        let mut d: Vec<[f64; 3]> = (0..=p)
            .map(|j| {
                let i = k + j - p;
                let w = w_of(i);
                [cps[i].x * w, cps[i].y * w, w]
            })
            .collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let i = k + j - p;
                let den = knots[i + p + 1 - r] - knots[i];
                let alpha = if den.abs() < 1e-14 { 0.0 } else { (u - knots[i]) / den };
                for c in 0..3 {
                    d[j][c] = (1.0 - alpha) * d[j - 1][c] + alpha * d[j][c];
                }
            }
        }
        let w = d[p][2];
        if w.abs() > 1e-14 {
            out.push([d[p][0] / w, d[p][1] / w]);
        }
    }
    out
}

fn edge_points(e: &BoundaryEdge) -> Vec<P2> {
    match e {
        BoundaryEdge::Line(l) => vec![[l.start.x, l.start.y], [l.end.x, l.end.y]],
        BoundaryEdge::CircularArc(a) => arc_points([a.center.x, a.center.y], a.radius, a.start_angle, a.end_angle, a.counter_clockwise),
        BoundaryEdge::EllipticArc(a) => ellipse_points(
            [a.center.x, a.center.y],
            [a.major_axis_endpoint.x, a.major_axis_endpoint.y],
            a.minor_axis_ratio,
            a.start_angle,
            a.end_angle,
            a.counter_clockwise,
        ),
        BoundaryEdge::Spline(s) => spline_points(s.degree, &s.knots, &s.control_points, s.rational, &s.fit_points),
        BoundaryEdge::Polyline(pl) => {
            // a vertex is (x, y, bulge); the bulge belongs to the segment that starts there
            let v = &pl.vertices;
            let n = v.len();
            if n == 0 {
                return vec![];
            }
            let mut out = vec![[v[0].x, v[0].y]];
            let segs = if pl.is_closed { n } else { n - 1 };
            for i in 0..segs {
                let (a, b) = (v[i], v[(i + 1) % n]);
                bulge_points([a.x, a.y], [b.x, b.y], a.z, &mut out);
            }
            out
        }
    }
}

fn dist2(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
}

/// One boundary path as a loop: the points of its edges chained end to start (an edge is turned round when its
/// end is the nearer one).
fn path_loop(path: &BoundaryPath) -> Loop {
    let mut out: Loop = Vec::new();
    for e in &path.edges {
        let mut pts = edge_points(e);
        if pts.is_empty() {
            continue;
        }
        if let Some(&last) = out.last() {
            if dist2(last, pts[0]) > dist2(last, pts[pts.len() - 1]) {
                pts.reverse();
            }
            if dist2(last, pts[0]) < 1e-18 {
                pts.remove(0);
            }
        }
        out.extend(pts);
    }
    fill::cleaned(&out)
}

/// A pattern line as the file stores it, in radians and drawing units.
struct PLine {
    angle: f64,
    base: P2,
    offset: P2,
    dashes: Vec<f64>,
}

/// The segments of one pattern line inside the region (even-odd); `None` when `budget` is exceeded.
fn line_segments(loops: &[Loop], bb: [f64; 4], pl: &PLine, out: &mut Vec<[f64; 4]>, budget: usize) -> Option<()> {
    let (s, c) = pl.angle.sin_cos();
    let (u, n) = ([c, s], [-s, c]);
    let spacing = pl.offset[0] * n[0] + pl.offset[1] * n[1];
    if !spacing.is_finite() || spacing.abs() < 1e-9 {
        return Some(()); // lines that never leave the first one: nothing to draw
    }
    // which of the parallel lines (index k) can meet the box
    let corners = [[bb[0], bb[1]], [bb[2], bb[1]], [bb[2], bb[3]], [bb[0], bb[3]]];
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for q in corners {
        let t = ((q[0] - pl.base[0]) * n[0] + (q[1] - pl.base[1]) * n[1]) / spacing;
        lo = lo.min(t);
        hi = hi.max(t);
    }
    let (k0, k1) = (lo.floor() as i64 - 1, hi.ceil() as i64 + 1);
    if (k1 - k0) as usize > budget * 4 + 100 {
        return None;
    }
    let period: f64 = pl.dashes.iter().map(|d| d.abs()).sum();
    for k in k0..=k1 {
        let o = [pl.base[0] + k as f64 * pl.offset[0], pl.base[1] + k as f64 * pl.offset[1]];
        let mut ts: Vec<f64> = Vec::new();
        for l in loops {
            let m = l.len();
            for i in 0..m {
                let (a, b) = (l[i], l[(i + 1) % m]);
                let da = (a[0] - o[0]) * n[0] + (a[1] - o[1]) * n[1];
                let db = (b[0] - o[0]) * n[0] + (b[1] - o[1]) * n[1];
                if (da <= 0.0) != (db <= 0.0) {
                    let ta = (a[0] - o[0]) * u[0] + (a[1] - o[1]) * u[1];
                    let tb = (b[0] - o[0]) * u[0] + (b[1] - o[1]) * u[1];
                    ts.push(ta + (tb - ta) * da / (da - db));
                }
            }
        }
        ts.sort_by(|a, b| a.total_cmp(b));
        for pair in ts.chunks_exact(2) {
            let (t0, t1) = (pair[0], pair[1]);
            if t1 - t0 < 1e-9 {
                continue;
            }
            let mut push = |a: f64, b: f64| -> Option<()> {
                out.push([o[0] + u[0] * a, o[1] + u[1] * a, o[0] + u[0] * b, o[1] + u[1] * b]);
                if out.len() > budget {
                    None
                } else {
                    Some(())
                }
            };
            if pl.dashes.is_empty() || period < 1e-9 {
                push(t0, t1)?;
                continue;
            }
            // dashes: positive = line, negative = gap, zero = dot; the pattern starts at the base point of the line
            let mut m0 = (t0 / period).floor() * period;
            while m0 < t1 {
                let mut at = m0;
                for &d in &pl.dashes {
                    let len = d.abs();
                    if d > 0.0 {
                        let (a, b) = (at.max(t0), (at + len).min(t1));
                        if b > a {
                            push(a, b)?;
                        }
                    } else if d == 0.0 && at >= t0 && at <= t1 {
                        push(at, (at + spacing.abs() * 0.02).min(t1))?;
                    }
                    at += len;
                    if at >= t1 {
                        break;
                    }
                }
                m0 += period;
            }
        }
    }
    Some(())
}

pub fn build(h: &Hatch) -> Built {
    let mut b = Built::default();
    let mut loops: Vec<Loop> = h.paths.iter().map(path_loop).filter(|l| l.len() >= 3).collect();
    if loops.is_empty() {
        b.warnings.push("hatch_without_boundary".into());
        return b;
    }
    if loops.len() > fill::MAX_LOOPS {
        loops.truncate(fill::MAX_LOOPS);
        b.warnings.push("hatch_too_many_loops".into());
    }
    // style: Normal keeps all loops (even-odd), Outer drops what is nested more than one deep, Ignore keeps the
    // outermost loops only
    match h.style {
        HatchStyleType::Normal => {}
        style => {
            let depth = fill::depths(&loops);
            let keep = if style == HatchStyleType::Outer { 1 } else { 0 };
            let kept: Vec<Loop> = loops.iter().zip(&depth).filter(|(_, d)| **d <= keep).map(|(l, _)| l.clone()).collect();
            loops = kept;
        }
    }
    b.loops = loops;
    if h.is_solid {
        b.fill = true;
        return b;
    }
    if h.gradient_color.enabled {
        b.fill = true;
        b.fill_rgb = h.gradient_color.colors.first().and_then(|e| e.color.rgb()).map(|(r, g, bl)| ((r as u32) << 16) | ((g as u32) << 8) | bl as u32);
        return b;
    }
    let lines: Vec<PLine> = h
        .pattern
        .lines
        .iter()
        .map(|l| PLine { angle: l.angle, base: [l.base_point.x, l.base_point.y], offset: [l.offset.x, l.offset.y], dashes: l.dash_lengths.clone() })
        .collect();
    if lines.is_empty() {
        b.fill = true;
        b.outline = true;
        b.warnings.push("hatch_pattern_missing".into());
        return b;
    }
    let mut bb = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for l in &b.loops {
        for p in l {
            bb = [bb[0].min(p[0]), bb[1].min(p[1]), bb[2].max(p[0]), bb[3].max(p[1])];
        }
    }
    let mut segs: Vec<[f64; 4]> = Vec::new();
    for pl in &lines {
        if line_segments(&b.loops, bb, pl, &mut segs, MAX_SEGMENTS).is_none() {
            b.fill = true;
            b.outline = true;
            b.warnings.push("hatch_pattern_too_dense".into());
            return b;
        }
    }
    b.segments = segs;
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64) -> Loop {
        vec![[0.0, 0.0], [s, 0.0], [s, s], [0.0, s]]
    }

    #[test]
    fn a_bulge_of_one_is_a_half_circle() {
        let mut pts = vec![[0.0, 0.0]];
        bulge_points([0.0, 0.0], [2.0, 0.0], 1.0, &mut pts);
        // counter-clockwise from (0,0) to (2,0) with a positive bulge goes below the chord
        let lowest = pts.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        assert!((lowest + 1.0).abs() < 0.01, "{lowest}");
        assert!(pts.iter().all(|p| ((p[0] - 1.0).powi(2) + p[1].powi(2)).sqrt() < 1.0 + 1e-6));
        let mut neg = vec![[0.0, 0.0]];
        bulge_points([0.0, 0.0], [2.0, 0.0], -1.0, &mut neg);
        let highest = neg.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!((highest - 1.0).abs() < 0.01, "{highest}");
    }

    #[test]
    fn horizontal_lines_every_two_units_inside_a_square() {
        let mut out = Vec::new();
        let pl = PLine { angle: 0.0, base: [0.0, 0.0], offset: [0.0, 2.0], dashes: vec![] };
        line_segments(&[square(10.0)], [0.0, 0.0, 10.0, 10.0], &pl, &mut out, 1000).unwrap();
        // y = 0 lies on the border (half-open rule counts it once at most); 2, 4, 6, 8 are inside
        let inside: Vec<_> = out.iter().filter(|s| s[1] > 0.5 && s[1] < 9.5).collect();
        assert_eq!(inside.len(), 4, "{out:?}");
        for s in inside {
            assert!((s[0] - 0.0).abs() < 1e-9 && (s[2] - 10.0).abs() < 1e-9);
        }
    }

    #[test]
    fn dashes_are_cut_to_the_region() {
        let mut out = Vec::new();
        let pl = PLine { angle: 0.0, base: [0.0, 1.0], offset: [0.0, 100.0], dashes: vec![2.0, -1.0] };
        line_segments(&[square(10.0)], [0.0, 0.0, 10.0, 10.0], &pl, &mut out, 1000).unwrap();
        // 0..2, 3..5, 6..8, 9..10 on the line y = 1
        let on: Vec<_> = out.iter().filter(|s| (s[1] - 1.0).abs() < 1e-9).collect();
        assert_eq!(on.len(), 4, "{out:?}");
        assert!((on[3][0] - 9.0).abs() < 1e-9 && (on[3][2] - 10.0).abs() < 1e-9);
    }

    #[test]
    fn a_hole_interrupts_the_lines() {
        let mut out = Vec::new();
        let hole: Loop = vec![[4.0, 0.0], [6.0, 0.0], [6.0, 10.0], [4.0, 10.0]];
        let pl = PLine { angle: 0.0, base: [0.0, 5.0], offset: [0.0, 100.0], dashes: vec![] };
        line_segments(&[square(10.0), hole], [0.0, 0.0, 10.0, 10.0], &pl, &mut out, 1000).unwrap();
        let on: Vec<_> = out.iter().filter(|s| (s[1] - 5.0).abs() < 1e-9).collect();
        assert_eq!(on.len(), 2, "{out:?}");
    }

    #[test]
    fn a_pattern_too_dense_is_refused() {
        let mut out = Vec::new();
        let pl = PLine { angle: 0.0, base: [0.0, 0.0], offset: [0.0, 0.001], dashes: vec![] };
        assert!(line_segments(&[square(100.0)], [0.0, 0.0, 100.0, 100.0], &pl, &mut out, 1000).is_none());
    }

    #[test]
    fn spline_through_a_line_stays_on_it() {
        use acadrust::types::Vector3;
        let cps = [Vector3::new(0.0, 0.0, 1.0), Vector3::new(5.0, 5.0, 1.0), Vector3::new(10.0, 10.0, 1.0)];
        let pts = spline_points(2, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0], &cps, false, &[]);
        assert!(pts.len() > 10);
        assert!(pts.iter().all(|p| (p[0] - p[1]).abs() < 1e-9));
        assert!((pts[0][0]).abs() < 1e-9 && (pts[pts.len() - 1][0] - 10.0).abs() < 1e-9);
    }
}
