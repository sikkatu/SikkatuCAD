// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Circles and arcs that a drawing holds as straight pieces: found in the model and in the blocks, touched as one, made into
// circles and arcs, and nothing else taken for one.
use std::f64::consts::TAU;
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

    fn call(&self, request: Value) -> Value {
        let reply = self.ask(request.clone());
        assert_eq!(reply["ok"], json!(true), "{request}: {reply}");
        reply["data"].clone()
    }

    /// The circles and the arcs.
    fn curves(&self) -> [Vec<Value>; 2] {
        let d = self.call(json!({"op": "line_circles"}));
        let both = ["circles", "arcs"].map(|k| d[k].as_array().unwrap().clone());
        assert_eq!(d["total"], json!(both[0].len() + both[1].len()));
        both
    }

    /// How many circles, how many arcs.
    fn numbers(&self) -> [usize; 2] {
        self.curves().map(|all| all.len())
    }

    /// What there is: `[lines, circles, arcs]` of the model.
    fn held(&self) -> [u64; 3] {
        ["LINE", "CIRCLE", "ARC"].map(|ty| self.count(ty))
    }

    fn undo(&self) {
        self.call(json!({"op": "undo"}));
    }

    fn make(&self, params: Value) -> Value {
        self.call(json!({"op": "edit", "action": "make_circles", "params": params}))
    }

    fn touch(&self, x: f64, y: f64, tol: f64) -> Value {
        self.call(json!({"op": "pick_at", "x": x, "y": y, "tol": tol}))["hits"][0].clone()
    }

    fn count(&self, ty: &str) -> u64 {
        self.call(json!({"op": "scene"}))["counts"][ty].as_u64().unwrap_or(0)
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
        let dir = std::env::temp_dir().join(format!("sikkatu-line-circles-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Files(dir)
    }

    /// A drawing in millimetres of these lines, `(layer, points)` of each run, with `more` objects as DXF text.
    fn drawing(&self, runs: &[(&str, Vec<[f64; 2]>)], more: &str) -> Doc {
        self.with_blocks("", &(lines(0x100, runs) + more))
    }

    fn with_blocks(&self, blocks: &str, model: &str) -> Doc {
        let head = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n";
        let path = self.0.join("a.dxf");
        std::fs::write(&path, format!("{head}0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{model}0\nENDSEC\n0\nEOF\n")).unwrap();
        Doc::open(&path)
    }
}

/// The lines of these runs as DXF text, their handles from `h` on.
fn lines(h: u32, runs: &[(&str, Vec<[f64; 2]>)]) -> String {
    let all = runs.iter().flat_map(|(layer, pts)| pts.windows(2).map(move |w| (layer, w[0], w[1])));
    all.zip(h..)
        .map(|((layer, [a, b], [c, d]), h)| format!("0\nLINE\n5\n{h:X}\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbLine\n10\n{a}\n20\n{b}\n30\n0\n11\n{c}\n21\n{d}\n31\n0\n"))
        .collect()
}

/// `n` lines round `(x, y)` with the half-axes `rx` and `ry`, every corner rounded to `step`.
fn ring(n: usize, [x, y]: [f64; 2], [rx, ry]: [f64; 2], step: f64) -> Vec<[f64; 2]> {
    let corner = |i: usize| {
        let t = (i % n) as f64 / n as f64 * TAU;
        [x + rx * t.cos(), y + ry * t.sin()].map(|v| if step > 0.0 { (v / step).round() * step } else { v })
    };
    (0..=n).map(corner).collect()
}

/// `n` pieces of the arc of the radius `r` round `(x, y)` from one angle to another, degrees.
fn arc(n: usize, [x, y]: [f64; 2], r: f64, [from, to]: [f64; 2], step: f64) -> Vec<[f64; 2]> {
    let corner = |i: usize| {
        let t = (from + (to - from) * i as f64 / n as f64).to_radians();
        [x + r * t.cos(), y + r * t.sin()].map(|v| if step > 0.0 { (v / step).round() * step } else { v })
    };
    (0..=n).map(corner).collect()
}

fn close(v: &Value, wanted: f64, by: f64) {
    assert!((v.as_f64().unwrap_or(f64::NAN) - wanted).abs() <= by, "{v} is not {wanted}");
}

/// The drawing of an owner of the app: every circle but 33 is a ring of lines, their corners rounded to about 2 mm, and the
/// bends of the floor heating are lines too.
#[test]
fn the_curves_of_a_real_drawing_are_found_and_made() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/mep_dwg/SONSBEEK-BG Water+Gas+CV.dwg");
    if !path.is_file() {
        assert!(std::env::var_os("CI").is_none(), "run tests/data/fetch_samples.py");
        return;
    }
    let d = Doc::open(&path);
    let [lines, circles, arcs] = d.held();
    assert_eq!(d.numbers(), [104, 180]);

    // the finger is on one line of the 36: the whole circle answers
    let hit = d.touch(7.992, 7.088, 0.01);
    assert_eq!((&hit["h"], &hit["ty"], &hit["line_circles"]), (&json!("96E"), &json!("LINE"), &json!(104 + 180)));
    let c = &hit["circle"];
    assert_eq!(c["pieces"], json!(36));
    close(&c["radius"], 0.2519, 0.0002);
    close(&c["center"][0], 8.0607, 0.001);
    close(&c["center"][1], 7.3294, 0.001);
    assert!(c["deviation"].as_f64().unwrap() < 0.003, "{c}");
    // the line across it is no part of it
    assert_eq!(d.touch(8.15, 7.3294, 0.01)["circle"], Value::Null);

    let made = d.make(json!({"handles": ["96E"]}));
    assert_eq!((made["created"].as_array().unwrap().len(), made["deleted"].as_array().unwrap().len()), (1, 36));
    assert_eq!(d.held(), [lines - 36, circles + 1, arcs]);
    let one = d.call(json!({"op": "get", "handle": made["created"][0]}));
    assert_eq!((&one["ty"], &one["layer"], &one["color"], &one["lineweight"]), (&json!("CIRCLE"), &json!("STANDARD"), &json!({"aci": 52}), &json!(50)));
    close(&one["geom"]["radius"], 0.2519, 0.0002);

    // a bend of the heating is a half circle of 11 lines, and the pipes go on from its ends
    let bend = d.touch(5.822 - 0.0757, 20.296, 0.004);
    let a = &bend["arc"];
    assert_eq!((&a["pieces"], &bend["circle"]), (&json!(11), &Value::Null), "{bend}");
    close(&a["radius"], 0.076, 0.0002);
    let made = d.make(json!({"handles": [bend["h"]]}));
    assert_eq!((&made["arcs"], &made["circles"], &made["pieces"]), (&json!(1), &json!(0), &json!(11)));
    let one = d.call(json!({"op": "get", "handle": made["created"][0]}));
    assert_eq!(one["ty"], json!("ARC"));
    let at = |k: &str| {
        let (g, t) = (&one["geom"], a[k].as_f64().unwrap().to_radians());
        let of = |v: &Value| v.as_f64().unwrap();
        [of(&g["center"][0]) + of(&g["radius"]) * t.cos(), of(&g["center"][1]) + of(&g["radius"]) * t.sin()]
    };
    for [x, y] in [at("a0"), at("a1")] {
        let pipe = d.call(json!({"op": "pick_at", "x": x, "y": y, "tol": 1e-6}));
        assert!(pipe["hits"].as_array().unwrap().iter().any(|h| h["ty"] == "LINE"), "no pipe at {x}, {y}: {pipe}");
    }

    // the others in one step, one of them in a block, and that step back
    let made = d.make(json!({"all": true}));
    assert_eq!((&made["circles"], &made["arcs"]), (&json!(103), &json!(179)));
    assert_eq!(d.held(), [lines - 3639, circles + 103, arcs + 180]);
    assert_eq!(d.numbers(), [0, 0]);
    let dir = Files::new("dwg");
    let saved = dir.0.join("round.dwg");
    d.call(json!({"op": "save_as_dwg", "path": saved}));
    assert_eq!(Doc::open(&saved).held(), [lines - 3639, circles + 103, arcs + 180]);
    (0..3).for_each(|_| d.undo());
    assert_eq!(d.held(), [lines, circles, arcs]);
}

/// The owner made the circles, saved the drawing, and two bends of three were lines again: how the drawing rounds was known
/// only by the circles of lines that it still had.
#[test]
fn what_is_made_first_does_not_matter() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/mep_dwg/SONSBEEK-BG Water+Gas+CV.dwg");
    if !path.is_file() {
        assert!(std::env::var_os("CI").is_none(), "run tests/data/fetch_samples.py");
        return;
    }
    let dir = Files::new("order");
    let first = |all: &[Value]| all.iter().map(|c| c["handles"][0].clone()).collect::<Vec<_>>();
    let d = Doc::open(&path);
    let [circles, arcs] = d.curves();
    d.make(json!({"handles": first(&circles)}));
    assert_eq!(d.numbers(), [0, arcs.len()]);
    let saved = dir.0.join("circles.dwg");
    d.call(json!({"op": "save_as_dwg", "path": saved}));
    let again = Doc::open(&saved);
    assert_eq!(again.numbers(), [0, arcs.len()]);
    // the bend that was touched
    let bend = again.touch(6.3252, 7.640, 0.004);
    assert_eq!((&bend["ty"], &bend["arc"]["pieces"]), (&json!("LINE"), &json!(11)), "{bend}");
    close(&bend["arc"]["radius"], 0.075, 0.0002);
    // the last two are found as well as the first
    d.make(json!({"handles": first(&arcs[2..])}));
    assert_eq!(d.curves(), [vec![], arcs[..2].to_vec()]);
}

/// Every corner of the drawing stands on a grid of odd steps, as a plotter has them: a small ring and a short bend are as
/// round there as they can be. On the grid of a person, who draws in round numbers, they are an octagon and a bay window.
#[test]
fn a_drawing_on_the_grid_of_a_plotter_tells_how_it_rounds() {
    let dir = Files::new("grid");
    let on = |step: f64, whole: &dyn Fn(i64) -> i64| {
        // lines of any number of steps
        let mut runs: Vec<(&str, Vec<[f64; 2]>)> = (0..400i64)
            .map(|i| {
                let [x, y] = [20_000 + i * 7919 % 3001, i * 104_729 % 2003];
                let to = [x + whole(1 + i * 31 % 37), y + whole(1 + i * 17 % 29)];
                ("0", vec![[x as f64 * step, y as f64 * step], [to[0] as f64 * step, to[1] as f64 * step]])
            })
            .collect();
        runs.push(("0", ring(8, [0.0, 0.0], [step * 6.0; 2], step)));
        let mut bend = vec![[step * 312.0, -step * 200.0]];
        bend.extend(arc(6, [step * 300.0, 0.0], step * 12.0, [0.0, 180.0], step));
        bend.push([step * 288.0, -step * 200.0]);
        runs.push(("0", bend));
        dir.drawing(&runs, "")
    };
    assert_eq!(on(2.0833, &|n| n).numbers(), [1, 1]);
    assert_eq!(on(1.0, &|n| n * 50).numbers(), [0, 0]);
}

#[test]
fn what_only_looks_like_a_circle_is_left_alone() {
    let dir = Files::new("others");
    let mut flat = ring(36, [0.0, 0.0], [100.0; 2], 0.0);
    flat.drain(1..6); // a circle with a side cut off
    let mut half = ring(24, [0.0, 0.0], [100.0; 2], 0.0);
    let other = half.split_off(12);
    half.push(other[0]);
    let wave = |n: usize| (0..n).map(|i| [i as f64 * 10.0, 30.0 * (i as f64 / 5.0).sin()]).collect::<Vec<_>>();
    for (name, runs) in [
        ("a square", vec![("0", ring(4, [0.0, 0.0], [100.0; 2], 0.0))]),
        ("an octagon", vec![("0", ring(8, [0.0, 0.0], [100.0; 2], 0.0))]),
        ("an ellipse", vec![("0", ring(36, [0.0, 0.0], [100.0, 90.0], 0.0))]),
        ("a flat ellipse", vec![("0", ring(36, [0.0, 0.0], [100.0, 97.0], 0.0))]),
        ("a side cut off", vec![("0", flat)]),
        ("halves on two layers", vec![("A", half), ("B", other)]),
        ("a wave", vec![("0", wave(2000))]),
    ] {
        assert_eq!(dir.drawing(&runs, "").curves()[0], Vec::<Value>::new(), "{name}");
    }
}

#[test]
fn circles_with_lines_at_them_and_of_few_pieces() {
    let dir = Files::new("few");
    // spokes, a diameter, a line that touches and goes on, a circle that shares a corner, an octagon beside a larger ring
    let runs = vec![
        ("0", ring(36, [0.0, 0.0], [250.0; 2], 2.0)),
        ("0", vec![[250.0, 0.0], [-250.0, 0.0]]),
        ("0", vec![[0.0, 0.0], [0.0, 250.0], [600.0, 250.0]]),
        ("0", ring(36, [500.0, 0.0], [250.0; 2], 2.0)),
        ("0", ring(8, [0.0, 0.0], [15.0; 2], 1.0)),
    ];
    let d = dir.drawing(&runs, "");
    let mut radii: Vec<f64> = d.curves()[0].iter().map(|c| c["radius"].as_f64().unwrap().round()).collect();
    radii.sort_by(f64::total_cmp);
    assert_eq!(radii, [15.0, 250.0, 250.0]);
    let made = d.make(json!({"all": true}));
    assert_eq!(made["pieces"], json!(36 + 36 + 8), "{made}");
    assert_eq!((d.count("LINE"), d.count("CIRCLE")), (3, 3));
}

/// A program that joins the pieces into one polyline; a polygon of thirteen sides was meant as one.
#[test]
fn a_polyline_can_be_a_circle_too() {
    let dir = Files::new("polyline");
    let polyline = |h: &str, n: usize, x: f64| {
        let pts: String = ring(n, [x, 0.0], [100.0; 2], 0.0)[..n].iter().map(|p| format!("10\n{}\n20\n{}\n", p[0], p[1])).collect();
        format!("0\nLWPOLYLINE\n5\n{h}\n100\nAcDbEntity\n8\nP\n100\nAcDbPolyline\n90\n{n}\n70\n1\n{pts}")
    };
    let d = dir.drawing(&[], &(polyline("A1", 40, 0.0) + &polyline("A2", 13, 500.0)));
    let [all, _] = d.curves();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!((&all[0]["handles"], &all[0]["pieces"]), (&json!(["A1"]), &json!(40)));
    assert_eq!(d.touch(100.0, 0.0, 1.0)["circle"]["pieces"], json!(40));
    d.make(json!({"handles": ["A1"]}));
    assert_eq!((d.count("LWPOLYLINE"), d.count("CIRCLE")), (1, 1));

    // open, half a turn, drawn clockwise
    let pts: String = arc(24, [0.0, 0.0], 100.0, [180.0, 0.0], 0.0).iter().map(|p| format!("10\n{}\n20\n{}\n", p[0], p[1])).collect();
    let d = dir.drawing(&[], &format!("0\nLWPOLYLINE\n5\nA1\n100\nAcDbEntity\n8\nP\n100\nAcDbPolyline\n90\n25\n70\n0\n{pts}"));
    let a = d.touch(0.0, 100.0, 1.0)["arc"].clone();
    assert_eq!(a["pieces"], json!(24), "{a}");
    close(&a["a1"], 180.0, 1e-6);
    d.make(json!({"all": true}));
    assert_eq!((d.count("LWPOLYLINE"), d.count("ARC")), (0, 1));
}

/// A pipe that turns: two straight lines and the bend between them, its corners rounded to 2 mm.
#[test]
fn a_bend_between_two_lines_is_an_arc() {
    let dir = Files::new("bend");
    let bend = arc(12, [0.0, 0.0], 300.0, [0.0, 90.0], 2.0);
    let mut pipe = vec![[300.0, -1000.0]];
    pipe.extend(bend);
    pipe.push([-1000.0, 300.0]);
    let backwards: Vec<[f64; 2]> = pipe.iter().rev().map(|p| [p[0] + 5000.0, p[1]]).collect();
    let d = dir.drawing(&[("PIPE", pipe), ("PIPE", backwards)], "");
    let [circles, arcs] = d.curves();
    assert_eq!((circles.len(), arcs.len()), (0, 2), "{arcs:?}");
    for (a, x) in arcs.iter().zip([0.0, 5000.0]) {
        assert_eq!(a["pieces"], json!(12), "{a}");
        close(&a["center"][0], x, 3.0);
        close(&a["radius"], 300.0, 3.0);
        // counter-clockwise, whichever way the lines go
        let from = a["a0"].as_f64().unwrap();
        close(&json!((from + 180.0).rem_euclid(360.0)), 180.0, 0.7);
        close(&a["a1"], 90.0, 0.7);
    }
    let made = d.make(json!({"all": true}));
    assert_eq!((&made["arcs"], &made["pieces"]), (&json!(2), &json!(24)));
    assert_eq!(d.held(), [4, 0, 2]);
    let e = d.call(json!({"op": "get", "handle": made["created"][0]}));
    assert_eq!((&e["ty"], &e["layer"]), (&json!("ARC"), &json!("PIPE")));
    d.undo();
    assert_eq!(d.held(), [28, 0, 0]);
}

/// A ring with one line missing is an arc of nearly a whole turn, not a circle.
#[test]
fn a_ring_that_is_not_closed_is_an_arc() {
    let dir = Files::new("open");
    let mut open = ring(36, [0.0, 0.0], [100.0; 2], 0.0);
    open.pop();
    let d = dir.drawing(&[("0", open)], "");
    let [circles, arcs] = d.curves();
    assert_eq!((circles.len(), arcs.len()), (0, 1), "{arcs:?}");
    close(&arcs[0]["a1"], 350.0, 1e-6);
}

/// A few lines that turn may be a chamfer or a bay window: they are an arc only where circles are drawn with lines too.
#[test]
fn few_pieces_are_an_arc_only_beside_circles_of_lines() {
    let dir = Files::new("few-arcs");
    let runs = [("0", arc(6, [1000.0, 0.0], 50.0, [0.0, 180.0], 1.0)), ("0", ring(36, [0.0, 0.0], [250.0; 2], 1.0))];
    assert_eq!(dir.drawing(&runs[..1], "").numbers(), [0, 0]);
    assert_eq!(dir.drawing(&runs, "").numbers(), [1, 1]);
    // or beside several arcs of more pieces, for the circles may have been made already
    let bends = [0.0, 1.0, 2.0].map(|i| ("0", arc(12, [i * 900.0, 3000.0], 300.0, [0.0, 180.0], 1.0)));
    assert_eq!(dir.drawing(&bends, "").numbers(), [0, 3]);
    assert_eq!(dir.drawing(&[&bends[..], &runs[..1]].concat(), "").numbers(), [0, 4]);
    assert_eq!(dir.drawing(&[&bends[..], &[("0", ring(8, [0.0, 0.0], [100.0; 2], 0.0))]].concat(), "").numbers(), [0, 3]);
}

/// Two rings that go through one corner, the one of them drawn twice, as they stand in a drawing of ducts: the way round the
/// one leads into the other.
#[test]
fn rings_that_share_a_corner_are_both_found() {
    let dir = Files::new("shared");
    let one = [[12, 0], [10, 6], [6, 11], [0, 12], [-7, 11], [-11, 6], [-13, 0], [-11, -6], [-7, -10], [0, -12], [6, -10], [10, -6]];
    let other = [[13, 0], [11, 6], [7, 10], [0, 12], [-6, 10], [-10, 6], [-12, 0], [-10, -7], [-6, -11], [0, -13], [7, -11], [11, -7]];
    let ring = |at: [[i32; 2]; 12]| ("0", at.iter().chain(&at[..1]).map(|p| p.map(|v| v as f64 * 2.0)).collect::<Vec<_>>());
    assert_eq!(dir.drawing(&[ring(one), ring(one), ring(other)], "").numbers(), [3, 0]);
}

#[test]
fn a_curve_that_bends_unevenly_is_no_arc() {
    let dir = Files::new("curves");
    let of = |n: usize, f: &dyn Fn(f64) -> [f64; 2]| (0..=n).map(|i| f(i as f64 / n as f64)).collect::<Vec<_>>();
    let ellipse = |a: f64, b: f64, from: f64, to: f64| of(40, &move |t| [a * (from + (to - from) * t).cos(), b * (from + (to - from) * t).sin()]);
    let beside = ("0", ring(36, [9000.0, 0.0], [250.0; 2], 2.0));
    for (name, run) in [
        ("a quarter of an ellipse", ellipse(400.0, 300.0, 0.0, TAU / 4.0)),
        ("a half of an ellipse", ellipse(400.0, 360.0, 0.0, TAU / 2.0)),
        ("a spiral", of(40, &|t| [(300.0 + 200.0 * t) * (t * 4.0).cos(), (300.0 + 200.0 * t) * (t * 4.0).sin()])),
        ("a sine", of(60, &|t| [t * 1800.0, 200.0 * (t * 9.4).sin()])),
        ("two arcs of 300 and 500 in one line", [arc(12, [0.0, 0.0], 300.0, [0.0, 60.0], 0.0), arc(12, [-100.0, -173.205], 500.0, [60.0, 100.0], 0.0)].concat()),
    ] {
        assert_eq!(dir.drawing(&[("0", run.clone())], "").numbers(), [0, 0], "{name}");
        assert_eq!(dir.drawing(&[("0", run), beside.clone()], "").numbers(), [1, 0], "{name}, beside a circle of lines");
    }
}

/// What a block holds is found too, with what stands in it, and is made in the block itself.
#[test]
fn the_curves_of_a_block_are_made_in_the_block() {
    let dir = Files::new("blocks");
    let block = |name: &str, content: &str| format!("0\nBLOCK\n8\n0\n2\n{name}\n70\n0\n10\n0.0\n20\n0.0\n30\n0.0\n{content}0\nENDBLK\n8\n0\n");
    let insert = |h: &str, name: &str, x: f64| format!("0\nINSERT\n5\n{h}\n100\nAcDbEntity\n8\n0\n100\nAcDbBlockReference\n2\n{name}\n10\n{x}\n20\n0\n30\n0\n");
    let wheel = lines(0x100, &[("W", ring(24, [0.0, 0.0], [100.0; 2], 0.0)), ("W", vec![[0.0, 0.0], [0.0, 30.0]])]);
    let cart = insert("300", "WHEEL", 0.0) + &lines(0x200, &[("C", arc(12, [0.0, 0.0], 150.0, [0.0, 180.0], 0.0))]);
    let other = lines(0x400, &[("0", ring(36, [0.0, 0.0], [50.0; 2], 0.0))]);
    let blocks = block("WHEEL", &wheel) + &block("CART", &cart) + &block("OTHER", &other);
    let model = insert("500", "CART", 0.0) + &insert("501", "CART", 1000.0) + &insert("502", "WHEEL", 2000.0) + &insert("503", "OTHER", 3000.0);
    let d = dir.with_blocks(&blocks, &model);
    let [circles, arcs] = d.curves();
    let places = |all: &[Value]| all.iter().map(|c| c["block"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
    assert_eq!((places(&circles), places(&arcs)), (vec!["WHEEL".to_string(), "OTHER".to_string()], vec!["CART".to_string()]));

    let of = |name: &str| d.call(json!({"op": "line_circles", "block": name}))["total"].clone();
    assert_eq!(["CART", "cart", "WHEEL", "OTHER"].map(of), [json!(2), json!(2), json!(1), json!(1)]);
    assert_eq!(d.ask(json!({"op": "line_circles", "block": "NONE"}))["error"]["code"], json!("not_found"));
    assert_eq!(d.touch(1100.0, 0.0, 2.0)["h"], json!("501"));
    assert_eq!(d.call(json!({"op": "get", "handle": "501"}))["block"], json!("CART"));

    let drawn = |d: &Doc| {
        let s = d.call(json!({"op": "scene"}));
        (s["defs"].to_string().matches("circle").count(), s["defs"].to_string().len())
    };
    let before = drawn(&d);
    let made = d.make(json!({"block": "CART"}));
    assert_eq!((&made["circles"], &made["arcs"], &made["pieces"]), (&json!(1), &json!(1), &json!(36)), "{made}");
    let [left, none] = d.curves();
    assert_eq!((places(&left), none.len()), (vec!["OTHER".to_string()], 0));
    assert_eq!(d.held(), [0, 0, 0], "nothing came into the model");
    assert_eq!(d.touch(1100.0, 0.0, 2.0)["h"], json!("501"), "the reference is touched on the circle in it");
    assert_eq!(of("CART"), json!(0));

    for name in ["round.dxf", "round.dwg"] {
        let saved = dir.0.join(name);
        d.call(json!({"op": if name.ends_with("dwg") { "save_as_dwg" } else { "save_as_dxf" }, "path": saved}));
        let again = Doc::open(&saved);
        assert_eq!(again.numbers(), [1, 0], "{name}");
        assert_eq!(again.touch(1100.0, 0.0, 2.0)["h"], json!("501"), "{name}");
        assert_eq!(again.touch(1000.0, 150.0, 0.01)["h"], json!("501"), "{name}");
    }
    d.undo();
    assert_eq!((d.numbers(), drawn(&d)), ([2, 1], before));
}

#[test]
fn a_request_that_names_no_such_circle_says_so() {
    let dir = Files::new("refused");
    let d = dir.drawing(&[("0", vec![[0.0, 0.0], [100.0, 0.0]])], "");
    let e = d.ask(json!({"op": "edit", "action": "make_circles", "params": {"block": "NONE"}}))["error"].clone();
    assert_eq!(e["code"], json!("not_found"), "{e}");
    for (params, reason) in [(json!({}), "param_missing"), (json!({"handles": []}), "param_missing"), (json!({"handles": ["100"]}), "not_a_line_circle"), (json!({"all": true}), "not_a_line_circle")] {
        let e = d.ask(json!({"op": "edit", "action": "make_circles", "params": params}))["error"].clone();
        assert_eq!((&e["code"], &e["reason"]), (&json!("bad_args"), &json!(reason)), "{params}: {e}");
    }
    assert_eq!(d.count("LINE"), 1);
}
