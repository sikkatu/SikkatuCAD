// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Bodies of a drawing (3DSOLID/REGION/BODY/SURFACE): a surface for 3D and edges for the flat sheet, or a word that the
// body is not shown.
use acadrust::document::CadDocument;
use acadrust::entities::acis::primitives::{build_box, build_cone, build_cylinder, build_sphere, build_torus};
use acadrust::entities::acis::SatDocument;
use acadrust::entities::solid3d::{AcisData, Wire};
use acadrust::entities::{EntityType, Solid3D};
use acadrust::io::dxf::DxfReader;
use acadrust::types::Vector3;

use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;

/// The volume inside the triangles of a scene.
fn volume(prims: &[Prim]) -> f64 {
    let mut sum = 0.0;
    for p in prims {
        let Prim::Mesh { p, idx, .. } = p else { continue };
        let at = |i: u32| Vector3::new(p[i as usize * 3], p[i as usize * 3 + 1], p[i as usize * 3 + 2]);
        for t in idx.chunks_exact(3) {
            sum += at(t[0]).dot(&at(t[1]).cross(&at(t[2]))) / 6.0;
        }
    }
    sum.abs()
}

fn bounds(prims: &[Prim]) -> [f64; 6] {
    let mut b = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    for p in prims {
        let (Prim::Mesh { p, .. } | Prim::Poly { p, .. }) = p else { continue };
        for c in p.chunks_exact(3) {
            for k in 0..3 {
                b[k] = b[k].min(c[k]);
                b[k + 3] = b[k + 3].max(c[k]);
            }
        }
    }
    b
}

// the body is made field by field, as a reader of a file fills it
#[allow(clippy::field_reassign_with_default)]
fn drawing(bodies: &[SatDocument]) -> cadbridge::scene::Scene {
    let mut doc = CadDocument::new();
    for b in bodies {
        let mut body = Solid3D::default();
        body.acis_data = AcisData::from_sat_document(b);
        doc.add_entity(EntityType::Solid3D(body)).expect("add solid3d");
    }
    build_scene(&doc)
}

#[test]
fn solids_of_a_file_are_surfaces_with_edges() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/dxf_features/3dsolids.dxf");
    let bytes = std::fs::read(&path).unwrap();
    let doc = DxfReader::from_reader(std::io::Cursor::new(bytes)).unwrap().read().unwrap();
    let scene = build_scene(&doc);
    assert_eq!(scene.counts.get("3DSOLID").copied().unwrap_or(0), 4);
    assert!(!scene.unsupported.contains_key("3DSOLID"), "{:?}", scene.unsupported);
    assert!(scene.warnings.is_empty(), "{:?}", scene.warnings);
    // Boxes of 10 at x = 0, 20, 40, 60, and what is cut out of each: a corner of 5; a pyramid on a square of 13/3, 91/15 deep;
    // a quarter of a cylinder of radius 5, 5 deep; a quarter of a ring of the radii 5 and 2 about the upright edge.
    let pi = std::f64::consts::PI;
    let cut = [125.0, (13.0_f64 / 3.0).powi(2) * 91.0 / 45.0, pi * 25.0 / 4.0 * 5.0, 2.0 * pi * pi * 5.0 * 4.0 / 4.0];
    for (i, (handle, cut)) in ["99", "A2", "A5", "A6"].iter().zip(cut).enumerate() {
        let own: Vec<Prim> = scene.prims.iter().filter(|p| matches!(p, Prim::Mesh { meta, .. } | Prim::Poly { meta, .. } if meta.h == *handle)).cloned().collect();
        let x = i as f64 * 20.0;
        for (a, b) in bounds(&own).iter().zip([x, 0.0, 0.0, x + 10.0, 10.0, 10.0]) {
            assert!((a - b).abs() < 1e-6, "{handle}: {:?}", bounds(&own));
        }
        let missing = 1000.0 - volume(&own);
        assert!((missing / cut - 1.0).abs() < if i < 2 { 1e-9 } else { 0.01 }, "{handle}: {missing} is cut out, not {cut}");
    }
}

/// A cylinder was a line, a cone a flat quadrangle, a sphere and a torus points in the origin: only the points of the
/// body were looked at, and round bodies have next to none.
#[test]
fn round_bodies_stand_where_they_are_with_the_volume_they_have() {
    let pi = std::f64::consts::PI;
    let of: [(&str, SatDocument, f64, [f64; 6]); 5] = [
        ("box", build_box([0.0, 0.0, 0.5], 1.0, 1.0, 1.0), 1.0, [-0.5, -0.5, 0.0, 0.5, 0.5, 1.0]),
        ("cylinder", build_cylinder([3.0, 0.0, 0.0], 0.5, 2.0), pi * 0.25 * 2.0, [2.5, -0.5, 0.0, 3.5, 0.5, 2.0]),
        ("cone", build_cone([4.5, 0.0, 0.0], 0.5, 1.5), pi * 0.25 * 1.5 / 3.0, [4.0, -0.5, 0.0, 5.0, 0.5, 1.5]),
        ("sphere", build_sphere([6.0, 0.0, 0.5], 0.5), 4.0 / 3.0 * pi * 0.125, [5.5, -0.5, 0.0, 6.5, 0.5, 1.0]),
        ("torus", build_torus([8.5, 0.0, 0.5], 0.8, 0.2), 2.0 * pi * pi * 0.8 * 0.04, [7.5, -1.0, 0.3, 9.5, 1.0, 0.7]),
    ];
    for (name, body, right, place) in &of {
        let scene = drawing(std::slice::from_ref(body));
        let got = volume(&scene.prims);
        assert!((0.98..=1.0 + 1e-9).contains(&(got / right)), "{name}: {got} of {right}");
        let b = bounds(&scene.prims);
        assert!(b.iter().zip(place).all(|(a, b)| (a - b).abs() < 0.01), "{name}: {b:?}, not {place:?}");
        assert!(scene.prims.iter().any(|p| matches!(p, Prim::Poly { .. })), "{name}: nothing for the flat sheet");
        assert!(scene.unsupported.is_empty(), "{name}: {:?}", scene.unsupported);
        // and the frame of the view holds it
        let seen = scene.bounds;
        assert!((seen[0] - place[0]).abs() < 0.01 && (seen[3] - place[3]).abs() < 0.01, "{name}: {seen:?}");
    }
}

/// A body is drawn whole or not at all, and then it is told of.
#[test]
fn a_body_that_cannot_be_made_is_told_of_and_not_drawn_in_part() {
    let mut body = build_cylinder([0.0; 3], 1.0, 2.0);
    // the side of the cylinder stands on a surface that nobody knows
    let side = body.records.iter_mut().find(|r| r.entity_type.starts_with("cone")).expect("the side");
    side.entity_type = "unheard-surface".into();
    let scene = drawing(&[body]);
    assert!(scene.prims.is_empty(), "{:?}", scene.prims.len());
    assert_eq!(scene.unsupported.get("3DSOLID"), Some(&1), "{:?}", scene.unsupported);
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
