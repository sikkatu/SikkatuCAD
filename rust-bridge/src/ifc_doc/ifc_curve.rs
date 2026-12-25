// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The curves of a model as points and with their exact length: the axis of a reinforcing bar, the line of a grid axis.
//! Points and lengths are in metres, in the coordinates that the curve is written in. A curve of a kind that is not here
//! (a spline) is `None`: whoever asks measures the body instead.
use std::f64::consts::TAU;

use ifc::{EntityId, Model, Schema, Value as IV};

use super::ifc_edit::{cross, dot, is_a, unit, V3};
use super::ifc_mep::{attr, attr_enum, attr_ref, attr_refs};
use super::ifc_shape::sub;

/// Straight pieces for a whole turn.
const TURN: f64 = 48.0;

pub(super) struct Line {
    pub points: Vec<V3>,
    pub length: f64,
}

pub(super) struct Curves<'a> {
    pub m: &'a Model,
    pub schema: &'a Schema,
    /// Metres in a unit of length, radians in a unit of angle.
    pub length: f64,
    pub angle: f64,
}

fn far(a: V3, b: V3) -> f64 {
    let d = sub(b, a);
    dot(d, d).sqrt()
}

/// The way through `points`, straight from each to the next.
fn straight(points: Vec<V3>) -> Option<Line> {
    let length = points.windows(2).map(|w| far(w[0], w[1])).sum();
    (points.len() > 1).then_some(Line { points, length })
}

/// A part of a circle: its centre, two axes of the length of the radius, from an angle on over `sweep`.
fn arc(centre: V3, x: V3, y: V3, from: f64, sweep: f64) -> Line {
    let n = (sweep.abs() / TAU * TURN).ceil().max(1.0) as usize;
    let at = |a: f64| [0, 1, 2].map(|k| centre[k] + x[k] * a.cos() + y[k] * a.sin());
    Line { points: (0..=n).map(|i| at(from + sweep * i as f64 / n as f64)).collect(), length: dot(x, x).sqrt() * sweep.abs() }
}

/// The arc from `a` over `b` to `c`; straight when the three lie on a line.
fn arc_over(a: V3, b: V3, c: V3) -> Option<Line> {
    let (u, v) = (sub(b, a), sub(c, a));
    let n = cross(u, v);
    let nn = dot(n, n);
    if nn < 1e-18 {
        return straight(vec![a, c]);
    }
    // the centre from the two sides
    let (uu, vv) = (dot(u, u), dot(v, v));
    let to = [0, 1, 2].map(|k| {
        let (p, q) = (cross(v, n), cross(n, u));
        (p[k] * uu + q[k] * vv) / (2.0 * nn)
    });
    let centre = [0, 1, 2].map(|k| a[k] + to[k]);
    let x = sub(a, centre);
    let y = cross(n, x).map(|w| w / nn.sqrt());
    let angle = |p: V3| {
        let d = sub(p, centre);
        dot(d, y).atan2(dot(d, x)).rem_euclid(TAU)
    };
    Some(arc(centre, x, y, 0.0, angle(c)))
}

impl Curves<'_> {
    fn number(&self, id: EntityId, name: &str) -> Option<f64> {
        attr(self.m, self.schema, id, name)?.unwrap_typed().as_f64()
    }

    fn numbers(&self, id: EntityId, name: &str) -> Option<Vec<f64>> {
        attr(self.m, self.schema, id, name)?.as_list()?.iter().map(|x| x.unwrap_typed().as_f64()).collect()
    }

    pub fn point(&self, id: EntityId) -> Option<V3> {
        let c = self.numbers(id, "Coordinates")?;
        Some([0, 1, 2].map(|k| c.get(k).copied().unwrap_or(0.0) * self.length))
    }

    fn direction(&self, id: EntityId) -> Option<V3> {
        let c = self.numbers(id, "DirectionRatios")?;
        unit([0, 1, 2].map(|k| c.get(k).copied().unwrap_or(0.0)))
    }

    /// The origin and the axes X and Y of a placement of two or three dimensions.
    fn frame(&self, id: EntityId) -> Option<(V3, V3, V3)> {
        let of = |name: &str| attr_ref(self.m, self.schema, id, name);
        let at = self.point(of("Location")?)?;
        let z = of("Axis").and_then(|a| self.direction(a)).unwrap_or([0.0, 0.0, 1.0]);
        let toward = of("RefDirection").and_then(|a| self.direction(a)).unwrap_or(if z[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] });
        let along = dot(toward, z);
        let x = unit([0, 1, 2].map(|k| toward[k] - z[k] * along))?;
        Some((at, x, cross(z, x)))
    }

    /// The curve `id` as points; `None` for a kind that is not known or is damaged.
    pub fn line(&self, id: EntityId) -> Option<Line> {
        self.of(id, 0)
    }

    fn of(&self, id: EntityId, depth: usize) -> Option<Line> {
        if depth > 6 {
            return None;
        }
        let is = |class: &str| self.schema.entity(class).is_some() && is_a(self.m, self.schema, id, class);
        if is("IfcPolyline") {
            return straight(attr_refs(self.m, self.schema, id, "Points").into_iter().map(|p| self.point(p)).collect::<Option<_>>()?);
        }
        if is("IfcIndexedPolyCurve") {
            return self.indexed(id);
        }
        if is("IfcTrimmedCurve") {
            return self.trimmed(id);
        }
        if is("IfcCompositeCurve") {
            let mut out = Line { points: Vec::new(), length: 0.0 };
            for s in attr_refs(self.m, self.schema, id, "Segments") {
                let mut part = self.of(attr_ref(self.m, self.schema, s, "ParentCurve")?, depth + 1)?;
                if matches!(attr(self.m, self.schema, s, "SameSense"), Some(IV::Bool(false))) {
                    part.points.reverse();
                }
                let again = out.points.last().is_some_and(|p| far(*p, part.points[0]) < 1e-6);
                out.points.extend(part.points.into_iter().skip(usize::from(again)));
                out.length += part.length;
            }
            return (out.points.len() > 1).then_some(out);
        }
        if is("IfcCircle") {
            let (at, x, y) = self.frame(attr_ref(self.m, self.schema, id, "Position")?)?;
            let r = self.number(id, "Radius")? * self.length;
            return (r > 0.0).then(|| arc(at, x.map(|v| v * r), y.map(|v| v * r), 0.0, TAU));
        }
        None
    }

    fn indexed(&self, id: EntityId) -> Option<Line> {
        let list = attr_ref(self.m, self.schema, id, "Points")?;
        let rows = attr(self.m, self.schema, list, "CoordList")?.as_list()?;
        let all: Vec<V3> = rows
            .iter()
            .map(|r| {
                let r = r.as_list()?;
                let at = |k: usize| r.get(k).map_or(Some(0.0), |x| x.unwrap_typed().as_f64()).map(|x| x * self.length);
                Some([at(0)?, at(1)?, at(2)?])
            })
            .collect::<Option<_>>()?;
        let Some(segments) = attr(self.m, self.schema, id, "Segments").and_then(|s| s.as_list()) else { return straight(all) };
        let mut out = Line { points: Vec::new(), length: 0.0 };
        for s in segments {
            let places: Vec<V3> = s.unwrap_typed().as_list()?.iter().map(|i| all.get((i.unwrap_typed().as_f64()? as usize).checked_sub(1)?).copied()).collect::<Option<_>>()?;
            let bent = matches!(s, IV::Typed { type_name, .. } if type_name.eq_ignore_ascii_case("IFCARCINDEX"));
            let part = if bent { arc_over(*places.first()?, *places.get(1)?, *places.get(2)?)? } else { straight(places)? };
            out.points.extend(part.points.into_iter().skip(usize::from(!out.points.is_empty())));
            out.length += part.length;
        }
        (out.points.len() > 1).then_some(out)
    }

    fn trimmed(&self, id: EntityId) -> Option<Line> {
        let basis = attr_ref(self.m, self.schema, id, "BasisCurve")?;
        let end = |name: &str| -> (Option<f64>, Option<V3>) {
            let list = attr(self.m, self.schema, id, name).and_then(|x| x.as_list()).unwrap_or_default();
            (list.iter().find_map(|x| if x.as_ref_id().is_none() { x.unwrap_typed().as_f64() } else { None }), list.iter().find_map(|x| self.point(x.as_ref_id()?)))
        };
        let (a, b) = (end("Trim1"), end("Trim2"));
        let by_point = attr_enum(self.m, self.schema, id, "MasterRepresentation").as_deref() == Some("CARTESIAN");
        let is = |class: &str| is_a(self.m, self.schema, basis, class);
        if is("IfcLine") {
            let from = self.point(attr_ref(self.m, self.schema, basis, "Pnt")?)?;
            let dir = attr_ref(self.m, self.schema, basis, "Dir")?;
            let d = self.direction(attr_ref(self.m, self.schema, dir, "Orientation")?)?;
            let step = self.number(dir, "Magnitude")? * self.length;
            let at = |t: (Option<f64>, Option<V3>)| t.1.filter(|_| by_point || t.0.is_none()).or_else(|| t.0.map(|t| [0, 1, 2].map(|k| from[k] + d[k] * step * t)));
            return straight(vec![at(a)?, at(b)?]);
        }
        if !is("IfcCircle") {
            return None;
        }
        let (at, x, y) = self.frame(attr_ref(self.m, self.schema, basis, "Position")?)?;
        let r = self.number(basis, "Radius")? * self.length;
        let angle = |t: (Option<f64>, Option<V3>)| {
            let of = |p: V3| dot(sub(p, at), y).atan2(dot(sub(p, at), x));
            t.1.filter(|_| by_point || t.0.is_none()).map(of).or_else(|| t.0.map(|t| t * self.angle))
        };
        let (from, to) = (angle(a)?, angle(b)?);
        let forth = !matches!(attr(self.m, self.schema, id, "SenseAgreement"), Some(IV::Bool(false)));
        let turn = |x: f64| if x.rem_euclid(TAU) < 1e-9 { TAU } else { x.rem_euclid(TAU) };
        let sweep = if forth { turn(to - from) } else { -turn(from - to) };
        (r > 0.0).then(|| arc(at, x.map(|v| v * r), y.map(|v| v * r), from, sweep))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arc_over_three_points_is_as_long_as_its_circle_says() {
        let l = arc_over([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]).unwrap();
        assert!((l.length - std::f64::consts::PI).abs() < 1e-9, "{}", l.length);
        // the long way round, and in a plane that stands
        let (s, c) = (-0.5f64).sin_cos();
        let l = arc_over([5.0, 2.0, 2.0], [5.0, 0.0, 2.0], [5.0, 1.0 + c, 2.0 + s]).unwrap();
        assert!((l.length - (TAU - 0.5)).abs() < 1e-6, "{}", l.length);
        assert!(l.points.iter().all(|p| (far(*p, [5.0, 1.0, 2.0]) - 1.0).abs() < 1e-9));
        assert_eq!(arc_over([0.0; 3], [1.0, 0.0, 0.0], [3.0, 0.0, 0.0]).unwrap().points.len(), 2);
    }
}
