// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A copy of a document with its edits that outlives the app: Android may take the process away at any moment while the
//! app is out of sight, and what was drawn since the last save went with it.
//!
//! Two operations, for the app's own screens only (`cb_call`):
//!
//! - `backup {path}` writes the document as it is now to `path` and answers `{rev, state}`: `state` is what the
//!   session knows and the file does not (where it came from, the chain of edits for the passport). The session stays as
//!   it is, also as unsaved as it is. The copy is not read back and compared, as a save is: it is written often, and
//!   nobody waits for it;
//! - `open_backup {path, state}` (session 0) opens such a copy as the session that it was taken from: with its source, its
//!   journal and its number `rev`, unsaved. The steps of undo are not in it.
use std::sync::Arc;

use serde_json::{json, Value};

use crate::edit::EditState;
use crate::ifc_doc::ApiErr;
use crate::sessions::{self, Doc, Facts, Slot};

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

fn path_of(v: &Value) -> Result<&str, ApiErr> {
    v.get("path").and_then(|x| x.as_str()).filter(|p| std::path::Path::new(p).is_absolute()).ok_or_else(|| err("bad_args", "need \"path\" (absolute)"))
}

pub(crate) fn write(slot: &Slot, v: &Value) -> Result<Value, ApiErr> {
    let path = path_of(v)?;
    let (doc, state) = slot.look(|s| {
        let mut state = s.edit.for_backup();
        state["path"] = json!(s.path);
        state["stamp"] = json!([s.stamp.0, s.stamp.1 as u64]);
        state["format"] = json!(s.source_format);
        state["source"] = s.source.as_ref().map(|(sha, n)| json!({"sha256": sha, "bytes": n})).unwrap_or(Value::Null);
        (s.doc.clone(), state)
    });
    let tmp = format!("{path}.partial");
    let written = {
        let _one = sessions::lock(&sessions::WRITING);
        match &doc {
            Doc::Ifc(doc) => doc.write_to(&tmp),
            Doc::Cad(drawing) => {
                let doc = drawing.doc();
                // a DWG may hold objects of other programs that only a DWG can take along
                let lost = |as_dwg: bool| crate::cad_write::left_out(doc, as_dwg).len();
                let as_dwg = slot.source_format == "dwg" && lost(true) <= lost(false);
                crate::save_drawing(&mut doc.clone(), &tmp, as_dwg)
            }
        }
        .and_then(|()| std::fs::rename(&tmp, path).map_err(|e| format!("rename {tmp}: {e}")))
    };
    written.map_err(|m| {
        let _ = std::fs::remove_file(&tmp);
        err("io", m)
    })?;
    Ok(json!({"rev": state["rev"], "state": state}))
}

pub(crate) fn open(v: &Value) -> Result<Value, ApiErr> {
    let state = v.get("state").filter(|x| x.is_object()).ok_or_else(|| err("bad_args", "need \"state\" (as backup gave it)"))?;
    let mut s = crate::read_session(path_of(v)?).map_err(|m| err("model_broken", m))?;
    s.source_format = match state["format"].as_str() {
        Some("ifc") => "ifc",
        Some("dwg") => "dwg",
        _ => "dxf",
    };
    if (s.source_format == "ifc") != matches!(s.doc, Doc::Ifc(_)) {
        return Err(err("model_broken", "the copy is not of the kind that it says"));
    }
    s.path = state["path"].as_str().unwrap_or_default().to_string();
    let stamp = |i: usize| state["stamp"][i].as_u64().unwrap_or(0);
    s.stamp = (stamp(0), u128::from(stamp(1)));
    s.source = state["source"]["sha256"].as_str().map(|sha| (sha.to_string(), state["source"]["bytes"].as_u64().unwrap_or(0)));
    s.edit = EditState::from_backup(state);
    let rev = s.edit.rev;
    let slot = Arc::new(Slot::new(s, Facts { api: true, screen: true, ..Facts::default() }));
    let id = slot.id;
    sessions::with_table(|m| m.insert(id, slot));
    Ok(json!({"session": id, "rev": rev, "unsaved": true}))
}
