// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Phase 5 (supreme spec, section 8): the one entry the three transports share (cadtool CLI, the Intent API and
//! the loopback HTTP server). The whole functionality is the `op` catalogue behind `cb_call`; this module adds
//! what a transport without an app screen needs:
//!  - files by NAME: `{"file":"FZK-Haus.ifc"}` is a file of the API directory (`cb_api_set_dir`), and a request
//!    that names a file but no session opens it by itself and remembers it (at most [`MAX_API_SESSIONS`] sessions;
//!    the least recently used of the auto-opened ones is dropped, a changed file is opened afresh);
//!  - session management ops: `open`, `close`, `close_all`, `sessions`, `health`. The drawing or the model on the app's
//!    own screen is a session too (`Session::screen`): requests work in it, but none of them closes it;
//!  - one table from error code to HTTP status, so that every transport answers alike.
//!
//! No JNI and no sockets here: it is plain Rust and testable on the host.
use std::ffi::CString;
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::beside::{Beside, Held};
use crate::view::ApiErr;
use crate::drawing::Drawing;
use crate::sessions::{self, lock, tick, with_table, Doc, Facts, Session, Slot, Table};
use crate::{cstr_to_string, file_stamp, read_session, ByteBuf};

/// Version of the request/reply contract (docs/API.md). `health` reports it.
pub const API_LEVEL: u32 = 1;
/// Sessions the API keeps at once (a phone has little memory; an IFC model can take hundreds of MB).
pub const MAX_API_SESSIONS: usize = 4;
/// C18.5: a reply to an outside transport (HTTP, Intent) larger than this is cut into pages unless the request says
/// `max_reply_bytes` (0 = no limit). Measured `scene`: FZK-Haus 39 KB, Duplex MEP 392 KB, Clinic HVAC 1.6 MB (as
/// cadtool prints them): a small house comes whole, a large model in pages.
pub const DEFAULT_MAX_REPLY_BYTES: u64 = 256 * 1024;

static API_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

/// Set the directory that `"file"` names refer to (created when missing).
pub fn set_dir(path: &str) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| format!("cannot create {path}: {e}"))?;
    *lock(&API_DIR) = Some(PathBuf::from(path));
    Ok(())
}

fn dir() -> Option<PathBuf> {
    lock(&API_DIR).clone()
}

/// The one error-code -> HTTP status table (spec 8.4 codes, plus the two the transports add).
pub fn status_of(code: &str) -> u16 {
    match code {
        "bad_args" => 400,
        "unauthorized" => 401,
        "disabled" | "forbidden" => 403,
        "no_session" | "not_found" => 404,
        "not_supported_for_format" | "model_broken" | "edit_failed" | "lossy_save" => 422,
        _ => 500, // io, internal, save_mismatch, anything unknown
    }
}

/// One part of a name of the API directory: a file name or a folder name (1-100 characters `A-Z a-z 0-9 . _ -`,
/// starting with a letter or a digit).
pub fn is_safe_part(n: &str) -> bool {
    let mut chars = n.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    n.len() <= 100 && chars.all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// A file name of the API directory: `NAME` or `FOLDER/NAME` (one level). The same rule the Kotlin router applies.
pub fn is_safe_name(n: &str) -> bool {
    let parts: Vec<&str> = n.split('/').collect();
    (1..=2).contains(&parts.len()) && parts.iter().all(|p| is_safe_part(p))
}

/// `"file"` (a name in the API directory) or `"path"` (absolute; only when the transport allows it).
pub(crate) fn resolve_path(v: &Value, allow_path: bool) -> Result<String, ApiErr> {
    if let Some(p) = v.get("path") {
        let p = p.as_str().ok_or_else(|| err("bad_args", "\"path\" must be a string"))?;
        if !allow_path {
            return Err(err(
                "bad_args",
                "\"path\" is not accepted by this transport: upload the file (PUT /files/NAME) and use \"file\"",
            ));
        }
        if !std::path::Path::new(p).is_absolute() {
            return Err(err("bad_args", "\"path\" must be absolute"));
        }
        return Ok(p.to_string());
    }
    let name = v
        .get("file")
        .and_then(|x| x.as_str())
        .ok_or_else(|| err("bad_args", "need \"file\" (a name in the API directory)"))?;
    if !is_safe_name(name) {
        return Err(err(
            "bad_args",
            "\"file\" is NAME or FOLDER/NAME: each part 1-100 characters A-Z a-z 0-9 . _ - starting with a letter or digit",
        ));
    }
    let d = dir().ok_or_else(|| err("io", "the API directory is not set (cb_api_set_dir)"))?;
    Ok(d.join(name).to_string_lossy().into_owned())
}

fn resolve_input(v: &Value, allow_path: bool) -> Result<String, ApiErr> {
    let p = resolve_path(v, allow_path)?;
    if !std::path::Path::new(&p).is_file() {
        let shown = v.get("file").and_then(|x| x.as_str()).unwrap_or(&p);
        return Err(err("not_found", format!("no such file: {shown}")));
    }
    Ok(p)
}

fn open_error(msg: String) -> ApiErr {
    if msg.starts_with("read:") {
        err("io", msg)
    } else if msg.contains("not supported") {
        err("not_supported_for_format", msg)
    } else {
        err("model_broken", msg)
    }
}

/// Whether a session takes one of the [`MAX_API_SESSIONS`] places: what a request opened, not what the person has open.
fn takes_place(f: &Facts) -> bool {
    f.api && !f.screen
}

fn facts_in(m: &Table) -> Vec<(u64, Facts)> {
    m.iter().map(|(id, s)| (*id, s.facts())).collect()
}

fn api_session_count() -> usize {
    with_table(|m| facts_in(m).iter().filter(|(_, f)| takes_place(f)).count())
}

/// Takes out of the table what was opened by naming it, the least recently used first, until no more than `most` places are
/// taken. A session that a request is working in just now stays, or the edit that this request makes would be lost. The
/// caller frees the documents when it has let go of the table.
fn trim(m: &mut Table, most: usize) -> Vec<Arc<Slot>> {
    let mut api: Vec<(u64, Facts)> = facts_in(m).into_iter().filter(|(_, f)| takes_place(f)).collect();
    let over = api.len().saturating_sub(most);
    // whoever works in a session holds a pointer to it besides the one of the table
    api.retain(|(id, f)| f.auto && m.get(id).is_some_and(|s| Arc::strong_count(s) == 1));
    api.sort_by_key(|(_, f)| f.used);
    api.iter().take(over).filter_map(|(id, _)| m.remove(id)).collect()
}

/// Free a slot for one more session. When requests work in all of them there is one session more for a while: until one of
/// the requests is done ([`leave`]).
fn make_room(m: &mut Table) -> Result<Vec<Arc<Slot>>, ApiErr> {
    let taken = facts_in(m).into_iter().filter(|(_, f)| takes_place(f)).map(|(_, f)| f.auto).collect::<Vec<bool>>();
    if taken.len() >= MAX_API_SESSIONS && !taken.contains(&true) {
        return Err(err(
            "bad_args",
            format!("{MAX_API_SESSIONS} sessions are open and all were opened by \"open\": close one (op close) first"),
        ));
    }
    Ok(trim(m, MAX_API_SESSIONS - 1))
}

/// The request that worked in `slot` is done.
fn leave(slot: Arc<Slot>) {
    drop(slot);
    let _gone = with_table(|m| trim(m, MAX_API_SESSIONS));
}

/// The session that read `path` as it is now (`stamp`), in the table the caller holds: the one on the app's screen before
/// any other, then the oldest. A session of an earlier version of the file is dropped first, unless the person has it on
/// the screen or it holds edits that no file has: that one stays open under its number, and the file is read afresh
/// beside it. The one found is marked used (and kept for good when `auto` is false).
fn find_named(m: &mut Table, path: &str, stamp: (u64, u128), auto: bool) -> Option<Arc<Slot>> {
    m.retain(|_, s| {
        let f = s.facts();
        !(f.api && f.path == path && f.stamp != stamp) || f.screen || f.unsaved
    });
    let hit = facts_in(m).into_iter().filter(|(_, f)| f.api && f.path == path && f.stamp == stamp).map(|(i, f)| (!f.screen, i)).min()?.1;
    let slot = Arc::clone(m.get(&hit)?);
    slot.note(|f| {
        f.used = tick();
        if !auto {
            f.auto = false; // an explicit open promotes it: never dropped behind the caller's back
        }
    });
    Some(slot)
}

/// Open (or find) the session of the file a request names. Returns the session and whether it was open already. Two
/// requests at once get the same one, and it is theirs until they are done with it: no other request takes its place
/// meanwhile (С23).
fn open_named(v: &Value, allow_path: bool, auto: bool) -> Result<(Arc<Slot>, bool), ApiErr> {
    let path = resolve_input(v, allow_path)?;
    let stamp = file_stamp(&path);
    if let Some(slot) = with_table(|m| find_named(m, &path, stamp, auto)) {
        return Ok((slot, true));
    }
    let fresh = read_session(&path).map_err(open_error)?;
    let slot = Arc::new(Slot::new(fresh, Facts { api: true, auto, ..Facts::default() }));
    let (slot, reused, _gone) = with_table(|m| {
        // another request may have opened the same file while this one read it: that session is the one
        if let Some(there) = find_named(m, &path, stamp, auto) {
            return Ok::<_, ApiErr>((there, true, Vec::new()));
        }
        let gone = make_room(m)?;
        m.insert(slot.id, Arc::clone(&slot));
        Ok((slot, false, gone))
    })?;
    Ok((slot, reused))
}

fn parse_session(v: &Value) -> Result<Option<u64>, ApiErr> {
    match v.get("session") {
        None | Some(Value::Null) => Ok(None),
        Some(s) => s
            .as_u64()
            .or_else(|| s.as_str().and_then(|x| x.trim().parse().ok()))
            .map(Some)
            .ok_or_else(|| err("bad_args", "\"session\" must be the number that open returned")),
    }
}

/// The session a request addresses: by `session`, or opened from `file` / `path`.
fn resolve_session(v: &Value, allow_path: bool) -> Result<Arc<Slot>, ApiErr> {
    if let Some(id) = parse_session(v)? {
        return sessions::find(id)
            .filter(|s| s.facts().api)
            .ok_or_else(|| err("no_session", format!("unknown session {id}: open the file again (op open)")));
    }
    if v.get("file").is_some() || v.get("path").is_some() {
        return open_named(v, allow_path, true).map(|x| x.0);
    }
    Err(err("no_session", "name a \"session\" (from op open) or a \"file\" of the API directory"))
}

fn session_json(s: &Slot) -> Value {
    let f = s.facts();
    let name = std::path::Path::new(&f.path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    json!({
        "session": s.id, "format": s.source_format, "file": name, "auto": f.auto, "screen": f.screen,
        "rev": f.rev, "unsaved": f.unsaved,
    })
}

/// A document from nothing and its session: `{"op":"new_dxf","units":"mm"}`, `{"op":"new_ifc","name":"House",
/// "units":"m","storeys":[...]}`, `{"op":"new_dxf","pdf":{"path":"plan.pdf","page":1,"scale":100}}` (the lines and the
/// letters of a page of a PDF, see `pdf_read.rs`). It is saved with a `save*` that names a target. `screen`: see [`new_for_screen`].
fn new_document(op: &str, v: &Value, screen: bool, allow_path: bool) -> Result<Value, ApiErr> {
    let (doc, mut out) = if op == "new_ifc" {
        let (doc, out) = crate::ifc_doc::ifc_new::op_new_ifc(v)?;
        (Doc::Ifc(Arc::new(doc)), out)
    } else if let Some(pdf) = v.get("pdf").filter(|x| !x.is_null()) {
        let (doc, told) = crate::pdf_read::op_drawing(pdf_bytes(pdf, allow_path)?, pdf)?;
        (Doc::Cad(Drawing::new(doc)), json!({"format": "dxf", "pdf": told}))
    } else {
        (Doc::Cad(Drawing::new(crate::draw_ops::new_document(v)?)), json!({"format": "dxf"}))
    };
    let slot = Arc::new(Slot::new(Session::unsaved(doc), Facts { api: true, screen, ..Facts::default() }));
    let id = slot.id;
    let _gone = with_table(|m| {
        let gone = if screen { Vec::new() } else { make_room(m)? };
        m.insert(id, slot);
        Ok::<_, ApiErr>(gone)
    })?;
    out["session"] = json!(id);
    out["rev"] = json!(0);
    out["unsaved"] = json!(true);
    Ok(out)
}

/// A PDF that a request names with `path` or `file`.
fn pdf_bytes(v: &Value, allow_path: bool) -> Result<Vec<u8>, ApiErr> {
    std::fs::read(resolve_input(v, allow_path)?).map_err(|e| err("io", format!("read: {e}")))
}

/// `new_dxf` and `new_ifc` that the app itself asks for (`cb_call` without a session): the document is the person's from
/// its first moment, so it needs no free place of the API. Four files that agents had left open refused "New drawing".
/// `open_backup`: see `backup.rs`.
pub(crate) fn new_for_screen(request: &str) -> Result<Value, ApiErr> {
    let v: Value = serde_json::from_str(request).map_err(|e| err("bad_args", e.to_string()))?;
    match v.get("op").and_then(|x| x.as_str()) {
        Some(op @ ("new_dxf" | "new_ifc")) => new_document(op, &v, true, true),
        Some("pdf_pages") => crate::pdf_read::op_pages(pdf_bytes(&v, true)?),
        Some("sheets_pdf") => sheets_pdf(&v, true),
        Some("sheet_links") => sheet_links(&v, true),
        Some("sheet_at") => sheet_at(&v, true),
        Some("open_backup") => crate::backup::open(&v),
        Some(op @ ("notes" | "add_note" | "edit_note" | "resolve_note" | "delete_note" | "note_file" | "notes_copy")) if v.get("beside").is_some() => notes_of_file(op, &v),
        _ => Err(err("no_session", "unknown session 0")),
    }
}

/// The notes of a file that no session has open. The app of the camera is a large one, and Android may take this app away
/// while a photograph is made: the screen with the half-written note comes back, the drawing under it has not been read again.
/// `beside`: the file, `unit`: millimetres to a unit of a drawing.
fn notes_of_file(op: &str, v: &Value) -> Result<Value, ApiErr> {
    let beside = v["beside"].as_str().filter(|p| std::path::Path::new(p).is_absolute()).ok_or_else(|| err("bad_args", "\"beside\" must be an absolute path"))?;
    let _one = lock(&sessions::NOTES);
    let desk = crate::notes::Desk {
        path: beside,
        beside,
        unit: v.get("unit").and_then(Value::as_f64),
        shoot: &|_| None,
        fetch: &|name| std::fs::read(name).map_err(|e| err("io", format!("read: {e}"))),
        target: &|v| resolve_path(v, true),
    };
    crate::notes::op(&desk, op, v)
}

/// `close` and `close_all`: a request closes what requests opened. What is on the app's screen is closed there, and a
/// token that only reads does not throw away the edits of another program.
fn may_close(f: &Facts, read_only: bool) -> bool {
    takes_place(f) && !(read_only && f.unsaved)
}

// ---------------------------------------------------------------- running one op

/// One op against one open session (what `cb_call` and the global entry both run). `allow_path` tells whether
/// an absolute `path` is accepted by the save ops (JNI and cadtool: yes; HTTP and Intent: no). `own`: the app asks about
/// a session of its own screen (`cb_call`).
///
/// Only what changes the session holds it. Everything else, and a save too, works on the document as it is when the op
/// begins (`sessions.rs`).
pub(crate) fn run_op(slot: &Slot, request: &str, allow_path: bool, own: bool) -> Result<Value, ApiErr> {
    let mut v: Value = serde_json::from_str(request).map_err(|e| err("bad_args", e.to_string()))?;
    let is_ifc = slot.source_format == "ifc";
    // C18.6: lengths of an IFC model may be given as text with a unit ("1800 мм"); the ops read metres
    let normalized;
    let request: &str = if is_ifc && crate::lengths::normalize(&mut v)? {
        normalized = v.to_string();
        &normalized
    } else {
        request
    };
    let op = v
        .get("op")
        .and_then(|x| x.as_str())
        .ok_or_else(|| err("bad_args", "missing \"op\" field"))?;
    slot.note(|f| f.used = tick());
    let edit = |op: &str, v: &Value| crate::edit::run(slot, op, v);
    if matches!(op, "save" | "save_as_dxf" | "save_as_dwg") {
        return crate::edit::save(slot, op, &v, allow_path, v.get("session").is_some());
    }
    if op == "save_as_pdf" {
        return save_as_pdf(slot, &v, allow_path);
    }
    // C18.8: a large build payload comes as a file of the API directory (uploaded like any file)
    if op == "edit" && v.get("action").and_then(|x| x.as_str()) == Some("build") {
        if let Some(f) = v.get("params").and_then(|p| p.get("payload_file")).and_then(|x| x.as_str()).map(str::to_string) {
            let path = resolve_input(&json!({"file": f}), allow_path)?;
            let text = std::fs::read_to_string(&path).map_err(|e| err("io", format!("{f}: {e}")))?;
            let payload: Value = serde_json::from_str(&text).map_err(|e| err("bad_args", format!("{f} is not JSON: {e}")))?;
            let mut v = v.clone();
            v["params"]["payload"] = payload;
            if let Some(o) = v["params"].as_object_mut() {
                o.remove("payload_file");
            }
            return edit(op, &v);
        }
    }
    if matches!(op, "edit" | "edit_batch" | "undo" | "redo") {
        return edit(op, &v);
    }
    if op == "apply_texts" && is_ifc {
        return crate::ifc_doc::ifc_text::apply_texts(slot, &v);
    }
    if matches!(op, "add" | "pick_at" | "snap_at") && is_ifc {
        return Err(err(
            "not_supported_for_format",
            format!("op {op} is for drawings: an IFC model is picked in the 3D view and gets elements through edit (add_*)"),
        ));
    }
    match op {
        "backup" if own => return crate::backup::write(slot, &v),
        // The app reads a drawing or a model from a copy that it throws away: the notes belong beside the file itself.
        "notes_at" if own => {
            let path = resolve_path(&v, allow_path)?;
            slot.note(|f| f.notes_at = Some(path));
            return Ok(json!({"done": op}));
        }
        "history" => return Ok(slot.look(crate::edit::history)),
        // Phase 6A. `add` is `edit` with the action `add`: {"op":"add","type":"LINE","layer":"0","params":{geom}}
        "add" => {
            let req = json!({
                "op": "edit", "action": "add",
                "params": {
                    "type": v.get("type"), "layer": v.get("layer"), "aci": v.get("aci"), "rgb": v.get("rgb"),
                    "geom": v.get("params").or_else(|| v.get("geom")),
                },
            });
            let mut out = edit("edit", &req)?;
            if let Some(h) = out.get("h").cloned() {
                out["ok"] = json!(true);
                out["h"] = h;
            }
            return Ok(out);
        }
        // Stage C27: `take_over_walls` is `edit` with the action of that name: {"op":"take_over_walls","targets":[...]}
        "take_over_walls" => {
            if !is_ifc {
                return Err(err("not_supported_for_format", "take_over_walls is for IFC models"));
            }
            let mut params = json!({});
            if let Some(t) = v.get("targets").or_else(|| v.get("params").and_then(|p| p.get("targets"))) {
                params["targets"] = t.clone();
            }
            let req = json!({"op": "edit", "action": "take_over_walls", "params": params});
            return edit("edit", &req);
        }
        // Numbers of a measurement (С7): arithmetic on the points. The app asks through the session of the open file
        // (`cb_call`), the global entry answers the same without one.
        "measure_points" => return crate::snap::measure_points(&v),
        "sheets_pdf" => return sheets_pdf(&v, allow_path),
        "sheet_links" => return sheet_links(&v, allow_path),
        "sheet_at" => return sheet_at(&v, allow_path),
        "palette" => return crate::ifc_doc::ifc_palette::op_palette(&v),
        "run_directions" => return crate::ifc_doc::ifc_mep::op_run_directions(&v),
        "classes" => return crate::ifc_doc::ifc_palette::op_classes(&v),
        "guide" => return Ok(guide()),
        // The cheap question an app asks every second: has the document changed under me?
        "status" => {
            let f = slot.facts();
            return Ok(json!({
                "session": slot.id,
                "format": slot.source_format,
                "rev": f.rev,
                "unsaved": f.unsaved,
                "can_undo": f.can_undo,
                "can_redo": f.can_redo,
                // С4.5: what the session read, and whether the file under it is another one now
                "disk_changed": Slot::disk_changed(&f),
                "source_sha256": f.source_sha256,
            }));
        }
        // Make a session of the app's screen visible to the agent (`sessions`, `session` in requests).
        "share" => {
            let rev = slot.note(|f| {
                f.api = true;
                f.auto = false;
                f.screen |= own;
                f.rev
            });
            return Ok(json!({"session": slot.id, "shared": true, "rev": rev}));
        }
        _ => {}
    }
    let (doc, rev) = slot.doc();
    let facts = slot.facts();
    if op == "compare" {
        let before = older(&v, &facts, allow_path, own)?;
        return match (&doc, &before) {
            (Doc::Ifc(new), Doc::Ifc(old)) => crate::ifc_doc::ifc_compare::compare(new, old, &v),
            (Doc::Cad(new), Doc::Cad(old)) => crate::compare::compare(new, old, &v),
            _ => Err(err("not_supported_for_format", "a drawing is compared with a drawing, a model with a model")),
        };
    }
    // the lengths that bars are sold in and the classes of the steel, where the calculation beside the model says them
    let of_bars = matches!(op, "rebar_schedule" | "rebar_check" | "model_check") && matches!(doc, Doc::Ifc(_));
    let op_name = op.to_string();
    let (v, stock_said) = if of_bars { with_chosen(slot, &facts, &v) } else { (v.clone(), false) };
    let op = op_name.as_str();
    let filled = of_bars.then(|| v.to_string());
    let request = filled.as_deref().unwrap_or(request);
    let tell = |mut out: Value| {
        if stock_said && !out["stock"].is_null() { out["stock_from"] = json!("results"); }
        if op != "model_check" { if let Some(w) = crate::beside::bars_left_out(facts.home()) { out["without"] = w; } }
        out
    };
    // the schedule of the reinforcement against that of an older version
    if op == "rebar_schedule" && v.get("with").is_some_and(|w| !w.is_null()) {
        let before = older(&v, &facts, allow_path, own)?;
        return match (&doc, &before) {
            (Doc::Ifc(new), Doc::Ifc(old)) => new.op_rebar_schedule(&v, Some(old)).map(tell),
            _ => Err(err("not_supported_for_format", "a model is compared with a model")),
        };
    }
    // C19: notes beside the model (BCF 2.1)
    if matches!(op, "notes" | "add_note" | "edit_note" | "resolve_note" | "delete_note" | "note_file" | "notes_copy") {
        let _one = lock(&sessions::NOTES);
        return on_desk(&doc, &facts, allow_path, |desk| crate::notes::op(desk, op, &v));
    }
    if matches!(op, "site" | "site_answer" | "site_report") {
        return op_site(slot, &facts, &doc, op, &v, allow_path);
    }
    let mut out = match &doc {
        Doc::Cad(drawing) => match op {
            // Where a touch lands (С7): over the scene that is kept, so a touch is a scan and not a rebuild.
            "pick_at" => {
                let mut reply = crate::draw_ops::pick_in(drawing.doc(), &drawing.seen().index, &v)?;
                if crate::line_circles::may_be_in(&reply) {
                    crate::line_circles::tell(drawing.rings(), &mut reply);
                }
                return Ok(reply);
            }
            "line_circles" => return crate::line_circles::list(drawing.doc(), drawing.rings(), &v),
            "snap_at" => return crate::snap::snap_at(&drawing.seen().index, &v),
            "select" => return crate::group::select(drawing.doc(), &drawing.seen().index, &v),
            "find_walls" => return crate::find_walls::op(drawing.doc(), &drawing.seen().index.scene, &v),
            "find_text" => return crate::words::find(drawing.doc(), &drawing.seen().index, &v),
            "preview" => return crate::modify::preview(drawing.doc(), &drawing.seen().index, &v),
            "plot" => return crate::plot::plot(drawing.doc(), &drawing.seen().index, &v),
            // the app's own screen: with `keep` it is given only what has changed since the scene it has
            "scene" if own && v.get("keep").and_then(|x| x.as_bool()) == Some(true) => {
                return Ok(drawing.scene_since(&slot.shown, v.get("since").and_then(|x| x.as_u64()), rev));
            }
            _ => crate::api::dispatch(request, slot.id, drawing.doc()),
        },
        // runs against what is built, in this model or between this one and a second
        Doc::Ifc(doc) if op == "clash" => match v.get("with").filter(|w| !w.is_null()).map(|_| older(&v, &facts, allow_path, own)).transpose()? {
            None => crate::ifc_doc::ifc_clash::clash(doc, None, &v),
            Some(Doc::Ifc(other)) => crate::ifc_doc::ifc_clash::clash(doc, Some(&other), &v),
            Some(Doc::Cad(_)) => Err(err("not_supported_for_format", "\"with\" is a second model (IFC), not a drawing")),
        },
        Doc::Ifc(doc) if op == "loads" => op_loads(slot, &facts, doc, &v, allow_path).map(|x| x.0),
        Doc::Ifc(doc) if op == "sheet_set" => op_sheet_set(slot, &facts, doc, &v, allow_path),
        Doc::Ifc(doc) if op == "results" => op_results(slot, &facts, doc, &v, allow_path).map(|x| x.0),
        Doc::Ifc(doc) if over_the_house(&v).is_some() => view_over(slot, &facts, doc, &v).map(|o| o.reply()),
        // a file of requirements that lies beside the model, named as any other file
        Doc::Ifc(doc) if op == "ids_check" && v.get("text").is_none() && v.get("ids").is_some() => {
            let named = match &v["ids"] {
                Value::String(name) => json!({"file": name}),
                other => other.clone(),
            };
            let path = resolve_input(&named, allow_path)?;
            let bytes = std::fs::read(&path).map_err(|e| err("io", format!("read: {e}")))?;
            doc.ids_check(&v, Some(&bytes))
        }
        Doc::Ifc(doc) => doc.dispatch(request, slot.id),
    }?;
    if matches!(op, "rebar_schedule" | "rebar_check") && of_bars {
        out = tell(out);
    }
    if op == "clash" {
        crate::notes::mark(facts.beside(), &mut out);
    }
    // C19: findings as notes
    if matches!(op, "model_check" | "mep_check" | "clash" | "ids_check" | "rebar_check") && v.get("as_notes").and_then(|x| x.as_bool()) == Some(true) {
        let _one = lock(&sessions::NOTES);
        out["notes_added"] = json!(crate::notes::from_findings(facts.beside(), &out, op)?);
    }
    // an element with another size or concrete than the house was reckoned with
    if op == "quick_report" && out["class"].as_str().is_some_and(|c| CARRY.contains(&c)) {
        if let (Doc::Ifc(doc), Some(g)) = (&doc, out["guid"].as_str()) {
            if doc.unreckoned(&slot.look(|s| s.edit.all_unreckoned())).contains(g) {
                out["strength"] = json!("not_checked");
            }
        }
    }
    if op == "summary" {
        // C18.5: the file under the model, which the document itself does not know
        let name = std::path::Path::new(&facts.path).file_name().map(|n| n.to_string_lossy().into_owned());
        let bytes = std::fs::metadata(&facts.path).ok().map(|m| m.len());
        out["file"] = json!({"name": name, "bytes": bytes, "rev": facts.rev, "unsaved": facts.unsaved});
    }
    Ok(out)
}

/// The notes beside the file of a session, for `f`. Who calls holds [`sessions::NOTES`].
fn on_desk<T>(doc: &Doc, facts: &Facts, allow_path: bool, f: impl FnOnce(&crate::notes::Desk) -> T) -> T {
    let shoot = |req: &Value| -> Option<Vec<u8>> {
        let mut r = req.clone();
        if r["camera"].is_null() {
            if let Some(o) = r.as_object_mut() {
                o.remove("camera");
            }
        }
        match &doc {
            Doc::Ifc(doc) => crate::view::view(&**doc, &r).ok().map(|o| o.png),
            Doc::Cad(d) => crate::api::shot(d.doc(), &r),
        }
    };
    let fetch = |name: &str| -> Result<Vec<u8>, ApiErr> {
        let key = if std::path::Path::new(name).is_absolute() { "path" } else { "file" };
        let path = resolve_input(&json!({key: name}), allow_path)?;
        std::fs::read(&path).map_err(|e| err("io", format!("read: {e}")))
    };
    // "file" names the drawing itself when nothing else does
    let target = |v: &Value| match (v.get("path"), v.get("session")) {
        (None, None) => Err(err("bad_args", "where to: \"path\", or \"file\" together with \"session\"")),
        _ => resolve_path(v, allow_path),
    };
    let unit = match &doc {
        Doc::Cad(d) => Some(1.0 / crate::linetypes::units_per_mm(d.doc().header.insertion_units)),
        Doc::Ifc(_) => None,
    };
    f(&crate::notes::Desk { path: &facts.path, beside: facts.beside(), unit, shoot: &shoot, fetch: &fetch, target: &target })
}

/// `site`, `site_answer`, `site_report`: the bars of the elements step by step, and what is looked at before the concrete comes
/// (`site.rs`), with the answers beside the model and with what its calculation says of mistakes.
fn op_site(slot: &Slot, facts: &Facts, doc: &Doc, op: &str, v: &Value, allow_path: bool) -> Result<Value, ApiErr> {
    use crate::site;
    let Doc::Ifc(model) = doc else { return Err(err("not_supported_for_format", format!("op {op} is available for IFC models, not for drawings"))) };
    let made = model.site_in(site::lang_of(v))?;
    let known = || -> Result<site::Known, ApiErr> {
        let (strength, mistakes, left) = match beside_of(&slot.results, facts, v, allow_path) {
            // the bars are tied without the file as well; what is wrong with one that is there `results` tells
            Err(e) => ((e.0 != "not_found").then_some("unread"), Vec::new(), Vec::new()),
            Ok((_, _, same @ "other")) => (Some(same), Vec::new(), Vec::new()),
            Ok((r, _, same)) => {
                let list = r.watch.iter().map(|m| (true, m.clone()));
                (Some(same), if r.watch.is_empty() { r.forgives.iter().map(|m| (false, m.clone())).collect() } else { list.collect() }, r.mistakes.values().flatten().cloned().collect())
            }
        };
        Ok(site::Known { answers: crate::notes::answers(facts.beside()).or_else(|e| if facts.beside().is_empty() { Ok(Vec::new()) } else { Err(e) })?, strength, mistakes, left, without: crate::beside::bars_left_out(facts.home()) })
    };
    match op {
        "site" => { let _one = lock(&sessions::NOTES); site::reply(&made, v, &known()?) }
        "site_answer" => {
            let _one = lock(&sessions::NOTES);
            let word = |key: &str| v.get(key).and_then(|x| x.as_str());
            let guid = word("guid").ok_or_else(|| err("bad_args", "site_answer needs \"guid\": an element with bars"))?;
            let (_, e) = site::of(&made.elems, guid)?;
            let checks = e.checks(made.lang);
            let c = word("check").and_then(|w| checks.iter().find(|c| c.what == w)).ok_or_else(|| {
                let has: Vec<&str> = checks.iter().map(|c| c.what).collect();
                ApiErr::from(crate::refusal::Refusal::bad("no_such_value", format!("\"check\" is one of {}", has.join(", "))).param("check").details(json!({"checks": has})))
            })?;
            let right = match word("answer") {
                Some("ok") => Some(true),
                Some("wrong") => Some(false),
                Some("none") => None,
                _ => return Err(crate::refusal::Refusal::bad("no_such_value", "\"answer\" is ok, wrong or none").param("answer").into()),
            };
            let before = known()?;
            let old = before.answer(e, c).map(|(a, state)| (a.note.guid.clone(), a.note.text.clone(), state));
            let done = match (right, &old) {
                (None, None) => json!({"done": "nothing"}),
                (None, Some((note, ..))) => on_desk(doc, facts, allow_path, |desk| crate::notes::op(desk, "delete_note", &json!({"guid": note})))?,
                (Some(right), _) => {
                    // what somebody has written stays, unless this answer says something else
                    let said = word("text").map(str::to_string).or_else(|| old.as_ref().and_then(|o| o.1.rsplit_once("\n\n")).map(|t| t.0.to_string()));
                    let mut q = site::written(e, c, right, said.as_deref().unwrap_or(""), made.lang);
                    if let (Some((note, _, site::State::Ok | site::State::Wrong)), None) = (&old, word("text")) {
                        q["guid"] = json!(note);
                        q.as_object_mut().expect("made here").remove("text");
                    } else if let Some((note, ..)) = &old {
                        q["guid"] = json!(note);
                    } else {
                        q["guids"] = json!(e.guids);
                    }
                    for k in ["photos", "voice", "seconds", "author", "comment", "camera"] {
                        if let Some(x) = v.get(k) { q[k] = x.clone(); }
                    }
                    on_desk(doc, facts, allow_path, |desk| crate::notes::op(desk, if old.is_some() { "edit_note" } else { "add_note" }, &q))?
                }
            };
            let mut out = site::reply(&made, &json!({"guid": guid}), &known()?)?;
            out["note"] = done["note"].clone();
            Ok(out)
        }
        _ => {
            let _one = lock(&sessions::NOTES);
            let known = known()?;
            let wanted: Vec<&site::Elem> = match v.get("guids").and_then(|g| g.as_array()) {
                None => made.elems.iter().collect(),
                Some(list) => {
                    let mut out: Vec<usize> = Vec::new();
                    for g in list.iter().filter_map(|g| g.as_str()) {
                        let i = site::of(&made.elems, g)?.0;
                        if !out.contains(&i) { out.push(i); }
                    }
                    out.into_iter().map(|i| &made.elems[i]).collect()
                }
            };
            let flag = |key: &str, usual: bool| v.get(key).and_then(|x| x.as_bool()).unwrap_or(usual);
            let (steps, checks) = (flag("steps", false), flag("checks", true));
            if wanted.is_empty() || !(steps || checks) {
                return Err(crate::refusal::Refusal::bad("nothing_to_print", "there is nothing to print here").into());
            }
            if v.get("path").is_none() && v.get("session").is_none() {
                return Err(err("bad_args", "where to: \"path\", or \"file\" together with \"session\""));
            }
            let target = resolve_path(v, allow_path)?;
            if crate::edit::same_file(&target, &facts.path) || crate::edit::same_file(&target, facts.beside()) {
                return Err(err("bad_args", "that is the model itself: name another file"));
            }
            if v.get("path").is_none() {
                if let Some(parent) = std::path::Path::new(&target).parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
            }
            let word = |key: &str| v.get(key).and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty());
            let stem = std::path::Path::new(facts.beside()).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let now = crate::edit::now_iso();
            let asked = crate::plot::site_report::Asked { lang: made.lang, title: word("title").unwrap_or(&stem), author: word("author").unwrap_or(""), now: &now, path: facts.beside(), steps, checks };
            let look = |e: &site::Elem, i: Option<usize>, size: [u32; 2]| crate::view::view_with(&**model, &site::drawn(e, i, size), site::marked(e, i).as_ref()).ok().map(|o| o.png);
            let (bytes, mut out) = crate::plot::site_report::make(&asked, &wanted, &known, &look);
            let tmp = format!("{target}.partial");
            std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, &target)).map_err(|e| {
                let _ = std::fs::remove_file(&tmp);
                err("io", format!("write {target}: {e}"))
            })?;
            out["path"] = json!(target);
            out["bytes"] = json!(bytes.len());
            Ok(out)
        }
    }
}

/// The classes of elements that SIKKATU reckons the strength of.
const CARRY: &[&str] = &["IfcSlab", "IfcColumn", "IfcBeam", "IfcFooting", "IfcPile", "IfcWall", "IfcWallStandardCase", "IfcMember"];

/// `save_as_pdf`: the drawing on paper, see `plot`. The document and what is unsaved in it stay as they are.
fn save_as_pdf(slot: &Slot, v: &Value, allow_path: bool) -> Result<Value, ApiErr> {
    let Doc::Cad(drawing) = slot.doc().0 else {
        return Err(err("not_supported_for_format", "a PDF is made of a drawing; of a model take its plans and sections (section_bands, wall_sheets)"));
    };
    if v.get("path").is_none() && v.get("session").is_none() {
        return Err(err("bad_args", "where to: \"path\", or \"file\" together with \"session\""));
    }
    let target = resolve_path(v, allow_path)?;
    let facts = slot.facts();
    if crate::edit::same_file(&target, &facts.path) || crate::edit::same_file(&target, facts.beside()) {
        return Err(err("bad_args", "that is the drawing itself: name another file"));
    }
    if v.get("path").is_none() {
        if let Some(parent) = std::path::Path::new(&target).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let (bytes, mut out) = crate::plot::file(drawing.doc(), &drawing.seen().index, v, facts.beside())?;
    let tmp = format!("{target}.partial");
    std::fs::write(&tmp, &bytes).and_then(|()| std::fs::rename(&tmp, &target)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        err("io", format!("write {target}: {e}"))
    })?;
    out["path"] = json!(target);
    out["bytes"] = json!(bytes.len());
    Ok(out)
}

/// A drawing beside a request, a name of the API directory or `{"path"}`.
fn drawing_of(named: &Value, allow_path: bool) -> Result<(String, Drawing), ApiErr> {
    drawing_at(named, allow_path).map(|d| (d.0, d.1))
}

/// The same with its path. The transport that takes paths takes them bare.
fn drawing_at(named: &Value, allow_path: bool) -> Result<(String, Drawing, String), ApiErr> {
    let bare = allow_path && named.as_str().is_some_and(|s| std::path::Path::new(s).is_absolute());
    let named = if bare { json!({"path": named}) } else if named.is_string() { json!({"file": named}) } else { named.clone() };
    let path = resolve_input(&named, allow_path)?;
    let name = std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match read_session(&path).map(|s| s.doc).map_err(open_error)? {
        Doc::Cad(d) => Ok((name, d, path)),
        Doc::Ifc(_) => Err(err("not_supported_for_format", format!("{name} is a model, not a drawing"))),
    }
}

/// The drawings of a list of the request.
fn drawings_of(v: &Value, key: &'static str, allow_path: bool) -> Result<Vec<(String, Drawing, String)>, ApiErr> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => a.iter().map(|x| drawing_at(x, allow_path)).collect(),
        Some(_) => Err(crate::refusal::Refusal::bad("param_bad_value", format!("\"{key}\" is a list of drawings")).param(key).into()),
    }
}

/// The same when the request is about nothing without them.
fn some_drawings(v: &Value, allow_path: bool) -> Result<Vec<(String, Drawing, String)>, ApiErr> {
    let all = drawings_of(v, "drawings", allow_path)?;
    if all.is_empty() {
        return Err(crate::refusal::Refusal::bad("param_missing", "\"drawings\": the sheets, in their order").param("drawings").into());
    }
    Ok(all)
}

/// `sheet_set`: the sheets of a model. With `old` they are those of the time before, brought up to date: what was asked for
/// then is asked again, unless the request says something else.
fn op_sheet_set(slot: &Slot, facts: &Facts, doc: &crate::ifc_doc::IfcDoc, v: &Value, allow_path: bool) -> Result<Value, ApiErr> {
    use crate::sheet::{memory, own::Own};
    let beside = || crate::beside::sheets_of(facts.home());
    if v.get("about").and_then(|x| x.as_bool()) == Some(true) {
        let mut out = doc.sheet_names();
        let of = |p: &std::path::PathBuf| Some(json!({"file": p.file_name()?.to_string_lossy(), "sha": crate::sha256::hex_of_file(&p.to_string_lossy()).ok()?}));
        let there = beside();
        out["beside"] = there.iter().filter_map(of).collect();
        // their title blocks know the house better than the model does
        if let Some((name, d, _)) = there.first().and_then(|p| drawing_at(&json!({"path": p}), true).ok()) {
            if let Ok(r) = crate::sheet::ready::Ready::read(&name, d.doc().clone()) {
                for (key, graph) in [("object", "2"), ("building", "3"), ("stage", "6"), ("organisation", "9")] {
                    if let Some(t) = r.words_of(graph) {
                        out[key] = json!(t);
                    }
                }
            }
        }
        return Ok(out);
    }
    let old = drawings_of(v, "old", allow_path)?;
    // those that lie with the model, those that are named, or both
    let there = || -> Result<Vec<_>, ApiErr> {
        let there = beside();
        if there.is_empty() {
            return Err(crate::refusal::Refusal::new("not_found", "no_sheets_beside", "no drawings lie beside this model whose names begin with a letter and a number, like A-01_plan.dxf").param("ready").into());
        }
        there.iter().map(|p| drawing_at(&json!({"path": p}), true)).collect()
    };
    let ready = match v.get("ready") {
        None | Some(Value::Null) => None,
        Some(x) if x == "beside" => Some(there()?),
        Some(Value::Array(a)) if a.iter().any(|x| x == "beside") => {
            let mut all = Vec::new();
            for x in a {
                if x == "beside" { all.extend(there()?) } else { all.push(drawing_at(x, allow_path)?) }
            }
            Some(all)
        }
        Some(_) => Some(drawings_of(v, "ready", allow_path)?),
    };
    let mut ask = old.iter().find_map(|o| memory::recall(o.1.doc())).map_or(json!({}), |m| m.about["ask"].clone());
    if let (Some(a), Some(o)) = (ask.as_object_mut(), v.as_object()) {
        a.extend(o.iter().map(|(k, x)| (k.clone(), x.clone())));
    }
    let own = match v.get("stamp_file").filter(|x| !x.is_null()) {
        // the forms of the standard again
        Some(Value::Bool(false)) => None,
        Some(f) => Some(Own::read(drawing_of(f, allow_path)?.1.doc().clone())?),
        None => old.iter().find_map(|(_, d, _)| Own::of_sheet(d.doc(), memory::recall(d.doc())?.about["scale"].as_f64()?)),
    };
    let changed = doc.unreckoned(&slot.look(|s| s.edit.all_unreckoned()));
    let file = std::path::Path::new(facts.beside()).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let old: Vec<(String, acadrust::CadDocument)> = old.into_iter().map(|(n, d, _)| (n, d.doc().clone())).collect();
    let ready = ready.map(|r| r.into_iter().map(|(n, d, path)| (n, d.doc().clone(), crate::sha256::hex_of_file(&path).ok())).collect());
    doc.sheet_set(&ask, &old, ready, own.as_ref(), &changed, &file)
}

/// `sheets_pdf {drawings: [...], path|file, map?}`: the sheets of a set as one PDF, each at its own size. Where a sheet sends the
/// reader to another one a touch leads there; `map: true` tells those places, and where each element of the model is drawn.
fn sheets_pdf(v: &Value, allow_path: bool) -> Result<Value, ApiErr> {
    use crate::sheet::links;
    let docs = some_drawings(v, allow_path)?;
    let target = resolve_path(v, allow_path)?;
    let seen: Vec<_> = docs.iter().map(|d| d.1.seen()).collect();
    let pages: Vec<_> = docs.iter().zip(&seen).map(|(d, s)| (d.1.doc(), &s.index)).collect();
    let sheets: Vec<links::Page> = docs.iter().map(|d| links::Page::of(&d.0, d.1.doc())).collect();
    let all: Vec<Vec<links::Link>> = sheets.iter().map(|p| p.links(&sheets)).collect();
    let (bytes, mut out) = crate::plot::files(&pages, &all, v, &target)?;
    write_whole(&target, &bytes)?;
    out["path"] = json!(target);
    out["bytes"] = json!(bytes.len());
    out["links"] = json!(all.iter().map(Vec::len).sum::<usize>());
    if v.get("map").and_then(|x| x.as_bool()) == Some(true) {
        out["map"] = links::map(&sheets, &all);
    }
    Ok(out)
}

/// `sheet_links {drawings: [...], guid?}`: which place of which sheet leads to which other one; with `guid` the sheets that show
/// this element of the model, and where on them.
fn sheet_links(v: &Value, allow_path: bool) -> Result<Value, ApiErr> {
    use crate::sheet::links;
    let docs = some_drawings(v, allow_path)?;
    let sheets: Vec<links::Page> = docs.iter().map(|d| links::Page::of(&d.0, d.1.doc())).collect();
    match v.get("guid") {
        None | Some(Value::Null) => Ok(links::map(&sheets, &sheets.iter().map(|p| p.links(&sheets)).collect::<Vec<_>>())),
        Some(Value::String(g)) => Ok(links::showing(&sheets, g)),
        Some(_) => Err(crate::refusal::Refusal::bad("param_bad_value", "\"guid\" is the GlobalId of an element").param("guid").into()),
    }
}

/// `sheet_at {path|file, at: [x, y], reach?}`: the elements of the model that a place of a sheet shows, in millimetres of its
/// paper from the lower left corner.
fn sheet_at(v: &Value, allow_path: bool) -> Result<Value, ApiErr> {
    let bad = |key: &'static str, what: &str| -> ApiErr { crate::refusal::Refusal::bad("param_bad_value", what).param(key).into() };
    let at = v.get("at").and_then(|a| a.as_array()).filter(|a| a.len() == 2).and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?])).ok_or_else(|| bad("at", "\"at\": [x, y], millimetres of the paper from its lower left corner"))?;
    let reach = match v.get("reach") {
        None | Some(Value::Null) => 2.0,
        Some(x) => x.as_f64().filter(|x| (0.0..=50.0).contains(x)).ok_or_else(|| bad("reach", "\"reach\": millimetres of the paper, 0 to 50"))?,
    };
    let (name, d) = drawing_of(v, allow_path)?;
    let page = crate::sheet::links::Page::of(&name, d.doc());
    let (guids, text) = page.at(at, reach).unwrap_or_default();
    let mut out = json!({"file": name, "guids": guids});
    if !text.is_empty() {
        out["text"] = json!(text);
    }
    Ok(out)
}

/// A file that is there whole or not at all.
fn write_whole(target: &str, bytes: &[u8]) -> Result<(), ApiErr> {
    if let Some(parent) = std::path::Path::new(target).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = format!("{target}.partial");
    std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, target)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        err("io", format!("write {target}: {e}"))
    })
}

/// The older version that `compare` names: `with` is `{"session": N}`, `{"file": "NAME"}`, `{"path": "..."}` or
/// `{"saved": true}`, the file that the session was read from or saved to as it lies on the disk. A number is a session and
/// a text is a file.
fn older(v: &Value, facts: &Facts, allow_path: bool, own: bool) -> Result<Doc, ApiErr> {
    let with = match v.get("with") {
        Some(n @ Value::Number(_)) => json!({"session": n}),
        Some(s @ Value::String(_)) => json!({"file": s}),
        Some(o @ Value::Object(_)) => o.clone(),
        _ => return Err(crate::refusal::Refusal::bad("param_missing", "\"with\": the older version, {\"session\"}, {\"file\"} or {\"saved\": true}").param("with").into()),
    };
    if with.get("saved").and_then(|x| x.as_bool()) == Some(true) {
        if !std::path::Path::new(&facts.path).is_file() {
            return Err(err("not_found", "this document has no file yet"));
        }
        return read_session(&facts.path).map(|s| s.doc).map_err(open_error);
    }
    if let (true, Some(id)) = (own, parse_session(&with)?) {
        // the app compares what is on its screen: none of it need be shared with agents
        return sessions::find(id).map(|s| s.doc().0).ok_or_else(|| err("no_session", format!("unknown session {id}")));
    }
    let slot = resolve_session(&with, allow_path)?;
    let doc = slot.doc().0;
    leave(slot);
    Ok(doc)
}

/// The loads or the results of the house of this session: those that `with` gives, or the file beside the model. Told with
/// it: what the file is called, and whether the model is the one that they were reckoned for (`same`, `changed` since,
/// `other`).
fn beside_of<T: Beside>(held: &Mutex<Option<Held<T>>>, facts: &Facts, v: &Value, allow_path: bool) -> Result<(Arc<T>, String, &'static str), ApiErr> {
    let mut held = lock(held);
    if let Some(with) = v.get("with").filter(|w| !w.is_null()) {
        let name = |p: &str| std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if let Some(text) = with.get("text").and_then(|t| t.as_str()) {
            crate::beside::give(&mut held, text.as_bytes(), with.get("name").and_then(|n| n.as_str()).unwrap_or(""))?;
        } else {
            let named = if with.is_string() { json!({ "file": with }) } else { with.clone() };
            let path = resolve_input(&named, allow_path)?;
            crate::beside::give(&mut held, &crate::beside::bytes_of::<T>(std::path::Path::new(&path))?, &name(&path))?;
        }
    }
    let file = crate::beside::of(&mut held, facts.home())?;
    let same = match (facts.source_sha256.as_deref(), facts.rev) {
        // the house that they were reckoned for, edited and saved by another session
        (Some(sha), _) if sha != file.sha256() => if facts.first_sha256.as_deref() == Some(file.sha256()) { "changed" } else { "other" },
        (Some(_), 0) => "same",
        _ => "changed",
    };
    Ok((file, held.as_ref().map(|h| h.name.clone()).unwrap_or_default(), same))
}

/// The reply to a request with `mode`: what is on the picture, and with `bundle` the bytes of the layer behind it, for the
/// 3D view of the app.
fn layer_reply(doc: &crate::ifc_doc::IfcDoc, v: &Value, p: crate::ifc_doc::ifc_house::Picture, same: &str) -> Result<(Value, Vec<u8>), ApiErr> {
    let bb = crate::view::ViewSource::scene_for(doc, true).0.bbox;
    let centre = if bb.is_empty() { [0.0; 3] } else { bb.centre() };
    let mut out = p.said;
    for (k, x) in [
        ("model", json!(same)),
        ("centre", json!(centre)),
        ("items", json!(p.items)),
        ("labels", p.layer.labels.iter().map(|l| { let mut o = l.data.clone(); o["at"] = json!(l.at); o["text"] = json!(l.text); o["weight"] = json!(l.weight); o }).collect()),
        ("vertices", json!(p.layer.solids.len() + p.layer.veils.len() + p.layer.lines.len())),
    ] {
        out[k] = x;
    }
    if v.get("bundle").and_then(|b| b.as_bool()) == Some(true) {
        out["paint"] = crate::view::paint(doc, &p.look)?;
        out["binary"] = json!(true);
        out["parts"] = json!(["json", "layer"]);
        return Ok((out, p.layer.bytes(centre)));
    }
    Ok((out, Vec::new()))
}

/// `loads`: the loads of a house on its model (`ifc_doc/ifc_loads.rs`).
fn op_loads(slot: &Slot, facts: &Facts, doc: &crate::ifc_doc::IfcDoc, v: &Value, allow_path: bool) -> Result<(Value, Vec<u8>), ApiErr> {
    use crate::ifc_doc::ifc_loads as il;
    let (loads, name, same) = beside_of(&slot.loads, facts, v, allow_path)?;
    let ask = crate::loads::Ask::parse(v)?;
    if let Some(guid) = v.get("of").and_then(|x| x.as_str()) {
        return Ok((il::of_part(doc, &loads, &ask, guid)?, Vec::new()));
    }
    if let Some(i) = v.get("load").and_then(|x| x.as_u64()) {
        return Ok((il::of_load(doc, &loads, &ask, i as usize)?, Vec::new()));
    }
    if v.get("mode").is_none_or(|m| m.is_null()) {
        return Ok((il::summary(doc, &loads, &name, same)?, Vec::new()));
    }
    layer_reply(doc, v, il::picture(doc, &loads, &ask)?, same)
}

/// `results`: the results of the calculation of a house on its model (`ifc_doc/ifc_results.rs`).
fn op_results(slot: &Slot, facts: &Facts, doc: &crate::ifc_doc::IfcDoc, v: &Value, allow_path: bool) -> Result<(Value, Vec<u8>), ApiErr> {
    use crate::ifc_doc::ifc_results as ir;
    let (results, name, same) = beside_of(&slot.results, facts, v, allow_path)?;
    let ask = crate::results::Ask::parse(v)?;
    if let Some(guid) = v.get("of").and_then(|x| x.as_str()) {
        let place = |k: &str| v.get(k).and_then(|x| x.as_u64()).map(|x| x as usize);
        return Ok((ir::of_part(doc, &results, &ask, guid, place("at"), place("cell"))?, Vec::new()));
    }
    if v.get("mode").is_none_or(|m| m.is_null()) {
        return Ok((ir::summary(doc, &results, &name, same, &ask, v.get("all").and_then(|x| x.as_bool()) == Some(true))?, Vec::new()));
    }
    layer_reply(doc, v, ir::picture(doc, &results, &ask)?, same)
}

/// A request about bars with what the calculation beside the model says of them: `stock`, the lengths that they are sold in, and
/// `steels`, the class of the code for each steel of the model. What the request says itself stays. Told with it: whether `stock`
/// is from there.
fn with_chosen(slot: &Slot, facts: &Facts, v: &Value) -> (Value, bool) {
    let mut out = v.clone();
    let missing = |k: &str| v.get(k).is_none_or(Value::is_null);
    if !missing("stock") && !missing("steels") {
        return (out, false);
    }
    let Ok((r, _, "same" | "changed")) = beside_of(&slot.results, facts, &Value::Null, false) else { return (out, false) };
    let Some(c) = &r.bars_of else { return (out, false) };
    let stock = missing("stock") && !c.stock.is_empty();
    if stock {
        out["stock"] = json!(c.stock);
    }
    if missing("steels") && !c.steel.is_empty() {
        out["steels"] = json!(c.steel.iter().map(|(sold, class)| (sold.clone(), json!(class))).collect::<serde_json::Map<_, _>>());
    }
    (out, stock)
}

/// `view` with the loads of the house or the results of its calculation over the model.
fn view_over(slot: &Slot, facts: &Facts, doc: &crate::ifc_doc::IfcDoc, v: &Value) -> Result<crate::view::ViewOut, ApiErr> {
    let of = over_the_house(v).unwrap_or("loads");
    let (p, same) = if of == "loads" {
        let (loads, _, same) = beside_of(&slot.loads, facts, &Value::Null, false)?;
        (crate::ifc_doc::ifc_loads::picture(doc, &loads, &crate::loads::Ask::parse(&v[of])?)?, same)
    } else {
        let (results, _, same) = beside_of(&slot.results, facts, &Value::Null, false)?;
        (crate::ifc_doc::ifc_results::picture(doc, &results, &crate::results::Ask::parse(&v[of])?)?, same)
    };
    let mut req = v.clone();
    for (k, x) in p.look.as_object().into_iter().flatten() {
        if k != "filter" {
            req[k.as_str()] = x.clone();
        }
    }
    // what the request hides stays hidden
    for (k, x) in p.look["filter"].as_object().into_iter().flatten() {
        let mut all = req["filter"][k.as_str()].as_array().cloned().unwrap_or_default();
        all.extend(x.as_array().into_iter().flatten().cloned());
        req["filter"][k.as_str()] = json!(all);
    }
    let mut out = crate::view::view_with(doc, &req, Some(&p.layer))?;
    out.json[of] = p.said;
    out.json[of]["model"] = json!(same);
    Ok(out)
}

/// What lies over the model in a `view`: `loads` or `results`.
fn over_the_house(v: &Value) -> Option<&'static str> {
    let view = v.get("op").and_then(|x| x.as_str()) == Some("view");
    ["loads", "results"].into_iter().find(|k| view && v.get(*k).is_some_and(|l| !l.is_null()))
}

/// One binary op (`view`, `view_set`, `mesh_buffers`, `glb`, `loads`, `results`) against one open session; `None` when it failed.
pub(crate) fn run_bytes(slot: &Slot, request: &str) -> Option<Vec<u8>> {
    slot.note(|f| f.used = tick());
    let (doc, rev) = slot.doc();
    let v: Value = serde_json::from_str(request).ok()?;
    if v.get("op").and_then(|x| x.as_str()) == Some("mesh_buffers") && v.get("bundle").and_then(|x| x.as_bool()) == Some(true) {
        return match &doc {
            Doc::Ifc(d) => crate::view::mesh_bundle(&**d, &v, rev),
            Doc::Cad(d) => crate::api::mesh_bundle(d.doc(), &v, rev),
        }
        .ok();
    }
    match doc {
        Doc::Ifc(d) if over_the_house(&v).is_some() => view_over(slot, &slot.facts(), &d, &v).ok().map(|o| o.bundle()),
        // the reply and the layer in one piece, of one state of the document
        Doc::Ifc(d) if v.get("op").and_then(|x| x.as_str()) == Some("loads") => {
            op_loads(slot, &slot.facts(), &d, &v, false).ok().map(|(j, b)| crate::view::pack(&[j.to_string().as_bytes(), &b]))
        }
        Doc::Ifc(d) if v.get("op").and_then(|x| x.as_str()) == Some("results") => {
            op_results(slot, &slot.facts(), &d, &v, false).ok().map(|(j, b)| crate::view::pack(&[j.to_string().as_bytes(), &b]))
        }
        Doc::Ifc(d) => d.dispatch_bytes(request).ok(),
        Doc::Cad(d) => crate::api::dispatch_bytes(request, d.doc()).ok(),
    }
}

// ---------------------------------------------------------------- the global entry

/// Every op that a session answers (drawings and IFC models together). Ops that apply to one kind of file only
/// answer `not_supported_for_format` on the other; ops not in this list are `bad_args`. Keep it in step with
/// `api::dispatch` and `IfcDoc::dispatch` (the test `every_listed_op_is_known_to_a_session` checks the list
/// against them).
pub const API_OPS: &[&str] = &[
    "ping", "info", "scene", "tree", "get", "find", "validate", "mesh_report", "bbox", "pick", "units_report",
    "view", "view_set", "mesh_buffers", "glb", "extract_texts", "apply_texts", "save", "save_as_dxf", "save_as_dwg",
    "edit", "edit_batch", "undo", "redo", "history",
    // Phase 6A
    "add", "pick_at", "status", "share",
    // Blocks and measuring
    "blocks", "measure", "linetypes",
    // Circles that the drawing holds as straight pieces
    "line_circles",
    // Many objects at once, words in the drawing, and what a tool would do
    "select", "find_text", "preview",
    // The walls, doors, windows and rooms of a plan that somebody else drew
    "find_walls",
    // The drawing on paper: what lies on which page, and the pages as a PDF
    "plot", "save_as_pdf",
    // Stage С25: the house sketch for Sikkatu
    "sketch",
    // Stage С30: the paper layouts of a drawing (and `scene` with `layout`)
    "layouts",
    // Stage C27: walls of other programs become walls of SikkatuCAD
    "take_over_walls",
    // Stage С7: where a touch lands, and the numbers of a measurement
    "snap_at", "measure_points",
    // Stage C10: ports, networks and systems of a model; what can be made (these two need no file)
    "ports", "trace", "systems", "mep_check", "storeys", "palette", "classes",
    // Stage C18: how an agent works with the API (needs no file)
    "guide",
    // Stage C12: the port nearest to a touch
    "port_at", "find_route",
    // Stage C18.5: the model in short; stage C16: the check of the model; stage C17: where runs pass walls and slabs
    "summary", "model_check", "penetrations", "penetration_table", "wall_elevations", "stair_measure", "section_bands", "wall_sheets", "plan_sheet", "sheet_set", "sheet_check", "stamp_about", "notes", "add_note", "edit_note", "resolve_note", "delete_note", "note_file", "notes_copy", "spaces_detect", "rooms", "element_sizes", "rebar_rule", "quick_report", "standard_sets",
    // the model against a file of requirements (IDS)
    "ids_check",
    // how much of what a model has
    "takeoff",
    "formwork", "pours", "rebar", "rebar_check", "rebar_schedule",
    // the bars step by step for those who tie them, and what is looked at before the concrete comes
    "site", "site_answer", "site_report",
    "grid_axes", "sun",
    // two versions of a drawing or a model: added, removed, changed
    "compare",
    // pipes, ducts and cable trays that run into beams, walls and each other
    "clash",
    // the loads of a house, as SIKKATU writes them beside the model
    "loads",
    // the results of its calculation, the same way
    "results",
    // the colours of the elements without the picture, and what they can be coloured by
    "paint", "color_options",
];

/// C18.7: the ops that change a model, a file or the set of models; every other op only reads. A read-only token
/// may call `edit` and `edit_batch` with `dry_run: true` (nothing is kept). Keep in step with [`API_OPS`] and the
/// global ops of `call_inner` (the test `every_op_is_read_or_write` checks it).
pub const WRITE_OPS: &[&str] = &[
    "edit", "edit_batch", "undo", "redo", "apply_texts", "save", "save_as_dxf", "save_as_dwg", "add", "share",
    "new_ifc", "new_dxf", "palette_add", "add_note", "edit_note", "resolve_note", "delete_note", "note_file", "notes_copy", "site_answer", "site_report", "save_as_pdf", "sheets_pdf", "take_over_walls",
];

/// The ops of the global entry that need no session (besides [`API_OPS`]).
pub const GLOBAL_OPS: &[&str] = &[
    "show", "show_pending", "show_take", "ui_state", "measure_points", "palette", "classes", "guide", "new_ifc",
    "health", "sessions", "new_dxf", "open", "close", "close_all", "palette_add", "run_directions", "pdf_pages", "sheets_pdf", "sheet_links", "sheet_at",
];

/// `read` or `write` (C18.7).
pub fn op_access(op: &str) -> &'static str {
    if WRITE_OPS.contains(&op) {
        "write"
    } else {
        "read"
    }
}

/// Whether a request changes something: a write op, except an edit that only tries (`dry_run`), and a check that writes
/// its findings down as notes.
fn changes_something(op: &str, v: &Value) -> bool {
    if v.get("as_notes").and_then(|x| x.as_bool()) == Some(true) {
        return true;
    }
    if matches!(op, "edit" | "edit_batch") && v.get("dry_run").and_then(|x| x.as_bool()) == Some(true) {
        return false;
    }
    op_access(op) == "write"
}

/// The memo for an agent (`docs/AGENT.md`), as the operation `guide` returns it.
pub const AGENT_GUIDE: &str = include_str!("../../docs/AGENT.md");

fn guide() -> Value {
    json!({"format": "markdown", "text": AGENT_GUIDE, "reference": "docs/API.md"})
}

fn call_inner(request: &str, allow_path: bool, read_only: bool) -> Result<Value, ApiErr> {
    let v: Value = serde_json::from_str(request).map_err(|e| err("bad_args", format!("the request is not JSON: {e}")))?;
    if !v.is_object() {
        return Err(err("bad_args", "the request must be a JSON object"));
    }
    let op = v
        .get("op")
        .and_then(|x| x.as_str())
        .ok_or_else(|| err("bad_args", "missing \"op\" field"))?;
    if read_only && changes_something(op, &v) {
        return Err(crate::refusal::Refusal::new(
            "forbidden",
            "read_only_token",
            format!("op {op} changes the model or its file, and this token only reads (Settings, API for agents: the full token)"),
        )
        .into());
    }
    match op {
        // Exchange with an outside program (С4.4). `show` is for the outside program; the three others are the app's own.
        "show" => {
            let exists = {
                let p = resolve_path(&v, false)?;
                std::path::Path::new(&p).is_file()
            };
            crate::exchange::show(&v, exists)
        }
        "show_pending" | "show_take" | "ui_state" => {
            if !allow_path {
                return Err(err("forbidden", format!("op {op} is for the app's own screen, not for this transport")));
            }
            match op {
                "show_pending" => Ok(crate::exchange::pending()),
                "show_take" => Ok(crate::exchange::take(&v)),
                _ => crate::exchange::set_state(&v),
            }
        }
        // Numbers of a measurement (С7): arithmetic on the points, no file and no session needed.
        "measure_points" => crate::snap::measure_points(&v),
        // What can be made (C10): the ready elements and the IFC classes; no file and no session needed.
        "palette" => crate::ifc_doc::ifc_palette::op_palette(&v),
        // C12.8: the direction of the next piece of a run for a touch: arithmetic on the palette, no session needed
        "run_directions" => crate::ifc_doc::ifc_mep::op_run_directions(&v),
        "classes" => crate::ifc_doc::ifc_palette::op_classes(&v),
        // C13.3: the ready elements of the person's own file join the palette (`palette.user.json`)
        "palette_add" => {
            let path = resolve_input(&v, allow_path)?;
            crate::ifc_doc::ifc_palette::op_palette_add(&path)
        }
        // How an agent works with the API (C18.9): docs/AGENT.md; no file and no session needed.
        "guide" => Ok(guide()),
        // A model (C10) or a drawing from nothing; the app and the agent save it with save / save_as_dxf / save_as_dwg.
        "new_ifc" | "new_dxf" => new_document(op, &v, false, allow_path),
        "pdf_pages" => crate::pdf_read::op_pages(pdf_bytes(&v, allow_path)?),
        "sheets_pdf" => sheets_pdf(&v, allow_path),
        "sheet_links" => sheet_links(&v, allow_path),
        "sheet_at" => sheet_at(&v, allow_path),
        "health" => Ok(json!({
            "api": API_LEVEL,
            "version": env!("CARGO_PKG_VERSION"),
            "build": crate::exchange::build(),
            "sessions": api_session_count(),
            "max_sessions": MAX_API_SESSIONS,
        })),
        "sessions" => {
            let mut open: Vec<Arc<Slot>> = with_table(|m| m.values().filter(|s| s.facts().api).cloned().collect());
            open.sort_by_key(|s| s.id);
            Ok(json!({"sessions": open.iter().map(|s| session_json(s)).collect::<Vec<_>>()}))
        }
        "open" => {
            let (slot, reused) = open_named(&v, allow_path, false)?;
            let mut out = session_json(&slot);
            out["reused"] = json!(reused);
            Ok(out)
        }
        "close" => {
            let id = parse_session(&v)?.ok_or_else(|| err("bad_args", "close needs \"session\""))?;
            let answer = with_table(|m| match m.get(&id).map(|s| s.facts()) {
                Some(f) if may_close(&f, read_only) => Ok(m.remove(&id)),
                // the caller is done with it, the person is not
                Some(f) if f.screen && f.api => Ok(None),
                Some(f) if f.api => Err(crate::refusal::Refusal::new(
                    "forbidden",
                    "read_only_token",
                    format!("session {id} has edits that no file has, and this token only reads: it does not throw them away"),
                )
                .into()),
                _ => Err(err("no_session", format!("unknown session {id}"))),
            })?;
            Ok(match answer {
                Some(_) => json!({"closed": id}),
                None => json!({"closed": null, "kept": id, "screen": true}),
            })
        }
        "close_all" => {
            // the documents are freed after the table was let go
            let (closed, kept, _gone) = with_table(|m| {
                let mut open: Vec<(u64, bool)> =
                    facts_in(m).into_iter().filter(|(_, f)| f.api).map(|(id, f)| (id, may_close(&f, read_only))).collect();
                open.sort_unstable();
                let ids = |close: bool| open.iter().filter(|x| x.1 == close).map(|x| x.0).collect::<Vec<u64>>();
                let closed = ids(true);
                let gone: Vec<_> = closed.iter().filter_map(|id| m.remove(id)).collect();
                (closed, ids(false), gone)
            });
            Ok(json!({"closed": closed, "kept": kept}))
        }
        _ => {
            // An op that exists nowhere is a bad request whatever else is missing (no file, no session): check it
            // first, so that `{"op":"nonsense"}` is `bad_args` and not `no_session`.
            if !API_OPS.contains(&op) {
                return Err(err("bad_args", format!("unknown op: {op}")));
            }
            let slot = resolve_session(&v, allow_path)?;
            let reply = run_op(&slot, request, allow_path, false);
            leave(slot);
            reply
        }
    }
}

/// One JSON request in, `(HTTP status, JSON envelope)` out: `{"ok":true,"data":...,"bytes":N}` or
/// `{"ok":false,"error":{"code","msg"}}` (spec 5.2). Never panics.
pub fn call(request: &str, allow_path: bool) -> (u16, String) {
    call_access(request, allow_path, false)
}

/// [`call`] for a token that only reads (C18.7): an op that changes something answers `forbidden`.
pub fn call_access(request: &str, allow_path: bool, read_only: bool) -> (u16, String) {
    let res = catch_unwind(AssertUnwindSafe(|| call_inner(request, allow_path, read_only)))
        .unwrap_or_else(|_| Err(err("internal", "panic in the API core")));
    match res {
        Ok(data) => {
            let v: Value = serde_json::from_str(request).unwrap_or(Value::Null);
            let data = page(data, &v, allow_path);
            let text = data.to_string();
            let bytes = text.len();
            (200, format!("{{\"bytes\":{bytes},\"data\":{text},\"ok\":true}}"))
        }
        Err((code, msg)) => (status_of(&code), json!({"ok": false, "error": error_object(&code, &msg)}).to_string()),
    }
}

/// C18.5: a reply cut into pages. The request may say `max_reply_bytes` (0 = no limit); an outside transport has
/// [`DEFAULT_MAX_REPLY_BYTES`], cadtool and the app none. The largest list of the reply (`elements` of `scene`,
/// `items` of `find`, ...) keeps as many entries as fit, `truncated: true` says so and `next` is the request for the
/// rest: the same request with `page_field` and `page_offset`. A reply without a list to cut comes whole, with
/// `over_limit: true`.
fn page(mut data: Value, req: &Value, allow_path: bool) -> Value {
    let field = req.get("page_field").and_then(|x| x.as_str()).map(str::to_string);
    let offset = req.get("page_offset").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
    if let Some(f) = &field {
        if let Some(a) = data.get_mut(f.as_str()).and_then(|x| x.as_array_mut()) {
            let n = offset.min(a.len());
            a.drain(..n);
        }
        data["page_offset"] = json!(offset);
    }
    let limit = match req.get("max_reply_bytes").and_then(|x| x.as_u64()) {
        Some(x) => x,
        None if !allow_path => DEFAULT_MAX_REPLY_BYTES,
        None => 0,
    } as usize;
    if limit == 0 || !data.is_object() {
        return data;
    }
    let total = data.to_string().len();
    if total <= limit {
        return data;
    }
    // the list to cut: the one asked for, or the largest one of the reply
    let name = field.or_else(|| {
        data.as_object()?
            .iter()
            .filter(|(_, x)| x.as_array().is_some_and(|a| a.len() > 1))
            .max_by_key(|(_, x)| x.to_string().len())
            .map(|(k, _)| k.clone())
    });
    let Some(name) = name else {
        data["over_limit"] = json!(true);
        return data;
    };
    let Some(items) = data.get(name.as_str()).and_then(|x| x.as_array()).cloned() else {
        data["over_limit"] = json!(true);
        return data;
    };
    let rest = total - Value::Array(items.clone()).to_string().len();
    let mut kept = Vec::new();
    let mut size = rest + 2 + 200; // brackets, and room for `truncated` and `next`
    for it in items.iter() {
        let n = it.to_string().len() + 1;
        if !kept.is_empty() && size + n > limit {
            break;
        }
        size += n;
        kept.push(it.clone());
    }
    let shown = kept.len();
    if shown == items.len() {
        return data;
    }
    data[name.as_str()] = Value::Array(kept);
    let mut next = req.clone();
    next["page_field"] = json!(name);
    next["page_offset"] = json!(offset + shown);
    data["truncated"] = json!(true);
    data["shown"] = json!(shown);
    data["next"] = next;
    data
}

/// The `error` of a reply envelope (every transport, the app's `cb_call` too): `{code, msg}`, the `reason`, `param`,
/// `fix` and `details` of a refusal (C18.1), and the `index` of the failing edit of a batch ("#2: not_found: ...").
pub fn error_object(code: &str, msg: &str) -> Value {
    if code == "edit_failed" {
        if let Some((idx, tail)) = msg.strip_prefix('#').and_then(|r| r.split_once(": ")) {
            if let Ok(i) = idx.parse::<usize>() {
                let mut e = crate::refusal::error_json(code, tail);
                e["index"] = json!(i);
                return e;
            }
        }
    }
    crate::refusal::error_json(code, msg)
}

/// Binary ops (`view`, `view_set`, `mesh_buffers`, `glb`). Failure is an empty vector; the reason is what
/// [`call`] answers to the same request.
pub fn call_bytes(request: &str, allow_path: bool) -> Vec<u8> {
    catch_unwind(AssertUnwindSafe(|| -> Option<Vec<u8>> {
        let v: Value = serde_json::from_str(request).ok()?;
        let slot = resolve_session(&v, allow_path).ok()?;
        let reply = run_bytes(&slot, request);
        leave(slot);
        reply
    }))
    .ok()
    .flatten()
    .unwrap_or_default()
}

// ---------------------------------------------------------------- C ABI (JNI wraps these)

fn raw(s: String) -> *mut c_char {
    CString::new(s.replace('\0', " ")).unwrap_or_default().into_raw()
}

/// Set the API directory. Returns "OK" or "ERR:...".
#[no_mangle]
pub extern "C" fn cb_api_set_dir(path: *const c_char) -> *mut c_char {
    match cstr_to_string(path).and_then(|p| set_dir(&p)) {
        Ok(()) => raw("OK".into()),
        Err(e) => raw(format!("ERR:{e}")),
    }
}

/// `"<status> <json envelope>"`, for example `200 {"data":...,"ok":true}` (free with `cb_free_string`).
#[no_mangle]
pub extern "C" fn cb_api_call(request: *const c_char, allow_path: i32) -> *mut c_char {
    let (status, body) = match cstr_to_string(request) {
        Ok(r) => call(&r, allow_path != 0),
        Err(m) => (400, json!({"ok": false, "error": {"code": "bad_args", "msg": m}}).to_string()),
    };
    raw(format!("{status} {body}"))
}

/// [`cb_api_call`] for a token that only reads (C18.7): an op that changes something answers `403 forbidden`.
#[no_mangle]
pub extern "C" fn cb_api_call_read(request: *const c_char, allow_path: i32) -> *mut c_char {
    let (status, body) = match cstr_to_string(request) {
        Ok(r) => call_access(&r, allow_path != 0, true),
        Err(m) => (400, json!({"ok": false, "error": {"code": "bad_args", "msg": m}}).to_string()),
    };
    raw(format!("{status} {body}"))
}

/// Binary reply or a zero-length buffer (free with `cb_free_bytes`).
#[no_mangle]
pub extern "C" fn cb_api_call_bytes(request: *const c_char, allow_path: i32) -> ByteBuf {
    match cstr_to_string(request) {
        Ok(r) => ByteBuf::from_vec(call_bytes(&r, allow_path != 0)),
        Err(_) => ByteBuf::from_vec(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document from nothing in the table `m`, opened by naming it (`auto`) or by `open`; whoever holds it works in it.
    fn opened(m: &mut Table, auto: bool) -> Arc<Slot> {
        let doc = Doc::Cad(Drawing::new(crate::draw_ops::new_document(&json!({})).unwrap()));
        let slot = Arc::new(Slot::new(Session::unsaved(doc), Facts { api: true, auto, ..Facts::default() }));
        m.insert(slot.id, Arc::clone(&slot));
        slot
    }

    #[test]
    fn a_session_too_many_goes_as_soon_as_a_request_is_done() {
        let mut m = Table::default();
        let mut busy: Vec<_> = (0..MAX_API_SESSIONS).map(|_| opened(&mut m, true)).collect();
        assert!(make_room(&mut m).unwrap().is_empty(), "requests work in all of them");
        for _ in 0..2 {
            busy.push(opened(&mut m, true));
        }
        // the last one is done first, then the others
        let done = busy.pop().unwrap().id;
        assert_eq!(trim(&mut m, MAX_API_SESSIONS).iter().map(|s| s.id).collect::<Vec<_>>(), [done]);
        busy.clear();
        assert_eq!(trim(&mut m, MAX_API_SESSIONS).len(), 1);
        assert_eq!(m.len(), MAX_API_SESSIONS, "the places are as many as before");

        // the next file takes the place of the one that was used longest ago
        let oldest = m.values().min_by_key(|s| s.facts().used).unwrap().id;
        assert_eq!(make_room(&mut m).unwrap().iter().map(|s| s.id).collect::<Vec<_>>(), [oldest]);

        // what was opened by `open` stays until it is closed
        m.clear();
        for _ in 0..MAX_API_SESSIONS {
            opened(&mut m, false);
        }
        assert_eq!(make_room(&mut m).err().unwrap().0, "bad_args");
        assert!(trim(&mut m, 0).is_empty());
    }
}
