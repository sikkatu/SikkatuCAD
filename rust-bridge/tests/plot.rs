// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The drawing on paper. The PDF is read back here by a reader of its own, which knows nothing of how it was written, and
// what is on its pages is measured with a ruler: a metre of the house at 1:50 is 20 mm.
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use acadrust::entities::{Circle, EntityType, Line, LwPolyline, Viewport};
use acadrust::objects::ObjectType;
use acadrust::types::{Color, Vector2, Vector3};
use acadrust::CadDocument;
use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

const MM: f64 = 72.0 / 25.4;

// ---------------------------------------------------------------- a drawing in the core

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

    fn ask(&self, request: Value) -> Value {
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
    fn refused(&self, request: Value) -> String {
        let reply = self.ask(request.clone());
        assert_eq!(reply["ok"], json!(false), "{request}: {reply}");
        reply["error"]["reason"].as_str().or(reply["error"]["code"].as_str()).unwrap().to_string()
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
        // before the first letter: a font with Chinese for the computers that have none
        static FONTS: std::sync::Once = std::sync::Once::new();
        FONTS.call_once(|| std::env::set_var("SIKKATU_FONT_DIRS", concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/fonts")));
        let dir = std::env::temp_dir().join(format!("sikkatu-plot-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Files(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// A drawing of these objects (DXF text) with this unit and these layers: name, flags, colour, printed or not.
    fn drawing(&self, unit: i16, layers: &[(&str, u8, i16, bool)], entities: &str) -> Doc {
        let layers: String = [("0", 0, 7, true)].iter().chain(layers).map(|(n, f, c, p)| format!("0\nLAYER\n5\n{:X}\n100\nAcDbSymbolTableRecord\n100\nAcDbLayerTableRecord\n2\n{n}\n70\n{f}\n62\n{c}\n6\nContinuous\n290\n{}\n", 0x500 + n.len(), u8::from(*p))).collect();
        let text = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1021\n9\n$INSUNITS\n70\n{unit}\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLTYPE\n70\n1\n0\nLTYPE\n5\n600\n2\nDASHED\n70\n0\n3\n__ __\n72\n65\n73\n2\n40\n15.0\n49\n10.0\n49\n-5.0\n0\nENDTAB\n\
             0\nTABLE\n2\nLAYER\n70\n4\n{layers}0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        );
        let path = self.path("plan.dxf");
        std::fs::write(&path, text).unwrap();
        Doc::open(&path)
    }

    /// A drawing in millimetres made here, with its layouts.
    fn made(&self, doc: &CadDocument) -> Doc {
        let path = self.path("made.dxf");
        acadrust::io::dxf::DxfWriter::new(doc).write_to_file(&path).unwrap();
        Doc::open(&path)
    }

    #[track_caller]
    fn pdf(&self, d: &Doc, mut request: Value) -> Pdf {
        let path = self.path("out.pdf");
        request["op"] = json!("save_as_pdf");
        request["path"] = json!(path);
        let reply = d.call(request);
        let pdf = Pdf::read(&std::fs::read(&path).unwrap(), reply);
        assert!(!self.path("out.pdf.partial").exists());
        pdf
    }
}

fn line(layer: &str, a: [f64; 2], b: [f64; 2]) -> String {
    format!("0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n", a[0], a[1], b[0], b[1])
}

fn words(layer: &str, at: [f64; 2], h: f64, s: &str) -> String {
    format!("0\nTEXT\n8\n{layer}\n10\n{}\n20\n{}\n40\n{h}\n1\n{s}\n", at[0], at[1])
}

// ---------------------------------------------------------------- a reader of PDF files

/// One line on a page: its points in millimetres, its colour, its width in millimetres, its dashes, its layer.
#[derive(Clone, Debug)]
struct Stroke {
    points: Vec<[f64; 2]>,
    curves: usize,
    rgb: [u8; 3],
    width: f64,
    dash: Vec<f64>,
    layer: Option<String>,
    /// What the clips around it leave, millimetres.
    clip: [f64; 4],
    fill: bool,
}

#[derive(Default, Debug)]
struct Page {
    size: [f64; 2],
    strokes: Vec<Stroke>,
    /// Texts with the left end of their rows, millimetres.
    texts: Vec<(String, [f64; 2])>,
    dict: String,
}

struct Pdf {
    objects: BTreeMap<usize, (String, Vec<u8>)>,
    pages: Vec<Page>,
    reply: Value,
    raw: Vec<u8>,
}

fn find(b: &[u8], what: &[u8], from: usize) -> Option<usize> {
    b[from..].windows(what.len()).position(|w| w == what).map(|i| i + from)
}

/// `N` of `/Key N 0 R`.
fn refer(dict: &str, key: &str) -> Option<usize> {
    let at = dict.find(&format!("/{key} "))? + key.len() + 2;
    dict[at..].split_whitespace().next()?.parse().ok()
}

/// The numbers of `/Key[...]`.
fn numbers(dict: &str, key: &str) -> Vec<f64> {
    let Some(at) = dict.find(&format!("/{key}[")).map(|i| i + key.len() + 2) else { return Vec::new() };
    dict[at..at + dict[at..].find(']').unwrap()].split_whitespace().filter_map(|x| x.parse().ok()).collect()
}

fn refs(dict: &str, key: &str) -> Vec<usize> {
    numbers(&dict.replace(" 0 R", ""), key).into_iter().map(|x| x as usize).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn utf16(b: &[u8]) -> String {
    String::from_utf16(&b.chunks(2).map(|c| u16::from(c[0]) << 8 | u16::from(c[1])).collect::<Vec<_>>()).unwrap()
}

/// The text after `/Key<FEFF`.
fn said(dict: &str, key: &str) -> Option<String> {
    let dict = dict.replace(&format!("/{key} <"), &format!("/{key}<"));
    let at = dict.find(&format!("/{key}<FEFF"))? + key.len() + 6;
    Some(utf16(&unhex(&dict[at..at + dict[at..].find('>')?])))
}

impl Pdf {
    #[track_caller]
    fn read(b: &[u8], reply: Value) -> Pdf {
        // the table at the end says where every object is, and it is there
        let tail = String::from_utf8_lossy(&b[b.len().saturating_sub(400)..]).into_owned();
        let start: usize = tail.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
        let table = String::from_utf8_lossy(&b[start..]).into_owned();
        let count: usize = table.lines().nth(1).unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        let mut objects = BTreeMap::new();
        for (i, row) in table.lines().skip(3).take(count - 1).enumerate() {
            let at: usize = row.split(' ').next().unwrap().parse().unwrap();
            let head = format!("{} 0 obj\n", i + 1);
            assert!(b[at..].starts_with(head.as_bytes()), "object {} is not at {at}", i + 1);
            let body = &b[at + head.len()..];
            let end = find(body, b"endobj", 0).unwrap();
            let stream = find(&body[..end.min(body.len())], b"\nstream\n", 0).or_else(|| find(body, b"\nstream\n", 0).filter(|s| *s < end));
            let (dict, data) = match stream {
                Some(s) => {
                    let dict = String::from_utf8_lossy(&body[..s]).into_owned();
                    let long: usize = refer(&dict, "Length").or_else(|| dict.rsplit("/Length ").next()?.trim_end_matches('>').trim().parse().ok()).unwrap();
                    let data = &body[s + 8..s + 8 + long];
                    assert!(body[s + 8 + long..].starts_with(b"\nendstream"), "the length of object {}", i + 1);
                    let data = if dict.contains("/FlateDecode") { miniz_oxide::inflate::decompress_to_vec_zlib(data).unwrap() } else { data.to_vec() };
                    (dict, data)
                }
                None => (String::from_utf8_lossy(&body[..end]).trim_end().to_string(), Vec::new()),
            };
            objects.insert(i + 1, (dict, data));
        }
        let mut pdf = Pdf { objects, pages: Vec::new(), reply, raw: b.to_vec() };
        let root = refer(&tail, "Root").unwrap();
        let tree = refer(pdf.dict(root), "Pages").unwrap();
        for id in refs(pdf.dict(tree), "Kids") {
            let page = pdf.page(id);
            pdf.pages.push(page);
        }
        assert_eq!(pdf.pages.len(), pdf.reply["pages_total"].as_u64().unwrap() as usize);
        pdf
    }

    fn dict(&self, id: usize) -> &str {
        &self.objects[&id].0
    }

    fn catalog(&self) -> &str {
        self.objects.values().map(|o| o.0.as_str()).find(|d| d.contains("/Type/Catalog")).unwrap()
    }

    /// What each code of a font stands for.
    fn codes(&self, font: usize) -> BTreeMap<String, String> {
        let map = refer(self.dict(font), "ToUnicode").unwrap();
        let text = String::from_utf8(self.objects[&map].1.clone()).unwrap();
        let parts = text.split("beginbfchar\n").skip(1).flat_map(|p| p.split("endbfchar").next().unwrap().lines());
        parts.map(|l| l[1..l.len() - 1].split_once("><").unwrap()).map(|(code, u)| (code.to_string(), utf16(&unhex(u)))).collect()
    }

    fn page(&self, id: usize) -> Page {
        let dict = self.dict(id).to_string();
        let shared = self.dict(refer(&dict, "Resources").unwrap()).to_string();
        let part = |key: &str| {
            let at = shared.find(&format!("/{key}<<")).unwrap() + key.len() + 3;
            shared[at..at + shared[at..].find(">>").unwrap()].to_string()
        };
        let (fonts, layers) = (part("Font"), part("Properties"));
        let mut maps: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let size = numbers(&dict, "MediaBox");
        let mut page = Page { size: [size[2] / MM, size[3] / MM], ..Page::default() };
        let content = String::from_utf8(self.objects[&refer(&dict, "Contents").unwrap()].1.clone()).unwrap();
        #[derive(Clone)]
        struct State {
            rgb: [u8; 3],
            fill: [u8; 3],
            width: f64,
            dash: Vec<f64>,
            clip: [f64; 4],
        }
        let whole = [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY];
        let mut s = State { rgb: [0; 3], fill: [0; 3], width: 1.0, dash: Vec::new(), clip: whole };
        let mut kept: Vec<State> = Vec::new();
        let (mut path, mut layer, mut spans): (Vec<(Vec<[f64; 2]>, usize)>, Option<String>, Vec<bool>) = (Vec::new(), None, Vec::new());
        let (mut font, mut at, mut row, mut actual) = (String::new(), [0.0; 2], String::new(), None::<String>);
        let mut args: Vec<String> = Vec::new();
        // words of the content; `<...>`, `[...]` and names stand apart
        let spaced = content.replace("<<", " << ").replace(">>BDC", " >> BDC").replace('[', " [ ").replace(']', " ] ");
        for w in spaced.split_whitespace() {
            let num = |i: usize| args[i].parse::<f64>().unwrap();
            let color = |a: &[String]| -> [u8; 3] { std::array::from_fn(|i| (a[i].parse::<f64>().unwrap() * 255.0).round() as u8) };
            let paint = |page: &mut Page, path: &mut Vec<(Vec<[f64; 2]>, usize)>, s: &State, fill: bool| {
                for (points, curves) in path.drain(..) {
                    let (rgb, width) = if fill { (s.fill, 0.0) } else { (s.rgb, s.width / MM) };
                    page.strokes.push(Stroke { points, curves, rgb, width, dash: s.dash.iter().map(|d| d / MM).collect(), layer: layer.clone(), clip: s.clip, fill });
                }
            };
            match w {
                "m" => path.push((vec![[num(0) / MM, num(1) / MM]], 0)),
                "l" => path.last_mut().unwrap().0.push([num(0) / MM, num(1) / MM]),
                "c" => {
                    let p = path.last_mut().unwrap();
                    p.0.push([num(4) / MM, num(5) / MM]);
                    p.1 += 1;
                }
                "h" => {
                    let p = path.last_mut().unwrap();
                    let first = p.0[0];
                    if p.1 == 0 {
                        p.0.push(first);
                    }
                }
                "re" => {
                    let (x, y) = (num(0) / MM, num(1) / MM);
                    path.push((vec![[x, y], [x + num(2) / MM, y + num(3) / MM]], 0));
                }
                "W" => {
                    let b = path.last().unwrap().0.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
                    s.clip = [s.clip[0].max(b[0]), s.clip[1].max(b[1]), s.clip[2].min(b[2]), s.clip[3].min(b[3])];
                }
                "n" => path.clear(),
                "S" => paint(&mut page, &mut path, &s, false),
                "f" | "f*" => paint(&mut page, &mut path, &s, true),
                "q" => kept.push(s.clone()),
                "Q" => s = kept.pop().unwrap(),
                "RG" => s.rgb = color(&args),
                "rg" => s.fill = color(&args),
                "w" => s.width = num(0),
                "d" => s.dash = args.iter().filter(|a| !matches!(a.as_str(), "[" | "]")).map(|a| a.parse().unwrap()).collect::<Vec<f64>>().split_last().unwrap().1.to_vec(),
                "BDC" => {
                    let oc = args[0].strip_prefix("/OC/").map(str::to_string);
                    spans.push(oc.is_some());
                    match oc {
                        Some(l) => layer = said(self.dict(refer(&layers, &l).unwrap()), "Name"),
                        None => actual = said(&args.join(""), "ActualText"),
                    }
                }
                "EMC" => {
                    if spans.pop().unwrap() {
                        layer = None;
                    }
                }
                "BT" => row.clear(),
                "Tm" => at = [num(4) / MM, num(5) / MM],
                "Tf" => {
                    font = args[0][1..].to_string();
                    maps.entry(font.clone()).or_insert_with(|| self.codes(refer(&fonts, &font).unwrap()));
                }
                "TJ" => {
                    for a in args.iter().filter(|a| a.contains('<')) {
                        for hex in a.split('<').skip(1).map(|x| x.split('>').next().unwrap()) {
                            let wide = if font.contains('x') { 2 } else { 4 };
                            for i in 0..hex.len() / wide {
                                row += maps[&font].get(&hex[wide * i..wide * (i + 1)]).map_or("", |x| x);
                            }
                        }
                    }
                }
                "ET" => page.texts.push((actual.take().unwrap_or_else(|| row.clone()), at)),
                "J" | "j" | "Ts" | "Do" | "cm" => {}
                _ => {
                    args.push(w.to_string());
                    continue;
                }
            }
            args.clear();
        }
        assert!(kept.is_empty() && spans.is_empty(), "every q has its Q and every BDC its EMC");
        page.dict = dict;
        page
    }
}

impl Page {
    /// The lines of a layer of the drawing.
    fn on(&self, layer: &str) -> Vec<&Stroke> {
        self.strokes.iter().filter(|s| s.layer.as_deref() == Some(layer)).collect()
    }

    fn says(&self, s: &str) -> bool {
        self.texts.iter().any(|t| t.0 == s)
    }
}

fn long(s: &Stroke) -> f64 {
    s.points.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

#[track_caller]
fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} is not {b}");
}

// ---------------------------------------------------------------- the model

#[test]
fn a_metre_at_1_50_is_20_mm_whatever_the_unit_of_the_drawing() {
    let f = Files::new("metre");
    // millimetres, centimetres, metres, inches, feet, and no unit at all: with the size that the request gives it
    for (unit, metre, own) in [(4, 1000.0, None), (5, 100.0, None), (6, 1.0, None), (1, 1000.0 / 25.4, None), (2, 1000.0 / 304.8, None), (0, 1.0, Some(1000.0)), (0, 1000.0, None)] {
        let d = f.drawing(unit, &[], &(line("0", [0.0, 0.0], [metre, 0.0]) + &line("0", [0.0, 0.0], [0.0, 2.0 * metre])));
        for (scale, mm) in [(50.0, 20.0), (100.0, 10.0), (25.0, 40.0), (33.3, 1000.0 / 33.3)] {
            let pdf = f.pdf(&d, json!({"scale": scale, "unit": own}));
            let l = pdf.pages[0].on("0");
            assert_eq!(l.len(), 2);
            near(long(l[0]), mm, 0.001);
            near(long(l[1]), 2.0 * mm, 0.001);
            assert_eq!(pdf.reply["scale"], json!(scale));
        }
    }
}

#[test]
fn the_file_says_its_scale_to_programs_that_measure() {
    let f = Files::new("measure");
    let d = f.drawing(6, &[], &line("0", [0.0, 0.0], [5.0, 3.0]));
    let pdf = f.pdf(&d, json!({"scale": 50}));
    let page = &pdf.pages[0];
    let vp = &page.dict[page.dict.find("/VP[").expect("a part with a scale")..];
    assert!(vp.contains("/Subtype/RL/R(1:50)"), "{vp}");
    // a point of the page in metres of the house
    let k: f64 = vp.split("/X[<</Type/NumberFormat/U(m)/C ").nth(1).unwrap().split('/').next().unwrap().parse().unwrap();
    near(long(page.on("0")[0]) * MM * k, 5f64.hypot(3.0), 1e-4);
    // a printer takes it as it is
    assert!(pdf.catalog().contains("/PrintScaling/None"));
    // a drawing without a unit does not claim to have a scale
    let d = f.drawing(0, &[], &line("0", [0.0, 0.0], [5.0, 3.0]));
    let pdf = f.pdf(&d, json!({"scale": 50}));
    assert_eq!(pdf.reply["unit_unknown"], json!(true));
    assert!(!pdf.pages[0].dict.contains("/VP"));
    let pdf = f.pdf(&d, json!({"scale": 50, "unit": 1000}));
    assert!(pdf.pages[0].dict.contains("/VP") && pdf.reply["unit_unknown"] == json!(false));
}

#[test]
fn without_a_scale_it_is_the_first_of_a_ruler_that_fits() {
    let f = Files::new("fits");
    // 9 by 6 metres: 1:50 would be 180 by 120, which a sheet of A4 has room for in either way round
    let d = f.drawing(4, &[], &line("0", [0.0, 0.0], [9000.0, 6000.0]));
    let r = d.call(json!({"op": "plot"}));
    assert_eq!((&r["scale"], r["pages"].as_array().unwrap().len()), (&json!(40.0), 1));
    let paper = &r["pages"][0]["paper"];
    assert_eq!(paper, &json!([297.0, 210.0]), "the way round that shows it larger");
    // upright only
    let r = d.call(json!({"op": "plot", "landscape": false}));
    assert_eq!((&r["scale"], &r["pages"][0]["paper"]), (&json!(50.0), &json!([210.0, 297.0])));
    let r = d.call(json!({"op": "plot", "paper": "a1"}));
    assert_eq!(r["scale"], json!(15.0));
    let r = d.call(json!({"op": "plot", "paper": [300, 300], "fit": true, "strip": false, "margin": 10}));
    near(r["scale"].as_f64().unwrap(), 9000.0 / 280.0, 1e-9);
    // all of it is on the page, in the middle
    let s = &r["pages"][0]["shows"];
    assert!(s[0].as_f64().unwrap() <= 1e-6 && s[2].as_f64().unwrap() >= 9000.0 - 1e-6, "{s}");
    near(s[1].as_f64().unwrap() + s[3].as_f64().unwrap(), 6000.0, 1e-6);
    // feet have scales of their own
    let d = f.drawing(2, &[], &line("0", [0.0, 0.0], [30.0, 20.0]));
    let r = d.call(json!({"op": "plot", "paper": "Letter"}));
    assert_eq!(r["scale"], json!(48.0));
    let foot = f.pdf(&d, json!({"paper": "Letter"})).pages.remove(0);
    assert!(foot.says("4 in") && foot.says("16 ft") && foot.texts.iter().any(|t| t.0.starts_with("1/4\" = 1'-0\"  (1:48)")), "{:?}", foot.texts);
}

#[test]
fn what_is_too_large_goes_over_pages_that_overlap() {
    let f = Files::new("tiles");
    // two walls far from each other: between them there is nothing
    let d = f.drawing(4, &[], &(line("0", [0.0, 0.0], [0.0, 9000.0]) + &line("0", [30000.0, 0.0], [30000.0, 9000.0]) + &line("0", [0.0, 9000.0], [30000.0, 9000.0])));
    let one = d.call(json!({"op": "plot", "scale": 50}));
    assert_eq!(one["pages"].as_array().unwrap().len(), 1, "a part of it, when nobody asks for more");
    let pdf = f.pdf(&d, json!({"scale": 50, "tiles": true}));
    let pages = pdf.reply["pages"].as_array().unwrap();
    let num = |v: &Value, i: usize| v[i].as_f64().unwrap();
    let tiles = &pdf.reply["tiles"];
    assert_eq!(tiles, &json!([3, 1]).clone(), "{}", pdf.reply);
    let names: Vec<&str> = pages.iter().map(|p| p["tile"].as_str().unwrap()).collect();
    assert_eq!(names, ["A1", "A2", "A3"]);
    for w in pages.windows(2) {
        // ten millimetres of paper are on both
        near((num(&w[0]["shows"], 2) - num(&w[1]["shows"], 0)) / 50.0, 10.0, 1e-6);
        assert_eq!(w[0]["shows"][1], w[1]["shows"][1]);
    }
    assert!(num(&pages[0]["shows"], 0) <= 0.0 && num(&pages[2]["shows"], 2) >= 30000.0);
    assert!(pdf.pages[1].says("A2") && pdf.pages[1].says("A1") && pdf.pages[1].says("A3"), "it names itself and its neighbours: {:?}", pdf.pages[1].texts);
    assert!(pdf.catalog().contains("/Outlines"));
    // upright there are two rows, and the page under the middle of the upper wall is empty: it is not printed
    let r = d.call(json!({"op": "plot", "scale": 40, "tiles": true, "landscape": false, "paper": "A5"}));
    let names: Vec<&str> = r["pages"].as_array().unwrap().iter().map(|p| p["tile"].as_str().unwrap()).collect();
    assert!(names.contains(&"A2") && !names.contains(&"B2") && names.contains(&"B1"), "{names:?}");
    assert_eq!(d.refused(json!({"op": "plot", "scale": 0.5, "tiles": true})), "too_many_pages");
}

#[test]
fn a_part_of_the_drawing_and_a_place_that_the_finger_chose() {
    let f = Files::new("area");
    let d = f.drawing(4, &[], &(line("0", [0.0, 0.0], [90000.0, 0.0]) + &line("0", [0.0, 0.0], [0.0, 60000.0])));
    let r = d.call(json!({"op": "plot", "area": [4000, 3000, 0, 0]}));
    assert_eq!(r["scale"], json!(20.0));
    let r = d.call(json!({"op": "plot", "scale": 50, "center": [5000, 2000]}));
    let s = &r["pages"][0]["shows"];
    near(s[0].as_f64().unwrap() + s[2].as_f64().unwrap(), 10000.0, 1e-6);
    near(s[1].as_f64().unwrap() + s[3].as_f64().unwrap(), 4000.0, 1e-6);
    let pdf = f.pdf(&d, json!({"scale": 50, "center": [5000, 2000]}));
    let lines = pdf.pages[0].on("0");
    // the long line goes past the window, and the window cuts it
    assert_eq!(lines[0].clip.map(|v| (v * 100.0).round() / 100.0), [7.0, 21.0, 290.0, 203.0], "{:?}", lines[0]);
}

#[test]
fn a_curve_is_a_curve_and_a_line_has_its_weight() {
    let f = Files::new("curves");
    let heavy = "0\nLINE\n5\n70\n100\nAcDbEntity\n8\n0\n370\n50\n100\nAcDbLine\n10\n0\n20\n0\n11\n1000\n21\n0\n";
    let dashed = "0\nLINE\n5\n71\n100\nAcDbEntity\n8\n0\n6\nDASHED\n48\n10\n100\nAcDbLine\n10\n0\n20\n100\n11\n1000\n21\n100\n";
    let circle = "0\nCIRCLE\n8\nround\n10\n500\n20\n500\n40\n250\n0\nARC\n8\nround\n10\n500\n20\n500\n40\n400\n50\n350\n51\n80\n";
    let d = f.drawing(4, &[("round", 0, 1, true)], &format!("{heavy}{dashed}{circle}"));
    let pdf = f.pdf(&d, json!({"scale": 10}));
    let l = pdf.pages[0].on("0");
    near(l[0].width, 0.5, 1e-3);
    assert!(l[0].dash.is_empty());
    // a dash of 10 and a gap of 5, ten times as large, at 1:10; the round ends of the pen are no part of the gap
    near(l[1].width, 0.25, 1e-3);
    near(l[1].dash[0] + l[1].width, 10.0, 0.01);
    near(l[1].dash.iter().sum(), 15.0, 0.01);
    let round = pdf.pages[0].on("round");
    assert_eq!((round[0].curves, round[1].curves), (4, 1), "a quarter to a curve");
    let c = round[0].points[0];
    near(round[0].points[2][0], c[0] - 50.0, 0.001);
    // from 350 to 80 degrees, over zero
    let (a, b) = (round[1].points[0], round[1].points[1]);
    let middle = [c[0] - 25.0, c[1]];
    near((a[1] - middle[1]).atan2(a[0] - middle[0]).to_degrees(), -10.0, 0.01);
    near((b[1] - middle[1]).atan2(b[0] - middle[0]).to_degrees(), 80.0, 0.01);
    // at 1:200 the pattern would run together: it is made larger, and stays one of dashes
    let pdf = f.pdf(&d, json!({"scale": 200}));
    let l = pdf.pages[0].on("0");
    assert!(l[1].dash.iter().sum::<f64>() > 5.0, "{:?}", l[1]);
}

#[test]
fn a_text_can_be_found_in_every_script() {
    let f = Files::new("letters");
    let all = ["Кухня 12,5 м²", "Living room", "厨房", "Baño", "Wohnküche"];
    let texts: String = all.iter().enumerate().map(|(i, s)| words("0", [0.0, 500.0 * i as f64], 200.0, s)).collect();
    let d = f.drawing(4, &[], &texts);
    let pdf = f.pdf(&d, json!({"scale": 50}));
    let page = &pdf.pages[0];
    for s in all {
        assert!(page.says(s), "{s}: {:?}", page.texts);
    }
    // where the drawing has it
    let at = |s: &str| page.texts.iter().find(|t| t.0 == s).unwrap().1;
    near(at("厨房")[1] - at("Кухня 12,5 м²")[1], 20.0, 0.001);
    // the letters are in the file, and only the ones that are used
    for (dict, data) in pdf.objects.values().filter(|o| o.0.contains("/Length1")) {
        assert!(data.len() < 120_000, "{} bytes: {dict}", data.len());
    }
    assert!(pdf.objects.values().any(|o| o.0.contains("/FontFile2")));
    // a font with outlines of CFF, as the Chinese one of Android, is drawn by the file itself
    assert!(pdf.objects.values().any(|o| o.0.contains("/Subtype/Type3")));
}

#[test]
fn the_colours_of_a_dark_sheet_are_legible_on_white() {
    let f = Files::new("colours");
    let layers = [("white", 0, 7, true), ("red", 0, 1, true), ("yellow", 0, 2, true)];
    let fill = |layer: &str, color: &str| format!("0\nSOLID\n5\n8{}\n100\nAcDbEntity\n8\n{layer}\n{color}100\nAcDbTrace\n10\n0\n20\n0\n11\n100\n21\n0\n12\n0\n22\n100\n13\n100\n23\n100\n", color.len());
    let entities = line("white", [0.0, 0.0], [1000.0, 0.0]) + &line("red", [0.0, 0.0], [1000.0, 0.0]) + &line("yellow", [0.0, 0.0], [1000.0, 0.0]) + &fill("white", "") + &fill("white", "62\n255\n") + &fill("red", "");
    let d = f.drawing(4, &layers, &entities);
    let pdf = f.pdf(&d, json!({"scale": 10}));
    let p = &pdf.pages[0];
    let lines = |p: &Page, l: &str| p.on(l).iter().filter(|s| !s.fill).map(|s| s.rgb).next().unwrap();
    let fills = |p: &Page, l: &str| p.on(l).iter().filter(|s| s.fill).map(|s| s.rgb).collect::<Vec<_>>();
    assert_eq!(lines(p, "white"), [0, 0, 0]);
    assert_eq!(lines(p, "red"), [255, 0, 0]);
    let y = lines(p, "yellow");
    assert!(y[0] < 190 && y[0] == y[1] && y[2] == 0, "yellow is seen on paper: {y:?}");
    // number 7 is black on paper, number 255 is a mask and stays white
    assert_eq!(fills(p, "white"), [[0, 0, 0], [255, 255, 255]]);
    let p = &f.pdf(&d, json!({"scale": 10, "colors": "black"})).pages[0];
    assert_eq!((lines(p, "red"), lines(p, "yellow")), ([0; 3], [0; 3]));
    let red = fills(p, "red")[0];
    assert!(red[0] == red[1] && red[0] > 60 && red[0] < 200, "a fill does not hide what is on it: {red:?}");
    let p = &f.pdf(&d, json!({"scale": 10, "colors": "grey"})).pages[0];
    let g = lines(p, "red");
    assert!(g[0] == g[2] && g[0] > 0);
    assert_eq!(d.refused(json!({"op": "plot", "colors": "sepia"})), "no_such_value");
}

#[test]
fn a_layer_that_is_not_seen_or_not_printed_stays_out_and_the_others_can_be_switched() {
    let f = Files::new("layers");
    let layers = [("Стены", 0, 7, true), ("off", 0, -7, true), ("frozen", 1, 7, true), ("draft", 0, 7, false), ("hidden", 0, 7, true)];
    let mut entities = String::new();
    for (i, l) in layers.iter().enumerate() {
        entities += &line(l.0, [0.0, 100.0 * i as f64], [1000.0, 100.0 * i as f64]);
    }
    // what lies on a layer that is not printed does not make the page larger either
    entities += &line("draft", [0.0, 0.0], [900_000.0, 0.0]);
    let d = f.drawing(4, &layers, &entities);
    let pdf = f.pdf(&d, json!({"hidden_layers": ["hidden"]}));
    assert_eq!(pdf.reply["scale"], json!(5.0));
    let seen: Vec<_> = pdf.pages[0].strokes.iter().filter_map(|s| s.layer.clone()).collect();
    assert_eq!(seen, ["Стены"]);
    let groups: Vec<String> = pdf.objects.values().filter(|o| o.0.contains("/Type/OCG")).filter_map(|o| said(&o.0, "Name")).collect();
    assert_eq!(groups, ["Стены"]);
    assert!(pdf.catalog().contains("/OCProperties"));
    let everything = f.pdf(&d, json!({}));
    assert_eq!(everything.pages[0].on("hidden").len(), 1);
}

#[test]
fn the_foot_of_a_page_has_a_ruler_that_can_be_checked() {
    let f = Files::new("foot");
    let d = f.drawing(4, &[], &line("0", [0.0, 0.0], [9000.0, 6000.0]));
    let ask = json!({"scale": 50, "title": "Дом у леса", "date": "24.12.2026", "words": {"m": "м", "mm": "мм"}});
    let pdf = f.pdf(&d, ask.clone());
    let p = &pdf.pages[0];
    for s in ["Дом у леса", "1:50  ·  24.12.2026", "0", "5 м", "100 мм"] {
        assert!(p.says(s), "{s}: {:?}", p.texts);
    }
    let boxes: Vec<&Stroke> = p.strokes.iter().filter(|s| s.layer.is_none() && !s.fill && s.points.len() == 5).collect();
    let ends = boxes.iter().flat_map(|b| b.points.iter().map(|q| q[0])).fold([f64::INFINITY, f64::NEG_INFINITY], |e, x| [e[0].min(x), e[1].max(x)]);
    near(ends[1] - ends[0], 100.0, 0.001);
    assert_eq!(said(pdf.objects.values().map(|o| o.0.as_str()).find(|d| d.contains("/Creator(")).unwrap(), "Title").as_deref(), Some("Дом у леса"));
    let words = f.pdf(&d, json!({"scale": 25, "words": {"m": "м", ".": ","}}));
    assert!(words.pages[0].says("2,5 м"), "{:?}", words.pages[0].texts);
    // the drawing does not run into it
    let mut without = ask;
    without["strip"] = json!(false);
    let bare = f.pdf(&d, without);
    assert!(bare.pages[0].texts.is_empty());
    assert!(bare.reply["pages"][0]["window"][1].as_f64() < pdf.reply["pages"][0]["window"][1].as_f64());
}

#[test]
fn a_request_that_makes_no_sense_is_told_so() {
    let f = Files::new("refused");
    let d = f.drawing(4, &[("away", 0, 7, true)], &line("away", [0.0, 0.0], [1000.0, 0.0]));
    let ask = |v: Value| {
        let mut v = v;
        v["op"] = json!("plot");
        d.refused(v)
    };
    assert_eq!(ask(json!({"hidden_layers": ["away"]})), "nothing_to_print");
    assert_eq!(ask(json!({"paper": "A44"})), "no_such_paper");
    assert_eq!(ask(json!({"paper": [10, 10]})), "no_such_paper");
    assert_eq!(ask(json!({"scale": 0})), "param_not_positive");
    assert_eq!(ask(json!({"scale": "1:50"})), "param_not_number");
    assert_eq!(ask(json!({"area": [1, 2, 3]})), "param_not_number");
    assert_eq!(ask(json!({"sheets": ["Plan"]})), "no_such_layout");
    assert_eq!(ask(json!({"sheets": "all"})), "nothing_to_print");
    let own = f.path("plan.dxf");
    let before = std::fs::read(&own).unwrap();
    assert_eq!(d.refused(json!({"op": "save_as_pdf", "path": own})), "bad_args");
    assert_eq!(d.refused(json!({"op": "save_as_pdf", "file": "plan.dxf"})), "bad_args");
    assert_eq!(std::fs::read(&own).unwrap(), before);
    let about = d.call(json!({"op": "plot", "about": true}));
    assert!(about["papers"].as_array().unwrap().iter().any(|p| p["name"] == "A3" && p["size"] == json!([297.0, 420.0])));
    assert_eq!(about["sheets"], json!([]));
}

// ---------------------------------------------------------------- the sheets of the drawing

fn seg(a: [f64; 2], b: [f64; 2], layer: &str) -> EntityType {
    let mut l = Line::from_points(Vector3::new(a[0], a[1], 0.0), Vector3::new(b[0], b[1], 0.0));
    l.common.layer = layer.into();
    EntityType::Line(l)
}

/// A house of 10 by 8 metres, and a sheet of A3 with a frame, a view at 1:50 and one at 1:20 that is turned.
fn sheets(edit: impl Fn(&mut acadrust::objects::Layout)) -> CadDocument {
    let mut doc = CadDocument::new();
    doc.header.insertion_units = 4;
    for (n, c) in [("walls", 1), ("cold", 3), ("frames", 7), ("sheet", 7)] {
        let mut l = acadrust::tables::Layer::new(n);
        l.color = Color::from_index(c);
        l.handle = doc.allocate_handle();
        l.is_plottable = n != "frames";
        doc.layers.add(l).unwrap();
    }
    doc.add_entity(seg([0.0, 0.0], [10000.0, 0.0], "walls")).unwrap();
    doc.add_entity(seg([0.0, 0.0], [0.0, 8000.0], "walls")).unwrap();
    doc.add_entity(seg([0.0, 0.0], [1000.0, 0.0], "cold")).unwrap();
    doc.add_layout("Plan").unwrap();
    doc.add_entity_to_layout(seg([10.0, 10.0], [410.0, 10.0], "sheet"), "Plan").unwrap();
    let view = |id: i16, at: [f64; 2], size: [f64; 2], target: [f64; 2], scale: f64, twist: f64, frozen: Option<&str>| {
        let mut v = Viewport::with_size(Vector3::new(at[0], at[1], 0.0), size[0], size[1]);
        v.id = id;
        v.common.layer = "frames".into();
        v.view_target = Vector3::new(target[0], target[1], 0.0);
        v.set_scale(1.0 / scale);
        v.twist_angle = twist;
        v.frozen_layers = frozen.map(|f| doc.layers.get(f).unwrap().handle).into_iter().collect();
        EntityType::Viewport(Box::new(v))
    };
    let views = [view(2, [130.0, 150.0], [220.0, 180.0], [5000.0, 4000.0], 50.0, 0.0, Some("cold")), view(3, [330.0, 150.0], [100.0, 100.0], [0.0, 0.0], 20.0, std::f64::consts::FRAC_PI_2, None)];
    for v in views {
        doc.add_entity_to_layout(v, "Plan").unwrap();
    }
    for o in doc.objects.values_mut() {
        if let ObjectType::Layout(l) = o {
            if l.name == "Plan" {
                l.min_limits = (0.0, 0.0);
                l.max_limits = (420.0, 297.0);
                l.paper_width = 420.0;
                l.paper_height = 297.0;
                l.plot_paper_units = 1;
                l.plot_type = 5;
                l.plot_scale_numerator = 1.0;
                l.plot_scale_denominator = 1.0;
                l.plot_scale_type = 16;
                edit(l);
            }
        }
    }
    doc
}

#[test]
fn a_sheet_is_printed_at_its_own_size_with_its_views_at_theirs() {
    let f = Files::new("sheet");
    let d = f.made(&sheets(|_| {}));
    let pdf = f.pdf(&d, json!({"sheets": ["Plan"]}));
    let p = &pdf.pages[0];
    near(p.size[0], 420.0, 0.001);
    near(p.size[1], 297.0, 0.001);
    let walls = p.on("walls");
    // ten metres at 1:50, and in the second view at 1:20
    near(long(walls[0]), 200.0, 0.001);
    near(long(walls[2]), 500.0, 0.001);
    near(walls[0].points[0][0], 130.0 - 100.0, 0.001);
    // turned by a quarter: what ran to the right runs up
    near(walls[2].points[1][1] - walls[2].points[0][1], 500.0, 0.001);
    assert_eq!(walls[2].clip.map(|v| (v * 100.0).round() / 100.0), [280.0, 100.0, 380.0, 200.0], "the frame of the view cuts it");
    // a layer that one view does not show is in the other
    assert_eq!(p.on("cold").len(), 1);
    near(long(p.on("cold")[0]), 50.0, 0.001);
    assert!(p.on("frames").is_empty(), "a layer that is not printed");
    near(long(p.on("sheet")[0]), 400.0, 0.001);
    let vp = &p.dict[p.dict.find("/VP[").unwrap()..];
    assert!(vp.contains("/R(1:50)") && vp.contains("/R(1:20)"), "{vp}");
    assert_eq!(pdf.reply["pages"][0]["scales"], json!([50.0, 20.0]));
    // the name of a sheet is not case, and all of them are the ones that have something
    assert_eq!(f.pdf(&d, json!({"sheets": "plan"})).pages.len(), 1);
    assert_eq!(f.pdf(&d, json!({"sheets": "all"})).pages.len(), 1);
}

#[test]
fn a_sheet_that_the_printer_has_no_paper_for_is_smaller_or_in_parts() {
    let f = Files::new("smaller");
    let d = f.made(&sheets(|_| {}));
    let pdf = f.pdf(&d, json!({"sheets": ["Plan"], "paper": "A4"}));
    let p = &pdf.pages[0];
    assert_eq!([p.size[0].round(), p.size[1].round()], [297.0, 210.0], "it lies as the sheet does");
    let k = (297.0f64 - 14.0) / 420.0;
    near(long(p.on("sheet")[0]), 400.0 * k.min(196.0 / 297.0), 0.01);
    near(p.on("sheet")[0].width, 0.25 * 196.0 / 297.0, 0.001);
    // the scale that programs read is the one that it came out at
    let scale = pdf.reply["pages"][0]["scales"][0].as_f64().unwrap();
    near(scale, 50.0 / (196.0 / 297.0), 0.01);
    let pdf = f.pdf(&d, json!({"sheets": ["Plan"], "paper": "A4", "tiles": true}));
    assert_eq!(pdf.pages.len(), 4);
    near(long(pdf.pages[2].on("sheet")[0]), 400.0, 0.001);
    let shows: Vec<Vec<f64>> = pdf.reply["pages"].as_array().unwrap().iter().map(|p| p["shows"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()).collect();
    near(shows[0][2] - shows[1][0], 10.0, 1e-6);
    near(shows[2][3] - shows[0][1], 10.0, 1e-6);
    assert!(pdf.pages[3].says("Plan · B2 · 4/4"), "{:?}", pdf.pages[3].texts);
    // paper as large as the sheet: as it is, without a margin
    assert_eq!(f.pdf(&d, json!({"sheets": ["Plan"], "paper": "A3"})).reply["pages"][0]["k"], json!(1.0));
}

#[test]
fn a_sheet_is_printed_as_its_settings_say() {
    let f = Files::new("settings");
    // inches: the paper space of a sheet of 17 by 11
    let d = f.made(&sheets(|l| {
        l.plot_paper_units = 0;
        l.paper_width = 431.8;
        l.paper_height = 279.4;
        l.max_limits = (17.0, 11.0);
    }));
    let pdf = f.pdf(&d, json!({"sheets": "all"}));
    near(pdf.pages[0].size[0], 431.8, 0.001);
    near(long(pdf.pages[0].on("sheet")[0]), 400.0 * 25.4, 0.01);
    // a window of the sheet, fitted to the paper, black
    let d = f.made(&sheets(|l| {
        l.plot_type = 4;
        l.plot_scale_type = 0;
        l.plot_window_min_x = 0.0;
        l.plot_window_min_y = 0.0;
        l.plot_window_max_x = 210.0;
        l.plot_window_max_y = 148.5;
        l.plot_style_sheet = "monochrome.ctb".into();
    }));
    let pdf = f.pdf(&d, json!({"sheets": "all"}));
    near(long(pdf.pages[0].on("sheet")[0]), 800.0, 0.01);
    assert_eq!(pdf.pages[0].on("walls")[0].rgb, [0, 0, 0]);
    assert_eq!(f.pdf(&d, json!({"sheets": "all", "colors": "color"})).pages[0].on("walls")[0].rgb, [255, 0, 0]);
    // a sheet that lies on its side in the printer
    let d = f.made(&sheets(|l| {
        l.paper_width = 297.0;
        l.paper_height = 420.0;
        l.plot_rotation = 1;
    }));
    let size = f.pdf(&d, json!({"sheets": "all"})).pages[0].size;
    assert_eq!(size.map(f64::round), [420.0, 297.0]);
}

#[test]
fn a_view_with_a_round_edge_is_cut_by_it() {
    let f = Files::new("round");
    let mut doc = sheets(|_| {});
    let edge = Circle::from_center_radius(Vector3::new(130.0, 150.0, 0.0), 60.0);
    let edge = doc.add_entity_to_layout(EntityType::Circle(edge), "Plan").unwrap();
    let id = doc.entities().find(|e| matches!(e, EntityType::Viewport(v) if v.id == 2)).unwrap().common().handle;
    if let Some(EntityType::Viewport(v)) = doc.get_entity_mut(id) {
        v.clip_boundary_handle = edge;
        v.status.non_rectangular_clipping = true;
    }
    let d = f.made(&doc);
    let pdf = f.pdf(&d, json!({"sheets": "all"}));
    let clip = pdf.pages[0].on("walls")[0].clip;
    for (a, b) in clip.iter().zip([70.0, 90.0, 190.0, 210.0]) {
        near(*a, b, 0.01);
    }
}

#[test]
fn the_dashes_of_a_view_are_those_of_the_paper() {
    let f = Files::new("dashes");
    for (by_paper, whole) in [(true, 15.0), (false, 0.3)] {
        let mut doc = sheets(|_| {});
        doc.header.paper_space_linetype_scaling = by_paper;
        let mut t = acadrust::tables::LineType::new("DASHED");
        t.handle = doc.allocate_handle();
        t.elements = vec![acadrust::tables::LineTypeElement::dash(10.0), acadrust::tables::LineTypeElement::space(5.0)];
        t.pattern_length = 15.0;
        doc.line_types.add(t).unwrap();
        let mut p = LwPolyline::new();
        p.common.layer = "walls".into();
        p.common.linetype = "DASHED".into();
        p.add_point(Vector2::new(0.0, 4000.0));
        p.add_point(Vector2::new(8000.0, 4000.0));
        doc.add_entity(EntityType::LwPolyline(p)).unwrap();
        let d = f.made(&doc);
        let pdf = f.pdf(&d, json!({"sheets": "all"}));
        let walls = pdf.pages[0].on("walls");
        let dash: f64 = walls.iter().map(|s| s.dash.iter().sum::<f64>()).fold(0.0, f64::max);
        if by_paper {
            near(dash, whole, 0.01);
        } else {
            assert_eq!(dash, 0.0, "a pattern of a third of a millimetre is a whole line");
        }
    }
}

// ---------------------------------------------------------------- the notes in it

fn jpeg() -> Vec<u8> {
    // a frame of 1600 by 1200 and nothing in it: whether the file takes it over as it is, is all that is asked here
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 17, 8, 4, 176, 6, 64, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1];
    b.extend((0..500u32).map(|i| (i * 7 % 251) as u8));
    b.extend([0xFF, 0xD9]);
    b
}

#[test]
fn the_notes_are_on_the_drawing_and_on_pages_behind_it() {
    let f = Files::new("notes");
    let d = f.drawing(4, &[], &(line("0", [0.0, 0.0], [9000.0, 0.0]) + &line("0", [0.0, 0.0], [0.0, 6000.0])));
    let (photo, voice) = (f.path("p.jpg"), f.path("v.m4a"));
    std::fs::write(&photo, jpeg()).unwrap();
    std::fs::write(&voice, b"a voice of some bytes").unwrap();
    d.call(json!({"op": "add_note", "text": "Трещина у окна", "author": "Анна", "at": [2000, 3000], "photos": [photo], "voice": voice, "seconds": 65,
                  "assigned": "Борис", "due": "2026-12-30", "shapes": [{"kind": "box", "points": [[1500, 2500], [2500, 3500]]}]}));
    let done = d.call(json!({"op": "add_note", "text": "Done already", "at": [100, 100]}));
    d.call(json!({"op": "resolve_note", "guid": done["note"]["guid"]}));
    let plain = f.pdf(&d, json!({"scale": 50}));
    assert_eq!((plain.pages.len(), &plain.reply["notes"]), (1, &json!(0)));
    let ask = json!({"scale": 50, "notes": true, "words": {"notes": "Замечания", "assigned": "кому", "due": "до", "open": "открыто"}});
    let pdf = f.pdf(&d, ask.clone());
    assert_eq!((pdf.pages.len(), &pdf.reply["notes"]), (2, &json!(1)), "only what is open");
    let on = pdf.pages[0].on("Замечания");
    // the box of a metre is 20 mm wide, and the pin stands on the place
    near(long(on.iter().find(|s| !s.fill).unwrap()), 80.0, 0.001);
    let wall = pdf.pages[0].on("0")[0].points[0];
    let tip = on.iter().find(|s| s.fill && s.points.len() == 4).unwrap().points[0];
    near(tip[0] - wall[0], 40.0, 0.001);
    near(tip[1] - wall[1], 60.0, 0.001);
    assert!(pdf.pages[0].says("1"));
    let mark = pdf.objects.values().map(|o| o.0.as_str()).find(|d| d.contains("/Subtype/Circle")).unwrap();
    assert_eq!((said(mark, "Contents").as_deref(), said(mark, "T").as_deref()), (Some("Трещина у окна"), Some("Анна")));
    let list = &pdf.pages[1];
    assert!(list.says("Трещина у окна") && list.says("1-voice-1.m4a  ·  1:05"), "{:?}", list.texts);
    let row = list.texts.iter().find(|t| t.0.starts_with("открыто")).unwrap();
    assert!(row.0.contains("кому: Борис") && row.0.contains("до: 2026-12-30"), "{row:?}");
    // the picture and the recording are in the file as they were
    assert!(find(&pdf.raw, &jpeg(), 0).is_some() && find(&pdf.raw, b"a voice of some bytes", 0).is_some());
    assert!(pdf.catalog().contains("/EmbeddedFiles") && pdf.catalog().contains("/AF["));
    let meta = |p: &Pdf| String::from_utf8(p.objects.values().find(|o| o.0.contains("/Type/Metadata")).unwrap().1.clone()).unwrap();
    assert!(meta(&pdf).contains("<pdfaid:part>3<") && meta(&plain).contains("<pdfaid:part>2<"));
    assert!(pdf.objects.values().any(|o| o.0.contains("/Subtype/Link") && o.0.contains("/Dest[")));
    let all = f.pdf(&d, json!({"scale": 50, "notes": "all"}));
    assert_eq!(all.reply["notes"], json!(2));
    let one = f.pdf(&d, json!({"scale": 50, "notes": [done["note"]["guid"]]}));
    assert_eq!(one.reply["notes"], json!(1));
    assert!(one.pages[0].says("2"), "it keeps its number: {:?}", one.pages[0].texts);
    // the list alone
    let mut alone = ask;
    alone["sheets"] = json!([]);
    let pdf = f.pdf(&d, alone);
    assert_eq!((pdf.pages.len(), &pdf.reply["pages"]), (1, &json!([])));
}

#[test]
fn a_note_is_seen_through_the_views_of_a_sheet_and_on_the_sheet_itself() {
    let f = Files::new("views");
    let d = f.made(&sheets(|_| {}));
    d.call(json!({"op": "add_note", "text": "in the house", "at": [0, 1000]}));
    d.call(json!({"op": "add_note", "text": "on the sheet", "at": [400, 20], "sheet": "Plan"}));
    let pdf = f.pdf(&d, json!({"sheets": "all", "notes": true}));
    let pins: Vec<[f64; 2]> = pdf.pages[0].on("notes").iter().filter(|s| s.fill && s.points.len() == 4).map(|s| s.points[0]).collect();
    // in the first view a metre above the corner is 20 mm above it; in the second, turned, 50 mm to the left
    let want = [[30.0, 70.0 + 20.0], [330.0 - 50.0, 150.0], [400.0, 20.0]];
    assert_eq!(pins.len(), want.len(), "{pins:?}");
    for (p, w) in pins.iter().zip(want) {
        near(p[0], w[0], 0.001);
        near(p[1], w[1], 0.001);
    }
    // the model has no place for what is written on the sheet
    let pdf = f.pdf(&d, json!({"notes": true}));
    assert_eq!(pdf.pages[0].on("notes").iter().filter(|s| s.fill && s.points.len() == 4).count(), 1);
}
