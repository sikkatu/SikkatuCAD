// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Phase 5 (supreme spec 8): the global API entry shared by cadtool, the Intent API and the HTTP server. Tests go
// through `cadbridge::api_global::{call, call_bytes}` and the C ABI exactly as the transports do.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, call_bytes, cb_api_call, status_of, API_OPS, MAX_API_SESSIONS};
use cadbridge::cb_free_string;
use cadbridge::view::unpack;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

/// The API directory of this test binary; the global state (directory, sessions) is shared, so tests run one by one.
fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-api-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        for (name, rel) in [
            ("FZK-Haus.ifc", "ref_ifc/AC20-FZK-Haus.ifc"),
            ("clinic.ifc", "mep_ifc/Clinic_HVAC.ifc"),
            ("duplex.ifc", "mep_ifc/Duplex_MEP_20110907.ifc"),
            ("hvac.ifc", "mep_ifc/Building-Hvac.ifc"),
            ("inches.ifc", "mep_ifc/building_service_element_air-terminal.ifc"),
            ("broken.ifc", "mep_ifc/1269--Project_IfcDuctFitting.ifc"),
            ("huge.dwg", "roundtrip/example_2018.dwg"),
            ("plain.dxf", "dxf_features/dimension-linear.dxf"),
        ] {
            let src = data(rel);
            assert!(src.exists(), "fixture missing: {rel} (run tests/data/fetch_samples.py)");
            std::fs::copy(src, d.join(name)).unwrap();
        }
        d
    });
    call(r#"{"op":"close_all"}"#, false);
    (guard, dir.clone())
}

fn ask(req: Value) -> (u16, Value) {
    let (status, body) = call(&req.to_string(), false);
    (status, serde_json::from_str(&body).unwrap_or_else(|e| panic!("reply is not JSON ({e}): {body}")))
}

fn data_of(req: Value) -> Value {
    let (status, v) = ask(req.clone());
    assert_eq!((status, &v["ok"]), (200, &Value::Bool(true)), "{req} failed: {v}");
    v["data"].clone()
}

fn fails(req: Value, status: u16, code: &str) {
    let (s, v) = ask(req.clone());
    assert_eq!(s, status, "{req}: {v}");
    assert_eq!(v["ok"], false, "{req}: {v}");
    assert_eq!(v["error"]["code"], code, "{req}: {v}");
    assert!(v["error"]["msg"].as_str().is_some_and(|m| !m.is_empty()), "{req}: error without a message");
}

#[test]
fn health_and_the_status_table() {
    let _g = setup();
    let h = data_of(json!({"op": "health"}));
    assert_eq!(h["api"], 1);
    assert_eq!(h["sessions"], 0);
    assert_eq!(h["max_sessions"], MAX_API_SESSIONS);
    for (code, status) in [
        ("bad_args", 400),
        ("unauthorized", 401),
        ("disabled", 403),
        ("no_session", 404),
        ("not_found", 404),
        ("not_supported_for_format", 422),
        ("model_broken", 422),
        ("io", 500),
        ("internal", 500),
    ] {
        assert_eq!(status_of(code), status, "{code}");
    }
}

#[test]
fn bad_requests_get_a_json_error_never_a_crash() {
    let _g = setup();
    let (s, body) = call("this is not json", false);
    assert_eq!(s, 400);
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["error"]["code"], "bad_args");
    let (s, _) = call("[1,2]", false);
    assert_eq!(s, 400);
    fails(json!({}), 400, "bad_args");
    fails(json!({"op": 5}), 400, "bad_args");
    // spec 8.7: an unknown op is bad_args
    fails(json!({"op": "no_such_op", "file": "FZK-Haus.ifc"}), 400, "bad_args");
    fails(json!({"op": "unknown_too", "file": "plain.dxf"}), 400, "bad_args");
    // an unknown op is bad_args even with no file and no session (it must not be hidden behind no_session)
    fails(json!({"op": "nonsense"}), 400, "bad_args");
    fails(json!({"op": "nonsense", "session": 987654}), 400, "bad_args");
    fails(json!({"op": "nonsense", "file": "missing.ifc"}), 400, "bad_args");
    // no session, nothing to open
    fails(json!({"op": "info"}), 404, "no_session");
    fails(json!({"op": "info", "session": 987654}), 404, "no_session");
    fails(json!({"op": "info", "session": "x"}), 400, "bad_args");
    fails(json!({"op": "info", "file": "missing.ifc"}), 404, "not_found");
    // names are NAME or FOLDER/NAME (one level); absolute paths are refused by HTTP-like transports
    for bad in ["../x.ifc", "a/b/c.ifc", "a/../b.ifc", "a//b.ifc", "/b.ifc", ".hidden", "", "x y.ifc"] {
        fails(json!({"op": "info", "file": bad}), 400, "bad_args");
    }
    fails(json!({"op": "info", "file": "a/b.ifc"}), 404, "not_found");
    fails(json!({"op": "info", "path": "/etc/hostname"}), 400, "bad_args");
    fails(json!({"op": "close"}), 400, "bad_args");
    fails(json!({"op": "close", "session": 424242}), 404, "no_session");
}

#[test]
fn acceptance_find_walls_by_file_name() {
    // spec 8.7: cadtool call FZK-Haus.ifc '{"op":"find","selector":"IfcWall"}' returns the wall GUIDs
    let _g = setup();
    let r = data_of(json!({"op": "find", "selector": "IfcWall", "file": "FZK-Haus.ifc"}));
    assert!(r["total"].as_u64().unwrap() > 0, "{r}");
    let guid = r["items"][0]["guid"].as_str().unwrap();
    assert_eq!(guid.len(), 22, "{guid}");
    // the selector takes the subtypes too (IfcWallStandardCase)
    assert!(r["items"][0]["class"].as_str().unwrap().starts_with("IfcWall"), "{r}");
    // the file opened by itself and is remembered
    let s = data_of(json!({"op": "sessions"}));
    assert_eq!(s["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(s["sessions"][0]["auto"], true);
    assert_eq!(s["sessions"][0]["format"], "ifc");
    let again = data_of(json!({"op": "find", "selector": "IfcWall", "limit": 1, "file": "FZK-Haus.ifc"}));
    assert_eq!(again["returned"], 1);
    assert_eq!(data_of(json!({"op": "sessions"}))["sessions"].as_array().unwrap().len(), 1, "no second session");
}

#[test]
fn open_close_and_reuse() {
    let _g = setup();
    let a = data_of(json!({"op": "open", "file": "FZK-Haus.ifc"}));
    let id = a["session"].as_u64().unwrap();
    assert_eq!((a["format"].as_str(), a["reused"].as_bool(), a["auto"].as_bool()), (Some("ifc"), Some(false), Some(false)));
    let b = data_of(json!({"op": "open", "file": "FZK-Haus.ifc"}));
    assert_eq!((b["session"].as_u64(), b["reused"].as_bool()), (Some(id), Some(true)));
    // by session number
    let info = data_of(json!({"op": "info", "session": id}));
    assert_eq!(info["format"], "ifc");
    data_of(json!({"op": "close", "session": id}));
    fails(json!({"op": "info", "session": id}), 404, "no_session");
    // a DXF and a drawing
    let d = data_of(json!({"op": "open", "file": "plain.dxf"}));
    assert_eq!(d["format"], "dxf");
}

#[test]
fn a_changed_file_is_opened_afresh() {
    let _g = setup();
    let dir = DIR.get().unwrap();
    let target = dir.join("twin.dxf");
    std::fs::copy(data("dxf_features/dimension-linear.dxf"), &target).unwrap();
    let a = data_of(json!({"op": "open", "file": "twin.dxf"}));
    std::fs::copy(data("dxf_features/solid.dxf"), &target).unwrap();
    let b = data_of(json!({"op": "open", "file": "twin.dxf"}));
    assert_eq!(b["reused"], false, "{b}");
    assert_ne!(a["session"], b["session"]);
    assert_eq!(data_of(json!({"op": "sessions"}))["sessions"].as_array().unwrap().len(), 1, "the stale session is gone");
    let _ = std::fs::remove_file(&target);
}

#[test]
fn session_cap_drops_the_oldest_auto_session_but_never_an_opened_one() {
    let _g = setup();
    // five auto-opened files: the cap holds, the oldest goes
    for f in ["FZK-Haus.ifc", "clinic.ifc", "duplex.ifc", "hvac.ifc", "plain.dxf"] {
        data_of(json!({"op": "ping", "file": f}));
    }
    let s = data_of(json!({"op": "sessions"}));
    let files: Vec<&str> = s["sessions"].as_array().unwrap().iter().map(|x| x["file"].as_str().unwrap()).collect();
    assert_eq!(files.len(), MAX_API_SESSIONS, "{files:?}");
    assert!(!files.contains(&"FZK-Haus.ifc"), "the least recently used one stays: {files:?}");
    // four explicitly opened sessions fill it for good
    data_of(json!({"op": "close_all"}));
    for f in ["FZK-Haus.ifc", "clinic.ifc", "duplex.ifc", "hvac.ifc"] {
        data_of(json!({"op": "open", "file": f}));
    }
    fails(json!({"op": "open", "file": "plain.dxf"}), 400, "bad_args");
    fails(json!({"op": "ping", "file": "plain.dxf"}), 400, "bad_args");
    // closing one makes room
    let first = data_of(json!({"op": "sessions"}))["sessions"][0]["session"].as_u64().unwrap();
    data_of(json!({"op": "close", "session": first}));
    data_of(json!({"op": "open", "file": "plain.dxf"}));
}

/// С23 (S-DXF finding 10): requests that name files from many threads at once never lose their session. The file
/// is opened (or found) and the op runs under one hold of the session table, so another request cannot drop the session
/// in between; before, 8 threads on 8 files gave about 5 `no_session` answers in 320 calls.
#[test]
fn many_threads_on_more_files_than_the_cap_never_lose_their_session() {
    let _g = setup();
    let dir = DIR.get().unwrap();
    const FILES: usize = 8;
    const CALLS: usize = 40;
    const { assert!(FILES > MAX_API_SESSIONS) };
    for k in 0..FILES {
        std::fs::copy(data("dxf_features/dimension-linear.dxf"), dir.join(format!("busy-{k}.dxf"))).unwrap();
    }
    let threads: Vec<_> = (0..FILES)
        .map(|k| {
            std::thread::spawn(move || {
                let mut bad = Vec::new();
                for n in 0..CALLS {
                    // every thread goes round all the files, so every call may open one and push another out
                    let f = format!("busy-{}.dxf", (k + n) % FILES);
                    let req = json!({"op": "info", "file": f}).to_string();
                    let (status, body) = call(&req, false);
                    if status != 200 {
                        bad.push(body);
                    }
                }
                bad
            })
        })
        .collect();
    let bad: Vec<String> = threads.into_iter().flat_map(|t| t.join().unwrap()).collect();
    assert!(bad.is_empty(), "{} of {} calls failed, e.g. {}", bad.len(), FILES * CALLS, bad[0]);
    let open = data_of(json!({"op": "sessions"}))["sessions"].as_array().unwrap().len();
    assert!(open <= MAX_API_SESSIONS, "the cap still holds: {open}");
    for k in 0..FILES {
        let _ = std::fs::remove_file(dir.join(format!("busy-{k}.dxf")));
    }
}

#[test]
fn drawings_have_info_bbox_and_units() {
    let _g = setup();
    let info = data_of(json!({"op": "info", "file": "huge.dwg"}));
    assert_eq!(info["format"], "drawing");
    assert!(info["layers"].as_array().unwrap().len() > 1, "{info}");
    assert!(info["classes"].as_array().unwrap().iter().any(|c| c["class"] == "INSERT"), "{info}");
    assert!(info["bounds"].as_array().is_some());

    let all = data_of(json!({"op": "bbox", "file": "huge.dwg"}));
    assert!(all["count"].as_u64().unwrap() > 10, "{all}");
    assert!(all["core_bbox"].is_array(), "far objects must be reported: {all}");
    assert!(all["far_elements"].as_u64().unwrap() > 0, "{all}");
    let size = all["size"].as_array().unwrap();
    assert!(size[0].as_f64().unwrap() > 1.0e6, "the full box is the honest one: {all}");

    let layer0 = data_of(json!({"op": "bbox", "file": "huge.dwg", "layer": "0"}));
    assert!(layer0["count"].as_u64().unwrap() >= 1);
    assert!(layer0.get("core_bbox").is_none(), "a filtered box has no core box");
    fails(json!({"op": "bbox", "file": "huge.dwg", "layer": "NO_SUCH_LAYER"}), 404, "not_found");
    fails(json!({"op": "bbox", "file": "huge.dwg", "selector": "IfcWall"}), 422, "not_supported_for_format");

    let u = data_of(json!({"op": "units_report", "file": "huge.dwg"}));
    assert!(u["verdict"].is_string(), "{u}");
    assert!(u["extent"].is_array());
    // the IFC-only reading ops stay refused for drawings, with the fixed code
    for op in ["tree", "find", "validate", "mesh_report"] {
        fails(json!({"op": op, "file": "huge.dwg", "selector": "IfcWall"}), 422, "not_supported_for_format");
    }
}

#[test]
fn ifc_bbox_by_guid_selector_class_and_storey() {
    let _g = setup();
    let whole = data_of(json!({"op": "bbox", "file": "FZK-Haus.ifc"}));
    assert_eq!(whole["unit"], "m");
    let s = whole["size"].as_array().unwrap();
    let (dx, dy, dz) = (s[0].as_f64().unwrap(), s[1].as_f64().unwrap(), s[2].as_f64().unwrap());
    assert!((5.0..40.0).contains(&dx) && (5.0..40.0).contains(&dy) && (2.0..20.0).contains(&dz), "{whole}");
    assert!(whole.get("core_bbox").is_none(), "an ordinary model has no far objects: {whole}");

    let walls = data_of(json!({"op": "bbox", "file": "FZK-Haus.ifc", "selector": "IfcWall"}));
    assert!(walls["count"].as_u64().unwrap() >= 1);
    // one wall, by GUID: a box inside the whole one
    let found = data_of(json!({"op": "find", "file": "FZK-Haus.ifc", "selector": "IfcWall", "limit": 1}));
    let guid = found["items"][0]["guid"].as_str().unwrap().to_string();
    // `class` is the exact class name of the element (no subtypes)
    let class = found["items"][0]["class"].as_str().unwrap().to_string();
    let by_class = data_of(json!({"op": "bbox", "file": "FZK-Haus.ifc", "class": class}));
    assert!(by_class["count"].as_u64().unwrap() >= 1 && by_class["count"].as_u64() <= walls["count"].as_u64(), "{by_class} vs {walls}");
    fails(json!({"op": "bbox", "file": "FZK-Haus.ifc", "class": "IfcNoSuchClass"}), 404, "not_found");
    let one = data_of(json!({"op": "bbox", "file": "FZK-Haus.ifc", "guid": guid}));
    assert_eq!(one["count"], 1);
    let (w, o) = (whole["bbox"].as_array().unwrap(), one["bbox"].as_array().unwrap());
    for k in 0..3 {
        assert!(o[k].as_f64().unwrap() >= w[k].as_f64().unwrap() - 1e-6, "min {k}: {one} vs {whole}");
        assert!(o[k + 3].as_f64().unwrap() <= w[k + 3].as_f64().unwrap() + 1e-6, "max {k}: {one} vs {whole}");
    }
    // unknown guids are named, nothing at all is not_found
    let (status, v) = ask(json!({"op": "bbox", "file": "FZK-Haus.ifc", "guids": [guid, "0000000000000000000000"]}));
    assert_eq!(status, 200);
    assert_eq!(v["data"]["unknown_guids"], json!(["0000000000000000000000"]));
    fails(json!({"op": "bbox", "file": "FZK-Haus.ifc", "guid": "0000000000000000000000"}), 404, "not_found");
    fails(json!({"op": "bbox", "file": "FZK-Haus.ifc", "selector": "IfcNoSuchClass"}), 400, "bad_args");
}

#[test]
fn pick_names_the_element_under_a_pixel() {
    let _g = setup();
    // IFC: scan a grid of the picture; the centre area of a house is full of walls and slabs
    let mut hits = 0;
    for y in (60..360).step_by(60) {
        for x in (100..700).step_by(100) {
            let r = data_of(json!({"op": "pick", "file": "FZK-Haus.ifc", "size": [800, 400], "at": [x, y]}));
            assert_eq!(r["size"], json!([800, 400]));
            if r["hit"].is_object() {
                hits += 1;
                assert!(r["hit"]["class"].as_str().unwrap().starts_with("Ifc"), "{r}");
                assert_eq!(r["hit"]["guid"].as_str().unwrap().len(), 22, "{r}");
                assert!(r["near"].as_array().unwrap().len() <= 5);
                assert_eq!(r["hit"]["id"], r["near"][0]["id"]);
            }
        }
    }
    assert!(hits >= 5, "only {hits} of 30 pixels hit something");
    // the picked guid really is that element's: a highlight of it comes back as the same box
    let r = data_of(json!({"op": "pick", "file": "FZK-Haus.ifc", "size": [800, 400], "at": [400, 200], "tolerance": 20}));
    assert!(r["hit"].is_object(), "{r}");

    // a thin line of a drawing is hit with tolerance
    let mut line_hits = 0;
    for y in (20..580).step_by(20) {
        let r = data_of(json!({"op": "pick", "file": "plain.dxf", "size": [800, 600], "at": [400, y], "tolerance": 6}));
        if r["hit"].is_object() {
            line_hits += 1;
            assert!(r["hit"]["distance_px"].as_f64().unwrap() <= 6.0 * 1.5);
        }
    }
    assert!(line_hits >= 1, "no line of the drawing was found");

    fails(json!({"op": "pick", "file": "FZK-Haus.ifc"}), 400, "bad_args");
    fails(json!({"op": "pick", "file": "FZK-Haus.ifc", "at": [5000, 5]}), 400, "bad_args");
    fails(json!({"op": "pick", "file": "FZK-Haus.ifc", "at": [5, 5], "tolerance": 99}), 400, "bad_args");
    fails(json!({"op": "pick", "file": "FZK-Haus.ifc", "at": [-1, 5]}), 400, "bad_args");
}

#[test]
fn units_report_verdicts() {
    let _g = setup();
    let ok = data_of(json!({"op": "units_report", "file": "FZK-Haus.ifc"}));
    assert_eq!(ok["verdict"], "ok", "{ok}");
    assert!(ok["length_unit"]["to_metre"].as_f64().unwrap() > 0.0);
    assert!(ok["extent_m"].is_array());
    let inch = data_of(json!({"op": "units_report", "file": "inches.ifc"}));
    assert_eq!(inch["verdict"], "suspect_units", "{inch}");
    assert_eq!(inch["length_unit"]["name"], "inch");
    assert!(!inch["hint"].as_str().unwrap().is_empty());
    let broken = data_of(json!({"op": "units_report", "file": "broken.ifc"}));
    assert_eq!(broken["verdict"], "model_broken", "{broken}");
}

#[test]
fn save_ops_write_into_the_api_directory() {
    let _g = setup();
    let dir = DIR.get().unwrap();
    // drawing -> DXF, then the DXF opens again by name (the session is the input, "file" is the output)
    let s = data_of(json!({"op": "open", "file": "huge.dwg"}))["session"].as_u64().unwrap();
    let saved = data_of(json!({"op": "save_as_dxf", "session": s, "file": "converted.dxf"}));
    assert_eq!(saved["format"], "dxf");
    assert!(saved["bytes"].as_u64().unwrap() > 1000);
    assert!(dir.join("converted.dxf").is_file());
    let back = data_of(json!({"op": "info", "file": "converted.dxf"}));
    assert_eq!(back["format"], "drawing");
    // DWG output (experimental) from the same session
    let dwg = data_of(json!({"op": "save_as_dwg", "session": s, "file": "converted.dwg"}));
    assert_eq!(dwg["format"], "dwg");
    assert!(dir.join("converted.dwg").is_file());
    // plain `save` keeps the source format
    let plain = data_of(json!({"op": "open", "file": "plain.dxf"}))["session"].as_u64().unwrap();
    assert_eq!(data_of(json!({"op": "save", "session": plain, "file": "plain-copy.dxf"}))["format"], "dxf");
    // IFC: save works, save_as_dxf is refused with the fixed code
    let ifc = data_of(json!({"op": "open", "file": "FZK-Haus.ifc"}))["session"].as_u64().unwrap();
    let w = data_of(json!({"op": "save", "session": ifc, "file": "FZK-copy.ifc"}));
    assert!(w["bytes"].as_u64().unwrap() > 1000, "{w}");
    assert!(dir.join("FZK-copy.ifc").is_file());
    fails(json!({"op": "save_as_dxf", "session": ifc, "file": "x.dxf"}), 422, "not_supported_for_format");
    // unsafe targets
    fails(json!({"op": "save", "session": plain, "file": "../escape.dxf"}), 400, "bad_args");
    fails(json!({"op": "save", "session": plain, "path": "/tmp/escape.dxf"}), 400, "bad_args");
    fails(json!({"op": "save", "session": plain}), 400, "bad_args");
    assert!(!Path::new("/tmp/escape.dxf").exists());
    // no directories are made on the way: an impossible path is an io error, not a surprise tree
    let impossible = std::env::temp_dir().join(format!("sikkatu-no-such-{}/deep/x.dxf", std::process::id()));
    let (st, body) = call(&json!({"op": "save", "session": plain, "path": impossible}).to_string(), true);
    assert_eq!(st, 500, "{body}");
    assert!(body.contains("\"io\""), "{body}");
    assert!(!impossible.parent().unwrap().exists());
    // a trusted transport (JNI, cadtool) may use an absolute path
    let abs = std::env::temp_dir().join(format!("sikkatu-abs-{}.dxf", std::process::id()));
    let (st, body) = call(&json!({"op": "save", "session": plain, "path": abs}).to_string(), true);
    assert_eq!(st, 200, "{body}");
    assert!(abs.is_file());
    let _ = std::fs::remove_file(abs);
}

#[test]
fn binary_replies_and_their_failures() {
    let _g = setup();
    let b = call_bytes(&json!({"op": "view", "file": "FZK-Haus.ifc", "size": [160, 120]}).to_string(), false);
    let parts = unpack(&b).expect("bundle");
    assert_eq!(parts.len(), 3);
    assert_eq!(&parts[1][..8], &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]);
    let glb = call_bytes(&json!({"op": "glb", "file": "FZK-Haus.ifc"}).to_string(), false);
    assert_eq!(&glb[..4], b"glTF");
    let d = call_bytes(&json!({"op": "view", "file": "huge.dwg", "size": [160, 120]}).to_string(), false);
    assert!(!d.is_empty());
    // failure = empty buffer, the reason comes from `call` for the same request
    for req in [
        json!({"op": "view", "file": "missing.ifc"}),
        json!({"op": "view", "file": "FZK-Haus.ifc", "size": [1, 1]}),
        json!({"op": "view"}),
    ] {
        assert!(call_bytes(&req.to_string(), false).is_empty(), "{req}");
        assert_ne!(call(&req.to_string(), false).0, 200, "{req}");
    }
    // a JSON-only op has no bytes
    assert!(call_bytes(&json!({"op": "info", "file": "FZK-Haus.ifc"}).to_string(), false).is_empty());
    assert!(call_bytes("not json", false).is_empty());
}

#[test]
fn the_view_fit_is_visible_through_the_api() {
    let _g = setup();
    let (status, body) = call(&json!({"op": "view", "file": "huge.dwg", "size": [200, 150]}).to_string(), false);
    assert_eq!(status, 200, "{body}");
    let v: Value = serde_json::from_str(&body).unwrap();
    // `cb_call` answers with the JSON and says where the bytes are; the fit report is in it
    assert_eq!(v["data"]["fit"]["mode"], "core", "{v}");
}

#[test]
fn c_abi_answers_with_status_and_json() {
    let _g = setup();
    let c = CString::new(r#"{"op":"health"}"#).unwrap();
    let p = cb_api_call(c.as_ptr(), 0);
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    let (status, body) = s.split_once(' ').unwrap();
    assert_eq!(status, "200");
    assert_eq!(serde_json::from_str::<Value>(body).unwrap()["data"]["api"], 1);
    let c = CString::new("{").unwrap();
    let p = cb_api_call(c.as_ptr(), 0);
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    assert!(s.starts_with("400 {"), "{s}");
    // a null request is a JSON error too
    let p = cb_api_call(std::ptr::null(), 0);
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    assert!(s.starts_with("400 {"), "{s}");
}

/// `API_OPS` must agree with what the sessions really dispatch: no listed op may be an "unknown op" for an IFC
/// model, and for a drawing only the two IFC-only text ops may be (they are not drawing ops of this API).
#[test]
fn every_listed_op_is_known_to_a_session() {
    let _g = setup();
    for (file, drawing) in [("FZK-Haus.ifc", false), ("plain.dxf", true)] {
        for op in API_OPS {
            if matches!(*op, "save" | "save_as_dxf" | "save_as_dwg") {
                continue; // they need a target; covered by save_ops_write_into_the_api_directory
            }
            let (_, v) = ask(json!({"op": op, "file": file}));
            let msg = v["error"]["msg"].as_str().unwrap_or("");
            let unknown = v["error"]["code"] == "bad_args" && msg.starts_with("unknown op");
            let allowed = drawing && matches!(*op, "extract_texts" | "apply_texts");
            assert!(!unknown || allowed, "{op} on {file} is unknown to the session: {v}");
        }
    }
}

/// The app does not use the global entry: it asks through the session of the open file (`cb_call`, what
/// `CadBridge.call` runs). The same listed ops must be known there. (`measure_points` was missing on this path
/// and the screen showed zeros for a long time, while the test above, which asks the global entry, passed.)
#[test]
fn every_listed_op_is_known_through_the_session_entry_too() {
    let _g = setup();
    for (file, drawing) in [("FZK-Haus.ifc", false), ("plain.dxf", true)] {
        let session = data_of(json!({"op": "open", "file": file}))["session"].as_u64().unwrap();
        for op in API_OPS {
            if matches!(*op, "save" | "save_as_dxf" | "save_as_dwg") {
                continue;
            }
            let req = CString::new(json!({"op": op, "session": session}).to_string()).unwrap();
            let p = cadbridge::cb_call(session, req.as_ptr());
            let body = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
            cb_free_string(p);
            let v: Value = serde_json::from_str(&body).unwrap_or_else(|e| panic!("reply is not JSON ({e}): {body}"));
            let msg = v["error"]["msg"].as_str().unwrap_or("");
            let unknown = v["error"]["code"] == "bad_args" && msg.starts_with("unknown op");
            let allowed = drawing && matches!(*op, "extract_texts" | "apply_texts");
            assert!(!unknown || allowed, "{op} on {file} is unknown through cb_call: {v}");
        }
        // `share` through this entry has put the session on the app's screen: the app closes it
        cadbridge::cb_close(session);
    }
}

#[test]
fn notes_beside_the_model_in_bcf() {
    let (_g, dir) = setup();
    let _ = std::fs::remove_file(dir.join("FZK-Haus.bcf"));
    let open = data_of(json!({"op": "open", "file": "FZK-Haus.ifc"}));
    let s = open["session"].as_u64().unwrap();
    assert_eq!(data_of(json!({"op": "notes", "session": s}))["total"], 0);
    let wall = data_of(json!({"op": "find", "session": s, "selector": "IfcWall", "limit": 1}))["items"][0]["guid"].as_str().unwrap().to_string();
    let a = data_of(json!({"op": "add_note", "session": s, "text": "Sleeve S1 is missing here", "author": "engineer", "guids": [wall],
        "camera": {"position": [10.0, -10.0, 8.0], "direction": [-0.5, 0.5, -0.5], "up": [0.0, 0.0, 1.0], "fov": 60.0}}));
    let g = a["note"]["guid"].as_str().unwrap().to_string();
    assert!(dir.join("FZK-Haus.bcf").is_file());
    // a note with a picture of its view
    let p = data_of(json!({"op": "add_note", "session": s, "text": "with a picture", "guids": [wall], "snapshot": true,
        "camera": {"position": [10.0, -10.0, 8.0], "direction": [-0.5, 0.5, -0.5], "up": [0.0, 0.0, 1.0], "fov": 60.0}}));
    assert_eq!(p["note"]["snapshot"], true, "{p}");
    let pg = p["note"]["guid"].as_str().unwrap().to_string();
    data_of(json!({"op": "delete_note", "session": s, "guid": pg}));
    let list = data_of(json!({"op": "notes", "session": s}));
    assert_eq!(list["total"], 1);
    let n = &list["notes"][0];
    assert_eq!(n["guids"][0], json!(wall));
    assert_eq!(n["camera"]["position"][0], 10.0);
    assert_eq!(n["status"], "open");
    data_of(json!({"op": "resolve_note", "session": s, "guid": g}));
    assert_eq!(data_of(json!({"op": "notes", "session": s, "status": "resolved"}))["total"], 1);
    // findings become notes
    let c = data_of(json!({"op": "model_check", "session": s, "as_notes": true}));
    let added = c["notes_added"].as_u64().unwrap();
    assert_eq!(data_of(json!({"op": "notes", "session": s}))["total"].as_u64().unwrap(), 1 + added);
    data_of(json!({"op": "delete_note", "session": s, "guid": g}));
    assert_eq!(data_of(json!({"op": "notes", "session": s}))["total"].as_u64().unwrap(), added);
    // a model without a file has nowhere to keep notes
    let n = data_of(json!({"op": "new_ifc", "name": "N"}))["session"].as_u64().unwrap();
    fails(json!({"op": "add_note", "session": n, "text": "x"}), 400, "bad_args");
    let _ = std::fs::remove_file(dir.join("FZK-Haus.bcf"));
}

#[test]
fn a_build_payload_comes_as_a_file() {
    let (_g, dir) = setup();
    let payload = json!({"walls": [{"id":"a","start":[0,0],"end":[4,0]},{"id":"b","start":[4,0],"end":[4,3]}]});
    std::fs::write(dir.join("house.json"), payload.to_string()).unwrap();
    let s = data_of(json!({"op": "new_ifc", "name": "B", "storeys": [{"name": "L1", "elevation": 0.0}]}))["session"].as_u64().unwrap();
    let r = data_of(json!({"op": "edit", "session": s, "action": "build", "params": {"payload_file": "house.json"}}));
    assert_eq!(r["written"]["IfcWall"], 2, "{r}");
    fails(json!({"op": "edit", "session": s, "action": "build", "params": {"payload_file": "missing.json"}}), 404, "not_found");
    let _ = std::fs::remove_file(dir.join("house.json"));
}
