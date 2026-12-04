// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// DIMENSION handling (review item 9 tail + item 11): the ready anonymous
// block (Dimension.base().block_name) is emitted FIRST — not exploded when
// non-empty — and every nested primitive carries the dimension's handle so
// tapping any fragment selects the whole dimension.
use acadrust::document::CadDocument;
use acadrust::entities::{Dimension, DimensionBase, DimensionLinear, DimensionType, EntityType, Line};
use acadrust::types::{Handle, Vector3};

use cadbridge::scene::Prim;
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

fn dimension_with_block(block_name: &str, handle: u64) -> EntityType {
    let mut base = DimensionBase::new(DimensionType::Linear);
    base.block_name = block_name.to_string();
    let mut dl = DimensionLinear {
        base,
        first_point: Vector3::new(0.0, 0.0, 0.0),
        second_point: Vector3::new(10.0, 0.0, 0.0),
        definition_point: Vector3::new(0.0, 5.0, 0.0),
        rotation: 0.0,
        ext_line_rotation: 0.0,
    };
    dl.base.common.handle = Handle::new(handle);
    EntityType::Dimension(Dimension::Linear(dl))
}

#[test]
fn dim_anonymous_block_is_used_first() {
    let mut doc = CadDocument::new();
    // Anonymous *D12 with exactly 2 unique-content lines: block-first order
    // means the scene must show exactly these 2 prims (exploding the
    // dimension would have produced its own arrows/text/dim-line instead).
    build_block(
        &mut doc,
        "*D12",
        vec![
            EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 0.0, 10.0, 0.0)),
            EntityType::Line(Line::from_coords(1.0, 0.0, 0.0, 1.0, 10.0, 0.0)),
        ],
    );
    doc.add_entity(dimension_with_block("*D12", 0xD)).expect("add dim");

    let scene = build_scene(&doc);
    assert_eq!(scene.prims.len(), 2, "block-first: exactly the 2 block lines");
    for p in &scene.prims {
        let meta = match p {
            Prim::Line { meta, .. } => meta.clone(),
                                                                            

            _ => panic!("expected LINE from the anonymous block, got {p:?}"),
        };
        assert_eq!(
            meta.h, "D",
            "every DIMENSION descendant shares the dimension handle"
        );
    }
}

#[test]
fn dim_handle_shared_even_without_anonymous_block() {
    let mut doc = CadDocument::new();
    // No block named *D0 -> fallback to EntityType::explode() must still
    // stamp every produced primitive with the dimension's handle.
    doc.add_entity(dimension_with_block("*missing", 0xE)).expect("add dim");
    let scene = build_scene(&doc);
    // Not asserting exact prim count here (autoCAD answers vary); just that
    // every primitive, whatever it is, carries handle E.
    for p in &scene.prims {
        let meta = match p {
            Prim::Line { meta, .. } | Prim::Poly { meta, .. } => meta,
            Prim::Circle { meta, .. } | Prim::Arc { meta, .. } => meta,
            Prim::Text { meta, .. } | Prim::Point { meta, .. } | Prim::Face { meta, .. } => meta,
        };
        assert_eq!(
            meta.h, "E",
            "explode() fallback must still stamp the dimension handle"
        );
    }
}

#[test]
fn defpoints_in_dimension_block_are_skipped() {
    // A5: a POINT on layer Defpoints inside an anonymous *D block is a
    // definition point — it must not reach the scene; the LINE stays.
    let mut doc = CadDocument::new();
    let mut pt = acadrust::entities::Point::new();
    pt.common.layer = "Defpoints".to_string();
    build_block(
        &mut doc,
        "*D20",
        vec![
            EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 0.0, 10.0, 0.0)),
            EntityType::Point(pt),
        ],
    );
    doc.add_entity(dimension_with_block("*D20", 0xF)).expect("add dim");
    let scene = build_scene(&doc);
    assert_eq!(scene.prims.len(), 1, "Defpoints POINT must be skipped");
    assert!(matches!(scene.prims[0], Prim::Line { .. }), "remaining prim is the LINE");
}
