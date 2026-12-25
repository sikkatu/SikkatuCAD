// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The rules of pipes that `mep_check` knows besides their joints: drains fall, hot and cold water keep apart, a bend has
// room, a fixture has its water and its drain.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-mep-rules-test-{}", std::process::id()));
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

/// The findings of one kind.
fn found(s: u64, kind: &str) -> Vec<Value> {
    let all = ok(json!({"op":"mep_check","session":s}));
    all["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == kind).cloned().collect()
}

fn run(s: u64, preset: &str, path: Value, more: Value) -> Value {
    let mut p = json!({"preset": preset, "path": path});
    p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    edit(s, "add_run", None, p)
}

fn near(x: &Value, want: f64) -> bool {
    x.as_f64().is_some_and(|x| (x - want).abs() < 6e-4)
}

#[test]
fn a_drain_falls_on_its_way() {
    let _g = setup();
    let s = new_model();
    // 2 % is the slope of the preset
    run(s, "run_sewer_110", json!([[0, 0, 1.0], [4, 0, 1.0]]), json!({}));
    assert!(found(s, "slope_too_small").is_empty() && found(s, "runs_uphill").is_empty());
    // level, and nearly so
    run(s, "run_sewer_110", json!([[0, 1, 1.0], [4, 1, 1.0]]), json!({"slope": 0}));
    run(s, "run_sewer_110", json!([[0, 2, 1.0], [4, 2, 1.0]]), json!({"slope": 0.002}));
    let small = found(s, "slope_too_small");
    assert_eq!(small.len(), 2, "{small:?}");
    assert!(near(&small[0]["slope"], 0.0) && near(&small[1]["slope"], 0.002) && near(&small[0]["min_slope"], 0.01), "{small:?}");
    // a small pipe needs more than a large one: 1.2 % is enough for 110 mm and too little for 50 mm
    run(s, "run_sewer_110", json!([[0, 3, 1.0], [4, 3, 1.0]]), json!({"slope": 0.012}));
    assert_eq!(found(s, "slope_too_small").len(), 2);
    run(s, "run_sewer_50", json!([[0, 4, 1.0], [4, 4, 1.0]]), json!({"slope": 0.012}));
    assert_eq!(found(s, "slope_too_small").len(), 3);
    // up along the flow is an error; a riser down is none, and one up is
    run(s, "run_sewer_110", json!([[0, 5, 1.0], [4, 5, 1.08]]), json!({"slope": 0}));
    let up = found(s, "runs_uphill");
    assert_eq!(up.len(), 1, "{up:?}");
    assert!(near(&up[0]["slope"], -0.02) && up[0]["severity"] == "error", "{up:?}");
    run(s, "run_sewer_110", json!([[8, 0, 3.0], [8, 0, 0.0]]), json!({"slope": 0}));
    assert_eq!(found(s, "runs_uphill").len(), 1);
    run(s, "run_sewer_110", json!([[9, 0, 0.0], [9, 0, 3.0]]), json!({"slope": 0}));
    assert_eq!(found(s, "runs_uphill").len(), 2);
    // cold water may run as it likes
    run(s, "run_cold_water", json!([[0, 8, 1.0], [4, 8, 1.5]]), json!({}));
    assert_eq!(found(s, "runs_uphill").len(), 2);
    let all = ok(json!({"op":"mep_check","session":s}));
    assert_eq!(all["errors"], 2, "{}", all["counts"]);
}

#[test]
fn hot_and_cold_water_keep_apart() {
    let _g = setup();
    let s = new_model();
    let d = json!({"profile": {"circle": 0.022}});
    let cold = run(s, "run_cold_water", json!([[0, 0, 1.0], [4, 0, 1.0]]), d.clone())["guid"].clone();
    // side by side with 80 mm between them, over the cold pipe with 60 mm
    run(s, "run_hot_water", json!([[0, 0.102, 1.0], [4, 0.102, 1.0]]), d.clone());
    run(s, "run_hot_water", json!([[0, 0, 1.082], [4, 0, 1.082]]), d.clone());
    for kind in ["pair_too_near", "crossing_too_near", "hot_below_cold"] {
        assert!(found(s, kind).is_empty(), "{kind}");
    }
    // under it, 13 mm between them
    let hot = run(s, "run_hot_water", json!([[1, 0, 0.965], [3, 0, 0.965]]), d.clone())["guid"].clone();
    let pair = found(s, "pair_too_near");
    assert_eq!(pair.len(), 1, "{pair:?}");
    assert!(near(&pair[0]["clear"], 0.013) && near(&pair[0]["needed"], 0.05), "{pair:?}");
    assert_eq!(pair[0]["elements"], json!([hot, cold]));
    assert_eq!(found(s, "hot_below_cold").len(), 1);
    // across it, 5 mm between them; and 40 mm, which is enough for a crossing
    run(s, "run_hot_water", json!([[3.5, -1, 1.027], [3.5, 0.05, 1.027]]), d.clone());
    run(s, "run_hot_water", json!([[0.5, -1, 0.938], [0.5, 0.05, 0.938]]), d);
    let across = found(s, "crossing_too_near");
    assert_eq!(across.len(), 1, "{across:?}");
    assert!(near(&across[0]["clear"], 0.005) && near(&across[0]["needed"], 0.03), "{across:?}");
}

/// A step of 30 mm with a pipe of 22 mm: two bends of 33 mm need 66 mm and a piece between them.
#[test]
fn a_bend_without_room_is_told_when_it_is_laid_and_when_it_is_checked() {
    let _g = setup();
    let s = new_model();
    let laid = run(s, "run_cold_water", json!([[0, 0, 1.0], [2, 0, 1.0], [2, 0.03, 1.0], [4, 0.03, 1.0]]), json!({"profile": {"circle": 0.022}}));
    let tight = laid["bends_without_room"].as_array().unwrap_or_else(|| panic!("{laid}"));
    assert_eq!(tight.len(), 2, "{laid}");
    assert!(near(&tight[0]["room"], 0.03) && near(&tight[0]["needed"], 0.106) && near(&tight[0]["radius"], 0.0135) && near(&tight[0]["radius_wanted"], 0.033), "{laid}");
    assert_eq!(found(s, "bend_too_tight").len(), 2);
    let short = found(s, "piece_too_short");
    assert_eq!(short.len(), 1, "{short:?}");
    assert!(near(&short[0]["length"], 0.003) && near(&short[0]["needed"], 0.04), "{short:?}");
    // a step of 300 mm has room
    let s = new_model();
    let laid = run(s, "run_cold_water", json!([[0, 0, 1.0], [2, 0, 1.0], [2, 0.3, 1.0], [4, 0.3, 1.0]]), json!({"profile": {"circle": 0.022}}));
    assert!(laid["bends_without_room"].is_null(), "{laid}");
    assert!(found(s, "bend_too_tight").is_empty() && found(s, "piece_too_short").is_empty());
}

#[test]
fn a_fixture_of_another_program_lacks_what_it_has_no_port_for() {
    let _g = setup();
    let s = new_model();
    let port = |of: &str, system: &str, flow: &str| {
        edit(s, "add_port", Some(of), json!({"name": system, "at": [0, 0, 0.2], "dir": [0, 1, 0], "flow": flow, "kind": "PIPE", "system_type": system, "diameter": 0.05}));
    };
    let new = |kind: &str, x: f64| edit(s, "add_element", None, json!({"class":"IfcSanitaryTerminal","predefined_type":kind,"name":"Fixture","at":[x,0,0],"shape":{"extrude":{"profile":{"rect":[0.4,0.6]},"height":0.4}}}))["guid"].as_str().unwrap().to_string();
    let toilet = new("TOILETPAN", 0.0);
    // a model without pipes says nothing of what its fixtures lack
    assert!(found(s, "fixture_incomplete").is_empty());
    run(s, "run_cold_water", json!([[0, 3, 1.0], [4, 3, 1.0]]), json!({}));
    port(&toilet, "DOMESTICCOLDWATER", "SINK");
    let lacks = found(s, "fixture_incomplete");
    assert_eq!(lacks.len(), 1, "{lacks:?}");
    assert_eq!((&lacks[0]["element"], &lacks[0]["missing"]), (&json!(toilet), &json!(["drain"])));
    port(&toilet, "SEWAGE", "SOURCE");
    assert!(found(s, "fixture_incomplete").is_empty());
    let basin = new("WASHHANDBASIN", 2.0);
    port(&basin, "SEWAGE", "SOURCE");
    assert_eq!(found(s, "fixture_incomplete")[0]["missing"], json!(["cold", "hot"]));
}

/// A branch that ends at the middle of a pipe: the finding names the pipe and the edit that puts a tee there.
#[test]
fn an_open_end_on_a_pipe_asks_for_a_tee() {
    let _g = setup();
    let s = new_model();
    let main = run(s, "run_cold_water", json!([[0, 0, 1.0], [4, 0, 1.0]]), json!({"system_name": "Cold"}))["guid"].as_str().unwrap().to_string();
    run(s, "run_cold_water", json!([[2, 0, 1.0], [2, 2, 1.0]]), json!({"system_name": "Cold"}));
    let open = found(s, "open_port");
    let on: Vec<&Value> = open.iter().filter(|f| f["on_pipe"] == json!(main)).collect();
    assert_eq!((open.len(), on.len()), (4, 1), "{open:?}");
    let fix = &on[0]["fix"];
    assert_eq!((&fix["action"], &fix["target"]), (&json!("split_run"), &json!(main)));
    let tee = edit(s, "split_run", fix["target"].as_str(), fix["params"].clone());
    assert!(tee["guid"].is_string(), "{tee}");
}
