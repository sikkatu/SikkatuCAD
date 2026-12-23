// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The objects of a drawing as plane curves, and back: what a tool cuts, lengthens and draws parallels to. A line, an arc, a
//! circle, an ellipse and a spline are one curve, a polyline (the light one and the old one) is a curve for each of its
//! pieces. A place on an object is one number: the piece and how far along it, so 2.5 is the middle of the third piece.
use std::f64::consts::TAU;

use acadrust::entities::{Arc, EntityType, LwPolyline, LwVertex, Vertex2D, VertexFlags};
use acadrust::types::{Vector2, Vector3};

use crate::plane_curves::{dist, lerp, Curve, Nurbs, P};

/// Nearer than this part of a piece two places are one.
pub(crate) const SAME: f64 = 1e-9;

pub(crate) struct Outline {
    pub curves: Vec<Curve>,
    /// The last piece ends where the first begins.
    pub closed: bool,
}

/// A corner of a polyline: the piece that begins here has the bulge and the widths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Corner {
    pub p: P,
    pub bulge: f64,
    pub width: [f64; 2],
}

impl Corner {
    pub(crate) fn plain(p: P) -> Corner {
        Corner { p, bulge: 0.0, width: [0.0, 0.0] }
    }
}

/// The object with its plane facing up: a program that mirrors a drawing leaves arcs and polylines that are seen from below,
/// with their numbers the other way round. `None`: it is tilted, and no plane tool can take it.
pub(crate) fn upright(e: &EntityType) -> Option<EntityType> {
    let normal = match e {
        EntityType::Circle(c) => c.normal,
        EntityType::Arc(a) => a.normal,
        EntityType::Ellipse(x) => x.normal,
        EntityType::LwPolyline(p) => p.normal,
        EntityType::Polyline2D(p) => p.normal,
        _ => Vector3::new(0.0, 0.0, 1.0),
    };
    if normal.x.abs() > 1e-9 || normal.y.abs() > 1e-9 || normal.z == 0.0 {
        return None;
    }
    let mut e = e.clone();
    if normal.z > 0.0 {
        return Some(e);
    }
    let up = Vector3::new(0.0, 0.0, 1.0);
    let over = |p: &mut Vector3| *p = Vector3::new(-p.x, p.y, -p.z);
    match &mut e {
        EntityType::Circle(c) => {
            over(&mut c.center);
            c.normal = up;
        }
        EntityType::Arc(a) => {
            over(&mut a.center);
            (a.start_angle, a.end_angle) = (std::f64::consts::PI - a.end_angle, std::f64::consts::PI - a.start_angle);
            a.normal = up;
        }
        EntityType::Ellipse(x) => {
            // its centre and axis are told in the world, only the way round is the other one
            (x.start_parameter, x.end_parameter) = (-x.end_parameter, -x.start_parameter);
            x.normal = up;
        }
        EntityType::LwPolyline(p) => {
            for v in &mut p.vertices {
                v.location.x = -v.location.x;
                v.bulge = -v.bulge;
            }
            p.elevation = -p.elevation;
            p.normal = up;
        }
        EntityType::Polyline2D(p) => {
            for v in &mut p.vertices {
                over(&mut v.location);
                v.bulge = -v.bulge;
            }
            p.elevation = -p.elevation;
            p.normal = up;
        }
        _ => {}
    }
    Some(e)
}

/// From `a0` to `a1` counter-clockwise; equal angles are a full turn.
fn turn(a0: f64, a1: f64) -> f64 {
    let s = (a1 - a0).rem_euclid(TAU);
    if s < 1e-12 { TAU } else { s }
}

pub(crate) fn nurbs_of(s: &acadrust::entities::Spline) -> Option<Nurbs> {
    let (degree, knots, net) = crate::curve::net_of(s)?;
    Nurbs::new(degree as i32, &knots, net)
}

/// The corners of a polyline that stands [`upright`], and whether it is closed. `None`: it is no polyline, or an old one
/// that shows a smooth curve instead of its corners.
pub(crate) fn corners(e: &EntityType) -> Option<(Vec<Corner>, bool)> {
    match e {
        EntityType::LwPolyline(p) => {
            let list = p.vertices.iter().map(|v| Corner { p: [v.location.x, v.location.y], bulge: v.bulge, width: [v.start_width, v.end_width] });
            Some((list.collect(), p.is_closed))
        }
        EntityType::Polyline2D(p) if !p.flags.is_spline_fit() && !p.flags.is_3d() => {
            let list = p.vertices.iter().map(|v| Corner { p: [v.location.x, v.location.y], bulge: v.bulge, width: [v.start_width, v.end_width] });
            Some((list.collect(), p.flags.is_closed()))
        }
        _ => None,
    }
}

/// The same polyline with other corners.
pub(crate) fn with_corners(e: &EntityType, list: &[Corner], closed: bool) -> EntityType {
    let mut e = e.clone();
    match &mut e {
        EntityType::LwPolyline(p) => {
            p.vertices = list
                .iter()
                .map(|c| {
                    let mut v = LwVertex::with_bulge(Vector2::new(c.p[0], c.p[1]), c.bulge);
                    [v.start_width, v.end_width] = c.width;
                    v
                })
                .collect();
            p.is_closed = closed;
        }
        EntityType::Polyline2D(p) => {
            p.vertices = list
                .iter()
                .map(|c| {
                    let mut v = Vertex2D::new(Vector3::new(c.p[0], c.p[1], p.elevation));
                    v.flags = VertexFlags::new();
                    v.bulge = c.bulge;
                    [v.start_width, v.end_width] = c.width;
                    v
                })
                .collect();
            p.flags.set_closed(closed);
        }
        _ => {}
    }
    e
}

/// A light polyline that looks like `like` (its layer, colour and line).
pub(crate) fn polyline_like(like: &EntityType, z: f64, list: &[Corner], closed: bool) -> EntityType {
    let mut p = LwPolyline::new();
    p.common = like.common().clone();
    p.elevation = z;
    with_corners(&EntityType::LwPolyline(p), list, closed)
}

pub(crate) fn curves_of(list: &[Corner], closed: bool) -> Vec<Curve> {
    let n = list.len();
    let pieces = if closed { n } else { n.saturating_sub(1) };
    (0..pieces).map(|i| Curve::bulged(list[i].p, list[(i + 1) % n].p, list[i].bulge)).collect()
}

impl Outline {
    /// `None` for an object that is no curve, or a tilted one. `e` stands [`upright`].
    pub(crate) fn of(e: &EntityType) -> Option<Outline> {
        let one = |c: Curve, closed: bool| Some(Outline { curves: vec![c], closed });
        match e {
            EntityType::Line(l) => one(Curve::Seg { a: [l.start.x, l.start.y], b: [l.end.x, l.end.y] }, false),
            EntityType::Circle(c) => one(Curve::full_circle([c.center.x, c.center.y], c.radius), true),
            EntityType::Arc(a) => {
                let sweep = turn(a.start_angle, a.end_angle);
                one(Curve::Arc { c: [a.center.x, a.center.y], r: a.radius, a0: a.start_angle, sweep }, false)
            }
            EntityType::Ellipse(x) => {
                let u = [x.major_axis.x, x.major_axis.y];
                let v = [-u[1] * x.minor_axis_ratio, u[0] * x.minor_axis_ratio];
                let sweep = turn(x.start_parameter, x.end_parameter);
                one(Curve::Ell { c: [x.center.x, x.center.y], u, v, a0: x.start_parameter, sweep }, sweep == TAU)
            }
            EntityType::Spline(s) => {
                let c = Curve::Spline(nurbs_of(s)?);
                let closed = dist(c.start(), c.end()) <= 1e-9 * c.length();
                one(c, closed)
            }
            _ => {
                let (list, closed) = corners(e)?;
                let curves = curves_of(&list, closed);
                (!curves.is_empty()).then_some(Outline { curves, closed })
            }
        }
    }

    pub(crate) fn pieces(&self) -> f64 {
        self.curves.len() as f64
    }

    /// The piece that a place is on, and how far along it.
    pub(crate) fn on(&self, s: f64) -> (usize, f64) {
        let n = self.curves.len();
        let s = if self.closed { s.rem_euclid(n as f64) } else { s.clamp(0.0, n as f64) };
        let i = (s.floor() as usize).min(n - 1);
        (i, s - i as f64)
    }

    pub(crate) fn at(&self, s: f64) -> P {
        let (i, t) = self.on(s);
        self.curves[i].at(t)
    }

    /// The nearest place, and how far it is.
    pub(crate) fn nearest(&self, p: P) -> (f64, f64) {
        let each = self.curves.iter().enumerate().map(|(i, c)| {
            let (t, d) = c.nearest(p);
            (i as f64 + t, d)
        });
        each.min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0.0, f64::INFINITY))
    }

    /// The length of the object from its start to a place.
    pub(crate) fn length_to(&self, s: f64) -> f64 {
        let whole = s.floor().max(0.0) as usize;
        let full: f64 = self.curves.iter().take(whole).map(Curve::length).sum();
        let rest = s - whole as f64;
        full + self.curves.get(whole).filter(|_| rest > 0.0).map_or(0.0, |c| c.part(0.0, rest).length())
    }

    pub(crate) fn length(&self) -> f64 {
        self.curves.iter().map(Curve::length).sum()
    }

    /// The curves from one place to another; on a closed object `to` may lie past the start (above [`Outline::pieces`]).
    pub(crate) fn part(&self, from: f64, to: f64) -> Vec<Curve> {
        self.stretches(from, to).map(|(i, a, b)| if (a, b) == (0.0, 1.0) { self.curves[i].clone() } else { self.curves[i].part(a, b) }).collect()
    }

    fn stretches(&self, from: f64, to: f64) -> impl Iterator<Item = (usize, f64, f64)> + '_ {
        let n = self.curves.len();
        (from.floor() as usize..to.ceil() as usize)
            .map(move |k| (k % n, (from - k as f64).max(0.0), (to - k as f64).min(1.0)))
            .filter(|(_, a, b)| b - a > SAME)
    }
}

/// What is left of `e` (it stands [`upright`]) between two places of its outline `o`: an open object of the same look. A
/// circle becomes an arc.
pub(crate) fn piece(e: &EntityType, o: &Outline, from: f64, to: f64) -> Option<EntityType> {
    let whole = (from <= SAME && to >= o.pieces() - SAME) && !o.closed;
    if whole {
        return Some(e.clone());
    }
    let mut out = e.clone();
    let angle = |a: f64| a.rem_euclid(TAU);
    match &mut out {
        EntityType::Line(l) => {
            let at = |t: f64| Vector3::new(l.start.x + (l.end.x - l.start.x) * t, l.start.y + (l.end.y - l.start.y) * t, l.start.z + (l.end.z - l.start.z) * t);
            (l.start, l.end) = (at(from), at(to));
        }
        EntityType::Circle(c) => {
            let mut a = Arc::from_center_radius_angles(c.center, c.radius, angle(from * TAU), angle(to * TAU));
            a.common = c.common.clone();
            a.thickness = c.thickness;
            out = EntityType::Arc(a);
        }
        EntityType::Arc(a) => {
            let (a0, sweep) = (a.start_angle, turn(a.start_angle, a.end_angle));
            a.start_angle = angle(a0 + sweep * from);
            a.end_angle = angle(a0 + sweep * to);
        }
        EntityType::Ellipse(x) => {
            let (a0, sweep) = (x.start_parameter, turn(x.start_parameter, x.end_parameter));
            x.start_parameter = angle(a0 + sweep * from);
            // an end below the start is read the wrong way round by some programs
            x.end_parameter = x.start_parameter + sweep * (to - from);
        }
        EntityType::Spline(s) => {
            let part = |a: f64, b: f64| match o.curves[0].part(a, b) {
                Curve::Spline(n) => n,
                _ => unreachable!("a part of a spline is a spline"),
            };
            let n = if to > 1.0 + SAME {
                // over the place where a closed one begins: the two parts one after the other
                joined(&part(from, 1.0), &part(0.0, to - 1.0))
            } else {
                part(from.max(0.0), to.min(1.0))
            };
            s.degree = n.degree as i32;
            s.knots = n.knots;
            s.control_points = n.points.iter().map(|p| Vector3::new(p[0] / p[3], p[1] / p[3], p[2] / p[3])).collect();
            s.weights = if n.points.iter().any(|p| p[3] != 1.0) { n.points.iter().map(|p| p[3]).collect() } else { Vec::new() };
            s.flags.rational = !s.weights.is_empty();
            // the points that the curve was drawn through are not those of the part
            s.fit_points.clear();
            (s.begin_tangent, s.end_tangent) = (Vector3::ZERO, Vector3::ZERO);
            (s.flags.closed, s.flags.periodic) = (false, false);
            s.dwg_scenario = None;
        }
        _ => {
            let (list, _) = corners(e)?;
            out = with_corners(e, &cut(&list, o, from, to), false);
        }
    }
    Some(out)
}

/// The corners of a polyline from one place to another.
pub(crate) fn cut(list: &[Corner], o: &Outline, from: f64, to: f64) -> Vec<Corner> {
    // where a piece begins the corner itself is meant, to the last digit
    let n = list.len();
    let place = |i: usize, t: f64| if t == 0.0 { list[i % n].p } else if t == 1.0 { list[(i + 1) % n].p } else { o.curves[i].at(t) };
    let mut out = Vec::new();
    let mut end = None;
    for (i, a, b) in o.stretches(from, to) {
        let c = &list[i];
        let width = |t: f64| c.width[0] + (c.width[1] - c.width[0]) * t;
        out.push(Corner { p: place(i, a), bulge: ((b - a) * c.bulge.atan()).tan(), width: [width(a), width(b)] });
        end = Some(Corner { p: place(i, b), bulge: 0.0, width: [width(b), width(b)] });
    }
    out.extend(end);
    out
}

/// Two splines of one degree, the second from where the first ends.
fn joined(a: &Nurbs, b: &Nurbs) -> Nurbs {
    let p = a.degree;
    let shift = a.knots[a.knots.len() - 1] - b.knots[0];
    let mut knots = a.knots[..a.knots.len() - 1].to_vec();
    knots.extend(b.knots[p + 1..].iter().map(|k| k + shift));
    let mut points = a.points.clone();
    // the point that they share has one weight in the first and another one in the second
    let k = a.points[a.points.len() - 1][3] / b.points[0][3];
    points.extend(b.points[1..].iter().map(|q| q.map(|x| x * k)));
    Nurbs { degree: p, knots, points }
}

/// The corners that draw these curves one after the other; `None` when one of them is no piece of a polyline.
pub(crate) fn corners_of(curves: &[Curve], closed: bool) -> Option<Vec<Corner>> {
    let mut out = Vec::with_capacity(curves.len() + 1);
    for c in curves {
        match c {
            Curve::Seg { .. } => out.push(Corner::plain(c.start())),
            // a bulge of a full turn is endless: more than three quarters are two pieces
            Curve::Arc { sweep, .. } if sweep.abs() > 0.75 * TAU => {
                for half in [c.part(0.0, 0.5), c.part(0.5, 1.0)] {
                    out.push(Corner { bulge: half.bulge(), ..Corner::plain(half.start()) });
                }
            }
            Curve::Arc { .. } => out.push(Corner { bulge: c.bulge(), ..Corner::plain(c.start()) }),
            _ => return None,
        }
    }
    if !closed {
        out.push(Corner::plain(curves.last()?.end()));
    }
    Some(out)
}

/// A corner between two others where the way does not turn says nothing.
pub(crate) fn without_idle(list: &mut Vec<Corner>, closed: bool) {
    let mut i = 0;
    while i < list.len() && list.len() > 2 {
        let n = list.len();
        if !closed && (i == 0 || i == n - 1) {
            i += 1;
            continue;
        }
        let (a, b, c) = (list[(i + n - 1) % n], list[i], list[(i + 1) % n]);
        let l = dist(a.p, c.p);
        let t = if l > 0.0 { dist(a.p, b.p) / l } else { 0.0 };
        let idle = a.bulge == 0.0 && b.bulge == 0.0 && a.width == b.width && t < 1.0 && dist(lerp(a.p, c.p, t), b.p) <= 1e-9 * l;
        if idle {
            list.remove(i);
        } else {
            i += 1;
        }
    }
}
