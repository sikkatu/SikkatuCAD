// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// What the core understands of a model apart from its elements: the rules of geometry, an archive, the axes of a
// building.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn open(path: &Path) -> Result<u64, String> {
    let raw = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr()));
    raw.parse().map_err(|_| raw)
}

fn call(session: u64, mut request: Value) -> Value {
    request["session"] = json!(session);
    request["max_reply_bytes"] = json!(0);
    let request = CString::new(request.to_string()).unwrap();
    serde_json::from_str(&take(cb_call(session, request.as_ptr()))).unwrap()
}

fn ok(session: u64, request: Value) -> Value {
    let reply = call(session, request);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply["data"].clone()
}

fn sample() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rebar.ifc")).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sikkatu-reading-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// The GlobalId of the only entity of a class in the text of a model.
fn guid_of(text: &str, class: &str) -> String {
    text.split(&format!("={class}('")).nth(1).unwrap().split('\'').next().unwrap().to_string()
}

#[test]
fn a_direction_without_a_length_is_found_and_does_not_stand_in_the_way_of_an_edit() {
    let text = sample();
    let file = scratch("zero.ifc");
    // the first direction is that of the body of the slab
    std::fs::write(&file, text.replacen("IFCDIRECTION((0.,0.,1.))", "IFCDIRECTION((0.,0.,0.))", 1)).unwrap();
    let s = open(&file).unwrap();
    let found = ok(s, json!({"op": "validate"}));
    assert_eq!((&found["conformant"], &found["counts"]["errors"]), (&json!(false), &json!(1)), "{found}");
    let one = &found["errors"][0];
    assert_eq!(one["rule"], "geometry.IFCDIRECTION.MagnitudeGreaterZero");
    assert_eq!(one["guid"], json!(guid_of(&text, "IFCSLAB")), "{one}");
    // what was wrong before an edit is not the fault of the edit
    let edit = json!({"op": "edit", "action": "set_attr", "target": guid_of(&text, "IFCBEAM"), "params": {"name": "Name", "value": "B1"}});
    ok(s, edit);
    cb_close(s);
    let _ = std::fs::remove_file(file);
}

#[test]
fn a_model_in_an_archive_is_opened_and_written_again() {
    let plain = scratch("plain.ifc");
    std::fs::write(&plain, sample()).unwrap();
    let s = open(&plain).unwrap();
    let count = ok(s, json!({"op": "info"}))["entities"].clone();
    let packed = scratch("model.ifczip");
    ok(s, json!({"op": "save", "path": packed.to_str().unwrap()}));
    cb_close(s);
    let bytes = std::fs::read(&packed).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"), "an archive by its name is an archive");
    let s = open(&packed).unwrap();
    assert_eq!(ok(s, json!({"op": "info"}))["entities"], count);
    cb_close(s);
    // cut short in the middle
    std::fs::write(&packed, &bytes[..bytes.len() / 2]).unwrap();
    assert!(open(&packed).unwrap_err().contains("ifcZIP"));
    for f in [plain, packed] {
        let _ = std::fs::remove_file(f);
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

#[test]
fn the_axes_of_the_building_are_told_with_their_tags() {
    let s = open(&fixture("rebar.ifc")).unwrap();
    let all = ok(s, json!({"op": "grid_axes"}));
    let tags: Vec<&str> = all["axes"].as_array().unwrap().iter().map(|a| a["tag"].as_str().unwrap()).collect();
    assert_eq!(tags, ["A", "B", "1", "2", "R"]);
    let axis = |t: &str| all["axes"].as_array().unwrap().iter().find(|a| a["tag"] == t).unwrap().clone();
    // the grid stands at (1, 0.5) of its storey, the file is in millimetres
    assert_eq!(axis("B")["points"], json!([[1.0, 3.5, 0.0], [5.0, 3.5, 0.0]]));
    // on a plan its ends stand out of the building, which begins at x = 0
    assert!(axis("B")["drawn"][0][0].as_f64().unwrap() < -0.3, "{}", axis("B"));
    // a quarter of a circle of 5 m round the origin of the grid
    let round = axis("R")["points"].as_array().unwrap().clone();
    assert!(round.len() > 8);
    for p in &round {
        let r = (p[0].as_f64().unwrap() - 1.0).hypot(p[1].as_f64().unwrap() - 0.5);
        assert!((r - 5.0).abs() < 0.002, "{r}");
    }
    assert_eq!(call(s, json!({"op": "grid_axes", "storey": "Cellar"}))["error"]["code"], "bad_args");

    // a picture from above has them, one from the side has not; the word `axes` says otherwise
    let bytes = |more: Value| -> Vec<u8> {
        let mut r = json!({"op": "view", "session": s, "size": [400, 300]});
        r.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let c = CString::new(r.to_string()).unwrap();
        let b = cadbridge::cb_call_bytes(s, c.as_ptr());
        let v = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
        cadbridge::cb_free_bytes(b);
        v
    };
    let top = json!({"preset": "top"});
    assert_eq!(bytes(json!({"camera": top})), bytes(json!({"camera": top, "axes": true})));
    assert_ne!(bytes(json!({"camera": top})), bytes(json!({"camera": top, "axes": false})));
    let side = json!({"preset": "front"});
    assert_eq!(bytes(json!({"camera": side})), bytes(json!({"camera": side, "axes": false})));
    cb_close(s);
}

#[test]
fn the_sun_is_counted_at_every_window() {
    let s = open(&fixture("sikkatu-house-b.ifc")).unwrap();
    // this model does not say where it stands
    let refused = call(s, json!({"op": "sun", "date": "2026-12-21"}));
    assert_eq!(refused["error"]["reason"], "needs_place", "{refused}");
    let day = |date: &str| ok(s, json!({"op": "sun", "date": date, "lat": 60.0, "lon": 30.0, "utc_offset": 3}));
    let hours = |d: &Value| -> Vec<f64> { d["windows"].as_array().unwrap().iter().map(|w| w["hours"].as_f64().unwrap()).collect() };
    let winter = day("2026-12-21");
    // so far in the north the sun is up for 5.6 hours then, by its middle and without the air that bends its light
    let clock = |t: &Value| t.as_str().unwrap().split(':').fold(0.0, |a, p| a * 60.0 + p.parse::<f64>().unwrap()) / 60.0;
    let long = clock(&winter["sunset"]) - clock(&winter["sunrise"]);
    assert!((long - 5.6).abs() < 0.15, "{long}");
    let (w, of) = (hours(&winter), hours(&day("2026-06-21")));
    assert_eq!(w.len(), 18);
    // some windows have the whole of that day, some none of it, and those have the sun in summer
    assert!(w.iter().any(|h| (h - long).abs() < 0.1) && w.contains(&0.0), "{w:?}");
    assert!(w.iter().zip(&of).filter(|(a, _)| **a == 0.0).any(|(_, b)| *b > 3.0), "{of:?}");
    let one = winter["windows"][0]["guid"].clone();
    assert_eq!(ok(s, json!({"op": "sun", "date": "2026-12-21", "lat": 60, "lon": 30, "guid": one}))["total"], 1);
    for wrong in ["2026-02-30", "21.12.2026", ""] {
        assert_eq!(call(s, json!({"op": "sun", "date": wrong, "lat": 60, "lon": 30}))["error"]["reason"], "param_bad_value", "{wrong}");
    }
    cb_close(s);
}
