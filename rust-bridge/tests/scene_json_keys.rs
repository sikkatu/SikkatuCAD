// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Fix H1 (device finding): the scene JSON key `h` is the common *handle* of
// every primitive (spec 5.1), but TEXT also used `h` for its height, and the
// handle silently overwrote it. Kotlin then parsed the handle string as a
// number ("1814" -> 1814.0 m text) and the Text glyphs covered the whole view.
// TEXT height now travels as `ht`; these tests pin the wire format.
use acadrust::io::dwg::{DwgReadOptions, DwgReader};
use cadbridge::scene::{Meta, Prim};
use cadbridge::scene_emit::build_scene;

fn meta() -> Meta {
    Meta { h: "1814".into(), l: "L".into(), col: 0xFFFFFF, g: None, ty: "MTEXT".into(), lw: 25, gw: 0.0, lt: vec![], ltn: String::new(), lts: 1.0 }
}

#[test]
fn text_height_does_not_collide_with_handle() {
    let j = Prim::Text { p: [1.0, 2.0, 0.0], s: "A".into(), h: 0.18, rot: 0.0, w: None, meta: meta() }.to_json();
    // an all-digit handle is exactly the case that used to explode
    assert_eq!(j["h"], serde_json::json!("1814"), "h must stay the handle string");
    assert_eq!(j["ht"], serde_json::json!(0.18), "ht must carry the text height");
}

#[test]
fn every_prim_kind_keeps_h_as_string_and_has_no_extra_collision() {
    let m = meta();
    let prims = vec![
        Prim::Line { p: [0.0; 6], meta: m.clone() },
        Prim::Poly { p: vec![0.0; 6], closed: false, meta: m.clone() },
        Prim::Circle { c: [0.0; 3], r: 1.0, meta: m.clone() },
        Prim::Arc { c: [0.0; 3], r: 1.0, a0: 0.0, a1: 90.0, meta: m.clone() },
        Prim::Text { p: [0.0; 3], s: "x".into(), h: 2.5, rot: 0.0, w: Some(3.0), meta: m.clone() },
        Prim::Point { p: [0.0; 3], meta: m.clone() },
        Prim::Face { p: vec![0.0; 9], fill: false, inv: 0, meta: m.clone() },
        Prim::Fill { loops: vec![vec![0.0; 9]], meta: m.clone() },
    ];
    for p in prims {
        let j = p.to_json();
        assert!(j["h"].is_string(), "h is not a string in {j}");
        assert_eq!(j["l"], "L");
        assert_eq!(j["ty"], "MTEXT");
    }
}

#[test]
fn mep_dwg_text_heights_survive_json() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/mep_dwg/SONSBEEK-BG Water+Gas+CV.dwg");
    let bytes = std::fs::read(&path).expect("fixture missing: run fetch_samples.py (never skip)");
    let doc = DwgReader::from_stream_with_options(std::io::Cursor::new(bytes), DwgReadOptions::default())
        .read()
        .unwrap();
    let scene = build_scene(&doc).to_json();
    let mut texts = 0;
    for p in scene["prims"].as_array().unwrap() {
        if p["k"] == "TEXT" {
            texts += 1;
            assert!(p["h"].is_string(), "handle must be a string: {p}");
            let ht = p["ht"].as_f64().unwrap_or_else(|| panic!("ht missing/not a number: {p}"));
            // a drawing in metres: letters between 1 mm and 5 m
            assert!(ht > 0.001 && ht < 5.0, "implausible text height {ht} in {p}");
        }
    }
    assert!(texts >= 50, "expected the ~71 text prims of this drawing, got {texts}");
}
