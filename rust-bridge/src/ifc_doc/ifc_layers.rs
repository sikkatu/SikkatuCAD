// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The layers in front of a wall that are elements of their own: an `IfcCovering` for the insulation and one for the facing,
//! each with its body, tied to the wall with `IfcRelCoversBldgElements`. SIKKATU writes the outside walls of a house so, and
//! other programs do.
//!
//! What happens to the wall happens to them in the same step: they go and turn with it (`ifc_mount.rs` moves them), are
//! copied and deleted with it, and an opening that comes into the wall, goes along it, gets another size or is taken out does
//! the same in every layer. A layer has its openings in its outline and not as elements, so the outline is drawn anew: what
//! the opening left is filled up, and what it takes now is cut out.

use std::collections::{BTreeMap, HashMap};

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use i_overlay::i_float::int::point::IntPoint;
use ifc::geometry::Transform;
use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{named, run_batch};
use super::ifc_curve::Curves;
use super::ifc_edit::{apply_pt, collect_garbage, dot, guid, invert, is_a, lin, place_delta, push, read_axis3, unit, Touched, IV, V3};
use super::ifc_mep::{attr_ref, attr_refs};
use super::ifc_penetration::bodies;
use super::ifc_prism::tidy;
use super::ifc_shape::sub;
use super::ifc_walls::representation;
use super::*;

type IP = IntPoint<i64>;
type Tri = [V3; 3];

const REL: &str = "IFCRELCOVERSBLDGELEMENTS";
/// Hundredths of a millimetre: the grid that outlines are counted on.
const FINE: f64 = 100_000.0;
/// So far beyond an opening the gap that it left in a layer may go: a threshold, a lintel. Metres.
const BEYOND: f64 = 0.3;

/// The coverings of each element that has some.
fn covered(m: &Model, schema: &Schema) -> BTreeMap<EntityId, Vec<EntityId>> {
    let mut out: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
    for rel in m.ids_of_type(REL).iter().copied() {
        let Some(host) = attr_ref(m, schema, rel, "RelatingBuildingElement") else { continue };
        let list = out.entry(host).or_default();
        for c in attr_refs(m, schema, rel, "RelatedCoverings") {
            if m.contains(c) && !list.contains(&c) {
                list.push(c);
            }
        }
    }
    out
}

/// The coverings of an element.
pub(super) fn on(m: &Model, schema: &Schema, host: EntityId) -> Vec<EntityId> {
    if m.ids_of_type(REL).is_empty() { Vec::new() } else { covered(m, schema).remove(&host).unwrap_or_default() }
}

/// The coverings of all walls.
pub(super) fn of_walls(m: &Model, schema: &Schema) -> Vec<EntityId> {
    covered(m, schema).into_iter().filter(|(h, _)| is_a(m, schema, *h, "IfcWall")).flat_map(|x| x.1).collect()
}

/// Layers that were copied belong to `host` and to nothing else: a copy comes with the ties of what it was made from.
fn tie(m: &mut Model, schema: &'static Schema, host: EntityId, layers: &[EntityId]) -> Result<(), ApiErr> {
    if let Ok(slot) = ifc::attribute_slot(schema, "IfcRelCoversBldgElements", "RelatedCoverings") {
        for rel in m.ids_of_type(REL).to_vec() {
            let all = attr_refs(m, schema, rel, "RelatedCoverings");
            let rest: Vec<IV> = all.iter().filter(|c| !layers.contains(c)).map(|c| IV::Ref(*c)).collect();
            if rest.len() < all.len() && !rest.is_empty() {
                m.set_attribute(rel, slot.index, IV::List(rest));
            }
        }
    }
    let mut rel = named(&[("RelatingBuildingElement", IV::Ref(host)), ("RelatedCoverings", IV::List(layers.iter().map(|l| IV::Ref(*l)).collect()))]);
    if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        if let Some(o) = super::ifc_author::first_of(m, "IFCOWNERHISTORY") {
            rel.push(("OwnerHistory".into(), IV::Ref(o)));
        }
    }
    run_batch(m, schema, &[AuthorOp::Create { type_name: "IfcRelCoversBldgElements".into(), attributes: rel }], 0).map(|_| ())
}

/// A copy of an element has layers of its own: those of `from` once more, `by` away, on `to`.
pub(super) fn copy_with(m: &mut Model, schema: &'static Schema, from: EntityId, to: EntityId, by: V3) -> Result<Vec<EntityId>, ApiErr> {
    let mut out = Vec::new();
    for l in on(m, schema, from) {
        let Some(copy) = super::ifc_author::copy_whole(m, schema, l)?.first().map(|x| x.1) else { continue };
        let mut scratch = Touched::default();
        place_delta(m, schema, copy, Transform { basis: Transform::identity().basis, origin: by }, &mut scratch)?;
        out.push(copy);
    }
    if !out.is_empty() {
        tie(m, schema, to, &out)?;
    }
    Ok(out)
}

/// Elements were copied together with their layers, as `map` has them: the copies belong to one another as well.
pub(super) fn copied(m: &mut Model, schema: &'static Schema, map: &HashMap<EntityId, EntityId>) -> Result<(), ApiErr> {
    for (host, layers) in covered(m, schema) {
        let Some(to) = map.get(&host).copied() else { continue };
        let copies: Vec<EntityId> = layers.iter().filter_map(|l| map.get(l).copied()).collect();
        if !copies.is_empty() {
            tie(m, schema, to, &copies)?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------- following

struct Covered {
    host: EntityId,
    layers: Vec<(EntityId, Transform)>,
    /// The bodies of its openings, in the world.
    openings: BTreeMap<EntityId, Vec<Tri>>,
    /// Its two faces, when the edit gives it another thickness.
    faces: Option<Faces>,
}

/// The faces of a wall: the way across it, and how far along that way both are in the world.
struct Faces {
    across: V3,
    at: [f64; 2],
}

/// The axis of a wall is the `x` of its frame.
fn faces(m: &Model, host: EntityId) -> Option<Faces> {
    let f = world(m, host)?;
    let (back, across) = (invert(&f), lin(&f, [0.0, 1.0, 0.0]));
    let body = bodies(m, &[host], true).pop()?;
    let y = body.tris.iter().flatten().map(|p| apply_pt(&back, *p)[1]).fold([f64::INFINITY, f64::NEG_INFINITY], |s, y| [s[0].min(y), s[1].max(y)]);
    (y[1] > y[0]).then(|| Faces { across, at: y.map(|y| y + dot(across, f.origin)) })
}

/// What is known of the walls with layers before an edit.
pub(super) struct Before(Vec<Covered>);

fn world(m: &Model, id: EntityId) -> Option<Transform> {
    let units = ifc::geometry::units::resolve(m).ok()?;
    ifc::product_world_transform(m, &units, id).ok()
}

/// The middle of the box round a body.
fn middle(m: &Model, id: EntityId) -> Option<V3> {
    let body = bodies(m, &[id], true).pop()?;
    let b = body.tris.iter().flatten().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |s, p| [[0, 1, 2].map(|i| s[0][i].min(p[i])), [0, 1, 2].map(|i| s[1][i].max(p[i]))]);
    b[0][0].is_finite().then(|| [0, 1, 2].map(|i| (b[0][i] + b[1][i]) / 2.0))
}

fn openings(m: &Model, schema: &Schema, host: EntityId) -> BTreeMap<EntityId, Vec<Tri>> {
    let ids = ifc::openings_of(m, schema, host).unwrap_or_default();
    if ids.is_empty() { BTreeMap::new() } else { bodies(m, &ids, true).into_iter().map(|b| (b.id, b.tris)).collect() }
}

/// Taken before an edit; nothing for a model whose walls have no layers in front of them.
pub(super) fn before(m: &Model, schema: &Schema, action: &str) -> Option<Before> {
    if m.ids_of_type(REL).is_empty() || matches!(action, "set_attr" | "set_prop" | "set_prop_batch" | "number_rebar" | "lay_rebar" | "freeze_rebar" | "add_spaces") {
        return None;
    }
    let walls = covered(m, schema).into_iter().filter(|(h, _)| is_a(m, schema, *h, "IfcWall"));
    Some(Before(walls.map(|(host, l)| Covered { host, layers: l.into_iter().filter_map(|i| Some((i, world(m, i)?))).collect(), openings: openings(m, schema, host), faces: if action == "set_wall_layers" { faces(m, host) } else { None } }).collect()))
}

/// After the edit: layers of a wall that is gone go too, and the layers of a wall whose openings are not what they were get
/// the same openings.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, was: Option<Before>, t: &mut Touched) -> Result<(), ApiErr> {
    let mut left = 0;
    for w in was.into_iter().flat_map(|b| b.0) {
        if !m.contains(w.host) || !is_a(m, schema, w.host, "IfcWall") {
            let gone = !m.contains(w.host);
            for (l, _) in &w.layers {
                if gone && m.contains(*l) {
                    super::ifc_edit::delete(m, schema, *l, t)?;
                }
            }
            continue;
        }
        let mut now = openings(m, schema, w.host);
        // a wall that was split has given some of them to its other part: in the layer they are where they were
        let given: Vec<EntityId> = w.openings.keys().filter(|o| !now.contains_key(o) && m.contains(**o)).copied().collect();
        now.extend(bodies(m, &given, true).into_iter().map(|b| (b.id, b.tris)));
        // a wall of another thickness has its face elsewhere
        if let (Some(a), Some(b)) = (&w.faces, faces(m, w.host)) {
            for (l, old) in &w.layers {
                let (Some(at), Some(new)) = (middle(m, *l), world(m, *l)) else { continue };
                let gone = dot(a.across, sub(new.origin, old.origin));
                let side = usize::from(dot(a.across, at) - gone > (a.at[0] + a.at[1]) / 2.0);
                let by = b.at[side] - a.at[side] - gone;
                if by.abs() > 1e-6 {
                    place_delta(m, schema, *l, Transform { basis: Transform::identity().basis, origin: a.across.map(|x| x * by) }, t)?;
                    t.changed.extend(guid(m, schema, *l).filter(|g| !t.changed.contains(g)));
                }
            }
        }
        for (l, old) in &w.layers {
            if !m.contains(*l) {
                continue;
            }
            let Some(new) = world(m, *l) else { continue };
            // the openings as the layer has them: the same when both have gone the same way
            let local = |f: &Transform, tris: &[Tri]| -> Vec<Tri> { let back = invert(f); tris.iter().map(|t| t.map(|p| apply_pt(&back, p))).collect() };
            let (mut fill, mut cut) = (Vec::new(), Vec::new());
            let ids: std::collections::BTreeSet<EntityId> = w.openings.keys().chain(now.keys()).copied().collect();
            for o in ids {
                let (a, b) = (w.openings.get(&o).map(|x| local(old, x)), now.get(&o).map(|x| local(&new, x)));
                if let (Some(a), Some(b)) = (&a, &b) {
                    if a.len() == b.len() && a.iter().flatten().zip(b.iter().flatten()).all(|(p, q)| (0..3).all(|i| (p[i] - q[i]).abs() < 1e-4)) {
                        continue;
                    }
                }
                fill.extend(a);
                cut.extend(b);
            }
            if fill.is_empty() && cut.is_empty() {
                continue;
            }
            match pierce(m, schema, *l, &fill, &cut)? {
                Some(true) => {
                    if let Some(g) = guid(m, schema, *l).filter(|g| !t.changed.contains(g)) {
                        t.changed.push(g);
                    }
                }
                Some(false) => {}
                None => left += 1,
            }
        }
    }
    if left > 0 {
        t.info.insert("layers_left".into(), json!(left));
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------- the outline of a layer

/// Whether the body has changed; nothing when it is no outline that is pushed through the wall.
fn pierce(m: &mut Model, schema: &'static Schema, layer: EntityId, fill: &[Vec<Tri>], cut: &[Vec<Tri>]) -> Result<Option<bool>, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let k = units.length_to_metres;
    let Some(rep) = representation(m, schema, layer, "Body") else { return Ok(None) };
    let items = attr_refs(m, schema, rep, "Items");
    // all of it is read first: a body is changed as a whole or not at all
    let mut work = Vec::new();
    for solid in &items {
        let Some(s) = Slab::read(m, schema, k, units.angle_to_radians.unwrap_or(1.0), *solid) else { return Ok(None) };
        let list = |of: &[Vec<Tri>]| -> Option<Vec<Vec<Vec<IP>>>> { of.iter().map(|o| s.shadow(o)).collect() };
        let (Some(fill), Some(cut)) = (list(fill), list(cut)) else { return Ok(None) };
        let made = redrawn(&s.region, &fill, &cut);
        if made != s.region {
            work.push((*solid, s, made));
        }
    }
    if work.is_empty() {
        return Ok(Some(false));
    }
    let mut list: Vec<EntityId> = items.clone();
    let mut old = Vec::new();
    for (solid, s, made) in work {
        old.push(s.profile);
        let fresh: Vec<EntityId> = made.iter().map(|shape| s.outline(m, k, shape)).collect();
        let at = list.iter().position(|x| *x == solid).unwrap_or(0);
        let Some((first, more)) = fresh.split_first() else {
            // nothing of this part is left
            if list.len() > 1 {
                list.remove(at);
                old.push(solid);
            }
            continue;
        };
        let twin = m.get(solid).cloned();
        m.set_attribute(solid, 0, IV::Ref(*first));
        for f in more {
            let Some(mut e) = twin.clone() else { continue };
            e.attributes[0] = IV::Ref(*f);
            let id = m.push(e);
            list.insert(at + 1, id);
        }
    }
    if list != items {
        if let Ok(slot) = ifc::attribute_slot(schema, "IfcShapeRepresentation", "Items") {
            m.set_attribute(rep, slot.index, IV::List(list.into_iter().map(IV::Ref).collect()));
        }
    }
    collect_garbage(m, schema, old);
    Ok(Some(true))
}

/// One solid of a layer: an outline that is pushed.
struct Slab {
    profile: EntityId,
    /// From the frame of the layer to that of the outline.
    back: Transform,
    /// The way that it is pushed, in the frame of the layer.
    way: V3,
    region: Vec<Vec<Vec<IP>>>,
}

fn even(loops: &[Vec<IP>], rule: FillRule) -> Vec<Vec<Vec<IP>>> {
    loops.to_vec().overlay(&Vec::<Vec<IP>>::new(), OverlayRule::Subject, rule)
}

impl Slab {
    fn read(m: &Model, schema: &Schema, k: f64, angle: f64, solid: EntityId) -> Option<Slab> {
        let class = |id: EntityId| m.get(id).map(|e| e.type_name.to_ascii_uppercase()).unwrap_or_default();
        if class(solid) != "IFCEXTRUDEDAREASOLID" {
            return None;
        }
        let curves = Curves { m, schema, length: k, angle };
        let frame = match attr_ref(m, schema, solid, "Position") {
            Some(p) => read_axis3(m, p, k).ok()?,
            None => Transform::identity(),
        };
        let way = attr_ref(m, schema, solid, "ExtrudedDirection").and_then(|d| curves.direction(d)).and_then(unit)?;
        if way[2].abs() < 0.9999 {
            return None;
        }
        let profile = attr_ref(m, schema, solid, "SweptArea")?;
        if !matches!(class(profile).as_str(), "IFCARBITRARYCLOSEDPROFILEDEF" | "IFCARBITRARYPROFILEDEFWITHVOIDS") {
            return None;
        }
        let inner = if class(profile).ends_with("VOIDS") { attr_refs(m, schema, profile, "InnerCurves") } else { Vec::new() };
        let mut loops = Vec::new();
        for c in std::iter::once(attr_ref(m, schema, profile, "OuterCurve")?).chain(inner) {
            let line = curves.line(c).filter(|l| l.arcs.is_empty())?;
            loops.push(line.points.iter().map(|p| fine([p[0], p[1]])).collect::<Vec<IP>>());
        }
        Some(Slab { profile, back: invert(&frame), way: lin(&frame, way), region: even(&loops, FillRule::EvenOdd) })
    }

    /// What an opening takes of the outline; nothing when it does not go through square to it.
    fn shadow(&self, tris: &[Tri]) -> Option<Vec<Vec<IP>>> {
        let mut loops = Vec::new();
        for t in tris {
            let n = super::ifc_edit::cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let mut c: Vec<IP> = t.iter().map(|p| apply_pt(&self.back, *p)).map(|p| fine([p[0], p[1]])).collect();
            // a side of the opening that leans would have another shadow than its cut
            if unit(n).is_some_and(|n| { let d = dot(n, self.way).abs(); d > 1e-3 && d < 0.999 }) {
                return None;
            }
            let twice = (c[1].x - c[0].x) as i128 * (c[2].y - c[0].y) as i128 - (c[2].x - c[0].x) as i128 * (c[1].y - c[0].y) as i128;
            if twice == 0 {
                continue;
            }
            if twice < 0 {
                c.reverse();
            }
            loops.push(c);
        }
        Some(even(&loops, FillRule::NonZero).into_iter().flatten().collect())
    }

    /// An outline as a profile of the file.
    fn outline(&self, m: &mut Model, k: f64, shape: &[Vec<IP>]) -> EntityId {
        let mut curves: Vec<IV> = Vec::new();
        for l in shape {
            let points: Vec<IV> = l.iter().map(|p| IV::Ref(push(m, "IFCCARTESIANPOINT", vec![IV::List([p.x, p.y].iter().map(|x| IV::Real(tidy(*x as f64 / FINE, k))).collect())]))).collect();
            curves.push(IV::Ref(push(m, "IFCPOLYLINE", vec![IV::List(points.iter().chain(points.first()).cloned().collect())])));
        }
        let name = m.get(self.profile).and_then(|e| e.attributes.get(1)).cloned().unwrap_or(IV::Null);
        let area = IV::Enum("AREA".into());
        let outer = curves.remove(0);
        if curves.is_empty() {
            push(m, "IFCARBITRARYCLOSEDPROFILEDEF", vec![area, name, outer])
        } else {
            push(m, "IFCARBITRARYPROFILEDEFWITHVOIDS", vec![area, name, outer, IV::List(curves)])
        }
    }
}

fn fine(p: [f64; 2]) -> IP {
    IntPoint::new((p[0] * FINE).round() as i64, (p[1] * FINE).round() as i64)
}

fn bounds(loops: &[Vec<IP>]) -> [i64; 4] {
    loops.iter().flatten().fold([i64::MAX, i64::MAX, i64::MIN, i64::MIN], |b, p| [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)])
}

fn frame(b: [i64; 4]) -> Vec<Vec<IP>> {
    vec![vec![IntPoint::new(b[0], b[1]), IntPoint::new(b[2], b[1]), IntPoint::new(b[2], b[3]), IntPoint::new(b[0], b[3])]]
}

/// The outline without the gaps of the openings `fill`, and with those of `cut`.
fn redrawn(region: &[Vec<Vec<IP>>], fill: &[Vec<Vec<IP>>], cut: &[Vec<Vec<IP>>]) -> Vec<Vec<Vec<IP>>> {
    let mut now: Vec<Vec<IP>> = region.iter().flatten().cloned().collect();
    if now.is_empty() {
        return Vec::new();
    }
    let whole = frame(bounds(&now));
    let gaps = whole.overlay(&now, OverlayRule::Difference, FillRule::NonZero);
    for f in fill.iter().filter(|f| !f.is_empty()) {
        let b = bounds(f);
        let far = (BEYOND * FINE) as i64;
        let near = |g: &[Vec<IP>]| { let g = bounds(g); g[0] >= b[0] - far && g[1] >= b[1] - far && g[2] <= b[2] + far && g[3] <= b[3] + far };
        // the whole gap when it is that of the opening; of a larger one, as beside a column, only what the opening took
        let own: Vec<Vec<IP>> = gaps.iter().filter(|g| near(g) && !g.overlay(f, OverlayRule::Intersect, FillRule::NonZero).is_empty()).flatten().cloned().collect();
        let own = if own.is_empty() { f.overlay(&whole, OverlayRule::Intersect, FillRule::NonZero).into_iter().flatten().collect() } else { own };
        if !own.is_empty() {
            now = now.overlay(&own, OverlayRule::Union, FillRule::NonZero).into_iter().flatten().collect();
        }
    }
    for c in cut.iter().filter(|c| !c.is_empty()) {
        now = now.overlay(c, OverlayRule::Difference, FillRule::NonZero).into_iter().flatten().collect();
    }
    even(&now, FillRule::NonZero)
}

/// A layer as the report of its wall has it: what it is, its material and how thick it is.
pub(super) fn told(m: &Model, schema: &Schema, host: EntityId) -> Vec<J> {
    let layers = on(m, schema, host);
    if layers.is_empty() {
        return Vec::new();
    }
    let (Some(wall), Ok(reader)) = (bodies(m, &[host], true).pop(), super::ifc_takeoff::Reader::new(m, schema, false)) else { return Vec::new() };
    let n = wall.axis(wall.thin_axis());
    let c = wall.centre();
    let mut out: Vec<(f64, J)> = bodies(m, &layers, false).iter().map(|b| {
        let (lo, hi) = b.span(n);
        let far = ((lo + hi) / 2.0 - dot(c, n)).abs();
        let kind = super::ifc_mep::attr_enum(m, schema, b.id, "PredefinedType");
        (far, json!({"guid": guid(m, schema, b.id), "kind": kind, "material": reader.material(b.id), "thickness": ((hi - lo) * 1e5).round() / 1e5}))
    }).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|x| x.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(b: [i64; 4]) -> Vec<Vec<IP>> {
        frame(b)
    }

    fn area(r: &[Vec<Vec<IP>>]) -> i64 {
        let twice = |l: &Vec<IP>| (0..l.len()).map(|i| { let (p, q) = (l[i], l[(i + 1) % l.len()]); p.x * q.y - q.x * p.y }).sum::<i64>();
        r.iter().flatten().map(twice).sum::<i64>() / 2
    }

    /// A window goes along a layer, a door comes to its lower edge, a gap beside a column stays.
    #[test]
    fn gaps_go_with_their_openings() {
        let m = FINE as i64;
        let wall = even(&rect([0, 0, 6 * m, 3 * m]), FillRule::NonZero);
        let (window, further) = (rect([m, m, 2 * m, 2 * m]), rect([3 * m, m, 4 * m, 2 * m]));
        let one = redrawn(&wall, &[], std::slice::from_ref(&window));
        assert_eq!((one.len(), one[0].len(), area(&one)), (1, 2, 17 * m * m));
        let two = redrawn(&one, std::slice::from_ref(&window), std::slice::from_ref(&further));
        assert_eq!((two[0].len(), area(&two)), (2, 17 * m * m));
        assert_eq!(redrawn(&two, &[further], &[]), wall);
        // the gap of a door goes on under its threshold: it is closed as a whole
        let door = redrawn(&wall, &[], &[rect([m, -m, 2 * m, 2 * m])]);
        assert_eq!((door[0].len(), area(&door)), (1, 16 * m * m));
        assert_eq!(redrawn(&door, &[rect([m, m / 10, 2 * m, 2 * m])], &[]), wall);
        // a column stands in the layer over its whole height, and the window was in its gap
        let column = redrawn(&wall, &[], &[rect([m, 0, 5 * m / 2, 3 * m])]);
        assert_eq!(column.len(), 2);
        assert_eq!(area(&redrawn(&column, &[window], &[])), area(&column) + m * m);
    }
}
