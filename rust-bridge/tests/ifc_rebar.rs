// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Reinforcement in the bill of quantities. The sample has 20 bars in a slab, 6 in a cage in a wall, 4 in a beam, 4 in a
// column, 10 in a footing written as one element, 3 bent ones, one whose body is thicker than its words, and a mesh.
use std::ffi::{CStr, CString};

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn bill(path: &std::path::Path, mut request: Value) -> Value {
    let session: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap();
    request["op"] = json!("takeoff");
    request["session"] = json!(session);
    request["max_reply_bytes"] = json!(0);
    let request = CString::new(request.to_string()).unwrap();
    let reply: Value = serde_json::from_str(&take(cb_call(session, request.as_ptr()))).unwrap();
    cb_close(session);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply["data"].clone()
}

fn sample(request: Value) -> Value {
    bill(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rebar.ifc"), request)
}

/// Kilograms in a metre of a bar of `d` millimetres.
fn kg(d: f64) -> f64 {
    std::f64::consts::PI / 4.0 * d * d * 7850.0 / 1e6
}

fn near(got: &Value, want: f64, by: f64) {
    let x = got.as_f64().unwrap_or_else(|| panic!("{got} is no number"));
    assert!((x - want).abs() <= by, "{x} for {want}");
}

#[test]
fn bars_in_a_slab_and_a_wall_are_counted_and_weighed() {
    let bill = sample(json!({}));
    // 20 + 6 + 4 + 4 + 10 bars that lie in something, 3 bent ones, one more, and 24 + 31 of the mesh
    assert_eq!(bill["totals"]["rebar"]["count"], json!(103));
    // the slab and the wall themselves stay what they were
    near(&bill["totals"]["slab"]["volume"], 2.4, 0.001);
    near(&bill["totals"]["wall"]["volume"], 1.5, 0.001);

    let steel = &bill["steel"];
    let of = |grade: &str, d: f64| {
        let rows = steel["rows"].as_array().unwrap();
        rows.iter().find(|r| r["steel"] == grade && (r["diameter"].as_f64().unwrap() - d / 1000.0).abs() < 1e-6).unwrap_or_else(|| panic!("no {grade} {d} in {steel}"))
    };
    // the bars of the slab and of the footing are of one steel and one diameter: 20 of 3.9 m and 10 of 1.4 m
    for (grade, d, count, metres) in [("A500C", 12.0, 30, 92.0), ("A500C", 10.0, 6, 14.4), ("A500C", 16.0, 4, 15.6), ("A500C", 20.0, 4, 11.6), ("B500B", 6.0, 24, 144.0), ("B500B", 5.0, 31, 71.3)] {
        let row = of(grade, d);
        assert_eq!(row["count"], json!(count), "{row}");
        near(&row["length"], metres, 0.001);
        near(&row["mass"], metres * kg(d), 0.001);
    }
    // a bent bar has no word of its length: 0.5 m, a quarter of a circle of 0.1 m and 0.5 m again
    near(&of("A240", 8.0)["length"], 3.0 * (1.0 + 0.05 * std::f64::consts::PI), 0.001);

    // how much steel a cubic metre holds
    near(&steel["in"]["slab"]["per_m3"], 78.0 * kg(12.0) / 2.4, 0.06);
    near(&steel["in"]["wall"]["per_m3"], 14.4 * kg(10.0) / 1.5, 0.06);
    assert_eq!(steel["in"]["footing"]["count"], json!(1));
    near(&steel["mass"], steel["rows"].as_array().unwrap().iter().map(|r| r["mass"].as_f64().unwrap()).sum(), 0.005);
}

#[test]
fn a_bar_whose_body_is_another_than_its_words_is_told() {
    let bill = sample(json!({"kinds": "rebar"}));
    let rows = bill["rows"].as_array().unwrap();
    let odd: Vec<&Value> = rows.iter().filter(|r| r["differ"].is_number()).collect();
    assert_eq!(odd.len(), 1, "{rows:?}");
    // the words are right, the body is what is drawn
    assert_eq!((&odd[0]["diameter"], &odd[0]["differ"]), (&json!(0.014), &json!(1)));
    // ten bars in one element are ten bars of 1.4 m
    assert!(rows.iter().any(|r| r["count"] == json!(10) && r["bar_length"] == json!(1.4)), "{rows:?}");
}

#[test]
fn a_table_of_bars_has_their_mass() {
    let text = sample(json!({"kinds": "rebar", "format": "csv", "waste": 10}))["text"].as_str().unwrap().to_string();
    let mut lines = text.lines();
    let head: Vec<&str> = lines.next().unwrap().split(',').collect();
    for name in ["steel", "bar_length", "mass", "mass_with_waste"] {
        assert!(head.contains(&name), "{name} in {head:?}");
    }
    assert_eq!(lines.count(), 8);
}
