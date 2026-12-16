// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stage C5: `slide`, `resize_opening` and `move_normal` on the FZK-Haus model and on elements made by `add_wall`
// and `add_window`. Each edit is one undo step that gives the file back byte for byte, and the validator finds
// nothing new. Lengths are metres.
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
        let d = std::env::temp_dir().join(format!("sikkatu-ifcopening-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        {
            let (name, rel) = ("fzk.ifc", "ref_ifc/AC20-FZK-Haus.ifc");
            let src = data(rel);
            assert!(src.exists(), "fixture missing: {rel} (run tests/data/fetch_samples.py)");
            std::fs::copy(&src, d.join(name)).unwrap();
        }
        d
    });
    ok(json!({"op":"close_all"}));
    (guard, dir.clone())
}

fn ask(req: Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), true);
    (
        s,
        serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")),
    )
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(req.clone());
    assert_eq!(s, 200, "{req} -> {v}");
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

fn open() -> u64 {
    open_file("fzk.ifc")
}

fn open_file(file: &str) -> u64 {
    ok(json!({"op":"open","file":file}))["session"].as_u64().unwrap()
}

fn close(s: u64) {
    ok(json!({"op":"close","session":s}));
}

fn named(s: u64, class: &str, name: &str) -> String {
    let d = ok(json!({"op":"find","session":s,"selector":class,"limit":2000}));
    d["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == name)
        .unwrap_or_else(|| panic!("no {class} named {name}"))["guid"]
        .as_str()
        .unwrap()
        .to_string()
}

fn run(s: u64, action: &str, target: &str, params: Value) -> (u16, Value) {
    ask(json!({"op":"edit","session":s,"action":action,"target":target,"params":params}))
}

fn edit(s: u64, action: &str, target: &str, params: Value) -> Value {
    let (st, v) = run(s, action, target, params.clone());
    assert_eq!((st, &v["ok"]), (200, &json!(true)), "{action} {params} -> {v}");
    v["data"].clone()
}

fn attr(g: &Value, name: &str) -> Option<f64> {
    g["attributes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .and_then(|a| a["value"].as_f64())
}

fn bbox(s: u64, guid: &str) -> [f64; 6] {
    let d = ok(json!({"op":"bbox","session":s,"guid":guid}));
    let a = d["bbox"].as_array().unwrap();
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}

fn shifted(a: &[f64; 6], b: &[f64; 6]) -> [f64; 3] {
    [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
}

fn near3(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= tol)
}

fn save(s: u64, dir: &Path, name: &str) -> Vec<u8> {
    ok(json!({"op":"save","session":s,"file":name}));
    std::fs::read(dir.join(name)).unwrap()
}

fn axis(d: &Value) -> [f64; 3] {
    [d["axis"][0].as_f64().unwrap(), d["axis"][1].as_f64().unwrap(), 0.0]
}

/// Undo the last edit; the saved file must be what it was before it, to the byte.
fn undo_is_exact(s: u64, dir: &Path, before: &[u8], tag: &str) {
    ok(json!({"op":"undo","session":s}));
    let after = save(s, dir, &format!("undone_{tag}.ifc"));
    assert!(after == before, "{tag}: undo did not give the file back ({} vs {} bytes)", after.len(), before.len());
}

const WINDOW: &str = "EG-Fenster-6";
const WALL: &str = "Wand-Ext-ERDG-1";

#[test]
fn slide_window() {
    let (_g, dir) = setup();
    let s = open();
    let win = named(s, "IfcWindow", WINDOW);
    let before = save(s, &dir, "before_slide.ifc");
    let b0 = bbox(s, &win);
    // 0.5 m one way or the other, whichever the wall has room for
    let mut done = None;
    for a in [0.5, -0.5] {
        let (st, v) = run(s, "slide", &win, json!({"along": a}));
        if st == 200 {
            done = Some((a, v["data"].clone()));
            break;
        }
        assert_eq!(v["error"]["code"], "edit_failed", "{v}");
    }
    let (along, d) = done.expect("the window can slide 0.5 m one way or the other");
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    let info = &d;
    let ax = axis(info);
    let want = [ax[0] * along, ax[1] * along, 0.0];
    let moved = shifted(&b0, &bbox(s, &win));
    assert!(near3(moved, want, 1e-3), "the window moved {moved:?}, not {want:?}: {d}");
    let span_before = info["span_along_before_m"].as_array().unwrap();
    let span_after = info["span_along_after_m"].as_array().unwrap();
    for k in 0..2 {
        let (a, b) = (span_before[k].as_f64().unwrap(), span_after[k].as_f64().unwrap());
        assert!((b - a - along).abs() < 1e-3, "the opening moved {} not {along}: {info}", b - a);
    }
    assert_eq!(info["fillers"].as_array().unwrap().len(), 1, "{info}");
    ok(json!({"op":"validate","session":s}));
    undo_is_exact(s, &dir, &before, "slide");
    assert!(near3(shifted(&b0, &bbox(s, &win)), [0.0; 3], 1e-9), "the window is back");
    close(s);
}

#[test]
fn slide_by_the_opening_moves_the_window_too() {
    let (_g, _dir) = setup();
    let s = open();
    let win = named(s, "IfcWindow", WINDOW);
    let b0 = bbox(s, &win);
    let d0 = edit(s, "slide", &win, json!({"along": 0.1}));
    let opening = d0["opening"].as_str().unwrap().to_string();
    ok(json!({"op":"undo","session":s}));
    let d1 = edit(s, "slide", &opening, json!({"along": 0.1}));
    let ax = axis(&d1);
    assert!(near3(shifted(&b0, &bbox(s, &win)), [ax[0] * 0.1, ax[1] * 0.1, 0.0], 1e-3), "{d1}");
    close(s);
}

#[test]
fn slide_out_of_wall() {
    let (_g, _dir) = setup();
    let s = open();
    let win = named(s, "IfcWindow", WINDOW);
    let b0 = bbox(s, &win);
    for a in [100.0, -100.0, 0.0] {
        let (st, v) = run(s, "slide", &win, json!({"along": a}));
        if a == 0.0 {
            assert_eq!((st, v["error"]["code"].as_str()), (400, Some("bad_args")), "{v}");
            continue;
        }
        assert_eq!((st, v["error"]["code"].as_str()), (422, Some("edit_failed")), "{v}");
        let msg = v["error"]["msg"].as_str().unwrap();
        assert!(msg.contains("leave the wall"), "{msg}");
    }
    assert_eq!(ok(json!({"op":"history","session":s}))["entries"].as_array().unwrap().len(), 0);
    assert!(near3(shifted(&b0, &bbox(s, &win)), [0.0; 3], 1e-9));
    // a wall is not slid
    let wall = named(s, "IfcWallStandardCase", WALL);
    let (st, v) = run(s, "slide", &wall, json!({"along": 0.1}));
    assert_eq!(st, 422, "{v}");
    close(s);
}

#[test]
fn resize_window() {
    let (_g, dir) = setup();
    let s = open();
    let win = named(s, "IfcWindow", WINDOW);
    let before = save(s, &dir, "before_resize.ifc");
    let g = ok(json!({"op":"get","session":s,"guid":win}));
    assert_eq!(attr(&g, "OverallWidth"), Some(2.0));
    let d = edit(s, "resize_opening", &win, json!({"width": 1.0}));
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    let info = &d;
    assert!((info["width_m_after"].as_f64().unwrap() - 1.0).abs() < 1e-3, "{info}");
    assert!((info["height_m_after"].as_f64().unwrap() - 1.2).abs() < 1e-3, "{info}");
    assert!((info["sill_m_after"].as_f64().unwrap() - info["sill_m_before"].as_f64().unwrap()).abs() < 1e-3, "{info}");
    assert!(info["warnings"][0].as_str().unwrap().contains("not changed"), "{info}");
    let g = ok(json!({"op":"get","session":s,"guid":win}));
    assert_eq!((attr(&g, "OverallWidth"), attr(&g, "OverallHeight")), (Some(1.0), Some(1.2)));
    ok(json!({"op":"validate","session":s}));
    // the new size is in the saved file: asking for it again changes nothing
    let saved = save(s, &dir, "resized.ifc");
    assert!(saved != before);
    let s2 = ok(json!({"op":"open","file":"resized.ifc"}))["session"].as_u64().unwrap();
    let (st, v) = run(s2, "resize_opening", &win, json!({"width": 1.0}));
    assert_eq!((st, v["error"]["code"].as_str()), (400, Some("bad_args")), "{v}");
    assert!(v["error"]["msg"].as_str().unwrap().contains("already"), "{v}");
    close(s2);
    undo_is_exact(s, &dir, &before, "resize");
    close(s);
}

#[test]
fn resize_height_and_sill() {
    let (_g, dir) = setup();
    let s = open();
    let win = named(s, "IfcWindow", WINDOW);
    let before = save(s, &dir, "before_hs.ifc");
    let b0 = bbox(s, &win);
    let d = edit(s, "resize_opening", &win, json!({"height": 1.0, "sill": 0.9}));
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    let info = &d;
    assert!((info["height_m_after"].as_f64().unwrap() - 1.0).abs() < 1e-3, "{info}");
    assert!((info["sill_m_after"].as_f64().unwrap() - 0.9).abs() < 1e-3, "{info}");
    assert!((info["width_m_after"].as_f64().unwrap() - 2.0).abs() < 1e-3, "{info}");
    // the window follows the sill: its frame is where the old sill was, plus the change of the sill
    let moved = shifted(&b0, &bbox(s, &win));
    let dz = 0.9 - info["sill_m_before"].as_f64().unwrap();
    assert!(near3(moved, [0.0, 0.0, dz], 1e-3), "the window moved {moved:?}, expected a lift of {dz}: {d}");
    undo_is_exact(s, &dir, &before, "hs");
    close(s);
}

#[test]
fn resize_is_refused_when_it_does_not_fit() {
    let (_g, _dir) = setup();
    let s = open();
    let win = named(s, "IfcWindow", WINDOW);
    for p in [json!({"width": 60.0}), json!({"height": 30.0}), json!({"sill": 50.0})] {
        let (st, v) = run(s, "resize_opening", &win, p.clone());
        assert_eq!((st, v["error"]["code"].as_str()), (422, Some("edit_failed")), "{p} -> {v}");
    }
    let (st, v) = run(s, "resize_opening", &win, json!({}));
    assert_eq!((st, v["error"]["code"].as_str()), (400, Some("bad_args")), "{v}");
    let (st, v) = run(s, "resize_opening", &win, json!({"width": -1.0}));
    assert_eq!(st, 400, "{v}");
    assert_eq!(ok(json!({"op":"history","session":s}))["entries"].as_array().unwrap().len(), 0);
    close(s);
}

#[test]
fn move_normal_wall() {
    let (_g, dir) = setup();
    let s = open();
    let wall = named(s, "IfcWallStandardCase", WALL);
    let win = named(s, "IfcWindow", WINDOW);
    let before = save(s, &dir, "before_normal.ifc");
    let (bw, bwin) = (bbox(s, &wall), bbox(s, &win));
    let d = edit(s, "move_normal", &wall, json!({"by": 0.3}));
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    let info = &d;
    let (ax, n) = (axis(info), [info["normal"][0].as_f64().unwrap(), info["normal"][1].as_f64().unwrap(), 0.0]);
    // the normal is the axis turned a quarter to the left
    assert!((n[0] + ax[1]).abs() < 1e-6 && (n[1] - ax[0]).abs() < 1e-6, "{info}");
    let want = [n[0] * 0.3, n[1] * 0.3, 0.0];
    let (mw, mwin) = (shifted(&bw, &bbox(s, &wall)), shifted(&bwin, &bbox(s, &win)));
    assert!(near3(mw, want, 1e-3), "the wall moved {mw:?}, not {want:?}: {d}");
    assert!(near3(mwin, want, 1e-3), "the window moved {mwin:?}, not {want:?}");
    // the distance between the old axis and the new one is `by`, and the move is square to the axis
    let across = mw[0] * n[0] + mw[1] * n[1];
    let along = mw[0] * ax[0] + mw[1] * ax[1];
    assert!((across - 0.3).abs() < 1e-3 && along.abs() < 1e-3, "{across} {along}");
    ok(json!({"op":"validate","session":s}));
    undo_is_exact(s, &dir, &before, "normal");
    // the other way
    let d = edit(s, "move_normal", &wall, json!({"by": -0.2}));
    let mw = shifted(&bw, &bbox(s, &wall));
    assert!(near3(mw, [n[0] * -0.2, n[1] * -0.2, 0.0], 1e-3), "{mw:?}: {d}");
    ok(json!({"op":"undo","session":s}));
    // not a wall, no distance
    let (st, v) = run(s, "move_normal", &win, json!({"by": 0.3}));
    assert_eq!(st, 422, "{v}");
    let (st, v) = run(s, "move_normal", &wall, json!({}));
    assert_eq!(st, 400, "{v}");
    close(s);
}

#[test]
fn a_wall_and_a_window_made_here_slide_and_resize() {
    let (_g, dir) = setup();
    let s = open();
    let w = edit_new(s, "add_wall", json!({"start":[100.0, 100.0],"end":[110.0, 100.0],"thickness":0.2,"height":3.0}));
    let win = {
        let d = ok(json!({"op":"edit","session":s,"action":"add_window","target":w,
                          "params":{"at":3.0,"width":1.0,"height":1.2}}));
        d["created"][0].as_str().unwrap().to_string()
    };
    let before = save(s, &dir, "before_made.ifc");
    let b0 = bbox(s, &win);
    let d = edit(s, "slide", &win, json!({"along": 2.0}));
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    assert!(near3(shifted(&b0, &bbox(s, &win)), [2.0, 0.0, 0.0], 1e-3), "{d}");
    // a wall made here has its drawn line as `Axis` (stage C14)
    assert_eq!(d["axis_from"], "Axis", "{d}");
    // 3 + 2 + 0.5 = 5.5; 8 m more would leave a wall of 10 m
    let (st, v) = run(s, "slide", &win, json!({"along": 8.0}));
    assert_eq!(st, 422, "{v}");
    // a window of 3 m at the same place: from 4 to 7 on a 10 m wall, it fits; 6 m does not move the sides out
    let d = edit(s, "resize_opening", &win, json!({"width": 3.0, "height": 1.0, "sill": 1.0}));
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    let i = &d;
    assert!((i["width_m_after"].as_f64().unwrap() - 3.0).abs() < 1e-3, "{i}");
    assert!((i["height_m_after"].as_f64().unwrap() - 1.0).abs() < 1e-3, "{i}");
    assert!((i["sill_m_after"].as_f64().unwrap() - 1.0).abs() < 1e-3, "{i}");
    let (st, v) = run(s, "resize_opening", &win, json!({"width": 12.0}));
    assert_eq!(st, 422, "{v}");
    ok(json!({"op":"undo","session":s}));
    ok(json!({"op":"undo","session":s}));
    let after = save(s, &dir, "undone_made.ifc");
    assert!(after == before, "undo gives the made model back");
    // the wall moves across and takes the window with it: left of an axis along +x is +y
    let wall_box = bbox(s, &w);
    let d = edit(s, "move_normal", &w, json!({"by": 1.5}));
    assert_eq!(d["axis_from"], "Axis", "{d}");
    assert!(near3(shifted(&wall_box, &bbox(s, &w)), [0.0, 1.5, 0.0], 1e-3), "{d}");
    assert!(near3(shifted(&b0, &bbox(s, &win)), [0.0, 1.5, 0.0], 1e-3), "{d}");
    close(s);
}

fn edit_new(s: u64, action: &str, params: Value) -> String {
    let d = ok(json!({"op":"edit","session":s,"action":action,"params":params}));
    d["created"][0].as_str().unwrap().to_string()
}

#[test]
fn deleting_a_wall_leaves_its_window_and_names_it() {
    let (_g, _dir) = setup();
    let s = open();
    let wall = named(s, "IfcWallStandardCase", WALL);
    let win = named(s, "IfcWindow", WINDOW);
    let windows = ok(json!({"op":"find","session":s,"selector":"IfcWindow","limit":1}))["total"].as_u64().unwrap();
    let d = edit(s, "delete", &wall, json!({}));
    let orphans: Vec<&str> = d["orphaned_fillings"].as_array().expect("orphaned_fillings").iter().filter_map(|g| g.as_str()).collect();
    assert!(orphans.contains(&win.as_str()), "{d}");
    assert!(!d["deleted"].as_array().unwrap().iter().any(|g| g == win.as_str()), "the window is not deleted: {d}");
    let after = ok(json!({"op":"find","session":s,"selector":"IfcWindow","limit":1}))["total"].as_u64().unwrap();
    assert_eq!(after, windows, "every window is still there");
    // a window deleted on its own names nothing
    let d = edit(s, "delete", &win, json!({}));
    assert!(d.get("orphaned_fillings").is_none(), "{d}");
    close(s);
}

#[test]
fn the_actions_are_listed() {
    let (_g, _dir) = setup();
    let s = open();
    let (st, v) = ask(json!({"op":"edit","session":s,"action":"no_such_action","target":"x"}));
    assert_eq!(st, 400, "{v}");
    let msg = v["error"]["msg"].as_str().unwrap();
    for a in ["slide", "resize_opening", "move_normal"] {
        assert!(msg.contains(a), "{msg}");
    }
    close(s);
}

/// Every door and window of the FZK-Haus (the only sample with any): each edit either works (and is undone
/// exactly, the validator finding nothing new) or says why not, with a code of the API and not a crash.
#[test]
fn every_door_and_window_of_the_samples_works_or_says_why() {
    let (_g, dir) = setup();
    let mut worked = [0usize; 3];
    let mut refused_total = 0usize;
    for file in ["fzk.ifc"] {
        let s = open_file(file);
        let base = save(s, &dir, &format!("sweep_{file}"));
        let mut asked = 0usize;
        let mut slid = 0usize;
        let mut resized = 0usize;
        let mut refusals: std::collections::BTreeMap<String, usize> = Default::default();
        for class in ["IfcWindow", "IfcDoor"] {
            let items = ok(json!({"op":"find","session":s,"selector":class,"limit":25}));
            for it in items["items"].as_array().unwrap() {
                let g = it["guid"].as_str().unwrap();
                asked += 1;
                for (action, p) in [("slide", json!({"along": 0.05})), ("resize_opening", json!({"width": 0.6}))] {
                    let (st, v) = run(s, action, g, p);
                    if st == 200 {
                        assert_eq!(v["data"]["validate"]["new_errors"], 0, "{file} {action} {g}: {v}");
                        ok(json!({"op":"undo","session":s}));
                        if action == "slide" {
                            slid += 1;
                        } else {
                            resized += 1;
                        }
                    } else {
                        let code = v["error"]["code"].as_str().unwrap_or("?").to_string();
                        assert!(
                            matches!(code.as_str(), "bad_args" | "edit_failed" | "not_supported_for_format" | "model_broken"),
                            "{file} {action} {g}: {v}"
                        );
                        let why: String = v["error"]["msg"].as_str().unwrap_or("").chars().take(70).collect();
                        *refusals.entry(format!("{action}: {why}")).or_default() += 1;
                        refused_total += 1;
                    }
                }
            }
        }
        println!("{file}: {asked} doors and windows, {slid} slides and {resized} resizes worked; refused: {refusals:#?}");
        let end = save(s, &dir, &format!("sweep_end_{file}"));
        assert!(end == base, "{file}: the sweep left the file as it was");
        if file == "fzk.ifc" {
            worked = [asked, slid, resized];
        }
        close(s);
    }
    // 16 doors and windows: all slide, and all but the two whose opening is a free polygon resize
    assert_eq!(worked[0], 16, "{worked:?}");
    assert_eq!(worked[1], 16, "{worked:?}");
    assert!(worked[2] >= 12 && refused_total == 16 - worked[2], "{worked:?} {refused_total}");
}
