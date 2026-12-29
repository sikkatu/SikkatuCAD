// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C10: elements of any class, their types, the ports that join them, the systems they belong to and runs of
//! pipes, ducts and cable carriers, made with the library's checked authoring batches (`ifc::apply_authoring`).
//!
//! Actions (lengths in metres, world coordinates, angles in degrees, like `add_wall`):
//!  - `add_element` `{class, predefined_type?, object_type?, name?, storey?, at?, rotation?, elevation?, shape,
//!     ports?, system?, props?}` - any element (`IfcElement` and below, openings excepted); `shape` is one of
//!     `box`, `boxes`, `cylinder`, `extrude`, `mesh`, `segment`, `sweep`, `outline`, `linear`, `stair`, `type`
//!  - `add_type`    `{class, predefined_type?, object_type?, name, shape}` - a type with its geometry, shared by the
//!     elements placed from it (`shape` is `box`, `boxes`, `cylinder`, `extrude` or `mesh`)
//!  - `add_preset`  `{preset, ...}` - an element of the palette (`palette`): its class, geometry, type and ports
//!  - `add_run`     `{path, profile, kind?, class?, fitting_class?, from?, to?, from_element?, to_element?, snap?,
//!     slope?, bend_radius?, system?, preset?, name?, storey?}` - straight segments with a bend at every corner,
//!     ports at every end, each joint connected
//!  - `add_port`    target = element: `{at, dir?, flow?, kind?, system_type?, diameter?, name?}`
//!  - `connect`     target = port: `{to}` (a port of another element); `disconnect` target = port
//!  - `add_system`  `{name, predefined_type?, long_name?}`; `assign_system` / `unassign_system` target = system:
//!     `{elements: [...]}`
//!
//! A port's local Z points out of its element: two connected ports face each other. A run flows along its path:
//! the start port of a segment is a SINK, the end port a SOURCE.
//!
//! The read operations of this stage (`ports`, `trace`, `systems`, `mep_check`) are at the end of the file.
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use ifc::{authoring_handle, AssignTypeOptions, AuthorOp, EntityId, Model, Schema};
use serde_json::{json, Map, Value as J};

use super::ifc_author::{named, placement, r, site, xy, xyz, Site};
use super::ifc_edit::{
    append_list, bad, cascade_remove, find_guid, guid, is_a, leave_list, num, prop_value, relations_of, slot_of,
    Touched, IV, V3,
};
use super::ifc_palette::{self, Item, Kind, PortSpec};
use super::ifc_shape::{
    add, bend_mesh, frustum_mesh, horizontal_across, lay_out, mul, norm, stair_outline, sub, with_slope, Frame, Layout, Ops,
    Section, UP,
};
use super::*;
use crate::refusal::Refusal;

pub(crate) fn is_mep_action(a: &str) -> bool {
    matches!(
        a,
        "add_element"
            | "add_type"
            | "add_preset"
            | "add_run"
            | "add_port"
            | "connect"
            | "disconnect"
            | "add_system"
            | "assign_system"
            | "unassign_system"
    )
}

/// The actions of this stage that name no element.
pub(crate) fn needs_no_target(a: &str) -> bool {
    matches!(a, "add_element" | "add_type" | "add_preset" | "add_run" | "add_system")
}

pub(crate) fn run(
    m: &mut Model,
    schema: &'static Schema,
    action: &str,
    target: Option<EntityId>,
    p: &J,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    // what is cast into concrete needs none of what came with IFC4
    let cast = action == "add_preset" && p.get("preset").and_then(J::as_str).and_then(ifc_palette::item).is_some_and(|i| i.kind == Kind::Embed);
    if !cast {
        ifc4_only(schema)?;
    }
    let need = |what: &str| target.ok_or_else(|| bad(format!("{action} needs \"target\" ({what})")));
    match action {
        "add_element" => add_element(m, schema, p, None, t),
        "add_type" => add_type(m, schema, p, t).map(|_| ()),
        "add_preset" => add_preset(m, schema, p, t),
        "add_run" => {
            let item = match p.get("preset").and_then(|x| x.as_str()) {
                Some(id) => Some(ifc_palette::item(id).filter(|i| i.kind == Kind::Run).ok_or_else(|| {
                    bad(format!(
                        "{id} is not a run of the palette (op palette: the items of kind run)"
                    ))
                })?),
                None => None,
            };
            add_run(m, schema, p, item, t)
        }
        "add_port" => add_port(m, schema, need("the GlobalId of the element")?, p, t),
        "connect" => connect(m, schema, need("the GlobalId of a port")?, p, t),
        "disconnect" => disconnect(m, schema, need("the GlobalId of a port")?, t),
        "add_system" => add_system(m, schema, p, t).map(|_| ()),
        "assign_system" | "unassign_system" => assign(
            m,
            schema,
            need("the GlobalId of a system")?,
            p,
            action == "assign_system",
            t,
        ),
        _ => Err(bad(format!("unknown action: {action}"))),
    }
}

/// Ports, distribution systems and triangulated geometry came with IFC4: an IFC2X3 model is read, not given them.
pub(super) fn ifc4_only(schema: &Schema) -> Result<(), ApiErr> {
    if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        return Err(Refusal::new(
            "not_supported_for_format",
            "format_read_only",
            "this action needs an IFC4 model (ports, systems and the new shapes came with IFC4); the file is IFC2X3",
        )
        .fix(json!({"op": "new_ifc", "name": "Model", "units": "m", "storeys": [{"name": "Level 1", "elevation": 0}]}))
        .into());
    }
    Ok(())
}

/// A run that `lay_out` refuses, with the reason and the numbers of the corner (C18.1).
fn run_refusal(path: &[V3], msg: String) -> ApiErr {
    let corner = msg.strip_prefix("the run turns back on itself at point ").and_then(|j| j.parse::<usize>().ok());
    match corner {
        Some(j) if j >= 1 && j + 1 < path.len() => {
            let (u, w) = (sub(path[j], path[j - 1]), sub(path[j + 1], path[j]));
            let c = (super::ifc_edit::dot(u, w) / (norm(u) * norm(w)).max(1e-12)).clamp(-1.0, 1.0);
            Refusal::bad("run_u_turn", msg)
                .param("path")
                .details(json!({"point": j, "at": path[j], "turn_degrees": (c.acos().to_degrees() * 10.0).round() / 10.0, "max_turn_degrees": 175}))
                .into()
        }
        _ => Refusal::bad("run_points", msg).param("path").into(),
    }
}

/// The angles of the bends of a system (`bend_angles`, degrees) and the turn a joint takes without one
/// (`max_joint_deflection`).
pub(super) fn bend_set(rules: &J) -> (Vec<f64>, f64) {
    let angles: Vec<f64> = rules["bend_angles"].as_array().into_iter().flatten().filter_map(|a| a.as_f64()).filter(|a| *a > 0.0).collect();
    (angles, rules["max_joint_deflection"].as_f64().unwrap_or(0.0).max(0.0))
}

/// The turn at each inner point of a path, degrees.
fn turns(path: &[V3]) -> Vec<(usize, f64)> {
    let mut out = Vec::new();
    for j in 1..path.len().saturating_sub(1) {
        let (u, w) = (sub(path[j], path[j - 1]), sub(path[j + 1], path[j]));
        let (lu, lw) = (norm(u), norm(w));
        if lu < 1e-4 || lw < 1e-4 {
            continue;
        }
        let c = (super::ifc_edit::dot(u, w) / (lu * lw)).clamp(-1.0, 1.0);
        out.push((j, c.acos().to_degrees()));
    }
    out
}

/// C12.11: every turn of `path` is a bend of the system or a joint: a turn up to `max_joint_deflection` is a joint
/// (its point goes, the pieces meet straight), a turn within that much of an angle of `bend_angles` is that bend; any
/// other is refused with the two nearest angles. A system without `bend_angles` takes any turn.
fn bends_of_system(path: &[V3], rules: &J) -> Result<Vec<V3>, ApiErr> {
    let (angles, joint) = bend_set(rules);
    if angles.is_empty() {
        return Ok(path.to_vec());
    }
    let tol = joint.max(0.5);
    let mut out = path.to_vec();
    let mut j = 1;
    while j + 1 < out.len() {
        let Some(&(_, theta)) = turns(&out[j - 1..=j + 1]).first() else {
            j += 1;
            continue;
        };
        if theta >= 175.0 {
            // a turn back: the refusal of the layout says it
            j += 1;
            continue;
        }
        if theta <= joint + 1e-6 {
            out.remove(j);
            continue;
        }
        if angles.iter().any(|a| (theta - a).abs() <= tol + 1e-6) {
            j += 1;
            continue;
        }
        let mut near = angles.clone();
        near.sort_by(|a, b| (a - theta).abs().total_cmp(&(b - theta).abs()));
        near.truncate(2);
        near.sort_by(|a, b| a.total_cmp(b));
        let r1 = |x: f64| (x * 10.0).round() / 10.0;
        return Err(Refusal::bad(
            "bend_angle_not_available",
            format!(
                "the run turns {}° at point {j}; the bends of the system are {}° (a joint takes up to {}°): the nearest are {}°",
                r1(theta),
                angles.iter().map(|a| r1(*a).to_string()).collect::<Vec<_>>().join(", "),
                r1(joint),
                near.iter().map(|a| r1(*a).to_string()).collect::<Vec<_>>().join(" and ")
            ),
        )
        .param("path")
        .details(json!({"point": j, "at": out[j], "turn_degrees": r1(theta), "nearest": near, "bend_angles": angles, "max_joint_deflection": joint}))
        .into());
    }
    Ok(out)
}

/// C12.8 `run_directions {from, dir?, system?, ray: {origin, dir}, min_length?, prev?, px_per_degree?}`: where the
/// next piece of a run goes for a touch. The candidates are straight on, a turn by each bend of the system to the
/// left and the right in the horizontal, up and down (from a port without `dir`: the port's direction, `dir`). For
/// each, the point of its line nearest to the touch ray (not nearer to `from` than `min_length`); the one seen at the
/// smallest angle from the ray wins. `prev` (the index that won before) stays when the winner is better by less than
/// 4 px (`px_per_degree` of the screen) so that the direction does not jump under the finger.
pub(crate) fn op_run_directions(v: &J) -> Result<J, ApiErr> {
    let p3 = |x: &J, what: &str| -> Result<V3, ApiErr> {
        let a = x.as_array().filter(|a| a.len() == 3).ok_or_else(|| bad(format!("\"{what}\" is [x, y, z]")))?;
        let mut o = [0.0; 3];
        for k in 0..3 {
            o[k] = a[k].as_f64().filter(|f| f.is_finite()).ok_or_else(|| bad(format!("\"{what}\" is [x, y, z]")))?;
        }
        Ok(o)
    };
    let from = p3(v.get("from").unwrap_or(&J::Null), "from")?;
    let ray = v.get("ray").ok_or_else(|| ApiErr::from(Refusal::bad("param_missing", "\"ray\" is {origin, dir}").param("ray")))?;
    let ro = p3(&ray["origin"], "ray.origin")?;
    let rd = super::ifc_edit::unit(p3(&ray["dir"], "ray.dir")?).ok_or_else(|| bad("\"ray.dir\" is not zero"))?;
    let dir = match v.get("dir").filter(|x| !x.is_null()) {
        Some(d) => Some(super::ifc_edit::unit(p3(d, "dir")?).ok_or_else(|| bad("\"dir\" is not zero"))?),
        None => None,
    };
    let min_len = num(v, "min_length")?.unwrap_or(0.1).max(0.0);
    let first = v.get("first").and_then(|x| x.as_bool()).unwrap_or(false);
    let rules = v.get("system").and_then(|x| x.as_str()).and_then(|s| super::ifc_palette::system_rules(&s.to_ascii_uppercase()));
    let angles = rules.map(|r| bend_set(r).0).filter(|a| !a.is_empty()).unwrap_or_else(|| vec![45.0, 90.0]);
    // the candidates: (direction, what it is)
    let mut cands: Vec<(V3, String)> = Vec::new();
    let push = |d: V3, label: String, cands: &mut Vec<(V3, String)>| {
        if let Some(d) = super::ifc_edit::unit(d) {
            if !cands.iter().any(|(c, _)| super::ifc_edit::dot(*c, d) > 1.0 - 1e-9) {
                cands.push((d, label));
            }
        }
    };
    match dir {
        Some(d) if first => push(d, "port".into(), &mut cands),
        Some(d) => {
            push(d, "straight".into(), &mut cands);
            let flat = [d[0], d[1], 0.0];
            if norm(flat) > 1e-6 {
                let f = super::ifc_edit::unit(flat).expect("not zero");
                for a in &angles {
                    let r = a.to_radians();
                    for (side, sgn) in [("left", 1.0), ("right", -1.0)] {
                        let (c, sn) = (r.cos(), sgn * r.sin());
                        push([f[0] * c - f[1] * sn, f[0] * sn + f[1] * c, 0.0], format!("{side} {a}"), &mut cands);
                    }
                }
            } else {
                // a riser: out into the horizontal along the axes
                for (k, l) in [([1.0, 0.0, 0.0], "+x"), ([-1.0, 0.0, 0.0], "-x"), ([0.0, 1.0, 0.0], "+y"), ([0.0, -1.0, 0.0], "-y")] {
                    push(k, l.into(), &mut cands);
                }
            }
            if d[2].abs() < 1.0 - 1e-6 {
                push(UP, "up".into(), &mut cands);
                push([0.0, 0.0, -1.0], "down".into(), &mut cands);
            }
        }
        None => {
            for (k, l) in [([1.0, 0.0, 0.0], "+x"), ([-1.0, 0.0, 0.0], "-x"), ([0.0, 1.0, 0.0], "+y"), ([0.0, -1.0, 0.0], "-y"), (UP, "up"), ([0.0, 0.0, -1.0], "down")] {
                push(k, l.into(), &mut cands);
            }
        }
    }
    let mut out = Vec::new();
    for (c, label) in &cands {
        // the nearest points of the line from + t c and the ray ro + s rd
        let w0 = sub(from, ro);
        let (a, b, cc) = (super::ifc_edit::dot(*c, *c), super::ifc_edit::dot(*c, rd), super::ifc_edit::dot(rd, rd));
        let (d, e) = (super::ifc_edit::dot(*c, w0), super::ifc_edit::dot(rd, w0));
        let den = a * cc - b * b;
        let t = if den.abs() < 1e-12 { min_len } else { (b * e - cc * d) / den };
        let t = t.max(min_len);
        let pt = add(from, mul(*c, t));
        let to = sub(pt, ro);
        let ahead = super::ifc_edit::dot(to, rd);
        let angle = if ahead <= 0.0 { 180.0 } else { (ahead / norm(to).max(1e-12)).clamp(-1.0, 1.0).acos().to_degrees() };
        out.push(json!({"dir": c, "label": label, "point": pt, "length": t, "angle_to_ray": angle}));
    }
    let best = (0..out.len()).min_by(|a, b| out[*a]["angle_to_ray"].as_f64().unwrap_or(180.0).total_cmp(&out[*b]["angle_to_ray"].as_f64().unwrap_or(180.0)));
    let mut winner = best;
    if let (Some(b), Some(prev)) = (best, v.get("prev").and_then(|x| x.as_u64()).map(|x| x as usize)) {
        let ppd = num(v, "px_per_degree")?.unwrap_or(10.0).max(1e-6);
        if prev < out.len() && prev != b {
            let gain = (out[prev]["angle_to_ray"].as_f64().unwrap_or(180.0) - out[b]["angle_to_ray"].as_f64().unwrap_or(180.0)) * ppd;
            if gain < 4.0 {
                winner = Some(prev);
            }
        }
    }
    Ok(json!({"candidates": out, "winner": winner, "bend_angles": angles}))
}

// ------------------------------------------------------------------------------------------------ reading the model

fn entity_type(m: &Model, id: EntityId) -> String {
    m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default()
}

/// The value of attribute `name` of `id`, as the release declares it.
pub(super) fn attr<'a>(m: &'a Model, schema: &Schema, id: EntityId, name: &str) -> Option<&'a IV> {
    let e = m.get(id)?;
    let slot = ifc::attribute_slot(schema, &e.type_name, name).ok()?.index;
    e.attributes.get(slot)
}

pub(super) fn attr_enum(m: &Model, schema: &Schema, id: EntityId, name: &str) -> Option<String> {
    match attr(m, schema, id, name)? {
        IV::Enum(s) => Some(s.to_string()),
        _ => None,
    }
}

pub(super) fn attr_ref(m: &Model, schema: &Schema, id: EntityId, name: &str) -> Option<EntityId> {
    attr(m, schema, id, name).and_then(|v| v.as_ref_id())
}

pub(super) fn attr_refs(m: &Model, schema: &Schema, id: EntityId, name: &str) -> Vec<EntityId> {
    attr(m, schema, id, name)
        .and_then(|v| v.as_list())
        .map(|l| l.iter().filter_map(|x| x.as_ref_id()).collect())
        .unwrap_or_default()
}

pub(super) fn name_of(m: &Model, schema: &Schema, id: EntityId) -> Option<String> {
    ifc::root_identity(m, schema, id)
        .and_then(|w| w.name)
        .map(str::to_string)
}

/// The ports of an element: nested in it (IFC4), or tied to it by `IfcRelConnectsPortToElement` (IFC2X3).
pub(super) fn ports_of(m: &Model, schema: &Schema, element: EntityId) -> Vec<EntityId> {
    let mut out = Vec::new();
    if schema.entity("IfcRelNests").is_some() {
        for rel in relations_of(m, schema, element, "IfcRelNests", "RelatingObject").unwrap_or_default() {
            for part in attr_refs(m, schema, rel, "RelatedObjects") {
                if is_a(m, schema, part, "IfcPort") && !out.contains(&part) {
                    out.push(part);
                }
            }
        }
    }
    if schema.entity("IfcRelConnectsPortToElement").is_some() {
        for rel in relations_of(m, schema, element, "IfcRelConnectsPortToElement", "RelatedElement").unwrap_or_default()
        {
            if let Some(port) = attr_ref(m, schema, rel, "RelatingPort") {
                if !out.contains(&port) {
                    out.push(port);
                }
            }
        }
    }
    out
}

/// The element a port belongs to.
pub(super) fn owner_of_port(m: &Model, schema: &Schema, port: EntityId) -> Option<EntityId> {
    if schema.entity("IfcRelNests").is_some() {
        for rel in relations_of(m, schema, port, "IfcRelNests", "RelatedObjects").unwrap_or_default() {
            if let Some(o) = attr_ref(m, schema, rel, "RelatingObject") {
                return Some(o);
            }
        }
    }
    if schema.entity("IfcRelConnectsPortToElement").is_some() {
        for rel in relations_of(m, schema, port, "IfcRelConnectsPortToElement", "RelatingPort").unwrap_or_default() {
            if let Some(o) = attr_ref(m, schema, rel, "RelatedElement") {
                return Some(o);
            }
        }
    }
    None
}

/// The port connected to `port`, with the connection itself.
pub(super) fn mate_of(m: &Model, schema: &Schema, port: EntityId) -> Option<(EntityId, EntityId)> {
    for (mine, other) in [("RelatingPort", "RelatedPort"), ("RelatedPort", "RelatingPort")] {
        for rel in relations_of(m, schema, port, "IfcRelConnectsPorts", mine).unwrap_or_default() {
            if let Some(o) = attr_ref(m, schema, rel, other) {
                return Some((o, rel));
            }
        }
    }
    None
}

/// What decides whether two ports go together: kind, flow, system and nominal diameter.
#[derive(Clone, Copy, Debug)]
pub(super) struct PortKey<'a> {
    pub kind: Option<&'a str>,
    pub flow: Option<&'a str>,
    pub system: Option<&'a str>,
    pub diameter: Option<f64>,
}

impl PortInfo {
    pub(super) fn key(&self) -> PortKey<'_> {
        PortKey {
            kind: self.kind.as_deref(),
            flow: self.flow.as_deref(),
            system: self.system_type.as_deref(),
            diameter: self.diameter,
        }
    }
}

/// How two ports go together (stage C12.10). One judgement for `connect`, the ends of `add_run` and `mep_check`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PortFit {
    /// Same kind and system, the same size within 1 mm.
    Match,
    /// Same kind and system, another size: a transition goes between them.
    Adapter,
    /// They must not be joined: the reason (`port_kind_mismatch`, `system_mismatch`).
    Incompatible(&'static str),
    /// A port does not say its system or its size: joined, and `mep_check` says `port_size_unknown`.
    Unknown,
}

impl PortFit {
    pub(super) fn word(self) -> &'static str {
        match self {
            PortFit::Match => "match",
            PortFit::Adapter => "adapter",
            PortFit::Incompatible(_) => "incompatible",
            PortFit::Unknown => "unknown",
        }
    }
}

/// Sizes within this are the same size (1 mm).
pub(super) const SIZE_TOL: f64 = 0.001;

/// A value of an enumeration that says something (not `NOTDEFINED`, `USERDEFINED` or empty).
fn said(v: Option<&str>) -> Option<&str> {
    v.filter(|x| !matches!(*x, "NOTDEFINED" | "USERDEFINED" | ""))
}

pub(super) fn port_fit(a: PortKey, b: PortKey) -> PortFit {
    if let (Some(x), Some(y)) = (said(a.kind), said(b.kind)) {
        if x != y {
            return PortFit::Incompatible("port_kind_mismatch"); // a pipe to a duct
        }
    }
    if matches!(a.flow, Some("SOURCE") | Some("SINK")) && a.flow == b.flow {
        return PortFit::Incompatible("port_kind_mismatch"); // both give or both take
    }
    match (said(a.system), said(b.system)) {
        (Some(x), Some(y)) if x != y => return PortFit::Incompatible("system_mismatch"),
        (Some(_), Some(_)) => {}
        _ => return PortFit::Unknown,
    }
    match (a.diameter, b.diameter) {
        (Some(x), Some(y)) if (x - y).abs() <= SIZE_TOL + 1e-9 => PortFit::Match,
        (Some(_), Some(_)) => PortFit::Adapter,
        _ => PortFit::Unknown,
    }
}

/// The refusal for an incompatible pair, with what each port says.
fn incompatible(reason: &'static str, param: &str, a: PortKey, b: PortKey, ga: Option<String>, gb: Option<String>) -> ApiErr {
    let msg = if reason == "system_mismatch" {
        format!(
            "the ports belong to different systems ({} and {}): they are not connected",
            a.system.unwrap_or("?"),
            b.system.unwrap_or("?")
        )
    } else if a.kind.is_some() && b.kind.is_some() && a.kind != b.kind {
        format!(
            "a {} port does not connect to a {} port",
            a.kind.unwrap_or("?").to_ascii_lowercase(),
            b.kind.unwrap_or("?").to_ascii_lowercase()
        )
    } else {
        format!("both ports are {} (flow): one must give and the other take", a.flow.unwrap_or("?"))
    };
    Refusal::bad(reason, msg)
        .param(param)
        .details(json!({"ports": [ga, gb], "kinds": [a.kind, b.kind], "flows": [a.flow, b.flow], "systems": [a.system, b.system]}))
        .into()
}

/// The length of a transition between two diameters: a cone of about 15° per side, at least 50 mm.
fn transition_length(d0: f64, d1: f64) -> f64 {
    (((d0 - d1).abs() / 2.0) / 15f64.to_radians().tan()).max(0.05)
}

/// A number of a property set of `id`, read straight from the relationships (no cache to keep in step).
pub(super) fn prop_real(m: &Model, schema: &Schema, id: EntityId, pset: &str, prop: &str) -> Option<f64> {
    prop_of(m, schema, id, pset, prop)?.unwrap_typed().as_f64()
}

/// Whether an element comes from SIKKATU: it has the number there, a word like `slb-1`.
pub(super) fn from_sikkatu(m: &Model, schema: &Schema, id: EntityId) -> bool {
    prop_of(m, schema, id, "SKT_Element", "id").map(|v| v.unwrap_typed()).is_some_and(|v| v.as_text().is_some() || v.as_f64().is_some())
}

fn prop_of<'a>(m: &'a Model, schema: &Schema, id: EntityId, pset: &str, prop: &str) -> Option<&'a IV> {
    for rel in relations_of(m, schema, id, "IfcRelDefinesByProperties", "RelatedObjects").unwrap_or_default() {
        let Some(set) = attr_ref(m, schema, rel, "RelatingPropertyDefinition") else {
            continue;
        };
        if name_of(m, schema, set).as_deref() != Some(pset) {
            continue;
        }
        for p in attr_refs(m, schema, set, "HasProperties") {
            if name_of_prop(m, schema, p).as_deref() == Some(prop) {
                if let Some(v) = attr(m, schema, p, "NominalValue") {
                    return Some(v);
                }
            }
        }
    }
    None
}

/// `IfcProperty.Name` (a property is not an `IfcRoot`).
pub(super) fn name_of_prop(m: &Model, schema: &Schema, id: EntityId) -> Option<String> {
    attr(m, schema, id, "Name")
        .and_then(|v| v.unwrap_typed().as_text())
        .map(str::to_string)
}

/// Where a port is and where it points (world metres, unit vector).
#[derive(Clone, Debug)]
pub(super) struct PortInfo {
    pub id: EntityId,
    pub owner: Option<EntityId>,
    pub at: V3,
    pub dir: V3,
    pub flow: Option<String>,
    pub kind: Option<String>,
    pub system_type: Option<String>,
    pub mate: Option<EntityId>,
    /// Nominal diameter in metres, when the port says it.
    pub diameter: Option<f64>,
}

pub(super) fn port_info(
    m: &Model,
    schema: &Schema,
    units: &ifc::geometry::units::UnitScale,
    port: EntityId,
) -> PortInfo {
    let (at, dir) = match ifc::product_world_transform(m, units, port) {
        Ok(t) => (t.origin, t.basis[2]),
        Err(_) => ([f64::NAN; 3], UP),
    };
    let to_m = units.length_to_metres;
    // SikkatuCAD's own set first; the standard sets of ports as other programs write them after it
    let diameter = [
        MEP_SET,
        "Pset_DistributionPortTypePipe",
        "Pset_DistributionPortTypeDuct",
    ]
    .iter()
    .find_map(|s| prop_real(m, schema, port, s, "NominalDiameter"))
    .map(|d| d * to_m);
    PortInfo {
        id: port,
        owner: owner_of_port(m, schema, port),
        at,
        dir,
        flow: attr_enum(m, schema, port, "FlowDirection"),
        kind: attr_enum(m, schema, port, "PredefinedType"),
        system_type: attr_enum(m, schema, port, "SystemType"),
        mate: mate_of(m, schema, port).map(|x| x.0),
        diameter,
    }
}

pub(super) fn port_json(m: &Model, schema: &Schema, p: &PortInfo) -> J {
    let r6 = |x: f64| (x * 1e6).round() / 1e6;
    json!({
        "guid": guid(m, schema, p.id),
        "name": name_of(m, schema, p.id),
        "element": p.owner.and_then(|o| guid(m, schema, o)),
        "at": [r6(p.at[0]), r6(p.at[1]), r6(p.at[2])],
        "dir": [r6(p.dir[0]), r6(p.dir[1]), r6(p.dir[2])],
        "flow": p.flow,
        "kind": p.kind,
        "system_type": p.system_type,
        "diameter": p.diameter,
        "connected_to": p.mate.and_then(|o| guid(m, schema, o)),
        "connected_element": p.mate.and_then(|o| owner_of_port(m, schema, o)).and_then(|o| guid(m, schema, o)),
    })
}

/// The systems an element is assigned to.
pub(super) fn systems_of(m: &Model, schema: &Schema, element: EntityId) -> Vec<EntityId> {
    relations_of(m, schema, element, "IfcRelAssignsToGroup", "RelatedObjects")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|rel| attr_ref(m, schema, rel, "RelatingGroup"))
        .filter(|g| is_a(m, schema, *g, "IfcSystem"))
        .collect()
}

/// Every system of the model (`IfcSystem` and its subtypes; zones and plain groups are not systems).
fn all_systems(m: &Model, schema: &Schema) -> Vec<EntityId> {
    let mut out: Vec<EntityId> = Vec::new();
    for class in std::iter::once("IfcSystem").chain(schema.subtypes("IfcSystem")) {
        if schema.entity(class).is_some_and(|e| !e.abstract_) {
            out.extend_from_slice(m.ids_of_type(&class.to_ascii_uppercase()));
        }
    }
    out.retain(|s| !is_a(m, schema, *s, "IfcZone") && !is_a(m, schema, *s, "IfcStructuralAnalysisModel"));
    out.sort();
    out.dedup();
    out
}

// ------------------------------------------------------------------------------------------------ checking arguments

/// The class as the release spells it, refused unless it is an element that can be made here.
pub(super) fn element_class(schema: &Schema, class: &str) -> Result<String, ApiErr> {
    let e = schema
        .entity(class)
        .ok_or_else(|| bad(format!("{class} is not a class of {}", schema.name())))?;
    let name = e.name.clone();
    if e.abstract_ {
        return Err(bad(format!(
            "{name} is abstract: pick one of its classes (op classes lists them)"
        )));
    }
    if !schema.is_a(&name, "IfcElement") || schema.is_a(&name, "IfcFeatureElement") {
        return Err(bad(format!(
            "{name} is not an element that can be placed (openings: add_opening; spaces and storeys: add_storey)"
        )));
    }
    Ok(name)
}

/// The values the release allows for attribute `attr` of `class` (empty when it is no enumeration).
pub(super) fn enum_values(schema: &Schema, class: &str, attr: &str) -> Vec<String> {
    let Some(a) = schema
        .attributes(class)
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(attr))
    else {
        return Vec::new();
    };
    match schema.type_def(&a.type_name).map(|t| &t.kind) {
        Some(ifc::schema::TypeKind::Enumeration(v)) => v.clone(),
        _ => Vec::new(),
    }
}

/// `PredefinedType` checked against the class's enumeration; `USERDEFINED` needs an `object_type`.
pub(super) fn predefined(
    schema: &Schema,
    class: &str,
    value: Option<&str>,
    object_type: Option<&str>,
) -> Result<Option<String>, ApiErr> {
    let Some(v) = value.filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let v = v.to_ascii_uppercase();
    let allowed = enum_values(schema, class, "PredefinedType");
    if allowed.is_empty() {
        return Err(bad(format!("{class} has no PredefinedType")));
    }
    if !allowed.iter().any(|a| a.eq_ignore_ascii_case(&v)) {
        return Err(bad(format!(
            "{v} is not a PredefinedType of {class} (it takes {})",
            allowed.join(", ")
        )));
    }
    if v == "USERDEFINED" && object_type.is_none_or(str::is_empty) {
        return Err(bad(
            "PredefinedType USERDEFINED needs \"object_type\" (what it is, in words)",
        ));
    }
    Ok(Some(v))
}

fn enum_param(p: &J, key: &str, allowed: &[&str], default: &str) -> Result<String, ApiErr> {
    let v = p
        .get(key)
        .and_then(|x| x.as_str())
        .unwrap_or(default)
        .to_ascii_uppercase();
    if allowed.contains(&v.as_str()) {
        Ok(v)
    } else {
        Err(bad(format!("\"{key}\" is one of {}", allowed.join(", "))))
    }
}

const FLOWS: &[&str] = &["SOURCE", "SINK", "SOURCEANDSINK", "NOTDEFINED"];
const PORT_KINDS: &[&str] = &[
    "PIPE",
    "DUCT",
    "CABLE",
    "CABLECARRIER",
    "WIRELESS",
    "USERDEFINED",
    "NOTDEFINED",
];

fn system_type(schema: &Schema, v: Option<&str>) -> Result<Option<String>, ApiErr> {
    let Some(v) = v.filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let v = v.to_ascii_uppercase();
    let allowed = enum_values(schema, "IfcDistributionSystem", "PredefinedType");
    if allowed.contains(&v) {
        Ok(Some(v))
    } else {
        Err(bad(format!(
            "{v} is not a system type (IfcDistributionSystemEnum: {})",
            allowed.join(", ")
        )))
    }
}

fn v3_or(p: &J, key: &str, default: V3) -> Result<V3, ApiErr> {
    match p.get(key) {
        None | Some(J::Null) => Ok(default),
        Some(v) => xyz(v, &format!("\"{key}\"")),
    }
}

fn points3(v: Option<&J>, what: &str) -> Result<Vec<V3>, ApiErr> {
    let arr = v
        .and_then(|x| x.as_array())
        .ok_or_else(|| bad(format!("{what} is a list of [x, y, z] points")))?;
    if arr.len() > 10_000 {
        return Err(bad(format!("{what}: at most 10000 points")));
    }
    arr.iter().map(|x| xyz(x, what)).collect()
}

fn positive(v: f64, what: &str) -> Result<f64, ApiErr> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(bad(format!("{what} must be greater than zero")))
    }
}

// ------------------------------------------------------------------------------------------------ shapes

/// A box or a cylinder of a composite shape, in the element's frame (metres).
#[derive(Clone, Debug)]
pub(super) enum Part {
    /// Size, and the middle of its bottom.
    Box(V3, V3),
    /// Diameter, length, the middle of its start, its axis.
    Cyl(f64, f64, V3, V3),
    /// An outline that stands upright (along, up), where its zero is, the way along it on the plan, and how wide it is to both sides.
    Side(Vec<[f64; 2]>, V3, [f64; 2], f64),
}

impl Part {
    pub(super) fn from_json(v: &J) -> Result<Part, ApiErr> {
        let at = v3_or(v, "at", [0.0; 3])?;
        if let Some(b) = v.get("box") {
            let s = xyz(b, "\"box\" ([x, y, z] size)")?;
            for x in s {
                positive(x, "a box size")?;
            }
            return Ok(Part::Box(s, at));
        }
        if let Some(c) = v.get("cyl") {
            let dl = c
                .as_array()
                .filter(|a| a.len() == 2)
                .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]))
                .ok_or_else(|| bad("\"cyl\" is [diameter, length]"))?;
            let axis = match v.get("axis").and_then(|x| x.as_str()).unwrap_or("z") {
                "x" => [1.0, 0.0, 0.0],
                "y" => [0.0, 1.0, 0.0],
                "z" => UP,
                _ => return Err(bad("\"axis\" is x, y or z")),
            };
            return Ok(Part::Cyl(
                positive(dl[0], "a diameter")?,
                positive(dl[1], "a length")?,
                at,
                axis,
            ));
        }
        if let Some(s) = v.get("side") {
            let pts = s.as_array().filter(|a| a.len() > 2).ok_or_else(|| bad("\"side\" is a list of 3 corners [along, up] at least"))?.iter().map(|x| xy(x, "a corner")).collect::<Result<Vec<_>, _>>()?;
            let way = xy(v.get("along").unwrap_or(&json!([1.0, 0.0])), "\"along\"")?;
            let l = (way[0] * way[0] + way[1] * way[1]).sqrt();
            let wide = positive(v.get("width").and_then(|x| x.as_f64()).unwrap_or(f64::NAN), "\"width\"")?;
            return Ok(Part::Side(pts, at, [way[0] / positive(l, "the length of \"along\"")?, way[1] / l], wide));
        }
        Err(bad(
            "a part is {\"box\": [x, y, z], \"at\": [...]}, {\"cyl\": [d, length], \"at\": [...], \"axis\": \"z\"} or {\"side\": [[along, up], ...], \"at\": [...], \"along\": [x, y], \"width\": w}",
        ))
    }

    pub(super) fn scaled(&self, k: V3) -> Part {
        let sc = |v: V3| [v[0] * k[0], v[1] * k[1], v[2] * k[2]];
        match self {
            Part::Box(s, at) => Part::Box(sc(*s), sc(*at)),
            Part::Cyl(d, l, at, axis) => {
                // a cylinder keeps its round section: the diameter follows the two sizes across its axis
                let across: Vec<f64> = (0..3).filter(|i| axis[*i] == 0.0).map(|i| k[i]).collect();
                let along = (0..3).find(|i| axis[*i] != 0.0).map(|i| k[i]).unwrap_or(1.0);
                let kd = across.iter().copied().fold(f64::INFINITY, f64::min);
                Part::Cyl(d * if kd.is_finite() { kd } else { 1.0 }, l * along, sc(*at), *axis)
            }
            Part::Side(l, at, way, wide) => {
                // along and across it goes with the two sizes on the plan
                let both = |x: f64, y: f64| (x * x + y * y).sqrt();
                let (a, b) = (both(way[0] * k[0], way[1] * k[1]), both(way[1] * k[0], way[0] * k[1]));
                Part::Side(l.iter().map(|p| [p[0] * a, p[1] * k[2]]).collect(), sc(*at), *way, wide * b)
            }
        }
    }

    pub(super) fn bounds(&self) -> (V3, V3) {
        match self {
            Part::Box(s, a) => (
                [a[0] - s[0] / 2.0, a[1] - s[1] / 2.0, a[2]],
                [a[0] + s[0] / 2.0, a[1] + s[1] / 2.0, a[2] + s[2]],
            ),
            Part::Cyl(d, l, a, axis) => {
                let e = add(*a, mul(*axis, *l));
                let mut lo = [0.0; 3];
                let mut hi = [0.0; 3];
                for i in 0..3 {
                    let pad = if axis[i] == 0.0 { d / 2.0 } else { 0.0 };
                    lo[i] = a[i].min(e[i]) - pad;
                    hi[i] = a[i].max(e[i]) + pad;
                }
                (lo, hi)
            }
            Part::Side(l, at, way, wide) => {
                let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                for p in l {
                    for half in [-wide / 2.0, wide / 2.0] {
                        let q = [at[0] + way[0] * p[0] + way[1] * half, at[1] + way[1] * p[0] - way[0] * half, at[2] + p[1]];
                        for i in 0..3 {
                            lo[i] = lo[i].min(q[i]);
                            hi[i] = hi[i].max(q[i]);
                        }
                    }
                }
                (lo, hi)
            }
        }
    }

    fn item(&self, o: &mut Ops) -> usize {
        match self {
            Part::Box(s, at) => o.cuboid(*s, *at),
            Part::Cyl(d, l, at, axis) => o.cylinder(*d, *l, *at, *axis),
            Part::Side(l, at, way, wide) => {
                let prof = o.outline(l);
                let across = [way[1], -way[0], 0.0];
                o.extrusion(prof, [at[0] - across[0] * wide / 2.0, at[1] - across[1] * wide / 2.0, at[2]], across, [way[0], way[1], 0.0], *wide)
            }
        }
    }
}

/// The size of the box around `parts`.
pub(super) fn parts_size(parts: &[Part]) -> V3 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in parts {
        let (a, b) = p.bounds();
        for i in 0..3 {
            lo[i] = lo[i].min(a[i]);
            hi[i] = hi[i].max(b[i]);
        }
    }
    [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
}

/// What `shape` describes, once read. World shapes carry their own frame; the others hang on `at` and `rotation`.
enum Shape {
    Parts(Vec<Part>),
    Extrude(Vec<[f64; 2]>, f64, V3),
    Mesh(Vec<V3>, Vec<[usize; 3]>),
    Segment(V3, V3, Section),
    Sweep(Vec<V3>, f64, Option<f64>),
    Outline(Vec<[f64; 2]>, f64),
    Linear([f64; 2], [f64; 2], f64, f64, f64),
    Stair([f64; 2], [f64; 2], f64, f64, usize),
    Type(EntityId),
}

fn read_shape(m: &Model, schema: &Schema, s: &J) -> Result<Shape, ApiErr> {
    let obj = s.as_object().ok_or_else(|| bad("\"shape\" is an object with one key: box, boxes, cylinder, extrude, mesh, segment, sweep, outline, linear, stair or type"))?;
    if obj.len() != 1 {
        return Err(bad("\"shape\" has exactly one key (box, boxes, cylinder, extrude, mesh, segment, sweep, outline, linear, stair, type)"));
    }
    let (key, v) = obj.iter().next().expect("one key");
    Ok(match key.as_str() {
        "box" => {
            let size = xyz(v.get("size").unwrap_or(v), "\"box\" size")?;
            for x in size {
                positive(x, "a box size")?;
            }
            Shape::Parts(vec![Part::Box(size, v3_or(v, "at", [0.0; 3]).unwrap_or([0.0; 3]))])
        }
        "boxes" | "parts" => {
            let list = v
                .as_array()
                .filter(|a| !a.is_empty() && a.len() <= 200)
                .ok_or_else(|| bad("\"boxes\" is a list of 1..200 parts"))?;
            Shape::Parts(
                list.iter()
                    .map(|x| {
                        if x.get("size").is_some() && x.get("box").is_none() {
                            Part::from_json(&json!({"box": x["size"], "at": x.get("at")}))
                        } else {
                            Part::from_json(x)
                        }
                    })
                    .collect::<Result<_, _>>()?,
            )
        }
        "cylinder" => {
            let d = positive(
                v.get("diameter").and_then(|x| x.as_f64()).unwrap_or(f64::NAN),
                "\"diameter\"",
            )?;
            let h = positive(
                v.get("height").and_then(|x| x.as_f64()).unwrap_or(f64::NAN),
                "\"height\"",
            )?;
            let axis = v.get("axis").and_then(|x| x.as_str()).unwrap_or("z");
            Shape::Parts(vec![Part::from_json(
                &json!({"cyl": [d, h], "at": v.get("at"), "axis": axis}),
            )?])
        }
        "extrude" => {
            let prof = v.get("profile").ok_or_else(|| bad("\"extrude\" needs \"profile\""))?;
            let pts: Vec<[f64; 2]> = if let Some(pp) = prof.get("points") {
                pp.as_array()
                    .ok_or_else(|| bad("\"points\" is a list of [x, y]"))?
                    .iter()
                    .map(|x| xy(x, "a point"))
                    .collect::<Result<_, _>>()?
            } else {
                match Section::from_json(prof).ok_or_else(|| {
                    bad("\"profile\" is {\"rect\": [w, d]}, {\"circle\": d} or {\"points\": [[x, y], ...]}")
                })? {
                    Section::Rect(w, d) => vec![
                        [-w / 2.0, -d / 2.0],
                        [w / 2.0, -d / 2.0],
                        [w / 2.0, d / 2.0],
                        [-w / 2.0, d / 2.0],
                    ],
                    Section::Circle(d) => (0..32)
                        .map(|i| {
                            let a = std::f64::consts::TAU * i as f64 / 32.0;
                            [d / 2.0 * a.cos(), d / 2.0 * a.sin()]
                        })
                        .collect(),
                }
            };
            if pts.len() < 3 {
                return Err(bad("a profile needs 3 corners at least"));
            }
            let h = positive(
                v.get("height").and_then(|x| x.as_f64()).unwrap_or(f64::NAN),
                "\"height\"",
            )?;
            Shape::Extrude(pts, h, v3_or(v, "at", [0.0; 3])?)
        }
        "mesh" => {
            let verts = points3(v.get("vertices"), "\"vertices\"")?;
            let faces: Vec<[usize; 3]> = v
                .get("faces")
                .and_then(|x| x.as_array())
                .ok_or_else(|| bad("\"faces\" is a list of [a, b, c] (indices of vertices, from 0)"))?
                .iter()
                .map(|f| {
                    f.as_array()
                        .filter(|a| a.len() == 3)
                        .and_then(|a| {
                            Some([
                                a[0].as_u64()? as usize,
                                a[1].as_u64()? as usize,
                                a[2].as_u64()? as usize,
                            ])
                        })
                        .filter(|t| t.iter().all(|i| *i < verts.len()))
                        .ok_or_else(|| bad("a face is [a, b, c], indices of vertices from 0"))
                })
                .collect::<Result<_, _>>()?;
            if faces.is_empty() || faces.len() > 200_000 {
                return Err(bad("a mesh takes 1..200000 faces"));
            }
            Shape::Mesh(verts, faces)
        }
        "segment" => {
            let a = xyz(v.get("start").unwrap_or(&J::Null), "\"start\"")?;
            let b = xyz(v.get("end").unwrap_or(&J::Null), "\"end\"")?;
            if norm(sub(b, a)) < 1e-6 {
                return Err(bad("a segment needs a start and an end that differ"));
            }
            let s = Section::from_json(v.get("profile").unwrap_or(&J::Null))
                .ok_or_else(|| bad("\"profile\" is {\"circle\": d} or {\"rect\": [w, h]}"))?;
            Shape::Segment(a, b, s)
        }
        "sweep" => {
            let path = points3(v.get("path"), "\"path\"")?;
            if path.len() < 2 {
                return Err(bad("\"path\" needs two points at least"));
            }
            let d = positive(
                v.get("diameter").and_then(|x| x.as_f64()).unwrap_or(f64::NAN),
                "\"diameter\"",
            )?;
            let inner = match v.get("inner").and_then(|x| x.as_f64()) {
                Some(i) if i > 0.0 && i < d => Some(i),
                Some(_) => return Err(bad("\"inner\" is a diameter between 0 and \"diameter\"")),
                None => None,
            };
            Shape::Sweep(path, d, inner)
        }
        "outline" => {
            let pts: Vec<[f64; 2]> = v
                .get("points")
                .and_then(|x| x.as_array())
                .ok_or_else(|| bad("\"outline\" needs \"points\": [[x, y], ...]"))?
                .iter()
                .map(|x| xy(x, "a point"))
                .collect::<Result<_, _>>()?;
            if pts.len() < 3 || pts.len() > 10_000 {
                return Err(bad("\"points\" takes 3..10000 corners"));
            }
            let th = positive(
                v.get("thickness").and_then(|x| x.as_f64()).unwrap_or(f64::NAN),
                "\"thickness\"",
            )?;
            Shape::Outline(pts, th)
        }
        "linear" => {
            let a = xy(v.get("start").unwrap_or(&J::Null), "\"start\"")?;
            let b = xy(v.get("end").unwrap_or(&J::Null), "\"end\"")?;
            if ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() < 1e-6 {
                return Err(bad("a linear element needs a start and an end that differ"));
            }
            let w = positive(v.get("width").and_then(|x| x.as_f64()).unwrap_or(f64::NAN), "\"width\"")?;
            let h = positive(
                v.get("height").and_then(|x| x.as_f64()).unwrap_or(f64::NAN),
                "\"height\"",
            )?;
            let base = v.get("base").and_then(|x| x.as_f64()).unwrap_or(0.0);
            Shape::Linear(a, b, w, h, base)
        }
        "stair" => {
            let a = xy(v.get("start").unwrap_or(&J::Null), "\"start\"")?;
            let b = xy(v.get("end").unwrap_or(&J::Null), "\"end\"")?;
            let w = positive(v.get("width").and_then(|x| x.as_f64()).unwrap_or(f64::NAN), "\"width\"")?;
            let h = positive(
                v.get("height").and_then(|x| x.as_f64()).unwrap_or(f64::NAN),
                "\"height\"",
            )?;
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            if len < 0.1 {
                return Err(bad("a stair needs a start and an end 0.1 m apart at least"));
            }
            let steps = match v.get("steps").and_then(|x| x.as_u64()) {
                Some(n) if (2..=60).contains(&n) => n as usize,
                Some(_) => return Err(bad("\"steps\" is 2..60")),
                None => ((h / 0.175).round() as usize).clamp(2, 60),
            };
            Shape::Stair(a, b, w, h, steps)
        }
        "type" => {
            let g = v
                .as_str()
                .ok_or_else(|| bad("\"type\" is the GlobalId of a type (add_type)"))?;
            let id = find_guid(m, g)?;
            if !is_a(m, schema, id, "IfcTypeProduct") {
                return Err(bad(
                    "\"type\" must name a type of product (IfcTypeProduct, made by add_type)",
                ));
            }
            if attr_refs(m, schema, id, "RepresentationMaps").is_empty() {
                return Err(bad("that type has no geometry (RepresentationMaps) to place"));
            }
            Shape::Type(id)
        }
        other => return Err(bad(format!("unknown shape: {other}"))),
    })
}

/// The frame of the element in the world, and the items of its body in that frame (`None` items for a type).
fn shape_items(o: &mut Ops, shape: &Shape, z0: f64, p: &J) -> Result<(Frame, Option<Vec<usize>>), ApiErr> {
    let rot = num(p, "rotation")?.unwrap_or(0.0);
    let at = match p.get("at") {
        None | Some(J::Null) => None,
        Some(v) => Some({
            let a = v.as_array().map(Vec::len).unwrap_or(0);
            if a == 3 {
                xyz(v, "\"at\"")?
            } else {
                let q = xy(v, "\"at\"")?;
                [q[0], q[1], z0]
            }
        }),
    };
    let placed = |at: Option<V3>| -> Result<Frame, ApiErr> {
        let a = at.ok_or_else(|| bad("params need \"at\": [x, y] or [x, y, z] (metres)"))?;
        Ok(Frame::upright(a, rot))
    };
    Ok(match shape {
        Shape::Parts(parts) => {
            let f = placed(at)?;
            (f, Some(parts.iter().map(|x| x.item(o)).collect()))
        }
        Shape::Extrude(pts, h, off) => {
            let f = placed(at)?;
            let prof = o.outline(pts);
            (f, Some(vec![o.extrusion(prof, *off, UP, [1.0, 0.0, 0.0], *h)]))
        }
        Shape::Mesh(v, t) => {
            let f = placed(at)?;
            (f, Some(vec![o.mesh(v, t, false)]))
        }
        Shape::Type(_) => (placed(at)?, None),
        Shape::Segment(a, b, s) => {
            let dir = sub(*b, *a);
            let f = Frame::new(*a, dir, horizontal_across(dir));
            let prof = o.profile(*s);
            (
                f,
                Some(vec![o.extrusion(prof, [0.0; 3], UP, [1.0, 0.0, 0.0], norm(dir))]),
            )
        }
        Shape::Sweep(path, d, inner) => {
            let f = Frame::upright(path[0], 0.0);
            let local: Vec<V3> = path.iter().map(|q| f.to_local(*q)).collect();
            (f, Some(vec![o.swept_disk(&local, *d, *inner)]))
        }
        Shape::Outline(pts, th) => {
            let f = Frame::upright([pts[0][0], pts[0][1], z0], 0.0);
            let rel: Vec<[f64; 2]> = pts.iter().map(|q| [q[0] - pts[0][0], q[1] - pts[0][1]]).collect();
            let prof = o.outline(&rel);
            (f, Some(vec![o.extrusion(prof, [0.0; 3], UP, [1.0, 0.0, 0.0], *th)]))
        }
        Shape::Linear(a, b, w, h, base) => {
            let along = [b[0] - a[0], b[1] - a[1], 0.0];
            let len = norm(along);
            let f = Frame::new([a[0], a[1], z0 + base], UP, along);
            (f, Some(vec![o.cuboid([len, *w, *h], [len / 2.0, 0.0, 0.0])]))
        }
        Shape::Stair(a, b, w, h, steps) => {
            let along = [b[0] - a[0], b[1] - a[1], 0.0];
            let len = norm(along);
            let f = Frame::new([a[0], a[1], z0], UP, along);
            let prof = o.outline(&stair_outline(len, *h, *steps, 0.15));
            // the side outline stands in the element's XZ plane and is extruded across the run
            (
                f,
                Some(vec![o.extrusion(
                    prof,
                    [0.0, w / 2.0, 0.0],
                    [0.0, -1.0, 0.0],
                    [1.0, 0.0, 0.0],
                    *w,
                )]),
            )
        }
    })
}

// ------------------------------------------------------------------------------------------------ batches

pub(super) fn batch(m: &mut Model, schema: &'static Schema, ops: &[AuthorOp]) -> Result<Vec<Option<EntityId>>, ApiErr> {
    let seed = ifc::fresh_seed().map_err(|e| err("internal", format!("no random source for the GlobalId: {e}")))?;
    let out = ifc::apply_authoring(m, schema, ops, seed).map_err(|e| err("edit_failed", e.to_string()))?;
    Ok(out.ids)
}

pub(super) fn made(ids: &[Option<EntityId>], op: usize) -> Result<EntityId, ApiErr> {
    ids.get(op)
        .copied()
        .flatten()
        .ok_or_else(|| err("internal", "the batch made nothing at an expected place"))
}

/// Required attributes that are enumerations with a `NOTDEFINED` value (`IfcFurnitureType.AssemblyPlace` ...) and that
/// `attrs` leaves out get `NOTDEFINED`: "not said" is a valid answer, and without it the class cannot be made.
fn fill_required_enums(schema: &Schema, class: &str, attrs: &mut Vec<(String, IV)>) {
    let Ok(slots) = ifc::attribute_slots(schema, class) else {
        return;
    };
    for slot in slots {
        if slot.optional
            || slot.derived
            || slot.aggregate
            || attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case(slot.name))
        {
            continue;
        }
        if let Some(ifc::schema::TypeKind::Enumeration(values)) = schema.type_def(slot.type_name).map(|t| &t.kind) {
            if values.iter().any(|v| v == "NOTDEFINED") {
                attrs.push((slot.name.to_string(), IV::Enum("NOTDEFINED".into())));
            }
        }
    }
}

/// A product of `class` in the container of `s`, placed by the op `place_op`.
#[allow(clippy::too_many_arguments)]
pub(super) fn product(
    ops: &mut Vec<AuthorOp>,
    schema: &Schema,
    s: &Site,
    class: &str,
    name: &str,
    pt: Option<&str>,
    ot: Option<&str>,
    place_op: usize,
) -> usize {
    let mut attrs = named(&[("Name", IV::Text(name.into()))]);
    if let Some(v) = pt {
        attrs.push(("PredefinedType".into(), IV::Enum(v.into())));
    }
    if let Some(v) = ot.filter(|v| !v.is_empty()) {
        attrs.push(("ObjectType".into(), IV::Text(v.into())));
    }
    fill_required_enums(schema, class, &mut attrs);
    ops.push(AuthorOp::Product {
        type_name: class.into(),
        container: Some(s.container),
        attributes: attrs,
        placement: Some(authoring_handle(place_op)),
        type_object: None,
        owner_history: s.owner,
    });
    ops.len() - 1
}

/// The ports of `specs` on the product of op `prod` placed by op `place_op`, nested in it with one `IfcRelNests`.
/// Returns the op of each port.
pub(super) fn port_ops(ops: &mut Vec<AuthorOp>, s: &Site, prod: usize, place_op: usize, specs: &[PortSpec]) -> Vec<usize> {
    let mut out = Vec::new();
    for sp in specs {
        let z = super::ifc_edit::unit(sp.dir).unwrap_or(UP);
        let x = if z[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { UP };
        let x = super::ifc_edit::unit(sub(x, mul(z, super::ifc_edit::dot(x, z)))).unwrap_or([1.0, 0.0, 0.0]);
        ops.push(AuthorOp::Placement {
            relative_to: Some(authoring_handle(place_op)),
            location: [s.len(sp.at[0]), s.len(sp.at[1]), s.len(sp.at[2])],
            axes: Some((z, x)),
        });
        let pl = ops.len() - 1;
        let mut attrs = named(&[
            ("Name", IV::Text(sp.name.clone().into())),
            ("ObjectPlacement", r(pl)),
            ("FlowDirection", IV::Enum(sp.flow.clone().into())),
            ("PredefinedType", IV::Enum(sp.kind.clone().into())),
        ]);
        if let Some(st) = &sp.system {
            attrs.push(("SystemType".into(), IV::Enum(st.clone().into())));
        }
        ops.push(AuthorOp::Create {
            type_name: "IfcDistributionPort".into(),
            attributes: attrs,
        });
        out.push(ops.len() - 1);
    }
    if !out.is_empty() {
        ops.push(AuthorOp::Create {
            type_name: "IfcRelNests".into(),
            attributes: named(&[
                ("RelatingObject", r(prod)),
                ("RelatedObjects", IV::List(out.iter().map(|i| r(*i)).collect())),
            ]),
        });
    }
    out
}

/// Property values for `id`: `(set, name, json, type)`; written in one call.
pub(super) fn write_props(
    m: &mut Model,
    schema: &'static Schema,
    items: Vec<(EntityId, String, String, J, Option<&str>)>,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    if items.is_empty() {
        return Ok(());
    }
    // the nominal sizes of SikkatuCAD go also into the standard set of the element that has a property of that name
    // (`Pset_PipeSegmentTypeCommon.NominalDiameter`, `Pset_DistributionPortTypePipe.NominalDiameter` ...)
    let sizes: Vec<(EntityId, String, J)> = items
        .iter()
        .filter(|(_, set, name, _, _)| set == MEP_SET && matches!(name.as_str(), "NominalDiameter" | "NominalWidth" | "NominalHeight"))
        .map(|(id, _, name, v, _)| (*id, name.clone(), v.clone()))
        .collect();
    write_custom(m, schema, items, t)?;
    for (id, name, v) in sizes {
        super::ifc_standard::put_size(m, schema, id, &name, &v)?;
    }
    Ok(())
}

fn write_custom(
    m: &mut Model,
    schema: &'static Schema,
    items: Vec<(EntityId, String, String, J, Option<&str>)>,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    let mut edits = Vec::with_capacity(items.len());
    for (id, set, name, v, ty) in items {
        edits.push(ifc::PropertyEdit::set(id, set, name, prop_value(&v, ty)?));
    }
    let seed = ifc::fresh_seed().map_err(|e| err("internal", format!("no random source for a GlobalId: {e}")))?;
    let out = ifc::apply_property_edits(m, &edits, seed).map_err(|e| err("edit_failed", format!("properties: {e}")))?;
    for c in out.created {
        if let Some(g) = guid(m, schema, c) {
            t.created.push(g);
        }
    }
    Ok(())
}

/// The property set of SikkatuCAD for the sizes of ports, segments and bends; `write_props` puts the nominal sizes also
/// into the standard set of the element that has them (`Pset_DistributionPortTypePipe`, `Pset_PipeSegmentTypeCommon`
/// ...), and `ports` reads both.
pub(super) const MEP_SET: &str = "SKT_Mep";

/// The nominal size of each new port (model length units).
pub(super) fn port_size_props(
    ids: &[EntityId],
    specs: &[PortSpec],
    to_m: f64,
) -> Vec<(EntityId, String, String, J, Option<&'static str>)> {
    let mut out = Vec::new();
    for (id, sp) in ids.iter().zip(specs) {
        let Some(d) = sp.diameter else { continue };
        out.push((
            *id,
            MEP_SET.to_string(),
            "NominalDiameter".to_string(),
            json!(d / to_m),
            Some("IFCPOSITIVELENGTHMEASURE"),
        ));
    }
    out
}

/// `props: {"Pset_X": {"Name": value, ...}, ...}` of a request, for `id`.
fn request_props(p: &J, id: EntityId) -> Result<Vec<(EntityId, String, String, J, Option<&'static str>)>, ApiErr> {
    let mut out = Vec::new();
    let Some(sets) = p.get("props") else { return Ok(out) };
    let sets = sets
        .as_object()
        .ok_or_else(|| bad("\"props\" is {\"Pset_Name\": {\"Property\": value, ...}, ...}"))?;
    for (set, props) in sets {
        let props = props
            .as_object()
            .ok_or_else(|| bad(format!("\"props\".{set} is an object of values")))?;
        for (name, v) in props {
            out.push((id, set.clone(), name.clone(), v.clone(), None));
        }
    }
    Ok(out)
}

/// The height above the floor of the storey that `p` names (or of the first storey), in world metres.
fn floor_z(s: &Site, p: &J, default_elevation: f64) -> Result<f64, ApiErr> {
    Ok(s.container_z + num(p, "elevation")?.unwrap_or(default_elevation))
}

/// The ports of a request (`ports: [{at, dir?, flow?, kind?, system_type?, diameter?, name?}]`, in the element's
/// frame).
fn request_ports(schema: &Schema, p: &J) -> Result<Vec<PortSpec>, ApiErr> {
    let Some(list) = p.get("ports") else {
        return Ok(Vec::new());
    };
    let list = list
        .as_array()
        .filter(|a| a.len() <= 64)
        .ok_or_else(|| bad("\"ports\" is a list of at most 64 ports"))?;
    list.iter()
        .enumerate()
        .map(|(i, q)| read_port(schema, q, &format!("Port {}", i + 1)))
        .collect()
}

fn read_port(schema: &Schema, q: &J, default_name: &str) -> Result<PortSpec, ApiErr> {
    let at = xyz(q.get("at").unwrap_or(&J::Null), "a port's \"at\"")?;
    let dir = v3_or(q, "dir", UP)?;
    if norm(dir) < 1e-9 {
        return Err(bad("a port's \"dir\" must not be zero"));
    }
    Ok(PortSpec {
        name: q
            .get("name")
            .and_then(|x| x.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(default_name)
            .to_string(),
        at,
        dir,
        flow: enum_param(q, "flow", FLOWS, "SOURCEANDSINK")?,
        kind: enum_param(q, "kind", PORT_KINDS, "PIPE")?,
        system: system_type(
            schema,
            q.get("system_type")
                .or_else(|| q.get("system"))
                .and_then(|x| x.as_str()),
        )?,
        diameter: match num(q, "diameter")?.or(num(q, "d")?) {
            Some(d) => Some(positive(d, "a port's \"diameter\"")?),
            None => None,
        },
    })
}

// ------------------------------------------------------------------------------------------------ add_element

/// What a new element is: class and words. `preset` fills what the request leaves out.
struct What {
    class: String,
    pt: Option<String>,
    ot: Option<String>,
    name: String,
}

fn what(schema: &Schema, p: &J, preset: Option<&Item>) -> Result<What, ApiErr> {
    let class_in = p
        .get("class")
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .or_else(|| preset.map(|i| i.class.clone()));
    let class = element_class(
        schema,
        class_in
            .as_deref()
            .ok_or_else(|| bad("params need \"class\" (an IFC class such as IfcPipeSegment; op classes lists them)"))?,
    )?;
    let ot = p
        .get("object_type")
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .or_else(|| preset.and_then(|i| i.object_type.clone()));
    let pt_in = p
        .get("predefined_type")
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .or_else(|| preset.and_then(|i| i.predefined_type.clone()));
    let pt = predefined(schema, &class, pt_in.as_deref(), ot.as_deref())?;
    let default_name = preset
        .map(|i| i.label_en.clone())
        .unwrap_or_else(|| class.trim_start_matches("Ifc").to_string());
    let name = p
        .get("name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(default_name);
    Ok(What { class, pt, ot, name })
}

/// `add_element`, and the placing half of `add_preset` (with the preset's type, ports and size).
fn add_element(
    m: &mut Model,
    schema: &'static Schema,
    p: &J,
    preset: Option<(&Item, Shape, Option<EntityId>)>,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    let item: Option<&Item> = preset.as_ref().map(|x| x.0);
    let w = what(schema, p, item)?;
    let (shape, preset_type) = match preset {
        Some((_, s, ty)) => (s, ty),
        None => (read_shape(m, schema, p.get("shape").ok_or_else(|| bad("params need \"shape\" (box, boxes, cylinder, extrude, mesh, segment, sweep, outline, linear, stair or type)"))?)?, None),
    };
    let mut ports = request_ports(schema, p)?;
    if let Some(it) = item {
        if ports.is_empty() && it.kind == Kind::Point {
            ports = it.scaled_ports(scale_of(p, it)?);
        }
    }
    let s = site(m, schema, p, "storey", false)?;
    let z0 = floor_z(&s, p, item.map(|x| x.elevation).unwrap_or(0.0))?;
    let mut ops = Vec::new();
    let (frame, items) = {
        let mut o = Ops {
            ops: &mut ops,
            to_m: s.to_m,
        };
        shape_items(&mut o, &shape, z0, p)?
    };
    let pl = placement(&mut ops, &s, frame.o, frame.x, frame.z, s.placement)?;
    let prod = product(
        &mut ops,
        schema,
        &s,
        &w.class,
        &w.name,
        w.pt.as_deref(),
        w.ot.as_deref(),
        pl,
    );
    if let Some(items) = &items {
        let mut o = Ops {
            ops: &mut ops,
            to_m: s.to_m,
        };
        o.body(s.context, items, prod);
    }
    let type_obj = match shape {
        Shape::Type(ty) => Some(ty),
        _ => preset_type,
    };
    if let Some(ty) = type_obj {
        ops.push(AuthorOp::AssignType {
            type_object: ty,
            objects: vec![authoring_handle(prod)],
            owner_history: s.owner,
            options: AssignTypeOptions::new().map_representations(items.is_none()),
        });
    }
    let port_list = port_ops(&mut ops, &s, prod, pl, &ports);
    let ids = batch(m, schema, &ops)?;
    let element = made(&ids, prod)?;
    let port_ids: Vec<EntityId> = port_list.iter().map(|i| made(&ids, *i)).collect::<Result<_, _>>()?;
    let mut props = port_size_props(&port_ids, &ports, s.to_m);
    props.extend(request_props(p, element)?);
    write_props(m, schema, props, t)?;
    finish_element(m, schema, element, &port_ids, p, t)?;
    t.info.insert("class".into(), json!(w.class));
    if let Some(ty) = type_obj {
        t.info.insert("type".into(), json!(guid(m, schema, ty)));
    }
    Ok(())
}

/// The reply facts of a new element and its systems: `guid`, `new_guid`, `ports`; it joins the systems that
/// `system` names, or the systems of its ports' types (see [`join_systems`]).
fn finish_element(
    m: &mut Model,
    schema: &'static Schema,
    element: EntityId,
    ports: &[EntityId],
    p: &J,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    let g = guid(m, schema, element);
    if let Some(g) = &g {
        t.created.insert(0, g.clone());
        t.info.insert("guid".into(), json!(g));
        t.info.insert("new_guid".into(), json!(g));
    }
    let port_guids: Vec<Option<String>> = ports.iter().map(|x| guid(m, schema, *x)).collect();
    for g in port_guids.iter().flatten() {
        t.created.push(g.clone());
    }
    t.info.insert("ports".into(), json!(port_guids));
    let types: Vec<String> = ports
        .iter()
        .filter_map(|x| attr_enum(m, schema, *x, "SystemType"))
        .collect();
    join_systems(m, schema, &[element], p, &types, t)
}

// ------------------------------------------------------------------------------------------------ types and presets

/// `add_type`: a type object with one representation map, which every element placed from it shows. Returns it.
fn add_type(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<EntityId, ApiErr> {
    let class = p.get("class").and_then(|x| x.as_str()).ok_or_else(|| {
        bad("params need \"class\" (a type class such as IfcUnitaryEquipmentType, or the element's class)")
    })?;
    let type_class = type_class_of(schema, class)?;
    let shape = read_shape(
        m,
        schema,
        p.get("shape")
            .ok_or_else(|| bad("params need \"shape\" (box, boxes, cylinder, extrude or mesh)"))?,
    )?;
    let name = p
        .get("name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad("params need \"name\" (the name of the type)"))?;
    let ot = p.get("object_type").and_then(|x| x.as_str());
    let pt = predefined(
        schema,
        &type_class,
        p.get("predefined_type").and_then(|x| x.as_str()),
        ot,
    )?;
    let ty = make_type(m, schema, &type_class, name, pt.as_deref(), ot, &shape)?;
    if let Some(g) = guid(m, schema, ty) {
        t.created.push(g.clone());
        t.info.insert("guid".into(), json!(g));
    }
    t.info.insert("class".into(), json!(type_class));
    Ok(ty)
}

/// The type class of an element class (`IfcPump` -> `IfcPumpType`), or the type class itself.
fn type_class_of(schema: &Schema, class: &str) -> Result<String, ApiErr> {
    let e = schema
        .entity(class)
        .ok_or_else(|| bad(format!("{class} is not a class of {}", schema.name())))?;
    let name = if schema.is_a(&e.name, "IfcTypeProduct") {
        e.name.clone()
    } else {
        format!("{}Type", e.name)
    };
    match schema.entity(&name) {
        Some(d) if !d.abstract_ && schema.is_a(&d.name, "IfcTypeProduct") => Ok(d.name.clone()),
        _ => Err(bad(format!(
            "{class} has no type class ({name} is not in {})",
            schema.name()
        ))),
    }
}

fn make_type(
    m: &mut Model,
    schema: &'static Schema,
    type_class: &str,
    name: &str,
    pt: Option<&str>,
    ot: Option<&str>,
    shape: &Shape,
) -> Result<EntityId, ApiErr> {
    let context = super::ifc_author::body_context(m).ok_or_else(|| {
        err(
            "not_supported_for_format",
            "the model has no geometric representation context",
        )
    })?;
    let to_m = ifc::geometry::units::resolve(m)
        .map_err(|e| err("model_broken", format!("project units: {e}")))?
        .length_to_metres;
    let mut ops = Vec::new();
    let items: Vec<usize> = {
        let mut o = Ops { ops: &mut ops, to_m };
        match shape {
            Shape::Parts(parts) => parts.iter().map(|x| x.item(&mut o)).collect(),
            Shape::Extrude(pts, h, off) => {
                let prof = o.outline(pts);
                vec![o.extrusion(prof, *off, UP, [1.0, 0.0, 0.0], *h)]
            }
            Shape::Mesh(v, tr) => vec![o.mesh(v, tr, false)],
            _ => {
                return Err(bad(
                    "a type's \"shape\" is box, boxes, cylinder, extrude or mesh (in the type's own frame)",
                ))
            }
        }
    };
    let map = {
        let mut o = Ops { ops: &mut ops, to_m };
        o.map(context, &items)
    };
    let mut attrs = named(&[
        ("Name", IV::Text(name.into())),
        ("RepresentationMaps", IV::List(vec![r(map)])),
    ]);
    if let Some(v) = pt {
        attrs.push(("PredefinedType".into(), IV::Enum(v.into())));
    } else if !enum_values(schema, type_class, "PredefinedType").is_empty() {
        // many type classes require it: NOTDEFINED says "not said"
        attrs.push(("PredefinedType".into(), IV::Enum("NOTDEFINED".into())));
    }
    if let Some(v) = ot.filter(|v| !v.is_empty()) {
        if schema.attributes(type_class).iter().any(|a| a.name == "ElementType") {
            attrs.push(("ElementType".into(), IV::Text(v.into())));
        }
    }
    fill_required_enums(schema, type_class, &mut attrs);
    let owner = if schema.name().to_ascii_uppercase().starts_with("IFC2X3") {
        super::ifc_author::first_of(m, "IFCOWNERHISTORY")
    } else {
        None
    };
    ops.push(AuthorOp::TypeObject {
        type_name: type_class.into(),
        attributes: attrs,
        owner_history: owner,
    });
    let op = ops.len() - 1;
    let ids = batch(m, schema, &ops)?;
    made(&ids, op)
}

/// The type of this name with this body, made when the model has none; nothing for a class without types. `kind`: its
/// `PredefinedType`, `other`: its `ElementType`.
#[allow(clippy::too_many_arguments)]
pub(super) fn type_of(m: &mut Model, schema: &'static Schema, class: &str, name: &str, kind: Option<&str>, other: Option<&str>, parts: Vec<Part>, t: &mut Touched) -> Result<EntityId, ApiErr> {
    let tc = type_class_of(schema, class)?;
    let had = m.ids_of_type(&tc.to_ascii_uppercase()).iter().copied().find(|x| name_of(m, schema, *x).as_deref() == Some(name));
    if let Some(x) = had {
        return Ok(x);
    }
    let ty = make_type(m, schema, &tc, name, kind, other, &Shape::Parts(parts))?;
    t.created.extend(guid(m, schema, ty));
    Ok(ty)
}

/// An element of a type that stands anywhere and looks anywhere: `class`, name, `PredefinedType` and `ObjectType`; where it is in
/// the world, its first way and its third one.
pub(super) fn stand(m: &mut Model, schema: &'static Schema, storey: Option<&str>, (class, name, kind, other): (&str, &str, Option<&str>, Option<&str>), ty: EntityId, (o, x, z): (V3, V3, V3)) -> Result<EntityId, ApiErr> {
    let s = site(m, schema, &storey.map_or(json!({}), |g| json!({"storey": g})), "storey", false)?;
    let mut ops = Vec::new();
    let pl = placement(&mut ops, &s, o, x, z, s.placement)?;
    let prod = product(&mut ops, schema, &s, class, name, kind, other, pl);
    ops.push(AuthorOp::AssignType { type_object: ty, objects: vec![authoring_handle(prod)], owner_history: s.owner, options: AssignTypeOptions::new().map_representations(true) });
    let ids = batch(m, schema, &ops)?;
    made(&ids, prod)
}

/// [`scale_of`] for the mounting of a preset (C12.13).
pub(super) fn scale_of_pub(p: &J, item: &Item) -> Result<V3, ApiErr> {
    scale_of(p, item)
}

/// `size: [x, y, z]` of a request against the preset's own size: the factor of each axis.
fn scale_of(p: &J, item: &Item) -> Result<V3, ApiErr> {
    let Some(v) = p.get("size").filter(|v| !v.is_null()) else {
        return Ok([1.0; 3]);
    };
    let want = xyz(v, "\"size\" ([x, y, z] metres)")?;
    let have = parts_size(&item.parts);
    let mut k = [1.0; 3];
    for i in 0..3 {
        positive(want[i], "a size")?;
        if have[i] > 1e-9 {
            k[i] = want[i] / have[i];
        }
    }
    Ok(k)
}

fn add_preset(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let id = p
        .get("preset")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("params need \"preset\" (an id of the palette: op palette)"))?;
    let item =
        ifc_palette::item(id).ok_or_else(|| bad(format!("no preset {id} in the palette (op palette lists them)")))?;
    t.info.insert("preset".into(), json!(item.id));
    // C12.13: on a wall, under a ceiling or on top of an element
    if item.kind == Kind::Point {
        if let Some((q, host)) = super::ifc_mount::mount_params(m, schema, p, item)? {
            let how = q.get("mount").and_then(|x| x.as_str()).map(str::to_string).or_else(|| item.mount.clone()).unwrap_or_default();
            let mut inner = q.clone();
            if let Some(o) = inner.as_object_mut() {
                o.remove("host");
                o.remove("mount");
            }
            add_preset(m, schema, &inner, t)?;
            let element = t.info.get("guid").and_then(|g| g.as_str()).map(str::to_string);
            if let Some(e) = element.and_then(|g| find_guid(m, &g).ok()) {
                super::ifc_mount::tie(m, schema, e, host, &how, t)?;
            }
            return Ok(());
        }
    }
    match item.kind {
        Kind::Run => add_run(m, schema, p, Some(item), t),
        Kind::Point => {
            let k = scale_of(p, item)?;
            let parts: Vec<Part> = item.parts.iter().map(|x| x.scaled(k)).collect();
            // one type per preset and size: the elements of one model share it (and its geometry)
            let size = parts_size(&parts);
            let tname = format!(
                "{} {:.0}x{:.0}x{:.0}",
                item.label_en,
                size[0] * 1000.0,
                size[1] * 1000.0,
                size[2] * 1000.0
            );
            let w = what(schema, p, Some(item))?;
            let ty = match type_class_of(schema, &w.class) {
                Ok(tc) => {
                    let existing = m
                        .ids_of_type(&tc.to_ascii_uppercase())
                        .iter()
                        .copied()
                        .find(|x| name_of(m, schema, *x).as_deref() == Some(tname.as_str()));
                    Some(match existing {
                        Some(x) => x,
                        None => {
                            let ty = make_type(
                                m,
                                schema,
                                &tc,
                                &tname,
                                w.pt.as_deref(),
                                w.ot.as_deref(),
                                &Shape::Parts(parts.clone()),
                            )?;
                            if let Some(g) = guid(m, schema, ty) {
                                t.created.push(g);
                            }
                            ty
                        }
                    })
                }
                Err(_) => None,
            };
            let shape = match ty {
                Some(x) => Shape::Type(x),
                None => Shape::Parts(parts),
            };
            add_element(m, schema, p, Some((item, shape, None)), t)
        }
        // ZhB-8: cast into the element that `host` names, at the face nearest to `at`
        Kind::Embed => {
            let host = p.get("host").and_then(|x| x.as_str()).ok_or_else(|| ApiErr::from(Refusal::bad("param_missing", "this preset is cast into concrete: \"host\" names the element, \"at\" is a place on it").param("host")))?;
            let host = find_guid(m, host)?;
            let mut q = item.embed.clone();
            for (k, v) in p.as_object().into_iter().flatten().filter(|x| !matches!(x.0.as_str(), "preset" | "host" | "storey" | "mount")) {
                q[k] = v.clone();
            }
            // the words of the palette name a size: a plate of another one is called by its own
            let called = |x: &J| x.get("plate").and_then(J::as_array).filter(|a| a.len() == 3).map(|a| [0, 1].map(|i| format!("{:.0}", a[i].as_f64().unwrap_or(0.0) * 1000.0)).join("\u{d7}"));
            if let (Some(was), Some(is), Some(name)) = (called(&item.embed), called(&q), q["name"].as_str()) {
                q["name"] = json!(name.replace(&was, &is));
            }
            super::ifc_embed::add_embed(m, schema, host, &q, t)?;
            // the concrete has something else in it now: what looks at the change looks at it as well
            t.changed.extend(guid(m, schema, host).filter(|g| !t.changed.contains(g)));
            Ok(())
        }
        // C15.4: a stair is laid out (equal risers, a layout, the norms) and cuts the slab above
        Kind::Stair => super::ifc_stairs::create(m, schema, p, item, t),
        Kind::Linear | Kind::Outline => {
            let shape_json = match item.kind {
                Kind::Linear => json!({"linear": {
                    "start": p.get("start"), "end": p.get("end"),
                    "width": num(p, "width")?.unwrap_or(item.width), "height": num(p, "height")?.unwrap_or(item.height),
                    "base": num(p, "base")?.unwrap_or(item.base)}}),
                Kind::Outline => {
                    json!({"outline": {"points": p.get("points"), "thickness": num(p, "thickness")?.unwrap_or(item.thickness)}})
                }
                _ => json!({"stair": {"start": p.get("start"), "end": p.get("end"),
                    "width": num(p, "width")?.unwrap_or(item.width), "height": num(p, "height")?.unwrap_or(item.height),
                    "steps": p.get("steps").cloned().unwrap_or(json!(item.steps))}}),
            };
            let shape = read_shape(m, schema, &shape_json)?;
            add_element(m, schema, p, Some((item, shape, None)), t)
        }
    }
}

// ------------------------------------------------------------------------------------------------ ports

fn add_port(m: &mut Model, schema: &'static Schema, element: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    if !is_a(m, schema, element, "IfcElement") {
        return Err(bad("a port goes on an element (IfcElement)"));
    }
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let world = ifc::product_world_transform(m, &units, element)
        .map_err(|e| err("model_broken", format!("placement of the element: {e}")))?;
    let pl = attr_ref(m, schema, element, "ObjectPlacement")
        .ok_or_else(|| err("not_supported_for_format", "the element has no placement"))?;
    // `at` and `dir` come in the world; the port is placed relative to the element
    let f = Frame {
        o: world.origin,
        x: world.basis[0],
        y: world.basis[1],
        z: world.basis[2],
    };
    let mut q = p.clone();
    let at = xyz(p.get("at").unwrap_or(&J::Null), "\"at\" (world [x, y, z])")?;
    q["at"] = json!(f.to_local(at));
    let dir = v3_or(p, "dir", UP)?;
    q["dir"] = json!(f.dir_to_local(dir));
    let n = ports_of(m, schema, element).len();
    let spec = read_port(schema, &q, &format!("Port {}", n + 1))?;
    let to_m = units.length_to_metres;
    let mut ops = Vec::new();
    // the port's placement, relative to the element's: the same records as port_ops writes
    let z = super::ifc_edit::unit(spec.dir).unwrap_or(UP);
    let x0 = if z[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { UP };
    let x = super::ifc_edit::unit(sub(x0, mul(z, super::ifc_edit::dot(x0, z)))).unwrap_or([1.0, 0.0, 0.0]);
    ops.push(AuthorOp::Placement {
        relative_to: Some(pl),
        location: [spec.at[0] / to_m, spec.at[1] / to_m, spec.at[2] / to_m],
        axes: Some((z, x)),
    });
    let mut attrs = named(&[
        ("Name", IV::Text(spec.name.clone().into())),
        ("ObjectPlacement", r(0)),
        ("FlowDirection", IV::Enum(spec.flow.clone().into())),
        ("PredefinedType", IV::Enum(spec.kind.clone().into())),
    ]);
    if let Some(st) = &spec.system {
        attrs.push(("SystemType".into(), IV::Enum(st.clone().into())));
    }
    ops.push(AuthorOp::Create {
        type_name: "IfcDistributionPort".into(),
        attributes: attrs,
    });
    let nests = relations_of(m, schema, element, "IfcRelNests", "RelatingObject")?;
    if nests.is_empty() {
        ops.push(AuthorOp::Create {
            type_name: "IfcRelNests".into(),
            attributes: named(&[
                ("RelatingObject", IV::Ref(element)),
                ("RelatedObjects", IV::List(vec![r(1)])),
            ]),
        });
    }
    let ids = batch(m, schema, &ops)?;
    let port = made(&ids, 1)?;
    if let Some(rel) = nests.first() {
        let slot = slot_of(schema, "IfcRelNests", "RelatedObjects")?;
        append_list(m, *rel, slot, port);
    }
    write_props(
        m,
        schema,
        port_size_props(&[port], std::slice::from_ref(&spec), to_m),
        t,
    )?;
    if let Some(g) = guid(m, schema, port) {
        t.created.push(g.clone());
        t.info.insert("port".into(), json!(g));
    }
    Ok(())
}

pub(super) fn check_port(m: &Model, schema: &Schema, id: EntityId, what: &str) -> Result<(), ApiErr> {
    if is_a(m, schema, id, "IfcPort") {
        Ok(())
    } else {
        Err(bad(format!(
            "{what} must be a port (IfcDistributionPort), not {}",
            entity_type(m, id)
        )))
    }
}

/// `IfcRelConnectsPorts` from `a` to `b`, written into `ops` (the ports may be ops of the same batch).
pub(super) fn connect_op(ops: &mut Vec<AuthorOp>, a: IV, b: IV) {
    ops.push(AuthorOp::Create {
        type_name: "IfcRelConnectsPorts".into(),
        attributes: named(&[("RelatingPort", a), ("RelatedPort", b)]),
    });
}

fn connect(m: &mut Model, schema: &'static Schema, a: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    check_port(m, schema, a, "the target")?;
    let to = p
        .get("to")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("params need \"to\" (the GlobalId of the other port)"))?;
    let b = find_guid(m, to)?;
    check_port(m, schema, b, "\"to\"")?;
    if a == b || owner_of_port(m, schema, a).is_some_and(|o| Some(o) == owner_of_port(m, schema, b)) {
        return Err(bad("a port is connected to a port of another element"));
    }
    let replace = p.get("replace").and_then(|x| x.as_bool()).unwrap_or(false);
    let fit = {
        let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
        let (ia, ib) = (port_info(m, schema, &units, a), port_info(m, schema, &units, b));
        let fit = port_fit(ia.key(), ib.key());
        if let PortFit::Incompatible(reason) = fit {
            return Err(incompatible(reason, "to", ia.key(), ib.key(), guid(m, schema, a), guid(m, schema, b)));
        }
        fit
    };
    for x in [a, b] {
        if let Some((mate, rel)) = mate_of(m, schema, x) {
            if !replace {
                let (gx, gm) = (guid(m, schema, x).unwrap_or_default(), guid(m, schema, mate).unwrap_or_default());
                let mut again = p.clone();
                again["replace"] = json!(true);
                return Err(Refusal::bad(
                    "port_taken",
                    format!("port {gx} is connected to {gm} already (pass \"replace\": true, or disconnect it first)"),
                )
                .param("to")
                .details(json!({"port": gx, "connected_to": gm}))
                .fix(json!({"op": "edit", "action": "connect", "target": guid(m, schema, a), "params": again}))
                .fix(json!({"op": "edit", "action": "disconnect", "target": gx}))
                .into());
            }
            let mut gone = Vec::new();
            cascade_remove(m, schema, rel, &mut gone)?;
            t.deleted.extend(gone);
        }
    }
    let mut ops = Vec::new();
    connect_op(&mut ops, IV::Ref(a), IV::Ref(b));
    let ids = batch(m, schema, &ops)?;
    if let Some(g) = guid(m, schema, made(&ids, 0)?) {
        t.created.push(g);
    }
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let (pa, pb) = (port_info(m, schema, &units, a), port_info(m, schema, &units, b));
    let gap = norm(sub(pa.at, pb.at));
    t.info.insert("gap".into(), json!((gap * 1e6).round() / 1e6));
    t.info.insert("fit".into(), json!(fit.word()));
    if fit == PortFit::Adapter {
        t.info.insert(
            "adapter_needed".into(),
            json!({"diameters": [pa.diameter, pb.diameter], "hint": "a transition between the two sizes: add_run with auto_adapter"}),
        );
    }
    if gap > GAP_TOL {
        t.info.insert(
            "warning".into(),
            json!(format!(
                "the ports are {:.3} m apart: the connection is not closed in space",
                gap
            )),
        );
    }
    for o in [pa.owner, pb.owner].into_iter().flatten() {
        if let Some(g) = guid(m, schema, o) {
            t.changed.push(g);
        }
    }
    Ok(())
}

fn disconnect(m: &mut Model, schema: &'static Schema, port: EntityId, t: &mut Touched) -> Result<(), ApiErr> {
    check_port(m, schema, port, "the target")?;
    let mut n = 0;
    while let Some((_, rel)) = mate_of(m, schema, port) {
        let mut gone = Vec::new();
        cascade_remove(m, schema, rel, &mut gone)?;
        t.deleted.extend(gone);
        n += 1;
        if n > 64 {
            break;
        }
    }
    if n == 0 {
        return Err(bad("the port is not connected"));
    }
    t.info.insert("disconnected".into(), json!(n));
    Ok(())
}

/// How far apart two connected ports may be (metres) before `mep_check` and `connect` call it a gap.
pub(super) const GAP_TOL: f64 = 0.005;

// ------------------------------------------------------------------------------------------------ systems

fn add_system(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<EntityId, ApiErr> {
    let name = p
        .get("name")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad("params need \"name\" (the name of the system, e.g. VRF-1)"))?;
    let pt = system_type(schema, p.get("predefined_type").and_then(|x| x.as_str()))?;
    let sys = make_system(
        m,
        schema,
        name,
        pt.as_deref(),
        p.get("long_name").and_then(|x| x.as_str()),
    )?;
    if let Some(g) = guid(m, schema, sys) {
        t.created.push(g.clone());
        t.info.insert("guid".into(), json!(g));
    }
    Ok(sys)
}

/// [`make_system`] for the copy of a storey (C14.7).
pub(super) fn make_system_pub(m: &mut Model, schema: &'static Schema, name: &str, pt: Option<&str>) -> Result<EntityId, ApiErr> {
    make_system(m, schema, name, pt, None)
}

fn make_system(
    m: &mut Model,
    schema: &'static Schema,
    name: &str,
    pt: Option<&str>,
    long: Option<&str>,
) -> Result<EntityId, ApiErr> {
    let mut attrs = named(&[("Name", IV::Text(name.into()))]);
    if let Some(v) = pt {
        attrs.push(("PredefinedType".into(), IV::Enum(v.into())));
    }
    if let Some(v) = long.filter(|v| !v.is_empty()) {
        attrs.push(("LongName".into(), IV::Text(v.into())));
    }
    let mut ops = vec![AuthorOp::Create {
        type_name: "IfcDistributionSystem".into(),
        attributes: attrs,
    }];
    if let Some(b) = super::ifc_author::first_of(m, "IFCBUILDING") {
        ops.push(AuthorOp::Create {
            type_name: "IfcRelServicesBuildings".into(),
            attributes: named(&[
                ("RelatingSystem", r(0)),
                ("RelatedBuildings", IV::List(vec![IV::Ref(b)])),
            ]),
        });
    }
    let ids = batch(m, schema, &ops)?;
    made(&ids, 0)
}

/// Put `elements` into (or out of) the system `sys`.
pub(super) fn set_membership(
    m: &mut Model,
    schema: &'static Schema,
    sys: EntityId,
    elements: &[EntityId],
    join: bool,
    t: &mut Touched,
) -> Result<usize, ApiErr> {
    let rels = relations_of(m, schema, sys, "IfcRelAssignsToGroup", "RelatingGroup")?;
    let slot = slot_of(schema, "IfcRelAssignsToGroup", "RelatedObjects")?;
    let mut changed = 0;
    if join {
        let fresh: Vec<EntityId> = elements
            .iter()
            .copied()
            .filter(|e| !systems_of(m, schema, *e).contains(&sys))
            .collect();
        if fresh.is_empty() {
            return Ok(0);
        }
        match rels.first() {
            Some(rel) => {
                for e in &fresh {
                    append_list(m, *rel, slot, *e);
                }
            }
            None => {
                let ops = vec![AuthorOp::Create {
                    type_name: "IfcRelAssignsToGroup".into(),
                    attributes: named(&[
                        ("RelatedObjects", IV::List(fresh.iter().map(|e| IV::Ref(*e)).collect())),
                        ("RelatingGroup", IV::Ref(sys)),
                    ]),
                }];
                let ids = batch(m, schema, &ops)?;
                if let Some(g) = guid(m, schema, made(&ids, 0)?) {
                    t.created.push(g);
                }
            }
        }
        changed = fresh.len();
    } else {
        for rel in rels {
            for e in elements {
                if m.contains(rel) && leave_list(m, schema, rel, slot, *e) {
                    changed += 1;
                }
            }
            // a relationship left without members goes
            if m.contains(rel) && attr_refs(m, schema, rel, "RelatedObjects").is_empty() {
                let mut gone = Vec::new();
                cascade_remove(m, schema, rel, &mut gone)?;
            }
        }
    }
    Ok(changed)
}

fn assign(
    m: &mut Model,
    schema: &'static Schema,
    sys: EntityId,
    p: &J,
    join: bool,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    if !is_a(m, schema, sys, "IfcSystem") {
        return Err(bad("the target must be a system (IfcSystem, made by add_system)"));
    }
    let list: Vec<&str> = match p.get("elements") {
        Some(J::Array(a)) => a.iter().filter_map(|x| x.as_str()).collect(),
        Some(J::String(s)) => vec![s.as_str()],
        _ => return Err(bad("params need \"elements\": [GlobalId, ...]")),
    };
    if list.is_empty() || list.len() > 10_000 {
        return Err(bad("\"elements\" takes 1..10000 GlobalIds"));
    }
    let mut ids = Vec::new();
    for g in list {
        let id = find_guid(m, g)?;
        if !is_a(m, schema, id, "IfcProduct") {
            return Err(bad(format!("{g} is not an element")));
        }
        ids.push(id);
    }
    let n = set_membership(m, schema, sys, &ids, join, t)?;
    t.info.insert(if join { "joined" } else { "left" }.into(), json!(n));
    Ok(())
}

/// The systems a new element (or run) joins. `system` in the request: a GlobalId, or `false` for none. Without it,
/// for each type of system its ports carry: the one system of that type the model has, a new one when it has
/// none (named after the type), none when it has several (the reply says so in `system_ambiguous`).
fn join_systems(
    m: &mut Model,
    schema: &'static Schema,
    elements: &[EntityId],
    p: &J,
    types: &[String],
    t: &mut Touched,
) -> Result<(), ApiErr> {
    let mut joined: Vec<String> = Vec::new();
    match p.get("system") {
        Some(J::Bool(false)) => return Ok(()),
        Some(J::String(g)) if !g.is_empty() => {
            let sys = find_guid(m, g)?;
            if !is_a(m, schema, sys, "IfcSystem") {
                return Err(bad("\"system\" must name a system (add_system)"));
            }
            set_membership(m, schema, sys, elements, true, t)?;
            joined.extend(guid(m, schema, sys));
        }
        _ => {
            let mut seen: Vec<&String> = Vec::new();
            let mut ambiguous = Vec::new();
            for ty in types {
                if seen.contains(&ty) {
                    continue;
                }
                seen.push(ty);
                let of_type: Vec<EntityId> = all_systems(m, schema)
                    .into_iter()
                    .filter(|s| attr_enum(m, schema, *s, "PredefinedType").as_deref() == Some(ty.as_str()))
                    .collect();
                let sys = match of_type.as_slice() {
                    [] => {
                        let s = make_system(m, schema, &format!("{} 1", system_label(ty)), Some(ty), None)?;
                        if let Some(g) = guid(m, schema, s) {
                            t.created.push(g);
                        }
                        s
                    }
                    [one] => *one,
                    _ => {
                        ambiguous.push(ty.clone());
                        continue;
                    }
                };
                set_membership(m, schema, sys, elements, true, t)?;
                joined.extend(guid(m, schema, sys));
            }
            if !ambiguous.is_empty() {
                t.info.insert("system_ambiguous".into(), json!(ambiguous));
            }
        }
    }
    if !joined.is_empty() {
        t.info.insert("systems".into(), json!(joined));
    }
    Ok(())
}

/// A readable name for a new system of type `ty`.
fn system_label(ty: &str) -> &str {
    match ty {
        "REFRIGERATION" => "Refrigerant",
        "DOMESTICCOLDWATER" => "Cold water",
        "DOMESTICHOTWATER" => "Hot water",
        "SEWAGE" => "Sewage",
        "DRAINAGE" => "Drainage",
        "VENTILATION" => "Supply air",
        "EXHAUST" => "Exhaust air",
        "AIRCONDITIONING" => "Air conditioning",
        "ELECTRICAL" => "Electrical",
        "HEATING" => "Heating",
        other => other,
    }
}

// ------------------------------------------------------------------------------------------------ runs

/// The classes of a run of `kind`: segment, fitting, port kind, segment PredefinedType.
fn run_classes(kind: &str, s: Section) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    Some(match kind {
        "pipe" => ("IfcPipeSegment", "IfcPipeFitting", "PIPE", "RIGIDSEGMENT"),
        "duct" => ("IfcDuctSegment", "IfcDuctFitting", "DUCT", "RIGIDSEGMENT"),
        "cable_tray" => (
            "IfcCableCarrierSegment",
            "IfcCableCarrierFitting",
            "CABLECARRIER",
            "CABLETRAYSEGMENT",
        ),
        "conduit" => (
            "IfcCableCarrierSegment",
            "IfcCableCarrierFitting",
            "CABLECARRIER",
            "CONDUITSEGMENT",
        ),
        "auto" => match s {
            Section::Circle(_) => ("IfcPipeSegment", "IfcPipeFitting", "PIPE", "RIGIDSEGMENT"),
            Section::Rect(..) => ("IfcDuctSegment", "IfcDuctFitting", "DUCT", "RIGIDSEGMENT"),
        },
        _ => return None,
    })
}

/// A free port near `at` (within `within` metres) of the given kind and system type: of `element` when it is given,
/// else of any element but `skip`. The nearest wins; a port of the same system type wins over one of another.
fn free_port_near(
    m: &Model,
    schema: &Schema,
    units: &ifc::geometry::units::UnitScale,
    at: V3,
    within: f64,
    kind: &str,
    system: Option<&str>,
    element: Option<EntityId>,
    skip: &HashSet<EntityId>,
) -> Option<PortInfo> {
    let candidates: Vec<EntityId> = match element {
        Some(e) => ports_of(m, schema, e),
        None => m.ids_of_type("IFCDISTRIBUTIONPORT").to_vec(),
    };
    let mut best: Option<(f64, PortInfo)> = None;
    for c in candidates {
        let info = port_info(m, schema, units, c);
        if info.mate.is_some()
            || info.owner.is_some_and(|o| skip.contains(&o))
            || info.kind.as_deref().is_some_and(|k| k != kind)
        {
            continue;
        }
        let d = norm(sub(info.at, at));
        if !d.is_finite() || (element.is_none() && d > within) {
            continue;
        }
        let other_system = match (system, info.system_type.as_deref()) {
            (Some(a), Some(b)) => a != b,
            _ => false,
        };
        let score = d + if other_system { 1000.0 } else { 0.0 };
        if best.as_ref().is_none_or(|(s, _)| score < *s) {
            best = Some((score, info));
        }
    }
    best.map(|x| x.1)
}

/// `add_run`, and `add_preset` of a run preset.
pub(super) fn add_run(
    m: &mut Model,
    schema: &'static Schema,
    p: &J,
    preset: Option<&Item>,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    let section = match p.get("profile").filter(|v| !v.is_null()) {
        Some(v) => {
            Section::from_json(v).ok_or_else(|| bad("\"profile\" is {\"circle\": d} or {\"rect\": [w, h]} (metres)"))?
        }
        None => match (
            preset.and_then(|i| i.profile),
            num(p, "diameter")?,
            num(p, "width")?,
            num(p, "height")?,
        ) {
            (_, Some(d), _, _) => Section::Circle(positive(d, "\"diameter\"")?),
            (_, None, Some(w), Some(h)) => Section::Rect(positive(w, "\"width\"")?, positive(h, "\"height\"")?),
            (Some(Section::Rect(w0, h0)), None, w, h) => Section::Rect(w.unwrap_or(w0), h.unwrap_or(h0)),
            (Some(s), None, _, _) => s,
            (None, None, _, _) => {
                return Err(bad(
                    "params need \"profile\": {\"circle\": d} or {\"rect\": [w, h]} (metres)",
                ))
            }
        },
    };
    let kind = p.get("kind").and_then(|x| x.as_str()).unwrap_or("auto");
    let (seg_default, fit_default, port_default, pt_default) =
        run_classes(kind, section).ok_or_else(|| bad("\"kind\" is pipe, duct, cable_tray, conduit or auto"))?;
    let class_in = p
        .get("class")
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .or_else(|| preset.map(|i| i.class.clone()))
        .unwrap_or_else(|| seg_default.to_string());
    let seg_class = element_class(schema, &class_in)?;
    let fit_in = p
        .get("fitting_class")
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .or_else(|| preset.and_then(|i| i.fitting.clone()))
        .unwrap_or_else(|| fit_default.to_string());
    let fit_class = element_class(schema, &fit_in)?;
    let port_kind = preset.and_then(|i| i.port_kind.clone()).unwrap_or_else(|| {
        if seg_class.starts_with("IfcDuct") {
            "DUCT".into()
        } else if seg_class.starts_with("IfcCable") {
            "CABLECARRIER".into()
        } else {
            port_default.into()
        }
    });
    let pt_in = p
        .get("predefined_type")
        .and_then(|x| x.as_str())
        .map(str::to_string)
        .or_else(|| preset.and_then(|i| i.predefined_type.clone()))
        .or_else(|| (seg_class == seg_default).then(|| pt_default.to_string()));
    // a PredefinedType the request names must fit the class; the preset's (or the kind's) is dropped when it does not
    let seg_pt = match p.get("predefined_type").and_then(|x| x.as_str()) {
        Some(v) => predefined(schema, &seg_class, Some(v), None)?,
        None => predefined(schema, &seg_class, pt_in.as_deref(), None).unwrap_or(None),
    };
    let fit_pt = predefined(schema, &fit_class, Some("BEND"), None).ok().flatten();
    let sys_type = system_type(
        schema,
        p.get("system_type")
            .and_then(|x| x.as_str())
            .or(preset.and_then(|i| i.system.as_deref())),
    )?;
    let slope = num(p, "slope")?.unwrap_or(preset.map(|i| i.slope).unwrap_or(0.0));
    if !(0.0..=1.0).contains(&slope) {
        return Err(bad("\"slope\" is a fall of 0..1 metre per metre (0.02 = 2 %)"));
    }
    let bend_radius = num(p, "bend_radius")?.filter(|r| *r > 0.0);
    let snap = num(p, "snap")?.unwrap_or(0.0).max(0.0);
    let s = site(m, schema, p, "storey", false)?;
    let z_run = floor_z(&s, p, preset.map(|i| i.elevation).unwrap_or(0.0))?;
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;

    // the path: points of the request ([x, y] at the height of the run), between the ports it starts and ends at
    let mut path: Vec<V3> = match p.get("path") {
        None | Some(J::Null) => Vec::new(),
        Some(J::Array(a)) => a
            .iter()
            .map(|v| {
                if v.as_array().map(Vec::len) == Some(2) {
                    xy(v, "a point of \"path\"").map(|q| [q[0], q[1], z_run])
                } else {
                    xyz(v, "a point of \"path\"")
                }
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(bad("\"path\" is a list of [x, y] or [x, y, z] points (metres)")),
    };
    if path.len() > 10_000 {
        return Err(bad("\"path\": at most 10000 points"));
    }
    let named_port = |m: &Model, key: &str| -> Result<Option<PortInfo>, ApiErr> {
        match p.get(key).and_then(|x| x.as_str()) {
            Some(g) => {
                let id = find_guid(m, g)?;
                check_port(m, schema, id, &format!("\"{key}\""))?;
                let info = port_info(m, schema, &units, id);
                if info.mate.is_some() {
                    return Err(Refusal::bad("port_taken", format!("\"{key}\": that port is connected already"))
                        .param(key)
                        .fix(json!({"op": "edit", "action": "disconnect", "target": g}))
                        .into());
                }
                Ok(Some(info))
            }
            None => Ok(None),
        }
    };
    let none = HashSet::new();
    let element_port = |m: &Model, key: &str, near: Option<V3>| -> Result<Option<PortInfo>, ApiErr> {
        match p.get(key).and_then(|x| x.as_str()) {
            Some(g) => {
                let e = find_guid(m, g)?;
                let near = near.unwrap_or([0.0; 3]);
                free_port_near(
                    m,
                    schema,
                    &units,
                    near,
                    f64::INFINITY,
                    &port_kind,
                    sys_type.as_deref(),
                    Some(e),
                    &none,
                )
                .map(Some)
                .ok_or_else(|| {
                    bad(format!(
                        "\"{key}\": the element has no free {} port",
                        port_kind.to_ascii_lowercase()
                    ))
                })
            }
            None => Ok(None),
        }
    };
    let mut from = named_port(m, "from")?;
    if from.is_none() {
        from = element_port(m, "from_element", path.first().copied())?;
    }
    let mut to = named_port(m, "to")?;
    if to.is_none() {
        to = element_port(m, "to_element", path.last().copied())?;
    }
    if from.is_none() && snap > 0.0 {
        if let Some(first) = path.first() {
            from = free_port_near(
                m,
                schema,
                &units,
                *first,
                snap,
                &port_kind,
                sys_type.as_deref(),
                None,
                &none,
            );
        }
    }
    if to.is_none() && snap > 0.0 {
        if let Some(last) = path.last() {
            let skip: HashSet<EntityId> = from.as_ref().and_then(|f| f.owner).into_iter().collect();
            to = free_port_near(
                m,
                schema,
                &units,
                *last,
                snap,
                &port_kind,
                sys_type.as_deref(),
                None,
                &skip,
            )
            .filter(|x| from.as_ref().is_none_or(|f| f.id != x.id));
        }
    }
    // C12.10: the run flows away from a port that gives (SOURCE) and into one that takes (SINK); each end is judged
    // against the port it joins, and a different round size gets a transition (auto_adapter) or a warning
    let reversed = from.as_ref().is_some_and(|f| f.flow.as_deref() == Some("SINK"))
        || (from.as_ref().is_none_or(|f| f.flow.as_deref() != Some("SOURCE"))
            && to.as_ref().is_some_and(|e| e.flow.as_deref() == Some("SOURCE")));
    let (start_flow, end_flow) = if reversed { ("SOURCE", "SINK") } else { ("SINK", "SOURCE") };
    let run_d = match section {
        Section::Circle(d) => Some(d),
        Section::Rect(..) => None,
    };
    let auto_adapter = p.get("auto_adapter").and_then(|x| x.as_bool()).unwrap_or(false);
    let own = |flow: &'static str| PortKey {
        kind: Some(port_kind.as_str()),
        flow: Some(flow),
        system: sys_type.as_deref(),
        diameter: run_d,
    };
    // per end: (port diameter, transition length) of a transition to put in
    let mut adapters: [Option<(f64, f64)>; 2] = [None, None];
    let mut adapter_needed: Vec<J> = Vec::new();
    for (i, (end, flow, key)) in [(&from, start_flow, "from"), (&to, end_flow, "to")].into_iter().enumerate() {
        let Some(e) = end else { continue };
        match port_fit(e.key(), own(flow)) {
            PortFit::Incompatible(reason) => {
                return Err(incompatible(reason, key, e.key(), own(flow), guid(m, schema, e.id), None));
            }
            PortFit::Adapter => {
                let (pd, rd) = (e.diameter.unwrap_or(0.0), run_d.unwrap_or(0.0));
                if auto_adapter {
                    adapters[i] = Some((pd, transition_length(pd, rd)));
                } else {
                    adapter_needed.push(json!({"end": key, "port": guid(m, schema, e.id), "diameters": [pd, rd]}));
                }
            }
            PortFit::Match | PortFit::Unknown => {}
        }
    }
    // with a transition the run itself starts (ends) where the transition meets it, out along the port
    let start_at = from.as_ref().map(|f| match adapters[0] {
        Some((_, lt)) => add(f.at, mul(f.dir, lt)),
        None => f.at,
    });
    let end_at = to.as_ref().map(|e| match adapters[1] {
        Some((_, lt)) => add(e.at, mul(e.dir, lt)),
        None => e.at,
    });
    // the heights of the points are those of the pipe, no upright piece is put between
    let mut as_given = p.get("as_given").and_then(|x| x.as_bool()).unwrap_or(false);
    // two ports and no way between them: where the straight way is not free, one is looked for
    let mut found: Option<J> = None;
    let taste = p.get("route").and_then(|x| x.as_str()).unwrap_or("auto");
    if !["auto", "straight", "short", "few_bends", "along_walls"].contains(&taste) {
        return Err(Refusal::bad("param_bad_value", format!("\"route\" is auto, straight, short, few_bends or along_walls, not {taste}")).param("route").into());
    }
    if let (true, false, "auto" | "short" | "few_bends" | "along_walls", Some(f), Some(e)) = (path.is_empty(), as_given, taste, &from, &to) {
        let (mut a, mut b) = (f.clone(), e.clone());
        a.at = start_at.unwrap_or(f.at);
        b.at = end_at.unwrap_or(e.at);
        let want = super::ifc_route::Run::of(sys_type.as_deref(), section.across(), bend_radius, slope, f.flow.as_deref() != Some("SINK"));
        if taste != "auto" || !super::ifc_route::straight_is_free(m, schema, &a, &b, want.half) {
            let ways = super::ifc_route::find(m, schema, &a, &b, want, Some(if taste == "auto" { "short" } else { taste })).map_err(|x| ApiErr::from(super::ifc_route::refusal(m, schema, x)))?;
            if let Some(w) = ways.first() {
                path = w.path[1..w.path.len() - 1].to_vec();
                found = Some(super::ifc_route::way_json(m, schema, w));
                as_given = true;
            }
        }
    }
    // a snapped end replaces the point it was found at; a named one goes before (after) the points
    if let Some(f) = &from {
        if snap > 0.0
            && path.first().is_some_and(|q| norm(sub(*q, f.at)) <= snap)
            && p.get("from").is_none()
            && p.get("from_element").is_none()
        {
            path.remove(0);
        }
        // up or down to the height of the next point first, then along: pipes leave a port straight
        let a0 = start_at.unwrap_or(f.at);
        if let Some(next) = path.first().filter(|_| !as_given) {
            if (next[2] - a0[2]).abs() > 1e-4 && (next[0] - a0[0]).hypot(next[1] - a0[1]) > 1e-4 {
                path.insert(0, [a0[0], a0[1], next[2]]);
            }
        }
        path.insert(0, a0);
    }
    if let Some(e) = &to {
        if snap > 0.0
            && path.last().is_some_and(|q| norm(sub(*q, e.at)) <= snap)
            && p.get("to").is_none()
            && p.get("to_element").is_none()
        {
            path.pop();
        }
        let b0 = end_at.unwrap_or(e.at);
        if let Some(prev) = path.last().filter(|_| !as_given) {
            if (prev[2] - b0[2]).abs() > 1e-4 && (prev[0] - b0[0]).hypot(prev[1] - b0[1]) > 1e-4 {
                path.push([b0[0], b0[1], prev[2]]);
            }
        }
        path.push(b0);
    }
    if path.len() < 2 {
        return Err(bad(
            "a run needs two points at least: \"path\", or a start port (from, from_element) and an end",
        ));
    }
    // C12.12: along a wall: the points go off its face by half the run and the gap of the system
    let mut wall_host: Option<(EntityId, f64)> = None;
    if let Some(wg) = p.get("wall").and_then(|x| x.as_str()) {
        let wall = find_guid(m, wg)?;
        let half = match section {
            Section::Circle(d) => d / 2.0,
            Section::Rect(w, _) => w / 2.0,
        };
        // the ends at ports stay where the ports are
        let (lo, hi) = (usize::from(from.is_some()), path.len() - usize::from(to.is_some()));
        let (moved, off) = super::ifc_mount::along_wall(m, schema, wall, &path[lo..hi], half, sys_type.as_deref())?;
        path.splice(lo..hi, moved);
        wall_host = Some((wall, off));
    }
    let path = if found.is_some() { path } else { with_slope(&path, slope) };
    // C12.11: the bends the system has; a smaller turn than the joint holds is a joint without a bend
    let path = match sys_type.as_deref().and_then(super::ifc_palette::system_rules) {
        Some(r) => bends_of_system(&path, r)?,
        None => path,
    };
    let layout = lay_out(&path, section, bend_radius).map_err(|msg| run_refusal(&path, msg))?;
    if layout.pieces.len() + layout.bends.len() > 2_000 {
        return Err(bad("the run would have more than 2000 pieces"));
    }

    // the records: every piece and bend an element with two ports; neighbours connected
    let base_name = p
        .get("name")
        .and_then(|x| x.as_str())
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .or_else(|| preset.map(|i| i.label_en.clone()))
        .unwrap_or_else(|| seg_class.trim_start_matches("Ifc").to_string());
    let run_id = format!(
        "run-{:08x}",
        ifc::fresh_seed().map_err(|e| err("internal", format!("no random source: {e}")))? as u32
    );
    let mut ops: Vec<AuthorOp> = Vec::new();
    // (product op, element kind, ports [start op, end op])
    let mut parts: Vec<(usize, bool, [usize; 2])> = Vec::new();
    let mut port_specs: Vec<PortSpec> = Vec::new();
    let spec = |name: &str, at: V3, dir: V3, flow: &str| PortSpec {
        name: name.into(),
        at,
        dir,
        flow: flow.into(),
        kind: port_kind.clone(),
        system: sys_type.clone(),
        diameter: match section {
            Section::Circle(d) => Some(d),
            Section::Rect(..) => None,
        },
    };
    let n_pieces = layout.pieces.len();
    for i in 0..n_pieces {
        let pc = &layout.pieces[i];
        let len = pc.length();
        if len > 1e-5 {
            let f = Frame::new(pc.a, pc.dir(), pc.x);
            let pl = placement(&mut ops, &s, f.o, f.x, f.z, s.placement)?;
            let label = if n_pieces > 1 {
                format!("{base_name} {}", i + 1)
            } else {
                base_name.clone()
            };
            let prod = product(&mut ops, schema, &s, &seg_class, &label, seg_pt.as_deref(), None, pl);
            let items = {
                let mut o = Ops {
                    ops: &mut ops,
                    to_m: s.to_m,
                };
                let prof = o.profile(section);
                vec![o.extrusion(prof, [0.0; 3], UP, [1.0, 0.0, 0.0], len)]
            };
            Ops {
                ops: &mut ops,
                to_m: s.to_m,
            }
            .body(s.context, &items, prod);
            let specs = [
                spec("Start", [0.0; 3], [0.0, 0.0, -1.0], start_flow),
                spec("End", [0.0, 0.0, len], UP, end_flow),
            ];
            let ports = port_ops(&mut ops, &s, prod, pl, &specs);
            port_specs.extend(specs);
            parts.push((prod, false, [ports[0], ports[1]]));
        }
        if let Some(b) = layout.bends.get(i) {
            let f = Frame::new(b.t1, b.u_in, b.x);
            let pl = placement(&mut ops, &s, f.o, f.x, f.z, s.placement)?;
            let prod = product(
                &mut ops,
                schema,
                &s,
                &fit_class,
                &format!("{base_name} bend {}", i + 1),
                fit_pt.as_deref(),
                None,
                pl,
            );
            let (v, tri) = bend_mesh(b, section);
            let local: Vec<V3> = v.iter().map(|q| f.to_local(*q)).collect();
            let items = vec![Ops {
                ops: &mut ops,
                to_m: s.to_m,
            }
            .mesh(&local, &tri, true)];
            Ops {
                ops: &mut ops,
                to_m: s.to_m,
            }
            .body(s.context, &items, prod);
            let end = f.to_local(b.t2);
            let specs = [
                spec("Start", [0.0; 3], [0.0, 0.0, -1.0], start_flow),
                spec("End", end, f.dir_to_local(b.u_out), end_flow),
            ];
            let ports = port_ops(&mut ops, &s, prod, pl, &specs);
            port_specs.extend(specs);
            parts.push((prod, true, [ports[0], ports[1]]));
        }
    }
    // the transitions (C12.10): a cone from the size of the port to the size of the run, between them
    let trans_pt = predefined(schema, &fit_class, Some("TRANSITION"), None).ok().flatten();
    for (i, end) in [(0usize, &from), (1usize, &to)] {
        let (Some(e), Some((pd, lt))) = (end, adapters[i]) else { continue };
        let rd = run_d.unwrap_or(pd);
        // from the port outwards: at the start of the run the port end is the start of the transition
        let (o, z, d0, d1) = if i == 0 { (e.at, e.dir, pd, rd) } else { (add(e.at, mul(e.dir, lt)), mul(e.dir, -1.0), rd, pd) };
        let f = Frame::new(o, z, horizontal_across(z));
        let pl = placement(&mut ops, &s, f.o, f.x, f.z, s.placement)?;
        let label = format!("{base_name} transition {:.0}/{:.0}", d0 * 1000.0, d1 * 1000.0);
        let prod = product(&mut ops, schema, &s, &fit_class, &label, trans_pt.as_deref(), None, pl);
        let (v, tri) = frustum_mesh(d0, d1, lt);
        let items = vec![Ops { ops: &mut ops, to_m: s.to_m }.mesh(&v, &tri, true)];
        Ops { ops: &mut ops, to_m: s.to_m }.body(s.context, &items, prod);
        let mut specs = [
            spec("Start", [0.0; 3], [0.0, 0.0, -1.0], start_flow),
            spec("End", [0.0, 0.0, lt], UP, end_flow),
        ];
        specs[0].diameter = Some(d0);
        specs[1].diameter = Some(d1);
        let ports = port_ops(&mut ops, &s, prod, pl, &specs);
        let part = (prod, true, [ports[0], ports[1]]);
        if i == 0 {
            parts.insert(0, part);
            port_specs.splice(0..0, specs);
        } else {
            parts.push(part);
            port_specs.extend(specs);
        }
    }
    for w in parts.windows(2) {
        connect_op(&mut ops, r(w[0].2[1]), r(w[1].2[0]));
    }
    if let (Some(f), Some(first)) = (&from, parts.first()) {
        connect_op(&mut ops, IV::Ref(f.id), r(first.2[0]));
    }
    if let (Some(e), Some(last)) = (&to, parts.last()) {
        connect_op(&mut ops, r(last.2[1]), IV::Ref(e.id));
    }
    let ids = batch(m, schema, &ops)?;

    // properties: the size of every port, and of every segment and bend
    let elements: Vec<EntityId> = parts.iter().map(|x| made(&ids, x.0)).collect::<Result<_, _>>()?;
    let ports: Vec<EntityId> = parts
        .iter()
        .flat_map(|x| x.2)
        .map(|op| made(&ids, op))
        .collect::<Result<_, _>>()?;
    let mut props = port_size_props(&ports, &port_specs, s.to_m);
    let section_text = match section {
        Section::Circle(d) => format!("D{:.1} mm", d * 1000.0),
        Section::Rect(w, h) => format!("{:.0}x{:.0} mm", w * 1000.0, h * 1000.0),
    };
    for e in &elements {
        props.push((*e, MEP_SET.into(), "Run".into(), json!(run_id), Some("IFCLABEL")));
        props.push((
            *e,
            MEP_SET.into(),
            "Section".into(),
            json!(section_text),
            Some("IFCLABEL"),
        ));
        match section {
            Section::Circle(d) => props.push((
                *e,
                MEP_SET.into(),
                "NominalDiameter".into(),
                json!(d / s.to_m),
                Some("IFCPOSITIVELENGTHMEASURE"),
            )),
            Section::Rect(w, h) => {
                props.push((
                    *e,
                    MEP_SET.into(),
                    "NominalWidth".into(),
                    json!(w / s.to_m),
                    Some("IFCPOSITIVELENGTHMEASURE"),
                ));
                props.push((
                    *e,
                    MEP_SET.into(),
                    "NominalHeight".into(),
                    json!(h / s.to_m),
                    Some("IFCPOSITIVELENGTHMEASURE"),
                ));
            }
        }
    }
    write_props(m, schema, props, t)?;
    let guids: Vec<String> = elements.iter().filter_map(|e| guid(m, schema, *e)).collect();
    if let Some(first) = guids.first() {
        t.info.insert("guid".into(), json!(first));
        t.info.insert("new_guid".into(), json!(first));
    }
    t.created.extend(guids.iter().cloned());
    for x in &ports {
        if let Some(g) = guid(m, schema, *x) {
            t.created.push(g);
        }
    }
    if let Some((wall, off)) = wall_host {
        let seg_ids: Vec<EntityId> = elements.iter().copied().filter(|e| is_a(m, schema, *e, "IfcFlowSegment") || is_a(m, schema, *e, "IfcPipeSegment") || is_a(m, schema, *e, "IfcDuctSegment") || is_a(m, schema, *e, "IfcCableCarrierSegment")).collect();
        let n = super::ifc_mount::mark_along(m, schema, wall, &seg_ids, off, t)?;
        t.info.insert("along_wall".into(), json!(n));
    }
    let segs = parts.iter().filter(|x| !x.1).count();
    t.info.insert("segments".into(), json!(segs));
    t.info.insert("fittings".into(), json!(parts.len() - segs));
    t.info.insert("elements".into(), json!(guids));
    t.info
        .insert("length".into(), json!((layout.length() * 1000.0).round() / 1000.0));
    t.info.insert("run".into(), json!(run_id));
    let transitions = adapters.iter().filter(|a| a.is_some()).count();
    if transitions > 0 {
        t.info.insert("transitions".into(), json!(transitions));
    }
    if !adapter_needed.is_empty() {
        t.info.insert("adapter_needed".into(), json!(adapter_needed));
    }
    if let Some(w) = found {
        t.info.insert("route".into(), w);
    }
    let no_room = bends_without_room(&layout, section, sys_type.as_deref());
    if !no_room.is_empty() {
        t.info.insert("bends_without_room".into(), json!(no_room));
    }
    let r6 = |x: f64| (x * 1e6).round() / 1e6;
    t.info.insert(
        "path".into(),
        json!(layout
            .points
            .iter()
            .map(|q| [r6(q[0]), r6(q[1]), r6(q[2])])
            .collect::<Vec<_>>()),
    );
    t.info.insert("class".into(), json!(seg_class));
    let end_port = |x: Option<&PortInfo>, own: Option<EntityId>| -> J {
        match x {
            Some(pi) => json!({"connected_to": guid(m, schema, pi.id)}),
            None => json!({"free": own.and_then(|o| guid(m, schema, o))}),
        }
    };
    t.info
        .insert("start".into(), end_port(from.as_ref(), ports.first().copied()));
    t.info
        .insert("end".into(), end_port(to.as_ref(), ports.last().copied()));
    for o in [from.as_ref(), to.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(|x| x.owner)
    {
        if let Some(g) = guid(m, schema, o) {
            t.changed.push(g);
        }
    }
    let types: Vec<String> = sys_type.into_iter().collect();
    join_systems(m, schema, &elements, p, &types, t)
}

// ------------------------------------------------------------------------------------------------ delete

/// What goes with an element that is deleted: its ports (their connections go with them).
pub(super) fn dependants(m: &Model, schema: &Schema, element: EntityId) -> Vec<EntityId> {
    ports_of(m, schema, element)
}

// ------------------------------------------------------------------------------------------------ read operations

/// `ports {guid}`: the ports of an element (or the port itself), where they are and what they are connected to.
pub(super) fn op_ports(m: &Model, schema: &Schema, id: EntityId) -> Result<J, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let list = if is_a(m, schema, id, "IfcPort") {
        vec![id]
    } else {
        ports_of(m, schema, id)
    };
    let infos: Vec<PortInfo> = list.iter().map(|x| port_info(m, schema, &units, *x)).collect();
    Ok(json!({
        "element": guid(m, schema, id),
        "total": infos.len(),
        "free": infos.iter().filter(|x| x.mate.is_none()).count(),
        "ports": infos.iter().map(|x| port_json(m, schema, x)).collect::<Vec<_>>(),
        "systems": systems_of(m, schema, id).into_iter().filter_map(|s| guid(m, schema, s)).collect::<Vec<_>>(),
    }))
}

/// `trace {guid, limit?}`: the elements reached from an element through connected ports, nearest first, with the
/// ends left open and the length of the segments by class.
pub(super) fn op_trace(m: &Model, schema: &Schema, start: EntityId, limit: usize) -> Result<J, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let start = if is_a(m, schema, start, "IfcPort") {
        owner_of_port(m, schema, start).unwrap_or(start)
    } else {
        start
    };
    let mut seen: HashSet<EntityId> = HashSet::from([start]);
    let mut order = Vec::new();
    let mut queue = VecDeque::from([(start, 0usize)]);
    let mut open: Vec<J> = Vec::new();
    let mut length: BTreeMap<String, f64> = BTreeMap::new();
    let mut truncated = false;
    while let Some((e, depth)) = queue.pop_front() {
        if order.len() >= limit {
            truncated = true;
            break;
        }
        let class = m
            .get(e)
            .map(|x| {
                schema
                    .entity(&x.type_name)
                    .map(|d| d.name.clone())
                    .unwrap_or_else(|| x.type_name.to_string())
            })
            .unwrap_or_default();
        let ports = ports_of(m, schema, e);
        if class.ends_with("Segment") && ports.len() == 2 {
            let (a, b) = (
                port_info(m, schema, &units, ports[0]).at,
                port_info(m, schema, &units, ports[1]).at,
            );
            let l = norm(sub(a, b));
            if l.is_finite() {
                *length.entry(class.clone()).or_default() += l;
            }
        }
        order.push(json!({"guid": guid(m, schema, e), "class": class, "name": name_of(m, schema, e), "depth": depth}));
        for port in ports {
            match mate_of(m, schema, port).and_then(|(mate, _)| owner_of_port(m, schema, mate)) {
                Some(next) => {
                    if seen.insert(next) {
                        queue.push_back((next, depth + 1));
                    }
                }
                None => open.push(port_json(m, schema, &port_info(m, schema, &units, port))),
            }
        }
    }
    let systems: HashSet<String> = order
        .iter()
        .filter_map(|x| x["guid"].as_str())
        .filter_map(|g| find_guid(m, g).ok())
        .flat_map(|e| systems_of(m, schema, e))
        .filter_map(|s| guid(m, schema, s))
        .collect();
    let mut systems: Vec<String> = systems.into_iter().collect();
    systems.sort();
    Ok(json!({
        "start": guid(m, schema, start),
        "total": order.len(),
        "truncated": truncated,
        "elements": order,
        "open_ports": open,
        "length_by_class": length.iter().map(|(k, v)| (k.clone(), json!((v * 1000.0).round() / 1000.0))).collect::<Map<_, _>>(),
        "systems": systems,
    }))
}

/// `storeys`: every storey with the height of its floor in the world (metres), lowest first: what `storey` and
/// `elevation` of the authoring actions refer to.
pub(super) fn op_storeys(m: &Model, schema: &Schema) -> Result<J, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let mut list: Vec<(f64, J)> = m
        .ids_of_type("IFCBUILDINGSTOREY")
        .iter()
        .map(|s| {
            let z = ifc::product_world_transform(m, &units, *s)
                .map(|t| t.origin[2])
                .unwrap_or(0.0);
            (
                z,
                json!({"guid": guid(m, schema, *s), "name": name_of(m, schema, *s), "z": (z * 1e6).round() / 1e6}),
            )
        })
        .collect();
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(json!({"total": list.len(), "storeys": list.into_iter().map(|x| x.1).collect::<Vec<_>>()}))
}

/// `systems {members?}`: every system with its type and how many elements it has (and their GlobalIds, at most
/// 5000 a system, with `members: true`).
pub(super) fn op_systems(m: &Model, schema: &Schema, members: bool) -> J {
    let items: Vec<J> = all_systems(m, schema)
        .into_iter()
        .map(|s| {
            let all: Vec<EntityId> = relations_of(m, schema, s, "IfcRelAssignsToGroup", "RelatingGroup")
                .unwrap_or_default()
                .into_iter()
                .flat_map(|rel| attr_refs(m, schema, rel, "RelatedObjects"))
                .collect();
            let mut o = json!({
                "guid": guid(m, schema, s),
                "class": schema.entity(&entity_type(m, s)).map(|d| d.name.clone()),
                "name": name_of(m, schema, s),
                "predefined_type": attr_enum(m, schema, s, "PredefinedType"),
                "elements": all.len(),
            });
            if members {
                o["members"] = json!(all
                    .iter()
                    .take(5000)
                    .filter_map(|e| guid(m, schema, *e))
                    .collect::<Vec<_>>());
            }
            o
        })
        .collect();
    json!({"total": items.len(), "systems": items})
}

/// `mep_check {tol?}`: open ports, connected ports that are apart in space or of different diameters, and
/// distribution elements that belong to no system.
/// `find_route {from | from_element, to | to_element, preset?, profile?, system_type?, slope?, bend_radius?}`: up to three
/// ways of a run between two ports, for a person to choose from. `add_run` with the `path` of one of them (and
/// `as_given`), or with its `kind` as `route`, lays it.
pub(super) fn op_find_route(m: &Model, schema: &Schema, v: &J) -> Result<J, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let preset = v.get("preset").and_then(|x| x.as_str()).map(|id| super::ifc_palette::item(id).ok_or_else(|| ApiErr::from(Refusal::bad("no_such_preset", format!("no preset {id}")).param("preset")))).transpose()?;
    let system = v.get("system_type").and_then(|x| x.as_str()).map(str::to_string).or_else(|| preset.and_then(|i| i.system.clone()));
    // the free port of an element that is nearest to `near`
    let end = |key: &str, near: V3| -> Result<PortInfo, ApiErr> {
        if let Some(g) = v.get(key).and_then(|x| x.as_str()) {
            let id = find_guid(m, g)?;
            check_port(m, schema, id, &format!("\"{key}\""))?;
            return Ok(port_info(m, schema, &units, id));
        }
        let g = v.get(format!("{key}_element")).and_then(|x| x.as_str()).ok_or_else(|| bad(format!("need \"{key}\" (a port) or \"{key}_element\"")))?;
        let kind = preset.and_then(|i| i.port_kind.clone()).unwrap_or_else(|| "PIPE".into());
        free_port_near(m, schema, &units, near, f64::INFINITY, &kind, system.as_deref(), Some(find_guid(m, g)?), &HashSet::new())
            .ok_or_else(|| Refusal::bad("no_free_port", "the element has no free port for this run").param(&format!("{key}_element")).into())
    };
    let to = end("to", end("from", [0.0; 3])?.at)?;
    let from = end("from", to.at)?;
    let system = system.or_else(|| from.system_type.clone()).or_else(|| to.system_type.clone());
    let section = match v.get("profile").filter(|x| !x.is_null()) {
        Some(x) => Section::from_json(x).ok_or_else(|| bad("\"profile\" is {\"circle\": d} or {\"rect\": [w, h]} (metres)"))?,
        None => match preset.and_then(|i| i.profile).or(from.diameter.map(Section::Circle)) {
            Some(s) => s,
            None => return Err(bad("need \"profile\" or \"preset\": the port does not tell its size")),
        },
    };
    let slope = num(v, "slope")?.unwrap_or(preset.map(|i| i.slope).unwrap_or(0.0));
    let run = super::ifc_route::Run::of(system.as_deref(), section.across(), num(v, "bend_radius")?.filter(|r| *r > 0.0), slope, from.flow.as_deref() != Some("SINK"));
    let ways = super::ifc_route::find(m, schema, &from, &to, run, None).map_err(|x| ApiErr::from(super::ifc_route::refusal(m, schema, x)))?;
    Ok(json!({"from": guid(m, schema, from.id), "to": guid(m, schema, to.id), "system_type": system, "total": ways.len(),
        "routes": ways.iter().map(|w| super::ifc_route::way_json(m, schema, w)).collect::<Vec<_>>()}))
}

/// The corners of a run that have no room for their bend, or for the straight piece between two bends: how much there is
/// and how much it takes. The run is laid with what fits.
fn bends_without_room(l: &Layout, section: Section, system: Option<&str>) -> Vec<J> {
    let straight = super::ifc_mep_rules::min_straight(system, section.across());
    let r4 = |x: f64| (x * 1e4).round() / 1e4;
    let mut out = Vec::new();
    for (i, b) in l.bends.iter().enumerate() {
        let corner = l.points[i + 1];
        // before the first bend and behind the last one the run goes on in something else
        let room = |k: usize, between: bool| {
            let (p, q) = (l.points[k], l.points[k + 1]);
            let other = if between { l.bends.get(if k == i { i.wrapping_sub(1) } else { i + 1 }).map_or(0.0, |o| o.wanted * (o.angle / 2.0).tan()) } else { 0.0 };
            (norm(sub(q, p)), b.wanted * (b.angle / 2.0).tan() + if between { other + straight } else { 0.0 })
        };
        let sides = [room(i, i > 0), room(i + 1, i + 1 < l.bends.len())];
        let Some((there, takes)) = sides.into_iter().filter(|(a, n)| *a < n - 5e-4).min_by(|x, y| (x.0 - x.1).total_cmp(&(y.0 - y.1))) else { continue };
        out.push(json!({"at": corner.map(|x| (x * 1e4).round() / 1e4), "room": r4(there), "needed": r4(takes), "radius": r4(b.radius), "radius_wanted": r4(b.wanted)}));
    }
    out
}

pub(super) fn op_mep_check(m: &Model, schema: &Schema, tol: f64) -> Result<J, ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let mut findings: Vec<J> = Vec::new();
    let mut counts: HashMap<&'static str, usize> = HashMap::new();
    let mut note = |kind: &'static str, severity: &'static str, j: J, findings: &mut Vec<J>| {
        *counts.entry(kind).or_default() += 1;
        if findings.len() < 500 {
            let mut j = j;
            j["kind"] = json!(kind);
            j["severity"] = json!(severity);
            findings.push(j);
        }
    };
    // the pipes, for an open end that stops in the middle of one
    let pipes: Vec<(EntityId, V3, V3, f64)> = super::ifc_penetration::ids_of(m, schema, "IfcFlowSegment")
        .into_iter()
        .filter_map(|id| {
            let (a, b) = super::ifc_penetration::axis_of(m, schema, &units, id, None)?;
            let d = match super::ifc_penetration::size_of(m, schema, &units, id, None, sub(b, a)) {
                Some(super::ifc_penetration::Size::Round(d)) => d,
                Some(super::ifc_penetration::Size::Rect(w, h)) => w.max(h),
                None => 0.0,
            };
            Some((id, a, b, d / 2.0))
        })
        .collect();
    let mut done: HashSet<EntityId> = HashSet::new();
    let mut all_ports: Vec<EntityId> = m.ids_of_type("IFCDISTRIBUTIONPORT").to_vec();
    all_ports.extend_from_slice(m.ids_of_type("IFCPORT"));
    for port in all_ports {
        if !done.insert(port) {
            continue;
        }
        let a = port_info(m, schema, &units, port);
        match a.mate {
            None => {
                let mut one = json!({"port": guid(m, schema, port), "element": a.owner.and_then(|o| guid(m, schema, o)), "at": a.at});
                // a branch that ends at the middle of a pipe: a tee is missing there
                if let Some(pipe) = super::ifc_mep_rules::pipe_at(m, schema, &units, &pipes, &a).and_then(|p| guid(m, schema, p)) {
                    one["on_pipe"] = json!(pipe);
                    one["fix"] = json!({"action": "split_run", "target": pipe, "params": {"at": a.at, "branch_dir": mul(a.dir, -1.0), "branch_diameter": a.diameter,
                        "branch_flow": if a.flow.as_deref() == Some("SOURCE") { "SINK" } else { "SOURCE" }}});
                }
                note("open_port", "warning", one, &mut findings);
            }
            Some(mate) => {
                done.insert(mate);
                let b = port_info(m, schema, &units, mate);
                let gap = norm(sub(a.at, b.at));
                if gap > tol {
                    note(
                        "gap",
                        "error",
                        json!({"ports": [guid(m, schema, port), guid(m, schema, mate)], "elements": [a.owner.and_then(|o| guid(m, schema, o)), b.owner.and_then(|o| guid(m, schema, o))], "gap": (gap * 1e6).round() / 1e6}),
                        &mut findings,
                    );
                }
                // C12.10: the same judgement as connect and add_run
                match port_fit(a.key(), b.key()) {
                    PortFit::Incompatible(reason) => note(
                        reason,
                        "error",
                        json!({"ports": [guid(m, schema, port), guid(m, schema, mate)], "elements": [a.owner.and_then(|o| guid(m, schema, o)), b.owner.and_then(|o| guid(m, schema, o))],
                            "kinds": [a.kind, b.kind],
                            "flows": [a.flow, b.flow], "systems": [a.system_type, b.system_type]}),
                        &mut findings,
                    ),
                    PortFit::Unknown => note(
                        "port_size_unknown",
                        "info",
                        json!({"ports": [guid(m, schema, port), guid(m, schema, mate)], "elements": [a.owner.and_then(|o| guid(m, schema, o)), b.owner.and_then(|o| guid(m, schema, o))],
                            "diameters": [a.diameter, b.diameter],
                            "systems": [a.system_type, b.system_type]}),
                        &mut findings,
                    ),
                    PortFit::Match | PortFit::Adapter => {}
                }
                if let (Some(da), Some(db)) = (a.diameter, b.diameter) {
                    if (da - db).abs() > 1e-4 {
                        note(
                            "size_mismatch",
                            "warning",
                            json!({"ports": [guid(m, schema, port), guid(m, schema, mate)], "elements": [a.owner.and_then(|o| guid(m, schema, o)), b.owner.and_then(|o| guid(m, schema, o))], "diameters": [da, db]}),
                            &mut findings,
                        );
                    }
                }
            }
        }
    }
    let mut elements: Vec<EntityId> = Vec::new();
    for class in schema.subtypes("IfcDistributionElement") {
        if schema.entity(class).is_some_and(|e| !e.abstract_) {
            elements.extend_from_slice(m.ids_of_type(&class.to_ascii_uppercase()));
        }
    }
    for e in elements {
        if !ports_of(m, schema, e).is_empty() && systems_of(m, schema, e).is_empty() {
            note(
                "no_system",
                "info",
                json!({"element": guid(m, schema, e), "name": name_of(m, schema, e)}),
                &mut findings,
            );
        }
    }
    let (mut more_errors, mut more_warnings) = (0, 0);
    for (kind, severity, j) in super::ifc_mep_rules::rules(m, schema, &units) {
        if severity == "error" {
            more_errors += 1;
        } else {
            more_warnings += 1;
        }
        note(kind, severity, j, &mut findings);
    }
    let errors = findings.iter().filter(|f| f["severity"] == "error").count();
    let error_count: usize =
        ["gap", "system_mismatch", "port_kind_mismatch"].iter().map(|k| counts.get(k).copied().unwrap_or(0)).sum::<usize>() + more_errors;
    Ok(json!({
        "tol": tol,
        "counts": counts,
        "errors": error_count,
        "warnings": counts.get("open_port").copied().unwrap_or(0) + counts.get("size_mismatch").copied().unwrap_or(0) + more_warnings,
        "findings": findings,
        "findings_shown": findings.len(),
        "errors_shown": errors,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scaled_cylinder_keeps_its_section_round() {
        let c = Part::Cyl(0.1, 1.0, [0.0; 3], [1.0, 0.0, 0.0]).scaled([2.0, 0.5, 3.0]);
        match c {
            Part::Cyl(d, l, _, _) => assert!((d - 0.05).abs() < 1e-12 && (l - 2.0).abs() < 1e-12),
            _ => unreachable!(),
        }
        let size = parts_size(&[
            Part::Box([1.0, 2.0, 3.0], [0.0, 0.0, 1.0]),
            Part::Cyl(0.2, 1.0, [2.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
        ]);
        assert!(
            (size[0] - 3.5).abs() < 1e-12 && (size[1] - 2.0).abs() < 1e-12 && (size[2] - 4.1).abs() < 1e-12,
            "{size:?}"
        );
    }
}
