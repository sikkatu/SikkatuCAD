// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The architectural sheets of another program that lie with a model: which of them is the plan of a storey, how they send to each
// other in a set, what on them is older than the model, and what a touch of them leads to.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use cadbridge::api_global::call;
use serde_json::{json, Value};

fn ask(req: &Value) -> Value {
    let (_, b) = call(&req.to_string(), true);
    serde_json::from_str(&b).unwrap_or_else(|e| panic!("not JSON ({e}): {b}"))
}

#[track_caller]
fn ok(req: Value) -> Value {
    let v = ask(&req);
    assert_eq!(v["ok"], true, "{req} -> {v}");
    v["data"].clone()
}

#[track_caller]
fn refused(req: Value) -> String {
    let v = ask(&req);
    assert_eq!(v["ok"], false, "{req} -> {v}");
    v["error"]["reason"].as_str().unwrap_or_else(|| panic!("{v}")).to_string()
}

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// A house in a folder of its own, open.
struct House {
    dir: PathBuf,
    session: u64,
    #[allow(dead_code)]
    turn: MutexGuard<'static, ()>,
}

impl Drop for House {
    fn drop(&mut self) {
        ask(&json!({"op": "close", "session": self.session}));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The marks that the windows and doors get: by their sizes, as the sheets of the house have them. One window stays without.
fn marked(ifc: &str) -> String {
    let mut bare = 0;
    ifc.split_inclusive('\n').map(|l| {
        let size = |w: &str| l.contains(&format!(",$,{w}"));
        let mark = if l.contains("=IFCWINDOW(") || l.contains("= IFCWINDOW(") {
            if size("1200.,1500.") { "W-7" } else if size("1200.,1200.") { "W-1" } else { bare += 1; return l.to_string() }
        } else if l.contains("IFCDOOR(") { "D-1" } else { return l.to_string() };
        // the eighth attribute
        let at = l.find(",$,1200.,").or_else(|| l.find(",$,2100.,")).unwrap_or_else(|| panic!("{l}"));
        format!("{},'{mark}'{}", &l[..at], &l[at + 2..])
    }).collect()
}

impl House {
    fn new(name: &str, change: impl Fn(&str) -> String) -> House {
        let turn = turn();
        let dir = std::env::temp_dir().join(format!("sikkatu-house-sheets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("drawings")).unwrap();
        let model = dir.join("model.ifc");
        let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-house-b.ifc")).unwrap();
        std::fs::write(&model, change(&text)).unwrap();
        let session = ok(json!({"op": "open", "path": model}))["session"].as_u64().unwrap();
        House { dir, session, turn }
    }

    #[track_caller]
    fn op(&self, mut req: Value) -> Value {
        req["session"] = json!(self.session);
        req["max_reply_bytes"] = json!(0);
        ok(req)
    }

    fn put(&self, name: &str, text: &str) -> Value {
        let p = self.dir.join("drawings").join(name);
        std::fs::write(&p, text).unwrap();
        json!(p)
    }

    /// The plans of the storeys as another program could have made them: ours without the record that says so.
    fn plans(&self) -> Vec<Value> {
        let r = self.op(json!({"op": "sheet_set", "what": ["plans"], "lang": "en", "stamp": {"object": "Object", "building": "The house", "stage": "P", "organisation": "Studio"}}));
        r["sheets"].as_array().unwrap().iter().enumerate().map(|(i, s)| self.put(&format!("A-{:02}_plan.dxf", i + 1), &s["text"].as_str().unwrap().replace("SIKKATU_SHEET", "ANOTHER_THING"))).collect()
    }

    /// The sheets of a reply as files, in their order.
    fn keep(&self, r: &Value, folder: &str) -> Vec<Value> {
        let dir = self.dir.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let one = |s: &Value| { let p = dir.join(s["file"].as_str().unwrap()); std::fs::write(&p, s["text"].as_str().unwrap()).unwrap(); json!(p) };
        r["sheets"].as_array().unwrap().iter().map(one).collect()
    }
}

/// A word of a foreign sheet: where, how high, what, and what its record says.
type Word<'a> = (f64, f64, f64, &'a str, &'a [&'a str]);

/// An A3 at a scale with its frame, words and boxes that show elements.
fn foreign(k: f64, words: &[Word], boxes: &[([f64; 4], &str)]) -> String {
    let mut s = String::from("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let skt = |said: &[&str]| if said.is_empty() { String::new() } else { format!("1001\nSKT\n{}", said.iter().map(|t| format!("1000\n{t}\n")).collect::<String>()) };
    let mut ring = |b: [f64; 4], layer: &str, said: &[&str]| {
        s += &format!("0\nLWPOLYLINE\n8\n{layer}\n90\n4\n70\n1\n");
        for (x, y) in [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])] {
            s += &format!("10\n{}\n20\n{}\n", x * k, y * k);
        }
        s += &skt(said);
    };
    ring([0.0, 0.0, 420.0, 297.0], "PAPER", &[]);
    ring([20.0, 5.0, 415.0, 292.0], "FRAME", &[]);
    boxes.iter().for_each(|(b, g)| ring(*b, "WALL", &[&format!("guid:{g}")]));
    for (x, y, h, t, said) in words {
        s += &format!("0\nTEXT\n8\nTEXT\n10\n{}\n20\n{}\n40\n{}\n1\n{t}\n{}", x * k, y * k, h * k, skt(said));
    }
    s + "0\nENDSEC\n0\nEOF\n"
}

#[derive(Default, Clone, Debug)]
struct Thing {
    kind: String,
    words: String,
    at: [f64; 2],
    height: f64,
    said: Vec<String>,
}

/// The texts of the model space of a DXF.
fn texts(dxf: &str) -> Vec<Thing> {
    let lines: Vec<&str> = dxf.lines().collect();
    let pairs: Vec<(i32, &str)> = lines.chunks_exact(2).map(|p| (p[0].trim().parse().unwrap(), p[1].trim_end())).collect();
    let from = pairs.windows(2).position(|w| w[0] == (0, "SECTION") && w[1] == (2, "ENTITIES")).unwrap() + 2;
    let mut out: Vec<Thing> = Vec::new();
    for (code, value) in &pairs[from..] {
        match (code, out.last_mut()) {
            (0, _) if *value == "ENDSEC" => break,
            (0, _) => out.push(Thing { kind: (*value).into(), ..Thing::default() }),
            (1, Some(t)) => t.words = (*value).into(),
            (10, Some(t)) => t.at[0] = value.trim().parse().unwrap(),
            (20, Some(t)) => t.at[1] = value.trim().parse().unwrap(),
            (40, Some(t)) => t.height = value.trim().parse().unwrap(),
            (1000, Some(t)) => t.said.push((*value).into()),
            _ => {}
        }
    }
    out.retain(|t| t.kind == "TEXT");
    out
}

fn words(s: &Value) -> Vec<String> {
    texts(s["text"].as_str().unwrap()).into_iter().map(|t| t.words).collect()
}

fn kinds(r: &Value) -> Vec<String> {
    r["sheets"].as_array().unwrap().iter().map(|s| s["from"].as_str().or(s["kind"].as_str()).unwrap().to_string()).collect()
}

/// A storey whose plan lies there is not drawn a second time; a side of the house is no plan. The title blocks agree.
#[test]
fn a_plan_that_is_there_is_not_drawn_again() {
    let h = House::new("plans", str::to_string);
    assert_eq!(h.op(json!({"op": "sheet_set", "about": true}))["beside"], json!([]));
    assert_eq!(refused(json!({"op": "sheet_set", "session": h.session, "ready": "beside"})), "no_sheets_beside");
    h.plans();
    // the outer walls alone, and what is no sheet of the house
    let walls: Vec<String> = h.op(json!({"op": "find", "selector": "IfcWall", "limit": 500}))["items"].as_array().unwrap().iter().map(|w| w["guid"].as_str().unwrap().to_string()).collect();
    h.put("A-20_side.dxf", &foreign(50.0, &[], &walls.iter().take(walls.len() / 3).enumerate().map(|(i, g)| ([30.0 + i as f64 * 5.0, 100.0, 33.0 + i as f64 * 5.0, 140.0], g.as_str())).collect::<Vec<_>>()));
    h.put("notes.dxf", &foreign(50.0, &[], &[]));
    h.put("1-2-КЖ-3.dxf", &foreign(50.0, &[], &[]));
    let there = h.op(json!({"op": "sheet_set", "about": true}))["beside"].clone();
    assert_eq!(there.as_array().unwrap().iter().map(|b| b["file"].as_str().unwrap()).collect::<Vec<_>>(), ["A-01_plan.dxf", "A-02_plan.dxf", "A-20_side.dxf"]);
    let r = h.op(json!({"op": "sheet_set", "lang": "ru", "ready": "beside"}));
    assert_eq!(kinds(&r), ["general", "A-01_plan.dxf", "A-02_plan.dxf", "A-20_side.dxf"]);
    assert_eq!(r["ready_plans"].as_array().unwrap().iter().map(|p| p["from"].as_str().unwrap()).collect::<Vec<_>>(), ["A-01_plan.dxf", "A-02_plan.dxf"]);
    // what is known of a file is said of its sheet, so that one can see when there is a newer one
    assert_eq!((&r["sheets"][1]["sha"], &r["sheets"][3]["sha"]), (&there[0]["sha"], &there[2]["sha"]));
    // the general data have the words of the other title blocks, but not who has signed
    let front = words(&r["sheets"][0]);
    for w in ["Object", "The house", "P", "Studio"] {
        assert!(front.iter().any(|x| x == w), "{w}: {front:?}");
    }
    // how the bars lie is said on the drawings of the concrete
    assert!(!front.iter().any(|w| w.contains("подставк") || w.contains("битум")), "{front:?}");
    // a storey can be asked for though its plan is there; both when somebody wants both
    let storey = &r["ready_plans"][0]["storey"];
    assert_eq!(kinds(&h.op(json!({"op": "sheet_set", "what": ["plans"], "ready": "beside", "storeys": [storey]}))).len(), 3);
    assert_eq!(kinds(&h.op(json!({"op": "sheet_set", "what": ["plans"], "ready": "beside", "own_plans": true}))).iter().filter(|k| *k == "plan").count(), 2);
    // a plan of the concrete is no plan of the architect, whatever it shows
    let text = std::fs::read_to_string(h.dir.join("drawings/A-01_plan.dxf")).unwrap();
    let concrete = h.put("S-01_plan.dxf", &text);
    assert_eq!(kinds(&h.op(json!({"op": "sheet_set", "what": ["plans"], "ready": [concrete]}))), ["plan", "plan", "S-01_plan.dxf"]);
    std::fs::remove_file(h.dir.join("drawings/S-01_plan.dxf")).unwrap();
    // those that lie there, and one from somewhere else
    std::fs::write(h.dir.join("X-05_other.dxf"), foreign(50.0, &[], &[])).unwrap();
    assert_eq!(kinds(&h.op(json!({"op": "sheet_set", "what": ["plans"], "ready": [h.dir.join("X-05_other.dxf"), "beside"]}))), ["A-01_plan.dxf", "A-02_plan.dxf", "A-20_side.dxf", "X-05_other.dxf"]);
    std::fs::remove_file(h.dir.join("X-05_other.dxf")).unwrap();
    // nothing on them is older than the model
    assert!(r.get("outdated").is_none() && r.get("other_house").is_none(), "{:?}", r["sheets"][1]["outdated"]);
    // the sheets of the time before: their files are known by the same hash
    let old = h.keep(&r, "set");
    let again = h.op(json!({"op": "sheet_set", "old": old}));
    assert_eq!((kinds(&again), &again["sheets"][1]["sha"]), (kinds(&r), &there[0]["sha"]));
    // sheets right beside the model are found as well
    for f in ["A-01_plan.dxf", "A-02_plan.dxf"] {
        std::fs::rename(h.dir.join("drawings").join(f), h.dir.join(f)).unwrap();
    }
    std::fs::remove_dir_all(h.dir.join("drawings")).unwrap();
    assert_eq!(h.op(json!({"op": "sheet_set", "about": true}))["beside"].as_array().unwrap().len(), 2);
}

/// In a set a sheet has another number than its file: words that name it say that number, a sentence too, each time anew.
#[test]
fn sentences_name_the_sheets_by_their_numbers() {
    let h = House::new("sentences", str::to_string);
    let to = |s: &'static str| -> &'static [&'static str] { Box::leak(vec![s].into_boxed_slice()) };
    let first: Vec<Word> = vec![
        (30.0, 200.0, 2.5, "The floors are on sheet A-31, the axes on A-51.", &[]),
        (30.0, 190.0, 2.5, "Item BA-31, A-31.5 and A-310 are no sheets, A-77 is not here.", &[]),
        (100.0, 100.0, 2.5, "A-31", to("sheet:A-31")),
        // the name of the cut is on the right of the number of its sheet
        (110.0, 100.0, 5.0, "1", &[]),
        (200.0, 100.0, 2.5, "A-31", to("sheet:A-31")),
        (195.0, 100.0, 5.0, "2", &[]),
        (250.0, 100.0, 2.5, "A-31", to("guid:3xYf0000000000000000AB")),
    ];
    let files = [h.put("A-30_first.dxf", &foreign(50.0, &first, &[])), h.put("A-31_floors.dxf", &foreign(50.0, &[], &[])), h.put("A-51_axes.dxf", &foreign(50.0, &[], &[]))];
    let r = h.op(json!({"op": "sheet_set", "what": ["general"], "ready": files}));
    let list = texts(r["sheets"][1]["text"].as_str().unwrap());
    let says = |list: &[Thing], start: &str| list.iter().find(|t| t.words.starts_with(start)).unwrap_or_else(|| panic!("{start}: {list:?}")).clone();
    let one = says(&list, "The floors");
    assert_eq!(one.words, "The floors are on sheet 3, the axes on 4.");
    assert_eq!(one.said, ["sheet:A-31", "said:The floors are on sheet A-31, the axes on A-51."]);
    assert_eq!(says(&list, "Item").words, "Item BA-31, A-31.5 and A-310 are no sheets, A-77 is not here.");
    // a mark of an element is not the name of a sheet
    assert!(list.iter().any(|t| t.words == "A-31" && t.said[0].starts_with("guid:")));
    let mut threes: Vec<f64> = list.iter().filter(|t| t.words == "3" && t.said.iter().any(|s| s == "sheet:A-31")).map(|t| t.at[0] / 50.0).collect();
    threes.sort_by(f64::total_cmp);
    // at the left of its cut the number ends where the name ended; at the right it begins where the name began
    assert_eq!(threes.len(), 2);
    assert!(threes[0] > 104.0 && threes[0] < 108.0 && (threes[1] - 200.0).abs() < 0.001, "{threes:?}");
    // ---- with a sheet less the numbers are others, and the sentence is made of the words that it had at first
    let old = h.keep(&r, "set");
    let again = h.op(json!({"op": "sheet_set", "ready": [old[1], old[3]], "what": ["general"]}));
    let list = texts(again["sheets"][1]["text"].as_str().unwrap());
    assert_eq!(says(&list, "The floors").words, "The floors are on sheet A-31, the axes on 3.");
    // what a person has written into it since then stays, and its numbers are kept up as well
    let text = r["sheets"][1]["text"].as_str().unwrap().replace("The floors are on sheet 3,", "All floors are on sheet A-51,");
    let hand = h.put("by-hand.dxf", &text);
    let third = h.op(json!({"op": "sheet_set", "ready": [hand, old[3]], "what": ["general"]}));
    assert_eq!(says(&texts(third["sheets"][1]["text"].as_str().unwrap()), "All floors").words, "All floors are on sheet 3, the axes on 4.");
    let mut names: Vec<f64> = list.iter().filter(|t| t.words == "A-31" && t.said.iter().any(|s| s == "sheet:A-31")).map(|t| t.at[0] / 50.0).collect();
    names.sort_by(f64::total_cmp);
    assert!((names[0] - 100.0).abs() < 0.01 && (names[1] - 200.0).abs() < 0.01, "{names:?}");
}

/// The marks of windows and doors are those that the model gives them; one that has none gets a number that is free.
#[test]
fn windows_have_the_marks_of_the_model() {
    let h = House::new("marks", marked);
    let r = h.op(json!({"op": "plan_sheet", "lang": "en"}));
    let marks: Vec<(String, i64, i64)> = r["marks"].as_array().unwrap().iter().filter(|m| m["kind"] != "opening").map(|m| (m["mark"].as_str().unwrap().to_string(), m["width"].as_i64().unwrap(), m["height"].as_i64().unwrap())).collect();
    let names: Vec<&str> = marks.iter().map(|m| m.0.as_str()).collect();
    // doors of two widths have one mark in this model: they are two rows
    assert_eq!(names.iter().filter(|n| **n == "D-1").count(), 2, "{marks:?}");
    // those of the model in their order, then the one that nobody has marked: W-1 is taken
    assert_eq!(names.iter().copied().filter(|n| n.starts_with("W-")).collect::<Vec<_>>(), ["W-1", "W-7", "W-2"]);
    let on = words(&json!({"text": r["text"]}));
    assert!(on.iter().any(|w| w == "W-7") && on.iter().any(|w| w == "D-1"), "{on:?}");
    // and the bill is by the same marks
    let bill = h.op(json!({"op": "takeoff", "kinds": ["window", "door"]}));
    let of: BTreeSet<&str> = bill["rows"].as_array().unwrap().iter().filter_map(|r| r["mark"].as_str()).collect();
    assert_eq!(of, BTreeSet::from(["D-1", "W-1", "W-7"]), "{bill}");
    // a house without marks is numbered by the sizes
    let plain = House::numbered();
    assert_eq!(plain, ["D-1", "D-2", "W-1", "W-2", "W-3"]);
}

impl House {
    /// The marks of the plans of the same house without any in the model.
    fn numbered() -> Vec<String> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-house-b.ifc");
        let s = ok(json!({"op": "open", "path": path}))["session"].clone();
        let r = ok(json!({"op": "plan_sheet", "session": s, "lang": "en", "max_reply_bytes": 0}));
        ok(json!({"op": "close", "session": s}));
        r["marks"].as_array().unwrap().iter().map(|m| m["mark"].as_str().unwrap().to_string()).collect()
    }
}

/// What was changed in the model after the sheets were drawn is told of each sheet that shows it.
#[test]
fn a_sheet_says_what_the_model_has_otherwise() {
    let h = House::new("older", marked);
    h.plans();
    let of = |class: &str| h.op(json!({"op": "find", "selector": class, "limit": 500}))["items"].as_array().unwrap().iter().map(|w| w["guid"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    let (windows, walls, doors) = (of("IfcWindow"), of("IfcWall"), of("IfcDoor"));
    let side = foreign(50.0, &[(100.0, 150.0, 2.5, "W-7", Box::leak(vec![&*Box::leak(format!("guid:{}", windows[0]).into_boxed_str())].into_boxed_slice()))], &[([100.0, 100.0, 120.0, 140.0], windows[0].as_str()), ([130.0, 100.0, 150.0, 140.0], windows[1].as_str()), ([20.0, 90.0, 200.0, 200.0], walls[0].as_str())]);
    h.put("A-20_side.dxf", &side);
    let stranger = foreign(50.0, &[], &[([100.0, 100.0, 120.0, 140.0], "3xYf0000000000000000AB"), ([130.0, 100.0, 150.0, 140.0], "3xYf0000000000000000AC"), ([20.0, 90.0, 200.0, 200.0], walls[0].as_str())]);
    h.put("A-90_stranger.dxf", &stranger);
    h.op(json!({"op": "edit", "target": windows[1], "action": "slide", "params": {"along": 0.2}}));
    h.op(json!({"op": "edit", "target": windows[0], "action": "delete", "params": {}}));
    h.op(json!({"op": "edit", "target": doors[0], "action": "delete", "params": {}}));
    h.op(json!({"op": "edit", "target": null, "action": "add_wall", "params": {"start": [2, 1.2], "end": [2, 3], "thickness": 0.1, "height": 2.5}}));
    let r = h.op(json!({"op": "sheet_set", "ready": "beside", "dry": true}));
    let told = |name: &str| -> BTreeSet<(String, String)> {
        let s = r["sheets"].as_array().unwrap().iter().find(|s| s["from"] == name).unwrap();
        s["outdated"].as_array().into_iter().flatten().map(|o| (o["how"].as_str().unwrap().to_string(), o["guid"].as_str().unwrap().to_string())).collect()
    };
    let has = |set: &BTreeSet<(String, String)>, how: &str, g: &str| set.contains(&(how.to_string(), g.to_string()));
    let all: BTreeSet<_> = told("A-01_plan.dxf").union(&told("A-02_plan.dxf")).cloned().collect();
    assert!(has(&all, "moved", &windows[1]) && has(&all, "gone", &windows[0]) && has(&all, "gone", &doors[0]), "{all:?}");
    assert_eq!(all.iter().filter(|o| o.0 == "new").count(), 1, "{all:?}");
    assert!(all.iter().filter(|o| o.0 == "moved").count() == 1, "walls that nobody has touched: {all:?}");
    // the side of the house learns from the plan what has moved, and it says what is gone by its mark
    let side = told("A-20_side.dxf");
    assert_eq!(side, BTreeSet::from([("moved".to_string(), windows[1].clone()), ("gone".to_string(), windows[0].clone())]));
    let s = r["sheets"].as_array().unwrap().iter().find(|s| s["from"] == "A-20_side.dxf").unwrap();
    assert!(s["outdated"].as_array().unwrap().iter().any(|o| o["how"] == "gone" && o["name"] == "W-7"), "{s}");
    // a sheet of another house is told as that, not element by element
    let s = r["sheets"].as_array().unwrap().iter().find(|s| s["from"] == "A-90_stranger.dxf").unwrap();
    assert!(s["other_house"] == true && s.get("outdated").is_none(), "{s}");
    assert_eq!((&r["outdated"], &r["other_house"]), (&json!(2), &json!(1)));
}

/// Words that send to a sheet lead there in the PDF and by the API; a place of a sheet says which element it shows.
#[test]
fn a_touch_leads_to_the_sheet_and_to_the_element() {
    let h = House::new("links", str::to_string);
    let plans = h.plans();
    let cut: Vec<Word> = vec![(100.0, 250.0, 5.0, "Section 1–1", &[]), (30.0, 60.0, 2.5, "The axes are on sheet A-51.", &[])];
    let mark: Vec<Word> = vec![(100.0, 100.0, 2.5, "A-30", &["sheet:A-30"]), (110.0, 100.0, 5.0, "1", &[])];
    h.put("A-30_section.dxf", &foreign(50.0000253164557, &cut, &[]));
    h.put("A-40_doors.dxf", &foreign(50.0, &mark, &[]));
    h.put("A-51_axes.dxf", &foreign(50.0, &[], &[]));
    let r = h.op(json!({"op": "sheet_set", "ready": "beside", "lang": "en"}));
    assert_eq!(kinds(&r)[3..], ["A-30_section.dxf", "A-40_doors.dxf", "A-51_axes.dxf"]);
    // the corners of the frame were rounded, and the scale is that of the drawing all the same
    assert_eq!(r["sheets"][3]["scale"], 50.0);
    let files = h.keep(&r, "set");
    let map = ok(json!({"op": "sheet_links", "drawings": files}));
    let links = |i: usize| map["sheets"][i]["links"].as_array().unwrap().iter().map(|l| (l["text"].as_str().unwrap().to_string(), l["to"].as_u64().unwrap())).collect::<Vec<_>>();
    // the list of the sheets leads to each of the others by its number and by its name, and not to itself
    let front = links(0);
    assert_eq!(front.iter().map(|l| l.1).collect::<BTreeSet<_>>(), (1..6).collect::<BTreeSet<u64>>());
    assert_eq!(front.len(), 10, "{front:?}");
    assert_eq!(links(3), [("The axes are on sheet 6.".to_string(), 5)]);
    // the number of the sheet and the name of the cut are one place, and it leads to the title of the cut
    assert_eq!(links(4), [("4".to_string(), 3)]);
    let l = &map["sheets"][4]["links"][0];
    let n = |v: &Value, i: usize| v[i].as_f64().unwrap();
    assert!(n(&l["box"], 2) > 112.0 && n(&l["box"], 3) > 105.0, "{l}");
    assert!((n(&l["there"], 0) - 100.0).abs() < 0.2 && (n(&l["there"], 1) - 250.0).abs() < 0.2, "{l}");
    // ---- the PDF has them as links
    let pdf = h.dir.join("set.pdf");
    let p = ok(json!({"op": "sheets_pdf", "drawings": files, "path": pdf, "map": true}));
    assert_eq!((&p["links"], &p["map"]["sheets"]), (&json!(12), &map["sheets"]));
    let bytes = std::fs::read(&pdf).unwrap();
    let count = |w: &[u8]| bytes.windows(w.len()).filter(|x| *x == w).count();
    assert_eq!(count(b"/Subtype/Link"), 12);
    // ---- where a window is drawn, and back from there
    let w = h.op(json!({"op": "find", "selector": "IfcWindow", "limit": 1}))["items"][0]["guid"].as_str().unwrap().to_string();
    let on = ok(json!({"op": "sheet_links", "drawings": files, "guid": w}))["sheets"].clone();
    assert_eq!(on.as_array().unwrap().len(), 1, "{on}");
    let (i, b) = (on[0]["sheet"].as_u64().unwrap() as usize, &on[0]["boxes"][0]);
    assert_eq!(p["map"]["shows"][&w], json!([i]));
    let at = [(n(b, 0) + n(b, 2)) / 2.0, (n(b, 1) + n(b, 3)) / 2.0];
    assert_eq!(ok(json!({"op": "sheet_at", "path": files[i], "at": at}))["guids"], json!([w]));
    // inside of a wall there is no line near, and it is the wall all the same; beside the house there is nothing
    assert_eq!(ok(json!({"op": "sheet_at", "path": files[i], "at": [25.0, 288.0], "reach": 0.5}))["guids"], json!([]));
    assert_eq!(refused(json!({"op": "sheet_at", "path": files[i], "at": [1.0]})), "param_bad_value");
    assert_eq!(refused(json!({"op": "sheet_at", "path": files[i], "at": [1.0, 1.0], "reach": 500})), "param_bad_value");
    assert_eq!(refused(json!({"op": "sheet_links"})), "param_missing");
    assert_eq!(refused(json!({"op": "sheet_links", "drawings": files, "guid": 5})), "param_bad_value");
    assert_eq!(refused(json!({"op": "sheets_pdf", "drawings": "all", "path": pdf})), "param_bad_value");
    let _ = plans;
}
