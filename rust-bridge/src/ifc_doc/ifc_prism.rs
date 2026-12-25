// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The body of an element that is an outline pushed along a direction: where its faces are, and the same body with its
//! faces somewhere else. Slabs, columns, beams, footings and the openings in them are such bodies in almost every file;
//! the sizes of `ifc_resize.rs` are set here.
//!
//! What a body is made of may belong to other elements as well: a shape that a type hands out, a profile that a program
//! wrote once. [`Own`] gives the elements that change a copy of what the others keep.
use std::collections::{BTreeSet, HashMap};

use ifc::geometry::Transform;
use ifc::{EntityId, Model, Schema};

use super::ifc_curve::Curves;
use super::ifc_edit::{apply_pt, collect_garbage, compose, dot, invert, is_a, lin, push, read_axis3, snap, unit, IV, V3};
use super::ifc_mep::{attr, attr_ref, attr_refs};
use super::ifc_walls::representation;
use super::*;
use crate::refusal::Refusal;

/// Which measure of the body: a side of its outline, or the way that the outline is pushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Way {
    X,
    Y,
    Depth,
}

pub(super) const WAYS: [Way; 3] = [Way::X, Way::Y, Way::Depth];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    /// A rectangle, whether the file calls it one or draws its four sides.
    Rect,
    Round,
    /// Any other outline: only its depth has a size of its own.
    Outline,
}

#[derive(Clone)]
pub(super) struct Prism {
    pub solid: EntityId,
    /// From the shape of the element down to the solid.
    pub path: Vec<EntityId>,
    pub form: Form,
    profile: EntityId,
    /// The frame of the representation that holds the solid, in the world.
    home: Transform,
    /// The frame of the solid in its representation.
    frame: Transform,
    /// The middle of the outline and its X side, in the frame of the solid.
    centre: [f64; 2],
    turn: [f64; 2],
    sides: [f64; 2],
    /// Where the outline is pushed, in the frame of the solid.
    push: V3,
    depth: f64,
}

/// Why the size of a body cannot be set, for the person: the word of the file for what it is made of.
fn other_body(what: &str) -> ApiErr {
    Refusal::new("not_supported_for_format", "body_not_extruded", format!("the body of the element is not one outline pushed along a direction ({what}): its size cannot be set")).param(what).into()
}

fn real(m: &Model, schema: &Schema, id: EntityId, name: &str) -> Option<f64> {
    attr(m, schema, id, name).and_then(|v| v.unwrap_typed().as_f64())
}

/// A number of the file from metres, without the dust of the conversion.
pub(super) fn tidy(x: f64, k: f64) -> f64 {
    snap((x * 1e9).round() / (1e9 * k))
}

impl Prism {
    /// The one extruded body of `id`; a refusal says what it is made of instead.
    pub fn of(m: &Model, schema: &Schema, id: EntityId) -> Result<Prism, ApiErr> {
        let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
        let k = units.length_to_metres;
        let curves = Curves { m, schema, length: k, angle: units.angle_to_radians.unwrap_or(1.0) };
        let rep = representation(m, schema, id, "Body").ok_or_else(|| other_body("-"))?;
        let shape = attr_ref(m, schema, id, "Representation").ok_or_else(|| other_body("-"))?;
        let mut home = ifc::product_world_transform(m, &units, id).map_err(|e| err("model_broken", format!("placement of the element: {e}")))?;
        let mut path = vec![shape, rep];
        let mut at = rep;
        for _ in 0..4 {
            let items = attr_refs(m, schema, at, "Items");
            let [item] = items[..] else { return Err(other_body(&format!("{} parts", items.len()))) };
            path.push(item);
            let class = m.get(item).map(|e| e.type_name.to_ascii_uppercase()).unwrap_or_default();
            if class == "IFCMAPPEDITEM" {
                let map = attr_ref(m, schema, item, "MappingSource").ok_or_else(|| other_body("IfcMappedItem"))?;
                let to = attr_ref(m, schema, item, "MappingTarget").and_then(|t| curves.operator(t)).ok_or_else(|| other_body("IfcMappedItem"))?;
                if to.0.iter().any(|a| (dot(*a, *a) - 1.0).abs() > 1e-6) {
                    return Err(other_body("IfcMappedItem, Scale"));
                }
                let from = match attr_ref(m, schema, map, "MappingOrigin") {
                    Some(o) => read_axis3(m, o, k)?,
                    None => Transform::identity(),
                };
                home = compose(&compose(&home, &Transform { basis: to.0, origin: to.1 }), &invert(&from));
                at = attr_ref(m, schema, map, "MappedRepresentation").ok_or_else(|| other_body("IfcMappedItem"))?;
                path.extend([map, at]);
                continue;
            }
            if class != "IFCEXTRUDEDAREASOLID" {
                return Err(other_body(schema.entity(&class).map_or(class.as_str(), |d| d.name.as_str())));
            }
            return Prism::read(m, schema, &curves, item, path, home);
        }
        Err(other_body("IfcMappedItem"))
    }

    fn read(m: &Model, schema: &Schema, curves: &Curves, solid: EntityId, path: Vec<EntityId>, home: Transform) -> Result<Prism, ApiErr> {
        let k = curves.length;
        let frame = match attr_ref(m, schema, solid, "Position") {
            Some(p) => read_axis3(m, p, k)?,
            None => Transform::identity(),
        };
        let push = attr_ref(m, schema, solid, "ExtrudedDirection").and_then(|d| curves.direction(d)).and_then(unit).unwrap_or([0.0, 0.0, 1.0]);
        let depth = real(m, schema, solid, "Depth").ok_or_else(|| other_body("IfcExtrudedAreaSolid, Depth"))? * k;
        if push[2].abs() < 1e-3 || depth.is_nan() || depth <= 0.0 {
            return Err(other_body("IfcExtrudedAreaSolid, ExtrudedDirection"));
        }
        let profile = attr_ref(m, schema, solid, "SweptArea").ok_or_else(|| other_body("IfcExtrudedAreaSolid, SweptArea"))?;
        let mut p = Prism { solid, path, form: Form::Outline, profile, home, frame, centre: [0.0; 2], turn: [1.0, 0.0], sides: [0.0; 2], push, depth };
        if let Some(at) = attr_ref(m, schema, profile, "Position") {
            if let Some(o) = attr_ref(m, schema, at, "Location").and_then(|l| curves.point(l)) {
                p.centre = [o[0], o[1]];
            }
            if let Some(d) = attr_ref(m, schema, at, "RefDirection").and_then(|d| curves.direction(d)).and_then(unit) {
                p.turn = [d[0], d[1]];
            }
        }
        match m.get(profile).map(|e| e.type_name.to_ascii_uppercase()).as_deref() {
            Some("IFCRECTANGLEPROFILEDEF") => {
                let side = |name: &str| real(m, schema, profile, name).map(|x| x * k).filter(|x| *x > 0.0).ok_or_else(|| other_body("IfcRectangleProfileDef"));
                p.form = Form::Rect;
                p.sides = [side("XDim")?, side("YDim")?];
            }
            Some("IFCCIRCLEPROFILEDEF") => {
                let d = real(m, schema, profile, "Radius").map(|x| 2.0 * x * k).filter(|x| *x > 0.0).ok_or_else(|| other_body("IfcCircleProfileDef"))?;
                p.form = Form::Round;
                p.sides = [d, d];
            }
            Some("IFCARBITRARYCLOSEDPROFILEDEF") => {
                if let Some((centre, turn, sides)) = attr_ref(m, schema, profile, "OuterCurve").and_then(|c| curves.line(c)).filter(|l| l.arcs.is_empty()).and_then(|l| four_sides(&l.points)) {
                    (p.form, p.centre, p.turn, p.sides) = (Form::Rect, centre, turn, sides);
                }
            }
            _ => {}
        }
        Ok(p)
    }

    /// The same body drawn by another solid: a copy of its own.
    pub fn at(&self, solid: EntityId) -> Prism {
        Prism { solid, ..self.clone() }
    }

    /// What the outline is called in the file.
    pub fn outline(&self, m: &Model, schema: &Schema) -> String {
        m.get(self.profile).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone()).unwrap_or_default()
    }

    fn turned(&self, d: V3) -> V3 {
        lin(&self.home, lin(&self.frame, d))
    }

    /// The direction in the world that a measure is taken along: for the depth, square to the outline.
    pub fn axis(&self, way: Way) -> V3 {
        let [x, y] = self.turn;
        self.turned(match way {
            Way::X => [x, y, 0.0],
            Way::Y => [-y, x, 0.0],
            Way::Depth => [0.0, 0.0, 1.0],
        })
    }

    pub fn size(&self, way: Way) -> f64 {
        match way {
            Way::X => self.sides[0],
            Way::Y => self.sides[1],
            Way::Depth => self.depth * self.push[2].abs(),
        }
    }

    /// Whether a measure is one of its own: the outline of any shape has no sides to set.
    pub fn has(&self, way: Way) -> bool {
        way == Way::Depth || self.form != Form::Outline
    }

    /// Where the two faces across `way` are, along `axis(way)`.
    pub fn span(&self, way: Way) -> [f64; 2] {
        let u = self.axis(way);
        if way == Way::Depth {
            let base = dot(apply_pt(&self.home, self.frame.origin), u);
            let far = base + self.depth * self.push[2];
            return [base.min(far), base.max(far)];
        }
        let c = dot(apply_pt(&self.home, apply_pt(&self.frame, [self.centre[0], self.centre[1], 0.0])), u);
        [c - self.size(way) / 2.0, c + self.size(way) / 2.0]
    }

    /// The whole of the body lies between these along `u`: of an outline of any shape along its depth only.
    pub fn along(&self, u: V3) -> Option<(Way, bool)> {
        WAYS.into_iter().filter(|w| self.has(*w)).find_map(|w| {
            let c = dot(self.axis(w), u);
            (c.abs() > 0.9999).then_some((w, c > 0.0))
        })
    }

    /// The corners of a box round the body, in the world, told without building it; `None` for an outline that would have to be built.
    pub fn corners(&self, m: &Model, schema: &Schema, curves: &Curves) -> Option<Vec<V3>> {
        let (c, [a, b]) = (self.centre, self.sides);
        let flat: Vec<[f64; 2]> = match self.form {
            Form::Rect | Form::Round => {
                let [x, y] = self.turn;
                [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]].map(|[s, t]| [c[0] + x * a * s - y * b * t, c[1] + y * a * s + x * b * t]).to_vec()
            }
            Form::Outline => {
                let line = attr_ref(m, schema, self.profile, "OuterCurve").and_then(|l| curves.line(l))?;
                let (lo, hi) = line.points.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |s, p| ([s.0[0].min(p[0]), s.0[1].min(p[1])], [s.1[0].max(p[0]), s.1[1].max(p[1])]));
                vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
            }
        };
        let far = self.push.map(|x| x * self.depth);
        Some(flat.iter().flat_map(|p| [[p[0], p[1], 0.0], [p[0] + far[0], p[1] + far[1], far[2]]]).map(|p| apply_pt(&self.home, apply_pt(&self.frame, p))).collect())
    }

    /// The area of the outline and the way round it; `None` for an outline that has no sides of its own.
    pub fn section(&self) -> Option<(f64, f64)> {
        let [a, b] = self.sides;
        match self.form {
            Form::Rect => Some((a * b, 2.0 * (a + b))),
            Form::Round => Some((std::f64::consts::PI * a * a / 4.0, std::f64::consts::PI * a)),
            Form::Outline => None,
        }
    }

    /// The same body with its faces at `to` along the axes of the ways, written into the model.
    pub fn set(&self, m: &mut Model, schema: &Schema, k: f64, to: &[(Way, [f64; 2])], made: &mut HashMap<(EntityId, [i64; 2]), EntityId>) {
        let mut sides = self.sides;
        // by how much the frame of the solid goes, in the frame of its representation
        let mut by = [0.0; 3];
        let mut depth = self.depth;
        let mut shift = |d: V3, x: f64| by = std::array::from_fn(|i| by[i] + d[i] * x);
        let [x, y] = self.turn;
        for (way, [lo, hi]) in to {
            let [a, b] = self.span(*way);
            match way {
                Way::Depth => {
                    let up = self.push[2];
                    depth = (hi - lo) / up.abs();
                    let base = if up > 0.0 { lo - a } else { hi - b };
                    shift(lin(&self.frame, self.push), base / up);
                }
                Way::X | Way::Y => {
                    let (i, d) = if *way == Way::X { (0, [x, y, 0.0]) } else { (1, [-y, x, 0.0]) };
                    sides[i] = hi - lo;
                    if self.form == Form::Round {
                        sides = [hi - lo; 2];
                    }
                    shift(lin(&self.frame, d), (lo + hi - a - b) / 2.0);
                }
            }
        }
        if (depth - self.depth).abs() > 1e-9 {
            if let Ok(s) = ifc::attribute_slot(schema, "IfcExtrudedAreaSolid", "Depth") {
                m.set_attribute(self.solid, s.index, IV::Real(tidy(depth, k)));
            }
        }
        if by.iter().any(|x| x.abs() > 1e-9) {
            let o: V3 = std::array::from_fn(|i| self.frame.origin[i] + by[i]);
            let place = |m: &mut Model, axis: IV, refdir: IV| {
                let at = push(m, "IFCCARTESIANPOINT", vec![IV::List(o.iter().map(|x| IV::Real(tidy(*x, k))).collect())]);
                push(m, "IFCAXIS2PLACEMENT3D", vec![IV::Ref(at), axis, refdir])
            };
            let old = attr_ref(m, schema, self.solid, "Position");
            let (axis, refdir) = old.and_then(|p| m.get(p)).map_or((IV::Null, IV::Null), |e| {
                let get = |i: usize| e.attributes.get(i).cloned().unwrap_or(IV::Null);
                (get(1), get(2))
            });
            let fresh = place(m, axis, refdir);
            m.set_attribute(self.solid, 1, IV::Ref(fresh));
            collect_garbage(m, schema, old.into_iter().flat_map(|p| std::iter::once(p).chain(m.get(p).map(|e| e.references()).unwrap_or_default()).collect::<Vec<_>>()).collect());
        }
        if (0..2).any(|i| (sides[i] - self.sides[i]).abs() > 1e-9) {
            let key = (self.profile, sides.map(|x| (x * 1e7).round() as i64));
            let fresh = *made.entry(key).or_insert_with(|| self.outline_of(m, schema, k, sides));
            m.set_attribute(self.solid, 0, IV::Ref(fresh));
            collect_garbage(m, schema, vec![self.profile]);
        }
    }

    /// The outline with other sides, as a new entity: the old one may belong to others too.
    fn outline_of(&self, m: &mut Model, schema: &Schema, k: f64, sides: [f64; 2]) -> EntityId {
        let mut e = m.get(self.profile).cloned().expect("the outline was read");
        let slot = |name: &str| ifc::attribute_slot(schema, &e.type_name, name).map(|s| s.index).ok();
        let (name, x, y, r) = (slot("ProfileName"), slot("XDim"), slot("YDim"), slot("Radius"));
        if let Some(i) = name {
            if let Some(IV::Text(old)) = e.attributes.get(i) {
                e.attributes[i] = IV::Text(renamed(old, &[(self.sides[0], sides[0]), (self.sides[1], sides[1])]).into());
            }
        }
        match (self.form, x, y, r) {
            (Form::Round, _, _, Some(r)) => e.attributes[r] = IV::Real(tidy(sides[0] / 2.0, k)),
            (_, Some(x), Some(y), _) => {
                e.attributes[x] = IV::Real(tidy(sides[0], k));
                e.attributes[y] = IV::Real(tidy(sides[1], k));
            }
            // four sides that are drawn stay drawn
            _ => {
                let [ux, uy] = self.turn;
                let corner = |i: f64, j: f64| {
                    let (a, b) = (i * sides[0] / 2.0, j * sides[1] / 2.0);
                    [self.centre[0] + ux * a - uy * b, self.centre[1] + uy * a + ux * b]
                };
                let points: Vec<IV> = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)]
                    .iter()
                    .map(|p| IV::Ref(push(m, "IFCCARTESIANPOINT", vec![IV::List(p.iter().map(|x| IV::Real(tidy(*x, k))).collect())])))
                    .collect();
                let line = push(m, "IFCPOLYLINE", vec![IV::List(points.iter().chain(points.first()).cloned().collect())]);
                e.attributes[2] = IV::Ref(line);
            }
        }
        m.push(e)
    }
}

/// The middle, the direction of the first side and the sides of an outline of four square corners.
fn four_sides(points: &[V3]) -> Option<([f64; 2], [f64; 2], [f64; 2])> {
    let mut p: Vec<[f64; 2]> = points.iter().map(|p| [p[0], p[1]]).collect();
    let far = |a: [f64; 2], b: [f64; 2]| ((b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1])).sqrt();
    if p.len() > 1 && far(p[0], p[p.len() - 1]) < 1e-6 {
        p.pop();
    }
    // a corner in the middle of a side is none
    let n = p.len();
    let p: Vec<[f64; 2]> = (0..n)
        .filter(|i| {
            let (a, b, c) = (p[(i + n - 1) % n], p[*i], p[(i + 1) % n]);
            ((b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])).abs() > 1e-7 * far(a, b).max(far(b, c)).max(1e-3)
        })
        .map(|i| p[i])
        .collect();
    let [a, b, c, d] = p[..] else { return None };
    let (w, h) = (far(a, b), far(b, c));
    let square = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| ((b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1])).abs() < 1e-6 * w.max(h);
    if w < 1e-6 || h < 1e-6 || !(square(a, b, c) && square(b, c, d) && square(c, d, a)) {
        return None;
    }
    Some(([(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0], [(b[0] - a[0]) / w, (b[1] - a[1]) / w], [w, h]))
}

/// A name that tells sizes in millimetres (`C 400x400`, `Floor 200 mm`) with the new ones. A number stands for a size when
/// it is the whole number of its millimetres and no part of a longer one.
pub(super) fn renamed(name: &str, sizes: &[(f64, f64)]) -> String {
    let mm = |x: f64| (x * 1000.0).round() as i64;
    let mut left: Vec<(i64, i64)> = sizes.iter().map(|(a, b)| (mm(*a), mm(*b))).filter(|(a, _)| *a >= 50).collect();
    let mut out = String::new();
    let mut digits = String::new();
    let mut before = ' ';
    for c in name.chars().chain(std::iter::once('\0')) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            let part = matches!(before, '.' | ',' | '/') || matches!(c, '.' | ',' | '/');
            let at = left.iter().position(|(a, _)| !part && *a.to_string() == digits);
            match at {
                Some(i) => out.push_str(&left.remove(i).1.to_string()),
                None => out.push_str(&digits),
            }
            digits.clear();
        }
        before = c;
        if c != '\0' {
            out.push(c);
        }
    }
    out
}

// ------------------------------------------------------------------------------------------- what is shared

/// The elements that have `node` in their body, through whatever hands it out.
pub(super) fn users(m: &Model, schema: &Schema, node: EntityId) -> BTreeSet<EntityId> {
    let mut out = BTreeSet::new();
    let mut seen = BTreeSet::from([node]);
    let mut todo = vec![node];
    while let Some(at) = todo.pop() {
        for r in m.reverse_index().referrers(at).iter().map(|r| r.from) {
            if is_a(m, schema, r, "IfcProduct") {
                out.insert(r);
            } else if ["IfcRepresentation", "IfcRepresentationMap", "IfcMappedItem", "IfcProductDefinitionShape", "IfcBooleanResult"].iter().any(|c| is_a(m, schema, r, c)) && seen.insert(r) {
                todo.push(r);
            }
        }
    }
    out
}

/// `from` everywhere in the attributes of `id` becomes `to`.
pub(super) fn put_for(m: &mut Model, id: EntityId, from: EntityId, to: EntityId) {
    fn deep(v: &IV, from: EntityId, to: EntityId) -> IV {
        match v {
            IV::Ref(r) if *r == from => IV::Ref(to),
            IV::List(l) => IV::List(l.iter().map(|x| deep(x, from, to)).collect()),
            IV::Typed { type_name, value } => IV::Typed { type_name: type_name.clone(), value: Box::new(deep(value, from, to)) },
            other => other.clone(),
        }
    }
    let new: Vec<IV> = m.get(id).map(|e| e.attributes.iter().map(|v| deep(v, from, to)).collect()).unwrap_or_default();
    for (i, v) in new.into_iter().enumerate() {
        if m.get(id).and_then(|e| e.attributes.get(i)) != Some(&v) {
            m.set_attribute(id, i, v);
        }
    }
}

/// Copies of what other elements keep, once for all the elements that change together.
pub(super) struct Own<'g> {
    pub group: &'g BTreeSet<EntityId>,
    copies: HashMap<EntityId, EntityId>,
}

impl<'g> Own<'g> {
    pub fn new(group: &'g BTreeSet<EntityId>) -> Own<'g> {
        Own { group, copies: HashMap::new() }
    }

    /// The copy that was made of `node`, if one was.
    pub fn copy(&self, node: EntityId) -> Option<EntityId> {
        self.copies.get(&node).copied()
    }

    /// The path down to the solid of `element` with a copy of all that others have a part in.
    pub fn path(&mut self, m: &mut Model, schema: &Schema, element: EntityId, path: &[EntityId]) -> Vec<EntityId> {
        let mut out = Vec::with_capacity(path.len());
        let mut parent = element;
        let mut copying = false;
        for node in path {
            copying = copying || !users(m, schema, *node).is_subset(self.group);
            let here = if !copying {
                *node
            } else {
                let copy = match self.copies.get(node) {
                    Some(c) => *c,
                    None => {
                        let c = copy_of(m, schema, *node);
                        self.copies.insert(*node, c);
                        c
                    }
                };
                put_for(m, parent, *node, copy);
                copy
            };
            out.push(here);
            parent = here;
        }
        out
    }
}

/// A copy of a part of a body with the colour and the layer that it has.
fn copy_of(m: &mut Model, schema: &Schema, node: EntityId) -> EntityId {
    let e = m.get(node).cloned().expect("the part was read");
    let copy = m.push(e);
    let round: Vec<EntityId> = m.reverse_index().referrers(node).iter().map(|r| r.from).filter(|r| *r != copy).collect();
    let mut done = BTreeSet::new();
    for r in round.into_iter().filter(|r| done.insert(*r)) {
        if is_a(m, schema, r, "IfcStyledItem") {
            let Some(mut style) = m.get(r).cloned() else { continue };
            if style.attributes.first().and_then(|v| v.as_ref_id()) == Some(node) {
                style.attributes[0] = IV::Ref(copy);
                m.push(style);
            }
        } else if is_a(m, schema, r, "IfcPresentationLayerAssignment") {
            let Ok(slot) = ifc::attribute_slot(schema, "IfcPresentationLayerAssignment", "AssignedItems") else { continue };
            super::ifc_edit::append_list(m, r, slot.index, copy);
        }
    }
    copy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_the_new_size_and_keeps_its_other_numbers() {
        assert_eq!(renamed("C 400x400", &[(0.4, 0.5), (0.4, 0.4)]), "C 500x400");
        assert_eq!(renamed("breedplaat_220mm_(C20/25)", &[(0.22, 0.25)]), "breedplaat_250mm_(C20/25)");
        assert_eq!(renamed("sec-3 mat-2", &[(0.4, 0.5)]), "sec-3 mat-2");
        assert_eq!(renamed("Slab 1200", &[(0.2, 0.25)]), "Slab 1200");
        assert_eq!(renamed("0.200", &[(0.2, 0.25)]), "0.200");
    }

    #[test]
    fn four_square_corners_are_a_rectangle_whatever_way_they_are_turned() {
        let turned = |x: f64, y: f64| [3.0 + 0.6 * x - 0.8 * y, 1.0 + 0.8 * x + 0.6 * y, 0.0];
        let p = [turned(0.0, 0.0), turned(1.0, 0.0), turned(2.0, 0.0), turned(2.0, 0.5), turned(0.0, 0.5), turned(0.0, 0.0)];
        let (c, d, s) = four_sides(&p).unwrap();
        assert!((s[0] - 2.0).abs() < 1e-9 && (s[1] - 0.5).abs() < 1e-9, "{s:?}");
        assert!((d[0] - 0.6).abs() < 1e-9, "{d:?}");
        let want = turned(1.0, 0.25);
        assert!((c[0] - want[0]).abs() < 1e-9 && (c[1] - want[1]).abs() < 1e-9, "{c:?}");
        assert!(four_sides(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, 1.0, 0.0]]).is_none());
    }
}
