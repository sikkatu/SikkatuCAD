// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The sizes of slabs, columns, beams and footings, their concrete and openings in what lies (ZhB-4).
#[path = "rebar_frame/mod.rs"]
mod rebar_frame;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use cadbridge::api_global::call;
use rebar_frame::frame;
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
    let dir = std::env::temp_dir().join(format!("sikkatu-resize-test-{}", std::process::id()));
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
    fn open(&self, name: &str, text: &[u8]) -> House<'_> {
        let path = self.dir.join(name);
        std::fs::write(&path, text).unwrap();
        House { desk: self, s: ok(json!({"op": "open", "path": path}))["session"].as_u64().unwrap() }
    }

    fn sample(&self, rel: &str) -> House<'_> {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(rel);
        self.open("house.ifc", &std::fs::read(&from).unwrap_or_else(|e| panic!("{rel}: {e} (run tests/data/fetch_samples.py)")))
    }
}

impl House<'_> {
    fn op(&self, mut req: Value) -> Value {
        req["session"] = json!(self.s);
        ok(req)
    }

    fn edit(&self, target: &str, action: &str, params: Value) -> Value {
        let out = self.op(json!({"op": "edit", "target": target, "action": action, "params": params}));
        assert_eq!(out["validate"]["new_errors"], 0, "{action}: {}", out["validate"]);
        out
    }

    fn refused(&self, target: &str, action: &str, params: Value) -> Value {
        let v = ask(&json!({"op": "edit", "session": self.s, "target": target, "action": action, "params": params}));
        assert_eq!(v["ok"], false, "{v}");
        v["error"].clone()
    }

    fn sizes(&self, guid: &str) -> Value {
        self.op(json!({"op": "element_sizes", "guid": guid}))
    }

    fn volume(&self, guid: &str) -> f64 {
        self.op(json!({"op": "quick_report", "guid": guid}))["volume"].as_f64().unwrap()
    }

    fn find(&self, class: &str) -> Vec<String> {
        let v = self.op(json!({"op": "find", "selector": class, "limit": 1000}));
        v["items"].as_array().unwrap_or_else(|| panic!("{v}")).iter().map(|e| e["guid"].as_str().unwrap().to_string()).collect()
    }

    fn named(&self, class: &str, name: &str) -> String {
        let v = self.op(json!({"op": "find", "selector": class, "limit": 1000}));
        let all = v["items"].as_array().unwrap();
        all.iter().find(|e| e["name"] == name).unwrap_or_else(|| panic!("no {name} in {v}"))["guid"].as_str().unwrap().to_string()
    }

    fn bytes(&self) -> Vec<u8> {
        let path = self.desk.dir.join("out.ifc");
        self.op(json!({"op": "save", "path": path}));
        std::fs::read(&path).unwrap()
    }

    /// The edit is right, and after an undo the file is what it was.
    fn and_back(&self, target: &str, action: &str, params: Value, look: impl Fn(&Value)) {
        let before = self.bytes();
        let dry = self.op(json!({"op": "edit", "target": target, "action": action, "params": params, "dry_run": true}));
        assert!(self.bytes() == before, "a dry run changes nothing");
        let out = self.edit(target, action, params);
        for key in ["concrete_m3", "neighbours", "bars", "sizes"] {
            assert_eq!(dry[key], out[key], "the dry run says what happens");
        }
        look(&out);
        self.op(json!({"op": "undo"}));
        assert!(self.bytes() == before, "undo gives the same bytes");
    }
}

fn near(a: &Value, b: f64) {
    let a = a.as_f64().unwrap_or_else(|| panic!("no number: {a}"));
    assert!((a - b).abs() < 1.5e-3, "{a} is not {b}");
}

fn size(v: &Value, name: &str) -> f64 {
    v["sizes"].as_array().unwrap().iter().find(|s| s["name"] == name).unwrap_or_else(|| panic!("no {name}: {v}"))["value"].as_f64().unwrap()
}

#[test]
fn a_thicker_slab_keeps_its_top_its_cover_and_leaves_the_beam() {
    let d = desk();
    let h = d.open("frame.ifc", frame().ifc().as_bytes());
    let slab = h.find("IfcSlab").remove(0);
    let v = h.sizes(&slab);
    assert_eq!(size(&v, "thickness"), 0.2);
    assert_eq!(v["concrete"]["class"], "B25");
    assert_eq!(v["bars"], 94);
    near(&json!(h.volume(&slab)), 6.4 * 3.0 * 0.2);
    h.and_back(&slab, "resize", json!({"thickness": 0.22}), |out| {
        near(&out["concrete_m3"]["after"], 6.4 * 3.0 * 0.22);
        near(&json!(h.volume(&slab)), 6.4 * 3.0 * 0.22);
        // the lower net goes down with the lower face, and its bars are as long as they were
        assert_eq!((out["bars"]["moved"].as_u64(), out["bars"]["remade"].as_u64(), out["bars"]["left"].as_u64()), (Some(47), Some(0), Some(0)), "{out}");
        assert_eq!(out["bars"]["kg"]["before"], out["bars"]["kg"]["after"]);
        // the beam is under it and is not cut
        let list = out["neighbours"]["list"].as_array().unwrap();
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!((list[0]["name"].as_str(), list[0]["now"].as_str()), (Some("Beam"), Some("overlap")));
        near(&list[0]["by"], 0.02);
        assert_eq!(h.op(json!({"op": "quick_report", "guid": slab}))["strength"], "not_checked");
        // nothing wrong with the bars came of it: the net does not touch the bars of the beam
        let check = h.op(json!({"op": "rebar_check", "codes": ["outside", "joint"]}));
        assert!(check["findings"].as_array().unwrap().iter().all(|f| f["code"] != "outside"), "{check}");
    });
    assert!(h.op(json!({"op": "quick_report", "guid": slab}))["strength"].is_null());
    // the same with its lower face where it is
    h.and_back(&slab, "resize", json!({"thickness": 0.22, "keep": "bottom"}), |out| {
        assert_eq!(out["neighbours"]["count"], 0, "{out}");
        assert_eq!(out["bars"]["moved"], 47);
    });
    h.and_back(&slab, "resize", json!({"thickness": 0.18}), |out| {
        assert_eq!(out["neighbours"]["list"][0]["now"], "gap", "{out}");
        near(&out["neighbours"]["list"][0]["by"], 0.02);
    });
}

#[test]
fn a_wider_column_has_wider_ties() {
    let d = desk();
    let h = d.open("frame.ifc", frame().ifc().as_bytes());
    let k1 = h.named("IfcColumn", "K1");
    let v = h.sizes(&k1);
    assert_eq!((size(&v, "width"), size(&v, "depth")), (0.4, 0.4));
    h.and_back(&k1, "resize", json!({"width": 0.5, "depth": 0.45}), |out| {
        near(&out["concrete_m3"]["after"], 0.5 * 0.45 * 2.5);
        assert_eq!((out["bars"]["moved"].as_u64(), out["bars"]["remade"].as_u64()), (Some(4), Some(13)), "{out}");
        // thirteen ties 0.3 m longer
        let kg = |k: &str| out["bars"]["kg"][k].as_f64().unwrap();
        let more = 13.0 * 0.3 * std::f64::consts::PI * 0.004f64.powi(2) * 7850.0;
        assert!((kg("after") - kg("before") - more).abs() < 0.02, "{} {} {more}", kg("before"), kg("after"));
        let check = h.op(json!({"op": "rebar_check", "guids": [k1], "codes": ["outside"]}));
        assert_eq!(check["findings"].as_array().unwrap().len(), 0, "{check}");
        // every bar has the cover that it had: 28 mm over the corner bars, 20 mm over the ties
        let (_, max) = bounds(&h, "column tie ");
        near(&json!(max[0]), 0.25 - 0.024 + 0.004);
        near(&json!(max[1]), 0.225 - 0.024 + 0.004);
    });
    // the three are alike, though nothing is shared
    assert_eq!(h.sizes(&k1)["alike"], 2);
    h.and_back(&k1, "resize", json!({"width": 0.5, "all": "alike"}), |out| {
        assert_eq!((out["count"].as_u64(), out["bars"]["remade"].as_u64()), (Some(3), Some(39)), "{out}");
    });
    // one face where it is: the axis goes
    h.and_back(&k1, "resize", json!({"width": 0.5, "keep": "x-"}), |_| {
        near(&json!(h.volume(&k1)), 0.5 * 0.4 * 2.5);
        let (min, max) = bounds(&h, "column tie ");
        near(&json!(min[0]), -0.18);
        near(&json!(max[0]), 0.28);
    });
}

/// The box in the world of the bar whose name begins so.
fn bounds(h: &House, name: &str) -> ([f64; 3], [f64; 3]) {
    let v = h.op(json!({"op": "find", "selector": "IfcReinforcingBar", "limit": 1000}));
    let bar = v["items"].as_array().unwrap().iter().find(|b| b["name"].as_str().is_some_and(|n| n.starts_with(name))).unwrap_or_else(|| panic!("no {name}"))["guid"].clone();
    let v = h.op(json!({"op": "bbox", "guid": bar}));
    let at = |k: usize| -> [f64; 3] { std::array::from_fn(|i| v["bbox"][k + i].as_f64().unwrap_or_else(|| panic!("{v}"))) };
    (at(0), at(3))
}

#[test]
fn a_beam_grows_down_and_its_ties_with_it() {
    let d = desk();
    let h = d.open("frame.ifc", frame().ifc().as_bytes());
    let beam = h.named("IfcBeam", "Beam");
    let v = h.sizes(&beam);
    assert_eq!((size(&v, "width"), size(&v, "depth")), (0.3, 0.5));
    h.and_back(&beam, "resize", json!({"width": 0.35, "depth": 0.6}), |out| {
        near(&out["concrete_m3"]["after"], 6.4 * 0.35 * 0.6);
        assert_eq!(out["bars"]["left"], 0);
        assert_eq!(out["bars"]["remade"], 32, "{out}");
        let names: Vec<&str> = out["neighbours"]["list"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["K1", "K2", "K3"], "the columns that it stands on");
    });
    // the columns end at it when they are asked to
    h.and_back(&beam, "resize", json!({"depth": 0.6, "neighbours": "follow"}), |out| {
        assert_eq!(out["neighbours"]["followed"], 3, "{out}");
        near(&json!(h.volume(&h.named("IfcColumn", "K2"))), 0.4 * 0.4 * 2.4);
    });
}

#[test]
fn what_cannot_be_set_is_refused_with_its_reason() {
    let d = desk();
    let h = d.sample("data/ref_ifc/AC20-FZK-Haus.ifc");
    let reason = |e: Value| e["reason"].as_str().unwrap_or_default().to_string();
    let rafter = h.named("IfcBeam", "First");
    assert_eq!(reason(h.refused(&rafter, "resize", json!({"width": 0.2}))), "body_not_extruded");
    assert_eq!(h.sizes(&rafter)["no_size"]["reason"], "body_not_extruded");
    let wall = h.find("IfcWall").remove(0);
    assert_eq!(reason(h.refused(&wall, "resize", json!({"thickness": 0.2}))), "wall_has_layers");
    let door = h.find("IfcDoor").remove(0);
    assert_eq!(reason(h.refused(&door, "resize", json!({"width": 1.0}))), "no_size_to_set");
    let slab = h.named("IfcSlab", "Bodenplatte");
    assert_eq!(reason(h.refused(&slab, "resize", json!({"thickness": 0.2}))), "size_is_the_same");
    assert_eq!(reason(h.refused(&slab, "resize", json!({"width": 0.3}))), "size_not_of_this");
    let e = h.refused(&slab, "resize", json!({"thickness": 200}));
    // in the unit that the screen asks in, and in that of the request
    assert!(e["msg"].as_str().is_some_and(|m| m.contains("10 to 20000 mm") && m.contains("0.01 to 20 m")), "{e}");
    assert_eq!(reason(e), "size_out_of_range");
    assert_eq!(reason(h.refused(&slab, "resize", json!({"thickness": 0.3, "keep": "left"}))), "keep_unknown");
    // a roof and a floor have one set of layers there: the question is asked
    let floor = h.named("IfcSlab", "Slab-033");
    assert_eq!(reason(h.refused(&floor, "resize", json!({"thickness": 0.25}))), "size_is_shared");
}

#[test]
fn slabs_of_another_program_change_with_their_layers_and_numbers() {
    let d = desk();
    let h = d.sample("data/ref_ifc/AC20-FZK-Haus.ifc");
    let base = h.named("IfcSlab", "Bodenplatte");
    let whole = h.volume(&base);
    h.and_back(&base, "resize", json!({"thickness": 0.3}), |out| {
        assert!((h.volume(&base) - whole * 1.5).abs() < 1e-2, "{out}");
        let props = h.op(json!({"op": "get", "guid": base})).to_string();
        assert!(props.contains("0.3"), "the layer is 0.3 m thick: {props}");
        let report = h.op(json!({"op": "quick_report", "guid": base}));
        near(&report["thickness"], 0.3);
    });
    // a floor with an opening that a stair goes through, alone and with the pitched roofs that share its layers
    let floor = h.named("IfcSlab", "Slab-033");
    let such = &h.sizes(&floor)["such"];
    assert_eq!((such["count"].as_u64(), such["by"][0].as_str()), (Some(2), Some("layers")), "{such}");
    let net = h.volume(&floor);
    for (all, count) in [(false, 1), (true, 3)] {
        h.and_back(&floor, "resize", json!({"thickness": 0.24, "all": all}), |out| {
            assert_eq!(out["count"], count);
            assert!((h.volume(&floor) - net * 1.2).abs() < 1e-2, "the opening goes through the new thickness: {} {net}", h.volume(&floor));
            assert_eq!(size(&h.sizes(&floor), "thickness"), 0.24);
            let roof = h.named("IfcSlab", "Dach-1");
            assert_eq!(size(&h.sizes(&roof), "thickness"), if all { 0.24 } else { 0.2 });
            assert_eq!(h.sizes(&floor)["such"]["count"], if all { 2 } else { 0 });
        });
    }
}

#[test]
fn a_section_of_a_frame_changes_for_all_columns_or_for_one() {
    let d = desk();
    let h = d.sample("fixtures/sikkatu-house-b.ifc");
    let column = h.named("IfcColumn", "col-1");
    let v = h.sizes(&column);
    let (w, dd) = (size(&v, "width"), size(&v, "depth"));
    assert_eq!(v["such"]["count"], 18, "{v}");
    assert_eq!(v["such"]["by"], json!(["profile"]));
    let error = h.refused(&column, "resize", json!({"width": w + 0.05}));
    assert_eq!((error["reason"].as_str(), error["param"].as_str(), error["details"]["count"].as_u64()), (Some("size_is_shared"), Some("all"), Some(18)), "{error}");
    let one = h.volume(&column);
    h.and_back(&column, "resize", json!({"width": w + 0.05, "depth": dd + 0.05, "all": true}), |out| {
        assert_eq!(out["count"], 19);
        let want = one * (w + 0.05) * (dd + 0.05) / (w * dd);
        assert!((h.volume(&column) - want).abs() < 1e-3);
        assert_eq!(h.sizes(&column)["such"]["count"], 18, "they share one profile still");
    });
    h.and_back(&column, "resize", json!({"width": w + 0.05, "all": false}), |out| {
        assert_eq!(out["count"], 1);
        assert_eq!(h.sizes(&column)["such"]["count"], 0);
        assert_eq!(h.sizes(&h.named("IfcColumn", "col-2"))["such"]["count"], 17);
    });
    // a footing of any outline, and a slab whose floor is made of several
    let cap = h.named("IfcFooting", "ftg-1");
    let old = size(&h.sizes(&cap), "thickness");
    let v = h.volume(&cap);
    h.and_back(&cap, "resize", json!({"thickness": old + 0.1, "all": false}), |_| {
        assert!((h.volume(&cap) - v * (old + 0.1) / old).abs() < 1e-3);
    });
}

#[test]
fn the_concrete_of_one_element_or_of_the_whole_frame() {
    let d = desk();
    let h = d.sample("fixtures/sikkatu-house-b.ifc");
    let column = h.named("IfcColumn", "col-1");
    let c = h.sizes(&column)["concrete"].clone();
    let (name, class) = (c["name"].as_str().unwrap().to_string(), c["class"].as_str().unwrap().to_string());
    let others = c["such"]["count"].as_u64().unwrap();
    assert!(others > 18, "columns and beams are of one concrete: {c}");
    assert_eq!(h.refused(&column, "set_concrete", json!({"class": "B30"}))["reason"], if name.contains("fc'") { "name_needed" } else { "concrete_is_shared" });
    assert_eq!(h.refused(&column, "set_concrete", json!({"name": name, "class": class}))["reason"], "concrete_is_the_same");
    assert_eq!(h.refused(&column, "set_concrete", json!({"name": "fc' 280 ksc", "class": "B30"}))["reason"], "concrete_is_shared");
    h.and_back(&column, "set_concrete", json!({"name": "fc' 280 ksc", "class": "B30", "all": true}), |out| {
        assert_eq!(out["count"].as_u64(), Some(others + 1));
        let c = &h.sizes(&h.named("IfcColumn", "col-2"))["concrete"];
        assert_eq!((c["name"].as_str(), c["class"].as_str()), (Some("fc' 280 ksc"), Some("B30")));
        let props = h.op(json!({"op": "get", "guid": column})).to_string();
        assert!(props.contains("Pset_ConcreteElementGeneral") && props.contains("StrengthClass"), "{props}");
    });
    h.and_back(&column, "set_concrete", json!({"name": "fc' 280 ksc", "class": "B30", "all": false}), |out| {
        assert_eq!(out["count"], 1);
        assert_eq!(h.sizes(&column)["concrete"]["class"], "B30");
        assert_eq!(h.sizes(&column)["concrete"]["such"]["count"], 0);
        let other = h.sizes(&h.named("IfcColumn", "col-2"));
        assert_eq!(other["concrete"]["class"], class.as_str());
        assert_eq!(other["concrete"]["such"]["count"].as_u64(), Some(others - 1));
        // its profile is its own now, with the size that it had
        assert_eq!(size(&h.sizes(&column), "width"), size(&other, "width"));
    });
    let door = h.find("IfcDoor").remove(0);
    assert_eq!(h.refused(&door, "set_concrete", json!({"class": "B30"}))["reason"], "nothing_cast");
}

#[test]
fn an_opening_in_a_slab_counts_the_bars_and_names_the_beam() {
    let d = desk();
    let h = d.open("frame.ifc", frame().ifc().as_bytes());
    let slab = h.find("IfcSlab").remove(0);
    let whole = h.volume(&slab);
    h.and_back(&slab, "add_opening", json!({"center": [1.5, 0.8], "width": 0.6, "length": 0.4}), |out| {
        assert!((whole - h.volume(&slab) - 0.6 * 0.4 * 0.2).abs() < 1e-3, "{out}");
        // three bars across it of each net and each way, at 0.2 m
        assert_eq!(out["bars_through"]["count"], 10, "{out}");
        assert_eq!(out["supports"], json!([]));
        near(&out["inside"], 1.0);
        let hole = out["guid"].as_str().unwrap();
        // and it takes another size
        h.edit(hole, "resize_opening", json!({"width": 1.0}));
        assert!((whole - h.volume(&slab) - 1.0 * 0.4 * 0.2).abs() < 1e-3);
        h.op(json!({"op": "undo"}));
    });
    h.and_back(&slab, "add_opening", json!({"center": [1.5, 0.0], "diameter": 0.5}), |out| {
        assert!((whole - h.volume(&slab) - std::f64::consts::PI * 0.0625 * 0.2).abs() < 1e-3, "{}", whole - h.volume(&slab));
        assert_eq!(out["supports"][0]["name"], "Beam");
        assert_eq!(out["supports"][0]["where"], "below");
    });
    h.and_back(&slab, "add_opening", json!({"center": [1.5, 0.8], "width": 0.6, "length": 0.4, "recess": 0.05}), |out| {
        assert!((whole - h.volume(&slab) - 0.6 * 0.4 * 0.05).abs() < 1e-3);
        assert!(out["bars_through"]["count"].as_u64().unwrap() < 10);
    });
    // half over the edge
    h.and_back(&slab, "add_opening", json!({"center": [6.2, 0.0], "width": 0.6, "length": 0.4}), |out| near(&out["inside"], 0.5));
    let reason = |p: Value| h.refused(&slab, "add_opening", p)["reason"].clone();
    assert_eq!(reason(json!({"center": [9.0, 0.0], "diameter": 0.5})), "opening_outside");
    assert_eq!(reason(json!({"center": [1.0, 0.0], "diameter": 0.001})), "opening_out_of_range");
    assert_eq!(reason(json!({"center": [1.0, 0.0], "diameter": 0.3, "recess": 0.2})), "recess_too_deep");
    // a thicker slab is cut through again, and a recess is as deep as it was
    let hole = h.edit(&slab, "add_opening", json!({"center": [1.5, 0.8], "width": 0.6, "length": 0.4}));
    h.edit(&slab, "add_opening", json!({"center": [4.5, 0.8], "width": 0.6, "length": 0.4, "recess": 0.05}));
    let out = h.edit(&slab, "resize", json!({"thickness": 0.3}));
    assert_eq!(out["openings"], json!({"fitted": 1, "left": 0}), "{out}");
    let _ = hole;
    assert!((h.volume(&slab) - (6.4 * 3.0 * 0.3 - 0.24 * 0.3 - 0.24 * 0.05)).abs() < 1e-3, "{}", h.volume(&slab));
    let out = h.edit(&slab, "resize", json!({"thickness": 0.2, "keep": "bottom"}));
    assert_eq!(out["openings"]["fitted"], 2);
    assert!((h.volume(&slab) - (6.4 * 3.0 * 0.2 - 0.24 * 0.2 - 0.24 * 0.05)).abs() < 1e-3, "{}", h.volume(&slab));
}

#[test]
fn the_passport_names_what_changed_and_sikkatu_what_it_does_again() {
    let d = desk();
    let h = d.sample("fixtures/sikkatu-house-b.ifc");
    let column = h.named("IfcColumn", "col-1");
    let save = |name: &str| h.op(json!({"op": "save", "path": d.dir.join(name), "passport": true}));
    h.edit(&column, "resize", json!({"width": 0.6, "all": true}));
    h.edit(&column, "set_concrete", json!({"name": "fc' 280 ksc", "class": "B30", "all": true}));
    let wall = h.find("IfcWall").remove(0);
    h.edit(&wall, "move", json!({"dx": 0.01}));
    // no folder of SIKKATU: nothing to say
    let out = save("a.ifc");
    assert!(out["sikkatu"].is_null());
    let j = out["passport"]["journal"].as_array().unwrap();
    assert_eq!((j[0]["action"].as_str(), j[0]["params"]["width"].as_f64(), j[0]["elements"].as_array().map(Vec::len)), (Some("resize"), Some(0.6), Some(19)));
    assert_eq!((j[1]["action"].as_str(), j[1]["params"]["class"].as_str()), (Some("set_concrete"), Some("B30")));
    assert!(j[2]["elements"].is_null());
    let fate = |folder: &str| {
        std::fs::write(d.dir.join("folder.json"), folder).unwrap();
        let v = save("b.ifc")["sikkatu"].clone();
        v["edits"].as_array().unwrap_or_else(|| panic!("{v}")).iter().map(|e| e["repeated"].as_bool().unwrap()).collect::<Vec<_>>()
    };
    assert_eq!(fate(r#"{"source": "sikkatu"}"#), [false, false, true]);
    assert_eq!(fate(r#"{"source": "sikkatu", "repeats": ["move", "resize", "set_concrete"]}"#), [true, true, true]);
    assert_eq!(fate(r#"{"source": "sikkatu", "repeats": ["resize"]}"#), [true, false, false]);
    // what was changed is not reckoned, in the next session too
    let again = ok(json!({"op": "open", "path": d.dir.join("a.ifc")}))["session"].as_u64().unwrap();
    for (name, want) in [("col-5", json!("not_checked")), ("ftg-1", Value::Null)] {
        let g = if name == "ftg-1" { h.find("IfcSlab").remove(0) } else { h.named("IfcColumn", name) };
        let r = ok(json!({"op": "quick_report", "session": again, "guid": g}));
        assert_eq!(r["strength"], want, "{name}: {r}");
    }
    // the results beside it are those of this house as it was, not of another one
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let sha = ok(json!({"op": "status", "session": h.s}))["source_sha256"].as_str().map(str::to_string);
    let mut loads: Value = serde_json::from_slice(&std::fs::read(from.join("sikkatu-house-b.loads.json")).unwrap()).unwrap();
    loads["model"]["sha256"] = json!(sha.expect("the hash of the house"));
    let r = ok(json!({"op": "loads", "session": again, "with": {"text": loads.to_string(), "name": "model.loads.json"}}));
    assert_eq!(r["model"], "changed");
}
