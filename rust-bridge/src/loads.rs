// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The loads of a house as SIKKATU writes them beside a model: `model.loads.json` beside `model.ifc` (format
//! `sikkatu-loads`, version 1; `schema/loads.schema.json` there). What each part of the frame takes, the way of the
//! weight from the roof down to the piles, and how much goes through each part, by load cases. Nothing is reckoned here
//! but sums: a combination, or cases that are switched off, are a factor for each case.
//!
//! Points come in millimetres of the model and are metres here, forces are kN. Fields that are not known are passed over.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::ifc_doc::ApiErr;
use crate::raster::camera::V3;
use crate::refusal::Refusal;

/// Tonnes are forces to whoever builds: `kN / 9.81`.
pub const G: f64 = 9.81;
const MOST_BYTES: u64 = 64 << 20;

#[derive(Clone, Debug)]
pub struct Case {
    pub id: String,
    pub name: String,
    pub permanent: bool,
    pub gamma_f: f64,
    pub source: String,
    pub total_kn: f64,
    /// The numbers that the loads are made with: `{text, source, value, per}`, as they are.
    pub values: Vec<Value>,
}

#[derive(Clone, Debug)]
pub struct Combination {
    pub id: String,
    /// `ULS`: strength, `SLS`: deflections and cracks.
    pub state: String,
    /// `full`, `long`.
    pub duration: String,
    pub factors: Vec<f64>,
    pub total_kn: f64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Area,
    Line,
    /// Along the height of a column: its own weight.
    Height,
    Point,
}

#[derive(Clone, Debug)]
pub struct Load {
    /// Its place in the cases.
    pub case: usize,
    pub shape: Shape,
    pub what: String,
    /// The part of the frame that takes it.
    pub on: String,
    /// What it comes from: a room, a wall, a stair, a roof.
    pub from: Option<String>,
    pub points: Vec<V3>,
    pub holes: Vec<Vec<V3>>,
    pub kpa: f64,
    /// At the beginning and at the end of a line.
    pub kn_m: [f64; 2],
    pub kn: f64,
    pub values: Vec<usize>,
    /// It lies on a roof with rafters or on a stair (`surfaces`): `on` is that, not a part of the frame.
    pub surface: bool,
}

/// What one part hands to the part it rests on.
#[derive(Clone, Debug)]
pub struct Pass {
    pub from: String,
    pub to: String,
    pub at: V3,
    pub kn: Vec<f64>,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub kn: Vec<f64>,
    /// Of a column: `2/B`.
    pub axes: Option<String>,
    /// Of a pile, what it may carry: against the loads without factors.
    pub allow_kn: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Loads {
    pub sha256: String,
    pub title: String,
    pub language: String,
    pub house_t: f64,
    pub names: BTreeMap<String, String>,
    pub cases: Vec<Case>,
    pub combinations: Vec<Combination>,
    /// `loads` of the file, and behind them its `surfaces`.
    pub loads: Vec<Load>,
    pub passes: Vec<Pass>,
    pub parts: HashMap<String, Part>,
    /// Loads of a shape that this program does not know.
    pub skipped: usize,
}

fn wrong(reason: &str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).param("loads").into()
}

/// Reads the fields of one object and says where in the file something is amiss.
struct At<'a> {
    v: &'a Value,
    path: String,
}

impl<'a> At<'a> {
    fn no(&self, key: &str, what: &str) -> ApiErr {
        wrong("loads_damaged", format!("the file of loads is damaged: {}{key} is not {what}", self.path))
    }

    fn text(&self, key: &str) -> Result<String, ApiErr> {
        self.v[key].as_str().map(str::to_string).ok_or_else(|| self.no(key, "a text"))
    }

    fn maybe(&self, key: &str) -> Option<String> {
        self.v[key].as_str().map(str::to_string)
    }

    fn number(&self, key: &str) -> Result<f64, ApiErr> {
        self.v[key].as_f64().filter(|x| x.is_finite()).ok_or_else(|| self.no(key, "a number"))
    }

    fn list(&self, key: &str) -> Result<Vec<At<'a>>, ApiErr> {
        let a = self.v[key].as_array().ok_or_else(|| self.no(key, "a list"))?;
        Ok(a.iter().enumerate().map(|(i, v)| At { v, path: format!("{}{key}[{i}].", self.path) }).collect())
    }

    fn numbers(&self, key: &str, n: usize) -> Result<Vec<f64>, ApiErr> {
        let all = self.v[key].as_array().and_then(|a| a.iter().map(|x| x.as_f64().filter(|x| x.is_finite())).collect::<Option<Vec<f64>>>());
        all.filter(|l| l.len() == n).ok_or_else(|| self.no(key, &format!("{n} numbers")))
    }

    fn point(&self, v: &Value, key: &str) -> Result<V3, ApiErr> {
        let of = || {
            let a = v.as_array().filter(|a| a.len() == 3)?;
            let p = [a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?];
            p.iter().all(|x| x.is_finite() && x.abs() <= 1e7).then(|| p.map(|x| x / 1000.0))
        };
        of().ok_or_else(|| self.no(key, "a point [x, y, z] in millimetres"))
    }

    fn points(&self, v: &Value, key: &str) -> Result<Vec<V3>, ApiErr> {
        v.as_array().ok_or_else(|| self.no(key, "a list of points"))?.iter().map(|p| self.point(p, key)).collect()
    }
}

pub fn read(bytes: &[u8]) -> Result<Loads, ApiErr> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| wrong("loads_damaged", format!("the file of loads is damaged: {e}")))?;
    if v["format"] != "sikkatu-loads" {
        return Err(wrong("not_loads", "this is not a file of loads (sikkatu-loads)"));
    }
    if v["version"].as_u64() != Some(1) {
        return Err(wrong("loads_newer", format!("the file of loads is of version {}: a newer version of this program is needed", v["version"])));
    }
    let top = At { v: &v, path: String::new() };
    let mut cases = Vec::new();
    for c in top.list("cases")? {
        cases.push(Case {
            id: c.text("id")?,
            name: c.text("name")?,
            permanent: c.v["nature"] == "permanent",
            gamma_f: c.number("gamma_f")?,
            source: c.maybe("source").unwrap_or_default(),
            total_kn: c.number("total_kn")?,
            values: c.v["values"].as_array().cloned().unwrap_or_default(),
        });
    }
    let n = cases.len();
    if n == 0 {
        return Err(top.no("cases", "a list of load cases"));
    }
    let combinations = top
        .list("combinations")?
        .iter()
        .map(|c| Ok(Combination { id: c.text("id")?, state: c.text("state")?, duration: c.text("duration")?, factors: c.numbers("factors", n)?, total_kn: c.number("total_kn")? }))
        .collect::<Result<Vec<_>, ApiErr>>()?;
    let case_of = |l: &At| -> Result<usize, ApiErr> {
        let id = l.text("case")?;
        cases.iter().position(|c| c.id == id).ok_or_else(|| l.no("case", "one of the load cases"))
    };
    let values_of = |l: &At| -> Vec<usize> { l.v["values"].as_array().into_iter().flatten().filter_map(|x| x.as_u64().map(|x| x as usize)).collect() };
    let mut skipped = 0;
    let mut loads = Vec::new();
    for l in top.list("loads")? {
        let shape = match l.v["kind"].as_str() {
            Some("area") => Shape::Area,
            Some("line") => Shape::Line,
            Some("height") => Shape::Height,
            Some("point") => Shape::Point,
            _ => {
                skipped += 1;
                continue;
            }
        };
        let points = l.points(&l.v["points"], "points")?;
        let least = match shape {
            Shape::Area => 3,
            Shape::Line | Shape::Height => 2,
            Shape::Point => 1,
        };
        if points.len() < least {
            return Err(l.no("points", &format!("{least} points or more")));
        }
        let holes = l.v["holes"].as_array().into_iter().flatten().map(|h| l.points(h, "holes")).collect::<Result<Vec<_>, _>>()?;
        let kn_m = if matches!(shape, Shape::Line | Shape::Height) { l.numbers("kn_m", 2)? } else { vec![0.0; 2] };
        loads.push(Load {
            case: case_of(&l)?,
            shape,
            what: l.text("what")?,
            on: l.text("on")?,
            from: l.maybe("from"),
            points,
            holes,
            kpa: if shape == Shape::Area { l.number("kpa")? } else { 0.0 },
            kn_m: [kn_m[0], kn_m[1]],
            kn: l.number("kn")?,
            values: values_of(&l),
            surface: false,
        });
    }
    for s in top.list("surfaces")? {
        let points = s.points(&s.v["points"], "points")?;
        if points.len() < 3 {
            return Err(s.no("points", "3 points or more"));
        }
        loads.push(Load {
            case: case_of(&s)?,
            shape: Shape::Area,
            what: s.text("what")?,
            on: s.text("on")?,
            from: None,
            points,
            holes: Vec::new(),
            kpa: s.number("kpa")?,
            kn_m: [0.0; 2],
            kn: s.number("kn")?,
            values: values_of(&s),
            surface: true,
        });
    }
    let passes = top
        .list("passes")?
        .iter()
        .map(|p| Ok(Pass { from: p.text("from")?, to: p.text("to")?, at: p.point(&p.v["at"], "at")?, kn: p.numbers("kn", n)? }))
        .collect::<Result<Vec<_>, ApiErr>>()?;
    let mut parts = HashMap::new();
    for (g, e) in v["elements"].as_object().ok_or_else(|| top.no("elements", "an object by GlobalId"))? {
        let e = At { v: e, path: format!("elements.{g}.") };
        parts.insert(g.clone(), Part { kn: e.numbers("kn", n)?, axes: e.maybe("axes").filter(|a| !a.is_empty()), allow_kn: e.v["allow_kn"].as_f64().filter(|x| *x > 0.0) });
    }
    Ok(Loads {
        sha256: v["model"]["sha256"].as_str().unwrap_or("").to_ascii_lowercase(),
        title: v["project"]["title"].as_str().unwrap_or("").to_string(),
        language: top.maybe("language").unwrap_or_default(),
        house_t: top.number("house_t")?,
        names: v["names"].as_object().into_iter().flatten().filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string()))).collect(),
        cases,
        combinations,
        loads,
        passes,
        parts,
        skipped,
    })
}

impl Loads {
    /// The word for a kind of load; one that the file does not name is as the file writes it.
    pub fn name<'a>(&'a self, what: &'a str) -> &'a str {
        self.names.get(what).map_or(what, String::as_str)
    }

    /// Whether everything that lies on the house comes out at the piles: the file is whole.
    pub fn at_the_piles(&self) -> Option<f64> {
        let piles: Vec<&Part> = self.parts.values().filter(|p| p.allow_kn.is_some()).collect();
        (!piles.is_empty()).then(|| piles.iter().flat_map(|p| &p.kn).sum())
    }
}

/// `sum of kn[i] * factors[i]`.
pub fn sum(kn: &[f64], factors: &[f64]) -> f64 {
    kn.iter().zip(factors).map(|(a, b)| a * b).sum()
}

// ------------------------------------------------------------------ the file beside the model

/// The loads that a session has: found beside its model, or given by whoever asked.
pub struct Held {
    pub loads: Arc<Loads>,
    /// What it is called.
    pub name: String,
    /// Where it was found, and its length and time then; none: it was given.
    found: Option<(PathBuf, (u64, u128))>,
}

/// `house.loads.json` beside `house.ifc`. An edited copy (`house.edited.ifc`, `house.edited-2.ifc`) has the loads of the
/// house it was made from, when it has none of its own.
fn beside(model: &str) -> Option<PathBuf> {
    let p = Path::new(model);
    let stem = p.file_stem()?.to_str()?;
    let source = stem.rsplit_once(".edited").filter(|(_, n)| n.is_empty() || n.strip_prefix('-').is_some_and(|n| n.parse::<u32>().is_ok())).map(|x| x.0);
    [Some(stem), source].into_iter().flatten().map(|s| p.with_file_name(format!("{s}.loads.json"))).find(|f| f.is_file())
}

/// The loads for the model read from `model`; what `held` has is taken when it is still the same file.
pub fn of(held: &mut Option<Held>, model: &str) -> Result<Arc<Loads>, ApiErr> {
    if let Some(h) = held.as_ref().filter(|h| h.found.is_none()) {
        return Ok(Arc::clone(&h.loads));
    }
    let Some(path) = beside(model) else {
        *held = None;
        return Err(Refusal::new("not_found", "loads_missing", "there is no file of loads beside this model: SIKKATU writes NAME.loads.json beside NAME.ifc").param("loads").into());
    };
    let stamp = crate::file_stamp(&path.to_string_lossy());
    if let Some(h) = held.as_ref().filter(|h| h.found.as_ref().is_some_and(|f| f.0 == path && f.1 == stamp)) {
        return Ok(Arc::clone(&h.loads));
    }
    *held = None;
    let loads = Arc::new(read(&bytes_of(&path)?)?);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    *held = Some(Held { loads: Arc::clone(&loads), name, found: Some((path, stamp)) });
    Ok(loads)
}

pub fn bytes_of(path: &Path) -> Result<Vec<u8>, ApiErr> {
    let size = std::fs::metadata(path).map_err(|e| ("io".to_string(), format!("read: {e}")))?.len();
    if size > MOST_BYTES {
        return Err(wrong("not_loads", "this file is too large for a file of loads"));
    }
    std::fs::read(path).map_err(|e| ("io".to_string(), format!("read: {e}")))
}

/// Loads that somebody gives instead of those beside the model.
pub fn give(held: &mut Option<Held>, bytes: &[u8], name: &str) -> Result<(), ApiErr> {
    let loads = Arc::new(read(bytes)?);
    *held = Some(Held { loads, name: name.to_string(), found: None });
    Ok(())
}

// ------------------------------------------------------------------ what is asked for

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Who carries how much.
    Bear,
    /// What lies where.
    Loads,
    /// Where it goes.
    Way,
}

pub const MODES: &[(&str, Mode)] = &[("bear", Mode::Bear), ("loads", Mode::Loads), ("way", Mode::Way)];
/// What `bear` colours, with the class of it.
pub const KINDS: &[(&str, &str)] = &[("column", "IfcColumn"), ("beam", "IfcBeam"), ("slab", "IfcSlab"), ("footing", "IfcFooting"), ("pile", "IfcPile")];

/// What a picture of the loads shows (`loads` of `view` and `show`, and the operation `loads`), before the file is known.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub mode: Mode,
    pub kind: &'static str,
    /// Load cases that are on; none: all.
    pub cases: Option<Vec<String>>,
    pub combination: Option<String>,
    /// A storey by its name or GlobalId, `roof`, `base`; none: the whole house.
    pub storey: Option<String>,
    /// Kilonewtons instead of tonnes.
    pub newtons: bool,
    pub walls: bool,
}

impl Ask {
    pub fn parse(v: &Value) -> Result<Ask, ApiErr> {
        let short = json!({"mode": v});
        let v = if v.is_string() { &short } else { v };
        if !v.is_object() {
            return Err(wrong("param_not_object", "\"loads\" is {\"mode\": \"bear\", \"loads\" or \"way\", ...}"));
        }
        let word = |k: &str| match v.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
            Some(_) => Err(wrong("param_not_text", format!("\"loads\": \"{k}\" is a text"))),
        };
        let one_of = |k: &str, all: Vec<&str>, given: &str| {
            let list = all.join(", ");
            let e: ApiErr = Refusal::bad("param_unknown_value", format!("\"loads\": \"{k}\" is one of {list}, not {given}")).param("loads").details(json!({ "one_of": all })).into();
            e
        };
        let mode = word("mode")?.unwrap_or_else(|| "bear".into());
        let mode = MODES.iter().find(|m| m.0 == mode).ok_or_else(|| one_of("mode", MODES.iter().map(|m| m.0).collect(), &mode))?.1;
        let kind = word("kind")?.unwrap_or_else(|| "column".into());
        let kind = KINDS.iter().find(|k| k.0 == kind).ok_or_else(|| one_of("kind", KINDS.iter().map(|k| k.0).collect(), &kind))?.0;
        let cases = match v.get("cases") {
            None | Some(Value::Null) => None,
            Some(Value::Array(a)) => Some(a.iter().map(|x| x.as_str().map(str::to_string)).collect::<Option<Vec<_>>>().ok_or_else(|| wrong("param_not_text", "\"loads\": \"cases\" are ids of load cases"))?),
            Some(_) => return Err(wrong("param_not_array", "\"loads\": \"cases\" is a list of ids of load cases")),
        };
        let unit = word("unit")?.unwrap_or_else(|| "t".into());
        if !["t", "kN"].contains(&unit.as_str()) {
            return Err(one_of("unit", vec!["t", "kN"], &unit));
        }
        Ok(Ask { mode, kind, cases, combination: word("combination")?, storey: word("storey")?, newtons: unit == "kN", walls: v.get("walls").and_then(|x| x.as_bool()).unwrap_or(true) })
    }

    /// The combination that is asked for, by its place.
    pub fn combination_of(&self, l: &Loads) -> Result<Option<usize>, ApiErr> {
        let Some(id) = &self.combination else { return Ok(None) };
        l.combinations.iter().position(|c| c.id == *id).map(Some).ok_or_else(|| {
            let all: Vec<&str> = l.combinations.iter().map(|c| c.id.as_str()).collect();
            Refusal::new("not_found", "loads_no_combination", format!("the loads have no combination {id}")).param("loads").details(json!({ "one_of": all })).into()
        })
    }

    /// 1 for each case that is on.
    pub fn on(&self, l: &Loads) -> Result<Vec<f64>, ApiErr> {
        let Some(ids) = &self.cases else { return Ok(vec![1.0; l.cases.len()]) };
        if let Some(id) = ids.iter().find(|id| !l.cases.iter().any(|c| c.id == **id)) {
            let all: Vec<&str> = l.cases.iter().map(|c| c.id.as_str()).collect();
            return Err(Refusal::new("not_found", "loads_no_case", format!("the loads have no case {id}")).param("loads").details(json!({ "one_of": all })).into());
        }
        Ok(l.cases.iter().map(|c| if ids.contains(&c.id) { 1.0 } else { 0.0 }).collect())
    }

    /// The factor of each case: of the combination, and 0 for a case that is off.
    pub fn factors(&self, l: &Loads) -> Result<Vec<f64>, ApiErr> {
        let on = self.on(l)?;
        Ok(match self.combination_of(l)? {
            None => on,
            Some(c) => on.iter().zip(&l.combinations[c].factors).map(|(a, b)| a * b).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_found_beside_the_model_and_beside_its_edited_copies() {
        let d = std::env::temp_dir().join(format!("sikkatu-loads-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("house.loads.json"), "{}").unwrap();
        let of = |n: &str| beside(d.join(n).to_str().unwrap()).map(|p| p.file_name().unwrap().to_str().unwrap().to_string());
        for n in ["house.ifc", "house.edited.ifc", "house.edited-2.ifc"] {
            assert_eq!(of(n).as_deref(), Some("house.loads.json"), "{n}");
        }
        for n in ["other.ifc", "house.editedx.ifc", "house.edited-x.ifc", "house-2.ifc"] {
            assert_eq!(of(n), None, "{n}");
        }
        std::fs::write(d.join("house.edited.loads.json"), "{}").unwrap();
        assert_eq!(of("house.edited.ifc").as_deref(), Some("house.edited.loads.json"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_is_asked_for_is_told_apart() {
        assert_eq!(Ask::parse(&json!("way")).unwrap().mode, Mode::Way);
        let a = Ask::parse(&json!({"mode": "bear", "kind": "pile", "combination": "cmb-8", "storey": "Этаж 2", "unit": "kN"})).unwrap();
        assert_eq!((a.kind, a.combination.as_deref(), a.storey.as_deref(), a.newtons), ("pile", Some("cmb-8"), Some("Этаж 2"), true));
        for bad in [json!(1), json!({"mode": "stress"}), json!({"kind": "wall"}), json!({"unit": "lb"}), json!({"cases": "lc-1"}), json!({"storey": 2})] {
            assert!(Ask::parse(&bad).is_err(), "{bad}");
        }
    }
}
