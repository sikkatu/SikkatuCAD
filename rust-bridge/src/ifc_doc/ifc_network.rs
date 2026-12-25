// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Stage C12: editing a network that exists.
//!
//! - `split_run {target, along | at, branch_dir?, branch_diameter? | branch_profile?}` (12.2): the segment is cut in
//!   two and a tee (`JUNCTION`, three ports) goes between the halves; the halves keep the connections of the segment,
//!   the tee's branch port is free and the reply names it.
//! - `delete` with `heal: true` (12.3): when the element taken out of a run leaves two free ends that face each other
//!   on one line, a straight segment of the same size joins them.
//! - `port_at {x, y, z, tol?, free?}` (12.4): the port nearest to a point, for a touch that starts or ends a run.
//!
//! The new pieces are made like the pieces of `add_run`: an extrusion along local Z, a port at each end (local Z of a
//! port points out of its element), the sizes in `SKT_Mep`, the systems and the storey of the element they replace.
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_author::{placement, site, Site};
use super::ifc_edit::{bad, dot, guid, is_a, num, unit, Touched, IV, V3};
use super::ifc_mep::{
    attr_enum, attr_ref, batch, connect_op, element_class, made, mate_of, name_of, port_info, port_json, port_ops,
    port_size_props, ports_of, predefined, product, prop_real, set_membership, systems_of, write_props, PortInfo,
    MEP_SET,
};
use super::ifc_palette::PortSpec;
use super::ifc_shape::{add, horizontal_across, mul, norm, sub, Frame, Ops, Section, UP};
use super::*;
use crate::refusal::Refusal;

pub(crate) fn is_network_action(a: &str) -> bool {
    a == "split_run"
}

fn units(m: &Model) -> Result<ifc::geometry::units::UnitScale, ApiErr> {
    ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))
}

/// The relationships of `class` that name `id` in `attr`.
fn rels(m: &Model, schema: &Schema, id: EntityId, class: &str, attr: &str) -> Vec<EntityId> {
    super::ifc_edit::relations_of(m, schema, id, class, attr).unwrap_or_default()
}

fn r(op: usize) -> IV {
    IV::Ref(ifc::authoring_handle(op))
}

// ------------------------------------------------------------------------------------------------ the style of a run

/// How the pieces of a run are made, read from one element of it.
pub(super) struct RunStyle {
    seg_class: String,
    seg_pt: Option<String>,
    fit_class: String,
    section: Section,
    /// Local X of the element in the world: the up side of a rectangular duct.
    x_hint: V3,
    port_kind: String,
    system_type: Option<String>,
    start_flow: String,
    end_flow: String,
    run_id: Option<String>,
    systems: Vec<EntityId>,
    container: Option<EntityId>,
    name: String,
}

/// A text property of `id` in `pset` (as `prop_real` reads numbers).
fn prop_text(m: &Model, schema: &Schema, id: EntityId, pset: &str, prop: &str) -> Option<String> {
    use super::ifc_mep::{attr, attr_refs};
    for rel in rels(m, schema, id, "IfcRelDefinesByProperties", "RelatedObjects") {
        let Some(set) = attr_ref(m, schema, rel, "RelatingPropertyDefinition") else { continue };
        if name_of(m, schema, set).as_deref() != Some(pset) {
            continue;
        }
        for p in attr_refs(m, schema, set, "HasProperties") {
            let named = attr(m, schema, p, "Name").and_then(|v| v.unwrap_typed().as_text()).is_some_and(|n| n == prop);
            if named {
                return attr(m, schema, p, "NominalValue").and_then(|v| v.unwrap_typed().as_text()).map(str::to_string);
            }
        }
    }
    None
}

fn container_of(m: &Model, schema: &Schema, id: EntityId) -> Option<EntityId> {
    rels(m, schema, id, "IfcRelContainedInSpatialStructure", "RelatedElements")
        .into_iter()
        .find_map(|rel| attr_ref(m, schema, rel, "RelatingStructure"))
}

/// The style of a segment or fitting of a run (two ports). `Err` when its size cannot be told.
pub(super) fn style_of(m: &Model, schema: &'static Schema, id: EntityId) -> Result<RunStyle, ApiErr> {
    let units = units(m)?;
    let to_m = units.length_to_metres;
    let ports: Vec<PortInfo> = ports_of(m, schema, id).into_iter().map(|p| port_info(m, schema, &units, p)).collect();
    let ty = m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default();
    let class = element_class(schema, &ty)?;
    let seg_class = if class.contains("Fitting") { class.replace("Fitting", "Segment") } else { class.clone() };
    let seg_class = element_class(schema, &seg_class).unwrap_or_else(|_| "IfcPipeSegment".into());
    let fit_class = element_class(schema, &seg_class.replace("Segment", "Fitting")).unwrap_or_else(|_| "IfcPipeFitting".into());
    let diam: Vec<f64> = ports.iter().filter_map(|p| p.diameter).collect();
    let section = if !diam.is_empty() && diam.len() == ports.len() && diam.iter().all(|d| (d - diam[0]).abs() < 1e-6) {
        Section::Circle(diam[0])
    } else if let (Some(w), Some(h)) =
        (prop_real(m, schema, id, MEP_SET, "NominalWidth"), prop_real(m, schema, id, MEP_SET, "NominalHeight"))
    {
        Section::Rect(w * to_m, h * to_m)
    } else if let Some(d) = prop_real(m, schema, id, MEP_SET, "NominalDiameter") {
        Section::Circle(d * to_m)
    } else {
        return Err(Refusal::new(
            "not_supported_for_format",
            "size_unknown",
            "the size of the segment is not known (no NominalDiameter, NominalWidth and NominalHeight in SKT_Mep or on its ports)",
        )
        .into());
    };
    let x_hint = ifc::product_world_transform(m, &units, id).map(|t| t.basis[0]).unwrap_or([1.0, 0.0, 0.0]);
    let first = ports.first();
    let flow = |i: usize, default: &str| {
        ports.get(i).and_then(|p| p.flow.clone()).filter(|f| f == "SOURCE" || f == "SINK").unwrap_or(default.into())
    };
    Ok(RunStyle {
        seg_pt: if class == seg_class { attr_enum(m, schema, id, "PredefinedType") } else { None },
        seg_class,
        fit_class,
        section,
        x_hint,
        port_kind: first.and_then(|p| p.kind.clone()).unwrap_or_else(|| "PIPE".into()),
        system_type: first.and_then(|p| p.system_type.clone()),
        start_flow: flow(0, "SINK"),
        end_flow: flow(1, "SOURCE"),
        run_id: prop_text(m, schema, id, MEP_SET, "Run"),
        systems: systems_of(m, schema, id),
        container: container_of(m, schema, id),
        name: name_of(m, schema, id).unwrap_or_else(|| "Segment".into()),
    })
}

impl RunStyle {
    fn spec(&self, name: &str, at: V3, dir: V3, flow: &str, section: Section) -> PortSpec {
        PortSpec {
            name: name.into(),
            at,
            dir,
            flow: flow.into(),
            kind: self.port_kind.clone(),
            system: self.system_type.clone(),
            diameter: match section {
                Section::Circle(d) => Some(d),
                Section::Rect(..) => None,
            },
        }
    }

    fn site(&self, m: &Model, schema: &'static Schema) -> Result<Site, ApiErr> {
        let g = self.container.and_then(|c| guid(m, schema, c));
        site(m, schema, &json!({"storey": g}), "storey", false)
    }
}

/// What a batch of new pieces makes: the product op, its port ops, and their specs.
struct Piece {
    prod: usize,
    ports: Vec<usize>,
    specs: Vec<PortSpec>,
}

/// A straight segment from `a` to `b` in the style `st`.
fn segment_ops(ops: &mut Vec<ifc::AuthorOp>, schema: &Schema, s: &Site, st: &RunStyle, a: V3, b: V3, label: &str) -> Result<Piece, ApiErr> {
    let len = norm(sub(b, a));
    let u = unit(sub(b, a)).ok_or_else(|| bad("a segment needs a start and an end that differ"))?;
    let f = Frame::new(a, u, st.x_hint);
    let pl = placement(ops, s, f.o, f.x, f.z, s.placement)?;
    let prod = product(ops, schema, s, &st.seg_class, label, st.seg_pt.as_deref(), None, pl);
    let items = {
        let mut o = Ops { ops, to_m: s.to_m };
        let prof = o.profile(st.section);
        vec![o.extrusion(prof, [0.0; 3], UP, [1.0, 0.0, 0.0], len)]
    };
    Ops { ops, to_m: s.to_m }.body(s.context, &items, prod);
    let specs = vec![
        st.spec("Start", [0.0; 3], [0.0, 0.0, -1.0], &st.start_flow, st.section),
        st.spec("End", [0.0, 0.0, len], UP, &st.end_flow, st.section),
    ];
    let ports = port_ops(ops, s, prod, pl, &specs);
    Ok(Piece { prod, ports, specs })
}

/// A tee: the run through it along `u`, `leg` each side of `centre`, and a branch of `branch` towards `bdir`.
#[allow(clippy::too_many_arguments)]
fn tee_ops(
    ops: &mut Vec<ifc::AuthorOp>,
    schema: &'static Schema,
    s: &Site,
    st: &RunStyle,
    centre: V3,
    u: V3,
    bdir: V3,
    leg: f64,
    branch: Section,
    branch_flow: &str,
    label: &str,
) -> Result<Piece, ApiErr> {
    // local Z along the run, local X towards the branch
    let f = Frame::new(sub(centre, mul(u, leg)), u, bdir);
    let pl = placement(ops, s, f.o, f.x, f.z, s.placement)?;
    let pt = predefined(schema, &st.fit_class, Some("JUNCTION"), None)
        .ok()
        .flatten()
        .or_else(|| predefined(schema, &st.fit_class, Some("TEE"), None).ok().flatten());
    let prod = product(ops, schema, s, &st.fit_class, label, pt.as_deref(), None, pl);
    let items = {
        let mut o = Ops { ops, to_m: s.to_m };
        let main = o.profile(st.section);
        let a = o.extrusion(main, [0.0; 3], UP, [1.0, 0.0, 0.0], 2.0 * leg);
        let side = o.profile(branch);
        let b = o.extrusion(side, [0.0, 0.0, leg], [1.0, 0.0, 0.0], UP, leg);
        vec![a, b]
    };
    Ops { ops, to_m: s.to_m }.body(s.context, &items, prod);
    let specs = vec![
        st.spec("Run in", [0.0; 3], [0.0, 0.0, -1.0], &st.start_flow, st.section),
        st.spec("Run out", [0.0, 0.0, 2.0 * leg], UP, &st.end_flow, st.section),
        st.spec("Branch", [leg, 0.0, leg], [1.0, 0.0, 0.0], branch_flow, branch),
    ];
    let ports = port_ops(ops, s, prod, pl, &specs);
    Ok(Piece { prod, ports, specs })
}

/// After the batch: the sizes of every new port and element, the run they belong to, the systems of the style.
fn finish(
    m: &mut Model,
    schema: &'static Schema,
    st: &RunStyle,
    ids: &[Option<EntityId>],
    pieces: &[&Piece],
    t: &mut Touched,
) -> Result<(Vec<EntityId>, Vec<EntityId>), ApiErr> {
    let to_m = units(m)?.length_to_metres;
    let elements: Vec<EntityId> = pieces.iter().map(|p| made(ids, p.prod)).collect::<Result<_, _>>()?;
    let mut ports = Vec::new();
    let mut specs = Vec::new();
    for p in pieces {
        for (op, sp) in p.ports.iter().zip(&p.specs) {
            ports.push(made(ids, *op)?);
            specs.push(sp.clone());
        }
    }
    let mut props = port_size_props(&ports, &specs, to_m);
    let section_text = match st.section {
        Section::Circle(d) => format!("D{:.1} mm", d * 1000.0),
        Section::Rect(w, h) => format!("{:.0}x{:.0} mm", w * 1000.0, h * 1000.0),
    };
    for e in &elements {
        if let Some(run) = &st.run_id {
            props.push((*e, MEP_SET.into(), "Run".into(), json!(run), Some("IFCLABEL")));
        }
        props.push((*e, MEP_SET.into(), "Section".into(), json!(section_text), Some("IFCLABEL")));
        match st.section {
            Section::Circle(d) => {
                props.push((*e, MEP_SET.into(), "NominalDiameter".into(), json!(d / to_m), Some("IFCPOSITIVELENGTHMEASURE")))
            }
            Section::Rect(w, h) => {
                props.push((*e, MEP_SET.into(), "NominalWidth".into(), json!(w / to_m), Some("IFCPOSITIVELENGTHMEASURE")));
                props.push((*e, MEP_SET.into(), "NominalHeight".into(), json!(h / to_m), Some("IFCPOSITIVELENGTHMEASURE")));
            }
        }
    }
    write_props(m, schema, props, t)?;
    for sys in &st.systems {
        set_membership(m, schema, *sys, &elements, true, t)?;
    }
    for e in elements.iter().chain(&ports) {
        if let Some(g) = guid(m, schema, *e) {
            t.created.push(g);
        }
    }
    Ok((elements, ports))
}

// ------------------------------------------------------------------------------------------------ split_run

/// `split_run`: a tee into the middle of a segment (12.2).
pub(crate) fn run(m: &mut Model, schema: &'static Schema, action: &str, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    match action {
        "split_run" => split_run(m, schema, target, p, t),
        _ => Err(bad(format!("unknown action: {action}"))),
    }
}

fn split_run(m: &mut Model, schema: &'static Schema, seg: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    super::ifc_mep::ifc4_only(schema)?;
    if !is_a(m, schema, seg, "IfcFlowSegment") {
        return Err(Refusal::new("not_supported_for_format", "not_a_segment", "split_run is for a straight segment of a run (IfcFlowSegment)")
            .param("target")
            .into());
    }
    let u3 = units(m)?;
    let ends: Vec<PortInfo> = ports_of(m, schema, seg).into_iter().map(|x| port_info(m, schema, &u3, x)).collect();
    if ends.len() != 2 {
        return Err(Refusal::new(
            "not_supported_for_format",
            "not_a_segment",
            format!("split_run needs a segment with two ports, this one has {}", ends.len()),
        )
        .param("target")
        .into());
    }
    let (a, b) = (ends[0].clone(), ends[1].clone());
    let len = norm(sub(b.at, a.at));
    let u = unit(sub(b.at, a.at)).ok_or_else(|| bad("the ports of the segment are at one point"))?;
    let along = match (num(p, "along")?, p.get("at")) {
        (Some(x), _) => x,
        (None, Some(v)) => {
            let q = super::ifc_author::xyz(v, "\"at\"").or_else(|_| super::ifc_author::xy(v, "\"at\"").map(|q| [q[0], q[1], a.at[2]]))?;
            // a point given in plan is measured in plan
            let d = sub(q, a.at);
            if v.as_array().map(Vec::len) == Some(2) {
                let h = (u[0].hypot(u[1])).max(1e-9);
                (d[0] * u[0] + d[1] * u[1]) / h / h
            } else {
                dot(d, u)
            }
        }
        (None, None) => {
            return Err(Refusal::bad("param_missing", "split_run needs \"along\" (metres from the start of the segment) or \"at\" (a point on it)")
                .param("along")
                .into())
        }
    };
    let st = style_of(m, schema, seg)?;
    let branch = match (p.get("branch_profile").filter(|v| !v.is_null()), num(p, "branch_diameter")?) {
        (Some(v), _) => Section::from_json(v).ok_or_else(|| bad("\"branch_profile\" is {\"circle\": d} or {\"rect\": [w, h]} (metres)"))?,
        (None, Some(d)) if d > 0.0 => Section::Circle(d),
        (None, Some(_)) => return Err(Refusal::bad("param_not_positive", "\"branch_diameter\" must be greater than zero").param("branch_diameter").into()),
        (None, None) => st.section,
    };
    let leg = (st.section.across() / 2.0 + 0.05).max(branch.across() / 2.0 + 0.02);
    if along < leg + 0.001 || along > len - leg - 0.001 {
        let (near_end, end) = if along < len / 2.0 { (along, &a) } else { (len - along, &b) };
        let (at_s, leg_s) = (crate::refusal::m(near_end.max(0.0)), crate::refusal::m(leg));
        let msg = format!(
            "the tee would be {at_s} m from the end of the segment, closer than its leg of {leg_s} m: connect to the port at that end instead"
        );
        return Err(Refusal::new("edit_failed", "tee_too_close_to_end", msg)
            .param("along")
            .details(json!({"along": along, "segment_length": len, "leg": leg,
                "end_port": guid(m, schema, end.id), "end_port_free": end.mate.is_none()}))
            .into());
    }
    // what drains comes in by its branches, what is given out goes by them
    let branch_flow = match p.get("branch_flow").and_then(|x| x.as_str()) {
        Some(f @ ("SOURCE" | "SINK")) => f.to_string(),
        Some(f) => return Err(Refusal::bad("param_bad_value", format!("\"branch_flow\" is SOURCE or SINK, not {f}")).param("branch_flow").into()),
        None if st.system_type.as_deref().and_then(|x| super::ifc_mep_rules::least_slope(x, st.section.across())).is_some() => st.start_flow.clone(),
        None => st.end_flow.clone(),
    };
    let bdir = match p.get("branch_dir").filter(|v| !v.is_null()) {
        Some(v) => {
            let d = super::ifc_author::xyz(v, "\"branch_dir\"")?;
            unit(sub(d, mul(u, dot(d, u)))).ok_or_else(|| {
                ApiErr::from(Refusal::bad("branch_along_run", "\"branch_dir\" runs along the segment: a branch leaves it across").param("branch_dir"))
            })?
        }
        None => horizontal_across(u),
    };
    let centre = add(a.at, mul(u, along));
    let label = st.name.clone();
    // the segment goes, with its ports and connections; what it was connected to is joined to the new pieces
    let (mate_a, mate_b) = (mate_of(m, schema, a.id).map(|x| x.0), mate_of(m, schema, b.id).map(|x| x.0));
    let mut gone = Touched::default();
    super::ifc_edit::delete(m, schema, seg, &mut gone)?;
    t.deleted.extend(gone.deleted);
    let s = st.site(m, schema)?;
    let mut ops = Vec::new();
    let s1 = segment_ops(&mut ops, schema, &s, &st, a.at, sub(centre, mul(u, leg)), &format!("{label} a"))?;
    let tee = tee_ops(&mut ops, schema, &s, &st, centre, u, bdir, leg, branch, &branch_flow, &format!("{label} tee"))?;
    let s2 = segment_ops(&mut ops, schema, &s, &st, add(centre, mul(u, leg)), b.at, &format!("{label} b"))?;
    if let Some(x) = mate_a {
        connect_op(&mut ops, IV::Ref(x), r(s1.ports[0]));
    }
    connect_op(&mut ops, r(s1.ports[1]), r(tee.ports[0]));
    connect_op(&mut ops, r(tee.ports[1]), r(s2.ports[0]));
    if let Some(x) = mate_b {
        connect_op(&mut ops, r(s2.ports[1]), IV::Ref(x));
    }
    let ids = batch(m, schema, &ops)?;
    let (elements, ports) = finish(m, schema, &st, &ids, &[&s1, &tee, &s2], t)?;
    let g = |id: EntityId| guid(m, schema, id);
    t.info.insert("tee".into(), json!(g(elements[1])));
    t.info.insert("guid".into(), json!(g(elements[1])));
    t.info.insert("segments".into(), json!([g(elements[0]), g(elements[2])]));
    t.info.insert("branch_port".into(), json!(g(ports[4])));
    t.info.insert("branch".into(), port_json(m, schema, &port_info(m, schema, &u3, ports[4])));
    for x in [mate_a, mate_b].into_iter().flatten() {
        if let Some(o) = super::ifc_mep::owner_of_port(m, schema, x).and_then(g) {
            t.changed.push(o);
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------ heal

/// What `delete` with `heal` needs to know before the element goes.
pub(crate) struct HealPlan {
    style: Option<RunStyle>,
    /// The ports the element was connected to (they are free after the delete).
    mates: Vec<EntityId>,
}

/// Read before the delete: the element is a piece of a run (a segment or fitting with ports), and what it meets.
pub(crate) fn heal_plan(m: &Model, schema: &'static Schema, id: EntityId, p: &J) -> Option<HealPlan> {
    if !p.get("heal").and_then(|x| x.as_bool()).unwrap_or(false) {
        return None;
    }
    if !(is_a(m, schema, id, "IfcFlowSegment") || is_a(m, schema, id, "IfcFlowFitting")) {
        return Some(HealPlan { style: None, mates: Vec::new() });
    }
    let mates: Vec<EntityId> = ports_of(m, schema, id).into_iter().filter_map(|x| mate_of(m, schema, x).map(|y| y.0)).collect();
    let style = if is_a(m, schema, id, "IfcFlowSegment") { style_of(m, schema, id).ok() } else { None };
    Some(HealPlan { style, mates })
}

/// After the delete: join the two free ends with a straight segment when they face each other on one line.
pub(crate) fn heal(m: &mut Model, schema: &'static Schema, plan: HealPlan, t: &mut Touched) -> Result<(), ApiErr> {
    let u3 = units(m)?;
    let not = |why: &str, t: &mut Touched| {
        t.info.insert("heal".into(), json!({"done": false, "why": why}));
    };
    if plan.mates.len() != 2 {
        not("heal joins two free ends: the element was not between two connected neighbours", t);
        return Ok(());
    }
    let (a, b) = (port_info(m, schema, &u3, plan.mates[0]), port_info(m, schema, &u3, plan.mates[1]));
    if a.mate.is_some() || b.mate.is_some() {
        not("an end is connected to something else", t);
        return Ok(());
    }
    let v = sub(b.at, a.at);
    let Some(w) = unit(v) else {
        not("the two ends are at one point: connect them", t);
        return Ok(());
    };
    let straight = |d: V3, want: V3| dot(d, want) > (0.5f64).to_radians().cos();
    if !(straight(a.dir, w) && straight(b.dir, mul(w, -1.0))) {
        not("the free ends are not on one line facing each other", t);
        return Ok(());
    }
    if let (Some(x), Some(y)) = (a.diameter, b.diameter) {
        if (x - y).abs() > super::ifc_mep::SIZE_TOL {
            not("the free ends have different sizes", t);
            return Ok(());
        }
    }
    // the style of the deleted segment, else of a neighbour that is a segment
    let style = match plan.style {
        Some(s) => Some(s),
        None => [a.owner, b.owner]
            .into_iter()
            .flatten()
            .find(|o| is_a(m, schema, *o, "IfcFlowSegment"))
            .and_then(|o| style_of(m, schema, o).ok()),
    };
    let Some(mut st) = style else {
        not("the size of the run is not known", t);
        return Ok(());
    };
    // the new segment flows the way the neighbours do: from the end that gives
    if b.flow.as_deref() == Some("SOURCE") || a.flow.as_deref() == Some("SINK") {
        st.start_flow = "SOURCE".into();
        st.end_flow = "SINK".into();
    } else {
        st.start_flow = "SINK".into();
        st.end_flow = "SOURCE".into();
    }
    let s = st.site(m, schema)?;
    let mut ops = Vec::new();
    let label = st.name.clone();
    let piece = segment_ops(&mut ops, schema, &s, &st, a.at, b.at, &label)?;
    connect_op(&mut ops, IV::Ref(a.id), r(piece.ports[0]));
    connect_op(&mut ops, r(piece.ports[1]), IV::Ref(b.id));
    let ids = batch(m, schema, &ops)?;
    let (elements, _) = finish(m, schema, &st, &ids, &[&piece], t)?;
    let g = guid(m, schema, elements[0]);
    t.info.insert("heal".into(), json!({"done": true, "segment": g, "length": (norm(v) * 1e6).round() / 1e6}));
    Ok(())
}

// ------------------------------------------------------------------------------------------------ port_at

/// `port_at {x, y, z, tol?, free?}`: the port nearest to the point within `tol` metres (0.05 by default), free ports
/// only unless `free: false`. `{port: null}` when none is that near.
pub(super) fn op_port_at(m: &Model, schema: &Schema, v: &J) -> Result<J, ApiErr> {
    let coord = |k: &str| -> Result<f64, ApiErr> {
        v.get(k).and_then(|x| x.as_f64()).filter(|x| x.is_finite()).ok_or_else(|| {
            Refusal::bad("param_missing", format!("port_at needs \"x\", \"y\" and \"z\" (metres); \"{k}\" is missing")).param(k).into()
        })
    };
    let at = [coord("x")?, coord("y")?, coord("z")?];
    let tol = v.get("tol").and_then(|x| x.as_f64()).filter(|x| x.is_finite() && *x > 0.0).unwrap_or(0.05);
    let free_only = v.get("free").and_then(|x| x.as_bool()).unwrap_or(true);
    let u3 = units(m)?;
    let mut all: Vec<EntityId> = m.ids_of_type("IFCDISTRIBUTIONPORT").to_vec();
    all.extend_from_slice(m.ids_of_type("IFCPORT"));
    let mut best: Option<(f64, PortInfo)> = None;
    for id in all {
        let info = port_info(m, schema, &u3, id);
        if free_only && info.mate.is_some() {
            continue;
        }
        let d = norm(sub(info.at, at));
        if d.is_finite() && d <= tol && best.as_ref().is_none_or(|(b, _)| d < *b) {
            best = Some((d, info));
        }
    }
    Ok(match best {
        Some((d, info)) => json!({"port": port_json(m, schema, &info), "distance": (d * 1e6).round() / 1e6, "tol": tol}),
        None => json!({"port": null, "tol": tol}),
    })
}


// ------------------------------------------------------------------------------------------------ drag_runs

/// Joints this far apart after a move that the network followed refuse the move (5 mm, as `mep_check`).
const FOLLOW_TOL: f64 = 0.005;
/// How often one port may be reached again in a ring before the propagation stops there.
const VISITS_PER_PORT: u32 = 8;

/// Where the ports of an element are now (before a move that the network is to follow).
pub(crate) fn port_positions(m: &Model, schema: &Schema, id: EntityId) -> Vec<(EntityId, V3)> {
    let Ok(u3) = units(m) else { return Vec::new() };
    ports_of(m, schema, id).into_iter().map(|p| (p, port_info(m, schema, &u3, p).at)).collect()
}

/// A straight segment that can be stretched: its body is one extrusion of its own along local Z, its two ports at
/// the two ends of it. Anything else moves as a whole.
struct Stretch {
    start: EntityId,
    end: EntityId,
    u: V3,
    len: f64,
    solid: EntityId,
    end_point_of: EntityId,
}

fn stretchable(m: &Model, schema: &Schema, u3: &ifc::geometry::units::UnitScale, id: EntityId) -> Option<Stretch> {
    use super::ifc_mep::{attr, attr_refs};
    if !is_a(m, schema, id, "IfcFlowSegment") {
        return None;
    }
    let ports = ports_of(m, schema, id);
    if ports.len() != 2 {
        return None;
    }
    let def = attr(m, schema, id, "Representation")?.as_ref_id()?;
    let reps = attr_refs(m, schema, def, "Representations");
    let body = reps.iter().copied().find(|r| {
        m.get(*r).and_then(|e| e.attributes.get(1)).and_then(|v| v.as_text()).is_some_and(|s| s.eq_ignore_ascii_case("Body"))
    })?;
    let items = attr_refs(m, schema, body, "Items");
    let [solid] = items[..] else { return None };
    let e = m.get(solid)?;
    if !e.type_name.eq_ignore_ascii_case("IFCEXTRUDEDAREASOLID") || m.reverse_index().referrers(solid).len() > 1 {
        return None;
    }
    let depth = e.attributes.get(3)?.unwrap_typed().as_f64()? * u3.length_to_metres;
    let w = ifc::product_world_transform(m, u3, id).ok()?;
    let (o, z) = (w.origin, w.basis[2]);
    let (pa, pb) = (port_info(m, schema, u3, ports[0]), port_info(m, schema, u3, ports[1]));
    let along = |q: V3| dot(sub(q, o), z);
    let (ea, eb) = (along(pa.at), along(pb.at));
    let (start, end, end_at) = if ea.abs() < 1e-3 { (pa, pb, eb) } else { (pb, pa, ea) };
    if along(start.at).abs() > 1e-3 || (end_at - depth).abs() > 1e-3 || norm(sub(end.at, add(o, mul(z, end_at)))) > 1e-3 {
        return None;
    }
    // the point that places the end port, to be moved along the segment
    let pl = attr(m, schema, end.id, "ObjectPlacement")?.as_ref_id()?;
    let rel = m.get(pl)?.attributes.get(1)?.as_ref_id()?;
    if m.reverse_index().referrers(rel).len() > 1 {
        return None;
    }
    Some(Stretch { start: start.id, end: end.id, u: z, len: depth, solid, end_point_of: rel })
}

/// C12.1: `move` or `rotate` of `moved` with `drag_runs`: the network connected to it follows. Rigid elements
/// (equipment, bends, tees, transitions, and segments that cannot be stretched) take the shift as a whole and pass it
/// on through all their ports; a straight segment takes the part of the shift along its axis at the end it got it
/// (it gets longer or shorter) and passes on only the part across it. A shift that reaches an element twice (a ring)
/// is averaged, at most 8 times per port. A segment that would be shorter than 1 mm goes and its neighbours meet;
/// one that would turn inside out refuses the move (`run_too_short`); a joint left more than 5 mm open refuses it
/// (`run_follow_failed`). A refusal leaves the model as it was (the edit is undone as a whole).
pub(crate) fn drag(m: &mut Model, schema: &'static Schema, moved: EntityId, before: &[(EntityId, V3)], t: &mut Touched) -> Result<(), ApiErr> {
    drag_many(m, schema, &[moved], before, t)
}

/// [`drag`] for several elements that moved together (a wall's mounted elements and runs, C12.12 and C12.13): the
/// network outside them follows; ports between two of them are joints that moved as one.
pub(crate) fn drag_many(m: &mut Model, schema: &'static Schema, group: &[EntityId], before: &[(EntityId, V3)], t: &mut Touched) -> Result<(), ApiErr> {
    use std::collections::{HashMap, HashSet, VecDeque};
    let u3 = units(m)?;
    let to_m = u3.length_to_metres;
    let moved_set: HashSet<EntityId> = group.iter().copied().collect();
    let now: HashMap<EntityId, V3> = group.iter().flat_map(|g| port_positions(m, schema, *g)).collect();
    // A message to a port: the shift its mate made there, and the axis along which that shift is not binding (it came
    // through the far end of a straight segment, which passes on only the part across it).
    type Msg = (V3, Option<V3>);
    let mut incoming: HashMap<EntityId, Msg> = HashMap::new();
    let mut visits: HashMap<EntityId, u32> = HashMap::new();
    let mut fixed: HashSet<EntityId> = HashSet::new();
    let mut rigid: HashMap<EntityId, V3> = HashMap::new();
    let mut seg_end: HashMap<EntityId, V3> = HashMap::new();
    let mut stretch: HashMap<EntityId, Option<Stretch>> = HashMap::new();
    let mut queue: VecDeque<(EntityId, Msg)> = VecDeque::new();
    for (p, old) in before {
        let Some(new) = now.get(p) else { continue };
        let d = sub(*new, *old);
        if let Some((q, _)) = mate_of(m, schema, *p) {
            // a port on the moved element: its shift is given and never averaged away
            fixed.insert(q);
            queue.push_back((q, (d, None)));
        }
    }
    let close = |a: V3, b: V3| norm(sub(a, b)) < 1e-7;
    let perp = |d: V3, u: V3| sub(d, mul(u, dot(d, u)));
    while let Some((q, msg)) = queue.pop_front() {
        let n = visits.entry(q).or_insert(0);
        if *n >= VISITS_PER_PORT {
            continue;
        }
        *n += 1;
        incoming.insert(q, msg);
        let Some(x) = super::ifc_mep::owner_of_port(m, schema, q) else { continue };
        if moved_set.contains(&x) {
            continue;
        }
        let st = stretch.entry(x).or_insert_with(|| stretchable(m, schema, &u3, x));
        match st {
            Some(s) => {
                // the end that got the shift goes there; the other end takes only the part across the axis
                let dq = if fixed.contains(&q) { msg.0 } else { add(perp(msg.0, s.u), mul(s.u, seg_end.get(&q).map(|o| dot(*o, s.u)).unwrap_or(dot(msg.0, s.u)))) };
                let dq = if msg.1.is_none() { msg.0 } else { dq };
                seg_end.insert(q, dq);
                let other = if q == s.start { s.end } else { s.start };
                if fixed.contains(&other) {
                    continue; // a ring closes here; the check of the joints below says whether it fits
                }
                let axial = seg_end.get(&other).map(|o| dot(*o, s.u)).unwrap_or(0.0);
                let d_other = add(perp(dq, s.u), mul(s.u, axial));
                if seg_end.get(&other).is_some_and(|o| close(*o, d_other)) {
                    continue;
                }
                seg_end.insert(other, d_other);
                if let Some((next, _)) = mate_of(m, schema, other) {
                    queue.push_back((next, (d_other, Some(s.u))));
                }
            }
            None => {
                // the shift of a rigid element: what all its ports were told, an axis that is not binding left free
                // (the least-squares solution of the constraints, the smallest one along the free directions)
                let mut a = [[1e-9, 0.0, 0.0], [0.0, 1e-9, 0.0], [0.0, 0.0, 1e-9]];
                let mut b = [0.0; 3];
                for r in ports_of(m, schema, x) {
                    let Some((d, free)) = incoming.get(&r) else { continue };
                    for i in 0..3 {
                        for j in 0..3 {
                            let pij = if i == j { 1.0 } else { 0.0 } - free.map(|u| u[i] * u[j]).unwrap_or(0.0);
                            a[i][j] += pij;
                            b[i] += pij * d[j];
                        }
                    }
                }
                let Some(dx) = solve3(a, b) else { continue };
                if rigid.get(&x).is_some_and(|o| close(*o, dx)) {
                    continue;
                }
                rigid.insert(x, dx);
                for r in ports_of(m, schema, x) {
                    if let Some((next, _)) = mate_of(m, schema, r) {
                        if !fixed.contains(&r) && !super::ifc_mep::owner_of_port(m, schema, next).is_some_and(|o| moved_set.contains(&o)) {
                            queue.push_back((next, (dx, None)));
                        }
                    }
                }
            }
        }
    }
    // a fixture does not carry off what its branches come to: they are laid anew to where it stands now
    if !group.iter().any(|g| super::ifc_follow::is_piece(m, schema, *g) || is_a(m, schema, *g, "IfcFlowFitting")) {
        let went = |p: &EntityId, old: &V3| now.get(p).is_some_and(|n| norm(sub(*n, *old)) > 1e-6);
        let branches: Vec<super::ifc_follow::Branch> = before.iter().filter(|(p, old)| went(p, old)).filter_map(|(p, _)| super::ifc_follow::branch(m, schema, &u3, *p, &moved_set)).collect();
        if branches.iter().any(|b| rigid.get(&b.anchor).is_some_and(|d| norm(*d) > 1e-4)) {
            let mut laid = Vec::new();
            for b in &branches {
                laid.push(super::ifc_follow::relay(m, schema, &u3, b, t)?);
            }
            let rest: Vec<(EntityId, V3)> = before.iter().filter(|(p, _)| !branches.iter().any(|b| b.port == *p)).copied().collect();
            drag_many(m, schema, group, &rest, t)?;
            t.info.insert("laid".into(), json!(laid));
            return Ok(());
        }
    }
    // apply: rigid elements move as a whole, segments move with their start and change length
    let mut scratch = Touched::default();
    let mut touched: HashSet<EntityId> = moved_set.clone();
    for (x, d) in &rigid {
        if norm(*d) < 1e-9 {
            continue;
        }
        super::ifc_edit::place(m, schema, *x, "move", &json!({"dx": d[0], "dy": d[1], "dz": d[2]}), &mut scratch)?;
        touched.insert(*x);
    }
    let mut short: Vec<(EntityId, Option<EntityId>, Option<EntityId>)> = Vec::new();
    let (mut stretched, mut removed) = (0usize, 0usize);
    for (x, s) in stretch.iter().filter_map(|(x, s)| s.as_ref().map(|s| (*x, s))) {
        let da = seg_end.get(&s.start).copied().unwrap_or([0.0; 3]);
        let db = seg_end.get(&s.end).copied().unwrap_or_else(|| sub(da, mul(s.u, dot(da, s.u))));
        let new_len = s.len + dot(sub(db, da), s.u);
        touched.insert(x);
        if new_len < -0.001 {
            let g = guid(m, schema, x);
            return Err(Refusal::new(
                "edit_failed",
                "run_too_short",
                format!("the move would turn the segment {} inside out ({} m)", g.clone().unwrap_or_default(), crate::refusal::m(new_len)),
            )
            .details(json!({"segment": g, "length": new_len}))
            .into());
        }
        if new_len.abs() <= 0.001 {
            short.push((x, mate_of(m, schema, s.start).map(|y| y.0), mate_of(m, schema, s.end).map(|y| y.0)));
            continue;
        }
        if norm(da) > 1e-9 {
            super::ifc_edit::place(m, schema, x, "move", &json!({"dx": da[0], "dy": da[1], "dz": da[2]}), &mut scratch)?;
        }
        if (new_len - s.len).abs() > 1e-9 {
            m.set_attribute(s.solid, 3, IV::Real(new_len / to_m));
            let point = super::ifc_edit::push(m, "IFCCARTESIANPOINT", vec![IV::List(vec![IV::Real(0.0), IV::Real(0.0), IV::Real(new_len / to_m)])]);
            let old_point = m.get(s.end_point_of).and_then(|e| e.attributes.first()).and_then(|v| v.as_ref_id());
            m.set_attribute(s.end_point_of, 0, IV::Ref(point));
            if let Some(op) = old_point {
                super::ifc_edit::collect_garbage(m, schema, vec![op]);
            }
            stretched += 1;
        }
    }
    // a segment that came to nothing: it goes, its neighbours meet
    for (x, a, b) in short {
        let mut gone = Touched::default();
        super::ifc_edit::delete(m, schema, x, &mut gone)?;
        t.deleted.extend(gone.deleted);
        touched.remove(&x);
        if let (Some(a), Some(b)) = (a, b) {
            let mut ops = Vec::new();
            connect_op(&mut ops, IV::Ref(a), IV::Ref(b));
            batch(m, schema, &ops)?;
        }
        removed += 1;
    }
    // every joint of what moved must be closed
    for x in &touched {
        for p in ports_of(m, schema, *x) {
            let Some((q, _)) = mate_of(m, schema, p) else { continue };
            let (a, b) = (port_info(m, schema, &u3, p), port_info(m, schema, &u3, q));
            let gap = norm(sub(a.at, b.at));
            if gap > FOLLOW_TOL {
                let (ga, gb) = (guid(m, schema, p), guid(m, schema, q));
                return Err(Refusal::new(
                    "edit_failed",
                    "run_follow_failed",
                    format!("the network cannot follow the move: a joint would stay {} m open", crate::refusal::m(gap)),
                )
                .details(json!({"ports": [ga, gb], "gap": (gap * 1e6).round() / 1e6}))
                .into());
            }
        }
    }
    for x in touched {
        if !moved_set.contains(&x) {
            if let Some(g) = guid(m, schema, x) {
                if !t.changed.contains(&g) {
                    t.changed.push(g);
                }
            }
        }
    }
    t.info.insert(
        "dragged".into(),
        json!({"moved": rigid.values().filter(|d| norm(**d) >= 1e-9).count(), "stretched": stretched, "removed": removed}),
    );
    Ok(())
}

/// `a x = b` for a 3 x 3 system (Cramer's rule); `None` when it is singular.
fn solve3(a: [[f64; 3]; 3], b: [f64; 3]) -> Option<V3> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(a);
    if d.abs() < 1e-30 {
        return None;
    }
    let mut out = [0.0; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let mut m = a;
        for i in 0..3 {
            m[i][k] = b[i];
        }
        *o = det(m) / d;
    }
    Some(out)
}
