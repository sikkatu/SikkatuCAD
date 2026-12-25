// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The sizes of what is cast: the thickness of a slab, a raft or a pile cap, the section of a column, a pile or a beam.
//!
//! `element_sizes {guid}` says what of an element has a size that can be set, which others have theirs from the same
//! place and what concrete it is of. `resize {thickness | width, depth, keep?, all?, neighbours?, bars?}` sets it:
//!
//!  - the body is an outline pushed along a direction (`ifc_prism.rs`); any other one is refused with its name;
//!  - the top of a slab and of a beam stays where it is, a column stays on its axis; `keep` says otherwise;
//!  - a type, a profile, a set of layers that several elements have in common: `all` says whether all of them change, and
//!    without it the question is asked and nothing is done; `"alike"` takes every element of the kind with the same size;
//!  - with the body go the profile and the layers of its material, the openings in it, its bars (`ifc_bar_follow.rs`), its
//!    box and the numbers in its sets that told the old size;
//!  - the neighbours stay as they are. The reply names those that the new faces run into or leave, and by how much.
//!    `neighbours: "follow"` ends the walls and columns at the new face that ended at the old one.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_bar_follow::BarsTold;
use super::ifc_edit::{append_list, bad, collect_garbage, cross, dot, guid, is_a, leave_list, num, refs_of, relations_of, slot_of, unit, write_member, Touched, IV, V3};
use super::ifc_mep::{attr, attr_enum, attr_ref, attr_refs, name_of_prop, prop_real};
use super::ifc_penetration::{bodies, ids_of, Body};
use super::ifc_prism::{put_for, renamed, tidy, users, Own, Prism, Way, WAYS};
use super::ifc_shape::sub;
use super::ifc_takeoff::Reader;
use super::*;
use crate::refusal::Refusal;

/// Sizes that a person means are between a centimetre and twenty metres.
const LEAST: f64 = 0.01;
const MOST: f64 = 20.0;
/// Two sizes, or two faces, that are nearer than this are the same.
const SAME: f64 = 1e-4;
/// Faces of bodies touch when they are this near: a mesh is no more exact.
const TOUCH: f64 = 2e-3;
/// Neighbours named in a reply.
const MANY: usize = 100;

// ------------------------------------------------------------------------------------------- what has a size

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stance {
    /// A slab, a raft, a cap: it has a thickness.
    Flat,
    /// A column, a pile: a section and an axis that stands.
    Upright,
    /// A beam: a width and a height.
    Level,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Field {
    name: &'static str,
    way: Way,
    value: f64,
    /// The axis of the way goes up, or along X (Y) for a section that lies.
    forward: bool,
}

pub(super) struct Sized {
    pub id: EntityId,
    kind: &'static str,
    prism: Prism,
    stance: Stance,
    fields: Vec<Field>,
}

fn round4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

impl Sized {
    pub fn of(r: &Reader, id: EntityId) -> Result<Sized, ApiErr> {
        let (m, schema) = (r.m, r.schema);
        let kind = r.kind(id).unwrap_or("other");
        let stance = match kind {
            "slab" | "roof" | "plate" => Stance::Flat,
            "column" | "pile" => Stance::Upright,
            "beam" | "member" => Stance::Level,
            "footing" => Stance::Flat,
            "wall" => return Err(Refusal::new("not_supported_for_format", "wall_has_layers", "a wall has the thickness of its layers: set_wall_layers sets it").into()),
            _ => return Err(Refusal::new("not_supported_for_format", "no_size_to_set", format!("sizes are set of slabs, footings, columns, piles and beams, this is: {kind}")).param(kind).into()),
        };
        let prism = Prism::of(m, schema, id)?;
        let lies = prism.axis(Way::Depth)[2].abs() < 0.5;
        let stance = if kind == "footing" && (lies || attr_enum(m, schema, id, "PredefinedType").as_deref() == Some("FOOTING_BEAM")) { Stance::Level } else { stance };
        let fields = fields(stance, &prism);
        if fields.is_empty() {
            let what = prism.outline(m, schema);
            return Err(Refusal::new("not_supported_for_format", "outline_without_sides", format!("the outline of the section is {what}: only a rectangle and a circle have a width and a depth to set")).param(&what).into());
        }
        Ok(Sized { id, kind, prism, stance, fields })
    }

    fn json(&self) -> J {
        self.fields.iter().map(|f| json!({"name": f.name, "value": round4(f.value)})).collect()
    }
}

fn fields(stance: Stance, p: &Prism) -> Vec<Field> {
    let up = |w: Way| p.axis(w)[2].abs();
    let of = |name, way: Way, k: usize| Field { name, way, value: p.size(way), forward: p.axis(way)[k] >= 0.0 };
    let own: Vec<Way> = WAYS.into_iter().filter(|w| p.has(*w)).collect();
    let round = p.form == super::ifc_prism::Form::Round;
    match stance {
        Stance::Flat => own.iter().copied().max_by(|a, b| up(*a).total_cmp(&up(*b))).map(|w| of("thickness", w, 2)).into_iter().filter(|f| !(round && f.way != Way::Depth)).collect(),
        Stance::Upright | Stance::Level => {
            // where it is long: a column stands, a beam is as long as the longest of its sides that lie
            let long = match stance {
                Stance::Upright => WAYS.into_iter().max_by(|a, b| up(*a).total_cmp(&up(*b))),
                _ => own.iter().copied().filter(|w| up(*w) < 0.7).max_by(|a, b| p.size(*a).total_cmp(&p.size(*b))),
            };
            let Some(long) = long else { return Vec::new() };
            let rest: Vec<Way> = own.iter().copied().filter(|w| *w != long).collect();
            if round {
                return if long == Way::Depth { vec![of("width", Way::X, 0)] } else { Vec::new() };
            }
            match rest[..] {
                [a, b] => {
                    let first = if stance == Stance::Upright { p.axis(a)[0].abs() >= p.axis(b)[0].abs() } else { up(a) <= up(b) };
                    let (w, d) = if first { (a, b) } else { (b, a) };
                    vec![of("width", w, 0), of("depth", d, if stance == Stance::Upright { 1 } else { 2 })]
                }
                // a beam drawn from above with an outline of its own has a height
                [only] if up(only) > 0.7 && stance == Stance::Level => vec![of("depth", only, 2)],
                _ => Vec::new(),
            }
        }
    }
}

// ------------------------------------------------------------------------------------------- who has it too

/// The other elements that have their size from the same place as `me`, each with what they have in common.
fn such(r: &Reader, me: &Sized) -> BTreeMap<EntityId, &'static str> {
    let (m, schema) = (r.m, r.schema);
    let mut found: BTreeMap<EntityId, &'static str> = BTreeMap::new();
    let mut take = |ids: BTreeSet<EntityId>, why: &'static str| {
        for id in ids {
            if id != me.id {
                found.entry(id).or_insert(why);
            }
        }
    };
    take(me.prism.path.iter().skip(1).flat_map(|n| users(m, schema, *n)).collect(), "shape");
    if let Some(ty) = r.type_of(me.id) {
        take(occurrences(m, schema, ty), "type");
    }
    for (_, material) in materials_of(m, schema, me.id) {
        if let Some(set) = set_of(m, schema, material) {
            let flat = is_a(m, schema, set, "IfcMaterialLayerSet");
            if flat == (me.stance == Stance::Flat) {
                take(set_users(m, schema, set), if flat { "layers" } else { "profile" });
            }
        }
    }
    // SIKKATU makes a floor of several slabs and gives them one thickness
    if me.kind == "slab" && from_sikkatu(m, schema, me.id) {
        let storey = r.storey(me.id);
        take(ids_of(m, schema, "IfcSlab").into_iter().filter(|s| r.kind(*s) == Some("slab") && from_sikkatu(m, schema, *s) && r.storey(*s) == storey).collect(), "floor");
    }
    found.retain(|id, _| Sized::of(r, *id).is_ok_and(|s| s.stance == me.stance && paired(me, &s).is_some()));
    found
}

/// The other elements of the kind of `me` with the same sizes, wherever they have them from.
fn alike(r: &Reader, me: &Sized) -> BTreeSet<EntityId> {
    let class = ["IfcSlab", "IfcColumn", "IfcBeam", "IfcFooting", "IfcPile", "IfcMember", "IfcPlate"].into_iter().find(|c| r.schema.entity(c).is_some() && is_a(r.m, r.schema, me.id, c));
    let all = class.map(|c| ids_of(r.m, r.schema, c)).unwrap_or_default();
    all.into_iter().filter(|id| *id != me.id && r.kind(*id) == Some(me.kind)).filter(|id| Sized::of(r, *id).is_ok_and(|s| s.stance == me.stance && paired(me, &s).is_some())).collect()
}

fn from_sikkatu(m: &Model, schema: &Schema, id: EntityId) -> bool {
    prop_real(m, schema, id, "SKT_Element", "id").is_some()
}

/// For each field of `me` the one of `other` with the same size, a section that is turned included; `None` when the sizes
/// are others.
fn paired(me: &Sized, other: &Sized) -> Option<Vec<usize>> {
    let same = |a: &Field, b: &Field| (a.value - b.value).abs() < SAME;
    if me.fields.len() != other.fields.len() {
        return None;
    }
    let straight = me.fields.iter().zip(&other.fields).all(|(a, b)| same(a, b));
    let turned = me.fields.len() == 2 && same(&me.fields[0], &other.fields[1]) && same(&me.fields[1], &other.fields[0]) && me.stance == Stance::Upright;
    if straight {
        Some((0..me.fields.len()).collect())
    } else {
        turned.then(|| vec![1, 0])
    }
}

pub(super) fn occurrences(m: &Model, schema: &Schema, ty: EntityId) -> BTreeSet<EntityId> {
    relations_of(m, schema, ty, "IfcRelDefinesByType", "RelatingType").unwrap_or_default().into_iter().flat_map(|r| attr_refs(m, schema, r, "RelatedObjects")).collect()
}

/// The materials that an element is given, each with the relationship that gives it: its own, or else those of its type.
pub(super) fn materials_of(m: &Model, schema: &Schema, id: EntityId) -> Vec<(EntityId, EntityId)> {
    let of = |e: EntityId| -> Vec<(EntityId, EntityId)> {
        relations_of(m, schema, e, "IfcRelAssociatesMaterial", "RelatedObjects").unwrap_or_default().into_iter().filter_map(|r| Some((r, attr_ref(m, schema, r, "RelatingMaterial")?))).collect()
    };
    let own = of(id);
    if !own.is_empty() {
        return own;
    }
    let ty = relations_of(m, schema, id, "IfcRelDefinesByType", "RelatedObjects").unwrap_or_default().into_iter().find_map(|r| attr_ref(m, schema, r, "RelatingType"));
    ty.map(of).unwrap_or_default()
}

/// The set of profiles or of layers behind a material, whether an element uses it directly or in a way of its own.
pub(super) fn set_of(m: &Model, schema: &Schema, material: EntityId) -> Option<EntityId> {
    let is = |id: EntityId, c: &str| schema.entity(c).is_some() && is_a(m, schema, id, c);
    let set = ["ForProfileSet", "ForLayerSet"].iter().find_map(|a| attr_ref(m, schema, material, a)).unwrap_or(material);
    (is(set, "IfcMaterialProfileSet") || is(set, "IfcMaterialLayerSet")).then_some(set)
}

/// The elements that a set of profiles or layers is given to, by themselves or by their type.
pub(super) fn set_users(m: &Model, schema: &Schema, set: EntityId) -> BTreeSet<EntityId> {
    let mut out = BTreeSet::new();
    let mut ways = vec![set];
    ways.extend(m.reverse_index().referrers(set).iter().map(|r| r.from).filter(|r| ["ForProfileSet", "ForLayerSet"].iter().any(|a| attr_ref(m, schema, *r, a) == Some(set))));
    for w in ways {
        for r in relations_of(m, schema, w, "IfcRelAssociatesMaterial", "RelatingMaterial").unwrap_or_default() {
            for x in attr_refs(m, schema, r, "RelatedObjects") {
                if is_a(m, schema, x, "IfcTypeObject") {
                    out.extend(occurrences(m, schema, x));
                } else {
                    out.insert(x);
                }
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------- the question

/// `element_sizes {guid}`.
pub(super) fn op_element_sizes(m: &Model, schema: &'static Schema, id: EntityId) -> Result<J, ApiErr> {
    let r = Reader::new(m, schema, false)?;
    let list = |ids: &BTreeMap<EntityId, &'static str>| -> J {
        let why: BTreeSet<&str> = ids.values().copied().collect();
        json!({"count": ids.len(), "by": why, "guids": ids.keys().filter_map(|i| guid(m, schema, *i)).collect::<Vec<_>>()})
    };
    let mut out = json!({"guid": guid(m, schema, id), "class": m.get(id).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone()), "name": name_of_prop(m, schema, id), "kind": r.kind(id)});
    match Sized::of(&r, id) {
        Ok(s) => {
            out["sizes"] = s.json();
            out["keep"] = match s.stance {
                Stance::Upright => json!(["axis", "x-", "x+", "y-", "y+"]),
                _ => json!(["top", "bottom", "middle"]),
            };
            out["round"] = json!(s.prism.form == super::ifc_prism::Form::Round);
            out["such"] = list(&such(&r, &s));
            out["alike"] = json!(alike(&r, &s).len());
            out["bars"] = json!(super::ifc_bar_follow::bars_in(&r, &BTreeSet::from([id])).values().map(Vec::len).sum::<usize>());
        }
        Err(e) => out["no_size"] = crate::refusal::error_json(&e.0, &e.1),
    }
    out["openings"] = json!(super::ifc_hole::list(m, schema, id));
    out["flat"] = json!(super::ifc_hole::is_flat(&r, id));
    out["concrete"] = super::ifc_concrete::told(&r, id);
    Ok(out)
}

// ------------------------------------------------------------------------------------------- the change

/// The face of a body along `u` goes from one place to another: `from` and `to` are where both faces are along it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shift {
    pub u: V3,
    pub from: [f64; 2],
    pub to: [f64; 2],
}

/// How one body changes: which measure, to what, and which side of it stays (-1 the first along the axis, 0 the middle).
#[derive(Clone, Copy, Debug)]
struct Change {
    way: Way,
    to: f64,
    stays: i8,
}

impl Change {
    fn span(&self, [lo, hi]: [f64; 2]) -> [f64; 2] {
        match self.stays {
            -1 => [lo, lo + self.to],
            1 => [hi - self.to, hi],
            _ => [(lo + hi - self.to) / 2.0, (lo + hi + self.to) / 2.0],
        }
    }
}

struct Plan {
    of: Sized,
    changes: Vec<Change>,
    shifts: Vec<Shift>,
    before: Told,
}

/// What an element says of its size, in metres.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Told {
    pub net: f64,
    gross: f64,
    /// How thick it is, where that is one number: the areas of its plan go by it.
    thick: Option<f64>,
    /// The area of the section, of the sides along it and of the whole surface.
    areas: Option<[f64; 3]>,
}

fn told(r: &Reader, id: EntityId, p: &Prism, stance: Stance) -> Told {
    let net = r.volume(id).0.unwrap_or(0.0);
    let long = p.size(Way::Depth);
    let gross = p.section().map(|s| s.0 * long).unwrap_or_else(|| {
        // an outline of any shape: the body without its openings
        bodies(r.m, &[id], true).first().map_or(net, |b| volume_of(&b.tris).abs())
    });
    // the outline is the section of what is pushed along its length
    let stands = p.axis(Way::Depth)[2].abs() > 0.5;
    let lengthwise = match stance {
        Stance::Flat => false,
        Stance::Upright => stands,
        Stance::Level => !stands,
    };
    let areas = p.section().filter(|_| lengthwise).map(|(a, round)| [a, round * long, round * long + 2.0 * a]);
    Told { net, gross, thick: None, areas }
}

/// What something that lies says of its size, whatever its body is made of.
pub(super) fn told_flat(r: &Reader, id: EntityId) -> Told {
    let sized = Sized::of(r, id).ok();
    let thick = sized.as_ref().and_then(|s| s.fields.iter().find(|f| f.name == "thickness")).map(|f| f.value);
    let of = match &sized {
        Some(s) => told(r, id, &s.prism, Stance::Flat),
        None => {
            let gross = bodies(r.m, &[id], true).first().map_or(0.0, |b| volume_of(&b.tris).abs());
            Told { net: r.volume(id).0.unwrap_or(gross), gross, ..Told::default() }
        }
    };
    Told { thick, ..of }
}

fn volume_of(tris: &[[V3; 3]]) -> f64 {
    let o = tris.first().map_or([0.0; 3], |t| t[0]);
    tris.iter().map(|t| dot(sub(t[0], o), cross(sub(t[1], o), sub(t[2], o))) / 6.0).sum()
}

fn asked(p: &J) -> Result<Vec<(&'static str, f64)>, ApiErr> {
    let mut out = Vec::new();
    for name in ["thickness", "width", "depth"] {
        if let Some(x) = num(p, name)? {
            if !(LEAST..=MOST).contains(&x) {
                return Err(Refusal::bad("size_out_of_range", format!("a size is in metres and between {LEAST} and {MOST}")).param(name).into());
            }
            out.push((name, x));
        }
    }
    if out.is_empty() {
        return Err(bad("resize needs \"thickness\", or \"width\" and \"depth\" (metres)"));
    }
    Ok(out)
}

/// Which side of each field stays when it changes.
fn stays(me: &Sized, keep: Option<&str>, field: &Field) -> Result<i8, ApiErr> {
    let wrong = |known: &str| -> ApiErr { Refusal::bad("keep_unknown", format!("\"keep\" of this element is one of {known}")).param("keep").into() };
    let side = |forward_stays: bool| if forward_stays == field.forward { 1 } else { -1 };
    if me.stance == Stance::Upright {
        let mut rest = keep.unwrap_or("axis");
        let mut held = 0;
        while let Some(s) = rest.get(..2).filter(|s| ["x-", "x+", "y-", "y+"].contains(s)) {
            if (s.starts_with('x')) == (field.name == "width") {
                held = side(s.ends_with('+'));
            }
            rest = &rest[2..];
        }
        return if rest.is_empty() || rest == "axis" { Ok(held) } else { Err(wrong("axis, x-, x+, y-, y+")) };
    }
    let held = match keep.unwrap_or("top") {
        "top" => side(true),
        "bottom" => side(false),
        "middle" => 0,
        _ => return Err(wrong("top, bottom, middle")),
    };
    Ok(if field.name == "width" { 0 } else { held })
}

/// `resize`: see the head of the file.
pub(super) fn resize(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let asked = asked(p)?;
    let keep = p.get("keep").and_then(|x| x.as_str());
    let follow = match p.get("neighbours").and_then(|x| x.as_str()) {
        None | Some("leave") => false,
        Some("follow") => true,
        Some(_) => return Err(Refusal::bad("neighbours_unknown", "\"neighbours\" is \"leave\" or \"follow\"").param("neighbours").into()),
    };
    let with_bars = p.get("bars").and_then(|x| x.as_bool()).unwrap_or(true);
    let k = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?.length_to_metres;

    // 1. who changes and how
    let r = Reader::new(m, schema, false)?;
    let me = Sized::of(&r, target)?;
    let mut to: Vec<Option<f64>> = vec![None; me.fields.len()];
    for (name, x) in &asked {
        let Some(i) = me.fields.iter().position(|f| f.name == *name) else {
            let round = me.prism.form == super::ifc_prism::Form::Round;
            if round && *name == "depth" && asked.iter().any(|(n, w)| *n == "width" && (w - x).abs() < SAME) {
                continue;
            }
            let has = me.fields.iter().map(|f| f.name).collect::<Vec<_>>().join(", ");
            return Err(Refusal::bad("size_not_of_this", format!("this element has no \"{name}\" to set, it has: {has}")).param(name).details(json!({"has": has})).into());
        };
        to[i] = (me.fields[i].value - x).abs().gt(&(SAME / 10.0)).then_some(*x);
    }
    if to.iter().all(Option::is_none) {
        return Err(Refusal::bad("size_is_the_same", "the element already has this size").into());
    }
    let such = such(&r, &me);
    let everywhere = p.get("all").and_then(|x| x.as_str()) == Some("alike");
    let all = if everywhere { Some(true) } else { p.get("all").and_then(|x| x.as_bool()) };
    if !such.is_empty() && all.is_none() {
        let by: BTreeSet<&str> = such.values().copied().collect();
        return Err(Refusal::bad("size_is_shared", format!("{} more elements have their size from the same place ({}): say \"all\": true to change them all, false to change this one", such.len(), by.into_iter().collect::<Vec<_>>().join(", ")))
            .param("all")
            .details(json!({"count": such.len()}))
            .into());
    }
    let holds = me.fields.iter().map(|f| stays(&me, keep, f)).collect::<Result<Vec<_>, _>>()?;
    let fields: Vec<J> = me.fields.iter().enumerate().map(|(i, f)| json!({"name": f.name, "before": round4(f.value), "after": round4(to[i].unwrap_or(f.value))})).collect();
    let old_sides: Vec<(f64, f64)> = me.fields.iter().enumerate().map(|(i, f)| (f.value, to[i].unwrap_or(f.value))).collect();
    let stance = me.stance;

    let mut also: BTreeSet<EntityId> = if all == Some(true) { such.keys().copied().collect() } else { BTreeSet::new() };
    if everywhere {
        also.extend(alike(&r, &me));
    }
    let others: Vec<Sized> = also.iter().filter_map(|id| Sized::of(&r, *id).ok()).collect();
    let mut of_solid: HashMap<EntityId, Vec<Change>> = HashMap::new();
    let mut plans: Vec<Plan> = Vec::new();
    let pairs: Vec<Vec<usize>> = others.iter().map(|o| paired(&me, o).unwrap_or_default()).collect();
    for (one, pair) in std::iter::once((me, (0..old_sides.len()).collect::<Vec<_>>())).chain(others.into_iter().zip(pairs)) {
        let changes = match of_solid.get(&one.prism.solid) {
            // what hands one body to many changes in one way, however they are turned
            Some(c) => c.clone(),
            None => {
                let mut c = Vec::new();
                for (i, j) in pair.iter().enumerate() {
                    let f = one.fields[*j];
                    if let Some(x) = to[i] {
                        let hold = if *j == i { holds[i] } else { 0 };
                        // the sides are told by where they look, and the axes of this one may look the other way
                        let hold = if one.id == target || hold == 0 { hold } else { stays(&one, keep, &f)? };
                        c.push(Change { way: f.way, to: x, stays: hold });
                    }
                }
                of_solid.insert(one.prism.solid, c.clone());
                c
            }
        };
        let shifts = changes.iter().map(|c| { let from = one.prism.span(c.way); Shift { u: one.prism.axis(c.way), from, to: c.span(from) } }).collect();
        let before = told(&r, one.id, &one.prism, one.stance);
        plans.push(Plan { of: one, changes, shifts, before });
    }
    let group: BTreeSet<EntityId> = plans.iter().map(|x| x.of.id).collect();
    let near = neighbours(&r, &plans, &group);
    let mut bars = super::ifc_bar_follow::bars_in(&r, &group);
    // those that lie by a rule are laid again after the edit; one that is held stays where it is
    bars.values_mut().for_each(|l| l.retain(|b| !super::ifc_lay_rebar::by_program(m, schema, *b)));
    drop(r);

    // 2. the bodies
    let mut own = Own::new(&group);
    let mut made = HashMap::new();
    let mut done: HashSet<EntityId> = HashSet::new();
    for x in &plans {
        let path = own.path(m, schema, x.of.id, &x.of.prism.path);
        let solid = *path.last().expect("a body has a path");
        if done.insert(solid) {
            let to: Vec<(Way, [f64; 2])> = x.changes.iter().zip(&x.shifts).map(|(c, s)| (c.way, s.to)).collect();
            x.of.prism.at(solid).set(m, schema, k, &to, &mut made);
        }
    }
    // 3. what the material says of the size
    materials(m, schema, k, &group, stance, &old_sides)?;
    // 4. what is in them
    let mut openings = (0usize, 0usize);
    for x in &plans {
        let (a, b) = fit_openings(m, schema, k, x.of.id, &x.shifts, t)?;
        openings = (openings.0 + a, openings.1 + b);
    }
    let shifts: BTreeMap<EntityId, Vec<Shift>> = plans.iter().map(|x| (x.of.id, x.shifts.clone())).collect();
    let bars = if with_bars { super::ifc_bar_follow::follow(m, schema, k, &bars, &shifts, t)? } else { BarsTold { left: bars.values().map(Vec::len).sum(), ..Default::default() } };
    // 5. the neighbours, where they are asked to come along
    let mut followed: BTreeSet<EntityId> = BTreeSet::new();
    if follow {
        for n in near.iter().filter(|n| n.can_follow) {
            if follow_face(m, schema, k, n, t)? {
                followed.insert(n.id);
            }
        }
    }
    // 6. what they say of themselves
    let mut left: BTreeSet<String> = BTreeSet::new();
    let (mut before, mut after) = (0.0, 0.0);
    for x in &plans {
        super::ifc_opening::fit_boxes(m, schema, k, x.of.id)?;
        let r = Reader::new(m, schema, false)?;
        let now = Sized::of(&r, x.of.id)?;
        for (c, s) in x.changes.iter().zip(&x.shifts) {
            let is = now.prism.span(c.way);
            if (0..2).any(|i| (is[i] - s.to[i]).abs() > SAME) {
                return Err(err("edit_failed", format!("the body is from {:.4} to {:.4} m along its {:?}, not from {:.4} to {:.4}", is[0], is[1], c.way, s.to[0], s.to[1])));
            }
        }
        let told_now = told(&r, x.of.id, &now.prism, now.stance);
        drop(r);
        before += x.before.net;
        after += told_now.net;
        tell(m, schema, x.of.id, &x.of.fields, &now.fields, &x.before, &told_now, &mut left)?;
        if let Some(g) = guid(m, schema, x.of.id) {
            if !t.changed.contains(&g) {
                t.changed.push(g);
            }
        }
    }

    t.info.insert("sizes".into(), json!(fields));
    t.info.insert("count".into(), json!(group.len()));
    t.info.insert("elements".into(), json!(group.iter().filter_map(|i| guid(m, schema, *i)).collect::<Vec<_>>()));
    t.info.insert("such".into(), json!(such.len()));
    t.info.insert("concrete_m3".into(), json!({"before": round4(before), "after": round4(after)}));
    t.info.insert("openings".into(), json!({"fitted": openings.0, "left": openings.1}));
    t.info.insert("bars".into(), bars.json());
    let rows: Vec<J> = near.iter().take(MANY).map(|n| n.json(m, schema, followed.contains(&n.id))).collect();
    t.info.insert("neighbours".into(), json!({"count": near.len(), "followed": followed.len(), "list": rows}));
    if !left.is_empty() {
        t.info.insert("old_size_in".into(), json!(left));
    }
    // openings that runs cut are made again through the new thickness (`ifc_penetration::follow`)
    let resized: Vec<String> = group.iter().chain(&followed).filter_map(|i| guid(m, schema, *i)).collect();
    t.info.insert("resized".into(), json!(resized));
    Ok(())
}

// ------------------------------------------------------------------------------------------- the material

/// The profile or the layers that the material of the elements has follow the body: one set for all that change, when
/// nobody else has it, else a set of their own.
fn materials(m: &mut Model, schema: &'static Schema, k: f64, group: &BTreeSet<EntityId>, stance: Stance, sides: &[(f64, f64)]) -> Result<(), ApiErr> {
    // the new entity for each old one: the way that a set is used, and the set itself
    let mut fresh: HashMap<EntityId, Option<EntityId>> = HashMap::new();
    let mut given: HashMap<EntityId, EntityId> = HashMap::new();
    let listed = slot_of(schema, "IfcRelAssociatesMaterial", "RelatedObjects")?;
    for id in group {
        for (rel, material) in materials_of(m, schema, *id) {
            let Some(set) = set_of(m, schema, material) else { continue };
            if !fresh.contains_key(&material) {
                let alone = set_users(m, schema, set).is_subset(group);
                let new = set_with(m, schema, k, set, stance, sides, alone, &mut fresh);
                let whole = match new {
                    // the way it is used says where the layers begin, which goes with the thickness
                    Some(s) if material != set => {
                        let mut way = m.get(material).cloned().expect("it was found");
                        let last = way.attributes.len();
                        if let Some(o) = ifc::attribute_slot(schema, &way.type_name, "OffsetFromReferenceLine").ok().map(|s| s.index).filter(|i| *i < last) {
                            if let Some(x) = way.attributes[o].unwrap_typed().as_f64() {
                                way.attributes[o] = IV::Real(offset(x * k, sides[0]) / k);
                            }
                        }
                        for v in &mut way.attributes {
                            if v.as_ref_id() == Some(set) {
                                *v = IV::Ref(s);
                            }
                        }
                        if alone {
                            for (i, v) in way.attributes.into_iter().enumerate() {
                                m.set_attribute(material, i, v);
                            }
                            None
                        } else {
                            Some(m.push(way))
                        }
                    }
                    Some(s) => (s != set).then_some(s),
                    None => None,
                };
                fresh.insert(material, whole);
            }
            let Some(new) = fresh[&material] else { continue };
            // the element leaves the old one, if it was its own and not its type's, and all that change share the new one
            if attr_refs(m, schema, rel, "RelatedObjects").contains(id) {
                let others = attr_refs(m, schema, rel, "RelatedObjects").len() > 1;
                if others {
                    leave_list(m, schema, rel, listed, *id);
                } else {
                    put_for(m, rel, material, new);
                    collect_garbage(m, schema, vec![material]);
                    continue;
                }
            }
            match given.get(&new) {
                Some(rel) => append_list(m, *rel, listed, *id),
                None => {
                    given.insert(new, give_material(m, schema, *id, new, rel)?);
                }
            }
        }
    }
    Ok(())
}

/// A new relationship that gives `id` a material, with the owner history of the one that it had.
pub(super) fn give_material(m: &mut Model, schema: &'static Schema, id: EntityId, material: EntityId, like: EntityId) -> Result<EntityId, ApiErr> {
    let mut e = m.get(like).cloned().unwrap_or_else(|| ifc::Entity::new("IFCRELASSOCIATESMATERIAL", vec![IV::Null; 6]));
    let at = |name: &str| slot_of(schema, "IfcRelAssociatesMaterial", name);
    let (g, objects, relating) = (at("GlobalId")?, at("RelatedObjects")?, at("RelatingMaterial")?);
    e.attributes[g] = super::ifc_edit::new_global_id("material");
    e.attributes[objects] = IV::List(vec![IV::Ref(id)]);
    e.attributes[relating] = IV::Ref(material);
    Ok(m.push(e))
}

/// Where layers begin that began at one face, or half their thickness before the middle.
fn offset(x: f64, (old, new): (f64, f64)) -> f64 {
    for part in [1.0, 0.5] {
        if (x.abs() - old * part).abs() < SAME && old > SAME {
            return x.signum() * new * part;
        }
    }
    x
}

/// The set with its profile or its layers at the new size: itself when it is theirs alone, else a copy; `None` when the
/// set never told the old size.
#[allow(clippy::too_many_arguments)]
fn set_with(m: &mut Model, schema: &'static Schema, k: f64, set: EntityId, stance: Stance, sides: &[(f64, f64)], alone: bool, known: &mut HashMap<EntityId, Option<EntityId>>) -> Option<EntityId> {
    if let Some(s) = known.get(&set) {
        return *s;
    }
    let layers = is_a(m, schema, set, "IfcMaterialLayerSet");
    let slot = |name: &str, of: &str| ifc::attribute_slot(schema, of, name).ok().map(|s| s.index);
    let real = |m: &Model, id: EntityId, name: &str| attr(m, schema, id, name).and_then(|v| v.unwrap_typed().as_f64()).map(|x| x * k);
    let list = attr_refs(m, schema, set, if layers { "MaterialLayers" } else { "MaterialProfiles" });
    let mut new: Vec<(EntityId, EntityId)> = Vec::new();
    if layers {
        let (old, now) = *sides.first().filter(|_| stance == Stance::Flat)?;
        let of: Vec<f64> = list.iter().map(|l| real(m, *l, "LayerThickness").unwrap_or(0.0)).collect();
        if (of.iter().sum::<f64>() - old).abs() > SAME {
            return None;
        }
        // the layer that carries takes the difference: the thickest one
        let (i, most) = of.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let left = most + now - old;
        if left < 1e-3 {
            return None;
        }
        let at = slot("LayerThickness", "IfcMaterialLayer")?;
        let mut e = m.get(list[i])?.clone();
        e.attributes[at] = IV::Real(tidy(left, k));
        new.push((list[i], m.push(e)));
    } else {
        for one in &list {
            let Some(profile) = attr_ref(m, schema, *one, "Profile") else { continue };
            let Some(p) = profile_with(m, schema, k, profile, sides) else { continue };
            let mut e = m.get(*one)?.clone();
            let at = slot("Profile", "IfcMaterialProfile")?;
            e.attributes[at] = IV::Ref(p);
            new.push((*one, m.push(e)));
        }
    }
    if new.is_empty() {
        return None;
    }
    let mut e = m.get(set)?.clone();
    for v in &mut e.attributes {
        match v {
            IV::List(l) => l.iter_mut().for_each(|x| {
                if let Some((_, to)) = new.iter().find(|(from, _)| x.as_ref_id() == Some(*from)) {
                    *x = IV::Ref(*to);
                }
            }),
            IV::Text(name) => *v = IV::Text(renamed(name, sides).into()),
            _ => {}
        }
    }
    let out = if alone {
        for (i, v) in e.attributes.into_iter().enumerate() {
            m.set_attribute(set, i, v);
        }
        // the old ones and their profiles, when nothing has them any more
        let gone: Vec<EntityId> = new.iter().flat_map(|(old, _)| std::iter::once(*old).chain(attr_ref(m, schema, *old, "Profile"))).collect();
        for g in gone {
            if m.reverse_index().referrers(g).is_empty() {
                collect_garbage(m, schema, vec![g]);
            }
        }
        set
    } else {
        m.push(e)
    };
    known.insert(set, Some(out));
    Some(out)
}

/// A rectangle or a circle of the old sides with the new ones.
fn profile_with(m: &mut Model, schema: &Schema, k: f64, profile: EntityId, sides: &[(f64, f64)]) -> Option<EntityId> {
    let mut e = m.get(profile)?.clone();
    let slot = |name: &str| ifc::attribute_slot(schema, &e.type_name, name).ok().map(|s| s.index);
    let near = |a: f64, b: f64| (a - b).abs() < SAME;
    let (x, y, r, name) = (slot("XDim"), slot("YDim"), slot("Radius"), slot("ProfileName"));
    let get = |i: usize| e.attributes.get(i).and_then(|v| v.unwrap_typed().as_f64()).map(|v| v * k);
    match (x, y, r, sides) {
        (Some(x), Some(y), _, [(a, a2), (b, b2)]) => {
            let (w, h) = (get(x)?, get(y)?);
            let (w, h) = if near(w, *a) && near(h, *b) { (a2, b2) } else if near(w, *b) && near(h, *a) { (b2, a2) } else { return None };
            e.attributes[x] = IV::Real(tidy(*w, k));
            e.attributes[y] = IV::Real(tidy(*h, k));
        }
        (_, _, Some(r), [(a, a2)]) if near(2.0 * get(r)?, *a) => e.attributes[r] = IV::Real(tidy(a2 / 2.0, k)),
        _ => return None,
    }
    if let Some(i) = name {
        if let Some(IV::Text(old)) = e.attributes.get(i) {
            e.attributes[i] = IV::Text(renamed(old, sides).into());
        }
    }
    Some(m.push(e))
}

// ------------------------------------------------------------------------------------------- the openings

/// Where an opening along a face goes: one that goes through does so again, one that is cut from a face stays as deep.
fn opening_at([lo, hi]: [f64; 2], s: &Shift) -> [f64; 2] {
    let by = [s.to[0] - s.from[0], s.to[1] - s.from[1]];
    match (lo <= s.from[0] + TOUCH, hi >= s.from[1] - TOUCH) {
        (true, true) => [lo + by[0], hi + by[1]],
        (true, false) => [lo + by[0], hi + by[0]],
        (false, true) => [lo + by[1], hi + by[1]],
        (false, false) => [lo, hi],
    }
}

/// The openings of an element after its faces moved: how many were set, and how many are of a shape that is not.
fn fit_openings(m: &mut Model, schema: &'static Schema, k: f64, id: EntityId, shifts: &[Shift], t: &mut Touched) -> Result<(usize, usize), ApiErr> {
    let (mut fitted, mut left) = (0, 0);
    for o in ifc::openings_of(m, schema, id).unwrap_or_default() {
        let Ok(p) = Prism::of(m, schema, o) else {
            left += 1;
            continue;
        };
        let mut to = Vec::new();
        let mut known = true;
        for s in shifts {
            match p.along(s.u) {
                Some((way, forward)) => {
                    let [a, b] = p.span(way);
                    let (is, back) = if forward { ([a, b], false) } else { ([-b, -a], true) };
                    let new = opening_at(is, s);
                    if (0..2).any(|i| (new[i] - is[i]).abs() > 1e-7) {
                        to.push((way, if back { [-new[1], -new[0]] } else { new }));
                    }
                }
                None => known = false,
            }
        }
        if !known {
            left += 1;
        }
        if to.is_empty() {
            continue;
        }
        let group = BTreeSet::from([o]);
        let path = Own::new(&group).path(m, schema, o, &p.path);
        p.at(*path.last().expect("a body has a path")).set(m, schema, k, &to, &mut HashMap::new());
        super::ifc_opening::fit_boxes(m, schema, k, o)?;
        fitted += 1;
        if let Some(g) = guid(m, schema, o) {
            t.changed.push(g);
        }
    }
    Ok((fitted, left))
}

// ------------------------------------------------------------------------------------------- the neighbours

struct Near {
    id: EntityId,
    kind: &'static str,
    /// By how much the new face is in it (above 0) or away from it (below).
    by: f64,
    /// The face that it ends at: the direction out of the element, where it was and where it is, along that.
    out: V3,
    from: f64,
    to: f64,
    can_follow: bool,
}

impl Near {
    fn json(&self, m: &Model, schema: &Schema, followed: bool) -> J {
        let mut out = json!({"guid": guid(m, schema, self.id), "name": name_of_prop(m, schema, self.id), "kind": self.kind, "by": round4(self.by.abs()), "now": if self.by > 0.0 { "overlap" } else { "gap" }});
        if followed {
            out["now"] = json!("follows");
        }
        out
    }
}

/// The part of two triangles in a plane that they have in common.
pub(super) fn common_area(a: [[f64; 2]; 3], b: [[f64; 2]; 3]) -> f64 {
    let turn = |t: &[[f64; 2]]| -> f64 { (0..t.len()).map(|i| { let (p, q) = (t[i], t[(i + 1) % t.len()]); p[0] * q[1] - q[0] * p[1] }).sum::<f64>() / 2.0 };
    let mut poly: Vec<[f64; 2]> = a.to_vec();
    let sign = turn(&b).signum();
    for i in 0..3 {
        let (p, q) = (b[i], b[(i + 1) % 3]);
        let side = |x: [f64; 2]| sign * ((q[0] - p[0]) * (x[1] - p[1]) - (q[1] - p[1]) * (x[0] - p[0]));
        let mut next = Vec::with_capacity(poly.len() + 1);
        for j in 0..poly.len() {
            let (c, d) = (poly[j], poly[(j + 1) % poly.len()]);
            let (sc, sd) = (side(c), side(d));
            if sc >= 0.0 {
                next.push(c);
            }
            if sc * sd < 0.0 {
                let f = sc / (sc - sd);
                next.push([c[0] + (d[0] - c[0]) * f, c[1] + (d[1] - c[1]) * f]);
            }
        }
        poly = next;
        if poly.len() < 3 {
            return 0.0;
        }
    }
    turn(&poly).abs()
}

/// The triangles of a body that look along `out`, or `least` of that way: where they are along it, and what they are in
/// the plane across.
pub(super) fn faces(b: &Body, out: V3, across: [V3; 2], least: f64) -> Vec<(f64, [[f64; 2]; 3])> {
    let whole = volume_of(&b.tris).signum();
    b.tris
        .iter()
        .filter_map(|t| {
            let n = unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))?;
            (dot(n, out) * whole > least).then(|| (dot(t[0], out), t.map(|p| [dot(p, across[0]), dot(p, across[1])])))
        })
        .collect()
}

/// What the moved faces run into, or leave: elements that touch a face, or stand closer to it than it moves.
fn neighbours(r: &Reader, plans: &[Plan], group: &BTreeSet<EntityId>) -> Vec<Near> {
    let (m, schema) = (r.m, r.schema);
    let ids: Vec<EntityId> = ids_of(m, schema, "IfcElement")
        .into_iter()
        .filter(|id| !group.contains(id) && !["IfcFeatureElement", "IfcReinforcingElement", "IfcVirtualElement", "IfcElementAssembly"].iter().any(|c| schema.entity(c).is_some() && is_a(m, schema, *id, c)))
        .filter(|id| attr_ref(m, schema, *id, "Representation").is_some())
        .collect();
    let all = bodies(m, &ids, true);
    let mine: HashMap<EntityId, Body> = bodies(m, &group.iter().copied().collect::<Vec<_>>(), true).into_iter().map(|b| (b.id, b)).collect();
    let mut found: BTreeMap<EntityId, Near> = BTreeMap::new();
    for x in plans {
        let Some(body) = mine.get(&x.of.id) else { continue };
        for s in &x.shifts {
            for (i, sign) in [(0, -1.0), (1, 1.0)] {
                let (from, to) = (s.from[i] * sign, s.to[i] * sign);
                let grows = to - from;
                if grows.abs() < SAME {
                    continue;
                }
                let out = s.u.map(|c| c * sign);
                let hint = if out[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
                let Some(a) = unit(cross(hint, out)) else { continue };
                let across = [a, cross(out, a)];
                let own: Vec<_> = faces(body, out, across, 0.99).into_iter().filter(|(at, _)| (at - from).abs() < TOUCH).collect();
                let reach = grows.max(0.0) + TOUCH;
                for n in &all {
                    if (0..3).any(|k| n.lo[k] > body.hi[k] + reach || n.hi[k] < body.lo[k] - reach) {
                        continue;
                    }
                    let back = out.map(|c| -c);
                    let meets = |at: f64| if grows > 0.0 { at > from - TOUCH && at < to - SAME * 5.0 } else { (at - from).abs() < TOUCH };
                    let mut nearest: Option<f64> = None;
                    for (at, tri) in faces(n, back, across, 0.99) {
                        let at = -at;
                        if meets(at) && own.iter().any(|(_, f)| common_area(tri, *f) > 1e-4) {
                            nearest = Some(nearest.map_or(at, |x: f64| x.min(at)));
                        }
                    }
                    let Some(at) = nearest else { continue };
                    let by = if grows > 0.0 { to - at.max(from) } else { grows };
                    let kind = r.shown_as(n.id);
                    let can_follow = matches!(kind, "wall" | "column") && (at - from).abs() < TOUCH && out[2].abs() > 0.99 && r.kind(n.id).is_some();
                    let one = Near { id: n.id, kind, by, out, from: at, to, can_follow };
                    match found.get(&n.id) {
                        Some(old) if old.by.abs() >= by.abs() => {}
                        _ => {
                            found.insert(n.id, one);
                        }
                    }
                }
            }
        }
    }
    let mut out: Vec<Near> = found.into_values().collect();
    out.sort_by(|a, b| b.by.abs().total_cmp(&a.by.abs()).then(a.id.cmp(&b.id)));
    out
}

/// A wall or a column that ended at the old face ends at the new one; `false` for a body that is not set.
fn follow_face(m: &mut Model, schema: &'static Schema, k: f64, n: &Near, t: &mut Touched) -> Result<bool, ApiErr> {
    let Ok(p) = Prism::of(m, schema, n.id) else { return Ok(false) };
    let Some((way, forward)) = p.along(n.out) else { return Ok(false) };
    let [a, b] = p.span(way);
    // along the direction out of the element that moved: its first end is the one at the face
    let is = if forward { [a, b] } else { [-b, -a] };
    let ours = prop_real(m, schema, n.id, super::ifc_walls::WALL_SET, "Height").map(|h| h * k);
    if (is[0] - n.from).abs() > TOUCH || is[1] - n.to < LEAST * 5.0 || prop_real(m, schema, n.id, super::ifc_walls::WALL_SET, "HeightEnd").is_some() {
        return Ok(false);
    }
    let r = Reader::new(m, schema, false)?;
    let before = told(&r, n.id, &p, Stance::Flat);
    drop(r);
    let to = [n.to, is[1]];
    let group = BTreeSet::from([n.id]);
    let path = Own::new(&group).path(m, schema, n.id, &p.path);
    p.at(*path.last().expect("a body has a path")).set(m, schema, k, &[(way, if forward { to } else { [-to[1], -to[0]] })], &mut HashMap::new());
    super::ifc_opening::fit_boxes(m, schema, k, n.id)?;
    if let Some(h) = ours {
        super::ifc_mep::write_props(m, schema, vec![(n.id, super::ifc_walls::WALL_SET.to_string(), "Height".to_string(), json!((h + is[0] - n.to) / k), Some("IFCPOSITIVELENGTHMEASURE"))], t)?;
        super::ifc_standard::put_quantities(m, schema, n.id)?;
    } else {
        let field = |x: f64| Field { name: "height", way, value: x, forward: true };
        let r = Reader::new(m, schema, false)?;
        let now = told(&r, n.id, &Prism::of(m, schema, n.id)?, Stance::Flat);
        drop(r);
        tell(m, schema, n.id, &[field(is[1] - is[0])], &[field(is[1] - n.to)], &before, &now, &mut BTreeSet::new())?;
    }
    if let Some(g) = guid(m, schema, n.id) {
        if !t.changed.contains(&g) {
            t.changed.push(g);
        }
    }
    Ok(true)
}

// ------------------------------------------------------------------------------------------- what is written of it

/// The factor to metres of a kind of unit, or of a unit that a value has of its own.
fn to_metres(m: &Model, kind: &str, own: Option<EntityId>) -> f64 {
    use ifc::properties::{project_unit_for, unit};
    let u = own.and_then(|id| unit(m, id)).or_else(|| project_unit_for(m, kind).map(|(_, u)| u));
    u.and_then(|u| super::ifc_look::to_si(m, &u)).unwrap_or(1.0)
}

/// What a name says a length is of.
fn length_of(name: &str) -> Option<&'static [&'static str]> {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if has(&["length", "perimeter", "elevation", "level", "span", "offset", "cover", "länge", "длина", "периметр", "отметка"]) {
        None
    } else if has(&["thick", "dicke", "толщина"]) {
        Some(&["thickness", "width", "depth"])
    } else if has(&["width", "breite", "ширина"]) || n == "b" {
        Some(&["width", "thickness"])
    } else if has(&["depth", "height", "höhe", "высота", "tiefe"]) || n == "h" {
        Some(&["depth", "height", "thickness"])
    } else {
        None
    }
}

/// The numbers in the sets of an element that told the old size tell the new one: a number is known by what it was, so
/// the sets of every program are kept true and no number is made up. The sets that are not the element's own and still
/// tell the old size are named in `left`.
#[allow(clippy::too_many_arguments)]
pub(super) fn tell(m: &mut Model, schema: &'static Schema, id: EntityId, was: &[Field], is: &[Field], before: &Told, after: &Told, left: &mut BTreeSet<String>) -> Result<(), ApiErr> {
    let near = |a: f64, b: f64| b > 0.0 && (a - b).abs() < 2e-3 * b;
    let whole = |name: &str| ["gross", "brutto", "брутто"].iter().any(|w| name.to_lowercase().contains(w));
    let volume = |name: &str, x: f64| {
        let known = if whole(name) { [(before.gross, after.gross); 2] } else { [(before.net, after.net), (before.gross, after.gross)] };
        known.into_iter().find(|(a, _)| near(x, *a)).map(|(_, b)| b)
    };
    let area = |name: &str, x: f64| {
        let along = before.areas.zip(after.areas).and_then(|(a, b)| (0..3).find(|i| near(x, a[*i])).map(|i| b[i]));
        // of what lies: the plan, less its openings
        let plan = before.thick.zip(after.thick).filter(|(a, _)| !whole(name) && near(x, before.net / a)).map(|(_, b)| after.net / b);
        along.or(plan)
    };
    let length = |name: &str, x: f64| {
        let names = length_of(name)?;
        was.iter().zip(is).find(|(a, b)| names.contains(&a.name) && (a.value - x).abs() < SAME && (a.value - b.value).abs() > SAME / 10.0).map(|(_, b)| b.value)
    };
    let mut units: HashMap<(&'static str, Option<EntityId>), f64> = HashMap::new();
    for rel in relations_of(m, schema, id, "IfcRelDefinesByProperties", "RelatedObjects")? {
        for set in refs_of(attr(m, schema, rel, "RelatingPropertyDefinition")) {
            let quantities = is_a(m, schema, set, "IfcElementQuantity");
            let list = if quantities { "Quantities" } else { "HasProperties" };
            let alone = m.reverse_index().referrers(set).iter().map(|r| r.from).collect::<BTreeSet<_>>().iter().map(|u| attr_refs(m, schema, *u, "RelatedObjects").len().max(1)).sum::<usize>() == 1;
            for prop in attr_refs(m, schema, set, list) {
                let class = m.get(prop).map(|e| e.type_name.to_string()).unwrap_or_default();
                let (slot, measure) = match super::ifc_edit::quantity_slot(&class) {
                    Some((slot, measure)) => (slot, measure.to_string()),
                    None if class.eq_ignore_ascii_case("IFCPROPERTYSINGLEVALUE") => match attr(m, schema, prop, "NominalValue") {
                        Some(IV::Typed { type_name, .. }) => ("NominalValue", type_name.to_ascii_uppercase()),
                        _ => continue,
                    },
                    None => continue,
                };
                let Some(x) = attr(m, schema, prop, slot).and_then(|v| v.unwrap_typed().as_f64()) else { continue };
                let name = name_of_prop(m, schema, prop).unwrap_or_default();
                let own = attr_ref(m, schema, prop, "Unit");
                let mut k = |kind: &'static str| *units.entry((kind, own)).or_insert_with(|| to_metres(m, kind, own));
                let new = match measure.as_str() {
                    "IFCLENGTHMEASURE" | "IFCPOSITIVELENGTHMEASURE" | "IFCNONNEGATIVELENGTHMEASURE" => { let k = k("LENGTHUNIT"); length(&name, x * k).map(|x| tidy(x, k)) }
                    "IFCAREAMEASURE" => { let k = k("AREAUNIT"); area(&name, x * k).map(|x| tidy(x, k)) }
                    "IFCVOLUMEMEASURE" => { let k = k("VOLUMEUNIT"); volume(&name, x * k).map(|x| tidy(x, k)) }
                    // concrete weighs as much as there is of it
                    "IFCMASSMEASURE" if name.to_lowercase().contains("weight") || name.to_lowercase().contains("mass") => {
                        let (a, b) = if whole(&name) { (before.gross, after.gross) } else { (before.net, after.net) };
                        (a > 0.0 && (a - b).abs() > 1e-9).then(|| (x * b / a * 1e6).round() / 1e6)
                    }
                    _ => None,
                };
                let Some(new) = new.filter(|n| (n - x).abs() > 1e-9 * x.abs()) else { continue };
                if !alone {
                    left.insert(format!("{}.{name}", name_of_prop(m, schema, set).unwrap_or_default()));
                    continue;
                }
                let value = if slot == "NominalValue" { IV::Typed { type_name: measure.as_str().into(), value: Box::new(IV::Real(new)) } } else { IV::Real(new) };
                write_member(m, schema, set, list, prop, slot, value, &mut Touched::default())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_opening_stays_through_and_a_recess_stays_as_deep() {
        let s = Shift { u: [0.0, 0.0, 1.0], from: [3.0, 3.2], to: [2.98, 3.2] };
        let near = |a: [f64; 2], b: [f64; 2]| assert!((a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9, "{a:?} {b:?}");
        near(opening_at([2.9, 3.3], &s), [2.88, 3.3]);
        near(opening_at([3.0, 3.2], &s), [2.98, 3.2]);
        near(opening_at([3.0, 3.05], &s), [2.98, 3.03]);
        near(opening_at([3.15, 3.2], &s), [3.15, 3.2]);
        near(opening_at([3.05, 3.1], &s), [3.05, 3.1]);
    }

    #[test]
    fn two_triangles_share_what_lies_in_both() {
        let t = [[0.0, 0.0], [2.0, 0.0], [0.0, 2.0]];
        assert!((common_area(t, t) - 2.0).abs() < 1e-12);
        assert!((common_area(t, [[0.0, 0.0], [0.0, 2.0], [2.0, 0.0]]) - 2.0).abs() < 1e-12);
        assert!((common_area(t, [[1.0, 0.0], [3.0, 0.0], [1.0, 2.0]]) - 0.5).abs() < 1e-12);
        assert_eq!(common_area(t, [[5.0, 5.0], [6.0, 5.0], [5.0, 6.0]]), 0.0);
    }

    #[test]
    fn layers_begin_where_their_face_is() {
        assert_eq!(offset(-0.2, (0.2, 0.22)), -0.22);
        assert_eq!(offset(0.1, (0.2, 0.22)), 0.11);
        assert_eq!(offset(0.0, (0.2, 0.22)), 0.0);
        assert_eq!(offset(0.05, (0.2, 0.22)), 0.05);
    }
}
