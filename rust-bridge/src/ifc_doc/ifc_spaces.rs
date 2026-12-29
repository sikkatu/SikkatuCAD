// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C14.4: rooms from the walls of a storey.
//!
//! The middle lines of the walls (and of the boundaries without a wall, `add_boundary`) make a plane graph: lines
//! are cut where they cross and where an end meets another line (an end within `JOIN_TOL` of a line or an end
//! counts as on it). Its faces are walked by the smallest turn; the outer face goes. A face minus the bodies of the
//! walls is the outline of a room, with holes for walls standing inside it. The polygons are whole millimetres in
//! `i_overlay` 9.2.1, as in SIKKATU.
//!
//! - read `spaces_detect {storey}`: the rooms with area, perimeter, height (the top of the floor slab to the bottom of
//!   the slab above it, or to the top of the walls), volume, the walls round them and the point for the label (the
//!   point inside farthest from the edges, found to 1 cm);
//! - action `add_spaces {storey, adopt?, lang?}`: `IfcSpace` for each, its body the outline extruded up; derived
//!   (`SKT_Auto.Source = spaces`, `From` = the walls). `Name` is its number, `LongName` "Room N" in the language.
//!   After an edit of the walls of the storey they are made again in the same step (`follow`): a room keeps its
//!   GlobalId and names when the new outline overlaps the old one by 90 % or more (intersection over union), or when
//!   most of each lies in the other; two that became one give the new one the GlobalId of the larger and are named in
//!   `merged`. Spaces of another program are left alone: `add_spaces` answers `spaces_exist`; `adopt: true` makes a
//!   space whose outline matches a found room (90 %) derived, keeping its GlobalId and names.
use std::collections::{HashMap, HashSet};

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use i_overlay::i_float::int::point::IntPoint;
use ifc::{AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{extrude, named, placement, r, run_batch, site, Site};
use super::ifc_edit::{bad, cascade_remove, find_guid, guid, is_a, relations_of, Touched, IV};
use super::ifc_mep::{attr, attr_ref, name_of, write_props};
use super::ifc_penetration::{bodies, prop_text, AUTO_SET};
use super::ifc_walls::{to_segment, walls_of, Wall, JOIN_TOL};
use super::*;
use crate::refusal::Refusal;

type P2 = [f64; 2];
type IP = IntPoint<i64>;

fn mm(x: f64) -> i64 {
    (x * 1000.0).round() as i64
}

fn ip(p: P2) -> IP {
    IntPoint::new(mm(p[0]), mm(p[1]))
}

pub(super) fn m_of(p: &IP) -> P2 {
    [p.x as f64 / 1000.0, p.y as f64 / 1000.0]
}

/// Twice the signed area of a contour (mm²).
fn area2(c: &[IP]) -> i128 {
    let n = c.len();
    (0..n).map(|i| {
        let (a, b) = (c[i], c[(i + 1) % n]);
        a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128
    }).sum()
}

fn perimeter(c: &[IP]) -> f64 {
    let n = c.len();
    (0..n).map(|i| {
        let (a, b) = (m_of(&c[i]), m_of(&c[(i + 1) % n]));
        ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
    }).sum()
}

/// A room found on a storey: outer contour (counter-clockwise) and holes, in mm.
#[derive(Clone, Debug)]
pub(super) struct Room {
    pub outer: Vec<IP>,
    pub holes: Vec<Vec<IP>>,
    pub walls: Vec<EntityId>,
    pub area: f64,
    pub perimeter: f64,
    pub label: P2,
}

impl Room {
    fn shape(&self) -> Vec<Vec<IP>> {
        let mut s = vec![self.outer.clone()];
        s.extend(self.holes.iter().cloned());
        s
    }
}

/// Area (m²) of the overlap of two shapes.
fn overlap_area(a: &[Vec<IP>], b: &[Vec<IP>]) -> f64 {
    let res = a.to_vec().overlay(&b.to_vec(), OverlayRule::Intersect, FillRule::NonZero);
    res.iter().map(|shape| shape.iter().map(|c| area2(c) as f64 / 2.0).sum::<f64>()).sum::<f64>() / 1e6
}

fn shape_area(s: &[Vec<IP>]) -> f64 {
    s.iter().map(|c| area2(c) as f64 / 2.0).sum::<f64>().abs() / 1e6
}

// ------------------------------------------------------------------------------------------- the graph

/// The faces of the plane graph of the middle lines, each with the walls along it.
fn faces(walls: &[Wall]) -> Vec<(Vec<P2>, Vec<usize>)> {
    graph(walls).0
}

/// The walls along the outer contour of the plane graph: the outer walls of the storey.
pub(super) fn outer_walls(walls: &[Wall]) -> HashSet<EntityId> {
    graph(walls).1.into_iter().map(|i| walls[i].id).collect()
}

/// The inner faces of the plane graph with their walls, and the walls of the outer face.
fn graph(walls: &[Wall]) -> (Vec<(Vec<P2>, Vec<usize>)>, HashSet<usize>) {
    // How near an end must be to a line to stand on it. The line of a wall of another program is the middle of the
    // long side of its box, and its box usually stops at the face of the wall it meets: half a thickness short.
    let reach = |line: usize, end: usize| if walls[line].ours && walls[end].ours { JOIN_TOL } else { JOIN_TOL + walls[line].t / 2.0 };
    // 1. the points on each line: its ends (moved onto a near end), ends of others on it, crossings
    let mut ends: Vec<[P2; 2]> = walls.iter().map(|w| [w.a, w.b]).collect();
    for i in 0..ends.len() {
        for e in 0..2 {
            let p = ends[i][e];
            for j in 0..walls.len() {
                if j == i {
                    continue;
                }
                for f in 0..2 {
                    let q = ends[j][f];
                    let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
                    if d < JOIN_TOL && d > 0.0 && (j < i || (j == i && f < e)) {
                        ends[i][e] = q;
                    }
                }
            }
        }
    }
    let mut cuts: Vec<Vec<(f64, P2)>> = ends.iter().map(|e| vec![(0.0, e[0]), (1.0, e[1])]).collect();
    for i in 0..walls.len() {
        let (a, b) = (ends[i][0], ends[i][1]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        if l2 < 1e-12 {
            continue;
        }
        for j in 0..walls.len() {
            if j == i {
                continue;
            }
            // an end of another line on this one
            for e in 0..2 {
                let p = ends[j][e];
                let (dist, t) = to_segment(p, a, b);
                if dist < reach(i, j) && t > 1e-6 && t < 1.0 - 1e-6 {
                    let q = [a[0] + d[0] * t, a[1] + d[1] * t];
                    cuts[i].push((t, q));
                    ends[j][e] = q;
                }
            }
            // a crossing
            let (c, e2) = (ends[j][0], ends[j][1]);
            let s = [e2[0] - c[0], e2[1] - c[1]];
            let den = d[0] * s[1] - d[1] * s[0];
            if den.abs() < 1e-12 {
                continue;
            }
            let qp = [c[0] - a[0], c[1] - a[1]];
            let t = (qp[0] * s[1] - qp[1] * s[0]) / den;
            let u = (qp[0] * d[1] - qp[1] * d[0]) / den;
            if t > 1e-6 && t < 1.0 - 1e-6 && u > 1e-6 && u < 1.0 - 1e-6 {
                cuts[i].push((t, [a[0] + d[0] * t, a[1] + d[1] * t]));
            }
        }
    }
    // the ends moved onto lines above: the first and last points follow
    for i in 0..walls.len() {
        cuts[i][0].1 = ends[i][0];
        cuts[i][1].1 = ends[i][1];
    }
    // 2. nodes (to the millimetre) and edges
    let mut node_of: HashMap<(i64, i64), usize> = HashMap::new();
    let mut nodes: Vec<P2> = Vec::new();
    let mut node = |p: P2, nodes: &mut Vec<P2>| -> usize {
        let key = (mm(p[0]), mm(p[1]));
        *node_of.entry(key).or_insert_with(|| {
            nodes.push([key.0 as f64 / 1000.0, key.1 as f64 / 1000.0]);
            nodes.len() - 1
        })
    };
    let mut edges: Vec<(usize, usize, usize)> = Vec::new(); // (from, to, wall)
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for (i, list) in cuts.iter_mut().enumerate() {
        list.sort_by(|x, y| x.0.total_cmp(&y.0));
        let ids: Vec<usize> = list.iter().map(|(_, p)| node(*p, &mut nodes)).collect();
        for k in 1..ids.len() {
            let (u, v) = (ids[k - 1], ids[k]);
            if u == v || !seen.insert((u.min(v), u.max(v))) {
                continue;
            }
            edges.push((u, v, i));
        }
    }
    // 3. the outgoing half-edges of each node by angle
    let mut out: Vec<Vec<(f64, usize)>> = vec![Vec::new(); nodes.len()]; // (angle, half-edge)
    let half = |e: usize, rev: bool| e * 2 + rev as usize;
    let ends_of = |h: usize| -> (usize, usize) {
        let (u, v, _) = edges[h / 2];
        if h.is_multiple_of(2) { (u, v) } else { (v, u) }
    };
    for e in 0..edges.len() {
        for rev in [false, true] {
            let h = half(e, rev);
            let (u, v) = ends_of(h);
            let ang = (nodes[v][1] - nodes[u][1]).atan2(nodes[v][0] - nodes[u][0]);
            out[u].push((ang, h));
        }
    }
    for l in out.iter_mut() {
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    // 4. walk: from u->v take at v the outgoing edge just clockwise of v->u (the smallest turn to the left of the face)
    let mut used = vec![false; edges.len() * 2];
    let mut result = Vec::new();
    let mut outer: HashSet<usize> = HashSet::new();
    for start in 0..edges.len() * 2 {
        if used[start] {
            continue;
        }
        let mut pts = Vec::new();
        let mut walls_on = Vec::new();
        let mut h = start;
        let mut guard = 0;
        loop {
            used[h] = true;
            let (u, v) = ends_of(h);
            pts.push(nodes[u]);
            walls_on.push(edges[h / 2].2);
            let back = h ^ 1;
            let list = &out[v];
            let pos = list.iter().position(|x| x.1 == back).unwrap_or(0);
            let next = list[(pos + list.len() - 1) % list.len()].1;
            h = next;
            guard += 1;
            if h == start || guard > 100_000 {
                break;
            }
        }
        // a face with the interior on its left is counter-clockwise: positive area
        let a2: f64 = (0..pts.len()).map(|i| {
            let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
            p[0] * q[1] - q[0] * p[1]
        }).sum();
        if a2 > 1e-6 {
            walls_on.sort();
            walls_on.dedup();
            result.push((pts, walls_on));
        } else if a2 < -1e-6 {
            outer.extend(walls_on);
        }
    }
    (result, outer)
}

/// The plan footprint of a wall: a rectangle round its middle line, long by half its thickness at ends that meet
/// another wall (so corners are covered), as at a free end the body stops there.
fn footprint(w: &Wall, all: &[Wall]) -> Option<Vec<IP>> {
    if w.virt || w.t <= 0.0 || w.len() < 1e-6 {
        return None;
    }
    let d = w.dir();
    let n = [-d[1], d[0]];
    let h = w.t / 2.0;
    let joined = |p: P2| all.iter().any(|o| o.id != w.id && !o.virt && to_segment(p, o.a, o.b).0 < JOIN_TOL);
    let ea = if joined(w.a) { h } else { 0.0 };
    let eb = if joined(w.b) { h } else { 0.0 };
    let a = [w.a[0] - d[0] * ea, w.a[1] - d[1] * ea];
    let b = [w.b[0] + d[0] * eb, w.b[1] + d[1] * eb];
    Some(vec![
        ip([a[0] - n[0] * h, a[1] - n[1] * h]),
        ip([b[0] - n[0] * h, b[1] - n[1] * h]),
        ip([b[0] + n[0] * h, b[1] + n[1] * h]),
        ip([a[0] + n[0] * h, a[1] + n[1] * h]),
    ])
}

fn inside(p: P2, c: &[IP]) -> bool {
    let mut odd = false;
    let n = c.len();
    for i in 0..n {
        let (a, b) = (m_of(&c[i]), m_of(&c[(i + n - 1) % n]));
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

fn edge_distance(p: P2, shape: &[Vec<IP>]) -> f64 {
    let mut best = f64::INFINITY;
    for c in shape {
        let n = c.len();
        for i in 0..n {
            best = best.min(to_segment(p, m_of(&c[i]), m_of(&c[(i + 1) % n])).0);
        }
    }
    best
}

/// The point inside the shape farthest from its edges: a grid, then finer grids round the best, to 1 cm.
fn pole(shape: &[Vec<IP>]) -> P2 {
    let outer = &shape[0];
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in outer {
        let q = m_of(p);
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let inside_shape = |p: P2| inside(p, outer) && shape[1..].iter().all(|h| !inside(p, h));
    let mut best = ([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], -1.0);
    let mut cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 16.0).max(0.01);
    let (mut c0, mut c1) = (lo, hi);
    while cell >= 0.01 {
        let mut x = c0[0];
        while x <= c1[0] + 1e-9 {
            let mut y = c0[1];
            while y <= c1[1] + 1e-9 {
                let p = [x, y];
                if inside_shape(p) {
                    let d = edge_distance(p, shape);
                    if d > best.1 {
                        best = (p, d);
                    }
                }
                y += cell;
            }
            x += cell;
        }
        c0 = [best.0[0] - cell, best.0[1] - cell];
        c1 = [best.0[0] + cell, best.0[1] + cell];
        cell /= 4.0;
    }
    [(best.0[0] * 100.0).round() / 100.0, (best.0[1] * 100.0).round() / 100.0]
}

/// The rooms of a storey.
pub(super) fn detect(m: &Model, schema: &Schema, storey: EntityId) -> Vec<Room> {
    enclosed(&walls_of(m, schema, Some(storey), true)).into_iter().map(|x| x.1).collect()
}

/// A room between walls that are only lines with a thickness, in metres: walls that were found in a drawing.
pub(crate) struct Between {
    /// Along the middle lines of its walls.
    pub axes: Vec<P2>,
    /// Between their faces.
    pub clear: Vec<P2>,
    pub area: f64,
    pub label: P2,
}

pub(crate) fn between(lines: &[(P2, P2, f64)]) -> Vec<Between> {
    let walls: Vec<Wall> = lines
        .iter()
        .enumerate()
        .map(|(i, (a, b, t))| Wall { id: EntityId(i as u64), a: *a, b: *b, t: *t, z0: 0.0, z1: 3.0, ours: false, virt: false, storey: None })
        .collect();
    let of = |(face, r): (Vec<P2>, Room)| Between {
        axes: face,
        clear: r.outer.iter().map(m_of).collect(),
        area: r.area,
        label: r.label,
    };
    enclosed(&walls).into_iter().map(of).collect()
}

/// The rooms that these walls enclose, each with the face of the middle lines that it lies in.
fn enclosed(walls: &[Wall]) -> Vec<(Vec<P2>, Room)> {
    if walls.is_empty() {
        return Vec::new();
    }
    let clip: Vec<Vec<IP>> = walls.iter().filter_map(|w| footprint(w, walls)).collect();
    let mut rooms: Vec<(Vec<P2>, Room)> = Vec::new();
    let bbox = |c: &[IP]| c.iter().fold((i64::MAX, i64::MAX, i64::MIN, i64::MIN), |b, p| (b.0.min(p.x), b.1.min(p.y), b.2.max(p.x), b.3.max(p.y)));
    let clip_boxes: Vec<(i64, i64, i64, i64)> = clip.iter().map(|c| bbox(c)).collect();
    for (face, on) in faces(walls) {
        let subj: Vec<Vec<IP>> = vec![face.iter().map(|p| ip(*p)).collect()];
        // only the footprints that reach the face
        let fb = bbox(&subj[0]);
        let near: Vec<Vec<IP>> = clip.iter().zip(&clip_boxes).filter(|(_, b)| b.0 <= fb.2 && b.2 >= fb.0 && b.1 <= fb.3 && b.3 >= fb.1).map(|(c, _)| c.clone()).collect();
        let res = if near.is_empty() { vec![subj.clone()] } else { subj.overlay(&near, OverlayRule::Difference, FillRule::NonZero) };
        for shape in res {
            if shape.is_empty() || shape_area(&shape) < 0.05 {
                continue;
            }
            let mut outer = shape[0].clone();
            if area2(&outer) < 0 {
                outer.reverse();
            }
            let holes: Vec<Vec<IP>> = shape[1..].to_vec();
            let area = (area2(&outer) as f64 / 2.0 - holes.iter().map(|h| (area2(h) as f64 / 2.0).abs()).sum::<f64>()) / 1e6;
            let per = perimeter(&outer) + holes.iter().map(|h| perimeter(h)).sum::<f64>();
            let mut walls_round: Vec<EntityId> = on.iter().map(|i| walls[*i].id).collect();
            walls_round.sort();
            walls_round.dedup();
            let mut s = vec![outer.clone()];
            s.extend(holes.iter().cloned());
            let label = pole(&s);
            rooms.push((face.clone(), Room { outer, holes, walls: walls_round, area, perimeter: per, label }));
        }
    }
    // the same order every time: by the label point
    rooms.sort_by(|a, b| a.1.label[1].total_cmp(&b.1.label[1]).then(a.1.label[0].total_cmp(&b.1.label[0])));
    rooms
}

/// The floor and the ceiling over a point of a storey: the top of a slab at the floor, the bottom of the slab above,
/// else the top of the walls. `None` when no height can be told.
fn heights(m: &Model, schema: &Schema, storey: EntityId, room: &Room, floor: f64) -> Option<(f64, f64, &'static str)> {
    let slabs = super::ifc_penetration::ids_of(m, schema, "IfcSlab");
    let p = room.label;
    let mut floor_top = floor;
    let mut ceiling: Option<f64> = None;
    for b in bodies(m, &slabs, false) {
        if p[0] < b.lo[0] || p[0] > b.hi[0] || p[1] < b.lo[1] || p[1] > b.hi[1] {
            continue;
        }
        if b.hi[2] <= floor + 0.3 && b.hi[2] >= floor - 0.6 {
            floor_top = floor_top.max(b.hi[2]);
        } else if b.lo[2] > floor + 0.5 {
            ceiling = Some(ceiling.map_or(b.lo[2], |c: f64| c.min(b.lo[2])));
        }
    }
    if let Some(c) = ceiling {
        return Some((floor_top, c, "slab"));
    }
    let walls = walls_of(m, schema, Some(storey), false);
    let mut tops: Vec<f64> = walls.iter().filter(|w| room.walls.contains(&w.id) && w.z1 > floor_top + 0.1).map(|w| w.z1).collect();
    tops.sort_by(|a, b| a.total_cmp(b));
    tops.get(tops.len() / 2).map(|z| (floor_top, *z, "walls"))
}

fn storey_floor(m: &Model, storey: EntityId) -> f64 {
    ifc::geometry::units::resolve(m)
        .ok()
        .and_then(|u| ifc::product_world_transform(m, &u, storey).ok())
        .map(|w| w.origin[2])
        .unwrap_or(0.0)
}

fn room_json(m: &Model, schema: &Schema, storey: EntityId, r: &Room) -> J {
    let floor = storey_floor(m, storey);
    let pts = |c: &[IP]| c.iter().map(|p| json!(m_of(p))).collect::<Vec<_>>();
    let mut v = json!({
        "outline": pts(&r.outer),
        "holes": r.holes.iter().map(|h| pts(h)).collect::<Vec<_>>(),
        "area": (r.area * 1e4).round() / 1e4,
        "perimeter": (r.perimeter * 1e3).round() / 1e3,
        "walls": r.walls.iter().filter_map(|w| guid(m, schema, *w)).collect::<Vec<_>>(),
        "label_at": r.label,
    });
    match heights(m, schema, storey, r, floor) {
        Some((f, c, from)) => {
            let h = c - f;
            v["height"] = json!((h * 1e3).round() / 1e3);
            v["height_from"] = json!(from);
            v["volume"] = json!((r.area * h * 1e3).round() / 1e3);
        }
        None => v["height"] = json!({"reason": "no slab above and no wall round the room to take the height from"}),
    }
    v
}

/// The storey of a request: its GlobalId, or its name.
fn storey_param(m: &Model, schema: &'static Schema, v: &J) -> Result<EntityId, ApiErr> {
    if let Some(text) = v.get("storey").and_then(|x| x.as_str()) {
        if find_guid(m, text).is_err() {
            let named: Vec<EntityId> = m.ids_of_type("IFCBUILDINGSTOREY").iter().copied().filter(|s| name_of(m, schema, *s).as_deref() == Some(text)).collect();
            return match named.as_slice() {
                [one] => Ok(*one),
                [] => Err(Refusal::bad("not_found", format!("\"storey\": no storey with the GlobalId or name {text}")).param("storey").into()),
                _ => Err(Refusal::bad("param_bad_value", format!("\"storey\": {} storeys are named {text}: give its GlobalId", named.len())).param("storey").into()),
            };
        }
    }
    let s = site(m, schema, v, "storey", false)?;
    if !is_a(m, schema, s.container, "IfcBuildingStorey") {
        return Err(bad("\"storey\": rooms are found on a storey (its GlobalId or name)"));
    }
    Ok(s.container)
}

/// `spaces_detect {storey}`.
pub(super) fn op_detect(m: &Model, schema: &'static Schema, v: &J) -> Result<J, ApiErr> {
    let storey = storey_param(m, schema, v)?;
    let rooms = detect(m, schema, storey);
    let existing = spaces_on(m, schema, storey);
    Ok(json!({
        "storey": guid(m, schema, storey),
        "rooms": rooms.iter().map(|r| room_json(m, schema, storey, r)).collect::<Vec<_>>(),
        "total": rooms.len(),
        "spaces": existing.len(),
        "derived": existing.iter().filter(|s| s.derived).count(),
    }))
}

/// `rooms {storey?}`: the rooms of the model as a person who walks through it meets them: every `IfcSpace` with its outline and
/// from where to where it reaches, and on a storey without any the rooms that its walls enclose, which have no name.
pub(super) fn op_rooms(m: &Model, schema: &'static Schema, v: &J) -> Result<J, ApiErr> {
    let only = if v.get("storey").is_some_and(|s| !s.is_null()) { Some(storey_param(m, schema, v)?) } else { None };
    let mut storeys: Vec<(f64, EntityId)> = m.ids_of_type("IFCBUILDINGSTOREY").iter().map(|s| (storey_floor(m, *s), *s)).collect();
    storeys.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1 .0.cmp(&b.1 .0)));
    let pts = |c: &[IP]| c.iter().map(|p| json!(m_of(p))).collect::<Vec<_>>();
    let round = |x: f64| (x * 1e3).round() / 1e3;
    let mut rooms = Vec::new();
    for (i, (floor, storey)) in storeys.iter().enumerate().filter(|(_, s)| only.is_none_or(|o| o == s.1)) {
        let mut put = |known: J, shape: &[Vec<IP>], area: f64, lo: f64, hi: f64| {
            let Some((outer, holes)) = shape.split_first() else { return };
            let mut r = json!({
                "storey": guid(m, schema, *storey), "storey_name": name_of(m, schema, *storey), "area": round(area), "floor": round(lo), "top": round(hi),
                "label_at": pole(shape), "outline": pts(outer), "holes": holes.iter().map(|h| pts(h)).collect::<Vec<_>>(),
            });
            for (k, x) in known.as_object().into_iter().flatten().filter(|(_, x)| !x.is_null()) {
                r[k.as_str()] = x.clone();
            }
            rooms.push(r);
        };
        let spaces = spaces_on(m, schema, *storey);
        for s in &spaces {
            let Some(b) = bodies(m, &[s.id], true).into_iter().next() else { continue };
            put(json!({"guid": guid(m, schema, s.id), "name": s.name, "long_name": s.long}), &s.shape, s.area, b.lo[2], b.hi[2]);
        }
        if spaces.is_empty() {
            // up to the next floor, or as high as a room is
            let top = storeys[i + 1..].iter().map(|x| x.0).find(|z| *z > floor + 1.0).unwrap_or(floor + 3.0);
            for r in detect(m, schema, *storey) {
                put(json!({}), &r.shape(), r.area, *floor, top);
            }
        }
    }
    Ok(json!({"total": rooms.len(), "rooms": rooms}))
}

// ------------------------------------------------------------------------------------------- spaces in the model

pub(super) struct Existing {
    pub(super) id: EntityId,
    derived: bool,
    pub shape: Vec<Vec<IP>>,
    pub area: f64,
    pub name: Option<String>,
    pub long: Option<String>,
}

/// The storey of a space: its parent by aggregation, or the element it is contained in.
pub(super) fn storey_of(m: &Model, schema: &Schema, id: EntityId) -> Option<EntityId> {
    parent(m, schema, id).or_else(|| super::ifc_penetration::container_of(m, schema, id))
}

/// The parent of a spatial element by aggregation.
fn parent(m: &Model, schema: &Schema, id: EntityId) -> Option<EntityId> {
    relations_of(m, schema, id, "IfcRelAggregates", "RelatedObjects").unwrap_or_default().into_iter().find_map(|r| attr_ref(m, schema, r, "RelatingObject"))
}

/// The plan outline of a space: its swept profile when it has one, else the union of its triangles seen from above.
pub(super) fn space_shape(m: &Model, id: EntityId) -> Vec<Vec<IP>> {
    let Some(b) = bodies(m, &[id], true).into_iter().next() else { return Vec::new() };
    let tris: Vec<Vec<IP>> = b
        .tris
        .iter()
        .filter_map(|t| {
            let c: Vec<IP> = t.iter().map(|p| ip([p[0], p[1]])).collect();
            (area2(&c).abs() > 0).then(|| if area2(&c) < 0 { c.into_iter().rev().collect() } else { c })
        })
        .collect();
    if tris.is_empty() {
        return Vec::new();
    }
    let res = tris.overlay(&Vec::<Vec<IP>>::new(), OverlayRule::Union, FillRule::NonZero);
    res.into_iter().max_by(|a, b| shape_area(a).total_cmp(&shape_area(b))).unwrap_or_default()
}

pub(super) fn spaces_on(m: &Model, schema: &Schema, storey: EntityId) -> Vec<Existing> {
    m.ids_of_type("IFCSPACE")
        .iter()
        .filter(|s| parent(m, schema, **s) == Some(storey) || super::ifc_penetration::container_of(m, schema, **s) == Some(storey))
        .map(|s| {
            let shape = space_shape(m, *s);
            Existing {
                id: *s,
                derived: prop_text(m, schema, *s, AUTO_SET, "Source").as_deref() == Some("spaces"),
                area: shape_area(&shape),
                shape,
                name: name_of(m, schema, *s),
                long: attr(m, schema, *s, "LongName").and_then(|v| v.as_text().map(str::to_string)),
            }
        })
        .collect()
}

fn room_word(lang: &str) -> &'static str {
    match lang {
        "ru" => "Помещение",
        "zh" => "房间",
        // С31: the Spanish of Mexico
        "es" => "Espacio",
        "th" => "ห้อง",
        _ => "Room",
    }
}

/// A closed polyline profile (outer, with inner curves for holes) in the frame of the site.
fn profile_of(ops: &mut Vec<AuthorOp>, s: &Site, room: &Room, origin: P2) -> usize {
    let curve = |ops: &mut Vec<AuthorOp>, c: &[IP]| -> usize {
        let mut refs = Vec::new();
        for p in c.iter().chain(std::iter::once(&c[0])) {
            let q = m_of(p);
            refs.push(r(super::ifc_author::point2(ops, s.len(q[0] - origin[0]), s.len(q[1] - origin[1]))));
        }
        ops.push(AuthorOp::Create { type_name: "IfcPolyline".into(), attributes: named(&[("Points", IV::List(refs))]) });
        ops.len() - 1
    };
    let outer = curve(ops, &room.outer);
    if room.holes.is_empty() {
        ops.push(AuthorOp::Create { type_name: "IfcArbitraryClosedProfileDef".into(), attributes: named(&[("ProfileType", IV::Enum("AREA".into())), ("OuterCurve", r(outer))]) });
    } else {
        let inner: Vec<IV> = room.holes.iter().map(|h| r(curve(ops, h))).collect();
        ops.push(AuthorOp::Create {
            type_name: "IfcArbitraryProfileDefWithVoids".into(),
            attributes: named(&[("ProfileType", IV::Enum("AREA".into())), ("OuterCurve", r(outer)), ("InnerCurves", IV::List(inner))]),
        });
    }
    ops.len() - 1
}

/// A new derived space for a room.
fn create(m: &mut Model, schema: &'static Schema, storey: EntityId, room: &Room, number: usize, lang: &str, keep: Option<(String, Option<String>, Option<String>)>, t: &mut Touched) -> Result<EntityId, ApiErr> {
    let sg = guid(m, schema, storey).unwrap_or_default();
    let s = site(m, schema, &json!({"storey": sg}), "storey", false)?;
    let floor = s.container_z;
    let height = heights(m, schema, storey, room, floor).map(|(f, c, _)| (f, c - f)).unwrap_or((floor, 3.0));
    let origin = m_of(&room.outer[0]);
    let mut ops = Vec::new();
    let pl = placement(&mut ops, &s, [origin[0], origin[1], height.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], s.placement)?;
    let name = keep.as_ref().and_then(|k| k.1.clone()).unwrap_or_else(|| number.to_string());
    let long = keep.as_ref().and_then(|k| k.2.clone()).unwrap_or_else(|| format!("{} {}", room_word(lang), number));
    let mut attrs = named(&[("Name", IV::Text(name.as_str().into())), ("LongName", IV::Text(long.as_str().into()))]);
    if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        attrs.push(("CompositionType".into(), IV::Enum("ELEMENT".into())));
        attrs.push(("InteriorOrExteriorSpace".into(), IV::Enum("INTERNAL".into())));
    } else {
        attrs.push(("PredefinedType".into(), IV::Enum("INTERNAL".into())));
    }
    // a space is a part of its storey (IfcRelAggregates), not an element contained in it
    ops.push(AuthorOp::Spatial {
        type_name: "IfcSpace".into(),
        parent: storey,
        attributes: attrs,
        placement: Some(ifc::authoring_handle(pl)),
        owner_history: s.owner,
    });
    let prod = ops.len() - 1;
    let prof = profile_of(&mut ops, &s, room, origin);
    let solid = extrude(&mut ops, prof, s.len(height.1.max(0.1)));
    super::ifc_author::body(&mut ops, &s, solid, prod);
    let made = run_batch(m, schema, &ops, prod)?;
    let id = made.product;
    if let Some((g, _, _)) = keep {
        // the room it continues: the same GlobalId
        let slot = ifc::attribute_slot(schema, "IfcSpace", "GlobalId").map_err(|e| bad(e.to_string()))?.index;
        m.set_attribute(id, slot, IV::Text(g.as_str().into()));
    }
    let from: Vec<String> = room.walls.iter().filter_map(|w| guid(m, schema, *w)).collect();
    write_props(
        m,
        schema,
        vec![
            (id, AUTO_SET.to_string(), "Source".to_string(), json!("spaces"), Some("IFCLABEL")),
            (id, AUTO_SET.to_string(), "From".to_string(), json!(from.join(" ")), Some("IFCTEXT")),
        ],
        t,
    )?;
    super::ifc_standard::put_quantities(m, schema, id)?;
    Ok(id)
}

/// Rooms of a storey into spaces: matched ones keep their GlobalId and names, merged ones are named.
fn update(m: &mut Model, schema: &'static Schema, storey: EntityId, adopt: bool, lang: Option<&str>, t: &mut Touched) -> Result<J, ApiErr> {
    let rooms = detect(m, schema, storey);
    // the walls of SikkatuCAD on the outer contour are external (`Pset_WallCommon.IsExternal`), the others not
    let walls = walls_of(m, schema, Some(storey), true);
    let outer = outer_walls(&walls);
    for w in walls.iter().filter(|w| w.ours && !w.virt) {
        let external = outer.contains(&w.id);
        if super::ifc_penetration::attr_bool_prop(m, schema, w.id, "Pset_WallCommon", "IsExternal") != Some(external) {
            super::ifc_standard::put_known(m, schema, w.id, &[("Pset_WallCommon", "IsExternal", json!(external))])?;
        }
    }
    let existing = spaces_on(m, schema, storey);
    let lang = lang.map(str::to_string).unwrap_or_else(|| {
        let longs: Vec<&str> = existing.iter().filter_map(|e| e.long.as_deref()).collect();
        if longs.iter().any(|l| l.starts_with("Помещение")) {
            "ru".into()
        } else if longs.iter().any(|l| l.starts_with("房间")) {
            "zh".into()
        } else if longs.iter().any(|l| l.starts_with("ห้อง")) {
            "th".into()
        } else {
            "en".into()
        }
    });
    let candidates: Vec<&Existing> = existing.iter().filter(|e| e.derived || adopt).collect();
    // overlaps of every room with every candidate
    let mut inter: Vec<Vec<f64>> = vec![vec![0.0; candidates.len()]; rooms.len()];
    for (i, r) in rooms.iter().enumerate() {
        for (j, e) in candidates.iter().enumerate() {
            if !e.shape.is_empty() {
                inter[i][j] = overlap_area(&r.shape(), &e.shape);
            }
        }
    }
    let mut taken: HashSet<usize> = HashSet::new();
    let mut keep_for: Vec<Option<usize>> = vec![None; rooms.len()];
    let mut merged: Vec<J> = Vec::new();
    // 1. two or more old rooms now in one (a wall gone): the larger lends its GlobalId and names
    for i in 0..rooms.len() {
        let inside: Vec<usize> = (0..candidates.len())
            .filter(|j| !taken.contains(j) && candidates[*j].derived && inter[i][*j] >= 0.5 * candidates[*j].area)
            .collect();
        if inside.len() < 2 {
            continue;
        }
        if let Some(&big) = inside.iter().max_by(|a, b| candidates[**a].area.total_cmp(&candidates[**b].area)) {
            keep_for[i] = Some(big);
            for j in &inside {
                taken.insert(*j);
            }
            merged.push(json!({
                "into": guid(m, schema, candidates[big].id),
                "names": inside.iter().map(|j| candidates[*j].long.clone().or_else(|| candidates[*j].name.clone())).collect::<Vec<_>>(),
            }));
        }
    }
    // 2. the same room: 90 % intersection over union, or (for derived ones) most of each in the other — a wall moved,
    // or a room split by a new wall keeps its id in the larger part
    for (i, r) in rooms.iter().enumerate() {
        if keep_for[i].is_some() {
            continue;
        }
        let best = (0..candidates.len()).filter(|j| !taken.contains(j)).max_by(|a, b| inter[i][*a].total_cmp(&inter[i][*b]));
        if let Some(j) = best {
            let e = candidates[j];
            let x = inter[i][j];
            let iou = x / (r.area + e.area - x).max(1e-9);
            let mutual = x >= 0.5 * r.area && x >= 0.5 * e.area;
            if iou >= 0.9 || (mutual && e.derived) {
                keep_for[i] = Some(j);
                taken.insert(j);
            }
        }
    }
    // numbers in use
    let mut used: HashSet<usize> = existing.iter().filter_map(|e| e.name.as_deref().and_then(|n| n.parse().ok())).collect();
    let mut next_number = || {
        let mut n = 1;
        while used.contains(&n) {
            n += 1;
        }
        used.insert(n);
        n
    };
    // 3. the old derived spaces go (the kept ones come back with their GlobalId), adopted ones too
    let mut keep_data: HashMap<usize, (String, Option<String>, Option<String>)> = HashMap::new();
    for j in 0..candidates.len() {
        let e = candidates[j];
        let kept = keep_for.contains(&Some(j));
        if kept {
            keep_data.insert(j, (guid(m, schema, e.id).unwrap_or_default(), e.name.clone(), e.long.clone()));
        }
        if e.derived || kept {
            let mut gone = Vec::new();
            cascade_remove(m, schema, e.id, &mut gone)?;
            if !kept {
                for g in gone {
                    if !t.deleted.contains(&g) {
                        t.deleted.push(g);
                    }
                }
            }
        } else if taken.contains(&j) {
            // merged into another
        }
    }
    let mut made = Vec::new();
    for (i, room) in rooms.iter().enumerate() {
        let keep = keep_for[i].and_then(|j| keep_data.get(&j).cloned());
        let kept = keep.is_some();
        let number = if kept { 0 } else { next_number() };
        let id = create(m, schema, storey, room, number, &lang, keep, t)?;
        if let Some(g) = guid(m, schema, id) {
            if kept {
                if !t.changed.contains(&g) {
                    t.changed.push(g.clone());
                }
                t.created.retain(|x| x != &g);
            } else if !t.created.contains(&g) {
                t.created.push(g.clone());
            }
            made.push(g);
        }
    }
    Ok(json!({"spaces": made, "merged": merged, "rooms": rooms.len()}))
}

/// The action `add_spaces {storey, adopt?, lang?}`.
pub(super) fn add_spaces(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let storey = storey_param(m, schema, p)?;
    let adopt = p.get("adopt").and_then(|x| x.as_bool()).unwrap_or(false);
    let existing = spaces_on(m, schema, storey);
    let foreign = existing.iter().filter(|e| !e.derived).count();
    if foreign > 0 && !adopt {
        return Err(Refusal::bad(
            "spaces_exist",
            format!("the storey already has {foreign} spaces made elsewhere: they are left alone; adopt: true takes over those that match a found room"),
        )
        .details(json!({"spaces": foreign}))
        .fix(json!({"op": "edit", "action": "add_spaces", "params": {"storey": guid(m, schema, storey), "adopt": true}}))
        .into());
    }
    let out = update(m, schema, storey, adopt, p.get("lang").and_then(|x| x.as_str()), t)?;
    if out["rooms"] == json!(0) {
        return Err(Refusal::bad("no_rooms", "the walls of the storey enclose no room").into());
    }
    t.info.insert("spaces".into(), out["spaces"].clone());
    t.info.insert("merged".into(), out["merged"].clone());
    Ok(())
}

/// After an edit of walls: the derived spaces of their storeys are made again in the same step. Cheap when the edit
/// touched no wall: the spaces are not read then.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, before: Option<&super::ifc_walls::Before>, t: &mut Touched) -> Result<(), ApiErr> {
    // the storeys of the walls (and boundaries) made, changed or deleted
    let mut todo: HashSet<EntityId> = HashSet::new();
    for g in t.created.iter().chain(t.changed.iter()) {
        let Ok(id) = find_guid(m, g) else { continue };
        if is_a(m, schema, id, "IfcWall") || is_a(m, schema, id, "IfcVirtualElement") {
            if let Some(s) = super::ifc_penetration::container_of(m, schema, id) {
                todo.insert(s);
            }
        }
    }
    if let Some(b) = before {
        for g in &t.deleted {
            if let Some(Some(s)) = b.storey_of.get(g) {
                todo.insert(*s);
            }
        }
    }
    if todo.is_empty() {
        return Ok(());
    }
    // only the storeys that have derived spaces
    let with_derived: HashSet<EntityId> = m
        .ids_of_type("IFCSPACE")
        .iter()
        .filter(|s| storey_of(m, schema, **s).is_some_and(|st| todo.contains(&st)))
        .filter(|s| prop_text(m, schema, **s, AUTO_SET, "Source").as_deref() == Some("spaces"))
        .filter_map(|s| storey_of(m, schema, *s))
        .collect();
    todo.retain(|s| with_derived.contains(s));
    let mut merged = Vec::new();
    let mut n = 0;
    let mut list: Vec<EntityId> = todo.into_iter().collect();
    list.sort();
    for storey in list {
        let out = update(m, schema, storey, false, None, t)?;
        n += out["spaces"].as_array().map_or(0, |a| a.len());
        merged.extend(out["merged"].as_array().cloned().unwrap_or_default());
    }
    if n > 0 {
        t.info.insert("spaces_updated".into(), json!(n));
    }
    if !merged.is_empty() {
        t.info.insert("merged".into(), J::Array(merged));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(id: u64, a: P2, b: P2, t: f64) -> Wall {
        Wall { id: EntityId(id as _), a, b, t, z0: 0.0, z1: 3.0, ours: true, virt: false, storey: None }
    }

    #[test]
    fn a_box_of_four_walls_is_one_room_by_its_inner_faces() {
        let walls = vec![w(1, [0.0, 0.0], [6.0, 0.0], 0.2), w(2, [6.0, 0.0], [6.0, 4.0], 0.2), w(3, [6.0, 4.0], [0.0, 4.0], 0.2), w(4, [0.0, 4.0], [0.0, 0.0], 0.2)];
        let f = faces(&walls);
        assert_eq!(f.len(), 1);
        let clip: Vec<Vec<IP>> = walls.iter().filter_map(|x| footprint(x, &walls)).collect();
        let subj: Vec<Vec<IP>> = vec![f[0].0.iter().map(|p| ip(*p)).collect()];
        let res = subj.overlay(&clip, OverlayRule::Difference, FillRule::NonZero);
        assert_eq!(res.len(), 1);
        assert!((shape_area(&res[0]) - 5.8 * 3.8).abs() < 1e-6, "{}", shape_area(&res[0]));
    }

    #[test]
    fn a_partition_makes_two_rooms_and_a_crossing_four() {
        let mut walls = vec![w(1, [0.0, 0.0], [6.0, 0.0], 0.2), w(2, [6.0, 0.0], [6.0, 4.0], 0.2), w(3, [6.0, 4.0], [0.0, 4.0], 0.2), w(4, [0.0, 4.0], [0.0, 0.0], 0.2)];
        walls.push(w(5, [3.0, 0.0], [3.0, 4.0], 0.1));
        assert_eq!(faces(&walls).len(), 2);
        walls.push(w(6, [0.0, 2.0], [6.0, 2.0], 0.1));
        assert_eq!(faces(&walls).len(), 4);
    }

    #[test]
    fn the_label_point_is_deep_inside() {
        let s = vec![vec![ip([0.0, 0.0]), ip([4.0, 0.0]), ip([4.0, 2.0]), ip([0.0, 2.0])]];
        let p = pole(&s);
        assert!((p[1] - 1.0).abs() <= 0.011 && p[0] > 0.9 && p[0] < 3.1, "{p:?}");
    }
}
