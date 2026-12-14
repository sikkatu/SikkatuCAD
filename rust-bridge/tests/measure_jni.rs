// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The numbers of a measurement (`measure_points`) as the app asks for them: through `cb_call` with the session of
// the open drawing (DrawingEditor.measurePoints), not through the global entry that needs no session.
use std::ffi::{CStr, CString};

use cadbridge::api_global::cb_api_call;
use cadbridge::{cb_call, cb_free_string};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null());
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

#[test]
fn the_app_gets_the_numbers_of_a_measurement_through_its_session() {
    let req = CString::new(r#"{"op":"new_dxf","units":"mm"}"#).unwrap();
    let raw = take(cb_api_call(req.as_ptr(), 0));
    let reply: Value = serde_json::from_str(raw.split_once(' ').unwrap().1).unwrap();
    let session = reply["data"]["session"].as_u64().expect("data.session");

    let ask = |req: Value| -> Value {
        let c = CString::new(req.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(session, c.as_ptr()))).unwrap()
    };
    let d = ask(json!({"op":"measure_points","session":session,"kind":"distance","points":[[0,0],[3,4]]}));
    assert_eq!(d["ok"], true, "{d}");
    assert_eq!(d["data"]["distance"], 5.0, "{d}");
    let a = ask(json!({"op":"measure_points","session":session,"kind":"angle","points":[[1,0],[0,0],[0,1]]}));
    assert_eq!(a["ok"], true, "{a}");
    assert!((a["data"]["degrees"].as_f64().unwrap() - 90.0).abs() < 1e-9, "{a}");
    let s = ask(json!({"op":"measure_points","session":session,"kind":"area","points":[[0,0],[4,0],[4,3],[0,3]]}));
    assert_eq!(s["ok"], true, "{s}");
    assert_eq!(s["data"]["area"], 12.0, "{s}");
    assert_eq!(s["data"]["perimeter"], 14.0, "{s}");
}

/// The 3D viewer measures an IFC model through the session of that model, with points of three numbers.
#[test]
fn the_viewer_measures_in_space_through_the_session_of_an_ifc_model() {
    let req = CString::new(r#"{"op":"new_ifc","name":"M","units":"m","storeys":[{"name":"L1","elevation":0.0}]}"#).unwrap();
    let raw = take(cb_api_call(req.as_ptr(), 0));
    let reply: Value = serde_json::from_str(raw.split_once(' ').unwrap().1).unwrap();
    let session = reply["data"]["session"].as_u64().expect("data.session");

    let ask = |req: Value| -> Value {
        let c = CString::new(req.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(session, c.as_ptr()))).unwrap()
    };
    let d = ask(json!({"op":"measure_points","session":session,"kind":"distance","points":[[0,0,0],[1,2,2]]}));
    assert_eq!(d["ok"], true, "{d}");
    assert_eq!(d["data"]["distance"], 3.0, "{d}");
    assert_eq!(d["data"]["dz"], 2.0, "{d}");
    let a = ask(json!({"op":"measure_points","session":session,"kind":"angle","points":[[1,0,0],[0,0,0],[0,0,2]]}));
    assert!((a["data"]["degrees"].as_f64().unwrap() - 90.0).abs() < 1e-9, "{a}");
    let s = ask(json!({"op":"measure_points","session":session,"kind":"area","points":[[0,0,0],[4,0,0],[4,0,3],[0,0,3]]}));
    assert_eq!(s["data"]["area"], 12.0, "{s}");
    assert_eq!(s["data"]["flatness"], 0.0, "{s}");
    let mixed = ask(json!({"op":"measure_points","session":session,"kind":"distance","points":[[0,0,0],[1,1]]}));
    assert_eq!(mixed["ok"], false, "{mixed}");
    assert_eq!(mixed["error"]["code"], "bad_args", "{mixed}");
}
