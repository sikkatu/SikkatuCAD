// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! How a stair is drawn: each straight flight from its side, cut in its middle, with all of its bars, and one section across it.
use super::ifc_bar_lie::Rod;
use super::ifc_bar_region::Frame;
use super::ifc_bar_stair::{room, Shape};
use super::ifc_drawings::{centre, heights, long, middle, mm, runs, Flat, Maker, Unit, ONE, STEP};
use super::*;
use crate::sheet::place::P2;
use crate::sheet::steel::{Drawn, View, What};
use crate::solids::{add, cross, dot, len, mul, sub, unit, P};

type Dims = Vec<(f64, f64, Option<String>)>;

impl<'a> Maker<'a> {
    /// The straight flights of a stair, the longest first, of one that turns from below up.
    pub(super) fn flights(&self, u: &Unit) -> Vec<Shape> {
        if u.kind != "stair" || u.casts.len() != 1 {
            return Vec::new();
        }
        let Ok((mut all, _)) = super::ifc_lay_rebar::flights(&u.casts[0].solid.tris) else { return Vec::new() };
        if !all.iter().any(|s| s.turned) {
            all.sort_by(|a, b| b.sizes()[1].total_cmp(&a.sizes()[1]).then(a.wide[0].total_cmp(&b.wide[0])));
            let way = all[0].frame.u;
            all.retain(|s| dot(s.frame.u, way).abs() > 0.9999);
        }
        all
    }

    pub(super) fn stair_views(&self, u: &Unit<'a>, f: &Frame, flights: &[Shape]) -> Option<Vec<View>> {
        let mut out = Vec::new();
        for (i, s) in flights.iter().enumerate() {
            // one that goes off to the side is seen from its own side
            let f = &if dot(s.frame.u, f.u).abs() > 0.9999 { *f } else { self.front(u, s.frame.u) };
            let middle = (s.wide[0] + s.wide[1]) / 2.0;
            let g = Frame { o: add(f.o, mul(f.n, middle * dot(s.frame.n, f.n).signum() - dot(f.o, f.n))), ..*f };
            let mine: Vec<_> = u.rods.iter().copied().filter(|r| flight_of(r, flights) == Some(i)).collect();
            // what goes through the plane of the view is a dot in it, whichever flight it belongs to
            let mut flat = self.flat(&u.rods, &g);
            for b in &mut flat {
                if let Some(p) = met(b.rod, s, middle) {
                    let q = g.to(p).map(mm);
                    b.pts = vec![[q[0], q[1], -500.0], [q[0], q[1], 500.0]];
                } else if !mine.iter().any(|r| r.id == b.rod.id) {
                    b.pts.clear();
                }
            }
            flat.retain(|b| !b.pts.is_empty());
            let mut v = self.blank(u, &g, What::Along(if flights.len() > 1 { i + 1 } else { 0 }, mm(s.sizes()[0]).round() as i64))?;
            v.levels = heights(&v, dot(f.o, UP));
            v.steps = steps(&v);
            self.along(&mut v, &flat);
            v.cover = cover(&v);
            if i == 0 {
                // across the slope, where the most bars go through
                let ends = s.parts.iter().filter(|p| p.way[1].abs() > 0.2).max_by(|a, b| a.long().total_cmp(&b.long())).map(|p| {
                    let x = |q: P2| mm(dot(s.frame.from([q[0], q[1], 0.0]), f.u) - dot(f.o, f.u));
                    (x(p.a).min(x(p.b)), x(p.a).max(x(p.b)))
                })?;
                let through = |at: f64| flat.iter().filter(|b| b.pts.iter().any(|p| p[0] < at - 60.0) && b.pts.iter().any(|p| p[0] > at + 60.0)).count();
                let mid = (ends.0 + ends.1) / 2.0;
                // but not along a flight that goes off to the side
                let clear = |at: f64| flights.iter().filter(|o| dot(o.frame.u, f.u).abs() < 0.9999).all(|o| {
                    let x = |side: f64| mm(dot(o.frame.from([0.0, 0.0, side]), f.u) - dot(f.o, f.u));
                    let (a, b) = (x(o.wide[0]), x(o.wide[1]));
                    at < a.min(b) - 50.0 || at > a.max(b) + 50.0
                });
                let at = (2..19).map(|k| ends.0 + (ends.1 - ends.0) * f64::from(k) / 20.0).filter(|at| clear(*at)).max_by(|a, b| through(*a).cmp(&through(*b)).then((b - mid).abs().total_cmp(&(a - mid).abs()))).unwrap_or(mid);
                v.cuts.push((at, true, 0));
                let right = cross(f.u, UP);
                let side = u.casts.iter().map(|c| c.span(right).0).fold(f64::INFINITY, f64::min);
                let h = Frame { o: add(add(mul(right, side), mul(UP, dot(f.o, UP))), mul(f.u, dot(f.o, f.u) + at / 1000.0)), u: right, v: UP, n: mul(f.u, -1.0) };
                let mut cut = self.section(u, &h, 0);
                if let Some(c) = &mut cut {
                    c.cover = Vec::new();
                    c.beside = Vec::new();
                }
                out.push(v);
                out.extend(cut);
            } else {
                out.push(v);
            }
        }
        Some(out)
    }

    /// The bars of a flight from its side: those along it are lines, one for all that lie one behind the other, those across it dots.
    fn along(&self, v: &mut View, flat: &[Flat]) {
        let mut by: BTreeMap<(bool, usize), Vec<&Flat>> = BTreeMap::new();
        for b in flat {
            let over = |k: usize| { let (a, z) = b.pts.iter().map(|p| p[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x))); z - a };
            by.entry((over(0).max(over(1)) < 0.2 * over(2), b.pos)).or_default().push(b);
        }
        for ((dots, pos), list) in by {
            let mut out = self.bars(pos, list.len());
            if dots {
                let mut at: Vec<(P2, Vec<String>)> = Vec::new();
                for b in &list {
                    let c = centre(&b.pts);
                    match at.iter_mut().find(|o| (o.0[0] - c[0]).abs() < ONE && (o.0[1] - c[1]).abs() < ONE) {
                        Some(o) => o.1.push(self.guid(b.rod)),
                        None => at.push(([c[0], c[1]], vec![self.guid(b.rod)])),
                    }
                }
                at.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]).then(a.0[1].total_cmp(&b.0[1])));
                // from each to the next one along, that of the other net is nearer than a hand or right over it
                let gaps: Vec<f64> = at.iter().enumerate().filter_map(|(i, (p, _))| at[i + 1..].iter().map(|(q, _)| crate::sheet::place::len(crate::sheet::place::sub(*q, *p))).filter(|d| *d > 80.0).min_by(f64::total_cmp)).collect();
                let (step, steps) = usual(&gaps);
                let mid = at[at.len() / 2].0;
                out.say.push((mid, step, Some(list.len())));
                (out.step, out.steps) = (step, steps);
                out.lines = at.into_iter().map(|(p, guids)| Drawn { points: vec![p], guids, dot: true }).collect();
            } else {
                let mut lines: Vec<(Vec<P2>, Vec<String>, Vec<f64>)> = Vec::new();
                for b in &list {
                    let l: Vec<P2> = b.pts.iter().map(|p| [p[0], p[1]]).collect();
                    let z = centre(&b.pts)[2];
                    match lines.iter_mut().find(|o| super::ifc_drawings::alike(&o.0, &l)) {
                        Some(o) => { o.1.push(self.guid(b.rod)); o.2.push(z) }
                        None => lines.push((l, vec![self.guid(b.rod)], vec![z])),
                    }
                }
                lines.sort_by(|a, b| a.0[0][0].total_cmp(&b.0[0][0]).then(a.0[0][1].total_cmp(&b.0[0][1])));
                for (l, g, z) in &mut lines {
                    z.sort_by(f64::total_cmp);
                    let (step, steps) = usual(&z.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>());
                    out.steps = out.steps.or(steps);
                    out.say.push((middle(l), step, Some(g.len())));
                }
                lines.sort_by(|a, b| long(&b.0).total_cmp(&long(&a.0)));
                out.lines = lines.into_iter().map(|(points, guids, _)| Drawn { points, guids, dot: false }).collect();
            }
            v.bars.push(out);
        }
    }
}

const UP: P = [0.0, 0.0, 1.0];

/// The way of the longest straight piece of a bar on the plan, and the middle of it.
fn main_way(r: &Rod) -> Option<(P, P)> {
    let w = r.points.windows(2).max_by(|a, b| len(sub(a[1], a[0])).total_cmp(&len(sub(b[1], b[0]))))?;
    let v = sub(w[1], w[0]);
    Some((unit([v[0], v[1], 0.0])?, mul(add(w[0], w[1]), 0.5)))
}

/// The flight that a bar belongs to: it goes along it, or lies across it, and is in it.
pub(super) fn flight_of(r: &Rod, all: &[Shape]) -> Option<usize> {
    let (way, m) = main_way(r)?;
    let cost = |s: &Shape| {
        let q = s.frame.to(m);
        let off = (s.wide[0] - q[2]).max(q[2] - s.wide[1]).max(0.0) + (-room(&s.outline, [q[0], q[1]])).max(0.0);
        20.0 * off + if dot(way, s.frame.u).abs() > 0.9 { 0.0 } else { 1.0 }
    };
    (0..all.len()).min_by(|a, b| cost(&all[*a]).total_cmp(&cost(&all[*b])).then(a.cmp(b)))
}

/// Where a bar that lies across a flight goes through its middle.
fn met(r: &Rod, s: &Shape, middle: f64) -> Option<P> {
    r.points.windows(2).find_map(|w| {
        let (a, b) = (s.frame.to(w[0]), s.frame.to(w[1]));
        let v = sub(b, a);
        if (a[2] - middle) * (b[2] - middle) >= 0.0 || v[2].abs() < 0.7 * len(v) {
            return None;
        }
        let t = (middle - a[2]) / v[2];
        let q = [a[0] + v[0] * t, a[1] + v[1] * t, middle];
        (room(&s.outline, [q[0], q[1]]) > -0.005).then(|| s.frame.from(q))
    })
}

/// The step that most of them have, and from what to what it goes where it is not one.
fn usual(gaps: &[f64]) -> (Option<f64>, Option<(f64, f64)>) {
    let near = |x: f64| gaps.iter().copied().filter(move |g| (g - x).abs() < 2.0 * STEP);
    let Some(best) = gaps.iter().copied().max_by(|a, b| near(*a).count().cmp(&near(*b).count()).then(a.total_cmp(b))) else { return (None, None) };
    let alike = || gaps.iter().copied().filter(|g| (g - best).abs() < 0.3 * best);
    let (lo, hi) = (alike().fold(f64::INFINITY, f64::min), alike().fold(0.0, f64::max));
    let mean = near(best).sum::<f64>() / near(best).count() as f64;
    (Some(mean), (hi - lo > 2.0 * STEP).then_some((lo, hi)))
}

/// The least concrete between a bar and a face that it goes along.
fn cover(v: &View) -> Vec<(bool, f64)> {
    let edges = || v.outline.iter().flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])));
    let mut least = f64::INFINITY;
    for (b, w) in v.bars.iter().flat_map(|b| b.lines.iter().filter(|l| !l.dot).flat_map(move |l| l.points.windows(2).map(move |w| (b, w)))) {
        for (p, q) in edges() {
            let (e, d) = (crate::sheet::place::sub(q, p), crate::sheet::place::sub(w[1], w[0]));
            let (le, ld) = (crate::sheet::place::len(e), crate::sheet::place::len(d));
            if le < 50.0 || ld < 50.0 || (e[0] * d[1] - e[1] * d[0]).abs() > 0.02 * le * ld {
                continue;
            }
            let along = |x: P2| { let f = crate::sheet::place::sub(x, p); (f[0] * e[0] + f[1] * e[1]) / le };
            let (a, c) = (along(w[0]).min(along(w[1])), along(w[0]).max(along(w[1])));
            if a.max(0.0) + 10.0 < c.min(le) {
                let off = crate::sheet::place::sub(w[0], p);
                least = least.min((off[0] * e[1] - off[1] * e[0]).abs() / le - b.diameter / 2.0);
            }
        }
    }
    (least.is_finite() && least > 0.0).then_some((false, least)).into_iter().collect()
}

/// The steps as they are dimensioned: how many of what size along the flight and upwards, and what is before them and after.
fn steps(v: &View) -> [Dims; 2] {
    let up = |l: &Vec<P2>| -> Vec<(P2, P2)> { (0..l.len()).map(|i| (l[i], l[(i + 1) % l.len()])).filter(|(a, b)| (a[0] - b[0]).abs() < 0.25 * (a[1] - b[1]).abs() && (90.0..260.0).contains(&(a[1] - b[1]).abs())).map(|(a, b)| if a[1] < b[1] { (a, b) } else { (b, a) }).collect() };
    // the edge of a landing by itself is no step
    let risers = v.outline.iter().map(up).max_by_key(Vec::len).unwrap_or_default();
    let all: Vec<P2> = v.outline.iter().flatten().copied().collect();
    let mut out: [Dims; 2] = Default::default();
    for (k, dims) in out.iter_mut().enumerate() {
        let mut at: Vec<f64> = risers.iter().flat_map(|(a, b)| if k == 0 { vec![a[0]] } else { vec![a[1], b[1]] }).collect();
        at.sort_by(f64::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 3.0);
        let Some(z) = runs(&at).into_iter().max_by_key(|z| z.n).filter(|z| z.n > 3 && z.of.is_none()) else { continue };
        let (lo, hi) = all.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |s, p| (s.0.min(p[k]), s.1.max(p[k])));
        let end = z.from + z.step * (z.n - 1) as f64;
        if z.from - lo > 2.0 {
            dims.push((lo, z.from, None));
        }
        dims.push((z.from, end, Some(format!("{}×{:.0}={:.0}", z.n - 1, z.step, end - z.from))));
        if hi - end > 2.0 {
            dims.push((end, hi, None));
        }
    }
    out
}
