// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `sheet_set`: the sheets of a model with frames, title blocks and numbers. What the model says is gathered here;
//! `sheet/set.rs` puts it on paper, `sheet/check.rs` reads the finished drawings again, and `sheet/memory.rs` carries over
//! what a person has done to the sheets of the time before.

use std::collections::{BTreeSet, HashSet};

use acadrust::CadDocument;
use ifc::EntityId;
use serde_json::{json, Value as J};

use super::ifc_edit::guid;
use super::ifc_mep::{attr, attr_enum, from_sikkatu, name_of};
use super::ifc_penetration::ids_of;
use super::ifc_strength::CARRY;
use super::*;
use crate::refusal::Refusal;
use crate::sheet::own::Own;
use crate::sheet::ready::{Outdated, Ready};
use crate::sheet::set::{self, Ask, House};
use crate::sheet::{check, form, memory, pen};

/// Whether most of the rafters and purlins are of steel.
fn steel_roof(m: &Model, schema: &Schema) -> bool {
    let of = |id: &EntityId| attr_enum(m, schema, *id, "PredefinedType").is_some_and(|t| t == "RAFTER" || t == "PURLIN");
    let all: Vec<EntityId> = ids_of(m, schema, "IfcMember").into_iter().filter(of).collect();
    all.iter().filter(|id| super::ifc_takeoff::steel(m, schema, **id)).count() * 2 > all.len()
}

/// The bars that the lines of a finished drawing stand for.
fn bars_on(doc: &CadDocument) -> Vec<String> {
    let of = |e: &acadrust::entities::EntityType| -> Vec<String> {
        let values = e.common().extended_data.get_record("SKT").map(|r| r.values.as_slice()).unwrap_or_default();
        values.iter().filter_map(|v| if let acadrust::xdata::XDataValue::String(s) = v { s.strip_prefix("bar:").map(str::to_string) } else { None }).collect()
    };
    doc.entities_in_block("*Model_Space").flat_map(of).collect()
}

impl IfcDoc {
    /// `v` is the request, `old` the sheets of the time before with their names, `ready` those that another program has made
    /// (when none are named, those that are among the old ones),
    /// `own` the title block of the organisation,
    /// `changed` the elements that were changed since the strength was reckoned, `file` what the model is called.
    pub(crate) fn sheet_set(&self, v: &J, old: &[(String, CadDocument)], ready: Option<Vec<(String, CadDocument, Option<String>)>>, own: Option<&Own>, changed: &HashSet<String>, file: &str) -> Result<J, ApiErr> {
        let theirs = |d: &CadDocument| memory::recall(d).is_some_and(|m| m.about["kind"] == "ready");
        let ready = ready.unwrap_or_else(|| old.iter().filter(|o| theirs(&o.1)).map(|(n, d)| (n.clone(), d.clone(), None)).collect());
        let mut house = self.house(v, changed, !ready.is_empty())?;
        house.file = file.into();
        for (name, d, sha) in ready {
            let mut one = Ready::read(&name, d)?;
            // of one that has been in a set the file that it was then
            one.sha = one.sha.or(sha);
            // a sheet that comes again takes the place of the one before it
            match house.ready.iter_mut().find(|r| r.file == one.file) {
                Some(r) => *r = one,
                None => house.ready.push(one),
            }
        }
        // those of a section stand by the numbers in their names, whenever they came
        house.ready.sort_by_key(|r| set::letter_of(&r.file).unwrap_or((char::MAX, 0)));
        self.read_against(&mut house, v.get("own_plans").and_then(J::as_bool).unwrap_or(false));
        let planned = house.planned.clone();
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
        let (mut outdated, mut strange) = (0, 0);
        let mut drawn: HashSet<String> = HashSet::new();
        for one in made {
            let key = one.about["key"].as_str().unwrap_or("").to_string();
            let mut told = json!({
                "no": one.about["no"], "kind": one.about["kind"], "name": one.about["name"], "file": set::file_name(&one.about), "paper": one.about["paper"], "scale": one.about["scale"],
            });
            if let Some(s) = one.about["set"].as_str() {
                told["set"] = json!(s);
            }
            if let Some(g) = key.strip_prefix("plan:") {
                told["storey"] = json!(g);
            }
            if one.about["kind"] == "ready" {
                told["from"] = one.about["from"].clone();
                told["other_words"] = one.about["other"].clone();
                if one.about["sha"].is_string() {
                    told["sha"] = one.about["sha"].clone();
                }
                if one.outdated.iter().any(|o| o.how == Outdated::STRANGE) {
                    told["other_house"] = json!(true);
                    strange += 1;
                } else if !one.outdated.is_empty() {
                    told["outdated"] = one.outdated.iter().map(|o| self.differing(o, &one.doc)).collect();
                    outdated += 1;
                }
            }
            if one.about["kind"] == "steel" || one.about["kind"] == "ready" {
                drawn.extend(bars_on(&one.doc));
            }
            let mut doc = match before.iter().position(|b| b.2 == key) {
                // what a person has done to a ready sheet is in it already
                Some(i) if one.about["kind"] == "ready" => {
                    told["old"] = json!(before.remove(i).0);
                    told["state"] = json!("same");
                    let mut doc = one.doc;
                    memory::remember(&mut doc, &one.about);
                    doc
                }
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
        if ask.sets.len() > 1 || !ask.sets[0].letter.is_empty() {
            out["sets"] = ask.sets.iter().map(|s| json!({"letter": s.letter, "mark": s.mark, "designation": s.code})).collect();
        }
        if !planned.is_empty() {
            out["ready_plans"] = planned.iter().map(|(g, n, f)| json!({"storey": g, "name": n, "from": f})).collect();
        }
        for (key, n) in [("outdated", outdated), ("other_house", strange)] {
            if n > 0 {
                out[key] = json!(n);
            }
        }
        if !drawn.is_empty() {
            // of every bar of the model: whether a finished drawing shows it
            let all: Vec<String> = ids_of(&self.model, self.schema, "IfcReinforcingBar").into_iter().filter_map(|id| guid(&self.model, self.schema, id)).collect();
            let missing: Vec<&String> = all.iter().filter(|g| !drawn.contains(*g)).collect();
            // the sheets of another program may show bars that are not in the model yet
            if !all.is_empty() {
                out["bars"] = json!({"total": all.len(), "drawn": all.len() - missing.len(), "missing": missing.iter().take(50).collect::<Vec<_>>()});
            }
        }
        if !before.is_empty() {
            out["gone"] = json!(before.iter().map(|b| b.0).collect::<Vec<_>>());
        }
        Ok(out)
    }

    /// The ready sheets against the model: which of them is the plan of which storey, so that nobody draws it a second time, and
    /// what they show otherwise than the model has it now.
    fn read_against(&self, house: &mut House, own_plans: bool) {
        let mut changed: BTreeSet<String> = BTreeSet::new();
        let mut plans = Vec::new();
        for (g, plan) in std::mem::take(&mut house.plans) {
            let mut there = None;
            for r in house.ready.iter_mut().filter(|r| r.is_plan_of(&plan)) {
                let of = r.differs(&plan);
                changed.extend(of.iter().filter(|o| o.how == "moved").map(|o| o.guid.clone()));
                r.outdated.extend(of);
                there = there.or(Some(r.file.clone()));
            }
            match there {
                Some(file) if !own_plans => house.planned.push((g, plan.name, file)),
                _ => plans.push((g, plan)),
            }
        }
        house.plans = plans;
        let known = |g: &str| super::ifc_edit::find_guid(&self.model, g).is_ok();
        house.ready.iter_mut().for_each(|r| r.outdated_by(&known, &changed));
    }

    /// An element that a ready sheet shows otherwise, by the name it has in the model; one that is gone, by its mark on the sheet.
    fn differing(&self, o: &Outdated, doc: &CadDocument) -> J {
        let (m, schema) = (&self.model, self.schema);
        let name = match super::ifc_edit::find_guid(m, &o.guid) {
            Ok(id) => super::ifc_drawings::said_mark(m, schema, id).or_else(|| name_of(m, schema, id)),
            Err(_) => crate::sheet::ready::mark_on(doc, &o.guid),
        };
        json!({"guid": o.guid, "how": o.how, "name": name})
    }

    /// What the title blocks of this model can say without being told: the names in it.
    pub(crate) fn sheet_names(&self) -> J {
        let (object, building) = self.names();
        json!({"object": object, "building": building, "bars": !ids_of(&self.model, self.schema, "IfcReinforcingBar").is_empty(), "embeds": super::ifc_embed::any(&self.model, self.schema), "sikkatu": self.of_sikkatu(), "zero": self.zero()})
    }

    /// Whether SIKKATU has designed this house.
    fn of_sikkatu(&self) -> bool {
        CARRY.iter().flat_map(|c| ids_of(&self.model, self.schema, c)).any(|id| from_sikkatu(&self.model, self.schema, id))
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

    /// The list of what is cast in with the names of the elements in place of the marks, which are not ours to give.
    fn by_names(&self, mut e: crate::sheet::embeds::Embeds) -> crate::sheet::embeds::Embeds {
        let all = super::ifc_embed::embeds(&self.model, self.schema, &[]);
        for s in &mut e.spots {
            let there = all.iter().find(|x| ((x.f.o[2] - s.level).abs() < 1e-6) && x.guid == s.guid);
            if let Some(n) = there.and_then(|x| x.host).and_then(|h| name_of(&self.model, self.schema, h)) {
                s.host = n;
            }
        }
        e
    }

    fn house(&self, v: &J, changed: &HashSet<String>, ready: bool) -> Result<House, ApiErr> {
        let (m, schema) = (&self.model, self.schema);
        let wants = |what: &str| v.get("what").and_then(J::as_array).is_none_or(|a| a.iter().any(|x| x == what));
        let scene = self.render_scene_net().map_or_else(|| self.render_scene(), |n| &n.scene);
        let height = match v.get("height") {
            None | Some(J::Null) => 1.2,
            Some(x) => x.as_f64().filter(|x| (0.1..=10.0).contains(x)).ok_or_else(|| ApiErr::from(Refusal::bad("param_out_of_range", format!("height must be from 0.1 to 10, not {x}")).param("height")))?,
        };
        let plans = if wants("plans") { ifc_plan::plans(m, schema, scene, height) } else { Vec::new() };
        let carrying: Vec<EntityId> = CARRY.iter().flat_map(|c| ids_of(m, schema, c)).collect();
        let sikkatu = self.of_sikkatu();
        // what SIKKATU has reckoned it draws itself
        let named = |list: &[&str]| v.get("what").and_then(J::as_array).is_some_and(|a| a.iter().filter_map(J::as_str).any(|x| list.contains(&x)));
        let said = named(&["steel", "schemes", "formwork", "nodes"]);
        if sikkatu && said && !ready {
            return Err(Refusal::new("not_supported_for_format", "sikkatu_draws_itself", "the bars of this house were laid by SIKKATU, which draws the sheets of them itself: give those in \"ready\"").param("ready").into());
        }
        let own = !sikkatu;
        let bars = if (wants("bars") || wants("steel") || wants("schemes") || wants("formwork") || wants("nodes")) && !ids_of(m, schema, "IfcReinforcingBar").is_empty() { Some(self.op_rebar_schedule(&json!({"lang": v.get("lang")}), None)?) } else { None };
        let lang = v.get("lang").and_then(J::as_str).unwrap_or("ru");
        // what is cast in is told from the axes and by the marks of the elements: those come with the layouts
        let cast = wants("embeds") && super::ifc_embed::any(m, schema);
        let layouts = wants("schemes") || wants("formwork") || wants("nodes") || cast;
        let (mut pieces, mut schemes, forms, mut embeds, mut nodes) = match &bars {
            Some(b) if own && (wants("steel") || layouts) => self.pieces(b, layouts, wants("formwork"), lang)?,
            // where the elements stand can be drawn of a model without bars as well, when it is asked for by name
            None if own && (said || cast) && layouts => self.pieces(&J::Null, true, wants("formwork") && said, lang)?,
            // in a house of SIKKATU it is ours all the same: there the elements have their names
            _ if cast => { let (_, _, _, e, _) = self.pieces(&J::Null, true, false, lang)?; (Vec::new(), Vec::new(), Vec::new(), self.by_names(e), Vec::new()) }
            _ => Default::default(),
        };
        if bars.is_none() && !said {
            // a model without bars has no other sheet of its concrete unless it was asked for
            pieces.clear();
            schemes.clear();
        }
        if !wants("nodes") {
            nodes.clear();
            schemes.iter_mut().for_each(|s| s.nodes.clear());
        }
        if !cast {
            embeds = Default::default();
        }
        if !wants("schemes") {
            schemes.clear();
        }
        if !wants("steel") {
            // the marks are those that the drawings would have
            pieces.iter_mut().for_each(|p| p.idle = true);
        }
        let unproved = carrying.iter().filter_map(|id| Some((guid(m, schema, *id)?, *id))).filter(|(g, _)| changed.contains(g)).map(|(g, id)| (g, name_of(m, schema, id).unwrap_or_default())).collect();
        let (object, building) = self.names();
        Ok(House {
            plans,
            bars,
            pieces,
            schemes,
            forms,
            embeds,
            nodes,
            object,
            building,
            zero: self.zero(),
            sikkatu,
            columns_in_ground: scene.draws.iter().zip(&scene.infos).any(|(d, i)| i.class == "IfcColumn" && d.bbox.lo[2] < -0.15),
            slabs: !ids_of(m, schema, "IfcSlab").is_empty(),
            unproved,
            ready: Vec::new(),
            planned: Vec::new(),
            steel_roof: steel_roof(m, schema),
            project: ids_of(m, schema, "IfcProject").into_iter().next().and_then(|p| guid(m, schema, p)).unwrap_or_default(),
            file: String::new(),
        })
    }
}
