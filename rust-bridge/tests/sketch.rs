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
    assert_eq!(r["issues"][0]["data"]["suggest_insunits"], 6, "{r}");
    assert_eq!(r["ok"], false);
    ok(json!({"op":"close","session":s}));
}

// ---------------------------------------------------------------- the reading of the sketch as Sikkatu PR 3.13 reads it

/// A sketch of Sikkatu (`tests/fixtures/sikkatu-<name>.dxf`, see its README), opened as the app opens a file.
fn open_sikkatu(dir: &std::path::Path, name: &str) -> u64 {
    let file = format!("sikkatu-{name}.dxf");
    let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(&file);
    std::fs::copy(from, dir.join(&file)).unwrap();
    ok(json!({"op":"open","file":file}))["session"].as_u64().unwrap()
}

fn issue_of<'a>(r: &'a Value, code: &str) -> &'a Value {
    r["issues"].as_array().unwrap().iter().find(|i| i["code"] == code).unwrap_or_else(|| panic!("no {code}: {r}"))
}

fn areas(r: &Value) -> Vec<(String, f64)> {
    r["rooms"].as_array().unwrap().iter().map(|x| (x["h"].as_str().unwrap().to_string(), x["area_m2"].as_f64().unwrap())).collect()
}

/// The sketches of Sikkatu give the codes Sikkatu gives them (its `sketch.read` after PR 3.13): s01-s06 and p01-p05 as
/// before, s07 drawn by hand reads as s01 with its bay, s08 names what it does not take, s09 is told to be in metres,
/// s10 in metres of UTM is read from the corner of its plot.
#[test]
fn the_sketches_of_sikkatu_give_the_codes_of_sikkatu() {
    let (_g, dir) = setup();
    let table: [(&str, &[&str]); 15] = [
        ("s01", &[]),
        ("s02", &["sketch-units-suspect"]),
        ("s03", &["sketch-open-contour"]),
        ("s04", &["sketch-self-intersect"]),
        ("s05", &["sketch-room-outside-plot"]),
        ("s06", &["sketch-label-unknown"]),
        ("s07", &[]),
        ("s08", &["sketch-entity-unused"]),
        ("s09", &["sketch-units-suspect"]),
        ("s10", &["sketch-origin-moved"]),
        ("p01", &[]),
        ("p02", &[]),
        ("p03", &[]),
        ("p04", &["sketch-room-overlap", "sketch-room-overlap"]),
        ("p05", &[]),
    ];
    let mut read = std::collections::HashMap::new();
    for (name, want) in table {
        let s = open_sikkatu(&dir, name);
        assert_eq!(codes(s), want, "{name}");
        read.insert(name, ok(json!({"op":"sketch","session":s})));
        ok(json!({"op":"close","session":s}));
    }
    let s01 = &read["s01"];
    // s02 drawn in metres without units, s09 in metres in a drawing of millimetres (no plot: by its rooms)
    assert_eq!(read["s02"]["issues"][0]["data"]["suggest_insunits"], 6);
    let s09 = &read["s09"]["issues"][0];
    assert_eq!((&s09["data"]["suggest_insunits"], &s09["data"]["insunits"]), (&json!(6), &json!(4)), "{s09}");
    assert!(s09["data"]["room_side_mm"].as_f64().unwrap() < 1000.0, "{s09}");
    assert_eq!(s09["handles"], json!([]));
    // the findings name the room by its caption
    assert_eq!(issue_of(&read["s03"], "sketch-open-contour")["data"]["room"], "Кухня");
    assert_eq!(issue_of(&read["s04"], "sketch-self-intersect")["data"]["room"], "Кухня");
    assert_eq!(issue_of(&read["s05"], "sketch-room-outside-plot")["data"]["room"], "Терраса");
    let overlap = issue_of(&read["p04"], "sketch-room-overlap");
    assert_eq!((&overlap["data"]["room"], &overlap["data"]["other"]), (&json!("Гостиная"), &json!("Холл")), "{overlap}");
    // s07: the kitchen closed by the click (four points: 19 m², with the fifth 18.95), the bay along its arc (+2.38 m²,
    // by its chord nothing), the kitchen from the escapes of an old code page, the bedroom without its area line
    let s07 = &read["s07"];
    let (a07, a01) = (areas(s07), areas(s01));
    assert_eq!(a07.len(), a01.len());
    for ((h, a), (h1, b)) in a07.iter().zip(&a01) {
        assert_eq!(h, h1);
        let want = if h == "31" { b + 2.38 } else { *b };
        assert!((a - want).abs() < 0.006, "{h}: {a} {want}");
    }
    let label = |r: &Value, h: &str| r["rooms"].as_array().unwrap().iter().find(|x| x["h"] == h).unwrap()["label"].clone();
    assert_eq!(label(s07, "33")["text"], "Кухня");
    assert_eq!(label(s07, "33")["kind"], "kitchen");
    assert_eq!(label(s07, "37")["text"], "Спальня 1");
    // s08: the three objects in the order of the file, the rest read as s01
    let s08 = issue_of(&read["s08"], "sketch-entity-unused");
    let items: Vec<(String, String)> = s08["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["type"].as_str().unwrap().to_string(), i["layer"].as_str().unwrap().to_string()))
        .collect();
    let want: Vec<(String, String)> =
        [("CIRCLE", "SKT_ROOM"), ("LINE", "SKT_PLOT"), ("TEXT", "SKT_TREE")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    assert_eq!(items, want, "{s08}");
    assert_eq!(s08["handles"].as_array().unwrap().len(), 3);
    assert_eq!(s08["data"]["items"][0]["h"], s08["handles"][0]);
    assert_eq!(areas(&read["s08"]), a01);
    // s10: read from the corner of the plot floored to a whole metre; the areas of s01, the coordinates of the drawing
    let s10 = issue_of(&read["s10"], "sketch-origin-moved");
    assert_eq!(s10["data"]["origin_mm"], json!([412_345_000_i64, 6_012_345_000_i64]), "{s10}");
    assert_eq!(s10["level"], "warning");
    assert_eq!(areas(&read["s10"]), a01);
    let at = read["s10"]["rooms"][0]["at"][0].as_f64().unwrap();
    assert!(at > 412_345.0, "the drawing keeps its coordinates: {at}");
}

/// Objects of the layers SKT the reading does not take are one finding: a LINE where a room is a closed polyline, a
/// CIRCLE on the plot, a layer it does not know and a storey beyond 9; a layer of another name is no part of the sketch.
#[test]
fn objects_the_reading_does_not_take_are_named() {
    let _g = setup();
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(s, json!({"item":"plot","pts": rect(0.0, 0.0, 20000.0, 30000.0)}));
    add(s, json!({"item":"room","kind":"kitchen","pts": rect(1000.0, 1000.0, 5000.0, 5000.0)}));
    let mut made = Vec::new();
    for (ty, layer, params) in [
        ("LINE", "SKT_ROOM", json!({"start":[1000,9000],"end":[5000,9000]})),
        ("CIRCLE", "SKT_PLOT", json!({"center":[3000,3000],"radius":200})),
        ("POINT", "SKT_ROOMS", json!({"at":[100,100]})),
        ("TEXT", "SKT_LABEL-12", json!({"at":[3000,3000],"height":250,"text":"x"})),
    ] {
        made.push(ok(json!({"op":"add","session":s,"type":ty,"layer":layer,"params":params}))["h"].clone());
    }
    ok(json!({"op":"add","session":s,"type":"LINE","layer":"0","params":{"start":[0,0],"end":[1,1]}}));
    let r = ok(json!({"op":"sketch","session":s}));
    let un = issue_of(&r, "sketch-entity-unused");
    assert_eq!(un["level"], "warning");
    assert_eq!(un["handles"], json!(made), "{un}");
    let kinds: Vec<&str> = un["data"]["items"].as_array().unwrap().iter().map(|i| i["type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["LINE", "CIRCLE", "POINT", "TEXT"]);
    assert_eq!(un["data"]["items"][3]["layer"], "SKT_LABEL-12");
    assert_eq!(codes(s), vec!["sketch-entity-unused"], "one finding for all of them");
    ok(json!({"op":"close","session":s}));
}

/// Units that do not fit the sizes are named with the units that do: by the plot, by the rooms of a sketch without a
/// plot, by the extent of the objects (beyond 10 km nothing else is judged).
#[test]
fn units_that_do_not_fit_are_named_with_the_units_that_do() {
    let _g = setup();
    let room = |s: u64, x: f64| {
        ok(json!({"op":"add","session":s,"type":"LWPOLYLINE","layer":"SKT_ROOM",
            "params":{"pts":[[x,0],[x+3000.0,0],[x+3000.0,3000],[x,3000]],"closed":true}}));
    };
    // a plot of 20 x 30 "metres": the objects spread over 30 km, millimetres fit
    let s = ok(json!({"op":"new_dxf","units":"m"}))["session"].as_u64().unwrap();
    ok(json!({"op":"add","session":s,"type":"LWPOLYLINE","layer":"SKT_PLOT","params":{"pts":[[0,0],[20000,0],[20000,30000],[0,30000]],"closed":true}}));
    room(s, 1000.0);
    let r = ok(json!({"op":"sketch","session":s}));
    assert_eq!(r["issues"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["issues"][0]["data"]["suggest_insunits"], 4, "{r}");
    assert_eq!(r["issues"][0]["data"]["extent_mm"], 30_000_000.0, "{r}");
    // rooms of 3000 "metres" without a plot
    let t = ok(json!({"op":"new_dxf","units":"m"}))["session"].as_u64().unwrap();
    room(t, 0.0);
    room(t, 5000.0);
    let r = ok(json!({"op":"sketch","session":t}));
    assert_eq!(r["issues"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["issues"][0]["code"], "sketch-units-suspect");
    assert_eq!(r["issues"][0]["data"]["room_side_mm"], 3_000_000.0, "{r}");
    assert_eq!(r["issues"][0]["data"]["suggest_insunits"], 4, "{r}");
    // the usual rooms fit: a store of 900 mm among them is no matter
    let u = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    room(u, 0.0);
    room(u, 4000.0);
    ok(json!({"op":"add","session":u,"type":"LWPOLYLINE","layer":"SKT_ROOM","params":{"pts":[[8000,0],[8900,0],[8900,900],[8000,900]],"closed":true}}));
    assert!(!codes(u).contains(&"sketch-units-suspect".to_string()));
    // objects 20 km apart: the extent says the units are wrong, no units fit it
    room(u, 20_000_000.0);
    let r = ok(json!({"op":"sketch","session":u}));
    assert_eq!(r["issues"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["issues"][0]["code"], "sketch-units-suspect");
    assert!(r["issues"][0]["data"]["extent_mm"].as_f64().unwrap() > 10_000_000.0, "{r}");
    assert!(r["issues"][0]["data"].get("suggest_insunits").is_none(), "{r}");
    for x in [s, t, u] {
        ok(json!({"op":"close","session":x}));
    }
}

/// A sketch drawn in metres of UTM is read by Sikkatu from the corner of its plot floored to a whole metre: one warning,
/// and the drawing keeps its coordinates.
#[test]
fn a_sketch_far_from_the_origin_says_so_and_keeps_its_coordinates() {
    let _g = setup();
    let (e, n) = (650_123.4, 1_512_345.6);
    let s = ok(json!({"op":"new_dxf","units":"m"}))["session"].as_u64().unwrap();
    let poly = |layer: &str, pts: Value| {
        ok(json!({"op":"add","session":s,"type":"LWPOLYLINE","layer":layer,"params":{"pts":pts,"closed":true}}));
    };
    poly("SKT_PLOT", json!([[e, n], [e + 20.0, n], [e + 20.0, n + 30.0], [e, n + 30.0]]));
    poly("SKT_ROOM", json!([[e + 2.0, n + 2.0], [e + 6.0, n + 2.0], [e + 6.0, n + 6.0], [e + 2.0, n + 6.0]]));
    ok(json!({"op":"add","session":s,"type":"TEXT","layer":"SKT_LABEL","params":{"at":[e + 3.0, n + 3.0],"height":0.25,"text":"Kitchen"}}));
    let r = ok(json!({"op":"sketch","session":s}));
    assert_eq!(codes(s), vec!["sketch-origin-moved"], "{r}");
    assert_eq!(r["issues"][0]["data"]["origin_mm"], json!([650_123_000_i64, 1_512_345_000_i64]));
    assert_eq!(r["rooms"][0]["area_m2"], 16.0);
    assert_eq!(r["rooms"][0]["at"], json!([e + 3.0, n + 3.0]), "the drawing keeps its coordinates");
    // near the origin nothing is said
    let t = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(t, json!({"item":"plot","pts": rect(-500_000.0, 0.0, -480_000.0, 30_000.0)}));
    assert!(!codes(t).contains(&"sketch-origin-moved".to_string()));
    ok(json!({"op":"close","session":s}));
    ok(json!({"op":"close","session":t}));
}

/// A finding names the room by its caption (`data.room`, `data.other` of an overlap); a room without one by its area.
#[test]
fn findings_name_rooms_by_their_captions() {
    let _g = setup();
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(s, json!({"item":"plot","pts": rect(0.0, 0.0, 20000.0, 15000.0)}));
    add(s, json!({"item":"room","kind":"living","name":"Sala","pts": rect(1000.0, 1000.0, 6000.0, 6000.0)}));
    add(s, json!({"item":"room","kind":"kitchen","name":"Cocina","pts": rect(4000.0, 1000.0, 9000.0, 6000.0)}));
    // an outline drawn by hand without a name, and an open one with a name
    ok(json!({"op":"add","session":s,"type":"LWPOLYLINE","layer":"SKT_ROOM","params":{"pts":[[10000,7000],[13500,7000],[13500,11000],[10000,11000]],"closed":true}}));
    ok(json!({"op":"add","session":s,"type":"LWPOLYLINE","layer":"SKT_ROOM","params":{"pts":[[14000,1000],[18000,1000],[18000,5000],[14000,5000]],"closed":false}}));
    ok(json!({"op":"add","session":s,"type":"MTEXT","layer":"SKT_LABEL","params":{"at":[15000,3000],"height":250,"text":"Baño\\P4 m2"}}));
    let r = ok(json!({"op":"sketch","session":s}));
    let overlap = issue_of(&r, "sketch-room-overlap");
    assert_eq!((&overlap["data"]["room"], &overlap["data"]["other"]), (&json!("Sala"), &json!("Cocina")), "{overlap}");
    assert_eq!(issue_of(&r, "sketch-label-missing")["data"]["area_m2"], 14.0);
    let open = issue_of(&r, "sketch-open-contour");
    assert_eq!(open["data"]["room"], "Baño", "{open}");
    assert_eq!(open["data"]["gap_mm"], 4000.0);
    ok(json!({"op":"close","session":s}));
}

/// The units the check suggests, in one step of the history (`edit` `set_units`): s09, drawn in metres in a drawing of
/// millimetres, reads as s01 without its plot once it is in metres; undo puts the millimetres back; a saved file keeps
/// the metres. The units it already has, a code beyond DXF and no code are refused.
#[test]
fn the_units_the_check_suggests_are_set_in_one_step() {
    let (_g, dir) = setup();
    let s01 = open_sikkatu(&dir, "s01");
    let rooms01 = areas(&ok(json!({"op":"sketch","session":s01})));
    let s = open_sikkatu(&dir, "s09");
    let found = ok(json!({"op":"sketch","session":s}));
    let u = found["issues"][0]["data"]["suggest_insunits"].clone();
    let e = ok(json!({"op":"edit","session":s,"action":"set_units","params":{"insunits": u}}));
    assert_eq!((&e["old"], &e["new"]), (&json!(4), &json!(6)), "{e}");
    let r = ok(json!({"op":"sketch","session":s}));
    assert_eq!(codes(s), vec!["sketch-plot-missing"], "{r}");
    assert_eq!(areas(&r), rooms01, "the rooms of s01");
    // one step back: the millimetres and their finding again
    ok(json!({"op":"undo","session":s}));
    assert_eq!(codes(s), vec!["sketch-units-suspect"]);
    ok(json!({"op":"redo","session":s}));
    assert_eq!(codes(s), vec!["sketch-plot-missing"]);
    // the saved file is in metres
    let path = dir.join("s09-in-metres.dxf");
    ok(json!({"op":"save_as_dxf","session":s,"path": path.to_str().unwrap(),"overwrite":true}));
    let doc = DxfReader::from_file(&path).unwrap().read().unwrap();
    assert_eq!(doc.header.insertion_units, 6);
    // refused: the same units, a code beyond DXF, no code
    for params in [json!({"insunits": 6}), json!({"insunits": 25}), json!({"insunits": -1}), json!({})] {
        let v = ask(json!({"op":"edit","session":s,"action":"set_units","params":params}));
        assert_eq!(v["error"]["code"], "bad_args", "{params} -> {v}");
    }
    for x in [s, s01] {
        ok(json!({"op":"close","session":x}));
    }
}

// ---- a room with what belongs to it (sketch_edit.rs)

/// The rooms of `sketch` by name: the handle, the kind, the parts.
fn room(s: u64, name: &str, storey: u64) -> Value {
    let r = ok(json!({"op":"sketch","session":s}));
    r["rooms"].as_array().unwrap().iter().find(|c| c["label"]["text"] == name && c["storey"] == storey).cloned().unwrap_or_else(|| panic!("no {name}: {r}"))
}

fn edit(s: u64, action: &str, target: &Value, params: Value) -> Value {
    ok(json!({"op":"edit","session":s,"action":action,"target":target,"params":params}))
}

fn refused(s: u64, action: &str, target: &Value, params: Value, code: &str) {
    let v = ask(json!({"op":"edit","session":s,"action":action,"target":target,"params":params}));
    assert_eq!(v["error"]["code"], code, "{action}: {v}");
}

fn p01(dir: &std::path::Path) -> u64 {
    open_sikkatu(dir, "p01")
}

fn boxed(s: u64, h: &Value) -> [f64; 4] {
    let b = ok(json!({"op":"get","session":s,"handle":h}))["bbox"].clone();
    let n: Vec<f64> = b.as_array().unwrap_or_else(|| panic!("{b}")).iter().map(|x| x.as_f64().unwrap()).collect();
    if n.len() == 6 { [n[0], n[1], n[3], n[4]] } else { [n[0], n[1], n[2], n[3]] }
}

/// The kitchen of the sketch p01 of Sikkatu goes 6 m away with its name, its two doors and its window. Alone it loses them.
#[test]
fn a_room_moves_with_its_name_its_doors_and_its_windows() {
    let (_g, dir) = setup();
    let s = p01(&dir);
    let kitchen = room(s, "Кухня", 1);
    assert_eq!(kitchen["parts"], json!(["37", "4C", "4D", "57"]), "the name, two doors, a window");
    let before: Vec<[f64; 4]> = kitchen["parts"].as_array().unwrap().iter().map(|h| boxed(s, h)).collect();

    let d = edit(s, "move", &kitchen["h"], json!({"dx":6000, "dy":-500, "with_parts":true}));
    assert_eq!(d["changed"], json!(["36", "37", "4C", "4D", "57"]), "{d}");
    let now = room(s, "Кухня", 1);
    assert_eq!((&now["h"], &now["label"]["kind"], &now["parts"]), (&kitchen["h"], &json!("kitchen"), &kitchen["parts"]));
    for (h, b) in kitchen["parts"].as_array().unwrap().iter().zip(&before) {
        let a = boxed(s, h);
        assert!((a[0] - b[0] - 6000.0).abs() < 1e-6 && (a[1] - b[1] + 500.0).abs() < 1e-6, "{h}: {b:?} {a:?}");
    }
    // one step of the history
    ok(json!({"op":"undo","session":s}));
    assert_eq!(room(s, "Кухня", 1)["pts"], kitchen["pts"]);
    assert_eq!(boxed(s, &json!("4C")), before[1]);

    // as it was before: the outline alone is a room without a name
    edit(s, "move", &kitchen["h"], json!({"dx":6000}));
    let r = ok(json!({"op":"sketch","session":s}));
    let alone = r["rooms"].as_array().unwrap().iter().find(|c| c["h"] == kitchen["h"]).unwrap();
    assert!(alone["label"].is_null() && alone["parts"] == json!([]), "{alone}");
}

/// The window of a neighbour whose wall goes on in the same line is not a part of the room, nor is a door on the wall
/// across: the living room of p01 has two doors and two windows.
#[test]
fn a_room_does_not_take_what_its_neighbours_have() {
    let (_g, dir) = setup();
    let s = p01(&dir);
    assert_eq!(room(s, "Гостиная", 1)["parts"], json!(["33", "4B", "4E", "55", "56"]));
    assert_eq!(room(s, "Спальня", 2)["parts"], json!(["3F", "50", "5C", "5D"]), "nothing of the storey below");
    let r = ok(json!({"op":"sketch","session":s}));
    let all: Vec<&str> = r["rooms"].as_array().unwrap().iter().flat_map(|c| c["parts"].as_array().unwrap()).map(|h| h.as_str().unwrap()).collect();
    for o in r["openings"].as_array().unwrap() {
        let n = all.iter().filter(|h| **h == o["h"].as_str().unwrap()).count();
        assert!(if o["item"] == "window" { n == 1 } else { (1..=2).contains(&n) }, "{o}: in {n} rooms");
    }
}

/// A room is put over its neighbours on its way: every name stays with its own room, and they can be parted again.
#[test]
fn a_room_put_over_another_one_takes_only_its_own_name() {
    let (_g, dir) = setup();
    let s = open_sikkatu(&dir, "s01");
    let parts_of = |h: &Value| ok(json!({"op":"sketch","session":s}))["rooms"].as_array().unwrap().iter().find(|c| c["h"] == *h).unwrap()["parts"].clone();
    let living = room(s, "Гостиная", 1);
    let corridor = room(s, "Коридор", 1);
    edit(s, "move", &living["h"], json!({"dx":0, "dy":3000, "with_parts":true}));
    assert_eq!(parts_of(&living["h"]), living["parts"]);
    assert_eq!(parts_of(&corridor["h"]), corridor["parts"], "the name of the room over it is not its own");
    edit(s, "move", &living["h"], json!({"dx":0, "dy":-3000, "with_parts":true}));
    assert_eq!(room(s, "Гостиная", 1)["pts"], living["pts"]);
    assert_eq!(room(s, "Коридор", 1)["parts"], corridor["parts"]);
}

/// Turned, mirrored and copied with its parts a room stays a room of its kind with its doors on its sides; its name is
/// read from left to right as before.
#[test]
fn a_room_is_turned_mirrored_and_copied_whole() {
    let (_g, _dir) = setup();
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(s, json!({"item":"room","kind":"office","name":"Комната деда","pts": rect(0.0, 0.0, 5000.0, 3000.0)}));
    add(s, json!({"item":"door","at":[1000.0, 0.0],"width":900.0}));
    add(s, json!({"item":"window","at":[5000.0, 1000.0],"width":1200.0}));
    let r = room(s, "Комната деда", 1);
    let whole = |r: &Value| {
        assert_eq!(r["label"]["kind"], "office", "{r}");
        assert_eq!(r["parts"].as_array().unwrap().len(), 3, "{r}");
        assert!((r["area_m2"].as_f64().unwrap() - 15.0).abs() < 1e-6, "{r}");
        let text = ok(json!({"op":"get","session":s,"handle":r["label"]["h"]}));
        assert!(text["geom"]["rotation"].as_f64().unwrap_or(0.0).abs() < 1e-9, "the name is not turned: {text}");
        let issues = ok(json!({"op":"sketch","session":s}))["issues"].clone();
        assert!(!issues.to_string().contains("off-wall") && !issues.to_string().contains("label"), "{issues}");
    };
    whole(&r);
    edit(s, "rotate", &r["h"], json!({"deg":90, "with_parts":true}));
    let turned = room(s, "Комната деда", 1);
    whole(&turned);
    assert_eq!(boxed(s, &r["h"]).map(f64::round), [1000.0, -1000.0, 4000.0, 4000.0], "about the middle of the room");
    // off its middle the name must go round with the room
    edit(s, "move", &r["label"]["h"], json!({"dy":2000}));
    edit(s, "rotate", &r["h"], json!({"deg":90, "with_parts":true}));
    whole(&room(s, "Комната деда", 1));
    edit(s, "mirror", &r["h"], json!({"p1":[0, 0], "p2":[0, 10], "with_parts":true}));
    whole(&room(s, "Комната деда", 1));
    assert_eq!(boxed(s, &r["h"]).map(f64::round), [-5000.0, 0.0, 0.0, 3000.0]);

    // a mirrored copy and two plain ones: new rooms, each whole
    let d = edit(s, "mirror", &r["h"], json!({"p1":[3000, 0], "p2":[3000, 10], "keep":true, "with_parts":true}));
    assert_eq!(d["created"].as_array().unwrap().len(), 4, "{d}");
    let d = edit(s, "clone", &r["h"], json!({"dx":0, "dy":4000, "count":2, "with_parts":true}));
    assert_eq!(d["created"].as_array().unwrap().len(), 8, "{d}");
    let all = ok(json!({"op":"sketch","session":s}));
    assert_eq!(all["rooms"].as_array().unwrap().len(), 4);
    all["rooms"].as_array().unwrap().iter().for_each(whole);

    // the copy of a label by itself says the kind too, and no copy has the GlobalId of the original
    edit(s, "set_xdata_guid", &r["label"]["h"], json!({"guid":"0ABCDEFGHIJKLMNOPQRSTU"}));
    let d = edit(s, "clone", &r["label"]["h"], json!({"dx":100}));
    let copy = ok(json!({"op":"get","session":s,"handle":d["new_h"]}));
    assert!(copy["g"].is_null(), "{copy}");
}

/// A room that goes takes its name and its windows with it. The door to a room that stays, stays.
#[test]
fn a_room_is_deleted_with_what_is_only_its_own() {
    let (_g, dir) = setup();
    let s = p01(&dir);
    let d = edit(s, "delete", &json!("36"), json!({"with_parts":true}));
    assert_eq!(d["deleted"], json!(["36", "37", "57"]), "{d}");
    let r = ok(json!({"op":"sketch","session":s}));
    assert_eq!(r["issues"], json!([]), "nothing is left in the air: {r}");
}

#[test]
fn with_parts_is_for_a_room_and_for_an_edit_that_moves_it() {
    let (_g, dir) = setup();
    let s = p01(&dir);
    refused(s, "move", &json!("37"), json!({"dx":1, "with_parts":true}), "bad_args");
    refused(s, "scale", &json!("36"), json!({"factor":2, "with_parts":true}), "bad_args");
    refused(s, "move", &json!("36"), json!({"with_parts":true}), "bad_args");
}

/// The kind that a label carries for Sikkatu goes by its words: "Кабинет" is not a living room any more. A name that says
/// no kind leaves the kind.
#[test]
fn a_new_name_brings_its_kind() {
    let (_g, dir) = setup();
    let s = p01(&dir);
    edit(s, "set_text", &json!("33"), json!({"text":"Кабинет"}));
    assert_eq!(room(s, "Кабинет", 1)["label"]["kind"], "office");
    edit(s, "set_text", &json!("33"), json!({"text":"Комната Маши"}));
    assert_eq!(room(s, "Комната Маши", 1)["label"]["kind"], "office");

    // the tool of the app: the kind is told
    edit(s, "sketch_name", &json!("32"), json!({"name":"Комната Маши", "kind":"bedroom"}));
    assert_eq!(room(s, "Комната Маши", 1)["label"], json!({"h":"33", "text":"Комната Маши", "kind":"bedroom"}));
    edit(s, "sketch_name", &json!("32"), json!({"name":"Зимний сад"}));
    assert_eq!(room(s, "Зимний сад", 1)["label"]["kind"], "other");
    refused(s, "sketch_name", &json!("32"), json!({"name":"  "}), "bad_args");
    refused(s, "sketch_name", &json!("32"), json!({"name":"A", "kind":"garage"}), "bad_args");
    refused(s, "sketch_name", &json!("4C"), json!({"name":"A"}), "bad_args");

    // a room without a name gets one in its middle
    edit(s, "delete", &json!("33"), json!({}));
    let d = edit(s, "sketch_name", &json!("32"), json!({"name":"Гостиная"}));
    let r = room(s, "Гостиная", 1);
    assert_eq!((&r["h"], &r["label"]["kind"], &r["label"]["h"]), (&json!("32"), &json!("living"), &d["label"]));
}

/// The first storey of p01 on a third one: six rooms of the same kinds, their windows and the doors between them. The
/// front door would open into the air, the stair goes up from its own storey.
#[test]
fn a_storey_is_copied_without_its_front_door() {
    let (_g, dir) = setup();
    let s = p01(&dir);
    let copy = |p: Value| ask(json!({"op":"edit","session":s,"action":"sketch_copy_storey","params":p}));
    let d = copy(json!({"from":1, "to":3}))["data"].clone();
    assert_eq!((&d["rooms"], &d["labels"], &d["doors"], &d["doors_left"], &d["windows"]), (&json!(6), &json!(6), &json!(5), &json!(1), &json!(7)), "{d}");
    let of = |n: u64| -> Vec<(Value, Value, usize)> {
        ok(json!({"op":"sketch","session":s}))["rooms"].as_array().unwrap().iter().filter(|r| r["storey"] == n)
            .map(|r| (r["label"]["text"].clone(), r["label"]["kind"].clone(), r["pts"].as_array().unwrap().len())).collect()
    };
    assert_eq!(of(3), of(1));
    assert!(ok(json!({"op":"sketch","session":s}))["stairs"].as_array().unwrap().iter().all(|x| x["storey"] == 1));

    // what is there is written over only when asked
    let v = copy(json!({"from":1, "to":2}));
    assert_eq!(v["error"]["code"], "already_exists", "{v}");
    let d = copy(json!({"from":1, "to":2, "replace":true, "openings":false}))["data"].clone();
    assert!(d["doors"].is_null() && d["windows"].is_null(), "{d}");
    assert_eq!(of(2), of(1));
    ok(json!({"op":"undo","session":s}));
    assert_eq!(of(2).len(), 6);
    assert_eq!(of(2)[0].0, "Спальня");

    for (p, code) in [(json!({"from":1, "to":1}), "bad_args"), (json!({"from":1}), "bad_args"), (json!({"from":1, "to":10}), "bad_args"), (json!({"from":7, "to":1}), "not_found")] {
        assert_eq!(copy(p.clone())["error"]["code"], code, "{p}");
    }
}
