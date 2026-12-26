// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Construction joints: planes that stand upright and part what is poured into what is poured first and what comes after it.
//!
//! IFC has no class for them. A joint is an `IfcVirtualElement`, which is what the standard has for boundaries that are no
//! building part, with the `ObjectType` `CONSTRUCTION_JOINT` and a body as thin as a line where it goes through the concrete.
//! It stands in its plane, so it goes with its storey; `SKT_Joint` says what it goes through and which side is first.
//!
//! `add_joint {at, turn?, exact?, other_first?, name?}` sets one where SP 70.13330.2012, 5.3.12 allows it: across a flat slab along
//! its shorter side, across a beam in the middle third of its span, between beams in the two middle quarters of the span of the slab.
//! A place that is not allowed is given up for the nearest that is, or refused with `exact`. `swap_joint` turns the order round.

use std::collections::BTreeSet;

use ifc::{authoring_handle, AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{body, extrude, named, placement, rect_profile, run_batch, site};
use super::ifc_bar_lie::{Cast, CAST};
use super::ifc_bar_region::frame_of;
use super::ifc_drawings::concrete_among;
use super::ifc_edit::{bad, guid, is_a, Touched, IV};
use super::ifc_lay_rebar::beam_lines;
use super::ifc_mep::{attr, name_of, write_props};
use super::ifc_penetration::{bodies, ids_of, prop_text};
use super::ifc_pour::{storeys, Plan, Stage};
use super::ifc_report::r3;
use super::ifc_skin::FINE;
use super::ifc_takeoff::Reader;
use super::ApiErr;
use crate::refusal::Refusal;
use crate::solids::{cross, dot, mul, unit, P};

pub(super) const JOINT_SET: &str = "SKT_Joint";
pub(super) const JOINT_TYPE: &str = "CONSTRUCTION_JOINT";
const JOINT_CLASS: &str = "IfcVirtualElement";
const UP: P = [0.0, 0.0, 1.0];
/// Further from where it was asked for a joint is not set by itself, metres.
const AWAY: f64 = 4.0;
/// Two joints that are nearer to one another leave no room for the laps between them.
const APART: f64 = 1.5;

pub(super) struct Joint {
    pub id: EntityId,
    pub guid: String,
    pub name: String,
    /// The plane: the points `p` with `n·p = h`, metres.
    pub n: P,
    pub h: f64,
    /// Whether what is poured first is where `n` looks away from.
    pub low: bool,
    /// The element that it was set in, and a height in it.
    pub of: String,
    pub level: f64,
    /// It parts that element alone, and not all that is poured with it.
    pub alone: bool,
    /// The elements that it goes through, as they were when it was set.
    pub cuts: Vec<String>,
}

/// The joints that go through an element.
pub(super) fn through<'a>(all: &'a [Joint], g: &'a str) -> impl Iterator<Item = &'a Joint> + 'a {
    all.iter().filter(move |j| j.cuts.iter().any(|c| c == g))
}

pub(super) fn is_joint(m: &Model, schema: &Schema, id: EntityId) -> bool {
    is_a(m, schema, id, JOINT_CLASS) && attr(m, schema, id, "ObjectType").and_then(|v| v.as_text()) == Some(JOINT_TYPE)
}

/// The joints of a model.
pub(super) fn joints(m: &Model, schema: &Schema) -> Vec<Joint> {
    let Ok(units) = ifc::geometry::units::resolve(m) else { return Vec::new() };
    let of = |id: EntityId| -> Option<Joint> {
        let word = |name: &str| prop_text(m, schema, id, JOINT_SET, name);
        // the plane is where it stands: along its x axis, and upright
        let w = ifc::product_world_transform(m, &units, id).ok()?;
        let whole = |x: f64, k: f64| (x * k).round() / k + 0.0;
        let n = unit(cross([w.basis[0][0], w.basis[0][1], 0.0], UP))?.map(|x| whole(x, 1e9));
        Some(Joint {
            id,
            guid: guid(m, schema, id)?,
            name: name_of(m, schema, id).unwrap_or_default(),
            n,
            h: whole(dot(n, w.origin), 1e6),
            low: word("First").as_deref() != Some("high"),
            of: word("Of")?,
            level: w.origin[2] + word("Level")?.trim().parse::<f64>().ok()?,
            alone: word("Parts").as_deref() == Some("element"),
            cuts: word("Cuts").unwrap_or_default().split_whitespace().map(str::to_string).collect(),
        })
    };
    ids_of(m, schema, JOINT_CLASS).into_iter().filter(|id| is_joint(m, schema, *id)).filter_map(of).collect()
}

/// Why a joint may not stand somewhere.
#[derive(Clone, Debug)]
enum Why {
    /// A beam has it outside of the middle third of its span; from where to where it may be there.
    Beam(String, f64, f64),
    /// It goes along a beam.
    Along(String),
    /// Outside of the two middle quarters of the span of a slab between two beams or walls.
    Quarter,
    /// It goes through a footing that is poured at once.
    Footing(String),
    Near(String),
    /// Along the longer side of a flat slab.
    Side,
    /// Beside the element.
    Off,
}

impl Why {
    /// The reason in a word, and its numbers.
    fn told(&self) -> (&'static str, J) {
        match self {
            Why::Beam(name, a, b) => ("joint_in_beam", json!({"beam": name, "from": r3(*a), "to": r3(*b)})),
            Why::Along(name) => ("joint_along_beam", json!({"beam": name})),
            Why::Quarter => ("joint_near_support", J::Null),
            Why::Footing(name) => ("joint_in_footing", json!({"footing": name})),
            Why::Near(name) => ("joint_near_joint", json!({"joint": name})),
            Why::Side => ("joint_long_side", J::Null),
            Why::Off => ("joint_beside", J::Null),
        }
    }

    fn refusal(&self) -> Refusal {
        let (reason, details) = self.told();
        let msg = match self {
            Why::Beam(name, a, b) => format!("a joint goes through the beam {name} in the middle third of its span only: from {a:.2} to {b:.2} m from its support (SP 70, 5.3.12)"),
            Why::Along(name) => format!("the joint would go along the beam {name}: it goes across beams, or between them (SP 70, 5.3.12)"),
            Why::Quarter => "a joint goes along beams in the two middle quarters of the span of the slab only (SP 70, 5.3.12)".to_string(),
            Why::Footing(name) => format!("the joint would go through the footing {name}, which is poured at once"),
            Why::Near(name) => format!("the joint {name} is nearer than {APART} m: the bars have no room for their laps"),
            Why::Side => "a joint of a flat slab goes along its shorter side (SP 70, 5.3.12)".to_string(),
            Why::Off => "the joint would stand beside the element".to_string(),
        };
        let r = Refusal::bad(reason, msg).param("at");
        if details.is_null() { r } else { r.details(details) }
    }
}

/// Where a joint of one direction may not stand: stretches along the way across it, each with its reason.
struct Rules {
    /// From where to where the element goes.
    reach: (f64, f64),
    not: Vec<(f64, f64, Why)>,
}

impl Rules {
    fn why(&self, h: f64) -> Option<&Why> {
        self.not.iter().find(|x| h > x.0 + 1e-6 && h < x.1 - 1e-6).map(|x| &x.2)
    }

    /// The nearest place that is allowed, by whole centimetres from the edge of the element.
    fn nearest(&self, h: f64) -> Option<f64> {
        if self.why(h).is_none() {
            return Some(h);
        }
        let step = |x: f64, up: bool| { let k = (x - self.reach.0) * 100.0; self.reach.0 + if up { (k - 1e-6).ceil() } else { (k + 1e-6).floor() } / 100.0 };
        let ends = self.not.iter().flat_map(|x| [step(x.0, false), step(x.1, true)]);
        ends.filter(|x| x.is_finite() && self.why(*x).is_none()).min_by(|a, b| (a - h).abs().total_cmp(&(b - h).abs()))
    }
}

/// The side of a slab that a joint may go along: what stands in its way for the way `n` across it.
fn rules(r: &Reader, plan: &Plan, stage: Stage, target: usize, n: P) -> Rules {
    let along = cross(UP, n);
    let called = |id: EntityId| name_of(r.m, r.schema, id).unwrap_or_default();
    let (c, kind) = plan.casts[target];
    // slabs that are poured with it are one with it: the edge is where the last of them ends
    let one = |k: &str| k == kind && ["slab", "roof", "raft"].contains(&kind);
    let reach = plan.parts.iter().filter(|p| p.stage == stage && one(plan.casts[p.cast].1)).map(|p| plan.casts[p.cast].0.span(n)).chain([c.span(n)]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1)));
    let mut not = vec![(f64::NEG_INFINITY, reach.0 + 0.3, Why::Off), (reach.1 - 0.3, f64::INFINITY, Why::Off)];
    for (_, j) in plan.joints.iter().enumerate().filter(|(k, _)| plan.of[*k] == Some(stage)) {
        let s = dot(j.n, n);
        if s.abs() > 0.99 && (!j.alone || Some(&j.of) == guid(r.m, r.schema, c.id).as_ref()) {
            not.push((j.h * s.signum() - APART, j.h * s.signum() + APART, Why::Near(j.name.clone())));
        }
    }
    if kind == "wall" {
        return Rules { reach, not };
    }
    let mine: Vec<(&Cast, &str)> = plan.parts.iter().filter(|p| p.stage == stage).map(|p| p.cast).collect::<BTreeSet<_>>().into_iter().map(|i| plan.casts[i]).collect();
    let beams: BTreeSet<EntityId> = mine.iter().filter(|c| ["beam", "member", "grade"].contains(&c.1)).map(|c| c.0.id).collect();
    let across = c.span(along);
    // what goes along the joint holds the slab from both sides
    let mut holds: Vec<(f64, f64)> = Vec::new();
    let mut ribbed = false;
    for l in beam_lines(r, &beams) {
        let (k, o) = (dot(n, l.u), dot(n, l.o));
        let name = l.ids.first().map(|i| called(*i)).unwrap_or_default();
        if k.abs() < 0.05 {
            let (a, b) = { let (o, k) = (dot(along, l.o), dot(along, l.u)); let (a, b) = (o + k * l.ends[0], o + k * l.ends[1]); (a.min(b), a.max(b)) };
            if a > across.1 - 0.3 || b < across.0 + 0.3 {
                continue;
            }
            ribbed = true;
            holds.push((o - l.half, o + l.half));
            not.push((o - l.half - 0.05, o + l.half + 0.05, Why::Along(name)));
            continue;
        }
        let at = |s: f64| o + k * s;
        // only where the joint, as long as it is, meets the line
        if at(l.ends[0]).max(at(l.ends[1])) < reach.0 || at(l.ends[0]).min(at(l.ends[1])) > reach.1 {
            continue;
        }
        ribbed = true;
        let mut from = l.ends[0];
        let mut last = Why::Beam(name.clone(), 0.0, 0.0);
        // a beam whose supports the model does not have, or only one of them, lies on its ends
        let mut on = l.supports.clone();
        if on.len() < 2 {
            let free = |x: f64| l.supports.iter().all(|s| (s[0] - x).abs().min((s[1] - x).abs()) > 0.5);
            on.extend(l.ends.into_iter().filter(|x| free(*x)).map(|x| [x, x]));
            on.sort_by(|a, b| a[0].total_cmp(&b[0]));
        }
        for w in on.windows(2) {
            let (a, b) = (w[0][1], w[1][0]);
            let third = (b - a) / 3.0;
            if third < 0.1 {
                continue;
            }
            last = Why::Beam(l.ids.iter().find_map(|i| { let c = plan.casts.iter().find(|c| c.0.id == *i)?.0; let (p, q) = c.span(l.u); let m = dot(l.o, l.u) + (a + b) / 2.0; (p < m && m < q).then(|| called(*i)) }).unwrap_or_else(|| name.clone()), third, 2.0 * third);
            let (p, q) = (at(from), at(a + third));
            not.push((p.min(q), p.max(q), last.clone()));
            from = b - third;
        }
        let (p, q) = (at(from), at(l.ends[1]));
        not.push((p.min(q), p.max(q), last));
    }
    if kind != "raft" && kind != "grade" {
        for (w, _) in plan.casts.iter().filter(|w| w.1 == "wall") {
            let size = (w.span(n), w.span(along));
            let thin = size.0 .1 - size.0 .0;
            // a wall under the slab that goes along the joint
            if thin < 0.6 && size.1 .1 - size.1 .0 > 2.0 * thin && (w.solid.cube.hi[2] - c.solid.cube.lo[2]).abs() < 0.7 && size.1 .0 < across.1 - 0.3 && size.1 .1 > across.0 + 0.3 {
                holds.push(size.0);
            }
        }
        holds.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in holds.windows(2) {
            let (a, b) = (w[0].1, w[1].0);
            if b - a > 0.4 {
                not.push((a, a + (b - a) / 4.0, Why::Quarter));
                not.push((b - (b - a) / 4.0, b, Why::Quarter));
            }
        }
    }
    for (f, _) in mine.iter().filter(|f| f.1 == "footing") {
        let s = f.span(n);
        let t = f.span(along);
        if t.0 < across.1 && t.1 > across.0 {
            not.push((s.0 - 0.05, s.1 + 0.05, Why::Footing(called(f.id))));
        }
    }
    if !ribbed && ["slab", "roof", "raft"].contains(&kind) {
        let far = |w: P| { let s = mine.iter().filter(|c| c.1 == kind).map(|c| c.0.span(w)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1))); s.1 - s.0 };
        if far(along) > 1.05 * far(n) {
            not.push((f64::NEG_INFINITY, f64::INFINITY, Why::Side));
        }
    }
    Rules { reach, not }
}

/// The bodies of concrete of a model that is being edited.
pub(super) fn concrete(r: &Reader) -> Vec<Cast> {
    if !super::ifc_formwork::has_concrete(r) {
        return Vec::new();
    }
    let ids: Vec<(EntityId, &'static str)> = ids_of(r.m, r.schema, "IfcElement").into_iter().filter_map(|id| r.kind(id).and_then(|k| CAST.iter().find(|c| **c == k)).map(|k| (id, *k))).collect();
    let list: Vec<EntityId> = ids.iter().map(|x| x.0).collect();
    bodies(r.m, &list, true).into_iter().filter(|b| !b.tris.is_empty()).filter_map(|b| Some(Cast::new(r, b.id, ids.iter().find(|x| x.0 == b.id)?.1, b.tris))).collect()
}

pub(super) fn hosts(r: &Reader) -> BTreeSet<EntityId> {
    ids_of(r.m, r.schema, "IfcReinforcingElement").into_iter().filter_map(|b| r.host(b)).collect()
}

/// After an edit of concrete: what the joints go through is written anew, so that the bars of a slab that came later are lapped at
/// them as well. One whose own element is gone belongs to another that it goes through. Cheap when the model has no joints.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, t: &mut Touched) -> Result<(), ApiErr> {
    let all = joints(m, schema);
    if all.is_empty() {
        return Ok(());
    }
    let there = |g: &str| super::ifc_edit::find_guid(m, g).is_ok();
    let text = |id: EntityId, name: &str, v: String| (id, JOINT_SET.to_string(), name.to_string(), json!(v), Some("IFCTEXT"));
    let heirs: Vec<_> = all.iter().filter(|j| !there(&j.of)).filter_map(|j| Some(text(j.id, "Of", j.cuts.iter().find(|c| there(c))?.clone()))).collect();
    let touched = {
        let r = Reader::new(m, schema, false)?;
        t.created.iter().chain(&t.changed).filter_map(|g| super::ifc_edit::find_guid(m, g).ok()).any(|id| r.kind(id).is_some_and(|k| CAST.contains(&k)))
    };
    if heirs.is_empty() && !touched {
        return Ok(());
    }
    write_props(m, schema, heirs, &mut Touched::default())?;
    let told: Vec<_> = {
        let r = Reader::new(m, schema, false)?;
        let casts = concrete(&r);
        let plan = Plan::of(&r, concrete_among(&r, &casts, &hosts(&r)), storeys(&r));
        let new = |j: usize| -> Vec<String> { plan.cut_by(j).into_iter().filter_map(|i| guid(m, schema, plan.casts[i].0.id)).collect() };
        plan.joints.iter().enumerate().filter_map(|(k, j)| {
            let cuts = new(k);
            let (a, b): (BTreeSet<&String>, BTreeSet<&String>) = (cuts.iter().collect(), j.cuts.iter().collect());
            (!cuts.is_empty() && a != b).then(|| text(j.id, "Cuts", cuts.join(" ")))
        }).collect()
    };
    write_props(m, schema, told, &mut Touched::default())
}

/// `swap_joint` on a joint: what was poured after it is poured first now.
pub(super) fn swap_joint(m: &mut Model, schema: &'static Schema, target: EntityId, t: &mut Touched) -> Result<(), ApiErr> {
    let Some(j) = joints(m, schema).into_iter().find(|j| j.id == target) else {
        return Err(Refusal::bad("not_a_joint", "swap_joint works on a construction joint").into());
    };
    write_props(m, schema, vec![(target, JOINT_SET.to_string(), "First".to_string(), json!(if j.low { "high" } else { "low" }), Some("IFCTEXT"))], &mut Touched::default())?;
    t.changed.push(j.guid);
    Ok(())
}

/// `add_joint`: see the head of the file.
pub(super) fn add_joint(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let at = p.get("at").and_then(J::as_array).filter(|a| (2..=3).contains(&a.len())).and_then(|a| a.iter().map(J::as_f64).collect::<Option<Vec<f64>>>());
    let at = at.filter(|a| a.iter().all(|x| x.is_finite())).ok_or_else(|| bad("add_joint needs \"at\": [x, y] or [x, y, z] in metres"))?;
    let flag = |k: &str| p.get(k).and_then(J::as_bool).unwrap_or(false);
    // ---- where it goes
    let (n, h, level, asked, why, box_of, cuts, alone, storey, first) = {
        let r = Reader::new(m, schema, false)?;
        let casts = concrete(&r);
        let plan = Plan::of(&r, concrete_among(&r, &casts, &hosts(&r)), storeys(&r));
        let kind = r.kind(target).unwrap_or("other");
        let Some(i) = plan.casts.iter().position(|c| c.0.id == target) else {
            return Err(Refusal::new("not_supported_for_format", "joint_not_here", format!("a construction joint goes through concrete that is cast on the site, and this is: {kind}")).param(kind).into());
        };
        let (c, on) = plan.casts[i];
        if ["column", "pile", "footing", "stair"].contains(&on) {
            return Err(Refusal::new("not_supported_for_format", "joint_by_itself", "columns are poured from floor to floor, a pile, a footing and a stair at once: their joints are there by themselves").into());
        }
        let level = at.get(2).copied().unwrap_or((c.solid.cube.lo[2] + c.solid.cube.hi[2]) / 2.0);
        let mine = plan.parts.iter().filter(|x| x.cast == i);
        let stage = mine.clone().find(|x| x.planes.iter().all(|(n, h)| n[2] * level <= h + 1e-9 || n[2] == 0.0)).or(mine.clone().next()).map(|x| x.stage).ok_or_else(|| bad("the element has no concrete"))?;
        // the way across the joint: along a wall or a beam, else along the longer side of the slab first
        let long = crate::solids::along(&c.solid.tris).map(|u| [u[0], u[1], 0.0]).and_then(unit);
        let way: Option<P> = if on == "wall" || ["beam", "member", "grade"].contains(&on) {
            long
        } else {
            let u = frame_of(&c.solid.tris, UP).map_or([1.0, 0.0, 0.0], |f| f.u);
            let v = cross(UP, u);
            let far = |w: P| { let s = plan.parts.iter().filter(|p| p.stage == stage && plan.casts[p.cast].1 == on).map(|p| plan.casts[p.cast].0.span(w)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1))); s.1 - s.0 };
            let (a, b) = if far(u) >= far(v) - 1e-6 { (u, v) } else { (v, u) };
            Some(if flag("turn") { b } else { a })
        };
        let p0 = [at[0], at[1], 0.0];
        let w = way.ok_or_else(|| bad("the element has no way along it"))?;
        // one way of a line of the plan looks up, else to the right
        let n = if w[0] < -1e-9 || w[0].abs() <= 1e-9 && w[1] < 0.0 { mul(w, -1.0) } else { w }.map(|x| if x.abs() < 1e-12 { 0.0 } else { x });
        let rules = rules(&r, &plan, stage, i, n);
        let asked = dot(p0, n);
        let why = rules.why(asked).cloned();
        let near = rules.nearest(asked);
        let h = match near {
            Some(x) if (x - asked).abs() <= AWAY && (why.is_none() || !flag("exact")) => x,
            _ => {
                let mut x = why.unwrap_or(Why::Off).refusal();
                if let Some(h) = near {
                    // the same request with the place where it is allowed
                    let by = h - asked;
                    let mut q = p.clone();
                    q["at"] = json!([r3(at[0] + n[0] * by), r3(at[1] + n[1] * by)]);
                    x = x.fix(json!({"op": "edit", "action": "add_joint", "target": guid(m, schema, target), "params": q}));
                }
                return Err(x.into());
            }
        };
        // ---- what it goes through
        let alone = on == "wall";
        let mut cuts: Vec<String> = Vec::new();
        let mut box_of = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        let f = super::ifc_bar_region::Frame { o: mul(n, h), u: cross(UP, n), v: UP, n };
        for part in plan.parts.iter().filter(|x| x.stage == stage && (!alone || x.cast == i)) {
            let c = plan.casts[part.cast].0;
            let (a, b) = c.span(n);
            if h < a + 1e-4 || h > b - 1e-4 {
                continue;
            }
            let g = guid(r.m, r.schema, c.id).unwrap_or_default();
            if !cuts.contains(&g) {
                cuts.push(g);
            }
            let (lo, hi) = part.planes.iter().fold((f64::NEG_INFINITY, f64::INFINITY), |s, (n, h)| if n[2] > 0.5 { (s.0, s.1.min(*h)) } else if n[2] < -0.5 { (s.0.max(-*h), s.1) } else { s });
            for q in super::ifc_skin::cut(&c.solid.tris, &f, 0.0).iter().flatten() {
                let (x, z) = (q.x as f64 / FINE, (q.y as f64 / FINE).clamp(lo, hi));
                box_of = [box_of[0].min(x), box_of[1].min(z), box_of[2].max(x), box_of[3].max(z)];
            }
        }
        if cuts.is_empty() || box_of[2] - box_of[0] < 0.01 {
            return Err(Why::Off.refusal().into());
        }
        (n, h, level, asked, why, box_of, cuts, alone, r.storey(target).and_then(|s| guid(m, schema, s)), !flag("other_first"))
    };
    // ---- how it is written
    let number = joints(m, schema).iter().filter_map(|j| j.name.rsplit(' ').next().and_then(|x| x.parse::<usize>().ok())).max().unwrap_or(0) + 1;
    let name = p.get("name").and_then(J::as_str).map(str::trim).filter(|s| !s.is_empty() && s.chars().count() <= 100).map_or_else(|| format!("Construction joint {number}"), |s| s.to_string());
    let s = site(m, schema, &storey.as_ref().map_or(json!({}), |g| json!({"storey": g})), "storey", false)?;
    // it stands out a little on all sides, so that it is seen
    let out = 0.08;
    let (wide, high) = (box_of[2] - box_of[0] + 2.0 * out, box_of[3] - box_of[1] + 2.0 * out);
    let u = cross(UP, n);
    let o = [0, 1, 2].map(|k| n[k] * h + u[k] * (box_of[0] + box_of[2]) / 2.0 + UP[k] * (box_of[1] - out));
    let mut ops = Vec::new();
    let pl = placement(&mut ops, &s, o, u, UP, s.placement)?;
    ops.push(AuthorOp::Product {
        type_name: JOINT_CLASS.into(),
        container: Some(s.container),
        attributes: named(&[("Name", IV::Text(name.as_str().into())), ("ObjectType", IV::Text(JOINT_TYPE.into()))]),
        placement: Some(authoring_handle(pl)),
        type_object: None,
        owner_history: s.owner,
    });
    let prod = ops.len() - 1;
    let profile = rect_profile(&mut ops, s.len(wide), s.len(0.004), 0.0, 0.0);
    let solid = extrude(&mut ops, profile, s.len(high));
    body(&mut ops, &s, solid, prod);
    super::ifc_author::coloured(&mut ops, schema, solid, "Construction joint", [0.85, 0.1, 0.1], 0.25);
    let made = run_batch(m, schema, &ops, prod)?.product;
    let g = guid(m, schema, made).unwrap_or_default();
    let one = |name: &str, v: String| (made, JOINT_SET.to_string(), name.to_string(), json!(v), Some("IFCTEXT"));
    let props = vec![
        one("First", if first { "low" } else { "high" }.into()),
        one("Of", guid(m, schema, target).unwrap_or_default()),
        one("Level", format!("{:.3}", level - o[2])),
        one("Parts", if alone { "element" } else { "stage" }.into()),
        one("Cuts", cuts.join(" ")),
    ];
    write_props(m, schema, props, t)?;
    t.created.push(g.clone());
    let moved = h - asked;
    let mut told = json!({"guid": g, "name": name, "at": [r3(n[0] * h + u[0] * (box_of[0] + box_of[2]) / 2.0), r3(n[1] * h + u[1] * (box_of[0] + box_of[2]) / 2.0)], "normal": [n[0], n[1]], "long": r3(box_of[2] - box_of[0]), "cuts": cuts.len()});
    if moved.abs() > 0.0005 {
        told["moved"] = json!(r3(moved.abs()));
        if let Some(w) = why {
            let (reason, details) = w.told();
            told["why"] = json!({"reason": reason, "details": details});
        }
    }
    t.info.insert("guid".into(), json!(g));
    t.info.insert("joint".into(), told);
    Ok(())
}
