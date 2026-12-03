// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The hand-written GLB writer (supreme spec 6.5) on tiny hand-made inputs, so
// a failure points at glb.rs and not at a model.
use cadbridge::glb::{build_glb, parse_glb, GlbNode};
use serde_json::json;

const IDENTITY: [f64; 16] = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0,
];

const TRI: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

fn node<'a>(name: &str, pos: &'a [f32], idx: &'a [u32], rgba: Option<[f32; 4]>) -> GlbNode<'a> {
    GlbNode {
        name: name.into(),
        extras: json!({"id": 1, "class": "IfcWall", "name": "w", "storey": null}),
        matrix: IDENTITY,
        positions: pos,
        indices: idx,
        rgba,
    }
}

#[test]
fn one_triangle_is_a_valid_glb() {
    let nodes = [node("2jTRqchjf7oB0yhQ6462T0", &TRI, &[0, 1, 2], None)];
    let out = build_glb(&nodes, true);
    assert_eq!((out.nodes, out.skipped), (1, 0));
    assert_eq!(out.bytes.len() % 4, 0, "GLB chunks are 4-byte aligned");
    let (doc, bin) = parse_glb(&out.bytes).expect("parse");
    assert_eq!(bin.len(), 36 + 12, "3 vertices x 3 floats + 3 indices");
    assert_eq!(doc["asset"]["extras"]["up"], "z");
    assert_eq!(doc["nodes"][0]["name"], "2jTRqchjf7oB0yhQ6462T0");
    assert_eq!(doc["nodes"][0]["extras"]["class"], "IfcWall");
    assert_eq!(doc["accessors"][0]["min"], json!([0.0, 0.0, 0.0]));
    assert_eq!(doc["accessors"][0]["max"], json!([1.0, 1.0, 0.0]));
    assert_eq!(doc["accessors"][1]["count"], 3);
    // Default material is grey and double sided.
    let m = &doc["materials"][0];
    assert_eq!(m["doubleSided"], true);
    assert_eq!(m["alphaMode"], "OPAQUE");
    let c = m["pbrMetallicRoughness"]["baseColorFactor"].as_array().unwrap();
    assert!((c[0].as_f64().unwrap() - 0.72).abs() < 0.01);
}

#[test]
fn y_up_adds_the_rotating_root_node() {
    let nodes = [node("a", &TRI, &[0, 1, 2], None), node("b", &TRI, &[0, 1, 2], None)];
    let (doc, _) = parse_glb(&build_glb(&nodes, false).bytes).unwrap();
    assert_eq!(doc["asset"]["extras"]["up"], "y");
    let all = doc["nodes"].as_array().unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(doc["scenes"][0]["nodes"], json!([2]));
    assert_eq!(all[2]["children"], json!([0, 1]));
    let q = all[2]["rotation"].as_array().unwrap();
    assert!((q[0].as_f64().unwrap() + std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    assert!((q[3].as_f64().unwrap() - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
}

#[test]
fn equal_colours_share_a_material_and_transparency_blends() {
    let red = Some([1.0, 0.0, 0.0, 1.0]);
    let glass = Some([0.6, 0.8, 1.0, 0.4]);
    let nodes = [
        node("a", &TRI, &[0, 1, 2], red),
        node("b", &TRI, &[0, 1, 2], red),
        node("c", &TRI, &[0, 1, 2], glass),
    ];
    let (doc, _) = parse_glb(&build_glb(&nodes, true).bytes).unwrap();
    assert_eq!(doc["materials"].as_array().unwrap().len(), 2);
    assert_eq!(doc["materials"][1]["alphaMode"], "BLEND");
    let used = |i: usize| doc["meshes"][i]["primitives"][0]["material"].as_u64().unwrap();
    assert_eq!(used(0), used(1));
    assert_ne!(used(0), used(2));
}

#[test]
fn unusable_nodes_are_skipped_and_counted() {
    let nodes = [
        node("fine", &TRI, &[0, 1, 2], None),
        node("index past the end", &TRI, &[0, 1, 3], None),
        node("no triangles", &TRI, &[], None),
        node("half a triangle", &TRI, &[0, 1], None),
        node("no vertices", &[], &[0, 1, 2], None),
    ];
    let out = build_glb(&nodes, true);
    assert_eq!((out.nodes, out.skipped), (1, 4));
    let (doc, _) = parse_glb(&out.bytes).unwrap();
    assert_eq!(doc["nodes"].as_array().unwrap().len(), 1);
}

#[test]
fn an_empty_scene_is_still_a_valid_glb_without_a_bin_chunk() {
    let out = build_glb(&[], false);
    assert_eq!((out.nodes, out.skipped), (0, 0));
    let (doc, bin) = parse_glb(&out.bytes).expect("an empty GLB parses");
    assert!(bin.is_empty());
    assert!(doc.get("buffers").is_none() && doc.get("meshes").is_none());
}

#[test]
fn parse_glb_rejects_damaged_files() {
    let good = build_glb(&[node("a", &TRI, &[0, 1, 2], None)], true).bytes;
    assert!(parse_glb(&good[..10]).is_err(), "too short");
    let mut bad = good.clone();
    bad[0] = b'X';
    assert!(parse_glb(&bad).is_err(), "magic");
    let mut bad = good.clone();
    bad[4] = 1;
    assert!(parse_glb(&bad).is_err(), "version");
    let mut bad = good.clone();
    bad.pop();
    assert!(parse_glb(&bad).is_err(), "length field no longer matches");
    let mut bad = good.clone();
    bad.extend_from_slice(&[0, 0, 0, 0]);
    assert!(parse_glb(&bad).is_err(), "length field no longer matches (extra bytes)");
}

#[test]
fn non_finite_matrix_values_do_not_poison_the_json() {
    let mut n = node("a", &TRI, &[0, 1, 2], None);
    n.matrix[12] = f64::NAN;
    n.matrix[13] = f64::INFINITY;
    let (doc, _) = parse_glb(&build_glb(&[n], true).bytes).expect("JSON stays parseable");
    assert_eq!(doc["nodes"][0]["matrix"][12], 0.0);
    assert_eq!(doc["nodes"][0]["matrix"][13], 0.0);
}
