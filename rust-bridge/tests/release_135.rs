// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Release 1.3.5: the fixes found after 1.3.4 and in the comparison with Sikkatu. А1 handles of new table records,
//! А2 a NUL in the text of an error, А3 walls stopped at columns, А4 a copy is not a save, Б1–Б3 the rules of the
//! sketch as Sikkatu reads it, Б5 a floor carried by a footing. The files of Sikkatu are in `tests/fixtures`
//! (see its README).
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-135-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    for f in ["sikkatu-p01.dxf", "sikkatu-p02.dxf", "sikkatu-house-b.ifc"] {
        std::fs::copy(fixture(f), d.join(f)).unwrap();
    }
    call(r#"{"op":"close_all"}"#, false);
    guard
}

fn dir() -> PathBuf {
    DIR.get().unwrap().clone()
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

fn add(s: u64, item: Value) -> Value {
    ok(json!({"op":"edit","session":s,"action":"sketch_add","params":item}))
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Value {
    json!([[x0, y0], [x1, y0], [x1, y1], [x0, y1]])
}

fn codes(s: u64) -> Vec<String> {
    let r = ok(json!({"op":"sketch","session":s}));
    r["issues"].as_array().unwrap().iter().map(|i| i["code"].as_str().unwrap().to_string()).collect()
}

/// The handles of a DXF text: no 0, no two the same (codes 5 and 105 of every object).
fn check_handles(dxf: &str, what: &str) {
    let lines: Vec<&str> = dxf.lines().map(|l| l.trim()).collect();
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut kind = String::new();
    for pair in lines.chunks(2) {
        let [code, value] = pair else { continue };
        if *code == "0" {
            kind = value.to_string();
        } else if *code == "5" || *code == "105" {
            assert_ne!(*value, "0", "{what}: a {kind} with handle 0");
            if let Some(other) = seen.insert(value.to_string(), kind.clone()) {
                panic!("{what}: handle {value} twice ({other} and {kind})");
            }
        }
    }
    assert!(!seen.is_empty(), "{what}: no handles at all");
}

#[test]
fn a1_new_records_of_the_tables_have_handles_of_their_own() {
    let _g = setup();
    // a sketch of two storeys
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(s, json!({"item":"plot","pts":rect(-5000.0, -5000.0, 25000.0, 20000.0)}));
    add(s, json!({"item":"room","kind":"living","pts":rect(0.0, 0.0, 6000.0, 5000.0)}));
    add(s, json!({"item":"room","kind":"kitchen","pts":rect(6000.0, 0.0, 10000.0, 5000.0)}));
    add(s, json!({"item":"door","at":[3000, 0],"width":900}));
    add(s, json!({"item":"window","at":[0, 2500],"width":1200}));
    add(s, json!({"item":"stair","pts":rect(8000.0, 3000.0, 9800.0, 4800.0)}));
    add(s, json!({"item":"room","storey":2,"kind":"bedroom","pts":rect(0.0, 0.0, 6000.0, 5000.0)}));
    add(s, json!({"item":"window","storey":2,"at":[3000, 5000],"width":1200}));
    // a standard linetype on an entity and on a new layer, an identity for other programs
    let line = ok(json!({"op":"add","session":s,"type":"LINE","params":{"start":[0,0],"end":[1000,0]}}))["h"].as_str().unwrap().to_string();
    ok(json!({"op":"edit","session":s,"action":"set_linetype","target":line,"params":{"name":"DASHED"}}));
    ok(json!({"op":"edit","session":s,"action":"add_layer","params":{"name":"AXES","linetype":"CENTER"}}));
    ok(json!({"op":"edit","session":s,"action":"set_xdata_guid","target":line,"params":{"guid":"2q_moT1$M7ghcDT9nsSr1N"}}));
    ok(json!({"op":"save_as_dxf","session":s,"file":"handles.dxf"}));
    let text = String::from_utf8_lossy(&std::fs::read(dir().join("handles.dxf")).unwrap()).into_owned();
    check_handles(&text, "the sketch");
    // a wall sheet (written past save_drawing)
    let m = ok(json!({"op":"new_ifc","name":"Sheet","storeys":[{"name":"Level 1","elevation":0.0}]}))["session"].as_u64().unwrap();
    let w = ok(json!({"op":"edit","session":m,"action":"add_wall","params":{"start":[0,0],"end":[5,0],"thickness":0.2,"height":3.0}}))["guid"].clone();
    ok(json!({"op":"edit","session":m,"action":"add_opening","target":w,"params":{"at":2.0,"width":1.0,"height":1.2,"sill":0.9}}));
    let sh = ok(json!({"op":"wall_sheets","session":m}));
    check_handles(sh["text"].as_str().unwrap(), "the wall sheet");
}

#[test]
fn a2_a_nul_in_the_text_of_an_error_is_an_error_not_an_abort() {
    let path = CString::new(fixture("nul-in-group-code.dxf").to_str().unwrap()).unwrap();
    let out = cadbridge::cb_open(path.as_ptr());
    assert!(!out.is_null());
    let text = unsafe { CStr::from_ptr(out) }.to_string_lossy().into_owned();
    assert!(text.starts_with("ERR:"), "{text}");
    assert!(!text.contains('\0'));
    cadbridge::cb_free_string(out);
}

fn model_with_walls(walls: &[([f64; 2], [f64; 2])], columns: &[[f64; 2]]) -> u64 {
    let s = ok(json!({"op":"new_ifc","name":"Columns","storeys":[{"name":"Level 1","elevation":0.0}]}))["session"].as_u64().unwrap();
    for (a, b) in walls {
        ok(json!({"op":"edit","session":s,"action":"add_wall","params":{"start":a,"end":b,"thickness":0.2,"height":3.0}}));
    }
    for c in columns {
        ok(json!({"op":"edit","session":s,"action":"add_column","params":{"at":c,"width":0.3,"depth":0.3,"height":3.0}}));
    }
    s
}

fn count(s: u64, code: &str) -> u64 {
    let c = ok(json!({"op":"model_check","session":s,"codes":[code]}));
    c["counts"][code].as_u64().unwrap_or(0)
}

#[test]
fn a3_walls_stopped_at_the_faces_of_a_column_are_joined_and_a_real_gap_is_found() {
    let _g = setup();
    // a room 6 × 3 m: its corner at (0, 0) is a column 300 × 300 with the walls stopped at its faces; inside, a
    // partition on x = 3 broken by a column at (3, 1.5) and a wall from that column to the east wall (a tee)
    let walls = [
        ([0.15, 0.0], [6.0, 0.0]),
        ([6.0, 0.0], [6.0, 3.0]),
        ([6.0, 3.0], [0.0, 3.0]),
        ([0.0, 3.0], [0.0, 0.15]),
        ([3.0, 0.0], [3.0, 1.35]),
        ([3.0, 1.65], [3.0, 3.0]),
        ([3.15, 1.5], [6.0, 1.5]),
    ];
    let s = model_with_walls(&walls, &[[0.0, 0.0], [3.0, 1.5]]);
    let c = ok(json!({"op":"model_check","session":s,"codes":["space_not_closed"]}));
    assert_eq!(c["counts"]["space_not_closed"].as_u64().unwrap_or(0), 0, "{c}");
    // without the columns the ends inside the room are gaps
    let s = model_with_walls(&walls, &[]);
    assert!(count(s, "space_not_closed") >= 1);
    // a wall stopped 0.5 m short of another, no column: one warning
    let s = model_with_walls(&[([0.0, -3.0], [0.0, 3.0]), ([0.6, 0.0], [5.0, 0.0])], &[]);
    assert_eq!(count(s, "space_not_closed"), 1);
    // the house of Sikkatu: walls stopped at the faces of its columns
    let h = ok(json!({"op":"open","file":"sikkatu-house-b.ifc"}))["session"].as_u64().unwrap();
    assert_eq!(count(h, "space_not_closed"), 0);
}

#[test]
fn a4_a_copy_elsewhere_leaves_the_session_unsaved() {
    let _g = setup();
    let s = ok(json!({"op":"open","file":"sikkatu-p01.dxf"}))["session"].as_u64().unwrap();
    ok(json!({"op":"add","session":s,"type":"LINE","params":{"start":[0,0],"end":[1000,0]}}));
    assert_eq!(ok(json!({"op":"status","session":s}))["unsaved"], true);
    let copy = ok(json!({"op":"save_as_dxf","session":s,"file":"copy.dxf"}));
    assert_eq!(copy["copy"], true, "{copy}");
    assert_eq!(copy["unsaved"], true, "{copy}");
    assert_eq!(ok(json!({"op":"status","session":s}))["unsaved"], true);
    let over = ok(json!({"op":"save_as_dxf","session":s,"overwrite":true}));
    assert_eq!(over["unsaved"], false, "{over}");
    assert!(over.get("copy").is_none_or(|c| c != true));
    assert_eq!(ok(json!({"op":"status","session":s}))["unsaved"], false);
    // a new drawing has no source file: its first save is a save
    let n = ok(json!({"op":"new_dxf"}))["session"].as_u64().unwrap();
    ok(json!({"op":"add","session":n,"type":"LINE","params":{"start":[0,0],"end":[1,0]}}));
    let first = ok(json!({"op":"save_as_dxf","session":n,"file":"new.dxf"}));
    assert_eq!(first["unsaved"], false, "{first}");
}

#[test]
fn b1_openings_are_judged_as_sikkatu_puts_them() {
    let _g = setup();
    for f in ["sikkatu-p01.dxf", "sikkatu-p02.dxf"] {
        let s = ok(json!({"op":"open","file":f}))["session"].as_u64().unwrap();
        let c = codes(s);
        assert!(!c.iter().any(|x| x == "sketch-opening-off-wall"), "{f}: {c:?}");
    }
    // a door 400 mm off the wall: Sikkatu does not put it, one warning
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(s, json!({"item":"plot","pts":rect(-5000.0, -5000.0, 15000.0, 15000.0)}));
    add(s, json!({"item":"room","kind":"hall","pts":rect(0.0, 0.0, 4000.0, 3000.0)}));
    ok(json!({"op":"add","session":s,"type":"LINE","layer":"SKT_DOOR","params":{"start":[1500,-400],"end":[2400,-400]}}));
    ok(json!({"op":"add","session":s,"type":"LINE","layer":"SKT_DOOR","params":{"start":[1500,-150],"end":[2400,-150]}}));
    let c = codes(s);
    assert_eq!(c.iter().filter(|x| *x == "sketch-opening-off-wall").count(), 1, "{c:?}");
}

#[test]
fn b2_b3_other_is_a_choice_and_a_stair_room_is_a_stair() {
    let _g = setup();
    let s = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(s, json!({"item":"plot","pts":rect(-5000.0, -5000.0, 25000.0, 20000.0)}));
    add(s, json!({"item":"room","kind":"other","name":"Taller","pts":rect(0.0, 0.0, 4000.0, 3000.0)}));
    add(s, json!({"item":"room","kind":"dining","pts":rect(4000.0, 0.0, 8000.0, 3000.0)}));
    add(s, json!({"item":"room","kind":"stair","pts":rect(8000.0, 0.0, 10000.0, 3000.0)}));
    add(s, json!({"item":"room","storey":2,"kind":"bedroom","pts":rect(0.0, 0.0, 4000.0, 3000.0)}));
    let c = codes(s);
    assert!(!c.iter().any(|x| x == "sketch-label-unknown"), "the person chose \"other\": {c:?}");
    assert!(!c.iter().any(|x| x == "sketch-stair-missing"), "a room of the kind stair is the stair: {c:?}");
    let r = ok(json!({"op":"sketch","session":s}));
    let kinds: Vec<&str> = r["rooms"].as_array().unwrap().iter().filter_map(|x| x["label"]["kind"].as_str()).collect();
    assert!(kinds.contains(&"dining") && kinds.contains(&"stair"), "{kinds:?}");
    // words of the labels
    for (word, kind) in [("Столовая", "dining"), ("Comedor", "dining"), ("餐厅", "dining"), ("Лестница", "stair"), ("Escalera", "stair"), ("楼梯", "stair")] {
        assert_eq!(cadbridge::sketch::kind_of_name(word), Some(kind), "{word}");
    }
    // without the stair room the second storey has no way up
    let t = ok(json!({"op":"new_dxf","template":"house_sketch"}))["session"].as_u64().unwrap();
    add(t, json!({"item":"room","kind":"hall","pts":rect(0.0, 0.0, 4000.0, 3000.0)}));
    add(t, json!({"item":"room","storey":2,"kind":"bedroom","pts":rect(0.0, 0.0, 4000.0, 3000.0)}));
    assert!(codes(t).iter().any(|x| x == "sketch-stair-missing"));
}

fn spaces_model(outline: &[[f64; 2]]) -> u64 {
    let s = ok(json!({"op":"new_ifc","name":"Floors","storeys":[{"name":"Level 1","elevation":0.0}]}))["session"].as_u64().unwrap();
    let n = outline.len();
    for i in 0..n {
        ok(json!({"op":"edit","session":s,"action":"add_wall","params":{"start":outline[i],"end":outline[(i + 1) % n],"thickness":0.2,"height":3.0}}));
    }
    ok(json!({"op":"edit","session":s,"action":"add_spaces","params":{"storey":"Level 1"}}));
    // a roof slab: the model has slabs, so rooms are judged
    ok(json!({"op":"edit","session":s,"action":"add_slab","params":{"points":[[50,50],[60,50],[60,60],[50,60]],"thickness":0.2,"z":3.0}}));
    s
}

#[test]
fn b5_a_footing_carries_a_floor_and_an_l_shaped_room_is_judged_inside() {
    let _g = setup();
    let square = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
    // no slab under it: a finding
    let s = spaces_model(&square);
    assert_eq!(count(s, "space_no_slab"), 1);
    // a raft written as IfcFooting under the whole room
    let s = spaces_model(&square);
    ok(json!({"op":"edit","session":s,"action":"add_element","params":{"class":"IfcFooting","predefined_type":"PAD_FOOTING","elevation":-0.4,"at":[3.0,2.0],"shape":{"box":{"size":[6.4,4.4,0.4]}}}}));
    assert_eq!(count(s, "space_no_slab"), 0);
    // an L-shaped room over a slab of its shape
    let l = [[0.0, 0.0], [8.0, 0.0], [8.0, 3.0], [3.0, 3.0], [3.0, 8.0], [0.0, 8.0]];
    let s = spaces_model(&l);
    ok(json!({"op":"edit","session":s,"action":"add_slab","params":{"points":l,"thickness":0.2,"z":-0.2}}));
    assert_eq!(count(s, "space_no_slab"), 0);
    // the house of Sikkatu stands on a raft (IfcFooting)
    let h = ok(json!({"op":"open","file":"sikkatu-house-b.ifc"}))["session"].as_u64().unwrap();
    assert_eq!(count(h, "space_no_slab"), 0);
}
