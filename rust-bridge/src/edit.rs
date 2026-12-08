// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Phase 6 (supreme spec 9): edits by `{target, action, params}`, `edit_batch`, `undo` / `redo` / `history`,
//! and the rules of `save`.
//!
//! One engine for both kinds of file. An IFC model is edited through `ifc_doc::ifc_edit` and its undo history
//! holds the library's `Inverse` records (small, exact). A drawing keeps a copy of the document taken before
//! each edit. Both live in the session, in memory only; a session that has been edited is never dropped from
//! the API cache behind the caller's back.
use std::time::{SystemTime, UNIX_EPOCH};

use acadrust::document::CadDocument;
use acadrust::entities::EntityType;
use acadrust::tables::Layer;
use acadrust::types::{Color, Handle, Transform, Vector3};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use serde_json::{json, Value};

use crate::ifc_doc::ifc_edit::{edit_failed, Findings, Touched};
use crate::ifc_doc::ApiErr;
use crate::{Doc, Session};

/// Undo steps kept (spec 9.3).
pub const MAX_UNDO: usize = 20;
/// Memory the drawing snapshots may take together (spec 9.3), estimated from the file size.
pub const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// Edits in one `edit_batch`.
pub const MAX_BATCH: usize = 1000;

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

fn bad(msg: impl Into<String>) -> ApiErr {
    err("bad_args", msg)
}

/// What an undo or redo puts back.
pub enum Snap {
    /// IFC: the step itself is in `EditState::ifc` (the library's `History`, which re-bases the steps).
    Ifc,
    /// A drawing: the whole document as it was.
    Cad(Box<CadDocument>),
}

struct Entry {
    rev_before: u64,
    rev_after: u64,
    action: String,
    target: String,
    ts: u128,
    /// What the edit did when it ran forwards (GUIDs or handles): an undo reports `created` as deleted and the other way round.
    changed: Vec<String>,
    created: Vec<String>,
    deleted: Vec<String>,
    snap: Snap,
}

/// Revision counter and history of one session.
pub struct EditState {
    /// Grows by one with every applied edit or batch; undo and redo move it back and forth.
    pub rev: u64,
    /// The revision that was last written to a file (`Some(0)`: the file as opened); `None` when that state was
    /// undone and then replaced by a new edit.
    saved_rev: Option<u64>,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    /// The findings of the model as it is, kept so the next edit only validates once (IFC).
    baseline: Option<Findings>,
    /// The undo and redo steps of an IFC model (what `undo` and `redo` above describe, entry by entry).
    ifc: ifc::History,
}

impl Default for EditState {
    fn default() -> Self {
        EditState {
            rev: 0,
            saved_rev: Some(0),
            undo: Vec::new(),
            redo: Vec::new(),
            baseline: None,
            ifc: ifc::History::new(MAX_UNDO),
        }
    }
}

impl EditState {
    /// Edits that no file holds yet.
    pub fn unsaved(&self) -> bool {
        self.saved_rev != Some(self.rev)
    }

    /// A document that was never saved: not even "revision 0" is in a file.
    pub fn mark_unsaved(&mut self) {
        self.saved_rev = None;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `edit`, `edit_batch`, `undo`, `redo`, `history`.
pub(crate) fn run(s: &mut Session, op: &str, v: &Value) -> Result<Value, ApiErr> {
    match op {
        "edit" => edit(s, v, false),
        "edit_batch" => edit(s, v, true),
        "undo" => step(s, true),
        "redo" => step(s, false),
        "history" => Ok(history(s)),
        _ => Err(bad(format!("unknown op: {op}"))),
    }
}

fn history(s: &Session) -> Value {
    let list = |v: &Vec<Entry>| -> Vec<Value> {
        v.iter()
            .map(|e| json!({"rev": e.rev_after, "action": e.action, "target": e.target, "ts": e.ts}))
            .collect()
    };
    json!({
        "rev": s.edit.rev,
        "unsaved": s.edit.unsaved(),
        "can_undo": !s.edit.undo.is_empty(),
        "can_redo": !s.edit.redo.is_empty(),
        "entries": list(&s.edit.undo),
        "redo": list(&s.edit.redo),
        "limits": {"steps": MAX_UNDO, "bytes": MAX_BYTES},
    })
}

// -------------------------------------------------------------------------------------------- edit

fn edit(s: &mut Session, v: &Value, batch: bool) -> Result<Value, ApiErr> {
    let edits: Vec<Value> = if batch {
        v.get("edits")
            .and_then(|x| x.as_array())
            .cloned()
            .ok_or_else(|| bad("edit_batch needs \"edits\": [ {target, action, params}, ... ]"))?
    } else {
        vec![v.clone()]
    };
    if edits.is_empty() {
        return Err(bad("edit_batch: \"edits\" is empty"));
    }
    if edits.len() > MAX_BATCH {
        return Err(bad(format!("edit_batch takes at most {MAX_BATCH} edits")));
    }
    let atomic = v.get("atomic").and_then(|x| x.as_bool()).unwrap_or(batch);
    let validate = v.get("validate").and_then(|x| x.as_bool()).unwrap_or(true);
    let rev_before = s.edit.rev;
    let label = if edits.len() == 1 {
        (
            edits[0]
                .get("action")
                .and_then(|x| x.as_str())
                .unwrap_or("?")
                .to_string(),
            edits[0]
                .get("target")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        )
    } else {
        (format!("batch of {}", edits.len()), String::new())
    };
    let est = (s.stamp.0.max(1 << 20)).saturating_mul(4);
    let (snap, touched, validate_json, warning_level, results, applied) = match &mut s.doc {
        Doc::Ifc(doc) => {
            let done = doc.edit_batch(&edits, batch, atomic, validate, &mut s.edit.baseline, &mut s.edit.ifc)?;
            // edits that changed nothing are not a step: no revision, nothing to undo
            let applied = if done.pushed { done.applied } else { 0 };
            (
                Snap::Ifc,
                done.touched,
                done.validate,
                done.warning_level,
                done.results,
                applied,
            )
        }
        Doc::Cad(doc) => {
            let before = Box::new(doc.clone());
            let mut touched = Touched::default();
            let mut results = Vec::new();
            let mut applied = 0usize;
            for (i, e) in edits.iter().enumerate() {
                match cad_edit(doc, e) {
                    Ok(t) => {
                        let mut line = json!({"ok": true, "action": e["action"], "target": e["target"]});
                        line["changed"] = json!(t.changed);
                        for (k, val) in &t.info {
                            line[k.as_str()] = val.clone();
                        }
                        results.push(line);
                        touched.changed.extend(t.changed.clone());
                        touched.created.extend(t.created.clone());
                        touched.deleted.extend(t.deleted.clone());
                        if !batch {
                            touched.info = t.info.clone(); // a single edit reports its facts at the top of the reply
                        }
                        applied += 1;
                    }
                    Err(cause) => {
                        if atomic || !batch {
                            *doc = *before;
                            return Err(if batch { edit_failed(i, &cause) } else { cause });
                        }
                        results.push(json!({
                            "ok": false, "action": e["action"], "target": e["target"],
                            "error": {"code": cause.0, "msg": cause.1},
                        }));
                    }
                }
            }
            if applied == 0 {
                (Snap::Cad(before), touched, None, None, results, 0)
            } else {
                (Snap::Cad(before), touched, None, None, results, applied)
            }
        }
    };
    if applied == 0 {
        // a non-atomic batch in which nothing applied: no new revision, no history entry
        return Ok(json!({
            "changed": [], "created": [], "deleted": [], "rev": s.edit.rev, "applied": 0, "results": results,
        }));
    }
    s.edit.rev += 1;
    if s.edit.saved_rev.is_some_and(|r| r > rev_before) {
        s.edit.saved_rev = None; // the saved state belonged to the branch that this edit discards
    }
    s.edit.redo.clear();
    s.auto = false; // an edited session is kept until it is closed: the edits exist only here
    s.edit.undo.push(Entry {
        rev_before,
        rev_after: s.edit.rev,
        action: label.0,
        target: label.1,
        ts: now_ms(),
        changed: touched.changed.clone(),
        created: touched.created.clone(),
        deleted: touched.deleted.clone(),
        snap,
    });
    trim(s, est);
    let mut out = json!({
        "changed": touched.changed,
        "created": touched.created,
        "deleted": touched.deleted,
        "rev": s.edit.rev,
        "applied": applied,
        "unsaved": s.edit.unsaved(),
    });
    if !batch {
        for (k, val) in &touched.info {
            out[k.as_str()] = val.clone();
        }
    } else {
        out["results"] = json!(results);
    }
    if let Some(vj) = validate_json {
        out["validate"] = vj;
    }
    if let Some(w) = warning_level {
        out["warning_level"] = json!(w);
    }
    Ok(out)
}

/// Drop the oldest steps beyond the limits.
fn trim(s: &mut Session, est_cad_bytes: u64) {
    while s.edit.undo.len() > MAX_UNDO {
        s.edit.undo.remove(0);
    }
    let cad = |e: &Entry| matches!(e.snap, Snap::Cad(_));
    loop {
        let n = s.edit.undo.iter().filter(|e| cad(e)).count() + s.edit.redo.iter().filter(|e| cad(e)).count();
        if n as u64 * est_cad_bytes <= MAX_BYTES || s.edit.undo.len() <= 1 {
            break;
        }
        s.edit.undo.remove(0);
    }
}

// ------------------------------------------------------------------------------------- undo, redo

fn step(s: &mut Session, undo: bool) -> Result<Value, ApiErr> {
    let entry = if undo { s.edit.undo.pop() } else { s.edit.redo.pop() };
    let Some(entry) = entry else {
        return Err(err(
            "not_found",
            if undo { "nothing to undo" } else { "nothing to redo" },
        ));
    };
    let Entry {
        rev_before,
        rev_after,
        action,
        target,
        ts,
        changed,
        created,
        deleted,
        snap,
    } = entry;
    let new_snap = match (&mut s.doc, snap) {
        (Doc::Ifc(doc), Snap::Ifc) => {
            if let Err(e) = doc.step_history(&mut s.edit.ifc, undo) {
                // nothing was applied: the entry goes back where it came from
                let back = Entry {
                    rev_before,
                    rev_after,
                    action,
                    target,
                    ts,
                    changed,
                    created,
                    deleted,
                    snap: Snap::Ifc,
                };
                if undo {
                    s.edit.undo.push(back);
                } else {
                    s.edit.redo.push(back);
                }
                return Err(e);
            }
            Snap::Ifc
        }
        (Doc::Cad(doc), Snap::Cad(saved)) => {
            let old = std::mem::replace(doc, *saved);
            Snap::Cad(Box::new(old))
        }
        (_, _) => {
            // cannot happen: a session never changes its kind of document
            return Err(err("internal", "the history does not match the document"));
        }
    };
    s.edit.baseline = None;
    s.auto = false;
    let (rev_now, back) = if undo { (rev_before, true) } else { (rev_after, false) };
    s.edit.rev = rev_now;
    let report = if undo {
        (changed.clone(), deleted.clone(), created.clone())
    } else {
        (changed.clone(), created.clone(), deleted.clone())
    };
    let moved = Entry {
        rev_before,
        rev_after,
        action: action.clone(),
        target,
        ts,
        changed,
        created,
        deleted,
        snap: new_snap,
    };
    if back {
        s.edit.redo.push(moved);
    } else {
        s.edit.undo.push(moved);
    }
    Ok(json!({
        "rev": s.edit.rev,
        if undo { "undone" } else { "redone" }: action,
        "changed": report.0,
        "created": report.1,
        "deleted": report.2,
        "unsaved": s.edit.unsaved(),
        "can_undo": !s.edit.undo.is_empty(),
        "can_redo": !s.edit.redo.is_empty(),
    }))
}

// ------------------------------------------------------------------------------------- drawings

fn parse_handle(text: &str) -> Result<Handle, ApiErr> {
    let t = text.trim().trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(t, 16)
        .map(Handle::from)
        .map_err(|_| bad(format!("{text} is not a handle (hexadecimal, as in the scene)")))
}

fn f(p: &Value, key: &str) -> Result<Option<f64>, ApiErr> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_f64() {
            Some(x) if x.is_finite() => Ok(Some(x)),
            _ => Err(bad(format!("\"{key}\" must be a finite number"))),
        },
    }
}

const CAD_ACTIONS: &[&str] = &[
    "set_layer",
    "set_color",
    "move",
    "rotate",
    "scale",
    "set_text",
    "delete",
    "set_xdata_guid",
    // Phase 6A (draw_ops.rs)
    "add",
    "set_geom",
    "clone",
    "mirror",
    "explode",
    "set_linetype",
    "set_lineweight",
    "add_layer",
    "set_layer_props",
    "delete_layer",
    "make_block",
];

/// Actions that name no entity: they create one, or work on the layer table, or name many entities themselves.
const NO_TARGET: &[&str] = &["add", "add_layer", "set_layer_props", "delete_layer", "make_block"];

fn cad_edit(doc: &mut CadDocument, e: &Value) -> Result<Touched, ApiErr> {
    let action = e
        .get("action")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("an edit needs \"action\""))?;
    if !CAD_ACTIONS.contains(&action) {
        return Err(bad(format!(
            "unknown action: {action} (a drawing knows: {})",
            CAD_ACTIONS.join(", ")
        )));
    }
    let p = match e.get("params") {
        Some(x) if x.is_object() => x.clone(),
        _ => json!({}),
    };
    if NO_TARGET.contains(&action) {
        let mut t = Touched::default();
        match action {
            "add" => {
                let (h, info) = crate::draw_ops::add(doc, &p)?;
                t.created.push(h.clone());
                if let Some(a) = info.get("annotation").and_then(|x| x.as_str()) {
                    t.created.push(a.to_string());
                }
                t.info = info;
                t.info.insert("h".into(), json!(h));
            }
            "make_block" => {
                let (made, gone, info) = crate::draw_ops::make_block(doc, &p)?;
                if let Some(h) = made.first() {
                    t.info.insert("h".into(), json!(h));
                }
                t.created = made;
                t.deleted = gone;
                for (k, v) in info {
                    t.info.insert(k, v);
                }
            }
            "add_layer" => t.info = crate::draw_ops::add_layer(doc, &p)?,
            "set_layer_props" => t.info = crate::draw_ops::set_layer_props(doc, &p)?,
            _ => t.info = crate::draw_ops::delete_layer(doc, &p)?,
        }
        return Ok(t);
    }
    let target_text = e
        .get("target")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("an edit needs \"target\" (the handle)"))?;
    let handle = parse_handle(target_text)?;
    let key = format!("{:X}", handle.value());
    let mut t = Touched::default();
    t.changed.push(key.clone());
    if doc.get_entity(handle).is_none() {
        return Err(err("not_found", format!("no entity with handle {target_text}")));
    }
    match action {
        "set_layer" => {
            let name = p
                .get("layer")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| bad("params need \"layer\""))?;
            if !doc.layers.contains(name) {
                doc.layers
                    .add(Layer::new(name))
                    .map_err(|m| err("edit_failed", format!("cannot create layer {name}: {m}")))?;
                t.info.insert("layer_created".into(), json!(true));
            }
            let ent = doc.get_entity_mut(handle).expect("checked above").as_entity_mut();
            t.info.insert("old".into(), json!(ent.layer()));
            ent.set_layer(name.to_string());
            t.info.insert("new".into(), json!(name));
        }
        "set_color" => {
            let color = if let Some(i) = p.get("aci").and_then(|x| x.as_i64()) {
                if !(0..=256).contains(&i) {
                    return Err(bad("\"aci\" is 0..256 (0 = by block, 256 = by layer)"));
                }
                Color::from_index(i as i16)
            } else if let Some(rgb) = p.get("rgb").and_then(|x| x.as_array()) {
                let c: Vec<i64> = rgb.iter().filter_map(|x| x.as_i64()).collect();
                if c.len() != 3 || c.iter().any(|x| !(0..=255).contains(x)) {
                    return Err(bad("\"rgb\" is [r, g, b], each 0..255"));
                }
                Color::Rgb {
                    r: c[0] as u8,
                    g: c[1] as u8,
                    b: c[2] as u8,
                }
            } else {
                return Err(bad("params need \"aci\" (0..256) or \"rgb\" ([r, g, b])"));
            };
            let ent = doc.get_entity_mut(handle).expect("checked above").as_entity_mut();
            t.info.insert("old".into(), json!(format!("{:?}", ent.color())));
            ent.set_color(color);
            t.info.insert("new".into(), json!(format!("{:?}", color)));
        }
        "move" => {
            let d = Vector3::new(
                f(&p, "dx")?.unwrap_or(0.0),
                f(&p, "dy")?.unwrap_or(0.0),
                f(&p, "dz")?.unwrap_or(0.0),
            );
            if d.x == 0.0 && d.y == 0.0 && d.z == 0.0 {
                return Err(bad("move needs a non-zero dx, dy or dz (drawing units)"));
            }
            doc.get_entity_mut(handle)
                .expect("checked above")
                .as_entity_mut()
                .translate(d);
        }
        "rotate" => {
            let deg = f(&p, "deg")?.ok_or_else(|| bad("rotate needs \"deg\" (counter-clockwise)"))?;
            let ent = doc.get_entity_mut(handle).expect("checked above").as_entity_mut();
            let centre = about(&p, ent.bounding_box())?;
            let tr = Transform::from_translation(Vector3::new(-centre.x, -centre.y, 0.0))
                .then(&Transform::from_rotation(Vector3::new(0.0, 0.0, 1.0), deg.to_radians()))
                .then(&Transform::from_translation(Vector3::new(centre.x, centre.y, 0.0)));
            ent.apply_transform(&tr);
        }
        "scale" => {
            let uniform = f(&p, "factor")?;
            let (sx, sy, sz) = match uniform {
                Some(k) => (k, k, k),
                None => (
                    f(&p, "sx")?.unwrap_or(1.0),
                    f(&p, "sy")?.unwrap_or(1.0),
                    f(&p, "sz")?.unwrap_or(1.0),
                ),
            };
            if sx <= 0.0 || sy <= 0.0 || sz <= 0.0 {
                return Err(bad(
                    "scale factors must be positive (\"factor\", or \"sx\", \"sy\", \"sz\")",
                ));
            }
            let ent = doc.get_entity_mut(handle).expect("checked above").as_entity_mut();
            let centre = about(&p, ent.bounding_box())?;
            ent.apply_scaling_with_origin(Vector3::new(sx, sy, sz), Vector3::new(centre.x, centre.y, 0.0));
        }
        "set_text" => {
            let new = p
                .get("text")
                .and_then(|x| x.as_str())
                .ok_or_else(|| bad("params need \"text\""))?;
            let ent = doc.get_entity_mut(handle).expect("checked above");
            let old = match ent {
                EntityType::Text(x) => std::mem::replace(&mut x.value, new.to_string()),
                EntityType::MText(x) => std::mem::replace(&mut x.value, new.to_string()),
                EntityType::AttributeEntity(x) => std::mem::replace(&mut x.value, new.to_string()),
                EntityType::AttributeDefinition(x) => std::mem::replace(&mut x.default_value, new.to_string()),
                other => {
                    return Err(err(
                        "not_supported_for_format",
                        format!(
                            "{} has no text to set (TEXT, MTEXT and attributes have)",
                            other.as_entity().entity_type()
                        ),
                    ))
                }
            };
            t.info.insert("old".into(), json!(old));
            t.info.insert("new".into(), json!(new));
        }
        "delete" => {
            doc.remove_entity(handle)
                .ok_or_else(|| err("not_found", format!("no entity with handle {target_text}")))?;
            t.changed.clear();
            t.deleted.push(key);
        }
        "set_xdata_guid" => {
            let g = p
                .get("guid")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty() && s.len() <= 64 && !s.contains(char::is_whitespace));
            let g = g.ok_or_else(|| bad("params need \"guid\" (no spaces, at most 64 characters)"))?;
            if !doc.app_ids.contains("SKT") {
                doc.app_ids
                    .add(acadrust::tables::AppId::new("SKT"))
                    .map_err(|m| err("edit_failed", format!("cannot register the XDATA application SKT: {m}")))?;
            }
            let mut rec = ExtendedDataRecord::new("SKT");
            rec.add_value(XDataValue::String(format!("guid:{g}")));
            doc.get_entity_mut(handle)
                .expect("checked above")
                .common_mut()
                .extended_data
                .upsert_record(rec);
            t.info.insert("guid".into(), json!(g));
        }
        "set_geom" => {
            let info = crate::draw_ops::set_geom(doc, handle, &p)?;
            t.info = info;
        }
        "clone" => {
            let made = crate::draw_ops::clone_entity(doc, handle, &p)?;
            t.changed.clear();
            t.info.insert("new_h".into(), json!(made[0]));
            t.info.insert("new_handles".into(), json!(made));
            t.created = made;
        }
        "mirror" => {
            if let Some(nh) = crate::draw_ops::mirror(doc, handle, &p)? {
                t.changed.clear();
                t.info.insert("new_h".into(), json!(nh));
                t.created.push(nh);
            }
        }
        "explode" => {
            let made = crate::draw_ops::explode(doc, handle)?;
            t.changed.clear();
            t.deleted.push(key);
            t.info.insert("new_handles".into(), json!(made));
            t.created = made;
        }
        "set_linetype" => crate::draw_ops::set_linetype(doc, handle, &p)?,
        "set_lineweight" => crate::draw_ops::set_lineweight(doc, handle, &p)?,
        _ => unreachable!("checked against CAD_ACTIONS"),
    }
    Ok(t)
}

/// `about: [x, y]`, or the centre of the entity's bounding box.
fn about(p: &Value, bb: acadrust::types::BoundingBox3D) -> Result<Vector3, ApiErr> {
    match p.get("about") {
        None | Some(Value::Null) => {
            let c = Vector3::new((bb.min.x + bb.max.x) / 2.0, (bb.min.y + bb.max.y) / 2.0, 0.0);
            Ok(c)
        }
        Some(a) => {
            let v: Vec<f64> = a
                .as_array()
                .map(|l| l.iter().filter_map(|x| x.as_f64()).collect())
                .unwrap_or_default();
            if v.len() < 2 || !v.iter().all(|x| x.is_finite()) {
                return Err(bad("\"about\" is [x, y] in drawing units"));
            }
            Ok(Vector3::new(v[0], v[1], 0.0))
        }
    }
}

// ----------------------------------------------------------------------------------------- save

/// Counts of the solid bodies that a lossy writer could drop (spec 9.4).
fn acis_counts(doc: &CadDocument) -> (usize, usize, usize) {
    let (mut solids, mut regions, mut bodies) = (0, 0, 0);
    for e in doc.entities() {
        match e {
            EntityType::Solid3D(_) => solids += 1,
            EntityType::Region(_) => regions += 1,
            EntityType::Body(_) => bodies += 1,
            _ => {}
        }
    }
    (solids, regions, bodies)
}

/// Entities acadrust cannot write: they are named before the file is written.
fn unwritable(doc: &CadDocument) -> Vec<Value> {
    doc.entities()
        .filter_map(|e| match e {
            EntityType::Ole2Frame(_) | EntityType::Unknown(_) => Some(json!({
                "handle": format!("{:X}", e.common().handle.value()),
                "type": e.as_entity().entity_type(),
                "msg": "not written",
            })),
            _ => None,
        })
        .collect()
}

fn same_file(a: &str, b: &str) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// `save`, `save_as_dxf`, `save_as_dwg` (spec 9.4): never over the source file unless `overwrite:true`, written
/// to `<name>.partial` and renamed when it checks out.
pub(crate) fn save(s: &mut Session, op: &str, v: &Value, allow_path: bool, has_session: bool) -> Result<Value, ApiErr> {
    let overwrite = v.get("overwrite").and_then(|x| x.as_bool()).unwrap_or(false);
    let allow_loss = v.get("allow_loss").and_then(|x| x.as_bool()).unwrap_or(false);
    // "file" names the output only when the request names the session by `session`; otherwise it is the input.
    let explicit = v.get("path").is_some() || (has_session && v.get("file").is_some());
    let target = if explicit {
        crate::api_global::resolve_path(v, allow_path)?
    } else if overwrite {
        s.path.clone()
    } else {
        return Err(bad(
            "save needs a target: \"path\" (or \"file\" together with \"session\"), or \"overwrite\": true to write over the source file",
        ));
    };
    let over_source = same_file(&target, &s.path);
    if over_source && !overwrite {
        return Err(bad(
            "that is the source file: pass \"overwrite\": true to replace it, or save to another name",
        ));
    }
    let tmp = format!("{target}.partial");
    let mut reply = match &mut s.doc {
        Doc::Ifc(doc) => {
            if op != "save" {
                return Err(err(
                    "not_supported_for_format",
                    "save_as_dxf / save_as_dwg are for drawings; an IFC model is written with op save",
                ));
            }
            doc.save_checked(&target, &tmp)?
        }
        Doc::Cad(doc) => {
            let as_dwg = match op {
                "save_as_dwg" => true,
                "save_as_dxf" => false,
                _ => s.source_format == "dwg",
            };
            save_cad(doc, &target, &tmp, as_dwg, allow_loss)?
        }
    };
    if over_source {
        s.stamp = crate::file_stamp(&target);
    }
    reply["overwrote_source"] = json!(over_source);
    s.edit.saved_rev = Some(s.edit.rev);
    reply["unsaved"] = json!(false);
    Ok(reply)
}

fn save_cad(doc: &mut CadDocument, target: &str, tmp: &str, as_dwg: bool, allow_loss: bool) -> Result<Value, ApiErr> {
    let before = acis_counts(doc);
    let warnings = unwritable(doc);
    let _ = std::fs::remove_file(tmp);
    crate::save_drawing(doc, tmp, as_dwg).map_err(|e| {
        let _ = std::fs::remove_file(tmp);
        err("io", e)
    })?;
    let mut verified = Value::Null;
    if before != (0, 0, 0) {
        // Solid bodies are the one thing a writer may lose in silence: read the file back and count them.
        let bytes = std::fs::read(tmp).map_err(|e| err("io", format!("read back {tmp}: {e}")))?;
        let back = crate::read_cad_bytes(bytes, as_dwg).map_err(|e| {
            let _ = std::fs::remove_file(tmp);
            err("lossy_save", format!("the written file does not read back: {e}"))
        })?;
        let after = acis_counts(&back);
        verified = json!({
            "solid3d": {"before": before.0, "after": after.0},
            "region": {"before": before.1, "after": after.1},
            "body": {"before": before.2, "after": after.2},
        });
        if after != before && !allow_loss {
            let _ = std::fs::remove_file(tmp);
            return Err(err(
                "lossy_save",
                format!(
                    "the file would lose solid bodies (3DSOLID {}->{}, REGION {}->{}, BODY {}->{}); nothing was written. \
                     Pass \"allow_loss\": true to write it anyway",
                    before.0, after.0, before.1, after.1, before.2, after.2
                ),
            ));
        }
    }
    std::fs::rename(tmp, target).map_err(|e| {
        let _ = std::fs::remove_file(tmp);
        err("io", format!("rename {tmp} -> {target}: {e}"))
    })?;
    let bytes = std::fs::metadata(target).map(|m| m.len()).unwrap_or(0);
    Ok(json!({
        "saved": target,
        "format": if as_dwg { "dwg" } else { "dxf" },
        "bytes": bytes,
        "note": if as_dwg { "DWG writing is experimental: check the result in a CAD program" } else { "" },
        "warnings": warnings,
        "acis_check": verified,
    }))
}
