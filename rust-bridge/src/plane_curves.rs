// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Plane curves for the tools that change a drawing (`modify.rs`): where two of them meet, a part of one, the nearest
//! point of one. A segment, an arc, an arc of an ellipse and a spline; a polyline is a list of the first two.
//!
//! A point of a curve is named by a number `t`: 0 is its start, 1 its end. Lines, arcs and an ellipse with a line meet by
//! formula, the other pairs are searched for and then made exact by Newton's method.
use std::f64::consts::{PI, TAU};

pub(crate) type P = [f64; 2];

pub(crate) fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}

pub(crate) fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

pub(crate) fn mul(a: P, k: f64) -> P {
    [a[0] * k, a[1] * k]
}

pub(crate) fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub(crate) fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub(crate) fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}

pub(crate) fn dist(a: P, b: P) -> f64 {
    len(sub(a, b))
}

pub(crate) fn lerp(a: P, b: P, t: f64) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

/// The direction of `a`; zero stays zero.
pub(crate) fn unit(a: P) -> P {
    let l = len(a);
    if l > 0.0 { [a[0] / l, a[1] / l] } else { [0.0, 0.0] }
}

/// A quarter turn to the left.
pub(crate) fn left(a: P) -> P {
    [-a[1], a[0]]
}

pub(crate) fn polar(c: P, r: f64, a: f64) -> P {
    let (s, k) = a.sin_cos();
    [c[0] + r * k, c[1] + r * s]
}

pub(crate) type Bounds = [f64; 4];

pub(crate) const NOWHERE: Bounds = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

pub(crate) fn grow(b: &mut Bounds, p: P) {
    *b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
}

pub(crate) fn touch(a: &Bounds, b: &Bounds, by: f64) -> bool {
    a[0] <= b[2] + by && a[1] <= b[3] + by && a[2] >= b[0] - by && a[3] >= b[1] - by
}

/// A rational spline: `points` are x, y, z times the weight, and the weight.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Nurbs {
    pub degree: usize,
    pub knots: Vec<f64>,
    pub points: Vec<[f64; 4]>,
}

impl Nurbs {
    /// `None` for numbers that make no spline.
    pub(crate) fn new(degree: i32, knots: &[f64], points: Vec<[f64; 4]>) -> Option<Nurbs> {
        let degree = usize::try_from(degree).ok().filter(|d| (1..=11).contains(d))?;
        let fits = points.len() > degree && knots.len() == points.len() + degree + 1 && knots.windows(2).all(|w| w[0] <= w[1]);
        let s = Nurbs { degree, knots: knots.to_vec(), points };
        (fits && s.domain().1 > s.domain().0 && s.points.iter().all(|p| p[3] > 0.0)).then_some(s)
    }

    pub(crate) fn domain(&self) -> (f64, f64) {
        (self.knots[self.degree], self.knots[self.points.len()])
    }

    /// The last knot that is not above `u`, inside the domain.
    fn span(&self, u: f64) -> usize {
        let n = self.points.len();
        let k = self.knots.partition_point(|x| *x <= u);
        let mut k = k.clamp(self.degree + 1, n) - 1;
        while k > self.degree && self.knots[k] >= self.knots[k + 1] {
            k -= 1;
        }
        k
    }

    fn point(&self, u: f64) -> [f64; 4] {
        let (p, k) = (self.degree, self.span(u));
        let mut d: Vec<[f64; 4]> = (0..=p).map(|j| self.points[j + k - p]).collect();
        for r in 1..=p {
            for j in (r..=p).rev() {
                let (a, b) = (self.knots[j + k - p], self.knots[j + 1 + k - r]);
                let w = if b > a { (u - a) / (b - a) } else { 0.0 };
                d[j] = std::array::from_fn(|i| (1.0 - w) * d[j - 1][i] + w * d[j][i]);
            }
        }
        d[p]
    }

    fn at(&self, t: f64) -> P {
        let (a, b) = self.domain();
        let q = self.point(a + (b - a) * t);
        [q[0] / q[3], q[1] / q[3]]
    }

    /// Into how many steps an integral along the curve is cut: the more pieces it has, the more.
    fn steps(&self) -> usize {
        (self.points.len() * 32).clamp(512, 16_384)
    }

    /// The length of a spline that does not lie in one plane.
    pub(crate) fn space_length(&self) -> f64 {
        let (a, b) = self.domain();
        let at = |t: f64| {
            let q = self.point(a + (b - a) * t);
            [q[0] / q[3], q[1] / q[3], q[2] / q[3]]
        };
        let chords = |n: usize| {
            let p: Vec<[f64; 3]> = (0..=n).map(|i| at(i as f64 / n as f64)).collect();
            p.windows(2).map(|w| (0..3).map(|k| (w[1][k] - w[0][k]).powi(2)).sum::<f64>().sqrt()).sum::<f64>()
        };
        // chords are too short by the square of their size: two sizes give the length without it
        let n = self.steps() / 2;
        (4.0 * chords(2 * n) - chords(n)) / 3.0
    }

    /// One more knot at `u`; the curve stays the same.
    fn insert(&mut self, u: f64) {
        let p = self.degree;
        let k = self.knots.partition_point(|x| *x <= u).clamp(p + 1, self.points.len()) - 1;
        let s = self.knots.iter().filter(|x| **x == u).count();
        let old = &self.points;
        let new = (0..=old.len())
            .map(|i| {
                if i + p <= k {
                    old[i]
                } else if i + s > k {
                    old[i - 1]
                } else {
                    let a = (u - self.knots[i]) / (self.knots[i + p] - self.knots[i]);
                    std::array::from_fn(|c| a * old[i][c] + (1.0 - a) * old[i - 1][c])
                }
            })
            .collect();
        self.points = new;
        self.knots.insert(k + 1, u);
    }

    /// From `t0` to `t1`, a spline of its own with its ends clamped.
    fn part(&self, t0: f64, t1: f64) -> Nurbs {
        let (a, b) = self.domain();
        let (u0, u1) = (a + (b - a) * t0, a + (b - a) * t1);
        let mut s = self.clone();
        for u in [u0, u1] {
            for _ in s.knots.iter().filter(|x| **x == u).count()..s.degree {
                s.insert(u);
            }
        }
        let p = s.degree;
        let k0 = s.knots.partition_point(|x| *x <= u0).clamp(p + 1, s.points.len()) - 1;
        let k1 = s.knots.partition_point(|x| *x < u1).max(k0 + 1) - 1;
        let mut knots = vec![u0; p + 1];
        knots.extend_from_slice(&s.knots[k0 + 1..=k1]);
        knots.extend(vec![u1; p + 1]);
        Nurbs { degree: p, knots, points: s.points[k0 - p..=k1].to_vec() }
    }

    fn reversed(&self) -> Nurbs {
        let (a, b) = (self.knots[0], self.knots[self.knots.len() - 1]);
        Nurbs {
            degree: self.degree,
            knots: self.knots.iter().rev().map(|k| a + b - k).collect(),
            points: self.points.iter().rev().copied().collect(),
        }
    }
}

/// The integral of `f` from 0 to 1 by an even number of steps.
fn simpson(n: usize, f: impl Fn(f64) -> f64) -> f64 {
    let at = |i: usize| f(i as f64 / n as f64);
    let inner: f64 = (1..n).map(|i| if i % 2 == 1 { 4.0 * at(i) } else { 2.0 * at(i) }).sum();
    (at(0) + inner + at(n)) / (3.0 * n as f64)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Curve {
    Seg { a: P, b: P },
    /// From the angle `a0` (radians) by `sweep`, counter-clockwise when that is above zero.
    Arc { c: P, r: f64, a0: f64, sweep: f64 },
    /// `c + u cos + v sin`, from `a0` by `sweep`.
    Ell { c: P, u: P, v: P, a0: f64, sweep: f64 },
    Spline(Nurbs),
}

/// The angle `to` seen from `from` in the direction of `sweep`, as a part of the sweep: from 0 up to a full turn. Just before
/// the start it is just below 0.
fn part_of_sweep(from: f64, sweep: f64, to: f64) -> f64 {
    let d = ((to - from) * sweep.signum()).rem_euclid(TAU);
    let t = d / sweep.abs();
    let back = (d - TAU) / sweep.abs();
    if t > 1.0 && -back < t - 1.0 { back } else { t }
}

impl Curve {
    pub(crate) fn full_circle(c: P, r: f64) -> Curve {
        Curve::Arc { c, r, a0: 0.0, sweep: TAU }
    }

    /// The piece of a polyline from `a` to `b` with this bulge.
    pub(crate) fn bulged(a: P, b: P, bulge: f64) -> Curve {
        let d = sub(b, a);
        let chord = len(d);
        if bulge.abs() < 1e-12 || chord == 0.0 {
            return Curve::Seg { a, b };
        }
        let sweep = 4.0 * bulge.atan();
        // the centre is off the middle of the chord by h, to the left for an arc that turns left by less than half a turn
        let h = chord * (1.0 - bulge * bulge) / (4.0 * bulge);
        let c = add(lerp(a, b, 0.5), mul(left(unit(d)), h));
        let from = sub(a, c);
        Curve::Arc { c, r: len(from), a0: from[1].atan2(from[0]), sweep }
    }

    /// The bulge that a polyline writes for this piece.
    pub(crate) fn bulge(&self) -> f64 {
        match self {
            Curve::Arc { sweep, .. } => (sweep / 4.0).tan(),
            _ => 0.0,
        }
    }

    pub(crate) fn at(&self, t: f64) -> P {
        match self {
            Curve::Seg { a, b } if t == 1.0 => *b,
            Curve::Seg { a, b } => lerp(*a, *b, t),
            Curve::Arc { c, r, a0, sweep } => polar(*c, *r, a0 + sweep * t),
            Curve::Ell { c, u, v, a0, sweep } => {
                let (s, k) = (a0 + sweep * t).sin_cos();
                [c[0] + u[0] * k + v[0] * s, c[1] + u[1] * k + v[1] * s]
            }
            Curve::Spline(n) => n.at(t),
        }
    }

    pub(crate) fn start(&self) -> P {
        self.at(0.0)
    }

    pub(crate) fn end(&self) -> P {
        self.at(1.0)
    }

    /// How the point goes when `t` grows.
    fn speed(&self, t: f64) -> P {
        match self {
            Curve::Seg { a, b } => sub(*b, *a),
            Curve::Arc { r, a0, sweep, .. } => {
                let (s, k) = (a0 + sweep * t).sin_cos();
                [-r * s * sweep, r * k * sweep]
            }
            Curve::Ell { u, v, a0, sweep, .. } => {
                let (s, k) = (a0 + sweep * t).sin_cos();
                [(v[0] * k - u[0] * s) * sweep, (v[1] * k - u[1] * s) * sweep]
            }
            Curve::Spline(_) => {
                let (a, b) = ((t - 1e-6).max(0.0), (t + 1e-6).min(1.0));
                mul(sub(self.at(b), self.at(a)), 1.0 / (b - a))
            }
        }
    }

    /// The direction of the curve at `t`, of unit length.
    pub(crate) fn heading(&self, t: f64) -> P {
        unit(self.speed(t))
    }

    pub(crate) fn length(&self) -> f64 {
        match self {
            Curve::Seg { a, b } => dist(*a, *b),
            Curve::Arc { r, sweep, .. } => r * sweep.abs(),
            Curve::Ell { .. } => simpson(256, |t| len(self.speed(t))),
            Curve::Spline(s) => simpson(s.steps(), |t| len(self.speed(t))),
        }
    }

    /// Twice the area between the curve and the point `o`, counter-clockwise above zero.
    pub(crate) fn sector(&self, o: P) -> f64 {
        let chord = |c: P| cross(sub(c, o), sub(self.end(), self.start()));
        match self {
            Curve::Seg { a, b } => cross(sub(*a, o), sub(*b, o)),
            Curve::Arc { c, r, sweep, .. } => r * r * sweep + chord(*c),
            Curve::Ell { c, u, v, sweep, .. } => cross(*u, *v) * sweep + chord(*c),
            Curve::Spline(s) => simpson(s.steps(), |t| cross(sub(self.at(t), o), self.speed(t))),
        }
    }

    pub(crate) fn part(&self, t0: f64, t1: f64) -> Curve {
        match self {
            Curve::Seg { .. } => Curve::Seg { a: self.at(t0), b: self.at(t1) },
            Curve::Arc { c, r, a0, sweep } => Curve::Arc { c: *c, r: *r, a0: a0 + sweep * t0, sweep: sweep * (t1 - t0) },
            Curve::Ell { c, u, v, a0, sweep } => Curve::Ell { c: *c, u: *u, v: *v, a0: a0 + sweep * t0, sweep: sweep * (t1 - t0) },
            Curve::Spline(n) => Curve::Spline(n.part(t0, t1)),
        }
    }

    pub(crate) fn reversed(&self) -> Curve {
        match self {
            Curve::Seg { a, b } => Curve::Seg { a: *b, b: *a },
            Curve::Arc { c, r, a0, sweep } => Curve::Arc { c: *c, r: *r, a0: a0 + sweep, sweep: -sweep },
            Curve::Ell { c, u, v, a0, sweep } => Curve::Ell { c: *c, u: *u, v: *v, a0: a0 + sweep, sweep: -sweep },
            Curve::Spline(n) => Curve::Spline(n.reversed()),
        }
    }

    /// How the curve goes on past its end: a line by `far`, an arc up to where it began; a spline does not.
    pub(crate) fn beyond(&self, far: f64) -> Option<Curve> {
        match self {
            Curve::Seg { a, b } if a != b => Some(Curve::Seg { a: *b, b: add(*b, mul(unit(sub(*b, *a)), far)) }),
            Curve::Arc { c, r, a0, sweep } if sweep.abs() < TAU => {
                Some(Curve::Arc { c: *c, r: *r, a0: a0 + sweep, sweep: sweep.signum() * (TAU - sweep.abs()) })
            }
            Curve::Ell { c, u, v, a0, sweep } if sweep.abs() < TAU => {
                Some(Curve::Ell { c: *c, u: *u, v: *v, a0: a0 + sweep, sweep: sweep.signum() * (TAU - sweep.abs()) })
            }
            _ => None,
        }
    }

    pub(crate) fn bounds(&self) -> Bounds {
        let mut b = NOWHERE;
        match self {
            Curve::Seg { a, b: e } => {
                grow(&mut b, *a);
                grow(&mut b, *e);
            }
            Curve::Arc { c, r, a0, sweep } => {
                grow(&mut b, self.start());
                grow(&mut b, self.end());
                for q in 0..4 {
                    let a = f64::from(q) * PI / 2.0;
                    if (0.0..=1.0).contains(&part_of_sweep(*a0, *sweep, a)) {
                        grow(&mut b, polar(*c, *r, a));
                    }
                }
            }
            Curve::Ell { c, u, v, .. } => {
                let (w, h) = (u[0].hypot(v[0]), u[1].hypot(v[1]));
                b = [c[0] - w, c[1] - h, c[0] + w, c[1] + h];
            }
            // a spline stays inside the hull of its points
            Curve::Spline(n) => n.points.iter().for_each(|p| grow(&mut b, [p[0] / p[3], p[1] / p[3]])),
        }
        b
    }

    /// Points along the curve, the ends included; enough of them for a picture and to start a search from.
    pub(crate) fn flat(&self) -> Vec<P> {
        let n = match self {
            Curve::Seg { .. } => 1,
            Curve::Arc { sweep, .. } | Curve::Ell { sweep, .. } => ((sweep.abs() / TAU * 96.0).ceil() as usize).max(4),
            Curve::Spline(s) => (s.points.len() * 12).clamp(24, 2400),
        };
        (0..=n).map(|i| self.at(i as f64 / n as f64)).collect()
    }

    /// The nearest point: its `t` and how far it is.
    pub(crate) fn nearest(&self, p: P) -> (f64, f64) {
        match self {
            Curve::Seg { a, b } => {
                let d = sub(*b, *a);
                let l2 = dot(d, d);
                let t = if l2 > 0.0 { (dot(sub(p, *a), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
                (t, dist(p, self.at(t)))
            }
            Curve::Arc { c, r, a0, sweep } => {
                let d = sub(p, *c);
                let t = if d == [0.0, 0.0] { 0.0 } else { part_of_sweep(*a0, *sweep, d[1].atan2(d[0])) };
                if (0.0..=1.0).contains(&t) {
                    return (t, (len(d) - r).abs());
                }
                let (s, e) = (dist(p, self.start()), dist(p, self.end()));
                if s <= e { (0.0, s) } else { (1.0, e) }
            }
            _ => {
                let pts = self.flat();
                let n = pts.len() - 1;
                let best = (0..=n).min_by(|i, j| dist(p, pts[*i]).total_cmp(&dist(p, pts[*j]))).unwrap_or(0);
                // the distance has one lowest point between the two neighbours of the best: a search by thirds
                let (mut lo, mut hi) = (best.saturating_sub(1) as f64 / n as f64, (best + 1).min(n) as f64 / n as f64);
                for _ in 0..80 {
                    let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
                    if dist(p, self.at(a)) <= dist(p, self.at(b)) { hi = b } else { lo = a }
                }
                let t = (lo + hi) / 2.0;
                (t, dist(p, self.at(t)))
            }
        }
    }
}

/// `t` inside 0..1; one that is past an end by no more than `by` is that end.
fn within(t: f64, by: f64) -> Option<f64> {
    (t >= -by && t <= 1.0 + by).then(|| t.clamp(0.0, 1.0))
}

/// Where a line through `p` and `q` meets the circle of radius `r` round `c`: as parts of `p`-`q`. A line that passes it by
/// no more than `gap` touches it.
fn line_circle(p: P, q: P, c: P, r: f64, gap: f64) -> Vec<f64> {
    let d = sub(q, p);
    let l = len(d);
    if l == 0.0 {
        return Vec::new();
    }
    let along = dot(sub(c, p), d) / (l * l);
    let off = (cross(d, sub(c, p)) / l).abs();
    if off > r + gap {
        return Vec::new();
    }
    let half = (r * r - off * off).max(0.0).sqrt() / l;
    if half * l <= gap { vec![along] } else { vec![along - half, along + half] }
}

/// Where two curves meet, as `t` of the one and of the other. Ends that miss the other curve by no more than `gap` meet it:
/// files round their numbers.
pub(crate) fn meet(a: &Curve, b: &Curve, gap: f64) -> Vec<(f64, f64)> {
    use Curve::{Arc, Ell, Seg};
    let slack = |c: &Curve| gap / c.length().max(gap);
    let turned = |v: Vec<(f64, f64)>| v.into_iter().map(|(x, y)| (y, x)).collect();
    match (a, b) {
        (Seg { a: p, b: q }, Seg { a: r, b: s }) => {
            let (d, e) = (sub(*q, *p), sub(*s, *r));
            let den = cross(d, e);
            if den.abs() <= 1e-12 * len(d) * len(e) {
                return Vec::new(); // side by side, or a point
            }
            let w = sub(*r, *p);
            // an end that misses at a flat angle misses the crossing by more than the gap across
            let sin = den.abs() / (len(d) * len(e));
            let (t, u) = (within(cross(w, e) / den, slack(a) / sin), within(cross(w, d) / den, slack(b) / sin));
            t.zip(u).into_iter().collect()
        }
        (Seg { a: p, b: q }, Arc { c, r, a0, sweep }) => line_circle(*p, *q, *c, *r, gap)
            .into_iter()
            .filter_map(|t| {
                let d = sub(lerp(*p, *q, t), *c);
                within(t, slack(a)).zip(within(part_of_sweep(*a0, *sweep, d[1].atan2(d[0])), slack(b)))
            })
            .collect(),
        (Seg { a: p, b: q }, Ell { c, u, v, a0, sweep }) => {
            // in the axes of the ellipse it is a circle of radius 1, and the line stays a line
            let den = cross(*u, *v);
            if den == 0.0 {
                return Vec::new();
            }
            let own = |x: P| {
                let d = sub(x, *c);
                [cross(d, *v) / den, cross(*u, d) / den]
            };
            let (x, y) = (own(*p), own(*q));
            line_circle(x, y, [0.0, 0.0], 1.0, gap / len(*u).max(len(*v)))
                .into_iter()
                .filter_map(|t| {
                    let d = lerp(x, y, t);
                    within(t, slack(a)).zip(within(part_of_sweep(*a0, *sweep, d[1].atan2(d[0])), slack(b)))
                })
                .collect()
        }
        (Arc { .. } | Ell { .. }, Seg { .. }) => turned(meet(b, a, gap)),
        (Arc { c: c1, r: r1, a0: a1, sweep: s1 }, Arc { c: c2, r: r2, a0: a2, sweep: s2 }) => {
            let w = sub(*c2, *c1);
            let d = len(w);
            if d <= gap || d > r1 + r2 + gap || d < (r1 - r2).abs() - gap {
                return Vec::new();
            }
            let along = (d * d + r1 * r1 - r2 * r2) / (2.0 * d);
            let half = (r1 * r1 - along * along).max(0.0).sqrt();
            let mid = add(*c1, mul(w, along / d));
            let up = mul(left(w), half / d);
            let points = if half <= gap { vec![mid] } else { vec![add(mid, up), sub(mid, up)] };
            let part = |p: P, c: &P, a0: &f64, s: &f64| {
                let v = sub(p, *c);
                part_of_sweep(*a0, *s, v[1].atan2(v[0]))
            };
            points
                .into_iter()
                .filter_map(|p| within(part(p, c1, a1, s1), slack(a)).zip(within(part(p, c2, a2, s2), slack(b))))
                .collect()
        }
        _ => search(a, b, gap),
    }
}

/// [`meet`] for the pairs that have no formula: the curves are walked in short steps, and where two steps cross the point is
/// made exact.
fn search(a: &Curve, b: &Curve, gap: f64) -> Vec<(f64, f64)> {
    if !touch(&a.bounds(), &b.bounds(), gap) {
        return Vec::new();
    }
    let (x, y) = (a.flat(), b.flat());
    let (n, m) = ((x.len() - 1) as f64, (y.len() - 1) as f64);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (i, s) in x.windows(2).enumerate() {
        let s = Curve::Seg { a: s[0], b: s[1] };
        let box_s = s.bounds();
        for (j, e) in y.windows(2).enumerate() {
            let e = Curve::Seg { a: e[0], b: e[1] };
            // a chord cuts the bend short: it may just miss what the curve meets
            let near = 0.05 * (s.length() + e.length());
            if !touch(&box_s, &e.bounds(), near + gap) {
                continue;
            }
            for (t, u) in meet(&s, &e, near + gap) {
                let start = ((i as f64 + t) / n, (j as f64 + u) / m);
                if let Some(hit) = refine(a, b, start, gap) {
                    let same = |h: &(f64, f64)| dist(a.at(h.0), a.at(hit.0)) <= gap.max(1e-9 * a.length());
                    if !out.iter().any(same) {
                        out.push(hit);
                    }
                }
            }
        }
    }
    out
}

/// Newton's method on `a(t) = b(u)`.
fn refine(a: &Curve, b: &Curve, (mut t, mut u): (f64, f64), gap: f64) -> Option<(f64, f64)> {
    for _ in 0..30 {
        let off = sub(b.at(u.clamp(0.0, 1.0)), a.at(t.clamp(0.0, 1.0)));
        let (d, e) = (a.speed(t.clamp(0.0, 1.0)), b.speed(u.clamp(0.0, 1.0)));
        let den = cross(d, e);
        if den == 0.0 {
            break;
        }
        let (dt, du) = (cross(off, e) / den, cross(off, d) / den);
        (t, u) = ((t + dt).clamp(-0.01, 1.01), (u + du).clamp(-0.01, 1.01));
        if dt.abs() + du.abs() < 1e-14 {
            break;
        }
    }
    let (t, u) = (t.clamp(0.0, 1.0), u.clamp(0.0, 1.0));
    (dist(a.at(t), b.at(u)) <= gap.max(1e-9 * (a.length() + b.length()))).then_some((t, u))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(a: P, b: P) -> Curve {
        Curve::Seg { a, b }
    }

    /// A curve with waves, of degree 3, and one whose weights make a part of a circle of it.
    fn wave() -> Curve {
        let pts = [[0.0, 0.0], [10.0, 40.0], [30.0, -40.0], [50.0, 40.0], [60.0, 0.0], [90.0, 10.0]];
        let points = pts.iter().map(|p| [p[0], p[1], 0.0, 1.0]).collect();
        Curve::Spline(Nurbs::new(3, &[0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 4.0, 4.0, 4.0], points).expect("a spline"))
    }

    fn quarter() -> Curve {
        let w = 0.5f64.sqrt();
        let points = vec![[10.0, 0.0, 0.0, 1.0], [10.0 * w, 10.0 * w, 0.0, w], [0.0, 10.0, 0.0, 1.0]];
        Curve::Spline(Nurbs::new(2, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0], points).expect("a spline"))
    }

    fn all() -> Vec<Curve> {
        vec![
            seg([-20.0, 3.0], [95.0, 9.0]),
            seg([31.0, -50.0], [28.0, 60.0]),
            Curve::Arc { c: [30.0, 0.0], r: 25.0, a0: 0.3, sweep: 5.0 },
            Curve::Arc { c: [50.0, 5.0], r: 22.0, a0: 2.0, sweep: -4.0 },
            Curve::full_circle([10.0, 8.0], 12.0),
            Curve::Ell { c: [40.0, 2.0], u: [38.0, 6.0], v: [-2.0, 12.0], a0: 0.0, sweep: TAU },
            wave(),
            quarter(),
        ]
    }

    #[test]
    fn where_two_curves_meet_both_are() {
        let mut met = 0;
        for (i, a) in all().iter().enumerate() {
            for (j, b) in all().iter().enumerate() {
                if i == j {
                    continue;
                }
                let hits = meet(a, b, 1e-6);
                for (t, u) in &hits {
                    assert!((0.0..=1.0).contains(t) && (0.0..=1.0).contains(u));
                    assert!(dist(a.at(*t), b.at(*u)) < 1e-6, "{i} and {j}: {:?} {:?}", a.at(*t), b.at(*u));
                }
                assert_eq!(hits.len(), meet(b, a, 1e-6).len(), "{i} and {j} the other way round");
                // as many crossings as the curves have when they are walked in small steps
                let walk = |c: &Curve| (0..=2000).map(|k| c.at(f64::from(k) / 2000.0)).collect::<Vec<P>>();
                let (x, y) = (walk(a), walk(b));
                let count = x
                    .windows(2)
                    .map(|s| y.windows(2).filter(|e| crosses(s[0], s[1], e[0], e[1])).count())
                    .sum::<usize>();
                assert_eq!(hits.len(), count, "{i} and {j}");
                met += count;
            }
        }
        assert!(met > 60, "{met}");
    }

    fn crosses(p: P, q: P, r: P, s: P) -> bool {
        let side = |a: P, b: P, c: P| cross(sub(b, a), sub(c, a)) > 0.0;
        side(p, q, r) != side(p, q, s) && side(r, s, p) != side(r, s, q)
    }

    #[test]
    fn a_part_of_a_curve_lies_on_it() {
        for (i, c) in all().iter().enumerate() {
            let p = c.part(0.2, 0.7);
            for k in 0..=20 {
                let t = f64::from(k) / 20.0;
                assert!(c.nearest(p.at(t)).1 < 1e-6, "{i}: {:?} is {} off", p.at(t), c.nearest(p.at(t)).1);
                assert!(dist(c.reversed().at(t), c.at(1.0 - t)) < 1e-9, "{i} turned round");
            }
            assert!(dist(p.start(), c.at(0.2)) < 1e-9 && dist(p.end(), c.at(0.7)) < 1e-9, "{i}: its ends");
            let whole = c.part(0.0, 0.4).length() + c.part(0.4, 1.0).length();
            assert!((whole - c.length()).abs() < 1e-3 * c.length(), "{i}: {whole} and {}", c.length());
            let mut b = c.bounds();
            b = [b[0] - 1e-9, b[1] - 1e-9, b[2] + 1e-9, b[3] + 1e-9];
            for q in c.flat() {
                assert!(q[0] >= b[0] && q[1] >= b[1] && q[0] <= b[2] && q[1] <= b[3], "{i}: {q:?} in {b:?}");
            }
        }
        // the weights of the last one make a true circle of it
        assert!((quarter().length() - 5.0 * PI).abs() < 1e-6);
        assert!((quarter().sector([0.0, 0.0]) - 50.0 * PI).abs() < 1e-3);
    }

    #[test]
    fn a_bulge_goes_there_and_back() {
        for b in [0.1, 1.0, -0.4142, 3.0, -7.0] {
            let c = Curve::bulged([3.0, 4.0], [10.0, -2.0], b);
            assert!(dist(c.start(), [3.0, 4.0]) < 1e-9 && dist(c.end(), [10.0, -2.0]) < 1e-9, "{b}");
            assert!((c.bulge() - b).abs() < 1e-9, "{b}: {}", c.bulge());
            // a bulge is the height of the bend over half the chord, to the right of the way from a to b
            let top = c.at(0.5);
            let d = unit([7.0, -6.0]);
            assert!((cross(d, sub([3.0, 4.0], top)) / (85f64.sqrt() / 2.0) - b).abs() < 1e-9, "{b}");
        }
    }

    #[test]
    fn numbers_that_were_rounded_still_meet() {
        // a line that ends a hundredth of a millimetre short of the wall
        assert_eq!(meet(&seg([0.0, 0.0], [99.99, 0.0]), &seg([100.0, -50.0], [100.0, 50.0]), 0.02), [(1.0, 0.5)]);
        assert!(meet(&seg([0.0, 0.0], [99.9, 0.0]), &seg([100.0, -50.0], [100.0, 50.0]), 0.02).is_empty());
        // a line that touches a circle has one point with it
        assert_eq!(meet(&seg([-10.0, 5.0000001], [10.0, 5.0000001]), &Curve::full_circle([0.0, 0.0], 5.0), 1e-4).len(), 1);
    }
}
