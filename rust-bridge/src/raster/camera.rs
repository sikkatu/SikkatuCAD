// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Camera of the CPU rasteriser and the presets of spec 7.3.
//!
//! World frame: Z up, X east, Y north (IFC). Azimuth is measured from +Y
//! (north) clockwise, so azimuth 0 puts the eye north of the target and 90
//! puts it east. Elevation is the angle above the horizon.

pub type V3 = [f64; 3];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn normalize(a: V3) -> V3 {
    let l = len(a);
    if l < 1e-300 {
        [0.0, 0.0, 1.0]
    } else {
        scale(a, 1.0 / l)
    }
}

/// Axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BBox {
    pub lo: V3,
    pub hi: V3,
}

impl BBox {
    pub const EMPTY: BBox = BBox {
        lo: [f64::INFINITY; 3],
        hi: [f64::NEG_INFINITY; 3],
    };

    pub fn is_empty(&self) -> bool {
        self.lo[0] > self.hi[0]
    }
    pub fn grow(&mut self, p: V3) {
        for k in 0..3 {
            self.lo[k] = self.lo[k].min(p[k]);
            self.hi[k] = self.hi[k].max(p[k]);
        }
    }
    pub fn union(&mut self, o: &BBox) {
        if !o.is_empty() {
            self.grow(o.lo);
            self.grow(o.hi);
        }
    }
    pub fn centre(&self) -> V3 {
        scale(add(self.lo, self.hi), 0.5)
    }
    /// Half of the diagonal, never below 1 mm so that a point still has a view.
    pub fn radius(&self) -> f64 {
        (0.5 * len(sub(self.hi, self.lo))).max(1e-3)
    }
    /// Length of the diagonal (0 for an empty box).
    pub fn diagonal(&self) -> f64 {
        if self.is_empty() {
            0.0
        } else {
            len(sub(self.hi, self.lo))
        }
    }
    /// True when the two boxes share at least one point.
    pub fn intersects(&self, o: &BBox) -> bool {
        !self.is_empty() && !o.is_empty() && (0..3).all(|k| self.lo[k] <= o.hi[k] && o.lo[k] <= self.hi[k])
    }
    pub fn corners(&self) -> [V3; 8] {
        let (l, h) = (self.lo, self.hi);
        [
            [l[0], l[1], l[2]],
            [h[0], l[1], l[2]],
            [l[0], h[1], l[2]],
            [h[0], h[1], l[2]],
            [l[0], l[1], h[2]],
            [h[0], l[1], h[2]],
            [l[0], h[1], h[2]],
            [h[0], h[1], h[2]],
        ]
    }
}

/// Share of the points ignored on each side of each axis when looking for the
/// bulk of a model (the same rule as `MeshModel.robustBox` in the app).
pub const OUTLIER_CUT: f64 = 0.02;
/// The bulk box grows by this share of its longest side on every side.
pub const OUTLIER_MARGIN: f64 = 0.10;
/// The bulk box replaces the full one only when the full diagonal is more than
/// this many times longer.
pub const OUTLIER_RATIO: f64 = 8.0;
/// At most this many points are looked at (evenly spread by the caller).
pub const OUTLIER_SAMPLES: usize = 200_000;
const OUTLIER_MIN_POINTS: usize = 20;

/// Box of the bulk of `points`, or `None` when the model is compact (the
/// common case: every IFC file and drawing tried so far has a full diagonal
/// within 1.3 times of the bulk one). Drops the outermost `OUTLIER_CUT` on both
/// sides of every axis, adds `OUTLIER_MARGIN` of the longest side and clips to
/// `full`. A few stray entities millions of units away (example_2018.dwg)
/// would otherwise shrink the real drawing to a speck.
pub fn bulk_box(points: &[V3], full: &BBox) -> Option<BBox> {
    if full.is_empty() {
        return None;
    }
    let mut axes: [Vec<f64>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for p in points {
        if p.iter().all(|v| v.is_finite()) {
            for k in 0..3 {
                axes[k].push(p[k]);
            }
        }
    }
    let n = axes[0].len();
    if n < OUTLIER_MIN_POINTS {
        return None;
    }
    for a in axes.iter_mut() {
        a.sort_by(|x, y| x.total_cmp(y));
    }
    let cut = (n as f64 * OUTLIER_CUT) as usize;
    let plo = [axes[0][cut], axes[1][cut], axes[2][cut]];
    let phi = [axes[0][n - 1 - cut], axes[1][n - 1 - cut], axes[2][n - 1 - cut]];
    let span = (0..3).map(|k| phi[k] - plo[k]).fold(0.0f64, f64::max);
    let margin = OUTLIER_MARGIN * span;
    let mut core = BBox::EMPTY;
    core.grow([plo[0] - margin, plo[1] - margin, plo[2] - margin]);
    core.grow([phi[0] + margin, phi[1] + margin, phi[2] + margin]);
    for k in 0..3 {
        core.lo[k] = core.lo[k].max(full.lo[k]);
        core.hi[k] = core.hi[k].min(full.hi[k]);
    }
    if core.is_empty() {
        return None;
    }
    (full.diagonal() > OUTLIER_RATIO * core.diagonal()).then_some(core)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub eye: V3,
    pub target: V3,
    pub up: V3,
    /// Vertical field of view in degrees; ignored when `ortho_height` is set.
    pub fov_deg: f64,
    /// `Some(h)`: orthographic, `h` metres visible vertically.
    pub ortho_height: Option<f64>,
    pub near: f64,
    pub far: f64,
}

/// Right / up / forward unit vectors of a camera.
#[derive(Clone, Copy, Debug)]
pub struct Basis {
    pub r: V3,
    pub u: V3,
    pub f: V3,
}

impl Camera {
    pub fn basis(&self) -> Basis {
        let f = normalize(sub(self.target, self.eye));
        let mut up = self.up;
        if len(cross(f, up)) < 1e-6 {
            // Looking straight along `up` (a top view): fall back to north.
            up = if f[2].abs() > 0.99 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
        }
        let r = normalize(cross(f, up));
        let u = cross(r, f);
        Basis { r, u, f }
    }

    pub fn is_ortho(&self) -> bool {
        self.ortho_height.is_some()
    }

    /// Orthographic camera looking at `bb.centre()` from direction `dir`
    /// (target -> eye), scaled so that the box fills the image with an 8 %
    /// margin (spec 7.3). `aspect` = width / height.
    pub fn ortho_fit(bb: &BBox, dir: V3, up: V3, aspect: f64) -> Camera {
        let c = bb.centre();
        let rad = bb.radius();
        let d = 3.0 * rad;
        let mut cam = Camera {
            eye: add(c, scale(normalize(dir), d)),
            target: c,
            up,
            fov_deg: 0.0,
            ortho_height: Some(1.0),
            near: d - 1.5 * rad,
            far: d + 1.5 * rad,
        };
        let b = cam.basis();
        let (mut rmin, mut rmax, mut umin, mut umax) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in bb.corners() {
            let q = sub(p, c);
            let (x, y) = (dot(q, b.r), dot(q, b.u));
            rmin = rmin.min(x);
            rmax = rmax.max(x);
            umin = umin.min(y);
            umax = umax.max(y);
        }
        let h = ((umax - umin).max((rmax - rmin) / aspect.max(1e-6))).max(1e-3) * 1.08;
        cam.ortho_height = Some(h);
        cam
    }

    /// Orbit camera on a sphere around `bb.centre()`. Orthographic cameras
    /// keep one scale for every azimuth (a sphere fit), so a set of orbit
    /// frames reads as one rotation. Perspective cameras back off until the
    /// bounding sphere fits with the same 8 % margin.
    pub fn orbit(bb: &BBox, az_deg: f64, el_deg: f64, ortho: bool, fov_deg: f64) -> Camera {
        let c = bb.centre();
        let rad = bb.radius();
        let (az, el) = (az_deg.to_radians(), el_deg.to_radians());
        let dir = [az.sin() * el.cos(), az.cos() * el.cos(), el.sin()];
        if ortho {
            return Camera {
                eye: add(c, scale(dir, 3.0 * rad)),
                target: c,
                up: [0.0, 0.0, 1.0],
                fov_deg: 0.0,
                ortho_height: Some(2.0 * rad * 1.08),
                near: 1.5 * rad,
                far: 4.5 * rad,
            };
        }
        let fov = fov_deg.clamp(5.0, 120.0);
        let d = rad / (fov.to_radians() * 0.5).sin() * 1.08;
        Camera {
            eye: add(c, scale(dir, d)),
            target: c,
            up: [0.0, 0.0, 1.0],
            fov_deg: fov,
            ortho_height: None,
            near: (d - rad * 1.2).max(0.01 * rad),
            far: d + rad * 1.2,
        }
    }

    /// The named presets of spec 7.3 except `walk` (see [`Camera::walk`]).
    /// `top, front, back, left, right` are orthographic and fitted tightly;
    /// `front` looks north from the south side, `right` looks west from the
    /// east side. `iso_ne` .. `iso_sw` are orthographic axonometrics at
    /// elevation 35.264 degrees; `ne` means the eye is north-east of the model.
    pub fn preset(name: &str, bb: &BBox, aspect: f64) -> Option<Camera> {
        const ISO_EL: f64 = 35.264_389_682_754_654;
        let z = [0.0, 0.0, 1.0];
        Some(match name {
            "top" => Camera::ortho_fit(bb, [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], aspect),
            "front" => Camera::ortho_fit(bb, [0.0, -1.0, 0.0], z, aspect),
            "back" => Camera::ortho_fit(bb, [0.0, 1.0, 0.0], z, aspect),
            "left" => Camera::ortho_fit(bb, [-1.0, 0.0, 0.0], z, aspect),
            "right" => Camera::ortho_fit(bb, [1.0, 0.0, 0.0], z, aspect),
            "iso_ne" | "iso_se" | "iso_sw" | "iso_nw" => {
                let az = match name {
                    "iso_ne" => 45.0,
                    "iso_se" => 135.0,
                    "iso_sw" => 225.0,
                    _ => 315.0,
                };
                let (a, e) = (f64::to_radians(az), f64::to_radians(ISO_EL));
                let dir = [a.sin() * e.cos(), a.cos() * e.cos(), e.sin()];
                Camera::ortho_fit(bb, dir, z, aspect)
            }
            _ => return None,
        })
    }

    /// Eye at human height (spec 7.3 `walk`): `at` = (x, y) in metres, the
    /// eye is 1.6 m above `floor_z`; `azimuth_deg` as in [`Camera::orbit`]
    /// but for the viewing direction (0 = looking north, 90 = looking east).
    pub fn walk(bb: &BBox, at: [f64; 2], floor_z: f64, azimuth_deg: f64, fov_deg: f64) -> Camera {
        let a = azimuth_deg.to_radians();
        let eye = [at[0], at[1], floor_z + 1.6];
        let fwd = [a.sin(), a.cos(), 0.0];
        Camera {
            eye,
            target: add(eye, fwd),
            up: [0.0, 0.0, 1.0],
            fov_deg: fov_deg.clamp(20.0, 120.0),
            ortho_height: None,
            near: 0.05,
            far: (len(sub(bb.hi, bb.lo)) * 2.0).max(50.0),
        }
    }

    /// Choose `near` / `far` so that `bb` is inside (for cameras given by the
    /// caller, who names an eye and a target but no clip distances).
    pub fn near_far_for(&mut self, bb: &BBox) {
        let mut dmin = f64::MAX;
        let mut dmax = f64::MIN;
        let f = self.basis().f;
        for p in bb.corners() {
            let d = dot(sub(p, self.eye), f);
            dmin = dmin.min(d);
            dmax = dmax.max(d);
        }
        let rad = bb.radius();
        self.far = (dmax + 0.05 * rad).max(1.0);
        self.near = if self.is_ortho() {
            (dmin - 0.05 * rad).max(1e-3)
        } else {
            (dmin * 0.5).clamp(0.01, 0.1 * rad.max(0.1))
        };
        if self.far <= self.near {
            self.far = self.near + 1.0;
        }
    }
}

/// World -> pixels. Pixel `(i, j)` has its centre at `(i + 0.5, j + 0.5)`;
/// `y` grows downwards.
pub struct Projector {
    pub eye: V3,
    pub b: Basis,
    pub w: f64,
    pub h: f64,
    pub near: f64,
    ortho: bool,
    /// perspective: tan(fov / 2); orthographic: half height in metres.
    k: f64,
    aspect: f64,
}

impl Projector {
    pub fn new(cam: &Camera, w: usize, h: usize) -> Projector {
        let aspect = w as f64 / h.max(1) as f64;
        let (ortho, k) = match cam.ortho_height {
            Some(oh) => (true, 0.5 * oh.max(1e-9)),
            None => (false, (cam.fov_deg.clamp(1.0, 170.0).to_radians() * 0.5).tan()),
        };
        Projector {
            eye: cam.eye,
            b: cam.basis(),
            w: w as f64,
            h: h as f64,
            near: cam.near.max(1e-6),
            ortho,
            k,
            aspect,
        }
    }

    pub fn is_ortho(&self) -> bool {
        self.ortho
    }

    /// World point -> camera space `(right, up, depth)`; depth > 0 is in front.
    pub fn to_cam(&self, p: V3) -> V3 {
        let q = sub(p, self.eye);
        [dot(q, self.b.r), dot(q, self.b.u), dot(q, self.b.f)]
    }

    /// Camera-space point (depth >= near) -> `(sx, sy, key)`. `key` grows
    /// towards the camera and is linear in screen space (1/z for perspective,
    /// -z for orthographic), so it can be interpolated across a triangle.
    pub fn to_screen(&self, c: V3) -> (f64, f64, f64) {
        if self.ortho {
            let nx = c[0] / (self.k * self.aspect);
            let ny = c[1] / self.k;
            ((nx * 0.5 + 0.5) * self.w, (0.5 - ny * 0.5) * self.h, -c[2])
        } else {
            let z = c[2].max(1e-9);
            let nx = c[0] / (z * self.k * self.aspect);
            let ny = c[1] / (z * self.k);
            ((nx * 0.5 + 0.5) * self.w, (0.5 - ny * 0.5) * self.h, 1.0 / z)
        }
    }

    /// World point -> `(sx, sy)` or `None` behind the camera.
    pub fn pixel_of(&self, p: V3) -> Option<(f64, f64)> {
        let c = self.to_cam(p);
        if c[2] < self.near {
            return None;
        }
        let (x, y, _) = self.to_screen(c);
        Some((x, y))
    }

    /// Unit vector from the eye towards the world point `p`.
    pub fn view_dir(&self, p: V3) -> V3 {
        if self.ortho {
            self.b.f
        } else {
            normalize(sub(p, self.eye))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_box() -> BBox {
        BBox { lo: [0.0, 0.0, 0.0], hi: [10.0, 6.0, 3.0] }
    }

    #[test]
    fn top_view_has_north_up_and_east_right() {
        let cam = Camera::preset("top", &unit_box(), 4.0 / 3.0).unwrap();
        let p = Projector::new(&cam, 800, 600);
        let c = unit_box().centre();
        let (cx, cy) = p.pixel_of(c).unwrap();
        assert!((cx - 400.0).abs() < 1e-6 && (cy - 300.0).abs() < 1e-6);
        let (ex, _) = p.pixel_of([c[0] + 1.0, c[1], c[2]]).unwrap();
        let (_, ny) = p.pixel_of([c[0], c[1] + 1.0, c[2]]).unwrap();
        assert!(ex > cx, "east is to the right");
        assert!(ny < cy, "north is up (smaller y)");
    }

    #[test]
    fn front_view_looks_north_from_the_south() {
        let cam = Camera::preset("front", &unit_box(), 4.0 / 3.0).unwrap();
        assert!(cam.eye[1] < unit_box().lo[1], "eye is south of the box");
        let p = Projector::new(&cam, 800, 600);
        let c = unit_box().centre();
        let (_, top) = p.pixel_of([c[0], c[1], 3.0]).unwrap();
        let (_, bottom) = p.pixel_of([c[0], c[1], 0.0]).unwrap();
        assert!(top < bottom, "up is up");
    }

    #[test]
    fn presets_fit_the_box_with_an_eight_percent_margin() {
        let bb = unit_box();
        for name in ["top", "front", "back", "left", "right", "iso_ne", "iso_nw", "iso_se", "iso_sw"] {
            let cam = Camera::preset(name, &bb, 4.0 / 3.0).unwrap();
            let p = Projector::new(&cam, 1024, 768);
            let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for c in bb.corners() {
                let (x, y) = p.pixel_of(c).unwrap();
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
            assert!(x0 >= 0.0 && y0 >= 0.0 && x1 <= 1024.0 && y1 <= 768.0, "{name} inside");
            // the binding axis leaves exactly 4 % on each side
            let fill = ((x1 - x0) / 1024.0).max((y1 - y0) / 768.0);
            assert!((fill - 1.0 / 1.08).abs() < 1e-6, "{name}: fill {fill}");
        }
        assert!(Camera::preset("nope", &bb, 1.0).is_none());
    }

    #[test]
    fn iso_cameras_sit_in_the_named_quadrant() {
        let bb = unit_box();
        let c = bb.centre();
        for (name, sx, sy) in [("iso_ne", 1.0, 1.0), ("iso_nw", -1.0, 1.0), ("iso_se", 1.0, -1.0), ("iso_sw", -1.0, -1.0)] {
            let cam = Camera::preset(name, &bb, 1.0).unwrap();
            assert!((cam.eye[0] - c[0]) * sx > 0.0 && (cam.eye[1] - c[1]) * sy > 0.0, "{name}");
            assert!(cam.eye[2] > c[2]);
        }
    }

    #[test]
    fn orbit_ortho_keeps_one_scale() {
        let bb = unit_box();
        let heights: Vec<f64> = (0..12)
            .map(|i| Camera::orbit(&bb, i as f64 * 30.0, 30.0, true, 0.0).ortho_height.unwrap())
            .collect();
        assert!(heights.windows(2).all(|w| (w[0] - w[1]).abs() < 1e-12));
    }

    #[test]
    fn walk_looks_along_the_azimuth() {
        let cam = Camera::walk(&unit_box(), [2.0, 2.0], 0.0, 90.0, 70.0);
        let b = cam.basis();
        assert!((b.f[0] - 1.0).abs() < 1e-9, "azimuth 90 looks east");
        assert!((cam.eye[2] - 1.6).abs() < 1e-12);
    }

    #[test]
    fn perspective_depth_key_grows_towards_the_camera() {
        let cam = Camera::orbit(&unit_box(), 45.0, 30.0, false, 50.0);
        let p = Projector::new(&cam, 640, 480);
        let near = p.to_screen(p.to_cam(add(cam.eye, scale(p.b.f, 2.0)))).2;
        let far = p.to_screen(p.to_cam(add(cam.eye, scale(p.b.f, 20.0)))).2;
        assert!(near > far);
    }
}
