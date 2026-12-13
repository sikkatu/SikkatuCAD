// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The walls as the factory of the panels sees them: each wall flat, seen from the right of its axis (the outside of
//! an outer wall, whose axis runs counter-clockwise), along its axis from the start of the axis and up from the
//! floor of its storey, in millimetres.
//!
//!  - read `wall_elevations {walls?, storey?, all?, lang?}`: per wall its outline, the openings of its doors and
//!    windows and the openings of runs with their sleeves (the rows of `penetration_table`). Without `walls`: the
//!    walls that have an opening (`all: true`: every wall);
//!  - read `wall_sheets {walls?, storey?, all?, lang?}`: the same as a DXF drawing (`text`), one sheet per wall: the
//!    elevation, dimensions from the start of the wall and from the floor, marks of the openings and sleeves and the
//!    table of them (see `wall_sheet` of the crate).

use std::collections::HashMap;

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{guid, is_a};
use super::ifc_mep::name_of;
use super::ifc_penetration::{bodies, container_of, ids_of, op_table, prop_text, AUTO_SET};
use super::*;
use crate::refusal::Refusal;

/// The walls a request names (`walls`: GlobalIds) or all of them, of the storey asked for.
fn walls_of(m: &Model, schema: &Schema, v: &J) -> Result<Vec<EntityId>, ApiErr> {
    let all = ids_of(m, schema, "IfcWall");
    let mut out = match v.get("walls").and_then(|x| x.as_array()) {
        Some(list) => {
            let mut ids = Vec::new();
            for g in list {
                let g = g.as_str().ok_or_else(|| ApiErr::from(Refusal::bad("param_bad_value", "\"walls\" is a list of GlobalIds").param("walls")))?;
                let id = super::ifc_edit::find_guid(m, g)?;
                if !is_a(m, schema, id, "IfcWall") {
                    return Err(Refusal::bad("param_bad_value", format!("{g} is not a wall")).param("walls").into());
                }
                ids.push(id);
            }
            ids
        }
        None => all,
    };
    if let Some(want) = v.get("storey").and_then(|x| x.as_str()) {
        out.retain(|w| {
            container_of(m, schema, *w).is_some_and(|s| name_of(m, schema, s).as_deref() == Some(want) || guid(m, schema, s).as_deref() == Some(want))
        });
    }
    Ok(out)
}

/// `wall_elevations`.
pub(super) fn op_elevations(m: &Model, schema: &Schema, v: &J) -> Result<J, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let lang = v.get("lang").and_then(|x| x.as_str()).unwrap_or("en");
    let walls = walls_of(m, schema, v)?;
    let every = v.get("all").and_then(|x| x.as_bool()).unwrap_or(false) || v.get("walls").is_some();
    // the openings of runs, by wall
    let mut q = json!({"lang": lang});
    if let Some(s) = v.get("storey") {
        q["storey"] = s.clone();
    }
    let table = op_table(m, schema, &q)?;
    let mut runs: HashMap<String, Vec<J>> = HashMap::new();
    for r in table["rows"].as_array().into_iter().flatten() {
        if let Some(w) = r["wall"].as_str() {
            runs.entry(w.to_string()).or_default().push(r.clone());
        }
    }
    let mm = |x: f64| (x * 10000.0).round() / 10.0;
    let mut out = Vec::new();
    for w in walls {
        let Some(hb) = bodies(m, &[w], false).into_iter().next() else { continue };
        let g = guid(m, schema, w).unwrap_or_default();
        let start = super::ifc_walls::axis_of(m, schema, w).map(|(a, _)| a[0]).unwrap_or(hb.local_lo[0]);
        let storey = container_of(m, schema, w);
        let floor = storey.and_then(|s| ifc::product_world_transform(m, &units, s).ok()).map(|t| t.origin[2]).unwrap_or(0.0);
        let thin = hb.thin_axis();
        let mut doors = Vec::new();
        for o in ifc::openings_of(m, schema, w).unwrap_or_default() {
            if prop_text(m, schema, o, AUTO_SET, "Source").as_deref() == Some("penetration") {
                continue;
            }
            let Some(ob) = bodies(m, &[o], true).into_iter().next() else { continue };
            let (mut x0, mut x1, mut z0, mut z1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            for t in &ob.tris {
                for p in t {
                    let l = hb.local(*p);
                    x0 = x0.min(l[0]);
                    x1 = x1.max(l[0]);
                    z0 = z0.min(p[2]);
                    z1 = z1.max(p[2]);
                }
            }
            if !x0.is_finite() {
                continue;
            }
            // the opening may run past the faces of the wall; its size is what it cuts of the wall
            let (lo, hi) = (hb.local_lo[0], hb.local_hi[0]);
            let (x0, x1) = (x0.max(lo), x1.min(hi));
            let (z0, z1) = (z0.max(hb.lo[2]), z1.min(hb.hi[2]));
            let fill = ifc::fillings_of(m, schema, o).unwrap_or_default().into_iter().next();
            let kind = match fill {
                Some(f) if is_a(m, schema, f, "IfcDoor") => "door",
                Some(f) if is_a(m, schema, f, "IfcWindow") => "window",
                _ => "opening",
            };
            doors.push(json!({
                "guid": guid(m, schema, o),
                "kind": kind,
                "filling": fill.and_then(|f| guid(m, schema, f)),
                "name": fill.and_then(|f| name_of(m, schema, f)),
                "x0": mm(x0 - start), "x1": mm(x1 - start), "z0": mm(z0 - floor), "z1": mm(z1 - floor),
            }));
        }
        doors.sort_by(|a, b| a["x0"].as_f64().unwrap_or(0.0).total_cmp(&b["x0"].as_f64().unwrap_or(0.0)));
        let mep = runs.remove(&g).unwrap_or_default();
        if !every && doors.is_empty() && mep.is_empty() {
            continue;
        }
        out.push(json!({
            "guid": g,
            "name": name_of(m, schema, w),
            "storey": storey.and_then(|s| name_of(m, schema, s)),
            "external": super::ifc_penetration::attr_bool_prop(m, schema, w, "Pset_WallCommon", "IsExternal"),
            "x0": mm(hb.local_lo[0] - start),
            "x1": mm(hb.local_hi[0] - start),
            "z0": mm(hb.lo[2] - floor),
            "z1": mm(hb.hi[2] - floor),
            "length": mm(hb.extent(0)),
            "thickness": mm(hb.extent(thin)),
            "openings": doors,
            "runs": mep,
        }));
    }
    Ok(json!({"walls": out, "total": out.len(), "units": "mm"}))
}

/// `wall_sheets`.
pub(super) fn op_sheets(m: &Model, schema: &Schema, v: &J) -> Result<J, ApiErr> {
    let data = op_elevations(m, schema, v)?;
    let lang = v.get("lang").and_then(|x| x.as_str()).unwrap_or("en");
    if data["total"].as_u64() == Some(0) {
        return Err(Refusal::bad("nothing_to_draw", "no wall has an opening; all: true draws every wall").param("all").into());
    }
    let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("");
    let (text, marks) = crate::wall_sheet::dxf(&data, lang, title).map_err(|e| err("internal", e))?;
    Ok(json!({"format": "dxf", "text": text, "sheets": data["total"], "marks": marks}))
}
