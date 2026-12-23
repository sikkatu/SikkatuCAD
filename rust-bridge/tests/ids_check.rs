// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// `ids_check`: a model against a file of requirements (IDS 1.0). The rules are held by the official cases of
// buildingSMART (fetched by tests/data/fetch_samples.py, not kept here); the reply and the repair by a model of our own.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-ids-test-{}", std::process::id()));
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

/// The name of a case tells what has to come out: `pass-…`, `fail-…`, or `invalid-…` for a file that asks for something
/// that no model can have.
#[test]
fn the_official_cases_come_out_as_they_are_named() {
    let _g = setup();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/ids_cases");
    if !root.is_dir() {
        assert!(std::env::var_os("CI").is_none(), "run tests/data/fetch_samples.py");
        return;
    }
    let (mut n, mut wrong) = (0, Vec::new());
    for folder in std::fs::read_dir(&root).unwrap().filter_map(|d| Some(d.ok()?.path())).filter(|p| p.is_dir()) {
        for ids in std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "ids")) {
            let name = ids.file_stem().unwrap().to_str().unwrap().to_string();
            let wanted = name.split('-').next().unwrap().to_string();
            let s = ok(json!({"op": "open", "path": ids.with_extension("ifc")}))["session"].clone();
            let d = ok(json!({"op": "ids_check", "session": s, "text": std::fs::read_to_string(&ids).unwrap()}));
            ok(json!({"op": "close", "session": s}));
            // that a file is written for another release is no fault of it
            let odd = |v: &Value| v["problems"].as_array().into_iter().flatten().any(|p| p["code"] != "other_version");
            let got = if odd(&d) || d["specs"].as_array().unwrap().iter().any(odd) { "invalid" } else { d["status"].as_str().unwrap() };
            n += 1;
            if got != wanted {
                wrong.push(format!("{name}: {got}"));
            }
        }
    }
    assert_eq!((n, wrong), (334, Vec::<String>::new()));
}

fn file(specs: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ids:ids xmlns:ids=\"http://standards.buildingsmart.org/IDS\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"><ids:info><ids:title>Handover</ids:title><ids:author>client@example.com</ids:author></ids:info><ids:specifications>{specs}</ids:specifications></ids:ids>"
    )
}

const WALLS: &str = r#"<ids:specification name="Walls" ifcVersion="IFC4" instructions="Ask the fire engineer">
  <ids:applicability maxOccurs="unbounded"><ids:entity><ids:name><ids:simpleValue>IFCWALL</ids:simpleValue></ids:name></ids:entity></ids:applicability>
  <ids:requirements>
    <ids:property dataType="IFCLABEL"><ids:propertySet><ids:simpleValue>Pset_WallCommon</ids:simpleValue></ids:propertySet><ids:baseName><ids:simpleValue>FireRating</ids:simpleValue></ids:baseName>
      <ids:value><xs:restriction base="xs:string"><xs:enumeration value="REI 60"/><xs:enumeration value="REI 120"/></xs:restriction></ids:value></ids:property>
    <ids:property dataType="IFCLENGTHMEASURE"><ids:propertySet><ids:simpleValue>Client</ids:simpleValue></ids:propertySet><ids:baseName><ids:simpleValue>Lining</ids:simpleValue></ids:baseName>
      <ids:value><ids:simpleValue>0.0125</ids:simpleValue></ids:value></ids:property>
    <ids:attribute><ids:name><ids:simpleValue>Tag</ids:simpleValue></ids:name></ids:attribute>
  </ids:requirements></ids:specification>"#;

/// What fails is told in groups with the edit that repairs it, and the edit does repair it.
#[test]
fn what_a_check_finds_can_be_put_right_at_once() {
    let _g = setup();
    let s = ok(json!({"op": "new_ifc", "name": "House", "units": "mm", "storeys": [{"name": "Level 1", "elevation": 0.0}]}))["session"].clone();
    let walls: Vec<String> = (0..3)
        .map(|i| {
            let y = i as f64 * 3.0;
            ok(json!({"op": "edit", "session": s, "action": "add_wall", "params": {"start": [0.0, y], "end": [5.0, y], "thickness": 0.2, "height": 3.0}}))["guid"].as_str().unwrap().to_string()
        })
        .collect();
    let set = |target: &str, params: Value| ok(json!({"op": "edit", "session": s, "target": target, "action": "set_prop", "params": params}));
    set(&walls[0], json!({"pset": "Pset_WallCommon", "name": "FireRating", "value": "REI 60"}));
    set(&walls[1], json!({"pset": "Pset_WallCommon", "name": "FireRating", "value": "F90"}));
    let check = || ok(json!({"op": "ids_check", "session": s, "text": file(WALLS)}));
    let c = check();
    assert_eq!((&c["status"], &c["info"]["title"], &c["info"]["author"]), (&json!("fail"), &json!("Handover"), &json!("client@example.com")), "{c}");
    let spec = &c["specs"][0];
    assert_eq!((&spec["applicable"], &spec["failed"], &spec["instructions"]), (&json!(3), &json!(3), &json!("Ask the fire engineer")));
    let fire = &spec["requirements"][0];
    assert_eq!((&fire["passed"], &fire["failed"]), (&json!(1), &json!(2)), "{fire}");
    let mut reasons: Vec<(String, String)> = fire["groups"].as_array().unwrap().iter().map(|g| (g["reason"].as_str().unwrap().into(), g["items"][0]["guid"].as_str().unwrap().into())).collect();
    reasons.sort();
    assert_eq!(reasons, [("no_set".to_string(), walls[2].clone()), ("property_value".to_string(), walls[1].clone())], "{fire}");
    assert_eq!(fire["groups"][0]["fix"]["values"], json!(["REI 60", "REI 120"]));
    // the length is asked for in metres, the model is in millimetres
    let lining = &spec["requirements"][1];
    assert_eq!((&lining["groups"][0]["n"], &lining["groups"][0]["fix"]["values"]), (&json!(3), &json!([12.5])), "{lining}");
    assert_eq!(spec["requirements"][2]["groups"][0]["reason"], "no_attribute", "{spec}");

    let mut edits = Vec::new();
    for g in spec["requirements"].as_array().unwrap().iter().flat_map(|r| r["groups"].as_array().unwrap()) {
        let mut params = g["fix"]["params"].clone();
        params["value"] = g["fix"]["values"].get(0).cloned().unwrap_or(json!("W-1"));
        edits.extend(g["items"].as_array().unwrap().iter().map(|i| json!({"target": i["guid"], "action": g["fix"]["action"], "params": params})));
    }
    ok(json!({"op": "edit_batch", "session": s, "edits": edits}));
    let c = check();
    assert_eq!((&c["status"], &c["counts"]["checks"], &c["counts"]["checks_failed"]), (&json!("pass"), &json!(9), &json!(0)), "{c}");
}

/// A requirement that nothing can meet is a fault of the file, and is told as one with its line.
#[test]
fn a_file_that_asks_for_the_impossible_is_told_so() {
    let _g = setup();
    let s = ok(json!({"op": "new_ifc", "name": "House", "storeys": [{"name": "Level 1", "elevation": 0.0}]}))["session"].clone();
    ok(json!({"op": "edit", "session": s, "action": "add_wall", "params": {"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}}));
    let text = file(&WALLS.replace("IFCWALL</", "IfcWall</"));
    let c = ok(json!({"op": "ids_check", "session": s, "text": text}));
    let p = &c["specs"][0]["problems"][0];
    assert_eq!((&c["status"], &p["code"], &p["fatal"], &p["args"]), (&json!("invalid"), &json!("unknown_class"), &json!(true), &json!(["IfcWall"])), "{c}");
    let text = file(&WALLS.replace("0.0125", "0,0125"));
    let c = ok(json!({"op": "ids_check", "session": s, "text": text}));
    assert_eq!((&c["specs"][0]["status"], &c["specs"][0]["problems"][0]["code"]), (&json!("invalid"), &json!("value_format")), "{c}");
    // and what is no such file at all
    for bad in ["ISO-10303-21;", "<html></html>", ""] {
        let (status, e) = ask(&json!({"op": "ids_check", "session": s, "text": bad}));
        assert_eq!((status, &e["error"]["reason"]), (400, &json!("not_ids")), "{e}");
    }
}

/// The file lies beside the models in the exchange directory; what lies elsewhere is not read for whoever asks over HTTP.
#[test]
fn the_file_of_requirements_can_be_named() {
    let _g = setup();
    let s = ok(json!({"op": "new_ifc", "name": "House", "storeys": [{"name": "Level 1", "elevation": 0.0}]}))["session"].clone();
    let path = DIR.get().unwrap().join("handover.ids");
    std::fs::write(&path, file(WALLS)).unwrap();
    for ids in [json!("handover.ids"), json!({"file": "handover.ids"}), json!({"path": path})] {
        let c = ok(json!({"op": "ids_check", "session": s, "ids": ids}));
        assert_eq!((&c["info"]["title"], &c["specs"][0]["status"]), (&json!("Handover"), &json!("fail")), "{c}");
    }
    let (status, _) = call(&json!({"op": "ids_check", "session": s, "ids": {"path": path}}).to_string(), false);
    assert_eq!(status, 400);
    assert_eq!(ask(&json!({"op": "ids_check", "session": s, "ids": "none.ids"})).0, 404);
    assert_eq!(ask(&json!({"op": "ids_check", "session": s})).1["error"]["param"], "text");
}
