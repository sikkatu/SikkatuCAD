// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `find_route {from, to, ...}`: the way of a run from one port to another round what is built.
//!
//! - Columns, beams, footings, piles, stairs, doors, windows, equipment and other runs are closed. A wall is passed square
//!   to it and a slab upright, each for a price; nothing goes along inside of one.
//! - The way turns by right angles along the walls of the building. A turn is only made where its bend has room, and the
//!   straight piece between two bends is no shorter than the system asks for: that is a condition and no price.
//! - A drain never rises on its way. Where its bends know no right angle a corner in plan is cut by two bends of 45.
//! - Up to three ways: the short one, the one with the fewest bends, and the one that keeps to the walls and the ceilings.
//! - Without a way the reply names what stands in it.
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{dot, guid, is_a, unit, V3};
use super::ifc_mep::{bend_set, name_of, PortInfo};
use super::ifc_mep_rules::{least_slope, min_straight};
use super::ifc_palette::system_rules;
use super::ifc_penetration::{bodies, ids_of};
use super::ifc_shape::{add, mul, norm, sub};

/// How far the way may go round what lies between the two ports, metres.
const ROUND: f64 = 3.0;
/// Lines of the grid along one axis at the most.
const LINES: usize = 60;
/// The price of a hole in a wall and in a slab, in metres of pipe.
const WALL: f64 = 1.0;
const SLAB: f64 = 2.0;
/// The price of what is closed, when it is only asked what stands in the way.
const CLOSED: f64 = 1000.0;
/// A search for the best way looks at so many turns; one that needs more goes for the goal and takes a good way.
const MOST: [(f64, usize); 3] = [(1.0, 40_000), (1.6, 80_000), (4.0, 120_000)];

const CLOSED_CLASSES: &[&str] = &[
    "IfcColumn", "IfcBeam", "IfcMember", "IfcPlate", "IfcFooting", "IfcPile", "IfcStair", "IfcStairFlight", "IfcRamp", "IfcRampFlight", "IfcRailing", "IfcDoor",
    "IfcWindow", "IfcDistributionElement", "IfcFurnishingElement", "IfcTransportElement",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Closed,
    /// Passed square to the direction, for a price.
    Host(V3, f64),
}

struct Block {
    id: EntityId,
    kind: Kind,
    lo: V3,
    hi: V3,
    tris: Vec<[V3; 3]>,
    /// The first and the last piece of the way pass it freely: it is what they start and end at.
    own: bool,
    /// What the way keeps away from it besides: it was met by the slope or by a corner that was cut.
    more: f64,
}

/// What is to be laid.
pub(super) struct Run {
    /// Half of the size across and what has to stay free round it.
    pub half: f64,
    pub clear: f64,
    pub radius: f64,
    pub straight: f64,
    /// The bends of the system turn by a right angle.
    pub square: bool,
    /// The slope that a drain keeps, from the first port to the last (below zero: it flows the other way).
    pub fall: Option<f64>,
}

impl Run {
    pub fn of(system: Option<&str>, across: f64, bend_radius: Option<f64>, slope: f64, from_gives: bool) -> Run {
        let rules = system.and_then(system_rules);
        let (angles, gives) = rules.map(bend_set).unwrap_or_default();
        let square = angles.is_empty() || angles.iter().any(|a| (a - 90.0).abs() <= gives.max(0.5));
        let least = system.and_then(|s| least_slope(s, across));
        Run {
            half: across / 2.0,
            clear: rules.and_then(|r| r["wall_clearance"].as_f64()).unwrap_or(0.02),
            radius: bend_radius.unwrap_or(1.5 * across),
            straight: min_straight(system, across),
            square,
            fall: least.map(|l| slope.max(l) * if from_gives { 1.0 } else { -1.0 }),
        }
    }

    /// Metres that a corner takes of its two pieces; `level`: it turns in plan.
    fn takes(&self, level: bool) -> f64 {
        if level && !self.square { self.cut() + self.radius * (22.5f64).to_radians().tan() } else { self.radius }
    }

    /// How far before a corner in plan the first of the two bends of 45 stands.
    fn cut(&self) -> f64 {
        (2.0 * self.radius * (22.5f64).to_radians().tan() + self.straight) / std::f64::consts::SQRT_2
    }
}

/// A way that was found, in the world.
pub(super) struct Way {
    pub kind: &'static str,
    pub path: Vec<V3>,
    pub length: f64,
    pub bends: usize,
    pub through: Vec<EntityId>,
}

pub(super) enum Failed {
    /// What stands in the way.
    Closed(Vec<EntityId>),
    /// A drain has less height than it needs: metres there, metres needed.
    Height(f64, f64),
    /// A port looks askew to the building, or there is no room at all.
    NoRoom,
    /// The search has given up: there may be a way.
    Lost,
}

fn seg_seg2(p: V3, u: V3, q: V3, v: V3) -> f64 {
    let w = sub(p, q);
    let (a, b, c, d, e) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let det = a * c - b * b;
    let mut s = if det > 1e-12 * (a * c).max(1e-18) { ((b * e - c * d) / det).clamp(0.0, 1.0) } else { 0.0 };
    let t = if c > 0.0 { ((b * s + e) / c).clamp(0.0, 1.0) } else { 0.0 };
    if a > 0.0 {
        s = ((b * t - d) / a).clamp(0.0, 1.0);
    }
    let x = sub(add(w, mul(u, s)), mul(v, t));
    dot(x, x)
}

fn in_triangle(p: V3, t: &[V3; 3], n: V3) -> bool {
    (0..3).all(|k| dot(super::ifc_edit::cross(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])), n) >= 0.0)
}

/// Whether the piece from `a` to `b` comes nearer to a triangle than `r`.
fn near(a: V3, b: V3, t: &[V3; 3], r: f64) -> bool {
    let n = super::ifc_edit::cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let l = norm(n);
    if l < 1e-14 {
        return false;
    }
    let (x, y) = (dot(sub(a, t[0]), n) / l, dot(sub(b, t[0]), n) / l);
    if x.min(y) > r || x.max(y) < -r {
        return false;
    }
    if x * y < 0.0 && in_triangle(add(a, mul(sub(b, a), x / (x - y))), t, n) {
        return true;
    }
    if (x.abs() < r && in_triangle(a, t, n)) || (y.abs() < r && in_triangle(b, t, n)) {
        return true;
    }
    (0..3).any(|k| seg_seg2(a, sub(b, a), t[k], sub(t[(k + 1) % 3], t[k])) < r * r)
}

/// The frame that the way turns in: upright, along the walls.
#[derive(Clone, Copy)]
struct Turned {
    c: f64,
    s: f64,
}

impl Turned {
    fn turn(&self, p: V3) -> V3 {
        [p[0] * self.c + p[1] * self.s, p[1] * self.c - p[0] * self.s, p[2]]
    }

    fn back(&self, p: V3) -> V3 {
        [p[0] * self.c - p[1] * self.s, p[0] * self.s + p[1] * self.c, p[2]]
    }
}

/// The direction that most of the walls run along, 0 to 90 degrees.
fn main_direction(tris: impl Iterator<Item = [V3; 3]>) -> f64 {
    let mut sums: HashMap<i32, (f64, f64)> = HashMap::new();
    for t in tris {
        let n = super::ifc_edit::cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let flat = n[0].hypot(n[1]);
        if flat < 1e-6 || n[2].abs() > 0.1 * flat {
            continue;
        }
        let a = n[1].atan2(n[0]).to_degrees().rem_euclid(90.0);
        // 89.9 and 0.1 are one direction
        let a = if a > 89.5 { a - 90.0 } else { a };
        let e = sums.entry(a.round() as i32).or_insert((0.0, 0.0));
        e.0 += flat;
        e.1 += flat * a;
    }
    sums.into_values().max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |(w, x)| x / w)
}

const DIRS: [V3; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];

struct Grid {
    at: [Vec<f64>; 3],
    blocks: Vec<Block>,
    run: Run,
    /// What an edge meets, by its lower node and its axis; worked out when it is asked for.
    seen: Vec<Edge>,
    /// Closed things have a price: the search asks what stands in the way.
    open: bool,
    /// A search has looked at too much and given up.
    lost: bool,
}

#[derive(Clone, Copy, Default)]
struct Edge {
    known: bool,
    shut: bool,
    /// It runs through what the way starts or ends at.
    own: bool,
    /// It lies beside a wall or a slab.
    beside: bool,
    /// It goes through something, for this price.
    through: bool,
    price: f32,
}

/// The nodes of a way and what it goes through.
type Found = (Vec<[usize; 3]>, Vec<u32>);

#[derive(PartialEq)]
struct Item {
    cost: f64,
    state: u32,
    gone: f64,
}

impl Eq for Item {}

impl Ord for Item {
    fn cmp(&self, o: &Item) -> Ordering {
        o.cost.total_cmp(&self.cost).then(o.state.cmp(&self.state))
    }
}

impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Item) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// What a way is chosen by.
#[derive(Clone, Copy)]
struct Taste {
    kind: &'static str,
    bend: f64,
    /// Metres that a metre costs which lies along nothing.
    far: f64,
}

const TASTES: [Taste; 3] = [Taste { kind: "short", bend: 0.15, far: 1.0 }, Taste { kind: "few_bends", bend: 2.0, far: 1.0 }, Taste { kind: "along_walls", bend: 0.5, far: 2.5 }];

impl Grid {
    fn node(&self, i: [usize; 3]) -> u32 {
        (i[0] + self.at[0].len() * (i[1] + self.at[1].len() * i[2])) as u32
    }

    fn place(&self, n: u32) -> [usize; 3] {
        let (x, y) = (self.at[0].len(), self.at[1].len());
        let n = n as usize;
        [n % x, n / x % y, n / (x * y)]
    }

    fn point(&self, i: [usize; 3]) -> V3 {
        [self.at[0][i[0]], self.at[1][i[1]], self.at[2][i[2]]]
    }

    /// What the piece from the node `i` one line on along the axis `k` meets.
    fn edge(&mut self, i: [usize; 3], k: usize) -> Edge {
        let key = 3 * self.node(i) as usize + k;
        if self.seen[key].known {
            return self.seen[key];
        }
        let e = self.meets(i, k, &mut Vec::new());
        self.seen[key] = e;
        e
    }

    /// Everything to ask anew.
    fn forget(&mut self) {
        self.seen = vec![Edge::default(); 3 * self.at.iter().map(Vec::len).product::<usize>()];
    }

    /// What an edge meets; `what` gets the places of the blocks that it goes through.
    fn meets(&self, i: [usize; 3], k: usize, what: &mut Vec<u32>) -> Edge {
        let a = self.point(i);
        let mut j = i;
        j[k] += 1;
        let b = self.point(j);
        let d = DIRS[2 * k];
        let mut e = Edge { known: true, ..Edge::default() };
        let mid = mul(add(a, b), 0.5);
        let next = self.run.half + 0.25;
        for (n, x) in self.blocks.iter().enumerate() {
            // a wall is held at the pipe itself, what is closed with the gap round it
            let r = self.run.half + if x.kind == Kind::Closed { self.run.clear - 0.001 + x.more } else { -0.001 };
            e.beside |= x.kind != Kind::Closed && (0..3).all(|k| mid[k] > x.lo[k] - next && mid[k] < x.hi[k] + next);
            if (0..3).any(|k| a[k].max(b[k]) < x.lo[k] - r || a[k].min(b[k]) > x.hi[k] + r) || !x.tris.iter().any(|t| near(a, b, t, r)) {
                continue;
            }
            match x.kind {
                Kind::Closed => {
                    if x.own {
                        e.own = true;
                    } else if self.open {
                        e.price += CLOSED as f32;
                        e.through = true;
                        what.push(n as u32);
                    } else {
                        e.shut = true;
                    }
                }
                Kind::Host(normal, price) => {
                    if dot(normal, d).abs() > 0.5 {
                        e.price += price as f32;
                        e.through = true;
                        what.push(n as u32);
                    } else {
                        e.shut = true;
                    }
                }
            }
        }
        e
    }

    /// The closed things that the points of a way run into, but for its two ends.
    fn met(&self, pts: &[V3]) -> Vec<usize> {
        let r = self.run.half - 0.001;
        let last = pts.len().saturating_sub(2);
        (0..self.blocks.len())
            .filter(|n| {
                let b = &self.blocks[*n];
                b.kind == Kind::Closed && pts.windows(2).enumerate().any(|(i, w)| {
                    !(b.own && (i == 0 || i == last))
                        && (0..3).all(|k| w[0][k].max(w[1][k]) > b.lo[k] - r && w[0][k].min(w[1][k]) < b.hi[k] + r)
                        && b.tris.iter().any(|t| near(w[0], w[1], t, r))
                })
            })
            .collect()
    }

    /// The best way from the node `a`, leaving it in `from`, to `z`, coming into it in `to` (places in `DIRS`).
    fn search(&mut self, a: [usize; 3], from: Option<usize>, z: [usize; 3], to: Option<usize>, taste: Taste) -> Option<Found> {
        let got = MOST.into_iter().find_map(|(haste, most)| self.look(a, from, z, to, taste, haste, most));
        self.lost |= got.is_none();
        got.flatten()
    }

    /// `None`: it has looked at too many turns; `Some(None)`: there is no way.
    fn look(&mut self, a: [usize; 3], from: Option<usize>, z: [usize; 3], to: Option<usize>, taste: Taste, haste: f64, most: usize) -> Option<Option<Found>> {
        let end_at = self.point(z);
        // the last piece has to be as long as its bend: the way goes for the place before it
        let lead = self.run.takes(true).min(self.run.takes(false));
        let goal = to.map_or(end_at, |t| sub(end_at, mul(DIRS[t], lead)));
        let mut best: HashMap<u32, (f64, u32)> = HashMap::new();
        let mut heap = BinaryHeap::new();
        // a state is a node, the direction that it was come to in (6: the start itself), and whether the piece before it is
        // long enough for a corner in plan too, which can take more than one up or down
        const STATES: u32 = 14;
        let begin = |n: u32, d: usize, plan: bool| n * STATES + d as u32 + if plan { 7 } else { 0 };
        let s0 = begin(self.node(a), 6, true);
        best.insert(s0, (0.0, s0));
        heap.push(Item { cost: 0.0, state: s0, gone: 0.0 });
        let rising = |d: usize, run: &Run| match run.fall {
            Some(f) if f > 0.0 => d == 4,
            Some(_) => d == 5,
            None => false,
        };
        let mut steps = 0;
        let end = begin(self.node(z), 6, false);
        let mut last: Option<u32> = None;
        while let Some(Item { state, gone, .. }) = heap.pop() {
            if state == end {
                last = Some(state);
                break;
            }
            if best.get(&state).is_some_and(|b| gone > b.0 + 1e-9) {
                continue;
            }
            steps += 1;
            if steps > most {
                return None;
            }
            let (node, came, plan) = (self.place(state / STATES), (state % STATES % 7) as usize, state % STATES >= 7);
            for d in 0..6 {
                let first = came == 6;
                if first && from.is_some_and(|f| f != d) || !first && d / 2 == came / 2 || rising(d, &self.run) {
                    continue;
                }
                let level_in = !first && came < 4 && d < 4;
                if level_in && !plan {
                    continue;
                }
                // a way that starts upright of itself: the first corner is the port's own
                let before = if first { 0.0 } else { self.run.takes(level_in) };
                let k = d / 2;
                let mut at = node;
                let (mut long, mut price, mut out) = (0.0, 0.0, 0.0f64);
                loop {
                    let next = if d % 2 == 0 { at[k] + 1 } else { at[k].wrapping_sub(1) };
                    if next >= self.at[k].len() {
                        break;
                    }
                    let mut on = at;
                    on[k] = next;
                    let e = self.edge(if d % 2 == 0 { at } else { on }, k);
                    let step = (self.at[k][next] - self.at[k][at[k]]).abs();
                    let there = on == z;
                    if e.shut || e.own && !first && !there {
                        break;
                    }
                    let hosts = e.through;
                    // the bend before a wall stands wholly before it
                    if hosts && long + self.run.half + self.run.clear < before - 1e-6 {
                        break;
                    }
                    let far = if taste.far > 1.0 && !e.beside { taste.far } else { 1.0 };
                    long += step;
                    price += step * far + f64::from(e.price);
                    if hosts {
                        out = long - self.run.half - self.run.clear;
                    }
                    at = on;
                    let mut offer = |to_state: u32, cost: f64, rest: f64| {
                        if best.get(&to_state).is_none_or(|b| cost < b.0 - 1e-9) {
                            best.insert(to_state, (cost, state));
                            heap.push(Item { cost: cost + rest, state: to_state, gone: cost });
                        }
                    };
                    let turned = if first { 0.0 } else { taste.bend };
                    if there && to.is_none_or(|t| t == d) {
                        let need = before + if first { 0.0 } else { 0.01 };
                        if long >= need - 1e-6 {
                            offer(end, gone + price + turned, 0.0);
                        }
                    }
                    // a corner here: with room for its bend behind the wall, and for the piece between two bends
                    for level in [true, false] {
                        if level && d >= 4 {
                            continue;
                        }
                        let after = self.run.takes(level);
                        let need = before + after + if first { 0.01 } else { self.run.straight };
                        if long < need - 1e-6 || out > 0.0 && long - out < after - 1e-6 {
                            continue;
                        }
                        let p = self.point(at);
                        // as far as it is still, with a bend for every other axis that it has to take
                        let off = |a: usize| (p[a] - goal[a]).abs() > 1e-6;
                        let turns = (0..3).filter(|a| *a != k && off(*a)).count().max(usize::from(off(k)));
                        let rest = haste * ((0..3).map(|k| (p[k] - goal[k]).abs()).sum::<f64>() + turns as f64 * taste.bend);
                        offer(begin(self.node(at), d, level), gone + price + turned, rest);
                        break;
                    }
                }
            }
        }
        // back from the end; the pieces between tell what is passed
        let Some(mut at) = last else { return Some(None) };
        let mut path = vec![z];
        while at != s0 {
            at = best[&at].1;
            path.push(self.place(at / STATES));
        }
        path.reverse();
        let mut through = Vec::new();
        for w in path.windows(2) {
            let Some(k) = (0..3).find(|k| w[0][*k] != w[1][*k]) else { continue };
            for n in w[0][k].min(w[1][k])..w[0][k].max(w[1][k]) {
                let mut i = w[0];
                i[k] = n;
                let mut what = Vec::new();
                self.meets(i, k, &mut what);
                for t in what {
                    if !through.contains(&t) {
                        through.push(t);
                    }
                }
            }
        }
        Some(Some((path, through)))
    }
}

/// The faces of a box.
fn boxed(lo: V3, hi: V3) -> Vec<[V3; 3]> {
    let c = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
    [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]].iter().flat_map(|q| [[c(q[0]), c(q[1]), c(q[2])], [c(q[0]), c(q[2]), c(q[3])]]).collect()
}

/// The lines of the grid along one axis: the ports, and beside every face that is near them.
fn lines(must: &[f64], faces: Vec<f64>, lo: f64, hi: f64) -> Vec<f64> {
    let mut all: Vec<f64> = faces.into_iter().filter(|x| *x > lo && *x < hi).collect();
    all.sort_by(f64::total_cmp);
    let mut apart = 0.03;
    loop {
        let mut out: Vec<f64> = must.to_vec();
        for x in &all {
            if out.iter().all(|y| (x - y).abs() > apart) {
                out.push(*x);
            }
        }
        // rooms are wide: a line in the middle of what is empty lets the way choose its place
        out.sort_by(f64::total_cmp);
        let mut more = Vec::new();
        for w in out.windows(2) {
            let n = ((w[1] - w[0]) / 1.2).floor() as usize;
            more.extend((1..=n).map(|i| w[0] + (w[1] - w[0]) * i as f64 / (n + 1) as f64));
        }
        out.extend(more);
        out.sort_by(f64::total_cmp);
        if out.len() <= LINES || apart > 1.0 {
            return out;
        }
        apart *= 1.5;
    }
}

/// The axis that a direction runs along, no more than five degrees off.
fn axis(d: V3) -> Option<usize> {
    (0..6).find(|i| dot(DIRS[*i], d) > 0.9962)
}

/// Whether nothing closed, no wall and no slab stands on the way that a run takes of itself: straight to the height of the
/// other port, then along.
pub(super) fn straight_is_free(m: &Model, schema: &Schema, p: &PortInfo, q: &PortInfo, half: f64) -> bool {
    let (a, z) = (p.at, q.at);
    let mut way = vec![a];
    if (a[2] - z[2]).abs() > 1e-4 && (a[0] - z[0]).hypot(a[1] - z[1]) > 1e-4 {
        way.push([a[0], a[1], z[2]]);
    }
    way.push(z);
    // it leaves its ports the way they look, and no other
    let straight = |d: V3, to: V3| unit(to).is_none_or(|u| dot(d, u) > 0.7);
    if !straight(p.dir, sub(way[1], a)) || !straight(q.dir, sub(way[way.len() - 2], z)) {
        return false;
    }
    let mut ids: Vec<EntityId> = ["IfcWall", "IfcSlab", "IfcRoof"].iter().chain(CLOSED_CLASSES).flat_map(|c| ids_of(m, schema, c)).filter(|i| Some(*i) != p.owner && Some(*i) != q.owner).collect();
    let mut once = HashSet::new();
    ids.retain(|i| once.insert(*i));
    let r = half - 0.001;
    !bodies(m, &ids, true).iter().any(|b| {
        way.windows(2).any(|w| {
            (0..3).all(|k| w[0][k].max(w[1][k]) > b.lo[k] - r && w[0][k].min(w[1][k]) < b.hi[k] + r) && b.tris.iter().any(|t| near(w[0], w[1], t, r))
        })
    })
}

/// The ways from the port `p` to the port `q`; `only`: the one of this kind.
pub(super) fn find(m: &Model, schema: &Schema, p: &PortInfo, q: &PortInfo, run: Run, only: Option<&str>) -> Result<Vec<Way>, Failed> {
    let mut ids: Vec<EntityId> = Vec::new();
    for class in ["IfcWall", "IfcSlab", "IfcRoof", "IfcCovering"].iter().chain(CLOSED_CLASSES) {
        ids.extend(ids_of(m, schema, class));
    }
    let mut once = HashSet::new();
    ids.retain(|i| once.insert(*i));
    let all = bodies(m, &ids, true);
    let walls = all.iter().filter(|b| is_a(m, schema, b.id, "IfcWall")).flat_map(|b| b.tris.iter().copied());
    let angle = main_direction(walls).to_radians();
    let frame = Turned { c: angle.cos(), s: angle.sin() };
    let (a, z) = (frame.turn(p.at), frame.turn(q.at));
    let (from, to) = (axis(frame.turn(p.dir)), axis(mul(frame.turn(q.dir), -1.0)));
    if from.is_none() || to.is_none() {
        return Err(Failed::NoRoom);
    }
    let level = (a[0] - z[0]).abs() + (a[1] - z[1]).abs();
    // a drain gets lower than the grid has it, by no more than its slope over the way
    let sag = run.fall.map_or(0.0, |f| f.abs() * level * 1.3);
    if let Some(f) = run.fall {
        let there = if f > 0.0 { a[2] - z[2] } else { z[2] - a[2] };
        if there < f.abs() * level - 1e-4 {
            return Err(Failed::Height(there, f.abs() * level));
        }
    }
    let (lo, hi) = ([0, 1, 2].map(|k| a[k].min(z[k]) - ROUND), [0, 1, 2].map(|k| a[k].max(z[k]) + ROUND));
    let mut blocks: Vec<Block> = Vec::new();
    for b in &all {
        let tris: Vec<[V3; 3]> = b.tris.iter().map(|t| t.map(|v| frame.turn(v))).collect();
        let (mut l, mut h) = ([f64::MAX; 3], [f64::MIN; 3]);
        for v in tris.iter().flatten() {
            for k in 0..3 {
                (l[k], h[k]) = (l[k].min(v[k]), h[k].max(v[k]));
            }
        }
        if (0..3).any(|k| h[k] < lo[k] || l[k] > hi[k]) {
            continue;
        }
        let host = |price: f64| {
            // square to its largest side
            let mut sides: Vec<(V3, f64)> = Vec::new();
            for t in &tris {
                let n = super::ifc_edit::cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let Some(u) = unit(n) else { continue };
                match sides.iter_mut().find(|s| dot(s.0, u).abs() > 0.999) {
                    Some(s) => s.1 += norm(n),
                    None => sides.push((u, norm(n))),
                }
            }
            let n = sides.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or([0.0, 0.0, 1.0], |s| s.0);
            Kind::Host(n, price)
        };
        let is = |c: &str| schema.entity(c).is_some() && is_a(m, schema, b.id, c);
        let kind = if is("IfcWall") {
            host(WALL)
        } else if is("IfcSlab") || is("IfcRoof") || is("IfcCovering") {
            host(SLAB)
        } else {
            Kind::Closed
        };
        // the glazing bars of a window and the handles of a door tell the way nothing: it goes round the whole
        let tris = if kind == Kind::Closed && !is("IfcStair") && !is("IfcStairFlight") && !is("IfcFooting") && tris.len() > 40 { boxed(l, h) } else { tris };
        let own = Some(b.id) == p.owner || Some(b.id) == q.owner;
        blocks.push(Block { id: b.id, kind, lo: l, hi: h, tris, own, more: 0.0 });
    }
    let beside = run.half + run.clear;
    let mut at: [Vec<f64>; 3] = Default::default();
    for (k, line) in at.iter_mut().enumerate() {
        let mut faces = Vec::new();
        for b in &blocks {
            let more = if k == 2 { sag } else { 0.0 };
            for off in [beside, run.takes(true) + 0.02] {
                faces.extend([b.lo[k] - off, b.hi[k] + off + more]);
            }
            // the steps of a stair and the corners of a slab are not told by its box
            if b.tris.len() < 400 {
                faces.extend(b.tris.iter().flatten().flat_map(|v| [v[k] - beside, v[k] + beside + more]));
            }
        }
        // the first and the last corner stand as near to the ports as they can
        for (o, d) in [(a, from), (z, to.map(|t| t ^ 1))] {
            for level in [true, false] {
                if let Some(d) = d.filter(|d| d / 2 == k) {
                    let s = run.takes(level) + 0.02;
                    faces.push(o[k] + if d % 2 == 0 { s } else { -s });
                }
            }
        }
        *line = lines(&[a[k], z[k]], faces, lo[k], hi[k]);
        line.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
    }
    let mut grid = Grid { at, blocks, run, seen: Vec::new(), open: false, lost: false };
    grid.forget();
    let index = |grid: &Grid, p: V3| [0, 1, 2].map(|k| grid.at[k].iter().position(|x| (x - p[k]).abs() < 1e-6).unwrap_or(0));
    let (s, e) = (index(&grid, a), index(&grid, z));
    let mut out: Vec<Way> = Vec::new();
    let mut short: Option<(f64, f64)> = None;
    for taste in TASTES.into_iter().filter(|t| only.is_none_or(|o| o == t.kind)) {
        let mut got = None;
        // the slope and the corners that are cut bring the way off the lines of the grid: what it meets then is kept
        // further away from, and the way is looked for once more
        for _ in 0..4 {
            let Some((path, through)) = grid.search(s, from, e, to, taste) else { break };
            let pts: Vec<V3> = path.iter().map(|i| grid.point(*i)).collect();
            let done = finish(&pts, &grid.run);
            let met = done.as_ref().map(|pts| grid.met(pts)).unwrap_or_default();
            if met.is_empty() {
                got = Some((done, through));
                break;
            }
            for b in met {
                grid.blocks[b].more += sag.max(0.75 * grid.run.cut());
            }
            grid.forget();
        }
        let Some((done, through)) = got else { continue };
        match done {
            Ok(pts) => {
                let path: Vec<V3> = pts.iter().map(|p| frame.back(*p)).collect();
                let length: f64 = path.windows(2).map(|w| norm(sub(w[1], w[0]))).sum();
                let same = |w: &Way| w.path.len() == path.len() && w.path.iter().zip(&path).all(|(a, b)| norm(sub(*a, *b)) < 0.05);
                if !out.iter().any(same) {
                    out.push(Way { kind: taste.kind, bends: path.len() - 2, path, length, through: through.iter().map(|t| grid.blocks[*t as usize].id).collect() });
                }
            }
            Err(x) => short = short.or(Some(x)),
        }
    }
    if !out.is_empty() {
        return Ok(out);
    }
    if let Some((there, needed)) = short {
        return Err(Failed::Height(there, needed));
    }
    // what is it that shuts the way?
    let lost = std::mem::take(&mut grid.lost);
    grid.open = true;
    grid.forget();
    match grid.search(s, from, e, to, TASTES[0]) {
        Some((_, through)) => {
            let shut: Vec<EntityId> = through.iter().map(|t| &grid.blocks[*t as usize]).filter(|b| b.kind == Kind::Closed).map(|b| b.id).collect();
            if shut.is_empty() { Err(if lost { Failed::Lost } else { Failed::NoRoom }) } else { Err(Failed::Closed(shut)) }
        }
        None => Err(if grid.lost { Failed::Lost } else { Failed::NoRoom }),
    }
}

/// The points of a way as the run has them: a drain with its slope, its corners in plan cut by two bends. `Err`: the
/// height that there is and the height that the slope needs.
fn finish(path: &[V3], run: &Run) -> Result<Vec<V3>, (f64, f64)> {
    let mut pts: Vec<V3> = path.to_vec();
    if !run.square {
        let mut cut: Vec<V3> = vec![pts[0]];
        for w in pts.windows(3) {
            let (u, v) = (sub(w[1], w[0]), sub(w[2], w[1]));
            if u[2].abs() < 1e-9 && v[2].abs() < 1e-9 {
                let (u, v) = (unit(u).unwrap_or_default(), unit(v).unwrap_or_default());
                cut.extend([sub(w[1], mul(u, run.cut())), add(w[1], mul(v, run.cut()))]);
            } else {
                cut.push(w[1]);
            }
        }
        cut.push(pts[pts.len() - 1]);
        pts = cut;
    }
    let Some(f) = run.fall else { return Ok(pts) };
    let flat = |a: V3, b: V3| (b[0] - a[0]).hypot(b[1] - a[1]);
    let long: f64 = pts.windows(2).map(|w| flat(w[0], w[1])).sum();
    let needed = f.abs() * long;
    let (a, z) = (pts[0], pts[pts.len() - 1]);
    let there = if f > 0.0 { a[2] - z[2] } else { z[2] - a[2] };
    // how much of the height the upright pieces take on the grid
    let steps: Vec<f64> = pts.windows(2).map(|w| if flat(w[0], w[1]) < 1e-9 { (w[1][2] - w[0][2]).abs() } else { 0.0 }).collect();
    let upright: f64 = steps.iter().sum();
    // without an upright piece the whole height is slope; with one it is what is left over
    let slope = if upright > 1e-6 { f.abs() } else { there / long.max(1e-9) };
    if slope < f.abs() * 0.95 || there < needed - 1e-4 {
        return Err((there, needed));
    }
    // the longest upright piece gives what the slope takes, and keeps the room of its two bends
    let longest = (0..steps.len()).max_by(|x, y| steps[*x].total_cmp(&steps[*y])).unwrap_or(0);
    let room = 2.0 * run.takes(false) + run.straight;
    if upright > 1e-6 && steps[longest] - slope * long < room - 1e-6 {
        return Err((there, there + room + slope * long - steps[longest]));
    }
    let sign = -f.signum();
    let mut gone = 0.0;
    let mut out = vec![a];
    for (i, w) in pts.windows(2).enumerate() {
        gone += flat(w[0], w[1]);
        let z = if upright > 1e-6 { w[1][2] + sign * slope * (gone - if i >= longest { long } else { 0.0 }) } else { a[2] + sign * slope * gone };
        out.push([w[1][0], w[1][1], z]);
    }
    Ok(out)
}

fn r4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

fn told(m: &Model, schema: &Schema, id: EntityId) -> J {
    let class = m.get(id).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone());
    json!({"guid": guid(m, schema, id), "class": class, "name": name_of(m, schema, id)})
}

pub(super) fn way_json(m: &Model, schema: &Schema, w: &Way) -> J {
    json!({"kind": w.kind, "path": w.path.iter().map(|p| p.map(r4)).collect::<Vec<_>>(), "length": r4(w.length), "bends": w.bends,
        "through": w.through.iter().map(|t| told(m, schema, *t)).collect::<Vec<_>>()})
}

/// Why there is no way, for a person and for a program.
pub(super) fn refusal(m: &Model, schema: &Schema, f: Failed) -> crate::refusal::Refusal {
    use crate::refusal::{m as metres, Refusal};
    match f {
        Failed::Closed(ids) => {
            let first = ids.first().map(|i| name_of(m, schema, *i).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| told(m, schema, *i)["class"].as_str().unwrap_or_default().to_string())).unwrap_or_default();
            Refusal::new("edit_failed", "no_route", format!("there is no way for the run: \"{first}\" stands in it"))
                .details(json!({"why": "closed", "blocked_by": ids.iter().map(|i| told(m, schema, *i)).collect::<Vec<_>>()}))
        }
        Failed::Height(there, needed) => Refusal::new("edit_failed", "no_route", format!("there is no way for the drain: it has {} m to fall and needs {} m", metres(there), metres(needed)))
            .details(json!({"why": "height", "fall": r4(there), "needed": r4(needed)})),
        Failed::Lost => Refusal::new("edit_failed", "no_route", "no way was found for the run: lay the first part of it by hand").details(json!({"why": "not_found"})),
        Failed::NoRoom => Refusal::new("edit_failed", "no_route", "there is no way for the run: its bends have no room between the two ports").details(json!({"why": "no_room"})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_is_near_a_triangle_that_it_passes() {
        let t = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert!(near([0.2, 0.2, -1.0], [0.2, 0.2, 1.0], &t, 0.01), "through it");
        assert!(near([0.2, 0.2, 0.05], [0.4, 0.2, 0.05], &t, 0.06), "over it");
        assert!(!near([0.2, 0.2, 0.05], [0.4, 0.2, 0.05], &t, 0.04));
        assert!(!near([0.9, 0.9, -1.0], [0.9, 0.9, 1.0], &t, 0.1), "past its long side");
        assert!(near([-0.05, 0.5, -1.0], [-0.05, 0.5, 1.0], &t, 0.06), "past an edge");
    }

    #[test]
    fn a_drain_gets_its_slope_and_what_is_left_is_the_upright_piece() {
        let run = Run { half: 0.055, clear: 0.02, radius: 0.165, straight: 0.13, square: false, fall: Some(0.02) };
        // 2 m level, down, 1 m level
        let w = finish(&[[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]], &run).unwrap();
        let z: Vec<f64> = w.iter().map(|p| r4(p[2])).collect();
        assert_eq!(z, [1.0, 0.96, 0.02, 0.0]);
        // a corner in plan is cut twice
        let w = finish(&[[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [2.0, 2.0, 0.92]], &Run { square: true, ..run }).unwrap();
        assert_eq!(w.len(), 3);
        assert_eq!(finish(&[[0.0, 0.0, 1.0], [3.0, 0.0, 0.99]], &Run { half: 0.055, clear: 0.02, radius: 0.165, straight: 0.13, square: false, fall: Some(0.02) }).unwrap_err().1, 0.06);
    }
}
