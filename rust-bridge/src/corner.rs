// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `fillet` and `chamfer`: two lines are brought to a corner, which is sharp (radius 0), round, or cut straight. The corner is
//! one of a polyline, all of them, or the place where two objects meet or would meet.
use acadrust::entities::EntityType;
use acadrust::types::{Handle, Vector3};
use serde_json::{json, Value};

use crate::ifc_doc::ApiErr;
use crate::modify::{as_object, bad, distance, need, number, point, Held, Plan, Sheet};
use crate::outline::{corners, with_corners, Corner, Outline, SAME};
use crate::plane_curves::{add, cross, dist, dot, left, len, mul, sub, unit, Curve, P};

/// One of the two lines of a corner: the object, its piece, the place of the corner on the piece (or past its ends), and
/// whether the side of its start is the one that stays.
struct Arm {
    held: Held,
    piece: usize,
    cross: f64,
    start: bool,
}

/// The same for the reckoning.
#[derive(Clone, Copy)]
struct Side<'a> {
    c: &'a Curve,
    cross: f64,
    start: bool,
}

impl Side<'_> {
    /// The end that stays.
    fn end(&self) -> P {
        if self.start { self.c.start() } else { self.c.end() }
    }

    /// The way from the corner along the end that stays.
    fn leaves(&self) -> P {
        let d = self.c.heading(self.cross);
        if self.start { mul(d, -1.0) } else { d }
    }

    fn stays(&self, t: f64) -> bool {
        if self.start { t <= self.cross + SAME } else { t >= self.cross - SAME }
    }

    /// What is left when the piece is cut at `t`, or drawn on to it; `None`: nothing.
    fn kept(&self, t: f64) -> Option<Curve> {
        let there = if self.start { t > SAME } else { t < 1.0 - SAME };
        there.then(|| if self.start { self.c.part(0.0, t) } else { self.c.part(t, 1.0) }).filter(|c| c.length() > 1e-9 * self.c.length())
    }
}

/// A line, or the circle of an arc, without its ends.
enum Track {
    Line(P, P),
    Circle(P, f64),
}

fn track(c: &Curve) -> Option<Track> {
    match c {
        Curve::Seg { a, b } if a != b => Some(Track::Line(*a, unit(sub(*b, *a)))),
        Curve::Arc { c, r, .. } => Some(Track::Circle(*c, *r)),
        _ => None,
    }
}

fn tracks_meet(a: &Track, b: &Track) -> Vec<P> {
    match (a, b) {
        (Track::Line(p, d), Track::Line(q, e)) => {
            let den = cross(*d, *e);
            if den.abs() < 1e-9 { Vec::new() } else { vec![add(*p, mul(*d, cross(sub(*q, *p), *e) / den))] }
        }
        (Track::Line(p, d), Track::Circle(c, r)) | (Track::Circle(c, r), Track::Line(p, d)) => {
            let along = dot(sub(*c, *p), *d);
            let off = cross(*d, sub(*c, *p)).abs();
            if off > *r * (1.0 + 1e-9) {
                return Vec::new();
            }
            let half = (r * r - off * off).max(0.0).sqrt();
            vec![add(*p, mul(*d, along - half)), add(*p, mul(*d, along + half))]
        }
        (Track::Circle(c, r), Track::Circle(e, s)) => {
            let w = sub(*e, *c);
            let d = len(w);
            if d == 0.0 || d > (r + s) * (1.0 + 1e-9) || d < (r - s).abs() * (1.0 - 1e-9) {
                return Vec::new();
            }
            let along = (d * d + r * r - s * s) / (2.0 * d);
            let half = (r * r - along * along).max(0.0).sqrt();
            let mid = add(*c, mul(w, along / d));
            let up = mul(left(w), half / d);
            vec![add(mid, up), sub(mid, up)]
        }
    }
}

/// The tracks at the distance `r` from a track, on both sides.
fn beside(t: &Track, r: f64) -> Vec<Track> {
    match t {
        Track::Line(p, d) => vec![Track::Line(add(*p, mul(left(*d), r)), *d), Track::Line(sub(*p, mul(left(*d), r)), *d)],
        Track::Circle(c, s) => [s + r, s - r, r - s].iter().filter(|x| **x > 0.0).map(|x| Track::Circle(*c, *x)).collect(),
    }
}

/// The place of a point of the track of `c`, on `c` or past its ends: the nearest one to it for a circle.
fn place(c: &Curve, p: P) -> f64 {
    match c {
        Curve::Seg { a, b } => {
            let d = sub(*b, *a);
            dot(sub(p, *a), d) / dot(d, d)
        }
        Curve::Arc { c, a0, sweep, .. } => {
            let v = sub(p, *c);
            let round = std::f64::consts::TAU / sweep.abs();
            let t = ((v[1].atan2(v[0]) - a0) * sweep.signum()).rem_euclid(std::f64::consts::TAU) / sweep.abs();
            if t > 1.0 && (t - round).abs() < t - 1.0 { t - round } else { t }
        }
        _ => 0.0,
    }
}

/// The arc of the radius `r` in the corner `x` that touches both curves on the sides that stay: the places on the two, and
/// the arc from the first to the second.
fn rounded(a: Side, b: Side, x: P, r: f64) -> Option<(f64, f64, Curve)> {
    let (ta, tb) = (track(a.c)?, track(b.c)?);
    let touch_point = |t: &Track, c: P| match t {
        Track::Line(p, d) => add(*p, mul(*d, dot(sub(c, *p), *d))),
        Track::Circle(m, s) => add(*m, mul(unit(sub(c, *m)), *s)),
    };
    let (_, t, u, c) = beside(&ta, r)
        .iter()
        .flat_map(|k| beside(&tb, r).iter().flat_map(|l| tracks_meet(k, l)).collect::<Vec<_>>())
        .map(|c| {
            let (p, q) = (touch_point(&ta, c), touch_point(&tb, c));
            (dist(p, x) + dist(q, x), place(a.c, p), place(b.c, q), c)
        })
        .filter(|(_, t, u, _)| a.stays(*t) && b.stays(*u))
        .min_by(|x, y| x.0.total_cmp(&y.0))?;
    let (v, w) = (sub(a.c.at(t), c), sub(b.c.at(u), c));
    Some((t, u, Curve::Arc { c, r, a0: v[1].atan2(v[0]), sweep: cross(v, w).atan2(dot(v, w)) }))
}

impl Arm {
    fn curve(&self) -> &Curve {
        &self.held.o.curves[self.piece]
    }

    fn side(&self) -> Side<'_> {
        Side { c: self.curve(), cross: self.cross, start: self.start }
    }

    /// The object with its piece cut at `t`, or drawn on to it. Only the first and the last piece of a polyline can.
    fn cut_at(&self, t: f64) -> Result<Option<EntityType>, ApiErr> {
        let c = self.curve();
        let from_start = self.start;
        let Some(part) = self.side().kept(t) else { return Ok(None) };
        let mut e = self.held.e.clone();
        match &mut e {
            EntityType::Line(l) => {
                let z = l.start.z + (l.end.z - l.start.z) * t;
                let p = c.at(t);
                let p = Vector3::new(p[0], p[1], z);
                if from_start { l.end = p } else { l.start = p }
            }
            EntityType::Arc(a) => {
                let Curve::Arc { a0, sweep, .. } = part else { return Ok(None) };
                a.start_angle = a0.rem_euclid(std::f64::consts::TAU);
                a.end_angle = (a0 + sweep).rem_euclid(std::f64::consts::TAU);
            }
            EntityType::Circle(_) => {} // a circle is touched and stays whole
            _ => {
                let Some((mut list, closed)) = corners(&self.held.e) else { return Ok(None) };
                let last = self.held.o.curves.len() - 1;
                if closed || (from_start && self.piece != last) || (!from_start && self.piece != 0) {
                    return Err(bad("inside_polyline", "only an end of a polyline meets another object in a corner").into());
                }
                list[self.piece].bulge = part.bulge();
                if from_start {
                    list[self.piece + 1].p = part.end();
                } else {
                    list[self.piece].p = part.start();
                }
                e = with_corners(&self.held.e, &list, closed);
            }
        }
        Ok(Some(e))
    }
}

/// What makes the corner: an arc of a radius, or a straight cut that leaves two distances.
#[derive(Clone, Copy)]
enum Make {
    Round(f64),
    Cut(f64, f64),
}

/// The places where the two pieces end at the corner `x` and what comes between them (`None`: they simply meet).
fn corner(a: Side, b: Side, x: P, make: Make) -> Result<(f64, f64, Option<Curve>), ApiErr> {
    let too_big = |most: Option<f64>| {
        ApiErr::from(match most {
            Some(m) => {
                let shown = (m * 1000.0 * (1.0 + 1e-9)).floor() / 1000.0;
                bad("too_big", format!("the lines are too short for this corner: at most {shown}")).details(json!({"most": m}))
            }
            None => bad("too_big", "the lines are too short for this corner"),
        })
    };
    // straight lines: the way from the corner along each that stays, and how long it is
    let arm = |s: &Side| (unit(sub(s.end(), x)), dist(s.end(), x));
    let straight = matches!((a.c, b.c), (Curve::Seg { .. }, Curve::Seg { .. }));
    match make {
        Make::Round(0.0) | Make::Cut(0.0, 0.0) => Ok((a.cross, b.cross, None)),
        _ if !turns(a.leaves(), b.leaves()) => Err(bad("no_corner", "one line goes on into the other here, there is no corner").into()),
        Make::Round(r) => {
            let most = straight.then(|| {
                let ((d, l), (e, m)) = (arm(&a), arm(&b));
                l.min(m) * (cross(d, e).abs().atan2(dot(d, e)) / 2.0).tan()
            });
            if most.is_some_and(|m| r > m * (1.0 + 1e-9)) {
                return Err(too_big(most));
            }
            let (t, u, arc) = rounded(a, b, x, r).ok_or_else(|| too_big(most))?;
            Ok((t, u, Some(arc)))
        }
        Make::Cut(da, db) => {
            if !straight {
                return Err(bad("not_straight", "a straight cut is made between two straight lines").into());
            }
            let ((d, l), (e, m)) = (arm(&a), arm(&b));
            if da > l * (1.0 + 1e-9) || db > m * (1.0 + 1e-9) {
                return Err(too_big(Some(l.min(m))));
            }
            let (p, q) = (add(x, mul(d, da)), add(x, mul(e, db)));
            Ok((place(a.c, p), place(b.c, q), Some(Curve::Seg { a: p, b: q })))
        }
    }
}

/// Whether two lines that leave a point in these directions make a corner there, and not one smooth line: a corner that is
/// round already has none at the ends of its arc.
fn turns(d: P, e: P) -> bool {
    cross(d, e).abs() > 1e-3 || dot(d, e) > 0.0
}

/// The pieces of a polyline that begin with a corner.
fn own_corners(o: &Outline) -> impl Iterator<Item = usize> + '_ {
    let n = o.curves.len();
    let from = usize::from(!o.closed);
    (from..if n > 1 { n } else { 0 }).filter(move |k| {
        let before = &o.curves[(k + n - 1) % n];
        turns(mul(before.heading(1.0), -1.0), o.curves[*k].heading(0.0))
    })
}

/// The corner of a polyline that begins its piece `k`: how far the piece before it goes, and where this one begins.
fn polyline_corner(o: &Outline, k: usize, make: Make) -> Result<(f64, f64, Option<Curve>), ApiErr> {
    let n = o.curves.len();
    let (a, b) = (&o.curves[(k + n - 1) % n], &o.curves[k]);
    let (t, u, new) = corner(Side { c: a, cross: 1.0, start: true }, Side { c: b, cross: 0.0, start: false }, b.start(), make)?;
    // a full piece may be used up to its other end
    if t < -SAME || u > 1.0 + SAME {
        return Err(bad("too_big", "the lines are too short for this corner").into());
    }
    Ok((t, u, new))
}

/// A polyline with new corners at the starts of the pieces `at`; corners that do not fit are left as they are and counted.
fn round_polyline(held: &Held, at: &[usize], make: Make) -> Result<(EntityType, Plan, usize), ApiErr> {
    let o = &held.o;
    let n = o.curves.len();
    let (list, closed) = corners(&held.e).ok_or_else(|| ApiErr::from(bad("not_a_polyline", "this object is no polyline")))?;
    let mut plan = Plan::default();
    // where each piece begins and ends now, and what comes before it
    let mut ends: Vec<(f64, f64)> = vec![(0.0, 1.0); n];
    let mut new: Vec<Option<Curve>> = vec![None; n];
    let mut left_out = 0;
    let mut why = None;
    for k in at {
        let before = (k + n - 1) % n;
        match polyline_corner(o, *k, make) {
            // a piece that has a corner at both ends has room for both
            Ok((t, u, c)) if t >= ends[before].0 - SAME && u <= ends[*k].1 + SAME => {
                ends[before].1 = t;
                ends[*k].0 = u;
                plan.gone.extend([o.curves[before].part(t, 1.0), o.curves[*k].part(0.0, u)].into_iter().filter(|c| c.length() > 0.0));
                plan.come.extend(c.clone());
                new[*k] = c;
            }
            Ok(_) => left_out += 1,
            Err(e) => {
                left_out += 1;
                why = Some(e);
            }
        }
    }
    if left_out == at.len() {
        return Err(why.unwrap_or_else(|| bad("too_big", "the lines are too short for this corner").into()));
    }
    let mut out: Vec<Corner> = Vec::with_capacity(2 * n + 1);
    for k in 0..n {
        if let Some(c) = &new[k] {
            out.push(Corner { bulge: c.bulge(), ..Corner::plain(c.start()) });
        }
        let (a, b) = ends[k];
        if b - a > SAME {
            let c = &list[k];
            let start = if a == 0.0 { c.p } else { o.curves[k].at(a) };
            out.push(Corner { p: start, bulge: ((b - a) * c.bulge.atan()).tan(), width: c.width });
        }
    }
    if !closed {
        out.push(list[n]);
    }
    Ok((with_corners(&held.e, &out, closed), plan, left_out))
}

/// The corner nearest to a point: one of a polyline, or of two objects that meet there or would.
enum Spot {
    Own(Box<Held>, usize),
    Two(Box<[Arm; 2]>, P),
}

fn spot(sheet: &Sheet, at: P, tol: f64) -> Result<Spot, ApiErr> {
    let near = sheet.near(at, tol);
    let inner = |held: &Held| {
        own_corners(&held.o).map(|k| (k, dist(held.o.curves[k].start(), at))).min_by(|a, b| a.1.total_cmp(&b.1))
    };
    let own = near.iter().enumerate().filter_map(|(i, x)| inner(&x.0).map(|(k, d)| (d, i, k))).min_by(|a, b| a.0.total_cmp(&b.0));
    // two objects: where their lines meet, or would
    let mut two: Option<(f64, [usize; 2], P)> = None;
    for i in 0..near.len().min(8) {
        for j in i + 1..near.len().min(8) {
            let c = |k: usize| near[k].0.o.on(near[k].1).0;
            let (a, b) = (&near[i].0.o.curves[c(i)], &near[j].0.o.curves[c(j)]);
            let Some((x, y)) = track(a).zip(track(b)) else { continue };
            for p in tracks_meet(&x, &y) {
                let d = dist(p, at);
                if d <= 1.5 * tol && two.as_ref().is_none_or(|t| d < t.0) {
                    two = Some((d, [i, j], p));
                }
            }
        }
    }
    let mut near: Vec<Option<(Held, f64, f64)>> = near.into_iter().map(Some).collect();
    if let Some((_, i, k)) = own.filter(|o| o.0 <= tol && two.as_ref().is_none_or(|t| o.0 <= t.0)) {
        return Ok(Spot::Own(Box::new(near[i].take().expect("it is there once").0), k));
    }
    let Some((_, [i, j], x)) = two else {
        return Err(if near.is_empty() { sheet.nothing_at(at, tol) } else { bad("no_corner", "there is no corner at this place") }.into());
    };
    let mut arm = |k: usize| {
        let (held, s, _) = near[k].take().expect("the two are not one");
        let piece = held.o.on(s).0;
        let c = &held.o.curves[piece];
        let cross = place(c, x);
        let (first, last) = (dist(c.start(), x) <= 1.5 * tol, dist(c.end(), x) <= 1.5 * tol);
        // an object that ends at the corner stays on its other side; one that goes on through it, where the finger is; a
        // short one lies in the reach of the finger as a whole
        let start = match (first || cross < 0.0, last || cross > 1.0) {
            (true, false) => false,
            (false, true) => true,
            (true, true) => cross > 0.5,
            (false, false) => c.nearest(at).0 < cross,
        };
        Arm { held, piece, cross, start }
    };
    Ok(Spot::Two(Box::new([arm(i), arm(j)]), x))
}

pub(crate) fn fillet(sheet: &Sheet, targets: &[Handle], p: &Value, straight: bool) -> Result<Plan, ApiErr> {
    let make = if straight {
        let a = distance(p, "distance")?;
        let b = number(p, "distance2")?.unwrap_or(a);
        if b < 0.0 {
            return Err(bad("negative", "\"distance2\" is zero or more").param("params.distance2").into());
        }
        Make::Cut(a, b)
    } else {
        Make::Round(distance(p, "radius")?)
    };
    if let [h] = targets {
        // every corner of one polyline
        let held = Held::of(sheet.doc, *h).ok_or_else(|| ApiErr::from(bad("not_a_polyline", "this object is no polyline")))?;
        let all: Vec<usize> = own_corners(&held.o).collect();
        if all.is_empty() {
            return Err(bad("not_a_polyline", "this object has no corners").into());
        }
        let (e, mut plan, left_out) = round_polyline(&held, &all, make)?;
        plan.changed.push((held.h, e));
        plan.info.insert("corners".into(), json!(all.len() - left_out));
        plan.info.insert("left".into(), json!(left_out));
        return Ok(plan);
    }
    let tol = need(p, "tol")?;
    let found = match (point(p, "at")?, point(p, "first")?, point(p, "second")?) {
        (Some(at), _, _) => spot(sheet, at, tol)?,
        (None, Some(a), Some(b)) => {
            let take = |at: P| sheet.near(at, tol).into_iter().next().ok_or_else(|| ApiErr::from(sheet.nothing_at(at, tol)));
            let (x, y) = (take(a)?, take(b)?);
            let (i, j) = (x.0.o.on(x.1), y.0.o.on(y.1));
            if x.0.h == y.0.h {
                let n = x.0.o.curves.len();
                let next = |a: usize, b: usize| a + 1 == b || (x.0.o.closed && b == 0 && a == n - 1);
                match () {
                    () if next(i.0, j.0) => Spot::Own(Box::new(x.0), j.0),
                    () if next(j.0, i.0) => Spot::Own(Box::new(x.0), i.0),
                    () => return Err(bad("no_corner", "these two pieces do not follow each other").into()),
                }
            } else {
                let (c, d) = (&x.0.o.curves[i.0], &y.0.o.curves[j.0]);
                let far = |p: &P| dist(*p, a) + dist(*p, b);
                let meets = track(c).zip(track(d)).map(|(k, l)| tracks_meet(&k, &l)).unwrap_or_default();
                let at = meets.into_iter().min_by(|p, q| far(p).total_cmp(&far(q)));
                let at = at.ok_or_else(|| ApiErr::from(bad("no_corner", "these two lines do not meet in a corner")))?;
                let (s, t) = (place(c, at), place(d, at));
                let first = Arm { held: x.0, piece: i.0, cross: s, start: i.1 < s };
                let second = Arm { held: y.0, piece: j.0, cross: t, start: j.1 < t };
                Spot::Two(Box::new([first, second]), at)
            }
        }
        _ => return Err(bad("missing", "params need \"at\" (a corner), or \"first\" and \"second\" (a point on each line), or the edit a \"target\" (all corners of a polyline)").into()),
    };
    match found {
        Spot::Own(held, k) => {
            let (e, mut plan, _) = round_polyline(&held, &[k], make)?;
            plan.changed.push((held.h, e));
            plan.info.insert("corners".into(), json!(1));
            Ok(plan)
        }
        Spot::Two(two, x) => {
            let [a, b] = *two;
            let (t, u, new) = corner(a.side(), b.side(), x, make)?;
            let mut plan = Plan::default();
            for (arm, t) in [(&a, t), (&b, u)] {
                let e = arm.cut_at(t)?.ok_or_else(|| ApiErr::from(bad("too_big", "the lines are too short for this corner")))?;
                let c = arm.curve();
                if matches!(e, EntityType::Circle(_)) {
                    continue;
                }
                match (arm.start, t) {
                    (true, t) if t > 1.0 => plan.come.push(c.part(1.0, t)),
                    (true, t) => plan.gone.push(c.part(t, 1.0)),
                    (false, t) if t < 0.0 => plan.come.push(c.part(t, 0.0)),
                    (false, t) => plan.gone.push(c.part(0.0, t)),
                }
                plan.changed.push((arm.held.h, e));
            }
            plan.gone.retain(|c| c.length() > 0.0);
            if let Some(c) = new {
                plan.created.push(as_object(&a.held, &c));
                plan.come.push(c);
            }
            plan.info.insert("corners".into(), json!(1));
            Ok(plan)
        }
    }
}
