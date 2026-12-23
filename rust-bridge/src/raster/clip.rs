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
use super::camera::{dot, V3};

/// A section plane, turned any way: it keeps the half-space `dot(normal, p) <= at` (`normal` of unit length points at
/// what is cut away).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    pub normal: V3,
    pub at: f64,
}

impl Section {
    /// The plane across an axis: `keep_below` keeps `p[axis] <= at`, otherwise `p[axis] >= at` stays.
    pub fn across(axis: usize, at: f64, keep_below: bool) -> Section {
        let mut normal = [0.0; 3];
        normal[axis] = if keep_below { 1.0 } else { -1.0 };
        Section { normal, at: if keep_below { at } else { -at } }
    }

    /// `(axis, at, keep_below)` when the plane is across an axis, as [`Section::across`] takes them.
    pub fn as_axis(&self) -> Option<(usize, f64, bool)> {
        let axis = (0..3).find(|k| self.normal[*k].abs() == 1.0)?;
        let below = self.normal[axis] > 0.0;
        Some((axis, if below { self.at } else { -self.at }, below))
    }

    /// Signed distance of `p` into the kept half-space (>= 0 is kept).
    pub fn depth(&self, p: V3) -> f64 {
        self.at - dot(self.normal, p)
    }

    /// `true` when the whole box lies in the removed half-space.
    pub fn removes_box(&self, lo: V3, hi: V3) -> bool {
        // the corner of the box that lies deepest in the kept half-space
        let deepest = [0, 1, 2].map(|k| if self.normal[k] > 0.0 { lo[k] } else { hi[k] });
        self.depth(deepest) < 0.0
    }
}

/// How the cuts lie to the eye. What is seen in a cut is the inside of a solid behind the plane through which the ray of
/// the eye comes into what is kept; with two planes the one that the ray meets last is that plane.
pub struct Cuts {
    planes: Vec<Section>,
    /// Per plane: its depth at the eye, or for parallel rays how fast they leave it; negative where rays come in.
    towards: Vec<f64>,
}

impl Cuts {
    /// `depth_at_eye` says for a plane how the eye lies to it (see [`Cuts::towards`]).
    pub fn new(planes: &[Section], depth_at_eye: impl Fn(&Section) -> f64) -> Cuts {
        Cuts { planes: planes.to_vec(), towards: planes.iter().map(depth_at_eye).collect() }
    }

    pub fn planes(&self) -> &[Section] {
        &self.planes
    }

    pub fn removes_box(&self, lo: V3, hi: V3) -> bool {
        self.planes.iter().any(|s| s.removes_box(lo, hi))
    }

    /// What is left of a polygon, in `out`.
    pub fn clip(&self, poly: &[V3], out: &mut Vec<V3>) {
        out.clear();
        out.extend_from_slice(poly);
        if self.planes.is_empty() {
            return;
        }
        let mut next = Vec::with_capacity(poly.len() + self.planes.len());
        for s in &self.planes {
            clip_poly(out, |p| s.depth(p), &mut next);
            std::mem::swap(out, &mut next);
        }
    }

    pub fn clip_line(&self, a: V3, b: V3) -> Option<(V3, V3)> {
        self.planes.iter().try_fold((a, b), |(a, b), s| clip_segment(a, b, |p| s.depth(p)))
    }

    /// The part of a kept polygon that is seen through the plane `i`, in `out`. The border between two planes is where the
    /// ray of the eye goes through the line that they share, a straight line on the polygon as well.
    pub fn seen_through(&self, i: usize, poly: &[V3], out: &mut Vec<V3>) {
        out.clear();
        out.extend_from_slice(poly);
        if self.planes.len() == 1 {
            return;
        }
        if self.towards[i] >= 0.0 {
            out.clear();
            return;
        }
        let mut next = Vec::with_capacity(poly.len() + 1);
        for j in (0..self.planes.len()).filter(|j| *j != i && self.towards[*j] < 0.0) {
            let (a, b) = (&self.planes[i], &self.planes[j]);
            clip_poly(out, |p| self.towards[j] * a.depth(p) - self.towards[i] * b.depth(p), &mut next);
            std::mem::swap(out, &mut next);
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
        let s = Section::across(2, 1.0, true);
        let tri = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 0.0, 2.0]];
        let mut out = Vec::new();
        clip_poly(&tri, |p| s.depth(p), &mut out);
        assert_eq!(out.len(), 4);
        assert!(out.iter().all(|p| p[2] <= 1.0 + 1e-12));
        assert!(out.iter().any(|p| (p[2] - 1.0).abs() < 1e-12));
    }

    #[test]
    fn fully_inside_is_kept_and_fully_outside_vanishes() {
        let s = Section::across(0, 5.0, false);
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
        let s = Section::across(1, 1.0, true);
        let (a, b) = clip_segment([0.0, 0.0, 0.0], [0.0, 3.0, 0.0], |p| s.depth(p)).unwrap();
        assert_eq!(a, [0.0, 0.0, 0.0]);
        assert!((b[1] - 1.0).abs() < 1e-12);
        assert!(clip_segment([0.0, 2.0, 0.0], [0.0, 3.0, 0.0], |p| s.depth(p)).is_none());
    }

    #[test]
    fn box_test_matches_keep_side() {
        let below = Section::across(2, 1.2, true);
        assert!(below.removes_box([0.0, 0.0, 1.3], [1.0, 1.0, 2.0]));
        assert!(!below.removes_box([0.0, 0.0, 1.0], [1.0, 1.0, 2.0]));
        let above = Section::across(2, 1.2, false);
        assert!(above.removes_box([0.0, 0.0, 0.0], [1.0, 1.0, 1.1]));
    }
}
