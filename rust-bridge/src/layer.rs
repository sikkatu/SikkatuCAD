// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What a calculation puts over a model: translucent bodies, solid ones, lines and words, all of them outside of the model
//! and its file. The loads of a house (`ifc_doc/ifc_loads.rs`) and the results of its calculation (`ifc_doc/ifc_results.rs`)
//! are such.
//!
//! The app draws the same triangles with OpenGL ([`Layer::bytes`]) that `view` draws into its picture ([`Layer::paint`]).
use serde_json::Value;

use crate::raster::camera::{add, cross, dot, len, normalize, scale, sub, Camera, Projector, V3};
use crate::raster::png::{text_height, text_width, Canvas};
use crate::raster::Frame;

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub at: V3,
    /// Which thing of the layer it belongs to, counted from 1; 0: none, a finger goes through it.
    pub id: u32,
    pub rgba: [u8; 4],
    /// Metres along a stream; stripes run along it. Below zero: a body without stripes; [`FLAT`]: and without light, so
    /// that its colour is that of the scale from every side.
    pub along: f32,
}

/// A word at a place. Where two would lie over each other the heavier one stays.
#[derive(Clone, Debug)]
pub struct Label {
    pub at: V3,
    pub text: String,
    pub weight: f64,
    /// The same as numbers, for a program that has words of its own.
    pub data: Value,
}

#[derive(Clone, Debug, Default)]
pub struct Layer {
    /// Translucent triangles.
    pub veils: Vec<Vertex>,
    /// Solid triangles.
    pub solids: Vec<Vertex>,
    pub lines: Vec<Vertex>,
    pub labels: Vec<Label>,
    /// What the colours stand for, and what stands over them. A line without a colour is only said.
    pub legend: Vec<(Option<Rgb>, String)>,
    pub heading: String,
    /// What the picture does not say and whoever looks at it has to know: small, under the legend.
    pub notes: Vec<String>,
}

/// See [`Vertex::along`].
pub const FLAT: f32 = -2.0;
/// So long is one stripe of a stream with the gap behind it, metres.
pub const STRIPE: f32 = 0.625;
const TIP: (f64, f64) = (0.055, 0.2);

fn up(p: V3, h: f64) -> V3 {
    [p[0], p[1], p[2] + h]
}

impl Layer {
    fn tri(to: &mut Vec<Vertex>, p: [V3; 3], id: u32, rgba: [u8; 4]) {
        to.extend(p.map(|at| Vertex { at, id, rgba, along: -1.0 }));
    }

    pub fn veil(&mut self, p: [V3; 4], id: u32, rgb: Rgb, a: u8) {
        let c = [rgb[0], rgb[1], rgb[2], a];
        Self::tri(&mut self.veils, [p[0], p[1], p[2]], id, c);
        Self::tri(&mut self.veils, [p[0], p[2], p[3]], id, c);
    }

    pub fn veil3(&mut self, p: [V3; 3], id: u32, rgb: Rgb, a: u8) {
        Self::tri(&mut self.veils, p, id, [rgb[0], rgb[1], rgb[2], a]);
    }

    /// A solid face with a colour at each corner; `flat`: a map, whose colours are read by a scale.
    pub fn face(&mut self, p: &[V3], rgb: &[Rgb], id: u32, flat: bool) {
        let v = |i: usize| Vertex { at: p[i], id, rgba: [rgb[i][0], rgb[i][1], rgb[i][2], 255], along: if flat { FLAT } else { -1.0 } };
        for i in 2..p.len() {
            self.solids.extend([v(0), v(i - 1), v(i)]);
        }
    }

    pub fn line(&mut self, a: V3, b: V3, rgb: Rgb, alpha: u8) {
        self.lines.extend([a, b].map(|at| Vertex { at, id: 0, rgba: [rgb[0], rgb[1], rgb[2], alpha], along: -1.0 }));
    }

    /// An arrow from `a` to `b`.
    pub fn arrow(&mut self, a: V3, b: V3, rgb: Rgb) {
        self.line(a, b, rgb, 255);
        let long = len(sub(b, a));
        if long < 1e-6 {
            return;
        }
        let d = normalize(sub(b, a));
        let x = normalize(cross(d, if d[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] }));
        let y = cross(d, x);
        let k = (long / 0.3).min(1.0);
        let foot = sub(b, scale(d, TIP.1 * k));
        let at = |i: usize| {
            let (s, c) = (std::f64::consts::FRAC_PI_3 * i as f64).sin_cos();
            add(foot, add(scale(x, TIP.0 * k * c), scale(y, TIP.0 * k * s)))
        };
        for i in 0..6 {
            Self::tri(&mut self.solids, [at(i), at(i + 1), b], 0, [rgb[0], rgb[1], rgb[2], 255]);
        }
    }

    /// The space between a contour (with `holes`) lifted by `h0` and by `h1`; the contour may slope.
    pub fn prism(&mut self, ring: &[V3], holes: &[Vec<V3>], h: (f64, f64), id: u32, rgb: Rgb, a: u8) {
        let mut flat: Vec<f64> = Vec::new();
        let mut all: Vec<V3> = Vec::new();
        let mut starts = Vec::new();
        for (i, r) in std::iter::once(ring).chain(holes.iter().map(Vec::as_slice)).enumerate() {
            if i > 0 {
                starts.push(all.len());
            }
            for p in r {
                flat.extend([p[0], p[1]]);
                all.push(*p);
            }
        }
        let c = [rgb[0], rgb[1], rgb[2], a];
        if let Ok(idx) = earcutr::earcut(&flat, &starts, 2) {
            for t in idx.chunks_exact(3) {
                Self::tri(&mut self.veils, [t[0], t[1], t[2]].map(|k| up(all[k], h.1)), id, c);
            }
        }
        for r in std::iter::once(ring).chain(holes.iter().map(Vec::as_slice)) {
            for (i, p) in r.iter().enumerate() {
                let q = r[(i + 1) % r.len()];
                self.veil([up(*p, h.0), up(q, h.0), up(q, h.1), up(*p, h.1)], id, rgb, a);
                self.line(up(*p, h.1), up(q, h.1), rgb, 255);
            }
        }
    }

    /// A stream from `a` to `b`, `r` metres thick (half) at each end, with a colour at each end.
    pub fn stream(&mut self, a: V3, b: V3, r: (f64, f64), rgb: (Rgb, Rgb), id: u32) {
        let long = len(sub(b, a));
        if long < 0.02 {
            return;
        }
        const N: usize = 8;
        let d = normalize(sub(b, a));
        let x = normalize(cross(d, if d[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }));
        let y = cross(d, x);
        let v = |i: usize, end: bool| {
            let (s, c) = (std::f64::consts::TAU * (i % N) as f64 / N as f64).sin_cos();
            let (at, r, k, along) = if end { (b, r.1, rgb.1, long as f32) } else { (a, r.0, rgb.0, 0.0) };
            Vertex { at: add(at, add(scale(x, r * c), scale(y, r * s))), id, rgba: [k[0], k[1], k[2], 255], along }
        };
        for i in 0..N {
            self.solids.extend([v(i, false), v(i, true), v(i + 1, true), v(i, false), v(i + 1, true), v(i + 1, false)]);
        }
    }

    /// For the 3D view of the app, little-endian: `"SKLY"`, u32 version (1), u32 vertices of the solid triangles, of the
    /// translucent ones and of the lines, u32 bytes of a vertex (24), f64[3] the point they are told from (`centre`); then
    /// the vertices in this order: f32[3] position, u32 id, u8[4] colour and opacity, f32 metres along the stream.
    pub fn bytes(&self, centre: V3) -> Vec<u8> {
        let n = self.solids.len() + self.veils.len() + self.lines.len();
        let mut out = Vec::with_capacity(48 + n * 24);
        out.extend_from_slice(b"SKLY");
        for v in [1u32, self.solids.len() as u32, self.veils.len() as u32, self.lines.len() as u32, 24] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for c in centre {
            out.extend_from_slice(&c.to_le_bytes());
        }
        for v in self.solids.iter().chain(&self.veils).chain(&self.lines) {
            for k in 0..3 {
                out.extend_from_slice(&((v.at[k] - centre[k]) as f32).to_le_bytes());
            }
            out.extend_from_slice(&v.id.to_le_bytes());
            out.extend_from_slice(&v.rgba);
            out.extend_from_slice(&v.along.to_le_bytes());
        }
        out
    }

    /// Draws the layer into a picture of the model that is behind and around it. A cut of the model does not cut it.
    pub fn paint(&self, frame: &mut Frame, cam: &Camera) {
        let proj = Projector::new(cam, frame.canvas.w, frame.canvas.h);
        for t in self.solids.chunks_exact(3) {
            let n = normalize(cross(sub(t[1].at, t[0].at), sub(t[2].at, t[0].at)));
            let lit = if t[0].along <= FLAT { 1.0 } else { 0.72 + 0.28 * dot(n, proj.b.f).abs() };
            face(frame, &proj, t, |c, along| {
                let stripe = if along < 0.0 { 0.0 } else { stripe_at(along / STRIPE) * 0.55 };
                (c.map(|x| ((f64::from(x) + (255.0 - f64::from(x)) * f64::from(stripe)) * lit).round() as u8), 1.0)
            }, true);
        }
        for i in far_first(&self.veils, cam.eye[2], |p| proj.to_cam(p)[2]) {
            let t = &self.veils[3 * i..3 * i + 3];
            let a = f32::from(t[0].rgba[3]) / 255.0;
            face(frame, &proj, t, |c, _| (c, a), false);
        }
        for l in self.lines.chunks_exact(2) {
            line(frame, &proj, l[0].at, l[1].at, [l[0].rgba[0], l[0].rgba[1], l[0].rgba[2]], f32::from(l[0].rgba[3]) / 255.0);
        }
    }

    /// The words of the layer over the picture, and what its colours stand for.
    pub fn write(&self, canvas: &mut Canvas, cam: &Camera) {
        const INK: Rgb = [0x1B, 0x1F, 0x27];
        const PAPER: Rgb = [0xFF, 0xFF, 0xFF];
        let k = if canvas.w >= 900 { 2 } else { 1 };
        let proj = Projector::new(cam, canvas.w, canvas.h);
        let (w, h) = (canvas.w as i64, canvas.h as i64);
        let mut taken: Vec<[i64; 4]> = Vec::new();
        // the legend has its corner first
        if canvas.w >= 400 && canvas.h >= 300 && (!self.legend.is_empty() || !self.heading.is_empty()) {
            let (row, small, pad) = (text_height(k) as i64 + 5 * k as i64, text_height(1) as i64 + 4, 5 * k as i64);
            // a long line goes on in the next one
            let most = canvas.w * 2 / 5;
            let lines: Vec<(Option<Rgb>, String)> = std::iter::once((None, self.heading.clone()))
                .filter(|l| !l.1.is_empty())
                .chain(self.legend.iter().cloned())
                .flat_map(|(rgb, text)| wrap(&text, k, most).into_iter().enumerate().map(move |(i, t)| (rgb.filter(|_| i == 0), t)))
                .collect();
            let notes: Vec<String> = self.notes.iter().flat_map(|t| wrap(t, 1, most)).collect();
            let wide = lines.iter().map(|l| text_width(&l.1, k) as i64 + if l.0.is_some() { row } else { 0 }).chain(notes.iter().map(|t| text_width(t, 1) as i64)).max().unwrap_or(0) + 2 * pad;
            let tall = row * lines.len() as i64 + small * notes.len() as i64 + 2 * pad - if notes.is_empty() { 5 * k as i64 } else { 0 };
            let (x, mut y) = (pad, h - tall - pad);
            canvas.fill_rect(x, y, wide, tall, PAPER, 0.88);
            taken.push([x, y, x + wide, y + tall]);
            y += pad;
            for (rgb, text) in &lines {
                if let Some(rgb) = rgb {
                    canvas.fill_rect(x + pad, y - k as i64, row - 3 * k as i64, row - 3 * k as i64, *rgb, 1.0);
                }
                canvas.draw_text(x + pad + if rgb.is_some() { row } else { 0 }, y, text, k, INK, None);
                y += row;
            }
            for text in &notes {
                canvas.draw_text(x + pad, y, text, 1, INK, None);
                y += small;
            }
        }
        let mut order: Vec<&Label> = self.labels.iter().collect();
        order.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        for l in order {
            let Some((x, y)) = proj.pixel_of(l.at) else { continue };
            let (tw, th, pad) = (text_width(&l.text, k) as i64, text_height(k) as i64, 3 * k as i64);
            let (x0, y0) = (x.round() as i64 - tw / 2, y.round() as i64 - th / 2);
            let own = [x0 - pad, y0 - pad, x0 + tw + pad, y0 + th + pad];
            if own[0] < 0 || own[1] < 0 || own[2] > w || own[3] > h || taken.iter().any(|t| t[0] < own[2] && own[0] < t[2] && t[1] < own[3] && own[1] < t[3]) {
                continue;
            }
            taken.push(own);
            canvas.fill_rect(own[0], own[1], own[2] - own[0], own[3] - own[1], PAPER, 0.86);
            canvas.draw_text(x0, y0, &l.text, k, INK, None);
            if taken.len() > 120 {
                break;
            }
        }
    }
}

/// `text` in lines no wider than `most` pixels, broken between words.
fn wrap(text: &str, k: usize, most: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    for word in text.split(' ') {
        let last = &out[out.len() - 1];
        let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if last.is_empty() || text_width(&longer, k) <= most {
            let n = out.len() - 1;
            out[n] = longer;
        } else {
            out.push(word.to_string());
        }
    }
    out
}

/// The numbers of translucent triangles in the order that they are drawn in: what is nearer lies over what is behind it.
/// By their middles alone large ones that lie on each other come out in patches, so what lies flat goes by its height, as
/// it is seen from the eye, and only what stands between two such planes goes by its distance (`deep`).
/// `SceneLayer.farFirst` of the app does the same.
fn far_first(veils: &[Vertex], eye: f64, deep: impl Fn(V3) -> f64) -> Vec<usize> {
    let mm = |z: f64| (z * 1000.0).round() as i64;
    let tris: Vec<(V3, bool)> = veils
        .chunks_exact(3)
        .map(|t| ([0, 1, 2].map(|k| t.iter().map(|v| v.at[k]).sum::<f64>() / 3.0), t.iter().all(|v| mm(v.at[2]) == mm(t[0].at[2]))))
        .collect();
    let mut planes: Vec<i64> = tris.iter().filter(|t| t.1).map(|t| mm(t.0[2])).collect();
    planes.sort_unstable();
    planes.dedup();
    let mut order: Vec<(usize, f64, usize)> = tris
        .iter()
        .enumerate()
        .map(|(i, (m, flat))| {
            let level = 2 * planes.partition_point(|p| *p < mm(m[2])) + usize::from(*flat);
            // from under a plane what is above it is behind it
            (if m[2] <= eye { level } else { 2 * planes.len() + 1 - level }, deep(*m), i)
        })
        .collect();
    order.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    order.into_iter().map(|o| o.2).collect()
}

/// How white a stream is at `t` stripes from its beginning.
fn stripe_at(t: f32) -> f32 {
    let step = |a: f32, b: f32, x: f32| {
        let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    };
    let s = t.rem_euclid(1.0);
    step(0.0, 0.08, s) * (1.0 - step(0.3, 0.42, s))
}

/// One triangle into the picture, where it is nearer than what is there. `ink` tells the colour and the opacity at a pixel;
/// `solid`: what comes behind it later is not seen.
fn face(frame: &mut Frame, proj: &Projector, t: &[Vertex], ink: impl Fn(Rgb, f32) -> (Rgb, f32), solid: bool) {
    let cam = [0, 1, 2].map(|i| proj.to_cam(t[i].at));
    // a layer is looked at from outside: what reaches behind the eye is left out
    if cam.iter().any(|c| c[2] < proj.near) {
        return;
    }
    let s = cam.map(|c| proj.to_screen(c));
    let area = (s[1].0 - s[0].0) * (s[2].1 - s[0].1) - (s[2].0 - s[0].0) * (s[1].1 - s[0].1);
    if area.abs() < 1e-9 || !area.is_finite() {
        return;
    }
    let (w, h) = (frame.canvas.w, frame.canvas.h);
    let span = |a: f64, b: f64, c: f64, most: usize| (((a.min(b).min(c) - 0.5).ceil().max(0.0)) as usize, ((a.max(b).max(c) - 0.5).floor().min(most as f64 - 1.0)) as i64);
    let ((x0, x1), (y0, y1)) = (span(s[0].0, s[1].0, s[2].0, w), span(s[0].1, s[1].1, s[2].1, h));
    for py in y0 as i64..=y1 {
        for px in x0 as i64..=x1 {
            let (cx, cy) = (px as f64 + 0.5, py as f64 + 0.5);
            let a = ((s[1].0 - cx) * (s[2].1 - cy) - (s[2].0 - cx) * (s[1].1 - cy)) / area;
            let b = ((s[2].0 - cx) * (s[0].1 - cy) - (s[0].0 - cx) * (s[2].1 - cy)) / area;
            let k = [a, b, 1.0 - a - b];
            if k.iter().any(|x| *x < -1e-9) {
                continue;
            }
            let key = (0..3).map(|i| k[i] * s[i].2).sum::<f64>() as f32;
            let at = py as usize * w + px as usize;
            if key < frame.depth[at] - 1e-6 * (1.0 + frame.depth[at].abs()) {
                continue;
            }
            let mix = |i: usize| (0..3).map(|j| k[j] * f64::from(t[j].rgba[i])).sum::<f64>().round() as u8;
            let along = (0..3).map(|j| k[j] as f32 * t[j].along).sum();
            let (rgb, alpha) = ink([mix(0), mix(1), mix(2)], along);
            frame.canvas.blend(px, py, rgb, alpha);
            if solid {
                frame.depth[at] = key;
            }
        }
    }
}

fn line(frame: &mut Frame, proj: &Projector, a: V3, b: V3, rgb: Rgb, alpha: f32) {
    let (a, b) = (proj.to_cam(a), proj.to_cam(b));
    if a[2] < proj.near || b[2] < proj.near {
        return;
    }
    let (a, b) = (proj.to_screen(a), proj.to_screen(b));
    let (w, h) = (frame.canvas.w as i64, frame.canvas.h as i64);
    let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil().clamp(1.0, 20_000.0) as usize;
    for s in 0..=n {
        let t = s as f64 / n as f64;
        let (x, y) = ((a.0 + (b.0 - a.0) * t).floor() as i64, (a.1 + (b.1 - a.1) * t).floor() as i64);
        if x < 0 || y < 0 || x >= w || y >= h {
            continue;
        }
        let key = (a.2 + (b.2 - a.2) * t) as f32;
        let there = frame.depth[(y * w + x) as usize];
        if key >= there - 2e-4 * there.abs().max(1e-3) {
            frame.canvas.blend(x, y, rgb, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A floor under two rooms, each with a layer of its own on it: the middle of the large floor is nearer to the eye than
    /// that of the far room, and it lies under it all the same.
    #[test]
    fn a_layer_lies_over_the_one_that_carries_it() {
        let mut l = Layer::default();
        let flat = |x0: f64, x1: f64, z: f64| [[x0, 0.0, z], [x1, 0.0, z], [x1, 4.0, z], [x0, 4.0, z]];
        l.veil(flat(0.0, 10.0, 0.2), 1, [0; 3], 128);
        l.veil(flat(6.0, 10.0, 0.5), 2, [0; 3], 128);
        l.veil(flat(0.0, 6.0, 0.4), 3, [0; 3], 128);
        l.veil([[6.0, 0.0, 0.2], [6.0, 4.0, 0.2], [6.0, 4.0, 0.4], [6.0, 0.0, 0.4]], 4, [0; 3], 128);
        let ids = |eye: V3| -> Vec<u32> { far_first(&l.veils, eye[2], |p| len(sub(p, eye))).into_iter().step_by(2).map(|i| l.veils[3 * i].id).collect() };
        assert_eq!(ids([-8.0, 2.0, 5.0]), [1, 4, 3, 2]);
        assert_eq!(ids([18.0, 2.0, 5.0]), [1, 4, 3, 2]);
        // from below the lowest is the nearest
        assert_eq!(ids([-8.0, 2.0, -5.0]), [2, 3, 4, 1]);
    }

    /// A map is read by its scale: seen from aside it has the colour that it was given, a body beside it is darker.
    #[test]
    fn a_map_has_no_light_on_it() {
        let square = |x: f64| [[x, 0.0, 0.0], [x + 1.0, 0.0, 0.0], [x + 1.0, 1.0, 0.0], [x, 1.0, 0.0]];
        let mut l = Layer::default();
        l.face(&square(0.0), &[[200, 100, 40]; 4], 1, true);
        l.face(&square(2.0), &[[200, 100, 40]; 4], 2, false);
        assert_eq!((l.solids.len(), l.solids[0].along, l.solids[6].along), (12, FLAT, -1.0));
        let cam = Camera { eye: [1.5, -20.0, 6.0], target: [1.5, 0.5, 0.0], up: [0.0, 0.0, 1.0], fov_deg: 30.0, ortho_height: Some(2.0), near: 0.1, far: 100.0 };
        let mut f = Frame { canvas: Canvas::new(80, 40, [255; 3]), depth: vec![f32::NEG_INFINITY; 80 * 40], ids: vec![0; 80 * 40], submitted: 0, visible: 0 };
        l.paint(&mut f, &cam);
        let seen: std::collections::BTreeSet<[u8; 3]> = f.canvas.rgb.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).filter(|c| *c != [255; 3]).collect();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(seen.contains(&[200, 100, 40]) && seen.iter().all(|c| c[0] <= 200), "{seen:?}");
    }

    #[test]
    fn a_long_line_goes_on_in_the_next_one() {
        let text = "Strength is not checked here: there is no reinforcement yet.";
        let lines = wrap(text, 1, 120);
        assert!(lines.len() > 2 && lines.iter().all(|l| text_width(l, 1) <= 120), "{lines:?}");
        assert_eq!(lines.join(" "), text);
        assert_eq!((wrap("", 1, 120), wrap("unbreakable", 2, 10)), (vec![String::new()], vec!["unbreakable".to_string()]));
    }
}
