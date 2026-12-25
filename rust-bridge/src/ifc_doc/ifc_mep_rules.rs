// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What `mep_check` knows of pipes besides their joints: the rules that the palette has for each system.
//!
//! | kind | severity | what |
//! | --- | --- | --- |
//! | `runs_uphill` | error | a drain rises on its way from what drains into it |
//! | `slope_too_small` | warning | a drain falls less than `min_slope` for its diameter |
//! | `pair_too_near` | warning | hot and cold water side by side nearer than `pair_spacing` |
//! | `crossing_too_near` | warning | they cross nearer than `crossing_spacing` |
//! | `hot_below_cold` | warning | hot water runs under cold water |
//! | `bend_too_tight` | warning | a bend of a smaller radius than `min_bend` diameters |
//! | `piece_too_short` | warning | the straight piece between two bends is shorter than `min_straight` |
//! | `branches_too_near` | warning | a branch joint of refrigerant nearer than `branch_spacing` to another or to a bend |
//! | `branch_tilted` | warning | a branch joint of refrigerant lies more than `branch_tilt` degrees off the level |
//! | `fixture_incomplete` | warning | a fixture without the water or the drain that it needs |
use std::collections::{BTreeMap, HashMap, HashSet};

use ifc::geometry::units::UnitScale;
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{cross, dot, guid, is_a, unit, V3};
use super::ifc_mep::{attr_enum, name_of, port_info, ports_of, PortInfo};
use super::ifc_palette::system_rules;
use super::ifc_penetration::{axis_of, ids_of, size_of, system_type, Size};
use super::ifc_shape::{add, mul, norm, sub};
use super::ifc_takeoff::Reader;

/// A finding: its kind, its severity and the rest of its reply.
pub(super) type Finding = (&'static str, &'static str, J);

/// A straight piece of a run.
struct Seg {
    id: EntityId,
    a: V3,
    b: V3,
    r: f64,
    system: String,
}

impl Seg {
    fn dir(&self) -> V3 {
        unit(sub(self.b, self.a)).unwrap_or([0.0, 0.0, 1.0])
    }

    fn length(&self) -> f64 {
        norm(sub(self.b, self.a))
    }
}

fn number(system: &str, key: &str) -> Option<f64> {
    system_rules(system)?[key].as_f64()
}

/// The number of the first row of a list `[[up to this diameter, number], ...]` that the diameter fits.
fn by_diameter(system: &str, key: &str, d: f64) -> Option<f64> {
    let rows = system_rules(system)?[key].as_array()?;
    rows.iter().find(|r| r[0].as_f64().is_some_and(|most| d <= most + 5e-4)).and_then(|r| r[1].as_f64())
}

/// The least straight piece between two bends (metres).
pub(super) fn min_straight(system: Option<&str>, d: f64) -> f64 {
    system.and_then(|s| by_diameter(s, "min_straight", d)).unwrap_or(0.1)
}

/// The least slope of a system that drains, for a diameter; `None`: its pipes lie as they like.
pub(super) fn least_slope(system: &str, d: f64) -> Option<f64> {
    by_diameter(system, "min_slope", d)
}

/// Millimetres and tenths, as the replies have them.
fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

fn at(p: V3) -> J {
    json!(p.map(|x| (x * 1e3).round() / 1e3))
}

/// The nearest points of two segments.
fn nearest(p: &Seg, q: &Seg) -> (V3, V3) {
    let (u, v, w) = (sub(p.b, p.a), sub(q.b, q.a), sub(p.a, q.a));
    let (a, b, c, d, e) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let det = a * c - b * b;
    let mut s = if det > 1e-12 * a * c { ((b * e - c * d) / det).clamp(0.0, 1.0) } else { 0.0 };
    let t = if c > 0.0 { ((b * s + e) / c).clamp(0.0, 1.0) } else { 0.0 };
    if a > 0.0 {
        s = ((b * t - d) / a).clamp(0.0, 1.0);
    }
    (add(p.a, mul(u, s)), add(q.a, mul(v, t)))
}

/// The part of `q` that runs beside `p`: from where to where along `p`, metres.
fn beside(p: &Seg, q: &Seg) -> (f64, f64) {
    let d = p.dir();
    let (x, y) = (dot(sub(q.a, p.a), d), dot(sub(q.b, p.a), d));
    (x.min(y).max(0.0), x.max(y).min(p.length()))
}

/// What a fixture needs, by the kind of the standard or by its name.
fn needs(kind: Option<&str>, name: &str) -> Option<&'static [&'static str]> {
    const WASH: &[&str] = &["cold", "hot", "drain"];
    const FLUSH: &[&str] = &["cold", "drain"];
    match kind {
        Some("TOILETPAN" | "URINAL") => return Some(FLUSH),
        Some("BATH" | "BIDET" | "SHOWER" | "SINK" | "WASHHANDBASIN") => return Some(WASH),
        Some("CISTERN" | "SANITARYFOUNTAIN" | "WCSEAT") => return None,
        _ => {}
    }
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["toilet", "water closet", "urinal", "унитаз", "писсуар", "马桶", "坐便", "inodoro", "sanitario"]) {
        Some(FLUSH)
    } else if has(&["wash basin", "washbasin", "lavatory", "bathtub", "shower", "sink", "раковин", "умывальник", "ванна", "душ", "мойка", "洗手盆", "浴缸", "淋浴", "水槽", "lavabo", "tina", "regadera", "fregadero"]) {
        Some(WASH)
    } else {
        None
    }
}

fn service(system: &str) -> Option<&'static str> {
    match system {
        "DOMESTICCOLDWATER" | "WATERSUPPLY" | "POTABLEWATER" => Some("cold"),
        "DOMESTICHOTWATER" => Some("hot"),
        "SEWAGE" | "DRAINAGE" | "WASTEWATER" => Some("drain"),
        _ => None,
    }
}

pub(super) fn rules(m: &Model, schema: &Schema, units: &UnitScale) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    let g = |id: EntityId| guid(m, schema, id);
    let mut segs: Vec<Seg> = Vec::new();
    for id in ids_of(m, schema, "IfcFlowSegment") {
        let of = |id: EntityId| ports_of(m, schema, id).into_iter().find_map(|p| port_info(m, schema, units, p).system_type);
        let Some(system) = system_type(m, schema, id).or_else(|| of(id)) else { continue };
        if system_rules(&system).is_none() {
            continue;
        }
        let Some((a, b)) = axis_of(m, schema, units, id, None).filter(|(a, b)| norm(sub(*b, *a)) > 1e-4) else { continue };
        let r = match size_of(m, schema, units, id, None, sub(b, a)) {
            Some(Size::Round(d)) => d / 2.0,
            Some(Size::Rect(w, h)) => w.min(h) / 2.0,
            None => ports_of(m, schema, id).into_iter().find_map(|p| port_info(m, schema, units, p).diameter).unwrap_or(0.0) / 2.0,
        };
        segs.push(Seg { id, a, b, r, system });
    }

    // ---- drains fall
    for s in &segs {
        let Some(least) = least_slope(&s.system, 2.0 * s.r) else { continue };
        let ports: Vec<PortInfo> = ports_of(m, schema, s.id).into_iter().map(|p| port_info(m, schema, units, p)).collect();
        // water comes in where the piece takes and goes out where it gives
        let end = |flow: &str| ports.iter().find(|p| p.flow.as_deref() == Some(flow)).map(|p| p.at);
        let flat = (s.b[0] - s.a[0]).hypot(s.b[1] - s.a[1]);
        let fall = match (end("SINK"), end("SOURCE")) {
            (Some(i), Some(o)) => i[2] - o[2],
            // nobody says which way it runs: it is enough that it leans
            _ => (s.a[2] - s.b[2]).abs(),
        };
        let slope = if flat > 1e-6 { fall / flat } else { f64::INFINITY * fall.signum() };
        let more = json!({"element": g(s.id), "at": at(mul(add(s.a, s.b), 0.5)), "length": r4(s.length()), "system": s.system,
            "slope": if slope.is_finite() { json!(r4(slope)) } else { J::Null }, "min_slope": least});
        if fall < -5e-4 {
            out.push(("runs_uphill", "error", more));
        } else if slope < 0.95 * least && s.length() > 0.05 {
            out.push(("slope_too_small", "warning", more));
        }
    }

    // ---- hot and cold water
    let water = |s: &Seg| matches!(s.system.as_str(), "DOMESTICCOLDWATER" | "DOMESTICHOTWATER");
    let mut wet: Vec<&Seg> = segs.iter().filter(|s| water(s)).collect();
    let low = |s: &Seg| s.a[0].min(s.b[0]) - s.r;
    wet.sort_by(|a, b| low(a).total_cmp(&low(b)));
    // one finding for two runs that lie side by side in many pieces
    let mut told: HashSet<(&str, EntityId, EntityId)> = HashSet::new();
    for (i, p) in wet.iter().enumerate() {
        let reach = p.a[0].max(p.b[0]) + p.r + 0.4;
        for q in wet[i + 1..].iter().take_while(|q| low(q) < reach) {
            if p.system == q.system {
                continue;
            }
            let (hot, cold) = if p.system == "DOMESTICHOTWATER" { (*p, *q) } else { (*q, *p) };
            let (x, y) = nearest(hot, cold);
            let clear = norm(sub(x, y)) - hot.r - cold.r;
            let turn = dot(hot.dir(), cold.dir()).abs();
            let mut tell = |kind: &'static str, more: J| {
                if told.insert((kind, hot.id, cold.id)) {
                    out.push((kind, "warning", more));
                }
            };
            let words = |needed: Option<f64>| json!({"elements": [g(hot.id), g(cold.id)], "at": at(mul(add(x, y), 0.5)), "clear": r4(clear.max(0.0)), "needed": needed});
            // side by side: within ten degrees, for ten centimetres
            if turn > 0.985 {
                let (from, to) = beside(hot, cold);
                if to - from < 0.1 {
                    continue;
                }
                if let Some(need) = number("DOMESTICHOTWATER", "pair_spacing").filter(|n| clear < n - 5e-4) {
                    tell("pair_too_near", words(Some(need)));
                }
                // one over the other: the cold pipe sweats onto the hot one
                let mid = add(hot.a, mul(hot.dir(), (from + to) / 2.0));
                let over = add(cold.a, mul(cold.dir(), dot(sub(mid, cold.a), cold.dir())));
                let level = hot.dir()[2].abs() < 0.5;
                let apart = (over[0] - mid[0]).hypot(over[1] - mid[1]);
                if level && mid[2] < over[2] - 1e-3 && over[2] - mid[2] < 0.4 && apart < hot.r + cold.r + 0.05 {
                    tell("hot_below_cold", words(None));
                }
            } else if let Some(need) = number("DOMESTICHOTWATER", "crossing_spacing").filter(|n| clear < n - 5e-4) {
                tell("crossing_too_near", words(Some(need)));
            }
        }
    }

    // ---- bends and branches
    struct Joint {
        ports: Vec<PortInfo>,
        system: String,
        d: f64,
        /// Degrees that a joint of two ports turns by; 0 for one of more ports.
        turn: f64,
    }
    let mut joints: BTreeMap<EntityId, Joint> = BTreeMap::new();
    for id in ids_of(m, schema, "IfcFlowFitting") {
        let ports: Vec<PortInfo> = ports_of(m, schema, id).into_iter().map(|p| port_info(m, schema, units, p)).collect();
        let Some(system) = system_type(m, schema, id).or_else(|| ports.iter().find_map(|p| p.system_type.clone())) else { continue };
        if system_rules(&system).is_none() || ports.len() < 2 {
            continue;
        }
        let d = ports.iter().filter_map(|p| p.diameter).fold(0.0, f64::max);
        let turn = if ports.len() == 2 { 180.0 - dot(ports[0].dir, ports[1].dir).clamp(-1.0, 1.0).acos().to_degrees() } else { 0.0 };
        joints.insert(id, Joint { ports, system, d, turn });
    }
    for (id, j) in &joints {
        if j.ports.len() == 2 && j.turn > 10.0 && j.d > 0.0 {
            // the arc from port to port: its chord and its angle tell the radius
            let radius = norm(sub(j.ports[0].at, j.ports[1].at)) / (2.0 * (j.turn.to_radians() / 2.0).sin());
            if let Some(least) = number(&j.system, "min_bend").map(|k| k * j.d).filter(|l| radius < 0.98 * l) {
                let middle = mul(add(j.ports[0].at, j.ports[1].at), 0.5);
                out.push(("bend_too_tight", "warning", json!({"element": g(*id), "at": at(middle), "radius": r4(radius), "needed": r4(least), "angle": j.turn.round(), "diameter": j.d})));
            }
        }
    }
    // from element to element over a joint
    let owner: HashMap<EntityId, EntityId> = joints.iter().flat_map(|(id, j)| j.ports.iter().map(move |p| (p.id, *id))).collect();
    for s in &segs {
        let ends: Vec<EntityId> = ports_of(m, schema, s.id).into_iter().filter_map(|p| port_info(m, schema, units, p).mate).filter_map(|q| owner.get(&q).copied()).collect();
        let [a, b] = ends[..] else { continue };
        let (ja, jb) = (&joints[&a], &joints[&b]);
        let bend = |j: &Joint| j.ports.len() == 2 && j.turn > 10.0;
        if bend(ja) && bend(jb) {
            let need = min_straight(Some(&s.system), 2.0 * s.r);
            if s.length() < need - 5e-4 {
                out.push(("piece_too_short", "warning", json!({"element": g(s.id), "elements": [g(a), g(b)], "at": at(mul(add(s.a, s.b), 0.5)), "length": r4(s.length()), "needed": need})));
            }
        }
        let branch = |j: &Joint| j.ports.len() > 2;
        let near = |j: &Joint| branch(j) || bend(j) && j.turn > 80.0;
        if let Some(need) = number(&s.system, "branch_spacing").filter(|n| (branch(ja) && near(jb) || branch(jb) && near(ja)) && s.length() < n - 5e-4) {
            out.push(("branches_too_near", "warning", json!({"element": g(s.id), "elements": [g(a), g(b)], "at": at(mul(add(s.a, s.b), 0.5)), "length": r4(s.length()), "needed": need})));
        }
    }
    for (id, j) in joints.iter().filter(|(_, j)| j.ports.len() == 3) {
        let Some(most) = number(&j.system, "branch_tilt") else { continue };
        // the plane of its three ways; it lies level or its line stands upright
        let (o, u, v) = (j.ports[0].at, sub(j.ports[1].at, j.ports[0].at), sub(j.ports[2].at, j.ports[0].at));
        let Some(n) = unit(cross(u, v)) else { continue };
        let tilt = n[2].abs().clamp(0.0, 1.0).acos().to_degrees();
        let upright = j.ports.iter().filter(|p| p.dir[2].abs() > most.to_radians().cos()).count() >= 2;
        if tilt > most + 0.5 && !upright {
            out.push(("branch_tilted", "warning", json!({"element": g(*id), "at": at(o), "tilt": tilt.round(), "most": most})));
        }
    }

    // ---- fixtures: only in a model that has pipes at all
    let reader = Reader::new(m, schema, false).ok();
    if !segs.is_empty() {
        for id in ids_of(m, schema, "IfcFlowTerminal") {
            let ty = reader.as_ref().and_then(|r| r.type_of(id));
            let sanitary = |e: EntityId| ["IfcSanitaryTerminal", "IfcSanitaryTerminalType"].iter().any(|c| schema.entity(c).is_some() && is_a(m, schema, e, c));
            if !sanitary(id) && !ty.is_some_and(sanitary) {
                continue;
            }
            let kind = [Some(id), ty].into_iter().flatten().find_map(|e| attr_enum(m, schema, e, "PredefinedType").filter(|k| k != "NOTDEFINED" && k != "USERDEFINED"));
            let name = [name_of(m, schema, id), ty.and_then(|t| name_of(m, schema, t))].into_iter().flatten().collect::<Vec<_>>().join(" ");
            let Some(want) = needs(kind.as_deref(), &name) else { continue };
            let mut has: HashSet<&str> = HashSet::new();
            let mut unknown = false;
            for p in ports_of(m, schema, id) {
                let a = port_info(m, schema, units, p);
                let over = a.mate.map(|q| port_info(m, schema, units, q));
                let system = a.system_type.or_else(|| over.as_ref().and_then(|b| b.system_type.clone())).or_else(|| over.and_then(|b| b.owner).and_then(|o| system_type(m, schema, o)));
                match system.as_deref().and_then(service) {
                    Some(s) => {
                        has.insert(s);
                    }
                    None => unknown = true,
                }
            }
            let missing: Vec<&str> = want.iter().copied().filter(|w| !has.contains(w)).collect();
            // a port of a system that is not told may be the one that is missing
            if !missing.is_empty() && !unknown {
                out.push(("fixture_incomplete", "warning", json!({"element": g(id), "name": name_of(m, schema, id), "missing": missing})));
            }
        }
    }
    out
}

/// The pipe of the same system that the point `p` lies on, for an open end that stops at the middle of a pipe.
pub(super) fn pipe_at(m: &Model, schema: &Schema, units: &UnitScale, segs: &[(EntityId, V3, V3, f64)], a: &PortInfo) -> Option<EntityId> {
    let mine = a.owner.map(|o| super::ifc_mep::systems_of(m, schema, o)).unwrap_or_default();
    let _ = units;
    segs.iter()
        .filter(|(id, ..)| Some(*id) != a.owner)
        .find(|(id, p, q, r)| {
            let along = sub(*q, *p);
            let t = dot(sub(a.at, *p), along) / dot(along, along).max(1e-12);
            // an end within a hand's breadth of the end of a pipe is a joint that was missed and no branch
            let far = t * norm(along) > 0.01 && (1.0 - t) * norm(along) > 0.01;
            far && norm(sub(a.at, add(*p, mul(along, t)))) < r + 0.005 && super::ifc_mep::systems_of(m, schema, *id).iter().any(|s| mine.contains(s))
        })
        .map(|x| x.0)
}
