// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `ids_check {text | file, only?, limit?}`: a model against a file of requirements (IDS 1.0 of buildingSMART, see
//! [`crate::ids`]). Every specification gets a status, every requirement its numbers, and the elements that fail are
//! put together by what is wrong with them, so that one repair can serve all of a group.
//!
//! The rules are those that the official cases of the standard pin down:
//!
//! * A class is matched exactly, not its subclasses. In IFC2X3 an `IfcFlowTerminal` whose type is an
//!   `IfcAirTerminalType` is an `IFCAIRTERMINAL` too.
//! * An attribute, a set, a property may be named by a list or a pattern: every set and every property that it finds has to
//!   satisfy. What the element says goes before what its type says, property by property.
//! * A list, a table, the values of an enumeration, the bounds of a property and the value set between them: one of them
//!   has to be the value; a range has to hold all of them. (The manual lets a value pass that lies between two bounds, the
//!   official cases do not; this follows the cases.)
//! * Measures are compared in SI units, whatever the units of the model.
//! * `optional` lets pass what has no value at all, not what has a wrong or an empty one; `prohibited` turns the answer round.
//!
//! A requirement that nothing can ever meet (an attribute that the class does not have, a number with a comma) makes the
//! specification `invalid`, with the reason, in place of a red mark on every element.
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use ifc::properties::{measure_unit_type, project_unit_for, resolve_unit, unit, MeasureUnitType, UnitKind};
use ifc::{DeclaredType, EntityId, Model, Schema, SchemaVersion, SimpleType, Value as IV};
use serde_json::{json, Value as J};

use super::ifc_edit::guid;
use super::ifc_mep::{attr, attr_ref, attr_refs, name_of};
use super::ifc_penetration::ids_of;
use super::*;
use crate::ids::{self, problem, Cardinality, EntityFacet, Facet, Got, Limits, Occurs, Problem, Relation, Requirement, Spec, Wanted};
use crate::refusal::Refusal;

/// Elements of one group that are told by default; the number of a group is always the whole.
const LIMIT: usize = 200;

/// Why an object does not meet a facet.
#[derive(Debug, Clone, PartialEq)]
struct Why {
    code: &'static str,
    args: Vec<String>,
    found: Option<String>,
    /// There is no value at all, which an optional requirement lets pass.
    absent: bool,
    /// The place is there and holds nothing.
    empty: bool,
}

type Verdict = Result<String, Why>;

fn no(code: &'static str, args: &[&str], found: Option<String>) -> Why {
    Why { code, args: args.iter().map(|a| a.to_string()).collect(), found, absent: false, empty: false }
}

impl Why {
    fn absent(mut self) -> Why {
        self.absent = true;
        self
    }

    fn empty(mut self) -> Why {
        self.empty = true;
        self
    }
}

/// A value of the model as it is read.
#[derive(Debug, Clone)]
enum Read {
    Nothing,
    Empty,
    /// A logical that says "unknown".
    Unknown,
    /// The type it is declared with, the value in SI, and how to show it.
    Is(Option<String>, Got, String),
}

/// What a property holds.
enum Held {
    /// One value or several of which one has to fit.
    Values(Vec<Read>),
    /// The keys and the values of a table, each of a type of its own.
    Table(Vec<Read>),
    /// The lower and the upper bound, and the value that is set between them.
    Bounds(Read, Read, Read),
    /// A complex property or a reference: the standard has no check for it.
    Other(&'static str),
}

/// A property, a quantity or an attribute of a predefined set.
#[derive(Clone, Copy)]
enum Item {
    Entity(EntityId),
    /// The slot of an attribute of a set whose properties are attributes.
    Slot(EntityId, usize),
}

/// A property set as the element has it: with what its type adds.
struct Set {
    name: String,
    items: Vec<(String, Item)>,
}

/// An attribute of a class that a facet asks for.
struct Slot<'a> {
    index: usize,
    name: &'a str,
    declared: DeclaredType<'a>,
}

struct Look<'a> {
    m: &'a Model,
    schema: &'a Schema,
    version: SchemaVersion,
    types: HashMap<EntityId, EntityId>,
    sets: HashMap<EntityId, Vec<EntityId>>,
    classed: HashMap<EntityId, Vec<EntityId>>,
    made_of: HashMap<EntityId, Vec<EntityId>>,
    wholes: HashMap<EntityId, Vec<(Relation, EntityId)>>,
    /// Scale and offset to SI, by the measure and the unit of the property itself.
    units: RefCell<HashMap<(String, Option<EntityId>), (f64, f64)>>,
    slots: RefCell<HashMap<(usize, String), Rc<Vec<Slot<'a>>>>>,
}

fn upper(s: &str) -> String {
    s.to_ascii_uppercase()
}

/// The names of the classes of a release, in capitals; in IFC2X3 with those that only the class of a type tells.
fn classes(schema: &Schema) -> Vec<String> {
    let mut out: Vec<String> = schema.entity_names().map(upper).collect();
    if schema.version() == Some(SchemaVersion::Ifc2x3) {
        let told: Vec<String> = out.iter().filter_map(|n| n.strip_suffix("TYPE").map(str::to_string)).filter(|n| schema.entity(n).is_none()).collect();
        out.extend(told);
    }
    out
}

/// The simple type at the bottom of a declared one: its name, and the simple type.
fn bottom<'s>(d: &DeclaredType<'s>) -> Option<(&'s str, SimpleType)> {
    match d {
        DeclaredType::Defined { name, underlying } => {
            let mut d: &DeclaredType<'s> = underlying;
            while let DeclaredType::Defined { underlying, .. } = d {
                d = underlying;
            }
            if let DeclaredType::Simple(s) = d {
                Some((name, *s))
            } else {
                None
            }
        }
        DeclaredType::Simple(s) => Some((s.keyword(), *s)),
        _ => None,
    }
}

/// The name of the type of a value, and what kind of value it is; an enumeration is written as text.
fn kind_of<'s>(d: &DeclaredType<'s>) -> Option<(&'s str, SimpleType)> {
    match d {
        DeclaredType::Enumeration { name, .. } => Some((name, SimpleType::String)),
        d => bottom(d),
    }
}

/// What kind of value a type written as `IFCLENGTHMEASURE` holds.
fn simple_of(schema: &Schema, type_name: &str) -> Option<SimpleType> {
    kind_of(&ifc::declared_type(schema, type_name)).map(|b| b.1)
}

/// A number without a tail of nines: ten digits are more than a drawing or a model means.
fn shown(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{x}");
    }
    let digits = (9 - x.abs().log10().floor() as i32).clamp(0, 15) as usize;
    let s = format!("{x:.digits$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// The sign of the SI unit of a measure, for the ones that people know by it.
fn sign(unit_type: &str) -> &'static str {
    match unit_type {
        "LENGTHUNIT" => " m",
        "AREAUNIT" => " m²",
        "VOLUMEUNIT" => " m³",
        "MASSUNIT" => " kg",
        "TIMEUNIT" => " s",
        "PLANEANGLEUNIT" => " rad",
        "THERMODYNAMICTEMPERATUREUNIT" => " K",
        "PRESSUREUNIT" => " Pa",
        "FORCEUNIT" => " N",
        "POWERUNIT" => " W",
        "ENERGYUNIT" => " J",
        "FREQUENCYUNIT" => " Hz",
        "ELECTRICCURRENTUNIT" => " A",
        "ELECTRICVOLTAGEUNIT" => " V",
        "ELECTRICRESISTANCEUNIT" => " Ω",
        "ILLUMINANCEUNIT" => " lx",
        "LUMINOUSFLUXUNIT" => " lm",
        "THERMALTRANSMITTANCEUNIT" => " W/(m²·K)",
        "THERMALCONDUCTANCEUNIT" => " W/(m·K)",
        "VOLUMETRICFLOWRATEUNIT" => " m³/s",
        "LINEARVELOCITYUNIT" => " m/s",
        "MASSDENSITYUNIT" => " kg/m³",
        _ => "",
    }
}

fn unit_type_of(version: SchemaVersion, measure: &str) -> Option<String> {
    match measure_unit_type(version, measure).ok()? {
        MeasureUnitType::Named(t) | MeasureUnitType::Derived(t) => Some(t.to_string()),
        _ => None,
    }
}

impl<'a> Look<'a> {
    fn new(m: &'a Model, schema: &'a Schema) -> Look<'a> {
        let mut l = Look {
            m,
            schema,
            version: schema.version().unwrap_or(SchemaVersion::Ifc4),
            types: HashMap::new(),
            sets: HashMap::new(),
            classed: HashMap::new(),
            made_of: HashMap::new(),
            wholes: HashMap::new(),
            units: RefCell::default(),
            slots: RefCell::default(),
        };
        let related = |rel: &str, one: &str, many: &str| -> Vec<(EntityId, Vec<EntityId>)> {
            if schema.entity(rel).is_none() {
                return Vec::new();
            }
            let all = ids_of(m, schema, rel).into_iter();
            all.filter_map(|r| Some((attr_ref(m, schema, r, one)?, attr_refs(m, schema, r, many)))).collect()
        };
        for (t, objects) in related("IfcRelDefinesByType", "RelatingType", "RelatedObjects") {
            l.types.extend(objects.into_iter().map(|o| (o, t)));
        }
        for rel in ids_of(m, schema, "IfcRelDefinesByProperties") {
            let sets = all_refs(attr(m, schema, rel, "RelatingPropertyDefinition"));
            for o in attr_refs(m, schema, rel, "RelatedObjects") {
                l.sets.entry(o).or_default().extend(&sets);
            }
        }
        // a type holds its sets itself, a material and a profile are named by theirs
        for t in ids_of(m, schema, "IfcTypeObject") {
            let sets = attr_refs(m, schema, t, "HasPropertySets");
            if !sets.is_empty() {
                l.sets.entry(t).or_default().extend(sets);
            }
        }
        for (class, whose) in [("IfcMaterialProperties", "Material"), ("IfcProfileProperties", "ProfileDefinition")] {
            for s in ids_of(m, schema, class) {
                if let Some(o) = attr_ref(m, schema, s, whose) {
                    l.sets.entry(o).or_default().push(s);
                }
            }
        }
        for (c, objects) in related("IfcRelAssociatesClassification", "RelatingClassification", "RelatedObjects") {
            objects.into_iter().for_each(|o| l.classed.entry(o).or_default().push(c));
        }
        for (c, objects) in related("IfcExternalReferenceRelationship", "RelatingReference", "RelatedResourceObjects") {
            if is(m, schema, c, "IfcClassificationReference") {
                objects.into_iter().for_each(|o| l.classed.entry(o).or_default().push(c));
            }
        }
        for (c, objects) in related("IfcRelAssociatesMaterial", "RelatingMaterial", "RelatedObjects") {
            objects.into_iter().for_each(|o| l.made_of.entry(o).or_default().push(c));
        }
        for (rel, one, many, kind) in [
            ("IfcRelAggregates", "RelatingObject", "RelatedObjects", Relation::Aggregates),
            ("IfcRelNests", "RelatingObject", "RelatedObjects", Relation::Nests),
            ("IfcRelAssignsToGroup", "RelatingGroup", "RelatedObjects", Relation::Group),
            ("IfcRelContainedInSpatialStructure", "RelatingStructure", "RelatedElements", Relation::Contained),
        ] {
            for (whole, parts) in related(rel, one, many) {
                parts.into_iter().for_each(|p| l.wholes.entry(p).or_default().push((kind, whole)));
            }
        }
        for (rel, one, other) in [("IfcRelFillsElement", "RelatedBuildingElement", "RelatingOpeningElement"), ("IfcRelVoidsElement", "RelatedOpeningElement", "RelatingBuildingElement")] {
            for r in ids_of(m, schema, rel) {
                if let (Some(part), Some(whole)) = (attr_ref(m, schema, r, one), attr_ref(m, schema, r, other)) {
                    l.wholes.entry(part).or_default().push((Relation::Opening, whole));
                }
            }
        }
        l
    }

    fn class(&self, id: EntityId) -> String {
        self.m.get(id).map(|e| upper(&e.type_name)).unwrap_or_default()
    }

    /// The class that the type of an element tells, where it is another than its own (IFC2X3).
    fn told_class(&self, id: EntityId) -> Option<String> {
        if self.version != SchemaVersion::Ifc2x3 {
            return None;
        }
        let of_type = self.class(*self.types.get(&id)?);
        of_type.strip_suffix("TYPE").filter(|n| self.schema.entity(n).is_none()).map(str::to_string)
    }

    fn text(&self, id: EntityId, name: &str) -> Option<String> {
        match attr(self.m, self.schema, id, name)? {
            IV::Text(t) | IV::Enum(t) => Some(t.to_string()).filter(|t| !t.is_empty()),
            _ => None,
        }
    }

    /// The predefined type of an object: what the enumeration says, and with `USERDEFINED` what the user wrote.
    fn predefined(&self, id: EntityId) -> Vec<String> {
        let own = |id: EntityId| -> Vec<String> {
            let said = self.text(id, "PredefinedType").filter(|t| t != "NOTDEFINED");
            let user = || ["ObjectType", "ElementType", "ProcessType", "ResourceType"].iter().find_map(|a| self.text(id, a));
            match said {
                Some(t) if t != "USERDEFINED" => vec![t],
                Some(t) => [Some(t), user()].into_iter().flatten().collect(),
                // a class without the enumeration says it in words
                None if ifc::attribute_slot(self.schema, &self.class(id), "PredefinedType").is_err() => user().into_iter().collect(),
                None => Vec::new(),
            }
        };
        let mine = own(id);
        if mine.is_empty() { self.types.get(&id).map(|t| own(*t)).unwrap_or_default() } else { mine }
    }

    fn entity(&self, id: EntityId, f: &EntityFacet) -> Verdict {
        let class = self.class(id);
        let name = [Some(class.clone()), self.told_class(id)].into_iter().flatten().find(|n| f.name.fits_text(n));
        let Some(name) = name else { return Err(no("class", &[], Some(self.pretty(&class)))) };
        let Some(wanted) = &f.predefined else { return Ok(self.pretty(&name)) };
        let has = self.predefined(id);
        // what is not said, or cannot be in this release, is not defined, for a file that lets that pass
        let unsaid = (has.is_empty() || ifc::attribute_slot(self.schema, &class, "PredefinedType").is_err()).then(|| "NOTDEFINED".to_string());
        match has.iter().chain(&unsaid).find(|t| wanted.fits_text(t)) {
            Some(t) => Ok(t.clone()),
            None => Err(no("predefined", &[], has.last().cloned())),
        }
    }

    /// `IFCWALL` as people read it.
    fn pretty(&self, class: &str) -> String {
        self.schema.entity(class).map(|e| e.name.clone()).unwrap_or_else(|| class.to_string())
    }

    /// The scale and the offset from the units of the model to SI.
    fn to_si(&self, measure: &str, own: Option<EntityId>) -> (f64, f64) {
        let key = (measure.to_string(), own);
        if let Some(u) = self.units.borrow().get(&key) {
            return *u;
        }
        let of = || {
            let kind = unit_type_of(self.version, measure)?;
            let id = own.or_else(|| project_unit_for(self.m, &kind).map(|u| u.0))?;
            if matches!(unit(self.m, id), Some(UnitKind::Si { name, .. }) if &*name == "DEGREE_CELSIUS") {
                return Some((1.0, 273.15));
            }
            Some((resolve_unit(self.m, id).ok()?.scale(), 0.0))
        };
        let u = of().unwrap_or((1.0, 0.0));
        self.units.borrow_mut().insert(key, u);
        u
    }

    /// Reads a value; `declared` is its type where the value does not name one itself.
    fn read(&self, v: Option<&IV>, declared: Option<&str>, own_unit: Option<EntityId>) -> Read {
        let (ty, v) = match v {
            Some(IV::Typed { type_name, value }) => (Some(upper(type_name)), &**value),
            Some(v) => (declared.map(upper), v),
            None => return Read::Nothing,
        };
        let number = |x: f64| {
            let Some(ty) = &ty else { return (Got::Real(x), shown(x)) };
            let (scale, offset) = self.to_si(ty, own_unit);
            let si = x * scale + offset;
            (Got::Real(si), format!("{}{}", shown(si), unit_type_of(self.version, ty).map_or("", |u| sign(&u))))
        };
        let simple = ty.as_deref().and_then(|t| simple_of(self.schema, t));
        let (got, text) = match v {
            IV::Null | IV::Derived => return Read::Nothing,
            IV::Text(t) if t.is_empty() => return Read::Empty,
            IV::List(l) if l.is_empty() => return Read::Empty,
            IV::LogicalUnknown => return Read::Unknown,
            IV::Text(t) | IV::Enum(t) | IV::Binary(t) => (Got::Text(t.to_string()), t.to_string()),
            IV::Bool(b) => (Got::Bool(*b), b.to_string()),
            IV::Integer(i) if !matches!(simple, Some(SimpleType::Real | SimpleType::Number)) => (Got::Integer(*i), i.to_string()),
            IV::Integer(i) => number(*i as f64),
            IV::Real(x) => number(*x),
            IV::Typed { .. } => return self.read(Some(v), None, own_unit),
            // an object or a list is there, and has no value to compare
            IV::Ref(_) | IV::List(_) => (Got::Text(String::new()), "…".to_string()),
        };
        Read::Is(ty, got, text)
    }

    /// The attributes of a class that a name asks for: only those that a file holds, no derived and no inverse ones.
    fn slots(&self, class: &str, name: &Wanted) -> Rc<Vec<Slot<'a>>> {
        let key = (name as *const Wanted as usize, class.to_string());
        if let Some(s) = self.slots.borrow().get(&key) {
            return s.clone();
        }
        let found = Rc::new(slots_of(self.schema, class, name));
        self.slots.borrow_mut().insert(key, found.clone());
        found
    }

    fn attribute(&self, id: EntityId, name: &Wanted, value: Option<&Wanted>) -> Verdict {
        let class = self.class(id);
        let slots = self.slots(&class, name);
        let Some(first) = slots.first() else { return Err(no("attribute_unknown", &[&label(name)], None).absent()) };
        let Some(e) = self.m.get(id) else { return Err(no("no_attribute", &[first.name], None).absent()) };
        let mut held = Vec::new();
        let (mut empty, mut unknown) = (false, false);
        for s in slots.iter() {
            match self.read(e.attributes.get(s.index), kind_of(&s.declared).map(|b| b.0), None) {
                Read::Nothing => {}
                Read::Empty => empty = true,
                Read::Unknown => unknown = true,
                Read::Is(_, got, text) => held.push((s, got, text)),
            }
        }
        let Some((s, _, text)) = held.first() else {
            return Err(if unknown {
                no("attribute_value", &[first.name], Some("?".into()))
            } else if empty {
                no("empty_attribute", &[first.name], None).empty()
            } else {
                no("no_attribute", &[first.name], None).absent()
            });
        };
        let Some(value) = value else { return Ok(format!("{}: {text}", s.name)) };
        match held.iter().find(|(_, got, _)| !value.fits(got)) {
            Some((s, _, text)) => Err(no("attribute_value", &[s.name], Some(text.clone()))),
            None => Ok(format!("{}: {text}", s.name)),
        }
    }

    // ------------------------------------------------------------------------------------------- properties

    fn set_name(&self, set: EntityId) -> String {
        // the sets of a material in IFC2X3 are classes of their own, with a name only in one of them
        self.text(set, "Name").unwrap_or_else(|| self.pretty(&self.class(set)))
    }

    fn items(&self, set: EntityId) -> Vec<(String, Item)> {
        for list in ["HasProperties", "Quantities", "Properties", "ExtendedProperties"] {
            if attr(self.m, self.schema, set, list).is_some() {
                let all = attr_refs(self.m, self.schema, set, list).into_iter();
                return all.filter_map(|p| Some((self.text(p, "Name")?, Item::Entity(p)))).collect();
            }
        }
        // a predefined set: its attributes are the properties
        let class = self.class(set);
        let root = ["GlobalId", "OwnerHistory", "Name", "Description", "Material", "ProfileDefinition"];
        let all = self.schema.attributes(&class).into_iter().enumerate();
        all.filter(|(_, a)| !root.contains(&a.name.as_str())).map(|(i, a)| (a.name.clone(), Item::Slot(set, i))).collect()
    }

    /// The sets that a name asks for, with what the type adds to those of the element.
    fn sets(&self, id: EntityId, name: &Wanted) -> Vec<Set> {
        let mut out: Vec<Set> = Vec::new();
        let of_type = self.types.get(&id);
        for (own, whose) in [(true, Some(&id)), (false, of_type)] {
            for set in whose.and_then(|o| self.sets.get(o)).into_iter().flatten() {
                let called = self.set_name(*set);
                if !name.fits_text(&called) {
                    continue;
                }
                let items = self.items(*set);
                match out.iter_mut().find(|s| s.name == called) {
                    Some(s) => {
                        let more: Vec<_> = items.into_iter().filter(|(n, _)| own || !s.items.iter().any(|(o, _)| o == n)).collect();
                        s.items.extend(more);
                    }
                    None => out.push(Set { name: called, items }),
                }
            }
        }
        out
    }

    fn held(&self, item: Item) -> Held {
        let p = match item {
            Item::Entity(p) => p,
            Item::Slot(set, i) => {
                let declared = ifc::attribute_type(self.schema, &self.class(set), &self.schema.attributes(&self.class(set))[i].name).ok().and_then(|(_, d)| kind_of(&d).map(|b| b.0.to_string()));
                return Held::Values(vec![self.read(self.m.get(set).and_then(|e| e.attributes.get(i)), declared.as_deref(), None)]);
            }
        };
        let at = |name: &str| attr(self.m, self.schema, p, name);
        let own = attr_ref(self.m, self.schema, p, "Unit");
        let list = |name: &str, unit: Option<EntityId>| -> Vec<Read> { at(name).and_then(|v| v.as_list()).into_iter().flatten().map(|v| self.read(Some(v), None, unit)).collect() };
        let class = self.class(p);
        match class.as_str() {
            "IFCPROPERTYSINGLEVALUE" => Held::Values(vec![self.read(at("NominalValue"), None, own)]),
            "IFCPROPERTYLISTVALUE" => Held::Values(list("ListValues", own)),
            "IFCPROPERTYENUMERATEDVALUE" => {
                let unit = attr_ref(self.m, self.schema, p, "EnumerationReference").and_then(|e| attr_ref(self.m, self.schema, e, "Unit"));
                Held::Values(list("EnumerationValues", unit))
            }
            "IFCPROPERTYTABLEVALUE" => {
                let units = ["DefiningUnit", "DefinedUnit"].map(|u| attr_ref(self.m, self.schema, p, u));
                Held::Table([list("DefiningValues", units[0]), list("DefinedValues", units[1])].concat())
            }
            "IFCPROPERTYBOUNDEDVALUE" => Held::Bounds(self.read(at("LowerBoundValue"), None, own), self.read(at("UpperBoundValue"), None, own), self.read(at("SetPointValue"), None, own)),
            "IFCCOMPLEXPROPERTY" | "IFCPHYSICALCOMPLEXQUANTITY" => Held::Other("complex"),
            "IFCPROPERTYREFERENCEVALUE" => Held::Other("reference"),
            _ => match super::ifc_edit::quantity_slot(&class) {
                Some((slot, measure)) => Held::Values(vec![self.read(at(slot), Some(measure), own)]),
                None => Held::Other("complex"),
            },
        }
    }

    /// Whether what a property holds meets the type and the value; the text of it, when it does.
    fn property_fits(&self, item: Item, args: &[&str], value: Option<&Wanted>, data_type: Option<&str>) -> Verdict {
        let held = self.held(item);
        let all: Vec<Read> = match &held {
            Held::Other(kind) => return Err(no("property_kind", args, Some(kind.to_string()))),
            Held::Values(v) | Held::Table(v) => v.clone(),
            Held::Bounds(a, b, set) => vec![a.clone(), b.clone(), set.clone()],
        };
        let mut is: Vec<(&Option<String>, &Got, &String)> = all.iter().filter_map(|r| if let Read::Is(t, g, s) = r { Some((t, g, s)) } else { None }).collect();
        let text = match &held {
            Held::Bounds(a, b, _) => [a, b].map(|r| if let Read::Is(.., s) = r { s.as_str() } else { "" }).join(" … "),
            _ => is.iter().map(|x| x.2.as_str()).collect::<Vec<_>>().join(", "),
        };
        if is.is_empty() {
            return Err(if all.iter().any(|r| matches!(r, Read::Unknown)) {
                no("property_value", args, Some("?".into()))
            } else if all.iter().any(|r| matches!(r, Read::Empty)) {
                no("empty_property", args, None).empty()
            } else {
                no("no_value", args, None).absent().empty()
            });
        }
        if let Some(t) = data_type {
            if matches!(held, Held::Table(_)) && is.iter().any(|(has, ..)| has.as_deref() == Some(t)) {
                is.retain(|(has, ..)| has.as_deref() == Some(t));
            }
            if let Some((has, ..)) = is.iter().find(|(has, ..)| has.as_deref() != Some(t)) {
                return Err(no("data_type", args, Some(has.as_deref().unwrap_or("?").to_string())));
            }
        }
        let Some(value) = value else { return Ok(text) };
        let range = matches!(value, Wanted::Limits(l) if l.least.is_some() || l.most.is_some());
        let fits = match (&held, value) {
            (Held::Bounds(a, b, _), Wanted::Limits(l)) if range => within(a, b, l) && is.iter().all(|x| value.fits(x.1)),
            _ if range => is.iter().all(|x| value.fits(x.1)),
            _ => is.iter().any(|x| value.fits(x.1)),
        };
        if fits { Ok(text) } else { Err(no("property_value", args, Some(text))) }
    }

    fn property(&self, id: EntityId, set: &Wanted, name: &Wanted, value: Option<&Wanted>, data_type: Option<&str>) -> Verdict {
        let sets = self.sets(id, set);
        if sets.is_empty() {
            return Err(no("no_set", &[&label(set), &label(name)], None).absent());
        }
        let mut told = Vec::new();
        for s in &sets {
            let mut found = false;
            for (called, item) in s.items.iter().filter(|(n, _)| name.fits_text(n)) {
                found = true;
                told.push(self.property_fits(*item, &[&s.name, called], value, data_type)?);
            }
            if !found {
                return Err(no("no_property", &[&s.name, &label(name)], None).absent());
            }
        }
        Ok(told.join(", "))
    }

    // --------------------------------------------------------------------- classifications, materials, wholes

    /// The system and the codes of a reference: its own and those above it.
    fn code(&self, mut c: EntityId) -> (Option<String>, Vec<String>) {
        let mut codes = Vec::new();
        for _ in 0..64 {
            if is(self.m, self.schema, c, "IfcClassification") {
                // an empty name is a system that cannot be told, no name is none
                return (attr(self.m, self.schema, c, "Name").and_then(|v| if let IV::Text(t) = v { Some(t.to_string()) } else { None }), codes);
            }
            codes.extend(self.text(c, "Identification").or_else(|| self.text(c, "ItemReference")));
            let Some(up) = attr_ref(self.m, self.schema, c, "ReferencedSource") else { break };
            c = up;
        }
        (None, codes)
    }

    fn classification(&self, id: EntityId, system: &Wanted, value: Option<&Wanted>) -> Verdict {
        let of = |o: Option<&EntityId>| -> Vec<(Option<String>, Vec<String>)> { o.and_then(|o| self.classed.get(o)).into_iter().flatten().map(|c| self.code(*c)).collect() };
        let mut all = of(Some(&id));
        // the type speaks of the systems that the element does not name
        let own: BTreeSet<Option<String>> = all.iter().map(|c| c.0.clone()).collect();
        all.extend(of(self.types.get(&id)).into_iter().filter(|c| !own.contains(&c.0)));
        let show = |codes: &[String], s: &str| codes.first().map_or(s.to_string(), |c| format!("{s}: {c}"));
        let of_system: Vec<_> = all.iter().filter_map(|(s, codes)| s.as_deref().filter(|s| system.fits_text(s)).map(|s| (s, codes))).collect();
        let Some((first, codes)) = of_system.first() else {
            let others: Vec<String> = all.iter().map(|(s, codes)| show(codes, s.as_deref().unwrap_or("?"))).collect();
            // a system without a name may be the one that is asked for
            let nameless = all.iter().any(|(s, _)| s.as_deref().is_none_or(str::is_empty));
            let why = no("no_classification", &[&label(system)], Some(others.join(", ")).filter(|t| !t.is_empty()));
            return Err(if nameless { why.empty() } else { why.absent() });
        };
        let Some(value) = value else { return Ok(show(codes, first)) };
        match of_system.iter().find(|(_, codes)| codes.iter().any(|c| value.fits_text(c))) {
            Some((s, codes)) => Ok(show(codes, s)),
            None => Err(no("classification_value", &[first], Some(of_system.iter().map(|(s, codes)| show(codes, s)).collect::<Vec<_>>().join(", ")))),
        }
    }

    /// Every name and category that a material and its parts go by.
    fn material_words(&self, id: EntityId, out: &mut Vec<String>, depth: usize) {
        out.extend(["Name", "LayerSetName", "Category"].iter().filter_map(|a| self.text(id, a)));
        if depth == 0 {
            return;
        }
        for one in ["ForLayerSet", "ForProfileSet", "Material"] {
            if let Some(x) = attr_ref(self.m, self.schema, id, one) {
                self.material_words(x, out, depth - 1);
            }
        }
        for many in ["MaterialLayers", "MaterialProfiles", "MaterialConstituents", "Materials"] {
            for x in attr_refs(self.m, self.schema, id, many) {
                self.material_words(x, out, depth - 1);
            }
        }
    }

    fn material(&self, id: EntityId, value: Option<&Wanted>) -> Verdict {
        let of = |o: &EntityId| self.made_of.get(o).filter(|v| !v.is_empty());
        let Some(all) = of(&id).or_else(|| self.types.get(&id).and_then(of)) else { return Err(no("no_material", &[], None).absent()) };
        let mut words = Vec::new();
        all.iter().for_each(|x| self.material_words(*x, &mut words, 4));
        let mut seen = BTreeSet::new();
        words.retain(|w| seen.insert(w.clone()));
        let Some(value) = value else { return Ok(words.join(", ")) };
        match words.iter().find(|w| value.fits_text(w)) {
            Some(w) => Ok(w.clone()),
            None => Err(no("material_value", &[], Some(words.join(", ")).filter(|t| !t.is_empty()))),
        }
    }

    /// Everything that an object is a part of, near ones first, by one relation all the way or by any.
    fn above(&self, id: EntityId, by: Option<Relation>) -> Vec<EntityId> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            for (r, whole) in self.wholes.get(&out[i]).into_iter().flatten() {
                if by.is_none_or(|by| by == *r) && !out.contains(whole) {
                    out.push(*whole);
                }
            }
            i += 1;
        }
        out.remove(0);
        out
    }

    fn part_of(&self, id: EntityId, relation: Option<Relation>, whole: &EntityFacet) -> Verdict {
        let above = self.above(id, relation);
        let named = |w: EntityId| match name_of(self.m, self.schema, w).filter(|n| !n.is_empty()) {
            Some(n) => format!("{} {n}", self.pretty(&self.class(w))),
            None => self.pretty(&self.class(w)),
        };
        if let Some(w) = above.iter().find(|w| self.entity(**w, whole).is_ok()) {
            return Ok(named(*w));
        }
        Err(no("not_part_of", &[&label(&whole.name)], above.first().map(|w| named(*w))))
    }

    fn check(&self, id: EntityId, f: &Facet) -> Verdict {
        match f {
            Facet::Entity(e) => self.entity(id, e),
            Facet::Attribute { name, value } => self.attribute(id, name, value.as_ref()),
            Facet::Property { set, name, value, data_type } => self.property(id, set, name, value.as_ref(), data_type.as_deref()),
            Facet::Classification { system, value } => self.classification(id, system, value.as_ref()),
            Facet::Material { value } => self.material(id, value.as_ref()),
            Facet::PartOf { relation, whole } => self.part_of(id, *relation, whole),
        }
    }

    /// The objects that a specification is about.
    fn applicable(&self, spec: &Spec) -> Vec<EntityId> {
        let mut out: Vec<EntityId> = Vec::new();
        let classes = self.m.type_histogram();
        let entity = spec.applies.iter().find_map(|f| if let Facet::Entity(e) = f { Some(e) } else { None });
        if let Some(e) = entity {
            for (class, _) in classes.iter().filter(|(c, _)| e.name.fits_text(&upper(c))) {
                out.extend(self.m.ids_of_type(class));
            }
            // the elements of IFC2X3 that only their type tells
            out.extend(self.types.keys().filter(|o| self.told_class(**o).is_some_and(|n| e.name.fits_text(&n))));
        } else if let Some(name) = spec.applies.iter().find_map(|f| if let Facet::Attribute { name, .. } = f { Some(name) } else { None }) {
            for (class, _) in classes.iter().filter(|(c, _)| !self.slots(&upper(c), name).is_empty()) {
                out.extend(self.m.ids_of_type(class));
            }
        } else {
            out = ids_of(self.m, self.schema, "IfcObjectDefinition");
            // materials and profiles have properties and classes too
            out.extend([&self.sets, &self.classed].into_iter().flat_map(|m| m.keys()));
        }
        out.sort();
        out.dedup();
        out.retain(|id| spec.applies.iter().all(|f| self.check(*id, f).is_ok()));
        out
    }

    fn storey(&self, id: EntityId) -> Option<String> {
        let up = self.above(id, None).into_iter().find(|w| self.class(*w) == "IFCBUILDINGSTOREY")?;
        name_of(self.m, self.schema, up)
    }

    /// An object as the app lists it. What has no GlobalId (a material) goes by its number in the file.
    fn told(&self, id: EntityId) -> J {
        let mut out = json!({
            "id": id.0,
            "entity": self.pretty(&self.told_class(id).unwrap_or_else(|| self.class(id))),
            "name": self.text(id, "Name"),
        });
        if let Some(g) = guid(self.m, self.schema, id) {
            out["guid"] = json!(g);
            out["storey"] = json!(self.storey(id));
        }
        out
    }

    /// The edit that gives an element what is asked for: `{action, params}` without the value, `values` to choose from when
    /// the file names them (in the units of the model), `kind` of the value to type otherwise.
    fn repair(&self, f: &Facet, why: &Why) -> Option<J> {
        let values = |v: &Option<Wanted>, simple: Option<SimpleType>, scale: (f64, f64)| -> Vec<J> {
            let all = v.as_ref().and_then(|v| v.values()).unwrap_or_default().into_iter();
            all.filter_map(|s| match simple {
                Some(SimpleType::Real | SimpleType::Number) => ids::number(s).map(|x| json!((x - scale.1) / scale.0)),
                Some(SimpleType::Integer) => ids::integer(s).map(|x| json!(x)),
                Some(SimpleType::Boolean | SimpleType::Logical) => ids::boolean(s).map(|x| json!(x)),
                _ => Some(json!(s)),
            })
            .collect()
        };
        let kind = |s: Option<SimpleType>| match s {
            Some(SimpleType::Real | SimpleType::Number) => "number",
            Some(SimpleType::Integer) => "integer",
            Some(SimpleType::Boolean | SimpleType::Logical) => "boolean",
            _ => "text",
        };
        match f {
            // (GlobalId is what an element is, and stays)
            Facet::Attribute { name: Wanted::One(name), value } if name != "GlobalId" && matches!(why.code, "no_attribute" | "empty_attribute" | "attribute_value") => {
                let classes = self.schema.entity_names().filter_map(|c| ifc::attribute_type(self.schema, c, name).ok()).find_map(|(_, d)| match d {
                    DeclaredType::Enumeration { items, .. } => Some((None, Some(items.to_vec()))),
                    d => bottom(&d).map(|b| (Some(b), None)),
                })?;
                let (simple, items) = classes;
                let scale = simple.map_or((1.0, 0.0), |b| self.to_si(&upper(b.0), None));
                let mut all = values(value, simple.map(|b| b.1), scale);
                if value.is_none() {
                    all.extend(items.into_iter().flatten().filter(|i| i != "NOTDEFINED").map(|i| json!(i)));
                }
                Some(json!({"action": "set_attr", "params": {"name": name}, "values": all, "kind": kind(simple.map(|b| b.1))}))
            }
            Facet::Property { set: Wanted::One(set), name: Wanted::One(name), value, data_type } if matches!(why.code, "no_set" | "no_property" | "no_value" | "empty_property" | "property_value" | "data_type") => {
                let standard = ifc_standard::set_def(self.schema, set).and_then(|s| s.props.iter().find(|p| p.name == *name));
                // a set that has a standard name takes only what the standard has in it, or what is there already
                if super::ifc_edit::standard_set(set) && standard.is_none() && matches!(why.code, "no_set" | "no_property") {
                    return None;
                }
                let defined = standard.map(|p| upper(&p.measure)).filter(|t| simple_of(self.schema, t).is_some());
                let ty = data_type.clone().or(defined).unwrap_or_else(|| match value.as_ref().and_then(|v| v.values()).and_then(|v| v.first().copied()) {
                    Some("true" | "false") => "IFCBOOLEAN".into(),
                    _ => "IFCLABEL".into(),
                });
                let simple = simple_of(self.schema, &ty)?;
                let mut all = values(value, Some(simple), self.to_si(&ty, None));
                if value.is_none() {
                    all.extend(standard.into_iter().flat_map(|p| &p.values).map(|v| json!(v)));
                }
                let mut params = json!({"pset": set, "name": name});
                // the type of a standard property comes from its definition, unless the file asks for one
                if data_type.is_some() {
                    params["type"] = json!(ty);
                }
                Some(json!({"action": "set_prop", "params": params, "values": all, "kind": kind(Some(simple)),
                    "unit": unit_type_of(self.version, &ty).map(|u| json!({"si": sign(&u).trim(), "factor": 1.0 / self.to_si(&ty, None).0}))}))
            }
            _ => None,
        }
    }
}

fn is(m: &Model, schema: &Schema, id: EntityId, class: &str) -> bool {
    m.get(id).is_some_and(|e| schema.is_a(&e.type_name, class))
}

/// The entity that a reference names, or those of a list, also of one in a type (`IfcPropertySetDefinitionSet`).
fn all_refs(v: Option<&IV>) -> Vec<EntityId> {
    match v {
        Some(IV::Ref(r)) => vec![*r],
        Some(IV::List(l)) => l.iter().filter_map(|x| x.as_ref_id()).collect(),
        Some(IV::Typed { value, .. }) => all_refs(Some(value)),
        _ => Vec::new(),
    }
}

fn slots_of<'s>(schema: &'s Schema, class: &str, name: &Wanted) -> Vec<Slot<'s>> {
    let Some(e) = schema.entity(class) else { return Vec::new() };
    let all = schema.attributes(class).into_iter().enumerate().filter(|(_, a)| name.fits_text(&a.name) && !e.is_derived(&a.name));
    all.filter_map(|(index, a)| ifc::attribute_type(schema, class, &a.name).ok().map(|(_, declared)| Slot { index, name: &a.name, declared })).collect()
}

/// A bounded property against a range: a side that the range closes has to be closed in the property too.
fn within(a: &Read, b: &Read, l: &Limits) -> bool {
    let given = |r: &Read| matches!(r, Read::Is(..));
    (l.least.is_none() || given(a)) && (l.most.is_none() || given(b))
}

/// A wanted value in one word, for a message.
fn label(w: &Wanted) -> String {
    match w {
        Wanted::One(s) => s.clone(),
        Wanted::Limits(l) if !l.list.is_empty() => l.list.join(", "),
        Wanted::Limits(l) => l.patterns.iter().map(|p| p.source.clone()).collect::<Vec<_>>().join(", "),
    }
}

// --------------------------------------------------------------------------------- what no model can ever meet

fn release(name: &str) -> Option<&'static Schema> {
    let v = match name {
        "IFC2X3" => SchemaVersion::Ifc2x3,
        "IFC4" => SchemaVersion::Ifc4,
        n if n.starts_with("IFC4X3") => SchemaVersion::Ifc4x3,
        _ => return None,
    };
    ifc::schema::for_version(v).ok()
}

/// What a value is written like: a number that is none, a `TRUE` for `true`, a pattern for a number.
fn written(v: &Wanted, simple: SimpleType, line: usize, type_name: &str, out: &mut Vec<Problem>) {
    let mut singles: Vec<&str> = v.values().unwrap_or_default();
    if let Wanted::Limits(l) = v {
        singles.extend([&l.least, &l.most].into_iter().flatten().map(|b| b.0.as_str()));
        let signs = !l.patterns.is_empty() || l.length.is_some() || l.shortest.is_some() || l.longest.is_some();
        if signs && simple != SimpleType::String {
            out.push(problem("signs_of_number", &[type_name], line, true, format!("a pattern or a length is about text, and a {type_name} is none")));
        }
    }
    for s in singles {
        let fits = match simple {
            SimpleType::Real | SimpleType::Number => ids::number(s).is_some(),
            SimpleType::Integer => ids::integer(s).is_some(),
            SimpleType::Boolean | SimpleType::Logical => matches!(s, "true" | "false" | "1" | "0"),
            _ => true,
        };
        if !fits {
            let understood = matches!(simple, SimpleType::Boolean | SimpleType::Logical) && ids::boolean(s).is_some();
            out.push(problem("value_format", &[s, type_name], line, !understood, format!("\"{s}\" is not how a {type_name} is written")));
        }
    }
}

/// What of a specification cannot be met in a release.
fn audit(spec: &Spec, schema: &'static Schema) -> Vec<Problem> {
    let mut out = Vec::new();
    let all = classes(schema);
    let fitting = |f: &EntityFacet, line: usize, out: &mut Vec<Problem>| -> Vec<String> {
        let names: Vec<String> = all.iter().filter(|n| f.name.fits_text(n)).cloned().collect();
        if names.is_empty() {
            out.push(problem("unknown_class", &[&label(&f.name)], line, true, format!("there is no class {}: they are written in capitals, as IFCWALL", label(&f.name))));
        } else if f.predefined.is_some() {
            let has = |c: &str| ifc::attribute_slot(schema, c, "PredefinedType").is_ok();
            if !names.iter().any(|n| has(n) || has(&format!("{n}TYPE"))) {
                out.push(problem("no_predefined", &[&label(&f.name)], line, true, format!("the class {} has no predefined type", label(&f.name))));
            }
        }
        names
    };
    let mut about: Option<Vec<String>> = None;
    for f in &spec.applies {
        if let Facet::Entity(e) = f {
            about = Some(fitting(e, spec.line, &mut out));
        }
    }
    if about.as_ref().is_some_and(Vec::is_empty) {
        return out;
    }
    let facets = spec.applies.iter().map(|f| (f, spec.line, false)).chain(spec.requires.iter().map(|r| (&r.facet, r.line, true)));
    for (f, line, required) in facets {
        match f {
            Facet::Entity(e) if required => {
                let names = fitting(e, line, &mut out);
                if let Some(about) = about.as_ref().filter(|a| !names.is_empty() && !a.iter().any(|n| names.contains(n))) {
                    out.push(problem("class_never", &[&about[0], &label(&e.name)], line, true, format!("the objects are {} and can never be {}: a class is matched exactly", about[0], label(&e.name))));
                }
            }
            Facet::Entity(_) => {}
            Facet::PartOf { whole, .. } => {
                fitting(whole, line, &mut out);
            }
            Facet::Attribute { name, value } => {
                // in IFC2X3 an air terminal is written as a flow terminal: what the class does not know is not judged
                let of: Vec<&String> = about.as_ref().unwrap_or(&all).iter().filter(|c| schema.entity(c).is_some()).collect();
                if of.is_empty() {
                    continue;
                }
                let slots: Vec<Slot> = of.iter().flat_map(|c| slots_of(schema, c, name)).collect();
                if slots.is_empty() {
                    out.push(problem("attribute_unknown", &[&label(name), about.as_ref().map_or("", |a| a[0].as_str())], line, true, format!("the objects have no attribute {}", label(name))));
                    continue;
                }
                let Some(value) = value else { continue };
                let simple: Vec<_> = slots.iter().filter_map(|s| kind_of(&s.declared)).collect();
                match simple.first() {
                    Some((type_name, s)) => written(value, *s, line, type_name, &mut out),
                    None => out.push(problem("value_of_object", &[&label(name)], line, true, format!("the attribute {} holds an object or a list, which has no value to compare", label(name)))),
                }
            }
            Facet::Property { value, data_type: Some(t), .. } => match simple_of(schema, t) {
                None => out.push(problem("unknown_type", &[t], line, true, format!("there is no type of a value {t}"))),
                Some(s) => {
                    if let Some(value) = value {
                        written(value, s, line, t, &mut out);
                    }
                }
            },
            _ => {}
        }
    }
    out
}

/// The problems of a specification: what no release that it is for can meet is fatal, what only one of them cannot is told
/// with its name.
fn problems_of(spec: &Spec, model: &str) -> Vec<Problem> {
    let mut out = spec.problems.clone();
    let versions: Vec<(&str, &'static Schema)> = spec.versions.iter().filter_map(|v| Some((v.as_str(), release(v)?))).collect();
    let versions = if versions.is_empty() { release(model).map(|s| vec![(model, s)]).unwrap_or_default() } else { versions };
    let per: Vec<(&str, Vec<Problem>)> = versions.iter().map(|(v, s)| (*v, audit(spec, s))).collect();
    let everywhere = |p: &Problem| per.iter().all(|(_, all)| all.contains(p));
    for (v, all) in &per {
        for p in all {
            if everywhere(p) {
                if !out.contains(p) {
                    out.push(p.clone());
                }
            } else {
                let mut p = Problem { fatal: false, msg: format!("{} (in {v})", p.msg), ..p.clone() };
                p.args.push(v.to_string());
                out.push(p);
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------- the operation

fn relation_name(r: Relation) -> &'static str {
    match r {
        Relation::Aggregates => "aggregates",
        Relation::Group => "group",
        Relation::Contained => "contained",
        Relation::Nests => "nests",
        Relation::Opening => "opening",
    }
}

/// A facet for the reply: `kind` and what it asks for; `classes` are the names of its classes as people read them.
fn told_facet(f: &Facet, schema: &Schema) -> J {
    let entity = |e: &EntityFacet, kind: &str| {
        let pretty = |n: &str| schema.entity(n).map(|e| e.name.clone()).or_else(|| schema.entity(&format!("{n}TYPE")).map(|e| e.name.trim_end_matches("Type").to_string())).unwrap_or_else(|| n.to_string());
        let mut out = json!({"kind": kind, "class": e.name.json()});
        if let Some(all) = e.name.values() {
            out["classes"] = all.into_iter().map(pretty).collect();
        }
        if let Some(p) = &e.predefined {
            out["predefined"] = p.json();
        }
        out
    };
    let mut out = match f {
        Facet::Entity(e) => return entity(e, "class"),
        Facet::PartOf { relation, whole } => {
            let mut out = entity(whole, "part_of");
            out["relation"] = json!(relation.map(relation_name));
            return out;
        }
        Facet::Attribute { name, .. } => json!({"kind": "attribute", "name": name.json()}),
        Facet::Classification { system, .. } => json!({"kind": "classification", "system": system.json()}),
        Facet::Property { set, name, data_type, .. } => json!({"kind": "property", "set": set.json(), "name": name.json(), "type": data_type}),
        Facet::Material { .. } => json!({"kind": "material"}),
    };
    if let Facet::Attribute { value: Some(v), .. } | Facet::Classification { value: Some(v), .. } | Facet::Property { value: Some(v), .. } | Facet::Material { value: Some(v) } = f {
        out["value"] = v.json();
    }
    if let Facet::Property { data_type: Some(t), value: Some(_), .. } = f {
        if let Some(u) = unit_type_of(SchemaVersion::Ifc4x3, t).map(|u| sign(&u).trim()).filter(|s| !s.is_empty()) {
            out["unit"] = json!(u);
        }
    }
    out
}

fn told_problem(p: &Problem) -> J {
    json!({"code": p.code, "args": p.args, "line": p.line, "msg": p.msg, "fatal": p.fatal})
}

/// Whether an object meets a requirement; else why it does not.
fn meets(look: &Look, id: EntityId, r: &Requirement) -> Result<(), Why> {
    let v = look.check(id, &r.facet);
    match r.cardinality {
        Cardinality::Required => v.map(|_| ()),
        Cardinality::Optional => match v {
            Err(w) if !w.absent => Err(w),
            _ => Ok(()),
        },
        Cardinality::Prohibited => match v {
            Ok(found) => Err(no("prohibited", &[], Some(found).filter(|f| !f.is_empty()))),
            // what must not be there at all must not be there empty either
            Err(w) if w.empty && !w.absent && !matches!(&r.facet, Facet::Attribute { value: Some(_), .. } | Facet::Property { value: Some(_), .. } | Facet::Classification { .. }) => Err(no("prohibited", &[], None)),
            Err(_) => Ok(()),
        },
    }
}

fn msg(w: &Why) -> String {
    let a = |i: usize| w.args.get(i).map(String::as_str).unwrap_or_default();
    let found = w.found.as_deref();
    let has = found.map_or(String::new(), |f| format!(", it is \"{f}\""));
    match w.code {
        "class" => format!("the class is {}", found.unwrap_or("?")),
        "predefined" => format!("the predefined type is {}", found.unwrap_or("not set")),
        "attribute_unknown" => format!("this class has no attribute {}", a(0)),
        "no_attribute" => format!("{} is not set", a(0)),
        "empty_attribute" => format!("{} is empty", a(0)),
        "attribute_value" => format!("{} is another{has}", a(0)),
        "no_set" => format!("there is no property set {}", a(0)),
        "no_property" => format!("the set {} has no property {}", a(0), a(1)),
        "no_value" | "empty_property" => format!("{}.{} has no value", a(0), a(1)),
        "property_kind" => format!("{}.{} is a {} property, which IDS cannot check", a(0), a(1), found.unwrap_or("complex")),
        "data_type" => format!("{}.{} is of another type{has}", a(0), a(1)),
        "property_value" => format!("{}.{} has another value{has}", a(0), a(1)),
        "no_classification" => format!("it is not classified by {}", a(0)),
        "classification_value" => format!("the class in {} is another{has}", a(0)),
        "no_material" => "it has no material".into(),
        "material_value" => format!("the material is another{has}"),
        "not_part_of" => format!("it is not a part of {}{}", a(0), found.map_or(String::new(), |f| format!(", but of {f}"))),
        _ => format!("it must not have this{has}"),
    }
}

/// `bytes`: the file of requirements, when it is not in the request itself (`text`).
pub(super) fn op_ids_check(m: &Model, schema: &Schema, token: &str, v: &J, bytes: Option<&[u8]>) -> Result<J, ApiErr> {
    let Some(bytes) = bytes.or_else(|| v.get("text").and_then(|x| x.as_str()).map(str::as_bytes)) else {
        return Err(Refusal::bad("param_missing", "ids_check needs \"text\" (the content of an .ids file) or \"ids\" ({\"file\"}: its name in the API directory)").param("text").into());
    };
    let file = ids::read(bytes).map_err(|p| -> ApiErr { Refusal::bad("not_ids", p.msg.clone()).param("text").into() })?;
    let only: Option<Vec<usize>> = v.get("only").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect());
    let limit = v.get("limit").and_then(|x| x.as_u64()).map_or(LIMIT, |x| x as usize);
    let look = Look::new(m, schema);
    let model = if token.starts_with("IFC4X3") { "IFC4X3_ADD2" } else { token };

    let mut counts: BTreeMap<&str, usize> = ["pass", "fail", "invalid", "not_applicable"].into_iter().map(|k| (k, 0)).collect();
    let (mut checks, mut failed_checks) = (0usize, 0usize);
    let mut elements: BTreeSet<EntityId> = BTreeSet::new();
    let mut failing: BTreeSet<EntityId> = BTreeSet::new();
    let mut specs = Vec::new();
    for (index, spec) in file.specs.iter().enumerate() {
        if only.as_ref().is_some_and(|o| !o.contains(&index)) {
            continue;
        }
        let mut problems = problems_of(spec, model);
        let fatal = problems.iter().any(|p| p.fatal);
        if !spec.versions.is_empty() && !spec.versions.iter().any(|v| v == model) {
            problems.push(problem("other_version", &[&spec.versions.join(", "), model], spec.line, false, format!("the specification is written for {}, the model is {model}", spec.versions.join(", "))));
        }
        let about = look.applicable(spec);
        let mut bad: BTreeSet<EntityId> = BTreeSet::new();
        let mut requirements = Vec::new();
        for (ri, r) in spec.requires.iter().enumerate() {
            let mut out = json!({
                "index": ri,
                "cardinality": match r.cardinality { Cardinality::Required => "required", Cardinality::Optional => "optional", Cardinality::Prohibited => "prohibited" },
                "wants": told_facet(&r.facet, schema),
                "instructions": r.instructions,
            });
            if !fatal && spec.occurs != Occurs::Prohibited {
                let mut groups: Vec<(Why, Vec<EntityId>)> = Vec::new();
                let mut by: HashMap<(&'static str, Vec<String>, Option<String>), usize> = HashMap::new();
                for id in &about {
                    let Err(why) = meets(&look, *id, r) else { continue };
                    let at = *by.entry((why.code, why.args.clone(), why.found.clone())).or_insert_with(|| {
                        groups.push((why, Vec::new()));
                        groups.len() - 1
                    });
                    groups[at].1.push(*id);
                }
                // the largest group first: it is the one repair that helps most
                groups.sort_by_key(|g| std::cmp::Reverse(g.1.len()));
                let failed: usize = groups.iter().map(|g| g.1.len()).sum();
                bad.extend(groups.iter().flat_map(|g| g.1.iter().copied()));
                checks += about.len();
                failed_checks += failed;
                out["passed"] = json!(about.len() - failed);
                out["failed"] = json!(failed);
                out["groups"] = groups
                    .iter()
                    .map(|(w, ids)| {
                        let mut g = json!({"reason": w.code, "args": w.args, "found": w.found, "msg": msg(w), "n": ids.len(), "items": ids.iter().take(limit).map(|id| look.told(*id)).collect::<Vec<_>>()});
                        if r.cardinality != Cardinality::Prohibited {
                            if let Some(fix) = look.repair(&r.facet, w) {
                                g["fix"] = fix;
                            }
                        }
                        g
                    })
                    .collect();
            }
            requirements.push(out);
        }
        if spec.occurs == Occurs::Prohibited {
            bad.extend(&about);
        }
        let status = if fatal {
            "invalid"
        } else if about.is_empty() && spec.occurs != Occurs::Required {
            "not_applicable"
        } else if bad.is_empty() && !about.is_empty() {
            "pass"
        } else {
            "fail"
        };
        *counts.get_mut(status).expect("it is one of them") += 1;
        if !fatal {
            elements.extend(&about);
            failing.extend(&bad);
        }
        let mut out = json!({
            "index": index,
            "name": spec.name,
            "identifier": spec.identifier,
            "description": spec.description,
            "instructions": spec.instructions,
            "requires_description": spec.requires_description,
            "versions": spec.versions,
            "occurs": match spec.occurs { Occurs::Required => "required", Occurs::Optional => "optional", Occurs::Prohibited => "prohibited" },
            "status": status,
            "applicable": about.len(),
            "passed": about.len() - bad.len(),
            "failed": bad.len(),
            "applies": spec.applies.iter().map(|f| told_facet(f, schema)).collect::<Vec<_>>(),
            "problems": problems.iter().map(told_problem).collect::<Vec<_>>(),
            "requirements": requirements,
        });
        // what should not be there at all, and there is something
        if spec.occurs == Occurs::Prohibited && !about.is_empty() {
            out["unwanted"] = about.iter().take(limit).map(|id| look.told(*id)).collect();
        }
        specs.push(out);
    }
    let status = if counts["fail"] > 0 { "fail" } else if counts["invalid"] > 0 { "invalid" } else { "pass" };
    Ok(json!({
        "status": status,
        "schema": model,
        "info": {
            "title": file.title, "copyright": file.copyright, "version": file.version, "description": file.description,
            "author": file.author, "date": file.date, "purpose": file.purpose, "milestone": file.milestone,
        },
        "problems": file.problems.iter().map(told_problem).collect::<Vec<_>>(),
        "counts": {
            "specs": specs.len(), "passed": counts["pass"], "failed": counts["fail"], "invalid": counts["invalid"], "not_applicable": counts["not_applicable"],
            "checks": checks, "checks_failed": failed_checks, "elements": elements.len(), "elements_failed": failing.len(),
        },
        "specs": specs,
    }))
}
