// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The plan of a storey of a model as a sheet, read back as a drawing.
use std::ffi::{CStr, CString};
use std::path::PathBuf;

use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

struct Doc(u64);

impl Drop for Doc {
    fn drop(&mut self) {
        cb_close(self.0);
    }
}

impl Doc {
    fn open(path: &str) -> Doc {
        let r = take(cb_open(CString::new(path).unwrap().as_ptr()));
        Doc(r.parse().unwrap_or_else(|_| panic!("{path}: {r}")))
    }

    fn ask(&self, r: Value) -> Value {
        let c = CString::new(r.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(self.0, c.as_ptr()))).unwrap()
    }

    #[track_caller]
    fn call(&self, r: Value) -> Value {
        let v = self.ask(r.clone());
        assert_eq!(v["ok"], json!(true), "{r}: {v}");
        v["data"].clone()
    }
}

fn model(name: &str) -> Doc {
    Doc::open(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join(name).to_str().unwrap())
}

/// The sheet as a drawing of its own.
fn sheet(m: &Doc, name: &str, request: Value) -> (Value, Value) {
    let mut r = m.call(request);
    let path = std::env::temp_dir().join(format!("sikkatu-plan-{name}-{}.dxf", std::process::id()));
    std::fs::write(&path, r["text"].as_str().unwrap()).unwrap();
    let scene = Doc::open(path.to_str().unwrap()).call(json!({"op": "scene"}));
    let _ = std::fs::remove_file(&path);
    r.as_object_mut().unwrap().remove("text");
    (r, scene)
}

fn on<'a>(s: &'a Value, layer: &str, kind: &str) -> Vec<&'a Value> {
    s["prims"].as_array().unwrap().iter().filter(|p| p["l"] == layer && p["k"] == kind).collect()
}

fn words(s: &Value, layer: &str) -> Vec<String> {
    on(s, layer, "TEXT").iter().map(|p| p["s"].as_str().unwrap().to_string()).collect()
}

/// The frame of a text on the sheet.
fn frame(p: &Value) -> [f64; 4] {
    let (x, y, h) = (p["p"][0].as_f64().unwrap(), p["p"][1].as_f64().unwrap(), p["ht"].as_f64().unwrap());
    let w = p["w"].as_f64().unwrap_or(0.62 * h * p["s"].as_str().unwrap().chars().count() as f64);
    let r = p["rot"].as_f64().unwrap().to_radians();
    let of = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(a, b)| (x + a * r.cos() - b * r.sin(), y + a * r.sin() + b * r.cos()));
    let (lo, hi) = (|k: fn(&(f64, f64)) -> f64| of.iter().map(k).fold(f64::MAX, f64::min), |k: fn(&(f64, f64)) -> f64| of.iter().map(k).fold(f64::MIN, f64::max));
    [lo(|p| p.0), lo(|p| p.1), hi(|p| p.0), hi(|p| p.1)]
}

#[test]
fn the_plan_of_a_house_has_its_walls_sizes_marks_and_rooms() {
    let m = model("data/ref_ifc/AC20-FZK-Haus.ifc");
    let (r, s) = sheet(&m, "fzk", json!({"op": "plan_sheet", "storey": "Erdgeschoss", "lang": "ru"}));
    assert_eq!((r["sheets"].as_u64(), r["scale"].as_f64()), (Some(1), Some(100.0)));
    // the house is 12 by 10 m: three rows of numbers below, from the piers to the whole
    let sizes = words(&s, "A-DIMS");
    for want in ["1790", "2000", "2010", "3770", "3610", "4320", "12000", "10000"] {
        assert!(sizes.iter().any(|x| x == want), "{want} is not among {sizes:?}");
    }
    // the numbers of a row that goes along the whole side add up to it
    let level: Vec<(f64, f64)> = on(&s, "A-DIMS", "TEXT").iter().filter(|p| p["rot"] == 0.0).map(|p| (p["p"][1].as_f64().unwrap().round(), p["s"].as_str().unwrap().parse().unwrap())).collect();
    let row = level.iter().filter(|x| x.1 == 1790.0).map(|x| x.0).next().unwrap();
    assert_eq!(level.iter().filter(|x| x.0 == row).map(|x| x.1).sum::<f64>(), 12000.0, "{level:?}");
    // five doors and nine windows, a mark to each and a row of the table to each size
    let marks = words(&s, "A-MARK");
    assert_eq!(marks.iter().filter(|m| m.starts_with("Д-")).count(), 5, "{marks:?}");
    assert_eq!(marks.iter().filter(|m| m.starts_with("ОК-")).count(), 9, "{marks:?}");
    let counts: Vec<(String, u64)> = r["marks"].as_array().unwrap().iter().map(|m| (m["mark"].as_str().unwrap().to_string(), m["count"].as_u64().unwrap())).collect();
    assert_eq!(counts.iter().map(|c| c.1).sum::<u64>(), 14, "{counts:?}");
    // the rooms of the model with their areas
    let rooms: Vec<(String, f64)> = r["storeys"][0]["rooms"].as_array().unwrap().iter().map(|x| (x["name"].as_str().unwrap().to_string(), x["area"].as_f64().unwrap())).collect();
    assert_eq!(rooms.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Flur", "Buero", "Bad", "Schlafzimmer", "Wohnen", "Küche"]);
    assert!(words(&s, "A-ROOM").iter().any(|t| t == "22,07 м²"), "{:?}", words(&s, "A-ROOM"));
    // three doors swing, each through a quarter of a circle
    let ways = on(&s, "A-DOOR", "ARC");
    assert_eq!(ways.len(), 3);
    assert!(ways.iter().all(|a| ((a["a1"].as_f64().unwrap() - a["a0"].as_f64().unwrap()).rem_euclid(360.0) - 90.0).abs() < 1e-6));
}

#[test]
fn the_wall_is_open_where_a_door_is() {
    let m = model("data/ref_ifc/AC20-FZK-Haus.ifc");
    let (_, s) = sheet(&m, "open", json!({"op": "plan_sheet", "storey": "Erdgeschoss"}));
    let loops: Vec<Vec<[f64; 2]>> = on(&s, "A-WALL", "POLY")
        .iter()
        .map(|p| p["p"].as_array().unwrap().chunks(3).map(|c| [c[0].as_f64().unwrap(), c[1].as_f64().unwrap()]).collect())
        .collect();
    let solid = |p: [f64; 2]| cadbridge::fill::point_in_region(p, &loops);
    // the wall between the hall and the kitchen is whole, the door of the office is a gap from 1610 to 2495
    assert!(solid([1500.0, 4130.0]), "the wall itself");
    for a in on(&s, "A-DOOR", "ARC") {
        let (c, r, a0, a1) = (&a["c"], a["r"].as_f64().unwrap(), a["a0"].as_f64().unwrap().to_radians(), a["a1"].as_f64().unwrap().to_radians());
        let at = |t: f64| [c[0].as_f64().unwrap() + r * t.cos(), c[1].as_f64().unwrap() + r * t.sin()];
        // one end of the way of a door lies at the other jamb: between the two the wall is open
        let shut = [at(a0), at(a1)].into_iter().any(|q| {
            let mid = [(q[0] + c[0].as_f64().unwrap()) / 2.0, (q[1] + c[1].as_f64().unwrap()) / 2.0];
            let d = [(q[1] - c[1].as_f64().unwrap()) / r, (c[0].as_f64().unwrap() - q[0]) / r];
            [120.0, -120.0].iter().all(|k| !solid([mid[0] + d[0] * k, mid[1] + d[1] * k]))
        });
        assert!(shut, "{a}");
    }
}

/// No word of a sheet lies on another one.
#[test]
fn words_do_not_lie_on_each_other() {
    let m = model("data/ref_ifc/AC20-FZK-Haus.ifc");
    for (lang, scale) in [("ru", 100), ("en", 50), ("es", 100), ("zh", 100)] {
        let (_, s) = sheet(&m, lang, json!({"op": "plan_sheet", "lang": lang, "scale": scale}));
        let all: Vec<(&Value, [f64; 4])> = s["prims"].as_array().unwrap().iter().filter(|p| p["k"] == "TEXT").map(|p| (p, frame(p))).collect();
        assert!(all.len() > 60, "{lang}: {}", all.len());
        for (i, (p, a)) in all.iter().enumerate() {
            for (q, b) in &all[i + 1..] {
                let over = (a[2].min(b[2]) - a[0].max(b[0]), a[3].min(b[3]) - a[1].max(b[1]));
                assert!(over.0 < 5.0 || over.1 < 5.0, "{lang} 1:{scale}: {} lies on {}", p["s"], q["s"]);
            }
        }
    }
}

/// The axes of a model stand in circles, and the second row of dimensions goes from axis to axis.
#[test]
fn axes_have_their_circles_and_their_row() {
    let m = model("fixtures/rebar.ifc");
    let (r, s) = sheet(&m, "axes", json!({"op": "plan_sheet"}));
    assert_eq!(r["storeys"][0]["axes"], 5);
    let mut tags = words(&s, "A-GRID");
    tags.sort();
    assert_eq!(tags, ["1", "1", "2", "2", "A", "A", "B", "B", "R"]);
    let sizes = words(&s, "A-DIMS");
    assert!(sizes.iter().any(|x| x == "4000") && sizes.iter().any(|x| x == "3000"), "{sizes:?}");
}

#[test]
fn a_model_without_walls_has_no_plan() {
    let m = Doc(0);
    let id = m.call(json!({"op": "new_ifc", "name": "Empty"}))["session"].as_u64().unwrap();
    let r = Doc(id).ask(json!({"op": "plan_sheet"}));
    assert_eq!(r["error"]["reason"], "no_walls_for_plan", "{r}");
    let r = model("data/ref_ifc/AC20-FZK-Haus.ifc").ask(json!({"op": "plan_sheet", "scale": 0}));
    assert_eq!(r["error"]["reason"], "param_out_of_range", "{r}");
}
