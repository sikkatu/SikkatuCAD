// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Phase 6 (supreme spec 9): edits by `{target, action, params}`, `edit_batch`, `undo` / `redo` / `history`,
//! and the rules of `save`.
//!
//! One engine for both kinds of file. An IFC model is edited through `ifc_doc::ifc_edit` and its undo history
//! holds the library's `Inverse` records (small, exact). A drawing keeps the document as it was before each edit, which
//! shares every untouched object with the one after it. Both live in the session, in memory only; a session that has been edited is never dropped from
//! the API cache behind the caller's back.
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use acadrust::document::CadDocument;
use acadrust::entities::EntityType;
use acadrust::tables::Layer;
use acadrust::types::{Color, Handle, Transform, Vector3};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use serde_json::{json, Value};

use crate::dim_new::{follow, Follow};
use crate::drawing::Drawing;
use crate::ifc_doc::ifc_edit::{edit_failed, Findings, Touched};
use crate::ifc_doc::ApiErr;
use crate::sessions::{self, Doc, Session, Slot};

/// Undo steps kept (spec 9.3).
pub const MAX_UNDO: usize = 20;
/// Memory the drawing snapshots may take together (spec 9.3), see [`crate::drawing::own_bytes`].
pub const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// Edits in one `edit_batch`.
pub const MAX_BATCH: usize = 1000;
/// Records of the journal that the passport of an edit carries (spec С4.3). The journal is kept apart from the undo
/// history, so it is not cut at `MAX_UNDO`.
pub const MAX_JOURNAL: usize = 10_000;
/// The largest passport read back when a file is opened (a journal of `MAX_JOURNAL` records is a few megabytes).
const MAX_PASSPORT_BYTES: u64 = 32 << 20;
/// Replies of `edit` and `edit_batch` kept per session for a repeated `request_id` (C18.4).
pub const MAX_REPLAYS: usize = 100;
/// The longest `request_id`.
const MAX_REQUEST_ID: usize = 200;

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
    /// A drawing: the whole document as it was, and about how many bytes it takes besides what it shares with the
    /// document as it is now.
    Cad(Arc<CadDocument>, u64),
}

struct Entry {
    rev_before: u64,
    rev_after: u64,
    action: String,
    target: String,
    /// What the edit was asked to do (one edit: its `params`; a batch: `{"edits": [{action, target, params}]}`).
    params: Value,
    /// When, as UTC text.
    at: String,
    ts: u128,
    /// What the edit did when it ran forwards (GUIDs or handles): an undo reports `created` as deleted and the other way round.
    changed: Vec<String>,
    created: Vec<String>,
    deleted: Vec<String>,
    snap: Snap,
}

/// One line of the journal: an edit that is in force (an undone edit leaves the journal, a redone one comes back).
#[derive(Clone)]
pub struct JRec {
    pub rev: u64,
    pub action: String,
    pub target: String,
    pub params: Value,
    pub at: String,
    /// The elements that an edit of one changed with it (`"all": true` of `resize` and `set_concrete`), the target
    /// included; empty when it is the target alone.
    pub elements: Vec<String>,
}

impl JRec {
    fn json(&self) -> Value {
        let mut out = json!({"rev": self.rev, "action": self.action, "target": self.target, "params": self.params, "at": self.at});
        if !self.elements.is_empty() {
            out["elements"] = json!(self.elements);
        }
        out
    }

    fn from_json(v: &Value) -> JRec {
        let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        JRec { rev: v["rev"].as_u64().unwrap_or(0), action: text("action"), target: text("target"), params: v["params"].clone(), at: text("at"), elements: texts(&v["elements"]) }
    }
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect()
}

/// What earlier sessions left in the passport next to the file this session opened: the chain of edits that led to it.
/// It is read when the file is opened, and only when the passport describes exactly this file (`saved.sha256`).
#[derive(Clone)]
pub struct Prior {
    /// `source` of that passport: what the first edit of the chain started from (null for a drawing made from nothing).
    source: Value,
    /// `saved` of that passport: the file this session started from.
    previous: Value,
    /// Its journal, every record with its `session`.
    journal: Vec<Value>,
    dropped: u64,
    /// The sessions that wrote the chain so far.
    sessions: u64,
}

/// The passport that sits next to `path`, when it describes the bytes just read (`sha`): `Prior` of the new session.
/// Anything else (no passport, another format, a file that changed since, damaged JSON) is a fresh chain.
pub fn read_prior(path: &str, sha: &str) -> Option<Prior> {
    let file = passport_path(path);
    let meta = std::fs::metadata(&file).ok()?;
    if !meta.is_file() || meta.len() > MAX_PASSPORT_BYTES {
        return None;
    }
    let v: Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    if v.get("format")?.as_str()? != "sikkatucad-edit" || v.get("version")?.as_u64()? != 1 {
        return None;
    }
    let previous = v.get("saved")?.clone();
    if previous.get("sha256")?.as_str()? != sha {
        return None;
    }
    let mut journal: Vec<Value> = v.get("journal")?.as_array()?.iter().filter(|r| r.is_object()).cloned().collect();
    for r in &mut journal {
        if r.get("session").and_then(|x| x.as_u64()).is_none() {
            r["session"] = json!(1); // a passport of the first release has no `session`: one session wrote it
        }
    }
    let mut dropped = v.get("journal_dropped").and_then(|x| x.as_u64()).unwrap_or(0);
    if journal.len() > MAX_JOURNAL {
        let over = journal.len() - MAX_JOURNAL;
        journal.drain(..over);
        dropped += over as u64;
    }
    let sessions = v.get("sessions").and_then(|x| x.as_u64()).unwrap_or(1).max(1);
    Some(Prior { source: v.get("source").cloned().unwrap_or(Value::Null), previous, journal, dropped, sessions })
}

/// Revision counter and history of one session.
pub struct EditState {
    /// The number of the state the document is in. Every applied edit or batch gives the next number that this session
    /// has not used yet; undo and redo go back and forth between the numbers of their states. So a number never stands
    /// for two states, and a program that compares `rev` sees every change.
    pub rev: u64,
    /// The largest number given so far.
    last_rev: u64,
    /// The revision that was last written to a file (`Some(0)`: the file as opened); `None` when that state was
    /// undone and then replaced by a new edit.
    saved_rev: Option<u64>,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    /// The findings of the model as it is, kept so the next edit only validates once (IFC).
    baseline: Option<Findings>,
    /// The undo and redo steps of an IFC model (what `undo` and `redo` above describe, entry by entry).
    ifc: ifc::History,
    /// The edits in force, in order (the passport's `journal`), and the undone ones that a `redo` brings back.
    pub journal: Vec<JRec>,
    journal_undone: Vec<JRec>,
    /// Records that fell off the front of a journal longer than `MAX_JOURNAL`.
    pub journal_dropped: usize,
    /// The chain of edits behind the file this session opened (the passport next to it), if there is one.
    pub prior: Option<Prior>,
    /// The last replies by `request_id` (C18.4): the id, the request it answered (without the session), the reply.
    replays: std::collections::VecDeque<(String, String, Value)>,
    /// C12.6: the file lies in a folder that SIKKATU published (`folder.json` with `"source": "sikkatu"`; read once),
    /// and whether the notice about new elements was given in this session.
    sikkatu_folder: Option<bool>,
    sikkatu_noted: bool,
}

impl Default for EditState {
    fn default() -> Self {
        EditState {
            rev: 0,
            last_rev: 0,
            saved_rev: Some(0),
            undo: Vec::new(),
            redo: Vec::new(),
            baseline: None,
            ifc: ifc::History::new(MAX_UNDO),
            journal: Vec::new(),
            journal_undone: Vec::new(),
            journal_dropped: 0,
            prior: None,
            replays: std::collections::VecDeque::new(),
            sikkatu_folder: None,
            sikkatu_noted: false,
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

    /// What a copy of the document has to say besides itself (`backup.rs`): the number of the state, the chain of edits.
    pub(crate) fn for_backup(&self) -> Value {
        json!({
            "rev": self.rev,
            "journal": self.journal.iter().map(JRec::json).collect::<Vec<_>>(),
            "journal_dropped": self.journal_dropped,
            "prior": self.prior.as_ref().map(|p| json!({
                "source": p.source, "previous": p.previous, "journal": p.journal, "dropped": p.dropped, "sessions": p.sessions,
            })),
        })
    }

    /// The other way round. No file holds this state, and there is nothing to undo.
    pub(crate) fn from_backup(v: &Value) -> EditState {
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let number = |v: &Value| v.as_u64().unwrap_or(0);
        let rev = number(&v["rev"]);
        let p = &v["prior"];
        EditState {
            rev,
            last_rev: rev,
            saved_rev: None,
            journal: list(&v["journal"]).iter().map(JRec::from_json).collect(),
            journal_dropped: number(&v["journal_dropped"]) as usize,
            prior: p.is_object().then(|| Prior {
                source: p["source"].clone(),
                previous: p["previous"].clone(),
                journal: list(&p["journal"]),
                dropped: number(&p["dropped"]),
                sessions: number(&p["sessions"]),
            }),
            ..EditState::default()
        }
    }

    /// For a session of its own that something is tried on: the same number and the same chain of edits, no history.
    pub(crate) fn apart(&self) -> EditState {
        EditState {
            rev: self.rev,
            last_rev: self.last_rev,
            saved_rev: self.saved_rev,
            baseline: self.baseline.clone(),
            sikkatu_folder: self.sikkatu_folder,
            sikkatu_noted: self.sikkatu_noted,
            ..EditState::default()
        }
    }
}

/// Runs an edit so that a panic inside it is an error like any other, and not a document that is left half changed: the
/// caller puts back what there was before, as after a refusal.
pub(crate) fn guarded<R>(f: impl FnOnce() -> Result<R, ApiErr>) -> Result<R, ApiErr> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|panic| {
        let what = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned());
        Err(err("internal", format!("the program failed inside this edit and took it back: {}", what.unwrap_or_default())))
    })
}

/// A test has an edit fail like this in the middle: a panic that is known beforehand is a mistake to be mended.
#[cfg(test)]
pub(crate) mod broken {
    use std::cell::Cell;
    thread_local!(static ON: Cell<bool> = const { Cell::new(false) });

    pub(crate) fn during<R>(f: impl FnOnce() -> R) -> R {
        ON.set(true);
        let out = f();
        ON.set(false);
        out
    }

    /// Called where an edit has written and is not done yet.
    pub(crate) fn here() {
        assert!(!ON.get(), "broken on purpose");
    }
}

/// `2026-12-07T12:34:56Z` for a time in milliseconds since 1970 (civil date from the day count, no time zones).
pub fn iso_utc(ms: u128) -> String {
    let secs = (ms / 1000) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub fn now_iso() -> String {
    iso_utc(now_ms())
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// `edit`, `edit_batch`, `undo`, `redo`.
pub(crate) fn run(slot: &Slot, op: &str, v: &Value) -> Result<Value, ApiErr> {
    // a dry run takes the document as it is and changes nothing: nobody has to wait for it
    if matches!(op, "edit" | "edit_batch") && v.get("dry_run").and_then(|x| x.as_bool()) == Some(true) {
        let mut apart = slot.look(Session::apart);
        return run_in(&mut apart, op, v);
    }
    slot.change(|s| run_in(s, op, v))
}

/// The same in a session that the caller holds.
pub(crate) fn run_in(s: &mut Session, op: &str, v: &Value) -> Result<Value, ApiErr> {
    match op {
        "edit" => edit(s, v, false),
        "edit_batch" => edit(s, v, true),
        "undo" => step(s, true),
        "redo" => step(s, false),
        _ => Err(bad(format!("unknown op: {op}"))),
    }
}

pub(crate) fn history(s: &Session) -> Value {
    let list = |v: &Vec<Entry>| -> Vec<Value> {
        v.iter()
            .map(|e| json!({"rev": e.rev_after, "action": e.action, "target": e.target, "params": e.params, "at": e.at, "ts": e.ts}))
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
    let flag = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
    let (dry, allow_empty) = (flag("dry_run"), flag("allow_empty"));
    let check_mep = wants_check(v, "mep_check");
    let check_model = wants_check(v, "model_check");
    // the bars in what the edit changed, only when they are asked for by name: it takes a second on a whole house
    let check_rebar = v.get("check").is_some_and(|c| !c.is_boolean()) && wants_check(v, "rebar_check");
    // C18.4: the same request_id in the same session answers what it answered, and does not edit again
    let replay_key = match v.get("request_id") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) if !id.is_empty() && id.len() <= MAX_REQUEST_ID => {
            let mut req = v.clone();
            if let Some(o) = req.as_object_mut() {
                for k in ["session", "file", "path", "request_id"] {
                    o.remove(k);
                }
            }
            Some((id.clone(), req.to_string()))
        }
        Some(_) => {
            return Err(crate::refusal::Refusal::bad(
                "bad_request_id",
                format!("\"request_id\" is a text of 1..{MAX_REQUEST_ID} characters"),
            )
            .param("request_id")
            .into())
        }
    };
    if let (Some((id, req)), false) = (&replay_key, dry) {
        if let Some((_, was, reply)) = s.edit.replays.iter().find(|r| &r.0 == id) {
            if was != req {
                return Err(crate::refusal::Refusal::bad(
                    "request_id_reused",
                    format!("request_id {id} was used for another request in this session"),
                )
                .param("request_id")
                .into());
            }
            let mut reply = reply.clone();
            reply["replayed"] = json!(true);
            return Ok(reply);
        }
    }
    if dry {
        return dry_run(s, &edits, batch, atomic, validate, allow_empty, check_mep, check_model, check_rebar);
    }
    let bars_before = check_rebar.then(|| s.doc.clone());
    let mep_before = if check_mep { mep_now(s) } else { None };
    let model_before = if check_model { model_now(s) } else { None };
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
    let file = s.stamp.0;
    let (snap, touched, validate_json, warning_level, results, applied) = match &mut s.doc {
        Doc::Ifc(doc) => {
            let done = Arc::make_mut(doc).edit_batch(
                &edits, batch, atomic, validate, allow_empty, &mut s.edit.baseline, &mut s.edit.ifc,
            )?;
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
            let was = doc.clone();
            match guarded(|| cad_batch(doc, &edits, batch, atomic)) {
                Ok((touched, results, applied)) if applied > 0 => {
                    let bytes = crate::drawing::own_bytes(was.doc(), doc.doc(), file);
                    (Snap::Cad(was.version(), bytes), touched, None, None, results, applied)
                }
                other => {
                    *doc = was; // as it was, with the scene that was built of it
                    let (touched, results, applied) = other?;
                    (Snap::Cad(doc.version(), 0), touched, None, None, results, applied)
                }
            }
        }
    };
    if applied == 0 {
        // a non-atomic batch in which nothing applied: no new revision, no history entry
        return Ok(json!({
            "changed": [], "created": [], "deleted": [], "rev": s.edit.rev, "applied": 0, "results": results,
        }));
    }
    // not `rev + 1`: after an undo that number belongs to the state that was undone
    s.edit.last_rev += 1;
    s.edit.rev = s.edit.last_rev;
    if s.edit.saved_rev.is_some_and(|r| r > rev_before) {
        s.edit.saved_rev = None; // the saved state belonged to the branch that this edit discards
    }
    s.edit.redo.clear();
    // the journal: every edit that applied, all with the revision of this step
    let at = now_iso();
    let mut recs: Vec<JRec> = Vec::new();
    for (i, e) in edits.iter().enumerate() {
        if !results.get(i).and_then(|r| r.get("ok")).and_then(|x| x.as_bool()).unwrap_or(true) {
            continue;
        }
        let mut target = e.get("target").and_then(|x| x.as_str()).unwrap_or("").to_string();
        if target.is_empty() {
            // an edit that makes something names it by what it made
            let made = results.get(i).and_then(|r| r.get("created")).and_then(|c| c.as_array()).and_then(|a| a.first()).and_then(|x| x.as_str());
            target = made.map(str::to_string).or_else(|| if edits.len() == 1 { touched.created.first().cloned() } else { None }).unwrap_or_default();
        }
        recs.push(JRec {
            rev: s.edit.rev,
            action: e.get("action").and_then(|x| x.as_str()).unwrap_or("?").to_string(),
            target,
            params: e.get("params").cloned().unwrap_or_else(|| json!({})),
            at: at.clone(),
            elements: Some(texts(if batch { &results[i]["elements"] } else { touched.info.get("elements").unwrap_or(&Value::Null) })).filter(|x| x.len() > 1).unwrap_or_default(),
        });
    }
    let step_params = if recs.len() == 1 && edits.len() == 1 {
        recs[0].params.clone()
    } else {
        json!({"edits": recs.iter().map(|r| json!({"action": r.action, "target": r.target, "params": r.params})).collect::<Vec<_>>()})
    };
    s.edit.journal.extend(recs);
    s.edit.journal_undone.clear();
    if s.edit.journal.len() > MAX_JOURNAL {
        let over = s.edit.journal.len() - MAX_JOURNAL;
        s.edit.journal.drain(..over);
        s.edit.journal_dropped += over;
    }
    s.edit.undo.push(Entry {
        rev_before,
        rev_after: s.edit.rev,
        action: label.0,
        target: label.1,
        params: step_params,
        at,
        ts: now_ms(),
        changed: touched.changed.clone(),
        created: touched.created.clone(),
        deleted: touched.deleted.clone(),
        snap,
    });
    trim(s);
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
    if check_mep {
        out["checks"] = json!({"mep_check": mep_after(s, mep_before.as_ref())});
    }
    if check_model {
        // C16: the findings of model_check that the edit brought
        let now = model_now(s);
        if !out["checks"].is_object() {
            out["checks"] = json!({});
        }
        out["checks"]["model_check"] = match now {
            Some(now) => diff_findings(&now, model_before.as_ref()),
            None => json!({"skipped": "model_check is for IFC models"}),
        };
    }
    if let Some(was) = bars_before {
        put_rebar(&mut out, &was, &s.doc, &touched);
    }
    if sikkatu_notice(s, &edits, true) {
        out["sikkatu_notice"] = sikkatu_notice_json();
    }
    if let Some((id, req)) = replay_key {
        s.edit.replays.push_back((id, req, out.clone()));
        while s.edit.replays.len() > MAX_REPLAYS {
            s.edit.replays.pop_front();
        }
    }
    Ok(out)
}

/// The edits of a drawing, one after the other on `doc`. A failing edit of an atomic batch (or a single edit) refuses
/// all of them (the caller puts the document back); in a non-atomic batch it is reported and the rest goes on.
fn cad_batch(
    doc: &mut Drawing,
    edits: &[Value],
    batch: bool,
    atomic: bool,
) -> Result<(Touched, Vec<Value>, usize), ApiErr> {
    let mut touched = Touched::default();
    let mut results = Vec::new();
    let mut applied = 0usize;
    for (i, e) in edits.iter().enumerate() {
        match cad_step(doc, e) {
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
                    return Err(if batch { edit_failed(i, &cause) } else { cause });
                }
                results.push(json!({
                    "ok": false, "action": e["action"], "target": e["target"],
                    "error": crate::refusal::error_json(&cause.0, &cause.1),
                }));
            }
        }
    }
    Ok((touched, results, applied))
}

/// One edit of a drawing: by a tool that looks at the objects round it (`modify.rs`), of many objects at once (`targets`), or
/// of one.
fn cad_step(doc: &mut Drawing, e: &Value) -> Result<Touched, ApiErr> {
    let action = e.get("action").and_then(|x| x.as_str()).unwrap_or_default();
    if crate::modify::ACTIONS.contains(&action) {
        let plan = crate::modify::plan(doc.doc(), &doc.seen().index, e)?;
        return plan.carry_out(doc.change());
    }
    if e.get("targets").is_some() {
        return crate::group::edit(doc.change(), action, e);
    }
    cad_edit(doc.change(), e)
}

/// C12.6: the first edit of a session that makes a new element in a model from SIKKATU (its folder has a
/// `folder.json` with `"source": "sikkatu"`) says that the element will not go back into the SIKKATU project. The edit
/// is not refused. `mark` = this edit counts as the one that said it (a dry run says it and does not count).
fn sikkatu_notice(s: &mut Session, edits: &[Value], mark: bool) -> bool {
    if s.edit.sikkatu_noted || !matches!(s.doc, Doc::Ifc(_)) {
        return false;
    }
    let makes = edits.iter().any(|e| {
        e.get("action").and_then(|x| x.as_str()).is_some_and(|a| a.starts_with("add_") || a == "clone" || a == "split_run")
    });
    if !makes {
        return false;
    }
    let path = s.path.clone();
    let from_sikkatu = *s.edit.sikkatu_folder.get_or_insert_with(|| sikkatu_folder(&path).is_some());
    if from_sikkatu && mark {
        s.edit.sikkatu_noted = true;
    }
    from_sikkatu
}

/// `folder.json` of the folder that `path` lies in, when SIKKATU published it.
fn sikkatu_folder(path: &str) -> Option<Value> {
    let dir = std::path::Path::new(path).parent().filter(|_| !path.is_empty())?;
    let bytes = std::fs::read(dir.join("folder.json")).ok().filter(|b| b.len() < 1 << 20)?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    v.get("source").and_then(|x| x.as_str()).is_some_and(|x| x.eq_ignore_ascii_case("sikkatu")).then_some(v)
}

/// What becomes of the edits of a house that goes back to SIKKATU: it does again what `repeats` of its `folder.json`
/// names, a list of actions, and only lists the rest. Without the field it does the moving of a wall again.
fn sikkatu_fate(chain: &Chain, doc: &Doc) -> Option<Value> {
    let folder = sikkatu_folder(&chain.path)?;
    let Doc::Ifc(doc) = doc else { return None };
    let named = folder.get("repeats").and_then(|x| x.as_array()).map(|a| texts(&json!(a)));
    let earlier = chain.prior.iter().flat_map(|p| p.journal.iter().map(JRec::from_json));
    let (mut edits, mut again) = (Vec::new(), 0usize);
    for r in earlier.chain(chain.journal.iter().cloned()) {
        let repeated = match &named {
            // a round section is no size that SIKKATU has
            Some(list) => list.contains(&r.action) && !(r.action == "resize" && doc.is_round(&r.target)),
            None => r.action == "move" && doc.is_wall(&r.target),
        };
        again += usize::from(repeated);
        edits.push(json!({"action": r.action, "target": r.target, "name": doc.name_of_guid(&r.target), "elements": r.elements.len().max(1), "repeated": repeated}));
    }
    if edits.is_empty() {
        return None;
    }
    let listed = edits.len() - again;
    let cut = edits.len() > MANY_EDITS;
    edits.truncate(MANY_EDITS);
    Some(json!({"repeats": named.unwrap_or_else(|| vec!["move".into()]), "repeated": again, "listed": listed, "edits": edits, "truncated": cut}))
}

/// Edits named in one reply of a save.
const MANY_EDITS: usize = 200;

/// The edits after which nobody has reckoned the strength of an element again.
const UNRECKONED: &[&str] = &["resize", "set_concrete", "add_opening", "move", "rotate", "add_slab", "add_column", "add_beam", "clone", "slide", "resize_opening", "lay_rebar", "freeze_rebar"];

impl EditState {
    /// The hash of the file that the first of all edits started from, when the passport tells it.
    pub fn first_sha256(&self) -> Option<String> {
        self.prior.as_ref()?.source["sha256"].as_str().map(str::to_ascii_lowercase)
    }

    /// Whether an element was given another size, place, opening or concrete since the house was reckoned.
    /// Every element of which that is true: the target of such an edit and what came with it.
    pub fn all_unreckoned(&self) -> std::collections::HashSet<String> {
        let earlier = self.prior.iter().flat_map(|p| p.journal.iter().map(JRec::from_json));
        let of = earlier.chain(self.journal.iter().cloned()).filter(|r| UNRECKONED.contains(&r.action.as_str()));
        of.flat_map(|r| std::iter::once(r.target).chain(r.elements)).collect()
    }

    pub fn unreckoned(&self, guid: &str) -> bool {
        let earlier = self.prior.iter().flat_map(|p| p.journal.iter().map(JRec::from_json));
        earlier.chain(self.journal.iter().cloned()).any(|r| UNRECKONED.contains(&r.action.as_str()) && (r.target == guid || r.elements.iter().any(|e| e == guid)))
    }
}

fn sikkatu_notice_json() -> Value {
    json!({
        "reason": "sikkatu_roundtrip",
        "msg": "a new element does not go back into the SIKKATU project: SIKKATU reads it as added or unmapped",
    })
}

/// `check` of an edit names `name`: `true` (every check), the name, or a list holding it.
fn wants_check(v: &Value, name: &str) -> bool {
    match v.get("check") {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(x)) => x == name,
        Some(Value::Array(a)) => a.iter().any(|x| x.as_str() == Some(name)),
        _ => false,
    }
}

fn mep_now(s: &Session) -> Option<Value> {
    match &s.doc {
        Doc::Ifc(doc) => doc.mep_check_now(),
        Doc::Cad(_) => None,
    }
}

/// `mep_check` after an edit: the counts of the model as it is now and the findings that were not there before.
fn mep_after(s: &Session, before: Option<&Value>) -> Value {
    match mep_now(s) {
        Some(now) => diff_mep(&now, before),
        None => json!({"skipped": "mep_check is for IFC models"}),
    }
}

/// C18.2: the edit is made and checked as usual and its reply built, on a session apart ([`Session::apart`]): this one
/// keeps its document, its history, its journal, `rev` and the passport.
fn dry_run(
    s: &Session,
    edits: &[Value],
    batch: bool,
    atomic: bool,
    validate: bool,
    allow_empty: bool,
    check_mep: bool,
    check_model: bool,
    check_rebar: bool,
) -> Result<Value, ApiErr> {
    let bars_before = check_rebar.then(|| s.doc.clone());
    let s = &mut s.apart();
    let mep_before = if check_mep { mep_now(s) } else { None };
    let model_before = if check_model { model_now(s) } else { None };
    let mut model_after: Option<Option<Value>> = None;
    let (touched, results, applied, validate_json, warning_level, checks) = match &mut s.doc {
        Doc::Ifc(doc) => {
            let doc = Arc::make_mut(doc);
            let done = doc.edit_batch(edits, batch, atomic, validate, allow_empty, &mut s.edit.baseline, &mut s.edit.ifc)?;
            let checks = check_mep.then(|| doc.mep_check_now());
            if check_model {
                model_after = Some(doc.model_check_now());
            }
            let applied = if done.pushed { done.applied } else { 0 };
            (done.touched, done.results, applied, done.validate, done.warning_level, checks)
        }
        Doc::Cad(doc) => {
            let (touched, results, applied) = guarded(|| cad_batch(doc, edits, batch, atomic))?;
            (touched, results, applied, None, None, None)
        }
    };
    let mut out = json!({
        "dry_run": true,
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
    if let Some(after) = checks {
        // the findings of the model as the edit would leave it, against the model as it is
        out["checks"] = json!({"mep_check": diff_mep(&after.unwrap_or(Value::Null), mep_before.as_ref())});
    } else if check_mep && matches!(s.doc, Doc::Cad(_)) {
        out["checks"] = json!({"mep_check": {"skipped": "mep_check is for IFC models"}});
    }
    if check_model {
        if !out["checks"].is_object() {
            out["checks"] = json!({});
        }
        out["checks"]["model_check"] = match model_after {
            Some(Some(now)) => diff_findings(&now, model_before.as_ref()),
            _ => json!({"skipped": "model_check is for IFC models"}),
        };
    }
    if let Some(was) = bars_before {
        put_rebar(&mut out, &was, &s.doc, &touched);
    }
    if sikkatu_notice(s, edits, false) {
        out["sikkatu_notice"] = sikkatu_notice_json();
    }
    Ok(out)
}

/// The counts of `now` and its findings that `before` does not have (a gap that only changed its width is the same).
fn model_now(s: &Session) -> Option<Value> {
    match &s.doc {
        Doc::Ifc(doc) => doc.model_check_now(),
        Doc::Cad(_) => None,
    }
}

/// `checks.rebar_check` of an edit: what is wrong with the bars of the elements that it changed and was not before.
fn put_rebar(out: &mut Value, was: &Doc, now: &Doc, touched: &Touched) {
    if !out["checks"].is_object() {
        out["checks"] = json!({});
    }
    out["checks"]["rebar_check"] = match (was, now) {
        (Doc::Ifc(was), Doc::Ifc(now)) => {
            let old = was.rebar_check_now(&touched.changed);
            now.rebar_check_now(&touched.changed).map_or(Value::Null, |x| diff_bars(&x, old.as_ref()))
        }
        _ => json!({"skipped": "rebar_check is for IFC models"}),
    };
}

/// The findings of `model_check` that were not there before (one finding = its code and its elements; the numbers
/// of its text may change with the edit).
fn diff_findings(now: &Value, before: Option<&Value>) -> Value {
    let key = |f: &Value| {
        let mut g: Vec<String> = f["guids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        g.sort();
        format!("{}:{}", f["code"].as_str().unwrap_or(""), g.join(","))
    };
    let old: std::collections::HashSet<String> = before
        .and_then(|b| b["findings"].as_array())
        .map(|a| a.iter().map(key).collect())
        .unwrap_or_default();
    let new: Vec<Value> = now["findings"].as_array().map(|a| a.iter().filter(|f| !old.contains(&key(f))).cloned().collect()).unwrap_or_default();
    json!({
        "errors": now["errors"], "warnings": now["warnings"], "info": now["info"], "counts": now["counts"],
        "new_errors": new.iter().filter(|f| f["severity"] == "error").count(),
        "new": new,
    })
}

/// The findings of `rebar_check` that were not there before. Bars that are laid anew are other bars at other places: what was wrong
/// between the same elements in as many places, and no worse, is what was there.
fn diff_bars(now: &Value, before: Option<&Value>) -> Value {
    let kind = |f: &Value| {
        let mut hosts: Vec<&str> = f["hosts"].as_array().into_iter().flatten().filter_map(|h| h["guid"].as_str()).collect();
        hosts.sort_unstable();
        format!("{}:{}:{}", f["code"].as_str().unwrap_or(""), f["of"], hosts.join(","))
    };
    // how many places, and how far the worst of them is from what it should be
    let sums = |v: Option<&Value>| {
        let mut out: std::collections::HashMap<String, (f64, f64)> = std::collections::HashMap::new();
        for f in v.and_then(|b| b["findings"].as_array()).into_iter().flatten() {
            let e = out.entry(kind(f)).or_insert((0.0, 1.0));
            let part = match (f["has"].as_f64(), f["needs"].as_f64()) {
                (Some(a), Some(b)) if a > 0.0 && b > 0.0 => (a / b).min(b / a),
                (Some(_), Some(_)) => 0.0,
                _ => 1.0,
            };
            *e = (e.0 + f["count"].as_f64().unwrap_or(1.0), e.1.min(part));
        }
        out
    };
    let mut out = diff_findings(now, before);
    let (was, is) = (sums(before), sums(Some(now)));
    if let Some(new) = out["new"].as_array_mut() {
        new.retain(|f| {
            let k = kind(f);
            match (was.get(&k), is.get(&k)) {
                (Some(a), Some(b)) => b.0 > a.0 || b.1 < a.1 - 0.01,
                _ => true,
            }
        });
        out["new_errors"] = json!(out["new"].as_array().into_iter().flatten().filter(|f| f["severity"] == "error").count());
    }
    out
}

fn diff_mep(now: &Value, before: Option<&Value>) -> Value {
    if now.is_null() {
        return json!({"skipped": "mep_check failed on the model"});
    }
    let key = |f: &Value| {
        let mut f = f.clone();
        if let Some(o) = f.as_object_mut() {
            o.remove("gap");
        }
        f.to_string()
    };
    let old: std::collections::HashSet<String> = before
        .and_then(|b| b["findings"].as_array())
        .map(|a| a.iter().map(key).collect())
        .unwrap_or_default();
    let new: Vec<Value> = now["findings"].as_array().map(|a| a.iter().filter(|f| !old.contains(&key(f))).cloned().collect()).unwrap_or_default();
    json!({
        "errors": now["errors"], "warnings": now["warnings"], "counts": now["counts"],
        "new_errors": new.iter().filter(|f| f["severity"] == "error").count(),
        "new": new,
    })
}

/// Drop the oldest steps beyond the limits; the last one stays whatever it takes.
fn trim(s: &mut Session) {
    let bytes = |e: &Entry| match e.snap {
        Snap::Cad(_, n) => n,
        Snap::Ifc => 0,
    };
    let EditState { undo, redo, .. } = &mut s.edit;
    let mut all: u64 = undo.iter().chain(redo.iter()).map(bytes).sum();
    let mut drop = undo.len().saturating_sub(MAX_UNDO);
    all -= undo[..drop].iter().map(bytes).sum::<u64>();
    while all > MAX_BYTES && drop + 1 < undo.len() {
        all -= bytes(&undo[drop]);
        drop += 1;
    }
    undo.drain(..drop);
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
        params,
        at,
        ts,
        changed,
        created,
        deleted,
        snap,
    } = entry;
    let new_snap = match (&mut s.doc, snap) {
        (Doc::Ifc(doc), Snap::Ifc) => {
            if let Err(e) = Arc::make_mut(doc).step_history(&mut s.edit.ifc, undo) {
                // nothing was applied: the entry goes back where it came from
                let back = Entry {
                    rev_before,
                    rev_after,
                    action,
                    target,
                    params,
                    at,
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
        (Doc::Cad(doc), Snap::Cad(saved, bytes)) => Snap::Cad(doc.replace(saved), bytes),
        (_, _) => {
            // cannot happen: a session never changes its kind of document
            return Err(err("internal", "the history does not match the document"));
        }
    };
    s.edit.baseline = None;
    let (rev_now, back) = if undo { (rev_before, true) } else { (rev_after, false) };
    s.edit.rev = rev_now;
    let report = if undo {
        (changed.clone(), deleted.clone(), created.clone())
    } else {
        (changed.clone(), created.clone(), deleted.clone())
    };
    // the journal follows the step: an undone edit leaves it, a redone one comes back
    {
        let EditState { journal, journal_undone, .. } = &mut s.edit;
        let (from, to) = if undo { (journal, journal_undone) } else { (journal_undone, journal) };
        let (moving, staying): (Vec<JRec>, Vec<JRec>) = std::mem::take(from).into_iter().partition(|r| r.rev == rev_after);
        *from = staying;
        to.extend(moving);
    }
    let moved = Entry {
        rev_before,
        rev_after,
        action: action.clone(),
        target,
        params,
        at,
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
    // circles made of straight pieces become circles (line_circles.rs)
    "make_circles",
    // С25: a part of the house sketch (sketch.rs)
    "sketch_add",
    // the name of a room of it, and a storey made from another one (sketch_edit.rs)
    "sketch_name",
    "sketch_copy_storey",
    // the units of the drawing ($INSUNITS), as `sketch` suggests them (`suggest_insunits`)
    "set_units",
    // the tools that change objects by one another (modify.rs)
    "trim",
    "extend",
    "fillet",
    "chamfer",
    "offset",
    "join",
    "stretch",
    // one word for another in all texts (words.rs)
    "replace_text",
];

/// Actions that name no entity: they create one, or work on the layer table, or name many entities themselves.
const NO_TARGET: &[&str] = &["add", "add_layer", "set_layer_props", "delete_layer", "make_block", "make_circles", "sketch_add", "sketch_copy_storey", "set_units", "replace_text"];

/// The largest `$INSUNITS` code of DXF (24: US survey miles).
const MAX_INSUNITS: i64 = 24;

/// `set_units {insunits}`: the drawing's `$INSUNITS` becomes `insunits`; the numbers of the entities stay, what they
/// mean changes (a sketch drawn in metres in a drawing of millimetres becomes a sketch in metres). The same units again
/// are refused: an edit that changes nothing would only be an empty step of the history.
fn set_units(doc: &mut CadDocument, p: &Value) -> Result<serde_json::Map<String, Value>, ApiErr> {
    let code = p
        .get("insunits")
        .and_then(|x| x.as_i64())
        .ok_or_else(|| bad("set_units needs \"insunits\" (the $INSUNITS code: 4 mm, 5 cm, 6 m, 1 inch, 2 foot, 0 unitless ...)"))?;
    if !(0..=MAX_INSUNITS).contains(&code) {
        return Err(bad(format!("\"insunits\" is a $INSUNITS code, 0..{MAX_INSUNITS}, not {code}")));
    }
    let old = doc.header.insertion_units;
    if i64::from(old) == code {
        return Err(bad(format!("the drawing is already in these units ($INSUNITS {old})")));
    }
    doc.header.insertion_units = code as i16;
    let mut info = serde_json::Map::new();
    info.insert("old".into(), json!(old));
    info.insert("new".into(), json!(code));
    Ok(info)
}

pub(crate) fn cad_edit(doc: &mut CadDocument, e: &Value) -> Result<Touched, ApiErr> {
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
            "make_circles" => {
                let (made, gone, info) = crate::line_circles::make(doc, &p)?;
                t.info = info;
                if let Some(h) = made.first() {
                    t.info.insert("h".into(), json!(h));
                }
                t.created = made;
                t.deleted = gone;
            }
            "sketch_add" => {
                let (made, gone, info) = crate::sketch::op_add(doc, &p)?;
                t.info = info;
                if let Some(h) = made.first() {
                    t.info.insert("h".into(), json!(h));
                }
                t.created = made;
                t.deleted = gone;
            }
            "sketch_copy_storey" => t = crate::sketch_edit::op_copy_storey(doc, &p)?,
            "add_layer" => t.info = crate::draw_ops::add_layer(doc, &p)?,
            "set_layer_props" => t.info = crate::draw_ops::set_layer_props(doc, &p)?,
            "set_units" => t.info = set_units(doc, &p)?,
            "replace_text" => t = crate::words::replace(doc, &p)?,
            _ => t.info = crate::draw_ops::delete_layer(doc, &p)?,
        }
        #[cfg(test)]
        broken::here();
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
    if p.get("with_parts").and_then(|x| x.as_bool()) == Some(true) {
        return crate::sketch_edit::with_parts(doc, &key, action, &p);
    }
    let dimension = matches!(doc.get_entity(handle), Some(EntityType::Dimension(_)));
    // how the finished drawing of a dimension goes after its points
    let mut after = None;
    match action {
        "sketch_name" => return crate::sketch_edit::op_name(doc, &key, &p),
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
            after = Some(Follow::With(Transform::from_translation(d)));
        }
        "rotate" => {
            let deg = f(&p, "deg")?.ok_or_else(|| bad("rotate needs \"deg\" (counter-clockwise)"))?;
            let ent = doc.get_entity_mut(handle).expect("checked above").as_entity_mut();
            let centre = about(&p, ent.bounding_box())?;
            let tr = Transform::from_translation(Vector3::new(-centre.x, -centre.y, 0.0))
                .then(&Transform::from_rotation(Vector3::new(0.0, 0.0, 1.0), deg.to_radians()))
                .then(&Transform::from_translation(Vector3::new(centre.x, centre.y, 0.0)));
            ent.apply_transform(&tr);
            after = Some(Follow::With(tr));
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
            after = Some(Follow::Anew);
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
            crate::sketch_edit::renamed(doc, handle);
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
                let mut app = acadrust::tables::AppId::new("SKT");
                app.handle = doc.allocate_handle(); // 1.3.5 (А1)
                doc.app_ids
                    .add(app)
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
            if dimension {
                let d = Vector3::new(f(&p, "dx")?.unwrap_or(0.0), f(&p, "dy")?.unwrap_or(0.0), f(&p, "dz")?.unwrap_or(0.0));
                for (k, h) in made.iter().enumerate() {
                    follow(doc, parse_handle(h)?, &Follow::With(Transform::from_translation(d * (k + 1) as f64)));
                }
            }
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
            after = Some(Follow::Anew);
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
    if let (true, Some(how)) = (dimension, after) {
        let whose = t.created.first().map_or(Ok(handle), |h| parse_handle(h))?;
        follow(doc, whose, &how);
    }
    #[cfg(test)]
    broken::here();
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

/// The types of which the written file has fewer objects than the drawing, with the numbers; empty when it has them all.
/// `left_out` objects are known to stay behind (the warnings name them).
fn fewer(doc: &CadDocument, back: &CadDocument, left_out: usize) -> String {
    // what lies in the blocks, and the model and the sheets are blocks too
    fn all(d: &CadDocument) -> impl Iterator<Item = &EntityType> {
        d.block_records.iter().flat_map(|b| &b.entity_handles).filter_map(|h| d.get_entity(*h))
    }
    if all(back).count() + left_out >= all(doc).count() {
        return String::new();
    }
    let by_type = |d: &CadDocument| {
        let mut n: BTreeMap<String, usize> = BTreeMap::new();
        all(d).for_each(|e| *n.entry(e.as_entity().entity_type().to_string()).or_default() += 1);
        n
    };
    let after = by_type(back);
    let short = |(t, n): (String, usize)| {
        let m = after.get(&t).copied().unwrap_or(0);
        (m < n).then(|| format!("{t} {n}->{m}"))
    };
    by_type(doc).into_iter().filter_map(short).collect::<Vec<_>>().join(", ")
}

/// What the file will not have: objects of other programs that its format cannot hold.
fn unwritable(doc: &CadDocument, as_dwg: bool) -> Vec<Value> {
    crate::cad_write::left_out(doc, as_dwg)
        .iter()
        .map(|(h, name)| json!({"handle": format!("{:X}", h.value()), "type": name, "msg": "not written"}))
        .collect()
}

pub(crate) fn same_file(a: &str, b: &str) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// The document written to `target` in the format that `op` names (`save`: its own, `source_format`), through
/// `<target>.partial`.
fn write_doc(doc: &Doc, op: &str, source_format: &str, target: &str, allow_loss: bool) -> Result<Value, ApiErr> {
    let tmp = format!("{target}.partial");
    let _one = sessions::lock(&sessions::WRITING);
    match doc {
        Doc::Ifc(doc) => {
            if op != "save" {
                return Err(err(
                    "not_supported_for_format",
                    "save_as_dxf / save_as_dwg are for drawings; an IFC model is written with op save",
                ));
            }
            doc.save_checked(target, &tmp)
        }
        Doc::Cad(drawing) => {
            let as_dwg = match op {
                "save_as_dwg" => true,
                "save_as_dxf" => false,
                _ => source_format == "dwg",
            };
            // what the writer needs changed (a base point of a block at zero, a handle for every record) is for the file
            save_cad(&mut drawing.doc().clone(), target, &tmp, as_dwg, allow_loss)
        }
    }
}

/// A translated copy (`texts` of a save, `[{id, text}]` with the ids of `extract_texts`): the words go into the file and
/// not into the document of the session, which keeps its own, with its history, its `rev` and what is unsaved. `s` is
/// a session apart: the words go in there.
fn save_translated(mut s: Session, op: &str, texts: &[Value], target: &str, allow_loss: bool) -> Result<Value, ApiErr> {
    let put = match &mut s.doc {
        Doc::Cad(drawing) => {
            let by_id = crate::texts_by_id(texts);
            let (applied, same) = crate::put_texts(drawing.change(), &by_id);
            json!({"applied": applied, "unchanged": same, "unknown": by_id.len() - applied - same, "failed": []})
        }
        Doc::Ifc(_) => {
            let mut put = crate::ifc_doc::ifc_text::apply_texts_in(&mut s, &json!({"texts": texts}))?;
            if let Some(o) = put.as_object_mut() {
                o.remove("steps"); // of the history, which is not touched
                o.remove("rev");
            }
            put
        }
    };
    let mut reply = write_doc(&s.doc, op, s.source_format, target, allow_loss)?;
    reply["texts"] = put;
    Ok(reply)
}

/// `save`, `save_as_dxf`, `save_as_dwg` (spec 9.4): never over the source file unless `overwrite:true`, written
/// to `<name>.partial` and renamed when it checks out. With `texts` the file is a translated copy ([`save_translated`]).
///
/// What is written is the document as it is when the save begins. Edits go on meanwhile; they are not in the file, and
/// the session says so (`unsaved`).
pub(crate) fn save(slot: &Slot, op: &str, v: &Value, allow_path: bool, has_session: bool) -> Result<Value, ApiErr> {
    let overwrite = v.get("overwrite").and_then(|x| x.as_bool()).unwrap_or(false);
    let allow_loss = v.get("allow_loss").and_then(|x| x.as_bool()).unwrap_or(false);
    let source_path = slot.facts().path;
    // "file" names the output only when the request names the session by `session`; otherwise it is the input.
    let explicit = v.get("path").is_some() || (has_session && v.get("file").is_some());
    let target = if explicit {
        crate::api_global::resolve_path(v, allow_path)?
    } else if overwrite {
        source_path.clone()
    } else {
        return Err(bad(
            "save needs a target: \"path\" (or \"file\" together with \"session\"), or \"overwrite\": true to write over the source file",
        ));
    };
    if v.get("path").is_none() {
        // a name in a folder of the API directory: the folder may not exist yet
        if let Some(parent) = std::path::Path::new(&target).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let over_source = same_file(&target, &source_path);
    if over_source && !overwrite {
        return Err(bad(
            "that is the source file: pass \"overwrite\": true to replace it, or save to another name",
        ));
    }
    let passport = v.get("passport").and_then(|x| x.as_bool()).unwrap_or(false);
    if let Some(texts) = v.get("texts").filter(|x| !x.is_null()) {
        let texts = texts.as_array().ok_or_else(|| bad("\"texts\" is a list: [ {\"id\", \"text\"}, ... ]"))?;
        if over_source || passport {
            return Err(bad("\"texts\" make a translated copy: name another file than the source, and no passport"));
        }
        let mut reply = save_translated(slot.look(Session::apart), op, texts, &target, allow_loss)?;
        reply["overwrote_source"] = json!(false);
        reply["copy"] = json!(true);
        reply["unsaved"] = json!(slot.facts().unsaved);
        return Ok(reply);
    }
    let (doc, rev, chain) = slot.look(|s| (s.doc.clone(), s.edit.rev, Chain::of(s)));
    let mut reply = write_doc(&doc, op, slot.source_format, &target, allow_loss)?;
    reply["overwrote_source"] = json!(over_source);
    // 1.3.5 (А4): a copy elsewhere leaves the source file without the edits, so the session stays unsaved; a save
    // over the source, or of a session that has no source file (new_dxf, new_ifc), saves it.
    let copy = !source_path.is_empty() && !over_source;
    if copy {
        reply["copy"] = json!(true);
    }
    let unsaved = slot.change(|s| {
        if over_source {
            s.stamp = crate::file_stamp(&target);
        }
        if !copy {
            s.edit.saved_rev = Some(rev);
        }
        s.edit.unsaved()
    });
    reply["unsaved"] = json!(unsaved);
    if let Some(fate) = sikkatu_fate(&chain, &doc) {
        reply["sikkatu"] = fate;
    }
    // a sheet that SIKKATU drew: its next release draws it anew, and what was done to it stays in this file alone
    if let Doc::Cad(d) = &doc {
        use crate::sheet::{check::Stand, memory};
        if sikkatu_folder(&chain.path).is_some() && memory::recall(d.doc()).is_none() && Stand::of(d.doc(), None).is_some() {
            reply["sikkatu_sheet"] = json!(true);
        }
    }
    if passport {
        let (passport, file) = write_passport(&chain, &target, v)?;
        reply["passport"] = passport;
        reply["passport_file"] = json!(file);
    }
    Ok(reply)
}

/// Where the passport of a saved file goes: the same name with the extension `json` (`model.edited.ifc` ->
/// `model.edited.json`).
pub fn passport_path(saved: &str) -> String {
    let p = std::path::Path::new(saved);
    p.with_extension("json").to_string_lossy().into_owned()
}

fn base_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// What a passport says of a session, taken together with the document that is written.
struct Chain {
    path: String,
    source: Option<(String, u64)>,
    prior: Option<Prior>,
    journal: Vec<JRec>,
    dropped: usize,
}

impl Chain {
    fn of(s: &Session) -> Chain {
        Chain {
            path: s.path.clone(),
            source: s.source.clone(),
            prior: s.edit.prior.clone(),
            journal: s.edit.journal.clone(),
            dropped: s.edit.journal_dropped,
        }
    }
}

/// The passport of an edit (С4.3): what the edit started from, what was saved, who did it, and the edits in force.
/// It is written next to the saved file, to a temporary file first and then renamed.
///
/// When the file this session opened had a passport of its own that describes it (`Prior`), the chain goes on: `source`
/// stays what the first edit started from, `previous` is the file this session started from, `journal` is the earlier
/// records and then this session's, every record with the `session` that made it, and `sessions` counts them.
fn passport_of(s: &Chain, saved: &str, app: Value) -> Result<Value, ApiErr> {
    let sha = crate::sha256::hex_of_file(saved).map_err(|e| err("io", format!("read back {saved}: {e}")))?;
    let bytes = std::fs::metadata(saved).map(|m| m.len()).unwrap_or(0);
    let (source, previous, sessions, mut journal, mut dropped) = match &s.prior {
        Some(p) => (p.source.clone(), Some(p.previous.clone()), p.sessions + 1, p.journal.clone(), p.dropped),
        None => {
            let own = match &s.source {
                Some((hash, n)) => json!({"name": base_name(&s.path), "sha256": hash, "bytes": n}),
                None => Value::Null,
            };
            (own, None, 1, Vec::new(), 0)
        }
    };
    journal.extend(s.journal.iter().map(|r| {
        let mut j = r.json();
        j["session"] = json!(sessions);
        j
    }));
    dropped += s.dropped as u64;
    if journal.len() > MAX_JOURNAL {
        let over = journal.len() - MAX_JOURNAL;
        journal.drain(..over);
        dropped += over as u64;
    }
    let mut out = json!({
        "format": "sikkatucad-edit",
        "version": 1,
        "source": source,
        "saved": {"name": base_name(saved), "sha256": sha, "bytes": bytes, "at": now_iso()},
        "app": app,
        "sessions": sessions,
        "journal": journal,
    });
    if let Some(prev) = previous {
        out["previous"] = prev;
    }
    if dropped > 0 {
        out["journal_dropped"] = json!(dropped);
    }
    // C19: the notes resolved in this session
    let closed = crate::notes::closed_for(&s.path);
    if !closed.is_empty() {
        out["notes_closed"] = json!(closed);
    }
    Ok(out)
}

fn write_passport(s: &Chain, saved: &str, v: &Value) -> Result<(Value, String), ApiErr> {
    let version = v.get("app_version").and_then(|x| x.as_str()).unwrap_or(env!("CARGO_PKG_VERSION"));
    let mut app = json!({"name": "SikkatuCAD", "version": version});
    if let Some(build) = crate::exchange::build() {
        app["build"] = json!(build);
    }
    let passport = passport_of(s, saved, app)?;
    let target = passport_path(saved);
    let tmp = format!("{target}.partial");
    let text = serde_json::to_string_pretty(&passport).map_err(|e| err("internal", e.to_string()))?;
    std::fs::write(&tmp, text.as_bytes()).map_err(|e| err("io", format!("the file was saved, the passport was not: {tmp}: {e}")))?;
    std::fs::rename(&tmp, &target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        err("io", format!("the file was saved, the passport was not: {target}: {e}"))
    })?;
    Ok((passport, target))
}

fn save_cad(doc: &mut CadDocument, target: &str, tmp: &str, as_dwg: bool, allow_loss: bool) -> Result<Value, ApiErr> {
    let before = acis_counts(doc);
    let warnings = unwritable(doc, as_dwg);
    let newer = as_dwg && crate::cad_write::dwg_version(doc.version) != doc.version;
    let note = if newer { "a drawing of R12 or older is written as a DWG of AutoCAD 2000" } else { "" };
    let _ = std::fs::remove_file(tmp);
    crate::save_drawing(doc, tmp, as_dwg).map_err(|e| {
        let _ = std::fs::remove_file(tmp);
        err("io", e)
    })?;
    let mut verified = Value::Null;
    if as_dwg || before != (0, 0, 0) {
        // Nothing may be lost in silence: the file is read back. A DWG must have as many objects as the drawing, and
        // either format its solid bodies.
        let bytes = std::fs::read(tmp).map_err(|e| err("io", format!("read back {tmp}: {e}")))?;
        let back = crate::read_cad_bytes(bytes, as_dwg).map_err(|e| {
            let _ = std::fs::remove_file(tmp);
            err("lossy_save", format!("the written file does not read back: {e}"))
        })?;
        let after = acis_counts(&back);
        if before != (0, 0, 0) {
            verified = json!({
                "solid3d": {"before": before.0, "after": after.0},
                "region": {"before": before.1, "after": after.1},
                "body": {"before": before.2, "after": after.2},
            });
        }
        let gone = if as_dwg { fewer(doc, &back, warnings.len()) } else { String::new() };
        if !gone.is_empty() && !allow_loss {
            let _ = std::fs::remove_file(tmp);
            return Err(err(
                "lossy_save",
                format!("the file would lose objects ({gone}); nothing was written. Pass \"allow_loss\": true to write it anyway"),
            ));
        }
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
        "note": note,
        "warnings": warnings,
        "acis_check": verified,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_laid_again_bring_no_findings_that_were_there() {
        let f = |code: &str, bar: &str, count: u32, has: f64| json!({"code": code, "severity": "error", "guids": [bar], "hosts": [{"guid": "S"}, {"guid": "B"}], "of": ["upper", "upper"], "count": count, "has": has, "needs": 14.0});
        let was = json!({"findings": [f("joint", "a", 46, 6.0), f("joint", "b", 46, 6.0)]});
        let new = |now: Value| diff_bars(&json!({"findings": now}), Some(&was))["new"].as_array().unwrap().len();
        // other bars, one group more, as many places in all
        assert_eq!(new(json!([f("joint", "c", 40, 6.0), f("joint", "d", 40, 6.1), f("joint", "e", 12, 7.0)])), 0);
        // more places, a worse one, another code
        assert_eq!(new(json!([f("joint", "c", 93, 6.0)])), 1);
        assert_eq!(new(json!([f("joint", "c", 92, 2.0)])), 1);
        assert_eq!(new(json!([f("lap", "c", 1, 6.0)])), 1);
        // the same bars as before are never new
        assert_eq!(new(json!([f("joint", "a", 200, 6.0)])), 0);
    }
}
