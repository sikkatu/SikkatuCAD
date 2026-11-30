// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Scene color resolution tests (review item 12): ByLayer resolves to the
// layer color on the Rust side; ByBlock/None fall back to white 0xFFFFFF;
// explicit ACI/RGB carry through.
use acadrust::document::CadDocument;
use acadrust::entities::{EntityType, Line};
use acadrust::types::Color;

use cadbridge::scene_emit::build_scene;

fn line_with(color: Color, layer: &str) -> EntityType {
    let mut l = Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0);
    l.common.color = color;
    l.common.layer = layer.to_string();
    EntityType::Line(l)
}

#[test]
fn entity_colors_resolve_per_spec() {
    let mut doc = CadDocument::new();
    // 0: index 1 (red) — explicit ACI.
    doc.add_entity(line_with(Color::Index(1), "0")).unwrap();
    // 1: true RGB 0x010203.
    doc.add_entity(line_with(Color::Rgb { r: 1, g: 2, b: 3 }, "0")).unwrap();
    // 2: ByBlock — must fall back to white.
    doc.add_entity(line_with(Color::ByBlock, "0")).unwrap();
    // 3: None — must fall back to white.
    doc.add_entity(line_with(Color::None, "0")).unwrap();
    // 4: ByLayer on a MISSING layer — must fall back to white (no panic).
    doc.add_entity(line_with(Color::ByLayer, "no_such_layer")).unwrap();

    let scene = build_scene(&doc);
    let cols: Vec<u32> = scene
        .prims
        .iter()
        .map(|p| match p {
            cadbridge::scene::Prim::Line { meta, .. } => meta.col,
            _ => panic!("expected LINE prims"),
        })
        .collect();
    assert_eq!(cols[0], 0xFF0000, "ACI 1 = red");
    assert_eq!(cols[1], 0x010203, "true RGB passes through");
    assert_eq!(cols[2], 0xFFFFFF, "ByBlock falls back to white");
    assert_eq!(cols[3], 0xFFFFFF, "None falls back to white");
    assert_eq!(cols[4], 0xFFFFFF, "ByLayer on missing layer falls back to white");
}

#[test]
fn by_layer_resolves_to_layer_color() {
    let mut doc = CadDocument::new();
    // Give layer L1 an explicit color, then place a ByLayer entity on it.
    let mut layer = acadrust::tables::Layer::new("L1");
    layer.color = Color::Index(1); // red
    doc.layers.add_or_replace(layer);
    doc.add_entity(line_with(Color::ByLayer, "L1")).unwrap();

    let scene = build_scene(&doc);
    let col = match &scene.prims[0] {
        cadbridge::scene::Prim::Line { meta, .. } => meta.col,
        _ => panic!("expected LINE"),
    };
    assert_eq!(col, 0xFF0000, "ByLayer must resolve to the layer's color");
}
