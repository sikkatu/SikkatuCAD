// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C16: `model_check {storey?, codes?}`, the check of the model itself (walls, openings, elements), as
//! `mep_check` is the check of its networks. The reply is built like that of `mep_check`: `errors`, `warnings`,
//! `info`, `counts` by code and `findings: [{code, severity, guids, msg, at, hint}]`.
//!
//! Codes of this stage (the codes of rooms, doors and stairs come with walls and rooms, C14, and stairs, C15):
//!
//! | code | severity | what |
//! | --- | --- | --- |
//! | `wall_crossing` | warning | two walls cross each other in their middles, without a cut |
//! | `wall_end_short` | warning | the end of a wall stops 30-250 mm short of the body of another |
//! | `wall_nearly_aligned` | warning | a wall continues another with a kink of 0.5-6 degrees, its far end 20 mm or more off the line |
//! | `opening_overlap` | error | openings of one wall or slab overlap |
//! | `element_overlap` | warning | the boxes of two pieces of furniture or equipment overlap by more than 10 mm |
//! | `duplicate_element` | warning | two elements of one class with the same body at the same place (to 1 mm) |
//! | `storey_empty` | info | a storey contains no element |
//! | `derived_orphan` | info | a derived element names a source the model does not have (decision 9) |
//! | `run_through_host` | warning | a pipe, duct or cable carrier passes a wall or slab without an opening (C17) |
//! | `run_through_structure` | error | a pipe, duct or cable carrier runs into a beam, a column, a footing (`clash` tells more, and checks against a second model) |
//! | `penetration_edge` | warning | an opening for a run is nearer than 300 mm to a door or window opening or to the end of its wall (the rule of SIKKATU; the palette `openings.edge_distance`) |
//! | `penetration_spacing` | warning | two openings for runs in one wall or slab are nearer than twice the larger of them, edge to edge (the same rule) |
//! | `wall_layers_mismatch` | warning | the layers of a wall add up to another thickness than its body (more than 2 mm) |
//! | `space_no_slab` | warning | a room (`IfcSpace`) has no slab under it at its floor (a model without any slab, of the networks alone, is not judged) |
//! | `no_entrance` | warning | the lowest storey with rooms has no door between a room and the outside |
//! | `space_unreachable` | warning | a room of a storey cannot be reached through doors (or boundaries without a wall) from an entrance or a stair |
//! | `door_blocked` | warning | furniture or equipment stands in front of a door: `door_approach` metres deep (0.9 by default), as wide as the door; `wheelchair: true` — 1.5 deep and 1.5 wide on both sides (СП 59: 1.2 on the side the door opens away from, 1.5 on the side it opens to; the side is not told by every program, so both get 1.5) |
//!
//! | `joint`, `opening`, `outside`, `long`, `bend`, `lap`, `reach`, `cover`, `gap`, `far`, `step`, `least`, `thin`, `short`, `position`, `loose` | as `rebar_check` has them | the reinforcement, by the rules of `rebar_check`; the finding has all that it says there. `norm`, `stock` and `environment` are passed on, `rebar: false` leaves it out |
//!
//! Rooms for the three before are the ones `spaces_detect` finds from the walls (whether or not spaces were made).
//!
//! A wall is judged by the box of its body: the long side in plan is its axis, the short one its thickness, so walls
//! of any program are judged alike. Overlaps of elements are judged by their turned boxes.
use std::collections::{HashMap, HashSet};

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{guid, V3};
use super::ifc_mep::{attr_refs, name_of};
use super::ifc_penetration::{self as pen, bodies, container_of, dot, ids_of, len3, Body};
use super::ifc_edit::relations_of;
use super::*;

/// Every code of this stage, with its severity.
pub(super) const CODES: &[(&str, &str)] = &[
    ("wall_crossing", "warning"),
    ("wall_end_short", "warning"),
    ("wall_nearly_aligned", "warning"),
    ("opening_overlap", "error"),
    ("element_overlap", "warning"),
    ("duplicate_element", "warning"),
    ("storey_empty", "info"),
    ("derived_orphan", "info"),
    ("run_through_host", "warning"),
    ("run_through_structure", "error"),
    ("penetration_edge", "warning"),
    ("penetration_spacing", "warning"),
    ("wall_layers_mismatch", "warning"),
    ("space_no_slab", "warning"),
    ("no_entrance", "warning"),
    ("space_unreachable", "warning"),
    ("door_blocked", "warning"),
    ("space_not_closed", "warning"),
    ("stair_headroom", "error"),
    ("stair_arrival_blocked", "error"),
];

/// How bad a finding is; the codes of the reinforcement are those of its own check.
fn severity(code: &str) -> &'static str {
    let bars = super::ifc_bar_check::CODES.iter().map(|c| (c.0, c.1));
    CODES.iter().copied().chain(bars).find(|c| c.0 == code).map_or("info", |c| c.1)
}

fn all_codes() -> Vec<&'static str> {
    CODES.iter().map(|c| c.0).chain(super::ifc_bar_check::CODES.iter().map(|c| c.0)).collect()
}

const MAX_FINDINGS: usize = 500;
/// A wall end this close to another wall is joined to it; from here to `END_GAP_MAX` it stops short.
const END_GAP_MIN: f64 = 0.03;
const END_GAP_MAX: f64 = 0.25;
const KINK_MIN_DEG: f64 = 0.5;
const KINK_MAX_DEG: f64 = 6.0;
const KINK_OFF_LINE: f64 = 0.02;
/// Two ends this close meet (the join tolerance of walls).
const JOIN_TOL: f64 = 0.08;
const OVERLAP_DEPTH: f64 = 0.01;
const SAME_BODY: f64 = 0.001;

pub(super) struct Findings {
    list: Vec<J>,
    counts: HashMap<&'static str, usize>,
}

impl Findings {
    pub(super) fn add(&mut self, code: &'static str, guids: Vec<Option<String>>, msg: String, at: Option<V3>, hint: &str) {
        *self.counts.entry(code).or_default() += 1;
        if self.list.len() >= MAX_FINDINGS {
            return;
        }
        let severity = severity(code);
        let r = |x: f64| (x * 1e4).round() / 1e4;
        let guids: Vec<String> = guids.into_iter().flatten().collect();
        // `message` and `ids`: the same as `msg` and `guids`, by the names of the report of HarnessBIM
        self.list.push(json!({
            "code": code,
            "severity": severity,
            "guids": guids,
            "ids": guids,
            "msg": msg,
            "message": msg,
            "at": at.map(|p| json!([r(p[0]), r(p[1]), r(p[2])])),
            "hint": hint,
        }));
    }
}

/// A wall in plan: its axis (the middle line of the long side of its box), its thickness and its height range.
struct Wall {
    id: EntityId,
    a: [f64; 2],
    b: [f64; 2],
    thick: f64,
    z0: f64,
    z1: f64,
}

impl Wall {
    fn len(&self) -> f64 {
        ((self.b[0] - self.a[0]).powi(2) + (self.b[1] - self.a[1]).powi(2)).sqrt()
    }

    fn dir(&self) -> [f64; 2] {
        let l = self.len().max(1e-12);
        [(self.b[0] - self.a[0]) / l, (self.b[1] - self.a[1]) / l]
    }

    fn overlaps_in_height(&self, o: &Wall) -> bool {
        self.z0.max(o.z0) < self.z1.min(o.z1) - 1e-3
    }
}

fn wall_of(b: &Body) -> Option<Wall> {
    // the two sides of the box that lie in plan: the longer is the axis, the shorter the thickness
    let flat: Vec<usize> = (0..3).filter(|k| b.axis(*k)[2].abs() < 0.5).collect();
    if flat.len() != 2 {
        return None;
    }
    let (ka, kt) = if b.extent(flat[0]) >= b.extent(flat[1]) { (flat[0], flat[1]) } else { (flat[1], flat[0]) };
    let mid = [(b.local_lo[0] + b.local_hi[0]) / 2.0, (b.local_lo[1] + b.local_hi[1]) / 2.0, (b.local_lo[2] + b.local_hi[2]) / 2.0];
    let (mut a, mut e) = (mid, mid);
    a[ka] = b.local_lo[ka];
    e[ka] = b.local_hi[ka];
    let wa = super::ifc_edit::apply_pt(&b.world, a);
    let we = super::ifc_edit::apply_pt(&b.world, e);
    Some(Wall { id: b.id, a: [wa[0], wa[1]], b: [we[0], we[1]], thick: b.extent(kt), z0: b.lo[2], z1: b.hi[2] })
}

/// Where the segments p0-p1 and q0-q1 cross: (s, t) along each, when they do.
fn cross_params(p0: [f64; 2], p1: [f64; 2], q0: [f64; 2], q1: [f64; 2]) -> Option<(f64, f64)> {
    let r = [p1[0] - p0[0], p1[1] - p0[1]];
    let s = [q1[0] - q0[0], q1[1] - q0[1]];
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-12 {
        return None;
    }
    let qp = [q0[0] - p0[0], q0[1] - p0[1]];
    let t = (qp[0] * s[1] - qp[1] * s[0]) / den;
    let u = (qp[0] * r[1] - qp[1] * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// Distance from `p` to the segment a-b, and where along it (0..1) the nearest point is.
fn to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> (f64, f64) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 < 1e-18 { 0.0 } else { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0) };
    let q = [a[0] + t * d[0], a[1] + t * d[1]];
    (((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt(), t)
}

fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn walls(f: &mut Findings, m: &Model, schema: &Schema, list: &[Wall], want: &dyn Fn(&str) -> bool) {
    let g = |id: EntityId| guid(m, schema, id);
    for i in 0..list.len() {
        for j in i + 1..list.len() {
            let (w, o) = (&list[i], &list[j]);
            if !w.overlaps_in_height(o) {
                continue;
            }
            let zmid = (w.z0.max(o.z0) + w.z1.min(o.z1)) / 2.0;
            if want("wall_crossing") {
                if let Some((s, t)) = cross_params(w.a, w.b, o.a, o.b) {
                    // in the middle of both: farther from each end than half the other's thickness
                    let ends_w = (o.thick / 2.0 + 0.01) / w.len().max(1e-9);
                    let ends_o = (w.thick / 2.0 + 0.01) / o.len().max(1e-9);
                    if s > ends_w && s < 1.0 - ends_w && t > ends_o && t < 1.0 - ends_o {
                        let at = [w.a[0] + s * (w.b[0] - w.a[0]), w.a[1] + s * (w.b[1] - w.a[1]), zmid];
                        f.add(
                            "wall_crossing",
                            vec![g(w.id), g(o.id)],
                            "two walls cross each other in their middles".into(),
                            Some(at),
                            "cut one of them at the crossing (split_wall comes with C14) or move it",
                        );
                    }
                }
            }
            if want("wall_nearly_aligned") {
                for (pw, fw) in [(w.a, w.b), (w.b, w.a)] {
                    for (po, fo) in [(o.a, o.b), (o.b, o.a)] {
                        if dist2(pw, po) > JOIN_TOL {
                            continue;
                        }
                        // w goes on from o: the outward directions are nearly opposite
                        let dw = [fw[0] - pw[0], fw[1] - pw[1]];
                        let dop = [po[0] - fo[0], po[1] - fo[1]];
                        let (lw, lo) = ((dw[0].powi(2) + dw[1].powi(2)).sqrt(), (dop[0].powi(2) + dop[1].powi(2)).sqrt());
                        if lw < 1e-9 || lo < 1e-9 {
                            continue;
                        }
                        let c = ((dw[0] * dop[0] + dw[1] * dop[1]) / (lw * lo)).clamp(-1.0, 1.0);
                        let kink = c.acos().to_degrees();
                        // the far end of w off the line of o
                        let off = ((fw[0] - fo[0]) * dop[1] - (fw[1] - fo[1]) * dop[0]).abs() / lo;
                        if (KINK_MIN_DEG..=KINK_MAX_DEG).contains(&kink) && off >= KINK_OFF_LINE {
                            f.add(
                                "wall_nearly_aligned",
                                vec![g(w.id), g(o.id)],
                                format!("a wall goes on from another with a kink of {kink:.1}°, its far end {:.0} mm off the line", off * 1000.0),
                                Some([pw[0], pw[1], zmid]),
                                "draw both on one line, or make the corner a real one",
                            );
                        }
                    }
                }
            }
        }
    }
    if want("wall_end_short") {
        for w in list {
            for (end, other) in [(w.a, w.b), (w.b, w.a)] {
                let mut best: Option<(f64, &Wall)> = None;
                let mut joined = false;
                for o in list.iter().filter(|o| o.id != w.id && o.overlaps_in_height(w)) {
                    let (d, t) = to_segment(end, o.a, o.b);
                    // only an end that points at the other wall's side, not one that continues it
                    let along = (o.thick / 2.0 + 0.01) / o.len().max(1e-9);
                    let gap = d - o.thick / 2.0;
                    if gap < END_GAP_MIN {
                        joined = true;
                        break;
                    }
                    if t <= along || t >= 1.0 - along {
                        continue;
                    }
                    let dw = w.dir();
                    let dd = o.dir();
                    if (dw[0] * dd[0] + dw[1] * dd[1]).abs() > 0.5 {
                        continue; // nearly parallel: not a wall that runs at another
                    }
                    // the end must face the other wall
                    let to = [end[0] - other[0], end[1] - other[1]];
                    let q = [o.a[0] + t * (o.b[0] - o.a[0]) - end[0], o.a[1] + t * (o.b[1] - o.a[1]) - end[1]];
                    if to[0] * q[0] + to[1] * q[1] <= 0.0 {
                        continue;
                    }
                    if gap <= END_GAP_MAX && best.as_ref().is_none_or(|b| gap < b.0) {
                        best = Some((gap, o));
                    }
                }
                if let (false, Some((gap, o))) = (joined, best) {
                    f.add(
                        "wall_end_short",
                        vec![g(w.id), g(o.id)],
                        format!("the end of a wall stops {:.0} mm short of another wall", gap * 1000.0),
                        Some([end[0], end[1], (w.z0 + w.z1) / 2.0]),
                        "lengthen the wall to the other one (a gap of 30 mm or less is a joint)",
                    );
                }
            }
        }
    }
}

/// The depth of the overlap of two turned boxes (only turned about the vertical: the 4 sides in plan and the
/// height are all the separating axes); `None` when they do not overlap.
fn box_overlap(a: &Body, b: &Body) -> Option<f64> {
    let (ca, cb) = (a.corners(), b.corners());
    let mut depth = f64::INFINITY;
    let mut axes: Vec<V3> = (0..3).map(|k| a.axis(k)).collect();
    axes.extend((0..3).map(|k| b.axis(k)));
    for ax in axes {
        if len3(ax) < 1e-9 {
            continue;
        }
        let span = |c: &[V3]| c.iter().map(|p| dot(*p, ax)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), x| (lo.min(x), hi.max(x)));
        let (sa, sb) = (span(&ca), span(&cb));
        let o = sa.1.min(sb.1) - sa.0.max(sb.0);
        if o <= 0.0 {
            return None;
        }
        depth = depth.min(o);
    }
    Some(depth)
}

fn class_of(m: &Model, schema: &Schema, id: EntityId) -> String {
    m.get(id).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone()).unwrap_or_default()
}

/// `model_check {storey?, codes?}`.
/// `doc`: the document of the model, which keeps the bodies; without it the codes that need them all are left out.
pub(super) fn op_model_check(m: &Model, schema: &Schema, v: &J, doc: Option<&IfcDoc>) -> Result<J, ApiErr> {
    let codes: Option<HashSet<String>> = v.get("codes").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect());
    if let Some(cs) = &codes {
        if let Some(bad) = cs.iter().find(|c| !all_codes().contains(&c.as_str())) {
            return Err(crate::refusal::Refusal::bad("param_bad_value", format!("\"codes\": {bad} is not a code of model_check"))
                .param("codes")
                .details(json!({"codes": all_codes()}))
                .into());
        }
    }
    let want = |c: &str| codes.as_ref().is_none_or(|s| s.contains(c));
    let storey = v.get("storey").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let on_storey = |id: EntityId| match &storey {
        None => true,
        Some(s) => container_of(m, schema, id).is_some_and(|c| guid(m, schema, c).as_deref() == Some(s.as_str()) || name_of(m, schema, c).as_deref() == Some(s.as_str())),
    };
    let mut f = Findings { list: Vec::new(), counts: HashMap::new() };
    let g = |id: EntityId| guid(m, schema, id);

    // walls
    if want("wall_crossing") || want("wall_end_short") || want("wall_nearly_aligned") {
        let ids: Vec<EntityId> = ids_of(m, schema, "IfcWall").into_iter().filter(|w| on_storey(*w)).collect();
        let list: Vec<Wall> = bodies(m, &ids, false).iter().filter_map(wall_of).collect();
        walls(&mut f, m, schema, &list, &want);
    }

    // openings of one host
    if want("opening_overlap") {
        let mut hosts = ids_of(m, schema, "IfcWall");
        hosts.extend(ids_of(m, schema, "IfcSlab"));
        for h in hosts.into_iter().filter(|h| on_storey(*h)) {
            let openings = ifc::openings_of(m, schema, h).unwrap_or_default();
            if openings.len() < 2 {
                continue;
            }
            let hb = bodies(m, &[h], false);
            let Some(hb) = hb.first() else { continue };
            // the boxes of the openings in the frame of the host
            let boxes: Vec<(EntityId, V3, V3)> = bodies(m, &openings, false)
                .iter()
                .map(|b| {
                    let mut lo = [f64::INFINITY; 3];
                    let mut hi = [f64::NEG_INFINITY; 3];
                    for c in b.corners() {
                        let l = hb.local(c);
                        for k in 0..3 {
                            lo[k] = lo[k].min(l[k]);
                            hi[k] = hi[k].max(l[k]);
                        }
                    }
                    (b.id, lo, hi)
                })
                .collect();
            for i in 0..boxes.len() {
                for j in i + 1..boxes.len() {
                    let (a, b) = (&boxes[i], &boxes[j]);
                    let o = (0..3).map(|k| a.2[k].min(b.2[k]) - a.1[k].max(b.1[k])).fold(f64::INFINITY, f64::min);
                    if o > 1e-3 {
                        let mid: V3 = std::array::from_fn(|k| (a.1[k].max(b.1[k]) + a.2[k].min(b.2[k])) / 2.0);
                        f.add(
                            "opening_overlap",
                            vec![g(a.0), g(b.0), g(h)],
                            "two openings of one wall or slab overlap".into(),
                            Some(super::ifc_edit::apply_pt(&hb.world, mid)),
                            "slide or resize one of them",
                        );
                    }
                }
            }
        }
    }

    // furniture and equipment
    if want("element_overlap") || want("duplicate_element") {
        let mut items: Vec<EntityId> = Vec::new();
        for c in [
            "IfcFurnishingElement",
            "IfcFlowTerminal",
            "IfcEnergyConversionDevice",
            "IfcFlowMovingDevice",
            "IfcFlowStorageDevice",
            "IfcFlowTreatmentDevice",
        ] {
            if schema.entity(c).is_some() {
                items.extend(ids_of(m, schema, c));
            }
        }
        items.retain(|i| on_storey(*i));
        let bs = bodies(m, &items, false);
        if want("element_overlap") {
            for i in 0..bs.len() {
                for j in i + 1..bs.len() {
                    let (a, b) = (&bs[i], &bs[j]);
                    if (0..3).any(|k| a.hi[k] < b.lo[k] || b.hi[k] < a.lo[k]) {
                        continue;
                    }
                    if same_body(m, a, b) {
                        continue; // that is a duplicate, said below
                    }
                    if let Some(d) = box_overlap(a, b) {
                        if d > OVERLAP_DEPTH {
                            let at: V3 = std::array::from_fn(|k| (a.lo[k].max(b.lo[k]) + a.hi[k].min(b.hi[k])) / 2.0);
                            f.add(
                                "element_overlap",
                                vec![g(a.id), g(b.id)],
                                format!("{} and {} overlap by {:.0} mm", class_of(m, schema, a.id), class_of(m, schema, b.id), d * 1000.0),
                                Some(at),
                                "move one of them",
                            );
                        }
                    }
                }
            }
        }
    }
    if want("duplicate_element") {
        // any element: same class, and every corner of the one has a corner of the other
        let mut all: Vec<EntityId> = ids_of(m, schema, "IfcElement");
        all.retain(|i| on_storey(*i) && class_of(m, schema, *i) != "IfcOpeningElement");
        let bs = bodies(m, &all, false);
        let mut buckets: HashMap<(String, i64, i64, i64), Vec<usize>> = HashMap::new();
        for (i, b) in bs.iter().enumerate() {
            let c = b.centre();
            let key = (class_of(m, schema, b.id), (c[0] * 100.0).round() as i64, (c[1] * 100.0).round() as i64, (c[2] * 100.0).round() as i64);
            buckets.entry(key).or_default().push(i);
        }
        let mut seen: HashSet<EntityId> = HashSet::new();
        for list in buckets.values().filter(|l| l.len() > 1) {
            for x in 0..list.len() {
                for y in x + 1..list.len() {
                    let (a, b) = (&bs[list[x]], &bs[list[y]]);
                    if seen.contains(&b.id) || !same_body(m, a, b) {
                        continue;
                    }
                    seen.insert(b.id);
                    f.add(
                        "duplicate_element",
                        vec![g(a.id), g(b.id)],
                        format!("two {} with the same body at the same place", class_of(m, schema, a.id)),
                        Some(a.centre()),
                        "delete one of them",
                    );
                }
            }
        }
    }

    // a gap in the walls around a room: a free end of a wall that stops short of another by more than a joint
    if want("space_not_closed") {
        let all = super::ifc_walls::walls_of(m, schema, None, true);
        // 1.3.5 (А3): an end that stops at a column is joined (Sikkatu and structural models stop walls at the faces
        // of columns): the boxes of the columns in plan with their heights
        let tol = super::ifc_walls::JOIN_TOL;
        let columns: Vec<([f64; 4], [f64; 2])> = {
            let ids = super::ifc_penetration::ids_of(m, schema, "IfcColumn");
            super::ifc_penetration::bodies(m, &ids, false).into_iter().map(|b| ([b.lo[0], b.lo[1], b.hi[0], b.hi[1]], [b.lo[2], b.hi[2]])).collect()
        };
        let at_column = |w: &super::ifc_walls::Wall, p: [f64; 2]| -> Option<[f64; 4]> {
            columns
                .iter()
                .find(|(r, z)| p[0] >= r[0] - tol && p[0] <= r[2] + tol && p[1] >= r[1] - tol && p[1] <= r[3] + tol && z[0] < w.z1 - 0.01 && z[1] > w.z0 + 0.01)
                .map(|(r, _)| *r)
        };
        for w in all.iter().filter(|w| on_storey(w.id)) {
            for p in [w.a, w.b] {
                let joined = all.iter().any(|o| o.id != w.id && o.storey == w.storey && super::ifc_walls::to_segment(p, o.a, o.b).0 < tol + o.t / 2.0);
                if joined || at_column(w, p).is_some() {
                    continue;
                }
                // or a wall on the same line goes on from the other face of a column between them
                let d = w.dir();
                let through = all.iter().filter(|o| o.id != w.id && o.storey == w.storey && (o.dir()[0] * d[1] - o.dir()[1] * d[0]).abs() < 0.035).any(|o| {
                    [o.a, o.b].iter().any(|q| {
                        let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
                        let gap = ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2)).sqrt();
                        let off = ((q[0] - p[0]) * d[1] - (q[1] - p[1]) * d[0]).abs();
                        gap <= 1.5 && off < tol && at_column(w, mid).is_some()
                    })
                });
                if through {
                    continue;
                }
                let near = all
                    .iter()
                    .filter(|o| o.id != w.id && o.storey == w.storey)
                    .map(|o| (super::ifc_walls::to_segment(p, o.a, o.b).0 - o.t / 2.0, o.id))
                    .filter(|(d, _)| *d > 0.25 && *d <= 1.5)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((d, other)) = near {
                    f.add(
                        "space_not_closed",
                        vec![g(w.id), g(other)],
                        format!("the walls around a room leave a gap of {:.2} m", d),
                        Some([p[0], p[1], w.z0]),
                        "carry the wall on to its neighbour, or put a room boundary across the gap",
                    );
                }
            }
        }
    }

    // stairs: headroom and arrival (C15.3)
    if want("stair_headroom") || want("stair_arrival_blocked") {
        for (code, guids, msg, at) in super::ifc_stairs::findings(m, schema) {
            if !want(&code) {
                continue;
            }
            let hint = if code == "stair_headroom" { "stair_fit with another layout, or an opening in what is over the stair" } else { "free the place in front of the top step, or cut the slab over the flight" };
            let code: &'static str = if code == "stair_headroom" { "stair_headroom" } else { "stair_arrival_blocked" };
            f.add(code, guids.into_iter().map(Some).collect(), msg, Some(at), hint);
        }
    }

    if want("storey_empty") {
        for s in m.ids_of_type("IFCBUILDINGSTOREY") {
            if storey.as_ref().is_some_and(|w| guid(m, schema, *s).as_deref() != Some(w.as_str()) && name_of(m, schema, *s).as_deref() != Some(w.as_str())) {
                continue;
            }
            if contained_count(m, schema, *s) == 0 {
                f.add("storey_empty", vec![g(*s)], format!("the storey {} contains no element", name_of(m, schema, *s).unwrap_or_default()), None, "");
            }
        }
    }

    if want("derived_orphan") {
        for (id, missing) in pen::orphans(m, schema) {
            f.add(
                "derived_orphan",
                vec![g(id)],
                format!("a derived element names {} that the model does not have", missing.join(", ")),
                None,
                "it is not made again any more: delete it, or keep it as it is",
            );
        }
    }

    if want("run_through_host") {
        let filter = pen::Filter { system: None, storey: storey.clone(), segments: None };
        for p in pen::find(m, schema, &filter)?.into_iter().filter(|p| p.opening.is_none()) {
            f.add(
                "run_through_host",
                vec![g(p.seg), g(p.host)],
                format!("a run passes {} without an opening", class_of(m, schema, p.host)),
                Some(p.at),
                "add_penetrations makes the openings",
            );
        }
    }

    if let Some(doc) = doc.filter(|d| want("run_through_structure") && super::ifc_clash::both_in(d)) {
        let all = super::ifc_clash::clash(doc, None, &json!({"kinds": ["structure"], "storey": storey, "limit": MAX_FINDINGS}))?;
        for x in all["findings"].as_array().into_iter().flatten() {
            let at = x["at"].as_array().map(|a| [0, 1, 2].map(|k| a[k].as_f64().unwrap_or(0.0)));
            let hint = all["groups"].as_array().and_then(|g| g.iter().find(|g| g["id"] == x["group"])).and_then(super::ifc_clash::way_out).unwrap_or_else(|| "no free place within a metre of it: lead the run another way".into());
            let guids = x["guids"].as_array().into_iter().flatten().map(|g| g.as_str().map(str::to_string)).collect();
            f.add("run_through_structure", guids, x["msg"].as_str().unwrap_or_default().to_string(), at, &hint);
        }
    }

    super::ifc_check_rooms::run(&mut f, m, schema, v, &want, &on_storey, storey.as_deref())?;

    // the reinforcement; whoever only counts what an edit has changed leaves it out
    let bars = super::ifc_bar_check::CODES.iter().any(|c| want(c.0)) && v.get("rebar").and_then(J::as_bool) != Some(false);
    let steel = match doc.filter(|_| bars && !m.ids_of_type("IFCREINFORCINGBAR").is_empty()) {
        Some(doc) => {
            let mut ask = json!({"storey": storey, "limit": MAX_FINDINGS, "norm": v["norm"], "stock": v["stock"], "steels": v["steels"]});
            if let Some(e) = v.get("environment") {
                ask["environment"] = e.clone();
            }
            if let Some(cs) = &codes {
                ask["codes"] = json!(cs.iter().filter(|c| super::ifc_bar_check::CODES.iter().any(|k| k.0 == c.as_str())).collect::<Vec<_>>());
            }
            let mut r = doc.op_rebar_check(&ask)?;
            for (code, n) in super::ifc_bar_check::CODES.iter().filter_map(|c| Some((c.0, r["counts"][c.0]["findings"].as_u64()?))) {
                f.counts.insert(code, n as usize);
            }
            for x in r["findings"].as_array_mut().into_iter().flatten().take(MAX_FINDINGS.saturating_sub(f.list.len())) {
                x["ids"] = x["guids"].clone();
                f.list.push(x.take());
            }
            json!({"norm": r["norm"], "note": r["note"], "checked": r["checked"], "skipped": r["skipped"]})
        }
        None => J::Null,
    };

    let total = |sev: &str| f.counts.iter().filter(|c| severity(c.0) == sev).map(|c| c.1).sum::<usize>();
    let shown = f.list.len();
    Ok(json!({
        "errors": total("error"),
        "warnings": total("warning"),
        "info": total("info"),
        "counts": f.counts,
        "findings": f.list,
        "findings_shown": shown,
        "rebar": steel,
        "codes": all_codes(),
    }))
}

/// The same box is not the same body: two braces that cross one another have one.
fn same_body(m: &Model, a: &Body, b: &Body) -> bool {
    if !same_box(a, b) {
        return false;
    }
    let both = bodies(m, &[a.id, b.id], true);
    let of = |id: EntityId| both.iter().filter(move |x| x.id == id).flat_map(|x| x.tris.iter().flatten().copied());
    let cell = |p: V3| p.map(|x| (x / SAME_BODY).round() as i64);
    let there: HashSet<[i64; 3]> = of(b.id).map(cell).collect();
    of(a.id).all(|p| {
        let c = cell(p);
        (0..27).any(|i: i64| there.contains(&[c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]))
    })
}

fn same_box(a: &Body, b: &Body) -> bool {
    if a.triangles != b.triangles {
        return false;
    }
    let (ca, mut cb) = (a.corners(), b.corners());
    // the same box whatever the order of the corners
    ca.iter().all(|p| {
        if let Some(i) = cb.iter().position(|q| len3([p[0] - q[0], p[1] - q[1], p[2] - q[2]]) <= SAME_BODY) {
            cb.remove(i);
            true
        } else {
            false
        }
    })
}

/// How many elements a spatial element contains, itself and through what it aggregates (spaces).
fn contained_count(m: &Model, schema: &Schema, s: EntityId) -> usize {
    let mut n = 0;
    let mut todo = vec![s];
    let mut seen = HashSet::new();
    while let Some(x) = todo.pop() {
        if !seen.insert(x) {
            continue;
        }
        for rel in relations_of(m, schema, x, "IfcRelContainedInSpatialStructure", "RelatingStructure").unwrap_or_default() {
            n += attr_refs(m, schema, rel, "RelatedElements").len();
        }
        for rel in relations_of(m, schema, x, "IfcRelAggregates", "RelatingObject").unwrap_or_default() {
            todo.extend(attr_refs(m, schema, rel, "RelatedObjects"));
        }
    }
    n
}
