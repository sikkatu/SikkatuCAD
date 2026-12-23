// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Points on the curve of a SPLINE, and of the spline that a HELIX carries.
//!
//! A DXF gives the control points and knots of the curve, sometimes with the points it was drawn through. A DWG keeps
//! only the latter for a curve drawn through points; the curve is then the cubic that AutoCAD puts through them, with
//! the tangents of the file at its ends, or without bending there when the file has none.
use acadrust::entities::Spline;
use acadrust::types::Vector3;

/// Chords for one span of the curve, fewer when it has many spans.
const PER_SPAN: usize = 24;
/// About as many points as one curve gets.
const MAX_POINTS: usize = 2_000;

/// The curve as a chain of points; the points of the file themselves when no curve can be made of them.
pub(crate) fn spline_points(sp: &Spline) -> Vec<Vector3> {
    // a closed curve of a DWG may keep one turn of a periodic net, which the library opens into an ordinary one
    if let Some((net, knots)) = sp.periodic_to_clamped_cubic() {
        if let Some(p) = nurbs(3, &knots, &net, &[]) {
            return p;
        }
    }
    let n = sp.control_points.len();
    if n < 2 {
        return through_points(sp);
    }
    let degree = sp.degree.clamp(1, (n - 1) as i32) as usize;
    nurbs(degree, &sp.knots, &sp.control_points, &sp.weights)
        .or_else(|| nurbs(degree, &Spline::generate_clamped_knots(degree, n), &sp.control_points, &sp.weights))
        .unwrap_or_else(|| sp.control_points.clone())
}

fn chords(spans: usize) -> usize {
    (MAX_POINTS / spans.max(1)).clamp(4, PER_SPAN)
}

/// A NURBS curve by de Boor's algorithm on the homogeneous net. `None` when the knots do not fit the net.
fn nurbs(degree: usize, knots: &[f64], net: &[Vector3], weights: &[f64]) -> Option<Vec<Vector3>> {
    let n = net.len();
    if degree == 0 || n <= degree || knots.len() < n + degree + 1 || knots.windows(2).any(|w| !(w[0] <= w[1])) {
        return None;
    }
    let net: Vec<[f64; 4]> = net
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let w = if weights.len() == n { weights[i] } else { 1.0 };
            [p.x * w, p.y * w, p.z * w, w]
        })
        .collect();
    let spans: Vec<usize> = (degree..n).filter(|&k| knots[k] < knots[k + 1]).collect();
    let (first, per) = (*spans.first()?, chords(spans.len()));
    let mut out = Vec::with_capacity(spans.len() * per + 1);
    for &k in &spans {
        // every span starts where the one before it ended
        for i in usize::from(k != first)..=per {
            let t = knots[k] + (knots[k + 1] - knots[k]) * i as f64 / per as f64;
            out.push(point_at(degree, knots, &net, k, t));
        }
    }
    Some(out)
}

/// The point at `t` of the span `knots[k] ..= knots[k + 1]`, which the net points `k - degree ..= k` shape.
fn point_at(degree: usize, knots: &[f64], net: &[[f64; 4]], k: usize, t: f64) -> Vector3 {
    let mut d: Vec<[f64; 4]> = net[k - degree..=k].to_vec();
    for r in 1..=degree {
        for j in (r..=degree).rev() {
            let i = k - degree + j;
            let len = knots[i + degree + 1 - r] - knots[i];
            let a = if len > 0.0 { (t - knots[i]) / len } else { 0.0 };
            for c in 0..4 {
                d[j][c] = (1.0 - a) * d[j - 1][c] + a * d[j][c];
            }
        }
    }
    let [x, y, z, w] = d[degree];
    let w = if w.abs() < 1e-15 { 1.0 } else { w };
    Vector3::new(x / w, y / w, z / w)
}

/// The curve as degree, knots and net (x, y, z times the weight, and the weight), however the file tells it; `None` when no
/// curve can be made of it. What cuts a spline works on this, and what is drawn is the same curve.
pub(crate) fn net_of(sp: &Spline) -> Option<(usize, Vec<f64>, Vec<[f64; 4]>)> {
    let plain = |net: Vec<Vector3>| net.iter().map(|p| [p.x, p.y, p.z, 1.0]).collect::<Vec<_>>();
    if let Some((net, knots)) = sp.periodic_to_clamped_cubic() {
        return Some((3, knots, plain(net)));
    }
    let n = sp.control_points.len();
    if n >= 2 {
        let degree = sp.degree.clamp(1, (n - 1) as i32) as usize;
        let fits = sp.knots.len() > n + degree && sp.knots.windows(2).all(|w| w[0] <= w[1]);
        let knots = if fits { sp.knots[..n + degree + 1].to_vec() } else { Spline::generate_clamped_knots(degree, n) };
        let weight = |i: usize| if sp.weights.len() == n { sp.weights[i] } else { 1.0 };
        let net = sp.control_points.iter().enumerate().map(|(i, p)| (weight(i), p)).map(|(w, p)| [p.x * w, p.y * w, p.z * w, w]);
        return Some((degree, knots, net.collect()));
    }
    // a cubic between every two of the points: each piece has four points of its own and shares the outer ones
    let (q, h, d) = joints(sp).ok()?;
    let mut knots = vec![0.0; 4];
    let mut net = vec![q[0]];
    let mut t = 0.0;
    for i in 0..h.len() {
        t += h[i];
        knots.extend([t; 3]);
        net.extend([q[i] + d[i] * (h[i] / 3.0), q[i + 1] - d[i + 1] * (h[i] / 3.0), q[i + 1]]);
    }
    knots.push(t);
    Some((3, knots, plain(net)))
}

/// The fit points, the steps of the parameter between them and the derivatives at them: a cubic that is smooth to the second
/// derivative, its parameter runs along the chords (or as `knot_parameterization` says). `Err` has the points when there is
/// no curve to bend.
#[allow(clippy::type_complexity)]
fn joints(sp: &Spline) -> Result<(Vec<Vector3>, Vec<f64>, Vec<Vector3>), Vec<Vector3>> {
    let mut q: Vec<Vector3> = Vec::with_capacity(sp.fit_points.len());
    for p in &sp.fit_points {
        if q.last().is_none_or(|last| (*p - *last).length() > 1e-12) {
            q.push(*p);
        }
    }
    let n = q.len();
    let no_ends = sp.begin_tangent == Vector3::ZERO && sp.end_tangent == Vector3::ZERO;
    if n < 2 || (n == 2 && no_ends) {
        return Err(q);
    }
    let chord: Vec<f64> = q.windows(2).map(|w| (w[1] - w[0]).length()).collect();
    let h: Vec<f64> = chord
        .iter()
        .map(|c| match sp.knot_parameterization {
            1 => c.sqrt(),
            2 => 1.0,
            _ => *c,
        })
        .collect();
    let slope: Vec<Vector3> = (0..n - 1).map(|i| (q[i + 1] - q[i]) * (1.0 / h[i])).collect();
    // the derivatives at the points: one row each of a system with three diagonals
    let speed = chord.iter().sum::<f64>() / h.iter().sum::<f64>();
    let end = |tangent: Vector3, natural: Vector3| {
        if tangent == Vector3::ZERO {
            (2.0, 1.0, natural * 3.0)
        } else {
            (1.0, 0.0, tangent.normalize() * speed)
        }
    };
    let mut rows: Vec<(f64, f64, f64, Vector3)> = Vec::with_capacity(n);
    let (b, c, r) = end(sp.begin_tangent, slope[0]);
    rows.push((0.0, b, c, r));
    for i in 1..n - 1 {
        let r = (slope[i - 1] * h[i] + slope[i] * h[i - 1]) * 3.0;
        rows.push((h[i], 2.0 * (h[i - 1] + h[i]), h[i - 1], r));
    }
    let (b, a, r) = end(sp.end_tangent, slope[n - 2]);
    rows.push((a, b, 0.0, r));
    for i in 1..n {
        let (_, b0, c0, r0) = rows[i - 1];
        let (a, b, c, r) = rows[i];
        let k = a / b0;
        rows[i] = (0.0, b - k * c0, c, r - r0 * k);
    }
    let mut d = vec![Vector3::ZERO; n];
    for i in (0..n).rev() {
        let (_, b, c, r) = rows[i];
        d[i] = if i + 1 < n { (r - d[i + 1] * c) * (1.0 / b) } else { r * (1.0 / b) };
    }
    Ok((q, h, d))
}

fn through_points(sp: &Spline) -> Vec<Vector3> {
    let (q, h, d) = match joints(sp) {
        Ok(x) => x,
        Err(points) => return points,
    };
    let n = q.len();
    let per = chords(n - 1);
    let mut out = Vec::with_capacity((n - 1) * per + 1);
    out.push(q[0]);
    for i in 0..n - 1 {
        for j in 1..=per {
            let t = j as f64 / per as f64;
            let (t2, t3) = (t * t, t * t * t);
            out.push(
                q[i] * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + d[i] * ((t3 - 2.0 * t2 + t) * h[i])
                    + q[i + 1] * (3.0 * t2 - 2.0 * t3)
                    + d[i + 1] * ((t3 - t2) * h[i]),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Vector3 {
        Vector3::new(x, y, 0.0)
    }

    /// What the tools cut is the curve that is drawn: by its net and knots, by an old file without knots, by the points that it
    /// goes through.
    #[test]
    fn the_net_is_the_curve_that_is_drawn() {
        let net = vec![at(0.0, 0.0), at(10.0, 30.0), at(20.0, -30.0), at(35.0, 10.0), at(50.0, 0.0)];
        let mut through = Spline::from_fit_points(net.clone());
        let mut kinds = vec![Spline::from_control_points(3, net.clone()), through.clone()];
        kinds[0].knots.clear();
        through.begin_tangent = at(0.0, 1.0);
        kinds.push(through);
        for sp in kinds {
            let (degree, knots, points) = net_of(&sp).expect("a curve");
            let curve = crate::plane_curves::Nurbs::new(degree as i32, &knots, points).expect("its numbers fit");
            let drawn = spline_points(&sp);
            let curve = crate::plane_curves::Curve::Spline(curve);
            for p in &drawn {
                assert!(curve.nearest([p.x, p.y]).1 < 1e-6, "{p:?}");
            }
            let chain: f64 = drawn.windows(2).map(|w| w[0].distance(&w[1])).sum();
            assert!((curve.length() / chain - 1.0).abs() < 2e-3, "{} {chain}", curve.length());
        }
    }

    /// A quarter of a circle is an exact rational curve: every point must lie on the circle, from the first control
    /// point to the last one.
    #[test]
    fn a_rational_quarter_circle_stays_on_the_circle() {
        let mut sp = Spline::from_control_points(2, vec![at(10.0, 0.0), at(10.0, 10.0), at(0.0, 10.0)]);
        sp.knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        sp.weights = vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0];
        let p = spline_points(&sp);
        assert_eq!((p[0], p[p.len() - 1]), (at(10.0, 0.0), at(0.0, 10.0)));
        for q in &p {
            assert!((q.length() - 10.0).abs() < 1e-9, "{q:?} is off the circle");
        }
    }

    /// Net points shape the curve one after another: with two spans the first one is not drawn by the points of the
    /// second. The curve starts at the first net point and ends at the last.
    #[test]
    fn every_span_is_shaped_by_its_own_net_points() {
        let net = vec![at(0.0, 0.0), at(1.0, 5.0), at(4.0, 5.0), at(6.0, 0.0), at(9.0, -3.0), at(12.0, 0.0)];
        let mut sp = Spline::from_control_points(3, net.clone());
        sp.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 3.0, 3.0, 3.0];
        let p = spline_points(&sp);
        assert_eq!(p.len(), 3 * PER_SPAN + 1);
        assert_eq!((p[0], p[p.len() - 1]), (net[0], net[5]));
        // the start runs towards the second net point
        let d = p[1] - p[0];
        assert!((d.y / d.x - 5.0).abs() < 0.8, "the curve leaves in the direction {d:?}");
        // at the first knot of a cubic with even spans after a clamped start: 1/4 P1 + 7/12 P2 + 1/6 P3
        let k = p[PER_SPAN];
        let want = net[1] * 0.25 + net[2] * (7.0 / 12.0) + net[3] * (1.0 / 6.0);
        assert!((k - want).length() < 1e-9, "{k:?} against {want:?}");
    }

    /// The curve through points goes through each of them, takes the given tangents, and is a straight line for points
    /// on a line.
    #[test]
    fn a_curve_through_points_meets_them_and_its_tangents() {
        let q = vec![at(0.0, 0.0), at(3.0, 4.0), at(9.0, 4.0), at(12.0, -2.0)];
        let mut sp = Spline::from_fit_points(q.clone());
        sp.begin_tangent = at(0.0, 2.0);
        let p = spline_points(&sp);
        for (i, w) in q.iter().enumerate() {
            assert!((p[i * PER_SPAN] - *w).length() < 1e-9, "point {i}");
        }
        let d = p[1] - p[0];
        assert!(d.x.abs() < 0.05 * d.y, "starts along the tangent, not {d:?}");

        let line = Spline::from_fit_points(vec![at(0.0, 0.0), at(1.0, 1.0), at(5.0, 5.0)]);
        for w in spline_points(&line) {
            assert!((w.x - w.y).abs() < 1e-9 && (-1e-9..=5.0 + 1e-9).contains(&w.x), "{w:?}");
        }
    }

    #[test]
    fn numbers_that_make_no_curve_give_the_points_of_the_file() {
        let net = vec![at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0)];
        let mut sp = Spline::from_control_points(3, net.clone());
        sp.knots = vec![f64::NAN; 12];
        assert!(spline_points(&sp).len() > 2, "broken knots are replaced");
        sp.control_points.truncate(1);
        sp.fit_points = vec![at(2.0, 2.0), at(2.0, 2.0)];
        assert_eq!(spline_points(&sp), vec![at(2.0, 2.0)]);
        sp.fit_points.clear();
        assert!(spline_points(&sp).is_empty());
    }
}
