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
    assert_eq!(e.0, "bad_request");

    // unknown op
    let e = dispatch(r#"{"op":"nope"}"#, 1, &doc).expect_err("unknown op");
    assert_eq!(e.0, "bad_request");

    // bad json
    let e = dispatch("{oops", 1, &doc).expect_err("bad json");
    assert_eq!(e.0, "bad_json");
}
