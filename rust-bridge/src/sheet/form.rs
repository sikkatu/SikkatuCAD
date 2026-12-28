// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The frame of a sheet and its title block. What they look like stands in one file (`assets/sheets`): the forms of
//! ГОСТ Р 21.101-2026 line by line, the papers, the widths of the lines and the words in the languages of the app. SIKKATU reads the
//! same file, so that the sheets of both programs are one set.
//!
//! A title block says only what it was given. A name, a signature or a date that nobody has given stays an empty cell.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{json, Value as J};

use super::pen::{Sheet, Side, FRAME, PAPER, TITLE};
use super::place::{Box4, P2};
use crate::refusal::Refusal;
use crate::view::ApiErr;

/// The forms of the standard.
pub(crate) fn file() -> &'static J {
    static FILE: OnceLock<J> = OnceLock::new();
    FILE.get_or_init(|| serde_json::from_str(include_str!("../../assets/sheets/gost-r-21.101-2026.json")).expect("the file of the forms is checked by a test"))
}

fn list(v: &J) -> &[J] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn four(v: &J) -> [f64; 4] {
    [0, 1, 2, 3].map(|i| v[i].as_f64().unwrap_or(0.0))
}

pub(crate) const TONGUES: [&str; 5] = ["en", "ru", "zh", "es", "th"];

/// The key of a language in the file: Russian, English, Chinese, Spanish or Thai.
pub(crate) fn tongue(lang: &str) -> &'static str {
    match lang.get(..2).unwrap_or("").to_ascii_lowercase().as_str() {
        "ru" => "ru",
        "zh" => "zh",
        "es" => "es",
        "th" => "th",
        _ => "en",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Paper {
    pub name: String,
    pub size: P2,
}

impl Paper {
    pub fn of(name: &str) -> Option<Paper> {
        let (name, size) = file()["papers"].as_object()?.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))?;
        Some(Paper { name: name.clone(), size: [size[0].as_f64()?, size[1].as_f64()?] })
    }

    /// The frame from the lower left corner of the paper.
    pub fn frame(&self) -> Box4 {
        let edge = |k: &str| file()["frame"][k].as_f64().unwrap_or(5.0);
        [edge("left"), edge("bottom"), self.size[0] - edge("right"), self.size[1] - edge("top")]
    }

    /// The box of a form in the lower right corner of the frame.
    pub fn block(&self, size: P2) -> Box4 {
        let f = self.frame();
        [f[2] - size[0], f[1], f[2], f[1] + size[1]]
    }
}

/// The papers and scales that a kind of view is tried on, the first that has room for it.
pub(crate) fn tries(kind: &str) -> Vec<(Paper, f64)> {
    let each = list(&file()["pick"][kind]).iter().filter_map(|p| Some((Paper::of(p[0].as_str()?)?, list(&p[1]))));
    each.flat_map(|(p, scales)| scales.iter().filter_map(J::as_f64).map(move |s| (p.clone(), s))).collect()
}

/// The size of a form.
pub(crate) fn size(form: &str) -> P2 {
    let s = &file()["forms"][form]["size"];
    [s[0].as_f64().unwrap_or(0.0), s[1].as_f64().unwrap_or(0.0)]
}

/// What a title block says, by the numbers of its graphs; the rows of the people and of the changes after a point.
pub(crate) type Graphs = BTreeMap<String, String>;

/// Words of the request, kept short: a title block is no place for a page.
fn said(v: &J, key: &'static str) -> Result<String, ApiErr> {
    match v.get(key) {
        None | Some(J::Null) => Ok(String::new()),
        Some(J::String(s)) if s.chars().count() <= 300 => Ok(s.trim().to_string()),
        Some(J::String(_)) => Err(Refusal::bad("too_long", format!("\"{key}\" is longer than 300 letters")).param(key).into()),
        Some(_) => Err(Refusal::bad("param_bad_value", format!("\"{key}\" is a text")).param(key).into()),
    }
}

fn rows<'a>(v: &'a J, key: &'static str) -> Result<&'a [J], ApiErr> {
    match v.get(key) {
        None | Some(J::Null) => Ok(&[]),
        Some(J::Array(a)) if a.len() <= 50 => Ok(a),
        Some(_) => Err(Refusal::bad("param_bad_value", format!("\"{key}\" is a list")).param(key).into()),
    }
}

/// The people that sign: which row of the block each has. The first row is of who has drawn it, the last but one of who
/// has checked it against the standards; who answers for the whole stands in the last one.
fn row_of(role: &str, free: &mut Vec<usize>, all: usize) -> Option<usize> {
    let low: String = role.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
    let is = |words: &[&str]| words.iter().any(|w| low.starts_with(w));
    let want = if is(&["разраб", "drawn", "elabor", "设计", "制图", "เขียน"]) {
        1
    } else if is(&["пров", "check", "revis", "校对", "审核", "ตรวจ"]) {
        2
    } else if is(&["нконтр", "нормоконтр", "stdcheck", "standards", "normas", "标准", "มาตรฐาน"]) {
        all - 1
    } else if is(&["гип", "гап", "главн", "chief", "утв", "approv", "aprob", "批准", "审定", "อนุมัติ"]) {
        all
    } else {
        3
    };
    let i = free.iter().position(|r| *r == want).or_else(|| free.iter().position(|r| *r != all - 1 && *r != 1))?;
    Some(free.remove(i))
}

/// The graphs of a request: `designation`, `object`, `building`, `stage`, `organisation`, `customer`, `people` (`role`,
/// `name`, `date`), `changes` (`no`, `parts`, `sheet`, `document`, `date`) and `inventory` (`no`, `replaces`).
pub(crate) fn graphs(v: &J, form: &str) -> Result<Graphs, ApiErr> {
    if !v.is_object() && !v.is_null() {
        return Err(Refusal::bad("param_bad_value", "\"stamp\" is an object").param("stamp").into());
    }
    let mut g = Graphs::new();
    for (key, graph) in [("designation", "1"), ("object", "2"), ("building", "3"), ("stage", "6"), ("organisation", "9"), ("customer", "27")] {
        g.insert(graph.into(), said(v, key)?);
    }
    let all = list(&file()["forms"][form]["cells"]).iter().filter(|c| c["graph"].as_str().is_some_and(|g| g.starts_with("11."))).count();
    let mut free: Vec<usize> = (1..=all).collect();
    for p in rows(v, "people")? {
        let (role, name, date) = (said(p, "role")?, said(p, "name")?, said(p, "date")?);
        if role.is_empty() && name.is_empty() {
            continue;
        }
        let Some(r) = row_of(&role, &mut free, all) else {
            return Err(Refusal::bad("too_many_people", format!("this title block has {all} rows for people")).param("people").details(json!({"rows": all})).into());
        };
        for (n, t) in [(10, role), (11, name), (13, date)] {
            g.insert(format!("{n}.{r}"), t);
        }
    }
    for (i, c) in rows(v, "changes")?.iter().enumerate() {
        for (n, key) in [(14, "no"), (15, "parts"), (16, "sheet"), (17, "document"), (19, "date")] {
            g.insert(format!("{n}.{}", i + 1), said(c, key)?);
        }
    }
    for (i, a) in rows(v, "agreed")?.iter().enumerate() {
        for (n, key) in [("a10", "role"), ("a11", "name"), ("a13", "date")] {
            g.insert(format!("{n}.{}", i + 1), said(a, key)?);
        }
    }
    let inventory = v.get("inventory").unwrap_or(&J::Null);
    g.insert("20".into(), said(inventory, "no")?);
    g.insert("22".into(), said(inventory, "replaces")?);
    g.retain(|_, t| !t.is_empty());
    Ok(g)
}

/// Draws the paper, the frame and a title block of the standard, the lower left corner of the paper at `corner` of the
/// drawing. The graphs whose words do not go into their cells even at the least size.
pub(crate) fn draw(s: &mut Sheet, paper: &Paper, corner: P2, form: &str, g: &Graphs, lang: &str) -> Vec<String> {
    let whole = file();
    let (lang, f) = (tongue(lang), paper.frame());
    let of = &whole["forms"][form];
    let block = paper.block(size(form));
    s.on_paper(corner, |s| {
        edge(s, paper);
        let mut tight = Vec::new();
        strokes(s, of, [block[0], block[1]]);
        cells(s, of, [block[0], block[1]], g, lang, Side::Middle, &mut tight);
        let side = &whole["side"];
        strokes(s, side, [f[0], f[1]]);
        cells(s, side, [f[0], f[1]], g, lang, Side::Up, &mut tight);
        if g.keys().any(|k| k.starts_with('a')) {
            strokes(s, &side["agreed"], [f[0], f[1]]);
            cells(s, &side["agreed"], [f[0], f[1]], g, lang, Side::Up, &mut tight);
        }
        tight
    })
}

/// The title block alone, on a sheet that has its frame.
pub(crate) fn block(s: &mut Sheet, paper: &Paper, corner: P2, form: &str, g: &Graphs, lang: &str) {
    let of = &file()["forms"][form];
    let at = paper.block(size(form));
    s.on_paper(corner, |s| {
        strokes(s, of, [at[0], at[1]]);
        cells(s, of, [at[0], at[1]], g, tongue(lang), Side::Middle, &mut Vec::new());
    });
}

/// The edge of the paper and the frame.
pub(crate) fn edge(s: &mut Sheet, paper: &Paper) {
    let f = paper.frame();
    let around = |b: Box4| [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]];
    s.said = vec![EDGE.into()];
    s.outline(PAPER, &around([0.0, 0.0, paper.size[0], paper.size[1]]));
    s.said = vec![BORDER.into()];
    s.outline(FRAME, &around(f));
    s.said.clear();
}

/// What the edge of the paper and the frame are known by in a file.
pub(crate) const EDGE: &str = "sheet:paper";
pub(crate) const BORDER: &str = "sheet:frame";

fn strokes(s: &mut Sheet, of: &J, at: P2) {
    let lines = &file()["lines"];
    let width = |k: &str| (lines[k].as_f64().unwrap_or(0.25) * 100.0).round() as i64;
    for k in ["thin", "thick"] {
        for l in list(&of[k]).iter().map(four) {
            s.line_of(FRAME, [at[0] + l[0], at[1] + l[1]], [at[0] + l[2], at[1] + l[3]], width(k));
        }
    }
    broken(s, &of["dashed"], at);
}

fn broken(s: &mut Sheet, of: &J, at: P2) {
    let d = &file()["lines"]["dashed"];
    for l in list(of).iter().map(four) {
        s.strokes(FRAME, [at[0] + l[0], at[1] + l[1]], [at[0] + l[2], at[1] + l[3]], d[1].as_f64().unwrap_or(3.0), d[2].as_f64().unwrap_or(1.0));
    }
}

/// The box of a cell on the paper.
fn placed(c: &J, at: P2) -> Box4 {
    let b = four(&c["box"]);
    [at[0] + b[0], at[1] + b[1], at[0] + b[2], at[1] + b[3]]
}

fn cells(s: &mut Sheet, of: &J, at: P2, g: &Graphs, lang: &str, side: Side, tight: &mut Vec<String>) {
    let along = |c: &J| if side == Side::Up { Side::Up } else if c["align"] == "left" { Side::Left } else { side };
    for w in list(&of["words"]) {
        // the word of the form gives way to another one that was given for its cell
        if w["graph"].as_str().is_some_and(|k| g.contains_key(k)) {
            continue;
        }
        let cap = w["cap"].as_f64().unwrap_or(2.5);
        s.words_in(TITLE, &placed(w, at), &[cap, 2.2, 2.0, 1.8], w[lang].as_str().unwrap_or(""), along(w));
    }
    graphs_in(s, of, at, g, lang, side, tight);
}

/// Words in the graphs of a form that stands there already.
pub(crate) fn fill(s: &mut Sheet, paper: &Paper, corner: P2, form: &str, g: &Graphs, lang: &str) {
    let block = paper.block(size(form));
    s.on_paper(corner, |s| graphs_in(s, &file()["forms"][form], [block[0], block[1]], g, tongue(lang), Side::Middle, &mut Vec::new()));
}

/// The box of a graph on the paper.
pub(crate) fn cell(form: &str, graph: &str, paper: &Paper) -> Option<Box4> {
    let block = paper.block(size(form));
    list(&file()["forms"][form]["cells"]).iter().find(|c| c["graph"] == graph).map(|c| placed(c, [block[0], block[1]]))
}

fn graphs_in(s: &mut Sheet, of: &J, at: P2, g: &Graphs, lang: &str, side: Side, tight: &mut Vec<String>) {
    let along = |c: &J| if side == Side::Up { Side::Up } else if c["align"] == "left" { Side::Left } else { side };
    for c in list(&of["cells"]) {
        let Some(name) = c["graph"].as_str() else { continue };
        let Some(t) = g.get(name) else { continue };
        broken(s, &c["dashed"], at);
        let caps: Vec<f64> = list(&c["caps"]).iter().filter_map(J::as_f64).collect();
        let before = c["before"][lang].as_str().unwrap_or("");
        let t = if before.is_empty() { t.clone() } else { format!("{before} {t}") };
        s.said = vec![format!("graph:{name}")];
        if !s.words_in(TITLE, &placed(c, at), &caps, &t, along(c)) {
            tight.push(name.to_string());
        }
        s.said.clear();
    }
}

/// The cells of a form that somebody has to fill, with their boxes on the paper.
pub(crate) fn wanted(form: &str, paper: &Paper) -> Vec<(String, Box4)> {
    let of = &file()["forms"][form];
    let block = paper.block(size(form));
    let need: Vec<&str> = list(&of["required"]).iter().filter_map(J::as_str).collect();
    list(&of["cells"]).iter().filter_map(|c| Some((c["graph"].as_str()?, c))).filter(|(g, _)| need.contains(g)).map(|(g, c)| (g.to_string(), placed(c, [block[0], block[1]]))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line and cell of every form lies in its form, no cell lies on another, and the words go into their cells in
    /// every language of the app.
    #[test]
    fn the_file_of_the_forms_holds_together() {
        let f = file();
        for (name, form) in f["forms"].as_object().unwrap() {
            let [w, h] = size(name);
            for l in ["thick", "thin"].iter().flat_map(|k| list(&form[*k])).map(four) {
                assert!(l[0] >= 0.0 && l[2] <= w && l[1] >= 0.0 && l[3] <= h && (l[0] == l[2]) != (l[1] == l[3]), "{name} {l:?}");
            }
            let boxes: Vec<(String, Box4)> = list(&form["cells"]).iter().chain(list(&form["words"])).filter(|c| c["graph"].is_null() || !c["box"].is_null()).map(|c| (c["graph"].to_string() + c["ru"].as_str().unwrap_or(""), four(&c["box"]))).collect();
            for (i, a) in boxes.iter().enumerate() {
                for b in &boxes[..i] {
                    let same = a.1 == b.1;
                    assert!(same || !super::super::place::meet(&a.1, &b.1), "{name}: {a:?} on {b:?}");
                }
            }
            for l in super::TONGUES {
                for t in list(&form["words"]).iter().chain(list(&f["side"]["words"])) {
                    let b = four(&t["box"]);
                    let (long, high) = ((b[2] - b[0]).max(b[3] - b[1]), (b[2] - b[0]).min(b[3] - b[1]));
                    let set = super::super::pen::Set::of(t[l].as_str().unwrap(), long - 2.0 * super::super::pen::pad(long), high - 0.6, &[2.5, 1.8]);
                    assert!(set.fits && set.rows.len() == 1, "{name} {l}: {t}");
                }
            }
        }
        // the title block is as wide as it says in every row
        assert_eq!((size("3"), size("4"), size("5"), size("6")), ([185.0, 55.0], [185.0, 55.0], [185.0, 40.0], [185.0, 15.0]));
        for (p, _) in f["papers"].as_object().unwrap() {
            let p = Paper::of(p).unwrap();
            let b = p.frame();
            assert_eq!((b[0], b[1], p.size[0] - b[2], p.size[1] - b[3]), (20.0, 5.0, 5.0, 5.0));
        }
    }

    #[test]
    fn people_get_the_rows_that_the_form_has_for_them() {
        let v = json!({"people": [{"role": "ГИП", "name": "A"}, {"role": "Н. контр.", "name": "B"}, {"role": "Разраб.", "name": "C"}, {"role": "Пров.", "name": "D"}, {"role": "Проверил", "name": "E"}]});
        let g = graphs(&v, "3").unwrap();
        assert_eq!(["11.1", "11.2", "11.3", "11.5", "11.6"].map(|k| g[k].as_str()), ["C", "D", "E", "B", "A"]);
        let v = json!({"people": [{"role": "อนุมัติ", "name": "A"}, {"role": "มาตรฐาน", "name": "B"}, {"role": "เขียนแบบ", "name": "C"}, {"role": "ตรวจ", "name": "D"}]});
        let g = graphs(&v, "3").unwrap();
        assert_eq!(["11.1", "11.2", "11.5", "11.6"].map(|k| g[k].as_str()), ["C", "D", "B", "A"]);
        assert!(!g.contains_key("11.4") && !g.contains_key("1"));
        let many: Vec<J> = (0..7).map(|i| json!({"role": format!("Role {i}"), "name": "x"})).collect();
        assert!(graphs(&json!({"people": many}), "3").is_err());
    }
}
