// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// What the format or the version of a file cannot take does not keep the drawing from being saved: a record of an
// unknown kind stays out of a DWG and in a DXF, a colour without a place in an old version becomes the nearest one.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open, cb_save_dwg, cb_save_dxf};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null());
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn c(path: &Path) -> CString {
    CString::new(path.to_str().unwrap()).unwrap()
}

/// Opens a file and gives its session and what is drawn of it.
fn open(path: &Path) -> (u64, Vec<Value>) {
    let opened = take(cb_open(c(path).as_ptr()));
    let id: u64 = opened.parse().unwrap_or_else(|_| panic!("{path:?}: {opened}"));
    let request = CString::new(json!({"op": "scene", "session": id}).to_string()).unwrap();
    let mut reply: Value = serde_json::from_str(&take(cb_call(id, request.as_ptr()))).unwrap();
    let Value::Array(prims) = reply["data"]["prims"].take() else { panic!("{reply}") };
    (id, prims)
}

/// A drawing of this version with these records in its ENTITIES section.
fn drawing(name: &str, version: &str, entities: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cadbridge_save_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("source.dxf");
    let text = format!(
        "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\n{version}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    );
    std::fs::write(&path, text).unwrap();
    path
}

/// The drawing saved in both formats, each opened again.
fn saved(path: &Path) -> [(PathBuf, Vec<Value>); 2] {
    let (id, _) = open(path);
    let dir = path.parent().unwrap();
    let (dxf, dwg) = (dir.join("saved.dxf"), dir.join("saved.dwg"));
    assert_eq!(take(cb_save_dxf(id, c(&dxf).as_ptr())), "OK");
    assert_eq!(take(cb_save_dwg(id, c(&dwg).as_ptr())), "OK");
    cb_close(id);
    [dxf, dwg].map(|p| {
        let (id, prims) = open(&p);
        cb_close(id);
        (p, prims)
    })
}

const LINE: &str = "0\nLINE\n5\nA1\n100\nAcDbEntity\n8\n0\n100\nAcDbLine\n10\n0.0\n20\n0.0\n30\n0.0\n11\n7.0\n21\n0.0\n31\n0.0\n";

#[test]
fn a_record_of_an_unknown_kind_does_not_stop_the_save() {
    let thing = "0\nSKT_THING\n5\nA2\n100\nAcDbEntity\n8\n0\n100\nSktThing\n40\n12.5\n";
    let path = drawing("unknown", "AC1032", &format!("{LINE}{thing}"));
    let [(dxf, from_dxf), (_, from_dwg)] = saved(&path);
    assert_eq!(from_dxf.len(), 1);
    assert_eq!(from_dwg, from_dxf);
    let text = std::fs::read_to_string(dxf).unwrap();
    assert!(text.contains("SKT_THING"), "a DXF keeps what it does not know");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_true_colour_becomes_the_nearest_of_the_index_before_r2004() {
    // (true colour in the file, what is drawn after a save): exactly colour 12, between 12 and 14, colour 150
    for (rgb, shown) in [(0xA50000, 0xA50000), (0x980000, 0xA50000), (0x007EFE, 0x007FFF)] {
        let entity = LINE.replace("8\n0\n", &format!("8\n0\n420\n{rgb}\n"));
        let old = drawing("true_colour", "AC1015", &entity);
        for (path, prims) in saved(&old) {
            assert_eq!(prims[0]["col"], shown, "{rgb:06X} in {path:?}");
        }
        // R2004 and later keep it as it is
        let new = drawing("true_colour", "AC1032", &entity);
        for (path, prims) in saved(&new) {
            assert_eq!(prims[0]["col"], rgb, "{rgb:06X} in {path:?}");
        }
        let _ = std::fs::remove_dir_all(old.parent().unwrap());
    }
}

#[test]
fn a_named_colour_does_not_stop_the_save_before_r2004() {
    let entity = LINE.replace("8\n0\n", "8\n0\n62\n30\n420\n16744192\n430\nRAL CLASSIC$RAL 2003\n");
    let path = drawing("named_colour", "AC1015", &entity);
    for (path, prims) in saved(&path) {
        assert_eq!(prims[0]["col"], 0xFF7F00, "{path:?}");
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_layer_without_a_record_keeps_its_name() {
    let path = drawing("layer", "AC1032", &LINE.replace("8\n0\n", "8\nWALLS\n"));
    for (path, prims) in saved(&path) {
        assert_eq!(prims[0]["l"], "WALLS", "{path:?}");
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_face_of_a_polyface_mesh_lies_on_the_layer_of_the_mesh() {
    let head = |h: &str, kind: &str| format!("0\n{kind}\n5\n{h}\n100\nAcDbEntity\n8\nROOF\n");
    let mut mesh = head("B0", "POLYLINE") + "62\n3\n100\nAcDbPolyFaceMesh\n66\n1\n10\n0.0\n20\n0.0\n30\n0.0\n70\n64\n71\n3\n72\n1\n";
    for (h, x, y) in [("B1", 0, 0), ("B2", 10, 0), ("B3", 10, 10)] {
        let at = format!("100\nAcDbVertex\n100\nAcDbPolyFaceMeshVertex\n10\n{x}.0\n20\n{y}.0\n30\n0.0\n70\n192\n");
        mesh += &(head(h, "VERTEX") + &at);
    }
    mesh += &(head("B4", "VERTEX") + "100\nAcDbFaceRecord\n10\n0.0\n20\n0.0\n30\n0.0\n70\n128\n71\n1\n72\n2\n73\n3\n");
    mesh += &head("B5", "SEQEND");
    let path = drawing("polyface", "AC1032", &mesh);
    let (id, first) = open(&path);
    cb_close(id);
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!((first[0]["l"].as_str(), first[0]["col"].as_u64()), (Some("ROOF"), Some(0x00FF00)));
    for (path, prims) in saved(&path) {
        assert_eq!(prims, first, "{path:?}");
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn two_entities_with_one_handle_are_both_drawn_and_saved() {
    let path = drawing("twins", "AC1032", &format!("{LINE}{}", LINE.replace("7.0", "9.0")));
    for (path, prims) in saved(&path) {
        assert_eq!(prims.len(), 2, "{path:?}");
        assert_ne!(prims[0]["h"], prims[1]["h"], "{path:?}");
    }
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn blocks_without_a_name_get_one_in_a_dwg() {
    let block = format!("0\nBLOCK\n8\n0\n2\n\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n{LINE}0\nENDBLK\n8\n0\n");
    let path = drawing("nameless", "AC1015", &LINE.replace("A1", "A3"));
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("0\nSECTION\n2\nENTITIES", &format!("0\nSECTION\n2\nBLOCKS\n{block}0\nENDSEC\n0\nSECTION\n2\nENTITIES"))).unwrap();
    let [_, (dwg, _)] = saved(&path);
    let doc = acadrust::io::dwg::DwgReader::from_file(&dwg).unwrap().read().unwrap();
    let names: Vec<&str> = doc.block_records.iter().map(|b| b.name.as_str()).collect();
    assert!(names.contains(&"*U1") && !names.contains(&""), "{names:?}");
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_drawing_of_r12_becomes_a_dwg_of_autocad_2000_with_everything_in_it() {
    let path = drawing("r12", "AC1009", &format!("{LINE}{}", LINE.replace("A1", "A2").replace("7.0", "9.0")));
    let (id, first) = open(&path);
    let dir = path.parent().unwrap();
    let dwg = dir.join("saved.dwg");
    let request = CString::new(json!({"op": "save_as_dwg", "session": id, "path": dwg.to_str()}).to_string()).unwrap();
    let reply: Value = serde_json::from_str(&take(cb_call(id, request.as_ptr()))).unwrap();
    cb_close(id);
    assert_eq!(reply["data"]["note"], "a drawing of R12 or older is written as a DWG of AutoCAD 2000", "{reply}");
    assert!(std::fs::read(&dwg).unwrap().starts_with(b"AC1015"));
    let (id, back) = open(&dwg);
    cb_close(id);
    assert_eq!((back.len(), &back), (2, &first));
    let _ = std::fs::remove_dir_all(dir);
}
