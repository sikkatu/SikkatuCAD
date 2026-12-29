// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The results of the calculation of a house as SIKKATU writes them beside a model: `model.results.json` beside
//! `model.ifc` (format `sikkatu-model-results`, versions 1 and 2; `schema/model-results.schema.json` there). What has been
//! compared with a limit, the forces along the columns and beams, the moments of the slabs, what the piles answer with and
//! how far everything moves. The calculation is linear: a number under a combination is the sum of the numbers of its load
//! cases, each with its factor. What the forces are at worst (`most`, `least`) cannot be had so and stands in the file.
use std::collections::BTreeMap;

use serde_json::Value;

use crate::beside::{together, Acting, At, Beside, Case, Combination, Fields};
use crate::ifc_doc::ApiErr;
use crate::raster::camera::V3;
use crate::refusal::Refusal;

/// A number and its limit; above the limit is bad, whatever it is of.
#[derive(Clone, Debug)]
pub struct Check {
    /// `pile`, `sag`, and what will come: `Results::names` has a word for it.
    pub what: String,
    pub value: f64,
    pub limit: f64,
    pub unit: String,
    pub at: Option<V3>,
    /// Of a sag: between the supports, or twice the length of a free end.
    pub span_mm: Option<f64>,
    /// The combination that it is worst under, by its place in `Results::combinations`. A pile has none: it is held against
    /// all the loads without factors.
    pub combination: Option<usize>,
}

impl Check {
    pub fn share(&self) -> f64 {
        self.value / self.limit
    }
}

/// A part of the frame.
#[derive(Clone, Debug)]
pub struct Part {
    pub id: String,
    pub axes: Option<String>,
    /// The GlobalId of a storey, `roof` or `base`.
    pub storey: Option<String>,
    /// Empty: nothing of it has been checked, which is not the same as good.
    pub checks: Vec<Check>,
}

/// The largest number above zero or below it, there where norms take it: between the faces of the supports and at them. On
/// the axis of a column and over a pile a number grows as the net gets finer, for a support is a point there.
#[derive(Clone, Debug)]
pub struct Peak {
    pub value: f64,
    pub at: V3,
    /// The combination that it stands under, by its place in `Results::combinations`.
    pub combination: usize,
}

/// What the calculation shows, in a sentence of the file.
#[derive(Clone, Debug)]
pub struct Said {
    pub text: String,
    /// The part that it is about.
    pub on: Option<String>,
    /// Something is not right here; such stand first.
    pub bad: bool,
}

/// One force, by places of a bar or by cells of a slab.
#[derive(Clone, Debug)]
pub struct Force {
    /// `moment`, `shear`, `axial`, `twist`; of a slab `moment_x`, `moment_y`, `moment_xy`.
    pub what: String,
    /// Where a number above zero is drawn to from the axis of a bar.
    pub side: V3,
    /// By load cases, and then by places.
    pub cases: Vec<Vec<f64>>,
    /// The ends over all combinations for strength, with the people on those slabs where they are worst.
    pub most: Vec<f64>,
    pub least: Vec<f64>,
    /// None: a file of before.
    pub peaks: Option<Vec<Peak>>,
}

/// A column, a beam or a grade beam.
#[derive(Clone, Debug)]
pub struct Bar {
    pub on: String,
    pub points: [V3; 2],
    /// Metres from the beginning; a place where a force jumps stands twice.
    pub at: Vec<f64>,
    pub forces: Vec<Force>,
    /// Millimetres along X, along Y and up, by load cases and then by places.
    pub shift: Vec<Vec<V3>>,
    /// Metres from the beginning: the stretches between the faces of what holds the bar. None: a file of before.
    pub free: Option<Vec<[f64; 2]>>,
}

impl Bar {
    pub fn place(&self, i: usize) -> V3 {
        let (a, b) = (self.points[0], self.points[1]);
        let d = [0, 1, 2].map(|k| b[k] - a[k]);
        let long = crate::raster::camera::len(d).max(1e-9);
        [0, 1, 2].map(|k| a[k] + d[k] / long * self.at[i])
    }

    /// The stretch from the place before `i` to `i` is between the faces of the supports. A place that stands twice has no
    /// stretch between its two.
    pub fn is_free(&self, i: usize) -> bool {
        const NEAR: f64 = 0.0006;
        let Some(free) = &self.free else { return i > 0 && i < self.at.len() };
        i > 0 && i < self.at.len() && self.at[i] - self.at[i - 1] > 1e-6 && free.iter().any(|f| self.at[i - 1] >= f[0] - NEAR && self.at[i] <= f[1] + NEAR)
    }

    /// The numbers of the place `i` are those of the bar, not of the inside of a support.
    pub fn counts(&self, i: usize) -> bool {
        self.is_free(i) || self.is_free(i + 1)
    }

    /// The places whose numbers count; all of a bar that is nowhere free.
    pub fn counting(&self) -> Vec<usize> {
        let some: Vec<usize> = (0..self.at.len()).filter(|i| self.counts(*i)).collect();
        if some.is_empty() { (0..self.at.len()).collect() } else { some }
    }
}

#[derive(Clone, Debug)]
pub struct Slab {
    pub on: String,
    /// The corners of the cells.
    pub points: Vec<V3>,
    /// Corners by their places in `points`, counterclockwise from above.
    pub cells: Vec<Vec<usize>>,
    /// In the middle of each cell, on a metre of width.
    pub moments: Vec<Force>,
    pub shift: Vec<Vec<V3>>,
    /// By cells: it lies over a beam, a column or a pile, and its numbers say nothing.
    pub over: Vec<bool>,
}

impl Slab {
    pub fn middle(&self, cell: usize) -> V3 {
        let c = &self.cells[cell];
        [0, 1, 2].map(|k| c.iter().map(|i| self.points[*i][k]).sum::<f64>() / c.len() as f64)
    }

    /// The cells whose numbers count; all of a slab that lies on its supports everywhere.
    pub fn counting(&self) -> Vec<usize> {
        let some: Vec<usize> = (0..self.cells.len()).filter(|i| !self.over[*i]).collect();
        if some.is_empty() { (0..self.cells.len()).collect() } else { some }
    }
}

#[derive(Clone, Debug)]
pub struct Pile {
    pub on: String,
    /// What it answers the house with, by load cases: along X, along Y, up.
    pub kn: Vec<V3>,
    pub down_mm: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct Results {
    /// Of the model that these are the results for.
    pub sha256: String,
    pub title: String,
    pub language: String,
    /// Which calculation it was.
    pub run: String,
    /// What the calculation shows, the most important first.
    pub summary: Vec<Said>,
    /// What these numbers do not say. They are shown with the results, as they are.
    pub notes: Vec<String>,
    /// A word for each `what`.
    pub names: BTreeMap<String, String>,
    pub cases: Vec<Case>,
    pub combinations: Vec<Combination>,
    pub parts: BTreeMap<String, Part>,
    pub bars: Vec<Bar>,
    pub slabs: Vec<Slab>,
    pub piles: Vec<Pile>,
    /// What a mistake of those who build leaves of a part. Those that the house does not forgive, the worst first; and where it
    /// forgives any, the part that is left with the least.
    pub watch: Vec<Mistake>,
    pub forgives: Option<Mistake>,
    /// The same for every part and every mistake that may be made in it, by its GlobalId, the worst first.
    pub mistakes: BTreeMap<String, Vec<Mistake>>,
    /// The bars that were chosen; none: the file does not say.
    pub bars_of: Option<Chosen>,
}

/// What the bars of the house were chosen of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub run: Option<String>,
    pub kg: Option<f64>,
    /// The steel as it is sold, and its class in the code that the house was reckoned by: `SD40`, `A400`.
    pub steel: Vec<(String, String)>,
    /// The lengths that bars are sold in, metres.
    pub stock: Vec<f64>,
    /// The marks of the parts, by GlobalId.
    pub marks: BTreeMap<String, String>,
}

/// A part, a mistake, and how many times all the loads of use the part still carries with it: under one it falls.
#[derive(Clone, Debug, PartialEq)]
pub struct Mistake {
    pub guid: String,
    pub what: String,
    pub carries: f64,
}

fn wrong(reason: &str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).param("results").into()
}

impl Beside for Results {
    const WHAT: &'static str = "results";

    fn read(bytes: &[u8]) -> Result<Results, ApiErr> {
        read(bytes)
    }

    fn sha256(&self) -> &str {
        &self.sha256
    }

    fn missing() -> &'static str {
        "there are no results of a calculation beside this model: SIKKATU writes NAME.results.json beside NAME.ifc"
    }

    fn left_out(why: &str) -> String {
        format!("SIKKATU left the results out: {why}")
    }
}

fn read(bytes: &[u8]) -> Result<Results, ApiErr> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| wrong("results_damaged", format!("the file of results is damaged: {e}")))?;
    if v["format"] != "sikkatu-model-results" {
        return Err(wrong("not_results", "this is not a file of results (sikkatu-model-results)"));
    }
    if !v["version"].as_u64().is_some_and(|x| (1..=2).contains(&x)) {
        return Err(wrong("results_newer", format!("the file of results is of version {}: a newer version of this program is needed", v["version"])));
    }
    let top = At { v: &v, path: String::new(), of: "results" };
    let cases = top.cases()?;
    let n = cases.len();
    let combinations = top.combinations(n)?;
    let mut parts = BTreeMap::new();
    for (g, e) in top.members("elements")? {
        let check = |c: &At| -> Result<Check, ApiErr> {
            let limit = c.number("limit")?;
            if limit <= 0.0 {
                return Err(c.no("limit", "a limit above zero"));
            }
            let at = if c.v["at"].is_null() { None } else { Some(c.point(&c.v["at"], "at")?) };
            let combination = match c.v["combination"].as_u64().map(|i| i as usize) {
                None if c.v["combination"].is_null() => None,
                Some(i) if i < combinations.len() => Some(i),
                _ => return Err(c.no("combination", "a place in the list of combinations")),
            };
            Ok(Check { combination, what: c.text("what")?, value: c.number("value")?, limit, unit: c.text("unit")?, at, span_mm: c.v["span_mm"].as_f64() })
        };
        let checks = e.list("checks")?.iter().map(check).collect::<Result<_, _>>()?;
        parts.insert(g, Part { id: e.maybe("id").unwrap_or_default(), axes: e.maybe("axes"), storey: e.maybe("storey"), checks });
    }
    let force = |f: &At, places: usize, bar: bool| -> Result<Force, ApiErr> {
        let side = if bar { f.numbers("side", 3)? } else { vec![0.0; 3] };
        let peak = |p: &At| -> Result<Peak, ApiErr> {
            let combination = p.v["combination"].as_u64().map(|i| i as usize).filter(|i| *i < combinations.len()).ok_or_else(|| p.no("combination", "a place in the list of combinations"))?;
            Ok(Peak { value: p.number("value")?, at: p.point(&p.v["at"], "at")?, combination })
        };
        let peaks = if f.v["peaks"].is_null() { None } else { Some(f.list("peaks")?.iter().map(peak).collect::<Result<_, _>>()?) };
        Ok(Force { what: f.text("what")?, side: [side[0], side[1], side[2]], cases: f.table("cases", n, places)?, most: f.numbers("most", places)?, least: f.numbers("least", places)?, peaks })
    };
    let mut bars = Vec::new();
    for b in top.list("bars")? {
        let ends = b.points(&b.v["points"], "points")?;
        let [from, to] = ends[..] else { return Err(b.no("points", "the two ends of the axis")) };
        let places = b.v["at_mm"].as_array().map_or(0, Vec::len);
        if places < 2 {
            return Err(b.no("at_mm", "a list of places"));
        }
        let at: Vec<f64> = b.numbers("at_mm", places)?.iter().map(|x| x / 1000.0).collect();
        let forces = b.list("forces")?.iter().map(|f| force(f, places, true)).collect::<Result<_, _>>()?;
        let free = match &b.v["free_mm"] {
            Value::Null => None,
            Value::Array(a) => Some(a.iter().map(|s| b.numbers_of(s, "free_mm", 2).map(|s| [s[0] / 1000.0, s[1] / 1000.0])).collect::<Result<_, _>>()?),
            _ => return Err(b.no("free_mm", "a list of stretches [from, to]")),
        };
        bars.push(Bar { on: b.text("on")?, points: [from, to], at, forces, shift: b.vectors("shift_mm", n, places)?, free });
    }
    let mut slabs = Vec::new();
    for s in top.list("slabs")? {
        let points = s.points(&s.v["points"], "points")?;
        let corners = |c: &Value| -> Option<Vec<usize>> {
            let c = c.as_array()?.iter().map(|i| i.as_u64().map(|i| i as usize).filter(|i| *i < points.len())).collect::<Option<Vec<_>>>()?;
            (c.len() >= 3).then_some(c)
        };
        let cells = s.v["cells"].as_array().and_then(|a| a.iter().map(corners).collect::<Option<Vec<_>>>()).ok_or_else(|| s.no("cells", "a list of cells, each with its corners"))?;
        let moments = s.list("moments")?.iter().map(|m| force(m, cells.len(), false)).collect::<Result<_, _>>()?;
        let mut over = vec![false; cells.len()];
        if !s.v["over"].is_null() {
            let a = s.v["over"].as_array().ok_or_else(|| s.no("over", "a list of cells"))?;
            for i in a {
                *i.as_u64().and_then(|i| over.get_mut(i as usize)).ok_or_else(|| s.no("over", "a list of cells"))? = true;
            }
        }
        slabs.push(Slab { on: s.text("on")?, shift: s.vectors("shift_mm", n, points.len())?, points, cells, moments, over });
    }
    let mut piles = Vec::new();
    for p in top.list("piles")? {
        let kn = p.v["kn"].as_array().filter(|a| a.len() == n).ok_or_else(|| p.no("kn", "a force for each load case"))?;
        let kn = kn.iter().map(|k| p.numbers_of(k, "kn", 3).map(|k| [k[0], k[1], k[2]])).collect::<Result<_, _>>()?;
        piles.push(Pile { on: p.text("on")?, kn, down_mm: p.numbers("down_mm", n)? });
    }
    let summary = if v["summary"].is_null() { Vec::new() } else { top.list("summary")?.iter().map(|s| Ok(Said { text: s.text("text")?, on: s.maybe("on"), bad: s.v["bad"] == true })).collect::<Result<_, ApiErr>>()? };
    // the block of what was chosen, which older files have not: a part is named as in the project, or by its GlobalId
    let mistake = |m: &Value| -> Option<Mistake> {
        let guid = match m["guid"].as_str() {
            Some(g) => g.to_string(),
            None => { let id = m["id"].as_str()?; parts.iter().find(|p| p.1.id == id)?.0.clone() }
        };
        Some(Mistake { guid, what: m["mistake"].as_str()?.to_string(), carries: m["carries"].as_f64()? })
    };
    let watch = v["design"]["watch"].as_array().into_iter().flatten().filter_map(mistake).collect();
    let forgives = mistake(&v["design"]["forgives"]);
    let mut mistakes: BTreeMap<String, Vec<Mistake>> = BTreeMap::new();
    let mut marks = BTreeMap::new();
    for (guid, p) in v["design"]["parts"].as_object().into_iter().flatten() {
        if let Some(m) = p["mark"].as_str().map(str::trim).filter(|m| !m.is_empty()) {
            marks.insert(guid.clone(), m.to_string());
        }
        let mut left: Vec<Mistake> = p["left"].as_object().into_iter().flatten().filter_map(|(what, x)| Some(Mistake { guid: guid.clone(), what: what.clone(), carries: x.as_f64().filter(|x| *x >= 0.0)? })).collect();
        left.sort_by(|a, b| a.carries.total_cmp(&b.carries).then_with(|| a.what.cmp(&b.what)));
        if !left.is_empty() {
            mistakes.insert(guid.clone(), left);
        }
    }
    let bars_of = v["design"].as_object().map(|d| {
        // what `stock` of a request takes: up to six lengths of 1 to 100 metres
        let mut stock: Vec<f64> = d.get("stock_mm").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_f64).map(|x| x / 1000.0).filter(|x| (1.0..=100.0).contains(x)).collect();
        stock.sort_by(f64::total_cmp);
        stock.dedup();
        stock.truncate(6);
        let steel = d.get("steel").and_then(Value::as_array).into_iter().flatten().filter_map(|s| Some((s["grade"].as_str()?.to_string(), s["class"].as_str()?.to_string()))).collect();
        Chosen { run: d.get("run").and_then(Value::as_str).map(str::to_string), kg: d.get("kg").and_then(Value::as_f64), steel, stock, marks }
    });
    let words = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|t| t.as_str()).map(str::to_string).collect();
    Ok(Results {
        sha256: v["model"]["sha256"].as_str().unwrap_or("").to_ascii_lowercase(),
        title: v["project"]["title"].as_str().unwrap_or("").to_string(),
        language: v["language"].as_str().unwrap_or("").to_string(),
        run: v["run"].as_str().unwrap_or("").to_string(),
        summary,
        notes: words("notes"),
        names: v["names"].as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default(),
        cases,
        combinations,
        parts,
        bars,
        slabs,
        piles,
        watch,
        forgives,
        mistakes,
        bars_of,
    })
}

impl Results {
    /// What is left of a part after the worst mistake in it, or after the mistake `what`.
    pub fn left(&self, guid: &str, what: &str) -> Option<&Mistake> {
        self.mistakes.get(guid)?.iter().find(|m| what == "all" || m.what == what)
    }

    /// The word of the file for a force or a check.
    pub fn name<'a>(&'a self, what: &'a str) -> &'a str {
        self.names.get(what).map_or(what, String::as_str)
    }

    /// The combination that the house is shown under as it moves, when none is asked for: for deflections, of what acts
    /// long, the heaviest. Norms hold a sag against its limit under those of what acts long; which of them is the worst
    /// differs from beam to beam, and a check tells it itself.
    pub fn calm(&self) -> Option<usize> {
        (0..self.combinations.len()).filter(|i| self.combinations[*i].state == "SLS" && self.combinations[*i].duration == "long").max_by(|a, b| {
            let kn = |i: usize| self.combinations[i].total_kn;
            kn(*a).total_cmp(&kn(*b)).then(b.cmp(a))
        })
    }
}

/// The vector at a place under the factors.
pub fn moved(shift: &[Vec<V3>], factors: &[f64], i: usize) -> V3 {
    let mut m = [0.0; 3];
    for (c, f) in shift.iter().zip(factors).filter(|x| *x.1 != 0.0) {
        for k in 0..3 {
            m[k] += c[i][k] * f;
        }
    }
    m
}

/// A force at a place under the factors.
pub fn at_place(f: &Force, factors: &[f64], i: usize) -> f64 {
    f.cases.iter().zip(factors).map(|(c, k)| c[i] * k).sum()
}

// ------------------------------------------------------------------ what is asked for

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// How much of its limit each part has used.
    Used,
    /// The house as it goes down and bends, many times larger.
    Shape,
    /// The forces along the columns and beams.
    Bars,
    /// The moments of the slabs.
    Slabs,
    /// What is left of each part after a mistake of those who build.
    Mistakes,
}

pub const MODES: [(&str, Mode); 5] = [("used", Mode::Used), ("shape", Mode::Shape), ("bars", Mode::Bars), ("slabs", Mode::Slabs), ("mistakes", Mode::Mistakes)];
/// The mistakes that SIKKATU reckons with; `all`: the worst of each part.
pub const MISTAKES: [&str; 8] = ["all", "bar", "bottom", "top", "ties", "trodden", "concrete", "pile"];
/// The forces of the bars, and the moments of the slabs.
pub const FORCES: [&str; 4] = ["moment", "shear", "axial", "twist"];
pub const MOMENTS: [&str; 3] = ["moment_x", "moment_y", "moment_xy"];

/// What a picture of the results shows (`results` of `view` and `show`, and the operation `results`), before the file is
/// known.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub mode: Mode,
    pub what: &'static str,
    /// `all`, `beam` (grade beams with them), `column`.
    pub kind: &'static str,
    /// Of the slabs at worst: where the top is stretched, not the bottom.
    pub top: bool,
    /// None: at worst for strength; of the shape, the heaviest of what acts long.
    pub acting: Option<Acting>,
    pub storey: Option<String>,
    /// So many times larger the movements are drawn; none: as fits the house.
    pub times: Option<f64>,
    /// So high is the largest diagram, metres.
    pub high: f64,
    pub newtons: bool,
    pub walls: bool,
    /// The language of what is said of the mistakes; none: that of the file.
    pub lang: Option<String>,
}

impl Ask {
    pub fn parse(v: &Value) -> Result<Ask, ApiErr> {
        let f = Fields::new(v, "results")?;
        let mode = f.one_of("mode", &MODES.map(|m| m.0))?;
        let mode = MODES.iter().find(|m| m.0 == mode).map_or(Mode::Used, |m| m.1);
        let acting = match f.word("combination")?.as_deref() {
            Some("worst") if mode == Mode::Shape => {
                return Err(f.wrong("results_no_worst", "\"results\": how a house moves is known for a combination or for load cases, not at worst"));
            }
            Some("worst") => None,
            _ => Some(Acting::parse(&f)?).filter(|a| *a != Acting::default()),
        };
        Ok(Ask {
            mode,
            what: match mode { Mode::Slabs => f.one_of("what", &MOMENTS), Mode::Mistakes => f.one_of("what", &MISTAKES), _ => f.one_of("what", &FORCES) }?,
            kind: f.one_of("kind", &["all", "beam", "column"])?,
            top: f.one_of("side", &["bottom", "top"])? == "top",
            acting,
            storey: f.word("storey")?,
            times: f.number("times", 1.0, 1000.0)?,
            high: f.number("high", 0.1, 10.0)?.unwrap_or(1.25),
            newtons: f.one_of("unit", &["t", "kN"])? == "kN",
            walls: f.flag("walls", false),
            lang: f.word("lang")?,
        })
    }

    /// The factor of each case and the combination that they are of; none: at worst for strength.
    pub fn factors(&self, r: &Results) -> Result<Option<(Vec<f64>, Option<usize>)>, ApiErr> {
        if let Some(a) = &self.acting {
            return Ok(Some((a.factors(&r.cases, &r.combinations, "results")?, a.combination_of(&r.combinations, "results")?)));
        }
        if self.mode != Mode::Shape {
            return Ok(None);
        }
        // a file without combinations for deflections: everything as it is, without factors
        let calm = r.calm();
        Ok(Some((calm.map_or_else(|| together(&r.cases), |i| r.combinations[i].factors.clone()), calm)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A column of two storeys: a force jumps at the faces of the beams, and the number before the step is that of the inside.
    #[test]
    fn a_step_at_the_face_of_a_support_counts_on_its_free_side_only() {
        let bar = |free: Option<Vec<[f64; 2]>>| Bar { on: String::new(), points: [[0.0; 3], [0.0, 0.0, 6.7]], at: vec![0.0, 0.2, 0.2, 0.4, 3.3, 3.6, 3.6, 6.4, 6.7], forces: Vec::new(), shift: Vec::new(), free };
        let b = bar(Some(vec![[0.4, 3.3], [3.6, 6.4]]));
        assert_eq!(b.counting(), [3, 4, 6, 7]);
        assert_eq!((1..9).filter(|i| b.is_free(*i)).collect::<Vec<_>>(), [4, 7]);
        // nothing is known of the faces, or all of it is inside
        assert_eq!((bar(None).counting().len(), bar(Some(Vec::new())).counting().len()), (9, 9));
        assert!(bar(None).counts(0) && !bar(Some(Vec::new())).counts(4));
    }

    #[test]
    fn what_is_asked_for_is_told_apart() {
        let a = Ask::parse(&json!({"mode": "bars", "what": "shear", "kind": "beam", "storey": "Этаж 2", "combination": "cmb-13"})).unwrap();
        assert_eq!((a.mode, a.what, a.kind, a.acting.unwrap().combination.as_deref()), (Mode::Bars, "shear", "beam", Some("cmb-13")));
        assert_eq!(Ask::parse(&json!("slabs")).unwrap().what, "moment_x");
        for v in [json!("bars"), json!({"mode": "bars", "combination": "worst"}), json!({"mode": "bars", "combination": null})] {
            assert_eq!(Ask::parse(&v).unwrap().acting, None, "{v}");
        }
        for bad in [json!(1), json!("bear"), json!({"mode": "bars", "what": "moment_x"}), json!({"mode": "slabs", "what": "axial"}), json!({"mode": "shape", "combination": "worst"}), json!({"times": 0}), json!({"side": "left"})] {
            assert!(Ask::parse(&bad).is_err(), "{bad}");
        }
    }
}
