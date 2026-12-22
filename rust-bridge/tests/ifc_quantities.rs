// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The numbers of `quick_report` are those of the body as it stands: under a roof, pitched, with its openings cut out.
// The expected ones are the volumes that IfcOpenShell 0.9.0 gives for the same elements, and what follows from them.
use std::ffi::{CStr, CString};
use std::path::Path;

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

/// Asks for each element of the model and compares the numbers named.
fn check(file: &str, wanted: &[(&str, &[(&str, f64)])]) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(file);
    if !path.is_file() {
        assert!(std::env::var_os("CI").is_none(), "{file}: run tests/data/fetch_samples.py");
        return;
    }
    let id: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap();
    for (guid, numbers) in wanted {
        let request = CString::new(json!({"op": "quick_report", "session": id, "guid": guid}).to_string()).unwrap();
        let reply: Value = serde_json::from_str(&take(cb_call(id, request.as_ptr()))).unwrap();
        let q = &reply["data"];
        for (key, right) in *numbers {
            let got = q[*key].as_f64().unwrap_or_else(|| panic!("{key}: {reply}"));
            assert!((got - right).abs() < 0.002, "{} {key}: {got}, right {right}", q["name"]);
        }
    }
    cb_close(id);
}

#[test]
fn a_house_of_another_program_is_measured_as_it_stands() {
    check("data/ref_ifc/AC20-FZK-Haus.ifc", &[
        // a gable wall
        ("3VCarUKgH1buLo22Ozxe6J", &[("area_gross", 19.266), ("area_net", 18.481), ("volume", 5.544), ("volume_gross", 5.780)]),
        // a straight wall with three openings: the area is that of its face
        ("16DNNqzfP2thtfaOflvsKA", &[("area_gross", 32.4), ("area_net", 22.826), ("volume", 6.605), ("volume_gross", 9.477)]),
        // a slab with the opening of a staircase
        ("2RGlQk4xH47RHK93zcTzUL", &[("area", 99.836), ("area_gross", 115.64), ("volume", 19.967), ("thickness", 0.2)]),
        // a pitched roof
        ("07Enbsqm9C7AQC9iyBwfSD", &[("area", 82.561), ("area_plan", 71.5), ("volume", 16.512), ("thickness", 0.2)]),
        // a room under it
        ("2dQFggKBb1fOc1CqZDIDlx", &[("area", 107.16), ("volume", 217.532)]),
    ]);
}

#[test]
fn a_roof_of_sikkatu_has_an_area() {
    check("fixtures/sikkatu-house-b.ifc", &[("1TrGBCa4s5EeJGql_Kcenj", &[("area", 55.613), ("area_plan", 50.4), ("volume", 13.903), ("thickness", 0.25)])]);
}
