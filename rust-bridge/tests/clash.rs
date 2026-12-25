// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// `clash`: pipes, ducts and cable trays that run into beams, columns, walls and each other, in one model and between two.
// The models are built through the API, so every number of a finding is known.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-clash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op": "close_all"}));
    guard
}

fn ask(req: &Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), true);
    (s, serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")))
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(&req);
    assert_eq!(s, 200, "{req} -> {v}");
    v["data"].clone()
}

fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op": "edit", "session": s, "action": action, "params": params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    ok(r)
}

fn model(name: &str) -> u64 {
    ok(json!({"op": "new_ifc", "name": name, "storeys": [{"name": "Level 1", "elevation": 0.0}]}))["session"].as_u64().unwrap()
}

fn guid(made: &Value) -> String {
    made["guid"].as_str().unwrap_or_else(|| panic!("{made}")).to_string()
}

/// A beam 200 wide and 400 high, its top at 3.0 m, across the way of the pipes.
fn beam(s: u64, x: f64) -> String {
    guid(&edit(s, "add_beam", None, json!({"start": [x, -3.0, 2.8], "end": [x, 3.0, 2.8], "width": 0.2, "depth": 0.4})))
}

fn run(s: u64, preset: &str, path: Value, profile: Value) -> Value {
    edit(s, "add_run", None, json!({"preset": preset, "path": path, "profile": profile}))
}

fn pipe(s: u64, path: Value) -> Value {
    run(s, "run_hot_water", path, json!({"circle": 0.1}))
}

fn clash(s: u64, more: Value) -> Value {
    let mut q = json!({"op": "clash", "session": s});
    q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    ok(q)
}

fn near(v: &Value, wanted: f64) {
    assert!((v.as_f64().unwrap_or(f64::NAN) - wanted).abs() < 0.006, "{v} is not {wanted}");
}

#[test]
fn a_pipe_through_beams_is_one_run_with_one_way_out() {
    let _g = setup();
    let s = model("Beams");
    let beams = [beam(s, 1.0), beam(s, 3.0), beam(s, 5.0)];
    edit(s, "add_slab", None, json!({"points": [[-1, -4], [7, -4], [7, 4], [-1, 4]], "thickness": 0.2, "z": 3.0}));
    // 250 mm above the lower face of the beams
    pipe(s, json!([[0.0, 0.5, 2.85], [6.0, 0.5, 2.85]]));
    let c = clash(s, json!({}));
    assert_eq!((&c["counts"]["structure"], &c["total"]), (&json!(3), &json!(3)), "{c}");
    assert_eq!(c["groups"].as_array().unwrap().len(), 1, "{c}");
    let f = c["findings"].as_array().unwrap();
    let mut hit: Vec<&str> = f.iter().map(|f| f["b"]["guid"].as_str().unwrap()).collect();
    hit.sort_unstable();
    let mut all: Vec<&str> = beams.iter().map(String::as_str).collect();
    all.sort_unstable();
    assert_eq!(hit, all);
    let one = f.iter().find(|f| f["b"]["guid"] == json!(beams[1])).unwrap();
    [(0, 3.0), (1, 0.5), (2, 2.85)].iter().for_each(|(k, x)| near(&one["at"][*k], *x));
    let place = &one["place"];
    for (k, x) in [("height", 0.4), ("width", 0.2), ("from_bottom", 0.25), ("from_end", 2.5), ("length", 6.0)] {
        near(&place[k], x);
    }
    near(&one["size"]["diameter"], 0.1);
    // 300 mm down and it is out of the beam, 200 up; the slab over the beams stops the way up
    near(&one["depth"], 0.2);
    let moves = c["groups"][0]["moves"].as_array().unwrap();
    assert_eq!(moves[0]["dir"], "down", "{moves:?}");
    near(&moves[0]["by"], 0.32);
    let up = moves.iter().find(|m| m["dir"] == "up").unwrap();
    assert_eq!(up["stopped_by"]["class"], "IfcSlab", "{up}");

    // what is told frees it
    let seg = one["a"]["guid"].as_str().unwrap();
    edit(s, "move", Some(seg), json!({"dz": -moves[0]["by"].as_f64().unwrap()}));
    assert_eq!(clash(s, json!({}))["total"], 0);
}

#[test]
fn the_check_of_the_model_has_it_too() {
    let _g = setup();
    let s = model("Check");
    let b = beam(s, 1.0);
    let check = |s| ok(json!({"op": "model_check", "session": s, "codes": ["run_through_structure"]}));
    assert_eq!(check(s)["errors"], 0);
    let made = pipe(s, json!([[0.0, 0.0, 2.7], [2.0, 0.0, 2.7]]));
    let c = check(s);
    assert_eq!(c["counts"]["run_through_structure"], 1, "{c}");
    let f = &c["findings"][0];
    assert_eq!((&f["severity"], &f["guids"][1]), (&json!("error"), &json!(b)));
    assert_eq!(f["guids"][0], made["elements"][0], "{made}");
    assert_eq!(f["hint"], "lower the run by 0.17 m");
}

/// A pipe hung under a beam, a duct laid on it, and a pipe through a hole that is there are no findings.
#[test]
fn what_only_touches_is_left_out() {
    let _g = setup();
    let s = model("Touch");
    beam(s, 1.0);
    // under the beam, whose lower face is at 2.6
    pipe(s, json!([[0.0, 0.0, 2.55], [2.0, 0.0, 2.55]]));
    run(s, "run_duct_rect", json!([[0.0, 1.5, 3.1], [2.0, 1.5, 3.1]]), json!({"rect": [0.3, 0.2]}));
    assert_eq!(clash(s, json!({}))["total"], 0);
    // pressed into it by 3 mm it still only touches, by 20 mm it does not
    pipe(s, json!([[0.0, -1.0, 2.553], [2.0, -1.0, 2.553]]));
    assert_eq!(clash(s, json!({}))["total"], 0);
    assert_eq!(clash(s, json!({"tolerance": 0.001}))["total"], 1);
    pipe(s, json!([[0.0, -2.0, 2.57], [2.0, -2.0, 2.57]]));
    assert_eq!(clash(s, json!({}))["total"], 1);
    // with a clearance what is too near is told apart from what clashes
    let c = clash(s, json!({"clearance": 0.05}));
    assert_eq!((&c["total"], &c["near"]), (&json!(1), &json!(3)), "{c}");
    pipe(s, json!([[0.0, 2.5, 2.52], [2.0, 2.5, 2.52]]));
    let c = clash(s, json!({"clearance": 0.05}));
    assert_eq!((&c["total"], &c["near"]), (&json!(1), &json!(4)), "{c}");
    near(&c["findings"].as_array().unwrap().last().unwrap()["gap"], 0.03);
}

#[test]
fn a_wall_with_an_opening_lets_the_run_pass() {
    let _g = setup();
    let s = model("Wall");
    edit(s, "add_wall", None, json!({"start": [1.0, -3.0], "end": [1.0, 3.0], "thickness": 0.2, "height": 3.0}));
    pipe(s, json!([[0.0, 0.0, 1.0], [2.0, 0.0, 1.0]]));
    let c = clash(s, json!({}));
    assert_eq!((&c["counts"]["walls"], &c["counts"]["structure"]), (&json!(1), &json!(0)), "{c}");
    edit(s, "add_penetrations", None, json!({}));
    assert_eq!(clash(s, json!({}))["total"], 0);
}

#[test]
fn runs_that_cross_and_runs_that_meet() {
    let _g = setup();
    let s = model("Runs");
    // a bend, a branch and two pipes end to end are one run
    pipe(s, json!([[0.0, 0.0, 2.0], [4.0, 0.0, 2.0], [4.0, 3.0, 2.0]]));
    assert_eq!(clash(s, json!({}))["total"], 0);
    // a duct across the pipe is not
    run(s, "run_duct_rect", json!([[2.0, -1.0, 2.0], [2.0, 1.0, 2.0]]), json!({"rect": [0.3, 0.2]}));
    let c = clash(s, json!({}));
    assert_eq!(c["counts"]["runs"], 1, "{c}");
    // only what is asked for
    assert_eq!(clash(s, json!({"kinds": ["structure"]}))["total"], 0);
    let (status, e) = ask(&json!({"op": "clash", "session": s, "kinds": ["pipes"]}));
    assert_eq!((status, &e["error"]["reason"]), (400, &json!("param_unknown_value")), "{e}");
}

/// The pipes in one file, the building in another, as they come from two designers.
#[test]
fn two_models_are_checked_together() {
    let _g = setup();
    let pipes = model("Pipes");
    pipe(pipes, json!([[0.0, 0.0, 2.7], [2.0, 0.0, 2.7]]));
    let c = clash(pipes, json!({}));
    assert_eq!(c["warnings"][0]["code"], "nothing_built", "{c}");
    let building = model("Building");
    let b = beam(building, 1.0);
    let c = clash(pipes, json!({"with": {"session": building}}));
    assert_eq!(c["total"], 1, "{c}");
    let f = &c["findings"][0];
    assert_eq!((&f["a"]["file"], &f["b"]["file"], &f["b"]["guid"]), (&json!(0), &json!(1), &json!(b)));
    // the same from the other side: the pipe is still the one that runs into something
    let c = clash(building, json!({"with": {"session": pipes}}));
    assert_eq!((&c["total"], &c["findings"][0]["a"]["file"]), (&json!(1), &json!(1)), "{c}");
    // a model that stands elsewhere is told, not passed over in silence
    let far = model("Far");
    guid(&edit(far, "add_beam", None, json!({"start": [900.0, -3.0, 2.8], "end": [900.0, 3.0, 2.8], "width": 0.2, "depth": 0.4})));
    let c = clash(pipes, json!({"with": {"session": far}}));
    assert_eq!((&c["total"], &c["warnings"][0]["code"]), (&json!(0), &json!("models_apart")), "{c}");
}

/// Past a sloping beam a run has to go farther: what is left is 20 mm from face to face, not along the way it goes.
#[test]
fn a_shift_leaves_room_to_every_side() {
    let _g = setup();
    let s = model("Slope");
    guid(&edit(s, "add_beam", None, json!({"start": [1.0, -1.0, 0.7], "end": [1.0, 1.0, 4.7], "width": 0.2, "depth": 0.4})));
    pipe(s, json!([[0.0, 0.0, 2.7], [2.0, 0.0, 2.7]]));
    let c = clash(s, json!({}));
    assert_eq!(c["total"], 1, "{c}");
    let free: Vec<&Value> = c["groups"][0]["moves"].as_array().unwrap().iter().filter(|m| m.get("stopped_by").is_none()).collect();
    assert_eq!(free.len(), 4, "{c}");
    for m in free {
        // the beam rises by two for one: half of it is 200 mm and half of the pipe 50 mm
        let across = if m["dir"] == "side" { 2.0 } else { 1.0 } / 5f64.sqrt();
        let left = m["by"].as_f64().unwrap() * across - 0.2 - 0.05;
        assert!((0.0185..0.03).contains(&left), "{left} {m}");
    }
}

/// A finding that was looked at and accepted keeps that, beside the model.
#[test]
fn what_was_said_of_a_finding_stays_with_it() {
    let _g = setup();
    let s = model("Notes");
    beam(s, 1.0);
    beam(s, 3.0);
    pipe(s, json!([[0.0, 0.0, 2.7], [4.0, 0.0, 2.7]]));
    ok(json!({"op": "save", "session": s, "file": "notes.ifc"}));
    let s = ok(json!({"op": "open", "file": "notes.ifc"}))["session"].as_u64().unwrap();
    let c = clash(s, json!({"as_notes": true}));
    assert_eq!((&c["total"], &c["notes_added"]), (&json!(2), &json!(1)), "one run is one note: {c}");
    // the second time nothing is noted twice, and each finding has its note
    let c = clash(s, json!({"as_notes": true}));
    assert_eq!(c["notes_added"], 0, "{c}");
    let note = c["findings"][1]["note"].clone();
    assert_eq!(note["status"], "open", "{c}");
    ok(json!({"op": "resolve_note", "session": s, "guid": note["guid"]}));
    let c = clash(s, json!({}));
    assert!(c["findings"].as_array().unwrap().iter().all(|f| f["note"]["status"] == "resolved"), "{c}");
}

/// A drain has its slope to keep: the pipe under pressure goes round it, whichever of them was drawn first; a cable tray
/// yields to a pipe, and of two pipes alike the thinner one.
#[test]
fn a_drain_yields_to_nobody() {
    let _g = setup();
    let sewer = ("run_sewer_110", json!([[0, 0, 1.0], [4, 0, 0.92]]));
    let water = ("run_cold_water", json!([[2, -1, 0.96], [2, 1, 0.96]]));
    let duct = ("run_duct_rect", json!([[1, -1, 0.98], [1, 1, 0.98]]));
    let tray = ("run_cable_tray", json!([[2, -1, 1.0], [2, 1, 1.0]]));
    let thick = ("run_cold_water", json!([[0, 0, 1.0], [4, 0, 1.0]]));
    let thin = ("run_hot_water", json!([[2, -1, 1.0], [2, 1, 1.0]]));
    let mut n = 0;
    let mut check = |stays: &(&str, Value), moves: &(&str, Value), sizes: [Value; 2]| {
        for first in [true, false] {
            n += 1;
            let s = model(&format!("yield-{n}.ifc"));
            let lay = |r: &(&str, Value), size: &Value| guid(&run(s, r.0, r.1.clone(), size.clone()));
            let (a, b) = if first {
                let a = lay(stays, &sizes[0]);
                (a, lay(moves, &sizes[1]))
            } else {
                let b = lay(moves, &sizes[1]);
                (lay(stays, &sizes[0]), b)
            };
            let c = clash(s, json!({"kinds": ["runs"]}));
            assert_eq!(c["counts"]["runs"], 1, "{c}");
            assert_eq!((&c["findings"][0]["a"]["guid"], &c["findings"][0]["b"]["guid"]), (&json!(b), &json!(a)), "{} and {}", stays.0, moves.0);
            assert_eq!(c["groups"][0]["runs"][0]["guid"], json!(b));
            assert!(c["groups"][0]["moves"][0]["by"].as_f64().unwrap() > 0.0);
            ok(json!({"op": "close", "session": s}));
        }
    };
    let none = Value::Null;
    check(&sewer, &water, [none.clone(), none.clone()]);
    check(&sewer, &duct, [none.clone(), none.clone()]);
    check(&duct, &("run_cold_water", json!([[0, 0, 0.98], [3, 0, 0.98]])), [none.clone(), none.clone()]);
    check(&thick, &tray, [none.clone(), none.clone()]);
    check(&thick, &thin, [json!({"circle": 0.05}), json!({"circle": 0.022})]);
}
