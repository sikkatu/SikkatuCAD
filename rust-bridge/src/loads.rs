// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The loads of a house as SIKKATU writes them beside a model: `model.loads.json` beside `model.ifc` (format
//! `sikkatu-loads`, versions 1 and 2; `schema/loads.schema.json` there). What each part of the frame takes, the way of the
//! weight from the roof down to the piles, and how much goes through each part, by load cases. Nothing is reckoned here
//! but sums: a combination, or cases that are switched off, are a factor for each case.
use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use crate::beside::{sum, together, Acting, At, Beside, Case, Combination, Fields};
use crate::ifc_doc::ApiErr;
use crate::raster::camera::V3;
use crate::refusal::Refusal;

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
    /// The part of the house: the GlobalId of a storey, `roof` or `base`; a file of before says nothing.
    pub storey: Option<String>,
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
    /// Where it is: a column and what is under it `2/B`, a beam `2/A–B`, a slab `1–3/A–B`.
    pub axes: Option<String>,
    /// Of a pile, what it may carry: against the loads without factors.
    pub allow_kn: Option<f64>,
    /// Of a pile: the largest load on it, with the people there where it is worst for it. It is what `allow_kn` is held
    /// against; without it, what the load cases together give.
    pub most_kn: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Loads {
    pub sha256: String,
    pub title: String,
    pub language: String,
    /// The calculation of the house that the piles are of; none: they are reckoned by levers, as everything else is.
    pub run: Option<String>,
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

impl Beside for Loads {
    const WHAT: &'static str = "loads";

    fn read(bytes: &[u8]) -> Result<Loads, ApiErr> {
        read(bytes)
    }

    fn sha256(&self) -> &str {
        &self.sha256
    }

    fn missing() -> &'static str {
        "there is no file of loads beside this model: SIKKATU writes NAME.loads.json beside NAME.ifc"
    }

    fn left_out(why: &str) -> String {
        format!("SIKKATU left the loads out: {why}")
    }
}

fn read(bytes: &[u8]) -> Result<Loads, ApiErr> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| wrong("loads_damaged", format!("the file of loads is damaged: {e}")))?;
    if v["format"] != "sikkatu-loads" {
        return Err(wrong("not_loads", "this is not a file of loads (sikkatu-loads)"));
    }
    if !v["version"].as_u64().is_some_and(|x| (1..=2).contains(&x)) {
        return Err(wrong("loads_newer", format!("the file of loads is of version {}: a newer version of this program is needed", v["version"])));
    }
    let top = At { v: &v, path: String::new(), of: "loads" };
    let cases = top.cases()?;
    let n = cases.len();
    let combinations = top.combinations(n)?;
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
            storey: l.maybe("storey"),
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
            storey: s.maybe("storey"),
            surface: true,
        });
    }
    let passes = top
        .list("passes")?
        .iter()
        .map(|p| Ok(Pass { from: p.text("from")?, to: p.text("to")?, at: p.point(&p.v["at"], "at")?, kn: p.numbers("kn", n)? }))
        .collect::<Result<Vec<_>, ApiErr>>()?;
    let mut parts = HashMap::new();
    for (g, e) in top.members("elements")? {
        parts.insert(g, Part { kn: e.numbers("kn", n)?, axes: e.maybe("axes"), allow_kn: e.v["allow_kn"].as_f64().filter(|x| *x > 0.0), most_kn: e.v["most_kn"].as_f64().filter(|x| x.is_finite()) });
    }
    Ok(Loads {
        sha256: v["model"]["sha256"].as_str().unwrap_or("").to_ascii_lowercase(),
        title: v["project"]["title"].as_str().unwrap_or("").to_string(),
        language: top.maybe("language").unwrap_or_default(),
        house_t: top.number("house_t")?,
        names: v["names"].as_object().into_iter().flatten().filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string()))).collect(),
        run: top.maybe("run"),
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

    /// What the file calls the heavy thing `guid`: of `water tank: 1030 kg, 1.10 x 1.10 m` the first part.
    pub fn thing(&self, guid: &str) -> Option<&str> {
        let x = self.loads.iter().find(|x| x.what == "thing" && x.from.as_deref() == Some(guid))?;
        let text = x.values.iter().find_map(|v| self.cases[x.case].values.get(*v)?["text"].as_str())?;
        text.split([':', '：']).next().map(str::trim).filter(|t| !t.is_empty())
    }

    /// How much of what a part may carry it carries: at worst when that is known, or the loads without factors. With load cases
    /// switched off by `ask`, what is left of them, for which nobody knows the worst.
    pub fn share(&self, p: &Part, ask: &Ask, factors: &[f64]) -> Option<f64> {
        let allow = p.allow_kn?;
        let all = ask.acting.whole(&self.cases);
        let plain = || p.kn.iter().zip(factors).filter(|(_, f)| **f != 0.0).map(|(k, _)| k).sum();
        Some(p.most_kn.filter(|_| all).unwrap_or_else(plain) / allow)
    }

    /// Whether everything that lies on the house comes out at the piles: the file is whole.
    pub fn at_the_piles(&self) -> Option<f64> {
        let piles: Vec<&Part> = self.parts.values().filter(|p| p.allow_kn.is_some()).collect();
        let on = together(&self.cases);
        (!piles.is_empty()).then(|| piles.iter().map(|p| sum(&p.kn, &on)).sum())
    }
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

pub const MODES: [(&str, Mode); 3] = [("bear", Mode::Bear), ("loads", Mode::Loads), ("way", Mode::Way)];
/// What `bear` colours, with the class of it.
pub const KINDS: [(&str, &str); 5] = [("column", "IfcColumn"), ("beam", "IfcBeam"), ("slab", "IfcSlab"), ("footing", "IfcFooting"), ("pile", "IfcPile")];

/// What a picture of the loads shows (`loads` of `view` and `show`, and the operation `loads`), before the file is known.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub mode: Mode,
    pub kind: &'static str,
    pub acting: Acting,
    /// A storey by its name or GlobalId, `roof`, `base`; none: the whole house.
    pub storey: Option<String>,
    /// Kilonewtons instead of tonnes.
    pub newtons: bool,
    pub walls: bool,
}

impl Ask {
    pub fn parse(v: &Value) -> Result<Ask, ApiErr> {
        let f = Fields::new(v, "loads")?;
        let mode = f.one_of("mode", &MODES.map(|m| m.0))?;
        Ok(Ask {
            mode: MODES.iter().find(|m| m.0 == mode).map_or(Mode::Bear, |m| m.1),
            kind: f.one_of("kind", &KINDS.map(|k| k.0))?,
            acting: Acting::parse(&f)?,
            storey: f.word("storey")?,
            newtons: f.one_of("unit", &["t", "kN"])? == "kN",
            walls: f.flag("walls", true),
        })
    }

    /// The factor of each case: of the combination, and 0 for a case that is off.
    pub fn factors(&self, l: &Loads) -> Result<Vec<f64>, ApiErr> {
        self.acting.factors(&l.cases, &l.combinations, "loads")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_asked_for_is_told_apart() {
        assert_eq!(Ask::parse(&json!("way")).unwrap().mode, Mode::Way);
        let a = Ask::parse(&json!({"mode": "bear", "kind": "pile", "combination": "cmb-8", "storey": "Этаж 2", "unit": "kN"})).unwrap();
        assert_eq!((a.kind, a.acting.combination.as_deref(), a.storey.as_deref(), a.newtons), ("pile", Some("cmb-8"), Some("Этаж 2"), true));
        for bad in [json!(1), json!({"mode": "stress"}), json!({"kind": "wall"}), json!({"unit": "lb"}), json!({"cases": "lc-1"}), json!({"storey": 2})] {
            assert!(Ask::parse(&bad).is_err(), "{bad}");
        }
    }
}
