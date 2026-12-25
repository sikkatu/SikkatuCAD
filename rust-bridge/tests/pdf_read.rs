// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// A page of a PDF as a drawing. The page is written here by hand, so its truth does not come from the program itself; the
// last test prints a drawing with the program and reads it back.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use cadbridge::{cb_call, cb_close, cb_free_string};
use serde_json::{json, Value};

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn ask(id: u64, r: Value) -> Value {
    let c = CString::new(r.to_string()).unwrap();
    serde_json::from_str(&take(cb_call(id, c.as_ptr()))).unwrap()
}

#[track_caller]
fn call(id: u64, r: Value) -> Value {
    let v = ask(id, r.clone());
    assert_eq!(v["ok"], json!(true), "{r}: {v}");
    v["data"].clone()
}

struct Page(PathBuf);

impl Drop for Page {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A file of one page; `extra` goes into the dictionary of the page, `objects` after the four that every file has.
fn pdf(name: &str, content: &str, extra: &str, objects: &[&str]) -> Page {
    let mut out = String::from("%PDF-1.7\n");
    let mut at = Vec::new();
    let mut put = |out: &mut String, body: &str| {
        at.push(out.len());
        let n = at.len();
        out.push_str(&format!("{n} 0 obj\n{body}\nendobj\n"));
    };
    put(&mut out, "<</Type/Catalog/Pages 2 0 R>>");
    put(&mut out, "<</Type/Pages/Kids[3 0 R]/Count 1>>");
    put(&mut out, &format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 1190.55 841.89]/Contents 4 0 R{extra}>>"));
    put(&mut out, &format!("<</Length {}>>\nstream\n{content}\nendstream", content.len()));
    for o in objects {
        put(&mut out, o);
    }
    let start = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1));
    at.iter().for_each(|a| out.push_str(&format!("{a:010} 00000 n \n")));
    out.push_str(&format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n", at.len() + 1));
    let p = std::env::temp_dir().join(format!("sikkatu-pdf-{name}-{}.pdf", std::process::id()));
    std::fs::write(&p, out).unwrap();
    Page(p)
}

const FONT: &str = "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>";
/// Points in a millimetre.
const K: f64 = 72.0 / 25.4;

fn mm(v: f64) -> String {
    format!("{:.4}", v * K)
}

/// The drawing of a page: what the core tells of it and its scene.
fn drawing(path: &Path, more: Value) -> (Value, Value) {
    let mut of = json!({"path": path});
    more.as_object().unwrap().iter().for_each(|(k, v)| of[k] = v.clone());
    let made = call(0, json!({"op": "new_dxf", "pdf": of}));
    let id = made["session"].as_u64().unwrap();
    let scene = call(id, json!({"op": "scene"}));
    cb_close(id);
    (made["pdf"].clone(), scene)
}

fn prims<'a>(s: &'a Value, kind: &str) -> Vec<&'a Value> {
    s["prims"].as_array().unwrap().iter().filter(|p| p["k"] == kind).collect()
}

#[track_caller]
fn near(v: &Value, want: &[f64], by: f64) {
    let got: Vec<f64> = v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() <= by), "{got:?}, not {want:?}");
}

#[test]
fn lines_arcs_fills_and_words_come_back_in_the_size_of_the_building() {
    // a room of 100 by 60 mm on paper, drawn at 1:100
    let k = 0.552_284_75 * 8.0;
    let content = format!(
        "0.5 w\n{w} w {x0} {y0} {dx} {dy} re S\n\
         {thin} w [{d1} {d2}] 0 d {x0} {ym} m {x1} {ym} l S [] 0 d\n\
         {c0} {ym} m {c0} {a1} {b1} {t} {cx} {t} c {b2} {t} {c1} {a1} {c1} {ym} c {c1} {a2} {b2} {l} {cx} {l} c {b1} {l} {c0} {a2} {c0} {ym} c s\n\
         1 0 0 rg {rx} {ry} {rw} {rh} re f\n\
         1 1 1 rg {mx} {my} {mw} {mh} re f\n\
         0 0 0 rg BT /F1 10 Tf {tx} {ty} Td (Kitchen 12.40) Tj ET\n\
         BT 0 1 -1 0 {sx} {sy} Tm /F1 10 Tf (6000) Tj ET\n\
         BT /F1 8 Tf {px} {py} Td (M 1:100) Tj ET\n\
         BT /F1 8 Tf {ox} {oy} Td (Detail 1:20) Tj ET\n",
        w = mm(0.5), x0 = mm(20.0), y0 = mm(20.0), dx = mm(100.0), dy = mm(60.0), thin = mm(0.13), d1 = mm(3.0), d2 = mm(1.0), ym = mm(50.0), x1 = mm(120.0),
        cx = mm(70.0), c0 = mm(62.0), c1 = mm(78.0), t = mm(58.0), l = mm(42.0), a1 = mm(50.0 + k), a2 = mm(50.0 - k), b1 = mm(70.0 - k), b2 = mm(70.0 + k),
        rx = mm(200.0), ry = mm(100.0), rw = mm(20.0), rh = mm(10.0), mx = mm(60.0), my = mm(45.0), mw = mm(15.0), mh = mm(6.0),
        tx = mm(62.0), ty = mm(46.0), sx = mm(130.0), sy = mm(20.0), px = mm(350.0), py = mm(10.0), ox = mm(100.0), oy = mm(200.0),
    );
    let page = pdf("plan", &content, "/Resources<</Font<</F1 5 0 R>>>>", &[FONT]);
    let (told, s) = drawing(&page.0, json!({}));
    // the scale nearest to the stamp, not the one of a detail
    assert_eq!((told["scale"].as_f64(), told["scale_from"].as_str()), (Some(100.0), Some("page")), "{told}");
    assert_eq!(told["scales"].as_array().unwrap().len(), 2);
    near(&told["size_mm"], &[420.0, 297.0], 0.1);
    assert_eq!(s["units"], "Millimeters");

    let room = &prims(&s, "POLY")[0];
    near(&room["p"], &[2000.0, 2000.0, 0.0, 12000.0, 2000.0, 0.0, 12000.0, 8000.0, 0.0, 2000.0, 8000.0, 0.0, 2000.0, 2000.0, 0.0], 0.1);
    assert_eq!((room["closed"].as_bool(), room["lw"].as_i64()), (Some(true), Some(50)));
    let dashed = &prims(&s, "LINE")[0];
    near(&dashed["p"], &[2000.0, 5000.0, 0.0, 12000.0, 5000.0, 0.0], 0.1);
    near(&dashed["lt"], &[300.0, -100.0], 0.5);
    // four curves of the page are one circle
    let round = prims(&s, "CIRCLE");
    assert_eq!(round.len(), 1, "{round:?}");
    near(&round[0]["c"], &[7000.0, 5000.0, 0.0], 0.5);
    assert!((round[0]["r"].as_f64().unwrap() - 800.0).abs() < 0.5);
    // a red area, and the white one that hides what is under the words
    let fills = prims(&s, "FILL");
    assert_eq!(fills.iter().map(|f| (f["ty"].as_str().unwrap(), f["col"].as_u64().unwrap())).collect::<Vec<_>>(), [("HATCH", 0xFF0000), ("WIPEOUT", 0xFFFFFF)]);
    let words = prims(&s, "TEXT");
    assert_eq!(words.iter().map(|t| t["s"].as_str().unwrap()).collect::<Vec<_>>(), ["Kitchen 12.40", "6000", "M 1:100", "Detail 1:20"]);
    near(&words[0]["p"], &[6200.0, 4600.0, 0.0], 0.5);
    // capitals of Helvetica are 0.72 of its size
    let cap = words[0]["ht"].as_f64().unwrap();
    assert!((cap - 0.72 * 10.0 / K * 100.0).abs() < 6.0, "{cap}");
    assert!((words[1]["rot"].as_f64().unwrap() - 90.0).abs() < 1e-6);
    // without layers in the file the pens part the lines
    assert_eq!((room["l"].as_str(), dashed["l"].as_str()), (Some("PDF 0.50 mm"), Some("PDF 0.13 mm")));
}

#[test]
fn the_scale_can_be_given_or_measured() {
    let page = pdf("bare", &format!("{} {} m {} {} l S", mm(10.0), mm(10.0), mm(60.0), mm(10.0)), "", &[]);
    let long = |more: Value| {
        let (told, s) = drawing(&page.0, more);
        let p = prims(&s, "LINE")[0]["p"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
        (told["scale_from"].as_str().unwrap().to_string(), (p[3] - p[0]).round())
    };
    assert_eq!(long(json!({})), ("none".into(), 50.0), "nothing tells it: the millimetres of the paper");
    assert_eq!(long(json!({"scale": 50})), ("given".into(), 2500.0));
    // the line is 6 m long: two points on the paper and the length between them
    assert_eq!(long(json!({"known": {"p": [10, 10, 60, 10], "length": 6000}})), ("known".into(), 6000.0));
    let bad = ask(0, json!({"op": "new_dxf", "pdf": {"path": page.0, "scale": -3}}));
    assert_eq!(bad["error"]["reason"], "bad_scale", "{bad}");
}

#[test]
fn layers_clips_and_turned_pages_are_kept() {
    let content = format!(
        "/OC /L0 BDC {a} {b} m {c} {b} l S EMC\n\
         q {x} {y} {w} {w} re W n /OC /L1 BDC {far0} {mid} m {far1} {mid} l S EMC Q\n",
        a = mm(10.0), b = mm(10.0), c = mm(110.0), x = mm(200.0), y = mm(100.0), w = mm(50.0), far0 = mm(150.0), far1 = mm(400.0), mid = mm(125.0),
    );
    let extra = "/Resources<</Properties<</L0 5 0 R/L1 6 0 R>>>>";
    let layers = ["<</Type/OCG/Name(A-WALL)>>", "<</Type/OCG/Name<FEFF0421044204350 43D0430>>>"];
    let page = pdf("layers", &content, extra, &layers);
    let (_, s) = drawing(&page.0, json!({"scale": 1}));
    let l = prims(&s, "LINE");
    assert_eq!(l.iter().map(|p| p["l"].as_str().unwrap()).collect::<Vec<_>>(), ["A-WALL", "Стена"]);
    near(&l[1]["p"], &[200.0, 125.0, 0.0, 250.0, 125.0, 0.0], 0.01);

    // a page that is shown turned to the right by a right angle
    let page = pdf("turned", &format!("{} {} m {} {} l S", mm(10.0), mm(20.0), mm(110.0), mm(20.0)), "/Rotate 90", &[]);
    let (told, s) = drawing(&page.0, json!({"scale": 1}));
    near(&told["size_mm"], &[297.0, 420.0], 0.1);
    near(&prims(&s, "LINE")[0]["p"], &[20.0, 410.0, 0.0, 20.0, 310.0, 0.0], 0.05);
}

#[test]
fn a_page_without_lines_says_so() {
    let page = pdf("empty", "q Q", "", &[]);
    let r = ask(0, json!({"op": "new_dxf", "pdf": {"path": page.0}}));
    assert_eq!(r["error"]["reason"], "pdf_page_is_picture", "{r}");
    let r = ask(0, json!({"op": "new_dxf", "pdf": {"path": page.0, "page": 7}}));
    assert_eq!(r["error"]["reason"], "no_such_page", "{r}");
    let other = Page(std::env::temp_dir().join(format!("sikkatu-pdf-none-{}.pdf", std::process::id())));
    std::fs::write(&other.0, b"these are words and not a page").unwrap();
    let r = ask(0, json!({"op": "pdf_pages", "path": other.0}));
    assert_eq!(r["error"]["reason"], "not_a_pdf", "{r}");
}

/// What the program prints it reads back: a plan at 1:50 loses no line.
#[test]
fn a_printed_drawing_comes_back() {
    let made = call(0, json!({"op": "new_dxf"}));
    let id = made["session"].as_u64().unwrap();
    let mut edits = Vec::new();
    for i in 0..30 {
        let (x, y) = (f64::from(i) * 211.3, f64::from(i % 7) * 503.7);
        edits.push(json!({"action": "add", "params": {"type": "LINE", "geom": {"start": [x, y], "end": [x + 900.0, y + 333.0]}}}));
    }
    edits.push(json!({"action": "add", "params": {"type": "TEXT", "geom": {"at": [1000, 4500], "height": 250, "text": "Кухня 14,2 м²"}}}));
    call(id, json!({"op": "edit_batch", "edits": edits}));
    let page = Page(std::env::temp_dir().join(format!("sikkatu-pdf-back-{}.pdf", std::process::id())));
    call(id, json!({"op": "save_as_pdf", "path": page.0, "scale": 50, "paper": "a3", "strip": false}));
    let before = call(id, json!({"op": "scene"}));
    cb_close(id);
    let (told, s) = drawing(&page.0, json!({"scale": 50}));
    assert_eq!(told["scale"], 50.0);
    let ends = |s: &Value| -> Vec<Vec<f64>> { prims(s, "LINE").iter().map(|p| p["p"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()).collect() };
    let (a, b) = (ends(&before), ends(&s));
    assert_eq!((a.len(), b.len()), (30, 30));
    let shift = [b[0][0] - a[0][0], b[0][1] - a[0][1]];
    for (p, q) in a.iter().zip(&b) {
        for i in [0, 1, 3, 4] {
            assert!((p[i] + shift[i % 3] - q[i]).abs() < 0.1, "{p:?} {q:?}");
        }
    }
    let t = prims(&s, "TEXT");
    assert_eq!(t[0]["s"], "Кухня 14,2 м²");
    assert!((t[0]["ht"].as_f64().unwrap() - 250.0).abs() < 8.0, "{}", t[0]);
}
