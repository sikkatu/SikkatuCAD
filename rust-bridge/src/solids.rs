// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Two bodies made of triangles: whether they run into each other, where, and how far one has to be moved to be free.
//!
//! Everything is read along one direction. Seen along it, a triangle of the one and a triangle of the other overlap in a
//! convex patch; over the patch the gap between their planes is linear, so its smallest and its largest value are found at
//! the corners. That span is the set of shifts along the direction at which the two triangles touch, and the spans of all
//! pairs together are the shifts at which the surfaces touch. Zero in the set: they touch as they are. The first shift out
//! of the set, with neither body inside the other, is the way out.
//!
//! A face that stands along the direction is seen as a line and has no patch. So a direction is always turned a little
//! ([`SKEW`]): such a face is then a sliver, and its span is as long as the face.

use std::collections::HashMap;

pub type P = [f64; 3];
pub type Tri = [P; 3];

/// How far a direction is turned aside. A metre of shift is off by a millimetre at the most.
const SKEW: f64 = 1e-3;
/// Spans nearer than this are one.
const JOIN: f64 = 1e-6;

pub fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn len(a: P) -> f64 {
    dot(a, a).sqrt()
}

pub fn unit(a: P) -> Option<P> {
    let l = len(a);
    (l > 1e-12).then(|| mul(a, 1.0 / l))
}

/// A box in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cube {
    pub lo: P,
    pub hi: P,
}

impl Cube {
    pub const EMPTY: Cube = Cube { lo: [f64::INFINITY; 3], hi: [f64::NEG_INFINITY; 3] };

    pub fn of(points: impl IntoIterator<Item = P>) -> Cube {
        points.into_iter().fold(Cube::EMPTY, |c, p| Cube { lo: [0, 1, 2].map(|k| c.lo[k].min(p[k])), hi: [0, 1, 2].map(|k| c.hi[k].max(p[k])) })
    }

    pub fn grown(self, by: f64) -> Cube {
        Cube { lo: self.lo.map(|x| x - by), hi: self.hi.map(|x| x + by) }
    }

    pub fn meets(&self, o: &Cube) -> bool {
        (0..3).all(|k| self.lo[k] <= o.hi[k] && o.lo[k] <= self.hi[k])
    }

    pub fn with(self, o: &Cube) -> Cube {
        Cube { lo: [0, 1, 2].map(|k| self.lo[k].min(o.lo[k])), hi: [0, 1, 2].map(|k| self.hi[k].max(o.hi[k])) }
    }

    /// What the box passes over when it is moved by `v`.
    pub fn swept(self, v: P) -> Cube {
        self.with(&Cube { lo: add(self.lo, v), hi: add(self.hi, v) })
    }

    pub fn middle(&self) -> P {
        mul(add(self.lo, self.hi), 0.5)
    }
}

/// A body in the world.
#[derive(Clone, Debug)]
pub struct Solid {
    pub tris: Vec<Tri>,
    pub cube: Cube,
    /// It has an inside.
    pub closed: bool,
}

/// Whether triangles leave no edge open: many programs write a solid pipe or a panel as loose faces, and it has an inside
/// all the same.
pub fn watertight(tris: &[Tri]) -> bool {
    let mut edges: HashMap<[[i64; 3]; 2], i32> = HashMap::with_capacity(tris.len() * 3 / 2);
    for t in tris {
        let k = t.map(|p| p.map(|x| (x * 1e5).round() as i64));
        for i in 0..3 {
            let (a, b) = (k[i], k[(i + 1) % 3]);
            if a != b {
                *edges.entry(if a < b { [a, b] } else { [b, a] }).or_default() += 1;
            }
        }
    }
    !edges.is_empty() && edges.values().all(|n| n % 2 == 0)
}

/// How two bodies meet as they stand.
#[derive(Clone, Debug)]
pub struct Contact {
    /// The middle of where the surfaces cross.
    pub at: P,
    /// Around all of it.
    pub cube: Cube,
}

/// The axes of a view along `d`.
struct Frame {
    u: P,
    v: P,
    d: P,
    /// Coordinates count from here: the triangles of a far site keep their digits.
    from: P,
}

/// A triangle as it is seen: its corners in the plane, how deep they are.
struct Seen {
    p: [[f64; 2]; 3],
    z: [f64; 3],
    lo: [f64; 2],
    hi: [f64; 2],
    near: f64,
    far: f64,
}

impl Frame {
    fn along(d: P, from: P) -> Frame {
        let d = unit(d).unwrap_or([0.0, 0.0, 1.0]);
        let side = if d[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let u = unit(cross(d, side)).unwrap_or([1.0, 0.0, 0.0]);
        let v = cross(d, u);
        // turned by an odd bit to each side, so that no face of a building stands along it
        let d = unit(add(d, add(mul(u, SKEW * 0.7937), mul(v, SKEW * 0.6083)))).unwrap_or(d);
        let u = unit(sub(u, mul(d, dot(u, d)))).unwrap_or(u);
        Frame { u, v: cross(d, u), d, from }
    }

    /// `None` for a triangle that has no area as it is seen.
    fn see(&self, t: &Tri) -> Option<Seen> {
        let q = t.map(|p| sub(p, self.from));
        let mut p = q.map(|q| [dot(q, self.u), dot(q, self.v)]);
        let mut z = q.map(|q| dot(q, self.d));
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.abs() < 1e-14 {
            return None;
        }
        if area < 0.0 {
            p.swap(1, 2);
            z.swap(1, 2);
        }
        let lo = [0, 1].map(|k| p[0][k].min(p[1][k]).min(p[2][k]));
        let hi = [0, 1].map(|k| p[0][k].max(p[1][k]).max(p[2][k]));
        Some(Seen { p, z, lo, hi, near: z[0].min(z[1]).min(z[2]), far: z[0].max(z[1]).max(z[2]) })
    }
}

impl Seen {
    /// How deep the plane of the triangle is at a point of the view.
    fn depth(&self, q: [f64; 2]) -> f64 {
        let e = |a: usize, b: usize| (self.p[b][0] - self.p[a][0]) * (q[1] - self.p[a][1]) - (self.p[b][1] - self.p[a][1]) * (q[0] - self.p[a][0]);
        let (w0, w1, w2) = (e(1, 2), e(2, 0), e(0, 1));
        (w0 * self.z[0] + w1 * self.z[1] + w2 * self.z[2]) / (w0 + w1 + w2)
    }

    fn holds(&self, q: [f64; 2]) -> bool {
        (0..3).all(|a| {
            let b = (a + 1) % 3;
            (self.p[b][0] - self.p[a][0]) * (q[1] - self.p[a][1]) - (self.p[b][1] - self.p[a][1]) * (q[0] - self.p[a][0]) >= 0.0
        })
    }
}

/// The patch where two seen triangles overlap; calls `corner` with each corner of it.
fn patch(a: &Seen, b: &Seen, out: &mut Vec<[f64; 2]>) {
    out.clear();
    if (0..2).any(|k| a.lo[k] >= b.hi[k] || b.lo[k] >= a.hi[k]) {
        return;
    }
    out.extend(a.p);
    let mut next = Vec::with_capacity(8);
    for i in 0..3 {
        let (s, e) = (b.p[i], b.p[(i + 1) % 3]);
        let side = |q: [f64; 2]| (e[0] - s[0]) * (q[1] - s[1]) - (e[1] - s[1]) * (q[0] - s[0]);
        next.clear();
        for k in 0..out.len() {
            let (p, q) = (out[k], out[(k + 1) % out.len()]);
            let (dp, dq) = (side(p), side(q));
            if dp >= 0.0 {
                next.push(p);
            }
            if (dp > 0.0 && dq < 0.0) || (dp < 0.0 && dq > 0.0) {
                let t = dp / (dp - dq);
                next.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        std::mem::swap(out, &mut next);
        if out.len() < 3 {
            out.clear();
            return;
        }
    }
}

/// The triangles that reach into a box.
pub fn within(s: &Solid, c: &Cube) -> Vec<Tri> {
    s.tris.iter().filter(|t| (0..3).all(|k| t[0][k].min(t[1][k]).min(t[2][k]) <= c.hi[k] && t[0][k].max(t[1][k]).max(t[2][k]) >= c.lo[k])).copied().collect()
}

/// Goes over the pairs of triangles that are over each other in a view and calls `f` with both and the patch.
fn pairs(frame: &Frame, a: &[Tri], b: &[Tri], reach: (f64, f64), mut f: impl FnMut(&Seen, &Seen, &[[f64; 2]])) {
    let mut a: Vec<Seen> = a.iter().filter_map(|t| frame.see(t)).collect();
    let b: Vec<Seen> = b.iter().filter_map(|t| frame.see(t)).collect();
    a.sort_by(|x, y| x.lo[0].total_cmp(&y.lo[0]));
    let widest = a.iter().fold(0.0f64, |m, t| m.max(t.hi[0] - t.lo[0]));
    let mut patch_of = Vec::with_capacity(8);
    for y in &b {
        let first = a.partition_point(|x| x.lo[0] < y.lo[0] - widest);
        for x in a[first..].iter().take_while(|x| x.lo[0] < y.hi[0]) {
            // the span lies between these two
            if y.far - x.near < reach.0 || y.near - x.far > reach.1 {
                continue;
            }
            patch(x, y, &mut patch_of);
            if !patch_of.is_empty() {
                f(x, y, &patch_of);
            }
        }
    }
}

/// Where the surfaces of two bodies cross as they stand; `None` when they do not.
pub fn contact(a: &Solid, b: &Solid) -> Option<Contact> {
    if !a.cube.meets(&b.cube) {
        return None;
    }
    let shared = Cube { lo: [0, 1, 2].map(|k| a.cube.lo[k].max(b.cube.lo[k])), hi: [0, 1, 2].map(|k| a.cube.hi[k].min(b.cube.hi[k])) }.grown(1e-9);
    let (ta, tb) = (within(a, &shared), within(b, &shared));
    let frame = Frame::along([0.2673, 0.5345, 0.8018], shared.middle());
    let mut seen: Vec<P> = Vec::new();
    pairs(&frame, &ta, &tb, (0.0, 0.0), |x, y, patch| {
        let gap: Vec<f64> = patch.iter().map(|q| y.depth(*q) - x.depth(*q)).collect();
        for i in 0..patch.len() {
            let j = (i + 1) % patch.len();
            if (gap[i] <= 0.0 && gap[j] > 0.0) || (gap[i] > 0.0 && gap[j] <= 0.0) {
                let t = gap[i] / (gap[i] - gap[j]);
                let q = [0, 1].map(|k| patch[i][k] + (patch[j][k] - patch[i][k]) * t);
                seen.push(add(frame.from, add(add(mul(frame.u, q[0]), mul(frame.v, q[1])), mul(frame.d, x.depth(q)))));
            }
        }
    });
    if seen.is_empty() {
        return None;
    }
    let cube = Cube::of(seen.iter().copied());
    Some(Contact { at: cube.middle(), cube })
}

/// Whether a point is inside a body: the surfaces before it, seen along one direction, are odd in number.
pub fn inside(p: P, s: &Solid) -> bool {
    if !s.closed || (0..3).any(|k| p[k] < s.cube.lo[k] || p[k] > s.cube.hi[k]) {
        return false;
    }
    let frame = Frame::along([0.2113, 0.3917, 0.8955], p);
    s.tris.iter().filter_map(|t| frame.see(t)).filter(|t| t.far > 0.0 && t.holds([0.0, 0.0]) && t.depth([0.0, 0.0]) > 0.0).count() % 2 == 1
}

/// Whether one of two bodies whose surfaces do not cross is inside the other. Faces of the two may lie in one plane, where
/// a point is neither in nor out: points all over the body are asked, and most of them decide.
pub fn holds(a: &Solid, b: &Solid, shift: P) -> bool {
    let within = |s: &Solid, v: P, o: &Solid| {
        let few = s.tris.iter().step_by(s.tris.len().div_ceil(15).max(1));
        o.closed && few.map(|t| if inside(add(mul(add(add(t[0], t[1]), t[2]), 1.0 / 3.0), v), o) { 1 } else { -1 }).sum::<i32>() > 0
    };
    let box_in = |x: &Cube, y: &Cube| (0..3).all(|k| x.lo[k] >= y.lo[k] - 1e-3 && x.hi[k] <= y.hi[k] + 1e-3);
    let moved = Cube { lo: add(a.cube.lo, shift), hi: add(a.cube.hi, shift) };
    (box_in(&moved, &b.cube) && within(a, shift, b)) || (box_in(&b.cube, &moved) && within(b, mul(shift, -1.0), a))
}

/// The shifts of `a` along `d`, from 0 to `reach`, at which its surface touches that of `b`: spans in order, apart.
pub fn spans(a: &Solid, b: &Solid, d: P, reach: f64) -> Vec<(f64, f64)> {
    let Some(d) = unit(d) else { return Vec::new() };
    let way = a.cube.swept(mul(d, reach)).grown(reach * SKEW * 2.0 + 1e-6);
    if !way.meets(&b.cube) {
        return Vec::new();
    }
    let tb = within(b, &way);
    let ta = within(a, &b.cube.swept(mul(d, -reach)).grown(reach * SKEW * 2.0 + 1e-6));
    let frame = Frame::along(d, a.cube.middle());
    let mut out: Vec<(f64, f64)> = Vec::new();
    pairs(&frame, &ta, &tb, (0.0, reach), |x, y, patch| {
        let (lo, hi) = patch.iter().map(|q| y.depth(*q) - x.depth(*q)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), g| (l.min(g), h.max(g)));
        if hi >= 0.0 && lo <= reach {
            out.push((lo, hi));
        }
    });
    joined(out)
}

/// Spans in order, those that meet as one.
pub fn joined(mut all: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for s in all {
        match out.last_mut() {
            Some(l) if s.0 <= l.1 + JOIN => l.1 = l.1.max(s.1),
            _ => out.push(s),
        }
    }
    out
}

/// The spans of [`spans`] with the shifts between them at which the one body is inside the other.
pub fn taken(a: &Solid, b: &Solid, d: P, reach: f64) -> Vec<(f64, f64)> {
    let Some(d) = unit(d) else { return Vec::new() };
    let all = spans(a, b, d, reach);
    if !a.closed && !b.closed {
        return all;
    }
    let mut inner = Vec::new();
    let mut from = 0.0;
    for (lo, hi) in all.iter().copied().chain([(reach, reach)]) {
        if lo - from > JOIN && holds(a, b, mul(d, (from + lo) / 2.0)) {
            inner.push((from, lo));
        }
        from = f64::max(from, hi);
    }
    joined([all, inner].concat())
}

/// Whether two bodies that touch are only side by side: a shift of `by` along one of `ways` parts them.
pub fn only_touch(a: &Solid, b: &Solid, ways: &[P], by: f64) -> bool {
    ways.iter().any(|d| {
        let all = taken(a, b, *d, by);
        // free somewhere up to the shift: the spans from zero on end before it
        all.first().is_none_or(|s| s.0 > JOIN || s.1 < by - JOIN)
    })
}

/// The ways in which a body lies: where its faces look, the largest first, no two alike.
pub fn facings(tris: &[Tri], most: usize) -> Vec<P> {
    let mut all: Vec<(P, f64)> = Vec::new();
    for t in tris {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let Some(u) = unit(n) else { continue };
        match all.iter().position(|(x, _)| dot(*x, u).abs() > 0.9962) {
            Some(i) => all[i].1 += len(n),
            None if all.len() < 64 => all.push((u, len(n))),
            None => {}
        }
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.into_iter().take(most).map(|x| x.0).collect()
}

/// The direction along which a bar, a pipe or a beam runs: the one that its faces look at the least.
pub fn along(tris: &[Tri]) -> Option<P> {
    let mut m = [[0.0; 3]; 3];
    for t in tris {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let l = len(n);
        if l < 1e-14 {
            continue;
        }
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += n[i] * n[j] / l;
            }
        }
    }
    let (values, axes) = axes_of(m);
    let k = (0..3).min_by(|a, b| values[*a].total_cmp(&values[*b]))?;
    // a cube looks everywhere alike
    let other = (0..3).filter(|i| *i != k).map(|i| values[i]).fold(f64::INFINITY, f64::min);
    (other > 0.0 && values[k] < other * 0.98).then_some(axes[k])
}

/// The values and the axes of a symmetric matrix, by turning it (Jacobi).
fn axes_of(mut m: [[f64; 3]; 3]) -> ([f64; 3], [P; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..24 {
        let (p, q) = [(0, 1), (0, 2), (1, 2)].into_iter().max_by(|a, b| m[a.0][a.1].abs().total_cmp(&m[b.0][b.1].abs())).expect("there are three");
        if m[p][q].abs() < 1e-15 * (m[0][0].abs() + m[1][1].abs() + m[2][2].abs()) {
            break;
        }
        let t = 0.5 * (2.0 * m[p][q]).atan2(m[q][q] - m[p][p]);
        let (s, c) = t.sin_cos();
        for k in 0..3 {
            let (a, b) = (m[k][p], m[k][q]);
            (m[k][p], m[k][q]) = (c * a - s * b, s * a + c * b);
        }
        for k in 0..3 {
            let (a, b) = (m[p][k], m[q][k]);
            (m[p][k], m[q][k]) = (c * a - s * b, s * a + c * b);
        }
        for row in &mut v {
            let (a, b) = (row[p], row[q]);
            (row[p], row[q]) = (c * a - s * b, s * a + c * b);
        }
    }
    ([m[0][0], m[1][1], m[2][2]], [0, 1, 2].map(|k| [v[0][k], v[1][k], v[2][k]]))
}

/// From where to where a body reaches along a direction.
pub fn reach_of(tris: &[Tri], d: P) -> (f64, f64) {
    tris.iter().flatten().map(|p| dot(*p, d)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)))
}

/// The distance of two bodies that do not touch, and the points that are nearest; `None` when it is more than `limit`.
pub fn gap(a: &Solid, b: &Solid, limit: f64) -> Option<(f64, P, P)> {
    if !a.cube.grown(limit).meets(&b.cube) {
        return None;
    }
    let (ta, tb) = (within(a, &b.cube.grown(limit)), within(b, &a.cube.grown(limit)));
    let mut best: Option<(f64, P, P)> = None;
    let mut most = limit;
    let cubes: Vec<Cube> = tb.iter().map(|t| Cube::of(*t)).collect();
    for x in &ta {
        let cx = Cube::of(*x);
        for (y, cy) in tb.iter().zip(&cubes) {
            if !cx.grown(most).meets(cy) {
                continue;
            }
            let mut found = |p: P, q: P| {
                let d = len(sub(p, q));
                if d <= most {
                    (most, best) = (d, Some((d, p, q)));
                }
            };
            x.iter().for_each(|p| found(*p, on_triangle(*p, y)));
            y.iter().for_each(|q| found(on_triangle(*q, x), *q));
            for i in 0..3 {
                for j in 0..3 {
                    let (p, q) = nearest_of_edges(x[i], x[(i + 1) % 3], y[j], y[(j + 1) % 3]);
                    found(p, q);
                }
            }
        }
    }
    best
}

/// The point of a triangle that is nearest to `p`.
fn on_triangle(p: P, t: &Tri) -> P {
    let (ab, ac, ap) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(p, t[0]));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return t[0];
    }
    let bp = sub(p, t[1]);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return t[1];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(t[0], mul(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, t[2]);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return t[2];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(t[0], mul(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return add(t[1], mul(sub(t[2], t[1]), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let k = 1.0 / (va + vb + vc);
    add(t[0], add(mul(ab, vb * k), mul(ac, vc * k)))
}

fn nearest_of_edges(a: P, b: P, c: P, d: P) -> (P, P) {
    let (u, v, w) = (sub(b, a), sub(d, c), sub(a, c));
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let den = uu * vv - uv * uv;
    let mut s = if den > 1e-18 { ((uv * vw - vv * uw) / den).clamp(0.0, 1.0) } else { 0.0 };
    let t = if vv > 0.0 { ((uv * s + vw) / vv).clamp(0.0, 1.0) } else { 0.0 };
    if uu > 0.0 {
        s = ((uv * t - uw) / uu).clamp(0.0, 1.0);
    }
    (add(a, mul(u, s)), add(c, mul(v, t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(tris: Vec<Tri>) -> Solid {
        Solid { cube: Cube::of(tris.iter().flatten().copied()), tris, closed: true }
    }

    fn cuboid(lo: P, hi: P) -> Solid {
        let p = |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] });
        let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        solid(faces.iter().flat_map(|f| [[p(f[0]), p(f[1]), p(f[2])], [p(f[0]), p(f[2]), p(f[3])]]).collect())
    }

    /// A round bar along `d` from `from`.
    fn bar(from: P, d: P, r: f64) -> Solid {
        let n = 24;
        let u = unit(cross(d, [0.3, 0.2, 0.9])).unwrap();
        let v = unit(cross(d, u)).unwrap();
        let at = |i: usize, far: bool| {
            let t = (i % n) as f64 / n as f64 * std::f64::consts::TAU;
            let p = add(from, add(mul(u, r * t.cos()), mul(v, r * t.sin())));
            if far { add(p, d) } else { p }
        };
        solid((0..n).flat_map(|i| [[at(i, false), at(i + 1, false), at(i + 1, true)], [at(i, false), at(i + 1, true), at(i, true)], [from, at(i + 1, false), at(i, false)], [add(from, d), at(i, true), at(i + 1, true)]]).collect())
    }

    /// The first shift that is free.
    fn out(a: &Solid, b: &Solid, d: P) -> f64 {
        let t = taken(a, b, d, 5.0);
        t.first().filter(|s| s.0 <= JOIN).map_or(0.0, |s| s.1)
    }

    const FAR: P = [83_000.0, 446_000.0, 12.0];

    #[test]
    fn a_pipe_through_a_beam() {
        // a beam 200 x 400 along y, a pipe across it 100 mm under its top; far from the origin as a real site is
        let beam = cuboid(add(FAR, [0.0, 0.0, 0.0]), add(FAR, [0.2, 6.0, 0.4]));
        let pipe = bar(add(FAR, [-2.0, 3.0, 0.3]), [4.0, 0.0, 0.0], 0.05);
        let c = contact(&pipe, &beam).unwrap();
        assert!(len(sub(c.at, add(FAR, [0.1, 3.0, 0.3]))) < 1e-3, "{c:?}");
        assert!((c.cube.hi[2] - c.cube.lo[2] - 0.1).abs() < 2e-3, "{c:?}");
        for (d, by) in [([0.0, 0.0, 1.0], 0.15), ([0.0, 0.0, -1.0], 0.35), ([0.0, 1.0, 0.0], 3.05), ([1.0, 0.0, 0.0], 2.2)] {
            assert!((out(&pipe, &beam, d) - by).abs() < 5e-3, "{d:?}: {} and not {by}", out(&pipe, &beam, d));
        }
        assert!(!only_touch(&pipe, &beam, &facings(&beam.tris, 6), 0.005));
        // the same the other way round
        assert!((out(&beam, &pipe, [0.0, 0.0, -1.0]) - 0.15).abs() < 5e-3);
    }

    #[test]
    fn a_pipe_on_a_beam_only_touches_it() {
        let beam = cuboid([0.0; 3], [0.2, 6.0, 0.4]);
        let ways = facings(&beam.tris, 6);
        for (sunk, clash) in [(0.0, false), (0.003, false), (0.02, true)] {
            let pipe = bar([-2.0, 3.0, 0.45 - sunk], [4.0, 0.0, 0.0], 0.05);
            let meets = contact(&pipe, &beam).is_some() || holds(&pipe, &beam, [0.0; 3]);
            let ways: Vec<P> = ways.iter().flat_map(|d| [*d, mul(*d, -1.0)]).collect();
            assert_eq!(meets && !only_touch(&pipe, &beam, &ways, 0.005), clash, "{sunk}");
        }
    }

    #[test]
    fn a_web_of_a_few_millimetres_is_met() {
        // a web of 6 mm is thinner than any tolerance, and a pipe through it is through a beam
        let web = cuboid([0.0, 0.0, 0.0], [0.006, 6.0, 0.4]);
        let pipe = bar([-2.0, 3.0, 0.2], [4.0, 0.0, 0.0], 0.05);
        let ways: Vec<P> = facings(&web.tris, 6).iter().flat_map(|d| [*d, mul(*d, -1.0)]).collect();
        assert!(contact(&pipe, &web).is_some() && !only_touch(&pipe, &web, &ways, 0.01));
    }

    #[test]
    fn a_panel_let_into_a_wall_is_in_it() {
        // flush with the face of the wall: no surface goes through another, and a push into the wall frees nothing
        let wall = cuboid([0.0; 3], [8.0, 0.4, 3.0]);
        let mut panel = cuboid([1.0, 0.25, 1.0], [1.5, 0.4, 2.2]);
        panel.closed = false;
        let ways: Vec<P> = facings(&wall.tris, 6).iter().flat_map(|d| [*d, mul(*d, -1.0)]).collect();
        assert!(!only_touch(&panel, &wall, &ways, 0.005));
        assert!(watertight(&wall.tris) && watertight(&panel.tris) && !watertight(&wall.tris[1..]));
        // the same panel hung on the wall
        let hung = cuboid([1.0, 0.4, 1.0], [1.5, 0.55, 2.2]);
        assert!(only_touch(&hung, &wall, &ways, 0.005));
    }

    #[test]
    fn what_is_inside_and_what_is_beside() {
        let column = cuboid([0.0; 3], [0.4, 0.4, 3.0]);
        let small = cuboid([0.1, 0.1, 1.0], [0.2, 0.2, 1.1]);
        assert!(contact(&small, &column).is_none() && holds(&small, &column, [0.0; 3]) && holds(&column, &small, [0.0; 3]));
        // the way out goes through the surface
        assert!((out(&small, &column, [-1.0, 0.0, 0.0]) - 0.2).abs() < 2e-3);
        let beside = cuboid([0.45, 0.1, 1.0], [0.6, 0.2, 1.1]);
        assert!(contact(&beside, &column).is_none() && !holds(&beside, &column, [0.0; 3]));
        let (d, p, q) = gap(&beside, &column, 0.1).unwrap();
        assert!((d - 0.05).abs() < 1e-9 && (p[0] - 0.45).abs() < 1e-9 && (q[0] - 0.4).abs() < 1e-9, "{d} {p:?} {q:?}");
        assert!(gap(&beside, &column, 0.04).is_none());
    }

    #[test]
    fn between_the_flanges_there_is_room() {
        // an I-beam along y as three plates, a pipe along it beside the web
        let plates = [([0.0, 0.0, 0.0], [0.2, 6.0, 0.015]), ([0.097, 0.0, 0.015], [0.103, 6.0, 0.385]), ([0.0, 0.0, 0.385], [0.2, 6.0, 0.4])];
        let beam = solid(plates.iter().flat_map(|(a, b)| cuboid(*a, *b).tris).collect());
        let pipe = bar([0.05, 1.0, 0.2], [0.0, 4.0, 0.0], 0.03);
        assert!(contact(&pipe, &beam).is_none());
        // up: into the flange after 155 mm, out of it after 230
        let up = taken(&pipe, &beam, [0.0, 0.0, 1.0], 1.0);
        assert_eq!(up.len(), 1, "{up:?}");
        assert!((up[0].0 - 0.155).abs() < 6e-3 && (up[0].1 - 0.23).abs() < 6e-3, "{up:?}");
        assert!(along(&beam.tris).is_some_and(|d| d[1].abs() > 0.999));
        assert!(along(&pipe.tris).is_some_and(|d| d[1].abs() > 0.999));
        assert!(along(&cuboid([0.0; 3], [1.0; 3]).tris).is_none());
    }
}
