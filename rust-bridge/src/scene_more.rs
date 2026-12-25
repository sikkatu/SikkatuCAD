// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Objects of a drawing that are more than lines and letters of their own: masks (WIPEOUT), lines without an end (XLINE,
//! RAY), pictures (IMAGE), sheets of a PDF (UNDERLAY), inserted documents (OLE2FRAME) and other drawings (XREF).
//!
//! What stands in another file is looked for beside the drawing (`around.rs`). When it is not there, the frame that the
//! drawing keeps for it is drawn with the name of the file in it, and the object stays in the list of what is not shown.

use std::collections::HashMap;

use acadrust::entities::raster_image::ClipType;
use acadrust::entities::{EntityType, Insert, Ole2Frame, RasterImage, Underlay, Wipeout, WipeoutClipMode, WipeoutClipType, WipeoutDisplayFlags};
use acadrust::objects::ObjectType;
use acadrust::types::{Handle, Vector2, Vector3};
use acadrust::CadDocument;

use crate::scene::{Meta, Prim};

/// The type that the fill of a mask has: whoever draws it covers what was drawn before with the colour of the sheet.
pub(crate) const MASK: &str = "WIPEOUT";

impl Prim {
    /// The fill of a WIPEOUT: it has no colour of its own but that of the sheet under the drawing.
    pub fn is_mask(&self) -> bool {
        matches!(self, Prim::Fill { meta, .. } if meta.ty == MASK)
    }
}

// ------------------------------------------------------------------------------------------------- the order of drawing

/// The order that DRAWORDER gave the objects of a block or of the model: the handles they are sorted by.
pub(crate) type Orders = HashMap<Handle, HashMap<Handle, Handle>>;

pub(crate) fn orders(doc: &CadDocument) -> Orders {
    let mut out = Orders::new();
    for o in doc.objects.values() {
        let ObjectType::SortEntitiesTable(t) = o else { continue };
        if !t.is_empty() {
            out.entry(t.block_owner_handle).or_default().extend(t.entries().map(|e| (e.entity_handle, e.sort_handle)));
        }
    }
    out
}

/// The objects of `block` from the lowest to the uppermost.
pub(crate) fn in_order<'a>(orders: &Orders, block: Option<Handle>, mut list: Vec<&'a EntityType>) -> Vec<&'a EntityType> {
    if let Some(by) = block.and_then(|b| orders.get(&b)) {
        list.sort_by_key(|e| {
            let own = e.common().handle;
            by.get(&own).copied().unwrap_or(own).value()
        });
    }
    list
}

/// The objects of a block, or of a sheet, from the lowest to the uppermost.
pub(crate) fn block_in_order<'a>(doc: &'a CadDocument, name: &str) -> Vec<&'a EntityType> {
    in_order(&orders(doc), doc.block_records.get(name).map(|b| b.handle), doc.entities_in_block(name).collect())
}

/// The objects of the model from the lowest to the uppermost.
pub(crate) fn model_in_order(doc: &CadDocument) -> Vec<&EntityType> {
    in_order(&orders(doc), Some(doc.header.model_space_block_handle).filter(|h| !h.is_null()).or_else(|| doc.block_records.get("*Model_Space").map(|b| b.handle)), doc.model_space_entities().collect())
}

// ---------------------------------------------------------------------------------------------------------------- masks

fn flat(points: &[Vector3]) -> Vec<f64> {
    points.iter().flat_map(|v| [v.x, v.y, v.z]).collect()
}

/// The corners between two opposite ones.
fn rectangle(a: Vector2, b: Vector2) -> Vec<Vector2> {
    vec![a, Vector2::new(b.x, a.y), b, Vector2::new(a.x, b.y)]
}

/// A mask: the fill that covers what lies under it, and its frame when the drawing shows the frames of masks. A mask that
/// is switched off gives nothing (an empty list, which is not the same as "cannot be shown").
pub(crate) fn mask(w: &Wipeout, framed: bool, meta: &Meta) -> Vec<Prim> {
    if !w.flags.contains(WipeoutDisplayFlags::SHOW_IMAGE) {
        return Vec::new();
    }
    let whole = w.corners().to_vec();
    let clip = w.flags.contains(WipeoutDisplayFlags::USE_CLIPPING_BOUNDARY) || w.clipping_enabled;
    let edge = match w.clip_boundary_vertices.as_slice() {
        [a, b] if w.clip_type == WipeoutClipType::Rectangular => rectangle(*a, *b),
        v => v.to_vec(),
    };
    let mut edge: Vec<Vector3> =
        edge.iter().map(|v| w.insertion_point + w.u_vector * (v.x + w.size.x * 0.5) + w.v_vector * (w.size.y * 0.5 - v.y)).collect();
    if edge.len() > 3 && (edge[0] - edge[edge.len() - 1]).length() < 1e-9 {
        edge.pop();
    }
    let mut loops = match (clip && edge.len() > 2, w.clip_mode == WipeoutClipMode::Inside) {
        (false, _) => vec![whole],
        (true, false) => vec![edge],
        // the mask has a window
        (true, true) => vec![whole, edge],
    };
    loops.retain(|l| l.iter().all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite()));
    if loops.is_empty() {
        return Vec::new();
    }
    let mut out = vec![Prim::Fill { loops: loops.iter().map(|l| flat(l)).collect(), meta: Meta { ty: MASK.into(), ..meta.clone() } }];
    if framed {
        out.extend(loops.iter().map(|l| Prim::Poly { p: flat(l), closed: true, meta: meta.clone() }));
    }
    out
}

// ------------------------------------------------------------------------------------------------------- endless lines

/// A line without an end as it goes through the walk over the drawing: one step along it. [`cut_endless`] gives it its
/// length when all of the drawing is known.
pub(crate) fn endless(base: Vector3, direction: Vector3, meta: Meta) -> Option<Prim> {
    let l = direction.length();
    let d = if l > 0.0 && l.is_finite() { direction * (1.0 / l) } else { return None };
    let to = base + d;
    Some(Prim::Line { p: [base.x, base.y, base.z, to.x, to.y, to.z], meta })
}

fn is_endless(p: &Prim) -> bool {
    matches!(p, Prim::Line { meta, .. } if meta.ty == "RAY" || meta.ty == "XLINE")
}

/// Cuts the endless lines of `prims` to the frame of everything else, so that the view of the whole drawing is not theirs.
/// `done` are the stretches of `prims` that were cut before (another drawing in this one). Whether there was any.
pub(crate) fn cut_endless(prims: &mut [Prim], done: &[std::ops::Range<usize>]) -> bool {
    let own: Vec<usize> = (0..prims.len()).filter(|i| is_endless(&prims[*i]) && !done.iter().any(|r| r.contains(i))).collect();
    if own.is_empty() {
        return false;
    }
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    let grow = |b: &mut [f64; 4], x: f64, y: f64| *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    let mut next = own.iter().peekable();
    for (i, p) in prims.iter().enumerate() {
        if next.next_if_eq(&&i).is_none() {
            crate::scene_emit::each_point(p, |q| grow(&mut b, q[0], q[1]));
        }
    }
    if b[0] > b[2] {
        // nothing but endless lines: the frame of where they were put
        for i in &own {
            if let Prim::Line { p, .. } = &prims[*i] {
                grow(&mut b, p[0], p[1]);
            }
        }
    }
    let side = (b[2] - b[0]).max(b[3] - b[1]);
    let pad = if side > 0.0 { side * 0.02 } else { 100.0 };
    let b = [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad];
    for i in own {
        let Prim::Line { p, meta } = &mut prims[i] else { continue };
        let d = [p[3] - p[0], p[4] - p[1], p[5] - p[2]];
        let least = if meta.ty == "RAY" { 0.0 } else { f64::NEG_INFINITY };
        let (t0, t1) = through(b, [p[0], p[1]], [d[0], d[1]], least).unwrap_or_else(|| {
            // it goes past the drawing: a short piece says that it is there
            let half = side.max(pad) * 0.05;
            (least.max(-half), half)
        });
        let at = |t: f64| [p[0] + d[0] * t, p[1] + d[1] * t, p[2] + d[2] * t];
        let (a, z) = (at(t0), at(t1));
        *p = [a[0], a[1], a[2], z[0], z[1], z[2]];
    }
    true
}

/// From where to where the line from `o` along `d` is inside the box, not before `least`; `None`: nowhere, or it stands
/// upright.
fn through(b: [f64; 4], o: [f64; 2], d: [f64; 2], least: f64) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (least, f64::INFINITY);
    for k in 0..2 {
        if d[k].abs() < 1e-12 {
            if o[k] < b[k] || o[k] > b[k + 2] {
                return None;
            }
            continue;
        }
        let (a, z) = ((b[k] - o[k]) / d[k], (b[k + 2] - o[k]) / d[k]);
        t0 = t0.max(a.min(z));
        t1 = t1.min(a.max(z));
    }
    (t0.is_finite() && t1.is_finite() && t0 < t1).then_some((t0, t1))
}

// ------------------------------------------------------------------------------------------------------------- pictures

/// What an object that shows another file gives: what is drawn, and whether that is all of it.
pub(crate) struct Shown {
    pub prims: Vec<Prim>,
    pub whole: bool,
}

/// The name of a file at the end of a path of any computer.
fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path).trim()
}

/// The frame of what is not shown, with a word in its middle.
fn framed(corners: &[Vector3], word: &str, meta: &Meta) -> Vec<Prim> {
    let mut out = vec![Prim::Poly { p: flat(corners), closed: true, meta: meta.clone() }];
    let (along, up) = (corners[1] - corners[0], corners[corners.len() - 1] - corners[0]);
    let (w, h) = (along.length(), up.length());
    if word.is_empty() || !(w > 0.0 && h > 0.0) {
        return out;
    }
    let one = crate::font::text_width(word, 1.0).max(0.1);
    let cap = (h * 0.12).min(w * 0.8 / one);
    let mid = corners[0] + along * 0.5 + up * 0.5;
    let at = mid - along * (one * cap / w / 2.0) - up * (cap / h / 2.0);
    let rot = along.y.atan2(along.x).to_degrees();
    out.push(Prim::Text { p: [at.x, at.y, at.z], s: word.into(), h: cap, rot, w: Some(one * cap), meta: meta.clone() });
    out
}

/// A picture: its file, laid between its corners and cut to its boundary.
pub(crate) fn picture(doc: &CadDocument, i: &RasterImage, meta: &Meta) -> Shown {
    use acadrust::entities::raster_image::{ClipMode, ImageDisplayFlags};
    if !i.flags.contains(ImageDisplayFlags::SHOW_IMAGE) {
        return Shown { prims: Vec::new(), whole: true };
    }
    let said = match i.definition_handle.and_then(|h| doc.objects.get(&h)) {
        _ if !i.file_path.is_empty() => i.file_path.clone(),
        Some(ObjectType::ImageDefinition(d)) => d.file_name.clone(),
        _ => String::new(),
    };
    let corners = i.corners().to_vec();
    if corners.iter().any(|p| !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite())) {
        return Shown { prims: Vec::new(), whole: false };
    }
    // the boundary counts in pixels from the upper left corner of the picture
    let at = |v: &Vector2| i.insertion_point + i.u_vector * (v.x + 0.5) + i.v_vector * (i.size.y - 0.5 - v.y);
    let edge: Vec<Vector3> = if i.clipping_enabled {
        match (i.clip_boundary.clip_type, i.clip_boundary.vertices.as_slice()) {
            (ClipType::Rectangular, [a, b]) => rectangle(*a, *b).iter().map(at).collect(),
            (_, v) if v.len() > 2 => v.iter().map(at).collect(),
            _ => corners.clone(),
        }
    } else {
        corners.clone()
    };
    // a window cut out of a picture is rare: then the whole of it is shown
    let edge = if i.clip_boundary.clip_mode == ClipMode::Inside { corners.clone() } else { edge };
    match crate::around::find(&said) {
        Some(file) => {
            let lies = [corners[0], corners[1], corners[3]];
            Shown {
                prims: vec![
                    Prim::Image { at: flat(&lies), edge: flat(&edge), file: file.to_string_lossy().into_owned(), meta: meta.clone() },
                    Prim::Poly { p: flat(&edge), closed: true, meta: meta.clone() },
                ],
                whole: true,
            }
        }
        None => Shown { prims: framed(&edge, Some(name_of(&said)).filter(|n| !n.is_empty()).unwrap_or("IMAGE"), meta), whole: false },
    }
}

/// The page of a PDF where the drawing puts it, in the inches that it counts pages in. What lies outside of its frame is
/// left out piece by piece.
fn page_under(u: &Underlay, said: &str, page: &str, edge: &[Vector3], meta: &Meta) -> Option<Vec<Prim>> {
    let n = page.trim().parse().unwrap_or(1);
    let from = crate::around::pdf_page(&crate::around::find(said)?, n)?;
    let ocs = acadrust::types::Matrix3::arbitrary_axis(u.normal);
    let (s, c) = u.rotation.sin_cos();
    let way = Way { o: u.insertion_point, x: ocs * Vector3::new(c, s, 0.0) * (u.x_scale / 25.4), y: ocs * Vector3::new(-s, c, 0.0) * (u.y_scale / 25.4), z: Vector3::ZERO };
    let frame: Vec<Vec<[f64; 2]>> = vec![edge.iter().map(|p| [p.x, p.y]).collect()];
    let shown = |p: &Prim| {
        let b = crate::draw_ops::prim_bbox(p);
        edge.len() < 3 || crate::fill::point_in_region([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], &frame)
    };
    let scene = crate::scene_emit::build_scene_limited(&from, 500_000);
    let of = scene.prims.iter().map(|p| {
        let mut q = way.moved(p, "", "");
        let mask = p.is_mask();
        let m = crate::scene_emit::prim_meta_mut(&mut q);
        (m.h, m.l, m.g) = (meta.h.clone(), meta.l.clone(), meta.g.clone());
        // a mask of the page stays one, everything else is a part of the sheet
        if !mask {
            m.ty.clone_from(&meta.ty);
        }
        q
    });
    Some(of.filter(shown).collect())
}

/// A sheet of a PDF, a DWF or a DGN under the drawing. The lines and the letters of a PDF that is found beside the drawing
/// are drawn; of the others the frame that they are cut to, with the name of the file.
pub(crate) fn underlay(doc: &CadDocument, u: &Underlay, meta: &Meta) -> Shown {
    if !u.is_on() {
        return Shown { prims: Vec::new(), whole: true };
    }
    let (said, page) = match doc.objects.get(&u.definition_handle) {
        Some(ObjectType::UnderlayDefinition(d)) => (d.file_path.clone(), d.page_name.clone()),
        _ => (String::new(), String::new()),
    };
    let edge = match (u.clip_boundary_vertices.as_slice(), u.world_clip_boundary()) {
        ([a, b], _) => {
            let mut four = u.clone();
            four.clip_boundary_vertices = rectangle(*a, *b);
            four.world_clip_boundary()
        }
        (_, e) => e,
    };
    if let Some(mut prims) = page_under(u, &said, &page, &edge, meta) {
        if edge.len() > 2 {
            prims.push(Prim::Poly { p: flat(&edge), closed: true, meta: meta.clone() });
        }
        return Shown { prims, whole: true };
    }
    let prims = if edge.len() > 2 { framed(&edge, name_of(&said), meta) } else { Vec::new() };
    Shown { prims, whole: false }
}

/// A document of another program in the drawing: its frame with the name of the program.
pub(crate) fn inserted(o: &Ole2Frame, meta: &Meta) -> Shown {
    let (a, b) = (o.upper_left_corner, o.lower_right_corner);
    if !((a.x - b.x).abs() > 0.0 && (a.y - b.y).abs() > 0.0) {
        return Shown { prims: Vec::new(), whole: false };
    }
    let (x0, x1, y0, y1) = (a.x.min(b.x), a.x.max(b.x), a.y.min(b.y), a.y.max(b.y));
    let corners = [Vector3::new(x0, y0, a.z), Vector3::new(x1, y0, a.z), Vector3::new(x1, y1, a.z), Vector3::new(x0, y1, a.z)];
    let word = o.source_application.trim();
    Shown { prims: framed(&corners, if word.is_empty() { "OLE" } else { word }, meta), whole: false }
}

// ------------------------------------------------------------------------------------------------------ other drawings

/// Where a reference puts the points of its block.
struct Way {
    o: Vector3,
    x: Vector3,
    y: Vector3,
    z: Vector3,
}

impl Way {
    /// The way of one reference that is not an array.
    fn of(cell: &Insert) -> Option<Way> {
        let dot = |x: f64, y: f64, z: f64| EntityType::Point(acadrust::entities::Point::at(Vector3::new(x, y, z)));
        let of = cell.explode(&[dot(0.0, 0.0, 0.0), dot(1.0, 0.0, 0.0), dot(0.0, 1.0, 0.0), dot(0.0, 0.0, 1.0)]);
        let p: Vec<Vector3> = of.iter().filter_map(|e| if let EntityType::Point(p) = e { Some(p.location) } else { None }).collect();
        let [o, x, y, z] = p.as_slice() else { return None };
        Some(Way { o: *o, x: *x - *o, y: *y - *o, z: *z - *o })
    }

    fn at(&self, p: &[f64]) -> [f64; 3] {
        let q = self.o + self.x * p[0] + self.y * p[1] + self.z * p[2];
        [q.x, q.y, q.z]
    }

    fn all(&self, p: &[f64]) -> Vec<f64> {
        p.chunks_exact(3).flat_map(|c| self.at(c)).collect()
    }

    /// The scale and the turn, in degrees, when circles stay circles in the plan.
    fn plain(&self) -> Option<(f64, f64)> {
        let (a, b) = (self.x.length(), self.y.length());
        let flat = self.x.z.abs() + self.y.z.abs() < 1e-9 * (a + b);
        let turned = self.x.x * self.y.y - self.x.y * self.y.x;
        (flat && a > 0.0 && (a - b).abs() < 1e-9 * a && (turned - a * b).abs() < 1e-9 * a * b).then(|| (a, self.x.y.atan2(self.x.x).to_degrees()))
    }

    fn moved(&self, prim: &Prim, name: &str, parent: &str) -> Prim {
        let mut meta = crate::scene_emit::prim_meta(prim).clone();
        let k = (self.x.length() * self.y.length()).sqrt();
        meta.h = format!("{parent}/{}", meta.h);
        if meta.l != "0" {
            meta.l = format!("{name}|{}", meta.l);
        }
        meta.gw *= k;
        meta.lt.iter_mut().for_each(|x| *x *= k);
        let round = |c: &[f64; 3], r: f64, a0: f64, a1: f64, closed: bool, meta: Meta| {
            let sweep = (a1 - a0).rem_euclid(360.0);
            let sweep = if sweep < 1e-9 { 360.0 } else { sweep };
            let n = (sweep / 5.0).ceil().max(2.0) as usize;
            let steps = if closed { n } else { n + 1 };
            let p = (0..steps).flat_map(|i| {
                let t = (a0 + sweep * i as f64 / n as f64).to_radians();
                self.at(&[c[0] + r * t.cos(), c[1] + r * t.sin(), c[2]])
            });
            Prim::Poly { p: p.collect(), closed, meta }
        };
        match prim {
            Prim::Line { p, .. } => {
                let (a, b) = (self.at(&p[..3]), self.at(&p[3..]));
                Prim::Line { p: [a[0], a[1], a[2], b[0], b[1], b[2]], meta }
            }
            Prim::Poly { p, closed, .. } => Prim::Poly { p: self.all(p), closed: *closed, meta },
            Prim::Circle { c, r, .. } => match self.plain() {
                Some((k, _)) => Prim::Circle { c: self.at(c), r: r * k, meta },
                None => round(c, *r, 0.0, 360.0, true, meta),
            },
            Prim::Arc { c, r, a0, a1, .. } => match self.plain() {
                Some((k, turn)) => Prim::Arc { c: self.at(c), r: r * k, a0: a0 + turn, a1: a1 + turn, meta },
                None => round(c, *r, *a0, *a1, false, meta),
            },
            Prim::Text { p, s, h, rot, w, .. } => {
                // the row goes along its own direction, whatever the plane is turned by
                let t = rot.to_radians();
                let along = self.x * t.cos() + self.y * t.sin();
                let up = self.y.length();
                let wide = along.length();
                Prim::Text { p: self.at(p), s: s.clone(), h: h * up, rot: along.y.atan2(along.x).to_degrees(), w: w.map(|w| w * wide), meta }
            }
            Prim::Point { p, .. } => Prim::Point { p: self.at(p), meta },
            Prim::Face { p, fill, inv, .. } => Prim::Face { p: self.all(p), fill: *fill, inv: *inv, meta },
            Prim::Mesh { p, idx, .. } => Prim::Mesh { p: self.all(p), idx: idx.clone(), meta },
            Prim::Image { at, edge, file, .. } => Prim::Image { at: self.all(at), edge: self.all(edge), file: file.clone(), meta },
            Prim::Fill { loops, .. } => Prim::Fill { loops: loops.iter().map(|l| self.all(l)).collect(), meta },
        }
    }
}

/// Another drawing as this one refers to it.
pub(crate) struct Other {
    pub prims: Vec<Prim>,
    /// Its layers, with its name before theirs.
    pub layers: Vec<crate::scene::LayerInfo>,
    /// What of it is not shown.
    pub unsupported: HashMap<String, usize>,
}

/// The drawing behind a block that is a reference to a file, in the places of `cells`. `None`: the file is not there or
/// does not read.
pub(crate) fn other(doc: &CadDocument, block: &str, cells: &[Insert], parent: &str, most: usize) -> Option<Other> {
    let record = doc.block_records.get(block)?;
    if record.flags.is_xref_unloaded {
        return None; // whoever drew this one has put it aside
    }
    let said = record.xref_path.clone();
    // the name of the block only counts when the file says no path: another drawing may be called the same
    let file = if said.trim().is_empty() {
        crate::around::find(&format!("{block}.dwg")).or_else(|| crate::around::find(&format!("{block}.dxf")))?
    } else {
        crate::around::find(&said)?
    };
    let from = crate::around::drawing(&file)?;
    let scene = crate::around::within(&file, || crate::scene_emit::build_scene_limited(&from, most))?;
    let base = from.header.model_space_insertion_base;
    let mut prims = Vec::new();
    for cell in cells {
        let mut way = Way::of(cell)?;
        way.o = way.o - way.x * base.x - way.y * base.y - way.z * base.z;
        let room = most.saturating_sub(prims.len());
        prims.extend(scene.prims.iter().take(room).map(|p| way.moved(p, block, parent)));
    }
    let layers = scene.layers.into_iter().filter(|l| l.name != "0").map(|mut l| {
        l.name = format!("{block}|{}", l.name);
        l
    });
    Some(Other { prims, layers: layers.collect(), unsupported: scene.unsupported })
}
