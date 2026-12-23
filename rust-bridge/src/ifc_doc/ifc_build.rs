// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C18.8: `build {payload, replace?}`, the whole model in one request, built by the ordinary actions one after the
//! other in one step of the history; an item that fails is taken back alone and named in `defects` (the batch is not
//! atomic). The payload:
//!
//! ```json
//! {"storeys": [{"name", "elevation", "height"?}],
//!  "walls":   [{"id"?, "storey", "start", "end", "thickness"?, "height"?, "layers"? | "type"?, "justify"?, "name"?}],
//!  "openings":[{"wall", "kind": "door" | "window" | "opening", "along", "width", "height", "sill"?, "door"?}],
//!  "rooms":   [{"storey", "point": [x, y], "name"}],
//!  "slabs":   [{"storey", "room"? (a name of `rooms`) | "points"?, "outline"?, "thickness"?, "at"?}],
//!  "stairs":  [{"storey", "start", "end", "layout"?, "turn"?, "norms"?, "width"?}],
//!  "elements":[{"preset", "storey", "at", "rotation"?, "mount"?, "host"? (a wall's id)}],
//!  "runs":    [{"preset", "storey"?, "path", "profile"?, "wall"? (a wall's id)}]}
//! ```
//!
//! The reply: `written` (by class), `defaults` (what the core filled in), `corrected` (what it moved: a wall's end
//! onto its neighbour), `warnings`, `defects` (what was not built, with the `reason` of its refusal) and `checks`
//! (`model_check` and `mep_check` counts). What was built carries `SKT_Auto.Source = build` (and `BuildId` when the
//! item has an `id`); `replace: true` deletes the earlier build first.

use std::collections::{BTreeMap, HashMap};

use ifc::{Inverse, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{find_guid, guid, is_a, Touched};
use super::ifc_mep::write_props;
use super::ifc_penetration::{prop_text, AUTO_SET};
use super::*;
use crate::refusal::Refusal;

struct Report {
    written: BTreeMap<String, usize>,
    defaults: Vec<J>,
    corrected: Vec<J>,
    warnings: Vec<J>,
    defects: Vec<J>,
}

fn list<'a>(payload: &'a J, key: &str) -> Vec<&'a J> {
    payload.get(key).and_then(|x| x.as_array()).map(|a| a.iter().collect()).unwrap_or_default()
}

/// One action of the build: done, or taken back and named as a defect.
fn step(m: &mut Model, schema: &'static Schema, rep: &mut Report, t: &mut Touched, what: &str, index: usize, action: &str, target: Option<&str>, params: J) -> Option<Touched> {
    let mut e = json!({"action": action, "params": params});
    if let Some(g) = target {
        e["target"] = json!(g);
    }
    let (res, inv) = Inverse::record(m, |m| super::ifc_edit::apply_one_pub(m, schema, &e));
    match res {
        Ok(tt) => {
            for g in &tt.created {
                if let Ok(id) = find_guid(m, g) {
                    if is_a(m, schema, id, "IfcElement") || is_a(m, schema, id, "IfcSpatialStructureElement") {
                        let class = m.get(id).and_then(|x| schema.entity(&x.type_name)).map(|d| d.name.clone()).unwrap_or_default();
                        *rep.written.entry(class).or_default() += 1;
                    }
                }
            }
            if let Some(w) = tt.info.get("warnings") {
                rep.warnings.push(json!({"item": what, "index": index, "warnings": w}));
            }
            t.created.extend(tt.created.iter().cloned());
            for g in &tt.changed {
                if !t.changed.contains(g) {
                    t.changed.push(g.clone());
                }
            }
            t.deleted.extend(tt.deleted.iter().cloned());
            Some(tt)
        }
        Err(cause) => {
            let _ = inv.apply(m);
            let mut d = crate::refusal::error_json(&cause.0, &cause.1);
            d["item"] = json!(what);
            d["index"] = json!(index);
            rep.defects.push(d);
            None
        }
    }
}

fn mark(m: &mut Model, schema: &'static Schema, guids: &[String], id: Option<&str>, t: &mut Touched) -> Result<(), ApiErr> {
    let mut props = Vec::new();
    for g in guids {
        let Ok(e) = find_guid(m, g) else { continue };
        props.push((e, AUTO_SET.to_string(), "Source".to_string(), json!("build"), Some("IFCLABEL")));
        if let Some(i) = id {
            props.push((e, AUTO_SET.to_string(), "BuildId".to_string(), json!(i), Some("IFCLABEL")));
        }
    }
    write_props(m, schema, props, t)
}

fn main_guid(tt: &Touched) -> Vec<String> {
    if let Some(list) = tt.info.get("elements").and_then(|x| x.as_array()) {
        return list.iter().filter_map(|g| g.as_str().map(str::to_string)).collect();
    }
    tt.info.get("guid").and_then(|g| g.as_str()).map(|g| vec![g.to_string()]).unwrap_or_default()
}

pub(super) fn build(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let payload = p.get("payload").filter(|x| x.is_object()).ok_or_else(|| ApiErr::from(Refusal::bad("param_missing", "\"payload\" is the model as JSON (storeys, walls, openings, rooms, slabs, stairs, elements, runs)").param("payload")))?;
    let mut rep = Report { written: BTreeMap::new(), defaults: Vec::new(), corrected: Vec::new(), warnings: Vec::new(), defects: Vec::new() };
    // replace: the earlier build goes
    if p.get("replace").and_then(|x| x.as_bool()).unwrap_or(false) {
        let old: Vec<String> = m
            .ids_of_type("IFCROOT")
            .iter()
            .copied()
            .chain(super::ifc_penetration::ids_of(m, schema, "IfcElement"))
            .filter(|id| prop_text(m, schema, *id, AUTO_SET, "Source").as_deref() == Some("build"))
            .filter_map(|id| guid(m, schema, id))
            .collect();
        let mut gone = 0;
        for g in old {
            if find_guid(m, &g).is_ok() && step(m, schema, &mut rep, t, "replace", gone, "delete", Some(&g), json!({})).is_some() {
                gone += 1;
            }
        }
        t.info.insert("replaced".into(), json!(gone));
    }
    // storeys: by name, the ones the model has are taken
    let mut storey: HashMap<String, String> = HashMap::new();
    let mut heights: HashMap<String, f64> = HashMap::new();
    let have = super::ifc_mep::op_storeys(m, schema).unwrap_or(json!({}));
    for s in have["storeys"].as_array().into_iter().flatten() {
        if let (Some(n), Some(g)) = (s["name"].as_str(), s["guid"].as_str()) {
            storey.insert(n.to_string(), g.to_string());
        }
    }
    for (i, s) in list(payload, "storeys").into_iter().enumerate() {
        let name = s["name"].as_str().unwrap_or("Storey").to_string();
        if let Some(h) = s["height"].as_f64() {
            heights.insert(name.clone(), h);
        }
        if storey.contains_key(&name) {
            continue;
        }
        if let Some(tt) = step(m, schema, &mut rep, t, "storeys", i, "add_storey", None, json!({"name": name, "elevation": s["elevation"].as_f64().unwrap_or(0.0)})) {
            if let Some(g) = tt.info.get("guid").and_then(|g| g.as_str()) {
                storey.insert(name, g.to_string());
            }
        }
    }
    let storey_of = |item: &J| -> Option<String> { item.get("storey").and_then(|x| x.as_str()).and_then(|n| storey.get(n).cloned().or_else(|| Some(n.to_string()))) };
    // walls
    let mut walls: HashMap<String, String> = HashMap::new();
    let mut asked: Vec<(String, [f64; 2], [f64; 2])> = Vec::new();
    for (i, w) in list(payload, "walls").into_iter().enumerate() {
        let mut q = w.clone();
        if let Some(o) = q.as_object_mut() {
            o.remove("id");
        }
        if let Some(s) = storey_of(w) {
            q["storey"] = json!(s);
        }
        if w.get("thickness").is_none() && w.get("layers").is_none() && w.get("type").is_none() {
            q["thickness"] = json!(0.2);
            rep.defaults.push(json!({"item": "walls", "index": i, "thickness": 0.2}));
        }
        if w.get("height").is_none() {
            let h = w.get("storey").and_then(|x| x.as_str()).and_then(|n| heights.get(n)).copied().unwrap_or(3.0);
            q["height"] = json!(h);
            rep.defaults.push(json!({"item": "walls", "index": i, "height": h}));
        }
        if let Some(tt) = step(m, schema, &mut rep, t, "walls", i, "add_wall", None, q) {
            let gs = main_guid(&tt);
            if let Some(g) = gs.first() {
                if let Some(id) = w.get("id").and_then(|x| x.as_str()) {
                    walls.insert(id.to_string(), g.clone());
                }
                walls.insert(format!("#{i}"), g.clone());
                let xy = |v: &J| [v[0].as_f64().unwrap_or(0.0), v[1].as_f64().unwrap_or(0.0)];
                asked.push((g.clone(), xy(&w["start"]), xy(&w["end"])));
            }
            mark(m, schema, &gs, w.get("id").and_then(|x| x.as_str()), t)?;
        }
    }
    // what the joins moved
    let now = super::ifc_walls::walls_of(m, schema, None, false);
    for (g, a, b) in &asked {
        let Ok(id) = find_guid(m, g) else { continue };
        if let Some(w) = now.iter().find(|w| w.id == id) {
            for (end, want, got) in [("start", a, w.a), ("end", b, w.b)] {
                let d = ((want[0] - got[0]).powi(2) + (want[1] - got[1]).powi(2)).sqrt();
                if d > 0.001 && d < 0.5 {
                    rep.corrected.push(json!({"wall": g, "end": end, "moved": (d * 1000.0).round() / 1000.0, "to": [got[0], got[1]]}));
                }
            }
        }
    }
    let wall_ref = |r: &J| -> Option<String> {
        match r {
            J::String(s) => walls.get(s).cloned().or_else(|| Some(s.clone())),
            J::Number(n) => n.as_u64().and_then(|i| walls.get(&format!("#{i}")).cloned()),
            _ => None,
        }
    };
    // openings
    for (i, o) in list(payload, "openings").into_iter().enumerate() {
        let Some(wg) = o.get("wall").and_then(wall_ref) else {
            rep.defects.push(json!({"item": "openings", "index": i, "reason": "wall_not_built", "msg": "the wall of the opening was not built or is not named"}));
            continue;
        };
        let kind = o["kind"].as_str().unwrap_or("window");
        let action = match kind {
            "door" => "add_door",
            "opening" => "add_opening",
            _ => "add_window",
        };
        let mut q = json!({"at": o.get("along").or_else(|| o.get("at")).cloned().unwrap_or(json!(0.0)), "width": o["width"], "height": o["height"]});
        if let Some(sv) = o.get("sill") {
            q["sill"] = sv.clone();
        } else if action == "add_window" {
            rep.defaults.push(json!({"item": "openings", "index": i, "sill": 0.9}));
        }
        if let Some(d) = o.get("door") {
            q["kind"] = d.clone();
        }
        if let Some(tt) = step(m, schema, &mut rep, t, "openings", i, action, Some(&wg), q) {
            mark(m, schema, &main_guid(&tt), o.get("id").and_then(|x| x.as_str()), t)?;
        }
    }
    // rooms: found from the walls of their storeys, then named by a point inside
    let mut rooms: HashMap<String, String> = HashMap::new();
    let room_items = list(payload, "rooms");
    let mut done_storeys = Vec::new();
    for r in &room_items {
        if let Some(s) = storey_of(r) {
            if !done_storeys.contains(&s) {
                done_storeys.push(s.clone());
                step(m, schema, &mut rep, t, "rooms", 0, "add_spaces", None, json!({"storey": s}));
            }
        }
    }
    for (i, r) in room_items.into_iter().enumerate() {
        let pt = [r["point"][0].as_f64().unwrap_or(f64::NAN), r["point"][1].as_f64().unwrap_or(f64::NAN)];
        let found = m.ids_of_type("IFCSPACE").iter().copied().find(|s| {
            let c = super::ifc_room_parts::contour(m, *s);
            c.len() >= 3 && inside(pt, &c)
        });
        match found.and_then(|s| guid(m, schema, s)) {
            Some(g) => {
                if let Some(n) = r["name"].as_str() {
                    step(m, schema, &mut rep, t, "rooms", i, "set_attr", Some(&g), json!({"name": "LongName", "value": n}));
                    rooms.insert(n.to_string(), g.clone());
                }
            }
            None => rep.defects.push(json!({"item": "rooms", "index": i, "reason": "room_not_found", "msg": format!("no room of the walls has the point {:?}", pt)})),
        }
    }
    // slabs
    for (i, s) in list(payload, "slabs").into_iter().enumerate() {
        let mut q = s.clone();
        if let Some(o) = q.as_object_mut() {
            o.remove("room");
            o.remove("id");
        }
        if let Some(st) = storey_of(s) {
            q["storey"] = json!(st);
        }
        if let Some(room) = s.get("room").and_then(|x| x.as_str()) {
            match rooms.get(room) {
                Some(g) => q["space"] = json!(g),
                None => {
                    rep.defects.push(json!({"item": "slabs", "index": i, "reason": "room_not_found", "msg": format!("no room named {room}")}));
                    continue;
                }
            }
        }
        if s.get("thickness").is_none() {
            q["thickness"] = json!(0.2);
            rep.defaults.push(json!({"item": "slabs", "index": i, "thickness": 0.2}));
        }
        if let Some(tt) = step(m, schema, &mut rep, t, "slabs", i, "add_slab", None, q) {
            mark(m, schema, &main_guid(&tt), s.get("id").and_then(|x| x.as_str()), t)?;
        }
    }
    // stairs, elements and runs: presets
    for (key, preset_default) in [("stairs", Some("stair")), ("elements", None), ("runs", None)] {
        for (i, e) in list(payload, key).into_iter().enumerate() {
            let mut q = e.clone();
            if let Some(o) = q.as_object_mut() {
                o.remove("id");
            }
            if let Some(st) = storey_of(e) {
                q["storey"] = json!(st);
            }
            if q.get("preset").is_none() {
                match preset_default {
                    Some(pd) => q["preset"] = json!(pd),
                    None => {
                        rep.defects.push(json!({"item": key, "index": i, "reason": "param_missing", "msg": "\"preset\" is an id of the palette"}));
                        continue;
                    }
                }
            }
            for k in ["host", "wall"] {
                if let Some(w) = e.get(k).and_then(wall_ref) {
                    q[k] = json!(w);
                }
            }
            if let Some(tt) = step(m, schema, &mut rep, t, key, i, "add_preset", None, q) {
                mark(m, schema, &main_guid(&tt), e.get("id").and_then(|x| x.as_str()), t)?;
            }
        }
    }
    // the checks
    let mc = super::ifc_check::op_model_check(m, schema, &json!({}), None).unwrap_or(J::Null);
    let mep = super::ifc_mep::op_mep_check(m, schema, 0.005).unwrap_or(J::Null);
    t.info.insert("written".into(), json!(rep.written));
    t.info.insert("defaults".into(), json!(rep.defaults));
    t.info.insert("corrected".into(), json!(rep.corrected));
    t.info.insert("warnings".into(), json!(rep.warnings));
    t.info.insert("defects".into(), json!(rep.defects));
    t.info.insert(
        "checks".into(),
        json!({"model_check": {"errors": mc["errors"], "warnings": mc["warnings"], "info": mc["info"], "counts": mc["counts"]},
               "mep_check": {"errors": mep["errors"], "warnings": mep["warnings"], "counts": mep["counts"]}}),
    );
    Ok(())
}

fn inside(p: [f64; 2], c: &[[f64; 2]]) -> bool {
    let mut odd = false;
    let mut j = c.len() - 1;
    for i in 0..c.len() {
        let (a, b) = (c[i], c[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
        j = i;
    }
    odd
}
