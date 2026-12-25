// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `grid_axes {storey?}`: the axes of the building (`IfcGrid`) in world metres, each with its tag; `points` as the file has
//! them, `drawn` with their ends out of the building, the way a plan shows them. The screen draws them
//! over the model and measures from them, `view` draws them into a plan, and the sheet of a storey has its dimensions
//! between them.
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_curve::Curves;
use super::ifc_edit::{apply_pt, guid};
use super::ifc_mep::{attr, attr_ref, attr_refs, name_of};
use super::ifc_penetration::ids_of;
use super::ifc_report::r3;
use super::ifc_takeoff::{natural, Reader};
use super::*;
use crate::view::Axis;

/// The axes of every grid; an axis of a kind of curve that is not known is left out.
pub(super) fn axes_of(m: &Model, schema: &Schema) -> Vec<Axis> {
    let Ok(units) = ifc::geometry::units::resolve(m) else { return Vec::new() };
    let curves = Curves { m, schema, length: units.length_to_metres, angle: units.angle_to_radians.unwrap_or(1.0) };
    let reader = Reader::new(m, schema, false).ok();
    let mut out: Vec<Axis> = Vec::new();
    for grid in ids_of(m, schema, "IfcGrid") {
        let Ok(world) = ifc::product_world_transform(m, &units, grid) else { continue };
        let storey = reader.as_ref().and_then(|r| r.storey(grid));
        for (list, family) in [("UAxes", 'u'), ("VAxes", 'v'), ("WAxes", 'w')] {
            for a in attr_refs(m, schema, grid, list) {
                let Some(line) = attr_ref(m, schema, a, "AxisCurve").and_then(|c| curves.line(c)) else { continue };
                out.push(Axis {
                    tag: attr(m, schema, a, "AxisTag").and_then(|t| t.as_text()).unwrap_or_default().trim().to_string(),
                    points: line.points.iter().map(|p| apply_pt(&world, *p)).collect(),
                    family,
                    grid: guid(m, schema, grid).unwrap_or_default(),
                    storey: storey.and_then(|s| guid(m, schema, s)),
                });
            }
        }
    }
    out
}

pub(super) fn op_axes(m: &Model, schema: &Schema, all: &[Axis], bb: &crate::raster::camera::BBox, v: &J) -> Result<J, ApiErr> {
    let want = v.get("storey").and_then(|x| x.as_str()).filter(|s| !s.is_empty());
    let named = |id: EntityId, want: &str| guid(m, schema, id).as_deref() == Some(want) || name_of(m, schema, id).as_deref() == Some(want);
    let storey = match want {
        None => None,
        Some(w) => {
            let found = m.ids_of_type("IFCBUILDINGSTOREY").iter().copied().find(|s| named(*s, w));
            let found = found.ok_or_else(|| ApiErr::from(crate::refusal::Refusal::bad("param_bad_value", format!("\"storey\": the model has no storey {w}")).param("storey")))?;
            guid(m, schema, found)
        }
    };
    let mut list: Vec<&Axis> = all.iter().filter(|a| storey.is_none() || a.storey == storey || a.storey.is_none()).collect();
    list.sort_by_key(|a| (a.grid.clone(), a.family, natural(&a.tag)));
    let metres = |p: &[[f64; 3]]| p.iter().map(|p| p.map(r3)).collect::<Vec<_>>();
    let out = 0.05 * (bb.hi[0] - bb.lo[0]).max(bb.hi[1] - bb.lo[1]).max(0.0);
    let axes: Vec<J> = list
        .iter()
        .map(|a| json!({"tag": a.tag, "family": a.family.to_string(), "grid": a.grid, "storey": a.storey, "points": metres(&a.points), "drawn": metres(&a.drawn(bb, out))}))
        .collect();
    Ok(json!({"total": axes.len(), "axes": axes}))
}
