// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Elements on a host (C12.12, C12.13): runs along a wall and elements mounted on a wall, under a ceiling or on top of
//! another element. The host is named in `SKT_Place.Host` (a mounted element, with `IfcRelConnectsElements` from the
//! host) or `SKT_Mep.Host` (a segment along a wall, with its ends in the wall's terms: `Along` from the start of the
//! axis, `Height` from the bottom of the wall, `Offset` from its face). When the host moves or turns, what is on it
//! moves the same way in the same step, and the runs connected to that follow (C12.1). Deleting the host deletes
//! nothing on it: the reply names those elements in `orphaned_mounted`.

use std::collections::HashSet;

use ifc::geometry::Transform;
use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{named, run_batch};
use super::ifc_edit::{apply_pt, guid, invert, is_a, lin, place_delta, Touched, IV, V3};
use super::ifc_mep::{attr, attr_ref, attr_refs, write_props, MEP_SET};
use super::ifc_penetration::{bodies, dot};
use super::*;
use crate::refusal::Refusal;

pub(super) const PLACE_SET: &str = "SKT_Place";

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale3(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// The elements whose `SKT_Place.Host` or `SKT_Mep.Host` is `host`.
pub(super) fn hosted(m: &Model, schema: &Schema, host: EntityId) -> Vec<EntityId> {
    let Some(g) = guid(m, schema, host) else { return Vec::new() };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for rel in m.ids_of_type("IFCRELDEFINESBYPROPERTIES").iter().copied() {
        let Some(set) = attr_ref(m, schema, rel, "RelatingPropertyDefinition") else { continue };
        let name = attr(m, schema, set, "Name").and_then(|v| v.unwrap_typed().as_text().map(str::to_string));
        if !matches!(name.as_deref(), Some(PLACE_SET) | Some(MEP_SET)) {
            continue;
        }
        let names_host = attr_refs(m, schema, set, "HasProperties").into_iter().any(|p| {
            attr(m, schema, p, "Name").and_then(|v| v.unwrap_typed().as_text().map(|s| s == "Host")).unwrap_or(false)
                && attr(m, schema, p, "NominalValue").and_then(|v| v.unwrap_typed().as_text().map(|s| s == g)).unwrap_or(false)
        });
        if !names_host {
            continue;
        }
        for o in attr_refs(m, schema, rel, "RelatedObjects") {
            if o != host && seen.insert(o) {
                out.push(o);
            }
        }
    }
    out
}

/// What a move of a host needs to know afterwards.
pub(super) struct Snap {
    host: EntityId,
    world: Transform,
    items: Vec<EntityId>,
    ports: Vec<(EntityId, V3)>,
}

/// Taken before a host moves (`move`, `rotate`, `move_normal`); `None` when nothing is on it.
pub(super) fn snapshot(m: &Model, schema: &Schema, host: EntityId) -> Option<Snap> {
    let mut items = hosted(m, schema, host);
    // the layers in front of a wall go with it as well
    items.extend(super::ifc_layers::on(m, schema, host).into_iter().filter(|l| !items.contains(l)).collect::<Vec<_>>());
    if items.is_empty() {
        return None;
    }
    let units = ifc::geometry::units::resolve(m).ok()?;
    let world = ifc::product_world_transform(m, &units, host).ok()?;
    let ports = items.iter().flat_map(|i| super::ifc_network::port_positions(m, schema, *i)).collect();
    Some(Snap { host, world, items, ports })
}

/// After the host moved: what is on it moves as the host did, and the runs connected to it follow.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, snap: Snap, t: &mut Touched) -> Result<(), ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let now = ifc::product_world_transform(m, &units, snap.host).map_err(|e| err("model_broken", format!("placement of the host: {e}")))?;
    let back = invert(&snap.world);
    // the change in the world: p -> now(back(p))
    let mut basis = [[0.0; 3]; 3];
    for (k, row) in basis.iter_mut().enumerate() {
        let mut e = [0.0; 3];
        e[k] = 1.0;
        *row = lin(&now, lin(&back, e));
    }
    let delta = Transform { basis, origin: apply_pt(&now, apply_pt(&back, [0.0; 3])) };
    let moved = (0..3).any(|k| (delta.origin[k]).abs() > 1e-9) || (0..3).any(|i| (0..3).any(|j| (delta.basis[i][j] - if i == j { 1.0 } else { 0.0 }).abs() > 1e-12));
    if !moved {
        return Ok(());
    }
    let mut on = Vec::new();
    for e in &snap.items {
        if !m.contains(*e) {
            continue;
        }
        place_delta(m, schema, *e, delta, t)?;
        if let Some(g) = guid(m, schema, *e) {
            if !t.changed.contains(&g) {
                t.changed.push(g.clone());
            }
            on.push(g);
        }
    }
    if !snap.ports.is_empty() {
        super::ifc_network::drag_many(m, schema, &snap.items, &snap.ports, t)?;
    }
    t.info.insert("mounted_followed".into(), json!(on));
    Ok(())
}

/// Before a host is deleted: what is on it (named afterwards in `orphaned_mounted`).
pub(super) fn orphans_of(m: &Model, schema: &Schema, host: EntityId) -> Vec<String> {
    hosted(m, schema, host).into_iter().filter_map(|e| guid(m, schema, e)).collect()
}

// ------------------------------------------------------------------------------------------ mounting

/// The box of a preset's parts in its own frame.
fn parts_box(parts: &[super::ifc_mep::Part]) -> (V3, V3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in parts {
        let (a, b) = p.bounds();
        for i in 0..3 {
            lo[i] = lo[i].min(a[i]);
            hi[i] = hi[i].max(b[i]);
        }
    }
    if !lo[0].is_finite() {
        return ([0.0; 3], [0.0; 3]);
    }
    (lo, hi)
}

/// The face of a wall nearest to a point: (a point on the face, its outward normal, horizontal), from the wall's body.
fn wall_face(m: &Model, _schema: &Schema, wall: EntityId, at: V3) -> Result<(V3, V3), ApiErr> {
    let hb = bodies(m, &[wall], false).into_iter().next().ok_or_else(|| err("not_supported_for_format", "the wall has no body"))?;
    let k = hb.thin_axis();
    let n = hb.axis(k);
    let n = [n[0], n[1], 0.0];
    let l = super::ifc_penetration::len3(n);
    if l < 1e-9 {
        return Err(Refusal::bad("host_not_upright", "the wall lies flat: nothing hangs on its face").param("host").into());
    }
    let n = [n[0] / l, n[1] / l, 0.0];
    let (lo, hi) = hb.span(n);
    let s = dot(at, n);
    // the face on the side of the point
    if (s - lo).abs() < (hi - s).abs() {
        Ok((add3(at, scale3(n, lo - s)), [-n[0], -n[1], 0.0]))
    } else {
        Ok((add3(at, scale3(n, hi - s)), n))
    }
}

/// C12.13: the request of a preset with `mount` (`wall`, `ceiling`, `top`; else the preset's) and `host`: the params
/// with `at`, `rotation` and `elevation` worked out, and the host. `floor` (and no host) changes nothing.
pub(super) fn mount_params(m: &Model, schema: &Schema, p: &J, item: &super::ifc_palette::Item) -> Result<Option<(J, EntityId)>, ApiErr> {
    let how = p.get("mount").and_then(|x| x.as_str()).map(str::to_string).or_else(|| item.mount.clone()).unwrap_or_else(|| "floor".into());
    if how == "floor" {
        return Ok(None);
    }
    if !matches!(how.as_str(), "wall" | "ceiling" | "top") {
        return Err(Refusal::bad("param_bad_value", format!("\"mount\" is floor, wall, ceiling or top, not {how}")).param("mount").into());
    }
    let Some(hg) = p.get("host").and_then(|x| x.as_str()) else {
        // a mount without a host is placed as asked (on the floor at its elevation)
        return Ok(None);
    };
    let host = super::ifc_edit::find_guid(m, hg)?;
    let at = match p.get("at").and_then(|x| x.as_array()) {
        Some(a) if a.len() >= 2 => [a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0), a.get(2).and_then(|x| x.as_f64()).unwrap_or(f64::NAN)],
        _ => return Err(Refusal::bad("param_missing", "a mounted element needs \"at\": the point touched on its host").param("at").into()),
    };
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let storey = super::ifc_penetration::container_of(m, schema, host);
    let floor = storey.and_then(|s| ifc::product_world_transform(m, &units, s).ok()).map(|w| w.origin[2]).unwrap_or(0.0);
    let k = super::ifc_mep::scale_of_pub(p, item)?;
    let parts: Vec<_> = item.parts.iter().map(|x| x.scaled(k)).collect();
    let (lo, hi) = parts_box(&parts);
    let mut q = p.clone();
    match how.as_str() {
        "wall" => {
            if !is_a(m, schema, host, "IfcWall") {
                return Err(Refusal::bad("host_not_a_wall", "mount: wall needs a wall as \"host\"").param("host").into());
            }
            let z = if at[2].is_finite() { at[2] } else { floor + 1.0 };
            let (face, n) = wall_face(m, schema, host, [at[0], at[1], z])?;
            // the back of the element (its lowest y) on the face, its front (+y) along the normal
            let rot = n[1].atan2(n[0]).to_degrees() - 90.0;
            let (s, c) = rot.to_radians().sin_cos();
            // the element's own y = -lo[1] off the face, its x centred on the touch
            let off = -lo[1];
            let cx = 0.5 * (lo[0] + hi[0]);
            let o = [face[0] + n[0] * off - (c * cx), face[1] + n[1] * off - (s * cx)];
            q["at"] = json!([o[0], o[1]]);
            q["rotation"] = json!(rot);
            if p.get("elevation").is_none() {
                q["elevation"] = json!(item.elevation);
            }
            q["storey"] = storey.and_then(|s| guid(m, schema, s)).map(J::from).unwrap_or(J::Null);
        }
        "ceiling" => {
            let hb = bodies(m, &[host], false).into_iter().next().ok_or_else(|| err("not_supported_for_format", "the host has no body"))?;
            let under = hb.lo[2];
            q["at"] = json!([at[0], at[1]]);
            // the top of the element under the slab
            let es = storey_of_point(m, schema, under, storey).unwrap_or(storey);
            let ef = es.and_then(|s| ifc::product_world_transform(m, &units, s).ok()).map(|w| w.origin[2]).unwrap_or(floor);
            q["elevation"] = json!(under - hi[2] - ef);
            q["storey"] = es.and_then(|s| guid(m, schema, s)).map(J::from).unwrap_or(J::Null);
        }
        _ => {
            let hb = bodies(m, &[host], false).into_iter().next().ok_or_else(|| err("not_supported_for_format", "the host has no body"))?;
            q["at"] = json!([at[0], at[1]]);
            q["elevation"] = json!(hb.hi[2] - lo[2] - floor);
            q["storey"] = storey.and_then(|s| guid(m, schema, s)).map(J::from).unwrap_or(J::Null);
        }
    }
    if q["storey"].is_null() {
        q.as_object_mut().map(|o| o.remove("storey"));
    }
    Ok(Some((q, host)))
}

/// The storey whose floor is the highest at or below `z` (for an element under a slab: the storey of the room).
fn storey_of_point(m: &Model, schema: &Schema, z: f64, near: Option<EntityId>) -> Option<Option<EntityId>> {
    let units = ifc::geometry::units::resolve(m).ok()?;
    let mut best: Option<(f64, EntityId)> = None;
    for s in m.ids_of_type("IFCBUILDINGSTOREY").iter().copied() {
        let Ok(w) = ifc::product_world_transform(m, &units, s) else { continue };
        let f = w.origin[2];
        if f <= z + 1e-6 && best.is_none_or(|b| f > b.0) {
            best = Some((f, s));
        }
    }
    let _ = (schema, near);
    Some(best.map(|b| b.1))
}

/// The element of a mount is tied to its host: `IfcRelConnectsElements` and `SKT_Place.Host`.
pub(super) fn tie(m: &mut Model, schema: &'static Schema, element: EntityId, host: EntityId, how: &str, t: &mut Touched) -> Result<(), ApiErr> {
    let mut attrs = named(&[("RelatingElement", IV::Ref(host)), ("RelatedElement", IV::Ref(element)), ("Name", IV::Text("Mount".into()))]);
    if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        if let Some(o) = super::ifc_author::first_of(m, "IFCOWNERHISTORY") {
            attrs.push(("OwnerHistory".into(), IV::Ref(o)));
        }
    }
    run_batch(m, schema, &[AuthorOp::Create { type_name: "IfcRelConnectsElements".into(), attributes: attrs }], 0)?;
    let hg = guid(m, schema, host).unwrap_or_default();
    write_props(
        m,
        schema,
        vec![
            (element, PLACE_SET.to_string(), "Host".to_string(), json!(hg), Some("IFCLABEL")),
            (element, PLACE_SET.to_string(), "Mount".to_string(), json!(how), Some("IFCLABEL")),
        ],
        t,
    )?;
    t.info.insert("host".into(), json!(hg));
    t.info.insert("mount".into(), json!(how));
    Ok(())
}

// ------------------------------------------------------------------------------------------ runs along a wall

/// C12.12: the points of a run along a wall (`wall` of `add_run`): each goes off the face it is nearest to, by half
/// the outer size of the run plus the gap of its system (`wall_clearance`). Returns the points and the face normal.
pub(super) fn along_wall(m: &Model, schema: &Schema, wall: EntityId, path: &[V3], half: f64, system: Option<&str>) -> Result<(Vec<V3>, f64), ApiErr> {
    if !is_a(m, schema, wall, "IfcWall") {
        return Err(Refusal::bad("host_not_a_wall", "\"wall\" names a wall").param("wall").into());
    }
    let gap = system.and_then(super::ifc_palette::system_rules).and_then(|r| r["wall_clearance"].as_f64()).unwrap_or(0.02);
    let off = half + gap;
    let mut out = Vec::with_capacity(path.len());
    for p in path {
        let (face, n) = wall_face(m, schema, wall, *p)?;
        out.push([face[0] + n[0] * off, face[1] + n[1] * off, p[2]]);
    }
    Ok((out, off))
}

/// The segments of a run laid along `wall` get it as their host, with their ends in the wall's terms.
pub(super) fn mark_along(m: &mut Model, schema: &'static Schema, wall: EntityId, segments: &[EntityId], off: f64, t: &mut Touched) -> Result<usize, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let k = units.length_to_metres;
    let Some(hb) = bodies(m, &[wall], false).into_iter().next() else { return Ok(0) };
    let start = super::ifc_walls::axis_of(m, schema, wall).map(|(a, _)| a[0]).unwrap_or(hb.local_lo[0]);
    let n = hb.axis(hb.thin_axis());
    let wg = guid(m, schema, wall).unwrap_or_default();
    let mut props = Vec::new();
    let mut count = 0;
    for s in segments {
        let ports = super::ifc_network::port_positions(m, schema, *s);
        if ports.len() < 2 {
            continue;
        }
        let (a, b) = (ports[0].1, ports[1].1);
        let d = sub3(b, a);
        let l = super::ifc_penetration::len3(d);
        // along the wall: square to its normal
        if l < 1e-6 || (dot(d, n) / l).abs() > 0.05 {
            continue;
        }
        let (la, lb) = (hb.local(a), hb.local(b));
        let one = |name: &str, v: f64| (*s, MEP_SET.to_string(), name.to_string(), json!(v / k), Some("IFCLENGTHMEASURE"));
        props.push((*s, MEP_SET.to_string(), "Host".to_string(), json!(wg), Some("IFCLABEL")));
        props.push(one("Along", la[0] - start));
        props.push(one("AlongEnd", lb[0] - start));
        props.push(one("Height", a[2] - hb.lo[2]));
        props.push(one("HeightEnd", b[2] - hb.lo[2]));
        props.push(one("Offset", off));
        count += 1;
    }
    write_props(m, schema, props, t)?;
    Ok(count)
}
