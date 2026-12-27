// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The concrete that bars are laid in, as a plan: the body of an element cut at the height of the bars. The outline may have
//! any shape. Where a bar may lie, and from where to where, is told exactly: everything nearer to an edge than the concrete
//! over the bar is taken away from its line.
use crate::solids::{dot, mul, sub, P};

pub(super) type P2 = [f64; 2];

/// Ends of lines nearer than this are one point.
const ONE: f64 = 2e-5;
const FLAT: f64 = 1e-9;
/// Slabs that are drawn no further apart than this touch.
const SEAM: f64 = 3e-3;

/// A frame in the world: where it is and its three ways, square to one another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub o: P,
    pub u: P,
    pub v: P,
    pub n: P,
}

impl Frame {
    pub fn to(&self, p: P) -> P {
        let w = sub(p, self.o);
        [dot(w, self.u), dot(w, self.v), dot(w, self.n)]
    }

    pub fn from(&self, p: P) -> P {
        [0, 1, 2].map(|k| self.o[k] + self.u[k] * p[0] + self.v[k] * p[1] + self.n[k] * p[2])
    }
}

/// An edge of a region: the concrete is on its left.
#[derive(Clone, Copy, Debug)]
pub(super) struct Edge {
    pub a: P2,
    pub b: P2,
    /// Whether it is an edge of a hole.
    pub hole: bool,
}

impl Edge {
    pub fn long(&self) -> f64 {
        let (x, y) = (self.b[0] - self.a[0], self.b[1] - self.a[1]);
        (x * x + y * y).sqrt()
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Region {
    /// Outlines, counter-clockwise, and holes, clockwise.
    pub loops: Vec<Vec<P2>>,
    pub holes: Vec<bool>,
    /// Holes that bars go round without being cut: the box of each.
    pub small: Vec<[P2; 2]>,
}

fn area(l: &[P2]) -> f64 {
    (0..l.len()).map(|i| { let (p, q) = (l[i], l[(i + 1) % l.len()]); p[0] * q[1] - q[0] * p[1] }).sum::<f64>() / 2.0
}

fn box_of(l: &[P2]) -> [P2; 2] {
    l.iter().fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |b, p| [[b[0][0].min(p[0]), b[0][1].min(p[1])], [b[1][0].max(p[0]), b[1][1].max(p[1])]])
}

/// Whether a point is inside a loop.
fn in_loop(l: &[P2], p: P2) -> bool {
    let mut odd = false;
    for i in 0..l.len() {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
            odd = !odd;
        }
    }
    odd
}

/// What a plane cuts out of a body: the triangles in the frame, cut at the height `h`.
pub(super) fn slice(tris: &[[P; 3]], f: &Frame, h: f64) -> Vec<[P2; 2]> {
    let mut out = Vec::new();
    for t in tris {
        let q = t.map(|p| f.to(p));
        // a corner that lies in the plane counts as over it: no edge is met twice
        let up = q.map(|p| p[2] >= h);
        if up[0] == up[1] && up[1] == up[2] {
            continue;
        }
        let mut ends: Vec<P2> = Vec::with_capacity(2);
        for i in 0..3 {
            let (a, b) = (q[i], q[(i + 1) % 3]);
            if up[i] != up[(i + 1) % 3] {
                // the same way round for both triangles of an edge, so that they give the same point
                let (a, b) = if (a[2], a[0], a[1]) < (b[2], b[0], b[1]) { (a, b) } else { (b, a) };
                let s = (h - a[2]) / (b[2] - a[2]);
                ends.push([a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s]);
            }
        }
        if let [a, b] = ends[..] {
            if (a[0] - b[0]).abs() > FLAT || (a[1] - b[1]).abs() > FLAT {
                out.push([a, b]);
            }
        }
    }
    out
}

impl Region {
    /// The region round which these lines go. Holes no larger than `least` either way are kept apart. Nothing for lines that do
    /// not close.
    pub fn of(lines: &[[P2; 2]], least: f64) -> Option<Region> {
        let mut loops: Vec<Vec<P2>> = Vec::new();
        let near = |a: P2, b: P2| (a[0] - b[0]).abs() < ONE && (a[1] - b[1]).abs() < ONE;
        // a line as short as that is a point: a cut right beside a corner of a triangle
        let lines: Vec<[P2; 2]> = lines.iter().filter(|l| !near(l[0], l[1])).copied().collect();
        let lines = &lines[..];
        // the ends by where they are across, to find the next line of a loop
        let mut ends: Vec<(f64, usize, usize)> = lines.iter().enumerate().flat_map(|(i, l)| [(l[0][0], i, 0), (l[1][0], i, 1)]).collect();
        ends.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut used = vec![false; lines.len()];
        for first in 0..lines.len() {
            if used[first] {
                continue;
            }
            used[first] = true;
            let mut l = vec![lines[first][0], lines[first][1]];
            while !near(l[0], l[l.len() - 1]) || l.len() < 3 {
                let at = l[l.len() - 1];
                let from = ends.partition_point(|e| e.0 < at[0] - ONE);
                let next = ends[from..].iter().take_while(|e| e.0 <= at[0] + ONE).find(|e| !used[e.1] && near(lines[e.1][e.2], at)).copied()?;
                used[next.1] = true;
                l.push(lines[next.1][1 - next.2]);
            }
            l.pop();
            let l = straight(l);
            if l.len() > 2 && area(&l).abs() > 1e-6 {
                loops.push(l);
            }
        }
        if loops.is_empty() {
            return None;
        }
        // of loops in one another every second one is a hole
        let mut out = Region::default();
        for i in 0..loops.len() {
            let deep = (0..loops.len()).filter(|j| *j != i && in_loop(&loops[*j], inner_point(&loops[i]))).count();
            let hole = deep % 2 == 1;
            let b = box_of(&loops[i]);
            if hole && b[1][0] - b[0][0] < least + 1e-6 && b[1][1] - b[0][1] < least + 1e-6 {
                out.small.push(b);
                continue;
            }
            let mut l = loops[i].clone();
            if (area(&l) > 0.0) == hole {
                l.reverse();
            }
            out.loops.push(l);
            out.holes.push(hole);
        }
        // the same region has the same order of its loops, whatever order the triangles came in
        let mut order: Vec<usize> = (0..out.loops.len()).collect();
        let key = |i: usize| box_of(&out.loops[i]);
        order.sort_by(|a, b| { let (x, y) = (key(*a), key(*b)); out.holes[*a].cmp(&out.holes[*b]).then(x[0][0].total_cmp(&y[0][0])).then(x[0][1].total_cmp(&y[0][1])) });
        let (loops, holes) = (order.iter().map(|i| first_corner(&out.loops[*i])).collect(), order.iter().map(|i| out.holes[*i]).collect());
        out.small.sort_by(|a, b| a[0][0].total_cmp(&b[0][0]).then(a[0][1].total_cmp(&b[0][1])));
        Some(Region { loops, holes, small: out.small })
    }

    /// Regions that lie side by side as one: the edges between them go. Nothing when they do not touch, or what is left does not
    /// close.
    pub fn joined(parts: &[Region]) -> Option<Region> {
        if let [one] = parts {
            return Some(one.clone());
        }
        let mut lines: Vec<[P2; 2]> = parts.iter().flat_map(|r| r.edges().into_iter().map(|e| [e.a, e.b])).collect();
        let before = lines.len();
        let mut met = false;
        let mut i = 0;
        while i < lines.len() {
            let mut j = i + 1;
            while j < lines.len() {
                match apart(lines[i], lines[j]) {
                    Some((mut a, b)) => {
                        met = true;
                        // what is left of the second one goes to the end, and is looked at with the others
                        lines.remove(j);
                        lines.extend(b);
                        match a.pop() {
                            Some(first) => {
                                lines[i] = first;
                                lines.extend(a);
                                j = i + 1;
                            }
                            None => {
                                lines.remove(i);
                                j = i + 1;
                                if i >= lines.len() {
                                    break;
                                }
                            }
                        }
                    }
                    None => j += 1,
                }
                if lines.len() > 4 * before + 64 {
                    return None;
                }
            }
            i += 1;
        }
        if !met {
            return None;
        }
        // corners of neighbours that are drawn a hair apart are one corner
        let mut known: Vec<P2> = Vec::new();
        let mut one = |p: P2| match known.iter().find(|q| (q[0] - p[0]).abs() < SEAM && (q[1] - p[1]).abs() < SEAM) {
            Some(q) => *q,
            None => {
                known.push(p);
                p
            }
        };
        let lines: Vec<[P2; 2]> = lines.into_iter().map(|[a, b]| [one(a), one(b)]).filter(|[a, b]| a != b).collect();
        let mut out = Region::of(&lines, 0.0)?;
        out.small = parts.iter().flat_map(|r| r.small.iter().copied()).collect();
        Some(out)
    }

    pub fn bounds(&self) -> [P2; 2] {
        self.loops.iter().map(|l| box_of(l)).fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |b, p| [[b[0][0].min(p[0][0]), b[0][1].min(p[0][1])], [b[1][0].max(p[1][0]), b[1][1].max(p[1][1])]])
    }

    #[cfg(test)]
    pub fn area(&self) -> f64 {
        self.loops.iter().map(|l| area(l)).sum()
    }

    /// The region with its two ways changed for one another.
    pub fn turned(&self) -> Region {
        let swap = |p: &P2| [p[1], p[0]];
        Region {
            loops: self.loops.iter().map(|l| l.iter().rev().map(swap).collect()).collect(),
            holes: self.holes.clone(),
            small: self.small.iter().map(|b| [swap(&b[0]), swap(&b[1])]).collect(),
        }
    }

    pub fn edges(&self) -> Vec<Edge> {
        let mut out = Vec::new();
        for (of, l) in self.loops.iter().enumerate() {
            out.extend((0..l.len()).map(|i| Edge { a: l[i], b: l[(i + 1) % l.len()], hole: self.holes[of] }));
        }
        out
    }

    #[cfg(test)]
    pub fn holds(&self, p: P2) -> bool {
        self.loops.iter().filter(|l| in_loop(l, p)).count() % 2 == 1
    }

    /// Where a bar along the first way may lie at `at` across it: `side` is how far its middle stays from an edge beside it,
    /// `end` how far its end stays from an edge that it comes up to.
    pub fn runs(&self, at: f64, side: f64, end: f64) -> Vec<[f64; 2]> {
        let mut cross: Vec<f64> = Vec::new();
        let edges = self.edges();
        for e in &edges {
            if (e.a[1] > at) != (e.b[1] > at) {
                cross.push(e.a[0] + (e.b[0] - e.a[0]) * (at - e.a[1]) / (e.b[1] - e.a[1]));
            }
        }
        cross.sort_by(f64::total_cmp);
        let mut runs: Vec<[f64; 2]> = cross.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        for e in &edges {
            let d = [e.b[0] - e.a[0], e.b[1] - e.a[1]];
            let c = if d[0].abs() < 0.02 * e.long() { end } else { side };
            let Some([lo, hi]) = near_line(e, at, c - FLAT) else { continue };
            runs = runs.into_iter().flat_map(|[a, b]| [[a, b.min(lo)], [a.max(hi), b]]).filter(|r| r[1] - r[0] > FLAT).collect();
        }
        runs
    }
}

/// Two lines that go along one another the opposite way, without the part that they have in common; nothing for any others.
fn apart(a: [P2; 2], b: [P2; 2]) -> Option<(Vec<[P2; 2]>, Vec<[P2; 2]>)> {
    let d = [a[1][0] - a[0][0], a[1][1] - a[0][1]];
    let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if l < SEAM {
        return None;
    }
    let u = [d[0] / l, d[1] / l];
    let along = |p: P2| (p[0] - a[0][0]) * u[0] + (p[1] - a[0][1]) * u[1];
    let off = |p: P2| (p[1] - a[0][1]) * u[0] - (p[0] - a[0][0]) * u[1];
    let (s, t) = (along(b[0]), along(b[1]));
    if off(b[0]).abs() > SEAM || off(b[1]).abs() > SEAM || s <= t {
        return None;
    }
    let (from, to) = (t.max(0.0), s.min(l));
    if to - from < SEAM {
        return None;
    }
    let on = |x: f64| [a[0][0] + u[0] * x, a[0][1] + u[1] * x];
    let keep = |list: Vec<[P2; 2]>| list.into_iter().filter(|[p, q]| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() > SEAM).collect();
    Some((keep(vec![[a[0], on(from)], [on(to), a[1]]]), keep(vec![[b[0], on(to)], [on(from), b[1]]])))
}

/// The part of the line at `at` that is nearer than `c` to an edge.
fn near_line(e: &Edge, at: f64, c: f64) -> Option<[f64; 2]> {
    let mut out = [f64::INFINITY, f64::NEG_INFINITY];
    let mut take = |x: f64| out = [out[0].min(x), out[1].max(x)];
    for p in [e.a, e.b] {
        let h = at - p[1];
        if h.abs() < c {
            let w = (c * c - h * h).sqrt();
            take(p[0] - w);
            take(p[0] + w);
        }
    }
    let l = e.long();
    if l > FLAT {
        let n = [-(e.b[1] - e.a[1]) / l * c, (e.b[0] - e.a[0]) / l * c];
        let k = [[e.a[0] + n[0], e.a[1] + n[1]], [e.b[0] + n[0], e.b[1] + n[1]], [e.b[0] - n[0], e.b[1] - n[1]], [e.a[0] - n[0], e.a[1] - n[1]]];
        for i in 0..4 {
            let (p, q) = (k[i], k[(i + 1) % 4]);
            if (p[1] > at) != (q[1] > at) {
                take(p[0] + (q[0] - p[0]) * (at - p[1]) / (q[1] - p[1]));
            }
        }
    }
    (out[1] > out[0]).then_some(out)
}

/// A loop without the points that lie on its straight parts.
fn straight(l: Vec<P2>) -> Vec<P2> {
    let mut l = l;
    loop {
        let n = l.len();
        if n < 4 {
            return l;
        }
        let gone = (0..n).find(|i| {
            let (a, b, c) = (l[(i + n - 1) % n], l[*i], l[(i + 1) % n]);
            let (p, q) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
            let (x, y) = ((p[0] * p[0] + p[1] * p[1]).sqrt(), (q[0] * q[0] + q[1] * q[1]).sqrt());
            x < ONE || y < ONE || ((p[0] * q[1] - p[1] * q[0]).abs() < 1e-5 * x.min(y).max(ONE) * x.max(y) && p[0] * q[0] + p[1] * q[1] > 0.0)
        });
        match gone {
            Some(i) => {
                l.remove(i);
            }
            None => return l,
        }
    }
}

/// A loop from its lowest corner on, so that it begins at the same place whichever line was found first.
fn first_corner(l: &[P2]) -> Vec<P2> {
    let i = (0..l.len()).min_by(|a, b| (l[*a][0] + l[*a][1]).total_cmp(&(l[*b][0] + l[*b][1])).then(l[*a][0].total_cmp(&l[*b][0]))).unwrap_or(0);
    l[i..].iter().chain(&l[..i]).copied().collect()
}

/// A point just inside a loop.
fn inner_point(l: &[P2]) -> P2 {
    let turn = area(l).signum();
    // beside the middle of the longest side
    let i = (0..l.len()).max_by(|a, b| { let s = |i: usize| { let (p, q) = (l[i], l[(i + 1) % l.len()]); (p[0] - q[0]).abs() + (p[1] - q[1]).abs() }; s(*a).total_cmp(&s(*b)) }).unwrap_or(0);
    let (p, q) = (l[i], l[(i + 1) % l.len()]);
    let d = [q[0] - p[0], q[1] - p[1]];
    let s = (d[0] * d[0] + d[1] * d[1]).sqrt().max(FLAT);
    [(p[0] + q[0]) / 2.0 - d[1] / s * turn * 1e-4, (p[1] + q[1]) / 2.0 + d[0] / s * turn * 1e-4]
}

/// The frame of a body that is thin one way: that way is the third one, and its longest edges in the plan go along the first.
pub(super) fn frame_of(tris: &[[P; 3]], through: P) -> Option<Frame> {
    use crate::solids::{cross, len, unit};
    let n = unit(through)?;
    // the straight edges between the faces along the plan and those beside it, by the way they go
    let mut ways: Vec<(P, f64)> = Vec::new();
    for t in tris {
        let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let a = len(c);
        // a face beside the plan stands along its edge: that way is square to both
        if a < 1e-12 || dot(c, n).abs() > 0.02 * a {
            continue;
        }
        let Some(w) = unit(cross(n, c)) else { continue };
        let lead = w.iter().find(|x| x.abs() > 1e-6).copied().unwrap_or(1.0);
        let w = if lead < 0.0 { mul(w, -1.0) } else { w };
        // the edges along and square to one way count for it
        match ways.iter_mut().find(|x| { let k = dot(x.0, w).abs(); !(1e-4..=0.99999).contains(&k) }) {
            Some(x) => x.1 += a,
            None => ways.push((w, a)),
        }
    }
    let u = ways.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or_else(|| unit(cross([0.0, 1.0, 0.0], n)).unwrap_or([1.0, 0.0, 0.0]), |w| w.0);
    // of the two ways the one nearer to X of the world, for what stands the level one
    let other = cross(n, u);
    let level = |w: P| w[2].abs();
    let u = if (level(u) - level(other)).abs() > 1e-6 { if level(u) < level(other) { u } else { other } } else if u[0].abs() + 1e-9 >= other[0].abs() { u } else { other };
    let lead = u.iter().find(|x| x.abs() > 1e-6).copied().unwrap_or(1.0);
    let u = if lead < 0.0 { mul(u, -1.0) } else { u };
    let v = cross(n, u);
    // what stands has its second way up
    let (n, v) = if v[2] < -1e-6 { (mul(n, -1.0), mul(v, -1.0)) } else { (n, v) };
    Some(Frame { o: [0.0; 3], u, v, n })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(l: &[P2]) -> Vec<[P2; 2]> {
        (0..l.len()).map(|i| [l[i], l[(i + 1) % l.len()]]).collect()
    }

    fn plate() -> Region {
        // 8 by 10 m with an opening of a metre and a sleeve of 0.2 m; the lines come in any order and any way round
        let mut l = lines(&[[0.0, 0.0], [8.0, 0.0], [8.0, 10.0], [4.0, 10.0], [0.0, 10.0]]);
        l.extend(lines(&[[3.0, 4.0], [4.0, 4.0], [4.0, 5.0], [3.0, 5.0]]));
        l.extend(lines(&[[6.0, 6.0], [6.2, 6.0], [6.2, 6.2], [6.0, 6.2]]));
        let n = l.len();
        Region::of(&(0..n).map(|i| { let [a, b] = l[(i * 7) % n]; if i % 2 == 0 { [b, a] } else { [a, b] } }).collect::<Vec<_>>(), 0.3).unwrap()
    }

    #[test]
    fn a_plan_is_an_outline_and_its_holes() {
        let r = plate();
        assert_eq!((r.loops.len(), r.holes.clone(), r.small.clone()), (2, vec![false, true], vec![[[6.0, 6.0], [6.2, 6.2]]]));
        assert_eq!(r.loops[0], [[0.0, 0.0], [8.0, 0.0], [8.0, 10.0], [0.0, 10.0]]);
        assert!((r.area() - 79.0).abs() < 1e-9);
        assert!(r.holds([1.0, 1.0]) && !r.holds([3.5, 4.5]) && !r.holds([9.0, 1.0]));
        assert_eq!(r.edges().iter().filter(|e| e.hole).count(), 4);
        assert!(Region::of(&[[[0.0, 0.0], [1.0, 0.0]], [[1.0, 0.0], [1.0, 1.0]]], 0.3).is_none());
    }

    #[test]
    fn a_bar_keeps_its_cover_at_every_edge() {
        let r = plate();
        let near = |a: Vec<[f64; 2]>, b: &[[f64; 2]]| assert!(a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x[0] - y[0]).abs() < 1e-6 && (x[1] - y[1]).abs() < 1e-6), "{a:?}");
        near(r.runs(1.0, 0.031, 0.025), &[[0.025, 7.975]]);
        near(r.runs(4.5, 0.031, 0.025), &[[0.025, 2.975], [4.025, 7.975]]);
        // beside the opening: too near to it, and just past it
        let w = (0.031f64 * 0.031 - 0.02 * 0.02).sqrt();
        near(r.runs(3.98, 0.031, 0.025), &[[0.025, 3.0 - w], [4.0 + w, 7.975]]);
        near(r.runs(3.96, 0.031, 0.025), &[[0.025, 7.975]]);
        assert!(r.runs(0.02, 0.031, 0.025).is_empty());
        // along the other way
        near(r.turned().runs(3.5, 0.031, 0.025), &[[0.025, 3.975], [5.025, 9.975]]);
        // to a slope of 45 degrees the way is longer by the root of two
        let t = Region::of(&lines(&[[0.0, 0.0], [4.0, 0.0], [0.0, 4.0]]), 0.3).unwrap();
        near(t.runs(1.0, 0.05, 0.05), &[[0.05, 3.0 - 0.05 * 2.0f64.sqrt()]]);
    }

    #[test]
    fn slabs_side_by_side_are_one() {
        let r = |l: &[P2]| Region::of(&lines(l), 0.3).unwrap();
        let a = r(&[[0.0, 0.0], [4.0, 0.0], [4.0, 5.0], [0.0, 5.0]]);
        // the second one is a hair away and a little shorter, the third one lies on both
        let b = r(&[[4.001, 0.0], [7.0, 0.0], [7.0, 4.0], [4.001, 4.0]]);
        let c = r(&[[0.0, 5.0], [4.0, 5.0], [4.0, 6.0], [0.0, 6.0]]);
        let all = Region::joined(&[a.clone(), b, c]).unwrap();
        assert_eq!((all.loops.len(), all.loops[0].len()), (1, 6));
        assert!((all.area() - 36.0).abs() < 0.01, "{}", all.area());
        assert_eq!(all.runs(2.0, 0.03, 0.03).len(), 1);
        assert!(Region::joined(&[a, r(&[[5.0, 0.0], [6.0, 0.0], [6.0, 1.0], [5.0, 1.0]])]).is_none());
        // four round a hole
        let ring = [r(&[[0.0, 0.0], [3.0, 0.0], [3.0, 1.0], [0.0, 1.0]]), r(&[[2.0, 1.0], [3.0, 1.0], [3.0, 3.0], [2.0, 3.0]]), r(&[[0.0, 2.0], [2.0, 2.0], [2.0, 3.0], [0.0, 3.0]]), r(&[[0.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]])];
        let all = Region::joined(&ring).unwrap();
        assert_eq!((all.holes.clone(), all.area().round()), (vec![false, true], 8.0));
    }

    #[test]
    fn a_body_is_cut_at_the_height_of_its_bars() {
        let quad = |p: [P; 4]| [[p[0], p[1], p[2]], [p[0], p[2], p[3]]];
        let (a, b, h) = (3.0, 2.0, 0.2);
        let t: Vec<[P; 3]> = [
            quad([[0.0, 0.0, 0.0], [0.0, b, 0.0], [a, b, 0.0], [a, 0.0, 0.0]]),
            quad([[0.0, 0.0, h], [a, 0.0, h], [a, b, h], [0.0, b, h]]),
            quad([[0.0, 0.0, 0.0], [a, 0.0, 0.0], [a, 0.0, h], [0.0, 0.0, h]]),
            quad([[a, 0.0, 0.0], [a, b, 0.0], [a, b, h], [a, 0.0, h]]),
            quad([[a, b, 0.0], [0.0, b, 0.0], [0.0, b, h], [a, b, h]]),
            quad([[0.0, b, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, h], [0.0, b, h]]),
        ]
        .concat();
        let f = frame_of(&t, [0.0, 0.0, 1.0]).unwrap();
        assert_eq!((f.u, f.v), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        let r = Region::of(&slice(&t, &f, 0.031), 0.3).unwrap();
        assert_eq!(r.loops, [[[0.0, 0.0], [a, 0.0], [a, b], [0.0, b]]]);
        // the same body as a wall
        let w: Vec<[P; 3]> = t.iter().map(|t| t.map(|p| [p[0], p[2], p[1]])).collect();
        let f = frame_of(&w, [0.0, 1.0, 0.0]).unwrap();
        assert_eq!((f.u, f.v[2]), ([1.0, 0.0, 0.0], 1.0));
    }
}
