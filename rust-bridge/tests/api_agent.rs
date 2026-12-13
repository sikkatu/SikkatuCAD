// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stage C18: the API for agents. A refusal says why with numbers, which parameter is at fault and what would work
// (18.1); a dry run builds the full reply and changes nothing (18.2); an edit that would empty the model is refused
// (18.3); a request repeated with the same `request_id` does not edit twice (18.4). Through the global entry, as an
// agent sends it.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-agent-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    (guard, dir.clone())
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

/// The `error` of a refused request, after checking its code and reason.
fn refused(req: Value, code: &str, reason: &str) -> Value {
    let (_, v) = ask(&req);
    assert_eq!(v["ok"], false, "{req} -> {v}");
    let e = v["error"].clone();
    assert_eq!(e["code"], code, "{req} -> {v}");
    assert_eq!(e["reason"], reason, "{req} -> {v}");
    let msg = e["msg"].as_str().unwrap();
    assert!(!msg.contains('\u{1e}'), "the separator of the extra fields leaked into msg: {msg:?}");
    e
}

fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    ok(r)
}

/// A new model, with one storey 3 m high.
fn new_model() -> u64 {
    ok(json!({"op":"new_ifc","name":"Flat","storeys":[{"name":"Level 1","elevation":0},{"name":"Level 2","elevation":3}]}))
        ["session"]
        .as_u64()
        .unwrap()
}

/// A wall 5 m long and 3 m high along x from the origin.
fn wall(s: u64) -> String {
    edit(s, "add_wall", None, json!({"start":[0,0],"end":[5,0],"thickness":0.3,"height":3}))["created"][0]
        .as_str()
        .unwrap()
        .to_string()
}

/// A number written in a message, as text ("4.55").
fn says(msg: &str, number: &str) {
    assert!(msg.contains(number), "the message does not say {number}: {msg}");
}

/// Run a `fix` the refusal offered: it must work.
fn run_fix(s: u64, fix: &Value) -> Value {
    let mut req = fix.clone();
    req["session"] = json!(s);
    ok(req)
}

fn count(s: u64, class: &str) -> u64 {
    ok(json!({"op":"find","session":s,"selector":class}))["total"].as_u64().unwrap()
}

// ------------------------------------------------------------------------------------------------- 18.1

#[test]
fn a_door_beyond_the_end_of_the_wall_is_refused_with_the_nearest_place() {
    let (_g, _d) = setup();
    let s = new_model();
    let w = wall(s);
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_door","target":w,"params":{"at":4.8,"width":0.9,"height":2.1}}),
        "edit_failed",
        "opening_out_of_wall",
    );
    let msg = e["msg"].as_str().unwrap();
    for n in ["4.80", "4.35", "5.25", "5.00", "4.55"] {
        says(msg, n);
    }
    assert_eq!(e["param"], "at");
    assert!((e["details"]["nearest_at"].as_f64().unwrap() - 4.55).abs() < 1e-9, "{e}");
    let d = run_fix(s, &e["fix"][0]);
    assert_eq!(d["class"], "IfcDoor", "{d}");
    assert_eq!(count(s, "IfcDoor"), 1);
    // a door wider than the wall: the width is at fault
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_door","target":w,"params":{"at":2.5,"width":6,"height":2.1}}),
        "edit_failed",
        "opening_out_of_wall",
    );
    assert_eq!(e["param"], "width");
    says(e["msg"].as_str().unwrap(), "6.00");
}

#[test]
fn a_window_over_the_top_of_the_wall_is_refused_with_the_height_that_fits() {
    let (_g, _d) = setup();
    let s = new_model();
    let w = wall(s);
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_window","target":w,"params":{"at":2,"width":1.2,"height":2.5,"sill":0.9}}),
        "edit_failed",
        "wall_too_low",
    );
    let msg = e["msg"].as_str().unwrap();
    for n in ["3.00", "3.40", "0.40", "2.10"] {
        says(msg, n);
    }
    assert_eq!(e["param"], "height");
    assert!((e["details"]["max_height"].as_f64().unwrap() - 2.1).abs() < 1e-9, "{e}");
    assert!(e["details"]["nearest_at"].is_null(), "a flat wall is as low everywhere: {e}");
    // the fix lowers the window to what fits
    let fix = e["fix"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["params"]["height"].as_f64().is_some_and(|h| (h - 2.1).abs() < 1e-9))
        .unwrap()
        .clone();
    run_fix(s, &fix);
    // a second window over the first one
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_window","target":w,"params":{"at":2.3,"width":1.0,"height":1.2,"sill":0.9}}),
        "edit_failed",
        "opening_overlap",
    );
    let place = e["details"]["nearest_at"].as_f64().unwrap();
    assert!((place - 3.1).abs() < 1e-9 || (place - 0.9).abs() < 1e-9, "{e}");
    run_fix(s, &e["fix"][0]);
}

#[test]
fn an_unknown_target_a_missing_size_and_a_taken_port_say_which_parameter() {
    let (_g, _d) = setup();
    let s = new_model();
    let e = refused(
        json!({"op":"edit","session":s,"action":"set_attr","target":"3vB2YO$MX4xv5uCqZZG05x","params":{"name":"Name","value":"x"}}),
        "not_found",
        "target_not_found",
    );
    assert_eq!(e["details"]["guid"], "3vB2YO$MX4xv5uCqZZG05x");
    assert_eq!(run_fix(s, &e["fix"][0])["total"], 0, "the fix lists the elements to pick from");
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_wall","params":{"start":[0,0],"end":[4,0],"thickness":0.2}}),
        "bad_args",
        "param_missing",
    );
    assert_eq!(e["param"], "height");
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_wall","params":{"start":[0,0],"end":[4,0],"thickness":0.2,"height":"high"}}),
        "bad_args",
        "param_not_number",
    );
    assert_eq!(e["param"], "height");
    // C18.6: a length with its unit is a length; a number with a unit that is not one is said so
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_wall","params":{"start":[0,0],"end":[4,0],"thickness":0.2,"height":"3 parrots"}}),
        "bad_args",
        "param_not_length",
    );
    assert_eq!(e["param"], "height");
    // a port that is connected already
    let a = edit(s, "add_preset", None, json!({"preset":"vrf_outdoor","at":[0,0]}))["guid"].as_str().unwrap().to_string();
    let b = edit(s, "add_preset", None, json!({"preset":"vrf_wall","at":[4,0]}))["guid"].as_str().unwrap().to_string();
    let c = edit(s, "add_preset", None, json!({"preset":"vrf_wall","at":[4,3]}))["guid"].as_str().unwrap().to_string();
    let port = |el: &str| {
        ok(json!({"op":"ports","session":s,"guid":el}))["ports"].as_array().unwrap()[0]["guid"].as_str().unwrap().to_string()
    };
    let (pa, pb, pc) = (port(&a), port(&b), port(&c));
    edit(s, "connect", Some(&pa), json!({"to":pb}));
    let e = refused(
        json!({"op":"edit","session":s,"action":"connect","target":pc,"params":{"to":pb}}),
        "bad_args",
        "port_taken",
    );
    assert_eq!(e["param"], "to");
    assert_eq!(e["details"]["port"], json!(pb));
    let d = run_fix(s, &e["fix"][0]);
    assert!(!d["deleted"].as_array().unwrap().is_empty(), "replace took the old connection down: {d}");
}

#[test]
fn a_run_that_turns_back_names_the_corner_and_the_angle() {
    let (_g, _d) = setup();
    let s = new_model();
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_run","params":{"kind":"pipe","profile":{"circle":0.05},
            "path":[[0,0,1],[3,0,1],[0,0.01,1]]}}),
        "bad_args",
        "run_u_turn",
    );
    assert_eq!(e["details"]["point"], 1);
    assert!(e["details"]["turn_degrees"].as_f64().unwrap() > 175.0, "{e}");
    assert_eq!(e["param"], "path");
}

#[test]
fn creating_in_an_ifc2x3_model_is_refused_and_points_to_a_new_model() {
    let (_g, dir) = setup();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/mep_ifc/Clinic_HVAC.ifc");
    if !src.exists() {
        panic!("fixture missing: mep_ifc/Clinic_HVAC.ifc (run tests/data/fetch_samples.py)");
    }
    std::fs::copy(&src, dir.join("clinic.ifc")).unwrap();
    let s = ok(json!({"op":"open","file":"clinic.ifc"}))["session"].as_u64().unwrap();
    let e = refused(
        json!({"op":"edit","session":s,"action":"add_system","params":{"name":"T1"}}),
        "not_supported_for_format",
        "format_read_only",
    );
    assert_eq!(e["fix"][0]["op"], "new_ifc");
}

// ------------------------------------------------------------------------------------------------- 18.2

#[test]
fn a_dry_run_answers_in_full_and_changes_neither_rev_nor_history_nor_the_file() {
    let (_g, dir) = setup();
    let s = new_model();
    let w = wall(s);
    edit(s, "add_door", Some(&w), json!({"at":1,"width":0.9,"height":2.1}));
    // something to redo: the dry run must not take it away
    ok(json!({"op":"undo","session":s}));
    let first = dir.join("dry-before.ifc");
    ok(json!({"op":"save","session":s,"path":first.to_str().unwrap(),"overwrite":true}));
    let st = ok(json!({"op":"status","session":s}));
    let hist = ok(json!({"op":"history","session":s}));

    let d = ok(json!({"op":"edit","session":s,"action":"add_wall","dry_run":true,
        "params":{"start":[5,0],"end":[5,4],"thickness":0.3,"height":3}}));
    assert_eq!(d["dry_run"], true, "{d}");
    // the wall first, then its SKT_Wall set (stage C14)
    assert_eq!(d["created"][0], d["guid"], "{d}");
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    assert_eq!(d["rev"], st["rev"], "{d}");
    // a refused dry run is refused like the edit itself
    refused(
        json!({"op":"edit","session":s,"action":"add_door","target":w,"dry_run":true,"params":{"at":4.9,"width":0.9,"height":2.1}}),
        "edit_failed",
        "opening_out_of_wall",
    );
    // a dry batch with a check of the networks
    let b = ok(json!({"op":"edit_batch","session":s,"dry_run":true,"check":["mep_check"],"edits":[
        {"action":"add_preset","params":{"preset":"vrf_outdoor","at":[1,2]}},
        {"action":"add_preset","params":{"preset":"vrf_wall","at":[4,2]}}]}));
    assert_eq!(b["dry_run"], true);
    assert_eq!(b["applied"], 2, "{b}");
    assert!(b["checks"]["mep_check"]["warnings"].as_u64().unwrap() > 0, "open ports of the new units: {b}");

    assert_eq!(ok(json!({"op":"status","session":s})), st);
    assert_eq!(ok(json!({"op":"history","session":s})), hist);
    assert_eq!(count(s, "IfcWall"), 1);
    let second = dir.join("dry-after.ifc");
    ok(json!({"op":"save","session":s,"path":second.to_str().unwrap(),"overwrite":true}));
    let (a, b) = (std::fs::read(&first).unwrap(), std::fs::read(&second).unwrap());
    // the header carries the time of the save; everything after it is the same, byte for byte
    let body = |x: &[u8]| -> Vec<u8> {
        let at = x.windows(5).position(|w| w == b"DATA;").expect("a DATA section");
        x[at..].to_vec()
    };
    assert_eq!(body(&a), body(&b), "the dry runs changed the model");
    // and the step undone before them comes back
    let r = ok(json!({"op":"redo","session":s}));
    assert_eq!(count(s, "IfcDoor"), 1, "{r}");
}

#[test]
fn a_dry_run_of_a_drawing_changes_nothing() {
    let (_g, _d) = setup();
    let s = ok(json!({"op":"new_dxf","units":"mm"}))["session"].as_u64().unwrap();
    let d = ok(json!({"op":"edit","session":s,"action":"add","dry_run":true,
        "params":{"type":"LINE","geom":{"start":[0,0],"end":[100,0]}}}));
    assert_eq!(d["dry_run"], true, "{d}");
    assert_eq!(d["rev"], 0, "{d}");
    assert_eq!(ok(json!({"op":"history","session":s}))["entries"].as_array().unwrap().len(), 0);
    let sc = ok(json!({"op":"scene","session":s}));
    assert_eq!(sc.to_string().matches("\"LINE\"").count(), 0, "{sc}");
}

// ------------------------------------------------------------------------------------------------- 18.3

#[test]
fn an_edit_that_empties_the_model_is_refused_unless_asked_for() {
    let (_g, _d) = setup();
    let s = new_model();
    let w = wall(s);
    let rev = ok(json!({"op":"status","session":s}))["rev"].clone();
    let e = refused(
        json!({"op":"edit","session":s,"action":"delete","target":w,"params":{}}),
        "edit_failed",
        "model_wipe",
    );
    assert_eq!(e["param"], "allow_empty");
    assert_eq!(e["details"]["elements_before"], 1);
    assert_eq!(ok(json!({"op":"status","session":s}))["rev"], rev, "the refusal left no step");
    assert_eq!(count(s, "IfcWall"), 1);
    ok(json!({"op":"edit","session":s,"action":"delete","target":w,"allow_empty":true,"params":{}}));
    assert_eq!(count(s, "IfcWall"), 0);
    // an empty model takes its first element as before
    wall(s);
}

// ------------------------------------------------------------------------------------------------- 18.4

#[test]
fn a_repeated_request_id_does_not_make_a_second_wall() {
    let (_g, _d) = setup();
    let s = new_model();
    let req = json!({"op":"edit","session":s,"action":"add_wall","request_id":"agent-7f3a-0001",
        "params":{"start":[0,0],"end":[4,0],"thickness":0.25,"height":2.8}});
    let first = ok(req.clone());
    assert!(first["replayed"].is_null(), "{first}");
    let again = ok(req.clone());
    assert_eq!(again["replayed"], true, "{again}");
    assert_eq!(again["created"], first["created"]);
    assert_eq!(again["rev"], first["rev"]);
    assert_eq!(count(s, "IfcWall"), 1);
    // the same id with another request is a mistake of the caller, not a repeat
    let mut other = req.clone();
    other["params"]["height"] = json!(3.0);
    refused(other, "bad_args", "request_id_reused");
    // a batch, and a dry run that never counts as the first send
    let batch = json!({"op":"edit_batch","session":s,"request_id":"agent-7f3a-0002","edits":[
        {"action":"add_wall","params":{"start":[4,0],"end":[4,3],"thickness":0.25,"height":2.8}}]});
    let mut dry = batch.clone();
    dry["dry_run"] = json!(true);
    ok(dry);
    assert_eq!(count(s, "IfcWall"), 1);
    ok(batch.clone());
    assert_eq!(ok(batch)["replayed"], true);
    assert_eq!(count(s, "IfcWall"), 2);
}

// ------------------------------------------------------------------------------------------------- 18.9

#[test]
fn the_guide_for_an_agent_comes_without_a_file() {
    let (_g, _d) = setup();
    let g = ok(json!({"op":"guide"}));
    assert_eq!(g["format"], "markdown");
    let text = g["text"].as_str().unwrap();
    for word in ["new_ifc", "dry_run", "request_id", "reason", "fix", "passport", "sha256"] {
        assert!(text.contains(word), "the guide does not mention {word}");
    }
}

#[test]
fn a_flat_of_two_rooms_is_built_in_one_request_and_a_bad_wall_is_a_defect() {
    let _g = setup();
    let s = ok(json!({"op":"new_ifc","name":"Built","storeys":[{"name":"Level 1","elevation":0.0}]}))["session"].as_u64().unwrap();
    let payload = json!({
        "walls": [
            {"id":"s","storey":"Level 1","start":[0,0],"end":[8,0]},
            {"id":"e","storey":"Level 1","start":[8,0],"end":[8,5]},
            {"id":"n","storey":"Level 1","start":[8,5],"end":[0,5]},
            {"id":"w","storey":"Level 1","start":[0,5],"end":[0,0]},
            {"id":"p","storey":"Level 1","start":[4,0],"end":[4,5],"thickness":0.1},
            {"id":"bad","storey":"Level 1","start":[1,1],"end":[1,1]}
        ],
        "openings": [
            {"wall":"s","kind":"door","along":2.0,"width":0.9,"height":2.1},
            {"wall":"n","kind":"window","along":2.0,"width":1.2,"height":1.2},
            {"wall":"p","kind":"door","along":2.5,"width":0.8,"height":2.1}
        ],
        "rooms": [{"storey":"Level 1","point":[2,2],"name":"Living"},{"storey":"Level 1","point":[6,2],"name":"Bedroom"}],
        "slabs": [{"storey":"Level 1","room":"Living","outline":"outer"}]
    });
    let r = ok(json!({"op":"edit","session":s,"action":"build","params":{"payload":payload}}));
    assert_eq!(r["written"]["IfcWall"], 5, "{r}");
    assert_eq!(r["written"]["IfcDoor"], 2, "{r}");
    assert_eq!(r["written"]["IfcSpace"], 2, "{r}");
    let defects = r["defects"].as_array().unwrap();
    assert_eq!(defects.len(), 1, "{r}");
    assert_eq!(defects[0]["item"], "walls");
    assert_eq!(defects[0]["index"], 5);
    assert!(r["defaults"].as_array().unwrap().iter().any(|d| d["thickness"] == 0.2), "{r}");
    assert!(r["checks"]["model_check"]["counts"].is_object(), "{r}");
    // the same as by hand: two rooms of 3.85 x 4.8 and 3.85 x 4.8 (inner faces)
    let rooms = ok(json!({"op":"find","session":s,"selector":"IfcSpace"}));
    assert_eq!(rooms["total"], 2);
    // once more with replace: the same model, not two
    let r2 = ok(json!({"op":"edit","session":s,"action":"build","params":{"payload":payload,"replace":true}}));
    assert_eq!(r2["written"]["IfcWall"], 5, "{r2}");
    assert_eq!(ok(json!({"op":"find","session":s,"selector":"IfcWall"}))["total"], 5);
    assert_eq!(ok(json!({"op":"find","session":s,"selector":"IfcSpace"}))["total"], 2);
}
