// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Phase 5, part A: the agent's `view` of a huge drawing. Device finding: in example_2018.dwg five far entities make
// the extents millions of units wide, so the whole real drawing became "three lines" in the picture. `view` now
// fits to the bulk of the geometry (request `fit`: "auto" = default, "all" = the honest full extents) and tells
// about it in `fit` (mode, bbox, full_bbox, hidden_elements) and with a note in the picture.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use cadbridge::raster::png::decode_png_rgb;
use cadbridge::view::unpack;
use cadbridge::{cb_call, cb_call_bytes, cb_close, cb_free_bytes, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null(), "bridge returned a null string");
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

fn open(rel: &str) -> u64 {
    let path = data(rel);
    assert!(path.exists(), "fixture missing: {rel} (run tests/data/fetch_samples.py)");
    let raw = take(cb_open(c(path.to_str().unwrap()).as_ptr()));
    raw.parse::<u64>().unwrap_or_else(|_| panic!("cb_open({rel}) failed: {raw}"))
}

fn call(id: u64, req: &Value) -> Value {
    let raw = take(cb_call(id, c(&req.to_string()).as_ptr()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("reply is not JSON ({e}): {raw}"))
}

/// `view` through cb_call_bytes: (json, rgb, width, height).
fn view(id: u64, req: Value) -> (Value, Vec<u8>, usize, usize) {
    let mut req = req;
    req["op"] = json!("view");
    let buf = cb_call_bytes(id, c(&req.to_string()).as_ptr());
    let b = if buf.ptr.is_null() || buf.len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec()
    };
    cb_free_bytes(buf);
    assert!(!b.is_empty(), "view returned no bytes: {}", call(id, &req));
    let parts = unpack(&b).expect("bundle");
    let json: Value = serde_json::from_slice(parts[0]).unwrap();
    let names: Vec<&str> = json["parts"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    let png = names.iter().position(|x| *x == "png").expect("png part");
    let (w, h, rgb) = decode_png_rgb(parts[png]).expect("png decodes");
    (json, rgb, w, h)
}

const BACKGROUND: [u8; 3] = [0xEE, 0xF1, 0xF5];

fn ink_share(rgb: &[u8]) -> f64 {
    let n = rgb.len() / 3;
    let ink = rgb.chunks(3).filter(|p| [p[0], p[1], p[2]] != BACKGROUND).count();
    ink as f64 / n as f64
}

fn box6(v: &Value) -> Vec<f64> {
    v.as_array().expect("bbox array").iter().map(|x| x.as_f64().unwrap()).collect()
}

#[test]
fn huge_drawing_is_fitted_to_its_bulk() {
    for rel in ["roundtrip/example_2018.dwg", "roundtrip/example_2000.dwg"] {
        let id = open(rel);
        let (j, rgb, w, h) = view(id, json!({"size": [800, 600]}));
        assert_eq!((w, h), (800, 600));
        let fit = &j["fit"];
        assert_eq!(fit["mode"], "core", "{rel}: {fit}");
        assert!(fit["hidden_elements"].as_u64().unwrap() > 0, "{rel}: {fit}");
        let (core, full) = (box6(&fit["bbox"]), box6(&fit["full_bbox"]));
        let diag = |b: &[f64]| ((b[3] - b[0]).powi(2) + (b[4] - b[1]).powi(2) + (b[5] - b[2]).powi(2)).sqrt();
        assert!(diag(&full) > 8.0 * diag(&core), "{rel}: not a real outlier case: {fit}");
        // before the fix ortho_height was ~2.7 million; the real drawing is about 20 000 units wide
        let oh = j["camera"]["ortho_height"].as_f64().unwrap();
        assert!(oh < 100_000.0, "{rel}: the camera is still fitted to the outliers: {oh}");
        // only the few stray objects are left out, not the drawing (the first attempt weighted by vertices and
        // framed one dense solid, hiding 211 of 215 elements)
        let hidden = fit["hidden_elements"].as_u64().unwrap();
        assert!(hidden <= 10, "{rel}: too much is left out of the frame: {fit}");
        // the drawing is visible: more than a few lines (before: 3 lines = ~0.1 % of the picture)
        assert!(ink_share(&rgb) > 0.002, "{rel}: the picture is almost empty: {}", ink_share(&rgb));
        cb_close(id);
    }
}

#[test]
fn fit_all_keeps_the_honest_extents() {
    let id = open("roundtrip/example_2018.dwg");
    let (j, _rgb, _w, _h) = view(id, json!({"size": [200, 150], "fit": "all"}));
    assert_eq!(j["fit"]["mode"], "all");
    assert_eq!(j["fit"]["hidden_elements"], 0);
    assert!(j["camera"]["ortho_height"].as_f64().unwrap() > 1.0e6);
    cb_close(id);
}

#[test]
fn bad_fit_value_is_bad_args() {
    let id = open("roundtrip/example_2018.dwg");
    let v = call(id, &json!({"op": "view", "fit": "tight"}));
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "bad_args");
    cb_close(id);
}

#[test]
fn ordinary_files_are_not_touched() {
    for rel in [
        "mep_dwg/SONSBEEK-BG Water+Gas+CV.dwg",
        "mep_dwg/SONSBEEK-V1 Sparingen.dwg",
        "roundtrip/Point.dwg",
        "ref_ifc/AC20-FZK-Haus.ifc",
        "mep_ifc/Clinic_HVAC.ifc",
        "dxf_features/3dface.dxf",
    ] {
        let id = open(rel);
        let (j, _rgb, _w, _h) = view(id, json!({"size": [200, 150]}));
        assert_eq!(j["fit"]["mode"], "all", "{rel}: {}", j["fit"]);
        assert_eq!(j["fit"]["hidden_elements"], 0, "{rel}");
        cb_close(id);
    }
}

#[test]
fn view_set_uses_the_same_fit() {
    let id = open("roundtrip/example_2018.dwg");
    let v = call(id, &json!({"op": "view_set", "kind": "overview"}));
    // view_set may be refused for a drawing; when it works it must not be fitted to the outliers
    if v["ok"] == true {
        let fit = &v["data"]["fit"];
        if !fit.is_null() {
            assert_eq!(fit["mode"], "core", "{fit}");
        }
    }
    cb_close(id);
}
