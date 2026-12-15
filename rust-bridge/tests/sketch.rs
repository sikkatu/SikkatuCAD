// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// С25 (ТЗ SikkatuCAD 5): the house sketch for Sikkatu. A two-storey house is drawn the way the sketch tools of the app
// draw it (`new_dxf` with the template, `edit` `sketch_add`), saved, read back as a file: it holds exactly the layers
// of the agreement, every label has its kind in XDATA and lies inside its outline, and `sketch` finds nothing wrong;
// then the findings of a bad sketch, one by one.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use acadrust::entities::EntityType;
use acadrust::io::dxf::DxfReader;
use cadbridge::api_global::call;
use cadbridge::sketch;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-sketch-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    call(r#"{"op":"close_all"}"#, true);
    (guard, dir.clone())
}

fn ask(req: Value) -> Value {
    let (_, b) = call(&req.to_string(), true);
    serde_json::from_str(&b).unwrap()
}

fn ok(req: Value) -> Value {
    let v = ask(req.clone());
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

fn add(s: u64, item: Value) -> Value {
    ok(json!({"op":"edit","session":s,"action":"sketch_add","params":item}))
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Value {
    json!([[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

/// A plot of 20 x 15 m, a ground floor of five rooms and an upper floor of three, a stair, doors, windows, the entrance
/// and the north: the ten minutes of the acceptance, as requests.
fn a_two_storey_house(s: u64) {
    add(s, json!({"item":"plot","pts": rect(0.0, 0.0, 20000.0, 15000.0)}));
    let ground = [
        ("living", "Гостиная", rect(3000.0, 3000.0, 9000.0, 8000.0)),
        ("kitchen", "Кухня", rect(9000.0, 3000.0, 13000.0, 6000.0)),
        ("hall", "Холл", rect(9000.0, 6000.0, 13000.0, 8000.0)),
        ("bathroom", "Санузел", rect(3000.0, 8000.0, 6000.0, 10000.0)),
        ("corridor", "Коридор", rect(6000.0, 8000.0, 13000.0, 10000.0)),
    ];
    for (kind, name, pts) in ground {
        add(s, json!({"item":"room","kind":kind,"name":name,"pts":pts}));
    }
    let upper = [
        ("bedroom", "Спальня 1", rect(3000.0, 3000.0, 8000.0, 8000.0)),
        ("bedroom", "Спальня 2", rect(8000.0, 3000.0, 13000.0, 8000.0)),
        ("toilet", "Туалет", rect(3000.0, 8000.0, 6000.0, 10000.0)),
    ];
    for (kind, name, pts) in upper {
        add(s, json!({"item":"room","storey":2,"kind":kind,"name":name,"pts":pts}));
    }
    add(s, json!({"item":"stair","pts": rect(10000.0, 8200.0, 12800.0, 9200.0)}));
    // a door on the bottom side of the living room, a window on its left side, one on each upper bedroom
    add(s, json!({"item":"door","at":[6000.0, 3050.0],"width":900}));
    add(s, json!({"item":"window","at":[2950.0, 5500.0],"width":1500}));
    add(s, json!({"item":"window","storey":2,"at":[5500.0, 2980.0],"width":1200}));
    add(s, json!({"item":"window","storey":2,"at":[10500.0, 2980.0],"width":1200}));
    add(s, json!({"item":"entry","at":[6000.0, 2000.0]}));
    add(s, json!({"item":"north","from":[18000.0, 12000.0],"to":[18000.0, 14000.0]}));
}

#[test]
fn a_sketch_holds_the_layers_of_the_agreement_and_its_labels_say_their_kind() {
    let (_g, dir) = setup();
    let s = ok(json!({"op":"new_dxf","units":"mm","template":"house_sketch"}))["session"].as_u64().unwrap();
    a_two_storey_house(s);
    let r = ok(json!({"op":"sketch","session":s}));
    assert_eq!(r["sketch"], true);
    assert!(r["issues"].as_array().unwrap().is_empty(), "a good sketch has no findings: {}", r["issues"]);
    assert_eq!(r["ok"], true);
    assert_eq!(r["rooms"].as_array().unwrap().len(), 8);
    assert_eq!(r["plot"]["area_m2"], 300.0);
    // the ground floor covers 10 x 7 m minus nothing: 6x5 + 4x3 + 4x2 + 3x2 + 7x2 = 70 m²
    assert_eq!(r["plot"]["built_m2"], 70.0);
    assert!((r["plot"]["built_share"].as_f64().unwrap() - 70.0 / 300.0).abs() < 1e-3);
    let living = r["rooms"].as_array().unwrap().iter().find(|x| x["label"]["kind"] == "living").unwrap();
    assert_eq!(living["area_m2"], 30.0);

    // saved as a file and read back
    ok(json!({"op":"save_as_dxf","session":s,"path": dir.join("sketch.dxf").to_str().unwrap(),"overwrite":true}));
    let bytes = std::fs::read(dir.join("sketch.dxf")).unwrap();
    let doc = DxfReader::from_reader(std::io::Cursor::new(bytes)).unwrap().read().unwrap();
    assert_eq!(doc.header.insertion_units, 4);
    let layers: Vec<String> = doc.layers.iter().map(|l| l.name.clone()).filter(|n| n != "0").collect();
    for l in &layers {
        assert!(sketch::split_layer(l).is_some(), "a layer outside the agreement: {l} ({layers:?})");
    }
    for want in ["SKT_PLOT", "SKT_ROOM", "SKT_LABEL", "SKT_ENTRY", "SKT_NORTH", "SKT_DOOR", "SKT_WINDOW", "SKT_STAIR", "SKT_ROOM-2", "SKT_LABEL-2", "SKT_WINDOW-2"] {
        assert!(layers.iter().any(|l| l == want), "{want} missing: {layers:?}");
    }
    let mut labels = 0;
    for e in doc.entities() {
        if let Some((sketch::LABEL, storey)) = sketch::split_layer(&e.common().layer) {
            labels += 1;
            let kind = sketch::kind_of_xdata(e).unwrap_or_else(|| panic!("a label without kind: {e:?}"));
            assert!(sketch::KINDS.contains(&kind.as_str()));
            let EntityType::MText(m) = e else { panic!("a label is an MTEXT") };
            let at = [m.insertion_point.x, m.insertion_point.y];
            // its outline: the room of its storey that holds its point
            let holder = doc.entities().filter(|r| sketch::split_layer(&r.common().layer) == Some((sketch::ROOM, storey))).find(|r| {
                let EntityType::LwPolyline(pl) = r else { return false };
                let pts: Vec<[f64; 2]> = pl.vertices.iter().map(|v| [v.location.x, v.location.y]).collect();
                let n = pts.len();
                let mut odd = false;
                for i in 0..n {
                    let (a, b) = (pts[i], pts[(i + n - 1) % n]);
                    if (a[1] > at[1]) != (b[1] > at[1]) && at[0] < (b[0] - a[0]) * (at[1] - a[1]) / (b[1] - a[1]) + a[0] {
                        odd = !odd;
                    }
                }
                odd
            });
            assert!(holder.is_some(), "the label {} is inside no room of storey {storey}", m.value);
        }
    }
    assert_eq!(labels, 8);
    // the scene draws every name in the middle of its room
    let scene = ok(json!({"op":"scene","session":s}));
    let names: Vec<&Value> = scene["prims"].as_array().unwrap().iter().filter(|p| p["k"] == "TEXT").collect();
    assert_eq!(names.len(), 8);
    ok(json!({"op":"close","session":s}));
}

#[test]
fn a_room_its_label_and_the_plot_are_one_step_of_the_history_each() {
    let _g = setup();
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    let r = add(s, json!({"item":"room","kind":"kitchen","name":"Cocina","pts": rect(0.0, 0.0, 4000.0, 3000.0)}));
    assert_eq!(r["created"].as_array().unwrap().len(), 2, "{r}");
    ok(json!({"op":"undo","session":s}));
    assert!(ok(json!({"op":"sketch","session":s}))["rooms"].as_array().unwrap().is_empty());
    // a second plot replaces the first: a sketch has one
    let a = add(s, json!({"item":"plot","pts": rect(0.0, 0.0, 10000.0, 10000.0)}));
    let b = add(s, json!({"item":"plot","pts": rect(0.0, 0.0, 12000.0, 10000.0)}));
    assert_eq!(b["deleted"], json!([a["created"][0]]), "{b}");
    assert_eq!(ok(json!({"op":"sketch","session":s}))["plot"]["area_m2"], 120.0);
    // a door far from any room, a crossing outline, an unknown kind: refused with a reason
    let far = ask(json!({"op":"edit","session":s,"action":"sketch_add","params":{"item":"door","at":[50000,50000],"width":900}}));
    assert_eq!(far["error"]["code"], "not_found", "{far}");
    let cross = ask(json!({"op":"edit","session":s,"action":"sketch_add","params":{"item":"room","kind":"hall","pts":[[0,0],[10,10],[10,0],[0,10]]}}));
    assert_eq!(cross["error"]["code"], "bad_args", "{cross}");
    let kind = ask(json!({"op":"edit","session":s,"action":"sketch_add","params":{"item":"room","kind":"ballroom","pts":rect(0.0,0.0,1.0,1.0)}}));
    assert_eq!(kind["error"]["code"], "bad_args", "{kind}");
    ok(json!({"op":"close","session":s}));
}

/// The codes of the findings of a sketch.
fn codes(s: u64) -> Vec<String> {
    let r = ok(json!({"op":"sketch","session":s}));
    let mut v: Vec<String> = r["issues"].as_array().unwrap().iter().map(|i| i["code"].as_str().unwrap().to_string()).collect();
    v.sort();
    v
}

#[test]
fn a_bad_sketch_says_what_is_wrong_and_names_its_objects() {
    let _g = setup();
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(s, json!({"item":"plot","pts": rect(0.0, 0.0, 20000.0, 15000.0)}));
    add(s, json!({"item":"room","kind":"living","name":"Sala","pts": rect(1000.0, 1000.0, 6000.0, 6000.0)}));
    assert!(codes(s).is_empty());
    // two rooms of one storey on top of each other
    add(s, json!({"item":"room","kind":"kitchen","name":"Cocina","pts": rect(4000.0, 1000.0, 9000.0, 6000.0)}));
    assert_eq!(codes(s), vec!["sketch-room-overlap"]);
    ok(json!({"op":"undo","session":s}));
    // a room that runs off the plot
    add(s, json!({"item":"room","kind":"terrace","name":"Terraza","pts": rect(18000.0, 1000.0, 23000.0, 4000.0)}));
    assert_eq!(codes(s), vec!["sketch-room-outside-plot"]);
    ok(json!({"op":"undo","session":s}));
    // a room without a label (an outline drawn by hand on the layer) and one with a name Sikkatu does not know
    ok(json!({"op":"add","session":s,"type":"LWPOLYLINE","layer":"SKT_ROOM","params":{"pts":[[7000,7000],[9000,7000],[9000,9000],[7000,9000]],"closed":true}}));
    ok(json!({"op":"add","session":s,"type":"MTEXT","layer":"SKT_LABEL","params":{"at":[3000,3000],"height":250,"text":"Wintergarten"}}));
    assert_eq!(codes(s), vec!["sketch-label-many", "sketch-label-missing"]);
    ok(json!({"op":"undo","session":s}));
    ok(json!({"op":"undo","session":s}));
    // a second storey without a stair below it, a window that is on no wall
    add(s, json!({"item":"room","storey":2,"kind":"bedroom","name":"Recámara","pts": rect(1000.0, 1000.0, 6000.0, 6000.0)}));
    let w = add(s, json!({"item":"window","storey":2,"at":[1000.0, 3000.0],"width":1200}));
    ok(json!({"op":"edit","session":s,"target":w["h"],"action":"move","params":{"dx":500}}));
    let found = ok(json!({"op":"sketch","session":s}));
    let list = found["issues"].as_array().unwrap();
    assert_eq!(codes(s), vec!["sketch-opening-off-wall", "sketch-stair-missing"], "{found}");
    let off = list.iter().find(|i| i["code"] == "sketch-opening-off-wall").unwrap();
    assert_eq!(off["handles"], json!([w["h"]]), "a finding names its objects, so the screen can show them");
    assert_eq!(list.iter().find(|i| i["code"] == "sketch-stair-missing").unwrap()["storey"], 1);
    ok(json!({"op":"close","session":s}));
}

#[test]
fn a_plot_in_metres_is_suspected_of_wrong_units() {
    let _g = setup();
    // units say millimetres, the numbers are metres: a plot of 20 x 15 "mm"
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(s, json!({"item":"plot","pts": rect(0.0, 0.0, 20.0, 15.0)}));
    let r = ok(json!({"op":"sketch","session":s}));
    assert_eq!(r["issues"][0]["code"], "sketch-units-suspect", "{r}");
    assert_eq!(r["ok"], false);
    ok(json!({"op":"close","session":s}));
}
