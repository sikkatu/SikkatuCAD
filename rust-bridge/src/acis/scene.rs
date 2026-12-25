// SPDX-License-Identifier: MPL-2.0
// SPDX-FileCopyrightText: the authors of acadrust
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of the MPL was not
// distributed with this file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Two types of `src/render/scene.rs` of acadrust 0.6.9 that `tess.rs` beside this file uses.
use acadrust::types::Vector3;

/// A closed analytic surface that the GPU can evaluate per fragment.
///
/// The matching [`Fill`] still carries the CPU triangles so extents, picking,
/// clipping, and headless callers keep working. The renderer draws this
/// descriptor instead when it can, which keeps the silhouette and shading
/// independent of the compile-time chord tolerance and of zoom.
#[derive(Debug, Clone, PartialEq)]
pub enum CurvedSurface {
    /// A sphere centered at `center`.
    Sphere {
        center: Vector3,
        radius: f64,
        flip: bool,
    },
    /// A torus around `axis` with `east`/`north` spanning the ring plane.
    Torus {
        center: Vector3,
        axis: Vector3,
        east: Vector3,
        north: Vector3,
        major: f64,
        minor: f64,
        flip: bool,
    },
}

/// Analytic piece drawn instead of the chord samples in [`Stroke::points`].
///
/// `points` stays populated so extents, linetype text, and existing callers
/// still see a polyline. The renderer paints `curves` when the list is not
/// empty, so the pixels follow the curve rather than those chords.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    /// Straight segment.
    Line { start: Vector3, end: Vector3 },
    /// `center + u cos t + v sin t` for `t` in `[start, start + sweep]`.
    /// A full turn uses a sweep of ±τ.
    Elliptic {
        center: Vector3,
        u: Vector3,
        v: Vector3,
        start: f64,
        sweep: f64,
    },
    /// Rational cubic Bézier. Weights of 1 are an ordinary polynomial cubic.
    Cubic {
        p0: Vector3,
        p1: Vector3,
        p2: Vector3,
        p3: Vector3,
        weights: [f64; 4],
    },
}
