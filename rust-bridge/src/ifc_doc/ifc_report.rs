// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C14.6: `quick_report {guid}` — the numbers of one element at a touch ("Сведения"): a wall (length,
//! thickness, height, area of a side without and with its openings, volume, layers, openings), a room (area,
//! perimeter, height, volume, walls), a slab (area, perimeter, thickness, volume), a segment of a run (its length and
//! size, and the run it belongs to: how many elements, how long by class, its systems). Lengths in metres, areas in
//! m², volumes in m³; the volume is the one of the body's mesh (closed meshes only: an open one gives none).
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{guid, is_a};
use super::ifc_mep::{attr, name_of, op_trace, port_info, ports_of, prop_real, systems_of};
use super::ifc_penetration::{bodies, prop_text, AUTO_SET};
use super::ifc_walls::{axis_of, layers, walls_of, WALL_SET};
use super::*;

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// The volume of a closed mesh (m³); `None` when it is not closed enough to tell.
fn mesh_volume(tris: &[[[f64; 3]; 3]]) -> Option<f64> {
    if tris.len() < 4 {
        return None;
    }
    let v: f64 = tris
        .iter()
        .map(|[a, b, c]| a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]))
        .sum::<f64>()
        / 6.0;
    (v.is_finite() && v.abs() > 1e-9).then_some(v.abs())
}

/// The area of the faces looking up (m²): the plan area of a slab or a room.
fn up_area(tris: &[[[f64; 3]; 3]], top: f64) -> f64 {
    tris.iter()
        .filter(|t| t.iter().all(|p| (p[2] - top).abs() < 0.01))
        .map(|[a, b, c]| (((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0).abs())
        .sum()
}

/// The perimeter of the top faces: edges of top triangles used once.
fn up_perimeter(tris: &[[[f64; 3]; 3]], top: f64) -> f64 {
    use std::collections::HashMap;
    let key = |p: &[f64; 3]| ((p[0] * 1000.0).round() as i64, (p[1] * 1000.0).round() as i64);
    let mut edges: HashMap<((i64, i64), (i64, i64)), (usize, f64)> = HashMap::new();
    for t in tris.iter().filter(|t| t.iter().all(|p| (p[2] - top).abs() < 0.01)) {
        for i in 0..3 {
            let (a, b) = (key(&t[i]), key(&t[(i + 1) % 3]));
            if a == b {
                continue;
            }
            let k = if a < b { (a, b) } else { (b, a) };
            let l = ((t[i][0] - t[(i + 1) % 3][0]).powi(2) + (t[i][1] - t[(i + 1) % 3][1]).powi(2)).sqrt();
            edges.entry(k).or_insert((0, l)).0 += 1;
        }
    }
    edges.values().filter(|(n, _)| *n == 1).map(|(_, l)| l).sum()
}

pub(super) fn op_quick_report(m: &Model, schema: &Schema, id: EntityId) -> Result<J, ApiErr> {
    let class = m.get(id).and_then(|e| schema.entity(&e.type_name).map(|d| d.name.clone())).unwrap_or_default();
    let mut out = json!({
        "guid": guid(m, schema, id),
        "class": class,
        "name": name_of(m, schema, id),
        "storey": super::ifc_spaces::storey_of(m, schema, id).and_then(|s| name_of(m, schema, s)),
    });
    let body = bodies(m, &[id], true).into_iter().next();
    let volume = body.as_ref().and_then(|b| mesh_volume(&b.tris));
    if is_a(m, schema, id, "IfcWall") {
        out["kind"] = json!("wall");
        let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
        let (len, t, h) = match (axis_of(m, schema, id), prop_real(m, schema, id, WALL_SET, "Thickness")) {
            (Some((a, b)), Some(t)) => (
                ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt(),
                t * k,
                prop_real(m, schema, id, WALL_SET, "Height").map(|h| h * k).unwrap_or_else(|| body.as_ref().map_or(0.0, |b| b.hi[2] - b.lo[2])),
            ),
            _ => {
                let w = walls_of(m, schema, None, false).into_iter().find(|w| w.id == id);
                match w {
                    Some(w) => (w.len(), w.t, w.z1 - w.z0),
                    None => return Err(err("not_supported_for_format", "this wall has no body to measure")),
                }
            }
        };
        let openings = ifc::openings_of(m, schema, id).unwrap_or_default();
        let mut holes = 0.0;
        for o in bodies(m, &openings, false) {
            // the two largest extents of the opening's box are its face
            let mut e = [o.extent(0), o.extent(1), o.extent(2)];
            e.sort_by(|a, b| b.total_cmp(a));
            holes += e[0] * e[1];
        }
        let gross = len * h;
        out["length"] = json!(r3(len));
        out["thickness"] = json!(r3(t));
        out["height"] = json!(r3(h));
        out["area_gross"] = json!(r3(gross));
        out["area_net"] = json!(r3((gross - holes).max(0.0)));
        out["openings"] = json!(openings.len());
        if let Some(j) = prop_text(m, schema, id, WALL_SET, "Justify") {
            out["justify"] = json!(j);
        }
        if let Some(l) = layers(m, schema, id) {
            out["layers"] = J::Array(l.iter().map(|x| json!({"material": x.material, "thickness": (x.thickness * 1e5).round() / 1e5, "ventilated": x.ventilated})).collect());
            let sum: f64 = l.iter().map(|x| x.thickness).sum();
            out["layers_thickness"] = json!(r3(sum));
        }
    } else if is_a(m, schema, id, "IfcSpace") {
        out["kind"] = json!("space");
        out["long_name"] = json!(attr(m, schema, id, "LongName").and_then(|v| v.as_text()));
        if let Some(b) = &body {
            out["area"] = json!(r3(up_area(&b.tris, b.hi[2])));
            out["perimeter"] = json!(r3(up_perimeter(&b.tris, b.hi[2])));
            out["height"] = json!(r3(b.hi[2] - b.lo[2]));
        }
        if let Some(from) = prop_text(m, schema, id, AUTO_SET, "From") {
            out["walls"] = json!(from.split_whitespace().collect::<Vec<_>>());
            out["derived"] = json!(prop_text(m, schema, id, AUTO_SET, "Source"));
        }
    } else if is_a(m, schema, id, "IfcSlab") {
        out["kind"] = json!("slab");
        if let Some(b) = &body {
            let area = up_area(&b.tris, b.hi[2]);
            out["area"] = json!(r3(area));
            out["perimeter"] = json!(r3(up_perimeter(&b.tris, b.hi[2])));
            out["thickness"] = json!(r3(match volume {
                Some(v) if area > 1e-6 => v / area,
                _ => b.extent(b.thin_axis()),
            }));
        }
    } else if class.ends_with("Segment") || class.ends_with("Fitting") {
        out["kind"] = json!("run");
        let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
        let ports: Vec<_> = ports_of(m, schema, id).into_iter().map(|p| port_info(m, schema, &units, p)).collect();
        if class.ends_with("Segment") && ports.len() == 2 {
            let (a, b) = (ports[0].at, ports[1].at);
            out["length"] = json!(r3(((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()));
        }
        if let Some(d) = ports.iter().find_map(|p| p.diameter) {
            out["diameter"] = json!(r3(d));
        }
        out["systems"] = json!(systems_of(m, schema, id).into_iter().filter_map(|s| name_of(m, schema, s).or_else(|| guid(m, schema, s))).collect::<Vec<_>>());
        let run = op_trace(m, schema, id, 5000)?;
        let total: f64 = run["length_by_class"].as_object().map(|o| o.values().filter_map(|v| v.as_f64()).sum()).unwrap_or(0.0);
        out["run"] = json!({
            "elements": run["total"],
            "length": r3(total),
            "length_by_class": run["length_by_class"],
            "open_ends": run["open_ports"].as_array().map_or(0, |a| a.len()),
            "truncated": run["truncated"],
        });
    } else {
        out["kind"] = json!("other");
        if let Some(b) = &body {
            out["size"] = json!([r3(b.hi[0] - b.lo[0]), r3(b.hi[1] - b.lo[1]), r3(b.hi[2] - b.lo[2])]);
        }
    }
    if let Some(v) = volume {
        if out.get("volume").is_none() {
            out["volume"] = json!(r3(v));
        }
    }
    Ok(out)
}
