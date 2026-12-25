// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Phase 6A (supreme spec 9A.5): new elements and copies in an IFC model, through the global API. Every new element
// goes through the library's checked authoring batches and the validator of `edit` (a change that adds a validation
// error is refused and undone), so a successful call is also a valid model. Lengths are metres, like `move`.
use std::collections::BTreeSet;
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
        let d = std::env::temp_dir().join(format!("sikkatu-ifcauthor-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        for (name, rel) in [
            ("fzk.ifc", "ref_ifc/AC20-FZK-Haus.ifc"),
            ("arch.ifc", "mep_ifc/Building-Architecture.ifc"),
            ("duplex.ifc", "mep_ifc/Duplex_MEP_20110907.ifc"),
        ] {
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

fn fail(req: Value, status: u16, code: &str) -> Value {
    let (s, v) = ask(req.clone());
    assert_eq!((s, v["error"]["code"].as_str()), (status, Some(code)), "{req} -> {v}");
    v
}

fn open(file: &str) -> u64 {
    ok(json!({"op":"open","file":file}))["session"].as_u64().unwrap()
}

fn close(s: u64) {
    ok(json!({"op":"close","session":s}));
}

fn total(s: u64, class: &str) -> u64 {
    ok(json!({"op":"find","session":s,"selector":class,"limit":1}))["total"]
        .as_u64()
        .unwrap()
}

fn first(s: u64, class: &str) -> String {
    ok(json!({"op":"find","session":s,"selector":class,"limit":1}))["items"][0]["guid"]
        .as_str()
        .unwrap()
        .to_string()
}

fn guids(s: u64, class: &str) -> BTreeSet<String> {
    ok(json!({"op":"find","session":s,"selector":class,"limit":2000}))["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["guid"].as_str().unwrap().to_string())
        .collect()
}

fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    ok(r)
}

fn bbox(s: u64, guid: &str) -> [f64; 6] {
    let d = ok(json!({"op":"bbox","session":s,"guid":guid}));
    let a = d["bbox"].as_array().unwrap();
    std::array::from_fn(|i| a[i].as_f64().unwrap())
}

fn close_to(a: &[f64; 6], b: &[f64; 6], tol: f64) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

fn step_entity_count(path: &Path) -> usize {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| l.starts_with('#') && l.contains("=IFC"))
        .count()
}

fn new_guid(d: &Value) -> String {
    d["created"][0]
        .as_str()
        .unwrap_or_else(|| panic!("nothing created in {d}"))
        .to_string()
}

#[test]
fn a_wall_is_made_where_it_was_asked_and_the_model_stays_valid() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let (walls, rev) = (
        total(s, "IfcWall"),
        ok(json!({"op":"history","session":s}))["rev"].as_u64().unwrap(),
    );
    let before = guids(s, "IfcWall");
    let d = edit(
        s,
        "add_wall",
        None,
        json!({"start":[100.0, 100.0],"end":[105.0, 100.0],"thickness":0.2,"height":3.0,"name":"Neue Wand"}),
    );
    assert_eq!(d["applied"], 1, "{d}");
    assert_eq!(d["class"], "IfcWall", "{d}");
    assert_eq!(d["rev"].as_u64(), Some(rev + 1));
    assert_eq!(d["validate"]["new_errors"], 0, "the validator found nothing new: {d}");
    let g = new_guid(&d);
    assert_eq!(total(s, "IfcWall"), walls + 1);
    assert!(!before.contains(&g));
    let b = bbox(s, &g);
    // 5 m along x, 0.2 m across y, 3 m up (the storey's own base): a box, to a millimetre
    assert!(
        (b[3] - b[0] - 5.0).abs() < 1e-3 && (b[4] - b[1] - 0.2).abs() < 1e-3 && (b[5] - b[2] - 3.0).abs() < 1e-3,
        "{b:?}"
    );
    assert!((b[0] - 100.0).abs() < 1e-3 && (b[1] - 99.9).abs() < 1e-3, "{b:?}");
    let g2 = ok(json!({"op":"get","session":s,"guid":g}));
    assert_eq!(g2["name"], "Neue Wand", "{g2}");
    close(s);
}

#[test]
fn every_element_kind_is_made_and_a_save_reads_back() {
    let (_g, dir) = setup();
    let s = open("fzk.ifc");
    let n0 = guids(s, "IfcRoot");
    let storey = first(s, "IfcBuildingStorey");
    let a = edit(
        s,
        "add_slab",
        None,
        json!({"points":[[100,100],[104,100],[104,103],[100,103]],"thickness":0.25,"name":"Platte","storey":storey}),
    );
    let slab = new_guid(&a);
    assert!((a["area"].as_f64().unwrap() - 12.0).abs() < 1e-9, "{a}");
    let b = bbox(s, &slab);
    assert!(
        (b[3] - b[0] - 4.0).abs() < 1e-3 && (b[4] - b[1] - 3.0).abs() < 1e-3 && (b[5] - b[2] - 0.25).abs() < 1e-3,
        "{b:?}"
    );
    let c = new_guid(&edit(
        s,
        "add_column",
        None,
        json!({"at":[102,101.5],"width":0.3,"depth":0.4,"height":2.8}),
    ));
    let b = bbox(s, &c);
    assert!(
        close_to(&b, &[101.85, 101.3, b[2], 102.15, 101.7, b[2] + 2.8], 1e-3),
        "{b:?}"
    );
    let r = new_guid(&edit(
        s,
        "add_column",
        None,
        json!({"at":[103,101.5],"width":0.4,"height":2.8,"round":true}),
    ));
    let b = bbox(s, &r);
    assert!((b[3] - b[0] - 0.4).abs() < 2e-3, "{b:?}");
    let beam = new_guid(&edit(
        s,
        "add_beam",
        None,
        json!({"start":[100,100,3.0],"end":[104,100,3.0],"width":0.2,"depth":0.4}),
    ));
    let b = bbox(s, &beam);
    assert!(
        (b[3] - b[0] - 4.0).abs() < 1e-3 && (b[5] - b[2] - 0.4).abs() < 1e-3 || (b[5] - b[2] - 0.2).abs() < 1e-3,
        "{b:?}"
    );
    // a storey of its own, 3 m above the first one
    let st = edit(s, "add_storey", None, json!({"name":"Dachgeschoss 2","elevation":9.5}));
    let storey2 = new_guid(&st);
    let w = new_guid(&edit(
        s,
        "add_wall",
        None,
        json!({"start":[100,110],"end":[104,110],"thickness":0.2,"height":2.5,"storey":storey2}),
    ));
    let b = bbox(s, &w);
    assert!(
        (b[2] - 9.5).abs() < 1e-3 && (b[5] - 12.0).abs() < 1e-3,
        "the wall stands on the new storey: {b:?}"
    );
    let tree = ok(json!({"op":"tree","session":s}));
    assert!(
        tree.to_string().contains("Dachgeschoss 2"),
        "the storey is in the spatial tree"
    );

    // save, read back: the old GlobalIds are all still there, the new ones came
    let out = ok(json!({"op":"save","session":s,"file":"authored.ifc"}));
    assert!(out["saved"].is_string(), "{out}");
    let now = guids(s, "IfcRoot");
    assert!(n0.is_subset(&now) && now.len() > n0.len());
    close(s);
    let t = open("authored.ifc");
    let after = guids(t, "IfcRoot");
    assert_eq!(after, now, "the file holds the same GlobalIds as the session");
    for g in [&slab, &c, &r, &beam, &w] {
        assert!(after.contains(g), "{g} is in the file");
    }
    close(t);
    assert!(step_entity_count(&dir.join("authored.ifc")) > step_entity_count(&dir.join("fzk.ifc")));
}

#[test]
fn a_door_and_a_window_cut_the_wall_and_fill_the_hole() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let wall = new_guid(&edit(
        s,
        "add_wall",
        None,
        json!({"start":[100,100],"end":[106,100],"thickness":0.3,"height":3.0}),
    ));
    let (doors, wins, holes) = (
        total(s, "IfcDoor"),
        total(s, "IfcWindow"),
        total(s, "IfcOpeningElement"),
    );
    let d = edit(
        s,
        "add_door",
        Some(&wall),
        json!({"at":1.5,"width":1.0,"height":2.1,"depth":0.6}),
    );
    assert_eq!(d["class"], "IfcDoor", "{d}");
    assert!(
        d["changed"].as_array().unwrap().iter().any(|x| x == wall.as_str()),
        "the wall changed too: {d}"
    );
    let w = edit(
        s,
        "add_window",
        Some(&wall),
        json!({"at":4.0,"width":1.2,"height":1.2,"depth":0.6}),
    );
    assert_eq!(w["class"], "IfcWindow", "{w}");
    let o = edit(
        s,
        "add_opening",
        Some(&wall),
        json!({"at":5.4,"width":0.4,"height":0.6,"sill":1.0,"depth":0.6}),
    );
    assert_eq!(o["class"], "IfcOpeningElement", "{o}");
    assert_eq!(
        (
            total(s, "IfcDoor"),
            total(s, "IfcWindow"),
            total(s, "IfcOpeningElement")
        ),
        (doors + 1, wins + 1, holes + 3)
    );
    // the door stands 1.0 m wide at x = 101.0 .. 102.0 (start + 1.5 -/+ 0.5), on the floor
    let b = bbox(s, &new_guid(&d));
    assert!(
        (b[0] - 101.0).abs() < 1e-3 && (b[3] - 102.0).abs() < 1e-3 && (b[5] - b[2] - 2.1).abs() < 1e-3,
        "{b:?}"
    );
    // a window sill is 0.9 m by default
    let b = bbox(s, &new_guid(&w));
    assert!((b[5] - b[2] - 1.2).abs() < 1e-3, "{b:?}");
    // a door in something that is no wall
    let slab = new_guid(&edit(
        s,
        "add_slab",
        None,
        json!({"points":[[0,0],[1,0],[1,1]],"thickness":0.1}),
    ));
    fail(
        json!({"op":"edit","session":s,"target":slab,"action":"add_door","params":{"at":0.5,"width":0.5,"height":1}}),
        400,
        "bad_args",
    );
    close(s);
}

#[test]
fn clone_copies_with_the_openings_and_moves_each_copy() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    // a wall that has a window in the model
    let wall = new_guid(&edit(
        s,
        "add_wall",
        None,
        json!({"start":[100,100],"end":[104,100],"thickness":0.2,"height":3.0}),
    ));
    edit(
        s,
        "add_window",
        Some(&wall),
        json!({"at":2.0,"width":1.0,"height":1.0,"depth":0.5}),
    );
    let (walls, wins, holes) = (
        total(s, "IfcWall"),
        total(s, "IfcWindow"),
        total(s, "IfcOpeningElement"),
    );
    let c = edit(s, "clone", Some(&wall), json!({"dx":0.0,"dy":4.0,"count":2}));
    assert_eq!(c["new_guids"].as_array().unwrap().len(), 2, "{c}");
    assert_eq!(c["created"].as_array().unwrap().len(), 2, "{c}");
    assert_eq!(
        (
            total(s, "IfcWall"),
            total(s, "IfcWindow"),
            total(s, "IfcOpeningElement")
        ),
        (walls + 2, wins + 2, holes + 2)
    );
    let b0 = bbox(s, &wall);
    for (i, g) in c["new_guids"].as_array().unwrap().iter().enumerate() {
        let b = bbox(s, g.as_str().unwrap());
        let k = 4.0 * (i as f64 + 1.0);
        assert!(
            close_to(&b, &[b0[0], b0[1] + k, b0[2], b0[3], b0[4] + k, b0[5]], 1e-3),
            "{b:?} vs {b0:?}"
        );
        assert_ne!(g.as_str().unwrap(), wall, "a copy has a GlobalId of its own");
    }
    // one undo takes both copies and the copied openings away
    ok(json!({"op":"undo","session":s}));
    assert_eq!(
        (
            total(s, "IfcWall"),
            total(s, "IfcWindow"),
            total(s, "IfcOpeningElement")
        ),
        (walls, wins, holes)
    );
    close(s);
}

/// The names of the property sets an element states, from `get`.
fn set_names(s: u64, guid: &str) -> Vec<String> {
    ok(json!({"op":"get","session":s,"guid":guid}))["property_sets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["name"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn ifc_clone_drops_skt() {
    let (_g, dir) = setup();
    let s = open("fzk.ifc");
    let wall = new_guid(&edit(
        s,
        "add_wall",
        None,
        json!({"start":[100,100],"end":[104,100],"thickness":0.2,"height":3.0}),
    ));
    let win = new_guid(&edit(
        s,
        "add_window",
        Some(&wall),
        json!({"at":2.0,"width":1.0,"height":1.0,"depth":0.5}),
    ));
    // the owner's identity (SKT_Element) on the wall and on the window, and an ordinary set that must be copied
    for g in [&wall, &win] {
        edit(s, "set_prop", Some(g), json!({"pset":"SKT_Element","name":"guid","value":"owner-1"}));
        edit(s, "set_prop", Some(g), json!({"pset":"Custom_Note","name":"Remark","value":"keep me"}));
    }
    let windows_before = guids(s, "IfcWindow");
    ok(json!({"op":"save","session":s,"file":"skt_before.ifc"}));
    let c = edit(s, "clone", Some(&wall), json!({"dx":0.0,"dy":4.0,"count":2}));
    let copies: Vec<String> = c["new_guids"].as_array().unwrap().iter().map(|g| g.as_str().unwrap().to_string()).collect();
    assert_eq!(copies.len(), 2, "{c}");
    for g in &copies {
        let names = set_names(s, g);
        assert!(!names.iter().any(|n| n == "SKT_Element"), "the copy keeps no SKT_Element: {names:?}");
        assert!(names.iter().any(|n| n == "Custom_Note"), "the other sets are copied: {names:?}");
    }
    // the copied windows lose it too
    let new_windows: Vec<String> = guids(s, "IfcWindow").difference(&windows_before).cloned().collect();
    assert_eq!(new_windows.len(), 2);
    for g in &new_windows {
        let names = set_names(s, g);
        assert!(!names.iter().any(|n| n == "SKT_Element"), "{names:?}");
        assert!(names.iter().any(|n| n == "Custom_Note"), "{names:?}");
    }
    // the originals keep it, value included
    for g in [&wall, &win] {
        let d = ok(json!({"op":"get","session":s,"guid":g}));
        let skt = d["property_sets"].as_array().unwrap().iter().find(|p| p["name"] == "SKT_Element").expect("the original keeps its set");
        assert!(skt.to_string().contains("owner-1"), "{skt}");
    }
    // the model is still valid, and one undo takes the whole clone away, down to the entity count
    ok(json!({"op":"validate","session":s}));
    ok(json!({"op":"undo","session":s}));
    ok(json!({"op":"save","session":s,"file":"skt_undone.ifc"}));
    assert_eq!(
        step_entity_count(&dir.join("skt_undone.ifc")),
        step_entity_count(&dir.join("skt_before.ifc")),
        "no entity is left behind"
    );
    close(s);
}

#[test]
fn the_elements_of_a_copied_storey_are_not_those_of_the_house() {
    let (_g, dir) = setup();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-house-b.ifc"), dir.join("house.ifc")).unwrap();
    let s = open("house.ifc");
    let named = |g: &String| set_names(s, g).iter().any(|n| n == "SKT_Element");
    let before = guids(s, "IfcElement");
    let of_house: Vec<String> = before.iter().filter(|g| named(g)).cloned().collect();
    let storeys = ok(json!({"op":"summary","session":s}))["storeys"].as_array().unwrap().clone();
    let full = storeys.iter().max_by_key(|x| x["elements"].as_u64()).unwrap()["guid"].as_str().unwrap().to_string();
    edit(s, "duplicate_storey", Some(&full), json!({}));
    let copies: Vec<String> = guids(s, "IfcElement").difference(&before).cloned().collect();
    assert!(copies.len() > 20, "{}", copies.len());
    assert_eq!(copies.iter().filter(|g| named(g)).count(), 0, "a copy says that it is an element of the house");
    assert!(of_house.len() > 100 && of_house.iter().all(named), "the elements of the house keep their set");
    close(s);
}

#[test]
fn authoring_is_one_undo_step_and_undo_restores_the_file_exactly() {
    let (_g, dir) = setup();
    let s = open("fzk.ifc");
    ok(json!({"op":"save","session":s,"file":"before.ifc"}));
    let steps = ok(json!({"op":"history","session":s}))["entries"]
        .as_array()
        .unwrap()
        .len();
    let wall = new_guid(&edit(
        s,
        "add_wall",
        None,
        json!({"start":[100,100],"end":[104,100],"thickness":0.2,"height":3.0}),
    ));
    edit(
        s,
        "add_door",
        Some(&wall),
        json!({"at":2.0,"width":0.9,"height":2.0,"depth":0.5}),
    );
    edit(s, "clone", Some(&wall), json!({"dy":3.0}));
    assert_eq!(
        ok(json!({"op":"history","session":s}))["entries"]
            .as_array()
            .unwrap()
            .len(),
        steps + 3
    );
    for _ in 0..3 {
        ok(json!({"op":"undo","session":s}));
    }
    ok(json!({"op":"save","session":s,"file":"undone.ifc"}));
    assert_eq!(
        step_entity_count(&dir.join("undone.ifc")),
        step_entity_count(&dir.join("before.ifc")),
        "no entity is left behind"
    );
    let st = ok(json!({"op":"status","session":s}));
    assert_eq!(
        (st["rev"].as_u64(), st["can_redo"].as_bool()),
        (Some(steps as u64), Some(true)),
        "{st}"
    );
    for _ in 0..3 {
        ok(json!({"op":"redo","session":s}));
    }
    assert!(
        guids(s, "IfcWall").contains(&wall),
        "redo brings the wall back with its GlobalId"
    );
    close(s);
}

#[test]
fn authoring_refuses_bad_input_and_changes_nothing() {
    let (_g, _d) = setup();
    let s = open("fzk.ifc");
    let rev = |s| ok(json!({"op":"status","session":s}))["rev"].as_u64().unwrap();
    let r0 = rev(s);
    let wall = first(s, "IfcWall");
    for (action, params) in [
        ("add_wall", json!({})),
        (
            "add_wall",
            json!({"start":[0,0],"end":[0,0],"thickness":0.2,"height":3}),
        ),
        ("add_wall", json!({"start":[0,0],"end":[1,0],"thickness":0,"height":3})),
        (
            "add_wall",
            json!({"start":[0,0],"end":[1,0],"thickness":0.2,"height":-1}),
        ),
        ("add_wall", json!({"start":[0],"end":[1,0],"thickness":0.2,"height":3})),
        (
            "add_wall",
            json!({"start":[0,0],"end":[1,0],"thickness":0.2,"height":3,"storey":"0000000000000000000000"}),
        ),
        ("add_slab", json!({"points":[[0,0],[1,0]],"thickness":0.2})),
        ("add_slab", json!({"points":[[0,0],[1,0],[2,0]],"thickness":0.2})),
        ("add_column", json!({"at":[0,0],"width":0.3,"height":3})),
        (
            "add_beam",
            json!({"start":[0,0,1],"end":[0,0,1],"width":0.2,"depth":0.2}),
        ),
        ("add_storey", json!({"name":"x"})),
    ] {
        let (st, v) = ask(json!({"op":"edit","session":s,"action":action,"params":params}));
        assert!(st == 400 || st == 404, "{action} -> {v}");
    }
    // the storey of a wall is no container for a wall: a wall is no spatial element
    fail(
        json!({"op":"edit","session":s,"action":"add_wall","params":{"start":[0,0],"end":[1,0],"thickness":0.2,"height":3,"storey":wall}}),
        400,
        "bad_args",
    );
    fail(
        json!({"op":"edit","session":s,"action":"clone","target":"0000000000000000000000","params":{}}),
        404,
        "not_found",
    );
    assert_eq!(rev(s), r0, "a refused edit is no step");
    close(s);
}

#[test]
fn another_release_takes_new_elements_too() {
    let (_g, _d) = setup();
    let s = open("arch.ifc");
    let info = ok(json!({"op":"info","session":s}));
    let n = total(s, "IfcWall");
    let d = edit(
        s,
        "add_wall",
        None,
        json!({"start":[0.0, 0.0],"end":[3.0, 0.0],"thickness":0.2,"height":2.7}),
    );
    assert_eq!(total(s, "IfcWall"), n + 1, "{info}");
    assert_eq!(d["validate"]["new_errors"], 0, "{d}");
    close(s);
}

#[test]
fn an_ifc2x3_model_gets_its_owner_history_on_new_elements() {
    let (_g, _d) = setup();
    let s = open("duplex.ifc");
    let schema = ok(json!({"op":"info","session":s}))["schema"].clone();
    let n = total(s, "IfcWall");
    // the validator takes ~10 s on this model: the other tests check it, this one checks the 2X3 records
    let d = ok(json!({"op":"edit","session":s,"action":"add_wall","validate":false,
        "params":{"start":[0.0, 0.0],"end":[3.0, 0.0],"thickness":0.2,"height":2.7}}));
    assert_eq!(total(s, "IfcWall"), n + 1, "{schema} {d}");
    let g = new_guid(&d);
    assert!(!ok(json!({"op":"get","session":s,"guid":g})).is_null());
    close(s);
}
