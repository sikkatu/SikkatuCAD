// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// What a model looks like: colours by numbers with a scale, elements that are only a shadow, cuts in any direction, and
// what a screen groups the elements by. Everything goes through `cb_call` / `cb_call_bytes`, as the app and `cadtool` do.
use std::ffi::{CStr, CString};
use std::path::Path;

use cadbridge::raster::png::decode_png_rgb;
use cadbridge::view::unpack;
use cadbridge::{cb_call, cb_call_bytes, cb_close, cb_free_bytes, cb_free_string, cb_open};
use serde_json::{json, Value};

const BACKGROUND: [u8; 3] = [0xEE, 0xF1, 0xF5];
const CAP: [u8; 3] = [0x2B, 0x2F, 0x38];
/// The colours of the scale with a limit (`scale.rs`): well within it, near it, above it.
const LOW: [u8; 3] = [0xB5, 0xD5, 0xF1];
const NEAR: [u8; 3] = [0xF5, 0xB0, 0x31];
const ABOVE: [u8; 3] = [0xC8, 0x20, 0x1E];

fn take(p: *mut std::os::raw::c_char) -> String {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    cb_free_string(p);
    s
}

fn c(s: &str) -> CString {
    CString::new(s).unwrap()
}

struct Doc(u64);

impl Drop for Doc {
    fn drop(&mut self) {
        cb_close(self.0);
    }
}

struct Picture {
    json: Value,
    w: usize,
    rgb: Vec<u8>,
    ids: Vec<u32>,
}

impl Doc {
    fn open(rel: &str) -> Doc {
        Doc::at(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(rel))
    }

    fn at(path: &Path) -> Doc {
        let raw = take(cb_open(c(path.to_str().unwrap()).as_ptr()));
        Doc(raw.parse().unwrap_or_else(|_| panic!("{}: {raw}", path.display())))
    }

    fn fzk() -> Doc {
        Doc::open("data/ref_ifc/AC20-FZK-Haus.ifc")
    }

    /// The house of Sikkatu, its frame with numbers as a calculation would write them: 0.10, 0.20 ... 1.20 and again.
    fn calculated() -> (Doc, Vec<(String, f64)>) {
        let d = Doc::open("fixtures/sikkatu-house-b.ifc");
        let mut all = Vec::new();
        for class in ["IfcColumn", "IfcBeam"] {
            for (i, guid) in d.guids(class).into_iter().enumerate() {
                all.push((guid, (i % 12 + 1) as f64 / 10.0));
            }
        }
        let edits: Vec<Value> = all
            .iter()
            .map(|(g, x)| json!({"target": g, "action": "set_prop", "params": {"pset": "SKT_Analysis", "name": "Utilization", "value": x, "type": "IfcRatioMeasure"}}))
            .collect();
        d.ok(json!({"op": "edit_batch", "edits": edits}));
        (d, all)
    }

    fn call(&self, req: &Value) -> Value {
        serde_json::from_str(&take(cb_call(self.0, c(&req.to_string()).as_ptr()))).unwrap()
    }

    fn ok(&self, req: Value) -> Value {
        let v = self.call(&req);
        assert_eq!(v["ok"], true, "{req}: {v}");
        v["data"].clone()
    }

    fn refused(&self, req: Value) {
        let v = self.call(&req);
        assert_eq!(v["error"]["code"], "bad_args", "{req}: {v}");
    }

    fn guids(&self, selector: &str) -> Vec<String> {
        let r = self.ok(json!({"op": "find", "selector": selector}));
        r["items"].as_array().unwrap().iter().map(|i| i["guid"].as_str().unwrap().to_string()).collect()
    }

    fn parts(&self, req: &Value) -> Vec<Vec<u8>> {
        let buf = cb_call_bytes(self.0, c(&req.to_string()).as_ptr());
        assert!(!buf.ptr.is_null() && buf.len > 0, "{}", self.call(req));
        let b = unsafe { std::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec();
        cb_free_bytes(buf);
        unpack(&b).unwrap().into_iter().map(<[u8]>::to_vec).collect()
    }

    fn view(&self, mut req: Value) -> Picture {
        req["op"] = json!("view");
        let parts = self.parts(&req);
        let (w, _, rgb) = decode_png_rgb(&parts[1]).unwrap();
        let ids = parts[2].chunks(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
        Picture { json: serde_json::from_slice(&parts[0]).unwrap(), w, rgb, ids }
    }
}

impl Picture {
    fn px(&self, i: usize) -> [u8; 3] {
        [self.rgb[i * 3], self.rgb[i * 3 + 1], self.rgb[i * 3 + 2]]
    }

    fn count(&self, c: [u8; 3]) -> usize {
        (0..self.ids.len()).filter(|i| self.px(*i) == c).count()
    }

    fn guid(&self, i: usize) -> &str {
        self.json["ids"][self.ids[i] as usize].as_str().unwrap()
    }
}

fn labels(v: &Value) -> Vec<(String, u64)> {
    v["legend"].as_array().unwrap().iter().map(|l| (l["label"].as_str().unwrap().to_string(), l["count"].as_u64().unwrap())).collect()
}

const USE: &str = "property:SKT_Analysis.Utilization";

/// The numbers of a calculation: the scale of their limit comes by itself, and what has no number is a shadow.
#[test]
fn a_calculated_frame_is_coloured_by_how_much_it_is_loaded() {
    let (d, all) = Doc::calculated();
    let r = d.ok(json!({"op": "paint", "color_by": USE}));
    let n = |f: fn(f64) -> bool| all.iter().filter(|(_, x)| f(*x)).count() as u64;
    let rest = r["shown"].as_array().unwrap().iter().filter(|x| **x == 1).count() as u64;
    let want = [
        ("<= 0.5".to_string(), n(|x| x <= 0.5)), ("0.5 - 0.7".into(), n(|x| x > 0.5 && x <= 0.7)), ("0.7 - 0.9".into(), n(|x| x > 0.7 && x <= 0.9)),
        ("0.9 - 1".into(), n(|x| x > 0.9 && x <= 1.0)), ("> 1".into(), n(|x| x > 1.0)), ("(no value)".into(), rest),
    ];
    assert_eq!(labels(&r), want);
    let s = &r["scale"];
    assert_eq!((s["limit"].as_f64(), s["over"].as_u64(), s["max"].as_f64()), (Some(1.0), Some(n(|x| x > 1.0)), Some(1.2)));
    assert_eq!(s["title"], "Utilization");
    let largest = s["largest"].as_str().unwrap();
    assert!(all.iter().any(|(g, x)| g == largest && *x == 1.2));

    // every element in the colour of its row, and its own number beside it
    let nothing = d.guids("IfcSpace + IfcOpeningElement");
    let ids: Vec<&str> = r["ids"].as_array().unwrap().iter().map(|g| g.as_str().unwrap()).collect();
    for (i, guid) in ids[1..].iter().enumerate() {
        let own = all.iter().find(|(g, _)| g == guid).map(|x| x.1);
        assert_eq!(r["number"][i].as_f64(), own);
        let room_or_void = nothing.iter().any(|g| g == guid);
        assert_eq!(r["shown"][i], if own.is_some() { 2 } else if room_or_void { 0 } else { 1 });
        let row = own.map(|x| [0.5, 0.7, 0.9, 1.0].iter().filter(|b| x > **b).count());
        assert_eq!(r["row"][i].as_u64().map(|x| x as usize), row);
        if let Some(row) = row {
            assert_eq!(format!("#{:06x}", r["rgb"][i].as_u64().unwrap()), r["legend"][row]["color"]);
        }
    }

    // the picture: the frame is seen through the walls, the walls are there and hide nothing
    let p = d.view(json!({"color_by": USE, "camera": {"preset": "front"}, "legend": false}));
    let frame: usize = (0..p.ids.len()).filter(|i| p.ids[*i] != 0 && all.iter().any(|(g, _)| g == p.guid(*i))).count();
    assert!(frame > 5000, "{frame}");
    assert_eq!(p.ids.iter().filter(|id| **id != 0).count(), frame, "a shadow is no answer to what is under a pixel");
    let veil = (0..p.ids.len()).filter(|i| p.ids[*i] == 0 && p.px(*i) != BACKGROUND).count();
    assert!(veil > 20_000, "{veil}");
    let solid = d.view(json!({"color_by": USE, "camera": {"preset": "front"}, "no_value": "grey"}));
    let seen = |p: &Picture| (0..p.ids.len()).filter(|i| p.ids[*i] != 0 && all.iter().any(|(g, _)| g == p.guid(*i))).count();
    assert!(seen(&solid) < frame * 9 / 10, "behind grey walls the frame is hidden: {} of {frame}", seen(&solid));
    let alone = d.view(json!({"color_by": USE, "camera": {"preset": "front"}, "no_value": "hide", "legend": false}));
    assert!((0..alone.ids.len()).all(|i| alone.ids[i] != 0 || alone.px(i) == BACKGROUND));
}

#[test]
fn the_scale_is_what_the_request_says() {
    let (d, all) = Doc::calculated();
    let by = |scale: Value| d.ok(json!({"op": "paint", "color_by": USE, "scale": scale}));
    let own = by(json!({"title": "Load", "unit": "%", "breaks": [0.3, 0.6], "limit": 0.6}));
    assert_eq!(labels(&own).iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["<= 0.3", "0.3 - 0.6", "> 0.6", "(no value)"]);
    assert_eq!((own["scale"]["title"].as_str(), own["scale"]["unit"].as_str(), own["scale"]["breaks"].clone()), (Some("Load"), Some("%"), json!([0.3, 0.6])));
    let bare = by(json!({"breaks": [0.3, 0.6], "limit": false}));
    assert_eq!(labels(&bare).iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["<= 0.3", "0.3 - 0.6", "> 0.6", "(no value)"]);
    assert!(bare["scale"]["limit"].is_null() && bare["scale"]["over"].is_null());
    // no scale: the values one by one, as before
    let texts = by(json!(false));
    assert!(texts.get("scale").is_none() && texts.get("number").is_none());
    assert!(labels(&texts).iter().any(|l| l.0 == "0.1"));
    d.refused(json!({"op": "view", "color_by": USE, "scale": {"breaks": [2, 1]}}));
    d.refused(json!({"op": "paint", "color_by": USE, "no_value": "blue"}));
    d.refused(json!({"op": "paint", "color_by": "property:SKT_Element.id", "scale": true}));
    // the counts are of what the request shows
    let storey = d.ok(json!({"op": "storeys"}))["storeys"][0]["name"].clone();
    let part = d.ok(json!({"op": "paint", "color_by": USE, "filter": {"storey": storey}}));
    let shown: u64 = labels(&part).iter().filter(|l| l.0 != "(no value)").map(|l| l.1).sum();
    assert!(shown > 0 && shown < all.len() as u64, "{shown}");
}

/// The legend of a picture has the words of the request in their own letters: they were question marks once. The letters
/// here are of the fonts that the core brings along; Chinese ones come from the device, which need not have them.
#[test]
fn the_legend_is_not_only_for_latin_letters() {
    let d = Doc::open("fixtures/sikkatu-house-b.ifc");
    let beam = &d.guids("IfcBeam")[0];
    let of = |title: &str, unit: &str| d.view(json!({"color_by": "values", "values": {beam: 2.5}, "size": [480, 320], "scale": {"title": title, "unit": unit}})).rgb;
    let known = of("???", "?");
    for (title, unit) in [("Вес", "т"), ("Вид", "т"), ("แรง", "ต")] {
        assert!(of(title, unit) != known, "{title}");
    }
    assert!(of("Вес", "т") != of("Вид", "т"));
}

/// Numbers that a program sends with the request, without writing them into the model.
#[test]
fn values_come_with_the_request() {
    let d = Doc::open("fixtures/sikkatu-house-b.ifc");
    let beams = d.guids("IfcBeam");
    let r = d.ok(json!({"op": "paint", "color_by": "values", "values": {&beams[0]: 0.4, &beams[1]: 0.95, &beams[2]: 1.4, "nobody": 1}, "scale": {"limit": 1, "title": "N/Nu"}}));
    assert_eq!(r["unknown_guids"], json!(["nobody"]));
    assert_eq!(labels(&r)[..5].iter().map(|l| l.1).collect::<Vec<_>>(), [1, 0, 0, 1, 1]);
    let by_text = json!({"op": "paint", "color_by": "values", "values": {&beams[0]: "steel", &beams[1]: "steel", &beams[2]: "wood"}, "names": true});
    let texts = d.ok(by_text.clone());
    assert_eq!(labels(&texts)[..2], [("steel".to_string(), 2), ("wood".to_string(), 1)]);
    let flags: Vec<bool> = texts["legend"].as_array().unwrap().iter().map(|l| l["none"] == true).collect();
    assert_eq!(flags, [false, false, true]);
    let at = texts["ids"].as_array().unwrap().iter().position(|g| *g == beams[0]).unwrap() - 1;
    assert_eq!((texts["class"][at].as_str(), texts["storey"][at].is_string(), texts["name"][at].is_string()), (Some("IfcBeam"), true, true));
    // the same colours in one answer with the geometry, of one state of the model; and none when there is no such property
    let bundle = |paint: Value| -> Value { serde_json::from_slice(&d.parts(&json!({"op": "mesh_buffers", "bundle": true, "paint": paint}))[0]).unwrap() };
    assert_eq!(bundle(by_text)["paint"], texts);
    assert!(bundle(json!({"color_by": "property:SKT_Element.id", "scale": true}))["paint"].is_null());
    for wrong in [json!({}), json!({&beams[0]: 1, &beams[1]: "x"}), json!({&beams[0]: null}), json!([1]), Value::Null] {
        d.refused(json!({"op": "paint", "color_by": "values", "values": wrong}));
    }
}

/// Sizes and quantities are in metres whatever the file writes them in, and the model says what it can be coloured by.
#[test]
fn what_a_model_can_be_coloured_by() {
    let d = Doc::fzk();
    let r = d.ok(json!({"op": "paint", "color_by": "measure:thickness"}));
    assert_eq!(labels(&r)[..3].iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["0.2", "0.24", "0.3"]);
    assert_eq!(r["scale"]["unit"], "m");
    d.refused(json!({"op": "paint", "color_by": "measure:weight"}));

    let list = |d: &Doc| d.ok(json!({"op": "color_options"}))["properties"].as_array().unwrap().clone();
    let all = list(&d);
    let of = |path: &str| all.iter().find(|p| p["path"] == path).unwrap_or_else(|| panic!("{path}"));
    let u = of("Pset_WallCommon.ThermalTransmittance");
    assert_eq!((u["numbers"].as_bool(), u["min"].as_f64()), (Some(true), Some(0.4)), "{u}");
    // the file has a unit for this number under another name; with the right one it is written out
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/ref_ifc/AC20-FZK-Haus.ifc")).unwrap();
    let file = std::env::temp_dir().join(format!("sikkatu-look-units-{}.ifc", std::process::id()));
    std::fs::write(&file, text.replace(".THERMALCONDUCTANCEUNIT.", ".THERMALTRANSMITTANCEUNIT.")).unwrap();
    let units = Doc::at(&file);
    std::fs::remove_file(&file).unwrap();
    let r = units.ok(json!({"op": "paint", "color_by": "property:Pset_WallCommon.ThermalTransmittance", "scale": true}));
    assert_eq!(r["scale"]["unit"], "W/(m·K)");
    assert_eq!(of("Pset_BeamCommon.IsExternal")["numbers"], false);
    // the property of any set: a program writes one and the same into a set per class
    let every = of("*.ThermalTransmittance");
    let sets: Vec<&Value> = all.iter().filter(|p| p["name"] == "ThermalTransmittance" && p["set"] != "*").collect();
    assert_eq!(every["sets"].as_u64(), Some(sets.len() as u64));
    assert_eq!(every["count"].as_u64(), Some(sets.iter().map(|p| p["count"].as_u64().unwrap()).sum()));
    let r = d.ok(json!({"op": "paint", "color_by": "property:*.ThermalTransmittance", "scale": true}));
    assert_eq!(r["scale"]["count"], every["count"]);
    let texts = d.ok(json!({"op": "paint", "color_by": "property:*.IsExternal"}));
    assert_eq!(labels(&texts)[0].0, "FALSE");
    assert_eq!(labels(&d.ok(json!({"op": "paint", "color_by": "property:*.Nothing"}))).len(), 1);
    assert!(all.iter().all(|p| p.get("use_of_strength").is_none()));
    assert!(!all.iter().any(|p| p["set"] == "Pset_SpaceCommon"), "rooms are not on the screen");

    // millimetres in the file, metres here; and a name that is no path of the selector language
    let (house, frame) = Doc::calculated();
    let all = list(&house);
    let riser = all.iter().find(|p| p["path"] == "Pset_StairCommon.RiserHeight").unwrap();
    assert_eq!(riser["unit"], "m");
    assert!((riser["max"].as_f64().unwrap() - 0.1722).abs() < 1e-3, "{riser}");
    let r = house.ok(json!({"op": "paint", "color_by": "property:Pset_StairCommon.RiserHeight", "scale": true}));
    assert_eq!(r["scale"]["unit"], "m");
    assert!((r["scale"]["max"].as_f64().unwrap() - 0.1722).abs() < 1e-3, "{}", r["scale"]);
    let used = all.iter().find(|p| p["use_of_strength"] == true).unwrap();
    assert_eq!((used["path"].as_str(), used["count"].as_u64()), (Some("SKT_Analysis.Utilization"), Some(frame.len() as u64)));
    let beam = &house.guids("IfcBeam")[0];
    for (name, value, kind) in [("Mark no. (new)", json!("B-1"), "IfcLabel"), ("Max. M", json!(12.5), "IfcReal")] {
        let edit = json!({"op": "edit", "target": beam, "action": "set_prop", "params": {"pset": "My set/2", "name": name, "value": value, "type": kind}});
        house.ok(edit);
        let r = house.ok(json!({"op": "paint", "color_by": format!("property:My set/2.{name}")}));
        assert_eq!(labels(&r)[0].1, 1, "{name}: {r}");
    }
}

/// A cut across an axis and the same cut told by its normal are one picture; a slanted one keeps its side.
#[test]
fn a_cut_can_be_turned_any_way() {
    let d = Doc::fzk();
    let cam = json!({"azimuth": 200, "elevation": 30});
    let of = |section: Value| d.view(json!({"camera": cam, "section": section, "size": [480, 360]}));
    let across = of(json!({"axis": "y", "at": 5, "keep": "above"}));
    let normal = of(json!({"normal": [0, 2, 0], "at": 5, "keep": "above"}));
    assert_eq!(across.rgb, normal.rgb);
    assert_eq!(normal.json["section"], json!({"axis": "y", "at": 5.0, "keep": "above"}));
    assert!(across.count(CAP) > 300);

    // every shown point of a slanted cut lies on the kept side: seen from above, along the border no roof is beyond it
    let slanted = d.view(json!({"camera": {"preset": "top"}, "section": {"normal": [1, 1, 0], "at": 9}, "size": [480, 480]}));
    let whole = d.view(json!({"camera": {"preset": "top"}, "size": [480, 480]}));
    let (shown, all) = (slanted.ids.iter().filter(|i| **i != 0).count(), whole.ids.iter().filter(|i| **i != 0).count());
    assert!(shown > all / 5 && shown < all * 4 / 5, "{shown} of {all}");
    for wrong in [
        json!({"normal": [0, 0, 0], "at": 1}), json!({"normal": [1, 0], "at": 1}), json!({"axis": "x", "normal": [1, 0, 0], "at": 1}),
        json!({"normal": [1, 0, 0]}), json!([{"axis": "x", "at": 1}, {"axis": "y", "at": 1}, {"axis": "z", "at": 1}, {"axis": "z", "at": 2}]),
    ] {
        d.refused(json!({"op": "view", "section": wrong}));
    }
}

/// Two cuts at once: what is seen in each of them lies on its plane, with the layers of the walls there. The corner of the
/// two is where the rays of the eye meet the line that they share.
#[test]
fn two_cuts_open_a_corner() {
    let d = Doc::fzk();
    let cam = json!({"azimuth": 200, "elevation": 35});
    let of = |section: Value| d.view(json!({"camera": cam, "section": section, "filter": {"classes": ["IfcWallStandardCase", "IfcWall", "IfcSlab"]}, "fit": "all"}));
    let both = of(json!([{"axis": "y", "at": 5, "keep": "above"}, {"axis": "z", "at": 1.5}]));
    assert_eq!(both.json["section"].as_array().unwrap().len(), 2);
    let upright = of(json!({"axis": "y", "at": 5, "keep": "above"}));
    let level = of(json!({"axis": "z", "at": 1.5}));
    // a pixel of the double cut that is in the colour of a cut is so in one of the single ones or inside of both: the walls
    // cut level behind the upright cut, and the walls cut upright below the level one
    let (mut only_level, mut only_upright) = (0, 0);
    for i in 0..both.ids.len() {
        if both.px(i) == CAP {
            only_level += (level.px(i) == CAP && upright.px(i) != CAP) as usize;
            only_upright += (upright.px(i) == CAP && level.px(i) != CAP) as usize;
            assert!(both.ids[i] != 0);
        }
    }
    assert!(only_level > 500 && only_upright > 100, "{only_level} level, {only_upright} upright");
    assert!(both.count(CAP) < level.count(CAP) + upright.count(CAP));
    // the order of the planes does not matter
    let turned = of(json!([{"axis": "z", "at": 1.5}, {"axis": "y", "at": 5, "keep": "above"}]));
    assert_eq!(turned.rgb, both.rgb);
    assert_eq!(both.w, 1024);
}

/// The number stands on the cut face too, not the layers of the wall and not the dark colour of a cut.
#[test]
fn a_cut_shows_the_colour_of_the_number() {
    let (d, all) = Doc::calculated();
    let columns = d.guids("IfcColumn");
    let p = d.view(json!({"color_by": USE, "section": {"axis": "z", "at": 1.0}, "camera": {"preset": "top"}, "legend": false}));
    let mut seen = [false; 3];
    for i in 0..p.ids.len() {
        if p.ids[i] != 0 && columns.iter().any(|g| g == p.guid(i)) {
            let x = all.iter().find(|(g, _)| g == p.guid(i)).unwrap().1;
            for (k, (c, of)) in [(LOW, x <= 0.5), (NEAR, x > 0.9 && x <= 1.0), (ABOVE, x > 1.0)].into_iter().enumerate() {
                seen[k] |= of && p.px(i) == c;
                assert!(of || p.px(i) != c);
            }
        }
    }
    assert_eq!(seen, [true; 3]);
    assert_eq!(p.count(CAP), 0);
}

#[test]
fn a_pale_element_is_seen_through() {
    let d = Doc::fzk();
    let roof = d.guids("IfcSlab, PredefinedType=ROOF");
    let of = |filter: Value| d.view(json!({"camera": {"preset": "top"}, "filter": filter}));
    let (whole, pale, without) = (of(json!({})), of(json!({"pale_guids": roof})), of(json!({"hide_guids": roof})));
    assert!(whole.ids != without.ids);
    assert_eq!(pale.ids, without.ids, "what is under the pixel is what lies behind the shadow");
    assert!(pale.rgb != without.rgb && pale.rgb != whole.rgb);
    assert_eq!(of(json!({"pale_guids": ["nobody"]})).json["unknown_guids"], json!(["nobody"]));
}

/// The storeys and the kinds that the panel of the screen switches: in the same answer as the geometry, one entry for
/// every element of it.
#[test]
fn a_model_comes_with_its_groups() {
    let meta = |d: &Doc, groups: bool| -> Value { serde_json::from_slice(&d.parts(&json!({"op": "mesh_buffers", "bundle": true, "groups": groups}))[0]).unwrap() };
    let d = Doc::fzk();
    assert!(meta(&d, false).get("groups").is_none());
    let m = meta(&d, true);
    let g = &m["groups"];
    let n = m["ids"].as_array().unwrap().len() - 1;
    assert_eq!((g["by"].as_str(), g["kind"].as_array().unwrap().len(), g["storey"].as_array().unwrap().len()), (Some("kind"), n, n));
    let names: Vec<&str> = g["storeys"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Erdgeschoss", "Dachgeschoss"]);
    for (rows, of) in [("storeys", "storey"), ("kinds", "kind")] {
        for (k, row) in g[rows].as_array().unwrap().iter().enumerate() {
            let own = g[of].as_array().unwrap().iter().filter(|x| x.as_u64() == Some(k as u64)).count();
            assert_eq!(row["count"].as_u64(), Some(own as u64), "{row}");
        }
    }
    let kinds: Vec<&str> = g["kinds"].as_array().unwrap().iter().map(|k| k["kind"].as_str().unwrap()).collect();
    assert!(kinds.starts_with(&["wall", "slab", "roof", "window", "door"]), "{kinds:?}");
    let at = |guid: &str| m["ids"].as_array().unwrap().iter().position(|g| g == guid).unwrap() - 1;
    // the flight of a stair belongs to the stair and stands on its storey
    let flight = at(&d.guids("IfcStairFlight").first().cloned().unwrap_or_else(|| d.guids("IfcStair")[0].clone()));
    let kind = g["kind"][flight].as_u64().unwrap() as usize;
    assert_eq!(g["kinds"][kind]["kind"], "stair");
    assert!(g["storey"][flight].is_u64());

    let plan = Doc::open("fixtures/sikkatu-p01.dxf");
    let g = meta(&plan, true)["groups"].clone();
    assert_eq!(g["by"], "layer");
    assert!(g["kinds"].as_array().unwrap().iter().any(|k| k["kind"].as_str().unwrap().starts_with("SKT_")), "{g}");
    assert_eq!(plan.call(&json!({"op": "color_options"}))["error"]["code"], "not_supported_for_format");
    assert_eq!(plan.call(&json!({"op": "paint", "color_by": "measure:area"}))["error"]["code"], "not_supported_for_format");
    assert!(plan.ok(json!({"op": "paint", "color_by": "model"}))["rgb"].as_array().unwrap().len() > 3);
}
