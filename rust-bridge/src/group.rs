// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Many objects of a drawing at once: `select` finds them (in a frame, like another one, by their block), an edit with
//! `targets` changes them as one step of the history, `measure_many` adds their lengths and areas up, and `blocks` counts
//! what stands on the sheet.
use std::collections::{BTreeMap, HashMap, HashSet};

use acadrust::document::CadDocument;
use acadrust::entities::{EntityType, Insert, VertexFlags};
use acadrust::types::Handle;
use serde_json::{json, Value};

use crate::draw_ops::{hidden_layers, key_of, meta_of, parse_handle};
use crate::ifc_doc::ifc_edit::Touched;
use crate::ifc_doc::ApiErr;
use crate::modify::{targets_of, MAX_TARGETS};
use crate::outline::{corners, curves_of, upright, Outline};
use crate::plane_curves::{dist, meet, touch, Bounds, Curve, NOWHERE, P};
use crate::refusal::Refusal;
use crate::scene::Prim;
use crate::snap::{PickIndex, Run};

/// The edits that take `targets`.
const MANY: &[&str] =
    &["move", "rotate", "scale", "mirror", "clone", "delete", "explode", "set_layer", "set_color", "set_linetype", "set_lineweight"];

fn bad(reason: &str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).into()
}

// ------------------------------------------------------------------------------------------ an edit of many

/// One edit of many objects: the same for each of them. They turn and grow about one point: `about`, or the middle of them
/// all. What cannot be done with one of them (a line cannot be exploded) leaves it as it is, and `left` counts these.
pub(crate) fn edit(doc: &mut CadDocument, action: &str, e: &Value) -> Result<Touched, ApiErr> {
    if !MANY.contains(&action) {
        let r = Refusal::bad("one_target", format!("{action} takes one \"target\", not \"targets\" ({} take many)", MANY.join(", ")));
        return Err(r.param("targets").into());
    }
    let targets = targets_of(e)?;
    if targets.is_empty() {
        return Err(Refusal::bad("missing", "\"targets\" names no objects").param("targets").into());
    }
    if let Some(h) = targets.iter().find(|h| doc.get_entity(**h).is_none()) {
        return Err(("not_found".to_string(), format!("no entity with handle {}", key_of(*h))));
    }
    let mut p = e.get("params").filter(|p| p.is_object()).cloned().unwrap_or_else(|| json!({}));
    if matches!(action, "rotate" | "scale") && p.get("about").is_none_or(Value::is_null) {
        let b = targets.iter().filter_map(|h| doc.get_entity(*h)).fold(NOWHERE, |b, e| {
            let x = e.as_entity().bounding_box();
            [b[0].min(x.min.x), b[1].min(x.min.y), b[2].max(x.max.x), b[3].max(x.max.y)]
        });
        p["about"] = json!([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]);
    }
    let mut t = Touched::default();
    let mut left = 0;
    let mut why = None;
    for h in &targets {
        match crate::edit::cad_edit(doc, &json!({"action": action, "target": key_of(*h), "params": p})) {
            Ok(one) => {
                t.changed.extend(one.changed);
                t.created.extend(one.created);
                t.deleted.extend(one.deleted);
            }
            Err(cause) if action == "explode" => {
                left += 1;
                why = Some(cause);
            }
            Err(cause) => return Err(cause),
        }
    }
    if let (true, Some(cause)) = (left == targets.len(), why) {
        return Err(cause);
    }
    t.info.insert("count".into(), json!(targets.len() - left));
    if left > 0 {
        t.info.insert("left".into(), json!(left));
    }
    if !t.created.is_empty() {
        t.info.insert("new_handles".into(), json!(t.created));
    }
    Ok(t)
}

// ------------------------------------------------------------------------------------------ what is in a frame

/// A primitive of the scene as the straight and round lines that it shows; a text is its box, turned as it stands.
fn lines_of(prim: &Prim, near: &Bounds, f: &mut dyn FnMut(Curve) -> bool) -> bool {
    let mut path = |p: &[f64], closed: bool| {
        let n = p.len() / 3;
        let at = |i: usize| [p[(i % n) * 3], p[(i % n) * 3 + 1]];
        let pieces = if closed && n > 2 { n } else { n.saturating_sub(1) };
        (0..pieces).map(|i| Curve::Seg { a: at(i), b: at(i + 1) }).filter(|c| touch(&c.bounds(), near, 0.0)).any(&mut *f)
    };
    match prim {
        Prim::Line { p, .. } => f(Curve::Seg { a: [p[0], p[1]], b: [p[3], p[4]] }),
        Prim::Poly { p, closed, .. } => path(p, *closed),
        Prim::Face { p, .. } => path(p, true),
        Prim::Mesh { .. } => false,
        Prim::Image { edge, .. } => path(edge, true),
        Prim::Fill { loops, .. } => loops.iter().any(|l| path(l, true)),
        Prim::Circle { c, r, .. } => f(Curve::full_circle([c[0], c[1]], *r)),
        Prim::Arc { c, r, a0, a1, .. } => {
            let sweep = (a1 - a0).to_radians().rem_euclid(std::f64::consts::TAU);
            f(Curve::Arc { c: [c[0], c[1]], r: *r, a0: a0.to_radians(), sweep: if sweep < 1e-12 { std::f64::consts::TAU } else { sweep } })
        }
        Prim::Text { p, s, h, rot, w, .. } => {
            let q = crate::draw_ops::text_corners(p, s, *h, *rot, *w);
            (0..4).any(|i| f(Curve::Seg { a: [q[i].0, q[i].1], b: [q[(i + 1) % 4].0, q[(i + 1) % 4].1] }))
        }
        Prim::Point { .. } => false,
    }
}

/// Whether the primitive has something in the frame: a line of it goes through, or the frame lies on its filled inside.
fn reaches(prim: &Prim, b: &Bounds, frame: &Bounds) -> bool {
    if !touch(b, frame, 0.0) {
        return false;
    }
    let within = |p: P| p[0] >= frame[0] && p[1] >= frame[1] && p[0] <= frame[2] && p[1] <= frame[3];
    if within([b[0], b[1]]) && within([b[2], b[3]]) {
        return true;
    }
    let c = [[frame[0], frame[1]], [frame[2], frame[1]], [frame[2], frame[3]], [frame[0], frame[3]]];
    let sides = [0, 1, 2, 3].map(|i| Curve::Seg { a: c[i], b: c[(i + 1) % 4] });
    if lines_of(prim, frame, &mut |l| within(l.start()) || sides.iter().any(|s| !meet(&l, s, 0.0).is_empty())) {
        return true;
    }
    // the whole frame inside of a filled shape or of a text
    let mut odd = false;
    let ray = [c[0][0], c[0][1], b[2], c[0][1]];
    let filled = matches!(prim, Prim::Fill { .. } | Prim::Text { .. });
    if filled {
        lines_of(prim, &ray, &mut |l| {
            let (p, q) = (l.start(), l.end());
            if (p[1] > c[0][1]) != (q[1] > c[0][1]) && p[0] + (c[0][1] - p[1]) / (q[1] - p[1]) * (q[0] - p[0]) > c[0][0] {
                odd = !odd;
            }
            false
        });
    }
    odd
}

fn frame_of(v: &Value) -> Result<Option<Bounds>, ApiErr> {
    let Some(b) = v.get("box").filter(|b| !b.is_null()) else { return Ok(None) };
    let n: Option<Vec<f64>> = b.as_array().filter(|a| a.len() == 4).and_then(|a| a.iter().map(|x| x.as_f64().filter(|x| x.is_finite())).collect());
    let n = n.ok_or_else(|| ApiErr::from(Refusal::bad("bad_box", "\"box\" is [x0, y0, x1, y1]").param("box")))?;
    Ok(Some([n[0].min(n[2]), n[1].min(n[3]), n[0].max(n[2]), n[1].max(n[3])]))
}

/// The name of the block that a person sees: a dynamic block that was given a size of its own stands in the file under a
/// number (`*U12`).
struct Names<'a> {
    doc: &'a CadDocument,
    known: HashMap<&'a str, String>,
}

impl<'a> Names<'a> {
    fn new(doc: &'a CadDocument) -> Names<'a> {
        Names { doc, known: HashMap::new() }
    }

    fn of(&mut self, i: &'a Insert) -> &str {
        let doc = self.doc;
        self.known.entry(&i.block_name).or_insert_with(|| {
            let found = i.block_name.starts_with('*').then(|| doc.block_records.get(&i.block_name)).flatten();
            let whose = found.and_then(|r| doc.dynamic_block_definition(r.handle));
            let name = whose.and_then(|h| doc.block_records.iter().find(|r| r.handle == h)).map(|r| r.name.clone());
            name.unwrap_or_else(|| i.block_name.clone())
        })
    }
}

/// `select {box?, mode?: "inside"|"touch", like?: handle, block?: name, types?, layers?, handles?, hidden_layers?}`: the
/// objects of the drawing that answer to all of it, and what they come to: how many of each type, their box, the sum of
/// their lengths and of the areas of the closed ones. Without a question it is all that is seen. What lies on a hidden or a
/// locked layer is left out.
pub(crate) fn select(doc: &CadDocument, idx: &PickIndex, v: &Value) -> Result<Value, ApiErr> {
    let frame = frame_of(v)?;
    let touching = match v.get("mode").and_then(|x| x.as_str()) {
        None | Some("inside") => false,
        Some("touch") => true,
        Some(_) => return Err(Refusal::bad("bad_mode", "\"mode\" is \"inside\" or \"touch\"").param("mode").into()),
    };
    let word = |k: &str| v.get(k).and_then(|x| x.as_str()).filter(|s| !s.is_empty());
    let list = |k: &str| v.get(k).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).collect::<HashSet<_>>());
    let (types, layers) = (list("types"), list("layers"));
    let named: Option<HashSet<Handle>> = match v.get("handles") {
        Some(h) => Some(targets_of(&json!({"targets": h}))?.into_iter().collect()),
        None => None,
    };
    let mut names = Names::new(doc);
    let like = match word("like") {
        Some(h) => {
            let e = parse_handle(h).ok().and_then(|h| doc.get_entity(h));
            let e = e.ok_or_else(|| ApiErr::from(("not_found".to_string(), format!("no entity with handle {h}"))))?;
            let block = if let EntityType::Insert(i) = e { Some(names.of(i).to_string()) } else { None };
            Some((std::mem::discriminant(e), e.common().layer.as_str(), block))
        }
        None => None,
    };
    let hidden: HashSet<&str> = hidden_layers(&idx.scene, v).into_iter().collect();
    let locked: HashSet<&str> = doc.layers.iter().filter(|l| l.is_locked()).map(|l| l.name.as_str()).collect();
    let mut taken: HashSet<Handle> = HashSet::new();
    let mut out: Vec<Handle> = Vec::new();
    let mut all = NOWHERE;
    let mut on_locked = 0;
    let mut by_type: BTreeMap<String, usize> = BTreeMap::new();
    let mut sums = Sums::default();
    let box_of = |r: &Run| idx.bbox[r.start..r.end].iter().fold(NOWHERE, |b, x| [b[0].min(x[0]), b[1].min(x[1]), b[2].max(x[2]), b[3].max(x[3])]);
    for run in &idx.runs {
        let m = meta_of(&idx.scene.prims[run.start]);
        let b = box_of(run);
        if frame.is_some_and(|f| !touch(&b, &f, 0.0)) {
            continue;
        }
        let Some(h) = parse_handle(m.h.split('/').next().unwrap_or(&m.h)).ok() else { continue };
        let Some(e) = doc.get_entity(h).filter(|_| !taken.contains(&h) && named.as_ref().is_none_or(|n| n.contains(&h))) else { continue };
        let layer = e.common().layer.as_str();
        // what a hidden layer keeps from the eye is not there; a part of a block may lie on a layer of its own
        let seen = |i: usize| !hidden.contains(meta_of(&idx.scene.prims[i]).l.as_str());
        if hidden.contains(layer) || !(run.start..run.end).any(seen) {
            continue;
        }
        if let Some((kind, on, block)) = &like {
            let same = std::mem::discriminant(e) == *kind
                && match (block, e) {
                    // a block is the same block wherever it stands
                    (Some(name), EntityType::Insert(i)) => names.of(i).eq_ignore_ascii_case(name),
                    _ => layer.eq_ignore_ascii_case(on),
                };
            if !same {
                continue;
            }
        }
        if let Some(name) = word("block") {
            if !matches!(e, EntityType::Insert(i) if names.of(i).eq_ignore_ascii_case(name)) {
                continue;
            }
        }
        let ty = if m.h.contains('/') { "INSERT" } else { m.ty.as_str() };
        if types.as_ref().is_some_and(|t| !t.contains(ty)) || layers.as_ref().is_some_and(|l| !l.contains(layer)) {
            continue;
        }
        if let Some(f) = frame {
            let inside = b[0] >= f[0] && b[1] >= f[1] && b[2] <= f[2] && b[3] <= f[3];
            if !inside && !(touching && (run.start..run.end).any(|i| seen(i) && reaches(&idx.scene.prims[i], &idx.bbox[i], &f))) {
                continue;
            }
        }
        if locked.contains(layer) {
            on_locked += 1;
            continue;
        }
        if out.len() == MAX_TARGETS {
            return Err(bad("too_many", format!("more than {MAX_TARGETS} objects: take a smaller part")));
        }
        taken.insert(h);
        out.push(h);
        *by_type.entry(ty.to_string()).or_default() += 1;
        all = [all[0].min(b[0]), all[1].min(b[1]), all[2].max(b[2]), all[3].max(b[3])];
        sums.add(e);
    }
    let mut r = json!({
        "count": out.len(),
        "handles": out.iter().map(|h| key_of(*h)).collect::<Vec<_>>(),
        "by_type": by_type,
        "locked": on_locked,
        "bbox": if out.is_empty() || !all.iter().all(|x| x.is_finite()) { Value::Null } else { json!(all) },
    });
    sums.tell(&mut r);
    Ok(r)
}

// ------------------------------------------------------------------------------------------ lengths and areas

/// How long an object is, and the area of a closed one.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub(crate) struct Size {
    pub length: Option<f64>,
    pub area: Option<f64>,
    pub closed: bool,
}

/// The area inside of closed curves.
fn area_in(curves: &[Curve]) -> f64 {
    // seen from one of its own points, so that a house on a map keeps its digits
    let o = curves.first().map_or([0.0, 0.0], Curve::start);
    (curves.iter().map(|c| c.sector(o)).sum::<f64>() / 2.0).abs()
}

fn ring(p: &[P]) -> Vec<Curve> {
    (0..p.len()).map(|i| Curve::Seg { a: p[i], b: p[(i + 1) % p.len()] }).collect()
}

pub(crate) fn size_of(e: &EntityType) -> Option<Size> {
    let open = |l: f64| Some(Size { length: Some(l), area: None, closed: false });
    let whole = |l: f64, a: f64| Some(Size { length: Some(l), area: Some(a), closed: true });
    match e {
        EntityType::Line(l) => open(l.start.distance(&l.end)),
        EntityType::Polyline3D(p) => {
            let at: Vec<_> = p.vertices.iter().map(|v| v.position).collect();
            let closed = p.flags.closed && at.len() > 2;
            let l: f64 = at.windows(2).map(|w| w[0].distance(&w[1])).sum();
            if !closed {
                return open(l);
            }
            // of a closed one in space the area is that of its shadow on the plane
            let shadow: Vec<P> = at.iter().map(|p| [p.x, p.y]).collect();
            whole(l + at[at.len() - 1].distance(&at[0]), area_in(&ring(&shadow)))
        }
        EntityType::Hatch(h) => h.area().map(|a| Size { length: None, area: Some(a), closed: true }),
        EntityType::Solid(s) => {
            let r = ring(&[s.first_corner, s.second_corner, s.fourth_corner, s.third_corner].map(|p| [p.x, p.y]));
            whole(r.iter().map(Curve::length).sum(), area_in(&r))
        }
        // a smoothed one shows the points of its curve, and the corners that it was drawn by do not count
        EntityType::Polyline2D(p) if p.flags.is_spline_fit() => {
            let shown = p.vertices.iter().filter(|v| v.flags.bits() & VertexFlags::SPLINE_CONTROL.bits() == 0);
            let at: Vec<P> = shown.map(|v| [v.location.x, v.location.y]).collect();
            if p.flags.is_closed() {
                let r = ring(&at);
                return whole(r.iter().map(Curve::length).sum(), area_in(&r));
            }
            open(at.windows(2).map(|w| dist(w[0], w[1])).sum())
        }
        EntityType::Spline(s) if s.control_points.iter().any(|p| (p.z - s.control_points[0].z).abs() > 1e-9) => {
            let n = crate::outline::nurbs_of(s)?;
            open(n.space_length())
        }
        _ => {
            // a tilted circle is as long as one that lies flat
            let flat = upright(e).or_else(|| laid_flat(e))?;
            let o = Outline::of(&flat)?;
            // the ends of an open one that meet close it all the same
            let closed = o.closed || (o.curves.len() > 1 && dist(o.at(0.0), o.at(o.pieces())) <= 1e-9 * o.length());
            if closed { whole(o.length(), area_in(&o.curves)) } else { open(o.length()) }
        }
    }
}

/// The area that an open polyline would have if its ends were joined.
pub(crate) fn area_if_closed(e: &EntityType) -> Option<f64> {
    let (list, closed) = corners(&upright(e).or_else(|| laid_flat(e))?)?;
    (!closed && list.len() > 2).then(|| area_in(&curves_of(&list, true)))
}

/// An object of a tilted plane with its numbers as they are in that plane.
fn laid_flat(e: &EntityType) -> Option<EntityType> {
    let up = acadrust::types::Vector3::new(0.0, 0.0, 1.0);
    let mut e = e.clone();
    match &mut e {
        EntityType::Circle(c) => c.normal = up,
        EntityType::Arc(a) => a.normal = up,
        EntityType::LwPolyline(p) => p.normal = up,
        EntityType::Polyline2D(p) => p.normal = up,
        _ => return None,
    }
    Some(e)
}

/// The sums over many objects.
#[derive(Default)]
struct Sums {
    length: f64,
    lines: usize,
    area: f64,
    shapes: usize,
}

impl Sums {
    fn add(&mut self, e: &EntityType) {
        let Some(s) = size_of(e) else { return };
        if let Some(l) = s.length {
            self.length += l;
            self.lines += 1;
        }
        if let Some(a) = s.area {
            self.area += a;
            self.shapes += 1;
        }
    }

    fn tell(&self, r: &mut Value) {
        // `lines` and `shapes`: how many of the objects have a length, and how many an area
        for (k, x, n, of) in [("length", self.length, "lines", self.lines), ("area", self.area, "shapes", self.shapes)] {
            r[n] = json!(of);
            r[k] = if of > 0 { json!(x) } else { Value::Null };
        }
    }
}

/// `measure {handles: [...]}`: the lengths and the areas of many objects, added up.
pub(crate) fn measure_many(doc: &CadDocument, v: &Value) -> Result<Value, ApiErr> {
    let targets = targets_of(&json!({"targets": v["handles"]}))?;
    let mut sums = Sums::default();
    for h in &targets {
        sums.add(doc.get_entity(*h).ok_or_else(|| ("not_found".to_string(), format!("no entity with handle {}", key_of(*h))))?);
    }
    let mut r = json!({"count": targets.len(), "units": crate::scene_emit::ins_units_name(doc.header.insertion_units)});
    sums.tell(&mut r);
    Ok(r)
}

// ------------------------------------------------------------------------------------------ blocks

/// How many of each block stand in the model. Two of one block in one place, turned and sized alike, are one that somebody
/// put down twice: `duplicates` counts the ones too many.
pub(crate) fn count_blocks(doc: &CadDocument) -> HashMap<String, (usize, usize)> {
    let mut names = Names::new(doc);
    let mut places: HashSet<(String, [i64; 7])> = HashSet::new();
    let mut out: HashMap<String, (usize, usize)> = HashMap::new();
    for e in doc.model_space_entities() {
        let EntityType::Insert(i) = e else { continue };
        let name = names.of(i).to_string();
        let n = usize::from(i.column_count.max(1)) * usize::from(i.row_count.max(1));
        let round = |x: f64| (x * 1e6).round() as i64;
        let turn = i.rotation.rem_euclid(std::f64::consts::TAU);
        let turn = if std::f64::consts::TAU - turn < 1e-9 { 0.0 } else { turn };
        let p = i.insert_point;
        let place = [p.x, p.y, p.z, turn, i.x_scale(), i.y_scale(), i.normal.z].map(round);
        let x = out.entry(name.to_uppercase()).or_default();
        x.0 += n;
        if !places.insert((i.block_name.to_uppercase(), place)) {
            x.1 += n;
        }
    }
    out
}
