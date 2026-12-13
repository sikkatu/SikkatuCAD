// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The standard property sets and quantity sets of IFC: the sets of an element, and what SikkatuCAD writes into them by
// itself (nominal sizes of runs and ports, base quantities of walls, slabs and rooms, external walls).
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-standard-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    guard
}

fn ok(req: Value) -> Value {
    let (s, b) = call(&req.to_string(), true);
    let v: Value = serde_json::from_str(&b).unwrap();
    assert_eq!(s, 200, "{req} -> {v}");
    v["data"].clone()
}

fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    let d = ok(r);
    assert_eq!(d["validate"]["new_errors"], 0, "{action}: {d}");
    d
}

fn model() -> u64 {
    ok(json!({"op":"new_ifc","name":"Standard","storeys":[{"name":"Level 1","elevation":0.0}]}))["session"].as_u64().unwrap()
}

/// A property of a standard set of an element: its value as `get` shows it.
fn prop(s: u64, g: &str, set: &str, name: &str) -> Value {
    let d = ok(json!({"op":"get","session":s,"guid":g}));
    d["property_sets"].as_array().into_iter().flatten().filter(|p| p["name"] == set)
        .flat_map(|p| p["properties"].as_array().cloned().unwrap_or_default())
        .find(|p| p["name"] == name).map(|p| p["value"].clone()).unwrap_or(Value::Null)
}

fn quantity(s: u64, g: &str, set: &str, name: &str) -> Option<f64> {
    let d = ok(json!({"op":"get","session":s,"guid":g}));
    d["quantity_sets"].as_array().into_iter().flatten().filter(|q| q["name"] == set)
        .flat_map(|q| q["quantities"].as_array().cloned().unwrap_or_default())
        .find(|q| q["name"] == name).and_then(|q| q["value"].as_f64())
}

fn near(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-6)
}

#[test]
fn the_sets_of_an_element_are_listed_with_their_properties() {
    let _g = setup();
    let s = model();
    let w = edit(s, "add_wall", None, json!({"start":[0,0],"end":[4,0],"thickness":0.2,"height":3}))["guid"].as_str().unwrap().to_string();
    let d = ok(json!({"op":"standard_sets","session":s,"guid":w}));
    assert_eq!(d["edition"], "IFC4");
    let sets = d["sets"].as_array().unwrap();
    let common = sets.iter().find(|x| x["name"] == "Pset_WallCommon").expect("Pset_WallCommon");
    let status = common["properties"].as_array().unwrap().iter().find(|p| p["name"] == "Status").unwrap();
    assert_eq!(status["kind"], "enumerated");
    assert!(status["values"].as_array().unwrap().iter().any(|v| v == "NEW"));
    assert!(sets.iter().any(|x| x["name"] == "Qto_WallBaseQuantities"));
    assert!(!sets.iter().any(|x| x["name"] == "Pset_DoorCommon"), "not for a wall");
}

#[test]
fn walls_slabs_and_rooms_get_their_base_quantities_and_outer_walls_are_external() {
    let _g = setup();
    let s = model();
    let mut walls = Vec::new();
    for (a, b) in [([0.0, 0.0], [6.0, 0.0]), ([6.0, 0.0], [6.0, 4.0]), ([6.0, 4.0], [0.0, 4.0]), ([0.0, 4.0], [0.0, 0.0])] {
        walls.push(edit(s, "add_wall", None, json!({"start":a,"end":b,"thickness":0.2,"height":3}))["guid"].as_str().unwrap().to_string());
    }
    let p = edit(s, "add_wall", None, json!({"start":[3,0],"end":[3,4],"thickness":0.1,"height":3}))["guid"].as_str().unwrap().to_string();
    assert!(near(quantity(s, &walls[0], "Qto_WallBaseQuantities", "Length"), 6.0));
    assert!(near(quantity(s, &walls[0], "Qto_WallBaseQuantities", "Width"), 0.2));
    assert!(near(quantity(s, &walls[0], "Qto_WallBaseQuantities", "GrossSideArea"), 18.0));
    // the partition stops at the faces: its body is 3.8 long
    assert!(near(quantity(s, &p, "Qto_WallBaseQuantities", "NetVolume"), 3.8 * 0.1 * 3.0), "{:?}", quantity(s, &p, "Qto_WallBaseQuantities", "NetVolume"));
    let slab = edit(s, "add_slab", None, json!({"points":[[0,0],[5,0],[5,4],[0,4]],"thickness":0.2,"z":-0.2}))["guid"].as_str().unwrap().to_string();
    assert!(near(quantity(s, &slab, "Qto_SlabBaseQuantities", "GrossArea"), 20.0));
    assert!(near(quantity(s, &slab, "Qto_SlabBaseQuantities", "Width"), 0.2));
    let rooms = edit(s, "add_spaces", None, json!({"storey":"Level 1"}));
    let room = rooms["spaces"][0].as_str().unwrap().to_string();
    let area = quantity(s, &room, "Qto_SpaceBaseQuantities", "NetFloorArea").unwrap();
    assert!((area - 2.85 * 3.8).abs() < 0.01 || (area - 2.75 * 3.8).abs() < 0.01, "{area}");
    assert!(quantity(s, &room, "Qto_SpaceBaseQuantities", "NetVolume").is_some());
    // the ring is outside, the partition inside
    assert_eq!(prop(s, &walls[0], "Pset_WallCommon", "IsExternal")["value"], true);
    assert_eq!(prop(s, &p, "Pset_WallCommon", "IsExternal")["value"], false);
    // moving a wall writes its quantities again
    edit(s, "move", Some(&p), json!({"dx":0.5}));
    assert!(near(quantity(s, &p, "Qto_WallBaseQuantities", "NetVolume"), 3.8 * 0.1 * 3.0));
}

#[test]
fn runs_and_ports_carry_the_standard_nominal_diameter() {
    let _g = setup();
    let s = model();
    let run = edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[0,0,1],[3,0,1]],"profile":{"circle":0.05}}));
    let seg = run["guid"].as_str().unwrap().to_string();
    let v = prop(s, &seg, "Pset_PipeSegmentTypeCommon", "NominalDiameter");
    assert!(v["value"].as_f64().is_some_and(|d| (d - 0.05).abs() < 1e-9), "{v}");
    let ports = ok(json!({"op":"ports","session":s,"guid":seg}));
    let port = ports["ports"][0]["guid"].as_str().unwrap().to_string();
    let v = prop(s, &port, "Pset_DistributionPortTypePipe", "NominalDiameter");
    assert!(v["value"].as_f64().is_some_and(|d| (d - 0.05).abs() < 1e-9), "{v}");
}
