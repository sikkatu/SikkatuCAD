// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Linetypes and colours of a drawing as the screen needs them: a standard linetype is added to the drawing when it is
// picked, every primitive of the scene carries the pattern it is drawn with (`lt`), the list for the picker, and the
// colour an edit gives an entity.
use std::sync::{Mutex, MutexGuard, OnceLock};

use cadbridge::api_global::{call, set_dir};
use serde_json::{json, Value};

static SERIAL: Mutex<()> = Mutex::new(());
static DIR: OnceLock<()> = OnceLock::new();

fn ask(v: Value) -> Value {
    let (_, body) = call(&v.to_string(), false);
    serde_json::from_str(&body).unwrap()
}

/// The directory and the sessions are global, so the tests run one by one, each on a clean slate.
fn setup(_tag: &str) -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    DIR.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("skt_line_types_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        set_dir(d.to_str().unwrap()).unwrap();
    });
    ask(json!({"op":"close_all"}));
    guard
}

fn new_drawing(units: &str) -> u64 {
    let r = ask(json!({"op":"new_dxf","units":units}));
    r["data"]["session"].as_u64().unwrap()
}

fn line(s: u64) -> String {
    let r = ask(json!({"op":"add","session":s,"type":"LINE","params":{"start":[0,0],"end":[10,0]}}));
    r["data"]["h"].as_str().unwrap().to_string()
}

fn prim(s: u64, h: &str) -> Value {
    let sc = ask(json!({"op":"scene","session":s}));
    sc["data"]["prims"].as_array().unwrap().iter().find(|p| p["h"] == h).cloned().expect("prim")
}

#[test]
fn a_standard_linetype_is_added_when_it_is_picked_and_the_scene_carries_its_pattern() {
    let _g = setup("a");
    let s = new_drawing("mm");
    let h = line(s);
    assert!(prim(s, &h).get("lt").is_none(), "a plain line is solid");
    let r = ask(json!({"op":"edit","session":s,"target":h,"action":"set_linetype","params":{"name":"dashed"}}));
    assert_eq!(r["ok"], true, "{r}");
    let p = prim(s, &h);
    assert_eq!(p["lt"], json!([12.7, -6.35]), "{p}");
    let g = ask(json!({"op":"get","session":s,"handle":h}));
    assert_eq!(g["data"]["linetype"], "DASHED", "{g}");
    let r = ask(json!({"op":"edit","session":s,"target":h,"action":"set_linetype","params":{"name":"NoSuchType"}}));
    assert_eq!(r["ok"], false);
    assert_eq!(r["error"]["code"], "bad_args");
    let r = ask(json!({"op":"edit","session":s,"target":h,"action":"set_linetype","params":{"name":"ByLayer"}}));
    assert_eq!(r["ok"], true, "{r}");
    assert!(prim(s, &h).get("lt").is_none(), "by layer on a layer without a pattern is solid again");
}

#[test]
fn the_lengths_follow_the_units_of_the_drawing_and_the_scales() {
    let _g = setup("b");
    let s = new_drawing("m");
    let h = line(s);
    ask(json!({"op":"edit","session":s,"target":h,"action":"set_linetype","params":{"name":"DASHED"}}));
    let lt = prim(s, &h)["lt"].clone();
    assert!((lt[0].as_f64().unwrap() - 0.0127).abs() < 1e-12, "{lt}");
    assert!((lt[1].as_f64().unwrap() + 0.00635).abs() < 1e-12, "{lt}");
}

#[test]
fn by_layer_takes_the_pattern_of_the_layer() {
    let _g = setup("c");
    let s = new_drawing("mm");
    let h = line(s);
    let r = ask(json!({"op":"edit","action":"add_layer","session":s,"params":{"name":"AXES","linetype":"CENTER","aci":1}}));
    assert_eq!(r["ok"], true, "{r}");
    ask(json!({"op":"edit","session":s,"target":h,"action":"set_layer","params":{"layer":"AXES"}}));
    let p = prim(s, &h);
    assert_eq!(p["lt"], json!([31.75, -6.35, 6.35, -6.35]), "{p}");
    assert_eq!(p["col"], 0xFF0000, "the colour of the layer, by layer: {p}");
}

#[test]
fn the_list_for_the_picker_moves_a_linetype_from_standard_to_the_drawing() {
    let _g = setup("d");
    let s = new_drawing("mm");
    let before = ask(json!({"op":"linetypes","session":s}));
    let std_names = |v: &Value| -> Vec<String> {
        v["data"]["standard"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap().to_string()).collect()
    };
    assert!(std_names(&before).contains(&"DASHED".to_string()), "{before}");
    let h = line(s);
    ask(json!({"op":"edit","session":s,"target":h,"action":"set_linetype","params":{"name":"DASHED"}}));
    let after = ask(json!({"op":"linetypes","session":s}));
    assert!(!std_names(&after).contains(&"DASHED".to_string()), "{after}");
    let have: Vec<&str> =
        after["data"]["drawing"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert!(have.contains(&"DASHED"), "{after}");
    assert!(have.contains(&"Continuous") || have.iter().all(|n| !n.eq_ignore_ascii_case("bylayer")), "{after}");
}

#[test]
fn colour_and_linetype_survive_a_save_and_a_reopen() {
    let _g = setup("e");
    let s = new_drawing("mm");
    let h = line(s);
    ask(json!({"op":"edit","session":s,"target":h,"action":"set_color","params":{"rgb":[0,200,50]}}));
    ask(json!({"op":"edit","session":s,"target":h,"action":"set_linetype","params":{"name":"HIDDEN"}}));
    let r = ask(json!({"op":"save_as_dxf","session":s,"file":"x.dxf"}));
    assert_eq!(r["ok"], true, "{r}");
    let o = ask(json!({"op":"open","file":"x.dxf"}));
    let s2 = o["data"]["session"].as_u64().unwrap();
    let sc = ask(json!({"op":"scene","session":s2}));
    let p = &sc["data"]["prims"][0];
    assert_eq!(p["col"], 51250, "{p}");
    assert_eq!(p["lt"], json!([6.35, -3.175]), "{p}");
}

#[test]
fn an_entity_colour_is_what_the_scene_reports_after_each_edit() {
    let _g = setup("f");
    let s = new_drawing("mm");
    let h = line(s);
    assert_eq!(prim(s, &h)["col"], 0xFFFFFF);
    ask(json!({"op":"edit","session":s,"target":h,"action":"set_color","params":{"aci":1}}));
    assert_eq!(prim(s, &h)["col"], 0xFF0000);
    ask(json!({"op":"edit","session":s,"target":h,"action":"set_color","params":{"aci":5}}));
    assert_eq!(prim(s, &h)["col"], 0x0000FF);
    ask(json!({"op":"edit","session":s,"target":h,"action":"set_color","params":{"rgb":[0,200,50]}}));
    assert_eq!(prim(s, &h)["col"], 0x00C832);
}

/// С24: the picture of `view` dashes a line by its linetype as the screen does. A line of Sikkatu's sheets on the layer
/// of axes (SKT_DASHDOT: 600 dash, 150 gap, a dot, 150 gap) 6000 mm long, seen at about 0.1 px a millimetre: along it
/// long dashes of about 60 px and dots of 2 px alternate, with gaps of about 15 px between them.
#[test]
fn a_view_dashes_a_dash_dot_axis_where_its_pattern_says() {
    use acadrust::entities::{EntityType, Line};
    use acadrust::tables::{Layer, LineType, LineTypeElement};
    use acadrust::types::Color;
    let _g = setup("dashdot");
    let mut doc = acadrust::CadDocument::new();
    doc.header.insertion_units = 4;
    let mut lt = LineType::new("SKT_DASHDOT");
    for len in [600.0, -150.0, 0.0, -150.0] {
        lt.add_element(if len < 0.0 { LineTypeElement::space(len) } else { LineTypeElement::dash(len) });
    }
    lt.pattern_length = 900.0;
    lt.handle = doc.allocate_handle();
    doc.line_types.add(lt).unwrap();
    let mut layer = Layer::new("AXIS");
    layer.color = Color::MAGENTA;
    layer.line_type = "SKT_DASHDOT".into();
    layer.handle = doc.allocate_handle();
    doc.layers.add(layer).unwrap();
    let mut e = EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 6000.0, 0.0, 0.0));
    e.common_mut().layer = "AXIS".into();
    doc.add_entity(e).unwrap();
    let bytes = acadrust::io::dxf::DxfWriter::new(&doc).write_to_vec().unwrap();
    let dir = std::env::temp_dir().join(format!("skt_line_types_{}", std::process::id()));
    std::fs::write(dir.join("axis.dxf"), bytes).unwrap();
    let (w, h) = (700usize, 60usize);
    let req = json!({"op":"view","file":"axis.dxf","size":[w,h],"camera":{"preset":"top"},"want":["ids"],"lineweights":false});
    let bytes = cadbridge::api_global::call_bytes(&req.to_string(), false);
    let mut parts: Vec<&[u8]> = Vec::new();
    let mut at = 0;
    while at + 4 <= bytes.len() {
        let n = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        parts.push(&bytes[at + 4..at + 4 + n]);
        at += 4 + n;
    }
    let ids: Vec<u32> = parts.last().expect("ids").chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let row = (0..h).max_by_key(|y| (0..w).filter(|x| ids[y * w + x] != 0).count()).unwrap();
    let ink: Vec<bool> = (0..w).map(|x| ids[row * w + x] != 0).collect();
    let first = ink.iter().position(|b| *b).expect("the axis is drawn");
    let last = ink.iter().rposition(|b| *b).unwrap();
    let mut runs: Vec<(bool, usize)> = Vec::new();
    for b in &ink[first..=last] {
        match runs.last_mut() {
            Some(r) if r.0 == *b => r.1 += 1,
            _ => runs.push((*b, 1)),
        }
    }
    let per_unit = (last - first) as f64 / 6000.0;
    assert!(per_unit > 0.07 && per_unit < 0.12, "{per_unit} px a millimetre");
    let dashes: Vec<usize> = runs.iter().filter(|r| r.0).map(|r| r.1).collect();
    let gaps: Vec<usize> = runs.iter().filter(|r| !r.0).map(|r| r.1).collect();
    assert!(dashes.len() >= 12, "dashes and dots along the axis: {runs:?}");
    let (long, dot) = (600.0 * per_unit, 2.0);
    for (k, d) in dashes.iter().enumerate().skip(1).take(dashes.len() - 2) {
        let want = if k % 2 == 0 { long } else { dot };
        assert!((*d as f64 - want).abs() <= 2.0, "run {k}: {d} px instead of {want:.1} ({runs:?})");
    }
    for g in &gaps {
        assert!((*g as f64 - 150.0 * per_unit).abs() <= 2.0, "a gap of {g} px instead of {:.1} ({runs:?})", 150.0 * per_unit);
    }
    let _ = std::fs::remove_file(dir.join("axis.dxf"));
}
