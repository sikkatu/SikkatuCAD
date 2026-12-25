// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// Two versions of a model or of a drawing: one edit is one entry, and what did not change is not told.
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

    fn fixture(name: &str) -> Doc {
        Doc::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name))
    }

    /// `None`: the sample is not on this computer; CI has it.
    fn sample(file: &str) -> Option<Doc> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(file);
        if path.is_file() {
            return Some(Doc::open(&path));
        }
        assert!(std::env::var_os("CI").is_none(), "{file}: run tests/data/fetch_samples.py");
        None
    }

    fn call(&self, mut request: Value) -> Value {
        request["session"] = json!(self.0);
        request["max_reply_bytes"] = json!(0);
        let request = CString::new(request.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(self.0, request.as_ptr()))).unwrap()
    }

    fn edit(&self, action: &str, target: Option<&str>, params: Value) {
        let mut request = json!({"op": "edit", "action": action, "params": params});
        if let Some(t) = target {
            request["target"] = json!(t);
        }
        let reply = self.call(request);
        assert_eq!(reply["ok"], json!(true), "{action}: {reply}");
    }

    /// What this one has that `old` had not.
    fn since(&self, old: &Doc) -> Value {
        self.compared(json!({"session": old.0}))
    }

    /// What was done to it since it was read from its file.
    fn unsaved(&self) -> Value {
        self.compared(json!({"saved": true}))
    }

    fn compared(&self, with: Value) -> Value {
        let reply = self.call(json!({"op": "compare", "with": with}));
        assert_eq!(reply["ok"], json!(true), "{reply}");
        let d = reply["data"].clone();
        assert_eq!(d["total"], json!(changes(&d).len()));
        assert_eq!(d["same"], json!(changes(&d).is_empty()));
        d
    }

    fn guid(&self, class: &str, name: &str) -> String {
        let found = self.call(json!({"op": "find", "selector": class}));
        let all = found["data"]["items"].as_array().unwrap_or_else(|| panic!("{found}"));
        all.iter().find(|e| e["name"] == name).unwrap_or_else(|| panic!("no {name}"))["guid"].as_str().unwrap().to_string()
    }
}

fn changes(d: &Value) -> &Vec<Value> {
    d["changes"].as_array().unwrap()
}

/// `kind name` of everything that stands under a change.
fn with(c: &Value) -> Vec<String> {
    let mut out: Vec<String> = c["with"].as_array().into_iter().flatten().map(|e| format!("{} {}", e["kind"].as_str().unwrap(), e["name"].as_str().unwrap_or("?"))).collect();
    out.sort();
    out
}

fn field<'a>(c: &'a Value, name: &str) -> &'a Value {
    c["what"].as_array().into_iter().flatten().find(|w| w["field"] == name).unwrap_or(&Value::Null)
}

fn close(v: &Value, wanted: f64) {
    assert!((v.as_f64().unwrap_or(f64::NAN) - wanted).abs() < 1e-3, "{v} is not {wanted}");
}

// ------------------------------------------------------------------------------------------------ models

/// Two releases of one house by Sikkatu, one wall moved by 200 mm between them. The walls that end at it are other
/// walls after that, its door went with it, two rooms have other areas: that is the edit of one wall.
#[test]
fn a_moved_wall_is_one_edit() {
    let (old, new) = (Doc::fixture("sikkatu-release-1.ifc"), Doc::fixture("sikkatu-release-2.ifc"));
    let d = new.since(&old);
    let all = changes(&d);
    assert_eq!(all.len(), 1, "{all:#?}");
    let wall = &all[0];
    assert_eq!((&wall["kind"], &wall["name"], &wall["class"]), (&json!("changed"), &json!("wal-15"), &json!("IfcWall")));
    close(&field(wall, "moved")["distance"], 0.2);
    assert_eq!(field(wall, "moved")["by"], json!([0.0, 0.2, 0.0]));
    close(&field(wall, "length")["old"], 3.3);
    close(&field(wall, "length")["new"], 3.55);
    assert_eq!(
        with(wall),
        ["added wal-52", "changed opn-2", "changed spc-1 Гостиная", "changed spc-3 Коридор", "changed wal-1", "changed wal-13", "changed wal-14", "removed wal-2"],
        "{wall:#}"
    );
    // the areas of the rooms are those that the file says
    let room = wall["with"].as_array().unwrap().iter().find(|e| e["name"] == "spc-1 Гостиная").unwrap();
    close(&field(room, "quantity")["old"], 24.3225);
    close(&field(room, "quantity")["new"], 25.015);
    assert_eq!(d["totals"], json!({"added": 1, "removed": 1, "changed": 7, "unchanged": 210}));

    // the other way round it is the same edit back
    let back = old.since(&new);
    assert_eq!(changes(&back).len(), 1);
    assert_eq!(field(&changes(&back)[0], "moved")["by"], json!([0.0, -0.2, 0.0]));
    // and nothing happened between a file and itself
    assert_eq!(new.unsaved()["same"], json!(true));
}

#[test]
fn edits_of_a_model_are_told_one_by_one() {
    let Some(m) = Doc::sample("ref_ifc/AC20-FZK-Haus.ifc") else { return };
    let wall = m.guid("IfcWall", "Wand-Int-ERDG-2");
    m.edit("move_normal", Some(&wall), json!({"by": 0.1}));
    let d = m.unsaved();
    assert_eq!(changes(&d).len(), 1, "{d:#}");
    assert_eq!(changes(&d)[0]["guid"], json!(wall));
    assert_eq!(with(&changes(&d)[0]), ["changed Innentuer-1"], "its door went with it");

    let window = m.guid("IfcWindow", "EG-Fenster-6");
    m.edit("delete", Some(&window), json!({}));
    let door = m.guid("IfcDoor", "Innentuer-2");
    m.edit("set_attr", Some(&door), json!({"name": "Name", "value": "Cellar door"}));
    let d = m.unsaved();
    let told: Vec<(&str, &str)> = changes(&d).iter().map(|c| (c["kind"].as_str().unwrap(), c["name"].as_str().unwrap())).collect();
    assert_eq!(told, [("changed", "Wand-Int-ERDG-2"), ("changed", "Cellar door"), ("removed", "EG-Fenster-6")]);
    let renamed = &field(&changes(&d)[1], "attribute");
    assert_eq!((&renamed["name"], &renamed["old"], &renamed["new"]), (&json!("Name"), &json!("Innentuer-2"), &json!("Cellar door")));
}

/// One property given to every wall is one edit, not thirteen.
#[test]
fn the_same_said_of_many_elements_is_one_edit() {
    let Some(m) = Doc::sample("ref_ifc/AC20-FZK-Haus.ifc") else { return };
    let found = m.call(json!({"op": "find", "selector": "IfcWall"}));
    let items: Vec<Value> = found["data"]["items"].as_array().unwrap().iter().map(|e| json!({"target": e["guid"], "pset": "Works", "name": "Fire", "value": "EI60"})).collect();
    let count = items.len();
    m.edit("set_prop_batch", None, json!({"items": items}));
    let d = m.unsaved();
    assert_eq!(changes(&d).len(), 1, "{d:#}");
    assert_eq!(1 + with(&changes(&d)[0]).len(), count);
    let p = field(&changes(&d)[0], "property");
    assert_eq!((&p["set"], &p["name"], &p["old"], &p["new"]), (&json!("Works"), &json!("Fire"), &Value::Null, &json!("EI60")));
}

/// An element that was written again under another `GlobalId` is the same element.
/// A slab with other bars in it is one line, whatever the number of bars: so many before, so many now.
#[test]
fn bars_are_told_by_the_concrete_that_they_lie_in() {
    let (old, new) = (Doc::fixture("rebar.ifc"), Doc::fixture("rebar.ifc"));
    // two bars go, and one of another place comes; a bar of the beam is moved
    for name in ["S0", "S1"] {
        new.edit("delete", Some(&new.guid("IfcReinforcingBar", name)), json!({}));
    }
    new.edit("move", Some(&new.guid("IfcReinforcingBar", "B0")), json!({"dz": 0.02}));
    let d = new.since(&old);
    let list = changes(&d);
    assert_eq!(list.len(), 2, "{d}");
    let of = |name: &str| list.iter().find(|c| c["name"] == json!(name)).unwrap_or_else(|| panic!("{name}: {d}"));
    let slab = of("Slab");
    assert_eq!((&slab["kind"], &slab["class"], &slab["what"]), (&json!("changed"), &json!("IfcReinforcingBar"), &json!([{"field": "bars", "diameter": 0.012, "old": 20, "new": 18}])));
    assert_eq!(slab["bars"].as_array().unwrap().len(), 2);
    let beam = of("Beam");
    assert_eq!((&beam["what"], &beam["storey"]), (&json!([{"field": "bars_changed", "count": 1}]), &json!("Level 1")));
    // a slab that goes with its bars is one edit, of the slab
    let gone = Doc::fixture("rebar.ifc");
    gone.edit("delete", Some(&gone.guid("IfcSlab", "Slab")), json!({}));
    let d = gone.since(&old);
    assert_eq!((changes(&d).len(), &changes(&d)[0]["class"]), (1, &json!("IfcSlab")), "{d}");
}

#[test]
fn a_new_number_alone_is_no_change() {
    let dir = Files::new("renumbered");
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-release-1.ifc")).unwrap();
    let old = Doc::fixture("sikkatu-release-1.ifc");
    let wall = old.guid("IfcWall", "wal-15");
    let new = Doc::open(&dir.write("new.ifc", &text.replace(&wall, "0000000000000000000abc")));
    let d = new.since(&old);
    assert_eq!((&d["same"], &d["renumbered"]), (&json!(true), &json!(1)), "{d:#}");
}

// ------------------------------------------------------------------------------------------------ drawings

struct Files(PathBuf);

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Files {
    fn new(name: &str) -> Files {
        let dir = std::env::temp_dir().join(format!("sikkatu-compare-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Files(dir)
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

enum Drawn {
    Line(&'static str, [f64; 4]),
    Circle(&'static str, [f64; 3]),
    Text(&'static str, [f64; 2], &'static str),
}
use Drawn::{Circle, Line, Text};

/// A drawing in millimetres with these objects, their handles from `first` on.
fn dxf(first: usize, all: &[Drawn]) -> String {
    let mut out = String::from("0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    for (i, d) in all.iter().enumerate() {
        let h = first + i;
        out += &match d {
            Line(l, [a, b, c, d]) => format!("0\nLINE\n5\n{h:X}\n100\nAcDbEntity\n8\n{l}\n100\nAcDbLine\n10\n{a}\n20\n{b}\n30\n0\n11\n{c}\n21\n{d}\n31\n0\n"),
            Circle(l, [x, y, r]) => format!("0\nCIRCLE\n5\n{h:X}\n100\nAcDbEntity\n8\n{l}\n100\nAcDbCircle\n10\n{x}\n20\n{y}\n30\n0\n40\n{r}\n"),
            Text(l, [x, y], s) => format!("0\nTEXT\n5\n{h:X}\n100\nAcDbEntity\n8\n{l}\n100\nAcDbText\n10\n{x}\n20\n{y}\n30\n0\n40\n250\n1\n{s}\n100\nAcDbText\n"),
        };
    }
    out + "0\nENDSEC\n0\nEOF\n"
}

/// A room of 12 by 9 metres, a wall across it at `x` with two walls that end at it, a column, a label.
fn plan(x: f64, label: &'static str) -> Vec<Drawn> {
    vec![
        Line("WALLS", [0.0, 0.0, 12000.0, 0.0]),
        Line("WALLS", [12000.0, 0.0, 12000.0, 9000.0]),
        Line("WALLS", [12000.0, 9000.0, 0.0, 9000.0]),
        Line("WALLS", [0.0, 9000.0, 0.0, 0.0]),
        Line("WALLS", [x, 0.0, x, 9000.0]),
        Line("WALLS", [x + 120.0, 0.0, x + 120.0, 9000.0]),
        Line("WALLS", [0.0, 4000.0, x, 4000.0]),
        Line("WALLS", [0.0, 4120.0, x, 4120.0]),
        Line("WALLS", [x + 120.0, 6000.0, 12000.0, 6000.0]),
        Line("WALLS", [x + 120.0, 6120.0, 12000.0, 6120.0]),
        Circle("COLUMNS", [9000.0, 3000.0, 200.0]),
        Text("LABELS", [1500.0, 1500.0], label),
    ]
}

/// Also when the program that wrote the second file gave out the handles anew and in another order.
#[test]
fn a_wall_moved_in_a_drawing_is_one_edit() {
    let dir = Files::new("wall");
    let old = Doc::open(&dir.write("old.dxf", &dxf(0x100, &plan(5000.0, "Kitchen"))));
    let mut anew = plan(5300.0, "Kitchen");
    anew.reverse();
    for (name, text, renumbered) in [("same.dxf", dxf(0x100, &plan(5300.0, "Kitchen")), false), ("anew.dxf", dxf(0x100, &anew), true)] {
        let d = Doc::open(&dir.write(name, &text)).since(&old);
        assert_eq!(changes(&d).len(), 1, "{name}: {d:#}");
        let wall = &changes(&d)[0];
        assert_eq!(field(wall, "moved")["by"], json!([300.0, 0.0, 0.0]), "{name}");
        let lengths: Vec<&Value> = wall["with"].as_array().unwrap().iter().map(|e| &field(e, "length")["new"]).collect();
        assert_eq!(lengths.iter().filter(|x| ***x == json!(5300.0)).count(), 2, "{name}: {lengths:?}");
        assert_eq!(lengths.iter().filter(|x| ***x == json!(6580.0)).count(), 2, "{name}: {lengths:?}");
        assert_eq!(d["totals"], json!({"added": 0, "removed": 0, "changed": 6, "unchanged": 6}), "{name}");
        assert_eq!(d["renumbered"].as_u64().unwrap() > 0, renumbered, "{name}");
    }
}

#[test]
fn a_drawing_written_anew_is_the_same_drawing() {
    let dir = Files::new("anew");
    let old = Doc::open(&dir.write("old.dxf", &dxf(0x100, &plan(5000.0, "Kitchen"))));
    let mut all = plan(5000.0, "Kitchen");
    all.reverse();
    let d = Doc::open(&dir.write("new.dxf", &dxf(0x400, &all))).since(&old);
    assert_eq!((&d["same"], &d["renumbered"]), (&json!(true), &json!(12)), "{d:#}");
}

#[test]
fn separate_edits_of_a_drawing_stay_separate() {
    let dir = Files::new("separate");
    let old = Doc::open(&dir.write("old.dxf", &dxf(0x100, &plan(5000.0, "Kitchen"))));
    let mut all = plan(5000.0, "Kitchen and hall");
    all[10] = Circle("COLUMNS", [9000.0, 3000.0, 250.0]);
    all.push(Line("WALLS", [7000.0, 7000.0, 8000.0, 7000.0]));
    all.push(Line("WALLS", [7000.0, 7120.0, 8000.0, 7120.0]));
    let d = Doc::open(&dir.write("new.dxf", &dxf(0x100, &all))).since(&old);
    let all = changes(&d);
    assert_eq!(all.len(), 3, "{d:#}");
    let text = all.iter().find(|c| c["type"] == "TEXT").unwrap();
    assert_eq!((&field(text, "text")["old"], &field(text, "text")["new"]), (&json!("Kitchen"), &json!("Kitchen and hall")));
    assert_eq!(field(text, "moved"), &Value::Null);
    let column = all.iter().find(|c| c["type"] == "CIRCLE").unwrap();
    assert_eq!((&field(column, "radius")["old"], &field(column, "radius")["new"]), (&json!(200.0), &json!(250.0)));
    let wall = all.iter().find(|c| c["kind"] == "added").unwrap();
    assert_eq!((wall["with"].as_array().unwrap().len(), &wall["box"]), (1, &json!([[7000.0, 7000.0], [8000.0, 7120.0]])), "two lines of one wall");
}

/// The title of a sheet and the scale of its viewport; the model that the viewport shows is not told again.
#[test]
fn a_sheet_is_compared_by_what_is_its_own() {
    let dir = Files::new("sheet");
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-s-dxf-probe.dxf")).unwrap();
    let new = text.replace("бумага, 1:50", "бумага, 1:100").replace("\r\n14850.0\r\n", "\r\n29700.0\r\n");
    let d = Doc::open(&dir.write("new.dxf", &new)).since(&Doc::fixture("sikkatu-s-dxf-probe.dxf"));
    let told: Vec<(&Value, &Value, &Value, &Value)> = changes(&d).iter().map(|c| (&c["type"], &c["layout"], &c["what"][0]["old"], &c["what"][0]["new"])).collect();
    let sheet = json!("A3");
    let title = (json!("Лист А3, бумага, 1:50"), json!("Лист А3, бумага, 1:100"));
    assert_eq!(told.len(), 2, "{d:#}");
    assert!(told.contains(&(&json!("TEXT"), &sheet, &title.0, &title.1)), "{d:#}");
    assert!(told.contains(&(&json!("VIEWPORT"), &sheet, &json!(50.0), &json!(100.0))), "{d:#}");
}

/// An old polyline is drawn line by line, the one that it is saved as in one go: it is the same polyline.
#[test]
fn an_old_polyline_saved_as_a_new_one_is_the_same() {
    let dir = Files::new("polyline");
    let vertex = |x: i32, y: i32| format!("0\nVERTEX\n8\n0\n10\n{x}\n20\n{y}\n30\n0\n");
    let old = format!("0\nSECTION\n2\nENTITIES\n0\nPOLYLINE\n5\n33\n8\n0\n66\n1\n70\n0\n{}{}{}0\nSEQEND\n8\n0\n0\nENDSEC\n0\nEOF\n", vertex(0, 0), vertex(100, 0), vertex(100, 50));
    let new = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n5\n33\n100\nAcDbEntity\n8\n0\n100\nAcDbPolyline\n90\n3\n70\n0\n10\n0\n20\n0\n10\n100\n20\n0\n10\n100\n20\n50\n0\nENDSEC\n0\nEOF\n";
    let (old, new) = (Doc::open(&dir.write("old.dxf", &old)), Doc::open(&dir.write("new.dxf", new)));
    let d = new.since(&old);
    assert_eq!((&d["same"], &d["totals"]["unchanged"]), (&json!(true), &json!(1)), "{d:#}");
}

/// A real drawing of 6375 objects, one line moved in it; and the same drawing saved in the other format.
#[test]
fn a_line_moved_in_a_dwg_and_the_same_in_the_dxf_of_it() {
    let Some(d) = Doc::sample("mep_dwg/SONSBEEK-BG Water+Gas+CV.dwg") else { return };
    let dir = Files::new("dwg");
    for (name, op) in [("again.dxf", "save_as_dxf"), ("again.dwg", "save_as_dwg")] {
        let path = dir.0.join(name);
        let saved = d.call(json!({"op": op, "path": path}));
        assert_eq!(saved["ok"], json!(true), "{saved}");
        let c = Doc::open(&path).since(&d);
        assert_eq!(c["same"], json!(true), "{name}: {c:#}");
    }
    d.edit("move", Some("96E"), json!({"dx": 0.5, "dy": 0}));
    let c = d.unsaved();
    assert_eq!(changes(&c).len(), 1);
    assert_eq!((&changes(&c)[0]["h"], &field(&changes(&c)[0], "moved")["by"]), (&json!("96E"), &json!([0.5, 0.0, 0.0])));
}

// ------------------------------------------------------------------------------------------------ requests

#[test]
fn a_request_that_cannot_be_answered_says_why() {
    let (model, drawing) = (Doc::fixture("sikkatu-release-1.ifc"), Doc::fixture("sikkatu-p01.dxf"));
    let code = |d: &Doc, r: Value| d.call(r)["error"]["code"].as_str().unwrap_or("none").to_string();
    assert_eq!(code(&model, json!({"op": "compare", "with": drawing.0})), "not_supported_for_format");
    assert_eq!(code(&model, json!({"op": "compare"})), "bad_args");
    assert_eq!(code(&model, json!({"op": "compare", "with": {"session": 987_654}})), "no_session");
    assert_eq!(code(&model, json!({"op": "compare", "with": model.0, "tolerance": -1})), "bad_args");
    assert_eq!(code(&drawing, json!({"op": "compare", "with": drawing.0, "tolerance": "much"})), "bad_args");
}
