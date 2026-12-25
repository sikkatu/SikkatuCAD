// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The tools that change objects by one another: `trim`, `extend` and `join` here, `fillet` and `chamfer` (`corner.rs`),
//! `offset` (`parallel.rs`) and `stretch` (`stretch.rs`).
//!
//! A tool makes a [`Plan`] and changes nothing: which objects take another form, which come and which go. The edit carries the
//! plan out; the op `preview` tells the screen the lines that would go and come, so a finger sees what it is about to do.
//!
//! What stops a cut is everything that is seen on the sheet, the content of blocks too, and not what stands on it as a word:
//! texts, dimensions, leaders and hatches. Only an object of the drawing itself is cut, not a part of a block.
use std::collections::HashSet;

use acadrust::document::CadDocument;
use acadrust::entities::{Arc, EntityType, Line};
use acadrust::types::{Handle, Vector3};
use serde_json::{json, Map, Value};

use crate::draw_ops::{fresh_copy, key_of, meta_of, parse_handle, prim_bbox};
use crate::ifc_doc::ifc_edit::Touched;
use crate::ifc_doc::ApiErr;
use crate::outline::{self, corners, curves_of, piece, upright, with_corners, Corner, Outline, SAME};
use crate::plane_curves::{dist, grow, meet, touch, Bounds, Curve, NOWHERE, P};
use crate::refusal::Refusal;
use crate::scene::Prim;
use crate::snap::PickIndex;

/// The edits that are made by a [`Plan`].
pub(crate) const ACTIONS: &[&str] = &["trim", "extend", "fillet", "chamfer", "offset", "join", "stretch"];

/// Most points of the way of a finger, and most objects that one edit names.
const MAX_WAY: usize = 2000;
pub(crate) const MAX_TARGETS: usize = 200_000;
/// A polyline of more pieces is not looked through for places where it crosses itself.
const MAX_OWN: usize = 2000;

/// What a tool is about to do.
#[derive(Default)]
pub(crate) struct Plan {
    /// Objects that take another form and keep their handles.
    pub changed: Vec<(Handle, EntityType)>,
    pub created: Vec<EntityType>,
    pub deleted: Vec<Handle>,
    /// The lines that go and the lines that come, for the screen.
    pub gone: Vec<Curve>,
    pub come: Vec<Curve>,
    pub info: Map<String, Value>,
}

impl Plan {
    fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.created.is_empty() && self.deleted.is_empty()
    }

    /// The answer of `preview`.
    pub(crate) fn json(&self) -> Value {
        let mut out = self.info.clone();
        out.insert("gone".into(), Value::Array(self.gone.iter().map(shape).collect()));
        out.insert("come".into(), Value::Array(self.come.iter().map(shape).collect()));
        out.insert("changed".into(), json!(self.changed.iter().map(|(h, _)| key_of(*h)).collect::<Vec<_>>()));
        out.insert("deleted".into(), json!(self.deleted.iter().map(|h| key_of(*h)).collect::<Vec<_>>()));
        out.insert("created".into(), json!(self.created.len()));
        Value::Object(out)
    }

    pub(crate) fn carry_out(self, doc: &mut CadDocument) -> Result<Touched, ApiErr> {
        let mut t = Touched { info: self.info, ..Touched::default() };
        for (h, new) in self.changed {
            let Some(place) = doc.get_entity_mut(h) else { continue };
            *place = new;
            // the bytes of the file say what it was
            place.common_mut().raw_record = None;
            t.changed.push(key_of(h));
        }
        for h in self.deleted {
            if doc.remove_entity(h).is_some() {
                t.deleted.push(key_of(h));
            }
        }
        for e in self.created {
            let h = doc.add_entity(e).map_err(|m| ("edit_failed".to_string(), format!("cannot add an object: {m}")))?;
            t.created.push(key_of(h));
        }
        t.info.insert("new_handles".into(), json!(t.created));
        Ok(t)
    }
}

/// A curve as `pick_at` writes the shapes of an object.
fn shape(c: &Curve) -> Value {
    match c {
        Curve::Seg { a, b } => json!({"k": "line", "p": [a[0], a[1], b[0], b[1]]}),
        Curve::Arc { c, r, sweep, .. } if sweep.abs() >= std::f64::consts::TAU => json!({"k": "circle", "c": c, "r": r}),
        Curve::Arc { c, r, a0, sweep } => {
            let (a, b) = if *sweep > 0.0 { (*a0, a0 + sweep) } else { (a0 + sweep, *a0) };
            json!({"k": "arc", "c": c, "r": r, "a0": a.to_degrees(), "a1": b.to_degrees()})
        }
        _ => json!({"k": "poly", "p": c.flat().iter().flatten().collect::<Vec<_>>(), "closed": false}),
    }
}

// ------------------------------------------------------------------------------------------ what a request says

pub(crate) fn bad(reason: &str, msg: impl Into<String>) -> Refusal {
    Refusal::bad(reason, msg)
}

pub(crate) fn number(p: &Value, key: &str) -> Result<Option<f64>, ApiErr> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_f64().filter(|x| x.is_finite()) {
            Some(x) => Ok(Some(x)),
            None => Err(bad("bad_number", format!("\"{key}\" is a number")).param(&format!("params.{key}")).into()),
        },
    }
}

pub(crate) fn need(p: &Value, key: &str) -> Result<f64, ApiErr> {
    number(p, key)?.ok_or_else(|| bad("missing", format!("params need \"{key}\" (a number)")).param(&format!("params.{key}")).into())
}

/// A distance in drawing units, zero or more.
pub(crate) fn distance(p: &Value, key: &str) -> Result<f64, ApiErr> {
    let x = need(p, key)?;
    if x < 0.0 {
        return Err(bad("negative", format!("\"{key}\" is zero or more")).param(&format!("params.{key}")).into());
    }
    Ok(x)
}

fn point_in(v: &Value) -> Option<P> {
    let a = v.as_array().filter(|a| a.len() >= 2)?;
    let p = [a[0].as_f64()?, a[1].as_f64()?];
    p.iter().all(|x| x.is_finite()).then_some(p)
}

pub(crate) fn point(p: &Value, key: &str) -> Result<Option<P>, ApiErr> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match point_in(v) {
            Some(q) => Ok(Some(q)),
            None => Err(bad("bad_point", format!("\"{key}\" is [x, y]")).param(&format!("params.{key}")).into()),
        },
    }
}

/// The handles that an edit names: `target`, or `targets` for many.
pub(crate) fn targets_of(e: &Value) -> Result<Vec<Handle>, ApiErr> {
    let mut out = Vec::new();
    if let Some(list) = e.get("targets").and_then(|x| x.as_array()) {
        if list.len() > MAX_TARGETS {
            return Err(bad("too_many", format!("\"targets\" holds at most {MAX_TARGETS} handles")).param("targets").into());
        }
        let mut seen = HashSet::with_capacity(list.len());
        for h in list {
            let h = h.as_str().ok_or_else(|| ApiErr::from(bad("bad_handle", "\"targets\" are handles (texts)").param("targets")))?;
            let h = parse_handle(h)?;
            if seen.insert(h) {
                out.push(h);
            }
        }
    } else if let Some(h) = e.get("target").and_then(|x| x.as_str()).filter(|h| !h.is_empty()) {
        out.push(parse_handle(h)?);
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------ the sheet

/// The drawing as a tool sees it.
pub(crate) struct Sheet<'a> {
    pub doc: &'a CadDocument,
    idx: &'a PickIndex,
    hidden: HashSet<&'a str>,
    locked: HashSet<&'a str>,
}

/// An object that a tool took hold of, seen from above.
pub(crate) struct Held {
    pub h: Handle,
    pub e: EntityType,
    pub o: Outline,
}

impl Held {
    pub(crate) fn of(doc: &CadDocument, h: Handle) -> Option<Held> {
        let e = upright(doc.get_entity(h)?)?;
        let o = Outline::of(&e).filter(|o| o.length() > 0.0)?;
        Some(Held { h, e, o })
    }

    /// The curves of an object that is not in the drawing yet.
    pub(crate) fn of_object(e: &EntityType) -> Option<Outline> {
        Outline::of(&upright(e)?)
    }

    /// The height that the object lies at.
    pub(crate) fn z(&self) -> f64 {
        match &self.e {
            EntityType::Line(l) => l.start.z,
            EntityType::Circle(c) => c.center.z,
            EntityType::Arc(a) => a.center.z,
            EntityType::Ellipse(x) => x.center.z,
            EntityType::LwPolyline(p) => p.elevation,
            EntityType::Polyline2D(p) => p.elevation,
            _ => 0.0,
        }
    }
}

/// Words on the sheet, and what is no line: a cut goes past them.
const NO_EDGE: &[&str] =
    &["TEXT", "MTEXT", "ATTRIB", "ATTDEF", "DIMENSION", "LEADER", "MLEADER", "HATCH", "POINT", "TOLERANCE", "TABLE", "IMAGE", "OLE2FRAME", "UNDERLAY"];

/// Files round their numbers: ends that miss by this much meet.
fn gap(a: &Curve, b: &Curve) -> f64 {
    1e-6 * a.length().max(b.length())
}

fn curves_of_prim(prim: &Prim, area: &Bounds, out: &mut Vec<Curve>) {
    let mut path = |p: &[f64], closed: bool| {
        let n = p.len() / 3;
        let at = |i: usize| [p[i * 3], p[i * 3 + 1]];
        let pieces = if closed && n > 2 { n } else { n.saturating_sub(1) };
        out.extend((0..pieces).map(|i| Curve::Seg { a: at(i), b: at((i + 1) % n) }).filter(|s| touch(&s.bounds(), area, 0.0)));
    };
    match prim {
        Prim::Line { p, .. } => out.push(Curve::Seg { a: [p[0], p[1]], b: [p[3], p[4]] }),
        Prim::Poly { p, closed, .. } => path(p, *closed),
        Prim::Face { p, .. } => path(p, true),
        Prim::Circle { c, r, .. } => out.push(Curve::full_circle([c[0], c[1]], *r)),
        Prim::Arc { c, r, a0, a1, .. } => {
            let sweep = (a1 - a0).to_radians().rem_euclid(std::f64::consts::TAU);
            let sweep = if sweep < 1e-12 { std::f64::consts::TAU } else { sweep };
            out.push(Curve::Arc { c: [c[0], c[1]], r: *r, a0: a0.to_radians(), sweep });
        }
        Prim::Text { .. } | Prim::Point { .. } | Prim::Fill { .. } | Prim::Mesh { .. } | Prim::Image { .. } => {}
    }
}

impl<'a> Sheet<'a> {
    /// `p` may name the layers that the screen does not show (`hidden_layers`); otherwise those that are off or frozen.
    pub(crate) fn new(doc: &'a CadDocument, idx: &'a PickIndex, p: &'a Value) -> Sheet<'a> {
        let hidden = crate::draw_ops::hidden_layers(&idx.scene, p).into_iter().collect();
        let locked = doc.layers.iter().filter(|l| l.is_locked()).map(|l| l.name.as_str()).collect();
        Sheet { doc, idx, hidden, locked }
    }

    pub(crate) fn may_change(&self, layer: &str) -> bool {
        !self.hidden.contains(layer) && !self.locked.contains(layer)
    }

    /// The handle, the type and the box of every object that is seen, and whether it is of the drawing itself.
    fn runs(&self) -> impl Iterator<Item = (&'a str, &'a str, Bounds, std::ops::Range<usize>)> + '_ {
        self.idx.runs.iter().filter_map(|r| {
            let m = meta_of(&self.idx.scene.prims[r.start]);
            if self.hidden.contains(m.l.as_str()) && !m.h.contains('/') {
                return None;
            }
            let b = self.idx.bbox[r.start..r.end].iter().fold(NOWHERE, |b, x| [b[0].min(x[0]), b[1].min(x[1]), b[2].max(x[2]), b[3].max(x[3])]);
            Some((m.h.as_str(), m.ty.as_str(), b, r.start..r.end))
        })
    }

    /// The objects of the drawing that have something in this part of the sheet, each once.
    pub(crate) fn touching(&self, area: &Bounds) -> Vec<Handle> {
        let mut seen = HashSet::new();
        let found = self.runs().filter(|(_, _, b, _)| touch(b, area, 0.0)).filter_map(|(h, _, _, _)| crate::stretch::own_handle(h));
        found.filter(|h| seen.insert(*h)).collect()
    }

    /// The box of all that is seen.
    fn all(&self) -> Bounds {
        self.runs().fold(NOWHERE, |mut b, (_, _, x, _)| {
            if x[0].is_finite() && x[3].is_finite() {
                grow(&mut b, [x[0], x[1]]);
                grow(&mut b, [x[2], x[3]]);
            }
            b
        })
    }

    /// What stops a cut in this part of the sheet, but for the object `own`.
    fn edges(&self, area: &Bounds, own: Handle) -> Vec<Curve> {
        let own = key_of(own);
        let mut out = Vec::new();
        for (h, ty, b, prims) in self.runs() {
            if h == own || !touch(&b, area, 0.0) {
                continue;
            }
            // a bend, an ellipse and a spline are chords in the scene; the object has them as they are
            if !h.contains('/') && matches!(ty, "LWPOLYLINE" | "POLYLINE2D" | "ELLIPSE" | "SPLINE") {
                if let Some(held) = parse_handle(h).ok().and_then(|h| Held::of(self.doc, h)) {
                    out.extend(held.o.curves.into_iter().filter(|c| touch(&c.bounds(), area, 0.0)));
                    continue;
                }
            }
            for i in prims {
                let m = meta_of(&self.idx.scene.prims[i]);
                if !NO_EDGE.contains(&m.ty.as_str()) && !self.hidden.contains(m.l.as_str()) && touch(&self.idx.bbox[i], area, 0.0) {
                    curves_of_prim(&self.idx.scene.prims[i], area, &mut out);
                }
            }
        }
        out
    }

    /// The objects that a tool can take within `tol` of a point, the nearest first, each with the place on it.
    pub(crate) fn near(&self, at: P, tol: f64) -> Vec<(Held, f64, f64)> {
        let spot = [at[0], at[1], at[0], at[1]];
        let mut out: Vec<(Held, f64, f64)> = self
            .runs()
            .filter(|(h, ty, b, _)| !h.contains('/') && !NO_EDGE.contains(ty) && touch(b, &spot, tol))
            .filter_map(|(h, _, _, _)| Held::of(self.doc, parse_handle(h).ok()?))
            .filter(|held| self.may_change(&held.e.common().layer))
            .map(|held| {
                let (s, d) = held.o.nearest(at);
                (held, s, d)
            })
            .filter(|(_, _, d)| *d <= tol)
            .collect();
        out.sort_by(|a, b| a.2.total_cmp(&b.2));
        out.dedup_by_key(|x| x.0.h);
        out
    }

    /// Why nothing was found at a point: what is there cannot be taken.
    pub(crate) fn nothing_at(&self, at: P, tol: f64) -> Refusal {
        let spot = [at[0], at[1], at[0], at[1]];
        let there = |h: &str, prims: std::ops::Range<usize>| {
            prims.into_iter().any(|i| {
                let b = prim_bbox(&self.idx.scene.prims[i]);
                touch(&b, &spot, tol)
            }) && !h.is_empty()
        };
        let mut found = self.runs().filter(|(_, _, b, _)| touch(b, &spot, tol)).filter(|(h, _, _, r)| there(h, r.clone()));
        match found.next() {
            Some((h, _, _, _)) if h.contains('/') => bad("inside_block", "this line is a part of a block: explode the block first"),
            Some((h, ty, _, _)) => {
                let layer = parse_handle(h).ok().and_then(|h| self.doc.get_entity(h)).map(|e| e.common().layer.clone()).unwrap_or_default();
                if self.locked.contains(layer.as_str()) {
                    bad("layer_locked", format!("the layer {layer} is locked"))
                } else {
                    bad("not_a_line", format!("{ty} is not changed by this tool (lines, polylines, arcs, circles, ellipses and splines are)"))
                }
            }
            None => bad("nothing_there", "there is no line at this place"),
        }
    }
}

/// `preview {action, target?, targets?, params}`: what the edit would do, and nothing is done. `add` shows a new dimension.
pub(crate) fn preview(doc: &CadDocument, idx: &PickIndex, v: &Value) -> Result<Value, ApiErr> {
    if v.get("action").and_then(|x| x.as_str()) == Some("add") {
        let ty = v["params"]["type"].as_str().unwrap_or_default();
        if !ty.eq_ignore_ascii_case("DIMENSION") {
            return Err(bad("unknown_action", "add shows only a DIMENSION before it is made").param("params.type").into());
        }
        return crate::dim_new::preview(doc, &v["params"]["geom"]);
    }
    plan(doc, idx, v).map(|p| p.json())
}

/// The plan of a tool; nothing is changed. `e` is the edit: `action`, `target` or `targets`, `params`.
pub(crate) fn plan(doc: &CadDocument, idx: &PickIndex, e: &Value) -> Result<Plan, ApiErr> {
    let empty = json!({});
    let p = e.get("params").filter(|x| x.is_object()).unwrap_or(&empty);
    let sheet = Sheet::new(doc, idx, p);
    let targets = targets_of(e)?;
    if let Some(h) = targets.iter().find(|h| doc.get_entity(**h).is_none()) {
        return Err(("not_found".to_string(), format!("no entity with handle {}", key_of(*h))));
    }
    let plan = match e.get("action").and_then(|x| x.as_str()).unwrap_or_default() {
        "trim" => trim(&sheet, p),
        "extend" => extend(&sheet, p),
        "fillet" => crate::corner::fillet(&sheet, &targets, p, false),
        "chamfer" => crate::corner::fillet(&sheet, &targets, p, true),
        "offset" => crate::parallel::offset(&sheet, &targets, p),
        "join" => join(&sheet, &targets, p),
        "stretch" => crate::stretch::stretch(&sheet, &targets, p),
        other => return Err(bad("unknown_action", format!("no preview of {other} (there is one of {})", ACTIONS.join(", "))).param("action").into()),
    }?;
    if plan.is_empty() {
        return Err(bad("nothing_changes", "nothing would change").into());
    }
    Ok(plan)
}

// ------------------------------------------------------------------------------------------ trim, extend

/// The way of a finger: `path`, a list of points, one of them for a tap; `tol` says how near a tap must be.
fn way(p: &Value) -> Result<(Vec<P>, f64), ApiErr> {
    let list = p.get("path").and_then(|x| x.as_array()).filter(|a| !a.is_empty() && a.len() <= MAX_WAY);
    let pts: Option<Vec<P>> = list.and_then(|a| a.iter().map(point_in).collect());
    let pts = pts.ok_or_else(|| {
        ApiErr::from(bad("bad_path", format!("params need \"path\": [[x, y], ...], one point for a tap or the way of a finger across lines (at most {MAX_WAY} points)")).param("params.path"))
    })?;
    let tol = need(p, "tol")?;
    if tol <= 0.0 {
        return Err(bad("bad_number", "\"tol\" is above zero").param("params.tol").into());
    }
    Ok((pts, tol))
}

/// The objects that the way of a finger crosses, with the places; a tap takes the nearest one.
fn crossed(sheet: &Sheet, pts: &[P], tol: f64) -> Vec<(Held, Vec<f64>)> {
    let walk: Vec<Curve> = pts.windows(2).filter(|w| w[0] != w[1]).map(|w| Curve::Seg { a: w[0], b: w[1] }).collect();
    let travelled: f64 = walk.iter().map(Curve::length).sum();
    let mut out: Vec<(Held, Vec<f64>)> = Vec::new();
    if travelled > 0.25 * tol {
        let area = walk.iter().fold(NOWHERE, |mut b, c| {
            let x = c.bounds();
            grow(&mut b, [x[0], x[1]]);
            grow(&mut b, [x[2], x[3]]);
            b
        });
        for (h, ty, b, _) in sheet.runs() {
            if h.contains('/') || NO_EDGE.contains(&ty) || !touch(&b, &area, 0.0) {
                continue;
            }
            let Some(held) = parse_handle(h).ok().and_then(|h| Held::of(sheet.doc, h)) else { continue };
            if !sheet.may_change(&held.e.common().layer) || out.iter().any(|(x, _)| x.h == held.h) {
                continue;
            }
            let places: Vec<f64> = held
                .o
                .curves
                .iter()
                .enumerate()
                .flat_map(|(i, c)| walk.iter().flat_map(move |w| meet(c, w, 0.0)).map(move |(t, _)| i as f64 + t))
                .collect();
            if !places.is_empty() {
                out.push((held, places));
            }
        }
    }
    if out.is_empty() {
        out.extend(sheet.near(pts[pts.len() - 1], tol).into_iter().next().map(|(held, s, _)| (held, vec![s])));
    }
    out
}

/// The places of an object where others cross it (and where it crosses itself), in their order.
fn cuts(sheet: &Sheet, held: &Held) -> Vec<f64> {
    let o = &held.o;
    let area = o.curves.iter().fold(NOWHERE, |mut b, c| {
        let x = c.bounds();
        grow(&mut b, [x[0], x[1]]);
        grow(&mut b, [x[2], x[3]]);
        b
    });
    let edges: Vec<(Bounds, Curve)> = sheet.edges(&area, held.h).into_iter().map(|c| (c.bounds(), c)).collect();
    let mut out = Vec::new();
    for (i, c) in o.curves.iter().enumerate() {
        let b = c.bounds();
        for (_, edge) in edges.iter().filter(|(x, _)| touch(x, &b, 1e-6 * c.length())) {
            out.extend(meet(c, edge, gap(c, edge)).into_iter().map(|(t, _)| i as f64 + t));
        }
    }
    let n = o.curves.len();
    if (3..=MAX_OWN).contains(&n) {
        for i in 0..n {
            for j in i + 2..n {
                if o.closed && i == 0 && j == n - 1 {
                    continue; // they share a corner
                }
                for (t, u) in meet(&o.curves[i], &o.curves[j], 0.0) {
                    out.extend([i as f64 + t, j as f64 + u]);
                }
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| *a - *b < 1e-7);
    if o.closed {
        // the place where it begins is the one where it ends
        let whole = o.pieces();
        out.retain(|s| *s < whole - 1e-7);
    }
    out
}

fn trim(sheet: &Sheet, p: &Value) -> Result<Plan, ApiErr> {
    let (pts, tol) = way(p)?;
    let mut plan = Plan::default();
    let taken = crossed(sheet, &pts, tol);
    if taken.is_empty() {
        return Err(sheet.nothing_at(pts[pts.len() - 1], tol).into());
    }
    let mut whole = 0;
    for (held, places) in &taken {
        let o = &held.o;
        let n = o.pieces();
        let stops = cuts(sheet, held);
        // what goes, as stretches of the object; on a closed one they may run over its beginning
        let mut goes: Vec<(f64, f64)> = Vec::new();
        for s in places {
            let (before, after) = (stops.iter().rev().find(|x| **x <= *s), stops.iter().find(|x| **x > *s));
            goes.push(if o.closed {
                match (before.or(stops.last()), after.or(stops.first())) {
                    (Some(a), Some(b)) if stops.len() > 1 => (*a, if b > a { *b } else { b + n }),
                    _ => (0.0, n),
                }
            } else {
                (before.copied().unwrap_or(0.0), after.copied().unwrap_or(n))
            });
        }
        goes.sort_by(|a, b| a.0.total_cmp(&b.0));
        goes.dedup();
        // a stop right at an end leaves nothing worth a line of its own
        let shortest = 1e-6 * o.length();
        let stays: Vec<(f64, f64)> = if o.closed {
            if goes.iter().any(|(a, b)| b - a >= n - SAME) {
                Vec::new()
            } else {
                (0..goes.len()).map(|i| (goes[i].1, if i + 1 < goes.len() { goes[i + 1].0 } else { goes[0].0 + n })).collect()
            }
        } else {
            let from = std::iter::once(0.0).chain(goes.iter().map(|g| g.1));
            let to = goes.iter().map(|g| g.0).chain(std::iter::once(n));
            from.zip(to).collect()
        };
        let stays: Vec<(f64, f64)> =
            stays.into_iter().filter(|(a, b)| b - a > SAME && o.part(*a, *b).iter().map(Curve::length).sum::<f64>() > shortest).collect();
        for (a, b) in &goes {
            plan.gone.extend(o.part(*a, *b));
        }
        let mut left = stays.iter().filter_map(|(a, b)| piece(&held.e, o, *a, *b));
        match left.next() {
            Some(first) => plan.changed.push((held.h, first)),
            None => {
                whole += 1;
                plan.deleted.push(held.h);
            }
        }
        plan.created.extend(left.map(|e| fresh_copy(&e)));
    }
    plan.info.insert("trimmed".into(), json!(taken.len()));
    plan.info.insert("whole".into(), json!(whole));
    Ok(plan)
}

/// The object with its end (or its start) moved on to the place `t` of `more`, the curve that goes on from there.
fn longer(held: &Held, end: bool, more: &Curve, t: f64) -> Option<EntityType> {
    let to = more.at(t);
    let mut e = held.e.clone();
    match &mut e {
        EntityType::Line(l) => {
            let k = dist(more.start(), to) / held.o.length();
            let (a, b) = if end { (l.start, l.end) } else { (l.end, l.start) };
            let p = Vector3::new(to[0], to[1], b.z + (b.z - a.z) * k);
            if end { l.end = p } else { l.start = p }
        }
        EntityType::Arc(a) => {
            let Curve::Arc { sweep, .. } = more else { return None };
            if end { a.end_angle = (a.end_angle + sweep.abs() * t).rem_euclid(std::f64::consts::TAU) } else { a.start_angle = (a.start_angle - sweep.abs() * t).rem_euclid(std::f64::consts::TAU) }
        }
        EntityType::Ellipse(x) => {
            let Curve::Ell { sweep, .. } = more else { return None };
            if end { x.end_parameter += sweep.abs() * t } else { x.start_parameter -= sweep.abs() * t }
        }
        _ => {
            let (mut list, closed) = corners(&held.e)?;
            let n = list.len();
            let (piece, corner) = if end { (n - 2, n - 1) } else { (0, 0) };
            if let (Curve::Arc { sweep, .. }, Curve::Arc { sweep: on, .. }) = (&held.o.curves[piece], more) {
                let turn = sweep + on.abs() * t * sweep.signum();
                if turn.abs() > 0.98 * std::f64::consts::TAU {
                    return None; // a bulge cannot say a whole turn
                }
                list[piece].bulge = (turn / 4.0).tan();
            }
            list[corner].p = to;
            e = with_corners(&held.e, &list, closed);
        }
    }
    Some(e)
}

fn extend(sheet: &Sheet, p: &Value) -> Result<Plan, ApiErr> {
    let (pts, tol) = way(p)?;
    let mut plan = Plan::default();
    let mut taken = crossed(sheet, &pts, tol);
    if taken.is_empty() {
        return Err(sheet.nothing_at(pts[pts.len() - 1], tol).into());
    }
    let all = sheet.all();
    let far = 2.0 * dist([all[0], all[1]], [all[2], all[3]]);
    let many = taken.len() > 1;
    taken.retain(|(held, _)| !held.o.closed);
    if taken.is_empty() {
        return Err(bad("closed", "a closed line has no end to be drawn on").into());
    }
    let mut last = None;
    for (held, places) in &taken {
        // the end that is nearer along the line
        let end = held.o.length_to(places[0]) > 0.5 * held.o.length();
        let from = if end { held.o.curves[held.o.curves.len() - 1].clone() } else { held.o.curves[0].reversed() };
        let Some(more) = from.beyond(far) else {
            last = Some(bad("spline_end", "a spline is not drawn on past its end"));
            continue;
        };
        let start = 1e-6 * from.length().max(1e-3 * held.o.length());
        let stop = sheet
            .edges(&more.bounds(), held.h)
            .iter()
            .flat_map(|c| meet(&more, c, gap(&from, c)))
            .map(|(t, _)| t)
            .filter(|t| t * more.length() > start)
            .min_by(f64::total_cmp);
        match stop.and_then(|t| Some((t, longer(held, end, &more, t)?))) {
            Some((t, e)) => {
                plan.come.push(more.part(0.0, t));
                plan.changed.push((held.h, e));
            }
            None => last = Some(bad("nothing_to_meet", "there is nothing ahead that this line could reach")),
        }
    }
    if let (true, Some(why)) = (plan.changed.is_empty(), last) {
        return Err(why.into());
    }
    plan.info.insert("extended".into(), json!(plan.changed.len()));
    if many {
        plan.info.insert("left".into(), json!(taken.len() - plan.changed.len()));
    }
    Ok(plan)
}

/// A line or an arc as an object that looks like `like`.
pub(crate) fn as_object(like: &Held, c: &Curve) -> EntityType {
    let z = like.z();
    let v = |p: P| Vector3::new(p[0], p[1], z);
    let mut e = match c {
        Curve::Arc { c, r, a0, sweep } => {
            let (a, b) = if *sweep > 0.0 { (*a0, a0 + sweep) } else { (a0 + sweep, *a0) };
            let round = |x: f64| x.rem_euclid(std::f64::consts::TAU);
            EntityType::Arc(Arc::from_center_radius_angles(v(*c), *r, round(a), round(b)))
        }
        _ => EntityType::Line(Line::from_points(v(c.start()), v(c.end()))),
    };
    *e.common_mut() = fresh_copy(&like.e).common().clone();
    e
}

// ------------------------------------------------------------------------------------------ join

/// `join`: lines, arcs and open polylines whose ends meet become one polyline, each chain of them one. `gap` is how far two
/// ends may be from each other (by default no farther than rounding brings them).
fn join(sheet: &Sheet, targets: &[Handle], p: &Value) -> Result<Plan, ApiErr> {
    let all: Vec<Held> = targets
        .iter()
        .filter_map(|h| Held::of(sheet.doc, *h))
        .filter(|x| !x.o.closed && x.o.curves.iter().all(|c| matches!(c, Curve::Seg { .. } | Curve::Arc { .. })) && !sheet.locked.contains(x.e.common().layer.as_str()))
        .collect();
    let longest = all.iter().map(|x| x.o.length()).fold(0.0, f64::max);
    let reach = number(p, "gap")?.unwrap_or(1e-6 * longest).max(1e-9 * longest);
    let mut used = vec![false; all.len()];
    let mut plan = Plan::default();
    for first in 0..all.len() {
        if used[first] {
            continue;
        }
        used[first] = true;
        let mut chain: std::collections::VecDeque<(usize, bool)> = [(first, false)].into();
        let ends = |(i, turned): (usize, bool)| {
            let o = &all[i].o;
            let (a, b) = (o.at(0.0), o.at(o.pieces()));
            if turned { (b, a) } else { (a, b) }
        };
        let level = |i: usize| (all[i].z() - all[first].z()).abs() <= reach;
        for forward in [true, false] {
            loop {
                let from = if forward { ends(chain[chain.len() - 1]).1 } else { ends(chain[0]).0 };
                let next = (0..all.len())
                    .filter(|i| !used[*i] && level(*i))
                    .flat_map(|i| [(i, false), (i, true)])
                    .map(|x| (dist(from, if forward { ends(x).0 } else { ends(x).1 }), x))
                    .filter(|(d, _)| *d <= reach)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((_, x)) = next else { break };
                used[x.0] = true;
                if forward { chain.push_back(x) } else { chain.push_front(x) }
            }
        }
        if chain.len() < 2 {
            continue;
        }
        let closed = dist(ends(chain[0]).0, ends(chain[chain.len() - 1]).1) <= reach;
        let mut list: Vec<Corner> = Vec::new();
        for (i, turned) in &chain {
            let held = &all[*i];
            let own = corners(&held.e).map(|c| c.0).or_else(|| outline::corners_of(&held.o.curves, false)).unwrap_or_default();
            let own = if *turned { turned_round(&own) } else { own };
            list.pop(); // the end of the one is the start of the next
            list.extend(own);
        }
        if closed {
            list.pop();
        }
        outline::without_idle(&mut list, closed);
        let like = &all[first];
        plan.come.extend(curves_of(&list, closed));
        plan.created.push(outline::polyline_like(&fresh_copy(&like.e), like.z(), &list, closed));
        plan.deleted.extend(chain.iter().map(|(i, _)| all[*i].h));
    }
    if plan.created.is_empty() {
        return Err(bad("ends_apart", "no two of these objects have a common end").into());
    }
    plan.info.insert("left".into(), json!(targets.len() - plan.deleted.len()));
    Ok(plan)
}

/// The same way walked from its end.
fn turned_round(list: &[Corner]) -> Vec<Corner> {
    let n = list.len();
    (0..n)
        .map(|i| {
            let p = list[n - 1 - i].p;
            match (i + 1 < n).then(|| list[n - 2 - i]) {
                Some(c) => Corner { p, bulge: -c.bulge, width: [c.width[1], c.width[0]] },
                None => Corner::plain(p),
            }
        })
        .collect()
}
