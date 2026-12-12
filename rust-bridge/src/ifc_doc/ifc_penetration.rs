// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C17: where pipes, ducts and cable carriers pass through walls and slabs, the openings for them, and the
//! table of those openings for the factory of the walls and for marking on site. Lengths in metres, world
//! coordinates.
//!
//!  - read `penetrations {system?, storey?}`: every crossing of a segment of a run with the body of a wall or a slab:
//!    the segment, the host, the point on the axis, the outer size, the angle of the passage, and the opening that is
//!    already there (or null);
//!  - action `add_penetrations {clearance, system?, storey?, shape?, merge?, merge_gap?}`: an `IfcOpeningElement`
//!    (`OPENING`) in the host through `IfcRelVoidsElement` for every crossing without one. Its size is the outer size
//!    of the segment plus twice `clearance`; round for a round segment, a rectangle for the others and for all with
//!    `shape: "rect"`; with `merge: true` the openings of one host closer than `merge_gap` become one rectangle. The
//!    opening is derived (`SKT_Auto.Source = penetration`, `From` = the segments): when a segment moves it is made
//!    again in the same step, when the segment goes it goes too (`follow`);
//!  - read `penetration_table {system?, storey?, format?}`: one row per opening: the host, its storey, the centre in
//!    the host's own terms (a wall: `along` from the start of its axis and `height` from its bottom, seen from its
//!    left face; a slab: `x`, `y` of the storey), the size and shape of the opening, the system and the segments.
//!    `format: "csv"` gives the same rows as CSV text.
//!
//! The geometry is the body the library builds (`product_meshes`): a crossing is where the axis of the segment enters
//! and leaves the closed body of the host. The thin direction of the host's box is its normal (the thickness of a
//! wall, of a slab), so walls and slabs of any program are judged alike.
use std::collections::{HashMap, HashSet};

use ifc::geometry::Transform;
use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{body, body_context, extrude, first_of, named, placement, r, real, rect_profile, run_batch, Site};
use super::ifc_edit::{apply_pt, bad, cascade_remove, guid, invert, is_a, lin, num, relations_of, Touched, IV, V3};
use super::ifc_mep::{attr, attr_enum, attr_ref, attr_refs, name_of, port_info, ports_of, prop_real, systems_of, write_props, MEP_SET};
use super::*;
use crate::refusal::Refusal;

/// The property set of a derived element (decision 9 of the spec): who made it and from what.
pub(super) const AUTO_SET: &str = "SKT_Auto";

// ------------------------------------------------------------------------------------------- geometry

pub(super) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(super) fn len3(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V3) -> Option<V3> {
    let l = len3(a);
    (l > 1e-12).then(|| mul(a, 1.0 / l))
}

/// The body of a product as the library builds it: its box in its own frame, the frame, its world box and (when
/// asked) its triangles in the world.
pub(super) struct Body {
    pub id: EntityId,
    pub world: Transform,
    pub local_lo: V3,
    pub local_hi: V3,
    pub lo: V3,
    pub hi: V3,
    pub tris: Vec<[V3; 3]>,
    pub triangles: usize,
}

impl Body {
    /// The world direction of local axis `k` (unit).
    pub fn axis(&self, k: usize) -> V3 {
        let mut e = [0.0; 3];
        e[k] = 1.0;
        unit(lin(&self.world, e)).unwrap_or(e)
    }

    pub fn extent(&self, k: usize) -> f64 {
        self.local_hi[k] - self.local_lo[k]
    }

    /// The centre of the box in the world.
    pub fn centre(&self) -> V3 {
        let c = mul(add(self.local_lo, self.local_hi), 0.5);
        apply_pt(&self.world, c)
    }

    /// The local axis along which the box is thinnest: the thickness of a wall or a slab.
    pub fn thin_axis(&self) -> usize {
        (0..3).min_by(|a, b| self.extent(*a).total_cmp(&self.extent(*b))).unwrap_or(2)
    }

    /// The span of the body along a world direction `n`: (lowest, highest) of `dot(point, n)`.
    pub fn span(&self, n: V3) -> (f64, f64) {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for c in self.corners() {
            let x = dot(c, n);
            lo = lo.min(x);
            hi = hi.max(x);
        }
        (lo, hi)
    }

    /// The 8 corners of the box, in the world.
    pub fn corners(&self) -> Vec<V3> {
        let (a, b) = (self.local_lo, self.local_hi);
        let mut out = Vec::with_capacity(8);
        for i in 0..8 {
            let p = [if i & 1 == 0 { a[0] } else { b[0] }, if i & 2 == 0 { a[1] } else { b[1] }, if i & 4 == 0 { a[2] } else { b[2] }];
            out.push(apply_pt(&self.world, p));
        }
        out
    }

    /// A world point in the frame of the body.
    pub fn local(&self, p: V3) -> V3 {
        apply_pt(&invert(&self.world), p)
    }
}

/// The bodies of `ids` (those that have one), with their world triangles when `tris`.
pub(super) fn bodies(m: &Model, ids: &[EntityId], tris: bool) -> Vec<Body> {
    if ids.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (id, res) in ifc::product_meshes(m, Some(ids)) {
        let Ok(mesh) = res else { continue };
        let n = mesh.positions.len() / 3;
        if n == 0 || mesh.indices.len() < 3 {
            continue;
        }
        let local: Vec<V3> =
            mesh.positions.chunks_exact(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect();
        let mut llo = [f64::INFINITY; 3];
        let mut lhi = [f64::NEG_INFINITY; 3];
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let world: Vec<V3> = local.iter().map(|p| apply_pt(&mesh.world, *p)).collect();
        for (l, w) in local.iter().zip(&world) {
            for k in 0..3 {
                llo[k] = llo[k].min(l[k]);
                lhi[k] = lhi[k].max(l[k]);
                lo[k] = lo[k].min(w[k]);
                hi[k] = hi[k].max(w[k]);
            }
        }
        let t: Vec<[V3; 3]> = if tris {
            mesh.indices
                .chunks_exact(3)
                .filter_map(|c| {
                    let g = |i: u32| world.get(i as usize).copied();
                    Some([g(c[0])?, g(c[1])?, g(c[2])?])
                })
                .collect()
        } else {
            Vec::new()
        };
        out.push(Body {
            id,
            world: mesh.world.clone(),
            local_lo: llo,
            local_hi: lhi,
            lo,
            hi,
            tris: t,
            triangles: mesh.indices.len() / 3,
        });
    }
    out
}

/// Where the ray `o + t d` meets the triangle, `t` (Möller-Trumbore); `None` when it misses or runs along it.
fn ray_triangle(o: V3, d: V3, tri: &[V3; 3]) -> Option<f64> {
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, tri[0]);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(dot(e2, q) * inv)
}

/// Whether `p` is inside the closed body (an odd number of crossings of a ray that runs along no face).
fn inside(b: &Body, p: V3) -> bool {
    for k in 0..3 {
        if p[k] < b.lo[k] - 1e-9 || p[k] > b.hi[k] + 1e-9 {
            return false;
        }
    }
    let d = [0.577_215_664_9, 0.577_350_269_2, 0.577_484_841_5];
    b.tris.iter().filter(|t| ray_triangle(p, d, t).is_some_and(|x| x > 1e-12)).count() % 2 == 1
}

/// The parts of the line `a -> b` inside the body, as (t0, t1) with 0 <= t0 < t1 <= 1.
fn inside_parts(b: &Body, a: V3, c: V3) -> Vec<(f64, f64)> {
    let d = sub(c, a);
    let mut ts: Vec<f64> = b.tris.iter().filter_map(|t| ray_triangle(a, d, t)).filter(|t| (0.0..=1.0).contains(t)).collect();
    ts.sort_by(|x, y| x.total_cmp(y));
    ts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
    let mut parts = Vec::new();
    let mut state = inside(b, a);
    let mut from = 0.0;
    for t in ts {
        // a touch at a corner counts once: decide by the middle of the next piece
        if state {
            parts.push((from, t));
        }
        from = t;
        state = !state;
    }
    if state {
        parts.push((from, 1.0));
    }
    // a piece that is outside in its middle was a grazing touch, not a passage
    parts.retain(|(t0, t1)| t1 - t0 > 1e-9 && inside(b, add(a, mul(d, 0.5 * (t0 + t1)))));
    parts
}

// ------------------------------------------------------------------------------------------- the model

/// Every element of `class` and its non-abstract subtypes.
pub(super) fn ids_of(m: &Model, schema: &Schema, class: &str) -> Vec<EntityId> {
    let mut names: Vec<String> = vec![class.to_string()];
    for s in schema.subtypes(class) {
        names.push(s.to_string());
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for n in names {
        if schema.entity(&n).is_some_and(|e| e.abstract_) {
            continue;
        }
        for id in m.ids_of_type(&n.to_ascii_uppercase()) {
            if seen.insert(*id) {
                out.push(*id);
            }
        }
    }
    out
}

/// The spatial element that contains `id` (a storey, mostly).
pub(super) fn container_of(m: &Model, schema: &Schema, id: EntityId) -> Option<EntityId> {
    relations_of(m, schema, id, "IfcRelContainedInSpatialStructure", "RelatedElements")
        .unwrap_or_default()
        .into_iter()
        .find_map(|rel| attr_ref(m, schema, rel, "RelatingStructure"))
}

/// A text property of a set (`None` when the element has no such property).
pub(super) fn prop_text(m: &Model, schema: &Schema, id: EntityId, pset: &str, prop: &str) -> Option<String> {
    for rel in relations_of(m, schema, id, "IfcRelDefinesByProperties", "RelatedObjects").unwrap_or_default() {
        let Some(set) = attr_ref(m, schema, rel, "RelatingPropertyDefinition") else { continue };
        if name_of(m, schema, set).as_deref() != Some(pset) {
            continue;
        }
        for p in attr_refs(m, schema, set, "HasProperties") {
            let pname = attr(m, schema, p, "Name").and_then(|v| v.unwrap_typed().as_text()).map(str::to_string);
            if pname.as_deref() == Some(prop) {
                return attr(m, schema, p, "NominalValue").and_then(|v| v.unwrap_typed().as_text()).map(str::to_string);
            }
        }
    }
    None
}

/// The outer size of a segment: round (diameter) or a rectangle (width across, height up).
#[derive(Clone, Copy, Debug)]
pub(super) enum Size {
    Round(f64),
    Rect(f64, f64),
}

impl Size {
    fn json(&self) -> J {
        match self {
            Size::Round(d) => json!({"shape": "round", "diameter": r6(*d)}),
            Size::Rect(w, h) => json!({"shape": "rect", "width": r6(*w), "height": r6(*h)}),
        }
    }

    fn largest(&self) -> f64 {
        match self {
            Size::Round(d) => *d,
            Size::Rect(w, h) => w.max(*h),
        }
    }
}

fn r6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

fn r3v(p: V3) -> J {
    json!([r6(p[0]), r6(p[1]), r6(p[2])])
}

/// The segments of runs.
fn segment_ids(m: &Model, schema: &Schema) -> Vec<EntityId> {
    let mut out = Vec::new();
    for c in ["IfcPipeSegment", "IfcDuctSegment", "IfcCableCarrierSegment", "IfcCableSegment"] {
        if schema.entity(c).is_some() {
            out.extend(ids_of(m, schema, c));
        }
    }
    if out.is_empty() && schema.entity("IfcFlowSegment").is_some() {
        out = ids_of(m, schema, "IfcFlowSegment"); // IFC2X3 has one class for all of them
    }
    out
}

/// The axis of a segment: between its two ports farthest apart, or along the longest side of its box.
fn axis_of(m: &Model, schema: &Schema, units: &ifc::geometry::units::UnitScale, seg: EntityId, b: Option<&Body>) -> Option<(V3, V3)> {
    let at: Vec<V3> = ports_of(m, schema, seg)
        .into_iter()
        .map(|p| port_info(m, schema, units, p).at)
        .filter(|p| p.iter().all(|x| x.is_finite()))
        .collect();
    let mut best: Option<(V3, V3, f64)> = None;
    for i in 0..at.len() {
        for j in i + 1..at.len() {
            let d = len3(sub(at[i], at[j]));
            if best.as_ref().is_none_or(|x| d > x.2) {
                best = Some((at[i], at[j], d));
            }
        }
    }
    if let Some((a, c, d)) = best {
        if d > 1e-4 {
            return Some((a, c));
        }
    }
    let b = b?;
    let k = (0..3).max_by(|x, y| b.extent(*x).total_cmp(&b.extent(*y)))?;
    let mid = mul(add(b.local_lo, b.local_hi), 0.5);
    let (mut a, mut c) = (mid, mid);
    a[k] = b.local_lo[k];
    c[k] = b.local_hi[k];
    Some((apply_pt(&b.world, a), apply_pt(&b.world, c)))
}

/// The outer size of a segment: SikkatuCAD's own set, the size of its ports, or its box across the axis.
fn size_of(m: &Model, schema: &Schema, units: &ifc::geometry::units::UnitScale, seg: EntityId, b: Option<&Body>, axis: V3) -> Option<Size> {
    let k = units.length_to_metres;
    if let Some(d) = prop_real(m, schema, seg, MEP_SET, "NominalDiameter") {
        return Some(Size::Round(d * k));
    }
    if let (Some(w), Some(h)) = (prop_real(m, schema, seg, MEP_SET, "NominalWidth"), prop_real(m, schema, seg, MEP_SET, "NominalHeight")) {
        return Some(Size::Rect(w * k, h * k));
    }
    if let Some(d) = ports_of(m, schema, seg).into_iter().find_map(|p| port_info(m, schema, units, p).diameter) {
        return Some(Size::Round(d));
    }
    let b = b?;
    // the two sides of the box across the axis
    let along = (0..3).max_by(|x, y| dot(b.axis(*x), axis).abs().total_cmp(&dot(b.axis(*y), axis).abs()))?;
    let others: Vec<usize> = (0..3).filter(|k| *k != along).collect();
    let (e0, e1) = (b.extent(others[0]), b.extent(others[1]));
    if (e0 - e1).abs() < 1e-3 {
        return Some(Size::Round(e0.max(e1)));
    }
    // width is the side nearer to horizontal
    let (w, h) = if b.axis(others[0])[2].abs() < b.axis(others[1])[2].abs() { (e0, e1) } else { (e1, e0) };
    Some(Size::Rect(w, h))
}

/// Which segments and hosts a request means.
pub(super) struct Filter {
    pub system: Option<String>,
    pub storey: Option<String>,
    pub segments: Option<HashSet<EntityId>>,
}

impl Filter {
    pub fn of(v: &J) -> Filter {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
        Filter { system: s("system"), storey: s("storey"), segments: None }
    }
}

fn system_matches(m: &Model, schema: &Schema, seg: EntityId, want: &str) -> bool {
    systems_of(m, schema, seg).into_iter().any(|s| {
        guid(m, schema, s).as_deref() == Some(want)
            || name_of(m, schema, s).as_deref() == Some(want)
            || attr_enum(m, schema, s, "PredefinedType").is_some_and(|t| t.eq_ignore_ascii_case(want))
    })
}

fn storey_matches(m: &Model, schema: &Schema, host: EntityId, want: &str) -> bool {
    container_of(m, schema, host).is_some_and(|c| guid(m, schema, c).as_deref() == Some(want) || name_of(m, schema, c).as_deref() == Some(want))
}

/// One passage of a segment through a host.
pub(super) struct Pen {
    pub seg: EntityId,
    pub host: EntityId,
    /// The middle of the passage on the axis of the segment.
    pub at: V3,
    /// The axis of the segment (unit).
    pub dir: V3,
    /// The normal of the host (unit, its thin direction).
    pub n: V3,
    /// Length of the axis inside the host.
    pub depth: f64,
    /// Angle between the axis and the normal of the host, degrees (0 = straight through).
    pub angle: f64,
    pub size: Size,
    pub opening: Option<EntityId>,
}

/// Every passage of the segments the filter means through walls and slabs.
pub(super) fn find(m: &Model, schema: &Schema, f: &Filter) -> Result<Vec<Pen>, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let mut segs = segment_ids(m, schema);
    if let Some(only) = &f.segments {
        segs.retain(|s| only.contains(s));
    }
    if let Some(sys) = &f.system {
        segs.retain(|s| system_matches(m, schema, *s, sys));
    }
    let mut hosts = ids_of(m, schema, "IfcWall");
    hosts.extend(ids_of(m, schema, "IfcSlab"));
    if let Some(st) = &f.storey {
        hosts.retain(|h| storey_matches(m, schema, *h, st));
    }
    if segs.is_empty() || hosts.is_empty() {
        return Ok(Vec::new());
    }
    let seg_bodies: HashMap<EntityId, Body> = bodies(m, &segs, false).into_iter().map(|b| (b.id, b)).collect();
    let host_bodies = bodies(m, &hosts, true);
    let mut out = Vec::new();
    for seg in segs {
        let b = seg_bodies.get(&seg);
        let Some((a, c)) = axis_of(m, schema, &units, seg, b) else { continue };
        let Some(dir) = unit(sub(c, a)) else { continue };
        let Some(size) = size_of(m, schema, &units, seg, b, dir) else { continue };
        let rad = size.largest() / 2.0;
        let (slo, shi) = ([a[0].min(c[0]) - rad, a[1].min(c[1]) - rad, a[2].min(c[2]) - rad], [a[0].max(c[0]) + rad, a[1].max(c[1]) + rad, a[2].max(c[2]) + rad]);
        for h in &host_bodies {
            if (0..3).any(|k| shi[k] < h.lo[k] || slo[k] > h.hi[k]) {
                continue;
            }
            let n = h.axis(h.thin_axis());
            for (t0, t1) in inside_parts(h, a, c) {
                let depth = (t1 - t0) * len3(sub(c, a));
                if depth < 1e-3 {
                    continue;
                }
                let at = add(a, mul(sub(c, a), 0.5 * (t0 + t1)));
                let angle = dot(dir, n).abs().clamp(0.0, 1.0).acos().to_degrees();
                let opening = opening_at(m, schema, h.id, at);
                out.push(Pen { seg, host: h.id, at, dir, n, depth, angle, size, opening });
            }
        }
    }
    Ok(out)
}

/// The opening of `host` whose body holds the point (5 mm of slack).
fn opening_at(m: &Model, schema: &Schema, host: EntityId, at: V3) -> Option<EntityId> {
    let openings = ifc::openings_of(m, schema, host).unwrap_or_default();
    bodies(m, &openings, false).into_iter().find_map(|b| {
        let l = b.local(at);
        (0..3).all(|k| l[k] >= b.local_lo[k] - 0.005 && l[k] <= b.local_hi[k] + 0.005).then_some(b.id)
    })
}

fn pen_json(m: &Model, schema: &Schema, p: &Pen) -> J {
    json!({
        "segment": guid(m, schema, p.seg),
        "host": guid(m, schema, p.host),
        "host_class": m.get(p.host).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone()),
        "host_name": name_of(m, schema, p.host),
        "storey": container_of(m, schema, p.host).and_then(|s| guid(m, schema, s)),
        "at": r3v(p.at),
        "dir": r3v(p.dir),
        "depth": r6(p.depth),
        "angle": (p.angle * 10.0).round() / 10.0,
        "size": p.size.json(),
        "systems": systems_of(m, schema, p.seg).into_iter().filter_map(|s| name_of(m, schema, s)).collect::<Vec<_>>(),
        "opening": p.opening.and_then(|o| guid(m, schema, o)),
    })
}

/// `penetrations {system?, storey?}`.
pub(super) fn op_penetrations(m: &Model, schema: &Schema, v: &J) -> Result<J, ApiErr> {
    let all = find(m, schema, &Filter::of(v))?;
    let without = all.iter().filter(|p| p.opening.is_none()).count();
    Ok(json!({
        "total": all.len(),
        "without_opening": without,
        "penetrations": all.iter().map(|p| pen_json(m, schema, p)).collect::<Vec<_>>(),
    }))
}

// ------------------------------------------------------------------------------------------- openings

/// The opening that a passage needs, in the plane of its host: `u` across (the direction the axis leans to, or the
/// horizontal of the host), `v = n x u`; width along `u`, height along `v`, round or not.
struct Hole {
    host: EntityId,
    segs: Vec<EntityId>,
    centre: V3,
    n: V3,
    u: V3,
    w: f64,
    h: f64,
    round: bool,
}

fn hole_of(p: &Pen, clearance: f64, rect: bool) -> Result<Hole, String> {
    let cos = dot(p.dir, p.n).abs();
    if cos < 0.2 {
        return Err("passage_too_flat".into());
    }
    let lean = sub(p.dir, mul(p.n, dot(p.dir, p.n)));
    let u = match unit(lean).filter(|_| p.angle > 1.0) {
        Some(u) => u,
        None => {
            // straight through: across is the horizontal of the host plane (or any for a slab)
            unit(cross([0.0, 0.0, 1.0], p.n)).unwrap_or([1.0, 0.0, 0.0])
        }
    };
    let v = cross(p.n, u);
    let (sw, sh) = match p.size {
        Size::Round(d) => (d, d),
        Size::Rect(w, h) => {
            // the width of a duct is horizontal: which of u, v is nearer to horizontal takes it
            if u[2].abs() <= v[2].abs() {
                (w, h)
            } else {
                (h, w)
            }
        }
    };
    let tan = (1.0 - cos * cos).max(0.0).sqrt() / cos;
    let thick = p.depth * cos;
    let w = sw / cos + thick * tan + 2.0 * clearance;
    let h = sh + 2.0 * clearance;
    let round = !rect && matches!(p.size, Size::Round(_)) && p.angle <= 1.0;
    Ok(Hole { host: p.host, segs: vec![p.seg], centre: p.at, n: p.n, u, w, h, round })
}

/// Holes of one host closer than `gap` become one rectangle around them.
fn merge(mut holes: Vec<Hole>, gap: f64) -> Vec<Hole> {
    loop {
        let mut joined = false;
        'outer: for i in 0..holes.len() {
            for j in i + 1..holes.len() {
                let (a, b) = (&holes[i], &holes[j]);
                if a.host != b.host {
                    continue;
                }
                // both in the frame of the first: u, v of the plane
                let v = cross(a.n, a.u);
                let rect = |h: &Hole| {
                    let c = sub(h.centre, a.centre);
                    let (cu, cv) = (dot(c, a.u), dot(c, v));
                    let (hw, hh) = if dot(h.u, a.u).abs() > 0.7 { (h.w / 2.0, h.h / 2.0) } else { (h.h / 2.0, h.w / 2.0) };
                    (cu - hw, cu + hw, cv - hh, cv + hh)
                };
                let (ra, rb) = (rect(a), rect(b));
                let du = (rb.0 - ra.1).max(ra.0 - rb.1);
                let dv = (rb.2 - ra.3).max(ra.2 - rb.3);
                if du.max(dv) < gap {
                    let (u0, u1, v0, v1) = (ra.0.min(rb.0), ra.1.max(rb.1), ra.2.min(rb.2), ra.3.max(rb.3));
                    let centre = add(a.centre, add(mul(a.u, 0.5 * (u0 + u1)), mul(v, 0.5 * (v0 + v1))));
                    let mut segs = a.segs.clone();
                    segs.extend(b.segs.iter().copied());
                    let nh = Hole { host: a.host, segs, centre, n: a.n, u: a.u, w: u1 - u0, h: v1 - v0, round: false };
                    holes.remove(j);
                    holes[i] = nh;
                    joined = true;
                    break 'outer;
                }
            }
        }
        if !joined {
            return holes;
        }
    }
}

/// The frame of a host for new elements placed in it.
fn host_site(m: &Model, schema: &Schema, host: EntityId) -> Result<Site, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let world = ifc::product_world_transform(m, &units, host).map_err(|e| err("model_broken", format!("placement of the host: {e}")))?;
    let ty = m.get(host).map(|e| e.type_name.to_string()).unwrap_or_default();
    let slot = ifc::attribute_slot(schema, &ty, "ObjectPlacement").map_err(|e| bad(e.to_string()))?.index;
    let placement = m.get(host).and_then(|e| e.attributes.get(slot)).and_then(|v| v.as_ref_id());
    let context = body_context(m).ok_or_else(|| err("not_supported_for_format", "the model has no geometric representation context"))?;
    let owner = if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        Some(first_of(m, "IFCOWNERHISTORY").ok_or_else(|| err("not_supported_for_format", "no IfcOwnerHistory in the model"))?)
    } else {
        None
    };
    Ok(Site { container: host, placement, inv: invert(&world), to_m: units.length_to_metres, context, owner, container_z: world.origin[2] })
}

/// `IfcCircleProfileDef` of radius `rad` (model units) at the origin.
fn circle_profile(ops: &mut Vec<AuthorOp>, rad: f64) -> usize {
    ops.push(AuthorOp::Create { type_name: "IfcCartesianPoint".into(), attributes: named(&[("Coordinates", super::ifc_author::reals(&[0.0, 0.0]))]) });
    let c = ops.len() - 1;
    ops.push(AuthorOp::Create { type_name: "IfcAxis2Placement2D".into(), attributes: named(&[("Location", r(c))]) });
    let pos = ops.len() - 1;
    ops.push(AuthorOp::Create {
        type_name: "IfcCircleProfileDef".into(),
        attributes: named(&[("ProfileType", IV::Enum("AREA".into())), ("Position", r(pos)), ("Radius", real(rad))]),
    });
    ops.len() - 1
}

/// What a derived opening keeps to be made again: its segments and how it was made.
struct Recipe {
    clearance: f64,
    rect: bool,
    merge_gap: Option<f64>,
}

/// Make the openings of `holes`; their GlobalIds.
fn make(m: &mut Model, schema: &'static Schema, holes: &[Hole], how: &Recipe, t: &mut Touched) -> Result<Vec<String>, ApiErr> {
    let mut made = Vec::new();
    for hole in holes {
        let host = m.get(hole.host).map(|_| hole.host).ok_or_else(|| bad("the host is gone"))?;
        let s = host_site(m, schema, host)?;
        let hb = bodies(m, &[host], false);
        let Some(hb) = hb.first() else { continue };
        let (lo, hi) = hb.span(hole.n);
        let over = 0.02;
        let depth = hi - lo + 2.0 * over;
        // the opening starts on the far side of the face it is cut from and goes through the host
        let c = add(hole.centre, mul(hole.n, lo - over - dot(hole.centre, hole.n)));
        let mut ops = Vec::new();
        let pl = placement(&mut ops, &s, c, hole.u, hole.n, s.placement)?;
        let mut attrs = named(&[("Name", IV::Text("Penetration".into())), ("ObjectPlacement", r(pl))]);
        if ifc::attribute_slot(schema, "IfcOpeningElement", "PredefinedType").is_ok() {
            attrs.push(("PredefinedType".into(), IV::Enum("OPENING".into())));
        }
        if let Some(o) = s.owner {
            attrs.push(("OwnerHistory".into(), IV::Ref(o)));
        }
        ops.push(AuthorOp::Create { type_name: "IfcOpeningElement".into(), attributes: attrs });
        let open = ops.len() - 1;
        let prof = if hole.round { circle_profile(&mut ops, s.len(hole.w / 2.0)) } else { rect_profile(&mut ops, s.len(hole.w), s.len(hole.h), 0.0, 0.0) };
        let solid = extrude(&mut ops, prof, s.len(depth));
        body(&mut ops, &s, solid, open);
        let mut voids = named(&[("RelatingBuildingElement", IV::Ref(host)), ("RelatedOpeningElement", r(open))]);
        if let Some(o) = s.owner {
            voids.push(("OwnerHistory".into(), IV::Ref(o)));
        }
        ops.push(AuthorOp::Create { type_name: "IfcRelVoidsElement".into(), attributes: voids });
        let out = run_batch(m, schema, &ops, open)?;
        let id = out.product;
        let g = guid(m, schema, id).unwrap_or_default();
        let from: Vec<String> = hole.segs.iter().filter_map(|x| guid(m, schema, *x)).collect();
        let k = s.to_m;
        let mut props = vec![
            (id, AUTO_SET.to_string(), "Source".to_string(), json!("penetration"), Some("IFCLABEL")),
            (id, AUTO_SET.to_string(), "From".to_string(), json!(from.join(" ")), Some("IFCTEXT")),
            (id, AUTO_SET.to_string(), "Clearance".to_string(), json!(how.clearance / k), Some("IFCLENGTHMEASURE")),
            (id, AUTO_SET.to_string(), "Shape".to_string(), json!(if how.rect { "rect" } else { "auto" }), Some("IFCLABEL")),
        ];
        if hole.round {
            props.push((id, AUTO_SET.to_string(), "Diameter".to_string(), json!(hole.w / k), Some("IFCPOSITIVELENGTHMEASURE")));
        } else {
            props.push((id, AUTO_SET.to_string(), "Width".to_string(), json!(hole.w / k), Some("IFCPOSITIVELENGTHMEASURE")));
            props.push((id, AUTO_SET.to_string(), "Height".to_string(), json!(hole.h / k), Some("IFCPOSITIVELENGTHMEASURE")));
        }
        if let Some(gap) = how.merge_gap {
            props.push((id, AUTO_SET.to_string(), "MergeGap".to_string(), json!(gap / k), Some("IFCLENGTHMEASURE")));
        }
        write_props(m, schema, props, t)?;
        t.created.push(g.clone());
        if let Some(hg) = guid(m, schema, host) {
            if !t.changed.contains(&hg) {
                t.changed.push(hg);
            }
        }
        made.push(g);
    }
    Ok(made)
}

fn holes_for(pens: &[Pen], how: &Recipe) -> (Vec<Hole>, Vec<(EntityId, EntityId, String)>) {
    let mut holes = Vec::new();
    let mut skipped = Vec::new();
    for p in pens.iter().filter(|p| p.opening.is_none()) {
        match hole_of(p, how.clearance, how.rect) {
            Ok(h) => holes.push(h),
            Err(why) => skipped.push((p.seg, p.host, why)),
        }
    }
    let holes = match how.merge_gap {
        Some(g) => merge(holes, g),
        None => holes,
    };
    (holes, skipped)
}

/// The action `add_penetrations`.
pub(super) fn add_penetrations(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let clearance = num(p, "clearance")?.ok_or_else(|| {
        ApiErr::from(
            Refusal::bad(
                "clearance_not_set",
                "the gap around a pipe or duct in its opening is not set: give \"clearance\" (metres; the palette has no penetration_clearance for the system)",
            )
            .param("clearance")
            .fix(json!({"op": "edit", "action": "add_penetrations", "params": {"clearance": 0.02}})),
        )
    })?;
    if !(0.0..=1.0).contains(&clearance) {
        return Err(Refusal::bad("param_out_of_range", "\"clearance\" is 0..1 m").param("clearance").into());
    }
    let rect = match p.get("shape").and_then(|x| x.as_str()) {
        None | Some("auto") => false,
        Some("rect") => true,
        Some(other) => return Err(Refusal::bad("param_bad_value", format!("\"shape\" is auto or rect, not {other}")).param("shape").into()),
    };
    let merge_gap = if p.get("merge").and_then(|x| x.as_bool()) == Some(true) {
        Some(num(p, "merge_gap")?.filter(|g| *g >= 0.0).ok_or_else(|| {
            ApiErr::from(Refusal::bad("merge_gap_not_set", "\"merge\" needs \"merge_gap\": how close two openings of one host must be to become one (metres)").param("merge_gap"))
        })?)
    } else {
        None
    };
    let how = Recipe { clearance, rect, merge_gap };
    let pens = find(m, schema, &Filter::of(p))?;
    let (holes, skipped) = holes_for(&pens, &how);
    let made = make(m, schema, &holes, &how, t)?;
    t.info.insert("openings".into(), json!(made.len()));
    t.info.insert("penetrations".into(), json!(pens.len()));
    t.info.insert("had_opening".into(), json!(pens.iter().filter(|p| p.opening.is_some()).count()));
    if !skipped.is_empty() {
        t.info.insert(
            "skipped".into(),
            json!(skipped
                .iter()
                .map(|(s, h, why)| json!({"segment": guid(m, schema, *s), "host": guid(m, schema, *h), "reason": why}))
                .collect::<Vec<_>>()),
        );
    }
    Ok(())
}

/// A derived opening: its segments (GlobalIds) and how it was made.
struct Derived {
    id: EntityId,
    from: Vec<String>,
    how: Recipe,
}

fn derived_openings(m: &Model, schema: &Schema) -> Vec<Derived> {
    let units = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    m.ids_of_type("IFCOPENINGELEMENT")
        .iter()
        .filter(|id| prop_text(m, schema, **id, AUTO_SET, "Source").as_deref() == Some("penetration"))
        .map(|id| Derived {
            id: *id,
            from: prop_text(m, schema, *id, AUTO_SET, "From").unwrap_or_default().split_whitespace().map(str::to_string).collect(),
            how: Recipe {
                clearance: prop_real(m, schema, *id, AUTO_SET, "Clearance").unwrap_or(0.0) * units,
                rect: prop_text(m, schema, *id, AUTO_SET, "Shape").as_deref() == Some("rect"),
                merge_gap: prop_real(m, schema, *id, AUTO_SET, "MergeGap").map(|g| g * units),
            },
        })
        .collect()
}

/// The GlobalIds of derived elements that name a source the model does not have (decision 9: `derived_orphan`).
pub(super) fn orphans(m: &Model, schema: &Schema) -> Vec<(EntityId, Vec<String>)> {
    let mut out = Vec::new();
    for d in derived_openings(m, schema) {
        let missing: Vec<String> = d.from.iter().filter(|g| super::ifc_edit::find_guid(m, g).is_err()).cloned().collect();
        if !missing.is_empty() {
            out.push((d.id, missing));
        }
    }
    out
}

/// After an edit: the derived openings of segments that changed are made again, those of segments that are gone are
/// removed, in the same step of the history.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, t: &mut Touched) -> Result<(), ApiErr> {
    let touched: HashSet<&String> = t.changed.iter().chain(t.deleted.iter()).collect();
    if touched.is_empty() {
        return Ok(());
    }
    let affected: Vec<Derived> = derived_openings(m, schema)
        .into_iter()
        .filter(|d| d.from.iter().any(|g| touched.contains(g)))
        .collect();
    if affected.is_empty() {
        return Ok(());
    }
    let mut again: Vec<(Vec<EntityId>, Recipe)> = Vec::new();
    for d in affected {
        let segs: Vec<EntityId> = d.from.iter().filter_map(|g| super::ifc_edit::find_guid(m, g).ok()).collect();
        let mut gone = Vec::new();
        cascade_remove(m, schema, d.id, &mut gone)?;
        for g in gone {
            if !t.deleted.contains(&g) {
                t.deleted.push(g);
            }
        }
        if !segs.is_empty() {
            again.push((segs, d.how));
        }
    }
    let mut remade = 0;
    for (segs, how) in again {
        let f = Filter { system: None, storey: None, segments: Some(segs.into_iter().collect()) };
        let pens = find(m, schema, &f)?;
        let (holes, _) = holes_for(&pens, &how);
        remade += make(m, schema, &holes, &how, t)?.len();
    }
    t.info.insert("penetrations_remade".into(), json!(remade));
    Ok(())
}

// ------------------------------------------------------------------------------------------- the table

/// `penetration_table {system?, storey?, format?}`.
pub(super) fn op_table(m: &Model, schema: &Schema, v: &J) -> Result<J, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let k = units.length_to_metres;
    let pens = find(m, schema, &Filter::of(v))?;
    // one row per opening, with every segment through it
    let mut order: Vec<EntityId> = Vec::new();
    let mut by_opening: HashMap<EntityId, Vec<&Pen>> = HashMap::new();
    for p in &pens {
        if let Some(o) = p.opening {
            if !by_opening.contains_key(&o) {
                order.push(o);
            }
            by_opening.entry(o).or_default().push(p);
        }
    }
    let mut rows = Vec::new();
    for o in order {
        let list = &by_opening[&o];
        let first = list[0];
        let host = first.host;
        let ob = bodies(m, &[o], false);
        let hb = bodies(m, &[host], false);
        let (Some(ob), Some(hb)) = (ob.first(), hb.first()) else { continue };
        let centre = ob.centre();
        let wall = is_a(m, schema, host, "IfcWall");
        let storey = container_of(m, schema, host);
        let mut row = json!({
            "opening": guid(m, schema, o),
            "host": guid(m, schema, host),
            "host_name": name_of(m, schema, host),
            "host_class": m.get(host).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone()),
            "storey": storey.and_then(|s| name_of(m, schema, s)),
        });
        if wall {
            // the frame of the wall: x along the axis from its start, z up from its bottom
            let l = hb.local(centre);
            row["side"] = json!("left");
            row["along"] = json!(r6(l[0] - hb.local_lo[0]));
            row["height"] = json!(r6(l[2] - hb.local_lo[2]));
        } else {
            let origin = storey
                .and_then(|s| ifc::product_world_transform(m, &units, s).ok())
                .map(|w| w.origin)
                .unwrap_or([0.0; 3]);
            row["x"] = json!(r6(centre[0] - origin[0]));
            row["y"] = json!(r6(centre[1] - origin[1]));
        }
        let d = prop_real(m, schema, o, AUTO_SET, "Diameter").map(|x| x * k);
        let (w, h) = (prop_real(m, schema, o, AUTO_SET, "Width").map(|x| x * k), prop_real(m, schema, o, AUTO_SET, "Height").map(|x| x * k));
        let size = match (d, w, h) {
            (Some(d), _, _) => json!({"shape": "round", "diameter": r6(d)}),
            (_, Some(w), Some(h)) => json!({"shape": "rect", "width": r6(w), "height": r6(h)}),
            _ => {
                // an opening of another program: its box across the normal of the host
                let n = hb.axis(hb.thin_axis());
                let ks: Vec<usize> = {
                    let along = (0..3).max_by(|x, y| dot(ob.axis(*x), n).abs().total_cmp(&dot(ob.axis(*y), n).abs())).unwrap_or(2);
                    (0..3).filter(|x| *x != along).collect()
                };
                json!({"shape": "rect", "width": r6(ob.extent(ks[0])), "height": r6(ob.extent(ks[1]))})
            }
        };
        row["size"] = size;
        let mut systems: Vec<String> = list.iter().flat_map(|p| systems_of(m, schema, p.seg)).filter_map(|s| name_of(m, schema, s)).collect();
        systems.sort();
        systems.dedup();
        row["systems"] = json!(systems);
        row["segments"] = json!(list.iter().map(|p| json!({"guid": guid(m, schema, p.seg), "size": p.size.json()})).collect::<Vec<_>>());
        rows.push(row);
    }
    let missing = pens.iter().filter(|p| p.opening.is_none()).count();
    match v.get("format").and_then(|x| x.as_str()).unwrap_or("json") {
        "json" => Ok(json!({"rows": rows, "total": rows.len(), "without_opening": missing})),
        "csv" => Ok(json!({"format": "csv", "text": csv(&rows), "total": rows.len(), "without_opening": missing})),
        other => Err(Refusal::bad("param_bad_value", format!("\"format\" is json or csv, not {other}")).param("format").into()),
    }
}

fn csv(rows: &[J]) -> String {
    let head = "opening;host;host_name;host_class;storey;side;along_m;height_m;x_m;y_m;shape;diameter_m;width_m;height_hole_m;systems;segments";
    let mut out = String::from(head);
    out.push('\n');
    let cell = |v: &J| -> String {
        let s = match v {
            J::Null => String::new(),
            J::String(s) => s.clone(),
            other => other.to_string(),
        };
        if s.contains([';', '"', '\n']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s
        }
    };
    for r in rows {
        let size = &r["size"];
        let cols = [
            cell(&r["opening"]),
            cell(&r["host"]),
            cell(&r["host_name"]),
            cell(&r["host_class"]),
            cell(&r["storey"]),
            cell(&r["side"]),
            cell(&r["along"]),
            cell(&r["height"]),
            cell(&r["x"]),
            cell(&r["y"]),
            cell(&size["shape"]),
            cell(&size["diameter"]),
            cell(&size["width"]),
            cell(&size["height"]),
            cell(&json!(r["systems"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default())),
            cell(&json!(r["segments"].as_array().map(|a| a.iter().filter_map(|x| x["guid"].as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default())),
        ];
        out.push_str(&cols.join(";"));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(lo: V3, hi: V3) -> Body {
        let c = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
        let quads = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
        let mut tris = Vec::new();
        for q in quads {
            tris.push([c(q[0]), c(q[1]), c(q[2])]);
            tris.push([c(q[0]), c(q[2]), c(q[3])]);
        }
        Body { id: EntityId(1), world: Transform::identity(), local_lo: lo, local_hi: hi, lo, hi, tris, triangles: 12 }
    }

    #[test]
    fn a_line_through_a_wall_is_inside_for_its_thickness() {
        let wall = cube([0.0, 0.0, 0.0], [5.0, 0.3, 3.0]);
        let parts = inside_parts(&wall, [1.0, -1.0, 1.0], [1.0, 2.0, 1.0]);
        assert_eq!(parts.len(), 1, "{parts:?}");
        let (t0, t1) = parts[0];
        assert!((t1 - t0) * 3.0 - 0.3 < 1e-9, "{parts:?}");
        // a line that starts inside the wall
        let parts = inside_parts(&wall, [1.0, 0.1, 1.0], [1.0, 2.0, 1.0]);
        assert_eq!(parts.len(), 1);
        assert!(parts[0].0.abs() < 1e-12);
        // a line beside it
        assert!(inside_parts(&wall, [6.0, -1.0, 1.0], [6.0, 2.0, 1.0]).is_empty());
        assert_eq!(wall.thin_axis(), 1);
    }

    #[test]
    fn a_leaning_pipe_gets_a_longer_opening() {
        let p = |angle: f64| Pen {
            seg: EntityId(1),
            host: EntityId(2),
            at: [0.0; 3],
            dir: [angle.to_radians().sin(), angle.to_radians().cos(), 0.0],
            n: [0.0, 1.0, 0.0],
            depth: 0.3 / angle.to_radians().cos(),
            angle,
            size: Size::Round(0.1),
            opening: None,
        };
        let straight = hole_of(&p(0.0), 0.02, false).unwrap();
        assert!(straight.round && (straight.w - 0.14).abs() < 1e-9 && (straight.h - 0.14).abs() < 1e-9);
        let lean = hole_of(&p(30.0), 0.02, false).unwrap();
        assert!(!lean.round && lean.w > 0.14 + 0.15 && (lean.h - 0.14).abs() < 1e-9, "{} {}", lean.w, lean.h);
        assert!(hole_of(&p(85.0), 0.02, false).is_err());
    }
}
