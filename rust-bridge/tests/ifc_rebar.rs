// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Reinforcement in the bill of quantities. The sample has 20 bars in a slab, 6 in a cage in a wall, 4 in a beam, 4 in a
// column, 10 in a footing written as one element, 3 bent ones, one whose body is thicker than its words, and a mesh.
use std::ffi::{CStr, CString};

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn bill(path: &std::path::Path, mut request: Value) -> Value {
    let session: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap();
    request["op"] = json!("takeoff");
    request["session"] = json!(session);
    request["max_reply_bytes"] = json!(0);
    let request = CString::new(request.to_string()).unwrap();
    let reply: Value = serde_json::from_str(&take(cb_call(session, request.as_ptr()))).unwrap();
    cb_close(session);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply["data"].clone()
}

fn sample(request: Value) -> Value {
    bill(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rebar.ifc"), request)
}

/// Kilograms in a metre of a bar of `d` millimetres.
fn kg(d: f64) -> f64 {
    std::f64::consts::PI / 4.0 * d * d * 7850.0 / 1e6
}

fn near(got: &Value, want: f64, by: f64) {
    let x = got.as_f64().unwrap_or_else(|| panic!("{got} is no number"));
    assert!((x - want).abs() <= by, "{x} for {want}");
}

#[test]
fn bars_in_a_slab_and_a_wall_are_counted_and_weighed() {
    let bill = sample(json!({}));
    // 20 + 6 + 4 + 4 + 10 bars that lie in something, 3 bent ones, one more, and 24 + 31 of the mesh
    assert_eq!(bill["totals"]["rebar"]["count"], json!(103));
    // the slab and the wall themselves stay what they were
    near(&bill["totals"]["slab"]["volume"], 2.4, 0.001);
    near(&bill["totals"]["wall"]["volume"], 1.5, 0.001);

    let steel = &bill["steel"];
    let of = |grade: &str, d: f64| {
        let rows = steel["rows"].as_array().unwrap();
        rows.iter().find(|r| r["steel"] == grade && (r["diameter"].as_f64().unwrap() - d / 1000.0).abs() < 1e-6).unwrap_or_else(|| panic!("no {grade} {d} in {steel}"))
    };
    // the bars of the slab and of the footing are of one steel and one diameter: 20 of 3.9 m and 10 of 1.4 m
    for (grade, d, count, metres) in [("A500C", 12.0, 30, 92.0), ("A500C", 10.0, 6, 14.4), ("A500C", 16.0, 4, 15.6), ("A500C", 20.0, 4, 11.6), ("B500B", 6.0, 24, 144.0), ("B500B", 5.0, 31, 71.3)] {
        let row = of(grade, d);
        assert_eq!(row["count"], json!(count), "{row}");
        near(&row["length"], metres, 0.001);
        near(&row["mass"], metres * kg(d), 0.001);
    }
    // a bent bar has no word of its length: 0.5 m, a quarter of a circle of 0.1 m and 0.5 m again
    near(&of("A240", 8.0)["length"], 3.0 * (1.0 + 0.05 * std::f64::consts::PI), 0.001);

    // how much steel a cubic metre holds
    near(&steel["in"]["slab"]["per_m3"], 78.0 * kg(12.0) / 2.4, 0.06);
    near(&steel["in"]["wall"]["per_m3"], 14.4 * kg(10.0) / 1.5, 0.06);
    assert_eq!(steel["in"]["footing"]["count"], json!(1));
    near(&steel["mass"], steel["rows"].as_array().unwrap().iter().map(|r| r["mass"].as_f64().unwrap()).sum(), 0.005);
}

#[test]
fn a_bar_whose_body_is_another_than_its_words_is_told() {
    let bill = sample(json!({"kinds": "rebar"}));
    let rows = bill["rows"].as_array().unwrap();
    let odd: Vec<&Value> = rows.iter().filter(|r| r["differ"].is_number()).collect();
    assert_eq!(odd.len(), 1, "{rows:?}");
    // the words are right, the body is what is drawn
    assert_eq!((&odd[0]["diameter"], &odd[0]["differ"]), (&json!(0.014), &json!(1)));
    // ten bars in one element are ten bars of 1.4 m
    assert!(rows.iter().any(|r| r["count"] == json!(10) && r["bar_length"] == json!(1.4)), "{rows:?}");
}

#[test]
fn a_table_of_bars_has_their_mass() {
    let text = sample(json!({"kinds": "rebar", "format": "csv", "waste": 10}))["text"].as_str().unwrap().to_string();
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().unwrap().split(',').collect();
    for name in ["steel", "bar_length", "mass", "mass_with_waste"] {
        assert!(head.contains(&name), "{name} in {head:?}");
    }
    assert_eq!(lines.count(), 8);
}

/// The sample with some of its lines written another way.
fn changed(name: &str, lines: &[(&str, &str)]) -> Value {
    let mut text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rebar.ifc")).unwrap();
    for (old, new) in lines {
        assert_eq!(text.matches(old).count(), 1, "{old}");
        text = text.replace(old, new);
    }
    let path = std::env::temp_dir().join(format!("sikkatu-rebar-{name}-{}.ifc", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let out = bill(&path, json!({"kinds": "rebar"}));
    let _ = std::fs::remove_file(&path);
    out
}

#[test]
fn bars_alone_know_how_much_steel_a_wall_holds() {
    let (all, bars) = (sample(json!({})), sample(json!({"kinds": "rebar"})));
    assert_eq!(all["steel"]["in"], bars["steel"]["in"]);
}

#[test]
fn a_mesh_with_its_sides_in_feet_is_weighed_by_its_bars() {
    // Revit writes so: 15.2 and 6.56 in a file of millimetres; the ten bars that are drawn are 1.4 m long and 12 mm thick
    let bill = changed("feet", &[("#541,$,$,'B500B',6000.,2300.,6.,5.,", "#541,#500,$,'B500B',15.2,6.56,12.,12.,")]);
    let mesh = bill["rows"].as_array().unwrap().iter().find(|r| r["class"] == "IfcReinforcingMesh").unwrap();
    assert_eq!((&mesh["count"], &mesh["differ"]), (&json!(10), &json!(1)), "{mesh}");
    near(&mesh["mass"], 14.0 * kg(12.0), 0.001);
}

/// The sample with one thing done to it: the bill of its bars before and after, and what the edit answers.
fn edited(mut edit: Value) -> (Value, Value, Value) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rebar.ifc");
    let session: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap();
    let call = |mut v: Value| {
        v["session"] = json!(session);
        v["max_reply_bytes"] = json!(0);
        let v = CString::new(v.to_string()).unwrap();
        let r: Value = serde_json::from_str(&take(cb_call(session, v.as_ptr()))).unwrap();
        assert_eq!(r["ok"], json!(true), "{r}");
        r["data"].clone()
    };
    let bill = json!({"op": "takeoff", "kinds": "rebar"});
    let before = call(bill.clone());
    edit["op"] = json!("edit");
    let done = call(edit);
    assert_eq!(done["validate"]["new_errors"], json!(0), "{done}");
    let after = call(bill);
    cb_close(session);
    (before, after, done)
}

const SLAB: &str = "0$r2DPaktFHHeQ$eUBC_be";

/// Bars in what has them, by the kind of the concrete: how many, and their mass.
fn steel_in(bill: &Value, kind: &str) -> f64 {
    bill["steel"]["in"][kind]["mass"].as_f64().unwrap()
}

/// One reply about the sample.
fn ask(mut v: Value) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rebar.ifc");
    let session: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap();
    v["session"] = json!(session);
    let v = CString::new(v.to_string()).unwrap();
    let r: Value = serde_json::from_str(&take(cb_call(session, v.as_ptr()))).unwrap();
    cb_close(session);
    assert_eq!(r["ok"], json!(true), "{r}");
    r["data"].clone()
}

#[test]
fn a_bar_tells_what_it_is_and_where_it_lies() {
    let found = ask(json!({"op": "find", "selector": "IfcReinforcingBar", "limit": 100}));
    let bars = found["items"].as_array().unwrap();
    assert!(bars.len() > 30, "{found}");
    let mut hosts = std::collections::BTreeMap::new();
    for b in bars {
        let card = ask(json!({"op": "quick_report", "guid": b["guid"]}));
        assert_eq!((&card["kind"], &card["storey"]), (&json!("rebar"), &json!("Level 1")), "{card}");
        assert!(card["mass"].as_f64().unwrap() > 0.0 && card["diameter"].as_f64().unwrap() > 0.0 && card["steel"].is_string(), "{card}");
        *hosts.entry(card["host"]["kind"].as_str().unwrap_or("none").to_string()).or_insert(0) += 1;
    }
    assert_eq!((hosts["slab"], hosts["wall"], hosts["beam"], hosts["column"]), (20, 6, 4, 4), "{hosts:?}");
    // the layer of mesh has two kinds of bars
    let mesh = ask(json!({"op": "find", "selector": "IfcReinforcingMesh"}))["items"][0]["guid"].clone();
    let card = ask(json!({"op": "quick_report", "guid": mesh}));
    assert_eq!((&card["count"], &card["bars"][0]["diameter"], &card["bars"][1]["diameter"]), (&json!(55), &json!(0.006), &json!(0.005)), "{card}");
}

#[test]
fn bars_in_concrete_stand_on_its_storey() {
    let short = ask(json!({"op": "summary"}));
    assert_eq!(short["outside_storeys"], json!({}));
    assert_eq!(short["storeys"][0]["classes"]["IfcReinforcingBar"], json!(39));
}

#[test]
fn a_copy_of_a_slab_has_its_bars() {
    let (before, after, done) = edited(json!({"target": SLAB, "action": "clone", "params": {"dx": 10.0, "count": 2}}));
    let count = |b: &Value| b["steel"]["rows"].as_array().unwrap().iter().map(|r| r["count"].as_u64().unwrap()).sum::<u64>();
    assert_eq!(count(&after), count(&before) + 2 * 20, "{done}");
    near(&json!(steel_in(&after, "slab")), 3.0 * steel_in(&before, "slab"), 0.002);
}

#[test]
fn a_copy_of_a_storey_has_all_its_bars() {
    let (before, after, _) = edited(json!({"target": "36fJXtTpCBszSX3Vy7REBl", "action": "duplicate_storey", "params": {}}));
    let sum = |b: &Value, k: &str| b["steel"]["rows"].as_array().unwrap().iter().map(|r| r[k].as_f64().unwrap()).sum::<f64>();
    assert_eq!(sum(&after, "count"), 2.0 * sum(&before, "count"));
    near(&json!(sum(&after, "mass")), 2.0 * sum(&before, "mass"), 0.01);
    for kind in ["slab", "wall", "beam", "column", "footing"] {
        near(&json!(steel_in(&after, kind)), 2.0 * steel_in(&before, kind), 0.003);
    }
}

/// The sample with some lines written another way, as a file of its own, and one reply about it.
fn ask_changed(name: &str, lines: &[(&str, &str)], v: Value) -> Value {
    let mut text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rebar.ifc")).unwrap();
    for (old, new) in lines {
        assert_eq!(text.matches(old).count(), 1, "{old}");
        text = text.replace(old, new);
    }
    let path = std::env::temp_dir().join(format!("sikkatu-bars-{name}-{}.ifc", std::process::id()));
    std::fs::write(&path, text).unwrap();
    let session: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap();
    let v = CString::new(json!({"session": session, "max_reply_bytes": 0}).as_object().unwrap().iter().fold(v, |mut v, (k, x)| { v[k.as_str()] = x.clone(); v }).to_string()).unwrap();
    let r: Value = serde_json::from_str(&take(cb_call(session, v.as_ptr()))).unwrap();
    cb_close(session);
    let _ = std::fs::remove_file(&path);
    assert_eq!(r["ok"], json!(true), "{r}");
    r["data"].clone()
}

#[test]
fn a_bar_is_drawn_whatever_its_file_says() {
    let bend = "#900=IFCCARTESIANPOINT((3900.,500.,0.));\n#111=IFCPOLYLINE((#109,#110,#900));";
    for (name, disk) in [
        // the rounding has no room between two corners; the end is past the end of the axis; it is one of many parts
        ("fillet", "#112=IFCSWEPTDISKSOLIDPOLYGONAL(#111,6.,$,$,$,4000.);"),
        ("past", "#112=IFCSWEPTDISKSOLID(#111,6.,$,0.,4000.);"),
        ("one", "#112=IFCSWEPTDISKSOLID(#111,6.,$,0.,1.);"),
    ] {
        let lines = [("#111=IFCPOLYLINE((#109,#110));", bend), ("#112=IFCSWEPTDISKSOLID(#111,6.,$,$,$);", disk)];
        let r = ask_changed(name, &lines, json!({"op": "mesh_report"}));
        let bars: Vec<&Value> = r["products"].as_array().unwrap().iter().filter(|p| p["class"].as_str().unwrap().starts_with("IfcReinf")).collect();
        assert!(bars.len() == 39 && bars.iter().all(|b| b["triangles"].as_u64().unwrap() >= 20), "{name}: {bars:?}");
        let p = ask_changed(name, &lines, json!({"op": "rebar"}));
        let bent: Vec<&Value> = p["positions"].as_array().unwrap().iter().filter(|p| p["form"] == "angle" && p["diameter"] == json!(0.012)).collect();
        assert_eq!((bent.len(), &bent[0]["sides"]), (1, &json!([3906.0, 506.0])), "{name}: {bent:?}");
        // the model has it with a sharp corner: it is cut for a bend round the smallest mandrel
        near(&bent[0]["length"], 4.4, 1e-9);
        near(&bent[0]["cut"], 4.4 - 0.036 * (2.0 - std::f64::consts::FRAC_PI_2), 0.0006);
    }
}

#[test]
fn bars_alike_are_one_position() {
    let all = ask(json!({"op": "rebar"}));
    let list = all["positions"].as_array().unwrap();
    let of = |d: f64| list.iter().filter(|p| p["diameter"] == json!(d)).map(|p| p["count"].as_u64().unwrap()).collect::<Vec<_>>();
    assert_eq!((of(0.012), of(0.02), of(0.008)), (vec![20, 10], vec![4], vec![3]), "{list:?}");
    assert_eq!(list.iter().map(|p| p["mark"].as_str().unwrap()).collect::<Vec<_>>(), ["1", "2", "3", "4", "5", "6", "7"]);
    // as much steel as the bill has, without the mesh
    let bill = sample(json!({"kinds": "rebar"}));
    let mesh = bill["rows"].as_array().unwrap().iter().find(|r| r["class"] == "IfcReinforcingMesh").unwrap()["mass"].as_f64().unwrap();
    near(&all["mass"], bill["steel"]["mass"].as_f64().unwrap() - mesh, 0.01);
    // one bar knows who is like it and who lies beside it
    let bar = ask(json!({"op": "find", "selector": "IfcReinforcingBar", "limit": 1}))["items"][0]["guid"].clone();
    let one = ask(json!({"op": "rebar", "guid": bar}));
    assert_eq!((one["same"].as_array().unwrap().len(), one["together"].as_array().unwrap().len(), &one["host"]["name"]), (20, 20, &json!("Slab")));
    assert_eq!(one["face"], json!("lower"));
    let slab = ask(json!({"op": "rebar", "guid": SLAB}));
    assert_eq!((slab["bars"].as_array().unwrap().len(), &slab["positions"]), (20, &json!([{"mark": one["position"]["mark"], "elements": 20}])));
}

#[test]
fn a_model_is_coloured_by_its_bars_and_the_concrete_is_a_shadow() {
    let r = ask(json!({"op": "paint", "color_by": "rebar:diameter", "names": true}));
    let rows: Vec<(&str, u64)> = r["legend"].as_array().unwrap().iter().filter(|l| l["none"] != json!(true)).map(|l| (l["label"].as_str().unwrap(), l["count"].as_u64().unwrap())).collect();
    assert_eq!(rows, [("8 mm", 3), ("10 mm", 6), ("12 mm", 21), ("14 mm", 1), ("16 mm", 4), ("20 mm", 4)]);
    for (class, shown) in r["class"].as_array().unwrap().iter().zip(r["shown"].as_array().unwrap()) {
        assert_eq!(shown == &json!(2), class.as_str().unwrap().starts_with("IfcReinf"), "{class}");
    }
    let faces = ask(json!({"op": "paint", "color_by": "rebar:face"}));
    assert_eq!(faces["legend"][0]["label"], json!("lower"));
}

#[test]
fn a_rounded_corner_makes_a_bar_shorter() {
    let bent = [
        ("#111=IFCPOLYLINE((#109,#110));", "#900=IFCCARTESIANPOINT((3900.,500.,0.));\n#111=IFCPOLYLINE((#109,#110,#900));"),
        ("#112=IFCSWEPTDISKSOLID(#111,6.,$,$,$);", "#112=IFCSWEPTDISKSOLIDPOLYGONAL(#111,6.,$,$,$,30.);"),
    ];
    let length = |b: &Value| b["steel"]["rows"].as_array().unwrap().iter().find(|r| r["diameter"] == json!(0.012)).unwrap()["length"].as_f64().unwrap();
    // 3.9 m and 0.5 m, and a quarter of a circle in the place of twice 30 mm
    let got = length(&changed("rounded", &bent)) - length(&sample(json!({"kinds": "rebar"})));
    assert!((got - (0.5 - 0.06 + 0.015 * std::f64::consts::PI)).abs() < 0.0011, "{got}");
}
