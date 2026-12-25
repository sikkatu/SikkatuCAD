// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! An open drawing and its scene. The scene of a large drawing is a long work (170 000 objects: a fifth of a second to
//! build, a second more to write down), and an edit changes one line of it. So the scene of the drawing before the edit
//! is kept, and what the edit did not touch is taken over from it.
//!
//! What was touched is seen without asking the edit: the library keeps every object behind a pointer of its own and
//! copies the one that is written to, so an object at the same address in both versions is the same object. The pointers
//! of the old version are held as long as they are compared, so an address cannot come back for something else.
//!
//! An object also depends on things that lie outside of it: the colour of its layer, the pattern of its linetype, the
//! content of a block. When any of these differ ([`same_rules`]), or the scene has something that belongs to the whole of
//! it (a warning, a limit that was reached), it is built anew as a whole.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use acadrust::document::CadDocument;
use acadrust::entities::EntityType;
use acadrust::types::Handle;
use serde_json::{json, Value};

use crate::line_circles::Rings;
use crate::scene::Prim;
use crate::scene_emit::{self, build_scene_marked};
use crate::sessions::lock;
use crate::snap::PickIndex;

/// The most primitives of a drawing whose scene a session keeps between touches and edits. A scene of millions of them
/// would sit in memory for as long as the session: that one is built every time.
const MAX_KEPT_PRIMS: usize = 300_000;

/// A drawing at one moment. A clone costs two pointers and never changes: [`Drawing::change`] works on a copy of its own.
#[derive(Clone)]
pub(crate) struct Drawing {
    doc: Arc<CadDocument>,
    kept: Arc<Kept>,
}

/// What was built of this version of the drawing, and of the last one before it that had something built.
#[derive(Default)]
struct Kept {
    /// `None` inside: the scene is too large to be kept.
    seen: OnceLock<Option<Arc<Seen>>>,
    before: Mutex<Option<Arc<Seen>>>,
    rings: OnceLock<Rings>,
}

/// The objects of the model in the order of the scene, and where the primitives of each begin.
struct Order {
    of: Arc<CadDocument>,
    handles: Vec<Handle>,
    /// The addresses of the objects: good for as long as `of` is held.
    objects: Vec<usize>,
    /// `starts[k]..starts[k + 1]` are the primitives of object `k`.
    starts: Vec<u32>,
}

/// The scene of a drawing, ready for touches ([`PickIndex`]).
pub(crate) struct Seen {
    order: Arc<Order>,
    pub index: PickIndex,
}

/// The scene that a screen was given: it can ask for what has changed since.
pub(crate) struct Shown {
    rev: u64,
    order: Arc<Order>,
}

/// A stretch of objects of a new version.
#[derive(Debug, PartialEq)]
enum Part {
    /// These of the old version, by their numbers in it.
    Same { from: usize, count: usize },
    /// These of the new one.
    Fresh { from: usize, count: usize },
}

fn address(e: &EntityType) -> usize {
    std::ptr::from_ref(e) as usize
}

/// How `new` is put together from `old`: the whole of `new`, in its order.
fn parts(old: &[usize], new: &[usize]) -> Vec<Part> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let mut out = Vec::new();
    let mut add = |p: Part| match (out.last_mut(), &p) {
        (Some(Part::Same { from, count }), Part::Same { from: f, count: c }) if *from + *count == *f => *count += c,
        (Some(Part::Fresh { count, .. }), Part::Fresh { count: c, .. }) => *count += c,
        _ => out.push(p),
    };
    if head > 0 {
        add(Part::Same { from: 0, count: head });
    }
    let between = head..old.len() - tail;
    let places: HashMap<usize, usize> = old[between.clone()].iter().zip(between).map(|(a, i)| (*a, i)).collect();
    for (j, a) in new[head..new.len() - tail].iter().enumerate() {
        add(match places.get(a) {
            Some(i) => Part::Same { from: *i, count: 1 },
            None => Part::Fresh { from: head + j, count: 1 },
        });
    }
    if tail > 0 {
        add(Part::Same { from: old.len() - tail, count: tail });
    }
    out
}

/// The numbers of the old objects that no part takes over.
fn gone(parts: &[Part], old: usize) -> Vec<usize> {
    let mut there = vec![false; old];
    for p in parts {
        if let Part::Same { from, count } = p {
            there[*from..from + count].fill(true);
        }
    }
    (0..old).filter(|i| !there[*i]).collect()
}

fn fresh(parts: &[Part]) -> impl Iterator<Item = usize> + '_ {
    parts.iter().flat_map(|p| match p {
        Part::Fresh { from, count } => *from..from + count,
        Part::Same { .. } => 0..0,
    })
}

const MODEL: &str = "*Model_Space";

/// Whether an object of `a` looks the same in `b` as long as nobody wrote to it. `touched` are the objects of the model
/// that differ; whatever else differs (the content of a block) changes how others look.
fn same_rules(a: &CadDocument, b: &CadDocument, touched: &HashSet<Handle>, nothing_missing: bool) -> bool {
    let tables = a.layers == b.layers
        && a.line_types == b.line_types
        && a.text_styles == b.text_styles
        && a.dim_styles == b.dim_styles
        && a.header.linetype_scale == b.header.linetype_scale;
    let blocks = a.block_records.iter().all(|r| r.name == MODEL || b.block_records.get(&r.name).is_some_and(|x| x == r));
    // a new block (a dimension brings one) concerns only those who came with it, unless somebody has waited for it
    let new: Vec<_> = b.block_records.iter().filter(|r| !a.block_records.contains(&r.name)).collect();
    if !tables || !blocks || !(new.is_empty() || nothing_missing) {
        return false;
    }
    // the look of a table is an object of its own
    let table = |d: &CadDocument| touched.iter().any(|h| matches!(d.get_entity(*h), Some(EntityType::Table(_))));
    if (table(a) || table(b) || a.objects.len() != b.objects.len()) && a.objects != b.objects {
        return false;
    }
    let inside: HashSet<Handle> = new.iter().flat_map(|r| r.entity_handles.iter().copied()).collect();
    let all = |d: &CadDocument| d.entities().map(address).collect::<Vec<usize>>();
    let (x, y) = (all(a), all(b));
    let p = parts(&x, &y);
    let (lost, come): (HashSet<usize>, HashSet<usize>) = (gone(&p, x.len()).into_iter().collect(), fresh(&p).collect());
    let known = |e: &EntityType| touched.contains(&e.common().handle) || inside.contains(&e.common().handle) || matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_));
    (lost.is_empty() || a.entities().enumerate().filter(|(i, _)| lost.contains(i)).all(|(_, e)| known(e)))
        && (come.is_empty() || b.entities().enumerate().filter(|(i, _)| come.contains(i)).all(|(_, e)| known(e)))
}

impl Order {
    fn new(of: &Arc<CadDocument>, starts: Vec<u32>) -> Order {
        let (handles, objects) = crate::scene_more::model_in_order(of).into_iter().map(|e| (e.common().handle, address(e))).unzip();
        Order { of: Arc::clone(of), handles, objects, starts }
    }

    /// The object with this number in the scene.
    fn object(&self, k: usize) -> &EntityType {
        self.of.get_entity(self.handles[k]).expect("the model named it")
    }

    /// How `new` is put together from this one; `None`: more has changed than single objects.
    fn parts_of(&self, new: &Order, nothing_missing: bool) -> Option<Vec<Part>> {
        let p = parts(&self.objects, &new.objects);
        if Arc::ptr_eq(&self.of, &new.of) {
            return Some(p);
        }
        let lost = gone(&p, self.objects.len());
        let touched: HashSet<Handle> =
            lost.iter().map(|k| self.handles[*k]).chain(fresh(&p).map(|k| new.handles[k])).collect();
        same_rules(&self.of, &new.of, &touched, nothing_missing).then_some(p)
    }
}

impl Seen {
    /// Where the primitives of each object of the model are, in the order of the objects.
    pub(crate) fn stretches(&self) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
        self.order.starts.windows(2).map(|w| w[0] as usize..w[1] as usize)
    }

    fn build(doc: &Arc<CadDocument>) -> Seen {
        let mut starts = Vec::new();
        let scene = build_scene_marked(doc, crate::scene_more::model_in_order(doc).into_iter(), scene_emit::MAX_PRIMS, &mut |n| starts.push(n as u32));
        starts.push(scene.prims.len() as u32);
        Seen { order: Arc::new(Order::new(doc, starts)), index: PickIndex::build(scene) }
    }

    /// The scene of `doc` from the one of an earlier version; `None`: it has to be built anew.
    fn after(old: Arc<Seen>, doc: &Arc<CadDocument>) -> Option<Seen> {
        let whole = &old.index.scene;
        if whole.truncated || whole.tied || !whole.warnings.is_empty() {
            return None;
        }
        let mut order = Order::new(doc, Vec::new());
        let p = old.order.parts_of(&order, whole.unsupported.is_empty())?;
        let lost = gone(&p, old.order.objects.len());
        let come: Vec<usize> = fresh(&p).collect();
        if (lost.len() + come.len()) * 2 > order.objects.len() {
            return None; // as much work as all of it
        }
        let mut marks = Vec::new();
        let added = build_scene_marked(doc, come.iter().map(|k| order.object(*k)), scene_emit::MAX_PRIMS, &mut |n| marks.push(n));
        let removed = build_scene_marked(&old.order.of, lost.iter().map(|k| old.order.object(*k)), scene_emit::MAX_PRIMS, &mut |_| {});
        if added.truncated || added.tied || !added.warnings.is_empty() || added.prims.len() + whole.prims.len() > scene_emit::MAX_PRIMS {
            return None;
        }
        marks.push(added.prims.len());
        let numbers = |all: &HashMap<String, usize>, less: &HashMap<String, usize>, more: &HashMap<String, usize>| {
            let mut n = all.clone();
            less.iter().for_each(|(k, v)| *n.entry(k.clone()).or_default() -= v);
            more.iter().for_each(|(k, v)| *n.entry(k.clone()).or_default() += v);
            n.retain(|_, v| *v > 0);
            n
        };
        let counts = numbers(&whole.counts, &removed.counts, &added.counts);
        let unsupported = numbers(&whole.unsupported, &removed.unsupported, &added.unsupported);
        let from = Arc::clone(&old.order);
        let index = Arc::try_unwrap(old).map(|s| s.index).unwrap_or_else(|s| s.index.clone());
        let mut taken: Vec<Option<Prim>> = index.scene.prims.into_iter().map(Some).collect();
        let mut added: Vec<Option<Prim>> = added.prims.into_iter().map(Some).collect();
        let mut prims: Vec<Prim> = Vec::with_capacity(taken.len() + added.len());
        // where each primitive comes from: the old one with this number, or a new one
        let mut origin: Vec<Option<usize>> = Vec::with_capacity(taken.len() + added.len());
        let mut nth = 0;
        for part in &p {
            match part {
                Part::Same { from: k, count } => {
                    for o in *k..k + count {
                        order.starts.push(prims.len() as u32);
                        for i in from.starts[o] as usize..from.starts[o + 1] as usize {
                            prims.push(taken[i].take().expect("an object stands in one place"));
                            origin.push(Some(i));
                        }
                    }
                }
                Part::Fresh { count, .. } => {
                    for _ in 0..*count {
                        order.starts.push(prims.len() as u32);
                        for prim in &mut added[marks[nth]..marks[nth + 1]] {
                            prims.push(prim.take().expect("an object is built once"));
                            origin.push(None);
                        }
                        nth += 1;
                    }
                }
            }
        }
        order.starts.push(prims.len() as u32);
        let scene = scene_emit::whole_scene(doc, prims, index.scene.layers, counts, unsupported, false, &[]);
        let index = PickIndex::from_parts(scene, index.bbox, index.chunks, &origin);
        Some(Seen { order: Arc::new(order), index })
    }
}

impl Drawing {
    pub(crate) fn new(doc: CadDocument) -> Drawing {
        Drawing { doc: Arc::new(doc), kept: Arc::default() }
    }

    pub(crate) fn doc(&self) -> &CadDocument {
        &self.doc
    }

    /// The drawing to write to. Who holds a clone of it goes on reading what there was.
    pub(crate) fn change(&mut self) -> &mut CadDocument {
        self.kept = Arc::new(self.kept.next());
        Arc::make_mut(&mut self.doc)
    }

    /// Another version takes the place of this one, which is returned (undo and redo).
    pub(crate) fn replace(&mut self, doc: Arc<CadDocument>) -> Arc<CadDocument> {
        self.kept = Arc::new(self.kept.next());
        std::mem::replace(&mut self.doc, doc)
    }

    /// This version on its own, without what was built of it.
    pub(crate) fn version(&self) -> Arc<CadDocument> {
        Arc::clone(&self.doc)
    }

    /// The circles that are made of lines: looked for when a line is first touched, then kept until the drawing changes.
    pub(crate) fn rings(&self) -> &Rings {
        self.kept.rings.get_or_init(|| Rings::find(&self.doc))
    }

    /// The scene: built when it is first asked for, then kept until the drawing changes.
    pub(crate) fn seen(&self) -> Arc<Seen> {
        let build = || {
            let before = lock(&self.kept.before).take();
            before.and_then(|b| Seen::after(b, &self.doc)).unwrap_or_else(|| Seen::build(&self.doc))
        };
        let mut large = None;
        let kept = self.kept.seen.get_or_init(|| {
            let s = Arc::new(build());
            if s.index.scene.prims.len() > MAX_KEPT_PRIMS {
                large = Some(s);
                return None;
            }
            Some(s)
        });
        kept.clone().or(large).unwrap_or_else(|| Arc::new(build()))
    }

    /// The scene for the app's own screen, which has the one of `since` (a `rev`) already: the reply then has `parts`
    /// instead of `prims`, `{"from", "count"}` for primitives that the screen has and `{"prims": [...]}` for the others,
    /// which make up the new scene in this order. `shown` remembers what the screen got. `rev` is the number of this
    /// version.
    pub(crate) fn scene_since(&self, shown: &Mutex<Option<Shown>>, since: Option<u64>, rev: u64) -> Value {
        let seen = self.seen();
        let scene = &seen.index.scene;
        let had = lock(shown).replace(Shown { rev, order: Arc::clone(&seen.order) });
        let parts = had
            .filter(|s| since == Some(s.rev) && !scene.truncated && seen.order.starts.len() == seen.order.objects.len() + 1)
            .and_then(|s| Some((s.order.parts_of(&seen.order, scene.unsupported.is_empty())?, s.order)));
        let mut out = match parts {
            Some((parts, had)) => {
                let prims = |o: &Order, from: usize, count: usize| o.starts[from] as usize..o.starts[from + count] as usize;
                let list: Vec<Value> = parts
                    .iter()
                    .map(|p| match p {
                        Part::Same { from, count } => {
                            let r = prims(&had, *from, *count);
                            json!({"from": r.start, "count": r.len()})
                        }
                        Part::Fresh { from, count } => {
                            json!({"prims": scene.prims[prims(&seen.order, *from, *count)].iter().map(Prim::to_json).collect::<Vec<_>>()})
                        }
                    })
                    .collect();
                let mut out = scene.about_json();
                out["since"] = json!(since);
                out["parts"] = Value::Array(list);
                out
            }
            None => scene.to_json(),
        };
        out["rev"] = json!(rev);
        out
    }
}

impl Kept {
    /// For the next version: the scene that was built last, of this version or of one before it.
    fn next(&self) -> Kept {
        let last = match self.seen.get() {
            Some(seen) => seen.clone(),
            None => lock(&self.before).clone(),
        };
        Kept { before: Mutex::new(last), ..Kept::default() }
    }
}

/// About how many bytes the version `old` keeps in memory for itself once `new` has taken its place. The two share the
/// objects that neither wrote to: what is left of `old` is its lists and tables, and the objects that were changed or
/// deleted, each as large as an object of this file is (`file` bytes long) on the average.
pub(crate) fn own_bytes(old: &CadDocument, new: &CadDocument, file: u64) -> u64 {
    /// An address, a place in the index by handle and one in the list of a block.
    const PER_OBJECT: u64 = 56;
    /// A dictionary, a style, a record of a table.
    const PER_RECORD: u64 = 512;
    let all = |d: &CadDocument| d.entities().map(address).collect::<Vec<usize>>();
    let (a, b) = (all(old), all(new));
    let lost = gone(&parts(&a, &b), a.len()).len() as u64;
    let n = (a.len() as u64).max(1);
    let object = (file.saturating_mul(4) / n).max(1024);
    let records = old.objects.len() + old.layers.iter().count() + old.block_records.iter().count() + old.line_types.iter().count();
    n * PER_OBJECT + records as u64 * PER_RECORD + lost * object
}

#[cfg(test)]
mod tests {
    use acadrust::entities::{Circle, Line, Text};
    use acadrust::types::Vector3;

    use super::*;
    use crate::edit::{broken, run_in};
    use crate::sessions::{Doc, Facts, Session, Slot};

    fn drawing(s: &Session) -> &Drawing {
        match &s.doc {
            Doc::Cad(d) => d,
            Doc::Ifc(_) => panic!("a drawing"),
        }
    }

    fn line(k: usize) -> EntityType {
        let (x, y) = ((k % 200) as f64 * 10.0, (k / 200) as f64 * 10.0);
        EntityType::Line(Line::from_points(Vector3::new(x, y, 0.0), Vector3::new(x + 7.0, y + 3.0, 0.0)))
    }

    /// A drawing of `n` lines, and a circle and a text.
    fn of_lines(n: usize) -> Session {
        let mut doc = CadDocument::new();
        for k in 0..n {
            doc.add_entity(line(k)).expect("a line");
        }
        doc.add_entity(EntityType::Circle(Circle::from_center_radius(Vector3::new(50.0, 50.0, 0.0), 20.0))).expect("a circle");
        doc.add_entity(EntityType::Text(Text::with_value("words", Vector3::new(5.0, 5.0, 0.0)))).expect("a text");
        Session::unsaved(Doc::Cad(Drawing::new(doc)))
    }

    fn fixture(name: &str) -> Session {
        crate::read_session(&format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).expect("the drawing opens")
    }

    /// The handles of the objects of the scene, each once, in its order.
    fn objects(s: &Session) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for p in &drawing(s).seen().index.scene.prims {
            let h = crate::draw_ops::meta_of(p).h.split('/').next().unwrap_or_default().to_string();
            if out.last() != Some(&h) {
                out.push(h);
            }
        }
        out
    }

    /// The scene that was put together from the one before the edits is the one that is built from nothing.
    fn as_from_nothing(s: &Session, after: &str) {
        let (seen, anew) = (drawing(s).seen(), Seen::build(&drawing(s).version()));
        assert_eq!(seen.index.scene.to_json(), anew.index.scene.to_json(), "after {after}");
        assert_eq!(seen.order.starts, anew.order.starts, "after {after}");
        assert_eq!(format!("{:?}", seen.index.bbox), format!("{:?}", anew.index.bbox), "after {after}");
        assert_eq!(seen.index.chunks, anew.index.chunks, "after {after}");
        let runs = |i: &PickIndex| i.runs.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>();
        assert_eq!(runs(&seen.index), runs(&anew.index), "after {after}");
    }

    fn edit(s: &mut Session, action: &str, target: Option<&str>, params: Value) -> Value {
        run_in(s, "edit", &json!({"action": action, "target": target, "params": params})).unwrap_or_else(|e| panic!("{action}: {e:?}"))
    }

    #[test]
    fn a_new_version_is_put_together_from_the_old_one() {
        let same = |from, count| Part::Same { from, count };
        let fresh = |from, count| Part::Fresh { from, count };
        assert_eq!(parts(&[1, 2, 3], &[1, 2, 3]), [same(0, 3)]);
        assert_eq!(parts(&[1, 2, 3], &[1, 2, 3, 9]), [same(0, 3), fresh(3, 1)]);
        assert_eq!(parts(&[1, 2, 3, 4], &[1, 9, 3, 4]), [same(0, 1), fresh(1, 1), same(2, 2)]);
        assert_eq!(parts(&[1, 2, 3, 4], &[1, 4]), [same(0, 1), same(3, 1)]);
        assert_eq!(parts(&[1, 2, 3, 4], &[4, 9, 3, 1]), [same(3, 1), fresh(1, 1), same(2, 1), same(0, 1)]);
        assert_eq!(parts(&[1, 2, 3, 4, 5], &[1, 8, 9, 3, 7, 5]), [same(0, 1), fresh(1, 2), same(2, 1), fresh(4, 1), same(4, 1)]);
        assert_eq!(parts(&[], &[1, 2]), [fresh(0, 2)]);
        assert_eq!(parts(&[1, 2], &[]), []);
        assert_eq!(gone(&parts(&[1, 2, 3, 4], &[4, 9, 3, 1]), 4), [1]);
    }

    /// Every kind of edit, on drawings with blocks, dimensions, hatches and rooms.
    #[test]
    fn the_scene_after_an_edit_is_the_one_that_is_built_from_nothing() {
        for name in ["sikkatu-p01.dxf", "sikkatu-s08.dxf", "sikkatu-variants.dxf"] {
            let mut s = fixture(name);
            let all = objects(&s);
            let (first, middle, last) = (all[0].as_str(), all[all.len() / 2].as_str(), all[all.len() - 1].as_str());
            let mut steps = 0;
            let mut check = |s: &mut Session, action: &str, target: Option<&str>, params: Value| {
                edit(s, action, target, params);
                as_from_nothing(s, &format!("{action} in {name}"));
                steps += 1;
            };
            check(&mut s, "add", None, json!({"type": "LINE", "geom": {"start": [0, 0], "end": [500, 700]}}));
            check(&mut s, "add", None, json!({"type": "DIMENSION", "geom": {"kind": "aligned", "p1": [0, 0], "p2": [1000, 0], "offset": 300}}));
            check(&mut s, "move", Some(middle), json!({"dx": 100, "dy": -50}));
            check(&mut s, "set_color", Some(first), json!({"aci": 3}));
            check(&mut s, "clone", Some(middle), json!({"dx": 4000}));
            check(&mut s, "set_layer", Some(last), json!({"layer": "A new layer"}));
            check(&mut s, "delete", Some(first), json!({}));
            check(&mut s, "add_layer", None, json!({"name": "Dashed", "linetype": "DASHED", "aci": 5}));
            check(&mut s, "set_layer", Some(middle), json!({"layer": "Dashed"}));
            check(&mut s, "set_layer_props", None, json!({"name": "Dashed", "aci": 1, "lineweight": 50}));
            check(&mut s, "make_block", None, json!({"name": "Two", "handles": [middle, last]}));
            check(&mut s, "set_units", None, json!({"insunits": 6}));
            for op in ["undo", "redo", "undo"] {
                for _ in 0..steps {
                    run_in(&mut s, op, &json!({})).expect("a step");
                    as_from_nothing(&s, &format!("{op} in {name}"));
                }
            }
            assert_eq!(objects(&s), all, "everything is taken back");
        }
    }

    /// The list that the app's screen keeps, changed by what the core tells it.
    fn on_the_screen(had: &[Value], reply: &Value) -> Vec<Value> {
        let Some(parts) = reply["parts"].as_array() else { return reply["prims"].as_array().expect("prims").clone() };
        let mut out = Vec::new();
        for p in parts {
            match p["prims"].as_array() {
                Some(fresh) => out.extend(fresh.iter().cloned()),
                None => {
                    let from = p["from"].as_u64().expect("from") as usize;
                    out.extend_from_slice(&had[from..from + p["count"].as_u64().expect("count") as usize]);
                }
            }
        }
        out
    }

    /// ТЗ 4, error 32: after a line was drawn on a sheet of 170 000 objects all of them went to the screen again.
    #[test]
    fn the_screen_is_told_only_what_has_changed() {
        let slot = Slot::new(of_lines(3000), Facts::default());
        let ask = |v: Value| crate::api_global::run_op(&slot, &v.to_string(), true, true).expect("an answer");
        let scene = |since: Option<u64>| ask(json!({"op": "scene", "keep": true, "since": since}));
        let whole = |reply: &Value| {
            let full = ask(json!({"op": "scene"}));
            for k in ["layers", "counts", "bounds", "units", "unsupported"] {
                assert_eq!(reply[k], full[k], "{k}");
            }
            full["prims"].as_array().expect("prims").clone()
        };
        let fresh = |r: &Value| r["parts"].as_array().expect("parts").iter().filter_map(|p| p["prims"].as_array()).map(Vec::len).sum::<usize>();

        let mut screen = on_the_screen(&[], &scene(None));
        assert_eq!(screen.len(), 3002);
        let mut rev = 0;
        let mut told = Vec::new();
        for (action, target, params) in [
            ("add", None, json!({"type": "LINE", "geom": {"start": [0, 0], "end": [5, 5]}})),
            ("move", Some(1500), json!({"dx": 3})),
            ("delete", Some(700), json!({})),
        ] {
            let target = target.map(|k: usize| screen[k]["h"].clone());
            ask(json!({"op": "edit", "action": action, "target": target, "params": params}));
            let reply = scene(Some(rev));
            told.push(fresh(&reply));
            screen = on_the_screen(&screen, &reply);
            rev = reply["rev"].as_u64().expect("rev");
            assert_eq!(screen, whole(&reply), "after {action}");
        }
        assert_eq!(told, [1, 1, 0]);
        // two edits of an agent and an undo between two looks of the screen
        ask(json!({"op": "edit", "action": "add", "params": {"type": "POINT", "geom": {"at": [1, 1]}}}));
        ask(json!({"op": "edit", "action": "add", "params": {"type": "POINT", "geom": {"at": [2, 2]}}}));
        ask(json!({"op": "undo"}));
        let reply = scene(Some(rev));
        assert_eq!(fresh(&reply), 1);
        screen = on_the_screen(&screen, &reply);
        assert_eq!(screen, whole(&reply));
        rev = reply["rev"].as_u64().expect("rev");
        // a colour of a layer is the colour of all that lies on it: then the whole scene comes
        ask(json!({"op": "edit", "action": "set_layer_props", "params": {"name": "0", "aci": 1}}));
        let reply = scene(Some(rev));
        assert!(reply["parts"].is_null() && reply["prims"].as_array().map(Vec::len) == Some(3003));
        // and so it does for a screen that has another scene than the one it was given last
        assert!(scene(Some(rev))["parts"].is_null());
        // an agent gets what it has always got, and does not take the place of the screen
        let agent = crate::api_global::run_op(&slot, r#"{"op":"scene","keep":true,"since":1}"#, false, false).expect("an answer");
        assert!(agent["parts"].is_null() && agent["rev"].is_null() && agent["prims"].is_array());
    }

    /// ТЗ 4, error 33: a DXF of 27 MB kept one step, by an estimate that took every step for a copy of the whole.
    #[test]
    fn a_large_drawing_keeps_all_its_steps() {
        let mut s = of_lines(20_000);
        s.stamp.0 = 27 << 20;
        let first = objects(&s);
        for k in 0..crate::edit::MAX_UNDO {
            edit(&mut s, "move", Some(&first[k * 7]), json!({"dx": 1}));
        }
        let kept = crate::edit::history(&s)["entries"].as_array().map(Vec::len);
        assert_eq!(kept, Some(crate::edit::MAX_UNDO));
        // a step that wrote to every object does take a copy of them all
        let all: Vec<Value> = first.iter().take(1000).map(|h| json!({"action": "move", "target": h, "params": {"dx": 1}})).collect();
        let before = drawing(&s).version();
        run_in(&mut s, "edit_batch", &json!({"edits": all})).expect("a batch");
        let one = own_bytes(&before, drawing(&s).doc(), 27 << 20);
        assert!(one > 1000 * (27 << 20) * 4 / 20_002, "{one}");
    }

    /// ТЗ 4, error 47: a panic in the middle of an edit left the drawing half changed.
    #[test]
    fn an_edit_that_breaks_off_leaves_the_drawing_as_it_was() {
        let mut s = of_lines(50);
        let all = objects(&s);
        edit(&mut s, "move", Some(&all[3]), json!({"dx": 1}));
        let before = drawing(&s).seen().index.scene.to_json();
        for (op, v) in [
            ("edit", json!({"action": "move", "target": all[5], "params": {"dx": 100}})),
            ("edit", json!({"action": "add", "params": {"type": "LINE", "geom": {"start": [0, 0], "end": [5, 5]}}})),
            ("edit_batch", json!({"edits": [{"action": "delete", "target": all[7]}, {"action": "delete", "target": all[8]}]})),
        ] {
            let (code, msg) = broken::during(|| run_in(&mut s, op, &v)).expect_err("it breaks off");
            assert!(code == "internal" && msg.contains("broken on purpose"), "{code}: {msg}");
            assert_eq!(drawing(&s).seen().index.scene.to_json(), before, "{v}");
            assert_eq!(s.edit.rev, 1);
        }
        // it goes on from here
        edit(&mut s, "delete", Some(&all[7]), json!({}));
        run_in(&mut s, "undo", &json!({})).expect("undo");
        run_in(&mut s, "undo", &json!({})).expect("undo");
        assert_eq!(objects(&s), all);
    }

    /// The same for a model; the undo history still describes it.
    #[test]
    fn an_edit_that_breaks_off_leaves_the_model_as_it_was() {
        let mut s = fixture("sikkatu-house-b.ifc");
        let bytes = |s: &Session| match &s.doc {
            Doc::Ifc(d) => {
                let f = std::env::temp_dir().join(format!("sikkatu-broken-{}.ifc", std::process::id()));
                d.write_to(f.to_str().expect("a path")).expect("written");
                let b = std::fs::read(&f).expect("read");
                std::fs::remove_file(&f).expect("removed");
                b
            }
            Doc::Cad(_) => panic!("a model"),
        };
        let opened = bytes(&s);
        let wall = match &s.doc {
            Doc::Ifc(d) => d.dispatch(r#"{"op":"find","selector":"IfcWall","limit":1}"#, 0).expect("walls")["items"][0]["guid"].clone(),
            Doc::Cad(_) => panic!("a model"),
        };
        let go = |dx: f64| json!({"action": "move", "target": wall, "params": {"dx": dx}, "validate": false});
        run_in(&mut s, "edit", &go(0.5)).expect("a move");
        let before = bytes(&s);
        assert!(broken::during(|| run_in(&mut s, "edit", &go(1.0))).is_err());
        assert!(broken::during(|| run_in(&mut s, "edit_batch", &json!({"edits": [go(1.0), go(2.0)], "validate": false}))).is_err());
        assert!(bytes(&s) == before, "nothing of it is left");
        run_in(&mut s, "undo", &json!({})).expect("undo");
        assert!(bytes(&s) == opened);
    }

    /// Who reads a drawing goes on reading it as it was, and who draws does not wait for him.
    #[test]
    fn a_reader_and_an_edit_do_not_meet() {
        let slot = Slot::new(of_lines(10), Facts::default());
        let (Doc::Cad(reader), rev) = slot.doc() else { panic!("a drawing") };
        slot.change(|s| edit(s, "add", None, json!({"type": "POINT", "geom": {"at": [1, 1]}})));
        assert_eq!((rev, slot.facts().rev), (0, 1));
        assert_eq!(reader.seen().index.scene.prims.len(), 12);
        let (Doc::Cad(now), _) = slot.doc() else { panic!("a drawing") };
        assert_eq!(now.seen().index.scene.prims.len(), 13);
    }
}
