// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// A drawing shows what the program that made it shows: nothing that is hidden in the file, the colours and the words
// that belong to it, and a name for what cannot be drawn.
use std::ffi::{CStr, CString};

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

struct Open(u64, std::path::PathBuf);

impl Open {
    /// A drawing with these records in its BLOCKS and ENTITIES sections. The layer FROZ is frozen, OFFL is off, DIM is red.
    fn new(name: &str, blocks: &str, entities: &str) -> Self {
        let layer = |name: &str, flags: i32, colour: i32| format!("0\nLAYER\n2\n{name}\n70\n{flags}\n62\n{colour}\n6\nCONTINUOUS\n");
        let layers = layer("0", 0, 7) + &layer("FROZ", 1, 3) + &layer("OFFL", 0, -3) + &layer("DIM", 0, 1) + &layer("BLUE", 0, 5);
        let text = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n{layers}0\nENDTAB\n0\nENDSEC\n\
             0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        );
        let path = std::env::temp_dir().join(format!("cadbridge_shown_{}_{name}.dxf", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let c = CString::new(path.to_str().unwrap()).unwrap();
        let opened = take(cb_open(c.as_ptr()));
        Open(opened.parse().unwrap_or_else(|_| panic!("{opened}")), path)
    }

    fn call(&self, mut request: Value) -> Value {
        request["session"] = json!(self.0);
        let c = CString::new(request.to_string()).unwrap();
        let mut reply: Value = serde_json::from_str(&take(cb_call(self.0, c.as_ptr()))).unwrap();
        assert!(reply["data"].is_object(), "{reply}");
        reply["data"].take()
    }

    /// (layer, colour, text) of everything that is drawn.
    fn prims(&self) -> Vec<(String, u64, String)> {
        let scene = self.call(json!({"op": "scene"}));
        let one = |p: &Value| (p["l"].as_str().unwrap().into(), p["col"].as_u64().unwrap(), p["s"].as_str().unwrap_or("").into());
        scene["prims"].as_array().unwrap().iter().map(one).collect()
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        cb_close(self.0);
        let _ = std::fs::remove_file(&self.1);
    }
}

fn line(handle: &str, layer: &str, more: &str, y: i32) -> String {
    format!("0\nLINE\n5\n{handle}\n100\nAcDbEntity\n8\n{layer}\n{more}100\nAcDbLine\n10\n0.0\n20\n{y}.0\n30\n0.0\n11\n100.0\n21\n{y}.0\n31\n0.0\n")
}

fn block(name: &str, flags: i32, content: &str) -> String {
    format!("0\nBLOCK\n8\n0\n2\n{name}\n70\n{flags}\n10\n0.0\n20\n0.0\n30\n0.0\n{content}0\nENDBLK\n8\n0\n")
}

fn insert(handle: &str, name: &str, layer: &str, more: &str, y: i32) -> String {
    format!("0\nINSERT\n5\n{handle}\n100\nAcDbEntity\n8\n{layer}\n{more}100\nAcDbBlockReference\n2\n{name}\n10\n0.0\n20\n{y}.0\n30\n0.0\n")
}

#[test]
fn an_invisible_object_is_not_drawn() {
    let hidden = "60\n1\n";
    let blocks = block("B", 0, &(line("A1", "0", "", 0) + &line("A2", "0", hidden, 1)));
    let entities = insert("B1", "B", "0", "", 0) + &insert("B2", "B", "0", hidden, 10) + &line("B3", "0", hidden, 20);
    assert_eq!(Open::new("invisible", &blocks, &entities).prims().len(), 1, "one line of the first reference");
}

#[test]
fn a_reference_on_a_frozen_layer_is_hidden_whole() {
    let inner = block("IN", 0, &line("A1", "BLUE", "", 0));
    let blocks = inner + &block("OUT", 0, &insert("A2", "IN", "0", "", 0));
    let entities = insert("B1", "OUT", "FROZ", "", 0) + &insert("B2", "OUT", "OFFL", "", 10);
    // what is frozen lies on the frozen layer for the screen; a layer that is off leaves the other layers of the block
    let layers: Vec<String> = Open::new("frozen", &blocks, &entities).prims().into_iter().map(|p| p.0).collect();
    assert_eq!(layers, ["FROZ", "BLUE"]);
}

#[test]
fn a_dimension_has_its_own_colour_and_layer() {
    let by_block = "6\nBYBLOCK\n62\n0\n";
    let dimension = "0\nDIMENSION\n5\nB1\n100\nAcDbEntity\n8\nDIM\n100\nAcDbDimension\n2\n*D1\n10\n0.0\n20\n5.0\n30\n0.0\n70\n32\n\
                     100\nAcDbAlignedDimension\n13\n0.0\n23\n0.0\n33\n0.0\n14\n100.0\n24\n0.0\n34\n0.0\n100\nAcDbRotatedDimension\n";
    let shown = Open::new("dimension", &block("*D1", 1, &line("A1", "0", by_block, 5)), dimension).prims();
    assert_eq!(shown, [("DIM".to_string(), 0xFF0000, String::new())]);
}

#[test]
fn the_values_of_attributes_are_drawn_with_their_block() {
    let text = |kind: &str, sub: &str, handle: &str, value: &str, tag: &str, flags: i32| {
        format!(
            "0\n{kind}\n5\n{handle}\n100\nAcDbEntity\n8\n0\n62\n0\n100\nAcDbText\n10\n5.0\n20\n5.0\n30\n0.0\n40\n2.5\n1\n{value}\n\
             100\n{sub}\n2\n{tag}\n70\n{flags}\n"
        )
    };
    let definition = |handle: &str, value: &str, tag: &str, flags| text("ATTDEF", "AcDbAttributeDefinition", handle, value, tag, flags);
    let blocks = block("AXIS", 2, &(definition("A1", "?", "MARK", 0) + &definition("A2", "always", "FIXED", 2)));
    let values = text("ATTRIB", "AcDbAttribute", "B2", "7", "MARK", 0) + &text("ATTRIB", "AcDbAttribute", "B3", "secret", "NOTE", 1);
    let end = "0\nSEQEND\n5\nB4\n100\nAcDbEntity\n8\n0\n";
    let entities = insert("B1", "AXIS", "0", "62\n1\n", 0).replace("2\nAXIS\n", "66\n1\n2\nAXIS\n") + &values + end;
    let shown: Vec<(u64, String)> = Open::new("attributes", &blocks, &entities).prims().into_iter().map(|p| (p.1, p.2)).collect();
    assert_eq!(shown, [(0xFF0000, "always".to_string()), (0xFF0000, "7".to_string())]);
}

#[test]
fn a_reference_to_another_file_is_named() {
    let d = Open::new("xref", &block("PLAN", 4, "").replace("0\nENDBLK", "1\nno-such-plan.dwg\n0\nENDBLK"), &insert("B1", "PLAN", "0", "", 0));
    assert_eq!(d.call(json!({"op": "scene"}))["unsupported"], json!({"XREF": 1}));
}

#[test]
fn a_touch_finds_what_the_screen_shows() {
    let d = Open::new("touch", "", &(line("A1", "BLUE", "", 0) + &line("A2", "OFFL", "", 50)));
    let hits = |y: i32, hidden: Option<Value>| {
        let mut at = json!({"op": "pick_at", "x": 50, "y": y, "tol": 1});
        let mut snap = json!({"op": "snap_at", "x": 50, "y": y, "tol": 1});
        if let Some(h) = hidden {
            at["hidden_layers"] = h.clone();
            snap["hidden_layers"] = h;
        }
        let picked = d.call(at)["hits"].as_array().unwrap().len();
        assert_eq!(picked == 1, d.call(snap)["snap"].is_object());
        picked
    };
    // as the file has it: OFFL is off
    assert_eq!((hits(0, None), hits(50, None)), (1, 0));
    // the person switched the layers the other way round
    assert_eq!((hits(0, Some(json!(["BLUE"]))), hits(50, Some(json!(["BLUE"])))), (0, 1));
}
