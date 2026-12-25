// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Sleeves: the opening of a sleeved system is the outside of the smallest sleeve pipe with room for the pipe, the
// sleeve is an element in the opening, it is made again and goes with the opening, and the table names it.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-sleeve-test-{}", std::process::id()));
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
    v["data"].clone()
}

fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    let d = ok(r);
    assert_eq!(d["validate"]["new_errors"], 0, "{action}: new validation errors: {d}");
    d
}

fn model() -> u64 {
    ok(json!({"op":"new_ifc","name":"Sleeves","storeys":[{"name":"Level 1","elevation":0.0}]}))["session"].as_u64().unwrap()
}

fn sleeves(s: u64) -> Vec<String> {
    let f = ok(json!({"op":"find","session":s,"selector":"IfcBuildingElementProxy"}));
    f["items"].as_array().into_iter().flatten().filter_map(|x| x["guid"].as_str().map(str::to_string)).collect()
}

fn prop(s: u64, g: &str, set: &str, name: &str) -> Value {
    let d = ok(json!({"op":"get","session":s,"guid":g}));
    d["property_sets"].as_array().into_iter().flatten().filter(|p| p["name"] == set)
        .flat_map(|p| p["properties"].as_array().cloned().unwrap_or_default())
        .find(|p| p["name"] == name).map(|p| p["value"].clone()).unwrap_or(Value::Null)
}

/// A number, bare or as `get` gives a measure (`{measure, value}`), near `b`.
fn near(v: &Value, b: f64) -> bool {
    v.as_f64().or_else(|| v["value"].as_f64()).is_some_and(|a| (a - b).abs() < 1e-6)
}

#[test]
fn a_pipe_through_a_wall_gets_a_sleeve_and_the_opening_is_its_outside() {
    let _g = setup();
    let s = model();
    let w = edit(s, "add_wall", None, json!({"start":[0,0],"end":[5,0],"thickness":0.2,"height":3.0}))["guid"].as_str().unwrap().to_string();
    // a hot water pipe of 50 mm: 55 mm inside at least; the PVC-U pipe 60 x 2.9 has 54.2, so 76 x 3.5
    edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[2.0,-1.0,1.0],[2.0,1.0,1.0]],"profile":{"circle":0.05}}));
    let made = edit(s, "add_penetrations", None, json!({}));
    assert_eq!(made["openings"], 1, "{made}");
    assert_eq!(made["sleeves"], 1, "{made}");
    let list = sleeves(s);
    assert_eq!(list.len(), 1, "{list:?}");
    let sl = &list[0];
    let got = ok(json!({"op":"get","session":s,"guid":sl}));
    assert_eq!(got["class"], "IfcBuildingElementProxy", "{got}");
    assert!(got.to_string().contains("SLEEVE"), "{got}");
    assert!(near(&prop(s, sl, "SKT_Sleeve", "OuterDiameter"), 0.076));
    assert!(near(&prop(s, sl, "SKT_Sleeve", "WallThickness"), 0.0035));
    assert!(near(&prop(s, sl, "SKT_Sleeve", "Length"), 0.2));
    let mat = prop(s, sl, "SKT_Sleeve", "Material");
    assert!(mat == "PVC-U" || mat["value"] == "PVC-U", "{mat}");
    let t = ok(json!({"op":"penetration_table","session":s}));
    let row = &t["rows"][0];
    assert_eq!(row["wall"], json!(w));
    assert_eq!(row["d_mm"], 76, "{row}");
    assert_eq!(row["sleeve"], true);
    assert_eq!(row["sleeve_od_mm"], 76, "{row}");
    assert_eq!(row["sleeve_wall_mm"], 3.5, "{row}");
    assert_eq!(row["sleeve_length_mm"], 200, "{row}");
    assert_eq!(row["sleeve_material"], "PVC-U");
    assert_eq!(row["sleeve_id"], json!(sl));
    let csv = ok(json!({"op":"penetration_table","session":s,"format":"csv"}));
    let text = csv["text"].as_str().unwrap();
    assert!(text.lines().next().unwrap().ends_with(",sleeve,source,sleeve_od_mm,sleeve_wall_mm,sleeve_length_mm,sleeve_material"), "{text}");
    assert!(text.lines().nth(1).unwrap().ends_with(",76,3.5,200,PVC-U"), "{text}");

    // the run moves: the opening and its sleeve are made again; one sleeve stays
    let seg = row["segments"][0]["guid"].as_str().unwrap().to_string();
    edit(s, "move", Some(&seg), json!({"dx":1.0}));
    let again = sleeves(s);
    assert_eq!(again.len(), 1, "{again:?}");
    assert_ne!(&again[0], sl);

    // the sleeve taken out: the opening stays, without a sleeve
    edit(s, "delete", Some(&again[0]), json!({}));
    assert!(sleeves(s).is_empty());
    let t = ok(json!({"op":"penetration_table","session":s}));
    assert_eq!(t["total"], 1, "{t}");
    assert_eq!(t["rows"][0]["sleeve"], false, "{t}");
    assert!(t["rows"][0]["sleeve_od_mm"].is_null(), "{t}");
}

#[test]
fn a_sleeve_goes_with_its_wall_and_stands_over_a_slab() {
    let _g = setup();
    let s = model();
    let w = edit(s, "add_wall", None, json!({"start":[0,0],"end":[5,0],"thickness":0.2,"height":3.0}))["guid"].as_str().unwrap().to_string();
    edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[2.0,-1.0,1.0],[2.0,1.0,1.0]],"profile":{"circle":0.05}}));
    edit(s, "add_penetrations", None, json!({}));
    assert_eq!(sleeves(s).len(), 1);
    let d = edit(s, "delete", Some(&w), json!({}));
    assert!(sleeves(s).is_empty(), "{d}");
    assert!(d["orphaned_fillings"].is_null(), "a sleeve is not left hanging: {d}");

    // a riser through a slab: the sleeve is the slab and 30 mm over its top
    let s = model();
    edit(s, "add_slab", None, json!({"points":[[0,0],[4,0],[4,4],[0,4]],"thickness":0.2}));
    edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[2.0,2.0,-1.0],[2.0,2.0,1.0]],"profile":{"circle":0.05}}));
    let made = edit(s, "add_penetrations", None, json!({}));
    assert_eq!(made["sleeves"], 1, "{made}");
    let sl = &sleeves(s)[0];
    assert!(near(&prop(s, sl, "SKT_Sleeve", "Length"), 0.23), "{}", prop(s, sl, "SKT_Sleeve", "Length"));
    let t = ok(json!({"op":"penetration_table","session":s}));
    assert_eq!(t["rows"][0]["kind"], "riser", "{t}");
    assert_eq!(t["rows"][0]["sleeve_length_mm"], 230, "{t}");

    // with a screed of 60 mm and tiles of 10 mm on it the finished floor is 70 mm higher
    let s = model();
    edit(s, "add_slab", None, json!({"points":[[0,0],[4,0],[4,4],[0,4]],"thickness":0.2}));
    edit(s, "add_element", None, json!({"class":"IfcSlab","name":"Screed","at":[0,0,0.2],"shape":{"extrude":{"profile":{"points":[[0,0],[4,0],[4,4],[0,4]]},"height":0.06}}}));
    edit(s, "add_element", None, json!({"class":"IfcCovering","name":"Tiles","predefined_type":"FLOORING","at":[0,0,0.26],"shape":{"extrude":{"profile":{"points":[[0,0],[4,0],[4,4],[0,4]]},"height":0.01}}}));
    // a ceiling hangs under the next slab and is no floor
    edit(s, "add_element", None, json!({"class":"IfcCovering","name":"Ceiling","predefined_type":"CEILING","at":[0,0,2.5],"shape":{"extrude":{"profile":{"points":[[0,0],[4,0],[4,4],[0,4]]},"height":0.01}}}));
    edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[2.0,2.0,-1.0],[2.0,2.0,1.0]],"profile":{"circle":0.05}}));
    edit(s, "add_penetrations", None, json!({}));
    let t = ok(json!({"op":"penetration_table","session":s}));
    let riser: Vec<&Value> = t["rows"].as_array().unwrap().iter().filter(|r| r["host_thickness_mm"] == json!(200) || r["depth_mm"] == json!(200)).collect();
    assert_eq!(riser.len(), 1, "{t}");
    assert_eq!(riser[0]["sleeve_length_mm"], 300, "{t}");
}

#[test]
fn a_pipe_larger_than_every_sleeve_gets_a_plain_opening() {
    let _g = setup();
    let s = model();
    edit(s, "add_wall", None, json!({"start":[0,0],"end":[5,0],"thickness":0.2,"height":3.0}));
    edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[2.0,-1.0,1.0],[2.0,1.0,1.0]],"profile":{"circle":0.4}}));
    let made = edit(s, "add_penetrations", None, json!({}));
    assert_eq!(made["sleeves"], 0, "{made}");
    let miss = &made["sleeve_not_available"][0];
    assert!(near(&miss["inner_needed"], 0.405), "{made}");
    let t = ok(json!({"op":"penetration_table","session":s}));
    assert_eq!(t["rows"][0]["d_mm"], 440, "the pipe and the gap of the palette on each side: {t}");
    assert_eq!(t["rows"][0]["sleeve"], false, "{t}");
}

#[test]
fn the_palette_lists_the_sleeve_pipes() {
    let _g = setup();
    let p = ok(json!({"op":"palette"}));
    let sl = &p["sleeves"];
    assert_eq!(sl["default"], "pvc_tis17_8.5", "{sl}");
    let sets = sl["sets"].as_array().unwrap();
    let def = sets.iter().find(|x| x["id"] == "pvc_tis17_8.5").unwrap();
    assert!(def["pipes"].as_array().unwrap().iter().any(|x| x == &json!([114, 5.2])), "{def}");
}

#[test]
fn the_factory_gets_a_sheet_of_each_wall_with_its_openings_and_sleeves() {
    let _g = setup();
    let s = model();
    let w = edit(s, "add_wall", None, json!({"start":[0,0],"end":[6,0],"thickness":0.2,"height":3.0,"name":"W-1"}))["guid"].as_str().unwrap().to_string();
    edit(s, "add_wall", None, json!({"start":[0,3],"end":[6,3],"thickness":0.2,"height":3.0,"name":"W-2"}));
    edit(s, "add_door", Some(&w), json!({"at":1.0,"width":0.9,"height":2.1}));
    edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[2.6,-1.0,0.6],[2.6,1.0,0.6]],"profile":{"circle":0.05}}));
    edit(s, "add_run", None, json!({"preset":"run_hot_water","path":[[3.6,-1.0,0.6],[3.6,1.0,0.6]],"profile":{"circle":0.05}}));
    edit(s, "add_penetrations", None, json!({}));
    let e = ok(json!({"op":"wall_elevations","session":s}));
    assert_eq!(e["total"], 1, "the wall without openings is left out: {e}");
    let one = &e["walls"][0];
    assert_eq!(one["guid"], json!(w));
    assert_eq!(one["length"], 6000.0, "{one}");
    let door = &one["openings"][0];
    assert_eq!(door["kind"], "door", "{door}");
    assert!((door["x0"].as_f64().unwrap() - 550.0).abs() < 1.0 && (door["z1"].as_f64().unwrap() - 2100.0).abs() < 1.0, "{door}");
    assert_eq!(one["runs"].as_array().unwrap().len(), 2, "{one}");
    assert_eq!(ok(json!({"op":"wall_elevations","session":s,"all":true}))["total"], 2);

    let sh = ok(json!({"op":"wall_sheets","session":s,"lang":"th"}));
    assert_eq!(sh["format"], "dxf");
    assert_eq!(sh["sheets"], 1);
    // two sleeves of one size: one mark, two of it
    let marks = sh["marks"].as_array().unwrap();
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!(marks[0]["mark"], "S1");
    assert_eq!(marks[0]["count"], 2);
    assert_eq!(marks[0]["size"], "Ø76×3.5, L=200");
    let text = sh["text"].as_str().unwrap();
    assert!(text.starts_with("  0\r\nSECTION") || text.starts_with("  0\nSECTION") || text.starts_with("0\nSECTION"), "{}", &text[..40]);
    for want in ["รูปด้านผนัง", "ปลอกท่อ", "tahoma.ttf", "MEP-SLEEVE", "*D1"] {
        assert!(text.contains(want), "the drawing has {want}");
    }
    let ru = ok(json!({"op":"wall_sheets","session":s,"lang":"ru"}));
    assert_eq!(ru["marks"][0]["mark"], "Г1");
    assert!(ru["text"].as_str().unwrap().contains("Развёртка стены"));
    // С31: the sheet in the Spanish of Mexico
    let es = ok(json!({"op":"wall_sheets","session":s,"lang":"es"}));
    assert_eq!(es["marks"][0]["mark"], "C1");
    for want in ["Alzado del muro", "Camisa", "Cotas en milímetros."] {
        assert!(es["text"].as_str().unwrap().contains(want), "the Spanish sheet has {want}");
    }
    // nothing to draw: refused with the way out
    let s2 = model();
    edit(s2, "add_wall", None, json!({"start":[0,0],"end":[6,0],"thickness":0.2,"height":3.0}));
    let (st, v) = ask(&json!({"op":"wall_sheets","session":s2}));
    assert_ne!(st, 200);
    assert_eq!(v["error"]["reason"], "nothing_to_draw", "{v}");
    assert_eq!(ok(json!({"op":"wall_sheets","session":s2,"all":true}))["sheets"], 1);
}
