// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Reinforcing bars as what they are: an axis and a radius. The bodies that are drawn are tubes round these axes, made
//! here and not by the library: it draws nothing where a bend is tighter than the bar is thick, where a rounding does
//! not fit between two corners or where the end of a bar is written past the end of its axis, and all of that is found
//! in the files of people. A bar that is there is drawn always.
//!
//! What a type or a mapped item shares is read once, however many bars have it.
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_4, FRAC_PI_6, TAU};
use std::sync::Arc;

use ifc::{EntityId, Model, Schema};

use crate::exact;

use super::ifc_curve::{Curves, Line, Round};
use super::ifc_edit::{cross, dot, is_a, unit, V3};
use super::ifc_mep::{attr, attr_ref, attr_refs};
use super::ifc_shape::sub;
use super::ifc_walls::representation;

/// One bar: its axis in the frame of the element that it belongs to, in metres.
#[derive(Clone)]
pub(super) struct Bar {
    pub axis: Line,
    pub radius: f64,
    /// The file asks for rounded corners that have no room: they are drawn sharp.
    pub sharp: bool,
}

/// The bars of a model, read as they are asked for.
pub(super) struct Bars<'a> {
    curves: Curves<'a>,
    /// What the items of a representation draw; nothing for an item that is no bar along an axis.
    items: HashMap<EntityId, Option<Arc<Vec<Bar>>>>,
}

type Place = ([V3; 3], V3);

fn put(t: &Place, p: V3) -> V3 {
    let ([x, y, z], o) = t;
    [0, 1, 2].map(|k| x[k] * p[0] + y[k] * p[1] + z[k] * p[2] + o[k])
}

fn turned(t: &Place, d: V3) -> V3 {
    let ([x, y, z], _) = t;
    [0, 1, 2].map(|k| x[k] * d[0] + y[k] * d[1] + z[k] * d[2])
}

impl Bar {
    fn placed(&self, t: &Place) -> Bar {
        // how much the place makes everything longer
        let s = exact::pow(dot(t.0[0], t.0[0]) * dot(t.0[1], t.0[1]) * dot(t.0[2], t.0[2]), 1.0 / 6.0);
        Bar {
            axis: Line {
                points: self.axis.points.iter().map(|p| put(t, *p)).collect(),
                length: self.axis.length * s,
                arcs: self.axis.arcs.iter().map(|r| Round { centre: put(t, r.centre), x: turned(t, r.x), y: turned(t, r.y), ..r.clone() }).collect(),
            },
            radius: self.radius * s,
            sharp: self.sharp,
        }
    }
}

impl<'a> Bars<'a> {
    pub fn new(m: &'a Model, schema: &'a Schema, units: &ifc::geometry::units::UnitScale) -> Bars<'a> {
        Bars { curves: Curves { m, schema, length: units.length_to_metres, angle: units.angle_to_radians.unwrap_or(1.0) }, items: HashMap::new() }
    }

    /// The bars of an element; `None` when its body, or a part of it, is not drawn as bars along axes.
    pub fn of(&mut self, id: EntityId) -> Option<Vec<Bar>> {
        let (m, schema) = (self.curves.m, self.curves.schema);
        let items = attr_refs(m, schema, representation(m, schema, id, "Body")?, "Items");
        let mut out = Vec::new();
        for i in items {
            out.extend(self.item(i, 0)?.iter().cloned());
        }
        (!out.is_empty()).then_some(out)
    }

    fn item(&mut self, item: EntityId, depth: usize) -> Option<Arc<Vec<Bar>>> {
        if let Some(known) = self.items.get(&item) {
            return known.clone();
        }
        let read = if depth > 4 { None } else { self.read(item, depth).map(Arc::new) };
        self.items.insert(item, read.clone());
        read
    }

    fn read(&mut self, item: EntityId, depth: usize) -> Option<Vec<Bar>> {
        let (m, schema) = (self.curves.m, self.curves.schema);
        let is = |class: &str| schema.entity(class).is_some() && is_a(m, schema, item, class);
        let k = self.curves.length;
        let real = |of: EntityId, name: &str| attr(m, schema, of, name).and_then(|v| v.unwrap_typed().as_f64()).map(|x| x * k).filter(|x| *x > 0.0);
        if is("IfcMappedItem") {
            let map = attr_ref(m, schema, item, "MappingSource")?;
            let drawn = attr_refs(m, schema, attr_ref(m, schema, map, "MappedRepresentation")?, "Items");
            let target = self.curves.operator(attr_ref(m, schema, item, "MappingTarget")?)?;
            let origin = attr_ref(m, schema, map, "MappingOrigin").and_then(|o| self.curves.operator(o));
            let mut out = Vec::new();
            for i in drawn {
                for b in self.item(i, depth + 1)?.iter() {
                    // the origin of the map comes to the target
                    let b = match &origin {
                        Some((axes, o)) => {
                            let back = |k: usize| [axes[0][k], axes[1][k], axes[2][k]];
                            let inverse = [back(0), back(1), back(2)];
                            b.placed(&(inverse, turned(&(inverse, [0.0; 3]), o.map(|x| -x))))
                        }
                        None => b.clone(),
                    };
                    out.push(b.placed(&target));
                }
            }
            return Some(out);
        }
        // where a bar begins and ends on its axis (StartParam, EndParam) is not asked: programs count along the axis in
        // their own ways, and a bar is as long as the axis that was drawn for it
        if is("IfcSweptDiskSolid") {
            let line = self.curves.line(attr_ref(m, schema, item, "Directrix")?)?;
            let radius = real(item, "Radius")?;
            let fillet = if is("IfcSweptDiskSolidPolygonal") { real(item, "FilletRadius") } else { None };
            let round = fillet.map(|r| line.rounded(r));
            let sharp = matches!(round, Some(None));
            return Some(vec![Bar { axis: round.flatten().unwrap_or(line), radius, sharp }]);
        }
        if is("IfcExtrudedAreaSolid") {
            let profile = attr_ref(m, schema, item, "SweptArea")?;
            if !is_a(m, schema, profile, "IfcCircleProfileDef") {
                return None;
            }
            let (radius, depth) = (real(profile, "Radius")?, real(item, "Depth")?);
            let along = self.curves.direction(attr_ref(m, schema, item, "ExtrudedDirection")?)?;
            let at = attr_ref(m, schema, profile, "Position").and_then(|p| self.curves.point(attr_ref(m, schema, p, "Location")?)).unwrap_or([0.0; 3]);
            let to = [0, 1, 2].map(|k| at[k] + along[k] * depth);
            let bar = Bar { axis: Line { points: vec![at, to], length: depth, arcs: Vec::new() }, radius, sharp: false };
            return Some(vec![match attr_ref(m, schema, item, "Position") {
                Some(p) => bar.placed(&self.curves.operator(p)?),
                None => bar,
            }]);
        }
        None
    }
}

/// How finely bars are drawn. A tablet has to hold them all: where there are very many, each has fewer faces.
#[derive(Clone, Copy)]
pub(super) struct Detail {
    crowd: bool,
}

impl Detail {
    pub fn of(bars: usize) -> Detail {
        Detail { crowd: bars > 20_000 }
    }

    /// The angle of one step of a bend.
    fn step(self) -> f64 {
        if self.crowd { FRAC_PI_4 } else { FRAC_PI_6 }
    }

    /// How many flat sides a tube of this radius has: thin bars are many, thick ones are looked at.
    pub fn sides(self, radius: f64) -> usize {
        if self.crowd { 4 } else { sides(radius) }
    }
}

fn sides(radius: f64) -> usize {
    match radius {
        r if r < 0.0055 => 6,
        r if r < 0.0135 => 8,
        _ => 10,
    }
}

/// The corners that a tube goes through: the points of the straight parts, and a bend in steps.
fn way(axis: &Line, step: f64) -> Vec<V3> {
    let mut out: Vec<V3> = Vec::new();
    let mut add = |p: V3| {
        if out.last().is_none_or(|q| { let d = sub(p, *q); dot(d, d) > 1e-12 }) {
            out.push(p);
        }
    };
    let mut next = 0;
    for r in &axis.arcs {
        axis.points[next.min(r.first)..r.first].iter().for_each(|p| add(*p));
        let n = (r.sweep.abs() / step - 1e-6).ceil().max(1.0) as usize;
        (0..=n).for_each(|i| add(r.at(r.from + r.sweep * i as f64 / n as f64)));
        next = r.last + 1;
    }
    axis.points[next.min(axis.points.len())..].iter().for_each(|p| add(*p));
    out
}

/// The tube round a bar: rings of `n` points, one after another, each joined to the next, and a lid at both ends. The
/// first point of every ring is the `n * k`-th: whoever draws the tube finds the axis again as the middle of a ring.
pub(super) fn tube(bar: &Bar, n: usize, detail: Detail, pos: &mut Vec<f32>, idx: &mut Vec<u32>) {
    let p = way(&bar.axis, detail.step());
    if p.len() < 2 {
        return;
    }
    let dirs: Vec<V3> = p.windows(2).filter_map(|w| unit(sub(w[1], w[0]))).collect();
    if dirs.len() + 1 != p.len() {
        return;
    }
    let first = (pos.len() / 3) as u32;
    // the points of a ring from its middle, always square to the way they come along
    let d = dirs[0];
    let u = unit(cross(d, if d[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] })).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross(d, u);
    let mut ring: Vec<V3> = (0..n).map(|i| { let (s, c) = exact::sin_cos(TAU * i as f64 / n as f64); [0, 1, 2].map(|k| (u[k] * c + v[k] * s) * bar.radius) }).collect();
    let mut rings = 0u32;
    let mut lay = |at: V3, ring: &[V3]| {
        ring.iter().for_each(|w| (0..3).for_each(|k| pos.push((at[k] + w[k]) as f32)));
        rings += 1;
    };
    lay(p[0], &ring);
    for i in 1..p.len() - 1 {
        let (a, b) = (dirs[i - 1], dirs[i]);
        let flat = |w: V3, along: V3, to: V3| { let l = dot(w, to) / dot(along, to); [0, 1, 2].map(|k| w[k] - along[k] * l) };
        match unit([0, 1, 2].map(|k| a[k] + b[k])).filter(|m| dot(*m, a) > 0.25) {
            // the ring lies in the plane between the two ways, so that the tube is as thick after the corner as before it
            Some(m) => {
                let between: Vec<V3> = ring.iter().map(|w| flat(*w, a, m)).collect();
                lay(p[i], &between);
                ring = between.iter().map(|w| flat(*w, b, b)).collect();
            }
            // it all but turns back: the way in has its own end
            None => {
                lay(p[i], &ring);
                ring = ring.iter().map(|w| flat(*w, b, b)).map(|w| unit(w).map_or(w, |w| w.map(|x| x * bar.radius))).collect();
                lay(p[i], &ring);
            }
        }
    }
    lay(p[p.len() - 1], &ring);
    let n = n as u32;
    for r in 0..rings - 1 {
        for i in 0..n {
            let (a, b) = (first + r * n + i, first + r * n + (i + 1) % n);
            idx.extend([a, b, b + n, a, b + n, a + n]);
        }
    }
    let last = first + (rings - 1) * n;
    for i in 1..n - 1 {
        idx.extend([first, first + i + 1, first + i]);
        idx.extend([last, last + i, last + i + 1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight(points: &[V3]) -> Line {
        let length = points.windows(2).map(|w| { let d = sub(w[1], w[0]); dot(d, d).sqrt() }).sum();
        Line { points: points.to_vec(), length, arcs: Vec::new() }
    }

    /// The volume of a tube, when every edge of it is there twice, once each way.
    fn volume(bar: &Bar) -> f64 {
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        tube(bar, 8, Detail::of(1), &mut pos, &mut idx);
        let p = |i: u32| [0, 1, 2].map(|k| pos[3 * i as usize + k] as f64);
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for t in idx.chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
            }
        }
        assert!(edges.values().all(|n| *n == 0), "the tube has a hole");
        idx.chunks_exact(3).map(|t| dot(p(t[0]), cross(p(t[1]), p(t[2])))).sum::<f64>() / 6.0
    }

    #[test]
    fn a_tube_is_closed_and_as_thick_after_a_corner_as_before() {
        // the area of an eight-sided ring of radius r
        let ring = |r: f64| 8.0 / 2.0 * r * r * (TAU / 8.0).sin();
        let bar = |points: &[V3]| Bar { axis: straight(points), radius: 0.006, sharp: false };
        for way in [
            vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
            vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [2.0, 1.0, 0.5]],
            // a stirrup that ends where it began
            vec![[0.0, 0.0, 1.0], [0.3, 0.0, 1.0], [0.3, 0.4, 1.0], [0.0, 0.4, 1.0], [0.0, 0.0, 1.0]],
        ] {
            let b = bar(&way);
            let (got, want) = (volume(&b), ring(0.006) * b.axis.length);
            assert!((got / want - 1.0).abs() < 0.001, "{got} for {want}");
        }
        // it turns straight back on itself: there is no room for a corner, and it is drawn all the same
        assert!(volume(&bar(&[[0.0; 3], [1.0, 0.0, 0.0], [0.2, 0.0, 0.0]])) > 0.0);
    }

    #[test]
    fn corners_are_rounded_where_that_fits() {
        let l = straight(&[[0.0; 3], [1.0, 0.0, 0.0], [1.0, 0.5, 0.0]]);
        let r = l.rounded(0.05).expect("it fits");
        assert!((r.length - (1.5 - 0.1 + 0.05 * TAU / 4.0)).abs() < 1e-9, "{}", r.length);
        assert_eq!(r.arcs.len(), 1);
        assert!(r.points.iter().all(|p| p[0] < 1.0 + 1e-9 && p[1] > -1e-9));
        assert!(l.rounded(0.6).is_none());
    }
}
