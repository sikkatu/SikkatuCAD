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
    Frame { cast: list.to_vec(), bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE }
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

/// A floor on nine columns, 5 and 4 metres from one another, without beams.
fn on_columns() -> Frame {
    const NAMES: [&str; 9] = ["C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9"];
    let mut list: Vec<(&'static str, &'static str, P, P)> = NAMES.iter().enumerate().map(|(i, n)| {
        let (x, y) = ((i % 3) as f64 * 5.0, (i / 3) as f64 * 4.0);
        ("IFCCOLUMN", *n, [x, y, 0.0], [x + 0.4, y + 0.4, 3.0])
    }).collect();
    list.push(("IFCSLAB", "S", [0.0, 0.0, 3.0], [10.4, 8.4, 3.2]));
    cast(&list)
}

/// Where a floor hangs on columns more bars lie over them, between those of the net and in its layers.
#[test]
fn more_bars_lie_over_the_columns_of_a_flat_slab() {
    let d = desk();
    let h = d.open(&on_columns().ifc());
    let (slab, post) = (h.named("S"), h.named("C5"));
    let q = h.op(json!({"op": "rebar_rule", "guid": slab}));
    // three tenths of 4.6 m between the columns the long way
    assert_eq!((&q["columns"], &q["rule"]["columns"]), (&json!({"count": 9, "reach": 1.4}), &Value::Null));
    h.lay(&post, json!({"all": true}));
    let plain = h.lay(&slab, json!({}));
    let r = h.lay(&slab, json!({"rule": {"columns": {"d_mm": 16}}}));
    assert_eq!(r["rule"]["columns"], json!({"d_mm": 16, "step_mm": 200.0, "reach_mm": null, "with": "top"}));
    // 10 mm at 200 and 16 mm at 200
    assert_eq!(r["amounts"].as_array().unwrap().iter().find(|a| a["what"] == "columns").unwrap()["now"], 13.98);
    h.clean();
    let over = |x: f64, y: f64| -> [Vec<Bar>; 2] {
        let all: Vec<Bar> = h.bars().into_values().filter(|b| b.number() > 60_000 && [(0, x), (1, y)].iter().all(|(k, at)| ((b.lo[*k] + b.hi[*k]) / 2.0 - at).abs() < 1.8)).collect();
        [0, 1].map(|k| all.iter().filter(|b| b.hi[k] - b.lo[k] > 1.0).cloned().collect())
    };
    // over the column in the middle: 1.40 m past its faces the long way and 1.10 m the short way (three tenths of 3.6 m), a bar in
    // every gap of the net, all of them in its two layers: the cover of 25 mm is that of the thick bars
    let [long, short] = over(5.2, 4.2);
    assert!((13..=14).contains(&long.len()) && (15..=17).contains(&short.len()), "{} {}", long.len(), short.len());
    assert!(long.iter().all(|b| within(b.lo[0], 3.6) && within(b.hi[0], 6.8) && b.lo[1] > 2.89 && b.hi[1] < 5.51), "{long:?}");
    assert!(short.iter().all(|b| within(b.lo[1], 2.9) && within(b.hi[1], 5.5) && within(b.hi[2], 3.175)), "{short:?}");
    let top: Vec<Bar> = h.bars().into_values().filter(|b| (10_001..20_000).contains(&b.number())).collect();
    assert!(long.iter().all(|b| top.iter().filter(|t| t.hi[1] - t.lo[1] < 0.02).all(|t| (t.lo[1] - b.lo[1]).abs() > 0.05)));
    assert!(top.iter().all(|t| within(t.hi[2], 3.169) || within(t.hi[2], 3.159)), "the net lies on the same inner layer");

    // so far as somebody says, in every second gap, and none again
    let wide = h.lay(&slab, json!({"rule": {"columns": {"reach_mm": 1000, "step_mm": 400}}}));
    let [long, _] = over(5.2, 4.2);
    assert!(long.iter().all(|b| within(b.lo[0], 4.0) && within(b.hi[0], 6.4)) && (5..=7).contains(&long.len()), "{long:?}");
    h.clean();
    assert!(wide["deleted"].as_u64().unwrap() > 0);
    // a column that goes takes its bars with it, and the others go as far as before
    h.edit(&post, "delete", json!({}));
    assert!(h.bars().values().all(|b| b.number() <= 60_000 || b.hi[0] < 4.0 || b.lo[0] > 6.4 || b.hi[1] < 3.0 || b.lo[1] > 5.4));
    let back = h.lay(&slab, json!({"rule": {"columns": null}}));
    assert_eq!(back["laid"], plain["laid"]);
}

/// Columns that stand on a raft pull its lower net.
#[test]
fn a_raft_has_them_below() {
    let d = desk();
    let mut f = on_columns();
    f.cast.last_mut().unwrap().1 = "R";
    f.cast.last_mut().unwrap().0 = "IFCFOOTING";
    f.cast.last_mut().unwrap().2 = [0.0, 0.0, -0.5];
    f.cast.last_mut().unwrap().3 = [10.4, 8.4, 0.0];
    let h = d.open(&f.ifc());
    let raft = h.named("R");
    let r = h.lay(&raft, json!({"rule": {"columns": true}}));
    assert_eq!(r["rule"]["columns"]["with"], "bottom");
    let more: Vec<Bar> = h.bars().into_values().filter(|b| b.number() > 60_000).collect();
    assert!(more.len() > 150 && more.iter().all(|b| b.hi[2] < -0.42 && b.lo[2] > -0.4601), "{:?}", more.first());
    h.clean();
}

/// A house of another program with one stair between two floors: a landing of 1 m, eight steps of 300 by 150 and a landing of 1 m in
/// one body, 1.2 m wide, on a plate of 150 mm.
fn with_stair(thick: f64) -> String {
    let f = cast(&[("IFCSLAB", "F1", [-3.0, 0.0, -0.2], [0.0, 1.2, 0.0]), ("IFCSLAB", "F2", [4.4, 0.0, 1.0], [7.4, 1.2, 1.2]), ("IFCSTAIRFLIGHT", "LM", [0.0, 0.0, 0.0], [4.4, 1.2, 0.3])]);
    let (g, r) = (0.3, 0.15);
    let mut l: Vec<[f64; 2]> = vec![[0.0, 0.0], [1.0, 0.0]];
    for k in 0..8 {
        let (x, z) = (1.0 + f64::from(k) * g, f64::from(k) * r);
        l.extend([[x, z + r], [x + g, z + r]]);
    }
    l.last_mut().unwrap()[0] = 4.4;
    // the underside, `thick` under the inner corners and under the landings
    let down = thick * f64::hypot(g, r) / g;
    l.extend([[4.4, 1.2 - thick], [1.0 + (1.2 - thick + down) * g / r, 1.2 - thick], [1.0 + (down - thick) * g / r, -thick], [0.0, -thick]]);
    let mut more = String::new();
    for (i, p) in l.iter().enumerate() {
        more += &format!("#{}=IFCCARTESIANPOINT(({:.9},{:.9}));\n", 90_001 + i, p[0], p[1]);
    }
    let points: Vec<String> = (0..l.len()).chain([0]).map(|i| format!("#{}", 90_001 + i)).collect();
    more += &format!("#90100=IFCPOLYLINE(({}));\n#90101=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#90100);\n", points.join(","));
    more += "#90102=IFCCARTESIANPOINT((0.,1.2,0.));\n#90103=IFCDIRECTION((0.,-1.,0.));\n#90104=IFCDIRECTION((1.,0.,0.));\n#90105=IFCAXIS2PLACEMENT3D(#90102,#90103,#90104);\n#90106=IFCDIRECTION((0.,0.,1.));\n";
    more += "#90107=IFCEXTRUDEDAREASOLID(#90101,#90105,#90106,1.2);\n#90108=IFCSHAPEREPRESENTATION(#3,'Body','SweptSolid',(#90107));\n#90109=IFCPRODUCTDEFINITIONSHAPE($,$,(#90108));\n";
    let text = f.ifc();
    let mut out: Vec<String> = text.lines().map(str::to_string).collect();
    let at = out.iter().position(|x| x.contains("IFCSTAIRFLIGHT(")).unwrap();
    let head = out[at].split("(").next().unwrap().to_string();
    let id = out[at].split('\'').nth(1).unwrap().to_string();
    out[at] = format!("{head}('{id}',$,'LM',$,$,#7,#90109,$,8,7,0.15,0.3,.STRAIGHT.);");
    out.join("\n").replace("ENDSEC;\nEND-ISO", &format!("{more}ENDSEC;\nEND-ISO"))
}

#[test]
fn a_flight_with_its_landings_has_bars_that_cross_in_the_corner() {
    let d = desk();
    let h = d.open(&with_stair(0.15));
    let stair = h.named("LM");
    let q = h.op(json!({"op": "rebar_rule", "guid": stair}));
    assert_eq!((&q["kind"], &q["sizes"]), (&json!("stair"), &json!({"thickness": 0.15, "width": 1.2, "length": 4.4})), "{q}");
    assert_eq!(q["rule"], json!({"kind": "stair", "bottom": {"d_mm": 10.0, "step_mm": 150.0}, "top": {"d_mm": 10.0, "step_mm": 150.0}, "cross": {"d_mm": 8.0, "step_mm": 200.0}, "ends_pct": 25.0, "under_mm": 25.0, "over_mm": 25.0, "side_mm": 25.0, "steel": "A500C", "stock_m": 11.7}));
    for f in ["F1", "F2"] {
        h.lay(&h.named(f), json!({}));
    }
    let floors = h.bars().len();
    h.lay(&stair, json!({"rule": {"bottom": {"d_mm": 12}}}));
    h.clean();
    let all: Vec<Bar> = h.bars().into_values().filter(|b| b.name.starts_with("LM.")).collect();
    assert!(all.len() > 60 && h.bars().len() == floors + all.len());
    let main: Vec<&Bar> = all.iter().filter(|b| b.number() <= 1000).collect();
    // 1.2 m at 150 mm: nine rows, and each has two bars, for under the upper landing none is bent with the corner
    assert_eq!(main.len(), 18, "{main:?}");
    let (down, up): (Vec<&Bar>, Vec<&Bar>) = main.into_iter().partition(|b| b.lo[0] < 0.0);
    assert_eq!((down.len(), up.len()), (9, 9));
    // the one from below is tied into the lower floor and goes across the landing to its upper face, 25 mm under it
    assert!(down.iter().all(|b| b.lo[0] < -0.3 && b.hi[2] > 1.16 && b.hi[2] < 1.1757), "{down:?}");
    // that of the landing is tied into the upper floor and goes back across the plate
    assert!(up.iter().all(|b| b.hi[0] > 4.7 && b.lo[0] < 3.2 && b.hi[2] > 1.08), "{up:?}");
    // the upper ones are at both ends only, a quarter of the length, and are tied in as well
    let upper: Vec<&Bar> = all.iter().filter(|b| (1001..2000).contains(&b.number())).collect();
    assert!(!upper.is_empty() && upper.iter().all(|b| b.hi[0] < 1.105 || b.lo[0] > 3.295), "{upper:?}");
    assert!(all.iter().filter(|b| b.number() > 2000).all(|b| within(b.lo[1], 0.025) && within(b.hi[1], 1.175)));

    // whoever ties it gets the net under the steps and the landings first, then the one over it
    let site = h.op(json!({"op": "site", "guid": stair, "lang": "en"}));
    let steps: Vec<(&str, &str)> = site["steps"].as_array().unwrap().iter().map(|s| (s["what"].as_str().unwrap(), s["way"].as_str().unwrap_or(""))).collect();
    assert_eq!(steps, [("forms", ""), ("lower", "long"), ("lower", "short"), ("chairs", ""), ("upper", "short"), ("upper", "long")], "{site}");

    // all of the length, and none
    h.lay(&stair, json!({"rule": {"ends_pct": 100}}));
    h.clean();
    h.lay(&stair, json!({"rule": {"top": null}}));
    assert!(h.bars().values().all(|b| !b.name.starts_with("LM.") || !(1001..2000).contains(&b.number())));
    h.edit(&stair, "lay_rebar", json!({"remove": true}));
    assert_eq!(h.bars().len(), floors);
}

#[test]
fn a_stair_that_no_bar_fits_is_refused_with_its_reason() {
    let d = desk();
    let h = d.open(&with_stair(0.07));
    assert_eq!(h.refused(&h.named("LM"), json!({})), "bars_too_thick");
    let h = d.open(&cast(&[("IFCSTAIRFLIGHT", "LM", [0.0, 0.0, 0.0], [4.4, 1.2, 0.3])]).ifc());
    assert_eq!(h.refused(&h.named("LM"), json!({})), "stair_not_straight");
}

/// A house of one stair of our own that turns, two storeys 2.824 m apart.
fn turning<'d>(d: &'d Desk, layout: &str) -> (House<'d>, String) {
    let s = ok(json!({"op": "new_ifc", "name": "Turn", "storeys": [{"name": "Level 1", "elevation": 0.0}, {"name": "Level 2", "elevation": 2.824}]}))["session"].as_u64().unwrap();
    let h = House { desk: d, s };
    let ground = h.op(json!({"op": "storeys"}))["storeys"][0]["guid"].clone();
    let made = h.op(json!({"op": "edit", "action": "add_preset", "params": {"preset": "stair", "name": "LM", "layout": layout, "turn": "left", "start": [0, 0], "end": [5, 0], "storey": ground, "width": 1.0, "norms": "ru"}}));
    (h, made["guid"].as_str().unwrap().to_string())
}

/// Two flights with a landing between them, one cast body: the bars of both go through the landing over and under each other, the
/// code finds nothing against them, all of them are on the sheet and in the steps on site.
#[test]
fn a_stair_that_turns_over_a_landing_is_reinforced() {
    let d = desk();
    for layout in ["l", "u"] {
        let (h, stair) = turning(&d, layout);
        let q = h.op(json!({"op": "rebar_rule", "guid": stair}));
        assert_eq!((&q["kind"], &q["sizes"]["thickness"], &q["sizes"]["width"]), (&json!("stair"), &json!(0.15), &json!(1.0)), "{q}");
        for rule in [json!({}), json!({"bottom": {"d_mm": 14, "step_mm": 120}, "top": {"d_mm": 12}, "ends_pct": 100}), json!({"top": null})] {
            h.lay(&stair, json!({"rule": rule}));
            h.clean();
            let all = h.bars();
            assert!(all.len() > 45, "{layout} {rule} {}", all.len());
            // both flights have theirs, and nothing stands out of the stair: the axis ends 25 mm from a face, its slanting end cut nearer
            let b: Vec<f64> = h.op(json!({"op": "bbox", "guid": stair}))["bbox"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
            let outside: Vec<&Bar> = all.values().filter(|r| (0..3).any(|k| r.lo[k] < b[k] + 0.019 || r.hi[k] > b[k + 3] - 0.019)).collect();
            assert!(outside.is_empty(), "{layout} {rule} {b:?}: {outside:?}");
            let landing = b[2] + 7.0 * 2.824 / 15.0;
            assert!(all.values().any(|r| r.hi[2] < landing - 0.5) && all.values().any(|r| r.lo[2] > landing + 0.5));
            let site = h.op(json!({"op": "site", "guid": stair, "lang": "en"}));
            let tied: u64 = site["steps"].as_array().unwrap().iter().filter(|s| s["way"].is_string()).map(|s| s["count"].as_u64().unwrap()).sum();
            assert_eq!(tied, all.len() as u64, "{layout} {site}");
            let made = h.op(json!({"op": "sheet_set", "what": ["steel"], "lang": "ru"}));
            let text = made["sheets"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap()).collect::<String>();
            let lost: Vec<_> = all.iter().filter(|(g, _)| !text.contains(&format!("bar:{g}"))).collect();
            assert!(lost.is_empty(), "{layout} {rule}: {lost:?}");
        }
    }
}

/// A floor whose bars change pushes those of the stair that is tied into it aside: whatever is asked for stands in its rule after.
#[test]
fn a_new_step_is_laid_beside_a_stair() {
    let d = desk();
    let h = d.open(&with_stair(0.15));
    for n in ["F1", "F2", "LM"] {
        h.lay(&h.named(n), json!({}));
    }
    let floor = h.named("F2");
    let mut wrong = Vec::new();
    for rule in [json!({"bottom": {"step_mm": 100}}), json!({"bottom": {"step_mm": 150}}), json!({"top": {"step_mm": 100}}), json!({"top": {"step_mm": 125}}), json!({"bottom": {"d_mm": 12}}), json!({"top": {"d_mm": 14}, "bottom": {"d_mm": 14}})] {
        let out = h.edit(&floor, "lay_rebar", json!({"rule": rule}));
        let r = if out["rebar"].is_object() { out["rebar"].clone() } else { out["results"][0]["rebar"].clone() };
        let now = h.op(json!({"op": "rebar_rule", "guid": floor}))["rule"].clone();
        for (part, of) in rule.as_object().unwrap() {
            for (k, v) in of.as_object().unwrap() {
                if now[part][k].as_f64() != v.as_f64() {
                    wrong.push(format!("{rule}: {now}; {r}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Bars that stand out of an element on purpose are told, with the neighbour that they are tied into: they look like a mistake
/// to one who sees the stair alone.
#[test]
fn bars_that_go_on_into_a_neighbour_are_told() {
    let d = desk();
    let h = d.open(&with_stair(0.15));
    let stair = h.named("LM");
    let r = h.lay(&stair, json!({}));
    let into = r["into"].as_array().unwrap();
    assert!(!into.is_empty(), "{r}");
    let told: u64 = into.iter().map(|x| x["bars"].as_u64().unwrap()).sum();
    // the ends that are out of the box of the stair
    let b: Vec<f64> = h.op(json!({"op": "bbox", "guid": stair}))["bbox"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    let out = h.bars().values().filter(|r| (0..3).any(|k| r.lo[k] < b[k] - 1e-6 || r.hi[k] > b[k + 3] + 1e-6)).count() as u64;
    assert!(out > 0 && told >= out, "{told} told, {out} stand out: {r}");
    assert!(into.iter().all(|x| x["guid"].is_string() && x["name"].is_string() && x["reach"].as_f64().unwrap() > 0.1), "{r}");
    let (h, alone) = turning(&d, "l");
    assert_eq!(h.lay(&alone, json!({}))["into"], json!([]));
}

/// The same stair as another program writes it: one body without a face between the flights. Bar by bar it gets what ours gets.
#[test]
fn a_stair_that_turns_in_one_body_is_reinforced_as_well() {
    let d = desk();
    let h = d.open(include_str!("fixtures/stair-turns-one-body.ifc"));
    let stair = h.named("LM");
    h.lay(&stair, json!({}));
    h.clean();
    assert_eq!(h.bars().len(), 101);
    let made = h.op(json!({"op": "sheet_set", "what": ["steel"], "lang": "ru"}));
    let text = made["sheets"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap()).collect::<String>();
    assert!(h.bars().keys().all(|g| text.contains(&format!("bar:{g}"))));
}

/// Our own stair is a plate of 150 mm under its steps with a landing as thick. By hand, 15 risers of 188.27 mm and a going of 255 mm
/// (six treads, a landing of 1 m, seven treads): sides 0.58995 and 0.64995 m2 of the two flights 1 m wide with the landing in each,
/// so L 0.58995 + 0.64995 - 0.15 = 1.0899 m3 and U, whose landing is 0.1 m wider than two flights, 0.58995 + 0.64995 + 0.015 =
/// 1.2549 m3. Forms that stand: both sides of each flight, the risers, the ends, and none where one part is cast to another: L
/// 5.002 m2 and U 5.332 m2.
#[test]
fn a_stair_that_turns_is_one_piece_of_concrete() {
    let d = desk();
    for (layout, volume, side) in [("l", 1.0899, 5.002), ("u", 1.2549, 5.332)] {
        let (h, stair) = turning(&d, layout);
        // what has bars is of concrete
        h.lay(&stair, json!({}));
        let near = |v: &Value, want: f64| assert!((v.as_f64().unwrap() - want).abs() < 0.0011, "{layout}: {v}, by hand {want}");
        near(&h.op(json!({"op": "quick_report", "guid": stair}))["volume"], volume);
        let f = h.op(json!({"op": "formwork"}));
        near(&f["side"], side);
        near(&f["concrete"], volume);
    }
}

/// A slab with a bar less is not the one that was reckoned.
#[test]
fn a_bar_that_is_taken_out_or_moved_marks_its_concrete() {
    let d = desk();
    let h = d.open(&on_columns().ifc());
    let (slab, post) = (h.named("S"), h.named("C5"));
    h.lay(&slab, json!({}));
    let said = |v: bool| h.edit(&slab, "set_prop", json!({"pset": "SKT_Strength", "name": "Checked", "value": v}));
    let strength = |g: &str| h.op(json!({"op": "quick_report", "guid": g}))["strength"].clone();
    for (action, params) in [("delete", json!({})), ("move", json!({"dy": 0.05}))] {
        said(true);
        assert!(strength(&slab).is_null());
        let bar = h.bars().into_iter().find(|b| b.1.number() < 1000).unwrap().0;
        h.edit(&bar, action, params);
        assert_eq!((strength(&slab), strength(&post)), (json!("not_checked"), Value::Null), "{action}");
    }
}

/// Whatever is laid is on the sheets: every bar of the stair, and those over the columns of a slab.
#[test]
fn the_sheets_show_the_bars_of_a_stair_and_those_over_columns() {
    let d = desk();
    let h = d.open(&with_stair(0.15));
    h.lay(&h.named("LM"), json!({}));
    let made = h.op(json!({"op": "sheet_set", "what": ["steel"], "lang": "ru"}));
    let sheet = |v: &Value, from: &str| v["sheets"].as_array().unwrap().iter().find(|s| s["name"].as_str().unwrap().starts_with(from)).unwrap_or_else(|| panic!("{from}")).clone();
    let text = sheet(&made, "Лестница")["text"].as_str().unwrap().to_string();
    let all: Vec<String> = h.bars().into_keys().collect();
    assert!(all.len() > 60 && all.iter().all(|g| text.contains(&format!("bar:{g}"))));
    // the steps are dimensioned, and what the plate is made with is told
    for says in ["7×300=2100", "9×150=1350", "ЛМм1, h=150", "стержни 25"] {
        assert!(text.contains(says), "{says}");
    }

    let h = d.open(&on_columns().ifc());
    h.lay(&h.named("S"), json!({"rule": {"columns": {"d_mm": 16}}}));
    let made = h.op(json!({"op": "sheet_set", "what": ["steel"], "lang": "ru"}));
    let text = sheet(&made, "Плита Пм1. Верхняя")["text"].as_str().unwrap().to_string();
    let over: Vec<String> = h.bars().into_iter().filter(|(_, b)| b.number() > 60_000).map(|b| b.0).collect();
    assert!(over.len() > 150 && over.iter().all(|g| text.contains(&format!("bar:{g}"))));
}
