// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stage C18.5-18.7, C15.2, C13.3: the model in short, the size of every reply and replies in pages, lengths as text
// with a unit, a token that only reads; the kinds of door both ways; a palette file of the person's own.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, call_access, op_access, set_dir, API_OPS, GLOBAL_OPS, WRITE_OPS};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-api-reading-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    guard
}

fn ask(req: &Value) -> (u16, Value) {
    ask_as(req, true, false)
}

fn ask_as(req: &Value, allow_path: bool, read_only: bool) -> (u16, Value) {
    let (s, b) = call_access(&req.to_string(), allow_path, read_only);
    (s, serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")))
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(&req);
    assert_eq!(s, 200, "{req} -> {v}");
    v["data"].clone()
}

fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    ok(r)
}

fn model() -> u64 {
    ok(json!({"op":"new_ifc","name":"Reading","storeys":[{"name":"Level 1","elevation":0}]}))["session"].as_u64().unwrap()
}

#[test]
fn every_reply_says_its_size() {
    let _g = setup();
    let (s, body) = call(&json!({"op":"health"}).to_string(), false);
    assert_eq!(s, 200);
    let v: Value = serde_json::from_str(&body).unwrap();
    let data = v["data"].to_string();
    assert_eq!(v["bytes"].as_u64().unwrap() as usize, data.len(), "{body}");
}

#[test]
fn a_long_reply_comes_in_pages_and_the_pages_add_up() {
    let _g = setup();
    let s = model();
    for i in 0..40 {
        edit(s, "add_wall", None, json!({"start":[0.0, i as f64],"end":[4.0, i as f64],"thickness":0.2,"height":3.0,"name":format!("Wall {i}")}));
    }
    let whole = ok(json!({"op":"find","session":s,"selector":"IfcWall","limit":1000}));
    let n = whole["items"].as_array().unwrap().len();
    assert_eq!(n, 40);
    let mut req = json!({"op":"find","session":s,"selector":"IfcWall","limit":1000,"max_reply_bytes":1500});
    let mut seen = Vec::new();
    for _ in 0..100 {
        let (st, v) = ask(&req);
        assert_eq!(st, 200, "{v}");
        assert!(v["bytes"].as_u64().unwrap() <= 1500 + 400, "a page keeps to the limit: {}", v["bytes"]);
        let d = &v["data"];
        seen.extend(d["items"].as_array().unwrap().iter().map(|x| x["guid"].clone()));
        if d["truncated"] != true {
            break;
        }
        req = d["next"].clone();
    }
    assert_eq!(seen.len(), n, "every item once");
    let all: Vec<Value> = whole["items"].as_array().unwrap().iter().map(|x| x["guid"].clone()).collect();
    assert_eq!(seen, all, "in the same order");
    // an outside transport has the limit by default; 0 lifts it
    let (_, v) = ask_as(&json!({"op":"find","session":s,"selector":"IfcWall","limit":1000,"max_reply_bytes":0}), false, false);
    assert!(v["data"]["truncated"].is_null(), "{}", v["data"]["truncated"]);
}

#[test]
fn lengths_can_be_written_with_their_unit() {
    let _g = setup();
    let s = model();
    let d = edit(s, "add_wall", None, json!({"start":["0 мм", 0],"end":["5 м", "0"],"thickness":"200 mm","height":"2,7 м"}));
    assert!((d["length"].as_f64().unwrap() - 5.0).abs() < 1e-9, "{d}");
    let g = d["guid"].as_str().unwrap();
    let b = ok(json!({"op":"bbox","session":s,"guid":g}));
    let text = b.to_string();
    assert!(text.contains("2.7"), "the height is 2.7 m: {text}");
    let (_, v) = ask(&json!({"op":"edit","session":s,"action":"add_wall","params":{"start":[0,0],"end":[5,0],"thickness":"20 попугаев","height":3}}));
    assert_eq!(v["error"]["reason"], "param_not_length", "{v}");
    assert_eq!(v["error"]["param"], "thickness", "{v}");
    // a move by "50 см" is half a metre
    let m = edit(s, "move", Some(g), json!({"dx":"50 см"}));
    let p = ok(json!({"op":"get","session":s,"guid":g}))["placement"].clone();
    assert!((p["origin"][0].as_f64().unwrap() - 0.5).abs() < 1e-9, "{m} {p}");
}

#[test]
fn a_token_that_only_reads_cannot_change_anything() {
    let _g = setup();
    let s = model();
    let (st, v) = ask_as(&json!({"op":"edit","session":s,"action":"add_wall","params":{"start":[0,0],"end":[5,0],"thickness":0.2,"height":3}}), false, true);
    assert_eq!(st, 403, "{v}");
    assert_eq!(v["error"]["code"], "forbidden");
    assert_eq!(v["error"]["reason"], "read_only_token", "{v}");
    for op in ["save", "undo", "new_ifc", "new_dxf", "palette_add"] {
        let (st, _) = ask_as(&json!({"op": op, "session": s}), false, true);
        assert_eq!(st, 403, "{op}");
    }
    let (st, _) = ask_as(&json!({"op":"find","session":s,"selector":"IfcWall"}), false, true);
    assert_eq!(st, 200);
    // a check reads, and writes when its findings become notes
    let (st, v) = ask_as(&json!({"op":"model_check","session":s}), false, true);
    assert_eq!(st, 200, "{v}");
    let (st, v) = ask_as(&json!({"op":"model_check","session":s,"as_notes":true}), false, true);
    assert_eq!(st, 403, "{v}");
    // trying is allowed: a dry run keeps nothing
    let (st, v) = ask_as(&json!({"op":"edit","session":s,"dry_run":true,"action":"add_wall","params":{"start":[0,0],"end":[5,0],"thickness":0.2,"height":3}}), false, true);
    assert_eq!(st, 200, "{v}");
    assert_eq!(ok(json!({"op":"status","session":s}))["rev"], 0);
}

#[test]
fn every_op_is_read_or_write() {
    for op in WRITE_OPS {
        assert!(API_OPS.contains(op) || GLOBAL_OPS.contains(op), "{op} is listed nowhere");
        assert_eq!(op_access(op), "write");
    }
    for op in ["find", "get", "scene", "summary", "model_check", "penetrations", "health", "open", "palette"] {
        assert_eq!(op_access(op), "read", "{op}");
    }
}

#[test]
fn the_model_in_short() {
    let _g = setup();
    let s = model();
    edit(s, "add_wall", None, json!({"start":[0,0],"end":[5,0],"thickness":0.2,"height":3}));
    edit(s, "add_preset", None, json!({"preset":"pump","at":[1,1]}));
    let d = ok(json!({"op":"summary","session":s}));
    let st = &d["storeys"][0];
    assert_eq!(st["name"], "Level 1", "{d}");
    assert_eq!(st["elements"], 2, "{d}");
    assert_eq!(st["classes"]["IfcWall"], 1, "{d}");
    assert!(d["mep_check"]["counts"]["open_port"].as_u64().unwrap() >= 2, "{d}");
    assert!(d["model_check"]["counts"].is_object(), "{d}");
    assert!(d["file"].is_object(), "{d}");
}

#[test]
fn every_kind_of_door_is_written_and_read_back() {
    let _g = setup();
    let s = model();
    let kinds = ok(json!({"op":"palette"}))["door_kinds"].clone();
    let kinds: Vec<String> = kinds.as_array().unwrap().iter().map(|k| k["kind"].as_str().unwrap().to_string()).collect();
    assert_eq!(kinds.len(), 14);
    for (i, kind) in kinds.iter().enumerate() {
        let w = edit(s, "add_wall", None, json!({"start":[0, 3 * i],"end":[5, 3 * i],"thickness":0.2,"height":3}))["guid"].as_str().unwrap().to_string();
        let mut p = json!({"at":2.0,"width":0.9,"height":2.1,"kind":kind});
        if kind == "userdefined" {
            p["kind_name"] = json!("Pocket door");
        }
        let d = edit(s, "add_door", Some(&w), p);
        let door = d["guid"].as_str().unwrap();
        let got = ok(json!({"op":"get","session":s,"guid":door}));
        assert_eq!(got["door"]["kind"], json!(kind), "{got}");
        if kind == "userdefined" {
            assert_eq!(got["door"]["kind_name"], "Pocket door");
        }
    }
    let w = edit(s, "add_wall", None, json!({"start":[0,-3],"end":[5,-3],"thickness":0.2,"height":3}))["guid"].as_str().unwrap().to_string();
    let (_, v) = ask(&json!({"op":"edit","session":s,"action":"add_door","target":w,"params":{"at":2.0,"width":0.9,"height":2.1,"kind":"trapdoor"}}));
    assert_eq!(v["error"]["reason"], "door_kind_unknown", "{v}");
    // a door without a kind stays as before: no operation written
    let d = edit(s, "add_door", Some(&w), json!({"at":2.0,"width":0.9,"height":2.1}));
    let got = ok(json!({"op":"get","session":s,"guid":d["guid"]}));
    assert!(got["door"].is_null(), "{got}");
}

#[test]
fn a_palette_of_ones_own_joins_the_built_in_one() {
    let _g = setup();
    let dir = DIR.get().unwrap();
    let file = json!({"version": 1, "categories": [{"id": "hvac", "label": {"en": "Heating and cooling"}, "items": [{
        "id": "midea_wall_35", "icon": "pump", "kind": "point",
        "label": {"en": "Midea wall unit 3.5 kW", "ru": "Midea настенный 3,5 кВт", "zh": "美的壁挂机 3.5 kW"},
        "class": "IfcUnitaryEquipment", "predefined_type": "SPLITSYSTEM", "elevation": 2.2,
        "parts": [{"box": [0.89, 0.2, 0.29], "at": [0, 0, 0]}],
        "ports": [{"name": "Liquid", "at": [0.4, 0, 0], "dir": [1, 0, 0], "flow": "SINK", "kind": "PIPE", "system": "REFRIGERATION", "d": 0.00635}]
    }]}]});
    std::fs::write(dir.join("palette.user.json"), file.to_string()).unwrap();
    let d = ok(json!({"op":"palette_add","file":"palette.user.json"}));
    assert_eq!(d["added"], 1, "{d}");
    let pal = ok(json!({"op":"palette","lang":"ru"}));
    let hvac = pal["categories"].as_array().unwrap().iter().find(|c| c["id"] == "hvac").unwrap();
    let mine = hvac["items"].as_array().unwrap().iter().find(|i| i["id"] == "midea_wall_35").expect("in its section");
    assert_eq!(mine["user"], true);
    assert_eq!(mine["label"], "Midea настенный 3,5 кВт");
    let s = model();
    let made = edit(s, "add_preset", None, json!({"preset":"midea_wall_35","at":[1,1]}));
    assert!(made["guid"].is_string(), "{made}");
    // a file that breaks the rules of the palette is refused with what is wrong
    let mut broken = file.clone();
    broken["categories"][0]["items"][0]["class"] = json!("IfcWallOfFame");
    std::fs::write(dir.join("broken.json"), broken.to_string()).unwrap();
    let (_, v) = ask(&json!({"op":"palette_add","file":"broken.json"}));
    assert_eq!(v["error"]["reason"], "palette_bad_file", "{v}");
    assert!(v["error"]["msg"].as_str().unwrap().contains("IfcWallOfFame"), "{v}");
}
