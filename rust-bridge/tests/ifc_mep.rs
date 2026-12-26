// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stage C10: a model from nothing, elements of any class, ready elements of the palette with their types and ports,
// runs of pipes and ducts with their bends, connections, systems, and the reading of a network, through the global
// API as an agent sends it. Every edit here runs with the validator on: a change that adds a validation error is
// refused, so a successful call is also a valid model.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::call;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-ifcmep-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        for (name, rel) in [
            ("fzk.ifc", "ref_ifc/AC20-FZK-Haus.ifc"),
            ("clinic.ifc", "mep_ifc/Clinic_HVAC.ifc"),
        ] {
            let src = data(rel);
            assert!(src.exists(), "fixture missing: {rel} (run tests/data/fetch_samples.py)");
            std::fs::copy(&src, d.join(name)).unwrap();
        }
        d
    });
    ok(json!({"op":"close_all"}));
    (guard, dir.clone())
}

fn ask(req: Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), true);
    (
        s,
        serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")),
    )
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(req.clone());
    assert_eq!(s, 200, "{req} -> {v}");
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

fn fail(req: Value, code: &str) -> Value {
    let (_, v) = ask(req.clone());
    assert_eq!(v["error"]["code"].as_str(), Some(code), "{req} -> {v}");
    v
}

/// An edit with the validator on; it must add no validation error.
fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    let d = ok(r);
    assert_eq!(
        d["validate"]["new_errors"], 0,
        "{action}: the validator found new errors: {d}"
    );
    d
}

fn new_model() -> u64 {
    ok(json!({"op":"new_ifc","name":"Дом","storeys":[{"name":"Этаж 1","elevation":0},{"name":"Этаж 2","elevation":3.2}]}))["session"]
        .as_u64()
        .unwrap()
}

fn bbox(s: u64, guid: &str) -> [f64; 6] {
    let d = ok(json!({"op":"bbox","session":s,"guid":guid}));
    let a = d["bbox"].as_array().unwrap();
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}

fn total(s: u64, class: &str) -> u64 {
    ok(json!({"op":"find","session":s,"selector":class,"limit":1}))["total"]
        .as_u64()
        .unwrap()
}

fn near(a: &[f64], b: &[f64], tol: f64) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

fn port_at(ports: &Value, name: &str) -> Vec<f64> {
    ports["ports"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no port {name} in {ports}"))["at"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

fn port_guid(ports: &Value, name: &str) -> String {
    ports["ports"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap()["guid"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn a_new_model_is_valid_has_its_storeys_and_saves() {
    let (_g, dir) = setup();
    let d = ok(
        json!({"op":"new_ifc","name":"Дом 'A'","units":"mm","storeys":[{"name":"Этаж 1","elevation":0},{"name":"Этаж 2","elevation":3.2}]}),
    );
    let s = d["session"].as_u64().unwrap();
    assert_eq!(d["storeys"].as_array().unwrap().len(), 2, "{d}");
    let v = ok(json!({"op":"validate","session":s}));
    assert_eq!(
        (v["counts"]["errors"].as_u64(), v["conformant"].as_bool()),
        (Some(0), Some(true)),
        "{v}"
    );
    assert_eq!(total(s, "IfcBuildingStorey"), 2);
    let st = ok(json!({"op":"storeys","session":s}));
    assert_eq!(
        (
            st["storeys"][0]["z"].as_f64(),
            st["storeys"][1]["z"].as_f64(),
            st["storeys"][1]["name"].as_str()
        ),
        (Some(0.0), Some(3.2), Some("Этаж 2")),
        "{st}"
    );
    // a wall goes in at once, on the second storey, in metres although the file counts millimetres
    let w = edit(
        s,
        "add_wall",
        None,
        json!({"start":[0,0],"end":[4,0],"thickness":0.2,"height":3,"storey":d["storeys"][1]}),
    );
    let b = bbox(s, w["created"][0].as_str().unwrap());
    assert!(near(&b, &[0.0, -0.1, 3.2, 4.0, 0.1, 6.2], 1e-6), "{b:?}");
    let out = dir.join("new.ifc");
    let saved = ok(json!({"op":"save","session":s,"path":out.to_str().unwrap()}));
    assert_eq!(saved["unsaved"], false, "{saved}");
    let again = ok(json!({"op":"open","path":out.to_str().unwrap()}))["session"]
        .as_u64()
        .unwrap();
    assert_eq!(total(again, "IfcWall"), 1);
    let project = ok(json!({"op":"find","session":again,"selector":"IfcProject","limit":1}));
    assert_eq!(project["items"][0]["name"], "Дом 'A'", "{project}");
    fail(json!({"op":"new_ifc","units":"ft"}), "bad_args");
}

#[test]
fn any_class_takes_any_of_the_shapes() {
    let (_g, _d) = setup();
    let s = new_model();
    let cases = [
        (
            json!({"class":"IfcBuildingElementProxy","at":[1,1],"shape":{"box":{"size":[1,2,0.5]}}}),
            [0.5, 0.0, 0.0, 1.5, 2.0, 0.5],
        ),
        (
            json!({"class":"IfcTank","predefined_type":"STORAGE","at":[5,5],"elevation":0.1,"shape":{"cylinder":{"diameter":0.6,"height":1.5}}}),
            [4.7, 4.7, 0.1, 5.3, 5.3, 1.6],
        ),
        (
            json!({"class":"IfcPlate","at":[0,0,1],"rotation":90,"shape":{"extrude":{"profile":{"rect":[2,0.1]},"height":0.5}}}),
            [-0.05, -1.0, 1.0, 0.05, 1.0, 1.5],
        ),
        (
            json!({"class":"IfcPipeSegment","predefined_type":"RIGIDSEGMENT","shape":{"segment":{"start":[0,0,2],"end":[3,4,2],"profile":{"circle":0.1}}}}),
            [-0.04, -0.03, 1.95, 3.04, 4.03, 2.05],
        ),
        (
            json!({"class":"IfcReinforcingBar","shape":{"sweep":{"path":[[0,0,0],[2,0,0],[2,0,1]],"diameter":0.02}}}),
            [0.0, -0.01, -0.01, 2.01, 0.01, 1.0],
        ),
        (
            json!({"class":"IfcCovering","predefined_type":"FLOORING","elevation":0,"shape":{"outline":{"points":[[0,0],[4,0],[4,3],[0,3]],"thickness":0.05}}}),
            [0.0, 0.0, 0.0, 4.0, 3.0, 0.05],
        ),
        (
            json!({"class":"IfcRailing","predefined_type":"GUARDRAIL","shape":{"linear":{"start":[0,0],"end":[0,2],"width":0.05,"height":1.0,"base":0.1}}}),
            [-0.025, 0.0, 0.1, 0.025, 2.0, 1.1],
        ),
        (
            json!({"class":"IfcStair","predefined_type":"STRAIGHT_RUN_STAIR","shape":{"stair":{"start":[0,0],"end":[3,0],"width":1.0,"height":1.8,"steps":10}}}),
            [0.0, -0.5, 0.0, 3.0, 0.5, 1.8],
        ),
        (
            json!({"class":"IfcFurniture","predefined_type":"TABLE","at":[2,2],"shape":{"mesh":{"vertices":[[0,0,0],[1,0,0],[0,1,0],[0,0,1]],"faces":[[0,2,1],[0,1,3],[0,3,2],[1,2,3]]}}}),
            [2.0, 2.0, 0.0, 3.0, 3.0, 1.0],
        ),
    ];
    for (p, want) in cases {
        let d = edit(s, "add_element", None, p.clone());
        let g = d["guid"].as_str().unwrap_or_else(|| panic!("{d}"));
        let b = bbox(s, g);
        assert!(near(&b, &want, 2e-3), "{p} -> {b:?}, want {want:?}");
        assert_eq!(d["class"], p["class"], "{d}");
    }
    let mr = ok(json!({"op":"mesh_report","session":s}));
    assert_eq!(mr["totals"]["failed"], 0, "{mr}");
    // what is refused, and why
    for (p, code) in [
        (
            json!({"class":"IfcElement","at":[0,0],"shape":{"box":{"size":[1,1,1]}}}),
            "bad_args",
        ),
        (
            json!({"class":"IfcOpeningElement","at":[0,0],"shape":{"box":{"size":[1,1,1]}}}),
            "bad_args",
        ),
        (
            json!({"class":"IfcPump","predefined_type":"NOPE","at":[0,0],"shape":{"box":{"size":[1,1,1]}}}),
            "bad_args",
        ),
        (
            json!({"class":"IfcPump","predefined_type":"USERDEFINED","at":[0,0],"shape":{"box":{"size":[1,1,1]}}}),
            "bad_args",
        ),
        (json!({"class":"IfcPump","shape":{"box":{"size":[1,1,1]}}}), "bad_args"),
        (json!({"class":"IfcPump","at":[0,0],"shape":{"sphere":1}}), "bad_args"),
    ] {
        fail(json!({"op":"edit","session":s,"action":"add_element","params":p}), code);
    }
}

#[test]
fn a_preset_brings_its_type_its_ports_and_a_system() {
    let (_g, _d) = setup();
    let s = new_model();
    let pal = ok(json!({"op":"palette","lang":"ru"}));
    assert!(pal["total"].as_u64().unwrap() >= 50, "{pal}");
    let a = edit(
        s,
        "add_preset",
        None,
        json!({"preset":"vrf_wall","at":[2,3],"rotation":90}),
    );
    assert_eq!(a["class"], "IfcUnitaryEquipment", "{a}");
    let unit = a["guid"].as_str().unwrap().to_string();
    // the box stands at 2.2 m, turned a quarter: 0.22 wide along x, 0.9 along y
    let b = bbox(s, &unit);
    assert!(near(&b, &[1.89, 2.55, 2.2, 2.11, 3.45, 2.5], 1e-3), "{b:?}");
    let ports = ok(json!({"op":"ports","session":s,"guid":unit}));
    assert_eq!(
        (ports["total"].as_u64(), ports["free"].as_u64()),
        (Some(3), Some(3)),
        "{ports}"
    );
    // the liquid port is 0.4 m from the middle across the face, 0.11 m behind it, 6 cm up: turned with the unit
    assert!(near(&port_at(&ports, "Liquid"), &[1.89, 2.6, 2.26], 1e-6), "{ports}");
    let liquid = ports["ports"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Liquid")
        .unwrap();
    assert_eq!(
        (
            liquid["kind"].as_str(),
            liquid["system_type"].as_str(),
            liquid["flow"].as_str()
        ),
        (Some("PIPE"), Some("REFRIGERATION"), Some("SOURCEANDSINK"))
    );
    assert!(
        (liquid["diameter"].as_f64().unwrap() - 0.00635).abs() < 1e-9,
        "{liquid}"
    );
    assert!(
        near(
            &liquid["dir"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect::<Vec<_>>(),
            &[-1.0, 0.0, 0.0],
            1e-9
        ),
        "{liquid}"
    );
    // its systems were made: refrigerant and drainage, one each
    let sys = ok(json!({"op":"systems","session":s}));
    assert_eq!(sys["total"], 2, "{sys}");
    // a second unit of the same size shares the type (and its geometry); another size gets its own type
    let b2 = edit(s, "add_preset", None, json!({"preset":"vrf_wall","at":[6,3]}));
    assert_eq!(b2["type"], a["type"], "{b2}");
    let c = edit(
        s,
        "add_preset",
        None,
        json!({"preset":"vrf_wall","at":[9,3],"size":[1.1,0.25,0.32]}),
    );
    assert_ne!(c["type"], a["type"], "{c}");
    let bc = bbox(s, c["guid"].as_str().unwrap());
    assert!(
        near(&[bc[3] - bc[0], bc[4] - bc[1], bc[5] - bc[2]], &[1.1, 0.25, 0.32], 1e-3),
        "{bc:?}"
    );
    assert_eq!(total(s, "IfcUnitaryEquipmentType"), 2);
    // the systems are reused, not made again
    assert_eq!(ok(json!({"op":"systems","session":s}))["total"], 2);
    // every kind of preset can be placed
    for (id, extra) in [
        ("toilet", json!({"at":[1,8]})),
        ("run_cold_water", json!({"path":[[0,10],[3,10],[3,12]]})),
        ("roof_slab", json!({"points":[[0,0],[10,0],[10,8],[0,8]]})),
        ("railing", json!({"start":[0,0],"end":[3,0]})),
        ("stair", json!({"start":[0,5],"end":[3.4,5]})),
        ("pile", json!({"at":[0,0]})),
    ] {
        let mut p = extra.clone();
        p["preset"] = json!(id);
        edit(s, "add_preset", None, p);
    }
    fail(
        json!({"op":"edit","session":s,"action":"add_preset","params":{"preset":"nope","at":[0,0]}}),
        "bad_args",
    );
}

#[test]
fn a_run_joins_two_units_with_bends_and_the_network_reads_through() {
    let (_g, _d) = setup();
    let s = new_model();
    let outdoor = edit(s, "add_preset", None, json!({"preset":"vrf_outdoor","at":[0,0]}))["guid"]
        .as_str()
        .unwrap()
        .to_string();
    let indoor = edit(
        s,
        "add_preset",
        None,
        json!({"preset":"vrf_wall","at":[6,4],"rotation":180}),
    )["guid"]
        .as_str()
        .unwrap()
        .to_string();
    let po = ok(json!({"op":"ports","session":s,"guid":outdoor}));
    let pi = ok(json!({"op":"ports","session":s,"guid":indoor}));
    let (from, to) = (port_guid(&po, "Liquid"), port_guid(&pi, "Liquid"));
    // up to 2.7 m, along x, along y, down to the indoor unit's port
    let r = edit(
        s,
        "add_run",
        None,
        json!({"preset":"run_refrigerant_liquid","from":from,"to":to,"path":[[0.3,1.0],[6.4,1.0]]}),
    );
    let segs = r["segments"].as_u64().unwrap();
    let fits = r["fittings"].as_u64().unwrap();
    assert!(segs >= 4 && fits == segs - 1, "{r}");
    assert_eq!(r["start"]["connected_to"], json!(from), "{r}");
    assert_eq!(r["end"]["connected_to"], json!(to), "{r}");
    // the network: from the outdoor unit, every segment and bend, then the indoor unit
    let t = ok(json!({"op":"trace","session":s,"guid":outdoor}));
    let guids: Vec<&str> = t["elements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["guid"].as_str().unwrap())
        .collect();
    assert!(guids.contains(&indoor.as_str()), "{t}");
    assert_eq!(guids.len() as u64, 2 + segs + fits, "{t}");
    let pipe_len = t["length_by_class"]["IfcPipeSegment"].as_f64().unwrap();
    assert!(pipe_len > 0.0 && pipe_len < r["length"].as_f64().unwrap(), "{t} {r}");
    // every segment and bend has a body the mesher reads
    let mr = ok(json!({"op":"mesh_report","session":s}));
    assert_eq!(mr["totals"]["failed"], 0, "{mr}");
    assert!(mr["verdict"].is_null(), "{mr}");
    let bend = r["elements"][1].as_str().unwrap();
    let bb = bbox(s, bend);
    assert!(bb[3] - bb[0] > 0.0 && bb[5] - bb[2] > 0.0, "{bb:?}");
    // no gaps; the open ports are the ones nobody connected (gas and condensate)
    let c = ok(json!({"op":"mep_check","session":s}));
    assert_eq!(c["errors"], 0, "{c}");
    assert_eq!(c["counts"]["open_port"], 3, "{c}");
    assert!(
        c["counts"]["size_mismatch"].as_u64().unwrap_or(0) >= 1,
        "9.52 meets 6.35 at the indoor unit: {c}"
    );
    // the run joined the refrigerant system of the units
    let sys = ok(json!({"op":"systems","session":s}));
    let refr = sys["systems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["predefined_type"] == "REFRIGERATION")
        .unwrap();
    assert_eq!(refr["elements"].as_u64().unwrap(), 2 + segs + fits, "{sys}");
    // moving a unit away opens a gap, which the check names
    edit(s, "move", Some(&indoor), json!({"dx":0.5}));
    let c = ok(json!({"op":"mep_check","session":s}));
    assert_eq!(c["errors"], 1, "{c}");
    // deleting it takes its ports and their connections: the run's end is free again
    let d = edit(s, "delete", Some(&indoor), json!({}));
    assert!(d["deleted"].as_array().unwrap().len() >= 4, "{d}");
    let c = ok(json!({"op":"mep_check","session":s}));
    assert_eq!(c["errors"], 0, "{c}");
    assert_eq!(
        c["counts"]["open_port"], 2,
        "the run's end and the outdoor unit's gas port: {c}"
    );
}

#[test]
fn a_sewer_falls_snaps_to_free_ports_and_undo_gives_the_file_back() {
    let (_g, dir) = setup();
    let s = new_model();
    let wc = edit(s, "add_preset", None, json!({"preset":"toilet","at":[1,1]}))["guid"]
        .as_str()
        .unwrap()
        .to_string();
    let waste = port_at(&ok(json!({"op":"ports","session":s,"guid":wc})), "Waste");
    let before = dir.join("before.ifc");
    ok(json!({"op":"save","session":s,"path":before.to_str().unwrap()}));
    // the path starts 5 cm from the waste port: snapped to it; then away at 45 degrees (a bend sewage has) with 2 % fall
    let r = edit(
        s,
        "add_run",
        None,
        json!({"preset":"run_sewer_110","snap":0.1,"path":[[waste[0] + 0.03, waste[1] + 0.04, waste[2]],[1.0,2.0,0.1],[4.0,5.0,0.1]]}),
    );
    assert!(r["start"]["connected_to"].is_string(), "{r}");
    let path = r["path"].as_array().unwrap();
    let first = path[0]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect::<Vec<_>>();
    assert!(near(&first, &waste, 1e-6), "{r}");
    let z: Vec<f64> = path.iter().map(|p| p[2].as_f64().unwrap()).collect();
    assert!(z.windows(2).all(|w| w[1] <= w[0] + 1e-9), "a sewer never rises: {z:?}");
    let last = path.last().unwrap();
    assert!((last[0].as_f64().unwrap() - 4.0).abs() < 1e-9, "{r}");
    // undo: the model is the one that was saved, byte for byte
    ok(json!({"op":"undo","session":s}));
    let after = dir.join("after.ifc");
    ok(json!({"op":"save","session":s,"path":after.to_str().unwrap()}));
    assert_eq!(std::fs::read(&before).unwrap(), std::fs::read(&after).unwrap());
}

#[test]
fn ports_and_connections_by_hand_and_systems_by_name() {
    let (_g, _d) = setup();
    let s = new_model();
    let a = edit(
        s,
        "add_element",
        None,
        json!({"class":"IfcPump","predefined_type":"CIRCULATOR","at":[0,0],"shape":{"box":{"size":[0.2,0.2,0.2]}},
        "ports":[{"name":"Out","at":[0.1,0,0.1],"dir":[1,0,0],"flow":"SOURCE","kind":"PIPE","system_type":"DOMESTICHOTWATER","diameter":0.025}],
        "props":{"SKT_Notes":{"NominalRotationSpeed":2800}}}),
    );
    let pump = a["guid"].as_str().unwrap().to_string();
    let b = edit(
        s,
        "add_element",
        None,
        json!({"class":"IfcValve","predefined_type":"ISOLATING","at":[0.5,0],"shape":{"box":{"size":[0.1,0.1,0.1]}},"system":false}),
    );
    let valve = b["guid"].as_str().unwrap().to_string();
    assert!(b["systems"].is_null(), "no ports, no system asked: {b}");
    // a port added later, in world coordinates
    let p = edit(
        s,
        "add_port",
        Some(&valve),
        json!({"at":[0.45,0,0.05],"dir":[-1,0,0],"flow":"SINK","kind":"PIPE","diameter":0.025}),
    );
    let vp = p["port"].as_str().unwrap().to_string();
    let pp = port_guid(&ok(json!({"op":"ports","session":s,"guid":pump})), "Out");
    let c = edit(s, "connect", Some(&pp), json!({"to":vp}));
    assert!(
        (c["gap"].as_f64().unwrap() - (0.35f64.powi(2) + 0.05f64.powi(2)).sqrt()).abs() < 1e-6,
        "{c}"
    );
    assert!(c["warning"].is_string(), "{c}");
    fail(
        json!({"op":"edit","session":s,"action":"connect","target":pp,"params":{"to":vp}}),
        "bad_args",
    );
    edit(s, "disconnect", Some(&vp), json!({}));
    assert_eq!(ok(json!({"op":"ports","session":s,"guid":valve}))["free"], 1);
    // a system by hand: the valve goes in and out of it
    let sy = edit(
        s,
        "add_system",
        None,
        json!({"name":"T3","predefined_type":"DOMESTICHOTWATER","long_name":"Горячая вода"}),
    );
    let sys = sy["guid"].as_str().unwrap().to_string();
    edit(s, "assign_system", Some(&sys), json!({"elements":[valve]}));
    let list = ok(json!({"op":"systems","session":s}));
    let t3 = list["systems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == "T3")
        .unwrap()
        .clone();
    assert_eq!(t3["elements"], 1, "{list}");
    let with = ok(json!({"op":"systems","session":s,"members":true}));
    let t3m = with["systems"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == "T3")
        .unwrap()
        .clone();
    assert_eq!(t3m["members"], json!([valve]), "{with}");
    // two systems of one type: a new element with a hot water port joins neither and says so
    let d = edit(
        s,
        "add_element",
        None,
        json!({"class":"IfcValve","at":[1,0],"shape":{"box":{"size":[0.1,0.1,0.1]}},"ports":[{"at":[0,0,0],"system_type":"DOMESTICHOTWATER"}]}),
    );
    assert_eq!(d["system_ambiguous"], json!(["DOMESTICHOTWATER"]), "{d}");
    edit(s, "unassign_system", Some(&sys), json!({"elements":[valve]}));
    let list = ok(json!({"op":"systems","session":s}));
    assert_eq!(
        list["systems"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["name"] == "T3")
            .unwrap()["elements"],
        0,
        "{list}"
    );
    // the pump's property went in
    let g = ok(json!({"op":"get","session":s,"guid":pump}));
    assert!(g["property_sets"].to_string().contains("NominalRotationSpeed"), "{g}");
}

#[test]
fn an_existing_model_in_its_own_units_takes_presets_and_an_ifc2x3_one_says_why_not() {
    let (_g, _d) = setup();
    let s = ok(json!({"op":"open","file":"fzk.ifc"}))["session"].as_u64().unwrap();
    let d = edit(s, "add_preset", None, json!({"preset":"washbasin","at":[100,100]}));
    let b = bbox(s, d["guid"].as_str().unwrap());
    assert!(
        near(&[b[3] - b[0], b[4] - b[1], b[5] - b[2]], &[0.6, 0.45, 0.85], 1e-3),
        "{b:?}"
    );
    let r = edit(
        s,
        "add_run",
        None,
        json!({"kind":"duct","profile":{"rect":[0.3,0.15]},"path":[[100,95,2.5],[104,95,2.5],[104,98,3.5]]}),
    );
    assert_eq!(
        (r["segments"].as_u64(), r["fittings"].as_u64(), r["class"].as_str()),
        (Some(2), Some(1), Some("IfcDuctSegment")),
        "{r}"
    );
    let x = ok(json!({"op":"open","file":"clinic.ifc"}))["session"]
        .as_u64()
        .unwrap();
    fail(
        json!({"op":"edit","session":x,"action":"add_preset","params":{"preset":"toilet","at":[0,0]}}),
        "not_supported_for_format",
    );
    // reading works on any model: the ports of an IFC2X3 file are tied to their elements another way
    let sys = ok(json!({"op":"systems","session":x}));
    assert!(sys["total"].is_u64(), "{sys}");
    let any_port_owner = ok(json!({"op":"find","session":x,"selector":"IfcFlowSegment","limit":1}))["items"][0]["guid"]
        .as_str()
        .unwrap()
        .to_string();
    let p = ok(json!({"op":"ports","session":x,"guid":any_port_owner}));
    assert!(p["total"].as_u64().unwrap() >= 1, "{p}");
    let t = ok(json!({"op":"trace","session":x,"guid":any_port_owner,"limit":50}));
    assert!(t["total"].as_u64().unwrap() >= 2, "{t}");
}

#[test]
fn classes_and_the_palette_need_no_file() {
    let (_g, _d) = setup();
    let c = ok(json!({"op":"classes","q":"pipe"}));
    let names: Vec<&str> = c["classes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["class"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"IfcPipeSegment") && names.contains(&"IfcPipeFitting"),
        "{c}"
    );
    let p = ok(json!({"op":"palette"}));
    assert_eq!(p["lang"], "en");
    fail(json!({"op":"classes","schema":"IFC9"}), "bad_args");
    // a drawing has no ports
    fail(json!({"op":"ports","file":"x.dxf"}), "not_found");
}

#[test]
fn every_ready_element_of_the_palette_goes_into_a_valid_model() {
    let (_g, _d) = setup();
    let s = new_model();
    let pal = ok(json!({"op":"palette"}));
    let mut n = 0;
    let mut x = 0.0;
    for cat in pal["categories"].as_array().unwrap() {
        for item in cat["items"].as_array().unwrap() {
            let id = item["id"].as_str().unwrap();
            x += 3.0;
            let mut p = match item["kind"].as_str().unwrap() {
                "point" => json!({"at":[x, 0.0], "rotation": 30}),
                // a turn of 45 degrees: a bend every system of the palette has
                "run" => json!({"path":[[x, 0.0],[x + 2.0, 0.0],[x + 3.5, 1.5]]}),
                "linear" | "stair" => json!({"start":[x, 5.0],"end":[x + 2.5, 5.0]}),
                "outline" => json!({"points":[[x, 10.0],[x + 2.0, 10.0],[x + 2.0, 12.0],[x, 12.0]]}),
                // cast into concrete: a block of its own under each
                "embed" => {
                    let block = json!({"class":"IfcFooting","at":[x, 20.0],"shape":{"box":{"size":[2.0, 2.0, 1.5]}}});
                    json!({"at":[x, 20.0, 1.5], "host": edit(s, "add_element", None, block)["guid"]})
                }
                other => panic!("{id}: kind {other}"),
            };
            p["preset"] = json!(id);
            let d = edit(s, "add_preset", None, p);
            let g = d["guid"].as_str().unwrap_or_else(|| panic!("{id}: {d}"));
            assert_eq!(d["class"], item["class"], "{id}: {d}");
            let b = bbox(s, g);
            assert!(b[3] > b[0] && b[4] > b[1] && b[5] > b[2], "{id}: {b:?}");
            if let Some(ports) = item["ports"].as_array() {
                let got = ok(json!({"op":"ports","session":s,"guid":g}));
                assert_eq!(got["total"].as_u64(), Some(ports.len() as u64), "{id}: {got}");
            }
            n += 1;
        }
    }
    assert!(n >= 50, "{n}");
    let mr = ok(json!({"op":"mesh_report","session":s}));
    assert_eq!(mr["totals"]["failed"], 0, "{mr}");
    let v = ok(json!({"op":"validate","session":s}));
    assert_eq!(v["counts"]["errors"], 0, "{v}");
}

#[test]
fn every_element_class_of_ifc4_can_be_made_as_a_box() {
    let (_g, _d) = setup();
    let s = new_model();
    let classes = ok(json!({"op":"classes"}));
    let mut failed = Vec::new();
    let mut n = 0;
    for (i, c) in classes["classes"].as_array().unwrap().iter().enumerate() {
        let class = c["class"].as_str().unwrap();
        let (x, y) = ((i % 20) as f64 * 2.0, (i / 20) as f64 * 2.0);
        let req = json!({"op":"edit","session":s,"action":"add_element","params":{"class":class,"at":[x, y],"shape":{"box":{"size":[0.5,0.5,0.5]}}}});
        let (_, v) = ask(req);
        if v["ok"] != true || v["data"]["validate"]["new_errors"] != 0 {
            failed.push(format!(
                "{class}: {}",
                v["error"]["msg"]
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| v["data"]["validate"]["new"].to_string())
            ));
        }
        n += 1;
    }
    assert!(n > 100, "{n}");
    assert!(
        failed.is_empty(),
        "{} of {n} classes failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}
