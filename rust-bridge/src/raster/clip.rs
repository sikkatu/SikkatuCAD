// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Clipping: the section plane of spec 7.3 (`section`) and the near plane.
//!
//! The "cap" of a section (the cut face painted in one colour) is not
//! computed as geometry: after the half-space is cut away, the nearest
//! surface seen through the opening is the *back* face of a closed solid, and
//! the rasteriser paints exactly those pixels in the cap colour (see
//! `raster::render`). This needs outward winding on closed solids, which
//! `render_scene` establishes once per mesh (signed volume).
use super::camera::V3;

/// Axis-aligned section plane. `keep_below` keeps `p[axis] <= at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub axis: usize,
    pub at: f64,
    pub keep_below: bool,
}

impl Section {
    /// Signed distance of `p` into the kept half-space (>= 0 is kept).
    pub fn depth(&self, p: V3) -> f64 {
        if self.keep_below {
            self.at - p[self.axis]
        } else {
            p[self.axis] - self.at
        }
    }

    /// `true` when the whole box lies in the removed half-space.
    pub fn removes_box(&self, lo: V3, hi: V3) -> bool {
        if self.keep_below {
            lo[self.axis] > self.at
        } else {
            hi[self.axis] < self.at
        }
    }
}

/// Sutherland-Hodgman against one half-space. `dist(p) >= 0` is inside.
/// `out` is cleared first; a triangle gives at most 4 vertices.
pub fn clip_poly(poly: &[V3], dist: impl Fn(V3) -> f64, out: &mut Vec<V3>) {
    out.clear();
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (da, db) = (dist(a), dist(b));
        if da >= 0.0 {
            out.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let t = da / (da - db);
            out.push([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]);
        }
    }
}

/// Clip the segment `a..b` against a half-space; `None` when nothing is left.
pub fn clip_segment(a: V3, b: V3, dist: impl Fn(V3) -> f64) -> Option<(V3, V3)> {
    let (da, db) = (dist(a), dist(b));
    if da < 0.0 && db < 0.0 {
        return None;
    }
    if da >= 0.0 && db >= 0.0 {
        return Some((a, b));
    }
    let t = da / (da - db);
    let m = [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ];
    Some(if da >= 0.0 { (a, m) } else { (m, b) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_triangle_cut_through_the_middle_gives_a_quad() {
        let s = Section { axis: 2, at: 1.0, keep_below: true };
        let tri = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 0.0, 2.0]];
        let mut out = Vec::new();
        clip_poly(&tri, |p| s.depth(p), &mut out);
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|p| p[2] <= 1.0 + 1e-12));
        assert!(out.iter().any(|p| (p[2] - 1.0).abs() < 1e-12));
    }

    #[test]
    fn fully_inside_is_kept_and_fully_outside_vanishes() {
        let s = Section { axis: 0, at: 5.0, keep_below: false };
        let inside = [[6.0, 0.0, 0.0], [7.0, 0.0, 0.0], [6.0, 1.0, 0.0]];
        let outside = [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 1.0, 0.0]];
        let mut out = Vec::new();
        clip_poly(&inside, |p| s.depth(p), &mut out);
        assert_eq!(out.len(), 3);
        clip_poly(&outside, |p| s.depth(p), &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn segments_are_shortened_at_the_plane() {
        let s = Section { axis: 1, at: 1.0, keep_below: true };
        let (a, b) = clip_segment([0.0, 0.0, 0.0], [0.0, 3.0, 0.0], |p| s.depth(p)).unwrap();
        assert_eq!(a, [0.0, 0.0, 0.0]);
        assert!((b[1] - 1.0).abs() < 1e-12);
        assert!(clip_segment([0.0, 2.0, 0.0], [0.0, 3.0, 0.0], |p| s.depth(p)).is_none());
    }

    #[test]
    fn box_test_matches_keep_side() {
        let below = Section { axis: 2, at: 1.2, keep_below: true };
        assert!(below.removes_box([0.0, 0.0, 1.3], [1.0, 1.0, 2.0]));
        assert!(!below.removes_box([0.0, 0.0, 1.0], [1.0, 1.0, 2.0]));
        let above = Section { axis: 2, at: 1.2, keep_below: false };
        assert!(above.removes_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.1]));
    }
}
