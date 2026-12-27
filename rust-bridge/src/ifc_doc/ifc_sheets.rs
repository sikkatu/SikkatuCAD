// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `sheet_set`: the sheets of a model with frames, title blocks and numbers. What the model says is gathered here;
//! `sheet/set.rs` puts it on paper, `sheet/check.rs` reads the finished drawings again, and `sheet/memory.rs` carries over
//! what a person has done to the sheets of the time before.

use std::collections::HashSet;

use acadrust::CadDocument;
use ifc::EntityId;
use serde_json::{json, Value as J};

use super::ifc_edit::guid;
use super::ifc_mep::{attr, from_sikkatu, name_of};
use super::ifc_penetration::ids_of;
use super::*;
use crate::refusal::Refusal;
use crate::sheet::own::Own;
use crate::sheet::set::{self, Ask, House};
use crate::sheet::{check, form, memory, pen};

/// The classes whose strength somebody has to reckon.
const CARRY: &[&str] = &["IfcSlab", "IfcColumn", "IfcBeam", "IfcFooting", "IfcPile", "IfcWall", "IfcMember", "IfcStairFlight"];

impl IfcDoc {
    /// `v` is the request, `old` the sheets of the time before with their names, `own` the title block of the organisation,
    /// `changed` the elements that were changed since the strength was reckoned, `file` what the model is called.
    pub(crate) fn sheet_set(&self, v: &J, old: &[(String, CadDocument)], own: Option<&Own>, changed: &HashSet<String>, file: &str) -> Result<J, ApiErr> {
        let mut house = self.house(v, changed)?;
        house.file = file.into();
        let ask = Ask::of(v, &house, own)?;
        let made = set::make(&mut house, &ask)?;
        let mut before: Vec<(&str, &CadDocument, String)> = Vec::new();
        for (name, doc) in old {
            let Some(m) = memory::recall(doc) else {
                return Err(Refusal::bad("sheet_no_memory", format!("{name} does not remember that the program made it: another program has saved it without that record")).param("old").details(json!({"file": name})).into());
            };
            before.push((name, doc, m.about["key"].as_str().unwrap_or("").to_string()));
        }
        let dry = v.get("dry").and_then(J::as_bool).unwrap_or(false);
        let mut sheets = Vec::new();
        let mut problems = 0;
        for one in made {
            let key = one.about["key"].as_str().unwrap_or("").to_string();
            let mut told = json!({
                "no": one.about["no"], "kind": one.about["kind"], "name": one.about["name"], "file": set::file_name(&one.about), "paper": one.about["paper"], "scale": one.about["scale"],
            });
            if let Some(g) = key.strip_prefix("plan:") {
                told["storey"] = json!(g);
            }
            let mut doc = match before.iter().position(|b| b.2 == key) {
                Some(i) => {
                    let (name, was, _) = before.remove(i);
                    let (doc, report) = memory::renewed(was, &one.doc, &one.about)?;
                    told["old"] = json!(name);
                    for (k, x) in report.as_object().into_iter().flatten() {
                        told[k] = x.clone();
                    }
                    doc
                }
                None => {
                    if !old.is_empty() {
                        told["state"] = json!("new");
                    }
                    let mut doc = one.doc;
                    crate::dim_build::add_blocks(&mut doc);
                    memory::remember(&mut doc, &one.about);
                    doc
                }
            };
            let mut found = check::check(&doc)["problems"].take();
            if let Some(list) = found.as_array_mut() {
                list.extend(one.tight.iter().map(|g| json!({"code": "graph_too_long", "graph": g})));
                problems += list.len();
            }
            told["problems"] = found;
            if !dry {
                if let (Some(p), Some(k)) = (one.about["paper"].as_str().and_then(form::Paper::of), one.about["scale"].as_f64()) {
                    pen::reach(&mut doc, &[0.0, 0.0, p.size[0] * k, p.size[1] * k]);
                }
                told["text"] = json!(pen::text_of(doc).map_err(|m| err("internal", m))?);
            }
            sheets.push(told);
        }
        let mut out = json!({"format": "dxf", "total": sheets.len(), "problems": problems, "sheets": sheets});
        if !before.is_empty() {
            out["gone"] = json!(before.iter().map(|b| b.0).collect::<Vec<_>>());
        }
        Ok(out)
    }

    /// What the title blocks of this model can say without being told: the names in it.
    pub(crate) fn sheet_names(&self) -> J {
        let (object, building) = self.names();
        json!({"object": object, "building": building, "bars": !ids_of(&self.model, self.schema, "IfcReinforcingBar").is_empty(), "zero": self.zero()})
    }

    fn names(&self) -> (String, String) {
        let (m, schema) = (&self.model, self.schema);
        let called = |class: &str| {
            let id = ids_of(m, schema, class).into_iter().next()?;
            let long = attr(m, schema, id, "LongName").and_then(|v| v.as_text()).map(str::to_string);
            long.filter(|t| !t.trim().is_empty()).or_else(|| name_of(m, schema, id)).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
        };
        (called("IfcProject").unwrap_or_default(), called("IfcBuilding").unwrap_or_default())
    }

    /// The height of the zero of the building over the sea, when the model has one that is not nothing.
    fn zero(&self) -> Option<f64> {
        let (m, schema) = (&self.model, self.schema);
        let id = ids_of(m, schema, "IfcBuilding").into_iter().next()?;
        let z = attr(m, schema, id, "ElevationOfRefHeight").and_then(|v| v.as_f64())? * self.length_unit().map_or(1.0, |u| u.1);
        Some(z).filter(|z| z.is_finite() && z.abs() > 0.0005)
    }

    fn house(&self, v: &J, changed: &HashSet<String>) -> Result<House, ApiErr> {
        let (m, schema) = (&self.model, self.schema);
        let wants = |what: &str| v.get("what").and_then(J::as_array).is_none_or(|a| a.iter().any(|x| x == what));
        let scene = self.render_scene_net().map_or_else(|| self.render_scene(), |n| &n.scene);
        let height = match v.get("height") {
            None | Some(J::Null) => 1.2,
            Some(x) => x.as_f64().filter(|x| (0.1..=10.0).contains(x)).ok_or_else(|| ApiErr::from(Refusal::bad("param_out_of_range", format!("height must be from 0.1 to 10, not {x}")).param("height")))?,
        };
        let plans = if wants("plans") { ifc_plan::plans(m, schema, scene, height) } else { Vec::new() };
        let bars = if wants("bars") && !ids_of(m, schema, "IfcReinforcingBar").is_empty() { Some(self.op_rebar_schedule(&json!({"lang": v.get("lang")}), None)?) } else { None };
        let carrying: Vec<EntityId> = CARRY.iter().flat_map(|c| ids_of(m, schema, c)).collect();
        let unproved = carrying.iter().filter_map(|id| Some((guid(m, schema, *id)?, *id))).filter(|(g, _)| changed.contains(g)).map(|(g, id)| (g, name_of(m, schema, id).unwrap_or_default())).collect();
        let sikkatu = carrying.iter().any(|id| from_sikkatu(m, schema, *id));
        let (object, building) = self.names();
        Ok(House {
            plans,
            bars,
            object,
            building,
            zero: self.zero(),
            sikkatu,
            columns_in_ground: scene.draws.iter().zip(&scene.infos).any(|(d, i)| i.class == "IfcColumn" && d.bbox.lo[2] < -0.15),
            slabs: !ids_of(m, schema, "IfcSlab").is_empty(),
            unproved,
            project: ids_of(m, schema, "IfcProject").into_iter().next().and_then(|p| guid(m, schema, p)).unwrap_or_default(),
            file: String::new(),
        })
    }
}
