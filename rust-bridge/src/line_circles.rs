// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Circles and arcs that a drawing holds as straight pieces: some programs write every curve as short lines end to end (or
//! as one polyline), with the corners rounded to the step of a plotter. `line_circles` finds them in the model and in the
//! blocks, a touch on one of the lines (`pick_at`) tells the whole curve, and the edit `make_circles` puts a `CIRCLE` or an
//! `ARC` in its place.
//!
//! The pieces of a curve follow each other in steps of about one length and one turn, and their corners lie on a circle, as
//! well as the rounding lets them. How much that is the drawing tells: by the step of the grid that all its corners stand on
//! ([`grid_step`]), else by the circles that are ones for sure, else by several good arcs. So it does not matter which of the
//! curves have been made already.
//!
//! - **A circle** goes once round. From [`SURE`] pieces on it is one by itself. An octagon may be meant as an octagon: a
//!   ring of fewer pieces, [`FEWEST`] at least, counts only in a drawing that has a larger ring of more pieces, for a
//!   program that draws circles so takes fewer pieces for smaller ones, or where the grid is too coarse to tell the two apart.
//! - **An arc** ends where the lines go on in another way: straight, or not at all. From [`SURE_ARC`] pieces on it is one
//!   by itself, of fewer, [`FEWEST_ARC`] at least, only in a drawing with a grid, such circles or such arcs. A curve that
//!   only bends more here and less there (a contour line, an ellipse, a spline) is no arc, and neither is a piece of it.
//! - A step of the rounding that stands between two pieces as a tiny line of its own belongs to the curve.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::{PI, TAU};
use std::hash::{BuildHasherDefault, Hasher};

use acadrust::entities::{Arc, Circle, EntityCommon, EntityType};
use acadrust::types::{Handle, Vector3};
use acadrust::CadDocument;
use serde_json::{json, Map, Value};

use crate::draw_ops::parse_handle;
use crate::refusal::Refusal;
use crate::scene_build::guid_from_xdata;
use crate::view::ApiErr;

const SURE: usize = 12;
const FEWEST: usize = 8;
const MOST: usize = 720;
const SURE_ARC: usize = 8;
const FEWEST_ARC: usize = 5;
/// One polyline of fewer pieces is a polygon that somebody drew.
const POLYLINE: usize = 20;
/// A piece this much shorter than its neighbours is a step of the rounding.
const TINY: f64 = 0.2;
/// Corners this near to a curve, in parts of its radius, are on it in any drawing with such curves.
const GOOD: f64 = 0.006;
/// The pieces of one curve are no more than this much shorter or longer than each other.
const ALIKE: f64 = 1.8;

type P2 = [f64; 2];

/// One circle or arc made of straight pieces.
pub(crate) struct Ring {
    /// The lines in their order along the curve, or the one polyline.
    pub parts: Vec<Handle>,
    pub pieces: usize,
    pub center: P2,
    pub z: f64,
    pub radius: f64,
    /// Where an arc begins and ends, counter-clockwise, radians; `None`: a whole circle.
    pub arc: Option<[f64; 2]>,
    /// How far the farthest corner is from the curve.
    pub off: f64,
    /// The block that it is in; `None`: the model.
    pub block: Option<String>,
}

/// The circles and arcs of a drawing, and which of them an object belongs to.
#[derive(Default)]
pub(crate) struct Rings {
    pub all: Vec<Ring>,
    of: HashMap<Handle, usize>,
}

struct Piece {
    h: Handle,
    ends: [P2; 2],
    z: f64,
    len: f64,
    /// Lines of another layer or colour are not a part of the same curve.
    look: usize,
}

/// A curve on its own: where its centre is, its radius, how far the farthest corner is off.
struct Fit {
    center: P2,
    radius: f64,
    off: f64,
}

impl Rings {
    pub(crate) fn find(doc: &CadDocument) -> Rings {
        let mut found = Vec::new();
        let mut open: Vec<(Option<String>, Lines)> = Vec::new();
        for (block, all) in spaces(doc) {
            let (mut own, pieces) = read(all);
            let mut lines = Lines::new(pieces);
            own.extend(lines.circles());
            found.extend(own.into_iter().map(|r| Ring { block: block.clone(), ..r }));
            open.push((block, lines));
        }
        // how the drawing rounds: by the grid that its corners stand on, which is there whatever has been made of the curves
        // already, or by the circles that it has for sure
        let grid = open.first().and_then(|(_, model)| grid_step(&model.pieces));
        let largest = found.iter().fold(0.0, |m: f64, r| m.max(r.radius));
        let middle = |mut offs: Vec<f64>| {
            offs.sort_by(f64::total_cmp);
            offs.get(offs.len() / 2).copied()
        };
        let mut noise = grid.map(|g| g * 0.47).or(middle(found.iter().map(|r| r.off).collect()));
        if noise.is_none() {
            // no circle is left, or none was there: several good arcs tell the same
            for (block, lines) in &mut open {
                found.extend(lines.arcs(None).into_iter().map(|r| Ring { block: block.clone(), ..r }));
            }
            let good: Vec<f64> = found.iter().filter(|r| r.off < r.radius * GOOD).map(|r| r.off).collect();
            noise = (good.len() >= 3).then(|| middle(good)).flatten();
        }
        for (block, mut lines) in open {
            let mut more = lines.small_circles(largest, grid, noise);
            more.extend(lines.arcs(noise));
            found.extend(more.into_iter().map(|r| Ring { block: block.clone(), ..r }));
        }
        let of = found.iter().enumerate().flat_map(|(i, r)| r.parts.iter().map(move |h| (*h, i))).collect();
        Rings { all: found, of }
    }

    pub(crate) fn with(&self, h: Handle) -> Option<&Ring> {
        self.of.get(&h).map(|i| &self.all[*i])
    }

    /// Those of a block and of the blocks that stand in it.
    fn in_block(&self, doc: &CadDocument, name: &str) -> Result<Vec<usize>, ApiErr> {
        if !doc.block_records.contains(name) {
            return Err(("not_found".to_string(), format!("the drawing has no block named {name}")));
        }
        let inside = with_nested(doc, name);
        Ok((0..self.all.len()).filter(|i| self.all[*i].block.as_ref().is_some_and(|b| inside.contains(&b.to_uppercase()))).collect())
    }
}

/// The model and the blocks that a person has made; the blocks of dimensions and tables are made anew by the programs.
fn spaces(doc: &CadDocument) -> Vec<(Option<String>, Vec<&EntityType>)> {
    let own = |n: &str| !n.is_empty() && (!n.starts_with('*') || n.starts_with("*U"));
    let blocks = doc.block_records.iter().filter(|b| !b.is_layout() && !b.flags.is_xref && !b.flags.is_xref_overlay && own(&b.name));
    std::iter::once((None, doc.model_space_entities().collect())).chain(blocks.map(|b| (Some(b.name.clone()), doc.entities_in_block(&b.name).collect()))).collect()
}

/// The names of a block and of the blocks in it, in capitals: a reference may write a name in its own way.
fn with_nested(doc: &CadDocument, name: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut todo = vec![name.to_string()];
    while let Some(n) = todo.pop() {
        if out.insert(n.to_uppercase()) {
            todo.extend(doc.entities_in_block(&n).filter_map(|e| if let EntityType::Insert(i) = e { Some(i.block_name.clone()) } else { None }));
        }
    }
    out
}

/// The polylines that are a circle or an arc by themselves, and the lines to look through.
fn read(all: Vec<&EntityType>) -> (Vec<Ring>, Vec<Piece>) {
    let mut rings = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut looks: HashMap<(&str, String), usize> = HashMap::new();
    for e in all.into_iter().filter(|e| !e.common().invisible) {
        let h = e.common().handle;
        match e {
            EntityType::Line(l) if (l.start.z - l.end.z).abs() <= 1e-9 => {
                let ends = [[l.start.x, l.start.y], [l.end.x, l.end.y]];
                let len = apart(ends[0], ends[1]);
                if len > 0.0 && len.is_finite() {
                    let c = e.common();
                    let next = looks.len();
                    let look = *looks.entry((&c.layer, format!("{:?} {:?} {}", c.color, c.line_weight, c.linetype))).or_insert(next);
                    pieces.push(Piece { h, ends, z: l.start.z, len, look });
                }
            }
            EntityType::LwPolyline(p) if p.normal.z == 1.0 && p.constant_width == 0.0 => {
                if p.vertices.len() < POLYLINE || p.vertices.iter().any(|v| v.bulge != 0.0 || v.start_width != 0.0 || v.end_width != 0.0) {
                    continue;
                }
                let mut pts: Vec<P2> = p.vertices.iter().map(|v| [v.location.x, v.location.y]).collect();
                let twice = pts.first() == pts.last();
                if twice {
                    pts.pop();
                }
                let one = |pieces: usize, f: Fit, arc: Option<[f64; 2]>| Ring { parts: vec![h], pieces, center: f.center, z: p.elevation, radius: f.radius, arc, off: f.off, block: None };
                if twice || p.is_closed {
                    rings.extend(circle_through(&pts, None).map(|f| one(pts.len(), f, None)));
                } else {
                    rings.extend(arc_through(&pts, None).map(|(f, a)| one(pts.len() - 1, f, Some(a))));
                }
            }
            _ => {}
        }
    }
    (rings, pieces)
}

fn apart(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn minus(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// The turn from one way to another, to the left.
fn turn(u: P2, v: P2) -> f64 {
    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
}

/// Which pieces end where.
struct Ends {
    /// Ends that are nearer than this are one point: programs write both from one number.
    step: f64,
    /// The last of the ends in a cell; `before` names the one before it. End `e` is of piece `e / 2`.
    last: HashMap<[i64; 2], u32, BuildHasherDefault<CellHasher>>,
    before: Vec<u32>,
}

const NONE: u32 = u32::MAX;

impl Ends {
    fn of(pieces: &[Piece]) -> Ends {
        let shortest = pieces.iter().map(|p| p.len).fold(f64::INFINITY, f64::min);
        let reach = pieces.iter().flat_map(|p| p.ends).flatten().fold(0.0, |m: f64, x| m.max(x.abs()));
        let mut out = Ends { step: (shortest * 0.01).max(reach * 1e-12), last: HashMap::default(), before: Vec::with_capacity(pieces.len() * 2) };
        out.last.reserve(pieces.len());
        for (e, p) in pieces.iter().flat_map(|p| p.ends).enumerate() {
            out.before.push(out.last.insert(out.cell(p), e as u32).unwrap_or(NONE));
        }
        out
    }

    fn cell(&self, p: P2) -> [i64; 2] {
        p.map(|x| (x / (self.step * 32.0)).floor() as i64)
    }

    /// The pieces that may have an end at this point: those of its cell, and of the next one when it lies on the edge.
    fn near(&self, p: P2) -> impl Iterator<Item = usize> + '_ {
        let (lo, hi) = (self.cell(p.map(|x| x - self.step)), self.cell(p.map(|x| x + self.step)));
        (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).map(move |y| [x, y])).flat_map(|c| {
            let first = self.last.get(&c).copied().unwrap_or(NONE);
            std::iter::successors(Some(first), |e| self.before.get(*e as usize).copied()).take_while(|e| *e != NONE).map(|e| e as usize / 2)
        })
    }
}

/// The numbers of a cell are spread enough: a hash that guards against hostile keys would take most of the time.
#[derive(Default)]
struct CellHasher(u64);

impl Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.chunks(8).for_each(|c| self.write_i64(c.iter().fold(0, |x, b| x << 8 | i64::from(*b))));
    }

    fn write_i64(&mut self, x: i64) {
        self.0 = (self.0.rotate_left(26) ^ x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 29;
    }
}

/// The way along the lines from one of them: as long as the next one turns to the same side by about as much and is about as
/// long.
struct Walk {
    parts: Vec<usize>,
    /// The corners, the two ends of the way among them. A tiny step is one corner, in its middle.
    pts: Vec<P2>,
    turned: f64,
    /// It has come back to where it began.
    closed: bool,
    /// Where it stopped, the way it was going there, and the line it was on.
    stop: (P2, P2, usize),
}

struct Lines {
    pieces: Vec<Piece>,
    ends: Ends,
    used: Vec<bool>,
    /// Closed ways of too few pieces to be circles by themselves, or with corners farther off than a circle has them that
    /// nothing else is known of.
    few: Vec<Walk>,
    /// From these no line goes on along the piece, by the side that it would turn to.
    last: Vec<[bool; 2]>,
}

impl Lines {
    fn new(pieces: Vec<Piece>) -> Lines {
        let ends = Ends::of(&pieces);
        Lines { used: vec![false; pieces.len()], last: vec![[false; 2]; pieces.len()], ends, pieces, few: Vec::new() }
    }

    fn same(&self, a: P2, b: P2) -> bool {
        apart(a, b) <= self.ends.step
    }

    /// The lines that go on from the point `b`: the other end of each.
    fn on_from(&self, b: P2, of: usize) -> impl Iterator<Item = (usize, P2)> + '_ {
        let (look, z) = (self.pieces[of].look, self.pieces[of].z);
        self.ends.near(b).filter_map(move |j| {
            let p = &self.pieces[j];
            if self.used[j] || p.look != look || p.z != z {
                return None;
            }
            if self.same(p.ends[0], b) {
                Some((j, p.ends[1]))
            } else {
                self.same(p.ends[1], b).then_some((j, p.ends[0]))
            }
        })
    }

    /// Walks from the line `first`, along it or against it, turning to the left (`side` 1) or to the right (-1).
    fn walk(&self, first: usize, along: bool, side: f64) -> Walk {
        let [s, e] = self.pieces[first].ends;
        let (start, mut b) = if along { (s, e) } else { (e, s) };
        let mut w = Walk { parts: vec![first], pts: vec![start, b], turned: 0.0, closed: false, stop: (b, minus(b, start), first) };
        let (mut u, mut here, mut steps) = (minus(b, start), first, 0usize);
        while w.parts.len() <= MOST {
            let len = self.pieces[here].len;
            let mean = (steps > 0).then(|| w.turned / steps as f64);
            // the next one from the point `at`: how unlike the others it is, its number, its other end, its turn
            let next = |at: P2| {
                self.on_from(at, here)
                    .filter(|(j, _)| *j != here)
                    .filter_map(|(j, c)| {
                        let (ratio, t) = (self.pieces[j].len / len, turn(u, minus(c, at)) * side);
                        let fits = (1.0 / ALIKE..ALIKE).contains(&ratio) && (0.01..1.1).contains(&t) && mean.is_none_or(|m| (0.25..2.6).contains(&(t / m)));
                        fits.then(|| (ratio.ln().abs() + mean.map_or(0.0, |m| (t - m).abs()), j, c, t))
                    })
                    .min_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)))
            };
            let tiny = |at: P2| self.on_from(at, here).filter(move |(j, _)| *j != here && self.pieces[*j].len <= len * TINY);
            let mut step = next(b).map(|n| (n, None));
            if step.is_none() {
                // over a step of the rounding: to the beginning, or to the next piece
                if let Some((j, _)) = tiny(b).find(|(_, c)| self.same(*c, start)).filter(|_| w.parts.len() > 2) {
                    w.parts.push(j);
                    let last = w.pts.len() - 1;
                    w.pts[last] = [0, 1].map(|k| (b[k] + start[k]) / 2.0);
                    w.pts[0] = w.pts[last];
                    w.closed = true;
                    break;
                }
                step = tiny(b).filter_map(|(j, c)| Some((next(c)?, Some((j, c))))).min_by(|p, q| p.0 .0.total_cmp(&q.0 .0));
            }
            let Some(((_, j, c, t), over)) = step else { break };
            if w.parts.contains(&j) {
                break; // round, but past the beginning: another piece will begin on the ring itself
            }
            let from = over.map_or(b, |o: (usize, P2)| {
                w.parts.push(o.0);
                let last = w.pts.len() - 1;
                w.pts[last] = [0, 1].map(|k| (b[k] + o.1[k]) / 2.0);
                o.1
            });
            w.parts.push(j);
            w.pts.push(c);
            w.turned += t;
            steps += 1;
            (u, b, here) = (minus(c, from), c, j);
            if self.same(c, start) {
                w.closed = true;
                break;
            }
            if w.turned > TAU + 0.5 {
                break;
            }
        }
        w.stop = (b, u, here);
        w
    }

    /// Whether the lines go on where a way stopped, as a curve does that bends more here and less there: two more of about
    /// the same length, one after the other, that bend a little.
    fn bends_on(&self, (b, u, here): (P2, P2, usize), way: &[usize]) -> bool {
        let len = self.pieces[here].len;
        let like = |at: P2, u: P2, but: usize| {
            self.on_from(at, here).filter(move |(j, c)| *j != but && !way.contains(j) && (1.0 / ALIKE..ALIKE).contains(&(self.pieces[*j].len / len)) && turn(u, minus(*c, at)).abs() < 0.8).collect::<Vec<_>>()
        };
        like(b, u, here).into_iter().any(|(j, c)| !like(c, minus(c, b), j).is_empty())
    }

    fn ring(&self, w: &Walk, f: Fit, arc: Option<[f64; 2]>) -> Ring {
        Ring { parts: w.parts.iter().map(|i| self.pieces[*i].h).collect(), pieces: w.parts.len(), center: f.center, z: self.pieces[w.parts[0]].z, radius: f.radius, arc, off: f.off, block: None }
    }

    /// The circles that are ones by themselves. Two that share a corner lead into each other until one of them is known.
    fn circles(&mut self) -> Vec<Ring> {
        let mut out = Vec::new();
        loop {
            let more = self.circles_once();
            if more.is_empty() {
                return out;
            }
            out.extend(more);
        }
    }

    fn circles_once(&mut self) -> Vec<Ring> {
        // every line of a way that leads nowhere leads there too, walked in the same sense
        let mut idle = vec![[false; 2]; self.pieces.len()];
        let mut out = Vec::new();
        self.few.clear();
        for first in 0..self.pieces.len() {
            for (s, side) in [1.0, -1.0].into_iter().enumerate() {
                if self.used[first] || idle[first][s] {
                    continue;
                }
                let mut w = self.walk(first, true, side);
                if !w.closed {
                    self.last[first][s] = w.parts.len() == 1;
                    let mut at = w.pts[0];
                    for i in &w.parts {
                        let [p, q] = self.pieces[*i].ends;
                        let along = apart(p, at) < apart(q, at);
                        idle[*i][s] |= along;
                        at = if along { q } else { p };
                    }
                    continue;
                }
                w.pts.pop();
                let sure = (w.pts.len() >= SURE).then(|| circle_through(&w.pts, None)).flatten();
                if let Some(f) = sure {
                    w.parts.iter().for_each(|i| self.used[*i] = true);
                    out.push(self.ring(&w, f, None));
                } else if (FEWEST..=MOST).contains(&w.pts.len()) {
                    w.parts.iter().for_each(|i| idle[*i][s] = true);
                    self.few.push(w);
                }
            }
        }
        out
    }

    /// The circles of few pieces, in a drawing that has larger ones made of lines (the `largest` of them), or that rounds
    /// to a `grid` so coarse that such a ring is as near to a circle as the drawing can tell.
    fn small_circles(&mut self, largest: f64, grid: Option<f64>, noise: Option<f64>) -> Vec<Ring> {
        // the drawing has larger ones, or cannot tell such a ring from a circle
        let round = |f: &Fit, n: usize| n >= SURE || f.radius < largest || grid.is_some_and(|g| f.radius * (1.0 - (PI / n as f64).cos()) < g * 2.0);
        let mut out = Vec::new();
        loop {
            let before = out.len();
            for w in std::mem::take(&mut self.few) {
                if w.parts.iter().any(|i| self.used[*i]) {
                    continue;
                }
                if let Some(f) = circle_through(&w.pts, noise).filter(|f| round(f, w.pts.len())) {
                    w.parts.iter().for_each(|i| self.used[*i] = true);
                    out.push(self.ring(&w, f, None));
                }
            }
            if out.len() == before {
                return out;
            }
            out.extend(self.circles());
        }
    }

    fn arcs(&mut self, noise: Option<f64>) -> Vec<Ring> {
        let mut seen = vec![[false; 2]; self.pieces.len()];
        let mut out = Vec::new();
        for first in 0..self.pieces.len() {
            for (s, side) in [1.0, -1.0].into_iter().enumerate() {
                // the last piece of an arc is reached from the others
                if self.used[first] || seen[first][s] || self.last[first][s] {
                    continue;
                }
                let (on, back) = (self.walk(first, true, side), self.walk(first, false, -side));
                if on.closed || back.closed {
                    continue;
                }
                // the whole way, from the end of the one to the end of the other
                let mut w = Walk {
                    parts: back.parts.iter().rev().chain(&on.parts[1..]).copied().collect(),
                    pts: back.pts.iter().rev().chain(&on.pts[2..]).copied().collect(),
                    turned: on.turned + back.turned,
                    closed: false,
                    stop: on.stop,
                };
                let mut own = HashSet::new();
                if !w.parts.iter().all(|i| own.insert(*i)) {
                    continue;
                }
                w.parts.iter().for_each(|i| seen[*i][s] = true);
                let pieces = w.pts.len() - 1;
                if pieces < if noise.is_some() { FEWEST_ARC } else { SURE_ARC } || self.bends_on(on.stop, &w.parts) || self.bends_on(back.stop, &w.parts) {
                    continue;
                }
                if side < 0.0 {
                    w.parts.reverse();
                    w.pts.reverse();
                }
                if let Some((f, arc)) = arc_through(&w.pts, noise) {
                    w.parts.iter().for_each(|i| self.used[*i] = true);
                    out.push(self.ring(&w, f, Some(arc)));
                }
            }
        }
        out
    }
}

/// The step of the grid that a program has rounded the corners of all lines to, as those do that draw what a plotter would:
/// the lines are any number of steps long, one and two and three among them. A person who draws in whole centimetres has a
/// grid too, but lines of its few round numbers, and none of one step.
fn grid_step(pieces: &[Piece]) -> Option<f64> {
    let shifts = pieces.iter().flat_map(|p| [(p.ends[1][0] - p.ends[0][0]).abs(), (p.ends[1][1] - p.ends[0][1]).abs()]);
    let mut shifts: Vec<f64> = shifts.step_by((pieces.len() / 2000).max(1) | 1).filter(|x| *x > 0.0).collect();
    if shifts.len() < 200 {
        return None;
    }
    shifts.sort_by(f64::total_cmp);
    let middle = shifts[shifts.len() / 2];
    let shifts = &shifts[shifts.partition_point(|x| *x < middle * 1e-3)..];
    // how well shifts of up to 40 steps are whole numbers of `step`: 1, all of them; 0, as they fall
    let whole = |step: f64, up_to: f64| {
        let near = &shifts[..shifts.partition_point(|x| *x < up_to)];
        (near.iter().map(|x| (TAU * x / step).cos()).sum::<f64>() / near.len().max(1) as f64, near.len())
    };
    let small = shifts[shifts.len() / 50];
    (1..=3).find_map(|k| {
        let about = small / k as f64;
        let best = (-40..=40).map(|i| about * (1.0 + i as f64 * 0.002)).map(|s| (s, whole(s, about * 40.0))).max_by(|a, b| a.1 .0.total_cmp(&b.1 .0))?;
        let (step, (fit, n)) = best;
        let every = [2.0, 3.0, 5.0].iter().all(|m| whole(step * m, about * 40.0).0 < 0.4);
        (fit > 0.9 && n >= 100 && every).then_some(step)
    })
}

/// The least squares of x² + y² = ax + by + c, about the middle of the corners.
fn nearest_circle(pts: &[P2]) -> Option<(P2, f64)> {
    let n = pts.len() as f64;
    let mid = [0, 1].map(|k| pts.iter().map(|p| p[k]).sum::<f64>() / n);
    let (mut uu, mut uv, mut vv, mut uw, mut vw, mut ww) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in pts {
        let [u, v] = minus(*p, mid);
        let w = u * u + v * v;
        (uu, uv, vv, uw, vw, ww) = (uu + u * u, uv + u * v, vv + v * v, uw + u * w, vw + v * w, ww + w);
    }
    let det = uu * vv - uv * uv;
    if !(det > (uu + vv) * (uu + vv) * 1e-9) {
        return None;
    }
    let (a, b) = ((uw * vv - vw * uv) / det / 2.0, (vw * uu - uw * uv) / det / 2.0);
    let r = (ww / n + a * a + b * b).sqrt();
    r.is_finite().then_some(([mid[0] + a, mid[1] + b], r))
}

/// How far a corner may be off. In a drawing with circles made of lines it is known how much its rounding is (`noise`).
/// Else the fewer the pieces, the smaller the circle that a program draws so, and the more the rounding of a corner shows.
fn may_be_off(n: usize, r: f64, noise: Option<f64>) -> f64 {
    match noise {
        Some(noise) => (noise * 2.2).clamp(r * GOOD, r * 0.16),
        None => r * if n < 16 { 0.07 } else if n < 24 { 0.04 } else { 0.02 },
    }
}

/// The circle that the corners of a ring lie on; `None` when they lie on none.
fn circle_through(pts: &[P2], noise: Option<f64>) -> Option<Fit> {
    let n = pts.len();
    if !(FEWEST..=MOST).contains(&n) {
        return None;
    }
    let (center, r) = nearest_circle(pts)?;
    let far: Vec<f64> = pts.iter().map(|p| apart(*p, center) - r).collect();
    let off = far.iter().fold(0.0, |m: f64, x| m.max(x.abs()));
    let may = may_be_off(n, r, noise);
    if off > may {
        return None;
    }
    // once round, in steps of about one size: no flat side, no second turn
    let way: Vec<f64> = pts.iter().map(|p| (p[1] - center[1]).atan2(p[0] - center[0])).collect();
    let steps: Vec<f64> = (0..n).map(|i| (way[(i + 1) % n] - way[i] + PI).rem_euclid(TAU) - PI).collect();
    let mean = steps.iter().sum::<f64>() / n as f64;
    if (mean.abs() * n as f64 - TAU).abs() > 1e-6 || steps.iter().any(|s| !(0.3..2.0).contains(&(s / mean))) {
        return None;
    }
    // an ellipse is out twice a turn, by more than a rounding that is not the same both ways
    let twice = [f64::cos as fn(f64) -> f64, f64::sin].map(|f| 2.0 / n as f64 * way.iter().zip(&far).map(|(w, d)| d * f(2.0 * w)).sum::<f64>());
    let (wave, spread) = (twice[0].hypot(twice[1]), far.iter().map(|d| d * d).sum::<f64>() / n as f64);
    if wave > may * 0.4 + noise.unwrap_or(0.0) && wave * wave / 2.0 > spread * 0.7 {
        return None;
    }
    Some(Fit { center, radius: r, off })
}

/// The arc that the corners of a way lie on, the way going counter-clockwise, and where it begins and ends; `None` when they
/// lie on none. A drawing that has circles made of lines (`noise`) has arcs of few pieces as well.
fn arc_through(pts: &[P2], noise: Option<f64>) -> Option<(Fit, [f64; 2])> {
    let n = pts.len() - 1;
    if !(if noise.is_some() { FEWEST_ARC } else { SURE_ARC }..=MOST).contains(&n) {
        return None;
    }
    let (mut center, mut r) = nearest_circle(pts)?;
    let farthest = |c: P2, r: f64| pts.iter().fold(0.0, |m: f64, p| m.max((apart(*p, c) - r).abs()));
    let mut off = farthest(center, r);
    // a drawing without such circles may be anything: its corners have to be where an arc has them
    let may = noise.map_or(r * 0.01, |_| may_be_off(n, r, noise));
    let noise = noise.unwrap_or(0.0);
    if off > may {
        return None;
    }
    let on = |c: P2, i: usize| (pts[i][1] - c[1]).atan2(pts[i][0] - c[0]);
    let span = |c: P2, i: usize, j: usize| (i..j).map(|k| (on(c, k + 1) - on(c, k) + PI).rem_euclid(TAU) - PI).sum::<f64>();
    let whole = span(center, 0, n);
    if !(if n < SURE_ARC { 0.87 } else { 0.6 }..TAU * 0.98).contains(&whole.abs()) {
        return None;
    }
    // it bends as much everywhere: at its beginning, in its middle and at its end
    let third = n / 3;
    let lengths: Vec<f64> = pts.windows(2).map(|w| apart(w[0], w[1])).collect();
    let bend = |from: usize, to: usize| {
        let way = |k: usize| minus(pts[k + 1], pts[k]);
        let turned: f64 = (from..to - 1).map(|k| turn(way(k), way(k + 1))).sum();
        turned / (lengths[from..to].iter().sum::<f64>() - (lengths[from] + lengths[to - 1]) / 2.0)
    };
    let piece = lengths.iter().sum::<f64>() / n as f64;
    let far: Vec<f64> = pts.iter().map(|p| apart(*p, center) - r).collect();
    if n >= SURE_ARC {
        let all = bend(0, n);
        let short = third.max(3);
        // the rounding turns the first and the last piece of a third a little
        let rough = (far.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).powi(2)).sum::<f64>() / (n - 1) as f64 / 6.0).sqrt() * 1.5;
        let slack = 0.06 + 3.0 * rough / (piece * (all * piece).abs() * (short - 1) as f64);
        if [(0, short), ((n - short) / 2, (n + short) / 2), (n - short, n)].iter().any(|(i, j)| (bend(*i, *j) / all - 1.0).abs() > slack) {
            return None;
        }
    }
    // corners that are off by the rounding are off this way and that; a curve that is no arc is off in long waves
    let (jumps, size) = (far.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>(), far.iter().map(|d| d * d).sum::<f64>());
    if n >= SURE_ARC && off > r * 0.002 && off > noise && jumps < size * 0.6 {
        return None;
    }
    // what stands at its ends goes on standing there: the circle through both ends, when it is about as near to the others
    let (first, last) = (pts[0], pts[n]);
    let (mid, chord) = ([0, 1].map(|k| (first[k] + last[k]) / 2.0), minus(last, first));
    let half = chord[0].hypot(chord[1]) / 2.0;
    if half > r * 0.2 {
        let side = [-chord[1] / half / 2.0, chord[0] / half / 2.0];
        let rows = pts[1..n].iter().map(|p| {
            let q = minus(*p, mid);
            (2.0 * (side[0] * q[0] + side[1] * q[1]), q[0] * q[0] + q[1] * q[1] - half * half)
        });
        let (ab, aa) = rows.fold((0.0, 0.0), |(ab, aa), (a, b)| (ab + a * b, aa + a * a));
        let t = ab / aa;
        let (c, s) = ([mid[0] + side[0] * t, mid[1] + side[1] * t], half.hypot(t));
        let o = farthest(c, s);
        if t.is_finite() && o <= may && o <= (off * 2.0).max(noise * 1.5) {
            (center, r, off) = (c, s, o);
        }
    }
    let ends = [on(center, 0), on(center, n)].map(|a| a.rem_euclid(TAU));
    Some((Fit { center, radius: r, off }, if whole > 0.0 { ends } else { [ends[1], ends[0]] }))
}

fn told(r: &Ring) -> Value {
    let mut out = json!({
        "center": r.center,
        "radius": r.radius,
        "pieces": r.pieces,
        "deviation": r.off,
        "handles": r.parts.iter().map(|h| format!("{:X}", h.value())).collect::<Vec<_>>(),
    });
    if let Some(a) = r.arc {
        out["a0"] = json!(a[0].to_degrees());
        out["a1"] = json!(a[1].to_degrees());
    }
    if let Some(b) = &r.block {
        out["block"] = json!(b);
    }
    out
}

/// `line_circles`: the circles and arcs that are made of straight pieces, in the model and in the blocks; with `block` those
/// of this block and of the blocks in it.
pub(crate) fn list(doc: &CadDocument, rings: &Rings, q: &Value) -> Result<Value, ApiErr> {
    let chosen = match q.get("block").and_then(|x| x.as_str()) {
        Some(name) => rings.in_block(doc, name)?,
        None => (0..rings.all.len()).collect(),
    };
    let (arcs, circles): (Vec<&Ring>, Vec<&Ring>) = chosen.iter().map(|i| &rings.all[*i]).partition(|r| r.arc.is_some());
    let told = |all: Vec<&Ring>| all.into_iter().map(told).collect::<Vec<_>>();
    Ok(json!({"total": chosen.len(), "circles": told(circles), "arcs": told(arcs)}))
}

/// Whether a reply of `pick_at` has something that can be a part of such a curve.
pub(crate) fn may_be_in(reply: &Value) -> bool {
    reply["hits"].as_array().into_iter().flatten().any(|h| matches!(h["ty"].as_str(), Some("LINE" | "LWPOLYLINE")))
}

/// The hits of `pick_at` that are pieces of a circle or an arc tell it (`circle`, `arc`), and with it `line_circles`, how
/// many there are in the drawing.
pub(crate) fn tell(rings: &Rings, reply: &mut Value) {
    for hit in reply["hits"].as_array_mut().into_iter().flatten() {
        let Some(h) = hit["h"].as_str().and_then(|h| parse_handle(h).ok()) else { continue };
        if let Some(r) = rings.with(h) {
            hit[if r.arc.is_some() { "arc" } else { "circle" }] = told(r);
            hit["line_circles"] = json!(rings.all.len());
        }
    }
}

/// The edit `make_circles`: `{handles: [...]}`, one piece of each curve is enough, `{block: NAME}` for those of a block and
/// of the blocks in it, or `{all: true}`. The pieces go, a `CIRCLE` or an `ARC` with the look of the first of them comes.
/// Returns what was made, what went, and the numbers.
pub(crate) fn make(doc: &mut CadDocument, p: &Value) -> Result<(Vec<String>, Vec<String>, Map<String, Value>), ApiErr> {
    let rings = Rings::find(doc);
    let none = |param: &'static str, words: String| ApiErr::from(Refusal::bad("not_a_line_circle", words).param(param));
    let chosen: Vec<usize> = if p.get("all").and_then(|x| x.as_bool()) == Some(true) {
        (0..rings.all.len()).collect()
    } else if let Some(name) = p.get("block").and_then(|x| x.as_str()) {
        Some(rings.in_block(doc, name)?).filter(|all| !all.is_empty()).ok_or_else(|| none("block", format!("the block {name} has no circles and arcs made of lines")))?
    } else {
        let named = p.get("handles").and_then(|x| x.as_array()).filter(|a| !a.is_empty());
        let named = named.ok_or_else(|| ApiErr::from(Refusal::bad("param_missing", "make_circles needs \"handles\" (a line of each circle or arc), \"block\" or \"all\": true").param("handles")))?;
        let mut out = Vec::new();
        for h in named {
            let text = h.as_str().unwrap_or_default();
            let i = *rings.of.get(&parse_handle(text)?).ok_or_else(|| none("handles", format!("{text} is not a piece of a circle or an arc made of lines")))?;
            if !out.contains(&i) {
                out.push(i);
            }
        }
        out
    };
    if chosen.is_empty() {
        return Err(none("all", "the drawing has no circles and arcs made of lines".to_string()));
    }
    let (mut made, mut gone, mut numbers) = (Vec::new(), Vec::new(), BTreeMap::from([("circles", 0), ("arcs", 0), ("pieces", 0)]));
    for r in chosen.into_iter().map(|i| &rings.all[i]) {
        let common = look_of(doc, r);
        let center = Vector3::new(r.center[0], r.center[1], r.z);
        let e = match r.arc {
            None => EntityType::Circle(Circle { common, center, radius: r.radius, ..Circle::new() }),
            Some([a, b]) => EntityType::Arc(Arc { common, center, radius: r.radius, start_angle: a, end_angle: b, ..Arc::new() }),
        };
        for h in &r.parts {
            doc.remove_entity(*h);
            gone.push(format!("{:X}", h.value()));
        }
        let h = doc.add_entity(e).map_err(|m| ("edit_failed".to_string(), format!("cannot add it: {m}")))?;
        made.push(format!("{:X}", h.value()));
        *numbers.get_mut(if r.arc.is_some() { "arcs" } else { "circles" }).expect("it is there") += 1;
        *numbers.get_mut("pieces").expect("it is there") += r.pieces;
    }
    Ok((made, gone, numbers.into_iter().map(|(k, n)| (k.to_string(), json!(n))).collect()))
}

/// What the new object takes over from the first of its pieces: where it is, its layer, its look, and whose it is.
fn look_of(doc: &CadDocument, r: &Ring) -> EntityCommon {
    let whose = |h: &Handle| doc.get_entity(*h).and_then(guid_from_xdata);
    let mut c = doc.get_entity(r.parts[0]).expect("it was just found").common().clone();
    c.handle = Handle::NULL;
    c.reactors.clear();
    c.xdictionary_handle = None;
    c.graphic_data = None;
    // an element stays the same element, unless its pieces were of several
    if r.parts.iter().any(|h| whose(h) != whose(&r.parts[0])) {
        c.extended_data.remove_record("SKT");
    }
    c
}
