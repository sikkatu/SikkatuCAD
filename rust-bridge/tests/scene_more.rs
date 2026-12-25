// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Objects that the list of what is not shown was full of: masks, lines without an end, pictures, other drawings, frames
// of tolerances.
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};

use acadrust::document::CadDocument;
use acadrust::entities::{Circle, EntityType, Insert, Line, LwPolyline, RasterImage, Ray, Text, Tolerance, Wipeout, XLine};
use acadrust::io::dwg::DwgWriter;
use acadrust::objects::{ImageDefinition, ObjectType, SortEntitiesTable};
use acadrust::tables::BlockRecord;
use acadrust::types::{Handle, Vector2, Vector3};
use cadbridge::scene::{Prim, Scene};
use cadbridge::scene_emit::build_scene;
use cadbridge::{cb_call, cb_close, cb_free_string, cb_open};
use serde_json::{json, Value};

fn v(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn line(a: (f64, f64), b: (f64, f64)) -> EntityType {
    EntityType::Line(Line::from_points(v(a.0, a.1), v(b.0, b.1)))
}

fn add_block(doc: &mut CadDocument, mut b: BlockRecord) {
    b.handle = doc.allocate_handle();
    b.block_entity_handle = doc.allocate_handle();
    b.block_end_handle = doc.allocate_handle();
    doc.block_records.add(b).unwrap();
}

/// The types of the primitives in the order they are drawn.
fn types(s: &Scene) -> Vec<String> {
    s.prims.iter().map(|p| p.to_json()["ty"].as_str().unwrap().to_string()).collect()
}

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let p = std::env::temp_dir().join(format!("sikkatu-more-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Folder(p)
    }

    fn dwg(&self, name: &str, doc: &CadDocument) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, DwgWriter::write_to_vec(doc).expect("written")).unwrap();
        p
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

/// Opens a file, asks, closes.
#[track_caller]
fn ask(path: &Path, request: Value) -> Value {
    let id: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().expect("opened");
    let request = CString::new(request.to_string()).unwrap();
    let reply: Value = serde_json::from_str(&take(cb_call(id, request.as_ptr()))).unwrap();
    cb_close(id);
    assert_eq!(reply["ok"], json!(true), "{reply}");
    reply["data"].clone()
}

// ---------------------------------------------------------------------------------------------------------------- masks

#[test]
fn a_mask_covers_what_was_drawn_before_it_and_not_what_comes_after() {
    let mut doc = CadDocument::new();
    doc.add_entity(line((0.0, 5.0), (20.0, 5.0))).unwrap();
    doc.add_entity(EntityType::Wipeout(Wipeout::from_corners(v(4.0, 2.0), v(12.0, 8.0)))).unwrap();
    doc.add_entity(EntityType::Text(Text::with_value("4.20", v(5.0, 4.0)))).unwrap();
    let s = build_scene(&doc);
    assert_eq!(s.unsupported.len(), 0, "{:?}", s.unsupported);
    assert_eq!(types(&s), ["LINE", "WIPEOUT", "WIPEOUT", "TEXT"], "the mask, its frame, the text over it");
    assert!(s.prims[1].is_mask() && !s.prims[2].is_mask());
    let Prim::Fill { loops, .. } = &s.prims[1] else { panic!("a fill") };
    let (x, y): (Vec<f64>, Vec<f64>) = loops[0].chunks_exact(3).map(|c| (c[0], c[1])).unzip();
    let ends = |v: &[f64]| (v.iter().copied().fold(f64::MAX, f64::min), v.iter().copied().fold(f64::MIN, f64::max));
    assert_eq!((ends(&x), ends(&y)), ((4.0, 12.0), (2.0, 8.0)));
    // without the frames of masks only the mask is left
    doc.set_wipeout_frame(0);
    assert_eq!(types(&build_scene(&doc)), ["LINE", "WIPEOUT", "TEXT"]);
}

/// DRAWORDER is kept in a table beside the objects: a mask that was sent to the back covers nothing.
#[test]
fn objects_are_drawn_in_the_order_that_the_drawing_says() {
    let mut doc = CadDocument::new();
    let of = |doc: &CadDocument, n: usize| doc.model_space_entities().nth(n).unwrap().common().handle;
    doc.add_entity(line((0.0, 5.0), (20.0, 5.0))).unwrap();
    doc.add_entity(EntityType::Circle(Circle::from_center_radius(v(5.0, 5.0), 1.0))).unwrap();
    let mask = doc.add_entity(EntityType::Wipeout(Wipeout::from_corners(v(4.0, 2.0), v(12.0, 8.0)))).unwrap();
    doc.set_wipeout_frame(0);
    assert_eq!(types(&build_scene(&doc)), ["LINE", "CIRCLE", "WIPEOUT"]);
    let model = doc.block_records.get("*Model_Space").unwrap().handle;
    let mut table = SortEntitiesTable::for_block(model);
    table.handle = Handle::from(0xFFFF);
    // the mask takes the place of the circle and the circle the place of the mask
    let circle = of(&doc, 1);
    table.add_entry(mask, circle);
    table.add_entry(circle, mask);
    doc.objects.insert(table.handle, ObjectType::SortEntitiesTable(table));
    assert_eq!(types(&build_scene(&doc)), ["LINE", "WIPEOUT", "CIRCLE"]);
}

/// A table that names only the objects that were moved: after a save as DXF the others still lie where they lay.
#[test]
fn a_saved_dxf_keeps_the_order_of_drawing() {
    let home = Folder::new("order");
    let mut doc = CadDocument::new();
    doc.set_wipeout_frame(0);
    let mut of = Vec::new();
    for k in 0..6 {
        of.push(doc.add_entity(line((0.0, k as f64), (20.0, k as f64))).unwrap());
    }
    let mask = doc.add_entity(EntityType::Wipeout(Wipeout::from_corners(v(4.0, -1.0), v(12.0, 8.0)))).unwrap();
    let mut table = SortEntitiesTable::for_block(doc.block_records.get("*Model_Space").unwrap().handle);
    table.handle = Handle::from(0xFFFF);
    // the mask goes under the third line, and that one takes its place on top
    table.add_entry(mask, of[2]);
    table.add_entry(of[2], mask);
    doc.objects.insert(table.handle, ObjectType::SortEntitiesTable(table));
    let path = home.dwg("order.dwg", &doc);
    let rows = |p: &Path| -> Vec<Value> { ask(p, json!({"op": "scene"}))["prims"].as_array().unwrap().iter().map(|p| if p["k"] == "LINE" { p["p"][1].clone() } else { p["ty"].clone() }).collect() };
    let want = [json!(0.0), json!(1.0), json!("WIPEOUT"), json!(3.0), json!(4.0), json!(5.0), json!(2.0)];
    assert_eq!(rows(&path), want);
    let out = home.0.join("order.dxf");
    ask(&path, json!({"op": "save_as_dxf", "path": out.to_str().unwrap()}));
    assert_eq!(rows(&out), want, "after the save");
}

// ------------------------------------------------------------------------------------------------------- endless lines

#[test]
fn endless_lines_cross_the_drawing_and_do_not_widen_it() {
    let mut doc = CadDocument::new();
    doc.add_entity(line((0.0, 0.0), (100.0, 0.0))).unwrap();
    doc.add_entity(line((0.0, 0.0), (0.0, 50.0))).unwrap();
    let frame = build_scene(&doc).bounds;
    // an axis that was put far outside, a ray that begins inside
    doc.add_entity(EntityType::XLine(XLine::new(v(-1.0e6, 20.0), Vector3::new(1.0, 0.0, 0.0)))).unwrap();
    doc.add_entity(EntityType::Ray(Ray::new(v(30.0, 10.0), Vector3::new(0.0, 1.0, 0.0)))).unwrap();
    let s = build_scene(&doc);
    assert!(s.unsupported.is_empty(), "{:?}", s.unsupported);
    let of = |n: usize| if let Prim::Line { p, .. } = &s.prims[n] { *p } else { panic!("a line") };
    let axis = of(2);
    assert!(axis[0] <= 0.0 && axis[3] >= 100.0 && axis[1] == 20.0 && axis[4] == 20.0, "{axis:?}");
    let ray = of(3);
    assert!(ray[1] == 10.0 && ray[4] >= 50.0 && ray[0] == 30.0, "a ray begins where it begins: {ray:?}");
    for k in 0..6 {
        assert!((s.bounds[k] - frame[k]).abs() <= 2.0 + 1e-9, "{:?} of {frame:?}", s.bounds);
    }
    // the frame of the drawing is another now: so are the ends of the lines
    doc.add_entity(line((0.0, 0.0), (500.0, 0.0))).unwrap();
    let s = build_scene(&doc);
    let Prim::Line { p, .. } = &s.prims[2] else { panic!("a line") };
    assert!(p[3] >= 500.0, "{p:?}");
}

/// The scene of an edited drawing is put together from the one before: lines without an end have to be cut anew.
#[test]
fn an_axis_grows_with_the_drawing_that_is_edited() {
    let home = Folder::new("axis");
    let mut doc = CadDocument::new();
    for k in 0..40 {
        doc.add_entity(line((k as f64, 0.0), (k as f64, 10.0))).unwrap();
    }
    doc.add_entity(EntityType::XLine(XLine::new(v(0.0, 5.0), Vector3::new(1.0, 0.0, 0.0)))).unwrap();
    let path = home.dwg("axis.dwg", &doc);
    let id: u64 = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr())).parse().expect("opened");
    let call = |r: Value| -> Value {
        let r = CString::new(r.to_string()).unwrap();
        serde_json::from_str::<Value>(&take(cb_call(id, r.as_ptr()))).unwrap()["data"].clone()
    };
    let right = |d: &Value| d["prims"].as_array().unwrap().iter().find(|p| p["ty"] == "XLINE").unwrap()["p"][3].as_f64().unwrap();
    assert!(right(&call(json!({"op": "scene"}))) < 50.0);
    call(json!({"op": "edit", "action": "add", "params": {"type": "LINE", "geom": {"start": [0, 0], "end": [300, 0]}}}));
    let after = right(&call(json!({"op": "scene"})));
    cb_close(id);
    assert!(after >= 300.0, "{after}");
}

// ------------------------------------------------------------------------------------------------------------- pictures

/// A picture of 2 by 1 dots.
fn png() -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8], body: &[u8]) {
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(kind);
        out.extend(body);
        out.extend([0; 4]); // the sum is not looked at
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
    chunk(&mut out, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&[0, 255, 0, 0, 0, 0, 255], 6));
    chunk(&mut out, b"IEND", &[]);
    out
}

fn with_picture() -> CadDocument {
    let mut doc = CadDocument::new();
    let mut i = RasterImage::with_size("C:\\Users\\Someone\\Pictures\\Plan.png", v(10.0, 20.0), 2.0, 1.0, 40.0, 20.0);
    // the right half of it
    i.clipping_enabled = true;
    i.clip_boundary = acadrust::entities::ClipBoundary::rectangular(Vector2::new(0.5, -0.5), Vector2::new(1.5, 0.5));
    let mut d = ImageDefinition::new("C:\\Users\\Someone\\Pictures\\Plan.png");
    d.handle = doc.allocate_handle();
    i.definition_handle = Some(d.handle);
    doc.objects.insert(d.handle, ObjectType::ImageDefinition(d));
    doc.add_entity(EntityType::RasterImage(i)).unwrap();
    doc
}

#[test]
fn a_picture_is_found_beside_the_drawing_and_in_folders_below() {
    let home = Folder::new("picture");
    let path = home.dwg("plan.dwg", &with_picture());
    // not there: the frame with its name, and it stays in the list
    let s = ask(&path, json!({"op": "scene"}));
    let kinds = |s: &Value| s["prims"].as_array().unwrap().iter().map(|p| p["k"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(s["unsupported"], json!({"IMAGE": 1}));
    assert_eq!(kinds(&s), ["POLY", "TEXT"]);
    assert_eq!(s["prims"][1]["s"], "Plan.png");
    // there, under a name with letters of another case
    std::fs::create_dir_all(home.0.join("img/scans")).unwrap();
    std::fs::write(home.0.join("img/scans/plan.PNG"), png()).unwrap();
    let s = ask(&path, json!({"op": "scene"}));
    assert_eq!(s["unsupported"], json!({}));
    assert_eq!(kinds(&s), ["IMAGE", "POLY"]);
    let i = &s["prims"][0];
    assert!(i["file"].as_str().unwrap().ends_with("plan.PNG"), "{i}");
    assert_eq!(i["at"], json!([10.0, 20.0, 0.0, 50.0, 20.0, 0.0, 10.0, 40.0, 0.0]), "lower left, lower right, upper left");
    let x: Vec<f64> = i["edge"].as_array().unwrap().chunks(3).map(|c| c[0].as_f64().unwrap()).collect();
    assert!(x.iter().all(|x| (30.0..=50.0).contains(x)), "only its right half is shown: {x:?}");
}

#[test]
fn a_picture_goes_into_the_pdf() {
    let home = Folder::new("picture-pdf");
    let path = home.dwg("plan.dwg", &with_picture());
    std::fs::write(home.0.join("plan.png"), png()).unwrap();
    let out = home.0.join("out.pdf");
    ask(&path, json!({"op": "save_as_pdf", "path": out.to_str().unwrap()}));
    let bytes = std::fs::read(&out).unwrap();
    let has = |s: &[u8]| bytes.windows(s.len()).any(|w| w == s);
    assert!(has(b"/Subtype/Image/Width 2/Height 1"), "the picture is in the file");
}

// ------------------------------------------------------------------------------------------------------ other drawings

#[test]
fn a_drawing_that_another_refers_to_is_drawn_in_its_place() {
    let home = Folder::new("xref");
    // the walls: drawn around a base point of their own
    let mut walls = CadDocument::new();
    walls.header.model_space_insertion_base = v(100.0, 0.0);
    walls.add_entity(line((100.0, 0.0), (110.0, 0.0))).unwrap();
    let mut c = Circle::from_center_radius(v(105.0, 5.0), 2.0);
    c.common.layer = "Pipes".into();
    walls.layers.add(acadrust::tables::Layer::new("Pipes")).unwrap();
    walls.add_entity(EntityType::Circle(c)).unwrap();
    // the plan: the walls twice as large, turned by a right angle
    let mut plan = CadDocument::new();
    let mut block = BlockRecord::new("walls");
    block.flags.is_xref = true;
    block.xref_path = "..\\models\\walls.dwg".into();
    add_block(&mut plan, block);
    let mut at = Insert::new("walls", v(50.0, 50.0));
    at.rotation = std::f64::consts::FRAC_PI_2;
    at.set_x_scale(2.0);
    at.set_y_scale(2.0);
    at.set_z_scale(2.0);
    let handle = plan.add_entity(EntityType::Insert(at)).unwrap();
    let path = home.dwg("plan.dwg", &plan);
    assert_eq!(ask(&path, json!({"op": "scene"}))["unsupported"], json!({"XREF": 1}), "the file is not there yet");

    home.dwg("models/walls.dwg", &walls);
    let s = ask(&path, json!({"op": "scene"}));
    assert_eq!(s["unsupported"], json!({}));
    let near = |v: &Value, want: &[f64]| v.as_array().unwrap().iter().zip(want).all(|(a, b)| (a.as_f64().unwrap() - b).abs() < 1e-9);
    let (l, c) = (&s["prims"][0], &s["prims"][1]);
    assert!(near(&l["p"], &[50.0, 50.0, 0.0, 50.0, 70.0, 0.0]), "{l}");
    assert!(near(&c["c"], &[40.0, 60.0, 0.0]) && c["r"] == 4.0, "{c}");
    // a finger on it takes hold of the reference; its layers are those of the other drawing by its name
    assert!(l["h"].as_str().unwrap().starts_with(&format!("{:X}/", handle.value())), "{l}");
    assert_eq!((l["l"].as_str(), c["l"].as_str()), (Some("0"), Some("walls|Pipes")));
    assert!(s["layers"].as_array().unwrap().iter().any(|x| x["name"] == "walls|Pipes"), "{}", s["layers"]);
}

/// Two drawings that refer to each other.
#[test]
fn drawings_that_refer_to_each_other_come_to_an_end() {
    let home = Folder::new("ring");
    let of = |other: &str| {
        let mut d = CadDocument::new();
        let mut b = BlockRecord::new(other);
        b.flags.is_xref = true;
        b.xref_path = format!("{other}.dwg");
        add_block(&mut d, b);
        d.add_entity(line((0.0, 0.0), (1.0, 0.0))).unwrap();
        d.add_entity(EntityType::Insert(Insert::new(other, v(0.0, 10.0)))).unwrap();
        d
    };
    let path = home.dwg("a.dwg", &of("b"));
    home.dwg("b.dwg", &of("a"));
    let s = ask(&path, json!({"op": "scene"}));
    assert_eq!(s["prims"].as_array().unwrap().len(), 2, "its own line and that of the other");
    assert_eq!(s["unsupported"], json!({"XREF": 1}), "the way back is not taken");
}

// ---------------------------------------------------------------------------------------------------------- tolerances

#[test]
fn a_frame_of_tolerances_has_its_cells_signs_and_words() {
    let mut doc = CadDocument::new();
    let mut t = Tolerance::with_text(v(100.0, 50.0), "{\\Fgdt;j}%%v{\\Fgdt;n}0.05{\\Fgdt;m}%%vA%%v%%v%%v");
    t.text_height = 2.0;
    doc.add_entity(EntityType::Tolerance(t)).unwrap();
    doc.add_entity(EntityType::LwPolyline(LwPolyline::new())).unwrap();
    let s = build_scene(&doc);
    assert!(!s.unsupported.contains_key("TOLERANCE"), "{:?}", s.unsupported);
    let words: Vec<(&str, f64)> = s.prims.iter().filter_map(|p| if let Prim::Text { s, h, .. } = p { Some((s.as_str(), *h)) } else { None }).collect();
    assert_eq!(words.iter().map(|w| w.0).collect::<Vec<_>>(), ["0.05", "M", "A"]);
    assert_eq!(words[0].1, 2.0);
    // three cells beside each other, twice as high as the letters, the first one at the point of the object
    let cells: Vec<Vec<f64>> = s
        .prims
        .iter()
        .filter_map(|p| if let Prim::Poly { p, closed: true, .. } = p { Some(p.clone()) } else { None })
        .filter(|p| p.len() == 12 && (p[7] - p[1] - 4.0).abs() < 1e-9)
        .collect();
    assert_eq!(cells.len(), 3, "{cells:?}");
    assert_eq!((cells[0][0], cells[0][1]), (100.0, 48.0));
    assert!((cells[0][3] - cells[1][0]).abs() < 1e-9 && (cells[1][3] - cells[2][0]).abs() < 1e-9);
}
