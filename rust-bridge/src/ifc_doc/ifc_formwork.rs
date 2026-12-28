// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `formwork {storey?}`: how many square metres of boards the concrete of a model needs, element by element.
//!
//! Boards stand where fresh concrete meets the air: at the sides and at the lower faces. Where concrete meets concrete there are
//! none, on the ground there are none under it, and a face that looks up is levelled by hand. So the sides of a column count to
//! the beam or the slab over it, those of a beam to the slab, the lower face of a slab without its beams and columns, of a
//! raft and a footing the sides alone. A face that two bodies share, for they are drawn through one another, counts once: with
//! the slab before the beam, the beam before the column, the column before the wall.
//!
//! Every face is taken as it is: a plane, what of it other bodies cover is cut away, the rest is measured.

use std::collections::{BTreeMap, HashMap};

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use ifc::EntityId;
use serde_json::{json, Value as J};

use super::ifc_bar_lie::{Cast, Lying};
use super::ifc_drawings::STANDS;
use super::ifc_bar_region::Frame;
use super::ifc_edit::guid;
use super::ifc_pour::Stage;
use super::ifc_report::r3;
use super::ifc_skin::{cut, faces, fine, neighbours, own, rank, volume, Flat, FAR, FINE, IP};
use super::ifc_takeoff::Reader;
use super::*;
use crate::refusal::Refusal;
use crate::sheet::forms::{Cut, Form, Row};
use crate::sheet::place::{grow, Box4, Shape, NOTHING};
use crate::sheet::scheme::{bounds, Item, Scheme};
use crate::solids::{cross, P};

/// So far before a face something is looked for that covers it, metres.
const TOUCH: f64 = 0.001;
/// A face that looks down more than this is a lower one, one that looks up more than this needs no boards.
const LEANS: f64 = 0.5;

/// The boards of one element, square metres.
#[derive(Clone, Debug, Default)]
pub(super) struct Boards {
    pub id: Option<EntityId>,
    pub kind: &'static str,
    /// Under it.
    pub soffit: f64,
    /// At its sides.
    pub side: f64,
    /// The concrete that is poured into them, cubic metres: a place that two bodies fill is counted once.
    pub concrete: f64,
}

impl Boards {
    pub fn area(&self) -> f64 {
        self.soffit + self.side
    }
}

const PLATES: &[&str] = &["slab", "roof", "raft"];

/// The faces of one body among the others that boards stand at, and whether they are under it. `casts` say what each of them is
/// on a drawing.
pub(super) fn boarded(i: usize, casts: &[(&Cast, &'static str)]) -> Vec<(Flat, bool)> {
    let (c, kind) = casts[i];
    let mut out = Vec::new();
    let on_ground = ["raft", "footing", "grade"].contains(&kind);
    if kind == "pile" {
        return out;
    }
    // an element may be of several bodies, and where these touch there are no boards either
    let several = bodies_in(&c.solid.tris) > 1;
    let around = c.solid.cube.grown(2.0 * TOUCH);
    let near: Vec<usize> = (0..casts.len()).filter(|j| *j != i && casts[*j].0.solid.cube.meets(&around)).collect();
    for (f, flat) in faces(&c.solid.tris) {
        let n = f.n;
        // what stands stands on something, whether the model has it or not; over an opening in a wall there are boards
        let foot = STANDS.contains(&kind) && f.o[2] < c.solid.cube.lo[2] + 0.005;
        if n[2] > LEANS || (on_ground || foot) && n[2] < -LEANS {
            continue;
        }
        let mut over: Vec<Vec<IP>> = if several { cut(&c.solid.tris, &f, TOUCH) } else { Vec::new() };
        for j in &near {
            let (o, k) = casts[*j];
            over.extend(cut(&o.solid.tris, &f, TOUCH));
            if (rank(k), *j) < (rank(kind), i) {
                over.extend(cut(&o.solid.tris, &f, -TOUCH));
            }
        }
        let shapes = flat.overlay(&over, OverlayRule::Difference, FillRule::NonZero);
        if !shapes.is_empty() {
            out.push((Flat { f, shapes, of: None }, n[2] < -LEANS));
        }
    }
    out
}

/// How many bodies there are among triangles: those of one share their corners.
fn bodies_in(tris: &[[P; 3]]) -> usize {
    let mut at: HashMap<[u64; 3], usize> = HashMap::new();
    let mut of: Vec<usize> = (0..tris.len()).collect();
    fn top(of: &mut [usize], mut i: usize) -> usize {
        while of[i] != i {
            of[i] = of[of[i]];
            i = of[i];
        }
        i
    }
    for (i, t) in tris.iter().enumerate() {
        for p in t {
            let first = *at.entry(p.map(|x| (x + 0.0).to_bits())).or_insert(i);
            let (a, b) = (top(&mut of, first), top(&mut of, i));
            of[a.max(b)] = a.min(b);
        }
    }
    (0..tris.len()).filter(|i| of[*i] == *i).count()
}

/// How much of such faces is on one side of some planes: under it, and at its sides.
pub(super) fn measured(faces: &[(Flat, bool)], planes: &[(P, f64)]) -> (f64, f64) {
    let mut out = (0.0, 0.0);
    for (f, under) in faces {
        // a level face is on one side of a level plane, or on the other
        let a = f.within(planes).map_or(0.0, |f| f.area());
        if *under { out.0 += a } else { out.1 += a }
    }
    out
}

/// The planes between two heights.
pub(super) fn between(lo: f64, hi: f64) -> Vec<(P, f64)> {
    let mut out = Vec::new();
    if hi.is_finite() {
        out.push(([0.0, 0.0, 1.0], hi));
    }
    if lo.is_finite() {
        out.push(([0.0, 0.0, -1.0], -lo));
    }
    out
}

/// Whether a model has concrete at all. The bodies of a large one take their time: nothing is read where there is none.
pub(super) fn has_concrete(r: &Reader) -> bool {
    let ids = |class: &str| super::ifc_penetration::ids_of(r.m, r.schema, class);
    !ids("IfcReinforcingElement").is_empty() || ids("IfcElement").into_iter().any(|id| matches!(r.kind(id), Some("pile" | "footing")) || super::ifc_concrete::classed(r, id))
}

/// The boards of one body.
fn boards(i: usize, casts: &[(&Cast, &'static str)], planes: &[(P, f64)]) -> Boards {
    let (soffit, side) = measured(&boarded(i, casts), planes);
    Boards { id: Some(casts[i].0.id), kind: casts[i].1, soffit, side, concrete: 0.0 }
}

/// The outlines that runs in a plane make together.
pub(super) fn union(runs: &Vec<Vec<IP>>) -> Vec<Vec<Vec<IP>>> {
    let none: Vec<Vec<IP>> = Vec::new();
    runs.overlay(&none, OverlayRule::Union, FillRule::NonZero)
}

/// Outlines in millimetres.
fn shapes(list: Vec<Vec<Vec<IP>>>) -> Vec<Shape> {
    let k = 1000.0 / FINE;
    list.into_iter().map(|s| s.into_iter().map(|l| l.iter().map(|p| [p.x as f64 * k, p.y as f64 * k]).collect()).collect()).collect()
}

/// The place across a plan where a section says most: through openings and across beams, never along one. `across`: which
/// coordinate the place is on; `not`: where joints are, for one line is not to stand on another.
fn best_cut(s: &Scheme, across: usize, not: &[f64]) -> Option<f64> {
    let along = 1 - across;
    let boxes: Vec<(&str, Box4)> = s.items.iter().flat_map(|x| x.shapes.iter().map(|q| (x.kind, bounds(std::slice::from_ref(q))))).collect();
    let holes: Vec<Box4> = s.items.iter().filter(|x| PLATES.contains(&x.kind)).flat_map(|x| x.shapes.iter().flat_map(|q| q[1..].iter().map(|l| bounds(&[vec![l.clone()]])))).collect();
    let mut whole = NOTHING;
    boxes.iter().for_each(|b| [[b.1[0], b.1[1]], [b.1[2], b.1[3]]].into_iter().for_each(|p| grow(&mut whole, p)));
    let long = whole[along + 2] - whole[along];
    let middle = |b: &Box4| (b[across] + b[across + 2]) / 2.0;
    let mut at: Vec<f64> = boxes.iter().map(|b| middle(&b.1)).chain(holes.iter().map(middle)).collect();
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    let whole_things = at.len();
    // and between any two of them
    at.extend(at.clone().windows(2).flat_map(|w| [0.35, 0.5].map(|t| w[0] + (w[1] - w[0]) * t)));
    let worth = |c: f64| -> f64 {
        let through = |b: &Box4| b[across] + 30.0 < c && c < b[across + 2] - 30.0;
        let far = |b: &Box4| (b[along + 2] - b[along]) / long.max(1.0);
        let beams = boxes.iter().filter(|(_, b)| b[across] - 30.0 < c && c < b[across + 2] + 30.0).map(|(kind, b)| match *kind {
            "beam" | "member" | "wall" if b[along + 2] - b[along] > b[across + 2] - b[across] => -4.0,
            "beam" | "member" | "grade" | "footing" => 2.0,
            "slab" | "roof" | "raft" => 3.0 * far(b),
            "stair" => 2.0,
            "wall" => 0.5,
            _ => 0.0,
        }).sum::<f64>();
        beams + 4.0 * holes.iter().filter(|b| through(b)).count() as f64
    };
    let centre = middle(&whole);
    // the middle of a thing before a place beside it
    let beside = |c: f64| if not.iter().any(|x| (x - c).abs() < 500.0) { -100.0 } else { 0.0 };
    at.into_iter().enumerate().map(|(i, c)| (worth(c) + beside(c) + if i < whole_things { 0.5 } else { 0.0 }, c)).max_by(|a, b| a.0.total_cmp(&b.0).then((b.1 - centre).abs().total_cmp(&(a.1 - centre).abs()))).map(|x| x.1)
}

impl IfcDoc {
    /// The formwork drawings: what is in the ground, and each storey with what stands under its floor.
    pub(super) fn forms(&self, r: &Reader, lying: &Lying, schemes: &[Scheme], turn: f64, embeds: &[(String, f64, crate::sheet::embeds::Cast)]) -> Vec<Form> {
        let casts = self.concrete_of(r, lying);
        let measured: Vec<Boards> = (0..casts.len()).map(|i| boards(i, &casts, &[])).collect();
        let near = neighbours(&casts, 0.01);
        let skins: Vec<_> = (0..casts.len()).map(|i| own(i, &casts, &near)).collect();
        let up = |z: f64| Some(([0.0, 0.0, 1.0], z));
        let by: BTreeMap<String, usize> = casts.iter().enumerate().filter_map(|(i, c)| Some((guid(&self.model, self.schema, c.0.id)?, i))).collect();
        let mut out: Vec<Form> = Vec::new();
        for s in schemes.iter().filter(|s| s.what != "piles") {
            let copy = |x: &Item, under: bool| Item { piece: x.piece, guids: x.guids.clone(), kind: x.kind, shapes: x.shapes.clone(), under, low: x.low, high: x.high };
            let new = |items: Vec<Item>| Scheme { what: s.what, storey: s.storey, level: s.level, items, below: Vec::new(), axes: s.axes.iter().map(|a| crate::plan_sheet::Axis { tag: a.tag.clone(), points: a.points.clone() }).collect(), nodes: Vec::new() };
            match out.last_mut().filter(|o| s.what == "floor" && s.storey.is_some() && o.scheme.storey == s.storey) {
                // the posts of a storey are under its floor
                Some(o) => {
                    let mut items: Vec<Item> = o.scheme.items.iter().map(|x| copy(x, true)).collect();
                    items.extend(s.items.iter().map(|x| copy(x, x.under)));
                    o.scheme = new(items);
                }
                None => out.push(Form { scheme: new(s.items.iter().map(|x| copy(x, x.under)).collect()), cuts: Vec::new(), rows: Vec::new(), joints: Vec::new(), pours: Vec::new(), embeds: Vec::new() }),
            }
        }
        // what is under a foundation slab is not seen
        for f in out.iter_mut().filter(|f| f.scheme.what == "base") {
            let rafts: Vec<(Box4, f64)> = f.scheme.items.iter().filter(|x| x.kind == "raft").map(|x| (bounds(&x.shapes), x.low)).collect();
            for x in f.scheme.items.iter_mut().filter(|x| x.kind != "raft") {
                let b = bounds(&x.shapes);
                x.under = rafts.iter().any(|(r, low)| x.low < low - 0.02 && x.high < low + 0.02 && r[0] < b[0] + 1.0 && r[1] < b[1] + 1.0 && r[2] > b[2] - 1.0 && r[3] > b[3] - 1.0);
            }
        }
        let (sin, cos) = crate::exact::sin_cos(turn);
        let (x, y) = ([cos, sin, 0.0], [-sin, cos, 0.0]);
        // a post that goes through several floors is cast up to each of them: what of it belongs to which storey
        let stages = super::ifc_pour::Stages::of(self.storeys(r), &casts);
        let plan = super::ifc_pour::Plan::of(r, casts.clone(), self.storeys(r));
        for f in &mut out {
            // ---- what of it is poured at one go
            let on = |p: P| [crate::solids::dot(p, x) * 1000.0, crate::solids::dot(p, y) * 1000.0];
            let here: Vec<Stage> = match (f.scheme.what, f.scheme.storey) {
                ("base", _) => vec![Stage::Base],
                (_, Some(n)) => vec![Stage::Posts(n), Stage::Floor(n)],
                _ => Vec::new(),
            };
            for (j, joint) in plan.joints.iter().enumerate().filter(|(j, _)| plan.of[*j].is_some_and(|s| here.contains(&s))) {
                let Some(ends) = plan.line(j) else { continue };
                f.joints.push(crate::sheet::forms::Joint { name: joint.name.clone(), ends: ends.map(on), parts: !plan.idle.contains(&j) });
            }
            for (k, p) in plan.pours.iter().enumerate().filter(|(_, p)| here.contains(&p.stage)) {
                let same: Vec<usize> = (0..plan.pours.len()).filter(|n| plan.pours[*n].stage == p.stage).collect();
                f.pours.push(crate::sheet::forms::Pour {
                    no: k + 1,
                    what: match p.stage { Stage::Posts(_) => "posts", Stage::Floor(_) if p.parts.iter().any(|i| plan.casts[plan.parts[*i].cast].1 == "stair") => "floor_stair", Stage::Floor(_) => "floor", _ => "base" },
                    part: (same.len() > 1).then(|| (same.iter().position(|n| *n == k).unwrap_or(0) + 1, same.len())),
                    volume: p.parts.iter().map(|i| plan.concrete(&plan.parts[*i])).sum(),
                    ends: plan.stop_ends(k),
                    at: if same.len() > 1 { plan.places(k).into_iter().map(on).collect() } else { Vec::new() },
                    after: plan.after(k).into_iter().map(|n| n + 1).collect(),
                });
            }
            let band = f.scheme.storey.map_or((f64::NEG_INFINITY, f64::INFINITY), |n| stages.band(n));
            // ---- what is cast in: of a post what is in this storey
            let mine = |x: &(String, f64, crate::sheet::embeds::Cast)| f.scheme.items.iter().any(|i| i.guids.contains(&x.0) && (!STANDS.contains(&i.kind) || x.1 >= band.0 - 0.001 && x.1 < band.1 - 0.001 || f.scheme.storey.is_none()));
            f.embeds = embeds.iter().filter(|x| mine(x)).map(|x| x.2.clone()).collect();
            // ---- what it takes
            for i in &f.scheme.items {
                let part = |c: usize| -> Option<(f64, f64)> {
                    let (lo, hi) = casts[c].0.span([0.0, 0.0, 1.0]);
                    let (a, b) = (lo.max(band.0), hi.min(band.1));
                    (STANDS.contains(&i.kind) && (a > lo + 0.02 || b < hi - 0.02)).then_some((a, b))
                };
                let of: Vec<usize> = i.guids.iter().filter_map(|g| by.get(g).copied()).filter(|c| part(*c).is_none_or(|p| p.1 - p.0 > 0.02) && !super::ifc_concrete::precast(r.m, r.schema, casts[*c].0.id)).collect();
                if of.is_empty() {
                    continue;
                }
                let high = of.iter().filter_map(|c| part(*c)).map(|p| ((p.1 - p.0) * 1000.0).round()).reduce(f64::max);
                let n = f.rows.iter().position(|r| r.piece == i.piece && r.high == high).unwrap_or_else(|| {
                    f.rows.push(Row { piece: i.piece, high, count: 0, soffit: 0.0, side: 0.0, volume: 0.0 });
                    f.rows.len() - 1
                });
                let row = &mut f.rows[n];
                row.count += 1;
                for c in of {
                    let (b, poured) = match part(c) {
                        Some(p) => (boards(c, &casts, &between(p.0, p.1)), volume(&skins[c], up(p.1)) - volume(&skins[c], up(p.0))),
                        None => (measured[c].clone(), volume(&skins[c], None)),
                    };
                    row.soffit += b.soffit;
                    row.side += b.side;
                    row.volume += poured;
                }
            }
            f.rows.sort_by_key(|r| r.piece);
            // ---- where it is cut
            let mine: Vec<(&Cast, bool, bool)> = f.scheme.items.iter().flat_map(|i| i.guids.iter().filter_map(|g| by.get(g).map(|c| (casts[*c].0, STANDS.contains(&i.kind), i.kind == "stair")))).collect();
            let up = |c: &Cast| { let (lo, hi) = c.span([0.0, 0.0, 1.0]); (lo.max(band.0), hi.min(band.1)) };
            for along in [true, false] {
                let i = usize::from(along);
                let not: Vec<f64> = f.joints.iter().filter(|j| (j.ends[0][i] - j.ends[1][i]).abs() < 5.0).map(|j| j.ends[0][i]).collect();
                let Some(at) = best_cut(&f.scheme, i, &not) else { continue };
                let u = if along { x } else { y };
                let frame = Frame { o: [0.0; 3], u, v: [0.0, 0.0, 1.0], n: cross(u, [0.0, 0.0, 1.0]) };
                let h = if along { -at } else { at } / 1000.0;
                let runs = |steps: bool| -> Vec<Vec<IP>> { mine.iter().filter(|x| steps || !x.2).flat_map(|(c, stands, _)| {
                    let l = cut(&c.solid.tris, &frame, h);
                    if !stands || l.is_empty() {
                        return l;
                    }
                    let (lo, hi) = up(c);
                    let part = vec![[[-FAR, lo], [FAR, lo], [FAR, hi], [-FAR, hi]].map(fine).to_vec()];
                    l.overlay(&part, OverlayRule::Intersect, FillRule::EvenOdd).into_iter().flatten().collect()
                }).collect() };
                let none: Vec<Vec<IP>> = Vec::new();
                let joined = runs(true).overlay(&none, OverlayRule::Union, FillRule::NonZero);
                // the steps of a stair give no heights
                let level = shapes(runs(false).overlay(&none, OverlayRule::Union, FillRule::NonZero));
                // what stands behind is seen where nothing is cut before it
                let behind: Vec<Vec<IP>> = mine.iter().filter(|(c, stands, _)| *stands && c.span(frame.n).1 < h && up(c).1 > up(c).0).map(|(c, _, _)| {
                    let ((a, b), (lo, hi)) = (c.span(u), up(c));
                    [[a, lo], [b, lo], [b, hi], [a, hi]].map(fine).to_vec()
                }).collect();
                let flat: Vec<Vec<IP>> = joined.iter().flatten().cloned().collect();
                let seen = behind.overlay(&flat, OverlayRule::Difference, FillRule::NonZero);
                if !joined.is_empty() {
                    let behind = shapes(seen);
                    f.cuts.push(Cut { at, along, levels: crate::sheet::forms::levels(&level, &behind), shapes: shapes(joined), behind });
                }
            }
        }
        out
    }

    /// The boards of every body of concrete.
    pub(super) fn boards(&self, r: &Reader) -> Result<(Vec<Boards>, J), ApiErr> {
        if !has_concrete(r) {
            return Ok((Vec::new(), json!([])));
        }
        let lying = Lying::read(self, r)?;
        let casts = self.concrete_of(r, &lying);
        let near = neighbours(&casts, 0.01);
        let unsaid = super::ifc_drawings::of_nothing(r, &lying.casts, &casts);
        Ok(((0..casts.len()).filter(|i| !super::ifc_concrete::precast(r.m, r.schema, casts[*i].0.id)).map(|i| Boards { concrete: volume(&own(i, &casts, &near), None), ..boards(i, &casts, &[]) }).collect(), unsaid))
    }

    pub(crate) fn op_formwork(&self, v: &J) -> Result<J, ApiErr> {
        let (m, schema) = (&self.model, self.schema);
        let r = Reader::new(m, schema, false)?;
        let want = v.get("storey").and_then(J::as_str).filter(|s| !s.is_empty());
        let storey = |id: EntityId| r.storey(id);
        let called = |s: EntityId| (guid(m, schema, s), super::ifc_mep::name_of(m, schema, s));
        if let Some(w) = want {
            if !super::ifc_penetration::ids_of(m, schema, "IfcBuildingStorey").into_iter().map(called).any(|(g, n)| g.as_deref() == Some(w) || n.as_deref() == Some(w)) {
                return Err(Refusal::bad("param_bad_value", format!("\"storey\": the model has no storey {w}")).param("storey").into());
            }
        }
        let (all, unsaid) = self.boards(&r)?;
        let mut by: BTreeMap<(usize, &str), (usize, f64, f64, f64)> = BTreeMap::new();
        let mut list = Vec::new();
        for b in &all {
            let Some(id) = b.id else { continue };
            let at = storey(id).map(called);
            if want.is_some_and(|w| !at.as_ref().is_some_and(|(g, n)| g.as_deref() == Some(w) || n.as_deref() == Some(w))) {
                continue;
            }
            let e = by.entry((rank(b.kind), b.kind)).or_default();
            *e = (e.0 + 1, e.1 + b.soffit, e.2 + b.side, e.3 + b.concrete);
            list.push(json!({"guid": guid(m, schema, id), "name": self.name_of(id), "kind": b.kind, "storey": at.and_then(|a| a.1), "area": r3(b.area()), "soffit": r3(b.soffit), "side": r3(b.side), "concrete": r3(b.concrete)}));
        }
        let kinds: Vec<J> = by.iter().map(|((_, k), (n, a, b, c))| json!({"kind": k, "count": n, "area": r3(a + b), "soffit": r3(*a), "side": r3(*b), "concrete": r3(*c)})).collect();
        let sum = |of: fn(&(usize, f64, f64, f64)) -> f64| r3(by.values().map(of).sum::<f64>());
        Ok(json!({"area": sum(|x| x.1 + x.2), "soffit": sum(|x| x.1), "side": sum(|x| x.2), "concrete": sum(|x| x.3), "count": list.len(), "kinds": kinds, "elements": list, "no_material": unsaid}))
    }
}

#[cfg(test)]
mod tests {
    use super::super::ifc_skin::tests::brick;
    use super::*;

    #[test]
    fn a_small_frame_is_as_it_is_counted_by_hand() {
        // two posts 0.3 by 0.3 and 3 m high on a footing, a beam 0.3 by 0.5 over them whose top is that of the slab, a slab 0.2
        // thick and 6 by 4 with an opening 1 by 1; the beam goes on into the posts and into the slab, as it is drawn
        let foot = brick([-1.0, -1.0, -0.4], [6.0, 1.3, 0.0]);
        let posts = [brick([0.0, 0.0, 0.0], [0.3, 0.3, 3.0]), brick([5.0, 0.0, 0.0], [5.3, 0.3, 3.0])];
        let beam = brick([0.0, 0.0, 2.5], [5.3, 0.3, 3.0]);
        let slab = [brick([-0.5, -0.5, 2.8], [5.5, 2.0, 3.0]), brick([-0.5, 2.0, 2.8], [2.0, 3.0, 3.0]), brick([3.0, 2.0, 2.8], [5.5, 3.0, 3.0]), brick([-0.5, 3.0, 2.8], [5.5, 3.5, 3.0])];
        let mut casts: Vec<(&Cast, &'static str)> = vec![(&foot, "footing"), (&posts[0], "column"), (&posts[1], "column"), (&beam, "beam")];
        casts.extend(slab.iter().map(|s| (s, "slab")));
        let of: Vec<Boards> = (0..casts.len()).map(|i| boards(i, &casts, &[])).collect();
        let near = |x: f64, want: f64| assert!((x - want).abs() < 1e-3, "{x} and not {want}");
        // the footing: its sides, for it stands on the ground
        near(of[0].side, 2.0 * (7.0 + 2.3) * 0.4);
        near(of[0].soffit, 0.0);
        // a post: its perimeter up to the lower face of the beam, nothing under it; three of its sides go up into the beam
        for b in &of[1..3] {
            near(b.side, 4.0 * 0.3 * 2.5);
            near(b.soffit, 0.0);
        }
        // the beam: its bottom between the posts, its sides and its ends under the slab
        near(of[3].soffit, 0.3 * 4.7);
        near(of[3].side, 2.0 * 5.3 * 0.3 + 2.0 * 0.3 * 0.3);
        // the slab: its bottom without the beam and the opening, its edges round it and in the opening, none where its parts meet
        near(of[4..].iter().map(|b| b.soffit).sum(), 6.0 * 4.0 - 1.0 - 5.3 * 0.3);
        near(of[4..].iter().map(|b| b.side).sum(), (2.0 * (6.0 + 4.0) + 4.0) * 0.2);
        // an element of two bodies: a beam and a ledge at its side, as deep as it. Where they touch there are no boards
        let (long, ledge) = (brick([0.0, 0.0, -0.5], [3.6, 0.25, -0.1]), brick([0.8, 0.25, -0.5], [1.1, 0.475, -0.1]));
        let two = Cast { id: long.id, kind: long.kind, solid: crate::solids::Solid { cube: long.solid.cube.with(&ledge.solid.cube), closed: true, tris: [long.solid.tris.clone(), ledge.solid.tris].concat() }, volume: 0.0 };
        near(boards(0, &[(&two, "grade")], &[]).side, (2.0 * (3.6 + 0.25) + 2.0 * 0.225) * 0.4);
        // of a post only what is lower than 1 m
        near(boards(1, &casts, &between(0.0, 1.0)).side, 1.2);
    }
}
