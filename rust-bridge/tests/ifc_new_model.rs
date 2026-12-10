// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// A new model as the app makes it ("New 3D model (IFC)"): `new_ifc`, saved, opened again, shown in the 3D viewer.
// It has storeys and no element yet. What the viewer gets for it must let the user start: an empty mesh centred at
// the origin (the camera frames a plot around 0, 0, 0), the storeys for the level of the first element, and an edit
// session that takes the first wall. No sample files are needed.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, call_bytes, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-newmodel-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    (guard, dir.clone())
}

fn ok(req: Value) -> Value {
    let (s, b) = call(&req.to_string(), true);
    let v: Value = serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}"));
    assert_eq!(s, 200, "{req} -> {v}");
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

/// The element count and the centre in the header of the mesh buffers the viewer reads.
fn mesh_header(session: u64) -> (i32, [f64; 3]) {
    let b = call_bytes(
        &json!({"op":"mesh_buffers","session":session}).to_string(),
        true,
    );
    assert!(b.len() >= 48, "mesh buffers too short: {} bytes", b.len());
    let i = |o: usize| i32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let f = |o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    (i(8), [f(24), f(32), f(40)])
}

/// The model the app makes: two storeys, saved to a file and opened from it as the viewer does.
fn new_model_opened(dir: &Path, file: &str) -> u64 {
    let made = ok(json!({"op":"new_ifc","name":"House","units":"m",
        "storeys":[{"name":"Level 1","elevation":0},{"name":"Level 2","elevation":3}]}));
    let s = made["session"].as_u64().unwrap();
    let path = dir.join(file);
    ok(json!({"op":"save","session":s,"path":path.to_str().unwrap(),"overwrite":true}));
    ok(json!({"op":"open","path":path.to_str().unwrap()}))["session"]
        .as_u64()
        .unwrap()
}

#[test]
fn a_new_model_is_empty_centred_at_the_origin_and_has_its_storeys() {
    let (_g, dir) = setup();
    let s = new_model_opened(&dir, "empty.ifc");

    let meta = ok(json!({"op":"mesh_buffers","session":s}));
    assert_eq!(meta["kind"], "ifc", "{meta}");
    assert_eq!(meta["elements"], 0, "{meta}");
    assert_eq!(meta["centre"], json!([0.0, 0.0, 0.0]), "{meta}");
    assert_eq!(mesh_header(s), (0, [0.0, 0.0, 0.0]));

    // nothing failed to mesh: the viewer tells "empty, add the first element", not "broken model"
    let rep = ok(json!({"op":"mesh_report","session":s}));
    assert_eq!(rep["totals"]["products"], 0, "{rep}");
    assert_eq!(rep["totals"]["failed"], 0, "{rep}");

    let st = ok(json!({"op":"storeys","session":s}));
    let text = st.to_string();
    assert!(text.contains("Level 1") && text.contains("Level 2"), "{st}");
}

#[test]
fn the_first_wall_goes_into_an_empty_model() {
    let (_g, dir) = setup();
    let s = new_model_opened(&dir, "first-wall.ifc");

    let e = ok(json!({"op":"edit","session":s,"action":"add_wall",
        "params":{"start":[0,0],"end":[5,0],"thickness":0.3,"height":3}}));
    assert_eq!(e["validate"]["new_errors"], 0, "{e}");

    let (elements, centre) = mesh_header(s);
    assert_eq!(elements, 1);
    for (got, want) in centre.iter().zip([2.5, 0.0, 1.5]) {
        assert!((got - want).abs() < 1e-6, "centre {centre:?}");
    }
}
