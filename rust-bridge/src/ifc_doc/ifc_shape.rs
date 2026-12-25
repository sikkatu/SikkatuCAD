// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C10: the geometry of new elements of any class. Two halves:
//!
//! - plain arithmetic in world metres (frames, the layout of a run of pipes or ducts with its bends, the triangles
//!   of a bend), tested on its own;
//! - the authoring records that put a shape into a batch (`AuthorOp`s): profiles, extrusions, a disk swept along a
//!   polyline, a triangulated mesh, a representation in the "Body" context.
//!
//! The records are always written in the element's own frame and in model length units (the caller divides by
//! `to_m`), so the same shape works in a model in metres and in one in millimetres.
use ifc::{authoring_handle, AuthorOp};

use super::ifc_author::{named, r, real, reals};
use super::ifc_edit::{cross, dot, unit, IV, V3};

// ------------------------------------------------------------------------------------------------ vectors

pub(super) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub(super) fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub(super) const UP: V3 = [0.0, 0.0, 1.0];

/// A right-handed frame in world metres: origin, X, Y = Z x X, Z.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub o: V3,
    pub x: V3,
    pub y: V3,
    pub z: V3,
}

impl Frame {
    /// The frame with axis `z` and an X as close to `x_hint` as the axis allows (any perpendicular when they are
    /// parallel).
    pub(super) fn new(o: V3, z: V3, x_hint: V3) -> Frame {
        let z = unit(z).unwrap_or(UP);
        let mut x = sub(x_hint, mul(z, dot(x_hint, z)));
        if norm(x) < 1e-9 {
            x = horizontal_across(z);
        }
        let x = unit(x).unwrap_or([1.0, 0.0, 0.0]);
        Frame {
            o,
            x,
            y: cross(z, x),
            z,
        }
    }

    /// Upright, turned `deg` counter-clockwise (seen from above) about the vertical through `o`.
    pub(super) fn upright(o: V3, deg: f64) -> Frame {
        let (s, c) = deg.to_radians().sin_cos();
        Frame::new(o, UP, [c, s, 0.0])
    }

    /// A world point in this frame.
    pub(super) fn to_local(self, p: V3) -> V3 {
        let d = sub(p, self.o);
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }

    /// A world direction in this frame.
    pub(super) fn dir_to_local(&self, d: V3) -> V3 {
        [dot(d, self.x), dot(d, self.y), dot(d, self.z)]
    }
}

/// The horizontal direction across a line that runs along `u` (seen from above, to the left of it); world X for a
/// vertical line. With it a duct keeps its width level.
pub(super) fn horizontal_across(u: V3) -> V3 {
    unit(cross(UP, u)).unwrap_or([1.0, 0.0, 0.0])
}

/// `v` turned by `angle` radians about the unit axis `k` (Rodrigues).
pub(super) fn rotate(v: V3, k: V3, angle: f64) -> V3 {
    let (s, c) = angle.sin_cos();
    add(add(mul(v, c), mul(cross(k, v), s)), mul(k, dot(k, v) * (1.0 - c)))
}

// ------------------------------------------------------------------------------------------------ profiles

/// The section of a member, a segment of a run or a cylinder, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Section {
    /// A full circle of this diameter.
    Circle(f64),
    /// A rectangle: width along the member's X (level in a run), height along its Y.
    Rect(f64, f64),
}

impl Section {
    /// The largest size across: what a bend radius is measured against.
    pub(super) fn across(&self) -> f64 {
        match *self {
            Section::Circle(d) => d,
            Section::Rect(w, h) => w.max(h),
        }
    }

    pub(super) fn from_json(v: &serde_json::Value) -> Option<Section> {
        if let Some(d) = v.get("circle").and_then(|x| x.as_f64()) {
            return (d.is_finite() && d > 0.0).then_some(Section::Circle(d));
        }
        let wh = v.get("rect")?.as_array()?;
        let (w, h) = (wh.first()?.as_f64()?, wh.get(1)?.as_f64()?);
        (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && wh.len() == 2).then_some(Section::Rect(w, h))
    }

    pub(super) fn to_json(self) -> serde_json::Value {
        match self {
            Section::Circle(d) => serde_json::json!({ "circle": d }),
            Section::Rect(w, h) => serde_json::json!({ "rect": [w, h] }),
        }
    }
}

// ------------------------------------------------------------------------------------------------ records

/// Records of one shape, each pushed to `ops`; the functions return the index of the record they are about.
pub(super) struct Ops<'a> {
    pub ops: &'a mut Vec<AuthorOp>,
    /// Metres in one model length unit.
    pub to_m: f64,
}

impl Ops<'_> {
    fn create(&mut self, ty: &str, attrs: &[(&str, IV)]) -> usize {
        self.ops.push(AuthorOp::Create {
            type_name: ty.into(),
            attributes: named(attrs),
        });
        self.ops.len() - 1
    }

    fn m(&self, metres: f64) -> f64 {
        metres / self.to_m
    }

    fn pt3(&mut self, p: V3) -> usize {
        let c = [self.m(p[0]), self.m(p[1]), self.m(p[2])];
        self.create("IfcCartesianPoint", &[("Coordinates", reals(&c))])
    }

    fn pt2(&mut self, x: f64, y: f64) -> usize {
        let c = [self.m(x), self.m(y)];
        self.create("IfcCartesianPoint", &[("Coordinates", reals(&c))])
    }

    fn dir3(&mut self, d: V3) -> usize {
        self.create("IfcDirection", &[("DirectionRatios", reals(&d))])
    }

    /// `IfcAxis2Placement3D` at `o` (metres, in the element's frame) with axis `z` and reference direction `x`;
    /// both left out when they are the element's own.
    pub(super) fn axes(&mut self, o: V3, z: V3, x: V3) -> usize {
        let loc = self.pt3(o);
        let near = |a: V3, b: V3| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12);
        if near(z, UP) && near(x, [1.0, 0.0, 0.0]) {
            return self.create("IfcAxis2Placement3D", &[("Location", r(loc))]);
        }
        let zd = self.dir3(z);
        let xd = self.dir3(x);
        self.create(
            "IfcAxis2Placement3D",
            &[("Location", r(loc)), ("Axis", r(zd)), ("RefDirection", r(xd))],
        )
    }

    fn centre2(&mut self) -> usize {
        let c = self.pt2(0.0, 0.0);
        self.create("IfcAxis2Placement2D", &[("Location", r(c))])
    }

    /// The section, centred on the origin of its plane.
    pub(super) fn profile(&mut self, s: Section) -> usize {
        let pos = self.centre2();
        match s {
            Section::Circle(d) => {
                let rad = real(self.m(d / 2.0));
                self.create(
                    "IfcCircleProfileDef",
                    &[
                        ("ProfileType", IV::Enum("AREA".into())),
                        ("Position", r(pos)),
                        ("Radius", rad),
                    ],
                )
            }
            Section::Rect(w, h) => {
                let (xd, yd) = (real(self.m(w)), real(self.m(h)));
                self.create(
                    "IfcRectangleProfileDef",
                    &[
                        ("ProfileType", IV::Enum("AREA".into())),
                        ("Position", r(pos)),
                        ("XDim", xd),
                        ("YDim", yd),
                    ],
                )
            }
        }
    }

    /// A closed outline through `points` (metres, in the plane of the profile).
    pub(super) fn outline(&mut self, points: &[[f64; 2]]) -> usize {
        let mut refs = Vec::with_capacity(points.len() + 1);
        for p in points.iter().chain(points.first()) {
            refs.push(r(self.pt2(p[0], p[1])));
        }
        let curve = self.create("IfcPolyline", &[("Points", IV::List(refs))]);
        self.create(
            "IfcArbitraryClosedProfileDef",
            &[("ProfileType", IV::Enum("AREA".into())), ("OuterCurve", r(curve))],
        )
    }

    /// `IfcExtrudedAreaSolid`: `profile` in the XY plane of the frame (`o`, `z`, `x`), `depth` metres along its Z.
    pub(super) fn extrusion(&mut self, profile: usize, o: V3, z: V3, x: V3, depth: f64) -> usize {
        let pos = self.axes(o, z, x);
        let up = self.dir3(UP);
        let d = real(self.m(depth));
        self.create(
            "IfcExtrudedAreaSolid",
            &[
                ("SweptArea", r(profile)),
                ("Position", r(pos)),
                ("ExtrudedDirection", r(up)),
                ("Depth", d),
            ],
        )
    }

    /// A box `size` (metres) standing on `at` (the middle of its bottom), its sides along the frame.
    pub(super) fn cuboid(&mut self, size: V3, at: V3) -> usize {
        let p = self.profile(Section::Rect(size[0], size[1]));
        self.extrusion(p, at, UP, [1.0, 0.0, 0.0], size[2])
    }

    /// A cylinder of diameter `d` and length `len` from `at` (the middle of its start) along `axis`.
    pub(super) fn cylinder(&mut self, d: f64, len: f64, at: V3, axis: V3) -> usize {
        let p = self.profile(Section::Circle(d));
        let x = if axis[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { UP };
        self.extrusion(p, at, axis, x, len)
    }

    /// `IfcSweptDiskSolid`: a disk of diameter `d` (hollow when `inner` is given) along the polyline `path`.
    pub(super) fn swept_disk(&mut self, path: &[V3], d: f64, inner: Option<f64>) -> usize {
        let refs: Vec<IV> = path.iter().map(|p| r(self.pt3(*p))).collect();
        let line = self.create("IfcPolyline", &[("Points", IV::List(refs))]);
        let mut attrs = vec![("Directrix", r(line)), ("Radius", real(self.m(d / 2.0)))];
        if let Some(i) = inner {
            attrs.push(("InnerRadius", real(self.m(i / 2.0))));
        }
        self.create("IfcSweptDiskSolid", &attrs)
    }

    /// `IfcTriangulatedFaceSet` of `vertices` (metres) and `triangles` (indices from 0, counter-clockwise seen
    /// from outside).
    pub(super) fn mesh(&mut self, vertices: &[V3], triangles: &[[usize; 3]], closed: bool) -> usize {
        let coords: Vec<IV> = vertices
            .iter()
            .map(|v| reals(&[self.m(v[0]), self.m(v[1]), self.m(v[2])]))
            .collect();
        let list = self.create("IfcCartesianPointList3D", &[("CoordList", IV::List(coords))]);
        let index: Vec<IV> = triangles
            .iter()
            .map(|t| IV::List(t.iter().map(|i| IV::Integer(*i as i64 + 1)).collect()))
            .collect();
        self.create(
            "IfcTriangulatedFaceSet",
            &[
                ("Coordinates", r(list)),
                ("Closed", IV::Bool(closed)),
                ("CoordIndex", IV::List(index)),
            ],
        )
    }

    /// The items as the element's "Body" in `context`; the representation type is inferred by the library.
    pub(super) fn body(&mut self, context: ifc::EntityId, items: &[usize], product: usize) {
        self.ops.push(AuthorOp::ShapeRepresentation {
            context,
            items: items.iter().map(|i| authoring_handle(*i)).collect(),
            identifier: Some("Body".into()),
            representation_type: None,
        });
        let rep = self.ops.len() - 1;
        self.ops.push(AuthorOp::AssignRepresentation {
            representation: authoring_handle(rep),
            to: authoring_handle(product),
        });
    }

    /// An `IfcRepresentationMap` of the items (for a type): the map's origin is the element's own.
    pub(super) fn map(&mut self, context: ifc::EntityId, items: &[usize]) -> usize {
        self.ops.push(AuthorOp::ShapeRepresentation {
            context,
            items: items.iter().map(|i| authoring_handle(*i)).collect(),
            identifier: Some("Body".into()),
            representation_type: None,
        });
        let rep = self.ops.len() - 1;
        let origin = self.axes([0.0; 3], UP, [1.0, 0.0, 0.0]);
        self.create(
            "IfcRepresentationMap",
            &[("MappingOrigin", r(origin)), ("MappedRepresentation", r(rep))],
        )
    }
}

// ------------------------------------------------------------------------------------------------ runs

/// One straight piece of a run: from `a` to `b` (world metres); its section's X lies along `x`.
#[derive(Clone, Debug)]
pub(super) struct Piece {
    pub a: V3,
    pub b: V3,
    pub x: V3,
}

impl Piece {
    pub(super) fn length(&self) -> f64 {
        norm(sub(self.b, self.a))
    }

    pub(super) fn dir(&self) -> V3 {
        unit(sub(self.b, self.a)).unwrap_or(UP)
    }
}

/// A bend between two pieces: from `t1` (along `u_in`) to `t2` (along `u_out`), turning `angle` radians about the
/// axis `k` through `centre`; `radius` is the radius of its middle line, `x` the section's X where it starts.
#[derive(Clone, Debug)]
pub(super) struct Bend {
    pub t1: V3,
    pub t2: V3,
    pub u_in: V3,
    pub u_out: V3,
    pub k: V3,
    pub centre: V3,
    pub radius: f64,
    /// The radius that was asked for; the bend is tighter where its pieces are too short.
    pub wanted: f64,
    pub angle: f64,
    pub x: V3,
}

/// The layout of a run: `pieces[i]` is followed by `bends[i]` when there is one; the run starts at the first piece
/// and ends at the last one (a run always starts and ends with a straight piece, maybe a very short one).
#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    pub pieces: Vec<Piece>,
    pub bends: Vec<Bend>,
    /// The points the run goes through after the clean-up (duplicates and straight-on corners left out).
    pub points: Vec<V3>,
}

impl Layout {
    pub(super) fn length(&self) -> f64 {
        self.pieces.iter().map(Piece::length).sum::<f64>() + self.bends.iter().map(|b| b.radius * b.angle).sum::<f64>()
    }
}

/// `points` with a fall of `slope` (metres per metre of horizontal run) added: every point after the first goes
/// down by the slope times the horizontal length before it, rises and falls of the given points are kept.
pub(super) fn with_slope(points: &[V3], slope: f64) -> Vec<V3> {
    if slope == 0.0 || points.len() < 2 {
        return points.to_vec();
    }
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let flat = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let last = *out.last().expect("one point at least");
        out.push([b[0], b[1], last[2] + (b[2] - a[2]) - slope * flat]);
    }
    out
}

/// Lay a run of section `s` out along `points` (world metres): straight pieces, and a bend of radius
/// `bend_radius` (the middle line; `None`: 1.5 sizes of the section for a circle, one for a rectangle) at every
/// corner. A corner whose pieces are too short for the radius gets a tighter bend.
pub(super) fn lay_out(points: &[V3], s: Section, bend_radius: Option<f64>) -> Result<Layout, String> {
    // 1. clean up: points closer than 0.1 mm to the one before, and corners that go straight on, are left out
    let mut pts: Vec<V3> = Vec::new();
    for p in points {
        if pts.last().is_none_or(|q| norm(sub(*p, *q)) > 1e-4) {
            pts.push(*p);
        }
    }
    let mut i = 1;
    while i + 1 < pts.len() {
        let (u, w) = (unit(sub(pts[i], pts[i - 1])), unit(sub(pts[i + 1], pts[i])));
        match (u, w) {
            (Some(u), Some(w)) if dot(u, w) > (0.5f64).to_radians().cos() => {
                pts.remove(i);
            }
            _ => i += 1,
        }
    }
    if pts.len() < 2 {
        return Err("a run needs two points at least, apart from each other".into());
    }
    let n = pts.len();
    let u: Vec<V3> = (0..n - 1)
        .map(|i| unit(sub(pts[i + 1], pts[i])).expect("apart"))
        .collect();
    let len: Vec<f64> = (0..n - 1).map(|i| norm(sub(pts[i + 1], pts[i]))).collect();
    let radius = bend_radius.unwrap_or(match s {
        Section::Circle(d) => 1.5 * d,
        Section::Rect(..) => s.across(),
    });
    if !(radius.is_finite() && radius >= 0.0) {
        return Err("\"bend_radius\" must not be negative".into());
    }
    // 2. at each corner: the turn and how far the bend reaches along each piece
    let mut cut = vec![0.0f64; n]; // cut[j]: the length taken from both pieces at the corner j
    let mut turn = vec![0.0f64; n];
    for j in 1..n - 1 {
        let c = dot(u[j - 1], u[j]).clamp(-1.0, 1.0);
        let theta = c.acos();
        if theta > 175f64.to_radians() {
            return Err(format!("the run turns back on itself at point {j}"));
        }
        turn[j] = theta;
        let half = (theta / 2.0).tan();
        cut[j] = (radius * half).min(0.45 * len[j - 1]).min(0.45 * len[j]);
    }
    // 3. pieces and bends, the section's X carried along the run (it never twists)
    let mut x = if u[0][2].abs() > 1.0 - 1e-9 {
        [1.0, 0.0, 0.0]
    } else {
        horizontal_across(u[0])
    };
    let mut out = Layout {
        points: pts.clone(),
        ..Layout::default()
    };
    for i in 0..n - 1 {
        let a = add(pts[i], mul(u[i], cut[i]));
        let b = sub(pts[i + 1], mul(u[i], cut[i + 1]));
        out.pieces.push(Piece { a, b, x });
        if i + 1 < n - 1 {
            let j = i + 1;
            let theta = turn[j];
            let k = unit(cross(u[i], u[j])).expect("a corner turns");
            let p = unit(sub(u[j], mul(u[i], dot(u[i], u[j])))).expect("a corner turns");
            let rad = cut[j] / (theta / 2.0).tan();
            out.bends.push(Bend {
                t1: b,
                t2: add(pts[j], mul(u[j], cut[j])),
                u_in: u[i],
                u_out: u[j],
                k,
                centre: add(b, mul(p, rad)),
                radius: rad,
                wanted: radius,
                angle: theta,
                x,
            });
            x = rotate(x, k, theta);
            x = unit(sub(x, mul(u[j], dot(x, u[j])))).unwrap_or_else(|| horizontal_across(u[j]));
        }
    }
    Ok(out)
}

/// The triangles of a bend of section `s` (world metres): rings of the section along the arc, closed at both ends.
pub(super) fn bend_mesh(b: &Bend, s: Section) -> (Vec<V3>, Vec<[usize; 3]>) {
    let steps = ((b.angle.to_degrees() / 15.0).ceil() as usize).max(2);
    let ring: Vec<[f64; 2]> = match s {
        Section::Circle(d) => (0..16)
            .map(|m| {
                let a = std::f64::consts::TAU * m as f64 / 16.0;
                [d / 2.0 * a.cos(), d / 2.0 * a.sin()]
            })
            .collect(),
        Section::Rect(w, h) => vec![
            [-w / 2.0, -h / 2.0],
            [w / 2.0, -h / 2.0],
            [w / 2.0, h / 2.0],
            [-w / 2.0, h / 2.0],
        ],
    };
    let m = ring.len();
    let mut v = Vec::with_capacity((steps + 1) * m);
    for k in 0..=steps {
        let phi = b.angle * k as f64 / steps as f64;
        let centre = add(b.centre, rotate(sub(b.t1, b.centre), b.k, phi));
        let along = rotate(b.u_in, b.k, phi);
        let x = rotate(b.x, b.k, phi);
        let y = cross(along, x);
        for c in &ring {
            v.push(add(centre, add(mul(x, c[0]), mul(y, c[1]))));
        }
    }
    let mut t = Vec::new();
    for k in 0..steps {
        for j in 0..m {
            let (a, b2) = (k * m + j, k * m + (j + 1) % m);
            let (c, d) = ((k + 1) * m + (j + 1) % m, (k + 1) * m + j);
            t.push([a, b2, c]);
            t.push([a, c, d]);
        }
    }
    let last = steps * m;
    for j in 1..m - 1 {
        t.push([0, j + 1, j]); // the start faces back along the run
        t.push([last, last + j, last + j + 1]);
    }
    (v, t)
}

/// A transition between two round sizes: a cone along local Z from diameter `d0` at 0 to `d1` at `len`, 16 sides,
/// closed at both ends (the same rings and winding as `bend_mesh`).
pub(super) fn frustum_mesh(d0: f64, d1: f64, len: f64) -> (Vec<V3>, Vec<[usize; 3]>) {
    let m = 16;
    let mut v = Vec::with_capacity(2 * m);
    for (d, z) in [(d0, 0.0), (d1, len)] {
        for j in 0..m {
            let a = std::f64::consts::TAU * j as f64 / m as f64;
            v.push([d / 2.0 * a.cos(), d / 2.0 * a.sin(), z]);
        }
    }
    let mut t = Vec::new();
    for j in 0..m {
        let (a, b, c, d) = (j, (j + 1) % m, m + (j + 1) % m, m + j);
        t.push([a, b, c]);
        t.push([a, c, d]);
    }
    for j in 1..m - 1 {
        t.push([0, j + 1, j]);
        t.push([m, m + j, m + j + 1]);
    }
    (v, t)
}

/// The steps of a straight stair seen from its side: an outline in the plane of the run (x along it, y up), from the
/// foot of the first step to the top of the last one, with a waist of `waist` metres under the steps.
pub(super) fn stair_outline(length: f64, height: f64, steps: usize, waist: f64) -> Vec<[f64; 2]> {
    let (run, rise) = (length / steps as f64, height / steps as f64);
    let mut out = vec![[0.0, 0.0]];
    for i in 0..steps {
        out.push([run * i as f64, rise * (i + 1) as f64]);
        out.push([run * (i + 1) as f64, rise * (i + 1) as f64]);
    }
    // under the steps: down the back of the top step, along a slab parallel to the slope, back to the foot
    let slope = (height / length).atan();
    let drop = waist / slope.cos();
    out.push([length, (height - drop).max(0.0)]);
    out.push([(drop / slope.tan()).min(length), 0.0]);
    out.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: V3, b: V3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    #[test]
    fn a_straight_run_is_one_piece() {
        let l = lay_out(
            &[[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [5.0, 0.0, 1.0]],
            Section::Circle(0.02),
            None,
        )
        .unwrap();
        assert_eq!((l.pieces.len(), l.bends.len()), (1, 0));
        assert!((l.length() - 5.0).abs() < 1e-12);
        // the section's X is level and across the run
        assert!(near(l.pieces[0].x, [0.0, 1.0, 0.0]), "{:?}", l.pieces[0].x);
    }

    #[test]
    fn a_right_angle_gets_a_bend_that_meets_both_pieces() {
        let s = Section::Circle(0.1);
        let l = lay_out(&[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 2.0, 0.0]], s, Some(0.2)).unwrap();
        assert_eq!((l.pieces.len(), l.bends.len()), (2, 1));
        let b = &l.bends[0];
        assert!(near(b.t1, l.pieces[0].b) && near(b.t2, l.pieces[1].a));
        assert!(near(b.t1, [2.8, 0.0, 0.0]) && near(b.t2, [3.0, 0.2, 0.0]), "{b:?}");
        assert!((b.radius - 0.2).abs() < 1e-12 && (b.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!(near(b.centre, [2.8, 0.2, 0.0]), "{:?}", b.centre);
        // the length of the middle line: two straight pieces and a quarter circle
        let want = 2.8 + 1.8 + std::f64::consts::FRAC_PI_2 * 0.2;
        assert!((l.length() - want).abs() < 1e-9, "{}", l.length());
        // the mesh ends where the pieces end
        let (v, t) = bend_mesh(b, s);
        let first: V3 = v[..16].iter().fold([0.0; 3], |a, p| add(a, mul(*p, 1.0 / 16.0)));
        let last: V3 = v[v.len() - 16..]
            .iter()
            .fold([0.0; 3], |a, p| add(a, mul(*p, 1.0 / 16.0)));
        assert!(near(first, b.t1) && norm(sub(last, b.t2)) < 1e-9, "{first:?} {last:?}");
        assert!(t.iter().all(|f| f.iter().all(|i| *i < v.len())));
    }

    #[test]
    fn the_section_keeps_its_x_through_a_rise() {
        // along x, then up: the width of a duct stays across the run, the bend carries it
        let l = lay_out(
            &[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 0.0, 2.0]],
            Section::Rect(0.2, 0.1),
            None,
        )
        .unwrap();
        assert!(
            near(l.pieces[0].x, [0.0, 1.0, 0.0]) && near(l.pieces[1].x, [0.0, 1.0, 0.0]),
            "{:?}",
            l.pieces[1].x
        );
    }

    #[test]
    fn short_pieces_get_a_tighter_bend_and_a_u_turn_is_refused() {
        let l = lay_out(
            &[[0.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.1, 0.1, 0.0]],
            Section::Circle(0.1),
            None,
        )
        .unwrap();
        assert!(l.bends[0].radius < 0.15 && l.pieces.iter().all(|p| p.length() > 0.0));
        assert!(lay_out(
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
            Section::Circle(0.1),
            None
        )
        .is_err());
        assert!(lay_out(&[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]], Section::Circle(0.1), None).is_err());
    }

    #[test]
    fn a_slope_lowers_every_point_by_the_flat_length_before_it() {
        let p = with_slope(
            &[[0.0, 0.0, 1.0], [2.0, 0.0, 1.0], [2.0, 0.0, 0.0], [2.0, 3.0, 0.0]],
            0.02,
        );
        assert!(
            near(p[1], [2.0, 0.0, 0.96]) && near(p[2], [2.0, 0.0, -0.04]) && near(p[3], [2.0, 3.0, -0.1]),
            "{p:?}"
        );
    }

    #[test]
    fn a_stair_outline_has_two_corners_a_step_and_closes_under_the_slope() {
        let o = stair_outline(3.0, 1.8, 10, 0.15);
        assert_eq!(o.len(), 1 + 2 * 10 + 2);
        assert!((o[20][0] - 3.0).abs() < 1e-12 && (o[20][1] - 1.8).abs() < 1e-12);
    }
}
