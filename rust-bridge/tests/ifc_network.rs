// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stage C12: editing networks. A copy keeps its ports, a tee goes into the middle of a segment, a deleted piece heals,
// a pair of ports is judged once (match, adapter, incompatible, unknown), a touch finds the nearest free port.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-network-test-{}", std::process::id()));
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

#[test]
fn a_copy_of_an_element_keeps_its_ports_without_their_connections() {
    let _g = setup();
    let s = new_model();
    let unit = edit(s, "add_preset", None, json!({"preset":"vrf_wall","at":[2,0]}))["guid"].as_str().unwrap().to_string();
    let n = ports(s, &unit)["total"].as_u64().unwrap();
    assert!(n >= 2, "the indoor unit has ports");
    let c = edit(s, "clone", Some(&unit), json!({"dx":3}));
    let copy = c["new_guid"].as_str().unwrap().to_string();
    let pc = ports(s, &copy);
    assert_eq!(pc["total"].as_u64().unwrap(), n, "{pc}");
    assert_eq!(pc["free"].as_u64().unwrap(), n, "{pc}");
    // in the same place on the copy: 3 m further along x
    let (a, b) = (ports(s, &unit)["ports"][0].clone(), pc["ports"][0].clone());
    assert!((b["at"][0].as_f64().unwrap() - a["at"][0].as_f64().unwrap() - 3.0).abs() < 1e-6, "{a} {b}");
    assert_eq!(a["diameter"], b["diameter"]);
    // a copy of a connected element: the ports come free, the original stays connected
    let pump = edit(s, "add_preset", None, json!({"preset":"pump","at":[0,4]}))["guid"].as_str().unwrap().to_string();
    let out = port(s, &pump, "Out");
    edit(s, "add_run", None, json!({"preset":"run_hot_water","from":out,"path":[[1.5,4,0.3]],"profile":{"circle":0.025}}));
    let c = edit(s, "clone", Some(&pump), json!({"dy":2}));
    let copy = c["new_guid"].as_str().unwrap().to_string();
    assert_eq!(ports(s, &copy)["free"], 2);
    assert_eq!(ports(s, &pump)["free"], 1);
}

fn port(s: u64, element: &str, name: &str) -> String {
    ports(s, element)["ports"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no port {name}"))["guid"]
        .as_str()
        .unwrap()
        .to_string()
}

/// A straight pipe of cold water from (0, 0, 1) to (4, 0, 1): one segment, both ends free.
fn straight_pipe(s: u64) -> String {
    let r = edit(
        s,
        "add_run",
        None,
        json!({"kind":"pipe","profile":{"circle":0.05},"system_type":"DOMESTICCOLDWATER","path":[[0,0,1],[4,0,1]]}),
    );
    assert_eq!(r["segments"], 1, "{r}");
    r["elements"][0].as_str().unwrap().to_string()
}

#[test]
fn a_tee_goes_into_the_middle_of_a_segment_and_its_branch_takes_a_run() {
    let _g = setup();
    let s = new_model();
    let seg = straight_pipe(s);
    let t = edit(s, "split_run", Some(&seg), json!({"along":2.0}));
    let tee = t["tee"].as_str().unwrap().to_string();
    assert_eq!(t["segments"].as_array().unwrap().len(), 2, "{t}");
    assert!(t["deleted"].as_array().unwrap().iter().any(|g| g == &json!(seg)), "{t}");
    let pt = ports(s, &tee);
    assert_eq!(pt["total"], 3, "{pt}");
    assert_eq!(pt["free"], 1, "{pt}");
    let b = &t["branch"];
    assert!((b["at"][0].as_f64().unwrap() - 2.0).abs() < 1e-6 && b["at"][1].as_f64().unwrap() > 0.0, "the branch leaves to the left: {b}");
    assert_eq!(b["dir"], json!([0.0, 1.0, 0.0]), "{b}");
    let c = mep(s);
    assert_eq!(c["errors"], 0, "{c}");
    assert_eq!(c["counts"]["open_port"], 3, "two ends of the pipe and the branch: {c}");
    // the tee joined the system of the pipe
    let sys = ok(json!({"op":"systems","session":s}));
    assert_eq!(sys["systems"].as_array().unwrap().len(), 1, "{sys}");
    assert_eq!(sys["systems"][0]["elements"], 3, "{sys}");
    // a run from the branch
    let bp = t["branch_port"].as_str().unwrap();
    let r = edit(s, "add_run", None, json!({"kind":"pipe","profile":{"circle":0.05},"from":bp,"path":[[2,1.5,1]]}));
    assert_eq!(r["start"]["connected_to"], json!(bp), "{r}");
    assert_eq!(mep(s)["errors"], 0);
    // too close to an end: the reply says how far and points to the end port
    let s2 = ok(json!({"op":"ports","session":s,"guid":t["segments"][0]}));
    assert_eq!(s2["total"], 2);
    let e = refused(
        json!({"op":"edit","session":s,"action":"split_run","target":t["segments"][0],"params":{"along":0.02}}),
        "edit_failed",
        "tee_too_close_to_end",
    );
    assert!(e["details"]["end_port_free"].as_bool().unwrap(), "{e}");
    assert!(e["msg"].as_str().unwrap().contains("0.02"), "{e}");
}

#[test]
fn a_segment_between_two_units_keeps_both_connections_when_split() {
    let _g = setup();
    let s = new_model();
    let a = edit(s, "add_preset", None, json!({"preset":"pump","at":[0,0]}))["guid"].as_str().unwrap().to_string();
    let b = edit(s, "add_preset", None, json!({"preset":"pump","at":[6,0]}))["guid"].as_str().unwrap().to_string();
    let r = edit(
        s,
        "add_run",
        None,
        json!({"preset":"run_hot_water","profile":{"circle":0.025},"from":port(s, &a, "Out"),"to":port(s, &b, "In")}),
    );
    let seg = r["elements"].as_array().unwrap().iter().find(|g| {
        ok(json!({"op":"get","session":s,"guid":g}))["class"].as_str().is_some_and(|c| c.to_ascii_uppercase().contains("SEGMENT"))
    }).unwrap().as_str().unwrap().to_string();
    edit(s, "split_run", Some(&seg), json!({"at":[3.0, 0.0]}));
    let t = ok(json!({"op":"trace","session":s,"guid":a}));
    assert!(t.to_string().contains(&b), "the second pump is still reached through the tee: {t}");
    assert_eq!(mep(s)["errors"], 0);
}

#[test]
fn a_deleted_tee_heals_into_one_straight_segment_and_a_bend_does_not() {
    let _g = setup();
    let s = new_model();
    let seg = straight_pipe(s);
    let t = edit(s, "split_run", Some(&seg), json!({"along":2.0}));
    let tee = t["tee"].as_str().unwrap().to_string();
    let d = edit(s, "delete", Some(&tee), json!({"heal":true}));
    assert_eq!(d["heal"]["done"], true, "{d}");
    let len = d["heal"]["length"].as_f64().unwrap();
    assert!(len > 0.1 && len < 0.4, "the gap the tee left: {d}");
    let c = mep(s);
    assert_eq!(c["errors"], 0, "{c}");
    assert_eq!(c["counts"]["open_port"], 2, "only the ends of the pipe: {c}");
    // a bend: the free ends are at right angles, nothing is joined
    let r = edit(
        s,
        "add_run",
        None,
        json!({"kind":"pipe","profile":{"circle":0.05},"path":[[0,3,1],[2,3,1],[2,5,1]]}),
    );
    let bend = r["elements"][1].as_str().unwrap().to_string();
    let d = edit(s, "delete", Some(&bend), json!({"heal":true}));
    assert_eq!(d["heal"]["done"], false, "{d}");
}

// ------------------------------------------------------------------------------------------------ 12.10

#[test]
fn a_pair_of_ports_is_judged_once_for_connect_runs_and_the_check() {
    let _g = setup();
    let s = new_model();
    let wc = edit(s, "add_preset", None, json!({"preset":"toilet","at":[0,0]}))["guid"].as_str().unwrap().to_string();
    let (cold, waste) = (port(s, &wc, "Cold water"), port(s, &wc, "Waste"));
    // a pipe of another system: refused
    let pump = edit(s, "add_preset", None, json!({"preset":"pump","at":[3,0]}))["guid"].as_str().unwrap().to_string();
    let e = refused(
        json!({"op":"edit","session":s,"action":"connect","target":port(s, &pump, "Out"),"params":{"to":cold}}),
        "bad_args",
        "system_mismatch",
    );
    assert_eq!(e["details"]["systems"], json!(["DOMESTICHOTWATER", "DOMESTICCOLDWATER"]), "{e}");
    // both give: refused
    let wc2 = edit(s, "add_preset", None, json!({"preset":"toilet","at":[0,3]}))["guid"].as_str().unwrap().to_string();
    refused(
        json!({"op":"edit","session":s,"action":"connect","target":waste,"params":{"to":port(s, &wc2, "Waste")}}),
        "bad_args",
        "port_kind_mismatch",
    );
    // a pipe to a duct: refused
    let duct = edit(s, "add_run", None, json!({"preset":"run_duct_round","path":[[5,5,2.5],[7,5,2.5]]}));
    let free_duct = duct["start"]["free"].as_str().unwrap().to_string();
    let e = refused(
        json!({"op":"edit","session":s,"action":"connect","target":free_duct,"params":{"to":port(s, &pump, "In")}}),
        "bad_args",
        "port_kind_mismatch",
    );
    assert!(e["msg"].as_str().unwrap().contains("duct"), "{e}");
    // a sewer of 50 from the waste of 110: a transition goes in by itself
    let r = edit(
        s,
        "add_run",
        None,
        json!({"preset":"run_sewer_50","from":waste,"auto_adapter":true,"path":[[0,1.5,0.1],[1.5,3.0,0.05]]}),
    );
    assert_eq!(r["transitions"], 1, "{r}");
    let first = r["elements"][0].as_str().unwrap();
    let g = ok(json!({"op":"get","session":s,"guid":first}));
    assert!(g.to_string().contains("TRANSITION"), "{g}");
    let pf = ok(json!({"op":"ports","session":s,"guid":first}));
    let ds: Vec<f64> = pf["ports"].as_array().unwrap().iter().map(|p| p["diameter"].as_f64().unwrap()).collect();
    assert!(ds.iter().any(|d| (d - 0.11).abs() < 1e-9) && ds.iter().any(|d| (d - 0.05).abs() < 1e-9), "{pf}");
    let c = mep(s);
    assert_eq!(c["errors"], 0, "{c}");
    assert!(c["counts"]["size_mismatch"].is_null(), "the transition takes the sizes: {c}");
    // without auto_adapter the run is made and the reply says a transition is needed
    let r = edit(
        s,
        "add_run",
        None,
        json!({"preset":"run_sewer_50","from":port(s, &wc2, "Waste"),"path":[[0,4.5,0.1],[1.5,6.0,0.05]]}),
    );
    assert_eq!(r["adapter_needed"][0]["diameters"], json!([0.11, 0.05]), "{r}");
    assert!(mep(s)["counts"]["size_mismatch"].as_u64().unwrap() >= 1);
}

// ------------------------------------------------------------------------------------------------ port_at

#[test]
fn a_touch_finds_the_nearest_free_port() {
    let _g = setup();
    let s = new_model();
    let wc = edit(s, "add_preset", None, json!({"preset":"toilet","at":[0,0]}))["guid"].as_str().unwrap().to_string();
    let w = ports(s, &wc)["ports"].as_array().unwrap().iter().find(|p| p["name"] == "Waste").unwrap().clone();
    let at: Vec<f64> = w["at"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let hit = ok(json!({"op":"port_at","session":s,"x":at[0] + 0.02,"y":at[1],"z":at[2]}));
    assert_eq!(hit["port"]["guid"], w["guid"], "{hit}");
    assert!((hit["distance"].as_f64().unwrap() - 0.02).abs() < 1e-9, "{hit}");
    let miss = ok(json!({"op":"port_at","session":s,"x":at[0] + 1.0,"y":at[1],"z":at[2]}));
    assert!(miss["port"].is_null(), "{miss}");
    let wide = ok(json!({"op":"port_at","session":s,"x":at[0] + 1.0,"y":at[1],"z":at[2],"tol":2.0}));
    assert!(wide["port"].is_object(), "{wide}");
}

// ------------------------------------------------------------------------------------------------ 12.6

#[test]
fn the_first_new_element_in_a_model_from_sikkatu_says_it_will_not_go_back() {
    let _g = setup();
    let dir = DIR.get().unwrap().join("house-1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("folder.json"), r#"{"title":"House 1","source":"sikkatu","published_at":"2026-12-12T10:00:00Z"}"#).unwrap();
    let made = new_model();
    ok(json!({"op":"save","session":made,"file":"house-1/model.ifc"}));
    let s = ok(json!({"op":"open","file":"house-1/model.ifc"}))["session"].as_u64().unwrap();
    // a change of what is there says nothing; the first new element says it once
    let w = edit(s, "add_wall", None, json!({"start":[0,0],"end":[4,0],"thickness":0.2,"height":2.8}));
    assert_eq!(w["sikkatu_notice"]["reason"], "sikkatu_roundtrip", "{w}");
    let w2 = edit(s, "add_wall", None, json!({"start":[4,0],"end":[4,3],"thickness":0.2,"height":2.8}));
    assert!(w2["sikkatu_notice"].is_null(), "once a session: {w2}");
    // a model of another folder says nothing
    ok(json!({"op":"save","session":made,"file":"plain.ifc"}));
    let p = ok(json!({"op":"open","file":"plain.ifc"}))["session"].as_u64().unwrap();
    let w3 = edit(p, "add_wall", None, json!({"start":[0,0],"end":[4,0],"thickness":0.2,"height":2.8}));
    assert!(w3["sikkatu_notice"].is_null(), "{w3}");
}

// ------------------------------------------------------------------------------------------------ 12.1

fn port_at(s: u64, element: &str, name: &str) -> Vec<f64> {
    ports(s, element)["ports"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap()["at"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

fn end_ports(s: u64, element: &str) -> Vec<Vec<f64>> {
    ports(s, element)["ports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["at"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect())
        .collect()
}

fn near(a: &[f64], b: &[f64]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

fn rev(s: u64) -> Value {
    ok(json!({"op":"status","session":s}))["rev"].clone()
}

/// A pump at the origin and a hot-water pipe from its outlet along +x to (3, 0), then to (3, 3) when `bend`.
fn pump_and_pipe(s: u64, bend: bool) -> (String, Value) {
    let pump = edit(s, "add_preset", None, json!({"preset":"pump","at":[0,0]}))["guid"].as_str().unwrap().to_string();
    let out = port_at(s, &pump, "Out");
    let mut path = vec![json!([3.0, 0.0, out[2]])];
    if bend {
        path.push(json!([3.0, 3.0, out[2]]));
    }
    let r = edit(s, "add_run", None, json!({"preset":"run_hot_water","profile":{"circle":0.025},"from":port(s, &pump, "Out"),"path":path}));
    (pump, r)
}

#[test]
fn a_move_along_the_pipe_lengthens_only_the_first_segment() {
    let _g = setup();
    let s = new_model();
    let (pump, r) = pump_and_pipe(s, false);
    let seg = r["elements"][0].as_str().unwrap().to_string();
    let far = end_ports(s, &seg).into_iter().max_by(|a, b| a[0].total_cmp(&b[0])).unwrap();
    let d = edit(s, "move", Some(&pump), json!({"dx":-0.5,"drag_runs":true}));
    assert_eq!(d["dragged"]["stretched"], 1, "{d}");
    assert_eq!(d["dragged"]["moved"], 0, "{d}");
    let ends = end_ports(s, &seg);
    assert!(ends.iter().any(|e| near(e, &far)), "the far end stays: {ends:?}");
    let out = port_at(s, &pump, "Out");
    assert!(ends.iter().any(|e| near(e, &out)), "the near end follows the outlet: {ends:?} {out:?}");
    assert_eq!(mep(s)["errors"], 0);
    // without drag_runs the pipe stays and the joint opens, as before
    edit(s, "move", Some(&pump), json!({"dy":0.2}));
    assert_eq!(mep(s)["errors"], 1);
}

#[test]
fn a_move_across_the_pipe_carries_the_segment_and_the_bend_and_the_next_segment_gives() {
    let _g = setup();
    let s = new_model();
    let (pump, r) = pump_and_pipe(s, true);
    let els: Vec<String> = r["elements"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    assert_eq!(els.len(), 3, "segment, bend, segment: {r}");
    let last_far = end_ports(s, &els[2]).into_iter().max_by(|a, b| a[1].total_cmp(&b[1])).unwrap();
    let bend_before = end_ports(s, &els[1]);
    let d = edit(s, "move", Some(&pump), json!({"dy":-0.4,"drag_runs":true}));
    assert_eq!(d["dragged"]["moved"], 1, "the bend: {d}");
    assert_eq!(d["dragged"]["stretched"], 1, "the second segment: {d}");
    let bend_after = end_ports(s, &els[1]);
    for (a, b) in bend_before.iter().zip(&bend_after) {
        assert!(near(&[a[0], a[1] - 0.4, a[2]], b), "the bend moved by the shift: {a:?} -> {b:?}");
    }
    assert!(end_ports(s, &els[2]).iter().any(|e| near(e, &last_far)), "the far end stays");
    assert_eq!(mep(s)["errors"], 0, "{}", mep(s));
    // and back with undo: one step
    ok(json!({"op":"undo","session":s}));
    assert_eq!(end_ports(s, &els[1]), bend_before);
}

#[test]
fn a_ring_of_four_segments_and_four_bends_follows_its_pump() {
    let _g = setup();
    let s = new_model();
    let pump = edit(s, "add_preset", None, json!({"preset":"pump","at":[0,0]}))["guid"].as_str().unwrap().to_string();
    let z = port_at(s, &pump, "Out")[2];
    let r = edit(
        s,
        "add_run",
        None,
        json!({"preset":"run_hot_water","profile":{"circle":0.025},"from":port(s, &pump, "Out"),"to":port(s, &pump, "In"),
            "path":[[2,0,z],[2,2,z],[-2,2,z],[-2,0,z]]}),
    );
    assert_eq!(r["fittings"], 4, "{r}");
    for (dx, dy, dz) in [(0.3, 0.0, 0.0), (0.0, 0.3, 0.0), (0.2, -0.1, 0.25)] {
        let d = edit(s, "move", Some(&pump), json!({"dx":dx,"dy":dy,"dz":dz,"drag_runs":true}));
        assert!(d["dragged"].is_object(), "{d}");
        let c = mep(s);
        assert_eq!(c["errors"], 0, "after ({dx}, {dy}, {dz}): {c}");
    }
}

#[test]
fn a_move_the_network_cannot_follow_is_refused_and_changes_nothing() {
    let _g = setup();
    let s = new_model();
    let pump = edit(s, "add_preset", None, json!({"preset":"pump","at":[0,0]}))["guid"].as_str().unwrap().to_string();
    let (o, i) = (port_at(s, &pump, "Out"), port_at(s, &pump, "In"));
    // a valve sitting on both ports of the pump: one rigid element reached by two ways
    let v = edit(
        s,
        "add_element",
        None,
        json!({"class":"IfcValve","at":[0,0],"shape":{"box":{"size":[0.1,0.1,0.1]}},"system":false,"ports":[
            {"name":"A","at":[o[0],o[1],o[2]],"dir":[-1,0,0],"flow":"SINK","kind":"PIPE","system":"DOMESTICHOTWATER","diameter":0.025},
            {"name":"B","at":[i[0],i[1],i[2]],"dir":[1,0,0],"flow":"SOURCE","kind":"PIPE","system":"DOMESTICHOTWATER","diameter":0.025}]}),
    )["guid"]
        .as_str()
        .unwrap()
        .to_string();
    edit(s, "connect", Some(&port(s, &pump, "Out")), json!({"to":port(s, &v, "A")}));
    edit(s, "connect", Some(&port(s, &pump, "In")), json!({"to":port(s, &v, "B")}));
    let before = rev(s);
    let e = refused(
        json!({"op":"edit","session":s,"action":"rotate","target":pump,"params":{"deg":90,"drag_runs":true}}),
        "edit_failed",
        "run_follow_failed",
    );
    assert!(e["details"]["gap"].as_f64().unwrap() > 0.005, "{e}");
    assert_eq!(rev(s), before);
    assert!(near(&port_at(s, &pump, "Out"), &o), "the pump is where it was");
}

#[test]
fn a_segment_pushed_inside_out_is_refused_and_one_pushed_to_nothing_goes() {
    let _g = setup();
    let s = new_model();
    let pump = edit(s, "add_preset", None, json!({"preset":"pump","at":[0,0]}))["guid"].as_str().unwrap().to_string();
    let out = port_at(s, &pump, "Out");
    let r = edit(
        s,
        "add_run",
        None,
        json!({"preset":"run_hot_water","profile":{"circle":0.025},"from":port(s, &pump, "Out"),"path":[[out[0] + 0.5, 0.0, out[2]]]}),
    );
    let seg = r["elements"][0].as_str().unwrap().to_string();
    refused(
        json!({"op":"edit","session":s,"action":"move","target":pump,"params":{"dx":0.6,"drag_runs":true}}),
        "edit_failed",
        "run_too_short",
    );
    let d = edit(s, "move", Some(&pump), json!({"dx":0.5,"drag_runs":true}));
    assert_eq!(d["dragged"]["removed"], 1, "{d}");
    assert!(d["deleted"].as_array().unwrap().iter().any(|g| g == &json!(seg)), "{d}");
}

/// A riser with a toilet on each of two floors, 2 m from it: `[upper toilet, lower toilet, upper tee, lower tee, riser piece]`.
fn two_toilets(s: u64) -> [String; 5] {
    let text = |v: &Value| v.as_str().unwrap_or_else(|| panic!("{v}")).to_string();
    let mut riser = text(&edit(s, "add_run", None, json!({"preset":"run_sewer_110","path":[[2.3,0,5.0],[2.3,0,-1.0]],"slope":0,"system_name":"Sewer"}))["guid"]);
    let mut out: Vec<String> = Vec::new();
    let mut tees = Vec::new();
    for z in [3.0, 0.0] {
        let wc = text(&edit(s, "add_preset", None, json!({"preset":"toilet","at":[0,0,z],"rotation":-90}))["guid"]);
        let waste = port_at(s, &wc, "Waste");
        assert!((waste[0] - 0.3).abs() < 1e-6 && waste[1].abs() < 1e-6, "{waste:?}");
        // the tee as much lower as 2 % of the way to it
        let r = json!({"at": [2.3, 0, waste[2] - 0.036], "branch_dir": [-1, 0, 0]});
        let tee = edit(s, "split_run", Some(&riser), r);
        let t = text(&tee["tee"]);
        riser = text(&tee["segments"][1]);
        let free = ports(s, &t)["ports"].as_array().unwrap().iter().find(|p| p["connected_to"].is_null()).unwrap().clone();
        let end: Vec<f64> = free["at"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        edit(s, "add_run", None, json!({"preset":"run_sewer_110","from":port(s, &wc, "Waste"),"to":free["guid"],"slope":0,"path":[[1.0, 0.0, waste[2] + (end[2] - waste[2]) * 0.7 / (end[0] - 0.3)]],"as_given":true}));
        out.push(wc);
        tees.push(t);
    }
    out.append(&mut tees);
    out.push(riser);
    out.try_into().unwrap()
}

/// A fixture that is moved takes its own branch along: the riser, its tees and the fixtures of the other floors stay.
#[test]
fn a_moved_toilet_leaves_the_riser_where_it_is() {
    let _g = setup();
    let s = new_model();
    let [upper, lower, tee, low_tee, riser] = two_toilets(s);
    assert_eq!(mep(s)["errors"], 0, "{}", mep(s));
    let places = |s: u64| -> Vec<Vec<Vec<f64>>> { [&lower, &tee, &low_tee, &riser].iter().map(|g| end_ports(s, g)).collect() };
    let before = places(s);
    // across the drain, along it both ways, and turned round
    for (n, (action, how)) in [("move", json!({"dy": 0.3})), ("move", json!({"dx": 0.5})), ("move", json!({"dx": -0.2, "dy": -0.3})), ("rotate", json!({"deg": 45}))].into_iter().enumerate() {
        let mut p = how.clone();
        p["drag_runs"] = json!(true);
        let d = edit(s, action, Some(&upper), p);
        let laid = &d["laid"][0];
        assert_eq!(laid["to"], json!(tee), "{how}: {d}");
        let slope = laid["slope"].as_f64().unwrap();
        assert!((0.0095..0.05).contains(&slope), "{how}: {slope}");
        for (a, b) in before.iter().flatten().zip(places(s).iter().flatten()) {
            assert!(near(a, b), "{how}: {a:?} -> {b:?}");
        }
        let c = mep(s);
        let bad: Vec<&Value> = c["findings"].as_array().unwrap().iter().filter(|f| ["gap", "runs_uphill", "slope_too_small", "bend_too_tight", "piece_too_short"].contains(&f["kind"].as_str().unwrap())).collect();
        assert!(bad.is_empty(), "{n} {how}: {bad:?}");
        assert_eq!(c["errors"], 0, "{how}: {c}");
    }
    // one step of the history takes the toilet and its branch back
    let then = end_ports(s, &upper);
    edit(s, "move", Some(&upper), json!({"dy": 0.2, "drag_runs": true}));
    ok(json!({"op":"undo","session":s}));
    assert_eq!(end_ports(s, &upper), then);
    assert_eq!(mep(s)["errors"], 0);
}

#[test]
fn a_toilet_without_room_or_height_for_its_drain_does_not_move() {
    let _g = setup();
    let s = new_model();
    let [upper, ..] = two_toilets(s);
    let at = rev(s);
    // 36 mm of fall carry a drain of 110 mm no further than 3.6 m
    let e = refused(json!({"op":"edit","session":s,"action":"move","target":upper,"params":{"dx":-3.0,"drag_runs":true}}), "edit_failed", "run_follow_failed");
    assert!(e["msg"].as_str().unwrap().contains("m to fall, it needs"), "{e}");
    // too near the riser for two bends
    let e = refused(json!({"op":"edit","session":s,"action":"move","target":upper,"params":{"dx":1.6,"dy":0.1,"drag_runs":true}}), "edit_failed", "run_follow_failed");
    assert_eq!(e["details"]["why"], "no_room", "{e}");
    assert_eq!(rev(s), at, "nothing has changed");
}

/// The branch goes through a wall: its opening and its sleeve are where the new branch passes, the others stay.
#[test]
fn the_opening_of_a_branch_goes_with_it() {
    let _g = setup();
    let s = new_model();
    let [upper, ..] = two_toilets(s);
    edit(s, "add_wall", None, json!({"start":[1.2,-2],"end":[1.2,2],"thickness":0.2,"height":6.0}));
    let made = edit(s, "add_penetrations", None, json!({}));
    assert_eq!(made["openings"], 2, "{made}");
    let table = |s: u64| -> Vec<(i64, i64)> {
        let t = ok(json!({"op":"penetration_table","session":s}));
        let mut rows: Vec<(i64, i64)> = t["rows"].as_array().unwrap().iter().map(|r| (r["axis_z_mm"].as_f64().unwrap() as i64, r["offset_mm"].as_f64().unwrap() as i64)).collect();
        rows.sort();
        rows
    };
    let before = table(s);
    let d = edit(s, "move", Some(&upper), json!({"dy": 0.4, "drag_runs": true}));
    let after = table(s);
    assert_eq!(after.len(), 2, "{d}");
    assert_eq!(before[0], after[0], "the opening of the lower floor");
    let now = ok(json!({"op":"penetrations","session":s}));
    assert_eq!((&now["total"], &now["without_opening"]), (&json!(2), &json!(0)), "{now}");
}
