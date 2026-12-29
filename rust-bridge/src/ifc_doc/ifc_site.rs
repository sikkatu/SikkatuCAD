// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The reinforcement of a model for those who tie it: each element with the steps that its bars are put in by, how many of
//! which position each step takes, and the numbers that are looked at before the concrete comes. Everything is read from the
//! bars as they lie; the marks and the numbers are those of the working drawings (`ifc_drawings.rs`).
//!
//! `site.rs` puts it into words.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use ifc::EntityId;
use serde_json::json;

use super::ifc_bar_lie::{Cast, Form, Lying, Rod};
use super::ifc_bar_region::Frame;
use super::ifc_drawings::{mm, Maker, Unit, BASE, LYING, ONE, ORDER, STANDS};
use super::ifc_edit::guid;
use super::ifc_position::Position;
use super::ifc_pour::Stages;
use super::ifc_takeoff::{natural, Reader};
use super::*;
use crate::sheet::steel::What;
use crate::site::{Elem, Out, Row, Site, Step, Zone};
use crate::solids::{add, cross, dot, inside, len, mul, sub, unit, P};

const UP: P = [0.0, 0.0, 1.0];
/// A bar that comes out of the concrete by less than this does not stand out of it, metres.
const OUT: f64 = 0.1;
/// Bars that go through so much of the length of a beam go through all of it.
const THROUGH: f64 = 0.85;
/// Two steps that differ by less are one step, millimetres.
const STEP: f64 = 6.0;
/// Bars further apart are not a row.
const FAR: f64 = 700.0;
/// A stretch of a beam that is longer and has no stirrup is that of a support.
const BARE: f64 = 250.0;
/// The plate of a stair is thicker than this, metres.
const PLATE: f64 = 0.05;
/// The cosine of five degrees: two ways that differ by less are one.
const ALIKE: f64 = 0.996_194_698;

/// A bar in the frame of its element. A bar of a mesh has no position.
struct Lies<'a> {
    rod: &'a Rod,
    pts: Vec<[f64; 3]>,
}

impl Lies<'_> {
    /// How far it goes along each way of the frame, from its least to its largest place.
    fn span(&self, k: usize) -> (f64, f64) {
        self.pts.iter().map(|p| p[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)))
    }

    fn middle(&self, k: usize) -> f64 {
        let (a, b) = self.span(k);
        (a + b) / 2.0
    }

    /// The middle of its longest part as seen from above, and the way that goes.
    fn flat(&self) -> ([f64; 3], [f64; 3]) {
        let l = |w: &&[[f64; 3]]| { let v = sub(w[1], w[0]); v[0] * v[0] + v[1] * v[1] };
        let Some(w) = self.pts.windows(2).max_by(|a, b| l(a).total_cmp(&l(b))) else { return ([0.0; 3], [1.0, 0.0, 0.0]) };
        let v = sub(w[1], w[0]);
        let far = l(&w).sqrt().max(1e-9);
        (mul(add(w[0], w[1]), 0.5), [v[0] / far, v[1] / far, 0.0])
    }

    /// The way of its longest part.
    fn way(&self, f: &Frame) -> [f64; 3] {
        [dot(self.rod.along, f.u), dot(self.rod.along, f.v), dot(self.rod.along, f.n)]
    }

    /// How much of it lies under the middle of the element, and how much over it, `k` upwards. What goes up does not count.
    fn halves(&self, k: usize) -> (f64, f64) {
        self.pts.windows(2).fold((0.0, 0.0), |(lo, hi), w| {
            let v = sub(w[1], w[0]);
            let l = (dot(v, v) - v[k] * v[k]).max(0.0).sqrt();
            if w[0][k] + w[1][k] < 0.0 { (lo + l, hi) } else { (lo, hi + l) }
        })
    }
}

impl IfcDoc {
    /// The elements with bars in the order that a house is built in, each with its steps and numbers.
    pub(crate) fn site_in(&self, lang: &str) -> Result<std::sync::Arc<Site>, ApiErr> {
        let lang = crate::sheet::form::tongue(lang);
        if let Some(s) = self.site.get().filter(|s| s.lang == lang) {
            return Ok(s.clone());
        }
        let made = std::sync::Arc::new(self.site_of(lang)?);
        // the marks have the letters of the language: what is asked for in another one is made anew
        Ok(self.site.get_or_init(|| made.clone()).clone()).map(|kept| if kept.lang == lang { kept } else { made })
    }

    /// What people call an element that its kind does not name: a low wall at the edge of a terrace, a floor that lies on the ground
    /// between the foundations.
    fn called(&self, kind: &str, casts: &[&Cast]) -> Option<&'static str> {
        let all = |t: &str| casts.iter().all(|c| super::ifc_mep::attr_enum(&self.model, self.schema, c.id, "PredefinedType").as_deref() == Some(t));
        match kind {
            "wall" if all("PARAPET") => Some("parapet"),
            "slab" if all("BASESLAB") => Some("ground"),
            _ => None,
        }
    }

    fn site_of(&self, lang: &'static str) -> Result<Site, ApiErr> {
        let r = Reader::new(&self.model, self.schema, false)?;
        let lying = Lying::read(self, &r)?;
        let schedule = self.op_rebar_schedule(&json!({"lang": lang}), None)?;
        // the marks of the drawings
        let pieces = self.pieces(&schedule, false, false, lang)?.0;
        let mark: BTreeMap<&str, (&str, Option<&str>)> = pieces.iter().flat_map(|p| p.guids.iter().map(|g| (g.as_str(), (p.mark.as_str(), p.same_mark.as_deref())))).collect();
        let (embeds, _) = self.embeds_of(&lying.casts, lang);
        let marks = lying.steel.positions.iter().map(|p| p.mark.clone()).collect();
        let m = Maker { doc: self, lying: &lying, marks, joints: Vec::new(), embeds: &embeds };
        let units = m.units(None);
        let casts: Vec<(&Cast, &'static str)> = units.iter().flat_map(|u| u.casts.iter().map(|c| (*c, u.kind))).collect();
        let stages = Stages::of(self.storeys(&r), &casts);
        // the places where wire goes, by the element that both bars are of
        let whose: HashMap<EntityId, usize> = units.iter().enumerate().flat_map(|(i, u)| u.rods.iter().map(move |b| (b.id, i))).collect();
        let mut knots = vec![0; units.len()];
        for (a, b) in super::ifc_bar_list::knots(&lying) {
            if let (Some(i), true) = (whose.get(&a), whose.get(&a) == whose.get(&b)) {
                knots[*i] += 1;
            }
        }
        let mut out: Vec<(usize, usize, Elem)> = Vec::new();
        for (u, knots) in units.iter().zip(knots) {
            let Some((piece, _)) = m.piece(&r, u, &schedule) else { continue };
            let ids: HashSet<EntityId> = u.rods.iter().map(|b| b.id).collect();
            let (chairs, spacers) = super::ifc_bar_list::propped(&lying, &ids);
            let (lo, hi) = u.casts.iter().map(|c| c.span(UP)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1)));
            let stage = match u.kind {
                "pile" => 0,
                k if BASE.contains(&k) => 1,
                k => {
                    let post = STANDS.contains(&k);
                    let n = if post { (0..stages.floors.len()).rev().find(|n| stages.floors[*n] < (lo + hi) / 2.0).unwrap_or(0) } else { stages.storey(hi) };
                    2 + 2 * n + usize::from(!post)
                }
            };
            let mut e = Elem {
                mark: piece.guids.iter().find_map(|g| mark.get(g.as_str())).map(|s| s.0.to_string()).unwrap_or_default(),
                same_mark: piece.guids.iter().find_map(|g| mark.get(g.as_str())?.1).map(str::to_string),
                kind: u.kind,
                called: self.called(u.kind, &u.casts),
                names: piece.names,
                bars: piece.bars,
                storey: u.casts.iter().find_map(|c| self.storey_of(c.id)).and_then(|s| self.name_of(s)),
                concrete: piece.concrete,
                volume: piece.volume,
                size: piece.size,
                count: u.rods.len(),
                laps: piece.laps,
                knots,
                spacers,
                chairs,
                embeds: {
                    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
                    embeds.iter().filter(|e| u.casts.iter().any(|c| Some(c.id) == e.0.host)).for_each(|e| *by.entry(e.1.as_str()).or_insert(0) += 1);
                    by.into_iter().map(|(m, n)| (m.to_string(), n)).collect()
                },
                embed_guids: embeds.iter().filter(|e| u.casts.iter().any(|c| Some(c.id) == e.0.host)).map(|e| e.0.guid.clone()).collect(),
                guids: piece.guids,
                ..Elem::default()
            };
            // the concrete over the bars, as the drawings have it; what is a block is looked at by its nets
            let mut over: BTreeMap<&'static str, f64> = BTreeMap::new();
            for v in piece.views.iter().filter(|_| u.form != Form::Block) {
                for (ties, c) in &v.cover {
                    let key = match v.what { What::Lower => "below", What::Upper => "above", _ if *ties => "ties", _ => "bars" };
                    let least = over.entry(key).or_insert(f64::INFINITY);
                    *least = least.min(*c);
                }
            }
            // where there are stirrups they are nearest to the face
            if over.contains_key("ties") {
                over.remove("bars");
            }
            e.cover = over.into_iter().collect();
            e.cover.sort_by_key(|c| c.0 != "below");
            m.put(u, &mut e);
            e.cube = u.casts.iter().flat_map(|c| [c.solid.cube.lo, c.solid.cube.hi]).chain(u.rods.iter().flat_map(|b| b.points.iter().copied()))
                .fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |b, p| [[0, 1, 2].map(|k| b[0][k].min(p[k])), [0, 1, 2].map(|k| b[1][k].max(p[k]))]);
            e.mass = u.rods.iter().map(|b| m.mass_of(b)).sum();
            out.push((stage, ORDER.iter().position(|o| o.0 == u.kind).unwrap_or(ORDER.len()), e));
        }
        out.sort_by_cached_key(|(s, k, e)| (*s, *k, natural(&e.mark), e.names.first().map(|n| natural(n)), e.guids.first().cloned()));
        let loose: BTreeSet<EntityId> = lying.rods.iter().map(|b| b.id).filter(|id| !whose.contains_key(id)).collect();
        Ok(Site { lang, elems: out.into_iter().map(|x| x.2).collect(), loose: loose.into_iter().filter_map(|id| guid(&self.model, self.schema, id)).collect() })
    }
}

impl Elem {
    /// How much there is of each steel and diameter, tenths of a millimetre; kilograms.
    pub fn steel(&self) -> Vec<((String, i64), f64)> {
        let mut by: BTreeMap<(String, i64), f64> = BTreeMap::new();
        for r in self.steps.iter().flat_map(|s| &s.rows) {
            let b = super::ifc_rebar::Bars { count: r.count, diameter: r.diameter / 1000.0, length: r.length / 1000.0 * r.count as f64 };
            *by.entry((r.steel.clone(), (r.diameter * 10.0).round() as i64)).or_insert(0.0) += b.mass();
        }
        by.into_iter().collect()
    }
}

impl<'a> Maker<'a> {
    fn position(&self, rod: &Rod) -> Option<(usize, &Position)> {
        let p = *self.lying.steel.at.get(&rod.id)?;
        Some((p, &self.lying.steel.positions[p]))
    }

    fn mass_of(&self, rod: &Rod) -> f64 {
        let length = self.position(rod).map_or_else(|| length_of(rod), |p| p.1.length);
        super::ifc_rebar::Bars { count: 1, diameter: rod.d(), length }.mass()
    }

    /// Bars that are put in at once, by position. Where they lie in rows it is told at which step: `across`, the way that the
    /// row goes, by the bar.
    fn take(&self, faces: &[Vec<&Lies<'a>>], across: Option<&dyn Fn(&Lies) -> [f64; 3]>) -> Vec<Row> {
        // of a mesh there are no positions: its bars are told by diameter and length
        type Key = (usize, i64, i64);
        let mut of: BTreeMap<Key, (Row, Vec<f64>)> = BTreeMap::new();
        for face in faces {
            let mut rows: BTreeMap<Key, Vec<&Lies>> = BTreeMap::new();
            for b in face {
                let (d, l) = (mm(b.rod.d()), mm(length_of(b.rod)));
                let key = self.position(b.rod).map_or(((d * 10.0).round() as i64, (l / 10.0).round() as i64, usize::MAX), |p| (0, 0, p.0));
                rows.entry((key.2, key.0, key.1)).or_default().push(b);
            }
            for (key, list) in rows {
                let first = list[0].rod;
                let e = of.entry(key).or_insert_with(|| (match self.position(first) {
                    Some((i, p)) => Row { mark: self.marks[i].clone(), diameter: mm(p.diameter), steel: super::ifc_bar_list::grade(p.steel.as_deref().unwrap_or("")), length: mm(p.length), ..Row::default() },
                    None => Row { diameter: mm(first.d()), length: mm(length_of(first)), ..Row::default() },
                }, Vec::new()));
                e.0.count += list.len();
                e.0.guids.extend(list.iter().map(|b| self.guid(b.rod)));
                if let Some(way) = across {
                    e.1.extend(gaps(&list, way));
                }
            }
        }
        let mut out: Vec<Row> = of.into_values().map(|(mut r, gaps)| {
            // an element that is several bars is named once
            let mut seen = HashSet::new();
            r.guids.retain(|g| seen.insert(g.clone()));
            if let Some((step, least, most)) = common(&gaps) {
                r.step = Some(step);
                r.steps = (most - least > STEP).then_some((least, most));
            }
            r
        }).collect();
        out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| natural(&a.mark).cmp(&natural(&b.mark))));
        out
    }

    fn step(&self, what: &'static str, way: Option<&'static str>, faces: &[Vec<&Lies<'a>>], across: Option<&dyn Fn(&Lies) -> [f64; 3]>) -> Step {
        let rows = self.take(faces, across);
        Step { what, way, count: rows.iter().map(|r| r.count).sum(), faces: faces.iter().filter(|f| !f.is_empty()).count(), rows, ..Step::default() }
    }

    /// The steps of an element, and what of it stands out of the concrete.
    fn put(&self, u: &Unit<'a>, e: &mut Elem) {
        let slope = if u.kind == "stair" { slope(u) } else { None };
        let Some(f) = slope.as_ref().map(|s| s.0).or_else(|| self.frames(u).into_iter().next()) else { return };
        // of a straight flight with its landings the plate is laid flat first: its bars lie at one face or the other all along
        let flights = self.flights(u);
        let flat = |b: &'a Rod| -> Vec<[f64; 3]> {
            let Some(s) = super::ifc_stair_view::flight_of(b, &flights).map(|i| &flights[i]) else { return b.points.iter().map(|p| f.to(*p).map(mm)).collect() };
            let z = |p: &P| dot(*p, s.frame.n);
            let on = |p: P| { let q = s.frame.to(p); [q[0], q[1]] };
            b.points.windows(2).flat_map(|w| {
                let l = s.unrolled(&[on(w[0]), on(w[1])]);
                let n = (l.len() - 1).max(1) as f64;
                l.into_iter().enumerate().map(|(i, p)| [mm(p[0]), mm(z(&w[0]) + (z(&w[1]) - z(&w[0])) * i as f64 / n), mm(p[1])]).collect::<Vec<_>>()
            }).collect()
        };
        let all: Vec<Lies> = u.rods.iter().map(|b| Lies { rod: b, pts: flat(b) }).collect();
        let (lo, hi) = u.casts.iter().map(|c| c.span(UP)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1)));
        let plate = flights.first().map(|s| s.sizes()[0]).or(slope.as_ref().map(|s| s.1));
        e.plate = plate.map(mm);
        let mut steps = Vec::new();
        e.out = self.out(u, lo, hi);
        // what lies is tied in its form; a wall and a column get theirs when they are tied, a beam and a cage are let down into it
        let last = match u.form {
            Form::Block => "forms",
            Form::Plate(n, _) if n[2].abs() >= LYING => "forms",
            Form::Line(_) => "let_down",
            _ => "wear",
        };
        let forms = |what| Step { what, count: e.spacers, ..Step::default() };
        let spacers = forms(last);
        if last == "forms" {
            steps.push(forms(last));
        }
        match u.form {
            Form::Block => self.lying_steps(&all, hi, Some(plate.map_or(mm(hi - lo) / 2.0, |s| mm(s) / 2.0)), !flights.is_empty(), e, &mut steps),
            Form::Plate(n, _) if n[2].abs() >= LYING => self.lying_steps(&all, hi, None, false, e, &mut steps),
            Form::Plate(..) => {
                e.below = self.below(u, lo);
                self.wall_steps(&f, &all, e, &mut steps);
            }
            Form::Post => {
                e.below = self.below(u, lo);
                self.post_steps(&f, &all, e, &mut steps);
            }
            Form::Line(_) => self.line_steps(&f, &all, hi, e, &mut steps),
        }
        if last != "forms" {
            // a cage that no starters wait for is tied lying
            steps.push(Step { what: if last == "wear" && matches!(u.form, Form::Post) && e.below.is_empty() { "let_down" } else { last }, ..spacers });
        }
        if !e.embeds.is_empty() {
            steps.push(Step { what: "embeds", count: e.embeds.iter().map(|x| x.1).sum(), more: e.embed_guids.clone(), ..Step::default() });
        }
        e.steps = steps;
    }

    /// What lies: a slab, a stair, a foundation; no bar of a `flight` goes round its edges. The lower net from below up, what goes round the edges, the chairs, the upper
    /// net, and last what stands out of it.
    fn lying_steps(&self, all: &[Lies<'a>], top: f64, block: Option<f64>, flight: bool, e: &mut Elem, steps: &mut Vec<Step>) {
        let (mut nets, mut edges, mut ties, mut rings, mut upright, mut starters) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for b in all {
            let stands = b.rod.points.iter().any(|p| p[2] > top + OUT);
            let (low, high) = b.halves(2);
            let up = { let (a, b) = b.span(2); b - a };
            if stands {
                starters.push(b);
            } else if b.rod.tie() && up < 5.0 * mm(b.rod.d()) {
                // it lies flat, whatever the height of the element is that it lies at
                rings.push(b);
            } else if b.rod.tie() && (low.min(high) < 0.3 * low.max(high) || low + high < 3.0 * up) {
                ties.push(b);
            } else if low + high < 0.3 * up {
                upright.push(b);
            } else if low.min(high) > 0.3 * low.max(high) && !flight {
                edges.push(b);
            } else {
                nets.push((high > low, b));
            }
        }
        // the ways of the bars of a net
        let wide = |k: usize| { let s = all.iter().filter(|b| !b.rod.tie()).map(|b| b.span(k)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1))); s.1 - s.0 };
        let (across, along) = (wide(1), wide(0));
        let square = (along - across).abs() < 0.05 * along.max(across);
        let name = |b: &Lies| {
            let w = b.flat().1;
            let k = if w[0].abs() >= ALIKE { 0 } else if w[1].abs() >= ALIKE { 1 } else { return "skew" };
            match (square, (k == 0) == (along >= across)) { (true, _) => if k == 0 { "one" } else { "other" }, (_, true) => "long", _ => "short" }
        };
        type Layer<'x, 'a> = (bool, &'static str, Vec<&'x Lies<'a>>);
        let mut layers: Vec<Layer> = Vec::new();
        for (high, b) in nets {
            let way = name(b);
            match layers.iter_mut().find(|l| l.0 == high && l.1 == way) {
                Some(l) => l.2.push(b),
                None => layers.push((high, way, vec![b])),
            }
        }
        let height = |l: &Layer| l.2.iter().map(|b| b.flat().0[2]).sum::<f64>() / l.2.len() as f64;
        layers.sort_by(|a, b| a.0.cmp(&b.0).then(height(a).total_cmp(&height(b))));
        // between the two nets a chair stands
        let face = |up: bool| layers.iter().filter(move |l| l.0 == up).flat_map(|l| l.2.iter().map(|b| (b.flat().0[2], mm(b.rod.r))));
        let gap = (face(true).map(|(z, r)| z - r).fold(f64::INFINITY, f64::min), face(false).map(|(z, r)| z + r).fold(f64::NEG_INFINITY, f64::max));
        if e.chairs > 0 && gap.0.is_finite() && gap.1.is_finite() && gap.0 > gap.1 {
            e.chair_high = Some(gap.0 - gap.1);
        }
        if let Some(half) = block {
            let edge = |up: bool| face(up).map(|(z, r)| half - z.abs() - r).fold(f64::INFINITY, f64::min);
            e.cover = [("below", edge(false)), ("above", edge(true))].into_iter().filter(|c| c.1.is_finite() && c.1 > 0.0).collect();
        }
        let beside = |b: &Lies| { let w = b.flat().1; [-w[1], w[0], 0.0] };
        let mut nets = layers.iter().map(|l| (l.0, self.step(if l.0 { "upper" } else { "lower" }, Some(l.1), std::slice::from_ref(&l.2), Some(&beside)))).peekable();
        while let Some((_, s)) = nets.next_if(|n| !n.0) {
            steps.push(s);
        }
        let mut add = |what: &'static str, list: Vec<&Lies<'a>>, across: Option<&dyn Fn(&Lies) -> [f64; 3]>| if !list.is_empty() { steps.push(self.step(what, None, &[list], across)) };
        add("rings", rings, None);
        add("edges", edges, Some(&beside));
        add("ties", ties, None);
        add("upright", upright, None);
        if e.chairs > 0 && nets.peek().is_some() {
            steps.push(Step { what: "chairs", count: e.chairs, high: e.chair_high, ..Step::default() });
        }
        steps.extend(nets.map(|n| n.1));
        if !starters.is_empty() {
            steps.push(self.step("starters", None, &[starters], None));
        }
    }

    /// A wall: the upright bars of both faces are tied to what stands out of the foundation, then the level ones.
    fn wall_steps(&self, f: &Frame, all: &[Lies<'a>], e: &mut Elem, steps: &mut Vec<Step>) {
        let half = e.size.first().copied().unwrap_or(0.0) / 2.0;
        let c = ALIKE;
        let mut by: BTreeMap<usize, [Vec<&Lies<'a>>; 2]> = BTreeMap::new();
        for b in all {
            let w = b.way(f);
            let deep = { let (lo, hi) = b.span(2); hi - lo };
            // upright, level, round an end or an edge, askew, from face to face
            let k = if b.rod.tie() { 4 } else if deep > half { 2 } else if w[1].abs() >= c { 0 } else if w[0].abs() >= c { 1 } else { 3 };
            let near = usize::from(k < 2 && b.middle(2) < 0.0);
            by.entry(k).or_default()[near].push(b);
        }
        if !e.below.is_empty() {
            steps.push(Step { what: "below", count: e.below.iter().map(|o| o.count).sum(), more: e.below.iter().flat_map(|o| o.guids.clone()).collect(), ..Step::default() });
        }
        let (along, up): (&dyn Fn(&Lies) -> [f64; 3], &dyn Fn(&Lies) -> [f64; 3]) = (&|_| [1.0, 0.0, 0.0], &|_| [0.0, 1.0, 0.0]);
        for (k, faces) in by {
            let (what, across) = [("stand", Some(along)), ("level", Some(up)), ("edges", Some(up)), ("skew", None), ("links", None)][k];
            steps.push(self.step(what, None, &faces, across));
        }
    }

    /// A column or a pile. A column is tied where it stands, its stirrups put over the starters first; a cage without starters is
    /// tied lying.
    fn post_steps(&self, f: &Frame, all: &[Lies<'a>], e: &mut Elem, steps: &mut Vec<Step>) {
        let c = ALIKE;
        let (ties, rest): (Vec<&Lies>, Vec<&Lies>) = all.iter().partition(|b| b.rod.tie());
        let (upright, other): (Vec<&Lies>, Vec<&Lies>) = rest.into_iter().partition(|b| b.way(f)[1].abs() >= c);
        let stands = !e.below.is_empty();
        if stands {
            steps.push(Step { what: "below", count: e.below.iter().map(|o| o.count).sum(), more: e.below.iter().flat_map(|o| o.guids.clone()).collect(), ..Step::default() });
        }
        if !upright.is_empty() {
            let deep = lowest(&upright);
            let mut s = self.step(if stands { "posts" } else { "cage" }, (!stands && deep > mm(OUT)).then_some("rooted"), &[upright], None);
            s.high = s.way.map(|_| deep);
            steps.push(s);
        }
        if !ties.is_empty() {
            let mut s = self.step("hoops", None, std::slice::from_ref(&ties), None);
            s.way = Some(if stands { "up" } else { "lying" });
            s.zones = zones_of(&ties, 1);
            steps.push(s);
        }
        if !other.is_empty() {
            steps.push(self.step("more", None, &[other], None));
        }
    }

    /// A beam: the upper bars that go through lie on trestles, the stirrups hang on them, the lower bars go in, then what is at
    /// the sides and over the supports.
    fn line_steps(&self, f: &Frame, all: &[Lies<'a>], top: f64, e: &mut Elem, steps: &mut Vec<Step>) {
        let c = ALIKE;
        let high = e.size.get(1).copied().unwrap_or(0.0);
        let long = all.iter().map(|b| b.span(0)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1)));
        let (mut ties, mut starters, mut other) = (Vec::new(), Vec::new(), Vec::new());
        // the upper bars, the lower ones, those between them
        let mut rows: [Vec<&Lies<'a>>; 3] = Default::default();
        for b in all {
            if b.rod.tie() {
                ties.push(b);
            } else if b.rod.points.iter().any(|p| p[2] > top + OUT) {
                starters.push(b);
            } else if b.way(f)[0].abs() < c {
                other.push(b);
            } else {
                let y = longest_at(b, 1);
                rows[if y > high * 2.0 / 3.0 { 0 } else if y < high / 3.0 { 1 } else { 2 }].push(b);
            }
        }
        let [upper, lower, side] = rows;
        let ((over, more_over), (under, more_under)) = (through(upper, long), through(lower, long));
        let mut add = |what: &'static str, list: Vec<&Lies<'a>>| {
            if !list.is_empty() {
                steps.push(self.step(what, None, &[list], None));
            }
        };
        let hung = !over.is_empty();
        add("hang", over);
        if !hung {
            add("under", under.clone());
        }
        if !ties.is_empty() {
            let mut s = self.step("hoops", None, std::slice::from_ref(&ties), None);
            s.way = Some(if hung { "hung" } else { "along" });
            s.zero = Some(f.from([0.0, high / 1000.0, 0.0]));
            s.zones = zones_of(&ties, 0);
            steps.push(s);
        }
        let mut add = |what: &'static str, list: Vec<&Lies<'a>>| {
            if !list.is_empty() {
                steps.push(self.step(what, None, &[list], None));
            }
        };
        if hung {
            add("under", under);
        }
        add("more_under", more_under);
        add("side", side);
        add("more_over", more_over);
        add("more", other);
        add("starters", starters);
    }

    /// The bars of other elements that come up into this one from below, by how far they go.
    fn below(&self, u: &Unit, low: f64) -> Vec<Out> {
        // from where on the bars of the element itself stand beside them
        let own = u.rods.iter().filter(|b| !b.tie() && b.along[2].abs() > 0.9).map(|b| ends(b).0).fold(f64::INFINITY, f64::min);
        let from = if own.is_finite() { own.max(low) } else { low };
        let list = self.others(u).filter(|b| { let (lo, hi) = ends(b); lo < low - OUT && hi > low + OUT && b.along[2].abs() > 0.9 });
        told(self, list.filter(|b| u.casts.iter().any(|c| inside(up_at(b, low + OUT), &c.solid))).map(|b| { let (lo, hi) = ends(b); (b, mm(low - lo), mm(hi - from)) }).collect())
    }

    /// What stands out of the concrete over `top`: the bars of the element, and those of others that go through its top, the
    /// column on a foundation. How far they go down in it, and how far they stand out.
    fn out(&self, u: &Unit, low: f64, top: f64) -> Vec<Out> {
        let at = top - OUT.min((top - low) / 2.0);
        let through = |b: &&Rod| { let (lo, hi) = ends(b); lo < at && hi > top + OUT && b.along[2].abs() > 0.9 && u.casts.iter().any(|c| inside(up_at(b, at), &c.solid)) };
        let own = u.rods.iter().copied().filter(|b| !b.tie() && ends(b).1 > top + OUT);
        told(self, own.chain(self.others(u).filter(through)).map(|b| { let (lo, hi) = ends(b); (b, mm(top - lo.max(low)), mm(hi - top)) }).collect())
    }

    /// The bars that are not of an element, but for stirrups.
    fn others<'x>(&'x self, u: &Unit) -> impl Iterator<Item = &'x Rod> + 'x {
        let own: BTreeSet<EntityId> = u.casts.iter().map(|c| c.id).collect();
        self.lying.rods.iter().filter(move |b| !b.tie() && b.host.is_none_or(|h| !own.contains(&h)))
    }
}

/// The plane of the flight of a stair: a frame in the middle of the plate under its treads, and how thick that is. The bars that
/// go up with it lie along its lower face.
fn slope(u: &Unit) -> Option<(Frame, f64)> {
    let long = u.rods.iter().filter(|b| !b.tie() && b.along[2].abs() > 0.1 && b.along[2].abs() < 0.95).max_by(|a, b| a.long.total_cmp(&b.long))?;
    let up = if long.along[2] < 0.0 { mul(long.along, -1.0) } else { long.along };
    let across = unit(cross(UP, up))?;
    let n = cross(up, across);
    // from the lower face to the nearest of the corners between the treads
    let at = |p: &P| dot(*p, n);
    let all = || u.casts.iter().flat_map(|c| c.solid.tris.iter().flatten());
    let low = all().map(at).fold(f64::INFINITY, f64::min);
    let thick = all().map(|p| at(p) - low).filter(|h| *h > PLATE).fold(f64::INFINITY, f64::min);
    let o = add(add(mul(up, dot(long.from, up)), mul(across, dot(long.from, across))), mul(n, low + thick / 2.0));
    thick.is_finite().then_some((Frame { o, u: up, v: across, n }, thick))
}

/// The lowest and the highest place of a bar.
fn ends(b: &Rod) -> (f64, f64) {
    b.points.iter().map(|p| p[2]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, z| (s.0.min(z), s.1.max(z)))
}

/// By diameter: how many, how deep they go and how far they stand out.
fn told(m: &Maker, list: Vec<(&Rod, f64, f64)>) -> Vec<Out> {
    let mut by: BTreeMap<i64, Out> = BTreeMap::new();
    for (b, deep, far) in list {
        let d = mm(b.d());
        let o = by.entry(-(d * 10.0).round() as i64).or_insert_with(|| Out { diameter: d, least: f64::INFINITY, deep: f64::INFINITY, ..Out::default() });
        o.count += 1;
        (o.least, o.most, o.deep) = (o.least.min(far), o.most.max(far), o.deep.min(deep));
        o.guids.push(m.guid(b));
    }
    by.into_values().collect()
}

fn length_of(b: &Rod) -> f64 {
    b.points.windows(2).map(|w| len(sub(w[1], w[0]))).sum()
}

/// The place of an upright bar at a height.
fn up_at(b: &Rod, z: f64) -> P {
    add(b.from, mul(b.along, (z - b.from[2]) / b.along[2]))
}

fn longest_at(b: &Lies, k: usize) -> f64 {
    b.pts.windows(2).max_by(|x, y| len(sub(x[1], x[0])).total_cmp(&len(sub(y[1], y[0])))).map_or(0.0, |w| (w[0][k] + w[1][k]) / 2.0)
}

/// Bars that go through the whole beam, joined where they lap one another, and the others.
#[allow(clippy::type_complexity)]
fn through<'x, 'a>(bars: Vec<&'x Lies<'a>>, long: (f64, f64)) -> (Vec<&'x Lies<'a>>, Vec<&'x Lies<'a>>) {
    // those one behind the other
    let mut lines: Vec<(f64, f64, Vec<&Lies>)> = Vec::new();
    let mut bars = bars;
    bars.sort_by(|a, b| b.span(0).1.total_cmp(&a.span(0).1).then(a.middle(2).total_cmp(&b.middle(2))));
    for b in bars {
        let (y, z, d) = (longest_at(b, 1), longest_at(b, 2), mm(b.rod.d()));
        let free = |l: &&mut (f64, f64, Vec<&Lies>)| (l.0 - y).abs() < 2.5 * d && (l.1 - z).abs() < 2.5 * d && l.2.iter().all(|o| (mm(o.rod.d()) - d).abs() < 0.5 && { let (p, q) = (o.span(0), b.span(0)); p.1.min(q.1) - p.0.max(q.0) < 0.5 * (p.1 - p.0).min(q.1 - q.0) });
        match lines.iter_mut().find(free) {
            Some(l) => l.2.push(b),
            None => lines.push((y, z, vec![b])),
        }
    }
    let (mut whole, mut part) = (Vec::new(), Vec::new());
    for (_, _, list) in lines {
        let mut spans: Vec<(f64, f64)> = list.iter().map(|b| b.span(0)).collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut all, mut at) = (0.0, f64::NEG_INFINITY);
        for (a, b) in spans {
            all += (b - a.max(at)).max(0.0);
            at = at.max(b);
        }
        if all > THROUGH * (long.1 - long.0) { whole.extend(list) } else { part.extend(list) }
    }
    (whole, part)
}

/// Where stirrups stand along an element.
fn zones_of(ties: &[&Lies], k: usize) -> Vec<Zone> {
    let mut at: Vec<f64> = ties.iter().map(|b| b.pts.iter().map(|p| p[k]).sum::<f64>() / b.pts.len() as f64).collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 5.0 * ONE);
    zones(&at)
}

/// How far the lowest of upright bars goes under the element.
fn lowest(bars: &[&Lies]) -> f64 {
    -bars.iter().map(|b| b.span(1).0).fold(f64::INFINITY, f64::min)
}

/// The steps between bars that lie side by side: those that are as far along their way stand in one row.
fn gaps(list: &[&Lies], across: &dyn Fn(&Lies) -> [f64; 3]) -> Vec<f64> {
    let mut rows: Vec<([f64; 3], f64, f64, Vec<f64>)> = Vec::new();
    for b in list {
        let (m, w) = (b.flat().0, across(b));
        // of two ways that are one the first is taken
        let w = if w[0] + 1e-3 * w[1] < 0.0 { mul(w, -1.0) } else { w };
        let on = cross(w, [0.0, 0.0, 1.0]);
        let (at, along) = (dot(m, w), if w[1].abs() > 0.99 || w[0].abs() > 0.99 || w[2] == 0.0 { dot(m, on) } else { 0.0 });
        match rows.iter_mut().find(|r| dot(r.0, w).abs() > ALIKE && (r.1 - along).abs() < 50.0) {
            Some(r) => r.3.push(at),
            None => rows.push((w, along, at, vec![at])),
        }
    }
    rows.into_iter().flat_map(|(_, _, _, mut at)| {
        at.sort_by(f64::total_cmp);
        // bars on one another, or tied to one another, are at one place
        at.dedup_by(|a, b| (*a - *b).abs() < 5.0 * ONE);
        at.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>()
    }).collect()
}

/// The step that most of the bars stand at, with the least and the largest of those near to it: what is twice as far is the
/// width of an opening.
fn common(gaps: &[f64]) -> Option<(f64, f64, f64)> {
    let near = |x: f64| gaps.iter().copied().filter(move |g| (g - x).abs() < STEP);
    let best = gaps.iter().copied().max_by(|a, b| near(*a).count().cmp(&near(*b).count()).then(b.total_cmp(a)))?;
    let step = near(best).sum::<f64>() / near(best).count() as f64;
    let alike = || gaps.iter().copied().filter(|g| *g < 1.7 * step);
    (step < FAR).then(|| (step, alike().fold(f64::INFINITY, f64::min), alike().fold(0.0, f64::max)))
}

/// Stirrups at one step, one stretch after the other: every stirrup is in one of them. Where some have stepped aside from other
/// bars they belong to the stretch that is most like them, and a stretch without any, over a support, parts what is before it
/// from what comes after.
fn zones(at: &[f64]) -> Vec<Zone> {
    let gaps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    // from where to where a stretch goes, and its step
    let mut out: Vec<Zone> = Vec::new();
    let apart = |i: usize| gaps[i] > BARE && [i.checked_sub(1), Some(i + 1)].into_iter().flatten().filter_map(|k| gaps.get(k)).all(|g| gaps[i] > 1.5 * g);
    let mut from = 0;
    while from < at.len() {
        let to = (from..gaps.len()).find(|i| apart(*i)).unwrap_or(gaps.len());
        let own = &gaps[from..to];
        // stretches of three steps alike and more
        let mut even: Vec<(usize, usize, f64)> = Vec::new();
        let mut i = 0;
        while i < own.len() {
            let j = (i..own.len()).find(|j| (own[*j] - own[i]).abs() >= STEP).unwrap_or(own.len());
            if j - i >= 3 {
                let step = own[i..j].iter().sum::<f64>() / (j - i) as f64;
                match even.last_mut().filter(|e| (e.2 - step).abs() < STEP) { Some(e) => e.1 = j, None => even.push((i, j, step)) }
                i = j;
            } else {
                i += 1;
            }
        }
        if even.is_empty() {
            even.push((0, own.len(), common(own).map_or(0.0, |c| c.0)));
        }
        // what is between two of them goes where it is most alike
        let mut ends = vec![0];
        for w in even.windows(2) {
            let (a, b) = (w[0].1, w[1].0);
            let cost = |k: usize| own[a..k].iter().map(|g| (g - w[0].2).abs()).sum::<f64>() + own[k..b].iter().map(|g| (g - w[1].2).abs()).sum::<f64>();
            ends.push((a..=b).min_by(|x, y| cost(*x).total_cmp(&cost(*y))).unwrap_or(a));
        }
        ends.push(own.len());
        for (n, (_, _, step)) in even.iter().enumerate() {
            let (a, b) = (ends[n], ends[n + 1]);
            // the stirrup where two stretches meet is of the first
            let (first, last) = (from + a + usize::from(n > 0), from + b);
            if first > last {
                continue;
            }
            let (least, most) = own[a..b].iter().fold((f64::INFINITY, 0.0f64), |s, g| (s.0.min(*g), s.1.max(*g)));
            out.push(Zone { from: at[first], to: at[last], step: *step, n: last - first + 1, of: (most - least > STEP).then_some((least, most)) });
        }
        from = to + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stirrups_are_told_in_few_stretches_and_each_of_them_once() {
        let at = |gaps: &[f64]| gaps.iter().fold(vec![50.0], |mut v: Vec<f64>, g| { v.push(v[v.len() - 1] + g); v });
        let said = |gaps: &[f64]| { let a = at(gaps); let z = zones(&a); assert_eq!(z.iter().map(|z| z.n).sum::<usize>(), a.len()); z.iter().map(|z| (z.from.round() as i64, z.to.round() as i64, z.step.round() as i64, z.n)).collect::<Vec<_>>() };
        // dense at the ends, one that has stepped aside, and a support without any
        assert_eq!(said(&[100.0, 100.0, 100.0, 88.0, 150.0, 150.0, 150.0, 150.0]), [(50, 438, 100, 5), (588, 1038, 150, 4)]);
        assert_eq!(said(&[100.0, 100.0, 100.0, 400.0, 100.0, 100.0, 100.0]), [(50, 350, 100, 4), (750, 1050, 100, 4)]);
        assert_eq!(said(&[300.0, 300.0, 300.0]), [(50, 950, 300, 4)]);
        assert_eq!(said(&[]), [(50, 50, 0, 1)]);
        assert_eq!(said(&[120.0]), [(50, 170, 120, 2)]);
    }

    #[test]
    fn the_step_is_that_of_most_bars_and_an_opening_is_none() {
        assert_eq!(common(&[200.0, 200.0, 200.0, 140.0, 1200.0]), Some((200.0, 140.0, 200.0)));
        assert_eq!(common(&[]), None);
    }
}
