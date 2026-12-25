// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What the look of a model on the screen can be chosen by: its storeys and the kinds of its elements ([`IfcDoc::look_groups`]),
//! the properties and quantities written in it (`color_options`) and the numbers of one of them for every element, or a
//! size measured as the bill of quantities measures it ([`IfcDoc::look_numbers`]).
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ifc::properties::{project_unit_for, unit, Scalar, Source, UnitKind};

use super::ifc_takeoff::{Reader, KINDS};
use super::*;
use crate::scale;
use crate::view::{is_no_thing, Groups, Numbers};

/// The sizes that `color_by: "measure:..."` knows; what an element of the bill of quantities has of them it is coloured by.
pub(super) const MEASURES: &[&str] = &["length", "area", "volume", "thickness", "width", "height", "diameter"];

/// More different values than this are only counted as many.
const MANY: usize = 100;

/// One value of a property or a quantity.
struct Found<'a> {
    set: &'a str,
    name: &'a str,
    /// The value belongs to the element itself, not to its type.
    own: bool,
    value: What<'a>,
}

enum What<'a> {
    Number { x: f64, measure: Option<&'a str>, unit: Option<EntityId> },
    Text(&'a str),
    Flag(bool),
    /// A list, a table, a range: no one value.
    More,
}

impl Found<'_> {
    /// Whether this is what `of` names: `Set.Name`, or `*.Name` for the property of any set.
    fn is(&self, of: &str) -> bool {
        of.strip_prefix("*.") == Some(self.name) || of.strip_prefix(self.set).and_then(|rest| rest.strip_prefix('.')) == Some(self.name)
    }
}

/// What a number is, once per measure and unit of its own: the factor to metres, and the sign.
type Signs = HashMap<(String, Option<EntityId>), (f64, String)>;

impl IfcDoc {
    /// Every property and quantity of an element, its own ones first.
    fn values_of(&self, id: EntityId) -> Vec<Found<'_>> {
        let mut out = Vec::new();
        let props = self.props.get_or_init(|| Arc::new(resolved_properties(&self.model).0));
        for r in props.get(&id).into_iter().flatten() {
            let Some(set) = r.set.name.as_deref() else { continue };
            for p in &r.set.properties {
                let Some(name) = p.name.as_deref() else { continue };
                let value = match &p.value {
                    PropertyValue::Single { value: None, .. } => continue,
                    PropertyValue::Single { value: Some(v), unit } => match &v.scalar {
                        Scalar::Real(x) => What::Number { x: *x, measure: v.measure.as_deref(), unit: *unit },
                        Scalar::Integer(x) => What::Number { x: *x as f64, measure: v.measure.as_deref(), unit: *unit },
                        Scalar::Text(t) | Scalar::Enum(t) | Scalar::Binary(t) => What::Text(t),
                        Scalar::Bool(b) => What::Flag(*b),
                        Scalar::LogicalUnknown => continue,
                    },
                    PropertyValue::Enumerated { values, .. } => match &values[..] {
                        [] => continue,
                        [one] => one.scalar.as_str().map_or(What::More, What::Text),
                        _ => What::More,
                    },
                    _ => What::More,
                };
                out.push(Found { set, name, own: matches!(r.source, Source::Occurrence), value });
            }
        }
        let quants = self.quants.get_or_init(|| Arc::new(resolved_quantities(&self.model).0));
        for r in quants.get(&id).into_iter().flatten() {
            let Some(set) = r.set.name.as_deref() else { continue };
            for q in &r.set.quantities {
                let Quantity::Simple { name: Some(name), kind, value, unit, .. } = q else { continue };
                let measure = match format!("{kind:?}").as_str() {
                    "Length" => "IFCLENGTHMEASURE",
                    "Area" => "IFCAREAMEASURE",
                    "Volume" => "IFCVOLUMEMEASURE",
                    "Weight" => "IFCMASSMEASURE",
                    "Time" => "IFCTIMEMEASURE",
                    _ => "IFCCOUNTMEASURE",
                };
                let value = What::Number { x: *value, measure: Some(measure), unit: *unit };
                out.push(Found { set, name, own: matches!(r.source, Source::Occurrence), value });
            }
        }
        out.sort_by_key(|f| !f.own);
        out
    }

    /// The factor and the sign of a number: lengths, areas and volumes in metres whatever the file writes them in, the
    /// others in the unit of the file.
    fn sign_of<'s>(&self, signs: &'s mut Signs, measure: Option<&str>, own: Option<EntityId>) -> &'s (f64, String) {
        let kind = measure.map(unit_type_of).unwrap_or_default();
        signs.entry((kind.clone(), own)).or_insert_with(|| {
            let u = own.and_then(|id| unit(&self.model, id)).or_else(|| project_unit_for(&self.model, &kind).map(|(_, u)| u));
            let kind = u.as_ref().and_then(|u| u.unit_type()).map(str::to_string).unwrap_or(kind);
            let Some(u) = u else { return (1.0, String::new()) };
            match (kind.as_str(), to_si(&self.model, &u)) {
                ("LENGTHUNIT", Some(k)) => (k, "m".into()),
                ("AREAUNIT", Some(k)) => (k, "m²".into()),
                ("VOLUMEUNIT", Some(k)) => (k, "m³".into()),
                _ => (1.0, sign(&self.model, &u, 0)),
            }
        })
    }

    pub(super) fn look_numbers(&self, of: &str, measure: bool) -> Result<Numbers, ApiErr> {
        let infos = &self.render_scene().infos;
        if measure {
            if !MEASURES.contains(&of) {
                return Err(err("bad_args", format!("color_by measure: {of:?} is none of {}", MEASURES.join(", "))));
            }
            let r = Reader::new(&self.model, self.schema, true)?;
            let values = infos.iter().map(|i| r.measured(EntityId(i.entity), of)).collect();
            let unit = match of {
                "area" => "m²",
                "volume" => "m³",
                _ => "m",
            };
            return Ok(Numbers { values, unit: unit.into(), ..Numbers::default() });
        }
        let mut out = Numbers::default();
        let mut signs = Signs::new();
        let mut units: HashSet<String> = HashSet::new();
        let mut found = false;
        for info in infos {
            let mut value = None;
            if let Some(f) = self.values_of(EntityId(info.entity)).into_iter().find(|f| f.is(of)) {
                found = true;
                match f.value {
                    What::Number { x, measure, unit } => {
                        let (k, s) = self.sign_of(&mut signs, measure, unit);
                        units.insert(s.clone());
                        value = Some(x * k).filter(|x| x.is_finite());
                    }
                    What::Text(t) => match number_in(t) {
                        Some(x) => {
                            out.written += 1;
                            value = Some(x);
                        }
                        None => out.other += 1,
                    },
                    What::Flag(_) | What::More => out.other += 1,
                }
            }
            out.values.push(value);
        }
        if !found && !of.starts_with("*.") {
            // no set of that name: an attribute, or a path of the selector language
            let path = ifc::selector::ValuePath::parse(of).map_err(|e| err("bad_args", format!("property path {of:?}: {e}")))?;
            let index = SelectorIndex::new(&self.model, self.schema);
            out.values.clear();
            for info in infos {
                out.values.push(match index.value(EntityId(info.entity), &path) {
                    Ok(ifc::selector::SelectedValue::Real(x)) => Some(x),
                    Ok(ifc::selector::SelectedValue::Integer(x)) => Some(x as f64),
                    Ok(ifc::selector::SelectedValue::Null) | Err(_) => None,
                    Ok(_) => {
                        out.other += 1;
                        None
                    }
                });
            }
        }
        if let (1, Some(one)) = (units.len(), units.into_iter().next()) {
            out.unit = one;
        }
        Ok(out)
    }

    /// The texts of a property whose name is no path of the selector language (`Set (new).Mark no.`), or that is looked
    /// for in every set (`*.Mark`).
    pub(super) fn look_texts(&self, of: &str) -> Option<Vec<Option<String>>> {
        let text = |v: What| match v {
            What::Number { x, .. } => Some(scale::text(x)),
            What::Text(t) => Some(t.to_string()),
            What::Flag(b) => Some(if b { "TRUE" } else { "FALSE" }.to_string()),
            What::More => None,
        };
        let of: Vec<Option<String>> =
            self.render_scene().infos.iter().map(|i| self.values_of(EntityId(i.entity)).into_iter().find(|f| f.is(of)).and_then(|f| text(f.value))).collect();
        of.iter().any(Option::is_some).then_some(of)
    }

    /// `color_options`: what there is to colour a model by.
    pub(super) fn look_options(&self) -> Value {
        #[derive(Default)]
        struct Seen {
            count: usize,
            numbers: usize,
            written: usize,
            range: Option<(f64, f64)>,
            units: HashSet<String>,
            values: HashSet<String>,
            sets: HashSet<String>,
        }
        // under "*" the property of any set: programs write one and the same thing into a set per class
        let mut all: BTreeMap<(String, String), Seen> = BTreeMap::new();
        let mut signs = Signs::new();
        for info in self.render_scene().infos.iter().filter(|i| !is_no_thing(&i.class)) {
            let mut done: HashSet<(&str, &str)> = HashSet::new();
            for f in self.values_of(EntityId(info.entity)) {
                let mut number = None;
                let mut unit = None;
                let (text, typed) = match f.value {
                    What::More => continue,
                    What::Number { x, measure, unit: own } => {
                        let (k, sign) = self.sign_of(&mut signs, measure, own);
                        unit = Some(sign.clone());
                        number = Some(x * k);
                        (scale::text(x * k), true)
                    }
                    What::Text(t) if t.trim().is_empty() => continue,
                    What::Text(t) => {
                        number = number_in(t);
                        (t.to_string(), false)
                    }
                    What::Flag(b) => (b.to_string(), false),
                };
                for set in [f.set, "*"] {
                    if !done.insert((set, f.name)) {
                        continue;
                    }
                    let s = all.entry((set.to_string(), f.name.to_string())).or_default();
                    s.count += 1;
                    s.numbers += typed as usize;
                    s.written += (!typed && number.is_some()) as usize;
                    s.units.extend(unit.clone());
                    s.sets.insert(f.set.to_string());
                    if let Some(x) = number.filter(|x| x.is_finite()) {
                        s.range = Some(s.range.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
                    }
                    if s.values.len() <= MANY {
                        s.values.insert(text.clone());
                    }
                }
            }
        }
        let list: Vec<Value> = all
            .into_iter()
            .filter(|((set, _), s)| set != "*" || s.sets.len() > 1)
            .map(|((set, name), s)| {
                let use_of_strength = scale::is_use_of_strength(&name) && s.numbers + s.written == s.count;
                let numbers = s.numbers == s.count || use_of_strength;
                let mut one = json!({
                    "path": format!("{set}.{name}"), "set": set, "name": name, "count": s.count, "numbers": numbers, "distinct": s.values.len().min(MANY),
                });
                if let (true, Some((lo, hi))) = (numbers, s.range) {
                    one["min"] = json!(lo);
                    one["max"] = json!(hi);
                    one["unit"] = json!(if s.units.len() == 1 { s.units.into_iter().next() } else { None }.unwrap_or_default());
                }
                if use_of_strength {
                    one["use_of_strength"] = json!(true);
                }
                if set == "*" {
                    one["sets"] = json!(s.sets.len());
                }
                one
            })
            .collect();
        json!({"total": list.len(), "properties": list, "measures": MEASURES})
    }

    /// The storeys from the lowest, all of them, and the kinds that the model has, in the order of the bill of quantities.
    pub(super) fn look_groups(&self) -> Result<Groups, ApiErr> {
        let infos = &self.render_scene().infos;
        let r = Reader::new(&self.model, self.schema, false)?;
        let mut g = Groups { by: "kind", ..Groups::default() };
        for (elevation, id) in self.storey_list() {
            g.storeys.open(&id.0.to_string(), json!({"name": self.name_of(id), "guid": self.guid_of(id), "elevation": elevation}));
        }
        let mut kinds: Vec<(&str, String)> = Vec::with_capacity(infos.len());
        for info in infos {
            let id = EntityId(info.entity);
            match r.storey(id) {
                Some(s) => g.storeys.put(&s.0.to_string(), || json!({"name": self.name_of(s), "guid": self.guid_of(s), "elevation": null})),
                None => g.storeys.skip(),
            }
            let kind = r.shown_as(id);
            kinds.push((kind, if kind == "other" { info.class.clone() } else { String::new() }));
        }
        for kind in KINDS {
            let classes: BTreeSet<&String> = kinds.iter().filter(|(k, _)| k == kind).map(|(_, c)| c).collect();
            for class in classes {
                let row = if class.is_empty() { json!({"kind": kind}) } else { json!({"kind": kind, "class": class}) };
                g.kinds.open(&format!("{kind} {class}"), row);
            }
        }
        for (kind, class) in &kinds {
            g.kinds.put(&format!("{kind} {class}"), || json!({"kind": kind}));
        }
        Ok(g)
    }
}

/// A number that a program wrote as a text: `0.85`, `0,85`.
fn number_in(t: &str) -> Option<f64> {
    let t = t.trim();
    let plain = t.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') && t.ends_with(|c: char| c.is_ascii_digit());
    plain.then(|| t.replace(',', ".").parse::<f64>().ok()).flatten().filter(|x| x.is_finite())
}

/// `IFCPOSITIVELENGTHMEASURE` is measured in the `LENGTHUNIT` of the project, and so on.
fn unit_type_of(measure: &str) -> String {
    let m = measure.to_ascii_uppercase();
    let m = m.strip_prefix("IFC").unwrap_or(&m);
    let m = m.strip_suffix("MEASURE").unwrap_or(m);
    let m = ["NONNEGATIVE", "POSITIVE"].iter().find_map(|p| m.strip_prefix(p)).unwrap_or(m);
    format!("{m}UNIT")
}

/// What one of a unit is in metres (squared, cubed) or in the SI unit without a prefix.
pub(super) fn to_si(m: &Model, u: &UnitKind) -> Option<f64> {
    match u {
        UnitKind::Si { .. } => u.si_scale(),
        UnitKind::Conversion { factor: Some(k), factor_unit: Some(of), .. } => match unit(m, *of)? {
            of @ UnitKind::Si { .. } => Some(k * of.si_scale()?),
            _ => None,
        },
        _ => None,
    }
}

fn sign(m: &Model, u: &UnitKind, depth: usize) -> String {
    match u {
        UnitKind::Si { name, prefix, .. } => {
            let (own, power) = match &**name {
                "METRE" => ("m", ""),
                "SQUARE_METRE" => ("m", "²"),
                "CUBIC_METRE" => ("m", "³"),
                "GRAM" => ("g", ""),
                "SECOND" => ("s", ""),
                "NEWTON" => ("N", ""),
                "PASCAL" => ("Pa", ""),
                "JOULE" => ("J", ""),
                "WATT" => ("W", ""),
                "KELVIN" => ("K", ""),
                "DEGREE_CELSIUS" => ("°C", ""),
                "RADIAN" => ("rad", ""),
                "AMPERE" => ("A", ""),
                "VOLT" => ("V", ""),
                "HERTZ" => ("Hz", ""),
                "LUMEN" => ("lm", ""),
                "LUX" => ("lx", ""),
                "CANDELA" => ("cd", ""),
                _ => return String::new(),
            };
            let p = match prefix.as_deref() {
                None => "",
                Some("GIGA") => "G",
                Some("MEGA") => "M",
                Some("KILO") => "k",
                Some("HECTO") => "h",
                Some("DECI") => "d",
                Some("CENTI") => "c",
                Some("MILLI") => "m",
                Some("MICRO") => "µ",
                Some(_) => return String::new(),
            };
            format!("{p}{own}{power}")
        }
        UnitKind::Conversion { name: Some(n), .. } => match n.to_ascii_uppercase().as_str() {
            "DEGREE" => "°".into(),
            _ => n.to_lowercase(),
        },
        UnitKind::Derived { elements, .. } if depth == 0 => {
            // kN·m, W/(m²·K): what is multiplied, then what it is divided by
            let part = |up: bool| -> Option<Vec<String>> {
                let of = elements.iter().filter(|(_, e)| (*e > 0) == up && *e != 0);
                of.map(|(id, e)| {
                    let s = unit(m, *id).map(|u| sign(m, &u, 1)).filter(|s| !s.is_empty())?;
                    Some(match e.abs() {
                        1 => s,
                        2 => format!("{s}²"),
                        3 => format!("{s}³"),
                        4 => format!("{s}⁴"),
                        n => format!("{s}^{n}"),
                    })
                })
                .collect()
            };
            match (part(true), part(false)) {
                (Some(a), Some(b)) if b.is_empty() => a.join("·"),
                (Some(a), Some(b)) => {
                    let a = if a.is_empty() { "1".to_string() } else { a.join("·") };
                    if b.len() == 1 { format!("{a}/{}", b[0]) } else { format!("{a}/({})", b.join("·")) }
                }
                _ => String::new(),
            }
        }
        _ => String::new(),
    }
}
