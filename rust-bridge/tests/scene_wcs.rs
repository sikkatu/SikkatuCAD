// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Scene emission OCS -> WCS tests (review item 1): entities whose store
// coordinates live in OCS (Circle, Arc, Text, MText, Solid,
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
fn a_point_is_in_wcs_whatever_its_normal() {
    let mut doc = CadDocument::new();
    // DXF reference, POINT: "10 Point location (in WCS)". The extrusion is the direction of the thickness only.
    let mut p = Point::new();
    p.location = c3([1.0, 2.0, 3.0]);
    p.normal = c3([0.0, 0.0, -1.0]);
    doc.add_entity(EntityType::Point(p)).expect("add point");
    let scene = build_scene(&doc);
    if let Prim::Point { p, .. } = &scene.prims[0] {
        assert_eq!(*p, [1.0, 2.0, 3.0]);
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
