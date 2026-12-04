// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// bounds and source-count checks (review items 13, 14): bounds come from
// the produced primitives; counts are counts of SOURCE entities, not
// primitives; declared_bounds comes from $EXTMIN/$EXTMAX when present.
use acadrust::document::CadDocument;
use acadrust::entities::{EntityType, Insert, Line, LwPolyline, LwVertex};
use acadrust::types::{Handle, Vector2, Vector3};

use cadbridge::scene_emit::build_scene;

fn build_block(doc: &mut CadDocument, name: &str, ents: Vec<EntityType>) {
    let br_handle = doc.allocate_handle();
    let mut br = acadrust::tables::BlockRecord::new(name);
    br.handle = br_handle;
    let mut ents_h = ents;
    for e in &mut ents_h {
        let h = doc.allocate_handle();
        e.common_mut().handle = h;
        e.common_mut().owner_handle = br_handle;
    }
    doc.block_records.add(br).expect("add block");
    for e in ents_h {
        doc.add_entity(e).expect("add block entity");
    }
}

#[test]
fn bounds_and_source_counts() {
    let mut doc = CadDocument::new();
    // 1) plain LINE from (0,0,0) to (1,0,0).
    doc.add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0)))
        .expect("add line");
    // 2) LwPolyline (2 vertices, open) -> 1 POLY on the scene.
    let mut pl = LwPolyline::new();
    pl.vertices = vec![
        LwVertex::new(Vector2::new(0.0, 2.0)),
        LwVertex::new(Vector2::new(3.0, 2.0)),
    ];
    doc.add_entity(EntityType::LwPolyline(pl)).expect("add lw");
    // 3) INSERT of a block with 2 LINEs at (10,5,0): descendants x up to 11.
    build_block(
        &mut doc,
        "B",
        vec![
            EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0)),
            EntityType::Line(Line::from_coords(0.0, 1.0, 0.0, 1.0, 1.0, 0.0)),
        ],
    );
    let mut ins = Insert::new("B", Vector3::new(10.0, 5.0, 0.0));
    ins.common.handle = Handle::new(0x2A);
    doc.add_entity(EntityType::Insert(ins)).expect("add insert");

    let scene = build_scene(&doc);
    // Primitives: 1 (LINE) + 1 (POLY) + 2 (INSERT children) = 4.
    assert_eq!(scene.prims.len(), 4, "4 primitives expected");
    // counts = SOURCE entity counts (spec 5.1: "гистограмма исходных типов").
    assert_eq!(scene.counts.get("LINE").copied().unwrap_or(0), 1);
    assert_eq!(scene.counts.get("LWPOLYLINE").copied().unwrap_or(0), 1);
    assert_eq!(scene.counts.get("INSERT").copied().unwrap_or(0), 1);
    assert_eq!(
        scene.counts.values().sum::<usize>(),
        3,
        "counts must total 3 source entities, not 4 primitives"
    );
    // Bounds from all prims: x in [0,11], y in [0,6] (second block line at
    // y=1 + insert at y=5).
    let b = scene.bounds;
    assert!((b[0] - 0.0).abs() < 1e-6, "min x {b:?}");
    assert!((b[1] - 0.0).abs() < 1e-6, "min y {b:?}");
    assert!((b[3] - 11.0).abs() < 1e-6, "max x {b:?}");
    assert!((b[4] - 6.0).abs() < 1e-6, "max y {b:?}");
    // Nothing set $EXTMIN/$EXTMAX here -> declared_bounds is None, no sentinels leak.
    assert!(scene.declared_bounds.is_none(), "unset extents must not leak as Some");
}

#[test]
fn declared_bounds_from_header_extents() {
    let mut doc = CadDocument::new();
    doc.add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0)))
        .expect("add line");
    doc.header.model_space_extents_min = Vector3::new(-5.0, -4.0, -3.0);
    doc.header.model_space_extents_max = Vector3::new(6.0, 7.0, 8.0);
    let scene = build_scene(&doc);
    assert_eq!(
        scene.declared_bounds,
        Some([-5.0, -4.0, -3.0, 6.0, 7.0, 8.0]),
        "declared_bounds comes from $EXTMIN/$EXTMAX"
    )
}
