// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The tools that change a drawing: trim, extend, corners, parallels, joining and stretching, many objects at once, words and
// counts. Every answer is checked against geometry that is known beforehand, and the files against what was drawn.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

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

type P = [f64; 2];

fn far(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-6 * b.abs().max(1.0), "{a} is not {b}");
}

fn pt(v: &Value) -> P {
    [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
}

fn list(v: &Value) -> Vec<String> {
    v.as_array().unwrap_or_else(|| panic!("a list: {v}")).iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

impl Doc {
    fn open(path: &Path) -> Doc {
        let id = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr()));
        Doc(id.parse().unwrap_or_else(|_| panic!("{}: {id}", path.display())))
    }

    fn ask(&self, mut request: Value) -> Value {
        request["session"] = json!(self.0);
        request["max_reply_bytes"] = json!(0);
        let request = CString::new(request.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(self.0, request.as_ptr()))).unwrap()
    }

    #[track_caller]
    fn call(&self, request: Value) -> Value {
        let reply = self.ask(request.clone());
        assert_eq!(reply["ok"], json!(true), "{request}: {reply}");
        reply["data"].clone()
    }

    #[track_caller]
    fn edit(&self, action: &str, params: Value) -> Value {
        self.call(json!({"op": "edit", "action": action, "params": params}))
    }

    #[track_caller]
    fn many(&self, action: &str, targets: &[String], params: Value) -> Value {
        self.call(json!({"op": "edit", "action": action, "targets": targets, "params": params}))
    }

    /// The reason of a refusal.
    #[track_caller]
    fn refused(&self, mut request: Value) -> Value {
        request["op"] = json!("edit");
        let reply = self.ask(request.clone());
        assert_eq!(reply["ok"], json!(false), "{request}: {reply}");
        reply["error"].clone()
    }

    #[track_caller]
    fn add(&self, ty: &str, geom: Value) -> String {
        let r = self.edit("add", json!({"type": ty, "geom": geom, "layer": "WALLS"}));
        r["h"].as_str().unwrap().to_string()
    }

    fn line(&self, a: P, b: P) -> String {
        self.add("LINE", json!({"start": a, "end": b}))
    }

    #[track_caller]
    fn geom(&self, h: &str) -> Value {
        self.call(json!({"op": "get", "handle": h}))
    }

    fn all(&self) -> Vec<String> {
        list(&self.call(json!({"op": "select"}))["handles"])
    }

    fn length(&self, h: &str) -> f64 {
        let m = self.call(json!({"op": "measure", "handle": h}));
        m["length"].as_f64().or(m["perimeter"].as_f64()).unwrap()
    }

    fn total(&self) -> f64 {
        self.call(json!({"op": "select"}))["length"].as_f64().unwrap_or(0.0)
    }

    fn undo(&self) {
        self.call(json!({"op": "undo"}));
    }

    /// How far a point is from an object.
    fn off(&self, h: &str, p: P) -> f64 {
        let hits = self.call(json!({"op": "pick_at", "x": p[0], "y": p[1], "tol": 1e6}));
        let hit = hits["hits"].as_array().unwrap().iter().find(|x| x["h"] == h).cloned();
        hit.map_or(f64::INFINITY, |x| x["dist"].as_f64().unwrap())
    }
}

struct Files(PathBuf);

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Files {
    fn new(name: &str) -> Files {
        let dir = std::env::temp_dir().join(format!("sikkatu-tools-2d-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Files(dir)
    }

    /// A drawing in millimetres of these objects (DXF text), with these blocks.
    fn drawing(&self, blocks: &str, entities: &str) -> Doc {
        let layer = |name: &str, flags: u8| format!("0\nLAYER\n2\n{name}\n70\n{flags}\n62\n7\n6\nCONTINUOUS\n");
        let layers = layer("0", 0) + &layer("WALLS", 0) + &layer("SHUT", 4) + &layer("COLD", 1);
        let text = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n9\n$INSUNITS\n70\n4\n9\n$HANDSEED\n5\n1000\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n4\n{layers}0\nENDTAB\n0\nENDSEC\n\
             0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        );
        let path = self.0.join("in.dxf");
        std::fs::write(&path, text).unwrap();
        Doc::open(&path)
    }

    fn empty(&self) -> Doc {
        self.drawing("", "")
    }

    /// The drawing as another program gets it: written as DXF and as DWG and read back.
    #[track_caller]
    fn same_after_saving(&self, d: &Doc) {
        let was = d.call(json!({"op": "select"}));
        for (op, name) in [("save_as_dxf", "out.dxf"), ("save_as_dwg", "out.dwg")] {
            let path = self.0.join(name);
            d.call(json!({"op": op, "path": path}));
            let now = Doc::open(&path).call(json!({"op": "select"}));
            assert_eq!(now["by_type"], was["by_type"], "{name}");
            for k in ["length", "area"] {
                near(now[k].as_f64().unwrap_or(0.0), was[k].as_f64().unwrap_or(0.0));
            }
        }
    }
}

const OLD: &str = "0\nPOLYLINE\n8\nWALLS\n66\n1\n70\n1\n10\n0\n20\n0\n30\n0\n0\nVERTEX\n8\nWALLS\n10\n0\n20\n0\n30\n0\n0\nVERTEX\n8\nWALLS\n10\n4000\n20\n0\n30\n0\n42\n1\n0\nVERTEX\n8\nWALLS\n10\n4000\n20\n3000\n30\n0\n0\nVERTEX\n8\nWALLS\n10\n0\n20\n3000\n30\n0\n0\nSEQEND\n8\nWALLS\n";

/// An arc and a polyline that another program mirrored: they are seen from below, and x runs the other way in them.
const FLIPPED: &str = "0\nARC\n8\nWALLS\n10\n-100\n20\n0\n30\n0\n40\n50\n50\n0\n51\n90\n210\n0\n220\n0\n230\n-1\n\
    0\nPOLYLINE\n8\nWALLS\n66\n1\n70\n0\n10\n0\n20\n0\n30\n0\n210\n0\n220\n0\n230\n-1\n0\nVERTEX\n8\nWALLS\n10\n-200\n20\n0\n30\n0\n42\n-1\n0\nVERTEX\n8\nWALLS\n10\n-300\n20\n0\n30\n0\n0\nVERTEX\n8\nWALLS\n10\n-300\n20\n200\n30\n0\n0\nSEQEND\n8\nWALLS\n";

fn tap(p: P) -> Value {
    json!({"path": [p], "tol": 2.0})
}

#[test]
fn a_tap_cuts_a_line_between_its_crossings() {
    let f = Files::new("trim");
    let d = f.empty();
    let h = d.line([0.0, 0.0], [100.0, 0.0]);
    d.line([30.0, -50.0], [30.0, 50.0]);
    d.line([70.0, -50.0], [70.0, 50.0]);
    let r = d.edit("trim", tap([50.0, 0.5]));
    assert_eq!((list(&r["changed"]), list(&r["created"]).len()), (vec![h.clone()], 1));
    let rest = list(&r["created"])[0].clone();
    near(d.length(&h), 30.0);
    near(d.length(&rest), 30.0);
    assert_eq!(d.geom(&rest)["layer"], "WALLS", "the other half looks like the line it was");
    assert_eq!(pt(&d.geom(&rest)["geom"]["start"]), [70.0, 0.0]);
    // what is left of it has nothing more to be cut at: it goes as a whole
    let r = d.edit("trim", tap([99.0, 0.0]));
    assert_eq!((list(&r["deleted"]), &r["whole"]), (vec![rest], &json!(1)));
    d.undo();
    d.undo();
    near(d.length(&h), 100.0);
    // the way of a finger cuts all that it crosses
    let r = d.edit("trim", json!({"path": [[20.0, 40.0], [80.0, 40.0]], "tol": 2.0}));
    assert_eq!(r["trimmed"], 2);
    near(d.total(), 200.0);
    assert_eq!(d.refused(json!({"action": "trim", "params": tap([500.0, 500.0])}))["reason"], "nothing_there");
    f.same_after_saving(&d);
}

#[test]
fn circles_arcs_and_polylines_are_cut_where_they_are_crossed() {
    let f = Files::new("trim-round");
    let d = f.drawing("", &(OLD.to_string() + FLIPPED));
    let all = d.all();
    let (old, arc, flipped) = (all[0].clone(), all[1].clone(), all[2].clone());
    // a circle over a line leaves the lower half, as an arc
    let ring = d.add("CIRCLE", json!({"center": [10000.0, 0.0], "radius": 500.0}));
    d.line([9000.0, 0.0], [11000.0, 0.0]);
    d.edit("trim", tap([10000.0, 500.0]));
    let g = d.geom(&ring);
    assert_eq!((&g["ty"], &g["layer"]), (&json!("ARC"), &json!("WALLS")));
    near(g["geom"]["a0"].as_f64().unwrap(), 180.0);
    near(g["geom"]["a1"].as_f64().unwrap() % 360.0, 0.0);
    // the old polyline is cut open at its round side, and the bow that stays keeps its form
    near(d.length(&old), 4000.0 * 2.0 + 3000.0 + 1500.0 * std::f64::consts::PI);
    d.line([4000.0, 1500.0], [6000.0, 1500.0]);
    d.line([2000.0, 2500.0], [2000.0, 3500.0]);
    d.edit("trim", tap([4000.0 + 1500.0 * 0.5f64.sqrt(), 1500.0 + 1500.0 * 0.5f64.sqrt()]));
    let g = d.geom(&old);
    assert_eq!(g["ty"], "POLYLINE2D", "it stays what it was");
    near(d.length(&old), 2000.0 + 3000.0 + 4000.0 + 750.0 * std::f64::consts::PI);
    // seen from below: the arc runs over the left upper quarter round (100, 0) and is cut at its middle
    near(d.off(&arc, [50.0, 0.0]), 0.0);
    d.line([100.0, 0.0], [0.0, 100.0]);
    let (s, c) = 0.1f64.sin_cos();
    d.edit("trim", tap([100.0 - 50.0 * c, 50.0 * s]));
    near(d.length(&arc), 50.0 * std::f64::consts::FRAC_PI_4);
    near(d.off(&arc, [100.0, 50.0]), 0.0);
    near(d.off(&flipped, [250.0, -50.0]).min(d.off(&flipped, [250.0, 50.0])), 0.0);
    let below = d.off(&flipped, [250.0, -50.0]) < 1.0;
    let y = if below { -1.0 } else { 1.0 };
    d.line([250.0, 0.0], [250.0, 100.0 * y]);
    d.edit("trim", tap([250.0 - 50.0 * 0.5f64.sqrt(), 50.0 * 0.5f64.sqrt() * y]));
    near(d.length(&flipped), 200.0 + 25.0 * std::f64::consts::PI);
    near(d.off(&flipped, [300.0, 200.0]), 0.0);
    f.same_after_saving(&d);
}

#[test]
fn a_cut_of_a_closed_line_may_run_over_its_beginning() {
    let f = Files::new("trim-over");
    let d = f.empty();
    let h = d.add("RECT", json!({"p1": [0.0, 0.0], "p2": [100.0, 100.0]}));
    d.line([50.0, -10.0], [50.0, 10.0]);
    d.line([-10.0, 50.0], [10.0, 50.0]);
    // the corner where the outline begins lies between the two crossings
    d.edit("trim", tap([20.0, 0.0]));
    let g = d.geom(&h)["geom"].clone();
    assert_eq!(g["closed"], false);
    near(d.length(&h), 300.0);
    near(d.off(&h, [0.0, 0.0]), 50.0);
    // a closed line that is crossed once has no other end to be cut at
    let one = d.add("CIRCLE", json!({"center": [500.0, 0.0], "radius": 50.0}));
    d.line([500.0, 0.0], [600.0, 0.0]);
    let r = d.edit("trim", tap([450.0, 0.0]));
    assert_eq!(list(&r["deleted"]), [one]);
}

#[test]
fn splines_and_ellipses_keep_the_form_of_what_stays() {
    let f = Files::new("trim-free");
    let spline = "0\nSPLINE\n8\nWALLS\n70\n8\n71\n3\n72\n9\n73\n5\n74\n0\n40\n0\n40\n0\n40\n0\n40\n0\n40\n1\n40\n2\n40\n2\n40\n2\n40\n2\n10\n0\n20\n0\n30\n0\n10\n100\n20\n200\n30\n0\n10\n200\n20\n-200\n30\n0\n10\n300\n20\n200\n30\n0\n10\n400\n20\n0\n30\n0\n";
    let d = f.drawing("", spline);
    let h = d.all()[0].clone();
    let whole = d.length(&h);
    // where the uncut curve runs
    let at: Vec<P> = (0..40).map(|i| 5.0 + 390.0 * f64::from(i) / 39.0).map(|x| (0..4000).map(|k| [x, -200.0 + 0.1 * f64::from(k)]).min_by(|a, b| d.off(&h, *a).total_cmp(&d.off(&h, *b))).unwrap()).take(3).collect();
    d.line([200.0, -500.0], [200.0, 500.0]);
    d.edit("trim", tap(at[0]));
    near(d.length(&h), whole / 2.0);
    let e = d.add("ELLIPSE", json!({"center": [1000.0, 0.0], "major": [200.0, 0.0], "ratio": 0.5}));
    let whole = d.length(&e);
    d.line([1000.0, -500.0], [1000.0, 500.0]);
    d.edit("trim", tap([800.0, 0.0]));
    near(d.length(&e), whole / 2.0);
    assert!(d.off(&e, [1200.0, 0.0]) < 0.5);
    // a DWG keeps the points that a curve was drawn through, and no net
    let through = "0\nSPLINE\n8\nWALLS\n70\n8\n71\n3\n74\n4\n11\n0\n21\n0\n31\n0\n11\n100\n21\n80\n31\n0\n11\n200\n21\n-80\n31\n0\n11\n300\n21\n0\n31\n0\n";
    let t = f.drawing("", through);
    let h = t.all()[0].clone();
    let whole = t.length(&h);
    t.line([100.0, -500.0], [100.0, 500.0]);
    t.edit("trim", json!({"path": [[0.0, 0.0]], "tol": 1.0}));
    assert!(t.off(&h, [100.0, 80.0]) < 0.1 && t.off(&h, [300.0, 0.0]) < 0.1 && t.length(&h) < 0.8 * whole);
    f.same_after_saving(&t);
    f.same_after_saving(&d);
}

#[test]
fn a_part_of_a_block_stops_a_cut_and_is_not_cut() {
    let f = Files::new("trim-block");
    let block = "0\nBLOCK\n8\n0\n2\nPOST\n70\n0\n10\n0\n20\n0\n30\n0\n0\nLINE\n8\n0\n10\n0\n20\n-50\n30\n0\n11\n0\n21\n50\n31\n0\n0\nENDBLK\n8\n0\n";
    let d = f.drawing(block, "0\nINSERT\n8\nWALLS\n2\nPOST\n10\n60\n20\n0\n30\n0\n0\nTEXT\n8\nWALLS\n10\n20\n20\n-5\n30\n0\n40\n10\n1\nHALL\n0\nLINE\n8\nSHUT\n10\n0\n20\n-90\n30\n0\n11\n100\n21\n-90\n31\n0\n");
    let h = d.line([0.0, 0.0], [100.0, 0.0]);
    d.edit("trim", tap([10.0, 0.0]));
    near(d.length(&h), 40.0); // the word on the line stops nothing
    let why = |p: P| d.refused(json!({"action": "trim", "params": tap(p)}))["reason"].clone();
    assert_eq!(why([60.0, 40.0]), "inside_block");
    assert_eq!(why([25.0, 0.0]), "not_a_line");
    assert_eq!(why([50.0, -90.0]), "layer_locked");
}

#[test]
fn a_line_is_drawn_on_to_the_next_one() {
    let f = Files::new("extend");
    let d = f.empty();
    let h = d.line([0.0, 0.0], [50.0, 0.0]);
    d.line([80.0, -50.0], [80.0, 50.0]);
    d.line([120.0, -50.0], [120.0, 50.0]);
    let plan = d.call(json!({"op": "preview", "action": "extend", "params": tap([45.0, 0.0])}));
    assert_eq!(plan["come"], json!([{"k": "line", "p": [50.0, 0.0, 80.0, 0.0]}]));
    d.edit("extend", tap([45.0, 0.0]));
    near(d.length(&h), 80.0);
    d.edit("extend", tap([60.0, 0.0])); // from where it is now to the next one
    near(d.length(&h), 120.0);
    assert_eq!(d.refused(json!({"action": "extend", "params": tap([5.0, 0.0])}))["reason"], "nothing_to_meet");
    // an arc goes round, a polyline with its last piece, straight or round
    let a = d.add("ARC", json!({"center": [0.0, 500.0], "radius": 100.0, "a0": 0.0, "a1": 45.0}));
    d.line([-200.0, 500.0], [-50.0, 500.0]);
    d.edit("extend", tap([75.0, 566.0]));
    near(d.length(&a), 100.0 * std::f64::consts::PI);
    let p = d.add("LWPOLYLINE", json!({"pts": [[1000.0, 0.0], [1100.0, 0.0, (std::f64::consts::PI / 8.0).tan()], [1200.0, 100.0], ]}));
    d.line([1000.0, 200.0], [1200.0, 200.0]);
    d.edit("extend", tap([1190.0, 60.0]));
    near(d.length(&p), 100.0 + 100.0 * std::f64::consts::PI);
    // a closed line has no end
    d.add("CIRCLE", json!({"center": [5000.0, 0.0], "radius": 50.0}));
    assert_eq!(d.refused(json!({"action": "extend", "params": tap([5050.0, 0.0])}))["reason"], "closed");
    f.same_after_saving(&d);
}

#[test]
fn two_lines_are_brought_to_a_corner() {
    let f = Files::new("corner");
    let d = f.empty();
    let (a, b) = (d.line([10.0, 0.0], [100.0, 0.0]), d.line([0.0, 10.0], [0.0, 100.0]));
    let at = |make: Value| {
        let mut p = json!({"at": [4.0, 4.0], "tol": 15.0});
        p.as_object_mut().unwrap().extend(make.as_object().unwrap().clone());
        p
    };
    // sharp: the two are drawn on until they meet
    d.edit("fillet", at(json!({"radius": 0.0})));
    near(d.length(&a), 100.0);
    near(d.length(&b), 100.0);
    // round: the arc touches both, and leaves them where it does
    let r = d.edit("fillet", at(json!({"radius": 20.0})));
    let arc = list(&r["created"])[0].clone();
    near(d.length(&a), 80.0);
    near(d.length(&arc), 10.0 * std::f64::consts::PI);
    assert_eq!(pt(&d.geom(&arc)["geom"]["center"]), [20.0, 20.0]);
    assert_eq!(d.geom(&arc)["layer"], "WALLS");
    d.undo();
    let r = d.refused(json!({"action": "fillet", "params": at(json!({"radius": 101.0}))}));
    assert_eq!(r["reason"], "too_big");
    near(r["details"]["most"].as_f64().unwrap(), 100.0);
    assert!(r["msg"].as_str().unwrap().ends_with("at most 100"), "{r}");
    // straight, with two distances
    let r = d.edit("chamfer", at(json!({"distance": 30.0, "distance2": 40.0})));
    near(d.length(&list(&r["created"])[0]), 50.0);
    d.undo();
    // of two lines that cross, the sides under the finger stay
    let (c, e) = (d.line([200.0, 0.0], [300.0, 0.0]), d.line([250.0, -50.0], [250.0, 50.0]));
    d.edit("fillet", json!({"first": [290.0, 0.0], "second": [250.0, 40.0], "tol": 5.0, "radius": 10.0}));
    near(d.off(&c, [300.0, 0.0]), 0.0);
    near(d.length(&c), 40.0);
    near(d.off(&e, [250.0, 50.0]), 0.0);
    near(d.length(&e), 40.0);
    // parallel lines have no corner
    d.line([0.0, -200.0], [100.0, -200.0]);
    d.line([0.0, -210.0], [100.0, -210.0]);
    let r = d.refused(json!({"action": "fillet", "params": {"first": [50.0, -200.0], "second": [50.0, -210.0], "tol": 3.0, "radius": 1.0}}));
    assert_eq!(r["reason"], "no_corner");
    f.same_after_saving(&d);
}

#[test]
fn the_corners_of_a_polyline_are_rounded_one_or_all() {
    let f = Files::new("corners");
    let d = f.empty();
    let h = d.add("RECT", json!({"p1": [0.0, 0.0], "p2": [100.0, 60.0]}));
    let lost = |r: f64| (2.0 - std::f64::consts::FRAC_PI_2) * r;
    d.edit("fillet", json!({"at": [1.0, 1.0], "tol": 5.0, "radius": 10.0}));
    near(d.length(&h), 320.0 - lost(10.0));
    d.undo();
    let r = d.call(json!({"op": "edit", "action": "fillet", "target": h, "params": {"radius": 10.0}}));
    assert_eq!((&r["corners"], &r["left"]), (&json!(4), &json!(0)));
    near(d.length(&h), 320.0 - 4.0 * lost(10.0));
    let area = d.call(json!({"op": "measure", "handle": h}))["area"].as_f64().unwrap();
    near(area, 6000.0 - (4.0 - std::f64::consts::PI) * 100.0);
    d.undo();
    // thirty is half of the short side: the two ends meet and nothing is left between them
    d.call(json!({"op": "edit", "action": "fillet", "target": h, "params": {"radius": 30.0}}));
    near(d.length(&h), 80.0 + 60.0 * std::f64::consts::PI);
    d.undo();
    let r = d.call(json!({"op": "edit", "action": "chamfer", "target": h, "params": {"distance": 10.0}}));
    assert_eq!(r["corners"], 4);
    near(d.length(&h), 320.0 - 4.0 * (20.0 - 10.0 * 2f64.sqrt()));
    d.undo();
    // one corner is round already: the ends of its arc are no corners, and the other three are rounded
    d.edit("fillet", json!({"at": [1.0, 1.0], "tol": 5.0, "radius": 10.0}));
    let all = json!({"op": "edit", "action": "fillet", "target": h, "params": {"radius": 10.0}});
    let mut look = all.clone();
    look["op"] = json!("preview");
    assert_eq!(d.call(look)["come"].as_array().unwrap().len(), 3);
    assert_eq!(d.call(all.clone())["corners"], 3);
    near(d.length(&h), 320.0 - 4.0 * lost(10.0));
    assert_eq!(d.refused(all)["msg"], "this object has no corners");
    let r = d.refused(json!({"action": "fillet", "params": {"at": [10.0, 0.0], "tol": 5.0, "radius": 2.0}}));
    assert_eq!(r["reason"], "no_corner");
    d.undo();
    d.undo();
    // a radius that only some corners take: these are rounded, the others are counted
    let l = d.add("LWPOLYLINE", json!({"pts": [[0.0, 500.0], [100.0, 500.0], [100.0, 505.0], [200.0, 505.0], [200.0, 600.0]]}));
    let r = d.call(json!({"op": "edit", "action": "fillet", "target": l, "params": {"radius": 20.0}}));
    assert_eq!((&r["corners"], &r["left"]), (&json!(1), &json!(2)));
    f.same_after_saving(&d);
}

#[test]
fn a_round_corner_touches_lines_and_arcs() {
    let f = Files::new("corner-arc");
    let d = f.empty();
    // a line and an arc that it runs into
    let a = d.add("ARC", json!({"center": [0.0, 0.0], "radius": 100.0, "a0": 0.0, "a1": 90.0}));
    let l = d.line([0.0, 0.0], [100.0, 0.0]);
    let r = d.edit("fillet", json!({"first": [50.0, 0.0], "second": [70.0, 72.0], "tol": 5.0, "radius": 20.0}));
    let arc = list(&r["created"])[0].clone();
    let g = d.geom(&arc)["geom"].clone();
    let c = pt(&g["center"]);
    // inside of the big arc, above the line, twenty from both
    near(c[1], 20.0);
    near(far(c, [0.0, 0.0]), 80.0);
    let turn = 0.25f64.asin();
    near(d.length(&a), 100.0 * (std::f64::consts::FRAC_PI_2 - turn));
    near(d.length(&l), 80.0 * turn.cos());
}

#[test]
fn a_parallel_line_goes_to_the_side_of_the_finger() {
    let f = Files::new("offset");
    let d = f.drawing("", OLD);
    let old = d.all()[0].clone();
    let one = |target: &str, params: Value| d.call(json!({"op": "edit", "action": "offset", "target": target, "params": params}));
    let r = one(&old, json!({"distance": 100.0, "side": [2000.0, 1500.0]}));
    let made = list(&r["created"])[0].clone();
    let m = d.call(json!({"op": "measure", "handle": made}));
    assert_eq!(m["type"], "POLYLINE2D");
    near(m["perimeter"].as_f64().unwrap(), 2.0 * 3900.0 + 2800.0 + 1400.0 * std::f64::consts::PI);
    // through a point, outside: the distance is the one of the point
    let r = one(&old, json!({"through": [2000.0, -250.0]}));
    near(r["distance"].as_f64().unwrap(), 250.0);
    // three lines, each a step further
    let l = d.line([0.0, 9000.0], [1000.0, 9000.0]);
    let r = one(&l, json!({"distance": 200.0, "side": [0.0, 9900.0], "count": 3}));
    let ys: Vec<f64> = list(&r["created"]).iter().map(|h| pt(&d.geom(h)["geom"]["start"])[1]).collect();
    assert_eq!(ys, [9200.0, 9400.0, 9600.0]);
    // a circle, inside and out of its place
    let c = d.add("CIRCLE", json!({"center": [0.0, -5000.0], "radius": 500.0}));
    let r = one(&c, json!({"distance": 100.0, "side": [0.0, -5000.0], "erase": true}));
    near(d.geom(&list(&r["created"])[0])["geom"]["radius"].as_f64().unwrap(), 400.0);
    assert_eq!(list(&r["deleted"]), [c]);
    let c = list(&r["created"])[0].clone();
    assert_eq!(d.refused(json!({"action": "offset", "target": c, "params": {"distance": 500.0, "side": [0.0, -5000.0]}}))["reason"], "too_far");
    let e = d.add("ELLIPSE", json!({"center": [1000.0, 0.0], "major": [200.0, 0.0], "ratio": 0.5}));
    assert_eq!(d.refused(json!({"action": "offset", "target": e, "params": {"through": [0.0, 0.0]}}))["reason"], "not_a_line");
    f.same_after_saving(&d);
}

#[test]
fn lines_with_common_ends_become_one() {
    let f = Files::new("join");
    let d = f.empty();
    let corners = [[0.0, 0.0], [400.0, 0.0], [400.0, 300.0], [0.0, 300.0]];
    let mut all: Vec<String> = (0..4).map(|i| if i % 2 == 0 { d.line(corners[i], corners[(i + 1) % 4]) } else { d.line(corners[(i + 1) % 4], corners[i]) }).collect();
    all.swap(1, 3);
    let far_one = d.line([1000.0, 0.0], [2000.0, 0.0]);
    all.push(far_one.clone());
    let r = d.many("join", &all, json!({}));
    assert_eq!((list(&r["created"]).len(), list(&r["deleted"]).len(), &r["left"]), (1, 4, &json!(1)));
    let m = d.call(json!({"op": "measure", "handle": list(&r["created"])[0]}));
    assert_eq!((&m["type"], &m["closed"], &m["area"]), (&json!("LWPOLYLINE"), &json!(true), &json!(120000.0)));
    d.undo();
    // a gap that is allowed is closed; an arc keeps its bow; two pieces of one line are one
    let (a, b) = (d.line([0.0, 1000.0], [100.0, 1000.0]), d.line([104.0, 1000.0], [200.0, 1000.0]));
    let c = d.add("ARC", json!({"center": [200.0, 1050.0], "radius": 50.0, "a0": 270.0, "a1": 90.0}));
    assert_eq!(d.refused(json!({"action": "join", "targets": [a, b]}))["reason"], "ends_apart");
    let r = d.many("join", &[a, b, c], json!({"gap": 5.0}));
    let g = d.geom(&list(&r["created"])[0])["geom"].clone();
    assert_eq!(g["pts"].as_array().unwrap().len(), 3, "{g}");
    near(d.length(&list(&r["created"])[0]), 200.0 + 50.0 * std::f64::consts::PI);
    f.same_after_saving(&d);
}

#[test]
fn a_frame_carries_what_lies_in_it_and_stretches_the_rest() {
    let f = Files::new("stretch");
    let d = f.empty();
    let room = d.add("RECT", json!({"p1": [0.0, 0.0], "p2": [4000.0, 3000.0]}));
    let wall = d.line([-1000.0, 3000.0], [4000.0, 3000.0]);
    let door = d.add("CIRCLE", json!({"center": [4000.0, 1500.0], "radius": 100.0}));
    let apart = d.add("CIRCLE", json!({"center": [500.0, 1500.0], "radius": 100.0}));
    let dim = d.add("DIMENSION", json!({"kind": "aligned", "p1": [0.0, 0.0], "p2": [4000.0, 0.0], "offset": -500.0}));
    let r = d.edit("stretch", json!({"box": [3500.0, -100.0, 4500.0, 3500.0], "dx": 1200.0, "dy": 0.0}));
    assert_eq!(r["stretched"], 4);
    assert!(!list(&r["changed"]).contains(&apart));
    let m = d.call(json!({"op": "measure", "handle": room}));
    near(m["area"].as_f64().unwrap(), 5200.0 * 3000.0);
    near(d.length(&wall), 6200.0);
    assert_eq!(pt(&d.geom(&door)["geom"]["center"]), [5200.0, 1500.0]);
    let text = d.call(json!({"op": "find_text", "text": "5200"}));
    assert_eq!((&text["count"], &text["hits"][0]["h"], &text["hits"][0]["measured"]), (&json!(1), &json!(dim), &json!(true)));
    f.same_after_saving(&d);
    d.undo();
    near(d.length(&wall), 5000.0);
    // only the named ones
    d.many("stretch", std::slice::from_ref(&wall), json!({"box": [3500.0, -100.0, 4500.0, 3500.0], "dx": 10.0}));
    near(d.length(&wall), 5010.0);
    near(d.length(&room), 14000.0);
    assert_eq!(d.refused(json!({"action": "stretch", "params": {"box": [9e5, 9e5, 9.1e5, 9.1e5], "dx": 1.0}}))["reason"], "nothing_there");
}

#[test]
fn many_objects_are_changed_in_one_step() {
    let f = Files::new("many");
    let d = f.empty();
    let all = [d.line([0.0, 0.0], [100.0, 0.0]), d.line([200.0, 0.0], [300.0, 0.0]), d.add("TEXT", json!({"at": [0.0, 50.0], "height": 10.0, "text": "HALL"}))];
    let steps = d.call(json!({"op": "history"}))["entries"].as_array().unwrap().len();
    d.many("move", &all, json!({"dx": 0.0, "dy": 1000.0}));
    assert_eq!(d.call(json!({"op": "history"}))["entries"].as_array().unwrap().len(), steps + 1);
    // they turn as one, about the middle of them all
    d.many("move", &all, json!({"dx": 0.0, "dy": -1000.0}));
    d.many("rotate", &all[..2], json!({"deg": 180.0}));
    assert_eq!(pt(&d.geom(&all[0])["geom"]["end"]).map(f64::round), [200.0, 0.0]);
    d.undo();
    d.many("scale", &all[..2], json!({"factor": 2.0}));
    near(pt(&d.geom(&all[0])["geom"]["start"])[0], -150.0);
    d.undo();
    let r = d.many("clone", &all, json!({"dx": 0.0, "dy": 500.0, "count": 2}));
    assert_eq!(list(&r["new_handles"]).len(), 6);
    d.many("set_layer", &all, json!({"layer": "NEW"}));
    assert_eq!(d.call(json!({"op": "select", "layers": ["NEW"]}))["count"], 3);
    let r = d.many("mirror", &all, json!({"p1": [0.0, 0.0], "p2": [0.0, 1.0], "keep": true}));
    assert_eq!(list(&r["created"]).len(), 3);
    // what cannot be taken apart stays
    let rect = d.add("RECT", json!({"p1": [0.0, 0.0], "p2": [10.0, 10.0]}));
    let r = d.many("explode", &[all[0].clone(), rect], json!({}));
    assert_eq!((&r["count"], &r["left"], list(&r["created"]).len()), (&json!(1), &json!(1), 4));
    let r = d.many("delete", &all, json!({}));
    assert_eq!(list(&r["deleted"]), all);
    assert_eq!(d.refused(json!({"action": "delete", "targets": all}))["code"], "not_found");
    assert_eq!(d.refused(json!({"action": "set_text", "targets": all, "params": {"text": "x"}}))["reason"], "one_target");
    // one that is not there refuses them all
    let one = d.line([0.0, 0.0], [1.0, 1.0]);
    d.refused(json!({"action": "delete", "targets": [one, "FFFFF"]}));
    assert_eq!(d.geom(&one)["ty"], "LINE");
}

/// The parts of an object have names of their own in the file: a copy that kept them took the corners and the words from the
/// original when a DWG was written.
#[test]
fn copies_have_parts_of_their_own() {
    let f = Files::new("copies");
    let space = "0\nPOLYLINE\n5\n50\n8\nWALLS\n66\n1\n70\n8\n10\n0\n20\n0\n30\n0\n0\nVERTEX\n5\n51\n8\nWALLS\n10\n0\n20\n0\n30\n0\n70\n32\n0\nVERTEX\n5\n52\n8\nWALLS\n10\n300\n20\n400\n30\n0\n70\n32\n0\nSEQEND\n5\n53\n8\nWALLS\n";
    let d = f.drawing(DOOR, &(space.to_string() + &door(1000.0, "D-1", "")));
    d.many("clone", &d.all(), json!({"dx": 0.0, "dy": 5000.0, "count": 3}));
    near(d.total(), 2000.0);
    f.same_after_saving(&d);
    let back = Doc::open(&f.0.join("out.dwg"));
    assert_eq!(back.call(json!({"op": "find_text", "text": "D-1"}))["count"], 4);
}

const DOOR: &str = "0\nBLOCK\n8\n0\n2\nDOOR\n70\n2\n10\n0\n20\n0\n30\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n30\n0\n11\n900\n21\n0\n31\n0\n0\nTEXT\n8\n0\n10\n0\n20\n100\n30\n0\n40\n50\n1\nOld door\n0\nATTDEF\n8\n0\n10\n0\n20\n200\n30\n0\n40\n50\n1\nD-0\n2\nNUM\n3\nNumber\n70\n0\n0\nENDBLK\n8\n0\n";

fn door(x: f64, number: &str, more: &str) -> String {
    format!("0\nINSERT\n8\nWALLS\n66\n1\n2\nDOOR\n10\n{x}\n20\n0\n30\n0\n{more}0\nATTRIB\n8\nWALLS\n10\n{x}\n20\n200\n30\n0\n40\n50\n1\n{number}\n2\nNUM\n70\n0\n0\nSEQEND\n8\nWALLS\n")
}

#[test]
fn a_frame_a_kind_and_a_block_choose_objects() {
    let f = Files::new("select");
    let shut = "0\nLINE\n8\nSHUT\n10\n0\n20\n0\n30\n0\n11\n10\n21\n10\n31\n0\n0\nLINE\n8\nCOLD\n10\n0\n20\n0\n30\n0\n11\n10\n21\n10\n31\n0\n";
    let d = f.drawing(DOOR, &(door(0.0, "D-1", "") + &door(2000.0, "D-2", "") + &door(2000.0, "D-3", "") + &door(5000.0, "D-4", "70\n3\n44\n1000\n") + shut));
    let line = d.line([-500.0, -500.0], [9500.0, -500.0]);
    let ring = d.add("CIRCLE", json!({"center": [0.0, -500.0], "radius": 50.0}));
    let pick = |q: Value| {
        let mut q = q;
        q["op"] = json!("select");
        d.call(q)
    };
    let all = pick(json!({}));
    assert_eq!((&all["count"], &all["locked"]), (&json!(6), &json!(1)), "the frozen layer is not seen, the locked one is kept");
    assert_eq!(all["by_type"], json!({"CIRCLE": 1, "INSERT": 4, "LINE": 1}));
    near(all["length"].as_f64().unwrap(), 10000.0 + 100.0 * std::f64::consts::PI);
    near(all["area"].as_f64().unwrap(), 2500.0 * std::f64::consts::PI);
    // the ring as a whole, and the line that only goes through the frame
    let frame = json!([-100.0, -600.0, 100.0, -400.0]);
    assert_eq!(list(&pick(json!({"box": frame}))["handles"]), std::slice::from_ref(&ring));
    let both = list(&pick(json!({"box": frame, "mode": "touch"}))["handles"]);
    assert_eq!(both, [line.clone(), ring.clone()]);
    // a frame inside of the ring touches nothing, though it lies in its box
    assert_eq!(pick(json!({"box": [-10.0, -490.0, 10.0, -480.0], "mode": "touch"}))["count"], 0);
    assert_eq!(pick(json!({"box": [30.0, -500.0, 60.0, -490.0], "mode": "touch"}))["count"], 2);
    // like this one: the doors, on whatever layer
    let one = list(&pick(json!({"types": ["INSERT"]}))["handles"])[0].clone();
    assert_eq!(pick(json!({"like": one}))["count"], 4);
    assert_eq!(pick(json!({"block": "door"}))["count"], 4);
    assert_eq!(list(&pick(json!({"like": line}))["handles"]), [line]);
    // six doors: one of them is a row of three, and one stands over another
    let b = d.call(json!({"op": "blocks"}))["blocks"][0].clone();
    assert_eq!(b, json!({"name": "DOOR", "entities": 3, "count": 6, "duplicates": 1}));
}

#[test]
fn words_are_found_and_changed_wherever_they_stand() {
    let f = Files::new("words");
    let more = "0\nMTEXT\n8\nWALLS\n10\n0\n20\n3000\n30\n0\n40\n100\n71\n1\n1\n{\\fArial|b1|i0;Old} \\C1;hall\\POLD roof\n0\nTEXT\n8\nSHUT\n10\n0\n20\n4000\n30\n0\n40\n100\n1\nold shed\n0\nTEXT\n8\nCOLD\n10\n0\n20\n5000\n30\n0\n40\n100\n1\nold ice\n";
    let d = f.drawing(DOOR, &(door(0.0, "Old 1", "") + &door(2000.0, "D-2", "") + more));
    let dim = d.add("DIMENSION", json!({"kind": "aligned", "p1": [0.0, 0.0], "p2": [4000.0, 0.0], "offset": -500.0, "text": "old <>"}));
    let find = |q: Value| {
        let mut q = q;
        q["op"] = json!("find_text");
        d.call(q)
    };
    let r = find(json!({"text": "OLD"}));
    // twice in the block, once in an attribute, twice in the note, on the locked layer and in the dimension
    assert_eq!((&r["count"], &r["places"], &r["elsewhere"]), (&json!(7), &json!(6), &json!(1)), "{r}");
    let note = r["hits"].as_array().unwrap().iter().find(|h| h["ty"] == "MTEXT").unwrap().clone();
    assert_eq!((&note["n"], &note["text"]), (&json!(2), &json!("Old hall\nOLD roof")));
    assert!(note["bbox"][3].as_f64().unwrap() - note["bbox"][1].as_f64().unwrap() > 200.0, "both rows");
    assert_eq!(find(json!({"text": "Old", "case": true}))["count"], 4);
    assert_eq!(find(json!({"text": "hal", "whole_word": true}))["count"], 0);
    assert_eq!(find(json!({"text": "old", "limit": 1}))["truncated"], true);
    // one place only: the attribute of the first door
    let part = r["hits"].as_array().unwrap().iter().find(|h| h["ty"] == "ATTRIB").unwrap()["part"].clone();
    let one = d.edit("replace_text", json!({"text": "old", "with": "New", "only": [part]}));
    assert_eq!(one["replaced"], 1);
    assert_eq!(find(json!({"text": "New 1"}))["count"], 1);
    d.undo();
    let r = d.edit("replace_text", json!({"text": "old", "with": "New"}));
    // the block has one text, however often it stands; the frozen layer is changed too
    assert_eq!((&r["replaced"], &r["locked"]), (&json!(6), &json!(1)), "{r}");
    assert_eq!(find(json!({"text": "old"}))["count"], 1, "the one on the locked layer");
    assert_eq!(find(json!({"text": "new door"}))["count"], 2);
    let g = d.geom(note["h"].as_str().unwrap());
    assert_eq!(g["geom"]["text"], "{\\fArial|b1|i0;New} \\C1;hall\\PNew roof");
    assert_eq!(find(json!({"text": "New 4000"}))["hits"][0]["h"], json!(dim));
    for (op, name) in [("save_as_dxf", "out.dxf"), ("save_as_dwg", "out.dwg")] {
        let path = f.0.join(name);
        d.call(json!({"op": op, "path": path}));
        let back = Doc::open(&path);
        assert_eq!(back.call(json!({"op": "find_text", "text": "new"}))["count"], 6, "{name}");
        assert_eq!(back.call(json!({"op": "find_text", "text": "old"}))["count"], 1, "{name}");
    }
    assert_eq!(d.refused(json!({"action": "replace_text", "params": {"text": "nowhere", "with": ""}}))["reason"], "nothing_there");
}

#[test]
fn old_lines_and_free_curves_are_measured() {
    let f = Files::new("measure");
    let space = "0\nPOLYLINE\n8\nWALLS\n66\n1\n70\n8\n10\n0\n20\n0\n30\n0\n0\nVERTEX\n8\nWALLS\n10\n0\n20\n0\n30\n0\n70\n32\n0\nVERTEX\n8\nWALLS\n10\n300\n20\n400\n30\n0\n70\n32\n0\nVERTEX\n8\nWALLS\n10\n300\n20\n400\n30\n1200\n70\n32\n0\nSEQEND\n8\nWALLS\n";
    let hatch = "0\nHATCH\n100\nAcDbEntity\n8\nWALLS\n100\nAcDbHatch\n10\n0\n20\n0\n30\n0\n210\n0\n220\n0\n230\n1\n2\nSOLID\n70\n1\n71\n0\n91\n1\n92\n3\n72\n0\n73\n1\n93\n4\n10\n0\n20\n0\n10\n50\n20\n0\n10\n50\n20\n20\n10\n0\n20\n20\n97\n0\n75\n0\n76\n1\n98\n0\n";
    let d = f.drawing("", &(OLD.to_string() + space + hatch));
    let all = d.all();
    let m = |h: &str| d.call(json!({"op": "measure", "handle": h}));
    let old = m(&all[0]);
    assert_eq!((&old["type"], &old["closed"], &old["units"]), (&json!("POLYLINE2D"), &json!(true), &json!("Millimeters")));
    near(old["perimeter"].as_f64().unwrap(), 11000.0 + 1500.0 * std::f64::consts::PI);
    near(old["area"].as_f64().unwrap(), 12e6 + 1500.0 * 1500.0 * std::f64::consts::FRAC_PI_2);
    near(m(&all[1])["length"].as_f64().unwrap(), 1700.0);
    near(m(&all[2])["area"].as_f64().unwrap(), 1000.0);
    let half = d.add("ELLIPSE", json!({"center": [0.0, 0.0], "major": [100.0, 0.0], "ratio": 1.0, "a0": 0.0, "a1": 180.0}));
    near(m(&half)["length"].as_f64().unwrap(), 100.0 * std::f64::consts::PI);
    let sum = d.call(json!({"op": "measure", "handles": [all[1], all[2], half]}));
    near(sum["length"].as_f64().unwrap(), 1700.0 + 100.0 * std::f64::consts::PI);
    near(sum["area"].as_f64().unwrap(), 1000.0);
    assert_eq!((&sum["count"], &sum["lines"], &sum["shapes"]), (&json!(3), &json!(2), &json!(1)));
}

#[test]
fn a_dimension_is_made_of_what_is_touched() {
    let f = Files::new("dims");
    let d = f.empty();
    let slanted = d.line([0.0, 0.0], [400.0, 300.0]);
    let ring = d.add("CIRCLE", json!({"center": [2000.0, 0.0], "radius": 250.0}));
    let bow = d.add("ARC", json!({"center": [4000.0, 0.0], "radius": 300.0, "a0": 0.0, "a1": 90.0}));
    let (a, b) = (d.line([0.0, 2000.0], [1000.0, 2000.0]), d.line([0.0, 2000.0], [600.0, 2600.0]));
    let along = d.line([0.0, 2350.0], [1000.0, 2350.0]);
    let rect = d.add("RECT", json!({"p1": [6000.0, 0.0], "p2": [7000.0, 500.0]}));
    let show = |g: Value| d.call(json!({"op": "preview", "action": "add", "params": {"type": "DIMENSION", "geom": g}}));
    let of = |h: &str, at: P| json!({"h": h, "at": at});
    let cases = [
        (json!({"of": [of(&slanted, [0.0, 0.0])], "at": [100.0, 400.0]}), "aligned", "500"),
        (json!({"of": [of(&slanted, [0.0, 0.0])], "at": [100.0, 400.0], "kind": "horizontal"}), "horizontal", "400"),
        (json!({"of": [of(&slanted, [0.0, 0.0])], "at": [500.0, 400.0], "kind": "vertical"}), "vertical", "300"),
        (json!({"of": [of(&ring, [2250.0, 0.0])], "at": [2100.0, 100.0]}), "diameter", "Ø500"),
        (json!({"of": [of(&ring, [2250.0, 0.0])], "at": [2600.0, 100.0], "kind": "radius"}), "radius", "R250"),
        (json!({"of": [of(&bow, [4300.0, 0.0])], "at": [4400.0, 400.0]}), "radius", "R300"),
        (json!({"of": [of(&bow, [4300.0, 0.0])], "at": [4300.0, 300.0], "kind": "arc"}), "arc", "471.24"),
        (json!({"of": [of(&a, [500.0, 2000.0]), of(&b, [300.0, 2300.0])], "at": [450.0, 2150.0]}), "angle", "45°"),
        (json!({"of": [of(&a, [500.0, 2000.0]), of(&b, [300.0, 2300.0])], "at": [-300.0, 2100.0]}), "angle", "135°"),
        (json!({"of": [of(&a, [500.0, 2000.0]), of(&along, [300.0, 2350.0])], "at": [450.0, 2100.0]}), "aligned", "350"),
        (json!({"of": [of(&rect, [6500.0, 499.0])], "at": [6500.0, 700.0]}), "aligned", "1000"),
        (json!({"of": [of(&ring, [2250.0, 0.0]), of(&bow, [4300.0, 0.0])], "at": [3000.0, 700.0]}), "aligned", "2000"),
        (json!({"of": [of(&ring, [2250.0, 0.0]), of(&rect, [6000.0, 100.0])], "at": [3000.0, -700.0]}), "aligned", "4000"),
    ];
    let mut made = Vec::new();
    for (g, kind, text) in &cases {
        let p = show(g.clone());
        assert_eq!((&p["kind"], &p["text"]), (&json!(kind), &json!(text)), "{g}: {p}");
        let h = d.add("DIMENSION", g.clone());
        let seen = d.call(json!({"op": "pick_at", "x": g["at"][0], "y": g["at"][1], "tol": 1e6}));
        let words = d.call(json!({"op": "find_text", "text": text}));
        assert!(words["hits"].as_array().unwrap().iter().any(|x| x["h"] == json!(h)), "{g}: {words}");
        assert!(seen["hits"].as_array().unwrap().iter().any(|x| x["h"] == json!(h)), "{g}");
        made.push(h);
    }
    // a program that draws a dimension only from its block finds a block of each in the file
    let path = f.0.join("dims.dxf");
    d.call(json!({"op": "save_as_dxf", "path": path}));
    let bytes = std::fs::read(&path).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    let blocks: std::collections::BTreeSet<&str> = text.lines().filter(|l| l.starts_with("*D")).collect();
    assert_eq!(blocks.len(), cases.len(), "{blocks:?}");
    // one look for them all: the letters that the first ones have fit the others too
    let sizes: std::collections::BTreeSet<String> =
        d.call(json!({"op": "scene"}))["prims"].as_array().unwrap().iter().filter(|p| p["k"] == "TEXT").map(|p| p["ht"].to_string()).collect();
    assert_eq!(sizes.len(), 1, "{sizes:?}");
    // the bent line of the angle goes through the finger, and the arrows stand on the two lines
    let angle = show(cases[7].0.clone());
    let arc = angle["come"].as_array().unwrap().iter().find(|s| s["k"] == "arc").unwrap().clone();
    near(arc["r"].as_f64().unwrap(), far([450.0, 2150.0], [0.0, 2000.0]));
    near(arc["a0"].as_f64().unwrap(), 0.0);
    near(arc["a1"].as_f64().unwrap(), 45.0);
    // a radius beside the end of an arc is drawn to its end
    let r = show(json!({"of": [of(&bow, [4300.0, 0.0])], "at": [4400.0, -100.0]}));
    assert_eq!(r["text"], "R300");
    let line = r["come"].as_array().unwrap().iter().find(|s| s["k"] == "line").unwrap().clone();
    near(line["p"][1].as_f64().unwrap(), 0.0);
    for (what, reason) in [
        (json!({"of": [of(&ring, [2250.0, 0.0])], "at": [2000.0, 0.0]}), "no_place"),
        (json!({"of": [of(&ring, [2250.0, 0.0])], "at": [2000.0, 900.0], "kind": "arc"}), "not_an_arc"),
        (json!({"of": [of(&along, [0.0, 0.0])], "at": [0.0, 900.0], "kind": "vertical"}), "same_point"),
    ] {
        assert_eq!(d.refused(json!({"action": "add", "params": {"type": "DIMENSION", "geom": what}}))["reason"], reason);
    }
    let was = d.call(json!({"op": "find_text", "text": "0"}))["count"].clone();
    for (op, name) in [("save_as_dxf", "out.dxf"), ("save_as_dwg", "out.dwg")] {
        let path = f.0.join(name);
        d.call(json!({"op": op, "path": path}));
        let back = Doc::open(&path);
        assert_eq!(back.call(json!({"op": "select"}))["by_type"]["DIMENSION"], json!(made.len()), "{name}");
        assert_eq!(back.call(json!({"op": "find_text", "text": "0"}))["count"], was, "{name}");
        // the finished drawings that the file got go with their dimensions, here and in the next file
        let h = list(&back.call(json!({"op": "select", "types": ["DIMENSION"]}))["handles"])[0].clone();
        let at = |h: &str| back.call(json!({"op": "select", "handles": [h]}))["bbox"].clone();
        let (b0, moved) = (at(&h), back.call(json!({"op": "edit", "action": "move", "target": h, "params": {"dx": 1000.0, "dy": 0.0}})));
        assert_eq!(moved["changed"], json!([h]));
        near(at(&h)[0].as_f64().unwrap(), b0[0].as_f64().unwrap() + 1000.0);
        let c = back.call(json!({"op": "edit", "action": "clone", "target": h, "params": {"dx": 0.0, "dy": 5000.0, "count": 2}}));
        near(at(c["new_handles"][1].as_str().unwrap())[1].as_f64().unwrap(), b0[1].as_f64().unwrap() + 10000.0);
        near(at(&h)[1].as_f64().unwrap(), b0[1].as_f64().unwrap());
        back.call(json!({"op": "edit", "action": "scale", "target": h, "params": {"factor": 2.0, "about": [0.0, 0.0]}}));
        let found = back.call(json!({"op": "find_text", "text": "1000", "whole_word": true}));
        assert!(found["hits"].as_array().unwrap().iter().any(|x| x["h"] == json!(h)), "{name}: twice as large, twice the number");
    }
}

/// A heap of lines, circles and arcs: whatever is cut, what goes and what stays are the whole object, and every new end lies on
/// another one.
#[test]
fn nothing_is_lost_or_made_up_by_a_cut() {
    let f = Files::new("heap");
    let d = f.empty();
    let mut seed = 11u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    for i in 0..24 {
        let (x, y) = (1000.0 * next(), 1000.0 * next());
        match i % 3 {
            0 => d.line([x, y], [1000.0 * next(), 1000.0 * next()]),
            1 => d.add("CIRCLE", json!({"center": [x, y], "radius": 50.0 + 250.0 * next()})),
            _ => d.add("ARC", json!({"center": [x, y], "radius": 80.0 + 300.0 * next(), "a0": 360.0 * next(), "a1": 360.0 * next()})),
        };
    }
    let mut cuts = 0;
    for _ in 0..60 {
        let at = [1000.0 * next(), 1000.0 * next()];
        let p = json!({"path": [at], "tol": 60.0});
        let plan = d.ask(json!({"op": "preview", "action": "trim", "params": p}));
        if plan["ok"] == false {
            continue;
        }
        let gone: f64 = plan["data"]["gone"].as_array().unwrap().iter().map(size).sum();
        let was = d.total();
        let r = d.edit("trim", p);
        near(was - d.total(), gone);
        for h in list(&r["changed"]).iter().chain(&list(&r["created"])) {
            let g = d.geom(h)["geom"].clone();
            let ends: Vec<P> = match (g.get("start"), g.get("center")) {
                (Some(a), _) => vec![pt(a), pt(&g["end"])],
                (_, Some(c)) => {
                    let (c, r) = (pt(c), g["radius"].as_f64().unwrap());
                    ["a0", "a1"].iter().map(|k| g[*k].as_f64().unwrap().to_radians()).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]).collect()
                }
                _ => panic!("{g}"),
            };
            // at least one of the ends is new, and it lies on another object
            let on_other = |p: P| {
                let hits = d.call(json!({"op": "pick_at", "x": p[0], "y": p[1], "tol": 1e-4}));
                hits["hits"].as_array().unwrap().iter().any(|x| x["h"] != json!(h))
            };
            assert!(ends.iter().any(|p| on_other(*p)), "{h}: {g}");
        }
        cuts += 1;
    }
    assert!(cuts > 30, "{cuts}");
}

fn size(shape: &Value) -> f64 {
    let n = |k: &str| shape[k].as_f64().unwrap();
    match shape["k"].as_str().unwrap() {
        "line" => far([shape["p"][0].as_f64().unwrap(), shape["p"][1].as_f64().unwrap()], [shape["p"][2].as_f64().unwrap(), shape["p"][3].as_f64().unwrap()]),
        "circle" => std::f64::consts::TAU * n("r"),
        "arc" => n("r") * (n("a1") - n("a0")).to_radians(),
        k => panic!("{k}"),
    }
}
