// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `rebar_schedule` and `number_rebar`: what is bought, cut and bent, and numbers that stay.
mod rebar_frame;

use std::collections::BTreeMap;

use rebar_frame::{frame, Frame};
use serde_json::{json, Value};

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap_or_else(|| panic!("no list: {v}"))
}

fn schedule(f: &Frame) -> Value {
    f.check(json!({"op": "rebar_schedule"}))
}

fn call(v: Value) -> Value {
    let (_, out) = cadbridge::api_global::call(&v.to_string(), true);
    let r: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(r["ok"], true, "{v}: {out}");
    r["data"].clone()
}

/// Only so many models can be open at once: the tests that open them take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn close(id: u64, path: std::path::PathBuf) {
    call(json!({"op": "close", "session": id, "discard": true}));
    let _ = std::fs::remove_file(path);
}

/// The frame as an open session, and its file.
fn open(f: &Frame, name: &str) -> (u64, std::path::PathBuf) {
    let path = std::env::temp_dir().join(format!("rebar_schedule_{}_{name}.ifc", std::process::id()));
    std::fs::write(&path, f.ifc()).unwrap();
    (call(json!({"op": "open", "path": path}))["session"].as_u64().unwrap(), path)
}

#[test]
fn the_steel_is_that_of_the_bill_of_quantities() {
    let f = frame();
    let s = schedule(&f);
    let bill = f.check(json!({"op": "takeoff", "max_reply_bytes": 0}));
    let by = |v: &Value| list(v).iter().map(|r| ((r["diameter"].as_f64().unwrap() * 1000.0).round() as i64, r["mass"].as_f64().unwrap())).collect::<BTreeMap<_, _>>();
    let (a, b) = (by(&s["steel"]), by(&bill["steel"]["rows"]));
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    assert!(a.iter().all(|(d, kg)| (kg - b[d]).abs() < 0.1), "{a:?} and {b:?}");
    // the same sum over the positions, over the elements and over the diameters
    let sum = |v: &Value| list(v).iter().map(|r| r["mass"].as_f64().unwrap() * r.get("names").map_or(1.0, |_| r["count"].as_f64().unwrap())).sum::<f64>();
    for key in ["positions", "elements", "steel"] {
        assert!((sum(&s[key]) - s["mass"].as_f64().unwrap()).abs() < 0.05, "{key}: {} of {}", sum(&s[key]), s["mass"]);
    }
    // three columns alike are one line
    let columns = list(&s["elements"]).iter().find(|e| e["class"] == "IfcColumn").unwrap();
    assert_eq!((&columns["count"], &columns["names"]), (&json!(3), &json!(["K1", "K2", "K3"])));
}

#[test]
fn a_stirrup_is_cut_with_its_corners_round() {
    let s = schedule(&frame());
    let tie = list(&s["positions"]).iter().find(|p| p["form"] == "stirrup" && p["diameter"] == 0.008 && p["sides"][0] == 344.0).unwrap_or_else(|| panic!("{:#}", s["positions"])).clone();
    // four sides of 352 mm on the axis, three corners of 90 degrees round 5 d: each takes 24 (2 - pi / 2) mm away
    assert_eq!(tie["length"], json!(1.377), "{tie}");
    assert_eq!((&tie["count"], &tie["grade"]), (&json!(39), &json!("A500C")));
}

#[test]
fn every_bar_is_cut_out_of_one_that_is_sold() {
    let s = schedule(&frame());
    let mut cut: BTreeMap<String, u64> = BTreeMap::new();
    for k in list(&s["cutting"]) {
        assert!(k["bars"].as_u64() >= k["least"].as_u64(), "{k}");
        assert_eq!(list(&k["plans"]).iter().map(|p| p["times"].as_u64().unwrap()).sum::<u64>(), k["bars"].as_u64().unwrap());
        for p in list(&k["plans"]) {
            let long: u64 = list(&p["pieces"]).iter().map(|x| x["length"].as_u64().unwrap() * x["count"].as_u64().unwrap()).sum();
            assert_eq!(long + p["rest"].as_u64().unwrap(), 11_700, "{p}");
            for x in list(&p["pieces"]) {
                *cut.entry(x["mark"].as_str().unwrap().into()).or_default() += x["count"].as_u64().unwrap() * p["times"].as_u64().unwrap();
            }
        }
    }
    let all: BTreeMap<String, u64> = list(&s["positions"]).iter().map(|p| (p["mark"].as_str().unwrap().into(), p["count"].as_u64().unwrap())).collect();
    assert_eq!(cut, all);
    // five per cent more are bought, whole bars
    for (b, k) in list(&s["buy"]["bars"]).iter().zip(list(&s["cutting"])) {
        assert_eq!(b["count"].as_f64().unwrap(), (k["bars"].as_f64().unwrap() * 1.05 - 1e-9).ceil());
    }
    // out of bars of 6 m the long ones cannot be cut, and it says so
    let s = frame().check(json!({"op": "rebar_schedule", "stock": 6.0, "spare": 0}));
    let long: u64 = list(&s["cutting"]).iter().flat_map(|k| list(&k["too_long"])).map(|p| p["count"].as_u64().unwrap()).sum();
    assert_eq!(long, 34, "the bars of 6.34 m");
    // out of two lengths that are sold less is left than out of each alone
    let bought = |stock: Value| {
        let s = frame().check(json!({"op": "rebar_schedule", "stock": stock, "spare": 0}));
        assert_eq!(s["stock"], stock);
        for b in list(&s["buy"]["bars"]) {
            assert!((b["length"].as_f64().unwrap() - b["stock"].as_f64().unwrap() * b["count"].as_f64().unwrap()).abs() < 1e-6);
        }
        list(&s["buy"]["bars"]).iter().map(|b| b["mass"].as_f64().unwrap()).sum::<f64>()
    };
    let (ten, twelve, both) = (bought(json!(10.0)), bought(json!(12.0)), bought(json!([10.0, 12.0])));
    assert!(both < ten.min(twelve), "{ten} {twelve} {both}");
}

#[test]
fn wire_chairs_and_spacers_are_counted_where_the_bars_lie() {
    let s = schedule(&frame());
    // 15 bars of the slab one way and 32 the other way, below and above; four corners in each stirrup of the columns and the beam;
    // the two bars over the support in the stirrups that they pass
    let over = (0..32).map(|k| -0.1 + 0.2 * k as f64).filter(|x| (2.0..=4.0).contains(x)).count() * 2;
    assert_eq!(s["buy"]["wire"]["knots"], json!(2 * 15 * 32 + 39 * 4 + 32 * 4 + over));
    // 6.4 by 3 m: a chair for each square metre, a spacer for half a metre each way under bars of 10 mm
    assert_eq!(s["buy"]["chairs"], 20);
    assert!(s["buy"]["spacers"].as_u64().unwrap() >= 77);
}

#[test]
fn numbers_stay_and_none_is_given_twice() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let f = frame();
    let (id, path) = open(&f, "numbers");
    let marks = |id: u64| {
        let r = call(json!({"op": "rebar_schedule", "session": id}));
        list(&r["positions"]).iter().map(|p| (p["guids"][0].as_str().unwrap().to_string(), p["mark"].as_str().unwrap().to_string(), p["given"] == true)).collect::<Vec<_>>()
    };
    let before = marks(id);
    assert!(before.iter().all(|p| !p.2));
    let done = call(json!({"op": "edit", "session": id, "action": "number_rebar"}));
    assert_eq!(done["results"][0]["positions"].as_u64().or(done["positions"].as_u64()).map(|n| n as usize), Some(before.len()), "{done}");
    let fixed = marks(id);
    assert_eq!(fixed, before.iter().map(|p| (p.0.clone(), p.1.clone(), true)).collect::<Vec<_>>());
    // twice does nothing more
    call(json!({"op": "edit", "session": id, "action": "number_rebar"}));
    assert_eq!(marks(id), fixed);

    // the position with the highest number goes with all its bars: its number does not come back
    let r = call(json!({"op": "rebar_schedule", "session": id}));
    let last = list(&r["positions"]).iter().max_by_key(|p| p["mark"].as_str().unwrap().parse::<u32>().unwrap()).unwrap();
    let gone = last["mark"].as_str().unwrap().to_string();
    for g in list(&last["guids"]) {
        call(json!({"op": "edit", "session": id, "action": "delete", "target": g}));
    }
    // and a slab with a bar of its own shape comes: the others keep theirs
    let bar = list(&r["positions"]).iter().find(|p| p["mark"] != last["mark"] && p["form"] == "straight").unwrap();
    let slab = call(json!({"op": "find", "session": id, "selector": "IfcSlab"}))["items"][0]["guid"].clone();
    call(json!({"op": "edit", "session": id, "action": "clone", "target": slab, "params": {"offset": [0, 10, 0]}}));
    let now = marks(id);
    for p in fixed.iter().filter(|p| p.1 != gone) {
        assert!(now.iter().any(|q| q.1 == p.1), "{} is there still: {now:?}", p.1);
    }
    assert!(!now.iter().any(|q| q.1 == gone && !q.2), "{gone} is not given again: {now:?}");
    assert!(bar["given"] == true);
    close(id, path);
}

#[test]
fn what_is_another_in_the_new_version_is_told_by_position_and_by_mass() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let old = frame();
    let mut new = frame();
    new.drop_one("lower y", 3);
    new.row("beam lower").into_iter().for_each(|b| b.d = 0.02);
    let (a, pa) = open(&old, "old");
    let (b, pb) = open(&new, "new");
    let r = call(json!({"op": "rebar_schedule", "session": b, "with": {"session": a}}));
    let c = &r["changes"];
    let of = |what: &str| list(&c["positions"]).iter().filter(|p| p["change"] == what).count();
    // one bar less of the slab; the beam: 16 mm goes out of the position that its upper bars have too, 20 mm is new
    assert_eq!((of("count"), of("added"), of("removed")), (2, 1, 0), "{c:#}");
    let steel: BTreeMap<i64, f64> = list(&c["steel"]).iter().map(|k| ((k["diameter"].as_f64().unwrap() * 1000.0).round() as i64, k["now"].as_f64().unwrap() - k["was"].as_f64().unwrap())).collect();
    assert_eq!(steel.keys().copied().collect::<Vec<_>>(), [10, 16, 20]);
    assert!((steel[&10] + 2.94 * 0.617).abs() < 0.01 && (steel[&20] - 2.0 * 6.34 * 2.466).abs() < 0.05, "{steel:?}");
    // nothing between a version and itself
    let r = call(json!({"op": "rebar_schedule", "session": a, "with": {"session": a}}));
    assert_eq!(r["changes"], json!({"positions": [], "steel": []}));
    close(a, pa);
    close(b, pb);
}

#[test]
fn the_sheet_is_a_drawing_and_is_the_same_every_time() {
    let one = |lang: &str| frame().check(json!({"op": "rebar_schedule", "format": "dxf", "lang": lang}));
    let (a, b) = (one("ru"), one("ru"));
    assert_eq!(a["text"], b["text"], "the same bytes");
    assert_eq!(a["sheets"]["tables"], json!(["details", "steel", "spec", "cutting"]));
    let path = std::env::temp_dir().join(format!("rebar_sheet_{}.dxf", std::process::id()));
    std::fs::write(&path, a["text"].as_str().unwrap()).unwrap();
    let count = call(json!({"op": "info", "path": path}));
    let _ = std::fs::remove_file(path);
    assert!(count.to_string().contains("LINE"), "it opens as a drawing: {count}");
    let texts = a["text"].as_str().unwrap();
    for t in ["Ведомость деталей", "Ведомость расхода стали, кг", "Спецификация", "Раскрой стержней", "ГОСТ 34028-2016", "Ø16 A500C, L=6340", "K1, K2, K3 (3)"] {
        assert!(texts.contains(t), "{t}");
    }
    for (lang, t) in [("en", "Bent bars"), ("zh", "钢筋大样表"), ("es", "Varillas dobladas"), ("th", "ตารางเหล็กดัด")] {
        assert!(one(lang)["text"].as_str().unwrap().contains(t));
    }
}

#[test]
fn a_bending_machine_gets_a_line_for_each_position() {
    let r = frame().check(json!({"op": "rebar_schedule", "format": "bvbs", "title": "Дом 1"}));
    let text = r["text"].as_str().unwrap();
    let lines: Vec<&str> = text.split("\r\n").filter(|l| !l.is_empty()).collect();
    assert_eq!((lines.len(), &r["left_out"]), (list(&schedule(&frame())["positions"]).len(), &json!([])));
    for l in &lines {
        // the sum of all signs up to the C and the number behind it is a multiple of 32
        let at = l.rfind("@C").unwrap() + 2;
        let sum: u32 = l[..at].bytes().map(u32::from).sum();
        let ip: u32 = l[at..].trim_end_matches('@').parse().unwrap();
        assert_eq!((ip + sum) % 32, 0, "{l}");
        assert!((65..=96).contains(&ip) && l.is_ascii() && l.starts_with("BF2D@Hj____1@r1@i@p"), "{l}");
    }
    let tie = lines.iter().find(|l| l.contains("@w90@")).unwrap();
    // the outer sides, the mandrel of 5 d, and the end that is free
    assert!(tie.contains("@d8@gA500C@s40@v@G") && tie.contains("@w0@C"), "{tie}");
}

/// The ends of a stirrup go past each other side by side, a diameter out of its plane: a machine bends it flat all the same. A bar that
/// does go out of its plane is left out.
#[test]
fn a_small_stirrup_with_its_ends_side_by_side_goes_to_the_machine() {
    let mut f = frame();
    let d = 0.009;
    // 100 by 100 mm, the closing side ends beside the first one
    let ring = |x: f64, out: f64| vec![[x + out, -0.02, 2.53], [x, -0.05, 2.53], [x, 0.05, 2.53], [x + out / 3.0, 0.05, 2.63], [x + 2.0 * out / 3.0, -0.05, 2.63], [x + out, -0.05, 2.53], [x + out, -0.05, 2.56]];
    f.add(Some("Beam"), d, ring(1.0, d));
    let lines = |f: &Frame| { let r = f.check(json!({"op": "rebar_schedule", "format": "bvbs"})); (r["text"].as_str().unwrap().lines().count(), r["left_out"].as_array().unwrap().len()) };
    let (all, out) = lines(&f);
    assert_eq!(out, 0);
    f.bars.pop();
    f.add(Some("Beam"), d, ring(1.0, 0.09));
    assert_eq!(lines(&f), (all - 1, 1));
}
