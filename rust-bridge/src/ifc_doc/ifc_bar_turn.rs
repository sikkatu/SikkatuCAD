// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A cast stair that turns, taken apart into its straight flights: each with the landings at its ends, as one plate that is bent.
//!
//! The lower face of a flight is a plane that slopes, and there is one for each flight. It says which way the flight goes and how
//! wide it is. Cut along the middle of it the body gives the flight with what it stands on and leads to: half of a landing where the
//! next flight comes back beside this one, all of it where that one goes off to the side. A stair whose steps wind has no such
//! planes, and none is made up.
use super::ifc_bar_region::{slice, Frame, Region, P2};
use super::ifc_bar_stair::{room, Shape};
use crate::solids::{cross, dot, len, mul, sub, unit, P};

const UP: P = [0.0, 0.0, 1.0];

/// A smaller plane that slopes is an edge or the side of a post, square metres.
const LEAST: f64 = 0.3;
/// So much of all that slopes has to belong to the flights.
const MOST: f64 = 0.9;
/// More flights than this are a stair of several storeys in one body.
const FLIGHTS: usize = 8;

/// The closed bodies that a list of triangles is made of: each is written out before the next one begins.
pub(super) fn closed(tris: &[[P; 3]]) -> Vec<Vec<[P; 3]>> {
    let key = |p: P| p.map(|x| (x * 1e5).round() as i64);
    let mut open: std::collections::HashMap<[[i64; 3]; 2], i32> = std::collections::HashMap::new();
    let mut left = 0usize;
    let mut out: Vec<Vec<[P; 3]>> = vec![Vec::new()];
    for t in tris {
        let k = t.map(key);
        for i in 0..3 {
            let (a, b) = (k[i], k[(i + 1) % 3]);
            if a == b {
                continue;
            }
            // an edge is closed when it was gone both ways the same number of times
            let (e, s) = if a < b { ([a, b], 1) } else { ([b, a], -1) };
            let n = open.entry(e).or_default();
            let before = *n != 0;
            *n += s;
            match (before, *n != 0) {
                (false, true) => left += 1,
                (true, false) => left -= 1,
                _ => {}
            }
        }
        let last = out.len() - 1;
        out[last].push(*t);
        if left == 0 {
            out.push(Vec::new());
        }
    }
    if out.last().is_some_and(Vec::is_empty) {
        out.pop();
    }
    out
}

/// A lower face that slopes.
struct Under {
    n: P,
    at: f64,
    area: f64,
    corners: Vec<P>,
}

/// The concrete at the height `h` of the frame that hangs together with the point `through`, and which bodies it is of.
fn cut(bodies: &[Vec<[P; 3]>], f: &Frame, h: f64, through: P2) -> Option<(Vec<P2>, Vec<usize>)> {
    let mut parts: Vec<(usize, Region)> = bodies.iter().enumerate().filter_map(|(i, b)| Region::of(&slice(b, f, h), 0.0).map(|r| (i, r))).collect();
    let first = parts.iter().position(|p| p.1.holds(through))?;
    let (i, mut whole) = parts.swap_remove(first);
    let mut of = vec![i];
    while let Some((k, joined)) = parts.iter().enumerate().find_map(|(k, p)| Region::joined(&[whole.clone(), p.1.clone()]).filter(|r| r.loops.len() == 1).map(|r| (k, r))) {
        whole = joined;
        of.push(parts.swap_remove(k).0);
    }
    (whole.loops.len() == 1).then(|| (whole.loops[0].clone(), of))
}

/// What a plane cuts out of an element that is made of bodies which touch: their outlines without the lines between them.
pub(super) fn outline(tris: &[[P; 3]], f: &Frame, h: f64) -> Option<Region> {
    let mut parts: Vec<Region> = closed(tris).iter().filter_map(|b| Region::of(&slice(b, f, h), 0.0)).collect();
    let mut out = Region::default();
    while let Some(mut one) = parts.pop() {
        while let Some((k, joined)) = parts.iter().enumerate().find_map(|(k, p)| Region::joined(&[one.clone(), p.clone()]).map(|r| (k, r))) {
            one = joined;
            parts.remove(k);
        }
        out.loops.extend(one.loops);
        out.holes.extend(one.holes);
    }
    (!out.loops.is_empty()).then_some(out)
}

fn area(l: &[P2]) -> f64 {
    (0..l.len()).map(|i| { let (p, q) = (l[i], l[(i + 1) % l.len()]); p[0] * q[1] - q[0] * p[1] }).sum::<f64>().abs() / 2.0
}

/// The flights of a stair that turns, from below up, and how many of its bodies are in none of them (posts, stringers). Nothing when
/// it winds, or when what slopes is no flight.
pub(super) fn turning(whole: &[[P; 3]]) -> Option<(Vec<Shape>, usize)> {
    let mut faces: Vec<Under> = Vec::new();
    let mut all = 0.0;
    for t in whole {
        let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let Some(n) = unit(c) else { continue };
        if !(0.3..0.985).contains(&n[2].abs()) {
            continue;
        }
        let n = if n[2] > 0.0 { mul(n, -1.0) } else { n };
        let (at, a) = (dot(n, t[0]), len(c) / 2.0);
        all += a;
        match faces.iter_mut().find(|f| dot(f.n, n) > 0.99995 && (f.at - at).abs() < 0.005) {
            Some(f) => {
                f.area += a;
                f.corners.extend(t);
            }
            None => faces.push(Under { n, at, area: a, corners: t.to_vec() }),
        }
    }
    faces.retain(|f| f.area >= LEAST);
    if faces.is_empty() || faces.len() > FLIGHTS || faces.iter().map(|f| f.area).sum::<f64>() < MOST * all {
        return None;
    }
    let low = |f: &Under| f.corners.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    faces.sort_by(|a, b| low(a).total_cmp(&low(b)).then(a.at.total_cmp(&b.at)));

    let bodies = closed(whole);
    let mut used = vec![false; bodies.len()];
    let mut out = Vec::new();
    for f in &faces {
        let u = unit([f.n[0], f.n[1], 0.0])?;
        let n = cross(u, UP);
        // the same way round for the same stair, whichever flight is looked at
        let n = if n[1] < -1e-6 || n[1].abs() <= 1e-6 && n[0] < 0.0 { mul(n, -1.0) } else { n };
        let frame = Frame { o: [0.0; 3], u: cross(UP, n), v: UP, n };
        let wide = f.corners.iter().map(|p| dot(*p, n)).fold([f64::INFINITY, f64::NEG_INFINITY], |s, x| [s[0].min(x), s[1].max(x)]);
        if wide[1] - wide[0] < 0.4 {
            return None;
        }
        let k = f.corners.len() as f64;
        let m = f.corners.iter().fold([0.0; 2], |s, p| [s[0] + dot(*p, frame.u) / k, s[1] + p[2] / k]);
        let mut cuts: Vec<(Vec<P2>, Vec<usize>)> = Vec::new();
        for s in [0.07, 0.29, 0.51, 0.73, 0.93] {
            cuts.push(cut(&bodies, &frame, wide[0] + (wide[1] - wide[0]) * s, [m[0], m[1] + 0.03])?);
        }
        for i in cuts.iter().flat_map(|c| c.1.iter()) {
            used[*i] = true;
        }
        // under a landing the plate of the flight beside it goes on for a hand: bars lie in what is there all the way across
        let i = (0..cuts.len()).min_by(|a, b| area(&cuts[*a].0).total_cmp(&area(&cuts[*b].0)))?;
        let l = cuts[i].0.clone();
        if cuts.iter().any(|c| area(&c.0) > 1.4 * area(&l) || l.iter().any(|p| room(&c.0, *p) < -0.006)) {
            return None;
        }
        let mut shape = Shape::read(frame, l, wide).ok()?;
        shape.turned = true;
        out.push(shape);
    }
    let left = used.iter().filter(|u| !**u).count();
    Some((out, left))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body that stands on an outline seen along `n`, from `lo` to `hi` across.
    fn prism(l: &[P2], u: P, n: P, o: P, lo: f64, hi: f64) -> Vec<[P; 3]> {
        let at = |p: P2, z: f64| [0, 1, 2].map(|k| o[k] + u[k] * p[0] + UP[k] * p[1] + n[k] * z);
        let mut out = Vec::new();
        let c = [l.iter().map(|p| p[0]).sum::<f64>() / l.len() as f64, l.iter().map(|p| p[1]).sum::<f64>() / l.len() as f64];
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            out.extend([[at(a, lo), at(b, lo), at(b, hi)], [at(a, lo), at(b, hi), at(a, hi)], [at(a, hi), at(b, hi), at(c, hi)], [at(b, lo), at(a, lo), at(c, lo)]]);
        }
        out
    }

    #[test]
    fn bodies_that_touch_are_told_apart() {
        let square = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let mut all = prism(&square, x, y, [0.0; 3], 0.0, 1.0);
        let one = all.len();
        all.extend(prism(&square, x, y, [1.0, 0.0, 0.0], 0.0, 1.0));
        all.extend(prism(&square, x, y, [0.0, 1.0, 0.0], 0.0, 2.0));
        assert_eq!(closed(&all).iter().map(Vec::len).collect::<Vec<_>>(), [one; 3]);
        assert_eq!(closed(&all[..one - 1]).len(), 1, "one that is not closed is one body");
    }

    #[test]
    fn what_winds_or_does_not_slope_is_no_stair_with_flights() {
        let square = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        assert!(turning(&prism(&square, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0; 3], 0.0, 1.0)).is_none());
        // a lower face in facets, each a step further round
        let mut all = Vec::new();
        for k in 0..12 {
            let a = f64::from(k) * 0.13;
            let (c, s) = (a.cos(), a.sin());
            all.extend(prism(&[[0.0, 0.0], [0.4, 0.2], [0.4, 0.4], [0.0, 0.4]], [c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 0.2 * f64::from(k)], 0.0, 1.0));
        }
        assert!(turning(&all).is_none());
    }
}
