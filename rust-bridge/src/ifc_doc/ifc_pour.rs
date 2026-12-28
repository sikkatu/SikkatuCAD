// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `pours {waste?}`: what is poured at one go, in which order, and how much concrete each time.
//!
//! A house of concrete is poured in stages, and the joints between them are where the code has them: the piles, the
//! foundations, then for each storey its columns and walls up to the lower face of what lies on them, and the floor (SP 70, 5.3.12).
//! A joint that somebody has set (`ifc_joint.rs`) parts a stage once more. Bodies are drawn through one another; every cubic metre
//! belongs to one pour, for the surface of each body is that of its own concrete ([`super::ifc_skin`]) and planes part it.
//!
//! Nothing of this stands in the model but the joints: the pours are found each time from what there is.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use ifc::EntityId;
use serde_json::{json, Value as J};

use super::ifc_bar_lie::{Cast, Lying};
use super::ifc_bar_region::Frame;
use super::ifc_drawings::{cut_at, BASE, CUT, OVER, STANDS};
use super::ifc_edit::guid;
use super::ifc_formwork::{between, boarded, has_concrete, measured};
use super::ifc_joint::{joints, Joint};
use super::ifc_report::r3;
use super::ifc_skin::{area, cut, neighbours, own, volume, Flat, FINE, IP};
use super::ifc_takeoff::Reader;
use super::*;
use crate::refusal::Refusal;
use crate::solids::{add, cross, dot, len, mul, sub, P};

const UP: P = [0.0, 0.0, 1.0];

/// What is poured one after the other, from the ground up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Stage {
    Piles,
    Base,
    /// What stands on a floor, and what lies on that.
    Posts(usize),
    Floor(usize),
}

impl Stage {
    fn place(self) -> usize {
        match self { Stage::Piles => 0, Stage::Base => 1, Stage::Posts(n) => 2 + 2 * n, Stage::Floor(n) => 3 + 2 * n }
    }
}

impl PartialOrd for Stage {
    fn partial_cmp(&self, o: &Stage) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Stage {
    fn cmp(&self, o: &Stage) -> std::cmp::Ordering {
        self.place().cmp(&o.place())
    }
}

/// The floors of a house, and up to where what stands on each of them is cast with it.
pub(super) struct Stages {
    pub floors: Vec<f64>,
    tops: Vec<f64>,
}

impl Stages {
    /// `storeys`: the heights of the storeys of the model.
    pub fn of(storeys: Vec<f64>, casts: &[(&Cast, &'static str)]) -> Stages {
        let mut floors = storeys;
        floors.sort_by(f64::total_cmp);
        floors.dedup_by(|a, b| *a - *b < 0.5);
        let posts: Vec<&Cast> = casts.iter().filter(|c| STANDS.contains(&c.1)).map(|c| c.0).collect();
        // a slab that something stands on is a floor, though the model has no storey there
        for (c, _) in casts.iter().filter(|c| c.1 == "slab") {
            let top = c.solid.cube.hi[2];
            let on = |p: &&Cast| p.solid.cube.lo[2] < top + 0.05 && p.solid.cube.hi[2] > top + CUT && p.solid.cube.meets(&c.solid.cube.grown(0.05));
            if !floors.iter().any(|f| (f - top).abs() < OVER) && posts.iter().any(on) {
                floors.push(top);
            }
        }
        floors.sort_by(f64::total_cmp);
        // one that no storey has gets a floor of its own
        let mut low = posts.clone();
        low.sort_by(|a, b| a.solid.cube.lo[2].total_cmp(&b.solid.cube.lo[2]));
        for c in low {
            if !floors.iter().any(|f| cut_at(c, *f, floors.iter().copied().filter(|o| *o > *f).fold(f64::INFINITY, f64::min)).is_some()) {
                floors.push(c.solid.cube.lo[2]);
            }
        }
        if floors.is_empty() {
            floors.push(casts.iter().map(|c| c.0.solid.cube.lo[2]).fold(f64::INFINITY, f64::min));
        }
        floors.sort_by(f64::total_cmp);
        // a storey on which nothing stands and over which nothing lies is none here
        let all = Stages { tops: Vec::new(), floors: floors.clone() };
        let lies: BTreeSet<usize> = casts.iter().filter(|c| !STANDS.contains(&c.1) && !BASE.contains(&c.1)).map(|c| all.storey(c.0.solid.cube.hi[2])).collect();
        let next = |n: usize| all.floors.get(n + 1).copied().unwrap_or(f64::INFINITY);
        let kept: Vec<f64> = (0..floors.len()).filter(|n| lies.contains(n) || posts.iter().any(|c| cut_at(c, floors[*n], next(*n)).is_some())).map(|n| floors[n]).collect();
        let floors = if kept.is_empty() { floors } else { kept };
        let mut s = Stages { tops: vec![f64::NEG_INFINITY; floors.len()], floors };
        for (c, _) in casts.iter().filter(|c| !STANDS.contains(&c.1) && !BASE.contains(&c.1)) {
            let hi = c.solid.cube.hi[2];
            let n = s.storey(hi);
            s.tops[n] = s.tops[n].max(hi);
        }
        let last = s.floors.len() - 1;
        for n in 0..=last {
            if n == last {
                s.tops[n] = f64::INFINITY;
            } else if s.tops[n] == f64::NEG_INFINITY {
                s.tops[n] = s.floors[n + 1];
            }
            if n > 0 {
                s.tops[n] = s.tops[n].max(s.tops[n - 1]);
            }
        }
        s
    }

    /// The storey over which something lies whose highest place is `hi`.
    pub fn storey(&self, hi: f64) -> usize {
        (1..self.floors.len()).rev().find(|n| hi > self.floors[*n] + OVER).unwrap_or(0)
    }

    /// From where to where what stands on a floor is cast with it.
    pub fn band(&self, n: usize) -> (f64, f64) {
        (if n == 0 { f64::NEG_INFINITY } else { self.tops[n - 1] }, self.tops[n])
    }

    /// The stages that a body is poured in, each with its heights.
    fn parts(&self, c: &Cast, kind: &str) -> Vec<(Stage, f64, f64)> {
        let whole = (f64::NEG_INFINITY, f64::INFINITY);
        if kind == "pile" {
            return vec![(Stage::Piles, whole.0, whole.1)];
        }
        if BASE.contains(&kind) {
            return vec![(Stage::Base, whole.0, whole.1)];
        }
        let (lo, hi) = (c.solid.cube.lo[2], c.solid.cube.hi[2]);
        if !STANDS.contains(&kind) {
            return vec![(Stage::Floor(self.storey(hi)), whole.0, whole.1)];
        }
        let all = (0..self.floors.len()).map(|n| (n, self.band(n))).filter(|(_, b)| hi.min(b.1) - lo.max(b.0) > 1e-6);
        all.map(|(n, b)| (Stage::Posts(n), b.0, b.1)).collect()
    }
}

/// A piece of a body that is poured at one go.
pub(super) struct Part {
    pub cast: usize,
    pub stage: Stage,
    /// The planes that part it from the rest of its body: it is where their ways look away from.
    pub planes: Vec<(P, f64)>,
    /// The joints among them, and whether it is on the side that is poured first.
    joints: Vec<(usize, bool)>,
}

pub(super) struct Pour {
    pub stage: Stage,
    pub parts: Vec<usize>,
}

/// The pours of a model.
pub(super) struct Plan<'a> {
    pub casts: Vec<(&'a Cast, &'static str)>,
    pub skins: Vec<Vec<Flat>>,
    pub stages: Stages,
    pub joints: Vec<Joint>,
    /// The stage that each joint parts; nothing for one whose element is gone.
    pub of: Vec<Option<Stage>>,
    pub parts: Vec<Part>,
    pub pours: Vec<Pour>,
    /// The joints that part nothing: what is on both sides hangs together elsewhere.
    pub idle: BTreeSet<usize>,
}

fn root(of: &mut [usize], i: usize) -> usize {
    let mut at = i;
    while of[at] != at {
        of[at] = of[of[at]];
        at = of[at];
    }
    at
}

impl<'a> Plan<'a> {
    /// `casts`: the bodies of concrete; `storeys`: the heights of the storeys.
    pub fn of(r: &Reader, casts: Vec<(&'a Cast, &'static str)>, storeys: Vec<f64>) -> Plan<'a> {
        let casts: Vec<(&Cast, &'static str)> = casts.into_iter().filter(|c| !super::ifc_concrete::precast(r.m, r.schema, c.0.id)).collect();
        let near = neighbours(&casts, 0.01);
        let skins: Vec<Vec<Flat>> = (0..casts.len()).map(|i| own(i, &casts, &near)).collect();
        let stages = Stages::of(storeys, &casts);
        let joints = joints(r.m, r.schema);
        let at: HashMap<String, usize> = casts.iter().enumerate().filter_map(|(i, c)| Some((guid(r.m, r.schema, c.0.id)?, i))).collect();
        // the stage of a joint is that of the element it was set in
        let of: Vec<Option<Stage>> = joints.iter().map(|j| {
            let i = *at.get(&j.of)?;
            let parts = stages.parts(casts[i].0, casts[i].1);
            parts.iter().find(|p| j.level > p.1 && j.level <= p.2).or(parts.first()).map(|p| p.0)
        }).collect();
        // ---- the pieces of every body
        let mut parts: Vec<Part> = Vec::new();
        for (i, (c, kind)) in casts.iter().enumerate() {
            for (stage, lo, hi) in stages.parts(c, kind) {
                let mut mine = vec![Part { cast: i, stage, planes: between(lo, hi), joints: Vec::new() }];
                for (k, j) in joints.iter().enumerate().filter(|(k, j)| of[*k] == Some(stage) && (!j.alone || at.get(&j.of) == Some(&i))) {
                    let (a, b) = c.span(j.n);
                    if j.h < a + 1e-4 || j.h > b - 1e-4 {
                        continue;
                    }
                    mine = mine.into_iter().flat_map(|p| [(j.n, j.h, j.low), (mul(j.n, -1.0), -j.h, !j.low)].map(|(n, h, first)| {
                        let mut q = Part { cast: i, stage, planes: p.planes.clone(), joints: p.joints.clone() };
                        q.planes.push((n, h));
                        q.joints.push((k, first));
                        q
                    })).collect();
                }
                if mine.len() > 1 || stages.parts(c, kind).len() > 1 {
                    mine.retain(|p| within(&skins[i], &p.planes).iter().any(|f| f.area() > 1e-6));
                }
                parts.extend(mine);
            }
        }
        // ---- what hangs together
        let mut hang: Vec<usize> = (0..parts.len()).collect();
        let parted: BTreeSet<Stage> = of.iter().flatten().copied().collect();
        let mut by: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        parts.iter().enumerate().for_each(|(k, p)| by.entry(p.cast).or_default().push(k));
        for (i, skin) in skins.iter().enumerate() {
            for f in skin.iter().filter(|f| f.of.is_some()) {
                let Some(j) = f.of else { continue };
                for a in by.get(&i).into_iter().flatten().filter(|a| parted.contains(&parts[**a].stage)) {
                    for b in by.get(&j).into_iter().flatten().filter(|b| parts[**b].stage == parts[*a].stage) {
                        let (x, y) = (root(&mut hang, *a), root(&mut hang, *b));
                        if x == y {
                            continue;
                        }
                        let planes: Vec<(P, f64)> = parts[*a].planes.iter().chain(&parts[*b].planes).copied().collect();
                        if f.within(&planes).is_some_and(|f| f.area() > 1e-5) {
                            hang[x] = y;
                        }
                    }
                }
            }
        }
        // ---- the pours of each stage, those first that a joint has first
        let mut pours: Vec<Pour> = Vec::new();
        let mut idle: BTreeSet<usize> = BTreeSet::new();
        let all: BTreeSet<Stage> = parts.iter().map(|p| p.stage).collect();
        for stage in all {
            let mine: Vec<usize> = (0..parts.len()).filter(|k| parts[*k].stage == stage).collect();
            let mut heaps: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for k in &mine {
                let r = root(&mut hang, *k);
                heaps.entry(r).or_default().push(*k);
            }
            let side = |h: &Vec<usize>, j: usize| h.iter().flat_map(|k| &parts[*k].joints).find(|x| x.0 == j).map(|x| x.1);
            // what does not hang together is poured at one go all the same when no joint is between
            let here: Vec<usize> = (0..joints.len()).filter(|j| of[*j] == Some(stage)).collect();
            let place = |h: &Vec<usize>, j: usize| side(h, j).or_else(|| (!joints[j].alone).then(|| { let (a, b) = casts[parts[h[0]].cast].0.span(joints[j].n); ((a + b) / 2.0 < joints[j].h) == joints[j].low }));
            let mut cut: Vec<Vec<usize>> = Vec::new();
            let mut whole: Vec<Vec<usize>> = Vec::new();
            for h in heaps.into_values() {
                let places: Vec<Option<bool>> = here.iter().map(|j| place(&h, *j)).collect();
                if places.iter().all(Option::is_none) {
                    whole.push(h);
                    continue;
                }
                let with = cut.iter_mut().find(|o| {
                    let other: Vec<Option<bool>> = here.iter().map(|j| place(o, *j)).collect();
                    let pairs = || places.iter().zip(&other);
                    pairs().all(|(a, b)| a.is_none() || b.is_none() || a == b) && pairs().any(|(a, b)| a.is_some() && a == b)
                });
                match with {
                    Some(o) => o.extend(h),
                    None => cut.push(h),
                }
            }
            for (j, _) in of.iter().enumerate().filter(|x| *x.1 == Some(stage)) {
                if cut.iter().any(|h| { let s: BTreeSet<bool> = h.iter().flat_map(|k| &parts[*k].joints).filter(|x| x.0 == j).map(|x| x.1).collect(); s.len() > 1 }) {
                    idle.insert(j);
                }
            }
            let middle = |h: &Vec<usize>| { let c = h.iter().map(|k| parts[*k].cast).min().unwrap_or(0); let m = casts[c].0.solid.cube.middle(); (m[0] + m[1], c) };
            cut.sort_by(|a, b| { let (a, b) = (middle(a), middle(b)); a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)) });
            let mut order: Vec<Vec<usize>> = Vec::new();
            while !cut.is_empty() {
                // one that is not after any that is left; joints that go round in a ring leave none
                let free = |h: &Vec<usize>| (0..joints.len()).all(|j| side(h, j) != Some(false) || !cut.iter().any(|o| !std::ptr::eq(o, h) && side(o, j) == Some(true)));
                let k = cut.iter().position(free).unwrap_or(0);
                order.push(cut.remove(k));
            }
            // what no joint is near to is poured with the first of them
            let rest: Vec<usize> = whole.into_iter().flatten().collect();
            match order.first_mut() {
                Some(first) => first.extend(rest),
                None => order.push(rest),
            }
            pours.extend(order.into_iter().map(|parts| Pour { stage, parts }));
        }
        Plan { casts, skins, stages, joints, of, parts, pours, idle }
    }

    /// The pour that a point of a body belongs to.
    pub fn at(&self, cast: usize, p: P) -> Option<usize> {
        let part = self.parts.iter().position(|x| x.cast == cast && x.planes.iter().all(|(n, h)| dot(p, *n) <= h + 1e-9))?;
        self.pours.iter().position(|x| x.parts.contains(&part))
    }

    /// The concrete of a piece, cubic metres.
    pub fn concrete(&self, p: &Part) -> f64 {
        let up: Vec<(P, f64)> = p.planes.iter().filter(|x| x.0[2].abs() < 0.5).copied().collect();
        let skin = within(&self.skins[p.cast], &up);
        let of = |z: f64| if z.is_finite() { volume(&skin, Some((UP, z))) } else if z > 0.0 { volume(&skin, None) } else { 0.0 };
        let (hi, lo) = p.planes.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |s, (n, h)| if n[2] > 0.5 { (s.0.min(*h), s.1) } else if n[2] < -0.5 { (s.0, s.1.max(-*h)) } else { s });
        (of(hi) - of(lo)).max(0.0)
    }

    /// What a joint goes through, in its own plane: outlines and holes, side by side.
    fn face(&self, j: usize) -> Vec<Vec<IP>> {
        let f = self.joints[j].frame();
        let mut runs: Vec<Vec<IP>> = Vec::new();
        for i in self.cut_by(j) {
            let planes: Vec<(P, f64)> = self.parts.iter().find(|p| p.cast == i && Some(p.stage) == self.of[j]).map(|p| p.planes.iter().filter(|x| x.0[2].abs() > 0.5).copied().collect()).unwrap_or_default();
            let whole = Flat { f, shapes: vec![cut(&self.casts[i].0.solid.tris, &f, 0.0)], of: None };
            runs.extend(whole.within(&planes).into_iter().flat_map(|f| f.shapes.into_iter().flatten()));
        }
        runs
    }

    /// The concrete that a joint goes through, square metres: the stop end of its formwork.
    pub fn stop_end(&self, j: usize) -> f64 {
        area(&super::ifc_formwork::union(&self.face(j)))
    }

    /// The ends of a joint on the plan.
    pub fn line(&self, j: usize) -> Option<[P; 2]> {
        let f = self.joints[j].frame();
        let (a, b) = self.face(j).iter().flatten().map(|p| p.x as f64 / FINE).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)));
        (a < b).then(|| [a, b].map(|x| add(f.o, mul(f.u, x))))
    }

    /// Whether a pour is on a side of a joint: the one that is first, or the other.
    pub fn on(&self, pour: usize, j: usize, first: bool) -> bool {
        self.pours[pour].parts.iter().any(|i| self.parts[*i].joints.contains(&(j, first)))
    }

    /// The pours that a pour comes after: those on the other side of one of its joints, and not across a corner.
    pub fn after(&self, pour: usize) -> BTreeSet<usize> {
        let apart = |n: usize, j: usize| [true, false].iter().any(|s| self.on(pour, j, *s) && !self.on(pour, j, !*s) && self.on(n, j, !*s) && !self.on(n, j, *s));
        (0..self.joints.len()).filter(|j| self.on(pour, *j, false)).flat_map(|j| (0..self.pours.len()).filter(|n| *n != pour && self.on(*n, j, true) && !(0..self.joints.len()).any(|o| o != j && apart(*n, o))).collect::<Vec<_>>()).collect()
    }

    /// The stop ends of a pour, square metres: what of the joints it is first at closes it.
    pub fn stop_ends(&self, pour: usize) -> f64 {
        let parts = || self.pours[pour].parts.iter().map(|i| &self.parts[*i]);
        (0..self.joints.len()).filter(|j| self.on(pour, *j, true)).map(|j| {
            let joint = &self.joints[j];
            let f = joint.frame();
            let mut runs: Vec<Vec<IP>> = Vec::new();
            for p in parts().filter(|p| p.joints.contains(&(j, true))) {
                let planes: Vec<(P, f64)> = p.planes.iter().filter(|(n, _)| dot(*n, joint.n).abs() < 1.0 - 1e-9).copied().collect();
                let whole = Flat { f, shapes: vec![cut(&self.casts[p.cast].0.solid.tris, &f, 0.0)], of: None };
                runs.extend(whole.within(&planes).into_iter().flat_map(|f| f.shapes.into_iter().flatten()));
            }
            area(&super::ifc_formwork::union(&runs))
        }).sum()
    }

    /// Where on the plan a pour can have its name: places in it, those near to its middle first.
    pub fn places(&self, pour: usize) -> Vec<P> {
        let parts: Vec<&Part> = self.pours[pour].parts.iter().map(|i| &self.parts[*i]).collect();
        let boxes: Vec<(P, P)> = parts.iter().map(|p| { let c = &self.casts[p.cast].0.solid.cube; (c.lo, c.hi) }).collect();
        let lo = |k: usize| boxes.iter().map(|b| b.0[k]).fold(f64::INFINITY, f64::min);
        let hi = |k: usize| boxes.iter().map(|b| b.1[k]).fold(f64::NEG_INFINITY, f64::max);
        let (a, b) = ([lo(0), lo(1)], [hi(0), hi(1)]);
        let grid = (0..400).map(|i| [a[0] + (b[0] - a[0]) * ((i % 20) as f64 + 0.5) / 20.0, a[1] + (b[1] - a[1]) * ((i / 20) as f64 + 0.5) / 20.0, 0.0]);
        let middles = boxes.iter().map(|b| [(b.0[0] + b.1[0]) / 2.0, (b.0[1] + b.1[1]) / 2.0, 0.0]);
        let here = |p: &P| parts.iter().zip(&boxes).any(|(x, b)| (0..2).all(|k| p[k] > b.0[k] && p[k] < b.1[k]) && x.planes.iter().all(|(n, h)| n[2].abs() > 0.5 || dot(*p, *n) <= *h));
        let mut all: Vec<P> = grid.filter(here).collect();
        if all.is_empty() {
            all = middles.filter(here).collect();
        }
        let n = all.len() as f64;
        let mid = [all.iter().map(|p| p[0]).sum::<f64>() / n, all.iter().map(|p| p[1]).sum::<f64>() / n, 0.0];
        all.sort_by(|a, b| len(sub(*a, mid)).total_cmp(&len(sub(*b, mid))));
        all
    }

    /// The bodies that a joint goes through.
    pub fn cut_by(&self, j: usize) -> BTreeSet<usize> {
        self.parts.iter().filter(|p| p.joints.iter().any(|x| x.0 == j)).map(|p| p.cast).collect()
    }
}

/// What of a surface is on one side of some planes.
fn within(skin: &[Flat], planes: &[(P, f64)]) -> Vec<Flat> {
    skin.iter().filter_map(|f| f.within(planes)).collect()
}

impl Joint {
    /// The plane of a joint: along it, up it, and the way across it.
    pub fn frame(&self) -> Frame {
        Frame { o: mul(self.n, self.h), u: cross(UP, self.n), v: UP, n: self.n }
    }
}

/// The heights of the storeys, metres.
pub(super) fn storeys(r: &Reader) -> Vec<f64> {
    super::ifc_penetration::ids_of(r.m, r.schema, "IfcBuildingStorey").into_iter().filter_map(|s| Some(ifc::product_world_transform(r.m, &r.units, s).ok()?.origin[2])).collect()
}

// --------------------------------------------------------------- for other programs

const POUR_TYPE: &str = "CONCRETE_POUR";
const POUR_SET: &str = "SKT_Pour";

/// The groups that stand for pours, by their numbers, each with its elements.
fn groups(m: &Model, schema: &Schema) -> Vec<(EntityId, String, BTreeSet<EntityId>)> {
    let mut out: Vec<(EntityId, String, BTreeSet<EntityId>)> = super::ifc_penetration::ids_of(m, schema, "IfcGroup").into_iter().filter(|g| super::ifc_mep::attr(m, schema, *g, "ObjectType").and_then(|v| v.as_text()) == Some(POUR_TYPE)).map(|g| {
        let rels = super::ifc_edit::relations_of(m, schema, g, "IfcRelAssignsToGroup", "RelatingGroup").unwrap_or_default();
        let on = rels.into_iter().filter_map(|r| super::ifc_mep::attr(m, schema, r, "RelatedObjects")).flat_map(|v| v.as_list().map(|l| l.iter().filter_map(|x| x.as_ref_id()).collect::<Vec<_>>()).unwrap_or_default()).collect();
        (g, super::ifc_penetration::prop_text(m, schema, g, POUR_SET, "ConcreteM3").unwrap_or_default(), on)
    }).collect();
    out.sort_by_key(|g| g.0);
    out
}

/// What the groups say of a plan: the text of the concrete, and the elements, pour by pour.
fn grouped(plan: &Plan) -> Vec<(String, BTreeSet<EntityId>)> {
    plan.pours.iter().map(|p| (format!("{:.3}", p.parts.iter().map(|i| plan.concrete(&plan.parts[*i])).sum::<f64>()), p.parts.iter().map(|i| plan.casts[plan.parts[*i].cast].0.id).collect())).collect()
}

/// `write_pours`: the pours as groups of elements, which every program shows: IFC has nothing of its own for them. Those that were
/// written before go. An element that a joint goes through is in both groups, and the set of each says how much is poured.
pub(super) fn write_pours(m: &mut Model, schema: &'static Schema, t: &mut super::ifc_edit::Touched) -> Result<(), ApiErr> {
    use super::ifc_author::named;
    use super::ifc_edit::IV;
    use ifc::AuthorOp;
    let told: Vec<(String, String, String, Vec<EntityId>, String)> = {
        let r = Reader::new(m, schema, false)?;
        let casts = super::ifc_joint::concrete(&r);
        let plan = Plan::of(&r, super::ifc_drawings::concrete_among(&r, &casts, &super::ifc_joint::hosts(&r)), storeys(&r));
        let named: Vec<(f64, String)> = super::ifc_penetration::ids_of(m, schema, "IfcBuildingStorey").into_iter().filter_map(|s| Some((ifc::product_world_transform(m, &r.units, s).ok()?.origin[2], super::ifc_mep::name_of(m, schema, s)?))).collect();
        grouped(&plan).into_iter().enumerate().map(|(k, (concrete, on))| {
            let at = |n: usize| named.iter().find(|s| (s.0 - plan.stages.floors[n]).abs() < 0.5).map_or_else(|| format!("{:+.3}", plan.stages.floors[n]), |s| s.1.clone());
            let what = match plan.pours[k].stage {
                Stage::Piles => "Piles".to_string(),
                Stage::Base => "Foundations".into(),
                Stage::Posts(n) => format!("Columns and walls of {}", at(n)),
                Stage::Floor(n) => format!("Floor over {}", at(n)),
            };
            let after: Vec<String> = plan.after(k).into_iter().map(|n| (n + 1).to_string()).collect();
            (format!("Pour {}", k + 1), what, concrete, on.into_iter().collect(), after.join(" "))
        }).collect()
    };
    if told.is_empty() {
        return Err(Refusal::new("not_supported_for_format", "pours_no_concrete", "the model has no concrete that is poured on the site").into());
    }
    let mut gone = Vec::new();
    for (g, _, _) in groups(m, schema) {
        super::ifc_edit::cascade_remove(m, schema, g, &mut gone)?;
    }
    t.deleted.extend(gone);
    // the older version of the standard wants to know who made a group
    let building = super::ifc_author::first_of(m, "IFCBUILDINGSTOREY").or_else(|| super::ifc_author::first_of(m, "IFCPROJECT"));
    let owner = building.and_then(|b| super::ifc_mep::attr(m, schema, b, "OwnerHistory")).and_then(|v| v.as_ref_id()).or_else(|| super::ifc_author::first_of(m, "IFCOWNERHISTORY"));
    let mut ops = Vec::new();
    for (name, what, _, on, _) in &told {
        let with = |mut a: Vec<(String, IV)>| { a.extend(owner.map(|o| ("OwnerHistory".to_string(), IV::Ref(o)))); a };
        ops.push(AuthorOp::Create { type_name: "IfcGroup".into(), attributes: with(named(&[("Name", IV::Text(name.as_str().into())), ("Description", IV::Text(what.as_str().into())), ("ObjectType", IV::Text(POUR_TYPE.into()))])) });
        let g = ops.len() - 1;
        ops.push(AuthorOp::Create { type_name: "IfcRelAssignsToGroup".into(), attributes: with(named(&[("RelatedObjects", IV::List(on.iter().map(|i| IV::Ref(*i)).collect())), ("RelatingGroup", IV::Ref(ifc::authoring_handle(g)))])) });
    }
    let ids = super::ifc_mep::batch(m, schema, &ops)?;
    let mut props = Vec::new();
    for (k, (_, _, concrete, _, after)) in told.iter().enumerate() {
        let g = super::ifc_mep::made(&ids, 2 * k)?;
        t.created.extend(guid(m, schema, g));
        let mut one = |name: &str, v: J, ty| props.push((g, POUR_SET.to_string(), name.to_string(), v, Some(ty)));
        one("Number", json!(k + 1), "IFCINTEGER");
        one("ConcreteM3", json!(concrete), "IFCTEXT");
        if !after.is_empty() {
            one("After", json!(after), "IFCTEXT");
        }
    }
    super::ifc_mep::write_props(m, schema, props, t)?;
    t.info.insert("pours".into(), json!(told.len()));
    Ok(())
}

/// What the bars say of the pours.
#[derive(Default)]
struct Steel {
    /// The number of bars and their mass, for each pour they lie in first.
    of: BTreeMap<usize, (usize, f64)>,
    /// For each joint how many bars go through it, and how far the longest of them stands out of what is poured first.
    out: BTreeMap<usize, (usize, f64)>,
}

impl IfcDoc {
    /// The heights of the storeys, metres.
    pub(super) fn storeys(&self, r: &Reader) -> Vec<f64> {
        storeys(r)
    }

    fn steel_of(&self, plan: &Plan, lying: &Lying) -> Steel {
        let mut out = Steel::default();
        let at: HashMap<EntityId, usize> = plan.casts.iter().enumerate().map(|(i, c)| (c.0.id, i)).collect();
        let cuts: Vec<BTreeSet<usize>> = (0..plan.joints.len()).map(|j| plan.cut_by(j)).collect();
        for rod in &lying.rods {
            let first = rod.host.and_then(|h| lying.cast.get(&h).copied());
            let in_what = |p: P| lying.within(p, first).and_then(|i| at.get(&lying.casts[i].id).copied());
            let pours: BTreeSet<usize> = rod.walk(0.25, 0.01).into_iter().filter_map(|(p, _)| plan.at(in_what(p)?, p)).collect();
            if let (Some(k), Some(p)) = (pours.first(), lying.steel.at.get(&rod.id).map(|p| &lying.steel.positions[*p])) {
                let e = out.of.entry(*k).or_default();
                *e = (e.0 + 1, e.1 + p.mass() / p.count.max(1) as f64);
            }
            for (j, joint) in plan.joints.iter().enumerate().filter(|(j, _)| plan.of[*j].is_some()) {
                let far = |p: P| dot(p, joint.n) - joint.h;
                let hit = rod.points.windows(2).find_map(|w| { let (a, b) = (far(w[0]), far(w[1])); ((a > 0.0) != (b > 0.0)).then(|| add(w[0], mul(sub(w[1], w[0]), a / (a - b)))) });
                if !hit.is_some_and(|p| in_what(p).is_some_and(|i| cuts[j].contains(&i))) {
                    continue;
                }
                // how much of it is on the side that is poured first, and on the other
                let (mut inside, mut beyond) = (0.0, 0.0);
                for w in rod.points.windows(2) {
                    let (a, b, l) = (far(w[0]), far(w[1]), len(sub(w[1], w[0])));
                    let up = if (a > 0.0) == (b > 0.0) { if a > 0.0 { l } else { 0.0 } } else { l * a.max(b) / (a - b).abs() };
                    let (other, own) = if joint.low { (up, l - up) } else { (l - up, up) };
                    (inside, beyond) = (inside + own, beyond + other);
                }
                // one that begins at the joint does not go through it
                if inside.min(beyond) > 0.05 {
                    let e = out.out.entry(j).or_default();
                    *e = (e.0 + 1, e.1.max(beyond));
                }
            }
        }
        out
    }

    /// The pours as the rows of a legend, by their numbers, and the row of every element: one that is poured in two goes has a row
    /// with both numbers. The joints are the last row.
    pub(super) fn look_pours(&self) -> Result<(Vec<String>, Vec<Option<usize>>), ApiErr> {
        let r = Reader::new(&self.model, self.schema, false)?;
        if !has_concrete(&r) {
            return Ok((Vec::new(), vec![None; self.render_scene().infos.len()]));
        }
        let casts = super::ifc_joint::concrete(&r);
        let plan = Plan::of(&r, super::ifc_drawings::concrete_among(&r, &casts, &super::ifc_joint::hosts(&r)), storeys(&r));
        let mut of: HashMap<EntityId, BTreeSet<usize>> = HashMap::new();
        for (k, p) in plan.pours.iter().enumerate() {
            for part in &p.parts {
                of.entry(plan.casts[plan.parts[*part].cast].0.id).or_default().insert(k + 1);
            }
        }
        let rows: BTreeSet<Vec<usize>> = of.values().map(|s| s.iter().copied().collect()).collect();
        let rows: Vec<Vec<usize>> = rows.into_iter().collect();
        let mut labels: Vec<String> = rows.iter().map(|r| r.iter().map(usize::to_string).collect::<Vec<_>>().join(" + ")).collect();
        if !plan.joints.is_empty() {
            labels.push("joint".into());
        }
        let last = labels.len().saturating_sub(1);
        let of = self.render_scene().infos.iter().map(|i| {
            let id = EntityId(i.entity);
            of.get(&id).and_then(|s| { let s: Vec<usize> = s.iter().copied().collect(); rows.iter().position(|r| *r == s) }).or_else(|| plan.joints.iter().any(|j| j.id == id).then_some(last))
        }).collect();
        Ok((labels, of))
    }

    pub(crate) fn op_pours(&self, v: &J) -> Result<J, ApiErr> {
        let (m, schema) = (&self.model, self.schema);
        let waste = match v.get("waste") {
            None | Some(J::Null) => 0.0,
            Some(x) => x.as_f64().filter(|x| (0.0..=100.0).contains(x)).ok_or_else(|| ApiErr::from(Refusal::bad("param_bad_value", format!("\"waste\": {x} is not a percent from 0 to 100")).param("waste")))?,
        };
        let r = Reader::new(m, schema, false)?;
        if !has_concrete(&r) {
            return Ok(json!({"written": null, "count": 0, "concrete": 0.0, "order": 0.0, "waste": waste, "pours": [], "joints": []}));
        }
        let lying = Lying::read(self, &r)?;
        let casts = self.concrete_of(&r, &lying);
        let unsaid = super::ifc_drawings::of_nothing(&r, &lying.casts, &casts);
        let plan = Plan::of(&r, casts, self.storeys(&r));
        let steel = self.steel_of(&plan, &lying);
        let faces: Vec<_> = (0..plan.casts.len()).map(|i| boarded(i, &plan.casts)).collect();
        let ends: Vec<f64> = (0..plan.joints.len()).map(|j| if plan.of[j].is_some() { plan.stop_end(j) } else { 0.0 }).collect();
        let storeys: Vec<(f64, Option<String>)> = super::ifc_penetration::ids_of(m, schema, "IfcBuildingStorey").into_iter().filter_map(|s| Some((ifc::product_world_transform(m, &r.units, s).ok()?.origin[2], self.name_of(s)))).collect();
        let mut pours = Vec::new();
        let (mut all, mut order) = (0.0, 0.0);
        for (k, p) in plan.pours.iter().enumerate() {
            let mut elements: BTreeMap<usize, (f64, f64)> = BTreeMap::new();
            let (mut concrete, mut soffit, mut side) = (0.0, 0.0, 0.0);
            let mut classes: BTreeMap<String, f64> = BTreeMap::new();
            for part in p.parts.iter().map(|i| &plan.parts[*i]) {
                let c = plan.concrete(part);
                let (a, b) = measured(&faces[part.cast], &part.planes);
                (concrete, soffit, side) = (concrete + c, soffit + a, side + b);
                let e = elements.entry(part.cast).or_default();
                e.0 += c;
                let class = super::ifc_concrete::told(&r, plan.casts[part.cast].0.id)["class"].as_str().unwrap_or("").to_string();
                *classes.entry(class).or_default() += c;
            }
            for (i, e) in &mut elements {
                e.1 = volume(&plan.skins[*i], None);
            }
            // the stop ends stand where this is poured first
            let mine: Vec<usize> = (0..plan.joints.len()).filter(|j| plan.on(k, *j, true)).collect();
            let after: Vec<usize> = plan.after(k).into_iter().map(|n| n + 1).collect();
            let need = (concrete * (100.0 + waste) / 100.0 * 10.0 - 1e-6).ceil() / 10.0;
            (all, order) = (all + concrete, order + need);
            let (what, storey) = match p.stage {
                Stage::Piles => ("piles", None),
                Stage::Base => ("base", None),
                Stage::Posts(n) => ("posts", Some(n)),
                Stage::Floor(n) => ("floor", Some(n)),
            };
            let kinds: BTreeSet<&str> = elements.keys().map(|i| plan.casts[*i].1).collect();
            let (bars, mass) = steel.of.get(&k).copied().unwrap_or_default();
            let level = storey.map(|n| plan.stages.floors[n]);
            let named = level.and_then(|z| storeys.iter().find(|s| (s.0 - z).abs() < 0.5).and_then(|s| s.1.clone()));
            let list: Vec<J> = elements.iter().map(|(i, (c, whole))| {
                let mut e = json!({"guid": guid(m, schema, plan.casts[*i].0.id), "name": self.name_of(plan.casts[*i].0.id), "kind": plan.casts[*i].1, "concrete": r3(*c)});
                if whole - c > 1e-4 {
                    e["of"] = json!(r3(*whole));
                }
                e
            }).collect();
            let top = elements.keys().map(|i| plan.casts[*i].0.solid.cube.hi[2]).fold(f64::NEG_INFINITY, f64::max);
            let same: Vec<usize> = (0..plan.pours.len()).filter(|n| plan.pours[*n].stage == p.stage).collect();
            let part = (same.len() > 1).then(|| json!({"n": same.iter().position(|n| *n == k).unwrap_or(0) + 1, "of": same.len()}));
            pours.push(json!({
                "no": k + 1, "what": what, "part": part, "storey": named, "level": level.map(r3), "top": r3(if matches!(p.stage, Stage::Posts(_)) { top.min(storey.map_or(top, |n| plan.stages.band(n).1)) } else { top }),
                "kinds": kinds, "concrete": r3(concrete), "order": r3(need), "classes": classes.iter().map(|(c, x)| json!({"class": if c.is_empty() { J::Null } else { json!(c) }, "concrete": r3(*x)})).collect::<Vec<_>>(),
                "formwork": {"soffit": r3(soffit), "side": r3(side), "stop_ends": r3(plan.stop_ends(k) + 0.0)},
                "bars": bars, "steel": r3(mass), "after": after, "joints": mine.iter().map(|j| plan.joints[*j].guid.clone()).collect::<Vec<_>>(), "elements": list,
            }));
        }
        let joints: Vec<J> = plan.joints.iter().enumerate().map(|(k, j)| {
            let (n, far) = steel.out.get(&k).copied().unwrap_or_default();
            let mut o = json!({
                "guid": j.guid, "name": j.name, "of": j.of, "at": [r3(j.n[0] * j.h), r3(j.n[1] * j.h)], "normal": [j.n[0], j.n[1]], "first": if j.low { "low" } else { "high" },
                "area": r3(ends[k]), "cuts": plan.cut_by(k).iter().filter_map(|i| guid(m, schema, plan.casts[*i].0.id)).collect::<Vec<_>>(), "bars": n, "stand_out": r3(far),
            });
            if plan.of[k].is_none() {
                o["problem"] = json!("no_element");
            } else if plan.cut_by(k).is_empty() {
                o["problem"] = json!("cuts_nothing");
            } else if plan.idle.contains(&k) {
                o["problem"] = json!("parts_nothing");
            }
            o
        }).collect();
        // the groups that were written for other programs, and whether they still say the same
        let written = groups(m, schema);
        let same = written.len() == plan.pours.len() && written.iter().zip(grouped(&plan)).all(|(a, b)| a.1 == b.0 && a.2 == b.1);
        Ok(json!({"written": if written.is_empty() { J::Null } else { json!({"count": written.len(), "same": same}) }, "count": pours.len(), "concrete": r3(all), "order": r3(order), "waste": waste, "pours": pours, "joints": joints, "no_material": unsaid}))
    }
}
