// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The codes of `model_check` that need rooms, layers and openings for runs (stage C14 and the decisions after C17):
//! `penetration_edge`, `penetration_spacing`, `wall_layers_mismatch`, `space_no_slab`, `no_entrance`,
//! `space_unreachable`, `door_blocked`. The table of codes is in `ifc_check.rs`.
use std::collections::{HashMap, HashSet, VecDeque};

use ifc::{EntityId, Model, Schema};
use serde_json::Value as J;

use super::ifc_check::Findings;
use super::ifc_edit::{guid, is_a, V3};
use super::ifc_mep::{name_of, prop_real};
use super::ifc_penetration::{bodies, container_of, ids_of, prop_text, Body, AUTO_SET, OPENING_SET};
use super::ifc_spaces::{detect, Room};
use super::ifc_walls::{layers, to_segment, walls_of, Wall};
use super::*;
use crate::refusal::Refusal;

type P2 = [f64; 2];

/// Furniture and equipment that may stand in front of a door.
const LOOSE: &[&str] = &[
    "IfcFurnishingElement",
    "IfcFurniture",
    "IfcBuildingElementProxy",
    "IfcFlowTerminal",
    "IfcEnergyConversionDevice",
    "IfcFlowStorageDevice",
    "IfcFlowMovingDevice",
    "IfcFlowTreatmentDevice",
    "IfcTransportElement",
];

fn is_run_opening(m: &Model, schema: &Schema, o: EntityId) -> bool {
    prop_text(m, schema, o, OPENING_SET, "Kind").is_some() || prop_text(m, schema, o, AUTO_SET, "Source").as_deref() == Some("penetration")
}

/// The box of `b` in the frame of the host body.
fn box_in(host: &Body, b: &Body) -> (V3, V3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for c in b.corners() {
        let l = host.local(c);
        for k in 0..3 {
            lo[k] = lo[k].min(l[k]);
            hi[k] = hi[k].max(l[k]);
        }
    }
    (lo, hi)
}

/// The clear gap between two boxes in the plane of the host (the two axes that are not its thickness).
fn face_gap(a: &(V3, V3), b: &(V3, V3), thin: usize) -> f64 {
    (0..3).filter(|k| *k != thin).map(|k| (b.0[k] - a.1[k]).max(a.0[k] - b.1[k])).fold(f64::NEG_INFINITY, f64::max)
}

fn face_size(a: &(V3, V3), thin: usize) -> f64 {
    (0..3).filter(|k| *k != thin).map(|k| a.1[k] - a.0[k]).fold(0.0, f64::max)
}

fn centre(a: &(V3, V3), host: &Body) -> V3 {
    let c = [(a.0[0] + a.1[0]) / 2.0, (a.0[1] + a.1[1]) / 2.0, (a.0[2] + a.1[2]) / 2.0];
    super::ifc_edit::apply_pt(&host.world, c)
}

fn openings_for_runs(f: &mut Findings, m: &Model, schema: &Schema, on_storey: &dyn Fn(EntityId) -> bool, want: &dyn Fn(&str) -> bool) {
    let rules = super::ifc_palette::opening_rules();
    let edge = rules["edge_distance"].as_f64().unwrap_or(0.3);
    let g = |id: EntityId| guid(m, schema, id);
    let mut hosts = ids_of(m, schema, "IfcWall");
    hosts.extend(ids_of(m, schema, "IfcSlab"));
    for h in hosts.into_iter().filter(|h| on_storey(*h)) {
        let openings = ifc::openings_of(m, schema, h).unwrap_or_default();
        if !openings.iter().any(|o| is_run_opening(m, schema, *o)) {
            continue;
        }
        let Some(hb) = bodies(m, &[h], false).into_iter().next() else { continue };
        let thin = hb.thin_axis();
        let wall = is_a(m, schema, h, "IfcWall");
        let boxes: Vec<(EntityId, bool, (V3, V3))> = bodies(m, &openings, false).iter().map(|b| (b.id, is_run_opening(m, schema, b.id), box_in(&hb, b))).collect();
        // the long axis of a wall in plan: its ends
        let long = (0..3).filter(|k| *k != thin && hb.axis(*k)[2].abs() < 0.5).max_by(|a, b| hb.extent(*a).total_cmp(&hb.extent(*b)));
        for (i, (oi, run_i, bi)) in boxes.iter().enumerate() {
            if !run_i {
                continue;
            }
            if want("penetration_edge") {
                let mut near: Option<(f64, Option<EntityId>)> = None;
                for (oj, run_j, bj) in &boxes {
                    if oj == oi || *run_j {
                        continue;
                    }
                    let gap = face_gap(bi, bj, thin);
                    if gap < edge && near.is_none_or(|n| gap < n.0) {
                        near = Some((gap, Some(*oj)));
                    }
                }
                if wall {
                    if let Some(k) = long {
                        let gap = (bi.0[k] - hb.local_lo[k]).min(hb.local_hi[k] - bi.1[k]);
                        if gap < edge && near.is_none_or(|n| gap < n.0) {
                            near = Some((gap, None));
                        }
                    }
                }
                if let Some((gap, other)) = near {
                    let (gap_mm, need_mm) = (gap.max(0.0) * 1000.0, edge * 1000.0);
                    let msg = match other {
                        Some(_) => format!("an opening for a run is {gap_mm:.0} mm from a door or window opening; {need_mm:.0} mm is needed"),
                        None => format!("an opening for a run is {gap_mm:.0} mm from the end of the wall; {need_mm:.0} mm is needed"),
                    };
                    f.add(
                        "penetration_edge",
                        vec![g(*oi), g(h), other.and_then(g)],
                        msg,
                        Some(centre(bi, &hb)),
                        "move the run, or ask the engineer whether the place is allowed",
                    );
                }
            }
            if want("penetration_spacing") {
                for (oj, run_j, bj) in boxes.iter().skip(i + 1) {
                    if !run_j {
                        continue;
                    }
                    let need = 2.0 * face_size(bi, thin).max(face_size(bj, thin));
                    let gap = face_gap(bi, bj, thin);
                    if gap < need {
                        f.add(
                            "penetration_spacing",
                            vec![g(*oi), g(*oj), g(h)],
                            format!("two openings for runs are {:.0} mm apart; twice the larger is {:.0} mm", gap.max(0.0) * 1000.0, need * 1000.0),
                            Some(centre(bi, &hb)),
                            "add_penetrations with merge: true makes one opening of them, or move a run",
                        );
                    }
                }
            }
        }
    }
}

fn wall_layers(f: &mut Findings, m: &Model, schema: &Schema, on_storey: &dyn Fn(EntityId) -> bool) {
    let ids: Vec<EntityId> = ids_of(m, schema, "IfcWall").into_iter().filter(|w| on_storey(*w)).collect();
    let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
    let all = walls_of(m, schema, None, false);
    for id in ids {
        let Some(l) = layers(m, schema, id) else { continue };
        let sum: f64 = l.iter().map(|x| x.thickness).sum();
        let body = prop_real(m, schema, id, super::ifc_walls::WALL_SET, "Thickness").map(|t| t * k).or_else(|| all.iter().find(|w| w.id == id).map(|w| w.t));
        let Some(t) = body else { continue };
        if (sum - t).abs() > 0.002 {
            f.add(
                "wall_layers_mismatch",
                vec![guid(m, schema, id)],
                format!("the layers add up to {:.0} mm, the wall is {:.0} mm thick", sum * 1000.0, t * 1000.0),
                None,
                "set the thickness to the sum of the layers, or change a layer",
            );
        }
    }
}

fn inside(p: P2, c: &[P2]) -> bool {
    let mut odd = false;
    let n = c.len();
    for i in 0..n {
        let (a, b) = (c[i], c[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

/// The points of a room outline (whole millimetres) in metres.
fn room_pts(c: &[i_overlay::i_float::int::point::IntPoint<i64>]) -> Vec<P2> {
    c.iter().map(|p| [p.x as f64 / 1000.0, p.y as f64 / 1000.0]).collect()
}

fn room_at(rooms: &[(Vec<P2>, Vec<Vec<P2>>)], p: P2) -> Option<usize> {
    rooms.iter().position(|(o, holes)| inside(p, o) && holes.iter().all(|h| !inside(p, h)))
}

/// A door in plan: its middle, the direction through its wall, its width and the bottom of it.
struct Door {
    id: EntityId,
    c: P2,
    n: P2,
    w: f64,
    z: f64,
    /// Half the thickness of its wall (from the middle to the face), or of the door.
    half: f64,
}

fn doors_of(m: &Model, schema: &Schema, storey: EntityId, walls: &[Wall]) -> Vec<Door> {
    let ids: Vec<EntityId> = ids_of(m, schema, "IfcDoor").into_iter().filter(|d| container_of(m, schema, *d) == Some(storey) || host_storey(m, schema, *d) == Some(storey)).collect();
    let mut out = Vec::new();
    for b in bodies(m, &ids, false) {
        let flat: Vec<usize> = (0..3).filter(|k| b.axis(*k)[2].abs() < 0.5).collect();
        if flat.len() != 2 {
            continue;
        }
        let (kw, kt) = if b.extent(flat[0]) >= b.extent(flat[1]) { (flat[0], flat[1]) } else { (flat[1], flat[0]) };
        let c3 = b.centre();
        let c = [c3[0], c3[1]];
        let a = b.axis(kt);
        let mut n = [a[0], a[1]];
        let l = (n[0] * n[0] + n[1] * n[1]).sqrt().max(1e-9);
        n = [n[0] / l, n[1] / l];
        let wall = walls.iter().filter(|w| to_segment(c, w.a, w.b).0 < w.t / 2.0 + 0.05).min_by(|x, y| to_segment(c, x.a, x.b).0.total_cmp(&to_segment(c, y.a, y.b).0));
        let half = wall.map(|w| {
            let d = w.dir();
            n = [-d[1], d[0]];
            w.t / 2.0
        }).unwrap_or(b.extent(kt) / 2.0);
        out.push(Door { id: b.id, c, n, w: b.extent(kw), z: b.lo[2], half });
    }
    out
}

/// The storey of the wall a door fills (a door of another program may be contained nowhere itself).
fn host_storey(m: &Model, schema: &Schema, door: EntityId) -> Option<EntityId> {
    let fills = super::ifc_edit::relations_of(m, schema, door, "IfcRelFillsElement", "RelatedBuildingElement").ok()?;
    let opening = fills.into_iter().find_map(|r| super::ifc_mep::attr_ref(m, schema, r, "RelatingOpeningElement"))?;
    let voids = super::ifc_edit::relations_of(m, schema, opening, "IfcRelVoidsElement", "RelatedOpeningElement").ok()?;
    let wall = voids.into_iter().find_map(|r| super::ifc_mep::attr_ref(m, schema, r, "RelatingBuildingElement"))?;
    container_of(m, schema, wall)
}

fn storey_z(m: &Model, s: EntityId) -> f64 {
    ifc::geometry::units::resolve(m).ok().and_then(|u| ifc::product_world_transform(m, &u, s).ok()).map(|t| t.origin[2]).unwrap_or(0.0)
}

/// The convex hull of points in plan (counter-clockwise).
fn hull(mut p: Vec<P2>) -> Vec<P2> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    if p.len() < 3 {
        return p;
    }
    let cr = |o: P2, a: P2, b: P2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower: Vec<P2> = Vec::new();
    for q in &p {
        while lower.len() >= 2 && cr(lower[lower.len() - 2], lower[lower.len() - 1], *q) <= 0.0 {
            lower.pop();
        }
        lower.push(*q);
    }
    let mut upper: Vec<P2> = Vec::new();
    for q in p.iter().rev() {
        while upper.len() >= 2 && cr(upper[upper.len() - 2], upper[upper.len() - 1], *q) <= 0.0 {
            upper.pop();
        }
        upper.push(*q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Whether two convex polygons overlap by more than `eps` (separating axes).
fn convex_overlap(a: &[P2], b: &[P2], eps: f64) -> bool {
    for poly in [a, b] {
        let n = poly.len();
        for i in 0..n {
            let (p, q) = (poly[i], poly[(i + 1) % n]);
            let ax = [-(q[1] - p[1]), q[0] - p[0]];
            let l = (ax[0] * ax[0] + ax[1] * ax[1]).sqrt();
            if l < 1e-12 {
                continue;
            }
            let ax = [ax[0] / l, ax[1] / l];
            let span = |s: &[P2]| s.iter().map(|v| v[0] * ax[0] + v[1] * ax[1]).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
            let (a0, a1) = span(a);
            let (b0, b1) = span(b);
            if a1 - b0 <= eps || b1 - a0 <= eps {
                return false;
            }
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn rooms_and_doors(
    f: &mut Findings,
    m: &Model,
    schema: &Schema,
    want: &dyn Fn(&str) -> bool,
    storey_filter: Option<&str>,
    approach: f64,
    wheelchair: bool,
) {
    let g = |id: EntityId| guid(m, schema, id);
    let mut storeys: Vec<(f64, EntityId)> = m
        .ids_of_type("IFCBUILDINGSTOREY")
        .iter()
        .map(|s| (storey_z(m, *s), *s))
        .collect();
    storeys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let selected = |s: EntityId| storey_filter.is_none_or(|w| guid(m, schema, s).as_deref() == Some(w) || name_of(m, schema, s).as_deref() == Some(w));
    let need_rooms = want("no_entrance") || want("space_unreachable");
    let mut lowest_with_rooms = true;
    // the furniture and equipment: read once, and only when there is a door to judge
    let mut loose_bodies: Option<Vec<Body>> = None;
    let stairs: Vec<EntityId> = ["IfcStair", "IfcStairFlight"].iter().flat_map(|c| ids_of(m, schema, c)).collect();
    let stair_bodies = if need_rooms { bodies(m, &stairs, false) } else { Vec::new() };
    for (_, storey) in storeys {
        let walls = walls_of(m, schema, Some(storey), true);
        if walls.is_empty() {
            continue;
        }
        let real_walls: Vec<Wall> = walls.iter().filter(|w| !w.virt).cloned().collect();
        let doors = doors_of(m, schema, storey, &real_walls);
        // door_blocked: the zone in front of each door, both sides
        if want("door_blocked") && selected(storey) && !doors.is_empty() {
            let loose_bodies = loose_bodies.get_or_insert_with(|| {
                let ids: HashSet<EntityId> = LOOSE.iter().flat_map(|c| ids_of(m, schema, c)).collect();
                bodies(m, &ids.into_iter().collect::<Vec<_>>(), false)
            });
            for d in &doors {
                let (depth, width) = if wheelchair { (1.5, d.w.max(1.5)) } else { (approach, d.w) };
                let t = [-d.n[1], d.n[0]];
                for side in [1.0, -1.0] {
                    let n = [d.n[0] * side, d.n[1] * side];
                    let face = [d.c[0] + n[0] * d.half, d.c[1] + n[1] * d.half];
                    let far = [face[0] + n[0] * depth, face[1] + n[1] * depth];
                    let zone = hull(vec![
                        [face[0] + t[0] * width / 2.0, face[1] + t[1] * width / 2.0],
                        [face[0] - t[0] * width / 2.0, face[1] - t[1] * width / 2.0],
                        [far[0] + t[0] * width / 2.0, far[1] + t[1] * width / 2.0],
                        [far[0] - t[0] * width / 2.0, far[1] - t[1] * width / 2.0],
                    ]);
                    for b in loose_bodies.iter() {
                        if b.lo[2] > d.z + 1.5 || b.hi[2] < d.z + 0.05 {
                            continue;
                        }
                        let plan = hull(b.corners().iter().map(|c| [c[0], c[1]]).collect());
                        if plan.len() >= 3 && convex_overlap(&zone, &plan, 0.01) {
                            f.add(
                                "door_blocked",
                                vec![g(d.id), g(b.id)],
                                format!("{} stands in the {width:.2} × {depth:.2} m in front of a door", name_of(m, schema, b.id).unwrap_or_else(|| "?".into())),
                                Some([(face[0] + far[0]) / 2.0, (face[1] + far[1]) / 2.0, d.z]),
                                if wheelchair { "move it: a wheelchair needs 1.5 × 1.5 m in front of a door" } else { "move it, or set door_approach" },
                            );
                        }
                    }
                }
            }
        }
        if !need_rooms {
            continue;
        }
        let found: Vec<Room> = detect(m, schema, storey);
        if found.is_empty() {
            continue;
        }
        let rooms: Vec<(Vec<P2>, Vec<Vec<P2>>)> = found.iter().map(|r| (room_pts(&r.outer), r.holes.iter().map(|h| room_pts(h)).collect())).collect();
        // the doors join rooms, or a room and the outside (None)
        let mut links: Vec<(Option<usize>, Option<usize>)> = Vec::new();
        for d in &doors {
            let probe = d.half + 0.15;
            let a = room_at(&rooms, [d.c[0] + d.n[0] * probe, d.c[1] + d.n[1] * probe]);
            let b = room_at(&rooms, [d.c[0] - d.n[0] * probe, d.c[1] - d.n[1] * probe]);
            if a != b {
                links.push((a, b));
            }
        }
        // boundaries without a wall join the rooms on both sides
        let virt: HashSet<EntityId> = walls.iter().filter(|w| w.virt).map(|w| w.id).collect();
        let mut by_virt: HashMap<EntityId, Vec<usize>> = HashMap::new();
        for (i, r) in found.iter().enumerate() {
            for w in r.walls.iter().filter(|w| virt.contains(w)) {
                by_virt.entry(*w).or_default().push(i);
            }
        }
        for list in by_virt.values() {
            for k in 1..list.len() {
                links.push((Some(list[0]), Some(list[k])));
            }
        }
        let entrances: Vec<usize> = links.iter().filter_map(|l| match l {
            (Some(a), None) | (None, Some(a)) => Some(*a),
            _ => None,
        }).collect();
        let label_of = |i: usize| found[i].label;
        let space_at = |i: usize| -> Option<String> {
            let p = label_of(i);
            m.ids_of_type("IFCSPACE").iter().find(|s| {
                bodies(m, &[**s], false).first().is_some_and(|b| p[0] >= b.lo[0] && p[0] <= b.hi[0] && p[1] >= b.lo[1] && p[1] <= b.hi[1])
            }).and_then(|s| g(*s))
        };
        let z = storey_z(m, storey);
        if want("no_entrance") && lowest_with_rooms && selected(storey) && entrances.is_empty() {
            f.add(
                "no_entrance",
                vec![g(storey)],
                format!("the storey {} has no door from a room to the outside", name_of(m, schema, storey).unwrap_or_default()),
                None,
                "add a door to an outer wall",
            );
        }
        lowest_with_rooms = false;
        if want("space_unreachable") && selected(storey) {
            let mut start: HashSet<usize> = entrances.iter().copied().collect();
            for b in &stair_bodies {
                if b.hi[2] < z - 0.5 || b.lo[2] > z + 1.0 {
                    continue;
                }
                let c = b.centre();
                if let Some(i) = room_at(&rooms, [c[0], c[1]]) {
                    start.insert(i);
                }
            }
            if start.is_empty() {
                continue; // nothing to start from on this storey: cannot tell
            }
            let mut seen: HashSet<usize> = start.clone();
            let mut queue: VecDeque<usize> = start.into_iter().collect();
            while let Some(i) = queue.pop_front() {
                for l in &links {
                    let next = match *l {
                        (Some(a), Some(b)) if a == i => Some(b),
                        (Some(a), Some(b)) if b == i => Some(a),
                        _ => None,
                    };
                    if let Some(n) = next {
                        if seen.insert(n) {
                            queue.push_back(n);
                        }
                    }
                }
            }
            for i in (0..found.len()).filter(|i| !seen.contains(i)) {
                let mut ids = vec![space_at(i)];
                if ids[0].is_none() {
                    ids = found[i].walls.iter().map(|w| g(*w)).collect();
                }
                f.add(
                    "space_unreachable",
                    ids,
                    format!("a room of {:.1} m² cannot be reached through doors", found[i].area),
                    Some([label_of(i)[0], label_of(i)[1], z]),
                    "add a door, or a boundary without a wall if the rooms are open to each other",
                );
            }
        }
    }
}

fn spaces_without_slab(f: &mut Findings, m: &Model, schema: &Schema, storey: Option<&str>) {
    let spaces: Vec<EntityId> = m
        .ids_of_type("IFCSPACE")
        .iter()
        .copied()
        .filter(|s| {
            storey.is_none_or(|w| {
                super::ifc_spaces::storey_of(m, schema, *s).is_some_and(|st| guid(m, schema, st).as_deref() == Some(w) || name_of(m, schema, st).as_deref() == Some(w))
            })
        })
        .collect();
    if spaces.is_empty() {
        return;
    }
    // 1.3.5 (Б5): a raft written as IfcFooting (as Sikkatu does now) carries a floor as an IfcSlab BASESLAB does
    let mut slab_ids = ids_of(m, schema, "IfcSlab");
    slab_ids.extend(ids_of(m, schema, "IfcFooting"));
    if slab_ids.is_empty() {
        return; // a model of the networks alone (its building is in another file): nothing to judge by
    }
    let slabs = bodies(m, &slab_ids, false);
    for b in bodies(m, &spaces, true) {
        // a point inside the room, the farthest from its sides (the middle of the box of an L-shaped room can be
        // outside it)
        let c = inner_point(&b.tris, b.lo[2]).unwrap_or_else(|| {
            let c = b.centre();
            [c[0], c[1]]
        });
        let floor = b.lo[2];
        let under = slabs.iter().any(|s| c[0] >= s.lo[0] && c[0] <= s.hi[0] && c[1] >= s.lo[1] && c[1] <= s.hi[1] && s.hi[2] <= floor + 0.05 && s.hi[2] >= floor - 0.6);
        if !under {
            f.add(
                "space_no_slab",
                vec![guid(m, schema, b.id)],
                format!("the room {} has no slab under it", name_of(m, schema, b.id).unwrap_or_default()),
                Some([c[0], c[1], floor]),
                "add a slab under the room",
            );
        }
    }
}

/// A point of the floor of a room farthest from its sides: the floor is the triangles of the body at its bottom, its
/// sides the edges of those triangles that no other one shares; the best of a grid over the floor and the middles of
/// the triangles.
fn inner_point(tris: &[[[f64; 3]; 3]], z: f64) -> Option<[f64; 2]> {
    let floor: Vec<[[f64; 2]; 3]> = tris.iter().filter(|t| t.iter().all(|p| (p[2] - z).abs() < 1e-3)).map(|t| [[t[0][0], t[0][1]], [t[1][0], t[1][1]], [t[2][0], t[2][1]]]).collect();
    if floor.is_empty() {
        return None;
    }
    let key = |p: [f64; 2]| ((p[0] * 1e4).round() as i64, (p[1] * 1e4).round() as i64);
    let mut count: std::collections::HashMap<((i64, i64), (i64, i64)), (usize, [f64; 2], [f64; 2])> = std::collections::HashMap::new();
    for t in &floor {
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            let (ka, kb) = (key(a), key(b));
            let k = if ka <= kb { (ka, kb) } else { (kb, ka) };
            count.entry(k).or_insert((0, a, b)).0 += 1;
        }
    }
    let sides: Vec<([f64; 2], [f64; 2])> = count.values().filter(|v| v.0 == 1).map(|v| (v.1, v.2)).collect();
    let inside = |p: [f64; 2]| {
        floor.iter().any(|t| {
            let s = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            let (d0, d1, d2) = (s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0]));
            (d0 >= -1e-9 && d1 >= -1e-9 && d2 >= -1e-9) || (d0 <= 1e-9 && d1 <= 1e-9 && d2 <= 1e-9)
        })
    };
    let dist = |p: [f64; 2]| sides.iter().map(|(a, b)| super::ifc_walls::to_segment(p, *a, *b).0).fold(f64::INFINITY, f64::min);
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for t in &floor {
        for p in t {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
    }
    const N: usize = 24;
    let mut candidates: Vec<[f64; 2]> = floor.iter().map(|t| [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0]).collect();
    for i in 0..=N {
        for j in 0..=N {
            candidates.push([lo[0] + (hi[0] - lo[0]) * i as f64 / N as f64, lo[1] + (hi[1] - lo[1]) * j as f64 / N as f64]);
        }
    }
    candidates.into_iter().filter(|p| inside(*p)).map(|p| (dist(p), p)).max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

/// The codes of this module, run by `op_model_check`.
pub(super) fn run(
    f: &mut Findings,
    m: &Model,
    schema: &Schema,
    v: &J,
    want: &dyn Fn(&str) -> bool,
    on_storey: &dyn Fn(EntityId) -> bool,
    storey: Option<&str>,
) -> Result<(), ApiErr> {
    let approach = match v.get("door_approach") {
        None | Some(J::Null) => 0.9,
        Some(x) => x.as_f64().filter(|a| a.is_finite() && *a > 0.0 && *a <= 3.0).ok_or_else(|| {
            ApiErr::from(Refusal::bad("param_out_of_range", "\"door_approach\" is metres in front of a door, above 0 and up to 3").param("door_approach"))
        })?,
    };
    let wheelchair = v.get("wheelchair").and_then(|x| x.as_bool()).unwrap_or(false);
    if want("penetration_edge") || want("penetration_spacing") {
        openings_for_runs(f, m, schema, on_storey, want);
    }
    if want("wall_layers_mismatch") {
        wall_layers(f, m, schema, on_storey);
    }
    if want("space_no_slab") {
        spaces_without_slab(f, m, schema, storey);
    }
    if want("no_entrance") || want("space_unreachable") || want("door_blocked") {
        rooms_and_doors(f, m, schema, want, storey, approach, wheelchair);
    }
    Ok(())
}
