// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// What a reference of a block shows and where: the base point of the block, arrays, dimensions and tables that live
// inside a block, and the names of the parts (`<insert>/<entity>`), which an edit goes by.
use std::ffi::{CStr, CString};

use acadrust::document::CadDocument;
use acadrust::entities::{
    AttributeDefinition, Circle, Dimension, DimensionAligned, EntityType, Insert, Line, LwPolyline, LwVertex,
};
use acadrust::tables::BlockRecord;
use acadrust::types::{Handle, Vector2, Vector3};

use cadbridge::scene::Prim;
use cadbridge::scene_emit::build_scene;
use cadbridge::{cb_call, cb_close, cb_free_string, cb_open, cb_save_dwg, cb_save_dxf};
use serde_json::{json, Value};

fn at(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

/// A block of these entities; the handles they got.
fn block(doc: &mut CadDocument, name: &str, base: Vector3, entities: Vec<EntityType>) -> Vec<Handle> {
    let mut record = BlockRecord::new(name);
    record.handle = doc.allocate_handle();
    record.block_entity_handle = doc.allocate_handle();
    record.block_end_handle = doc.allocate_handle();
    record.base_point = base;
    let owner = record.handle;
    doc.block_records.add(record).unwrap();
    entities
        .into_iter()
        .map(|mut e| {
            let h = doc.allocate_handle();
            e.common_mut().handle = h;
            e.common_mut().owner_handle = owner;
            doc.add_entity(e).unwrap();
            h
        })
        .collect()
}

fn line(x0: f64, y0: f64, x1: f64, y1: f64) -> EntityType {
    EntityType::Line(Line::from_coords(x0, y0, 0.0, x1, y1, 0.0))
}

fn insert(doc: &mut CadDocument, handle: u64, mut i: Insert) {
    i.common.handle = Handle::new(handle);
    doc.add_entity(EntityType::Insert(i)).unwrap();
}

/// (handle, x0, y0, x1, y1) of every line, rounded to a millionth.
fn lines(doc: &CadDocument) -> Vec<(String, [f64; 4])> {
    let r = |v: f64| (v * 1e6).round() / 1e6 + 0.0;
    build_scene(doc)
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Line { p, meta } => Some((meta.h.clone(), [r(p[0]), r(p[1]), r(p[3]), r(p[4])])),
            _ => None,
        })
        .collect()
}

#[test]
fn the_base_point_of_a_block_goes_to_the_insertion_point() {
    let mut doc = CadDocument::new();
    let inner = block(&mut doc, "DOOR", at(5.0, 5.0), vec![line(5.0, 5.0, 6.0, 5.0)]);
    // plain, and turned by a quarter with a scale of two
    insert(&mut doc, 0xA1, Insert::new("DOOR", at(100.0, 100.0)));
    let mut turned = Insert::new("DOOR", at(200.0, 100.0));
    turned.rotation = std::f64::consts::FRAC_PI_2;
    turned.set_x_scale(2.0);
    turned.set_y_scale(2.0);
    insert(&mut doc, 0xA2, turned);
    let h = format!("{:X}", inner[0].value());
    assert_eq!(
        lines(&doc),
        [
            (format!("A1/{h}"), [100.0, 100.0, 101.0, 100.0]),
            (format!("A2/{h}"), [200.0, 100.0, 200.0, 102.0]),
        ]
    );
}

#[test]
fn the_cells_of_an_array_turn_with_it() {
    let mut doc = CadDocument::new();
    let inner = block(&mut doc, "SEAT", Vector3::ZERO, vec![line(0.0, 0.0, 1.0, 0.0)]);
    let mut rows = Insert::new("SEAT", at(0.0, 0.0));
    rows.rotation = std::f64::consts::FRAC_PI_2;
    rows.column_count = 3;
    rows.column_spacing = 10.0;
    rows.row_count = 2;
    rows.row_spacing = 20.0;
    insert(&mut doc, 0xB1, rows);
    let got = lines(&doc);
    // a column goes up the turned X axis, a row to the left along the turned Y axis
    let mut starts: Vec<(i64, i64)> = got.iter().map(|(_, p)| (p[0] as i64, p[1] as i64)).collect();
    starts.sort_unstable();
    assert_eq!(starts, [(-20, 0), (-20, 10), (-20, 20), (0, 0), (0, 10), (0, 20)]);
    let h = format!("B1/{:X}", inner[0].value());
    for (name, p) in &got {
        assert_eq!(*name, h);
        assert_eq!((p[2] - p[0], p[3] - p[1]), (0.0, 1.0), "each cell is turned: {p:?}");
    }
}

#[test]
fn a_dimension_inside_a_block_moves_with_the_insert() {
    let mut doc = CadDocument::new();
    // the finished drawing of the dimension, in the coordinates of the block it lives in
    block(&mut doc, "*D7", Vector3::ZERO, vec![line(0.0, 3.0, 10.0, 3.0)]);
    let mut d = DimensionAligned::new(at(0.0, 0.0), at(10.0, 0.0));
    d.definition_point = at(10.0, 3.0);
    d.base.block_name = "*D7".into();
    let inner = block(&mut doc, "WALL", Vector3::ZERO, vec![EntityType::Dimension(Box::new(Dimension::Aligned(d)))]);
    insert(&mut doc, 0xC1, Insert::new("WALL", at(100.0, 0.0)));
    insert(&mut doc, 0xC2, Insert::new("WALL", at(0.0, 50.0)));
    let h = format!("{:X}", inner[0].value());
    assert_eq!(
        lines(&doc),
        [
            (format!("C1/{h}"), [100.0, 3.0, 110.0, 3.0]),
            (format!("C2/{h}"), [0.0, 53.0, 10.0, 53.0]),
        ]
    );
    assert!(build_scene(&doc).prims.iter().all(|p| p.to_json()["ty"] == "DIMENSION"));
}

#[test]
fn the_parts_of_one_entity_keep_its_name_under_unequal_scales() {
    let mut arc = LwPolyline::new();
    arc.vertices = [(0.0, 0.0, 1.0), (10.0, 0.0, 0.0), (10.0, 5.0, 0.0)]
        .iter()
        .map(|(x, y, bulge)| {
            let mut v = LwVertex::new(Vector2::new(*x, *y));
            v.bulge = *bulge;
            v
        })
        .collect();
    let mut doc = CadDocument::new();
    let tag = AttributeDefinition::new("NO".into(), "number".into(), "1".into());
    let inner = block(
        &mut doc,
        "MIX",
        Vector3::ZERO,
        vec![
            EntityType::LwPolyline(arc),
            line(0.0, 0.0, 1.0, 1.0),
            EntityType::Circle(Circle::from_center_radius(at(0.0, 0.0), 2.0)),
            // the template of an attribute: a reference does not show it
            EntityType::AttributeDefinition(tag),
        ],
    );
    let mut wide = Insert::new("MIX", at(0.0, 0.0));
    wide.set_x_scale(2.0);
    insert(&mut doc, 0xD1, wide);
    insert(&mut doc, 0xD2, Insert::new("MIX", at(50.0, 0.0)));
    let scene = build_scene(&doc);
    let name = |i: usize, n: usize| format!("D{i}/{:X}", inner[n].value());
    let allowed: Vec<String> = [1, 2].iter().flat_map(|i| (0..3).map(move |n| (*i, n))).map(|(i, n)| name(i, n)).collect();
    let mut seen: Vec<String> = scene.prims.iter().map(|p| p.to_json()["h"].as_str().unwrap().to_string()).collect();
    assert!(seen.iter().all(|h| allowed.contains(h)), "{seen:?}");
    seen.dedup();
    assert_eq!(seen, allowed, "each entity is there, in its order");
    // a circle of an even scale stays a circle
    assert!(scene.prims.iter().any(|p| matches!(p, Prim::Circle { c, r, meta } if meta.h == name(2, 2) && *r == 2.0 && c[0] == 50.0)));
}

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null());
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn prims_of(id: u64) -> Vec<Value> {
    let request = CString::new(json!({"op": "scene", "session": id}).to_string()).unwrap();
    let mut reply: Value = serde_json::from_str(&take(cb_call(id, request.as_ptr()))).unwrap();
    let Value::Array(prims) = reply["data"]["prims"].take() else { panic!("{reply}") };
    prims
}

#[test]
fn a_block_with_a_base_point_is_in_its_place_after_a_save() {
    for version in ["AC1009", "AC1015", "AC1032"] {
        let text = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\n{version}\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\nDOOR\n70\n0\n\
             10\n5.0\n20\n5.0\n30\n0.0\n3\nDOOR\n1\n\n0\nLINE\n8\n0\n10\n5.0\n20\n5.0\n30\n0.0\n11\n6.0\n21\n5.0\n31\n0.0\n0\nENDBLK\n\
             8\n0\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\n0\n2\nDOOR\n10\n100.0\n20\n100.0\n30\n0.0\n0\nENDSEC\n0\nEOF\n"
        );
        let dir = std::env::temp_dir().join(format!("cadbridge_base_point_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = |name: &str| CString::new(dir.join(name).to_str().unwrap()).unwrap();
        std::fs::write(dir.join("base.dxf"), text).unwrap();
        let id: u64 = take(cb_open(path("base.dxf").as_ptr())).parse().unwrap();
        let place = |id: u64| -> Vec<Value> { prims_of(id).iter().map(|p| p["p"].clone()).collect() };
        let there = [json!([100.0, 100.0, 0.0, 101.0, 100.0, 0.0])];
        assert_eq!(place(id), there, "{version}");
        assert_eq!(take(cb_save_dxf(id, path("saved.dxf").as_ptr())), "OK", "{version}");
        assert_eq!(take(cb_save_dwg(id, path("saved.dwg").as_ptr())), "OK", "{version}");
        cb_close(id);
        for saved in ["saved.dxf", "saved.dwg"] {
            let id: u64 = take(cb_open(path(saved).as_ptr())).parse().unwrap();
            assert_eq!(place(id), there, "{version}, {saved}");
            cb_close(id);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
