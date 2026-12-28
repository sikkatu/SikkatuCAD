// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The rule that the bars of an element are laid by: diameters, steps, the concrete over them. Its words are those of the
//! files of SIKKATU (`design.json`), in millimetres. It stands in the element (`SKT_Rebar.Rule`), so whoever opens the model
//! knows why its bars lie as they do, and can change one number.
//!
//! An element without a rule is given the least that the code lets lie in it. Nobody has reckoned its strength then, and the
//! reply says so.
use serde_json::{json, Map, Value as J};

use super::ifc_norm::Norm;
use super::*;
use crate::refusal::Refusal;

/// What an element is for its bars, with the sizes in millimetres that the least of them depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// The thickness; whether it lies on the ground; whether it is a strip that needs its lower net only.
    Slab { thick: f64, ground: bool, strip: bool },
    Wall { thick: f64 },
    /// The sides, or the diameter twice; the height.
    Column { sides: [f64; 2], round: bool, high: f64 },
    Beam { wide: f64, high: f64, ground: bool },
    /// The sides and the height.
    Footing { sides: [f64; 2], high: f64 },
    /// The plate under the steps, how wide the flight is and how long on the plan.
    Stair { thick: f64, wide: f64, long: f64 },
}

impl Kind {
    pub fn word(&self) -> &'static str {
        match self {
            Kind::Slab { .. } => "slab",
            Kind::Wall { .. } => "wall",
            Kind::Column { .. } => "column",
            Kind::Beam { .. } => "beam",
            Kind::Footing { .. } => "footing",
            Kind::Stair { .. } => "stair",
        }
    }

    /// The order in which neighbours are laid: what cannot go aside first.
    pub fn turn(&self) -> u8 {
        match self {
            Kind::Footing { .. } => 0,
            Kind::Column { .. } => 1,
            Kind::Slab { .. } => 2,
            Kind::Wall { .. } => 3,
            Kind::Beam { .. } => 4,
            // its ends go into the floors
            Kind::Stair { .. } => 5,
        }
    }
}

/// The diameters that are sold for main bars and nets, mm.
const SOLD: &[f64] = &[10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 28.0, 32.0, 36.0, 40.0];
/// Steps that are measured on the site without a mistake, mm.
const ROUND: f64 = 50.0;

fn area(d: f64) -> f64 {
    std::f64::consts::PI * d * d / 4.0
}

/// The thinnest bar sold, not under `least`, of which `n` have the area `need`.
fn bar(n: f64, need: f64, least: f64) -> f64 {
    SOLD.iter().copied().filter(|d| *d >= least).find(|d| n * area(*d) >= need).unwrap_or(40.0)
}

fn down(x: f64) -> f64 {
    ((x / ROUND + 1e-6).floor() * ROUND).max(ROUND)
}

/// The least that the code lets lie in the element, by bars that are sold and steps that are measured.
pub(super) fn least(kind: &Kind, n: &Norm) -> J {
    let share = n.n("least", "stocky_pct") / 100.0;
    let steels = |mut r: J, ties: bool| {
        r["steel"] = json!("A500C");
        if ties {
            r["tie_steel"] = json!("A240");
        }
        r["stock_m"] = json!(11.7);
        r
    };
    let net = |thick: f64, cover: f64| {
        let far = if thick <= n.n("far", "thin_h_mm") + 1.0 { n.n("far", "thin_mm") } else { (n.n("far", "depths") * thick).min(n.n("far", "level_mm")) };
        // a bar that goes aside to pass another one must not leave its neighbour too far
        let step = down(far - 20.0).min(200.0);
        let need = share * (thick - cover - 10.0).max(10.0) * 1000.0;
        json!({"d_mm": bar(1000.0 / step, need, 10.0), "step_mm": step})
    };
    match *kind {
        Kind::Slab { thick, ground, strip } => {
            let cover = if ground { n.n("cover", "ground") } else { 25.0 };
            let one = net(thick, cover);
            // a pile cap or a strip bends down only
            let top = if strip { J::Null } else { one.clone() };
            steels(json!({"kind": "slab", "bottom": one, "top": top, "under_mm": cover, "over_mm": if ground { cover } else { 25.0 }, "side_mm": if ground { cover } else { 25.0 }, "edges": !strip}), true)
        }
        Kind::Wall { thick } => {
            let one = net(thick, 25.0);
            // the upright bars of two nets need 50 mm between them
            let d = one["d_mm"].as_f64().unwrap_or(10.0);
            let nets = if thick - 50.0 - 4.0 * d >= n.n("gap", "upright") { 2.0 } else { 1.0 };
            steels(json!({"kind": "wall", "nets": nets, "upright": one.clone(), "level": one, "cover_mm": 25.0, "edges": true}), true)
        }
        Kind::Column { sides, round, high } => {
            let [a, b] = sides;
            let (a_c, thin) = if round { (area(a), a / 4.0) } else { (a * b, a.min(b) / 12f64.sqrt()) };
            // the slimmer the column, the more steel holds it when it bends
            let slim = ((high / thin - n.n("least", "stocky")) / (n.n("least", "slender") - n.n("least", "stocky"))).clamp(0.0, 1.0);
            let pct = n.n("least", "stocky_pct") + slim * (n.n("least", "slender_pct") - n.n("least", "stocky_pct"));
            let need = n.n("least", "all_round") * pct / 100.0 * a_c;
            // no bar further from the next one than the code lets it be
            let between = |s: f64| ((s - 100.0) / n.n("far", "across_mm") - 1e-6).ceil().max(1.0) - 1.0;
            let count = if round { ((std::f64::consts::PI * (a - 100.0) / n.n("far", "across_mm")).ceil()).max(6.0) } else { 4.0 + 2.0 * (between(a).max(between(b)) + between(a).min(between(b))) };
            let d = bar(count, need, n.n("frame", "column_mm"));
            let step = down((n.n("held", "bars") * d).min(300.0));
            steels(json!({"kind": "column", "bars": {"n": count, "d_mm": d}, "ties": {"d_mm": (n.n("tie", "share") * d).max(8.0).ceil(), "step_mm": step, "dense_mm": down(step / 2.0).max(100.0).min(step)}, "cover_mm": 25.0}), true)
        }
        Kind::Beam { wide, high, ground } => {
            let cover = if ground { n.n("cover", "ground") } else { 25.0 };
            let deep = high - cover - 18.0;
            let count = ((wide - 100.0) / n.n("far", "across_mm") - 1e-6).ceil().max(1.0) + 1.0;
            let d = bar(count, share * wide * deep, n.n("frame", "beam_mm"));
            let few = json!({"n": count, "d_mm": d});
            // a stirrup that goes aside to pass a bar must not leave its neighbour too far
            let near = down((n.n("step", "needed_depths") * deep).min(n.n("step", "needed_mm")) - 20.0);
            let between = down((n.n("step", "plain_depths") * deep - 20.0).min(n.n("step", "plain_mm")).min(300.0));
            let mut r = json!({"kind": "beam", "top": few, "bottom": few, "ties": {"d_mm": 8.0, "near_mm": near, "between_mm": between}, "over_mm": if ground { cover } else { 40.0 }, "under_mm": cover, "beside_mm": cover});
            if high > 700.0 {
                r["side_d_mm"] = json!(12.0);
            }
            steels(r, true)
        }
        Kind::Stair { thick, .. } => {
            // no net of it is bent up at the ends: the upper one lies there alone, over a quarter of the length
            let one = net(thick, 25.0);
            steels(json!({"kind": "stair", "bottom": one.clone(), "top": one, "cross": {"d_mm": 8.0, "step_mm": 200.0}, "ends_pct": 25.0, "under_mm": 25.0, "over_mm": 25.0, "side_mm": 25.0}), false)
        }
        Kind::Footing { high, .. } => {
            let cover = n.n("cover", "ground");
            let step = 200.0;
            let d = bar(1000.0 / step, share * (high - cover - 12.0) * 1000.0, 12.0);
            let up = ((high - 2.0 * cover - d) / 10.0).floor() * 10.0;
            let up = if up < 150.0 { 0.0 } else { up };
            steels(json!({"kind": "footing", "bars": {"d_mm": d, "step_mm": step}, "up_mm": up, "rings": if up > 0.0 { (up / 300.0).ceil() } else { 0.0 }, "ring_d_mm": 8.0, "cover_mm": cover}), true)
        }
    }
}

/// The numbers of `over` in the place of those of `rule`; a null takes a part of the rule away.
pub(super) fn merged(rule: &J, over: &J) -> Result<J, ApiErr> {
    fn into(rule: &mut Map<String, J>, over: &Map<String, J>, path: &str) -> Result<(), ApiErr> {
        for (k, v) in over {
            let known = rule.contains_key(k) || matches!(k.as_str(), "supports" | "spans" | "side_d_mm" | "without" | "columns");
            if !known {
                let mut names: Vec<&String> = rule.keys().collect();
                names.sort();
                return Err(Refusal::bad("rule_field", format!("the rule of this element has no \"{path}{k}\"")).param(k).details(json!({"fields": names})).into());
            }
            match (rule.get_mut(k), v) {
                (Some(J::Object(a)), J::Object(b)) => into(a, b, &format!("{path}{k}."))?,
                _ => {
                    rule.insert(k.clone(), v.clone());
                }
            }
        }
        Ok(())
    }
    let mut out = rule.clone();
    match (out.as_object_mut(), over) {
        (_, J::Null) => {}
        (Some(a), J::Object(b)) => into(a, b, "")?,
        _ => return Err(Refusal::bad("param_bad_value", "\"rule\" is an object with the numbers to lay the bars by").param("rule").into()),
    }
    Ok(out)
}

/// A number of a rule in metres; the bounds are in the unit of the rule.
pub(super) fn metres(rule: &J, path: &str, least: f64, most: f64) -> Result<f64, ApiErr> {
    Ok(number(rule, path, least, most)? / 1000.0)
}

pub(super) fn number(rule: &J, path: &str, least: f64, most: f64) -> Result<f64, ApiErr> {
    let at = path.split('.').try_fold(rule, |r, k| r.get(k));
    match at.and_then(J::as_f64) {
        Some(x) if (least..=most).contains(&x) => Ok(x),
        _ => Err(Refusal::bad("rule_value", format!("a number of the rule goes from {least} to {most}")).param(path).into()),
    }
}

/// How much steel a rule puts where: cm² on a metre, or cm² in the section. What a person compares when he changes it.
pub(super) fn amounts(rule: &J) -> Vec<(&'static str, f64, &'static str)> {
    let get = |p: &str| p.split('.').try_fold(rule, |r, k| r.get(k)).and_then(J::as_f64);
    let net = |k: &str| Some(area(get(&format!("{k}.d_mm"))?) * 1000.0 / get(&format!("{k}.step_mm"))? / 100.0);
    let few = |k: &str| Some(area(get(&format!("{k}.d_mm"))?) * get(&format!("{k}.n"))? / 100.0);
    let ties = |step: &str| Some(2.0 * area(get("ties.d_mm")?) * 1000.0 / get(&format!("ties.{step}"))? / 100.0);
    let list: Vec<(&'static str, Option<f64>, &'static str)> = match rule["kind"].as_str().unwrap_or_default() {
        // over a column lies the net and what is laid between its bars
        "slab" => vec![("bottom", net("bottom"), "cm2/m"), ("top", net("top"), "cm2/m"), ("columns", net("columns").map(|x| x + rule["columns"]["with"].as_str().and_then(net).unwrap_or(0.0)), "cm2/m")],
        "wall" => vec![("upright", net("upright"), "cm2/m"), ("level", net("level"), "cm2/m")],
        "column" => vec![("bars", few("bars"), "cm2"), ("ties", ties("step_mm"), "cm2/m")],
        "beam" => vec![("top", few("top"), "cm2"), ("bottom", few("bottom"), "cm2"), ("supports", few("supports"), "cm2"), ("spans", few("spans"), "cm2"), ("near", ties("near_mm"), "cm2/m"), ("between", ties("between_mm"), "cm2/m")],
        "footing" => vec![("bars", net("bars"), "cm2/m")],
        "stair" => vec![("bottom", net("bottom"), "cm2/m"), ("top", net("top"), "cm2/m"), ("cross", net("cross"), "cm2/m")],
        _ => Vec::new(),
    };
    list.into_iter().filter_map(|(what, x, unit)| x.map(|x| (what, (x * 100.0).round() / 100.0, unit))).collect()
}

/// What there was and what there is, side by side; what became less is marked.
pub(super) fn compared(was: Option<&J>, now: &J) -> J {
    let old = was.map(amounts).unwrap_or_default();
    let new = amounts(now);
    let mut rows: Vec<J> = new
        .iter()
        .map(|(what, x, unit)| {
            let mut row = json!({"what": what, "now": x, "unit": unit});
            if let Some(o) = old.iter().find(|o| o.0 == *what) {
                row["was"] = json!(o.1);
                if *x < o.1 - 0.005 {
                    row["weaker"] = json!(true);
                }
            }
            row
        })
        .collect();
    for o in old.iter().filter(|o| new.iter().all(|n| n.0 != o.0)) {
        rows.push(json!({"what": o.0, "was": o.1, "now": 0.0, "unit": o.2, "weaker": true}));
    }
    json!(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp63() -> &'static Norm {
        Norm::asked(&json!({"norm": "sp63"})).unwrap().unwrap()
    }

    #[test]
    fn the_least_keeps_to_the_code() {
        let slab = least(&Kind::Slab { thick: 200.0, ground: false, strip: false }, sp63());
        // 0.1 % of 165 mm on a metre is 1.65 cm², and no bar of a net is thinner than 10 mm
        assert_eq!((&slab["bottom"], &slab["top"]), (&json!({"d_mm": 10.0, "step_mm": 200.0}), &json!({"d_mm": 10.0, "step_mm": 200.0})));
        let raft = least(&Kind::Slab { thick: 600.0, ground: true, strip: false }, sp63());
        // 0.1 % of 550 mm is 5.5 cm²: 12 mm at 200 make 5.65
        assert_eq!((raft["bottom"]["d_mm"].as_f64(), raft["under_mm"].as_f64()), (Some(12.0), Some(40.0)));
        let c = least(&Kind::Column { sides: [400.0, 400.0], round: false, high: 3000.0 }, sp63());
        assert_eq!((c["bars"].clone(), c["ties"].clone()), (json!({"n": 4.0, "d_mm": 12.0}), json!({"d_mm": 8.0, "step_mm": 150.0, "dense_mm": 100.0})));
        // bars no further apart than 400 mm
        assert_eq!(least(&Kind::Column { sides: [600.0, 400.0], round: false, high: 3000.0 }, sp63())["bars"]["n"], json!(6.0));
        let b = least(&Kind::Beam { wide: 300.0, high: 500.0, ground: false }, sp63());
        assert_eq!((b["bottom"].clone(), b["ties"].clone()), (json!({"n": 2.0, "d_mm": 12.0}), json!({"d_mm": 8.0, "near_mm": 200.0, "between_mm": 300.0})));
        assert!(b.get("side_d_mm").is_none());
        let f = least(&Kind::Footing { sides: [1500.0, 1500.0], high: 600.0 }, sp63());
        assert_eq!((f["bars"].clone(), f["up_mm"].clone(), f["rings"].clone()), (json!({"d_mm": 12.0, "step_mm": 200.0}), json!(500.0), json!(2.0)));
    }

    #[test]
    fn a_rule_takes_the_numbers_that_it_knows() {
        let r = least(&Kind::Slab { thick: 200.0, ground: false, strip: false }, sp63());
        let new = merged(&r, &json!({"bottom": {"d_mm": 12}, "top": null})).unwrap();
        assert_eq!((&new["bottom"], &new["top"]), (&json!({"d_mm": 12, "step_mm": 200.0}), &J::Null));
        assert!(merged(&r, &json!({"bottom": {"dia": 12}})).is_err());
        assert!(merged(&r, &json!(5)).is_err());
        assert!((metres(&new, "bottom.step_mm", 50.0, 400.0).unwrap() - 0.2).abs() < 1e-12);
        assert!(metres(&new, "top.d_mm", 4.0, 50.0).is_err() && metres(&new, "bottom.d_mm", 14.0, 50.0).is_err());
        // Ø12 at 200 and at 300, and a net that is no more
        let was = json!({"kind": "slab", "bottom": {"d_mm": 12, "step_mm": 200}, "top": {"d_mm": 12, "step_mm": 200}});
        let now = json!({"kind": "slab", "bottom": {"d_mm": 12, "step_mm": 300}, "top": null});
        assert_eq!(compared(Some(&was), &now), json!([{"what": "bottom", "now": 3.77, "unit": "cm2/m", "was": 5.65, "weaker": true}, {"what": "top", "was": 5.65, "now": 0.0, "unit": "cm2/m", "weaker": true}]));
    }
}
