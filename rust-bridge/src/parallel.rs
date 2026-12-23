// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `offset`: a line at the same distance from a line, all along it.
//!
//! Every piece of a polyline is moved to the side. Where two neighbours part, a corner of straight lines stays a corner and
//! any other gets an arc round the old one. Where they run into each other, and wherever the new line crosses itself, it is
//! cut apart, and only what is nowhere nearer to the old line than the distance stays: so a narrow neck closes, a niche that
//! is too small goes, and one outline may leave two.
use std::f64::consts::TAU;

use acadrust::entities::EntityType;
use acadrust::types::Handle;
use serde_json::{json, Value};

use crate::draw_ops::fresh_copy;
use crate::ifc_doc::ApiErr;
use crate::modify::{number, point, Held, Plan, Sheet};
use crate::outline::{self, corners_of, Outline};
use crate::plane_curves::{add, cross, dist, dot, left, lerp, meet, mul, sub, touch, Bounds, Curve, P};
use crate::refusal::Refusal;

/// The most lines that one edit makes of each object, and the most pieces of an object.
const MAX_COUNT: u64 = 500;
const MAX_PIECES: usize = 5000;

fn bad(reason: &str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).into()
}

/// On which side of the line the point is (1: left of its way, -1: right), and how far.
fn side_of(o: &Outline, p: P) -> (f64, f64) {
    let (s, d) = o.nearest(p);
    let n = o.curves.len();
    let (i, t) = o.on(s);
    let c = &o.curves[i];
    let own = |c: &Curve, t: f64| if cross(c.heading(t), sub(p, c.at(t))) >= 0.0 { 1.0 } else { -1.0 };
    // nearest to a corner is only what lies outside of it, beyond both pieces
    let next = if t >= 1.0 - 1e-9 && (i + 1 < n || o.closed) {
        Some((i, (i + 1) % n))
    } else if t <= 1e-9 && (i > 0 || o.closed) {
        Some(((i + n - 1) % n, i))
    } else {
        None
    };
    let sign = match next {
        Some((a, b)) if n > 1 => {
            let turn = cross(o.curves[a].heading(1.0), o.curves[b].heading(0.0));
            if turn.abs() < 1e-9 { own(c, t) } else { -turn.signum() }
        }
        _ => own(c, t),
    };
    (sign, d)
}

/// A piece moved to its left by `d`. An arc that would turn inside out is a straight line between its ends (`false`): it
/// lies nearer than `d` and goes later.
fn moved(c: &Curve, d: f64) -> (Curve, bool) {
    match c {
        Curve::Arc { c: m, r, a0, sweep } if r - d * sweep.signum() > 1e-9 * r => {
            (Curve::Arc { c: *m, r: r - d * sweep.signum(), a0: *a0, sweep: *sweep }, true)
        }
        _ => {
            let at = |t: f64| add(c.at(t), mul(left(c.heading(t)), d));
            (Curve::Seg { a: at(0.0), b: at(1.0) }, matches!(c, Curve::Seg { .. }))
        }
    }
}

/// The moved pieces one after the other, with what joins them.
fn raw(o: &Outline, d: f64) -> Vec<Curve> {
    let n = o.curves.len();
    let mut list: Vec<(Curve, bool)> = o.curves.iter().map(|c| moved(c, d)).collect();
    let mut joins: Vec<Option<Curve>> = vec![None; n];
    for i in 0..n {
        let j = (i + 1) % n;
        if (j == 0 && !o.closed) || n == 1 {
            continue;
        }
        let (h, k) = (o.curves[i].heading(1.0), o.curves[j].heading(0.0));
        let (turn, on) = (cross(h, k), dot(h, k));
        let (p, q) = (list[i].0.end(), list[j].0.start());
        if dist(p, q) <= 1e-9 * d.abs() {
            continue;
        }
        let outside = turn * d < 0.0;
        if let (true, true, true, (Curve::Seg { b, .. }, Curve::Seg { a, .. })) = (outside, list[i].1, list[j].1, (list[i].0.clone(), list[j].0.clone())) {
            if on > -0.999_999 {
                // two straight lines go on until they meet
                let x = add(b, mul(h, cross(sub(a, b), k) / turn));
                if let (Curve::Seg { b, .. }, true) = (&mut list[i].0, true) {
                    *b = x;
                }
                if let Curve::Seg { a, .. } = &mut list[j].0 {
                    *a = x;
                }
                continue;
            }
        }
        let v = o.curves[i].end();
        let from = sub(p, v);
        let sweep = if on < -0.999_999 { std::f64::consts::PI * -d.signum() } else { turn.atan2(on) };
        joins[i] = Some(Curve::Arc { c: v, r: d.abs(), a0: from[1].atan2(from[0]), sweep });
    }
    list.into_iter().zip(joins).flat_map(|((c, _), j)| std::iter::once(c).chain(j)).filter(|c| c.length() > 0.0).collect()
}

/// Every pair of curves of the two lists whose boxes touch.
fn close_pairs(a: &[Curve], b: &[Curve], gap: f64, mut f: impl FnMut(usize, usize)) {
    let boxes = |l: &[Curve]| l.iter().map(Curve::bounds).collect::<Vec<Bounds>>();
    let (x, y) = (boxes(a), boxes(b));
    let widest = y.iter().map(|b| b[2] - b[0]).fold(0.0, f64::max);
    let mut order: Vec<usize> = (0..b.len()).collect();
    order.sort_by(|i, j| y[*i][0].total_cmp(&y[*j][0]));
    for (i, bi) in x.iter().enumerate() {
        let from = order.partition_point(|j| y[*j][0] < bi[0] - widest - gap);
        for j in order[from..].iter().take_while(|j| y[**j][0] <= bi[2] + gap) {
            if touch(bi, &y[*j], gap) {
                f(i, *j);
            }
        }
    }
}

/// The places of the chain where it may come nearer to the old line `o` than `size`, or leave it: where it crosses itself
/// and the edge of the strip of this width round the line.
fn stops(o: &Outline, chain: &Outline, size: f64) -> Vec<f64> {
    let gap = 1e-9 * size;
    let end = |x: f64| !(1e-7..=1.0 - 1e-7).contains(&x);
    let n = chain.curves.len();
    let mut out = Vec::new();
    close_pairs(&chain.curves, &chain.curves, gap, |i, j| {
        if i < j {
            let follows = j - i == 1 || (chain.closed && j - i == n - 1);
            for (t, u) in meet(&chain.curves[i], &chain.curves[j], gap) {
                // neighbours share an end: that is no crossing
                if !(follows && end(t) && end(u)) {
                    out.extend([i as f64 + t, j as f64 + u]);
                }
            }
        }
    });
    let sides = o.curves.iter().flat_map(|c| [size, -size].map(|d| moved(c, d))).filter(|m| m.1).map(|m| m.0);
    let rings = o.curves.iter().map(Curve::start).chain((!o.closed).then(|| o.at(o.pieces()))).map(|p| Curve::full_circle(p, size));
    let edge: Vec<Curve> = sides.chain(rings).collect();
    close_pairs(&chain.curves, &edge, gap, |i, j| {
        out.extend(meet(&chain.curves[i], &edge[j], gap).into_iter().filter(|(t, _)| !end(*t)).map(|(t, _)| i as f64 + t));
    });
    out
}

/// The lines at the distance `d` to the left of `o` (to the right below zero), each a chain of curves and whether it is
/// closed.
pub(crate) fn parallel(o: &Outline, d: f64) -> Vec<(Vec<Curve>, bool)> {
    let o = &Outline { curves: o.curves.iter().filter(|c| c.length() > 0.0).cloned().collect(), closed: o.closed };
    if o.curves.is_empty() {
        return Vec::new();
    }
    if let ([Curve::Arc { r, sweep, .. }], true) = (&o.curves[..], o.closed) {
        let (c, whole) = moved(&o.curves[0], d);
        debug_assert!(*r > 0.0 && sweep.abs() >= TAU - 1e-9);
        return if whole { vec![(vec![c], true)] } else { Vec::new() };
    }
    let chain = Outline { curves: raw(o, d), closed: o.closed };
    if chain.curves.is_empty() {
        return Vec::new();
    }
    let size = d.abs();
    let mut stops = stops(o, &chain, size);
    let n = chain.pieces();
    stops.retain(|s| *s > 1e-9 && *s < n - 1e-9);
    if !chain.closed || stops.is_empty() {
        stops.extend([0.0, n]);
    }
    stops.sort_by(f64::total_cmp);
    stops.dedup_by(|a, b| *a - *b < 1e-9);
    let mut parts: Vec<(f64, f64)> = stops.windows(2).map(|w| (w[0], w[1])).collect();
    if chain.closed && stops[0] > 0.0 {
        parts.push((stops[stops.len() - 1], stops[0] + n));
    }
    // how far the numbers may be off: those of a drawing far from its zero point are rounded more
    let far = o.curves.iter().map(|c| c.start()[0].abs().max(c.start()[1].abs())).fold(size, f64::max);
    let near = size - (1e-6 * size + 1e-12 * far);
    let boxes: Vec<Bounds> = o.curves.iter().map(Curve::bounds).collect();
    let clear = |p: P| {
        let b = [p[0], p[1], p[0], p[1]];
        !o.curves.iter().zip(&boxes).any(|(c, x)| touch(x, &b, near) && c.nearest(p).1 < near)
    };
    let mut good: Vec<Vec<Curve>> = Vec::new();
    for (a, b) in parts {
        let part = chain.part(a, b);
        let long = part.iter().map(Curve::length).sum::<f64>() > 1e-9 * size;
        if long && part.iter().all(|c| [0.25, 0.5, 0.75].iter().all(|t| clear(c.at(*t)))) {
            good.push(part);
        }
    }
    let gap = 1e-6 * size + 1e-12 * far;
    single(&mut good, gap);
    stitched(good, gap)
}

/// Where a passage closes, two parts of the line lie on one another. When they run the same way one is enough; when they run
/// against each other there is nothing between them, and both go.
fn single(parts: &mut Vec<Vec<Curve>>, gap: f64) {
    let mark = |p: &[Curve]| (p[0].start(), p[p.len() - 1].end(), p[p.len() / 2].at(if p.len() % 2 == 1 { 0.5 } else { 0.0 }));
    let marks: Vec<(P, P, P)> = parts.iter().map(|p| mark(p)).collect();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|a, b| marks[*a].2[0].total_cmp(&marks[*b].2[0]));
    let mut stay = vec![true; parts.len()];
    for (k, i) in order.iter().enumerate() {
        for j in order[k + 1..].iter().take_while(|j| marks[**j].2[0] - marks[*i].2[0] <= gap) {
            let ((a, b, m), (c, d, n)) = (marks[*i], marks[*j]);
            if !stay[*i] || !stay[*j] || dist(m, n) > gap {
                continue;
            }
            if dist(a, c) <= gap && dist(b, d) <= gap {
                stay[*j] = false;
            } else if dist(a, d) <= gap && dist(b, c) <= gap {
                (stay[*i], stay[*j]) = (false, false);
            }
        }
    }
    let mut stay = stay.into_iter();
    parts.retain(|_| stay.next() == Some(true));
}

/// Chains of the parts that end where another begins.
fn stitched(mut parts: Vec<Vec<Curve>>, gap: f64) -> Vec<(Vec<Curve>, bool)> {
    let first = |p: &[Curve]| p[0].start();
    let last = |p: &[Curve]| p[p.len() - 1].end();
    let mut out: Vec<(Vec<Curve>, bool)> = Vec::new();
    while !parts.is_empty() {
        // an open line is begun at its beginning
        let begin = (0..parts.len()).find(|i| !parts.iter().enumerate().any(|(j, p)| j != *i && dist(last(p), first(&parts[*i])) <= gap)).unwrap_or(0);
        let mut line = parts.remove(begin);
        while dist(last(&line), first(&line)) > gap {
            let next = (0..parts.len()).find(|i| dist(first(&parts[*i]), last(&line)) <= gap);
            let Some(i) = next else { break };
            line.extend(parts.remove(i));
        }
        let closed = dist(last(&line), first(&line)) <= gap;
        out.push((merged(line, closed), closed));
    }
    out
}

/// Two pieces of one line or of one arc that follow each other are one piece.
fn merged(line: Vec<Curve>, closed: bool) -> Vec<Curve> {
    let one = |a: &Curve, b: &Curve| match (a, b) {
        (Curve::Seg { a: p, b: q }, Curve::Seg { a: r, b: s }) => {
            let l = dist(*p, *s);
            let t = if l > 0.0 { dist(*p, *q) / l } else { 2.0 };
            (t <= 1.0 && dist(lerp(*p, *s, t), *q) <= 1e-9 * l && dist(*q, *r) <= 1e-6 * l).then_some(Curve::Seg { a: *p, b: *s })
        }
        (Curve::Arc { c, r, a0, sweep }, Curve::Arc { c: d, r: s, sweep: more, .. }) => {
            let same = dist(*c, *d) <= 1e-9 * r && (r - s).abs() <= 1e-9 * r && sweep.signum() == more.signum();
            (same && (sweep + more).abs() < TAU).then_some(Curve::Arc { c: *c, r: *r, a0: *a0, sweep: sweep + more })
        }
        _ => None,
    };
    let mut out: Vec<Curve> = Vec::with_capacity(line.len());
    for c in line {
        match out.last().and_then(|p| one(p, &c)) {
            Some(both) => *out.last_mut().expect("it has a last one") = both,
            None => out.push(c),
        }
    }
    if closed && out.len() > 2 {
        if let Some(both) = one(&out[out.len() - 1], &out[0]) {
            out.pop();
            out[0] = both;
        }
    }
    out
}

/// One line of the answer as an object that looks like the old one.
fn object(held: &Held, line: &[Curve], closed: bool) -> Option<EntityType> {
    let mut e = fresh_copy(&held.e);
    match (&mut e, line) {
        (EntityType::Line(_), [c @ Curve::Seg { .. }]) => return Some(crate::modify::as_object(held, c)),
        (EntityType::Circle(x), [Curve::Arc { r, .. }]) => x.radius = *r,
        (EntityType::Arc(x), [Curve::Arc { r, .. }]) => x.radius = *r,
        _ => {
            let list = corners_of(line, closed)?;
            e = match &e {
                EntityType::LwPolyline(_) | EntityType::Polyline2D(_) => outline::with_corners(&e, &list, closed),
                _ => outline::polyline_like(&e, held.z(), &list, closed),
            };
        }
    }
    Some(e)
}

/// `offset {distance, side}` or `{through}`: `side` is a point on the side where the new line goes, `through` one that it goes
/// through. `count` lines, each a distance further; with `erase` the old one goes.
pub(crate) fn offset(sheet: &Sheet, targets: &[Handle], p: &Value) -> Result<Plan, ApiErr> {
    if targets.is_empty() {
        return Err(bad("missing", "offset needs a \"target\" (a handle)"));
    }
    let through = point(p, "through")?;
    let side = through.or(point(p, "side")?);
    let side = side.ok_or_else(|| bad("missing", "params need \"through\": [x, y], or \"distance\" and \"side\": [x, y]"))?;
    let asked = match (through, number(p, "distance")?) {
        (_, Some(d)) if d <= 0.0 => return Err(bad("bad_number", "\"distance\" is above zero")),
        (None, None) => return Err(bad("missing", "params need \"distance\" (a number above zero)")),
        (_, d) => d,
    };
    let count = match p.get("count") {
        None | Some(Value::Null) => 1,
        Some(v) => v.as_u64().filter(|n| (1..=MAX_COUNT).contains(n)).ok_or_else(|| bad("bad_number", format!("\"count\" is 1..{MAX_COUNT}")))?,
    };
    let erase = p.get("erase").and_then(|x| x.as_bool()).unwrap_or(false);
    let mut plan = Plan::default();
    let mut made = 0;
    let mut told = None;
    for h in targets {
        let held = Held::of(sheet.doc, *h).filter(|x| x.o.curves.iter().all(|c| matches!(c, Curve::Seg { .. } | Curve::Arc { .. })));
        let held = held.ok_or_else(|| bad("not_a_line", "a parallel line is made of a line, an arc, a circle or a polyline"))?;
        if held.o.curves.len() > MAX_PIECES {
            return Err(bad("too_many", format!("a polyline of more than {MAX_PIECES} pieces has no parallel here")));
        }
        let (sign, d) = side_of(&held.o, side);
        let d = asked.unwrap_or(d);
        if d <= 0.0 {
            return Err(bad("no_side", "the point lies on the line itself"));
        }
        told = Some(d);
        for k in 1..=count {
            for (line, closed) in parallel(&held.o, sign * d * k as f64) {
                let Some(e) = object(&held, &line, closed) else { continue };
                plan.come.extend(line);
                plan.created.push(e);
                made += 1;
            }
        }
        if erase && sheet.may_change(&held.e.common().layer) {
            plan.gone.extend(held.o.curves.iter().cloned());
            plan.deleted.push(held.h);
        }
    }
    if made == 0 {
        return Err(bad("too_far", "nothing of the line is left at this distance"));
    }
    plan.info.insert("distance".into(), json!(told));
    plan.info.insert("lines".into(), json!(made));
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::{curves_of, Corner};

    fn poly(pts: &[[f64; 3]], closed: bool) -> Outline {
        let list: Vec<Corner> = pts.iter().map(|p| Corner { bulge: p[2], ..Corner::plain([p[0], p[1]]) }).collect();
        Outline { curves: curves_of(&list, closed), closed }
    }

    fn area(line: &[Curve]) -> f64 {
        line.iter().map(|c| c.sector([0.0, 0.0])).sum::<f64>().abs() / 2.0
    }

    #[test]
    fn a_square_gets_smaller_and_larger_squares() {
        let sq = poly(&[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 100.0, 0.0], [0.0, 100.0, 0.0]], true);
        let inside = parallel(&sq, 10.0);
        assert_eq!((inside.len(), inside[0].0.len(), inside[0].1), (1, 4, true));
        assert!((area(&inside[0].0) - 6400.0).abs() < 1e-6);
        let outside = parallel(&sq, -10.0);
        assert_eq!((outside.len(), outside[0].0.len(), outside[0].1), (1, 4, true));
        assert!((area(&outside[0].0) - 14400.0).abs() < 1e-6, "the corners stay corners");
        assert!(parallel(&sq, 51.0).is_empty(), "nothing is left of it");
        assert_eq!(side_of(&sq, [50.0, 30.0]), (1.0, 30.0));
        assert_eq!(side_of(&sq, [-30.0, -40.0]), (-1.0, 50.0), "outside of a corner");
    }

    /// Two rooms with a narrow passage between them: from half the width of the passage on they are two outlines.
    #[test]
    fn a_narrow_neck_closes() {
        let h = poly(
            &[
                [0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 45.0, 0.0], [150.0, 45.0, 0.0], [150.0, 0.0, 0.0], [250.0, 0.0, 0.0],
                [250.0, 100.0, 0.0], [150.0, 100.0, 0.0], [150.0, 55.0, 0.0], [100.0, 55.0, 0.0], [100.0, 100.0, 0.0], [0.0, 100.0, 0.0],
            ],
            true,
        );
        let one = parallel(&h, 4.0);
        assert_eq!((one.len(), one[0].0.len()), (1, 12));
        // half the width of the passage to the last digit, and more than that
        for d in [5.0, 10.0] {
            let two = parallel(&h, d);
            assert_eq!(two.len(), 2, "{d}");
            for (line, closed) in &two {
                assert!(*closed && line.len() == 4 && (area(line) - (100.0 - 2.0 * d).powi(2)).abs() < 1e-6, "{d}");
            }
        }
    }

    /// Any polyline with bends and any distance: no point of the new line is nearer than that, and the new line is
    /// everywhere at that distance but for its sharp corners.
    #[test]
    fn every_line_keeps_its_distance() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let mut lines = 0;
        for round in 0..300 {
            let n = 3 + (next() * 9.0) as usize;
            let closed = round % 2 == 0;
            // a star round the middle does not cross itself
            let pts: Vec<[f64; 3]> = (0..n)
                .map(|i| {
                    let (a, r) = (TAU * (i as f64 + 0.6 * next()) / n as f64, 30.0 + 70.0 * next());
                    let bulge = if next() < 0.35 { next() - 0.5 } else { 0.0 };
                    [1000.0 + r * a.cos(), 2000.0 + r * a.sin(), bulge]
                })
                .collect();
            let o = poly(&pts, closed);
            for d in [2.0, -2.0, 11.0, -11.0, 26.0, -60.0] {
                let made = parallel(&o, d);
                // nothing is missing: whatever lies beside the old line at the distance, and nowhere nearer, is there
                for (c, t) in o.curves.iter().flat_map(|c| [0.1, 0.35, 0.5, 0.8].map(|t| (c, t))) {
                    let p = add(c.at(t), mul(left(c.heading(t)), d));
                    if o.nearest(p).1 > d.abs() * (1.0 - 1e-9) {
                        let off = made.iter().flat_map(|m| &m.0).map(|c| c.nearest(p).1).fold(f64::INFINITY, f64::min);
                        assert!(off < 1e-4, "round {round}, {d}: {p:?} is missing by {off}");
                    }
                }
                for (line, _) in made {
                    lines += 1;
                    for c in &line {
                        for k in 0..=16 {
                            let p = c.at(f64::from(k) / 16.0);
                            let off = o.nearest(p).1;
                            assert!(off > d.abs() * (1.0 - 1e-5), "round {round}, {d}: {off} at {p:?}");
                        }
                        // away from the corners it is exactly there
                        let mid = o.nearest(c.at(0.5)).1;
                        assert!(mid < d.abs() * 1.0001 || matches!(c, Curve::Seg { .. }), "round {round}, {d}: {mid}");
                    }
                    for w in line.windows(2) {
                        assert!(dist(w[0].end(), w[1].start()) < 1e-4, "round {round}, {d}: it hangs together");
                    }
                }
            }
        }
        assert!(lines > 1200, "{lines}");
    }

    #[test]
    fn an_open_line_and_an_arc() {
        let l = poly(&[[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 80.0, 1.0], [60.0, 80.0, 0.0]], false);
        let inside = parallel(&l, 5.0);
        assert_eq!((inside.len(), inside[0].1), (1, false));
        assert!(dist(inside[0].0[0].start(), [0.0, 5.0]) < 1e-9);
        assert!((inside[0].0[2].length() - 15.0 * std::f64::consts::PI).abs() < 1e-6, "the half circle has the radius 15");
        let circle = Outline { curves: vec![Curve::full_circle([5.0, 5.0], 20.0)], closed: true };
        assert!(matches!(parallel(&circle, 8.0)[0].0[0], Curve::Arc { r, .. } if (r - 12.0).abs() < 1e-9));
        assert!(parallel(&circle, 21.0).is_empty());
    }
}
