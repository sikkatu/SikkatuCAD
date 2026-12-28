// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The sheets of a model with frames and title blocks: their sizes on paper, what is written on them, what a person has done
// to them when the model changes, and the title block of one's own organisation.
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
        let r = take(cb_open(CString::new(path.to_str().unwrap()).unwrap().as_ptr()));
        Doc(r.parse().unwrap_or_else(|_| panic!("{path:?}: {r}")))
    }

    fn ask(&self, r: Value) -> Value {
        let c = CString::new(r.to_string()).unwrap();
        serde_json::from_str(&take(cb_call(self.0, c.as_ptr()))).unwrap()
    }

    #[track_caller]
    fn call(&self, r: Value) -> Value {
        let v = self.ask(r.clone());
        assert_eq!(v["ok"], json!(true), "{r}: {v}");
        v["data"].clone()
    }

    #[track_caller]
    fn refused(&self, r: Value) -> String {
        let v = self.ask(r.clone());
        assert_eq!(v["ok"], json!(false), "{r}: {v}");
        v["error"]["reason"].as_str().unwrap_or_else(|| panic!("no reason: {v}")).to_string()
    }

    fn texts(&self) -> Vec<String> {
        let s = self.call(json!({"op": "scene"}));
        s["prims"].as_array().unwrap().iter().filter(|p| p["k"] == "TEXT").map(|p| p["s"].as_str().unwrap().to_string()).collect()
    }
}

fn file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(name)
}

/// A folder of the test's own that goes with it.
struct Desk(PathBuf);

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn desk(name: &str) -> Desk {
    let d = std::env::temp_dir().join(format!("sikkatu-sheets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Desk(d)
}

impl Desk {
    /// The set of `m` as files, and the reply without their texts.
    #[track_caller]
    fn make(&self, m: &Doc, request: Value) -> (Value, Vec<PathBuf>) {
        let mut ask = json!({"op": "sheet_set"});
        ask.as_object_mut().unwrap().extend(request.as_object().unwrap().clone());
        let mut r = m.call(ask);
        let mut out = Vec::new();
        for s in r["sheets"].as_array_mut().unwrap() {
            let path = self.0.join(s["file"].as_str().unwrap());
            std::fs::write(&path, s.as_object_mut().unwrap().remove("text").unwrap().as_str().unwrap()).unwrap();
            out.push(path);
        }
        (r, out)
    }
}

fn stamp() -> Value {
    json!({"code": "2345-12", "object": "House by the lake", "building": "Main building", "organisation": "Studio", "people": [{"role": "Разраб.", "name": "Ivanov"}, {"role": "Проверил", "name": "Petrova"}]})
}

fn codes(sheet: &Value) -> Vec<&str> {
    sheet["problems"].as_array().unwrap().iter().map(|p| p["code"].as_str().unwrap()).collect()
}

/// What a person has added, changed and deleted on a sheet.
fn hand(sheet: &Value) -> [u64; 3] {
    ["added", "changed", "deleted"].map(|k| sheet["by_hand"][k].as_u64().unwrap())
}

/// The horizontal and vertical lines of a page of a PDF, millimetres from its lower left corner: x, y, x, y and their width.
fn lines_on_paper(pdf: &Path, page: usize) -> Vec<[f64; 5]> {
    let made = Doc(0).call(json!({"op": "new_dxf", "pdf": {"path": pdf, "page": page, "scale": 1}}));
    let d = Doc(made["session"].as_u64().unwrap());
    let s = d.call(json!({"op": "scene"}));
    let mut out = Vec::new();
    for p in s["prims"].as_array().unwrap() {
        if !["LINE", "POLY"].contains(&p["k"].as_str().unwrap()) {
            continue;
        }
        let at: Vec<f64> = p["p"].as_array().unwrap().iter().filter_map(Value::as_f64).collect();
        let points: Vec<[f64; 2]> = at.chunks(3).map(|c| [c[0], c[1]]).collect();
        let w = p["lw"].as_f64().unwrap_or(0.0);
        for q in points.windows(2) {
            out.push([q[0][0].min(q[1][0]), q[0][1].min(q[1][1]), q[0][0].max(q[1][0]), q[0][1].max(q[1][1]), w]);
        }
    }
    out
}

/// Whether the lines cover the piece from `a` to `b` of a straight line, to a tenth of a millimetre.
fn drawn(lines: &[[f64; 5]], a: [f64; 2], b: [f64; 2]) -> bool {
    let across = (a[1] - b[1]).abs() < 1e-9;
    let (i, j) = if across { (0, 1) } else { (1, 0) };
    let (from, to) = (a[i].min(b[i]), a[i].max(b[i]));
    let mut on: Vec<(f64, f64)> = lines.iter().filter(|l| (l[j] - a[j]).abs() <= 0.1 && (l[j + 2] - a[j]).abs() <= 0.1).map(|l| (l[i], l[i + 2])).collect();
    on.sort_by(|p, q| p.0.total_cmp(&q.0));
    let mut at = from;
    for (p, q) in on {
        if p <= at + 0.1 {
            at = at.max(q);
        }
    }
    at >= to - 0.1
}

/// The sizes are those of forms 3, 1 and 2 of ГОСТ Р 21.101-2026, written down here once more and not taken from the program.
#[test]
fn the_frame_and_the_title_block_have_the_sizes_of_the_standard_in_the_pdf() {
    let d = desk("sizes");
    let (r, files) = d.make(&Doc::open(&file("data/ref_ifc/AC20-FZK-Haus.ifc")), json!({"stamp": stamp()}));
    assert_eq!(r["total"], 3, "{r}");
    let pdf = d.0.join("set.pdf");
    let told = Doc(0).call(json!({"op": "sheets_pdf", "drawings": files, "path": pdf}));
    assert_eq!(told["pages_total"], 3, "{told}");
    for page in 1..=3 {
        let l = lines_on_paper(&pdf, page);
        // A3 across, 20 mm at the left and 5 mm at the other sides
        for (a, b) in [([20.0, 5.0], [415.0, 5.0]), ([415.0, 5.0], [415.0, 292.0]), ([20.0, 292.0], [415.0, 292.0]), ([20.0, 5.0], [20.0, 292.0])] {
            assert!(drawn(&l, a, b), "page {page}: the frame {a:?} {b:?}");
        }
        // form 3: 185 by 55, from the lower right corner of the frame
        let at = |x: f64, y: f64| [415.0 - 185.0 + x, 5.0 + y];
        let mut missing = Vec::new();
        for (a, b) in [
            ((0.0, 0.0), (0.0, 55.0)), ((0.0, 55.0), (185.0, 55.0)),
            // the columns of the changes, and those of the names under them
            ((10.0, 30.0), (10.0, 55.0)), ((20.0, 0.0), (20.0, 55.0)), ((30.0, 30.0), (30.0, 55.0)), ((40.0, 0.0), (40.0, 55.0)), ((55.0, 0.0), (55.0, 55.0)), ((65.0, 0.0), (65.0, 55.0)),
            // the designation, the object, the building, the name of the sheet
            ((65.0, 45.0), (185.0, 45.0)), ((0.0, 30.0), (185.0, 30.0)), ((65.0, 15.0), (185.0, 15.0)),
            // stage, sheet, sheets
            ((135.0, 0.0), (135.0, 30.0)), ((150.0, 15.0), (150.0, 30.0)), ((165.0, 15.0), (165.0, 30.0)), ((135.0, 25.0), (185.0, 25.0)),
        ] {
            if !drawn(&l, at(a.0, a.1), at(b.0, b.1)) {
                missing.push((a, b));
            }
        }
        for row in 1..11 {
            let y = f64::from(row) * 5.0;
            if !drawn(&l, at(0.0, y), at(65.0, y)) {
                missing.push(((0.0, y), (65.0, y)));
            }
        }
        // the margin: 5 and 7 mm wide, 25, 35 and 25 mm high
        for x in [8.0, 13.0] {
            if !drawn(&l, [x, 5.0], [x, 90.0]) {
                missing.push(((x, 5.0), (x, 90.0)));
            }
        }
        for y in [5.0, 30.0, 65.0, 90.0] {
            if !drawn(&l, [8.0, y], [20.0, y]) {
                missing.push(((8.0, y), (20.0, y)));
            }
        }
        assert!(missing.is_empty(), "page {page} lacks {missing:?}");
    }
    // the list of the sheets on the first page: 15, 140 and 30 mm wide, a head of 15 mm and rows of 8 mm
    let l = lines_on_paper(&pdf, 1);
    let across = l.iter().filter(|q| (q[3] - q[1]).abs() < 0.05 && q[0] > 20.5 && q[1] < 291.0).map(|q| (q[0], q[1]));
    let (x, y) = across.max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.total_cmp(&a.0))).expect("a table");
    assert!(drawn(&l, [x, y], [x + 185.0, y]));
    for dx in [0.0, 15.0, 155.0, 185.0] {
        assert!(drawn(&l, [x + dx, y - 39.0], [x + dx, y]), "a column at {dx}");
    }
    for dy in [15.0, 23.0, 31.0, 39.0] {
        assert!(drawn(&l, [x, y - dy], [x + 185.0, y - dy]), "a row at {dy}");
    }
}

#[test]
fn no_word_lies_on_another_or_outside_the_frame() {
    let d = desk("words");
    // rooms without names are the model's own, and are told; everything else is in order
    for (name, unnamed) in [("data/ref_ifc/AC20-FZK-Haus.ifc", 0), ("fixtures/sikkatu-house-b.ifc", 0), ("fixtures/rebar.ifc", 0)] {
        for lang in ["ru", "en", "zh", "es", "th"] {
            let mut s = stamp();
            s["customer"] = json!("The city, department of building");
            s["object"] = json!("A house for one family with a garage and a workshop, Garden street 7, the city of Tver");
            let (r, files) = d.make(&Doc::open(&file(name)), json!({"stamp": s, "lang": lang}));
            let all: Vec<&str> = r["sheets"].as_array().unwrap().iter().flat_map(codes).collect();
            assert_eq!(all.iter().filter(|c| **c != "room_no_name").count(), 0, "{name} {lang}: {r}");
            assert_eq!(all.len(), unnamed, "{name} {lang}: {r}");
            // the finished file says the same of itself
            for f in &files {
                let v = Doc::open(f).call(json!({"op": "sheet_check"}));
                assert_eq!((v["sheet"].clone(), v["own"].clone(), codes(&v).len()), (json!(true), json!(true), 0), "{f:?}: {v}");
            }
        }
    }
}

#[test]
fn sheets_are_numbered_through_and_documents_have_numbers_after_a_point() {
    let d = desk("numbers");
    let m = Doc::open(&file("data/ref_ifc/AC20-FZK-Haus.ifc"));
    let (r, files) = d.make(&m, json!({"stamp": stamp(), "zero": 153.25, "notes": ["Walls are of brick."], "attached": [{"designation": "2345-12-АР.С", "name": "List of windows"}]}));
    let s = r["sheets"].as_array().unwrap();
    assert_eq!(s.iter().map(|x| x["file"].as_str().unwrap()).collect::<Vec<_>>(), ["2345-12-АР-1.dxf", "2345-12-АР-2.dxf", "2345-12-АР-3.dxf"]);
    assert_eq!(s.iter().map(|x| x["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Общие данные", "План на отм. 0,000", "План на отм. +2,700"]);
    assert_eq!((s[1]["paper"].clone(), s[1]["scale"].clone()), (json!("A3"), json!(75.0)), "the largest scale that goes on an A3");
    let t: Vec<Vec<String>> = files.iter().map(|f| Doc::open(f).texts()).collect();
    let has = |i: usize, w: &str| t[i].iter().any(|x| x == w);
    for w in ["Общие данные", "План на отм. 0,000", "План на отм. +2,700", "Прилагаемые документы", "2345-12-АР.С", "List of windows", "1 За отметку 0,000 принята абсолютная отметка 153,250.", "2 Размеры даны в миллиметрах, отметки в метрах.", "3 Walls are of brick."] {
        assert!(has(0, w), "{w} is not on {:?}", t[0]);
    }
    for i in 0..3 {
        assert!(["2345-12-АР", "House by the lake", "Main building", "Studio", "Ivanov", "Petrova", "Р", "Формат A3"].iter().all(|w| has(i, w)), "{:?}", t[i]);
    }
    // nobody signs and no day is made up; the scale is not written on the drawings of a building
    assert!(t.iter().flatten().all(|x| !x.contains("2026") && !x.contains("1:75")), "{t:?}");

    // each sheet a document of its own: neither the number of the sheet nor a set of them
    let (r, files) = d.make(&m, json!({"stamp": stamp(), "documents": true}));
    let s = r["sheets"].as_array().unwrap();
    assert_eq!((s[2]["file"].clone(), r["problems"].clone()), (json!("2345-12-АР.3.dxf"), json!(0)), "{r}");
    let t = Doc::open(&files[0]).texts();
    assert!(t.contains(&"2345-12-АР.1".into()) && t.contains(&"Ведомость документов основного комплекта рабочих чертежей 2345-12-АР".into()), "{t:?}");

    // the same request makes the same bytes
    let bytes = |f: &[PathBuf]| f.iter().map(|p| std::fs::read(p).unwrap()).collect::<Vec<_>>();
    let one = bytes(&files);
    assert_eq!(one, bytes(&d.make(&m, json!({"stamp": stamp(), "documents": true})).1));
}

#[test]
fn what_is_not_known_stays_empty_and_is_told() {
    let d = desk("empty");
    let m = Doc::open(&file("fixtures/sikkatu-house-b.ifc"));
    let (r, _) = d.make(&m, json!({"what": ["plans"]}));
    for s in r["sheets"].as_array().unwrap() {
        let empty: Vec<&str> = s["problems"].as_array().unwrap().iter().filter(|p| p["code"] == "empty_graph").map(|p| p["graph"].as_str().unwrap()).collect();
        assert!(empty.contains(&"1") && empty.contains(&"9"), "{s}");
    }
    assert_eq!(r["sheets"][0]["file"], "sheet-1.dxf");
    // the model says what the house is called, unless the person has emptied that graph
    let (_, files) = d.make(&m, json!({"what": ["plans"], "stamp": {"building": "", "stage": ""}}));
    let t = Doc::open(&files[0]).texts();
    assert_eq!((t.iter().filter(|x| *x == "house-b").count(), t.contains(&"Р".into())), (1, false), "{t:?}");
    for (more, reason) in [
        (json!({"paper": "A4"}), "no_such_paper"),
        (json!({"scale": 0}), "param_out_of_range"),
        (json!({"height": 40}), "param_out_of_range"),
        (json!({"storeys": ["cellar"]}), "param_bad_value"),
        (json!({"paper": "A3", "scale": 20}), "sheet_too_small"),
        (json!({"what": ["bars"]}), "nothing_for_sheets"),
        (json!({"stamp_file": {"path": file("fixtures/sikkatu-p01.dxf")}}), "stamp_no_attributes"),
        (json!({"old": [{"path": file("fixtures/sikkatu-p01.dxf")}]}), "sheet_no_memory"),
    ] {
        let mut ask = json!({"op": "sheet_set"});
        ask.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        assert_eq!(m.refused(ask), reason, "{more}");
    }
}

/// Each thing that is wrong with a sheet has a word of its own, and the place where it is.
#[test]
fn what_is_wrong_with_a_sheet_is_found() {
    let d = desk("wrong");
    let text = std::fs::read_to_string(file("fixtures/sikkatu-house-b.ifc")).unwrap();
    let line = text.lines().find(|l| l.contains("=IFCSPACE(")).unwrap();
    let mut parts: Vec<&str> = line.split(',').collect();
    // the name and the long name
    parts[2] = "$";
    parts[7] = "$";
    let path = d.0.join("unnamed.ifc");
    std::fs::write(&path, text.replace(line, &parts.join(","))).unwrap();
    let (r, files) = d.make(&Doc::open(&path), json!({"stamp": stamp()}));
    assert_eq!(codes(&r["sheets"][1]), ["room_no_name"], "{r}");
    assert_eq!(r["problems"], 1);

    let s = Doc::open(&files[1]);
    let find = |t: &str| s.call(json!({"op": "find_text", "text": t}))["hits"][0].clone();
    let (petrova, ivanov) = (find("Petrova"), find("Ivanov"));
    let add = |text: &str, at: Value, height: f64| s.call(json!({"op": "edit", "target": null, "action": "add", "params": {"type": "TEXT", "geom": {"at": at, "height": height, "text": text}}}));
    add("over it", json!([petrova["bbox"][0], petrova["bbox"][1]]), 180.0);
    add("see sheet 9", json!([3000, 21000]), 200.0);
    add("out", json!([-900, 9000]), 200.0);
    s.call(json!({"op": "edit", "target": find("Studio")["h"], "action": "delete"}));
    let v = s.call(json!({"op": "sheet_check"}));
    let of = |code: &str| v["problems"].as_array().unwrap().iter().filter(|p| p["code"] == code).cloned().collect::<Vec<_>>();
    let on = &of("word_on_word")[0];
    let pair = [on["text"].as_str().unwrap(), on["other"].as_str().unwrap()];
    assert!(pair.contains(&"over it") && pair.contains(&"Petrova") && !pair.contains(&ivanov["text"].as_str().unwrap_or("Ivanov")), "{v}");
    assert_eq!((of("no_such_sheet")[0]["sheet"].clone(), of("word_outside")[0]["text"].clone(), of("empty_graph")[0]["graph"].clone()), (json!(9), json!("out"), json!("9")), "{v}");
    assert!(on["at"].is_array());
    // a drawing that is no sheet at all
    let plain = Doc::open(&file("fixtures/title-block.dxf")).call(json!({"op": "sheet_check"}));
    assert_eq!((plain["sheet"].clone(), codes(&plain)), (json!(false), vec!["no_frame"]));
}

/// A person writes on a sheet, moves a word and deletes another; then the model changes.
#[test]
fn a_sheet_that_the_model_has_outgrown_keeps_what_a_person_did() {
    let d = desk("again");
    let m = Doc::open(&file("fixtures/sikkatu-house-b.ifc"));
    let (_, files) = d.make(&m, json!({"stamp": stamp()}));
    let old: Vec<Value> = files.iter().map(|f| json!({"path": f})).collect();
    let r = m.call(json!({"op": "sheet_set", "old": old, "dry": true}));
    for s in r["sheets"].as_array().unwrap() {
        assert_eq!((s["state"].clone(), hand(s), s.get("text")), (json!("same"), [0, 0, 0], None), "{s}");
    }

    let plan = Doc::open(&files[1]);
    let words = plan.call(json!({"op": "find_text", "text": "House by the lake"}));
    let object = words["hits"][0]["h"].as_str().unwrap_or_else(|| panic!("{words}")).to_string();
    let level = plan.call(json!({"op": "find_text", "text": "Petrova"}))["hits"][0]["h"].as_str().unwrap().to_string();
    plan.call(json!({"op": "edit", "target": null, "action": "add", "params": {"type": "TEXT", "geom": {"at": [2000, 2000], "height": 250, "text": "ask the owner"}}}));
    plan.call(json!({"op": "edit", "target": object, "action": "move", "params": {"dx": 100, "dy": 0}}));
    plan.call(json!({"op": "edit", "target": level, "action": "delete"}));
    let moved = words["hits"][0]["bbox"][0].as_f64().unwrap() + 100.0;
    plan.call(json!({"op": "save_as_dxf", "path": files[1], "overwrite": true}));

    // the same model: the sheet is not out of date for what was written on it
    let r = m.call(json!({"op": "sheet_set", "old": old, "dry": true}));
    let s = &r["sheets"][1];
    assert_eq!((s["state"].clone(), hand(s)), (json!("same"), [1, 1, 1]), "{s}");

    let window = m.call(json!({"op": "find", "selector": "IfcWindow"}))["items"][0]["guid"].clone();
    m.call(json!({"op": "edit", "target": window, "action": "resize_opening", "params": {"width": 0.77}}));
    let r = m.call(json!({"op": "sheet_set", "old": old, "dry": true}));
    let changed: Vec<&Value> = r["sheets"].as_array().unwrap().iter().filter(|s| s["state"] == "changed").collect();
    // the windows are numbered through the house: the other storey has another mark at most
    assert_eq!(changed[0]["no"], 2, "{r}");
    assert!(changed[0]["words_now"].as_array().unwrap().iter().any(|w| w.as_str().unwrap().starts_with("770")), "{}", changed[0]);
    assert!(changed[1..].iter().all(|s| s["words_now"].as_array().unwrap().iter().all(|w| w.as_str().unwrap().starts_with("ОК-"))), "{r}");

    let (_, again) = d.make(&m, json!({"old": old}));
    let new = Doc::open(&again[1]);
    let t = new.texts();
    assert!(t.contains(&"ask the owner".into()) && !t.contains(&"Petrova".into()) && t.contains(&"2345-12-АР".into()), "{t:?}");
    let at = |d: &Doc| d.call(json!({"op": "find_text", "text": "House by the lake"}))["hits"][0]["bbox"][0].as_f64().unwrap();
    assert!((at(&new) - moved).abs() < 1e-6, "the word stays where the person has put it");
    // brought up to date it is as the model is, with the same work of the person on it
    let old: Vec<Value> = again.iter().map(|f| json!({"path": f})).collect();
    let r = m.call(json!({"op": "sheet_set", "old": old, "dry": true}));
    assert!(r["sheets"].as_array().unwrap().iter().all(|s| s["state"] == "same"), "{r}");
    assert_eq!(r["sheets"][1]["by_hand"]["added"], 1, "{r}");
}

/// A DWG keeps the memory of a sheet too: a person may save it as one.
#[test]
fn a_sheet_saved_as_dwg_is_still_known() {
    let d = desk("dwg");
    let m = Doc::open(&file("fixtures/sikkatu-house-b.ifc"));
    let (_, files) = d.make(&m, json!({"stamp": stamp()}));
    let old: Vec<Value> = files
        .iter()
        .map(|f| {
            let to = f.with_extension("dwg");
            Doc::open(f).call(json!({"op": "save_as_dwg", "path": to}));
            json!({"path": to})
        })
        .collect();
    let r = m.call(json!({"op": "sheet_set", "old": old, "dry": true}));
    for s in r["sheets"].as_array().unwrap() {
        assert_eq!((s["state"].clone(), hand(s)), (json!("same"), [0, 0, 0]), "{s}");
    }
}

#[test]
fn the_title_block_of_an_organisation_takes_the_place_of_the_standard_one() {
    let d = desk("own");
    let own = file("fixtures/title-block.dxf");
    let about = Doc::open(&own).call(json!({"op": "stamp_about"}));
    assert_eq!(about["size"], json!([185.0, 55.0]));
    let of = |tag: &str| about["tags"].as_array().unwrap().iter().find(|t| t["tag"] == tag).cloned().unwrap();
    assert_eq!((of("ОБОЗНАЧЕНИЕ")["graph"].clone(), of("ГРАФА_3")["graph"].clone()), (json!("1"), json!("3")));
    assert_eq!((of("РАЗРАБ")["person"].clone(), of("REMARK")["person"].clone(), of("REMARK")["graph"].clone()), (json!(true), json!(false), Value::Null));

    let m = Doc::open(&file("fixtures/sikkatu-house-b.ifc"));
    let mut s = stamp();
    s["fields"] = json!({"remark": "for the client"});
    let (r, files) = d.make(&m, json!({"stamp": s, "stamp_file": {"path": own}}));
    assert_eq!(r["problems"], 0, "{r}");
    let sheet = Doc::open(&files[1]);
    let t = sheet.texts();
    for w in ["BUREAU", "2345-12-АР", "House by the lake", "Ivanov", "for the client"] {
        assert!(t.iter().any(|x| x == w), "{w} is not on {t:?}");
    }
    assert!(!t.iter().any(|x| x == "Стадия"), "no form of the standard under it");
    // it stays there when the file is gone, and the standard comes back when it is asked for
    let old: Vec<Value> = files.iter().map(|f| json!({"path": f})).collect();
    let r = m.call(json!({"op": "sheet_set", "old": old, "dry": true}));
    assert!(r["sheets"].as_array().unwrap().iter().all(|s| s["state"] == "same"), "{r}");
    let (_, files) = d.make(&m, json!({"old": old, "stamp_file": false}));
    let t = Doc::open(&files[1]).texts();
    assert!(t.iter().any(|x| x == "Стадия") && !t.iter().any(|x| x == "BUREAU"), "{t:?}");
    assert!(!std::fs::read_to_string(&files[1]).unwrap().contains("STAMP_"), "nothing of the other one stays in the file");
}

#[test]
fn a_sheet_says_that_the_strength_is_not_checked() {
    let d = desk("strength");
    let m = Doc::open(&file("fixtures/rebar.ifc"));
    let warned = |f: &[PathBuf]| f.iter().map(|p| Doc::open(p).texts().iter().any(|t| t == "ПРОЧНОСТЬ НЕ ПРОВЕРЕНА")).collect::<Vec<_>>();
    let (r, files) = d.make(&m, json!({"stamp": stamp()}));
    assert!(r["total"].as_u64().unwrap() > 2 && !warned(&files).contains(&true), "{r}");
    let slab = m.call(json!({"op": "find", "selector": "IfcSlab"}))["items"][0].clone();
    m.call(json!({"op": "edit", "target": slab["guid"], "action": "resize", "params": {"thickness": 0.25}}));
    let (r, files) = d.make(&m, json!({"stamp": stamp()}));
    let sheets = r["sheets"].as_array().unwrap();
    for (s, w) in sheets.iter().zip(warned(&files)) {
        // a plan, a scheme, a formwork drawing and one of the bars warn when the element is on them
        assert!(w || ["plan", "scheme", "formwork", "steel"].contains(&s["kind"].as_str().unwrap()), "{s}");
        assert!(w || !["Фундаментная плита", "фундаментной плиты"].iter().any(|x| s["name"].as_str().unwrap().contains(x)), "{s}");
        assert_eq!(codes(s).len(), 0, "{s}");
    }
    let t = Doc::open(&files[0]).texts().join(" ");
    assert!(t.contains(slab["name"].as_str().unwrap()) && t.contains("Не строить по этому листу"), "{t}");

    // the model is saved, sent to somebody and opened there, without the passport of the edits: the sheets are the same
    let saved = d.0.join("sent.ifc");
    m.call(json!({"op": "save", "path": saved}));
    let sent = Doc::open(&saved);
    let old: Vec<Value> = files.iter().map(|f| json!({"path": f})).collect();
    let r = sent.call(json!({"op": "sheet_set", "old": old, "dry": true}));
    assert!(r["sheets"].as_array().unwrap().iter().all(|s| s["state"] == "same"), "{r}");
    let report = |m: &Doc| m.call(json!({"op": "quick_report", "guid": slab["guid"]}))["strength"].clone();
    assert_eq!(report(&sent), "not_checked");
    // the mark is no change of the house, and nothing but the slab has it
    let c = sent.call(json!({"op": "compare", "with": {"path": file("fixtures/rebar.ifc")}, "max_reply_bytes": 0})).to_string();
    assert!(c.contains("hickness") && !c.contains("SKT_Strength"), "{c}");
    assert_eq!(std::fs::read_to_string(&saved).unwrap().matches("'SKT_Strength'").count(), 1);

    // whoever has checked the slab says so, until it is changed again; what is undone was never changed
    let edit = |action: &str, params: Value| sent.call(json!({"op": "edit", "target": slab["guid"], "action": action, "params": params}));
    edit("set_prop", json!({"pset": "SKT_Strength", "name": "Checked", "value": true}));
    assert!(report(&sent).is_null() && !warned(&d.make(&sent, json!({"stamp": stamp()})).1).contains(&true));
    edit("resize", json!({"thickness": 0.3}));
    assert_eq!(report(&sent), "not_checked");
    sent.call(json!({"op": "undo"}));
    assert!(report(&sent).is_null());
}

/// The marks of SIKKATU are words (`slb-1`): a house of its own is known by them.
#[test]
fn a_house_of_sikkatu_has_its_notes_and_its_bars_are_left_to_it() {
    let d = desk("house");
    let m = Doc::open(&file("fixtures/sikkatu-house-b.ifc"));
    let general = |m: &Doc| Doc::open(&d.make(m, json!({"stamp": stamp()})).1[0]).texts();
    // its columns stand on the raft; one that goes into the ground is coated
    assert!(general(&m).iter().any(|x| x == "2 Верхнюю арматуру плит укладывать на подставки. По ней не ходить."));
    let column = m.call(json!({"op": "find", "selector": "IfcColumn"}))["items"][0]["guid"].clone();
    m.call(json!({"op": "edit", "target": column, "action": "move", "params": {"dz": -1.0}}));
    let t = general(&m);
    assert!(t.iter().any(|x| x == "2 Части колонн, которые будут в земле, обмазать битумом."), "{t:?}");
    assert!(t.iter().any(|x| x == "3 Верхнюю арматуру плит укладывать на подставки. По ней не ходить."), "{t:?}");
    let slabs = m.call(json!({"op": "find", "selector": "IfcSlab"}))["items"].as_array().unwrap().clone();
    let floor = slabs.iter().find(|s| s["name"].as_str().unwrap().starts_with("slb-")).unwrap()["guid"].clone();
    assert_eq!(m.call(json!({"op": "rebar_rule", "guid": floor}))["no_rule"]["reason"], "sikkatu_lays");
    assert_eq!(m.refused(json!({"op": "edit", "target": floor, "action": "lay_rebar"})), "sikkatu_lays");
}

/// A sheet that SIKKATU drew is drawn anew by its next release: who saves it is told.
#[test]
fn who_saves_a_sheet_of_sikkatu_is_told_that_it_is_drawn_anew() {
    let d = desk("theirs");
    let m = Doc::open(&file("fixtures/sikkatu-house-b.ifc"));
    let (_, files) = d.make(&m, json!({"stamp": stamp()}));
    // their sheets have the same frame and no record of ours
    let text = std::fs::read_to_string(&files[1]).unwrap().replace("SIKKATU_SHEET", "ANOTHER_THING");
    let save = |name: &str, text: &str, folder: &str| {
        let dir = d.0.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.dxf"), text).unwrap();
        std::fs::write(dir.join("folder.json"), folder).unwrap();
        let s = Doc::open(&dir.join("a.dxf"));
        s.call(json!({"op": "edit", "target": null, "action": "add", "params": {"type": "LINE", "geom": {"start": [0, 0], "end": [500, 500]}}}));
        s.call(json!({"op": "save_as_dxf", "path": dir.join("b.dxf")}))
    };
    assert_eq!(save("theirs", &text, r#"{"source": "sikkatu"}"#)["sikkatu_sheet"], true);
    assert_eq!(save("nobodys", &text, "{}").get("sikkatu_sheet"), None);
    assert_eq!(save("ours", &std::fs::read_to_string(&files[1]).unwrap(), r#"{"source": "sikkatu"}"#).get("sikkatu_sheet"), None);
}

/// A sheet with a frame goes on the paper that it was made for, in black, whatever paper is asked for.
#[test]
fn a_framed_sheet_is_printed_on_its_own_paper() {
    let d = desk("print");
    let (r, files) = d.make(&Doc::open(&file("data/ref_ifc/AC20-FZK-Haus.ifc")), json!({"stamp": stamp()}));
    let s = Doc::open(&files[1]);
    let about = s.call(json!({"op": "plot", "about": true}));
    assert_eq!((about["framed"]["paper"].clone(), about["framed"]["scale"].clone()), (json!("A3"), r["sheets"][1]["scale"].clone()), "{about}");
    let pdf = d.0.join("one.pdf");
    s.call(json!({"op": "save_as_pdf", "path": pdf, "colors": "black"}));
    assert!(drawn(&lines_on_paper(&pdf, 1), [20.0, 292.0], [415.0, 292.0]));
}
