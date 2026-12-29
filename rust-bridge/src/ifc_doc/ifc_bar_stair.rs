// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Where the bars of a straight flight of stairs go, with the landings that are poured with it. Nothing is written here.
//!
//! The section of the body along the flight is read, whoever drew it: its lower edge, straight part by straight part, and how thick
//! the plate is under the inner corners of the steps. The lower bars follow the lower edge, the upper ones the line under the steps.
//! Where the pulled side turns inwards (under the upper landing, over the lower one) a bar that is bent with it would tear the
//! concrete off when it is pulled straight. There the bar of each part goes on past the corner, across the other one, to the far
//! face, and along it as far as it takes to hold.
use super::ifc_bar_lay::{no, spread, Cage, Net, Yard};
use super::ifc_bar_region::{Frame, P2};
use crate::solids::{add, mul, P};

/// A part of the lower edge: from where to where, its way, and how thick the plate is over it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Part {
    pub a: P2,
    pub b: P2,
    pub way: P2,
    pub thick: f64,
}

impl Part {
    pub fn long(&self) -> f64 {
        far(self.a, self.b)
    }

    pub fn slopes(&self) -> bool {
        self.way[1].abs() > 0.2
    }

    /// The line `off` over the lower edge.
    fn over(&self, off: f64) -> (P2, P2) {
        ([self.a[0] - self.way[1] * off, self.a[1] + self.way[0] * off], self.way)
    }
}

/// The section of a flight along its way: how far along, how high; its outline goes round against the clock.
#[derive(Clone, Debug)]
pub(super) struct Shape {
    pub frame: Frame,
    pub outline: Vec<P2>,
    pub parts: Vec<Part>,
    pub wide: [f64; 2],
    /// It is a flight of a stair that turns: a landing at its end belongs to the next one too.
    pub turned: bool,
}

pub(super) enum NoFlight {
    /// Nothing slopes: a landing, a post, a stair whose underside goes in steps.
    Level,
    /// The plate is thinner than bars can lie in.
    Thin,
}

fn far(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt()
}

fn go(p: P2, w: P2, s: f64) -> P2 {
    [p[0] + w[0] * s, p[1] + w[1] * s]
}

fn turn(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// How far a point is from an outline, and whether it is in it.
pub(super) fn room(l: &[P2], p: P2) -> f64 {
    let (mut near, mut within) = (f64::INFINITY, false);
    for i in 0..l.len() {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-18)).clamp(0.0, 1.0);
        near = near.min(far(p, go(a, d, t)));
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            within = !within;
        }
    }
    if within { near } else { -near }
}

impl Shape {
    /// The parts of the lower edge that hang together with the longest one that slopes.
    pub fn read(frame: Frame, mut outline: Vec<P2>, wide: [f64; 2]) -> Result<Shape, NoFlight> {
        let area: f64 = (0..outline.len()).map(|i| turn(outline[i], outline[(i + 1) % outline.len()])).sum();
        if area < 0.0 {
            outline.reverse();
        }
        let n = outline.len();
        let part = |i: usize| -> Option<Part> {
            let (a, b) = (outline[i % n], outline[(i + 1) % n]);
            let l = far(a, b);
            // the concrete is on the left of an edge: what goes on along the way has it above
            (l > 0.02 && b[0] - a[0] > 0.45 * l).then(|| Part { a, b, way: [(b[0] - a[0]) / l, (b[1] - a[1]) / l], thick: 0.0 })
        };
        let first = (0..n).filter(|i| part(*i).is_some_and(|p| p.slopes() && p.long() > 0.6)).max_by(|a, b| { let l = |i: usize| part(i).map_or(0.0, |p| p.long()); l(*a).total_cmp(&l(*b)).then(b.cmp(a)) }).ok_or(NoFlight::Level)?;
        let mut parts = vec![part(first).ok_or(NoFlight::Level)?];
        let (mut i, mut k) = (first, 0);
        while let (Some(p), true) = (part(i + n - 1), k < n) {
            parts.insert(0, p);
            i = (i + n - 1) % n;
            k += 1;
        }
        let (mut i, mut k) = (first, 0);
        while let (Some(p), true) = (part(i + 1), k < n) {
            parts.push(p);
            i += 1;
            k += 1;
        }
        for p in &mut parts {
            let (l, up) = (p.long(), [-p.way[1], p.way[0]]);
            let of = |q: P2| ((q[0] - p.a[0]) * p.way[0] + (q[1] - p.a[1]) * p.way[1], (q[0] - p.a[0]) * up[0] + (q[1] - p.a[1]) * up[1]);
            // at the inner corners of the steps, and where a face over it runs level
            let corners = outline.iter().map(|q| of(*q)).filter(|(s, h)| *h > 0.03 && *s > -1e-3 && *s < l + 1e-3).map(|x| x.1);
            let faces = (1..20).filter_map(|k| {
                let s = l * f64::from(k) / 20.0;
                (0..n).filter_map(|i| {
                    let (a, b) = (of(outline[i]), of(outline[(i + 1) % n]));
                    ((a.0 > s) != (b.0 > s)).then(|| a.1 + (s - a.0) / (b.0 - a.0) * (b.1 - a.1)).filter(|h| *h > 0.03)
                }).min_by(f64::total_cmp)
            });
            p.thick = corners.chain(faces).fold(f64::INFINITY, f64::min);
            if !(0.06..2.0).contains(&p.thick) {
                return Err(NoFlight::Thin);
            }
        }
        Ok(Shape { frame, outline, parts, wide, turned: false })
    }

    /// The way of a bar laid flat with the plate: how far along the lower edge each of its points lies, and how high over the middle
    /// of the plate where that is thinnest; from the nearer face it is as far as it was. It gets a point where it goes from part to part.
    pub fn unrolled(&self, way: &[P2]) -> Vec<P2> {
        let (last, half) = (self.parts.len() - 1, self.sizes()[0] / 2.0);
        let ends: Vec<f64> = self.parts[..last].iter().map(|p| p.b[0]).collect();
        let at = |p: P2, i: usize| -> P2 {
            let q = &self.parts[i];
            let (d, before) = ([p[0] - q.a[0], p[1] - q.a[1]], self.parts[..i].iter().map(Part::long).sum::<f64>());
            let up = turn(q.way, d);
            [before + d[0] * q.way[0] + d[1] * q.way[1], if up < q.thick / 2.0 { up - half } else { half - q.thick + up }]
        };
        let part = |x: f64| ends.iter().position(|e| x < *e).unwrap_or(last);
        let mut out = Vec::new();
        for w in way.windows(2) {
            let (a, b) = (w[0], w[1]);
            let mut cuts: Vec<f64> = ends.iter().filter(|e| (a[0] - **e) * (b[0] - **e) < 0.0).map(|e| (e - a[0]) / (b[0] - a[0])).collect();
            cuts.sort_by(f64::total_cmp);
            let go = |t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            for s in std::iter::once(0.0).chain(cuts.iter().copied()).zip(cuts.iter().copied().chain([1.0])) {
                let i = part(go((s.0 + s.1) / 2.0)[0]);
                out.extend([at(go(s.0), i), at(go(s.1), i)]);
            }
        }
        out
    }

    /// The least thickness of the plate, and how long it is on the plan.
    pub fn sizes(&self) -> [f64; 2] {
        let ends = self.outline.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |s, p| [s[0].min(p[0]), s[1].max(p[0])]);
        [self.parts.iter().map(|p| p.thick).fold(f64::INFINITY, f64::min), ends[1] - ends[0]]
    }

    fn point(&self, p: P2, across: f64) -> P {
        self.frame.from([p[0], p[1], across])
    }
}

/// The nets of a flight.
pub(super) struct Flight<'a> {
    pub shape: &'a Shape,
    pub lower: Net,
    pub upper: Option<Net>,
    /// Across the flight, on both nets.
    pub cross: Net,
    /// The concrete under the bars, over them and at their ends.
    pub under: f64,
    pub over: f64,
    pub side: f64,
    /// How far the upper bars go from each end, as a share of its length on the plan.
    pub ends: f64,
    pub anchor: &'a dyn Fn(f64) -> f64,
    pub lap: &'a dyn Fn(f64) -> f64,
    pub stock: f64,
    /// How far from a point, along a way, the concrete goes that the flight is tied into.
    pub beyond: &'a dyn Fn(P, P) -> f64,
    /// The same of the stair itself: a landing goes on beside the flight.
    pub beside: &'a dyn Fn(P, P) -> f64,
    /// How much further from the lower and the upper face the bars of each part lie: over those of the other flight in a landing
    /// that the two have in common.
    pub lift: Vec<[f64; 2]>,
}

impl Flight<'_> {
    fn off(&self, part: &Part, upper: bool, from: f64) -> f64 {
        if upper { part.thick - self.over - from } else { self.under + from }
    }

    /// How far a bar goes on from `p` inside the flight with the concrete round it that it needs.
    fn free(&self, p: P2, way: P2, d: f64, side: f64) -> f64 {
        let (step, need) = (0.005, side + d / 2.0 - 5e-4);
        let mut s = 0.0;
        while s < 30.0 && room(&self.shape.outline, go(p, way, s + step)) >= need {
            s += step;
        }
        // to a tenth of a millimetre: a bar that lies along the far face touches none of those that cross it there
        let mut half = step / 2.0;
        while half > 5e-5 {
            if room(&self.shape.outline, go(p, way, s + half)) >= need {
                s += half;
            }
            half /= 2.0;
        }
        s
    }

    /// Past the corner: straight to the far face, and along it as long as it takes to hold. `lift`: how much further from that face the
    /// bars of the part lie that it goes into.
    fn across(&self, p: P2, way: P2, next: P2, d: f64, lift: f64) -> Vec<P2> {
        let hold = (((self.anchor)(d)) * 100.0 - 1e-6).ceil() / 100.0;
        let clear = self.side.min(self.under).min(self.over) + lift;
        let straight = self.free(p, way, d, clear);
        if straight >= hold {
            return vec![go(p, way, hold)];
        }
        let at = go(p, way, straight);
        let leg = (hold - straight).max(10.0 * d).max(0.1);
        let leg = leg.min(self.free(at, next, d, clear));
        if leg < 0.05 { vec![at] } else { vec![at, go(at, next, leg)] }
    }

    /// The end of a bar at the end of the flight: in what it is tied into, straight on or level where that goes further, or short of
    /// its own face.
    fn end(&self, p: P2, way: P2, d: f64, across: f64) -> Vec<P2> {
        let own = self.free(p, way, d, 0.0);
        let face = go(p, way, own + d / 2.0);
        let world = |w: P2| add(mul(self.shape.frame.u, w[0]), mul(self.shape.frame.v, w[1]));
        // with concrete over it and under it
        let need = d / 2.0 + 0.02;
        let more = |w: P2| [-need, 0.0, need].iter().map(|x| (self.beyond)(self.shape.point(go(face, [-w[1], w[0]], *x), across), world(w))).fold(f64::INFINITY, f64::min) - 0.03;
        let hold = (((self.anchor)(d)) * 100.0 - 1e-6).ceil() / 100.0;
        let level = [way[0].signum(), 0.0];
        let (on, aside) = (more(way), if way[1].abs() > 0.05 { more(level) } else { 0.0 });
        if on >= hold - 1e-9 || on > 0.07 && on >= aside {
            return vec![go(face, way, hold.min(on))];
        }
        if aside > 0.07 {
            return vec![face, go(face, level, hold.min(aside))];
        }
        vec![go(p, way, self.free(p, way, d, self.side - d / 2.0))]
    }

    /// The parts that the bars of a face follow, and the number of the first of them. The foot of a flight is no landing: upper bars go
    /// straight on into it.
    fn followed(&self, upper: bool) -> (usize, &[Part]) {
        let parts = &self.shape.parts;
        let foot = |p: &Part| upper && !p.slopes() && p.long() < 0.6;
        let (from, to) = (usize::from(foot(&parts[0])), parts.len() - usize::from(parts.len() > 1 && foot(&parts[parts.len() - 1])));
        if from < to { (from, &parts[from..to]) } else { (0, parts) }
    }

    /// The line of each part that it follows, `deeper` than the bars have to lie.
    fn lines(&self, upper: bool, deeper: f64) -> Vec<(P2, P2)> {
        let (from, parts) = self.followed(upper);
        parts.iter().enumerate().map(|(i, p)| p.over(self.off(p, upper, deeper + self.lift.get(from + i).map_or(0.0, |l| l[usize::from(upper)])))).collect()
    }

    /// Where the upper bars end that go from each end: a share of the length, in a stair that turns past the landing they begin in.
    fn reach(&self) -> [f64; 2] {
        let s = self.shape;
        let start = s.outline.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
        let long = s.sizes()[1];
        let landing = |p: &Part| if s.turned && !p.slopes() && p.long() > 0.6 { p.b[0] - p.a[0] } else { 0.0 };
        let (head, tail) = (landing(&s.parts[0]), if s.parts.len() > 1 { landing(&s.parts[s.parts.len() - 1]) } else { 0.0 });
        let share = self.ends * (long - head - tail);
        [start + head + share, start + long - tail - share]
    }

    /// The ways of the bars of one face, each from one end or crossing to the next.
    fn ways(&self, upper: bool, d: f64, across: f64, deeper: f64) -> Vec<Vec<P2>> {
        let (from, parts) = self.followed(upper);
        // the far face for the lower bars is the upper one
        let far_lift = |i: usize| self.lift.get(from + i).map_or(0.0, |l| l[usize::from(!upper)]);
        let lines = self.lines(upper, deeper + d / 2.0);
        let middle = |i: usize| go(lines[i].0, lines[i].1, parts[i].long() / 2.0);
        let mut out = Vec::new();
        let mut now = self.end(middle(0), [-lines[0].1[0], -lines[0].1[1]], d, across);
        now.reverse();
        for i in 0..parts.len() - 1 {
            let ((p, a), (q, b)) = (lines[i], lines[i + 1]);
            let bend = turn(a, b);
            if bend.abs() < 0.02 {
                continue;
            }
            let corner = go(p, a, turn([q[0] - p[0], q[1] - p[1]], b) / bend);
            if (bend < 0.0) != upper {
                now.extend(self.across(corner, a, b, d, far_lift(i + 1)));
                out.push(std::mem::take(&mut now));
                now = self.across(corner, [-b[0], -b[1]], [-a[0], -a[1]], d, far_lift(i));
                now.reverse();
            } else {
                now.push(corner);
            }
        }
        let last = parts.len() - 1;
        now.extend(self.end(middle(last), lines[last].1, d, across));
        out.push(now);
        out
    }

    /// What of a way lies between two places along the plan.
    fn within(way: &[P2], from: f64, to: f64) -> Option<Vec<P2>> {
        let mut out: Vec<P2> = Vec::new();
        for w in way.windows(2) {
            let (a, b) = (w[0], w[1]);
            let run = b[0] - a[0];
            if run.abs() < 1e-9 {
                if a[0] >= from && a[0] <= to {
                    if out.is_empty() { out.push(a) }
                    out.push(b);
                }
                continue;
            }
            let (s, t) = (((from - a[0]) / run), ((to - a[0]) / run));
            let (s, t) = (s.min(t).max(0.0), s.max(t).min(1.0));
            if t - s < 1e-6 {
                continue;
            }
            let at = |x: f64| [a[0] + run * x, a[1] + (b[1] - a[1]) * x];
            if out.is_empty() { out.push(at(s)) }
            out.push(at(t));
        }
        let long: f64 = out.windows(2).map(|w| far(w[0], w[1])).sum();
        (long > 0.3).then_some(out)
    }

    /// A way in pieces that the shops have.
    fn pieces(&self, way: Vec<P2>, d: f64) -> Vec<Vec<P2>> {
        let long: f64 = way.windows(2).map(|w| far(w[0], w[1])).sum();
        let lap = (((self.lap)(d)) * 100.0 - 1e-6).ceil() / 100.0;
        let cut = super::ifc_bar_lay::pieces(0.0, long, self.stock, lap, false);
        if cut.len() < 2 {
            return vec![way];
        }
        let at = |s: f64| {
            let mut left = s;
            for w in way.windows(2) {
                let l = far(w[0], w[1]);
                if left <= l {
                    return go(w[0], [(w[1][0] - w[0][0]) / l, (w[1][1] - w[0][1]) / l], left);
                }
                left -= l;
            }
            way[way.len() - 1]
        };
        cut.into_iter().map(|[a, b]| {
            let mut out = vec![at(a)];
            let mut s = 0.0;
            for w in way.windows(2) {
                s += far(w[0], w[1]);
                if s > a + 1e-6 && s < b - 1e-6 { out.push(w[1]) }
            }
            out.push(at(b));
            out
        }).collect()
    }

    /// The bars along the flight. How much further from its face each net lies than it has to.
    pub fn lay_along(&self, yard: &mut Yard, cage: &mut Cage) -> [f64; 2] {
        let s = self.shape;
        let [to, from] = self.reach();
        let mut deep = [0.0; 2];
        for (upper, net) in [(false, Some(self.lower)), (true, self.upper)] {
            let Some(net) = net else { continue };
            let zones: Vec<[f64; 2]> = if !upper || self.ends >= 0.5 { vec![[f64::NEG_INFINITY, f64::INFINITY]] } else { vec![[f64::NEG_INFINITY, to], [from, f64::INFINITY]] };
            let kind = if upper { no::STAIR_UPPER } else { no::BARS };
            let off = self.side + net.d / 2.0;
            let all = |deeper: f64| -> Vec<(f64, Vec<P2>)> {
                let mut out = Vec::new();
                for at in spread(s.wide[0] + off, s.wide[1] - off, net.step) {
                    for way in self.ways(upper, net.d, at, deeper) {
                        for z in &zones {
                            let Some(way) = (if z[0].is_finite() || z[1].is_finite() { Self::within(&way, z[0], z[1]) } else { Some(way.clone()) }) else { continue };
                            out.extend(self.pieces(way, net.d).into_iter().enumerate().map(|(k, piece)| (at + if k % 2 == 0 { 0.0 } else { net.d }, piece)));
                        }
                    }
                }
                out
            };
            let place = |across: f64, piece: &[P2], by: f64| -> Option<Vec<P>> {
                let x = across + by;
                (x > s.wide[0] + off - 1e-6 && x < s.wide[1] - off + 1e-6).then(|| piece.iter().map(|p| s.point(*p, x)).collect())
            };
            // where the bars of a floor lie at their height, they go under them, all of the net alike
            let stuck = |deeper: f64, most: f64| all(deeper).iter().filter(|(across, piece)| !cage.finds(yard, net.d, false, most, |by| place(*across, piece, by))).count();
            // and further aside only where that does not do: three bars come together in a corner, both of the lower face and an
            // upper one that goes on through it
            let aside = [4.0, 3.0].map(|k| (net.step / k).min(0.05));
            let tries = aside.into_iter().flat_map(|most| [0.0, 0.005, 0.01, 0.015, 0.02, 0.025].map(|deeper| (most, deeper)));
            let mut best = (usize::MAX, aside[0], 0.0);
            for (most, deeper) in tries {
                let n = stuck(deeper, most);
                if n < best.0 {
                    best = (n, most, deeper);
                }
                if n == 0 {
                    break;
                }
            }
            let (_, most, deeper) = best;
            deep[usize::from(upper)] = deeper;
            for (across, piece) in all(deeper) {
                cage.settle(yard, kind, net.d, false, most, |by| place(across, &piece, by));
            }
        }
        deep
    }

    /// The bars across, on the inner side of both nets, once those along every flight lie.
    pub fn lay_across(&self, deep: [f64; 2], yard: &mut Yard, cage: &mut Cage) {
        let s = self.shape;
        let [to, from] = self.reach();
        let ends = [to, from];
        let d = self.cross.d;
        let mut there: Vec<P2> = Vec::new();
        for (upper, net) in [(false, Some(self.lower)), (true, self.upper)] {
            let Some(net) = net else { continue };
            let parts = self.followed(upper).1;
            // in a landing the ends of the bars of the other face lie beside those of this one
            let thick = if s.turned { net.d.max(self.lower.d).max(self.upper.map_or(0.0, |n| n.d)) } else { net.d };
            let lines = self.lines(upper, deep[usize::from(upper)] + thick + d / 2.0);
            for (i, part) in parts.iter().enumerate() {
                let (p, way) = lines[i];
                let m = go(p, way, part.long() / 2.0);
                let corner = |o: (P2, P2)| { let b = turn(way, o.1); (b.abs() > 0.02).then(|| turn([o.0[0] - p[0], o.0[1] - p[1]], o.1) / b) };
                let from = i.checked_sub(1).and_then(|j| corner(lines[j])).unwrap_or_else(|| part.long() / 2.0 - self.free(m, [-way[0], -way[1]], d, self.side));
                let to = lines.get(i + 1).and_then(|o| corner(*o)).unwrap_or_else(|| part.long() / 2.0 + self.free(m, way, d, self.side));
                let clear = net.d / 2.0 + d;
                for x in spread(from + clear, to - clear, self.cross.step) {
                    let u = go(p, way, x)[0];
                    if upper && self.ends < 0.5 && u > ends[0] && u < ends[1] {
                        continue;
                    }
                    // in a foot and in a corner two parts and both nets come together: one bar is enough there
                    let apart = |q: P2| there.iter().all(|o| far(*o, q) > d + 0.027);
                    if !apart(go(p, way, x)) {
                        continue;
                    }
                    let mut wide = s.wide;
                    if s.turned {
                        // through all of a landing, and not where the bars of the other flight do the same
                        let q = go(p, way, x);
                        if cage.has_beside(s.point(q, (wide[0] + wide[1]) / 2.0), s.frame.n, 0.75 * self.cross.step, 0.06) {
                            continue;
                        }
                        // with concrete before and behind it: at the edge of the landing there is none between the flights
                        let far = |at: f64, n: P| [-self.side - d / 2.0, 0.0, self.side + d / 2.0].iter().map(|o| (self.beside)(s.point([q[0] + o, q[1]], at), n)).fold(f64::INFINITY, f64::min) - 0.01;
                        let more = [far(wide[0] + 0.01, mul(s.frame.n, -1.0)), far(wide[1] - 0.01, s.frame.n)];
                        if !part.slopes() && wide[1] - wide[0] + more[0].max(0.0) + more[1].max(0.0) < self.stock {
                            wide = [wide[0] - if more[0] > 0.05 { more[0] } else { 0.0 }, wide[1] + if more[1] > 0.05 { more[1] } else { 0.0 }];
                        }
                    }
                    there.push(go(p, way, x));
                    cage.settle(yard, no::STAIR_CROSS, d, false, 0.05, |by| {
                        let q = go(p, way, x + by);
                        (room(&s.outline, q) > d / 2.0 + 0.01).then(|| vec![s.point(q, wide[0] + self.side), s.point(q, wide[1] - self.side)])
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lower landing of 1 m, four steps of 300 by 150, an upper landing of 1 m; the plate is 150 mm thick.
    fn flight() -> Shape {
        let (r, g) = (0.15, 0.3);
        let mut top: Vec<P2> = vec![[0.0, 0.0], [1.0, 0.0]];
        for k in 0..4 {
            let (x, z) = (1.0 + f64::from(k) * g, f64::from(k) * r);
            top.push([x, z + r]);
            top.push([x + g, z + r]);
        }
        let last = top.len() - 1;
        top[last][0] += 1.0;
        // under the inner corners, square to the slope
        let l = f64::sqrt(g * g + r * r);
        let down = 0.15 * l / g;
        let line = |x: f64| (x - 1.0) * r / g - down;
        let low = 1.0 + (down - 0.15) * g / r;
        let high = 1.0 + (0.6 - 0.15 + down) * g / r;
        assert!((line(low) + 0.15).abs() < 1e-9 && (line(high) - 0.45).abs() < 1e-9);
        let mut out = top;
        out.extend([[3.2, 0.45], [high, 0.45], [low, -0.15], [0.0, -0.15]]);
        let frame = Frame { o: [0.0; 3], u: [1.0, 0.0, 0.0], v: [0.0, 0.0, 1.0], n: [0.0, -1.0, 0.0] };
        Shape::read(frame, out, [0.0, 1.2]).ok().unwrap()
    }

    #[test]
    fn the_section_is_read_part_by_part() {
        let s = flight();
        assert_eq!(s.parts.len(), 3);
        assert!(s.parts.iter().all(|p| (p.thick - 0.15).abs() < 1e-6), "{:?}", s.parts);
        assert!(s.parts[1].slopes() && !s.parts[0].slopes() && !s.parts[2].slopes());
        let slab = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 0.2], [0.0, 0.2]];
        assert!(matches!(Shape::read(s.frame, slab, [0.0, 1.0]), Err(NoFlight::Level)));
    }

    #[test]
    fn bars_cross_where_the_pulled_side_turns_inwards() {
        let s = flight();
        let (anchor, lap, beyond) = (|_: f64| 0.4, |_: f64| 0.5, |_: P, _: P| 0.0);
        let net = Net { d: 0.01, step: 0.2 };
        let f = Flight { shape: &s, lower: net, upper: Some(net), cross: Net { d: 0.008, step: 0.2 }, under: 0.025, over: 0.025, side: 0.025, ends: 0.25, anchor: &anchor, lap: &lap, stock: 11.7, beyond: &beyond, beside: &beyond, lift: vec![[0.0; 2]; 3] };
        // laid flat, a line under the steps keeps its distance from the lower face in every part, and has a point at each corner
        let line: Vec<P2> = s.parts.iter().map(|p| p.over(0.03).0).chain([[3.2, 0.48]]).collect();
        let flat = s.unrolled(&line);
        assert!(flat.len() >= 6 && flat.iter().all(|p| (p[1] + 0.075 - 0.03).abs() < 0.02), "{flat:?}");
        // below: bent with the corner over the lower landing, across under the upper one
        let low = f.ways(false, 0.01, 0.6, 0.0);
        assert_eq!(low.len(), 2);
        assert!((low[0][0][0] - 0.025).abs() < 0.007 && low[0].len() >= 3);
        // above it is the other way round
        let up = f.ways(true, 0.01, 0.6, 0.0);
        assert_eq!(up.len(), 2);
        for w in low.iter().chain(&up) {
            for p in w.iter().skip(1).take(w.len() - 2) {
                assert!(room(&s.outline, *p) > 0.02, "{p:?} of {w:?}");
            }
            // what goes on past the corner is as long as the bar needs to hold
            assert!(w.windows(2).map(|q| far(q[0], q[1])).sum::<f64>() > 1.0);
        }
    }
}
