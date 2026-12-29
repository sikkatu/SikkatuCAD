// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `takeoff {storey?, kinds?, waste?, elements?, format?}`: how much of what a model has. Every element is measured as
//! `quick_report` measures one, and the elements that are bought or built alike come together in a row: the same kind,
//! type, material and size. A row has the count and the sums; `totals` has the sums of a kind. Lengths in metres, areas
//! in m², volumes in m³, sizes in metres.
//!
//! - Nothing is left out in silence: an element that cannot be measured is counted (`unmeasured`), and what is no wall,
//!   slab, window and so on is counted by its class.
//! - Nothing is counted twice: the flights of a stair belong to the stair, the parts of a layered wall to the wall, and
//!   the slabs of a roof are the roof. Reinforcing bars are no layer of the slab that they lie in: they are a kind of
//!   their own, and `steel` is their schedule by steel and diameter.
//! - The numbers of a row are the sums of the rounded numbers of its elements, so a table adds up.
//! - What a model measures is what gets built. What has to be bought is more by the waste, `waste` in percent: it stands
//!   beside the measured numbers (`area_with_waste`) and never in their place.
use std::collections::{BTreeMap, HashMap, HashSet};

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Map, Value as J};

use super::ifc_edit::{guid, is_a, relations_of};
use super::ifc_mep::{attr, attr_enum, attr_ref, attr_refs, name_of, name_of_prop, port_info, ports_of, prop_real};
use super::ifc_penetration::{attr_bool_prop, axis_of, bodies, container_of, csv_of, ids_of, len3, size_of, system_type, Body, Size};
use super::ifc_rebar::Steel;
use super::ifc_report::{r3, report, wall_sizes, WallSizes};
use super::ifc_walls::{layers, representation};
use super::*;
use crate::refusal::Refusal;

/// The kinds of rows in the order of a table.
pub(super) const KINDS: &[&str] = &[
    "wall", "slab", "roof", "covering", "window", "door", "column", "beam", "member", "plate", "pile", "footing", "stair", "rebar", "formwork", "fixing", "railing", "pipe",
    "duct", "cable", "run", "fitting", "equipment", "furniture", "other", "space",
];

/// What a row can add up, in the order of a table.
const SUMS: &[&str] = &["length", "area", "area_gross", "area_plan", "perimeter", "volume", "mass"];

/// Whether an element is of steel, and not of concrete with steel in it.
pub(super) fn steel(m: &Model, schema: &Schema, id: EntityId) -> bool {
    let all: Vec<EntityId> = super::ifc_resize::materials_of(m, schema, id).into_iter().flat_map(|(_, top)| super::ifc_concrete::leaves(m, schema, top)).filter_map(|way| way.last().copied()).collect();
    let says = |x: &EntityId| {
        let word = |a| attr(m, schema, *x, a).and_then(|v| v.as_text()).unwrap_or("").to_lowercase();
        let words = [word("Category"), word("Name")];
        !super::ifc_concrete::is_concrete(m, schema, *x) && words.iter().any(|w| ["steel", "сталь", "стальн", "acero", "钢"].iter().any(|s| w.contains(s)))
    };
    !all.is_empty() && all.iter().all(says)
}

/// What a kind is bought by, the numbers that the waste is added to. Whole things are bought by the piece; a room is not
/// bought at all.
fn bought_by(kind: &str) -> &'static [&'static str] {
    match kind {
        "wall" | "slab" | "roof" => &["area", "volume"],
        "covering" => &["area"],
        "column" | "beam" | "member" | "pile" => &["length", "volume", "mass"],
        "plate" => &["volume", "mass"],
        "footing" | "stair" => &["volume"],
        "rebar" => &["length", "mass"],
        "duct" => &["length", "area"],
        "pipe" | "cable" | "run" => &["length"],
        // boards are used many times over
        "space" | "formwork" => &[],
        _ => &["count"],
    }
}

/// The columns of the CSV.
const COLUMNS: &[&str] = &[
    "kind", "class", "name", "type", "material", "thickness", "width", "height", "diameter", "external", "system", "count", "length", "area",
    "area_gross", "area_plan", "perimeter", "volume", "unmeasured", "not_cut", "waste", "count_with_waste", "length_with_waste",
    "area_with_waste", "volume_with_waste",
    // of reinforcing bars; behind the others, so that these keep their places
    "steel", "bar_length", "diameter_across", "step", "step_across", "mass", "differ", "mass_with_waste",
    // of formwork: what it is of
    "of",
    // of windows and doors: the mark that the drawings have
    "mark",
];

/// The kinds by the class of the element, the first that fits.
const BY_CLASS: &[(&str, &str)] = &[
    ("IfcWall", "wall"),
    ("IfcSlab", "slab"),
    ("IfcRoof", "roof"),
    ("IfcCovering", "covering"),
    ("IfcWindow", "window"),
    ("IfcDoor", "door"),
    ("IfcColumn", "column"),
    ("IfcBeam", "beam"),
    ("IfcMember", "member"),
    ("IfcPlate", "plate"),
    ("IfcPile", "pile"),
    ("IfcFooting", "footing"),
    ("IfcStair", "stair"),
    ("IfcStairFlight", "stair"),
    ("IfcRamp", "stair"),
    ("IfcRampFlight", "stair"),
    ("IfcDiscreteAccessory", "fixing"),
    ("IfcFastener", "fixing"),
    ("IfcMechanicalFastener", "fixing"),
    ("IfcRailing", "railing"),
    ("IfcPipeSegment", "pipe"),
    ("IfcDuctSegment", "duct"),
    ("IfcCableSegment", "cable"),
    ("IfcCableCarrierSegment", "cable"),
    ("IfcFlowSegment", "run"),
    ("IfcFlowFitting", "fitting"),
    ("IfcDistributionElement", "equipment"),
    ("IfcFurnishingElement", "furniture"),
    ("IfcSpace", "space"),
];

/// One element with what tells its row and what the row adds up.
struct Item {
    kind: &'static str,
    /// The fields that elements of one row have in common.
    of: Map<String, J>,
    sums: BTreeMap<&'static str, f64>,
    guid: Option<String>,
    name: Option<String>,
    storey: Option<String>,
    measured: bool,
    not_cut: bool,
    /// How many things the element is: one, or the bars of a row of bars.
    pieces: usize,
    differs: bool,
}

pub(super) struct Reader<'a> {
    pub(super) m: &'a Model,
    pub(super) schema: &'a Schema,
    pub(super) units: ifc::geometry::units::UnitScale,
    walls: WallSizes,
    pub(super) bars: std::cell::RefCell<super::ifc_bar::Bars<'a>>,
}

/// `boards` measures the formwork of the model, when it is asked for.
pub(super) fn op_takeoff(m: &Model, schema: &Schema, v: &J, boards: &dyn Fn(&Reader) -> Result<Vec<super::ifc_formwork::Boards>, ApiErr>) -> Result<J, ApiErr> {
    let kinds: Option<HashSet<&str>> = match v.get("kinds") {
        None | Some(J::Null) => None,
        Some(J::Array(list)) => Some(list.iter().filter_map(|k| k.as_str()).collect()),
        Some(J::String(one)) => Some(HashSet::from([one.as_str()])),
        Some(_) => return Err(Refusal::bad("param_bad_value", "\"kinds\" is a list of kinds").param("kinds").into()),
    };
    if let Some(unknown) = kinds.iter().flatten().find(|k| !KINDS.contains(k)) {
        return Err(Refusal::bad("param_bad_value", format!("\"kinds\": {unknown} is none of {}", KINDS.join(", "))).param("kinds").into());
    }
    let waste = wastes(v)?;
    let storey = match v.get("storey").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
        None => None,
        Some(want) => {
            let named = |s: &EntityId| guid(m, schema, *s).as_deref() == Some(want) || name_of(m, schema, *s).as_deref() == Some(want);
            let found = m.ids_of_type("IFCBUILDINGSTOREY").iter().copied().find(named);
            Some(found.ok_or_else(|| ApiErr::from(Refusal::bad("param_bad_value", format!("\"storey\": the model has no storey {want}")).param("storey")))?)
        }
    };
    let wanted = |kind: &str| kinds.as_ref().is_none_or(|k| k.contains(kind));
    let r = Reader::new(m, schema, wanted("wall") || wanted("rebar"))?;

    let mut items: Vec<Item> = Vec::new();
    let mut steel = Steel::default();
    for class in ["IfcElement", "IfcSpace"] {
        for id in ids_of(m, schema, class) {
            let Some(kind) = r.kind(id) else { continue };
            if !wanted(kind) {
                continue;
            }
            let at = r.storey(id);
            if storey.is_some() && at != storey {
                continue;
            }
            if kind == "rebar" {
                let bars = r.rebar(id);
                steel.add(&bars, r.host(id));
            }
            items.push(r.item(id, kind, at));
        }
    }

    let elements_measured = items.len();
    if wanted("formwork") {
        for b in boards(&r)? {
            let Some(id) = b.id.filter(|_| b.area() > 0.0005) else { continue };
            let at = r.storey(id);
            if storey.is_some() && at != storey {
                continue;
            }
            let of = Map::from_iter([("of".to_string(), json!(b.kind))]);
            items.push(Item { kind: "formwork", of, sums: BTreeMap::from([("area", b.area())]), guid: guid(m, schema, id), name: name_of(m, schema, id), storey: at.and_then(|s| name_of(m, schema, s)), measured: true, not_cut: false, pieces: 1, differs: false });
        }
    }

    // the rows, each under its key: the kind in the order of a table, then what its elements have in common
    let mut rows: BTreeMap<(usize, String), (Vec<usize>, BTreeMap<&'static str, f64>)> = BTreeMap::new();
    for (i, item) in items.iter().enumerate() {
        let place = KINDS.iter().position(|k| *k == item.kind).unwrap_or(KINDS.len());
        let row = rows.entry((place, sort_key(&item.of))).or_default();
        row.0.push(i);
        add(&mut row.1, &item.sums);
    }
    let mut list: Vec<J> = Vec::new();
    let mut elements: Vec<J> = Vec::new();
    let mut totals: Map<String, J> = Map::new();
    for (members, sums) in rows.values() {
        let first = &items[members[0]];
        let missing = members.iter().filter(|i| !items[**i].measured).count();
        let not_cut = members.iter().filter(|i| items[**i].not_cut).count();
        let differ = members.iter().filter(|i| items[**i].differs).count();
        let pieces: usize = members.iter().map(|i| items[*i].pieces).sum();
        let mut row = json!({"kind": first.kind});
        for (k, x) in &first.of {
            row[k.as_str()] = x.clone();
        }
        row["count"] = json!(pieces);
        put(&mut row, sums);
        for (key, n) in [("unmeasured", missing), ("not_cut", not_cut), ("differ", differ)] {
            if n > 0 {
                row[key] = json!(n);
            }
        }
        let total = totals.entry(first.kind).or_insert_with(|| json!({"count": 0}));
        if let Some(percent) = waste.get(first.kind).filter(|_| !bought_by(first.kind).is_empty()) {
            for of in [&mut row, total] {
                of["waste"] = json!(percent);
            }
            for key in bought_by(first.kind) {
                let Some(net) = row[*key].as_f64() else { continue };
                let more = with_waste(net, *percent, *key == "count");
                let name = format!("{key}_with_waste");
                let sum = total[&name].as_f64().unwrap_or(0.0) + more;
                let number = |x: f64| if *key == "count" { json!(x as u64) } else { json!(r3(x)) };
                row[&name] = number(more);
                total[&name] = number(sum);
            }
        }
        for i in members {
            let e = &items[*i];
            let mut one = json!({"row": list.len(), "guid": e.guid, "name": e.name, "storey": e.storey});
            put(&mut one, &e.sums);
            elements.push(one);
        }
        total["count"] = json!(total["count"].as_u64().unwrap_or(0) + pieces as u64);
        for (k, x) in sums {
            total[*k] = json!(r3(total[*k].as_f64().unwrap_or(0.0) + x));
        }
        list.push(row);
    }
    let mut out = json!({"total": list.len(), "count": elements_measured, "totals": totals});
    if !steel.is_empty() {
        out["steel"] = steel.json(&r);
    }
    if let Some(s) = storey {
        out["storey"] = json!(name_of(m, schema, s));
    }
    match v.get("format").and_then(|x| x.as_str()).unwrap_or("json") {
        "json" => {
            out["rows"] = J::Array(list);
            if v.get("elements").and_then(|x| x.as_bool()).unwrap_or(false) {
                out["elements"] = J::Array(elements);
            }
        }
        "csv" => {
            out["format"] = json!("csv");
            out["text"] = json!(csv_of(COLUMNS, &list));
        }
        other => return Err(Refusal::bad("param_bad_value", format!("\"format\" is json or csv, not {other}")).param("format").into()),
    }
    Ok(out)
}

/// The waste of each kind in percent: one number for all of them, or a number for each that has one.
fn wastes(v: &J) -> Result<BTreeMap<&'static str, f64>, ApiErr> {
    let bad = |what: String| ApiErr::from(Refusal::bad("param_bad_value", format!("\"waste\": {what}")).param("waste"));
    let percent = |x: &J| x.as_f64().filter(|p| (0.0..=100.0).contains(p)).ok_or_else(|| bad(format!("{x} is not a percent from 0 to 100")));
    let mut out = BTreeMap::new();
    match v.get("waste") {
        None | Some(J::Null) => {}
        Some(J::Object(each)) => {
            for (kind, x) in each {
                let known = KINDS.iter().find(|k| *k == kind).ok_or_else(|| bad(format!("{kind} is none of {}", KINDS.join(", "))))?;
                out.insert(*known, percent(x)?);
            }
        }
        Some(x) => {
            let all = percent(x)?;
            out.extend(KINDS.iter().map(|k| (*k, all)));
        }
    }
    Ok(out)
}

/// A number with its waste; pieces are bought whole.
fn with_waste(net: f64, percent: f64, whole: bool) -> f64 {
    let x = net * (100.0 + percent) / 100.0;
    // 100 pieces and 7 % are 107 and not 108, whatever the last binary digit says
    if whole { ((x * 1e6).round() / 1e6).ceil() } else { r3(x) }
}

fn add(to: &mut BTreeMap<&'static str, f64>, what: &BTreeMap<&'static str, f64>) {
    for (k, x) in what {
        *to.entry(k).or_insert(0.0) += x;
    }
}

fn put(to: &mut J, sums: &BTreeMap<&'static str, f64>) {
    for k in SUMS {
        if let Some(x) = sums.get(k) {
            to[*k] = json!(r3(*x));
        }
    }
}

/// Text with every number in it as long as the longest, so that room 2 comes before room 10.
pub(crate) fn natural(text: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    for c in text.chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            out.push_str(&format!("{digits:0>12}"));
            digits.clear();
        }
        out.push(c);
    }
    out
}

/// Rows of a kind by type, material and size; numbers in the order of their values.
fn sort_key(of: &Map<String, J>) -> String {
    let field = |k: &str| match &of.get(k) {
        Some(J::Number(n)) => format!("{:012.4}", n.as_f64().unwrap_or(0.0)),
        Some(J::String(s)) => natural(s),
        Some(x) => x.to_string(),
        None => String::new(),
    };
    ["name", "guid", "of", "steel", "mark", "class", "type", "material", "thickness", "diameter", "bar_length", "diameter_across", "step", "step_across", "width", "height", "external", "system"].map(field).join("\u{1}")
}

impl<'a> Reader<'a> {
    /// `walls`: walls are to be measured as well.
    pub(super) fn new(m: &'a Model, schema: &'a Schema, walls: bool) -> Result<Reader<'a>, ApiErr> {
        let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
        let bars = std::cell::RefCell::new(super::ifc_bar::Bars::new(m, schema, &units));
        Ok(Reader { m, schema, units, walls: if walls { wall_sizes(m, schema) } else { WallSizes::new() }, bars })
    }

    /// The kind that an element on the screen belongs to: a part that the bill counts with another element is of its kind.
    pub(super) fn shown_as(&self, id: EntityId) -> &'static str {
        let mut at = Some(id);
        for _ in 0..16 {
            let Some(here) = at else { break };
            if let Some(kind) = self.kind(here) {
                return kind;
            }
            at = self.whole(here);
        }
        "other"
    }

    /// A size of an element as the bill has it.
    pub(super) fn measured(&self, id: EntityId, what: &str) -> Option<f64> {
        let item = self.item(id, self.kind(id)?, None);
        item.sums.get(what).copied().or_else(|| item.of.get(what)?.as_f64()).filter(|x| *x > 0.0)
    }
}

/// What an element is a part of.
pub(super) fn whole_of(m: &Model, schema: &Schema, id: EntityId) -> Option<EntityId> {
    relations_of(m, schema, id, "IfcRelAggregates", "RelatedObjects").unwrap_or_default().into_iter().find_map(|r| attr_ref(m, schema, r, "RelatingObject"))
}

impl Reader<'_> {
    /// The kind of the row that an element goes to; `None` for what is part of another element or no thing at all.
    pub(super) fn kind(&self, id: EntityId) -> Option<&'static str> {
        let is = |id: EntityId, class: &str| is_a(self.m, self.schema, id, class);
        // bars lie in a slab, they are no layer of it
        if is(id, "IfcReinforcingElement") {
            return Some("rebar");
        }
        if is(id, "IfcFeatureElement") || is(id, "IfcVirtualElement") {
            return None;
        }
        let whole = self.whole(id);
        if let Some(w) = whole {
            if ["IfcStair", "IfcRamp"].iter().any(|c| is(w, c)) {
                return None;
            }
            // the layers of a wall or a slab as elements of their own
            let layered = ["IfcWall", "IfcSlab", "IfcRoof"].iter().any(|c| is(w, c));
            if layered && (is(id, "IfcBuildingElementPart") || self.has_body(w)) {
                return None;
            }
        }
        // a roof of slabs, an assembly, a curtain wall: without a body of its own it is its parts
        if !self.has_body(id) && self.parts(id).into_iter().any(|p| self.kind(p).is_some_and(|k| k != "rebar")) {
            return None;
        }
        let kind = BY_CLASS.iter().find(|(class, _)| self.schema.entity(class).is_some() && is(id, class)).map_or("other", |(_, k)| k);
        match kind {
            "slab" if whole.is_some_and(|w| is(w, "IfcRoof")) || attr_enum(self.m, self.schema, id, "PredefinedType").as_deref() == Some("ROOF") => Some("roof"),
            // IFC2x3 has one class for the segments of every run: the class of the type tells which
            "run" => Some(match self.type_of(id).map(|t| self.class(t)).as_deref() {
                Some("IfcPipeSegmentType") => "pipe",
                Some("IfcDuctSegmentType") => "duct",
                Some("IfcCableSegmentType" | "IfcCableCarrierSegmentType") => "cable",
                _ => "run",
            }),
            k => Some(k),
        }
    }

    fn class(&self, id: EntityId) -> String {
        self.m.get(id).and_then(|e| self.schema.entity(&e.type_name)).map(|d| d.name.clone()).unwrap_or_default()
    }

    fn related(&self, id: EntityId, rel: &str, mine: &str, other: &str) -> Option<EntityId> {
        relations_of(self.m, self.schema, id, rel, mine).unwrap_or_default().into_iter().find_map(|r| attr_ref(self.m, self.schema, r, other))
    }

    /// What an element is a part of.
    pub(super) fn whole(&self, id: EntityId) -> Option<EntityId> {
        whole_of(self.m, self.schema, id)
    }

    fn parts(&self, id: EntityId) -> Vec<EntityId> {
        let rels = relations_of(self.m, self.schema, id, "IfcRelAggregates", "RelatingObject").unwrap_or_default();
        rels.into_iter().flat_map(|r| attr_refs(self.m, self.schema, r, "RelatedObjects")).collect()
    }

    fn has_body(&self, id: EntityId) -> bool {
        attr_ref(self.m, self.schema, id, "Representation").is_some()
    }

    pub(super) fn type_of(&self, id: EntityId) -> Option<EntityId> {
        self.related(id, "IfcRelDefinesByType", "RelatedObjects", "RelatingType")
    }

    /// The storey that an element stands on; a part stands where the whole does.
    pub(super) fn storey(&self, id: EntityId) -> Option<EntityId> {
        let mut at = Some(id);
        for _ in 0..16 {
            let here = at?;
            if is_a(self.m, self.schema, here, "IfcBuildingStorey") {
                return Some(here);
            }
            at = container_of(self.m, self.schema, here).or_else(|| self.whole(here));
        }
        None
    }

    /// The materials in words: the layers with their thickness, or the names.
    pub(super) fn material(&self, id: EntityId) -> Option<String> {
        [Some(id), self.type_of(id)].into_iter().flatten().find_map(|e| {
            if let Some(list) = layers(self.m, self.schema, e) {
                let mm = |t: f64| (t * 10000.0).round() / 10.0;
                if let [only] = &list[..] {
                    return Some(only.material.trim().to_string()).filter(|n| !n.is_empty());
                }
                return Some(list.iter().map(|l| format!("{} {}", l.material, mm(l.thickness)).trim().to_string()).collect::<Vec<_>>().join(" + "));
            }
            let mut names: Vec<String> = Vec::new();
            for rel in relations_of(self.m, self.schema, e, "IfcRelAssociatesMaterial", "RelatedObjects").unwrap_or_default() {
                if let Some(x) = attr_ref(self.m, self.schema, rel, "RelatingMaterial") {
                    self.material_names(x, &mut names, 0);
                }
            }
            names.dedup();
            (!names.is_empty()).then(|| names.join(" + "))
        })
    }

    fn material_names(&self, id: EntityId, out: &mut Vec<String>, depth: usize) {
        if is_a(self.m, self.schema, id, "IfcMaterial") {
            out.extend(name_of_prop(self.m, self.schema, id).filter(|n| !n.trim().is_empty()));
            return;
        }
        if depth > 4 {
            return;
        }
        for one in ["ForProfileSet", "ForLayerSet", "Material"] {
            if let Some(x) = attr_ref(self.m, self.schema, id, one) {
                self.material_names(x, out, depth + 1);
            }
        }
        for many in ["MaterialProfiles", "MaterialConstituents", "Materials", "MaterialLayers"] {
            for x in attr_refs(self.m, self.schema, id, many) {
                self.material_names(x, out, depth + 1);
            }
        }
    }

    /// A length attribute of the element in metres.
    fn length(&self, id: EntityId, name: &str) -> Option<f64> {
        attr(self.m, self.schema, id, name).and_then(|v| v.unwrap_typed().as_f64()).map(|x| x * self.units.length_to_metres).filter(|x| *x > 0.0)
    }

    fn external(&self, id: EntityId, set: &str) -> Option<bool> {
        [Some(id), self.type_of(id)].into_iter().flatten().find_map(|e| attr_bool_prop(self.m, self.schema, e, set, "IsExternal"))
    }

    fn item(&self, id: EntityId, kind: &'static str, storey: Option<EntityId>) -> Item {
        let (m, schema) = (self.m, self.schema);
        let mut of = Map::new();
        let mut sums: BTreeMap<&'static str, f64> = BTreeMap::new();
        let (mut measured, mut not_cut) = (true, false);
        let named = |x: EntityId| name_of(m, schema, x).filter(|n| !n.trim().is_empty());
        let mut name = named(id);
        let (mut pieces, mut differs) = (1, false);
        if !matches!(kind, "space") {
            let own = attr(m, schema, id, "ObjectType").and_then(|v| v.as_text()).map(str::to_string).filter(|n| !n.trim().is_empty());
            if let Some(t) = self.type_of(id).and_then(named).or(own).map(|t| untagged(&t)) {
                of.insert("type".into(), json!(t));
            }
            // they are ordered by the marks that the drawings have
            if let Some(t) = matches!(kind, "window" | "door").then(|| super::ifc_drawings::said_mark(m, schema, id)).flatten() {
                of.insert("mark".into(), json!(t));
            }
            if let Some(x) = self.material(id).filter(|_| kind != "rebar") {
                of.insert("material".into(), json!(x));
            }
        }
        // a size is one of a row: whole millimetres
        let mm = |x: f64| json!(r3(x));
        match kind {
            "wall" | "slab" | "roof" | "covering" | "space" => match report(m, schema, id, Some(&self.walls)) {
                Ok((q, body)) => {
                    measured = body.is_some();
                    not_cut = q["not_cut"].as_bool().unwrap_or(false);
                    for k in SUMS {
                        if let Some(x) = q[*k].as_f64() {
                            sums.insert(k, x);
                        }
                    }
                    if let Some(x) = q["area_net"].as_f64() {
                        sums.insert("area", x);
                    }
                    if kind != "space" && !sums.contains_key("area_gross") {
                        sums.extend(sums.get("area").copied().map(|a| ("area_gross", a)));
                    }
                    if let (false, Some(t)) = (kind == "space", q["thickness"].as_f64()) {
                        of.insert("thickness".into(), json!(t));
                    }
                    if kind == "roof" && !sums.contains_key("area_plan") {
                        sums.extend(sums.get("area").copied().map(|a| ("area_plan", a)));
                    }
                }
                Err(_) => measured = false,
            },
            "window" | "door" => {
                let size = (self.length(id, "OverallWidth"), self.length(id, "OverallHeight"));
                let (w, h) = match size {
                    (Some(w), Some(h)) => (w, h),
                    // without its own numbers: the box of its body, across and up
                    _ => match bodies(m, &[id], false).first() {
                        Some(b) => ((0..3).filter(|k| b.axis(*k)[2].abs() < 0.5).map(|k| b.extent(k)).fold(0.0, f64::max), b.hi[2] - b.lo[2]),
                        None => (0.0, 0.0),
                    },
                };
                measured = w > 0.0 && h > 0.0;
                if measured {
                    of.insert("width".into(), mm(w));
                    of.insert("height".into(), mm(h));
                    sums.insert("area", r3(w * h));
                }
            }
            "column" | "beam" | "member" | "pile" => {
                let (volume, body) = self.volume(id);
                measured = body.is_some();
                sums.extend(volume.map(|v| ("volume", v)));
                self.weigh(id, volume, body.as_ref(), &mut sums);
                if let Some((length, size)) = body.as_ref().map(|b| {
                    // a rafter cut out of a board is swept across its length: its box tells which way it runs
                    let along = self.straight(id).filter(|(l, s)| matches!(s, Size::Round(_)) || matches!(s, Size::Rect(x, y) if *l >= x.max(*y)));
                    along.unwrap_or_else(|| bar_of(&b.tris))
                }) {
                    sums.insert("length", r3(length));
                    of.extend(section_of(size, false));
                }
            }
            "rebar" => {
                let bars = self.rebar(id);
                measured = !bars.bars.is_empty();
                differs = bars.differs;
                pieces = bars.bars.iter().map(|b| b.count).sum::<usize>().max(1);
                if measured {
                    sums.insert("length", r3(bars.bars.iter().map(|b| b.length).sum()));
                    sums.insert("mass", r3(bars.bars.iter().map(|b| b.mass()).sum()));
                }
                of.extend(bars.steel.map(|s| ("steel".to_string(), json!(s))));
                // whole tenths of a millimetre: bars are 5.5 mm too
                let fine = |x: f64| json!((x * 1e4).round() / 1e4);
                for (key, x) in [("diameter", bars.bars.first().map(|b| b.diameter)), ("diameter_across", bars.bars.get(1).map(|b| b.diameter).filter(|_| bars.steps.is_some())), ("bar_length", bars.each)] {
                    of.extend(x.map(|x| (key.to_string(), if key == "bar_length" { mm(x) } else { fine(x) })));
                }
                if let Some((along, across)) = bars.steps {
                    of.insert("step".into(), mm(along));
                    of.insert("step_across".into(), mm(across));
                }
                let class = self.class(id);
                if class != "IfcReinforcingBar" {
                    of.insert("class".into(), json!(class));
                }
            }
            "plate" | "footing" | "stair" => {
                let own = self.volume(id);
                measured = own.1.is_some();
                let mut volume = own.0;
                if kind == "stair" {
                    for part in self.parts(id) {
                        let (v, b) = self.volume(part);
                        measured |= b.is_some();
                        volume = v.map(|v| v + volume.unwrap_or(0.0)).or(volume);
                    }
                }
                sums.extend(volume.map(|v| ("volume", r3(v))));
                if kind == "plate" {
                    self.weigh(id, volume, own.1.as_ref(), &mut sums);
                }
            }
            // what is cast into concrete or holds parts together: by the piece, and by its mass where it says how it is made
            "fixing" => {
                of.insert("class".into(), json!(self.class(id)));
                sums.extend(super::ifc_mep::prop_real(m, schema, id, super::ifc_embed::EMBED_SET, "Mass").map(|x| ("mass", r3(x))));
            }
            "pipe" | "duct" | "cable" | "run" => {
                let found = self.run(id);
                measured = found.is_some();
                if let Some((length, size)) = found {
                    sums.insert("length", r3(length));
                    if kind == "duct" {
                        // ducts are bought by the area of their sheet: around the section, along the length
                        let around = match size {
                            Size::Round(d) => std::f64::consts::PI * d,
                            Size::Rect(w, h) => 2.0 * (w + h),
                        };
                        sums.insert("area", r3(around * length));
                    }
                    of.extend(section_of(size, true));
                }
                of.extend(system_type(m, schema, id).map(|s| ("system".to_string(), json!(s))));
            }
            "fitting" => {
                let widest = ports_of(m, schema, id).into_iter().filter_map(|p| port_info(m, schema, &self.units, p).diameter).fold(0.0, f64::max);
                if widest > 0.0 {
                    of.insert("diameter".into(), mm(widest));
                }
                of.insert("class".into(), json!(self.class(id)));
                of.extend(system_type(m, schema, id).map(|s| ("system".to_string(), json!(s))));
            }
            _ => {
                of.insert("class".into(), json!(self.class(id)));
            }
        }
        match kind {
            "wall" => of.extend(self.external(id, "Pset_WallCommon").map(|x| ("external".to_string(), json!(x)))),
            "window" => of.extend(self.external(id, "Pset_WindowCommon").map(|x| ("external".to_string(), json!(x)))),
            "door" => of.extend(self.external(id, "Pset_DoorCommon").map(|x| ("external".to_string(), json!(x)))),
            // every room is a row of its own, by its number and its name
            "space" => {
                let long = attr(m, schema, id, "LongName").and_then(|v| v.as_text()).map(str::to_string).filter(|n| !n.trim().is_empty() && Some(n) != name.as_ref());
                name = match (name, long) {
                    (Some(n), Some(l)) => Some(format!("{n} {l}")),
                    (n, l) => l.or(n),
                };
                of.extend(name.clone().map(|n| ("name".to_string(), json!(n))));
                of.extend(guid(m, schema, id).map(|g| ("guid".to_string(), json!(g))));
            }
            _ => {}
        }
        Item { kind, of, sums, guid: guid(m, schema, id), name, storey: storey.and_then(|s| name_of(m, schema, s)), measured, not_cut, pieces, differs }
    }

    /// Steel is bought by its mass. A thin section has a few cubic decimetres: its volume is not rounded before it is added up.
    fn weigh(&self, id: EntityId, volume: Option<f64>, body: Option<&Body>, sums: &mut BTreeMap<&'static str, f64>) {
        let (Some(v), Some(b)) = (volume, body) else { return };
        if !steel(self.m, self.schema, id) {
            return;
        }
        // that of the body, when nothing was cut out of it
        let fine = super::ifc_resize::volume_of(&b.tris).abs();
        let v = if (fine - v).abs() < 0.0011 { fine } else { v };
        sums.insert("volume", (v * 1e6).round() / 1e6);
        sums.insert("mass", r3(v * super::ifc_rebar::STEEL));
    }

    /// The volume of an element with its openings cut out, and its body.
    pub(super) fn volume(&self, id: EntityId) -> (Option<f64>, Option<Body>) {
        match report(self.m, self.schema, id, Some(&self.walls)) {
            Ok((q, body)) => (q["volume"].as_f64(), body),
            Err(_) => (None, None),
        }
    }

    /// The length and the section of a segment of a run. One of SikkatuCAD has both in its ports and its own set; for one
    /// of another program they are in its body.
    pub(super) fn run(&self, id: EntityId) -> Option<(f64, Size)> {
        let between = axis_of(self.m, self.schema, &self.units, id, None).map(|(a, b)| len3(minus(b, a)));
        let own = size_of(self.m, self.schema, &self.units, id, None, [1.0, 0.0, 0.0]).or_else(|| self.nominal(id));
        if let (Some(l), Some(s)) = (between, own) {
            return Some((l, s));
        }
        let (l, s) = self.straight(id).or_else(|| {
            let body = bodies(self.m, &[id], true).into_iter().next()?;
            let bar = bar_of(&body.tris);
            Some(if matches!(bar.1, Size::Round(_)) { bar } else { tube_of(&body.tris).unwrap_or(bar) })
        })?;
        // a short duct is wider than it is long, and some programs sweep a duct across: its ports tell which way it runs,
        // or the length it was given, when that is one of its sides; else the side that has no equal, else the longest
        let (l, s) = match s {
            Size::Round(_) => (l, s),
            Size::Rect(x, y) => {
                let sides = [l, x, y];
                let near = |d: f64| (0..3).find(|k| (sides[*k] - d).abs() <= 0.01 * d + 1e-4);
                let same = |a: f64, b: f64| (a - b).abs() < 1e-3;
                let odd = || (0..3).find(|k| same(sides[(k + 1) % 3], sides[(k + 2) % 3]));
                let longest = || (0..3).max_by(|a, b| sides[*a].total_cmp(&sides[*b])).unwrap_or(0);
                let k = between.and_then(near).or_else(|| self.stated_length(id).and_then(near)).or_else(odd).unwrap_or_else(longest);
                (sides[k], Size::Rect(sides[(k + 1) % 3], sides[(k + 2) % 3]))
            }
        };
        Some((l, own.unwrap_or(s)))
    }

    /// The length that the program which made a segment wrote into its properties or its quantities.
    fn stated_length(&self, id: EntityId) -> Option<f64> {
        let rels = relations_of(self.m, self.schema, id, "IfcRelDefinesByProperties", "RelatedObjects").unwrap_or_default();
        let sets = rels.into_iter().filter_map(|r| attr_ref(self.m, self.schema, r, "RelatingPropertyDefinition"));
        sets.flat_map(|set| [("HasProperties", "NominalValue"), ("Quantities", "LengthValue")].map(|(list, value)| (set, list, value))).find_map(|(set, list, value)| {
            let one = attr_refs(self.m, self.schema, set, list).into_iter().find(|p| name_of_prop(self.m, self.schema, *p).as_deref() == Some("Length"))?;
            self.length(one, value)
        })
    }

    /// The nominal size in the standard sets of a segment or its type.
    fn nominal(&self, id: EntityId) -> Option<Size> {
        let k = self.units.length_to_metres;
        [Some(id), self.type_of(id)].into_iter().flatten().find_map(|e| {
            let real = |set: &str, name: &str| prop_real(self.m, self.schema, e, set, name).filter(|x| *x > 0.0).map(|x| x * k);
            let duct = real("Pset_DuctSegmentTypeCommon", "NominalDiameterOrWidth");
            match (duct, real("Pset_DuctSegmentTypeCommon", "NominalHeight")) {
                (Some(w), Some(h)) => Some(Size::Rect(w, h)),
                (Some(d), None) => Some(Size::Round(d)),
                _ => real("Pset_PipeSegmentTypeCommon", "NominalDiameter").map(Size::Round),
            }
        })
    }

    /// The length and the section of a body that is a circle or a rectangle swept along it.
    fn straight(&self, id: EntityId) -> Option<(f64, Size)> {
        let k = self.units.length_to_metres;
        let real = |id: EntityId, name: &str| attr(self.m, self.schema, id, name).and_then(|v| v.unwrap_typed().as_f64()).map(|x| x * k);
        let solid = self.swept(id)?;
        let (profile, depth) = (attr_ref(self.m, self.schema, solid, "SweptArea")?, real(solid, "Depth")?);
        if let Some(r) = real(profile, "Radius") {
            return Some((depth, Size::Round(2.0 * r)));
        }
        let rectangle = is_a(self.m, self.schema, profile, "IfcRectangleProfileDef");
        rectangle.then(|| Some((depth, Size::Rect(real(profile, "XDim")?, real(profile, "YDim")?))))?
    }

    /// The one extruded solid that the body of an element is.
    fn swept(&self, id: EntityId) -> Option<EntityId> {
        let rep = representation(self.m, self.schema, id, "Body")?;
        let mut items = attr_refs(self.m, self.schema, rep, "Items");
        for _ in 0..8 {
            let [one] = items[..] else { return None };
            let is = |class: &str| is_a(self.m, self.schema, one, class);
            if is("IfcExtrudedAreaSolid") {
                return Some(one);
            } else if is("IfcMappedItem") {
                let map = attr_ref(self.m, self.schema, one, "MappingSource")?;
                items = attr_refs(self.m, self.schema, attr_ref(self.m, self.schema, map, "MappedRepresentation")?, "Items");
            } else {
                return None;
            }
        }
        None
    }
}

/// Revit ends the name of a type with the number of the element ("Standard:744729"): that is no type of its own.
fn untagged(name: &str) -> String {
    match name.rsplit_once(':') {
        Some((head, tag)) if tag.len() >= 4 && !head.is_empty() && tag.bytes().all(|b| b.is_ascii_digit()) => head.to_string(),
        _ => name.to_string(),
    }
}

type Tri = [[f64; 3]; 3];

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The direction without its sign, with the numbers that near directions have in common.
fn heading(d: [f64; 3]) -> ([i32; 3], [f64; 3]) {
    let l = len3(d).max(1e-12);
    let mut u = d.map(|x| x / l);
    if u.iter().find(|x| x.abs() > 1e-3).is_some_and(|x| *x < 0.0) {
        u = u.map(|x| -x);
    }
    (u.map(|x| (x * 200.0).round() as i32), u)
}

/// The directions weighed by what comes with them, the heaviest one.
fn heaviest(all: impl Iterator<Item = ([f64; 3], f64)>) -> Option<[f64; 3]> {
    let mut sum: BTreeMap<[i32; 3], ([f64; 3], f64)> = BTreeMap::new();
    for (d, weight) in all {
        let (key, u) = heading(d);
        sum.entry(key).or_insert((u, 0.0)).1 += weight;
    }
    sum.into_values().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(u, _)| u)
}

/// The corners of a body to a tenth of a millimetre, so that the triangles of a surface find each other.
fn corner(p: [f64; 3]) -> [i64; 3] {
    p.map(|x| (x * 1e4).round() as i64)
}

fn facing(t: &Tri) -> [f64; 3] {
    cross(minus(t[1], t[0]), minus(t[2], t[0]))
}

/// How far the corners reach along a direction.
fn reach(tris: &[Tri], along: [f64; 3]) -> (f64, f64) {
    tris.iter().flatten().map(|p| dot(*p, along)).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)))
}

/// The length of a bent pipe or duct and its diameter: a tube of the length L and the radius r has the volume πr²L and
/// the surface 2πrL + 2πr², whichever way it bends. `None` for a body that is open or no tube.
pub(super) fn tube_of(tris: &[Tri]) -> Option<(f64, Size)> {
    use std::f64::consts::PI;
    let origin = tris.first()?[0];
    let (mut volume, mut surface) = (0.0, 0.0);
    let mut ways: HashSet<[i32; 3]> = HashSet::new();
    let mut edges: HashMap<([i64; 3], [i64; 3]), i32> = HashMap::new();
    for t in tris {
        let n = facing(t);
        volume += dot(minus(t[0], origin), n) / 6.0;
        surface += len3(n) / 2.0;
        ways.insert(n.map(|x| (x / len3(n).max(1e-12) * 10.0).round() as i32));
        for k in 0..3 {
            let (a, b) = (corner(t[k]), corner(t[(k + 1) % 3]));
            if a != b {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += if a < b { 1 } else { -1 };
            }
        }
    }
    volume = volume.abs();
    // a surface with a gap has no volume to go by; a box has six sides and an I-beam no more ways to face
    if edges.values().any(|n| *n != 0) || ways.len() < 8 || volume <= 0.0 {
        return None;
    }
    // the surface falls and then rises with the radius: a tube longer than it is wide is on the falling side
    let s = |r: f64| 2.0 * volume / r + 2.0 * PI * r * r;
    let (mut lo, mut hi) = (1e-6, (volume / (2.0 * PI)).cbrt());
    if s(hi) > surface {
        return None;
    }
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if s(mid) > surface {
            lo = mid
        } else {
            hi = mid
        }
    }
    // the circle is drawn with corners: its ends have them at the full radius, and their area is that of the section
    let mut faces: BTreeMap<([i32; 3], i64), ([f64; 3], f64, f64)> = BTreeMap::new();
    for t in tris {
        let (key, u) = heading(facing(t));
        let at = dot(t[0], u);
        faces.entry((key, (at * 200.0).round() as i64)).or_insert((u, at, 0.0)).2 += len3(facing(t)) / 2.0;
    }
    let end = faces.values().filter(|(_, _, area)| (0.8..1.1).contains(&(area / (PI * lo * lo)))).find_map(|(u, at, _)| {
        // with the slivers whose own direction is a little off
        let flat = |t: &&Tri| t.iter().all(|p| (dot(*p, *u) - at).abs() < 0.02 * lo);
        let area: f64 = tris.iter().filter(flat).map(|t| dot(facing(t), *u).abs() / 2.0).sum();
        let points: Vec<[f64; 3]> = tris.iter().filter(flat).flatten().copied().take(1000).collect();
        let d = points.iter().flat_map(|a| points.iter().map(move |b| len3(minus(*a, *b)))).fold(0.0, f64::max);
        ((0.9..1.1).contains(&(area / (PI * lo * lo))) && (0.95..1.1).contains(&(d / (2.0 * lo)))).then_some((area, d))
    });
    let (area, d) = end.unwrap_or((PI * lo * lo, 2.0 * lo));
    let l = volume / area;
    // no side of the box is narrower than the tube, and none is longer than the tube with its ends
    let sides = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|u| reach(tris, u)).map(|(a, b)| b - a);
    sides.iter().all(|x| *x >= 1.8 * lo && *x <= (l + d) * 1.05).then_some((l, Size::Round(d)))
}

/// The length and the section of any straight bar: the box that stands along its longest edges and on its widest side.
pub(super) fn bar_of(tris: &[Tri]) -> (f64, Size) {
    let wide = heaviest(tris.iter().map(|t| (facing(t), len3(facing(t)) / 2.0))).unwrap_or([0.0, 0.0, 1.0]);
    // the edges of the widest side; a line across a flat face that only parts its triangles is met twice there
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), ([f64; 3], usize)> = BTreeMap::new();
    for t in tris.iter().filter(|t| heading(facing(t)).0 == heading(wide).0) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry((corner(a).min(corner(b)), corner(a).max(corner(b)))).or_insert((minus(b, a), 0)).1 += 1;
        }
    }
    let along = heaviest(edges.into_values().filter(|(_, n)| *n == 1).map(|(d, _)| (d, len3(d)))).unwrap_or([1.0, 0.0, 0.0]);
    let frame = [along, cross(wide, along), wide];
    let ends = frame.map(|u| reach(tris, u));
    let sizes = ends.map(|(a, b)| b - a);
    // round: seen from the end the two sides are equal and no corner stands out of the circle
    for k in 0..3 {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let (r, mid) = ((sizes[i] + sizes[j]) / 4.0, |x: usize| (ends[x].0 + ends[x].1) / 2.0);
        let out = tris.iter().flatten().map(|p| (dot(*p, frame[i]) - mid(i)).hypot(dot(*p, frame[j]) - mid(j))).fold(0.0, f64::max);
        if r > 0.0 && (sizes[i] - sizes[j]).abs() < 0.1 * r && out < 1.15 * r {
            return (sizes[k], Size::Round(2.0 * out));
        }
    }
    let mut sorted = sizes;
    sorted.sort_by(|a, b| b.total_cmp(a));
    (sorted[0], Size::Rect(sorted[1], sorted[2]))
}

/// The section as the fields of a row, the same whichever way the element lies: a beam by its narrow side and its
/// height (0.2 × 0.4), a duct by its wide side (0.4 × 0.2).
fn section_of(s: Size, wide_first: bool) -> Map<String, J> {
    let list: Vec<(&str, f64)> = match s {
        Size::Round(d) => vec![("diameter", d)],
        Size::Rect(a, b) if wide_first => vec![("width", a.max(b)), ("height", a.min(b))],
        Size::Rect(a, b) => vec![("width", a.min(b)), ("height", a.max(b))],
    };
    list.into_iter().map(|(k, x)| (k.to_string(), json!(r3(x)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tube of the radius `r` round the points of `axis`, drawn with `n` corners, closed at both ends.
    fn tube(axis: &[[f64; 3]], r: f64, n: usize) -> Vec<Tri> {
        let mut rings: Vec<Vec<[f64; 3]>> = Vec::new();
        for i in 0..axis.len() {
            let d = minus(axis[(i + 1).min(axis.len() - 1)], axis[i.saturating_sub(1)]);
            let d = d.map(|x| x / len3(d));
            // the axes of these tests lie in the plane y = 0
            let (u, v) = ([0.0, 1.0, 0.0], cross(d, [0.0, 1.0, 0.0]));
            rings.push((0..n).map(|k| {
                let (s, c) = (std::f64::consts::TAU * k as f64 / n as f64).sin_cos();
                [0, 1, 2].map(|j| axis[i][j] + r * (c * u[j] + s * v[j]))
            }).collect());
        }
        let mut out = Vec::new();
        for w in rings.windows(2) {
            for k in 0..n {
                let l = (k + 1) % n;
                out.push([w[0][k], w[1][l], w[0][l]]);
                out.push([w[0][k], w[1][k], w[1][l]]);
            }
        }
        let (first, last) = (&rings[0], &rings[rings.len() - 1]);
        for k in 1..n - 1 {
            out.push([first[0], first[k], first[k + 1]]);
            out.push([last[0], last[k + 1], last[k]]);
        }
        out
    }

    /// A bar of these sides whose length leans by `angle` in the plane y = 0.
    fn beam(length: f64, width: f64, height: f64, angle: f64) -> Vec<Tri> {
        let (s, c) = angle.sin_cos();
        let p = |x: f64, y: f64, z: f64| [x * c - z * s + 3.0, y + 7.0, x * s + z * c - 2.0];
        let b: Vec<[f64; 3]> = (0..8).map(|i| p(if i & 1 > 0 { length } else { 0.0 }, if i & 2 > 0 { width } else { 0.0 }, if i & 4 > 0 { height } else { 0.0 })).collect();
        [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]].iter().flat_map(|q| [[b[q[0]], b[q[1]], b[q[2]]], [b[q[0]], b[q[2]], b[q[3]]]]).collect()
    }

    fn near(got: (f64, Size), length: f64, sides: &[f64], by: f64) {
        let mine = match got.1 {
            Size::Round(d) => vec![d],
            Size::Rect(a, b) => vec![a.max(b), a.min(b)],
        };
        assert!((got.0 - length).abs() <= by * length, "length {} for {length}", got.0);
        assert_eq!(mine.len(), sides.len(), "{mine:?} for {sides:?}");
        assert!(mine.iter().zip(sides).all(|(a, b)| (a - b).abs() <= by * b), "{mine:?} for {sides:?}");
    }

    #[test]
    fn pieces_are_bought_whole() {
        assert_eq!(with_waste(100.0, 7.0, true), 107.0);
        assert_eq!(with_waste(1.0, 0.5, true), 2.0);
        assert_eq!(with_waste(37.206, 5.0, false), 39.066);
        assert!(KINDS.iter().all(|k| bought_by(k).iter().all(|q| *q == "count" || SUMS.contains(q))));
    }

    #[test]
    fn a_rafter_is_measured_along_itself() {
        near(bar_of(&beam(5.0, 0.08, 0.16, 0.52)), 5.0, &[0.16, 0.08], 1e-6);
        near(bar_of(&beam(0.3, 0.2, 0.1, 0.0)), 0.3, &[0.2, 0.1], 1e-6);
    }

    #[test]
    fn a_pipe_is_round_whichever_way_it_lies() {
        near(bar_of(&tube(&[[0.0, 0.0, 0.0], [3.0, 0.0, 0.06]], 0.055, 16)), 3.0, &[0.11], 0.002);
        // shorter than it is wide
        near(bar_of(&tube(&[[1.0, 0.0, 0.0], [1.0, 0.0, 0.03]], 0.055, 12)), 0.03, &[0.11], 1e-6);
        assert!(tube_of(&beam(5.0, 0.08, 0.16, 0.52)).is_none(), "a beam is no tube");
    }

    #[test]
    fn a_bent_duct_is_as_long_as_its_axis() {
        // a quarter of a circle of 1 m and 0.5 m straight on: 2.0708 m
        let mut axis: Vec<[f64; 3]> = (0..=24).map(|i| (std::f64::consts::FRAC_PI_2 * i as f64 / 24.0).sin_cos()).map(|(s, c)| [s, 0.0, 1.0 - c]).collect();
        axis.push([1.0, 0.0, 1.5]);
        let bent = tube(&axis, 0.1, 16);
        near(tube_of(&bent).unwrap(), 2.0708, &[0.2], 0.002);
        // with a hole in it there is no volume to go by
        assert!(tube_of(&bent[1..]).is_none());
    }

    #[test]
    fn the_number_of_an_element_is_no_part_of_its_type() {
        assert_eq!(untagged("Pipe Types:Standard:744729"), "Pipe Types:Standard");
        assert_eq!(untagged("Wall 200:12"), "Wall 200:12");
        assert_eq!(untagged(":744729"), ":744729");
    }
}
