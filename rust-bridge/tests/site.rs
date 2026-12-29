// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The bars of an element step by step and what is looked at before the concrete comes (ZhB-9). What the steps take is held
// against the bars that the tests themselves put into the model, and against the schedule, which counts another way.
#[path = "rebar_frame/mod.rs"]
mod rebar_frame;

use std::path::PathBuf;

use cadbridge::api_global::call;
use rebar_frame::{frame, turn, Bar, Frame, P};
use serde_json::{json, Value};

fn ask(req: &Value) -> Value {
    let (_, b) = call(&req.to_string(), true);
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}"))
}

/// A model that is open for a test, and its files.
struct House(u64, PathBuf);

impl Drop for House {
    fn drop(&mut self) {
        ask(&json!({"op": "close", "session": self.0}));
        for e in ["ifc", "bcf", "results.json", "pdf"] {
            let _ = std::fs::remove_file(self.1.with_extension(e));
        }
    }
}

impl House {
    fn open(name: &str, text: &str) -> House {
        let path = std::env::temp_dir().join(format!("sikkatu-site-{name}-{}.ifc", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let v = ask(&json!({"op": "open", "path": path}));
        House(v["data"]["session"].as_u64().unwrap_or_else(|| panic!("{v}")), path)
    }

    #[track_caller]
    fn op(&self, mut req: Value) -> Value {
        req["session"] = json!(self.0);
        req["max_reply_bytes"] = json!(0);
        let v = ask(&req);
        assert_eq!(v["ok"], true, "{req}: {v}");
        v["data"].clone()
    }

    #[track_caller]
    fn refused(&self, mut req: Value, reason: &str) -> Value {
        req["session"] = json!(self.0);
        let v = ask(&req);
        assert_eq!((v["ok"].as_bool(), v["error"]["reason"].as_str()), (Some(false), Some(reason)), "{req}: {v}");
        v["error"].clone()
    }

    /// The steps and checks of an element by its name.
    #[track_caller]
    fn of(&self, name: &str, lang: &str) -> Value {
        let all = self.op(json!({"op": "site", "lang": lang}));
        let e = all["elements"].as_array().unwrap().iter().find(|e| e["names"][0] == name).unwrap_or_else(|| panic!("no {name}: {all}")).clone();
        self.op(json!({"op": "site", "guid": e["guids"][0], "lang": lang}))
    }
}

/// What each step is and takes: its name, how many, and each position with diameter, count and step.
fn steps(e: &Value) -> Vec<(String, u64, Vec<(f64, u64, Option<f64>)>)> {
    e["steps"].as_array().unwrap().iter().map(|s| {
        let take = s["take"].as_array().into_iter().flatten().map(|r| (r["diameter"].as_f64().unwrap(), r["count"].as_u64().unwrap(), r["step"].as_f64())).collect();
        let what = [s["what"].as_str(), s["way"].as_str()].into_iter().flatten().collect::<Vec<_>>().join(" ");
        (what, s["count"].as_u64().unwrap(), take)
    }).collect()
}

fn check<'a>(e: &'a Value, what: &str) -> &'a Value {
    e["checks"].as_array().unwrap().iter().find(|c| c["what"] == what).unwrap_or_else(|| panic!("no {what}: {}", e["checks"]))
}

fn told(e: &Value, what: &str) -> Vec<String> {
    check(e, what)["want"].as_array().unwrap().iter().map(|w| w.as_str().unwrap().to_string()).collect()
}

/// A flight of ten steps of 170 by 280 mm on a plate of 150 mm, one metre wide, with a net at its lower face: seven bars of
/// 12 mm up the slope at 150 mm, 20 mm of concrete under them, and fifteen of 8 mm across them at 200 mm.
fn flight() -> String {
    let (run, rise) = (0.28, 0.17);
    let long = f64::sqrt(run * run + rise * rise);
    let (c, s) = (run / long, rise / long);
    let drop = 0.15 / c;
    let end = [10.0 * run, 10.0 * rise - drop];
    let start = [drop * run / rise, 0.0];
    // a place on the lower face, so far up it and so far into the concrete
    let at = |up: f64, deep: f64, y: f64| -> P { [start[0] + up * c - deep * s, y, start[1] + up * s + deep * c] };
    let mut f = Frame { cast: vec![("IFCSTAIR", "Flight", [0.0, -0.5, 0.0], [3.3, 0.5, 1.7])], bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE };
    let whole = (end[0] - start[0]) / c;
    let mut bar = |d: f64, a: P, b: P| f.bars.push(Bar { host: Some("Flight"), axis: vec![a, b], d, fillet: None, mark: None, row: "net" });
    for k in 0..7 {
        let y = -0.45 + 0.15 * f64::from(k);
        bar(0.012, at(0.05, 0.026, y), at(whole - 0.05, 0.026, y));
    }
    for k in 0..15 {
        let up = 0.06 + 0.2 * f64::from(k);
        bar(0.008, at(up, 0.036, -0.47), at(up, 0.036, 0.47));
    }
    // the body, seen from its side, in place of the box
    let mut edge: Vec<[f64; 2]> = (0..10).flat_map(|i| { let i = f64::from(i); [[run * i, rise * i], [run * i, rise * (i + 1.0)]] }).collect();
    edge.extend([[end[0], 10.0 * rise], end, start]);
    let mut text = String::new();
    for (i, p) in edge.iter().chain(&edge[..1]).enumerate() {
        text += &format!("#{}=IFCCARTESIANPOINT(({:.6},{:.6}));\n", 90_100 + i, p[0] - 1.65, p[1]);
    }
    let list = (0..=edge.len()).map(|i| format!("#{}", 90_100 + i)).collect::<Vec<_>>().join(",");
    text += &format!("#90001=IFCPOLYLINE(({list}));\n#90002=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#90001);\n");
    text += "#90003=IFCCARTESIANPOINT((0.,0.5,0.));\n#90004=IFCDIRECTION((0.,-1.,0.));\n#90005=IFCDIRECTION((1.,0.,0.));\n#90006=IFCAXIS2PLACEMENT3D(#90003,#90004,#90005);\n";
    let ifc = f.ifc();
    let old = ifc.lines().find(|l| l.contains("IFCEXTRUDEDAREASOLID(") && l.ends_with(",1.700000);")).unwrap();
    let (id, up) = (old.split('=').next().unwrap(), old.split(',').nth(2).unwrap());
    let new = format!("{text}{id}=IFCEXTRUDEDAREASOLID(#90002,#90006,{up},1.000000);");
    ifc.replace(old, &new)
}

#[test]
fn a_stair_is_laid_on_its_slope() {
    let _turn = turn();
    let h = House::open("stair", &flight());
    let e = h.of("Flight", "en");
    assert_eq!(steps(&e), [
        ("forms".into(), 18, vec![]),
        ("lower long".into(), 7, vec![(12.0, 7, Some(150.0))]),
        ("lower short".into(), 15, vec![(8.0, 15, Some(200.0))]),
    ]);
    assert_eq!(check(&e, "cover")["values"], json!([{"face": "below", "cover": 20.0, "least": 17.0, "most": 28.0}]));
}

/// The bars of a frame that the test has put in itself: what comes where, and with which numbers.
#[test]
fn each_step_takes_the_bars_that_lie_there() {
    let _turn = turn();
    let h = House::open("frame", &frame().ifc());
    let slab = h.of("Slab", "en");
    assert_eq!(steps(&slab), [
        ("forms".into(), 77, vec![]),
        ("lower long".into(), 15, vec![(10.0, 15, Some(200.0))]),
        ("lower short".into(), 32, vec![(10.0, 32, Some(200.0))]),
        ("chairs".into(), 20, vec![]),
        ("upper short".into(), 32, vec![(10.0, 32, Some(200.0))]),
        ("upper long".into(), 15, vec![(10.0, 15, Some(200.0))]),
    ]);
    // the nets are 25 and 35 mm from the lower face and from the upper one, by their axes
    assert_eq!(slab["steps"][3]["high"], 120.0, "from the upper side of 3.035 + 5 mm to the lower one of 3.165 - 5 mm");
    assert_eq!(told(&slab, "bars"), ["everywhere ⌀10 A500C"]);
    assert_eq!(told(&slab, "spacing"), ["everywhere ⌀10: 200 mm, ±50 mm; ten steps 2000 mm"]);
    assert_eq!(told(&slab, "cover"), ["from below: 20 mm, from 17 to 30 mm", "from above: 20 mm, from 17 to 30 mm"]);
    assert_eq!(told(&slab, "clean"), [format!("places where bars cross: {}", 2 * 15 * 32)]);

    // a beam: the bars over its support do not go through it, its stirrups are told from the end that is marked
    let beam = h.of("Beam", "en");
    assert_eq!(steps(&beam), [
        ("hang".into(), 2, vec![(16.0, 2, None)]),
        ("hoops hung".into(), 32, vec![(8.0, 32, None)]),
        ("under".into(), 2, vec![(16.0, 2, None)]),
        ("more_over".into(), 2, vec![(16.0, 2, None)]),
        ("let_down".into(), 32, vec![]),
    ]);
    assert_eq!(beam["steps"][1]["zones"], json!([{"from": 100.0, "to": 6300.0, "step": 200.0, "steps": null, "count": 32}]));
    assert_eq!(beam["steps"][1]["zero"], json!([-0.2, 0.0, 3.0]));
    assert_eq!(told(&beam, "spacing"), ["Stirrups, mm from the end “0”, tolerance ±20 mm:", "100–6300: step 200 mm, 32 pcs"], "a 25th of 500 mm");
    // a column without starters is a cage that is tied lying
    let column = h.of("K1", "ru");
    assert_eq!(steps(&column).iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["cage", "hoops lying", "let_down"]);
    assert_eq!(told(&column, "spacing"), ["Хомуты, мм от низа, допуск ±16 мм:", "50–2450: шаг 200 мм, 13 шт."]);
    assert_eq!(told(&column, "cover"), ["до хомута: 20 мм, можно от 15 до 35 мм"], "over 300 mm the table lets 5 mm less and 15 mm more");
}

/// A column on a footing with starters: they are looked at first, all the stirrups go over them, and the footing is not poured
/// before they stand in it.
#[test]
fn a_column_begins_at_the_starters_of_its_footing() {
    let _turn = turn();
    let mut f = Frame { cast: vec![("IFCFOOTING", "F", [-0.6, -0.6, -0.5], [0.6, 0.6, 0.0]), ("IFCCOLUMN", "K", [-0.2, -0.2, 0.0], [0.2, 0.2, 3.0])], bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE };
    let mut bar = |host, d: f64, axis: Vec<P>| f.bars.push(Bar { host: Some(host), axis, d, fillet: None, mark: None, row: "bar" });
    for k in 0..6 {
        let a = -0.5 + 0.2 * f64::from(k);
        bar("F", 0.012, vec![[-0.55, a, -0.444], [0.55, a, -0.444]]);
        bar("F", 0.012, vec![[a, -0.55, -0.432], [a, 0.55, -0.432]]);
    }
    for (x, y) in [(-0.15, -0.15), (0.15, -0.15), (0.15, 0.15), (-0.15, 0.15)] {
        bar("F", 0.016, vec![[x + 0.2, y, -0.418], [x, y, -0.418], [x, y, 0.7]]);
        bar("K", 0.016, vec![[x, y + 0.016, 0.02], [x, y + 0.016, 2.97]]);
    }
    for k in 0..15 {
        let (z, t) = (0.05 + 0.2 * f64::from(k), 0.17);
        bar("K", 0.008, vec![[-t, -t, z], [t, -t, z], [t, t, z], [-t, t, z], [-t, -t, z]]);
    }
    let h = House::open("starters", &f.ifc());
    let footing = h.of("F", "en");
    assert_eq!(steps(&footing).iter().map(|s| (s.0.as_str(), s.1)).collect::<Vec<_>>(), [("forms", 4), ("lower one", 6), ("lower other", 6), ("starters", 4)]);
    assert_eq!(told(&footing, "cover"), ["from below: 50 mm, from 45 to 65 mm"]);
    assert_eq!(told(&footing, "through"), ["⌀16: 4 pcs, 418 mm in the concrete, 700 mm over it"]);
    let column = h.of("K", "en");
    assert_eq!(steps(&column).iter().map(|s| (s.0.as_str(), s.1)).collect::<Vec<_>>(), [("below", 4), ("posts", 4), ("hoops up", 15), ("wear", 16)]);
    assert!(column["steps"][1]["text"].as_str().unwrap().contains("(15 pcs)"), "{}", column["steps"][1]);
    // from 20 mm over the footing, where the bars of the column begin, to the end of the starters
    assert_eq!(told(&column, "laps"), ["with the starters ⌀16: 680 mm, not less than 646 mm"]);
    // the house is built from the ground up
    let all = h.op(json!({"op": "site"}));
    assert_eq!(all["elements"].as_array().unwrap().iter().map(|e| e["names"][0].as_str().unwrap()).collect::<Vec<_>>(), ["F", "K"]);
}

/// No bar is left out and none is taken twice, and the positions, their numbers and their weight are those of the schedule:
/// it counts without the steps.
#[test]
fn the_steps_take_what_the_schedule_has() {
    let _turn = turn();
    let laid = House::open("laid", &std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rebar.ifc")).unwrap());
    let slab = laid.op(json!({"op": "find", "selector": "IfcSlab"}))["items"][0]["guid"].clone();
    laid.op(json!({"op": "edit", "target": slab, "action": "lay_rebar", "params": {"replace": true}}));
    for h in [laid, House::open("all", &frame().ifc()), House::open("flight", &flight())] {
        let s = h.op(json!({"op": "rebar_schedule"}));
        let all = h.op(json!({"op": "site"}));
        let (mut by, mut mass, mut bars) = (std::collections::BTreeMap::new(), 0.0, Vec::new());
        for e in all["elements"].as_array().unwrap() {
            let d = h.op(json!({"op": "site", "guid": e["guids"][0]}));
            let own: u64 = d["steps"].as_array().unwrap().iter().filter(|s| s["take"].is_array()).map(|s| s["count"].as_u64().unwrap()).sum();
            assert_eq!(Some(own), d["bars"].as_u64());
            mass += d["mass"].as_f64().unwrap();
            for r in d["steps"].as_array().unwrap().iter().flat_map(|s| s["take"].as_array().into_iter().flatten()) {
                *by.entry(r["mark"].as_str().unwrap().to_string()).or_insert(0) += r["count"].as_u64().unwrap();
                bars.extend(r["guids"].as_array().unwrap().iter().map(|g| g.as_str().unwrap().to_string()));
            }
            // from five to eight things are looked at
            assert!((5..=8).contains(&d["checks"].as_array().unwrap().len()), "{}", d["checks"]);
        }
        // but for those that lie in no concrete: they are told apart
        let loose: Vec<&str> = all["loose"]["guids"].as_array().into_iter().flatten().map(|g| g.as_str().unwrap()).collect();
        let count = |p: &Value| {
            let own = p["guids"].as_array().unwrap().iter().filter(|g| !loose.contains(&g.as_str().unwrap())).count();
            // an element may be several bars
            if own == p["guids"].as_array().unwrap().len() { p["count"].as_u64().unwrap() } else { own as u64 }
        };
        let want: std::collections::BTreeMap<String, u64> = s["positions"].as_array().unwrap().iter().map(|p| (p["mark"].as_str().unwrap().to_string(), count(p))).filter(|p| p.1 > 0).collect();
        assert_eq!(by, want);
        let n = bars.len();
        bars.sort();
        bars.dedup();
        assert_eq!(n, bars.len(), "a bar is in one step");
        // the elements are rounded to a tenth of a kilogram
        let want: f64 = s["elements"].as_array().unwrap().iter().map(|e| e["mass"].as_f64().unwrap() * e["count"].as_f64().unwrap()).sum();
        assert!((mass - want).abs() < 0.06 * all["count"].as_f64().unwrap(), "{mass} {want}");
    }
}

#[test]
fn an_answer_is_a_note_that_knows_what_it_was_given_for() {
    let _turn = turn();
    let h = House::open("answers", &frame().ifc());
    let slab = h.of("Slab", "en")["guids"][0].clone();
    let answer = |check: &str, says: &str, more: Value| {
        let mut q = json!({"op": "site_answer", "guid": slab, "check": check, "answer": says, "author": "Anna"});
        more.as_object().unwrap().iter().for_each(|(k, v)| q[k] = v.clone());
        h.op(q)
    };
    let tally = |v: &Value| ["ok", "wrong", "old", "left"].map(|k| v["tally"][k].as_u64().unwrap());
    let jpeg = std::env::temp_dir().join(format!("sikkatu-site-{}.jpg", std::process::id()));
    std::fs::write(&jpeg, small_jpeg()).unwrap();
    assert_eq!(tally(&answer("bars", "ok", json!({}))), [1, 0, 0, 5]);
    let v = answer("count", "wrong", json!({"text": "Two are missing at the edge", "photos": [jpeg]}));
    std::fs::remove_file(&jpeg).unwrap();
    assert_eq!(tally(&v), [1, 1, 0, 4]);
    assert_eq!((check(&v, "count")["answer"]["state"].as_str(), check(&v, "count")["answer"]["photos"].as_u64()), (Some("wrong"), Some(1)));

    // they are among the notes of the model: what is wrong is open, with the words, the photograph and the elements
    let notes = h.op(json!({"op": "notes"}));
    let open = notes["notes"].as_array().unwrap().iter().find(|n| n["status"] == "open").unwrap();
    assert_eq!(open["title"], "Slab S1. How many bars: wrong");
    assert!(open["text"].as_str().unwrap().starts_with("Two are missing at the edge\n\nLower net, along the long side: 15 pcs"), "{open}");
    assert_eq!((&open["guids"][0], open["photos"].as_array().unwrap().len(), open["author"].as_str()), (&slab, 1, Some("Anna")));
    assert_eq!(notes["notes"].as_array().unwrap().iter().filter(|n| n["status"] == "resolved").count(), 1);
    // whoever closes the note has put it right
    h.op(json!({"op": "resolve_note", "guid": open["guid"]}));
    let e = h.of("Slab", "en");
    assert_eq!(tally(&e), [2, 0, 0, 4]);
    // the same answer in another language, by a bar in place of the slab
    let bar = e["steps"][1]["guids"][0].clone();
    assert_eq!(tally(&h.op(json!({"op": "site", "guid": bar, "lang": "ru"}))), [2, 0, 0, 4]);

    // another number of bars than when it was answered: the answer is an old one, that about the diameter still holds
    h.op(json!({"op": "edit", "target": bar, "action": "delete"}));
    let e = h.of("Slab", "en");
    assert_eq!((check(&e, "count")["answer"]["state"].as_str(), check(&e, "bars")["answer"]["state"].as_str()), (Some("old"), Some("ok")));
    assert_eq!(told(&e, "count")[0], "Lower net, along the long side: 14 pcs");
    // answered again it is the same note, with the words of before and the new numbers
    let v = answer("count", "ok", json!({}));
    assert_eq!(tally(&v), [2, 0, 0, 4]);
    let n = h.op(json!({"op": "notes"}));
    assert_eq!(n["total"], 2);
    let n = n["notes"].as_array().unwrap().iter().find(|n| n["title"] == "Slab S1. How many bars: right").unwrap().clone();
    assert!(n["text"].as_str().unwrap().starts_with("Two are missing at the edge\n\nLower net, along the long side: 14 pcs"), "{n}");
    // taken back it is gone; what is no check and no answer is refused with what there is
    assert_eq!(tally(&answer("count", "none", json!({}))), [1, 0, 0, 5]);
    let r = h.refused(json!({"op": "site_answer", "guid": slab, "check": "laps", "answer": "ok"}), "no_such_value");
    assert_eq!(r["details"]["checks"], json!(["bars", "count", "spacing", "cover", "props", "clean"]));
    h.refused(json!({"op": "site_answer", "guid": slab, "check": "bars", "answer": "maybe"}), "no_such_value");
    h.refused(json!({"op": "site", "guid": "0000000000000000000002"}), "no_rebar_here");

    // the label outlives the other version of the format
    let copy = h.1.with_extension("v3.bcf");
    h.op(json!({"op": "notes_copy", "path": copy, "version": "3.0"}));
    std::fs::rename(&copy, h.1.with_extension("bcf")).unwrap();
    assert_eq!(tally(&h.of("Slab", "en")), [1, 0, 0, 5]);
}

/// A picture of eight by eight points: what a JPEG has to have, no more.
fn small_jpeg() -> Vec<u8> {
    vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0, 0xFF, 0xDA, 0, 8, 1, 1, 0, 0, 0x3F, 0, 0, 0xFF, 0xD9]
}

#[test]
fn what_a_mistake_costs_is_told_where_it_is_made() {
    let _turn = turn();
    let h = House::open("cost", &frame().ifc());
    let (slab, beam) = (h.of("Slab", "en")["guids"][0].clone(), h.of("Beam", "en")["guids"][0].clone());
    let sample: Value = serde_json::from_str(include_str!("fixtures/sikkatu-house-b.results.json")).unwrap();
    let write = |sha: &str, design: Value| {
        let elements = json!({slab.as_str().unwrap(): {"id": "slb-1", "checks": []}, beam.as_str().unwrap(): {"id": "bem-1", "checks": []}});
        let v = json!({"format": "sikkatu-model-results", "version": 2, "model": {"sha256": sha}, "cases": sample["cases"], "combinations": sample["combinations"], "elements": elements, "bars": [], "slabs": [], "piles": [], "design": design});
        std::fs::write(h.1.with_extension("results.json"), v.to_string()).unwrap();
    };
    let own = h.op(json!({"op": "status"}))["source_sha256"].as_str().unwrap().to_string();
    // the house forgives everything: the most delicate place is told, and no check is to be done twice
    write(&own, json!({"watch": [], "forgives": {"id": "slb-1", "mistake": "bottom", "carries": 1.39}}));
    let e = h.of("Slab", "ru");
    assert_eq!(e["strength"], "same");
    assert_eq!(e["danger"][0]["text"], "Самое чувствительное место дома. Если забыть каждый второй нижний стержень, элемент ещё держит 1,39 всех нагрузок: дом прощает любую одну ошибку.");
    assert!(e["checks"].as_array().unwrap().iter().all(|c| c["twice"].is_null()));
    assert!(h.of("Beam", "ru")["danger"].is_null());
    // it does not forgive two of them
    write(&own, json!({"watch": [{"id": "bem-1", "mistake": "ties", "carries": 0.93}, {"id": "slb-1", "mistake": "trodden", "carries": 1.05}, {"id": "gone", "mistake": "bar", "carries": 0.5}], "forgives": null}));
    let e = h.of("Beam", "en");
    assert_eq!(e["danger"][0]["text"], "Check twice here. If the stirrups stand twice as far apart, it carries only 0.93 of the loads and falls.");
    assert_eq!((&check(&e, "spacing")["twice"], &check(&e, "count")["twice"]), (&json!(true), &Value::Null));
    let e = h.of("Slab", "en");
    assert_eq!((&check(&e, "props")["twice"], e["danger"][0]["carries"].as_f64()), (&json!(true), Some(1.05)));
    // another house: nothing of it is told. A file without the block, as they were before, or a damaged one: the bars are tied all the same
    write(&"0".repeat(64), json!({"forgives": {"id": "slb-1", "mistake": "bottom", "carries": 1.39}}));
    let e = h.of("Slab", "en");
    assert_eq!((e["strength"].as_str(), &e["danger"]), (Some("other"), &Value::Null));
    write(&own, Value::Null);
    assert_eq!(h.of("Slab", "en")["danger"], Value::Null);
    std::fs::write(h.1.with_extension("results.json"), "{").unwrap();
    assert_eq!(h.of("Slab", "en")["strength"], "unread");
}

#[test]
fn the_report_has_the_answers_the_pictures_and_empty_lines_for_the_names() {
    let _turn = turn();
    let h = House::open("report", &frame().ifc());
    let (slab, beam) = (h.of("Slab", "en")["guids"][0].clone(), h.of("Beam", "en")["guids"][0].clone());
    let jpeg = std::env::temp_dir().join(format!("sikkatu-site-report-{}.jpg", std::process::id()));
    std::fs::write(&jpeg, small_jpeg()).unwrap();
    h.op(json!({"op": "site_answer", "guid": slab, "check": "count", "answer": "wrong", "text": "Two are missing", "photos": [jpeg], "author": "Anna"}));
    std::fs::remove_file(&jpeg).unwrap();
    let to = h.1.with_extension("pdf");
    let r = h.op(json!({"op": "site_report", "guids": [slab, beam, slab], "path": to, "title": "House"}));
    assert_eq!((r["elements"].as_u64(), r["photos"].as_u64()), (Some(2), Some(1)), "an element is there once");
    let text = words(&std::fs::read(&to).unwrap());
    for w in ["Reinforcement before concreting", "Wrong: 1", "Not looked at: 11", "Slab S1", "Two are missing", "Anna", "For the certificate of hidden works", "Signature", "Technical control of the client"] {
        assert!(text.contains(w), "no {w:?} in {text}");
    }
    // who signs is asked nobody and told nobody: the lines are empty
    assert_eq!(text.matches("Anna").count(), 1, "only as the one who looked");
    // the steps, a picture for each
    let s = h.op(json!({"op": "site_report", "guids": [beam], "path": to, "steps": true, "checks": false}));
    let text = words(&std::fs::read(&to).unwrap());
    assert!(s["pages_total"].as_u64().unwrap() >= 2 && text.contains("Step 5 of 5") && !text.contains("Signature"), "{text}");
    h.refused(json!({"op": "site_report", "path": to, "steps": false, "checks": false}), "nothing_to_print");
}

/// The words of a PDF as a program finds them that searches in it, a row of the page to a line.
fn words(pdf: &[u8]) -> String {
    let find = |what: &[u8], from: usize| pdf[from..].windows(what.len()).position(|w| w == what).map(|i| i + from);
    // the objects by their numbers: what is said of each, and its stream
    let mut objects: Vec<(String, Vec<u8>)> = Vec::new();
    let mut at = 0;
    while let Some(i) = find(format!("{} 0 obj\n", objects.len() + 1).as_bytes(), at) {
        let end = find(b"endobj", i).unwrap();
        let (dict, data) = match find(b"\nstream\n", i).filter(|s| *s < end) {
            Some(s) => {
                let dict = String::from_utf8_lossy(&pdf[i..s]).into_owned();
                let e = find(b"\nendstream", s).unwrap();
                (dict.clone(), if dict.contains("/FlateDecode") { miniz_oxide::inflate::decompress_to_vec_zlib(&pdf[s + 8..e]).unwrap_or_default() } else { Vec::new() })
            }
            None => (String::from_utf8_lossy(&pdf[i..end]).into_owned(), Vec::new()),
        };
        at = end;
        objects.push((dict, data));
    }
    let refer = |dict: &str, key: &str| -> Option<usize> { dict.split(&format!("/{key} ")).nth(1)?.split_whitespace().next()?.parse().ok() };
    let letters = |hex: &str| String::from_utf16(&(0..hex.len() / 4).map(|i| u16::from_str_radix(&hex[4 * i..4 * i + 4], 16).unwrap()).collect::<Vec<_>>()).unwrap();
    // what the codes of the fonts stand for
    let shared = objects.iter().find(|o| o.0.contains("/Font<<") && o.0.contains("/XObject<<")).unwrap().0.clone();
    let mut fonts: std::collections::HashMap<String, std::collections::HashMap<String, String>> = Default::default();
    for (name, id) in shared.split("/Font<<").nth(1).unwrap().split(">>").next().unwrap().split('/').skip(1).filter_map(|f| f.split_once(' ')) {
        let font = &objects[id.split_whitespace().next().unwrap().parse::<usize>().unwrap() - 1].0;
        let map = String::from_utf8(objects[refer(font, "ToUnicode").unwrap() - 1].1.clone()).unwrap();
        let codes = map.split("beginbfchar\n").skip(1).flat_map(|p| p.split("endbfchar").next().unwrap().lines()).filter_map(|l| l.trim_matches(['<', '>']).split_once("><"));
        fonts.insert(name.to_string(), codes.map(|(c, u)| (c.to_string(), letters(u))).collect());
    }
    let mut out = String::new();
    for (page, _) in objects.iter().filter(|o| o.0.contains("/Type/Page/")) {
        let content = String::from_utf8(objects[refer(page, "Contents").unwrap() - 1].1.clone()).unwrap();
        let mut font = String::new();
        for line in content.split("BT").skip(1) {
            let line = line.split("ET").next().unwrap();
            for part in line.split_inclusive("Tf") {
                let hexes = part.split('<').skip(1).filter_map(|h| h.split_once('>')).map(|h| h.0);
                for hex in hexes {
                    let wide = if font.contains('x') { 2 } else { 4 };
                    for i in 0..hex.len() / wide {
                        out += fonts.get(&font).and_then(|f| f.get(&hex[wide * i..wide * (i + 1)])).map_or("", |s| s);
                    }
                }
                if part.ends_with("Tf") {
                    font = part.rsplit('/').next().unwrap().split_whitespace().next().unwrap().to_string();
                }
            }
            out.push('\n');
        }
    }
    out
}

/// A model of the tests in which elements are given a `Tag` and a predefined type.
fn called(text: &str, names: &[(&str, &str, Option<&str>)]) -> String {
    let line = |l: &str| {
        let Some((_, tag, kind)) = names.iter().find(|n| l.contains(&format!(",$,'{}',$,$,", n.0))) else { return l.to_string() };
        let kind = kind.map_or("$".to_string(), |k| format!(".{k}."));
        let tag = if tag.is_empty() { "$".to_string() } else { format!("'{tag}'") };
        format!("{},{tag},{kind});", l.strip_suffix(",$,$);").unwrap_or_else(|| panic!("{l}")))
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n") + "\n"
}

fn marks(all: &Value) -> Vec<(String, String, Value)> {
    all["elements"].as_array().unwrap().iter().map(|e| (e["names"][0].as_str().unwrap().to_string(), e["mark"].as_str().unwrap().to_string(), e["same_mark"]["mark"].clone())).collect()
}

/// The mark in the file is the one on the drawings that it came with. Bars a few millimetres away from their place do not make another
/// element, whichever way the number is rounded; other bars do, and then the mark is still to be found.
#[test]
fn the_mark_of_the_file_stays() {
    let _turn = turn();
    let mut f = frame();
    // 8 mm lower and 4 mm aside, which is more than a step of five, and to be tied by the same drawing
    let near: Vec<usize> = f.bars.iter().enumerate().filter(|b| b.1.host == Some("K2") && b.1.row == "column").map(|b| b.0).collect();
    near.iter().for_each(|i| f.bars[*i].axis.iter_mut().for_each(|p| (p[0], p[2]) = (p[0] + 0.004, p[2] - 0.008)));
    // here one bar is another one
    let thin = f.bars.iter().position(|b| b.host == Some("K3") && b.row == "column").unwrap();
    f.bars[thin].d = 0.012;
    let h = House::open("marks", &called(&f.ifc(), &[("K1", "C1", None), ("K2", "C1", None), ("K3", "C1", None), ("Beam", "B7", None)]));
    for lang in ["en", "ru"] {
        let got = marks(&h.op(json!({"op": "site", "lang": lang})));
        let of = |name: &str| got.iter().find(|m| m.0 == name).map(|m| (m.1.as_str(), m.2.clone())).unwrap();
        assert_eq!([of("K1"), of("K2"), of("K3"), of("Beam")], [("C1", json!("C1")), ("C1", json!("C1")), ("C1a", json!("C1")), ("B7", Value::Null)], "{lang}");
    }
    let e = h.of("K3", "ru");
    assert_eq!(e["same_mark"]["text"], "В файле марка C1, но стержни здесь не те, что у других с этой маркой: сверяйте номера стержней.");
    // a mark that is there already is not given to another one: what has none is counted past it
    let h = House::open("marks2", &called(&frame().ifc(), &[("K1", "C1", None), ("K2", "C2", None)]));
    let got = marks(&h.op(json!({"op": "site", "lang": "en"})));
    let of = |name: &str| got.iter().find(|m| m.0 == name).unwrap().1.clone();
    assert_eq!([of("K1"), of("K2"), of("K3")], ["C1", "C2", "C3"]);
}

/// The left and the right one of a pair have one mark in the file, and one drawing does for both.
#[test]
fn a_pair_in_a_mirror_keeps_its_mark() {
    let _turn = turn();
    let mut f = frame();
    f.cast.clear();
    f.bars.clear();
    for (name, y, first) in [("W1", 0.0, 0.1), ("W2", 5.0, 1.9)] {
        f.cast.push(("IFCWALL", name, [0.0, y, 0.0], [2.0, y + 0.12, 1.0]));
        for x in [0.1, 0.5, 0.9, 1.1, 1.5, 1.9] {
            let d = if x == first { 0.016 } else { 0.01 };
            f.add(Some(name), d, vec![[x, y + 0.035, 0.03], [x, y + 0.035, 0.97]]);
        }
        for z in [0.1, 0.5, 0.9] {
            f.add(Some(name), 0.008, vec![[0.03, y + 0.05, z], [1.97, y + 0.05, z]]);
        }
        // a small stirrup at the end where the thick bar is
        let (a, b) = if first < 1.0 { (0.06, 0.14) } else { (1.86, 1.94) };
        for z in [0.3, 0.7] {
            f.add(Some(name), 0.006, vec![[a, y + 0.02, z], [b, y + 0.02, z], [b, y + 0.1, z], [a, y + 0.1, z], [a, y + 0.02, z]]);
        }
    }
    let h = House::open("mirror", &called(&f.ifc(), &[("W1", "PW1", Some("PARAPET")), ("W2", "PW1", Some("PARAPET"))]));
    let all = h.op(json!({"op": "site", "lang": "en"}));
    assert_eq!(marks(&all).into_iter().map(|m| (m.1, m.2)).collect::<Vec<_>>(), [("PW1".to_string(), Value::Null), ("PW1".to_string(), Value::Null)]);
    assert_eq!(all["elements"][0]["title"], "Parapet PW1");
    // without a mark of the file they are two: nobody has said that they belong together
    let h = House::open("mirror2", &f.ifc());
    let got: std::collections::BTreeSet<String> = marks(&h.op(json!({"op": "site", "lang": "en"}))).into_iter().map(|m| m.1).collect();
    assert_eq!(got.len(), 2);
}

/// A ring that lies flat is a ring at whatever height it lies, also in the middle of the block, a hair out of level.
#[test]
fn a_level_ring_in_the_middle_of_a_block_is_a_ring() {
    let _turn = turn();
    let mut f = frame();
    f.cast.push(("IFCFOOTING", "Cap", [9.0, 0.0, -0.8], [10.0, 1.0, 0.0]));
    for k in 0..5 {
        let y = 0.1 + 0.2 * k as f64;
        f.add(Some("Cap"), 0.012, vec![[9.05, y, -0.75], [9.95, y, -0.75]]);
        f.add(Some("Cap"), 0.012, vec![[8.9 + y + 0.1, 0.05, -0.737], [8.9 + y + 0.1, 0.95, -0.737]]);
    }
    for z in [-0.6, -0.4, -0.2] {
        let (lo, hi) = (z - 0.0005, z + 0.0005);
        f.add(Some("Cap"), 0.008, vec![[9.05, 0.05, lo], [9.95, 0.05, lo], [9.95, 0.95, hi], [9.05, 0.95, hi], [9.05, 0.05, lo]]);
    }
    let e = House::open("ring", &f.ifc()).of("Cap", "en");
    let got: Vec<(String, u64)> = steps(&e).into_iter().map(|s| (s.0, s.1)).filter(|s| s.0.starts_with("rings") || s.0.starts_with("edges")).collect();
    assert_eq!(got.iter().map(|s| s.1).sum::<u64>(), 3, "{got:?}");
    assert!(got.iter().all(|s| s.0.starts_with("rings")), "{got:?}");
}

/// What the calculation says of every mistake is told at the look that finds it, and the lengths and the classes of the steel are taken
/// from it.
#[test]
fn the_choice_of_the_bars_is_used_where_the_bars_are() {
    let _turn = turn();
    let mut f = frame();
    f.steel = "SD40";
    let h = House::open("chosen", &f.ifc());
    let (slab, beam) = (h.of("Slab", "en")["guids"][0].clone(), h.of("Beam", "en")["guids"][0].clone());
    let sample: Value = serde_json::from_str(include_str!("fixtures/sikkatu-house-b.results.json")).unwrap();
    let write = |sha: &str, design: Value| {
        let elements = json!({slab.as_str().unwrap(): {"id": "slb-1", "checks": []}, beam.as_str().unwrap(): {"id": "bem-1", "checks": []}});
        let v = json!({"format": "sikkatu-model-results", "version": 2, "model": {"sha256": sha}, "cases": sample["cases"], "combinations": sample["combinations"], "elements": elements, "bars": [], "slabs": [], "piles": [], "design": design});
        std::fs::write(h.1.with_extension("results.json"), v.to_string()).unwrap();
    };
    let own = h.op(json!({"op": "status"}))["source_sha256"].as_str().unwrap().to_string();
    let design = json!({
        "watch": [], "forgives": null, "steel": [{"class": "A400", "grade": "SD40"}], "stock_mm": [12000, 10000, 0, 12000],
        "parts": {
            slab.as_str().unwrap(): {"mark": "S1", "left": {"bottom": 1.28, "top": 0.9, "trodden": 1.5, "concrete": 3.0, "new": 1.1, "odd": "x"}},
            beam.as_str().unwrap(): {"mark": "B1", "left": {"ties": 1.44}},
        },
    });
    let plain = (h.op(json!({"op": "rebar_schedule"})), h.op(json!({"op": "rebar_check", "norm": "sp63"})));
    assert_eq!((&plain.0["stock"], &plain.0["stock_from"], &plain.1["stock"]), (&json!(11.7), &Value::Null, &json!(11.7)));
    write(&own, design.clone());
    let e = h.of("Slab", "ru");
    assert_eq!(e["mistakes"].as_array().unwrap().iter().map(|m| (m["mistake"].as_str().unwrap(), m["carries"].as_f64().unwrap())).collect::<Vec<_>>(), [("top", 0.9), ("new", 1.1), ("bottom", 1.28), ("trodden", 1.5), ("concrete", 3.0)]);
    assert_eq!(check(&e, "count")["price"]["text"], "Если забыть каждый второй верхний стержень, элемент держит только 0,90 нагрузок и упадёт.");
    assert_eq!(check(&e, "props")["price"]["text"], "Если втоптать верхние стержни вниз, элемент ещё держит 1,50 нагрузок.");
    assert_eq!((&check(&e, "clean")["price"], &e["danger"]), (&Value::Null, &Value::Null));
    let all = h.op(json!({"op": "site", "lang": "en"}));
    let least: Vec<f64> = all["elements"].as_array().unwrap().iter().filter_map(|e| e["least"].as_f64()).collect();
    assert_eq!(least.len(), 2);
    assert!(least.contains(&0.9) && least.contains(&1.44));

    // the longest and the shortest that are sold, unless the request has its own
    let s = h.op(json!({"op": "rebar_schedule"}));
    assert_eq!((&s["stock"], &s["stock_from"]), (&json!([10.0, 12.0]), &json!("results")));
    let s = h.op(json!({"op": "rebar_schedule", "stock": 6.5}));
    assert_eq!((&s["stock"], &s["stock_from"]), (&json!(6.5), &Value::Null));
    let c = h.op(json!({"op": "rebar_check", "norm": "sp63"}));
    assert_eq!((&c["stock"], &c["stock_from"]), (&json!(12.0), &json!("results")));

    // another house: nothing of it
    write(&"0".repeat(64), design);
    assert_eq!(h.op(json!({"op": "rebar_schedule"}))["stock"], 11.7);
    assert_eq!(h.of("Slab", "ru")["mistakes"], Value::Null);
}

/// A model may come without its stirrups, or without any bar: SIKKATU says so in the manifest beside it.
#[test]
fn bars_that_the_file_has_not_are_told() {
    let _turn = turn();
    let d = std::env::temp_dir().join(format!("sikkatu-site-manifest-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("model.ifc"), frame().ifc()).unwrap();
    let put = |v: Value| std::fs::write(d.join("manifest.json"), v.to_string()).unwrap();
    let id = ask(&json!({"op": "open", "path": d.join("model.ifc")}))["data"]["session"].as_u64().unwrap();
    let h = House(id, d.join("model.ifc"));
    let files = json!([{"path": "model.ifc"}]);
    let told = |op: &str| h.op(json!({"op": op}))["without"].clone();
    assert_eq!(told("site"), Value::Null);
    put(json!({"files": files, "options": {"rebar": "full"}, "left_out": []}));
    assert_eq!(told("site"), Value::Null);
    put(json!({"files": files, "options": {"rebar": "main"}, "left_out": []}));
    for op in ["site", "rebar_schedule", "rebar_check"] {
        assert_eq!(told(op), json!({"what": "stirrups"}), "{op}");
    }
    put(json!({"files": files, "options": {"rebar": "full"}, "left_out": [{"path": "model.ifc", "part": "rebar", "code": "no-design", "message": "Арматура ещё не подобрана."}]}));
    assert_eq!(told("site"), json!({"what": "all", "code": "no-design", "message": "Арматура ещё не подобрана."}));
    // of another model
    put(json!({"files": [{"path": "other.ifc"}], "options": {"rebar": "none"}, "left_out": []}));
    assert_eq!(told("site"), Value::Null);
    drop(h);
    std::fs::remove_dir_all(&d).unwrap();
}
