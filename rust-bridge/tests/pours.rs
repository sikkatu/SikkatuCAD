// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// What is poured at one go, and the construction joints between (ZhB-8): the numbers against those that were reckoned by hand
// from the sizes of a small frame, the places against SP 70.13330.2012, 5.3.12, the bars against the check of the reinforcement.
#[path = "rebar_frame/mod.rs"]
mod rebar_frame;

use std::path::PathBuf;

use cadbridge::api_global::call;
use rebar_frame::{turn, Frame, P};
use serde_json::{json, Value};

fn ask(req: &Value) -> Value {
    let (_, b) = call(&req.to_string(), true);
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}"))
}

/// A model that is open for a test, and its file.
struct House(u64, PathBuf);

impl Drop for House {
    fn drop(&mut self) {
        ask(&json!({"op": "close", "session": self.0}));
        let _ = std::fs::remove_file(&self.1);
    }
}

type Cast = (&'static str, &'static str, P, P);

impl House {
    fn of(name: &str, cast: Vec<Cast>, opening: Option<(P, P)>) -> House {
        let path = std::env::temp_dir().join(format!("sikkatu-pours-{name}-{}.ifc", std::process::id()));
        std::fs::write(&path, Frame { cast, bars: Vec::new(), opening, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE }.ifc()).unwrap();
        let v = ask(&json!({"op": "open", "path": path}));
        House(v["data"]["session"].as_u64().unwrap_or_else(|| panic!("{v}")), path)
    }

    /// One storey: six columns on footings and piles, a slab of two pieces with an opening, beams both ways, a wall on the slab.
    fn small(name: &str) -> House {
        let mut c: Vec<Cast> = vec![("IFCSLAB", "S1", [-0.2, -0.2, 3.0], [6.0, 5.2, 3.2])];
        for (j, y) in [0.0, 5.0].into_iter().enumerate() {
            for (i, x) in [0.0, 6.0, 12.0].into_iter().enumerate() {
                let n = 3 * j + i;
                c.push(("IFCFOOTING", ["F1", "F2", "F3", "F4", "F5", "F6"][n], [x - 0.8, y - 0.8, -1.0], [x + 0.8, y + 0.8, -0.4]));
                c.push(("IFCPILE", ["P1", "P2", "P3", "P4", "P5", "P6"][n], [x - 0.15, y - 0.15, -5.0], [x + 0.15, y + 0.15, -1.0]));
                c.push(("IFCCOLUMN", ["K1", "K2", "K3", "K4", "K5", "K6"][n], [x - 0.2, y - 0.2, -0.4], [x + 0.2, y + 0.2, 3.0]));
            }
        }
        for (a, b, y) in [("B1", "B2", 0.0), ("B3", "B4", 5.0)] {
            c.push(("IFCBEAM", a, [-0.2, y - 0.15, 2.6], [6.0, y + 0.15, 3.0]));
            c.push(("IFCBEAM", b, [6.0, y - 0.15, 2.6], [12.2, y + 0.15, 3.0]));
        }
        for (n, x) in [("B5", 0.0), ("B6", 6.0), ("B7", 12.0)] {
            c.push(("IFCBEAM", n, [x - 0.15, 0.2, 2.6], [x + 0.15, 4.8, 3.0]));
        }
        c.push(("IFCSLAB", "S2", [6.0, -0.2, 3.0], [12.2, 5.2, 3.2]));
        c.push(("IFCWALL", "W1", [7.0, 2.0, 3.2], [11.0, 2.2, 5.6]));
        House::of(name, c, Some(([1.5, 1.5, 2.9], [3.0, 3.5, 3.3])))
    }

    #[track_caller]
    fn op(&self, mut req: Value) -> Value {
        req["session"] = json!(self.0);
        let v = ask(&req);
        assert_eq!(v["ok"], true, "{req} -> {v}");
        v["data"].clone()
    }

    fn guid(&self, name: &str) -> Value {
        self.op(json!({"op": "find", "selector": "IfcElement", "limit": 5000}))["items"].as_array().unwrap().iter().find(|e| e["name"] == name).unwrap_or_else(|| panic!("no {name}"))["guid"].clone()
    }

    #[track_caller]
    fn edit(&self, target: &Value, action: &str, params: Value) -> Value {
        self.op(json!({"op": "edit", "target": target, "action": action, "params": params}))
    }

    #[track_caller]
    fn joint(&self, name: &str, params: Value) -> Value {
        self.edit(&self.guid(name), "add_joint", params)["joint"].clone()
    }

    /// Why an edit is refused, with what the refusal says beside.
    #[track_caller]
    fn refused(&self, target: &Value, action: &str, params: Value) -> Value {
        let v = ask(&json!({"op": "edit", "session": self.0, "target": target, "action": action, "params": params}));
        assert_eq!(v["ok"], false, "{action} {params} -> {v}");
        v["error"].clone()
    }

    fn pours(&self) -> Value {
        self.op(json!({"op": "pours", "waste": 5}))
    }

    /// `stage part concrete` of every pour.
    fn told(&self) -> Vec<(String, f64)> {
        let what = |p: &Value| format!("{}{}", p["what"].as_str().unwrap(), p["part"]["n"].as_u64().map_or(String::new(), |n| format!(" {n}/{}", p["part"]["of"])));
        self.pours()["pours"].as_array().unwrap().iter().map(|p| (what(p), p["concrete"].as_f64().unwrap())).collect()
    }
}

#[track_caller]
fn near(x: &Value, want: f64, what: &str) {
    assert!((x.as_f64().unwrap_or_else(|| panic!("{what}: {x}")) - want).abs() < 0.0011, "{what}: {x} and not {want}");
}

#[track_caller]
fn same(told: &[(String, f64)], want: &[(&str, f64)]) {
    assert_eq!(told.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), want.iter().map(|w| w.0).collect::<Vec<_>>());
    for (t, w) in told.iter().zip(want) {
        assert!((t.1 - w.1).abs() < 0.0011, "{t:?} and not {w:?}");
    }
}

const PILES: f64 = 6.0 * 0.09 * 4.0;
const FEET: f64 = 6.0 * 1.6 * 1.6 * 0.6;
const POSTS: f64 = 6.0 * (0.16 * 3.4 - 0.4 * 0.3 * 0.4);
const FLOOR: f64 = (12.4 * 5.4 - 3.0) * 0.2 + (2.0 * 12.4 + 3.0 * 4.6) * 0.12;
const WALL: f64 = 4.0 * 0.2 * 2.4;

/// The joint stands at 2.07: the edge of the slab is at −0.2, half of the opening is before it, two beams and one more.
const FIRST: f64 = (2.27 * 5.4 - 0.57 * 2.0) * 0.2 + 2.0 * 2.27 * 0.3 * 0.4 + 4.6 * 0.3 * 0.4;

#[test]
fn the_pours_are_what_a_hand_count_gives() {
    let _turn = turn();
    let h = House::small("hand");
    same(&h.told(), &[("piles", PILES), ("base", FEET), ("posts", POSTS), ("floor", FLOOR), ("posts", WALL)]);
    let whole = h.op(json!({"op": "formwork"}));
    // the third of the span of a beam between its columns is 5.6 / 3: nearer to a column than 2.0667 there is no joint
    let j = h.joint("S1", json!({"at": [1.0, 2.5]}));
    assert_eq!((&j["at"][0], &j["cuts"], &j["why"]["reason"]), (&json!(2.07), &json!(3), &json!("joint_in_beam")), "{j}");
    near(&j["long"], 5.4, "its length");
    near(&j["moved"], 1.07, "how far it was moved");
    same(&h.told(), &[("piles", PILES), ("base", FEET), ("posts", POSTS), ("floor 1/2", FIRST), ("floor 2/2", FLOOR - FIRST), ("posts", WALL)]);
    let v = h.pours();
    near(&v["concrete"], PILES + FEET + POSTS + FLOOR + WALL, "all of it");
    let (a, b) = (&v["pours"][3], &v["pours"][4]);
    assert_eq!((&a["order"], &a["after"], &b["after"]), (&json!((FIRST * 10.5).ceil() / 10.0), &json!([]), &json!([4])), "{v}");
    // the slab beside its opening and two beams
    near(&a["formwork"]["stop_ends"], 3.4 * 0.2 + 2.0 * 0.3 * 0.4, "the stop end");
    near(&b["formwork"]["stop_ends"], 0.0, "that stands once");
    // no square metre of boards is lost at the joint
    for side in ["soffit", "side"] {
        near(&whole[side], v["pours"].as_array().unwrap().iter().map(|p| p["formwork"][side].as_f64().unwrap()).sum(), side);
    }
    assert_eq!(h.op(json!({"op": "formwork"})), whole, "a joint is no concrete");
    h.edit(&j["guid"], "swap_joint", json!({}));
    same(&h.told()[3..5], &[("floor 1/2", FLOOR - FIRST), ("floor 2/2", FIRST)]);
    h.edit(&j["guid"], "delete", json!({}));
    assert_eq!(h.told().len(), 5);
}

/// A pile that is driven comes from the works: it is no concrete to order, and there is no first pour of piles. An element that
/// has no material is not counted, and that is told.
#[test]
fn what_is_not_poured_here_is_not_in_the_order() {
    let _turn = turn();
    let h = House::small("driven");
    let (beam, base) = (h.guid("B5"), h.op(json!({"op": "formwork"})));
    let made = |change: &dyn Fn(&str) -> String| {
        let path = std::env::temp_dir().join(format!("sikkatu-pours-other-{}.ifc", std::process::id()));
        let text: Vec<String> = std::fs::read_to_string(&h.1).unwrap().lines().map(change).collect();
        std::fs::write(&path, text.join("\n")).unwrap();
        let v = ask(&json!({"op": "open", "path": path}));
        House(v["data"]["session"].as_u64().unwrap_or_else(|| panic!("{v}")), path)
    };
    for ends in [",$,.DRIVEN.,$);", ",$,.FRICTION.,.PRECAST_CONCRETE.);"] {
        let of = made(&|l| if l.contains("=IFCPILE(") { l.replace(",$,$);", ends) } else { l.to_string() });
        same(&of.told(), &[("base", FEET), ("posts", POSTS), ("floor", FLOOR), ("posts", WALL)]);
        let f = of.op(json!({"op": "formwork"}));
        assert_eq!((&f["area"], &f["count"]), (&base["area"], &json!(base["count"].as_u64().unwrap() - 6)));
        assert_eq!((&f["no_material"], &of.pours()["no_material"]), (&json!([]), &json!([])));
    }
    let cast = made(&|l| if l.contains("=IFCPILE(") { l.replace(",$,$);", ",$,.DRIVEN.,.CAST_IN_PLACE.);") } else { l.to_string() });
    assert_eq!(cast.told()[0], ("piles".to_string(), h.told()[0].1));
    drop(cast);
    // ---- a beam that has lost its material
    let id = std::fs::read_to_string(&h.1).unwrap().lines().find(|l| l.contains(beam.as_str().unwrap())).and_then(|l| l.split('=').next().map(str::to_string)).unwrap();
    let lost = made(&|l| if l.contains("=IFCRELASSOCIATESMATERIAL(") { l.replace(&format!("{id},"), "").replace(&format!(",{id})"), ")") } else { l.to_string() });
    assert_eq!(lost.pours()["no_material"], json!([{"kind": "beam", "count": 1, "guids": [beam]}]));
    assert_eq!(lost.op(json!({"op": "formwork"}))["no_material"], lost.pours()["no_material"]);
}

#[test]
fn a_joint_stands_only_where_the_code_has_it() {
    let _turn = turn();
    let h = House::small("code");
    let s = h.guid("S1");
    let e = h.refused(&s, "add_joint", json!({"at": [1.0, 2.5], "exact": true}));
    assert_eq!((&e["reason"], &e["fix"][0]["params"]["at"]), (&json!("joint_in_beam"), &json!([2.07, 2.5])), "{e}");
    near(&e["details"]["from"], 5.6 / 3.0, "from where");
    let e = h.refused(&s, "add_joint", json!({"at": [3.0, 0.1], "turn": true, "exact": true}));
    assert_eq!((&e["fix"][0]["params"]["turn"], &e["fix"][0]["params"]["at"][0]), (&json!(true), &json!(3.0)), "the advice is for the way that was asked for: {e}");
    // the other way: between the beams along it, in the middle third of those across it
    let turned = h.joint("S1", json!({"at": [3.0, 0.1], "turn": true}));
    assert_eq!((&turned["normal"], &turned["cuts"]), (&json!([0.0, 1.0]), &json!(5)), "{turned}");
    let y = turned["at"][1].as_f64().unwrap();
    assert!((0.15 + 4.7 / 3.0 - 0.06..5.0 - 0.15 - 4.7 / 3.0 + 0.06).contains(&y), "{y}");
    h.joint("S1", json!({"at": [3.0, 2.5]}));
    // four quarters of the floor, for the two joints cross
    assert_eq!(h.told().iter().filter(|t| t.0.starts_with("floor")).count(), 4);
    assert_eq!(h.refused(&s, "add_joint", json!({"at": [3.5, 2.5], "exact": true}))["reason"], "joint_near_joint");
    for (name, why) in [("K1", "joint_by_itself"), ("P1", "joint_by_itself"), ("F1", "joint_by_itself")] {
        assert_eq!(h.refused(&h.guid(name), "add_joint", json!({"at": [0.0, 0.0]}))["reason"], why, "{name}");
    }
    assert_eq!(h.refused(&turned["guid"], "move", json!({"dx": 0.5}))["reason"], "joint_stays");
    assert_eq!(h.refused(&s, "swap_joint", json!({}))["reason"], "not_a_joint");
    // a flat slab on columns: along its shorter side alone, and there anywhere
    let flat = House::of("flat", vec![("IFCSLAB", "S", [0.0, 0.0, 3.0], [8.0, 5.0, 3.2]), ("IFCCOLUMN", "K", [3.8, 2.3, 0.0], [4.2, 2.7, 3.0])], None);
    let j = flat.joint("S", json!({"at": [4.0, 2.5], "exact": true}));
    assert_eq!((&j["at"][0], &j["moved"]), (&json!(4.0), &Value::Null));
    assert_eq!(flat.refused(&flat.guid("S"), "add_joint", json!({"at": [4.0, 2.5], "turn": true}))["reason"], "joint_long_side");
    assert_eq!(flat.refused(&flat.guid("S"), "add_joint", json!({"at": [8.1, 2.5], "exact": true}))["reason"], "joint_beside");
}

#[test]
fn bars_are_lapped_at_a_joint_and_whole_again_without_it() {
    let _turn = turn();
    let h = House::of("laps", vec![("IFCSLAB", "S", [0.0, 0.0, 3.0], [8.0, 5.0, 3.2]), ("IFCCOLUMN", "K1", [0.0, 0.0, 0.0], [0.4, 0.4, 3.0]), ("IFCCOLUMN", "K2", [7.6, 4.6, 0.0], [8.0, 5.0, 3.0])], Some(([3.5, 2.0, 2.9], [4.9, 3.0, 3.3])));
    h.edit(&h.guid("S"), "lay_rebar", json!({"rule": {"bottom": {"d_mm": 12, "step_mm": 150}, "top": {"d_mm": 12, "step_mm": 150}}}));
    let steel = |h: &House| { let v = h.op(json!({"op": "rebar_schedule"})); (v["totals"]["count"].clone(), v["totals"]["mass"].clone(), v["count"].clone()) };
    let clean = |h: &House| assert_eq!(h.op(json!({"op": "rebar_check", "norm": "sp63"}))["counts"], json!({}));
    let before = steel(&h);
    clean(&h);
    let r = h.edit(&h.guid("S"), "add_joint", json!({"at": [4.2, 2.5]}));
    assert!(r["rebar"]["created"].as_u64().unwrap() > 40 && r["rebar"]["stuck"] == 0, "{}", r["rebar"]);
    // no lap is short, none is where others are, nothing lies in another's way
    clean(&h);
    let v = h.pours();
    let j = &v["joints"][0];
    // both nets, 31 lines of them without those that end at the opening, and what lies beside that
    assert!((48..80).contains(&j["bars"].as_u64().unwrap()), "{j}");
    let out = j["stand_out"].as_f64().unwrap();
    assert!((1.0..2.0).contains(&out), "every second bar stands out by 2.3 laps: {out}");
    h.edit(&j["guid"], "swap_joint", json!({}));
    clean(&h);
    h.edit(&j["guid"], "delete", json!({}));
    assert_eq!(steel(&h), before, "the slab is as it was");
}

#[test]
fn walls_in_a_ring_take_two_joints() {
    let _turn = turn();
    let ring: Vec<Cast> = vec![
        ("IFCWALL", "W1", [0.0, 0.0, 0.0], [8.0, 0.2, 3.0]), ("IFCWALL", "W2", [0.0, 5.0, 0.0], [8.0, 5.2, 3.0]), ("IFCWALL", "W3", [0.0, 0.2, 0.0], [0.2, 5.0, 3.0]), ("IFCWALL", "W4", [7.8, 0.2, 0.0], [8.0, 5.0, 3.0]),
        ("IFCSLAB", "S", [-1.0, -1.0, -0.3], [9.0, 6.0, 0.0]),
    ];
    let h = House::of("ring", ring, None);
    let all = h.pours()["concrete"].clone();
    let before = h.told().len();
    h.joint("W1", json!({"at": [4.0, 0.1]}));
    let v = h.pours();
    assert_eq!((h.told().len(), &v["joints"][0]["problem"]), (before, &json!("parts_nothing")), "{v}");
    h.joint("W2", json!({"at": [3.0, 5.1]}));
    let v = h.pours();
    assert_eq!((h.told().len(), &v["joints"][0]["problem"], &v["concrete"]), (before + 1, &Value::Null, &all), "{v}");
    // the wall of 0.2 by 3.0 goes on before the joint and after it
    let walls: Vec<f64> = h.told().into_iter().filter(|t| t.0.starts_with("posts")).map(|t| t.1).collect();
    assert_eq!(walls.len(), 2);
    assert!((walls[0] - 0.6 * (4.0 + 3.0 + 4.8)).abs() < 0.0011 && (walls[1] - 0.6 * (4.0 + 5.0 + 4.8)).abs() < 0.0011, "{walls:?}");
}

#[test]
fn a_joint_goes_with_the_concrete() {
    let _turn = turn();
    let h = House::small("goes");
    let j = h.joint("S1", json!({"at": [3.0, 2.5]}));
    let cuts = |h: &House| h.op(json!({"op": "get", "guid": j["guid"]}))["property_sets"][0]["properties"].as_array().unwrap().iter().find(|p| p["name"] == "Cuts").unwrap()["value"]["value"].as_str().unwrap().split(' ').count();
    assert_eq!(cuts(&h), 3);
    // one more beam under the slab: the joint goes through it as well
    h.edit(&h.guid("B1"), "clone", json!({"dx": 0.0, "dy": 1.0, "dz": 0.0}));
    assert_eq!(cuts(&h), 4);
    // the slab that it was set in is gone: it stays in the beams
    h.edit(&h.guid("S1"), "delete", json!({}));
    assert_eq!(cuts(&h), 3);
    assert_eq!(h.pours()["joints"][0]["problem"], Value::Null);
    // the storey once more: its joint parts the copy
    let h = House::of("twice", vec![("IFCSLAB", "S1", [-0.2, -0.2, 3.0], [6.2, 5.2, 3.2]), ("IFCBEAM", "B1", [-0.2, -0.15, 2.6], [6.2, 0.15, 3.0]), ("IFCBEAM", "B2", [-0.2, 4.85, 2.6], [6.2, 5.15, 3.0]), ("IFCCOLUMN", "K1", [2.8, -0.2, 0.0], [3.2, 0.2, 2.6]), ("IFCCOLUMN", "K2", [2.8, 4.8, 0.0], [3.2, 5.2, 2.6])], None);
    h.joint("S1", json!({"at": [1.5, 2.5]}));
    let storey = h.op(json!({"op": "find", "selector": "IfcBuildingStorey"}))["items"][0]["guid"].clone();
    h.edit(&storey, "duplicate_storey", json!({"height": 20.0}));
    let v = h.pours();
    assert_eq!(v["joints"].as_array().unwrap().iter().map(|j| (j["cuts"].as_array().unwrap().len(), j["problem"].clone())).collect::<Vec<_>>(), vec![(3, Value::Null); 2]);
}

#[test]
fn other_programs_get_the_pours_as_groups() {
    let _turn = turn();
    let h = House::small("groups");
    let j = h.joint("S1", json!({"at": [3.0, 2.5]}));
    assert_eq!(h.pours()["written"], Value::Null);
    let write = || h.op(json!({"op": "edit", "action": "write_pours"}))["pours"].as_u64().unwrap();
    assert_eq!((write(), write()), (6, 6));
    assert_eq!(h.pours()["written"], json!({"count": 6, "same": true}));
    assert_eq!(h.op(json!({"op": "find", "selector": "IfcGroup"}))["items"].as_array().unwrap().len(), 6, "those of the first time are gone");
    h.edit(&j["guid"], "delete", json!({}));
    assert_eq!(h.pours()["written"], json!({"count": 6, "same": false}));
    // the colours of the screen say the same: an element that is poured in two goes has a row of its own
    let h = House::small("colours");
    h.joint("S1", json!({"at": [3.0, 2.5]}));
    let v = h.op(json!({"op": "paint", "color_by": "pour"}));
    let rows: Vec<(String, u64)> = v["legend"].as_array().unwrap().iter().filter(|r| r["none"] != true).map(|r| (r["label"].as_str().unwrap().into(), r["count"].as_u64().unwrap())).collect();
    let want = [("1", 6), ("2", 6), ("3", 6), ("4", 1), ("4 + 5", 3), ("5", 5), ("6", 1), ("joint", 1)];
    assert_eq!(rows, want.map(|(l, n)| (l.to_string(), n)));
}

#[test]
fn a_joint_is_on_the_formwork_drawing_with_its_pours() {
    let _turn = turn();
    let h = House::small("sheet");
    h.joint("S1", json!({"at": [3.0, 2.5]}));
    for (lang, joint, first, table) in [("ru", "Рабочий шов 1", "Захватка 4", "Захватки"), ("en", "Construction joint 1", "Pour 4", "Pours"), ("zh", "施工缝 1", "第 4 次浇筑", "浇筑分段"), ("es", "Junta de colado 1", "Colado 4", "Colados"), ("th", "รอยต่อก่อสร้าง 1", "การเทครั้งที่ 4", "การเทคอนกรีต")] {
        let r = h.op(json!({"op": "sheet_set", "what": ["formwork"], "lang": lang, "stamp": {"code": "1-2", "object": "House", "building": "House", "organisation": "Studio", "people": []}}));
        let texts: Vec<Vec<&str>> = r["sheets"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap().lines().map(str::trim).collect()).collect();
        let with: Vec<bool> = texts.iter().map(|t| t.contains(&joint)).collect();
        assert_eq!(with.iter().filter(|w| **w).count(), 1, "{lang}: on the drawing of its floor alone: {with:?}");
        let t = &texts[with.iter().position(|w| *w).unwrap()];
        assert!(t.contains(&first) && t.contains(&table), "{lang}");
        let concrete = format!("{:.2}", (3.2 * 5.4 - 1.5 * 2.0) * 0.2 + 2.0 * 3.2 * 0.12 + 4.6 * 0.12);
        assert!(t.contains(&(if lang == "ru" { concrete.replace('.', ",") } else { concrete.clone() }).as_str()), "{lang}: {concrete}");
    }
}
