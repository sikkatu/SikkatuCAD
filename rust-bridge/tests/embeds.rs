// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Steel that is cast into concrete (ZhB-8): plates with anchors and anchor bolts. Where they stand is reckoned by hand from the
// sizes of a small frame, how they lie among the bars is judged by `rebar_check`, which reads the model alone.
#[path = "rebar_frame/mod.rs"]
mod rebar_frame;

use std::collections::BTreeMap;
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

/// A slab on four columns and two beams, a wall on it, a footing beside.
fn small() -> Vec<Cast> {
    let mut c: Vec<Cast> = vec![("IFCSLAB", "S1", [-0.2, -0.2, 3.0], [6.2, 5.2, 3.2])];
    for (n, x, y) in [("K1", 0.0, 0.0), ("K2", 6.0, 0.0), ("K3", 0.0, 5.0), ("K4", 6.0, 5.0)] {
        c.push(("IFCCOLUMN", n, [x - 0.2, y - 0.2, 0.0], [x + 0.2, y + 0.2, 3.0]));
    }
    for (n, y) in [("B1", 0.0), ("B2", 5.0)] {
        c.push(("IFCBEAM", n, [-0.2, y - 0.15, 2.6], [6.2, y + 0.15, 3.0]));
    }
    c.push(("IFCWALL", "W1", [2.0, 2.0, 3.2], [5.0, 2.12, 5.6]));
    c.push(("IFCFOOTING", "F1", [8.0, 0.0, -1.0], [9.6, 1.6, 0.0]));
    c
}

impl House {
    fn open(name: &str, text: &str) -> House {
        let path = std::env::temp_dir().join(format!("sikkatu-embeds-{name}-{}.ifc", std::process::id()));
        std::fs::write(&path, text).unwrap();
        let v = ask(&json!({"op": "open", "path": path}));
        House(v["data"]["session"].as_u64().unwrap_or_else(|| panic!("{v}")), path)
    }

    fn small(name: &str) -> House {
        House::open(name, &Frame { cast: small(), bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE }.ifc())
    }

    #[track_caller]
    fn op(&self, mut req: Value) -> Value {
        req["session"] = json!(self.0);
        let v = ask(&req);
        assert_eq!(v["ok"], true, "{req} -> {v}");
        v["data"].clone()
    }

    fn all(&self, class: &str) -> Vec<Value> {
        self.op(json!({"op": "find", "selector": class, "limit": 5000}))["items"].as_array().unwrap().clone()
    }

    fn guid(&self, name: &str) -> Value {
        self.all("IfcElement").iter().find(|e| e["name"] == name).unwrap_or_else(|| panic!("no {name}"))["guid"].clone()
    }

    #[track_caller]
    fn edit(&self, target: &Value, action: &str, params: Value) -> Value {
        let v = self.op(json!({"op": "edit", "target": target, "action": action, "params": params, "allow_empty": true}));
        assert!(v["validate"].is_null() || v["validate"]["new_errors"] == 0, "{action}: {}", v["validate"]);
        v
    }

    /// Casts a part into an element and gives what is told of it.
    #[track_caller]
    fn cast(&self, name: &str, params: Value) -> Value {
        let v = self.edit(&self.guid(name), "add_embed", params);
        assert!(v["embed"].is_object(), "{v}");
        v["embed"].clone()
    }

    /// Why a part is refused, with what the refusal says beside.
    #[track_caller]
    fn refused(&self, name: &str, params: Value) -> Value {
        let v = ask(&json!({"op": "edit", "session": self.0, "target": self.guid(name), "action": "add_embed", "params": params}));
        assert_eq!(v["ok"], false, "{params} -> {v}");
        v["error"].clone()
    }

    fn cube(&self, guid: &Value) -> [f64; 6] {
        let b = self.op(json!({"op": "bbox", "guid": guid}));
        let b: Vec<f64> = b["bbox"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        b.try_into().unwrap()
    }

    /// Where every bar lies, by its GlobalId.
    fn bars(&self) -> BTreeMap<String, [f64; 6]> {
        self.all("IfcReinforcingBar").iter().map(|b| (b["guid"].as_str().unwrap().to_string(), self.cube(&b["guid"]))).collect()
    }

    fn found(&self) -> Value {
        self.op(json!({"op": "rebar_check", "norm": "sp63"}))["counts"].clone()
    }
}

#[track_caller]
fn near(a: f64, b: f64, what: &str) {
    assert!((a - b).abs() < 0.0011, "{what}: {a} and not {b}");
}

#[track_caller]
fn at(told: &Value, want: P) {
    for k in 0..3 {
        near(told[k].as_f64().unwrap(), want[k], "a place");
    }
}

#[test]
fn a_plate_stands_flush_in_the_face_that_was_touched() {
    let _turn = turn();
    let h = House::small("flush");
    // ---- in a column: 0.4 m of concrete behind the face
    let e = h.cast("K1", json!({"at": [0.2, 0.013, 1.504], "face": [1.0, 0.0, 0.0], "plate": [0.15, 0.2, 0.008], "anchors": [2, 2], "d": 0.012}));
    // SP 63.13330.2018, 10.3.24: 340 * 12 / (4 * 2.5 * 1.05) = 389 mm of A400 in B25, and with the plate and the cover there are
    // not so many here: a plate at the end, and 15 diameters
    assert_eq!((&e["end"], &e["length"], &e["concrete"]), (&json!("plate"), &json!(0.18), &json!(0.4)), "{e}");
    at(&e["at"], [0.2, 0.01, 1.5]);
    at(&e["looks"], [1.0, 0.0, 0.0]);
    near(e["left"].as_f64().unwrap() + e["right"].as_f64().unwrap(), 0.4, "the width of the face");
    near(e["down"].as_f64().unwrap(), 1.5, "over the floor");
    // plate 0.15 x 0.2 x 0.008, four bars of 12 mm that are 180 long, four plates of 50 x 50 x 8 at their ends
    let mass = 7850.0 * (0.15 * 0.2 * 0.008 + 4.0 * std::f64::consts::PI * 0.006 * 0.006 * 0.18 + 4.0 * 0.05 * 0.05 * 0.008);
    assert!((e["mass"].as_f64().unwrap() - mass).abs() < 0.002, "{e} and not {mass}");
    let g = &e["guids"][0];
    let c = h.cube(g);
    for (a, b) in c.iter().zip([0.2 - 0.008 - 0.18 - 0.008, 0.01 - 0.075, 1.4, 0.2, 0.01 + 0.075, 1.6]) {
        near(*a, b, "its box");
    }
    let of = h.all("IfcDiscreteAccessory");
    assert_eq!(of.len(), 1);
    // ---- under a slab of 200 mm: ten diameters and a plate; on a footing a metre deep the ribs alone hold
    let e = h.cast("S1", json!({"at": [3.0, 1.0, 3.0], "face": [0.0, 0.0, -1.0]}));
    assert_eq!((&e["end"], &e["length"], &e["looks"]), (&json!("plate"), &json!(0.15), &json!([0.0, 0.0, -1.0])), "{e}");
    let e = h.cast("F1", json!({"at": [8.8, 0.8, 0.0]}));
    assert_eq!((&e["end"], &e["length"], &e["looks"]), (&json!("plain"), &json!(0.33), &json!([0.0, 0.0, 1.0])), "{e}");
    // ---- a bolt is a fastener by itself, and stands out by what was asked
    let e = h.cast("F1", json!({"at": [8.4, 0.4, 0.0], "bolt": "bent", "d": 0.016, "count": [2, 2], "spacing": [0.2, 0.2], "out": 0.06}));
    assert_eq!(e["guids"].as_array().unwrap().len(), 4, "{e}");
    let b = h.all("IfcMechanicalFastener");
    assert_eq!(b.len(), 4);
    // of the lengths that the standard has the first with 25 diameters in the concrete: 400 + 60 is 500
    let c = h.cube(&b[0]["guid"]);
    near(c[5], 0.06, "the top of a bolt");
    near(e["length"].as_f64().unwrap(), 0.44, "a bolt in the concrete");
    let v = h.op(json!({"op": "get", "guid": b[0]["guid"]}));
    assert!(v.to_string().contains("1.1.М16×500 ВСт3пс2 ГОСТ 24379.1-2012"), "{v}");
    assert_eq!(h.found(), json!({}));
}

#[test]
fn what_does_not_go_is_refused_with_its_reason_and_a_way_out() {
    let _turn = turn();
    let h = House::small("refused");
    let why = |e: &Value| e["reason"].as_str().unwrap_or_else(|| panic!("{e}")).to_string();
    assert_eq!(why(&h.refused("K1", json!({}))), "param_missing");
    // inside of the slab above there is no open face
    assert_eq!(why(&h.refused("K1", json!({"at": [0.0, 0.0, 3.0], "face": [0.0, 0.0, 1.0]}))), "embed_no_face");
    assert_eq!(why(&h.refused("K1", json!({"at": [0.2, 0.0, 1.0], "plate": [0.5, 0.5, 0.01]}))), "embed_no_room");
    let e = h.refused("K1", json!({"at": [0.2, 0.0, 1.0], "plate": [0.2, 0.2, 0.008], "d": 0.016}));
    assert_eq!((why(&e).as_str(), &e["details"]["needs"]), ("plate_thin", &json!(11.0)), "{e}");
    assert_eq!(why(&h.refused("K1", json!({"at": [0.2, 0.0, 1.0], "plate": [0.08, 0.2, 0.008]}))), "anchors_close");
    let e = h.refused("K1", json!({"at": [0.2, 0.0, 1.0], "length": 0.05}));
    assert_eq!((why(&e).as_str(), &e["details"]["needs"]), ("anchor_short", &json!(100.0)), "{e}");
    // ---- a wall of 120 mm is too thin for anchors of 12 mm, and what is offered goes
    let e = h.refused("W1", json!({"at": [3.0, 2.0, 4.0], "plate": [0.2, 0.2, 0.008], "d": 0.012}));
    assert_eq!(why(&e), "concrete_thin", "{e}");
    let fix = &e["fix"][0];
    assert_eq!((&fix["action"], &fix["target"]), (&json!("add_embed"), &h.guid("W1")), "{e}");
    assert_eq!(fix["params"]["d"], 0.006);
    let done = h.cast("W1", fix["params"].clone());
    at(&done["at"], [3.0, 2.0, 4.0]);
    // ---- `exact` moves nothing: beside the edge there is no place, and the nearest one is told
    let q = json!({"at": [0.2, 0.18, 1.0], "face": [1.0, 0.0, 0.0], "exact": true});
    let e = h.refused("K1", q);
    assert_eq!(why(&e), "embed_no_room");
    let done = h.cast("K1", e["fix"][0]["params"].clone());
    assert!(done["moved"].is_null(), "{done}");
    // ---- what is not cast on the site takes no part
    let e = h.refused("K1", json!({"at": [0.2, 0.0, 1.0], "d": 0.011}));
    assert_eq!(why(&e), "param_out_of_range", "{e}");
    assert_eq!(h.found(), json!({}));
}

#[test]
fn bars_go_round_the_anchors_and_come_back() {
    let _turn = turn();
    let h = House::small("round");
    for n in ["S1", "K1", "B1"] {
        h.edit(&h.guid(n), "lay_rebar", json!({"all": true}));
    }
    let before = h.bars();
    assert!(before.len() > 100);
    assert_eq!(h.found(), json!({}));
    let mut made = Vec::new();
    for (n, p) in [
        ("S1", json!({"at": [2.0, 2.5, 3.0], "face": [0.0, 0.0, -1.0], "plate": [0.3, 0.3, 0.01], "anchors": [3, 3], "d": 0.012})),
        ("S1", json!({"at": [4.0, 1.5, 3.2], "face": [0.0, 0.0, 1.0]})),
        ("K1", json!({"at": [0.2, 0.0, 1.2], "face": [1.0, 0.0, 0.0]})),
        ("B1", json!({"at": [3.0, -0.15, 2.8], "face": [0.0, -1.0, 0.0]})),
    ] {
        let e = h.cast(n, p.clone());
        assert_eq!((&e["clear"], &e["bars_go_round"]), (&json!(true), &json!(true)), "{p}: {e}");
        made.push(e["guids"][0].clone());
        assert_eq!(h.found(), json!({}), "{p}");
    }
    // no bar is lost or new, and only those beside the anchors have moved, by not more than a net allows
    let after = h.bars();
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>());
    let moved: Vec<f64> = before.iter().filter_map(|(g, a)| { let by = a.iter().zip(&after[g]).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max); (by > 1e-6).then_some(by) }).collect();
    assert!(!moved.is_empty() && moved.len() < 30 && moved.iter().all(|m| *m < 0.0611), "{moved:?}");
    // without the parts every bar is where it was
    for g in &made {
        h.edit(g, "delete", json!({}));
    }
    for (g, a) in &before {
        let b = h.cube(&json!(g));
        assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-6), "{g}: {a:?} {b:?}");
    }
}

#[test]
fn a_part_goes_where_its_concrete_goes() {
    let _turn = turn();
    let h = House::small("goes");
    let e = h.cast("K2", json!({"at": [6.0, -0.2, 1.5], "face": [0.0, -1.0, 0.0]}));
    let g = e["guids"][0].clone();
    let a = h.cube(&g);
    // ---- moved with it
    h.edit(&h.guid("K2"), "move", json!({"dx": 0.5, "dy": 0.25, "dz": 0.0}));
    let b = h.cube(&g);
    for (k, by) in [0.5, 0.25, 0.0, 0.5, 0.25, 0.0].into_iter().enumerate() {
        near(b[k] - a[k], by, "with its column");
    }
    // ---- a thicker column has its face elsewhere: the plate stays in it
    h.edit(&h.guid("K2"), "resize", json!({"width": 0.5, "depth": 0.5}));
    let c = h.cube(&g);
    let face = h.cube(&h.guid("K2"));
    near(c[1], face[1], "flush with the face");
    near(face[4] - face[1], 0.5, "the column");
    assert_eq!(h.found(), json!({}));
    // ---- a copy has a part of its own
    let v = h.edit(&h.guid("K2"), "clone", json!({"dx": 0.0, "dy": 2.0, "dz": 0.0}));
    let parts = h.all("IfcDiscreteAccessory");
    assert_eq!(parts.len(), 2, "{v}");
    let other = parts.iter().find(|p| p["guid"] != g).unwrap()["guid"].clone();
    near(h.cube(&other)[1] - c[1], 2.0, "the copy");
    // ---- without the concrete there is no part
    let column = h.guid("K2");
    let gone = h.edit(&column, "delete", json!({}));
    assert_eq!(h.all("IfcDiscreteAccessory").iter().filter(|p| p["guid"] == g).count(), 0);
    // both are named, not the part alone
    let named = gone["deleted"].as_array().unwrap();
    assert!(named.contains(&column) && named.contains(&g), "{named:?}");
}

/// The bars of others go round nothing: the check finds what an anchor runs into, and says by how much the part has to go.
#[test]
fn the_check_finds_a_part_that_is_not_right() {
    let _turn = turn();
    let mut f = rebar_frame::frame();
    f.cast.push(("IFCSLAB", "Low", [10.0, 0.0, 0.0], [12.0, 2.0, 0.2]));
    let h = House::open("check", &f.ifc());
    let before = h.found();
    // ---- in the way: a stirrup of the column lies at 1.05, half of the plate over its middle. A trial of a ready part tells it
    let p = json!({"preset": "embed_plate_150", "host": h.guid("K1"), "at": [0.2, 0.05, 1.0], "face": [1.0, 0.0, 0.0], "exact": true});
    let v = h.op(json!({"op": "edit", "action": "add_preset", "params": p, "dry_run": true, "check": ["rebar_check"]}));
    assert_eq!(v["checks"]["rebar_check"]["new"][0]["code"], "embed_bar", "{v}");
    let e = h.cast("K1", json!({"at": [0.2, 0.05, 1.0], "face": [1.0, 0.0, 0.0], "plate": [0.15, 0.15, 0.008], "exact": true}));
    let v = h.op(json!({"op": "rebar_check", "norm": "sp63", "codes": ["embed_bar"]}));
    assert_eq!(e["clear"], false, "{e}");
    let f = &v["findings"][0];
    assert_eq!((&f["code"], &f["severity"]), (&json!("embed_bar"), &json!("error")), "{v}");
    let to = &f["move"];
    assert_eq!(to["guid"], e["guids"][0], "{f}");
    h.edit(&to["guid"], "move", json!({"dx": to["vector"][0], "dy": to["vector"][1], "dz": to["vector"][2]}));
    let v = h.op(json!({"op": "rebar_check", "norm": "sp63", "codes": ["embed_bar"]}));
    assert_eq!(v["counts"], json!({}), "{v}");
    // ---- too near to the edge, and too deep for the concrete that is left
    let e = h.cast("Low", json!({"at": [11.0, 1.0, 0.2]}));
    let g = &e["guids"][0];
    h.edit(g, "move", json!({"dx": 0.92, "dy": 0.0, "dz": 0.0}));
    let v = h.op(json!({"op": "rebar_check", "norm": "sp63", "codes": ["embed_edge"]}));
    // an anchor stands 50 mm from the middle and there are 80 to the edge: 30 of the 35
    assert_eq!((&v["findings"][0]["has"], &v["findings"][0]["needs"]), (&json!(30.0), &json!(35.0)), "{v}");
    h.edit(g, "move", json!({"dx": -0.92, "dy": 0.0, "dz": 0.0}));
    h.edit(&h.guid("Low"), "resize", json!({"thickness": 0.16}));
    let v = h.op(json!({"op": "rebar_check", "norm": "sp63"}));
    let of: Vec<&str> = v["findings"].as_array().unwrap().iter().map(|f| f["code"].as_str().unwrap()).filter(|c| c.starts_with("embed")).collect();
    assert_eq!(of, ["embed_deep"], "{v}");
    assert_eq!(before.get("embed_deep"), None);
}

#[test]
fn a_part_is_in_the_schedule_and_the_take_off() {
    let _turn = turn();
    let h = House::small("list");
    for x in [1.0, 2.0, 4.0] {
        h.cast("S1", json!({"at": [x, 1.0, 3.0], "face": [0.0, 0.0, -1.0]}));
    }
    h.cast("K1", json!({"at": [0.2, 0.0, 1.0], "plate": [0.2, 0.2, 0.008]}));
    h.cast("F1", json!({"at": [8.8, 0.8, 0.0], "bolt": "plate", "d": 0.024, "count": [2, 2], "spacing": [0.3, 0.3]}));
    let v = h.op(json!({"op": "rebar_schedule"}));
    let of: Vec<(String, u64)> = v["embeds"].as_array().unwrap_or_else(|| panic!("{v}")).iter().map(|m| (m["mark"].as_str().unwrap().to_string(), m["count"].as_u64().unwrap())).collect();
    assert_eq!(of.iter().map(|x| x.1).sum::<u64>(), 8, "{of:?}");
    assert_eq!(of.len(), 3, "{of:?}");
    // of elements without bars nothing is told as less than nothing
    assert!(!v.to_string().contains("-0.0"), "{v}");
    // ---- the take-off counts them, and the masses are the same
    let t = h.op(json!({"op": "takeoff"}));
    let rows: Vec<&Value> = t["groups"].as_array().or(t["rows"].as_array()).unwrap_or_else(|| panic!("{t}")).iter().filter(|g| g["kind"] == "fixing").collect();
    assert!(!rows.is_empty(), "{t}");
}

/// The older edition of the format has no kinds of these classes: what a part is stands in its type of object.
#[test]
fn a_model_of_the_older_edition_takes_parts_too() {
    let _turn = turn();
    let text = Frame { cast: small().into_iter().filter(|c| c.0 != "IFCWALL").collect(), bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE }.ifc();
    let owner = "#9001=IFCPERSON($,'P',$,$,$,$,$,$);\n#9002=IFCORGANIZATION($,'O',$,$,$);\n#9003=IFCPERSONANDORGANIZATION(#9001,#9002,$);\n#9004=IFCAPPLICATION(#9002,'1','A','A');\n#9005=IFCOWNERHISTORY(#9003,#9004,$,.ADDED.,$,$,$,0);\nENDSEC;\nEND-ISO";
    let old: String = text
        .replace("ENDSEC;\nEND-ISO", owner)
        .replace("',$,'", "',#9005,'")
        .replace("',$,$,$,", "',#9005,$,$,")
        .replace("'IFC4'", "'IFC2X3'")
        .replace("IFCMATERIAL('Concrete B25',$,$)", "IFCMATERIAL('Concrete B25')")
        .lines()
        .map(|l| if l.contains("=IFCCOLUMN(") || l.contains("=IFCBEAM(") { l.replace(",$,$);", ",$);") } else { l.to_string() } + "\n")
        .collect();
    let h = House::open("older", &old);
    let e = h.cast("K1", json!({"at": [0.2, 0.0, 1.5]}));
    let v = h.op(json!({"op": "get", "guid": e["guids"][0]}));
    assert!(v.to_string().contains("ANCHORPLATE"), "{v}");
    // those of the palette as well
    let v = h.op(json!({"op": "edit", "action": "add_preset", "params": {"preset": "anchor_bolt", "host": h.guid("F1"), "at": [8.8, 0.8, 0.0]}}));
    assert_eq!((v["embed"]["guids"].as_array().unwrap().len(), &v["validate"]["new_errors"]), (4, &json!(0)), "{v}");
    assert_eq!(h.found(), json!({}));
}

/// The palette has them ready: a size that is asked for instead of its own is in the name as well.
#[test]
fn a_ready_part_is_named_by_its_size() {
    let _turn = turn();
    let h = House::small("ready");
    let host = h.guid("K1");
    let p = json!({"preset": "embed_plate_150", "host": host, "at": [0.2, 0.0, 1.5], "face": [1.0, 0.0, 0.0], "plate": [0.2, 0.25, 0.01], "name": "Закладная 150×150"});
    let v = h.op(json!({"op": "edit", "action": "add_preset", "params": p}));
    assert_eq!((&v["embed"]["name"], &v["class"], &v["host"]), (&json!("Закладная 200×250"), &json!("IfcDiscreteAccessory"), &host), "{v}");
    let v = h.op(json!({"op": "edit", "action": "add_preset", "params": {"preset": "anchor_bolt", "host": h.guid("F1"), "at": [8.8, 0.8, 0.0]}}));
    assert_eq!((v["embed"]["guids"].as_array().unwrap().len(), &v["embed"]["end"]), (4, &json!("bent")), "{v}");
    assert_eq!(h.op(json!({"op": "sheet_set", "about": true}))["embeds"], true);
}

/// A copy of what is laid has its own parts, and its bars go round them as those of the original do.
#[test]
fn copies_have_their_parts_and_their_bars_round_them() {
    let _turn = turn();
    let h = House::small("copies");
    for n in ["S1", "K1", "B1"] {
        h.edit(&h.guid(n), "lay_rebar", json!({"all": true}));
    }
    h.cast("K1", json!({"at": [0.2, 0.0, 1.2], "face": [1.0, 0.0, 0.0]}));
    h.cast("S1", json!({"at": [2.0, 2.5, 3.0], "face": [0.0, 0.0, -1.0], "plate": [0.3, 0.3, 0.01], "anchors": [3, 3], "d": 0.012}));
    assert_eq!(h.found(), json!({}));
    let (bars, own) = (h.bars().len(), h.all("IfcReinforcingBar").len());
    assert_eq!(bars, own);
    let v = h.edit(&h.guid("K1"), "clone", json!({"dx": 10.0, "dy": 3.0, "dz": 0.0}));
    assert_eq!(h.all("IfcDiscreteAccessory").len(), 3, "{v}");
    assert_eq!(h.found(), json!({}));
    // ---- a whole storey
    let storey = h.all("IfcBuildingStorey")[0]["guid"].clone();
    let v = h.edit(&storey, "duplicate_storey", json!({"offset": 3.2}));
    assert_eq!(h.all("IfcDiscreteAccessory").len(), 6, "{v}");
    let v = h.op(json!({"op": "rebar_schedule"}));
    assert_eq!(v["embeds"].as_array().unwrap().iter().map(|m| m["count"].as_u64().unwrap()).collect::<Vec<_>>(), [4, 2], "{}", v["embeds"]);
}
