// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C14.5: a slab, a floor and a ceiling by a room. `add_slab {space, outline?, thickness, at?}` draws the slab by the
//! contour of the room: `inner` along the faces of its walls (the room itself), `axes` along the walls' middle lines,
//! `outer` along their outer faces (a slab under the walls); `at: floor` (default) puts its top at the floor of the
//! storey, `at: ceiling` its bottom at the top of the room. `add_covering {space, kind: FLOORING | CEILING,
//! thickness?}` makes an `IfcCovering` by the room's contour (a floor on the floor, a ceiling under the top of the
//! room) and ties it to the room with `IfcRelCoversSpaces`. Both are derived from the room (`SKT_Auto.Source` =
//! `room_slab` or `room_covering`, `From` = the room): when the room's contour changes (its walls moved), their
//! outline follows in the same step.

use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{named, run_batch};
use super::ifc_edit::{apply_pt, find_guid, guid, invert, is_a, num, Touched, IV};
use super::ifc_mep::write_props;
use super::ifc_penetration::{bodies, prop_text, AUTO_SET};
use super::*;
use crate::refusal::Refusal;

type P2 = [f64; 2];

fn area2(c: &[P2]) -> f64 {
    (0..c.len()).map(|i| {
        let (a, b) = (c[i], c[(i + 1) % c.len()]);
        a[0] * b[1] - b[0] * a[1]
    }).sum()
}

/// The contour of a room in plan (world metres, counter-clockwise), from its body.
pub(super) fn contour(m: &Model, id: EntityId) -> Vec<P2> {
    let shape = super::ifc_spaces::space_shape(m, id);
    let Some(outer) = shape.into_iter().next() else { return Vec::new() };
    let mut c: Vec<P2> = outer.iter().map(super::ifc_spaces::m_of).collect();
    if area2(&c) < 0.0 {
        c.reverse();
    }
    // corners that go straight on are left out
    let mut i = 0;
    while c.len() > 3 && i < c.len() {
        let (a, b, d) = (c[(i + c.len() - 1) % c.len()], c[i], c[(i + 1) % c.len()]);
        let cr = (b[0] - a[0]) * (d[1] - b[1]) - (b[1] - a[1]) * (d[0] - b[0]);
        if cr.abs() < 1e-7 {
            c.remove(i);
        } else {
            i += 1;
        }
    }
    c
}

/// Each edge of a counter-clockwise contour moved outwards by its own distance; corners where the moved edges meet.
fn offset(c: &[P2], d: &[f64]) -> Vec<P2> {
    let n = c.len();
    let line = |i: usize| -> (P2, P2) {
        let (a, b) = (c[i], c[(i + 1) % n]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-12);
        let nn = [dy / l, -dx / l];
        ([a[0] + nn[0] * d[i], a[1] + nn[1] * d[i]], [dx / l, dy / l])
    };
    (0..n)
        .map(|i| {
            let (p, u) = line((i + n - 1) % n);
            let (q, v) = line(i);
            let den = u[0] * v[1] - u[1] * v[0];
            if den.abs() < 1e-9 {
                q
            } else {
                let s = ((q[0] - p[0]) * v[1] - (q[1] - p[1]) * v[0]) / den;
                [p[0] + u[0] * s, p[1] + u[1] * s]
            }
        })
        .collect()
}

/// The contour of a room as `how` asks: `inner`, `axes` or `outer` (the walls of the room give the distances).
fn outline(m: &Model, schema: &Schema, space: EntityId, how: &str) -> Result<Vec<P2>, ApiErr> {
    let c = contour(m, space);
    if c.len() < 3 {
        return Err(Refusal::bad("space_has_no_contour", "the room has no contour in plan").param("space").into());
    }
    if how == "inner" {
        return Ok(c);
    }
    let k = if how == "axes" { 0.5 } else { 1.0 };
    let storey = super::ifc_spaces::storey_of(m, schema, space);
    let walls = super::ifc_walls::walls_of(m, schema, storey, true);
    let d: Vec<f64> = (0..c.len())
        .map(|i| {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let dir = [b[0] - a[0], b[1] - a[1]];
            let l = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt().max(1e-12);
            // the wall along this edge: parallel, its face on the edge
            walls
                .iter()
                .filter(|w| {
                    let wd = w.dir();
                    ((wd[0] * dir[1] - wd[1] * dir[0]) / l).abs() < 0.02
                })
                .filter_map(|w| {
                    let (dist, _) = super::ifc_walls::to_segment(mid, w.a, w.b);
                    ((dist - w.t / 2.0).abs() < 0.02).then_some((dist, w.t))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .map(|(_, t)| t * k)
                .unwrap_or(0.0)
        })
        .collect();
    Ok(offset(&c, &d))
}

fn room_floor(m: &Model, schema: &Schema, space: EntityId) -> (f64, f64) {
    let units = ifc::geometry::units::resolve(m).ok();
    let floor = super::ifc_spaces::storey_of(m, schema, space)
        .and_then(|s| units.as_ref().and_then(|u| ifc::product_world_transform(m, u, s).ok()))
        .map(|w| w.origin[2])
        .unwrap_or(0.0);
    let top = bodies(m, &[space], false).into_iter().next().map(|b| b.hi[2]).unwrap_or(floor + 2.7);
    (floor, top)
}

fn space_of(m: &Model, schema: &Schema, p: &J) -> Result<EntityId, ApiErr> {
    let g = p.get("space").and_then(|x| x.as_str()).ok_or_else(|| ApiErr::from(Refusal::bad("param_missing", "\"space\" is the GlobalId of a room").param("space")))?;
    let id = find_guid(m, g)?;
    if !is_a(m, schema, id, "IfcSpace") {
        return Err(Refusal::bad("param_bad_value", format!("{g} is not a room (IfcSpace)")).param("space").into());
    }
    Ok(id)
}

fn mark(m: &mut Model, schema: &'static Schema, id: EntityId, source: &str, space: EntityId, how: &str, t: &mut Touched) -> Result<(), ApiErr> {
    let sg = guid(m, schema, space).unwrap_or_default();
    write_props(
        m,
        schema,
        vec![
            (id, AUTO_SET.to_string(), "Source".to_string(), json!(source), Some("IFCLABEL")),
            (id, AUTO_SET.to_string(), "From".to_string(), json!(sg), Some("IFCTEXT")),
            (id, AUTO_SET.to_string(), "Outline".to_string(), json!(how), Some("IFCLABEL")),
        ],
        t,
    )
}

/// `add_slab {space, ...}`.
pub(super) fn slab(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let space = space_of(m, schema, p)?;
    let how = p.get("outline").and_then(|x| x.as_str()).unwrap_or("inner");
    if !matches!(how, "inner" | "axes" | "outer") {
        return Err(Refusal::bad("param_bad_value", format!("\"outline\" is inner, axes or outer, not {how}")).param("outline").into());
    }
    let th = num(p, "thickness")?.unwrap_or(0.2);
    let pts = outline(m, schema, space, how)?;
    let (floor, top) = room_floor(m, schema, space);
    let at = p.get("at").and_then(|x| x.as_str()).unwrap_or("floor");
    let z = if at == "ceiling" { top } else { floor - th };
    let mut q = p.clone();
    if let Some(o) = q.as_object_mut() {
        o.remove("space");
        o.remove("outline");
        o.remove("at");
    }
    q["points"] = json!(pts);
    q["thickness"] = json!(th);
    q["z"] = json!(z);
    if q.get("storey").is_none() {
        if let Some(s) = super::ifc_spaces::storey_of(m, schema, space).and_then(|s| guid(m, schema, s)) {
            q["storey"] = json!(s);
        }
    }
    super::ifc_author::run(m, schema, "add_slab", None, &q, t)?;
    let id = t.info.get("guid").and_then(|g| g.as_str()).and_then(|g| find_guid(m, g).ok()).ok_or_else(|| err("internal", "the slab was not made"))?;
    mark(m, schema, id, "room_slab", space, how, t)?;
    t.info.insert("outline".into(), json!(how));
    Ok(())
}

/// `add_covering {space, kind, thickness?}`.
pub(super) fn covering(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let space = space_of(m, schema, p)?;
    let kind = p.get("kind").and_then(|x| x.as_str()).unwrap_or("FLOORING").to_ascii_uppercase();
    if !matches!(kind.as_str(), "FLOORING" | "CEILING") {
        return Err(Refusal::bad("param_bad_value", format!("\"kind\" is FLOORING or CEILING, not {kind}")).param("kind").into());
    }
    let th = num(p, "thickness")?.unwrap_or(if kind == "FLOORING" { 0.02 } else { 0.0125 });
    let pts = outline(m, schema, space, "inner")?;
    let (floor, top) = room_floor(m, schema, space);
    let z = if kind == "FLOORING" { floor } else { top - th };
    let mut q = json!({"points": pts, "thickness": th, "z": z, "name": p.get("name").cloned().unwrap_or(json!(if kind == "FLOORING" { "Floor" } else { "Ceiling" }))});
    if let Some(s) = super::ifc_spaces::storey_of(m, schema, space).and_then(|s| guid(m, schema, s)) {
        q["storey"] = json!(s);
    }
    let mut inner = Touched::default();
    super::ifc_author::add_flat(m, schema, &q, &mut inner, "IfcCovering", Some(&kind))?;
    let cov = inner.info.get("guid").and_then(|g| g.as_str()).and_then(|g| find_guid(m, g).ok()).ok_or_else(|| err("internal", "the covering was not made"))?;
    let mut rel = named(&[("RelatedCoverings", IV::List(vec![IV::Ref(cov)]))]);
    let space_attr = if ifc::attribute_slot(schema, "IfcRelCoversSpaces", "RelatingSpace").is_ok() { "RelatingSpace" } else { "RelatedSpace" };
    rel.push((space_attr.into(), IV::Ref(space)));
    if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        if let Some(o) = super::ifc_author::first_of(m, "IFCOWNERHISTORY") {
            rel.push(("OwnerHistory".into(), IV::Ref(o)));
        }
    }
    run_batch(m, schema, &[AuthorOp::Create { type_name: "IfcRelCoversSpaces".into(), attributes: rel }], 0)?;
    mark(m, schema, cov, "room_covering", space, "inner", t)?;
    let g = guid(m, schema, cov).unwrap_or_default();
    t.created.push(g.clone());
    t.info.insert("guid".into(), json!(g));
    t.info.insert("class".into(), json!("IfcCovering"));
    t.info.insert("kind".into(), json!(kind));
    Ok(())
}

/// After an edit: the slabs and coverings of rooms whose contour changed take the new contour.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, t: &mut Touched) -> Result<(), ApiErr> {
    let rooms: Vec<String> = t
        .changed
        .iter()
        .chain(t.created.iter())
        .filter(|g| find_guid(m, g).is_ok_and(|id| is_a(m, schema, id, "IfcSpace")))
        .cloned()
        .collect();
    if rooms.is_empty() {
        return Ok(());
    }
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let mut ids: Vec<EntityId> = m.ids_of_type("IFCSLAB").to_vec();
    ids.extend(m.ids_of_type("IFCCOVERING").iter().copied());
    let mut redrawn = Vec::new();
    for id in ids {
        let src = prop_text(m, schema, id, AUTO_SET, "Source");
        if !matches!(src.as_deref(), Some("room_slab") | Some("room_covering")) {
            continue;
        }
        let Some(from) = prop_text(m, schema, id, AUTO_SET, "From") else { continue };
        if !rooms.contains(&from) {
            continue;
        }
        let Ok(space) = find_guid(m, &from) else { continue };
        let how = prop_text(m, schema, id, AUTO_SET, "Outline").unwrap_or_else(|| "inner".into());
        let Ok(pts) = outline(m, schema, space, &how) else { continue };
        let world = ifc::product_world_transform(m, &units, id).map_err(|e| err("model_broken", format!("placement: {e}")))?;
        let inv = invert(&world);
        let local: Vec<P2> = pts.iter().map(|p| {
            let l = apply_pt(&inv, [p[0], p[1], world.origin[2]]);
            [l[0], l[1]]
        }).collect();
        if super::ifc_walls::set_outline(m, schema, id, &local, k) {
            if let Some(g) = guid(m, schema, id) {
                if !t.changed.contains(&g) {
                    t.changed.push(g.clone());
                }
                redrawn.push(g);
            }
        }
    }
    if !redrawn.is_empty() {
        t.info.insert("room_parts_redrawn".into(), json!(redrawn));
    }
    Ok(())
}
