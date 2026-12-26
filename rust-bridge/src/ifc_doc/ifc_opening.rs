// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C5: edits of a wall, its openings and what fills them, as the three belong together. Lengths in metres,
//! world coordinates, like `move`.
//!
//!  - `slide`          `{along}`  door, window or opening: shifted along the axis of its wall, with its filling.
//!                     Positive `along` goes towards the end of the axis. Refused when it would leave the wall or
//!                     overlap another opening.
//!  - `resize_opening` `{width?, height?, sill?}`  door, window or opening: the extruded rectangles of the opening
//!                     get the new size (the centre along the wall stays), `sill` is the height of the opening's
//!                     bottom above the origin of the wall (as in `add_opening`; without it the bottom stays).
//!                     The filling gets the new `OverallWidth` and `OverallHeight`; its body is not rebuilt.
//!  - `move_normal`    `{by}`  wall: shifted across its axis, with its openings and their fillings. Positive `by`
//!                     is to the left of the axis direction seen from above.
//!
//! The axis of a wall is its `Axis` representation (a straight polyline, first to last point); without one, the
//! local X axis of the wall, which is how walls are made in IFC and by `add_wall`. Every edit checks its own
//! result against the shape the library builds, and fails (and is undone whole) when it is not what was asked.
use ifc::geometry::Transform;
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{
    apply_pt, bad, collect_garbage, coords, guid, is_a, lin, num, place, push, read_axis3, relations_of, slot_of, Touched,
    IV, V3,
};
use super::*;
use crate::refusal::Refusal;

/// Slack for "inside the wall" and "not overlapping", metres.
const EPS: f64 = 1e-3;

pub(crate) fn is_opening_action(a: &str) -> bool {
    matches!(a, "slide" | "resize_opening" | "move_normal")
}

pub(crate) fn run(
    m: &mut Model,
    schema: &'static Schema,
    action: &str,
    target: EntityId,
    p: &J,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    match action {
        "slide" => slide(m, schema, target, p, t),
        "resize_opening" => resize_opening(m, schema, target, p, t),
        "move_normal" => move_normal(m, schema, target, p, t),
        _ => Err(bad(format!("unknown action: {action}"))),
    }
}

fn unsupported(msg: impl Into<String>) -> ApiErr {
    err("not_supported_for_format", msg)
}

fn round6(x: f64) -> f64 {
    (x * 1e6).round() / 1e6
}

fn f64_of(v: &IV) -> Option<f64> {
    v.unwrap_typed().as_f64()
}

// --------------------------------------------------------------------------------------------- the three

/// A wall, one of its openings, and what fills the opening.
struct Triple {
    wall: EntityId,
    opening: EntityId,
    fillers: Vec<EntityId>,
}

fn triple(m: &Model, schema: &Schema, target: EntityId) -> Result<Triple, ApiErr> {
    let opening = if is_a(m, schema, target, "IfcOpeningElement") {
        target
    } else {
        let rels = relations_of(m, schema, target, "IfcRelFillsElement", "RelatedBuildingElement")?;
        let slot = slot_of(schema, "IfcRelFillsElement", "RelatingOpeningElement")?;
        rels.iter()
            .find_map(|r| m.get(*r).and_then(|e| e.attributes.get(slot)).and_then(|v| v.as_ref_id()))
            .ok_or_else(|| unsupported("this action is for openings, and for the doors and windows that fill one"))?
    };
    let wall = ifc::voided_element_of(m, schema, opening)
        .map_err(|e| unsupported(format!("the opening: {e}")))?
        .ok_or_else(|| unsupported("the opening is in no wall (no IfcRelVoidsElement)"))?;
    let fillers = ifc::fillings_of(m, schema, opening).unwrap_or_default();
    Ok(Triple { wall, opening, fillers })
}

fn mark(m: &Model, schema: &Schema, t: &mut Touched, id: EntityId) {
    if let Some(g) = guid(m, schema, id) {
        if !t.changed.contains(&g) {
            t.changed.push(g);
        }
    }
}

fn guids_of(m: &Model, schema: &Schema, ids: &[EntityId]) -> Vec<String> {
    ids.iter().filter_map(|i| guid(m, schema, *i)).collect()
}

// ------------------------------------------------------------------------------------------- geometry

fn units_m(m: &Model) -> Result<f64, ApiErr> {
    ifc::geometry::units::resolve(m)
        .map(|u| u.length_to_metres)
        .map_err(|e| err("model_broken", format!("project units: {e}")))
}

fn world_of(m: &Model, id: EntityId) -> Result<Transform, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    ifc::product_world_transform(m, &units, id).map_err(|e| err("model_broken", format!("placement of the element: {e}")))
}

/// The Body of a product, as vertices in its own frame (metres) and in the world; both empty without a body.
fn body_points(m: &Model, id: EntityId) -> Result<(Vec<V3>, Vec<V3>), ApiErr> {
    let run = ifc::product_meshes(m, Some(&[id]));
    let Some((_, res)) = run.into_iter().next() else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mesh = res.map_err(|e| unsupported(format!("the shape of the element cannot be built: {e}")))?;
    let local: Vec<V3> = mesh
        .positions
        .chunks_exact(3)
        .map(|c| [c[0] as f64, c[1] as f64, c[2] as f64])
        .collect();
    let world = local.iter().map(|p| apply_pt(&mesh.world, *p)).collect();
    Ok((local, world))
}

fn span(points: &[V3], dir: V3) -> Option<(f64, f64)> {
    let mut it = points.iter().map(|p| p[0] * dir[0] + p[1] * dir[1] + p[2] * dir[2]);
    let first = it.next()?;
    Some(it.fold((first, first), |(lo, hi), x| (lo.min(x), hi.max(x))))
}

const UP: V3 = [0.0, 0.0, 1.0];

fn horizontal_unit(v: V3) -> Option<V3> {
    let n = v[0].hypot(v[1]);
    (n > 1e-9).then(|| [v[0] / n, v[1] / n, 0.0])
}

/// The representations of a product (`IfcProductDefinitionShape.Representations`).
fn shape_reps(m: &Model, schema: &Schema, id: EntityId) -> Vec<EntityId> {
    let ty = m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default();
    let Ok(slot) = slot_of(schema, &ty, "Representation") else {
        return Vec::new();
    };
    let Some(def) = m.get(id).and_then(|e| e.attributes.get(slot)).and_then(|v| v.as_ref_id()) else {
        return Vec::new();
    };
    match m.get(def).and_then(|e| e.attributes.get(2)) {
        Some(IV::List(items)) => items.iter().filter_map(|v| v.as_ref_id()).collect(),
        _ => Vec::new(),
    }
}

fn rep_named(m: &Model, rep: EntityId, name: &str) -> bool {
    m.get(rep)
        .and_then(|e| e.attributes.get(1))
        .and_then(|v| v.as_text())
        .is_some_and(|s| s.eq_ignore_ascii_case(name))
}

fn rep_items(m: &Model, rep: EntityId) -> Vec<EntityId> {
    m.get(rep)
        .and_then(|e| e.attributes.get(3))
        .and_then(|v| v.as_list())
        .unwrap_or(&[])
        .iter()
        .filter_map(|v| v.as_ref_id())
        .collect()
}

/// The horizontal direction of a wall: its `Axis` polyline from the first to the last point, else local X.
fn wall_axis(m: &Model, schema: &Schema, wall: EntityId, world: &Transform, to_m: f64) -> Result<(V3, &'static str), ApiErr> {
    for rep in shape_reps(m, schema, wall) {
        if !rep_named(m, rep, "Axis") {
            continue;
        }
        let Some(item) = rep_items(m, rep).first().copied() else {
            continue;
        };
        let Some(line) = m.get(item).filter(|e| e.type_name.eq_ignore_ascii_case("IFCPOLYLINE")) else {
            continue;
        };
        let pts: Vec<V3> = line
            .attributes
            .first()
            .and_then(|v| v.as_list())
            .unwrap_or(&[])
            .iter()
            .filter_map(|v| v.as_ref_id())
            .filter_map(|pt| coords(m, pt))
            .map(|c| {
                let at = |i: usize| c.get(i).copied().unwrap_or(0.0) * to_m;
                apply_pt(world, [at(0), at(1), at(2)])
            })
            .collect();
        if pts.len() < 2 {
            continue;
        }
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        let Some(dir) = horizontal_unit([b[0] - a[0], b[1] - a[1], 0.0]) else {
            continue;
        };
        let straight = pts
            .iter()
            .all(|q| ((q[0] - a[0]) * dir[1] - (q[1] - a[1]) * dir[0]).abs() < EPS);
        if !straight {
            return Err(unsupported("the axis of the wall is not a straight line"));
        }
        return Ok((dir, "Axis"));
    }
    horizontal_unit(lin(world, [1.0, 0.0, 0.0]))
        .map(|d| (d, "local X"))
        .ok_or_else(|| unsupported("the wall has no horizontal direction"))
}

/// The element must stay inside the wall along its axis (and, with `z`, in height) and clear of the other
/// openings of the wall.
fn check_fits(
    m: &Model,
    schema: &Schema,
    tr: &Triple,
    dir: V3,
    new_along: (f64, f64),
    new_z: Option<(f64, f64)>,
) -> Result<(), ApiErr> {
    let (_, wall_pts) = body_points(m, tr.wall)?;
    let (w0, w1) = span(&wall_pts, dir).ok_or_else(|| unsupported("the wall has no body to check the opening against"))?;
    if new_along.0 < w0 - EPS || new_along.1 > w1 + EPS {
        return Err(Refusal::new(
            "edit_failed",
            "opening_out_of_wall",
            format!(
                "the opening would leave the wall: it would span {:.3}..{:.3} m along the axis, the wall {:.3}..{:.3} m",
                new_along.0, new_along.1, w0, w1
            ),
        )
        .details(json!({"span": [new_along.0, new_along.1], "wall": [w0, w1]}))
        .into());
    }
    let (_, op_pts) = body_points(m, tr.opening)?;
    let old_z = span(&op_pts, UP);
    let z_now = new_z.or(old_z).unwrap_or((0.0, 0.0));
    if let (Some((z0, z1)), Some((w_z0, w_z1))) = (new_z, span(&wall_pts, UP)) {
        // an opening that already stuck out of the wall may keep doing so, but not more
        let (lo_ok, hi_ok) = match old_z {
            Some((o0, o1)) => (w_z0.min(o0), w_z1.max(o1)),
            None => (w_z0, w_z1),
        };
        if z0 < lo_ok - EPS || z1 > hi_ok + EPS {
            return Err(Refusal::new(
                "edit_failed",
                "wall_too_low",
                format!("the opening would leave the wall in height: {z0:.3}..{z1:.3} m, the wall {w_z0:.3}..{w_z1:.3} m"),
            )
            .details(json!({"opening_z": [z0, z1], "wall_z": [w_z0, w_z1], "short_by": (z1 - hi_ok).max(0.0)}))
            .into());
        }
    }
    for other in ifc::openings_of(m, schema, tr.wall).unwrap_or_default() {
        if other == tr.opening {
            continue;
        }
        let Ok((_, pts)) = body_points(m, other) else { continue };
        let (Some((a0, a1)), Some((b0, b1))) = (span(&pts, dir), span(&pts, UP)) else {
            continue;
        };
        if new_along.0 < a1 - EPS && new_along.1 > a0 + EPS && z_now.0 < b1 - EPS && z_now.1 > b0 + EPS {
            let who = guids_of(m, schema, &[other]).pop().unwrap_or_default();
            return Err(Refusal::new(
                "edit_failed",
                "opening_overlap",
                format!("the opening would overlap the opening {who} of the same wall"),
            )
            .details(json!({"other": who}))
            .into());
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------------- a new opening

/// The body of a product in its own frame (metres) and the frame in the world; `None` without a body that meshes.
fn body_in_frame(m: &Model, id: EntityId) -> Option<(Vec<V3>, Transform)> {
    let (_, res) = ifc::product_meshes(m, Some(&[id])).into_iter().next()?;
    let mesh = res.ok()?;
    let local: Vec<V3> = mesh.positions.chunks_exact(3).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect();
    (!local.is_empty()).then_some((local, mesh.world))
}

/// The top of a wall seen from its side: the upper hull of its body over the local X axis, as `(x, z)` corners from
/// left to right. A plain wall gives a flat line; a gable wall its slopes.
fn top_line(local: &[V3]) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = local.iter().map(|p| (p[0], p[2])).collect();
    pts.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.total_cmp(&a.1)));
    pts.dedup_by(|b, a| (a.0 - b.0).abs() < 1e-9); // one point per x: the highest (sorted first)
    let mut hull: Vec<(f64, f64)> = Vec::new();
    for p in pts {
        while hull.len() >= 2 {
            let (a, b) = (hull[hull.len() - 2], hull[hull.len() - 1]);
            // keep the hull bending downwards: drop b while it lies on or under the line from a to p
            if (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= 0.0 {
                hull.pop();
            } else {
                break;
            }
        }
        hull.push(p);
    }
    hull
}

/// The height of the top line at `x` (`None` outside the wall).
fn top_at(line: &[(f64, f64)], x: f64) -> Option<f64> {
    let (first, last) = (line.first()?, line.last()?);
    if x < first.0 - EPS || x > last.0 + EPS {
        return None;
    }
    let x = x.clamp(first.0, last.0);
    for w in line.windows(2) {
        if x <= w[1].0 {
            let t = if w[1].0 - w[0].0 > 1e-12 { (x - w[0].0) / (w[1].0 - w[0].0) } else { 0.0 };
            return Some(w[0].1 + t * (w[1].1 - w[0].1));
        }
    }
    Some(last.1)
}

/// The lowest top over `x0..x1`: the top line bends downwards, so it is at one of the two ends.
fn top_over(line: &[(f64, f64)], x0: f64, x1: f64) -> Option<f64> {
    Some(top_at(line, x0)?.min(top_at(line, x1)?))
}

/// Where a new door, window or opening of `wall` can go (stage C18.1, and C15.1 for the height): inside the wall
/// along its axis, its top under the top of the wall over its whole width, clear of the other openings of the wall.
/// `at` is the centre along the local X axis of the wall, `sill` and `height` are from the base of the wall. A
/// refusal names the cause (`opening_out_of_wall`, `wall_too_low`, `opening_overlap`), the numbers, and the same edit
/// at the nearest place that works. A wall without a body that meshes is not checked.
#[allow(clippy::too_many_arguments)]
pub(super) fn check_new_opening(
    m: &Model,
    schema: &Schema,
    wall: EntityId,
    action: &str,
    p: &J,
    at: f64,
    width: f64,
    sill: f64,
    height: f64,
) -> Result<(), ApiErr> {
    let Some((local, world)) = body_in_frame(m, wall) else { return Ok(()) };
    let line = top_line(&local);
    let (Some(&(x0, _)), Some(&(x1, _))) = (line.first(), line.last()) else { return Ok(()) };
    let base = local.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min);
    let (z0, z1) = (base + sill, base + sill + height);
    // the other openings, as spans in the frame of the wall
    let o = world.origin;
    let (ax, az) = (lin(&world, [1.0, 0.0, 0.0]), lin(&world, [0.0, 0.0, 1.0]));
    let to_local = |q: V3| {
        let d = [q[0] - o[0], q[1] - o[1], q[2] - o[2]];
        (d[0] * ax[0] + d[1] * ax[1] + d[2] * ax[2], d[0] * az[0] + d[1] * az[1] + d[2] * az[2])
    };
    let others: Vec<(f64, f64, f64, f64, String)> = ifc::openings_of(m, schema, wall)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|op| {
            let (loc, w) = body_in_frame(m, op)?;
            let pts: Vec<(f64, f64)> = loc.iter().map(|q| to_local(apply_pt(&w, *q))).collect();
            let (a0, a1) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |r, q| (r.0.min(q.0), r.1.max(q.0)));
            let (b0, b1) = pts.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |r, q| (r.0.min(q.1), r.1.max(q.1)));
            Some((a0, a1, b0, b1, guid(m, schema, op).unwrap_or_default()))
        })
        .collect();
    let half = width / 2.0;
    let inside = |c: f64| c - half >= x0 - EPS && c + half <= x1 + EPS;
    let low_ok = |c: f64| top_over(&line, c - half, c + half).is_some_and(|top| z1 <= top + EPS);
    let clash = |c: f64| {
        others.iter().find(|x| c - half < x.1 - EPS && c + half > x.0 + EPS && z0 < x.3 - EPS && z1 > x.2 + EPS)
    };
    let fits = |c: f64| inside(c) && low_ok(c) && clash(c).is_none();
    if fits(at) {
        return Ok(());
    }
    // the nearest centre that works, searched outwards from `at` in steps of 5 mm
    let nearest = || -> Option<f64> {
        let step = 0.005;
        let n = (((x1 - x0) + (at - x0).abs() + (at - x1).abs()) / step).ceil() as i64 + 1;
        (0..=n.min(200_000)).find_map(|i| {
            let d = i as f64 * step;
            [at - d, at + d].into_iter().find(|c| fits(*c)).map(|c| (c * 1000.0).round() / 1000.0)
        })
    };
    let wall_guid = guid(m, schema, wall).unwrap_or_default();
    let again = |key: &str, value: f64| {
        let mut params = p.clone();
        params[key] = json!((value * 1000.0).round() / 1000.0);
        json!({"op": "edit", "action": action, "target": wall_guid, "params": params})
    };
    let (len, a0, a1) = (crate::refusal::m(x1 - x0), crate::refusal::m(at - half - x0), crate::refusal::m(at + half - x0));
    let (w, at_s) = (crate::refusal::m(width), crate::refusal::m(at - x0));
    if width > x1 - x0 + EPS {
        let narrower = ((x1 - x0) * 100.0).floor() / 100.0 - 0.05;
        let mut r = Refusal::new(
            "edit_failed",
            "opening_out_of_wall",
            format!("the wall is {len} m long, the opening {w} m wide does not fit in it"),
        )
        .param("width")
        .details(json!({"wall_length": x1 - x0, "width": width}));
        if narrower > 0.2 {
            r = r.fix(again("width", narrower)).fix(again("at", (x0 + x1) / 2.0));
        }
        return Err(r.into());
    }
    if !inside(at) {
        let place = nearest();
        let details = json!({"wall_length": x1 - x0, "span": [at - half - x0, at + half - x0], "nearest_at": place});
        let r = match place {
            Some(c) => {
                let best = crate::refusal::m(c - x0);
                Refusal::new(
                    "edit_failed",
                    "opening_out_of_wall",
                    format!("the opening at {at_s} m would span {a0}..{a1} m along the wall, the wall is {len} m long; the nearest place is at {best} m"),
                )
                .fix(again("at", c))
            }
            None => Refusal::new(
                "edit_failed",
                "opening_out_of_wall",
                format!("the opening at {at_s} m would span {a0}..{a1} m along the wall, the wall is {len} m long; no place along the wall fits it"),
            ),
        };
        return Err(r.param("at").details(details).into());
    }
    if !low_ok(at) {
        let top = top_over(&line, at - half, at + half).unwrap_or(base);
        let short = z1 - top;
        let max_h = top - z0;
        let place = nearest();
        let (hi, need, max_s, short_s) =
            (crate::refusal::m(top - base), crate::refusal::m(z1 - base), crate::refusal::m(max_h), crate::refusal::m(short));
        let mut r = match place {
            Some(c) => Refusal::new(
                "edit_failed",
                "wall_too_low",
                format!("the wall is {hi} m high here, the opening would reach {need} m, {short_s} m too high; at most {max_s} m high fits here, the nearest place where it fits is at {} m", crate::refusal::m(c - x0)),
            )
            .fix(again("at", c)),
            None => Refusal::new(
                "edit_failed",
                "wall_too_low",
                format!("the wall is {hi} m high here, the opening would reach {need} m, {short_s} m too high; at most {max_s} m high fits here"),
            ),
        };
        if max_h > 0.05 {
            r = r.fix(again("height", (max_h * 1000.0).floor() / 1000.0));
        }
        return Err(r
            .param("height")
            .details(json!({"short_by": short, "max_height": max_h, "wall_height_here": top - base, "nearest_at": place}))
            .into());
    }
    let (b0, b1, _, _, who) = clash(at).cloned().unwrap_or_default();
    let place = nearest();
    let mut r = Refusal::new(
        "edit_failed",
        "opening_overlap",
        format!("the opening would overlap the opening {who} of the same wall"),
    )
    .param("at")
    .details(json!({"other": who, "other_span": [b0 - x0, b1 - x0], "nearest_at": place}));
    if let Some(c) = place {
        r = r.fix(again("at", c));
    }
    Err(r.into())
}

// ------------------------------------------------------------------------------------------- following

fn origins(m: &Model, ids: &[EntityId]) -> Result<Vec<V3>, ApiErr> {
    ids.iter().map(|i| world_of(m, *i).map(|w| w.origin)).collect()
}

/// Bring each of `ids` to its world origin from `before` plus its `shift`. What is placed relative to something
/// that moved is already there; the rest is moved by what is missing.
fn settle(
    m: &mut Model,
    schema: &'static Schema,
    ids: &[EntityId],
    before: &[V3],
    shift: &[V3],
    t: &mut Touched,
) -> Result<(), ApiErr> {
    for (i, id) in ids.iter().enumerate() {
        let now = world_of(m, *id)?.origin;
        let d = [
            before[i][0] + shift[i][0] - now[0],
            before[i][1] + shift[i][1] - now[1],
            before[i][2] + shift[i][2] - now[2],
        ];
        if d.iter().any(|x| x.abs() > 1e-7) {
            let mut scratch = Touched::default();
            place(m, schema, *id, "move", &json!({"dx": d[0], "dy": d[1], "dz": d[2]}), &mut scratch)?;
        }
        mark(m, schema, t, *id);
    }
    Ok(())
}

fn warn(t: &mut Touched, text: String) {
    let list = t.info.entry("warnings").or_insert_with(|| json!([]));
    if let Some(a) = list.as_array_mut() {
        a.push(json!(text));
    }
}

// ----------------------------------------------------------------------------------------------- slide

fn slide(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let along = num(p, "along")?.ok_or_else(|| bad("slide needs \"along\" (metres along the axis of the wall)"))?;
    if along.abs() < 1e-9 {
        return Err(bad("slide needs a non-zero \"along\""));
    }
    let tr = triple(m, schema, target)?;
    let to_m = units_m(m)?;
    let wall_world = world_of(m, tr.wall)?;
    let (dir, how) = wall_axis(m, schema, tr.wall, &wall_world, to_m)?;
    let (_, op_pts) = body_points(m, tr.opening)?;
    let (o0, o1) = span(&op_pts, dir).ok_or_else(|| unsupported("the opening has no body"))?;
    check_fits(m, schema, &tr, dir, (o0 + along, o1 + along), None)?;

    let mut group = vec![tr.opening];
    group.extend(tr.fillers.iter().copied());
    let before = origins(m, &group)?;
    let shift = [dir[0] * along, dir[1] * along, 0.0];
    let mut scratch = Touched::default();
    place(
        m,
        schema,
        tr.opening,
        "move",
        &json!({"dx": shift[0], "dy": shift[1], "dz": 0.0}),
        &mut scratch,
    )?;
    settle(m, schema, &group, &before, &vec![shift; group.len()], t)?;

    // what was asked, as the library sees the result
    let (_, after_pts) = body_points(m, tr.opening)?;
    let (a0, a1) = span(&after_pts, dir).ok_or_else(|| err("edit_failed", "the opening lost its body"))?;
    if (a0 - (o0 + along)).abs() > EPS || (a1 - (o1 + along)).abs() > EPS {
        return Err(err(
            "edit_failed",
            format!("the opening is at {a0:.4}..{a1:.4} m along the axis, not at {:.4}..{:.4} m", o0 + along, o1 + along),
        ));
    }
    t.info.insert("host".into(), json!(guids_of(m, schema, &[tr.wall]).pop()));
    t.info.insert("opening".into(), json!(guids_of(m, schema, &[tr.opening]).pop()));
    t.info.insert("fillers".into(), json!(guids_of(m, schema, &tr.fillers)));
    t.info.insert("along_m".into(), json!(along));
    t.info.insert("axis".into(), json!([round6(dir[0]), round6(dir[1])]));
    t.info.insert("axis_from".into(), json!(how));
    t.info.insert("span_along_before_m".into(), json!([round6(o0), round6(o1)]));
    t.info.insert("span_along_after_m".into(), json!([round6(a0), round6(a1)]));
    mark(m, schema, t, tr.opening);
    Ok(())
}

// ------------------------------------------------------------------------------------------ resize

/// Which number of an extrusion is a size of the opening.
#[derive(Clone, Copy, PartialEq)]
enum Dim {
    /// `XDim` of the profile.
    X,
    /// `YDim` of the profile.
    Y,
    /// The depth of the extrusion.
    Depth,
}

/// One extruded rectangle of the opening body.
struct Rect {
    solid: EntityId,
    profile: EntityId,
    /// What states the width along the wall and the height; the third number is the thickness of the wall.
    width: Dim,
    height: Dim,
    /// Width and height now, metres.
    w: f64,
    h: f64,
}

fn opening_rects(
    m: &Model,
    schema: &Schema,
    opening: EntityId,
    world: &Transform,
    dir: V3,
    to_m: f64,
) -> Result<Vec<Rect>, ApiErr> {
    let mut out: Vec<Rect> = Vec::new();
    for rep in shape_reps(m, schema, opening) {
        if !rep_named(m, rep, "Body") {
            continue;
        }
        for item in rep_items(m, rep) {
            let solid = m.get(item).ok_or_else(|| bad("the opening body is missing"))?;
            if !solid.type_name.eq_ignore_ascii_case("IFCEXTRUDEDAREASOLID") {
                return Err(unsupported(format!(
                    "the opening is built from {} (resize needs extruded rectangles)",
                    solid.type_name
                )));
            }
            let profile = solid
                .attributes
                .first()
                .and_then(|v| v.as_ref_id())
                .ok_or_else(|| bad("the extrusion has no profile"))?;
            let pe = m.get(profile).ok_or_else(|| bad("the profile is missing"))?;
            if !pe.type_name.eq_ignore_ascii_case("IFCRECTANGLEPROFILEDEF") {
                return Err(unsupported(format!(
                    "the profile of the opening is {} (resize needs a plain rectangle)",
                    pe.type_name
                )));
            }
            if pe.attributes.len() < 5 {
                return Err(bad("the rectangle profile is malformed"));
            }
            let frame = match solid.attributes.get(1).and_then(|v| v.as_ref_id()) {
                Some(ax) => read_axis3(m, ax, to_m)?,
                None => Transform::identity(),
            };
            let (rx, ry) = pe
                .attributes
                .get(2)
                .and_then(|v| v.as_ref_id())
                .and_then(|pl| m.get(pl))
                .and_then(|pl| pl.attributes.get(1))
                .and_then(|v| v.as_ref_id())
                .and_then(|d| coords(m, d))
                .filter(|c| c.len() >= 2 && c[0].hypot(c[1]) > 1e-12)
                .map(|c| (c[0] / c[0].hypot(c[1]), c[1] / c[0].hypot(c[1])))
                .unwrap_or((1.0, 0.0));
            let ext = solid
                .attributes
                .get(2)
                .and_then(|v| v.as_ref_id())
                .and_then(|d| coords(m, d))
                .filter(|c| c.len() >= 3)
                .unwrap_or_else(|| vec![0.0, 0.0, 1.0]);
            let axes = [
                lin(world, lin(&frame, [rx, ry, 0.0])),
                lin(world, lin(&frame, [-ry, rx, 0.0])),
                lin(world, lin(&frame, [ext[0], ext[1], ext[2]])),
            ];
            let unit_len = |v: V3| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-12);
            let along_of = |v: V3| (v[0] * dir[0] + v[1] * dir[1]).abs() / unit_len(v);
            let up_of = |v: V3| v[2].abs() / unit_len(v);
            let dims = [Dim::X, Dim::Y, Dim::Depth];
            let wi = (0..3).find(|i| along_of(axes[*i]) > 0.999);
            let hi = (0..3).find(|i| up_of(axes[*i]) > 0.999 && Some(*i) != wi);
            let (Some(wi), Some(hi)) = (wi, hi) else {
                return Err(unsupported(
                    "the rectangle of the opening is not square to the wall and the floor (resize needs it to be)",
                ));
            };
            let xd = pe.attributes.get(3).and_then(f64_of).ok_or_else(|| bad("XDim is not a number"))? * to_m;
            let yd = pe.attributes.get(4).and_then(f64_of).ok_or_else(|| bad("YDim is not a number"))? * to_m;
            let depth = solid.attributes.get(3).and_then(f64_of).ok_or_else(|| bad("Depth is not a number"))? * to_m;
            let value = |d: Dim| match d {
                Dim::X => xd,
                Dim::Y => yd,
                Dim::Depth => depth,
            };
            if (dims[wi] == Dim::Depth || dims[hi] == Dim::Depth) && m.reverse_index().referrers(item).len() > 1 {
                return Err(unsupported("the extrusion of the opening is shared with other shapes (resize needs its own)"));
            }
            let (width, height) = (dims[wi], dims[hi]);
            let (w, h) = (value(width), value(height));
            out.push(Rect {
                solid: item,
                profile,
                width,
                height,
                w,
                h,
            });
        }
    }
    let Some(first) = out.first() else {
        return Err(unsupported("the opening has no Body of extruded rectangles"));
    };
    if out.iter().any(|r| (r.w - first.w).abs() > EPS || (r.h - first.h).abs() > EPS) {
        return Err(unsupported(
            "the opening is made of rectangles of different sizes (resize needs one size)",
        ));
    }
    Ok(out)
}

/// The `IfcBoundingBox` items of a product's representations.
fn boxes_of(m: &Model, schema: &Schema, id: EntityId) -> Vec<EntityId> {
    shape_reps(m, schema, id)
        .into_iter()
        .flat_map(|r| rep_items(m, r))
        .filter(|i| m.get(*i).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCBOUNDINGBOX")))
        .collect()
}

/// The boxes that stand for an element go round its body as it is now.
pub(super) fn fit_boxes(m: &mut Model, schema: &'static Schema, to_m: f64, id: EntityId) -> Result<(), ApiErr> {
    if !boxes_of(m, schema, id).is_empty() {
        let (local, _) = body_points(m, id)?;
        boxes_round(m, schema, to_m, id, &local);
    }
    Ok(())
}

fn boxes_round(m: &mut Model, schema: &'static Schema, to_m: f64, id: EntityId, local: &[V3]) {
    if local.is_empty() {
        return;
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for q in local {
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    for bb in boxes_of(m, schema, id) {
        let corner = push(
            m,
            "IFCCARTESIANPOINT",
            vec![IV::List(lo.iter().map(|x| IV::Real(super::ifc_edit::snap(*x / to_m))).collect())],
        );
        let old_corner = m.get(bb).and_then(|e| e.attributes.first()).and_then(|v| v.as_ref_id());
        m.set_attribute(bb, 0, IV::Ref(corner));
        for k in 0..3 {
            m.set_attribute(bb, k + 1, IV::Real(super::ifc_edit::snap((hi[k] - lo[k]) / to_m)));
        }
        if let Some(c) = old_corner {
            collect_garbage(m, schema, vec![c]);
        }
    }
}

fn pos_num(p: &J, key: &str) -> Result<Option<f64>, ApiErr> {
    match num(p, key)? {
        Some(x) if x > 0.0 => Ok(Some(x)),
        Some(_) => Err(bad(format!("\"{key}\" must be greater than zero"))),
        None => Ok(None),
    }
}

fn resize_opening(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    if let Some(host) = ifc::voided_element_of(m, schema, target).ok().flatten().filter(|h| super::ifc_hole::lies(m, schema, *h)) {
        return super::ifc_hole::resize(m, schema, target, host, p, t);
    }
    let width = pos_num(p, "width")?;
    let height = pos_num(p, "height")?;
    let sill = num(p, "sill")?;
    if width.is_none() && height.is_none() && sill.is_none() {
        return Err(bad("resize_opening needs \"width\", \"height\" or \"sill\" (metres)"));
    }
    let tr = triple(m, schema, target)?;
    let to_m = units_m(m)?;
    let wall_world = world_of(m, tr.wall)?;
    let op_world = world_of(m, tr.opening)?;
    let (dir, how) = wall_axis(m, schema, tr.wall, &wall_world, to_m)?;
    let rects = opening_rects(m, schema, tr.opening, &op_world, dir, to_m)?;
    let (w_old, h_old) = (rects[0].w, rects[0].h);
    let (_, pts_old) = body_points(m, tr.opening)?;
    let (a0, a1) = span(&pts_old, dir).ok_or_else(|| unsupported("the opening has no body"))?;
    let (z0, _) = span(&pts_old, UP).ok_or_else(|| unsupported("the opening has no body"))?;
    let (w_new, h_new) = (width.unwrap_or(w_old), height.unwrap_or(h_old));
    let sill_old = z0 - wall_world.origin[2];
    let sill_new = sill.unwrap_or(sill_old);
    if (w_new - w_old).abs() < 1e-9 && (h_new - h_old).abs() < 1e-9 && (sill_new - sill_old).abs() < 1e-9 {
        return Err(bad("the opening already has this width, height and sill"));
    }
    // where it will be: the centre along the wall stays, the bottom is at the sill
    let centre = (a0 + a1) / 2.0;
    let bottom = wall_world.origin[2] + sill_new;
    check_fits(
        m,
        schema,
        &tr,
        dir,
        (centre - w_new / 2.0, centre + w_new / 2.0),
        Some((bottom, bottom + h_new)),
    )?;

    let mut group = vec![tr.opening];
    group.extend(tr.fillers.iter().copied());
    let before = origins(m, &group)?;

    // 1. the rectangles: a fresh profile each, the old ones may be shared
    for r in &rects {
        let old = m.get(r.profile).cloned().ok_or_else(|| bad("the profile is missing"))?;
        let mut attrs = old.attributes.to_vec();
        let mut depth = None;
        for (dim, v) in [(r.width, w_new), (r.height, h_new)] {
            match dim {
                Dim::X => attrs[3] = IV::Real(v / to_m),
                Dim::Y => attrs[4] = IV::Real(v / to_m),
                Dim::Depth => depth = Some(v / to_m),
            }
        }
        let fresh = push(m, "IFCRECTANGLEPROFILEDEF", attrs);
        m.set_attribute(r.solid, 0, IV::Ref(fresh));
        if let Some(d) = depth {
            m.set_attribute(r.solid, 3, IV::Real(d));
        }
        collect_garbage(m, schema, vec![r.profile]);
    }
    // 2. put it where it belongs: the rectangle grows about its own centre
    let (local, pts_new) = body_points(m, tr.opening)?;
    let (n0, n1) = span(&pts_new, dir).ok_or_else(|| err("edit_failed", "the opening lost its body"))?;
    let (nz0, _) = span(&pts_new, UP).ok_or_else(|| err("edit_failed", "the opening lost its body"))?;
    let slide_by = centre - (n0 + n1) / 2.0;
    let lift = bottom - nz0;
    if slide_by.abs() > 1e-7 || lift.abs() > 1e-7 {
        let mut scratch = Touched::default();
        place(
            m,
            schema,
            tr.opening,
            "move",
            &json!({"dx": dir[0] * slide_by, "dy": dir[1] * slide_by, "dz": lift}),
            &mut scratch,
        )?;
    }
    // 3. the fillers stay where they were, apart from the change of the sill
    let dz = bottom - z0;
    settle(m, schema, &tr.fillers, &before[1..], &vec![[0.0, 0.0, dz]; tr.fillers.len()], t)?;
    mark(m, schema, t, tr.opening);
    // 4. what states the size: the boxes of the opening, OverallWidth and OverallHeight of the fillers
    boxes_round(m, schema, to_m, tr.opening, &local);
    for f in &tr.fillers {
        let ty = m.get(*f).map(|e| e.type_name.to_string()).unwrap_or_default();
        let mut set = |name: &str, v: f64| {
            if ifc::attribute_slot(schema, &ty, name).is_ok() {
                let _ = ifc::set_attribute_by_name(m, schema, *f, name, IV::Real(v / to_m));
            }
        };
        if width.is_some() {
            set("OverallWidth", w_new);
        }
        if height.is_some() {
            set("OverallHeight", h_new);
        }
        if width.is_some() || height.is_some() {
            let who = guid(m, schema, *f).unwrap_or_default();
            warn(
                t,
                format!("the shape of {ty} {who} was not changed: only OverallWidth and OverallHeight are, the body has to be remade"),
            );
        }
    }

    // what was asked, as the library sees the result
    let (_, end_pts) = body_points(m, tr.opening)?;
    let (e0, e1) = span(&end_pts, dir).ok_or_else(|| err("edit_failed", "the opening lost its body"))?;
    let (ez0, ez1) = span(&end_pts, UP).ok_or_else(|| err("edit_failed", "the opening lost its body"))?;
    if ((e1 - e0) - w_new).abs() > EPS
        || ((ez1 - ez0) - h_new).abs() > EPS
        || (ez0 - bottom).abs() > EPS
        || ((e0 + e1) / 2.0 - centre).abs() > EPS
    {
        return Err(err(
            "edit_failed",
            format!(
                "the opening is {:.4} m wide and {:.4} m high from {:.4} m, not {w_new:.4} x {h_new:.4} from {bottom:.4}",
                e1 - e0,
                ez1 - ez0,
                ez0
            ),
        ));
    }
    t.info.insert("host".into(), json!(guids_of(m, schema, &[tr.wall]).pop()));
    t.info.insert("opening".into(), json!(guids_of(m, schema, &[tr.opening]).pop()));
    t.info.insert("fillers".into(), json!(guids_of(m, schema, &tr.fillers)));
    t.info.insert("axis_from".into(), json!(how));
    t.info.insert("width_m_before".into(), json!(round6(w_old)));
    t.info.insert("width_m_after".into(), json!(round6(e1 - e0)));
    t.info.insert("height_m_before".into(), json!(round6(h_old)));
    t.info.insert("height_m_after".into(), json!(round6(ez1 - ez0)));
    t.info.insert("sill_m_before".into(), json!(round6(sill_old)));
    t.info.insert("sill_m_after".into(), json!(round6(ez0 - wall_world.origin[2])));
    mark(m, schema, t, tr.opening);
    Ok(())
}

// ------------------------------------------------------------------------------------------ move_normal

fn move_normal(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let by = num(p, "by")?.ok_or_else(|| bad("move_normal needs \"by\" (metres across the axis; positive = to the left)"))?;
    if by.abs() < 1e-9 {
        return Err(bad("move_normal needs a non-zero \"by\""));
    }
    if !is_a(m, schema, target, "IfcWall") {
        return Err(unsupported("move_normal is for walls"));
    }
    let to_m = units_m(m)?;
    let world = world_of(m, target)?;
    let (dir, how) = wall_axis(m, schema, target, &world, to_m)?;
    let normal = [-dir[1], dir[0], 0.0];
    let shift = [normal[0] * by, normal[1] * by, 0.0];

    // the openings of the wall and what fills them go with it
    let mut group: Vec<EntityId> = Vec::new();
    for op in ifc::openings_of(m, schema, target).unwrap_or_default() {
        group.push(op);
        if is_a(m, schema, op, "IfcOpeningElement") {
            group.extend(ifc::fillings_of(m, schema, op).unwrap_or_default());
        }
    }
    let before = origins(m, &group)?;
    place(m, schema, target, "move", &json!({"dx": shift[0], "dy": shift[1], "dz": 0.0}), t)?;
    settle(m, schema, &group, &before, &vec![shift; group.len()], t)?;

    // joints are not followed: say so
    let joined: usize = ["RelatingElement", "RelatedElement"]
        .iter()
        .map(|a| {
            relations_of(m, schema, target, "IfcRelConnectsPathElements", a)
                .map(|v| v.len())
                .unwrap_or(0)
        })
        .sum();
    if joined > 0 && p.get("drag_joined").and_then(|x| x.as_bool()) != Some(true) {
        warn(t, format!("{joined} joint(s) to other walls were kept, the walls themselves did not move"));
    }
    let after = world_of(m, target)?;
    let moved = [after.origin[0] - world.origin[0], after.origin[1] - world.origin[1]];
    let across = moved[0] * normal[0] + moved[1] * normal[1];
    let along = moved[0] * dir[0] + moved[1] * dir[1];
    if (across - by).abs() > EPS || along.abs() > EPS {
        return Err(err(
            "edit_failed",
            format!("the wall moved {across:.4} m across and {along:.4} m along its axis, not {by:.4} m across"),
        ));
    }
    t.info.insert("by_m".into(), json!(by));
    t.info.insert("axis".into(), json!([round6(dir[0]), round6(dir[1])]));
    t.info.insert("normal".into(), json!([round6(normal[0]), round6(normal[1])]));
    t.info.insert("axis_from".into(), json!(how));
    t.info.insert("followed".into(), json!(guids_of(m, schema, &group)));
    Ok(())
}
