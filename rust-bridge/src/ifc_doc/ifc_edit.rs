// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Phase 6 (supreme spec 9.2-9.5), the IFC half: edit actions on an `openbim-ifc` model.
//!
//! Every edit runs inside `Inverse::record`, so the library hands back the exact inverse of what changed
//! (undo/redo without copying the model) and the lists of created / removed / modified entities. Actions look
//! the target up by `GlobalId`, check every argument *before* the first write, and do the writing with the
//! library's own calls (`set_attribute_by_name`, `apply_property_edits`) or with plain `Model` writes for
//! placements and relationships. A batch is one history entry.
//!
//! Actions: `set_attr`, `set_prop`, `move`, `rotate`, `delete`, `retype`, `assign_storey`; the authoring actions of
//! `ifc_author.rs`, `ifc_opening.rs` and (stage C10) `ifc_mep.rs`.
use std::collections::HashSet;

use ifc::geometry::Transform;
use ifc::{DeclaredType, Entity, Guid, Inverse, SimpleType};
use serde_json::{json, Map, Value as J};

use super::ifc_built::Change;
use super::*;
use crate::refusal::Refusal;

pub(super) type IV = ifc::Value;

/// What one edit (or a batch) touched; GUIDs of the entities that have a `GlobalId`.
#[derive(Default, Clone)]
pub(crate) struct Touched {
    pub changed: Vec<String>,
    pub created: Vec<String>,
    pub deleted: Vec<String>,
    /// Extra facts of the action (old and new values, the new world position ...).
    pub info: Map<String, J>,
}

impl Touched {
    fn merge(&mut self, other: Touched) {
        for (to, from) in [
            (&mut self.changed, other.changed),
            (&mut self.created, other.created),
            (&mut self.deleted, other.deleted),
        ] {
            for g in from {
                if !to.contains(&g) {
                    to.push(g);
                }
            }
        }
    }
}

/// The findings of one validation run, to tell the new ones from the old ones after an edit.
#[derive(Clone)]
pub(crate) struct Findings {
    pub errors: usize,
    pub warnings: usize,
    keys: HashSet<String>,
    /// `(key, is_error, json)` of every finding, errors first.
    items: Vec<(String, bool, J)>,
}

impl Findings {
    /// Findings that are not in `base`: `(is_error, json)`.
    fn new_since(&self, base: &Findings) -> Vec<(bool, J)> {
        self.items
            .iter()
            .filter(|(k, _, _)| !base.keys.contains(k))
            .map(|(_, e, j)| (*e, j.clone()))
            .collect()
    }
}

/// The result of running a list of edits.
pub(crate) struct IfcDone {
    /// Edits that ran (a non-atomic batch may have more edits than that).
    pub applied: usize,
    /// The step is in the undo history (false when the edits changed nothing).
    pub pushed: bool,
    pub touched: Touched,
    pub validate: Option<J>,
    pub warning_level: Option<&'static str>,
    /// Per edit: `{ok:true,...}` or `{ok:false,error:{...}}` (only a non-atomic batch has failures).
    pub results: Vec<J>,
}

pub(super) fn bad(msg: impl Into<String>) -> ApiErr {
    err("bad_args", msg)
}

/// `"#<index>: <code>: <message>"`, the shape `api_global::call` turns into `edit_failed` with an `index`.
pub(crate) fn edit_failed(index: usize, cause: &ApiErr) -> ApiErr {
    ("edit_failed".to_string(), format!("#{index}: {}: {}", cause.0, cause.1))
}

// ------------------------------------------------------------------------------------------------ running

/// Elements (`IfcElement` but not openings and other feature elements) and storeys of a model: what an edit must not
/// take down to none (C18.3).
fn elements_and_storeys(m: &Model, schema: &Schema) -> (usize, usize) {
    let mut elements = 0;
    for class in schema.subtypes("IfcElement") {
        if schema.entity(class).is_some_and(|e| !e.abstract_) && !schema.is_a(class, "IfcFeatureElement") {
            elements += m.ids_of_type(&class.to_ascii_uppercase()).len();
        }
    }
    (elements, m.ids_of_type("IFCBUILDINGSTOREY").len())
}

impl IfcDoc {
    /// `mep_check` of the model as it is (for `check` of an edit).
    pub(crate) fn mep_check_now(&self) -> Option<J> {
        super::ifc_mep::op_mep_check(&self.model, self.schema, super::ifc_mep::GAP_TOL).ok()
    }

    /// C16: `model_check` of the model as it is now (for `check` of an edit).
    pub(crate) fn model_check_now(&self) -> Option<J> {
        super::ifc_check::op_model_check(&self.model, self.schema, &json!({"rebar": false}), Some(self)).ok()
    }

    /// The findings of the reinforcement of these elements.
    pub(crate) fn rebar_check_now(&self, guids: &[String]) -> Option<J> {
        let known: Vec<&String> = guids.iter().filter(|g| find_guid(&self.model, g).is_ok()).collect();
        if known.is_empty() {
            return None;
        }
        self.op_rebar_check(&json!({"guids": known})).ok()
    }

    pub(crate) fn is_wall(&self, guid: &str) -> bool {
        find_guid(&self.model, guid).is_ok_and(|id| is_a(&self.model, self.schema, id, "IfcWall"))
    }

    /// Whether the section of an element is a circle.
    pub(crate) fn is_round(&self, guid: &str) -> bool {
        find_guid(&self.model, guid).is_ok_and(|id| super::ifc_prism::Prism::of(&self.model, self.schema, id).is_ok_and(|p| p.form == super::ifc_prism::Form::Round))
    }

    pub(crate) fn name_of_guid(&self, guid: &str) -> Option<String> {
        find_guid(&self.model, guid).ok().and_then(|id| self.name_of(id))
    }

    /// Validate and keep the findings (spec 9.5). `Err` when the schema has no validator.
    pub(crate) fn findings(&self) -> Result<Findings, ApiErr> {
        crate::edit::guarded(|| self.findings_now())
    }

    fn findings_now(&self) -> Result<Findings, ApiErr> {
        let report = ifc::validate::validate_declared(&self.model)
            .map_err(|e| err("not_supported_for_format", format!("validate: {e}")))?;
        let mut f = Findings {
            errors: 0,
            warnings: 0,
            keys: HashSet::new(),
            items: Vec::new(),
        };
        let mut known = HashSet::new();
        for x in report.findings() {
            let is_error = match x.severity {
                ifc::validate::Severity::Error | ifc::validate::Severity::EvaluationError => true,
                ifc::validate::Severity::Warning => false,
                _ => continue,
            };
            let entity = match &x.path {
                ifc::validate::Path::Entity(id) => Some(*id),
                ifc::validate::Path::Attribute { entity, .. } => Some(*entity),
                _ => None,
            };
            known.insert((entity, x.rule.rsplit('.').next().unwrap_or_default().to_string()));
            let key = format!("{}|{}|{}", x.rule, x.path, x.message);
            if is_error {
                f.errors += 1;
            } else {
                f.warnings += 1;
            }
            f.keys.insert(key.clone());
            f.items.push((
                key,
                is_error,
                json!({
                    "id": entity.map(|e| e.0),
                    "guid": entity.and_then(|e| self.guid_of(e)),
                    "rule": x.rule,
                    "severity": x.severity.to_string(),
                    "path": x.path.to_string(),
                    "msg": x.message,
                }),
            ));
        }
        for v in self.broken_geometry(&known) {
            let key = format!("{}|{}|{}", v.rule, v.entity, v.detail);
            f.errors += 1;
            f.keys.insert(key.clone());
            f.items.push((key, true, self.geometry_finding(&v)));
        }
        Ok(f)
    }

    /// Apply `edits`. `batch` = it came as `edit_batch`; `atomic` = all or nothing; `validate` = compare the
    /// findings before and after (`baseline` is the cached run for the model as it is now).
    ///
    /// The whole call is one step of `history`: the library chains the steps (an undo moves the revision, so a
    /// step recorded earlier is re-based by the history, never applied by hand). A refused call leaves the model
    /// and the history as they were.
    pub(crate) fn edit_batch(
        &mut self,
        edits: &[J],
        batch: bool,
        atomic: bool,
        validate: bool,
        allow_empty: bool,
        baseline: &mut Option<Findings>,
        history: &mut ifc::History,
    ) -> Result<IfcDone, ApiErr> {
        // Every edit is read before the first write: a typo in the last one must not leave the first applied.
        for (i, e) in edits.iter().enumerate() {
            if let Err(cause) = check_shape(e) {
                return Err(if batch { edit_failed(i, &cause) } else { cause });
            }
        }
        let mut have_base = false;
        if validate {
            if baseline.is_none() {
                *baseline = self.findings().ok();
            }
            have_base = baseline.is_some();
        } else {
            *baseline = None;
        }
        let schema = self.schema;
        let counts_before = elements_and_storeys(&self.model, schema);
        let mut touched = Touched::default();
        let mut results: Vec<J> = Vec::new();
        let mut applied = 0usize;
        let mut failure: Option<(usize, ApiErr)> = None;
        let ((), inverse) = Inverse::record(&mut self.model, |m| {
            for (i, e) in edits.iter().enumerate() {
                let (res, inv) = Inverse::record(m, |m| crate::edit::guarded(|| apply_one(m, schema, e)));
                match res {
                    Ok(t) => {
                        let mut line = json!({"ok": true, "action": e["action"], "target": e["target"]});
                        line["changed"] = json!(t.changed);
                        line["created"] = json!(t.created);
                        line["deleted"] = json!(t.deleted);
                        for (k, v) in &t.info {
                            line[k.as_str()] = v.clone();
                        }
                        results.push(line);
                        if !batch {
                            touched.info = t.info.clone(); // a single edit reports its facts at the top of the reply
                        }
                        touched.merge(t);
                        applied += 1;
                    }
                    Err(cause) => {
                        // The edit may have written before it failed: put its own writes back.
                        let _ = inv.apply(m);
                        if atomic || !batch {
                            failure = Some((i, cause));
                            return;
                        }
                        results.push(json!({
                            "ok": false, "action": e["action"], "target": e["target"],
                            "error": crate::refusal::error_json(&cause.0, &cause.1),
                        }));
                    }
                }
            }
        });
        let pushed = !inverse.is_empty();
        let written = inverse.summary(&self.model); // of taking it back: `created` are those that the edit removed
        // One spare place, so that a step that has to be taken back never pushes the oldest real step out.
        history.set_limit(crate::edit::MAX_UNDO + 1);
        history.push(inverse);
        let drop_step = |this: &mut Self, history: &mut ifc::History| {
            if pushed {
                let _ = history.rollback(&mut this.model);
            }
            history.set_limit(crate::edit::MAX_UNDO);
            // the model is as it was, and so is everything built from it
        };
        if let Some((i, cause)) = failure {
            drop_step(self, history);
            return Err(if batch { edit_failed(i, &cause) } else { cause });
        }
        // C18.3: an edit that leaves the model without elements or without storeys is refused unless asked for
        let counts_after = elements_and_storeys(&self.model, schema);
        let wiped = (counts_before.0 > 0 && counts_after.0 == 0) || (counts_before.1 > 0 && counts_after.1 == 0);
        if pushed && wiped && !allow_empty {
            drop_step(self, history);
            let (what, before) = if counts_after.0 == 0 && counts_before.0 > 0 {
                ("elements", counts_before.0)
            } else {
                ("storeys", counts_before.1)
            };
            let msg = if what == "elements" {
                format!("the edit would leave the model without elements ({before} before it): pass \"allow_empty\": true to do it, or start a new model with new_ifc")
            } else {
                format!("the edit would leave the model without storeys ({before} before it): pass \"allow_empty\": true to do it, or start a new model with new_ifc")
            };
            return Err(crate::refusal::Refusal::new("edit_failed", "model_wipe", msg)
                .param("allow_empty")
                .details(json!({"elements_before": counts_before.0, "storeys_before": counts_before.1,
                    "elements_after": counts_after.0, "storeys_after": counts_after.1}))
                .into());
        }
        if !pushed {
            history.set_limit(crate::edit::MAX_UNDO);
            return Ok(IfcDone {
                applied,
                pushed,
                touched,
                validate: None,
                warning_level: None,
                results,
            });
        }
        let mut validate_json = None;
        let mut warning_level = None;
        if have_base {
            if let Ok(after) = self.findings() {
                let base = baseline.as_ref().expect("a baseline was taken above");
                let new = after.new_since(base);
                let new_errors = new.iter().filter(|x| x.0).count();
                let new_warnings = new.len() - new_errors;
                if new_errors > 0 && atomic {
                    let first: Vec<J> = new.iter().filter(|x| x.0).take(5).map(|x| x.1.clone()).collect();
                    // the model is back where it was, and so are the findings kept in `baseline`
                    drop_step(self, history);
                    return Err((
                        "edit_failed".to_string(),
                        format!(
                            "validate: the change adds {new_errors} error(s) and was undone; first: {}",
                            J::Array(first)
                        ),
                    ));
                }
                if new_errors > 0 {
                    warning_level = Some("error");
                }
                validate_json = Some(json!({
                    "errors": after.errors,
                    "warnings": after.warnings,
                    "new_errors": new_errors,
                    "new_warnings": new_warnings,
                    "new": new.iter().take(50).map(|x| x.1.clone()).collect::<Vec<_>>(),
                    "new_truncated": new.len() > 50,
                }));
                *baseline = Some(after);
            } else {
                *baseline = None;
            }
        }
        let mut change = Change::default();
        if !(written.created.is_empty() && written.modified.is_empty()) && history.undo(&mut self.model).is_ok() {
            // the model as it was before the edit, for a moment
            change.see_before(&self.model, schema, &written);
            history.redo(&mut self.model).map_err(|e| err("internal", format!("the edit could not be brought back: {e}")))?;
        }
        change.see_after(&self.model, schema, &written);
        self.changed(change);
        history.set_limit(crate::edit::MAX_UNDO);
        Ok(IfcDone {
            applied,
            pushed,
            touched,
            validate: validate_json,
            warning_level,
            results,
        })
    }
}

impl IfcDoc {
    /// Undo or redo the newest step of `history`; `Err` (nothing applied) when the model was changed outside it.
    pub(crate) fn step_history(&mut self, history: &mut ifc::History, undo: bool) -> Result<(), ApiErr> {
        let lost = |e| err("internal", format!("the history does not describe the model any more: {e}"));
        let written = if undo { history.peek_undo(&self.model) } else { history.peek_redo(&self.model) }.map_err(lost)?;
        let mut change = Change::default();
        change.see_before(&self.model, self.schema, &written);
        if undo { history.undo(&mut self.model) } else { history.redo(&mut self.model) }.map_err(lost)?;
        change.see_after(&self.model, self.schema, &written);
        self.changed(change);
        Ok(())
    }
}

/// The checks that need no model: `action` is known and the arguments have the right shape.
fn check_shape(e: &J) -> Result<(), ApiErr> {
    if !e.is_object() {
        return Err(bad("an edit must be a JSON object {target, action, params}"));
    }
    let action = e
        .get("action")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("an edit needs \"action\""))?;
    if !ACTIONS.contains(&action) {
        return Err(bad(format!(
            "unknown action: {action} (IFC knows: {})",
            ACTIONS.join(", ")
        )));
    }
    if e.get("target").and_then(|x| x.as_str()).is_none()
        && !super::ifc_author::needs_no_target(action)
        && !super::ifc_mep::needs_no_target(action)
        && action != "set_prop_batch"
        && action != "number_rebar"
        && action != "add_penetrations"
        && action != "build"
    {
        return Err(bad("an edit needs \"target\" (the GlobalId of the element)"));
    }
    Ok(())
}

/// The IFC actions (spec 9.2, and the authoring of phase 6A in `ifc_author.rs`).
pub(crate) const ACTIONS: &[&str] = &[
    "set_attr",
    "set_prop",
    "set_prop_batch",
    "number_rebar",
    "move",
    "rotate",
    "delete",
    "retype",
    "assign_storey",
    // Phase 6A (ifc_author.rs)
    "add_storey",
    "add_wall",
    "add_slab",
    "add_column",
    "add_beam",
    "add_opening",
    "add_door",
    "add_window",
    "clone",
    // Stage C5 (ifc_opening.rs)
    "slide",
    "resize_opening",
    "move_normal",
    // Stage C10 (ifc_mep.rs)
    "add_element",
    "add_type",
    "add_preset",
    "add_run",
    "add_port",
    "connect",
    "disconnect",
    "add_system",
    "assign_system",
    "unassign_system",
    // Stage C12 (ifc_network.rs)
    "split_run",
    // Stage C17 (ifc_penetration.rs)
    "add_penetrations",
    // Stage C14 (ifc_walls.rs, ifc_spaces.rs)
    "split_wall", "set_wall_layers", "add_boundary", "add_spaces",
    // C27 (ifc_take_over.rs)
    "take_over_walls",
    // ZhB-4 (ifc_resize.rs, ifc_concrete.rs)
    "resize", "set_concrete",
    // ZhB-5 (ifc_lay_rebar.rs)
    "lay_rebar", "freeze_rebar",
    // ZhB-8 (ifc_joint.rs, ifc_pour.rs)
    "add_joint", "swap_joint", "write_pours",
    // ZhB-8 (ifc_embed.rs)
    "add_embed",
    // C14.5, C14.7, C15, C18.8
    "add_covering", "duplicate_storey", "stair_fit", "build",
];

pub(super) fn guid(model: &Model, schema: &Schema, id: ifc::EntityId) -> Option<String> {
    ifc::root_identity(model, schema, id)
        .and_then(|w| w.global_id)
        .map(str::to_string)
}

pub(super) fn params(e: &J) -> J {
    match e.get("params") {
        Some(p) if p.is_object() => p.clone(),
        _ => json!({}),
    }
}

pub(super) fn num(p: &J, key: &str) -> Result<Option<f64>, ApiErr> {
    match p.get(key) {
        None | Some(J::Null) => Ok(None),
        Some(v) => match v.as_f64() {
            Some(x) if x.is_finite() => Ok(Some(x)),
            _ => Err(Refusal::bad("param_not_number", format!("\"{key}\" must be a finite number")).param(key).into()),
        },
    }
}

pub(super) fn text<'a>(p: &'a J, key: &str) -> Result<&'a str, ApiErr> {
    p.get(key).and_then(|x| x.as_str()).filter(|s| !s.is_empty()).ok_or_else(|| {
        Refusal::bad("param_missing", format!("params need \"{key}\" (non-empty text)")).param(key).into()
    })
}

/// The entity a GlobalId names (one only).
pub(super) fn find_guid(model: &Model, text: &str) -> Result<ifc::EntityId, ApiErr> {
    let g = Guid::parse(text)
        .ok_or_else(|| ApiErr::from(Refusal::bad("not_a_guid", format!("{text} is not a GlobalId"))))?;
    match model.global_id_candidates(&g) {
        [] => Err(Refusal::new("not_found", "target_not_found", format!("no entity with guid {text}"))
            .details(json!({"guid": text}))
            .fix(json!({"op": "find", "selector": "IfcElement", "limit": 50}))
            .into()),
        [one] => Ok(*one),
        many => Err(bad(format!("guid {text} is not unique ({} entities)", many.len()))),
    }
}

pub(super) fn is_a(model: &Model, schema: &Schema, id: ifc::EntityId, ancestor: &str) -> bool {
    model.get(id).is_some_and(|e| schema.is_a(&e.type_name, ancestor))
}

/// [`apply_one`] for the actions of `build` (C18.8).
pub(super) fn apply_one_pub(m: &mut Model, schema: &'static Schema, e: &J) -> Result<Touched, ApiErr> {
    apply_one(m, schema, e)
}

fn apply_one(m: &mut Model, schema: &'static Schema, e: &J) -> Result<Touched, ApiErr> {
    // C14: what a deleting edit must know afterwards about the walls it may remove
    let action = e["action"].as_str().unwrap_or("");
    let walls_before = matches!(action, "delete" | "retype").then(|| super::ifc_walls::before(m, schema));
    let layers_before = super::ifc_layers::before(m, schema, action);
    let held = super::ifc_strength::bar_of(m, schema, action, e["target"].as_str());
    let mut t = apply_action(m, schema, e)?;
    #[cfg(test)]
    crate::edit::broken::here();
    // C14: the joins of walls, then the rooms they bound, in the same step
    super::ifc_walls::follow(m, schema, walls_before.as_ref(), &mut t)?;
    if action != "add_spaces" {
        super::ifc_spaces::follow(m, schema, walls_before.as_ref(), &mut t)?;
    }
    // C14.5: slabs and coverings of rooms take the rooms' new contours
    super::ifc_room_parts::follow(m, schema, &mut t)?;
    // C15.5: the openings stairs cut in the slab above follow them
    super::ifc_stairs::follow(m, schema, &mut t)?;
    // C17.2: openings derived from segments follow them, in the same step
    if e["action"].as_str() != Some("add_penetrations") {
        super::ifc_penetration::follow(m, schema, &mut t)?;
    }
    // the openings of a wall go through the layers in front of it
    super::ifc_layers::follow(m, schema, layers_before, &mut t)?;
    // ZhB-8: a construction joint goes through what is there now
    super::ifc_joint::follow(m, schema, &mut t)?;
    // ZhB-8: what is cast in stays flush with its face
    super::ifc_embed::follow(m, schema, &mut t)?;
    // ZhB-5: bars that were laid by a rule are laid again when their concrete has changed
    if !matches!(action, "lay_rebar" | "freeze_rebar" | "number_rebar" | "set_attr" | "set_prop" | "set_prop_batch") {
        super::ifc_lay_rebar::follow(m, schema, &mut t)?;
    }
    // what nobody has reckoned as it is now says so itself, wherever the file goes
    super::ifc_strength::follow(m, schema, action, e["target"].as_str(), held.as_deref(), &t)?;
    Ok(t)
}

fn apply_action(m: &mut Model, schema: &'static Schema, e: &J) -> Result<Touched, ApiErr> {
    check_shape(e)?;
    let action = e["action"].as_str().unwrap_or_default();
    if action == "add_penetrations" {
        let mut t = Touched::default();
        super::ifc_penetration::add_penetrations(m, schema, &params(e), &mut t)?;
        return Ok(t);
    }
    if super::ifc_author::needs_no_target(action) {
        let mut t = Touched::default();
        super::ifc_author::run(m, schema, action, None, &params(e), &mut t)?;
        return Ok(t);
    }
    if super::ifc_mep::needs_no_target(action) {
        let mut t = Touched::default();
        super::ifc_mep::run(m, schema, action, None, &params(e), &mut t)?;
        return Ok(t);
    }
    if action == "set_prop_batch" {
        let mut t = Touched::default();
        set_prop_batch(m, schema, &params(e), &mut t)?;
        return Ok(t);
    }
    if action == "number_rebar" {
        let mut t = Touched::default();
        super::ifc_position::number_rebar(m, schema, &mut t)?;
        return Ok(t);
    }
    if action == "build" {
        let mut t = Touched::default();
        super::ifc_build::build(m, schema, &params(e), &mut t)?;
        return Ok(t);
    }
    let target = find_guid(m, e["target"].as_str().unwrap_or_default())?;
    if !is_a(m, schema, target, "IfcRoot") {
        return Err(bad("the target has no GlobalId (it is not an IfcRoot)"));
    }
    // a joint is its plane: moved by hand it would say one thing and show another
    if !matches!(action, "delete" | "set_attr" | "set_prop" | "swap_joint") && super::ifc_joint::is_joint(m, schema, target) {
        return Err(Refusal::new("not_supported_for_format", "joint_stays", "a construction joint is not moved or changed: delete it and set another one").into());
    }
    let p = params(e);
    let mut t = Touched::default();
    let tg = guid(m, schema, target).unwrap_or_default();
    // C12.12, C12.13: what is on the element moves with it; C14.3: walls joined to a wall follow it
    let mounted = if matches!(action, "move" | "rotate" | "move_normal") { super::ifc_mount::snapshot(m, schema, target) } else { None };
    let joined = if matches!(action, "move" | "rotate" | "move_normal") && p.get("drag_joined").and_then(|x| x.as_bool()).unwrap_or(false) {
        super::ifc_walls::joined_before(m, schema, target)
    } else {
        None
    };
    let orphans = if action == "delete" { super::ifc_mount::orphans_of(m, schema, target) } else { Vec::new() };
    match action {
        "set_attr" => set_attr(m, schema, target, &p, &mut t)?,
        "set_prop" => set_prop(m, schema, target, &p, &mut t)?,
        "move" | "rotate" => {
            // C12.1: with `drag_runs` the pipes and ducts connected to the element follow it
            let drag = p.get("drag_runs").and_then(|x| x.as_bool()).unwrap_or(false);
            let before = if drag { super::ifc_network::port_positions(m, schema, target) } else { Vec::new() };
            place(m, schema, target, action, &p, &mut t)?;
            super::ifc_lay_rebar::after_move(m, schema, target, &mut t)?;
            if !before.is_empty() {
                super::ifc_network::drag(m, schema, target, &before, &mut t)?;
            }
        }
        "delete" => {
            // C12.3: with `heal`, a piece taken out of a run leaves no gap when its neighbours face each other
            let plan = super::ifc_network::heal_plan(m, schema, target, &p);
            super::ifc_lay_rebar::before_delete(m, schema, target)?;
            // steel that is cast in goes with its concrete
            let cast_in = super::ifc_embed::cast_into(m, schema, target);
            delete(m, schema, target, &mut t)?;
            for e in cast_in.into_iter().filter(|e| *e != target) {
                if m.contains(e) {
                    delete(m, schema, e, &mut t)?;
                }
            }
            if let Some(plan) = plan {
                super::ifc_network::heal(m, schema, plan, &mut t)?;
            }
        }
        "retype" => retype(m, schema, target, &p, &mut t)?,
        "assign_storey" => assign_storey(m, schema, target, &p, &mut t)?,
        a if super::ifc_author::is_author_action(a) => {
            super::ifc_author::run(m, schema, a, Some(target), &p, &mut t)?
        }
        a if super::ifc_opening::is_opening_action(a) => super::ifc_opening::run(m, schema, a, target, &p, &mut t)?,
        a if super::ifc_mep::is_mep_action(a) => super::ifc_mep::run(m, schema, a, Some(target), &p, &mut t)?,
        a if super::ifc_network::is_network_action(a) => super::ifc_network::run(m, schema, a, target, &p, &mut t)?,
        "split_wall" => super::ifc_walls::split_wall(m, schema, target, &p, &mut t)?,
        "duplicate_storey" => super::ifc_storey_copy::duplicate_storey(m, schema, target, &p, &mut t)?,
        "stair_fit" => super::ifc_stairs::stair_fit(m, schema, target, &p, &mut t)?,
        "set_wall_layers" => super::ifc_walls::set_wall_layers(m, schema, target, &p, &mut t)?,
        "resize" => super::ifc_resize::resize(m, schema, target, &p, &mut t)?,
        "set_concrete" => super::ifc_concrete::set_concrete(m, schema, target, &p, &mut t)?,
        "lay_rebar" => super::ifc_lay_rebar::lay_rebar(m, schema, target, &p, &mut t)?,
        "add_joint" => super::ifc_joint::add_joint(m, schema, target, &p, &mut t)?,
        "swap_joint" => super::ifc_joint::swap_joint(m, schema, target, &mut t)?,
        "add_embed" => super::ifc_embed::add_embed(m, schema, target, &p, &mut t)?,
        "freeze_rebar" => super::ifc_lay_rebar::freeze_rebar(m, schema, target, &p, &mut t)?,
        _ => return Err(bad(format!("unknown action: {action}"))),
    }
    if let Some(j) = joined {
        super::ifc_walls::drag_joined(m, schema, target, j, &mut t)?;
    }
    if let Some(snap) = mounted {
        super::ifc_mount::follow(m, schema, snap, &mut t)?;
    }
    let orphans: Vec<String> = orphans.into_iter().filter(|g| find_guid(m, g).is_ok()).collect();
    if !orphans.is_empty() {
        t.info.insert("orphaned_mounted".into(), json!(orphans));
    }
    if action != "delete" && action != "clone" && !t.changed.contains(&tg) && !tg.is_empty() {
        t.changed.insert(0, tg);
    }
    Ok(t)
}

// ------------------------------------------------------------------------------------------- set_attr

/// What a JSON value may become for an attribute of a declared type.
fn attr_value(declared: &DeclaredType, optional: bool, aggregate: bool, name: &str, v: &J) -> Result<IV, ApiErr> {
    if aggregate {
        return Err(bad(format!("{name} is a list: set_attr writes single values only")));
    }
    if v.is_null() {
        return if optional {
            Ok(IV::Null)
        } else {
            Err(bad(format!("{name} is required: it cannot be null")))
        };
    }
    let mut d = declared;
    while let DeclaredType::Defined { underlying, .. } = d {
        d = underlying;
    }
    match d {
        DeclaredType::Simple(SimpleType::String) => v
            .as_str()
            .map(|s| IV::Text(s.into()))
            .ok_or_else(|| bad(format!("{name} takes text"))),
        DeclaredType::Simple(SimpleType::Integer) => v
            .as_i64()
            .map(IV::Integer)
            .ok_or_else(|| bad(format!("{name} takes a whole number"))),
        DeclaredType::Simple(SimpleType::Real | SimpleType::Number) => v
            .as_f64()
            .filter(|x| x.is_finite())
            .map(IV::Real)
            .ok_or_else(|| bad(format!("{name} takes a number"))),
        DeclaredType::Simple(SimpleType::Boolean) => v
            .as_bool()
            .map(IV::Bool)
            .ok_or_else(|| bad(format!("{name} takes true or false"))),
        DeclaredType::Enumeration { items, .. } => {
            let s = v
                .as_str()
                .ok_or_else(|| bad(format!("{name} takes one of: {}", items.join(", "))))?;
            items
                .iter()
                .find(|i| i.eq_ignore_ascii_case(s))
                .map(|i| IV::Enum(i.to_ascii_uppercase().into()))
                .ok_or_else(|| bad(format!("{s} is not a value of {name}: {}", items.join(", "))))
        }
        _ => Err(bad(format!(
            "{name} refers to another entity or a choice of types: set_attr cannot write it \
             (use retype, assign_storey or set_prop)"
        ))),
    }
}

pub(super) fn set_attr(m: &mut Model, schema: &'static Schema, id: ifc::EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let name = text(p, "name")?;
    let value = p.get("value").ok_or_else(|| bad("params need \"value\""))?;
    let type_name = m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default();
    let (slot, declared) = ifc::attribute_type(schema, &type_name, name).map_err(|e| bad(e.to_string()))?;
    if slot.name.eq_ignore_ascii_case("GlobalId") {
        return Err(bad("GlobalId cannot be changed (it is the identity of the element)"));
    }
    let new = attr_value(&declared, slot.optional, slot.aggregate, slot.name, value)?;
    let old = ifc::set_attribute_by_name(m, schema, id, name, new.clone()).map_err(|e| bad(e.to_string()))?;
    t.info.insert("attribute".into(), json!(slot.name));
    t.info.insert("old".into(), IfcDoc::value_json(&old));
    t.info.insert("new".into(), IfcDoc::value_json(&new));
    Ok(())
}

// -------------------------------------------------------------------------------------------- set_prop

/// The `IfcValue` wrapper of a property value: the named type, or one chosen from the JSON value.
pub(super) fn prop_value(v: &J, type_name: Option<&str>) -> Result<IV, ApiErr> {
    let ty = match type_name {
        Some(t) => t.to_ascii_uppercase(),
        None => match v {
            J::Bool(_) => "IFCBOOLEAN".into(),
            J::Number(n) if n.is_i64() || n.is_u64() => "IFCINTEGER".into(),
            J::Number(_) => "IFCREAL".into(),
            _ => "IFCLABEL".into(),
        },
    };
    let inner = match ty.as_str() {
        // a list of numbers, a pair of numbers, raw bits: there is no single value to type in
        "IFCCOMPOUNDPLANEANGLEMEASURE" | "IFCCOMPLEXNUMBER" | "IFCBINARY" => {
            return Err(bad(format!("set_prop cannot write a value of {ty}: it is not a single number or text")));
        }
        // text, though the name ends in MEASURE
        "IFCDESCRIPTIVEMEASURE" => IV::Text(
            v.as_str()
                .ok_or_else(|| bad("value must be text for IfcDescriptiveMeasure"))?
                .into(),
        ),
        // whole numbers under other names
        "IFCPOSITIVEINTEGER" | "IFCTIMESTAMP" => IV::Integer(
            v.as_i64()
                .filter(|x| ty != "IFCPOSITIVEINTEGER" || *x > 0)
                .ok_or_else(|| bad(format!("value must be a whole number for {ty} (above zero for IfcPositiveInteger)")))?,
        ),
        "IFCBOOLEAN" => IV::Bool(
            v.as_bool()
                .ok_or_else(|| bad("value must be true or false for IfcBoolean"))?,
        ),
        "IFCLOGICAL" => IV::Bool(
            v.as_bool()
                .ok_or_else(|| bad("value must be true or false for IfcLogical"))?,
        ),
        "IFCINTEGER" => IV::Integer(
            v.as_i64()
                .ok_or_else(|| bad("value must be a whole number for IfcInteger"))?,
        ),
        t if t.ends_with("MEASURE") || t == "IFCREAL" => IV::Real(
            v.as_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| bad(format!("value must be a number for {t}")))?,
        ),
        _ => IV::Text(
            v.as_str()
                .ok_or_else(|| bad(format!("value must be text for {ty}")))?
                .into(),
        ),
    };
    Ok(IV::Typed {
        type_name: ty.into(),
        value: Box::new(inner),
    })
}

fn set_prop(m: &mut Model, _schema: &'static Schema, id: ifc::EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let pset = text(p, "pset")?;
    let name = text(p, "name")?;
    let value = p
        .get("value")
        .ok_or_else(|| bad("params need \"value\" (null removes the property)"))?;
    if standard_set(pset) {
        return standard_value(m, _schema, id, pset, name, value, p.get("type").and_then(|x| x.as_str()), t);
    }
    let edit = if value.is_null() {
        ifc::PropertyEdit::remove(id, pset, name)
    } else {
        ifc::PropertyEdit::set(
            id,
            pset,
            name,
            prop_value(value, p.get("type").and_then(|x| x.as_str()))?,
        )
    };
    let seed = ifc::fresh_seed().map_err(|e| err("internal", format!("no random source for a GlobalId: {e}")))?;
    let outcome = ifc::apply_property_edits(m, &[edit], seed)
        .map_err(|e| err("edit_failed", format!("set_prop {pset}.{name}: {e}")))?;
    t.info.insert("pset".into(), json!(pset));
    t.info.insert("property".into(), json!(name));
    t.info.insert("value".into(), value.clone());
    t.info.insert("created_entities".into(), json!(outcome.created.len()));
    t.info.insert("removed_entities".into(), json!(outcome.removed.len()));
    for c in outcome.created {
        if let Some(g) = guid(m, _schema, c) {
            t.created.push(g);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------- standard property sets

/// A set named as the standard ones are (`Pset_*`, `Qto_*`, any case). The library does not write these; the core does,
/// on the entities themselves: a standard set of IFC by its definition (`ifc_standard`), a set of such a name that IFC
/// does not define (another program's) only where the element already holds the value.
pub(super) fn standard_set(set: &str) -> bool {
    let starts = |p: &str| set.get(..p.len()).is_some_and(|s| s.eq_ignore_ascii_case(p));
    starts("Pset_") || starts("Qto_")
}

/// The entities a reference attribute names: one, a list of them, or none.
pub(super) fn refs_of(v: Option<&IV>) -> Vec<ifc::EntityId> {
    match v {
        Some(IV::Ref(r)) => vec![*r],
        Some(IV::List(l)) => l.iter().filter_map(|x| if let IV::Ref(r) = x { Some(*r) } else { None }).collect(),
        // IFC4: a set of sets wrapped in its type (IfcPropertySetDefinitionSet)
        Some(IV::Typed { value, .. }) => refs_of(Some(value)),
        _ => Vec::new(),
    }
}

fn attr_of<'m>(m: &'m Model, schema: &Schema, id: ifc::EntityId, name: &str) -> Option<&'m IV> {
    ifc::attribute_by_name(m, schema, id, name).ok().flatten()
}

fn name_of(m: &Model, schema: &Schema, id: ifc::EntityId) -> Option<String> {
    match attr_of(m, schema, id, "Name") {
        Some(IV::Text(t)) => Some(t.to_string()),
        _ => None,
    }
}

/// The attribute that holds the number of a quantity, and the measure it is.
pub(super) fn quantity_slot(type_name: &str) -> Option<(&'static str, &'static str)> {
    Some(match type_name.to_ascii_uppercase().as_str() {
        "IFCQUANTITYLENGTH" => ("LengthValue", "IFCLENGTHMEASURE"),
        "IFCQUANTITYAREA" => ("AreaValue", "IFCAREAMEASURE"),
        "IFCQUANTITYVOLUME" => ("VolumeValue", "IFCVOLUMEMEASURE"),
        "IFCQUANTITYCOUNT" => ("CountValue", "IFCCOUNTMEASURE"),
        "IFCQUANTITYWEIGHT" => ("WeightValue", "IFCMASSMEASURE"),
        "IFCQUANTITYTIME" => ("TimeValue", "IFCTIMEMEASURE"),
        "IFCQUANTITYNUMBER" => ("NumberValue", "IFCNUMERICMEASURE"),
        _ => return None,
    })
}

/// A value of a set named `Pset_*` or `Qto_*`: a standard set of IFC is written by its definition
/// (`ifc_standard::put`); a set of that name IFC does not define (written by another program) only where the element
/// already holds the value.
#[allow(clippy::too_many_arguments)]
fn standard_value(m: &mut Model, schema: &'static Schema, id: ifc::EntityId, set: &str, name: &str, value: &J, ty: Option<&str>, t: &mut Touched) -> Result<(), ApiErr> {
    if super::ifc_standard::set_def(schema, set).is_some() {
        return super::ifc_standard::put(m, schema, id, set, name, value, ty, t);
    }
    set_prop_standard(m, schema, id, set, name, value, ty, t)
}

fn set_prop_standard(
    m: &mut Model,
    schema: &'static Schema,
    id: ifc::EntityId,
    set: &str,
    name: &str,
    value: &J,
    ty: Option<&str>,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    let not_held = || -> ApiErr {
        Refusal::new(
            "edit_failed",
            "standard_set_unknown",
            format!("{set}.{name}: IFC has no standard set {set}; in such a set only a value that the element already has in a set of its own can be changed or removed, and a set of one's own takes a name without Pset_ or Qto_"),
        )
        .param("name")
        .into()
    };
    // the element's own sets of that name: the relationships that name the element and the set
    let mut found: Option<ifc::EntityId> = None;
    for r in m.reverse_index().referrers(id).iter().map(|r| r.from).collect::<Vec<_>>() {
        if !m.get(r).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCRELDEFINESBYPROPERTIES")) {
            continue;
        }
        for s in refs_of(attr_of(m, schema, r, "RelatingPropertyDefinition")) {
            if name_of(m, schema, s).as_deref() == Some(set) {
                found = Some(s);
            }
        }
    }
    let Some(s) = found else { return Err(not_held()) };
    // the set must be this element's alone: one relationship, which names this element only, and nothing else
    let users = m.reverse_index().referrers(s).iter().map(|r| r.from).collect::<Vec<_>>();
    let mut objects = 0usize;
    for u in &users {
        objects += match m.get(*u) {
            Some(e) if e.type_name.eq_ignore_ascii_case("IFCRELDEFINESBYPROPERTIES") => refs_of(attr_of(m, schema, *u, "RelatedObjects")).len(),
            _ => 2, // a type object or anything else that holds the set: not this element's alone
        };
    }
    if objects != 1 {
        return Err(Refusal::new(
            "edit_failed",
            "standard_set_shared",
            format!("{set} is shared with other elements ({objects} uses): a change of it here would change them too"),
        )
        .param("pset")
        .into());
    }
    let is_quantities = m.get(s).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCELEMENTQUANTITY"));
    let list_slot = if is_quantities { "Quantities" } else { "HasProperties" };
    let members = refs_of(attr_of(m, schema, s, list_slot));
    let Some(prop) = members.iter().copied().find(|x| name_of(m, schema, *x).as_deref() == Some(name)) else {
        return Err(not_held());
    };
    t.info.insert("pset".into(), json!(set));
    t.info.insert("property".into(), json!(name));
    t.info.insert("value".into(), value.clone());
    t.info.insert("written".into(), json!("in place"));
    if value.is_null() {
        if members.len() == 1 {
            return Err(Refusal::new(
                "edit_failed",
                "standard_set_last_property",
                format!("{name} is the only property of {set}: a set cannot be left empty"),
            )
            .param("value")
            .into());
        }
        let rest: Vec<IV> = members.iter().filter(|x| **x != prop).map(|x| IV::Ref(*x)).collect();
        ifc::set_attribute_by_name(m, schema, s, list_slot, IV::List(rest)).map_err(|e| bad(e.to_string()))?;
        return Ok(());
    }
    let type_name = m.get(prop).map(|e| e.type_name.to_string()).unwrap_or_default();
    if let Some((slot, measure)) = quantity_slot(&type_name) {
        if let Some(asked) = ty.filter(|x| !x.eq_ignore_ascii_case(measure)) {
            return Err(Refusal::bad(
                "measure_mismatch",
                format!("{set}.{name} holds an {measure}, not an {asked}"),
            )
            .param("type")
            .into());
        }
        let number = match prop_value(value, Some(measure))? {
            IV::Typed { value, .. } => *value,
            other => other,
        };
        return write_member(m, schema, s, list_slot, prop, slot, number, t);
    }
    if !type_name.eq_ignore_ascii_case("IFCPROPERTYSINGLEVALUE") {
        return Err(Refusal::new(
            "edit_failed",
            "not_a_single_value",
            format!("{set}.{name} is not a single value ({type_name}): only single values and quantities are written here"),
        )
        .param("name")
        .into());
    }
    // the type of the value stays the file's when the request names none
    let kept = match attr_of(m, schema, prop, "NominalValue") {
        Some(IV::Typed { type_name, .. }) => Some(type_name.to_string()),
        _ => None,
    };
    let new = prop_value(value, ty.or(kept.as_deref()))?;
    write_member(m, schema, s, list_slot, prop, "NominalValue", new, t)
}

/// Write `slot` of the property (or quantity) `prop` of the set `s`. A property that other sets hold too (an exporter
/// writes one entity for equal values) is not changed for them: this set gets a copy with the new value in its place.
#[allow(clippy::too_many_arguments)]
pub(super) fn write_member(
    m: &mut Model,
    schema: &'static Schema,
    s: ifc::EntityId,
    list_slot: &str,
    prop: ifc::EntityId,
    slot: &str,
    new: IV,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    let shared = m.reverse_index().referrers(prop).iter().any(|r| r.from != s);
    if !shared {
        let old = ifc::set_attribute_by_name(m, schema, prop, slot, new).map_err(|e| bad(e.to_string()))?;
        t.info.insert("old".into(), IfcDoc::value_json(&old));
        return Ok(());
    }
    let mut copy = m.get(prop).cloned().ok_or_else(|| err("internal", format!("no entity {prop}")))?;
    let at = ifc::attribute_slot(schema, &copy.type_name, slot).map_err(|e| bad(e.to_string()))?.index;
    if copy.attributes.len() <= at {
        copy.attributes.resize(at + 1, IV::Null);
    }
    let old = std::mem::replace(&mut copy.attributes[at], new);
    t.info.insert("old".into(), IfcDoc::value_json(&old));
    let fresh = m.push(copy);
    let list: Vec<IV> = refs_of(attr_of(m, schema, s, list_slot))
        .into_iter()
        .map(|x| IV::Ref(if x == prop { fresh } else { x }))
        .collect();
    ifc::set_attribute_by_name(m, schema, s, list_slot, IV::List(list)).map_err(|e| bad(e.to_string()))?;
    t.info.insert("copied".into(), json!(true));
    Ok(())
}

/// `set_prop_batch`: many property values in one go, `params: {"items": [{target, pset, name, value, type?}, ...]}`.
/// The library reads the whole model once for a call, so a thousand values cost one reading and not a thousand
/// (`set_prop` alone costs one reading each). The library takes a batch whole or not at all: an item that it refuses
/// is left out and the rest are tried again; the left-out ones are reported in `failed` as `{index, msg}`. Values are
/// set, never removed.
fn set_prop_batch(m: &mut Model, schema: &'static Schema, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let items = p
        .get("items")
        .and_then(|x| x.as_array())
        .ok_or_else(|| bad("params need \"items\": [ {target, pset, name, value}, ... ]"))?;
    let mut todo: Vec<(usize, ifc::PropertyEdit, String)> = Vec::new();
    let mut failed: Vec<J> = Vec::new();
    // values of standard sets are written here one by one (see `set_prop_standard`), the rest by the library together
    let mut direct: Vec<String> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        if it.get("pset").and_then(|x| x.as_str()).is_some_and(standard_set) {
            let mut one = || -> Result<String, ApiErr> {
                let guid_text = text(it, "target")?;
                let target = find_guid(m, guid_text)?;
                let value = it.get("value").filter(|v| !v.is_null()).ok_or_else(|| bad("an item needs a \"value\""))?;
                let ty = it.get("type").and_then(|x| x.as_str());
                standard_value(m, schema, target, text(it, "pset")?, text(it, "name")?, value, ty, &mut Touched::default())?;
                Ok(guid_text.to_string())
            };
            match one() {
                Ok(g) => direct.push(g),
                Err(e) => failed.push(json!({"index": i, "msg": crate::refusal::text(&e.1)})),
            }
            continue;
        }
        let read = || -> Result<(ifc::PropertyEdit, String), ApiErr> {
            let guid_text = text(it, "target")?;
            let target = find_guid(m, guid_text)?;
            let value = it.get("value").filter(|v| !v.is_null()).ok_or_else(|| bad("an item needs a \"value\""))?;
            let value = prop_value(value, it.get("type").and_then(|x| x.as_str()))?;
            Ok((ifc::PropertyEdit::set(target, text(it, "pset")?, text(it, "name")?, value), guid_text.to_string()))
        };
        match read() {
            Ok((edit, g)) => todo.push((i, edit, g)),
            Err(e) => failed.push(json!({"index": i, "msg": crate::refusal::text(&e.1)})),
        }
    }
    let seed = ifc::fresh_seed().map_err(|e| err("internal", format!("no random source for a GlobalId: {e}")))?;
    let mut created: Vec<ifc::EntityId> = Vec::new();
    while !todo.is_empty() {
        let edits: Vec<ifc::PropertyEdit> = todo.iter().map(|x| x.1.clone()).collect();
        match ifc::apply_property_edits(m, &edits, seed) {
            Ok(outcome) => {
                created = outcome.created;
                break;
            }
            Err(e) => match e.edit {
                // nothing was written: leave the refused one out and go on with the others
                Some(k) if k < todo.len() && failed.len() < 500 => {
                    let (i, _, _) = todo.remove(k);
                    failed.push(json!({"index": i, "msg": e.to_string()}));
                }
                _ => return Err(err("edit_failed", format!("set_prop_batch: {e}"))),
            },
        }
    }
    for g in todo.iter().map(|x| &x.2).chain(direct.iter()) {
        if !t.changed.contains(g) {
            t.changed.push(g.clone());
        }
    }
    for c in created {
        if let Some(g) = guid(m, schema, c) {
            t.created.push(g);
        }
    }
    t.info.insert("applied".into(), json!(todo.len() + direct.len()));
    t.info.insert("failed".into(), J::Array(failed));
    Ok(())
}

// ----------------------------------------------------------------------------------- move and rotate

pub(super) type V3 = [f64; 3];

pub(super) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(super) fn unit(a: V3) -> Option<V3> {
    let n = dot(a, a).sqrt();
    (n > 1e-12).then(|| [a[0] / n, a[1] / n, a[2] / n])
}

/// `a` applied to a vector (the linear part only).
pub(super) fn lin(t: &Transform, v: V3) -> V3 {
    let b = &t.basis;
    [
        b[0][0] * v[0] + b[1][0] * v[1] + b[2][0] * v[2],
        b[0][1] * v[0] + b[1][1] * v[1] + b[2][1] * v[2],
        b[0][2] * v[0] + b[1][2] * v[1] + b[2][2] * v[2],
    ]
}

pub(super) fn apply_pt(t: &Transform, p: V3) -> V3 {
    let l = lin(t, p);
    [l[0] + t.origin[0], l[1] + t.origin[1], l[2] + t.origin[2]]
}

/// `a` after `b` (apply `b` first).
pub(super) fn compose(a: &Transform, b: &Transform) -> Transform {
    Transform {
        basis: [lin(a, b.basis[0]), lin(a, b.basis[1]), lin(a, b.basis[2])],
        origin: apply_pt(a, b.origin),
    }
}

/// The inverse of a placement (an orthonormal frame and an origin).
pub(super) fn invert(t: &Transform) -> Transform {
    let b = t.basis;
    let tr = [
        [b[0][0], b[1][0], b[2][0]],
        [b[0][1], b[1][1], b[2][1]],
        [b[0][2], b[1][2], b[2][2]],
    ];
    let inv = Transform {
        basis: [tr[0], tr[1], tr[2]],
        origin: [0.0; 3],
    };
    let o = lin(&inv, t.origin);
    Transform {
        basis: inv.basis,
        origin: [-o[0], -o[1], -o[2]],
    }
}

pub(super) fn coords(model: &Model, id: ifc::EntityId) -> Option<Vec<f64>> {
    let e = model.get(id)?;
    let list = e.attributes.first()?;
    match list {
        IV::List(items) => items.iter().map(|v| v.as_f64()).collect(),
        _ => None,
    }
}

/// The `IfcAxis2Placement3D` as a frame, in metres.
pub(super) fn read_axis3(model: &Model, ax: ifc::EntityId, to_m: f64) -> Result<Transform, ApiErr> {
    let e = model.get(ax).ok_or_else(|| bad("the relative placement is missing"))?;
    if !e.type_name.eq_ignore_ascii_case("IFCAXIS2PLACEMENT3D") {
        return Err(err(
            "not_supported_for_format",
            format!(
                "the element is placed with {} (only IfcAxis2Placement3D can be moved)",
                e.type_name
            ),
        ));
    }
    let loc = e
        .attributes
        .first()
        .and_then(|v| v.as_ref_id())
        .and_then(|l| coords(model, l))
        .ok_or_else(|| bad("the placement has no readable Location"))?;
    let at = |i: usize| loc.get(i).copied().unwrap_or(0.0) * to_m;
    let dir = |slot: usize| -> Option<V3> {
        let d = model
            .get(e.attributes.get(slot)?.as_ref_id()?)?
            .attributes
            .first()
            .cloned()?;
        match d {
            IV::List(items) => {
                let v: Vec<f64> = items.iter().filter_map(|x| x.as_f64()).collect();
                Some([
                    *v.first()?,
                    v.get(1).copied().unwrap_or(0.0),
                    v.get(2).copied().unwrap_or(0.0),
                ])
            }
            _ => None,
        }
    };
    let z = dir(1).and_then(unit).unwrap_or([0.0, 0.0, 1.0]);
    // without RefDirection: (1, 0, 0), or (0, 0, 1) when Axis runs along X, as the geometry library reads it (and as
    // `place` writes it: it leaves RefDirection out when X is (1, 0, 0))
    let mut xr = dir(2).and_then(unit).unwrap_or(if z[0].abs() > 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] });
    // X = the reference direction made orthogonal to Z; Y = Z x X.
    let k = dot(xr, z);
    xr = [xr[0] - k * z[0], xr[1] - k * z[1], xr[2] - k * z[2]];
    let x = unit(xr).ok_or_else(|| bad("RefDirection is parallel to Axis"))?;
    let y = cross(z, x);
    Ok(Transform {
        basis: [x, y, z],
        origin: [at(0), at(1), at(2)],
    })
}

pub(super) fn snap(v: f64) -> f64 {
    if v.abs() < 1e-12 {
        0.0
    } else {
        v
    }
}

pub(super) fn push(m: &mut Model, ty: &str, attrs: Vec<IV>) -> ifc::EntityId {
    m.push(Entity::new(ty, attrs))
}

fn push_dir(m: &mut Model, d: V3) -> ifc::EntityId {
    push(
        m,
        "IFCDIRECTION",
        vec![IV::List(d.iter().map(|x| IV::Real(snap(*x))).collect())],
    )
}

/// May this entity go when nothing refers to it any more? Not shared assets that stand on their own (types,
/// materials, storeys, the units ...); yes for geometry, placements and property sets, which belong to the
/// element that used them.
fn disposable(m: &Model, schema: &Schema, id: ifc::EntityId) -> bool {
    let Some(e) = m.get(id) else { return false };
    let ty = e.type_name.to_ascii_uppercase();
    if keep_always(&ty) {
        return false;
    }
    !schema.is_a(&ty, "IfcRoot") || schema.is_a(&ty, "IfcPropertySetDefinition")
}

/// Delete `candidates` and what only they referred to, when nothing refers to them any more.
pub(super) fn collect_garbage(m: &mut Model, schema: &Schema, candidates: Vec<ifc::EntityId>) -> usize {
    let mut work = candidates;
    let mut removed = 0;
    while let Some(id) = work.pop() {
        if !m.contains(id) || m.reverse_index().is_referenced(id) || !disposable(m, schema, id) {
            continue;
        }
        let refs = m.get(id).map(|e| e.references()).unwrap_or_default();
        if m.remove(id).is_some() {
            removed += 1;
            work.extend(refs);
        }
    }
    removed
}

pub(super) fn place(
    m: &mut Model,
    schema: &'static Schema,
    id: ifc::EntityId,
    action: &str,
    p: &J,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    if !is_a(m, schema, id, "IfcProduct") {
        return Err(err(
            "not_supported_for_format",
            "only products (walls, doors ...) have a placement to move",
        ));
    }
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    // The world transform of the product (metres): the default centre of a turn.
    let world = ifc::product_world_transform(m, &units, id)
        .map_err(|e| err("model_broken", format!("placement of the element: {e}")))?;
    // Only an IfcLocalPlacement with its own frame can be edited: said before anything is worked out.
    let type_name = m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default();
    let slot = ifc::attribute_slot(schema, &type_name, "ObjectPlacement")
        .map_err(|e| bad(e.to_string()))?
        .index;
    let pl = m
        .get(id)
        .and_then(|e| e.attributes.get(slot))
        .and_then(|v| v.as_ref_id())
        .ok_or_else(|| err("not_supported_for_format", "the element has no placement"))?;
    let pl_entity = m.get(pl).cloned().ok_or_else(|| bad("the placement is missing"))?;
    if !pl_entity.type_name.eq_ignore_ascii_case("IFCLOCALPLACEMENT") {
        return Err(err(
            "not_supported_for_format",
            format!(
                "the element is placed with {} (only IfcLocalPlacement can be edited)",
                pl_entity.type_name
            ),
        ));
    }
    if pl_entity.attributes.get(1).and_then(|v| v.as_ref_id()).is_none() {
        return Err(bad("the placement has no RelativePlacement"));
    }

    // The change in the world frame.
    let delta = if action == "move" {
        let d = [
            num(p, "dx")?.unwrap_or(0.0),
            num(p, "dy")?.unwrap_or(0.0),
            num(p, "dz")?.unwrap_or(0.0),
        ];
        if d == [0.0; 3] {
            return Err(bad("move needs a non-zero dx, dy or dz (metres)"));
        }
        Transform {
            basis: Transform::identity().basis,
            origin: d,
        }
    } else {
        let deg = num(p, "deg")?.ok_or_else(|| bad("rotate needs \"deg\" (counter-clockwise seen from above)"))?;
        let about = match p.get("about") {
            None | Some(J::Null) => [world.origin[0], world.origin[1]],
            Some(a) => {
                let v: Vec<f64> = a
                    .as_array()
                    .map(|l| l.iter().filter_map(|x| x.as_f64()).collect())
                    .unwrap_or_default();
                if v.len() < 2 || !v.iter().all(|x| x.is_finite()) {
                    return Err(bad("\"about\" is [x, y] in metres"));
                }
                [v[0], v[1]]
            }
        };
        let (s, c) = deg.to_radians().sin_cos();
        let basis = [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]];
        // rotation about the vertical line through `about`: p' = R (p - a) + a
        let o = [
            about[0] - (c * about[0] - s * about[1]),
            about[1] - (s * about[0] + c * about[1]),
            0.0,
        ];
        Transform { basis, origin: o }
    };
    place_delta(m, schema, id, delta, t)
}

/// A frame of the file, in its units, from one in metres.
fn push_frame(m: &mut Model, t: &Transform, to_m: f64) -> ifc::EntityId {
    let loc = push(m, "IFCCARTESIANPOINT", vec![IV::List(t.origin.iter().map(|x| IV::Real(snap(*x / to_m))).collect())]);
    let (z, x) = (t.basis[2], t.basis[0]);
    let near = |a: V3, b: V3| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-12);
    // both directions or neither: the schema takes no frame with one of them
    let (axis, refdir) = if near(z, [0.0, 0.0, 1.0]) && near(x, [1.0, 0.0, 0.0]) {
        (IV::Null, IV::Null)
    } else {
        (IV::Ref(push_dir(m, z)), IV::Ref(push_dir(m, x)))
    };
    push(m, "IFCAXIS2PLACEMENT3D", vec![IV::Ref(loc), axis, refdir])
}

/// Stands `copy`, the copy of `part`, in the copy `home` of `whole` as `part` stands in `whole`. The whole and its copy
/// are still in one place.
pub(super) fn place_in(m: &mut Model, schema: &'static Schema, copy: ifc::EntityId, part: ifc::EntityId, whole: ifc::EntityId, home: ifc::EntityId) -> Result<(), ApiErr> {
    let at = |m: &Model, id: ifc::EntityId| super::ifc_mep::attr_ref(m, schema, id, "ObjectPlacement");
    let (Some(new), Some(old), Some(base), Some(own)) = (at(m, home), at(m, part), at(m, whole), at(m, copy)) else { return Ok(()) };
    let local = |m: &Model, id: ifc::EntityId| m.get(id).is_some_and(|e| e.type_name.eq_ignore_ascii_case("IFCLOCALPLACEMENT"));
    if own != old && local(m, own) && m.get(old).and_then(|e| e.attributes.first()).and_then(|v| v.as_ref_id()) == Some(base) {
        m.set_attribute(own, 0, IV::Ref(new));
        return Ok(());
    }
    // it stands on the storey, or in the very place of the whole: the same place told from the whole
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let world = |m: &Model, id| ifc::product_world_transform(m, &units, id).map_err(|e| err("model_broken", format!("placement of the element: {e}")));
    let inside = compose(&invert(&world(m, whole)?), &world(m, part)?);
    let ax = push_frame(m, &inside, units.length_to_metres);
    let fresh = push(m, "IFCLOCALPLACEMENT", vec![IV::Ref(new), IV::Ref(ax)]);
    let class = m.get(copy).map(|e| e.type_name.to_string()).unwrap_or_default();
    let slot = slot_of(schema, &class, "ObjectPlacement")?;
    m.set_attribute(copy, slot, IV::Ref(fresh));
    if own != old {
        // what stood relative to it goes with it
        for r in m.reverse_index().referrers(own).to_vec() {
            m.set_attribute(r.from, r.slot, IV::Ref(fresh));
        }
        collect_garbage(m, schema, vec![own]);
    }
    Ok(())
}

/// Moves a product by `delta`, a change in the world frame (C14: also the ends of walls that are joined).
pub(super) fn place_delta(m: &mut Model, schema: &'static Schema, id: ifc::EntityId, delta: Transform, t: &mut Touched) -> Result<(), ApiErr> {
    let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
    let to_m = units.length_to_metres;
    let world = ifc::product_world_transform(m, &units, id)
        .map_err(|e| err("model_broken", format!("placement of the element: {e}")))?;
    let type_name = m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default();
    let slot = ifc::attribute_slot(schema, &type_name, "ObjectPlacement").map_err(|e| bad(e.to_string()))?.index;
    let pl = m
        .get(id)
        .and_then(|e| e.attributes.get(slot))
        .and_then(|v| v.as_ref_id())
        .ok_or_else(|| err("not_supported_for_format", "the element has no placement"))?;
    let pl_entity = m.get(pl).cloned().ok_or_else(|| bad("the placement is missing"))?;
    if !pl_entity.type_name.eq_ignore_ascii_case("IFCLOCALPLACEMENT") {
        return Err(err("not_supported_for_format", "only IfcLocalPlacement can be edited"));
    }
    let rel = pl_entity.attributes.get(1).and_then(|v| v.as_ref_id()).ok_or_else(|| bad("the placement has no RelativePlacement"))?;
    let local = read_axis3(m, rel, to_m)?;
    // local' = local o world^-1 o delta o world (the parent's frame drops out).
    let new_local = compose(&compose(&compose(&local, &invert(&world)), &delta), &world);
    let new_world = compose(&delta, &world);

    // A fresh relative placement: the old frame objects may be shared with other elements.
    let ax = push_frame(m, &new_local, to_m);

    // Other products on the same IfcLocalPlacement must not move with this one; elements placed *relative to*
    // it (windows in a wall) do, as they do in any CAD program.
    let sharing = m
        .reverse_index()
        .referrers(pl)
        .iter()
        .filter(|r| {
            m.get(r.from)
                .is_some_and(|e| !e.type_name.eq_ignore_ascii_case("IFCLOCALPLACEMENT"))
        })
        .map(|r| r.from)
        .collect::<HashSet<_>>();
    let old_axes: Vec<ifc::EntityId> = vec![rel];
    if sharing.len() > 1 {
        let relto = pl_entity.attributes.first().cloned().unwrap_or(IV::Null);
        let fresh = push(m, "IFCLOCALPLACEMENT", vec![relto, IV::Ref(ax)]);
        m.set_attribute(id, slot, IV::Ref(fresh));
        t.info.insert(
            "placement".into(),
            json!("own copy (the old one is shared with other elements)"),
        );
    } else {
        m.set_attribute(pl, 1, IV::Ref(ax));
        let mut old = old_axes;
        if let Some(e) = m.get(rel).cloned() {
            old.extend(e.references());
        }
        collect_garbage(m, schema, old);
        t.info.insert("placement".into(), json!("edited in place"));
    }
    t.info.insert(
        "world_origin_m_before".into(),
        json!([snap(world.origin[0]), snap(world.origin[1]), snap(world.origin[2])]),
    );
    t.info.insert(
        "world_origin_m_after".into(),
        json!([
            snap(new_world.origin[0]),
            snap(new_world.origin[1]),
            snap(new_world.origin[2])
        ]),
    );
    Ok(())
}

// ----------------------------------------------------------------------------------------- relations

pub(super) fn slot_of(schema: &Schema, type_name: &str, attr: &str) -> Result<usize, ApiErr> {
    ifc::attribute_slot(schema, type_name, attr)
        .map(|s| s.index)
        .map_err(|e| err("not_supported_for_format", format!("{type_name}.{attr}: {e}")))
}

/// Relationship entities of class `rel_class` that refer to `id` in slot `attr`.
pub(super) fn relations_of(
    m: &Model,
    schema: &Schema,
    id: ifc::EntityId,
    rel_class: &str,
    attr: &str,
) -> Result<Vec<ifc::EntityId>, ApiErr> {
    let slot = slot_of(schema, rel_class, attr)?;
    let mut out: Vec<ifc::EntityId> = m
        .reverse_index()
        .referrers(id)
        .iter()
        .filter(|r| {
            r.slot == slot
                && m.get(r.from)
                    .is_some_and(|e| e.type_name.eq_ignore_ascii_case(rel_class))
        })
        .map(|r| r.from)
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

/// Take `id` out of the list in slot `slot` of `rel`; the relationship goes when the list is empty.
pub(super) fn leave_list(m: &mut Model, schema: &Schema, rel: ifc::EntityId, slot: usize, id: ifc::EntityId) -> bool {
    let Some(IV::List(items)) = m.get(rel).and_then(|e| e.attributes.get(slot)).cloned() else {
        return false;
    };
    let kept: Vec<IV> = items.into_iter().filter(|v| v.as_ref_id() != Some(id)).collect();
    if kept.is_empty() {
        let refs = m.get(rel).map(|e| e.references()).unwrap_or_default();
        m.remove(rel);
        collect_garbage(m, schema, refs);
        true
    } else {
        m.set_attribute(rel, slot, IV::List(kept));
        false
    }
}

pub(super) fn append_list(m: &mut Model, rel: ifc::EntityId, slot: usize, id: ifc::EntityId) {
    let mut items = match m.get(rel).and_then(|e| e.attributes.get(slot)).cloned() {
        Some(IV::List(items)) => items,
        _ => Vec::new(),
    };
    if !items.iter().any(|v| v.as_ref_id() == Some(id)) {
        items.push(IV::Ref(id));
    }
    m.set_attribute(rel, slot, IV::List(items));
}

pub(super) fn new_global_id(seed: &str) -> IV {
    let g = ifc::new_guid().unwrap_or_else(|_| ifc::name_based_guid(&["sikkatu", "edit", seed]));
    IV::Text(g.as_str().into())
}

pub(super) fn owner_history_of(m: &Model, schema: &Schema, id: ifc::EntityId) -> IV {
    let ty = m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default();
    ifc::attribute_slot(schema, &ty, "OwnerHistory")
        .ok()
        .and_then(|s| m.get(id).and_then(|e| e.attributes.get(s.index)).cloned())
        .unwrap_or(IV::Null)
}

fn retype(m: &mut Model, schema: &'static Schema, id: ifc::EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let new_type = find_guid(m, text(p, "type_guid")?)?;
    if !is_a(m, schema, new_type, "IfcTypeObject") {
        return Err(bad(
            "type_guid must name an IfcTypeObject (a wall type, a door type ...)",
        ));
    }
    if !is_a(m, schema, id, "IfcObject") {
        return Err(bad("only objects (elements) have a type"));
    }
    let class = "IfcRelDefinesByType";
    let objects = slot_of(schema, class, "RelatedObjects")?;
    let relating = slot_of(schema, class, "RelatingType")?;
    let old_rels = relations_of(m, schema, id, class, "RelatedObjects")?;
    for r in &old_rels {
        if m.get(*r)
            .and_then(|e| e.attributes.get(relating))
            .and_then(|v| v.as_ref_id())
            == Some(new_type)
        {
            return Err(bad("the element already has this type"));
        }
    }
    let old_type = old_rels
        .first()
        .and_then(|r| m.get(*r))
        .and_then(|e| e.attributes.get(relating))
        .and_then(|v| v.as_ref_id())
        .and_then(|ty| guid(m, schema, ty));
    for r in old_rels {
        leave_list(m, schema, r, objects, id);
    }
    let target_rel = relations_of(m, schema, new_type, class, "RelatingType")?
        .first()
        .copied();
    match target_rel {
        Some(r) => append_list(m, r, objects, id),
        None => {
            let oh = owner_history_of(m, schema, id);
            let mut attrs = vec![IV::Null; ifc_class_width(schema, "IFCRELDEFINESBYTYPE")];
            attrs[0] = new_global_id(&format!("retype-{}", id.0));
            attrs[1] = oh;
            attrs[objects] = IV::List(vec![IV::Ref(id)]);
            attrs[relating] = IV::Ref(new_type);
            let rel = push(m, "IFCRELDEFINESBYTYPE", attrs);
            if let Some(g) = guid(m, schema, rel) {
                t.created.push(g);
            }
        }
    }
    t.info.insert("old_type".into(), json!(old_type));
    t.info.insert("new_type".into(), json!(guid(m, schema, new_type)));
    Ok(())
}

fn ifc_class_width(schema: &Schema, upper: &str) -> usize {
    ifc::attribute_slots(schema, upper).map(|s| s.len()).unwrap_or(6).max(6)
}

fn assign_storey(
    m: &mut Model,
    schema: &'static Schema,
    id: ifc::EntityId,
    p: &J,
    t: &mut Touched,
) -> Result<(), ApiErr> {
    let storey = find_guid(m, text(p, "storey_guid")?)?;
    if !is_a(m, schema, storey, "IfcBuildingStorey") {
        return Err(bad("storey_guid must name an IfcBuildingStorey"));
    }
    if !is_a(m, schema, id, "IfcElement") {
        return Err(bad("only building elements can be moved to another storey"));
    }
    let class = "IfcRelContainedInSpatialStructure";
    let structure = slot_of(schema, class, "RelatingStructure")?;
    let old = relations_of(m, schema, id, class, "RelatedElements")?;
    for r in &old {
        if m.get(*r)
            .and_then(|e| e.attributes.get(structure))
            .and_then(|v| v.as_ref_id())
            == Some(storey)
        {
            return Err(bad("the element is already on this storey"));
        }
    }
    let from = old
        .first()
        .and_then(|r| m.get(*r))
        .and_then(|e| e.attributes.get(structure))
        .and_then(|v| v.as_ref_id())
        .and_then(|s| guid(m, schema, s));
    if let Some(g) = contain_in(m, schema, id, storey)? {
        t.created.push(g);
    }
    t.info.insert("from_storey".into(), json!(from));
    t.info.insert("to_storey".into(), json!(guid(m, schema, storey)));
    t.info.insert(
        "note".into(),
        json!("only the containment changes; the placement of the element is left as it is"),
    );
    Ok(())
}

/// The element is contained in `storey` and nowhere else (C14.7 too); the GlobalId of a containment made for it.
pub(super) fn contain_in(m: &mut Model, schema: &'static Schema, id: ifc::EntityId, storey: ifc::EntityId) -> Result<Option<String>, ApiErr> {
    let class = "IfcRelContainedInSpatialStructure";
    let elements = slot_of(schema, class, "RelatedElements")?;
    let structure = slot_of(schema, class, "RelatingStructure")?;
    let old = relations_of(m, schema, id, class, "RelatedElements")?;
    for r in old {
        leave_list(m, schema, r, elements, id);
    }
    match relations_of(m, schema, storey, class, "RelatingStructure")?
        .first()
        .copied()
    {
        Some(r) => append_list(m, r, elements, id),
        None => {
            let oh = owner_history_of(m, schema, id);
            let mut attrs = vec![IV::Null; ifc_class_width(schema, "IFCRELCONTAINEDINSPATIALSTRUCTURE")];
            attrs[0] = new_global_id(&format!("storey-{}", id.0));
            attrs[1] = oh;
            attrs[elements] = IV::List(vec![IV::Ref(id)]);
            attrs[structure] = IV::Ref(storey);
            let rel = push(m, "IFCRELCONTAINEDINSPATIALSTRUCTURE", attrs);
            return Ok(guid(m, schema, rel));
        }
    }
    Ok(None)
}

// ------------------------------------------------------------------------------------------- delete

/// Types that are never deleted by a cascade (shared context of the project).
fn keep_always(ty: &str) -> bool {
    matches!(
        ty,
        "IFCPROJECT"
            | "IFCOWNERHISTORY"
            | "IFCAPPLICATION"
            | "IFCPERSON"
            | "IFCORGANIZATION"
            | "IFCPERSONANDORGANIZATION"
    ) || ty.starts_with("IFCMATERIAL")
        || ty.contains("UNIT")
        || ty == "IFCGEOMETRICREPRESENTATIONCONTEXT"
        || ty == "IFCGEOMETRICREPRESENTATIONSUBCONTEXT"
}

fn is_rel(ty: &str) -> bool {
    ty.starts_with("IFCREL")
}

pub(super) fn delete(m: &mut Model, schema: &'static Schema, id: ifc::EntityId, t: &mut Touched) -> Result<(), ApiErr> {
    if is_a(m, schema, id, "IfcSpatialStructureElement") || is_a(m, schema, id, "IfcProject") {
        return Err(err(
            "not_supported_for_format",
            "delete is for elements: spatial structure (site, building, storey, space) and the project are not deleted",
        ));
    }
    if !is_a(m, schema, id, "IfcProduct") {
        let got = m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default();
        return Err(bad(format!("delete works on elements (products), not on {got}")));
    }
    // What goes together with the element (spec 9.2): the openings it hosts, and the opening a window or
    // door filled when nothing else fills it.
    let mut victims: Vec<ifc::EntityId> = vec![id];
    // Stage C10: the ports of the element go with it (and their connections: the ports they met stay, free)
    victims.extend(super::ifc_mep::dependants(m, schema, id));
    let mut openings_to_check: Vec<ifc::EntityId> = Vec::new();
    // The windows and doors that stood in the openings of this element stay (deleting a wall deletes a wall); they are
    // named in the reply so that nobody finds them hanging in the air by chance.
    let mut left_without_host: Vec<ifc::EntityId> = Vec::new();
    for opening in ifc::openings_of(m, schema, id).unwrap_or_default() {
        victims.push(opening);
        for filler in ifc::fillings_of(m, schema, opening).unwrap_or_default() {
            // a sleeve is part of its opening and goes with it
            if super::ifc_sleeve::is_sleeve(m, schema, filler) {
                victims.push(filler);
                continue;
            }
            if !left_without_host.contains(&filler) {
                left_without_host.push(filler);
            }
        }
    }
    // a sleeve taken out leaves its opening: the opening is what the factory makes, the sleeve what it sets into it
    let sleeve_of = super::ifc_sleeve::is_sleeve(m, schema, id).then(|| super::ifc_sleeve::opening_of(m, schema, id)).flatten();
    let fills = if sleeve_of.is_some() { Vec::new() } else { relations_of(m, schema, id, "IfcRelFillsElement", "RelatedBuildingElement")? };
    let opening_slot = slot_of(schema, "IfcRelFillsElement", "RelatingOpeningElement")?;
    for f in fills {
        if let Some(op) = m
            .get(f)
            .and_then(|e| e.attributes.get(opening_slot))
            .and_then(|v| v.as_ref_id())
        {
            openings_to_check.push(op);
        }
    }
    // Parts of an assembly go with it.
    let mut i = 0;
    while i < victims.len() {
        let v = victims[i];
        for r in relations_of(m, schema, v, "IfcRelAggregates", "RelatingObject")? {
            let parts = slot_of(schema, "IfcRelAggregates", "RelatedObjects")?;
            if let Some(IV::List(items)) = m.get(r).and_then(|e| e.attributes.get(parts)).cloned() {
                for part in items.iter().filter_map(|x| x.as_ref_id()) {
                    if !victims.contains(&part) {
                        victims.push(part);
                    }
                }
            }
        }
        i += 1;
    }
    let mut removed_guids: Vec<String> = Vec::new();
    let mut count = 0usize;
    for v in victims.iter().copied() {
        count += cascade_remove(m, schema, v, &mut removed_guids)?;
    }
    for op in openings_to_check {
        if m.contains(op) && ifc::fillings_of(m, schema, op).map(|f| f.is_empty()).unwrap_or(false) {
            count += cascade_remove(m, schema, op, &mut removed_guids)?;
        }
    }
    // what goes with an element is deleted after it, by another call
    t.deleted.extend(removed_guids);
    count += t.info.get("removed_entities").and_then(J::as_u64).unwrap_or(0) as usize;
    if let Some(op) = sleeve_of.filter(|op| m.contains(*op)) {
        let flag = (op, super::ifc_penetration::OPENING_SET.to_string(), "Sleeve".to_string(), json!(false), Some("IFCBOOLEAN"));
        super::ifc_mep::write_props(m, schema, vec![flag], t)?;
    }
    t.info.insert("removed_entities".into(), json!(count));
    t.info
        .insert("dangling_references".into(), json!(m.dangling_references().len()));
    let orphans: Vec<String> = left_without_host
        .into_iter()
        .filter(|f| m.contains(*f))
        .filter_map(|f| guid(m, schema, f))
        .collect();
    if !orphans.is_empty() {
        t.info.insert("orphaned_fillings".into(), json!(orphans));
    }
    Ok(())
}

/// Remove `id` and everything that only it held together: references to it are taken out of lists or set to
/// `$` (a relationship that would be left empty goes), and what only it referred to goes when nothing else
/// refers to it. Returns how many entities were removed.
pub(super) fn cascade_remove(
    m: &mut Model,
    schema: &'static Schema,
    id: ifc::EntityId,
    guids: &mut Vec<String>,
) -> Result<usize, ApiErr> {
    let mut work = vec![id];
    let mut removed = 0usize;
    while let Some(cur) = work.pop() {
        if !m.contains(cur) {
            continue;
        }
        if removed > 200_000 {
            return Err(err(
                "edit_failed",
                "delete would remove more than 200000 entities: refused",
            ));
        }
        let entity = m.get(cur).cloned().expect("checked above");
        // 1. everybody that refers to `cur`
        let referrers: Vec<(ifc::EntityId, usize)> = m
            .reverse_index()
            .referrers(cur)
            .iter()
            .map(|r| (r.from, r.slot))
            .collect();
        for (from, slot) in referrers {
            if from == cur {
                continue;
            }
            let Some(holder) = m.get(from).cloned() else { continue };
            let ty = holder.type_name.to_string();
            match holder.attributes.get(slot) {
                Some(IV::Ref(_)) => {
                    // a single reference: optional slots become `$`; a relationship or a required slot cannot stay
                    let optional = ifc::attribute_slots(schema, &ty)
                        .ok()
                        .and_then(|s| s.get(slot).map(|a| a.optional))
                        .unwrap_or(false);
                    if optional && !is_rel(&ty) {
                        m.set_attribute(from, slot, IV::Null);
                    } else {
                        work.push(from);
                    }
                }
                Some(IV::List(items)) => {
                    let kept: Vec<IV> = items.iter().filter(|v| v.as_ref_id() != Some(cur)).cloned().collect();
                    if kept.is_empty() {
                        work.push(from);
                    } else {
                        m.set_attribute(from, slot, IV::List(kept));
                    }
                }
                _ => {
                    // nested deeper (a list of lists, a typed wrapper): drop the whole holder
                    work.push(from);
                }
            }
        }
        // 2. the entity itself; what it referred to goes when nothing else refers to it
        if let Some(g) = guid(m, schema, cur) {
            if !guids.contains(&g) {
                guids.push(g);
            }
        }
        let refs = entity.references();
        m.remove(cur);
        removed += 1;
        for r in refs {
            if disposable(m, schema, r) && !m.reverse_index().is_referenced(r) {
                work.push(r);
            }
        }
    }
    Ok(removed)
}

// ------------------------------------------------------------------------------------------------ save

impl IfcDoc {
    /// The model as a file, as it is: nothing is read back.
    pub(crate) fn write_to(&self, path: &str) -> Result<(), String> {
        let bytes = ifc::StepCodec.write_bytes(&self.model).map_err(|e| format!("ifc write: {e}"))?;
        std::fs::write(path, packed(path, &bytes)).map_err(|e| format!("write {path}: {e}"))
    }

    /// Write the model (spec 9.4): to `tmp`, read it back, compare the entity count per class and the set
    /// of GlobalIds with the model in memory, and only then rename `tmp` to `target`. A difference is a
    /// `save_mismatch` error and the written file stays as `tmp` (`.partial`).
    pub(crate) fn save_checked(&self, target: &str, tmp: &str) -> Result<J, ApiErr> {
        let bytes = ifc::StepCodec
            .write_bytes(&self.model)
            .map_err(|e| err("io", format!("ifc write: {e}")))?;
        let _ = std::fs::remove_file(tmp);
        // No directory is made on the way: an impossible path is an io error.
        std::fs::write(tmp, packed(target, &bytes)).map_err(|e| err("io", format!("write {tmp}: {e}")))?;
        let back = ifc::StepCodec.read_bytes(&bytes).map_err(|e| {
            err(
                "save_mismatch",
                format!("the written file does not read back: {e} (left as {tmp})"),
            )
        })?;
        let before: HashMap<&str, usize> = self.model.type_histogram().into_iter().collect();
        let after: HashMap<&str, usize> = back.type_histogram().into_iter().collect();
        let mut diff: Vec<J> = Vec::new();
        let mut names: Vec<&&str> = before.keys().chain(after.keys()).collect();
        names.sort();
        names.dedup();
        for name in names {
            let (b, a) = (
                before.get(*name).copied().unwrap_or(0),
                after.get(*name).copied().unwrap_or(0),
            );
            if a != b {
                diff.push(json!({"class": self.class_name(name), "before": b, "after": a}));
            }
        }
        let guids = |m: &Model| -> HashSet<String> { m.ids().filter_map(|id| guid(m, self.schema, id)).collect() };
        let (g_before, g_after) = (guids(&self.model), guids(&back));
        let (lost, gained) = (
            g_before.difference(&g_after).count(),
            g_after.difference(&g_before).count(),
        );
        if !diff.is_empty() || lost > 0 || gained > 0 {
            return Err((
                "save_mismatch".to_string(),
                format!(
                    "the written file differs from the model in memory: {} class(es) with another count, \
                     {lost} GlobalId(s) lost, {gained} new; the file is left as {tmp} for inspection. First: {}",
                    diff.len(),
                    J::Array(diff.iter().take(5).cloned().collect())
                ),
            ));
        }
        std::fs::rename(tmp, target).map_err(|e| {
            let _ = std::fs::remove_file(tmp);
            err("io", format!("rename {tmp} -> {target}: {e}"))
        })?;
        Ok(json!({
            "saved": target,
            "format": "ifc",
            "bytes": bytes.len(),
            "entities_before": self.model.len(),
            "entities_after": back.len(),
            "guids": g_before.len(),
            "lost": [],
        }))
    }
}
