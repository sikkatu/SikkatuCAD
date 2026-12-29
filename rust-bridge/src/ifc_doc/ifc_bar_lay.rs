// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Where the bars of an element go by a rule: the nets of a slab or a wall, the basket of a footing, the cage of a column and
//! that of a line of beams. Nothing is written here: what comes out are lines of points with sharp corners, in metres, in the
//! world, and what each of them is.
//!
//! Bars lie at whole steps, and what is left of the side goes to both of its ends, so that nothing can be laid the wrong way
//! round. A bar that would run into another one is moved a little aside, as it is done on the site; bars that touch are tied.
use std::collections::HashMap;

use super::ifc_bar_lie::nearest;
use super::ifc_bar_region::{Edge, Frame, Region, P2};
use crate::exact;
use crate::solids::{add, dot, len, mul, sub, unit, P};

/// Which bars of an element these are: the number of the first one. Every kind has numbers of its own, so that one more bar of
/// one kind does not change those of the others.
pub(super) mod no {
    pub const BARS: u32 = 1;
    pub const UPPER: u32 = 10_001;
    pub const BESIDE: u32 = 40_001;
    pub const ROUND: u32 = 50_001;
    pub const HEADS: u32 = 60_001;
    pub const STAIR_UPPER: u32 = 1_001;
    pub const STAIR_CROSS: u32 = 2_001;
    pub const TIES: u32 = 1_001;
    pub const PINS: u32 = 2_001;
    pub const LINE_LOWER: u32 = 1_001;
    pub const LINE_OVER: u32 = 2_001;
    pub const LINE_SPAN: u32 = 3_001;
    pub const LINE_TIES: u32 = 4_001;
    pub const LINE_SIDE: u32 = 5_001;
}

/// The kind that a number is of, in the numbers of an element.
pub(super) fn kind_of(kind: &str, n: u32) -> u32 {
    let by = if matches!(kind, "plate" | "wall") { 10_000 } else { 1_000 };
    (n.saturating_sub(1)) / by
}

#[derive(Clone, Debug)]
pub(super) struct Laid {
    pub no: u32,
    pub d: f64,
    /// Of the steel of the stirrups.
    pub tie: bool,
    pub points: Vec<P>,
    /// A ring: its points are on a circle, every second one is the middle of an arc.
    pub ring: bool,
}

/// Bars of one diameter at one step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Net {
    pub d: f64,
    pub step: f64,
}

/// A bar that goes on past the length that the shops have: how long a bar may be and how long two of them lie side by side.
pub(super) struct Joins<'a> {
    pub stock: f64,
    pub lap: &'a dyn Fn(f64) -> f64,
    /// Planes where the concrete is poured in two goes: the points with `n·p = h`, and whether what `n` looks away from is first.
    pub joints: Vec<(P, f64, bool)>,
    pub anchor: &'a dyn Fn(f64) -> f64,
}

// ------------------------------------------------------------------------------------------- the place for one more bar

const CELL: f64 = 0.5;
/// Bars whose surfaces are in one another by less than this touch.
const TOUCH: f64 = 1e-3;
/// Bars are moved aside in steps that somebody can measure.
const ASIDE: f64 = 0.005;

/// All that lies already, and whether there is room for one more.
#[derive(Default)]
pub(super) struct Yard {
    cells: HashMap<[i32; 3], Vec<u32>>,
    /// Each with its radius, and whether it is an anchor of an embedded part: those give way to the bars along a beam or a column.
    pieces: Vec<([P; 2], f64, bool)>,
}

fn cells(p: [P; 2], r: f64) -> impl Iterator<Item = [i32; 3]> {
    let at = |x: f64| (x / CELL).floor() as i32;
    let (lo, hi) = ([0, 1, 2].map(|k| at(p[0][k].min(p[1][k]) - r)), [0, 1, 2].map(|k| at(p[0][k].max(p[1][k]) + r)));
    (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])))
}

fn cut_up(points: &[P]) -> impl Iterator<Item = [P; 2]> + '_ {
    points.windows(2).flat_map(|w| {
        let v = sub(w[1], w[0]);
        let n = (len(v) / CELL).ceil().max(1.0) as usize;
        let from = w[0];
        (0..n).map(move |k| [add(from, mul(v, k as f64 / n as f64)), add(from, mul(v, (k + 1) as f64 / n as f64))])
    })
}

impl Yard {
    pub fn put(&mut self, points: &[P], d: f64) {
        self.lay(points, d, false);
    }

    /// An anchor of an embedded part: a net and stirrups go round it.
    pub fn put_anchor(&mut self, points: &[P], d: f64) {
        self.lay(points, d, true);
    }

    fn lay(&mut self, points: &[P], d: f64, anchor: bool) {
        for p in cut_up(points) {
            let n = self.pieces.len() as u32;
            self.pieces.push((p, d / 2.0, anchor));
            for c in cells(p, d / 2.0) {
                self.cells.entry(c).or_default().push(n);
            }
        }
    }

    /// Whether a bar goes through none of those that lie.
    pub fn free(&self, points: &[P], d: f64) -> bool {
        self.passes(points, d, false)
    }

    /// The same of a bar that runs along a beam or a column: an embedded part is set where it passes that one.
    pub fn runs(&self, points: &[P], d: f64) -> bool {
        self.passes(points, d, true)
    }

    fn passes(&self, points: &[P], d: f64, over_anchors: bool) -> bool {
        cut_up(points).all(|p| {
            cells(p, d / 2.0).all(|c| {
                self.cells.get(&c).into_iter().flatten().all(|i| {
                    let (q, r, anchor) = self.pieces[*i as usize];
                    let (s, t) = nearest(p, q);
                    anchor && over_anchors || d / 2.0 + r - len(sub(s, t)) < TOUCH
                })
            })
        })
    }

}

/// What was laid, and which bars found no free place.
pub(super) struct Cage<'a> {
    pub bars: Vec<Laid>,
    pub stuck: Vec<(Vec<P>, f64)>,
    next: HashMap<u32, u32>,
    /// The radius that the axis of a bar is bent by: of its diameter, and whether it is of the steel of the stirrups.
    bend: &'a dyn Fn(f64, bool) -> f64,
}

impl<'a> Cage<'a> {
    pub fn new(bend: &'a dyn Fn(f64, bool) -> f64) -> Cage<'a> {
        Cage { bars: Vec::new(), stuck: Vec::new(), next: HashMap::new(), bend }
    }

    /// The way that a bar takes with its corners round, each in four straight parts.
    fn way(&self, d: f64, tie: bool, points: &[P]) -> Vec<P> {
        let mut out = vec![points[0]];
        for b in bends(points, (self.bend)(d, tie)) {
            let on = |p: P, q: P| unit(sub(add(p, q), mul(b.centre, 2.0))).map_or(p, |w| add(b.centre, mul(w, b.radius)));
            let m = on(b.from, b.to);
            out.extend([b.from, on(b.from, m), m, on(m, b.to), b.to]);
        }
        out.push(points[points.len() - 1]);
        out
    }

    /// The ways of all its bars.
    pub fn ways(&self) -> Vec<(Vec<P>, f64)> {
        self.bars.iter().map(|l| (if l.ring { l.points.clone() } else { self.way(l.d, l.tie, &l.points) }, l.d)).collect()
    }

    fn lay(&mut self, kind: u32, d: f64, tie: bool, points: Vec<P>) {
        let n = self.next.entry(kind).or_insert(kind);
        self.bars.push(Laid { no: *n, d, tie, points, ring: false });
        *n += 1;
    }

    /// Whether a bar goes past the point `p` along `way`, no further beside it than `aside` and no higher or lower than `high`.
    pub fn has_beside(&self, p: P, way: P, aside: f64, high: f64) -> bool {
        self.bars.iter().flat_map(|b| b.points.windows(2)).any(|w| {
            let v = sub(w[1], w[0]);
            let l = len(v);
            if l < 0.3 || dot(v, way).abs() < 0.999 * l {
                return false;
            }
            let s = dot(sub(p, w[0]), v) / (l * l);
            let off = sub(p, add(w[0], mul(v, s)));
            (-0.02..=1.02).contains(&s) && off[2].abs() < high && off[0] * off[0] + off[1] * off[1] < aside * aside
        })
    }

    /// Whether one of the places of [`settle`] has room.
    pub fn finds(&self, yard: &Yard, d: f64, tie: bool, most: f64, at: impl Fn(f64) -> Option<Vec<P>>) -> bool {
        let steps = (most / ASIDE + 1e-6).floor() as i32;
        (-steps..=steps).any(|k| at(k as f64 * ASIDE).is_some_and(|p| yard.free(&self.way(d, tie, &p), d)))
    }

    /// A bar in the first of the places that has room, the nearest to where it was to lie. Where none has, it lies where it was
    /// to, and that is told.
    pub fn settle(&mut self, yard: &mut Yard, kind: u32, d: f64, tie: bool, most: f64, at: impl Fn(f64) -> Option<Vec<P>>) -> bool {
        let steps = (most / ASIDE + 1e-6).floor() as i32;
        let ways: Vec<Vec<P>> = std::iter::once(0.0).chain((1..=steps).flat_map(|k| [k as f64 * ASIDE, -k as f64 * ASIDE])).filter_map(at).collect();
        let Some(first) = ways.first().cloned() else { return false };
        let found = ways.into_iter().find(|p| yard.free(&self.way(d, tie, p), d));
        let stuck = found.is_none();
        let points = found.unwrap_or(first);
        let way = self.way(d, tie, &points);
        yard.put(&way, d);
        if stuck {
            self.stuck.push((way, d));
        }
        self.lay(kind, d, tie, points);
        true
    }
}

// ------------------------------------------------------------------------------------------- steps and lengths

/// Where bars stand from `a` to `b`, no further apart than `step`: one at each end, the others at whole steps in the middle.
pub(super) fn spread(a: f64, b: f64, step: f64) -> Vec<f64> {
    let long = b - a;
    if long < 1e-6 {
        return if long > -1e-6 { vec![(a + b) / 2.0] } else { Vec::new() };
    }
    let n = (long / step - 1e-6).ceil().max(1.0) as usize;
    let middle = (n as f64 - 2.0) * step;
    let first = a + (long - middle) / 2.0;
    let mut out = vec![a];
    if n >= 2 {
        out.extend((0..n - 1).map(|k| if (long - n as f64 * step).abs() < 1e-6 { a + (k + 1) as f64 * step } else { first + k as f64 * step }));
    }
    out.push(b);
    out
}

/// The pieces of a bar from `a` to `b`, none longer than the shops have, each lying beside the next one for `lap`. Of two bars
/// side by side the second one is cut elsewhere, so that no two laps are side by side.
pub(super) fn pieces(a: f64, b: f64, stock: f64, lap: f64, second: bool) -> Vec<[f64; 2]> {
    let long = b - a;
    if long <= stock + 1e-6 || stock < 2.5 * lap {
        return vec![[a, b]];
    }
    // where the laps of the first bar are, from its start
    let first: Vec<f64> = (1..).map(|k| k as f64 * (stock - lap) + lap / 2.0).take_while(|x| x + lap / 2.0 < long - 1e-6).collect();
    let far = 1.3 * lap;
    let mut begin = stock;
    if second {
        let laps = |begin: f64| -> Vec<f64> { (0..).map(|k| begin - lap / 2.0 + k as f64 * (stock - lap)).take_while(|x| x + lap / 2.0 < long - 1e-6).collect() };
        // turned end for end when that is enough, else a shorter first piece
        let n = first.len() as f64;
        let turned = long - n * (stock - lap);
        let tries = std::iter::once(turned).chain((0..).map(|k| stock - 0.05 * k as f64).take_while(|x| *x > 2.0 * lap));
        begin = tries.into_iter().find(|x| *x > 1.5 * lap && laps(*x).iter().all(|c| first.iter().all(|f| (c - f).abs() >= far - 1e-6))).unwrap_or(turned.max(1.5 * lap));
    }
    let mut out = vec![[a, a + begin]];
    while out[out.len() - 1][1] < b - 1e-6 {
        let from = out[out.len() - 1][1] - lap;
        out.push([from, (from + stock).min(b)]);
    }
    out
}

/// The runs of a bar between construction joints: `at` where it goes through each of them, and whether its beginning is on the side
/// that is poured first. What comes first stands out by a lap, every second bar by 2.3 of them, so that no more than half of the bars
/// are joined in one place; the bar that comes after lies beside the end of it. One that would be too short on either side to be held
/// goes through in one piece.
pub(super) fn between_joints(run: [f64; 2], at: &[(f64, bool)], lap: f64, second: bool) -> Vec<[f64; 2]> {
    let mut out = vec![run];
    let far = if second { 2.3 * lap } else { lap };
    for (c, begins) in at {
        let [a, b] = out[out.len() - 1];
        // where the lap is
        let (from, to) = if *begins { (c + far - lap, c + far) } else { (c - far, c - far + lap) };
        let (first, next) = if *begins { (c - a, b - to) } else { (b - c, from - a) };
        if first < lap || next < 0.3 * lap {
            continue;
        }
        let last = out.len() - 1;
        out[last] = [a, to];
        out.push([from, b]);
    }
    out
}

/// A bar a little shorter than there is room for, by whole centimetres, in the middle of its place.
fn whole(r: [f64; 2]) -> [f64; 2] {
    let l = ((r[1] - r[0]) * 100.0 + 1e-6).floor() / 100.0;
    let m = (r[0] + r[1]) / 2.0;
    [m - l / 2.0, m + l / 2.0]
}

// ------------------------------------------------------------------------------------------- slabs and walls

/// A beam that a slab lies on, in the plan of the slab: which way it goes, where it is across and from where to where it goes.
pub(super) struct Under {
    pub way: usize,
    pub across: [f64; 2],
    pub run: [f64; 2],
    /// Its upper bars are in the slab: they stand for those of the slab that go the same way. One that ends under the slab
    /// holds its edge and no more.
    pub deep: bool,
}

/// A column that carries a slab, or stands on a raft: its middle and half of its sides in the plan of the slab, and how far past
/// its faces the bars go that lie there beside those of the net, along each way.
pub(super) struct Head {
    pub at: P2,
    pub half: P2,
    pub reach: P2,
}

/// The nets of what is thin one way.
pub(super) struct Plate<'a> {
    pub frame: Frame,
    /// Its two faces along the third way of the frame.
    pub lo: f64,
    pub hi: f64,
    /// The concrete at the height of each net.
    pub region: [Region; 2],
    /// The nets at the two faces, each with its bars along the first way of the frame and along the second one.
    pub nets: [Option<[Net; 2]>; 2],
    /// Which of the two ways lies nearer to the face.
    pub outer: [usize; 2],
    pub cover: [f64; 2],
    pub side: f64,
    /// Bars bent like the letter U round the free edges.
    pub edges: bool,
    /// How far the bars along the second way go past the upper edge: into the wall that stands on this one.
    pub grow: f64,
    /// Where a slab hangs on columns, and the bars that lie there between those of the net.
    pub heads: Vec<Head>,
    pub more: Option<Net>,
    /// The net that is pulled there: the upper one of a floor, the lower one of a raft.
    pub pulled: usize,
    /// The beams under it that have bars: they lie there in the place of those of the net that go the same way.
    pub beams: Vec<Under>,
    /// No two bars of a net may be further apart than this.
    pub far: f64,
    /// A slab goes over its upper edge: nothing is bent round there.
    pub capped: bool,
    /// It stands: its bars along the second way begin at its foot, and nothing is bent round there.
    pub stands: bool,
    /// Where a column or another wall that goes through this one has upright bars of its own.
    pub taken: &'a dyn Fn(P) -> bool,
    /// How far from a point, along a way, the concrete of the walls goes that this one meets.
    pub beyond: &'a dyn Fn(P, P) -> f64,
    pub joins: Joins<'a>,
}

/// A straight bar of a net that is laid: where it is across and from where to where it goes.
struct Row {
    d: f64,
    net: usize,
    way: usize,
    at: f64,
    run: [f64; 2],
}

impl Plate<'_> {
    fn point(&self, way: usize, along: f64, across: f64, h: f64) -> P {
        self.frame.from(if way == 0 { [along, across, h] } else { [across, along, h] })
    }

    /// The height of the middle of a bar `d` thick of one way at one face.
    fn height(&self, net: usize, way: usize, d: f64) -> f64 {
        let under = match self.nets[net] {
            Some(n) if way != self.outer[net] => n[self.outer[net]].d,
            _ => 0.0,
        };
        let in_from = self.cover[net] + under + d / 2.0;
        if net == 0 { self.lo + in_from } else { self.hi - in_from }
    }

    /// How far the middle of a bar stays from an edge beside it. Where bars are bent round the edge, one that lies on their legs
    /// begins where their bend ends.
    fn off(&self, cage: &Cage, net: usize, way: usize, d: f64, bend: f64) -> f64 {
        let inner = if bend > 0.0 && way != self.outer[net] { self.round(cage).map_or(0.0, |(d, tie)| (cage.bend)(d, tie) - d / 2.0) } else { 0.0 };
        self.side + bend + (d / 2.0).max(inner)
    }

    /// The parts of the runs of a bar that are not over a beam that goes the same way; into it they go as far as it takes to hold.
    fn beside_beams(&self, net: usize, way: usize, at: f64, d: f64, mut runs: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
        for b in self.beams.iter().filter(|b| b.deep && b.way == way && at > b.across[0] && at < b.across[1]) {
            // those of the second layer from above are at the height of its stirrups: they end over its support
            let hold = if net == 1 && way != self.outer[1] { 0.08 } else { (self.joins.anchor)(d) };
            runs = runs.into_iter().flat_map(|[x, y]| [[x, y.min(b.run[0] + hold)], [x.max(b.run[1] - hold), y]]).filter(|r| r[1] - r[0] > hold + 0.3).collect();
        }
        runs
    }

    /// Whether a beam with bars of its own holds the edge at `at`, square to the bars of `way`.
    fn held_by_beam(&self, way: usize, at: f64, y: [f64; 2]) -> bool {
        self.beams.iter().any(|b| b.way != way && at > b.across[0] - 0.02 && at < b.across[1] + 0.02 && b.run[0] < y[0] + 0.3 && b.run[1] > y[1] - 0.3)
    }

    /// The bars that go round the edges: as thick as those of the nets up to 12 mm, or thinner ones of the steel of the stirrups
    /// where two bends have no room between the nets; nothing where they have none either.
    fn round(&self, cage: &Cage) -> Option<(f64, bool)> {
        if !self.edges || self.nets.iter().any(|n| n.is_none()) {
            return None;
        }
        let main = self.nets.iter().flatten().flatten().map(|n| n.d).fold(f64::INFINITY, f64::min).min(0.012);
        [(main, false), (0.008, true), (0.006, true)].into_iter().find(|(d, tie)| {
            let room = (0..2).map(|way| self.height(1, way, *d) - self.height(0, way, *d)).fold(f64::INFINITY, f64::min);
            2.0 * (cage.bend)(*d, *tie) <= 0.98 * room
        })
    }

    pub fn lay(&self, yard: &mut Yard, cage: &mut Cage) {
        let regions = [[self.region[0].clone(), self.region[0].turned()], [self.region[1].clone(), self.region[1].turned()]];
        let round = self.round(cage);
        let bend = round.map_or(0.0, |r| r.0);
        let mut rows: Vec<Row> = Vec::new();
        for net in 0..2 {
            let Some(n) = self.nets[net] else { continue };
            for way in [self.outer[net], 1 - self.outer[net]] {
                self.net(yard, cage, &mut rows, &regions[net][way], net, way, n[way], bend);
            }
        }
        for net in 0..2 {
            let Some(n) = self.nets[net] else { continue };
            for way in 0..2 {
                self.beside(yard, cage, &mut rows, &regions[net][way], net, way, n[way], bend);
            }
        }
        if let Some(more) = self.more {
            for way in [self.outer[self.pulled], 1 - self.outer[self.pulled]] {
                self.at_columns(yard, cage, &rows, &regions[self.pulled][way], way, more, bend);
            }
        }
        if let Some(round) = round {
            for way in 0..2 {
                self.round_edges(yard, cage, &rows, &regions[0][way], &regions[1][way], way, round);
            }
        }
    }

    /// The bars of one way at one face.
    #[allow(clippy::too_many_arguments)]
    fn net(&self, yard: &mut Yard, cage: &mut Cage, rows: &mut Vec<Row>, r: &Region, net: usize, way: usize, n: Net, bend: f64) {
        let h = self.height(net, way, n.d);
        let off = self.off(cage, net, way, n.d, bend);
        let b = r.bounds();
        let foot = self.stands && way == 1;
        let kind = if net == 0 { no::BARS } else { no::UPPER };
        for (k, at) in spread(b[0][1] + off, b[1][1] - off, n.step).into_iter().enumerate() {
            // past a small hole the bar goes beside it, whole
            let past = self.past(r, at, n);
            for run in self.beside_beams(net, way, past, n.d, r.runs(past, off, self.side)) {
                let mut run = run;
                let ends = [foot && run[0] < b[0][0] + self.side + 1e-6, foot && run[1] > b[1][0] - self.side - 1e-6];
                if ends[0] {
                    run[0] = b[0][0];
                }
                let up = ends[1] && self.grow > 0.0;
                if up {
                    run[1] = b[1][0] + self.grow;
                }
                if run[1] - run[0] < 0.3 {
                    continue;
                }
                // the upper bars turn down into the beam that holds the edge
                let into = [0, 1].map(|k| net == 1 && !self.stands && (r.edges().iter().any(|e| (e.a[0] - e.b[0]).abs() < 0.01 * e.long() && (e.a[0] - run[k]).abs() < self.side + 1e-3 && e.a[1].min(e.b[1]) < past && e.a[1].max(e.b[1]) > past && self.held_by_beam(way, e.a[0], [past - 0.3, past + 0.3]))));
                let run = if ends[0] { [run[0], run[0] + ((run[1] - run[0]) * 100.0 + 1e-6).floor() / 100.0] } else { whole(run) };
                self.straight(yard, cage, rows, kind, net, way, n.d, h, past, run, k % 2 == 1, (n.step / 4.0).min(0.05), Some((r, off)), into);
            }
        }
        // where a bar went aside its neighbour may be too far now: one more goes between the two
        let mut here: Vec<(f64, [f64; 2])> = rows.iter().filter(|x| x.net == net && x.way == way).map(|x| (x.at, x.run)).collect();
        here.sort_by(|a, b| a.0.total_cmp(&b.0));
        for i in 0..here.len() {
            let (at, run) = here[i];
            let next = here[i + 1..].iter().find(|x| x.0 > at + 2.0 * n.d && x.1[1].min(run[1]) - x.1[0].max(run[0]) > 0.5);
            let Some((to, other)) = next.filter(|x| x.0 - at > self.far + 1e-3 && x.0 - at < 1.6 * self.far) else { continue };
            let middle = (at + to) / 2.0;
            if self.beams.iter().any(|b| b.deep && b.way == way && middle > b.across[0] && middle < b.across[1]) {
                continue;
            }
            let run = whole([run[0].max(other[0]), run[1].min(other[1])]);
            self.straight(yard, cage, rows, kind, net, way, n.d, h, middle, run, false, (n.step / 4.0).min(0.05), Some((r, off)), [false; 2]);
        }
    }

    /// The bars over the columns: in the middle between those of the net, in the same two layers. Zones of columns that are near one
    /// another run together, and a bar goes through both.
    #[allow(clippy::too_many_arguments)]
    fn at_columns(&self, yard: &mut Yard, cage: &mut Cage, rows: &[Row], r: &Region, way: usize, more: Net, bend: f64) {
        let net = self.pulled;
        let main = self.nets[net].map(|n| n[way]);
        // all lie on the inner layer: a thicker bar of the outer one comes nearer to the face, and the cover is that of the thickest
        let h = match self.nets[net] {
            Some(n) if way == self.outer[net] => {
                let from = self.cover[net] + n[way].d - more.d / 2.0;
                if net == 0 { self.lo + from } else { self.hi - from }
            }
            Some(_) => self.height(net, way, more.d),
            // no net to lie beside: two layers of their own
            None => {
                let from = self.cover[net] + more.d * if way == self.outer[net] { 0.5 } else { 1.5 };
                if net == 0 { self.lo + from } else { self.hi - from }
            }
        };
        let off = self.off(cage, net, way, more.d, bend);
        let mut lines: Vec<(f64, [f64; 2])> = Vec::new();
        for c in &self.heads {
            let along = [c.at[way] - c.half[way] - c.reach[way], c.at[way] + c.half[way] + c.reach[way]];
            let (middle, wide) = (c.at[1 - way], c.half[1 - way] + c.reach[1 - way]);
            let mut ats: Vec<f64> = rows.iter().filter(|x| x.net == net && x.way == way && (x.at - middle).abs() < wide + 0.5 && x.run[0] < c.at[way] + c.half[way] && x.run[1] > c.at[way] - c.half[way]).map(|x| x.at).collect();
            ats.sort_by(f64::total_cmp);
            ats.dedup_by(|a, b| (*a - *b).abs() < 0.03);
            let step = main.map_or(more.step, |m| m.step);
            let gaps: Vec<[f64; 2]> = ats.windows(2).filter(|w| w[1] - w[0] < 1.7 * step).map(|w| [w[0], w[1]]).collect();
            let places: Vec<f64> = if main.is_none() || gaps.is_empty() {
                let half = (wide / more.step + 1e-6).floor() * more.step;
                spread(middle - half, middle + half, more.step)
            } else if more.step > 1.5 * step {
                // in every second gap, or third one, counted from the column
                let each = (more.step / step).round() as i64;
                let first = (0..gaps.len()).min_by(|a, b| { let far = |i: usize| ((gaps[i][0] + gaps[i][1]) / 2.0 - middle).abs(); far(*a).total_cmp(&far(*b)) }).unwrap_or(0) as i64;
                gaps.iter().enumerate().filter(|(i, _)| (*i as i64 - first) % each == 0).map(|(_, g)| (g[0] + g[1]) / 2.0).collect()
            } else {
                let n = (step / more.step).round().max(1.0) as usize;
                gaps.iter().flat_map(|g| (1..=n).map(|k| g[0] + (g[1] - g[0]) * k as f64 / (n + 1) as f64)).collect()
            };
            lines.extend(places.into_iter().filter(|x| (x - middle).abs() <= wide + 1e-6).map(|x| (x, along)));
        }
        lines.sort_by(|a, b| (a.0 * 1000.0).round().total_cmp(&(b.0 * 1000.0).round()).then(a.1[0].total_cmp(&b.1[0])));
        lines.dedup_by(|b, a| {
            let one = (a.0 - b.0).abs() < 2e-3 && b.1[0] < a.1[1] + 0.3;
            if one {
                a.1[1] = a.1[1].max(b.1[1]);
            }
            one
        });
        for (k, (at, [a, b])) in lines.into_iter().enumerate() {
            let runs = r.runs(at, off, self.side).into_iter().map(|u| [u[0].max(a), u[1].min(b)]).filter(|u| u[1] - u[0] > 0.5).collect();
            for run in self.beside_beams(net, way, at, more.d, runs) {
                let mut mine = Vec::new();
                self.straight(yard, cage, &mut mine, no::HEADS, net, way, more.d, h, at, whole(run), k % 2 == 1, 0.04, Some((r, off)), [false; 2]);
            }
        }
    }

    /// One bar, in as many pieces as it takes.
    #[allow(clippy::too_many_arguments)]
    fn straight(&self, yard: &mut Yard, cage: &mut Cage, rows: &mut Vec<Row>, kind: u32, net: usize, way: usize, d: f64, h: f64, at: f64, run: [f64; 2], second: bool, most: f64, r: Option<(&Region, f64)>, down: [bool; 2]) {
        let lap = ((self.joins.lap)(d) * 100.0 - 1e-6).ceil() / 100.0;
        let middle = r.map_or(at, |(r, _)| (r.bounds()[0][1] + r.bounds()[1][1]) / 2.0);
        let leg = (15.0 * d).max(0.12);
        let more = down.iter().filter(|x| **x).count() as f64 * leg;
        // in the corner of two walls one of them has the upright bars, in a column the column has them
        if self.stands && way == 1 {
            let long = run[1] - run[0];
            if [0.1, 0.5, 0.9].iter().all(|s| (self.taken)(self.point(way, run[0] + long * s, at, h))) {
                return;
            }
        }
        // where a line of this way goes through the joints
        let (p, q) = (self.point(way, 0.0, at, h), self.point(way, 1.0, at, h));
        let mut cuts: Vec<(f64, bool)> = self.joins.joints.iter().filter_map(|(n, far, low)| {
            let (o, k) = (dot(*n, p), dot(*n, sub(q, p)));
            let x = (far - o) / k;
            (k.abs() > 0.01 && x > run[0] && x < run[1]).then_some((x, (k > 0.0) == *low))
        }).collect();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let all: Vec<[f64; 2]> = between_joints(run, &cuts, lap, second).into_iter().flat_map(|r| pieces(r[0], r[1], self.joins.stock - more, lap, second)).collect();
        let last = all.len() - 1;
        for (i, p) in all.into_iter().enumerate() {
            // the bar beside it lies nearer to the middle, away from the edge
            let across = at + if i % 2 == 0 { 0.0 } else if at > middle { -d } else { d };
            let place = |by: f64, strict: bool| {
                let at = across + by;
                // aside there must be concrete as well, and no beam that has bars of its own there when there is another place
                let over = |at: f64| self.beams.iter().any(|b| b.deep && b.way == way && at > b.across[0] && at < b.across[1] && p[0] < b.run[1] && p[1] > b.run[0]);
                if strict && by != 0.0 && over(at) && !over(across) {
                    return None;
                }
                if by != 0.0 && r.is_some_and(|(r, off)| !r.runs(at, off, self.side).iter().any(|x| x[0] <= p[0].max(r.bounds()[0][0] + self.side) + 1e-6 && x[1] >= p[1].min(r.bounds()[1][0] - self.side) - 1e-6)) {
                    return None;
                }
                let mut points = vec![self.point(way, p[0], at, h), self.point(way, p[1], at, h)];
                if down[0] && i == 0 {
                    points.insert(0, self.point(way, p[0], at, h - leg));
                }
                if down[1] && i == last {
                    points.push(self.point(way, p[1], at, h - leg));
                }
                Some(points)
            };
            let strict = self.beams.is_empty() || cage.finds(yard, d, false, most, |by| place(by, true));
            if cage.settle(yard, kind, d, false, most, |by| place(by, strict)) {
                let q = cage.bars[cage.bars.len() - 1].points[0];
                rows.push(Row { d, net, way, at: self.frame.to(q)[1 - way], run: p });
            }
        }
    }

    /// Where a bar at `at` goes past the small holes in its way.
    fn past(&self, r: &Region, at: f64, n: Net) -> f64 {
        let clear = n.d / 2.0 + 0.02;
        let hit = |x: f64| r.small.iter().find(|b| x > b[0][1] - clear + 1e-9 && x < b[1][1] + clear - 1e-9);
        let Some(b) = hit(at) else { return at };
        let mut ways = [b[0][1] - clear, b[1][1] + clear];
        ways.sort_by(|x, y| (x - at).abs().total_cmp(&(y - at).abs()));
        ways.into_iter().find(|x| (x - at).abs() <= n.step && hit(*x).is_none()).unwrap_or(at)
    }

    /// More bars beside the openings, as many as the opening cuts, half of them on each side; and one along every edge that has
    /// no bar of the net near it.
    #[allow(clippy::too_many_arguments)]
    fn beside(&self, yard: &mut Yard, cage: &mut Cage, rows: &mut Vec<Row>, r: &Region, net: usize, way: usize, n: Net, bend: f64) {
        let h = self.height(net, way, n.d);
        let off = self.off(cage, net, way, n.d, bend);
        let b = r.bounds();
        // so far from the next bar that nobody takes the two for a lap
        let clear = (4.5 * n.d).max(0.062) + n.d;
        // and so far at least: upright bars need more between them for the concrete to get down
        let tight = if self.stands { 0.053 } else { (4.0 * n.d).min(0.05) + 0.003 } + n.d;
        let hold = ((self.joins.anchor)(n.d) * 100.0 - 1e-6).ceil() / 100.0;
        for e in along(r) {
            let y = e.a[1];
            if (y - b[0][1]).abs() < 1e-3 || (y - b[1][1]).abs() < 1e-3 {
                continue;
            }
            // the concrete is on the left of an edge
            let into = if e.b[0] > e.a[0] { 1.0 } else { -1.0 };
            let (x0, x1) = (e.a[0].min(e.b[0]), e.a[0].max(e.b[0]));
            if self.held_by_beam(1 - way, y, [x0, x1]) {
                continue;
            }
            let open = e.hole || self.stands;
            let need = if open {
                // across the opening from this edge to the one that looks at it
                let there = along(r).iter().filter(|f| (f.a[1] - y) * into < -1e-6 && f.a[0].min(f.b[0]) < x1 - 1e-6 && f.a[0].max(f.b[0]) > x0 + 1e-6 && (f.b[0] > f.a[0]) != (e.b[0] > e.a[0])).map(|f| (f.a[1] - y).abs()).fold(f64::INFINITY, f64::min);
                if there.is_finite() { ((there / n.step / 2.0).ceil() as usize).clamp(2, 6) } else { 2 }
            } else {
                let near = rows.iter().any(|x| x.net == net && x.way == way && (x.at - y) * into > 0.0 && (x.at - y) * into < off + 0.1 && x.run[0] < x1 - 0.05 && x.run[1] > x0 + 0.05);
                usize::from(!near)
            };
            let mut at = y + into * off;
            for _ in 0..need {
                // the first place from the edge where concrete goes round the bar
                let beam = |x: f64| self.beams.iter().any(|b| b.deep && b.way == way && x > b.across[0] - 0.02 && x < b.across[1] + 0.02 && x0 < b.run[1] && x1 > b.run[0]);
                if beam(at) {
                    // a beam lies along the opening: it has the bars
                    break;
                }
                let place = |clear: f64| (0..70).map(|k| at + into * ASIDE * k as f64).find(|x| {
                    !beam(*x) && rows.iter().all(|w| w.net != net || w.way != way || (w.at - x).abs() > clear - 1e-6 || w.run[1] < x0 - hold || w.run[0] > x1 + hold)
                });
                // between bars that are lapped there is less room
                let place = place(clear).or_else(|| place(tight));
                let Some(x) = place else { break };
                let Some(run) = r.runs(x, off, self.side).into_iter().find(|u| u[0] < (x0 + x1) / 2.0 && u[1] > (x0 + x1) / 2.0) else { break };
                let foot = self.stands && way == 1 && run[0] < b[0][0] + self.side + 1e-6 && x0 - hold < run[0];
                let mut run = whole([run[0].max(x0 - hold), run[1].min(x1 + hold)]);
                if foot {
                    run[0] = b[0][0];
                }
                if run[1] - run[0] < 0.3 {
                    break;
                }
                self.straight(yard, cage, rows, no::BESIDE, net, way, n.d, h, x, run, false, 0.04, Some((r, off)), [false; 2]);
                at = x + into * clear;
            }
        }
    }

    /// Bars like the letter U round the edges that bars of this way come up to: between every two of them.
    #[allow(clippy::too_many_arguments)]
    fn round_edges(&self, yard: &mut Yard, cage: &mut Cage, rows: &[Row], r: &Region, upper: &Region, way: usize, (d, tie): (f64, bool)) {
        let b = r.bounds();
        let step = self.nets.iter().flatten().map(|n| n[way].step).fold(f64::INFINITY, f64::min);
        let thick = self.hi - self.lo;
        let long = ((2.0 * thick).max(15.0 * d) * 100.0 - 1e-6).ceil() / 100.0;
        // how the two legs lie: each in the row of the bars that go the same way
        let h = [0, 1].map(|net| self.height(net, way, d));
        // the legs that are laid here, those of the other side of a narrow part among them
        let mut legs: Vec<(f64, [f64; 2])> = Vec::new();
        for e in r.edges() {
            if (e.a[0] - e.b[0]).abs() > 0.01 * e.long() {
                continue;
            }
            let x = (e.a[0] + e.b[0]) / 2.0;
            if self.stands && way == 1 && ((x - b[0][0]).abs() < 1e-3 || ((self.grow > 0.0 || self.capped) && (x - b[1][0]).abs() < 1e-3)) {
                continue;
            }
            // an edge that only one of the faces has is that of a recess; the end of a wall may be cut askew where it meets another one
            let askew = if self.stands && way == 0 { 1.5 * thick } else { 2e-3 };
            let same = |f: &Edge| (f.b[1] > f.a[1]) == (e.b[1] > e.a[1]) && (f.a[0] - f.b[0]).abs() <= 0.01 * f.long();
            let ends: Vec<Edge> = upper.edges().into_iter().filter(|f| (f.a[0] - x).abs() < askew && ((f.a[0] - x).abs() < 2e-3 || same(f))).collect();
            let over: Vec<[f64; 2]> = ends.iter().filter(|f| f.a[1].min(f.b[1]) < e.a[1].max(e.b[1]) - 0.05 && f.a[1].max(f.b[1]) > e.a[1].min(e.b[1]) + 0.05).map(|f| [f.a[1].min(f.b[1]), f.a[1].max(f.b[1])]).collect();
            let Some(over) = over.into_iter().reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]) else { continue };
            // going up the edge has the concrete on its left
            let into = if e.b[1] > e.a[1] { -1.0 } else { 1.0 };
            let (y0, y1) = (e.a[1].min(e.b[1]), e.a[1].max(e.b[1]));
            if self.held_by_beam(way, x, [y0, y1]) {
                continue;
            }
            // between the bars of the net that end here
            let mut here: Vec<f64> = rows.iter().filter(|w| w.way == way && w.net == 0 && w.at > y0 && w.at < y1 && w.run.iter().any(|u| (u - x).abs() < self.side + 0.02)).map(|w| w.at).collect();
            here.sort_by(f64::total_cmp);
            here.dedup_by(|a, b| (*a - *b).abs() < 0.35 * step);
            let mut places: Vec<f64> = here.windows(2).filter(|w| w[1] - w[0] < 1.6 * step).map(|w| (w[0] + w[1]) / 2.0).collect();
            if places.is_empty() {
                let off = self.side + 1.5 * d;
                places = spread(y0 + off, y1 - off, step);
            }
            // where the sides of a sloping slab are upright, its two faces do not lie over one another
            let off = self.side + d / 2.0 + 1e-3;
            let within = [over[0].max(y0) + off, over[1].min(y1) - off];
            if within[0] > within[1] {
                continue;
            }
            places.iter_mut().for_each(|y| *y = y.clamp(within[0], within[1]));
            // the end of a wall that meets another one is tied into it: its bars go on to the far face of that one
            let other = ends.iter().map(|f| f.a[0]).min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs())).unwrap_or(x);
            let (inner, outer) = if (other - x) * into > 0.0 { (other, x) } else { (x, other) };
            let past = if self.stands && way == 0 {
                let out = if into > 0.0 { mul(self.frame.u, -1.0) } else { self.frame.u };
                let m = (x + other) / 2.0;
                let far = (self.beyond)(self.point(way, m - into * 0.005, (y0 + y1) / 2.0, (self.lo + self.hi) / 2.0), out);
                if far > 0.1 { Some(m - into * (far + 0.005)) } else { None }
            } else {
                None
            };
            let (tied, askew_end) = (past.is_some(), (outer - inner).abs() > 2e-3);
            // the legs are lapped with the bars of this wall behind the other one
            let most = (step / 4.0).min(0.055);
            // bars that go round the end of it: into the other wall as deep as it goes or before the bars at its far face, the legs where
            // they pass its upright bars; the plain end where there is no such place
            let mut tries: Vec<(f64, f64, f64, [f64; 2])> = Vec::new();
            if let Some(far) = past {
                for deep in [0.0, 0.012, 0.024, 0.036] {
                    // the first of them in the row of the level bars of the other wall, before its upright ones
                    let face = far + into * (self.cover[0].max(self.cover[1]) + d / 2.0 + deep);
                    let long = (((inner - face) * into + (self.joins.lap)(d)) * 100.0 - 1e-6).ceil() / 100.0;
                    for (a, c) in [(0.0, 0.0), (0.01, 0.01), (0.02, 0.0), (0.0, 0.02), (0.02, 0.02), (0.03, 0.03), (0.04, 0.0), (0.0, 0.04)] {
                        tries.push((face, long, inner, [h[0] + a, h[1] - c]));
                    }
                }
            }
            if !askew_end {
                tries.push((x + into * (self.side + d / 2.0), long, x, h));
            }
            for y in places {
                let at = |t: &(f64, f64, f64, [f64; 2]), by: f64| {
                    let (face, long, from, h) = *t;
                    let y = Some(y + by).filter(|y| *y > within[0] - 1e-6 && *y < within[1] + 1e-6)?;
                    let probe = if into > 0.0 { x + self.side + 0.01 } else { x - self.side - 0.01 };
                    let run = r.runs(y, self.side + d / 2.0, self.side).into_iter().find(|u| u[0] <= probe && u[1] >= probe)?;
                    let end = if into > 0.0 { (face + long).min(run[1]) } else { (face - long).max(run[0]) };
                    let enough = if from == x && !tied { (end - face).abs() > 0.1 } else { (end - from) * into > 0.1 };
                    enough.then(|| vec![self.point(way, end, y, h[0]), self.point(way, face, y, h[0]), self.point(way, face, y, h[1]), self.point(way, end, y, h[1])])
                };
                // not so near to a bar of the net that the two look like a lap
                let apart = |t: &(f64, f64, f64, [f64; 2]), by: f64| {
                    let (face, long) = (t.0, t.1);
                    let (a, b) = (face.min(face + into * long), face.max(face + into * long));
                    let near = |at: f64, run: &[f64; 2], other: f64| (at - y - by).abs() < 5.0 * other.max(d) + 0.002 && run[0] < b && run[1] > a;
                    let alone = !rows.iter().any(|w| w.way == way && near(w.at, &w.run, w.d)) && !legs.iter().any(|(at, run)| near(*at, run, d));
                    at(t, by).filter(|_| alone)
                };
                let last = tries.len().saturating_sub(1);
                let Some(t) = tries.iter().enumerate().find(|(i, t)| *i == last && !askew_end || cage.finds(yard, d, tie, most, |by| apart(t, by))).map(|x| x.1) else { continue };
                let face = t.0;
                let apart = |by: f64| apart(t, by);
                if cage.settle(yard, no::ROUND, d, tie, most, apart) {
                    let p = self.frame.to(cage.bars[cage.bars.len() - 1].points[0]);
                    legs.push((p[1 - way], [p[way].min(face), p[way].max(face)]));
                }
            }
        }
    }
}

/// The edges that go along the first way.
fn along(r: &Region) -> Vec<Edge> {
    r.edges().into_iter().filter(|e| (e.a[1] - e.b[1]).abs() < 0.01 * e.long() && e.long() > 0.05).collect()
}

// ------------------------------------------------------------------------------------------- stirrups

/// How far the middle of a bar stays from the inner faces of the two legs of a stirrup that it lies in the corner of: the
/// corner is round, and a thin bar does not go all the way into it.
fn nest(inner: f64, r: f64) -> f64 {
    r + (inner - r).max(0.0) * (1.0 - std::f64::consts::FRAC_1_SQRT_2)
}

/// The straight end of a stirrup past its bend, and the way from the corner to that end.
fn hook(d: f64, inner: f64) -> f64 {
    let straight = (6.0 * d).max(0.075);
    // the bend of 135 degrees takes tan(67.5°) of its radius
    straight + (inner + d / 2.0) * exact::tan(3.0 * std::f64::consts::PI / 8.0)
}

/// A closed stirrup in the plane of `x` and `y`: its middle, half of its two sides over the axis of the bar. The two ends are
/// side by side in the core, one bar higher the second.
fn tie(c: P, x: P, y: P, up: P, half: P2, d: f64, inner: f64) -> Vec<P> {
    let at = |a: f64, b: f64, h: f64| add(c, add(add(mul(x, a), mul(y, b)), mul(up, h)));
    let [a, b] = half;
    // an end goes round the bar in the corner and past it into the core: where it leaves its side, drawn sharp, is outside of
    // the corner by the root of two of the radius that it is bent by
    let out = (inner + d / 2.0) * std::f64::consts::SQRT_2;
    let l = hook(d, inner).min(out * std::f64::consts::SQRT_2 + 1.2 * a.min(b)) * std::f64::consts::FRAC_1_SQRT_2;
    vec![at(-a - out + l, -b + l, 0.0), at(-a - out, -b, 0.0), at(a, -b, 0.0), at(a, b, 0.0), at(-a, b, 0.0), at(-a, -b - out, d), at(-a + l, -b - out + l, d)]
}

// ------------------------------------------------------------------------------------------- columns

pub(super) enum Section {
    /// Half of the sides.
    Rect(P2),
    Round(f64),
}

/// The cage of a column.
pub(super) struct Post<'a> {
    /// The slabs that go through the column, from where to where: their nets have the place there.
    pub floors: Vec<[f64; 2]>,
    /// The middle of the section at the height 0, its sides, up.
    pub frame: Frame,
    pub section: Section,
    pub lo: f64,
    pub hi: f64,
    /// Where the bars begin and, for those that stand in a footing, how long the leg at the foot is.
    pub from: f64,
    pub leg: f64,
    /// Whether the concrete that the legs lie in goes round a point.
    pub holds: &'a dyn Fn(P) -> bool,
    /// Where they end.
    pub to: f64,
    /// They go on past the floor at this height, where those of the next column stand beside them.
    pub floor: Option<f64>,
    /// How far from the foot and from the head the ties are closer.
    pub near: [f64; 2],
    pub n: usize,
    pub d: f64,
    pub tie: f64,
    pub step: f64,
    pub dense: f64,
    pub cover: f64,
    /// The radius that a tie is bent round, on its inside.
    pub inner: f64,
}

/// How many bars stand between the corners along the first side and along the second.
pub(super) fn sides_of(n: usize, half: P2) -> [usize; 2] {
    let more = n.saturating_sub(4);
    let long = usize::from(half[1] > half[0] + 1e-6);
    let mut out = [more / 4; 2];
    if more % 4 >= 2 {
        out[long] += 1;
    }
    out
}

/// So deep from the face of a footing or of the ground slab the bars of its upper net lie, a tie under them among them.
const NET: f64 = 0.09;

impl Post<'_> {
    /// Where the bars stand in the section, and which way each goes when it makes room for the next one.
    fn places(&self) -> Vec<(P2, P2)> {
        let r = self.d / 2.0;
        match self.section {
            Section::Rect(half) => {
                let corner = half.map(|h| h - self.cover - self.tie - nest(self.inner, r));
                let face = half.map(|h| h - self.cover - self.tie - r);
                let mut out: Vec<P2> = vec![[-corner[0], -corner[1]], [corner[0], -corner[1]], [corner[0], corner[1]], [-corner[0], corner[1]]];
                let more = sides_of(self.n, half);
                for (k, s) in [(0, -1.0), (0, 1.0), (1, -1.0), (1, 1.0)] {
                    for i in 1..=more[k] {
                        let x = corner[k] * (2.0 * i as f64 / (more[k] + 1) as f64 - 1.0);
                        let mut p = [0.0; 2];
                        (p[k], p[1 - k]) = (x, s * face[1 - k]);
                        out.push(p);
                    }
                }
                out.into_iter().enumerate().map(|(i, p)| {
                    let to = |x: f64| if x > 1e-9 { -1.0 } else { 1.0 };
                    // in a corner the next bar lies between the two ends of the stirrup, one between the corners goes along its side
                    let v = if i < 4 { p.map(|x| to(x) * std::f64::consts::FRAC_1_SQRT_2) } else if p[1].abs() < face[1] - 1e-6 { [0.0, to(p[1])] } else { [to(p[0]), 0.0] };
                    (p, v)
                }).collect()
            }
            Section::Round(radius) => {
                let at = radius - self.cover - self.tie - r;
                (0..self.n).map(|i| { let (s, c) = exact::sin_cos(std::f64::consts::TAU * i as f64 / self.n as f64); ([at * c, at * s], [-c, -s]) }).collect()
            }
        }
    }

    pub fn lay(&self, yard: &mut Yard, cage: &mut Cage) {
        let f = &self.frame;
        let at = |p: P2, h: f64| f.from([p[0], p[1], h]);
        let places = self.places();
        for (i, (p, by)) in places.iter().enumerate() {
            // the legs at the foot turn one after another round the column, so that the cage stands by itself
            const WAYS: [P2; 4] = [[-1.0, 0.0], [0.0, -1.0], [1.0, 0.0], [0.0, 1.0]];
            let first = match self.section {
                Section::Rect(_) if i < 4 => i,
                _ if p[0].abs() >= p[1].abs() => if p[0] < 0.0 { 0 } else { 2 },
                _ => if p[1] < 0.0 { 1 } else { 3 },
            };
            // the first way round that ends in concrete; where there is none the bar stands without a leg
            let out = (0..4).map(|k| WAYS[(first + k) % 4]).find(|w| self.leg > 0.0 && (self.holds)(at([p[0] + w[0] * (self.leg + 0.03), p[1] + w[1] * (self.leg + 0.03)], self.from)));
            let bar = |raise: f64| {
                let from = self.from + raise;
                let mut points = Vec::new();
                if let Some(out) = out {
                    points.push(at([p[0] + out[0] * self.leg, p[1] + out[1] * self.leg], from));
                }
                points.push(at(*p, from));
                if let Some(floor) = self.floor {
                    // bent aside under the floor by its own thickness, one to six
                    let q = [p[0] + by[0] * self.d, p[1] + by[1] * self.d];
                    points.push(at(*p, floor - 6.0 * self.d));
                    points.push(at(q, floor));
                    points.push(at(q, self.to));
                } else {
                    points.push(at(*p, self.to));
                }
                points
            };
            // at the foot it stands on the bars that lie there: the first height that is free
            let tries = if self.leg > 0.0 { 12 } else { 0 };
            let found = (0..=tries).map(|k| bar(k as f64 * ASIDE)).find(|b| yard.runs(&cage.way(self.d, false, b), self.d));
            let stuck = found.is_none();
            let points = found.unwrap_or_else(|| bar(0.0));
            let way = cage.way(self.d, false, &points);
            yard.put(&way, self.d);
            if stuck {
                cage.stuck.push((way, self.d));
            }
            cage.lay(no::BARS, self.d, false, points);
        }
        // the ties: closer at the foot and at the head
        let (a, b) = (self.lo + 0.05, self.hi - 0.05);
        let zones = [(a, self.lo + self.near[0], self.dense), (self.lo + self.near[0], self.hi - self.near[1], self.step), (self.hi - self.near[1], b, self.dense)];
        let mut heights: Vec<f64> = Vec::new();
        for (from, to, step) in zones {
            let (from, to) = (from.max(a), to.min(b));
            if to - from > -1e-9 {
                heights.extend(spread(from, to, step));
            }
        }
        for [bottom, top] in &self.floors {
            // the nets of a slab stay where they are: a tie stands under it, over it or between its two nets
            let (under, over, between) = (bottom - 0.02, top + 0.02, (bottom + top) / 2.0);
            heights.retain(|h| *h < bottom - 0.012 || *h > top + 0.012);
            heights.sort_by(f64::total_cmp);
            let next = |heights: &[f64]| { let k = heights.partition_point(|h| *h < between); (k.checked_sub(1).map(|k| heights[k]), heights.get(k).copied()) };
            let far = |a: Option<f64>, b: Option<f64>| a.zip(b).is_some_and(|(a, b)| b - a > self.step + 1e-6);
            let (below, above) = next(&heights);
            if !far(below, above) {
                continue;
            }
            if top - bottom > 0.155 {
                heights.push(between);
            }
            let here = (top - bottom > 0.155).then_some(between);
            for (stand, one, other) in [(under, below, here.or(Some(over))), (over, above, here.or(Some(under)))] {
                let gap = if stand < between { far(one, other) } else { far(other, one) };
                if gap {
                    // the one beside it moves there when the two would stand side by side
                    let past = heights.iter().copied().filter(|h| if stand < between { Some(*h) < one } else { Some(*h) > one }).fold(f64::INFINITY, |a: f64, h| if (h - stand).abs() < (a - stand).abs() { h } else { a });
                    heights.retain(|h| Some(*h) != one || (*h - stand).abs() > 0.05 || (past - stand).abs() > self.step + 1e-6);
                    heights.push(stand);
                }
            }
        }
        // and those that hold the bars together in the footing, under its upper net
        if self.leg > 0.0 && self.lo - self.from > 0.19 {
            heights.extend(spread(self.from + 0.1, self.lo - NET, self.step));
        }
        heights.sort_by(f64::total_cmp);
        heights.dedup_by(|x, y| (*x - *y).abs() < 0.02);
        for h in heights {
            self.hoop(yard, cage, h);
        }
    }

    /// Whether a tie would stand among the bars of a slab.
    fn in_net(&self, h: f64) -> bool {
        if h > self.lo - NET + 1e-6 && h < self.lo {
            return true;
        }
        self.floors.iter().any(|[a, b]| h > a - 0.012 && h < b + 0.012 && (h - (a + b) / 2.0).abs() > (b - a) / 2.0 - 0.06)
    }

    fn hoop(&self, yard: &mut Yard, cage: &mut Cage, h: f64) {
        let f = &self.frame;
        let c = |h: f64| f.from([0.0, 0.0, h]);
        match self.section {
            Section::Rect(half) => {
                let side = half.map(|x| x - self.cover - self.tie / 2.0);
                cage.settle(yard, no::TIES, self.tie, true, 0.05, |by| (by == 0.0 || !self.in_net(h + by)).then(|| tie(c(h + by), f.u, f.v, f.n, side, self.tie, self.inner)));
                for (from, to) in self.held(half) {
                    let l = [to[0] - from[0], to[1] - from[1]];
                    let k = usize::from(l[1].abs() > l[0].abs());
                    let grip = self.d.max(2.0 * self.inner) / 2.0 + self.tie / 2.0;
                    // round the bar at each end and back beside it
                    let mut across = [0.0; 2];
                    across[1 - k] = grip;
                    let along = |s: f64| { let mut v = [0.0; 2]; v[k] = s * l[k].signum(); v };
                    let (out, back) = (self.d / 2.0 + self.tie / 2.0, 5.0 * self.tie + 0.02);
                    let p = |b: P2, a: P2, s: f64| [b[0] + a[0] + s * across[0], b[1] + a[1] + s * across[1]];
                    let level = |by: f64| {
                        let z = h + self.tie + by;
                        Some([p(from, along(back), 1.0), p(from, along(-out), 1.0), p(from, along(-out), -1.0), p(to, along(out), -1.0), p(to, along(out), 1.0), p(to, along(-back), 1.0)].map(|q| f.from([q[0], q[1], z])).to_vec())
                    };
                    cage.settle(yard, no::PINS, self.tie, true, 0.03, level);
                }
            }
            Section::Round(radius) => {
                let r = radius - self.cover - self.tie / 2.0;
                // all the way round and a lap of 30 diameters more
                let sweep = std::f64::consts::TAU + (30.0 * self.tie).max(0.2) / r;
                let ring: Vec<P> = (0..=8).map(|i| { let a = sweep * i as f64 / 8.0; let (s, k) = exact::sin_cos(a); f.from([r * k, r * s, h + self.tie * i as f64 / 8.0]) }).collect();
                yard.put(&ring, self.tie);
                cage.lay(no::TIES, self.tie, true, ring);
                if let Some(b) = cage.bars.last_mut() {
                    b.ring = true;
                }
            }
        }
    }

    /// The bars that a tie of their own holds from both sides: every second one between the corners, where the side is longer than
    /// 400 mm or has more than four bars.
    fn held(&self, half: P2) -> Vec<(P2, P2)> {
        let more = sides_of(self.n, half);
        let places = self.places();
        let mut out = Vec::new();
        for k in 0..2 {
            if more[k] == 0 || (2.0 * half[k] <= 0.4 + 1e-6 && more[k] + 2 <= 4) {
                continue;
            }
            let row: Vec<P2> = places[4..].iter().map(|p| p.0).filter(|p| p[1 - k] < 0.0 && places[4..].iter().any(|q| (q.0[k] - p[k]).abs() < 1e-9 && q.0[1 - k] > 0.0 && (q.0[1 - k] + p[1 - k]).abs() < 1e-9)).filter(|p| (p[1 - k].abs() - (half[1 - k] - self.cover - self.tie - self.d / 2.0)).abs() < 1e-6).collect();
            for p in row.iter().skip(usize::from(more[k] > 1 && more[k] % 2 == 1)).step_by(2) {
                let mut q = *p;
                q[1 - k] = -q[1 - k];
                out.push((*p, q));
            }
        }
        out
    }
}

// ------------------------------------------------------------------------------------------- beams

/// Bars of one kind in a row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Few {
    pub n: usize,
    pub d: f64,
}

/// The cage of beams that go on in one line.
pub(super) struct Line<'a> {
    /// The middle of the width at the height 0, along the line, across it, up.
    pub frame: Frame,
    pub half: f64,
    pub lo: f64,
    pub hi: f64,
    /// From where to where the concrete goes, the outer supports with it.
    pub from: f64,
    pub to: f64,
    /// What it lies on, along the line.
    pub supports: Vec<[f64; 2]>,
    pub top: Few,
    pub bottom: Few,
    /// More bars over the supports and in the middles of the spans.
    pub over: Option<Few>,
    pub span: Option<Few>,
    pub side: Option<f64>,
    pub tie: f64,
    pub near: f64,
    pub between: f64,
    pub cover: [f64; 2],
    pub beside: f64,
    pub inner: f64,
    /// Whether there is concrete at a point, of the line or of what holds it.
    pub holds: &'a dyn Fn(P) -> bool,
    pub joins: Joins<'a>,
}

impl Line<'_> {
    /// The clear spans: between the supports, and past the last ones where the line goes on.
    pub fn spans(&self) -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        let mut at = self.from;
        for s in &self.supports {
            if s[0] - at > 0.2 {
                out.push([at, s[0]]);
            }
            at = at.max(s[1]);
        }
        if self.to - at > 0.2 {
            out.push([at, self.to]);
        }
        out
    }

    /// Where the bars of a face stand across: the corners first, the others evenly between them.
    fn across(&self, few: &Few, aside: f64) -> Vec<f64> {
        // the bars lie on the level legs of the stirrups, so those in the corners begin where the bends end
        let c = self.half - self.beside - self.tie - aside - self.inner.max(few.d / 2.0);
        if few.n < 2 {
            return vec![0.0];
        }
        (0..few.n).map(|i| c * (2.0 * i as f64 / (few.n - 1) as f64 - 1.0)).collect()
    }

    fn height(&self, top: bool, d: f64) -> f64 {
        let off = self.cover[top as usize] + self.tie + d / 2.0;
        if top { self.hi - off } else { self.lo + off }
    }

    /// By how much the main bars go to the middle of the height, at the bottom and at the top, and how much nearer to one another
    /// the sides of the cage are, so that all of them pass what lies already: the least that is free over the whole line.
    fn fit(&self, yard: &Yard) -> ([f64; 2], f64, bool) {
        let clear = |top: bool, few: &Few, down: f64, aside: f64| {
            let h = self.height(top, few.d) - if top { down } else { -down };
            let e = self.beside.max(0.025) + 0.03;
            self.across(few, aside).iter().all(|y| yard.runs(&[self.frame.from([self.from + e, *y, h]), self.frame.from([self.to - e, *y, h])], few.d))
        };
        let most = (self.half - self.beside - self.tie - self.inner - self.top.d.max(self.bottom.d)).clamp(0.0, 0.06);
        let mut best: Option<([f64; 2], f64)> = None;
        for j in 0..=12 {
            let aside = j as f64 * ASIDE;
            if aside > most + 1e-9 || best.is_some_and(|b| b.0[0] + b.0[1] + b.1 <= aside + 1e-9) {
                break;
            }
            let down = [(false, &self.bottom), (true, &self.top)].map(|(top, few)| (0..=12).map(|i| i as f64 * ASIDE).find(|d| clear(top, few, *d, aside)));
            if let [Some(a), Some(b)] = down {
                if best.is_none_or(|x| a + b + aside < x.0[0] + x.0[1] + x.1 - 1e-9) {
                    best = Some(([a, b], aside));
                }
            }
        }
        best.map_or(([0.0; 2], 0.0, false), |b| (b.0, b.1, true))
    }

    /// Where a bar is cut: its laps lie in `good`, as far along as the bar reaches.
    fn cuts(&self, a: f64, b: f64, lap: f64, good: &[[f64; 2]], second: bool) -> Vec<[f64; 2]> {
        let stock = self.joins.stock;
        if b - a <= stock + 1e-6 || stock < 2.5 * lap {
            return vec![[a, b]];
        }
        let mut out = Vec::new();
        let mut at = a;
        while b - at > stock + 1e-6 {
            let last = at + stock - lap / 2.0;
            let least = at + 1.5 * lap;
            // side by side the laps of two bars are 1.3 of their length apart
            let by = if second { 0.65 * lap } else { -0.65 * lap };
            let c = good.iter().map(|g| (g[0] + g[1]) / 2.0 + by).filter(|c| *c <= last && *c >= least).fold(f64::NEG_INFINITY, f64::max);
            let c = if c.is_finite() { c } else { last - if second { 1.3 * lap } else { 0.0 } };
            out.push([at, c + lap / 2.0]);
            at = c - lap / 2.0;
        }
        out.push([at, b]);
        out
    }

    pub fn lay(&self, yard: &mut Yard, cage: &mut Cage) {
        let f = &self.frame;
        let spans = self.spans();
        let middles: Vec<[f64; 2]> = spans.iter().map(|s| { let q = (s[1] - s[0]) / 3.0; [s[0] + q, s[1] - q] }).collect();
        let (shift, aside, fits) = self.fit(yard);
        for (top, few) in [(true, &self.top), (false, &self.bottom)] {
            let down = shift[top as usize];
            let h = self.height(top, few.d) - if top { down } else { -down };
            let good = if top { &middles } else { &self.supports };
            let lap = ((self.joins.lap)(few.d) * 100.0 - 1e-6).ceil() / 100.0;
            let hold = (self.joins.anchor)(few.d);
            let end = self.beside.max(0.025) + few.d / 2.0;
            for (i, y) in self.across(few, aside).into_iter().enumerate() {
                // the ends stay in the concrete and inside the bars of what stands there
                // the longest leg that has room over the bottom bars
                let room = self.hi - self.lo - self.cover[0] - self.cover[1] - 2.0 * self.tie - few.d - self.bottom.d - 0.03;
                let stop = |x: f64, s: f64| {
                    let probe = |x: f64| { let mut p = vec![f.from([x, y, h]), f.from([x + s * 0.2, y, h])]; if top && room > 0.1 { p.insert(0, f.from([x, y, h - room])) } cage.way(few.d, false, &p) };
                    let fits = |x: f64| (self.holds)(f.from([x - s * end, y, h])) && yard.runs(&probe(x), few.d);
                    (0..=300).map(|k| x + s * k as f64 * ASIDE).find(|x| fits(*x)).unwrap_or(x)
                };
                let (a, b) = (stop(self.from + end, 1.0), stop(self.to - end, -1.0));
                let parts = self.cuts(a, b, lap, good, i % 2 == 1);
                let n = parts.len();
                for (k, p) in parts.into_iter().enumerate() {
                    // two bars of a lap lie side by side; in an upper corner the second one between the two ends of the stirrup,
                    // which go askew into the core
                    let next = if k % 2 == 0 { 0.0 } else { few.d };
                    let (in_y, down) = if top && i % (few.n - 1).max(1) == 0 { (next * std::f64::consts::FRAC_1_SQRT_2, next * std::f64::consts::FRAC_1_SQRT_2) } else { (next, 0.0) };
                    let (y, h) = (y - in_y * if y > 0.0 { 1.0 } else { -1.0 }, h - down);
                    let mut points = vec![f.from([p[0], y, h]), f.from([p[1], y, h])];
                    if top {
                        // at the last supports the top bars turn down when the support is too short to hold them straight
                        let deep = |x: Option<&[f64; 2]>, from: f64| x.map_or(0.0, |s| if from < (s[0] + s[1]) / 2.0 { s[1] - from } else { from - s[0] });
                        let leg = |has: f64| (hold - has).max(10.0 * few.d).max(0.12).min(room);
                        if k == 0 {
                            let has = deep(self.supports.first().filter(|s| s[0] < p[0] + 0.1), p[0]);
                            if has < hold && room > 0.1 {
                                points.insert(0, f.from([p[0], y, h - leg(has)]));
                            }
                        }
                        if k + 1 == n {
                            let has = deep(self.supports.last().filter(|s| s[1] > p[1] - 0.1), p[1]);
                            if has < hold && room > 0.1 {
                                points.push(f.from([p[1], y, h - leg(has)]));
                            }
                        }
                    }
                    let way = cage.way(few.d, false, &points);
                    if !fits || !yard.runs(&way, few.d) {
                        cage.stuck.push((way.clone(), few.d));
                    }
                    yard.put(&way, few.d);
                    cage.lay(if top { no::BARS } else { no::LINE_LOWER }, few.d, false, points);
                }
            }
        }
        // more bars between those in the corners
        let more = |kind: u32, top: bool, few: Few, runs: Vec<[f64; 2]>, yard: &mut Yard, cage: &mut Cage| {
            let main = if top { &self.top } else { &self.bottom };
            let down = shift[top as usize];
            let h = self.height(top, main.d) - if top { down } else { -down } - (main.d - few.d) / 2.0 * if top { -1.0 } else { 1.0 };
            let edge = self.across(main, aside).last().copied().unwrap_or(0.0);
            // in the gaps between the main bars, from the middle out
            let gaps = main.n.max(2) - 1;
            let mut at: Vec<f64> = (0..gaps).flat_map(|g| {
                let inside = few.n / gaps + usize::from(g < few.n % gaps);
                let (a, b) = (edge * (2.0 * g as f64 / gaps as f64 - 1.0), edge * (2.0 * (g + 1) as f64 / gaps as f64 - 1.0));
                (1..=inside).map(move |k| a + (b - a) * k as f64 / (inside + 1) as f64)
            }).collect();
            at.sort_by(f64::total_cmp);
            for run in runs {
                for y in &at {
                    cage.settle(yard, kind, few.d, false, 0.03, |by| Some(vec![f.from([run[0], y + by, h]), f.from([run[1], y + by, h])]));
                }
            }
        };
        let limit = [self.from + self.beside.max(0.025) + 0.03, self.to - self.beside.max(0.025) - 0.03];
        if let Some(few) = self.over {
            let runs = self.supports.iter().filter_map(|s| {
                // a quarter of the longer span beside the support to both sides, the same way round
                let next = spans.iter().filter(|p| (p[1] - s[0]).abs() < 0.01 || (p[0] - s[1]).abs() < 0.01).map(|p| p[1] - p[0]).fold(0.0, f64::max);
                let reach = (next / 4.0).max((self.joins.anchor)(few.d));
                (next > 0.0).then(|| whole([(s[0] - reach).max(limit[0]), (s[1] + reach).min(limit[1])]))
            }).collect();
            more(no::LINE_OVER, true, few, runs, yard, cage);
        }
        if let Some(few) = self.span {
            let runs = spans.iter().map(|s| whole([(s[0] - 15.0 * few.d).max(limit[0]), (s[1] + 15.0 * few.d).min(limit[1])])).collect();
            more(no::LINE_SPAN, false, few, runs, yard, cage);
        }
        if let Some(d) = self.side {
            let (a, b) = (self.height(false, self.bottom.d), self.height(true, self.top.d));
            for s in [-1.0, 1.0] {
                let y = s * (self.half - self.beside - self.tie - aside - d / 2.0);
                let hs = spread(a, b, 0.4);
                for h in &hs[1..hs.len() - 1] {
                    for (k, p) in self.cuts(limit[0], limit[1], (self.joins.lap)(d), &middles, s > 0.0).into_iter().enumerate() {
                        let y = y - if k % 2 == 1 { s * d } else { 0.0 };
                        cage.settle(yard, no::LINE_SIDE, d, false, 0.03, |by| Some(vec![f.from([p[0], y, h + by]), f.from([p[1], y, h + by])]));
                    }
                }
            }
        }
        // the stirrups stand in the clear spans, closer beside the supports; they hold the main bars where those are
        let (lo, hi) = (self.lo + self.cover[0] + self.tie / 2.0 + shift[0], self.hi - self.cover[1] - self.tie / 2.0 - shift[1]);
        let half = [self.half - self.beside - self.tie / 2.0 - aside, (hi - lo) / 2.0];
        for s in spans {
            let (a, b) = (s[0] + 0.05, s[1] - 0.05);
            let q = (s[1] - s[0]) / 4.0;
            let mut at: Vec<f64> = Vec::new();
            for (from, to, step) in [(a, a + q, self.near), (a + q, b - q, self.between), (b - q, b, self.near)] {
                at.extend(spread(from, to, step));
            }
            at.sort_by(f64::total_cmp);
            at.dedup_by(|x, y| (*x - *y).abs() < 0.02);
            for x in at {
                cage.settle(yard, no::LINE_TIES, self.tie, true, 0.03, |by| Some(tie(f.from([x + by, 0.0, (lo + hi) / 2.0]), f.v, mul(f.n, -1.0), f.u, half, self.tie, self.inner)));
            }
        }
    }
}

// ------------------------------------------------------------------------------------------- footings

/// The basket of a footing: bars both ways along its bottom, turned up at the sides, and rings round them.
pub(super) struct Pad {
    /// The middle at the height 0, its longer side first.
    pub frame: Frame,
    pub half: P2,
    pub lo: f64,
    pub net: Net,
    /// How far up the bars go at the sides; 0 for straight ones.
    pub up: f64,
    pub rings: usize,
    pub ring: f64,
    /// The concrete under the net, or as high as the heads of the piles that it lies on.
    pub under: f64,
    pub cover: f64,
    pub inner: f64,
}

impl Pad {
    pub fn lay(&self, yard: &mut Yard, cage: &mut Cage) {
        let (d, r) = (self.net.d, self.net.d / 2.0);
        for way in 0..2 {
            let h = self.lo + self.under + r + if way == 0 { 0.0 } else { d };
            let end = self.half[way] - self.cover - if self.up > 0.0 { r } else { 0.0 };
            // the upper ones lie inside the bends of the lower ones
            let inner = (cage.bend)(d, false) - r;
            let off = self.cover + if self.up <= 0.0 { r } else if way == 0 { d + r } else { d + inner.max(r) };
            let at = |a: f64, c: f64, h: f64| self.frame.from(if way == 0 { [a, c, h] } else { [c, a, h] });
            for c in spread(-self.half[1 - way] + off, self.half[1 - way] - off, self.net.step) {
                let bar = |by: f64| {
                    let c = c + by;
                    let mut p = vec![at(-end, c, h), at(end, c, h)];
                    if self.up > 0.0 {
                        let top = self.lo + self.under + r + self.up;
                        p.insert(0, at(-end, c, top));
                        p.push(at(end, c, top));
                    }
                    Some(p)
                };
                cage.settle(yard, no::BARS, d, false, (self.net.step / 4.0).min(0.05), bar);
            }
        }
        if self.rings == 0 || self.up <= 0.0 {
            return;
        }
        let half = self.half.map(|x| x - self.cover - d - self.ring / 2.0);
        let (a, b) = (self.lo + self.under + 2.0 * d + self.ring + 0.05, self.lo + self.under + self.up - 0.03);
        let heights: Vec<f64> = if self.rings == 1 { vec![b] } else { (0..self.rings).map(|i| a + (b - a) * i as f64 / (self.rings - 1) as f64).collect() };
        for h in heights {
            cage.settle(yard, no::TIES, self.ring, true, 0.03, |by| Some(tie(self.frame.from([0.0, 0.0, h + by]), self.frame.u, self.frame.v, self.frame.n, half, self.ring, self.inner)));
        }
    }
}

/// The middle of a rectangle, its two ways and half of its sides; nothing for another outline.
pub(super) fn rectangle(l: &[P2]) -> Option<(P2, P2, P2)> {
    let [a, b, c, d] = l[..] else { return None };
    let v = |p: P2, q: P2| [q[0] - p[0], q[1] - p[1]];
    let (x, y) = (v(a, b), v(b, c));
    let (lx, ly) = ((x[0] * x[0] + x[1] * x[1]).sqrt(), (y[0] * y[0] + y[1] * y[1]).sqrt());
    let square = (x[0] * y[0] + x[1] * y[1]).abs() < 2e-3 * lx * ly;
    let closed = (a[0] + c[0] - b[0] - d[0]).abs() < 1e-3 && (a[1] + c[1] - b[1] - d[1]).abs() < 1e-3;
    (square && closed && lx > 0.0 && ly > 0.0).then(|| ([(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0], [x[0] / lx, x[1] / lx], [lx / 2.0, ly / 2.0]))
}

/// The middle and the radius of an outline that is drawn for a circle.
pub(super) fn circle(l: &[P2]) -> Option<(P2, f64)> {
    if l.len() < 8 {
        return None;
    }
    let n = l.len() as f64;
    let c = [l.iter().map(|p| p[0]).sum::<f64>() / n, l.iter().map(|p| p[1]).sum::<f64>() / n];
    let far = |p: &P2| ((p[0] - c[0]) * (p[0] - c[0]) + (p[1] - c[1]) * (p[1] - c[1])).sqrt();
    let (lo, hi) = l.iter().map(far).fold((f64::INFINITY, 0.0f64), |s, x| (s.0.min(x), s.1.max(x)));
    (hi - lo < 0.02 * hi).then_some((c, hi))
}

/// A corner of a bar that is bent round.
struct Bend {
    from: P,
    to: P,
    centre: P,
    radius: f64,
}

/// The bends of a line with sharp corners. A side that is too short for the bends at its ends gets smaller ones.
fn bends(points: &[P], radius: f64) -> Vec<Bend> {
    let last = points.len() - 1;
    let mut out = Vec::new();
    for i in 1..last {
        let (a, b, c) = (points[i - 1], points[i], points[i + 1]);
        let (Some(u), Some(v)) = (unit(sub(b, a)), unit(sub(c, b))) else { continue };
        let cos = crate::solids::dot(u, v).clamp(-1.0, 1.0);
        let Some(w) = unit(sub(v, u)).filter(|_| cos < 1.0 - 1e-9) else { continue };
        // tan and cos of half of the turn
        let (half, near) = (((1.0 - cos) / (1.0 + cos)).sqrt(), ((1.0 + cos) / 2.0).sqrt());
        let share = |l: f64, end: bool| if end { l } else { l / 2.0 };
        let room = share(len(sub(b, a)), i == 1).min(share(len(sub(c, b)), i + 1 == last)) * 0.98;
        let r = radius.min(room / half);
        out.push(Bend { from: sub(b, mul(u, r * half)), to: add(b, mul(v, r * half)), centre: add(b, mul(w, r / near)), radius: r });
    }
    out
}

/// A bar with its corners bent round: the points of its axis, and which three of them each arc goes through.
pub(super) fn bent(points: &[P], radius: f64) -> (Vec<P>, Vec<[usize; 3]>) {
    let mut out = vec![points[0]];
    let mut arcs = Vec::new();
    for b in bends(points, radius) {
        let from = out.len();
        let middle = unit(sub(add(b.from, b.to), mul(b.centre, 2.0))).map_or(b.from, |w| add(b.centre, mul(w, b.radius)));
        out.extend([b.from, middle, b.to]);
        arcs.push([from, from + 1, from + 2]);
    }
    out.push(points[points.len() - 1]);
    (out, arcs)
}
