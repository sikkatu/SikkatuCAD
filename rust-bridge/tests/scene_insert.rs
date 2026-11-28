// INSERT/DIMENSION identity + recursion guard tests (review items 2, 3, 5):
// descendant handles '<INSERT>/<CHILD>', cycle detection by block path,
// and the global 2,000,000 primitive cap.
use acadrust::document::CadDocument;
use acadrust::entities::{EntityType, Insert, Line};
use acadrust::types::{Handle, Vector3};

use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;

/// Register a block named `name` containing `ents`.
fn build_block(doc: &mut CadDocument, name: &str, ents: Vec<EntityType>) {
    let br_handle = doc.allocate_handle();
    let be = doc.allocate_handle();
    let en = doc.allocate_handle();
    let mut br = acadrust::tables::BlockRecord::new(name);
    br.handle = br_handle;
    br.block_entity_handle = be;
    br.block_end_handle = en;
    let mut ents_h: Vec<EntityType> = ents;
    for e in &mut ents_h {
        let h = doc.allocate_handle();
        e.common_mut().handle = h;
        // `add_entity` routes the entity into the block record whose handle
        // matches `owner_handle`, appending `h` to `entity_handles` itself.
        e.common_mut().owner_handle = br_handle;
    }
    doc.block_records.add(br).expect("add block record");
    for e in ents_h {
        doc.add_entity(e).expect("add block entity");
    }
}

fn lp(x1: f64, y1: f64, x2: f64, y2: f64) -> EntityType {
    EntityType::Line(Line::from_coords(x1, y1, 0.0, x2, y2, 0.0))
}

#[test]
fn insert_descendant_handle_is_parent_child() {
    let mut doc = CadDocument::new();
    build_block(&mut doc, "B1", vec![lp(0.0, 0.0, 1.0, 0.0)]);
    let mut ins = Insert::new("B1", Vector3::new(10.0, 0.0, 0.0));
    ins.common.handle = Handle::new(0x2A);
    doc.add_entity(EntityType::Insert(ins)).expect("add insert");
    let scene = build_scene(&doc);
    assert_eq!(scene.prims.len(), 1);
    let meta = match &scene.prims[0] {
        Prim::Line { meta, .. } => meta.clone(),
        other => panic!("expected LINE, got {other:?}"),
    };
    assert_eq!(meta.ty, "LINE", "ty must be the CHILD source type");
    assert!(
        meta.h.starts_with("2A/") && meta.h.split('/').count() == 2,
        "handle must be '<INSERT>/<CHILD>', got {}",
        meta.h
    );
}

#[test]
fn insert_cycle_is_detected_not_recursed() {
    let mut doc = CadDocument::new();
    // Self-referencing block: A contains an INSERT of A.
    let br_handle = doc.allocate_handle();
    let mut br = acadrust::tables::BlockRecord::new("A");
    br.handle = br_handle;
    let mut ins = Insert::new("A", Vector3::ZERO);
    let h = doc.allocate_handle();
    ins.common.handle = h;
    ins.common.owner_handle = br_handle;
    doc.block_records.add(br).expect("add block A");
    doc.add_entity(EntityType::Insert(ins)).expect("add self insert");
    // The outer model-space INSERT of A must terminate quickly via the
    // CYCLE guard, without a stack overflow.
    let mut top = Insert::new("A", Vector3::ZERO);
    top.common.handle = Handle::new(0x10);
    doc.add_entity(EntityType::Insert(top)).expect("add top");
    let scene = build_scene(&doc);
    assert!(scene.unsupported.keys().any(|k| k.starts_with("CYCLE::")) ||
        scene.prims.len() == 0 || scene.truncated,
        "cycle must be detected or prims empty: {:?}", scene.unsupported);
}

#[test]
fn global_prim_limit_truncates_and_latches() {
    let mut doc = CadDocument::new();
    for i in 0..50 {
        doc.add_entity(lp(i as f64, 0.0, i as f64, 1.0)).expect("add line");
    }
    // Cap at 10: exactly 10 prims must survive, truncated must latch, and
    // the remaining 40 entities must not appear (review item 3).
    let scene = cadbridge::scene_emit::build_scene_limited(&doc, 10);
    assert_eq!(scene.prims.len(), 10, "prims must be clipped at the cap");
    assert!(scene.truncated, "truncated must be set once the cap is hit");
}
