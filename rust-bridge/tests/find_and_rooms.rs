// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Elements found by the words of a person, and the rooms of a model as one who walks through it meets them.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use cadbridge::api_global::call;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    let one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    ok(json!({"op": "close_all"}));
    one
}

fn ask(req: &Value) -> Value {
    let (_, b) = call(&req.to_string(), true);
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}"))
}

fn ok(req: Value) -> Value {
    let v = ask(&req);
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

fn open(name: &str) -> u64 {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    ok(json!({"op": "open", "path": path}))["session"].as_u64().unwrap()
}

fn find(s: u64, mut req: Value) -> Value {
    req["op"] = json!("find");
    req["session"] = json!(s);
    ok(req)
}

fn list(v: &Value) -> &Vec<Value> {
    v["items"].as_array().unwrap()
}

#[test]
fn an_element_is_found_by_what_a_person_types() {
    let _one = alone();
    let s = open("sikkatu-house-b.ifc");
    let all = find(s, json!({"text": ""}));
    assert_eq!(all["total"], all["returned"], "{}", all["total"]);
    assert!(all["total"].as_u64().unwrap() > 50);
    let columns = find(s, json!({"kinds": ["column"]}));
    assert!(!list(&columns).is_empty() && list(&columns).iter().all(|i| i["kind"] == "column" && i["class"] == "IfcColumn"));
    // the word for a kind in the language of the one who asks, and it matters neither how it is written nor in which order
    let words = json!({"колонна": ["column"], "лёд": ["beam"]});
    assert_eq!(find(s, json!({"text": "КОЛОННА", "as_kinds": words}))["total"], columns["total"]);
    assert_eq!(find(s, json!({"text": "лед", "as_kinds": words}))["total"], find(s, json!({"kinds": ["beam"]}))["total"]);
    // by a part of the name, small or large
    let first = &list(&columns)[0];
    let (name, guid) = (first["name"].as_str().unwrap(), first["guid"].as_str().unwrap());
    for text in [name.to_uppercase(), name.to_lowercase(), format!("  {name}  Column "), guid.to_string(), guid[..8].to_string()] {
        let got = find(s, json!({"text": text, "as_kinds": {"column": ["column"]}}));
        assert!(list(&got).iter().any(|i| i["guid"] == guid), "{text}: {got}");
    }
    assert_eq!(find(s, json!({"text": guid}))["total"], 1);
    assert_eq!(find(s, json!({"text": guid.to_lowercase()}))["total"], if guid == guid.to_lowercase() { 1 } else { 0 }, "a GlobalId tells large letters from small ones");
    assert_eq!(find(s, json!({"text": "no such thing"})), json!({"total": 0, "rows": 0, "returned": 0, "items": []}));
}

#[test]
fn what_is_found_goes_storey_by_storey_and_kind_by_kind() {
    let _one = alone();
    let s = open("sikkatu-house-b.ifc");
    let storeys: Vec<Value> = ok(json!({"op": "storeys", "session": s}))["storeys"].as_array().unwrap().clone();
    let mut sum = find(s, json!({"storey": "-"}))["total"].as_u64().unwrap();
    for f in &storeys {
        let by_name = find(s, json!({"storey": f["name"]}));
        assert_eq!(by_name, find(s, json!({"storey": f["guid"]})));
        assert!(list(&by_name).iter().all(|i| i["storey"] == f["name"]));
        sum += by_name["total"].as_u64().unwrap();
    }
    let all = find(s, json!({"text": ""}));
    assert_eq!(all["total"], sum);
    // a storey is one run of the list, and a kind one run within it; numbers go as numbers
    let mut runs: Vec<(Value, Value)> = list(&all).iter().map(|i| (i["storey"].clone(), i["kind"].clone())).collect();
    runs.dedup();
    let seen: std::collections::HashSet<String> = runs.iter().map(|r| format!("{r:?}")).collect();
    assert_eq!(seen.len(), runs.len(), "{runs:?}");
    let few = find(s, json!({"text": "", "limit": 7}));
    assert_eq!((&few["total"], &few["returned"]), (&all["total"], &json!(7)));
    assert_eq!(list(&few)[..], list(&all)[..7]);
    for bad in [json!({"kinds": ["columns"]}), json!({"text": "", "storey": "Attic 7"})] {
        let mut req = bad.clone();
        req["op"] = json!("find");
        req["session"] = json!(s);
        let v = ask(&req);
        assert_eq!(v["ok"], false, "{bad}: {v}");
    }
}

/// Bars that have one name in one element are one row, with how many they are and what they are in.
#[test]
fn bars_of_one_name_are_one_row() {
    let _one = alone();
    let s = open("rebar.ifc");
    let v = find(s, json!({"kinds": ["rebar"]}));
    let rows = list(&v);
    assert!(rows.len() as u64 <= v["total"].as_u64().unwrap() && !rows.is_empty());
    assert_eq!(v["rows"], rows.len());
    assert_eq!(rows.iter().map(|r| r["count"].as_u64().unwrap()).sum::<u64>(), v["total"].as_u64().unwrap());
}

/// Rooms: what the model calls a space, and where it has none what its walls enclose.
#[test]
fn rooms_are_the_spaces_or_what_walls_enclose() {
    let _one = alone();
    let s = open("sikkatu-house-b.ifc");
    let rooms = ok(json!({"op": "rooms", "session": s}));
    let of = rooms["rooms"].as_array().unwrap();
    assert_eq!(rooms["total"], of.len());
    let spaces = ok(json!({"op": "find", "session": s, "selector": "IfcSpace"}))["total"].as_u64().unwrap();
    assert!(spaces > 0 && of.iter().filter(|r| r["guid"].is_string()).count() as u64 == spaces, "{rooms}");
    for r in of {
        assert!(r["top"].as_f64().unwrap() > r["floor"].as_f64().unwrap() + 1.5, "{r}");
        assert!(r["area"].as_f64().unwrap() > 0.5 && r["outline"].as_array().unwrap().len() >= 3, "{r}");
    }

    // four walls of our own without a space in them: 5 by 4 m between the axes, 0.2 m thick
    let s = ok(json!({"op": "new_ifc", "name": "Box", "storeys": [{"name": "Level 1", "elevation": 0.0}, {"name": "Level 2", "elevation": 3.0}]}))["session"].as_u64().unwrap();
    let ground = ok(json!({"op": "storeys", "session": s}))["storeys"][0]["guid"].clone();
    for (a, b) in [([0, 0], [5, 0]), ([5, 0], [5, 4]), ([5, 4], [0, 4]), ([0, 4], [0, 0])] {
        ok(json!({"op": "edit", "session": s, "action": "add_wall", "params": {"start": a, "end": b, "height": 3.0, "thickness": 0.2, "storey": ground}}));
    }
    let v = ok(json!({"op": "rooms", "session": s, "storey": ground}));
    assert_eq!(v["total"], 1, "{v}");
    let r = &v["rooms"][0];
    assert_eq!((&r["floor"], &r["top"], &r["storey_name"], r.get("name")), (&json!(0.0), &json!(3.0), &json!("Level 1"), None));
    assert!((r["area"].as_f64().unwrap() - 4.8 * 3.8).abs() < 0.01, "{r}");
}
