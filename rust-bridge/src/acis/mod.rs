// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Bodies of a drawing (3DSOLID, REGION, BODY, SURFACE) as triangles and the lines of their edges. The faces are made by
//! `tess.rs`, a file of acadrust under the MPL-2.0 (see NOTICE.md).
#[allow(dead_code)]
mod scene;
#[allow(dead_code, clippy::all)]
mod tess;

use acadrust::entities::solid3d::AcisData;
use acadrust::types::Vector3;

/// The surface of a body in the coordinates of the drawing.
pub(crate) struct Surface {
    /// Three corners to a triangle.
    pub triangles: Vec<Vector3>,
    /// The edges of the faces; of a body without edges (a sphere, a torus) the circles that it is known by.
    pub edges: Vec<Vec<Vector3>>,
}

/// Points of a whole turn in the lines of a body without edges.
const TURN: f64 = 64.0;

fn line(c: &scene::Curve) -> Option<Vec<Vector3>> {
    match c {
        scene::Curve::Line { start, end } => Some(vec![*start, *end]),
        scene::Curve::Elliptic { center, u, v, start, sweep } => {
            let n = (sweep.abs() / std::f64::consts::TAU * TURN).ceil().max(2.0) as usize;
            Some((0..=n).map(|i| start + sweep * i as f64 / n as f64).map(|t| *center + *u * t.cos() + *v * t.sin()).collect::<Vec<Vector3>>())
        }
        scene::Curve::Cubic { .. } => None,
    }
}

/// The surface of a body, made whole, no further from the true one than about a thousandth of its size; `None` when a face
/// of it could not be made, or it has none.
pub(crate) fn surface(data: &AcisData) -> Option<Surface> {
    let document = data.parse()?;
    let made = tess::tessellate_with_tolerance(&document, None);
    let whole = !made.face_audit.is_empty() && made.face_audit.iter().all(|(_, loops, resolved, triangles)| *triangles > 0 && loops == resolved);
    if !whole || !made.triangles.iter().all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
        return None;
    }
    let mut edges = made.edges;
    if edges.is_empty() {
        edges = made.isoline_curves.iter().filter_map(line).collect();
    }
    edges.retain(|e| e.len() > 1);
    Some(Surface { triangles: made.triangles, edges })
}

#[cfg(test)]
mod tests {
    use super::*;
    use acadrust::entities::acis::primitives::{build_box, build_cylinder, build_torus};
    use std::f64::consts::PI;

    fn volume(s: &Surface) -> f64 {
        s.triangles.chunks_exact(3).map(|t| t[0].dot(&t[1].cross(&t[2]))).sum::<f64>().abs() / 6.0
    }

    #[test]
    fn a_body_has_the_volume_that_its_sizes_give() {
        let of = |d: &acadrust::entities::acis::SatDocument| surface(&AcisData::from_sat_document(d)).expect("whole");
        let b = of(&build_box([1.0, 2.0, 3.0], 50.0, 0.4, 108.0));
        assert!((volume(&b) - 50.0 * 0.4 * 108.0).abs() < 1e-6, "{}", volume(&b));
        assert_eq!((b.triangles.len() / 3, b.edges.len()), (12, 12));
        let c = of(&build_cylinder([5.0, -3.0, 2.0], 10.0, 30.0));
        let right = PI * 100.0 * 30.0;
        assert!((0.985..=1.0).contains(&(volume(&c) / right)), "{} of {right}", volume(&c));
        // a torus has no edges: it is drawn by its circles
        let t = of(&build_torus([0.0; 3], 6.0, 1.5));
        let right = 2.0 * PI * PI * 6.0 * 1.5 * 1.5;
        assert!((0.98..=1.0).contains(&(volume(&t) / right)), "{} of {right}", volume(&t));
        assert!(!t.edges.is_empty());
    }

    #[test]
    fn a_body_that_is_not_whole_is_none() {
        assert!(surface(&AcisData::default()).is_none());
    }
}
