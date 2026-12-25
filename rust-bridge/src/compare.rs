// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `compare` of two versions of a drawing: what was added, what was removed, what was changed, one entry for one place.
//!
//! - **What is drawn is compared**, not how the file says it: a DWG and the DXF of the same drawing are the same.
//! - **An object is known by its handle**, as long as the handles of the two files mean the same. A program that writes
//!   the whole drawing anew gives them out again from the first one: then an object is known by its place, by the
//!   `GlobalId` that Sikkatu leaves in it, or by its shape a little way off.
//! - **One edit is one entry**: what moved by the same way, lines stretched after it, what was drawn or erased side by
//!   side, one new layer or colour for many objects, a block with another content wherever it stands.
//!
//! The models have their own comparison, `ifc_doc::ifc_compare`.
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use acadrust::entities::EntityType;
use acadrust::types::LineWeight;
use acadrust::CadDocument;
use serde_json::{json, Value as J};

use crate::drawing::{Drawing, Seen};
use crate::scene::{Meta, Prim, Scene};
use crate::scene_emit::{build_scene_marked, each_point, type_tag, MAX_PRIMS};
use crate::view::ApiErr;

type P3 = [f64; 3];

/// What differs less than this on paper is the same, paper units.
const PAPER_TOLERANCE: f64 = 0.01;

/// An object of the drawing with what it draws.
struct Thing<'a> {
    of: &'a EntityType,
    h: String,
    ty: String,
    guid: Option<String>,
    prims: &'a [Prim],
    lo: [f64; 2],
    hi: [f64; 2],
    /// A viewport of a sheet: its scale and what it looks at.
    view: Option<(f64, [f64; 2])>,
}

/// The objects of the model or of one sheet.
struct Sheet<'a> {
    things: Vec<Thing<'a>>,
    by_handle: HashMap<String, usize>,
}

/// Same objects, another place.
struct Motion {
    turn: f64,
    from: P3,
    to: P3,
}

struct Change {
    kind: &'static str,
    old: Option<usize>,
    new: Option<usize>,
    what: Vec<J>,
    /// Moved as it is: by how much.
    shift: Option<P3>,
    /// Another shape: it can follow from an edit beside it.
    shape: bool,
}

pub(crate) fn compare(new: &Drawing, old: &Drawing, v: &J) -> Result<J, ApiErr> {
    let given = match v.get("tolerance") {
        None | Some(J::Null) => None,
        Some(x) => Some(
            x.as_f64()
                .filter(|t| (0.0..=1e6).contains(t))
                .ok_or_else(|| ApiErr::from(crate::refusal::Refusal::bad("param_bad_value", "\"tolerance\" is a length in drawing units").param("tolerance")))?,
        ),
    };
    let (a, b) = (old.seen(), new.seen());
    let size = extent(&a.index.scene).max(extent(&b.index.scene));
    // a tenth of a millimetre, and a third of a metre for what stands side by side; by the size of the drawing without units
    let metre = b.index.scene.units.as_deref().and_then(crate::api::unit_to_metre).map(|k| 1.0 / k);
    let tol = given.unwrap_or_else(|| metre.map_or(size * 1e-6, |m| m * 1e-4).clamp(1e-9, (size * 1e-3).max(1e-9)));
    let reach = metre.map_or(size / 300.0, |m| m * 0.3).clamp(size / 1000.0, (size / 40.0).max(size / 1000.0));

    let mut out = Told::default();
    let (old_doc, new_doc) = (old.doc(), new.doc());
    if old_doc.header.insertion_units != new_doc.header.insertion_units {
        out.list.push((0, json!({"kind": "changed", "type": "DRAWING", "what": [{"field": "units", "old": a.index.scene.units, "new": b.index.scene.units}]})));
    }
    out.space(&Sheet::model(&a, old_doc), &Sheet::model(&b, new_doc), None, tol, reach);
    let (was, is) = (crate::layout::sheets(old_doc), crate::layout::sheets(new_doc));
    for (name, block) in &is {
        let Some((_, before)) = was.iter().find(|(n, _)| n == name) else {
            out.list.push((1, json!({"kind": "added", "type": "LAYOUT", "name": name})));
            continue;
        };
        let (x, y) = (Paper::of(old_doc, before), Paper::of(new_doc, block));
        let size = extent(&x.scene).max(extent(&y.scene));
        out.space(&x.sheet(old_doc, before), &y.sheet(new_doc, block), Some(name), given.unwrap_or(PAPER_TOLERANCE), (size / 40.0).max(1e-6));
    }
    out.list.extend(was.iter().filter(|(n, _)| !is.iter().any(|(m, _)| m == n)).map(|(n, _)| (2, json!({"kind": "removed", "type": "LAYOUT", "name": n}))));
    out.layers(&a.index.scene, &b.index.scene);
    out.list.sort_by_key(|(order, _)| *order);
    Ok(json!({
        "format": "drawing",
        "same": out.list.is_empty(),
        "total": out.list.len(),
        "totals": {"added": out.added, "removed": out.removed, "changed": out.changed, "unchanged": out.unchanged},
        "renumbered": out.renumbered,
        "tolerance": tol,
        "units": b.index.scene.units,
        "changes": out.list.into_iter().map(|(_, e)| e).collect::<Vec<_>>(),
    }))
}

/// The diagonal of what there is to see.
fn extent(s: &Scene) -> f64 {
    let [x0, y0, x1, y1] = s.view_bounds.unwrap_or([s.bounds[0], s.bounds[1], s.bounds[3], s.bounds[4]]);
    let d = (x1 - x0).hypot(y1 - y0);
    if d.is_finite() { d } else { 0.0 }
}

#[derive(Default)]
struct Told {
    list: Vec<(usize, J)>,
    added: usize,
    removed: usize,
    changed: usize,
    unchanged: usize,
    renumbered: usize,
}

impl Told {
    /// The differences of the model, or of one sheet.
    fn space(&mut self, a: &Sheet, b: &Sheet, layout: Option<&str>, tol: f64, reach: f64) {
        let pairs = matched(a, b, tol, reach);
        let mut changes: Vec<Change> = Vec::new();
        for (x, y) in &pairs {
            let (e, f) = (&a.things[*x], &b.things[*y]);
            self.renumbered += usize::from(e.h != f.h);
            match differences(e, f, tol) {
                Some(c) => changes.push(Change { old: Some(*x), new: Some(*y), ..c }),
                None => self.unchanged += 1,
            }
        }
        self.changed += changes.len();
        let (was, is): (HashSet<usize>, HashSet<usize>) = pairs.iter().copied().unzip();
        for i in (0..a.things.len()).filter(|i| !was.contains(i)) {
            self.removed += 1;
            changes.push(Change { kind: "removed", old: Some(i), new: None, what: Vec::new(), shift: None, shape: false });
        }
        for i in (0..b.things.len()).filter(|i| !is.contains(i)) {
            self.added += 1;
            changes.push(Change { kind: "added", old: None, new: Some(i), what: Vec::new(), shift: None, shape: false });
        }
        for mut group in grouped(a, b, &changes, tol, reach) {
            // the largest of those that did not just follow names the group
            let size = |i: &usize| {
                let t = thing(a, b, &changes[*i]);
                (t.hi[0] - t.lo[0]).hypot(t.hi[1] - t.lo[1])
            };
            let first = |i: &usize| {
                let (c, t) = (&changes[*i], thing(a, b, &changes[*i]));
                let filling = matches!(t.of, EntityType::Hatch(_) | EntityType::Dimension(_) | EntityType::Solid(_)) || is_text(t);
                (c.shift.is_none() && c.kind == "changed", c.kind == "removed", filling)
            };
            group.sort_by(|i, j| first(i).cmp(&first(j)).then(size(j).total_cmp(&size(i))));
            let lead = &changes[group[0]];
            let count = |k: &str| group.iter().filter(|i| changes[**i].kind == k).count();
            let mut with = &group[1..];
            let mut e = if lead.kind != "changed" && count(lead.kind) < group.len() {
                // drawn anew: some went, others came, and none of them is the one that was changed
                with = &group[..];
                json!({"kind": "changed", "what": [{"field": "redrawn", "added": count("added"), "removed": count("removed")}]})
            } else {
                lead.told(a, b)
            };
            if !with.is_empty() {
                e["with"] = with.iter().map(|i| changes[*i].told(a, b)).collect();
            }
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for t in group.iter().flat_map(|i| [changes[*i].old.map(|x| &a.things[x]), changes[*i].new.map(|y| &b.things[y])]).flatten() {
                for k in 0..2 {
                    lo[k] = lo[k].min(t.lo[k]);
                    hi[k] = hi[k].max(t.hi[k]);
                }
            }
            e["box"] = json!([lo, hi]);
            if let Some(name) = layout {
                e["layout"] = json!(name);
            }
            let order = ["changed", "added", "removed"].iter().position(|k| e["kind"] == *k).unwrap_or(3);
            self.list.push((order, e));
        }
    }

    fn layers(&mut self, a: &Scene, b: &Scene) {
        let of = |s: &Scene| -> BTreeMap<String, J> { s.layers.iter().map(|l| (l.name.clone(), l.to_json())).collect() };
        let (was, is) = (of(a), of(b));
        for (name, l) in &is {
            let Some(before) = was.get(name) else {
                self.list.push((1, json!({"kind": "added", "type": "LAYER", "name": name})));
                continue;
            };
            let fields = l.as_object().into_iter().flatten();
            let what: Vec<J> = fields.filter(|(k, v)| !alike(v, &before[k.as_str()])).map(|(k, v)| json!({"field": k, "old": before[k.as_str()], "new": v})).collect();
            if !what.is_empty() {
                self.list.push((0, json!({"kind": "changed", "type": "LAYER", "name": name, "what": what})));
            }
        }
        self.list.extend(was.keys().filter(|n| !is.contains_key(*n)).map(|n| (2, json!({"kind": "removed", "type": "LAYER", "name": n}))));
    }
}

/// Names are the same in capitals too: one program writes `ByLayer`, another `BYLAYER`.
fn alike(a: &J, b: &J) -> bool {
    match (a.as_str(), b.as_str()) {
        (Some(x), Some(y)) => x.eq_ignore_ascii_case(y),
        _ => a == b,
    }
}

fn thing<'a>(a: &'a Sheet, b: &'a Sheet, c: &Change) -> &'a Thing<'a> {
    c.new.map(|i| &b.things[i]).or_else(|| c.old.map(|i| &a.things[i])).expect("a change is of an object")
}

impl Change {
    fn told(&self, a: &Sheet, b: &Sheet) -> J {
        let t = thing(a, b, self);
        let mut out = json!({"kind": self.kind, "h": t.h, "type": t.ty, "layer": t.of.common().layer});
        if let (Some(x), Some(_)) = (self.old, self.new) {
            if a.things[x].h != t.h {
                out["old_h"] = json!(a.things[x].h);
            }
        }
        if let Some(g) = &t.guid {
            out["guid"] = json!(g);
        }
        if let EntityType::Insert(i) = t.of {
            out["block"] = json!(i.block_name);
        }
        let text = words(t.prims);
        if !text.is_empty() && t.ty != "INSERT" {
            out["text"] = json!(text);
        }
        if !self.what.is_empty() {
            out["what"] = J::Array(self.what.clone());
        }
        out
    }
}

// ---------------------------------------------------------------- reading a drawing

impl<'a> Sheet<'a> {
    fn model(seen: &'a Seen, doc: &'a CadDocument) -> Sheet<'a> {
        let prims = &seen.index.scene.prims;
        Sheet::new(crate::scene_more::model_in_order(doc).into_iter().zip(seen.stretches()).map(|(e, r)| (e, &prims[r], None)))
    }

    fn new(all: impl Iterator<Item = (&'a EntityType, &'a [Prim], Option<(f64, [f64; 2])>)>) -> Sheet<'a> {
        let mut out = Sheet { things: Vec::new(), by_handle: HashMap::new() };
        // what draws nothing is not compared: there is nothing to show
        for (of, prims, view) in all.filter(|(_, p, _)| !p.is_empty()) {
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            let mut take = |x: f64, y: f64| {
                lo = [lo[0].min(x), lo[1].min(y)];
                hi = [hi[0].max(x), hi[1].max(y)];
            };
            for p in prims {
                each_point(p, |q| take(q[0], q[1]));
                if let Prim::Text { .. } = p {
                    text_ends(p).into_iter().for_each(|q| take(q[0], q[1]));
                }
            }
            let h = format!("{:X}", of.common().handle.value());
            out.by_handle.entry(h.clone()).or_insert(out.things.len());
            out.things.push(Thing { of, h, ty: type_tag(of), guid: crate::scene_build::guid_from_xdata(of), prims, lo, hi, view });
        }
        out
    }
}

/// A sheet with its own objects drawn; what its viewports show is the model and is compared there.
struct Paper {
    scene: Scene,
    starts: Vec<usize>,
    frames: Vec<Vec<Prim>>,
}

impl Paper {
    fn of(doc: &CadDocument, block: &str) -> Paper {
        let own = || doc.entities_in_block(block).filter(|e| !matches!(e, EntityType::Viewport(_)));
        let mut starts = Vec::new();
        let scene = build_scene_marked(doc, own(), MAX_PRIMS, &mut |n| starts.push(n));
        starts.push(scene.prims.len());
        let frames = crate::layout::viewports(doc, block)
            .into_iter()
            .map(|v| {
                let (x, y, w, h) = (v.center.x, v.center.y, v.width / 2.0, v.height / 2.0);
                vec![Prim::Poly { p: vec![x - w, y - h, 0.0, x + w, y - h, 0.0, x + w, y + h, 0.0, x - w, y + h, 0.0], closed: true, meta: Meta::default() }]
            })
            .collect();
        Paper { scene, starts, frames }
    }

    fn sheet<'a>(&'a self, doc: &'a CadDocument, block: &'a str) -> Sheet<'a> {
        let own = doc.entities_in_block(block).filter(|e| !matches!(e, EntityType::Viewport(_)));
        let drawn = own.zip(self.starts.windows(2)).map(|(e, w)| (e, &self.scene.prims[w[0]..w[1]], None));
        let looks = doc.entities_in_block(block).filter_map(|e| match e {
            EntityType::Viewport(v) if crate::layout::looks(v) => Some((e, Some((crate::layout::scale_of(v), [v.view_target.x + v.view_center.x, v.view_target.y + v.view_center.y])))),
            _ => None,
        });
        Sheet::new(drawn.chain(looks.zip(&self.frames).map(|((e, view), f)| (e, &f[..], view))))
    }
}

/// About where a row of letters ends and how high it is.
fn text_ends(p: &Prim) -> Vec<P3> {
    let Prim::Text { p, s, h, rot, w, .. } = p else { return Vec::new() };
    let (sin, cos) = rot.to_radians().sin_cos();
    let w = w.unwrap_or(s.chars().count() as f64 * h * 0.7);
    vec![[p[0] + w * cos, p[1] + w * sin, p[2]], [p[0] - h * sin, p[1] + h * cos, p[2]]]
}

fn words(prims: &[Prim]) -> String {
    let rows: Vec<&str> = prims.iter().filter_map(|p| if let Prim::Text { s, .. } = p { Some(s.as_str()) } else { None }).collect();
    rows.join("\n")
}

// ---------------------------------------------------------------- the same, or the same elsewhere

impl Motion {
    fn none() -> Motion {
        Motion { turn: 0.0, from: [0.0; 3], to: [0.0; 3] }
    }

    fn apply(&self, p: P3) -> P3 {
        let (s, c) = self.turn.sin_cos();
        let (x, y) = (p[0] - self.from[0], p[1] - self.from[1]);
        [x * c - y * s + self.to[0], x * s + y * c + self.to[1], p[2] - self.from[2] + self.to[2]]
    }
}

fn near(p: P3, q: P3, tol: f64) -> bool {
    (0..3).all(|k| (p[k] - q[k]).abs() <= tol)
}

/// Degrees apart, over the full turn.
fn angle(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

fn same(a: &[Prim], b: &[Prim], m: &Motion, tol: f64) -> bool {
    if a.len() == b.len() && a.iter().zip(b).all(|(p, q)| same_prim(p, q, m, tol)) {
        return true;
    }
    // an old polyline is drawn line by line, the new one that it is saved as in one go
    let (Some(p), Some(q)) = (run(a).filter(|_| a.len() != b.len()), run(b)) else { return false };
    p.len() == q.len() && p.iter().zip(&q).all(|(p, q)| near(m.apply(*p), *q, tol))
}

/// The points along lines that go on from one to the next; `None` for anything else.
fn run(prims: &[Prim]) -> Option<Vec<P3>> {
    let mut out: Vec<P3> = Vec::new();
    for p in prims {
        let (flat, closed): (&[f64], bool) = match p {
            Prim::Line { p, .. } => (p, false),
            Prim::Poly { p, closed, .. } => (p, *closed),
            _ => return None,
        };
        let mut pts: Vec<P3> = flat.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        pts.extend(closed.then(|| pts.first().copied()).flatten());
        match out.last() {
            Some(end) if Some(end) != pts.first() => return None,
            Some(_) => out.extend(pts.into_iter().skip(1)),
            None => out = pts,
        }
    }
    Some(out)
}

fn same_prim(a: &Prim, b: &Prim, m: &Motion, tol: f64) -> bool {
    let turn = m.turn.to_degrees();
    let at = |p: &P3, q: &P3| near(m.apply(*p), *q, tol);
    let flat = |p: &[f64], q: &[f64]| p.len() == q.len() && p.chunks_exact(3).zip(q.chunks_exact(3)).all(|(p, q)| at(&[p[0], p[1], p[2]], &[q[0], q[1], q[2]]));
    match (a, b) {
        (Prim::Line { p, .. }, Prim::Line { p: q, .. }) => flat(p, q) || flat(p, &[q[3], q[4], q[5], q[0], q[1], q[2]]),
        (Prim::Poly { p, closed, .. }, Prim::Poly { p: q, closed: d, .. }) => closed == d && flat(p, q),
        (Prim::Circle { c, r, .. }, Prim::Circle { c: d, r: s, .. }) => at(c, d) && (r - s).abs() <= tol,
        (Prim::Arc { c, r, a0, a1, .. }, Prim::Arc { c: d, r: s, a0: b0, a1: b1, .. }) => {
            let far = |x: f64, y: f64| angle(x + turn, y).to_radians() * r <= tol * 2.0;
            at(c, d) && (r - s).abs() <= tol && far(*a0, *b0) && far(*a1, *b1)
        }
        (Prim::Text { p, s, h, rot, .. }, Prim::Text { p: q, s: t, h: k, rot: o, .. }) => at(p, q) && s == t && (h - k).abs() <= tol.max(h * 1e-6) && angle(rot + turn, *o) < 0.01,
        (Prim::Point { p, .. }, Prim::Point { p: q, .. }) => at(p, q),
        (Prim::Face { p, .. }, Prim::Face { p: q, .. }) => flat(p, q),
        (Prim::Fill { loops, .. }, Prim::Fill { loops: other, .. }) => loops.len() == other.len() && loops.iter().zip(other).all(|(p, q)| flat(p, q)),
        _ => false,
    }
}

/// The points that say where an object is and how it is turned.
fn marks(prims: &[Prim]) -> Vec<P3> {
    let mut out = Vec::new();
    for p in prims {
        match p {
            Prim::Circle { c, .. } => out.push(*c),
            Prim::Arc { c, r, a0, .. } => {
                out.push(*c);
                out.push([c[0] + r * a0.to_radians().cos(), c[1] + r * a0.to_radians().sin(), c[2]]);
            }
            Prim::Text { p, rot, h, .. } => {
                out.push(*p);
                out.push([p[0] + h * rot.to_radians().cos(), p[1] + h * rot.to_radians().sin(), p[2]]);
            }
            _ => each_point(p, |q| out.push(q)),
        }
    }
    out
}

/// How the first became the second by moving and turning alone; `None` when it did not.
fn motion(a: &[Prim], b: &[Prim], tol: f64) -> Option<Motion> {
    if a.len() != b.len() {
        return None;
    }
    let (p, q) = (marks(a), marks(b));
    if p.len() != q.len() {
        return None;
    }
    let mut m = Motion { turn: 0.0, from: *p.first()?, to: *q.first()? };
    if same(a, b, &m, tol) {
        return Some(m);
    }
    let far = |x: &P3| (x[0] - m.from[0]).hypot(x[1] - m.from[1]);
    let k = (0..p.len()).max_by(|i, j| far(&p[*i]).total_cmp(&far(&p[*j])))?;
    let way = |x: P3, o: P3| (x[1] - o[1]).atan2(x[0] - o[0]);
    m.turn = way(q[k], m.to) - way(p[k], m.from);
    same(a, b, &m, tol * 2.0).then_some(m)
}

// ---------------------------------------------------------------- which is which

/// Kinds that one program writes for the other: an old polyline becomes a new one when a file is saved.
fn family(ty: &str) -> &str {
    if matches!(ty, "POLYLINE" | "POLYLINE2D") { "LWPOLYLINE" } else { ty }
}

fn centre(t: &Thing) -> [f64; 2] {
    [(t.lo[0] + t.hi[0]) / 2.0, (t.lo[1] + t.hi[1]) / 2.0]
}

fn size(t: &Thing) -> f64 {
    (t.hi[0] - t.lo[0]).hypot(t.hi[1] - t.lo[1])
}

fn is_text(t: &Thing) -> bool {
    matches!(t.of, EntityType::Text(_) | EntityType::MText(_))
}

struct Matching {
    was: Vec<bool>,
    is: Vec<bool>,
    pairs: Vec<(usize, usize)>,
}

impl Matching {
    fn take(&mut self, x: usize, y: usize) {
        if !self.was[x] && !self.is[y] {
            self.was[x] = true;
            self.is[y] = true;
            self.pairs.push((x, y));
        }
    }

    fn left(done: &[bool]) -> Vec<usize> {
        (0..done.len()).filter(|i| !done[*i]).collect()
    }

    /// Among the objects left with the same `key`: the nearest that fit, each once. `fits` may name the way from the one
    /// to the other: a way that many went together is right before a shorter one that one went alone.
    fn nearest(&mut self, a: &Sheet, b: &Sheet, key: impl Fn(&Thing) -> Option<String>, fits: impl Fn(&Thing, &Thing, f64) -> Option<[i64; 2]>) {
        let mut there: HashMap<String, Vec<usize>> = HashMap::new();
        for y in Matching::left(&self.is) {
            if let Some(k) = key(&b.things[y]) {
                there.entry(k).or_default().push(y);
            }
        }
        let mut found: Vec<(f64, usize, usize, [i64; 2])> = Vec::new();
        let mut votes: HashMap<[i64; 2], usize> = HashMap::new();
        for x in Matching::left(&self.was) {
            let e = &a.things[x];
            let Some(all) = key(e).and_then(|k| there.get(&k)) else { continue };
            // thousands of the same on both sides: nobody could tell which is which
            for y in all.iter().take(2000) {
                let (p, q) = (centre(e), centre(&b.things[*y]));
                let d = (p[0] - q[0]).hypot(p[1] - q[1]);
                if let Some(way) = fits(e, &b.things[*y], d) {
                    *votes.entry(way).or_default() += 1;
                    found.push((d, x, *y, way));
                }
            }
        }
        found.sort_by(|p, q| votes[&q.3].cmp(&votes[&p.3]).then(p.0.total_cmp(&q.0)).then((p.1, p.2).cmp(&(q.1, q.2))));
        found.into_iter().for_each(|(_, x, y, _)| self.take(x, y));
    }
}

fn matched(a: &Sheet, b: &Sheet, tol: f64, reach: f64) -> Vec<(usize, usize)> {
    let mut m = Matching { was: vec![false; a.things.len()], is: vec![false; b.things.len()], pairs: Vec::new() };
    // by handle, when most of the handles that both have stand for the same object
    let common: Vec<(usize, usize, bool)> = (0..a.things.len())
        .filter_map(|x| {
            let e = &a.things[x];
            let y = *b.by_handle.get(&e.h).filter(|_| a.by_handle[&e.h] == x)?;
            (family(&b.things[y].ty) == family(&e.ty)).then(|| (x, y, same(e.prims, b.things[y].prims, &Motion::none(), tol)))
        })
        .collect();
    let kept = |e: &Thing, f: &Thing| {
        let (p, q) = (centre(e), centre(f));
        (p[0] - q[0]).hypot(p[1] - q[1]) * 4.0 <= size(e).min(size(f)) || motion(e.prims, f.prims, tol).is_some()
    };
    let kept = common.iter().filter(|(x, y, same)| *same || kept(&a.things[*x], &b.things[*y])).count();
    let trusted = kept * 2 >= common.len();
    common.iter().filter(|c| trusted || c.2).for_each(|c| m.take(c.0, c.1));

    // the same in the same place, whatever its handle: the ones on the same layer first
    let cell = |t: &Thing| centre(t).map(|x| (x / (tol * 8.0)).floor() as i64);
    let mut places: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for y in Matching::left(&m.is) {
        places.entry(cell(&b.things[y])).or_default().push(y);
    }
    for x in Matching::left(&m.was) {
        let (e, at) = (&a.things[x], cell(&a.things[x]));
        let around = (0..9).flat_map(|n| places.get(&[at[0] + n % 3 - 1, at[1] + n / 3 - 1]).into_iter().flatten().copied());
        let found = around.filter(|y| !m.is[*y] && family(&b.things[*y].ty) == family(&e.ty) && same(e.prims, b.things[*y].prims, &Motion::none(), tol));
        if let Some(y) = found.min_by_key(|y| b.things[*y].of.common().layer != e.of.common().layer) {
            m.take(x, y);
        }
    }

    // an element of Sikkatu keeps its number in every release
    m.nearest(a, b, |t| t.guid.as_ref().map(|g| format!("{} {g}", t.ty)), |_, _, _| Some([0; 2]));
    // other words in the same place
    m.nearest(
        a,
        b,
        |t| is_text(t).then(String::new),
        |e, f, _| anchor(e).zip(anchor(f)).filter(|(p, q)| (p[0] - q[0]).hypot(p[1] - q[1]) <= letters(e).max(letters(f)) * 0.5).map(|_| [0; 2]),
    );
    // a copy of it somewhere else: a block or a text anywhere, a line not far off
    let name = |t: &Thing| match t.of {
        EntityType::Insert(i) => i.block_name.clone(),
        _ => words(t.prims),
    };
    m.nearest(
        a,
        b,
        |t| Some(format!("{} {} {} {}", family(&t.ty), t.of.common().layer, t.prims.len(), name(t))),
        |e, f, d| {
            let named = is_text(e) || matches!(e.of, EntityType::Insert(_));
            let may = named || d <= size(e).max(reach) && (size(e) - size(f)).abs() <= tol * 8.0;
            // a short line fits any other of its length when it may be turned too
            let m = may.then(|| motion(e.prims, f.prims, tol)).flatten().filter(|m| named || m.turn == 0.0)?;
            Some([0, 1].map(|k| ((m.to[k] - m.from[k]) / (tol * 10.0)).round() as i64))
        },
    );
    // stretched: a part of it stayed where it was
    m.nearest(a, b, |t| Some(format!("{} {}", family(&t.ty), t.of.common().layer)), |e, f, d| (d <= size(e).max(size(f)) && stayed(e, f, tol)).then_some([0; 2]));
    m.pairs.sort_unstable();
    m.pairs
}

/// Whether one is the other with some of its corners moved. A line has to keep its direction too.
fn stayed(a: &Thing, b: &Thing, tol: f64) -> bool {
    let (p, q) = (marks(a.prims), marks(b.prims));
    if let ([Prim::Circle { c, .. }], [Prim::Circle { c: d, .. }]) = (a.prims, b.prims) {
        return near(*c, *d, tol);
    }
    if p.len() < 2 || q.len() < 2 || p.len().max(q.len()) > 400 {
        return false;
    }
    if let ([Prim::Line { .. }], [Prim::Line { .. }]) = (a.prims, b.prims) {
        let (u, v) = ([p[1][0] - p[0][0], p[1][1] - p[0][1]], [q[1][0] - q[0][0], q[1][1] - q[0][1]]);
        let (across, long) = (u[0] * v[1] - u[1] * v[0], u[0].hypot(u[1]) * v[0].hypot(v[1]));
        if across.abs() > long * 1e-3 {
            return false;
        }
    }
    let there = p.iter().filter(|x| q.iter().any(|y| near(**x, *y, tol))).count();
    there * 5 >= p.len().max(q.len()) * 2
}

/// The height of the letters.
fn letters(t: &Thing) -> f64 {
    t.prims.iter().filter_map(|p| if let Prim::Text { h, .. } = p { Some(*h) } else { None }).fold(0.0, f64::max)
}

/// The point that a text or a block is placed by. Other words of a centred text begin elsewhere, and it has not moved.
fn anchor(t: &Thing) -> Option<P3> {
    let p = match t.of {
        EntityType::Text(x) => x.alignment_point.unwrap_or(x.insertion_point),
        EntityType::MText(x) => x.insertion_point,
        EntityType::Insert(x) => x.insert_point,
        _ => return None,
    };
    Some([p.x, p.y, p.z])
}

// ---------------------------------------------------------------- what is different in one object

fn round(x: f64, tol: f64) -> f64 {
    let step = 10f64.powf(tol.max(1e-12).log10().floor() - 1.0);
    let y = (x / step).round() * step;
    // a multiple of a power of ten has no tail of nines
    let y: f64 = format!("{y:.9}").parse().unwrap_or(y);
    if y == 0.0 { 0.0 } else { y }
}

fn differences(a: &Thing, b: &Thing, tol: f64) -> Option<Change> {
    let mut c = Change { kind: "changed", old: None, new: None, what: Vec::new(), shift: None, shape: false };
    let two = |field: &str, old: J, new: J| json!({"field": field, "old": old, "new": new});
    let (was, is) = (words(a.prims), words(b.prims));
    if !same(a.prims, b.prims, &Motion::none(), tol) {
        let moved = |c: &mut Change, by: P3| {
            if by.iter().any(|x| x.abs() > tol) {
                let by = by.map(|x| round(x, tol));
                c.shift = Some(by);
                c.what.push(json!({"field": "moved", "by": by, "distance": round((by[0] * by[0] + by[1] * by[1] + by[2] * by[2]).sqrt(), tol)}));
            }
        };
        let rest = |t: &Thing| -> Vec<Prim> { t.prims.iter().filter(|p| !matches!(p, Prim::Text { .. })).cloned().collect() };
        if let Some(m) = motion(a.prims, b.prims, tol) {
            // a turn moves the point it is placed by, or its middle
            let (p, q) = match (anchor(a), anchor(b)) {
                (Some(p), Some(q)) => (p, q),
                _ => {
                    let (p, q) = (centre(a), centre(b));
                    ([p[0], p[1], m.from[2]], [q[0], q[1], m.to[2]])
                }
            };
            moved(&mut c, if m.turn == 0.0 { [0, 1, 2].map(|k| m.to[k] - m.from[k]) } else { [0, 1, 2].map(|k| q[k] - p[k]) });
            let deg = m.turn.to_degrees().rem_euclid(360.0);
            let deg = if deg > 180.0 { deg - 360.0 } else { deg };
            if deg.abs() > 0.01 {
                c.what.push(json!({"field": "turned", "degrees": (deg * 100.0).round() / 100.0}));
                c.shift = None;
                c.shape = false;
            }
        } else if let (Some(p), Some(q), true) = (anchor(a), anchor(b), was != is && same(&rest(a), &rest(b), &Motion::none(), tol)) {
            moved(&mut c, [0, 1, 2].map(|k| q[k] - p[k]));
        } else {
            let tall = (letters(a), letters(b));
            let by = match (a.prims, b.prims) {
                ([Prim::Line { p, .. }], [Prim::Line { p: q, .. }]) => {
                    let len = |p: &[f64; 6]| ((p[3] - p[0]).powi(2) + (p[4] - p[1]).powi(2) + (p[5] - p[2]).powi(2)).sqrt();
                    Some(("length", len(p), len(q)))
                }
                ([Prim::Circle { r, .. } | Prim::Arc { r, .. }], [Prim::Circle { r: s, .. } | Prim::Arc { r: s, .. }]) => Some(("radius", *r, *s)),
                _ if is_text(a) && was == is && (tall.0 - tall.1).abs() > tol => Some(("height", tall.0, tall.1)),
                _ => None,
            };
            match by.filter(|(_, x, y)| (x - y).abs() > tol) {
                Some((field, x, y)) => c.what.push(two(field, json!(round(x, tol)), json!(round(y, tol)))),
                // rows broken in other places are no other shape of a text
                None if is_text(a) && was != is => {}
                None => c.what.push(json!({"field": "shape"})),
            }
            c.shape = true;
        }
    }
    if was != is {
        c.what.push(two("text", json!(was), json!(is)));
    }
    let (x, y) = (looks(a), looks(b));
    for ((field, old), (_, new)) in x.into_iter().zip(y) {
        if !alike(&old, &new) {
            c.what.push(two(field, old, new));
        }
    }
    if let (Some((s, p)), Some((t, q))) = (a.view, b.view) {
        if (s - t).abs() > 1e-6 * s.abs() {
            c.what.push(two("scale", json!(round(s, 1e-3)), json!(round(t, 1e-3))));
        }
        if (p[0] - q[0]).hypot(p[1] - q[1]) > tol * s.abs().max(1.0) {
            c.what.push(two("view", json!(p.map(|x| round(x, tol))), json!(q.map(|x| round(x, tol)))));
        }
    }
    (!c.what.is_empty()).then_some(c)
}

/// What an object says of its own look.
fn looks(t: &Thing) -> [(&'static str, J); 6] {
    let c = t.of.common();
    let weight = match c.line_weight {
        LineWeight::ByLayer => json!("ByLayer"),
        LineWeight::ByBlock => json!("ByBlock"),
        LineWeight::Default => json!("Default"),
        LineWeight::Value(x) => json!(f64::from(x) / 100.0),
    };
    let block = if let EntityType::Insert(i) = t.of { json!(i.block_name) } else { J::Null };
    [
        ("layer", json!(c.layer)),
        ("color", crate::draw_ops::color_json(&c.color)),
        ("linetype", json!(if c.linetype.is_empty() { "ByLayer" } else { c.linetype.as_str() })),
        ("linetype_scale", json!(c.linetype_scale)),
        ("lineweight", weight),
        ("block", block),
    ]
}

// ---------------------------------------------------------------- one entry for one place

fn grouped(a: &Sheet, b: &Sheet, changes: &[Change], tol: f64, reach: f64) -> Vec<Vec<usize>> {
    let n = changes.len();
    let mut lead: Vec<usize> = (0..n).collect();
    fn root(lead: &mut [usize], mut i: usize) -> usize {
        while lead[i] != i {
            lead[i] = lead[lead[i]];
            i = lead[i];
        }
        i
    }
    fn join(lead: &mut [usize], x: usize, y: usize) {
        let (x, y) = (root(lead, x), root(lead, y));
        lead[x.max(y)] = x.min(y);
    }
    let mut alike: HashMap<String, usize> = HashMap::new();
    for (i, c) in changes.iter().enumerate() {
        let t = thing(a, b, c);
        let mut keys = Vec::new();
        keys.extend(t.guid.as_ref().map(|g| format!("guid {g}")));
        keys.extend(c.shift.map(|d| format!("shift {:?}", d.map(|x| (x / (tol * 10.0)).round() as i64))));
        if c.kind == "changed" && c.shift.is_none() && !c.shape {
            keys.push(format!("look {}", J::Array(c.what.clone())));
        }
        // the content of the block was changed: that is one edit wherever the block stands
        if let (EntityType::Insert(x), true) = (t.of, c.shape) {
            keys.push(format!("block {}", x.block_name));
        }
        for k in keys {
            let first = *alike.entry(k).or_insert(i);
            join(&mut lead, first, i);
        }
    }

    // drawn or erased side by side; then what was stretched beside an edit
    let ground = Ground::new(a, b, changes, reach);
    for i in (0..n).filter(|i| changes[*i].kind != "changed") {
        for j in ground.beside(i) {
            if changes[j].kind != "changed" {
                join(&mut lead, i, j);
            }
        }
    }
    let follows = |i: usize| changes[i].kind == "changed" && changes[i].shape && !matches!(thing(a, b, &changes[i]).of, EntityType::Insert(_));
    let mut found: Vec<bool> = (0..n).map(|i| !follows(i)).collect();
    let mut todo: VecDeque<usize> = (0..n).filter(|i| changes[*i].kind != "changed" || changes[*i].shift.is_some()).collect();
    let mut next = 0;
    loop {
        while let Some(i) = todo.pop_front() {
            for j in ground.beside(i) {
                if !found[j] {
                    found[j] = true;
                    join(&mut lead, i, j);
                    todo.push_back(j);
                }
            }
        }
        // nothing moved there: what was stretched side by side is one edit all the same
        while next < n && found[next] {
            next += 1;
        }
        if next == n {
            break;
        }
        found[next] = true;
        todo.push_back(next);
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        groups.entry(root(&mut lead, i)).or_default().push(i);
    }
    groups.into_values().collect()
}

/// The squares that every changed object lies in, where it was and where it is.
struct Ground {
    cells: Vec<HashSet<[i64; 2]>>,
    at: HashMap<[i64; 2], Vec<usize>>,
}

impl Ground {
    fn new(a: &Sheet, b: &Sheet, changes: &[Change], cell: f64) -> Ground {
        let mut out = Ground { cells: Vec::with_capacity(changes.len()), at: HashMap::new() };
        for (i, c) in changes.iter().enumerate() {
            let mut mine = HashSet::new();
            // what only has another look touches nobody
            if c.kind != "changed" || c.shift.is_some() || c.shape {
                for t in [c.old.map(|x| &a.things[x]), c.new.map(|y| &b.things[y])].into_iter().flatten() {
                    t.prims.iter().for_each(|p| walk(p, cell, &mut |q| {
                        mine.insert([(q[0] / cell).floor() as i64, (q[1] / cell).floor() as i64]);
                    }));
                }
            }
            mine.iter().for_each(|c| out.at.entry(*c).or_default().push(i));
            out.cells.push(mine);
        }
        out
    }

    /// The other changed objects next to this one.
    fn beside(&self, i: usize) -> Vec<usize> {
        let mut out: Vec<usize> = self.cells[i].iter().flat_map(|c| (0..9).filter_map(move |n| self.at.get(&[c[0] + n % 3 - 1, c[1] + n / 3 - 1]))).flatten().copied().filter(|j| *j != i).collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// Points along what a primitive draws, no farther than `step` from each other.
fn walk(p: &Prim, step: f64, f: &mut dyn FnMut([f64; 2])) {
    let mut line = |a: [f64; 2], b: [f64; 2]| {
        let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / step).ceil().clamp(1.0, 4000.0) as usize;
        (0..=n).map(|i| i as f64 / n as f64).for_each(|t| f([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]));
    };
    let mut run = |v: &[f64], closed: bool| {
        let pts: Vec<[f64; 2]> = v.chunks_exact(3).map(|c| [c[0], c[1]]).collect();
        pts.windows(2).for_each(|w| line(w[0], w[1]));
        match &pts[..] {
            [one] => line(*one, *one),
            [first, .., last] if closed => line(*last, *first),
            _ => {}
        }
    };
    match p {
        Prim::Line { p, .. } => run(p, false),
        Prim::Poly { p, closed, .. } => run(p, *closed),
        Prim::Face { p, .. } => run(p, true),
        // the edges of the body tell it
        Prim::Mesh { .. } => {}
        Prim::Image { edge, .. } => run(edge, true),
        Prim::Fill { loops, .. } => loops.iter().for_each(|l| run(l, true)),
        Prim::Point { p, .. } => run(p, false),
        Prim::Text { p: at, .. } => text_ends(p).iter().for_each(|q| run(&[at[0], at[1], 0.0, q[0], q[1], 0.0], false)),
        Prim::Circle { c, r, .. } => run(&bow(c, *r, 0.0, 360.0), false),
        Prim::Arc { c, r, a0, a1, .. } => run(&bow(c, *r, *a0, (a1 - a0).rem_euclid(360.0)), false),
    }
}

fn bow(c: &P3, r: f64, from: f64, sweep: f64) -> Vec<f64> {
    (0..=24).flat_map(|i| {
        let t = (from + sweep * i as f64 / 24.0).to_radians();
        [c[0] + r * t.cos(), c[1] + r * t.sin(), 0.0]
    }).collect()
}
