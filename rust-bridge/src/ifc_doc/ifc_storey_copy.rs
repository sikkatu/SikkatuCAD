// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C14.7: `duplicate_storey` on a storey `{above?, systems?, shift_above?, height?, name?}`. A new storey goes the
//! storey's height above it (`above: false`: under it); every element of the storey is copied with its openings,
//! what fills them and its ports. Connections between copied elements are made again, those to elements outside the
//! storey are not. `systems: same` puts the copies into the systems of the originals, `new` into copies of those
//! systems. Derived things are tied to the copies (an opening for a run names the copied run, a mounted element its
//! copied host), and the rooms of the new storey are found again when the storey had derived rooms. With
//! `shift_above: true` the storeys above go up by the new storey's height. The height is `height`, else the distance
//! to the next storey up, else the highest wall of the storey, else 3 m.

use std::collections::{HashMap, HashSet};

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{find_guid, guid, is_a, num, relations_of, Touched, IV};
use super::ifc_mep::{attr_ref, attr_refs, name_of, ports_of, systems_of, write_props};
use super::ifc_penetration::{bodies, prop_text, AUTO_SET};
use super::*;
use crate::refusal::Refusal;

fn elevation(m: &Model, id: EntityId) -> f64 {
    ifc::geometry::units::resolve(m)
        .ok()
        .and_then(|u| ifc::product_world_transform(m, &u, id).ok())
        .map(|w| w.origin[2])
        .unwrap_or(0.0)
}

/// The elements contained in a storey, without those that come with another: what fills an opening, and parts.
fn elements_of(m: &Model, schema: &Schema, storey: EntityId) -> Vec<EntityId> {
    let mut out = Vec::new();
    for r in relations_of(m, schema, storey, "IfcRelContainedInSpatialStructure", "RelatingStructure").unwrap_or_default() {
        out.extend(attr_refs(m, schema, r, "RelatedElements"));
    }
    out.retain(|e| relations_of(m, schema, *e, "IfcRelFillsElement", "RelatedBuildingElement").map(|v| v.is_empty()).unwrap_or(true));
    // the parts of what stands here come with it, also when they are written into the storey themselves
    let all: HashSet<EntityId> = out.iter().copied().collect();
    let within = |mut e: EntityId| {
        for _ in 0..16 {
            match relations_of(m, schema, e, "IfcRelAggregates", "RelatedObjects").unwrap_or_default().into_iter().find_map(|r| attr_ref(m, schema, r, "RelatingObject")) {
                Some(w) if all.contains(&w) => return true,
                Some(w) => e = w,
                None => return false,
            }
        }
        false
    };
    out.retain(|e| !within(*e));
    out
}

/// The ports of an element and of what is nested in its openings and fillings, in a stable order (for pairing the
/// ports of an original with those of its copy).
fn all_ports(m: &Model, schema: &Schema, e: EntityId) -> Vec<EntityId> {
    ports_of(m, schema, e)
}

pub(super) fn duplicate_storey(m: &mut Model, schema: &'static Schema, storey: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    if !is_a(m, schema, storey, "IfcBuildingStorey") {
        return Err(Refusal::bad("param_bad_value", "duplicate_storey works on a storey (IfcBuildingStorey)").into());
    }
    let above = p.get("above").and_then(|x| x.as_bool()).unwrap_or(true);
    let shift = p.get("shift_above").and_then(|x| x.as_bool()).unwrap_or(false);
    let systems = p.get("systems").and_then(|x| x.as_str()).unwrap_or("same");
    if !matches!(systems, "same" | "new") {
        return Err(Refusal::bad("param_bad_value", format!("\"systems\" is same or new, not {systems}")).param("systems").into());
    }
    let elev = elevation(m, storey);
    let storeys: Vec<(EntityId, f64)> = m.ids_of_type("IFCBUILDINGSTOREY").iter().map(|s| (*s, elevation(m, *s))).collect();
    let elements = elements_of(m, schema, storey);
    let height = match num(p, "height")? {
        Some(h) if h > 0.0 => h,
        _ => storeys
            .iter()
            .filter(|(_, e)| *e > elev + 1e-6)
            .map(|(_, e)| e - elev)
            .fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.min(x))))
            .or_else(|| {
                let walls: Vec<EntityId> = elements.iter().copied().filter(|e| is_a(m, schema, *e, "IfcWall")).collect();
                bodies(m, &walls, false).iter().map(|b| b.hi[2] - elev).fold(None, |a: Option<f64>, x| Some(a.map_or(x, |a| a.max(x))))
            })
            .unwrap_or(3.0),
    };
    // above: the storeys over it make room; under: the storey itself and those over it go up and the copy takes its
    // old place
    let new_elev = match (above, shift) {
        (true, _) => elev + height,
        (false, true) => elev,
        (false, false) => elev - height,
    };
    if shift {
        let movers: Vec<EntityId> = storeys.iter().filter(|(_, e)| if above { *e > elev + 1e-6 } else { *e >= elev - 1e-6 }).map(|x| x.0).collect();
        for s in movers {
            let mut tt = Touched::default();
            super::ifc_edit::place(m, schema, s, "move", &json!({"dx": 0.0, "dy": 0.0, "dz": height}), &mut tt)?;
            set_elevation_attr(m, schema, s)?;
            if let Some(g) = guid(m, schema, s) {
                t.changed.push(g);
            }
        }
    }
    // the new storey
    let name = p.get("name").and_then(|x| x.as_str()).map(str::to_string).unwrap_or_else(|| format!("{} copy", name_of(m, schema, storey).unwrap_or_else(|| "Storey".into())));
    let mut st = Touched::default();
    super::ifc_author::run(m, schema, "add_storey", None, &json!({"name": name, "elevation": new_elev}), &mut st)?;
    let new_storey = st.info.get("guid").and_then(|g| g.as_str()).and_then(|g| find_guid(m, g).ok()).ok_or_else(|| err("internal", "the storey was not made"))?;
    t.created.extend(st.created);
    let dz = elevation(m, new_storey) - elevation(m, storey);
    // copies
    let mut map: HashMap<EntityId, EntityId> = HashMap::new();
    let mut guid_map: HashMap<String, String> = HashMap::new();
    for e in &elements {
        // a part of something on this storey comes with it, wherever else it is written
        let pairs = super::ifc_author::copy_whole(m, schema, *e).map_err(|x| err("edit_failed", format!("copy of an element: {}", x.1)))?;
        let Some((_, copy)) = pairs.first().copied() else { continue };
        let mut tt = Touched::default();
        super::ifc_edit::place(m, schema, copy, "move", &json!({"dx": 0.0, "dy": 0.0, "dz": dz}), &mut tt)?;
        super::ifc_edit::contain_in(m, schema, copy, new_storey)?;
        for (old, new) in pairs {
            map.insert(old, new);
            if let (Some(a), Some(b)) = (guid(m, schema, old), guid(m, schema, new)) {
                guid_map.insert(a, b.clone());
                t.created.push(b);
            }
            // openings and fillings copied with it: their GlobalIds too
            let (oa, ob) = (ifc::openings_of(m, schema, old).unwrap_or_default(), ifc::openings_of(m, schema, new).unwrap_or_default());
            for (x, y) in oa.iter().zip(ob.iter()) {
                if let (Some(a), Some(b)) = (guid(m, schema, *x), guid(m, schema, *y)) {
                    guid_map.insert(a, b);
                }
            }
        }
    }
    super::ifc_layers::copied(m, schema, &map)?;
    // ports of copies, by the order of the original's
    let mut port_map: HashMap<EntityId, EntityId> = HashMap::new();
    for (o, c) in &map {
        for (a, b) in all_ports(m, schema, *o).into_iter().zip(all_ports(m, schema, *c)) {
            port_map.insert(a, b);
        }
    }
    // connections between copies
    let mut done = HashSet::new();
    let mut ops = Vec::new();
    for (a, ca) in &port_map {
        let Some((b, _)) = super::ifc_mep::mate_of(m, schema, *a) else { continue };
        let Some(cb) = port_map.get(&b) else { continue };
        let key = if ca.0 < cb.0 { (*ca, *cb) } else { (*cb, *ca) };
        if done.insert(key) {
            super::ifc_mep::connect_op(&mut ops, IV::Ref(*ca), IV::Ref(*cb));
        }
    }
    let connections = done.len();
    if !ops.is_empty() {
        super::ifc_mep::batch(m, schema, &ops)?;
    }
    // systems
    let mut sys_map: HashMap<EntityId, EntityId> = HashMap::new();
    for (o, c) in &map {
        for sys in systems_of(m, schema, *o) {
            let target = if systems == "same" {
                sys
            } else {
                match sys_map.get(&sys) {
                    Some(x) => *x,
                    None => {
                        let nm = format!("{} copy", name_of(m, schema, sys).unwrap_or_else(|| "System".into()));
                        let pt = super::ifc_mep::attr_enum(m, schema, sys, "PredefinedType");
                        let ns = super::ifc_mep::make_system_pub(m, schema, &nm, pt.as_deref())?;
                        if let Some(g) = guid(m, schema, ns) {
                            t.created.push(g);
                        }
                        sys_map.insert(sys, ns);
                        ns
                    }
                }
            };
            super::ifc_mep::set_membership(m, schema, target, &[*c], true, t)?;
        }
    }
    // derived things point at the copies
    let mut props = Vec::new();
    let copies: Vec<EntityId> = map.values().copied().chain(map.values().flat_map(|c| ifc::openings_of(m, schema, *c).unwrap_or_default())).collect();
    for c in copies {
        for (set, prop) in [(AUTO_SET, "From"), (super::ifc_mount::PLACE_SET, "Host"), (super::ifc_mep::MEP_SET, "Host"), (super::ifc_joint::JOINT_SET, "Of"), (super::ifc_joint::JOINT_SET, "Cuts")] {
            if let Some(v) = prop_text(m, schema, c, set, prop) {
                let mapped: Vec<String> = v.split_whitespace().map(|g| guid_map.get(g).cloned().unwrap_or_else(|| g.to_string())).collect();
                let nv = mapped.join(" ");
                if nv != v {
                    props.push((c, set.to_string(), prop.to_string(), json!(nv), Some(if prop == "Host" { "IFCLABEL" } else { "IFCTEXT" })));
                }
            }
        }
    }
    write_props(m, schema, props, t)?;
    // mounted elements: their link to the copied host
    for (o, c) in &map {
        for rel in relations_of(m, schema, *o, "IfcRelConnectsElements", "RelatedElement").unwrap_or_default() {
            let Some(h) = attr_ref(m, schema, rel, "RelatingElement") else { continue };
            if let Some(ch) = map.get(&h) {
                let how = prop_text(m, schema, *c, super::ifc_mount::PLACE_SET, "Mount").unwrap_or_default();
                let mut scratch = Touched::default();
                super::ifc_mount::tie(m, schema, *c, *ch, &how, &mut scratch)?;
            }
        }
    }
    // rooms again, when the storey had derived ones
    let derived_rooms = m.ids_of_type("IFCSPACE").iter().any(|s| {
        super::ifc_spaces::storey_of(m, schema, *s) == Some(storey) && prop_text(m, schema, *s, AUTO_SET, "Source").as_deref() == Some("spaces")
    });
    if derived_rooms {
        let sg = guid(m, schema, new_storey).unwrap_or_default();
        super::ifc_spaces::add_spaces(m, schema, &json!({"storey": sg}), t)?;
    }
    t.info.insert("storey".into(), json!(guid(m, schema, new_storey)));
    t.info.insert("guid".into(), json!(guid(m, schema, new_storey)));
    t.info.insert("elevation".into(), json!(new_elev));
    t.info.insert("copied".into(), json!(map.len()));
    t.info.insert("connections".into(), json!(connections));
    t.info.insert("systems".into(), json!(systems));
    Ok(())
}

/// The `Elevation` of a storey written as its placement now stands.
fn set_elevation_attr(m: &mut Model, schema: &Schema, s: EntityId) -> Result<(), ApiErr> {
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let e = elevation(m, s);
    if let Ok(slot) = ifc::attribute_slot(schema, "IfcBuildingStorey", "Elevation") {
        m.set_attribute(s, slot.index, IV::Real(e / k));
    }
    Ok(())
}
