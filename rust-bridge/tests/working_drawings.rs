// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

// The working drawings of reinforced concrete (ZhB-7). They are judged by what stands in the finished DXF files alone: the
// words of the tables, the lines and the records of the lines, against what `rebar_schedule` says of the model.
#[path = "rebar_frame/mod.rs"]
mod rebar_frame;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::MutexGuard;

use cadbridge::api_global::call;
use rebar_frame::{Frame, P};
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

/// The folder of a test, and its turn: both are given back when its models are closed.
struct Desk(PathBuf, #[allow(dead_code)] MutexGuard<'static, ()>);

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn desk(name: &str) -> Desk {
    let turn = rebar_frame::turn();
    let d = std::env::temp_dir().join(format!("sikkatu-works-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Desk(d, turn)
}

/// A model that is open for a test.
struct House(u64);

impl Drop for House {
    fn drop(&mut self) {
        ask(&json!({"op": "close", "session": self.0}));
    }
}

impl House {
    fn open(path: &std::path::Path) -> House {
        House(ok(json!({"op": "open", "path": path}))["session"].as_u64().unwrap())
    }

    #[track_caller]
    fn op(&self, mut req: Value) -> Value {
        req["session"] = json!(self.0);
        ok(req)
    }

    fn refused(&self, mut req: Value) -> String {
        req["session"] = json!(self.0);
        let v = ask(&req);
        assert_eq!(v["ok"], false, "{req} -> {v}");
        v["error"]["reason"].as_str().unwrap_or_else(|| panic!("{v}")).to_string()
    }

    fn all(&self, class: &str) -> Vec<Value> {
        self.op(json!({"op": "find", "selector": class, "limit": 5000}))["items"].as_array().unwrap().clone()
    }

    /// The sheets of these kinds and the reply without their texts.
    #[track_caller]
    fn sheets(&self, what: &[&str], lang: &str) -> (Value, Vec<Sheet>) {
        let mut r = self.op(json!({"op": "sheet_set", "what": what, "lang": lang, "stamp": {"code": "1-2", "object": "House", "building": "House", "organisation": "Studio", "people": [{"role": "Разраб.", "name": "Ivanov"}]}}));
        let made = r["sheets"].as_array_mut().unwrap().iter_mut().map(|s| {
            let text = s.as_object_mut().unwrap().remove("text").unwrap().as_str().unwrap().to_string();
            Sheet { kind: s["kind"].as_str().unwrap().into(), name: s["name"].as_str().unwrap().into(), k: s["scale"].as_f64().unwrap(), things: things(&text), text }
        });
        let made = made.collect();
        (r, made)
    }
}

/// An object of a drawing as its file has it.
#[derive(Debug, Default)]
struct Thing {
    kind: String,
    layer: String,
    words: String,
    at: [f64; 2],
    points: usize,
    /// The strings of its record.
    said: Vec<String>,
}

struct Sheet {
    kind: String,
    name: String,
    k: f64,
    things: Vec<Thing>,
    text: String,
}

/// The objects of the model space of a DXF: pairs of a code and a value, nothing of the program that wrote it.
fn things(dxf: &str) -> Vec<Thing> {
    let lines: Vec<&str> = dxf.lines().collect();
    let pairs: Vec<(i32, &str)> = lines.chunks_exact(2).map(|p| (p[0].trim().parse().unwrap(), p[1].trim_end())).collect();
    let from = pairs.windows(2).position(|w| w[0] == (0, "SECTION") && w[1] == (2, "ENTITIES")).unwrap() + 2;
    let mut out: Vec<Thing> = Vec::new();
    for (code, value) in &pairs[from..] {
        if *code == 0 {
            if *value == "ENDSEC" {
                break;
            }
            out.push(Thing { kind: (*value).into(), ..Thing::default() });
            continue;
        }
        let Some(t) = out.last_mut() else { continue };
        match code {
            8 => t.layer = (*value).into(),
            1 if t.kind == "TEXT" => t.words = (*value).into(),
            10 => {
                t.points += 1;
                if t.points == 1 {
                    t.at[0] = value.trim().parse().unwrap();
                }
            }
            20 if t.points == 1 => t.at[1] = value.trim().parse().unwrap(),
            1000 => t.said.push((*value).into()),
            _ => {}
        }
    }
    out
}

/// A row of a specification: the mark over it, its position, its name and its number.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    mark: String,
    marks: u64,
    pos: String,
    name: String,
    count: u64,
}

impl Sheet {
    fn words(&self, layer: &str) -> Vec<&Thing> {
        self.things.iter().filter(|t| t.kind == "TEXT" && t.layer == layer).collect()
    }

    /// The rows of the tables on it whose first heading is `head`, from their left edge in millimetres of the paper.
    fn rows(&self, head: &str) -> Vec<Vec<(f64, String)>> {
        self.rows_within(head, 140.0)
    }

    /// The table of the formwork down to its last line.
    fn boards(&self) -> Vec<Vec<(f64, String)>> {
        let mut rows = self.rows_within("Марка", 156.0);
        rows.truncate(1 + rows.iter().position(|r| r[0].1 == "Итого").unwrap_or_else(|| panic!("{rows:?}")));
        rows
    }

    fn rows_within(&self, head: &str, wide: f64) -> Vec<Vec<(f64, String)>> {
        let at = |t: &Thing| [t.at[0] / self.k, t.at[1] / self.k];
        let words = self.words("TABLE");
        // a table that goes on beside itself has its headings once more
        let mut heads: Vec<[f64; 2]> = words.iter().filter(|t| t.words == head).map(|t| at(t)).collect();
        heads.sort_by(|a, b| a[0].total_cmp(&b[0]).then(b[1].total_cmp(&a[1])));
        let mut out = Vec::new();
        for (i, h) in heads.iter().enumerate() {
            let right = heads.iter().map(|o| o[0]).filter(|x| *x > h[0] + 100.0).fold(f64::INFINITY, f64::min);
            let low = heads.iter().enumerate().filter(|(j, o)| *j != i && (o[0] - h[0]).abs() < 30.0 && o[1] < h[1]).map(|o| o.1[1]).fold(f64::NEG_INFINITY, f64::max);
            let mut rows: BTreeMap<i64, Vec<(f64, String)>> = BTreeMap::new();
            for t in &words {
                let p = at(t);
                if p[0] > h[0] - 9.0 && p[0] < (h[0] + wide).min(right - 9.0) && p[1] < h[1] - 5.0 && p[1] > low + 3.0 {
                    rows.entry(-(p[1] * 2.0).round() as i64).or_default().push((p[0] - h[0], t.words.clone()));
                }
            }
            out.extend(rows.into_values().map(|mut r| { r.sort_by(|a, b| a.0.total_cmp(&b.0)); r }));
        }
        out
    }

    /// The bars of its specification.
    fn spec(&self) -> Vec<Row> {
        let mut out = Vec::new();
        // the bent bars of the schedule have their positions too, with sketches
        if self.kind == "bars" {
            return out;
        }
        let mut mark = (String::new(), 0);
        for r in self.rows("Поз.") {
            let one = |t: &str| t.split_once(" (").and_then(|(m, n)| Some((m.to_string(), n.strip_suffix(" шт.)")?.parse().ok()?)));
            if let [(_, t)] = &r[..] {
                // what is written under the table is of no mark
                mark = one(t).unwrap_or_default();
            } else if r[0].0 < 8.0 && r.len() >= 5 {
                assert!(mark.1 > 0, "a bar without a mark: {r:?}");
                out.push(Row { mark: mark.0.clone(), marks: mark.1, pos: r[0].1.clone(), name: r[2].1.clone(), count: r[3].1.parse().unwrap() });
            }
        }
        out
    }

    fn said(&self, key: &str) -> Vec<&str> {
        self.things.iter().flat_map(|t| &t.said).filter_map(|s| s.strip_prefix(key)).collect()
    }
}

/// One storey of a small frame, with what makes drawings hard: footings on piles that have no bars, a slab with an opening
/// poured with the one beside it, a wall with none, beams both ways, columns that stand at the edge and in the middle.
fn small() -> Frame {
    let mut c: Vec<(&'static str, &'static str, P, P)> = vec![("IFCSLAB", "S1", [-0.2, -0.2, 3.0], [6.0, 5.2, 3.2])];
    for (j, y) in [0.0, 5.0].into_iter().enumerate() {
        for (i, x) in [0.0, 6.0, 12.0].into_iter().enumerate() {
            let n = 3 * j + i;
            c.push(("IFCFOOTING", ["F1", "F2", "F3", "F4", "F5", "F6"][n], [x - 0.8, y - 0.8, -1.0], [x + 0.8, y + 0.8, -0.4]));
            c.push(("IFCPILE", ["P1", "P2", "P3", "P4", "P5", "P6"][n], [x - 0.15, y - 0.15, -5.0], [x + 0.15, y + 0.15, -1.0]));
            c.push(("IFCCOLUMN", ["K1", "K2", "K3", "K4", "K5", "K6"][n], [x - 0.2, y - 0.2, -0.4], [x + 0.2, y + 0.2, 3.0]));
        }
    }
    for (a, b, y) in [("B1", "B2", 0.0), ("B3", "B4", 5.0)] {
        c.push(("IFCBEAM", a, [-0.2, y - 0.15, 2.6], [6.0, y + 0.15, 3.0]));
        c.push(("IFCBEAM", b, [6.0, y - 0.15, 2.6], [12.2, y + 0.15, 3.0]));
    }
    for (n, x) in [("B5", 0.0), ("B6", 6.0), ("B7", 12.0)] {
        c.push(("IFCBEAM", n, [x - 0.15, 0.2, 2.6], [x + 0.15, 4.8, 3.0]));
    }
    c.push(("IFCSLAB", "S2", [6.0, -0.2, 3.0], [12.2, 5.2, 3.2]));
    c.push(("IFCWALL", "W1", [7.0, 2.0, 3.2], [11.0, 2.2, 5.6]));
    Frame { cast: c, bars: Vec::new(), opening: Some(([1.5, 1.5, 2.9], [3.0, 3.5, 3.3])), pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE }
}

fn laid(d: &Desk) -> House {
    let path = d.0.join("house.ifc");
    std::fs::write(&path, small().ifc()).unwrap();
    let h = House::open(&path);
    for name in ["F1", "K1", "S1", "B1", "B5", "W1"] {
        let g = h.all("IfcElement").iter().find(|e| e["name"] == name).unwrap()["guid"].clone();
        h.op(json!({"op": "edit", "target": g, "action": "lay_rebar", "params": {"all": true}, "allow_empty": true}));
    }
    h
}

const ALL: [&str; 5] = ["general", "schemes", "formwork", "steel", "bars"];

/// From the finished drawings alone: how many bars of each position there are, how thick and how long they are, and which bar
/// of the model a line stands for.
#[test]
fn every_bar_is_drawn_and_stands_in_one_row() {
    let d = desk("bars");
    let h = laid(&d);
    let (r, sheets) = h.sheets(&ALL, "ru");
    assert_eq!(r["problems"], 0, "{r}");
    let v = h.op(json!({"op": "rebar_schedule"}));
    // ---- the numbers
    let mut told: BTreeMap<String, u64> = BTreeMap::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut rows: Vec<Row> = Vec::new();
    for s in &sheets {
        for row in s.spec() {
            assert!(!rows.iter().any(|o| o.mark == row.mark && o.pos == row.pos), "{row:?} is there twice");
            *told.entry(row.pos.clone()).or_default() += row.marks * row.count;
            assert_eq!(names.entry(row.pos.clone()).or_insert_with(|| row.name.clone()), &row.name);
            rows.push(row);
        }
    }
    assert!(rows.len() > 20, "{rows:?}");
    let positions = v["positions"].as_array().unwrap();
    assert_eq!(told.len(), positions.len());
    for p in positions {
        let mark = p["mark"].as_str().unwrap();
        let mm = |k: &str| (p[k].as_f64().unwrap() * 1000.0).round();
        assert_eq!(told[mark], p["count"].as_u64().unwrap(), "position {mark}");
        assert_eq!(names[mark], format!("Ø{} {}, L={}", mm("diameter"), p["grade"].as_str().unwrap(), mm("length")));
    }
    // ---- the lines
    let mut drawn: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for s in sheets.iter().filter(|s| s.kind == "steel") {
        for g in s.said("bar:") {
            drawn.entry(g.into()).or_default().insert(s.name.clone());
        }
        // whatever is in the table has its number beside a line of the same sheet, or beside one of the other plan of a slab
        let marks: BTreeSet<&str> = s.words("TEXT").iter().filter_map(|t| t.words.split_once("   ").map(|x| x.0)).collect();
        let more: BTreeSet<&str> = sheets.iter().filter(|o| o.name.split('.').next() == s.name.split('.').next()).flat_map(|o| o.words("TEXT")).filter_map(|t| t.words.split_once("   ").map(|x| x.0)).collect();
        for row in s.spec() {
            assert!(marks.contains(row.pos.as_str()) || more.contains(row.pos.as_str()), "{}: {row:?} is not drawn", s.name);
        }
    }
    let bars: BTreeSet<String> = h.all("IfcReinforcingBar").iter().map(|b| b["guid"].as_str().unwrap().into()).collect();
    assert_eq!(drawn.keys().cloned().collect::<BTreeSet<_>>(), bars);
    assert_eq!((r["bars"]["total"].as_u64(), r["bars"]["drawn"].as_u64()), (Some(bars.len() as u64), Some(bars.len() as u64)));
    // ---- the steel by marks is the steel of the model
    let kg = |t: &str| t.replace(['\u{a0}', ' '], "").replace(',', ".").parse::<f64>().unwrap();
    let last = sheets.iter().filter(|s| s.kind == "bars").flat_map(|s| s.words("TABLE")).filter(|t| t.words.chars().all(|c| c.is_ascii_digit() || ", \u{a0}".contains(c)) && t.words.contains(',')).map(|t| kg(&t.words)).fold(0.0, f64::max);
    assert!((last - v["mass"].as_f64().unwrap()).abs() < 0.2, "{last} {}", v["mass"]);
}

/// What the labels of the rows say, added up, is what the specification of the element has.
#[test]
fn the_rows_of_a_slab_add_up() {
    let d = desk("rows");
    let h = laid(&d);
    let (_, sheets) = h.sheets(&["steel"], "ru");
    let slabs: Vec<&Sheet> = sheets.iter().filter(|s| s.name.starts_with("Плит")).collect();
    let mut by: BTreeMap<String, u64> = BTreeMap::new();
    for s in &slabs {
        let w = s.words("TEXT");
        for t in &w {
            let Some((pos, _)) = t.words.split_once("   Ø") else { continue };
            // what stands under the shelf, right under these words
            let under = w.iter().filter(|o| (t.at[0] - o.at[0]).abs() < 12.0 * s.k && t.at[1] - o.at[1] > 2.0 * s.k && t.at[1] - o.at[1] < 5.0 * s.k).find(|o| o.words.ends_with(" шт.") && !o.words.contains('Ø'));
            let n = under.map_or(1, |o| o.words.trim_end_matches(" шт.").rsplit([' ', '×']).next().unwrap().parse().unwrap());
            *by.entry(pos.into()).or_default() += n;
        }
    }
    let spec: BTreeMap<String, u64> = slabs.iter().flat_map(|s| s.spec()).map(|r| (r.pos, r.count)).collect();
    assert_eq!(by, spec);
}

/// Each element of concrete stands on a scheme with its mark, and the table beside it sends the reader to the sheet where the
/// mark is drawn.
#[test]
fn a_scheme_shows_every_element_and_where_it_is_drawn() {
    let d = desk("schemes");
    let h = laid(&d);
    let (r, sheets) = h.sheets(&ALL, "ru");
    let schemes: Vec<&Sheet> = sheets.iter().filter(|s| s.kind == "scheme").collect();
    let names: Vec<&str> = schemes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Схема расположения свай", "Схема расположения фундаментов", "Схема расположения колонн на отм. 0,000", "Схема расположения балок и плит на отм. +3,200", "Схема расположения стен на отм. +3,200"]);
    let on: BTreeSet<&str> = schemes.iter().flat_map(|s| s.said("guid:").into_iter().chain(s.said("also:"))).collect();
    for class in ["IfcFooting", "IfcPile", "IfcColumn", "IfcBeam", "IfcSlab", "IfcWall"] {
        for e in h.all(class) {
            assert!(on.contains(e["guid"].as_str().unwrap()), "{} is on no scheme", e["name"]);
        }
    }
    let mut seen = 0;
    for s in &schemes {
        for row in s.rows("Марка").iter().filter(|r| r.len() > 2) {
            let (mark, sheet) = (&row[0].1, &row[1].1);
            // as many marks on the scheme as the table says
            let n: usize = row.iter().find_map(|c| c.1.parse().ok()).unwrap();
            assert_eq!(s.words("TEXT").iter().filter(|t| t.words == *mark).count(), n, "{} {mark}", s.name);
            match sheet.strip_prefix("лист ") {
                Some(no) => {
                    let to = &sheets[no.parse::<usize>().unwrap() - 1];
                    assert!(to.kind == "steel" && to.words("TEXT").iter().any(|t| t.words == *mark || t.words.starts_with(&format!("{mark} ")) || t.words.starts_with(&format!("{mark}."))), "{mark} is not on sheet {no}");
                }
                None => assert!(mark.starts_with("См") && row.iter().any(|c| c.1 == "без арматуры"), "{row:?}"),
            }
            seen += 1;
        }
    }
    assert!(seen > 6, "{r}");
}

/// A pile that is driven comes from the works and is not cast on the site: its mark says so. One that the model does not tell of
/// is cast.
#[test]
fn a_driven_pile_has_the_letters_of_one_that_comes_ready() {
    let d = desk("driven");
    let path = d.0.join("driven.ifc");
    let text: Vec<String> = small().ifc().lines().map(|l| if l.contains("=IFCPILE(") && !l.contains("'P6'") { l.replace(",$,$);", ",$,.DRIVEN.,$);") } else { l.to_string() }).collect();
    std::fs::write(&path, text.join("\n")).unwrap();
    let h = House::open(&path);
    let marks = |lang: &str, first: &str| -> Vec<(String, usize)> {
        let (_, sheets) = h.sheets(&["schemes"], lang);
        let plan = sheets.iter().find(|s| s.kind == "scheme").unwrap();
        let said: Vec<String> = plan.words("TEXT").iter().map(|t| t.words.clone()).filter(|t| t.starts_with(first) && t.ends_with(|c: char| c.is_ascii_digit()) && t.chars().count() < 5).collect();
        let kinds: BTreeSet<&String> = said.iter().collect();
        kinds.into_iter().map(|k| (k.clone(), said.iter().filter(|t| *t == k).count())).collect()
    };
    assert_eq!(marks("ru", "С"), [("Св1".to_string(), 5), ("См1".to_string(), 1)]);
    assert_eq!(marks("en", "P"), [("P1".to_string(), 5), ("P2".to_string(), 1)]);
}

/// Where an opening is there is no concrete: neither on the drawing nor in the table. Before, the slab was drawn whole.
#[test]
fn an_opening_is_cut_out_of_the_concrete() {
    let d = desk("opening");
    let h = laid(&d);
    let (_, sheets) = h.sheets(&["steel"], "ru");
    let slab = sheets.iter().find(|s| s.name.starts_with("Плита")).unwrap();
    assert!(slab.things.iter().filter(|t| t.kind == "LWPOLYLINE" && t.layer == "WALL").count() >= 2, "no outline of the opening");
    // 12.4 by 5.4 m, 0.2 m thick, without 1.5 by 2 m
    let concrete: Vec<String> = slab.rows("Поз.").into_iter().filter(|r| r.iter().any(|c| c.1.starts_with("Бетон"))).map(|r| r[1].1.clone()).collect();
    assert_eq!(concrete, ["12,79"]);
}

#[test]
fn the_same_model_gives_the_same_drawings_in_every_language() {
    let d = desk("same");
    let h = laid(&d);
    let (_, one) = h.sheets(&ALL, "ru");
    let (_, two) = h.sheets(&ALL, "ru");
    assert!(one.len() == two.len() && one.iter().zip(&two).all(|(a, b)| a.text == b.text));
    for lang in ["en", "zh", "es", "th"] {
        let (r, sheets) = h.sheets(&ALL, lang);
        assert_eq!(r["problems"], 0, "{lang}: {r}");
        assert_eq!(sheets.len(), one.len());
        let russian: Vec<&str> = sheets.iter().filter(|s| s.kind != "general").flat_map(|s| &s.things).map(|t| t.words.as_str()).filter(|w| w.chars().any(|c| ('а'..='я').contains(&c)) && !w.contains("Разраб")).collect();
        assert!(russian.is_empty(), "{lang}: {russian:?}");
    }
}

/// A sheet that was drawn a moment ago and read again: nobody has touched it, so nothing in it is the work of a person.
#[test]
fn nobody_has_touched_a_new_sheet() {
    let d = desk("untouched");
    let fixture = |n: &str| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(n);
    let all = json!(["general", "plans", "schemes", "formwork", "steel", "nodes", "embeds", "bars"]);
    for (h, what) in [(laid(&d), all.clone()), (House::open(&fixture("rebar.ifc")), all), (House::open(&fixture("sikkatu-house-b.ifc")), json!(["general", "plans"]))] {
        for lang in ["en", "ru", "th"] {
            let files: Vec<PathBuf> = h.op(json!({"op": "sheet_set", "what": what, "lang": lang, "max_reply_bytes": 0}))["sheets"].as_array().unwrap().iter().enumerate().map(|(i, s)| {
                let f = d.0.join(format!("{lang}-{i}.dxf"));
                std::fs::write(&f, s["text"].as_str().unwrap()).unwrap();
                f
            }).collect();
            let again = h.op(json!({"op": "sheet_set", "what": what, "lang": lang, "old": files, "dry": true, "max_reply_bytes": 0}));
            for s in again["sheets"].as_array().unwrap() {
                assert_eq!((&s["state"], &s["by_hand"]), (&json!("same"), &json!({"added": 0, "changed": 0, "deleted": 0, "dropped": 0, "doubtful": []})), "{}", s["name"]);
            }
        }
    }
}

/// Sheets that another program has made: they are numbered and nothing on them is drawn anew.
#[test]
fn ready_sheets_are_collected_and_numbered() {
    let d = desk("ready");
    let h = laid(&d);
    let (_, sheets) = h.sheets(&["steel"], "ru");
    let mut paths = Vec::new();
    for (i, s) in sheets.iter().take(2).enumerate() {
        // as another program leaves it: without our record
        let path = d.0.join(format!("S-{:02}.dxf", i + 1));
        std::fs::write(&path, s.text.replace("SIKKATU_SHEET", "ANOTHER_THING")).unwrap();
        paths.push(json!(path));
    }
    let theirs = House::open(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-house-b.ifc"));
    // what SIKKATU has reckoned it draws itself
    assert_eq!(theirs.refused(json!({"op": "sheet_set", "what": ["steel"]})), "sikkatu_draws_itself");
    let bare = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-s01.dxf");
    assert_eq!(theirs.refused(json!({"op": "sheet_set", "what": ["general"], "ready": [bare]})), "sheet_no_frame");
    let r = theirs.op(json!({"op": "sheet_set", "what": ["general", "steel", "schemes"], "ready": paths, "stamp": {"code": "7-8", "object": "House", "organisation": "Another studio"}}));
    let told: Vec<(&str, &str)> = r["sheets"].as_array().unwrap().iter().map(|s| (s["kind"].as_str().unwrap(), s["name"].as_str().unwrap())).collect();
    assert_eq!(told, [("general", "Общие данные"), ("ready", sheets[0].name.as_str()), ("ready", sheets[1].name.as_str())]);
    for (i, s) in r["sheets"].as_array().unwrap().iter().enumerate().skip(1) {
        let new = things(s["text"].as_str().unwrap());
        let words = |t: &[Thing]| -> Vec<String> { let mut w: Vec<String> = t.iter().filter(|t| t.kind == "TEXT").map(|t| t.words.clone()).collect(); w.sort(); w };
        let (was, now) = (words(&sheets[i - 1].things), words(&new));
        let gone: Vec<&String> = was.iter().filter(|w| !now.contains(w)).collect();
        assert!(now.contains(&(i + 1).to_string()), "sheet {i} has no number");
        assert!(gone.len() <= 1 && gone.iter().all(|w| w.parse::<u32>().is_ok()), "{gone:?}");
        // the bars are all there, and what somebody has written stays
        assert_eq!(new.iter().filter(|t| t.layer == "REBAR").count(), sheets[i - 1].things.iter().filter(|t| t.layer == "REBAR").count());
        assert!(now.contains(&"1-2-КЖ".to_string()) && now.contains(&"Studio".to_string()));
        assert_eq!(s["other_words"], json!(["1", "9"]));
    }
    // the next time they are among the old ones: they are taken again with what was written into them, and once only
    let mut old = Vec::new();
    for s in r["sheets"].as_array().unwrap() {
        let path = d.0.join(s["file"].as_str().unwrap());
        std::fs::write(&path, s["text"].as_str().unwrap()).unwrap();
        old.push(json!(path));
    }
    let hand = House::open(&PathBuf::from(old[1].as_str().unwrap()));
    hand.op(json!({"op": "edit", "target": null, "action": "add", "params": {"type": "TEXT", "geom": {"at": [100, 100], "height": 50, "text": "look here"}}}));
    hand.op(json!({"op": "save_as_dxf", "path": old[1], "overwrite": true}));
    let again = theirs.op(json!({"op": "sheet_set", "old": old}));
    let list = again["sheets"].as_array().unwrap();
    assert_eq!(list.iter().map(|s| s["state"].as_str().unwrap()).collect::<Vec<_>>(), ["same"; 3], "{:?}", list[0]["words_now"]);
    assert_eq!(things(list[1]["text"].as_str().unwrap()).iter().filter(|t| t.words == "look here").count(), 1);
    assert_eq!(list[1]["from"], "S-01.dxf");
    // ---- the bars on them count: with two sheets some are missing, with all of them none
    let every: Vec<Value> = sheets.iter().enumerate().map(|(i, s)| { let p = d.0.join(format!("S-{:02}.dxf", i + 1)); std::fs::write(&p, s.text.replace("SIKKATU_SHEET", "ANOTHER_THING")).unwrap(); json!(p) }).collect();
    let count = |list: &[Value]| { let b = h.op(json!({"op": "sheet_set", "what": ["general"], "ready": list, "dry": true}))["bars"].clone(); (b["drawn"].as_u64().unwrap(), b["total"].as_u64().unwrap()) };
    let ((some, all), (whole, of)) = (count(&every[..2]), count(&every));
    assert!(some > 0 && some < all && (whole, of) == (all, all), "{some} {whole} {all}");
    // and none are left when none are named
    let none = theirs.op(json!({"op": "sheet_set", "old": old, "ready": [], "what": ["general", "plans"], "dry": true}));
    assert_eq!((none["total"].as_u64(), none["gone"].as_array().map(Vec::len)), (Some(3), Some(2)));
}

/// A drawing that another program could have made: an A3 at 1:50 with its frame, a word that sends to a sheet, and a line for a
/// bar. `corner`: the lines of its title block, on the paper.
fn foreign(corner: &[[f64; 4]], words: &[(f64, f64, f64, &str)]) -> String {
    let mut s = String::from("0\nSECTION\n2\nENTITIES\n");
    let k = 50.0;
    let mut ring = |b: [f64; 4], layer: &str| {
        s += &format!("0\nLWPOLYLINE\n8\n{layer}\n90\n4\n70\n1\n");
        for (x, y) in [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])] {
            s += &format!("10\n{}\n20\n{}\n", x * k, y * k);
        }
    };
    ring([0.0, 0.0, 420.0, 297.0], "PAPER");
    ring([20.0, 5.0, 415.0, 292.0], "FRAME");
    corner.iter().for_each(|b| ring(*b, "BLOCK"));
    for (x, y, h, t) in words {
        let refers = if t.starts_with("R-") { format!("1001\nSKT\n1000\nsheet:{t}\n") } else { String::new() };
        s += &format!("0\nTEXT\n8\nMARKS\n10\n{}\n20\n{}\n40\n{}\n1\n{t}\n{refers}", x * k, y * k, h * k);
    }
    s + "0\nENDSEC\n0\nEOF\n"
}

/// The letter that the name of a file begins with is its section: a set of its own with its mark, its general data and its
/// numbers. A sheet that sends to another one has the number that this one got.
#[test]
fn every_section_is_a_set_of_its_own() {
    let d = desk("sections");
    let theirs = House::open(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-house-b.ifc"));
    let put = |name: &str, text: String| { let p = d.0.join(name); std::fs::write(&p, text).unwrap(); json!(p) };
    let note = |t| foreign(&[], &[(100.0, 200.0, 2.5, t), (100.0, 100.0, 2.5, "R-04")]);
    let files = vec![put("R-10_joints.dxf", note("R-02")), put("S-01_footings.dxf", note("R-04")), put("R-04_rafters.dxf", note("R-10")), put("A-07_section.dxf", note("A"))];
    let stamp = json!({"code": "7-8"});
    let told = |r: &Value| -> Vec<(String, u64, String)> {
        r["sheets"].as_array().unwrap().iter().map(|s| (s["set"].as_str().unwrap_or("").to_string(), s["no"].as_u64().unwrap(), s["from"].as_str().or(s["kind"].as_str()).unwrap().to_string())).collect()
    };
    let r = theirs.op(json!({"op": "sheet_set", "what": ["general", "plans"], "stamp": stamp, "ready": files, "max_reply_bytes": 0}));
    let want = [
        ("АР", 1, "general"), ("АР", 2, "plan"), ("АР", 3, "plan"), ("АР", 4, "A-07_section.dxf"),
        ("КЖ", 1, "general"), ("КЖ", 2, "S-01_footings.dxf"), ("КД", 1, "general"), ("КД", 2, "R-04_rafters.dxf"), ("КД", 3, "R-10_joints.dxf"),
    ];
    assert_eq!(told(&r), want.map(|w| (w.0.to_string(), w.1, w.2.to_string())));
    let sheets = r["sheets"].as_array().unwrap();
    let words = |i: usize| -> Vec<String> { things(sheets[i]["text"].as_str().unwrap()).into_iter().filter(|t| t.kind == "TEXT").map(|t| t.words).collect() };
    let has = |i: usize, w: &str| words(i).iter().any(|t| t == w);
    // the first of the general data names the sets, and each has a list of its own sheets with the names of the files
    assert!(has(0, "7-8-КД") && has(0, "Конструкции деревянные") && has(0, "Ведомость основных комплектов рабочих чертежей") && !has(6, "7-8-КЖ"));
    assert!(has(6, "R-04") && has(6, "R-10") && !has(6, "S-01"), "{:?}", words(6));
    // sent to by the number in the set; from another set with its mark; one that is not here keeps its name
    assert!(has(7, "3") && has(7, "2") && !has(7, "R-10") && has(8, "R-02") && has(5, "КД-2"), "{:?} {:?} {:?}", words(7), words(8), words(5));
    // nothing stood in the corner: the title block was drawn, and the file gave the name
    for (i, name) in [(7, "R-04_rafters"), (8, "R-10_joints")] {
        assert!(has(i, "7-8-КД") && has(i, name) && has(i, "Стадия"), "{:?}", words(i));
        assert!(!sheets[i]["problems"].as_array().unwrap().iter().any(|p| p["code"] == "no_title_block" || p["code"] == "other_block"), "{}", sheets[i]["problems"]);
    }
    let names: BTreeSet<&str> = sheets.iter().map(|s| s["file"].as_str().unwrap()).collect();
    assert!(names.len() == sheets.len() && names.contains("7-8-КД-2.dxf"), "{names:?}");
    // ---- the next time they are known again; one that comes anew takes the place of the one before it
    let old: Vec<Value> = sheets.iter().map(|s| put(s["file"].as_str().unwrap(), s["text"].as_str().unwrap().to_string())).collect();
    let again = theirs.op(json!({"op": "sheet_set", "old": old, "max_reply_bytes": 0}));
    assert_eq!(told(&again), told(&r));
    assert!(again["sheets"].as_array().unwrap().iter().all(|s| s["state"] == "same"), "{:?}", again["sheets"].as_array().unwrap().iter().map(|s| s["state"].clone()).collect::<Vec<_>>());
    let mut both = old[7..9].to_vec();
    both.push(files[2].clone());
    let r = theirs.op(json!({"op": "sheet_set", "what": ["general"], "ready": both, "stamp": {"code": "7-8", "marks": {"R": "КД1"}}, "max_reply_bytes": 0}));
    assert_eq!(told(&r).iter().map(|t| t.2.as_str()).collect::<Vec<_>>(), ["general", "R-04_rafters.dxf", "R-10_joints.dxf"]);
    assert_eq!(r["sets"], json!([{"letter": "R", "mark": "КД1", "designation": "7-8-КД1"}]));
    assert_eq!(theirs.refused(json!({"op": "sheet_set", "ready": files, "stamp": {"code": "7-8", "marks": {"R": "КЖ"}}})), "same_mark");
    assert_eq!(theirs.refused(json!({"op": "sheet_set", "ready": files, "stamp": {"designation": "7-8-КЖ"}})), "param_bad_value");
}

/// General data that another program has made stand first in a set of its sheets, and nothing is drawn beside them. In a set
/// with sheets of the program they are one sheet more: its own general data have the list of all.
#[test]
fn general_data_of_another_program_do_not_push_ours_out() {
    let d = desk("general");
    let theirs = House::open(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-house-b.ifc"));
    let put = |name: &str, called: &str| {
        let p = d.0.join(name);
        std::fs::write(&p, foreign(&[[235.0, 5.0, 415.0, 35.0]], &[(237.0, 28.0, 3.5, "House"), (237.0, 16.0, 4.0, called), (237.0, 6.0, 2.0, "Sizes are in millimetres, levels in metres")])).unwrap();
        json!(p)
    };
    let told = |r: &Value| -> Vec<(String, String)> { r["sheets"].as_array().unwrap().iter().map(|s| (s["kind"].as_str().unwrap().to_string(), s["name"].as_str().unwrap().to_string())).collect() };
    let files = [put("1-rafters.dxf", "Rafters"), put("2-general.dxf", "Общие данные")];
    let r = theirs.op(json!({"op": "sheet_set", "what": ["general"], "ready": files, "stamp": {"code": "7-8"}, "max_reply_bytes": 0}));
    assert_eq!(told(&r), [("ready", "Общие данные"), ("ready", "Rafters")].map(|t| (t.0.to_string(), t.1.to_string())));
    let r = theirs.op(json!({"op": "sheet_set", "what": ["general", "plans"], "ready": files, "stamp": {"code": "7-8"}, "max_reply_bytes": 0}));
    let list = told(&r);
    assert_eq!((list[0].0.as_str(), list[1].0.as_str(), list.last().unwrap().1.as_str()), ("general", "plan", "Общие данные"), "{list:?}");
    assert_eq!(list.iter().filter(|t| t.0 == "ready").count(), 2, "{list:?}");
    // the list of the sheets names it with the number that it has
    let words: Vec<String> = things(r["sheets"][0]["text"].as_str().unwrap()).into_iter().filter(|t| t.kind == "TEXT").map(|t| t.words).collect();
    assert!(words.iter().filter(|w| *w == "Общие данные").count() >= 3, "{words:?}");
}

/// A ready sheet with a title block of another form: nothing is written over it, its name is read from it, and it is told.
#[test]
fn a_title_block_of_another_form_is_left_alone() {
    let d = desk("other-form");
    let theirs = House::open(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-house-b.ifc"));
    let path = d.0.join("R-04_rafters.dxf");
    let text = foreign(&[[235.0, 5.0, 415.0, 35.0]], &[(237.0, 28.0, 3.5, "House"), (237.0, 16.0, 4.0, "Rafters"), (360.0, 28.0, 5.0, "R-04"), (237.0, 6.0, 2.0, "Sizes are in millimetres, levels in metres")]);
    std::fs::write(&path, &text).unwrap();
    let r = theirs.op(json!({"op": "sheet_set", "what": ["general"], "ready": [path], "stamp": {"code": "7-8", "object": "Дом", "people": [{"role": "Разраб.", "name": "Иванов"}]}, "max_reply_bytes": 0}));
    let s = &r["sheets"][1];
    assert_eq!((&s["name"], &s["no"], &s["paper"], &s["scale"]), (&json!("Rafters"), &json!(2), &json!("A3"), &json!(50.0)));
    let codes: Vec<&str> = s["problems"].as_array().unwrap().iter().map(|p| p["code"].as_str().unwrap()).collect();
    assert_eq!(codes, ["other_block"]);
    let words = |t: &str| -> Vec<String> { things(t).into_iter().filter(|t| t.kind == "TEXT").map(|t| t.words).collect() };
    // all of it stays, but for the word that says which sheet this is by its `sheet:R-04`
    assert_eq!(words(s["text"].as_str().unwrap()), words(&text).into_iter().map(|w| if w == "R-04" { "2".to_string() } else { w }).collect::<Vec<_>>());
    // and the same is said of it by itself
    let alone = ok(json!({"op": "sheet_check", "path": path}));
    assert_eq!(alone["problems"].as_array().unwrap().iter().map(|p| p["code"].as_str().unwrap()).collect::<Vec<_>>(), ["other_block"], "{alone}");
}

/// How much formwork and concrete the small frame takes, against numbers that were reckoned by hand from its sizes.
#[test]
fn the_formwork_is_what_a_hand_count_gives() {
    let d = desk("boards");
    let h = laid(&d);
    let v = h.op(json!({"op": "formwork"}));
    let near = |x: &Value, want: f64, what: &str| assert!((x.as_f64().unwrap() - want).abs() < 0.0051, "{what}: {x} and not {want}");
    let kind = |k: &str| v["kinds"].as_array().unwrap().iter().find(|x| x["kind"] == k).unwrap_or_else(|| panic!("no {k} in {v}")).clone();
    // six footings 1.6 by 1.6 and 0.6 high, at their sides alone
    near(&kind("footing")["side"], 6.0 * 4.0 * 1.6 * 0.6, "footings");
    near(&kind("footing")["soffit"], 0.0, "under the footings");
    // the slab 12.4 by 5.4 without its opening, the beams and what of the columns stands out beside them; its edges and those of the opening
    near(&kind("slab")["soffit"], 12.4 * 5.4 - 1.5 * 2.0 - 2.0 * 12.4 * 0.3 - 3.0 * 4.6 * 0.3 - 6.0 * 0.4 * 0.1, "under the slab");
    near(&kind("slab")["side"], (2.0 * (12.4 + 5.4) + 2.0 * (1.5 + 2.0)) * 0.2, "edges of the slab");
    // the beams between the columns, 0.4 of them under the slab, and the four ends that look out
    near(&kind("beam")["soffit"], 2.0 * (12.4 - 1.2) * 0.3 + 3.0 * 4.6 * 0.3, "under the beams");
    near(&kind("beam")["side"], (4.0 * (12.4 - 1.2) + 6.0 * 4.6 + 4.0 * 0.3) * 0.4, "sides of the beams");
    // a column all round up to the beams, and what of it the beams leave free
    near(&kind("column")["side"], 6.0 * (1.6 * 3.0 + (0.4 + 3.0 * 0.1) * 0.4), "columns");
    near(&kind("wall")["area"], 2.0 * (4.0 + 0.2) * 2.4, "wall");
    // a pile is cast in the ground
    near(&kind("pile")["area"], 0.0, "piles");
    // what two of them fill is poured once
    let concrete = 6.0 * 1.6 * 1.6 * 0.6 + 6.0 * 0.09 * 4.0 + (12.4 * 5.4 - 3.0) * 0.2 + (2.0 * 12.4 + 3.0 * 4.6) * 0.12 + 6.0 * (0.16 * 3.4 - 0.4 * 0.3 * 0.4) + 4.0 * 0.2 * 2.4;
    near(&v["concrete"], concrete, "concrete");
    // the bill has it by what it is of, and no waste is added to it
    let bill = h.op(json!({"op": "takeoff", "kinds": ["formwork"], "waste": 10}));
    assert_eq!((&bill["totals"]["formwork"]["area"], &bill["count"]), (&v["area"], &json!(0)));
    assert!(bill["totals"]["formwork"].get("waste").is_none(), "{bill}");
    assert_eq!(bill["rows"].as_array().unwrap().iter().map(|r| r["of"].as_str().unwrap()).collect::<Vec<_>>(), ["beam", "column", "footing", "slab", "wall"]);
}

/// The numbers of a cell as they are written.
fn number(t: &str) -> f64 {
    if t == "–" { 0.0 } else { t.replace(['\u{a0}', ' '], "").replace(',', ".").parse().unwrap_or_else(|_| panic!("{t} is no number")) }
}

/// The formwork drawings from the finished files alone: the tables together are what the model takes, every element that is cast
/// into boards is on them, the opening has its size, the sections have the heights.
#[test]
fn a_formwork_drawing_has_the_sizes_and_the_boards() {
    let d = desk("forms");
    let h = laid(&d);
    let (r, sheets) = h.sheets(&["formwork"], "ru");
    assert_eq!(r["problems"], 0, "{r}");
    assert!(sheets.iter().all(|s| s.kind == "formwork"));
    assert_eq!(sheets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Опалубка фундаментов", "Опалубка колонн, балок и плит на отм. +3,200", "Опалубка стен на отм. +3,200"]);
    let v = h.op(json!({"op": "formwork"}));
    let (mut boards, mut concrete) = (0.0, 0.0);
    for s in &sheets {
        let rows = s.boards();
        let (last, rest) = rows.split_last().unwrap();
        let sums: Vec<f64> = last[1..].iter().map(|c| number(&c.1)).collect();
        for i in 0..4 {
            let sum: f64 = rest.iter().map(|r| number(&r[r.len() - 4 + i].1)).sum();
            assert!((sum - sums[i]).abs() < 0.03, "{}: column {i} is {sum} and not {}", s.name, sums[i]);
        }
        boards += sums[2];
        concrete += sums[3];
    }
    assert!((boards - v["area"].as_f64().unwrap()).abs() < 0.02, "{boards} {}", v["area"]);
    let piles = v["kinds"].as_array().unwrap().iter().find(|k| k["kind"] == "pile").unwrap()["concrete"].as_f64().unwrap();
    assert!((concrete + piles - v["concrete"].as_f64().unwrap()).abs() < 0.02, "{concrete} {piles} {}", v["concrete"]);
    let on: BTreeSet<&str> = sheets.iter().flat_map(|s| s.said("guid:").into_iter().chain(s.said("also:"))).collect();
    for class in ["IfcFooting", "IfcColumn", "IfcBeam", "IfcSlab", "IfcWall"] {
        for e in h.all(class) {
            assert!(on.contains(e["guid"].as_str().unwrap()), "{} is on no formwork drawing", e["name"]);
        }
    }
    let floor = &sheets[1];
    let words: BTreeSet<&str> = floor.things.iter().filter(|t| t.kind == "TEXT").map(|t| t.words.as_str()).collect();
    for w in ["1500×2000", "Бм1 300×400", "400×400", "1–1", "2–2", "+3,200", "+3,000", "+2,600", "-0,400"] {
        assert!(words.contains(w), "{w} is not in {words:?}");
    }
    assert!(words.iter().any(|w| w.ends_with(" t=200")), "{words:?}");
}

/// A storey of a cellar with nothing in it, a metre under the ground floor: what stands on the ground floor is not drawn on it,
/// and not counted twice.
#[test]
fn what_stands_on_the_next_floor_is_not_of_this_one() {
    let d = desk("cellar");
    let path = d.0.join("house.ifc");
    let cellar = "#90001=IFCCARTESIANPOINT((0.,0.,-1.));\n#90002=IFCAXIS2PLACEMENT3D(#90001,$,$);\n#90003=IFCLOCALPLACEMENT($,#90002);\n#90004=IFCBUILDINGSTOREY('0cellarcellarcellar001',$,'Cellar',$,$,#90003,$,$,.ELEMENT.,-1.);\nENDSEC;\nEND-ISO";
    let text = small().ifc();
    assert_eq!(text.matches("ENDSEC;\nEND-ISO").count(), 1);
    std::fs::write(&path, text.replace("ENDSEC;\nEND-ISO", cellar)).unwrap();
    let h = House::open(&path);
    for name in ["K1", "S1", "B1", "W1"] {
        let g = h.all("IfcElement").iter().find(|e| e["name"] == name).unwrap()["guid"].clone();
        h.op(json!({"op": "edit", "target": g, "action": "lay_rebar", "params": {}, "allow_empty": true}));
    }
    let (_, sheets) = h.sheets(&["schemes", "formwork"], "ru");
    let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert!(!names.iter().any(|n| n.contains("-1,000")), "{names:?}");
    let boards: f64 = sheets.iter().filter(|s| s.kind == "formwork").map(|s| { let r = s.boards(); let l = &r[r.len() - 1]; number(&l[l.len() - 2].1) }).sum();
    let v = h.op(json!({"op": "formwork"}));
    assert!((boards - v["area"].as_f64().unwrap()).abs() < 0.02, "{boards} {}", v["area"]);
}

/// A column that goes up through two floors in one piece is cast up to each of them: a half of it is on either sheet, and the
/// concrete where it goes through the slab is that of the slab.
#[test]
fn a_column_through_two_floors_is_cast_floor_by_floor() {
    let mut c: Vec<(&'static str, &'static str, P, P)> = Vec::new();
    for (n, x, y) in [("K1", 0.0, 0.0), ("K2", 4.0, 0.0), ("K3", 0.0, 4.0), ("K4", 4.0, 4.0)] {
        c.push(("IFCCOLUMN", n, [x, y, 0.0], [x + 0.3, y + 0.3, 6.0]));
    }
    c.push(("IFCSLAB", "S1", [0.0, 0.0, 2.8], [4.3, 4.3, 3.0]));
    c.push(("IFCSLAB", "S2", [0.0, 0.0, 6.0], [4.3, 4.3, 6.2]));
    let f = Frame { cast: c, bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE };
    let d = desk("tall");
    let path = d.0.join("house.ifc");
    std::fs::write(&path, f.ifc()).unwrap();
    let h = House::open(&path);
    for name in ["K1", "S1"] {
        let g = h.all("IfcElement").iter().find(|e| e["name"] == name).unwrap()["guid"].clone();
        h.op(json!({"op": "edit", "target": g, "action": "lay_rebar", "params": {}, "allow_empty": true}));
    }
    let (_, sheets) = h.sheets(&["formwork"], "ru");
    assert_eq!(sheets.len(), 2, "{:?}", sheets.iter().map(|s| &s.name).collect::<Vec<_>>());
    let mut all = 0.0;
    for (s, high) in sheets.iter().zip([2.8, 3.0]) {
        let mine: Vec<Vec<(f64, String)>> = s.boards().into_iter().filter(|r| r[0].1.starts_with("Км")).collect();
        assert!(!mine.is_empty() && mine.iter().all(|r| r[1].1.ends_with("H=3000")), "{mine:?}");
        let sum = |i: usize| mine.iter().map(|r| number(&r[r.len() - i].1)).sum::<f64>();
        assert!((sum(2) - 4.0 * 1.2 * high).abs() < 0.03 && (sum(1) - 4.0 * 0.09 * high).abs() < 0.03, "{mine:?}");
        all += sum(2);
    }
    let v = h.op(json!({"op": "formwork"}));
    let columns = v["kinds"].as_array().unwrap().iter().find(|k| k["kind"] == "column").unwrap()["area"].as_f64().unwrap();
    assert!((all - columns).abs() < 0.03, "{all} {columns}");
}

/// Steel that is cast in: every part is drawn where it stands and listed once, and every mark has a drawing of its own.
#[test]
fn parts_that_are_cast_in_have_their_places_and_their_drawings() {
    let d = desk("parts");
    let h = laid(&d);
    let named = |n: &str| h.all("IfcElement").iter().find(|e| e["name"] == n).unwrap()["guid"].clone();
    for (n, p) in [
        ("S1", json!({"at": [4.0, 2.5, 3.0], "face": [0.0, 0.0, -1.0]})),
        ("S1", json!({"at": [4.5, 1.0, 3.0], "face": [0.0, 0.0, -1.0]})),
        ("K1", json!({"at": [-0.2, 0.0, 1.5], "face": [-1.0, 0.0, 0.0], "plate": [0.2, 0.2, 0.01], "d": 0.012})),
        ("F1", json!({"at": [0.5, 0.5, -0.4], "face": [0.0, 0.0, 1.0], "bolt": "plate", "d": 0.016, "count": [2, 1], "spacing": [0.2, 0.2]})),
    ] {
        h.op(json!({"op": "edit", "target": named(n), "action": "add_embed", "params": p}));
    }
    let (r, sheets) = h.sheets(&["general", "schemes", "formwork", "steel", "bars", "embeds"], "ru");
    assert_eq!((&r["problems"], &r["bars"]["missing"]), (&json!(0), &json!([])), "{r}");
    let v = h.op(json!({"op": "rebar_schedule"}));
    let marks = v["embeds"].as_array().unwrap();
    assert_eq!(marks.iter().map(|m| (m["mark"].as_str().unwrap(), m["count"].as_u64().unwrap())).collect::<Vec<_>>(), [("МН1", 2), ("МН2", 1), ("АБ1", 2)], "{v}");
    // ---- the list: every mark once, with its number and its mass, and every part by its place
    let list = sheets.iter().find(|s| s.kind == "embeds").unwrap();
    let rows = list.rows_within("Марка", 180.0);
    for m in marks {
        let r = rows.iter().find(|r| r.len() > 5 && r[0].1 == m["mark"].as_str().unwrap()).unwrap_or_else(|| panic!("{m} in {rows:?}"));
        assert_eq!((r[r.len() - 3].1.parse::<u64>().ok(), (number(&r[r.len() - 2].1) - m["mass_each"].as_f64().unwrap()).abs() < 0.006), (m["count"].as_u64(), true), "{r:?} {m}");
    }
    // from the edges of the slab, that begins at -0.2 both ways
    let places: Vec<Vec<String>> = list.rows_within("№", 180.0).into_iter().map(|r| r.into_iter().map(|c| c.1).collect()).collect();
    for want in [["МН1", "Пм1", "низ", "4200 от края", "2700 от края", "+3,000"], ["МН1", "Пм1", "низ", "4700 от края", "1200 от края", "+3,000"], ["МН2", "Км1", "бок", "0 от края", "200 от края", "+1,500"]] {
        assert!(places.iter().any(|r| r.len() == 7 && r[1..] == want), "{want:?} in {places:?}");
    }
    // ---- every part is drawn on the formwork drawing of its element, with its mark
    let forms: Vec<&Sheet> = sheets.iter().filter(|s| s.kind == "formwork").collect();
    let drawn: BTreeSet<&str> = forms.iter().flat_map(|s| s.said("guid:")).collect();
    for g in marks.iter().flat_map(|m| m["guids"].as_array().unwrap()) {
        assert!(drawn.contains(g.as_str().unwrap()), "{g} is on no formwork drawing");
    }
    assert!(forms.iter().any(|s| s.things.iter().any(|t| t.kind == "TEXT" && t.words.starts_with("МН1"))));
    // ---- a drawing of its own for each that is made, named in the documents of the set; bolts are bought
    let products: Vec<&Sheet> = sheets.iter().filter(|s| s.kind == "product").collect();
    assert_eq!(products.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Изделие закладное МН1", "Изделие закладное МН2"]);
    let general = &sheets[0];
    for (s, by) in products.iter().zip(["1-2-КЖ.И-МН1", "1-2-КЖ.И-МН2"]) {
        for (of, what) in [(*s, "its own title block"), (general, "the documents of the set"), (list, "the list")] {
            assert!(of.things.iter().any(|t| t.words == by), "{by}: {what}");
        }
    }
    // the masses of the rows are the mass of the part: 1.41 of the plate, 4 x 0.09 of the bars, 4 x 0.10 of the plates at the ends
    let sum = |s: &Sheet| s.rows_within("Поз.", 160.0).iter().filter(|r| r.len() >= 5 && r[0].1.parse::<u32>().is_ok()).map(|r| r[r.len() - 2].1.parse::<f64>().unwrap() * number(&r[r.len() - 1].1)).sum::<f64>();
    for (s, m) in products.iter().zip(marks) {
        assert!((sum(s) - m["mass_each"].as_f64().unwrap()).abs() < 0.05, "{} {m}", sum(s));
    }
    // ---- and the steel of them is in the table of the steel
    let table = sheets.iter().filter(|s| s.kind == "bars").flat_map(|s| s.words("TABLE")).any(|t| t.words == "Изделия закладные");
    assert!(table);
}

/// Walls that meet are tied to one another, and the details show it: a corner, a wall that ends at another one, a floor on walls.
#[test]
fn details_show_how_walls_and_a_floor_are_tied() {
    let c: Vec<(&'static str, &'static str, P, P)> = vec![
        ("IFCFOOTING", "F1", [-0.2, -0.2, -0.4], [5.2, 0.4, 0.0]),
        ("IFCWALL", "W1", [0.0, 0.0, 0.0], [5.0, 0.2, 2.8]),
        ("IFCWALL", "W2", [2.4, 0.2, 0.0], [2.6, 3.2, 2.8]),
        ("IFCWALL", "W3", [4.8, 0.2, 0.0], [5.0, 3.2, 2.8]),
        ("IFCSLAB", "S1", [0.0, 0.0, 2.8], [5.0, 3.2, 3.0]),
    ];
    let d = desk("nodes");
    let path = d.0.join("house.ifc");
    std::fs::write(&path, Frame { cast: c, bars: Vec::new(), opening: None, pipe: None, steel: "A500C", concrete: rebar_frame::CONCRETE }.ifc()).unwrap();
    let h = House::open(&path);
    let guid = |n: &str| h.all("IfcElement").iter().find(|e| e["name"] == n).unwrap()["guid"].clone();
    for n in ["F1", "W1", "S1"] {
        h.op(json!({"op": "edit", "target": guid(n), "action": "lay_rebar", "params": {"all": true}, "allow_empty": true}));
    }
    let v = h.op(json!({"op": "rebar_check", "norm": "sp63"}));
    assert_eq!(v["counts"], json!({}), "{}", v["findings"]);
    // ---- the wall that ends at another one, and the one of the corner, have bars that go on into it before its far bars
    let cube = |g: &str| -> Vec<f64> { h.op(json!({"op": "bbox", "guid": g}))["bbox"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect() };
    let bars: Vec<(String, Vec<f64>)> = h.all("IfcReinforcingBar").iter().map(|b| b["guid"].as_str().unwrap().to_string()).map(|g| (g.clone(), cube(&g))).collect();
    let tied = |x: [f64; 2]| bars.iter().filter(|(_, b)| b[0] > x[0] && b[3] < x[1] && b[1] > 0.02 && b[1] < 0.06 && b[4] > 0.5 && b[4] < 1.5 && b[5] - b[2] < 0.02).map(|x| x.0.clone()).collect::<BTreeSet<_>>();
    let (tee, corner) = (tied([2.4, 2.6]), tied([4.8, 5.0]));
    // one to every 200 mm of a wall of 2.8 m
    assert!(tee.len() >= 12 && corner.len() >= 12, "{} {}", tee.len(), corner.len());
    // ---- a detail of each kind, numbered through; the layouts send to them
    let (r, sheets) = h.sheets(&["schemes", "nodes"], "ru");
    assert_eq!(r["problems"], 0, "{r}");
    let last = sheets.last().unwrap();
    assert_eq!((sheets.iter().filter(|s| s.kind == "nodes").count(), last.name.as_str(), last.k), (1, "Узлы 1 – 6", 15.0));
    let titles: Vec<&str> = last.things.iter().filter(|t| t.words.starts_with("Узел")).map(|t| t.words.as_str()).collect();
    for (what, n) in [("опирание на фундамент", 1), ("сопряжение с перекрытием", 3), ("сопряжение стен, план", 2)] {
        assert_eq!(titles.iter().filter(|t| t.contains(what)).count(), n, "{titles:?}");
    }
    // a call-out has the number of the detail over that of its sheet
    let walls: Vec<&str> = sheets[1].things.iter().filter(|t| t.layer == "TEXT").map(|t| t.words.as_str()).filter(|w| w.parse::<u32>().is_ok()).collect();
    for n in ["2", "3", "5", "6"] {
        assert!(walls.contains(&n), "detail {n}: {walls:?}");
    }
    assert!(walls.iter().filter(|w| **w == "4").count() >= 5, "{walls:?}");
    // they have bars, though those are on no sheet of this set
    assert!(!sheets.iter().flat_map(|s| &s.things).any(|t| t.words == "без арматуры"));
    // ---- and a line of a detail stands for a bar of the model
    let seen: BTreeSet<String> = last.said("bar:").into_iter().map(str::to_string).collect();
    assert!(seen.iter().all(|g| bars.iter().any(|b| b.0 == *g)) && !seen.is_disjoint(&tee) && !seen.is_disjoint(&corner), "{seen:?}");
}
