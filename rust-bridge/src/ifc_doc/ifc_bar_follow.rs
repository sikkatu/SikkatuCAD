// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Bars after the concrete round them has got another size: every point of a bar goes with the face that is nearer to
//! it, so there is as much concrete over it as before. A bar that lies along a face moves, a tie gets longer or shorter,
//! and its length to cut with it. Bars that are not drawn along an axis move whole or stay, and the reply counts those.
use std::collections::{BTreeMap, BTreeSet};

use ifc::geometry::Transform;
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_curve::Curves;
use super::ifc_edit::{append_list, apply_pt, collect_garbage, compose, dot, guid, invert, leave_list, lin, place_delta, push, read_axis3, relations_of, slot_of, Touched, IV, V3};
use super::ifc_mep::{attr, attr_ref, attr_refs};
use super::ifc_penetration::ids_of;
use super::ifc_prism::{put_for, tidy, Own};
use super::ifc_resize::{occurrences, Shift};
use super::ifc_shape::{add, norm, sub};
use super::ifc_takeoff::Reader;
use super::ifc_walls::representation;
use super::*;

/// Shifts nearer than this are the same.
const SAME: f64 = 1e-6;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct BarsTold {
    pub moved: usize,
    pub remade: usize,
    pub left: usize,
    /// Kilograms before and after.
    pub mass: [f64; 2],
}

impl BarsTold {
    pub fn json(&self) -> J {
        // nothing summed up is -0
        let r = |x: f64| (x * 100.0).round() / 100.0 + 0.0;
        json!({"moved": self.moved, "remade": self.remade, "left": self.left, "kg": {"before": r(self.mass[0]), "after": r(self.mass[1])}})
    }
}

/// The reinforcing elements that lie in each of `hosts`.
pub(super) fn bars_in(r: &Reader, hosts: &BTreeSet<EntityId>) -> BTreeMap<EntityId, Vec<EntityId>> {
    let mut out: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
    for id in ids_of(r.m, r.schema, "IfcReinforcingElement") {
        if let Some(h) = r.host(id).filter(|h| hosts.contains(h)) {
            out.entry(h).or_default().push(id);
        }
    }
    out
}

/// One axis of a bar as the file has it: the way down to the solid, its points and what they are in.
struct Axis {
    path: Vec<EntityId>,
    /// From the frame of the points to the world.
    home: Transform,
    points: Vec<V3>,
    /// Runs of points that go together, because an arc goes through them.
    arcs: Vec<[usize; 3]>,
}

/// The axes of a bar whose body is drawn along lines of points; `None` for any other body.
fn axes_of(m: &Model, schema: &Schema, units: &ifc::geometry::units::UnitScale, id: EntityId) -> Option<Vec<Axis>> {
    let k = units.length_to_metres;
    let curves = Curves { m, schema, length: k, angle: units.angle_to_radians.unwrap_or(1.0) };
    let (shape, rep) = (attr_ref(m, schema, id, "Representation")?, representation(m, schema, id, "Body")?);
    let world = ifc::product_world_transform(m, units, id).ok()?;
    let mut out = Vec::new();
    let mut todo: Vec<(Vec<EntityId>, Transform, usize)> = attr_refs(m, schema, rep, "Items").into_iter().rev().map(|i| (vec![shape, rep, i], world, 0)).collect();
    while let Some((path, home, depth)) = todo.pop() {
        let item = *path.last()?;
        let class = m.get(item)?.type_name.to_ascii_uppercase();
        match class.as_str() {
            "IFCMAPPEDITEM" if depth < 4 => {
                let map = attr_ref(m, schema, item, "MappingSource")?;
                let to = curves.operator(attr_ref(m, schema, item, "MappingTarget")?)?;
                if to.0.iter().any(|a| (dot(*a, *a) - 1.0).abs() > 1e-6) {
                    return None;
                }
                let from = attr_ref(m, schema, map, "MappingOrigin").map_or(Some(Transform::identity()), |o| read_axis3(m, o, k).ok())?;
                let home = compose(&compose(&home, &Transform { basis: to.0, origin: to.1 }), &invert(&from));
                let inner = attr_ref(m, schema, map, "MappedRepresentation")?;
                todo.extend(attr_refs(m, schema, inner, "Items").into_iter().rev().map(|i| ([&path[..], &[map, inner, i]].concat(), home, depth + 1)));
            }
            "IFCSWEPTDISKSOLID" | "IFCSWEPTDISKSOLIDPOLYGONAL" => {
                let line = attr_ref(m, schema, item, "Directrix")?;
                let (points, arcs) = points_of(m, schema, k, &curves, line)?;
                out.push(Axis { path, home, points, arcs });
            }
            _ => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

fn points_of(m: &Model, schema: &Schema, k: f64, curves: &Curves, line: EntityId) -> Option<(Vec<V3>, Vec<[usize; 3]>)> {
    match m.get(line)?.type_name.to_ascii_uppercase().as_str() {
        "IFCPOLYLINE" => Some((attr_refs(m, schema, line, "Points").into_iter().map(|p| curves.point(p)).collect::<Option<Vec<_>>>()?, Vec::new())),
        "IFCINDEXEDPOLYCURVE" => {
            let list = attr(m, schema, attr_ref(m, schema, line, "Points")?, "CoordList")?.as_list()?.to_vec();
            let points: Vec<V3> = list
                .iter()
                .map(|p| p.as_list().map(|c| std::array::from_fn(|i| c.get(i).and_then(|x| x.unwrap_typed().as_f64()).unwrap_or(0.0) * k)))
                .collect::<Option<_>>()?;
            let mut arcs = Vec::new();
            for s in attr(m, schema, line, "Segments").and_then(|v| v.as_list()).unwrap_or_default() {
                let IV::Typed { type_name, value } = s else { return None };
                if type_name.eq_ignore_ascii_case("IFCARCINDEX") {
                    let i: Vec<usize> = value.as_list()?.iter().filter_map(|x| x.as_f64()).map(|x| x as usize).collect();
                    let [a, b, c] = i[..] else { return None };
                    let ok = |x: usize| (1..=points.len()).contains(&x);
                    if !(ok(a) && ok(b) && ok(c)) {
                        return None;
                    }
                    arcs.push([a - 1, b - 1, c - 1]);
                }
            }
            Some((points, arcs))
        }
        _ => None,
    }
}

/// By how much a point at `x` along the axis of a shift goes: with the nearer face, in the middle with the middle.
fn along(s: &Shift, x: f64) -> f64 {
    let ([a, b], [a2, b2]) = (s.from, s.to);
    let middle = (a + b) / 2.0;
    if (x - middle).abs() <= 0.02 * (b - a) {
        (a2 + b2) / 2.0 - middle
    } else if x < middle {
        a2 - a
    } else {
        b2 - b
    }
}

/// Where the points of an axis go, in the world.
fn goes(points: &[V3], arcs: &[[usize; 3]], shifts: &[Shift]) -> Option<Vec<V3>> {
    let mut by = vec![[0.0; 3]; points.len()];
    for s in shifts {
        let at: Vec<f64> = points.iter().map(|p| dot(*p, s.u)).collect();
        let mut d: Vec<f64> = at.iter().map(|x| along(s, *x)).collect();
        // the end of a hook goes with the corner that it hangs on, whatever half of the concrete it reaches into
        let n = d.len();
        if n > 2 {
            for (end, next) in [(0, 1), (n - 1, n - 2)] {
                if (at[end] - at[next]).abs() < 0.5 * (s.from[1] - s.from[0]) {
                    d[end] = d[next];
                }
            }
        }
        for (b, x) in by.iter_mut().zip(&d) {
            *b = add(*b, s.u.map(|c| c * x));
        }
    }
    // an arc whose points part is no arc of that radius any more
    let one = |a: V3, b: V3| norm(sub(a, b)) < SAME;
    arcs.iter().all(|[a, b, c]| one(by[*a], by[*b]) && one(by[*b], by[*c])).then_some(by)
}

/// How much longer the way through the points gets: its arcs stay.
fn longer(points: &[V3], by: &[V3]) -> f64 {
    points.windows(2).zip(by.windows(2)).map(|(p, d)| norm(sub(add(p[1], d[1]), add(p[0], d[0]))) - norm(sub(p[1], p[0]))).sum()
}

struct Remade {
    bar: EntityId,
    axes: Vec<Axis>,
    /// Where the points of each axis go, in its own frame.
    to: Vec<Vec<V3>>,
    longer: f64,
}

/// Moves and remakes the bars of each host by its shifts.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, k: f64, bars: &BTreeMap<EntityId, Vec<EntityId>>, shifts: &BTreeMap<EntityId, Vec<Shift>>, t: &mut Touched) -> Result<BarsTold, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let mut told = BarsTold::default();
    let mass = |m: &Model| -> Result<f64, ApiErr> {
        let r = Reader::new(m, schema, false)?;
        Ok(bars.values().flatten().map(|b| r.rebar(*b).bars.iter().map(|x| x.mass()).sum::<f64>()).sum())
    };
    if bars.is_empty() {
        return Ok(told);
    }
    told.mass[0] = mass(m)?;
    let mut whole: Vec<(EntityId, V3)> = Vec::new();
    // bars that get one new shape together share it: by their type, their solids and where the points go
    let mut remade: BTreeMap<(Option<EntityId>, Vec<EntityId>, Vec<[i64; 3]>), Vec<Remade>> = BTreeMap::new();
    let read = Reader::new(m, schema, false)?;
    for (host, list) in bars {
        let Some(shifts) = shifts.get(host) else { continue };
        for bar in list {
            let Some(axes) = axes_of(m, schema, &units, *bar) else {
                // a body of any other kind goes whole when all of it goes one way
                let corners = super::ifc_penetration::bodies(m, &[*bar], false).first().map(|b| b.corners()).unwrap_or_default();
                match goes(&corners, &[], shifts).filter(|by| !by.is_empty() && by.iter().all(|d| norm(sub(*d, by[0])) < SAME)) {
                    Some(by) if norm(by[0]) > SAME => whole.push((*bar, by[0])),
                    Some(_) => {}
                    None => told.left += 1,
                }
                continue;
            };
            let world: Vec<Vec<V3>> = axes.iter().map(|a| a.points.iter().map(|p| apply_pt(&a.home, *p)).collect()).collect();
            let Some(by) = axes.iter().zip(&world).map(|(a, w)| goes(w, &a.arcs, shifts)).collect::<Option<Vec<_>>>() else {
                told.left += 1;
                continue;
            };
            let first = by[0][0];
            if by.iter().flatten().all(|d| norm(sub(*d, first)) < SAME) {
                if norm(first) > SAME {
                    whole.push((*bar, first));
                }
                continue;
            }
            let longer = world.iter().zip(&by).map(|(w, d)| longer(w, d)).sum();
            let to: Vec<Vec<V3>> = axes.iter().zip(&by).map(|(a, d)| { let back = invert(&a.home); a.points.iter().zip(d).map(|(p, d)| add(*p, lin(&back, *d))).collect() }).collect();
            let key = (read.type_of(*bar), axes.iter().map(|a| *a.path.last().expect("an axis has a solid")).collect(), to.iter().flatten().map(|p| p.map(|x| (x * 1e6).round() as i64)).collect());
            remade.entry(key).or_default().push(Remade { bar: *bar, axes, to, longer });
        }
    }
    drop(read);

    for (bar, by) in &whole {
        place_delta(m, schema, *bar, Transform { basis: Transform::identity().basis, origin: *by }, &mut Touched::default())?;
        told.moved += 1;
        t.changed.extend(guid(m, schema, *bar));
    }
    for ((ty, _, _), list) in &remade {
        let group: BTreeSet<EntityId> = list.iter().map(|x| x.bar).collect();
        let mut own = Own::new(&group);
        let mut done = BTreeSet::new();
        for x in list {
            for (axis, to) in x.axes.iter().zip(&x.to) {
                let path = own.path(m, schema, x.bar, &axis.path);
                let solid = *path.last().expect("an axis has a solid");
                if done.insert(solid) {
                    redraw(m, schema, k, solid, to);
                }
            }
            if let Some(l) = attr(m, schema, x.bar, "BarLength").and_then(|v| v.unwrap_typed().as_f64()) {
                longer_by(m, schema, k, x.bar, l, x.longer);
            }
            told.remade += 1;
            t.changed.extend(guid(m, schema, x.bar));
        }
        if let Some(ty) = ty {
            new_type(m, schema, k, *ty, &group, list[0].longer, &own)?;
        }
    }
    told.mass[1] = mass(m)?;
    Ok(told)
}

fn longer_by(m: &mut Model, schema: &Schema, k: f64, id: EntityId, was: f64, by: f64) {
    if by.abs() > SAME {
        let class = m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default();
        if let Ok(s) = ifc::attribute_slot(schema, &class, "BarLength") {
            m.set_attribute(id, s.index, IV::Real(tidy(was * k + by, k)));
        }
    }
}

/// A new axis through `to` for a bar.
fn redraw(m: &mut Model, schema: &Schema, k: f64, solid: EntityId, to: &[V3]) {
    let Some(old) = attr_ref(m, schema, solid, "Directrix") else { return };
    let numbers = |p: &V3| IV::List(p.iter().map(|x| IV::Real(tidy(*x, k))).collect());
    let line = if m.get(old).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCPOLYLINE")) {
        let points: Vec<IV> = to.iter().map(|p| IV::Ref(push(m, "IFCCARTESIANPOINT", vec![numbers(p)]))).collect();
        push(m, "IFCPOLYLINE", vec![IV::List(points)])
    } else {
        let Some(points) = attr_ref(m, schema, old, "Points") else { return };
        let list = push(m, "IFCCARTESIANPOINTLIST3D", vec![IV::List(to.iter().map(numbers).collect())]);
        // a list may have names for its points in the newer editions
        if let Some(extra) = m.get(points).filter(|e| e.type_name.eq_ignore_ascii_case("IFCCARTESIANPOINTLIST3D")).map(|e| e.attributes.to_vec()) {
            for (i, v) in extra.into_iter().enumerate().skip(1) {
                m.set_attribute(list, i, v);
            }
        }
        let copy = m.get(old).cloned().expect("it was read");
        let line = m.push(copy);
        put_for(m, line, points, list);
        line
    };
    put_for(m, solid, old, line);
    let mut gone = vec![old];
    gone.extend(m.get(old).map(|e| e.references()).unwrap_or_default());
    collect_garbage(m, schema, gone);
}

/// The type of bars that were remade says their new length and hands out their new shape: the type itself when it has no
/// other bars, else a copy of it for them.
fn new_type(m: &mut Model, schema: &'static Schema, k: f64, ty: EntityId, group: &BTreeSet<EntityId>, longer: f64, own: &Own) -> Result<(), ApiErr> {
    let long = attr(m, schema, ty, "BarLength").and_then(|v| v.unwrap_typed().as_f64());
    let maps = attr_refs(m, schema, ty, "RepresentationMaps");
    if long.is_none() && maps.is_empty() {
        return Ok(());
    }
    let mine = if occurrences(m, schema, ty).is_subset(group) {
        ty
    } else {
        let mut e = m.get(ty).cloned().expect("the type was read");
        let class = e.type_name.to_string();
        e.attributes[slot_of(schema, &class, "GlobalId")?] = super::ifc_edit::new_global_id("bar type");
        let copy = m.push(e);
        for map in maps {
            if let Some(new) = own.copy(map) {
                put_for(m, copy, map, new);
            }
        }
        let slot = slot_of(schema, "IfcRelDefinesByType", "RelatedObjects")?;
        let mut rel: Option<EntityId> = None;
        for bar in group {
            for old in relations_of(m, schema, *bar, "IfcRelDefinesByType", "RelatedObjects")? {
                match rel {
                    Some(r) => append_list(m, r, slot, *bar),
                    None => {
                        let mut e = m.get(old).cloned().expect("the relationship was found");
                        e.attributes[slot_of(schema, "IfcRelDefinesByType", "GlobalId")?] = super::ifc_edit::new_global_id("bar type");
                        e.attributes[slot] = IV::List(vec![IV::Ref(*bar)]);
                        e.attributes[slot_of(schema, "IfcRelDefinesByType", "RelatingType")?] = IV::Ref(copy);
                        rel = Some(m.push(e));
                    }
                }
                leave_list(m, schema, old, slot, *bar);
            }
        }
        copy
    };
    if let Some(l) = long {
        longer_by(m, schema, k, mine, l, longer);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Shift = Shift { u: [1.0, 0.0, 0.0], from: [0.0, 0.4], to: [-0.05, 0.45] };

    #[test]
    fn a_tie_keeps_its_cover_and_its_hooks_their_corner() {
        // a closed tie 40 mm from every face with hooks that reach into the middle of a column 400 wide
        let p = [[0.12, 0.12, 0.0], [0.04, 0.04, 0.0], [0.36, 0.04, 0.0], [0.36, 0.36, 0.0], [0.04, 0.36, 0.0], [0.04, 0.04, 0.0], [0.23, 0.12, 0.0]];
        let by = goes(&p, &[], &[WIDE]).unwrap();
        let x: Vec<f64> = by.iter().map(|d| (d[0] * 1e6).round() / 1e6).collect();
        assert_eq!(x, [-0.05, -0.05, 0.05, 0.05, -0.05, -0.05, -0.05]);
        assert!((longer(&p, &by) - 0.2).abs() < 1e-9);
    }

    #[test]
    fn a_bar_in_the_middle_stays_there() {
        assert_eq!(along(&WIDE, 0.2), 0.0);
        assert_eq!(along(&WIDE, 0.05), -0.05);
        assert_eq!(along(&WIDE, 0.35), 0.04999999999999999);
    }

    #[test]
    fn an_arc_that_would_be_torn_is_left() {
        // a bar bent round in one half circle: its legs go apart and the circle does not
        let p = [[0.1, -1.0, 0.0], [0.1, 0.0, 0.0], [0.2, 0.1, 0.0], [0.3, 0.0, 0.0], [0.3, -1.0, 0.0]];
        assert!(goes(&p, &[[1, 2, 3]], &[WIDE]).is_none());
        assert!(goes(&p, &[], &[WIDE]).is_some());
    }
}
