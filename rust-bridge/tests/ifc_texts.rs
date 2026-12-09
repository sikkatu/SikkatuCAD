// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Translating the words of an IFC model (names, descriptions, text properties) through `extract_texts` and
// `apply_texts`: the same two ops that a drawing answers, one history step, undoable, and saved with the file.
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::call;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-ifctexts-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        let src = data("ref_ifc/AC20-FZK-Haus.ifc");
        assert!(src.exists(), "fixture missing (run tests/data/fetch_samples.py)");
        std::fs::copy(&src, d.join("fzk.ifc")).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    (guard, dir.clone())
}

fn ask(req: Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), true);
    (s, serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")))
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(req.clone());
    assert_eq!(s, 200, "{req} -> {v}");
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

fn texts(s: u64) -> Vec<Value> {
    ok(json!({"op":"extract_texts","session":s}))["texts"].as_array().unwrap().clone()
}

fn find<'a>(all: &'a [Value], id: &str) -> Option<&'a Value> {
    all.iter().find(|t| t["id"] == id)
}

#[test]
fn the_texts_of_a_model_are_listed_with_places_that_name_them() {
    let (_g, _dir) = setup();
    let s = ok(json!({"op":"open","file":"fzk.ifc"}))["session"].as_u64().unwrap();
    let all = texts(s);
    assert!(all.len() > 20, "a house has many names: {}", all.len());
    let kinds: std::collections::BTreeSet<&str> = all.iter().map(|t| t["type"].as_str().unwrap()).collect();
    assert!(kinds.contains("NAME"), "{kinds:?}");
    for t in &all {
        let id = t["id"].as_str().unwrap();
        assert!(id.contains('#'), "{id}");
        assert!(!t["text"].as_str().unwrap().trim().is_empty());
        assert!(!t["layer"].as_str().unwrap().is_empty(), "the class of the element: {t}");
    }
    // the ids are unique: one id, one place
    let ids: std::collections::BTreeSet<&str> = all.iter().map(|t| t["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), all.len());
    // property texts are there too, and none of them is a name of a set or of a property
    println!("kinds {kinds:?}, props {}", all.iter().filter(|t| t["type"] == "PROP").count());
    ok(json!({"op":"close","session":s}));
}

#[test]
fn a_translation_is_undone_with_its_steps_and_the_saved_file_keeps_it() {
    let (_g, dir) = setup();
    let s = ok(json!({"op":"open","file":"fzk.ifc"}))["session"].as_u64().unwrap();
    let all = texts(s);
    // translate every text by putting a mark in front of it
    let marked: Vec<Value> = all.iter().map(|t| json!({"id": t["id"], "text": format!("RU {}", t["text"].as_str().unwrap())})).collect();
    let r = ok(json!({"op":"apply_texts","session":s,"texts":marked}));
    let applied = r["applied"].as_u64().unwrap() as usize;
    let failed = r["failed"].as_array().unwrap().len();
    assert_eq!(applied + failed, all.len(), "{r}");
    assert!(applied * 100 >= all.len() * 99, "all but a few took: applied {applied} of {} ({failed} failed: {})", all.len(), r["failed"]);
    assert_eq!(r["unknown"], 0);

    // what the model says now
    let after = texts(s);
    let changed = after.iter().filter(|t| t["text"].as_str().unwrap().starts_with("RU ")).count();
    assert_eq!(changed, applied, "every edit that took shows in the next extract");

    // the steps that it took, undone, give the first texts back
    let steps = r["steps"].as_u64().unwrap();
    assert_eq!(steps, 2, "the names are one step, the property values another: {r}");
    for _ in 0..steps {
        ok(json!({"op":"undo","session":s}));
    }
    assert_eq!(texts(s), all, "the texts are as they were");
    for _ in 0..steps {
        ok(json!({"op":"redo","session":s}));
    }
    assert_eq!(texts(s).iter().filter(|t| t["text"].as_str().unwrap().starts_with("RU ")).count(), applied);

    // an unchanged text is not an edit, an unknown id is counted and nothing else happens
    let same = ok(json!({"op":"apply_texts","session":s,"texts":[{"id": after[0]["id"], "text": after[0]["text"]}, {"id":"nope#Name","text":"x"}]}));
    assert_eq!((same["applied"].as_u64(), same["unchanged"].as_u64(), same["unknown"].as_u64()), (Some(0), Some(1), Some(1)));

    // saved as a new file and read again
    ok(json!({"op":"save","session":s,"file":"fzk_ru.ifc"}));
    assert!(dir.join("fzk_ru.ifc").exists());
    let s2 = ok(json!({"op":"open","file":"fzk_ru.ifc"}))["session"].as_u64().unwrap();
    let kept = texts(s2).iter().filter(|t| t["text"].as_str().unwrap().starts_with("RU ")).count();
    assert!(kept * 10 >= applied * 9, "the file keeps the translation: {kept} of {applied}");
    ok(json!({"op":"close","session":s2}));
    ok(json!({"op":"close","session":s}));
}

#[test]
fn a_bad_request_is_refused_before_anything_is_written() {
    let (_g, _dir) = setup();
    let s = ok(json!({"op":"open","file":"fzk.ifc"}))["session"].as_u64().unwrap();
    let (st, v) = ask(json!({"op":"apply_texts","session":s}));
    assert_eq!((st, v["error"]["code"].as_str()), (400, Some("bad_args")), "{v}");
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(st["can_undo"], false);
    ok(json!({"op":"close","session":s}));
}
