// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C14.1-14.2: walls that know each other. A wall made by SikkatuCAD has
//!
//!  - an `Axis` (`IfcPolyline` from 0 to its length along its local x) — the line it was drawn on;
//!  - a body: an `IfcArbitraryClosedProfileDef` outline extruded up (`IfcExtrudedAreaSolid`);
//!  - `SKT_Wall`: `Thickness`, `Height`, `Justify` (`axis`, `left`, `right`: the line is the middle, the left or the
//!    right face) and `Offset` (from the line to the middle of the body, to the left);
//!  - layers when asked (`layers` or a wall type of the palette): `IfcMaterialLayerSet` and
//!    `IfcMaterialLayerSetUsage` (layers from the right face to the left; for an outer wall drawn counter-clockwise
//!    round the house that is from outside in), the thickness is their sum.
//!
//! After every edit that touches such walls (`follow`), joins are made again: an end of a new or moved wall within
//! [`JOIN_TOL`] of another wall's end or middle line goes onto it; where ends meet the bodies are mitred (the faces
//! of neighbours by angle meet; nearly in line — a butt joint), where an end meets the middle of another wall it stops
//! at its face; `IfcRelConnectsPathElements` says which (`ATSTART`, `ATEND`, `ATPATH`). Walls of other programs are
//! not rebuilt. Two walls crossing in their middles are not cut by themselves: `add_wall` names them in `crossing`,
//! `split_wall` cuts.
use std::collections::{HashMap, HashSet};

use ifc::geometry::Transform;
use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{extrude, label, named, placement, product_op, r, real, report, run_batch, site, xy, Site};
use super::ifc_edit::{apply_pt, bad, cascade_remove, collect_garbage, guid, invert, is_a, num, place_delta, push, relations_of, Touched, IV, V3};
use super::ifc_mep::{attr, attr_ref, attr_refs, name_of, prop_real, write_props};
use super::ifc_penetration::{bodies, container_of, ids_of, prop_text};
use super::*;
use crate::refusal::Refusal;

pub(super) const WALL_SET: &str = "SKT_Wall";
/// An end this close to another wall's end or middle line is joined to it (metres).
pub(super) const JOIN_TOL: f64 = 0.08;
/// Two points this close are one node.
const SAME: f64 = 0.001;

type P2 = [f64; 2];

fn sub2(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn add2(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul2(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}
fn dot2(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross2(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len2(a: P2) -> f64 {
    dot2(a, a).sqrt()
}
fn unit2(a: P2) -> P2 {
    let l = len2(a).max(1e-12);
    [a[0] / l, a[1] / l]
}
/// The left normal of a direction.
fn left(d: P2) -> P2 {
    [-d[1], d[0]]
}

/// Where the lines p + s·u and q + t·v meet; `None` when they are parallel.
fn meet(p: P2, u: P2, q: P2, v: P2) -> Option<P2> {
    let den = cross2(u, v);
    if den.abs() < 1e-9 {
        return None;
    }
    let s = cross2(sub2(q, p), v) / den;
    Some(add2(p, mul2(u, s)))
}

/// Distance from `p` to the segment a-b and the parameter (0..1) of the nearest point.
pub(super) fn to_segment(p: P2, a: P2, b: P2) -> (f64, f64) {
    let d = sub2(b, a);
    let l2 = dot2(d, d);
    let t = if l2 < 1e-18 { 0.0 } else { (dot2(sub2(p, a), d) / l2).clamp(0.0, 1.0) };
    (len2(sub2(p, add2(a, mul2(d, t)))), t)
}

/// A wall in plan: the middle line of its body, its thickness and its height range.
#[derive(Clone, Debug)]
pub(super) struct Wall {
    pub id: EntityId,
    /// The middle line of the body (world, metres).
    pub a: P2,
    pub b: P2,
    pub t: f64,
    pub z0: f64,
    pub z1: f64,
    /// Made by SikkatuCAD (has `SKT_Wall`): joins rebuild it.
    pub ours: bool,
    /// A boundary between rooms without a wall (`IfcVirtualElement`), thickness 0.
    pub virt: bool,
    pub storey: Option<EntityId>,
}

impl Wall {
    pub fn len(&self) -> f64 {
        len2(sub2(self.b, self.a))
    }
    pub fn dir(&self) -> P2 {
        unit2(sub2(self.b, self.a))
    }
}

/// The two ends of the `Axis` polyline of a wall in its own frame (metres), when it has one.
pub(super) fn axis_of(m: &Model, schema: &Schema, wall: EntityId) -> Option<(V3, V3)> {
    let k = ifc::geometry::units::resolve(m).ok()?.length_to_metres;
    let rep = representation(m, schema, wall, "Axis")?;
    let item = attr_refs(m, schema, rep, "Items").into_iter().next()?;
    let pts = attr_refs(m, schema, item, "Points");
    let coords = |p: EntityId| -> Option<V3> {
        let v = attr(m, schema, p, "Coordinates")?;
        let l: Vec<f64> = v.as_list()?.iter().filter_map(|x| x.as_f64()).collect();
        Some([l.first().copied()? * k, l.get(1).copied().unwrap_or(0.0) * k, l.get(2).copied().unwrap_or(0.0) * k])
    };
    Some((coords(*pts.first()?)?, coords(*pts.last()?)?))
}

/// The representation of a product with the identifier (`Body`, `Axis`).
pub(super) fn representation(m: &Model, schema: &Schema, product: EntityId, ident: &str) -> Option<EntityId> {
    let pds = attr_ref(m, schema, product, "Representation")?;
    attr_refs(m, schema, pds, "Representations").into_iter().find(|rep| {
        attr(m, schema, *rep, "RepresentationIdentifier").and_then(|v| v.as_text().map(|s| s.eq_ignore_ascii_case(ident))).unwrap_or(false)
    })
}

/// The extruded solid of the body of a wall made by SikkatuCAD; under the clipping of a sloping top (stage C27) it is
/// the first operand.
fn body_solid(m: &Model, schema: &Schema, wall: EntityId) -> Option<EntityId> {
    let rep = representation(m, schema, wall, "Body")?;
    let is = |i: EntityId, ty: &str| m.get(i).is_some_and(|e| e.type_name.eq_ignore_ascii_case(ty));
    attr_refs(m, schema, rep, "Items").into_iter().find_map(|i| {
        if is(i, "IFCEXTRUDEDAREASOLID") {
            Some(i)
        } else if is(i, "IFCBOOLEANCLIPPINGRESULT") {
            attr_ref(m, schema, i, "FirstOperand").filter(|f| is(*f, "IFCEXTRUDEDAREASOLID"))
        } else {
            None
        }
    })
}

pub(super) fn is_ours(m: &Model, schema: &Schema, id: EntityId) -> bool {
    prop_real(m, schema, id, WALL_SET, "Thickness").is_some()
}

/// The walls (and the boundaries without a wall when `virtual_too`) of a storey, or of the model.
pub(super) fn walls_of(m: &Model, schema: &Schema, storey: Option<EntityId>, virtual_too: bool) -> Vec<Wall> {
    walls_in(m, schema, storey, virtual_too, true)
}

/// The same; the walls of other programs (whose bodies must be meshed to be read) only when `foreign_too`.
pub(super) fn walls_in(m: &Model, schema: &Schema, storey: Option<EntityId>, virtual_too: bool, foreign_too: bool) -> Vec<Wall> {
    let Ok(units) = ifc::geometry::units::resolve(m) else { return Vec::new() };
    let k = units.length_to_metres;
    let mut ids = ids_of(m, schema, "IfcWall");
    if virtual_too && schema.entity("IfcVirtualElement").is_some() {
        ids.extend(m.ids_of_type("IFCVIRTUALELEMENT").iter().copied().filter(|v| is_ours(m, schema, *v)));
    }
    let ids: Vec<EntityId> = ids.into_iter().filter(|w| storey.is_none() || container_of(m, schema, *w) == storey).collect();
    let mut out = Vec::new();
    let mut foreign = Vec::new();
    for id in ids {
        let virt = is_a(m, schema, id, "IfcVirtualElement");
        if is_ours(m, schema, id) {
            let (Some((a, b)), Ok(world)) = (axis_of(m, schema, id), ifc::product_world_transform(m, &units, id)) else { continue };
            let t = prop_real(m, schema, id, WALL_SET, "Thickness").unwrap_or(0.0) * k;
            let off = prop_real(m, schema, id, WALL_SET, "Offset").unwrap_or(0.0) * k;
            // C27: a wall taken from another program may have a sloping top (`HeightEnd` at the end of its axis)
            let h = prop_real(m, schema, id, WALL_SET, "Height").unwrap_or(0.0).max(prop_real(m, schema, id, WALL_SET, "HeightEnd").unwrap_or(0.0)) * k;
            let wa = apply_pt(&world, [a[0], a[1] + off, 0.0]);
            let wb = apply_pt(&world, [b[0], b[1] + off, 0.0]);
            out.push(Wall { id, a: [wa[0], wa[1]], b: [wb[0], wb[1]], t, z0: world.origin[2], z1: world.origin[2] + h, ours: true, virt, storey: container_of(m, schema, id) });
        } else if !virt && foreign_too {
            foreign.push(id);
        }
    }
    // a wall of another program: the long side of its box in plan
    for b in bodies(m, &foreign, false) {
        let flat: Vec<usize> = (0..3).filter(|k| b.axis(*k)[2].abs() < 0.5).collect();
        if flat.len() != 2 {
            continue;
        }
        let (ka, kt) = if b.extent(flat[0]) >= b.extent(flat[1]) { (flat[0], flat[1]) } else { (flat[1], flat[0]) };
        let mid: V3 = std::array::from_fn(|i| (b.local_lo[i] + b.local_hi[i]) / 2.0);
        let (mut p, mut q) = (mid, mid);
        p[ka] = b.local_lo[ka];
        q[ka] = b.local_hi[ka];
        let (wp, wq) = (apply_pt(&b.world, p), apply_pt(&b.world, q));
        out.push(Wall { id: b.id, a: [wp[0], wp[1]], b: [wq[0], wq[1]], t: b.extent(kt), z0: b.lo[2], z1: b.hi[2], ours: false, virt: false, storey: container_of(m, schema, b.id) });
    }
    out
}

// ------------------------------------------------------------------------------------------- a new wall

/// One layer of a wall: the name of its material, its thickness (metres), whether it is a ventilated air gap.
#[derive(Clone, Debug)]
pub(super) struct Layer {
    pub material: String,
    pub thickness: f64,
    pub ventilated: bool,
}

/// The layers of a wall from a request: `layers: [{material, thickness, ventilated?}]` (a material is an id of the
/// palette's `materials` or a name of one's own), or `type` (a wall type of the palette, the built-in or one's own).
/// Names of the palette come in `lang` (`en` by default). `None` when the request names neither.
pub(super) fn layers_of(p: &J) -> Result<Option<(String, Vec<Layer>)>, ApiErr> {
    let lang = p.get("lang").and_then(|x| x.as_str()).unwrap_or("en");
    let (name, list) = if let Some(t) = p.get("type").and_then(|x| x.as_str()) {
        let wt = super::ifc_palette::wall_type(t, lang).ok_or_else(|| {
            ApiErr::from(Refusal::bad("wall_type_unknown", format!("\"type\": the palette has no wall type {t}")).param("type"))
        })?;
        (wt["name"].as_str().unwrap_or(t).to_string(), wt["layers"].clone())
    } else if let Some(l) = p.get("layers") {
        (p.get("layers_name").and_then(|x| x.as_str()).unwrap_or("Wall layers").to_string(), l.clone())
    } else {
        return Ok(None);
    };
    let arr = list.as_array().filter(|a| !a.is_empty()).ok_or_else(|| bad("\"layers\" is a list of {material, thickness} from the right face to the left"))?;
    let mut out = Vec::new();
    for (i, l) in arr.iter().enumerate() {
        let mat = l["material"].as_str().filter(|s| !s.trim().is_empty()).ok_or_else(|| bad(format!("layer {}: no \"material\"", i + 1)))?;
        let th = l["thickness"].as_f64().filter(|x| x.is_finite() && *x > 0.0 && *x <= 2.0).ok_or_else(|| bad(format!("layer {}: \"thickness\" must be above 0 and up to 2 (metres)", i + 1)))?;
        let (shown, ventilated) = super::ifc_palette::material(mat.trim(), lang);
        out.push(Layer { material: shown, thickness: th, ventilated: l["ventilated"].as_bool().unwrap_or(ventilated) });
    }
    Ok(Some((name, out)))
}

/// The authoring ops of the layers of a wall: `IfcMaterialLayerSet` and its usage tied to `wall` (an op or an
/// entity) by `IfcRelAssociatesMaterial`. Materials the model has are taken by name; a new name makes a material.
pub(super) fn layer_ops(m: &Model, schema: &Schema, ops: &mut Vec<AuthorOp>, to_m: f64, owner: Option<EntityId>, wall: IV, set_name: &str, list: &[Layer], start: f64) {
    let mut mats: HashMap<String, IV> = HashMap::new();
    for id in m.ids_of_type("IFCMATERIAL") {
        if let Some(n) = attr(m, schema, *id, "Name").and_then(|v| v.as_text().map(str::to_string)) {
            mats.entry(n).or_insert(IV::Ref(*id));
        }
    }
    let len = |x: f64| x / to_m;
    let mut layer_refs = Vec::new();
    for l in list {
        let mref = match mats.get(&l.material) {
            Some(v) => v.clone(),
            None => {
                ops.push(AuthorOp::Create { type_name: "IfcMaterial".into(), attributes: named(&[("Name", IV::Text(l.material.as_str().into()))]) });
                let v = r(ops.len() - 1);
                mats.insert(l.material.clone(), v.clone());
                v
            }
        };
        let mut attrs = named(&[("Material", mref), ("LayerThickness", real(len(l.thickness)))]);
        if l.ventilated {
            attrs.push(("IsVentilated".into(), IV::Bool(true)));
        }
        ops.push(AuthorOp::Create { type_name: "IfcMaterialLayer".into(), attributes: attrs });
        layer_refs.push(r(ops.len() - 1));
    }
    ops.push(AuthorOp::Create {
        type_name: "IfcMaterialLayerSet".into(),
        attributes: named(&[("MaterialLayers", IV::List(layer_refs)), ("LayerSetName", IV::Text(set_name.into()))]),
    });
    let set = ops.len() - 1;
    ops.push(AuthorOp::Create {
        type_name: "IfcMaterialLayerSetUsage".into(),
        attributes: named(&[
            ("ForLayerSet", r(set)),
            ("LayerSetDirection", IV::Enum("AXIS2".into())),
            ("DirectionSense", IV::Enum("POSITIVE".into())),
            ("OffsetFromReferenceLine", real(len(start))),
        ]),
    });
    let usage = ops.len() - 1;
    let mut rel = named(&[("RelatedObjects", IV::List(vec![wall])), ("RelatingMaterial", r(usage))]);
    if let Some(o) = owner {
        rel.push(("OwnerHistory".into(), IV::Ref(o)));
    }
    ops.push(AuthorOp::Create { type_name: "IfcRelAssociatesMaterial".into(), attributes: rel });
}

/// The middle of the body from the drawn line, to its left (metres).
fn offset_of(justify: &str, t: f64) -> Result<f64, ApiErr> {
    match justify {
        "axis" => Ok(0.0),
        "left" => Ok(-t / 2.0),  // the line is the left face: the body lies to its right
        "right" => Ok(t / 2.0), // the line is the right face
        other => Err(Refusal::bad("param_bad_value", format!("\"justify\" is axis, left or right, not {other}")).param("justify").into()),
    }
}

fn closed_profile(ops: &mut Vec<AuthorOp>, s: &Site, pts: &[P2]) -> usize {
    let mut refs = Vec::new();
    for p in pts.iter().chain(std::iter::once(&pts[0])) {
        refs.push(r(super::ifc_author::point2(ops, s.len(p[0]), s.len(p[1]))));
    }
    ops.push(AuthorOp::Create { type_name: "IfcPolyline".into(), attributes: named(&[("Points", IV::List(refs))]) });
    let curve = ops.len() - 1;
    ops.push(AuthorOp::Create {
        type_name: "IfcArbitraryClosedProfileDef".into(),
        attributes: named(&[("ProfileType", IV::Enum("AREA".into())), ("OuterCurve", r(curve))]),
    });
    ops.len() - 1
}

/// `add_wall {start, end, height, thickness | layers | type, justify?, storey?, z?, name?}`.
pub(super) fn add_wall(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let a = xy(p.get("start").unwrap_or(&J::Null), "\"start\"")?;
    let b = xy(p.get("end").unwrap_or(&J::Null), "\"end\"")?;
    let len = len2(sub2(b, a));
    if len < 1e-6 {
        return Err(bad("a wall needs a start and an end that differ"));
    }
    let layers = layers_of(p)?;
    let th = match &layers {
        Some((_, l)) => l.iter().map(|x| x.thickness).sum(),
        None => super::ifc_author::pos_num(p, "thickness")?,
    };
    let h = super::ifc_author::pos_num(p, "height")?;
    let justify = p.get("justify").and_then(|x| x.as_str()).unwrap_or("axis").to_string();
    let off = offset_of(&justify, th)?;
    let s = site(m, schema, p, "storey", false)?;
    let z = num(p, "z")?.unwrap_or(s.container_z);
    let mut ops = Vec::new();
    let pl = placement(&mut ops, &s, [a[0], a[1], z], [b[0] - a[0], b[1] - a[1], 0.0], [0.0, 0.0, 1.0], s.placement)?;
    let prod = product_op(&mut ops, &s, "IfcWall", &label(p, "Wall"), pl);
    // the axis: the drawn line, from 0 to the length along local x
    let p0 = super::ifc_author::point2(&mut ops, 0.0, 0.0);
    let p1 = super::ifc_author::point2(&mut ops, s.len(len), 0.0);
    ops.push(AuthorOp::Create { type_name: "IfcPolyline".into(), attributes: named(&[("Points", IV::List(vec![r(p0), r(p1)]))]) });
    let axis = ops.len() - 1;
    ops.push(AuthorOp::ShapeRepresentation { context: s.context, items: vec![ifc::authoring_handle(axis)], identifier: Some("Axis".into()), representation_type: Some("Curve2D".into()) });
    let axis_rep = ops.len() - 1;
    ops.push(AuthorOp::AssignRepresentation { representation: ifc::authoring_handle(axis_rep), to: ifc::authoring_handle(prod) });
    // the body: a box for now; joins mitre it below
    let outline = [[0.0, off - th / 2.0], [len, off - th / 2.0], [len, off + th / 2.0], [0.0, off + th / 2.0]];
    let profile = closed_profile(&mut ops, &s, &outline);
    let solid = extrude(&mut ops, profile, s.len(h));
    super::ifc_author::body(&mut ops, &s, solid, prod);
    // layers
    if let Some((set_name, list)) = &layers {
        layer_ops(m, schema, &mut ops, s.to_m, s.owner, r(prod), set_name, list, off - th / 2.0);
    }
    let made = run_batch(m, schema, &ops, prod)?;
    let id = made.product;
    let k = s.to_m;
    // the wall first in `created`: callers take the first one as the new element
    report(m, schema, &made, t, "IfcWall");
    write_props(
        m,
        schema,
        vec![
            (id, WALL_SET.to_string(), "Thickness".to_string(), json!(th / k), Some("IFCPOSITIVELENGTHMEASURE")),
            (id, WALL_SET.to_string(), "Height".to_string(), json!(h / k), Some("IFCPOSITIVELENGTHMEASURE")),
            (id, WALL_SET.to_string(), "Justify".to_string(), json!(justify), Some("IFCLABEL")),
            (id, WALL_SET.to_string(), "Offset".to_string(), json!(off / k), Some("IFCLENGTHMEASURE")),
        ],
        t,
    )?;
    t.info.insert("length".into(), json!(len));
    t.info.insert("thickness".into(), json!(th));
    // crossings: not cut by themselves
    let me = walls_of(m, schema, container_of(m, schema, id), false);
    if let Some(w) = me.iter().find(|w| w.id == id) {
        let cross: Vec<J> = crossings(w, &me).into_iter().map(|(o, at)| json!({"wall": guid(m, schema, o), "at": [r4(at[0]), r4(at[1])]})).collect();
        if !cross.is_empty() {
            t.info.insert("crossing".into(), J::Array(cross));
        }
    }
    Ok(())
}

fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// Walls that `w` crosses in the middle of both, and where.
pub(super) fn crossings(w: &Wall, all: &[Wall]) -> Vec<(EntityId, P2)> {
    let mut out = Vec::new();
    for o in all.iter().filter(|o| o.id != w.id && !o.virt) {
        let (r, s) = (sub2(w.b, w.a), sub2(o.b, o.a));
        let den = cross2(r, s);
        if den.abs() < 1e-12 {
            continue;
        }
        let qp = sub2(o.a, w.a);
        let tt = cross2(qp, s) / den;
        let u = cross2(qp, r) / den;
        let ew = (o.t / 2.0 + 0.01) / w.len().max(1e-9);
        let eo = (w.t / 2.0 + 0.01) / o.len().max(1e-9);
        if tt > ew && tt < 1.0 - ew && u > eo && u < 1.0 - eo {
            out.push((o.id, add2(w.a, mul2(r, tt))));
        }
    }
    out
}

// ------------------------------------------------------------------------------------------- joins

/// How an end of a wall meets the others.
enum EndJoin {
    Free,
    /// Ends meet at a node: the walls there (with the end each meets by), sorted by angle.
    Corner,
    /// The end stops on the middle of another wall.
    Tee(usize),
}

/// The plan outline of every wall of SikkatuCAD in `all`, world coordinates, counter-clockwise; and the joins as
/// (wall index, its end 0/1, other index, other's end 0/1 or 2 for its middle).
fn outlines(all: &[Wall]) -> (HashMap<usize, Vec<P2>>, Vec<(usize, usize, usize, usize)>) {
    let mut out = HashMap::new();
    let mut joins = Vec::new();
    // the ends at each point
    let end_pt = |i: usize, e: usize| if e == 0 { all[i].a } else { all[i].b };
    for (i, w) in all.iter().enumerate() {
        if !w.ours || w.virt || w.len() < 1e-6 {
            continue;
        }
        let d = w.dir();
        let h = w.t / 2.0;
        let mut corners: [[P2; 2]; 2] = [[[0.0; 2]; 2]; 2]; // [end][0 = -n side, 1 = +n side]
        for e in 0..2 {
            let p = end_pt(i, e);
            // outward direction from this end, and its left normal
            let out_d = if e == 0 { d } else { mul2(d, -1.0) };
            let out_n = left(out_d);
            // who is here
            let mut group: Vec<(usize, usize)> = vec![(i, e)];
            let mut tee = None;
            for (j, o) in all.iter().enumerate() {
                if j == i || o.virt {
                    continue;
                }
                for oe in 0..2 {
                    if len2(sub2(end_pt(j, oe), p)) < SAME {
                        group.push((j, oe));
                    }
                }
                if tee.is_none() && group.iter().all(|g| g.0 != j) {
                    let (dist, t) = to_segment(p, o.a, o.b);
                    let margin = SAME / o.len().max(1e-9);
                    if dist < SAME && t > margin && t < 1.0 - margin {
                        tee = Some(j);
                    }
                }
            }
            let kind = if group.len() > 1 { EndJoin::Corner } else if let Some(j) = tee { EndJoin::Tee(j) } else { EndJoin::Free };
            // square end by default: the left of the outward direction and its right
            let sq_l = add2(p, mul2(out_n, h));
            let sq_r = sub2(p, mul2(out_n, h));
            let (mut cl, mut cr) = (sq_l, sq_r);
            match kind {
                EndJoin::Free => {}
                EndJoin::Corner => {
                    // the walls at the node by the angle of their outward direction
                    let mut by_angle: Vec<(f64, usize, usize)> = group
                        .iter()
                        .map(|(j, oe)| {
                            let o = &all[*j];
                            let od = if *oe == 0 { o.dir() } else { mul2(o.dir(), -1.0) };
                            (od[1].atan2(od[0]), *j, *oe)
                        })
                        .collect();
                    by_angle.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let me = by_angle.iter().position(|x| x.1 == i && x.2 == e).unwrap_or(0);
                    let k = by_angle.len();
                    let next = by_angle[(me + 1) % k];
                    let prev = by_angle[(me + k - 1) % k];
                    let face = |j: usize, oe: usize, side: f64| -> (P2, P2) {
                        let o = &all[j];
                        let od = if oe == 0 { o.dir() } else { mul2(o.dir(), -1.0) };
                        (add2(p, mul2(left(od), side * o.t / 2.0)), od)
                    };
                    let reach = 10.0 * by_angle.iter().map(|x| all[x.1].t / 2.0).fold(h, f64::max);
                    // my left face meets the right face of the next wall counter-clockwise
                    let (ml, md) = face(i, e, 1.0);
                    let (nr, nd) = face(next.1, next.2, -1.0);
                    if let Some(x) = meet(ml, md, nr, nd).filter(|x| len2(sub2(*x, p)) <= reach) {
                        cl = x;
                    }
                    let (mr, _) = face(i, e, -1.0);
                    let (pl, pd) = face(prev.1, prev.2, 1.0);
                    if let Some(x) = meet(mr, md, pl, pd).filter(|x| len2(sub2(*x, p)) <= reach) {
                        cr = x;
                    }
                    for (j, oe) in group.iter().skip(1) {
                        joins.push((i, e, *j, *oe));
                    }
                }
                EndJoin::Tee(j) => {
                    let o = &all[j];
                    let on = left(o.dir());
                    // the face of the other wall on my side
                    let far = end_pt(i, 1 - e);
                    let side = if dot2(sub2(far, o.a), on) >= 0.0 { 1.0 } else { -1.0 };
                    let fp = add2(o.a, mul2(on, side * o.t / 2.0));
                    if dot2(out_d, o.dir()).abs() < 0.98 {
                        if let Some(x) = meet(sq_l, out_d, fp, o.dir()) {
                            cl = x;
                        }
                        if let Some(x) = meet(sq_r, out_d, fp, o.dir()) {
                            cr = x;
                        }
                    }
                    joins.push((i, e, j, 2));
                }
            }
            // in the wall's own sides: -n and +n
            if e == 0 {
                corners[0] = [cr, cl]; // outward = d: left is +n
            } else {
                corners[1] = [cl, cr]; // outward = -d: left is -n
            }
        }
        out.insert(i, vec![corners[0][0], corners[1][0], corners[1][1], corners[0][1]]);
    }
    (out, joins)
}

/// The points of an `IfcArbitraryClosedProfileDef` (its outer polyline), metres, without the closing point.
fn profile_points(m: &Model, schema: &Schema, profile: EntityId, k: f64) -> Option<Vec<P2>> {
    let curve = attr_ref(m, schema, profile, "OuterCurve")?;
    let mut pts: Vec<P2> = attr_refs(m, schema, curve, "Points")
        .into_iter()
        .filter_map(|p| {
            let l: Vec<f64> = attr(m, schema, p, "Coordinates")?.as_list()?.iter().filter_map(|x| x.as_f64()).collect();
            Some([l.first().copied()? * k, l.get(1).copied()? * k])
        })
        .collect();
    if pts.len() > 1 && len2(sub2(pts[0], *pts.last()?)) < 1e-9 {
        pts.pop();
    }
    Some(pts)
}

/// Puts the outline (wall frame, metres) into the body of a wall; false when it already has it.
pub(super) fn set_outline(m: &mut Model, schema: &Schema, wall: EntityId, pts: &[P2], k: f64) -> bool {
    let Some(solid) = body_solid(m, schema, wall) else { return false };
    let Some(old) = attr_ref(m, schema, solid, "SweptArea") else { return false };
    if let Some(now) = profile_points(m, schema, old, k) {
        if now.len() == pts.len() && now.iter().zip(pts).all(|(a, b)| len2(sub2(*a, *b)) < 1e-4) {
            return false;
        }
    }
    let mut refs = Vec::new();
    for p in pts.iter().chain(std::iter::once(&pts[0])) {
        let c = push(m, "IFCCARTESIANPOINT", vec![IV::List(vec![IV::Real(super::ifc_edit::snap(p[0] / k)), IV::Real(super::ifc_edit::snap(p[1] / k))])]);
        refs.push(IV::Ref(c));
    }
    let curve = push(m, "IFCPOLYLINE", vec![IV::List(refs)]);
    let profile = push(m, "IFCARBITRARYCLOSEDPROFILEDEF", vec![IV::Enum("AREA".into()), IV::Null, IV::Ref(curve)]);
    m.set_attribute(solid, 0, IV::Ref(profile));
    collect_garbage(m, schema, vec![old]);
    true
}

/// Sets the length of the axis of a wall (its second point), metres.
fn set_axis_len(m: &mut Model, schema: &Schema, wall: EntityId, len: f64, k: f64) {
    let Some(rep) = representation(m, schema, wall, "Axis") else { return };
    let Some(poly) = attr_refs(m, schema, rep, "Items").into_iter().next() else { return };
    let pts = attr_refs(m, schema, poly, "Points");
    let Some(first) = pts.first().copied() else { return };
    let end = push(m, "IFCCARTESIANPOINT", vec![IV::List(vec![IV::Real(super::ifc_edit::snap(len / k)), IV::Real(0.0)])]);
    m.set_attribute(poly, 0, IV::List(vec![IV::Ref(first), IV::Ref(end)]));
    collect_garbage(m, schema, pts.into_iter().skip(1).collect());
}

/// Moves the ends of a wall of SikkatuCAD so that its middle line runs from `a` to `b` (world, metres).
pub(super) fn set_ends(m: &mut Model, schema: &'static Schema, w: &Wall, a: P2, b: P2, t: &mut Touched) -> Result<(), ApiErr> {
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let (d0, d1) = (w.dir(), unit2(sub2(b, a)));
    let ang = d1[1].atan2(d1[0]) - d0[1].atan2(d0[0]);
    let (s, c) = ang.sin_cos();
    // rotate about the old start, then carry it to the new one: p' = R (p - a0) + a
    let basis = [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]];
    let ra = [c * w.a[0] - s * w.a[1], s * w.a[0] + c * w.a[1]];
    let delta = Transform { basis, origin: [a[0] - ra[0], a[1] - ra[1], 0.0] };
    let mut tt = Touched::default();
    place_delta(m, schema, w.id, delta, &mut tt)?;
    set_axis_len(m, schema, w.id, len2(sub2(b, a)), k);
    if let Some(g) = guid(m, schema, w.id) {
        if !t.changed.contains(&g) && !t.created.contains(&g) {
            t.changed.push(g);
        }
    }
    Ok(())
}

/// The connections between walls, made again for the walls of SikkatuCAD in `ours`.
fn reconnect(m: &mut Model, schema: &'static Schema, all: &[Wall], joins: &[(usize, usize, usize, usize)]) -> Result<(), ApiErr> {
    let ours: HashSet<EntityId> = all.iter().filter(|w| w.ours).map(|w| w.id).collect();
    // the old ones go
    let mut old = Vec::new();
    for id in m.ids_of_type("IFCRELCONNECTSPATHELEMENTS") {
        let a = attr_ref(m, schema, *id, "RelatingElement");
        let b = attr_ref(m, schema, *id, "RelatedElement");
        if a.is_some_and(|x| ours.contains(&x)) || b.is_some_and(|x| ours.contains(&x)) {
            old.push(*id);
        }
    }
    for id in old {
        let mut gone = Vec::new();
        cascade_remove(m, schema, id, &mut gone)?;
    }
    let owner = if schema.name().to_ascii_uppercase().starts_with("IFC2X3") { super::ifc_author::first_of(m, "IFCOWNERHISTORY") } else { None };
    let end_name = |e: usize| if e == 0 { "ATSTART" } else if e == 1 { "ATEND" } else { "ATPATH" };
    let mut seen: HashSet<(EntityId, EntityId)> = HashSet::new();
    let mut ops = Vec::new();
    for (i, e, j, oe) in joins {
        let (a, b) = (all[*i].id, all[*j].id);
        let key = if a.0 < b.0 { (a, b) } else { (b, a) };
        if !seen.insert(key) {
            continue;
        }
        // at a tee the wall whose middle it is relates
        let (relating, re, related, de) = if *oe == 2 { (b, 2, a, *e) } else { (a, *e, b, *oe) };
        let mut attrs = named(&[
            ("RelatingElement", IV::Ref(relating)),
            ("RelatedElement", IV::Ref(related)),
            ("RelatingPriorities", IV::List(vec![])),
            ("RelatedPriorities", IV::List(vec![])),
            ("RelatedConnectionType", IV::Enum(end_name(de).into())),
            ("RelatingConnectionType", IV::Enum(end_name(re).into())),
        ]);
        if let Some(o) = owner {
            attrs.push(("OwnerHistory".into(), IV::Ref(o)));
        }
        ops.push(AuthorOp::Create { type_name: "IfcRelConnectsPathElements".into(), attributes: attrs });
    }
    if !ops.is_empty() {
        run_batch(m, schema, &ops, 0)?;
    }
    Ok(())
}

/// The joins of the walls of SikkatuCAD on the storeys of `touched` (or of the whole model), made again; the ends of
/// the walls in `snap` go onto a neighbour within [`JOIN_TOL`] first.
pub(super) fn rejoin(m: &mut Model, schema: &'static Schema, storeys: Option<HashSet<Option<EntityId>>>, snap: &HashSet<EntityId>, t: &mut Touched) -> Result<(), ApiErr> {
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let in_scope = |w: &Wall| storeys.as_ref().is_none_or(|s| s.contains(&w.storey));
    let mut all: Vec<Wall> = walls_in(m, schema, None, false, false).into_iter().filter(|w| in_scope(w)).collect();
    // 1. ends of new and moved walls go onto their neighbours
    for i in 0..all.len() {
        if !snap.contains(&all[i].id) {
            continue;
        }
        let w = all[i].clone();
        let mut ends = [w.a, w.b];
        for e in 0..2 {
            let p = ends[e];
            let mut best: Option<(f64, P2)> = None;
            for o in all.iter().filter(|o| o.id != w.id && o.storey == w.storey) {
                for q in [o.a, o.b] {
                    let d = len2(sub2(q, p));
                    if d < JOIN_TOL && best.is_none_or(|b| d < b.0 - 1e-9) {
                        best = Some((d, q));
                    }
                }
            }
            if best.is_none() {
                for o in all.iter().filter(|o| o.id != w.id && o.storey == w.storey) {
                    let (d, tt) = to_segment(p, o.a, o.b);
                    if d < JOIN_TOL && tt > 0.0 && tt < 1.0 && best.is_none_or(|b| d < b.0) {
                        best = Some((d, add2(o.a, mul2(sub2(o.b, o.a), tt))));
                    }
                }
            }
            if let Some((d, q)) = best {
                if d > 1e-7 {
                    ends[e] = q;
                }
            }
        }
        if len2(sub2(ends[0], w.a)) > 1e-7 || len2(sub2(ends[1], w.b)) > 1e-7 {
            if len2(sub2(ends[1], ends[0])) < 0.01 {
                continue; // it would vanish: leave it
            }
            set_ends(m, schema, &w, ends[0], ends[1], t)?;
            all[i].a = ends[0];
            all[i].b = ends[1];
        }
    }
    // 2. the bodies
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let (shapes, joins) = outlines(&all);
    for (i, pts) in shapes {
        let w = &all[i];
        let world = ifc::product_world_transform(m, &units, w.id).map_err(|e| err("model_broken", format!("placement of a wall: {e}")))?;
        let inv = invert(&world);
        let local: Vec<P2> = pts.iter().map(|p| {
            let l = apply_pt(&inv, [p[0], p[1], world.origin[2]]);
            [l[0], l[1]]
        }).collect();
        if set_outline(m, schema, w.id, &local, k) {
            if let Some(g) = guid(m, schema, w.id) {
                if !t.changed.contains(&g) && !t.created.contains(&g) {
                    t.changed.push(g);
                }
            }
        }
    }
    // 3. the connections
    reconnect(m, schema, &all, &joins)?;
    t.info.insert("joins".into(), json!(joins.len()));
    Ok(())
}

/// The walls of SikkatuCAD among the elements an edit made or changed.
fn touched_walls(m: &Model, schema: &Schema, t: &Touched) -> HashSet<EntityId> {
    t.created
        .iter()
        .chain(t.changed.iter())
        .filter_map(|g| super::ifc_edit::find_guid(m, g).ok())
        .filter(|id| is_a(m, schema, *id, "IfcWall") && is_ours(m, schema, *id))
        .collect()
}

/// After an edit: if walls of SikkatuCAD were made, moved or deleted, their joins are made again in the same step.
/// Cheap when the edit touched no such wall: nothing is meshed or read then.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, before: Option<&Before>, t: &mut Touched) -> Result<(), ApiErr> {
    let touched = touched_walls(m, schema, t);
    let deleted = before.is_some_and(|b| t.deleted.iter().any(|g| b.ours.contains(g)));
    if touched.is_empty() && !deleted {
        return Ok(());
    }
    let storeys: Option<HashSet<Option<EntityId>>> = if deleted { None } else { Some(touched.iter().map(|w| container_of(m, schema, *w)).collect()) };
    rejoin(m, schema, storeys, &touched, t)?;
    // the base quantities of the walls made or rebuilt in this step
    for w in touched_walls(m, schema, t) {
        super::ifc_standard::put_quantities(m, schema, w)?;
    }
    Ok(())
}

/// What a deleting edit needs to know afterwards: the GlobalIds of the walls (all, and those of SikkatuCAD) and the
/// storey of each.
pub(super) struct Before {
    pub ours: HashSet<String>,
    pub storey_of: HashMap<String, Option<EntityId>>,
}

/// Taken before an edit that can delete walls (`delete`, `retype`).
pub(super) fn before(m: &Model, schema: &Schema) -> Before {
    let mut ids = ids_of(m, schema, "IfcWall");
    if schema.entity("IfcVirtualElement").is_some() {
        ids.extend(m.ids_of_type("IFCVIRTUALELEMENT").iter().copied());
    }
    let mut b = Before { ours: HashSet::new(), storey_of: HashMap::new() };
    for w in ids {
        let Some(g) = guid(m, schema, w) else { continue };
        if is_ours(m, schema, w) {
            b.ours.insert(g.clone());
        }
        b.storey_of.insert(g, container_of(m, schema, w));
    }
    b
}

// ------------------------------------------------------------------------------------------- split

/// `split_wall {at}` on a wall of SikkatuCAD: `at` is metres along its line from its start, or a point [x, y] on it.
/// The two halves keep the height, thickness, layers and name; the openings of the second half go with it.
pub(super) fn split_wall(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    if !is_ours(m, schema, target) {
        return Err(err("not_supported_for_format", "split_wall cuts walls made in SikkatuCAD (they have SKT_Wall); a wall of another program is not rebuilt (take_over_walls makes it one)"));
    }
    if prop_real(m, schema, target, WALL_SET, "HeightEnd").is_some() {
        return Err(err("not_supported_for_format", "split_wall does not cut a wall with a sloping top yet"));
    }
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let all = walls_of(m, schema, None, false);
    let w = all.iter().find(|w| w.id == target).cloned().ok_or_else(|| bad("the wall has no axis"))?;
    let len = w.len();
    let along = match p.get("at") {
        Some(J::Array(_)) => {
            let q = xy(&p["at"], "\"at\"")?;
            to_segment(q, w.a, w.b).1 * len
        }
        _ => num(p, "at")?.ok_or_else(|| bad("split_wall needs \"at\": metres along the wall from its start, or a point [x, y]"))?,
    };
    if along < 0.05 || along > len - 0.05 {
        return Err(Refusal::bad("param_out_of_range", format!("\"at\" must be 0.05..{:.3} m from the start", len - 0.05)).param("at").into());
    }
    let cut = add2(w.a, mul2(w.dir(), along));
    // no opening may straddle the cut
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let world = ifc::product_world_transform(m, &units, target).map_err(|e| err("model_broken", format!("placement: {e}")))?;
    let inv = invert(&world);
    let cut_x = apply_pt(&inv, [cut[0], cut[1], world.origin[2]])[0];
    let mut second = Vec::new();
    for o in ifc::openings_of(m, schema, target).unwrap_or_default() {
        let Some(ob) = bodies(m, &[o], false).into_iter().next() else { continue };
        let xs: Vec<f64> = ob.corners().iter().map(|c| apply_pt(&inv, *c)[0]).collect();
        let (lo, hi) = (xs.iter().copied().fold(f64::INFINITY, f64::min), xs.iter().copied().fold(f64::NEG_INFINITY, f64::max));
        if lo < cut_x - 1e-4 && hi > cut_x + 1e-4 {
            return Err(Refusal::bad("opening_at_split", "an opening crosses the place of the cut: move the cut or the opening")
                .param("at")
                .details(json!({"opening": guid(m, schema, o)}))
                .into());
        }
        if lo >= cut_x - 1e-4 {
            second.push(o);
        }
    }
    // the second half: a new wall from the cut to the end, on the same drawn line
    let th = w.t;
    let h = prop_real(m, schema, target, WALL_SET, "Height").unwrap_or(0.0) * k;
    let justify = prop_text(m, schema, target, WALL_SET, "Justify").unwrap_or_else(|| "axis".into());
    let off = prop_real(m, schema, target, WALL_SET, "Offset").unwrap_or(0.0) * k;
    let n = left(w.dir());
    let (ra, rb) = (sub2(cut, mul2(n, off)), sub2(w.b, mul2(n, off)));
    let storey = container_of(m, schema, target).and_then(|s| guid(m, schema, s));
    let name = name_of(m, schema, target).unwrap_or_else(|| "Wall".into());
    let mut q = json!({"start": [ra[0], ra[1]], "end": [rb[0], rb[1]], "height": h, "thickness": th, "justify": justify, "z": w.z0, "name": name});
    if let Some(s) = storey {
        q["storey"] = json!(s);
    }
    let mut tt = Touched::default();
    add_wall(m, schema, &q, &mut tt)?;
    let new_g = tt.info.get("guid").and_then(|v| v.as_str()).map(str::to_string).or_else(|| tt.created.first().cloned()).unwrap_or_default();
    let new_id = super::ifc_edit::find_guid(m, &new_g)?;
    // the same materials
    for rel in relations_of(m, schema, target, "IfcRelAssociatesMaterial", "RelatedObjects").unwrap_or_default() {
        let slot = ifc::attribute_slot(schema, "IfcRelAssociatesMaterial", "RelatedObjects").map_err(|e| bad(e.to_string()))?.index;
        let mut list: Vec<IV> = attr_refs(m, schema, rel, "RelatedObjects").into_iter().map(IV::Ref).collect();
        list.push(IV::Ref(new_id));
        m.set_attribute(rel, slot, IV::List(list));
    }
    // the openings of the second half go to it
    let vslot = ifc::attribute_slot(schema, "IfcRelVoidsElement", "RelatingBuildingElement").map_err(|e| bad(e.to_string()))?.index;
    for o in &second {
        for rel in relations_of(m, schema, *o, "IfcRelVoidsElement", "RelatedOpeningElement").unwrap_or_default() {
            m.set_attribute(rel, vslot, IV::Ref(new_id));
        }
        if let Some(g) = guid(m, schema, *o) {
            t.changed.push(g);
        }
    }
    // the first half ends at the cut
    set_axis_len(m, schema, target, along, k);
    t.created.extend(tt.created);
    if let Some(g) = guid(m, schema, target) {
        t.changed.push(g);
    }
    t.info.insert("guid".into(), json!(new_g));
    t.info.insert("lengths".into(), json!([along, len - along]));
    t.info.insert("openings_moved".into(), json!(second.len()));
    Ok(())
}

// ------------------------------------------------------------------------------------------- set layers

/// `set_wall_layers {layers | type | thickness, justify?, lang?}` on a wall made by SikkatuCAD: new layers (or one
/// thickness without layers) for a wall already drawn. The drawn line stays; the body is made again with its joins in
/// the same step, and the openings for runs through it are made again for the new thickness.
pub(super) fn set_wall_layers(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    if !is_ours(m, schema, target) || !is_a(m, schema, target, "IfcWall") {
        return Err(err("not_supported_for_format", "set_wall_layers changes walls made in SikkatuCAD (they have SKT_Wall); a wall of another program is not rebuilt (take_over_walls makes it one)"));
    }
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let layers = layers_of(p)?;
    let th = match &layers {
        Some((_, l)) => l.iter().map(|x| x.thickness).sum(),
        None => match num(p, "thickness")? {
            Some(x) if x.is_finite() && x > 0.0 => x,
            Some(_) => return Err(Refusal::bad("param_out_of_range", "\"thickness\" must be above 0 (metres)").param("thickness").into()),
            None => return Err(bad("set_wall_layers needs \"layers\", \"type\" or \"thickness\"")),
        },
    };
    let justify = match p.get("justify").and_then(|x| x.as_str()) {
        Some(j) => j.to_string(),
        None => prop_text(m, schema, target, WALL_SET, "Justify").unwrap_or_else(|| "axis".into()),
    };
    let off = offset_of(&justify, th)?;
    let before = prop_real(m, schema, target, WALL_SET, "Thickness").unwrap_or(0.0) * k;
    // the old layers go (a set shared with another wall stays with it)
    let slot = ifc::attribute_slot(schema, "IfcRelAssociatesMaterial", "RelatedObjects").map_err(|e| bad(e.to_string()))?.index;
    for rel in relations_of(m, schema, target, "IfcRelAssociatesMaterial", "RelatedObjects").unwrap_or_default() {
        let others: Vec<IV> = attr_refs(m, schema, rel, "RelatedObjects").into_iter().filter(|o| *o != target).map(IV::Ref).collect();
        if others.is_empty() {
            let mut gone = Vec::new();
            cascade_remove(m, schema, rel, &mut gone)?;
        } else {
            m.set_attribute(rel, slot, IV::List(others));
        }
    }
    if let Some((set_name, list)) = &layers {
        let owner = if schema.name().to_ascii_uppercase().starts_with("IFC2X3") { super::ifc_author::first_of(m, "IFCOWNERHISTORY") } else { None };
        let mut ops = Vec::new();
        layer_ops(m, schema, &mut ops, k, owner, IV::Ref(target), set_name, list, off - th / 2.0);
        super::ifc_mep::batch(m, schema, &ops)?;
    }
    write_props(
        m,
        schema,
        vec![
            (target, WALL_SET.to_string(), "Thickness".to_string(), json!(th / k), Some("IFCPOSITIVELENGTHMEASURE")),
            (target, WALL_SET.to_string(), "Justify".to_string(), json!(justify), Some("IFCLABEL")),
            (target, WALL_SET.to_string(), "Offset".to_string(), json!(off / k), Some("IFCLENGTHMEASURE")),
        ],
        t,
    )?;
    let g = guid(m, schema, target);
    if let Some(g) = &g {
        if !t.changed.contains(g) {
            t.changed.push(g.clone());
        }
    }
    t.info.insert("thickness".into(), json!(th));
    t.info.insert("layers".into(), json!(layers.as_ref().map_or(0, |(_, l)| l.len())));
    if (th - before).abs() > 1e-9 {
        // the openings for runs through it are made again (`ifc_penetration::follow`)
        t.info.insert("resized".into(), json!([g]));
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------- boundaries

/// `add_boundary {start, end, storey?}`: a line between rooms where there is no wall (an open kitchen), an
/// `IfcVirtualElement` with an axis; rooms (14.4) treat it as a wall of no thickness.
pub(super) fn add_boundary(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    if schema.entity("IfcVirtualElement").is_none() {
        return Err(err("not_supported_for_format", "this schema has no IfcVirtualElement"));
    }
    let a = xy(p.get("start").unwrap_or(&J::Null), "\"start\"")?;
    let b = xy(p.get("end").unwrap_or(&J::Null), "\"end\"")?;
    let len = len2(sub2(b, a));
    if len < 1e-3 {
        return Err(bad("a boundary needs a start and an end that differ"));
    }
    let s = site(m, schema, p, "storey", false)?;
    let mut ops = Vec::new();
    let pl = placement(&mut ops, &s, [a[0], a[1], s.container_z], [b[0] - a[0], b[1] - a[1], 0.0], [0.0, 0.0, 1.0], s.placement)?;
    let prod = product_op(&mut ops, &s, "IfcVirtualElement", &label(p, "Room boundary"), pl);
    let p0 = super::ifc_author::point2(&mut ops, 0.0, 0.0);
    let p1 = super::ifc_author::point2(&mut ops, s.len(len), 0.0);
    ops.push(AuthorOp::Create { type_name: "IfcPolyline".into(), attributes: named(&[("Points", IV::List(vec![r(p0), r(p1)]))]) });
    let axis = ops.len() - 1;
    ops.push(AuthorOp::ShapeRepresentation { context: s.context, items: vec![ifc::authoring_handle(axis)], identifier: Some("Axis".into()), representation_type: Some("Curve2D".into()) });
    let rep = ops.len() - 1;
    ops.push(AuthorOp::AssignRepresentation { representation: ifc::authoring_handle(rep), to: ifc::authoring_handle(prod) });
    let made = run_batch(m, schema, &ops, prod)?;
    let id = made.product;
    report(m, schema, &made, t, "IfcVirtualElement");
    write_props(
        m,
        schema,
        vec![
            (id, WALL_SET.to_string(), "Thickness".to_string(), json!(0.0), Some("IFCLENGTHMEASURE")),
            (id, WALL_SET.to_string(), "Height".to_string(), json!(0.0), Some("IFCLENGTHMEASURE")),
            (id, WALL_SET.to_string(), "Justify".to_string(), json!("axis"), Some("IFCLABEL")),
        ],
        t,
    )?;
    t.info.insert("length".into(), json!(len));
    Ok(())
}

// ------------------------------------------------------------------------------------------- layers

/// The layers of a wall from its `IfcMaterialLayerSetUsage` (or set), from the first.
pub(super) fn layers(m: &Model, schema: &Schema, wall: EntityId) -> Option<Vec<Layer>> {
    let k = ifc::geometry::units::resolve(m).ok()?.length_to_metres;
    for rel in relations_of(m, schema, wall, "IfcRelAssociatesMaterial", "RelatedObjects").unwrap_or_default() {
        let Some(mat) = attr_ref(m, schema, rel, "RelatingMaterial") else { continue };
        let set = if is_a(m, schema, mat, "IfcMaterialLayerSetUsage") { attr_ref(m, schema, mat, "ForLayerSet") } else if is_a(m, schema, mat, "IfcMaterialLayerSet") { Some(mat) } else { None };
        let Some(set) = set else { continue };
        let out: Vec<Layer> = attr_refs(m, schema, set, "MaterialLayers")
            .into_iter()
            .map(|l| {
                let material = attr_ref(m, schema, l, "Material").and_then(|x| attr(m, schema, x, "Name")).and_then(|v| v.as_text().map(str::to_string)).unwrap_or_default();
                let thickness = attr(m, schema, l, "LayerThickness").and_then(|v| v.unwrap_typed().as_f64()).unwrap_or(0.0) * k;
                let ventilated = attr(m, schema, l, "IsVentilated").and_then(|v| v.unwrap_typed().as_bool()).unwrap_or(false);
                Layer { material, thickness, ventilated }
            })
            .collect();
        if !out.is_empty() {
            return Some(out);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(id: u64, a: P2, b: P2, t: f64) -> Wall {
        Wall { id: EntityId(id as _), a, b, t, z0: 0.0, z1: 3.0, ours: true, virt: false, storey: None }
    }

    #[test]
    fn four_walls_in_a_ring_meet_in_mitred_corners() {
        let all = vec![w(1, [0.0, 0.0], [5.0, 0.0], 0.2), w(2, [5.0, 0.0], [5.0, 4.0], 0.2), w(3, [5.0, 4.0], [0.0, 4.0], 0.2), w(4, [0.0, 4.0], [0.0, 0.0], 0.2)];
        let (shapes, joins) = outlines(&all);
        assert_eq!(joins.len(), 8, "each corner seen from both walls");
        // the first wall: outer corners at (-0.1, -0.1) and (5.1, -0.1), inner at (0.1, 0.1) and (4.9, 0.1)
        let s = &shapes[&0];
        let near = |p: P2, q: P2| len2(sub2(p, q)) < 1e-9;
        assert!(near(s[0], [-0.1, -0.1]) && near(s[1], [5.1, -0.1]) && near(s[2], [4.9, 0.1]) && near(s[3], [0.1, 0.1]), "{s:?}");
    }

    #[test]
    fn a_wall_into_the_middle_of_another_stops_at_its_face() {
        let all = vec![w(1, [0.0, 0.0], [6.0, 0.0], 0.2), w(2, [3.0, 0.0], [3.0, 4.0], 0.1)];
        let (shapes, joins) = outlines(&all);
        assert_eq!(joins, vec![(1, 0, 0, 2)]);
        let s = &shapes[&1];
        assert!((s[0][1] - 0.1).abs() < 1e-9 && (s[3][1] - 0.1).abs() < 1e-9, "{s:?}");
        // the main wall stays a box
        assert!((shapes[&0][0][0] - 0.0).abs() < 1e-9);
    }

    #[test]
    fn walls_nearly_in_line_meet_end_to_end() {
        let all = vec![w(1, [0.0, 0.0], [4.0, 0.0], 0.2), w(2, [4.0, 0.0], [8.0, 0.0001], 0.2)];
        let (shapes, _) = outlines(&all);
        let s = &shapes[&0];
        assert!((s[1][0] - 4.0).abs() < 1e-3 && (s[2][0] - 4.0).abs() < 1e-3, "a butt joint: {s:?}");
    }
}

// ------------------------------------------------------------------------------------------- joined walls follow

/// C14.3: the walls whose end stands on a wall, taken before the wall moves: each with the end (0 start, 1 end) and
/// the world origins of its openings and what fills them (they stay where they are in the world).
pub(super) struct Joined {
    items: Vec<(Wall, usize, Vec<(EntityId, V3)>)>,
}

fn origin_of(m: &Model, id: EntityId) -> Option<V3> {
    let units = ifc::geometry::units::resolve(m).ok()?;
    ifc::product_world_transform(m, &units, id).ok().map(|w| w.origin)
}

pub(super) fn joined_before(m: &Model, schema: &Schema, wall: EntityId) -> Option<Joined> {
    if !is_a(m, schema, wall, "IfcWall") || !is_ours(m, schema, wall) {
        return None;
    }
    let storey = container_of(m, schema, wall);
    let all = walls_in(m, schema, storey, false, false);
    let w = all.iter().find(|x| x.id == wall)?.clone();
    let mut items = Vec::new();
    for o in all.iter().filter(|o| o.id != wall) {
        for (e, p) in [(0usize, o.a), (1usize, o.b)] {
            let (d, tt) = to_segment(p, w.a, w.b);
            if d < JOIN_TOL && (-0.01..=1.01).contains(&tt) {
                let mut group = Vec::new();
                for op in ifc::openings_of(m, schema, o.id).unwrap_or_default() {
                    if let Some(g) = origin_of(m, op) {
                        group.push((op, g));
                    }
                    for f in ifc::fillings_of(m, schema, op).unwrap_or_default() {
                        if let Some(g) = origin_of(m, f) {
                            group.push((f, g));
                        }
                    }
                }
                items.push((o.clone(), e, group));
                break;
            }
        }
    }
    (!items.is_empty()).then_some(Joined { items })
}

/// After the wall moved: each joined wall's end goes to where its line meets the moved wall's line (it gets longer or
/// shorter along itself and keeps its direction); its openings stay in the world. An opening that no longer fits in
/// its wall refuses the move (`opening_out_of_wall`).
pub(super) fn drag_joined(m: &mut Model, schema: &'static Schema, wall: EntityId, j: Joined, t: &mut Touched) -> Result<(), ApiErr> {
    let storey = container_of(m, schema, wall);
    let Some(w) = walls_in(m, schema, storey, false, false).into_iter().find(|x| x.id == wall) else { return Ok(()) };
    let mut followed = Vec::new();
    for (o, e, group) in j.items {
        let (fixed, moving) = if e == 0 { (o.b, o.a) } else { (o.a, o.b) };
        let dir = unit2(sub2(moving, fixed));
        let Some(p) = meet(fixed, dir, w.a, w.dir()) else { continue };
        let along = dot2(sub2(p, fixed), dir);
        if along < 0.05 {
            return Err(Refusal::bad("wall_too_short", "a joined wall would be shorter than 5 cm or turn round: the move is too far")
                .details(json!({"wall": guid(m, schema, o.id)}))
                .into());
        }
        if len2(sub2(p, moving)) < 1e-7 {
            continue;
        }
        let (a, b) = if e == 0 { (p, o.b) } else { (o.a, p) };
        set_ends(m, schema, &o, a, b, t)?;
        // the openings and their fillings stay in the world
        for (id, was) in &group {
            if let Some(now) = origin_of(m, *id) {
                let d = [was[0] - now[0], was[1] - now[1], was[2] - now[2]];
                if d.iter().any(|x| x.abs() > 1e-9) {
                    let mut tt = Touched::default();
                    place_delta(m, schema, *id, Transform { basis: Transform::identity().basis, origin: d }, &mut tt)?;
                }
            }
        }
        // each opening still inside its wall
        let new_len = len2(sub2(b, a));
        if let Some(hb) = bodies(m, &[o.id], false).into_iter().next() {
            let start = axis_of(m, schema, o.id).map(|(a, _)| a[0]).unwrap_or(hb.local_lo[0]);
            for (op, _) in group.iter().filter(|(x, _)| is_a(m, schema, *x, "IfcOpeningElement")) {
                let Some(ob) = bodies(m, &[*op], false).into_iter().next() else { continue };
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                for c in ob.corners() {
                    let l = hb.local(c)[0] - start;
                    lo = lo.min(l);
                    hi = hi.max(l);
                }
                if lo < -1e-3 || hi > new_len + 1e-3 {
                    return Err(Refusal::bad(
                        "opening_out_of_wall",
                        format!("an opening of a joined wall would stand out of it: it runs {:.3}..{:.3} m along a wall of {:.3} m", lo, hi, new_len),
                    )
                    .details(json!({"opening": guid(m, schema, *op), "wall": guid(m, schema, o.id), "from": lo, "to": hi, "length": new_len}))
                    .into());
                }
            }
        }
        if let Some(g) = guid(m, schema, o.id) {
            followed.push(g);
        }
    }
    if !followed.is_empty() {
        t.info.insert("joined_followed".into(), json!(followed));
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------- bands in a section

/// The colour of a material on a cut: by its kind in the palette (structure, insulation, finish, membrane, air).
fn material_rgb(name: &str) -> [u8; 3] {
    let n = name.to_ascii_lowercase();
    let kind = super::ifc_palette::material_kind(name);
    match kind.as_deref() {
        Some("insulation") => [0xF2, 0xD3, 0x5B],
        Some("membrane") => [0x4A, 0x7B, 0xC4],
        Some("air") => [0xF4, 0xF6, 0xF8],
        Some("finish") => [0xD9, 0xCF, 0xBF],
        _ if n.contains("brick") || n.contains("кирпич") => [0xB5, 0x5A, 0x3C],
        _ if n.contains("timber") || n.contains("wood") || n.contains("дерев") => [0xB0, 0x82, 0x4E],
        _ if n.contains("steel") || n.contains("стал") => [0x7E, 0x88, 0x94],
        _ => [0x9A, 0x9C, 0xA0],
    }
}

/// C14.2: the bands of the layers of a wall of SikkatuCAD on a cut, in the world: square to the wall's local y (its
/// thickness, layers from the right face), when the layers add up to the thickness of the body (1 mm).
pub(crate) fn bands_of(m: &Model, schema: &Schema, wall: EntityId, basis: [V3; 3], origin: V3, positions: &[f32]) -> Option<crate::render_scene::Bands> {
    let list = layers(m, schema, wall)?;
    if list.len() < 2 {
        return None;
    }
    let ys = positions.chunks_exact(3).map(|c| c[1] as f64);
    let (lo, hi) = ys.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), y| (a.min(y), b.max(y)));
    let total: f64 = list.iter().map(|l| l.thickness).sum();
    if !lo.is_finite() || ((hi - lo) - total).abs() > 0.001 {
        return None;
    }
    let ny = basis[1];
    let len = (ny[0] * ny[0] + ny[1] * ny[1] + ny[2] * ny[2]).sqrt();
    if len < 1e-9 {
        return None;
    }
    let normal = [ny[0] / len, ny[1] / len, ny[2] / len];
    let base = origin[0] * normal[0] + origin[1] * normal[1] + origin[2] * normal[2] + lo * len;
    let mut edges = vec![base];
    let mut acc = base;
    for l in &list {
        acc += l.thickness * len;
        edges.push(acc);
    }
    // the outermost edges a little out, so that the faces themselves fall into a band
    edges[0] -= 1e-4;
    let last = edges.len() - 1;
    edges[last] += 1e-4;
    Some(crate::render_scene::Bands { normal, edges, rgb: list.iter().map(|l| if l.ventilated { [0xF4, 0xF6, 0xF8] } else { material_rgb(&l.material) }).collect() })
}
