// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage С30: paper layouts. The sheet `A3` of the S-DXF probe of Sikkatu (`tests/fixtures/sikkatu-s-dxf-probe.dxf`,
//! a viewport at 1:50 onto the model frame) is drawn as AutoCAD draws it, and a viewport cuts the model at its frame
//! and leaves out its frozen layers.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use acadrust::entities::{EntityType, Line, Viewport};
use acadrust::types::Vector3;
use acadrust::CadDocument;
use cadbridge::api_global::{call, set_dir};
use cadbridge::layout::layout_scene;
use cadbridge::scene::Prim;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-layouts-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    std::fs::copy(here.join("fixtures/sikkatu-s-dxf-probe.dxf"), d.join("probe.dxf")).unwrap();
    for f in ["example_2000.dxf", "example_2018.dwg"] {
        let src = here.join("data/roundtrip").join(f);
        if src.exists() {
            std::fs::copy(src, d.join(f)).unwrap();
        }
    }
    call(r#"{"op":"close_all"}"#, false);
    guard
}

fn ok(req: Value) -> Value {
    let (s, b) = call(&req.to_string(), true);
    let v: Value = serde_json::from_str(&b).unwrap();
    assert_eq!(s, 200, "{req} -> {v}");
    v["data"].clone()
}

#[test]
fn the_a3_sheet_of_the_probe_shows_the_plan_at_one_to_fifty() {
    let _g = setup();
    let l = ok(json!({"op":"layouts","file":"probe.dxf"}));
    let a3 = l["layouts"].as_array().unwrap().iter().find(|x| x["name"] == "A3").cloned().unwrap();
    assert_eq!(a3["viewports"].as_array().unwrap().len(), 1, "{a3}");
    assert!((a3["viewports"][0]["scale"].as_f64().unwrap() - 50.0).abs() < 1e-9, "{a3}");

    let sc = ok(json!({"op":"scene","file":"probe.dxf","layout":"A3"}));
    assert_eq!(sc["layout"], "A3");
    let prims = sc["prims"].as_array().unwrap();
    // the frame of the model, 21 000 × 14 850 mm, is the sheet: 420 × 297 mm
    let b = sc["bounds"].as_array().unwrap();
    let (x0, y0, x1, y1) = (b[0].as_f64().unwrap(), b[1].as_f64().unwrap(), b[3].as_f64().unwrap(), b[4].as_f64().unwrap());
    assert!(x0.abs() < 0.5 && y0.abs() < 0.5 && (x1 - 420.0).abs() < 0.5 && (y1 - 297.0).abs() < 0.5, "{b:?}");
    // the dimension of 6000 mm is 120 mm of paper
    let dim_line = prims.iter().any(|p| {
        p["l"] == "DIM" && p["k"] == "LINE" && {
            let q: Vec<f64> = p["p"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            ((q[3] - q[0]).hypot(q[4] - q[1]) - 120.0).abs() < 0.5 && (q[0].min(q[3]) - 50.0).abs() < 0.5
        }
    });
    assert!(dim_line, "a dimension line of 120 mm from x = 50 mm on the sheet");
    // the line of paper text is the sheet's own; the texts of the model are 50 times smaller
    let own: Vec<&str> = sc["paper_handles"].as_array().unwrap().iter().filter_map(|x| x.as_str()).collect();
    let paper_text = prims.iter().find(|p| p["k"] == "TEXT" && own.contains(&p["h"].as_str().unwrap_or(""))).unwrap();
    assert!((paper_text["ht"].as_f64().unwrap() - 3.5).abs() < 1e-6, "{paper_text}");
    let model = ok(json!({"op":"scene","file":"probe.dxf"}));
    let title_model = model["prims"].as_array().unwrap().iter().find(|p| p["k"] == "TEXT" && p["l"] == "TITLE").unwrap().clone();
    let title_sheet = prims.iter().find(|p| p["k"] == "TEXT" && p["h"] == title_model["h"]).unwrap();
    assert!((title_sheet["ht"].as_f64().unwrap() * 50.0 - title_model["ht"].as_f64().unwrap()).abs() < 1e-6);
    // an unknown sheet is named with those there are
    let (s, body) = call(&json!({"op":"scene","file":"probe.dxf","layout":"A1"}).to_string(), true);
    assert_ne!(s, 200);
    assert!(body.contains("A3"), "{body}");
}

#[test]
fn the_sheets_of_the_samples_are_listed_and_drawn() {
    let _g = setup();
    for f in ["example_2000.dxf", "example_2018.dwg"] {
        if !DIR.get().unwrap().join(f).exists() {
            continue;
        }
        let l = ok(json!({"op":"layouts","file":f}));
        let list = l["layouts"].as_array().unwrap();
        assert!(list.len() >= 2, "{f}: {l}");
        for one in list {
            let sc = ok(json!({"op":"scene","file":f,"layout":one["name"]}));
            let vps = one["viewports"].as_array().unwrap().len();
            if vps > 0 {
                assert!(sc["prims"].as_array().unwrap().len() > vps, "{f} {}: the model shows through", one["name"]);
                // nothing of the model leaves the frames of the viewports and the sheet
                let b = sc["bounds"].as_array().unwrap();
                assert!(b[3].as_f64().unwrap() - b[0].as_f64().unwrap() < 2000.0, "{f}: {b:?}");
            }
        }
    }
}

#[test]
fn a_viewport_cuts_the_model_at_its_frame_and_leaves_out_its_frozen_layers() {
    let mut doc = CadDocument::new();
    let mut hidden = acadrust::tables::Layer::new("HIDDEN");
    hidden.handle = acadrust::types::Handle::from(0xABCDEu64);
    doc.layers.add(hidden).unwrap();
    let mut a = Line::from_points(Vector3::new(-1000.0, 500.0, 0.0), Vector3::new(3000.0, 500.0, 0.0));
    a.common.layer = "0".into();
    doc.add_entity(EntityType::Line(a)).unwrap();
    let mut b = Line::from_points(Vector3::new(0.0, 200.0, 0.0), Vector3::new(1000.0, 200.0, 0.0));
    b.common.layer = "HIDDEN".into();
    doc.add_entity(EntityType::Line(b)).unwrap();
    doc.add_layout("Sheet").unwrap();
    // a viewport 100 × 50 mm at (60, 40) onto the model around (500, 500), at 1:10
    let mut vp = Viewport::with_size(Vector3::new(60.0, 40.0, 0.0), 100.0, 50.0);
    vp.id = 2;
    vp.view_target = Vector3::new(500.0, 500.0, 0.0);
    vp.set_scale(0.1);
    vp.frozen_layers = vec![doc.layers.get("HIDDEN").unwrap().handle];
    doc.add_entity_to_layout(EntityType::Viewport(Box::new(vp)), "Sheet").unwrap();

    let (sc, own) = layout_scene(&doc, "Sheet").unwrap();
    assert!(own.is_empty());
    let lines: Vec<[f64; 6]> = sc.prims.iter().filter_map(|p| if let Prim::Line { p, .. } = p { Some(*p) } else { None }).collect();
    assert_eq!(lines.len(), 1, "the frozen layer stays out: {lines:?}");
    // the line of 4 m at 1:10 would be 400 mm long: the frame of 100 mm cuts it, at y = 40 (the middle)
    let l = lines[0];
    assert!((l[0] - 10.0).abs() < 1e-9 && (l[3] - 110.0).abs() < 1e-9 && (l[1] - 40.0).abs() < 1e-9, "{l:?}");
    // the frame of the viewport is drawn
    assert!(sc.prims.iter().any(|p| matches!(p, Prim::Poly { closed: true, meta, .. } if meta.ty == "VIEWPORT")));
}
