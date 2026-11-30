// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// A1: arcs/circles/text with -Z or tilted normals (fix A1). Hand-computed
// reference values via DXF arbitrary axis WCS = x·Ax + y·Ay + z·N: for N=(1,0,0)
// (x,y,z)->(z,x,y); for N=(0,0,-1) (x,y,z)->(-x,y,-z). Tol 1e-9.
use acadrust::document::CadDocument;
use acadrust::entities::{Arc, Circle, EntityType, Text};
use acadrust::types::Vector3;
use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;

fn c3(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

#[test]
fn arc_neg_z() {
    let mut doc = CadDocument::new();
    let mut arc = Arc::new();
    arc.center = c3([10.0, 0.0, 0.0]);
    arc.radius = 5.0;
    arc.start_angle = 0.0;
    arc.end_angle = std::f64::consts::FRAC_PI_2;
    arc.normal = c3([0.0, 0.0, -1.0]);
    doc.add_entity(EntityType::Arc(arc)).expect("add arc");
    let scene = build_scene(&doc);
    assert_eq!(scene.prims.len(), 1);
    let (c, r, a0, a1) = match &scene.prims[0] {
        Prim::Arc { c, r, a0, a1, .. } => (*c, *r, *a0, *a1),
        other => panic!("expected Prim::Arc, got {other:?}"),
    };
    assert!((c[0] + 10.0).abs() < 1e-9 && c[1].abs() < 1e-9 && c[2].abs() < 1e-9, "c: {c:?}");
    assert!((r - 5.0).abs() < 1e-9);
    assert!((a0 - 90.0).abs() < 1e-9, "a0 {a0}");
    assert!((a1 - 180.0).abs() < 1e-9, "a1 {a1}");
    let p0 = (c[0] + r * a0.to_radians().cos(), c[1] + r * a0.to_radians().sin());
    let p1 = (c[0] + r * a1.to_radians().cos(), c[1] + r * a1.to_radians().sin());
    assert!((p0.0 + 10.0).abs() < 1e-9 && (p0.1 - 5.0).abs() < 1e-9, "p0 {p0:?}");
    assert!((p1.0 + 15.0).abs() < 1e-9 && p1.1.abs() < 1e-9, "p1 {p1:?}");
}

#[test]
fn arc_tilted_x() {
    let mut doc = CadDocument::new();
    let mut arc = Arc::new();
    arc.center = c3([10.0, 0.0, 0.0]);
    arc.radius = 5.0;
    arc.start_angle = 0.0;
    arc.end_angle = std::f64::consts::FRAC_PI_2;
    arc.normal = c3([1.0, 0.0, 0.0]);
    doc.add_entity(EntityType::Arc(arc)).expect("add arc");
    let scene = build_scene(&doc);
    let (p, closed) = match &scene.prims[0] {
        Prim::Poly { p, closed, .. } => (p.clone(), *closed),
        other => panic!("expected Prim::Poly, got {other:?}"),
    };
    assert!(!closed);
    let n = p.len() / 3;
    assert!(n >= 3, "sampled points");
    for xyz in p.chunks_exact(3) {
        assert!(xyz[0].abs() < 1e-9, "x must be 0: {xyz:?}");
        let d = ((xyz[1] - 10.0).powi(2) + xyz[2].powi(2)).sqrt();
        assert!((d - 5.0).abs() < 1e-9, "dist {d}");
    }
    let (f, l) = (p.chunks_exact(3).next().unwrap(), p.chunks_exact(3).last().unwrap());
    assert!((f[1] - 15.0).abs() < 1e-9 && f[2].abs() < 1e-9, "first {f:?}");
    assert!((l[1] - 10.0).abs() < 1e-9 && (l[2] - 5.0).abs() < 1e-9, "last {l:?}");
}

#[test]
fn circle_tilted_x() {
    // Circle center (1,0,0), r=2, normal (1,0,0): OCS pts (1+2cos t, 2sin t, 0)
    // map to (0, 1+2cos t, 2sin t): all x=0, dist 2 from (0,1,0). 72 samples
    // (360/5 steps, closing duplicate dropped by the emitter).
    let mut doc = CadDocument::new();
    let mut c = Circle::new();
    c.center = c3([1.0, 0.0, 0.0]);
    c.radius = 2.0;
    c.normal = c3([1.0, 0.0, 0.0]);
    doc.add_entity(EntityType::Circle(c)).expect("add circle");
    let scene = build_scene(&doc);
    let (p, closed) = match &scene.prims[0] {
        Prim::Poly { p, closed, .. } => (p.clone(), *closed),
        other => panic!("expected Prim::Poly for tilted circle, got {other:?}"),
    };
    assert!(closed);
    assert_eq!(p.len() / 3, 72, "360 deg / 5 deg = 72 samples");
    for xyz in p.chunks_exact(3) {
        assert!(xyz[0].abs() < 1e-9, "x must be 0: {xyz:?}");
        let d = ((xyz[1] - 1.0).powi(2) + xyz[2].powi(2)).sqrt();
        assert!((d - 2.0).abs() < 1e-9, "dist {d}");
    }
}

#[test]
fn text_neg_z() {
    // Text at (1,2,0), rotation 30deg, normal (0,0,-1):
    // point -> (-1,2,0); rot 30 -> mirror t->180-t = 150.
    let mut doc = CadDocument::new();
    let mut t = Text::with_value("abc", c3([1.0, 2.0, 0.0]));
    t.rotation = 30.0f64.to_radians();
    t.normal = c3([0.0, 0.0, -1.0]);
    doc.add_entity(EntityType::Text(t)).expect("add text");
    let scene = build_scene(&doc);
    let (p, rot) = match &scene.prims[0] {
        Prim::Text { p, rot, .. } => (*p, *rot),
        other => panic!("expected Prim::Text, got {other:?}"),
    };
    assert!((p[0] + 1.0).abs() < 1e-9 && (p[1] - 2.0).abs() < 1e-9 && p[2].abs() < 1e-9, "p {p:?}");
    assert!((rot - 150.0).abs() < 1e-9, "rot {rot}");
}