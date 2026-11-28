// Scene emission OCS -> WCS tests (review item 1): entities whose store
// coordinates live in OCS (Circle, Arc, Point, Text, MText, Solid,
// LwPolyline) must come out into the scene in WCS, computed with the DXF
// arbitrary-axis algorithm.
use acadrust::document::CadDocument;
use acadrust::entities::{Circle, EntityType, Point, Text};
use acadrust::types::Vector3;

use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;

fn c3(p: [f64; 3]) -> Vector3 {
    Vector3::new(p[0], p[1], p[2])
}

#[test]
fn circle_center_wcs_rotates_with_non_z_normal() {
    let mut doc = CadDocument::new();
    // Normal = +X: arbitrary axis -> ax = cross(Z, X) = Y,
    // ay = cross(X, Y) = Z. So OCS (1,0,0) -> Y direction = (0,1,0).
    let mut c = Circle::new();
    c.center = c3([1.0, 0.0, 0.0]);
    c.radius = 2.0;
    c.normal = c3([1.0, 0.0, 0.0]);
    doc.add_entity(EntityType::Circle(c)).expect("add circle");
    let scene = build_scene(&doc);
    assert_eq!(scene.prims.len(), 1);
    if let Prim::Circle { c, r, .. } = &scene.prims[0] {
        assert_eq!(*r, 2.0);
        assert!((c[0] - 0.0).abs() < 1e-9, "x: {:?}", c[0]);
        assert!((c[1] - 1.0).abs() < 1e-9, "y: {:?}", c[1]);
        assert!((c[2] - 0.0).abs() < 1e-9, "z: {:?}", c[2]);
    } else {
        panic!("expected a CIRCLE prim");
    }
}

#[test]
fn point_wcs_negative_z_normal_inverts_x() {
    let mut doc = CadDocument::new();
    // Normal = -Z: arbitrary axis -> |x|,|y| < 1/64, so ax = cross(Y, -Z) = -X,
    // ay = cross(-Z, -X) = ... : every OCS x flips sign relative to +Z case.
    let mut p = Point::new();
    p.location = c3([1.0, 2.0, 3.0]);
    p.normal = c3([0.0, 0.0, -1.0]);
    doc.add_entity(EntityType::Point(p)).expect("add point");
    let scene = build_scene(&doc);
    if let Prim::Point { p, .. } = &scene.prims[0] {
        assert!((p[0] - (-1.0)).abs() < 1e-9, "x: {:?}", p[0]);
        assert!((p[1] - 2.0).abs() < 1e-9, "y: {:?}", p[1]);
        assert!((p[2] + 3.0).abs() < 1e-9, "z: {:?}", p[2]);
    } else {
        panic!("expected a POINT prim");
    }
}

#[test]
fn default_z_normal_leaves_circle_center_untouched() {
    let mut doc = CadDocument::new();
    let mut c = Circle::new();
    c.center = c3([1.0, 2.0, 3.0]);
    c.radius = 0.5;
    c.normal = c3([0.0, 0.0, 1.0]);
    doc.add_entity(EntityType::Circle(c)).expect("add circle");
    let scene = build_scene(&doc);
    if let Prim::Circle { c, .. } = &scene.prims[0] {
        assert!((c[0] - 1.0).abs() < 1e-9 && (c[1] - 2.0).abs() < 1e-9 && (c[2] - 3.0).abs() < 1e-9,
            "WCS point must be unchanged for default normal: {c:?}");
    } else {
        panic!("expected a CIRCLE prim");
    }
}

#[test]
fn text_insert_point_wcs_with_tilted_normal() {
    let mut doc = CadDocument::new();
    let mut t = Text::with_value("abc", c3([1.0, 0.0, 0.0]));
    t.normal = c3([1.0, 0.0, 0.0]);
    doc.add_entity(EntityType::Text(t)).expect("add text");
    let scene = build_scene(&doc);
    if let Prim::Text { p, .. } = &scene.prims[0] {
        assert!((p[0] - 0.0).abs() < 1e-9 && (p[1] - 1.0).abs() < 1e-9 && (p[2] - 0.0).abs() < 1e-9,
            "OCS (1,0,0) with +X normal should land on +Y: {p:?}");
    } else {
        panic!("expected a TEXT prim");
    }
}
