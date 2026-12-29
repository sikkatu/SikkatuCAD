// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What the drawings of the reinforcement show: each element of concrete that has bars, laid flat as it is drawn (its outline,
//! what stands beside it, its bars), elements that are alike as one mark. Beams in one line are one element: bars go through
//! all of them. Everything is read from the bodies and the bars as they lie; how they came there is not asked.
//!
//! `sheet/steel.rs` puts it on paper.

use std::collections::{BTreeMap, BTreeSet};

use ifc::EntityId;
use serde_json::Value as J;

use super::ifc_bar_lie::{Cast, Form, Lying, Rod};
use super::ifc_bar_region::{frame_of, slice, Frame, Region};
use super::ifc_edit::{guid, is_a};
use super::ifc_plan::{shadow, Plane};
use super::ifc_takeoff::Reader;
use super::*;
use crate::plan_sheet::Axis;
use crate::sheet::place::{Shape, P2};
use crate::sheet::embeds::{self, Embeds};
use crate::sheet::forms::Form as Formwork;
use crate::sheet::nodes::Node;
use crate::sheet::scheme::{Item, Scheme};
use crate::sheet::steel::{Bars, Drawn, Piece, Seen, View, What, Zone};
use crate::solids::{add, cross, dot, mul, sub, unit, P};

const UP: P = [0.0, 0.0, 1.0];
/// Places nearer than this are one place, in millimetres: hands draw no better.
pub(super) const ONE: f64 = 3.0;
/// Two steps that differ by less are one step.
pub(super) const STEP: f64 = 6.0;
/// The bars of the two faces of a wall stand in front of one another when they are no further apart.
const TWIN: f64 = 40.0;
/// Two bars further apart are not a row.
const APART: f64 = 700.0;
/// Bars this near to the plane of a section are seen in it.
const SEEN: f64 = 30.0;
/// So much of what stands beside an element is shown.
const AROUND: f64 = 250.0;

/// A plate that looks up more than this lies, any other stands.
pub(super) const LYING: f64 = 0.5;

/// So high over the floor what stands is cut, metres.
pub(super) const CUT: f64 = 1.2;
/// What is no higher than this over a floor belongs to what is under it.
pub(super) const OVER: f64 = 1.0;
/// The kinds in the ground, those that stand and those that lie.
pub(super) const BASE: &[&str] = &["pile", "footing", "raft", "grade"];
pub(super) const STANDS: &[&str] = &["column", "wall"];
const LIES: &[&str] = &["beam", "member", "slab", "roof", "stair"];

/// Where what stands is cut to be shown on a floor. `next`: the floor over it. Between two that are near to one another the cut is
/// half way up, not in what stands on the upper one; a short post is cut in its middle.
pub(super) fn cut_at(c: &Cast, floor: f64, next: f64) -> Option<f64> {
    let (lo, hi) = (c.solid.cube.lo[2], c.solid.cube.hi[2]);
    let (z, middle) = (floor + CUT.min((next - floor) / 2.0), (lo + hi) / 2.0);
    if lo < z && hi > z { Some(z) } else { (hi - lo < CUT + 0.3 && middle > floor - 0.5 && middle < z + 0.5).then_some(middle) }
}

/// A direction without the right angles in it, from -45 to 45 degrees.
fn square(a: f64) -> f64 {
    let q = std::f64::consts::FRAC_PI_2;
    let a = a - (a / q).round() * q;
    if a.abs() < 0.002 { 0.0 } else { a }
}

pub(super) fn mm(x: f64) -> f64 {
    x * 1000.0
}

/// The kinds of elements in the order of the drawings, from the ground up, and the letters of their marks: those of
/// ГОСТ 23009-2016 with the letter of what is cast on the site (ГОСТ 21.501-2018, 4.6), and those for the other languages.
pub(super) const ORDER: &[(&str, &str, &str)] = &[
    ("pile", "См", "P"), ("footing", "Фм", "F"), ("raft", "ФПм", "FS"), ("grade", "ФБм", "GB"), ("column", "Км", "C"), ("wall", "СТм", "W"), ("beam", "Бм", "B"), ("member", "Бм", "B"), ("slab", "Пм", "S"), ("roof", "Пм", "S"), ("stair", "ЛМм", "ST"),
];

/// An element as it is drawn: one body, or beams in a line.
pub(super) struct Unit<'a> {
    pub kind: &'static str,
    pub casts: Vec<&'a Cast>,
    pub rods: Vec<&'a Rod>,
    pub form: Form,
}

/// A bar on a view, in millimetres: how far each of its points is before the plane.
pub(super) struct Flat<'a> {
    pub rod: &'a Rod,
    pub pos: usize,
    pub pts: Vec<[f64; 3]>,
}

pub(super) struct Maker<'a> {
    pub doc: &'a IfcDoc,
    pub lying: &'a Lying<'a>,
    pub joints: Vec<super::ifc_joint::Joint>,
    /// The number of a position by the bar.
    pub marks: Vec<String>,
    /// What is cast into the concrete, and the mark of each.
    pub embeds: &'a [(super::ifc_embed::Embed, String, usize)],
}

/// An element that is drawn like others: the place of its kind, the drawing, and the bodies of each of them.
struct Alike<'a> {
    at: usize,
    piece: Piece,
    look: Look,
    /// Its piles are driven.
    driven: bool,
    /// The mark that the model gives it.
    given: Option<String>,
    units: Vec<Vec<&'a Cast>>,
}

/// How an element looks from a side that it may be drawn from.
pub(super) struct Look {
    text: String,
    seen: Vec<Seen>,
    views: Vec<View>,
}

impl IfcDoc {
    /// The elements with bars as they are drawn, from the ground up, and with `layouts` those of concrete without bars and the
    /// schemes of where all of them stand. `schedule`: the reply of `rebar_schedule`.
    pub(super) fn pieces(&self, schedule: &J, layouts: bool, forms: bool, lang: &str) -> Result<(Vec<Piece>, Vec<Scheme>, Vec<Formwork>, Embeds, Vec<Node>), ApiErr> {
        let r = Reader::new(&self.model, self.schema, false)?;
        let lying = Lying::read(self, &r)?;
        let (embeds, kinds) = self.embeds_of(&lying.casts, lang);
        let marks = lying.steel.positions.iter().map(|p| p.mark.clone()).collect();
        let m = Maker { doc: self, lying: &lying, marks, joints: super::ifc_joint::joints(&self.model, self.schema), embeds: &embeds };
        let mut out: Vec<Alike> = Vec::new();
        for u in m.units(layouts.then_some(&r)) {
            let Some((mut piece, looks)) = m.piece(&r, &u, schedule) else { continue };
            let driven = u.casts.iter().any(|c| self.driven(c.id));
            let at = ORDER.iter().position(|o| o.0 == u.kind).unwrap_or(ORDER.len());
            let given = self.given_mark(&piece.guids);
            let kin = |o: &Alike| o.at == at && o.given == given && o.piece.idle == piece.idle && o.driven == driven && o.piece.concrete == piece.concrete;
            // the one that looks the same from the same side; or from any side, to 10 mm
            let close = |o: &Alike| looks.iter().position(|l| l.seen.len() == o.look.seen.len() && l.seen.iter().zip(&o.look.seen).all(|(a, b)| a.close(b)));
            let found = out.iter().position(|o| kin(o) && o.look.text == looks[0].text).map(|i| (i, 0)).or_else(|| out.iter().enumerate().find_map(|(i, o)| Some((i, if kin(o) { close(o)? } else { return None }))));
            let mut looks = looks;
            // what the model gives one mark may be the left and the right one of a pair: each view as it is, or as in a mirror
            let paired = |a: &Seen, b: &Seen| a.close(b).then_some(false).or_else(|| a.mirrored().close(b).then_some(true));
            let pair = |o: &Alike| looks.iter().enumerate().find_map(|(i, l)| {
                let turned: Vec<bool> = if l.seen.len() == o.look.seen.len() { l.seen.iter().zip(&o.look.seen).map_while(|(a, b)| paired(a, b)).collect() } else { return None };
                (turned.len() == l.seen.len()).then_some((i, turned))
            });
            let mirror = if found.is_none() && given.is_some() { out.iter().enumerate().find_map(|(i, o)| if kin(o) { pair(o).map(|p| (i, p)) } else { None }) } else { None };
            if let Some(side @ 1..) = found.map(|f| f.1).or(mirror.as_ref().map(|m| m.1.0)) {
                piece.views = std::mem::take(&mut looks[side].views);
            }
            if let Some((_, (_, turned))) = &mirror {
                piece.mirrored = 1;
                piece.views.iter_mut().zip(turned).filter(|v| *v.1).for_each(|v| v.0.turn_over());
            }
            match found.map(|f| f.0).or(mirror.map(|m| m.0)).map(|i| &mut out[i]) {
                Some(o) => {
                    o.units.push(u.casts);
                    let o = (o.at, &mut o.piece);
                    o.1.count += 1;
                    o.1.mirrored += piece.mirrored;
                    o.1.guids.extend(piece.guids);
                    o.1.bars.extend(piece.bars);
                    o.1.names.extend(piece.names);
                    for (a, b) in o.1.views.iter_mut().zip(piece.views) {
                        if a.levels.iter().zip(&b.levels).any(|(x, y)| (x.1 - y.1).abs() > 0.0005) {
                            a.levels.clear();
                        }
                        same_bars(a, &b);
                    }
                }
                None => out.push(Alike { at, piece, look: looks.swap_remove(0), driven, given, units: vec![u.casts] }),
            }
        }
        // those that nobody draws come last, so that the marks of the others go on without gaps
        out.sort_by_key(|a| (a.piece.idle, a.at));
        // the marks: what the model says, or letters and a number
        let mut all_given: BTreeMap<String, usize> = BTreeMap::new();
        out.iter().filter_map(|o| o.given.clone()).for_each(|t| *all_given.entry(t).or_insert(0) += 1);
        let mut n: BTreeMap<&str, usize> = BTreeMap::new();
        let mut pieces: Vec<Piece> = Vec::new();
        let mut places: Vec<Vec<Vec<&Cast>>> = Vec::new();
        for Alike { at, piece: mut p, units, given, .. } in out {
            let russian = crate::sheet::form::tongue(lang) == "ru";
            let letters = match ORDER.get(at) {
                // not cast on the site: the works make it
                Some(_) if russian && units.iter().flatten().any(|c| self.driven(c.id)) => "Св",
                o => o.map_or("M", |o| if russian { o.1 } else { o.2 }),
            };
            places.push(units);
            p.same_mark = given.clone().filter(|t| all_given.get(t).is_some_and(|n| *n > 1));
            p.mark = match given {
                // the bars of some with the mark are others: they have to be told apart, and the mark has to be found all the same
                Some(t) if !pieces.iter().any(|o| o.mark == t) => t,
                Some(t) => ('a'..='z').map(|c| format!("{t}{c}")).find(|t| !all_given.contains_key(t) && !pieces.iter().any(|o| o.mark == *t)).unwrap_or(t),
                None => loop {
                    let k = n.entry(letters).or_insert(0);
                    *k += 1;
                    let t = format!("{letters}{k}");
                    if !all_given.contains_key(&t) && !pieces.iter().any(|o| o.mark == t) {
                        break t;
                    }
                },
            };
            p.names.sort_by_cached_key(|n| super::ifc_takeoff::natural(n));
            p.names.dedup();
            pieces.push(p);
        }
        if !layouts {
            return Ok((pieces, Vec::new(), Vec::new(), Embeds { kinds, spots: Vec::new() }, Vec::new()));
        }
        let (mut schemes, turn) = self.schemes(&r, &lying, &pieces, &places);
        let plane = Plane::of(turn);
        let (spots, there) = self.spots(&embeds, &lying, &pieces, schemes.first().map_or(&[][..], |s| &s.axes), &plane);
        let forms = if forms { self.forms(&r, &lying, &schemes, turn, &there) } else { Vec::new() };
        let nodes = self.nodes(&r, &lying, &mut schemes, &plane);
        Ok((pieces, schemes, forms, Embeds { kinds, spots }, nodes))
    }

    /// What is cast into the concrete with the mark and the kind of each, and the kinds.
    pub(super) fn embeds_of(&self, casts: &[Cast], lang: &str) -> (Vec<(super::ifc_embed::Embed, String, usize)>, Vec<embeds::Kind>) {
        let mut kinds: Vec<embeds::Kind> = Vec::new();
        let mut out = Vec::new();
        for e in super::ifc_embed::embeds(&self.model, self.schema, casts) {
            let mark = e.mark(lang);
            let k = kinds.iter().position(|k| k.mark == mark && k.bolt == e.bolt && (k.mass - e.mass).abs() < 0.01).unwrap_or_else(|| {
                kinds.push(e.kind(&mark));
                kinds.len() - 1
            });
            kinds[k].count += 1;
            out.push((e, mark, k));
        }
        (out, kinds)
    }

    /// Where each embedded part goes: for the list of them, from below up, and on the plans, each with what it is in and how high.
    #[allow(clippy::type_complexity)]
    fn spots(&self, all: &[(super::ifc_embed::Embed, String, usize)], lying: &Lying, pieces: &[Piece], axes: &[Axis], plane: &Plane) -> (Vec<embeds::Spot>, Vec<(String, f64, embeds::Cast)>) {
        let flat = Frame { o: [0.0; 3], u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0], n: UP };
        let mut list: Vec<(embeds::Spot, String, embeds::Cast)> = all.iter().filter_map(|(e, mark, kind)| {
            let host = guid(&self.model, self.schema, e.host?)?;
            let at = plane.at(e.f.o[0], e.f.o[1]);
            let body = lying.cast.get(&e.host?).map(|i| &lying.casts[*i]);
            let corner = body.map_or(at, |c| { let mut b = crate::sheet::place::NOTHING; c.solid.tris.iter().flatten().for_each(|p| crate::sheet::place::grow(&mut b, plane.at(p[0], p[1]))); [b[0], b[1]] });
            let from = |i: usize| {
                let mine = axes.iter().filter(|a| if i == 0 { crate::sheet::scheme::upright(a) } else { crate::sheet::scheme::level(a) });
                let near = mine.map(|a| (a.tag.clone(), at[i] - (a.points[0][i] + a.points[1][i]) / 2.0)).min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()));
                near.map_or_else(|| (String::new(), (at[i] - corner[i]).round()), |(t, x)| (t, x.round()))
            };
            let called = pieces.iter().find(|p| p.guids.contains(&host)).map(|p| p.mark.clone()).or_else(|| self.name_of(e.host?)).unwrap_or_default();
            let side = if e.f.n[2] > 0.7 { "top" } else if e.f.n[2] < -0.7 { "bottom" } else { "side" };
            let mut c = cast_of(e, mark, &flat, side == "top");
            c.shape.iter_mut().for_each(|p| *p = plane.at(p[0] / 1000.0, p[1] / 1000.0));
            c.lines.iter_mut().for_each(|(p, q)| (*p, *q) = (plane.at(p[0] / 1000.0, p[1] / 1000.0), plane.at(q[0] / 1000.0, q[1] / 1000.0)));
            Some((embeds::Spot { kind: *kind, guid: e.guid.clone(), host: called, side, from: [from(0), from(1)], level: e.f.o[2] }, host, c))
        }).collect();
        list.sort_by(|a, b| {
            let z = |x: &(embeds::Spot, String, embeds::Cast)| (x.0.level * 10.0).round() as i64;
            let m = |x: &(embeds::Spot, String, embeds::Cast)| x.2.middle();
            z(a).cmp(&z(b)).then(a.0.kind.cmp(&b.0.kind)).then((m(a)[0] / 10.0).round().total_cmp(&(m(b)[0] / 10.0).round())).then(m(a)[1].total_cmp(&m(b)[1]))
        });
        let mut there = Vec::new();
        let spots = list.into_iter().enumerate().map(|(i, (s, host, mut c))| {
            c.no = Some(i + 1);
            there.push((host, s.level, c));
            s
        }).collect();
        (spots, there)
    }

    /// The bodies of concrete, each with what it is on a drawing.
    pub(super) fn concrete_of<'a>(&self, r: &Reader, lying: &'a Lying<'a>) -> Vec<(&'a Cast, &'static str)> {
        concrete_among(r, &lying.casts, &lying.rods.iter().filter_map(|b| b.host).collect())
    }

    /// Where the elements stand: what is in the ground, and for every storey what stands and what lies on it. And how far the
    /// building is turned to lie along the sheet, radians.
    fn schemes(&self, r: &Reader, lying: &Lying, pieces: &[Piece], places: &[Vec<Vec<&Cast>>]) -> (Vec<Scheme>, f64) {
        let (m, schema) = (&self.model, self.schema);
        // the building lies along the sheet
        let axes = &self.axes();
        let walls: Vec<_> = super::ifc_walls::walls_of(m, schema, None, false).into_iter().filter(|w| !w.virt && w.len() > 0.05).collect();
        let along = axes.iter().filter(|a| a.points.len() == 2).map(|a| sub(a.points[1], a.points[0])).max_by(|a, b| crate::solids::len(*a).total_cmp(&crate::solids::len(*b)));
        let turn = match along {
            Some(d) => square(crate::exact::atan2(d[1], d[0])),
            None if !walls.is_empty() => super::ifc_plan::turn_of(&walls),
            None => lying.casts.iter().filter(|c| c.kind == "beam").find_map(|c| crate::solids::along(&c.solid.tris)).map_or(0.0, |d| square(crate::exact::atan2(d[1], d[0]))),
        };
        let plane = Plane::of(turn);
        let axes: Vec<Axis> = axes.iter().fold(Vec::new(), |mut out: Vec<Axis>, a| {
            // the same axis in the grid of every storey is one
            if !out.iter().any(|o| o.tag == a.tag) {
                out.push(Axis { tag: a.tag.clone(), points: a.points.iter().map(|p| plane.at(p[0], p[1])).collect() });
            }
            out
        });
        let cut = |c: &Cast, z: f64| -> Vec<Shape> {
            let f = Frame { o: [0.0; 3], u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0], n: UP };
            let Some(r) = Region::of(&slice(&c.solid.tris, &f, z), 0.0) else { return Vec::new() };
            // each outline with the holes in it
            let mut out: Vec<Shape> = Vec::new();
            for (l, hole) in r.loops.iter().zip(&r.holes) {
                let l: Vec<P2> = l.iter().map(|p| plane.at(p[0], p[1])).collect();
                match out.iter_mut().find(|s| *hole && crate::sheet::place::inside(l[0], &vec![s[0].clone()])) {
                    Some(s) => s.push(l),
                    None => out.push(vec![l]),
                }
            }
            out
        };
        let shade = |u: &[&Cast]| shadow(&u.iter().flat_map(|c| c.solid.tris.iter().copied()).collect::<Vec<_>>(), &plane);
        let item = |piece: usize, casts: &[&Cast], shapes: Vec<Shape>| {
            let up = casts.iter().map(|c| c.span(UP)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1)));
            Item { piece, guids: casts.iter().filter_map(|c| guid(m, schema, c.id)).collect(), kind: pieces[piece].kind, shapes, under: false, low: up.0, high: up.1 }
        };
        let all = || pieces.iter().enumerate().flat_map(|(i, p)| places[i].iter().map(move |u| (i, p, u)));
        let mut out: Vec<Scheme> = Vec::new();
        // ---- in the ground
        let mut base: Vec<Item> = all().filter(|x| BASE.contains(&x.1.kind)).map(|(i, _, u)| item(i, u, shade(u))).collect();
        // piles have a scheme of their own: what stands on them would hide them
        let piles: Vec<Item> = { let (p, o): (Vec<Item>, Vec<Item>) = std::mem::take(&mut base).into_iter().partition(|x| x.kind == "pile"); base = o; p };
        let above: Vec<Shape> = base.iter().flat_map(|x| x.shapes.iter().cloned()).collect();
        for (what, items, below) in [("piles", piles, above), ("base", base, Vec::new())] {
            if !items.is_empty() {
                out.push(Scheme { what, storey: None, level: None, items, below, axes: axes.clone(), nodes: Vec::new() });
            }
        }
        // a post is cut over the floor of its storey, a short one in its middle
        let list: Vec<(&Cast, &'static str)> = all().flat_map(|(_, p, u)| u.iter().map(move |c| (*c, p.kind))).collect();
        let floors = super::ifc_pour::Stages::of(self.storeys(r), &list).floors;
        for (n, floor) in floors.iter().enumerate() {
            let posts: Vec<Item> = all().filter(|x| STANDS.contains(&x.1.kind)).map(|(i, _, u)| item(i, u, u.iter().filter_map(|c| Some(cut(c, cut_at(c, *floor, floors.get(n + 1).copied().unwrap_or(f64::INFINITY))?))).flatten().collect())).filter(|x| !x.shapes.is_empty()).collect();
            let below: Vec<Shape> = posts.iter().flat_map(|x| x.shapes.iter().cloned()).collect();
            if !posts.is_empty() {
                out.push(Scheme { what: "posts", storey: Some(n), level: Some(*floor), items: posts, below: Vec::new(), axes: axes.clone(), nodes: Vec::new() });
            }
            // what lies over this storey, up to the next one; with the first what is lower as well
            let (from, to) = (if n == 0 { f64::NEG_INFINITY } else { floor + OVER }, floors.get(n + 1).map_or(f64::INFINITY, |f| f + OVER));
            let mut lies: Vec<Item> = all().filter(|x| LIES.contains(&x.1.kind)).map(|x| (x, x.2.iter().map(|c| c.solid.cube.hi[2]).fold(f64::NEG_INFINITY, f64::max))).filter(|(_, hi)| *hi > from && *hi <= to).map(|((i, _, u), _)| item(i, u, shade(u))).collect();
            if lies.is_empty() {
                continue;
            }
            let plates = |x: &&Item| ["slab", "roof"].contains(&x.kind);
            let flat = |x: &&Item| x.high - x.low < 0.6;
            let area = |x: &&Item| x.shapes.iter().map(crate::plan_sheet::area).sum::<f64>();
            let slab = lies.iter().filter(plates).max_by(|a, b| area(a).total_cmp(&area(b)));
            let level = match slab { Some(s) => flat(&s).then_some(s.high), None => Some(lies.iter().map(|x| x.high).fold(f64::NEG_INFINITY, f64::max)) };
            if slab.is_some() {
                lies.iter_mut().filter(|x| ["beam", "member"].contains(&x.kind)).for_each(|x| x.under = true);
            }
            out.push(Scheme { what: "floor", storey: Some(n), level: level.map(|z| (z * 1000.0).round() / 1000.0), items: lies, below, axes: axes.clone(), nodes: Vec::new() });
        }
        (out, turn)
    }

    /// A pile that comes ready and is driven, and not one that is cast in its hole.
    fn driven(&self, id: EntityId) -> bool {
        is_a(&self.model, self.schema, id, "IfcPile") && super::ifc_concrete::precast(&self.model, self.schema, id)
    }

    /// The mark that the model gives to all of these; none if it gives them different ones.
    fn given_mark(&self, guids: &[String]) -> Option<String> {
        let mut said: BTreeSet<String> = guids.iter().filter_map(|g| self.said_mark(g)).collect();
        said.pop_first().filter(|_| said.is_empty())
    }

    /// The mark that the model gives an element: a few letters and a number in its `Tag`.
    fn said_mark(&self, g: &str) -> Option<String> {
        said_mark(&self.model, self.schema, super::ifc_edit::find_guid(&self.model, g).ok()?)
    }
}

/// The mark in the `Tag` of an element. Other programs write a long number of their own there, and that is no mark.
pub(super) fn said_mark(m: &Model, schema: &Schema, id: EntityId) -> Option<String> {
    let t = super::ifc_mep::attr(m, schema, id, "Tag")?.as_text()?.trim().to_string();
    let letters = t.chars().take_while(|c| c.is_alphabetic()).count();
    let digits = t.chars().skip(letters).filter(char::is_ascii_digit).count();
    ((1..=4).contains(&letters) && (1..=3).contains(&digits) && t.chars().count() <= letters + digits + 2).then_some(t)
}

impl<'a> Maker<'a> {
    /// The bodies that have bars, beams of one line together.
    /// With `idle` also those of concrete that have none.
    pub(super) fn units(&self, idle_too: Option<&Reader>) -> Vec<Unit<'a>> {
        let mut of: BTreeMap<EntityId, Vec<&Rod>> = BTreeMap::new();
        self.lying.rods.iter().filter_map(|r| Some((r.host?, r))).for_each(|(h, r)| of.entry(h).or_default().push(r));
        let mut out: Vec<Unit> = Vec::new();
        let mut lines: Vec<(P, Unit)> = Vec::new();
        for (h, rods) in of {
            let Some(c) = self.lying.cast.get(&h).map(|i| &self.lying.casts[*i]) else { continue };
            let u = unit_of(&self.lying.casts, c, rods);
            match u.form {
                Form::Line(d) => lines.push((if (d[0], d[1]) < (0.0, 0.0) { mul(d, -1.0) } else { d }, u)),
                _ => out.push(u),
            }
        }
        // beams end to end are one line, also with a column between them; the bars may be those of one of them
        let level = |a: &Cast, b: &Cast, w: P| { let (p, q) = (a.span(w), b.span(w)); mm((p.0 - q.0).abs()) < ONE && mm((p.1 - q.1).abs()) < ONE };
        let mut idle: Vec<&Cast> = self.lying.casts.iter().filter(|c| ["beam", "member", "footing", "slab", "roof"].contains(&c.kind) && !out.iter().chain(lines.iter().map(|l| &l.1)).any(|u| u.casts[0].id == c.id)).collect();
        while let Some((d, mut u)) = lines.pop() {
            let follows = |of: &[&Cast], b: &Cast| {
                level(of[0], b, cross(UP, d)) && level(of[0], b, UP) && of.iter().any(|a| {
                    let (p, q) = (a.span(d), b.span(d));
                    q.0 - p.1 < 1.0 && p.0 - q.1 < 1.0
                })
            };
            loop {
                if let Some(i) = lines.iter().position(|(e, o)| o.kind == u.kind && dot(d, *e).abs() > 0.9999 && follows(&u.casts, o.casts[0])) {
                    let (_, o) = lines.remove(i);
                    u.casts.extend(o.casts);
                    u.rods.extend(o.rods);
                } else if let Some(i) = idle.iter().position(|b| b.kind == u.casts[0].kind && follows(&u.casts, b)) {
                    u.casts.push(idle.remove(i));
                } else {
                    break;
                }
            }
            u.casts.sort_by(|a, b| a.span(d).0.total_cmp(&b.span(d).0));
            u.form = Form::Line(d);
            out.push(u);
        }
        // slabs side by side that are as thick and as high are poured at once: they are one
        let mut i = 0;
        while i < out.len() {
            if matches!(out[i].form, Form::Plate(n, _) if n[2] > 0.9999) {
                let beside = |of: &[&Cast], b: &Cast| level(of[0], b, UP) && of.iter().any(|a| a.solid.cube.grown(0.004).meets(&b.solid.cube)) && {
                    let r = |c: &Cast| self.region(c);
                    of.iter().any(|a| matches!((r(a), r(b)), (Some(p), Some(q)) if Region::joined(&[p.clone(), q.clone()]).is_some()))
                };
                loop {
                    let kind = out[i].casts[0].kind;
                    if let Some(j) = (0..out.len()).find(|j| *j != i && out[*j].casts[0].kind == kind && matches!(out[*j].form, Form::Plate(n, _) if n[2] > 0.9999) && beside(&out[i].casts, out[*j].casts[0])) {
                        let o = out.remove(j);
                        if j < i {
                            i -= 1;
                        }
                        out[i].casts.extend(o.casts);
                        out[i].rods.extend(o.rods);
                    } else if let Some(j) = idle.iter().position(|b| b.kind == kind && beside(&out[i].casts, b)) {
                        let c = idle.remove(j);
                        out[i].casts.push(c);
                    } else {
                        break;
                    }
                }
                out[i].casts.sort_by_key(|c| c.id);
            }
            i += 1;
        }
        if let Some(r) = idle_too {
            let known: BTreeSet<&str> = out.iter().map(|u| u.casts[0].kind).collect();
            let had: BTreeSet<EntityId> = out.iter().flat_map(|u| u.casts.iter().map(|c| c.id)).collect();
            out.extend(self.lying.casts.iter().filter(|c| !had.contains(&c.id) && of_concrete(r, c, &known)).map(|c| unit_of(&self.lying.casts, c, Vec::new())));
        }
        out.sort_by_key(|u| u.casts.iter().map(|c| c.id).min());
        out
    }

    /// Two sides and the height of what stands, two sides and the length of what lies, the thickness of a plate; millimetres.
    fn size(&self, u: &Unit) -> Vec<f64> {
        let far = |w: P| { let (a, b) = u.casts.iter().map(|c| c.span(w)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1))); mm(b - a) };
        match u.form {
            Form::Plate(_, t) => vec![mm(t)],
            Form::Line(d) => vec![far(cross(UP, d)), far(UP), far(d)],
            Form::Post | Form::Block => {
                let a = frame_of(&u.casts[0].solid.tris, UP).map_or([1.0, 0.0, 0.0], |f| f.u);
                let (p, q) = (far(a), far(cross(UP, a)));
                vec![p.min(q), p.max(q), far(UP)]
            }
        }
    }

    /// A slab cut at its middle.
    fn region(&self, c: &Cast) -> Option<Region> {
        let f = Frame { o: [0.0; 3], u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0], n: UP };
        Region::of(&slice(&c.solid.tris, &f, (c.solid.cube.lo[2] + c.solid.cube.hi[2]) / 2.0), 0.0)
    }

    /// The frames that an element may be drawn in: seen from one end or from the other, whichever comes first, for beams that are
    /// turned round are alike.
    pub(super) fn frames(&self, u: &Unit) -> Vec<Frame> {
        match u.form {
            Form::Line(d) => vec![self.front(u, d), self.front(u, mul(d, -1.0))],
            Form::Post => {
                let a = frame_of(&u.casts[0].solid.tris, UP).map_or([1.0, 0.0, 0.0], |f| f.u);
                let b = cross(UP, a);
                [a, b, mul(a, -1.0), mul(b, -1.0)].into_iter().map(|d| self.front(u, d)).collect()
            }
            Form::Plate(n, _) if n[2].abs() < LYING => { let d = cross(UP, n); vec![self.front(u, d), self.front(u, mul(d, -1.0))] }
            Form::Block if u.kind == "stair" && !self.flights(u).is_empty() => {
                let d = self.flights(u)[0].frame.u;
                vec![self.front(u, d), self.front(u, mul(d, -1.0))]
            }
            Form::Plate(..) | Form::Block => {
                let a = frame_of(&u.casts[0].solid.tris, UP).map_or([1.0, 0.0, 0.0], |f| f.u);
                // as the building stands on its plans, as near as it can be
                let a = [a, cross(UP, a), mul(a, -1.0), cross(a, UP)].into_iter().max_by(|a, b| a[0].total_cmp(&b[0])).unwrap_or(a);
                // a slab that slopes is drawn in its own plane, its lower side below
                let (a, n) = match u.form {
                    Form::Plate(n, _) if n[2] < 0.9999 => (unit(cross(UP, n)).unwrap_or(a), n),
                    _ => (a, UP),
                };
                let ways = if matches!(u.form, Form::Block) { vec![a, cross(UP, a), mul(a, -1.0), cross(a, UP)] } else { vec![a] };
                ways.into_iter().map(|d| self.plan(u, d, n)).collect()
            }
        }
    }

    /// The element, and how it looks from each side that a drawing may take, the one that it is drawn from first.
    pub(super) fn piece(&self, r: &Reader, u: &Unit, schedule: &J) -> Option<(Piece, Vec<Look>)> {
        let mut looks: Vec<Look> = self.frames(u).into_iter().filter_map(|f| {
            let views = self.views(u, &f)?;
            let seen: Vec<Seen> = views.iter().map(|v| v.seen(!matches!(u.form, Form::Post))).collect();
            Some(Look { text: seen.iter().map(Seen::text).collect::<Vec<_>>().join("\n"), seen, views })
        }).collect();
        looks.sort_by(|a, b| a.text.cmp(&b.text));
        let views = std::mem::take(&mut looks.first_mut()?.views);
        let concrete = u.casts.iter().find_map(|c| super::ifc_concrete::told(r, c.id)["class"].as_str().map(str::to_string));
        let (m, schema) = (&self.doc.model, self.doc.schema);
        let mut positions: BTreeMap<usize, usize> = BTreeMap::new();
        let ids: BTreeSet<EntityId> = u.rods.iter().map(|r| r.id).collect();
        for id in &ids {
            if let Some(p) = self.lying.steel.at.get(id) {
                *positions.entry(*p).or_insert(0) += self.lying.steel.bars.get(id).copied().unwrap_or(1);
            }
        }
        let known = |mark: &str| schedule["positions"].as_array().into_iter().flatten().any(|p| p["mark"] == mark);
        Some((
            Piece {
                mark: String::new(),
                same_mark: None,
                kind: u.kind,
                count: 1,
                mirrored: 0,
                guids: u.casts.iter().filter_map(|c| guid(m, schema, c.id)).collect(),
                bars: ids.iter().filter_map(|id| guid(m, schema, *id)).collect(),
                names: u.casts.iter().filter_map(|c| self.doc.name_of(c.id)).collect(),
                concrete,
                size: self.size(u),
                idle: u.rods.is_empty(),
                bare: u.rods.is_empty(),
                volume: u.casts.iter().map(|c| c.volume).sum(),
                laps: laps(&u.rods),
                embeds: {
                    let mut n: BTreeMap<usize, usize> = BTreeMap::new();
                    self.embeds.iter().filter(|e| u.casts.iter().any(|c| Some(c.id) == e.0.host)).for_each(|e| *n.entry(e.2).or_insert(0) += 1);
                    n.into_iter().collect()
                },
                positions: positions.into_iter().map(|(p, n)| (self.marks[p].clone(), n)).filter(|p| known(&p.0)).collect(),
                views,
            },
            looks,
        ))
    }

    /// The frame of an upright view with `d` to the right, its origin at the lower left corner of the body, its plane through
    /// the middle.
    pub(super) fn front(&self, u: &Unit, d: P) -> Frame {
        let n = cross(d, UP);
        let least = |w: P| u.casts.iter().map(|c| c.span(w).0).fold(f64::INFINITY, f64::min);
        let (a, b) = u.casts.iter().map(|c| c.span(n)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1)));
        Frame { o: add(add(mul(d, least(d)), mul(UP, least(UP))), mul(n, (a + b) / 2.0)), u: d, v: UP, n }
    }

    /// The frame of a view from above, against `n`, with `d` to the right.
    fn plan(&self, u: &Unit, d: P, n: P) -> Frame {
        let v = cross(n, d);
        let least = |w: P| u.casts.iter().map(|c| c.span(w).0).fold(f64::INFINITY, f64::min);
        let (a, b) = u.casts.iter().map(|c| c.span(n)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x.0), s.1.max(x.1)));
        Frame { o: add(add(mul(d, least(d)), mul(v, least(v))), mul(n, (a + b) / 2.0)), u: d, v, n }
    }

    fn views(&self, u: &Unit, f: &Frame) -> Option<Vec<View>> {
        let flat = self.flat(&u.rods, f);
        match u.form {
            Form::Line(d) => {
                let mut v = self.elevation(u, f, &flat)?;
                let long = v.outline.iter().flatten().map(|p| p[0]).fold(0.0, f64::max);
                let mut out = vec![];
                for (k, at) in self.changes(&flat, long, 0).into_iter().enumerate() {
                    v.cuts.push((at, true, k));
                    let o = add(f.o, mul(f.u, at / 1000.0));
                    let right = cross(f.u, UP);
                    // looking along the beam, the body from its left side
                    let side = u.casts.iter().map(|c| c.span(right).0).fold(f64::INFINITY, f64::min);
                    let g = Frame { o: add(add(mul(right, side), mul(UP, dot(f.o, UP))), mul(f.u, dot(o, f.u))), u: right, v: UP, n: mul(f.u, -1.0) };
                    out.extend(self.section(u, &g, k));
                }
                let _ = d;
                out.insert(0, v);
                Some(out)
            }
            Form::Post => {
                let mut v = self.elevation(u, f, &flat)?;
                let high = v.outline.iter().flatten().map(|p| p[1]).fold(0.0, f64::max);
                let mut out = vec![];
                for (k, at) in self.changes(&flat, high, 1).into_iter().enumerate() {
                    v.cuts.push((at, false, k));
                    let away = cross(UP, f.u);
                    let side = u.casts.iter().map(|c| c.span(away).0).fold(f64::INFINITY, f64::min);
                    let g = Frame { o: add(add(mul(f.u, dot(f.o, f.u)), mul(away, side)), mul(UP, dot(f.o, UP) + at / 1000.0)), u: f.u, v: away, n: UP };
                    out.extend(self.section(u, &g, k));
                }
                out.insert(0, v);
                Some(out)
            }
            Form::Plate(n, thick) if n[2].abs() >= LYING => {
                // what lies in the lower half and in the upper one; a bar that goes round the edge is on the upper plan
                let half = mm(thick) / 2.0;
                let (mut low, mut high) = (Vec::new(), Vec::new());
                for b in flat {
                    let (lo, hi) = b.pts.iter().map(|p| p[2]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, z| (s.0.min(z), s.1.max(z)));
                    if hi - lo > 0.5 * half || lo + hi > 0.0 { high.push(b) } else { low.push(b) }
                }
                let mut out = Vec::new();
                for (what, bars) in [(What::Lower, low), (What::Upper, high)] {
                    if !bars.is_empty() {
                        let mut v = self.blank(u, f, what)?;
                        v.bars = self.rows(&bars);
                        v.cover = cover(&bars, half, what == What::Lower);
                        out.push(v);
                    }
                }
                Some(out)
            }
            Form::Plate(_, thick) => {
                // the bars at the face that is looked at, and those at the other one; what goes from face to face is with the first
                let half = mm(thick) / 2.0;
                let least = cover(&flat, half, false);
                let (mut near, mut far) = (Vec::new(), Vec::new());
                for b in flat {
                    let (lo, hi) = b.pts.iter().map(|p| p[2]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, z| (s.0.min(z), s.1.max(z)));
                    if hi - lo < half && lo + hi < 0.0 { far.push(b) } else { near.push(b) }
                }
                let (mut a, mut b) = (self.rows(&near), self.rows(&far));
                // the same nets at both faces are drawn once
                let twin = |x: &Bars, y: &Bars| {
                    let at = |b: &Bars| b.across.map_or_else(|| b.say[0].0, |a| a[0]);
                    let (p, q) = (at(x), at(y));
                    x.pos == y.pos && x.count == y.count && x.steps.is_some() == y.steps.is_some() && x.step.map_or(0, |s| s.round() as i64) == y.step.map_or(0, |s| s.round() as i64) && (p[0] - q[0]).abs() < TWIN && (p[1] - q[1]).abs() < TWIN
                };
                let alone = b.iter().filter(|y| !a.iter().any(|x| twin(x, y))).count();
                let faces: Vec<(What, Vec<Bars>)> = if alone == 0 {
                    for y in b.drain(..) {
                        if let Some(x) = a.iter_mut().find(|x| x.layers == 1 && twin(x, &y)) {
                            x.layers = 2;
                            x.lines[0].guids.extend(y.lines.into_iter().flat_map(|l| l.guids));
                        }
                    }
                    vec![(What::Front, a)]
                } else {
                    vec![(What::Near, a), (What::Far, b)]
                };
                let mut out = Vec::new();
                for (n, (what, bars)) in faces.into_iter().enumerate() {
                    let mut v = self.blank(u, f, what)?;
                    v.levels = heights(&v, dot(f.o, UP));
                    v.cover.clone_from(&least);
                    v.bars = bars;
                    if n == 0 {
                        let long = v.outline.iter().flatten().map(|p| p[0]).fold(0.0, f64::max);
                        // across the wall where no opening is
                        v.cuts.push((self.solid_place(&v, long), true, 0));
                    }
                    out.push(v);
                }
                let at = out[0].cuts[0].0;
                let right = cross(f.u, UP);
                let side = u.casts.iter().map(|c| c.span(right).0).fold(f64::INFINITY, f64::min);
                let g = Frame { o: add(add(mul(right, side), mul(UP, dot(f.o, UP))), mul(f.u, dot(f.o, f.u) + at / 1000.0)), u: right, v: UP, n: mul(f.u, -1.0) };
                out.extend(self.section(u, &g, 0));
                Some(out)
            }
            Form::Block if u.kind == "stair" && !self.flights(u).is_empty() => self.stair_views(u, f, &self.flights(u)),
            Form::Block => {
                let mut v = self.blank(u, f, What::Plan)?;
                v.bars = self.rows(&flat);
                let deep = v.outline.iter().flatten().map(|p| p[1]).fold(0.0, f64::max);
                let at = deep / 2.0;
                v.cuts.push((at, false, 0));
                // seen from the front, the body from below
                let low = u.casts.iter().map(|c| c.span(UP).0).fold(f64::INFINITY, f64::min);
                let g = Frame { o: add(add(mul(f.u, dot(f.o, f.u)), mul(UP, low)), mul(f.v, dot(f.o, f.v) + at / 1000.0)), u: f.u, v: UP, n: mul(f.v, -1.0) };
                let s = self.section(u, &g, 0);
                Some(std::iter::once(v).chain(s).collect())
            }
        }
    }

    /// Bars as they are seen in a frame.
    pub(super) fn flat(&self, rods: &[&'a Rod], f: &Frame) -> Vec<Flat<'a>> {
        let of = |r: &&'a Rod| {
            let pos = *self.lying.steel.at.get(&r.id)?;
            Some(Flat { rod: r, pos, pts: r.points.iter().map(|p| f.to(*p).map(mm)).collect() })
        };
        rods.iter().filter_map(of).collect()
    }

    /// A view with the outline of the element in the plane of the frame and what stands beside it.
    pub(super) fn blank(&self, u: &Unit, f: &Frame, what: What) -> Option<View> {
        let mut cut = Vec::new();
        for c in &u.casts {
            let (lo, hi) = c.span(f.n);
            let here = dot(f.o, f.n);
            // a section goes through one of the beams of a line
            if matches!(what, What::Section(_)) && (lo > here + 1e-6 || hi < here - 1e-6) {
                continue;
            }
            let at = here.clamp(lo + 0.001, hi - 0.001) - here;
            cut.push(if u.kind == "stair" { super::ifc_bar_turn::outline(&c.solid.tris, f, at)? } else { Region::of(&slice(&c.solid.tris, f, at), 0.0)? });
        }
        // slabs that are poured at once have one outline; beams of a line keep their ends, that is where a support is
        let flat = matches!(what, What::Lower | What::Upper);
        if let Some(one) = Some(&cut).filter(|c| flat && c.len() > 1).and_then(|c| Region::joined(c)) {
            cut = vec![one];
        }
        let outline: Vec<Vec<P2>> = cut.into_iter().flat_map(|r| r.loops).map(|l| l.into_iter().map(|p| p.map(mm)).collect()).collect();
        if outline.is_empty() {
            return None;
        }
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        outline.iter().flatten().for_each(|p| crate::sheet::place::grow(&mut b, *p));
        let near = [b[0] - AROUND, b[1] - AROUND, b[2] + AROUND, b[3] + AROUND];
        // what is cut beside it, or under a slab
        let mut beside = Vec::new();
        let under = matches!(what, What::Lower | What::Upper);
        for c in self.lying.casts.iter().filter(|c| !u.casts.iter().any(|o| o.id == c.id)) {
            let (lo, hi) = c.span(f.n);
            let here = dot(f.o, f.n);
            let at = if under {
                // the supports of a slab stand right under it
                let bottom = u.casts.iter().map(|c| c.span(f.n).0).fold(f64::INFINITY, f64::min) - 0.05;
                if !["column", "wall", "beam"].contains(&c.kind) || lo > bottom || hi < bottom - 0.05 { continue }
                bottom.min(hi - 0.001) - here
            } else {
                if lo > here || hi < here { continue }
                0.0
            };
            for l in slice(&c.solid.tris, f, at) {
                let Some((p, q)) = clipped(l[0].map(mm), l[1].map(mm), &near) else { continue };
                if under { beside.push((p, q)) } else { beside.extend(outside(p, q, &outline)) }
            }
        }
        // the joints that go through it, but in a section, for that is cut along them
        let whose: Vec<String> = u.casts.iter().filter_map(|c| guid(&self.doc.model, self.doc.schema, c.id)).collect();
        let mut joints: Vec<(String, [P2; 2])> = Vec::new();
        for j in self.joints.iter().filter(|j| !matches!(what, What::Section(_)) && j.cuts.iter().any(|c| whose.contains(c))) {
            let (x, y) = (dot(j.n, f.u), dot(j.n, f.v));
            let across = x * x + y * y;
            if across < 0.1 {
                continue;
            }
            let far = mm(j.h - dot(j.n, f.o)) / across;
            let (at, way) = ([x * far, y * far], [-y * 1e5, x * 1e5]);
            joints.extend(clipped(crate::sheet::place::sub(at, way), crate::sheet::place::add(at, way), &b).map(|(p, q)| (j.name.clone(), [p, q])));
        }
        beside.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]).then(a.0[1].total_cmp(&b.0[1])).then(a.1[0].total_cmp(&b.1[0])).then(a.1[1].total_cmp(&b.1[1])));
        Some(View { what, outline, beside, bars: Vec::new(), cuts: Vec::new(), zones: Vec::new(), dashed: under, levels: Vec::new(), steps: Default::default(), cover: Vec::new(), joints, embeds: self.cast_on(u, f, &what, &b) })
    }

    /// What is cast into an element, as it is seen in a frame. On the plans of a slab each part is on that of its own face.
    fn cast_on(&self, u: &Unit, f: &Frame, what: &What, b: &[f64; 4]) -> Vec<embeds::Cast> {
        let mut out = Vec::new();
        for (e, mark, _) in self.embeds.iter().filter(|e| u.casts.iter().any(|c| Some(c.id) == e.0.host)) {
            let looks = dot(e.f.n, f.n);
            if *what == What::Lower && looks > 0.5 || *what == What::Upper && looks < -0.5 {
                continue;
            }
            let pts: Vec<P> = e.tris.iter().flatten().map(|p| f.to(*p).map(mm)).collect();
            let (lo, hi) = pts.iter().map(|p| p[2]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, z| (s.0.min(z), s.1.max(z)));
            // a section shows what it goes through
            if matches!(what, What::Section(_)) && (lo > SEEN || hi < -SEEN) {
                continue;
            }
            let c = cast_of(e, mark, f, looks > -0.5 || matches!(what, What::Section(_)));
            let m = c.middle();
            if m[0] > b[0] - AROUND && m[0] < b[2] + AROUND && m[1] > b[1] - AROUND && m[1] < b[3] + AROUND {
                out.push(c);
            }
        }
        out
    }

    pub(super) fn guid(&self, r: &Rod) -> String {
        guid(&self.doc.model, self.doc.schema, r.id).unwrap_or_default()
    }

    pub(super) fn bars(&self, pos: usize, count: usize) -> Bars {
        let p = &self.lying.steel.positions[pos];
        Bars { pos: self.marks[pos].clone(), diameter: mm(p.diameter), steel: super::ifc_bar_list::grade(p.steel.as_deref().unwrap_or("")), count, layers: 1, step: None, steps: None, lines: Vec::new(), across: None, say: Vec::new() }
    }

    /// A beam or a column from its side: every bar is a line, those behind one another are one.
    fn elevation(&self, u: &Unit, f: &Frame, flat: &[Flat]) -> Option<View> {
        let along = if matches!(u.form, Form::Post) { 1 } else { 0 };
        let mut v = self.blank(u, f, What::Front)?;
        v.levels = heights(&v, dot(f.o, UP));
        let mut by: BTreeMap<(bool, usize), Vec<&Flat>> = BTreeMap::new();
        flat.iter().for_each(|b| by.entry((b.rod.tie(), b.pos)).or_default().push(b));
        let mut ties: Vec<f64> = Vec::new();
        for ((tie, pos), list) in by {
            let mut out = self.bars(pos, list.len());
            let mut lines: Vec<(Vec<P2>, Vec<String>)> = Vec::new();
            for b in &list {
                let l = seen(&b.pts, if tie { 5.0 * mm(b.rod.r) } else { ONE });
                match lines.iter_mut().find(|o| alike(&o.0, &l)) {
                    Some(o) => o.1.push(self.guid(b.rod)),
                    None => lines.push((l, vec![self.guid(b.rod)])),
                }
            }
            lines.sort_by(|a, b| a.0[0][along].total_cmp(&b.0[0][along]).then(a.0[0][1 - along].total_cmp(&b.0[0][1 - along])));
            if tie {
                let mut at: Vec<f64> = lines.iter().map(|l| (l.0.iter().map(|p| p[along]).sum::<f64>()) / l.0.len() as f64).collect();
                at.sort_by(f64::total_cmp);
                at.dedup_by(|a, b| (*a - *b).abs() < ONE);
                ties.extend(&at);
                // each step of its own is told at one of its stirrups
                let mut told: Vec<f64> = Vec::new();
                for z in zones(&at).iter().filter(|z| z.n > 4 && z.of.is_none()) {
                    if !told.iter().any(|t| (t - z.step).abs() < STEP) {
                        told.push(z.step);
                        let mid = z.from + z.step * (z.n / 2) as f64;
                        if let Some(l) = lines.iter().min_by(|a, b| (a.0[0][along] - mid).abs().total_cmp(&(b.0[0][along] - mid).abs())) {
                            out.say.push((middle(&l.0), Some(z.step), None));
                        }
                    }
                }
            }
            if out.say.is_empty() {
                // the longest one, where the fewest others are
                let l = &lines.iter().max_by(|a, b| long(&a.0).total_cmp(&long(&b.0)))?.0;
                out.say.push((middle(l), None, None));
            }
            out.lines = lines.into_iter().map(|(points, guids)| Drawn { points, guids, dot: false }).collect();
            v.bars.push(out);
        }
        ties.sort_by(f64::total_cmp);
        ties.dedup_by(|a, b| (*a - *b).abs() < ONE);
        v.zones = zones(&ties);
        Some(v)
    }

    /// Where along an element its section is another one: the middle of each piece in which the same bars go through, the longest
    /// ones, no more than three.
    fn changes(&self, flat: &[Flat], long: f64, along: usize) -> Vec<f64> {
        const LOOKS: usize = 40;
        let mut pieces: Vec<(String, f64, f64)> = Vec::new();
        for i in 0..LOOKS {
            let at = long * (i as f64 + 0.5) / LOOKS as f64;
            let mut there: Vec<(usize, i64, i64)> = flat.iter().filter(|b| !b.rod.tie()).flat_map(|b| crossed(&b.pts, along, at).into_iter().map(move |q| (b.pos, (q[0] / 20.0 + 0.0613).round() as i64, (q[1] / 20.0 + 0.0613).round() as i64))).collect();
            there.sort_unstable();
            let ties: Vec<usize> = { let mut t: Vec<usize> = flat.iter().filter(|b| b.rod.tie() && (centre(&b.pts)[along] - at).abs() < 0.5 * long / LOOKS as f64 + 150.0).map(|b| b.pos).collect(); t.sort_unstable(); t.dedup(); t };
            let key = format!("{there:?}{ties:?}");
            match pieces.last_mut() {
                Some(p) if p.0 == key => p.2 = at,
                _ => pieces.push((key, at, at)),
            }
        }
        // each section once, at its longest piece
        let mut best: Vec<(String, f64, f64)> = Vec::new();
        for p in pieces {
            match best.iter_mut().find(|b| b.0 == p.0) {
                Some(b) => if p.2 - p.1 > b.2 - b.1 + 1.0 { *b = p },
                None => best.push(p),
            }
        }
        best.sort_by(|a, b| (b.2 - b.1).total_cmp(&(a.2 - a.1)).then(a.1.total_cmp(&b.1)));
        best.truncate(3);
        let mut at: Vec<f64> = best.into_iter().map(|b| (b.1 + b.2) / 2.0).collect();
        at.sort_by(f64::total_cmp);
        // the plane stands at a stirrup
        let ties: Vec<f64> = flat.iter().filter(|b| b.rod.tie()).map(|b| centre(&b.pts)[along]).filter(|t| *t > 0.0 && *t < long).collect();
        at.into_iter().map(|a| ties.iter().copied().filter(|t| (t - a).abs() < long / LOOKS as f64 + 200.0).min_by(|x, y| (x - a).abs().total_cmp(&(y - a).abs())).unwrap_or(a)).collect()
    }

    /// A section in the plane of the frame: bars that go through are dots, those that lie in it are lines.
    pub(super) fn section(&self, u: &Unit, f: &Frame, nth: usize) -> Option<View> {
        let mut v = self.blank(u, f, What::Section(nth))?;
        let flat = self.flat(&u.rods, f);
        let mut by: BTreeMap<usize, (Bars, bool)> = BTreeMap::new();
        let mut near: Vec<(f64, &Flat)> = flat.iter().filter(|b| b.pts.iter().all(|p| p[2].abs() < 4.0 * SEEN)).map(|b| (centre(&b.pts)[2].abs(), b)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.rod.id.cmp(&b.1.rod.id)));
        for (_, b) in near {
            // of stirrups one behind the other the nearest
            let l: Vec<P2> = b.pts.iter().map(|p| [p[0], p[1]]).collect();
            let e = by.entry(b.pos).or_insert_with(|| (self.bars(b.pos, 0), false));
            if !e.0.lines.iter().any(|o| alike(&o.points, &l)) {
                e.0.lines.push(Drawn { points: l, guids: vec![self.guid(b.rod)], dot: false });
                e.0.count += 1;
            }
        }
        for b in flat.iter().filter(|b| b.pts.iter().any(|p| p[2] > 4.0 * SEEN) && b.pts.iter().any(|p| p[2] < -4.0 * SEEN)) {
            for q in crossed(&b.pts, 2, 0.0) {
                let e = by.entry(b.pos).or_insert_with(|| (self.bars(b.pos, 0), true));
                e.0.lines.push(Drawn { points: vec![q], guids: vec![self.guid(b.rod)], dot: true });
                e.0.count += 1;
                e.1 = true;
            }
        }
        for (_, (mut b, dots)) in by {
            b.lines.sort_by(|p, q| p.points[0][1].total_cmp(&q.points[0][1]).then(p.points[0][0].total_cmp(&q.points[0][0])));
            let at = b.lines.iter().map(|l| if l.dot { l.points[0] } else { side(&l.points) }).collect::<Vec<_>>();
            b.say = vec![(at[at.len() - 1], None, dots.then_some(b.count))];
            v.bars.push(b);
        }
        v.cover = covers(&v);
        Some(v)
    }

    /// Bars that lie beside one another at one step are a row: one of them is drawn, with the step and how far the row goes.
    pub(super) fn rows(&self, flat: &[Flat]) -> Vec<Bars> {
        // the same bar moved to another place
        let mut groups: Vec<(usize, Vec<P2>, Vec<(P2, Vec<&Flat>)>)> = Vec::new();
        for b in flat {
            let l = turned(seen(&b.pts, if b.rod.tie() { 5.0 * mm(b.rod.r) } else { ONE }));
            let rel: Vec<P2> = l.iter().map(|p| [p[0] - l[0][0], p[1] - l[0][1]]).collect();
            let at = l[0];
            match groups.iter_mut().find(|g| g.0 == b.pos && alike(&g.1, &rel)) {
                Some(g) => match g.2.iter_mut().find(|p| (p.0[0] - at[0]).abs() < ONE && (p.0[1] - at[1]).abs() < ONE) {
                    Some(p) => p.1.push(b),
                    None => g.2.push((at, vec![b])),
                },
                None => groups.push((b.pos, rel, vec![(at, vec![b])])),
            }
        }
        let mut out = Vec::new();
        for (pos, rel, places) in groups {
            let end = rel.iter().copied().max_by(|a, b| crate::sheet::place::len(*a).total_cmp(&crate::sheet::place::len(*b))).unwrap_or([1.0, 0.0]);
            // along the bar and across it; a bar that is a point here goes either way
            let ways: Vec<P2> = if crate::sheet::place::len(end) < 10.0 || rel.len() > 2 { vec![[1.0, 0.0], [0.0, 1.0]] } else { vec![crate::sheet::place::unit(end)] };
            let best = ways.into_iter().map(|w| self.chains(&places, w)).min_by_key(Vec::len).unwrap_or_default();
            for (step, steps, row) in best {
                let count = row.iter().map(|p| p.1.len()).sum();
                let mut b = self.bars(pos, count);
                let mid = row.len() / 2;
                (b.step, b.steps) = (step, steps);
                b.across = step.map(|_| {
                    let c = middle(&rel);
                    [crate::sheet::place::add(row[0].0, c), crate::sheet::place::add(row[row.len() - 1].0, c)]
                });
                let shift = |at: P2| rel.iter().map(|p| crate::sheet::place::add(*p, at)).collect::<Vec<P2>>();
                let guids: Vec<String> = row.iter().flat_map(|p| p.1.iter().map(|b| self.guid(b.rod))).collect();
                let points = shift(row[mid].0);
                b.say.push((middle(&points), step, Some(count)));
                b.lines = if step.is_some() { vec![Drawn { points, guids, dot: false }] } else { row.iter().map(|p| Drawn { points: shift(p.0), guids: p.1.iter().map(|b| self.guid(b.rod)).collect(), dot: false }).collect() };
                out.push(b);
            }
        }
        out.sort_by(|a, b| b.count.cmp(&a.count).then(super::ifc_takeoff::natural(&a.pos).cmp(&super::ifc_takeoff::natural(&b.pos))));
        out
    }

    /// Places that stand in a row across `way`, at one step and with as many bars at each.
    #[allow(clippy::type_complexity)]
    fn chains<'b>(&self, places: &[(P2, Vec<&'b Flat<'b>>)], way: P2) -> Vec<(Option<f64>, Option<(f64, f64)>, Vec<(P2, Vec<&'b Flat<'b>>)>)> {
        let off = [-way[1], way[0]];
        let d = crate::sheet::place::dot;
        let mut lines: Vec<(f64, usize, Vec<(P2, Vec<&Flat>)>)> = Vec::new();
        for p in places {
            let a = d(p.0, way);
            match lines.iter_mut().find(|l| (l.0 - a).abs() < 2.0 * ONE && l.1 == p.1.len()) {
                Some(l) => l.2.push(p.clone()),
                None => lines.push((a, p.1.len(), vec![p.clone()])),
            }
        }
        let mut out = Vec::new();
        for (_, _, mut l) in lines {
            l.sort_by(|a, b| d(a.0, off).total_cmp(&d(b.0, off)));
            let at: Vec<f64> = l.iter().map(|p| d(p.0, off)).collect();
            let mut i = 0;
            for z in runs(&at) {
                out.push(((z.n > 1).then_some(z.step), z.of, l[i..i + z.n].to_vec()));
                i += z.n;
            }
        }
        out
    }

    /// A place along a wall where nothing is cut out of it.
    fn solid_place(&self, v: &View, long: f64) -> f64 {
        let holes: Vec<(f64, f64)> = v.outline.iter().skip(1).map(|h| h.iter().map(|p| p[0]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)))).collect();
        (1..20).map(|i| long * i as f64 / 20.0).min_by(|a, b| {
            let bad = |x: f64| holes.iter().any(|h| x > h.0 - 100.0 && x < h.1 + 100.0);
            bad(*a).cmp(&bad(*b)).then((a - long * 0.3).abs().total_cmp(&(b - long * 0.3).abs()))
        }).unwrap_or(long / 2.0)
    }
}

/// An embedded part in a frame: the outline of its plate or the round of its bolt, and its anchors where they are not seen end on.
fn cast_of(e: &super::ifc_embed::Embed, mark: &str, f: &Frame, seen: bool) -> embeds::Cast {
    let flat = |p: P| { let q = f.to(p); [mm(q[0]), mm(q[1])] };
    let plate = e.make.as_ref().map(|m| m.plate);
    let shape: Vec<P2> = match plate {
        Some(Some([a, b, t])) => hull([0, 1].iter().flat_map(|k| [[-a, -b], [a, -b], [a, b], [-a, b]].map(|c| flat(e.f.from([c[0] / 2.0, c[1] / 2.0, -t * f64::from(*k)])))).collect()),
        Some(None) => {
            let (r, top) = e.make.as_ref().map_or((0.0, 0.0), |m| (m.d / 2.0, m.out));
            // the round of its shank, or how it stands out
            let round = |h: f64| (0..12).map(move |i| { let (s, c) = crate::exact::sin_cos(f64::from(i) * std::f64::consts::PI / 6.0); [r * c, r * s, h] });
            hull(round(0.0).chain(round(top)).map(|p| flat(e.f.from(p))).collect())
        }
        None => hull(e.tris.iter().flatten().map(|p| flat(*p)).collect()),
    };
    let lines = e.axes().iter().flat_map(|(l, _)| l.windows(2).map(|w| (flat(w[0]), flat(w[1]))).collect::<Vec<_>>()).filter(|(p, q)| crate::sheet::place::len(crate::sheet::place::sub(*q, *p)) > 20.0).collect();
    embeds::Cast { mark: mark.into(), guid: e.guid.clone(), no: None, shape, lines, seen }
}

/// The outline round points.
fn hull(mut pts: Vec<P2>) -> Vec<P2> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01);
    if pts.len() < 3 {
        return pts;
    }
    let turn = |o: P2, a: P2, b: P2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let half = |of: &mut dyn Iterator<Item = P2>| {
        let mut l: Vec<P2> = Vec::new();
        for p in of {
            while l.len() > 1 && turn(l[l.len() - 2], l[l.len() - 1], p) <= 1e-6 {
                l.pop();
            }
            l.push(p);
        }
        l.pop();
        l
    };
    let mut out = half(&mut pts.iter().copied());
    out.extend(half(&mut pts.iter().rev().copied()));
    out
}

/// The drawing of an element stands for the bars of one that is alike as well: each line for the bar in the same place of it.
fn same_bars(a: &mut View, b: &View) {
    for bars in &b.bars {
        for l in &bars.lines {
            let at = middle(&l.points);
            let far = |o: &Drawn| { let m = middle(&o.points); crate::sheet::place::len([m[0] - at[0], m[1] - at[1]]) };
            let mine = a.bars.iter_mut().filter(|o| o.pos == bars.pos).flat_map(|o| o.lines.iter_mut()).min_by(|p, q| far(p).total_cmp(&far(q)));
            if let Some(o) = mine {
                o.guids.extend(l.guids.iter().cloned());
            }
        }
    }
}

/// One body with its bars, and what it is on a drawing.
fn unit_of<'a>(casts: &[Cast], c: &'a Cast, rods: Vec<&'a Rod>) -> Unit<'a> {
    let run = rods.iter().filter(|r| !r.tie()).max_by(|a, b| a.long.total_cmp(&b.long)).map(|r| r.along);
    let form = lies(c, run);
    let kind = match (c.kind, form) {
        ("footing", Form::Plate(..)) => "raft",
        ("footing", Form::Line(_)) => "grade",
        (k, _) => ORDER.iter().find(|o| o.0 == k).map_or("member", |o| o.0),
    };
    let kind = if kind == "slab" && on_the_ground(casts, c) { "raft" } else { kind };
    Unit { kind, casts: vec![c], rods, form }
}

/// The way that a body lies, by the way of its longest bar: a slab that slopes is a plate too, a pile stands.
pub(super) fn lies(c: &Cast, run: Option<P>) -> Form {
    let form = c.form(run.or_else(|| way(c)));
    let size = sub(c.solid.cube.hi, c.solid.cube.lo);
    match (form, c.kind) {
        (_, "pile") => Form::Post,
        (Form::Block, _) if size[2] > 2.5 * size[0].max(size[1]) => Form::Post,
        (Form::Block, "slab" | "roof") => sloped(c).map_or(form, |(n, t)| Form::Plate(n, t)),
        _ => form,
    }
}

/// The longer way of a body in plan.
fn way(c: &Cast) -> Option<P> {
    crate::solids::along(&c.solid.tris).filter(|u| u[2].abs() < 0.1)
}

/// A slab with nothing of concrete under it lies on the ground.
fn on_the_ground(casts: &[Cast], c: &Cast) -> bool {
    let lowest = casts.iter().filter(|o| o.kind != "pile").map(|o| o.solid.cube.lo[2]).fold(f64::INFINITY, f64::min);
    c.solid.cube.lo[2] < lowest + 0.3 && casts.iter().any(|o| o.kind == "column" || o.kind == "wall") && !casts.iter().any(|o| {
        ["column", "wall", "beam"].contains(&o.kind) && o.solid.cube.hi[2] < c.solid.cube.lo[2] + 0.05 && o.solid.cube.meets(&c.solid.cube.grown(0.1))
    })
}

/// The bodies of concrete among these, each with what it is on a drawing. `hosts`: those that have bars.
pub(super) fn concrete_among<'a>(r: &Reader, casts: &'a [Cast], hosts: &BTreeSet<EntityId>) -> Vec<(&'a Cast, &'static str)> {
    let known: BTreeSet<&str> = casts.iter().filter(|c| hosts.contains(&c.id)).map(|c| c.kind).collect();
    casts.iter().filter(|c| hosts.contains(&c.id) || of_concrete(r, c, &known)).map(|c| (c, unit_of(casts, c, Vec::new()).kind)).collect()
}

/// What stands and lies as concrete does and of which the model does not say what it is made of: it is not counted, and that is
/// told, kind by kind.
pub(super) fn of_nothing(r: &Reader, casts: &[Cast], counted: &[(&Cast, &'static str)]) -> serde_json::Value {
    let mut by: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for c in casts.iter().filter(|c| ["column", "beam", "slab", "stair"].contains(&c.kind) && !counted.iter().any(|x| x.0.id == c.id)) {
        if super::ifc_resize::materials_of(r.m, r.schema, c.id).is_empty() {
            by.entry(c.kind).or_default().extend(guid(r.m, r.schema, c.id));
        }
    }
    serde_json::json!(by.into_iter().map(|(k, g)| serde_json::json!({"kind": k, "count": g.len(), "guids": g})).collect::<Vec<_>>())
}

/// Whether a body is cast: its material is said to be concrete, or its kind has bars elsewhere in the model (`known`).
fn of_concrete(r: &Reader, c: &Cast, known: &BTreeSet<&str>) -> bool {
    super::ifc_concrete::share(r.m, r.schema, c.id).is_ok_and(|s| s > 0.85) && (known.contains(c.kind) || ["pile", "footing"].contains(&c.kind) || super::ifc_concrete::classed(r, c.id))
}

/// The lowest and the highest place of a view from the front, with their heights in the building in metres.
pub(super) fn heights(v: &View, base: f64) -> Vec<(f64, f64)> {
    let (lo, hi) = v.outline.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |s, p| (s.0.min(p[1]), s.1.max(p[1])));
    [lo, hi].map(|y| (y, base + y / 1000.0)).to_vec()
}

/// The way up from the largest faces of a slab that slopes, and how thick it is.
fn sloped(c: &Cast) -> Option<(P, f64)> {
    let mut by: Vec<(P, f64)> = Vec::new();
    for t in &c.solid.tris {
        let w = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let Some(n) = unit(w).map(|n| if n[2] < 0.0 { mul(n, -1.0) } else { n }).filter(|n| n[2] > LYING) else { continue };
        let a = crate::solids::len(w);
        match by.iter_mut().find(|b| dot(b.0, n) > 0.9999) {
            Some(b) => b.1 += a,
            None => by.push((n, a)),
        }
    }
    let n = by.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
    let (a, b) = c.span(n);
    let size = c.solid.cube;
    let wide = (size.hi[0] - size.lo[0]).min(size.hi[1] - size.lo[1]);
    (b - a < wide / 4.0).then_some((n, b - a))
}

/// Places in a row, one after the other: every place is in one run. Steps that differ by a fifth at most are one run with its
/// least and its largest step, for some bars step aside; where they differ more, four and more at one step are a run of
/// their own.
pub(super) fn runs(at: &[f64]) -> Vec<Zone> {
    let gap = |i: usize| at[i + 1] - at[i];
    // so many places from `i` on lie at one step
    let even = |i: usize| {
        let mut j = i;
        while j + 1 < at.len() && (gap(j) - gap(i)).abs() < STEP && (at[j + 1] - at[i] - gap(i) * (j + 1 - i) as f64).abs() < 2.0 * STEP {
            j += 1;
        }
        j - i + 1
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < at.len() {
        let mut n = even(i);
        let mut of = None;
        for (most, free) in [(1.2, true), (1.7, n < 4)] {
            // as long as the steps are alike and no even row begins
            let (mut lo, mut hi, mut j) = (f64::INFINITY, 0.0f64, i);
            while free && j + 1 < at.len() && gap(j).min(lo) * most > gap(j).max(hi) && (most < 1.5 || j == i || even(j) < 4) {
                (lo, hi) = (lo.min(gap(j)), hi.max(gap(j)));
                j += 1;
            }
            if j - i + 1 > n && (most < 1.5 || n < 4) {
                (n, of) = (j - i + 1, (hi - lo > STEP).then_some((lo, hi)));
            }
        }
        // a pair far from one another is no row
        if n == 2 && gap(i) > APART {
            n = 1;
        }
        out.push(Zone { from: at[i], step: if n > 1 { (at[i + n - 1] - at[i]) / (n - 1) as f64 } else { 0.0 }, n, of });
        i += n;
    }
    out
}

/// The stirrups of a beam or a column as zones: at least four steps alike are one, steps that are nearly alike between them
/// are one with its least and its largest step, for a stirrup steps aside where another bar is. The end of a zone is the
/// beginning of the next one.
pub(super) fn zones(at: &[f64]) -> Vec<Zone> {
    let gaps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    let mut out: Vec<Zone> = Vec::new();
    let mut i = 0;
    while i < gaps.len() {
        let mut j = i;
        while j < gaps.len() && (gaps[j] - gaps[i]).abs() < STEP && (at[j + 1] - at[i] - gaps[i] * (j + 1 - i) as f64).abs() < 2.0 * STEP {
            j += 1;
        }
        let even = j - i;
        if even >= 4 {
            out.push(Zone { from: at[i], step: (at[j] - at[i]) / even as f64, n: even + 1, of: None });
            i = j;
            continue;
        }
        let (mut lo, mut hi) = (gaps[i], gaps[i]);
        j = i + 1;
        let regular = |j: usize| gaps[j..].iter().take(4).filter(|g| (*g - gaps[j]).abs() < STEP).count() == 4;
        while j < gaps.len() && gaps[j].min(lo) * 1.7 > gaps[j].max(hi) && !regular(j) {
            (lo, hi) = (lo.min(gaps[j]), hi.max(gaps[j]));
            j += 1;
        }
        let n = j - i;
        out.push(Zone { from: at[i], step: (at[j] - at[i]) / n as f64, n: n + 1, of: (hi - lo > STEP).then_some((lo, hi)) });
        i = j;
    }
    out
}

/// The points of a bar on the view, those on one another once: a stirrup from its side is a stroke.
fn seen(pts: &[[f64; 3]], thin: f64) -> Vec<P2> {
    let flat: Vec<P2> = pts.iter().map(|p| [p[0], p[1]]).collect();
    for k in 0..2 {
        let (lo, hi) = flat.iter().map(|p| p[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)));
        if hi - lo < thin {
            let (a, b) = flat.iter().map(|p| p[1 - k]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)));
            let c = (lo + hi) / 2.0;
            return if k == 0 { vec![[c, a], [c, b]] } else { vec![[a, c], [b, c]] };
        }
    }
    let mut out: Vec<P2> = Vec::new();
    for p in flat {
        if out.last().is_none_or(|q| (q[0] - p[0]).abs() + (q[1] - p[1]).abs() > 0.5) {
            out.push(p);
        }
    }
    out
}

/// The end that comes first is the first point, so that bars laid from the other end are alike.
fn turned(mut l: Vec<P2>) -> Vec<P2> {
    let (a, b) = (l[0], l[l.len() - 1]);
    if (b[0] + b[1] * 1e-3) < (a[0] + a[1] * 1e-3) - 0.01 {
        l.reverse();
    }
    l
}

pub(super) fn alike(a: &[P2], b: &[P2]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| (p[0] - q[0]).abs() < ONE && (p[1] - q[1]).abs() < ONE)
}

pub(super) fn long(l: &[P2]) -> f64 {
    l.windows(2).map(|w| crate::sheet::place::len(crate::sheet::place::sub(w[1], w[0]))).sum()
}

/// The middle of the longest straight part.
pub(super) fn middle(l: &[P2]) -> P2 {
    let w = l.windows(2).max_by(|a, b| long(a).total_cmp(&long(b)));
    w.map_or(l[0], |w| [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0])
}

/// A point on the right side of a bent bar, over its middle.
fn side(l: &[P2]) -> P2 {
    let w = l.windows(2).max_by(|a, b| (a[0][0] + a[1][0] + (long(a) * 0.1)).total_cmp(&(b[0][0] + b[1][0] + (long(b) * 0.1))));
    w.map_or(l[0], |w| [w[0][0] + (w[1][0] - w[0][0]) * 0.7, w[0][1] + (w[1][1] - w[0][1]) * 0.7])
}

pub(super) fn centre(p: &[[f64; 3]]) -> [f64; 3] {
    [0, 1, 2].map(|k| { let (a, b) = p.iter().map(|q| q[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x))); (a + b) / 2.0 })
}

/// Where a bar goes through the plane `at` across the axis `k`, in the two other axes.
fn crossed(p: &[[f64; 3]], k: usize, at: f64) -> Vec<P2> {
    let (i, j) = match k { 0 => (1, 2), 1 => (0, 2), _ => (0, 1) };
    let hit = |w: &[[f64; 3]]| {
        let (a, b) = (w[0], w[1]);
        ((a[k] > at) != (b[k] > at)).then(|| { let t = (at - a[k]) / (b[k] - a[k]); [a[i] + (b[i] - a[i]) * t, a[j] + (b[j] - a[j]) * t] })
    };
    p.windows(2).filter_map(hit).collect()
}

/// The parts of a line that are in none of the outlines.
fn outside(p: P2, q: P2, of: &[Vec<P2>]) -> Vec<(P2, P2)> {
    let d = [q[0] - p[0], q[1] - p[1]];
    let mut at = vec![0.0, 1.0];
    for l in of {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            let e = [b[0] - a[0], b[1] - a[1]];
            let det = d[0] * e[1] - d[1] * e[0];
            if det.abs() > 1e-9 {
                let t = ((a[0] - p[0]) * e[1] - (a[1] - p[1]) * e[0]) / det;
                if t > 0.0 && t < 1.0 {
                    at.push(t);
                }
            }
        }
    }
    at.sort_by(f64::total_cmp);
    let point = |t: f64| [p[0] + d[0] * t, p[1] + d[1] * t];
    let edge = |c: P2| of.iter().any(|l| (0..l.len()).any(|i| apart(c, l[i], l[(i + 1) % l.len()]) < 1.0));
    at.windows(2).filter(|w| w[1] - w[0] > 1e-9).filter(|w| { let c = point((w[0] + w[1]) / 2.0); !of.iter().any(|l| crate::sheet::place::inside(c, &vec![l.clone()])) && !edge(c) }).map(|w| (point(w[0]), point(w[1]))).collect()
}

/// How far a point is from a stretch.
fn apart(p: P2, a: P2, b: P2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
    crate::sheet::place::len([p[0] - a[0] - d[0] * t, p[1] - a[1] - d[1] * t])
}

/// The part of a line in a box.
pub(super) fn clipped(p: P2, q: P2, b: &[f64; 4]) -> Option<(P2, P2)> {
    let d = [q[0] - p[0], q[1] - p[1]];
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for k in 0..2 {
        if d[k].abs() < 1e-9 {
            if p[k] < b[k] || p[k] > b[k + 2] {
                return None;
            }
            continue;
        }
        let (u, v) = ((b[k] - p[k]) / d[k], (b[k + 2] - p[k]) / d[k]);
        (t0, t1) = (t0.max(u.min(v)), t1.min(u.max(v)));
    }
    (t1 - t0 > 1e-6).then(|| ([p[0] + d[0] * t0, p[1] + d[1] * t0], [p[0] + d[0] * t1, p[1] + d[1] * t1]))
}

/// The concrete over the bars of a slab or a wall: `half` its thickness, on one side of it or at least on both.
pub(super) fn cover(flat: &[Flat], half: f64, low: bool) -> Vec<(bool, f64)> {
    let least = flat.iter().flat_map(|b| b.pts.iter().map(|p| if low { p[2] + half - mm(b.rod.r) } else { half - p[2] - mm(b.rod.r) })).fold(f64::INFINITY, f64::min);
    if least.is_finite() && least > 0.0 { vec![(false, least)] } else { Vec::new() }
}

/// The concrete over the bars of a section: over the stirrups, and over the bars that go through.
fn covers(v: &View) -> Vec<(bool, f64)> {
    let edges: Vec<(P2, P2)> = v.outline.iter().flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()]))).collect();
    let far = |p: P2| edges.iter().map(|(a, b)| apart(p, *a, *b)).fold(f64::INFINITY, f64::min);
    let within = |p: P2| crate::sheet::place::inside(p, &v.outline);
    let least = |dot: bool| v.bars.iter().flat_map(|b| b.lines.iter().filter(move |l| l.dot == dot).flat_map(|l| l.points.iter()).map(|p| (*p, b.diameter / 2.0))).filter(|(p, _)| within(*p)).map(|(p, r)| far(p) - r).fold(f64::INFINITY, f64::min);
    [(true, least(false)), (false, least(true))].into_iter().filter(|c| c.1.is_finite() && c.1 > 0.0).collect()
}

/// The laps of bars that go on in one another: the least of each diameter, in millimetres. Bars that lie beside one another over
/// most of their length are a pair and no lap.
fn laps(rods: &[&Rod]) -> Vec<(f64, f64)> {
    let mut by: BTreeMap<i64, f64> = BTreeMap::new();
    let straight: Vec<&&Rod> = rods.iter().filter(|r| !r.tie() && r.long > 0.5).collect();
    for (i, a) in straight.iter().enumerate() {
        for b in &straight[i + 1..] {
            if (a.r - b.r).abs() > 1e-4 || dot(a.along, b.along).abs() < 0.999 {
                continue;
            }
            let w = sub(b.from, a.from);
            let off = sub(w, mul(a.along, dot(w, a.along)));
            if crate::solids::len(off) > 4.0 * a.d() {
                continue;
            }
            let (p, q) = (a.span(a.along), b.span(a.along));
            let over = p.1.min(q.1) - p.0.max(q.0);
            if over > 5.0 * a.d() && over < 0.6 * a.long.min(b.long) {
                let e = by.entry((mm(a.d()) * 10.0).round() as i64).or_insert(f64::INFINITY);
                *e = e.min(mm(over));
            }
        }
    }
    by.into_iter().map(|(d, l)| (d as f64 / 10.0, l)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(at: &[f64]) -> Vec<(usize, i64, Option<(i64, i64)>)> {
        let r = |x: f64| x.round() as i64;
        let z = runs(at);
        assert_eq!(z.iter().map(|z| z.n).sum::<usize>(), at.len(), "every bar is in one row");
        z.iter().map(|z| (z.n, r(z.step), z.of.map(|(a, b)| (r(a), r(b))))).collect()
    }

    #[test]
    fn bars_beside_one_another_are_a_row_with_one_step_or_with_two_numbers() {
        assert_eq!(told(&[0.0, 200.0, 400.0, 600.0]), [(4, 200, None)]);
        // one has stepped aside by the thickness of a bar
        assert_eq!(told(&[0.0, 200.0, 410.0, 600.0, 800.0]), [(5, 200, Some((190, 210)))]);
        // two steps are two rows, and no bar is in both
        assert_eq!(told(&[0.0, 100.0, 200.0, 300.0, 400.0, 700.0, 1000.0, 1300.0]), [(5, 100, None), (3, 300, None)]);
        // bars at both sides of an opening are no row
        assert_eq!(told(&[0.0, 1500.0]), [(1, 0, None), (1, 0, None)]);
    }

    #[test]
    fn the_zones_of_stirrups_share_their_ends() {
        let at: Vec<f64> = (0..6).map(|i| f64::from(i) * 100.0).chain((1..6).map(|i| 500.0 + f64::from(i) * 200.0)).collect();
        let z = zones(&at);
        assert_eq!(z.iter().map(|z| (z.from.round(), z.step.round(), z.n)).collect::<Vec<_>>(), [(0.0, 100.0, 6), (500.0, 200.0, 6)]);
    }
}
