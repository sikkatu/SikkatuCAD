// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `RenderScene` (spec 7.2): what both renderers draw. One `Draw` per element
//! (IFC product, or DXF/DWG primitive). Geometry stays in the element's local
//! space with its world placement beside it: the CPU rasteriser transforms on
//! the fly, and `mesh_buffers` hands the very same arrays to OpenGL ES.
//!
//! Draw `i` has id `i + 1` in the image's id buffer; id 0 is the background.
use std::collections::HashMap;
use std::sync::Arc;

use crate::raster::camera::{bulk_box, cross, dot, BBox, OUTLIER_SAMPLES, V3};
use crate::scene::{Meta, Prim, Scene};

/// One drawable element.
#[derive(Clone, Debug)]
pub struct Draw {
    /// Colour from the file, 0..=1; alpha = 1 - transparency. `None`: the
    /// file gives none (the view then falls back to the class colour).
    pub file_rgba: Option<[f32; 4]>,
    /// Closed, watertight solid: its back faces are what a section cut shows.
    pub closed: bool,
    /// Triangles wind inward after the placement; the rasteriser reverses them.
    pub flip: bool,
    /// world = basis[0] * x + basis[1] * y + basis[2] * z + origin
    pub basis: [V3; 3],
    pub origin: V3,
    /// Vertex positions, xyz per vertex, in the local space.
    pub pos: Vec<f32>,
    /// Triangle corners (indices into `pos`), three per triangle.
    pub idx: Vec<u32>,
    /// Line segments, six floats each (x0 y0 z0 x1 y1 z1), local space.
    pub segs: Vec<f32>,
    /// World-space box of everything above.
    pub bbox: BBox,
    /// Weight of the lines of a drawing in 1/100 mm; 0 = not given (models).
    pub lw: u16,
    /// C14.2: the layers of a wall, seen where a section cuts it: bands between planes square to `normal` (world).
    pub bands: Option<Bands>,
    /// С24: the linetype of the lines of a drawing (positive dash, negative gap, zero dot), in drawing units, scaled
    /// by LTSCALE and the entity's own scale: the raster dashes `segs` by it as the screen does. `None`: solid.
    pub dash: Option<Arc<[f64]>>,
    /// The vertices are rings of so many points round the axes of reinforcing bars; 0: any other body.
    pub sides: u8,
}

/// The layers of a wall as bands of colour on its cut face: a point `p` of the cut is in band `k` when
/// `edges[k] <= dot(p, normal) < edges[k + 1]`.
#[derive(Clone, Debug)]
pub struct Bands {
    pub normal: V3,
    pub edges: Vec<f64>,
    pub rgb: Vec<[u8; 3]>,
}

/// Names and attributes the view needs to filter / colour / label a draw.
#[derive(Clone, Debug, Default)]
pub struct Info {
    /// IFC GlobalId, or for drawings the entity handle (DXF code 5).
    pub guid: String,
    /// IFC class (`IfcWall`) or DXF entity type (`LINE`).
    pub class: String,
    pub name: Option<String>,
    /// IFC storey name.
    pub storey: Option<String>,
    /// DXF layer.
    pub layer: Option<String>,
    /// STEP id for IFC elements, 0 for drawings.
    pub entity: u64,
    /// A room, a void or a boundary: it is on the screen only when it is asked for.
    pub unseen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneKind {
    Ifc,
    Cad,
}

#[derive(Clone, Debug)]
pub struct RenderScene {
    pub kind: SceneKind,
    /// Shared: the scene after an edit takes over what the edit did not reach.
    pub draws: Vec<Arc<Draw>>,
    /// Parallel to `draws`.
    pub infos: Vec<Info>,
    /// World box of all draws (empty box when there is nothing to draw).
    pub bbox: BBox,
    by_guid: HashMap<String, usize>,
}

impl Draw {
    pub fn world_of(&self, x: f64, y: f64, z: f64) -> V3 {
        let [bx, by, bz] = self.basis;
        let o = self.origin;
        [
            bx[0] * x + by[0] * y + bz[0] * z + o[0],
            bx[1] * x + by[1] * y + bz[1] * z + o[1],
            bx[2] * x + by[2] * y + bz[2] * z + o[2],
        ]
    }

    pub fn world_vertex(&self, v: usize) -> V3 {
        self.world_of(
            self.pos[3 * v] as f64,
            self.pos[3 * v + 1] as f64,
            self.pos[3 * v + 2] as f64,
        )
    }

    pub fn world_segment(&self, s: usize) -> (V3, V3) {
        let f = |k: usize| self.world_of(self.segs[6 * s + k] as f64, self.segs[6 * s + k + 1] as f64, self.segs[6 * s + k + 2] as f64);
        (f(0), f(3))
    }

    /// The straight pieces of the axes of bars, in the world, each with the radius there; nothing for another body.
    pub fn bar_axes(&self) -> Vec<(V3, V3, f64)> {
        let n = self.sides as usize;
        if n < 3 {
            return Vec::new();
        }
        let middle = |ring: usize| {
            let p: Vec<V3> = (ring * n..(ring + 1) * n).map(|v| self.world_vertex(v)).collect();
            let c = [0, 1, 2].map(|k| p.iter().map(|q| q[k]).sum::<f64>() / n as f64);
            let d = [0, 1, 2].map(|k| p[0][k] - c[k]);
            (c, (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt())
        };
        let rings = self.pos.len() / 3 / n;
        // the first side of a piece says which two rings it joins
        let joined = |t: &&[u32]| (t[0] as usize).is_multiple_of(n) && t[1] == t[0] + 1 && t[2] as usize == t[0] as usize + n + 1;
        self.idx
            .chunks_exact(3)
            .filter(joined)
            .map(|t| t[0] as usize / n)
            .filter(|r| r + 1 < rings)
            .map(|r| { let ((a, x), (b, y)) = (middle(r), middle(r + 1)); (a, b, x.min(y)) })
            .collect()
    }

    pub fn triangle_count(&self) -> usize {
        self.idx.len() / 3
    }

    pub fn segment_count(&self) -> usize {
        self.segs.len() / 6
    }

    /// Build a draw from local geometry and its placement. Computes the world
    /// box, and for `closed` meshes checks the winding by signed volume.
    pub fn new(
        file_rgba: Option<[f32; 4]>,
        closed: bool,
        basis: [V3; 3],
        origin: V3,
        pos: Vec<f32>,
        idx: Vec<u32>,
        segs: Vec<f32>,
    ) -> Draw {
        let mut d = Draw {
            file_rgba,
            closed,
            flip: false,
            basis,
            origin,
            pos,
            idx,
            segs,
            bbox: BBox::EMPTY,
            lw: 0,
            bands: None,
            dash: None,
            sides: 0,
        };
        let mut bb = BBox::EMPTY;
        let used: Vec<bool> = {
            let mut u = vec![false; d.pos.len() / 3];
            for i in &d.idx {
                if let Some(s) = u.get_mut(*i as usize) {
                    *s = true;
                }
            }
            u
        };
        for (v, used) in used.iter().enumerate() {
            if *used {
                bb.grow(d.world_vertex(v));
            }
        }
        for s in 0..d.segment_count() {
            let (a, b) = d.world_segment(s);
            bb.grow(a);
            bb.grow(b);
        }
        d.bbox = bb;
        if closed {
            // Signed volume in the local space; a mirroring placement
            // (negative determinant) turns it inside out.
            let mut vol = 0.0f64;
            let p = |i: u32| -> V3 {
                let k = 3 * i as usize;
                [d.pos[k] as f64, d.pos[k + 1] as f64, d.pos[k + 2] as f64]
            };
            for t in d.idx.chunks_exact(3) {
                let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
                vol += dot(a, cross(b, c)) / 6.0;
            }
            let det = dot(basis[0], cross(basis[1], basis[2]));
            d.flip = vol * det < 0.0;
        }
        d
    }
}

impl RenderScene {
    pub fn new(kind: SceneKind, draws: Vec<impl Into<Arc<Draw>>>, infos: Vec<Info>) -> RenderScene {
        assert_eq!(draws.len(), infos.len());
        let draws: Vec<Arc<Draw>> = draws.into_iter().map(Into::into).collect();
        let mut bbox = BBox::EMPTY;
        for d in &draws {
            bbox.union(&d.bbox);
        }
        let mut by_guid = HashMap::new();
        for (i, info) in infos.iter().enumerate() {
            if !info.guid.is_empty() {
                by_guid.entry(info.guid.clone()).or_insert(i);
            }
        }
        RenderScene { kind, draws, infos, bbox, by_guid }
    }

    /// Box of the bulk of the listed draws, or `None` when they form a compact
    /// whole (see `camera::bulk_box`). `full` is the box of the same draws.
    pub fn bulk_bbox(&self, which: &[usize], full: &BBox) -> Option<BBox> {
        // Every element counts once, by the two corners of its box, whatever its vertex count: one dense
        // tessellated solid must not outweigh a hundred plain lines (example_2018.dwg has 180 000 mesh vertices
        // in a corner and the drawing proper in lines and small shapes).
        let step = which.len().div_ceil(OUTLIER_SAMPLES).max(1);
        let mut pts: Vec<V3> = Vec::with_capacity(which.len() / step * 2 + 4);
        for (k, &i) in which.iter().enumerate() {
            if k % step != 0 {
                continue;
            }
            let b = &self.draws[i].bbox;
            if !b.is_empty() {
                pts.push(b.lo);
                pts.push(b.hi);
            }
        }
        bulk_box(&pts, full)
    }

    /// The id table of spec 7.3: `ids[0] == ""` (background), `ids[i + 1]` is
    /// the GUID (handle for drawings) of draw `i`.
    pub fn id_table(&self) -> Vec<String> {
        let mut v = Vec::with_capacity(self.infos.len() + 1);
        v.push(String::new());
        v.extend(self.infos.iter().map(|i| i.guid.clone()));
        v
    }

    /// Index of the draw with this GUID / handle.
    pub fn find_guid(&self, guid: &str) -> Option<usize> {
        self.by_guid.get(guid).copied()
    }

    pub fn triangle_count(&self) -> usize {
        self.draws.iter().map(|d| d.triangle_count()).sum()
    }

    /// Drawings (DXF/DWG): primitives -> lines and triangles. Coordinates are
    /// rebased on the centre of the drawing so that `f32` keeps millimetres
    /// even for survey drawings at 150 000 / 450 000.
    pub fn from_cad(scene: &Scene) -> RenderScene {
        // Centre from the primitives' own box (header extents can lie).
        let mut bb = BBox::EMPTY;
        for p in &scene.prims {
            prim_points(p, &mut |q| bb.grow(q));
        }
        let origin = if bb.is_empty() { [0.0; 3] } else { bb.centre() };
        let basis = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let rel = |x: f64, y: f64, z: f64| [(x - origin[0]) as f32, (y - origin[1]) as f32, (z - origin[2]) as f32];
        let mut draws = Vec::new();
        let mut infos = Vec::new();
        // Letters are triangles; a drawing with tens of thousands of notes would drown the renderer, so the text
        // stops (the rest of the drawing stays) after this many triangles.
        let mut text_budget: usize = TEXT_TRIANGLES;
        let mut pending: Option<(Meta, Vec<f32>)> = None;
        for p in &scene.prims {
            let (meta, segs, pos, idx): (_, Vec<f32>, Vec<f32>, Vec<u32>) = match p {
                Prim::Line { p, meta } => {
                    let a = rel(p[0], p[1], p[2]);
                    let b = rel(p[3], p[4], p[5]);
                    (meta, vec![a[0], a[1], a[2], b[0], b[1], b[2]], vec![], vec![])
                }
                Prim::Poly { p, closed, meta } => {
                    let pts: Vec<[f32; 3]> = p.chunks_exact(3).map(|c| rel(c[0], c[1], c[2])).collect();
                    let mut s = Vec::new();
                    let n = pts.len();
                    for i in 0..n.saturating_sub(1) {
                        s.extend_from_slice(&pts[i]);
                        s.extend_from_slice(&pts[i + 1]);
                    }
                    if *closed && n > 2 {
                        s.extend_from_slice(&pts[n - 1]);
                        s.extend_from_slice(&pts[0]);
                    }
                    (meta, s, vec![], vec![])
                }
                Prim::Circle { c, r, meta } => (meta, arc_segments(*c, *r, 0.0, 360.0, &rel), vec![], vec![]),
                Prim::Arc { c, r, a0, a1, meta } => {
                    let mut sweep = (a1 - a0).rem_euclid(360.0);
                    if sweep < 1e-9 {
                        sweep = 360.0;
                    }
                    (meta, arc_segments(*c, *r, *a0, sweep, &rel), vec![], vec![])
                }
                Prim::Point { p, meta } => {
                    let a = rel(p[0], p[1], p[2]);
                    (meta, vec![a[0], a[1], a[2], a[0], a[1], a[2]], vec![], vec![])
                }
                Prim::Face { p, fill, meta, .. } => {
                    let pts: Vec<[f32; 3]> = p.chunks_exact(3).map(|c| rel(c[0], c[1], c[2])).collect();
                    let mut s = Vec::new();
                    let mut v = Vec::new();
                    let mut i = Vec::new();
                    if *fill && pts.len() >= 3 {
                        for q in &pts {
                            v.extend_from_slice(q);
                        }
                        i.extend_from_slice(&[0, 1, 2]);
                        if pts.len() >= 4 {
                            i.extend_from_slice(&[0, 2, 3]);
                        }
                    } else {
                        for k in 0..pts.len() {
                            s.extend_from_slice(&pts[k]);
                            s.extend_from_slice(&pts[(k + 1) % pts.len()]);
                        }
                    }
                    (meta, s, v, i)
                }
                Prim::Mesh { p, idx, meta } => {
                    let v = p.chunks_exact(3).flat_map(|c| rel(c[0], c[1], c[2])).collect();
                    (meta, vec![], v, idx.clone())
                }
                // in space nothing lies under a sheet, and the frame of a picture comes beside it
                Prim::Image { .. } => continue,
                _ if p.is_mask() => continue,
                Prim::Fill { loops, meta } => {
                    let rings: Vec<crate::fill::Loop> = loops
                        .iter()
                        .map(|l| l.chunks_exact(3).map(|c| [c[0] - origin[0], c[1] - origin[1]]).collect())
                        .collect();
                    let z = loops.iter().find_map(|l| l.get(2)).map_or(0.0, |z| z - origin[2]) as f32;
                    let Some((v, t)) = crate::fill::triangulate(&rings) else { continue };
                    let mut pos = Vec::with_capacity(v.len() * 3);
                    for q in &v {
                        pos.extend_from_slice(&[q[0] as f32, q[1] as f32, z]);
                    }
                    (meta, vec![], pos, t)
                }
                Prim::Text { p, s, h, rot, w, meta } => {
                    if text_budget == 0 {
                        continue;
                    }
                    let (pos, idx) = text_mesh(*p, s, *h, *rot, *w, origin);
                    text_budget = text_budget.saturating_sub(idx.len() / 3);
                    (meta, vec![], pos, idx)
                }
            };
            // the pattern lines of one hatch are one draw, not thousands
            if matches!(p, Prim::Line { .. }) && meta.ty == "HATCH" {
                if let Some((m, s)) = &mut pending {
                    if m.h == meta.h {
                        s.extend(segs);
                        continue;
                    }
                }
                if let Some((m, s)) = pending.take() {
                    push_cad_draw(&mut draws, &mut infos, basis, origin, &m, s, vec![], vec![]);
                }
                pending = Some((meta.clone(), segs));
                continue;
            }
            if let Some((m, s)) = pending.take() {
                push_cad_draw(&mut draws, &mut infos, basis, origin, &m, s, vec![], vec![]);
            }
            push_cad_draw(&mut draws, &mut infos, basis, origin, meta, segs, pos, idx);
        }
        if let Some((m, s)) = pending.take() {
            push_cad_draw(&mut draws, &mut infos, basis, origin, &m, s, vec![], vec![]);
        }
        RenderScene::new(SceneKind::Cad, draws, infos)
    }
}

/// One draw of a drawing: lines (`segs`) or triangles (`pos`, `idx`) in one colour.
fn push_cad_draw(draws: &mut Vec<Draw>, infos: &mut Vec<Info>, basis: [V3; 3], origin: V3, meta: &Meta, mut segs: Vec<f32>, mut pos: Vec<f32>, mut idx: Vec<u32>) {
    if segs.is_empty() && idx.is_empty() {
        return;
    }
    segs.shrink_to_fit();
    pos.shrink_to_fit();
    idx.shrink_to_fit();
    // Drawings have white / black "paper" colours that vanish on the light background: swap near-white for dark grey.
    let (r, g, b) = (((meta.col >> 16) & 255) as f32, ((meta.col >> 8) & 255) as f32, (meta.col & 255) as f32);
    let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let (r, g, b) = if lum > 215.0 { (40.0, 40.0, 40.0) } else { (r, g, b) };
    let mut draw = Draw::new(Some([r / 255.0, g / 255.0, b / 255.0, 1.0]), false, basis, origin, pos, idx, segs);
    draw.lw = meta.lw.max(0) as u16;
    // С24: the pattern of a dashed line goes with its segments (a hatch's pattern lines are already its dashes)
    if !meta.lt.is_empty() && meta.ty != "HATCH" && !draw.segs.is_empty() {
        draw.dash = Some(Arc::from(meta.lt.as_slice()));
    }
    draws.push(draw);
    infos.push(Info {
        guid: meta.g.clone().unwrap_or_else(|| meta.h.clone()),
        class: meta.ty.clone(),
        name: None,
        storey: None,
        layer: Some(meta.l.clone()),
        entity: 0,
        unseen: false,
    });
}

fn arc_segments(c: [f64; 3], r: f64, a0_deg: f64, sweep_deg: f64, rel: &dyn Fn(f64, f64, f64) -> [f32; 3]) -> Vec<f32> {
    let steps = ((sweep_deg.abs() / 5.0).ceil() as usize).clamp(2, 128);
    let pt = |i: usize| {
        let a = (a0_deg + sweep_deg * i as f64 / steps as f64).to_radians();
        rel(c[0] + r * a.cos(), c[1] + r * a.sin(), c[2])
    };
    let mut out = Vec::with_capacity(steps * 6);
    for i in 0..steps {
        out.extend_from_slice(&pt(i));
        out.extend_from_slice(&pt(i + 1));
    }
    out
}

fn prim_points(p: &Prim, f: &mut dyn FnMut(V3)) {
    match p {
        Prim::Line { p, .. } => {
            f([p[0], p[1], p[2]]);
            f([p[3], p[4], p[5]]);
        }
        Prim::Poly { p, .. } | Prim::Face { p, .. } | Prim::Mesh { p, .. } | Prim::Image { edge: p, .. } => {
            for c in p.chunks_exact(3) {
                f([c[0], c[1], c[2]]);
            }
        }
        Prim::Circle { c, r, .. } | Prim::Arc { c, r, .. } => {
            f([c[0] - r, c[1] - r, c[2]]);
            f([c[0] + r, c[1] + r, c[2]]);
        }
        Prim::Point { p, .. } => f(*p),
        Prim::Text { p, s, h, rot, w, .. } => {
            // the box of the text, by its real width (the width it was laid out with, when the scene has it)
            let w = w.filter(|w| w.is_finite() && *w > 0.0).unwrap_or_else(|| crate::font::text_width(s.lines().next().unwrap_or(""), *h));
            let (w, hh) = (w, *h * (1.0 + LINE_STEP * s.lines().count().saturating_sub(1) as f64));
            let (sn, cs) = rot.to_radians().sin_cos();
            for (u, v) in [(0.0, 0.0), (w, -hh + *h), (w, *h), (0.0, *h)] {
                f([p[0] + u * cs - v * sn, p[1] + u * sn + v * cs, p[2]]);
            }
        }
        Prim::Fill { loops, .. } => {
            for l in loops {
                for c in l.chunks_exact(3) {
                    f([c[0], c[1], c[2]]);
                }
            }
        }
    }
}

/// Triangles drawn for all notes of one drawing.
const TEXT_TRIANGLES: usize = 600_000;
/// The distance between the baselines of two lines, in capital heights.
pub use crate::font::LINE_STEP;

/// The letters of a text as triangles (x, y, z relative to `origin`, flat) and indices. `p` is the left end of
/// the baseline of the first line; further lines go down; `rot` is in degrees. `w`: the width of the row as the scene
/// laid it out (С22: a width factor, a fitted text): the letters are stretched along the row to it.
fn text_mesh(p: [f64; 3], s: &str, h: f64, rot: f64, w: Option<f64>, origin: V3) -> (Vec<f32>, Vec<u32>) {
    let mut pos: Vec<f32> = Vec::new();
    let mut idx: Vec<u32> = Vec::new();
    if !(h.is_finite() && h > 0.0) || !p.iter().all(|v| v.is_finite()) {
        return (pos, idx);
    }
    let (sn, cs) = rot.to_radians().sin_cos();
    for (n, line) in s.lines().take(200).enumerate() {
        let line: String = line.chars().take(1000).collect();
        let (v, t) = crate::font::text_triangles(&line, h);
        // a one-row text with a width of its own is stretched to it (the width factor of a TEXT, "fit")
        let sx = match w {
            Some(w) if n == 0 && w.is_finite() && w > 0.0 => {
                let natural = crate::font::text_width(&line, h);
                if natural > 1e-12 { w / natural } else { 1.0 }
            }
            _ => 1.0,
        };
        let dy = -(n as f64) * LINE_STEP * h;
        let base = (pos.len() / 3) as u32;
        for q in &v {
            let (u, w) = (q[0] * sx, q[1] + dy);
            pos.extend_from_slice(&[
                (p[0] + u * cs - w * sn - origin[0]) as f32,
                (p[1] + u * sn + w * cs - origin[1]) as f32,
                (p[2] - origin[2]) as f32,
            ]);
        }
        idx.extend(t.iter().map(|i| base + i));
    }
    (pos, idx)
}
