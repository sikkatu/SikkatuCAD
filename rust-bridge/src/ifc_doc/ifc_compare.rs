// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `compare` of two versions of a model: what was added, what was removed, what was changed, one entry for one edit.
//!
//! Two files that differ by one moved wall differ in many elements: its door went with it, the walls that end at it grew
//! or shrank, the rooms on both sides have other areas. A list of them all hides the edit. So:
//!
//! - **An element is compared by what it is**, not by how the file is written: its attributes, its type, material,
//!   storey, properties and quantities, and its body in the world. Numbers of lines, sets written again under new
//!   numbers and the order of a file do not count.
//! - **An element is known by its `GlobalId`.** One that got a new number is found by its body, or by its class and its
//!   name when these are the only ones left.
//! - **What follows from an edit stands under it** (`with`): what moved by the same way; doors in a moved wall; walls,
//!   beams and pipes of which only an end moved; rooms, slabs and coverings that got another outline next to it; a wall
//!   cut in two or joined into one. The same change of properties of many elements is one edit too.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use ifc::properties::{PropertyValue, Quantity};
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{dot, guid, is_a, relations_of, V3};
use super::ifc_mep::{attr_ref, name_of};
use super::ifc_penetration::len3;
use super::ifc_shape::{add, mul, sub};
use super::ifc_takeoff::{natural, Reader};
use super::*;

/// Bodies and places nearer than this are the same, metres: half a millimetre. Exporters round.
const TOLERANCE: f64 = 0.0005;
/// How far from an edit its consequences are looked for, metres: walls of a frame house stop at the faces of columns.
const NEAR: f64 = 0.5;
/// Elements nearer than this touch, metres.
const TOUCH: f64 = 0.05;

/// What an element is known by and compared by, one key for each fact.
type Facts = BTreeMap<(&'static str, String, String), J>;

struct Item {
    id: EntityId,
    guid: String,
    class: String,
    name: Option<String>,
    storey: Option<String>,
    facts: Facts,
    /// Where it stands: its frame in the world, when it has a placement.
    world: Option<ifc::geometry::Transform>,
    body: Option<Geo>,
    /// The element that it is a part of, stands in or covers.
    host: Option<String>,
    /// It is a part of that element: a slab of a roof, a flight of a stair.
    part: bool,
    /// An opening with something in it is told by what is in it.
    filled_by: Option<String>,
}

/// The body of an element in the world.
struct Geo {
    points: Vec<V3>,
    triangles: usize,
    lo: V3,
    hi: V3,
}

impl Geo {
    fn centre(&self) -> V3 {
        mul(add(self.lo, self.hi), 0.5)
    }
}

/// How the body of an element differs from what it was.
#[derive(Default)]
struct Motion {
    shift: Option<V3>,
    turned: Option<f64>,
    /// The axes of its box that got another size: which, old, new.
    sizes: Vec<(&'static str, f64, f64)>,
    /// Another shape in the same box.
    shape: bool,
}

struct Change {
    kind: &'static str,
    old: Option<usize>,
    new: Option<usize>,
    what: Vec<J>,
    motion: Motion,
    /// It can follow from an edit beside it.
    follows: bool,
    lo: V3,
    hi: V3,
}

impl Change {
    fn of_body(&self) -> bool {
        self.kind != "changed" || self.motion.shift.is_some() || self.motion.turned.is_some() || !self.motion.sizes.is_empty() || self.motion.shape
    }
}

struct Side<'a> {
    m: &'a Model,
    schema: &'static Schema,
    items: Vec<Item>,
    by_guid: HashMap<String, usize>,
}

pub(crate) fn compare(new: &IfcDoc, old: &IfcDoc, v: &J) -> Result<J, ApiErr> {
    let tol = match v.get("tolerance") {
        None | Some(J::Null) => TOLERANCE,
        Some(x) => x
            .as_f64()
            .filter(|t| (0.0..=1.0).contains(t))
            .ok_or_else(|| ApiErr::from(crate::refusal::Refusal::bad("param_bad_value", "\"tolerance\" is a length in metres from 0 to 1").param("tolerance")))?,
    };
    // the bodies are what takes the time: both models at once
    let (a, b) = std::thread::scope(|s| {
        let other = s.spawn(|| Side::read(old));
        let b = Side::read(new);
        (other.join().unwrap_or_else(|_| Err(err("edit_failed", "the older model could not be read"))), b)
    });
    let (a, b) = (a?, b?);
    let pairs = matched(&a, &b, tol);
    let renumbered = pairs.iter().filter(|(x, y)| a.items[*x].guid != b.items[*y].guid).count();

    let mut changes: Vec<Change> = Vec::new();
    for (x, y) in &pairs {
        changes.extend(changed(&a.items[*x], &b.items[*y], tol).map(|c| Change { old: Some(*x), new: Some(*y), ..c }));
    }
    let (was, is): (HashSet<usize>, HashSet<usize>) = pairs.iter().copied().unzip();
    for (side, seen, kind) in [(&a, &was, "removed"), (&b, &is, "added")] {
        for (i, e) in side.items.iter().enumerate().filter(|(i, _)| !seen.contains(i)) {
            let (lo, hi) = e.body.as_ref().map(|g| (g.lo, g.hi)).unwrap_or_else(|| (e.place(), e.place()));
            let (old, new) = if kind == "removed" { (Some(i), None) } else { (None, Some(i)) };
            changes.push(Change { kind, old, new, what: Vec::new(), motion: Motion::default(), follows: false, lo, hi });
        }
    }
    // one order whatever the files are written in
    changes.sort_by_cached_key(|c| {
        let e = item(&a, &b, c);
        (rank(&e.class), e.class.clone(), natural(e.name.as_deref().unwrap_or("")), e.guid.clone())
    });

    let leads = grouped(&a, &b, &mut changes);
    let mut under: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, lead) in leads.iter().enumerate() {
        let all = under.entry(*lead).or_default();
        if i != *lead {
            all.push(i);
        }
    }
    let count = |k: &str| changes.iter().filter(|c| c.kind == k && !hidden(item(&a, &b, c))).count();
    let totals = json!({"added": count("added"), "removed": count("removed"), "changed": count("changed"), "unchanged": pairs.iter().filter(|(_, y)| !hidden(&b.items[*y])).count() - count("changed")});
    let mut list: Vec<(usize, J)> = Vec::new();
    // bars that no other edit took along: a line for each concrete that they lie in
    let bars: BTreeSet<usize> = under.keys().copied().filter(|i| is_steel(item(&a, &b, &changes[*i]))).collect();
    if !bars.is_empty() {
        let all: Vec<&Change> = under.iter().filter(|(lead, _)| bars.contains(lead)).flat_map(|(lead, with)| std::iter::once(lead).chain(with)).map(|i| &changes[*i]).collect();
        let same: HashMap<&str, &str> = pairs.iter().map(|(x, y)| (a.items[*x].guid.as_str(), b.items[*y].guid.as_str())).collect();
        list.extend(steel_changes(&a, &b, &all, &tally(old)?, &tally(new)?, &same));
    }
    for (lead, with) in under.iter().filter(|(lead, _)| !bars.contains(lead)) {
        let mut e = told(&a, &b, &changes[*lead]);
        // an opening goes with its door and says nothing of its own then
        let with: Vec<&Change> = with.iter().map(|i| &changes[*i]).filter(|c| !hidden(item(&a, &b, c))).collect();
        let (mut lo, mut hi) = (changes[*lead].lo, changes[*lead].hi);
        for c in &with {
            grow(&mut lo, &mut hi, c);
        }
        if !with.is_empty() {
            e["with"] = J::Array(with.iter().map(|c| told(&a, &b, c)).collect());
        }
        e["box"] = json!([lo, hi]);
        let order = ["changed", "added", "removed"].iter().position(|k| *k == changes[*lead].kind).unwrap_or(3);
        list.push((order, e));
    }
    list.sort_by_key(|(order, _)| *order);
    Ok(json!({
        "format": "ifc",
        "same": list.is_empty(),
        "total": list.len(),
        "totals": totals,
        "renumbered": renumbered,
        "tolerance": tol,
        "changes": list.into_iter().map(|(_, e)| e).collect::<Vec<_>>(),
    }))
}

fn is_steel(e: &Item) -> bool {
    e.class.starts_with("IfcReinforcing") || e.class.starts_with("IfcTendon")
}

/// How many bars of each diameter (in tenths of a millimetre) lie in what, by the `GlobalId` of the concrete.
type Tally = HashMap<String, BTreeMap<i64, usize>>;

fn tally(doc: &IfcDoc) -> Result<Tally, ApiErr> {
    let s = doc.steelwork()?;
    let mut out = Tally::new();
    for p in &s.positions {
        for id in &p.of {
            if let Some(g) = s.host.get(id).and_then(|h| doc.guid_of(*h)) {
                *out.entry(g).or_default().entry((p.diameter * 1e4).round() as i64).or_insert(0) += p.count / p.of.len().max(1);
            }
        }
    }
    Ok(out)
}

/// The changes of bars as a person tells them: so many of a diameter in this slab before, so many now. `same`: the new
/// `GlobalId` of what is in both versions.
fn steel_changes(a: &Side, b: &Side, all: &[&Change], old: &Tally, new: &Tally, same: &HashMap<&str, &str>) -> Vec<(usize, J)> {
    // the concrete round a bar, whatever cages it lies in; a bar on its own stands by its storey
    let concrete = |side: &Side, i: usize| -> Option<usize> {
        let mut at = side.items[i].host.as_ref()?;
        for _ in 0..8 {
            let next = *side.by_guid.get(at)?;
            let e = &side.items[next];
            if !is_steel(e) && e.class != "IfcElementAssembly" {
                return Some(next);
            }
            at = e.host.as_ref()?;
        }
        None
    };
    #[derive(Default)]
    struct In<'c> {
        guid: Option<String>,
        name: Option<String>,
        storey: Option<String>,
        of: Vec<&'c Change>,
    }
    let mut by: BTreeMap<String, In> = BTreeMap::new();
    for c in all {
        let (side, i) = match (c.new, c.old) {
            (Some(i), _) => (b, i),
            (None, Some(i)) => (a, i),
            (None, None) => continue,
        };
        let host = concrete(side, i).map(|h| &side.items[h]);
        let guid = host.map(|h| if c.new.is_some() { h.guid.as_str() } else { same.get(h.guid.as_str()).copied().unwrap_or(&h.guid) }.to_string());
        let storey = side.items[i].storey.clone();
        let key = guid.clone().unwrap_or_else(|| format!("~{}", storey.as_deref().unwrap_or_default()));
        let g = by.entry(key).or_default();
        if g.of.is_empty() {
            g.name = host.and_then(|h| h.name.clone());
            g.storey = storey;
        }
        g.guid = guid;
        g.of.push(c);
    }
    let back: HashMap<&str, &str> = same.iter().map(|(x, y)| (*y, *x)).collect();
    by.into_values()
        .map(|g| {
            let none = BTreeMap::new();
            let is = g.guid.as_deref().and_then(|x| new.get(x)).unwrap_or(&none);
            let was = g.guid.as_deref().and_then(|x| old.get(back.get(x).copied().unwrap_or(x))).unwrap_or(&none);
            let mut what: Vec<J> = Vec::new();
            for d in was.keys().chain(is.keys()).collect::<BTreeSet<_>>() {
                let (x, y) = (was.get(d).copied().unwrap_or(0), is.get(d).copied().unwrap_or(0));
                if x != y {
                    what.push(json!({"field": "bars", "diameter": *d as f64 / 1e4, "old": x, "new": y}));
                }
            }
            let other = g.of.iter().filter(|c| c.kind == "changed").count();
            if other > 0 || what.is_empty() {
                what.push(json!({"field": "bars_changed", "count": if other > 0 { other } else { g.of.len() }}));
            }
            let kind = match g.of[0].kind {
                k if g.of.iter().all(|c| c.kind == k) && (was.is_empty() || is.is_empty()) => k,
                _ => "changed",
            };
            let (mut lo, mut hi) = (g.of[0].lo, g.of[0].hi);
            g.of.iter().for_each(|c| grow(&mut lo, &mut hi, c));
            let order = ["changed", "added", "removed"].iter().position(|k| *k == kind).unwrap_or(3);
            (order, json!({
                "kind": kind, "class": "IfcReinforcingBar", "name": g.name, "storey": g.storey, "host": g.guid, "what": what,
                "bars": g.of.iter().map(|c| told(a, b, c)).collect::<Vec<_>>(), "box": [lo, hi],
            }))
        })
        .collect()
}

fn item<'a>(a: &'a Side, b: &'a Side, c: &Change) -> &'a Item {
    c.new.map(|i| &b.items[i]).or_else(|| c.old.map(|i| &a.items[i])).expect("a change is of an element")
}

/// An opening that a door or a window stands in.
fn hidden(e: &Item) -> bool {
    e.filled_by.is_some()
}

fn told(a: &Side, b: &Side, c: &Change) -> J {
    let e = item(a, b, c);
    let mut out = json!({"kind": c.kind, "guid": e.guid, "class": e.class, "name": e.name, "storey": e.storey});
    if let (Some(x), Some(_)) = (c.old, c.new) {
        if a.items[x].guid != e.guid {
            out["old_guid"] = json!(a.items[x].guid);
        }
    }
    if !c.what.is_empty() {
        out["what"] = J::Array(c.what.clone());
    }
    out
}

fn grow(lo: &mut V3, hi: &mut V3, c: &Change) {
    for k in 0..3 {
        lo[k] = lo[k].min(c.lo[k]);
        hi[k] = hi[k].max(c.hi[k]);
    }
}

/// Which of the elements that an edit changed names it: a storey before its walls, a wall before its doors.
fn rank(class: &str) -> usize {
    const ORDER: &[&[&str]] = &[
        &["IfcProject", "IfcSite", "IfcBuilding", "IfcBuildingStorey"],
        &["IfcWall", "IfcWallStandardCase", "IfcCurtainWall"],
        &["IfcStair", "IfcRamp"],
        &["IfcSlab", "IfcSlabStandardCase"],
        &["IfcRoof"],
        &["IfcColumn", "IfcColumnStandardCase"],
        &["IfcBeam", "IfcBeamStandardCase", "IfcFooting"],
        &["IfcDoor", "IfcDoorStandardCase", "IfcWindow", "IfcWindowStandardCase"],
    ];
    match class {
        "IfcOpeningElement" | "IfcOpeningStandardCase" => ORDER.len() + 1,
        "IfcSpace" => ORDER.len() + 2,
        _ => ORDER.iter().position(|c| c.contains(&class)).unwrap_or(ORDER.len()),
    }
}

impl Item {
    fn place(&self) -> V3 {
        self.world.as_ref().map(|w| w.origin).unwrap_or_default()
    }
}

// ---------------------------------------------------------------- reading a model

impl<'a> Side<'a> {
    fn read(doc: &'a IfcDoc) -> Result<Side<'a>, ApiErr> {
        let (m, schema) = (&doc.model, doc.schema);
        let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
        let bodies: HashMap<EntityId, &super::ifc_built::BodyMesh> = doc.meshes().run.iter().filter_map(|(id, r)| Some((*id, r.as_ref().as_ref().ok()?))).collect();
        let props = doc.props.get_or_init(|| Arc::new(resolved_properties(m).0));
        let quants = doc.quants.get_or_init(|| Arc::new(resolved_quantities(m).0));
        let reader = Reader::new(m, schema, false)?;
        let mut items = Vec::new();
        let mut by_guid = HashMap::new();
        for (id, e) in m.iter() {
            if !schema.is_a(&e.type_name, "IfcProduct") && !schema.is_a(&e.type_name, "IfcProject") || schema.is_a(&e.type_name, "IfcPort") {
                continue;
            }
            // two elements with one number are two elements: the second is known by its body or its name
            let number = guid(m, schema, id).unwrap_or_default();
            let class = doc.class_name(&e.type_name);
            let body = bodies.get(&id).filter(|b| !b.indices.is_empty()).map(|b| geo(b));
            let world = schema.is_a(&e.type_name, "IfcProduct").then(|| ifc::product_world_transform(m, &units, id).ok()).flatten();
            let mut facts = Facts::new();
            if let Ok(slots) = ifc::attribute_slots(schema, &e.type_name) {
                for slot in slots {
                    let v = e.attribute(slot.index).map(plain).unwrap_or(J::Null);
                    // what an attribute refers to is compared as what it is: the type, the place, the body
                    if slot.name != "GlobalId" && !v.is_null() {
                        facts.insert(("attribute", String::new(), slot.name.to_string()), v);
                    }
                }
            }
            for set in props.get(&id).into_iter().flatten() {
                // that an element was changed is told by what has changed of it
                if text(&set.set.name) == super::ifc_strength::STRENGTH_SET {
                    continue;
                }
                for p in &set.set.properties {
                    let v = valued(&p.value);
                    if !v.is_null() {
                        facts.insert(("property", text(&set.set.name), text(&p.name)), v);
                    }
                }
            }
            for set in quants.get(&id).into_iter().flatten() {
                for q in &set.set.quantities {
                    if let Quantity::Simple { name, value, .. } = q {
                        facts.insert(("quantity", text(&set.set.name), text(name)), json!(value));
                    }
                }
            }
            let storey = reader.storey(id).filter(|s| *s != id).and_then(|s| name_of(m, schema, s));
            for (key, x) in [("type", reader.type_of(id).and_then(|t| name_of(m, schema, t))), ("material", reader.material(id)), ("storey", storey.clone())] {
                if let Some(x) = x {
                    facts.insert((key, String::new(), String::new()), json!(x));
                }
            }
            let name = name_of(m, schema, id).filter(|n| !n.trim().is_empty());
            let long = super::ifc_mep::attr(m, schema, id, "LongName").and_then(|v| v.as_text()).map(str::to_string).filter(|n| !n.trim().is_empty() && Some(n) != name.as_ref());
            let name = match (name, long) {
                (Some(n), Some(l)) => Some(format!("{n} {l}")),
                (n, l) => n.or(l),
            };
            by_guid.entry(number.clone()).or_insert(items.len());
            items.push(Item { id, guid: number, class, name, storey, facts, world, body, host: None, part: false, filled_by: None });
        }
        let mut side = Side { m, schema, items, by_guid };
        side.hosts();
        Ok(side)
    }

    /// Who stands in whom.
    fn hosts(&mut self) {
        let related = |id: EntityId, rel: &str, mine: &str, other: &str| -> Option<EntityId> {
            relations_of(self.m, self.schema, id, rel, mine).ok()?.into_iter().find_map(|r| attr_ref(self.m, self.schema, r, other))
        };
        let mut hosts: Vec<(usize, Option<EntityId>, Option<EntityId>, bool)> = Vec::new();
        for (i, e) in self.items.iter().enumerate() {
            let is = |class: &str| is_a(self.m, self.schema, e.id, class);
            if is("IfcFeatureElement") {
                let host = related(e.id, "IfcRelVoidsElement", "RelatedOpeningElement", "RelatingBuildingElement");
                hosts.push((i, host, related(e.id, "IfcRelFillsElement", "RelatingOpeningElement", "RelatedBuildingElement"), false));
            } else if is("IfcElement") {
                let hole = related(e.id, "IfcRelFillsElement", "RelatedBuildingElement", "RelatingOpeningElement");
                let wall = hole.and_then(|h| related(h, "IfcRelVoidsElement", "RelatedOpeningElement", "RelatingBuildingElement"));
                let whole = related(e.id, "IfcRelAggregates", "RelatedObjects", "RelatingObject").filter(|w| is_a(self.m, self.schema, *w, "IfcElement"));
                let under = || related(e.id, "IfcRelCoversBldgElements", "RelatedCoverings", "RelatingBuildingElement");
                hosts.push((i, wall.or(whole).or_else(under), None, wall.is_none() && whole.is_some()));
            }
        }
        for (i, host, filled, part) in hosts {
            let known = |id: Option<EntityId>| id.and_then(|id| guid(self.m, self.schema, id));
            let (host, filled) = (known(host), known(filled));
            self.items[i].host = host;
            self.items[i].filled_by = filled;
            self.items[i].part = part;
        }
    }
}

fn text(t: &Option<Arc<str>>) -> String {
    t.as_deref().unwrap_or("").to_string()
}

/// A value of an attribute as it is read; null for what refers to something else.
fn plain(v: &ifc::Value) -> J {
    match v {
        ifc::Value::Null | ifc::Value::Derived | ifc::Value::Ref(_) => J::Null,
        ifc::Value::Typed { value, .. } => plain(value),
        ifc::Value::List(all) => {
            let list: Vec<J> = all.iter().map(plain).collect();
            if list.is_empty() || list.iter().any(J::is_null) { J::Null } else { J::Array(list) }
        }
        other => IfcDoc::value_json(other),
    }
}

/// The value of a property without its unit: one value, or a list of what it has.
fn valued(v: &PropertyValue) -> J {
    let one = |m: &MeasureValue| IfcDoc::scalar_json(&m.scalar);
    let maybe = |m: &Option<MeasureValue>| m.as_ref().map(one).unwrap_or(J::Null);
    match v {
        PropertyValue::Single { value, .. } => maybe(value),
        PropertyValue::Enumerated { values, .. } | PropertyValue::List { values, .. } => match &values[..] {
            [] => J::Null,
            [only] => one(only),
            all => J::Array(all.iter().map(one).collect()),
        },
        PropertyValue::Bounded { upper, lower, .. } => json!([maybe(lower), maybe(upper)]),
        PropertyValue::Table { defining, defined, .. } => json!([defining.iter().map(one).collect::<Vec<_>>(), defined.iter().map(one).collect::<Vec<_>>()]),
        _ => J::Null,
    }
}

fn geo(b: &super::ifc_built::BodyMesh) -> Geo {
    let points: Vec<V3> = b.positions.chunks_exact(3).map(|p| ifc_edit::apply_pt(&b.world, [p[0] as f64, p[1] as f64, p[2] as f64])).collect();
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in &points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    Geo { points, triangles: b.indices.len() / 3, lo, hi }
}

// ---------------------------------------------------------------- which is which

/// The elements of the old model with those of the new one: by number, then by body, then by class and name.
fn matched(a: &Side, b: &Side, tol: f64) -> Vec<(usize, usize)> {
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let (mut was, mut is) = (vec![false; a.items.len()], vec![false; b.items.len()]);
    fn take(x: usize, y: usize, was: &mut [bool], is: &mut [bool], pairs: &mut Vec<(usize, usize)>) {
        was[x] = true;
        is[y] = true;
        pairs.push((x, y));
    }
    for (x, e) in a.items.iter().enumerate() {
        // the first with its number, in both
        if let Some(&y) = b.by_guid.get(&e.guid).filter(|y| !e.guid.is_empty() && a.by_guid[&e.guid] == x && !is[**y]) {
            take(x, y, &mut was, &mut is, &mut pairs);
        }
    }
    // the same body in the same place under another number: found by the cell of its centre and the ones around it
    let cell = |g: &Geo| g.centre().map(|x| (x / 0.1).floor() as i64);
    let mut places: HashMap<(&str, [i64; 3]), Vec<usize>> = HashMap::new();
    for (y, e) in b.items.iter().enumerate().filter(|(y, _)| !is[*y]) {
        if let Some(g) = &e.body {
            places.entry((&e.class, cell(g))).or_default().push(y);
        }
    }
    for (x, e) in a.items.iter().enumerate() {
        let Some(g) = e.body.as_ref().filter(|_| !was[x]) else { continue };
        let at = cell(g);
        let near = (0..27).flat_map(|n| places.get(&(e.class.as_str(), [at[0] + n % 3 - 1, at[1] + n / 3 % 3 - 1, at[2] + n / 9 - 1])).into_iter().flatten());
        if let Some(&y) = near.filter(|y| !is[**y]).find(|y| b.items[**y].body.as_ref().is_some_and(|h| same_points(g, h, [0.0; 3], tol))) {
            take(x, y, &mut was, &mut is, &mut pairs);
        }
    }
    // a name that only one element of its class is left with, on both sides
    let left = |side: &Side, done: &[bool]| -> HashMap<(String, String), Vec<usize>> {
        let mut out: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (i, e) in side.items.iter().enumerate().filter(|(i, _)| !done[*i]) {
            if let Some(n) = &e.name {
                out.entry((e.class.clone(), n.clone())).or_default().push(i);
            }
        }
        out
    };
    let (old, new) = (left(a, &was), left(b, &is));
    for (key, x) in old {
        if let ([x], Some([y])) = (&x[..], new.get(&key).map(|y| &y[..])) {
            take(*x, *y, &mut was, &mut is, &mut pairs);
        }
    }
    pairs.sort_unstable();
    pairs
}

/// Whether two bodies have their corners in the same places, the first moved by `shift`. The corners may stand in
/// another order in the two files.
fn same_points(a: &Geo, b: &Geo, shift: V3, tol: f64) -> bool {
    if (0..3).any(|k| (a.lo[k] + shift[k] - b.lo[k]).abs() > tol || (a.hi[k] + shift[k] - b.hi[k]).abs() > tol) {
        return false;
    }
    let near = |p: V3, q: V3| (0..3).all(|k| (p[k] - q[k]).abs() <= tol);
    if a.points.len() == b.points.len() && a.points.iter().zip(&b.points).all(|(p, q)| near(add(*p, shift), *q)) {
        return true;
    }
    let size = (tol * 4.0).max(1e-9);
    let cell = |p: V3| p.map(|x| (x / size).floor() as i64);
    let all_in = |p: &[V3], q: &[V3], by: V3| {
        let mut cells: HashMap<[i64; 3], Vec<V3>> = HashMap::new();
        q.iter().for_each(|x| cells.entry(cell(*x)).or_default().push(*x));
        p.iter().all(|x| {
            let x = add(*x, by);
            let c = cell(x);
            (0..27).any(|n| cells.get(&[c[0] + n % 3 - 1, c[1] + n / 3 % 3 - 1, c[2] + n / 9 - 1]).is_some_and(|v| v.iter().any(|y| near(x, *y))))
        })
    };
    all_in(&a.points, &b.points, shift) && all_in(&b.points, &a.points, mul(shift, -1.0))
}

// ---------------------------------------------------------------- what is different in one element

fn changed(a: &Item, b: &Item, tol: f64) -> Option<Change> {
    let motion = motion(a, b, tol);
    let moved = motion.shift.is_some() || motion.turned.is_some();
    let reshaped = !motion.sizes.is_empty() || motion.shape;
    let mut what: Vec<J> = Vec::new();
    if let Some(d) = motion.shift {
        what.push(json!({"field": "moved", "by": d.map(r4), "distance": r4(len3(d))}));
    }
    if let Some(deg) = motion.turned {
        what.push(json!({"field": "turned", "degrees": (deg * 100.0).round() / 100.0}));
    }
    for (axis, old, new) in &motion.sizes {
        what.push(json!({"field": axis, "old": r4(*old), "new": r4(*new)}));
    }
    if motion.shape {
        what.push(json!({"field": "shape"}));
    }
    if a.class != b.class {
        what.push(json!({"field": "class", "old": a.class, "new": b.class}));
    }
    let keys: BTreeSet<_> = a.facts.keys().chain(b.facts.keys()).collect();
    for key in keys {
        let (x, y) = (a.facts.get(key).unwrap_or(&J::Null), b.facts.get(key).unwrap_or(&J::Null));
        if close(x, y) {
            continue;
        }
        let (field, set, name) = key;
        // the numbers of a body follow from the body: told once
        let of_body = *field == "quantity" || *field == "attribute" && matches!(name.as_str(), "Elevation" | "OverallWidth" | "OverallHeight");
        if of_body && (moved || reshaped) && !(b.class == "IfcSpace" && name.contains("Area")) {
            continue;
        }
        let mut one = json!({"field": field, "old": x, "new": y});
        if !set.is_empty() {
            one["set"] = json!(set);
        }
        if !name.is_empty() {
            one["name"] = json!(name);
        }
        what.push(one);
    }
    if what.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for e in [a, b] {
        let (l, h) = e.body.as_ref().map(|g| (g.lo, g.hi)).unwrap_or_else(|| (e.place(), e.place()));
        for k in 0..3 {
            lo[k] = lo[k].min(l[k]);
            hi[k] = hi[k].max(h[k]);
        }
    }
    let ends_only = matches!(&motion.sizes[..], [("length", _, _)]) || motion.sizes.is_empty() && motion.shape;
    let flat = ["IfcSpace", "IfcSlab", "IfcSlabStandardCase", "IfcCovering", "IfcRoof", "IfcFooting", "IfcRailing"].contains(&b.class.as_str());
    let follows = reshaped && !moved && (ends_only || flat) || b.class == "IfcSpace" && (moved || reshaped);
    Some(Change { kind: "changed", old: None, new: None, what, motion, follows, lo, hi })
}

fn r4(x: f64) -> f64 {
    let y = (x * 1e4).round() / 1e4;
    if y == 0.0 { 0.0 } else { y }
}

/// Values that say the same: numbers to a millionth, text without the spaces around it.
fn close(a: &J, b: &J) -> bool {
    match (a, b) {
        (J::Number(x), J::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
            (x - y).abs() <= 1e-6 * x.abs().max(y.abs()).max(1.0)
        }
        (J::String(x), J::String(y)) => x.trim() == y.trim(),
        (J::String(x), J::Null) | (J::Null, J::String(x)) => x.trim().is_empty(),
        (J::Array(x), J::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| close(x, y)),
        _ => a == b,
    }
}

fn motion(a: &Item, b: &Item, tol: f64) -> Motion {
    let mut out = Motion::default();
    let far = |d: V3| len3(d) > tol;
    let (Some(g), Some(h)) = (&a.body, &b.body) else {
        // nothing to see: the place alone, unless a body came or went
        out.shape = a.body.is_some() != b.body.is_some();
        if let (Some(p), Some(q), false) = (&a.world, &b.world, out.shape) {
            out.shift = Some(sub(q.origin, p.origin)).filter(|d| far(*d));
            out.turned = turn(p, q);
        }
        return out;
    };
    let by = sub(h.centre(), g.centre());
    if same_points(g, h, [0.0; 3], tol) {
        return out;
    }
    if same_points(g, h, by, tol) {
        out.shift = Some(by);
        return out;
    }
    // turned as it is: the same corners in the frame of the element
    if let (Some(p), Some(q)) = (&a.world, &b.world) {
        if let Some(deg) = turn(p, q).filter(|_| g.points.len() == h.points.len() && g.triangles == h.triangles) {
            let (back, there) = (ifc_edit::invert(p), q);
            if g.points.iter().zip(&h.points).all(|(x, y)| len3(sub(ifc_edit::apply_pt(there, ifc_edit::apply_pt(&back, *x)), *y)) <= tol * 2.0) {
                out.turned = Some(deg);
                out.shift = Some(by).filter(|d| far(*d));
                return out;
            }
        }
    }
    // along the axes of the element as it was: a side that stayed, a side that went
    let axes: [V3; 3] = a.world.as_ref().map(|w| w.basis.map(|v| mul(v, 1.0 / len3(v).max(1e-12)))).unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let span = |g: &Geo, n: V3| g.points.iter().map(|p| dot(*p, n)).fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x), h.max(x)));
    let spans = axes.map(|n| (span(g, n), span(h, n)));
    let upright = (0..3).max_by(|x, y| axes[*x][2].abs().total_cmp(&axes[*y][2].abs())).unwrap_or(2);
    let level: Vec<usize> = (0..3).filter(|k| *k != upright).collect();
    let size = |k: usize| spans[k].0 .1 - spans[k].0 .0;
    let long = if size(level[0]) >= size(level[1]) { level[0] } else { level[1] };
    let wall = b.class.starts_with("IfcWall");
    let mut shift = [0.0; 3];
    for k in 0..3 {
        let ((l0, h0), (l1, h1)) = spans[k];
        let (dl, dh) = (l1 - l0, h1 - h0);
        if dl.abs() <= tol && dh.abs() <= tol {
            continue;
        }
        if (dh - dl).abs() <= tol {
            shift = add(shift, mul(axes[k], (dl + dh) / 2.0));
            continue;
        }
        let axis = if k == upright {
            if matches!(b.class.as_str(), "IfcSlab" | "IfcSlabStandardCase" | "IfcCovering") { "thickness" } else { "height" }
        } else if k == long {
            "length"
        } else if wall {
            "thickness"
        } else {
            "width"
        };
        out.sizes.push((axis, h0 - l0, h1 - l1));
    }
    out.shift = Some(shift).filter(|d| far(*d));
    out.shape = out.sizes.is_empty() && out.shift.is_none();
    out.sizes.sort_by_key(|s| ["length", "width", "thickness", "height"].iter().position(|n| *n == s.0));
    out
}

/// The turn about the vertical from one frame to the other, degrees; `None` when there is none.
fn turn(p: &ifc::geometry::Transform, q: &ifc::geometry::Transform) -> Option<f64> {
    let (x, y) = (p.basis[0], q.basis[0]);
    let deg = (x[0] * y[1] - x[1] * y[0]).atan2(x[0] * y[0] + x[1] * y[1]).to_degrees();
    (deg.abs() > 0.01).then_some(deg)
}

// ---------------------------------------------------------------- one entry for one edit

/// The change that each change stands under; its own number for one that stands alone.
fn grouped(a: &Side, b: &Side, changes: &mut [Change]) -> Vec<usize> {
    let n = changes.len();
    let mut lead: Vec<usize> = (0..n).collect();
    fn root(lead: &[usize], mut i: usize) -> usize {
        while lead[i] != i {
            i = lead[i];
        }
        i
    }
    // the changes are in the order of rank: the lower number leads
    fn join(lead: &mut [usize], x: usize, y: usize) {
        let (x, y) = (root(lead, x), root(lead, y));
        lead[x.max(y)] = x.min(y);
    }

    // moved by the same way
    let mut ways: HashMap<[i64; 3], usize> = HashMap::new();
    for i in 0..n {
        if let Some(d) = changes[i].motion.shift.filter(|_| changes[i].motion.turned.is_none() && item(a, b, &changes[i]).class != "IfcSpace") {
            let first = *ways.entry(d.map(|x| (x * 1000.0).round() as i64)).or_insert(i);
            join(&mut lead, first, i);
        }
    }

    // what stands in something or is a part of it goes with it
    let at: HashMap<(&str, &str), usize> = changes.iter().enumerate().map(|(i, c)| ((item(a, b, c).guid.as_str(), c.kind), i)).collect();
    for i in 0..n {
        let e = item(a, b, &changes[i]);
        // its door before its wall, for an opening
        for host in [&e.filled_by, &e.host].into_iter().flatten() {
            let found = [changes[i].kind, "changed"].iter().find_map(|k| at.get(&(host.as_str(), *k)).copied());
            let Some(h) = found.filter(|h| *h != i) else { continue };
            let same = changes[h].kind == changes[i].kind && changes[i].kind != "changed";
            if same || hidden(e) || e.part || changes[i].of_body() && changes[h].of_body() && changes[h].motion.turned.is_some() {
                let (x, y) = (root(&lead, h), root(&lead, i));
                lead[y] = x;
                break;
            }
        }
    }

    // added side by side, or removed side by side
    for kind in ["added", "removed"] {
        let all: Vec<usize> = (0..n).filter(|i| changes[*i].kind == kind).collect();
        for (i, j) in touching(changes, &all, TOUCH) {
            join(&mut lead, i, j);
        }
    }

    // the same said of many: a property of a type, a storey with another name
    let mut said: HashMap<String, usize> = HashMap::new();
    for i in 0..n {
        if changes[i].kind == "changed" && !changes[i].of_body() {
            let words = J::Array(changes[i].what.clone()).to_string();
            let first = *said.entry(words).or_insert(i);
            join(&mut lead, first, i);
        }
    }

    // a wall that was cut in two or joined into one is no new wall, and neither is the short piece at a moved one
    for i in 0..n {
        if changes[i].kind != "changed" && root(&lead, i) == i && !lead.iter().enumerate().any(|(j, l)| *l == i && j != i) {
            let e = item(a, b, &changes[i]);
            changes[i].follows = e.class.starts_with("IfcWall") && (0..n).any(|j| changes[j].kind == "changed" && covers(a, b, &changes[j], &changes[i]))
                || e.class.starts_with("IfcWall") && (0..n).any(|j| shifted_by(&changes[j]) + 0.15 >= longest(&changes[i]) && apart(&changes[i], &changes[j]) <= TOUCH);
        }
    }

    // from every edit outwards: what can follow from the nearest one does
    let bodies: Vec<usize> = (0..n).filter(|i| changes[*i].of_body()).collect();
    let mut beside: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, j) in touching(changes, &bodies, NEAR) {
        beside[i].push(j);
        beside[j].push(i);
    }
    let open = |lead: &[usize], i: usize| changes[i].follows && root(lead, i) == i && !lead.iter().enumerate().any(|(j, l)| *l == i && j != i);
    let waits: Vec<bool> = (0..n).map(|i| open(&lead, i)).collect();
    let mut found = vec![false; n];
    let mut todo: VecDeque<usize> = bodies.iter().copied().filter(|i| !waits[*i] && item(a, b, &changes[*i]).class != "IfcSpace").collect();
    todo.iter().for_each(|i| found[*i] = true);
    let spread = |mut todo: VecDeque<usize>, found: &mut Vec<bool>, lead: &mut Vec<usize>| {
        while let Some(i) = todo.pop_front() {
            for j in &beside[i] {
                if waits[*j] && !found[*j] {
                    found[*j] = true;
                    lead[*j] = root(lead, i);
                    todo.push_back(*j);
                }
            }
        }
    };
    spread(std::mem::take(&mut todo), &mut found, &mut lead);
    // nothing but consequences there: the first of them stands for the edit
    for i in bodies {
        if waits[i] && !found[i] {
            found[i] = true;
            spread(VecDeque::from([i]), &mut found, &mut lead);
        }
    }
    (0..n).map(|i| root(&lead, i)).collect()
}

fn shifted_by(c: &Change) -> f64 {
    c.motion.shift.map_or(f64::NEG_INFINITY, len3)
}

fn longest(c: &Change) -> f64 {
    (0..2).map(|k| c.hi[k] - c.lo[k]).fold(0.0, f64::max)
}

/// How far two boxes are from each other.
fn apart(a: &Change, b: &Change) -> f64 {
    len3(std::array::from_fn(|k| (a.lo[k] - b.hi[k]).max(b.lo[k] - a.hi[k]).max(0.0)))
}

/// Whether the wall `piece`, added or removed, lies in the changed wall `whole` as that one is in the other model.
fn covers(a: &Side, b: &Side, whole: &Change, piece: &Change) -> bool {
    let (Some(x), Some(y)) = (whole.old, whole.new) else { return false };
    let other = if piece.kind == "removed" { &b.items[y] } else { &a.items[x] };
    let (Some(g), Some(p)) = (&other.body, &item(a, b, piece).body) else { return false };
    other.class.starts_with("IfcWall") && (0..3).all(|k| p.lo[k] >= g.lo[k] - 0.02 && p.hi[k] <= g.hi[k] + 0.02)
}

/// The pairs of `of` whose boxes are nearer than `within`.
fn touching(changes: &[Change], of: &[usize], within: f64) -> Vec<(usize, usize)> {
    let mut by_x: Vec<usize> = of.to_vec();
    by_x.sort_by(|i, j| changes[*i].lo[0].total_cmp(&changes[*j].lo[0]));
    let mut out = Vec::new();
    let mut live: Vec<usize> = Vec::new();
    for i in by_x {
        live.retain(|j| changes[*j].hi[0] + within >= changes[i].lo[0]);
        out.extend(live.iter().filter(|j| apart(&changes[i], &changes[**j]) <= within).map(|j| (*j, i)));
        live.push(i);
    }
    out
}
