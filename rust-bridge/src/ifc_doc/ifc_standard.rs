// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The standard property sets and quantity sets of IFC (`Pset_*`, `Qto_*`) for IFC2X3, IFC4 and IFC4X3: for each set
//! the classes it applies to and its properties with their kind (a single value, one of a list of values, a range, a
//! list, a quantity) and value type. `assets/ifc_standard_sets.bin` (zlib, JSON) holds them; IFC2X3 takes the quantity
//! sets of IFC4, which other programs write in IFC2X3 files too.
//!
//! [`put`] writes one value of a standard set on an element: into the set the element has, as a new property, as a
//! new set, or into a copy when the set is shared with other elements (they keep theirs). The value is checked against
//! the set: the property must be in it, the set must apply to the class, an enumerated value must be one of its values.
use std::collections::HashMap;
use std::sync::OnceLock;

use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::named;
use super::ifc_edit::{bad, cascade_remove, collect_garbage, is_a, prop_value, Touched, IV};
use super::ifc_mep::{attr, attr_ref, attr_refs, batch, made, name_of};
use super::*;
use crate::refusal::Refusal;

static DATA: &[u8] = include_bytes!("../../assets/ifc_standard_sets.bin");

/// The kind of a property of a standard set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Single,
    Enumerated,
    Bounded,
    List,
    Table,
    Reference,
    Complex,
    Length,
    Area,
    Volume,
    Count,
    Weight,
    Time,
}

impl Kind {
    fn of(code: &str) -> Kind {
        match code {
            "s" => Kind::Single,
            "e" => Kind::Enumerated,
            "b" => Kind::Bounded,
            "l" => Kind::List,
            "t" => Kind::Table,
            "r" => Kind::Reference,
            "QL" => Kind::Length,
            "QA" => Kind::Area,
            "QV" => Kind::Volume,
            "QC" => Kind::Count,
            "QW" => Kind::Weight,
            "QT" => Kind::Time,
            _ => Kind::Complex,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Single => "single",
            Kind::Enumerated => "enumerated",
            Kind::Bounded => "bounded",
            Kind::List => "list",
            Kind::Table => "table",
            Kind::Reference => "reference",
            Kind::Complex => "complex",
            Kind::Length => "length",
            Kind::Area => "area",
            Kind::Volume => "volume",
            Kind::Count => "count",
            Kind::Weight => "weight",
            Kind::Time => "time",
        }
    }

    /// The entity of a quantity and the attribute of its value.
    fn quantity_entity(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Kind::Length => ("IfcQuantityLength", "LengthValue"),
            Kind::Area => ("IfcQuantityArea", "AreaValue"),
            Kind::Volume => ("IfcQuantityVolume", "VolumeValue"),
            Kind::Count => ("IfcQuantityCount", "CountValue"),
            Kind::Weight => ("IfcQuantityWeight", "WeightValue"),
            Kind::Time => ("IfcQuantityTime", "TimeValue"),
            _ => return None,
        })
    }
}

#[derive(Debug)]
pub(super) struct PropDef {
    pub name: String,
    pub kind: Kind,
    /// The value type (`IfcLabel`, `IfcBoolean`, `IfcPositiveLengthMeasure` ...); empty for quantities.
    pub measure: String,
    /// The allowed values of an enumerated property.
    pub values: Vec<String>,
}

#[derive(Debug)]
pub(super) struct SetDef {
    pub name: String,
    /// `O` occurrence, `T` type only, `TO` type with override by the occurrence, `P` performance.
    pub template: String,
    /// The classes (and predefined types) it applies to.
    pub applies: Vec<(String, Option<String>)>,
    pub props: Vec<PropDef>,
}

impl SetDef {
    pub fn prop(&self, name: &str) -> Option<&PropDef> {
        self.props.iter().find(|p| p.name == name).or_else(|| self.props.iter().find(|p| p.name.eq_ignore_ascii_case(name)))
    }

    pub fn quantities(&self) -> bool {
        self.name.starts_with("Qto_")
    }
}

fn all() -> &'static HashMap<String, Vec<SetDef>> {
    static D: OnceLock<HashMap<String, Vec<SetDef>>> = OnceLock::new();
    D.get_or_init(|| {
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(DATA).expect("the standard sets are built in");
        let j: J = serde_json::from_slice(&raw).expect("the standard sets are JSON");
        let mut out = HashMap::new();
        for (edition, sets) in j.as_object().into_iter().flatten() {
            let list: Vec<SetDef> = sets
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| SetDef {
                    name: s[0].as_str().unwrap_or("").to_string(),
                    template: s[1].as_str().unwrap_or("").to_string(),
                    applies: s[2]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a.as_str())
                        // `IfcDistributionPort/PIPE` names a predefined type; IFC2X3 writes the domain first
                        // (`IFCSHAREDBLDGELEMENTS/IfcWall`)
                        .map(|a| match a.split_once('/') {
                            Some((d, c)) if !d.chars().any(|x| x.is_ascii_lowercase()) => (c.to_string(), None),
                            Some((c, p)) => (c.to_string(), Some(p.to_string())),
                            None => (a.to_string(), None),
                        })
                        .collect(),
                    props: s[3]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|p| PropDef {
                            name: p[0].as_str().unwrap_or("").to_string(),
                            kind: Kind::of(p[1].as_str().unwrap_or("")),
                            measure: p[2].as_str().unwrap_or("").to_string(),
                            values: p.get(3).and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect(),
                        })
                        .collect(),
                })
                .collect();
            out.insert(edition.clone(), list);
        }
        out
    })
}

/// The edition of the standard sets for a schema.
pub(super) fn edition(schema: &Schema) -> &'static str {
    let n = schema.name().to_ascii_uppercase();
    if n.starts_with("IFC2X3") {
        "IFC2X3"
    } else if n.starts_with("IFC4X3") {
        "IFC4X3"
    } else {
        "IFC4"
    }
}

/// A standard set by its name, for the schema of a model.
pub(super) fn set_def(schema: &Schema, name: &str) -> Option<&'static SetDef> {
    let find = |ed: &str| all().get(ed).and_then(|v| v.iter().find(|s| s.name == name));
    let ed = edition(schema);
    find(ed).or_else(|| if ed == "IFC2X3" && name.starts_with("Qto_") { find("IFC4") } else { None })
}

/// Whether a standard set applies to an element (its class or a supertype, and its predefined type when the set
/// names one).
pub(super) fn applies(m: &Model, schema: &Schema, set: &SetDef, id: EntityId) -> bool {
    if set.applies.is_empty() {
        return true;
    }
    set.applies.iter().any(|(class, pre)| {
        schema.entity(class).is_some()
            && is_a(m, schema, id, class)
            && pre.as_ref().is_none_or(|p| match attr(m, schema, id, "PredefinedType").and_then(|v| v.as_text().map(str::to_string)) {
                Some(t) => t.eq_ignore_ascii_case(p) || t.eq_ignore_ascii_case("USERDEFINED"),
                None => true,
            })
    })
}

/// The standard sets that apply to an element, as the reply of `standard_sets`.
pub(super) fn sets_for(m: &Model, schema: &Schema, id: EntityId) -> Vec<J> {
    let mut seen = std::collections::HashSet::new();
    let ed = edition(schema);
    let mut list: Vec<&SetDef> = all().get(ed).into_iter().flatten().filter(|s| applies(m, schema, s, id)).collect();
    if ed == "IFC2X3" {
        list.extend(all().get("IFC4").into_iter().flatten().filter(|s| s.quantities() && applies(m, schema, s, id)));
    }
    list.into_iter()
        .filter(|s| seen.insert(s.name.clone()))
        .map(|s| {
            json!({
                "name": s.name,
                "template": s.template,
                "properties": s.props.iter().map(|p| {
                    let mut v = json!({"name": p.name, "kind": p.kind.name()});
                    if !p.measure.is_empty() { v["type"] = json!(p.measure); }
                    if !p.values.is_empty() { v["values"] = json!(p.values); }
                    v
                }).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// The `Name` of a property, a quantity or an enumeration (not rooted entities: `name_of` reads those).
fn pname(m: &Model, schema: &Schema, id: EntityId) -> Option<String> {
    attr(m, schema, id, "Name").and_then(|v| v.as_text().map(str::to_string))
}

/// The element's own sets of that name: (relationship, set).
fn own_sets(m: &Model, schema: &Schema, id: EntityId, set: &str) -> Vec<(EntityId, EntityId)> {
    let mut out = Vec::new();
    for r in m.reverse_index().referrers(id).iter().map(|r| r.from).collect::<Vec<_>>() {
        if !m.get(r).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCRELDEFINESBYPROPERTIES")) {
            continue;
        }
        for s in attr_refs(m, schema, r, "RelatingPropertyDefinition") {
            if name_of(m, schema, s).as_deref() == Some(set) {
                out.push((r, s));
            }
        }
        if let Some(s) = attr_ref(m, schema, r, "RelatingPropertyDefinition") {
            if name_of(m, schema, s).as_deref() == Some(set) && !out.contains(&(r, s)) {
                out.push((r, s));
            }
        }
    }
    out
}

/// How many objects the set serves (relationships and type objects), to know whether a change here is this element's
/// alone.
fn users(m: &Model, schema: &Schema, s: EntityId) -> usize {
    m.reverse_index()
        .referrers(s)
        .iter()
        .map(|r| r.from)
        .map(|u| match m.get(u) {
            Some(e) if e.type_name.eq_ignore_ascii_case("IFCRELDEFINESBYPROPERTIES") => attr_refs(m, schema, u, "RelatedObjects").len(),
            _ => 2,
        })
        .sum()
}

fn owner(m: &Model, schema: &Schema) -> Option<EntityId> {
    if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        super::ifc_author::first_of(m, "IFCOWNERHISTORY")
    } else {
        None
    }
}

/// The new member (property or quantity) for a value, as an authoring op appended to `ops`; its index.
fn member_op(m: &Model, schema: &Schema, ops: &mut Vec<AuthorOp>, p: &PropDef, value: &J, ty: Option<&str>) -> Result<usize, ApiErr> {
    let name = IV::Text(p.name.as_str().into());
    let one = |v: &J| prop_value(v, Some(ty.unwrap_or(if p.measure.is_empty() { "IfcLabel" } else { &p.measure })));
    if let Some((entity, slot)) = p.kind.quantity_entity() {
        let number = value.as_f64().ok_or_else(|| ApiErr::from(Refusal::bad("param_not_number", format!("{} is a quantity: a number", p.name)).param("value")))?;
        let v = IV::Real(number);
        ops.push(AuthorOp::Create { type_name: entity.into(), attributes: named(&[("Name", name), (slot, v)]) });
        return Ok(ops.len() - 1);
    }
    match p.kind {
        Kind::Single => {
            let v = one(value)?;
            ops.push(AuthorOp::Create { type_name: "IfcPropertySingleValue".into(), attributes: named(&[("Name", name), ("NominalValue", v)]) });
        }
        Kind::Enumerated => {
            let asked: Vec<&str> = match value {
                J::String(s) => vec![s.as_str()],
                J::Array(a) => a.iter().filter_map(|x| x.as_str()).collect(),
                _ => vec![],
            };
            if asked.is_empty() {
                return Err(Refusal::bad("param_bad_value", format!("{} takes one of: {}", p.name, p.values.join(", "))).param("value").into());
            }
            let mut picked = Vec::new();
            for a in asked {
                let Some(v) = p.values.iter().find(|v| v.eq_ignore_ascii_case(a)) else {
                    return Err(Refusal::bad("standard_value_unknown", format!("{} takes one of: {}", p.name, p.values.join(", ")))
                        .param("value")
                        .details(json!({"values": p.values}))
                        .into());
                };
                picked.push(v.clone());
            }
            let label = |v: &str| IV::Typed { type_name: "IFCLABEL".into(), value: Box::new(IV::Text(v.into())) };
            // the list of allowed values once per model, by its name
            let enum_name = format!("PEnum_{}", p.name);
            let existing = m.ids_of_type("IFCPROPERTYENUMERATION").iter().copied().find(|e| pname(m, schema, *e).as_deref() == Some(enum_name.as_str()));
            let reference = match existing {
                Some(e) => IV::Ref(e),
                None => {
                    ops.push(AuthorOp::Create {
                        type_name: "IfcPropertyEnumeration".into(),
                        attributes: named(&[("Name", IV::Text(enum_name.as_str().into())), ("EnumerationValues", IV::List(p.values.iter().map(|v| label(v)).collect()))]),
                    });
                    super::ifc_author::r(ops.len() - 1)
                }
            };
            ops.push(AuthorOp::Create {
                type_name: "IfcPropertyEnumeratedValue".into(),
                attributes: named(&[("Name", name), ("EnumerationValues", IV::List(picked.iter().map(|v| label(v)).collect())), ("EnumerationReference", reference)]),
            });
        }
        Kind::Bounded => {
            let lo = value.get("lower").filter(|v| !v.is_null()).map(one).transpose()?;
            let hi = value.get("upper").filter(|v| !v.is_null()).map(one).transpose()?;
            if lo.is_none() && hi.is_none() {
                return Err(Refusal::bad("param_bad_value", format!("{} is a range: a lower and an upper value", p.name)).param("value").into());
            }
            let mut a = named(&[("Name", name)]);
            if let Some(v) = hi {
                a.push(("UpperBoundValue".into(), v));
            }
            if let Some(v) = lo {
                a.push(("LowerBoundValue".into(), v));
            }
            ops.push(AuthorOp::Create { type_name: "IfcPropertyBoundedValue".into(), attributes: a });
        }
        Kind::List => {
            let items = value.as_array().ok_or_else(|| ApiErr::from(Refusal::bad("param_bad_value", format!("{} is a list of values", p.name)).param("value")))?;
            let vals = items.iter().map(&one).collect::<Result<Vec<_>, _>>()?;
            ops.push(AuthorOp::Create { type_name: "IfcPropertyListValue".into(), attributes: named(&[("Name", name), ("ListValues", IV::List(vals))]) });
        }
        _ => {
            return Err(Refusal::new("edit_failed", "standard_property_kind", format!("{} is a {} property: set_prop writes single, enumerated, range and list values and quantities", p.name, p.kind.name()))
                .param("name")
                .into());
        }
    }
    Ok(ops.len() - 1)
}

/// Writes one value of a standard set on an element (`value` null takes it away). See the module.
#[allow(clippy::too_many_arguments)]
pub(super) fn put(m: &mut Model, schema: &'static Schema, id: EntityId, set: &str, name: &str, value: &J, ty: Option<&str>, t: &mut Touched) -> Result<(), ApiErr> {
    let def = set_def(schema, set).ok_or_else(|| {
        ApiErr::from(
            Refusal::new("edit_failed", "standard_set_unknown", format!("{set}: IFC ({}) has no such standard set; a set of one's own takes a name without Pset_ or Qto_", edition(schema)))
                .param("pset"),
        )
    })?;
    let p = def.prop(name).ok_or_else(|| {
        ApiErr::from(
            Refusal::new("edit_failed", "standard_property_unknown", format!("{set} has no property {name}"))
                .param("name")
                .details(json!({"properties": def.props.iter().map(|p| p.name.as_str()).collect::<Vec<_>>()})),
        )
    })?;
    if !applies(m, schema, def, id) {
        return Err(Refusal::new("edit_failed", "standard_set_not_applicable", format!("{set} is not for this element: it is for {}", def.applies.iter().map(|(c, p)| match p { Some(p) => format!("{c} ({p})"), None => c.clone() }).collect::<Vec<_>>().join(", ")))
            .param("pset")
            .into());
    }
    let list_slot = if def.quantities() { "Quantities" } else { "HasProperties" };
    let found = own_sets(m, schema, id, &def.name);
    // a set shared with other objects is copied for this element first: they keep theirs
    let mut target: Option<EntityId> = None;
    if let Some(&(rel, s)) = found.first() {
        if users(m, schema, s) <= 1 {
            target = Some(s);
        } else {
            let entity = if def.quantities() { "IfcElementQuantity" } else { "IfcPropertySet" };
            let members: Vec<IV> = attr_refs(m, schema, s, list_slot).into_iter().map(IV::Ref).collect();
            let mut ops = vec![AuthorOp::Create { type_name: entity.into(), attributes: named(&[("Name", IV::Text(def.name.as_str().into())), (list_slot, IV::List(members))]) }];
            if let Some(o) = owner(m, schema) {
                if let AuthorOp::Create { attributes, .. } = &mut ops[0] {
                    attributes.push(("OwnerHistory".into(), IV::Ref(o)));
                }
            }
            let ids = batch(m, schema, &ops)?;
            let copy = made(&ids, 0)?;
            let related = attr_refs(m, schema, rel, "RelatedObjects");
            if related == vec![id] {
                ifc::set_attribute_by_name(m, schema, rel, "RelatingPropertyDefinition", IV::Ref(copy)).map_err(|e| bad(e.to_string()))?;
            } else {
                let rest: Vec<IV> = related.into_iter().filter(|o| *o != id).map(IV::Ref).collect();
                ifc::set_attribute_by_name(m, schema, rel, "RelatedObjects", IV::List(rest)).map_err(|e| bad(e.to_string()))?;
                relate(m, schema, id, copy)?;
            }
            t.info.insert("unshared".into(), json!(true));
            target = Some(copy);
        }
    }
    t.info.insert("pset".into(), json!(def.name));
    t.info.insert("property".into(), json!(p.name));
    t.info.insert("value".into(), value.clone());
    if value.is_null() {
        let Some(s) = target else { return Ok(()) };
        let members = attr_refs(m, schema, s, list_slot);
        let rest: Vec<EntityId> = members.iter().copied().filter(|x| pname(m, schema, *x).as_deref() != Some(p.name.as_str())).collect();
        if rest.len() == members.len() {
            return Ok(());
        }
        if rest.is_empty() {
            // the last value: the set goes from this element
            for (rel, s2) in own_sets(m, schema, id, &def.name) {
                if s2 == s {
                    let mut gone = Vec::new();
                    cascade_remove(m, schema, rel, &mut gone)?;
                }
            }
            t.info.insert("set_removed".into(), json!(true));
            return Ok(());
        }
        let old: Vec<EntityId> = members.into_iter().filter(|x| !rest.contains(x)).collect();
        ifc::set_attribute_by_name(m, schema, s, list_slot, IV::List(rest.into_iter().map(IV::Ref).collect())).map_err(|e| bad(e.to_string()))?;
        collect_garbage(m, schema, old);
        return Ok(());
    }
    let mut ops = Vec::new();
    let mi = member_op(m, schema, &mut ops, p, value, ty)?;
    let ids = batch(m, schema, &ops)?;
    let member = made(&ids, mi)?;
    match target {
        Some(s) => {
            let members = attr_refs(m, schema, s, list_slot);
            let old: Vec<EntityId> = members.iter().copied().filter(|x| pname(m, schema, *x).as_deref() == Some(p.name.as_str())).collect();
            let mut list: Vec<IV> = members.iter().copied().filter(|x| !old.contains(x)).map(IV::Ref).collect();
            list.push(IV::Ref(member));
            ifc::set_attribute_by_name(m, schema, s, list_slot, IV::List(list)).map_err(|e| bad(e.to_string()))?;
            collect_garbage(m, schema, old);
            t.info.insert("written".into(), json!("in place"));
        }
        None => {
            let entity = if def.quantities() { "IfcElementQuantity" } else { "IfcPropertySet" };
            let mut attrs = named(&[("Name", IV::Text(def.name.as_str().into())), (list_slot, IV::List(vec![IV::Ref(member)]))]);
            if let Some(o) = owner(m, schema) {
                attrs.push(("OwnerHistory".into(), IV::Ref(o)));
            }
            let ids = batch(m, schema, &[AuthorOp::Create { type_name: entity.into(), attributes: attrs }])?;
            let s = made(&ids, 0)?;
            relate(m, schema, id, s)?;
            t.info.insert("written".into(), json!("new set"));
        }
    }
    Ok(())
}

/// `IfcRelDefinesByProperties` from a set to an element.
fn relate(m: &mut Model, schema: &'static Schema, id: EntityId, set: EntityId) -> Result<(), ApiErr> {
    let mut attrs = named(&[("RelatedObjects", IV::List(vec![IV::Ref(id)])), ("RelatingPropertyDefinition", IV::Ref(set))]);
    if let Some(o) = owner(m, schema) {
        attrs.push(("OwnerHistory".into(), IV::Ref(o)));
    }
    batch(m, schema, &[AuthorOp::Create { type_name: "IfcRelDefinesByProperties".into(), attributes: attrs }])?;
    Ok(())
}

/// Several values of standard sets at once, for what SikkatuCAD itself knows of an element (quantities of a wall, of a
/// room, the diameter of a pipe): each that its schema has is written, the others are skipped.
pub(super) fn put_known(m: &mut Model, schema: &'static Schema, id: EntityId, values: &[(&str, &str, J)]) -> Result<(), ApiErr> {
    for (set, name, value) in values {
        let Some(def) = set_def(schema, set) else { continue };
        if def.prop(name).is_none() || !applies(m, schema, def, id) {
            continue;
        }
        let mut t = Touched::default();
        put(m, schema, id, set, name, value, None, &mut t)?;
    }
    Ok(())
}

/// The base quantities of a wall, a slab or a room that SikkatuCAD made, from its geometry (`quick_report`), in the
/// units of the model: `Qto_WallBaseQuantities`, `Qto_SlabBaseQuantities`, `Qto_SpaceBaseQuantities`.
pub(super) fn put_quantities(m: &mut Model, schema: &'static Schema, id: EntityId) -> Result<(), ApiErr> {
    let Ok(q) = super::ifc_report::op_quick_report(m, schema, id) else { return Ok(()) };
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let f = |key: &str| q.get(key).and_then(|v| v.as_f64());
    let len = |v: Option<f64>| v.map(|x| json!(x / k));
    let area = |v: Option<f64>| v.map(|x| json!(x / (k * k)));
    let vol = |v: Option<f64>| v.map(|x| json!(x / (k * k * k)));
    // with openings the numbers without them have names of their own
    let gross = |own: &str, key: &str| f(own).or_else(|| f(key));
    let list: Vec<(&str, &str, Option<J>)> = match q["kind"].as_str() {
        Some("wall") => vec![
            ("Qto_WallBaseQuantities", "Length", len(f("length"))),
            ("Qto_WallBaseQuantities", "Width", len(f("thickness"))),
            ("Qto_WallBaseQuantities", "Height", len(f("height"))),
            ("Qto_WallBaseQuantities", "GrossSideArea", area(f("area_gross"))),
            ("Qto_WallBaseQuantities", "NetSideArea", area(f("area_net"))),
            ("Qto_WallBaseQuantities", "GrossVolume", vol(gross("volume_gross", "volume"))),
            ("Qto_WallBaseQuantities", "NetVolume", vol(f("volume"))),
        ],
        Some("slab") => vec![
            ("Qto_SlabBaseQuantities", "Width", len(f("thickness"))),
            ("Qto_SlabBaseQuantities", "Perimeter", len(f("perimeter"))),
            ("Qto_SlabBaseQuantities", "GrossArea", area(gross("area_gross", "area"))),
            ("Qto_SlabBaseQuantities", "NetArea", area(f("area"))),
            ("Qto_SlabBaseQuantities", "GrossVolume", vol(gross("volume_gross", "volume"))),
            ("Qto_SlabBaseQuantities", "NetVolume", vol(f("volume"))),
        ],
        Some("space") => vec![
            ("Qto_SpaceBaseQuantities", "Height", len(f("height"))),
            ("Qto_SpaceBaseQuantities", "GrossPerimeter", len(f("perimeter"))),
            ("Qto_SpaceBaseQuantities", "NetPerimeter", len(f("perimeter"))),
            ("Qto_SpaceBaseQuantities", "GrossFloorArea", area(f("area"))),
            ("Qto_SpaceBaseQuantities", "NetFloorArea", area(f("area"))),
            ("Qto_SpaceBaseQuantities", "GrossVolume", vol(f("volume"))),
            ("Qto_SpaceBaseQuantities", "NetVolume", vol(f("volume"))),
        ],
        _ => vec![],
    };
    let values: Vec<(&str, &str, J)> = list.into_iter().filter_map(|(s, n, v)| v.filter(|x| x.as_f64().is_some_and(|y| y.is_finite() && y > 0.0)).map(|v| (s, n, v))).collect();
    put_known(m, schema, id, &values)
}

/// A nominal size of a port or a segment into the standard set of the element that has a property of that name (the
/// set of a port of its kind, the common set of its segment type); nothing when none applies.
pub(super) fn put_size(m: &mut Model, schema: &'static Schema, id: EntityId, name: &str, value: &J) -> Result<(), ApiErr> {
    let ed = edition(schema);
    let candidates: Vec<&'static SetDef> = all()
        .get(ed)
        .into_iter()
        .flatten()
        .filter(|s| (s.name.contains("DistributionPortType") || s.name.contains("SegmentType") || s.name.contains("FittingType")) && s.prop(name).is_some_and(|p| p.kind == Kind::Single))
        .filter(|s| applies(m, schema, s, id))
        .collect();
    if let Some(def) = candidates.first() {
        let mut t = Touched::default();
        put(m, schema, id, &def.name, name, value, None, &mut t)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_sets_of_three_editions_are_built_in() {
        for (ed, at_least) in [("IFC2X3", 300), ("IFC4", 500), ("IFC4X3", 700)] {
            assert!(all().get(ed).map_or(0, |v| v.len()) >= at_least, "{ed}");
        }
        let wall = all()["IFC4"].iter().find(|s| s.name == "Pset_WallCommon").unwrap();
        assert_eq!(wall.prop("IsExternal").unwrap().measure, "IfcBoolean");
        let status = wall.prop("Status").unwrap();
        assert_eq!(status.kind, Kind::Enumerated);
        assert!(status.values.iter().any(|v| v == "EXISTING"));
        let old = all()["IFC2X3"].iter().find(|s| s.name == "Pset_ConcreteElementGeneral").unwrap();
        assert!(old.applies.iter().any(|(c, p)| c == "IfcWall" && p.is_none()), "{:?}", old.applies);
        let q = all()["IFC4"].iter().find(|s| s.name == "Qto_SpaceBaseQuantities").unwrap();
        assert_eq!(q.prop("NetFloorArea").unwrap().kind, Kind::Area);
    }
}
