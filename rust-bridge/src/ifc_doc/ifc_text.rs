// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The texts of an IFC model that a person reads, for translation (the IFC side of `extract_texts` /
//! `apply_texts`; drawings have their own in `lib.rs`).
//!
//! What counts as a text: the `Name`, `Description`, `ObjectType` and `LongName` of every object, type, storey and
//! space (everything below `IfcObjectDefinition`), and the text values (`IfcLabel`, `IfcText`) of single-value
//! properties that stand on the object itself (not those of the standard `Pset_*` / `Qto_*` sets, which the library
//! does not let this build write). What does not: identifiers and tags, the names of property sets and
//! properties (they are keys that other programs look up), relationships, units and everything that is not text.
//!
//! A text has an id that names the place it lives in, `"<GlobalId>#<Attribute>"` for attributes and
//! `"<GlobalId>#prop:<set>::<property>"` for properties, so the same translation file fits the model again. Applying
//! a translation is `edit_batch`es of `set_attr` / `set_prop` edits (a batch takes 1000 at most): the history takes
//! them as steps, `undo` brings the original texts back, and an unsaved model stays marked as changed.
use std::collections::HashMap;

use serde_json::{json, Value};

use super::ifc_edit::is_a;
use super::*;
use crate::sessions::{Doc, Session, Slot};

/// The attributes of an object that hold words, with the `type` a text of it gets.
const FIELDS: &[(&str, &str)] =
    &[("Name", "NAME"), ("Description", "DESCRIPTION"), ("ObjectType", "OBJECTTYPE"), ("LongName", "LONGNAME")];

/// Measures whose values are words for a reader (the others are tags, identifiers, numbers).
const TEXT_MEASURES: &[&str] = &["IFCLABEL", "IFCTEXT"];

/// One text of the model.
struct Item {
    id: String,
    kind: &'static str,
    text: String,
    class: String,
}

fn prop_id(guid: &str, pset: &str, name: &str) -> String {
    format!("{guid}#prop:{pset}::{name}")
}

impl IfcDoc {
    fn texts(&self) -> Vec<Item> {
        let mut out = Vec::new();
        for (id, entity) in self.model.iter() {
            if !is_a(&self.model, self.schema, id, "IfcObjectDefinition") {
                continue;
            }
            let Some(guid) = self.guid_of(id) else { continue };
            let class = self.class_name(&entity.type_name);
            let Ok(slots) = ifc::attribute_slots(self.schema, &entity.type_name) else { continue };
            for (field, kind) in FIELDS {
                let Some(slot) = slots.iter().find(|s| s.name.eq_ignore_ascii_case(field)) else { continue };
                if let Some(ifc::Value::Text(t)) = entity.attribute(slot.index) {
                    if !t.trim().is_empty() {
                        out.push(Item { id: format!("{guid}#{field}"), kind, text: t.to_string(), class: class.clone() });
                    }
                }
            }
        }
        let props = self.props.get_or_init(|| Arc::new(resolved_properties(&self.model).0));
        for (id, sets) in props.iter() {
            let Some(guid) = self.guid_of(*id) else { continue };
            let class = self.model.get(*id).map(|e| self.class_name(&e.type_name)).unwrap_or_default();
            for r in sets.iter().filter(|r| r.source == Source::Occurrence) {
                let Some(pset) = r.set.name.as_deref() else { continue };
                // the sets of the standard catalog are not written by this build (the library refuses them)
                if pset.starts_with("Pset_") || pset.starts_with("Qto_") {
                    continue;
                }
                for p in &r.set.properties {
                    let (Some(name), PropertyValue::Single { value: Some(MeasureValue { measure, scalar: Scalar::Text(t) }), .. }) =
                        (p.name.as_deref(), &p.value)
                    else {
                        continue;
                    };
                    let is_text = measure.as_deref().is_some_and(|m| TEXT_MEASURES.iter().any(|x| m.eq_ignore_ascii_case(x)));
                    if is_text && !t.trim().is_empty() {
                        out.push(Item { id: prop_id(&guid, pset, name), kind: "PROP", text: t.to_string(), class: class.clone() });
                    }
                }
            }
        }
        out
    }

    /// `extract_texts`: `{"texts":[{"id","type","text","layer"}], "count"}`. `layer` carries the class of the
    /// element, so the rows look like the rows of a drawing (type, where it is, id).
    pub(crate) fn op_extract_texts(&self) -> Value {
        let items = self.texts();
        json!({
            "count": items.len(),
            "texts": items.iter().map(|i| json!({"id": i.id, "type": i.kind, "text": i.text, "layer": i.class})).collect::<Vec<_>>(),
        })
    }
}

/// `apply_texts` on a session of an IFC model: `{"texts":[{"id","text"}, ...]}`. Texts that equal the present ones
/// are left alone, ids that name nothing are counted in `unknown`, an edit that the model refuses is listed in
/// `failed` and does not stop the others. What changed is one history step per 1000 edits (`steps`).
pub(crate) fn apply_texts(slot: &Slot, v: &Value) -> Result<Value, ApiErr> {
    if v.get("dry_run").and_then(|x| x.as_bool()) == Some(true) {
        return apply_texts_in(&mut slot.look(Session::apart), v);
    }
    slot.change(|s| apply_texts_in(s, v))
}

/// The same in a session that the caller holds.
pub(crate) fn apply_texts_in(s: &mut Session, v: &Value) -> Result<Value, ApiErr> {
    let list = v
        .get("texts")
        .and_then(|x| x.as_array())
        .ok_or_else(|| err("bad_args", "apply_texts needs \"texts\": [ {\"id\", \"text\"}, ... ]"))?;
    let now: HashMap<String, String> = match &s.doc {
        Doc::Ifc(doc) => doc.texts().into_iter().map(|i| (i.id, i.text)).collect(),
        Doc::Cad(_) => return Err(err("internal", "apply_texts: not an IFC model")),
    };
    // attributes go one edit each; the property values go together in one (the library reads the model once for them)
    let mut edits: Vec<Value> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut items: Vec<Value> = Vec::new();
    let mut item_ids: Vec<String> = Vec::new();
    let (mut unknown, mut same) = (0usize, 0usize);
    for item in list {
        let id = item.get("id").and_then(|x| x.as_str()).unwrap_or_default();
        let Some(new) = item.get("text").and_then(|x| x.as_str()) else { continue };
        let Some(old) = now.get(id) else {
            unknown += 1;
            continue;
        };
        if old == new {
            same += 1;
            continue;
        }
        let Some((guid, place)) = id.split_once('#') else { continue };
        if let Some(rest) = place.strip_prefix("prop:") {
            let Some((pset, name)) = rest.split_once("::") else {
                unknown += 1;
                continue;
            };
            items.push(json!({"target": guid, "pset": pset, "name": name, "value": new}));
            item_ids.push(id.to_string());
        } else {
            edits.push(json!({"action": "set_attr", "target": guid, "params": {"name": place, "value": new}}));
            ids.push(id.to_string());
        }
    }
    let dry = v.get("dry_run").and_then(|x| x.as_bool()).unwrap_or(false);
    let mut reply = json!({"applied": 0, "steps": 0, "unchanged": same, "unknown": unknown, "failed": []});
    if dry {
        reply["dry_run"] = json!(true);
    }
    if edits.is_empty() && items.is_empty() {
        return Ok(reply);
    }
    // A batch takes at most `MAX_BATCH` edits: a big model is applied in as many steps as that makes (`steps`).
    let mut batches: Vec<(Vec<Value>, Vec<String>)> = edits
        .chunks(crate::edit::MAX_BATCH)
        .zip(ids.chunks(crate::edit::MAX_BATCH))
        .map(|(e, i)| (e.to_vec(), i.to_vec()))
        .collect();
    if !items.is_empty() {
        batches.push((vec![json!({"action": "set_prop_batch", "params": {"items": items}})], Vec::new()));
    }
    let (mut failed, mut applied, mut steps) = (Vec::new(), 0usize, 0usize);
    let mut rev = Value::Null;
    for (chunk, chunk_ids) in &batches {
        // C18.2: a dry run tries every step against the model as it is (the steps touch different texts)
        let req = json!({"op": "edit_batch", "edits": chunk, "atomic": false, "validate": false, "dry_run": dry});
        let done = crate::edit::run_in(s, "edit_batch", &req)?;
        let results = done.get("results").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        let before = applied;
        for (i, r) in results.iter().enumerate() {
            if r.get("ok").and_then(|x| x.as_bool()) != Some(true) {
                let error = r.get("error").cloned().unwrap_or(Value::Null);
                if chunk_ids.is_empty() {
                    // the whole property batch was refused
                    failed.extend(item_ids.iter().map(|id| json!({"id": id, "error": error})));
                } else if let Some(id) = chunk_ids.get(i) {
                    failed.push(json!({"id": id, "error": error}));
                }
            } else if chunk_ids.is_empty() {
                // the property batch: its own count, and the items that the library refused
                applied += r.get("applied").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                for f in r.get("failed").and_then(|x| x.as_array()).into_iter().flatten() {
                    let id = f.get("index").and_then(|x| x.as_u64()).and_then(|k| item_ids.get(k as usize));
                    failed.push(json!({"id": id, "error": {"code": "edit_failed", "msg": f.get("msg")}}));
                }
            } else {
                applied += 1;
            }
        }
        if applied > before {
            steps += 1;
        }
        rev = done.get("rev").cloned().unwrap_or(Value::Null);
    }
    reply["applied"] = json!(applied);
    reply["steps"] = json!(steps);
    reply["failed"] = json!(failed);
    reply["rev"] = rev;
    Ok(reply)
}
