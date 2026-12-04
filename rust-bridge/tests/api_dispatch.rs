// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// api::dispatch tests (review item 17): transport-agnostic JSON request
// dispatch with no JNI knowledge.
use acadrust::document::CadDocument;
use acadrust::entities::{EntityType, Line};
use cadbridge::api::dispatch;

#[test]
fn dispatch_scene_and_ping_and_errors() {
    let mut doc = CadDocument::new();
    doc.add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0)))
        .expect("add line");

    // ping
    let r = dispatch(r#"{"op":"ping"}"#, 7, &doc).expect("ping ok");
    assert_eq!(r["pong"], serde_json::json!(true));
    assert_eq!(r["session"], serde_json::json!(7));

    // scene returns data with prims
    let r = dispatch(r#"{"op":"scene"}"#, 1, &doc).expect("scene ok");
    assert!(r["prims"].as_array().map(|a| a.len()) == Some(1));

    // missing op
    let e = dispatch("{}", 1, &doc).expect_err("missing op must fail");
    assert_eq!(e.0, "bad_args");

    // unknown op
    let e = dispatch(r#"{"op":"nope"}"#, 1, &doc).expect_err("unknown op");
    assert_eq!(e.0, "bad_args");

    // bad json
    let e = dispatch("{oops", 1, &doc).expect_err("bad json");
    assert_eq!(e.0, "bad_args");
}

#[test]
fn cb_call_null_request_returns_json_envelope() {
    let p = cadbridge::cb_call(1, std::ptr::null());
    let s = unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cadbridge::cb_free_string(p);
    let v: serde_json::Value = serde_json::from_str(&s).expect("reply must be JSON");
    assert_eq!(v["ok"], serde_json::json!(false));
    assert_eq!(v["error"]["code"], serde_json::json!("bad_args"));
}
