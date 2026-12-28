// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C14.6: `quick_report {guid}` — the numbers of one element at a touch ("Сведения"): a wall (length,
//! thickness, height, area of a side without and with its openings, volume, layers, openings), a room (area,
//! perimeter, height, volume, walls), a slab (area, perimeter, thickness, volume), a segment of a run (its length and
//! size, and the run it belongs to: how many elements, how long by class, its systems). Lengths in metres, areas in
//! m², volumes in m³.
//!
//! Areas and volumes are those of the faces of the body, so a wall under a roof, a pitched roof and a room in an attic
//! are measured as they stand. The volume is the one of the body with its openings cut out (`volume_gross`: without);
//! `not_cut` says that the library could not cut them. An open mesh has no volume.
use std::collections::HashMap;

use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_edit::{cross, dot, guid, is_a, unit, V3};
use super::ifc_mep::{attr, name_of, op_trace, port_info, ports_of, prop_real, systems_of};
use super::ifc_penetration::{bodies, prop_text, ray_triangle, Body, AUTO_SET};
use super::ifc_shape::sub;
use super::ifc_takeoff::Reader;
use super::ifc_walls::{axis_of, layers, walls_of, WALL_SET};
use super::*;

pub(super) fn r3(x: f64) -> f64 {
    // the sum of nothing is -0.0, and nobody wants to read that
    (x * 1000.0).round() / 1000.0 + 0.0
}

type Tri = [[f64; 3]; 3];

/// The volume of a closed mesh (m³), below zero when its faces are turned inside out; `None` when it is not closed
/// enough to tell.
fn mesh_volume(tris: &[Tri]) -> Option<f64> {
    if tris.len() < 4 {
        return None;
    }
    let v: f64 = tris.iter().map(|[a, b, c]| dot(*a, cross(*b, *c))).sum::<f64>() / 6.0;
    (v.is_finite() && v.abs() > 1e-9).then_some(v)
}

/// One triangle of a body: its normal out of the body, its area, its corners.
struct Face {
    n: V3,
    area: f64,
    tri: Tri,
}

/// The surface of a body and what it holds.
struct Shape {
    faces: Vec<Face>,
    volume: Option<f64>,
}

impl Shape {
    fn of(tris: &[Tri]) -> Self {
        let volume = mesh_volume(tris);
        let out = if volume.is_some_and(|v| v < 0.0) { -1.0 } else { 1.0 };
        let faces = tris
            .iter()
            .filter_map(|t| {
                let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let twice = dot(c, c).sqrt();
                (twice > 1e-12).then(|| Face { n: c.map(|x| x * out / twice), area: twice / 2.0, tri: *t })
            })
            .collect();
        Shape { faces, volume: volume.map(f64::abs) }
    }

    /// The body with its openings cut out; `None` when the library cannot cut one of them.
    fn net(m: &Model, id: EntityId) -> Option<Self> {
        let net = ifc::geometry::compile::compile_product_mesh_net(m, id, ifc::geometry::compile::Tolerance::MILLIMETRE).ok()??;
        let at = |i: u32| net.mesh.positions.get(i as usize).map(|p| [p.x, p.y, p.z]);
        let tris: Vec<Tri> = net.mesh.indices.chunks_exact(3).filter_map(|c| Some([at(c[0])?, at(c[1])?, at(c[2])?])).collect();
        (!tris.is_empty()).then(|| Shape::of(&tris))
    }

    fn area(&self, wanted: impl Fn(&Face) -> bool) -> f64 {
        self.faces.iter().filter(|f| wanted(f)).map(|f| f.area).sum()
    }

    /// The direction out of the largest upright face: across a wall.
    fn across(&self) -> Option<V3> {
        let mut by_direction: HashMap<[i64; 2], (V3, f64)> = HashMap::new();
        for f in self.faces.iter().filter(|f| f.n[2].abs() < 0.2) {
            let e = by_direction.entry([(f.n[0] * 50.0).round() as i64, (f.n[1] * 50.0).round() as i64]).or_insert(([0.0; 3], 0.0));
            e.0 = std::array::from_fn(|k| e.0[k] + f.n[k] * f.area);
            e.1 += f.area;
        }
        unit(by_direction.into_values().max_by(|a, b| a.1.total_cmp(&b.1))?.0)
    }

    /// The upper side of a plate, level or pitched: the faces that look up and have the lower side of the plate close
    /// under them. The narrow face along the edge of a pitched roof looks up too, but under it is the length of the roof.
    fn upper_side(&self) -> Vec<&Face> {
        let level = |f: &Face| f.n[2] > 0.999;
        let under = |f: &Face| {
            let from: V3 = std::array::from_fn(|k| (f.tri[0][k] + f.tri[1][k] + f.tri[2][k]) / 3.0);
            let down = f.n.map(|x| -x);
            self.faces.iter().filter(|g| dot(g.n, f.n) < 0.0).filter_map(|g| ray_triangle(from, down, &g.tri)).filter(|t| *t > 1e-6).min_by(f64::total_cmp)
        };
        let up: Vec<(&Face, Option<f64>)> = self
            .faces
            .iter()
            .filter(|f| f.n[2] > 0.02)
            .map(|f| (f, if level(f) || self.faces.len() > MANY_FACES { None } else { under(f) }))
            .collect();
        let thickness = up.iter().max_by(|a, b| a.0.area.total_cmp(&b.0.area)).and_then(|(_, t)| *t);
        up.into_iter().filter(|(_, t)| t.zip(thickness).is_none_or(|(t, whole)| t < 1.5 * whole)).map(|(f, _)| f).collect()
    }
}

/// Past this many faces a plate is not probed face by face.
const MANY_FACES: usize = 5000;

/// The length of the edges that only one of the faces has: the outline of a surface.
fn outline(faces: &[&Face]) -> f64 {
    let key = |p: &V3| p.map(|x| (x * 1000.0).round() as i64);
    let mut edges: HashMap<([i64; 3], [i64; 3]), (usize, f64)> = HashMap::new();
    for t in faces.iter().map(|f| &f.tri) {
        for i in 0..3 {
            let (p, q) = (t[i], t[(i + 1) % 3]);
            let (a, b) = (key(&p), key(&q));
            if a == b {
                continue;
            }
            let d = sub(p, q);
            edges.entry(if a < b { (a, b) } else { (b, a) }).or_insert((0, dot(d, d).sqrt())).0 += 1;
        }
    }
    edges.values().filter(|(n, _)| *n == 1).map(|(_, l)| l).sum()
}

/// The area of a side of a wall without and with its openings, from its length, thickness and height and its body.
///
/// A wall with a level top is its length by its height, less what is cut out of its face. Any other one, under a roof or
/// curved, has two sides of different areas: the one in the middle of the wall counts, the volume by the thickness.
fn side_areas([len, t, h]: [f64; 3], gross: Option<&Shape>, net: Option<&Shape>) -> Option<(f64, f64)> {
    let whole = gross?;
    let volume = whole.volume.filter(|_| t > 1e-6)?;
    let middle = volume / t;
    let across = whole.across()?;
    let side = |s: &Shape, out: f64| s.area(|f| dot(f.n, across) * out > 0.999);
    let out = if side(whole, 1.0) >= side(whole, -1.0) { 1.0 } else { -1.0 };
    let top: f64 = whole.faces.iter().filter(|f| f.n[2] > 0.0).map(|f| f.area * f.n[2]).sum();
    if (top * h - volume).abs() < 0.005 * volume && side(whole, out) > 0.9 * middle {
        let cut = net.map_or(0.0, |n| side(whole, out) - side(n, out));
        Some((len * h, (len * h - cut).max(0.0)))
    } else {
        Some((middle, net.map_or(Some(middle), |n| n.volume.map(|v| v / t))?))
    }
}

/// The length, the thickness and the height of the walls of other programs, read off their boxes.
pub(super) type WallSizes = HashMap<EntityId, [f64; 3]>;

pub(super) fn wall_sizes(m: &Model, schema: &Schema) -> WallSizes {
    walls_of(m, schema, None, false).into_iter().map(|w| (w.id, [w.len(), w.t, w.z1 - w.z0])).collect()
}

pub(super) fn op_quick_report(m: &Model, schema: &Schema, id: EntityId) -> Result<J, ApiErr> {
    Ok(report(m, schema, id, None)?.0)
}

/// A bar, a mesh or a bundle of bars: what it is made of, what it weighs and what concrete it lies in.
fn steel_card(r: &Reader, id: EntityId, mut out: J) -> J {
    let bars = r.rebar(id);
    out["kind"] = json!("rebar");
    out["count"] = json!(bars.bars.iter().map(|b| b.count).sum::<usize>());
    out["steel"] = json!(bars.steel);
    let fine = |x: f64| (x * 1e4).round() / 1e4;
    if let [only] = &bars.bars[..] {
        out["diameter"] = json!(fine(only.diameter));
    }
    if let Some(l) = bars.each {
        out["bar_length"] = json!(r3(l));
    }
    if !bars.bars.is_empty() {
        out["length"] = json!(r3(bars.bars.iter().map(|b| b.length).sum()));
        out["mass"] = json!(r3(bars.bars.iter().map(|b| b.mass()).sum()));
    }
    if bars.bars.len() > 1 {
        out["bars"] = bars.bars.iter().map(|b| json!({"count": b.count, "diameter": fine(b.diameter), "length": r3(b.length)})).collect();
    }
    if let Some((along, across)) = bars.steps {
        out["step"] = json!(r3(along));
        out["step_across"] = json!(r3(across));
    }
    if bars.differs {
        out["differs"] = json!(true);
    }
    out["host"] = r.host(id).map_or(J::Null, |h| json!({"guid": guid(r.m, r.schema, h), "name": name_of(r.m, r.schema, h), "kind": r.kind(h)}));
    out
}

/// The numbers of one element and its body. A table asks for many: it hands over the sizes of the walls, read once, and
/// does without the run that a segment belongs to.
pub(super) fn report(m: &Model, schema: &Schema, id: EntityId, table: Option<&WallSizes>) -> Result<(J, Option<Body>), ApiErr> {
    let class = m.get(id).and_then(|e| schema.entity(&e.type_name).map(|d| d.name.clone())).unwrap_or_default();
    // the table knows the storeys itself
    let read = if table.is_none() { Reader::new(m, schema, false).ok() } else { None };
    let mut out = json!({
        "guid": guid(m, schema, id),
        "class": class,
        "name": name_of(m, schema, id),
        "storey": read.as_ref().and_then(|r| r.storey(id)).and_then(|s| name_of(m, schema, s)),
    });
    if let Some(r) = read.filter(|_| is_a(m, schema, id, "IfcReinforcingElement")) {
        return Ok((steel_card(&r, id, out), None));
    }
    let body = bodies(m, &[id], true).into_iter().next();
    let openings = ifc::openings_of(m, schema, id).unwrap_or_default();
    let gross = body.as_ref().map(|b| Shape::of(&b.tris));
    let net = if openings.is_empty() { None } else { Shape::net(m, id) };
    let whole = gross.as_ref().and_then(|s| s.volume);
    let volume = net.as_ref().map_or(whole, |s| s.volume);
    if is_a(m, schema, id, "IfcWall") {
        out["kind"] = json!("wall");
        let k = ifc::geometry::units::resolve(m).map(|u| u.length_to_metres).unwrap_or(1.0);
        let (len, t, h) = match (axis_of(m, schema, id), prop_real(m, schema, id, WALL_SET, "Thickness")) {
            (Some((a, b)), Some(t)) => (
                ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt(),
                t * k,
                prop_real(m, schema, id, WALL_SET, "Height").map(|h| h * k).unwrap_or_else(|| body.as_ref().map_or(0.0, |b| b.hi[2] - b.lo[2])),
            ),
            _ => {
                let size = table.map_or_else(|| wall_sizes(m, schema).get(&id).copied(), |all| all.get(&id).copied());
                match size {
                    Some([len, t, h]) => (len, t, h),
                    None => return Err(err("not_supported_for_format", "this wall has no body to measure")),
                }
            }
        };
        let (area_gross, mut area_net) = side_areas([len, t, h], gross.as_ref(), net.as_ref()).unwrap_or((len * h, len * h));
        if net.is_none() {
            // not cut by the library: less the two largest extents of the box of every opening
            for o in bodies(m, &openings, false) {
                let mut e = [o.extent(0), o.extent(1), o.extent(2)];
                e.sort_by(|a, b| b.total_cmp(a));
                area_net = (area_net - e[0] * e[1]).max(0.0);
            }
        }
        out["length"] = json!(r3(len));
        out["thickness"] = json!(r3(t));
        out["height"] = json!(r3(h));
        out["area_gross"] = json!(r3(area_gross));
        out["area_net"] = json!(r3(area_net));
        out["openings"] = json!(openings.len());
        if let Some(j) = prop_text(m, schema, id, WALL_SET, "Justify") {
            out["justify"] = json!(j);
        }
        if let Some(l) = layers(m, schema, id) {
            out["layers"] = J::Array(l.iter().map(|x| json!({"material": x.material, "thickness": (x.thickness * 1e5).round() / 1e5, "ventilated": x.ventilated})).collect());
            let sum: f64 = l.iter().map(|x| x.thickness).sum();
            out["layers_thickness"] = json!(r3(sum));
        }
        if table.is_none() {
            let front = super::ifc_layers::told(m, schema, id);
            if !front.is_empty() {
                out["in_front"] = J::Array(front);
            }
        }
    } else if is_a(m, schema, id, "IfcSpace") {
        out["kind"] = json!("space");
        out["long_name"] = json!(attr(m, schema, id, "LongName").and_then(|v| v.as_text()));
        if let (Some(b), Some(s)) = (&body, &gross) {
            // the floor: the ceiling of a room in an attic is not over all of it
            let floor: Vec<&Face> = match s.volume {
                Some(_) => s.faces.iter().filter(|f| f.n[2] < -0.5).collect(),
                None => s.faces.iter().filter(|f| f.tri.iter().all(|p| (p[2] - b.lo[2]).abs() < 0.01)).collect(),
            };
            out["area"] = json!(r3(floor.iter().map(|f| f.area * f.n[2].abs()).sum()));
            out["perimeter"] = json!(r3(outline(&floor)));
            out["height"] = json!(r3(b.hi[2] - b.lo[2]));
        }
        if let Some(from) = prop_text(m, schema, id, AUTO_SET, "From") {
            out["walls"] = json!(from.split_whitespace().collect::<Vec<_>>());
            out["derived"] = json!(prop_text(m, schema, id, AUTO_SET, "Source"));
        }
    } else if is_a(m, schema, id, "IfcSlab") || is_a(m, schema, id, "IfcRoof") && body.is_some() {
        out["kind"] = json!("slab");
        if let Some(b) = &body {
            let of = |s: &Shape| s.upper_side().iter().map(|f| f.area).sum::<f64>();
            let whole_area = gross.as_ref().map_or(0.0, of);
            out["area"] = json!(r3(net.as_ref().map_or(whole_area, of)));
            if net.is_some() {
                out["area_gross"] = json!(r3(whole_area));
            }
            if let Some(s) = net.as_ref().or(gross.as_ref()) {
                let plan: f64 = s.upper_side().iter().map(|f| f.area * f.n[2]).sum();
                if plan < 0.999 * of(s) {
                    out["area_plan"] = json!(r3(plan));
                }
            }
            out["perimeter"] = json!(r3(gross.as_ref().map_or(0.0, |s| outline(&s.upper_side()))));
            out["thickness"] = json!(r3(match whole {
                Some(v) if whole_area > 1e-6 => v / whole_area,
                _ => b.extent(b.thin_axis()),
            }));
        }
    } else if is_a(m, schema, id, "IfcCovering") && body.is_some() {
        // a floor or a ceiling is measured from above, a cladding is its volume by its thickness
        out["kind"] = json!("covering");
        if let (Some(b), Some(s)) = (&body, net.as_ref().or(gross.as_ref())) {
            let t = b.extent(b.thin_axis());
            let area = if b.axis(b.thin_axis())[2].abs() > 0.5 { s.upper_side().iter().map(|f| f.area).sum() } else { s.volume.filter(|_| t > 1e-6).map_or(0.0, |v| v / t) };
            out["area"] = json!(r3(area));
            out["thickness"] = json!(r3(t));
        }
    } else if class.ends_with("Segment") || class.ends_with("Fitting") {
        out["kind"] = json!("run");
        let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
        let ports: Vec<_> = ports_of(m, schema, id).into_iter().map(|p| port_info(m, schema, &units, p)).collect();
        if class.ends_with("Segment") && ports.len() == 2 {
            let (a, b) = (ports[0].at, ports[1].at);
            out["length"] = json!(r3(((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()));
        }
        if let Some(d) = ports.iter().find_map(|p| p.diameter) {
            out["diameter"] = json!(r3(d));
        }
        out["systems"] = json!(systems_of(m, schema, id).into_iter().filter_map(|s| name_of(m, schema, s).or_else(|| guid(m, schema, s))).collect::<Vec<_>>());
        if table.is_none() {
            let run = op_trace(m, schema, id, 5000)?;
            let total: f64 = run["length_by_class"].as_object().map(|o| o.values().filter_map(|v| v.as_f64()).sum()).unwrap_or(0.0);
            out["run"] = json!({
                "elements": run["total"],
                "length": r3(total),
                "length_by_class": run["length_by_class"],
                "open_ends": run["open_ports"].as_array().map_or(0, |a| a.len()),
                "truncated": run["truncated"],
            });
        }
    } else {
        out["kind"] = json!("other");
        if let Some(b) = &body {
            out["size"] = json!([r3(b.hi[0] - b.lo[0]), r3(b.hi[1] - b.lo[1]), r3(b.hi[2] - b.lo[2])]);
        }
    }
    if let Some(v) = volume {
        if out.get("volume").is_none() {
            out["volume"] = json!(r3(v));
        }
    }
    if !openings.is_empty() {
        if let Some(v) = whole.filter(|_| net.is_some()) {
            out["volume_gross"] = json!(r3(v));
        }
        out["not_cut"] = json!(net.is_none() && gross.is_some());
    }
    Ok((out, body))
}
