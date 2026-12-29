// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The concrete of an element. `set_concrete {name?, class, all?}` writes the class where programs look for it: into the
//! name and the description of the material and into `Pset_ConcreteElementGeneral.StrengthClass`. A material stands in a
//! file once for a whole frame, by itself or inside of profiles and layers: `all` says whether the whole of it changes;
//! one element alone gets a material of its own, and what it was given it by goes with it.
use std::collections::BTreeSet;

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{bad, collect_garbage, guid, is_a, leave_list, relations_of, slot_of, Touched, IV};
use super::ifc_mep::{attr, attr_ref, attr_refs, name_of_prop};
use super::ifc_penetration::prop_text;
use super::ifc_prism::put_for;
use super::ifc_resize::{give_material, materials_of, occurrences};
use super::ifc_takeoff::Reader;
use super::*;
use crate::refusal::Refusal;

const SET: &str = "Pset_ConcreteElementGeneral";
/// What is cast of concrete, and so may be given one.
const CAST: &[&str] = &["wall", "slab", "roof", "column", "beam", "member", "plate", "pile", "footing", "stair"];
const LONGEST: usize = 100;

/// The class of concrete in words (`Concrete B25 W6`, `C20/25`), as it is written there.
pub(super) fn class_in(text: &str) -> Option<&str> {
    let is = |w: &str| {
        let mut c = w.chars();
        // the letters of three alphabets that look alike
        let letter = matches!(c.next(), Some('B' | 'C' | 'В' | 'С' | 'b' | 'c'));
        let mut rest = c.as_str();
        if let Some(r) = rest.strip_prefix('/') {
            rest = r;
        }
        letter && rest.starts_with(|c: char| c.is_ascii_digit()) && rest.chars().all(|c| c.is_ascii_digit() || matches!(c, '/' | '.' | ',')) && rest.len() <= 7
    };
    text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '_' | ';' | '[' | ']')).map(|w| w.trim_matches([',', '.'])).find(|w| is(w))
}

/// A name that tells the strength in numbers of its own: `fc' 240 ksc`, `30 MPa`.
fn strength_in(name: &str) -> bool {
    let n = name.to_lowercase();
    let digits = n.chars().any(|c| c.is_ascii_digit());
    digits && (n.contains("fc'") || n.contains("f'c") || n.contains("fc’") || ["ksc", "mpa", "psi", "kg/cm", "мпа", "кгс"].iter().any(|u| n.contains(u)))
}

pub(super) fn text(m: &Model, schema: &Schema, id: EntityId, name: &str) -> Option<String> {
    attr(m, schema, id, name).and_then(|v| v.unwrap_typed().as_text()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub(super) fn is_concrete(m: &Model, schema: &Schema, material: EntityId) -> bool {
    let words = ["concrete", "бетон", "beton", "béton", "hormig", "concreto", "混凝土", "砼", "คอนกรีต"];
    let all = ["Category", "Name", "Description"].map(|a| text(m, schema, material, a).unwrap_or_default());
    let low = all.join(" ").to_lowercase();
    words.iter().any(|w| low.contains(w)) || all.iter().any(|t| class_in(t).is_some() || strength_in(t) && t.to_lowercase().contains("fc"))
}

/// The ways from what an element is given down to every material in it: a set, one of its members, the material.
pub(super) fn leaves(m: &Model, schema: &Schema, top: EntityId) -> Vec<Vec<EntityId>> {
    let mut out = Vec::new();
    let mut todo = vec![vec![top]];
    while let Some(way) = todo.pop() {
        let at = *way.last().expect("a way has an end");
        if is_a(m, schema, at, "IfcMaterial") {
            out.push(way);
            continue;
        }
        if way.len() > 5 {
            continue;
        }
        let one = ["ForProfileSet", "ForLayerSet", "Material"].iter().filter_map(|a| attr_ref(m, schema, at, a));
        let many = ["MaterialProfiles", "MaterialConstituents", "Materials", "MaterialLayers"].iter().flat_map(|a| attr_refs(m, schema, at, a));
        let next: Vec<EntityId> = one.chain(many).collect();
        todo.extend(next.into_iter().rev().map(|n| [&way[..], &[n]].concat()));
    }
    out
}

/// What gives an element its concrete.
struct Given {
    rel: EntityId,
    way: Vec<EntityId>,
}

impl Given {
    fn material(&self) -> EntityId {
        *self.way.last().expect("a way has an end")
    }
}

/// The concrete of an element: `Ok(None)` when it is given no material at all, an error when what it is given is none.
fn given(m: &Model, schema: &Schema, id: EntityId) -> Result<Option<Given>, ApiErr> {
    let mut ways: Vec<Given> = materials_of(m, schema, id).into_iter().flat_map(|(rel, top)| leaves(m, schema, top).into_iter().map(move |way| Given { rel, way })).collect();
    if ways.is_empty() {
        return Ok(None);
    }
    // of layers the thickest one that is concrete
    let thick = |g: &Given| g.way.iter().rev().find_map(|n| attr(m, schema, *n, "LayerThickness").and_then(|v| v.unwrap_typed().as_f64())).unwrap_or(0.0);
    let concrete: Vec<bool> = ways.iter().map(|g| is_concrete(m, schema, g.material())).collect();
    let best = (0..ways.len()).filter(|i| concrete[*i]).max_by(|a, b| thick(&ways[*a]).total_cmp(&thick(&ways[*b])).then(b.cmp(a)));
    match best {
        Some(i) => Ok(Some(ways.swap_remove(i))),
        None => {
            let names = ways.iter().filter_map(|g| name_of_prop(m, schema, g.material())).collect::<Vec<_>>().join(", ");
            Err(Refusal::new("not_supported_for_format", "not_of_concrete", format!("the element is not of concrete but of: {names}")).param(&names).into())
        }
    }
}

/// Which part of the thickness of an element is concrete: all of it when it has one material or none, an error when none of what
/// it is given is concrete.
pub(super) fn share(m: &Model, schema: &Schema, id: EntityId) -> Result<f64, ApiErr> {
    if given(m, schema, id)?.is_none() {
        return Ok(1.0);
    }
    let layers: Vec<(f64, bool)> = materials_of(m, schema, id)
        .into_iter()
        .flat_map(|(_, top)| leaves(m, schema, top))
        .filter_map(|way| {
            let thick = way.iter().rev().find_map(|n| attr(m, schema, *n, "LayerThickness").and_then(|v| v.unwrap_typed().as_f64()))?;
            Some((thick, is_concrete(m, schema, *way.last()?)))
        })
        .collect();
    let all: f64 = layers.iter().map(|l| l.0).sum();
    Ok(if all > 0.0 { layers.iter().filter(|l| l.1).map(|l| l.0).sum::<f64>() / all } else { 1.0 })
}

/// The elements that a material is given to, however deep it lies in what they are given.
fn users(m: &Model, schema: &Schema, material: EntityId) -> BTreeSet<EntityId> {
    let mut out = BTreeSet::new();
    let mut seen = BTreeSet::from([material]);
    let mut todo = vec![material];
    while let Some(at) = todo.pop() {
        for r in m.reverse_index().referrers(at).iter().map(|r| r.from).collect::<BTreeSet<_>>() {
            if is_a(m, schema, r, "IfcRelAssociatesMaterial") {
                for x in attr_refs(m, schema, r, "RelatedObjects") {
                    if is_a(m, schema, x, "IfcTypeObject") {
                        // what has a material of its own does not have that of its type
                        out.extend(occurrences(m, schema, x).into_iter().filter(|o| materials_of(m, schema, *o).iter().any(|(rel, _)| *rel == r)));
                    } else {
                        out.insert(x);
                    }
                }
            } else if m.get(r).is_some_and(|e| {
                let c = e.type_name.to_ascii_uppercase();
                c.starts_with("IFCMATERIAL") && !c.ends_with("REPRESENTATION") && !c.ends_with("PROPERTIES") && c != "IFCMATERIALRELATIONSHIP"
            }) && seen.insert(r)
            {
                todo.push(r);
            }
        }
    }
    out
}

fn class_of(m: &Model, schema: &Schema, id: EntityId, material: Option<EntityId>) -> Option<String> {
    let of = |name: &str| material.and_then(|x| text(m, schema, x, name)).and_then(|t| class_in(&t).map(str::to_string));
    prop_text(m, schema, id, SET, "StrengthClass").filter(|s| !s.trim().is_empty()).or_else(|| of("Description")).or_else(|| of("Name"))
}

/// Whether the model says of what class the concrete of an element is.
pub(super) fn classed(r: &Reader, id: EntityId) -> bool {
    r.kind(id).is_some_and(|k| CAST.contains(&k)) && given(r.m, r.schema, id).is_ok_and(|g| class_of(r.m, r.schema, id, g.as_ref().map(Given::material)).is_some())
}

/// Whether it comes to the site finished: nothing is poured there. A pile that is driven does, unless the model says that it is
/// cast in its hole.
pub(super) fn precast(m: &Model, schema: &Schema, id: EntityId) -> bool {
    if is_a(m, schema, id, "IfcPile") {
        let says = |a: &str| super::ifc_mep::attr_enum(m, schema, id, a).unwrap_or_default();
        match says("ConstructionType").as_str() {
            "PRECAST_CONCRETE" | "PREFAB_STEEL" => return true,
            "CAST_IN_PLACE" | "COMPOSITE" => return false,
            _ if says("PredefinedType") == "DRIVEN" => return true,
            _ => {}
        }
    }
    ["CastingMethod", "ConstructionMethod"].iter().filter_map(|n| prop_text(m, schema, id, SET, n)).any(|t| t.to_lowercase().replace([' ', '-', '_'], "").contains("precast"))
}

/// The part of `element_sizes` about the concrete.
pub(super) fn told(r: &Reader, id: EntityId) -> J {
    let (m, schema) = (r.m, r.schema);
    if !r.kind(id).is_some_and(|k| CAST.contains(&k)) {
        return J::Null;
    }
    match given(m, schema, id) {
        Ok(g) => {
            let material = g.as_ref().map(Given::material);
            let such: Vec<String> = material.map(|x| users(m, schema, x)).unwrap_or_default().into_iter().filter(|x| *x != id).filter_map(|x| guid(m, schema, x)).collect();
            json!({"name": material.and_then(|x| text(m, schema, x, "Name")), "class": class_of(m, schema, id, material), "such": {"count": such.len(), "guids": such}})
        }
        Err(e) => json!({"no_concrete": crate::refusal::error_json(&e.0, &e.1)}),
    }
}

fn word(p: &J, key: &str) -> Result<Option<String>, ApiErr> {
    match p.get(key) {
        None | Some(J::Null) => Ok(None),
        Some(J::String(s)) if !s.trim().is_empty() && s.chars().count() <= LONGEST => Ok(Some(s.trim().to_string())),
        Some(_) => Err(Refusal::bad("name_or_class_wrong", format!("\"{key}\" is a text of 1 to {LONGEST} characters")).param(key).into()),
    }
}

/// `set_concrete`: see the head of the file.
pub(super) fn set_concrete(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let (name, class) = (word(p, "name")?, word(p, "class")?);
    let class = class.or_else(|| name.as_deref().and_then(class_in).map(str::to_string));
    let Some(class) = class else {
        return Err(bad("set_concrete needs \"class\" (B25, C20/25), and \"name\" where the name of the material tells the strength in another way"));
    };
    let (kind, volumes) = {
        let r = Reader::new(m, schema, false)?;
        (r.kind(target).unwrap_or("other"), r.volume(target).0)
    };
    if !CAST.contains(&kind) {
        return Err(Refusal::new("not_supported_for_format", "nothing_cast", format!("concrete is given to walls, slabs, footings, columns, piles, beams and stairs, this is: {kind}")).param(kind).into());
    }
    let old = given(m, schema, target)?;
    let material = old.as_ref().map(Given::material);
    let old_name = material.and_then(|x| text(m, schema, x, "Name"));
    let old_class = class_of(m, schema, target, material);
    let name = match (name, &old_name) {
        (Some(n), _) => n,
        // the class in the name goes with it
        (None, Some(n)) if class_in(n).is_some() => n.replacen(class_in(n).unwrap_or_default(), &class, 1),
        (None, Some(n)) if strength_in(n) => {
            return Err(Refusal::bad("name_needed", format!("the material is called {n}, which tells its strength: say its new \"name\" too")).param("name").details(json!({"name": n})).into());
        }
        (None, Some(n)) if material.is_some_and(|x| text(m, schema, x, "Description").is_some()) => n.clone(),
        (None, Some(n)) => format!("{n} {class}"),
        (None, None) => format!("Concrete {class}"),
    };
    if old_name.as_deref() == Some(&name) && old_class.as_deref() == Some(&class) {
        return Err(Refusal::bad("concrete_is_the_same", "the element is of this concrete already").into());
    }
    let such: BTreeSet<EntityId> = material.map(|x| users(m, schema, x)).unwrap_or_default().into_iter().filter(|x| *x != target).collect();
    let all = p.get("all").and_then(|x| x.as_bool());
    if !such.is_empty() && all.is_none() {
        return Err(Refusal::bad("concrete_is_shared", format!("{} more elements are of this material: say \"all\": true to change it for them all, false for this one", such.len()))
            .param("all")
            .details(json!({"count": such.len()}))
            .into());
    }
    let mut group = BTreeSet::from([target]);
    let mut left: BTreeSet<String> = BTreeSet::new();
    match &old {
        Some(g) if such.is_empty() || all == Some(true) => {
            group.extend(&such);
            write(m, schema, g.material(), &name, &class);
            for (set, prop) in strengths(m, schema, g.material()) {
                left.insert(format!("{}.{}", name_of_prop(m, schema, set).unwrap_or_default(), name_of_prop(m, schema, prop).unwrap_or_default()));
            }
        }
        _ => {
            let like = material;
            let fresh = match same_material(m, schema, &name, &class) {
                Some(x) => x,
                None => new_material(m, schema, like, &name, &class)?,
            };
            give_alone(m, schema, target, old, fresh)?;
        }
    }
    for id in &group {
        super::ifc_standard::put_known(m, schema, *id, &[(SET, "StrengthClass", json!(class))])?;
        t.changed.extend(guid(m, schema, *id).filter(|g| !t.changed.contains(g)));
    }
    t.info.insert("concrete".into(), json!({"name": {"before": old_name, "after": name}, "class": {"before": old_class, "after": class}}));
    t.info.insert("count".into(), json!(group.len()));
    t.info.insert("elements".into(), json!(group.iter().filter_map(|i| guid(m, schema, *i)).collect::<Vec<_>>()));
    t.info.insert("such".into(), json!(such.len()));
    t.info.insert("volume_m3".into(), json!(volumes.map(|v| (v * 1e4).round() / 1e4)));
    if !left.is_empty() {
        t.info.insert("old_strength_in".into(), json!(left));
    }
    Ok(())
}

fn write(m: &mut Model, schema: &Schema, material: EntityId, name: &str, class: &str) {
    for (at, x) in [("Name", name), ("Description", class)] {
        if let Ok(s) = ifc::attribute_slot(schema, "IfcMaterial", at) {
            m.set_attribute(material, s.index, IV::Text(x.into()));
        }
    }
}

fn same_material(m: &Model, schema: &Schema, name: &str, class: &str) -> Option<EntityId> {
    let described = ifc::attribute_slot(schema, "IfcMaterial", "Description").is_ok();
    m.ids_of_type("IFCMATERIAL").iter().copied().find(|x| text(m, schema, *x, "Name").as_deref() == Some(name) && (!described || text(m, schema, *x, "Description").as_deref() == Some(class)))
}

/// The properties of a material that tell a strength or a stiffness, each with its set.
fn strengths(m: &Model, schema: &Schema, material: EntityId) -> Vec<(EntityId, EntityId)> {
    let sets: BTreeSet<EntityId> = m.reverse_index().referrers(material).iter().map(|r| r.from).filter(|r| m.get(*r).is_some_and(|e| e.type_name.to_ascii_uppercase().ends_with("MATERIALPROPERTIES"))).collect();
    sets.into_iter()
        .flat_map(|s| attr_refs(m, schema, s, "Properties").into_iter().map(move |p| (s, p)))
        .filter(|(_, p)| name_of_prop(m, schema, *p).is_some_and(|n| n.contains("Strength") || n.contains("Modulus")))
        .collect()
}

/// A material for one element: like the one that it had, with its colour and its weight and without the numbers of its
/// strength, which are of the old class.
fn new_material(m: &mut Model, schema: &'static Schema, like: Option<EntityId>, name: &str, class: &str) -> Result<EntityId, ApiErr> {
    let mut e = like.and_then(|x| m.get(x).cloned()).unwrap_or_else(|| {
        let slots = ifc::attribute_slot(schema, "IfcMaterial", "Category").map_or(1, |s| s.index + 1);
        ifc::Entity::new("IFCMATERIAL", vec![IV::Null; slots])
    });
    if let Some(s) = ifc::attribute_slot(schema, "IfcMaterial", "Category").ok().filter(|s| e.attributes.get(s.index).is_none_or(|v| matches!(v, IV::Null))) {
        e.attributes[s.index] = IV::Text("concrete".into());
    }
    let fresh = m.push(e);
    write(m, schema, fresh, name, class);
    let Some(like) = like else { return Ok(fresh) };
    let wrong: BTreeSet<EntityId> = strengths(m, schema, like).into_iter().map(|s| s.1).collect();
    let round: BTreeSet<EntityId> = m.reverse_index().referrers(like).iter().map(|r| r.from).collect();
    for r in round {
        let class = m.get(r).map(|e| e.type_name.to_ascii_uppercase()).unwrap_or_default();
        if class == "IFCMATERIALDEFINITIONREPRESENTATION" {
            let copy = m.get(r).cloned().expect("it was found");
            let copy = m.push(copy);
            put_for(m, copy, like, fresh);
        } else if class == "IFCMATERIALPROPERTIES" {
            let kept: Vec<IV> = attr_refs(m, schema, r, "Properties").into_iter().filter(|p| !wrong.contains(p)).map(IV::Ref).collect();
            let Ok(slot) = ifc::attribute_slot(schema, "IfcMaterialProperties", "Properties") else { continue };
            if !kept.is_empty() {
                let mut copy = m.get(r).cloned().expect("it was found");
                copy.attributes[slot.index] = IV::List(kept);
                let copy = m.push(copy);
                put_for(m, copy, like, fresh);
            }
        }
    }
    Ok(fresh)
}

/// The element alone gets `fresh` where its old concrete was: what held it is copied for it.
fn give_alone(m: &mut Model, schema: &'static Schema, id: EntityId, old: Option<Given>, fresh: EntityId) -> Result<(), ApiErr> {
    let Some(g) = old else {
        // the owner history of the element is that of the relationship
        let like = relations_of(m, schema, id, "IfcRelContainedInSpatialStructure", "RelatedElements").unwrap_or_default().first().and_then(|r| attr_ref(m, schema, *r, "OwnerHistory"));
        let slots = slot_of(schema, "IfcRelAssociatesMaterial", "RelatingMaterial")? + 1;
        let mut e = ifc::Entity::new("IFCRELASSOCIATESMATERIAL", vec![IV::Null; slots]);
        if let Some(o) = like {
            e.attributes[slot_of(schema, "IfcRelAssociatesMaterial", "OwnerHistory")?] = IV::Ref(o);
        }
        let like = m.push(e);
        give_material(m, schema, id, fresh, like)?;
        m.remove(like);
        return Ok(());
    };
    let mut new = fresh;
    for (node, child) in g.way.iter().rev().skip(1).zip(g.way.iter().rev()) {
        let copy = m.get(*node).cloned().expect("the way was read");
        let copy = m.push(copy);
        put_for(m, copy, *child, new);
        new = copy;
    }
    give_material(m, schema, id, new, g.rel)?;
    if attr_refs(m, schema, g.rel, "RelatedObjects").contains(&id) {
        let slot = slot_of(schema, "IfcRelAssociatesMaterial", "RelatedObjects")?;
        leave_list(m, schema, g.rel, slot, id);
    }
    collect_garbage(m, schema, g.way);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_is_found_in_words() {
        for (text, class) in [("Concrete B25", Some("B25")), ("Бетон В22,5 W6", Some("В22,5")), ("beton_(C20/25)", Some("C20/25")), ("fc' 240 ksc", None), ("Block", None), ("C 400", None), ("B7.5", Some("B7.5")), ("Brick B2x4", None)] {
            assert_eq!(class_in(text), class, "{text}");
        }
    }

    #[test]
    fn a_name_may_tell_the_strength_in_numbers_of_its_own() {
        assert!(strength_in("fc' 240 ksc") && strength_in("Concrete 30 MPa"));
        assert!(!strength_in("Concrete") && !strength_in("Beton 200"));
    }
}
