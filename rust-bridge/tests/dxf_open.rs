// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Block D (review item 21): `.dxf` files are opened through the Rust bridge
// (`cb_open` + op `scene`) instead of the old Kotlin parser. These tests drive
// exactly the two calls the Android `SceneLoader` makes, so everything the
// Kotlin parser used to guarantee for DXF is pinned down on the host:
// fixtures with entities the old parser skipped, legacy encodings, BOM /
// UTF-16 text, DXF without handles, and plain errors for non-DXF input.
use std::ffi::{CStr, CString};
use std::path::PathBuf;

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null());
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn data(rel: &str) -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

/// `cb_open` + `scene`, like SceneLoader.load: Ok(scene JSON) or Err("ERR:...").
fn scene_of_path(path: &std::path::Path) -> Result<serde_json::Value, String> {
    let cpath = CString::new(path.to_str().unwrap()).unwrap();
    let opened = take(cb_open(cpath.as_ptr()));
    if opened.starts_with("ERR:") {
        return Err(opened);
    }
    let id: u64 = opened.parse().expect("session id");
    let req = serde_json::json!({"op": "scene", "session": id}).to_string();
    let reply = take(cb_call(id, CString::new(req).unwrap().as_ptr()));
    cb_close(id);
    let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(v["ok"], true, "scene op failed: {reply}");
    Ok(v["data"].clone())
}

fn scene_of_bytes(bytes: &[u8], name: &str) -> Result<serde_json::Value, String> {
    let dir = std::env::temp_dir().join(format!("cadbridge_dxf_open_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let r = scene_of_path(&path);
    let _ = std::fs::remove_file(&path);
    r
}

fn prims(scene: &serde_json::Value) -> &Vec<serde_json::Value> {
    scene["prims"].as_array().unwrap()
}

fn text_prims(scene: &serde_json::Value) -> Vec<String> {
    prims(scene)
        .iter()
        .filter(|p| p["k"] == "TEXT")
        .map(|p| p["s"].as_str().unwrap().to_string())
        .collect()
}

/// A tiny text DXF with one TEXT, `\r\n` line ends like Windows tools write.
fn mini_dxf(version: &str, codepage: Option<&str>, text_bytes: &[u8]) -> Vec<u8> {
    let mut head = format!("  0\r\nSECTION\r\n  2\r\nHEADER\r\n  9\r\n$ACADVER\r\n  1\r\n{version}\r\n");
    if let Some(cp) = codepage {
        head.push_str(&format!("  9\r\n$DWGCODEPAGE\r\n  3\r\n{cp}\r\n"));
    }
    head.push_str(
        "  0\r\nENDSEC\r\n  0\r\nSECTION\r\n  2\r\nENTITIES\r\n  0\r\nTEXT\r\n  5\r\nA1\r\n  8\r\n0\r\n 10\r\n1.0\r\n 20\r\n2.0\r\n 30\r\n0.0\r\n 40\r\n2.5\r\n  1\r\n",
    );
    let mut b = head.into_bytes();
    b.extend_from_slice(text_bytes);
    b.extend_from_slice(b"\r\n  0\r\nENDSEC\r\n  0\r\nEOF\r\n");
    b
}

#[test]
fn bridge_scene_equals_the_golden_dumps_for_dxf() {
    // The golden files were produced straight from DxfReader/build_scene; the
    // bridge entry the app uses must give the very same scene.
    for (fixture, golden) in [
        ("dxf_features/3dface.dxf", "dxf_3dface"),
        ("dxf_features/dimension-linear.dxf", "dxf_dimension_linear"),
        ("dxf_features/block-instanced.dxf", "dxf_block_instanced"),
    ] {
        let actual = scene_of_path(&data(fixture)).unwrap();
        let gpath = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/golden")
            .join(format!("{golden}.json"));
        let expected: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(gpath).unwrap()).unwrap();
        assert_eq!(actual, expected, "{fixture}: bridge scene differs from golden {golden}");
    }
}

#[test]
fn every_dxf_feature_fixture_yields_a_drawing() {
    // (file, primitive count). Before block D the Kotlin parser showed
    // "no displayable entities" for several of these (e.g. 3dsolids.dxf).
    let table = [
        // С22: an MTEXT gives one primitive per row (16 notes of two or three rows)
        ("3dface", 95),
        ("3dsolids", 74), // four bodies: the edges of each and its surface
        ("block-instanced", 8),
        ("dimension-aligned", 6),
        ("dimension-linear", 6),
        ("dimension_in_block", 21),
        ("dimension_in_nested_blocks", 64),
        ("mesh-3dface", 5),
        ("multi_insert_with_attribs", 103), // 100 lines and the values of three attributes
        ("ocs-faces", 2),
        ("points", 5),
        ("solid", 2),
    ];
    for (name, count) in table {
        let s = scene_of_path(&data(&format!("dxf_features/{name}.dxf"))).unwrap();
        assert_eq!(prims(&s).len(), count, "{name}.dxf primitive count");
    }
}

#[test]
fn roundtrip_dxf_pair_matches_and_gets_the_h2_viewport() {
    // example_2000.dxf has the x3256 INSERT that blew the extents up (fix H2):
    // the DXF path must get `view_bounds` just like the DWG path.
    let dxf2000 = scene_of_path(&data("roundtrip/example_2000.dxf")).unwrap();
    let dxf2018 = scene_of_path(&data("roundtrip/example_2018.dxf")).unwrap();
    // С22: three MTEXTs of two rows give a primitive per row. The multileader has its two lines and its arrow, and the
    // multiline both of its lines in place of the one in the middle. Two attributes show their values, and a line of the
    // table that is invisible in the file is not drawn.
    // Three bodies have their edges and surfaces in place of the six sides of a box each, and the two masks, the endless
    // line, the ray and the frame of tolerances are drawn.
    assert_eq!(prims(&dxf2000).len(), 1597);
    assert_eq!(prims(&dxf2018).len(), 1597);
    let vb = dxf2000["view_bounds"].as_array().expect("view_bounds for example_2000.dxf");
    assert!(vb[2].as_f64().unwrap() - vb[0].as_f64().unwrap() < 100_000.0);
}

#[test]
fn ansi_1251_dxf_text_is_decoded_via_dwgcodepage() {
    // Old (pre-2007) Russian DXF: cp1251 bytes + $DWGCODEPAGE ANSI_1251.
    let cp1251_privet = [0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2]; // "Привет"
    let s = scene_of_bytes(&mini_dxf("AC1015", Some("ANSI_1251"), &cp1251_privet), "cp1251.dxf").unwrap();
    assert_eq!(text_prims(&s), vec!["Привет".to_string()]);
}

#[test]
fn utf8_dxf_without_codepage_keeps_cyrillic() {
    // AC1021+ DXF is UTF-8; no $DWGCODEPAGE needed.
    let s = scene_of_bytes(&mini_dxf("AC1021", None, "Привет мир".as_bytes()), "utf8.dxf").unwrap();
    assert_eq!(text_prims(&s), vec!["Привет мир".to_string()]);
}

#[test]
fn utf8_bom_dxf_opens() {
    let mut b = vec![0xEF, 0xBB, 0xBF];
    b.extend(mini_dxf("AC1021", None, "Привет".as_bytes()));
    let s = scene_of_bytes(&b, "bom.dxf").expect("UTF-8 BOM must not break the group codes");
    assert_eq!(text_prims(&s), vec!["Привет".to_string()]);
}

#[test]
fn utf16_dxf_opens_both_byte_orders() {
    let text = String::from_utf8(mini_dxf("AC1021", None, "Привет".as_bytes())).unwrap();
    let mut le = vec![0xFF, 0xFE];
    let mut be = vec![0xFE, 0xFF];
    for u in text.encode_utf16() {
        le.extend(u.to_le_bytes());
        be.extend(u.to_be_bytes());
    }
    for (name, bytes) in [("utf16le.dxf", le), ("utf16be.dxf", be)] {
        let s = scene_of_bytes(&bytes, name).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(text_prims(&s), vec!["Привет".to_string()], "{name}");
    }
}

#[test]
fn r12_dxf_without_handles_still_gets_handles() {
    // AC1009-style DXF has no group 5. The scene assigns synthetic handles, so
    // a handle in the scene is NOT proof that it exists in the raw file. The
    // Kotlin DxfLosslessEditor then finds no raw block with that handle and
    // leaves the text alone (safe: the exported file stays as it was).
    let raw = "  0\nSECTION\n  2\nENTITIES\n  0\nLINE\n  8\n0\n 10\n0.0\n 20\n0.0\n 30\n0.0\n 11\n10.0\n 21\n0.0\n 31\n0.0\n  0\nTEXT\n  8\n0\n 10\n1.0\n 20\n2.0\n 30\n0.0\n 40\n2.5\n  1\nHello\n  0\nENDSEC\n  0\nEOF\n";
    let s = scene_of_bytes(raw.as_bytes(), "r12.dxf").unwrap();
    assert_eq!(prims(&s).len(), 2);
    for p in prims(&s) {
        assert!(!p["h"].as_str().unwrap_or("").is_empty(), "synthetic handle expected: {p}");
    }
    assert_eq!(text_prims(&s), vec!["Hello".to_string()]);
}

#[test]
fn text_that_is_not_a_dxf_is_an_error_not_an_empty_drawing() {
    // The old Kotlin parser turned such files into an empty document
    // ("no displayable entities"); the bridge must say it could not read them.
    assert!(scene_of_bytes(b"hello world\nthis is not a dxf\n", "garbage.dxf").is_err());
    assert!(scene_of_bytes(b"", "empty.dxf").is_err());
}
