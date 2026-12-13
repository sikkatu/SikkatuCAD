// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// C12.8 directions under the finger, C12.11 bends of the system, C12.12 runs along a wall, C12.13 elements on a wall,
// under a ceiling, on top of another; C14.3 joined walls follow a wall.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-mount-test-{}", std::process::id()));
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

fn refused(req: Value, code: &str, reason: &str) -> Value {
    let (_, v) = ask(&req);
    assert_eq!(v["error"]["code"], code, "{req} -> {v}");
    assert_eq!(v["error"]["reason"], reason, "{req} -> {v}");
    v["error"].clone()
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

fn ports(s: u64, guid: &str) -> Value {
    ok(json!({"op":"ports","session":s,"guid":guid}))
}

fn mep(s: u64) -> Value {
    ok(json!({"op":"mep_check","session":s}))
}

fn wall(s: u64, a: [f64; 2], b: [f64; 2]) -> String {
    edit(s, "add_wall", None, json!({"start":a,"end":b,"thickness":0.2,"height":3.0}))["guid"].as_str().unwrap().to_string()
}

fn origin(s: u64, g: &str) -> [f64; 3] {
    let d = ok(json!({"op":"get","session":s,"guid":g}));
    let o = d["placement"]["origin"].as_array().or_else(|| d["world"]["origin"].as_array()).cloned().unwrap_or_default();
    [o.first().and_then(|x| x.as_f64()).unwrap_or(f64::NAN), o.get(1).and_then(|x| x.as_f64()).unwrap_or(f64::NAN), o.get(2).and_then(|x| x.as_f64()).unwrap_or(f64::NAN)]
}

#[test]
fn a_turn_takes_a_bend_of_the_system_or_is_refused() {
    let _g = setup();
    let s = new_model();
    // sewage: bends 15, 30, 45, 67.5, 87.5; a joint takes 2 degrees. A square corner is not a bend of the set.
    let v = refused(
        json!({"op":"edit","session":s,"action":"add_run","params":{"preset":"run_sewer_110","path":[[0,0,0.3],[2,0,0.3],[2,2,0.3]],"slope":0}}),
        "bad_args",
        "bend_angle_not_available",
    );
    let d = &v["details"];
    assert_eq!(d["nearest"], json!([67.5, 87.5]), "{v}");
    // 45 degrees is a bend of the set
    let d = edit(s, "add_run", None, json!({"preset":"run_sewer_110","path":[[0,0,0.3],[2,0,0.3],[3,1,0.3]],"slope":0}));
    assert_eq!(d["fittings"], 1, "{d}");
    // one degree: a joint, no bend
    let a = 1f64.to_radians();
    let d = edit(s, "add_run", None, json!({"preset":"run_sewer_110","path":[[0,3,0.3],[2,3,0.3],[2.0 + 2.0 * a.cos(), 3.0 + 2.0 * a.sin(), 0.3]],"slope":0}));
    assert_eq!(d["fittings"], 0, "{d}");
}

#[test]
fn the_direction_under_the_finger() {
    let _g = setup();
    let ask_dir = |q: Value| ok(json!({"op":"run_directions","from":q["from"],"dir":q["dir"],"system":"DOMESTICCOLDWATER","ray":q["ray"],"prev":q["prev"],"first":q["first"],"min_length":q.get("min_length").cloned().unwrap_or(json!(0.1))}));
    let label = |r: &Value| r["candidates"][r["winner"].as_u64().unwrap() as usize]["label"].as_str().unwrap().to_string();
    // looking down from above at a point straight ahead
    let r = ask_dir(json!({"from":[0,0,1],"dir":[1,0,0],"ray":{"origin":[3,0.05,10],"dir":[0,0,-1]}}));
    assert_eq!(label(&r), "straight", "{r}");
    // to the left: a turn of 90
    let r = ask_dir(json!({"from":[0,0,1],"dir":[1,0,0],"ray":{"origin":[0.05,3,10],"dir":[0,0,-1]}}));
    assert_eq!(label(&r), "left 90", "{r}");
    // seen from the side, above the point: up
    let r = ask_dir(json!({"from":[0,0,1],"dir":[1,0,0],"ray":{"origin":[0,-10,3],"dir":[0,1,0]}}));
    assert_eq!(label(&r), "up", "{r}");
    // the first point from a port: the port's direction only
    let r = ask_dir(json!({"from":[0,0,1],"dir":[0,1,0],"first":true,"ray":{"origin":[5,5,10],"dir":[0,0,-1]}}));
    assert_eq!(r["candidates"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(label(&r), "port");
    // the one before stays when the new one is hardly better
    // (between straight on and 45 to the left, a little nearer to the turn: less than 4 px better)
    let (c, sn) = (22.6f64.to_radians().cos(), 22.6f64.to_radians().sin());
    let r = ask_dir(json!({"from":[0,0,1],"dir":[1,0,0],"ray":{"origin":[2.0 * c, 2.0 * sn, 10],"dir":[0,0,-1]},"prev":0}));
    assert_eq!(r["winner"], 0, "{r}");
    let r = ask_dir(json!({"from":[0,0,1],"dir":[1,0,0],"ray":{"origin":[2.0 * c, 2.0 * sn, 10],"dir":[0,0,-1]}}));
    assert_eq!(label(&r), "left 45", "{r}");
    // a candidate is never shorter than the least length
    let r = ask_dir(json!({"from":[0,0,1],"dir":[1,0,0],"ray":{"origin":[0.01,0,10],"dir":[0,0,-1]},"min_length":0.3}));
    let w = &r["candidates"][r["winner"].as_u64().unwrap() as usize];
    assert!(w["length"].as_f64().unwrap() >= 0.3 - 1e-9, "{r}");
}

#[test]
fn a_run_along_a_wall_keeps_off_its_face_and_moves_with_it() {
    let _g = setup();
    let s = new_model();
    let w = wall(s, [0.0, 0.0], [5.0, 0.0]);
    // touched on the face y = 0.1: a pipe of 25 mm keeps 12.5 + 20 mm off it
    let d = edit(s, "add_run", None, json!({"preset":"run_cold_water","path":[[0.5,0.1,1.0],[4.5,0.1,1.0]],"profile":{"circle":0.025},"wall":w}));
    assert_eq!(d["along_wall"], 1, "{d}");
    let path = d["path"].as_array().unwrap();
    let y = path[0][1].as_f64().unwrap();
    assert!((y - (0.1 + 0.0125 + 0.02)).abs() < 1e-6, "{d}");
    let seg = d["elements"][0].as_str().unwrap().to_string();
    let before = origin(s, &seg);
    edit(s, "move_normal", Some(&w), json!({"by":0.3}));
    let after = origin(s, &seg);
    assert!((after[1] - before[1] - 0.3).abs() < 1e-6 && (after[0] - before[0]).abs() < 1e-6, "{before:?} {after:?}");
}

#[test]
fn a_wall_unit_hangs_on_the_wall_and_goes_with_it() {
    let _g = setup();
    let s = new_model();
    let w = wall(s, [0.0, 0.0], [5.0, 0.0]);
    let d = edit(s, "add_preset", None, json!({"preset":"vrf_wall","host":w,"at":[2.0,0.5]}));
    let unit = d["guid"].as_str().unwrap().to_string();
    assert_eq!(d["mount"], "wall", "{d}");
    assert_eq!(d["host"], json!(w));
    let o = origin(s, &unit);
    // the back of the unit on the face y = 0.1, its middle at x = 2, at the height of the preset
    let b = ok(json!({"op":"bbox","session":s,"guid":unit}))["bbox"].clone();
    let f = |i: usize| b[i].as_f64().unwrap();
    assert!((f(1) - 0.1).abs() < 1e-3, "the back on the face: {b}");
    assert!(((f(0) + f(3)) / 2.0 - 2.0).abs() < 1e-3, "the middle at the touch: {b}");
    assert!((o[2] - 2.2).abs() < 1e-6, "{o:?}");
    // a refrigerant line from the unit follows when the wall moves
    let ports = ports(s, &unit);
    let free = ports["ports"].as_array().unwrap().iter().find(|p| p["mate"].is_null()).unwrap()["guid"].as_str().unwrap().to_string();
    edit(s, "add_run", None, json!({"preset":"run_refrigerant_liquid","from":free,"path":[[2.0,2.0,2.0]],"profile":{"circle":0.0127}}));
    let mv = edit(s, "move_normal", Some(&w), json!({"by":0.2}));
    assert!(mv["mounted_followed"].as_array().unwrap().iter().any(|g| g == &json!(unit)), "{mv}");
    let o2 = origin(s, &unit);
    assert!((o2[1] - o[1] - 0.2).abs() < 1e-6, "{o:?} {o2:?}");
    assert_eq!(mep(s)["errors"], 0, "the line followed");
    // deleting the wall leaves the unit, named
    let d = edit(s, "delete", Some(&w), json!({}));
    assert!(d["orphaned_mounted"].as_array().unwrap().iter().any(|g| g == &json!(unit)), "{d}");
}

#[test]
fn walls_joined_to_a_moved_wall_follow_it() {
    let _g = setup();
    let s = new_model();
    let a = wall(s, [0.0, 0.0], [5.0, 0.0]);
    let b = wall(s, [5.0, 0.0], [5.0, 4.0]);
    let c = wall(s, [5.0, 4.0], [0.0, 4.0]);
    let d0 = wall(s, [0.0, 4.0], [0.0, 0.0]);
    let len = |g: &str| ok(json!({"op":"quick_report","session":s,"guid":g}))["length"].as_f64().unwrap();
    assert!((len(&a) - 5.0).abs() < 0.25);
    // the right wall goes 1 m out: the top and bottom walls get longer by 1 m
    let (la, lc) = (len(&a), len(&c));
    let mv = edit(s, "move", Some(&b), json!({"dx":1.0,"drag_joined":true}));
    assert_eq!(mv["joined_followed"].as_array().unwrap().len(), 2, "{mv}");
    assert!((len(&a) - la - 1.0).abs() < 1e-3 && (len(&c) - lc - 1.0).abs() < 1e-3, "{} {}", len(&a), len(&c));
    let _ = d0;
    // a window near the end of the top wall stops a move that would leave it outside
    edit(s, "add_window", Some(&c), json!({"at":0.5,"width":0.6,"height":1.0,"sill":0.9}));
    let r = ask(&json!({"op":"edit","session":s,"action":"move","target":b,"params":{"dx":-1.2,"drag_joined":true}})).1;
    assert_eq!(r["error"]["reason"], "opening_out_of_wall", "{r}");
}
