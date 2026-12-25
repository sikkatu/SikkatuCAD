// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// A run between two ports finds its own way: round columns and stairs, square through walls, upright through slabs, a
// drain always down; and where there is none, what stands in it is named.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-route-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    guard
}

fn ask(req: &Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), true);
    (s, serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")))
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(&req);
    assert_eq!(s, 200, "{req} -> {v}");
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

/// An edit with the validator on: it must add no validation error.
fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    let d = ok(r);
    assert_eq!(d["validate"]["new_errors"], 0, "{action}: new validation errors: {d}");
    d
}

fn new_model() -> u64 {
    ok(json!({"op":"new_ifc","name":"Net","storeys":[{"name":"Level 1","elevation":0}]}))["session"].as_u64().unwrap()
}

/// An open port in the air: a small box with one port that looks along `dir`.
fn port(s: u64, at: [f64; 3], dir: [f64; 3], system: &str, flow: &str, d: f64) -> String {
    let made = edit(s, "add_element", None, json!({"class":"IfcBuildingElementProxy","name":"End","at":[at[0] - 0.1 * dir[0], at[1] - 0.1 * dir[1], at[2] - 0.05 - 0.1 * dir[2]],"shape":{"box":{"size":[0.1,0.1,0.1]}},"system":false,
        "ports":[{"name":"P","at":[0.1 * dir[0], 0.1 * dir[1], 0.05 + 0.1 * dir[2]],"dir":dir,"flow":flow,"kind":"PIPE","system":system,"diameter":d}]}));
    ok(json!({"op":"ports","session":s,"guid":made["guid"]}))["ports"][0]["guid"].as_str().unwrap().to_string()
}

fn water(s: u64, a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])) -> [String; 2] {
    [port(s, a.0, a.1, "DOMESTICCOLDWATER", "SOURCE", 0.022), port(s, b.0, b.1, "DOMESTICCOLDWATER", "SINK", 0.022)]
}

fn lay(s: u64, preset: &str, ends: &[String; 2], more: Value) -> Value {
    let mut p = json!({"preset": preset, "from": ends[0], "to": ends[1]});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    edit(s, "add_run", None, p)
}

fn clashes(s: u64) -> i64 {
    ok(json!({"op":"clash","session":s,"moves":false}))["total"].as_i64().unwrap()
}

const D22: fn() -> Value = || json!({"profile": {"circle": 0.022}});
const E: [f64; 3] = [1.0, 0.0, 0.0];
const W: [f64; 3] = [-1.0, 0.0, 0.0];

#[test]
fn a_run_goes_round_a_column_and_straight_where_nothing_stands() {
    let _g = setup();
    let s = new_model();
    let ends = water(s, ([0.0, 0.0, 1.0], E), ([4.0, 0.0, 1.0], W));
    // nothing in the way: one straight piece, and no search
    let d = lay(s, "run_cold_water", &ends, D22());
    assert!(d["route"].is_null() && d["segments"] == 1, "{d}");
    ok(json!({"op":"undo","session":s}));
    edit(s, "add_column", None, json!({"at":[2,0],"width":0.4,"depth":0.4,"height":3.0}));
    let straight = lay(s, "run_cold_water", &ends, json!({"route": "straight", "profile": {"circle": 0.022}}));
    assert!(straight["route"].is_null());
    assert_eq!(clashes(s), 1, "the straight way runs into the column");
    ok(json!({"op":"undo","session":s}));
    let d = lay(s, "run_cold_water", &ends, D22());
    assert_eq!(d["route"]["through"], json!([]), "{d}");
    assert!(d["bends_without_room"].is_null(), "{d}");
    let long = d["length"].as_f64().unwrap();
    assert!((4.4..4.6).contains(&long), "round 0.4 m of a column and no further: {long}");
    assert_eq!(clashes(s), 0);
    assert_eq!(ok(json!({"op":"mep_check","session":s}))["errors"], 0);
}

#[test]
fn a_wall_is_passed_square_and_gets_its_opening() {
    let _g = setup();
    let s = new_model();
    // a wall across the way at 30 degrees to the axes of the world, the ports square to it
    let (sn, c) = (30f64).to_radians().sin_cos();
    let p = |x: f64, y: f64, z: f64| [x * c - y * sn, x * sn + y * c, z];
    let (a, b) = (p(-2.0, 0.0, 0.0), p(-2.0, 6.0, 0.0));
    edit(s, "add_wall", None, json!({"start":[a[0],a[1]],"end":[b[0],b[1]],"thickness":0.2,"height":3.0}));
    let ends = water(s, (p(-4.0, 1.0, 1.0), p(1.0, 0.0, 0.0)), (p(0.0, 4.0, 1.5), p(-1.0, 0.0, 0.0)));
    let d = lay(s, "run_cold_water", &ends, D22());
    assert_eq!(d["route"]["through"].as_array().unwrap().len(), 1, "{d}");
    assert_eq!(d["route"]["through"][0]["class"], "IfcWall");
    let made = edit(s, "add_penetrations", None, json!({}));
    assert_eq!(made["openings"], 1, "{made}");
    let pens = ok(json!({"op":"penetrations","session":s}));
    assert!(pens["penetrations"][0]["angle"].as_f64().unwrap() < 0.1, "{pens}");
    assert_eq!(clashes(s), 0);
}

#[test]
fn a_drain_only_goes_down() {
    let _g = setup();
    let s = new_model();
    let drain = |s: u64, z: f64| [port(s, [0.0, 0.0, 1.0], E, "SEWAGE", "SOURCE", 0.11), port(s, [4.0, 2.0, z], [0.0, -1.0, 0.0], "SEWAGE", "SINK", 0.11)];
    edit(s, "add_column", None, json!({"at":[2,0],"width":0.4,"depth":0.4,"height":3.0}));
    let ends = drain(s, 0.2);
    let d = lay(s, "run_sewer_110", &ends, json!({}));
    let path: Vec<Vec<f64>> = serde_json::from_value(d["path"].clone()).unwrap();
    assert!(path.windows(2).all(|w| w[1][2] <= w[0][2] + 1e-9), "{path:?}");
    let c = ok(json!({"op":"mep_check","session":s}));
    for kind in ["runs_uphill", "slope_too_small", "bend_too_tight", "piece_too_short", "gap"] {
        assert!(c["counts"][kind].is_null(), "{kind}: {}", c["counts"]);
    }
    assert_eq!(clashes(s), 0);
    // 5 cm of fall do not carry a drain of 110 mm six metres at 2 %
    let s = new_model();
    let ends = drain(s, 0.95);
    let (_, r) = ask(&json!({"op":"edit","session":s,"action":"add_run","params":{"preset":"run_sewer_110","from":ends[0],"to":ends[1],"route":"short"}}));
    assert_eq!((&r["error"]["reason"], &r["error"]["details"]["why"]), (&json!("no_route"), &json!("height")), "{r}");
}

#[test]
fn what_shuts_the_way_is_named_and_the_ways_differ() {
    let _g = setup();
    let s = new_model();
    // a plate larger than anything the way may go round
    let plate = edit(s, "add_element", None, json!({"class":"IfcPlate","name":"Shield","at":[2,0,-8],"shape":{"box":{"size":[0.05,20,20]}}}))["guid"].clone();
    let ends = water(s, ([0.0, 0.0, 1.0], E), ([4.0, 0.0, 1.0], W));
    let (_, r) = ask(&json!({"op":"find_route","session":s,"from":ends[0],"to":ends[1],"preset":"run_cold_water"}));
    assert_eq!(r["error"]["details"]["blocked_by"][0]["guid"], plate, "{r}");
    assert!(r["error"]["msg"].as_str().unwrap().contains("Shield"), "{r}");
    edit(s, "delete", plate.as_str(), json!({}));

    // two columns in a row and a wall beside them: three ways, each better than the others in its own way
    for x in [1.2, 2.8] {
        edit(s, "add_column", None, json!({"at":[x, if x < 2.0 { 0.0 } else { 0.35 }],"width":0.4,"depth":0.4,"height":3.0}));
    }
    edit(s, "add_wall", None, json!({"start":[-1,-1.2],"end":[5,-1.2],"thickness":0.2,"height":3.0}));
    let found = ok(json!({"op":"find_route","session":s,"from":ends[0],"to":ends[1],"preset":"run_cold_water","profile":{"circle":0.022}}));
    let routes = found["routes"].as_array().unwrap();
    assert!((1..=3).contains(&routes.len()), "{found}");
    let of = |k: &str| routes.iter().find(|r| r["kind"] == k).unwrap_or(&routes[0]);
    let (short, few) = (of("short"), of("few_bends"));
    assert!(short["length"].as_f64().unwrap() <= few["length"].as_f64().unwrap() + 1e-6);
    assert!(few["bends"].as_u64().unwrap() <= short["bends"].as_u64().unwrap());
    // the one that a person chooses is the one that is laid
    for r in routes {
        let d = lay(s, "run_cold_water", &ends, json!({"path": r["path"].as_array().unwrap()[1..r["path"].as_array().unwrap().len() - 1], "as_given": true, "profile": {"circle": 0.022}}));
        assert!((d["length"].as_f64().unwrap() - r["length"].as_f64().unwrap()).abs() < 0.15, "{d}");
        assert_eq!(clashes(s), 0, "{r}");
        ok(json!({"op":"undo","session":s}));
    }
}
