// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Stage С7 (ТЗ 2): where a touch lands. `snap_at` (the point a finger is drawn to, by kind), `measure_points` (the numbers of
// a measurement), the scene that a session keeps between touches, and the time of a touch on the biggest drawings of
// `tests/data` (`pick_snap_timing`, run by hand: it prints the table for NOTES.md).
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::call;
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

fn setup() -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("sikkatu-pick-snap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        cadbridge::api_global::set_dir(d.to_str().unwrap()).unwrap();
        for (name, rel) in [
            ("fzk.ifc", "ref_ifc/AC20-FZK-Haus.ifc"),
            ("ex2000.dxf", "roundtrip/example_2000.dxf"),
            ("sparingen.dwg", "mep_dwg/SONSBEEK-V1 Sparingen.dwg"),
            ("water.dwg", "mep_dwg/SONSBEEK-V1 Water+Gas+CV.dwg"),
        ] {
            let src = data(rel);
            assert!(src.exists(), "fixture missing: {rel} (run tests/data/fetch_samples.py)");
            std::fs::copy(&src, d.join(name)).unwrap();
        }
        d
    });
    ok(json!({"op": "close_all"}));
    guard
}

fn ask(req: Value) -> (u16, Value) {
    let (s, b) = call(&req.to_string(), true);
    (s, serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}")))
}

fn ok(req: Value) -> Value {
    let (s, v) = ask(req.clone());
    assert_eq!(s, 200, "{req} -> {v}");
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

fn fail(req: Value, code: &str) {
    let (_, v) = ask(req.clone());
    assert_eq!(v["error"]["code"], code, "{req} -> {v}");
}

fn new_doc() -> u64 {
    ok(json!({"op": "new_dxf", "units": "mm"}))["session"].as_u64().unwrap()
}

fn add(s: u64, ty: &str, layer: &str, geom: Value) -> String {
    let d = ok(json!({"op": "add", "session": s, "type": ty, "layer": layer, "params": geom}));
    d["h"].as_str().unwrap_or_else(|| panic!("no handle in {d}")).to_string()
}

fn snap(s: u64, x: f64, y: f64, tol: f64) -> Value {
    ok(json!({"op": "snap_at", "session": s, "x": x, "y": y, "tol": tol}))["snap"].clone()
}

fn snap_kinds(s: u64, x: f64, y: f64, tol: f64, kinds: Value) -> Value {
    ok(json!({"op": "snap_at", "session": s, "x": x, "y": y, "tol": tol, "kinds": kinds}))["snap"].clone()
}

fn pick(s: u64, x: f64, y: f64, tol: f64) -> Vec<Value> {
    ok(json!({"op": "pick_at", "session": s, "x": x, "y": y, "tol": tol}))["hits"].as_array().unwrap().clone()
}

fn at(v: &Value) -> (f64, f64) {
    (v["x"].as_f64().unwrap(), v["y"].as_f64().unwrap())
}

fn is(v: &Value, p: (f64, f64)) -> bool {
    let (x, y) = at(v);
    (x - p.0).abs() < 1e-6 && (y - p.1).abs() < 1e-6
}

#[test]
fn snap_kinds_each_kind_on_a_small_drawing() {
    let _g = setup();
    let s = new_doc();
    let l1 = add(s, "LINE", "0", json!({"start": [0, 0], "end": [100, 0]}));
    let l2 = add(s, "LINE", "0", json!({"start": [50, -50], "end": [50, 50]}));
    let l3 = add(s, "LINE", "0", json!({"start": [0, 100], "end": [100, 100]}));
    let circle = add(s, "CIRCLE", "0", json!({"center": [200, 0], "radius": 30}));
    let arc = add(s, "ARC", "0", json!({"center": [200, 200], "radius": 50, "a0": 0, "a1": 90}));
    let pt = add(s, "POINT", "0", json!({"at": [300, 0]}));
    let chord = add(s, "LINE", "0", json!({"start": [150, 10], "end": [250, 10]}));

    // the end of a line
    let r = snap(s, 2.0, 1.0, 5.0);
    assert_eq!((r["kind"].as_str(), r["h"].as_str()), (Some("end"), Some(l1.as_str())), "{r}");
    assert!(is(&r, (0.0, 0.0)), "{r}");
    assert!((r["dist"].as_f64().unwrap() - 5f64.sqrt()).abs() < 1e-9);
    // the middle of a line (nothing else within reach)
    let r = snap(s, 49.0, 101.0, 5.0);
    assert_eq!((r["kind"].as_str(), r["h"].as_str()), (Some("mid"), Some(l3.as_str())), "{r}");
    assert!(is(&r, (50.0, 100.0)));
    // two lines cross at the middle of both: the crossing wins over the middles
    let r = snap(s, 52.0, 2.0, 5.0);
    assert_eq!(r["kind"], "intersection", "{r}");
    assert!(is(&r, (50.0, 0.0)));
    assert!(matches!(r["h"].as_str(), Some(h) if h == l1 || h == l2), "{r}");
    // the centre of a circle and of an arc
    let r = snap(s, 203.0, 3.0, 5.0);
    assert_eq!((r["kind"].as_str(), r["h"].as_str()), (Some("center"), Some(circle.as_str())), "{r}");
    assert!(is(&r, (200.0, 0.0)));
    let r = snap(s, 198.0, 199.0, 5.0);
    assert_eq!((r["kind"].as_str(), r["h"].as_str()), (Some("center"), Some(arc.as_str())), "{r}");
    // the ends of the arc, and its middle
    let r = snap(s, 250.0, 201.0, 5.0);
    assert_eq!((r["kind"].as_str(), r["h"].as_str()), (Some("end"), Some(arc.as_str())), "{r}");
    assert!(is(&r, (250.0, 200.0)));
    let (mx, my) = (200.0 + 50.0 * 45f64.to_radians().cos(), 200.0 + 50.0 * 45f64.to_radians().sin());
    let r = snap(s, mx + 1.0, my - 1.0, 5.0);
    assert_eq!(r["kind"], "mid", "{r}");
    assert!(is(&r, (mx, my)), "{r}");
    // a point
    let r = snap(s, 301.0, 1.0, 5.0);
    assert_eq!((r["kind"].as_str(), r["h"].as_str()), (Some("node"), Some(pt.as_str())), "{r}");
    assert!(is(&r, (300.0, 0.0)));
    // a line meets a circle: (200 - sqrt(30² - 10²), 10)
    let x = 200.0 - (900.0f64 - 100.0).sqrt();
    let r = snap(s, x - 1.0, 11.0, 3.0);
    assert_eq!(r["kind"], "intersection", "{r}");
    assert!(is(&r, (x, 10.0)), "{r}");
    assert!(matches!(r["h"].as_str(), Some(h) if h == chord || h == circle), "{r}");
    // the nearest point of a line, where nothing stronger is in reach
    let r = snap(s, 30.0, 2.0, 5.0);
    assert_eq!((r["kind"].as_str(), r["h"].as_str()), (Some("nearest"), Some(l1.as_str())), "{r}");
    assert!(is(&r, (30.0, 0.0)));
    // ... and of a circle, and not beyond the end of an arc
    let r = snap(s, 200.0, 33.0, 5.0);
    assert_eq!((r["kind"].as_str(), r["h"].as_str()), (Some("nearest"), Some(circle.as_str())), "{r}");
    assert!(is(&r, (200.0, 30.0)));
    let r = snap(s, 200.0 - 40.0, 200.0, 12.0);
    assert!(r.is_null(), "the other side of the circle is not the arc: {r}");
    // nothing in reach
    assert!(snap(s, 1000.0, 1000.0, 5.0).is_null());
    // only the kinds that were asked for
    let r = snap_kinds(s, 2.0, 1.0, 5.0, json!(["nearest"]));
    assert_eq!(r["kind"], "nearest", "{r}");
    assert!(is(&r, (2.0, 0.0)));
    assert!(snap_kinds(s, 30.0, 2.0, 5.0, json!(["end", "mid"])).is_null());
    // a layer that is off, or one that the caller skips, has no points
    let r = ok(json!({"op": "snap_at", "session": s, "x": 2.0, "y": 1.0, "tol": 5.0, "skip_layers": ["0"]}));
    assert!(r["snap"].is_null());
    ok(json!({"op": "edit", "session": s, "action": "set_layer_props", "params": {"name": "0", "visible": false}}));
    assert!(snap(s, 2.0, 1.0, 5.0).is_null());
    ok(json!({"op": "close", "session": s}));
}

#[test]
fn snap_at_refuses_what_it_cannot_answer() {
    let _g = setup();
    let s = new_doc();
    add(s, "LINE", "0", json!({"start": [0, 0], "end": [10, 0]}));
    fail(json!({"op": "snap_at", "session": s, "x": 1, "y": 1}), "bad_args");
    fail(json!({"op": "snap_at", "session": s, "x": 1, "y": 1, "tol": 0}), "bad_args");
    fail(json!({"op": "snap_at", "session": s, "x": 1, "tol": 1}), "bad_args");
    fail(json!({"op": "snap_at", "session": s, "x": 1, "y": 1, "tol": 1, "kinds": ["corner"]}), "bad_args");
    fail(json!({"op": "snap_at", "session": s, "x": 1, "y": 1, "tol": 1, "kinds": "end"}), "bad_args");
    ok(json!({"op": "close", "session": s}));
    // an IFC model is not snapped to
    let f = ok(json!({"op": "open", "file": "fzk.ifc"}))["session"].as_u64().unwrap();
    fail(json!({"op": "snap_at", "session": f, "x": 1, "y": 1, "tol": 1}), "not_supported_for_format");
    // but the arithmetic of a measurement does not care what is open
    let m = ok(json!({"op": "measure_points", "session": f, "kind": "distance", "points": [[0, 0], [3, 4]]}));
    assert_eq!(m["distance"], 5.0);
    ok(json!({"op": "close", "session": f}));
}

#[test]
fn measure_points_through_the_api() {
    let _g = setup();
    let m = ok(json!({"op": "measure_points", "kind": "area", "points": [[0, 0], [4, 0], [4, 3], [0, 3]]}));
    assert_eq!((m["area"].as_f64(), m["perimeter"].as_f64(), m["points"].as_u64()), (Some(12.0), Some(14.0), Some(4)));
    let m = ok(json!({"op": "measure_points", "kind": "angle", "points": [[1, 0], [0, 0], [0, 1]]}));
    assert!((m["degrees"].as_f64().unwrap() - 90.0).abs() < 1e-9);
    fail(json!({"op": "measure_points", "kind": "area", "points": [[0, 0], [1, 1]]}), "bad_args");
}

/// Two entities on top of each other come nearest first, then by handle; the ones beyond `tol` are not there;
/// and what a touch finds follows the drawing through an edit, an undo and a redo (the session keeps a scene).
#[test]
fn pick_overlap() {
    let _g = setup();
    let s = new_doc();
    let a = add(s, "LINE", "0", json!({"start": [0, 0], "end": [100, 0]}));
    let b = add(s, "LINE", "0", json!({"start": [0, 1], "end": [100, 1]}));
    let c = add(s, "LINE", "0", json!({"start": [0, 3], "end": [100, 3]}));
    // nearest first
    let h = pick(s, 40.0, 0.2, 5.0);
    let order: Vec<&str> = h.iter().map(|x| x["h"].as_str().unwrap()).collect();
    assert_eq!(order, [a.as_str(), b.as_str(), c.as_str()], "{h:?}");
    assert!(h[0]["dist"].as_f64().unwrap() <= h[1]["dist"].as_f64().unwrap());
    // the same distance: by handle
    let h = pick(s, 40.0, 0.5, 5.0);
    assert_eq!((h[0]["h"].as_str(), h[1]["h"].as_str()), (Some(a.as_str()), Some(b.as_str())), "{h:?}");
    // the tolerance cuts
    assert_eq!(pick(s, 40.0, 0.2, 1.0).len(), 2);
    assert_eq!(pick(s, 40.0, 0.2, 0.5).len(), 1);

    // an edit changes what a touch finds ...
    assert_eq!(pick(s, 40.0, 50.0, 1.0).len(), 0);
    ok(json!({"op": "edit", "session": s, "target": a, "action": "set_geom", "params": {"start": [0, 50], "end": [100, 50]}}));
    let h = pick(s, 40.0, 50.0, 1.0);
    assert_eq!(h.len(), 1, "{h:?}");
    assert_eq!(h[0]["h"], a.as_str());
    assert!(snap(s, 2.0, 51.0, 3.0).get("h").is_some(), "a snap follows the edit too");
    assert!(pick(s, 40.0, 0.0, 0.5).is_empty(), "the line is not where it was");
    // ... an undo brings the old drawing back ...
    ok(json!({"op": "undo", "session": s}));
    assert!(pick(s, 40.0, 50.0, 1.0).is_empty());
    assert_eq!(pick(s, 40.0, 0.0, 0.5).len(), 1);
    // ... and a redo the new one
    ok(json!({"op": "redo", "session": s}));
    assert_eq!(pick(s, 40.0, 50.0, 1.0).len(), 1);
    // an entity that is added is found by the next touch, one that is deleted is not
    let d = add(s, "CIRCLE", "0", json!({"center": [500, 500], "radius": 10}));
    assert_eq!(pick(s, 510.0, 500.0, 1.0)[0]["h"], d.as_str());
    ok(json!({"op": "edit", "session": s, "target": d, "action": "delete", "params": {}}));
    assert!(pick(s, 510.0, 500.0, 1.0).is_empty());
    ok(json!({"op": "close", "session": s}));
}

/// `pick_at` with `geom`: the shapes to outline, in drawing units; a hatch-like crowd is cut, the box stays.
#[test]
fn pick_geom_says_what_to_outline() {
    let _g = setup();
    let s = new_doc();
    let line = add(s, "LINE", "0", json!({"start": [0, 0], "end": [100, 50]}));
    let circle = add(s, "CIRCLE", "0", json!({"center": [300, 0], "radius": 20}));
    let arc = add(s, "ARC", "0", json!({"center": [500, 0], "radius": 30, "a0": 10, "a1": 100}));
    let rect = add(s, "RECT", "0", json!({"p1": [700, 0], "p2": [800, 100]}));
    let text = add(s, "TEXT", "0", json!({"at": [900, 0], "height": 10, "text": "Hello"}));
    let geom = |x: f64, y: f64, tol: f64| -> Value {
        let d = ok(json!({"op": "pick_at", "session": s, "x": x, "y": y, "tol": tol, "geom": true}));
        d["hits"][0].clone()
    };
    // without `geom` the reply is what it was
    assert!(pick(s, 50.0, 25.0, 1.0)[0].get("geom").is_none());
    let h = geom(50.0, 25.0, 1.0);
    assert_eq!(h["h"], line.as_str());
    assert_eq!(h["geom"], json!([{"k": "line", "p": [0.0, 0.0, 100.0, 50.0]}]));
    assert!(h.get("geom_truncated").is_none());
    let h = geom(320.0, 0.0, 1.0);
    assert_eq!(h["h"], circle.as_str());
    assert_eq!(h["geom"], json!([{"k": "circle", "c": [300.0, 0.0], "r": 20.0}]));
    let h = geom(500.0 + 30.0 * 50f64.to_radians().cos(), 30.0 * 50f64.to_radians().sin(), 1.0);
    assert_eq!(h["h"], arc.as_str());
    assert_eq!(h["geom"][0]["k"], "arc");
    assert_eq!((h["geom"][0]["a0"].as_f64(), h["geom"][0]["a1"].as_f64(), h["geom"][0]["r"].as_f64()), (Some(10.0), Some(100.0), Some(30.0)));
    let h = geom(750.0, 0.0, 1.0);
    assert_eq!(h["h"], rect.as_str());
    assert_eq!(h["geom"][0]["k"], "poly");
    assert_eq!(h["geom"][0]["closed"], true);
    let n = h["geom"][0]["p"].as_array().unwrap().len();
    assert!(n == 8 || n == 10, "the corners, the first one repeated or not: {h}");
    let h = geom(910.0, 5.0, 0.5);
    assert_eq!(h["h"], text.as_str());
    assert_eq!((h["geom"][0]["k"].as_str(), h["geom"][0]["p"].as_array().unwrap().len()), (Some("poly"), 8));
    // a polyline of ten thousand vertices is cut short and says so
    let pts: Vec<Value> = (0..10_000).map(|i| json!([1000 + i, (i % 7) as f64])).collect();
    let big = add(s, "LWPOLYLINE", "0", json!({"pts": pts}));
    let h = geom(1100.0, 100.0 % 7.0, 1.0);
    assert_eq!(h["h"], big.as_str(), "{h}");
    assert_eq!(h["geom"], json!([]));
    assert_eq!(h["geom_truncated"], true);
    assert_eq!(h["bbox"][0], 1000.0, "the box is still the whole polyline");
    ok(json!({"op": "close", "session": s}));
}

/// A touch costs a scan, not a rebuild: on the biggest drawings of `tests/data`, the time of 200 touches. Run by hand
/// (`cargo test --release --test pick_snap -- --ignored --nocapture`); the table goes to NOTES.md.
#[test]
#[ignore]
fn pick_snap_timing() {
    let _g = setup();
    for (file, what) in [("ex2000.dxf", "DXF, the biggest"), ("sparingen.dwg", "SONSBEEK-V1 Sparingen.dwg"), ("water.dwg", "SONSBEEK-V1 Water+Gas+CV.dwg")] {
        let t0 = std::time::Instant::now();
        let s = ok(json!({"op": "open", "file": file}))["session"].as_u64().unwrap();
        let open_ms = t0.elapsed().as_secs_f64() * 1e3;
        let info = ok(json!({"op": "info", "session": s}));
        let b: Vec<f64> = info["bounds"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let (w, h) = (b[3] - b[0], b[4] - b[1]);
        let tol = w.max(h) / 100.0;
        let mut seed = 12345u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        let anywhere: Vec<(f64, f64)> = (0..200).map(|_| (b[0] + next() * w, b[1] + next() * h)).collect();
        // touches on the drawing: a vertex or an end of what the scene holds, moved by up to a third of the tolerance
        let scene = ok(json!({"op": "scene", "session": s}));
        let mut verts: Vec<(f64, f64)> = Vec::new();
        for p in scene["prims"].as_array().unwrap() {
            let flat = |v: &Value| -> Vec<f64> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default() };
            match p["k"].as_str().unwrap_or("") {
                "LINE" => {
                    let q = flat(&p["p"]);
                    verts.push((q[0], q[1]));
                    verts.push((q[3], q[4]));
                }
                "POLY" | "FACE" => {
                    let q = flat(&p["p"]);
                    let step = (q.len() / 3 / 40).max(1);
                    for i in (0..q.len() / 3).step_by(step) {
                        verts.push((q[i * 3], q[i * 3 + 1]));
                    }
                }
                "CIRCLE" | "ARC" => {
                    let c = flat(&p["c"]);
                    verts.push((c[0] + p["r"].as_f64().unwrap_or(0.0), c[1]));
                }
                _ => {}
            }
        }
        assert!(!verts.is_empty());
        let on: Vec<(f64, f64)> = (0..200)
            .map(|_| {
                let v = verts[(next() * verts.len() as f64) as usize % verts.len()];
                (v.0 + (next() - 0.5) * tol / 1.5, v.1 + (next() - 0.5) * tol / 1.5)
            })
            .collect();
        // the first touch builds the index
        let t = std::time::Instant::now();
        ok(json!({"op": "pick_at", "session": s, "x": anywhere[0].0, "y": anywhere[0].1, "tol": tol}));
        let first_ms = t.elapsed().as_secs_f64() * 1e3;
        let mut stats = Vec::new();
        for (set, pts) in [("anywhere", &anywhere), ("on the drawing", &on)] {
            for op in ["pick_at", "snap_at"] {
                let mut ms: Vec<f64> = pts
                    .iter()
                    .map(|(x, y)| {
                        let t = std::time::Instant::now();
                        ok(json!({"op": op, "session": s, "x": x, "y": y, "tol": tol}));
                        t.elapsed().as_secs_f64() * 1e3
                    })
                    .collect();
                ms.sort_by(|p, q| p.partial_cmp(q).unwrap());
                stats.push((format!("{op}, {set}"), ms[ms.len() / 2], ms[ms.len() * 95 / 100], ms[ms.len() - 1]));
            }
        }
        let prims: u64 = info["classes"].as_array().map(|c| c.iter().filter_map(|x| x["count"].as_u64()).sum()).unwrap_or(0);
        println!("{what}: open {open_ms:.0} ms, first touch {first_ms:.1} ms (builds the index), ~{prims} entities");
        for (op, p50, p95, max) in stats {
            println!("  {op}: p50 {p50:.3} ms, p95 {p95:.3} ms, max {max:.3} ms (200 touches)");
        }
        ok(json!({"op": "close", "session": s}));
    }
}

// A long outline is cut into chunks with a box each (`PickIndex::chunks`): a touch must answer as a full scan would,
// whatever part of the outline it lands on, for an open and for a closed polyline (the closing segment is long).
#[test]
fn long_outlines_answer_like_a_full_scan() {
    let _g = setup();
    let n = 2500usize;
    let pts: Vec<(f64, f64)> = (0..n).map(|i| (i as f64 * 3.0, 40.0 * (i as f64 * 0.07).sin() + (i % 2) as f64 * 0.5)).collect();
    let json_pts: Vec<Value> = pts.iter().map(|p| json!([p.0, p.1])).collect();

    let seg_dist = |q: (f64, f64), a: (f64, f64), b: (f64, f64)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l2 = dx * dx + dy * dy;
        let t = if l2 == 0.0 { 0.0 } else { (((q.0 - a.0) * dx + (q.1 - a.1) * dy) / l2).clamp(0.0, 1.0) };
        (q.0 - (a.0 + t * dx)).hypot(q.1 - (a.1 + t * dy))
    };
    for closed in [false, true] {
        let s = new_doc();
        let h = add(s, "LWPOLYLINE", "0", json!({"pts": json_pts, "closed": closed}));
        let nseg = if closed { n } else { n - 1 };
        let mut seed = 12345u64;
        let mut rnd = |lo: f64, hi: f64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            lo + (hi - lo) * ((seed >> 11) as f64 / (1u64 << 53) as f64)
        };
        let (mut near_hits, mut far_misses) = (0, 0);
        for k in 0..300 {
            // a third of the touches land on the outline, the rest anywhere around it
            let q = if k % 3 == 0 {
                let i = (rnd(0.0, 1.0) * (n - 1) as f64) as usize;
                (pts[i].0 + rnd(-4.0, 4.0), pts[i].1 + rnd(-4.0, 4.0))
            } else {
                (rnd(-50.0, 7550.0), rnd(-90.0, 90.0))
            };
            let tol = rnd(1.0, 12.0);
            let dist = (0..nseg).map(|s| seg_dist(q, pts[s], pts[(s + 1) % n])).fold(f64::INFINITY, f64::min);
            let vertex = (0..n).map(|i| (i, (q.0 - pts[i].0).hypot(q.1 - pts[i].1))).fold((0, f64::INFINITY), |a, b| if b.1 < a.1 { b } else { a });

            let hits = pick(s, q.0, q.1, tol);
            if dist <= tol - 1e-9 {
                assert_eq!(hits.len(), 1, "closed={closed} q={q:?} tol={tol} dist={dist}: {hits:?}");
                assert_eq!(hits[0]["h"].as_str(), Some(h.as_str()));
                assert!((hits[0]["dist"].as_f64().unwrap() - dist).abs() < 1e-6, "{} vs {dist}", hits[0]["dist"]);
                near_hits += 1;
            } else if dist > tol + 1e-9 {
                assert!(hits.is_empty(), "closed={closed} q={q:?} tol={tol} dist={dist}: {hits:?}");
                far_misses += 1;
            }

            let near = snap_kinds(s, q.0, q.1, tol, json!(["nearest"]));
            if dist <= tol - 1e-9 {
                assert!((near["dist"].as_f64().unwrap() - dist).abs() < 1e-6, "{near} vs {dist}");
            } else if dist > tol + 1e-9 {
                assert!(near.is_null(), "{near}");
            }
            // all kinds: the strongest one that has a point within `tol` wins (end, then mid, then nearest)
            let mid_d = (0..nseg)
                .map(|s| {
                    let (a, b) = (pts[s], pts[(s + 1) % n]);
                    (q.0 - (a.0 + b.0) / 2.0).hypot(q.1 - (a.1 + b.1) / 2.0)
                })
                .fold(f64::INFINITY, f64::min);
            let margin = |d: f64| (d - tol).abs() < 1e-9;
            if !(margin(vertex.1) || margin(mid_d) || margin(dist)) {
                let all = snap(s, q.0, q.1, tol);
                let (want, want_d) = if vertex.1 <= tol {
                    (Some("end"), vertex.1)
                } else if mid_d <= tol {
                    (Some("mid"), mid_d)
                } else if dist <= tol {
                    (Some("nearest"), dist)
                } else {
                    (None, 0.0)
                };
                assert_eq!(all["kind"].as_str(), want, "closed={closed} q={q:?} tol={tol}: {all}");
                if want.is_some() {
                    assert!((all["dist"].as_f64().unwrap() - want_d).abs() < 1e-6, "{all} vs {want_d}");
                }
            }
            let end = snap_kinds(s, q.0, q.1, tol, json!(["end"]));
            if vertex.1 <= tol - 1e-9 {
                assert!(is(&end, pts[vertex.0]), "closed={closed} q={q:?} tol={tol}: {end} vs vertex {} {:?}", vertex.0, pts[vertex.0]);
            } else if vertex.1 > tol + 1e-9 {
                assert!(end.is_null(), "{end}");
            }
        }
        assert!(near_hits > 40 && far_misses > 40, "the touches should cover both: {near_hits} {far_misses}");
    }
}
