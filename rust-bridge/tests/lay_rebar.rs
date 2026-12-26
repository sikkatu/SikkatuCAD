// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Bars that are laid by a rule, and laid again when their concrete changes (ZhB-5). What was laid is judged by `rebar_check`,
// which reads the bars out of the model and knows nothing of how they came there.
#[path = "rebar_frame/mod.rs"]
mod rebar_frame;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use cadbridge::api_global::call;
use rebar_frame::{Frame, P};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());

struct Desk {
    _one: MutexGuard<'static, ()>,
    dir: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn desk() -> Desk {
    let one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("sikkatu-lay-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    ok(json!({"op": "close_all"}));
    Desk { _one: one, dir }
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

struct House<'d> {
    desk: &'d Desk,
    s: u64,
}

impl Desk {
    fn open(&self, text: &str) -> House<'_> {
        let path = self.dir.join("house.ifc");
        std::fs::write(&path, text).unwrap();
        House { desk: self, s: ok(json!({"op": "open", "path": path}))["session"].as_u64().unwrap() }
    }
}

/// A bar as the model has it: its name, its length, where it lies.
#[derive(Clone, Debug, PartialEq)]
struct Bar {
    name: String,
    lo: [f64; 3],
    hi: [f64; 3],
}

impl Bar {
    /// What it is in the cage goes by its number.
    fn number(&self) -> u32 {
        self.name.rsplit(".b").next().unwrap().parse().unwrap()
    }
}

impl House<'_> {
    fn op(&self, mut req: Value) -> Value {
        req["session"] = json!(self.s);
        ok(req)
    }

    fn edit(&self, target: &str, action: &str, params: Value) -> Value {
        let out = self.op(json!({"op": "edit", "target": target, "action": action, "params": params, "allow_empty": true}));
        // an edit that changes nothing is not looked over again
        assert!(out["validate"].is_null() || out["validate"]["new_errors"] == 0, "{action}: {}", out["validate"]);
        out
    }

    fn lay(&self, target: &str, params: Value) -> Value {
        let out = self.edit(target, "lay_rebar", params);
        let r = if out["rebar"].is_object() { out["rebar"].clone() } else { out["results"][0]["rebar"].clone() };
        assert!(r.is_object(), "{out}");
        assert_eq!(r["stuck"], 0, "{r}");
        r
    }

    fn refused(&self, target: &str, params: Value) -> String {
        let v = ask(&json!({"op": "edit", "session": self.s, "target": target, "action": "lay_rebar", "params": params}));
        assert_eq!(v["ok"], false, "{v}");
        v["error"]["reason"].as_str().unwrap_or_else(|| panic!("{v}")).to_string()
    }

    fn named(&self, name: &str) -> String {
        let v = self.op(json!({"op": "find", "selector": "IfcElement", "limit": 5000}));
        let all = v["items"].as_array().unwrap();
        all.iter().find(|e| e["name"] == name).unwrap_or_else(|| panic!("no {name}"))["guid"].as_str().unwrap().to_string()
    }

    /// All bars by their GlobalId.
    fn bars(&self) -> BTreeMap<String, Bar> {
        let v = self.op(json!({"op": "find", "selector": "IfcReinforcingBar", "limit": 5000}));
        let mut out = BTreeMap::new();
        for e in v["items"].as_array().unwrap() {
            let g = e["guid"].as_str().unwrap();
            let b = self.op(json!({"op": "bbox", "guid": g}))["bbox"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
            out.insert(g.to_string(), Bar { name: e["name"].as_str().unwrap().to_string(), lo: [b[0], b[1], b[2]], hi: [b[3], b[4], b[5]] });
        }
        out
    }

    /// What the check finds, by the code of Russia.
    fn clean(&self) {
        let v = self.op(json!({"op": "rebar_check", "norm": "sp63"}));
        assert_eq!(v["counts"], json!({}), "{}", v["findings"]);
        assert!(v["checked"]["bars"].as_u64().unwrap() > 0);
    }

    fn bytes(&self) -> Vec<u8> {
        let path = self.desk.dir.join("out.ifc");
        self.op(json!({"op": "save", "path": path}));
        std::fs::read(&path).unwrap()
    }
}

fn cast(list: &[(&'static str, &'static str, P, P)]) -> Frame {
    Frame { cast: list.to_vec(), bars: Vec::new(), opening: None, pipe: None, steel: "A500C" }
}

/// Two storeys of a small frame: footings, columns, beams both ways, two slabs side by side, a wall.
fn house() -> Frame {
    let mut c: Vec<(&'static str, &'static str, P, P)> = Vec::new();
    let names = [["K1", "K2", "K3"], ["K4", "K5", "K6"], ["K7", "K8", "K9"], ["K10", "K11", "K12"]];
    let feet = ["F1", "F2", "F3", "F4", "F5", "F6"];
    for (j, y) in [0.0, 5.0].into_iter().enumerate() {
        for (i, x) in [0.0, 6.0, 12.0].into_iter().enumerate() {
            c.push(("IFCFOOTING", feet[3 * j + i], [x - 0.8, y - 0.8, -1.0], [x + 0.8, y + 0.8, -0.4]));
            c.push(("IFCCOLUMN", names[j][i], [x - 0.2, y - 0.2, -0.4], [x + 0.2, y + 0.2, 3.0]));
            c.push(("IFCCOLUMN", names[2 + j][i], [x - 0.2, y - 0.2, 3.2], [x + 0.2, y + 0.2, 6.0]));
        }
    }
    for (n, y) in [("B1", 0.0), ("B3", 5.0)] {
        c.push(("IFCBEAM", n, [-0.2, y - 0.15, 2.6], [6.0, y + 0.15, 3.0]));
        c.push(("IFCBEAM", if n == "B1" { "B2" } else { "B4" }, [6.0, y - 0.15, 2.6], [12.2, y + 0.15, 3.0]));
    }
    for (n, x) in [("B5", 0.0), ("B6", 6.0), ("B7", 12.0)] {
        c.push(("IFCBEAM", n, [x - 0.15, 0.2, 2.6], [x + 0.15, 4.8, 3.0]));
    }
    c.push(("IFCSLAB", "S1", [-0.2, -0.2, 3.0], [6.0, 5.2, 3.2]));
    c.push(("IFCSLAB", "S2", [6.0, -0.2, 3.0], [12.2, 5.2, 3.2]));
    c.push(("IFCWALL", "W1", [7.0, 2.0, 3.2], [11.0, 2.2, 6.0]));
    cast(&c)
}

fn within(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.6e-3
}

#[test]
fn a_slab_with_an_opening_is_laid_at_one_touch() {
    let d = desk();
    let mut f = cast(&[("IFCSLAB", "S", [0.0, 0.0, 3.0], [8.0, 10.0, 3.2])]);
    f.opening = Some(([3.0, 4.0, 2.9], [4.0, 5.0, 3.3]));
    let h = d.open(&f.ifc());
    let s = h.named("S");
    let q = h.op(json!({"op": "rebar_rule", "guid": s}));
    assert_eq!((q["kind"].as_str(), q["laid"].as_bool(), q["bars"]["laid"].as_u64()), (Some("slab"), Some(false), Some(0)));
    assert_eq!(q["least_by"]["clause"], "10.3.6");
    let empty = h.bytes();
    let r = h.lay(&s, json!({"rule": {"bottom": {"d_mm": 12}, "top": {"d_mm": 12}}}));
    assert_eq!(r["amounts"][0], json!({"what": "bottom", "now": 5.65, "unit": "cm2/m"}));
    h.clean();
    let bars = h.bars();
    assert_eq!(bars.len() as u64, r["laid"].as_u64().unwrap());
    // no bar goes through the opening, none comes nearer to a side than 25 mm or out of the slab
    for b in bars.values() {
        let through = b.lo[0] < 3.99 && b.hi[0] > 3.01 && b.lo[1] < 4.99 && b.hi[1] > 4.01;
        assert!(!through && b.lo[0] > 0.024 && b.hi[0] < 7.976 && b.lo[1] > 0.024 && b.hi[1] < 9.976 && b.lo[2] > 3.024 && b.hi[2] < 3.176, "{b:?}");
    }
    // eleven rows of the lower net along X are cut by it, and beside it there are more bars, two at least on every side
    assert!(bars.values().filter(|b| (40_001..50_000).contains(&b.number())).count() >= 16);
    assert!(bars.values().filter(|b| b.number() > 50_000).count() > 150);
    // the same once more changes nothing at all
    let laid = h.bytes();
    let again = h.lay(&s, json!({}));
    assert_eq!((again["kept"].as_u64(), again["created"].as_u64(), again["changed"].as_u64(), again["deleted"].as_u64()), (r["laid"].as_u64(), Some(0), Some(0), Some(0)), "{again}");
    assert!(h.bytes() == laid);
    h.op(json!({"op": "undo"}));
    assert!(h.bytes() == empty, "one undo takes all of it back");
}

#[test]
fn a_frame_is_laid_part_by_part_and_nothing_is_in_the_way() {
    let d = desk();
    let h = d.open(&house().ifc());
    // K2 takes the numbers of K1 when K1 is laid by some of its own
    let k = h.named("K2");
    assert!(h.op(json!({"op": "rebar_rule", "guid": k}))["like"].is_null());
    h.lay(&h.named("K1"), json!({"rule": {"bars": {"d_mm": 16}}}));
    let q = h.op(json!({"op": "rebar_rule", "guid": k}));
    assert_eq!((q["like"]["name"].as_str(), q["like"]["rule"]["bars"]["d_mm"].as_f64(), q["rule"]["bars"]["d_mm"].as_f64(), q["alike"].as_u64()), (Some("K1"), Some(16.0), Some(12.0), Some(11)));
    h.op(json!({"op": "undo"}));
    for (name, elements) in [("F1", 6), ("K1", 6), ("S1", 2), ("B1", 4), ("B5", 3), ("W1", 1), ("K7", 6)] {
        let g = h.named(name);
        if h.op(json!({"op": "rebar_rule", "guid": g}))["laid"] == true {
            continue;
        }
        let r = h.lay(&g, json!({"all": true}));
        assert!(r["elements"].as_u64().unwrap() >= elements, "{name}: {r}");
        h.clean();
    }
    let bars = h.bars();
    // the bars of a column stand on the net of its footing and go past the floor beside those of the next one
    let up: Vec<&Bar> = bars.values().filter(|b| b.name == "K1.b1").collect();
    assert!(up[0].lo[2] > -0.96 && up[0].lo[2] < -0.9 && up[0].hi[2] > 3.6, "{up:?}");
    // the two beams are one line: a bar of 11.7 m goes over the middle column
    assert!(bars.values().any(|b| b.name.starts_with("B") && b.lo[0] < 5.0 && b.hi[0] > 7.0 && b.hi[1] - b.lo[1] < 0.02), "no bar over the support");
    // the slabs are poured at once
    assert!(bars.values().any(|b| b.name.starts_with('S') && b.lo[0] < 5.0 && b.hi[0] > 7.0));

    // a column of the upper storey moves: the one under it ends under the floor now, and what the two meet goes aside
    let before = h.bytes();
    let was = h.bars();
    let out = h.edit(&h.named("K8"), "move", json!({"dx": 0.3}));
    assert!(out["rebar"]["laid"].as_u64().unwrap() > 0, "{out}");
    let v = h.op(json!({"op": "rebar_check", "codes": ["joint", "opening", "outside", "loose", "cover"]}));
    assert_eq!(v["counts"], json!({}), "{}", v["findings"]);
    let now = h.bars();
    let top = |bars: &BTreeMap<String, Bar>| bars.values().find(|b| b.name == "K2.b1").unwrap().hi[2];
    assert!(top(&was) > 3.6 && top(&now) < 3.2, "{} {}", top(&was), top(&now));
    // the one under it follows
    h.edit(&h.named("K2"), "move", json!({"dx": 0.3}));
    h.clean();
    let now = h.bars();
    assert!(within(top(&was), top(&now)));
    let left = |bars: &BTreeMap<String, Bar>| bars.values().filter(|b| b.name.starts_with("K8.")).map(|b| b.lo[0]).fold(f64::INFINITY, f64::min);
    assert!((left(&now) - left(&was) - 0.3).abs() < 0.02, "{} {}", left(&was), left(&now));
    // most bars are what they were, by their GlobalId
    let kept = was.keys().filter(|g| now.contains_key(*g)).count();
    assert!(kept * 100 >= was.len() * 97, "{kept} of {}", was.len());
    h.op(json!({"op": "undo"}));
    h.op(json!({"op": "undo"}));
    assert!(h.bytes() == before);
}

/// What the bars were laid by is remembered: when a neighbour goes, or comes once more, they are laid for what is there.
#[test]
fn a_neighbour_that_goes_or_comes_is_noticed() {
    let d = desk();
    let h = d.open(&house().ifc());
    for name in ["F1", "K1", "S1", "B1", "B5"] {
        h.lay(&h.named(name), json!({"all": true}));
    }
    h.clean();
    let before = h.bytes();
    let long = |h: &House| h.bars().values().filter(|b| b.name.starts_with('S') && b.lo[0] < 5.0 && b.hi[0] > 7.0).count();
    assert!(long(&h) > 0);
    // the other half of the floor goes: no bar looks out of what is left
    h.edit(&h.named("S2"), "delete", json!({}));
    h.clean();
    assert_eq!(long(&h), 0);
    h.op(json!({"op": "undo"}));
    assert!(h.bytes() == before);
    // the columns of the upper storey go: those under them end under the floor
    let top = |h: &House| h.bars().values().filter(|b| b.name.starts_with("K1.")).map(|b| b.hi[2]).fold(0.0, f64::max);
    assert!(top(&h) > 3.6);
    h.edit(&h.named("K7"), "delete", json!({}));
    h.clean();
    assert!(top(&h) < 3.2);
    h.op(json!({"op": "undo"}));
    // a column once more: its copy has no footing and nothing over it, and its bars are laid for that
    let n = h.bars().len();
    let made = h.edit(&h.named("K4"), "clone", json!({"dx": 0.0, "dy": 4.0}));
    assert!(made["rebar"]["laid"].as_u64().unwrap() > 0, "{made}");
    assert!(h.bars().len() > n);
    let v = h.op(json!({"op": "rebar_check", "codes": ["joint", "outside"]}));
    assert_eq!(v["counts"], json!({}), "{}", v["findings"]);
}

#[test]
fn bars_follow_the_concrete_and_keep_their_names() {
    let d = desk();
    let h = d.open(&cast(&[("IFCSLAB", "S", [0.0, 0.0, 3.0], [6.0, 5.0, 3.2])]).ifc());
    let s = h.named("S");
    h.lay(&s, json!({}));
    let was = h.bars();
    let before = h.bytes();
    // thicker by 20 mm, its lower face goes down
    let out = h.edit(&s, "resize", json!({"thickness": 0.22}));
    assert!(out["rebar"].is_object(), "{out}");
    h.clean();
    let now = h.bars();
    assert_eq!(was.keys().collect::<Vec<_>>(), now.keys().collect::<Vec<_>>(), "the same bars");
    let low = |b: &BTreeMap<String, Bar>| b.values().map(|x| x.lo[2]).fold(f64::INFINITY, f64::min);
    assert!(within(low(&was) - low(&now), 0.02));
    h.op(json!({"op": "undo"}));
    assert!(h.bytes() == before, "undo gives the same bytes");
    // an opening is gone round, and when it is taken out the net closes
    h.edit(&s, "add_opening", json!({"center": [3.0, 2.5], "width": 1.0, "length": 1.0}));
    h.clean();
    assert!(h.bars().values().any(|b| (40_001..50_000).contains(&b.number())));
    let hole = h.op(json!({"op": "element_sizes", "guid": s}))["openings"][0]["guid"].as_str().unwrap().to_string();
    h.edit(&hole, "delete", json!({}));
    h.clean();
    assert_eq!(h.bars().len(), was.len());
    assert!(!h.bars().values().any(|b| (40_001..50_000).contains(&b.number())));
}

/// The standard lets a representation of a shape belong to one product, though the bars of a type look alike.
#[test]
fn every_bar_has_a_representation_of_its_own() {
    let _one = desk();
    let path = std::env::temp_dir().join(format!("sikkatu-own-shape-{}.ifc", std::process::id()));
    let out = path.with_extension("out.ifc");
    std::fs::write(&path, cast(&[("IFCSLAB", "S", [0.0, 0.0, 3.0], [4.0, 3.0, 3.2])]).ifc()).unwrap();
    let s = ok(json!({"op": "open", "path": path}))["session"].as_u64().unwrap();
    let g = ok(json!({"op": "find", "session": s, "selector": "IfcSlab"}))["items"][0]["guid"].clone();
    ok(json!({"op": "edit", "session": s, "target": g, "action": "lay_rebar", "params": {}}));
    ok(json!({"op": "save", "session": s, "path": out}));
    ok(json!({"op": "close", "session": s}));
    let text = std::fs::read_to_string(&out).unwrap();
    let _ = (std::fs::remove_file(&path), std::fs::remove_file(&out));
    let shapes: Vec<&str> = text.lines().filter_map(|l| l.split_once("IFCPRODUCTDEFINITIONSHAPE($,$,")).map(|l| l.1).collect();
    let bars = text.lines().filter(|l| l.contains("=IFCREINFORCINGBAR(")).count();
    let own: std::collections::BTreeSet<&&str> = shapes.iter().collect();
    assert!(bars > 40 && shapes.len() > bars, "{bars} bars, {} shapes", shapes.len());
    assert_eq!(own.len(), shapes.len(), "two products show one representation");
}

#[test]
fn a_small_hole_cuts_no_bar() {
    let d = desk();
    let h = d.open(&cast(&[("IFCSLAB", "S", [0.0, 0.0, 3.0], [6.0, 5.0, 3.2])]).ifc());
    let s = h.named("S");
    h.lay(&s, json!({"rule": {"edges": false}}));
    let was = h.bars();
    h.edit(&s, "add_opening", json!({"center": [3.03, 2.5], "diameter": 0.15}));
    h.clean();
    let now = h.bars();
    assert_eq!(was.len(), now.len());
    let long = |b: &Bar| (b.hi[0] - b.lo[0]).max(b.hi[1] - b.lo[1]);
    assert!(now.values().all(|b| long(b) > 4.9), "a bar goes past it whole");
    assert!(was.iter().any(|(g, b)| now[g] != *b), "some went aside");
}

#[test]
fn what_a_person_did_stays() {
    let d = desk();
    let h = d.open(&cast(&[("IFCSLAB", "S", [0.0, 0.0, 3.0], [6.0, 5.0, 3.2])]).ifc());
    let s = h.named("S");
    h.lay(&s, json!({}));
    let bars = h.bars();
    let of = |n: &str| bars.iter().find(|b| b.1.name == n).unwrap().0.clone();
    let (moved, gone) = (of("S.b5"), of("S.b9"));
    assert_eq!(h.op(json!({"op": "rebar", "guid": moved}))["frozen"], false);
    h.edit(&moved, "move", json!({"dy": 0.04}));
    assert_eq!(h.op(json!({"op": "rebar", "guid": moved}))["frozen"], true);
    h.edit(&gone, "delete", json!({}));
    let at = h.bars()[&moved].clone();
    // the slab gets another step: the bar that was moved is where it was put, and no other lies in its place; the one that was
    // taken out does not come back
    let r = h.lay(&s, json!({"rule": {"top": {"step_mm": 150}}}));
    assert_eq!(r["frozen"], 1, "{r}");
    let now = h.bars();
    assert_eq!(now[&moved], Bar { name: at.name.clone(), ..at });
    let low = |b: &Bar| b.number() < 10_000;
    assert_eq!(now.values().filter(|b| low(b)).count(), bars.values().filter(|b| low(b)).count() - 1);
    assert_eq!(h.op(json!({"op": "rebar_check", "codes": ["joint", "outside"]}))["counts"], json!({}));
    // given back to the program it lies by the rule again
    h.edit(&moved, "freeze_rebar", json!({"on": false}));
    assert_eq!(h.bars()[&moved].lo[1], bars[&moved].lo[1]);
    let q = h.op(json!({"op": "rebar_rule", "guid": s}));
    assert_eq!((q["laid"].as_bool(), q["bars"]["frozen"].as_u64(), q["rule"]["top"]["step_mm"].as_f64()), (Some(true), Some(0), Some(150.0)));
    // and all of it goes at once
    h.edit(&s, "lay_rebar", json!({"remove": true}));
    assert!(h.bars().is_empty());
    assert_eq!(h.op(json!({"op": "rebar_rule", "guid": s}))["laid"], false);
}

#[test]
fn less_steel_than_before_is_said() {
    let d = desk();
    let h = d.open(&cast(&[("IFCSLAB", "S", [0.0, 0.0, 3.0], [6.0, 5.0, 3.2])]).ifc());
    let s = h.named("S");
    h.lay(&s, json!({"rule": {"bottom": {"d_mm": 12, "step_mm": 200}}}));
    let out = h.op(json!({"op": "edit", "target": s, "action": "lay_rebar", "params": {"rule": {"bottom": {"step_mm": 300}}}, "dry_run": true}));
    assert_eq!(out["rebar"]["amounts"][0], json!({"what": "bottom", "was": 5.65, "now": 3.77, "unit": "cm2/m", "weaker": true}), "{out}");
    assert!(out["rebar"]["amounts"][1].get("weaker").is_none());
    assert_eq!(out["rebar"]["strength"], "not_checked");
}

#[test]
fn bars_of_others_are_asked_about() {
    let d = desk();
    let h = d.open(&rebar_frame::frame().ifc());
    let s = h.named("Slab");
    assert_eq!(h.refused(&s, json!({})), "bars_there");
    let q = h.op(json!({"op": "rebar_rule", "guid": s}));
    assert_eq!((q["bars"]["others"].as_u64(), q["bars"]["laid"].as_u64()), (Some(94), Some(0)));
    let r = h.edit(&s, "lay_rebar", json!({"replace": true}))["rebar"].clone();
    assert_eq!(r["deleted"], 94, "{r}");
    let q = h.op(json!({"op": "rebar_rule", "guid": s}));
    assert_eq!((q["bars"]["others"].as_u64(), q["bars"]["laid"].as_u64()), (Some(0), r["laid"].as_u64()));
}

#[test]
fn what_cannot_be_laid_is_refused_with_its_reason() {
    let d = desk();
    let mut f = cast(&[("IFCSLAB", "S", [0.0, 0.0, 3.0], [6.0, 5.0, 3.2]), ("IFCPILE", "P", [0.0, 0.0, -5.0], [0.3, 0.3, 0.0]), ("IFCBEAM", "B", [0.0, 0.0, 2.6], [6.0, 0.15, 3.0]), ("IFCCOLUMN", "K", [0.0, 0.0, 0.0], [0.3, 0.3, 3.0])]);
    f.cast.push(("IFCDOOR", "D", [1.0, 1.0, 0.0], [2.0, 1.1, 2.0]));
    let text = f.ifc();
    let h = d.open(&text);
    let (s, k) = (h.named("S"), h.named("K"));
    assert_eq!(h.refused(&h.named("P"), json!({})), "kind_not_laid");
    assert_eq!(h.refused(&s, json!({"rule": {"bottom": {"dia": 12}}})), "rule_field");
    assert_eq!(h.refused(&s, json!({"rule": {"bottom": {"d_mm": 120}}})), "rule_value");
    assert_eq!(h.refused(&s, json!({"rule": {"under_mm": 90, "over_mm": 90}})), "bars_too_thick");
    assert_eq!(h.refused(&k, json!({"rule": {"bars": {"n": 16, "d_mm": 25}}})), "bars_do_not_fit");
    assert_eq!(h.refused(&h.named("B"), json!({"rule": {"top": {"n": 5}}})), "bars_do_not_fit");
    // bricks are not concrete, and a house of SIKKATU has its own bars
    let h = d.open(&text.replace("Concrete B25", "Brick"));
    assert_eq!(h.refused(&h.named("S"), json!({})), "not_of_concrete");
    let n = text.matches("\n#").count();
    let slab = text.lines().find(|l| l.contains("=IFCSLAB(")).unwrap().split('=').next().unwrap().to_string();
    let mark = format!("#{}=IFCPROPERTYSINGLEVALUE('id',$,IFCIDENTIFIER('slb-1'),$);\n#{}=IFCPROPERTYSET('9000000000000000000001',$,'SKT_Element',$,(#{}));\n#{}=IFCRELDEFINESBYPROPERTIES('9000000000000000000002',$,$,$,({slab}),#{});\nENDSEC;\nEND-ISO", n + 1, n + 2, n + 1, n + 3, n + 2);
    let h = d.open(&text.replace("ENDSEC;\nEND-ISO", &mark));
    assert_eq!(h.refused(&h.named("S"), json!({})), "sikkatu_lays");
    assert_eq!(h.op(json!({"op": "rebar_rule", "guid": h.named("S")}))["no_rule"]["reason"], "sikkatu_lays");
}

/// The older edition has no types of bars and draws bends another way.
#[test]
fn a_model_of_the_older_edition_is_laid_too() {
    let d = desk();
    let text = cast(&[("IFCSLAB", "S", [-0.2, -0.2, 3.0], [6.0, 5.0, 3.2]), ("IFCCOLUMN", "K", [0.0, 0.0, 0.0], [0.4, 0.4, 3.0])]).ifc();
    let owner = "#9001=IFCPERSON($,'P',$,$,$,$,$,$);\n#9002=IFCORGANIZATION($,'O',$,$,$);\n#9003=IFCPERSONANDORGANIZATION(#9001,#9002,$);\n#9004=IFCAPPLICATION(#9002,'1','A','A');\n#9005=IFCOWNERHISTORY(#9003,#9004,$,.ADDED.,$,$,$,0);\nENDSEC;\nEND-ISO";
    let old: String = text
        .replace("ENDSEC;\nEND-ISO", owner)
        .replace("',$,'", "',#9005,'")
        .replace("',$,$,$,", "',#9005,$,$,")
        .replace("'IFC4'", "'IFC2X3'")
        .replace("IFCMATERIAL('Concrete B25',$,$)", "IFCMATERIAL('Concrete B25')")
        .lines()
        .map(|l| if l.contains("=IFCCOLUMN(") { l.replace(",$,$);", ",$);") } else { l.to_string() } + "\n")
        .collect();
    let h = d.open(&old);
    for n in ["K", "S"] {
        h.lay(&h.named(n), json!({}));
    }
    h.clean();
    let took = h.op(json!({"op": "rebar"}));
    assert!(took["mass"].as_f64().or_else(|| took["total"]["mass"].as_f64()).is_some_and(|m| m > 100.0) || took.to_string().contains("A500C"), "{took}");
    let same = h.lay(&h.named("K"), json!({}));
    assert_eq!((same["created"].as_u64(), same["changed"].as_u64()), (Some(0), Some(0)), "{same}");
    // and it opens again
    let path = d.dir.join("out.ifc");
    h.op(json!({"op": "save", "path": path}));
    let n = h.bars().len();
    let h = d.open(&std::fs::read_to_string(&path).unwrap());
    assert_eq!(h.bars().len(), n);
    h.clean();
}

/// The heads of the piles reach into the cap by 50 mm: its net lies on them, and the column stands on the net.
#[test]
fn a_cap_lies_on_the_heads_of_its_piles() {
    let d = desk();
    let h = d.open(&cast(&[("IFCPILE", "P1", [-0.5, -0.1, -7.0], [-0.3, 0.1, -0.95]), ("IFCPILE", "P2", [0.3, -0.1, -7.0], [0.5, 0.1, -0.95]), ("IFCFOOTING", "F", [-0.65, -0.3, -1.0], [0.65, 0.3, -0.4]), ("IFCCOLUMN", "K", [-0.15, -0.15, -0.4], [0.15, 0.15, 3.0])]).ifc());
    for n in ["F", "K"] {
        h.lay(&h.named(n), json!({}));
    }
    h.clean();
    let low = |of: &str| h.bars().values().filter(|b| b.name.starts_with(of)).map(|b| b.lo[2]).fold(f64::INFINITY, f64::min);
    assert!(within(low("F."), -0.95) && low("K.") > -0.93, "{} {}", low("F."), low("K."));
}

/// Walls that are drawn through the columns and through one another in the corners, as many programs do, two storeys of them,
/// with slabs and beams: whatever is laid first, every bar finds its place.
#[test]
fn walls_that_go_through_columns_and_one_another() {
    let d = desk();
    let mut c: Vec<(&'static str, &'static str, P, P)> = Vec::new();
    let walls = [["W1", "W2", "W3", "W4"], ["W5", "W6", "W7", "W8"]];
    let beams = [["B1", "B2", "B3", "B4"], ["B5", "B6", "B7", "B8"]];
    for (s, z) in [0.0, 3.0].into_iter().enumerate() {
        for (i, (x, y)) in [(0.0, 0.0), (8.0, 0.0), (0.0, 6.0), (8.0, 6.0)].into_iter().enumerate() {
            c.push(("IFCCOLUMN", [["K1", "K2", "K3", "K4"], ["K5", "K6", "K7", "K8"]][s][i], [x - 0.15, y - 0.15, z], [x + 0.15, y + 0.15, z + 3.0]));
        }
        for (i, y) in [0.0, 6.0].into_iter().enumerate() {
            c.push(("IFCWALL", walls[s][i], [0.0, y - 0.1, z], [8.0, y + 0.1, z + 2.5]));
            c.push(("IFCBEAM", beams[s][i], [0.0, y - 0.15, z + 2.5], [8.0, y + 0.15, z + 3.0]));
        }
        for (i, x) in [0.0, 8.0].into_iter().enumerate() {
            c.push(("IFCWALL", walls[s][2 + i], [x - 0.1, 0.0, z], [x + 0.1, 6.0, z + 2.5]));
            c.push(("IFCBEAM", beams[s][2 + i], [x - 0.15, 0.0, z + 2.5], [x + 0.15, 6.0, z + 3.0]));
        }
        c.push(("IFCSLAB", ["S1", "S2"][s], [-0.1, -0.1, z + 2.8], [8.1, 6.1, z + 3.0]));
    }
    let h = d.open(&cast(&c).ifc());
    for name in ["K1", "S1", "W1", "W3", "B1", "B3"] {
        h.lay(&h.named(name), json!({"all": true}));
        h.clean();
    }
    // the upright bars in the corner are those of the column: no wall has one there
    let bars = h.bars();
    let corner = |b: &Bar| b.name.starts_with('W') && b.hi[2] - b.lo[2] > 1.0 && b.lo[0] > -0.15 && b.hi[0] < 0.15 && b.lo[1] > -0.15 && b.hi[1] < 0.15;
    assert!(!bars.values().any(corner), "{:?}", bars.values().find(|b| corner(b)));
    // laid once more nothing moves
    let laid = h.bytes();
    let r = h.lay(&h.named("W1"), json!({"all": true}));
    assert_eq!((r["kept"].as_u64(), r["created"].as_u64(), r["changed"].as_u64()), (r["laid"].as_u64(), Some(0), Some(0)), "{r}");
    assert!(h.bytes() == laid);
}

/// A round column, a thin wall with one net, a door in a wall.
#[test]
fn walls_and_round_columns_have_cages_of_their_own() {
    let d = desk();
    let mut f = cast(&[("IFCWALL", "W", [0.0, 0.0, 0.0], [5.0, 0.2, 3.0]), ("IFCWALL", "T", [0.0, 3.0, 0.0], [5.0, 3.1, 3.0]), ("IFCCOLUMN", "R", [8.0, 0.0, 0.0], [8.5, 0.5, 3.0])]);
    f.opening = Some(([2.0, -0.1, 0.0], [3.0, 0.3, 2.1]));
    let mut text = f.ifc();
    // the profile of the third body is a circle
    let line = text.lines().find(|l| l.contains("IFCRECTANGLEPROFILEDEF(.AREA.,$,$,0.500000,0.500000)")).unwrap().to_string();
    text = text.replace(&line, &line.replace("IFCRECTANGLEPROFILEDEF(.AREA.,$,$,0.500000,0.500000)", "IFCCIRCLEPROFILEDEF(.AREA.,$,$,0.250000)"));
    let h = d.open(&text);
    let q = h.op(json!({"op": "rebar_rule", "guid": h.named("R")}));
    assert_eq!((q["sizes"]["diameter"].as_f64(), q["rule"]["bars"]["n"].as_f64()), (Some(0.5), Some(6.0)), "{q}");
    for n in ["W", "T", "R"] {
        h.lay(&h.named(n), json!({}));
        h.clean();
    }
    let bars = h.bars();
    let of = |n: &str| bars.values().filter(|b| b.name.starts_with(n)).cloned().collect::<Vec<_>>();
    // no bar in the door, and two at least beside it
    assert!(of("W.").iter().all(|b| !(b.lo[0] < 2.99 && b.hi[0] > 2.01 && b.lo[2] < 2.09)), "a bar in the door");
    assert!(of("W.").iter().filter(|b| (40_001..50_000).contains(&b.number())).count() >= 8);
    // one net in the middle of a wall of 100 mm
    assert!(of("T.").iter().all(|b| b.lo[1] > 3.03 && b.hi[1] < 3.07));
    // rings go all the way round
    assert!(of("R.b10").iter().all(|b| b.hi[0] - b.lo[0] > 0.44 && b.hi[0] < 8.4755 && b.hi[1] - b.lo[1] > 0.44 && b.lo[1] > 0.0245), "{:?}", of("R.b10").first());
}
