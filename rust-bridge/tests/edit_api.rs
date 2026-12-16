// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Phase 6 (supreme spec 9): edits through the global API (`edit`, `edit_batch`, `undo`, `redo`, `history`, `save`).
// The tests go through `cadbridge::api_global::call` exactly as the transports do and follow the acceptance list 9.6.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::call;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

/// The API directory of this test binary; the sessions are global, so the tests run one by one and close what they open.
fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-edit-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        for (name, rel) in [
            ("fzk.ifc", "ref_ifc/AC20-FZK-Haus.ifc"),
            ("ex2000.dxf", "roundtrip/example_2000.dxf"),
            ("solids.dxf", "dxf_features/3dsolids.dxf"),
            ("huge.dwg", "roundtrip/example_2018.dwg"),
            ("points.dxf", "dxf_features/points.dxf"),
            ("sparingen.dwg", "mep_dwg/SONSBEEK-V1 Sparingen.dwg"),
        ] {
            let src = data(rel);
            assert!(src.exists(), "fixture missing: {rel} (run tests/data/fetch_samples.py)");
            std::fs::copy(&src, d.join(name)).unwrap();
        }
        d
    });
    // a test that failed halfway leaves its sessions behind, and `open` would hand the next test an edited one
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

fn fail(req: Value, status: u16, code: &str) -> Value {
    let (s, v) = ask(req.clone());
    assert_eq!((s, v["error"]["code"].as_str()), (status, Some(code)), "{req} -> {v}");
    v
}

fn open(file: &str) -> u64 {
    ok(json!({"op":"open","file":file}))["session"].as_u64().unwrap()
}

fn close(s: u64) {
    ok(json!({"op":"close","session":s}));
}

fn first(s: u64, class: &str) -> (String, String) {
    let d = ok(json!({"op":"find","session":s,"selector":class,"limit":1}));
    let i = &d["items"][0];
    (
        i["guid"].as_str().unwrap().to_string(),
        i["name"].as_str().unwrap_or("").to_string(),
    )
}

fn total(s: u64, class: &str) -> u64 {
    ok(json!({"op":"find","session":s,"selector":class,"limit":1}))["total"]
        .as_u64()
        .unwrap()
}

fn bbox(s: u64, guid: &str) -> [f64; 6] {
    let d = ok(json!({"op":"bbox","session":s,"guid":guid}));
    let a = d["bbox"].as_array().unwrap();
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}

fn close_to(a: &[f64; 6], b: &[f64; 6], tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

/// The entity lines (`#12=IFC...`) of a STEP file and the GlobalIds of its rooted entities.
fn step_facts(path: &Path) -> (usize, BTreeSet<String>) {
    let text = std::fs::read_to_string(path).unwrap();
    let mut n = 0;
    let mut guids = BTreeSet::new();
    for line in text.lines() {
        if !line.starts_with('#') || !line.contains("=IFC") {
            continue;
        }
        n += 1;
        if let Some(a) = line.find("('") {
            if let Some(len) = line[a + 2..].find('\'') {
                if len == 22 {
                    guids.insert(line[a + 2..a + 2 + len].to_string());
                }
            }
        }
    }
    (n, guids)
}

fn save_to(s: u64, name: &str) -> PathBuf {
    let d = ok(json!({"op":"save","session":s,"file":name}));
    assert!(d["saved"].is_string(), "{d}");
    DIR.get().unwrap().join(name)
}

// ------------------------------------------------------------------------------------------- IFC

#[test]
fn set_attr_then_save_and_read_back() {
    let (_g, dir) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let before = save_to(s, "set_attr_before.ifc");
    let e = ok(
        json!({"op":"edit","session":s,"target":wall,"action":"set_attr","params":{"name":"Name","value":"Wand A1"}}),
    );
    assert_eq!(e["applied"], 1, "{e}");
    assert_eq!(e["unsaved"], true, "{e}");
    assert_eq!(e["changed"][0], wall.as_str(), "{e}");
    let after = save_to(s, "set_attr_after.ifc");
    close(s);

    let (n0, g0) = step_facts(&before);
    let (n1, g1) = step_facts(&after);
    assert_eq!(n0, n1, "same number of entities");
    assert_eq!(g0, g1, "same GlobalIds");
    let t = open("set_attr_after.ifc");
    let found = ok(json!({"op":"find","session":t,"selector":"IfcWall","limit":500}));
    let name = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["guid"] == wall.as_str())
        .unwrap()["name"]
        .clone();
    assert_eq!(name, "Wand A1");
    close(t);
    assert!(dir.join("set_attr_after.ifc").exists() && !dir.join("set_attr_after.ifc.partial").exists());
}

#[test]
fn set_attr_refuses_what_it_cannot_do() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let base = json!({"op":"edit","session":s,"target":wall,"action":"set_attr"});
    let with = |p: Value| {
        let mut r = base.clone();
        r["params"] = p;
        r
    };
    fail(
        with(json!({"name":"GlobalId","value":"0123456789012345678901"})),
        400,
        "bad_args",
    );
    fail(with(json!({"name":"NoSuchAttribute","value":"x"})), 400, "bad_args");
    fail(with(json!({"name":"OwnerHistory","value":"x"})), 400, "bad_args");
    fail(with(json!({"value":"x"})), 400, "bad_args");
    fail(
        json!({"op":"edit","session":s,"target":"0000000000000000000000","action":"set_attr","params":{"name":"Name","value":"x"}}),
        404,
        "not_found",
    );
    assert_eq!(
        ok(json!({"op":"history","session":s}))["entries"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    close(s);
}

#[test]
fn move_changes_the_box_by_exactly_the_offset() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let b0 = bbox(s, &wall);
    let e = ok(json!({"op":"edit","session":s,"target":wall,"action":"move","params":{"dx":0.5}}));
    assert_eq!(e["validate"]["new_errors"], 0, "{e}");
    let b1 = bbox(s, &wall);
    let want = [b0[0] + 0.5, b0[1], b0[2], b0[3] + 0.5, b0[4], b0[5]];
    assert!(close_to(&b1, &want, 1e-3), "{b0:?} -> {b1:?}");
    // saved and read back the same box
    save_to(s, "move_after.ifc");
    close(s);
    let t = open("move_after.ifc");
    assert!(close_to(&bbox(t, &wall), &want, 1e-3));
    close(t);
}

#[test]
fn rotate_turns_about_the_vertical_axis() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let b0 = bbox(s, &wall);
    let (cx, cy) = ((b0[0] + b0[3]) / 2.0, (b0[1] + b0[4]) / 2.0);
    ok(json!({"op":"edit","session":s,"target":wall,"action":"rotate","params":{"deg":90.0,"about":[cx, cy]}}));
    let b1 = bbox(s, &wall);
    let (w0, d0) = (b0[3] - b0[0], b0[4] - b0[1]);
    let (w1, d1) = (b1[3] - b1[0], b1[4] - b1[1]);
    assert!((w1 - d0).abs() < 2e-3 && (d1 - w0).abs() < 2e-3, "{b0:?} -> {b1:?}");
    // the centre stays where it was, the height does not change
    assert!(((b1[0] + b1[3]) / 2.0 - cx).abs() < 2e-3 && ((b1[1] + b1[4]) / 2.0 - cy).abs() < 2e-3);
    assert!((b1[2] - b0[2]).abs() < 1e-3 && (b1[5] - b0[5]).abs() < 1e-3);
    ok(json!({"op":"undo","session":s}));
    assert!(close_to(&bbox(s, &wall), &b0, 1e-9));
    close(s);
}

#[test]
fn set_prop_writes_and_removes_a_property() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let e = ok(json!({"op":"edit","session":s,"target":wall,"action":"set_prop",
        "params":{"pset":"Sikkatu_Test","name":"Marker","value":"abc"}}));
    assert_eq!(e["applied"], 1, "{e}");
    let props = ok(json!({"op":"get","session":s,"guid":wall}));
    assert!(
        props.to_string().contains("Sikkatu_Test") && props.to_string().contains("abc"),
        "{props}"
    );
    ok(
        json!({"op":"edit","session":s,"target":wall,"action":"set_prop","params":{"pset":"Sikkatu_Test","name":"Marker","value":null}}),
    );
    let props = ok(json!({"op":"get","session":s,"guid":wall}));
    assert!(!props.to_string().contains("abc"), "{props}");
    fail(
        json!({"op":"edit","session":s,"target":wall,"action":"set_prop","params":{"pset":"Sikkatu_Test","name":"N","value":"x","type":"IFCREAL"}}),
        400,
        "bad_args",
    );
    close(s);
}

/// The property panel of the app writes a value back with the type the file gave it (the `measure` of `get`),
/// quantities included: the type of the value stays, only the value changes.
#[test]
fn set_prop_keeps_the_type_of_the_value() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let value_of = |set: &str, name: &str| -> Value {
        let g = ok(json!({"op":"get","session":s,"guid":wall}));
        for key in ["property_sets", "quantity_sets"] {
            for ps in g[key].as_array().into_iter().flatten() {
                if ps["name"] != set {
                    continue;
                }
                for p in ps["properties"].as_array().or(ps["quantities"].as_array()).into_iter().flatten() {
                    if p["name"] == name {
                        return p.clone();
                    }
                }
            }
        }
        panic!("{set}.{name} not in {g}");
    };
    for (name, value, ty) in [
        ("Count", json!(3), "IFCPOSITIVEINTEGER"),
        ("Stamp", json!(1_700_000_000), "IFCTIMESTAMP"),
        ("Look", json!("matt"), "IFCDESCRIPTIVEMEASURE"),
        ("Width", json!(0.24), "IFCPOSITIVELENGTHMEASURE"),
        ("Outside", json!(false), "IFCBOOLEAN"),
    ] {
        ok(json!({"op":"edit","session":s,"target":wall,"action":"set_prop",
            "params":{"pset":"Sikkatu_Types","name":name,"value":value,"type":ty}}));
        let p = value_of("Sikkatu_Types", name);
        assert_eq!(p["value"]["measure"], ty, "{p}");
        assert_eq!(p["value"]["value"], value, "{p}");
    }
    for (value, ty) in [(json!(0), "IFCPOSITIVEINTEGER"), (json!("1;2;3"), "IFCCOMPOUNDPLANEANGLEMEASURE"), (json!(5), "IFCDESCRIPTIVEMEASURE")] {
        fail(
            json!({"op":"edit","session":s,"target":wall,"action":"set_prop","params":{"pset":"Sikkatu_Types","name":"Bad","value":value,"type":ty}}),
            400,
            "bad_args",
        );
    }
    // a quantity: its measure is the one of its kind (IfcQuantityLength holds an IfcLengthMeasure)
    let q = value_of("ArchiCADQuantities", "H\u{f6}he");
    assert_eq!(q["kind"], "length", "{q}");
    ok(json!({"op":"edit","session":s,"target":wall,"action":"set_prop",
        "params":{"pset":"ArchiCADQuantities","name":"H\u{f6}he","value":2.7,"type":"IFCLENGTHMEASURE"}}));
    assert_eq!(value_of("ArchiCADQuantities", "H\u{f6}he")["value"], json!(2.7));
    let (code, v) = ask(json!({"op":"edit","session":s,"target":wall,"action":"set_prop",
        "params":{"pset":"ArchiCADQuantities","name":"H\u{f6}he","value":2.7,"type":"IFCAREAMEASURE"}}));
    assert_ne!(code, 200, "{v}");
    close(s);
}

/// `get` says where a product stands (the origin of its placement and the turn of its x axis): the viewer shows it
/// while an element is moved or turned and draws the ghost about it. A move shifts the origin, a turn turns the axis.
#[test]
fn get_says_where_the_element_stands() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let at = |s: u64| -> ([f64; 3], f64) {
        let g = ok(json!({"op":"get","session":s,"guid":wall}));
        let p = &g["placement"];
        let o: Vec<f64> = p["origin"].as_array().expect("origin").iter().map(|x| x.as_f64().unwrap()).collect();
        ([o[0], o[1], o[2]], p["angle"].as_f64().expect("angle"))
    };
    let (o0, a0) = at(s);
    ok(json!({"op":"edit","session":s,"target":wall,"action":"move","params":{"dx":1.5,"dy":-0.5,"dz":0.25}}));
    let (o1, a1) = at(s);
    for (k, d) in [1.5, -0.5, 0.25].iter().enumerate() {
        assert!((o1[k] - o0[k] - d).abs() < 1e-6, "{o0:?} -> {o1:?}");
    }
    assert!((a1 - a0).abs() < 1e-6);
    ok(json!({"op":"edit","session":s,"target":wall,"action":"rotate","params":{"deg":30}}));
    let (o2, a2) = at(s);
    assert!((o2[0] - o1[0]).abs() < 1e-6 && (o2[1] - o1[1]).abs() < 1e-6, "turned about its own origin: {o1:?} -> {o2:?}");
    let turn = (a2 - a1).rem_euclid(360.0);
    assert!((turn - 30.0).abs() < 1e-6, "{a1} -> {a2}");
    // a storey has a placement too; the project has none
    let (project, _) = first(s, "IfcProject");
    assert!(ok(json!({"op":"get","session":s,"guid":project}))["placement"].is_null());
    close(s);
}

/// Two walls with standard sets (Pset_*), as exporters write them: each wall its own Pset_WallCommon, both holding the
/// same property entities, and one Pset_ConcreteElementGeneral related to both walls.
const SHARED_IFC: &str = "ISO-10303-21;
HEADER;FILE_DESCRIPTION((''),'2;1');FILE_NAME('shared.ifc','',(''),(''),'','','');FILE_SCHEMA(('IFC4'));ENDSEC;
DATA;
#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,(#4),#2);
#2=IFCUNITASSIGNMENT((#3));
#3=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);
#4=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,1.E-05,#5,$);
#5=IFCAXIS2PLACEMENT3D(#6,$,$);
#6=IFCCARTESIANPOINT((0.,0.,0.));
#10=IFCWALL('1hOSvn6df7F8_7GcBWlR01',$,'W1',$,$,$,$,$,$);
#11=IFCWALL('1hOSvn6df7F8_7GcBWlR02',$,'W2',$,$,$,$,$,$);
#20=IFCPROPERTYSINGLEVALUE('IsExternal',$,IFCBOOLEAN(.T.),$);
#21=IFCPROPERTYSINGLEVALUE('FireRating',$,IFCLABEL('EI30'),$);
#22=IFCPROPERTYSET('2hOSvn6df7F8_7GcBWlR03',$,'Pset_WallCommon',$,(#20,#21));
#23=IFCPROPERTYSET('2hOSvn6df7F8_7GcBWlR04',$,'Pset_WallCommon',$,(#20,#21));
#24=IFCRELDEFINESBYPROPERTIES('3hOSvn6df7F8_7GcBWlR05',$,$,$,(#10),#22);
#25=IFCRELDEFINESBYPROPERTIES('3hOSvn6df7F8_7GcBWlR06',$,$,$,(#11),#23);
#28=IFCPROPERTYSET('2hOSvn6df7F8_7GcBWlR09',$,'Pset_ConcreteElementGeneral',$,(#29));
#29=IFCPROPERTYSINGLEVALUE('StrengthClass',$,IFCLABEL('C25/30'),$);
#27=IFCRELDEFINESBYPROPERTIES('3hOSvn6df7F8_7GcBWlR08',$,$,$,(#10,#11),#28);
ENDSEC;
END-ISO-10303-21;
";

/// A value of a standard set is written by the definition of the set: in place, as a copy when other sets hold the same
/// property entity, as a new property, as a new set, or into a copy of a set shared with another element (which keeps
/// its own); a removal takes it out of this element's set only, the last one takes the set away. What the definition
/// does not allow is refused with a reason.
#[test]
fn a_value_of_a_standard_set_is_written_by_its_definition() {
    let (_g, dir) = setup();
    std::fs::write(dir.join("shared.ifc"), SHARED_IFC).unwrap();
    let s = open("shared.ifc");
    let (w1, w2) = ("1hOSvn6df7F8_7GcBWlR01", "1hOSvn6df7F8_7GcBWlR02");
    let value = |wall: &str, set: &str, name: &str| -> Value {
        let g = ok(json!({"op":"get","session":s,"guid":wall}));
        g["property_sets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["name"] == set)
            .flat_map(|p| p["properties"].as_array().unwrap().clone())
            .find(|p| p["name"] == name)
            .map(|p| p["value"].clone())
            .unwrap_or(Value::Null)
    };
    let set = |params: Value| ask(json!({"op":"edit","session":s,"target":w1,"action":"set_prop","params":params}));

    // the property entity is shared with the other wall's set: W1 gets a copy, W2 keeps its value
    let (code, e) = set(json!({"pset":"Pset_WallCommon","name":"IsExternal","value":false}));
    assert_eq!(code, 200, "{e}");
    assert_eq!(value(w1, "Pset_WallCommon", "IsExternal"), json!({"measure":"IFCBOOLEAN","value":false}));
    assert_eq!(value(w2, "Pset_WallCommon", "IsExternal"), json!({"measure":"IFCBOOLEAN","value":true}));
    // the type of the value stays the file's when the request names none
    assert_eq!(set(json!({"pset":"Pset_WallCommon","name":"FireRating","value":"REI 60"})).0, 200);
    assert_eq!(value(w1, "Pset_WallCommon", "FireRating"), json!({"measure":"IFCLABEL","value":"REI 60"}));
    assert_eq!(value(w2, "Pset_WallCommon", "FireRating"), json!({"measure":"IFCLABEL","value":"EI30"}));
    // a removal takes the property out of W1's set only
    assert_eq!(set(json!({"pset":"Pset_WallCommon","name":"IsExternal","value":null})).0, 200);
    assert_eq!(value(w1, "Pset_WallCommon", "IsExternal"), Value::Null);
    assert_eq!(value(w2, "Pset_WallCommon", "IsExternal"), json!({"measure":"IFCBOOLEAN","value":true}));
    // undo puts the property back where it was
    ok(json!({"op":"undo","session":s}));
    assert_eq!(value(w1, "Pset_WallCommon", "IsExternal"), json!({"measure":"IFCBOOLEAN","value":false}));

    // what is refused, and why
    let reason = |params: Value| -> String {
        let (code, v) = set(params);
        assert_ne!(code, 200, "{v}");
        v["error"]["reason"].as_str().unwrap_or_default().to_string()
    };
    // a new property of the set, typed by the definition
    assert_eq!(set(json!({"pset":"Pset_WallCommon","name":"AcousticRating","value":"Rw 52"})).0, 200);
    assert_eq!(value(w1, "Pset_WallCommon", "AcousticRating"), json!({"measure":"IFCLABEL","value":"Rw 52"}));
    // one of the allowed values; another is refused with the list
    assert_eq!(set(json!({"pset":"Pset_WallCommon","name":"Status","value":"new"})).0, 200);
    assert_eq!(reason(json!({"pset":"Pset_WallCommon","name":"Status","value":"broken"})), "standard_value_unknown");
    // a set shared with the other wall: W1 gets its own copy, W2 keeps its value
    assert_eq!(set(json!({"pset":"Pset_ConcreteElementGeneral","name":"StrengthClass","value":"C30/37"})).0, 200);
    assert_eq!(value(w1, "Pset_ConcreteElementGeneral", "StrengthClass"), json!({"measure":"IFCLABEL","value":"C30/37"}));
    assert_eq!(value(w2, "Pset_ConcreteElementGeneral", "StrengthClass"), json!({"measure":"IFCLABEL","value":"C25/30"}));
    // a set the wall has not had yet, and a quantity
    assert_eq!(set(json!({"pset":"Qto_WallBaseQuantities","name":"Length","value":5.0})).0, 200);
    let g = ok(json!({"op":"get","session":s,"guid":w1}));
    let q = g["quantity_sets"].as_array().unwrap().iter().find(|q| q["name"] == "Qto_WallBaseQuantities").cloned().unwrap_or_default();
    let length = q["quantities"].as_array().into_iter().flatten().find(|x| x["name"] == "Length").cloned().unwrap_or_default();
    assert_eq!((length["kind"].as_str(), length["value"].as_f64()), (Some("length"), Some(5.0)), "{g}");
    // the last value takes the set away
    let (code, e) = set(json!({"pset":"Qto_WallBaseQuantities","name":"Length","value":null}));
    assert_eq!((code, e["data"]["set_removed"].clone()), (200, json!(true)), "{e}");
    // what the definitions do not allow
    assert_eq!(reason(json!({"pset":"Pset_WallCommon","name":"Missing","value":"x"})), "standard_property_unknown");
    assert_eq!(reason(json!({"pset":"Pset_DoorCommon","name":"FireRating","value":"EI 30"})), "standard_set_not_applicable");
    assert_eq!(reason(json!({"pset":"Pset_NoSuchSet","name":"X","value":"x"})), "standard_set_unknown");

    // the batch of the translations takes the same way
    let b = ok(json!({"op":"edit","session":s,"action":"set_prop_batch","params":{"items":[
        {"target":w2,"pset":"Pset_WallCommon","name":"FireRating","value":"EI 90"},
        {"target":w2,"pset":"Pset_WallCommon","name":"Missing","value":"x"}]}}));
    assert_eq!(b["applied"], 1, "{b}");
    assert_eq!(b["failed"].as_array().map(Vec::len), Some(1), "{b}");
    assert_eq!(value(w2, "Pset_WallCommon", "FireRating"), json!({"measure":"IFCLABEL","value":"EI 90"}));
    assert_eq!(value(w1, "Pset_WallCommon", "FireRating"), json!({"measure":"IFCLABEL","value":"REI 60"}));
    close(s);
}

#[test]
fn delete_a_window_removes_its_opening() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (window, _) = first(s, "IfcWindow");
    let (windows, openings) = (total(s, "IfcWindow"), total(s, "IfcOpeningElement"));
    let before = save_to(s, "delete_before.ifc");
    let e = ok(json!({"op":"edit","session":s,"target":window,"action":"delete","params":{}}));
    assert_eq!(e["validate"]["new_errors"], 0, "{e}");
    assert!(
        e["deleted"].as_array().unwrap().iter().any(|g| g == window.as_str()),
        "{e}"
    );
    assert_eq!(total(s, "IfcWindow"), windows - 1);
    assert_eq!(
        total(s, "IfcOpeningElement"),
        openings - 1,
        "the opening of the window goes with it"
    );
    let after = save_to(s, "delete_after.ifc");
    close(s);
    let (n0, g0) = step_facts(&before);
    let (n1, g1) = step_facts(&after);
    assert!(n1 < n0, "entities were removed: {n0} -> {n1}");
    let gone: Vec<_> = g0.difference(&g1).collect();
    assert!(gone.len() >= 2, "window and opening: {gone:?}");
    assert!(g1.is_subset(&g0), "nothing new appears");
    // nothing points to a removed entity: the file opens and the counts are right
    let t = open("delete_after.ifc");
    assert_eq!(total(t, "IfcWindow"), windows - 1);
    let report = ok(json!({"op":"validate","session":t}));
    assert!(report["errors"].as_u64().unwrap_or(0) <= 5, "{report}"); // FZK has 5 findings of its own
    close(t);
}

#[test]
fn delete_refuses_the_spatial_structure() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (storey, _) = first(s, "IfcBuildingStorey");
    fail(
        json!({"op":"edit","session":s,"target":storey,"action":"delete","params":{}}),
        422,
        "not_supported_for_format",
    );
    let (project, _) = first(s, "IfcProject");
    fail(
        json!({"op":"edit","session":s,"target":project,"action":"delete","params":{}}),
        422,
        "not_supported_for_format",
    );
    close(s);
}

#[test]
fn retype_and_assign_storey() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let types = ok(json!({"op":"find","session":s,"selector":"IfcWallType","limit":5}));
    let t0 = types["items"][0]["guid"].as_str().unwrap().to_string();
    let t1 = types["items"][1]["guid"].as_str().unwrap().to_string();
    let e = ok(json!({"op":"edit","session":s,"target":wall,"action":"retype","params":{"type_guid":t1}}));
    assert_eq!(e["applied"], 1, "{e}");
    // the same type again is a mistake, not a silent no-op
    fail(
        json!({"op":"edit","session":s,"target":wall,"action":"retype","params":{"type_guid":t1}}),
        400,
        "bad_args",
    );
    // a non-type is refused
    let (storey, _) = first(s, "IfcBuildingStorey");
    fail(
        json!({"op":"edit","session":s,"target":wall,"action":"retype","params":{"type_guid":storey}}),
        400,
        "bad_args",
    );
    let _ = t0;
    let storeys = ok(json!({"op":"find","session":s,"selector":"IfcBuildingStorey","limit":5}));
    let other = storeys["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["guid"].as_str().unwrap())
        .find(|g| g != &storey.as_str())
        .unwrap()
        .to_string();
    let b0 = bbox(s, &wall);
    let e = ok(json!({"op":"edit","session":s,"target":wall,"action":"assign_storey","params":{"storey_guid":other}}));
    assert_eq!(e["applied"], 1, "{e}");
    assert!(
        close_to(&bbox(s, &wall), &b0, 1e-9),
        "assign_storey leaves the placement alone"
    );
    save_to(s, "retype_after.ifc");
    close(s);
    let t = open("retype_after.ifc");
    assert!(total(t, "IfcWall") > 0);
    close(t);
}

#[test]
fn undo_and_redo_are_byte_exact() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let (window, _) = first(s, "IfcWindow");
    let a = save_to(s, "undo_a.ifc");
    ok(json!({"op":"edit","session":s,"target":wall,"action":"set_attr","params":{"name":"Name","value":"X1"}}));
    ok(json!({"op":"edit","session":s,"target":wall,"action":"move","params":{"dx":1.0,"dy":-0.25}}));
    ok(json!({"op":"edit","session":s,"target":window,"action":"delete","params":{}}));
    let d = save_to(s, "undo_d.ifc");
    assert_eq!(
        ok(json!({"op":"history","session":s}))["entries"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    for i in 0..3 {
        let u = ok(json!({"op":"undo","session":s}));
        assert_eq!(u["can_undo"], i < 2, "{u}");
        assert_eq!(u["can_redo"], true);
        match i {
            0 => assert!(
                u["created"].as_array().unwrap().iter().any(|g| g == window.as_str()),
                "the window is back: {u}"
            ),
            1 => assert!(
                u["changed"].as_array().unwrap().iter().any(|g| g == wall.as_str()),
                "the wall moved back: {u}"
            ),
            _ => assert!(
                u["changed"].as_array().unwrap().iter().any(|g| g == wall.as_str()),
                "the wall has its name back: {u}"
            ),
        }
    }
    let a2 = save_to(s, "undo_a2.ifc");
    assert_eq!(
        std::fs::read(&a).unwrap(),
        std::fs::read(&a2).unwrap(),
        "undo x3 gives the same STEP"
    );
    fail(json!({"op":"undo","session":s}), 404, "not_found");
    for _ in 0..3 {
        ok(json!({"op":"redo","session":s}));
    }
    let d2 = save_to(s, "undo_d2.ifc");
    assert_eq!(
        std::fs::read(&d).unwrap(),
        std::fs::read(&d2).unwrap(),
        "redo x3 gives the edited STEP again"
    );
    fail(json!({"op":"redo","session":s}), 404, "not_found");
    // a new edit clears what could be redone
    ok(json!({"op":"undo","session":s}));
    ok(json!({"op":"edit","session":s,"target":wall,"action":"set_attr","params":{"name":"Name","value":"X2"}}));
    assert_eq!(ok(json!({"op":"history","session":s}))["can_redo"], false);
    close(s);
}

#[test]
fn batch_is_one_step_and_atomic() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let b0 = bbox(s, &wall);
    let rev0 = ok(json!({"op":"history","session":s}))["rev"].as_u64().unwrap();
    // the second edit is wrong: nothing of the batch stays
    let v = fail(
        json!({"op":"edit_batch","session":s,"edits":[
            {"target":wall,"action":"move","params":{"dx":2.0}},
            {"target":wall,"action":"set_attr","params":{"name":"GlobalId","value":"x"}},
        ]}),
        422,
        "edit_failed",
    );
    assert_eq!(v["error"]["index"], 1, "{v}");
    assert!(close_to(&bbox(s, &wall), &b0, 1e-9), "rolled back");
    let h = ok(json!({"op":"history","session":s}));
    assert_eq!(
        (h["rev"].as_u64().unwrap(), h["entries"].as_array().unwrap().len()),
        (rev0, 0),
        "{h}"
    );
    // the good batch is a single step
    let e = ok(json!({"op":"edit_batch","session":s,"edits":[
        {"target":wall,"action":"move","params":{"dx":2.0}},
        {"target":wall,"action":"set_attr","params":{"name":"Description","value":"batch"}},
    ]}));
    assert_eq!(e["applied"], 2, "{e}");
    assert_eq!(
        ok(json!({"op":"history","session":s}))["entries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    ok(json!({"op":"undo","session":s}));
    assert!(
        close_to(&bbox(s, &wall), &b0, 1e-9),
        "one undo takes back the whole batch"
    );
    // an empty batch and an unknown action are mistakes
    fail(json!({"op":"edit_batch","session":s,"edits":[]}), 400, "bad_args");
    fail(json!({"op":"edit_batch","session":s}), 400, "bad_args");
    close(s);
}

#[test]
fn unknown_action_is_bad_args() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    fail(
        json!({"op":"edit","session":s,"target":wall,"action":"explode","params":{}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"target":wall,"params":{}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"action":"move","params":{"dx":1}}),
        400,
        "bad_args",
    );
    // Phase 6A made these real actions: without their parameters they are a bad request, not "unsupported"
    for a in ["add_wall", "add_slab", "add_opening"] {
        fail(
            json!({"op":"edit","session":s,"target":wall,"action":a,"params":{}}),
            400,
            "bad_args",
        );
    }
    close(s);
}

#[test]
fn save_rules() {
    let (_g, dir) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    ok(json!({"op":"edit","session":s,"target":wall,"action":"set_attr","params":{"name":"Name","value":"S"}}));
    // no target, no overwrite
    fail(json!({"op":"save","session":s}), 400, "bad_args");
    // the source file is not written without "overwrite"
    let original = std::fs::read(dir.join("fzk.ifc")).unwrap();
    fail(json!({"op":"save","session":s,"file":"fzk.ifc"}), 400, "bad_args");
    fail(json!({"op":"save","session":s,"file":"fzk.ifc"}), 400, "bad_args");
    assert_eq!(original, std::fs::read(dir.join("fzk.ifc")).unwrap());
    // a drawing format for a model
    fail(
        json!({"op":"save_as_dxf","session":s,"file":"x.dxf"}),
        422,
        "not_supported_for_format",
    );
    // a folder that does not exist is not created
    fail(
        json!({"op":"save","session":s,"path":"/nonexistent-dir-sikkatu/x.ifc"}),
        500,
        "io",
    );
    assert!(!Path::new("/nonexistent-dir-sikkatu").exists());
    // "file" with "session" is the output
    let d = ok(json!({"op":"save","session":s,"file":"save_rules_out.ifc"}));
    assert!(d["saved"].is_string(), "{d}");
    assert_eq!(
        ok(json!({"op":"history","session":s}))["entries"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "saving keeps the history"
    );
    // overwrite the copy that was just written; the session is still usable and the copy is not left half-written
    let d = ok(json!({"op":"save","session":s,"file":"save_rules_out.ifc","overwrite":true}));
    assert!(d["saved"].is_string(), "{d}");
    assert!(!dir.join("save_rules_out.ifc.partial").exists());
    // overwrite of the source of the session
    ok(json!({"op":"save","session":s,"overwrite":true}));
    assert_ne!(original, std::fs::read(dir.join("fzk.ifc")).unwrap());
    let e = ok(json!({"op":"history","session":s}));
    assert_eq!(e["unsaved"], false, "{e}");
    close(s);
    std::fs::write(dir.join("fzk.ifc"), original).unwrap(); // the other tests start from the original
}

#[test]
fn a_refused_batch_leaves_model_and_history_alone() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let b0 = bbox(s, &wall);
    // fill the history up to its limit, so that a step taken back must not push the oldest one out
    for i in 0..20 {
        ok(json!({"op":"edit","session":s,"target":wall,"action":"move","params":{"dx":0.01, "dy": i as f64 * 0.001}}));
    }
    let b20 = bbox(s, &wall);
    // two edits are applied, the third is refused: all three are taken back
    let v = fail(
        json!({"op":"edit_batch","session":s,"edits":[
            {"target":wall,"action":"move","params":{"dx":1.0}},
            {"target":wall,"action":"set_attr","params":{"name":"Description","value":"d"}},
            {"target":"0000000000000000000000","action":"delete","params":{}},
        ]}),
        422,
        "edit_failed",
    );
    assert_eq!(v["error"]["index"], 2, "{v}");
    assert!(close_to(&bbox(s, &wall), &b20, 1e-9));
    let h = ok(json!({"op":"history","session":s}));
    assert_eq!(
        (h["rev"].as_u64().unwrap(), h["entries"].as_array().unwrap().len()),
        (20, 20),
        "{h}"
    );
    // the history still works to its oldest step
    for _ in 0..20 {
        ok(json!({"op":"undo","session":s}));
    }
    assert!(close_to(&bbox(s, &wall), &b0, 1e-9));
    for _ in 0..20 {
        ok(json!({"op":"redo","session":s}));
    }
    assert!(close_to(&bbox(s, &wall), &b20, 1e-9));
    // a batch that is not atomic keeps what worked and says what did not
    let e = ok(json!({"op":"edit_batch","session":s,"atomic":false,"edits":[
        {"target":wall,"action":"set_attr","params":{"name":"Description","value":"kept"}},
        {"target":"0000000000000000000000","action":"delete","params":{}},
    ]}));
    assert_eq!(e["applied"], 1, "{e}");
    assert_eq!(e["results"][0]["ok"], true);
    assert_eq!(e["results"][1]["ok"], false);
    assert_eq!(e["results"][1]["error"]["code"], "not_found");
    assert_eq!(
        ok(json!({"op":"history","session":s}))["entries"]
            .as_array()
            .unwrap()
            .len(),
        20
    );
    close(s);
}

#[test]
fn a_new_error_found_by_validate_is_reported_or_undone() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (wall, _) = first(s, "IfcWall");
    let types = ok(json!({"op":"find","session":s,"selector":"IfcWindowType","limit":1}));
    let wt = types["items"][0]["guid"].as_str().unwrap().to_string();
    // a wall given a window type: if that is an error for the validator, `edit` says so and `edit_batch` undoes it
    let (st, v) = ask(
        json!({"op":"edit_batch","session":s,"edits":[{"target":wall,"action":"retype","params":{"type_guid":wt}}]}),
    );
    let h = ok(json!({"op":"history","session":s}));
    if st == 200 {
        assert_eq!(v["data"]["validate"]["new_errors"], 0, "{v}");
        assert_eq!(h["rev"], 1);
    } else {
        assert_eq!((st, v["error"]["code"].as_str()), (422, Some("edit_failed")), "{v}");
        assert!(v["error"]["msg"].as_str().unwrap().contains("validate"), "{v}");
        assert_eq!(
            (h["rev"].as_u64().unwrap(), h["entries"].as_array().unwrap().len()),
            (0, 0),
            "{h}"
        );
    }
    // the same with validate switched off: applied whatever the validator says
    let (st, _) = ask(
        json!({"op":"edit","session":s,"validate":false,"target":wall,"action":"set_attr","params":{"name":"Description","value":"v"}}),
    );
    assert_eq!(st, 200);
    close(s);
}

// ---------------------------------------------------------------------------------------- drawings

fn layers_by_handle(s: u64) -> BTreeMap<String, String> {
    let d = ok(json!({"op":"scene","session":s}));
    d["prims"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["h"].as_str().unwrap().to_string(),
                p["l"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn dxf_set_layer_touches_only_its_handle() {
    let (_g, dir) = setup();
    let s = open("ex2000.dxf");
    let before = layers_by_handle(s);
    let target = "250";
    assert!(before.contains_key(target));
    let e = ok(json!({"op":"edit","session":s,"target":target,"action":"set_layer","params":{"layer":"Sikkatu-New"}}));
    assert_eq!(e["changed"][0], target, "{e}");
    let after = layers_by_handle(s);
    assert_eq!(after[target], "Sikkatu-New");
    for (h, l) in &before {
        if h != target {
            assert_eq!(&after[h], l, "handle {h} was not asked for");
        }
    }
    // the layer exists in the file that is saved, and the handle keeps its place
    save_to(s, "set_layer.dxf");
    close(s);
    let t = open("set_layer.dxf");
    assert_eq!(layers_by_handle(t)[target], "Sikkatu-New");
    close(t);
    assert!(dir.join("set_layer.dxf").exists());
}

#[test]
fn dxf_actions_round_trip() {
    let (_g, _d) = setup();
    let s = open("ex2000.dxf");
    let scene0 = ok(json!({"op":"scene","session":s}));
    let line = |d: &Value, h: &str| {
        d["prims"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["h"] == h)
            .cloned()
            .unwrap()
    };
    let l0 = line(&scene0, "250");
    let p0: Vec<f64> = l0["p"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();

    ok(json!({"op":"edit","session":s,"target":"250","action":"set_color","params":{"aci":1}}));
    ok(json!({"op":"edit","session":s,"target":"251","action":"set_color","params":{"rgb":[0, 128, 255]}}));
    ok(json!({"op":"edit","session":s,"target":"250","action":"move","params":{"dx":10.0,"dy":-5.0,"dz":0.0}}));
    let sc = ok(json!({"op":"scene","session":s}));
    let l1 = line(&sc, "250");
    let p1: Vec<f64> = l1["p"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!(
        (p1[0] - p0[0] - 10.0).abs() < 1e-9 && (p1[1] - p0[1] + 5.0).abs() < 1e-9,
        "{p0:?} -> {p1:?}"
    );
    assert_eq!(l1["col"], 0xFF0000, "ACI 1 is red: {l1}");
    assert_eq!(line(&sc, "251")["col"], 0x0080FF);

    // rotate 180 degrees about the first end: that end stays, the other flips
    ok(json!({"op":"edit","session":s,"target":"250","action":"rotate","params":{"deg":180.0,"about":[p1[0], p1[1]]}}));
    let p2: Vec<f64> = line(&ok(json!({"op":"scene","session":s})), "250")["p"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!((p2[0] - p1[0]).abs() < 1e-9 && (p2[1] - p1[1]).abs() < 1e-9);
    assert!(
        (p2[3] - (2.0 * p1[0] - p1[3])).abs() < 1e-6 && (p2[4] - (2.0 * p1[1] - p1[4])).abs() < 1e-6,
        "{p1:?} -> {p2:?}"
    );

    // scale about the first end
    ok(json!({"op":"edit","session":s,"target":"250","action":"scale","params":{"factor":2.0,"about":[p2[0], p2[1]]}}));
    let p3: Vec<f64> = line(&ok(json!({"op":"scene","session":s})), "250")["p"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect();
    assert!((p3[3] - p2[0] - 2.0 * (p2[3] - p2[0])).abs() < 1e-6, "{p2:?} -> {p3:?}");

    // text
    let texts: Vec<Value> = sc["prims"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["ty"] == "TEXT")
        .cloned()
        .collect();
    let t = texts[0]["h"].as_str().unwrap().to_string();
    ok(json!({"op":"edit","session":s,"target":t,"action":"set_text","params":{"text":"Sikkatu 123"}}));
    let sc = ok(json!({"op":"scene","session":s}));
    assert_eq!(line(&sc, &t)["s"], "Sikkatu 123");

    // identity for other programs
    ok(
        json!({"op":"edit","session":s,"target":"251","action":"set_xdata_guid","params":{"guid":"3vB2YO$MX4xv5uCy2eEzJq"}}),
    );

    // delete, then undo gives it back
    let n0 = ok(json!({"op":"scene","session":s}))["prims"].as_array().unwrap().len();
    ok(json!({"op":"edit","session":s,"target":"252","action":"delete","params":{}}));
    let n1 = ok(json!({"op":"scene","session":s}))["prims"].as_array().unwrap().len();
    assert_eq!(n1, n0 - 1);
    ok(json!({"op":"undo","session":s}));
    assert_eq!(
        ok(json!({"op":"scene","session":s}))["prims"].as_array().unwrap().len(),
        n0
    );
    ok(json!({"op":"redo","session":s}));

    let d = ok(json!({"op":"save_as_dxf","session":s,"file":"round_trip.dxf","allow_loss":true}));
    assert!(d["saved"].is_string(), "{d}");
    close(s);
    let t2 = open("round_trip.dxf");
    let sc2 = ok(json!({"op":"scene","session":t2}));
    assert_eq!(line(&sc2, &t)["s"], "Sikkatu 123");
    // R2000 has no true colour: the writer keeps the nearest ACI colour (150 = 0,127,255)
    assert_eq!(line(&sc2, "251")["col"], 0x007FFF);
    assert!(
        sc2["prims"].as_array().unwrap().iter().all(|p| p["h"] != "252"),
        "the deleted handle is gone"
    );
    close(t2);
}

#[test]
fn drawing_edits_refuse_bad_input() {
    let (_g, _d) = setup();
    let s = open("ex2000.dxf");
    fail(
        json!({"op":"edit","session":s,"target":"zz","action":"delete","params":{}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"target":"FFFFF","action":"delete","params":{}}),
        404,
        "not_found",
    );
    fail(
        json!({"op":"edit","session":s,"target":"250","action":"set_layer","params":{}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"target":"250","action":"set_color","params":{"aci":999}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"target":"250","action":"scale","params":{"factor":0.0}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"target":"250","action":"set_text","params":{"text":"x"}}),
        422,
        "not_supported_for_format",
    ); // a line has no text
       // an IFC action on a drawing is an action the drawing does not know
    fail(
        json!({"op":"edit","session":s,"target":"250","action":"set_attr","params":{"name":"Name","value":"x"}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"target":"250","action":"retype","params":{}}),
        400,
        "bad_args",
    );
    assert_eq!(
        ok(json!({"op":"history","session":s}))["entries"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    close(s);
}

#[test]
fn bodies_are_not_lost_silently() {
    let (_g, _d) = setup();
    let s = open("solids.dxf");
    ok(json!({"op":"edit","session":s,"target":"99","action":"set_layer","params":{"layer":"Solids"}}));
    // either the 3D solids come back out of the writer, or the save says that they did not
    let (st, v) = ask(json!({"op":"save_as_dxf","session":s,"file":"solids_out.dxf"}));
    match st {
        200 => {
            let t = open("solids_out.dxf");
            assert_eq!(ok(json!({"op":"scene","session":t}))["counts"]["3DSOLID"], 4, "{v}");
            close(t);
        }
        422 => assert_eq!(v["error"]["code"], "lossy_save", "{v}"),
        other => panic!("{other}: {v}"),
    }
    close(s);
}

// ---------------------------------------------------------------------------- history and sessions

#[test]
fn history_keeps_twenty_steps() {
    let (_g, _d) = setup();
    let s = open("points.dxf");
    for i in 0..25 {
        ok(json!({"op":"edit","session":s,"target":"2F","action":"move","params":{"dx":1.0, "dy": i as f64}}));
    }
    let h = ok(json!({"op":"history","session":s}));
    assert_eq!(h["entries"].as_array().unwrap().len(), 20, "{h}");
    assert_eq!(h["limits"]["steps"], 20);
    assert_eq!(h["rev"], 25);
    for _ in 0..20 {
        ok(json!({"op":"undo","session":s}));
    }
    fail(json!({"op":"undo","session":s}), 404, "not_found");
    close(s);
}

#[test]
fn an_edited_session_is_not_dropped_to_make_room() {
    let (_g, _d) = setup();
    // opened by a request on "file" (not by `open`), so that it could be dropped to make room: the edit pins it
    let e = ok(json!({"op":"edit","file":"points.dxf","target":"2F","action":"move","params":{"dx":3.0}}));
    assert_eq!(e["applied"], 1, "{e}");
    let list = ok(json!({"op":"sessions"}));
    let me = list["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["file"] == "points.dxf")
        .unwrap()
        .clone();
    assert_eq!(
        (me["auto"].clone(), me["unsaved"].clone(), me["rev"].clone()),
        (json!(false), json!(true), json!(1)),
        "{me}"
    );
    let sid = me["session"].as_u64().unwrap();
    // more files than there is room for: the ones opened by a request come and go, the edited one stays
    for name in [
        "ex2000.dxf",
        "solids.dxf",
        "huge.dwg",
        "fzk.ifc",
        "ex2000.dxf",
        "sparingen.dwg",
    ] {
        ok(json!({"op":"info","file":name}));
    }
    let h = ok(json!({"op":"history","session":sid}));
    assert_eq!(
        h["entries"].as_array().unwrap().len(),
        1,
        "the unsaved edit is still there: {h}"
    );
    // a copy elsewhere keeps it unsaved (1.3.5, А4): the source file has not got the edit
    let copy = ok(json!({"op":"save","session":sid,"file":"pinned_out.dxf"}));
    assert_eq!(copy["copy"], true, "{copy}");
    let h = ok(json!({"op":"history","session":sid}));
    assert_eq!(h["unsaved"], true, "{h}");
    // once it is written over its source it is a session like the others
    ok(json!({"op":"save","session":sid,"overwrite":true}));
    let h = ok(json!({"op":"history","session":sid}));
    assert_eq!(h["unsaved"], false, "{h}");
}

#[test]
fn a_big_drawing_is_edited_and_saved() {
    let (_g, dir) = setup();
    let s = open("huge.dwg");
    let sc = ok(json!({"op":"scene","session":s}));
    let h = sc["prims"][0]["h"]
        .as_str()
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .to_string();
    ok(json!({"op":"edit","session":s,"target":h,"action":"set_layer","params":{"layer":"Sikkatu"}}));
    let d = ok(json!({"op":"save","session":s,"file":"huge_out.dwg","allow_loss":true}));
    assert!(d["saved"].is_string(), "{d}");
    assert!(dir.join("huge_out.dwg").metadata().unwrap().len() > 1000);
    close(s);
    let t = open("huge_out.dwg");
    assert!(ok(json!({"op":"scene","session":t}))["prims"].as_array().unwrap().len() > 100);
    close(t);
}

/// Points of every primitive by handle, as the scene lists them.
fn points_by_handle(s: u64) -> BTreeMap<String, Vec<Vec<f64>>> {
    let d = ok(json!({"op":"scene","session":s}));
    let mut m: BTreeMap<String, Vec<Vec<f64>>> = BTreeMap::new();
    for p in d["prims"].as_array().unwrap() {
        let pts = p["p"]
            .as_array()
            .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
            .unwrap_or_default();
        m.entry(p["h"].as_str().unwrap().to_string()).or_default().push(pts);
    }
    m
}

#[test]
fn a_line_of_a_real_dwg_moves_and_the_rest_stays() {
    let (_g, _d) = setup();
    let s = open("sparingen.dwg");
    let before = points_by_handle(s);
    let target = before
        .iter()
        .find(|(h, v)| !h.contains('/') && v[0].len() >= 6)
        .map(|(h, _)| h.clone())
        .unwrap();
    ok(json!({"op":"edit","session":s,"target":target,"action":"move","params":{"dx":100.0}}));
    let d = ok(json!({"op":"save_as_dxf","session":s,"file":"sparingen_out.dxf"}));
    assert!(d["saved"].is_string(), "{d}");
    close(s);
    let t = open("sparingen_out.dxf");
    let after = points_by_handle(t);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>(),
        "the same entities, by handle"
    );
    for (h, pts) in &before {
        let moved = h == &target;
        for (a, b) in pts.iter().zip(&after[h]) {
            assert_eq!(a.len(), b.len(), "{h}");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                let want = if moved && i % 3 == 0 { x + 100.0 } else { *x };
                assert!((want - y).abs() < 1e-6, "{h}[{i}]: {x} -> {y}, wanted {want}");
            }
        }
    }
    close(t);
}
