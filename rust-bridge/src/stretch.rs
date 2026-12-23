// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `stretch`: what lies in a frame is moved, and the lines that leave the frame follow with their other end where it was. So
//! a wall of an old plan is carried aside with its doors, the walls that end at it grow, and the dimensions show the new
//! numbers.
use acadrust::entities::{BoundaryEdge, Dimension, EntityType};
use acadrust::types::{Handle, Vector2, Vector3};
use serde_json::{json, Value};

use crate::draw_ops::{key_of, parse_handle};
use crate::ifc_doc::ApiErr;
use crate::modify::{number, Held, Plan, Sheet};
use crate::outline::{corners, upright, with_corners};
use crate::plane_curves::{dist, touch, Bounds, Curve};
use crate::refusal::Refusal;

/// The most lines that a preview shows.
const MAX_SHOWN: usize = 3000;

/// A frame and the way that what lies in it goes.
struct Carry {
    frame: Bounds,
    d: [f64; 2],
}

impl Carry {
    fn has(&self, x: f64, y: f64) -> bool {
        x >= self.frame[0] && y >= self.frame[1] && x <= self.frame[2] && y <= self.frame[3]
    }

    fn point(&self, p: &mut Vector3) -> bool {
        let inside = self.has(p.x, p.y);
        if inside {
            p.x += self.d[0];
            p.y += self.d[1];
        }
        inside
    }

    fn flat(&self, p: &mut Vector2) -> bool {
        let inside = self.has(p.x, p.y);
        if inside {
            p.x += self.d[0];
            p.y += self.d[1];
        }
        inside
    }

    /// The same seen from below, for an object whose plane faces down.
    fn mirrored(&self) -> Carry {
        Carry { frame: [-self.frame[2], self.frame[1], -self.frame[0], self.frame[3]], d: [-self.d[0], self.d[1]] }
    }

    /// The object as it is after the move; `Ok(None)`: nothing of it lies in the frame; `Err`: it cannot be stretched.
    fn object(&self, e: &EntityType) -> Result<Option<EntityType>, ()> {
        let whole = |anchor: Vector3| {
            let mut e = e.clone();
            self.has(anchor.x, anchor.y).then(|| {
                e.as_entity_mut().translate(Vector3::new(self.d[0], self.d[1], 0.0));
                e
            })
        };
        let done = |moved: usize, e: EntityType| Ok((moved > 0).then_some(e));
        Ok(match e {
            EntityType::Text(t) => whole(t.insertion_point),
            EntityType::MText(t) => whole(t.insertion_point),
            EntityType::Insert(i) => whole(i.insert_point),
            EntityType::Point(p) => whole(p.location),
            EntityType::Ellipse(x) => whole(x.center),
            EntityType::Circle(_) => match upright(e).ok_or(())? {
                EntityType::Circle(c) => whole(c.center),
                _ => None,
            },
            EntityType::Line(l) => {
                let mut l = l.clone();
                let n = usize::from(self.point(&mut l.start)) + usize::from(self.point(&mut l.end));
                if l.start == l.end {
                    return Err(());
                }
                return done(n, EntityType::Line(l));
            }
            EntityType::Arc(_) => {
                let up = upright(e).ok_or(())?;
                let held = Held::of_object(&up).ok_or(())?;
                let (a, b) = (held.curves[0].start(), held.curves[0].end());
                let to = |p: [f64; 2]| if self.has(p[0], p[1]) { [p[0] + self.d[0], p[1] + self.d[1]] } else { p };
                let (c, d) = (to(a), to(b));
                match (a != c, b != d) {
                    (false, false) => None,
                    (true, true) => {
                        let mut e = e.clone();
                        e.as_entity_mut().translate(Vector3::new(self.d[0], self.d[1], 0.0));
                        Some(e)
                    }
                    _ => {
                        // the bend keeps its height over the chord
                        let (l, m) = (dist(a, b), dist(c, d));
                        let bulge = held.curves[0].bulge();
                        let EntityType::Arc(mut arc) = up else { return Err(()) };
                        let Curve::Arc { c: centre, r, a0, sweep } = Curve::bulged(c, d, bulge * l / m) else { return Err(()) };
                        if !r.is_finite() || m == 0.0 {
                            return Err(());
                        }
                        (arc.center.x, arc.center.y, arc.radius) = (centre[0], centre[1], r);
                        arc.start_angle = a0.rem_euclid(std::f64::consts::TAU);
                        arc.end_angle = (a0 + sweep).rem_euclid(std::f64::consts::TAU);
                        Some(EntityType::Arc(arc))
                    }
                }
            }
            EntityType::LwPolyline(_) | EntityType::Polyline2D(_) => {
                let up = upright(e).ok_or(())?;
                let (mut list, closed) = corners(&up).ok_or(())?;
                let mut n = 0;
                for c in &mut list {
                    if self.has(c.p[0], c.p[1]) {
                        c.p = [c.p[0] + self.d[0], c.p[1] + self.d[1]];
                        n += 1;
                    }
                }
                return done(n, with_corners(&up, &list, closed));
            }
            EntityType::Polyline3D(p) => {
                let mut p = p.clone();
                let n = p.vertices.iter_mut().map(|v| usize::from(self.point(&mut v.position))).sum();
                return done(n, EntityType::Polyline3D(p));
            }
            EntityType::Spline(s) => {
                let mut s = s.clone();
                let n: usize = s.control_points.iter_mut().chain(s.fit_points.iter_mut()).map(|p| usize::from(self.point(p))).sum();
                return done(n, EntityType::Spline(s));
            }
            EntityType::Leader(l) => {
                let mut l = l.clone();
                let n = l.vertices.iter_mut().map(|p| usize::from(self.point(p))).sum();
                return done(n, EntityType::Leader(l));
            }
            EntityType::Hatch(_) => return self.hatch(e),
            EntityType::Dimension(_) => return self.dimension(e),
            _ => {
                let b = e.as_entity().bounding_box();
                let inside = self.has(b.min.x, b.min.y) && self.has(b.max.x, b.max.y);
                if !inside && touch(&[b.min.x, b.min.y, b.max.x, b.max.y], &self.frame, 0.0) {
                    return Err(());
                }
                whole(Vector3::new((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0, 0.0)).filter(|_| inside)
            }
        })
    }

    /// The outline of a hatch goes with the lines round it.
    fn hatch(&self, e: &EntityType) -> Result<Option<EntityType>, ()> {
        let EntityType::Hatch(h) = e else { return Err(()) };
        let mut h = h.clone();
        if h.normal.x.abs() > 1e-9 || h.normal.y.abs() > 1e-9 {
            return Err(());
        }
        let below = self.mirrored();
        let k = if h.normal.z < 0.0 { &below } else { self };
        let mut n = 0;
        for edge in h.paths.iter_mut().flat_map(|p| p.edges.iter_mut()) {
            // a bend goes as a whole or stays
            let mut round = |c: &mut Vector2, r: f64| {
                let (x, y) = (k.has(c.x - r, c.y - r), k.has(c.x + r, c.y + r));
                let apart = !touch(&[c.x - r, c.y - r, c.x + r, c.y + r], &k.frame, 0.0);
                if x && y {
                    n += usize::from(k.flat(c));
                    Ok(())
                } else if apart { Ok(()) } else { Err(()) }
            };
            match edge {
                BoundaryEdge::CircularArc(a) => round(&mut a.center, a.radius)?,
                BoundaryEdge::EllipticArc(a) => {
                    let r = a.major_axis_endpoint.x.hypot(a.major_axis_endpoint.y);
                    round(&mut a.center, r)?;
                }
                BoundaryEdge::Line(l) => n += usize::from(k.flat(&mut l.start)) + usize::from(k.flat(&mut l.end)),
                BoundaryEdge::Polyline(p) => n += p.vertices.iter_mut().map(|v| usize::from(k.point(v))).sum::<usize>(),
                BoundaryEdge::Spline(s) => {
                    n += s.control_points.iter_mut().map(|v| usize::from(k.point(v))).sum::<usize>();
                    s.fit_points.iter_mut().for_each(|v| {
                        k.flat(v);
                    });
                }
            }
        }
        for s in &mut h.seed_points {
            k.flat(s);
        }
        Ok((n > 0).then_some(EntityType::Hatch(h)))
    }

    /// A dimension between two points measures them where they are now.
    fn dimension(&self, e: &EntityType) -> Result<Option<EntityType>, ()> {
        let EntityType::Dimension(d) = e else { return Err(()) };
        let mut d = d.clone();
        let points = match &mut *d {
            Dimension::Aligned(x) => [&mut x.first_point, &mut x.second_point, &mut x.definition_point],
            Dimension::Linear(x) => [&mut x.first_point, &mut x.second_point, &mut x.definition_point],
            _ => {
                let b = e.as_entity().bounding_box();
                let whole = self.has(b.min.x, b.min.y) && self.has(b.max.x, b.max.y);
                if !whole {
                    return if touch(&[b.min.x, b.min.y, b.max.x, b.max.y], &self.frame, 0.0) { Err(()) } else { Ok(None) };
                }
                let mut e = e.clone();
                e.as_entity_mut().translate(Vector3::new(self.d[0], self.d[1], 0.0));
                return Ok(Some(e));
            }
        };
        let [a, b, line] = points;
        let ends = usize::from(self.point(a)) + usize::from(self.point(b));
        let n = ends + usize::from(self.point(line));
        if n == 0 {
            return Ok(None);
        }
        if ends == 2 && n == 3 {
            let mut e = e.clone();
            e.as_entity_mut().translate(Vector3::new(self.d[0], self.d[1], 0.0));
            return Ok(Some(e));
        }
        crate::dim_build::measured_anew(&mut d);
        Ok(Some(EntityType::Dimension(d)))
    }
}

/// `stretch {box, dx, dy}` of all that is seen, or of the `targets` only.
pub(crate) fn stretch(sheet: &Sheet, targets: &[Handle], p: &Value) -> Result<Plan, ApiErr> {
    let frame: Option<Vec<f64>> = p.get("box").and_then(|x| x.as_array()).filter(|a| a.len() == 4).and_then(|a| a.iter().map(|x| x.as_f64().filter(|x| x.is_finite())).collect());
    let f = frame.ok_or_else(|| ApiErr::from(Refusal::bad("missing", "params need \"box\": [x0, y0, x1, y1]").param("params.box")))?;
    let carry = Carry {
        frame: [f[0].min(f[2]), f[1].min(f[3]), f[0].max(f[2]), f[1].max(f[3])],
        d: [number(p, "dx")?.unwrap_or(0.0), number(p, "dy")?.unwrap_or(0.0)],
    };
    if carry.d == [0.0, 0.0] {
        return Err(Refusal::bad("nothing_changes", "stretch needs a dx or a dy").into());
    }
    let named: std::collections::HashSet<&Handle> = targets.iter().collect();
    let mut plan = Plan::default();
    let mut left = Vec::new();
    for h in sheet.touching(&carry.frame) {
        let Some(e) = sheet.doc.get_entity(h).filter(|e| sheet.may_change(&e.common().layer)) else { continue };
        if !named.is_empty() && !named.contains(&h) {
            continue;
        }
        match carry.object(e) {
            Ok(Some(new)) => {
                if plan.come.len() < MAX_SHOWN {
                    plan.come.extend(Held::of_object(&new).map(|o| o.curves).unwrap_or_default());
                }
                plan.changed.push((h, new));
            }
            Ok(None) => {}
            Err(()) => left.push(key_of(h)),
        }
    }
    if plan.changed.is_empty() {
        return Err(Refusal::bad("nothing_there", "nothing in the frame can be stretched").into());
    }
    plan.info.insert("stretched".into(), json!(plan.changed.len()));
    plan.info.insert("left".into(), json!(left));
    Ok(plan)
}

/// The handle of an object of the scene that is one of the drawing itself.
pub(crate) fn own_handle(h: &str) -> Option<Handle> {
    parse_handle(h.split('/').next()?).ok()
}
