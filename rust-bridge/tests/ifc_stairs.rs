// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// C15.3-15.5: stairs measured against the norms of a country, fitted, and cut through the slab above.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-stairs-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
        d
    });
    ok(json!({"op":"close_all"}));
    guard
}

fn ask(req: &Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), true);
    (s, serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")))
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(&req);
    assert_eq!(s, 200, "{req} -> {v}");
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

fn refused(req: Value, code: &str, reason: &str) -> Value {
    let (_, v) = ask(&req);
    assert_eq!(v["error"]["code"], code, "{req} -> {v}");
    assert_eq!(v["error"]["reason"], reason, "{req} -> {v}");
    v["error"].clone()
}

/// An edit with the validator on: it must add no validation error.
fn edit(s: u64, action: &str, target: Option<&str>, params: Value) -> Value {
    let mut r = json!({"op":"edit","session":s,"action":action,"params":params});
    if let Some(t) = target {
        r["target"] = json!(t);
    }
    let d = ok(r);
    assert_eq!(d["validate"]["new_errors"], 0, "{action}: new validation errors: {d}");
    d
}


fn two_storeys() -> u64 {
    ok(json!({"op":"new_ifc","name":"Stairs","storeys":[{"name":"Level 1","elevation":0.0},{"name":"Level 2","elevation":3.0}]}))["session"].as_u64().unwrap()
}

fn storey(s: u64, name: &str) -> String {
    let st = ok(json!({"op":"storeys","session":s}));
    st["storeys"].as_array().unwrap().iter().find(|x| x["name"] == name).unwrap()["guid"].as_str().unwrap().to_string()
}

fn stair(s: u64, extra: Value) -> Value {
    let mut p = json!({"preset":"stair","start":[0,0],"end":[5,0],"storey":storey(s, "Level 1"),"width":1.0});
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    edit(s, "add_preset", None, p)
}

fn count_stair_openings(s: u64) -> usize {
    let f = ok(json!({"op":"find","session":s,"selector":"IfcOpeningElement"}));
    f["items"].as_array().unwrap().iter().filter(|i| {
        let g = i["guid"].as_str().unwrap();
        let d = ok(json!({"op":"get","session":s,"guid":g}));
        d.to_string().contains("\"stair\"")
    }).count()
}

#[test]
fn a_straight_stair_has_equal_risers_by_the_norms_of_a_country() {
    let _g = setup();
    let s = two_storeys();
    // Thailand: risers up to 0.20, going from 0.22, 2r + g = 0.63 aimed at: 15 risers of 0.20, 14 treads of 0.23
    let d = stair(s, json!({"norms":"th"}));
    let me = &d["measure"];
    assert_eq!(me["risers"], 15, "{me}");
    assert_eq!(me["treads"], 14);
    assert_eq!(me["riser_spread"], 0.0);
    assert!((me["riser_heights"][0].as_f64().unwrap() - 0.2).abs() < 1e-9);
    assert!((me["going"].as_f64().unwrap() - 0.23).abs() < 1e-9, "{me}");
    assert!((me["plan"]["length"].as_f64().unwrap() - 3.22).abs() < 1e-9, "{me}");
    assert_eq!(me["not_met"].as_array().unwrap().len(), 0, "{me}");
    // Russia: risers up to 0.22, going from 0.25, a slope of 1:1.25 at most and 2r + g within 0.60..0.64: 14 and 15
    // risers leave no such going, 16 risers of 0.1875 take 0.255
    let s = two_storeys();
    let d = stair(s, json!({"norms":"ru"}));
    assert_eq!(d["measure"]["risers"], 16, "{}", d["measure"]);
    assert!((d["measure"]["going"].as_f64().unwrap() - 0.255).abs() < 1e-9, "{}", d["measure"]);
    // without norms nothing is made up
    let s = two_storeys();
    let d = stair(s, json!({}));
    assert_eq!(d["measure"]["targets_not_set"], true, "{}", d["measure"]);
}

#[test]
fn quarter_and_half_turn_stairs() {
    let _g = setup();
    let s = two_storeys();
    let d = stair(s, json!({"norms":"th","layout":"l"}));
    let me = &d["measure"];
    assert_eq!(me["layout"], "l");
    assert_eq!(me["treads"], 13, "two flights and a landing: {me}");
    assert!((me["plan"]["length"].as_f64().unwrap() - 2.38).abs() < 1e-9, "{me}");
    assert!((me["plan"]["breadth"].as_f64().unwrap() - 2.61).abs() < 1e-9, "{me}");
    let s = two_storeys();
    let d = stair(s, json!({"norms":"th","layout":"u"}));
    let me = &d["measure"];
    assert_eq!(me["layout"], "u");
    assert!((me["plan"]["breadth"].as_f64().unwrap() - 2.1).abs() < 1e-9, "{me}");
}

#[test]
fn a_stair_that_does_not_fit_is_refused_with_ways_out() {
    let _g = setup();
    let s = two_storeys();
    let d = stair(s, json!({"norms":"th"}));
    let g = d["guid"].as_str().unwrap().to_string();
    let v = refused(json!({"op":"edit","session":s,"action":"stair_fit","target":g,"params":{"max_length":2.5,"max_width":3.0}}), "bad_args", "stair_does_not_fit");
    let alt = v["details"]["alternatives"].as_array().unwrap();
    assert!(alt.len() >= 2, "{v}");
    assert!(alt.iter().any(|a| a["layout"] == "l" || a["layout"] == "u"), "{v}");
    // the one offered works
    let first = alt[0]["params"].clone();
    let mut p = first.clone();
    p["max_length"] = json!(2.5);
    p["max_width"] = json!(3.0);
    let fit = edit(s, "stair_fit", Some(&g), p);
    assert!(fit["measure"]["plan"]["length"].as_f64().unwrap() <= 2.5 + 1e-9, "{fit}");
}

#[test]
fn the_slab_above_is_cut_over_the_stair_and_the_cut_follows_it() {
    let _g = setup();
    let s = two_storeys();
    edit(s, "add_slab", None, json!({"points":[[-2,-2],[8,-2],[8,4],[-2,4]],"thickness":0.2,"storey":storey(s, "Level 2")}));
    let d = stair(s, json!({"norms":"th"}));
    assert_eq!(d["slab_openings"], 1, "{d}");
    assert_eq!(count_stair_openings(s), 1);
    let g = d["guid"].as_str().unwrap().to_string();
    assert_eq!(d["measure"]["arrival"]["slab_opening"], true, "{}", d["measure"]);
    assert_eq!(d["measure"]["not_met"].as_array().unwrap().len(), 0, "the opening gives the headroom: {}", d["measure"]);
    let mv = edit(s, "move", Some(&g), json!({"dx":1.0}));
    assert_eq!(count_stair_openings(s), 1, "{mv}");
    // deleting the stair: its cut goes
    edit(s, "delete", Some(&g), json!({}));
    assert_eq!(count_stair_openings(s), 0);
    // a beam low over the stair: the headroom misses the norm, model_check says it
    let s = two_storeys();
    let d = stair(s, json!({"norms":"th"}));
    edit(s, "add_slab", None, json!({"points":[[2,-1],[3,-1],[3,1],[2,1]],"thickness":0.3,"z":2.4,"storey":storey(s, "Level 1")}));
    let g = d["guid"].as_str().unwrap().to_string();
    let me = ok(json!({"op":"stair_measure","session":s,"target":g}));
    assert!(me["not_met"].as_array().unwrap().iter().any(|x| x["target"] == "min_headroom"), "{me}");
    let c = ok(json!({"op":"model_check","session":s,"codes":["stair_headroom"]}));
    assert_eq!(c["counts"]["stair_headroom"], 1, "{c}");
}

/// The same model without the numbers that SikkatuCAD keeps in a stair: as another program would have made it.
fn without_its_numbers(s: u64, name: &str) -> u64 {
    let file = DIR.get().unwrap().join(name);
    ok(json!({"op":"save","session":s,"path":file.to_str().unwrap()}));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("'SKT_Stair'"));
    std::fs::write(&file, text.replace("'SKT_Stair'", "'Other_Stair'")).unwrap();
    ok(json!({"op":"open","path":file.to_str().unwrap()}))["session"].as_u64().unwrap()
}

/// A stair without numbers is read off its body, and that gives the numbers it was made with: every layout, both turns,
/// at any angle.
#[test]
fn the_body_of_a_stair_gives_the_numbers_it_was_made_with() {
    let _g = setup();
    for (k, how) in [
        json!({"layout":"straight"}),
        json!({"layout":"l","turn":"left"}),
        json!({"layout":"l","turn":"right","end":[3,4]}),
        json!({"layout":"u","turn":"left","end":[-2,1]}),
        json!({"layout":"u","turn":"right","width":1.2}),
    ]
    .iter()
    .enumerate()
    {
        let s = two_storeys();
        let mut p = how.clone();
        p["norms"] = json!("ru");
        let made = stair(s, p);
        let g = made["guid"].as_str().unwrap();
        let want = &made["measure"];
        assert_eq!(want["from"], "numbers");
        let t = without_its_numbers(s, &format!("body-{k}.ifc"));
        let got = ok(json!({"op":"stair_measure","session":t,"target":g,"norms":"ru"}));
        assert_eq!(got["from"], "body", "{got}");
        for key in ["layout", "risers", "treads", "not_met"] {
            assert_eq!(got[key], want[key], "{how} {key}: {got}\n{want}");
        }
        let near = |a: &Value, b: &Value, what: &str| {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() < 1e-3, "{how} {what}: {a} {b}");
        };
        for key in ["going", "width", "riser_spread", "height"] {
            near(&got[key], &want[key], key);
        }
        near(&got["riser_heights"][0], &want["riser_heights"][0], "the first riser");
        near(&got["plan"]["length"], &want["plan"]["length"], "length");
        near(&got["plan"]["breadth"], &want["plan"]["breadth"], "breadth");
        assert_eq!(got["landings"].as_array().unwrap().len(), want["landings"].as_array().unwrap().len());
        assert_eq!(got["arrival"], want["arrival"], "{how}");
        ok(json!({"op":"close_all"}));
    }
}

/// The stair of a release of Sikkatu (house-b): 18 risers of 172.2 mm and a going of 260 mm, as its `Pset_StairCommon` says.
/// A partition and a column stand where one comes off it.
#[test]
fn a_stair_of_sikkatu_is_measured() {
    let _g = setup();
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-house-b.ifc");
    let s = ok(json!({"op":"open","path":file.to_str().unwrap()}))["session"].as_u64().unwrap();
    let me = ok(json!({"op":"stair_measure","session":s,"target":"27De8xHEEFaRMNx3oNLPyJ","norms":"ru"}));
    assert_eq!((&me["from"], &me["layout"], &me["risers"], &me["treads"]), (&json!("body"), &json!("u"), &json!(18), &json!(16)), "{me}");
    let near = |v: &Value, want: f64| assert!((v.as_f64().unwrap() - want).abs() < 1e-3, "{v} {want}: {me}");
    me["riser_heights"].as_array().unwrap().iter().for_each(|h| near(h, 3.1 / 18.0));
    near(&me["going"], 0.26);
    near(&me["width"], 1.0);
    near(&me["height"], 3.1);
    assert_eq!(me["not_met"], json!([]), "{me}");
    assert_eq!(me["arrival"]["blocked_by"].as_array().unwrap().len(), 2, "{me}");
    // without norms nothing is judged
    let me = ok(json!({"op":"stair_measure","session":s,"target":"27De8xHEEFaRMNx3oNLPyJ"}));
    assert_eq!(me["targets_not_set"], true, "{me}");
}

/// A body that is not a stair, and none at all: said, not made up.
#[test]
fn a_stair_without_steps_is_not_measured() {
    let _g = setup();
    let s = two_storeys();
    let d = edit(s, "add_element", None, json!({"class":"IfcStair","shape":{"boxes":[{"box":[3.0,1.0,0.2],"at":[0,0,0]}]},"at":[0,0],"storey":storey(s, "Level 1")}));
    let me = ok(json!({"op":"stair_measure","session":s,"target":d["guid"]}));
    assert_eq!(me["measured"], false, "{me}");
}
