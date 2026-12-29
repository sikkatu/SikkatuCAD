// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `rebar_check {norm?, stock?, environment?, codes?, storey?, guids?, limit?}`: whether the reinforcement of a model can be
//! tied together, and whether it keeps to a building code. The checks that SIKKATU makes have its names; `long`, `bend`,
//! `lap`, `opening` and `loose` are of this program.
//!
//! | code | what |
//! | --- | --- |
//! | `joint` | two bars are in one place; bars that touch are tied so and are no finding |
//! | `opening` | a bar goes through an opening, a sleeve, a pipe or a duct |
//! | `outside` | a bar, or a part of it, is out of the concrete |
//! | `long` | a bar is longer than the ones that are sold (`stock`, 11.7 m) |
//! | `bend` | a bar is bent round a smaller mandrel than it bears |
//! | `lap` | two bars overlap by too little |
//! | `reach` | the upper bars end too near to their support |
//! | `cover` | there is too little concrete over a bar |
//! | `gap`, `far` | bars are too near to one another, or too far apart |
//! | `step` | stirrups are too far apart |
//! | `least`, `thin` | too little steel; bars too thin |
//! | `short` | a bar is too short to hold |
//! | `position` | different bars have one number |
//! | `loose` | nothing says what a bar lies in, and there is no concrete round it |
//!
//! What needs a code (`gap` to `short`, `bend`, `lap`, `reach`, `cover`) is judged with `norm` only. Findings are put
//! together by where they are and what they are about: one column and one beam are one finding, however many bars meet there,
//! and it says by how much one of them has to move to be free.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f64::consts::PI;

use ifc::EntityId;
use serde_json::{json, Value as J};

use super::ifc_bar_lie::{to_triangle, Cast, Form, Grid, Lying, Pair, Rod};
use super::ifc_bar_lay::Yard;
use super::ifc_edit::guid;
use super::ifc_embed::{Amiss, Embed};
use super::ifc_mep::name_of;
use super::ifc_norm::Norm;
use super::ifc_penetration::{bodies, ids_of};
use super::ifc_position::mandrel;
use super::ifc_report::r3;
use super::ifc_takeoff::Reader;
use super::*;
use crate::refusal::Refusal;
use crate::solids::{add, cross, dot, inside, len, mul, sub, unit, Cube, Solid, P};

/// Every code, how bad it is, and the rule of the norm that it stands on.
pub(super) const CODES: &[(&str, &str, Option<&str>)] = &[
    ("joint", "error", None),
    ("opening", "error", None),
    ("outside", "error", None),
    ("embed_bar", "error", None),
    ("long", "error", None),
    ("bend", "error", Some("bend")),
    ("lap", "warning", Some("lap")),
    ("reach", "warning", Some("anchor")),
    ("cover", "warning", Some("cover")),
    ("gap", "warning", Some("gap")),
    ("far", "warning", Some("far")),
    ("step", "warning", Some("step")),
    ("least", "warning", Some("least")),
    ("thin", "warning", Some("tie")),
    ("short", "warning", Some("anchor")),
    ("position", "warning", None),
    ("embed_off", "warning", None),
    ("embed_deep", "warning", None),
    ("embed_edge", "warning", None),
    ("loose", "info", None),
];

const LIMIT: usize = 200;
/// What is under this is how a model is rounded, not how a bar lies.
const ROUND: f64 = 0.001;
/// Bars that go beside one another for no longer than this are not asked for a gap: SIKKATU has the same measure.
const BESIDE: f64 = 0.5;
/// A bar that leaves the concrete by so many diameters waits for the next one.
const STARTER: f64 = 10.0;
/// A shift is looked for in steps that somebody can build to, up to this.
const STEP: f64 = 0.005;
const REACH: f64 = 0.06;
/// Bars that a person looks at as one place.
const BLOCK: usize = 60;

/// Findings of one kind at one place.
struct Found {
    code: &'static str,
    hosts: Vec<EntityId>,
    faces: Vec<&'static str>,
    bars: BTreeSet<EntityId>,
    with: BTreeSet<EntityId>,
    /// The numbers of the bars, for a shift.
    rods: [BTreeSet<usize>; 2],
    count: usize,
    /// What there is and what is needed, in millimetres, or in per cent for `least`.
    has: f64,
    needs: f64,
    at: Option<P>,
    /// Another clause than that of the code.
    rule: Option<&'static str>,
    more: J,
}

type Key = (usize, Vec<EntityId>, Vec<&'static str>, i64);

struct Check<'a> {
    l: &'a Lying<'a>,
    r: &'a Reader<'a>,
    norm: Option<&'static Norm>,
    /// The class of the code for a steel that the code does not name.
    steels: HashMap<String, String>,
    codes: Option<HashSet<String>>,
    only: Option<HashSet<EntityId>>,
    by_host: BTreeMap<EntityId, Vec<usize>>,
    /// What is cast into the concrete, the bodies of concrete with what they are, and those beside each.
    embeds: Vec<Embed>,
    all: Vec<(&'a Cast, &'static str)>,
    near: Vec<Vec<usize>>,
    found: BTreeMap<Key, Found>,
}

fn mm(x: f64) -> f64 {
    x * 1000.0
}

fn area(d: f64) -> f64 {
    PI * d * d / 4.0
}

/// A direction and the opposite one are the same.
fn one_way(u: P) -> P {
    let lead = u.iter().find(|x| x.abs() > 1e-6).copied().unwrap_or(1.0);
    if lead < 0.0 { mul(u, -1.0) } else { u }
}

impl Check<'_> {
    fn want(&self, code: &str) -> bool {
        let rule = CODES.iter().find(|c| c.0 == code).and_then(|c| c.2);
        (rule.is_none() || self.norm.is_some()) && self.codes.as_ref().is_none_or(|c| c.contains(code))
    }

    /// Whether anything of this concrete is asked about.
    fn asked(&self, hosts: &[EntityId]) -> bool {
        self.only.as_ref().is_none_or(|o| hosts.iter().any(|h| o.contains(h)))
    }

    /// One more place of a finding. `sort` keeps findings apart that share all the rest.
    fn put(&mut self, code: &'static str, hosts: &[EntityId], faces: &[&'static str], sort: i64, has: f64, needs: f64, at: Option<P>) -> Option<&mut Found> {
        if !self.want(code) || !self.asked(hosts) {
            return None;
        }
        let order = CODES.iter().position(|c| c.0 == code)?;
        let f = self.found.entry((order, hosts.to_vec(), faces.to_vec(), sort)).or_insert_with(|| Found {
            code, hosts: hosts.to_vec(), faces: faces.to_vec(), bars: BTreeSet::new(), with: BTreeSet::new(), rods: Default::default(), count: 0, has, needs, at, rule: None, more: J::Null,
        });
        f.count += 1;
        if (has - needs).abs() > (f.has - f.needs).abs() {
            (f.has, f.needs, f.at) = (has, needs, at);
        }
        Some(f)
    }

    fn rod(&self, i: usize) -> &Rod {
        &self.l.rods[i]
    }

    fn cast(&self, id: Option<EntityId>) -> Option<(usize, &Cast)> {
        let i = *self.l.cast.get(&id?)?;
        Some((i, &self.l.casts[i]))
    }

    /// Bars that are in one another, bars that are too near, and bars that overlap too little.
    fn meet(&mut self, pairs: &BTreeMap<(u32, u32), Pair>) {
        /// Two bars that go on from one another: how long they lie together, where the middle of that is, the way.
        struct Lap {
            i: usize,
            j: usize,
            long: f64,
            at: P,
        }
        let mut laps: Vec<Lap> = Vec::new();
        for ((i, j), p) in pairs {
            let (i, j) = (*i as usize, *j as usize);
            let (a, b) = (self.rod(i), self.rod(j));
            let (hosts, faces, ids) = (self.pair_of(i, j), (a.face, b.face), (a.id, b.id));
            let mut lap = false;
            if !a.tie() && !b.tie() && dot(a.along, b.along).abs() > 0.9995 {
                let u = a.along;
                let ((a0, a1), (b0, b1)) = (a.span(u), b.span(u));
                let together = a1.min(b1) - a0.max(b0);
                let w = sub(b.from, a.from);
                let beside = len(sub(w, mul(u, dot(w, u))));
                let clear = beside - a.r - b.r;
                let d = a.d().min(b.d());
                let on = 5.0 * d;
                let goes_on = (a0 < b0 - on && a1 < b1 - on) || (b0 < a0 - on && b1 < a1 - on);
                lap = together > 0.0 && goes_on && clear <= (4.0 * d).min(0.05);
                // a bar of a slab that ends beside one of a beam does not go on in it: each belongs to a net or a cage of its own
                let kind = |r: &Rod| self.cast(r.host).map_or("", |c| c.1.kind);
                let strangers = a.host != b.host && [(a, b), (b, a)].iter().any(|(x, y)| matches!(kind(x), "slab" | "roof") && matches!(kind(y), "beam" | "member"));
                if lap && !strangers {
                    let m = (a1.min(b1) + a0.max(b0)) / 2.0;
                    laps.push(Lap { i, j, long: together, at: add(a.from, mul(u, m - dot(a.from, u))) });
                } else if !lap && together > (0.3 * a.long.min(b.long)).max(BESIDE) && a.host == b.host && a.host.is_some() && clear > 0.002 {
                    let needs = self.norm.map(|n| n.n("gap", match a.face { "upright" => "upright", "upper" => "top", _ => "bottom" })).unwrap_or(0.0).max(mm(a.d().max(b.d())));
                    if mm(clear) < needs - 1.0 {
                        if let Some(f) = self.put("gap", &hosts.0, &[faces.0], 0, mm(clear), needs, Some(p.at)) {
                            f.bars.extend([ids.0, ids.1]);
                        }
                    }
                }
            }
            // two bars in one line that lie together for a while are a lap, drawn the simple way
            let (a, b) = (self.rod(i), self.rod(j));
            let Some(short) = p.short(a, b).filter(|_| !(lap && p.apart < a.r.min(b.r))) else { continue };
            let twice = p.apart < ROUND && (a.long - b.long).abs() < ROUND && len(sub(a.middle(), b.middle())) < ROUND;
            let turned = hosts.1;
            let faces = if turned { [faces.1, faces.0] } else { [faces.0, faces.1] };
            let (x, y) = if turned { (j, i) } else { (i, j) };
            let needs = mm(p.apart + short);
            let ids = (self.rod(x).id, self.rod(y).id);
            if let Some(f) = self.put("joint", &hosts.0, &faces, twice as i64, mm(p.apart), needs, Some(p.at)) {
                f.bars.insert(ids.0);
                f.with.insert(ids.1);
                f.rods[0].insert(x);
                f.rods[1].insert(y);
                if twice {
                    f.more = json!({"twice": true});
                }
            }
        }
        let Some(n) = self.norm.filter(|_| self.want("lap")) else { return };
        for k in 0..laps.len() {
            let (lap, a, b) = (&laps[k], self.rod(laps[k].i), self.rod(laps[k].j));
            // the nearest lap of an end counts: a bar beside it that ends a little further is another one's
            let d = mm(a.d().min(b.d()));
            let upright = a.face == "upright";
            let u = a.along;
            let at = dot(lap.at, u);
            // of the bars that lie alike in this concrete, how many are joined here
            let alike = |i: usize| { let r = self.rod(i); r.face == a.face && dot(r.along, u).abs() > 0.999 };
            let hosts: BTreeSet<EntityId> = [a.host, b.host].into_iter().flatten().collect();
            let zone = n.n("lap", "zone") * lap.long / 2.0;
            let here = laps.iter().filter(|x| (alike(x.i) || alike(x.j)) && [self.rod(x.i).host, self.rod(x.j).host].iter().flatten().any(|h| hosts.contains(h)) && (dot(x.at, u) - at).abs() <= zone).count();
            let all = hosts.iter().flat_map(|h| self.by_host.get(h).into_iter().flatten()).filter(|i| alike(**i) && { let (s, e) = self.rod(**i).span(u); s < at && at < e }).count();
            let share = here as f64 / (all.saturating_sub(here)).max(here).max(1) as f64;
            let half = n.n("lap", "share");
            let much = ((share - half) / (1.0 - half)).clamp(0.0, 1.0);
            let k_lap = if upright { n.n("lap", "pressed") } else { n.n("lap", "pulled") + much * (n.n("lap", "all") - n.n("lap", "pulled")) };
            let strong = self.strengths(a).or_else(|| self.strengths(b)).map(|(rs, rbt)| n.n("lap", "least") * k_lap * n.anchor(d, rs, rbt));
            let needs = (n.n("lap", "bars") * d).max(n.n("lap", "mm")).max(strong.unwrap_or(0.0)).round();
            if mm(lap.long) < needs - 1.0 {
                let (hosts, ids, face, long, at) = (self.pair_of(lap.i, lap.j).0, [a.id, b.id], a.face, mm(lap.long), lap.at);
                if let Some(f) = self.put("lap", &hosts, &[face], 0, long, needs, Some(at)) {
                    f.bars.extend(ids);
                    f.more = json!({"share": (share * 100.0).round()});
                }
            }
        }
    }

    /// The concrete that two bars lie in, once when it is one, and whether the second bar comes first.
    fn pair_of(&self, i: usize, j: usize) -> (Vec<EntityId>, bool) {
        let (a, b) = (self.rod(i), self.rod(j));
        let rank = |h: Option<EntityId>| h.map(|h| (["slab", "roof", "beam", "member", "stair", "wall", "footing", "pile", "column"].iter().position(|k| self.cast(Some(h)).is_some_and(|c| c.1.kind == *k)).unwrap_or(9), h));
        let turned = match (rank(a.host), rank(b.host)) {
            (Some(x), Some(y)) if x != y => y < x,
            // of one body the straight bars are told before the stirrups
            _ => (a.tie(), a.face) > (b.tie(), b.face),
        };
        let mut hosts: Vec<EntityId> = if turned { [b.host, a.host] } else { [a.host, b.host] }.into_iter().flatten().collect();
        hosts.dedup();
        (hosts, turned)
    }

    /// The strength of the steel of a bar and of the concrete round it.
    fn strengths(&self, a: &Rod) -> Option<(f64, f64)> {
        let n = self.norm?;
        let steel = self.l.steel.at.get(&a.id).and_then(|p| self.l.steel.positions[*p].steel.clone())?;
        let host = a.host?;
        Some((n.rs(self.steels.get(&steel).unwrap_or(&steel))?, n.rbt_of(self.r, host)?))
    }

    /// Bars through openings and pipes.
    fn through(&mut self) {
        if !self.want("opening") {
            return;
        }
        let (m, schema) = (self.r.m, self.r.schema);
        let hosts: Vec<EntityId> = self.by_host.keys().copied().filter(|h| self.asked(&[*h])).collect();
        // an opening counts for the bars of its own wall or slab, a pipe for all of them
        let mut ways: Vec<(EntityId, Option<EntityId>, &'static str)> = Vec::new();
        for h in &hosts {
            ways.extend(ifc::openings_of(m, schema, *h).unwrap_or_default().into_iter().map(|o| (o, Some(*h), "opening")));
        }
        for class in ["IfcFlowSegment", "IfcFlowFitting"] {
            ways.extend(ids_of(m, schema, class).into_iter().map(|id| (id, None, self.r.kind(id).unwrap_or("pipe"))));
        }
        ways.extend(ids_of(m, schema, "IfcBuildingElementProxy").into_iter().filter(|id| super::ifc_sleeve::is_sleeve(m, schema, *id)).map(|id| (id, None, "sleeve")));
        let ids: Vec<EntityId> = ways.iter().map(|w| w.0).collect();
        for b in bodies(m, &ids, true) {
            let Some((id, host, what)) = ways.iter().find(|w| w.0 == b.id).copied() else { continue };
            let s = Solid { cube: Cube { lo: b.lo, hi: b.hi }, closed: crate::solids::watertight(&b.tris), tris: b.tris };
            let near: Vec<usize> = match host {
                Some(h) => self.by_host[&h].clone(),
                None => (0..self.l.rods.len()).collect(),
            };
            for i in near {
                let a = self.rod(i);
                if !Cube::of(a.points.iter().copied()).grown(a.r).meets(&s.cube) {
                    continue;
                }
                let hit = a.points.windows(2).find_map(|w| {
                    if !Cube::of(w.iter().copied()).grown(a.r).meets(&s.cube) {
                        return None;
                    }
                    let near = s.tris.iter().map(|t| to_triangle([w[0], w[1]], t)).fold(f64::INFINITY, f64::min);
                    let mid = mul(add(w[0], w[1]), 0.5);
                    // a bar along the edge of an opening may touch it
                    (near < a.r - 0.002 || inside(mid, &s)).then_some((near, mid))
                });
                let Some((_, mid)) = hit else { continue };
                let at = { let c = s.cube.middle(); let t = dot(sub(c, a.from), a.along).clamp(0.0, a.long); if a.points.len() == 2 { add(a.from, mul(a.along, t)) } else { mid } };
                let (hosts, bar): (Vec<EntityId>, _) = (host.or(a.host).into_iter().collect(), a.id);
                if let Some(f) = self.put("opening", &hosts, &[what], id.0 as i64, 0.0, 0.0, Some(at)) {
                    f.bars.insert(bar);
                    f.with.insert(id);
                }
            }
        }
    }

    /// Bars that leave the concrete.
    fn leave(&mut self) -> usize {
        let mut starters = 0;
        let mut holes: BTreeMap<EntityId, Vec<Solid>> = BTreeMap::new();
        if self.l.casts.is_empty() {
            return 0;
        }
        for i in 0..self.l.rods.len() {
            let a = self.rod(i);
            let hosts: Vec<EntityId> = a.host.into_iter().collect();
            let first = self.cast(a.host).map(|c| c.0);
            if (a.host.is_some() && first.is_none()) || !self.asked(&hosts) {
                continue; // what it lies in has no body to compare with
            }
            // the ends 2 mm before the real ones: a bar may end in the face of its concrete
            let walk = a.walk(0.5, 0.002);
            let out: Vec<bool> = walk.iter().map(|(p, _)| self.l.within(*p, first).is_none()).collect();
            if out.iter().all(|x| !x) {
                continue;
            }
            let (id, face, d) = (a.id, a.face, a.d());
            if out.iter().all(|x| *x) {
                let at = Some(a.middle());
                let (code, long) = if a.host.is_none() { ("loose", a.long) } else { ("outside", a.long) };
                if let Some(f) = self.put(code, &hosts, &[face], 0, 0.0, mm(long).round(), at) {
                    f.bars.insert(id);
                }
                continue;
            }
            // how far each end looks out
            let edge = |mut lo: P, mut hi: P| {
                // `lo` is out, `hi` is in
                for _ in 0..12 {
                    let m = mul(add(lo, hi), 0.5);
                    if self.l.within(m, first).is_none() { lo = m } else { hi = m }
                }
                lo
            };
            let n = out.len();
            let (head, tail) = (out.iter().take_while(|x| **x).count(), out.iter().rev().take_while(|x| **x).count());
            let mut longest: Option<(f64, P)> = None;
            for (k, from, to) in [(head, 0, head), (tail, n - 1, n - 1 - tail.min(n - 1))] {
                if k == 0 {
                    continue;
                }
                let e = edge(walk[if from == 0 { head - 1 } else { n - tail }].0, walk[to].0);
                let l = len(sub(walk[from].0, e)) + 0.002;
                if l >= STARTER * d - ROUND {
                    starters += 1;
                } else if longest.is_none_or(|x| l > x.0) {
                    longest = Some((l, walk[from].0));
                }
            }
            if let Some(k) = (head..n - tail).find(|k| out[*k]) {
                // in the middle: an opening of its own wall is another finding
                let p = walk[k].0;
                let h = a.host.unwrap_or(id);
                let own = holes.entry(h).or_insert_with(|| {
                    let o = ifc::openings_of(self.r.m, self.r.schema, h).unwrap_or_default();
                    bodies(self.r.m, &o, true).into_iter().map(|b| Solid { cube: Cube { lo: b.lo, hi: b.hi }.grown(1e-6), closed: true, tris: b.tris }).collect()
                });
                if !own.iter().any(|s| inside(p, s)) {
                    let l = (head..n - tail).filter(|k| out[*k]).count() as f64 * 0.5;
                    longest = Some((l.min(self.rod(i).long), p));
                }
            }
            if let Some((l, at)) = longest.filter(|x| x.0 > 0.003) {
                if let Some(f) = self.put("outside", &hosts, &[face], 0, 0.0, mm(l).round(), Some(at)) {
                    f.bars.insert(id);
                }
            }
        }
        starters
    }

    /// The concrete over the bars.
    fn covered(&mut self, environment: &str) {
        let Some(n) = self.norm.filter(|_| self.want("cover")) else { return };
        for i in 0..self.l.rods.len() {
            let a = self.rod(i);
            let (Some(h), Some((of, c))) = (a.host, self.cast(a.host)) else { continue };
            if !self.asked(&[h]) {
                continue;
            }
            let ground = matches!(c.kind, "footing" | "pile");
            let mut worst: Option<(f64, f64, P)> = None;
            for w in a.points.windows(2) {
                let v = sub(w[1], w[0]);
                let l = len(v);
                let Some(u) = unit(v).filter(|_| l > 3.0 * a.d()) else { continue };
                let steps = (l / 1.5).ceil() as usize + 1;
                for k in 0..=steps {
                    let p = add(w[0], mul(u, l * (0.05 + 0.9 * k as f64 / steps as f64)));
                    let Some((t, face)) = self.l.cover(p, u, a.r, of) else { continue };
                    let place = if ground && face[2] < 0.7 && environment == "dry" { "ground" } else { environment };
                    let needs = n.n("cover", place) - if a.tie() { n.n("cover", "tie_less") } else { 0.0 };
                    let needs = needs.max(n.n("cover", "least")).max(mm(a.d()));
                    let less = needs - mm(t);
                    if less > 1.0 && worst.is_none_or(|x| less > x.1 - x.0) {
                        worst = Some((mm(t), needs, p));
                    }
                }
            }
            if let Some((has, needs, at)) = worst {
                let (id, face) = (a.id, a.face);
                if let Some(f) = self.put("cover", &[h], &[face], 0, has.round(), needs, Some(at)) {
                    f.bars.insert(id);
                }
            }
        }
    }

    /// The bars of each slab, wall, beam and column against one another.
    fn laid(&mut self) {
        let Some(n) = self.norm else { return };
        for (h, rods) in self.by_host.clone() {
            let Some((of, c)) = self.cast(Some(h)) else { continue };
            if !self.asked(&[h]) {
                continue;
            }
            let run = rods.iter().map(|i| self.rod(*i)).filter(|r| !r.tie() && r.face != "upright").max_by(|a, b| a.long.total_cmp(&b.long)).map(|r| r.along);
            match c.form(run) {
                Form::Plate(through, thick) => self.plate(n, h, of, &rods, through, thick),
                Form::Line(u) if c.kind != "footing" || !rods.is_empty() => self.line(n, h, of, &rods, one_way(u)),
                Form::Post => self.post(n, h, of, &rods),
                _ => {}
            }
        }
    }

    fn plate(&mut self, n: &Norm, h: EntityId, of: usize, rods: &[usize], through: P, thick: f64) {
        let wall = through[2].abs() < 0.5;
        let c = &self.l.casts[of];
        let (lo, hi) = c.span(through);
        // the layers: the side of the concrete and the way of the bars
        let mut layers: Vec<(bool, P, Vec<usize>)> = Vec::new();
        for i in rods {
            let r = self.rod(*i);
            if r.tie() || r.long < 0.5 || dot(r.along, through).abs() > 0.05 {
                continue;
            }
            let near = dot(r.middle(), through) < (lo + hi) / 2.0;
            let u = one_way(r.along);
            match layers.iter_mut().find(|l| l.0 == near && dot(l.1, u).abs() > 0.999) {
                Some(l) => l.2.push(*i),
                None => layers.push((near, u, vec![*i])),
            }
        }
        let t = mm(thick);
        let far = if wall { n.n("far", "level_mm") } else if t <= n.n("far", "thin_h_mm") + 1.0 { n.n("far", "thin_mm") } else { (n.n("far", "depths") * t).min(n.n("far", "level_mm")) };
        for (near, u, of_layer) in layers {
            let side = cross(through, u);
            let mut row: Vec<(f64, usize)> = of_layer.iter().map(|i| (dot(self.rod(*i).middle(), side), *i)).collect();
            row.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            // the next bar beside each one, where the two lie side by side
            let mut steps: Vec<(f64, usize, usize, f64)> = Vec::new();
            for (k, (x, i)) in row.iter().enumerate() {
                let (a0, a1) = self.rod(*i).span(u);
                let next = row[k + 1..].iter().take(400).find_map(|(y, j)| {
                    let (b0, b1) = self.rod(*j).span(u);
                    let (s, e) = (a0.max(b0), a1.min(b1));
                    (y - x > 0.02 && e - s > 0.3 * (a1 - a0).min(b1 - b0)).then_some((y - x, *i, *j, (s + e) / 2.0))
                });
                steps.extend(next);
            }
            if steps.is_empty() {
                continue;
            }
            let mut sorted: Vec<f64> = steps.iter().map(|s| s.0).collect();
            sorted.sort_by(f64::total_cmp);
            let usual = sorted[sorted.len() / 2];
            let face = self.rod(row[0].1).face;
            for (gap, i, j, at) in &steps {
                // much further than usual: these are the bars over two supports, not a hole in a net
                if mm(*gap) <= far + 2.0 || *gap > 3.2 * usual {
                    continue;
                }
                let (a, b) = (self.rod(*i), self.rod(*j));
                let mid = |t: f64| { let on = |r: &Rod| add(r.from, mul(r.along, (t - dot(r.from, u)) / dot(r.along, u))); mul(add(on(a), on(b)), 0.5) };
                let half = (a.span(u).1.min(b.span(u).1) - a.span(u).0.max(b.span(u).0)) / 2.0;
                if [-0.9, 0.0, 0.9].iter().any(|k| !inside(mid(at + k * half), &self.l.casts[of].solid)) {
                    continue; // an opening, or the end of the slab
                }
                // a beam that is cast with the slab has bars of its own there
                let in_beam = |p: P| self.l.casts.iter().any(|c| matches!(c.kind, "beam" | "member") && self.by_host.contains_key(&c.id) && inside(p, &c.solid));
                if !wall && in_beam(mid(*at)) {
                    continue;
                }
                let (ids, p) = ([a.id, b.id], mid(*at));
                if let Some(f) = self.put("far", &[h], &[face], 0, mm(*gap).round(), far, Some(p)) {
                    f.bars.extend(ids);
                }
            }
            // how much steel there is at the lower side, for each metre
            if !wall && near && self.want("least") {
                let steel: f64 = row.iter().map(|(_, i)| area(self.rod(*i).d())).sum::<f64>() / row.len() as f64;
                let depth = hi - dot(self.rod(row[0].1).middle(), through);
                let pct = 100.0 * steel / (usual * depth);
                let needs = n.n("least", "stocky_pct");
                if pct < needs - 0.0005 {
                    let (ids, at) = (row.iter().map(|x| self.rod(x.1).id).collect::<Vec<_>>(), self.rod(row[row.len() / 2].1).middle());
                    if let Some(f) = self.put("least", &[h], &[face], 0, pct, needs, Some(at)) {
                        f.bars.extend(ids);
                    }
                }
            }
        }
    }

    /// Stirrups along a beam or a column, and how thick they are.
    fn ties(&mut self, h: EntityId, of: usize, ties: &[usize], u: P, most: f64, thick: f64, rule: &'static str) {
        let Some(n) = self.norm else { return };
        let mut at: Vec<(f64, usize)> = ties.iter().map(|i| (dot(self.rod(*i).centre(), u), *i)).collect();
        at.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for w in at.windows(2) {
            let step = mm(w[1].0 - w[0].0);
            if step <= most + 2.0 {
                continue;
            }
            let (a, b) = (self.rod(w[0].1), self.rod(w[1].1));
            let mid = mul(add(a.centre(), b.centre()), 0.5);
            // where a column goes through a beam there are the bars of the column
            if self.l.in_other(mid, of).is_some() {
                continue;
            }
            let ids = [a.id, b.id];
            if let Some(f) = self.put("step", &[h], &["ties"], 0, step.round(), most, Some(mid)) {
                f.bars.extend(ids);
                f.rule = Some(rule);
            }
        }
        let least = n.n("tie", "least_mm").max(n.n("tie", "share") * mm(thick));
        for i in ties {
            let (d, id, p) = (mm(self.rod(*i).d()), self.rod(*i).id, self.rod(*i).centre());
            if d < least - 0.05 {
                if let Some(f) = self.put("thin", &[h], &["ties"], 0, d, least, Some(p)) {
                    f.bars.insert(id);
                }
            }
        }
    }

    fn too_thin(&mut self, h: EntityId, of: &[usize], least: f64) {
        for i in of {
            let r = self.rod(*i);
            let (d, id, p, face) = (mm(r.d()), r.id, r.middle(), r.face);
            if d < least - 0.05 {
                if let Some(f) = self.put("thin", &[h], &[face], 0, d, least, Some(p)) {
                    f.bars.insert(id);
                    f.rule = Some("frame");
                }
            }
        }
    }

    fn line(&mut self, n: &Norm, h: EntityId, of: usize, rods: &[usize], u: P) {
        let c = &self.l.casts[of];
        let ((from, to), z) = (c.span(u), (c.solid.cube.lo[2], c.solid.cube.hi[2]));
        let (long, high) = (to - from, z.1 - z.0);
        let wide = c.volume / (long * high).max(1e-9);
        let (kind, mid) = (c.kind, (from + to) / 2.0);
        let main: Vec<usize> = rods.iter().copied().filter(|i| { let r = self.rod(*i); matches!(r.face, "lower" | "upper") && dot(r.along, u).abs() > 0.99 }).collect();
        let ties: Vec<usize> = rods.iter().copied().filter(|i| self.rod(*i).tie()).collect();
        // bars that go on through a line of beams belong to one of them and hold all of them
        let lower: Vec<usize> = (0..self.l.rods.len())
            .filter(|i| {
                let r = self.rod(*i);
                let s = r.span(u);
                let on = |t: f64| add(r.from, mul(r.along, (t - dot(r.from, u)) / dot(r.along, u)));
                r.face == "lower" && dot(r.along, u).abs() > 0.99 && s.0 < mid && mid < s.1 && (r.host == Some(h) || self.cast(r.host).is_some_and(|c| c.1.kind == kind) && inside(on(mid), &c.solid))
            })
            .collect();
        let Some(low) = lower.iter().map(|i| self.rod(*i).middle()[2]).min_by(f64::total_cmp) else { return };
        let depth = z.1 - low;
        if kind == "beam" && mm(high) >= n.n("frame", "beam_h_mm") {
            self.too_thin(h, &main, n.n("frame", "beam_mm"));
        }
        let thick = main.iter().map(|i| self.rod(*i).d()).fold(0.0, f64::max);
        self.ties(h, of, &ties, u, (n.n("step", "plain_depths") * mm(depth)).min(n.n("step", "plain_mm")), thick, "step");
        let ids: Vec<EntityId> = lower.iter().map(|i| self.rod(*i).id).collect();
        let at = self.rod(lower[0]).middle();
        let pct = 100.0 * lower.iter().map(|i| area(self.rod(*i).d())).sum::<f64>() / (wide * depth);
        let needs = n.n("least", "stocky_pct");
        if pct < needs - 0.0005 {
            if let Some(f) = self.put("least", &[h], &["lower"], 0, pct, needs, Some(at)) {
                f.bars.extend(ids);
            }
        }
        let side = cross([0.0, 0.0, 1.0], u);
        let mut row: Vec<(f64, usize)> = lower.iter().map(|i| (dot(self.rod(*i).middle(), side), *i)).collect();
        row.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for w in row.windows(2) {
            let (step, most) = (mm(w[1].0 - w[0].0), n.n("far", "across_mm"));
            let (ids, p) = ([w[0].1, w[1].1].map(|i| self.rod(i).id), mul(add(self.rod(w[0].1).middle(), self.rod(w[1].1).middle()), 0.5));
            if step > most + 2.0 {
                if let Some(f) = self.put("far", &[h], &["lower"], 0, step.round(), most, Some(p)) {
                    f.bars.extend(ids);
                }
            }
        }
    }

    fn post(&mut self, n: &Norm, h: EntityId, of: usize, rods: &[usize]) {
        let c = &self.l.casts[of];
        let (lo, hi) = (c.solid.cube.lo[2], c.solid.cube.hi[2]);
        let mid = (lo + hi) / 2.0;
        let whole = c.volume / (hi - lo).max(1e-9);
        let up = [0.0, 0.0, 1.0];
        let main: Vec<usize> = rods.iter().copied().filter(|i| { let r = self.rod(*i); let s = r.span(up); r.face == "upright" && s.0 < mid && mid < s.1 }).collect();
        let ties: Vec<usize> = rods.iter().copied().filter(|i| self.rod(*i).tie()).collect();
        if main.len() < 3 {
            return;
        }
        let (thin, thick) = main.iter().map(|i| self.rod(*i).d()).fold((f64::INFINITY, 0.0f64), |s, d| (s.0.min(d), s.1.max(d)));
        let steel: f64 = main.iter().map(|i| area(self.rod(*i).d())).sum();
        self.too_thin(h, &main, n.n("frame", "column_mm"));
        // half of the bars are at the pressed side
        let heavy = 50.0 * steel / whole > n.n("held", "heavy_pct");
        let most = if heavy { (n.n("held", "heavy_bars") * mm(thin)).min(n.n("held", "heavy_mm")) } else { (n.n("held", "bars") * mm(thin)).min(n.n("held", "mm")) };
        self.ties(h, of, &ties, up, most, thick, "held");
        let (pct, needs) = (100.0 * steel / whole, n.n("least", "all_round") * n.n("least", "stocky_pct"));
        let ids: Vec<EntityId> = main.iter().map(|i| self.rod(*i).id).collect();
        let on = |i: usize| { let r = self.rod(i); add(r.from, mul(r.along, (mid - r.from[2]) / r.along[2])) };
        let points: Vec<(P, EntityId)> = main.iter().map(|i| (on(*i), self.rod(*i).id)).collect();
        if pct < needs - 0.0005 {
            if let Some(f) = self.put("least", &[h], &["upright"], 0, pct, needs, points.first().map(|p| p.0)) {
                f.bars.extend(ids);
            }
        }
        // round the column from bar to bar
        let centre = mul(points.iter().fold([0.0; 3], |s, p| add(s, p.0)), 1.0 / points.len() as f64);
        let mut ring: Vec<(f64, P, EntityId)> = points.iter().map(|(p, id)| (crate::exact::atan2(p[1] - centre[1], p[0] - centre[0]), *p, *id)).collect();
        ring.sort_by(|a, b| a.0.total_cmp(&b.0));
        for k in 0..ring.len() {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            let (step, most) = (mm(len(sub(a.1, b.1))), n.n("far", "across_mm"));
            if step > most + 2.0 {
                if let Some(f) = self.put("far", &[h], &["upright"], 0, step.round(), most, Some(mul(add(a.1, b.1), 0.5))) {
                    f.bars.extend([a.2, b.2]);
                }
            }
        }
    }

    /// How far the upper bars go past what holds the beam or the slab.
    fn past_supports(&mut self) {
        let Some(n) = self.norm.filter(|_| self.want("reach")) else { return };
        const PACE: f64 = 0.05;
        for (h, rods) in self.by_host.clone() {
            let Some((of, c)) = self.cast(Some(h)).filter(|c| matches!(c.1.kind, "slab" | "roof" | "beam")) else { continue };
            if !self.asked(&[h]) {
                continue;
            }
            let below = c.solid.cube.lo[2] - 0.02;
            let under: Vec<usize> = (0..self.l.casts.len()).filter(|i| *i != of && self.l.casts[*i].solid.cube.meets(&Cube { lo: [c.solid.cube.lo[0], c.solid.cube.lo[1], below], hi: [c.solid.cube.hi[0], c.solid.cube.hi[1], below] })).collect();
            if under.is_empty() {
                continue;
            }
            let held = |p: P| { let q = [p[0], p[1], below]; under.iter().any(|i| inside(q, &self.l.casts[*i].solid)) };
            let mut out: Vec<(EntityId, f64, f64, P)> = Vec::new();
            for i in &rods {
                let a = self.rod(*i);
                let Some((rs, rbt)) = self.strengths(a).filter(|_| a.face == "upper") else { continue };
                // a bar like the letter U goes round the edge and holds nothing over a support
                if dot(sub(a.points[a.points.len() - 1], a.points[0]), a.along).abs() < a.long / 2.0 {
                    continue;
                }
                let steps = (a.long / PACE).ceil() as usize;
                let on = |x: f64| add(a.from, mul(a.along, x));
                let there: Vec<bool> = (0..=steps).map(|k| held(on((k as f64 * PACE).min(a.long)))).collect();
                for (first, sign) in [(there.iter().position(|x| *x), -1.0), (there.iter().rev().position(|x| *x), 1.0)] {
                    // it ends over the support, or there is none under it
                    let Some(k) = first.filter(|k| *k > 0) else { continue };
                    let reach = k as f64 * PACE;
                    // the free way to the next support beyond the end of the bar
                    let end = if sign < 0.0 { 0.0 } else { a.long };
                    let next = (1..240).map(|k| end + sign * k as f64 * PACE).map(on).position(|p| held(p) || !inside(p, &c.solid));
                    let Some(k) = next.filter(|k| held(on(end + sign * (*k + 1) as f64 * PACE))) else { continue };
                    let half = (reach + k as f64 * PACE) / 2.0;
                    let needs = (n.anchor(mm(a.d()), rs, rbt)).min(mm(half));
                    if mm(reach) < needs - mm(PACE) {
                        out.push((a.id, mm(reach), needs.round(), on(end)));
                    }
                }
            }
            for (id, has, needs, at) in out {
                if let Some(f) = self.put("reach", &[h], &["upper"], 0, has, needs, Some(at)) {
                    f.bars.insert(id);
                }
            }
        }
    }

    /// What the bars of one position have in common.
    fn alike(&mut self, stock: f64) {
        let (steel, norm) = (self.l.steel, self.norm);
        let middle: BTreeMap<EntityId, P> = self.l.rods.iter().map(|r| (r.id, r.middle())).collect();
        for (k, p) in steel.positions.iter().enumerate() {
            let hosts: BTreeSet<EntityId> = p.of.iter().filter_map(|id| steel.host.get(id)).copied().collect();
            let of: Vec<EntityId> = p.of.iter().copied().filter(|id| self.only.as_ref().is_none_or(|o| steel.host.get(id).is_some_and(|h| o.contains(h)))).collect();
            let hosts: Vec<EntityId> = hosts.into_iter().collect();
            let at = of.first().and_then(|id| middle.get(id)).copied();
            if of.is_empty() {
                continue;
            }
            let d = mm(p.diameter);
            let mut say = |code: &'static str, has: f64, needs: f64| {
                if let Some(f) = self.put(code, &hosts, &[], k as i64, has, needs, at) {
                    f.count = p.count * of.len() / p.of.len().max(1);
                    f.bars.extend(of.iter().copied());
                    f.more = json!({"mark": p.mark, "diameter": d.round()});
                }
            };
            if p.length > stock + ROUND {
                say("long", mm(p.length).round(), mm(stock).round());
            }
            let Some(s) = &p.shape else { continue };
            let (inner, needs) = (s.bends.iter().map(|b| b.radius).filter(|r| *r > 1e-6).fold(f64::INFINITY, f64::min) - p.diameter / 2.0, mandrel(p.diameter, p.steel.as_deref()));
            if inner < needs - ROUND {
                say("bend", mm(2.0 * inner.max(0.0)).round(), mm(2.0 * needs).round());
            }
            if let Some(n) = norm.filter(|_| s.bends.is_empty()) {
                let least = (n.n("anchor", "bars") * d).max(n.n("anchor", "mm"));
                if mm(p.length) < least - 1.0 {
                    say("short", mm(p.length).round(), least.round());
                }
            }
        }
        // one number, different bars, in one body of concrete
        let mut marks: BTreeMap<(EntityId, &str), BTreeSet<usize>> = BTreeMap::new();
        for (k, p) in steel.positions.iter().enumerate().filter(|p| p.1.given) {
            p.of.iter().filter_map(|id| steel.host.get(id)).for_each(|h| { marks.entry((*h, p.mark.as_str())).or_default().insert(k); });
        }
        for ((h, mark), of) in marks.into_iter().filter(|x| x.1.len() > 1) {
            let bars: Vec<EntityId> = of.iter().flat_map(|k| &steel.positions[*k].of).copied().filter(|id| steel.host.get(id) == Some(&h)).collect();
            let at = bars.first().and_then(|id| middle.get(id)).copied();
            if let Some(f) = self.put("position", &[h], &[], *of.iter().next().unwrap_or(&0) as i64, of.len() as f64, 1.0, at) {
                f.count = bars.len();
                f.bars.extend(bars);
                f.more = json!({"mark": mark});
            }
        }
    }

    /// What is cast in: whether its anchors run into bars, whether it is flush, and the concrete round it.
    fn cast_in(&mut self) {
        let embeds = std::mem::take(&mut self.embeds);
        for e in &embeds {
            let hosts: Vec<EntityId> = e.host.into_iter().collect();
            let sort = e.id.0 as i64;
            if self.want("embed_bar") && self.asked(&hosts) {
                let axes = e.stretches();
                let cube = e.cube().grown(0.03);
                let solid = Solid { cube: e.cube(), closed: crate::solids::watertight(&e.tris), tris: e.tris.clone() };
                for i in 0..self.l.rods.len() {
                    let a = self.rod(i);
                    if !Cube::of(a.points.iter().copied()).grown(a.r).meets(&cube) {
                        continue;
                    }
                    // of ours by the axes, else by the body
                    let mut worst: Option<(f64, f64, P)> = None;
                    for w in a.points.windows(2) {
                        for (l, d) in &axes {
                            for v in l.windows(2) {
                                let (s, t) = super::ifc_bar_lie::nearest([w[0], w[1]], [v[0], v[1]]);
                                let (has, needs) = (len(sub(s, t)), a.r + d / 2.0);
                                if needs - has > 0.002 && worst.is_none_or(|x| needs - has > x.1 - x.0) {
                                    worst = Some((has, needs, mul(add(s, t), 0.5)));
                                }
                            }
                        }
                        if axes.is_empty() {
                            let near = solid.tris.iter().map(|t| to_triangle([w[0], w[1]], t)).fold(f64::INFINITY, f64::min);
                            let mid = mul(add(w[0], w[1]), 0.5);
                            let through = inside(mid, &solid);
                            if (near < a.r - 0.002 || through) && worst.is_none() {
                                worst = Some((if through { 0.0 } else { near }, a.r, mid));
                            }
                        }
                    }
                    let Some((has, needs, at)) = worst else { continue };
                    let (face, id) = (a.face, a.id);
                    if let Some(f) = self.put("embed_bar", &hosts, &[face, "embed"], sort, mm(has), mm(needs), Some(at)) {
                        f.bars.insert(id);
                        f.with.insert(e.id);
                    }
                }
            }
            if !["embed_off", "embed_deep", "embed_edge"].iter().any(|c| self.want(c)) || !self.asked(&hosts) {
                continue;
            }
            for x in super::ifc_embed::amiss(e, &self.all, &self.near) {
                let (code, has, needs) = match x {
                    Amiss::Off(h) if !h.is_finite() => ("embed_off", 1000.0, 0.0),
                    Amiss::Off(h) => ("embed_off", h.abs(), 0.0),
                    Amiss::Deep(h, n) => ("embed_deep", h.max(0.0), n),
                    Amiss::Edge(h, n) => ("embed_edge", h, n),
                };
                if let Some(f) = self.put(code, &hosts, &["embed"], sort, has, needs, Some(e.f.o)) {
                    f.with.insert(e.id);
                }
            }
        }
        self.embeds = embeds;
    }

    /// The shift that takes a part that is cast in out of the way of the bars.
    fn embed_out(&self, f: &Found) -> Option<J> {
        let e = self.embeds.iter().find(|e| f.with.contains(&e.id))?;
        let mut yard = Yard::default();
        let round = e.cube().grown(0.4);
        self.l.rods.iter().filter(|r| Cube::of(r.points.iter().copied()).meets(&round)).for_each(|r| yard.put(&r.points, r.d()));
        for (l, d) in self.embeds.iter().filter(|x| x.id != e.id).flat_map(|x| x.stretches()) {
            yard.put(&l, d);
        }
        let v = super::ifc_embed::way_out(e, &self.all, &self.near, &yard)?;
        let by = len(v);
        let way = if v[2].abs() > 0.7 * by { if v[2] > 0.0 { "up" } else { "down" } } else { "aside" };
        Some(json!({"side": 1, "by": mm(by).round(), "way": way, "vector": v.map(r3), "guid": e.guid}))
    }

    /// The least shift of the bars of one side that frees them, and leaves them in their concrete.
    fn way_out(&self, grid: &Grid, f: &Found, environment: &str) -> Option<J> {
        let rods = &self.l.rods;
        let mut best: Option<(f64, usize, P)> = None;
        for (side, of) in f.rods.iter().enumerate() {
            let of: Vec<usize> = of.iter().copied().collect();
            if of.is_empty() || of.len() > BLOCK {
                continue;
            }
            let a = &rods[of[0]];
            let up = [0.0, 0.0, 1.0];
            let ways: Vec<P> = if a.tie() {
                // a stirrup slides along its beam
                let bars = self.by_host.get(&a.host?)?;
                vec![bars.iter().map(|i| &rods[*i]).filter(|r| !r.tie()).max_by(|x, y| x.long.total_cmp(&y.long))?.along]
            } else if a.along[2].abs() > 0.7 {
                let across = &rods[*f.rods[1 - side].first()?];
                let u = unit([across.along[0], across.along[1], 0.0]).unwrap_or([1.0, 0.0, 0.0]);
                vec![cross(up, u), u]
            } else {
                vec![up, unit(cross(up, a.along))?]
            };
            for way in ways {
                for k in 1..=(REACH / STEP) as i32 {
                    let by = k as f64 * STEP;
                    if best.is_some_and(|b| b.0 <= by) {
                        break;
                    }
                    for sign in [1.0, -1.0] {
                        let shift = mul(way, sign * by);
                        if best.is_none_or(|b| by < b.0) && of.iter().all(|i| grid.free(rods, *i, shift, &of) && self.stays(*i, shift, environment)) {
                            best = Some((by, side, shift));
                        }
                    }
                }
            }
        }
        let (by, side, v) = best?;
        let way = if v[2].abs() > 0.7 * by { if v[2] > 0.0 { "up" } else { "down" } } else if rods[*f.rods[side].first()?].tie() { "along" } else { "aside" };
        Some(json!({"side": side, "by": mm(by).round(), "way": way, "vector": v.map(r3)}))
    }

    /// Whether a bar that is moved has as much concrete over it as it had, or as it needs.
    fn stays(&self, i: usize, by: P, environment: &str) -> bool {
        let a = self.rod(i);
        let Some((of, _)) = self.cast(a.host) else { return true };
        let p = a.middle();
        let Some((had, _)) = self.l.cover(p, a.along, a.r, of) else { return true };
        let needs = self.norm.map_or(0.02, |n| n.n("cover", environment) / 1000.0).min(had);
        self.l.cover(add(p, by), a.along, a.r, of).is_some_and(|(t, _)| t >= needs - 1e-6)
    }
}

const ENVIRONMENTS: &[&str] = &["dry", "damp", "outdoor", "ground"];

/// Where in a building an element is, in words.
fn called(doc: &IfcDoc, id: EntityId) -> J {
    let class = doc.model.get(id).map(|e| doc.class_name(&e.type_name));
    json!({"guid": guid(&doc.model, doc.schema, id), "name": name_of(&doc.model, doc.schema, id), "class": class, "storey": doc.storey_of(id).and_then(|s| doc.name_of(s))})
}

fn many(face: &str) -> &'static str {
    match face {
        "lower" => "lower bars",
        "upper" => "upper bars",
        "upright" => "upright bars",
        "ties" => "stirrups",
        "embed" => "embedded part",
        _ => "bars",
    }
}

fn number(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A finding as a sentence.
fn say(f: &Found, hosts: &[J], way: Option<&J>) -> String {
    let named = |h: &J| h["name"].as_str().filter(|s| !s.is_empty()).or(h["class"].as_str()).unwrap_or("?").to_string();
    let place = hosts.iter().take(2).map(named).collect::<Vec<_>>().join(" and ");
    let at = if place.is_empty() || hosts.len() > 2 { String::new() } else { format!("{place}: ") };
    let face = f.faces.first().copied().map_or("bars", many);
    let (has, needs, n) = (number(f.has), number(f.needs), f.count);
    let mark = f.more["mark"].as_str().unwrap_or_default();
    let text = match f.code {
        "joint" if f.more["twice"] == true => format!("{n} of the {face} are there twice"),
        "joint" => format!("{face} run into {}, {n} places, by up to {} mm", f.faces.get(1).copied().map_or("bars", many), (f.needs - f.has).ceil()),
        "opening" => format!("{n} bars go through a {}", f.faces.first().copied().unwrap_or("opening")),
        "outside" => format!("{n} {face} are out of the concrete by up to {needs} mm"),
        "long" => format!("position {mark}, {n} bars: {has} mm, longer than the {needs} mm that are sold"),
        "bend" => format!("position {mark}, {n} bars: bent round {has} mm, not less than {needs} mm"),
        "lap" => format!("{face} overlap by {has} mm, not less than {needs} mm; {}% are joined in one place", f.more["share"].as_f64().unwrap_or(100.0)),
        "reach" => format!("{face} end {has} mm past the support, not less than {needs} mm"),
        "cover" => format!("{has} mm of concrete over {face}, not less than {needs} mm; {n} bars"),
        "gap" => format!("{has} mm between {face}, not less than {needs} mm; {n} places"),
        "far" => format!("{has} mm from bar to bar of the {face}, not more than {needs} mm; {n} places"),
        "step" => format!("{has} mm from stirrup to stirrup, not more than {needs} mm; {n} places"),
        "least" => format!("{has}% of steel in the {face}, not less than {needs}%"),
        "thin" => format!("{face} of {has} mm, not less than {needs} mm; {n} bars"),
        "short" => format!("position {mark}, {n} bars: {has} mm long, not less than {needs} mm"),
        "position" => format!("position {mark}: {has} different bars have this number"),
        "embed_bar" => format!("the anchors of an embedded part run into {n} {face}, by up to {} mm", (f.needs - f.has).ceil()),
        "embed_off" => format!("an embedded part is {} from the face of the concrete", if f.has < 1000.0 { format!("{has} mm") } else { "away".into() }),
        "embed_deep" => format!("{has} mm of concrete over the ends of the anchors of an embedded part, not less than {needs} mm"),
        "embed_edge" => format!("{has} mm from an anchor of an embedded part to the edge of the concrete, not less than {needs} mm"),
        _ => format!("{n} {face} lie in no concrete, and nothing says where they belong"),
    };
    let freed = way.map(|w| format!("; free when the {} move {} mm {}", f.faces.get(w["side"].as_u64().unwrap_or(0) as usize).copied().map_or("bars", many), w["by"], w["way"].as_str().unwrap_or_default())).unwrap_or_default();
    format!("{at}{text}{freed}")
}

/// `steels`: the class of the code for a steel that the code does not name, `{"SD40": "A400"}`.
fn steels_of(v: &J) -> Result<HashMap<String, String>, ApiErr> {
    let wrong = || ApiErr::from(Refusal::bad("param_bad_value", "\"steels\": the class of the code for each steel of the model, {\"SD40\": \"A400\"}").param("steels"));
    match v.get("steels") {
        None | Some(J::Null) => Ok(HashMap::new()),
        Some(J::Object(o)) => o.iter().map(|(k, c)| Ok((k.clone(), c.as_str().ok_or_else(wrong)?.to_string()))).collect(),
        Some(_) => Err(wrong()),
    }
}

impl IfcDoc {
    pub(super) fn op_rebar_check(&self, v: &J) -> Result<J, ApiErr> {
        let r = Reader::new(&self.model, self.schema, false)?;
        let norm = Norm::asked(v)?;
        // a bar is too long when it is longer than the longest one that is sold
        let stock = super::ifc_bar_list::stock_of(v)?.last().copied().unwrap_or_default();
        let environment = v.get("environment").and_then(J::as_str).unwrap_or("dry");
        if !ENVIRONMENTS.contains(&environment) {
            return Err(Refusal::bad("param_bad_value", format!("\"environment\": {environment:?} is none of dry, damp, outdoor, ground")).param("environment").into());
        }
        let codes: Option<HashSet<String>> = v.get("codes").and_then(J::as_array).map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect());
        if let Some(bad) = codes.iter().flatten().find(|c| !CODES.iter().any(|k| k.0 == c.as_str())) {
            return Err(Refusal::bad("param_bad_value", format!("\"codes\": {bad} is not a code of rebar_check")).param("codes").details(json!({"codes": CODES.iter().map(|c| c.0).collect::<Vec<_>>()})).into());
        }
        let limit = v.get("limit").and_then(J::as_u64).unwrap_or(LIMIT as u64) as usize;
        let l = Lying::read(self, &r)?;
        let mut only: Option<HashSet<EntityId>> = None;
        if let Some(list) = v.get("guids").and_then(J::as_array) {
            let ids = list.iter().filter_map(J::as_str).map(|g| super::ifc_edit::find_guid(&self.model, g)).collect::<Result<Vec<_>, _>>()?;
            only = Some(ids.into_iter().map(|id| l.steel.host.get(&id).copied().unwrap_or(id)).collect());
        }
        if let Some(s) = v.get("storey").and_then(J::as_str).filter(|s| !s.is_empty()) {
            let on = |h: &EntityId| self.storey_of(*h).is_some_and(|x| guid(&self.model, self.schema, x).as_deref() == Some(s) || self.name_of(x).as_deref() == Some(s));
            let there: HashSet<EntityId> = l.steel.host.values().filter(|h| on(h)).copied().collect();
            only = Some(match only { Some(o) => o.intersection(&there).copied().collect(), None => there });
        }
        let mut by_host: BTreeMap<EntityId, Vec<usize>> = BTreeMap::new();
        l.rods.iter().enumerate().filter_map(|(i, r)| Some((r.host?, i))).for_each(|(h, i)| by_host.entry(h).or_default().push(i));
        let embeds = super::ifc_embed::embeds(&self.model, self.schema, &l.casts);
        let all = if embeds.is_empty() { Vec::new() } else { self.concrete_of(&r, &l) };
        let near = super::ifc_skin::neighbours(&all, 0.01);
        let steels = steels_of(v)?;
        let mut c = Check { l: &l, r: &r, norm, steels, codes, only, by_host, embeds, all, near, found: BTreeMap::new() };
        let grid = Grid::of(&l.rods);
        if ["joint", "gap", "lap"].iter().any(|k| c.want(k)) {
            c.meet(&grid.pairs(&l.rods));
        }
        c.through();
        let starters = c.leave();
        c.covered(environment);
        c.laid();
        c.past_supports();
        c.alike(stock);
        c.cast_in();

        let g = |id: &EntityId| guid(&self.model, self.schema, *id);
        let mut list: Vec<&Found> = c.found.values().collect();
        let order = |f: &Found| CODES.iter().position(|x| x.0 == f.code);
        list.sort_by(|a, b| order(a).cmp(&order(b)).then(b.count.cmp(&a.count)).then((b.has - b.needs).abs().total_cmp(&(a.has - a.needs).abs())));
        let mut counts: BTreeMap<&str, J> = BTreeMap::new();
        let mut by: BTreeMap<&str, usize> = BTreeMap::new();
        for f in &list {
            let e = counts.entry(f.code).or_insert_with(|| json!({"findings": 0, "places": 0}));
            e["findings"] = json!(e["findings"].as_u64().unwrap_or(0) + 1);
            e["places"] = json!(e["places"].as_u64().unwrap_or(0) + f.count as u64);
            *by.entry(CODES.iter().find(|x| x.0 == f.code).map_or("info", |x| x.1)).or_insert(0) += 1;
        }
        // nodes of one kind are alike: where three of them had no way out the others are not asked
        let mut stuck: BTreeMap<(Vec<&'static str>, Vec<&'static str>), usize> = BTreeMap::new();
        let findings: Vec<J> = list
            .iter()
            .take(limit)
            .map(|f| {
                let (_, severity, rule) = CODES.iter().find(|x| x.0 == f.code).copied().unwrap_or(("", "info", None));
                let hosts: Vec<J> = f.hosts.iter().take(20).map(|h| called(self, *h)).collect();
                let kind = (f.faces.clone(), f.hosts.iter().filter_map(|h| c.cast(Some(*h))).map(|x| x.1.kind).collect());

                let way = if f.code == "embed_bar" { c.embed_out(f) } else { (f.code == "joint" && f.more["twice"] != true && stuck.get(&kind).is_none_or(|n| *n < 3)).then(|| c.way_out(&grid, f, environment)).flatten() };
                if f.code == "joint" && way.is_none() {
                    *stuck.entry(kind).or_insert(0) += 1;
                }
                let msg = say(f, &hosts, way.as_ref());
                let guids: Vec<String> = f.bars.iter().chain(&f.with).filter_map(g).collect();
                let round = |x: f64| (x * 1000.0).round() / 1000.0;
                let mut out = json!({
                    "code": f.code, "severity": severity, "count": f.count, "has": round(f.has), "needs": round(f.needs), "unit": if f.code == "least" { "%" } else { "mm" },
                    "hosts": hosts, "hosts_total": f.hosts.len(), "of": f.faces, "guids": guids, "bars": f.bars.len(), "at": f.at.map(|p| p.map(r3)), "msg": msg, "message": msg,
                });
                if let (Some(n), Some(rule)) = (norm, f.rule.or(rule)) {
                    out["clause"] = n.clause(rule);
                }
                if let Some(w) = way {
                    out["move"] = w;
                }
                if let Some(more) = f.more.as_object() {
                    out.as_object_mut().into_iter().for_each(|o| o.extend(more.clone()));
                }
                out
            })
            .collect();
        let bare: Vec<EntityId> = l.casts.iter().filter(|x| matches!(x.kind, "slab" | "beam" | "column" | "footing" | "pile") && !c.by_host.contains_key(&x.id)).map(|x| x.id).collect();
        Ok(json!({
            "norm": norm.map(|_| "sp63"),
            "note": if norm.is_none() { json!("the country of the model is not known: only the geometry is judged; \"norm\": \"sp63\" judges by SP 63.13330") } else { J::Null },
            "stock": stock,
            "checked": {"bars": l.rods.len(), "elements": c.by_host.len()},
            "skipped": if norm.is_none() { CODES.iter().filter(|x| x.2.is_some()).map(|x| x.0).collect::<Vec<_>>() } else { Vec::new() },
            "errors": by.get("error").copied().unwrap_or(0), "warnings": by.get("warning").copied().unwrap_or(0), "info": by.get("info").copied().unwrap_or(0),
            "counts": counts,
            "findings": findings,
            "findings_total": list.len(),
            "starters": starters,
            "without_bars": bare.iter().take(500).filter_map(g).collect::<Vec<_>>(),
            "codes": CODES.iter().map(|c| c.0).collect::<Vec<_>>(),
        }))
    }
}
