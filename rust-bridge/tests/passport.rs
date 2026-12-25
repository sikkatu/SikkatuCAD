// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// ТЗ 2, С4 (T18): folders in file names, the passport of a saved edit with its journal, and the `show` queue.
// The tests go through `cadbridge::api_global::call`, as the transports do.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::call;
use cadbridge::sha256::{hex_of, hex_of_file};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-passport-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("house-1")).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        for (name, rel) in [("house-1/model.ifc", "ref_ifc/AC20-FZK-Haus.ifc"), ("house-1/plan.dxf", "roundtrip/example_2000.dxf")] {
            let src = data(rel);
            assert!(src.exists(), "fixture missing: {rel} (run tests/data/fetch_samples.py)");
            std::fs::copy(&src, d.join(name)).unwrap();
        }
        d
    });
    ok(json!({"op":"close_all"}), true);
    cadbridge::exchange::reset();
    (guard, dir.clone())
}

fn ask(req: Value, internal: bool) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), internal);
    (s, serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")))
}

fn ok(req: Value, internal: bool) -> Value {
    let (s, v) = ask(req.clone(), internal);
    assert_eq!(s, 200, "{req} -> {v}");
    v["data"].clone()
}

fn fail(req: Value, internal: bool, status: u16, code: &str) {
    let (s, v) = ask(req.clone(), internal);
    assert_eq!((s, v["error"]["code"].as_str()), (status, Some(code)), "{req} -> {v}");
}

fn open(file: &str) -> u64 {
    ok(json!({"op":"open","file":file}), true)["session"].as_u64().unwrap()
}

#[test]
fn folders_in_file_names() {
    let (_g, dir) = setup();
    let s = open("house-1/plan.dxf");
    ok(json!({"op":"info","session":s}), true);
    // a name with a second level, a climb, an empty part: all refused
    for bad in ["a/b/c.dxf", "../x.dxf", "house-1/../x.dxf", "house-1//plan.dxf", "/plan.dxf", ".h/plan.dxf", "house-1/.plan.dxf"] {
        fail(json!({"op":"open","file":bad}), true, 400, "bad_args");
    }
    fail(json!({"op":"open","file":"house-2/plan.dxf"}), true, 404, "not_found");
    // a copy goes into a folder that did not exist
    let d = ok(json!({"op":"save_as_dxf","session":s,"file":"new-folder/copy.dxf"}), false);
    assert!(d["saved"].is_string(), "{d}");
    assert!(dir.join("new-folder/copy.dxf").is_file());
    ok(json!({"op":"close","session":s}), true);
}

#[test]
fn passport_journal() {
    let (_g, dir) = setup();
    let original = std::fs::read(dir.join("house-1/plan.dxf")).unwrap();
    let s = open("house-1/plan.dxf");
    ok(json!({"op":"edit","session":s,"target":"250","action":"move","params":{"dx":10.0,"dy":-5.0,"dz":0.0}}), true);
    ok(json!({"op":"edit","session":s,"target":"251","action":"set_color","params":{"aci":1}}), true);
    ok(json!({"op":"undo","session":s}), true);
    ok(json!({"op":"edit","session":s,"target":"251","action":"set_color","params":{"rgb":[0, 128, 255]}}), true);
    // the file on disk is replaced while the session is open: the passport still names what the edit started from
    std::fs::write(dir.join("house-1/plan.dxf"), b"replaced by another program").unwrap();

    // the app has said which build it is: the passport names it, and so does `health`
    let build = "v9.9.8 + 5 · 1a2b3c4, will be 9.9.9";
    ok(json!({"op":"ui_state","build":build}), true);
    assert_eq!(ok(json!({"op":"health"}), false)["build"], build);
    let d = ok(json!({"op":"save","session":s,"file":"house-1/plan.edited.dxf","passport":true,"app_version":"9.9.9"}), true);
    ok(json!({"op":"ui_state","build":""}), true);
    let p = &d["passport"];
    assert_eq!(p["format"], "sikkatucad-edit");
    assert_eq!(p["version"], 1);
    assert_eq!(p["source"]["name"], "plan.dxf");
    assert_eq!(p["source"]["sha256"], hex_of(&original).as_str());
    assert_eq!(p["source"]["bytes"], original.len());
    let saved = dir.join("house-1/plan.edited.dxf");
    assert_eq!(p["saved"]["name"], "plan.edited.dxf");
    assert_eq!(p["saved"]["sha256"], hex_of_file(saved.to_str().unwrap()).unwrap().as_str());
    assert_eq!(p["app"], json!({"name": "SikkatuCAD", "version": "9.9.9", "build": "v9.9.8 + 5 · 1a2b3c4, will be 9.9.9"}));
    let at = p["saved"]["at"].as_str().unwrap();
    assert!(at.len() == 20 && at.ends_with('Z') && at.as_bytes()[10] == b'T', "{at}");
    // two edits in force: the move, and the second colour (the first colour was undone, its number 2 is not given again)
    let j = p["journal"].as_array().unwrap();
    assert_eq!(j.len(), 2, "{j:?}");
    assert_eq!((j[0]["rev"].as_u64(), j[0]["action"].as_str(), j[0]["target"].as_str()), (Some(1), Some("move"), Some("250")));
    assert_eq!(j[0]["params"], json!({"dx":10.0,"dy":-5.0,"dz":0.0}));
    assert_eq!((j[1]["rev"].as_u64(), j[1]["action"].as_str(), j[1]["target"].as_str()), (Some(3), Some("set_color"), Some("251")));
    assert_eq!(j[1]["params"], json!({"rgb":[0, 128, 255]}));
    assert!(j.iter().all(|r| r["at"].as_str().is_some_and(|t| t.ends_with('Z'))));
    // the passport is next to the file, and is what the reply holds
    assert_eq!(d["passport_file"], dir.join("house-1/plan.edited.json").to_str().unwrap());
    let on_disk: Value = serde_json::from_slice(&std::fs::read(dir.join("house-1/plan.edited.json")).unwrap()).unwrap();
    assert_eq!(&on_disk, p);
    assert!(!dir.join("house-1/plan.edited.json.partial").exists() && !dir.join("house-1/plan.edited.dxf.partial").exists());
    // a second save overwrites both
    ok(json!({"op":"edit","session":s,"target":"250","action":"move","params":{"dx":1.0}}), true);
    let d2 = ok(json!({"op":"save","session":s,"file":"house-1/plan.edited.dxf","passport":true}), true);
    assert_eq!(d2["passport"]["journal"].as_array().unwrap().len(), 3);
    assert_eq!(d2["passport"]["source"]["sha256"], hex_of(&original).as_str());
    assert_eq!(d2["passport"]["app"]["name"], "SikkatuCAD");
    let on_disk: Value = serde_json::from_slice(&std::fs::read(dir.join("house-1/plan.edited.json")).unwrap()).unwrap();
    assert_eq!(on_disk["journal"].as_array().unwrap().len(), 3);
    // without "passport" nothing is written
    let _ = std::fs::remove_file(dir.join("house-1/plan.edited.json"));
    let d3 = ok(json!({"op":"save","session":s,"file":"house-1/plan.edited.dxf"}), true);
    assert!(d3.get("passport").is_none() && !dir.join("house-1/plan.edited.json").exists());
    // history carries what was asked, and when
    let h = ok(json!({"op":"history","session":s}), true);
    let e = &h["entries"].as_array().unwrap()[0];
    assert_eq!(e["params"], json!({"dx":10.0,"dy":-5.0,"dz":0.0}));
    assert!(e["at"].as_str().is_some_and(|t| t.ends_with('Z')));
    ok(json!({"op":"close","session":s}), true);
    std::fs::copy(data("roundtrip/example_2000.dxf"), dir.join("house-1/plan.dxf")).unwrap();
}

#[test]
fn passport_batch() {
    let (_g, dir) = setup();
    let s = open("house-1/model.ifc");
    let wall = ok(json!({"op":"find","session":s,"selector":"IfcWall","limit":1}), true)["items"][0]["guid"].as_str().unwrap().to_string();
    let e = ok(
        json!({"op":"edit_batch","session":s,"edits":[
            {"target":wall,"action":"move","params":{"dx":0.5}},
            {"target":wall,"action":"set_attr","params":{"name":"Description","value":"one"}},
            {"target":wall,"action":"set_attr","params":{"name":"Description","value":"two"}},
        ]}),
        true,
    );
    assert_eq!(e["applied"], 3, "{e}");
    let journal = |d: &Value| d["passport"]["journal"].as_array().unwrap().clone();
    let save = |name: &str| ok(json!({"op":"save","session":s,"file":name,"passport":true}), true);
    let j = journal(&save("house-1/model.edited.ifc"));
    // one step, three records with one revision
    assert_eq!(j.len(), 3, "{j:?}");
    assert!(j.iter().all(|r| r["rev"] == 1 && r["target"] == wall.as_str()));
    assert_eq!(j.iter().map(|r| r["action"].as_str().unwrap()).collect::<Vec<_>>(), vec!["move", "set_attr", "set_attr"]);
    assert_eq!(j[2]["params"]["value"], "two");
    // one undo takes all three out, one redo brings them back
    ok(json!({"op":"undo","session":s}), true);
    assert_eq!(journal(&save("house-1/model.edited.ifc")).len(), 0);
    ok(json!({"op":"redo","session":s}), true);
    assert_eq!(journal(&save("house-1/model.edited.ifc")).len(), 3);
    // history: one entry for the batch, with its edits as params
    let h = ok(json!({"op":"history","session":s}), true);
    assert_eq!(h["entries"].as_array().unwrap().len(), 1);
    assert_eq!(h["entries"][0]["params"]["edits"].as_array().unwrap().len(), 3);
    // a batch that is not atomic: the edit that failed is not in the journal
    let e2 = ok(
        json!({"op":"edit_batch","session":s,"atomic":false,"edits":[
            {"target":wall,"action":"set_attr","params":{"name":"Description","value":"three"}},
            {"target":"no-such-guid","action":"set_attr","params":{"name":"Description","value":"x"}},
            {"target":wall,"action":"set_attr","params":{"name":"Description","value":"four"}},
        ]}),
        true,
    );
    assert_eq!(e2["applied"], 2, "{e2}");
    let j2 = journal(&save("house-1/model.edited.ifc"));
    assert_eq!(j2.len(), 5, "{j2:?}");
    assert_eq!(j2[3]["params"]["value"], "three");
    assert_eq!(j2[4]["params"]["value"], "four");
    assert!(j2[3..].iter().all(|r| r["rev"] == 2));
    // the saved model reads back, and its passport names the source model
    let d = save("house-1/model.edited.ifc");
    let src = std::fs::read(dir.join("house-1/model.ifc")).unwrap();
    assert_eq!(d["passport"]["source"]["sha256"], hex_of(&src).as_str());
    assert_eq!(d["passport"]["source"]["name"], "model.ifc");
    ok(json!({"op":"close","session":s}), true);
}

#[test]
fn the_journal_is_not_cut_at_twenty_steps_and_stops_at_ten_thousand() {
    let (_g, _dir) = setup();
    let s = open("house-1/plan.dxf");
    for i in 0..25 {
        ok(json!({"op":"edit","session":s,"target":"250","action":"move","params":{"dx":(i as f64 + 1.0) * 0.001}}), true);
    }
    let h = ok(json!({"op":"history","session":s}), true);
    assert_eq!(h["entries"].as_array().unwrap().len(), 20, "the undo history is cut at 20");
    let d = ok(json!({"op":"save","session":s,"file":"house-1/plan.edited.dxf","passport":true}), true);
    assert_eq!(d["passport"]["journal"].as_array().unwrap().len(), 25, "the journal is not");
    // eleven batches of a thousand: the journal keeps the last ten thousand and says how many it dropped
    let edits: Vec<Value> = (0..1000).map(|_| json!({"target":"250","action":"move","params":{"dx":0.001}})).collect();
    for _ in 0..11 {
        ok(json!({"op":"edit_batch","session":s,"edits":edits}), true);
    }
    let d = ok(json!({"op":"save","session":s,"file":"house-1/plan.edited.dxf","passport":true}), true);
    assert_eq!(d["passport"]["journal"].as_array().unwrap().len(), 10_000);
    assert_eq!(d["passport"]["journal_dropped"], 1025);
    ok(json!({"op":"close","session":s}), true);
}

/// A copy of the plan under another name in the same folder (the tests below must not touch `plan.dxf`).
fn copy_plan(name: &str) -> PathBuf {
    let dir = DIR.get().unwrap().clone();
    let to = dir.join("house-1").join(name);
    std::fs::copy(dir.join("house-1/plan.dxf"), &to).unwrap();
    to
}

fn passport_on_disk(dir: &Path, name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("house-1").join(name)).unwrap()).unwrap()
}

#[test]
fn the_chain_of_edits_goes_on_when_an_edited_file_is_opened_again() {
    let (_g, dir) = setup();
    let original = std::fs::read(dir.join("house-1/plan.dxf")).unwrap();
    // session 1: plan.dxf -> chain.edited.dxf
    let s1 = open("house-1/plan.dxf");
    ok(json!({"op":"edit","session":s1,"target":"250","action":"move","params":{"dx":10.0}}), true);
    ok(json!({"op":"edit","session":s1,"target":"251","action":"set_color","params":{"aci":1}}), true);
    ok(json!({"op":"save","session":s1,"file":"house-1/chain.edited.dxf","passport":true}), true);
    ok(json!({"op":"close","session":s1}), true);
    let first_saved = hex_of_file(dir.join("house-1/chain.edited.dxf").to_str().unwrap()).unwrap();

    // session 2: the edited file, one more edit, saved over itself
    let s2 = open("house-1/chain.edited.dxf");
    ok(json!({"op":"edit","session":s2,"target":"250","action":"move","params":{"dx":2.0}}), true);
    ok(json!({"op":"save","session":s2,"file":"house-1/chain.edited.dxf","passport":true,"overwrite":true}), true);
    let p = passport_on_disk(&dir, "chain.edited.json");
    assert_eq!(p["sessions"], 2);
    assert_eq!(p["source"]["name"], "plan.dxf", "the source stays what the first edit started from");
    assert_eq!(p["source"]["sha256"], hex_of(&original).as_str());
    assert_eq!(p["previous"]["name"], "chain.edited.dxf");
    assert_eq!(p["previous"]["sha256"], first_saved.as_str(), "previous is the file this session started from");
    let j = p["journal"].as_array().unwrap();
    let shape: Vec<(u64, u64, &str)> = j.iter().map(|r| (r["session"].as_u64().unwrap(), r["rev"].as_u64().unwrap(), r["action"].as_str().unwrap())).collect();
    assert_eq!(shape, vec![(1, 1, "move"), (1, 2, "set_color"), (2, 1, "move")], "{j:?}");
    assert_eq!(j[0]["params"], json!({"dx":10.0}));
    assert!(p.get("journal_dropped").is_none());

    // an undo takes back this session's edit only; the earlier records are history, not steps
    ok(json!({"op":"undo","session":s2}), true);
    let (status, _) = ask(json!({"op":"undo","session":s2}), true);
    assert_ne!(status, 200, "nothing of the first session can be undone");
    ok(json!({"op":"save","session":s2,"file":"house-1/chain.edited.dxf","passport":true,"overwrite":true}), true);
    assert_eq!(passport_on_disk(&dir, "chain.edited.json")["journal"].as_array().unwrap().len(), 2);
    ok(json!({"op":"close","session":s2}), true);

    // session 3 saves with no edit at all: the chain is carried as it is, one session longer
    let second_saved = hex_of_file(dir.join("house-1/chain.edited.dxf").to_str().unwrap()).unwrap();
    let s3 = open("house-1/chain.edited.dxf");
    ok(json!({"op":"save","session":s3,"file":"house-1/chain3.dxf","passport":true}), true);
    let p3 = passport_on_disk(&dir, "chain3.json");
    assert_eq!((p3["sessions"].as_u64(), p3["journal"].as_array().unwrap().len()), (Some(3), 2));
    assert_eq!(p3["previous"]["sha256"], second_saved.as_str());
    assert_eq!(p3["source"]["sha256"], hex_of(&original).as_str());
    ok(json!({"op":"close","session":s3}), true);
}

#[test]
fn a_file_that_changed_since_its_passport_starts_a_fresh_chain() {
    let (_g, dir) = setup();
    let s1 = open("house-1/plan.dxf");
    ok(json!({"op":"edit","session":s1,"target":"250","action":"move","params":{"dx":10.0}}), true);
    ok(json!({"op":"save","session":s1,"file":"house-1/fresh.edited.dxf","passport":true}), true);
    ok(json!({"op":"close","session":s1}), true);
    // another program replaced the edited file: its passport no longer describes it
    std::fs::copy(dir.join("house-1/plan.dxf"), dir.join("house-1/fresh.edited.dxf")).unwrap();
    let changed = hex_of_file(dir.join("house-1/fresh.edited.dxf").to_str().unwrap()).unwrap();
    let s2 = open("house-1/fresh.edited.dxf");
    ok(json!({"op":"edit","session":s2,"target":"251","action":"set_color","params":{"aci":3}}), true);
    ok(json!({"op":"save","session":s2,"file":"house-1/fresh2.dxf","passport":true}), true);
    let p = passport_on_disk(&dir, "fresh2.json");
    assert_eq!(p["sessions"], 1);
    assert!(p.get("previous").is_none());
    assert_eq!((p["source"]["name"].as_str(), p["source"]["sha256"].as_str()), (Some("fresh.edited.dxf"), Some(changed.as_str())));
    assert_eq!(p["journal"].as_array().unwrap().len(), 1);
    ok(json!({"op":"close","session":s2}), true);
}

#[test]
fn a_damaged_or_foreign_passport_is_ignored() {
    let (_g, dir) = setup();
    let file = copy_plan("odd.dxf");
    let sha = hex_of_file(file.to_str().unwrap()).unwrap();
    let saved = json!({"name":"odd.dxf","sha256":sha,"bytes":1,"at":"2026-01-01T00:00:00Z"});
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("not JSON", b"{ this is not json".to_vec()),
        ("another format", json!({"format":"something-else","version":1,"saved":saved,"journal":[]}).to_string().into_bytes()),
        ("another version", json!({"format":"sikkatucad-edit","version":2,"saved":saved,"journal":[]}).to_string().into_bytes()),
        ("no journal", json!({"format":"sikkatucad-edit","version":1,"saved":saved}).to_string().into_bytes()),
        ("a list", b"[1,2,3]".to_vec()),
    ];
    for (what, bytes) in cases {
        std::fs::write(dir.join("house-1/odd.json"), bytes).unwrap();
        let s = open("house-1/odd.dxf");
        ok(json!({"op":"edit","session":s,"target":"250","action":"move","params":{"dx":1.0}}), true);
        ok(json!({"op":"save","session":s,"file":"house-1/odd.edited.dxf","passport":true}), true);
        let p = passport_on_disk(&dir, "odd.edited.json");
        assert_eq!((p["sessions"].as_u64(), p["journal"].as_array().unwrap().len()), (Some(1), 1), "{what}");
        assert_eq!(p["source"]["name"], "odd.dxf", "{what}");
        ok(json!({"op":"close","session":s}), true);
    }
    // a passport that is not a file at all (a folder of that name)
    let _ = std::fs::remove_file(dir.join("house-1/odd.json"));
    std::fs::create_dir_all(dir.join("house-1/odd.json")).unwrap();
    let s = open("house-1/odd.dxf");
    ok(json!({"op":"close","session":s}), true);
    let _ = std::fs::remove_dir(dir.join("house-1/odd.json"));
}

#[test]
fn a_passport_of_the_first_release_is_taken_over_and_the_chain_is_capped() {
    let (_g, dir) = setup();
    let file = copy_plan("old.dxf");
    let sha = hex_of_file(file.to_str().unwrap()).unwrap();
    // no `sessions`, no `session` in the records, and a journal at the cap with a count of dropped records
    let rec = |i: u64| json!({"rev": i, "action": "move", "target": "250", "params": {"dx": 0.001}, "at": "2026-01-01T00:00:00Z"});
    let old = json!({
        "format": "sikkatucad-edit", "version": 1,
        "source": {"name": "first.dxf", "sha256": "ab".repeat(32), "bytes": 5},
        "saved": {"name": "old.dxf", "sha256": sha, "bytes": 1, "at": "2026-01-01T00:00:00Z"},
        "app": {"name": "SikkatuCAD", "version": "1.0"},
        "journal": (1..=10_000u64).map(rec).collect::<Vec<_>>(),
        "journal_dropped": 3,
    });
    std::fs::write(dir.join("house-1/old.json"), old.to_string()).unwrap();
    let s = open("house-1/old.dxf");
    ok(json!({"op":"edit","session":s,"target":"250","action":"move","params":{"dx":0.5}}), true);
    ok(json!({"op":"save","session":s,"file":"house-1/old.edited.dxf","passport":true}), true);
    let p = passport_on_disk(&dir, "old.edited.json");
    assert_eq!(p["sessions"], 2);
    assert_eq!(p["source"]["name"], "first.dxf");
    let j = p["journal"].as_array().unwrap();
    assert_eq!(j.len(), 10_000, "the chain is capped like a journal");
    assert_eq!(p["journal_dropped"], 4, "the 3 that were dropped before and the 1 that no longer fits");
    assert_eq!((j[0]["rev"].as_u64(), j[0]["session"].as_u64()), (Some(2), Some(1)), "the oldest record went");
    assert_eq!((j[9_999]["rev"].as_u64(), j[9_999]["session"].as_u64()), (Some(1), Some(2)));
    ok(json!({"op":"close","session":s}), true);
}

#[test]
fn show_queue_through_the_api() {
    let (_g, _dir) = setup();
    // the screen is off: the request waits and the outside program is told so
    let r = ok(json!({"op":"show","file":"house-1/model.ifc","select":"G1","highlight":["G1","G2"],"isolate":["G1"]}), false);
    assert_eq!(r, json!({"shown": false, "pending": true}));
    // the outside program cannot read or take the queue, nor say that the screen is on
    for op in [json!({"op":"show_pending"}), json!({"op":"show_take","pending":true}), json!({"op":"ui_state","foreground":true})] {
        fail(op, false, 403, "forbidden");
    }
    let p = ok(json!({"op":"show_pending"}), true);
    assert_eq!(p["pending"].as_array().unwrap().len(), 1);
    assert_eq!(p["pending"][0]["folder"], "house-1");
    let got = ok(json!({"op":"show_take","pending":true}), true);
    let req = &got["requests"][0];
    assert_eq!((req["file"].as_str(), req["select"].as_str()), (Some("house-1/model.ifc"), Some("G1")));
    assert_eq!(req["highlight"], json!(["G1", "G2"]));
    assert_eq!(req["isolate"], json!(["G1"]));
    // after reading the queue is empty
    assert_eq!(ok(json!({"op":"show_pending"}), true)["pending"].as_array().unwrap().len(), 0);
    assert_eq!(ok(json!({"op":"show_take","pending":true}), true)["requests"].as_array().unwrap().len(), 0);
    // the screen is on: shown at once, and the screen takes it
    ok(json!({"op":"ui_state","foreground":true}), true);
    assert_eq!(ok(json!({"op":"show","file":"house-1/plan.dxf","select":"250"}), false), json!({"shown": true}));
    let got = ok(json!({"op":"show_take"}), true);
    assert_eq!(got["requests"][0]["select"], "250");
    ok(json!({"op":"ui_state","foreground":false}), true);
    // a file that is not there, and a name that is not a name
    fail(json!({"op":"show","file":"house-1/none.ifc"}), false, 404, "not_found");
    fail(json!({"op":"show","file":"../x"}), false, 400, "bad_args");
    fail(json!({"op":"show","file":"a/b/c.ifc"}), false, 400, "bad_args");
    fail(json!({"op":"show"}), false, 400, "bad_args");
    fail(json!({"op":"show","path":"/etc/passwd"}), false, 400, "bad_args");
}
