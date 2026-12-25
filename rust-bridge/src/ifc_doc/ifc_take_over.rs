// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C27: "take the wall over". Joins, wall layers, cutting a wall and walls that follow a moved one work on walls
//! of SikkatuCAD (`SKT_Wall`). `take_over_walls {targets?}` makes a wall of another program (Sikkatu among them) one
//! of them, in place:
//!
//!  - the wall must have a straight `Axis` and a body of one thickness with a level bottom and a straight top (level,
//!    or sloping from one end to the other: a top under the slope of a roof);
//!  - the thickness and the layers come from its `IfcMaterialLayerSetUsage` (the sum of the layers must be the
//!    thickness of the body), otherwise the body gives one thickness; the side of the line from the body
//!    (`OffsetFromReferenceLine` in a file that agrees with itself); the heights from the body;
//!  - the `GlobalId`, the name, the property sets (`SKT_Element` of Sikkatu among them), the openings and what fills
//!    them stay; the placement, the axis and the body are written as SikkatuCAD writes a wall (a sloping top is the
//!    level body clipped by the plane of the top, `HeightEnd` in `SKT_Wall`);
//!  - ends that stop on the face of a neighbour, or at the corner of the faces, go onto the middle line of the
//!    neighbour, and the joins are made again in the same step (`ifc_walls::follow`).
//!
//! The reply names the walls taken and those left, each with why.
use std::collections::HashSet;

use ifc::geometry::Transform;
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{apply_pt, bad, collect_garbage, compose, find_guid, guid, invert, is_a, lin, push, read_axis3, relations_of, snap, Touched, IV, V3};
use super::ifc_mep::{attr, attr_ref, attr_refs, name_of, write_props};
use super::ifc_penetration::{bodies, ids_of};
use super::ifc_walls::{is_ours, layer_ops, layers, representation, set_ends, to_segment, walls_in, Layer, Wall, JOIN_TOL, WALL_SET};
use super::*;

type P2 = [f64; 2];

/// Two faces, heights and ends are the same within this (metres).
const TOL: f64 = 0.005;
/// A wall lower than this, or thinner, is not a wall to take.
const MIN_SIZE: f64 = 0.01;

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn len(a: P2) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: P2) -> P2 {
    let l = len(a).max(1e-12);
    [a[0] / l, a[1] / l]
}
fn left(d: P2) -> P2 {
    [-d[1], d[0]]
}

/// What a wall becomes: its line, size and layers (world, metres).
#[derive(Debug)]
struct Plan {
    id: EntityId,
    /// The start of the drawn line and its direction (plan).
    a: P2,
    d: P2,
    len: f64,
    /// The bottom of the body.
    z0: f64,
    th: f64,
    /// From the line to the middle of the body, to its left.
    mid: f64,
    justify: &'static str,
    /// The height at the start and at the end of the line.
    h0: f64,
    h1: f64,
    layers: Option<(String, Vec<Layer>)>,
}

/// The two ends of a straight axis in the frame of the wall (metres); why not otherwise.
fn axis_ends(m: &Model, schema: &Schema, wall: EntityId, k: f64) -> Result<(V3, V3), String> {
    let rep = representation(m, schema, wall, "Axis").ok_or("it has no axis (an Axis representation)")?;
    let item = attr_refs(m, schema, rep, "Items").into_iter().next().ok_or("its axis is empty")?;
    let ty = m.get(item).map(|e| e.type_name.to_ascii_uppercase()).unwrap_or_default();
    let point = |p: EntityId| -> Option<V3> {
        let l: Vec<f64> = attr(m, schema, p, "Coordinates")?.as_list()?.iter().filter_map(|x| x.as_f64()).collect();
        Some([l.first().copied()? * k, l.get(1).copied().unwrap_or(0.0) * k, l.get(2).copied().unwrap_or(0.0) * k])
    };
    let pts: Vec<V3> = match ty.as_str() {
        "IFCPOLYLINE" => attr_refs(m, schema, item, "Points").into_iter().filter_map(point).collect(),
        "IFCTRIMMEDCURVE" => {
            let basis = attr_ref(m, schema, item, "BasisCurve").ok_or("its axis has no basis curve")?;
            if !m.get(basis).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCLINE")) {
                return Err("its axis is not a straight line".into());
            }
            let on_line = |t: f64| -> Option<V3> {
                let p = point(attr_ref(m, schema, basis, "Pnt")?)?;
                let v = attr_ref(m, schema, basis, "Dir")?;
                let mag = attr(m, schema, v, "Magnitude")?.unwrap_typed().as_f64()? * k;
                let o = attr_ref(m, schema, v, "Orientation")?;
                let d: Vec<f64> = attr(m, schema, o, "DirectionRatios")?.as_list()?.iter().filter_map(|x| x.as_f64()).collect();
                let n = d.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
                let dd = [d.first().copied()? / n, d.get(1).copied().unwrap_or(0.0) / n, d.get(2).copied().unwrap_or(0.0) / n];
                Some([p[0] + dd[0] * mag * t, p[1] + dd[1] * mag * t, p[2] + dd[2] * mag * t])
            };
            let trim = |name: &str| -> Option<V3> {
                let v = attr(m, schema, item, name)?;
                let list = v.as_list()?;
                // a point when the file gives one, else the parameter on the line
                list.iter().find_map(|x| x.as_ref_id().and_then(point)).or_else(|| list.iter().find_map(|x| x.unwrap_typed().as_f64()).and_then(on_line))
            };
            match (trim("Trim1"), trim("Trim2")) {
                (Some(p), Some(q)) => vec![p, q],
                _ => return Err("its axis is a trimmed line without readable ends".into()),
            }
        }
        _ => return Err(format!("its axis is not a straight line ({})", ty.to_ascii_lowercase())),
    };
    let (Some(first), Some(last)) = (pts.first().copied(), pts.last().copied()) else { return Err("its axis has no points".into()) };
    let d = [last[0] - first[0], last[1] - first[1]];
    let l = len(d);
    if l < MIN_SIZE {
        return Err("its axis has no length".into());
    }
    let u = unit(d);
    if pts.iter().any(|p| cross(u, [p[0] - first[0], p[1] - first[1]]).abs() > TOL) {
        return Err("its axis is not a straight line (a polyline that turns)".into());
    }
    Ok((first, last))
}

/// The upper (sign 1) or lower (sign -1) hull of points sorted by s: Andrew's chain.
fn hull(pts: &[(f64, f64)], sign: f64) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::new();
    for &p in pts {
        while out.len() >= 2 {
            let (a, b) = (out[out.len() - 2], out[out.len() - 1]);
            let c = (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0);
            if c * sign >= 0.0 {
                out.pop();
            } else {
                break;
            }
        }
        out.push(p);
    }
    out
}

/// The points of the runs of a hull that go along the wall, not of its upright ends.
fn runs(h: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut pts = Vec::new();
    for w in h.windows(2) {
        if (w[1].0 - w[0].0).abs() > 1e-3 {
            pts.push(w[0]);
            pts.push(w[1]);
        }
    }
    pts
}

/// The layers of the wall in the order of SikkatuCAD (from the right face to the left) and the name of their set;
/// `sense` is 1 when the first layer of the file lies at the right face.
fn layers_in_order(m: &Model, schema: &Schema, wall: EntityId, sense: f64) -> Option<(String, Vec<Layer>)> {
    let mut list = layers(m, schema, wall)?;
    if sense < 0.0 {
        list.reverse();
    }
    let mut name = String::from("Wall layers");
    for rel in relations_of(m, schema, wall, "IfcRelAssociatesMaterial", "RelatedObjects").unwrap_or_default() {
        let Some(mat) = attr_ref(m, schema, rel, "RelatingMaterial") else { continue };
        let set = if is_a(m, schema, mat, "IfcMaterialLayerSetUsage") { attr_ref(m, schema, mat, "ForLayerSet") } else { Some(mat) };
        if let Some(n) = set.and_then(|s| attr(m, schema, s, "LayerSetName")).and_then(|v| v.as_text().map(str::to_string)).filter(|s| !s.is_empty()) {
            name = n;
        }
    }
    Some((name, list))
}

/// The direction of the layers of a wall in the file: 1 when they run to the left of the line (POSITIVE along the
/// local y of a wall whose y is the left of its line), -1 when to the right, `None` without a usage.
fn layer_sense(m: &Model, schema: &Schema, wall: EntityId, world: &Transform, d: P2) -> Option<f64> {
    for rel in relations_of(m, schema, wall, "IfcRelAssociatesMaterial", "RelatedObjects").unwrap_or_default() {
        let Some(mat) = attr_ref(m, schema, rel, "RelatingMaterial") else { continue };
        if !is_a(m, schema, mat, "IfcMaterialLayerSetUsage") {
            continue;
        }
        let positive = !matches!(attr(m, schema, mat, "DirectionSense"), Some(IV::Enum(e)) if e.eq_ignore_ascii_case("NEGATIVE"));
        let y = lin(world, [0.0, 1.0, 0.0]);
        let side = if dot([y[0], y[1]], left(d)) >= 0.0 { 1.0 } else { -1.0 };
        return Some(if positive { side } else { -side });
    }
    None
}

/// What the wall becomes, or why it stays as it is.
fn plan(m: &Model, schema: &Schema, units: &ifc::geometry::units::UnitScale, id: EntityId) -> Result<Plan, String> {
    let k = units.length_to_metres;
    let (p, q) = axis_ends(m, schema, id, k)?;
    let world = ifc::product_world_transform(m, units, id).map_err(|e| format!("its placement cannot be read ({e})"))?;
    let (pw, qw) = (apply_pt(&world, p), apply_pt(&world, q));
    let (a, b) = ([pw[0], pw[1]], [qw[0], qw[1]]);
    let l = len(sub(b, a));
    if l < MIN_SIZE {
        return Err("its axis is vertical or has no length in plan".into());
    }
    let d = unit(sub(b, a));
    let n = left(d);
    let body = bodies(m, &[id], true).into_iter().next().ok_or("it has no body to read")?;
    let verts: Vec<V3> = body.tris.iter().flat_map(|t| t.iter().copied()).collect();
    if verts.is_empty() {
        return Err("it has no body to read".into());
    }
    // across the line: two faces
    let across: Vec<f64> = verts.iter().map(|v| dot(sub([v[0], v[1]], a), n)).collect();
    let (lo, hi) = across.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
    let th = hi - lo;
    if th < MIN_SIZE {
        return Err("its body has no thickness".into());
    }
    if let Some(x) = across.iter().find(|x| (**x - lo).abs() > TOL && (**x - hi).abs() > TOL) {
        return Err(format!("its body is not of one thickness along the wall (a face {:.0} mm from the side)", (x - lo).min(hi - x) * 1000.0));
    }
    let mut mid = (lo + hi) / 2.0;
    // the layers: their sum is the thickness
    let sense = layer_sense(m, schema, id, &world, d).unwrap_or(1.0);
    let layers = layers_in_order(m, schema, id, sense);
    if let Some((_, list)) = &layers {
        let sum: f64 = list.iter().map(|x| x.thickness).sum();
        if (sum - th).abs() > TOL {
            return Err(format!("its layers are {:.0} mm, its body {:.0} mm thick", sum * 1000.0, th * 1000.0));
        }
    }
    // along the line: a level bottom and a straight top
    let mut sz: Vec<(f64, f64)> = verts.iter().map(|v| (dot(sub([v[0], v[1]], a), d), v[2])).collect();
    sz.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
    sz.dedup_by(|x, y| (x.0 - y.0).abs() < 1e-7 && (x.1 - y.1).abs() < 1e-7);
    let z0 = sz.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    if runs(&hull(&sz, -1.0)).iter().any(|p| (p.1 - z0).abs() > TOL) {
        return Err("the bottom of its body is not level".into());
    }
    let top = runs(&hull(&sz, 1.0));
    let (Some(f), Some(g)) = (top.first().copied(), top.last().copied()) else { return Err("its body has no top".into()) };
    let slope = (g.1 - f.1) / (g.0 - f.0).max(1e-9);
    let z_at = |s: f64| f.1 + slope * (s - f.0);
    if let Some(p) = top.iter().find(|p| (p.1 - z_at(p.0)).abs() > TOL) {
        return Err(format!("the top of its body is not one straight line (a gable or a step, {:.0} mm off)", (p.1 - z_at(p.0)).abs() * 1000.0));
    }
    let mut h0 = z_at(0.0) - z0;
    let h1 = z_at(l) - z0;
    if h0.min(h1) < MIN_SIZE * 10.0 {
        return Err("its top comes down to its bottom".into());
    }
    if (h1 - h0).abs() <= TOL {
        h0 = h0.max(h1);
    }
    let h1 = if (h1 - h0).abs() <= TOL { h0 } else { h1 };
    // the side of the line
    let (justify, a) = if mid.abs() < 1e-3 {
        ("axis", a)
    } else if (mid + th / 2.0).abs() < 1e-3 {
        ("left", a)
    } else if (mid - th / 2.0).abs() < 1e-3 {
        ("right", a)
    } else {
        // a line elsewhere: the middle of the body becomes the line
        let a2 = add(a, mul(n, mid));
        mid = 0.0;
        ("axis", a2)
    };
    let mid = if justify == "axis" { 0.0 } else { mid };
    Ok(Plan { id, a, d, len: l, z0, th, mid, justify, h0, h1, layers })
}

/// A new `IfcAxis2Placement3D` of a frame (metres in, units of the model out).
fn axis3(m: &mut Model, t: &Transform, k: f64) -> EntityId {
    let loc = push(m, "IFCCARTESIANPOINT", vec![IV::List(t.origin.iter().map(|x| IV::Real(snap(*x / k))).collect())]);
    let dir = |m: &mut Model, v: V3| push(m, "IFCDIRECTION", vec![IV::List(v.iter().map(|x| IV::Real(snap(*x))).collect())]);
    let near = |a: V3, b: V3| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12);
    // both directions or neither: the schema takes no frame with one of them
    let plain = near(t.basis[2], [0.0, 0.0, 1.0]) && near(t.basis[0], [1.0, 0.0, 0.0]);
    let (z, x) = if plain { (IV::Null, IV::Null) } else { (IV::Ref(dir(m, t.basis[2])), IV::Ref(dir(m, t.basis[0]))) };
    push(m, "IFCAXIS2PLACEMENT3D", vec![IV::Ref(loc), z, x])
}

fn point(m: &mut Model, xy: &[f64]) -> EntityId {
    push(m, "IFCCARTESIANPOINT", vec![IV::List(xy.iter().map(|x| IV::Real(snap(*x))).collect())])
}

/// The wall in place: its frame on the start of the line, the axis, the body (clipped under a sloping top), the
/// layers and `SKT_Wall`.
fn take(m: &mut Model, schema: &'static Schema, units: &ifc::geometry::units::UnitScale, p: &Plan, t: &mut Touched) -> Result<(), ApiErr> {
    let k = units.length_to_metres;
    let world = ifc::product_world_transform(m, units, p.id).map_err(|e| err("model_broken", format!("placement of a wall: {e}")))?;
    let frame = Transform { basis: [[p.d[0], p.d[1], 0.0], [-p.d[1], p.d[0], 0.0], [0.0, 0.0, 1.0]], origin: [p.a[0], p.a[1], p.z0] };
    // 1. the frame: the wall moves onto it, what is placed in it (its openings) stays where it is in the world
    let ty = m.get(p.id).map(|e| e.type_name.to_string()).unwrap_or_default();
    let slot = ifc::attribute_slot(schema, &ty, "ObjectPlacement").map_err(|e| bad(e.to_string()))?.index;
    let pl_of = |m: &Model| m.get(p.id).and_then(|e| e.attributes.get(slot)).and_then(|v| v.as_ref_id());
    let before = pl_of(m);
    let children: Vec<(EntityId, Transform)> = match before {
        Some(pl) => m
            .reverse_index()
            .referrers(pl)
            .iter()
            .map(|r| r.from)
            .filter(|c| m.get(*c).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCLOCALPLACEMENT") && e.attributes.first().and_then(|v| v.as_ref_id()) == Some(pl)))
            .collect::<HashSet<_>>()
            .into_iter()
            .filter_map(|c| {
                let rel = m.get(c)?.attributes.get(1)?.as_ref_id()?;
                Some((c, read_axis3(m, rel, k).ok()?))
            })
            .collect(),
        None => Vec::new(),
    };
    let delta = compose(&frame, &invert(&world));
    let moved = (0..3).any(|i| (0..3).any(|j| (delta.basis[i][j] - if i == j { 1.0 } else { 0.0 }).abs() > 1e-9)) || delta.origin.iter().any(|x| x.abs() > 1e-9);
    if moved {
        let mut tt = Touched::default();
        super::ifc_edit::place_delta(m, schema, p.id, delta, &mut tt)?;
        if pl_of(m) == before {
            // the children moved with the wall: back to where they were (C' = F^-1 W C)
            let back = compose(&invert(&frame), &world);
            for (c, local) in children {
                let ax = axis3(m, &compose(&back, &local), k);
                let old = m.get(c).and_then(|e| e.attributes.get(1)).and_then(|v| v.as_ref_id());
                m.set_attribute(c, 1, IV::Ref(ax));
                if let Some(o) = old {
                    collect_garbage(m, schema, vec![o]);
                }
            }
        }
    }
    // 2. the axis and the body
    let axis_ctx = representation(m, schema, p.id, "Axis").and_then(|r| attr_ref(m, schema, r, "ContextOfItems"));
    let body_ctx = representation(m, schema, p.id, "Body").and_then(|r| attr_ref(m, schema, r, "ContextOfItems")).or_else(|| super::ifc_author::body_context(m));
    let (Some(axis_ctx), Some(body_ctx)) = (axis_ctx.or(body_ctx), body_ctx) else {
        return Err(err("model_broken", "the model has no representation context for a wall"));
    };
    let p0 = point(m, &[0.0, 0.0]);
    let p1 = point(m, &[p.len / k, 0.0]);
    let axis_line = push(m, "IFCPOLYLINE", vec![IV::List(vec![IV::Ref(p0), IV::Ref(p1)])]);
    let axis_rep = push(m, "IFCSHAPEREPRESENTATION", vec![IV::Ref(axis_ctx), IV::Text("Axis".into()), IV::Text("Curve2D".into()), IV::List(vec![IV::Ref(axis_line)])]);
    let (y0, y1) = (p.mid - p.th / 2.0, p.mid + p.th / 2.0);
    let mut corners = Vec::new();
    for c in [[0.0, y0], [p.len, y0], [p.len, y1], [0.0, y1], [0.0, y0]] {
        corners.push(IV::Ref(point(m, &[c[0] / k, c[1] / k])));
    }
    let outline = push(m, "IFCPOLYLINE", vec![IV::List(corners)]);
    let profile = push(m, "IFCARBITRARYCLOSEDPROFILEDEF", vec![IV::Enum("AREA".into()), IV::Null, IV::Ref(outline)]);
    let origin = point(m, &[0.0, 0.0, 0.0]);
    let at = push(m, "IFCAXIS2PLACEMENT3D", vec![IV::Ref(origin), IV::Null, IV::Null]);
    let up = push(m, "IFCDIRECTION", vec![IV::List(vec![IV::Real(0.0), IV::Real(0.0), IV::Real(1.0)])]);
    let depth = p.h0.max(p.h1);
    let solid = push(m, "IFCEXTRUDEDAREASOLID", vec![IV::Ref(profile), IV::Ref(at), IV::Ref(up), IV::Real(snap(depth / k))]);
    let sloped = (p.h1 - p.h0).abs() > TOL;
    let (item, kind) = if sloped {
        // the plane of the top, the material of the half space above it (its normal points into it: not agreeing)
        let slope = (p.h1 - p.h0) / p.len;
        let nl = (slope * slope + 1.0).sqrt();
        let o = point(m, &[0.0, 0.0, p.h0 / k]);
        let nz = push(m, "IFCDIRECTION", vec![IV::List(vec![IV::Real(snap(-slope / nl)), IV::Real(0.0), IV::Real(snap(1.0 / nl))])]);
        let nx = push(m, "IFCDIRECTION", vec![IV::List(vec![IV::Real(snap(1.0 / nl)), IV::Real(0.0), IV::Real(snap(slope / nl))])]);
        let pos = push(m, "IFCAXIS2PLACEMENT3D", vec![IV::Ref(o), IV::Ref(nz), IV::Ref(nx)]);
        let plane = push(m, "IFCPLANE", vec![IV::Ref(pos)]);
        let half = push(m, "IFCHALFSPACESOLID", vec![IV::Ref(plane), IV::Bool(false)]);
        (push(m, "IFCBOOLEANCLIPPINGRESULT", vec![IV::Enum("DIFFERENCE".into()), IV::Ref(solid), IV::Ref(half)]), "Clipping")
    } else {
        (solid, "SweptSolid")
    };
    let body_rep = push(m, "IFCSHAPEREPRESENTATION", vec![IV::Ref(body_ctx), IV::Text("Body".into()), IV::Text(kind.into()), IV::List(vec![IV::Ref(item)])]);
    let shape = push(m, "IFCPRODUCTDEFINITIONSHAPE", vec![IV::Null, IV::Null, IV::List(vec![IV::Ref(axis_rep), IV::Ref(body_rep)])]);
    let rslot = ifc::attribute_slot(schema, &ty, "Representation").map_err(|e| bad(e.to_string()))?.index;
    let old_shape = m.get(p.id).and_then(|e| e.attributes.get(rslot)).and_then(|v| v.as_ref_id());
    m.set_attribute(p.id, rslot, IV::Ref(shape));
    if let Some(o) = old_shape {
        collect_garbage(m, schema, vec![o]);
    }
    // 3. the layers, in the order and on the side of SikkatuCAD (a set shared with other walls stays with them)
    if let Some((set_name, list)) = &p.layers {
        let lslot = ifc::attribute_slot(schema, "IfcRelAssociatesMaterial", "RelatedObjects").map_err(|e| bad(e.to_string()))?.index;
        for rel in relations_of(m, schema, p.id, "IfcRelAssociatesMaterial", "RelatedObjects").unwrap_or_default() {
            let others: Vec<IV> = attr_refs(m, schema, rel, "RelatedObjects").into_iter().filter(|o| *o != p.id).map(IV::Ref).collect();
            if others.is_empty() {
                let mut gone = Vec::new();
                super::ifc_edit::cascade_remove(m, schema, rel, &mut gone)?;
            } else {
                m.set_attribute(rel, lslot, IV::List(others));
            }
        }
        let owner = if schema.name().to_ascii_uppercase().starts_with("IFC2X3") { super::ifc_author::first_of(m, "IFCOWNERHISTORY") } else { None };
        let mut ops = Vec::new();
        layer_ops(m, schema, &mut ops, k, owner, IV::Ref(p.id), set_name, list, y0);
        super::ifc_mep::batch(m, schema, &ops)?;
    }
    // 4. SKT_Wall
    let mut props = vec![
        (p.id, WALL_SET.to_string(), "Thickness".to_string(), json!(p.th / k), Some("IFCPOSITIVELENGTHMEASURE")),
        (p.id, WALL_SET.to_string(), "Height".to_string(), json!(p.h0 / k), Some("IFCPOSITIVELENGTHMEASURE")),
        (p.id, WALL_SET.to_string(), "Justify".to_string(), json!(p.justify), Some("IFCLABEL")),
        (p.id, WALL_SET.to_string(), "Offset".to_string(), json!(p.mid / k), Some("IFCLENGTHMEASURE")),
    ];
    if sloped {
        props.push((p.id, WALL_SET.to_string(), "HeightEnd".to_string(), json!(p.h1 / k), Some("IFCPOSITIVELENGTHMEASURE")));
    }
    write_props(m, schema, props, t)?;
    if let Some(g) = guid(m, schema, p.id) {
        if !t.changed.contains(&g) {
            t.changed.push(g);
        }
    }
    Ok(())
}

/// Whether an end of a wall already stands on a neighbour (its end or its middle line).
fn standing(w: &Wall, p: P2, all: &[Wall]) -> bool {
    all.iter().filter(|o| o.id != w.id && o.storey == w.storey).any(|o| {
        let (dist, tt) = to_segment(p, o.a, o.b);
        len(sub(o.a, p)) < JOIN_TOL || len(sub(o.b, p)) < JOIN_TOL || (dist < JOIN_TOL && tt > 0.0 && tt < 1.0)
    })
}

/// Ends of the taken walls that stop on the face of a neighbour (a corner of the faces, a tee) or at a column where
/// walls meet (as Sikkatu stops them) go onto the middle line of the neighbour, lengthened or shortened by up to a
/// thickness (or across the column), so the joins can be made. An end that stops in the open stays.
fn meet_neighbours(m: &mut Model, schema: &'static Schema, taken: &HashSet<EntityId>, t: &mut Touched) -> Result<usize, ApiErr> {
    let mut all: Vec<Wall> = walls_in(m, schema, None, false, false);
    // the columns: their boxes (a column of the ground floor may run up through the next storey)
    let cols: Vec<([f64; 4], [f64; 2])> = {
        let ids = ids_of(m, schema, "IfcColumn");
        bodies(m, &ids, false).into_iter().map(|b| ([b.lo[0] - 0.01, b.lo[1] - 0.01, b.hi[0] + 0.01, b.hi[1] + 0.01], [b.lo[2], b.hi[2]])).collect()
    };
    let in_column = |w: &Wall, x: P2| {
        cols.iter().any(|(r, z)| x[0] >= r[0] && x[0] <= r[2] && x[1] >= r[1] && x[1] <= r[3] && z[0] < w.z1 - 0.01 && z[1] > w.z0 + 0.01)
    };
    let mut moved = 0;
    for i in 0..all.len() {
        if !taken.contains(&all[i].id) {
            continue;
        }
        for e in 0..2 {
            let w = all[i].clone();
            let (p, far) = if e == 0 { (w.a, w.b) } else { (w.b, w.a) };
            if standing(&w, p, &all) {
                continue;
            }
            let u = unit(sub(p, far));
            let mut best: Option<(f64, P2)> = None;
            for o in all.iter().filter(|o| o.id != w.id && o.storey == w.storey && o.len() > 1e-6) {
                let v = o.dir();
                let den = cross(u, v);
                if den.abs() < 0.25 {
                    continue; // nearly parallel (under 15°): not a corner or a tee
                }
                let s = cross(sub(o.a, p), v) / den;
                let x = add(p, mul(u, s));
                // the end is on the face of the other wall, or a column fills the way to the meeting point
                let on_face = to_segment(p, o.a, o.b).0 <= o.t / 2.0 + 0.01;
                let column = in_column(&w, x) && in_column(&w, add(p, mul(u, s / 2.0)));
                if !on_face && !column {
                    continue;
                }
                let reach = if column { w.t.max(o.t) + 0.5 } else { w.t.max(o.t) + JOIN_TOL };
                if s.abs() > reach || len(sub(x, far)) < 0.01 {
                    continue;
                }
                let along = dot(sub(x, o.a), v);
                if along < -reach || along > o.len() + reach {
                    continue;
                }
                if best.is_none_or(|b| s.abs() < b.0) {
                    best = Some((s.abs(), x));
                }
            }
            if let Some((_, x)) = best {
                let (na, nb) = if e == 0 { (x, w.b) } else { (w.a, x) };
                set_ends(m, schema, &w, na, nb, t)?;
                all[i].a = na;
                all[i].b = nb;
                moved += 1;
            }
        }
    }
    Ok(moved)
}

/// `take_over_walls {targets?}`: the walls of other programs (all, or those named) become walls of SikkatuCAD.
pub(super) fn take_over_walls(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let walls: Vec<EntityId> = match p.get("targets") {
        None | Some(J::Null) => ids_of(m, schema, "IfcWall").into_iter().filter(|w| !is_ours(m, schema, *w)).collect(),
        Some(J::Array(list)) => {
            let mut out = Vec::new();
            for g in list {
                let g = g.as_str().ok_or_else(|| bad("\"targets\" is a list of GlobalIds of walls"))?;
                let id = find_guid(m, g)?;
                if !is_a(m, schema, id, "IfcWall") {
                    return Err(ApiErr::from(crate::refusal::Refusal::bad("not_a_wall", format!("{g} is not a wall")).param("targets")));
                }
                out.push(id);
            }
            out
        }
        Some(_) => return Err(bad("\"targets\" is a list of GlobalIds of walls")),
    };
    let mut taken = Vec::new();
    let mut left = Vec::new();
    let mut plans = Vec::new();
    for id in walls {
        let g = guid(m, schema, id);
        let name = name_of(m, schema, id);
        if is_ours(m, schema, id) {
            left.push(json!({"guid": g, "name": name, "why": "it is already a wall of SikkatuCAD"}));
            continue;
        }
        match plan(m, schema, &units, id) {
            Ok(p) => plans.push((p, g, name)),
            Err(why) => left.push(json!({"guid": g, "name": name, "why": why})),
        }
    }
    let mut ids = HashSet::new();
    for (p, g, name) in &plans {
        take(m, schema, &units, p, t)?;
        ids.insert(p.id);
        let mut one = json!({"guid": g, "name": name, "thickness": r4(p.th), "height": r4(p.h0), "justify": p.justify,
            "layers": p.layers.as_ref().map_or(0, |(_, l)| l.len())});
        if (p.h1 - p.h0).abs() > TOL {
            one["height_end"] = json!(r4(p.h1));
        }
        taken.push(one);
    }
    let ends = if ids.is_empty() { 0 } else { meet_neighbours(m, schema, &ids, t)? };
    // the storeys of the taken walls are joined again by `ifc_walls::follow` after the action
    t.info.insert("taken".into(), J::Array(taken));
    t.info.insert("left".into(), J::Array(left));
    t.info.insert("ends_met".into(), json!(ends));
    Ok(())
}

fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hull_of_a_sloping_wall_is_its_outline() {
        let mut pts: Vec<(f64, f64)> = vec![(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 2.0), (2.0, 1.0), (1.0, 2.25)];
        pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let up = hull(&pts, 1.0);
        // a point on the line of the top goes (one straight run)
        assert_eq!(up, vec![(0.0, 0.0), (0.0, 2.0), (4.0, 3.0)]);
        assert_eq!(runs(&up), vec![(0.0, 2.0), (4.0, 3.0)]);
        let down = hull(&pts, -1.0);
        assert_eq!(down, vec![(0.0, 0.0), (4.0, 0.0), (4.0, 3.0)]);
        assert_eq!(runs(&down), vec![(0.0, 0.0), (4.0, 0.0)]);
    }
}
