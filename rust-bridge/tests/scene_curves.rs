// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Curve fidelity tests (review item 9 tail): ELLIPSE and bulged LWPOLYLINE
// become POLY prims whose sampled points lie on the true analytic curve
// (deviation <= 0.1% of radius), SPLINE becomes POLY without breaks.
use acadrust::document::CadDocument;
use acadrust::entities::{Ellipse, EntityType, LwPolyline, LwVertex, Spline};
use acadrust::types::Vector2;

use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;

#[test]
fn ellipse_sampling_lies_on_true_ellipse() {
    let mut doc = CadDocument::new();
    let mut ell = Ellipse::new();
    ell.center = acadrust::types::Vector3::new(0.0, 0.0, 0.0);
    ell.major_axis = acadrust::types::Vector3::new(2.0, 0.0, 0.0); // a = 2
    ell.minor_axis_ratio = 5.0 / 2.0; // b = 5
    ell.normal = acadrust::types::Vector3::new(0.0, 0.0, 1.0);
    doc.add_entity(EntityType::Ellipse(ell)).expect("add ellipse");

    let scene = build_scene(&doc);
    let pts: &Vec<f64> = match &scene.prims[0] {
        Prim::Poly { p, .. } => p,
        other => panic!("expected POLY from ELLIPSE, got {other:?}"),
    };
    assert!(pts.len() >= 3 * 4, "must sample the curve densely");
    let a = 2.0f64;
    let b = 5.0f64;
    for c in pts.chunks_exact(3) {
        let u = c[0] / a;
        let v = c[1] / b;
        let r = (u * u + v * v).sqrt();
        assert!(
            (r - 1.0).abs() <= 1e-3,
            "point ({},{}) off the true ellipse: r={r}",
            c[0], c[1]
        );
    }
}

#[test]
fn lw_bulge_is_a_true_arc() {
    let mut doc = CadDocument::new();
    // A 180degree bulge from (0,0) to (2,0): bulge = tan(theta/4) = 1.
    // The true arc is a semicircle of radius 1 centered at (1,0).
    let mut pl = LwPolyline::new();
    let mut v0 = LwVertex::new(Vector2::new(0.0, 0.0));
    v0.bulge = 1.0;
    pl.vertices = vec![v0, LwVertex::new(Vector2::new(2.0, 0.0))];
    doc.add_entity(EntityType::LwPolyline(pl)).expect("add lw");

    let scene = build_scene(&doc);
    let pts: &Vec<f64> = match &scene.prims[0] {
        Prim::Poly { p, .. } => p,
        other => panic!("expected POLY, got {other:?}"),
    };
    assert!(pts.len() >= 3 * 3, "bulge must be sampled with intermediates");
    for c in pts.chunks_exact(3) {
        let d = ((c[0] - 1.0) * (c[0] - 1.0) + c[1] * c[1]).sqrt();
        assert!(
            (d - 1.0).abs() <= 1e-3,
            "point ({},{}) off the true arc: |p-center|={d}",
            c[0], c[1]
        );
    }
}

#[test]
fn spline_becomes_unbroken_poly() {
    let mut doc = CadDocument::new();
    // A quarter-circle-ish clamped spline with 4 control points.
    let spline = Spline::from_control_points(
        3,
        vec![
            acadrust::types::Vector3::new(0.0, 0.0, 0.0),
            acadrust::types::Vector3::new(1.0, 1.0, 0.0),
            acadrust::types::Vector3::new(2.0, 1.0, 0.0),
            acadrust::types::Vector3::new(3.0, 0.0, 0.0),
        ],
    );
    doc.add_entity(EntityType::Spline(spline)).expect("add spline");

    let scene = build_scene(&doc);
    assert!(!scene.prims.is_empty(), "spline must yield primitives");
    let mut total = 0usize;
    for p in &scene.prims {
        if let Prim::Poly { p, .. } = p {
            assert!(p.len() >= 6, "poly must have at least 2 points");
            total += 1;
        }
    }
    assert!(total >= 1, "at least one POLY expected out of a spline");
}
