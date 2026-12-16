// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// A6: ACIS bodies (3DSOLID/REGION/BODY) render as bbox faces or wireframe
// polym instead of vanishing into unsupported (spec 5.6).
use acadrust::document::CadDocument;
use acadrust::entities::{EntityType, Solid3D};
use acadrust::entities::solid3d::Wire;
use acadrust::io::dxf::DxfReader;
use acadrust::types::Vector3;

use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;

#[test]
fn solids_fixture_gives_bbox_faces_and_warnings() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/dxf_features/3dsolids.dxf");
    let bytes = std::fs::read(&path).unwrap();
    let doc = DxfReader::from_reader(std::io::Cursor::new(bytes)).unwrap().read().unwrap();
    let scene = build_scene(&doc);
    assert_eq!(scene.counts.get("3DSOLID").copied().unwrap_or(0), 4);
    assert!(
        !scene.unsupported.contains_key("3DSOLID"),
        "3DSOLID must leave unsupported: {:?}",
        scene.unsupported
    );
    assert_eq!(scene.prims.len(), 24, "4 bodies x 6 bbox faces");
    for p in &scene.prims {
        match p {
            Prim::Face { fill, meta, .. } => {
                assert!(*fill, "bbox faces are filled");
                assert_eq!(meta.ty, "3DSOLID");
            }
            other => panic!("expected FACE prims, got {other:?}"),
        }
    }
    // Boxes 10x10x10 at x = 0, 20, 40, 60 for handles 99, A2, A5, A6.
    let mut by_handle = std::collections::HashMap::new();
    for p in &scene.prims {
        if let Prim::Face { p: pts, meta, .. } = p {
            let e = by_handle
                .entry(meta.h.clone())
                .or_insert([f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN]);
            for c in pts.chunks_exact(3) {
                for k in 0..3 {
                    e[k] = e[k].min(c[k]);
                    e[k + 3] = e[k + 3].max(c[k]);
                }
            }
        }
    }
    for (i, handle) in ["99", "A2", "A5", "A6"].iter().enumerate() {
        let b = by_handle.get(*handle).unwrap_or_else(|| panic!("missing handle {handle}"));
        let x = (i as f64) * 20.0;
        assert!((b[0] - x).abs() < 1e-6, "handle {handle} minx {b:?}");
        assert!((b[1] - 0.0).abs() < 1e-6 && (b[2] - 0.0).abs() < 1e-6, "{handle} {b:?}");
        assert!((b[3] - (x + 10.0)).abs() < 1e-6, "handle {handle} maxx {b:?}");
        assert!((b[4] - 10.0).abs() < 1e-6 && (b[5] - 10.0).abs() < 1e-6, "{handle} {b:?}");
    }
    // 4 warnings, one per body handle, type solid3d_not_meshed.
    assert_eq!(scene.warnings.len(), 4);
    let mut warns: Vec<String> = scene
        .warnings
        .iter()
        .map(|w| w["handle"].as_str().unwrap().to_string())
        .collect();
    warns.sort();
    assert_eq!(warns, vec!["99", "A2", "A5", "A6"]);
    for w in &scene.warnings {
        assert_eq!(w["type"], serde_json::json!("solid3d_not_meshed"));
    }
}

#[test]
// the body is made field by field, as a reader of a file fills it
#[allow(clippy::field_reassign_with_default)]
fn solid_with_wires_gives_poly_not_box() {
    let mut body = Solid3D::default();
    body.common.handle = acadrust::types::Handle::new(0x77);
    let mut wire = Wire::default();
    wire.points = vec![
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(1.0, 1.0, 0.0),
    ];
    body.wires.push(wire);
    let mut doc = CadDocument::new();
    doc.add_entity(EntityType::Solid3D(body)).expect("add solid3d");
    let scene = build_scene(&doc);
    assert_eq!(scene.prims.len(), 1);
    match &scene.prims[0] {
        Prim::Poly { p, closed, meta } => {
            assert_eq!(p.len(), 9, "three open wire points");
            assert!(!closed);
            assert_eq!(meta.ty, "3DSOLID");
        }
        other => panic!("expected one open POLY from the wire, got {other:?}"),
    }
}