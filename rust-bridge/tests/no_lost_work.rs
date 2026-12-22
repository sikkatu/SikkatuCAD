// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The work of the person is not lost to a program that works beside them: the session of the app's screen (`cb_open` and
// `share`, or `cb_call` without a session) against the requests of agents (`call`, `call_access`), exactly as the app
// and the transports send them; the number of a revision; a translated copy.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, call_access, MAX_API_SESSIONS};
use cadbridge::{cb_call, cb_close, cb_extract_texts, cb_free_string, cb_open};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

/// The API directory with one exchange folder. The sessions are of the whole process, so the tests run one by one.
fn setup() -> (MutexGuard<'static, ()>, PathBuf) {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-no-lost-work-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("house")).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    (guard, dir.clone())
}

// ---- an agent

fn ask(req: Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), false);
    (s, serde_json::from_str(&b).unwrap())
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(req.clone());
    assert_eq!(s, 200, "{req} -> {v}");
    v["data"].clone()
}

/// The same with the token that only reads.
fn ask_read(req: Value) -> (u16, Value) {
    let (s, b) = call_access(&req.to_string(), false, true);
    (s, serde_json::from_str(&b).unwrap())
}

fn sessions() -> Vec<Value> {
    ok(json!({"op":"sessions"}))["sessions"].as_array().unwrap().clone()
}

// ---- the app's own screen

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn screen(session: u64, req: Value) -> Result<Value, String> {
    let v: Value = serde_json::from_str(&take(cb_call(session, CString::new(req.to_string()).unwrap().as_ptr()))).unwrap();
    if v["ok"] == true {
        Ok(v["data"].clone())
    } else {
        Err(v["error"].to_string())
    }
}

/// A file as the screen opens it: a session of its own, shown to agents.
fn screen_opens(path: &Path) -> u64 {
    let id: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap();
    screen(id, json!({"op":"share","session":id})).unwrap();
    id
}

fn line(session: u64, x: i32) -> Value {
    screen(session, json!({"op":"add","session":session,"type":"LINE","layer":"0","params":{"start":[0,0],"end":[x,x]}})).unwrap()
}

fn texts_of(session: u64) -> Vec<(String, String)> {
    let v: Value = serde_json::from_str(&take(cb_extract_texts(session))).unwrap();
    v.as_array().unwrap().iter().map(|t| (t["id"].as_str().unwrap().into(), t["text"].as_str().unwrap().into())).collect()
}

fn words(path: &Path) -> Vec<String> {
    let id: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().unwrap();
    let out = texts_of(id).into_iter().map(|t| t.1).collect();
    cb_close(id);
    out
}

// ------------------------------------------------------------------------------------------ sessions

/// A program writes a new release over the file the person is editing and then asks something about it by name: the
/// person's session stays with its edits, the program gets the new file.
#[test]
fn a_new_version_of_a_file_does_not_take_the_drawing_from_the_screen() {
    let (_g, dir) = setup();
    let file = dir.join("house/plan.dxf");
    std::fs::copy(fixture("sikkatu-p01.dxf"), &file).unwrap();
    let mine = screen_opens(&file);
    let made = line(mine, 777)["h"].as_str().unwrap().to_string();

    std::fs::copy(fixture("sikkatu-p03.dxf"), &file).unwrap();
    let theirs = ok(json!({"op":"open","file":"house/plan.dxf"}));
    assert_ne!(theirs["session"], mine);
    assert_eq!((&theirs["screen"], &theirs["unsaved"], &theirs["rev"]), (&json!(false), &json!(false), &json!(0)), "{theirs}");

    let st = screen(mine, json!({"op":"status","session":mine})).expect("the person's session is open");
    assert_eq!((&st["rev"], &st["unsaved"], &st["disk_changed"]), (&json!(1), &json!(true), &json!(true)), "{st}");
    screen(mine, json!({"op":"get","session":mine,"handle":made})).expect("the line the person drew is there");
    // and it can still be written beside the new version
    let saved = screen(mine, json!({"op":"save_as_dxf","session":mine,"path":dir.join("house/plan.edited.dxf"),"passport":true}));
    assert!(saved.is_ok(), "{saved:?}");

    // by name the program goes on with the file as it is now, not with the person's older one
    let again = ok(json!({"op":"open","file":"house/plan.dxf"}));
    assert_eq!((&again["session"], &again["reused"]), (&theirs["session"], &json!(true)));
    cb_close(mine);
}

/// What a program edited and has not saved is not dropped either when the file changes: it is there under its number.
#[test]
fn a_new_version_of_a_file_does_not_drop_the_edits_of_a_program() {
    let (_g, dir) = setup();
    let file = dir.join("house/agent.dxf");
    std::fs::copy(fixture("sikkatu-p01.dxf"), &file).unwrap();
    let s = ok(json!({"op":"open","file":"house/agent.dxf"}))["session"].as_u64().unwrap();
    ok(json!({"op":"add","session":s,"type":"POINT","params":{"at":[1,2]}}));
    std::fs::copy(fixture("sikkatu-p03.dxf"), &file).unwrap();
    let fresh = ok(json!({"op":"open","file":"house/agent.dxf"}))["session"].as_u64().unwrap();
    assert_ne!(fresh, s);
    assert_eq!(ok(json!({"op":"status","session":s}))["unsaved"], true);
    // nothing to lose any more: the old one goes with the next look at the file
    ok(json!({"op":"undo","session":s}));
    ok(json!({"op":"info","file":"house/agent.dxf"}));
    assert_eq!(ask(json!({"op":"status","session":s})).0, 404);
}

/// A request that names a file the person has open works in the person's session, also when a program had the file open
/// before: there were two sessions of one file, and which one a name meant was chance.
#[test]
fn a_file_on_the_screen_is_the_one_a_name_means() {
    let (_g, dir) = setup();
    let file = dir.join("house/shared.dxf");
    std::fs::copy(fixture("sikkatu-p01.dxf"), &file).unwrap();
    let before = ok(json!({"op":"open","file":"house/shared.dxf"}));
    let mine = screen_opens(&file);
    for _ in 0..3 {
        let o = ok(json!({"op":"open","file":"house/shared.dxf"}));
        assert_eq!((&o["session"], &o["screen"], &o["reused"]), (&json!(mine), &json!(true), &json!(true)), "before: {before}");
    }
    ok(json!({"op":"add","file":"house/shared.dxf","type":"POINT","params":{"at":[1,2]}}));
    assert_eq!(screen(mine, json!({"op":"status","session":mine})).unwrap()["rev"], 1, "the person sees the edit");
    cb_close(mine);
}

/// `close` and `close_all` close what requests opened. The drawing on the screen stays, whichever token asks.
#[test]
fn no_request_closes_what_is_on_the_screen() {
    let (_g, dir) = setup();
    let file = dir.join("house/open.dxf");
    std::fs::copy(fixture("sikkatu-p01.dxf"), &file).unwrap();
    let mine = screen_opens(&file);
    line(mine, 5);
    let agent = ok(json!({"op":"new_dxf"}))["session"].as_u64().unwrap();

    let (st, v) = ask_read(json!({"op":"close_all"}));
    // `new_dxf` holds a drawing that no file has: the token that only reads does not throw it away
    assert_eq!((st, &v["data"]), (200, &json!({"closed": [], "kept": [mine, agent]})), "{v}");
    let (st, v) = ask_read(json!({"op":"close","session":agent}));
    assert_eq!((st, &v["error"]["reason"]), (403, &json!("read_only_token")), "{v}");

    for reply in [ask(json!({"op":"close","session":mine})), ask_read(json!({"op":"close","session":mine}))] {
        assert_eq!(reply, (200, json!({"ok": true, "bytes": reply.1["bytes"], "data": {"closed": null, "kept": mine, "screen": true}})));
    }
    assert_eq!(ok(json!({"op":"close_all"})), json!({"closed": [agent], "kept": [mine]}));
    assert_eq!(screen(mine, json!({"op":"status","session":mine})).unwrap()["unsaved"], true);

    // the app closes it, and only then it is gone
    cb_close(mine);
    assert!(sessions().is_empty());
    assert_eq!(ask(json!({"op":"close","session":mine})).0, 404);

    // a file that was only read goes with the token that only reads
    let read = ok(json!({"op":"open","file":"house/open.dxf"}))["session"].as_u64().unwrap();
    assert_eq!(ask_read(json!({"op":"close","session":read})).0, 200);
}

/// Programs hold all the places of the API: the person makes a new drawing and a new model all the same, and what the
/// person has open takes no place of theirs.
#[test]
fn four_files_of_programs_leave_the_person_room() {
    let (_g, dir) = setup();
    for _ in 0..MAX_API_SESSIONS {
        ok(json!({"op":"new_dxf"}));
    }
    assert_eq!(ask(json!({"op":"new_dxf"})).0, 400, "no fifth one for a program");

    let drawing = screen(0, json!({"op":"new_dxf","units":"mm","template":"house_sketch"})).unwrap();
    let model = screen(0, json!({"op":"new_ifc","name":"House","storeys":[{"name":"1","elevation":0}]})).unwrap();
    let (d, m) = (drawing["session"].as_u64().unwrap(), model["session"].as_u64().unwrap());
    assert_eq!((&drawing["format"], &drawing["rev"], &drawing["unsaved"]), (&json!("dxf"), &json!(0), &json!(true)), "{drawing}");
    assert_eq!((&model["format"], model["storeys"].as_array().map(Vec::len)), (&json!("ifc"), Some(1)), "{model}");
    line(d, 9);
    let path = dir.join("house/mine.ifc");
    screen(m, json!({"op":"save","session":m,"path":path})).unwrap();
    assert!(path.is_file());

    let h = ok(json!({"op":"health"}));
    assert_eq!((&h["sessions"], &h["max_sessions"]), (&json!(MAX_API_SESSIONS), &json!(MAX_API_SESSIONS)));
    let on_screen: Vec<u64> = sessions().iter().filter(|s| s["screen"] == true).map(|s| s["session"].as_u64().unwrap()).collect();
    assert_eq!(on_screen, vec![d, m]);

    // the other way round: two documents on the screens, and all the places are free for programs
    ok(json!({"op":"close_all"}));
    for _ in 0..MAX_API_SESSIONS {
        ok(json!({"op":"new_dxf"}));
    }
    cb_close(d);
    cb_close(m);

    // the entry without a session makes documents and nothing else
    let e = screen(0, json!({"op":"close_all"})).unwrap_err();
    assert!(e.contains("no_session"), "{e}");
}

// ------------------------------------------------------------------------------------------ revisions

/// A program that watches `rev` sees every change: a number never stands for two states of the document.
#[test]
fn a_revision_number_is_never_given_twice() {
    let (_g, dir) = setup();
    let house = dir.join("house/rev.ifc");
    std::fs::copy(fixture("sikkatu-house-b.ifc"), &house).unwrap();
    let ifc = ok(json!({"op":"open","file":"house/rev.ifc"}))["session"].as_u64().unwrap();
    let dxf = ok(json!({"op":"new_dxf"}))["session"].as_u64().unwrap();
    for (s, edit) in [
        (dxf, json!({"op":"add","session":dxf,"type":"POINT","params":{"at":[1,2]}})),
        (ifc, json!({"op":"edit","session":ifc,"action":"add_storey","params":{"name":"Roof","elevation":9},"validate":false})),
    ] {
        let rev = |op: &str| ok(json!({"op":op,"session":s}))["rev"].as_u64().unwrap();
        assert_eq!(ok(edit.clone())["rev"], 1);
        assert_eq!(ok(edit.clone())["rev"], 2);
        assert_eq!(rev("undo"), 1, "the state it was before, under its number");
        assert_eq!(ok(edit.clone())["rev"], 3, "not 2 again: that was another state");
        assert_eq!((rev("undo"), rev("undo"), rev("redo"), rev("redo")), (1, 0, 1, 3));
        let h = ok(json!({"op":"history","session":s}));
        let revs: Vec<u64> = h["entries"].as_array().unwrap().iter().map(|e| e["rev"].as_u64().unwrap()).collect();
        assert_eq!((revs, &h["rev"]), (vec![1, 3], &json!(3)));
        // a refused edit and a dry run give no number
        assert_ne!(ask(json!({"op":"edit","session":s,"target":"0","action":"no_such_action"})).0, 200);
        assert_eq!(ok(edit)["rev"], 4);
    }
}

/// The state that was saved is known by its number: another edit in place of the saved one is not saved.
#[test]
fn an_edit_in_place_of_a_saved_one_is_unsaved() {
    let (_g, _dir) = setup();
    let s = ok(json!({"op":"new_dxf"}))["session"].as_u64().unwrap();
    let point = |x: i32| ok(json!({"op":"add","session":s,"type":"POINT","params":{"at":[x,0]}}));
    point(1);
    point(2);
    assert_eq!(ok(json!({"op":"save_as_dxf","session":s,"file":"house/point.dxf"}))["unsaved"], false);
    assert_eq!(ok(json!({"op":"undo","session":s}))["unsaved"], true);
    assert_eq!(point(3)["unsaved"], true);
    assert_eq!(ok(json!({"op":"undo","session":s}))["unsaved"], true);
}

// ------------------------------------------------------------------------------------------ a translated copy

/// The texts of a copy go into the copy: the drawing of the session keeps its words, its history, what can be redone
/// and what is unsaved.
#[test]
fn a_translated_copy_leaves_the_drawing_as_it_is() {
    let (_g, dir) = setup();
    let s = screen(0, json!({"op":"new_dxf"})).unwrap()["session"].as_u64().unwrap();
    for (y, text) in [(0, "Кухня"), (500, "Спальня")] {
        screen(s, json!({"op":"add","session":s,"type":"TEXT","params":{"at":[0,y],"height":100,"text":text}})).unwrap();
    }
    line(s, 100);
    screen(s, json!({"op":"undo","session":s})).unwrap();
    let before = screen(s, json!({"op":"status","session":s})).unwrap();
    assert_eq!((&before["rev"], &before["can_redo"]), (&json!(2), &json!(true)));
    let texts = texts_of(s);
    let kitchen = texts.iter().find(|t| t.1 == "Кухня").unwrap().0.clone();

    for (op, name) in [("save_as_dxf", "copy.dxf"), ("save_as_dwg", "copy.dwg")] {
        let to = dir.join("house").join(name);
        let req = json!({"op":op,"session":s,"path":to,"texts":[{"id":kitchen,"text":"Kitchen"},{"id":"FFFFFF","text":"nobody"}]});
        let r = screen(s, req).unwrap();
        assert_eq!(r["texts"], json!({"applied": 1, "unchanged": 0, "unknown": 1, "failed": []}), "{r}");
        assert_eq!((&r["copy"], &r["unsaved"]), (&json!(true), &json!(true)), "{r}");
        let mut found = words(&to);
        found.sort();
        assert_eq!(found, ["Kitchen", "Спальня"], "{name}");
    }
    assert_eq!(texts_of(s), texts, "the drawing on the screen says what it said");
    assert_eq!(screen(s, json!({"op":"status","session":s})).unwrap(), before);
    let redone = screen(s, json!({"op":"redo","session":s})).unwrap();
    assert_eq!((&redone["redone"], &redone["rev"]), (&json!("add"), &json!(3)), "what the person undid comes back");

    // not over the source, and not as an edit with a passport
    let own = dir.join("house/own.dxf");
    screen(s, json!({"op":"save_as_dxf","session":s,"path":own})).unwrap();
    let t = screen_opens(&own);
    for extra in [json!({"overwrite":true}), json!({"path":dir.join("house/p.dxf"),"passport":true})] {
        let mut req = json!({"op":"save_as_dxf","session":t,"texts":[]});
        req.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let e = screen(t, req).unwrap_err();
        assert!(e.contains("bad_args"), "{e}");
    }
    cb_close(s);
    cb_close(t);
}

#[test]
fn a_translated_copy_leaves_the_model_as_it_is() {
    let (_g, dir) = setup();
    let file = dir.join("house/words.ifc");
    std::fs::copy(fixture("sikkatu-house-b.ifc"), &file).unwrap();
    let s = screen_opens(&file);
    for name in ["Roof", "Attic"] {
        let req = json!({"op":"edit","session":s,"action":"add_storey","params":{"name":name,"elevation":9},"validate":false});
        screen(s, req).unwrap();
    }
    screen(s, json!({"op":"undo","session":s})).unwrap();
    let look = |op: &str| screen(s, json!({"op":op,"session":s})).unwrap();
    let (status, texts) = (look("status"), look("extract_texts"));
    let history = look("history");
    let roof = texts["texts"].as_array().unwrap().iter().find(|t| t["text"] == "Roof").unwrap()["id"].clone();
    let plain = dir.join("house/plain.ifc");
    screen(s, json!({"op":"save","session":s,"path":plain})).unwrap();

    let copy = dir.join("house/words_es.ifc");
    let r = screen(s, json!({"op":"save","session":s,"path":copy,"texts":[{"id":roof,"text":"Azotea"}]})).unwrap();
    assert_eq!(r["texts"], json!({"applied": 1, "unchanged": 0, "unknown": 0, "failed": []}), "{r}");
    let c = ok(json!({"op":"open","file":"house/words_es.ifc"}))["session"].clone();
    let translated = ok(json!({"op":"extract_texts","session":c,"max_reply_bytes":0}));
    let said: Vec<&str> = translated["texts"].as_array().unwrap().iter().map(|t| t["text"].as_str().unwrap()).collect();
    assert!(said.contains(&"Azotea") && !said.contains(&"Roof"), "{said:?}");

    assert_eq!(look("status"), status);
    assert_eq!(look("extract_texts"), texts);
    assert_eq!(look("history"), history);
    // the model is written with the same bytes as before the copy
    let after = dir.join("house/plain2.ifc");
    screen(s, json!({"op":"save","session":s,"path":after})).unwrap();
    assert_eq!(std::fs::read(&plain).unwrap(), std::fs::read(&after).unwrap());
    // "Redo" gives back the storey the person took back, not the translation
    screen(s, json!({"op":"redo","session":s})).unwrap();
    let names = look("extract_texts").to_string();
    assert!(names.contains("Attic") && names.contains("Roof") && !names.contains("Azotea"), "{names}");
    cb_close(s);
}
