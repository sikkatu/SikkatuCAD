// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! ТЗ 4, patch 6. While an agent has the core draw a picture of a large model, the screen of the app waits for nothing: not
//! on another file, and not on this one either. And a copy of the work outlives the app.
use std::ffi::{CStr, CString};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cadbridge::api_global::call;
use cadbridge::{cb_call, cb_call_bytes, cb_close, cb_free_bytes, cb_free_string, cb_open};
use serde_json::{json, Value};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn text(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

/// The app opens a file on its own screen.
fn open(path: &std::path::Path) -> u64 {
    let c = CString::new(path.to_str().unwrap()).unwrap();
    text(cb_open(c.as_ptr())).parse().expect("a session")
}

/// The app asks about its own screen.
fn own(session: u64, req: Value) -> Result<Value, Value> {
    let c = CString::new(req.to_string()).unwrap();
    let v: Value = serde_json::from_str(&text(cb_call(session, c.as_ptr()))).unwrap();
    if v["ok"] == true {
        Ok(v["data"].clone())
    } else {
        Err(v["error"].clone())
    }
}

fn bytes(session: u64, req: Value) -> Vec<u8> {
    let c = CString::new(req.to_string()).unwrap();
    let b = cb_call_bytes(session, c.as_ptr());
    let v = unsafe { std::slice::from_raw_parts(b.ptr, b.len) }.to_vec();
    cb_free_bytes(b);
    v
}

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sikkatu-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_picture_for_an_agent_keeps_nobody_waiting() {
    let (model, sheet) = (open(&fixture("sikkatu-house-b.ifc")), open(&fixture("sikkatu-variants.dxf")));
    own(model, json!({"op":"share"})).unwrap();
    let wall = own(model, json!({"op":"find","selector":"IfcWall","limit":1})).unwrap()["items"][0]["guid"].clone();
    // one sheet of pictures of the greatest size there is
    let (started, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (s, d) = (Arc::clone(&started), Arc::clone(&done));
    let agent = std::thread::spawn(move || {
        s.store(true, Ordering::SeqCst);
        let t = Instant::now();
        let (status, body) = call(&json!({"op":"view_set","session":model,"set":"orbit","size":[1180, 1180]}).to_string(), false);
        assert_eq!(status, 200, "{body}");
        d.store(true, Ordering::SeqCst);
        t.elapsed()
    });
    while !started.load(Ordering::SeqCst) {
        std::thread::yield_now();
    }
    std::thread::sleep(Duration::from_millis(30));
    let mut longest = Duration::ZERO;
    let mut rounds = 0;
    while !done.load(Ordering::SeqCst) && rounds < 5 {
        for (session, req) in [
            (sheet, json!({"op":"status"})),
            (sheet, json!({"op":"snap_at","x":0,"y":0,"tol":50})),
            (sheet, json!({"op":"edit","action":"add","params":{"type":"LINE","geom":{"start":[0,0],"end":[100,100]}}})),
            (model, json!({"op":"status"})),
            (model, json!({"op":"measure_points","kind":"distance","points":[[0,0,0],[3,4,0]]})),
            // the person moves a wall of the very model that is being drawn
            (model, json!({"op":"edit","action":"move","target":wall,"params":{"dx":0.01},"validate":false})),
        ] {
            let t = Instant::now();
            own(session, req).unwrap();
            longest = longest.max(t.elapsed());
        }
        rounds += 1;
    }
    let still_drawing = !done.load(Ordering::SeqCst);
    let all = agent.join().unwrap();
    println!("the sheet took {all:?}, the longest answer {longest:?}");
    assert!(still_drawing, "five rounds of questions took longer than the sheet of pictures ({all:?}), the longest answer {longest:?}");
    assert_eq!(own(model, json!({"op":"status"})).unwrap()["rev"], 5, "every edit is there");
    for id in [model, sheet] {
        cb_close(id);
    }
}

/// Eight agents at once name the same file: it is opened once, and the edits come one after the other.
#[test]
fn two_requests_that_open_the_same_file_share_it() {
    let dir = folder("both");
    std::fs::copy(fixture("sikkatu-p01.dxf"), dir.join("p.dxf")).unwrap();
    let path = dir.join("p.dxf").to_string_lossy().into_owned();
    let ask = |v: Value| {
        let (status, body) = call(&v.to_string(), true);
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<Value>(&body).unwrap()["data"].clone()
    };
    let all: Vec<_> = (0..8)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || {
                let (status, body) = call(
                    &json!({"op":"edit","path":path,"action":"add","params":{"type":"POINT","geom":{"at":[1,1]}}}).to_string(),
                    true,
                );
                assert_eq!(status, 200, "{body}");
            })
        })
        .collect();
    for t in all {
        t.join().unwrap();
    }
    let open: Vec<Value> = ask(json!({"op":"sessions"}))["sessions"].as_array().unwrap().iter().filter(|s| s["file"] == "p.dxf").cloned().collect();
    assert_eq!(open.len(), 1, "{open:?}");
    assert_eq!(open[0]["rev"], 8, "no edit is lost: {open:?}");
    ask(json!({"op":"close","session":open[0]["session"]}));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The viewer reads a model in one piece: what the two calls give together, and which state of the model it is.
#[test]
fn a_model_comes_to_the_viewer_in_one_piece() {
    let id = open(&fixture("sikkatu-house-b.ifc"));
    let req = json!({"op":"mesh_buffers"});
    let parts = |b: &[u8]| cadbridge::view::unpack(b).unwrap().into_iter().map(<[u8]>::to_vec).collect::<Vec<_>>();
    let got = parts(&bytes(id, json!({"op":"mesh_buffers","bundle":true})));
    let mut meta: Value = serde_json::from_slice(&got[0]).unwrap();
    assert_eq!(meta["rev"], 0);
    let report = own(id, json!({"op":"mesh_report","detail":"problems"})).unwrap();
    assert_eq!((&meta["health"]["ok"], &meta["health"]["failed"]), (&report["totals"]["ok"], &report["totals"]["failed"]));
    assert_eq!(meta["health"]["verdict"], report["verdict"]);
    for k in ["rev", "health"] {
        meta.as_object_mut().unwrap().remove(k);
    }
    assert_eq!(meta, own(id, req.clone()).unwrap());
    assert_eq!(got[1], bytes(id, req));
    // a request that is refused gives nothing, as without `bundle`
    assert!(bytes(id, json!({"op":"mesh_buffers","bundle":true,"filter":{"storey":17}})).is_empty());
    cb_close(id);
}

/// ТЗ 4, patch 6: Android took the process away, and with it everything since the last save.
#[test]
fn a_copy_of_the_work_outlives_the_app() {
    let dir = folder("backup");
    for (name, target) in [("sikkatu-p01.dxf", None), ("sikkatu-house-b.ifc", Some("IfcWall"))] {
        let source = dir.join(name);
        std::fs::copy(fixture(name), &source).unwrap();
        let id = open(&source);
        let edits = match target {
            None => vec![
                json!({"op":"edit","action":"add","params":{"type":"LINE","geom":{"start":[1,2],"end":[30,40]}}}),
                json!({"op":"edit","action":"add_layer","params":{"name":"Of the backup"}}),
            ],
            Some(class) => {
                let wall = own(id, json!({"op":"find","selector":class,"limit":1})).unwrap()["items"][0]["guid"].clone();
                vec![json!({"op":"edit","action":"move","target":wall,"params":{"dx":0.25},"validate":false})]
            }
        };
        let count = edits.len();
        for e in edits {
            own(id, e).unwrap();
        }
        let before = own(id, json!({"op":"status"})).unwrap();
        let scene = own(id, json!({"op":"scene"})).unwrap();
        let copy = dir.join(format!("copy-of-{name}"));
        let kept = own(id, json!({"op":"backup","path":copy})).unwrap();
        assert_eq!(kept["rev"], before["rev"]);
        assert_eq!(own(id, json!({"op":"status"})).unwrap(), before, "the session stays as it is, unsaved too");
        cb_close(id); // the process is gone

        let back = own(0, json!({"op":"open_backup","path":copy,"state":kept["state"]})).unwrap()["session"].as_u64().unwrap();
        let now = own(back, json!({"op":"status"})).unwrap();
        assert_eq!((&now["rev"], &now["unsaved"], &now["source_sha256"]), (&before["rev"], &json!(true), &before["source_sha256"]));
        assert_eq!((&now["can_undo"], &now["disk_changed"]), (&json!(false), &json!(false)));
        let again = own(back, json!({"op":"scene"})).unwrap();
        for k in ["counts", "units", "unsupported"] {
            assert_eq!(again[k], scene[k], "{name}: {k}");
        }
        assert_eq!(again["prims"].as_array().map(Vec::len), scene["prims"].as_array().map(Vec::len));
        // the passport of a save tells of the edits before the loss and after it, on the file that it all began with
        let edited = dir.join(format!("edited-{name}"));
        own(back, json!({"op":"edit_batch","edits":[], "atomic":false})).unwrap_err();
        let saved = own(back, json!({"op":"save","path":edited,"passport":true})).unwrap();
        assert_eq!(saved["passport"]["source"]["name"], name);
        assert_eq!(saved["passport"]["source"]["sha256"], before["source_sha256"]);
        assert_eq!(saved["passport"]["journal"].as_array().map(Vec::len), Some(count), "{saved}");
        cb_close(back);
    }
    // these two are for the app: an agent has no such operations
    for op in ["backup", "open_backup"] {
        let (status, _) = call(&json!({"op":op,"path":dir.join("x")}).to_string(), false);
        assert_eq!(status, 400, "{op}");
    }
    // a copy that is damaged is told, and nothing is opened
    let bad = dir.join("bad.dxf");
    std::fs::write(&bad, b"no drawing").unwrap();
    assert!(own(0, json!({"op":"open_backup","path":bad,"state":{"format":"ifc"}})).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}
