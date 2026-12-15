// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Phase 6A (supreme spec 9A): what a person does to a drawing on the screen, through the global API exactly as the
// transports and the app call it: `new_dxf`, `add`, `edit` (`set_geom`, `clone`, `mirror`, `explode`, layers),
// `pick_at`, `get`, `status`, `share`, `undo` / `redo`, and the save-and-read-back round trip (spec 9А.6).
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use std::ffi::{CStr, CString};

use cadbridge::api_global::{call, cb_api_call};
use cadbridge::{cb_call, cb_free_string};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-draw-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        for (name, rel) in [
            ("blocks.dxf", "dxf_features/block-instanced.dxf"),
            ("dimblock.dxf", "dxf_features/dimension_in_block.dxf"),
            ("sparingen.dwg", "mep_dwg/SONSBEEK-V1 Sparingen.dwg"),
            ("ex2000.dxf", "roundtrip/example_2000.dxf"),
            ("fzk.ifc", "ref_ifc/AC20-FZK-Haus.ifc"),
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

fn new_doc() -> u64 {
    ok(json!({"op":"new_dxf","units":"mm"}))["session"].as_u64().unwrap()
}

/// `add` of one entity; returns its handle.
fn add(s: u64, ty: &str, layer: &str, geom: Value) -> String {
    let d = ok(json!({"op":"add","session":s,"type":ty,"layer":layer,"params":geom}));
    d["h"]
        .as_str()
        .unwrap_or_else(|| panic!("no handle in {d}"))
        .to_string()
}

fn edit(s: u64, target: &str, action: &str, params: Value) -> Value {
    ok(json!({"op":"edit","session":s,"target":target,"action":action,"params":params}))
}

fn get(s: u64, h: &str) -> Value {
    ok(json!({"op":"get","session":s,"handle":h}))
}

fn scene(s: u64) -> Value {
    ok(json!({"op":"scene","session":s}))
}

fn prim_count(s: u64) -> usize {
    scene(s)["prims"].as_array().unwrap().len()
}

fn handles(s: u64) -> BTreeSet<String> {
    scene(s)["prims"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["h"].as_str().unwrap().to_string())
        .collect()
}

fn class_count(s: u64, class: &str) -> u64 {
    ok(json!({"op":"info","session":s}))["classes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["class"] == class)
        .map(|c| c["count"].as_u64().unwrap())
        .unwrap_or(0)
}

fn save_dxf(s: u64, name: &str) -> PathBuf {
    let d = ok(json!({"op":"save_as_dxf","session":s,"file":name}));
    assert!(d["saved"].is_string(), "{d}");
    DIR.get().unwrap().join(name)
}

/// Two JSON number lists that agree to 1e-6 (a DXF text file keeps fewer digits than a DWG).
fn same_numbers(a: &Value, b: &Value) -> bool {
    match (a.as_array(), b.as_array()) {
        (Some(x), Some(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|(p, q)| (p.as_f64().unwrap() - q.as_f64().unwrap()).abs() < 1e-6)
        }
        (None, None) => true,
        _ => false,
    }
}

fn near(a: &Value, b: &[f64]) -> bool {
    let a = a.as_array().unwrap();
    b.iter()
        .enumerate()
        .all(|(i, x)| (a[i].as_f64().unwrap() - x).abs() < 1e-6)
}

// ------------------------------------------------------------------------------------------- new + add

#[test]
fn new_drawing_takes_every_type_and_survives_a_save() {
    let (_g, _d) = setup();
    let s = new_doc();
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(
        (st["rev"].as_u64(), st["unsaved"].as_bool()),
        (Some(0), Some(true)),
        "{st}"
    );
    assert_eq!(prim_count(s), 0);

    let line = add(s, "LINE", "WALLS", json!({"start":[0,0],"end":[1000,0]}));
    add(s, "CIRCLE", "WALLS", json!({"center":[500,500],"radius":120}));
    add(s, "ARC", "WALLS", json!({"center":[0,0],"radius":300,"a0":0,"a1":90}));
    add(
        s,
        "LWPOLYLINE",
        "0",
        json!({"pts":[[0,0],[100,0,0.5],[100,100]],"closed":false}),
    );
    add(s, "RECT", "0", json!({"p1":[10,10],"p2":[60,40]}));
    add(s, "POLYGON", "0", json!({"center":[0,0],"radius":50,"sides":6}));
    add(
        s,
        "ELLIPSE",
        "0",
        json!({"center":[200,200],"major":[100,0],"ratio":0.5}),
    );
    add(
        s,
        "TEXT",
        "NOTES",
        json!({"at":[5,5],"height":25,"text":"Hello","rot":15}),
    );
    add(
        s,
        "MTEXT",
        "NOTES",
        json!({"at":[5,80],"height":20,"text":"Two\\Plines","width":200}),
    );
    add(s, "POINT", "0", json!({"at":[1,2,3]}));
    add(
        s,
        "DIMENSION",
        "DIMS",
        json!({"kind":"aligned","p1":[0,0],"p2":[1000,0],"offset":100}),
    );
    add(
        s,
        "DIMENSION",
        "DIMS",
        json!({"kind":"horizontal","p1":[0,0],"p2":[500,300],"offset":-80}),
    );
    add(
        s,
        "DIMENSION",
        "DIMS",
        json!({"kind":"vertical","p1":[0,0],"p2":[500,300],"offset":60}),
    );

    let before = scene(s);
    let n = before["prims"].as_array().unwrap().len();
    assert!(n >= 13, "every added entity draws something, got {n} primitives");
    for ty in [
        "LINE",
        "CIRCLE",
        "ARC",
        "LWPOLYLINE",
        "ELLIPSE",
        "TEXT",
        "MTEXT",
        "POINT",
        "DIMENSION",
    ] {
        assert!(
            before["prims"].as_array().unwrap().iter().any(|p| p["ty"] == ty),
            "no primitive of {ty}: {}",
            before["counts"]
        );
    }
    let layers: BTreeSet<String> = before["layers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap().to_string())
        .collect();
    assert!(
        ["0", "WALLS", "NOTES", "DIMS"].iter().all(|l| layers.contains(*l)),
        "{layers:?}"
    );
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(st["rev"], 13, "{st}");
    assert_eq!(st["can_undo"], true);

    // the saved file holds the same drawing
    save_dxf(s, "everything.dxf");
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(st["unsaved"], false, "{st}");
    let t = open("everything.dxf");
    let after = scene(t);
    assert_eq!(
        after["prims"].as_array().unwrap().len(),
        n,
        "same number of primitives after a re-read"
    );
    for ty in [
        "LINE",
        "CIRCLE",
        "ARC",
        "ELLIPSE",
        "TEXT",
        "MTEXT",
        "POINT",
        "DIMENSION",
    ] {
        assert!(
            after["prims"].as_array().unwrap().iter().any(|p| p["ty"] == ty),
            "{ty} lost in the file"
        );
    }
    let g = get(t, &line);
    assert_eq!(g["ty"], "LINE");
    assert!(near(&g["geom"]["end"], &[1000.0, 0.0, 0.0]), "{g}");
    close(t);
    close(s);
}

#[test]
fn add_refuses_bad_input_and_changes_nothing() {
    let (_g, _d) = setup();
    let s = new_doc();
    for (ty, geom) in [
        ("LINE", json!({"start":[0,0],"end":[0,0]})),
        ("LINE", json!({"start":[0,0]})),
        ("CIRCLE", json!({"center":[0,0],"radius":0})),
        ("CIRCLE", json!({"center":[0,0],"radius":-3})),
        ("ARC", json!({"center":[0,0],"radius":5,"a0":10,"a1":370})),
        ("LWPOLYLINE", json!({"pts":[[0,0]]})),
        ("LWPOLYLINE", json!({"pts":[[0,0],[1,"x"]]})),
        ("RECT", json!({"p1":[0,0],"p2":[0,5]})),
        ("POLYGON", json!({"center":[0,0],"radius":5,"sides":2})),
        ("ELLIPSE", json!({"center":[0,0],"major":[0,0],"ratio":0.5})),
        ("ELLIPSE", json!({"center":[0,0],"major":[1,0],"ratio":1.5})),
        ("TEXT", json!({"at":[0,0],"height":10,"text":""})),
        ("TEXT", json!({"at":[0,0],"height":0,"text":"x"})),
        ("POINT", json!({})),
        ("DIMENSION", json!({"kind":"radial","p1":[0,0],"p2":[1,1],"offset":1})),
        ("SPLINE", json!({})),
    ] {
        let r = fail(json!({"op":"add","session":s,"type":ty,"params":geom}), 400, "bad_args");
        assert!(r["error"]["msg"].as_str().unwrap().len() > 8, "{r}");
    }
    fail(
        json!({"op":"add","session":s,"type":"LINE","layer":"a/b","params":{"start":[0,0],"end":[1,1]}}),
        400,
        "bad_args",
    );
    assert_eq!(ok(json!({"op":"status","session":s}))["rev"], 0);
    assert_eq!(prim_count(s), 0);
    close(s);
}

#[test]
fn add_is_one_undo_step_and_redo_brings_it_back() {
    let (_g, _d) = setup();
    let s = new_doc();
    let h = add(s, "LINE", "0", json!({"start":[0,0],"end":[10,0]}));
    assert_eq!(prim_count(s), 1);
    let u = ok(json!({"op":"undo","session":s}));
    assert_eq!(u["deleted"][0], h.as_str(), "{u}");
    assert_eq!(prim_count(s), 0);
    let r = ok(json!({"op":"redo","session":s}));
    assert_eq!(r["created"][0], h.as_str(), "{r}");
    assert_eq!(prim_count(s), 1);
    // a batch of adds is a single step
    let b = ok(json!({"op":"edit_batch","session":s,"edits":[
        {"action":"add","params":{"type":"CIRCLE","geom":{"center":[0,0],"radius":5}}},
        {"action":"add","params":{"type":"CIRCLE","geom":{"center":[9,0],"radius":5}}},
    ]}));
    assert_eq!(b["applied"], 2, "{b}");
    assert_eq!(prim_count(s), 3);
    ok(json!({"op":"undo","session":s}));
    assert_eq!(prim_count(s), 1);
    close(s);
}

// ---------------------------------------------------------------------------------------------- set_geom

#[test]
fn set_geom_changes_what_the_form_shows() {
    let (_g, _d) = setup();
    let s = new_doc();
    let l = add(s, "LINE", "0", json!({"start":[0,0],"end":[100,0]}));
    let c = add(s, "CIRCLE", "0", json!({"center":[0,0],"radius":10}));
    let a = add(s, "ARC", "0", json!({"center":[0,0],"radius":10,"a0":0,"a1":90}));
    let p = add(s, "LWPOLYLINE", "0", json!({"pts":[[0,0],[10,0],[10,10]]}));
    let t = add(s, "TEXT", "0", json!({"at":[0,0],"height":5,"text":"A"}));
    let m = add(s, "MTEXT", "0", json!({"at":[0,0],"height":5,"text":"B"}));
    let e = add(s, "ELLIPSE", "0", json!({"center":[0,0],"major":[10,0],"ratio":0.5}));
    let pt = add(s, "POINT", "0", json!({"at":[1,1]}));

    let r = edit(s, &l, "set_geom", json!({"end":[100,50]}));
    assert!(
        near(&r["new"]["end"], &[100.0, 50.0, 0.0]) && near(&r["old"]["end"], &[100.0, 0.0, 0.0]),
        "{r}"
    );
    edit(s, &c, "set_geom", json!({"center":[5,6],"radius":25}));
    let g = get(s, &c);
    assert!(
        near(&g["geom"]["center"], &[5.0, 6.0, 0.0]) && g["geom"]["radius"] == 25.0,
        "{g}"
    );
    edit(s, &a, "set_geom", json!({"a0":30,"a1":200}));
    let g = get(s, &a);
    assert!(
        (g["geom"]["a0"].as_f64().unwrap() - 30.0).abs() < 1e-9
            && (g["geom"]["a1"].as_f64().unwrap() - 200.0).abs() < 1e-9
    );
    edit(s, &p, "set_geom", json!({"vertex":1,"to":[20,0]}));
    edit(s, &p, "set_geom", json!({"insert_vertex":3,"at":[0,10],"bulge":0.25}));
    edit(s, &p, "set_geom", json!({"closed":true}));
    edit(s, &p, "set_geom", json!({"remove_vertex":0}));
    let g = get(s, &p);
    let pts = g["geom"]["pts"].as_array().unwrap();
    assert_eq!((pts.len(), g["geom"]["closed"].as_bool()), (3, Some(true)), "{g}");
    assert!(
        near(&pts[0], &[20.0, 0.0, 0.0]) && near(&pts[2], &[0.0, 10.0, 0.25]),
        "{g}"
    );
    edit(s, &t, "set_geom", json!({"at":[3,4],"height":12,"rot":90}));
    let g = get(s, &t);
    assert!(
        near(&g["geom"]["at"], &[3.0, 4.0, 0.0])
            && g["geom"]["height"] == 12.0
            && (g["geom"]["rot"].as_f64().unwrap() - 90.0).abs() < 1e-9,
        "{g}"
    );
    edit(s, &m, "set_geom", json!({"width":333,"height":9}));
    assert_eq!(get(s, &m)["geom"]["width"], 333.0);
    edit(s, &e, "set_geom", json!({"ratio":0.25,"major":[20,0]}));
    assert_eq!(get(s, &e)["geom"]["ratio"], 0.25);
    edit(s, &pt, "set_geom", json!({"at":[7,8]}));
    assert!(near(&get(s, &pt)["geom"]["at"], &[7.0, 8.0, 0.0]));

    // every step is one undo
    let steps = ok(json!({"op":"history","session":s}))["entries"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(steps, 8 + 11, "8 adds and 11 set_geom");
    close(s);
}

#[test]
fn set_geom_refuses_what_it_cannot_do() {
    let (_g, _d) = setup();
    let s = new_doc();
    let l = add(s, "LINE", "0", json!({"start":[0,0],"end":[100,0]}));
    let c = add(s, "CIRCLE", "0", json!({"center":[0,0],"radius":10}));
    let p = add(s, "LWPOLYLINE", "0", json!({"pts":[[0,0],[10,0]]}));
    let d = add(
        s,
        "DIMENSION",
        "0",
        json!({"kind":"aligned","p1":[0,0],"p2":[10,0],"offset":5}),
    );
    let rev = |s| ok(json!({"op":"status","session":s}))["rev"].as_u64().unwrap();
    let r0 = rev(s);
    for (t, params, code, status) in [
        (&l, json!({}), "bad_args", 400),
        (&l, json!({"end":[0,0]}), "bad_args", 400),
        (&c, json!({"radius":0}), "bad_args", 400),
        (&c, json!({"radius":"big"}), "bad_args", 400),
        (&p, json!({"vertex":9,"to":[1,1]}), "bad_args", 400),
        (&p, json!({"remove_vertex":0}), "bad_args", 400),
        (&p, json!({"vertex":0,"to":[1,1],"closed":true}), "bad_args", 400),
        (&d, json!({"p1":[1,1]}), "not_supported_for_format", 422),
    ] {
        fail(
            json!({"op":"edit","session":s,"target":t,"action":"set_geom","params":params}),
            status,
            code,
        );
    }
    fail(
        json!({"op":"edit","session":s,"target":"FFFFF","action":"set_geom","params":{"end":[1,1]}}),
        404,
        "not_found",
    );
    assert_eq!(rev(s), r0, "a refused edit is no step");
    close(s);
}

// --------------------------------------------------------------------------- clone, mirror, explode, layers

#[test]
fn clone_makes_a_row_of_copies_and_never_copies_the_guid() {
    let (_g, _d) = setup();
    let s = new_doc();
    let l = add(s, "LINE", "WALLS", json!({"start":[0,0],"end":[100,0]}));
    edit(s, &l, "set_xdata_guid", json!({"guid":"AAAA-1111"}));
    assert_eq!(get(s, &l)["g"], "AAAA-1111");
    let r = edit(s, &l, "clone", json!({"dx":0,"dy":50,"count":3}));
    let made: Vec<String> = r["new_handles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    assert_eq!((made.len(), r["new_h"].as_str()), (3, Some(made[0].as_str())), "{r}");
    assert_eq!(r["created"].as_array().unwrap().len(), 3);
    assert_eq!(prim_count(s), 4);
    for (i, h) in made.iter().enumerate() {
        let g = get(s, h);
        assert!(near(&g["geom"]["start"], &[0.0, 50.0 * (i as f64 + 1.0), 0.0]), "{g}");
        assert_eq!(g["layer"], "WALLS");
        assert!(g["g"].is_null(), "a copy has no GlobalId of the original: {g}");
    }
    assert_eq!(get(s, &l)["g"], "AAAA-1111", "the original keeps it");
    fail(
        json!({"op":"edit","session":s,"target":l,"action":"clone","params":{"dx":1,"count":0}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"target":l,"action":"clone","params":{"dx":1,"count":501}}),
        400,
        "bad_args",
    );
    ok(json!({"op":"undo","session":s}));
    assert_eq!(prim_count(s), 1, "one undo takes all three copies away");
    close(s);
}

#[test]
fn dxf_clone_drops_skt_xdata() {
    // what the file holds, not only what `get` says: the SKT record of the original is written once
    let (_g, d) = setup();
    let s = new_doc();
    let l = add(s, "LINE", "0", json!({"start":[0,0],"end":[10,0]}));
    edit(s, &l, "set_xdata_guid", json!({"guid":"BBBB-2222"}));
    edit(s, &l, "clone", json!({"dx":0,"dy":5,"count":2}));
    ok(json!({"op":"save","session":s,"file":"skt_clone.dxf"}));
    let text = std::fs::read_to_string(d.join("skt_clone.dxf")).unwrap();
    assert_eq!(text.matches("guid:BBBB-2222").count(), 1, "only the original carries the GlobalId");
    close(s);
}

#[test]
fn mirror_flips_about_a_line_with_or_without_the_original() {
    let (_g, _d) = setup();
    let s = new_doc();
    let l = add(s, "LINE", "0", json!({"start":[10,0],"end":[20,5]}));
    // about the y axis
    edit(s, &l, "mirror", json!({"p1":[0,0],"p2":[0,1]}));
    let g = get(s, &l);
    assert!(
        near(&g["geom"]["start"], &[-10.0, 0.0, 0.0]) && near(&g["geom"]["end"], &[-20.0, 5.0, 0.0]),
        "{g}"
    );
    let r = edit(s, &l, "mirror", json!({"p1":[0,0],"p2":[1,0],"keep":true}));
    let copy = r["new_h"].as_str().unwrap();
    assert!(near(&get(s, copy)["geom"]["end"], &[-20.0, -5.0, 0.0]), "{r}");
    assert!(
        near(&get(s, &l)["geom"]["end"], &[-20.0, 5.0, 0.0]),
        "the original stays"
    );
    assert_eq!(prim_count(s), 2);
    // an arc keeps counter-clockwise order
    let a = add(s, "ARC", "0", json!({"center":[0,0],"radius":10,"a0":0,"a1":90}));
    edit(s, &a, "mirror", json!({"p1":[0,0],"p2":[0,1]}));
    let g = get(s, &a);
    assert!(
        (g["geom"]["a0"].as_f64().unwrap() - 90.0).abs() < 1e-6
            && (g["geom"]["a1"].as_f64().unwrap() - 180.0).abs() < 1e-6,
        "{g}"
    );
    fail(
        json!({"op":"edit","session":s,"target":l,"action":"mirror","params":{"p1":[1,1],"p2":[1,1]}}),
        400,
        "bad_args",
    );
    close(s);
}

#[test]
fn explode_turns_a_rectangle_into_four_lines() {
    let (_g, _d) = setup();
    let s = new_doc();
    let r = add(s, "RECT", "0", json!({"p1":[0,0],"p2":[10,5]}));
    let e = edit(s, &r, "explode", json!({}));
    assert_eq!(e["new_handles"].as_array().unwrap().len(), 4, "{e}");
    assert_eq!(e["deleted"][0], r.as_str());
    assert_eq!(class_count(s, "LINE"), 4);
    assert_eq!(class_count(s, "LWPOLYLINE"), 0);
    ok(json!({"op":"undo","session":s}));
    assert_eq!((class_count(s, "LINE"), class_count(s, "LWPOLYLINE")), (0, 1));
    let t = add(s, "TEXT", "0", json!({"at":[0,0],"height":5,"text":"x"}));
    fail(
        json!({"op":"edit","session":s,"target":t,"action":"explode","params":{}}),
        422,
        "not_supported_for_format",
    );
    close(s);
}

#[test]
fn layers_are_made_changed_renamed_and_deleted() {
    let (_g, _d) = setup();
    let s = new_doc();
    let h = add(s, "LINE", "A", json!({"start":[0,0],"end":[1,1]}));
    let lay = |name: &str| -> Value {
        ok(json!({"op":"info","session":s}))["layers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == name)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let e = ok(json!({"op":"edit","session":s,"action":"add_layer","params":{"name":"B","aci":1}}));
    assert_eq!(e["applied"], 1, "{e}");
    assert!(!lay("B").is_null());
    fail(
        json!({"op":"edit","session":s,"action":"add_layer","params":{"name":"B"}}),
        400,
        "bad_args",
    );
    ok(
        json!({"op":"edit","session":s,"action":"set_layer_props","params":{"name":"B","visible":false,"frozen":true,"aci":5}}),
    );
    let b = lay("B");
    assert_eq!(
        (b["off"].as_bool(), b["frozen"].as_bool()),
        (Some(true), Some(true)),
        "{b}"
    );
    ok(json!({"op":"edit","session":s,"action":"set_layer_props","params":{"name":"A","new_name":"WALLS"}}));
    assert!(lay("A").is_null() && !lay("WALLS").is_null());
    assert_eq!(get(s, &h)["layer"], "WALLS", "the entities follow the rename");
    // layer 0 stays, a layer in use stays, an unused one goes
    fail(
        json!({"op":"edit","session":s,"action":"delete_layer","params":{"name":"0"}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"action":"delete_layer","params":{"name":"WALLS"}}),
        400,
        "bad_args",
    );
    ok(json!({"op":"edit","session":s,"action":"delete_layer","params":{"name":"B"}}));
    assert!(lay("B").is_null());
    // all of it can be taken back, layers included
    for _ in 0..4 {
        ok(json!({"op":"undo","session":s}));
    }
    assert!(lay("B").is_null(), "undone to before add_layer");
    assert_eq!(get(s, &h)["layer"], "A");
    // linetype and lineweight
    edit(s, &h, "set_lineweight", json!({"value":50}));
    assert_eq!(get(s, &h)["lineweight"], 50);
    fail(
        json!({"op":"edit","session":s,"target":h,"action":"set_linetype","params":{"name":"NoSuchType"}}),
        400,
        "bad_args",
    );
    close(s);
}

// ------------------------------------------------------------------------------------------------ pick_at

fn pick(s: u64, x: f64, y: f64, tol: f64) -> Vec<Value> {
    ok(json!({"op":"pick_at","session":s,"x":x,"y":y,"tol":tol}))["hits"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn pick_at_finds_the_nearest_of_every_kind() {
    let (_g, _d) = setup();
    let s = new_doc();
    let l = add(s, "LINE", "0", json!({"start":[0,0],"end":[100,0]}));
    let c = add(s, "CIRCLE", "0", json!({"center":[50,50],"radius":20}));
    let a = add(s, "ARC", "0", json!({"center":[200,0],"radius":30,"a0":0,"a1":90}));
    let t = add(s, "TEXT", "0", json!({"at":[300,0],"height":10,"text":"Hello"}));
    let p = add(s, "POINT", "0", json!({"at":[400,0]}));
    let r = add(s, "RECT", "0", json!({"p1":[500,0],"p2":[600,100]}));
    // on the line, a little off the line, far away
    let h = pick(s, 40.0, 0.0, 2.0);
    assert_eq!(
        (h.len(), h[0]["h"].as_str(), h[0]["ty"].as_str()),
        (1, Some(l.as_str()), Some("LINE")),
        "{h:?}"
    );
    assert!(h[0]["dist"].as_f64().unwrap() < 1e-9);
    assert_eq!(h[0]["bbox"], json!([0.0, 0.0, 100.0, 0.0]));
    let h = pick(s, 40.0, 1.5, 2.0);
    assert!((h[0]["dist"].as_f64().unwrap() - 1.5).abs() < 1e-9, "{h:?}");
    assert!(pick(s, 40.0, 5.0, 2.0).is_empty(), "outside the tolerance");
    // a circle is picked on its rim, not in the middle
    assert_eq!(pick(s, 70.0, 50.0, 1.0)[0]["h"], c.as_str());
    assert!(pick(s, 50.0, 50.0, 1.0).is_empty());
    // an arc only along its sweep
    assert_eq!(
        pick(
            s,
            200.0 + 30.0 * 45f64.to_radians().cos(),
            30.0 * 45f64.to_radians().sin(),
            1.0
        )[0]["h"],
        a.as_str()
    );
    assert!(
        pick(s, 200.0 - 30.0, 0.0, 1.0).is_empty(),
        "the other side of the circle is not the arc"
    );
    // a text by its box, a point by the point, a rectangle by its sides
    assert_eq!(pick(s, 310.0, 5.0, 0.5)[0]["h"], t.as_str());
    assert_eq!(pick(s, 400.5, 0.0, 1.0)[0]["h"], p.as_str());
    assert_eq!(pick(s, 550.0, 0.0, 1.0)[0]["h"], r.as_str());
    assert!(pick(s, 550.0, 50.0, 1.0).is_empty(), "the inside of an open outline");
    // two entities on top of each other: nearest first, then by handle; at most 10
    let l2 = add(s, "LINE", "0", json!({"start":[0,0.5],"end":[100,0.5]}));
    let h = pick(s, 40.0, 0.0, 2.0);
    assert_eq!(
        (h[0]["h"].as_str(), h[1]["h"].as_str()),
        (Some(l.as_str()), Some(l2.as_str())),
        "{h:?}"
    );
    for i in 0..12 {
        add(
            s,
            "LINE",
            "0",
            json!({"start":[0,1.0 + i as f64 * 0.01],"end":[100,1.0 + i as f64 * 0.01]}),
        );
    }
    assert_eq!(pick(s, 40.0, 0.5, 3.0).len(), 10);
    // a hidden layer is not pickable
    ok(json!({"op":"edit","session":s,"action":"set_layer_props","params":{"name":"0","visible":false}}));
    assert!(pick(s, 40.0, 0.0, 2.0).is_empty());
    let (_, v) = ask(json!({"op":"pick_at","session":s,"x":1,"y":1}));
    assert_eq!(v["error"]["code"], "bad_args");
    close(s);
}

#[test]
fn pick_at_text() {
    // the app asks the core for what its own picker misses: a TEXT or an MTEXT is found by its box
    let (_g, _d) = setup();
    let s = new_doc();
    let t = add(s, "TEXT", "0", json!({"at":[300,0],"height":10,"text":"Room 12"}));
    let m = add(s, "MTEXT", "0", json!({"at":[300,100],"height":10,"width":80,"text":"Two\\Plines"}));
    let h = pick(s, 305.0, 5.0, 0.5);
    assert_eq!((h.len(), h[0]["h"].as_str(), h[0]["ty"].as_str()), (1, Some(t.as_str()), Some("TEXT")), "{h:?}");
    // an MTEXT hangs from its point (attached by its top left): its first row is under it (С22)
    let h = pick(s, 305.0, 95.0, 0.5);
    assert_eq!(h[0]["h"].as_str(), Some(m.as_str()), "{h:?}");
    assert!(pick(s, 305.0, 105.0, 0.5).is_empty(), "nothing above the point of the MTEXT");
    assert_eq!(h[0]["ty"].as_str(), Some("MTEXT"));
    // the box of the answer is what the app highlights
    assert!(h[0]["bbox"].as_array().is_some_and(|b| b.len() == 4), "{h:?}");
    assert!(pick(s, 305.0, 50.0, 0.5).is_empty(), "between the two texts is nothing");
    close(s);
}

#[test]
fn pick_at_answers_an_insert_for_what_is_inside_a_block() {
    let (_g, _d) = setup();
    let s = open("blocks.dxf");
    let sc = scene(s);
    let inside = sc["prims"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["h"].as_str().unwrap().contains('/'))
        .expect("a block child")
        .clone();
    let insert = inside["h"].as_str().unwrap().split('/').next().unwrap().to_string();
    let (x, y) = match inside["k"].as_str().unwrap() {
        "LINE" => (inside["p"][0].as_f64().unwrap(), inside["p"][1].as_f64().unwrap()),
        "CIRCLE" | "ARC" => (
            inside["c"][0].as_f64().unwrap() + inside["r"].as_f64().unwrap(),
            inside["c"][1].as_f64().unwrap(),
        ),
        _ => (inside["p"][0].as_f64().unwrap(), inside["p"][1].as_f64().unwrap()),
    };
    let hits = pick(s, x, y, 0.5);
    let hit = hits
        .iter()
        .find(|h| h["h"] == insert.as_str())
        .unwrap_or_else(|| panic!("{insert} not in {hits:?}"));
    assert_eq!(hit["ty"], "INSERT", "{hit}");
    assert!(
        hits.iter().all(|h| !h["h"].as_str().unwrap().contains('/')),
        "no inner handle is ever answered"
    );
    // spec 9А.6: move and delete the insert, save, read back without it
    let before = class_count(s, "INSERT");
    let g = get(s, &insert);
    assert_eq!(
        (g["ty"].as_str(), g["geom_editable"].as_bool()),
        (Some("INSERT"), Some(false)),
        "{g}"
    );
    edit(s, &insert, "move", json!({"dx":1,"dy":1}));
    edit(s, &insert, "delete", json!({}));
    assert_eq!(class_count(s, "INSERT"), before - 1);
    save_dxf(s, "blocks_edited.dxf");
    close(s);
    let t = open("blocks_edited.dxf");
    assert_eq!(
        class_count(t, "INSERT"),
        before - 1,
        "the saved file has no such insert"
    );
    assert!(!handles(t)
        .iter()
        .any(|h| h == &insert || h.starts_with(&format!("{insert}/"))));
    close(t);
}

// ---------------------------------------------------------------------------- the acceptance list 9А.6

#[test]
fn a_line_of_a_real_dwg_moves_by_100_and_nothing_else_changes() {
    let (_g, _d) = setup();
    let s = open("sparingen.dwg");
    let sc = scene(s);
    let prims = sc["prims"].as_array().unwrap();
    let line = prims
        .iter()
        .find(|p| p["k"] == "LINE" && !p["h"].as_str().unwrap().contains('/'))
        .expect("a top-level line")
        .clone();
    let h = line["h"].as_str().unwrap().to_string();
    let (x, y) = (line["p"][0].as_f64().unwrap(), line["p"][1].as_f64().unwrap());
    let hit = pick(s, x, y, 0.01);
    assert!(
        hit.iter().any(|v| v["h"] == h.as_str()),
        "pick_at finds the line at its start: {hit:?}"
    );
    let all_before: BTreeSet<String> = handles(s);
    let n_before = prims.len();
    edit(s, &h, "move", json!({"dx":100,"dy":0}));
    save_dxf(s, "sparingen_moved.dxf");
    close(s);

    let t = open("sparingen_moved.dxf");
    assert_eq!(prim_count(t), n_before, "the same number of primitives");
    assert_eq!(handles(t), all_before, "every handle is where it was");
    let g = get(t, &h);
    assert!(
        (g["geom"]["start"][0].as_f64().unwrap() - (x + 100.0)).abs() < 1e-3,
        "{g}"
    );
    // the other lines have not moved
    let moved = scene(t);
    // a hatch is several primitives under one handle, so compare in order, not by handle
    let mut changed = Vec::new();
    for (old, new) in prims.iter().zip(moved["prims"].as_array().unwrap()) {
        assert_eq!(old["h"], new["h"], "the order of the primitives is the same");
        if !same_numbers(&old["p"], &new["p"]) || !same_numbers(&old["c"], &new["c"]) {
            changed.push(old["h"].as_str().unwrap().to_string());
        }
    }
    assert_eq!(changed, vec![h.clone()], "exactly the moved line differs");
    close(t);
}

#[test]
fn a_dimension_changes_layer_and_colour_and_keeps_them_in_the_file() {
    let (_g, _d) = setup();
    let s = open("dimblock.dxf");
    let sc = scene(s);
    let prims = sc["prims"].as_array().unwrap();
    let dim = prims
        .iter()
        .find(|p| p["ty"] == "DIMENSION")
        .expect("a dimension")
        .clone();
    let h = dim["h"].as_str().unwrap().split('/').next().unwrap().to_string();
    let g = get(s, &h);
    assert!(g["ty"] == "DIMENSION" || g["ty"] == "INSERT", "{g}");
    edit(s, &h, "set_layer", json!({"layer":"MEASURES"}));
    edit(s, &h, "set_color", json!({"aci":3}));
    save_dxf(s, "dimblock_edited.dxf");
    close(s);
    let t = open("dimblock_edited.dxf");
    let g = get(t, &h);
    assert_eq!(
        (g["layer"].as_str(), g["color"]["aci"].as_i64()),
        (Some("MEASURES"), Some(3)),
        "{g}"
    );
    close(t);
}

// ----------------------------------------------------------------------------------- IFC and sessions

#[test]
fn drawing_only_ops_are_refused_for_an_ifc_model() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    fail(
        json!({"op":"pick_at","session":s,"x":0,"y":0,"tol":1}),
        422,
        "not_supported_for_format",
    );
    fail(
        json!({"op":"add","session":s,"type":"LINE","params":{"start":[0,0],"end":[1,1]}}),
        422,
        "not_supported_for_format",
    );
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(
        (st["format"].as_str(), st["rev"].as_u64(), st["unsaved"].as_bool()),
        (Some("ifc"), Some(0), Some(false))
    );
    close(s);
}

#[test]
fn a_session_of_the_screen_can_be_shared_with_the_agent() {
    let (_g, _d) = setup();
    // the app opens through the JNI entry, which makes a session that the API does not know
    let s = open("ex2000.dxf");
    let before = ok(json!({"op":"status","session":s}))["rev"].as_u64().unwrap();
    let h = add(s, "LINE", "0", json!({"start":[0,0],"end":[5,5]}));
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(
        (st["rev"].as_u64(), st["unsaved"].as_bool()),
        (Some(before + 1), Some(true)),
        "{st}"
    );
    assert!(ok(json!({"op":"sessions"}))["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["session"] == s));
    let sh = ok(json!({"op":"share","session":s}));
    assert_eq!(sh["shared"], true);
    // an agent edit raises the revision the screen polls
    edit(s, &h, "move", json!({"dx":1}));
    assert_eq!(ok(json!({"op":"status","session":s}))["rev"].as_u64(), Some(before + 2));
    close(s);
}

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null(), "bridge returned a null string");
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

/// A new drawing exactly as the app makes it (T15 acceptance, critical): the global entry answers
/// `"<status> <json>"`, which is not JSON as a whole (the Kotlin side must split it), and the session it names
/// is then used through the session entry (`cb_call`) for `scene`, `add`, `get`, `status` and `edit`.
#[test]
fn a_new_drawing_through_the_c_abi_as_the_app_makes_it() {
    let (_g, _d) = setup();
    let req = CString::new(r#"{"op":"new_dxf","units":"mm"}"#).unwrap();
    let raw = take(cb_api_call(req.as_ptr(), 0));
    assert!(raw.starts_with("200 {"), "{raw}");
    assert!(serde_json::from_str::<Value>(&raw).is_err(), "the whole reply must not be JSON: {raw}");
    let (status, body) = raw.split_once(' ').unwrap();
    assert_eq!(status, "200");
    let reply: Value = serde_json::from_str(body).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    let session = reply["data"]["session"].as_u64().expect("data.session");

    let ask = |req: Value| -> Value {
        let c = CString::new(req.to_string()).unwrap();
        let v: Value = serde_json::from_str(&take(cb_call(session, c.as_ptr()))).unwrap();
        assert_eq!(v["ok"], true, "{req} -> {v}");
        v["data"].clone()
    };
    assert_eq!(ask(json!({"op":"scene","session":session}))["prims"].as_array().unwrap().len(), 0);
    let added = ask(json!({"op":"add","session":session,"type":"LINE","layer":"0","params":{"start":[0,0],"end":[100,0]}}));
    let h = added["h"].as_str().unwrap().to_string();
    let got = ask(json!({"op":"get","session":session,"handle":h}));
    assert_eq!(got["ty"], "LINE", "{got}");
    // what the panel shows: a colour object and no GUID of a drawing entity
    assert!(got["color"].is_object() && got["color"]["aci"].is_u64(), "{got}");
    ask(json!({"op":"edit","session":session,"target":h,"action":"set_layer","params":{"layer":"NEW"}}));
    let st = ask(json!({"op":"status","session":session}));
    assert_eq!((st["rev"].as_u64(), st["unsaved"].as_bool()), (Some(2), Some(true)), "{st}");
    assert_eq!(ask(json!({"op":"scene","session":session}))["prims"].as_array().unwrap().len(), 1);
    close(session);
}

/// "New drawing" is a real file (T15d): the app makes the session, writes it to a path of its own with
/// `save_as_dxf` (`path`, `overwrite`, `allow_loss`, through the session entry), opens that file again like the
/// file list does, and writes every later change back to the same path.
#[test]
fn a_new_drawing_is_a_file_that_keeps_its_changes() {
    use cadbridge::{cb_close, cb_open};
    let (_g, _d) = setup();
    let path = std::env::temp_dir().join(format!("sikkatu-own-drawing-{}.dxf", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let cpath = CString::new(path.to_str().unwrap()).unwrap();

    let raw = take(cb_api_call(CString::new(r#"{"op":"new_dxf","units":"mm"}"#).unwrap().as_ptr(), 0));
    let session = serde_json::from_str::<Value>(raw.split_once(' ').unwrap().1).unwrap()["data"]["session"]
        .as_u64()
        .unwrap();
    let ask = |s: u64, req: Value| -> Value {
        let c = CString::new(req.to_string()).unwrap();
        let v: Value = serde_json::from_str(&take(cb_call(s, c.as_ptr()))).unwrap();
        assert_eq!(v["ok"], true, "{req} -> {v}");
        v["data"].clone()
    };
    let save = |s: u64| {
        ask(s, json!({"op":"save_as_dxf","session":s,"path":path.to_str().unwrap(),"overwrite":true,"allow_loss":true}))
    };
    let reopen = || -> (u64, usize) {
        let raw = take(cb_open(cpath.as_ptr()));
        let id: u64 = raw.parse().unwrap_or_else(|_| panic!("cb_open: {raw}"));
        let n = ask(id, json!({"op":"scene","session":id}))["prims"].as_array().unwrap().len();
        (id, n)
    };

    save(session);
    assert!(std::fs::metadata(&path).unwrap().len() > 0, "an empty drawing still makes a file");
    let (r1, n1) = reopen();
    assert_eq!(n1, 0, "the empty drawing comes back empty");
    cb_close(r1);

    ask(session, json!({"op":"add","session":session,"type":"LINE","layer":"0","params":{"start":[0,0],"end":[250,0]}}));
    ask(session, json!({"op":"add","session":session,"type":"CIRCLE","layer":"0","params":{"center":[50,50],"radius":20}}));
    save(session); // overwrites the file made a moment ago
    let (r2, n2) = reopen();
    assert_eq!(n2, 2, "both entities are in the file");
    // the reopened session is an ordinary one: it can be edited and written back to the same path
    ask(r2, json!({"op":"add","session":r2,"type":"LINE","layer":"0","params":{"start":[0,10],"end":[5,10]}}));
    ask(r2, json!({"op":"save_as_dxf","session":r2,"path":path.to_str().unwrap(),"overwrite":true,"allow_loss":true}));
    cb_close(r2);
    let (r3, n3) = reopen();
    assert_eq!(n3, 3);
    cb_close(r3);
    close(session);
    let _ = std::fs::remove_file(&path);
}

/// The shapes that the live drawing of the app makes (T15c): `tests/fixtures/draw_tool.json` holds the `params` that
/// `DrawToolTest.kt` gets from a finger, and here the core adds exactly these. The box of the new entity is what the
/// person drew, and a dimension with a positive offset stands on the left of its p1 -> p2 (the app relies on it).
#[test]
fn the_shapes_of_the_live_drawing_are_what_the_core_adds() {
    let (_g, _d) = setup();
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/draw_tool.json")).unwrap();
    let all: Value = serde_json::from_str(&text).unwrap();
    let scenarios = all["scenarios"].as_object().unwrap();
    assert!(scenarios.len() >= 15);
    for (name, sc) in scenarios {
        let s = new_doc();
        let added = ok(json!({"op":"add","session":s,"type":sc["type"],"layer":"0","params":sc["params"]}));
        let h = added["h"].as_str().unwrap_or_else(|| panic!("{name}: {added}")).to_string();
        let got = ok(json!({"op":"get","session":s,"handle":h}));
        let bb: Vec<f64> = got["bbox"].as_array().unwrap_or_else(|| panic!("{name}: {got}")).iter().map(|v| v.as_f64().unwrap()).collect();
        if let Some(want) = sc.get("bbox") {
            let want: Vec<f64> = want.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            for i in 0..4 {
                assert!((bb[i] - want[i]).abs() < 1e-3, "{name}: box {bb:?} wanted {want:?}");
            }
        }
        if let Some(want) = sc.get("geom").and_then(|x| x.as_object()) {
            for (k, w) in want {
                let have = &got["geom"][k];
                let (h, w): (Vec<f64>, Vec<f64>) = match w.as_array() {
                    Some(a) => (
                        a.iter().enumerate().map(|(i, _)| have[i].as_f64().unwrap()).collect(),
                        a.iter().map(|v| v.as_f64().unwrap()).collect(),
                    ),
                    None => (vec![have.as_f64().unwrap()], vec![w.as_f64().unwrap()]),
                };
                for i in 0..w.len() {
                    assert!((h[i] - w[i]).abs() < 1e-6, "{name}: geom {k} is {have} wanted {w:?}");
                }
            }
        }
        match sc.get("side").and_then(|x| x.as_str()) {
            Some("up") => assert!(bb[3] > 2.5 && bb[1] > -1.0, "{name}: {bb:?}"),
            Some("down") => assert!(bb[1] < -2.5 && bb[3] < 1.0, "{name}: {bb:?}"),
            _ => {}
        }
        assert_eq!(ask_scene_prims(s) > 0, true, "{name}: nothing to draw");
        close(s);
    }
}

fn ask_scene_prims(s: u64) -> usize {
    ok(json!({"op":"scene","session":s}))["prims"].as_array().unwrap().len()
}

// ------------------------------------------------------------------------- leader, blocks, measuring (T16)

fn prims_of(s: u64, ty: &str) -> Vec<Value> {
    scene(s)["prims"].as_array().unwrap().iter().filter(|p| p["ty"] == ty).cloned().collect()
}

fn measure(s: u64, h: &str) -> Value {
    ok(json!({"op":"measure","session":s,"handle":h}))
}

fn is_about(v: &Value, want: f64) {
    let have = v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"));
    assert!((have - want).abs() < 1e-6 * want.abs().max(1.0), "{have} is not {want}");
}

#[test]
fn a_leader_is_a_path_with_an_arrow_and_a_note_that_survive_a_save() {
    let (_g, _d) = setup();
    let s = new_doc();
    let d = ok(json!({"op":"add","session":s,"type":"LEADER","layer":"NOTES","params":{
        "pts":[[0,0],[50,30],[80,30]],"text":"Column C1","height":5}}));
    let h = d["h"].as_str().unwrap().to_string();
    let note = d["annotation"].as_str().unwrap_or_else(|| panic!("no note in {d}")).to_string();
    assert_ne!(h, note);
    // two segments of the path, one arrow, one note
    let leader: Vec<Value> = scene(s)["prims"].as_array().unwrap().iter().filter(|p| p["h"] == h.as_str()).cloned().collect();
    assert_eq!(leader.len(), 3, "{leader:?}");
    assert!(leader.iter().all(|p| p["ty"] == "LEADER"), "{leader:?}");
    let texts = prims_of(s, "MTEXT");
    assert_eq!(texts.len(), 1);
    assert_eq!(texts[0]["h"], note.as_str());
    assert_eq!(texts[0]["s"], "Column C1");
    assert!(texts[0]["p"][0].as_f64().unwrap() > 80.0, "the note stands past the end of the path: {}", texts[0]);
    assert_eq!(get(s, &h)["ty"], "LEADER");
    // one undo step takes the leader and its note away together
    ok(json!({"op":"undo","session":s}));
    assert_eq!(prim_count(s), 0);
    ok(json!({"op":"redo","session":s}));
    assert_eq!(prim_count(s), 4);
    // the file keeps both
    save_dxf(s, "leader-note.dxf");
    let r = open("leader-note.dxf");
    assert_eq!(prim_count(r), 4);
    assert_eq!(prims_of(r, "MTEXT").len(), 1);
    assert_eq!(prims_of(r, "LEADER").len(), 3);
    close(r);
    close(s);
}

#[test]
fn a_leader_without_a_note_and_the_leaders_that_are_refused() {
    let (_g, _d) = setup();
    let s = new_doc();
    let d = ok(json!({"op":"add","session":s,"type":"LEADER","params":{"pts":[[0,0],[40,0]]}}));
    assert!(d.get("annotation").is_none(), "{d}");
    assert_eq!(prim_count(s), 2, "one segment and the arrow");
    for bad in [
        json!({"pts":[[0,0]]}),
        json!({"pts":[[1,1],[1,1]]}),
        json!({"pts":[[0,0],[1,1]],"height":0}),
        json!({"text":"no path"}),
    ] {
        fail(json!({"op":"add","session":s,"type":"LEADER","params":bad}), 400, "bad_args");
    }
    assert_eq!(prim_count(s), 2, "a refused leader changes nothing");
    close(s);
}

#[test]
fn a_drawing_lists_its_blocks_and_takes_one_more_of_them() {
    let (_g, _d) = setup();
    let s = open("blocks.dxf");
    let list = ok(json!({"op":"blocks","session":s}));
    let rows = list["blocks"].as_array().unwrap();
    assert!(!rows.is_empty(), "the file has blocks: {list}");
    assert!(rows.iter().all(|b| !b["name"].as_str().unwrap().starts_with('*')), "{list}");
    let name = rows[0]["name"].as_str().unwrap().to_string();
    let inside = rows[0]["entities"].as_u64().unwrap() as usize;
    assert!(inside > 0);
    let before = prim_count(s);
    let h = add(s, "INSERT", "0", json!({"block":name,"at":[1000,2000],"scale":2,"rot":90}));
    assert!(prim_count(s) >= before + inside, "the new reference draws the block");
    assert!(handles(s).iter().any(|x| x.starts_with(&format!("{h}/"))), "its parts carry the handle of the reference");
    // a block that is not there is refused, and nothing changes
    let n = prim_count(s);
    fail(json!({"op":"add","session":s,"type":"INSERT","params":{"block":"NO SUCH BLOCK","at":[0,0]}}), 404, "not_found");
    fail(json!({"op":"add","session":s,"type":"INSERT","params":{"block":name,"at":[0,0],"scale":0}}), 400, "bad_args");
    assert_eq!(prim_count(s), n);
    close(s);
}

#[test]
fn entities_become_a_block_that_is_inserted_again_and_kept_in_the_file() {
    let (_g, _d) = setup();
    let s = new_doc();
    assert_eq!(ok(json!({"op":"blocks","session":s}))["blocks"].as_array().unwrap().len(), 0);
    let a = add(s, "LINE", "0", json!({"start":[100,100],"end":[200,100]}));
    let b = add(s, "LINE", "0", json!({"start":[200,100],"end":[200,150]}));
    let c = add(s, "CIRCLE", "0", json!({"center":[150,120],"radius":10}));
    let made = ok(json!({"op":"edit","session":s,"action":"make_block","params":{"name":"Unit","handles":[a,b,c]}}));
    assert_eq!(made["block"], "Unit", "{made}");
    assert_eq!(made["deleted"].as_array().unwrap().len(), 3, "{made}");
    let ins = made["created"][0].as_str().unwrap().to_string();
    assert_eq!(prim_count(s), 3, "the picture is the same");
    assert!(handles(s).iter().all(|x| x.starts_with(&format!("{ins}/"))), "{:?}", handles(s));
    let list = ok(json!({"op":"blocks","session":s}));
    assert_eq!((list["blocks"][0]["name"].as_str(), list["blocks"][0]["entities"].as_u64()), (Some("Unit"), Some(3)), "{list}");
    // the shape is where it was: the first line is drawn from (100, 100) to (200, 100) again
    let lines = prims_of(s, "LINE");
    assert!(
        lines.iter().any(|l| near(&l["p"], &[100.0, 100.0, 0.0, 200.0, 100.0, 0.0])),
        "the block puts the line back where it was: {lines:?}"
    );

    add(s, "INSERT", "0", json!({"block":"Unit","at":[1000,0]}));
    assert_eq!(prim_count(s), 6);
    // the same name twice, and a name that is not one, are refused
    let (a2, _) = (add(s, "POINT", "0", json!({"at":[0,0]})), 0);
    for bad in ["Unit", "*Special", "a<b", ""] {
        let (st, v) = ask(json!({"op":"edit","session":s,"action":"make_block","params":{"name":bad,"handles":[a2.clone()]}}));
        assert_ne!(st, 200, "{bad:?}: {v}");
    }
    let (st, _) = ask(json!({"op":"edit","session":s,"action":"make_block","params":{"name":"Other","handles":["FFFFF"]}}));
    assert_eq!(st, 404);

    let file = save_dxf(s, "made-block.dxf");
    assert!(file.exists());
    let r = open("made-block.dxf");
    let list = ok(json!({"op":"blocks","session":r}));
    assert_eq!(list["blocks"][0]["name"], "Unit", "{list}");
    assert_eq!(list["blocks"][0]["entities"], 3);
    assert_eq!(prim_count(r), 7, "two references of the block and the point");
    close(r);

    // undo gives the three entities back and takes the block away
    ok(json!({"op":"undo","session":s})); // the point
    ok(json!({"op":"undo","session":s})); // the second reference
    ok(json!({"op":"undo","session":s})); // make_block
    assert_eq!(prim_count(s), 3);
    assert_eq!(ok(json!({"op":"blocks","session":s}))["blocks"].as_array().unwrap().len(), 0);
    assert_eq!(class_count(s, "LINE"), 2);
    close(s);
}

#[test]
fn measuring_gives_length_perimeter_and_area_in_drawing_units() {
    let (_g, _d) = setup();
    let s = new_doc();
    let line = add(s, "LINE", "0", json!({"start":[0,0],"end":[3,4]}));
    let m = measure(s, &line);
    is_about(&m["length"], 5.0);
    assert_eq!(m["units"], "Millimeters");

    let rect = add(s, "RECT", "0", json!({"p1":[0,0],"p2":[100,50]}));
    let m = measure(s, &rect);
    is_about(&m["perimeter"], 300.0);
    is_about(&m["area"], 5000.0);
    assert_eq!(m["closed"], true);

    let circle = add(s, "CIRCLE", "0", json!({"center":[0,0],"radius":10}));
    let m = measure(s, &circle);
    is_about(&m["perimeter"], 2.0 * std::f64::consts::PI * 10.0);
    is_about(&m["area"], std::f64::consts::PI * 100.0);

    // a closed polyline whose first side is a half circle (bulge 1) over a diameter of 10
    let half = add(s, "LWPOLYLINE", "0", json!({"pts":[[0,0,1],[10,0]],"closed":true}));
    let m = measure(s, &half);
    is_about(&m["area"], std::f64::consts::PI * 25.0 / 2.0);
    is_about(&m["perimeter"], std::f64::consts::PI * 5.0 + 10.0);
    // the other way round (bulge -1) is the same half circle on the other side: the same numbers
    let other = add(s, "LWPOLYLINE", "0", json!({"pts":[[0,0,-1],[10,0]],"closed":true}));
    is_about(&measure(s, &other)["area"], std::f64::consts::PI * 25.0 / 2.0);

    // an open polyline has a length, and says what it would enclose if it were closed
    let open_pl = add(s, "LWPOLYLINE", "0", json!({"pts":[[0,0],[10,0],[10,10]],"closed":false}));
    let m = measure(s, &open_pl);
    is_about(&m["length"], 20.0);
    is_about(&m["area_if_closed"], 50.0);
    assert!(m.get("area").is_none(), "{m}");

    let arc = add(s, "ARC", "0", json!({"center":[0,0],"radius":10,"a0":0,"a1":90}));
    is_about(&measure(s, &arc)["length"], std::f64::consts::PI * 5.0);

    let ell = add(s, "ELLIPSE", "0", json!({"center":[0,0],"major":[10,0],"ratio":0.5}));
    is_about(&measure(s, &ell)["area"], std::f64::consts::PI * 10.0 * 5.0);

    let text = add(s, "TEXT", "0", json!({"at":[0,0],"height":5,"text":"x"}));
    fail(json!({"op":"measure","session":s,"handle":text}), 422, "not_supported_for_format");
    fail(json!({"op":"measure","session":s,"handle":"FFFFF"}), 404, "not_found");
    fail(json!({"op":"measure","session":s}), 400, "bad_args");
    close(s);
}

#[test]
fn blocks_and_measuring_are_for_drawings() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    fail(json!({"op":"blocks","session":s}), 422, "not_supported_for_format");
    fail(json!({"op":"measure","session":s,"handle":"1"}), 422, "not_supported_for_format");
    close(s);
}

// ------------------------------------------------------------------------------------------- the source file under a session

#[test]
fn status_tells_when_the_file_under_the_session_changed() {
    let (_g, d) = setup();
    let sha = |p: &Path| cadbridge::sha256::hex_of_file(p.to_str().unwrap()).unwrap();
    let watched = d.join("watched.dxf");
    std::fs::copy(d.join("ex2000.dxf"), &watched).unwrap();
    let before = sha(&watched);

    let s = open("watched.dxf");
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(st["source_sha256"], json!(before), "{st}");
    assert_eq!(st["disk_changed"], json!(false), "{st}");

    // another program writes the file: the session still holds the hash of what it read
    std::fs::copy(d.join("blocks.dxf"), &watched).unwrap();
    let after = sha(&watched);
    assert_ne!(before, after);
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(st["source_sha256"], json!(before), "{st}");
    assert_eq!(st["disk_changed"], json!(true), "{st}");
    close(s);

    // the same bytes with a newer time: the flag is up (the time differs), the hash tells it is the same file
    std::fs::copy(d.join("ex2000.dxf"), &watched).unwrap();
    let s = open("watched.dxf");
    let f = std::fs::OpenOptions::new().write(true).open(&watched).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(120)).unwrap();
    drop(f);
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(st["disk_changed"], json!(true), "{st}");
    assert_eq!(st["source_sha256"], json!(sha(&watched)), "{st}");

    // a save over the source by the session itself is not a change under it, and the source hash stays the first one
    std::fs::copy(d.join("ex2000.dxf"), &watched).unwrap();
    close(s);
    let s = open("watched.dxf");
    let first = ok(json!({"op":"status","session":s}))["source_sha256"].clone();
    add(s, "LINE", "0", json!({"start":[0,0],"end":[10,10]}));
    ok(json!({"op":"save","session":s,"overwrite":true}));
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(st["disk_changed"], json!(false), "{st}");
    assert_eq!(st["source_sha256"], first, "{st}");
    close(s);

    // С26: a model under an open session gives the same signal as a drawing (the 3D viewer watches it the same way)
    let model = d.join("watched.ifc");
    std::fs::copy(d.join("fzk.ifc"), &model).unwrap();
    let first = sha(&model);
    let m = open("watched.ifc");
    let st = ok(json!({"op":"status","session":m}));
    assert_eq!((st["format"].as_str(), st["disk_changed"].as_bool()), (Some("ifc"), Some(false)), "{st}");
    assert_eq!(st["source_sha256"], json!(first), "{st}");
    // a new release of the outside program is written over it: one more line, a newer time
    let mut bytes = std::fs::read(&model).unwrap();
    bytes.extend_from_slice(b"\n");
    std::fs::write(&model, &bytes).unwrap();
    let f = std::fs::OpenOptions::new().write(true).open(&model).unwrap();
    f.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(120)).unwrap();
    drop(f);
    let st = ok(json!({"op":"status","session":m}));
    assert_eq!(st["disk_changed"], json!(true), "{st}");
    assert_eq!(st["source_sha256"], json!(first), "the session still holds what it read: {st}");
    assert_ne!(sha(&model), first, "the file is another one: the viewer offers the new version");
    close(m);

    // a drawing made from nothing has no file
    let n = new_doc();
    let st = ok(json!({"op":"status","session":n}));
    assert_eq!((st["disk_changed"].as_bool(), st["source_sha256"].is_null()), (Some(false), true), "{st}");
    close(n);
}
