// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The walls of a plan that somebody else drew. The plan is drawn here line by line, as programs draw them: two lines to a
// wall, broken at doors and windows, an arc for the way of a door, lines for glass; around it axes, a stair, columns and
// dimensions that are no walls.
use std::ffi::{CStr, CString};

use cadbridge::{cb_call, cb_close, cb_free_string};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

struct Plan {
    id: u64,
    edits: Vec<Value>,
}

impl Drop for Plan {
    fn drop(&mut self) {
        cb_close(self.id);
    }
}

impl Plan {
    fn new() -> Plan {
        let mut p = Plan { id: 0, edits: Vec::new() };
        p.id = p.call(json!({"op": "new_dxf"}))["session"].as_u64().unwrap();
        p
    }

    fn ask(&self, r: Value) -> Value {
        let c = CString::new(r.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(self.id, c.as_ptr()))).unwrap()
    }

    #[track_caller]
    fn call(&self, r: Value) -> Value {
        let v = self.ask(r.clone());
        assert_eq!(v["ok"], json!(true), "{r}: {v}");
        v["data"].clone()
    }

    fn add(&mut self, ty: &str, layer: &str, geom: Value) {
        self.edits.push(json!({"action": "add", "params": {"type": ty, "layer": layer, "geom": geom}}));
    }

    fn line(&mut self, layer: &str, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.add("LINE", layer, json!({"start": [x0, y0], "end": [x1, y1]}));
    }

    /// A piece of wall as an outline between two corners.
    fn wall(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        self.add("LWPOLYLINE", "A-WALL", json!({"pts": [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], "closed": true}));
    }

    fn done(&mut self) {
        let edits = std::mem::take(&mut self.edits);
        self.call(json!({"op": "edit_batch", "edits": edits}));
    }
}

/// A house of 10 by 8 m: outer walls of 300 mm, a wall of 120 mm that parts it, with a door of 900 mm in it; a window in
/// the south and one in the north, a door in the west.
fn house() -> Plan {
    let mut p = Plan::new();
    for l in ["A-WALL", "A-DOOR", "A-GLAZ", "AXES", "STAIR", "COLUMN", "TEXT"] {
        p.edits.push(json!({"action": "add_layer", "params": {"name": l}}));
    }
    // the outer faces and the inner ones, broken at the openings and closed there
    let ring = |p: &mut Plan, inset: f64| {
        let (a, b, c, d) = (inset, inset, 10000.0 - inset, 8000.0 - inset);
        // south: a window from 1500 to 3500
        p.line("A-WALL", a, b, 1500.0, b);
        p.line("A-WALL", 3500.0, b, c, b);
        // east
        p.line("A-WALL", c, b, c, d);
        // north: a window from 6000 to 7200; the inner face is broken by the wall that parts the house as well
        p.line("A-WALL", c, d, 7200.0, d);
        if inset > 0.0 {
            p.line("A-WALL", 6000.0, d, 5120.0, d);
            p.line("A-WALL", 5000.0, d, a, d);
        } else {
            p.line("A-WALL", 6000.0, d, a, d);
        }
        // west: a door from 5000 to 6000
        p.line("A-WALL", a, d, a, 6000.0);
        p.line("A-WALL", a, 5000.0, a, b);
    };
    ring(&mut p, 0.0);
    ring(&mut p, 300.0);
    for x in [1500.0, 3500.0] {
        p.line("A-WALL", x, 0.0, x, 300.0);
    }
    for x in [6000.0, 7200.0] {
        p.line("A-WALL", x, 7700.0, x, 8000.0);
    }
    for y in [5000.0, 6000.0] {
        p.line("A-WALL", 0.0, y, 300.0, y);
    }
    // the wall between the rooms with its door from 2000 to 2900
    p.wall(5000.0, 300.0, 5120.0, 2000.0);
    for x in [5000.0, 5120.0] {
        p.line("A-WALL", x, 2900.0, x, 7700.0);
    }
    p.line("A-WALL", 5000.0, 2900.0, 5120.0, 2900.0);
    p.line("A-DOOR", 5120.0, 2000.0, 6020.0, 2000.0);
    p.add("ARC", "A-DOOR", json!({"center": [5120, 2000], "radius": 900, "a0": 0, "a1": 90}));
    // the door in the west, its way drawn as a run of short pieces
    let way: Vec<[f64; 2]> = (0..=12).map(|i| (f64::from(i) * 7.5_f64).to_radians()).map(|a| [300.0 + 1000.0 * a.sin(), 5000.0 + 1000.0 * a.cos()]).collect();
    p.add("LWPOLYLINE", "A-DOOR", json!({"pts": way}));
    // glass
    for (x0, x1, y) in [(1500.0, 3500.0, 130.0), (1500.0, 3500.0, 170.0), (6000.0, 7200.0, 7830.0), (6000.0, 7200.0, 7870.0)] {
        p.line("A-GLAZ", x0, y, x1, y);
    }
    // no walls
    for x in [150.0, 5060.0, 9850.0] {
        p.line("AXES", x, -3000.0, x, 11000.0);
    }
    for i in 0..12 {
        let y = 3500.0 + 280.0 * f64::from(i);
        p.line("STAIR", 7000.0, y, 8000.0, y);
    }
    p.add("LWPOLYLINE", "COLUMN", json!({"pts": [[8800, 1000], [9200, 1000], [9200, 1400], [8800, 1400]], "closed": true}));
    p.add("TEXT", "TEXT", json!({"at": [1500, 4000], "height": 250, "text": "101 Kitchen"}));
    p.add("TEXT", "TEXT", json!({"at": [1500, 3600], "height": 200, "text": "34.8 m2"}));
    p.add("TEXT", "TEXT", json!({"at": [6200, 1500], "height": 250, "text": "Bedroom"}));
    p.done();
    p
}

fn widths(v: &Value) -> Vec<i64> {
    let mut w: Vec<i64> = v.as_array().unwrap().iter().map(|x| x["width_mm"].as_f64().unwrap() as i64).collect();
    w.sort_unstable();
    w
}

#[test]
fn the_walls_openings_and_rooms_of_a_plan_are_found() {
    let p = house();
    let r = p.call(json!({"op": "find_walls"}));
    assert_eq!(r["layers"], json!(["A-WALL"]), "the layer that says that it is one of walls");
    let mut thick: Vec<i64> = r["walls"].as_array().unwrap().iter().map(|w| w["thickness_mm"].as_f64().unwrap() as i64).collect();
    thick.sort_unstable();
    assert_eq!(thick, [120, 300, 300, 300, 300], "{}", r["walls"]);
    assert_eq!((widths(&r["doors"]), widths(&r["windows"])), (vec![900, 1000], vec![1200, 2000]));
    assert!(r["doors"].as_array().unwrap().iter().chain(r["windows"].as_array().unwrap()).all(|o| o["sure"] == true), "{r}");
    // between the faces: 4.7 x 7.4 and 4.58 x 7.4 m
    let mut rooms: Vec<&Value> = r["rooms"].as_array().unwrap().iter().collect();
    rooms.sort_by_key(|x| std::cmp::Reverse((x["area_m2"].as_f64().unwrap() * 100.0) as i64));
    let of: Vec<(f64, &str, &str)> = rooms.iter().map(|x| (x["area_m2"].as_f64().unwrap(), x["name"].as_str().unwrap(), x["kind"].as_str().unwrap())).collect();
    assert_eq!(of, [(34.78, "Kitchen", "kitchen"), (33.89, "Bedroom", "bedroom")]);
    // the outline of a room goes along the middle lines of its walls
    let mut pts: Vec<(i64, i64)> = rooms[0]["pts"].as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap().round() as i64, p[1].as_f64().unwrap().round() as i64)).collect();
    pts.sort_unstable();
    assert_eq!(pts, [(150, 150), (150, 7850), (5060, 150), (5060, 7850)]);
    // a touch on another layer finds no walls there, and says so
    let r = p.ask(json!({"op": "find_walls", "layers": ["AXES"]}));
    assert_eq!(r["error"]["reason"], "no_walls_found", "{r}");
    let r = p.ask(json!({"op": "find_walls", "layers": ["NOTHING"]}));
    assert_eq!(r["error"]["reason"], "no_such_layer", "{r}");
}

/// The proposals go into a house sketch as they are, and the sketch reads back with them.
#[test]
fn what_is_found_becomes_a_sketch() {
    let p = house();
    let r = p.call(json!({"op": "find_walls"}));
    let mut s = Plan { id: 0, edits: Vec::new() };
    s.id = s.call(json!({"op": "new_dxf", "template": "house_sketch"}))["session"].as_u64().unwrap();
    for x in r["rooms"].as_array().unwrap() {
        s.edits.push(json!({"action": "sketch_add", "params": {"item": "room", "pts": x["pts"], "name": x["name"], "kind": x["kind"]}}));
    }
    for (list, item) in [("doors", "door"), ("windows", "window")] {
        for x in r[list].as_array().unwrap() {
            s.edits.push(json!({"action": "sketch_add", "params": {"item": item, "at": x["at"], "width": x["width"]}}));
        }
    }
    s.done();
    let back = s.call(json!({"op": "sketch"}));
    assert_eq!((back["rooms"].as_array().unwrap().len(), back["openings"].as_array().unwrap().len()), (2, 4), "{back}");
    let wrong: Vec<&Value> = back["issues"].as_array().unwrap().iter().filter(|i| i["level"] == "error" || i["code"] == "sketch-opening-off-wall" || i["code"] == "sketch-room-overlap").collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}
