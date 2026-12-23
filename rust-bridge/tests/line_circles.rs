// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Circles that a drawing holds as straight pieces: found, touched as one, made into circles, and nothing else taken for one.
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

    fn circles(&self) -> Vec<Value> {
        let d = self.call(json!({"op": "line_circles"}));
        let all = d["circles"].as_array().unwrap().clone();
        assert_eq!(d["total"], json!(all.len()));
        all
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
        let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
        let mut h = 0x100;
        for (layer, pts) in runs {
            for w in pts.windows(2) {
                let ([a, b], [c, d]) = (w[0], w[1]);
                out += &format!("0\nLINE\n5\n{h:X}\n100\nAcDbEntity\n8\n{layer}\n100\nAcDbLine\n10\n{a}\n20\n{b}\n30\n0\n11\n{c}\n21\n{d}\n31\n0\n");
                h += 1;
            }
        }
        let path = self.0.join("a.dxf");
        std::fs::write(&path, out + more + "0\nENDSEC\n0\nEOF\n").unwrap();
        Doc::open(&path)
    }
}

/// `n` lines round `(x, y)` with the half-axes `rx` and `ry`, every corner rounded to `step`.
fn ring(n: usize, [x, y]: [f64; 2], [rx, ry]: [f64; 2], step: f64) -> Vec<[f64; 2]> {
    let corner = |i: usize| {
        let t = (i % n) as f64 / n as f64 * TAU;
        [x + rx * t.cos(), y + ry * t.sin()].map(|v| if step > 0.0 { (v / step).round() * step } else { v })
    };
    (0..=n).map(corner).collect()
}

fn close(v: &Value, wanted: f64, by: f64) {
    assert!((v.as_f64().unwrap_or(f64::NAN) - wanted).abs() <= by, "{v} is not {wanted}");
}

/// The drawing of an owner of the app: every circle but 33 is a ring of lines, their corners rounded to about 2 mm.
#[test]
fn the_circles_of_a_real_drawing_are_found_and_made() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/mep_dwg/SONSBEEK-BG Water+Gas+CV.dwg");
    if !path.is_file() {
        assert!(std::env::var_os("CI").is_none(), "run tests/data/fetch_samples.py");
        return;
    }
    let d = Doc::open(&path);
    let (lines, circles) = (d.count("LINE"), d.count("CIRCLE"));
    assert_eq!(d.circles().len(), 88);

    // the finger is on one line of the 36: the whole circle answers
    let hit = d.touch(7.992, 7.088, 0.01);
    assert_eq!((&hit["h"], &hit["ty"], &hit["line_circles"]), (&json!("96E"), &json!("LINE"), &json!(88)));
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
    assert_eq!((d.count("LINE"), d.count("CIRCLE")), (lines - 36, circles + 1));
    let one = d.call(json!({"op": "get", "handle": made["created"][0]}));
    assert_eq!((&one["ty"], &one["layer"], &one["color"], &one["lineweight"]), (&json!("CIRCLE"), &json!("STANDARD"), &json!({"aci": 52}), &json!(50)));
    close(&one["geom"]["radius"], 0.2519, 0.0002);

    // the others in one step, and that step back
    assert_eq!(d.make(json!({"all": true}))["created"].as_array().unwrap().len(), 87);
    assert_eq!((d.count("CIRCLE"), d.circles().len()), (circles + 88, 0));
    let dir = Files::new("dwg");
    let saved = dir.0.join("round.dwg");
    d.call(json!({"op": "save_as_dwg", "path": saved}));
    assert_eq!(Doc::open(&saved).count("CIRCLE"), circles + 88);
    d.call(json!({"op": "undo"}));
    d.call(json!({"op": "undo"}));
    assert_eq!((d.count("LINE"), d.count("CIRCLE")), (lines, circles));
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
    let mut open = ring(36, [0.0, 0.0], [100.0; 2], 0.0);
    open.pop();
    for (name, runs) in [
        ("a square", vec![("0", ring(4, [0.0, 0.0], [100.0; 2], 0.0))]),
        ("an octagon", vec![("0", ring(8, [0.0, 0.0], [100.0; 2], 0.0))]),
        ("an ellipse", vec![("0", ring(36, [0.0, 0.0], [100.0, 90.0], 0.0))]),
        ("a flat ellipse", vec![("0", ring(36, [0.0, 0.0], [100.0, 97.0], 0.0))]),
        ("a side cut off", vec![("0", flat)]),
        ("halves on two layers", vec![("A", half), ("B", other)]),
        ("a wave", vec![("0", wave(2000))]),
        ("one line is missing", vec![("0", open)]),
    ] {
        assert_eq!(dir.drawing(&runs, "").circles(), Vec::<Value>::new(), "{name}");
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
    let mut radii: Vec<f64> = d.circles().iter().map(|c| c["radius"].as_f64().unwrap().round()).collect();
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
    let all = d.circles();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!((&all[0]["handles"], &all[0]["pieces"]), (&json!(["A1"]), &json!(40)));
    assert_eq!(d.touch(100.0, 0.0, 1.0)["circle"]["pieces"], json!(40));
    d.make(json!({"handles": ["A1"]}));
    assert_eq!((d.count("LWPOLYLINE"), d.count("CIRCLE")), (1, 1));
}

#[test]
fn a_request_that_names_no_such_circle_says_so() {
    let dir = Files::new("refused");
    let d = dir.drawing(&[("0", vec![[0.0, 0.0], [100.0, 0.0]])], "");
    for (params, reason) in [(json!({}), "param_missing"), (json!({"handles": []}), "param_missing"), (json!({"handles": ["100"]}), "not_a_line_circle"), (json!({"all": true}), "not_a_line_circle")] {
        let e = d.ask(json!({"op": "edit", "action": "make_circles", "params": params}))["error"].clone();
        assert_eq!((&e["code"], &e["reason"]), (&json!("bad_args"), &json!(reason)), "{params}: {e}");
    }
    assert_eq!(d.count("LINE"), 1);
}
