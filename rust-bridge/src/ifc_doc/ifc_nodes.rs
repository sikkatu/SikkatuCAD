// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The places where elements of reinforced concrete meet: what stands on a foundation, what goes through a floor, the corners
//! and the junctions of walls. Each is cut out of the model with all the bars that go through it, whichever element they
//! belong to; places that look alike are one detail with their number.
//!
//! `sheet/nodes.rs` puts them on paper.

use std::collections::BTreeSet;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use ifc::EntityId;

use super::ifc_bar_lie::{Cast, Lying};
use super::ifc_bar_region::{frame_of, Frame};
use super::ifc_plan::Plane;
use super::ifc_skin::{cut, fine, FINE, IP};
use super::ifc_takeoff::Reader;
use super::IfcDoc;
use crate::sheet::nodes::{Kind, Line, Node};
use crate::sheet::place::P2;
use crate::sheet::scheme::Scheme;
use crate::solids::{add, cross, dot, len, mul, sub, unit, Cube, P};

const UP: P = [0.0, 0.0, 1.0];
/// How far from the middle of a node its drawing goes, metres.
const WIDE: f64 = 0.75;
const OVER: f64 = 0.95;
const UNDER: f64 = 0.55;
/// Bars of a net no further from the plane than this are seen in it; of a beam or a column those in its half are, up to so much.
const SEEN: f64 = 0.1;
const HALF: f64 = 0.35;
/// More details than this of one kind are not drawn: a reader looks for what is typical.
const MOST: usize = 10;

/// A place that was found: how it may be looked at, and how much of it is shown.
struct Place {
    kind: Kind,
    at: P,
    frames: Vec<Frame>,
    /// Left, below, right, above the middle, metres.
    window: [f64; 4],
}

fn mm(x: f64) -> f64 {
    x * 1000.0
}

/// How far a body reaches along a way from a point.
fn far(c: &Cast, at: P, w: P) -> (f64, f64) {
    let (a, b) = c.span(w);
    let o = dot(at, w);
    (a - o, b - o)
}

/// The middle of a body in plan.
fn middle(c: &Cast) -> P {
    let m = c.solid.cube.middle();
    [m[0], m[1], 0.0]
}

/// The ways of what stands: along it and through it.
fn ways(c: &Cast) -> Option<(P, P)> {
    let f = frame_of(&c.solid.tris, UP)?;
    let long = |w: P| { let (a, b) = c.span(w); b - a };
    Some(if long(f.u) >= long(f.v) { (f.u, f.v) } else { (f.v, f.u) })
}

impl IfcDoc {
    /// The details of a building, and on its schemes where each of them is.
    pub(super) fn nodes(&self, r: &Reader, lying: &Lying, schemes: &mut [Scheme], plane: &Plane) -> Vec<Node> {
        let all = self.concrete_of(r, lying);
        let with: BTreeSet<EntityId> = lying.rods.iter().filter_map(|b| b.host).collect();
        let mut out: Vec<(Node, String, Vec<P>)> = Vec::new();
        for p in places(&all, &with) {
            let made = p.frames.iter().filter_map(|f| self.node(lying, &all, &p, f)).min_by(|a, b| a.1.cmp(&b.1));
            let Some((node, same)) = made else { continue };
            match out.iter_mut().find(|o| o.0.kind == p.kind && o.1 == same) {
                Some(o) => {
                    o.0.count += 1;
                    o.2.push(p.at);
                }
                None => out.push((node, same, vec![p.at])),
            }
        }
        // the typical ones of each kind, as they come from below up
        let mut keep: Vec<(Node, String, Vec<P>)> = Vec::new();
        for kind in [Kind::Base, Kind::Floor, Kind::Walls] {
            let (mut mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut out).into_iter().partition(|o| o.0.kind == kind);
            out = rest;
            mine.sort_by_key(|o| std::cmp::Reverse(o.0.count));
            mine.truncate(MOST);
            keep.extend(mine);
        }
        for (i, (n, _, at)) in keep.iter().enumerate() {
            for p in at {
                // on the layout of what stands, under the floor that it is at
                let on = schemes.iter_mut().filter(|s| if n.kind == Kind::Base { s.what == "base" } else { s.what == "posts" && s.level.is_some_and(|z| z < p[2] - 0.2) }).max_by(|a, b| a.level.unwrap_or(0.0).total_cmp(&b.level.unwrap_or(0.0)));
                if let Some(s) = on {
                    s.nodes.push((i + 1, plane.at(p[0], p[1])));
                }
            }
        }
        keep.into_iter().map(|k| k.0).collect()
    }

    /// A node in a frame, and a text that is the same for all that look alike.
    fn node(&self, lying: &Lying, all: &[(&Cast, &'static str)], p: &Place, f: &Frame) -> Option<(Node, String)> {
        let w = p.window;
        let window = vec![[[-w[0], -w[1]], [w[2], -w[1]], [w[2], w[3]], [-w[0], w[3]]].map(fine).to_vec()];
        let cube = Cube::of([[-w[0], -w[1]], [w[2], w[3]], [-w[0], w[3]], [w[2], -w[1]]].map(|q| f.from([q[0], q[1], 0.0]))).grown(0.01);
        // what is poured together is one body, however it is drawn into one another: the foundation, the floor, what stands, the piles
        let mut shapes: Vec<Vec<Vec<P2>>> = Vec::new();
        let mut before: Vec<Vec<IP>> = Vec::new();
        for kinds in [&["footing", "raft", "grade"][..], &["slab", "roof", "beam", "member", "stair"], &["column", "wall"], &["pile"]] {
            let mine: Vec<Vec<IP>> = all.iter().filter(|c| kinds.contains(&c.1) && c.0.solid.cube.meets(&cube)).flat_map(|c| cut(&c.0.solid.tris, f, 0.0)).collect();
            if mine.is_empty() {
                continue;
            }
            let own: Vec<Vec<IP>> = mine.overlay(&before, OverlayRule::Difference, FillRule::NonZero).into_iter().flatten().collect();
            for s in own.overlay(&window, OverlayRule::Intersect, FillRule::EvenOdd) {
                shapes.push(s.into_iter().map(|l| l.into_iter().map(|q| [q.x as f64 / FINE * 1000.0, q.y as f64 / FINE * 1000.0]).collect()).collect());
            }
            before.extend(own);
        }
        if shapes.is_empty() {
            return None;
        }
        // ---- the bars that lie in the plane, those behind one another once, and those that go through it
        let mut lines: Vec<Line> = Vec::new();
        let steel = &lying.steel;
        let named = |id: EntityId| super::ifc_edit::guid(&self.model, self.schema, id).unwrap_or_default();
        let inside = |q: P2| q[0] > -mm(w[0]) && q[0] < mm(w[2]) && q[1] > -mm(w[1]) && q[1] < mm(w[3]);
        for b in lying.rods.iter().filter(|b| Cube::of(b.points.iter().copied()).grown(HALF).meets(&cube)) {
            let Some(pos) = steel.at.get(&b.id) else { continue };
            let grade = super::ifc_bar_list::grade(steel.positions[*pos].steel.as_deref().unwrap_or(""));
            let pts: Vec<P> = b.points.iter().map(|q| f.to(*q).map(mm)).collect();
            // how deep one looks: into the half of what the plane goes along
            let look = b.host.and_then(|h| all.iter().find(|c| c.0.id == h)).filter(|c| ["column", "beam", "member", "grade", "pile"].contains(&c.1)).map_or(if p.kind == Kind::Walls { 2.0 * SEEN } else { SEEN }, |c| { let (a, z) = far(c.0, f.o, f.n); if a < 0.0 && z > 0.0 { z.max(-a).min(HALF) } else { 0.0 } });
            let (near, away) = pts.iter().map(|q| q[2]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, z| (s.0.min(z), s.1.max(z)));
            // a stirrup is seen from its side as a line, and whole where it lies in the plane
            if b.tie() {
                let spread = |i: usize| { let (a, z) = pts.iter().map(|q| q[i]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x))); (a, z) };
                let (x, y) = (spread(0), spread(1));
                let thin = 6.0 * mm(b.d()) + 20.0;
                if (x.1 - x.0).min(y.1 - y.0) < thin && (x.1 - x.0).max(y.1 - y.0) > thin {
                    if near > mm(look) || away < -mm(look) || away - near > 3000.0 {
                        continue;
                    }
                    let (p, q) = if x.1 - x.0 > y.1 - y.0 { let m = (y.0 + y.1) / 2.0; ([x.0, m], [x.1, m]) } else { let m = (x.0 + x.1) / 2.0; ([m, y.0], [m, y.1]) };
                    let Some((p, q)) = super::ifc_drawings::clipped(p, q, &[-mm(w[0]), -mm(w[1]), mm(w[2]), mm(w[3])]) else { continue };
                    if !lines.iter().any(|l| l.tie && !l.dot && (l.points[0][0] - p[0]).abs().max((l.points[0][1] - p[1]).abs()) < 15.0) {
                        lines.push(Line { points: vec![p, q], dot: false, d: mm(b.d()), steel: grade.clone(), tie: true, starter: None, guid: named(b.id) });
                    }
                    continue;
                }
            }
            let new = |points: Vec<P2>, dot: bool, starter: Option<f64>| Line { points, dot, d: mm(b.d()), steel: grade.clone(), tie: b.tie(), starter, guid: named(b.id) };
            // of a bar that is bent the parts that lie here
            let flat: Vec<[P; 2]> = pts.windows(2).map(|q| [q[0], q[1]]).filter(|q| q.iter().all(|x| x[2].abs() < mm(look))).collect();
            for q in &flat {
                let Some((a, z)) = super::ifc_drawings::clipped([q[0][0], q[0][1]], [q[1][0], q[1][1]], &[-mm(w[0]), -mm(w[1]), mm(w[2]), mm(w[3])]) else { continue };
                let long = len([z[0] - a[0], z[1] - a[1], 0.0]);
                if long < 1.0 {
                    continue;
                }
                // the pieces of a bend are short: those are one only where they are the same
                let one = if long < 40.0 { 2.0 } else { 12.0 };
                // a bar that stands out of the foundation or the floor waits for the next one: by how much
                let top = pts.iter().map(|x| x[1]).fold(f64::NEG_INFINITY, f64::max);
                let low = pts.iter().map(|x| x[1]).fold(f64::INFINITY, f64::min);
                let starter = (p.kind != Kind::Walls && !b.tie() && (q[1][0] - q[0][0]).abs() < 0.2 * (q[1][1] - q[0][1]).abs() && low < -20.0 && top > 100.0 && top < 2500.0).then_some(top);
                let near = |x: &Line| !x.dot && x.tie == b.tie() && (x.d - mm(b.d())).abs() < 0.1 && { let (s, t) = (x.points[0], x.points[1]); let e = |p: P2, q: P2| (p[0] - q[0]).abs().max((p[1] - q[1]).abs()) < one; e(s, a) && e(t, z) || e(s, z) && e(t, a) };
                match lines.iter_mut().find(|x| near(x)) {
                    Some(x) => x.starter = x.starter.or(starter),
                    None => lines.push(new(vec![a, z], false, starter)),
                }
            }
            for q in pts.windows(2) {
                let (a, z) = (q[0], q[1]);
                if a[2] * z[2] < 0.0 && (z[2] - a[2]).abs() > 0.5 * len(sub(z, a)) {
                    let t = a[2] / (a[2] - z[2]);
                    let c = [a[0] + (z[0] - a[0]) * t, a[1] + (z[1] - a[1]) * t];
                    if inside(c) && !lines.iter().any(|x| x.dot && (x.points[0][0] - c[0]).abs().max((x.points[0][1] - c[1]).abs()) < 5.0) {
                        lines.push(new(vec![c], true, None));
                    }
                }
            }
        }
        if lines.is_empty() {
            return None;
        }
        let round = |x: f64| ((x + 0.37) / 10.0).round() as i64;
        let mut same: Vec<String> = shapes.iter().map(|s| { let mut c: Vec<(i64, i64)> = s.iter().flatten().map(|q| (round(q[0]), round(q[1]))).collect(); c.sort_unstable(); format!("{c:?}") }).collect();
        same.sort();
        let steel: BTreeSet<String> = lines.iter().map(|l| format!("{:.0}{}", l.d, l.steel)).collect();
        let same = format!("{} {}", same.join(""), steel.into_iter().collect::<Vec<_>>().join(" "));
        lines.sort_by(|a, b| a.dot.cmp(&b.dot).then(a.d.total_cmp(&b.d)).then(a.points[0][1].total_cmp(&b.points[0][1])).then(a.points[0][0].total_cmp(&b.points[0][0])));
        Some((Node { kind: p.kind, count: 1, window: [-mm(w[0]), -mm(w[1]), mm(w[2]), mm(w[3])], shapes, lines }, same))
    }
}

/// Where elements with bars meet.
fn places(all: &[(&Cast, &'static str)], with: &BTreeSet<EntityId>) -> Vec<Place> {
    let mut out = Vec::new();
    let posts: Vec<&(&Cast, &'static str)> = all.iter().filter(|c| ["column", "wall"].contains(&c.1) && with.contains(&c.0.id)).collect();
    let both = |f: Frame| vec![f, Frame { u: mul(f.u, -1.0), n: mul(f.n, -1.0), ..f }];
    for (c, kind) in posts.iter().copied() {
        let Some((along, through)) = ways(c) else { continue };
        let at = middle(c);
        let half = |w: P| { let (a, b) = far(c, at, w); (b - a) / 2.0 };
        // ---- on what it stands
        let feet = all.iter().filter(|f| ["footing", "raft", "grade"].contains(&f.1) && f.0.solid.cube.grown(0.02).meets(&c.solid.cube) && f.0.solid.cube.hi[2] < c.solid.cube.hi[2] - 0.5);
        if let Some((f, _)) = feet.filter(|f| crate::solids::inside([at[0], at[1], f.0.solid.cube.hi[2] - 0.02], &f.0.solid)).max_by(|a, b| a.0.solid.cube.hi[2].total_cmp(&b.0.solid.cube.hi[2])) {
            let top = f.solid.cube.hi[2];
            // across a wall; at a column along the longer side of its footing
            let u = if *kind == "wall" { through } else { ways(f).map_or(along, |w| w.0) };
            let (a, b) = far(f, at, u);
            let side = (-a).max(b).min(WIDE).max(half(u) + 0.3) + 0.08;
            let deep = (top - f.solid.cube.lo[2]).min(1.0) + 0.08;
            out.push(Place { kind: Kind::Base, at: [at[0], at[1], top], frames: both(Frame { o: [at[0], at[1], top], u, v: UP, n: cross(u, UP) }), window: [side, deep, side, OVER] });
        }
        // ---- through which floors it goes, or which one it carries
        let mut floors: Vec<(f64, f64)> = Vec::new();
        for (s, k) in all.iter().filter(|s| ["slab", "roof", "beam", "member"].contains(&s.1) && with.contains(&s.0.id) && s.0.solid.cube.grown(0.02).meets(&c.solid.cube)) {
            let (lo, hi) = (s.solid.cube.lo[2], s.solid.cube.hi[2]);
            // a slope is no floor
            if hi - lo > 1.5 || hi < c.solid.cube.lo[2] + 0.3 || ["slab", "roof"].contains(k) && hi - lo > 0.5 {
                continue;
            }
            match floors.iter_mut().find(|f| (f.1 - hi).abs() < 0.3) {
                Some(f) => (f.0, f.1) = (f.0.min(lo), f.1.max(hi)),
                None => floors.push((lo, hi)),
            }
        }
        for (lo, hi) in floors {
            // along the beam that goes through a column, across a wall
            let beam = all.iter().filter(|b| ["beam", "member"].contains(&b.1) && (b.0.solid.cube.hi[2] - hi).abs() < 0.3 && b.0.solid.cube.grown(0.02).meets(&c.solid.cube)).filter_map(|b| crate::solids::along(&b.0.solid.tris)).find(|w| w[2].abs() < 0.1);
            let u = if *kind == "wall" { through } else { beam.and_then(|w| unit([w[0], w[1], 0.0])).unwrap_or(along) };
            // of a wall where neither an opening nor another wall is
            let o = if *kind == "wall" { solid_part(all, c, along, (lo + hi) / 2.0, lo - 0.2) } else { at };
            let above = all.iter().any(|x| ["column", "wall"].contains(&x.1) && crate::solids::inside([o[0], o[1], hi + 0.3], &x.0.solid));
            let side = half(u) + 0.55;
            out.push(Place { kind: Kind::Floor, at: [o[0], o[1], hi], frames: both(Frame { o: [o[0], o[1], hi], u, v: UP, n: cross(u, UP) }), window: [side, hi - lo + UNDER, side, if above { OVER } else { 0.2 }] });
        }
    }
    // ---- walls that meet
    let walls: Vec<&Cast> = posts.iter().filter(|c| c.1 == "wall").map(|c| c.0).collect();
    let mut seen: Vec<P> = Vec::new();
    for (i, a) in walls.iter().enumerate() {
        for b in &walls[i + 1..] {
            if !a.solid.cube.grown(0.02).meets(&b.solid.cube) {
                continue;
            }
            let (Some((ua, na)), Some((ub, nb))) = (ways(a), ways(b)) else { continue };
            let (lo, hi) = (a.solid.cube.lo[2].max(b.solid.cube.lo[2]), a.solid.cube.hi[2].min(b.solid.cube.hi[2]));
            if hi - lo < 0.5 || dot(ua, ub).abs() > 0.5 {
                continue;
            }
            // where their middle planes cross
            let (ha, hb) = (dot(middle(a), na), dot(middle(b), nb));
            let det = na[0] * nb[1] - na[1] * nb[0];
            let at = [(ha * nb[1] - hb * na[1]) / det, (na[0] * hb - nb[0] * ha) / det, (lo + hi) / 2.0];
            let reach = |c: &Cast, w: P, other: P| { let (p, q) = far(c, at, w); let t = { let (s, e) = if other == na { a.span(na) } else { b.span(nb) }; (e - s) / 2.0 }; p < t + 0.05 && q > -t - 0.05 };
            if !reach(a, ua, nb) || !reach(b, ub, na) || seen.iter().any(|s| len(sub(*s, at)) < 0.3) {
                continue;
            }
            seen.push(at);
            // looked at from above, turned so that corners lie alike; mirrored ones are alike as well
            let v = cross(UP, ua);
            let frames = [(ua, v), (v, mul(ua, -1.0)), (mul(ua, -1.0), mul(v, -1.0)), (mul(v, -1.0), ua)].into_iter().flat_map(|(u, v)| [Frame { o: at, u, v, n: UP }, Frame { o: at, u, v: mul(v, -1.0), n: UP }]).collect();
            out.push(Place { kind: Kind::Walls, at, frames, window: [WIDE; 4] });
        }
    }
    out
}

/// A place along a wall where it is whole, at the floor and under it, and no other one meets it: the nearest to its middle.
fn solid_part(all: &[(&Cast, &'static str)], c: &Cast, along: P, floor: f64, under: f64) -> P {
    let m = middle(c);
    let (a, b) = far(c, m, along);
    let free = |x: f64| {
        let p = add(m, mul(along, x));
        [-0.2, 0.0, 0.2].iter().all(|d| {
            let q = add(p, mul(along, *d));
            crate::solids::inside([q[0], q[1], under], &c.solid) && !all.iter().any(|o| o.1 == "wall" && o.0.id != c.id && [floor, under].iter().any(|z| crate::solids::inside([q[0], q[1], *z], &o.0.solid)))
        })
    };
    let mut tries: Vec<f64> = (1..40).map(|i| a + (b - a) * f64::from(i) / 40.0).collect();
    tries.sort_by(|x, y| x.abs().total_cmp(&y.abs()));
    add(m, mul(along, tries.into_iter().find(|x| free(*x)).unwrap_or(0.0)))
}
