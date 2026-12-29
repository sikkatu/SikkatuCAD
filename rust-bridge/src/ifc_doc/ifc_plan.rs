// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `plan_sheet {storey?, height?, scale?, lang?, title?}`: the plan of a storey of any model as a drawing for paper. Here
//! the numbers of it are taken from the model, in millimetres in the plane of the plan; `plan_sheet.rs` of the crate draws
//! them.
//!
//! * What is cut is the outline of the bodies `height` over the floor (1.2 m); what is seen are the bodies below the cut.
//! * Doors and windows come from the openings of the walls, so a door has its width and its side whatever its body is.
//! * Rooms are the spaces of the model; a model without spaces has the rooms that its walls enclose.
//! * The plan is turned so that most walls lie along the sheet.
//!
//! Without `storey`: every storey that has walls, one sheet above the other.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use i_overlay::i_float::int::point::IntPoint;
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{apply_pt, guid, is_a, V3};
use super::ifc_mep::{attr_enum, name_of};
use super::ifc_penetration::{attr_bool_prop, bodies, ids_of, prop_text, AUTO_SET};
use super::ifc_spaces::{detect, spaces_on};
use super::ifc_takeoff::Reader;
use super::*;
use crate::plan_sheet::{Axis, Leaf, Opening, Plan, Room, Shape, What};
use crate::refusal::Refusal;
use crate::render_scene::{Draw, RenderScene};

type P2 = [f64; 2];
type IP = IntPoint<i64>;

/// Tenths of a millimetre: the grid that outlines are counted on.
const FINE: f64 = 10_000.0;

/// The plane of the plan: millimetres, turned by the direction of the walls.
pub(super) struct Plane {
    c: f64,
    s: f64,
}

impl Plane {
    /// Turned by so many radians.
    pub fn of(turn: f64) -> Plane {
        Plane { c: crate::exact::cos(turn), s: crate::exact::sin(turn) }
    }
    pub fn at(&self, x: f64, y: f64) -> P2 {
        [(x * self.c + y * self.s) * 1000.0, (-x * self.s + y * self.c) * 1000.0]
    }
    fn dir(&self, x: f64, y: f64) -> P2 {
        [x * self.c + y * self.s, -x * self.s + y * self.c]
    }
    fn fine(&self, p: V3) -> IP {
        let q = self.at(p[0], p[1]);
        IntPoint::new((q[0] * FINE / 1000.0).round() as i64, (q[1] * FINE / 1000.0).round() as i64)
    }
}

fn shapes(list: Vec<Vec<Vec<IP>>>, least_mm2: f64) -> Vec<Shape> {
    let k = 1000.0 / FINE;
    list.into_iter()
        .map(|s| s.into_iter().map(|c| c.iter().map(|p| [p.x as f64 * k, p.y as f64 * k]).collect::<Vec<P2>>()).collect::<Shape>())
        .filter(|s| crate::plan_sheet::area(s) > least_mm2)
        .collect()
}

fn joined(loops: &[Vec<IP>], rule: FillRule) -> Vec<Vec<Vec<IP>>> {
    if loops.is_empty() {
        return Vec::new();
    }
    loops.to_vec().overlay(&Vec::<Vec<IP>>::new(), OverlayRule::Subject, rule)
}

fn corners(d: &Draw) -> Vec<V3> {
    (0..d.pos.len() / 3).map(|v| d.world_vertex(v)).collect()
}

/// The outlines that a level plane cuts out of a body.
fn cut(d: &Draw, z: f64, plane: &Plane) -> Vec<Vec<IP>> {
    let pts = corners(d);
    let mut segs: Vec<(IP, IP)> = Vec::new();
    for t in d.idx.chunks_exact(3) {
        let Some(p) = t.iter().map(|i| pts.get(*i as usize).copied()).collect::<Option<Vec<V3>>>() else { continue };
        let up: Vec<bool> = p.iter().map(|q| q[2] > z).collect();
        if up[0] == up[1] && up[1] == up[2] {
            continue;
        }
        // the side of a triangle that goes up and the one that goes down: with that the outline has a direction
        let mut ends: [Option<IP>; 2] = [None, None];
        for i in 0..3 {
            let (a, b) = (p[i], p[(i + 1) % 3]);
            if up[i] != up[(i + 1) % 3] {
                let k = (z - a[2]) / (b[2] - a[2]);
                let q = plane.fine([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, z]);
                ends[usize::from(up[i])] = Some(q);
            }
        }
        if let [Some(a), Some(b)] = ends {
            if a != b {
                segs.push(if d.flip { (b, a) } else { (a, b) });
            }
        }
    }
    chains(segs)
}

/// The closed runs of directed pieces; ends that miss each other by a hair are taken together.
fn chains(segs: Vec<(IP, IP)>) -> Vec<Vec<IP>> {
    let key = |p: IP| (p.x.div_euclid(4), p.y.div_euclid(4));
    let mut from: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    for (i, (a, _)) in segs.iter().enumerate() {
        from.entry(key(*a)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let next = |p: IP, used: &[bool]| -> Option<usize> {
        let (kx, ky) = key(p);
        let mut best: Option<(i64, usize)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &i in from.get(&(kx + dx, ky + dy)).into_iter().flatten() {
                    if used[i] {
                        continue;
                    }
                    let q = segs[i].0;
                    let far = (q.x - p.x).abs() + (q.y - p.y).abs();
                    if far <= 4 && best.is_none_or(|b| far < b.0) {
                        best = Some((far, i));
                    }
                }
            }
        }
        best.map(|b| b.1)
    };
    let mut out = Vec::new();
    for i in 0..segs.len() {
        if used[i] {
            continue;
        }
        let mut run = vec![segs[i].0];
        let mut at = i;
        loop {
            used[at] = true;
            let end = segs[at].1;
            if (end.x - run[0].x).abs() + (end.y - run[0].y).abs() <= 4 {
                if run.len() > 2 {
                    out.push(run);
                }
                break;
            }
            run.push(end);
            let Some(n) = next(end, &used) else { break };
            at = n;
        }
    }
    out
}

/// The outline of what of a body lies between two heights, seen from above; `flats`: the outlines of its level faces one
/// by one (the treads of a stair).
fn seen(d: &Draw, lo: f64, hi: f64, plane: &Plane, flats: bool) -> Vec<Vec<Vec<IP>>> {
    let pts = corners(d);
    let mut by: std::collections::BTreeMap<i64, Vec<Vec<IP>>> = std::collections::BTreeMap::new();
    for t in d.idx.chunks_exact(3) {
        let Some(p) = t.iter().map(|i| pts.get(*i as usize).copied()).collect::<Option<Vec<V3>>>() else { continue };
        let (z0, z1) = (p[0][2].min(p[1][2]).min(p[2][2]), p[0][2].max(p[1][2]).max(p[2][2]));
        if z1 > hi || z1 < lo {
            continue;
        }
        let level = z1 - z0 < 0.002;
        if flats && !level {
            continue;
        }
        let mut c: Vec<IP> = p.iter().map(|q| plane.fine(*q)).collect();
        let twice = (c[1].x - c[0].x) as i128 * (c[2].y - c[0].y) as i128 - (c[2].x - c[0].x) as i128 * (c[1].y - c[0].y) as i128;
        if twice == 0 {
            continue;
        }
        if twice < 0 {
            c.reverse();
        }
        by.entry(if flats { (z1 * 200.0).round() as i64 } else { 0 }).or_default().push(c);
    }
    by.into_values().flat_map(|l| joined(&l, FillRule::NonZero)).collect()
}

/// The outline of a whole body, seen from above.
pub(super) fn shadow(tris: &[[V3; 3]], plane: &Plane) -> Vec<Shape> {
    let loops: Vec<Vec<IP>> = tris.iter().filter_map(|t| {
        let mut c: Vec<IP> = t.iter().map(|q| plane.fine(*q)).collect();
        let twice = (c[1].x - c[0].x) as i128 * (c[2].y - c[0].y) as i128 - (c[2].x - c[0].x) as i128 * (c[1].y - c[0].y) as i128;
        if twice < 0 {
            c.reverse();
        }
        (twice != 0).then_some(c)
    }).collect();
    shapes(joined(&loops, FillRule::NonZero), 100.0)
}

/// What a class is on a plan.
fn what_of(class: &str) -> Option<What> {
    Some(match class {
        c if c.starts_with("IfcWall") => What::Wall,
        c if c.starts_with("IfcColumn") => What::Column,
        "IfcCurtainWall" | "IfcPlate" | "IfcMember" => What::Glass,
        "IfcWindow" | "IfcDoor" => What::Fill,
        c if c.starts_with("IfcStair") || c.starts_with("IfcRamp") => What::Stair,
        "IfcRailing" => What::Rail,
        c if c.starts_with("IfcSlab") => What::Slab,
        "IfcChimney" | "IfcBuildingElementProxy" | "IfcShadingDevice" => What::Other,
        "IfcFurnishingElement" | "IfcFurniture" | "IfcSystemFurnitureElement" | "IfcSanitaryTerminal" | "IfcFlowTerminal" | "IfcElectricAppliance" | "IfcFlowStorageDevice" | "IfcTank"
        | "IfcBoiler" | "IfcSpaceHeater" => What::Thing,
        _ => return None,
    })
}

/// The direction that most of the walls have, radians from the axis x to it, not more than half a right angle.
pub(super) fn turn_of(walls: &[super::ifc_walls::Wall]) -> f64 {
    let (mut c, mut s) = (0.0, 0.0);
    for w in walls {
        let d = w.dir();
        let a = 4.0 * crate::exact::atan2(d[1], d[0]);
        c += w.len() * crate::exact::cos(a);
        s += w.len() * crate::exact::sin(a);
    }
    let a = crate::exact::atan2(s, c) / 4.0;
    // half a degree is the hand of whoever drew it and not a turned house
    if a.abs() < 0.002 { 0.0 } else { a }
}

/// The openings of the walls of a storey.
fn openings(m: &Model, schema: &Schema, reader: &Reader, walls: &[super::ifc_walls::Wall], floor: f64, height: f64, plane: &Plane) -> Vec<Opening> {
    let units = ifc::geometry::units::resolve(m).ok();
    let mut out = Vec::new();
    for w in walls {
        let (d, t) = (w.dir(), w.t);
        let n = [-d[1], d[0]];
        for o in ifc::openings_of(m, schema, w.id).unwrap_or_default() {
            if prop_text(m, schema, o, AUTO_SET, "Source").as_deref() == Some("penetration") {
                continue;
            }
            let Some(b) = bodies(m, &[o], true).into_iter().next() else { continue };
            let (mut x0, mut x1, mut z0, mut z1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
            for p in b.tris.iter().flatten() {
                let l = (p[0] - w.a[0]) * d[0] + (p[1] - w.a[1]) * d[1];
                (x0, x1) = (x0.min(l), x1.max(l));
                (z0, z1) = (z0.min(p[2]), z1.max(p[2]));
            }
            let (z0, z1) = (z0.max(w.z0), z1.min(w.z1));
            if !(x1 - x0 > 0.05 && z1 - z0 > 0.05) || z0 > floor + height + 1.0 || z1 < floor {
                continue;
            }
            let fill = ifc::fillings_of(m, schema, o).unwrap_or_default().into_iter().next();
            let is = |c: &str| fill.is_some_and(|f| is_a(m, schema, f, c));
            let door = is("IfcDoor") || (fill.is_none() && z0 < floor + 0.05);
            let leaf = fill.filter(|_| is("IfcDoor")).and_then(|f| {
                let units = units.as_ref()?;
                let world = ifc::product_world_transform(m, units, f).ok()?;
                // a door says it itself, or its type or its style does
                let of = |id: EntityId| attr_enum(m, schema, id, "OperationType");
                let how = of(f).or_else(|| reader.type_of(f).and_then(of)).and_then(|w| super::ifc_door::moves_of(&w));
                let (o, x, y) = (apply_pt(&world, [0.0; 3]), apply_pt(&world, [1.0, 0.0, 0.0]), apply_pt(&world, [0.0, 1.0, 0.0]));
                Some(Leaf::of(how, plane.dir(x[0] - o[0], x[1] - o[1]), plane.dir(y[0] - o[0], y[1] - o[1])))
            });
            let at = |l: f64| plane.at(w.a[0] + d[0] * l, w.a[1] + d[1] * l);
            out.push(Opening {
                door,
                filled: fill.is_some(),
                a: at(x0),
                b: at(x1),
                across: plane.dir(n[0], n[1]),
                thick: t * 1000.0,
                sill: (z0 - floor) * 1000.0,
                head: (z1 - floor) * 1000.0,
                leaf,
                cut: z0 < floor + height && z1 > floor + height,
                given: fill.and_then(|f| super::ifc_drawings::said_mark(m, schema, f)),
                mark: String::new(),
                guid: guid(m, schema, fill.unwrap_or(o)),
            });
        }
    }
    out
}

fn rooms(m: &Model, schema: &'static Schema, storey: EntityId, plane: &Plane) -> Vec<Room> {
    let shape = |s: &[Vec<IP>]| -> Shape { s.iter().map(|c| c.iter().map(|p| plane.at(p.x as f64 / 1000.0, p.y as f64 / 1000.0)).collect()).collect() };
    let of: Vec<Room> = spaces_on(m, schema, storey)
        .into_iter()
        .filter(|s| s.area > 0.3)
        .map(|s| {
            let name = s.long.clone().filter(|l| !l.trim().is_empty()).or_else(|| s.name.clone()).unwrap_or_default();
            let number = s.name.filter(|n| *n != name).unwrap_or_default();
            let area = s.area;
            Room { name, number, area, shape: shape(&s.shape), guid: guid(m, schema, s.id) }
        })
        .collect();
    if !of.is_empty() {
        let mut of = of;
        of.sort_by_key(|r| (super::ifc_takeoff::natural(&r.number), super::ifc_takeoff::natural(&r.name)));
        return of;
    }
    detect(m, schema, storey)
        .into_iter()
        .filter(|r| r.area > 0.3)
        .map(|r| {
            let mut s = vec![r.outer.clone()];
            s.extend(r.holes.iter().cloned());
            Room { name: String::new(), number: String::new(), area: r.area, shape: shape(&s), guid: None }
        })
        .collect()
}

/// The plan of one storey; `None` when it has nothing that a plan shows.
fn plan_of(doc: (&Model, &'static Schema, &RenderScene), storey: EntityId, height: f64, axes: &[crate::view::Axis]) -> Option<Plan> {
    let (m, schema, scene) = doc;
    let units = ifc::geometry::units::resolve(m).ok()?;
    let floor = ifc::product_world_transform(m, &units, storey).ok()?.origin[2];
    let walls: Vec<_> = super::ifc_walls::walls_of(m, schema, Some(storey), false).into_iter().filter(|w| !w.virt && w.len() > 0.05).collect();
    if walls.is_empty() {
        return None;
    }
    let turn = turn_of(&walls);
    let plane = Plane::of(turn);
    let reader = Reader::new(m, schema, false).ok()?;
    // a level that no face lies in
    let z = floor + height + 0.000_37;
    let mut plan = Plan { name: name_of(m, schema, storey).unwrap_or_default(), level: floor, turn: turn.to_degrees(), ..Plan::default() };
    let mut solid: std::collections::BTreeMap<What, Vec<Vec<IP>>> = std::collections::BTreeMap::new();
    let layers: std::collections::BTreeSet<EntityId> = super::ifc_layers::of_walls(m, schema).into_iter().collect();
    for (i, d) in scene.draws.iter().enumerate() {
        let info = &scene.infos[i];
        let front = layers.contains(&EntityId(info.entity)).then(|| if attr_enum(m, schema, EntityId(info.entity), "PredefinedType").as_deref() == Some("INSULATION") { What::Insulation } else { What::Facing });
        let Some(what) = front.or_else(|| what_of(&info.class)) else { continue };
        if d.idx.is_empty() || d.bbox.hi[2] < floor - 0.6 || d.bbox.lo[2] > z {
            continue;
        }
        let id = EntityId(info.entity);
        let of = guid(m, schema, id);
        // a stair stands on the storey below as well: its own flight is shown, and of the others only what is cut here
        let own = reader.storey(id).is_none_or(|s| s == storey);
        if d.bbox.hi[2] > z {
            let loops = cut(d, z, &plane);
            if what == What::Stair || what == What::Slab {
                // the line where a flight or a sloping roof goes through the cut
                plan.seen.extend(shapes(joined(&loops, FillRule::NonZero), 100.0).into_iter().map(|s| (what, s, of.clone())));
            } else if what != What::Thing {
                let one = joined(&loops, FillRule::NonZero);
                let one = if one.is_empty() { joined(&loops, FillRule::EvenOdd) } else { one };
                if matches!(what, What::Wall | What::Column | What::Facing) {
                    plan.bodies.extend(shapes(one.clone(), 25.0).into_iter().map(|s| (s, of.clone())));
                }
                solid.entry(what).or_default().extend(one.into_iter().flatten());
            }
        }
        if !own {
            continue;
        }
        match what {
            What::Stair => plan.seen.extend(shapes(seen(d, floor + 0.02, z, &plane, true), 5_000.0).into_iter().map(|s| (what, s, of.clone()))),
            What::Thing | What::Rail | What::Other => plan.seen.extend(shapes(seen(d, floor - 0.05, z, &plane, false), 400.0).into_iter().map(|s| (what, s, of.clone()))),
            What::Slab if d.bbox.hi[2] < floor + 0.35 => plan.seen.extend(shapes(seen(d, floor - 0.6, floor + 0.35, &plane, false), 10_000.0).into_iter().map(|s| (what, s, of.clone()))),
            _ => {}
        }
    }
    for (what, loops) in solid {
        plan.cut.extend(shapes(joined(&loops, FillRule::NonZero), 25.0).into_iter().map(|s| (what, s)));
    }
    // a roof storey, or walls that all end below the cut
    if !plan.cut.iter().any(|(w, _)| matches!(w, What::Wall | What::Column)) {
        return None;
    }
    plan.openings = openings(m, schema, &reader, &walls, floor, height, &plane);
    plan.rooms = rooms(m, schema, storey, &plane);
    let outer = super::ifc_spaces::outer_walls(&walls);
    plan.walls = walls
        .iter()
        .map(|w| crate::plan_sheet::Wall {
            a: plane.at(w.a[0], w.a[1]),
            b: plane.at(w.b[0], w.b[1]),
            thick: w.t * 1000.0,
            outer: attr_bool_prop(m, schema, w.id, "Pset_WallCommon", "IsExternal").unwrap_or_else(|| outer.contains(&w.id)),
        })
        .collect();
    let here = guid(m, schema, storey);
    plan.axes = axes
        .iter()
        .filter(|a| a.storey.is_none() || a.storey == here || axes.iter().all(|b| b.storey == a.storey))
        .map(|a| Axis { tag: a.tag.clone(), points: a.points.iter().map(|p| plane.at(p[0], p[1])).collect() })
        .collect();
    let north = super::ifc_sun::north_of(m, schema).unwrap_or(0.0).to_radians();
    plan.north = plane.dir(crate::exact::sin(north), crate::exact::cos(north));
    Some(plan)
}

/// The plans of all storeys that have one, from the lowest up, each with the GlobalId of its storey.
pub(super) fn plans(m: &Model, schema: &'static Schema, scene: &RenderScene, height: f64) -> Vec<(String, Plan)> {
    let axes = super::ifc_axes::axes_of(m, schema);
    let of = ids_of(m, schema, "IfcBuildingStorey").into_iter().filter_map(|s| Some((guid(m, schema, s)?, plan_of((m, schema, scene), s, height, &axes)?)));
    let mut out: Vec<(String, Plan)> = of.collect();
    out.sort_by(|a, b| a.1.level.total_cmp(&b.1.level).then(a.0.cmp(&b.0)));
    out
}

/// `plan_sheet`.
pub(super) fn op_plan_sheet(m: &Model, schema: &'static Schema, scene: &RenderScene, v: &J) -> Result<J, ApiErr> {
    let number = |key: &'static str, usual: f64, lo: f64, hi: f64| -> Result<f64, ApiErr> {
        match v.get(key) {
            None | Some(J::Null) => Ok(usual),
            Some(x) => x
                .as_f64()
                .filter(|x| (lo..=hi).contains(x))
                .ok_or_else(|| Refusal::bad("param_out_of_range", format!("{key} must be from {lo} to {hi}, not {x}")).param(key).into()),
        }
    };
    let height = number("height", 1.2, 0.1, 10.0)?;
    let scale = number("scale", 100.0, 1.0, 1000.0)?;
    let lang = v.get("lang").and_then(|x| x.as_str()).unwrap_or("en");
    let title = v.get("title").and_then(|x| x.as_str()).unwrap_or("");
    let want = v.get("storey").and_then(|x| x.as_str()).filter(|s| !s.is_empty());
    let named = |id: EntityId, want: &str| guid(m, schema, id).as_deref() == Some(want) || name_of(m, schema, id).as_deref() == Some(want);
    let mut storeys: Vec<EntityId> = ids_of(m, schema, "IfcBuildingStorey");
    if let Some(w) = want {
        storeys.retain(|s| named(*s, w));
        if storeys.is_empty() {
            return Err(Refusal::bad("param_bad_value", format!("\"storey\": the model has no storey {w}")).param("storey").into());
        }
    }
    let axes = super::ifc_axes::axes_of(m, schema);
    let mut plans: Vec<Plan> = storeys.into_iter().filter_map(|s| plan_of((m, schema, scene), s, height, &axes)).collect();
    plans.sort_by(|a, b| a.level.total_cmp(&b.level));
    if plans.is_empty() {
        return Err(Refusal::bad("no_walls_for_plan", "there is no storey with walls to make a plan of").param("storey").into());
    }
    let (text, told) = crate::plan_sheet::dxf(&mut plans, scale, lang, title).map_err(|e| err("internal", e))?;
    let mut out = json!({"format": "dxf", "text": text, "sheets": plans.len(), "scale": scale, "height": height});
    for (k, x) in told.as_object().into_iter().flatten() {
        out[k] = x.clone();
    }
    Ok(out)
}
