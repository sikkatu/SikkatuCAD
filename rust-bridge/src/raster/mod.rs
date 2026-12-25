// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! CPU rasteriser (spec 7.1 / 7.2): triangles into an RGB buffer, a depth
//! buffer and an id buffer (`u32` per pixel, 0 = background). Flat shading by
//! the face normal with one directional light and an ambient term, outlines
//! where the id or the normal changes, a section plane whose cut faces are
//! painted in one colour, line segments for drawings.
pub mod camera;
pub mod clip;
pub mod png;

use camera::{cross, dot, normalize, sub, Camera, Projector, V3};
use clip::{clip_poly, clip_segment, Cuts, Section};
use png::Canvas;

use crate::render_scene::RenderScene;

/// How one draw is painted in this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub rgb: [u8; 3],
    /// 1 = opaque. Less than 1 is "screen door" transparency (see `BAYER`).
    pub alpha: f32,
    pub visible: bool,
    /// Colour of this draw's cut faces; `None` = `RenderOpt::cap_rgb`.
    pub cap: Option<[u8; 3]>,
    /// The colour stands for something in a legend (a number, a storey): it is shaded a little only, so that it is found
    /// there, and a cut wall is in that colour and not in those of its layers.
    pub meant: bool,
    /// Only a shadow of the element: it is seen through, is no answer to "what is under this pixel" and hides nothing.
    pub pale: bool,
}

impl Style {
    pub fn solid(rgb: [u8; 3]) -> Style {
        Style { rgb, alpha: 1.0, visible: true, cap: None, meant: false, pale: false }
    }
}

#[derive(Clone, Debug)]
pub struct RenderOpt {
    pub width: usize,
    pub height: usize,
    pub background: [u8; 3],
    /// The planes that cut the model; what is on the kept side of every one of them is drawn.
    pub sections: Vec<Section>,
    pub cap_rgb: [u8; 3],
    pub outlines: bool,
    /// Lines of a drawing are drawn as thick as their weight says (`Draw::lw`, in steps of the default 0.25 mm: a
    /// line of 0.5 mm is two pixels wide). Off: every line is one pixel, as it always was.
    pub lineweights: bool,
}

impl RenderOpt {
    pub fn new(width: usize, height: usize) -> RenderOpt {
        RenderOpt {
            width,
            height,
            background: [0xEE, 0xF1, 0xF5],
            sections: Vec::new(),
            cap_rgb: [0x2B, 0x2F, 0x38],
            outlines: true,
            lineweights: false,
        }
    }
}

pub struct Frame {
    pub canvas: Canvas,
    /// How near the pixels are, larger is nearer (`Projector::to_screen`); minus infinity is the background.
    pub depth: Vec<f32>,
    /// `width * height` ids, row-major, 0 = background, `i + 1` = `scene.draws[i]`.
    pub ids: Vec<u32>,
    /// Draws that were asked to be drawn (`Style::visible`).
    pub submitted: usize,
    /// Distinct ids present in `ids`.
    pub visible: usize,
}

/// 4x4 ordered-dither thresholds 0..15: a pixel of a draw with opacity `a`
/// is painted when `a * 16 > threshold`.
const BAYER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// Light direction towards the light, in camera space (right, up, forward):
/// from the upper left, behind the viewer.
const LIGHT: [f64; 3] = [-0.35, 0.55, -0.76];

struct Target<'a> {
    w: usize,
    h: usize,
    rgb: &'a mut [u8],
    depth: &'a mut [f32],
    ids: &'a mut [u32],
    nrm: &'a mut [[i8; 3]],
    /// Room for [`Target::face`], kept from one face to the next: a model has a million of them.
    room: (Vec<V3>, Vec<V3>, Vec<(f64, f64, f64)>),
}

struct Paint {
    rgb: [u8; 3],
    alpha: f32,
    id: u32,
    normal: [i8; 3],
}

impl Target<'_> {
    /// Rasterise a flat convex polygon of the world: what is behind the eye goes, the rest is a fan of triangles.
    fn face(&mut self, poly: &[V3], proj: &Projector, p: &Paint) {
        if poly.len() < 3 {
            return;
        }
        let (mut cam, mut near, mut on_screen) = std::mem::take(&mut self.room);
        cam.clear();
        cam.extend(poly.iter().map(|q| proj.to_cam(*q)));
        clip_poly(&cam, |q| q[2] - proj.near, &mut near);
        on_screen.clear();
        on_screen.extend(near.iter().map(|q| proj.to_screen(*q)));
        for k in 1..on_screen.len().saturating_sub(1) {
            self.triangle([on_screen[0], on_screen[k], on_screen[k + 1]], p);
        }
        self.room = (cam, near, on_screen);
    }

    /// Rasterise one screen-space triangle `(x, y, key)` with the z-buffer.
    fn triangle(&mut self, s: [(f64, f64, f64); 3], p: &Paint) {
        let [(x0, y0, k0), (x1, y1, k1), (x2, y2, k2)] = s;
        let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
        if area.abs() < 1e-12 || !area.is_finite() {
            return;
        }
        let minx = (x0.min(x1).min(x2) - 0.5).ceil().max(0.0) as i64;
        let maxx = (x0.max(x1).max(x2) - 0.5).floor().min(self.w as f64 - 1.0) as i64;
        let miny = (y0.min(y1).min(y2) - 0.5).ceil().max(0.0) as i64;
        let maxy = (y0.max(y1).max(y2) - 0.5).floor().min(self.h as f64 - 1.0) as i64;
        if minx > maxx || miny > maxy {
            return;
        }
        let inv = 1.0 / area;
        for py in miny..=maxy {
            let cy = py as f64 + 0.5;
            for px in minx..=maxx {
                let cx = px as f64 + 0.5;
                let w0 = ((x1 - cx) * (y2 - cy) - (x2 - cx) * (y1 - cy)) * inv;
                let w1 = ((x2 - cx) * (y0 - cy) - (x0 - cx) * (y2 - cy)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                    continue;
                }
                if p.alpha < 1.0 && (p.alpha * 16.0) <= BAYER[((py & 3) * 4 + (px & 3)) as usize] as f32 {
                    continue;
                }
                let key = (w0 * k0 + w1 * k1 + w2 * k2) as f32;
                let i = py as usize * self.w + px as usize;
                if key > self.depth[i] {
                    self.depth[i] = key;
                    self.ids[i] = p.id;
                    self.nrm[i] = p.normal;
                    self.rgb[3 * i..3 * i + 3].copy_from_slice(&p.rgb);
                }
            }
        }
    }

    /// A line `width` pixels wide: parallel one-pixel lines side by side across the direction of the line.
    fn thick_line(&mut self, a: (f64, f64, f64), b: (f64, f64, f64), width: usize, p: &Paint) {
        if width <= 1 {
            return self.line(a, b, p);
        }
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-9 || !len.is_finite() {
            return self.line(a, b, p);
        }
        let (nx, ny) = (-dy / len, dx / len);
        for i in 0..width {
            let off = i as f64 - (width as f64 - 1.0) / 2.0;
            self.line((a.0 + nx * off, a.1 + ny * off, a.2), (b.0 + nx * off, b.1 + ny * off, b.2), p);
        }
    }

    /// One-pixel line; wins depth ties against surfaces (drawings put lines
    /// on top of filled faces in the same plane).
    fn line(&mut self, a: (f64, f64, f64), b: (f64, f64, f64), p: &Paint) {
        let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().clamp(1.0, 20_000.0) as usize;
        for s in 0..=n {
            let t = s as f64 / n as f64;
            let (x, y, k) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
            let (px, py) = (x.floor() as i64, y.floor() as i64);
            if px < 0 || py < 0 || px >= self.w as i64 || py >= self.h as i64 {
                continue;
            }
            let i = py as usize * self.w + px as usize;
            let key = k as f32;
            let bias = 1e-6 * (1.0 + key.abs());
            if key + bias >= self.depth[i] {
                self.depth[i] = key;
                self.ids[i] = p.id;
                self.nrm[i] = [0, 0, 0];
                self.rgb[3 * i..3 * i + 3].copy_from_slice(&p.rgb);
            }
        }
    }
}

/// The shortest period of a dash pattern that is drawn, in pixels: a pattern that would come out smaller is enlarged,
/// so a dashed line never looks solid (the screen's `LinePattern.MIN_PERIOD_PX`).
pub const MIN_DASH_PERIOD_PX: f64 = 14.0;
/// A bar whose radius is less than so many pixels is drawn as a line.
const THIN_PX: f64 = 1.3;
/// A dot of a pattern, in pixels.
pub const DOT_PX: f64 = 2.0;

/// С24: a linetype pattern in drawing units (positive dash, negative gap, zero dot) as (on, length in pixels) runs at
/// `per_unit` pixels a unit, by the rule of the screen (`LinePattern.intervals`): neighbours of the same kind join, a
/// period under [`MIN_DASH_PERIOD_PX`] is enlarged, a dot is [`DOT_PX`]. `None`: the line is solid (no pattern, no
/// gap or no dash in it, or no length).
pub fn dash_px(pattern: &[f64], per_unit: f64) -> Option<Vec<(bool, f64)>> {
    if pattern.is_empty() || !per_unit.is_finite() || per_unit <= 0.0 {
        return None;
    }
    let total: f64 = pattern.iter().map(|e| e.abs()).sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let k = per_unit.max(MIN_DASH_PERIOD_PX / total);
    let mut parts: Vec<(bool, f64)> = Vec::new();
    for e in pattern {
        let on = *e >= 0.0;
        let len = if *e == 0.0 { DOT_PX } else { e.abs() * k };
        if !(len > 0.0) || !len.is_finite() {
            continue;
        }
        match parts.last_mut() {
            Some(last) if last.0 == on => last.1 += len,
            _ => parts.push((on, len)),
        }
    }
    if !parts.iter().any(|p| p.0) || !parts.iter().any(|p| !p.0) {
        return None;
    }
    Some(parts)
}

/// The dashes of a segment `len` pixels long: `(from, to)` along it, the pattern going on from `phase` (pixels into
/// the pattern) and `phase` left where the segment ends, for the next segment of the same line.
pub fn dash_runs(len: f64, runs: &[(bool, f64)], phase: &mut f64) -> Vec<(f64, f64)> {
    let period: f64 = runs.iter().map(|r| r.1).sum();
    let mut out = Vec::new();
    if !(period > 0.0) || !len.is_finite() || len <= 0.0 {
        return out;
    }
    // a very long segment of a very fine pattern: past this many dashes it is drawn solid
    if len / period > 20_000.0 {
        out.push((0.0, len));
        *phase = (*phase + len) % period;
        return out;
    }
    let mut p = phase.rem_euclid(period);
    let mut i = 0;
    while p >= runs[i].1 {
        p -= runs[i].1;
        i = (i + 1) % runs.len();
    }
    let mut u = 0.0;
    while u < len {
        let left = runs[i].1 - p;
        let end = (u + left).min(len);
        if runs[i].0 {
            out.push((u, end));
        }
        if u + left > len {
            p += len - u;
            u = len;
        } else {
            u += left;
            p = 0.0;
            i = (i + 1) % runs.len();
        }
    }
    let mut acc: f64 = runs[..i].iter().map(|r| r.1).sum();
    acc += p;
    *phase = acc;
    out
}

/// Pixels a line of weight `lw` (1/100 mm) is drawn with: the default 0.25 mm and anything lighter is one pixel, every
/// further 0.25 mm adds one, up to eight.
pub fn line_width_px(lw: u16) -> usize {
    ((lw as f64 / 25.0).round() as usize).clamp(1, 8)
}

fn shade(rgb: [u8; 3], k: f64) -> [u8; 3] {
    let f = |c: u8| ((c as f64) * k).round().clamp(0.0, 255.0) as u8;
    [f(rgb[0]), f(rgb[1]), f(rgb[2])]
}

fn pack_normal(n: V3) -> [i8; 3] {
    [(n[0] * 127.0).round() as i8, (n[1] * 127.0).round() as i8, (n[2] * 127.0).round() as i8]
}

/// Render `scene` with one `Style` per draw (same order as `scene.draws`).
pub fn render(scene: &RenderScene, styles: &[Style], cam: &Camera, opt: &RenderOpt) -> Frame {
    assert_eq!(styles.len(), scene.draws.len(), "one style per draw");
    let (w, h) = (opt.width.max(1), opt.height.max(1));
    let mut canvas = Canvas::new(w, h, opt.background);
    let mut depth = vec![f32::NEG_INFINITY; w * h];
    let mut ids = vec![0u32; w * h];
    let mut nrm = vec![[0i8; 3]; w * h];
    let proj = Projector::new(cam, w, h);
    let light = normalize(LIGHT);
    let near = proj.near;
    let cuts = Cuts::new(&opt.sections, |s| if proj.is_ortho() { dot(s.normal, proj.b.f) } else { s.depth(proj.eye) });
    // Normals of cap pixels for the outline pass: those of the cut planes, in camera space
    // (packed like every other normal, i.e. scaled to +-127 - an unscaled unit vector
    // would make the outline pass see an "edge" at every cap pixel).
    let cap_normals: Vec<[i8; 3]> =
        cuts.planes().iter().map(|s| pack_normal([dot(s.normal, proj.b.r), dot(s.normal, proj.b.u), dot(s.normal, proj.b.f)])).collect();
    let mut submitted = 0usize;
    {
        let mut t = Target { w, h, rgb: &mut canvas.rgb, depth: &mut depth, ids: &mut ids, nrm: &mut nrm, room: Default::default() };
        let mut poly: Vec<V3> = Vec::with_capacity(4);
        let mut cut: Vec<V3> = Vec::with_capacity(4);
        let mut world: Vec<V3> = Vec::new();
        for (di, d) in scene.draws.iter().enumerate() {
            let st = &styles[di];
            if !st.visible || st.pale {
                continue;
            }
            submitted += 1;
            if cuts.removes_box(d.bbox.lo, d.bbox.hi) {
                continue;
            }
            let id = di as u32 + 1;
            // bars that are about as thin as a pixel are lines: as bodies they fall apart into dots
            if d.sides > 0 {
                let thick = |at: V3, r: f64| {
                    let side = [0, 1, 2].map(|k| at[k] + proj.b.r[k] * r);
                    let (a, b) = (proj.to_cam(at), proj.to_cam(side));
                    if a[2] < near || b[2] < near { f64::MAX } else { let (x, y) = (proj.to_screen(a), proj.to_screen(b)); (x.0 - y.0).hypot(x.1 - y.1) }
                };
                let axes = d.bar_axes();
                if axes.iter().all(|(a, b, r)| thick(*a, *r).min(thick(*b, *r)) < THIN_PX) {
                    let paint = Paint { rgb: st.rgb, alpha: 1.0, id, normal: [0, 0, 0] };
                    for (a, b, r) in axes {
                        let Some((a, b)) = cuts.clip_line(a, b) else { continue };
                        let Some((ca, cb)) = clip_segment(proj.to_cam(a), proj.to_cam(b), |q| q[2] - near) else { continue };
                        let width = if thick(a, r).min(thick(b, r)) > 0.75 { 2 } else { 1 };
                        t.thick_line(proj.to_screen(ca), proj.to_screen(cb), width, &paint);
                    }
                    continue;
                }
            }
            if d.triangle_count() > 0 {
                world.clear();
                world.extend((0..d.pos.len() / 3).map(|v| d.world_vertex(v)));
                for tri in d.idx.chunks_exact(3) {
                    let (Some(&a), Some(&b), Some(&c)) = (
                        world.get(tri[0] as usize),
                        world.get(tri[1] as usize),
                        world.get(tri[2] as usize),
                    ) else {
                        continue;
                    };
                    let mut n = cross(sub(b, a), sub(c, a));
                    let nl = dot(n, n).sqrt();
                    if nl < 1e-14 || !nl.is_finite() {
                        continue;
                    }
                    n = [n[0] / nl, n[1] / nl, n[2] / nl];
                    if d.flip {
                        n = [-n[0], -n[1], -n[2]];
                    }
                    let centroid = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0];
                    let front = dot(n, proj.view_dir(centroid)) < 0.0;
                    if !front && d.closed {
                        // The inside of a solid is seen only where a cut opens it.
                        for (i, sec) in cuts.planes().iter().enumerate() {
                            cuts.clip(&[a, b, c], &mut poly);
                            cuts.seen_through(i, &poly, &mut cut);
                            if cut.len() < 3 {
                                continue;
                            }
                            // C14.2: the layers of a wall as bands. The visible back face is moved along the rays of
                            // the eye onto the cut plane (a map of the plane: lines stay lines), where the bands are cut out
                            // of it and painted each in its colour.
                            if let (Some(bd), false) = (&d.bands, st.meant) {
                                let mut flat: Vec<V3> = Vec::new();
                                for p in cut.iter() {
                                    let v = proj.view_dir(*p);
                                    let (d0, d1) = (sec.depth(*p), sec.depth([p[0] + v[0], p[1] + v[1], p[2] + v[2]]));
                                    let t = if (d1 - d0).abs() > 1e-12 { -d0 / (d1 - d0) } else { 0.0 };
                                    flat.push([p[0] + v[0] * t, p[1] + v[1] * t, p[2] + v[2] * t]);
                                }
                                let s_of = |p: V3| p[0] * bd.normal[0] + p[1] * bd.normal[1] + p[2] * bd.normal[2];
                                let mut band = Vec::new();
                                let mut part = Vec::new();
                                for (k, colour) in bd.rgb.iter().enumerate() {
                                    let (e0, e1) = (bd.edges[k], bd.edges[k + 1]);
                                    clip_poly(&flat, |p| s_of(p) - e0, &mut band);
                                    if band.len() < 3 {
                                        continue;
                                    }
                                    clip_poly(&band, |p| e1 - s_of(p), &mut part);
                                    if part.len() < 3 {
                                        continue;
                                    }
                                    t.face(&part, &proj, &Paint { rgb: *colour, alpha: st.alpha, id, normal: cap_normals[i] });
                                }
                                continue;
                            }
                            t.face(&cut, &proj, &Paint { rgb: st.cap.unwrap_or(opt.cap_rgb), alpha: st.alpha, id, normal: cap_normals[i] });
                        }
                        continue;
                    }
                    let nf = if front { n } else { [-n[0], -n[1], -n[2]] };
                    let nc = [dot(nf, proj.b.r), dot(nf, proj.b.u), dot(nf, proj.b.f)];
                    let lit = dot(nc, light).max(0.0);
                    let rgb = shade(st.rgb, if st.meant { 0.76 + 0.24 * lit } else { (0.38 + 0.62 * lit) * 1.08 });
                    cuts.clip(&[a, b, c], &mut cut);
                    t.face(&cut, &proj, &Paint { rgb, alpha: st.alpha, id, normal: pack_normal(nc) });
                }
            }
            if d.segment_count() > 0 {
                let paint = Paint { rgb: st.rgb, alpha: 1.0, id, normal: [0, 0, 0] };
                // С24: a dashed line runs its pattern on across the corners of its segments, as a path on the screen
                let mut phase = 0.0f64;
                let mut last_end: Option<V3> = None;
                for sidx in 0..d.segment_count() {
                    let (mut a, mut b) = d.world_segment(sidx);
                    let joined = last_end.is_some_and(|e| {
                        let g = [e[0] - a[0], e[1] - a[1], e[2] - a[2]];
                        dot(g, g) <= 1e-12 * (1.0 + dot(a, a))
                    });
                    if !joined {
                        phase = 0.0;
                    }
                    last_end = Some(b);
                    match cuts.clip_line(a, b) {
                        Some((x, y)) => {
                            a = x;
                            b = y;
                        }
                        None => continue,
                    }
                    let (ca, cb) = (proj.to_cam(a), proj.to_cam(b));
                    let Some((ca, cb)) = clip_segment(ca, cb, |q| q[2] - near) else { continue };
                    let width = if opt.lineweights { line_width_px(d.lw) } else { 1 };
                    let (sa, sb) = (proj.to_screen(ca), proj.to_screen(cb));
                    match d.dash.as_deref() {
                        None => t.thick_line(sa, sb, width, &paint),
                        Some(pattern) => {
                            let world = {
                                let g = [cb[0] - ca[0], cb[1] - ca[1], cb[2] - ca[2]];
                                dot(g, g).sqrt()
                            };
                            let px = ((sb.0 - sa.0).powi(2) + (sb.1 - sa.1).powi(2)).sqrt();
                            let per_unit = if world > 1e-12 { px / world } else { 0.0 };
                            match dash_px(pattern, per_unit) {
                                None => t.thick_line(sa, sb, width, &paint),
                                Some(runs) => {
                                    let at = |u: f64| {
                                        let k = if px > 1e-12 { u / px } else { 0.0 };
                                        (sa.0 + (sb.0 - sa.0) * k, sa.1 + (sb.1 - sa.1) * k, sa.2 + (sb.2 - sa.2) * k)
                                    };
                                    for (u0, u1) in dash_runs(px, &runs, &mut phase) {
                                        t.thick_line(at(u0), at(u1), width, &paint);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if opt.outlines {
        outline_pass(&mut canvas, &depth, &ids, &nrm);
    }
    let mut seen = vec![false; scene.draws.len() + 1];
    for id in &ids {
        seen[*id as usize] = true;
    }
    let visible = seen.iter().skip(1).filter(|s| **s).count();
    Frame { canvas, depth, ids, submitted, visible }
}

/// Darken the pixel on one side of every id change and of every sharp
/// normal change (> ~30 degrees) between neighbours.
fn outline_pass(canvas: &mut Canvas, depth: &[f32], ids: &[u32], nrm: &[[i8; 3]]) {
    let (w, h) = (canvas.w, canvas.h);
    let mut mark = vec![false; w * h];
    let cos_limit = 0.86 * 127.0 * 127.0;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                if nx >= w || ny >= h {
                    continue;
                }
                let j = ny * w + nx;
                let (a, b) = (nrm[i], nrm[j]);
                let line_involved = (ids[i] != 0 && a == [0, 0, 0]) || (ids[j] != 0 && b == [0, 0, 0]);
                if line_involved {
                    continue;
                }
                let edge = if ids[i] != ids[j] {
                    true
                } else if ids[i] == 0 {
                    false
                } else {
                    let d = a[0] as f32 * b[0] as f32 + a[1] as f32 * b[1] as f32 + a[2] as f32 * b[2] as f32;
                    d < cos_limit
                };
                if !edge {
                    continue;
                }
                // Background pair: mark the object pixel. Two objects: mark the farther one. (The depth buffer keeps
                // the larger value for the nearer object, so "i when it is not deeper" is right even though it reads
                // like the branch before it.)
                #[allow(clippy::if_same_then_else)]
                let pick = if ids[i] == 0 {
                    j
                } else if ids[j] == 0 {
                    i
                } else if depth[i] <= depth[j] {
                    i
                } else {
                    j
                };
                mark[pick] = true;
            }
        }
    }
    for (i, m) in mark.iter().enumerate() {
        if *m {
            for k in 0..3 {
                canvas.rgb[3 * i + k] = (canvas.rgb[3 * i + k] as f32 * 0.42) as u8;
            }
        }
    }
}

/// Share of pixels (0..=1) that differ between two equally sized frames.
pub fn pixel_difference(a: &Canvas, b: &Canvas) -> f64 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let n = a.w * a.h;
    let diff = (0..n).filter(|i| a.rgb[3 * i..3 * i + 3] != b.rgb[3 * i..3 * i + 3]).count();
    diff as f64 / n.max(1) as f64
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_scene::{Draw, Info, SceneKind};
    use camera::BBox;

    fn cube(lo: V3, hi: V3, flip_winding: bool) -> Draw {
        let (x0, y0, z0, x1, y1, z1) = (lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]);
        let pos: Vec<f32> = [
            [x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0],
            [x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1],
        ]
        .iter()
        .flat_map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
        .collect();
        // outward (counter-clockwise seen from outside)
        let mut idx: Vec<u32> = vec![
            0, 2, 1, 0, 3, 2, // bottom
            4, 5, 6, 4, 6, 7, // top
            0, 1, 5, 0, 5, 4, // front (-y)
            1, 2, 6, 1, 6, 5, // right (+x)
            2, 3, 7, 2, 7, 6, // back (+y)
            3, 0, 4, 3, 4, 7, // left (-x)
        ];
        if flip_winding {
            for t in idx.chunks_exact_mut(3) {
                t.swap(1, 2);
            }
        }
        Draw::new(
            None,
            true,
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            [0.0; 3],
            pos,
            idx,
            vec![],
        )
    }

    fn scene_of(draws: Vec<Draw>) -> RenderScene {
        let infos = draws.iter().map(|_| Info::default()).collect();
        RenderScene::new(SceneKind::Ifc, draws, infos)
    }

    fn styles(n: usize, rgb: [u8; 3]) -> Vec<Style> {
        vec![Style::solid(rgb); n]
    }

    #[test]
    fn a_cube_from_the_front_fills_its_silhouette_with_its_id() {
        let s = scene_of(vec![cube([0.0; 3], [2.0, 2.0, 2.0], false)]);
        let cam = Camera::preset("front", &s.bbox, 1.0).unwrap();
        let f = render(&s, &styles(1, [200, 100, 50]), &cam, &RenderOpt::new(100, 100));
        assert_eq!(f.ids[50 * 100 + 50], 1, "centre pixel is the cube");
        assert_eq!(f.ids[2 * 100 + 2], 0, "corner is background");
        assert_eq!(f.visible, 1);
        let filled = f.ids.iter().filter(|i| **i == 1).count();
        // the cube fills 1/1.08 of the height, i.e. ~92 x 92 pixels
        assert!((8200..8700).contains(&filled), "{filled}");
    }

    #[test]
    fn nearer_geometry_hides_farther_geometry() {
        let near = cube([0.0, 0.0, 0.0], [2.0, 1.0, 2.0], false);
        let far = cube([0.0, 3.0, 0.0], [2.0, 4.0, 2.0], false);
        let s = scene_of(vec![far, near]);
        let cam = Camera::preset("front", &s.bbox, 1.0).unwrap();
        let f = render(&s, &styles(2, [180, 180, 180]), &cam, &RenderOpt::new(80, 80));
        assert_eq!(f.ids[40 * 80 + 40], 2, "the cube at y=0..1 is in front of the one at y=3..4");
        assert_eq!(f.visible, 1);
    }

    #[test]
    fn inward_wound_closed_meshes_are_repaired_by_the_signed_volume() {
        let good = cube([0.0; 3], [2.0; 3], false);
        let bad = cube([0.0; 3], [2.0; 3], true);
        assert!(!good.flip);
        assert!(bad.flip, "reversed winding is detected");
        let a = scene_of(vec![good]);
        let b = scene_of(vec![bad]);
        let cam = Camera::preset("iso_ne", &a.bbox, 1.0).unwrap();
        let o = RenderOpt::new(64, 64);
        let fa = render(&a, &styles(1, [90, 160, 90]), &cam, &o);
        let fb = render(&b, &styles(1, [90, 160, 90]), &cam, &o);
        assert_eq!(fa.canvas.rgb, fb.canvas.rgb, "same picture either way");
    }

    #[test]
    fn the_layers_of_a_wall_are_bands_of_its_cut() {
        // a wall 0.4 thick along x: 0.1 of yellow from y = 0, then 0.3 of grey
        let mut w = cube([0.0, 0.0, 0.0], [6.0, 0.4, 2.5], false);
        w.bands = Some(crate::render_scene::Bands { normal: [0.0, 1.0, 0.0], edges: vec![-1e-4, 0.1, 0.4 + 1e-4], rgb: vec![[240, 210, 90], [150, 150, 150]] });
        let s = scene_of(vec![w]);
        let cam = Camera::preset("top", &s.bbox, 1.0).unwrap();
        let mut o = RenderOpt::new(200, 200);
        o.outlines = false;
        o.sections = vec![Section::across(2, 1.2, true)];
        let f = render(&s, &styles(1, [230, 230, 200]), &cam, &o);
        let p = Projector::new(&cam, 200, 200);
        let at = |y: f64| {
            let (px, py) = p.pixel_of([3.0, y, 1.2]).unwrap();
            let i = (py as usize * 200 + px as usize) * 3;
            [f.canvas.rgb[i], f.canvas.rgb[i + 1], f.canvas.rgb[i + 2]]
        };
        assert_eq!(at(0.05), [240, 210, 90], "the first layer");
        assert_eq!(at(0.3), [150, 150, 150], "the second layer");
    }

    #[test]
    fn section_cap_paints_cut_walls_in_the_cap_colour() {
        // a hollow room: four walls as boxes, cut at z = 1.2 and seen from above
        let walls = vec![
            cube([0.0, 0.0, 0.0], [6.0, 0.3, 2.5], false),
            cube([0.0, 5.7, 0.0], [6.0, 6.0, 2.5], false),
            cube([0.0, 0.0, 0.0], [0.3, 6.0, 2.5], false),
            cube([5.7, 0.0, 0.0], [6.0, 6.0, 2.5], false),
        ];
        let s = scene_of(walls);
        let cam = Camera::preset("top", &s.bbox, 1.0).unwrap();
        let mut o = RenderOpt::new(120, 120);
        o.outlines = false;
        o.sections = vec![Section::across(2, 1.2, true)];
        let f = render(&s, &styles(4, [230, 230, 200]), &cam, &o);
        // the middle of the south wall (world y = 0.15) is cap-coloured
        let p = Projector::new(&cam, 120, 120);
        let (px, py) = p.pixel_of([3.0, 0.15, 1.2]).unwrap();
        let i = (py as usize * 120 + px as usize) * 3;
        assert_eq!(&f.canvas.rgb[i..i + 3], &o.cap_rgb, "cut wall = cap colour");
        // the room's interior is background: nothing below the cut but the open air
        let (cx, cy) = p.pixel_of([3.0, 3.0, 1.2]).unwrap();
        assert_eq!(f.ids[cy as usize * 120 + cx as usize], 0, "inside of the room is empty");
        assert_eq!(f.visible, 4);
    }

    #[test]
    fn cut_faces_keep_their_colour_when_outlines_are_on() {
        // regression: cap pixels once carried an unscaled normal and the outline pass
        // darkened every one of them (0.42 x cap colour)
        let s = scene_of(vec![cube([0.0, 0.0, 0.0], [6.0, 6.0, 2.5], false)]);
        let cam = Camera::preset("top", &s.bbox, 1.0).unwrap();
        let mut o = RenderOpt::new(120, 120);
        o.sections = vec![Section::across(2, 1.2, true)];
        let f = render(&s, &styles(1, [230, 230, 200]), &cam, &o);
        let inside = f.canvas.rgb.chunks(3).filter(|p| p == &o.cap_rgb).count();
        assert!(inside > 120 * 120 / 2, "the cut face is painted in the cap colour: {inside} px");
    }

    #[test]
    fn without_a_section_the_walls_show_their_roof_not_the_cap() {
        let s = scene_of(vec![cube([0.0; 3], [4.0, 4.0, 2.0], false)]);
        let cam = Camera::preset("top", &s.bbox, 1.0).unwrap();
        let mut o = RenderOpt::new(60, 60);
        o.outlines = false;
        let f = render(&s, &styles(1, [200, 50, 50]), &cam, &o);
        let i = (30 * 60 + 30) * 3;
        assert_ne!(&f.canvas.rgb[i..i + 3], &o.cap_rgb);
        assert!(f.canvas.rgb[i] > f.canvas.rgb[i + 1], "still reddish");
    }

    #[test]
    fn screen_door_transparency_lets_the_background_object_show() {
        let glass = cube([0.0, 0.0, 0.0], [2.0, 0.2, 2.0], false);
        let behind = cube([0.0, 3.0, 0.0], [2.0, 4.0, 2.0], false);
        let s = scene_of(vec![behind, glass]);
        let cam = Camera::preset("front", &s.bbox, 1.0).unwrap();
        let mut st = styles(2, [200, 200, 200]);
        st[1].alpha = 0.5;
        let mut o = RenderOpt::new(80, 80);
        o.outlines = false;
        let f = render(&s, &st, &cam, &o);
        let (mut front, mut back) = (0, 0);
        for y in 30..50 {
            for x in 30..50 {
                match f.ids[y * 80 + x] {
                    2 => front += 1,
                    1 => back += 1,
                    _ => {}
                }
            }
        }
        assert!(front > 100 && back > 100, "both visible: front {front}, back {back}");
    }

    #[test]
    fn lines_are_drawn_with_their_id_and_survive_near_clipping() {
        let seg = Draw::new(None, false, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3], vec![], vec![],
            vec![-5.0, 0.0, 0.0, 5.0, 0.0, 0.0]);
        let s = scene_of(vec![seg]);
        let cam = Camera::preset("top", &s.bbox, 2.0).unwrap();
        let f = render(&s, &styles(1, [10, 10, 10]), &cam, &RenderOpt::new(100, 50));
        assert!(f.ids.iter().filter(|i| **i == 1).count() >= 80, "a long horizontal line");
        // a perspective camera standing on the line: the part behind the eye is cut off
        let cam2 = Camera { eye: [0.0, 0.0, 0.5], target: [10.0, 0.0, 0.5], up: [0.0, 0.0, 1.0], fov_deg: 60.0, ortho_height: None, near: 0.1, far: 100.0 };
        let f2 = render(&s, &styles(1, [10, 10, 10]), &cam2, &RenderOpt::new(100, 50));
        assert_eq!(f2.visible, 1);
    }

    #[test]
    fn dash_patterns_follow_the_rule_of_the_screen() {
        // SKT_DASHDOT of Sikkatu: 600 dash, 150 gap, a dot, 150 gap; at 0.1 px a millimetre
        let runs = dash_px(&[600.0, -150.0, 0.0, -150.0], 0.1).unwrap();
        assert_eq!(runs, vec![(true, 60.0), (false, 15.0), (true, DOT_PX), (false, 15.0)]);
        // far out the period would be under 14 px: it is enlarged to 14
        let runs = dash_px(&[600.0, -150.0, 0.0, -150.0], 0.001).unwrap();
        let period: f64 = runs.iter().filter(|r| !(r.0 && r.1 == DOT_PX)).map(|r| r.1).sum();
        assert!((period - 14.0).abs() < 1e-9, "{runs:?}");
        // no gap or no dash: solid
        assert!(dash_px(&[5.0], 1.0).is_none());
        assert!(dash_px(&[-5.0], 1.0).is_none());
        assert!(dash_px(&[], 1.0).is_none());
    }

    #[test]
    fn dashes_run_on_across_the_corners() {
        let runs = vec![(true, 10.0), (false, 5.0)];
        let mut phase = 0.0;
        assert_eq!(dash_runs(32.0, &runs, &mut phase), vec![(0.0, 10.0), (15.0, 25.0), (30.0, 32.0)]);
        assert!((phase - 2.0).abs() < 1e-9);
        // the next segment goes on with the 8 px left of that dash
        assert_eq!(dash_runs(20.0, &runs, &mut phase), vec![(0.0, 8.0), (13.0, 20.0)]);
        assert!((phase - 7.0).abs() < 1e-9);
    }

    #[test]
    fn a_dashed_line_leaves_gaps_where_its_pattern_says() {
        // a line 100 px long with dashes of 20 and gaps of 10 (in pixels at 1 unit = 1 px, top view)
        let ident = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mut seg = Draw::new(None, false, ident, [0.0; 3], vec![], vec![], vec![-50.0, 0.0, 0.0, 50.0, 0.0, 0.0]);
        seg.dash = Some(std::sync::Arc::from(&[20.0, -10.0][..]));
        let scene = scene_of(vec![seg]);
        let cam = Camera::preset("top", &scene.bbox, 6.0).unwrap();
        let mut opt = RenderOpt::new(120, 20);
        opt.outlines = false;
        let f = render(&scene, &styles(1, [0, 0, 0]), &cam, &opt);
        let row = (0..20).find(|y| (0..120).any(|x| f.ids[y * 120 + x] == 1)).expect("the line is drawn");
        let on: Vec<bool> = (0..120).map(|x| f.ids[row * 120 + x] == 1).collect();
        let runs: Vec<(bool, usize)> = on.iter().fold(Vec::new(), |mut acc: Vec<(bool, usize)>, b| {
            match acc.last_mut() {
                Some(l) if l.0 == *b => l.1 += 1,
                _ => acc.push((*b, 1)),
            }
            acc
        });
        let dashes = runs.iter().filter(|r| r.0).count();
        let gaps = runs.iter().filter(|r| !r.0).count();
        assert!(dashes >= 3 && gaps >= 2, "dashes and gaps along the line: {runs:?}");
    }

    #[test]
    fn line_weights_make_drawing_lines_thicker_only_when_asked() {
        assert_eq!(line_width_px(0), 1);
        assert_eq!(line_width_px(25), 1);
        assert_eq!(line_width_px(50), 2);
        assert_eq!(line_width_px(100), 4);
        assert_eq!(line_width_px(211), 8);
        assert_eq!(line_width_px(u16::MAX), 8);

        let mut seg = Draw::new(None, false, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3], vec![], vec![],
            vec![-5.0, 0.0, 0.0, 5.0, 0.0, 0.0]);
        seg.lw = 100;
        let s = scene_of(vec![seg]);
        let cam = Camera::preset("top", &s.bbox, 2.0).unwrap();
        let st = styles(1, [10, 10, 10]);
        let thin = render(&s, &st, &cam, &RenderOpt::new(100, 50));
        let mut opt = RenderOpt::new(100, 50);
        opt.lineweights = true;
        let thick = render(&s, &st, &cam, &opt);
        let n = |f: &Frame| f.ids.iter().filter(|i| **i == 1).count();
        assert!(n(&thick) >= 3 * n(&thin), "a 1 mm line is several pixels wide: {} vs {}", n(&thick), n(&thin));
    }

    #[test]
    fn hidden_draws_are_skipped_and_counted_as_not_submitted() {
        let s = scene_of(vec![cube([0.0; 3], [1.0; 3], false), cube([2.0, 0.0, 0.0], [3.0, 1.0, 1.0], false)]);
        let cam = Camera::preset("front", &s.bbox, 1.0).unwrap();
        let mut st = styles(2, [100, 100, 100]);
        st[0].visible = false;
        let f = render(&s, &st, &cam, &RenderOpt::new(60, 60));
        assert_eq!((f.submitted, f.visible), (1, 1));
        assert!(!f.ids.contains(&1));
    }

    #[test]
    fn an_empty_scene_renders_the_background() {
        let s = scene_of(vec![]);
        let bb = BBox { lo: [0.0; 3], hi: [1.0; 3] };
        let cam = Camera::preset("top", &bb, 1.0).unwrap();
        let o = RenderOpt::new(8, 8);
        let f = render(&s, &[], &cam, &o);
        assert!(f.canvas.rgb.chunks(3).all(|p| p == o.background));
        assert_eq!(f.visible, 0);
    }
}
