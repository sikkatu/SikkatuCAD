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
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::view::ApiErr;
use crate::{cstr_to_string, file_stamp, next_session_id, read_session, tick, with_sessions, ByteBuf, Doc, Session};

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
    *API_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(PathBuf::from(path));
    Ok(())
}

fn dir() -> Option<PathBuf> {
    API_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
fn takes_place(s: &Session) -> bool {
    s.api && !s.screen
}

fn api_session_count() -> usize {
    with_sessions(|m| m.values().filter(|s| takes_place(s)).count())
}

/// Free a slot for one more session: drop the least recently used auto-opened one when the cap is reached.
fn make_room() -> Result<(), ApiErr> {
    with_sessions(make_room_in)
}

/// [`make_room`] on the table the caller already holds.
fn make_room_in(m: &mut std::collections::HashMap<u64, Session>) -> Result<(), ApiErr> {
    let api: Vec<(u64, bool, u64)> = m.iter().filter(|(_, s)| takes_place(s)).map(|(i, s)| (*i, s.auto, s.used)).collect();
    if api.len() < MAX_API_SESSIONS {
        return Ok(());
    }
    match api.iter().filter(|x| x.1).min_by_key(|x| x.2) {
        Some(oldest) => {
            m.remove(&oldest.0);
            Ok(())
        }
        None => Err(err(
            "bad_args",
            format!("{MAX_API_SESSIONS} sessions are open and all were opened by \"open\": close one (op close) first"),
        )),
    }
}

/// The session that read `path` as it is now (`stamp`), in the table the caller holds: the one on the app's screen before
/// any other, then the oldest. A session of an earlier version of the file is dropped first, unless the person has it on
/// the screen or it holds edits that no file has: that one stays open under its number, and the file is read afresh
/// beside it. The one found is marked used (and kept for good when `auto` is false).
fn find_named(m: &mut std::collections::HashMap<u64, Session>, path: &str, stamp: (u64, u128), auto: bool) -> Option<u64> {
    m.retain(|_, s| !(s.api && s.path == path && s.stamp != stamp) || s.screen || s.edit.unsaved());
    let hit = m.iter().filter(|(_, s)| s.api && s.path == path && s.stamp == stamp).map(|(i, s)| (!s.screen, *i)).min()?.1;
    if let Some(s) = m.get_mut(&hit) {
        s.used = tick();
        if !auto {
            s.auto = false; // an explicit open promotes it: never dropped behind the caller's back
        }
    }
    Some(hit)
}

/// С23: runs `f` on the session of the file a request names, opening the file first when no session has it. The
/// session is found (or put into the table) and `f` runs under ONE hold of the table, so another request cannot drop
/// it in between (that answered `no_session` to two requests at once). Only the reading of the file happens without
/// the table held: other requests go on while a large model is parsed. `f` gets `(table, id, reused)`.
fn with_named<R>(
    v: &Value,
    allow_path: bool,
    auto: bool,
    f: impl FnOnce(&mut std::collections::HashMap<u64, Session>, u64, bool) -> Result<R, ApiErr>,
) -> Result<R, ApiErr> {
    let path = resolve_input(v, allow_path)?;
    let stamp = file_stamp(&path);
    let mut f = Some(f);
    let found = with_sessions(|m| find_named(m, &path, stamp, auto).map(|id| (f.take().expect("runs once"))(m, id, true)));
    if let Some(out) = found {
        return out;
    }
    let mut fresh = read_session(&path).map_err(open_error)?;
    fresh.api = true;
    fresh.auto = auto;
    let f = f.take().expect("runs once");
    with_sessions(|m| {
        // another request may have opened the same file while this one read it: that session is the one
        if let Some(id) = find_named(m, &path, stamp, auto) {
            return f(m, id, true);
        }
        make_room_in(m)?;
        let id = next_session_id();
        m.insert(id, fresh);
        f(m, id, false)
    })
}

/// Open (or find) the session of a file. Returns `(session id, reused)`.
fn open_named(v: &Value, allow_path: bool, auto: bool) -> Result<(u64, bool), ApiErr> {
    with_named(v, allow_path, auto, |_, id, reused| Ok((id, reused)))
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
fn resolve_session(v: &Value, allow_path: bool) -> Result<u64, ApiErr> {
    if let Some(id) = parse_session(v)? {
        let known = with_sessions(|m| m.get(&id).map(|s| s.api) == Some(true));
        return if known {
            Ok(id)
        } else {
            Err(err("no_session", format!("unknown session {id}: open the file again (op open)")))
        };
    }
    if v.get("file").is_some() || v.get("path").is_some() {
        return open_named(v, allow_path, true).map(|x| x.0);
    }
    Err(err("no_session", "name a \"session\" (from op open) or a \"file\" of the API directory"))
}

fn session_json(id: u64, s: &Session) -> Value {
    let name = std::path::Path::new(&s.path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    json!({
        "session": id, "format": s.source_format, "file": name, "auto": s.auto, "screen": s.screen,
        "rev": s.edit.rev, "unsaved": s.edit.unsaved(),
    })
}

/// A document from nothing and its session: `{"op":"new_dxf","units":"mm"}`, `{"op":"new_ifc","name":"House",
/// "units":"m","storeys":[...]}`. It is saved with a `save*` that names a target. `screen`: see [`new_for_screen`].
fn new_document(op: &str, v: &Value, screen: bool) -> Result<Value, ApiErr> {
    let room = || if screen { Ok(()) } else { make_room() };
    let (id, mut out) = if op == "new_ifc" {
        let (doc, out) = crate::ifc_doc::ifc_new::op_new_ifc(v)?;
        room()?;
        (crate::new_ifc_session(doc), out)
    } else {
        let doc = crate::draw_ops::new_document(v)?;
        room()?;
        (crate::new_cad_session(doc), json!({"format": "dxf"}))
    };
    with_sessions(|m| {
        if let Some(s) = m.get_mut(&id) {
            s.api = true;
            s.auto = false;
            s.screen = screen;
        }
    });
    out["session"] = json!(id);
    out["rev"] = json!(0);
    out["unsaved"] = json!(true);
    Ok(out)
}

/// `new_dxf` and `new_ifc` that the app itself asks for (`cb_call` without a session): the document is the person's from
/// its first moment, so it needs no free place of the API. Four files that agents had left open refused "New drawing".
pub(crate) fn new_for_screen(request: &str) -> Result<Value, ApiErr> {
    let v: Value = serde_json::from_str(request).map_err(|e| err("bad_args", e.to_string()))?;
    match v.get("op").and_then(|x| x.as_str()) {
        Some(op @ ("new_dxf" | "new_ifc")) => new_document(op, &v, true),
        _ => Err(err("no_session", "unknown session 0")),
    }
}

/// `close` and `close_all`: a request closes what requests opened. What is on the app's screen is closed there, and a
/// token that only reads does not throw away the edits of another program.
fn may_close(s: &Session, read_only: bool) -> bool {
    takes_place(s) && !(read_only && s.edit.unsaved())
}

// ---------------------------------------------------------------- running one op

/// One op against one open session (what `cb_call` and the global entry both run). `allow_path` tells whether
/// an absolute `path` is accepted by the save ops (JNI and cadtool: yes; HTTP and Intent: no). `own`: the app asks about
/// a session of its own screen (`cb_call`).
pub(crate) fn run_op(session: &mut Session, session_id: u64, request: &str, allow_path: bool, own: bool) -> Result<Value, ApiErr> {
    let mut v: Value = serde_json::from_str(request).map_err(|e| err("bad_args", e.to_string()))?;
    // C18.6: lengths of an IFC model may be given as text with a unit ("1800 мм"); the ops read metres
    let normalized;
    let request: &str = if matches!(session.doc, Doc::Ifc(_)) && crate::lengths::normalize(&mut v)? {
        normalized = v.to_string();
        &normalized
    } else {
        request
    };
    let op = v
        .get("op")
        .and_then(|x| x.as_str())
        .ok_or_else(|| err("bad_args", "missing \"op\" field"))?;
    session.used = tick();
    if matches!(op, "save" | "save_as_dxf" | "save_as_dwg") {
        return crate::edit::save(session, op, &v, allow_path, v.get("session").is_some());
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
            return crate::edit::run(session, op, &v);
        }
    }
    if matches!(op, "edit" | "edit_batch" | "undo" | "redo" | "history") {
        return crate::edit::run(session, op, &v);
    }
    if op == "apply_texts" && matches!(session.doc, Doc::Ifc(_)) {
        return crate::ifc_doc::ifc_text::apply_texts(session, &v);
    }
    if matches!(op, "add" | "pick_at" | "snap_at") && matches!(session.doc, Doc::Ifc(_)) {
        return Err(err(
            "not_supported_for_format",
            format!("op {op} is for drawings: an IFC model is picked in the 3D view and gets elements through edit (add_*)"),
        ));
    }
    match op {
        // Phase 6A. `add` is `edit` with the action `add`: {"op":"add","type":"LINE","layer":"0","params":{geom}}
        "add" => {
            let req = json!({
                "op": "edit", "action": "add",
                "params": {
                    "type": v.get("type"), "layer": v.get("layer"), "aci": v.get("aci"), "rgb": v.get("rgb"),
                    "geom": v.get("params").or_else(|| v.get("geom")),
                },
            });
            let mut out = crate::edit::run(session, "edit", &req)?;
            if let Some(h) = out.get("h").cloned() {
                out["ok"] = json!(true);
                out["h"] = h;
            }
            return Ok(out);
        }
        // Stage C27: `take_over_walls` is `edit` with the action of that name: {"op":"take_over_walls","targets":[...]}
        "take_over_walls" => {
            if !matches!(session.doc, Doc::Ifc(_)) {
                return Err(err("not_supported_for_format", "take_over_walls is for IFC models"));
            }
            let mut params = json!({});
            if let Some(t) = v.get("targets").or_else(|| v.get("params").and_then(|p| p.get("targets"))) {
                params["targets"] = t.clone();
            }
            let req = json!({"op": "edit", "action": "take_over_walls", "params": params});
            return crate::edit::run(session, "edit", &req);
        }
        // Where a touch lands (С7): over the scene that the session keeps, so a touch is a scan and not a rebuild.
        "pick_at" | "snap_at" => {
            let sc = session.pick_scene().map_err(|m| err("internal", m))?;
            let Doc::Cad(doc) = &session.doc else { return Err(err("internal", "not a drawing")) };
            return if op == "pick_at" { crate::draw_ops::pick_in(doc, &sc, &v) } else { crate::snap::snap_at(&sc, &v) };
        }
        // Numbers of a measurement (С7): arithmetic on the points. The app asks through the session of the open file
        // (`cb_call`), the global entry answers the same without one.
        "measure_points" => return crate::snap::measure_points(&v),
        "palette" => return crate::ifc_doc::ifc_palette::op_palette(&v),
        "run_directions" => return crate::ifc_doc::ifc_mep::op_run_directions(&v),
        "classes" => return crate::ifc_doc::ifc_palette::op_classes(&v),
        "guide" => return Ok(guide()),
        // The cheap question an app asks every second: has the document changed under me?
        "status" => {
            return Ok(json!({
                "session": session_id,
                "format": session.source_format,
                "rev": session.edit.rev,
                "unsaved": session.edit.unsaved(),
                "can_undo": session.edit.can_undo(),
                "can_redo": session.edit.can_redo(),
                // С4.5: what the session read, and whether the file under it is another one now
                "source_sha256": session.source.as_ref().map(|x| x.0.clone()),
                "disk_changed": disk_changed(session),
            }));
        }
        // C19: notes beside the model (BCF 2.1)
        "notes" | "add_note" | "resolve_note" | "delete_note" => {
            let shoot = |req: &Value| -> Option<Vec<u8>> {
                let mut r = req.clone();
                if r["camera"].is_null() {
                    if let Some(o) = r.as_object_mut() {
                        o.remove("camera");
                    }
                }
                match &session.doc {
                    Doc::Ifc(doc) => crate::view::view(&**doc, &r).ok().map(|o| o.png),
                    Doc::Cad(_) => None,
                }
            };
            return crate::notes::op(&session.path, op, &v, Some(&shoot));
        }
        // Make a session of the app's screen visible to the agent (`sessions`, `session` in requests).
        "share" => {
            session.api = true;
            session.auto = false;
            session.screen |= own;
            return Ok(json!({"session": session_id, "shared": true, "rev": session.edit.rev}));
        }
        _ => {}
    }
    let mut out = match &session.doc {
        Doc::Cad(doc) => crate::api::dispatch(request, session_id, doc),
        Doc::Ifc(doc) => doc.dispatch(request, session_id),
    }?;
    // C19: findings as notes
    if matches!(op, "model_check" | "mep_check") && v.get("as_notes").and_then(|x| x.as_bool()) == Some(true) {
        out["notes_added"] = json!(crate::notes::from_findings(&session.path, &out, op)?);
    }
    if op == "summary" {
        // C18.5: the file under the model, which the document itself does not know
        let name = std::path::Path::new(&session.path).file_name().map(|n| n.to_string_lossy().into_owned());
        let bytes = std::fs::metadata(&session.path).ok().map(|m| m.len());
        out["file"] = json!({"name": name, "bytes": bytes, "rev": session.edit.rev, "unsaved": session.edit.unsaved()});
    }
    Ok(out)
}

/// С4.5: the file that the session was read from is not as it was when it was read (another program wrote it).
/// Only the length and the time are compared, so this says "look at it", not "it differs": the caller compares
/// `source_sha256` with the hash of the file. A save over the source brings `stamp` along and never counts; a drawing
/// made from nothing has no file to watch.
fn disk_changed(s: &Session) -> bool {
    if s.path.is_empty() {
        return false;
    }
    let now = file_stamp(&s.path);
    now != (0, 0) && now != s.stamp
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
    "port_at",
    // Stage C18.5: the model in short; stage C16: the check of the model; stage C17: where runs pass walls and slabs
    "summary", "model_check", "penetrations", "penetration_table", "wall_elevations", "stair_measure", "section_bands", "wall_sheets", "notes", "add_note", "resolve_note", "delete_note", "spaces_detect", "quick_report", "standard_sets",
];

/// C18.7: the ops that change a model, a file or the set of models; every other op only reads. A read-only token
/// may call `edit` and `edit_batch` with `dry_run: true` (nothing is kept). Keep in step with [`API_OPS`] and the
/// global ops of `call_inner` (the test `every_op_is_read_or_write` checks it).
pub const WRITE_OPS: &[&str] = &[
    "edit", "edit_batch", "undo", "redo", "apply_texts", "save", "save_as_dxf", "save_as_dwg", "add", "share",
    "new_ifc", "new_dxf", "palette_add", "add_note", "resolve_note", "delete_note", "take_over_walls",
];

/// The ops of the global entry that need no session (besides [`API_OPS`]).
pub const GLOBAL_OPS: &[&str] = &[
    "show", "show_pending", "show_take", "ui_state", "measure_points", "palette", "classes", "guide", "new_ifc",
    "health", "sessions", "new_dxf", "open", "close", "close_all", "palette_add", "run_directions",
];

/// `read` or `write` (C18.7).
pub fn op_access(op: &str) -> &'static str {
    if WRITE_OPS.contains(&op) {
        "write"
    } else {
        "read"
    }
}

/// Whether a request changes something: a write op, except an edit that only tries (`dry_run`).
fn changes_something(op: &str, v: &Value) -> bool {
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
                _ => crate::exchange::set_foreground(&v),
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
        "new_ifc" | "new_dxf" => new_document(op, &v, false),
        "health" => Ok(json!({
            "api": API_LEVEL,
            "version": env!("CARGO_PKG_VERSION"),
            "sessions": api_session_count(),
            "max_sessions": MAX_API_SESSIONS,
        })),
        "sessions" => Ok(json!({"sessions": with_sessions(|m| {
            let mut items: Vec<(u64, Value)> = m.iter().filter(|(_, s)| s.api).map(|(i, s)| (*i, session_json(*i, s))).collect();
            items.sort_by_key(|x| x.0);
            items.into_iter().map(|x| x.1).collect::<Vec<_>>()
        })})),
        "open" => {
            with_named(&v, allow_path, false, |m, id, reused| {
                let mut out = m.get(&id).map(|s| session_json(id, s)).unwrap_or_else(|| json!({"session": id}));
                out["reused"] = json!(reused);
                Ok(out)
            })
        }
        "close" => {
            let id = parse_session(&v)?.ok_or_else(|| err("bad_args", "close needs \"session\""))?;
            with_sessions(|m| match m.get(&id) {
                Some(s) if may_close(s, read_only) => {
                    m.remove(&id);
                    Ok(json!({"closed": id}))
                }
                // the caller is done with it, the person is not
                Some(s) if s.screen && s.api => Ok(json!({"closed": null, "kept": id, "screen": true})),
                Some(s) if s.api => Err(crate::refusal::Refusal::new(
                    "forbidden",
                    "read_only_token",
                    format!("session {id} has edits that no file has, and this token only reads: it does not throw them away"),
                )
                .into()),
                _ => Err(err("no_session", format!("unknown session {id}"))),
            })
        }
        "close_all" => {
            let ids = |m: &std::collections::HashMap<u64, Session>, close: bool| {
                let mut ids: Vec<u64> = m.iter().filter(|(_, s)| s.api && may_close(s, read_only) == close).map(|(i, _)| *i).collect();
                ids.sort_unstable();
                ids
            };
            Ok(with_sessions(|m| {
                let (closed, kept) = (ids(m, true), ids(m, false));
                m.retain(|i, _| !closed.contains(i));
                json!({"closed": closed, "kept": kept})
            }))
        }
        _ => {
            // An op that exists nowhere is a bad request whatever else is missing (no file, no session): check it
            // first, so that `{"op":"nonsense"}` is `bad_args` and not `no_session`.
            if !API_OPS.contains(&op) {
                return Err(err("bad_args", format!("unknown op: {op}")));
            }
            if parse_session(&v)?.is_none() && (v.get("file").is_some() || v.get("path").is_some()) {
                // С23: the file is opened (or found) and the op runs under one hold of the session table
                return with_named(&v, allow_path, true, |m, id, _| {
                    let s = m.get_mut(&id).ok_or_else(|| err("no_session", format!("unknown session {id}")))?;
                    run_op(s, id, request, allow_path, false)
                });
            }
            let id = resolve_session(&v, allow_path)?;
            with_sessions(|m| {
                let s = m.get_mut(&id).ok_or_else(|| err("no_session", format!("unknown session {id}")))?;
                run_op(s, id, request, allow_path, false)
            })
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
        let run = |m: &mut std::collections::HashMap<u64, Session>, id: u64| -> Option<Vec<u8>> {
            let s = m.get_mut(&id)?;
            s.used = tick();
            match &s.doc {
                Doc::Ifc(d) => d.dispatch_bytes(request).ok(),
                Doc::Cad(d) => crate::api::dispatch_bytes(request, d).ok(),
            }
        };
        if parse_session(&v).ok()?.is_none() && (v.get("file").is_some() || v.get("path").is_some()) {
            // С23: found or opened, and drawn, under one hold of the table
            return with_named(&v, allow_path, true, |m, id, _| Ok(run(m, id))).ok().flatten();
        }
        let id = resolve_session(&v, allow_path).ok()?;
        with_sessions(|m| run(m, id))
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
