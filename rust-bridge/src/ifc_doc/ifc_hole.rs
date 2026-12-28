// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! An opening in a slab, a raft or a footing: `add_opening {center: [x, y], width, length, angle? | diameter, recess?}`
//! on something that lies, a rectangle or a circle straight down through it, or as deep as `recess` from its top. The
//! middle is where the person points, in the world. Nothing round the opening is cut: the reply counts the bars that it
//! goes through and names the beams, walls and columns that it takes the slab from.
use std::collections::BTreeSet;
use std::collections::HashMap;

use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{extrude, label, named, placement, rect_profile, run_batch, xy};
use super::ifc_edit::{bad, guid, is_a, num, Touched, IV, V3};
use super::ifc_mep::{attr_ref, name_of_prop};
use super::ifc_penetration::{bodies, circle_profile, host_site, ids_of};
use super::ifc_prism::{Form, Own, Prism, Way};
use super::ifc_resize::{common_area, faces, tell, told_flat};
use super::ifc_shape::rotate;
use super::ifc_takeoff::Reader;
use super::*;
use crate::exact;
use crate::refusal::Refusal;

const UP: V3 = [0.0, 0.0, 1.0];
const LEAST: f64 = 0.02;
const MOST: f64 = 50.0;
/// The body of an opening goes past the faces by so much: what is cut exactly at a face leaves a skin.
const PAST: f64 = 0.02;
const MANY: usize = 100;

pub(super) fn is_flat(r: &Reader, id: EntityId) -> bool {
    matches!(r.kind(id), Some("slab" | "roof" | "footing" | "plate"))
}

fn size(p: &J, name: &str) -> Result<Option<f64>, ApiErr> {
    match num(p, name)? {
        Some(x) if (LEAST..=MOST).contains(&x) => Ok(Some(x)),
        Some(_) => {
            let (least, most) = (LEAST * 1000.0, MOST * 1000.0);
            Err(Refusal::bad("opening_out_of_range", format!("a size goes from {least} to {most} mm ({LEAST} to {MOST} m)")).param(name).into())
        }
        None => Ok(None),
    }
}

/// The outline of an opening on the plan.
struct Outline {
    corners: Vec<[f64; 2]>,
}

impl Outline {
    fn new(centre: [f64; 2], sides: [f64; 2], angle: f64, round: bool) -> Outline {
        let n = if round { 48 } else { 4 };
        let corners = (0..n)
            .map(|i| {
                let p = if round {
                    let (s, c) = exact::sin_cos(std::f64::consts::TAU * i as f64 / n as f64);
                    [c * sides[0] / 2.0, s * sides[1] / 2.0, 0.0]
                } else {
                    [[-0.5, -0.5], [0.5, -0.5], [0.5, 0.5], [-0.5, 0.5]].map(|[a, b]| [a * sides[0], b * sides[1], 0.0])[i]
                };
                let q = rotate(p, UP, angle.to_radians());
                [centre[0] + q[0], centre[1] + q[1]]
            })
            .collect();
        Outline { corners }
    }

    fn triangles(&self) -> Vec<[[f64; 2]; 3]> {
        self.corners.windows(2).skip(1).map(|w| [self.corners[0], w[0], w[1]]).collect()
    }

    fn area(&self) -> f64 {
        self.triangles().iter().map(|t| common_area(*t, *t)).sum()
    }

    fn common(&self, others: &[[[f64; 2]; 3]]) -> f64 {
        self.triangles().iter().flat_map(|a| others.iter().map(|b| common_area(*a, *b))).sum()
    }

    /// Whether a part of the way from `a` to `b` is inside.
    fn meets(&self, a: V3, b: V3) -> bool {
        let (mut from, mut to) = (0.0f64, 1.0f64);
        for i in 0..self.corners.len() {
            let (p, q) = (self.corners[i], self.corners[(i + 1) % self.corners.len()]);
            let side = |x: V3| (q[0] - p[0]) * (x[1] - p[1]) - (q[1] - p[1]) * (x[0] - p[0]);
            let (s, t) = (side(a), side(b));
            if s < 0.0 && t < 0.0 {
                return false;
            }
            if s < 0.0 {
                from = from.max(s / (s - t));
            } else if t < 0.0 {
                to = to.min(s / (s - t));
            }
        }
        to - from > 1e-9
    }
}

/// `add_opening` in what lies: see the head of the file.
pub(super) fn cut(m: &mut Model, schema: &'static Schema, host: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let centre = xy(p.get("center").ok_or_else(|| bad("an opening in a slab needs \"center\": [x, y] (metres, in the world)"))?, "center")?;
    let round = size(p, "diameter")?;
    let sides = match (round, size(p, "width")?, size(p, "length")?) {
        (Some(d), None, None) => [d, d],
        (None, Some(w), Some(l)) => [w, l],
        _ => return Err(bad("an opening in a slab needs \"width\" and \"length\", or \"diameter\" (metres)")),
    };
    let angle = num(p, "angle")?.unwrap_or(0.0);
    let recess = size(p, "recess")?;
    let outline = Outline::new(centre, sides, angle, round.is_some());
    let area = outline.area();

    let r = Reader::new(m, schema, false)?;
    let body = bodies(m, &[host], true).into_iter().next().ok_or_else(|| Refusal::new("not_supported_for_format", "no_body_to_cut", "the element has no body to cut"))?;
    let flat = |t: &[V3; 3]| t.map(|p| [p[0], p[1]]);
    // the plan of the slab: what of it looks up
    let up: Vec<[[f64; 2]; 3]> = faces(&body, UP, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], 0.05).into_iter().map(|f| f.1).collect();
    let on = outline.common(&up);
    if on < 1e-4 {
        return Err(Refusal::bad("opening_outside", "the opening is not over the element").param("center").into());
    }
    let (lo, hi) = (body.lo[2], body.hi[2]);
    let level = (body.tris.iter().flat_map(|t| t.iter().map(|p| p[2])).filter(|z| *z > lo + 1e-3 && *z < hi - 1e-3)).count() == 0;
    let bottom = match recess {
        None => lo - PAST,
        Some(d) if !level => return Err(Refusal::new("not_supported_for_format", "recess_needs_a_level_top", "a recess is cut from a level top; an opening right through is cut from any").param("recess").details(json!({"recess": d})).into()),
        Some(d) if d > hi - lo - 0.005 => return Err(Refusal::bad("recess_too_deep", format!("the element is {:.3} m thick: leave \"recess\" out for an opening right through", hi - lo)).param("recess").into()),
        Some(d) => hi - d,
    };
    let others: Vec<EntityId> = ifc::openings_of(m, schema, host).unwrap_or_default();
    let over: usize = bodies(m, &others, true).iter().filter(|b| b.hi[2] > lo && b.lo[2] < hi && outline.common(&b.tris.iter().map(flat).collect::<Vec<_>>()) > 1e-4).count();

    // the bars that it goes through
    let mut bars = super::ifc_bar_follow::bars_in(&r, &BTreeSet::from([host])).remove(&host).unwrap_or_default();
    // those that lie by a rule go round it after the edit
    bars.retain(|b| !super::ifc_lay_rebar::by_program(r.m, r.schema, *b) || super::ifc_lay_rebar::frozen(r.m, r.schema, *b));
    let places = ifc::geometry::products_world_transforms(m, &r.units, bars.iter().copied());
    let through: Vec<EntityId> = places
        .into_iter()
        .filter(|(id, place)| {
            let Ok(place) = place else { return false };
            let axes = r.bars.borrow_mut().of(*id).unwrap_or_default();
            axes.iter().any(|b| b.axis.points.windows(2).any(|w| { let [a, b] = [w[0], w[1]].map(|p| super::ifc_edit::apply_pt(place, p)); a[2].max(b[2]) > bottom && outline.meets(a, b) }))
        })
        .map(|x| x.0)
        .collect();
    // what stands on the slab there and what carries it
    let near = supports(&r, host, &outline, lo, hi, recess.is_none());
    let was = told_flat(&r, host);
    drop(r);

    let s = host_site(m, schema, host)?;
    let mut ops = Vec::new();
    let x = rotate([1.0, 0.0, 0.0], UP, angle.to_radians());
    let pl = placement(&mut ops, &s, [centre[0], centre[1], bottom], x, UP, s.placement)?;
    let mut attrs = named(&[("Name", IV::Text(label(p, "Opening").into())), ("ObjectPlacement", super::ifc_author::r(pl))]);
    if ifc::attribute_slot(schema, "IfcOpeningElement", "PredefinedType").is_ok() {
        attrs.push(("PredefinedType".into(), IV::Enum(if recess.is_some() { "RECESS" } else { "OPENING" }.into())));
    }
    attrs.extend(s.owner.map(|o| ("OwnerHistory".to_string(), IV::Ref(o))));
    ops.push(AuthorOp::Create { type_name: "IfcOpeningElement".into(), attributes: attrs });
    let open = ops.len() - 1;
    let profile = if round.is_some() { circle_profile(&mut ops, s.len(sides[0] / 2.0)) } else { rect_profile(&mut ops, s.len(sides[0]), s.len(sides[1]), 0.0, 0.0) };
    let solid = extrude(&mut ops, profile, s.len(hi + PAST - bottom));
    super::ifc_author::body(&mut ops, &s, solid, open);
    let mut voids = named(&[("RelatingBuildingElement", IV::Ref(host)), ("RelatedOpeningElement", super::ifc_author::r(open))]);
    voids.extend(s.owner.map(|o| ("OwnerHistory".to_string(), IV::Ref(o))));
    ops.push(AuthorOp::Create { type_name: "IfcRelVoidsElement".into(), attributes: voids });
    let made = run_batch(m, schema, &ops, open)?;
    super::ifc_author::report(m, schema, &made, t, "IfcOpeningElement");
    after(m, schema, host, &was, t)?;

    let names = |ids: &[EntityId]| -> Vec<String> { ids.iter().take(MANY).filter_map(|i| guid(m, schema, *i)).collect() };
    t.info.insert("host".into(), json!(guid(m, schema, host)));
    t.info.insert("bars_through".into(), json!({"count": through.len(), "guids": names(&through)}));
    t.info.insert("supports".into(), J::Array(near));
    t.info.insert("over_openings".into(), json!(over));
    t.info.insert("inside".into(), json!((on / area * 1000.0).round().min(1000.0) / 1000.0));
    Ok(())
}

/// The numbers of the host say how much of it is left.
fn after(m: &mut Model, schema: &'static Schema, host: EntityId, was: &super::ifc_resize::Told, t: &mut Touched) -> Result<(), ApiErr> {
    let is = {
        let r = Reader::new(m, schema, false)?;
        told_flat(&r, host)
    };
    let mut left = BTreeSet::new();
    tell(m, schema, host, &[], &[], was, &is, &mut left)?;
    let round = |x: f64| (x * 1e4).round() / 1e4;
    t.info.insert("concrete_m3".into(), json!({"before": round(was.net), "after": round(is.net)}));
    if !left.is_empty() {
        t.info.insert("old_size_in".into(), json!(left));
    }
    t.changed.extend(guid(m, schema, host).filter(|g| !t.changed.contains(g)));
    Ok(())
}

/// The walls, columns and beams that carry the slab under the opening or stand on it there.
fn supports(r: &Reader, host: EntityId, outline: &Outline, lo: f64, hi: f64, through: bool) -> Vec<J> {
    let (m, schema) = (r.m, r.schema);
    let ids: Vec<EntityId> = ids_of(m, schema, "IfcElement")
        .into_iter()
        .filter(|id| *id != host && attr_ref(m, schema, *id, "Representation").is_some() && matches!(r.kind(*id), Some("wall" | "column" | "beam" | "member" | "footing" | "pile" | "stair")))
        .collect();
    let box_of = |k: usize| outline.corners.iter().map(|c| c[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |a, x| (a.0.min(x), a.1.max(x)));
    let (x, y) = (box_of(0), box_of(1));
    let mut out: Vec<(String, J)> = Vec::new();
    for b in bodies(m, &ids, true) {
        if b.lo[0] > x.1 || b.hi[0] < x.0 || b.lo[1] > y.1 || b.hi[1] < y.0 || b.lo[2] > hi + 0.05 || b.hi[2] < lo - 0.05 {
            continue;
        }
        let plan: Vec<[[f64; 2]; 3]> = b.tris.iter().map(|t| t.map(|p| [p[0], p[1]])).collect();
        if outline.common(&plan) < 1e-4 {
            continue;
        }
        let place = if b.lo[2] > hi - 0.05 { "above" } else if b.hi[2] < lo + 0.05 { "below" } else { "through" };
        if !through && place == "below" {
            continue;
        }
        let g = guid(m, schema, b.id).unwrap_or_default();
        out.push((g.clone(), json!({"guid": g, "name": name_of_prop(m, schema, b.id), "kind": r.kind(b.id), "where": place})));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().take(MANY).map(|x| x.1).collect()
}

/// `resize_opening {width?, length? | diameter?}` of an opening in what lies: its middle stays.
pub(super) fn resize(m: &mut Model, schema: &'static Schema, opening: EntityId, host: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let prism = Prism::of(m, schema, opening)?;
    let (w, l, d) = (size(p, "width")?, size(p, "length")?, size(p, "diameter")?);
    let to: Vec<(Way, f64)> = match (prism.form, w, l, d) {
        (Form::Round, None, None, Some(d)) => vec![(Way::X, d)],
        (Form::Rect, w, l, None) if w.is_some() || l.is_some() => [(Way::X, w), (Way::Y, l)].into_iter().filter_map(|(a, x)| x.map(|x| (a, x))).collect(),
        (Form::Round, ..) => return Err(bad("a round opening in a slab takes \"diameter\" (metres)")),
        _ => return Err(bad("a rectangular opening in a slab takes \"width\" or \"length\" (metres)")),
    };
    if to.iter().all(|(a, x)| (prism.size(*a) - x).abs() < 1e-6) {
        return Err(Refusal::bad("size_is_the_same", "the element already has this size").into());
    }
    let was = {
        let r = Reader::new(m, schema, false)?;
        told_flat(&r, host)
    };
    let k = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?.length_to_metres;
    let spans: Vec<(Way, [f64; 2])> = to.iter().map(|(a, x)| { let [lo, hi] = prism.span(*a); (*a, [(lo + hi - x) / 2.0, (lo + hi + x) / 2.0]) }).collect();
    let group = BTreeSet::from([opening]);
    let path = Own::new(&group).path(m, schema, opening, &prism.path);
    prism.at(*path.last().expect("a body has a path")).set(m, schema, k, &spans, &mut HashMap::new());
    super::ifc_opening::fit_boxes(m, schema, k, opening)?;
    after(m, schema, host, &was, t)?;
    t.changed.extend(guid(m, schema, opening).filter(|g| !t.changed.contains(g)));
    Ok(())
}

/// The openings of an element: where the middle of each is and how large it is; `auto` for one that a stair or a pipe has
/// made, which goes with them.
pub(super) fn list(m: &Model, schema: &'static Schema, host: EntityId) -> Vec<J> {
    let round = |x: f64| (x * 1e4).round() / 1e4;
    let mut out = Vec::new();
    for o in ifc::openings_of(m, schema, host).unwrap_or_default() {
        let mut row = json!({"guid": guid(m, schema, o), "name": name_of_prop(m, schema, o)});
        if super::ifc_penetration::prop_text(m, schema, o, super::ifc_penetration::AUTO_SET, "Source").is_some() {
            row["auto"] = json!(true);
        }
        if let Some(b) = bodies(m, &[o], false).first() {
            row["center"] = json!([round((b.lo[0] + b.hi[0]) / 2.0), round((b.lo[1] + b.hi[1]) / 2.0)]);
        }
        if let Ok(p) = Prism::of(m, schema, o) {
            match p.form {
                Form::Round => row["diameter"] = json!(round(p.size(Way::X))),
                Form::Rect => {
                    row["width"] = json!(round(p.size(Way::X)));
                    row["length"] = json!(round(p.size(Way::Y)));
                }
                Form::Outline => {}
            }
        }
        out.push(row);
    }
    out
}

/// Whether what an opening is in is something that lies, and no wall.
pub(super) fn lies(m: &Model, schema: &'static Schema, host: EntityId) -> bool {
    !is_a(m, schema, host, "IfcWall") && Reader::new(m, schema, false).is_ok_and(|r| is_flat(&r, host))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_past_the_corner_is_not_through() {
        let o = Outline::new([1.0, 1.0], [1.0, 0.5], 0.0, false);
        assert!((o.area() - 0.5).abs() < 1e-12);
        assert!(o.meets([0.0, 1.0, 0.0], [3.0, 1.0, 0.0]));
        assert!(!o.meets([0.0, 1.0, 0.0], [0.4, 1.0, 0.0]));
        assert!(!o.meets([0.0, 0.5, 0.0], [3.0, 0.5, 0.0]));
        // over the corner at (1.5, 0.75), and past it
        assert!(o.meets([1.4, 0.7, 0.0], [1.6, 0.9, 0.0]));
        assert!(!o.meets([1.5, 0.7, 0.0], [1.7, 0.9, 0.0]));
        let c = Outline::new([0.0, 0.0], [1.0, 1.0], 30.0, true);
        assert!((c.area() - std::f64::consts::FRAC_PI_4).abs() < 0.003);
        assert!(c.meets([-1.0, 0.4, 0.0], [1.0, 0.4, 0.0]) && !c.meets([-1.0, 0.51, 0.0], [1.0, 0.51, 0.0]));
    }
}
