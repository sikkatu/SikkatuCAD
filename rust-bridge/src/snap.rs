// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What a finger or an agent needs to place a point on a drawing, and the numbers of a measurement (ТЗ 2, stage С7).
//!
//! - `snap_at {x, y, tol, kinds?, skip_layers?, hidden_layers?}`: the one point of the drawing that a point near `(x, y)` is drawn to,
//!   `{"snap": {x, y, kind, h, dist}}` or `{"snap": null}`. Kinds, in the order in which they win when several are
//!   within `tol`: `end` (a vertex, the ends of a line and of an arc), `intersection` (two lines, a line and a circle
//!   or an arc, two circles or arcs), `mid` (the middle of a segment or of an arc), `center` (of a circle or an arc),
//!   `node` (a POINT), `nearest` (the closest point on the outline). Within one kind the nearest point wins. `h` is
//!   the handle of the entity (the INSERT for what lies inside a block), as in `pick_at`.
//! - `measure_points {points, kind}`: `distance` (two points), `angle` (three points, the vertex is the second) and
//!   `area` (three or more points: the area and the perimeter of the closed outline), in drawing units. Points of
//!   three numbers `[x, y, z]` (all of them) are measured in space, the way the 3D viewer measures an IFC model: see
//!   [`measure_points_3d`].
//!
//! Both are plain arithmetic over what the scene already knows (`scene_emit::build_scene`): a session keeps that scene
//! between calls and drops it when the drawing changes, so a touch costs a scan, not a rebuild.
use std::cell::Cell;
use std::collections::HashSet;

use serde_json::{json, Value};

use crate::ifc_doc::ApiErr;
use crate::scene::{Prim, Scene};

/// The primitives `[start, end)` of one entity (a hatch, a block's content: several primitives under one handle).
#[derive(Clone)]
pub(crate) struct Run {
    pub start: usize,
    pub end: usize,
}

/// A scene prepared for touches: the box of every primitive, and the entity that each belongs to. A session keeps one
/// between touches (`drawing::Drawing::seen`), so that a touch is a scan over boxes and not a rebuild of the scene.
#[derive(Clone)]
pub(crate) struct PickIndex {
    pub scene: Scene,
    pub bbox: Vec<[f64; 4]>,
    /// The primitives of one entity follow each other in the scene; a handle that comes back later makes a run of its own
    /// and `pick_at` joins the two.
    pub runs: Vec<Run>,
    /// For every primitive: the boxes of its long outline, one per [`CHUNK`] segments (empty for what is short or not an
    /// outline). A touch rejects a whole chunk with one comparison, so a polyline of a hundred thousand vertices costs
    /// what lies near the finger and not what is in the file.
    pub chunks: Vec<Vec<[f64; 4]>>,
}

/// Segments to a chunk box, and the length (in vertices) from which an outline gets chunk boxes.
pub(crate) const CHUNK: usize = 32;
const LONG_PATH: usize = 4 * CHUNK;

/// The boxes of the chunks of an x, y, z outline: chunk `k` holds the segments `k * CHUNK ..`; a closed outline has one
/// more segment, from the last vertex to the first.
fn chunk_boxes(p: &[f64], closed: bool) -> Vec<[f64; 4]> {
    let n = p.len() / 3;
    if n < LONG_PATH {
        return Vec::new();
    }
    let nseg = if closed && n > 2 { n } else { n - 1 };
    let mut out = Vec::with_capacity(nseg / CHUNK + 1);
    let mut s = 0;
    while s < nseg {
        let end = (s + CHUNK).min(nseg);
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for k in s..=end {
            let v = if k < n { k } else { 0 };
            b = [b[0].min(p[v * 3]), b[1].min(p[v * 3 + 1]), b[2].max(p[v * 3]), b[3].max(p[v * 3 + 1])];
        }
        out.push(b);
        s = end;
    }
    out
}

/// The chunk boxes of a primitive (empty for most).
fn chunks_of(prim: &Prim) -> Vec<[f64; 4]> {
    match prim {
        Prim::Poly { p, closed, .. } => chunk_boxes(p, *closed),
        Prim::Face { p, .. } => chunk_boxes(p, true),
        _ => Vec::new(),
    }
}

impl PickIndex {
    pub(crate) fn build(scene: Scene) -> PickIndex {
        let bbox = scene.prims.iter().map(crate::draw_ops::prim_bbox).collect();
        let chunks = scene.prims.iter().map(chunks_of).collect();
        let runs = Self::runs_of(&scene);
        PickIndex { scene, bbox, runs, chunks }
    }

    /// For a scene that took primitives over from another one: `origin` says for each its number there (`None`: it is
    /// new), `bbox` and `chunks` are those of that scene.
    pub(crate) fn from_parts(scene: Scene, bbox: Vec<[f64; 4]>, mut chunks: Vec<Vec<[f64; 4]>>, origin: &[Option<usize>]) -> PickIndex {
        let pairs = || scene.prims.iter().zip(origin);
        let bbox = pairs().map(|(p, o)| o.map_or_else(|| crate::draw_ops::prim_bbox(p), |i| bbox[i])).collect();
        let chunks = pairs().map(|(p, o)| o.map_or_else(|| chunks_of(p), |i| std::mem::take(&mut chunks[i]))).collect();
        let runs = Self::runs_of(&scene);
        PickIndex { scene, bbox, runs, chunks }
    }

    fn runs_of(scene: &Scene) -> Vec<Run> {
        let mut runs: Vec<Run> = Vec::new();
        let mut last: Option<&str> = None;
        for (i, prim) in scene.prims.iter().enumerate() {
            let base = base_handle(&crate::draw_ops::meta_of(prim).h);
            if last == Some(base) {
                runs.last_mut().expect("a run is open").end = i + 1;
            } else {
                runs.push(Run { start: i, end: i + 1 });
                last = Some(base);
            }
        }
        runs
    }
}

fn bad(msg: impl Into<String>) -> ApiErr {
    ("bad_args".to_string(), msg.into())
}

fn need_num(v: &Value, key: &str) -> Result<f64, ApiErr> {
    v.get(key)
        .and_then(|x| x.as_f64())
        .filter(|x| x.is_finite())
        .ok_or_else(|| bad(format!("{key} (a number) is needed")))
}

/// The kinds, strongest first.
pub const KINDS: [&str; 6] = ["end", "intersection", "mid", "center", "node", "nearest"];

type P = [f64; 2];

fn dist2(a: P, b: P) -> f64 {
    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
    dx * dx + dy * dy
}

fn dist(a: P, b: P) -> f64 {
    dist2(a, b).sqrt()
}

fn norm360(a: f64) -> f64 {
    ((a % 360.0) + 360.0) % 360.0
}

/// A direction in degrees lies in the sweep from `a0` to `a1` (counter-clockwise); an equal pair is a full circle.
fn in_sweep(angle: f64, a0: f64, a1: f64) -> bool {
    let sweep = norm360(a1 - a0);
    let sweep = if sweep == 0.0 { 360.0 } else { sweep };
    norm360(angle - a0) <= sweep + 1e-9
}

/// A piece of an outline that points are taken from.
#[derive(Clone, Copy)]
enum Curve {
    Seg(P, P),
    /// Centre, radius, start and end angle in degrees; a circle has `full` set.
    Arc(P, f64, f64, f64, bool),
}

impl Curve {
    fn distance(&self, p: P) -> f64 {
        match *self {
            Curve::Seg(a, b) => dist(p, closest_on_segment(p, a, b)),
            Curve::Arc(..) => dist(p, self.nearest(p).unwrap_or(p)),
        }
    }

    /// The point of the curve that is closest to `p` (`None` for a circle seen from its centre).
    fn nearest(&self, p: P) -> Option<P> {
        match *self {
            Curve::Seg(a, b) => Some(closest_on_segment(p, a, b)),
            Curve::Arc(c, r, a0, a1, full) => {
                let d = dist(p, c);
                let ang = (p[1] - c[1]).atan2(p[0] - c[0]).to_degrees();
                if full || in_sweep(ang, a0, a1) {
                    if d == 0.0 {
                        return None;
                    }
                    return Some([c[0] + (p[0] - c[0]) / d * r, c[1] + (p[1] - c[1]) / d * r]);
                }
                let (e0, e1) = (arc_point(c, r, a0), arc_point(c, r, a1));
                Some(if dist(p, e0) <= dist(p, e1) { e0 } else { e1 })
            }
        }
    }

    fn on_arc(&self, q: P) -> bool {
        match *self {
            Curve::Arc(c, _, a0, a1, full) => full || in_sweep((q[1] - c[1]).atan2(q[0] - c[0]).to_degrees(), a0, a1),
            Curve::Seg(..) => true,
        }
    }
}

fn arc_point(c: P, r: f64, deg: f64) -> P {
    let (s, k) = deg.to_radians().sin_cos();
    [c[0] + r * k, c[1] + r * s]
}

fn closest_on_segment(p: P, a: P, b: P) -> P {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return a;
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
    [a[0] + t * dx, a[1] + t * dy]
}

/// The points where two curves meet.
fn meet(a: &Curve, b: &Curve) -> Vec<P> {
    match (*a, *b) {
        (Curve::Seg(p, q), Curve::Seg(r, s)) => seg_seg(p, q, r, s).into_iter().collect(),
        (Curve::Seg(p, q), arc @ Curve::Arc(..)) | (arc @ Curve::Arc(..), Curve::Seg(p, q)) => seg_arc(p, q, &arc),
        (x @ Curve::Arc(..), y @ Curve::Arc(..)) => arc_arc(&x, &y),
    }
}

fn seg_seg(p: P, q: P, r: P, s: P) -> Option<P> {
    let (d1, d2) = ([q[0] - p[0], q[1] - p[1]], [s[0] - r[0], s[1] - r[1]]);
    let den = d1[0] * d2[1] - d1[1] * d2[0];
    if den.abs() < 1e-12 * (d1[0].hypot(d1[1]) * d2[0].hypot(d2[1])).max(1e-300) {
        return None; // parallel (or a point)
    }
    let t = ((r[0] - p[0]) * d2[1] - (r[1] - p[1]) * d2[0]) / den;
    let u = ((r[0] - p[0]) * d1[1] - (r[1] - p[1]) * d1[0]) / den;
    const EPS: f64 = 1e-9;
    ((-EPS..=1.0 + EPS).contains(&t) && (-EPS..=1.0 + EPS).contains(&u)).then(|| [p[0] + t * d1[0], p[1] + t * d1[1]])
}

fn seg_arc(p: P, q: P, arc: &Curve) -> Vec<P> {
    let Curve::Arc(c, r, ..) = *arc else { return Vec::new() };
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let (fx, fy) = (p[0] - c[0], p[1] - c[1]);
    let a = dx * dx + dy * dy;
    if a == 0.0 {
        return Vec::new();
    }
    let b = 2.0 * (fx * dx + fy * dy);
    let k = fx * fx + fy * fy - r * r;
    let disc = b * b - 4.0 * a * k;
    if disc < 0.0 {
        return Vec::new();
    }
    let root = disc.sqrt();
    let mut ts = vec![(-b - root) / (2.0 * a)];
    if root > 0.0 {
        ts.push((-b + root) / (2.0 * a));
    }
    ts.into_iter()
        .filter(|t| (-1e-9..=1.0 + 1e-9).contains(t))
        .map(|t| [p[0] + t * dx, p[1] + t * dy])
        .filter(|pt| arc.on_arc(*pt))
        .collect()
}

fn arc_arc(x: &Curve, y: &Curve) -> Vec<P> {
    let (Curve::Arc(c1, r1, ..), Curve::Arc(c2, r2, ..)) = (*x, *y) else { return Vec::new() };
    let d = dist(c1, c2);
    if d == 0.0 || d > r1 + r2 || d < (r1 - r2).abs() {
        return Vec::new();
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h = (r1 * r1 - a * a).max(0.0).sqrt();
    let mid = [c1[0] + a * (c2[0] - c1[0]) / d, c1[1] + a * (c2[1] - c1[1]) / d];
    let (ox, oy) = (-(c2[1] - c1[1]) / d * h, (c2[0] - c1[0]) / d * h);
    let mut out = vec![[mid[0] + ox, mid[1] + oy]];
    if h > 0.0 {
        out.push([mid[0] - ox, mid[1] - oy]);
    }
    out.into_iter().filter(|p| x.on_arc(*p) && y.on_arc(*p)).collect()
}

/// The pieces of one primitive, one by one (no list is made: a spline of a hundred thousand segments is one primitive).
fn visit_curves(prim: &Prim, f: &mut dyn FnMut(Curve)) {
    fn xy(p: &[f64], i: usize) -> P {
        [p[i * 3], p[i * 3 + 1]]
    }
    fn path(p: &[f64], closed: bool, f: &mut dyn FnMut(Curve)) {
        let n = p.len() / 3;
        for i in 0..n.saturating_sub(1) {
            f(Curve::Seg(xy(p, i), xy(p, i + 1)));
        }
        if closed && n > 2 {
            f(Curve::Seg(xy(p, n - 1), xy(p, 0)));
        }
    }
    match prim {
        Prim::Line { p, .. } => f(Curve::Seg([p[0], p[1]], [p[3], p[4]])),
        Prim::Poly { p, closed, .. } => path(p, *closed, f),
        Prim::Face { p, .. } => path(p, true, f),
        Prim::Circle { c, r, .. } => f(Curve::Arc([c[0], c[1]], *r, 0.0, 360.0, true)),
        Prim::Arc { c, r, a0, a1, .. } => f(Curve::Arc([c[0], c[1]], *r, *a0, *a1, false)),
        Prim::Text { .. } | Prim::Point { .. } | Prim::Fill { .. } | Prim::Mesh { .. } | Prim::Image { .. } => {}
    }
}

/// The segments of an x, y, z outline whose chunk box, grown by `reach` (read again at every chunk: it shrinks as nearer
/// points are found), holds `(x, y)`: the others have nothing within `reach` of the point. `boxes` are the
/// [`chunk_boxes`] of the outline.
fn visit_path_near(p: &[f64], closed: bool, boxes: &[[f64; 4]], x: f64, y: f64, reach: &Cell<f64>, f: &mut dyn FnMut(Curve)) {
    let n = p.len() / 3;
    let nseg = if closed && n > 2 { n } else { n.saturating_sub(1) };
    let xy = |i: usize| -> P { [p[i * 3], p[i * 3 + 1]] };
    for (k, b) in boxes.iter().enumerate() {
        let tol = reach.get();
        if x < b[0] - tol || x > b[2] + tol || y < b[1] - tol || y > b[3] + tol {
            continue;
        }
        for s in k * CHUNK..((k + 1) * CHUNK).min(nseg) {
            f(Curve::Seg(xy(s), xy(if s + 1 < n { s + 1 } else { 0 })));
        }
    }
}

impl Curve {
    /// The box of the piece, grown by `tol`, holds the point: a piece that fails this has nothing within `tol`.
    fn reaches(&self, x: f64, y: f64, tol: f64) -> bool {
        let (lo, hi) = match *self {
            Curve::Seg(a, b) => ([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]),
            Curve::Arc(c, r, ..) => ([c[0] - r, c[1] - r], [c[0] + r, c[1] + r]),
        };
        x >= lo[0] - tol && x <= hi[0] + tol && y >= lo[1] - tol && y <= hi[1] + tol
    }
}

/// Where an entity is taken from: the handle without the part after the first `/` (the INSERT of a block's content).
fn base_handle(h: &str) -> &str {
    h.split_once('/').map(|(a, _)| a).unwrap_or(h)
}

#[derive(Clone)]
struct Best {
    /// The square of the distance (what is compared: no root is taken for a point that does not win) and the distance.
    d2: f64,
    d: f64,
    p: P,
    h: String,
}

fn offer(slot: &mut Option<Best>, d2: f64, p: P, h: &str) {
    if slot.as_ref().is_none_or(|b| d2 < b.d2) {
        *slot = Some(Best { d2, d: d2.sqrt(), p, h: base_handle(h).to_string() });
    }
}

/// `snap_at`: see the module text. `tol` is in drawing units.
pub(crate) fn snap_at(idx: &PickIndex, v: &Value) -> Result<Value, ApiErr> {
    let sc = &idx.scene;
    let (x, y) = (need_num(v, "x")?, need_num(v, "y")?);
    let tol = need_num(v, "tol")?;
    if tol <= 0.0 {
        return Err(bad("tol (a number above 0, in drawing units) is needed"));
    }
    let kinds: HashSet<&str> = match v.get("kinds") {
        None | Some(Value::Null) => KINDS.iter().copied().collect(),
        Some(Value::Array(a)) => {
            let mut set = HashSet::new();
            for k in a {
                let name = k.as_str().and_then(|s| KINDS.iter().copied().find(|c| *c == s));
                set.insert(name.ok_or_else(|| bad(format!("kinds: any of {}, not {k}", KINDS.join(", "))))?);
            }
            set
        }
        Some(_) => return Err(bad("kinds must be an array of names")),
    };
    let skip: Vec<&str> = v
        .get("skip_layers")
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(|s| s.as_str()).collect())
        .unwrap_or_default();
    let hidden = crate::draw_ops::hidden_layers(sc, v);
    let at: P = [x, y];
    let tol2 = tol * tol;

    let mut best: [Option<Best>; 6] = Default::default();
    let slot = |k: &str| KINDS.iter().position(|c| *c == k).expect("a known kind");
    let (s_end, s_cross, s_mid, s_center, s_node, s_near) =
        (slot("end"), slot("intersection"), slot("mid"), slot("center"), slot("node"), slot("nearest"));
    let (k_end, k_mid, k_center, k_node, k_near, k_cross) = (
        kinds.contains("end"),
        kinds.contains("mid"),
        kinds.contains("center"),
        kinds.contains("node"),
        kinds.contains("nearest"),
        kinds.contains("intersection"),
    );
    // the curves within `tol` of the point, for the intersections (an intersection near the point lies on both)
    let mut near: Vec<(Curve, &str)> = Vec::new();
    // how far from the point a segment can still matter: `tol` until the points that are wanted have been found
    let reach = Cell::new(tol);

    for (i, prim) in sc.prims.iter().enumerate() {
        let m = crate::draw_ops::meta_of(prim);
        if hidden.contains(&m.l.as_str()) || skip.contains(&m.l.as_str()) {
            continue;
        }
        let bb = idx.bbox[i];
        if x < bb[0] - tol || x > bb[2] + tol || y < bb[1] - tol || y > bb[3] + tol {
            continue;
        }
        if let Prim::Point { p, .. } = prim {
            if k_node {
                offer(&mut best[s_node], dist2(at, [p[0], p[1]]), [p[0], p[1]], &m.h);
            }
            continue;
        }
        let mut take = |c: Curve| {
            let r = if matches!(c, Curve::Seg(..)) { reach.get() } else { tol };
            if !c.reaches(x, y, r) {
                return;
            }
            match c {
                Curve::Seg(a, b) => {
                    // a point of the segment (an end, the middle) within `tol` makes the segment itself pass within `tol`
                    let q = closest_on_segment(at, a, b);
                    let d2 = dist2(at, q);
                    if d2 > tol2 {
                        return;
                    }
                    if k_end {
                        offer(&mut best[s_end], dist2(at, a), a, &m.h);
                        offer(&mut best[s_end], dist2(at, b), b, &m.h);
                    }
                    if k_mid {
                        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                        offer(&mut best[s_mid], dist2(at, mid), mid, &m.h);
                    }
                    if k_near {
                        offer(&mut best[s_near], d2, q, &m.h);
                    }
                    if k_cross && near.len() < MAX_NEAR {
                        near.push((c, &m.h));
                    }
                    // a segment that is farther than every point that is still wanted cannot change the answer
                    let need = |slot: &Option<Best>| slot.as_ref().map_or(tol, |b| b.d.min(tol));
                    let mut wanted = 0.0f64;
                    if k_end {
                        wanted = wanted.max(need(&best[s_end]));
                    }
                    if k_mid {
                        wanted = wanted.max(need(&best[s_mid]));
                    }
                    if k_near {
                        wanted = wanted.max(need(&best[s_near]));
                    }
                    if k_cross && near.len() < MAX_NEAR {
                        wanted = tol;
                    }
                    reach.set(wanted);
                }
                Curve::Arc(ce, r, a0, a1, full) => {
                    if k_center {
                        offer(&mut best[s_center], dist2(at, ce), ce, &m.h);
                    }
                    if !full {
                        if k_end {
                            for e in [arc_point(ce, r, a0), arc_point(ce, r, a1)] {
                                offer(&mut best[s_end], dist2(at, e), e, &m.h);
                            }
                        }
                        if k_mid {
                            // equal angles are a full turn, as in `in_sweep`
                            let sweep = norm360(a1 - a0);
                            let sweep = if sweep == 0.0 { 360.0 } else { sweep };
                            let mid = arc_point(ce, r, a0 + sweep / 2.0);
                            offer(&mut best[s_mid], dist2(at, mid), mid, &m.h);
                        }
                    }
                    let d = c.distance(at);
                    if d <= tol {
                        if k_near {
                            if let Some(n) = c.nearest(at) {
                                offer(&mut best[s_near], d * d, n, &m.h);
                            }
                        }
                        if k_cross && near.len() < MAX_NEAR {
                            near.push((c, &m.h));
                        }
                    }
                }
            }
        };
        match prim {
            Prim::Poly { p, closed, .. } if !idx.chunks[i].is_empty() => visit_path_near(p, *closed, &idx.chunks[i], x, y, &reach, &mut take),
            Prim::Face { p, .. } if !idx.chunks[i].is_empty() => visit_path_near(p, true, &idx.chunks[i], x, y, &reach, &mut take),
            _ => visit_curves(prim, &mut take),
        }
    }
    if k_cross {
        for i in 0..near.len() {
            for j in i + 1..near.len() {
                // two pieces of one entity that share an end meet there: that point is an `end`, not a crossing
                if near[i].1 == near[j].1 {
                    continue;
                }
                for p in meet(&near[i].0, &near[j].0) {
                    offer(&mut best[s_cross], dist2(at, p), p, near[i].1);
                }
            }
        }
    }
    // the strongest kind that has a point within the tolerance wins
    for (i, name) in KINDS.iter().enumerate() {
        if let Some(b) = &best[i] {
            if b.d <= tol {
                return Ok(json!({"snap": {"x": b.p[0], "y": b.p[1], "kind": name, "h": b.h, "dist": b.d}}));
            }
        }
    }
    Ok(json!({"snap": null}))
}

/// At most this many outline pieces within the tolerance are crossed with each other (a touch on a dense hatch
/// pattern must not cost a quadratic scan).
const MAX_NEAR: usize = 48;

fn points_of(v: &Value) -> Result<Vec<P>, ApiErr> {
    let arr = v.get("points").and_then(|p| p.as_array()).ok_or_else(|| bad("points: an array of [x, y] is needed"))?;
    arr.iter()
        .map(|p| {
            let c = p.as_array().filter(|c| c.len() >= 2);
            match c.and_then(|c| Some([c[0].as_f64()?, c[1].as_f64()?])) {
                Some(q) if q[0].is_finite() && q[1].is_finite() => Ok(q),
                _ => Err(bad(format!("points: [x, y] numbers, not {p}"))),
            }
        })
        .collect()
}

/// `measure_points {points, kind}`: see the module text.
pub(crate) fn measure_points(v: &Value) -> Result<Value, ApiErr> {
    if is_spatial(v)? {
        return measure_points_3d(v);
    }
    let pts = points_of(v)?;
    let kind = v.get("kind").and_then(|k| k.as_str()).ok_or_else(|| bad("kind: distance, angle or area"))?;
    match kind {
        "distance" => {
            if pts.len() != 2 {
                return Err(bad("distance takes two points"));
            }
            let (dx, dy) = (pts[1][0] - pts[0][0], pts[1][1] - pts[0][1]);
            Ok(json!({"kind": "distance", "distance": dx.hypot(dy), "dx": dx, "dy": dy, "angle": norm360(dy.atan2(dx).to_degrees())}))
        }
        "angle" => {
            if pts.len() != 3 {
                return Err(bad("angle takes three points; the vertex is the second"));
            }
            let (a, b, c) = (pts[0], pts[1], pts[2]);
            let (ab, cb) = ([a[0] - b[0], a[1] - b[1]], [c[0] - b[0], c[1] - b[1]]);
            let (ma, mc) = (ab[0].hypot(ab[1]), cb[0].hypot(cb[1]));
            if ma == 0.0 || mc == 0.0 {
                return Ok(json!({"kind": "angle", "degrees": 0.0, "degenerate": true}));
            }
            let cos = ((ab[0] * cb[0] + ab[1] * cb[1]) / (ma * mc)).clamp(-1.0, 1.0);
            Ok(json!({"kind": "angle", "degrees": cos.acos().to_degrees(), "degenerate": false}))
        }
        "area" => {
            if pts.len() < 3 {
                return Err(bad("area takes three points or more"));
            }
            let (mut sum, mut per) = (0.0, 0.0);
            for i in 0..pts.len() {
                let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                sum += p[0] * q[1] - q[0] * p[1];
                per += dist(p, q);
            }
            Ok(json!({"kind": "area", "area": sum.abs() / 2.0, "perimeter": per, "points": pts.len()}))
        }
        other => Err(bad(format!("kind: distance, angle or area, not {other}"))),
    }
}

type P3 = [f64; 3];

/// Points of exactly three numbers each ask for a measurement in space. A request that has some points of three
/// numbers and some of two is a mistake, not a plan view: it is refused.
fn is_spatial(v: &Value) -> Result<bool, ApiErr> {
    let Some(a) = v.get("points").and_then(|p| p.as_array()) else { return Ok(false) };
    let threes = a.iter().filter(|p| p.as_array().is_some_and(|c| c.len() == 3)).count();
    if threes == 0 {
        Ok(false)
    } else if threes == a.len() {
        Ok(true)
    } else {
        Err(bad("points: all of them [x, y], or all of them [x, y, z]"))
    }
}

fn points3_of(v: &Value) -> Result<Vec<P3>, ApiErr> {
    let arr = v.get("points").and_then(|p| p.as_array()).ok_or_else(|| bad("points: an array of [x, y, z] is needed"))?;
    arr.iter()
        .map(|p| {
            let c = p.as_array().filter(|c| c.len() == 3);
            match c.and_then(|c| Some([c[0].as_f64()?, c[1].as_f64()?, c[2].as_f64()?])) {
                Some(q) if q.iter().all(|x| x.is_finite()) => Ok(q),
                _ => Err(bad(format!("points: [x, y, z] numbers, not {p}"))),
            }
        })
        .collect()
}

fn sub3(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len3(a: P3) -> f64 {
    dot3(a, a).sqrt()
}

/// `measure_points` for points in space (`[x, y, z]`, all of them), in the unit of the model:
///
/// - `distance`: `{distance, dx, dy, dz, horizontal, angle, slope}`; `horizontal` is the length of the plan view,
///   `angle` the direction of the plan view (0 to 360, from +X), `slope` the rise of the segment in degrees (-90 to 90).
/// - `angle`: the angle at the second point between the rays to the first and the third, 0 to 180, in space.
/// - `area`: `{area, perimeter, points, normal, flatness}` of the closed outline (the vector area of the polygon, which
///   is the true area of a flat outline in any position); `flatness` is how far the points lie from the plane of the
///   outline (the largest distance), so that an outline that is not flat says so; `normal` is null for a degenerate one.
pub(crate) fn measure_points_3d(v: &Value) -> Result<Value, ApiErr> {
    let pts = points3_of(v)?;
    let kind = v.get("kind").and_then(|k| k.as_str()).ok_or_else(|| bad("kind: distance, angle or area"))?;
    match kind {
        "distance" => {
            if pts.len() != 2 {
                return Err(bad("distance takes two points"));
            }
            let d = sub3(pts[1], pts[0]);
            let horizontal = d[0].hypot(d[1]);
            Ok(json!({
                "kind": "distance", "distance": len3(d), "dx": d[0], "dy": d[1], "dz": d[2],
                "horizontal": horizontal,
                "angle": norm360(d[1].atan2(d[0]).to_degrees()),
                "slope": d[2].atan2(horizontal).to_degrees(),
            }))
        }
        "angle" => {
            if pts.len() != 3 {
                return Err(bad("angle takes three points; the vertex is the second"));
            }
            let (ab, cb) = (sub3(pts[0], pts[1]), sub3(pts[2], pts[1]));
            let (ma, mc) = (len3(ab), len3(cb));
            if ma == 0.0 || mc == 0.0 {
                return Ok(json!({"kind": "angle", "degrees": 0.0, "degenerate": true}));
            }
            let cos = (dot3(ab, cb) / (ma * mc)).clamp(-1.0, 1.0);
            Ok(json!({"kind": "angle", "degrees": cos.acos().to_degrees(), "degenerate": false}))
        }
        "area" => {
            if pts.len() < 3 {
                return Err(bad("area takes three points or more"));
            }
            // The first point is the origin: a model far from its origin keeps its digits in the products.
            let rel: Vec<P3> = pts.iter().map(|p| sub3(*p, pts[0])).collect();
            let (mut sum, mut per) = ([0.0; 3], 0.0);
            for i in 0..rel.len() {
                let (p, q) = (rel[i], rel[(i + 1) % rel.len()]);
                let c = cross3(p, q);
                for k in 0..3 {
                    sum[k] += c[k];
                }
                per += len3(sub3(q, p));
            }
            let area = len3(sum) / 2.0;
            let normal = if area > 0.0 { Some([sum[0] / (2.0 * area), sum[1] / (2.0 * area), sum[2] / (2.0 * area)]) } else { None };
            let flatness = match normal {
                Some(n) => {
                    let mut c = [0.0; 3];
                    for p in &rel {
                        for k in 0..3 {
                            c[k] += p[k] / rel.len() as f64;
                        }
                    }
                    rel.iter().map(|p| dot3(sub3(*p, c), n).abs()).fold(0.0, f64::max)
                }
                None => 0.0,
            };
            Ok(json!({"kind": "area", "area": area, "perimeter": per, "points": pts.len(), "normal": normal, "flatness": flatness}))
        }
        other => Err(bad(format!("kind: distance, angle or area, not {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn two_segments_cross_where_they_do() {
        let p = seg_seg([0.0, 0.0], [10.0, 10.0], [0.0, 10.0], [10.0, 0.0]).unwrap();
        assert!(near(p[0], 5.0) && near(p[1], 5.0));
        assert!(seg_seg([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]).is_none(), "parallel");
        assert!(seg_seg([0.0, 0.0], [1.0, 1.0], [5.0, 0.0], [5.0, 10.0]).is_none(), "the lines cross, the segments do not");
    }

    #[test]
    fn a_segment_meets_a_circle_and_an_arc_only_within_the_sweep() {
        let circle = Curve::Arc([0.0, 0.0], 5.0, 0.0, 360.0, true);
        let pts = meet(&Curve::Seg([-10.0, 0.0], [10.0, 0.0]), &circle);
        assert_eq!(pts.len(), 2);
        let arc = Curve::Arc([0.0, 0.0], 5.0, 0.0, 90.0, false);
        let pts = meet(&Curve::Seg([-10.0, 0.0], [10.0, 0.0]), &arc);
        assert_eq!(pts.len(), 1, "{pts:?}");
        assert!(near(pts[0][0], 5.0) && near(pts[0][1], 0.0));
        assert!(meet(&Curve::Seg([-10.0, 6.0], [10.0, 6.0]), &circle).is_empty(), "misses");
        // tangent: one point
        assert_eq!(meet(&Curve::Seg([-10.0, 5.0], [10.0, 5.0]), &circle).len(), 1);
    }

    #[test]
    fn two_circles_meet_in_two_points() {
        let a = Curve::Arc([0.0, 0.0], 5.0, 0.0, 360.0, true);
        let b = Curve::Arc([6.0, 0.0], 5.0, 0.0, 360.0, true);
        let mut pts = meet(&a, &b);
        pts.sort_by(|p, q| p[1].partial_cmp(&q[1]).unwrap());
        assert_eq!(pts.len(), 2);
        assert!(near(pts[0][0], 3.0) && near(pts[0][1], -4.0) && near(pts[1][1], 4.0), "{pts:?}");
        assert!(meet(&a, &Curve::Arc([20.0, 0.0], 5.0, 0.0, 360.0, true)).is_empty());
    }

    #[test]
    fn the_numbers_of_a_measurement() {
        let d = measure_points(&json!({"kind": "distance", "points": [[0, 0], [3, 4]]})).unwrap();
        assert!(near(d["distance"].as_f64().unwrap(), 5.0) && near(d["dx"].as_f64().unwrap(), 3.0));
        let a = measure_points(&json!({"kind": "angle", "points": [[1, 0], [0, 0], [0, 1]]})).unwrap();
        assert!(near(a["degrees"].as_f64().unwrap(), 90.0) && a["degenerate"] == false);
        let a = measure_points(&json!({"kind": "angle", "points": [[0, 0], [0, 0], [0, 1]]})).unwrap();
        assert_eq!((a["degrees"].as_f64(), a["degenerate"].as_bool()), (Some(0.0), Some(true)));
        let s = measure_points(&json!({"kind": "area", "points": [[0, 0], [4, 0], [4, 3], [0, 3]]})).unwrap();
        assert!(near(s["area"].as_f64().unwrap(), 12.0) && near(s["perimeter"].as_f64().unwrap(), 14.0));
        // the orientation does not change the area
        let s = measure_points(&json!({"kind": "area", "points": [[0, 3], [4, 3], [4, 0], [0, 0]]})).unwrap();
        assert!(near(s["area"].as_f64().unwrap(), 12.0));
        for bad_req in [
            json!({"kind": "distance", "points": [[0, 0]]}),
            json!({"kind": "angle", "points": [[0, 0], [1, 1]]}),
            json!({"kind": "area", "points": [[0, 0], [1, 1]]}),
            json!({"kind": "volume", "points": [[0, 0], [1, 1]]}),
            json!({"kind": "distance", "points": [[0, "x"], [1, 1]]}),
            json!({"kind": "distance"}),
        ] {
            assert_eq!(measure_points(&bad_req).unwrap_err().0, "bad_args", "{bad_req}");
        }
    }

    #[test]
    fn points_in_space_are_measured_in_space() {
        // 1-2-2 is a 3 long segment; its plan view is 2.236 long and it rises by atan(2 / sqrt 5).
        let d = measure_points(&json!({"kind": "distance", "points": [[0, 0, 0], [1, 2, 2]]})).unwrap();
        assert!(near(d["distance"].as_f64().unwrap(), 3.0) && near(d["dz"].as_f64().unwrap(), 2.0));
        assert!(near(d["horizontal"].as_f64().unwrap(), 5f64.sqrt()), "{d}");
        assert!(near(d["slope"].as_f64().unwrap(), (2.0f64).atan2(5f64.sqrt()).to_degrees()));
        assert!(near(d["angle"].as_f64().unwrap(), (2.0f64).atan2(1.0).to_degrees()));
        // straight down: the slope is -90, the plan view has no length
        let d = measure_points(&json!({"kind": "distance", "points": [[1, 1, 5], [1, 1, 2]]})).unwrap();
        assert!(near(d["slope"].as_f64().unwrap(), -90.0) && near(d["horizontal"].as_f64().unwrap(), 0.0));
        // the angle at the second point, in space
        let a = measure_points(&json!({"kind": "angle", "points": [[1, 0, 0], [0, 0, 0], [0, 0, 2]]})).unwrap();
        assert!(near(a["degrees"].as_f64().unwrap(), 90.0) && a["degenerate"] == false);
        let a = measure_points(&json!({"kind": "angle", "points": [[1, 0, 0], [0, 0, 0], [1, 0, 1]]})).unwrap();
        assert!(near(a["degrees"].as_f64().unwrap(), 45.0), "{a}");
        let a = measure_points(&json!({"kind": "angle", "points": [[0, 0, 1], [0, 0, 1], [0, 0, 3]]})).unwrap();
        assert_eq!(a["degenerate"], true);
        // a 4 x 3 rectangle standing on edge and tilted: 12 square units, flat, the normal is a unit vector
        let (c, s) = (0.6f64, 0.8f64);
        let rect = json!({"kind": "area", "points": [[0, 0, 0], [4, 0, 0], [4, 5.0 * c, 5.0 * s], [0, 5.0 * c, 5.0 * s]]});
        let r = measure_points(&rect).unwrap();
        assert!(near(r["area"].as_f64().unwrap(), 20.0) && near(r["perimeter"].as_f64().unwrap(), 18.0), "{r}");
        assert!(r["flatness"].as_f64().unwrap() < 1e-9);
        let n: Vec<f64> = r["normal"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert!(near(n.iter().map(|x| x * x).sum::<f64>(), 1.0), "{n:?}");
        // the order of the points does not change the area, far from the origin the digits stay
        let far = json!({"kind": "area", "points": [[1e6, 1e6, 100], [1e6, 1e6 + 3.0, 100], [1e6 + 4.0, 1e6 + 3.0, 100], [1e6 + 4.0, 1e6, 100]]});
        assert!(near(measure_points(&far).unwrap()["area"].as_f64().unwrap(), 12.0));
        // an outline that is not flat says so: one corner of the quad is lifted by 1
        let warped = json!({"kind": "area", "points": [[0, 0, 0], [2, 0, 0], [2, 2, 1], [0, 2, 0]]});
        assert!(measure_points(&warped).unwrap()["flatness"].as_f64().unwrap() > 0.1);
        // three points on a line: no area, no normal
        let line = measure_points(&json!({"kind": "area", "points": [[0, 0, 0], [1, 1, 1], [2, 2, 2]]})).unwrap();
        assert!(near(line["area"].as_f64().unwrap(), 0.0) && line["normal"].is_null());
        // points of two numbers still measure on the plan, and the two kinds do not mix
        let d = measure_points(&json!({"kind": "distance", "points": [[0, 0], [3, 4]]})).unwrap();
        assert!(d.get("dz").is_none());
        for bad_req in [
            json!({"kind": "distance", "points": [[0, 0, 0], [1, 1]]}),
            json!({"kind": "distance", "points": [[0, 0, 0]]}),
            json!({"kind": "area", "points": [[0, 0, 0], [1, 1, 1]]}),
            json!({"kind": "distance", "points": [[0, 0, "z"], [1, 1, 1]]}),
        ] {
            assert_eq!(measure_points(&bad_req).unwrap_err().0, "bad_args", "{bad_req}");
        }
    }
}
