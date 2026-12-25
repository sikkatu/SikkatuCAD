// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A fixture moves and its branches are laid anew: from the port of the fixture to the nearest thing that stays, a tee of
//! a riser or another piece of equipment. The riser, its openings and the other fixtures stand where they stood.
//!
//! The new branch has the size, the system and the bends of the old one. A drain keeps falling: it has as much height as
//! there is between its ends, and where that gives less than the least slope of its system the move is refused, as it is
//! where the bends have no room.
use std::collections::HashSet;

use ifc::geometry::units::UnitScale;
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{dot, guid, is_a, unit, Touched, V3};
use super::ifc_mep::{attr_enum, bend_set, name_of, owner_of_port, port_info, ports_of, systems_of, PortInfo};
use super::ifc_mep_rules::{least_slope, min_straight};
use super::ifc_palette::system_rules;
use super::ifc_penetration::{size_of, system_type, Size};
use super::ifc_shape::{mul, norm, sub};
use super::*;
use crate::refusal::Refusal;

/// The pieces of a run from a port of an element that moves to the port of the thing that stays.
pub(super) struct Branch {
    pub port: EntityId,
    parts: Vec<EntityId>,
    end: EntityId,
    pub anchor: EntityId,
}

/// Whether an element is a piece of a run: a segment, a bend, a transition.
pub(super) fn is_piece(m: &Model, schema: &Schema, id: EntityId) -> bool {
    is_a(m, schema, id, "IfcFlowSegment") || (is_a(m, schema, id, "IfcFlowFitting") && ports_of(m, schema, id).len() == 2)
}

/// The branch at a port; `None`: nothing is joined there, it has an open end, or it comes back to what moves.
pub(super) fn branch(m: &Model, schema: &Schema, units: &UnitScale, port: EntityId, moved: &HashSet<EntityId>) -> Option<Branch> {
    let mate = |p: EntityId| port_info(m, schema, units, p).mate;
    let mut at = mate(port)?;
    let mut parts = Vec::new();
    loop {
        let x = owner_of_port(m, schema, at)?;
        if moved.contains(&x) || parts.contains(&x) {
            return None;
        }
        if !is_piece(m, schema, x) {
            return Some(Branch { port, parts, end: at, anchor: x });
        }
        parts.push(x);
        let other = ports_of(m, schema, x).into_iter().find(|p| *p != at)?;
        at = mate(other)?;
    }
}

type P2 = [f64; 2];

fn turned(d: P2, degrees: f64) -> P2 {
    let (s, c) = degrees.to_radians().sin_cos();
    [d[0] * c - d[1] * s, d[0] * s + d[1] * c]
}

fn flat(v: V3) -> Option<P2> {
    let l = v[0].hypot(v[1]);
    (l > 0.5 * norm(v)).then(|| [v[0] / l, v[1] / l])
}

/// What the bends of a run ask for.
struct Bends {
    /// The turns that there are fittings for, degrees, those near 45 first.
    angles: Vec<f64>,
    /// How far a joint gives, degrees.
    gives: f64,
    radius: f64,
    straight: f64,
}

impl Bends {
    /// Metres that a turn takes of the pieces on both sides.
    fn takes(&self, degrees: f64) -> f64 {
        self.radius * (degrees.to_radians() / 2.0).tan()
    }

    fn there_is(&self, degrees: f64) -> bool {
        degrees <= self.gives || self.angles.iter().any(|a| (a - degrees).abs() <= self.gives.max(0.5) - 0.05)
    }

    /// Whether every corner of the way has its fitting and every piece its room. `from`, `to`: the directions in which
    /// the way begins and ends, where they are given; elsewhere it begins or ends in an upright piece.
    fn fits(&self, way: &[P2], from: Option<P2>, to: Option<P2>) -> bool {
        let dirs: Vec<P2> = way.windows(2).filter_map(|w| flat([w[1][0] - w[0][0], w[1][1] - w[0][1], 0.0])).collect();
        if dirs.len() + 1 != way.len() {
            return false;
        }
        let angle = |a: P2, b: P2| (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0).acos().to_degrees();
        let ends = [from.map_or(90.0, |d| angle(d, dirs[0])), to.map_or(90.0, |d| angle(dirs[dirs.len() - 1], d))];
        // a pipe leaves its port straight on
        if from.is_some() && ends[0] > self.gives.max(1.0) || to.is_some() && ends[1] > self.gives.max(1.0) {
            return false;
        }
        let turns: Vec<f64> = dirs.windows(2).map(|w| angle(w[0], w[1])).collect();
        if !turns.iter().all(|t| self.there_is(*t)) {
            return false;
        }
        (0..dirs.len()).all(|i| {
            let long = (way[i + 1][0] - way[i][0]).hypot(way[i + 1][1] - way[i][1]);
            let before = if i > 0 { Some(turns[i - 1]) } else { from.is_none().then_some(90.0) };
            let after = if i < turns.len() { Some(turns[i]) } else { to.is_none().then_some(90.0) };
            let need = before.map_or(0.0, |t| self.takes(t)) + after.map_or(0.0, |t| self.takes(t));
            long >= need + if before.is_some() && after.is_some() { self.straight } else { 0.01 } - 1e-6
        })
    }
}

/// The ways in plan from `a` to `b`, the best first: the shortest one, a bend counted as a third of a metre.
fn ways(a: P2, from: Option<P2>, b: P2, to: Option<P2>, bends: &Bends) -> Vec<Vec<P2>> {
    let mut out: Vec<Vec<P2>> = vec![vec![a, b]];
    let angles: Vec<f64> = bends.angles.iter().flat_map(|x| [*x, -*x]).collect();
    // where the lines p + s u and q - t v meet: s and t
    let cross = |p: P2, u: P2, q: P2, v: P2| -> Option<(f64, f64)> {
        let det = u[0] * v[1] - u[1] * v[0];
        let w = [q[0] - p[0], q[1] - p[1]];
        (det.abs() > 1e-6).then(|| ((w[0] * v[1] - w[1] * v[0]) / det, (u[0] * w[1] - u[1] * w[0]) / det))
    };
    let on = |p: P2, d: P2, s: f64| [p[0] + d[0] * s, p[1] + d[1] * s];
    // the first and the last direction: given, or any that the other end can turn to
    let starts: Vec<P2> = match (from, to) {
        (Some(d), _) => vec![d],
        (None, Some(e)) => std::iter::once(e).chain(angles.iter().map(|x| turned(e, *x))).collect(),
        (None, None) => Vec::new(),
    };
    for u in starts {
        let lasts: Vec<P2> = match to {
            Some(e) => vec![e],
            None => angles.iter().map(|x| turned(u, *x)).collect(),
        };
        for v in lasts {
            if let Some((s, _)) = cross(a, u, b, v).filter(|(s, t)| *s > 0.0 && *t > 0.0) {
                out.push(vec![a, on(a, u, s), b]);
            }
            // a piece askew between the two: near the fixture, in the middle, near the tee
            for x in &angles {
                let w = turned(u, *x);
                let least = bends.takes(x.abs()) + 0.02;
                let first = [least, least + 0.1];
                for s in first {
                    let p = on(a, u, s);
                    if let Some((r, _)) = cross(p, w, b, v).filter(|(r, t)| *r > 0.0 && *t > 0.0) {
                        out.push(vec![a, p, on(p, w, r), b]);
                    }
                }
                // two pieces askew, for a port that looks away from where the way goes
                let p = on(a, u, least);
                for y in &angles {
                    let q = on(p, w, bends.takes(x.abs()) + bends.takes(y.abs()) + bends.straight + 0.01);
                    let w2 = turned(w, *y);
                    if let Some((r, _)) = cross(q, w2, b, v).filter(|(r, t)| *r > 0.0 && *t > 0.0) {
                        out.push(vec![a, p, q, on(q, w2, r), b]);
                    }
                }
                // from the tee back, when its last piece is to be as short as it can
                let q = on(b, v, -least);
                if let Some((s, _)) = cross(a, u, q, w).filter(|(s, r)| *s > 0.0 && *r > 0.0) {
                    out.push(vec![a, on(a, u, s), q, b]);
                }
            }
        }
    }
    let cost = |w: &Vec<P2>| w.windows(2).map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1])).sum::<f64>() + 0.33 * (w.len() as f64 - 2.0);
    out.retain(|w| bends.fits(w, from, to));
    out.sort_by(|x, y| cost(x).total_cmp(&cost(y)));
    out
}

fn refused(port: Option<String>, msg: String, details: J) -> ApiErr {
    Refusal::new("edit_failed", "run_follow_failed", msg).details(json!({"port": port, "why": details})).into()
}

/// Lays the branch anew between the port where it is now and the thing that stays. Returns what the reply says of it.
pub(super) fn relay(m: &mut Model, schema: &'static Schema, units: &UnitScale, b: &Branch, t: &mut Touched) -> Result<J, ApiErr> {
    let (p, q): (PortInfo, PortInfo) = (port_info(m, schema, units, b.port), port_info(m, schema, units, b.end));
    let port = guid(m, schema, b.port);
    let Some(seg) = b.parts.iter().copied().find(|x| is_a(m, schema, *x, "IfcFlowSegment")) else {
        return Err(refused(port, "the pipe cannot follow the move: the fixture is joined to a part that stays, without a pipe between them".into(), json!("no_pipe")));
    };
    let system = systems_of(m, schema, seg).into_iter().next();
    let kind = system_type(m, schema, seg).or_else(|| p.system_type.clone());
    let along = {
        let ends: Vec<V3> = ports_of(m, schema, seg).into_iter().map(|x| port_info(m, schema, units, x).at).collect();
        ends.first().zip(ends.last()).map_or([1.0, 0.0, 0.0], |(a, b)| sub(*b, *a))
    };
    let size = size_of(m, schema, units, seg, None, along).or(p.diameter.map(Size::Round));
    let Some(size) = size else {
        return Err(refused(port, "the pipe cannot follow the move: its size is not known".into(), json!("no_size")));
    };
    let (profile, across, radius) = match size {
        Size::Round(d) => (json!({"circle": d}), d, 1.5 * d),
        Size::Rect(w, h) => (json!({"rect": [w, h]}), w.max(h), w.max(h)),
    };
    let rules = kind.as_deref().and_then(system_rules);
    let (mut angles, gives) = rules.map(bend_set).unwrap_or_default();
    if angles.is_empty() {
        angles = vec![45.0, 90.0];
    }
    angles.sort_by(|a, b| (a - 45.0).abs().total_cmp(&(b - 45.0).abs()));
    let bends = Bends { angles, gives, radius, straight: min_straight(kind.as_deref(), across) };

    let (from, to) = (flat(p.dir), flat(mul(q.dir, -1.0)));
    let (a, z) = (p.at, q.at);
    let least = kind.as_deref().and_then(|k| least_slope(k, across));
    // a pipe that need not fall and joins two ends of other heights goes up or down beside its first port
    let step = (from.is_some() && to.is_some() && least.is_none() && (a[2] - z[2]).abs() > 1e-3).then(|| bends.takes(90.0) + 0.02);
    let start = match (step, from) {
        (Some(s), Some(d)) => [a[0] + d[0] * s, a[1] + d[1] * s],
        _ => [a[0], a[1]],
    };
    let begins = if step.is_some() { None } else { from };
    // both ends upright: from the one straight to the other
    let Some(plan) = ways(start, begins, [z[0], z[1]], to, &bends).into_iter().next() else {
        return Err(refused(port, "the pipe cannot follow the move: its bends have no room between the fixture and the riser".into(), json!("no_room")));
    };
    let long: f64 = plan.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    // the heights: a drain falls all the way; where one end is upright its pipe takes what is left over
    let drop = if p.flow.as_deref() == Some("SINK") { z[2] - a[2] } else { a[2] - z[2] };
    let sign = if p.flow.as_deref() == Some("SINK") { 1.0 } else { -1.0 };
    let upright = from.is_none() || to.is_none();
    let slope = match least {
        None => {
            if upright { 0.0 } else { (z[2] - a[2]).abs() / long.max(1e-9) * f64::from(step.is_none()) }
        }
        Some(least) => {
            let slope = if upright { before(m, schema, units, &b.parts).unwrap_or(least).max(least) } else { drop / long.max(1e-9) };
            if slope < 0.95 * least || upright && drop < slope * long {
                let m = crate::refusal::m;
                let msg = format!("the drain cannot follow the move: it would be {} m long and has {} m to fall, it needs {} m", m(long), m(drop), m(least * long));
                return Err(refused(port, msg, json!({"length": r4(long), "fall": r4(drop), "needed": r4(least * long)})));
            }
            slope
        }
    };
    let mut path: Vec<V3> = Vec::new();
    if step.is_some() {
        path.push([start[0], start[1], a[2]]);
    }
    let mut gone = 0.0;
    for (i, w) in plan.iter().enumerate() {
        if i > 0 {
            gone += (w[0] - plan[i - 1][0]).hypot(w[1] - plan[i - 1][1]);
        }
        // measured from the end whose height the level pieces have
        let height = if from.is_none() || step.is_some() { z[2] - sign * slope * (long - gone) } else { a[2] + sign * slope * gone };
        path.push([w[0], w[1], height]);
    }
    // the ends themselves are the ports
    let near = |p: V3, q: V3| norm(sub(p, q)) < 1e-4;
    path.retain(|p| !near(*p, a) && !near(*p, z));

    let base = name_of(m, schema, seg).map(|n| n.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end().to_string()).filter(|n| !n.is_empty());
    let class = m.get(seg).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone());
    let fitting = b.parts.iter().find(|x| is_a(m, schema, **x, "IfcFlowFitting")).and_then(|x| m.get(*x)).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone());
    let storey = super::ifc_penetration::container_of(m, schema, seg).and_then(|s| guid(m, schema, s));
    let mut ask = json!({"from": port, "to": guid(m, schema, b.end), "path": path, "as_given": true, "slope": 0.0, "profile": profile, "auto_adapter": true,
        "class": class, "predefined_type": attr_enum(m, schema, seg, "PredefinedType"), "system_type": kind, "name": base, "storey": storey});
    if let Some(f) = fitting {
        ask["fitting_class"] = json!(f);
    }
    ask["system"] = system.and_then(|s| guid(m, schema, s)).map_or(json!(false), |s| json!(s));
    if let Some(o) = ask.as_object_mut() {
        o.retain(|_, v| !v.is_null());
    }
    let old: Vec<String> = b.parts.iter().filter_map(|x| guid(m, schema, *x)).collect();
    for x in &b.parts {
        let mut away = Touched::default();
        super::ifc_edit::delete(m, schema, *x, &mut away)?;
        t.deleted.extend(away.deleted);
    }
    let mut made = Touched::default();
    super::ifc_mep::add_run(m, schema, &ask, None, &mut made).map_err(|e| refused(port.clone(), format!("the pipe cannot follow the move: {}", e.1), json!("not_laid")))?;
    t.created.append(&mut made.created);
    let new = made.info.get("elements").cloned().unwrap_or_default();
    // the openings of the old pieces become those of the new ones
    let replaced = t.info.entry("replaced".to_string()).or_insert_with(|| json!({}));
    for g in &old {
        replaced[g.as_str()] = new.clone();
    }
    let mut out = json!({"port": port, "to": guid(m, schema, b.anchor), "removed": old, "elements": new, "length": made.info.get("length")});
    if least.is_some() {
        out["slope"] = json!(r4(slope));
    }
    Ok(out)
}

fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// The slope that the level pieces of a branch had, all of them together.
fn before(m: &Model, schema: &Schema, units: &UnitScale, parts: &[EntityId]) -> Option<f64> {
    let (mut fall, mut long) = (0.0, 0.0);
    for x in parts {
        let at: Vec<V3> = ports_of(m, schema, *x).into_iter().map(|p| port_info(m, schema, units, p).at).collect();
        let [a, b] = at[..] else { continue };
        let d = sub(b, a);
        if unit(d).is_some_and(|u| dot(u, [0.0, 0.0, 1.0]).abs() < 0.3) {
            long += d[0].hypot(d[1]);
            fall += d[2].abs();
        }
    }
    (long > 0.0).then(|| fall / long)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sewer() -> Bends {
        Bends { angles: vec![45.0, 30.0, 67.5, 15.0, 87.5], gives: 2.0, radius: 0.165, straight: 0.13 }
    }

    #[test]
    fn a_step_to_the_side_takes_two_gentle_bends() {
        let w = ways([0.0, 0.3], Some([1.0, 0.0]), [3.0, 0.0], Some([1.0, 0.0]), &sewer());
        let best = &w[0];
        assert_eq!(best.len(), 4, "{best:?}");
        assert!((best[1][1] - 0.3).abs() < 1e-9 && best[2][1].abs() < 1e-9, "{best:?}");
        // 15 degrees would be shorter in pipe and long in place; whatever is taken has its fitting and its room
        assert!(w.iter().all(|w| sewer().fits(w, Some([1.0, 0.0]), Some([1.0, 0.0]))));
        // straight on needs no bend
        assert_eq!(ways([0.0, 0.0], Some([1.0, 0.0]), [3.0, 0.0], Some([1.0, 0.0]), &sewer())[0].len(), 2);
        // round a square corner: there is no fitting of 90 degrees for a drain, two of 45 do it, and copper has one
        assert_eq!(ways([0.0, 0.0], Some([1.0, 0.0]), [3.0, 2.0], Some([0.0, 1.0]), &sewer())[0].len(), 4);
        let copper = Bends { angles: vec![45.0, 90.0], gives: 0.0, radius: 0.033, straight: 0.04 };
        assert_eq!(ways([0.0, 0.0], Some([1.0, 0.0]), [3.0, 2.0], Some([0.0, 1.0]), &copper)[0].len(), 4, "45 and 45 are the shorter way");
        assert!(ways([0.0, 0.0], Some([1.0, 0.0]), [3.0, 2.0], Some([0.0, 1.0]), &copper).contains(&vec![[0.0, 0.0], [3.0, 0.0], [3.0, 2.0]]));
        // no room for two bends in 20 centimetres
        assert!(ways([0.0, 0.3], Some([1.0, 0.0]), [0.2, 0.0], Some([1.0, 0.0]), &sewer()).is_empty());
    }

    #[test]
    fn a_pipe_from_the_floor_may_start_anywhere() {
        let w = ways([0.0, 1.0], None, [3.0, 0.0], Some([1.0, 0.0]), &sewer());
        assert_eq!(w[0].len(), 3, "{:?}", w[0]);
        assert!(w[0][1][1].abs() < 1e-9, "it comes to the tee in its line: {:?}", w[0]);
    }
}
