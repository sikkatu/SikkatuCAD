// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Phase 4A (supreme spec 7.2 - 7.4, 7.8): the agent's eyes. Everything goes
// through `cb_open` / `cb_call` / `cb_call_bytes`, exactly as Kotlin and
// `cadtool` do; pictures are decoded and inspected pixel by pixel.
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString};
use std::path::{Path, PathBuf};
use std::time::Instant;

use cadbridge::raster::png::decode_png_rgb;
use cadbridge::view::unpack;
use cadbridge::{cb_call, cb_call_bytes, cb_close, cb_free_bytes, cb_free_string, cb_open};
use serde_json::{json, Value};

const BACKGROUND: [u8; 3] = [0xEE, 0xF1, 0xF5];
const CAP: [u8; 3] = [0x2B, 0x2F, 0x38];

fn take(p: *mut std::os::raw::c_char) -> String {
    assert!(!p.is_null(), "bridge returned a null string");
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn data(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

fn fzk() -> PathBuf {
    data("ref_ifc/AC20-FZK-Haus.ifc")
}

fn open(path: &Path) -> u64 {
    let raw = take(cb_open(c(path.to_str().unwrap()).as_ptr()));
    raw.parse::<u64>().unwrap_or_else(|_| panic!("cb_open({}) failed: {raw}", path.display()))
}

fn call(id: u64, req: &Value) -> Value {
    let raw = take(cb_call(id, c(&req.to_string()).as_ptr()));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("reply is not JSON ({e}): {raw}"))
}

fn ok(id: u64, req: &Value) -> Value {
    let v = call(id, req);
    assert_eq!(v["ok"], Value::Bool(true), "{req} failed: {v}");
    v["data"].clone()
}

fn err_code(id: u64, req: &Value) -> String {
    let v = call(id, req);
    assert_eq!(v["ok"], Value::Bool(false), "{req} should fail: {v}");
    v["error"]["code"].as_str().unwrap().to_string()
}

fn bytes(id: u64, req: &Value) -> Vec<u8> {
    let buf = cb_call_bytes(id, c(&req.to_string()).as_ptr());
    let out = if buf.ptr.is_null() || buf.len == 0 {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec()
    };
    cb_free_bytes(buf);
    out
}

struct Picture {
    json: Value,
    w: usize,
    h: usize,
    rgb: Vec<u8>,
    ids: Option<Vec<u32>>,
}

impl Picture {
    fn px(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.w + x) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }
    fn count(&self, f: impl Fn([u8; 3]) -> bool) -> usize {
        self.rgb.chunks(3).filter(|p| f([p[0], p[1], p[2]])).count()
    }
    fn share(&self, f: impl Fn([u8; 3]) -> bool) -> f64 {
        self.count(f) as f64 / (self.w * self.h) as f64
    }
    fn id_at(&self, x: usize, y: usize) -> u32 {
        self.ids.as_ref().expect("ids were not requested")[y * self.w + x]
    }
    fn guid_of(&self, id: u32) -> String {
        self.json["ids"][id as usize].as_str().unwrap().to_string()
    }
}

/// `view` through cb_call_bytes: [json][png][ids].
fn view(id: u64, req: Value) -> Picture {
    let mut req = req;
    req["op"] = json!("view");
    let b = bytes(id, &req);
    assert!(!b.is_empty(), "view returned no bytes: {}", call(id, &req));
    let parts = unpack(&b).expect("bundle");
    let json: Value = serde_json::from_slice(parts[0]).unwrap();
    let names: Vec<&str> = json["parts"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(parts.len(), names.len(), "{names:?}");
    let part = |n: &str| names.iter().position(|x| *x == n).map(|k| parts[k]);
    let (w, h, rgb) = decode_png_rgb(part("png").expect("png part")).expect("png decodes");
    assert_eq!((w as u64, h as u64), (json["width"].as_u64().unwrap(), json["height"].as_u64().unwrap()));
    let ids = part("ids").map(|raw| {
        assert_eq!(raw.len(), w * h * 4, "id buffer is w*h u32");
        raw.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<u32>>()
    });
    Picture { json, w, h, rgb, ids }
}

/// `view_set` through cb_call_bytes: [json][png].
fn view_set(id: u64, req: Value) -> Picture {
    let mut req = req;
    req["op"] = json!("view_set");
    let b = bytes(id, &req);
    assert!(!b.is_empty(), "view_set returned no bytes: {}", call(id, &req));
    let parts = unpack(&b).expect("bundle");
    assert_eq!(parts.len(), 2, "json + png");
    let json: Value = serde_json::from_slice(parts[0]).unwrap();
    let (w, h, rgb) = decode_png_rgb(parts[1]).expect("png decodes");
    assert_eq!((w as u64, h as u64), (json["width"].as_u64().unwrap(), json["height"].as_u64().unwrap()));
    Picture { json, w, h, rgb, ids: None }
}

/// The frames of a contact sheet (4 px gaps, frames of `fw` x `fh`).
fn cells(p: &Picture) -> Vec<Vec<u8>> {
    let (fw, fh) = (p.json["frame_size"][0].as_u64().unwrap() as usize, p.json["frame_size"][1].as_u64().unwrap() as usize);
    let cols = p.json["cols"].as_u64().unwrap() as usize;
    let n = p.json["frames"].as_array().unwrap().len();
    (0..n)
        .map(|i| {
            let (x0, y0) = (4 + (i % cols) * (fw + 4), 4 + (i / cols) * (fh + 4));
            let mut out = Vec::with_capacity(fw * fh * 3);
            for y in y0..y0 + fh {
                out.extend_from_slice(&p.rgb[(y * p.w + x0) * 3..(y * p.w + x0 + fw) * 3]);
            }
            out
        })
        .collect()
}

fn differing(a: &[u8], b: &[u8]) -> f64 {
    let n = a.len() / 3;
    (0..n).filter(|i| a[3 * i..3 * i + 3] != b[3 * i..3 * i + 3]).count() as f64 / n as f64
}

/// The highlight colour #ff3b30 as it lands on screen: full red, or tinted by the x-ray overlay.
fn reddish(c: [u8; 3]) -> bool {
    c[0] > 170 && c[0] as i32 - c[1] as i32 > 80 && c[0] as i32 - c[2] as i32 > 80
}

fn guids_of(id: u64, selector: &str) -> Vec<String> {
    let r = ok(id, &json!({"op": "find", "selector": selector, "limit": 5000}));
    r["items"].as_array().unwrap().iter().map(|i| i["guid"].as_str().unwrap().to_string()).collect()
}

// ---------------------------------------------------------------- 7.8

#[test]
fn iso_ne_of_the_fzk_house_is_a_picture_of_a_house() {
    let id = open(&fzk());
    let t = Instant::now();
    let p = view(id, json!({"size": [1024, 768], "camera": {"preset": "iso_ne"}}));
    let took = t.elapsed();
    assert_eq!((p.w, p.h), (1024, 768));
    // the first call also builds the meshes (~0.15 s); the spec wants < 1 s on the host,
    // the test allows slow CI machines three
    assert!(took.as_secs_f64() < 3.0, "view took {took:?}");

    let bg = p.share(|c| c == BACKGROUND);
    assert!((0.30..0.90).contains(&bg), "background share {bg}: a house, not an empty frame");
    let mut colours: HashMap<[u8; 3], usize> = HashMap::new();
    for ch in p.rgb.chunks(3) {
        *colours.entry([ch[0], ch[1], ch[2]]).or_insert(0) += 1;
    }
    assert!(colours.len() > 40, "{} colours", colours.len());
    let biggest = *colours.values().max().unwrap() as f64 / (p.w * p.h) as f64;
    assert!(biggest < 0.7, "one colour covers {biggest} of the picture");

    let j = &p.json;
    assert_eq!(j["camera"]["preset"], "iso_ne");
    assert_eq!(j["camera"]["projection"], "orthographic");
    assert_eq!(j["format"], "ifc");
    assert!(j["verdict"].is_null(), "a healthy model has no verdict");
    assert!(j["visible_count"].as_u64().unwrap() > 15);
    assert!(j["culled_count"].as_u64().is_some());
    let legend: Vec<&str> = j["legend"].as_array().unwrap().iter().map(|l| l["label"].as_str().unwrap()).collect();
    for class in ["IfcWindow", "IfcDoor", "IfcSlab"] {
        assert!(legend.contains(&class), "{legend:?}");
    }
    // spaces and openings are hidden unless asked for
    assert!(!legend.contains(&"IfcSpace") && !legend.contains(&"IfcOpeningElement"));
    cb_close(id);
}

#[test]
fn ids_name_the_element_under_a_pixel_and_the_sky_is_empty() {
    let id = open(&fzk());
    let p = view(id, json!({"size": [800, 600], "camera": {"preset": "front"}}));
    let ids = p.json["ids"].as_array().unwrap();
    assert_eq!(ids[0], "", "id 0 is the background");
    assert_eq!(p.id_at(2, 2), 0, "a corner is sky");
    assert_eq!(p.guid_of(p.id_at(2, 2)), "", "the sky has no GUID");

    // every id in the buffer is a valid index; find a wall pixel and ask the model what it is
    let max = *p.ids.as_ref().unwrap().iter().max().unwrap() as usize;
    assert!(max < ids.len());
    let walls: HashSet<String> = guids_of(id, "IfcWall").into_iter().collect();
    assert!(!walls.is_empty());
    let mut found = None;
    'scan: for y in 0..p.h {
        for x in 0..p.w {
            let g = p.guid_of(p.id_at(x, y));
            if walls.contains(&g) {
                found = Some((x, y, g));
                break 'scan;
            }
        }
    }
    let (x, y, guid) = found.expect("the front view shows a wall");
    let got = ok(id, &json!({"op": "get", "guid": guid}));
    assert!(got["class"].as_str().unwrap().starts_with("IfcWall"), "pixel ({x},{y}) is {}", got["class"]);

    // the biggest elements are listed with their pixel counts, largest first
    let top = p.json["top_visible"].as_array().unwrap();
    assert!(!top.is_empty() && top.len() <= 40);
    let counts: Vec<u64> = top.iter().map(|e| e["pixels"].as_u64().unwrap()).collect();
    assert!(counts.windows(2).all(|w| w[0] >= w[1]));
    cb_close(id);
}

#[test]
fn section_at_1_2_m_is_a_plan_with_capped_walls_and_windows_as_gaps() {
    let id = open(&fzk());
    let plan = view(id, json!({"size": [1024, 768], "section": {"axis": "z", "at": 1.2, "keep": "below"}}));
    assert_eq!(plan.json["camera"]["preset"], "top", "a z-section is looked at from above by default");
    assert_eq!(plan.json["section"], json!({"axis": "z", "at": 1.2, "keep": "below"}));
    let cap = plan.share(|c| c == CAP);
    assert!(cap > 0.015, "cut walls are painted in the cap colour: {cap}");

    let solid = view(id, json!({"size": [1024, 768], "camera": {"preset": "top"}}));
    assert_eq!(solid.count(|c| c == CAP), 0, "no section, no cap colour");

    // windows are in the picture, and the walls have real holes for them (net geometry)
    let o = &plan.json["openings"];
    assert_eq!(o["applied"], true);
    assert!(o["cut"].as_u64().unwrap() >= 5, "{o}");
    assert_eq!(o["gross_fallback"], 0);
    let windows: HashSet<String> = guids_of(id, "IfcWindow").into_iter().collect();
    let seen: HashSet<String> = plan.ids.as_ref().unwrap().iter().map(|i| plan.guid_of(*i)).collect();
    assert!(windows.iter().filter(|w| seen.contains(*w)).count() >= 4, "windows show in the plan");
    let gross = view(id, json!({"size": [1024, 768], "openings": "ignore", "section": {"axis": "z", "at": 1.2}}));
    assert_eq!(gross.json["openings"]["applied"], false);
    assert!(differing(&plan.rgb, &gross.rgb) > 0.003, "the gaps change the picture");
    assert!(gross.count(|c| c == CAP) > plan.count(|c| c == CAP), "gross walls hide the gaps under cap colour");
    cb_close(id);
}

#[test]
fn overview_is_one_3x3_sheet_with_captions() {
    let id = open(&fzk());
    let s = view_set(id, json!({"set": "overview"}));
    assert_eq!((s.json["cols"].as_u64(), s.json["rows"].as_u64()), (Some(3), Some(3)));
    assert_eq!((s.w, s.h), (3 * 480 + 4 * 4, 3 * 360 + 4 * 4));
    let labels: Vec<&str> = s.json["frames"].as_array().unwrap().iter().map(|f| f["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["iso_ne", "iso_nw", "iso_se", "iso_sw", "top", "front", "back", "left", "right"]);
    let frames = cells(&s);
    assert_eq!(frames.len(), 9);
    for (i, f) in frames.iter().enumerate() {
        let drawn = f.chunks(3).filter(|p| [p[0], p[1], p[2]] != BACKGROUND).count() as f64 / (f.len() / 3) as f64;
        assert!(drawn > 0.08, "frame {i} ({}) is empty: {drawn}", labels[i]);
        // the caption: white letters on a dark plate in the top-left corner
        let (x0, y0) = ((4 + (i % 3) * 484) as usize, (4 + (i / 3) * 364) as usize);
        let white = (y0..y0 + 30)
            .flat_map(|y| (x0..x0 + 160).map(move |x| (x, y)))
            .filter(|(x, y)| s.px(*x, *y) == [255, 255, 255])
            .count();
        assert!(white > 40, "frame {i} has a caption ({white} white pixels)");
    }
    cb_close(id);
}

#[test]
fn orbit_12_gives_twelve_different_frames_in_a_4x3_sheet() {
    let id = open(&fzk());
    let s = view_set(id, json!({"set": "orbit", "frames": 12}));
    assert_eq!((s.json["cols"].as_u64(), s.json["rows"].as_u64()), (Some(4), Some(3)));
    let frames = cells(&s);
    assert_eq!(frames.len(), 12);
    let (mut adjacent_min, mut opposite_max, mut any_min) = (1.0f64, 0.0f64, 1.0f64);
    for a in 0..12 {
        for b in a + 1..12 {
            let d = differing(&frames[a], &frames[b]);
            any_min = any_min.min(d);
            if b - a == 1 || (a == 0 && b == 11) {
                adjacent_min = adjacent_min.min(d);
            }
            if b - a == 6 {
                opposite_max = opposite_max.max(d);
            }
        }
    }
    // Spec 7.8 asks for > 5 % between all pairs. Views from opposite sides of a
    // rectangular house are almost the same picture (only windows and the door
    // differ), so on a true circle that holds for every pair but the opposite
    // ones; `wobble` (below) makes it hold for all.
    assert!(adjacent_min > 0.05, "neighbouring frames differ by {adjacent_min}");
    assert!(any_min > 0.003, "no two frames are the same picture ({any_min})");
    assert!(opposite_max < 0.05, "documented: opposite frames of FZK are alike ({opposite_max})");

    let w = view_set(id, json!({"set": "orbit", "frames": 12, "wobble": 12}));
    let frames = cells(&w);
    for a in 0..12 {
        for b in a + 1..12 {
            let d = differing(&frames[a], &frames[b]);
            assert!(d > 0.05, "with wobble frames {a} and {b} differ by only {d}");
        }
    }
    cb_close(id);
}

#[test]
fn plans_give_one_plan_per_storey_and_sections_split_the_box() {
    let id = open(&fzk());
    let info = ok(id, &json!({"op": "info"}));
    let storeys: Vec<String> = info["storeys"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(storeys.len(), 2);
    let p = view_set(id, json!({"set": "plans"}));
    let frames = p.json["frames"].as_array().unwrap();
    assert_eq!(frames.len(), storeys.len());
    for (f, s) in frames.iter().zip(&storeys) {
        let label = f["label"].as_str().unwrap();
        assert!(label.starts_with(s.as_str()) && label.ends_with("@1.2m"), "{label}");
        assert_eq!(f["section"]["axis"], "z");
    }
    let at: Vec<f64> = frames.iter().map(|f| f["section"]["at"].as_f64().unwrap()).collect();
    assert!(at[0] < at[1], "lowest storey first: {at:?}");

    let s = view_set(id, json!({"set": "sections", "axis": "x", "count": 5}));
    let f = s.json["frames"].as_array().unwrap();
    assert_eq!(f.len(), 5);
    let cuts: Vec<f64> = f.iter().map(|f| f["section"]["at"].as_f64().unwrap()).collect();
    assert!(cuts.windows(2).all(|w| w[1] > w[0]));
    let step: Vec<f64> = cuts.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(step.iter().all(|d| (d - step[0]).abs() < 1e-9), "evenly spaced: {cuts:?}");
    cb_close(id);
}

#[test]
fn a_broken_model_is_not_a_silent_picture() {
    // 1 of 3 products fails to build -> model_broken (spec 6.4): JSON verdict and a banner
    let id = open(&data("mep_ifc/1269--Project_IfcDuctFitting.ifc"));
    let p = view(id, json!({"size": [1024, 768]}));
    assert_eq!(p.json["verdict"], "model_broken");
    assert_eq!(p.json["health"]["failed"], 1);
    let white = p.count(|c| c == [255, 255, 255]);
    assert!(white > 1500, "big white letters ({white} px)");
    let band = |y: usize| (0..p.w).filter(|x| { let c = p.px(*x, y); c[0] as i32 - c[1] as i32 > 80 }).count();
    assert!(band(p.h / 2) > p.w / 4, "a red band across the middle");
    // what could be built is still there, outside the band
    assert!(p.count(|c| c[2] > 180 && c[0] < 120) > 500, "the duct is drawn");
    let sheet = view_set(id, json!({"set": "overview"}));
    assert_eq!(sheet.json["verdict"], "model_broken");
    assert!(sheet.count(|c| c == [255, 255, 255]) > 1500);
    cb_close(id);

    // a model in inches: units warning
    let id = open(&data("mep_ifc/building_service_element_air-terminal.ifc"));
    let p = view(id, json!({}));
    assert_eq!(p.json["verdict"], "suspect_units");
    assert!(p.count(|c| c == [255, 255, 255]) > 500);
    cb_close(id);

    // a healthy model: no band
    let id = open(&data("mep_ifc/Building-Architecture.ifc"));
    let p = view(id, json!({}));
    assert!(p.json.get("verdict").is_none());
    assert_eq!(p.count(|c| c[0] as i32 - c[1] as i32 > 120), 0, "no banner");
    cb_close(id);
}

// ------------------------------------------------------- 7.3 options

#[test]
fn highlight_shows_through_walls_and_unknown_guids_are_reported() {
    let id = open(&fzk());
    let inner = guids_of(id, "IfcWall, Name=/Wand-Int/");
    assert!(inner.len() >= 2, "{inner:?}");
    let hl = json!([{"guids": [inner[0], inner[1]], "color": "#ff3b30"}]);
    let p = view(id, json!({"camera": {"preset": "iso_se"}, "highlight": hl, "labels": true}));
    let red = p.count(|c| reddish(c));
    assert!(red > 5000, "interior walls show through the roof as a red tint ({red} px)");
    assert!(p.json.get("unknown_guids").is_none());

    let hl = json!([{"guids": [inner[0], "0000000000000000000000"]}]);
    let q = view(id, json!({"highlight": hl, "want": ["png"]}));
    assert_eq!(q.json["unknown_guids"], json!(["0000000000000000000000"]));
    assert!(q.ids.is_none());

    // x-ray off: the walls inside stay hidden
    let off = view(id, json!({"camera": {"preset": "iso_se"}, "highlight": [{"guids": [inner[0], inner[1]]}], "xray": false}));
    assert!(off.count(|c| reddish(c)) < red / 4);
    cb_close(id);
}

#[test]
fn filters_choose_what_is_drawn() {
    let id = open(&fzk());
    let windows: HashSet<String> = guids_of(id, "IfcWindow").into_iter().collect();
    let p = view(id, json!({"filter": {"classes": ["IfcWindow"]}}));
    let seen: HashSet<String> = p.ids.as_ref().unwrap().iter().filter(|i| **i != 0).map(|i| p.guid_of(*i)).collect();
    assert!(!seen.is_empty() && seen.is_subset(&windows), "only windows are drawn");
    assert!(p.json["filtered_out"].as_u64().unwrap() > 50);

    // isolate one element: it fills the frame (the camera fits what is shown)
    let wall = &guids_of(id, "IfcWallStandardCase")[0];
    let one = view(id, json!({"filter": {"isolate_guids": [wall]}, "camera": {"preset": "front"}}));
    assert_eq!(one.json["visible_count"], 1);
    assert!(one.share(|c| c != BACKGROUND) > 0.35, "the isolated wall fills the picture");

    // hide it again
    let hidden = view(id, json!({"filter": {"hide_guids": [wall]}}));
    assert!(!hidden.ids.as_ref().unwrap().iter().any(|i| hidden.guid_of(*i) == *wall));

    // selector and storey
    let ext = view(id, json!({"filter": {"selector": "IfcDoor"}}));
    assert_eq!(ext.json["legend"].as_array().unwrap().len(), 1);
    let ground = view(id, json!({"filter": {"storey": "Erdgeschoss"}}));
    let attic = view(id, json!({"filter": {"storey": "dachgeschoss"}}));
    assert!(ground.json["visible_count"].as_u64().unwrap() > 0 && attic.json["visible_count"].as_u64().unwrap() > 0);
    assert_ne!(ground.rgb, attic.rgb);
    assert_eq!(err_code(id, &json!({"op": "view", "filter": {"storey": "Keller"}})), "not_found");

    // everything hidden: an honest banner, not an empty frame
    let none = view(id, json!({"filter": {"classes": ["IfcNothing"]}}));
    assert_eq!(none.json["visible_count"], 0);
    assert!(none.count(|c| c == [255, 255, 255]) > 500, "NO GEOMETRY banner");
    cb_close(id);
}

#[test]
fn colour_modes_and_their_legends() {
    let id = open(&fzk());
    let by = |mode: &str| view(id, json!({"color_by": mode, "want": ["png"]}));
    let storey = by("storey");
    let labels: Vec<&str> = storey.json["legend"].as_array().unwrap().iter().map(|l| l["label"].as_str().unwrap()).collect();
    assert!(labels.contains(&"Erdgeschoss") && labels.contains(&"Dachgeschoss"), "{labels:?}");
    let prop = by("property:Pset_WallCommon.ThermalTransmittance");
    let values: Vec<&str> = prop.json["legend"].as_array().unwrap().iter().map(|l| l["label"].as_str().unwrap()).collect();
    assert!(values.contains(&"0.4") && values.contains(&"1.5") && values.contains(&"(no value)"), "{values:?}");
    let none = by("none");
    assert!(none.json["legend"].as_array().unwrap().is_empty());
    let model = by("model");
    assert_ne!(model.rgb, by("class").rgb);
    assert_eq!(err_code(id, &json!({"op": "view", "color_by": "rainbow"})), "bad_args");
    assert_eq!(err_code(id, &json!({"op": "view", "color_by": "property:Nonsense..x"})), "bad_args");
    cb_close(id);
}

#[test]
fn cameras_walk_custom_and_orbit() {
    let id = open(&fzk());
    let info = ok(id, &json!({"op": "info"}));
    let floor = info["storeys"][0]["elevation_m"].as_f64().unwrap();
    let w = view(id, json!({"camera": {"preset": "walk", "at": [6.0, 3.0], "azimuth": 0.0}, "filter": {"storey": "Erdgeschoss"}, "want": ["png"]}));
    assert_eq!(w.json["camera"]["projection"], "perspective");
    let eye = &w.json["camera"]["eye"];
    assert!((eye[2].as_f64().unwrap() - (floor + 1.6)).abs() < 1e-6, "eye height {eye}");
    assert!(w.share(|c| c != BACKGROUND) > 0.1, "something is in front of the eye");

    let cu = view(id, json!({"camera": {"eye": [-15.0, -20.0, 6.0], "target": [6.0, 5.0, 2.0], "fov": 45}, "want": ["png"]}));
    assert_eq!(cu.json["camera"]["preset"], "custom");
    assert_eq!(cu.json["camera"]["fov"], 45.0);
    assert_eq!(cu.json["camera"]["eye"], json!([-15.0, -20.0, 6.0]));
    assert!(cu.share(|c| c != BACKGROUND) > 0.02);

    let orb = view(id, json!({"camera": {"azimuth": 200, "elevation": 20, "ortho": true}, "want": ["png"]}));
    assert_eq!(orb.json["camera"]["preset"], "orbit");
    let ort = view(id, json!({"camera": {"preset": "front", "ortho": true, "height": 6.0}, "want": ["png"]}));
    assert_eq!(ort.json["camera"]["ortho_height"], 6.0);

    for bad in [
        json!({"camera": {"preset": "nope"}}),
        json!({"camera": {"eye": [1, 2]}}),
        json!({"camera": {"eye": [0, 0, 0], "target": [0, 0, 0]}}),
        json!({"camera": {"ortho": true, "height": -1}}),
        json!({"camera": 5}),
    ] {
        let mut r = bad.clone();
        r["op"] = json!("view");
        assert_eq!(err_code(id, &r), "bad_args", "{bad}");
        assert!(bytes(id, &r).is_empty(), "failure is a zero-length buffer: {bad}");
    }
    cb_close(id);
}

#[test]
fn bundles_and_error_paths() {
    let id = open(&fzk());
    let all = bytes(id, &json!({"op": "view", "size": [64, 48]}));
    let parts = unpack(&all).unwrap();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[2].len(), 64 * 48 * 4);
    let only_ids = bytes(id, &json!({"op": "view", "size": [64, 48], "want": ["ids"]}));
    let parts = unpack(&only_ids).unwrap();
    assert_eq!(parts.len(), 2);
    let j: Value = serde_json::from_slice(parts[0]).unwrap();
    assert_eq!(j["parts"], json!(["json", "ids"]));

    // cb_call answers with the JSON and says where the bytes are
    let r = ok(id, &json!({"op": "view", "size": [64, 48]}));
    assert_eq!(r["binary"], true);
    assert_eq!(r["fetch_with"], "cb_call_bytes");
    assert!(r["png_bytes"].as_u64().unwrap() > 50);

    for (bad, why) in [
        (json!({"op": "view", "size": [1, 1]}), "size too small"),
        (json!({"op": "view", "size": [5000, 5000]}), "size too big"),
        (json!({"op": "view", "size": "big"}), "size not a pair"),
        (json!({"op": "view", "section": {"axis": "w", "at": 1}}), "bad axis"),
        (json!({"op": "view", "section": {"axis": "z"}}), "no at"),
        (json!({"op": "view", "section": {"axis": "z", "at": 1, "keep": "left"}}), "bad keep"),
        (json!({"op": "view", "want": ["gif"]}), "bad want"),
        (json!({"op": "view", "highlight": [{"guids": ["x"], "color": "red"}]}), "bad colour"),
        (json!({"op": "view", "openings": 5}), "bad openings"),
        (json!({"op": "view", "filter": 5}), "bad filter"),
        (json!({"op": "view_set"}), "no set"),
        (json!({"op": "view_set", "set": "diff", "a": 1, "b": 2}), "diff is phase 6"),
        (json!({"op": "view_set", "set": "carousel"}), "unknown set"),
        (json!({"op": "view_set", "set": "orbit", "frames": 1}), "too few frames"),
        (json!({"op": "view_set", "set": "sections", "axis": "q"}), "bad axis"),
    ] {
        assert_eq!(err_code(id, &bad), "bad_args", "{why}: {bad}");
        assert!(bytes(id, &bad).is_empty(), "{why}");
    }
    cb_close(id);
    // no session
    assert_eq!(err_code(0xdead_beef, &json!({"op": "view"})), "no_session");
    assert!(bytes(0xdead_beef, &json!({"op": "view"})).is_empty());
}

// ------------------------------------------------------ mesh_buffers

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn f32_at(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn f64_at(b: &[u8], at: usize) -> f64 {
    f64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

#[test]
fn mesh_buffers_are_a_self_consistent_binary() {
    let id = open(&fzk());
    let meta = ok(id, &json!({"op": "mesh_buffers", "openings": "ignore"}));
    let b = bytes(id, &json!({"op": "mesh_buffers", "openings": "ignore"}));
    assert_eq!(&b[..4], b"SKMB");
    assert_eq!(u32_at(&b, 4), 1, "version");
    let (n_el, n_v, n_i, n_l) = (u32_at(&b, 8) as usize, u32_at(&b, 12) as usize, u32_at(&b, 16) as usize, u32_at(&b, 20) as usize);
    assert_eq!(meta["elements"].as_u64().unwrap() as usize, n_el);
    assert_eq!(meta["vertices"].as_u64().unwrap() as usize, n_v);
    assert_eq!(meta["indices"].as_u64().unwrap() as usize, n_i);
    assert_eq!(n_l, 0, "an IFC model has no line segments");
    let rec = meta["record_bytes"].as_u64().unwrap() as usize;
    assert_eq!(rec, 112);
    assert_eq!(meta["bytes"].as_u64().unwrap() as usize, b.len());
    assert_eq!(b.len(), 48 + n_el * rec + n_v * 12 + n_i * 4 + n_l * 12, "exact size");
    let centre = [f64_at(&b, 24), f64_at(&b, 32), f64_at(&b, 40)];
    assert_eq!(meta["centre"], json!(centre));

    let pos_at = 48 + n_el * rec;
    let idx_at = pos_at + n_v * 12;
    let ids = meta["ids"].as_array().unwrap();
    let (mut sum_v, mut sum_i) = (0usize, 0usize);
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let mut seen = HashSet::new();
    for e in 0..n_el {
        let r = 48 + e * rec;
        let (eid, fv, vc, fi, ic) = (u32_at(&b, r) as usize, u32_at(&b, r + 4) as usize, u32_at(&b, r + 8) as usize, u32_at(&b, r + 12) as usize, u32_at(&b, r + 16) as usize);
        assert!(eid >= 1 && eid < ids.len() && seen.insert(eid), "ids are unique and name a GUID");
        assert!(!ids[eid].as_str().unwrap().is_empty());
        assert_eq!((fv, fi), (sum_v, sum_i), "records follow each other");
        assert_eq!(ic % 3, 0);
        sum_v += vc;
        sum_i += ic;
        for k in 0..ic {
            assert!((u32_at(&b, idx_at + (fi + k) * 4) as usize) < vc, "indices are local to the element");
        }
        let rgba: Vec<f32> = (0..4).map(|k| f32_at(&b, r + 32 + 4 * k)).collect();
        assert!(rgba.iter().all(|x| (0.0..=1.0).contains(x)), "{rgba:?}");
        let m: Vec<f32> = (0..16).map(|k| f32_at(&b, r + 48 + 4 * k)).collect();
        assert!(m.iter().all(|x| x.is_finite()));
        assert_eq!(&m[3], &0.0);
        assert_eq!(&m[15], &1.0);
        // world = matrix * local + centre must land inside the model's own box
        for v in 0..vc {
            let p = |k: usize| f32_at(&b, pos_at + (fv + v) * 12 + 4 * k) as f64;
            let (x, y, z) = (p(0), p(1), p(2));
            for a in 0..3 {
                let w = m[a] as f64 * x + m[4 + a] as f64 * y + m[8 + a] as f64 * z + m[12 + a] as f64 + centre[a];
                lo[a] = lo[a].min(w);
                hi[a] = hi[a].max(w);
            }
        }
    }
    assert_eq!((sum_v, sum_i), (n_v, n_i));
    let bb: Vec<f64> = meta["bbox"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    for a in 0..3 {
        assert!((lo[a] - bb[a]).abs() < 0.01 && (hi[a] - bb[3 + a]).abs() < 0.01, "axis {a}: {lo:?} {hi:?} vs {bb:?}");
    }

    // the same filters as view
    let only = ok(id, &json!({"op": "mesh_buffers", "filter": {"classes": ["IfcWindow"]}}));
    assert_eq!(only["elements"].as_u64().unwrap() as usize, guids_of(id, "IfcWindow").len());
    cb_close(id);
}

// ------------------------------------------------------------ drawings

#[test]
fn drawings_render_through_the_same_operations() {
    let id = open(&data("mep_dwg/SONSBEEK-V1 Sparingen.dwg"));
    let t = Instant::now();
    let p = view(id, json!({"size": [1000, 700]}));
    assert!(t.elapsed().as_secs_f64() < 5.0);
    assert_eq!(p.json["format"], "drawing");
    assert_eq!(p.json["camera"]["preset"], "top", "a flat drawing is looked at from above");
    assert!(p.json.get("verdict").is_none() && p.json["health"].is_null());
    let ink = p.share(|c| c != BACKGROUND);
    assert!((0.001..0.5).contains(&ink), "lines are drawn: {ink}");
    assert!(p.json["visible_count"].as_u64().unwrap() > 100);
    let ids = p.json["ids"].as_array().unwrap();
    assert_eq!(ids[0], "");
    assert!(ids[1].as_str().unwrap().len() >= 1, "drawings are named by handle");
    let sheet = view_set(id, json!({"set": "overview", "size": [200, 150]}));
    assert_eq!(sheet.json["frames"].as_array().unwrap().len(), 9);

    // things that exist for IFC models only say so
    assert_eq!(err_code(id, &json!({"op": "view", "filter": {"selector": "IfcWall"}})), "not_supported_for_format");
    assert_eq!(err_code(id, &json!({"op": "view", "color_by": "property:A.B"})), "not_supported_for_format");
    let meta = ok(id, &json!({"op": "mesh_buffers"}));
    assert_eq!(meta["kind"], "drawing");
    assert!(meta["line_vertices"].as_u64().unwrap() > 1000);
    cb_close(id);

    // filled faces and a solid in 3D
    let id = open(&data("dxf_features/3dface.dxf"));
    let p = view(id, json!({"size": [320, 240], "want": ["png"]}));
    assert!(p.share(|c| c != BACKGROUND) > 0.01);
    cb_close(id);
    let id = open(&data("dxf_features/3dsolids.dxf"));
    let p = view(id, json!({"size": [320, 240], "want": ["png"]}));
    assert_eq!(p.json["camera"]["preset"], "iso_ne", "3D content gets an axonometric view");
    assert!(p.share(|c| c != BACKGROUND) > 0.01);
    cb_close(id);
}
