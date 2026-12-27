// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C-ABI bridge between Kotlin (Android) and the acadrust CAD library.
//! Session-based: open once, extract texts, apply edits, save as DXF or DWG.
pub mod aci;
mod acis;
mod around;
mod pdf_read;
mod find_walls;
mod attribs;
mod cad_read;
mod cad_write;
mod compare;
mod curve;
pub mod dim_build;
pub mod exchange;
pub mod fill;
pub mod font;
pub mod hatch_build;
pub mod glb;
pub mod ifc_doc;
pub mod lengths;
#[cfg(feature = "android")]
mod jni_api;
pub mod raster;
pub mod refusal;
pub mod render_scene;
pub mod scale;
pub mod scene;
pub mod scene_build;
pub mod scene_emit;
mod scene_more;
mod tolerance_build;
pub mod sha256;
pub mod table_build;
pub mod text_layout;
pub mod sketch;
mod sketch_edit;
pub mod layout;
pub mod view;
mod plan_sheet;
mod sheet;
mod bar_sheet;
mod exact;
pub mod wall_sheet;
mod note_parts;
mod bcf3;
pub mod notes;
mod corner;
mod cutting;
mod dim_new;
mod modify;
mod outline;
mod parallel;
mod pdf;
mod plane_curves;
mod plot;
// Phase 5: the one global entry (sessions by name, HTTP-style status) that the CLI, Intent and HTTP transports use.
pub mod api_global;
mod backup;
mod beside;
mod drawing;
mod edit;
mod draw_ops;
mod group;
mod line_circles;
mod linetypes;
mod sessions;
mod snap;
mod stretch;
mod words;
// requirements of a client (IDS): the reader of XML, its patterns and the file itself
mod ids;
mod layer;
mod loads;
mod results;
mod site;
mod solids;
mod xml;
mod xsd_regex;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use acadrust::document::CadDocument;
use acadrust::entities::EntityType;
use acadrust::types::Vector3;
use acadrust::io::dwg::DwgWriter;
use acadrust::io::dxf::DxfWriter;

use drawing::Drawing;
use sessions::{Doc, Facts, Session, Slot, NOT_A_DRAWING};

/// (length, mtime in ms) of a file; `(0, 0)` when it cannot be read.
fn file_stamp(path: &str) -> (u64, u128) {
    match std::fs::metadata(path) {
        Ok(m) => {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis())
                .unwrap_or(0);
            (m.len(), t)
        }
        Err(_) => (0, 0),
    }
}

/// The document of a session of the caller, as it is now.
fn doc_of(session_id: u64) -> Result<Doc, String> {
    sessions::find(session_id).map(|s| s.doc().0).ok_or_else(|| "no session".to_string())
}

fn drawing_of(session_id: u64) -> Result<Drawing, String> {
    match doc_of(session_id)? {
        Doc::Cad(d) => Ok(d),
        Doc::Ifc(_) => Err(NOT_A_DRAWING.to_string()),
    }
}

fn cstr_to_string(p: *const c_char) -> Result<String, String> {
    if p.is_null() {
        return Err("null path".into());
    }
    unsafe { CStr::from_ptr(p) }
        .to_str()
        .map(|s| s.to_string())
        .map_err(|e| e.to_string())
}

/// JSON error envelope for `cb_call` (spec 5.2): input errors must still
/// speak JSON so the HTTP layer of phase 5 can parse every reply (A3).
fn err_envelope(code: &str, msg: &str) -> *mut c_char {
    let json = serde_json::json!({"ok": false, "error": {"code": code, "msg": msg}}).to_string();
    c_string(json)
}
/// 1.3.5 (А2): a string for the C side. A NUL byte inside (a broken file can put one into the text of an error)
/// becomes a space: `CString::new` would refuse it, and a panic inside `extern "C"` ends the process.
pub(crate) fn c_string(s: String) -> *mut c_char {
    CString::new(s.replace('\0', " ")).unwrap_or_default().into_raw()
}

fn make_err(msg: &str) -> *mut c_char {
    c_string(format!("ERR:{msg}"))
}

/// Release a string previously returned by the bridge.
#[no_mangle]
// The pointer comes from `c_string` of this library (the contract of every `cb_*`), so it is ours to free.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn cb_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        unsafe { drop(CString::from_raw(ptr)); }
    }
}

/// D0: some Windows tools save text DXF with a UTF-8 BOM or as UTF-16. acadrust
/// takes `"\u{FEFF}  0"` for a broken group code and cannot read UTF-16 at all,
/// while the old Kotlin parser accepted both. Normalise to BOM-less UTF-8 before
/// parsing; everything else (plain text DXF, binary DXF) passes through untouched.
pub(crate) fn normalize_dxf_bytes(bytes: Vec<u8>) -> Vec<u8> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return bytes[3..].to_vec();
    }
    let le = bytes.starts_with(&[0xFF, 0xFE]);
    let be = bytes.starts_with(&[0xFE, 0xFF]);
    if le || be {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return String::from_utf16_lossy(&units).into_bytes();
    }
    bytes
}

/// Open a CAD file. `path` is a UTF-8 filesystem path.
/// Returns session id (>0) as decimal string, or "ERR:...".
#[no_mangle]
pub extern "C" fn cb_open(path: *const c_char) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        let path = cstr_to_string(path)?;
        open_path(&path).map(|id| id.to_string())
    }));
    match result {
        Ok(Ok(id)) => c_string(id),
        Ok(Err(msg)) => make_err(&msg),
        Err(_) => make_err("panic in cb_open"),
    }
}

/// Parse a DWG or DXF from memory (what `open_path` does for a drawing; `edit.rs` reads a saved file back with it).
pub(crate) fn read_cad_bytes(bytes: Vec<u8>, is_dwg: bool) -> Result<CadDocument, String> {
    cad_read::read(bytes, is_dwg)
}

/// The body of `cb_open` as a Rust function (the global API uses it too): read, recognise by content, register.
pub(crate) fn open_path(path: &str) -> Result<u64, String> {
    Ok(sessions::put_in(Slot::new(read_session(path)?, Facts::default())).id)
}

/// Reads and parses a file into a session that is not yet in the table.
pub(crate) fn read_session(path: &str) -> Result<Session, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read: {e}"))?;
    let stamp = file_stamp(path);
    // 6.3: the format is decided by content, not by file name. ISO-10303-21
    // in the first bytes = IFC (STEP); "AC" = DWG; anything else = DXF.
    if let Some(why) = ifc_doc::unsupported_ifc_container(&bytes) {
        return Err(why.to_string());
    }
    let source = Some((sha256::hex_of(&bytes), bytes.len() as u64));
    let bytes = if bytes.starts_with(b"PK\x03\x04") { ifc_doc::unpacked(&bytes)? } else { bytes };
    let is_ifc = ifc_doc::looks_like_ifc(&bytes);
    let is_dwg = !is_ifc && bytes.len() >= 6 && &bytes[..2] == b"AC";
    let doc = if is_ifc {
        Doc::Ifc(Arc::new(ifc_doc::IfcDoc::open(bytes)?))
    } else {
        Doc::Cad(Drawing::new(read_cad_bytes(bytes, is_dwg)?))
    };
    let source_format = if is_ifc {
        "ifc"
    } else if is_dwg {
        "dwg"
    } else {
        "dxf"
    };
    let path = path.to_string();
    // the passport next to the file, when it describes exactly these bytes, carries the chain of edits on
    let mut edit = edit::EditState::default();
    if let Some((hash, _)) = &source {
        edit.prior = edit::read_prior(&path, hash);
    }
    Ok(Session { doc, source_format, path, stamp, edit, source })
}

#[no_mangle]
pub extern "C" fn cb_close(session_id: u64) {
    let _ = catch_unwind(AssertUnwindSafe(|| sessions::close(session_id)));
}

#[no_mangle]
pub extern "C" fn cb_source_format(session_id: u64) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        sessions::find(session_id).map(|s| s.source_format.to_string()).ok_or_else(|| "no session".to_string())
    }));
    match result {
        Ok(Ok(s)) => c_string(s),
        Ok(Err(msg)) => make_err(&msg),
        Err(_) => make_err("panic"),
    }
}

/// Extract all text-bearing entities as a JSON array:
/// [{"id":"<handle>","type":"TEXT|MTEXT|ATTRIB|ATTDEF","text":"...","layer":"...","block":"..."}]
#[no_mangle]
pub extern "C" fn cb_extract_texts(session_id: u64) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        let drawing = drawing_of(session_id)?;
        let mut out: Vec<serde_json::Value> = Vec::new();
        for entity in drawing.doc().entities() {
            let (kind, text) = match entity {
                EntityType::Text(t) => ("TEXT", Some(t.value.clone())),
                EntityType::MText(t) => ("MTEXT", Some(t.value.clone())),
                EntityType::AttributeEntity(a) => ("ATTRIB", Some(a.value.clone())),
                EntityType::AttributeDefinition(a) => ("ATTDEF", Some(a.default_value.clone())),
                _ => continue,
            };
            let text = match text {
                Some(t) if !t.is_empty() => t,
                _ => continue,
            };
            let handle = entity.common().handle;
            let layer = entity.common().layer.clone();
            out.push(serde_json::json!({
                "id": format!("{}", handle),
                "type": kind,
                "text": text,
                "layer": layer,
            }));
        }
        serde_json::to_string(&out).map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(json)) => c_string(json),
        Ok(Err(msg)) => make_err(&msg),
        Err(_) => make_err("panic in cb_extract_texts"),
    }
}

/// Puts texts into a drawing: `texts` maps the id of a text, as `cb_extract_texts` names it (the handle), to its new
/// words. Returns how many entities changed and how many had these words already.
pub(crate) fn put_texts(doc: &mut CadDocument, texts: &HashMap<String, String>) -> (usize, usize) {
    let (mut changed, mut same) = (0usize, 0usize);
    for entity in doc.entities_mut() {
        let handle_key = format!("{}", entity.common().handle);
        let Some(new_text) = texts.get(&handle_key) else { continue };
        let place = match entity {
            EntityType::Text(t) => &mut t.value,
            EntityType::MText(t) => &mut t.value,
            EntityType::AttributeEntity(a) => &mut a.value,
            EntityType::AttributeDefinition(a) => &mut a.default_value,
            _ => continue,
        };
        if place == new_text {
            same += 1;
        } else {
            place.clone_from(new_text);
            changed += 1;
        }
    }
    (changed, same)
}

/// The texts of a request, `[{"id":"...","text":"..."}, ...]`, by id; entries without an id are left out.
pub(crate) fn texts_by_id(list: &[serde_json::Value]) -> HashMap<String, String> {
    let word = |e: &serde_json::Value, key: &str| e.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
    list.iter().map(|e| (word(e, "id"), word(e, "text"))).filter(|(id, _)| !id.is_empty()).collect()
}

/// Apply text edits from a JSON array: [{"id":"<handle>","text":"..."}, ...]
/// Returns "OK:<n>" where n = number of entities actually modified.
#[no_mangle]
pub extern "C" fn cb_apply_texts(session_id: u64, json: *const c_char) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        let json = cstr_to_string(json)?;
        let edits: Vec<serde_json::Value> =
            serde_json::from_str(&json).map_err(|e| format!("json: {e}"))?;
        let map = texts_by_id(&edits);
        let slot = sessions::find(session_id).ok_or_else(|| "no session".to_string())?;
        slot.change(|s| {
            let was = s.doc.clone();
            edit::guarded(|| s.drawing_mut().map(|d| put_texts(d, &map).0).map_err(|m| ("internal".to_string(), m)))
                .map(|changed| format!("OK:{changed}"))
                .map_err(|e| {
                    s.doc = was;
                    e.1
                })
        })
    }));
    match result {
        Ok(Ok(s)) => c_string(s),
        Ok(Err(msg)) => make_err(&msg),
        Err(_) => make_err("panic in cb_apply_texts"),
    }
}

/// Save the document as DXF. Returns "OK" or "ERR:...".
#[no_mangle]
pub extern "C" fn cb_save_dxf(session_id: u64, path: *const c_char) -> *mut c_char {
    save_impl(session_id, path, false)
}

/// Save the document as DWG. Returns "OK" or "ERR:...".
#[no_mangle]
pub extern "C" fn cb_save_dwg(session_id: u64, path: *const c_char) -> *mut c_char {
    save_impl(session_id, path, true)
}

/// Нормализация блоков: содержимое блока сдвигается на -base_point, base_point -> (0,0,0).
/// В исходных DWG (экспорт Archicad) содержимое блоков хранится в мировых координатах,
/// а DXF-писатель acadrust в любом случае пишет базовую точку как (0,0) — поэтому без
/// нормализации в сохранённых файлах геометрия блоков сдвигается. После нормализации
/// формула "insert + R*S*(p - base)" даёт корректные мировые координаты для любого
/// просмотрщика (и для парсера приложения, и для AutoCAD).
fn normalize_blocks(doc: &mut CadDocument) {
    let mut jobs: Vec<(Vec<u64>, Vector3)> = Vec::new();
    for br in doc.block_records.iter() {
        if br.name.starts_with("*Model_Space") || br.name.starts_with("*Paper_Space") {
            continue;
        }
        let base = br.base_point;
        if base.x.abs() < 1e-9 && base.y.abs() < 1e-9 && base.z.abs() < 1e-9 {
            continue;
        }
        jobs.push((br.entity_handles.iter().map(|h| h.value()).collect(), base));
    }
    if jobs.is_empty() {
        return;
    }
    // the library keeps the base point twice, in the record and in the BLOCK entity, and its R12 writer takes the second
    // one: both go to zero, or the block would be moved once more
    let mut begins = Vec::new();
    for br in doc.block_records.iter_mut() {
        if br.name.starts_with("*Model_Space") || br.name.starts_with("*Paper_Space") {
            continue;
        }
        if br.base_point != Vector3::ZERO {
            begins.push(br.block_entity_handle);
        }
        br.base_point = Vector3::ZERO;
    }
    for h in begins {
        if let Some(EntityType::Block(b)) = doc.get_entity_mut(h) {
            b.base_point = Vector3::ZERO;
        }
    }
    for (handles, base) in jobs {
        let offset = Vector3::new(-base.x, -base.y, -base.z);
        for raw in handles {
            let h = acadrust::types::Handle::from(raw);
            if let Some(e) = doc.get_entity_mut(h) {
                e.as_entity_mut().translate(offset);
            }
        }
    }
}
/// 1.3.5 (А1): every record of the tables gets a handle of its own before the drawing is written. The DXF writer of
/// `acadrust` gives a spare handle to LAYER records only; any other record made without one (an APPID, a LTYPE ...)
/// would be written with handle 0, and strict readers (ezdxf) refuse such a file. Handles that are there stay.
pub(crate) fn assign_missing_handles(doc: &mut CadDocument) {
    use acadrust::tables::TableEntry;
    fn missing<T: TableEntry>(t: &acadrust::tables::Table<T>) -> usize {
        t.iter().filter(|e| e.handle().value() == 0).count()
    }
    fn fill<T: TableEntry>(t: &mut acadrust::tables::Table<T>, spare: &mut Vec<acadrust::types::Handle>) {
        for e in t.iter_mut().filter(|e| e.handle().value() == 0) {
            if let Some(h) = spare.pop() {
                e.set_handle(h);
            }
        }
    }
    let ends = doc.block_records.iter().map(|b| usize::from(b.block_entity_handle.value() == 0) + usize::from(b.block_end_handle.value() == 0)).sum::<usize>();
    let n = missing(&doc.line_types)
        + missing(&doc.layers)
        + missing(&doc.text_styles)
        + missing(&doc.app_ids)
        + missing(&doc.dim_styles)
        + missing(&doc.ucss)
        + missing(&doc.views)
        + missing(&doc.vports)
        + missing(&doc.block_records)
        + ends;
    if n == 0 {
        return;
    }
    let mut spare: Vec<acadrust::types::Handle> = (0..n).map(|_| doc.allocate_handle()).collect();
    spare.reverse(); // the first record gets the lowest
    fill(&mut doc.line_types, &mut spare);
    fill(&mut doc.layers, &mut spare);
    fill(&mut doc.text_styles, &mut spare);
    fill(&mut doc.app_ids, &mut spare);
    fill(&mut doc.dim_styles, &mut spare);
    fill(&mut doc.ucss, &mut spare);
    fill(&mut doc.views, &mut spare);
    fill(&mut doc.vports, &mut spare);
    fill(&mut doc.block_records, &mut spare);
    for b in doc.block_records.iter_mut() {
        if b.block_entity_handle.value() == 0 {
            if let Some(h) = spare.pop() {
                b.block_entity_handle = h;
            }
        }
        if b.block_end_handle.value() == 0 {
            if let Some(h) = spare.pop() {
                b.block_end_handle = h;
            }
        }
    }
}

/// Write a drawing as DXF or DWG (what `cb_save_*` and the API ops `save_as_*` do).
pub(crate) fn save_drawing(doc: &mut CadDocument, path: &str, as_dwg: bool) -> Result<(), String> {
    // a program that draws a dimension only from its block shows ours too
    dim_build::add_blocks(doc);
    normalize_blocks(doc);
    assign_missing_handles(doc);
    let doc = cad_write::fit(doc, as_dwg);
    if as_dwg {
        DwgWriter::write_to_file(path, &doc).map_err(|e| format!("dwg write: {e}"))
    } else {
        DxfWriter::new(&doc).write_to_file(path).map_err(|e| format!("dxf write: {e}"))
    }
}

fn save_impl(session_id: u64, path: *const c_char, as_dwg: bool) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        let path = cstr_to_string(path)?;
        let mut doc = drawing_of(session_id)?.doc().clone();
        let _one = sessions::lock(&sessions::WRITING);
        save_drawing(&mut doc, &path, as_dwg)?;
        Ok("OK".to_string())
    }));
    match result {
        Ok(Ok(s)) => c_string(s),
        Ok(Err(msg)) => make_err(&msg),
        Err(_) => make_err("panic in save"),
    }
}

/// DEBUG: dump all entities of a session as a JSON array (serde).
#[no_mangle]
pub extern "C" fn cb_probe_dump(session_id: u64) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        let drawing = drawing_of(session_id)?;
        let items: Vec<serde_json::Value> = drawing
            .doc()
            .entities()
            .map(|e| {
                let mut v = serde_json::to_value(e).unwrap_or(serde_json::Value::Null);
                if let serde_json::Value::Object(ref mut m) = v {
                    let tag = format!("{:?}", std::mem::discriminant(e));
                    m.insert("__type".into(), serde_json::Value::String(type_name_of(e)));
                    let _ = tag;
                }
                v
            })
            .collect();
        serde_json::to_string(&items).map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(json)) => c_string(json),
        Ok(Err(msg)) => make_err(&msg),
        Err(_) => make_err("panic in cb_probe_dump"),
    }
}
fn type_name_of(e: &EntityType) -> String {
    match e {
        EntityType::Text(_) => "TEXT".into(),
        EntityType::MText(_) => "MTEXT".into(),
        EntityType::AttributeEntity(_) => "ATTRIB".into(),
        EntityType::AttributeDefinition(_) => "ATTDEF".into(),
        EntityType::Insert(_) => "INSERT".into(),
        EntityType::Line(_) => "LINE".into(),
        EntityType::Circle(_) => "CIRCLE".into(),
        EntityType::Arc(_) => "ARC".into(),
        _ => "OTHER".into(),
    }
}
pub mod scene_src;

// Spec 5.2: single JSON-based entry point for every future caller (JNI now,
// HTTP/CLI later). ByteBuf carries arbitrary binary payloads (PNG/GLB) out.
pub mod api;

/// Opaque binary buffer returned by `cb_call_bytes` (WRITE-ONLY for callers):
/// `{ptr,len}` pair; free via `cb_free_bytes`.
#[repr(C)]
pub struct ByteBuf {
    pub ptr: *mut u8,
    pub len: usize,
}

impl ByteBuf {
    fn from_vec(v: Vec<u8>) -> Self {
        let boxed = v.into_boxed_slice();
        let len = boxed.len();
        let ptr = Box::into_raw(boxed) as *mut u8;
        ByteBuf { ptr, len }
    }
}

#[no_mangle]
pub extern "C" fn cb_free_bytes(buf: ByteBuf) {
    if buf.ptr.is_null() || buf.len == 0 {
        return;
    }
    unsafe {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.len));
    }
}

/// One request on a session of the caller. Session 0 is "none yet": `new_dxf` and `new_ifc` make a document for the app's
/// own screen ([`api_global::new_for_screen`]).
#[no_mangle]
pub extern "C" fn cb_call(session_id: u64, request: *const c_char) -> *mut c_char {
    let req = match cstr_to_string(request) {
        Ok(s) => s,
        Err(msg) => return err_envelope("bad_args", &msg),
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        if session_id == 0 {
            return api_global::new_for_screen(&req);
        }
        let slot = sessions::find(session_id).ok_or_else(|| ("no_session".to_string(), format!("unknown session {session_id}")))?;
        // JNI and cadtool are trusted callers: absolute `path` in save ops is allowed here. The transports for
        // agents come through `cb_api_call*`, so a session that is shared here is one of the app's own screen.
        api_global::run_op(&slot, &req, true, true)
    }));
    // Response envelope (spec 5.2): {"ok":true,"data":...} or
    // {"ok":false,"error":{"code","msg"}}, one JSON string either way.
    let json = match result {
        Ok(Ok(data)) => serde_json::json!({"ok": true, "data": data}).to_string(),
        Ok(Err((code, msg))) => {
            serde_json::json!({"ok": false, "error": api_global::error_object(&code, &msg)}).to_string()
        }
        Err(_) => {
            serde_json::json!({"ok": false, "error": {"code": "internal", "msg": "panic in cb_call"}})
                .to_string()
        }
    };
    c_string(json)
}

#[no_mangle]
pub extern "C" fn cb_call_bytes(session_id: u64, request: *const c_char) -> ByteBuf {
    // Binary ops: `glb` on an IFC session (phase 3); `view`, `view_set` and
    // `mesh_buffers` on both kinds of document (phase 4).
    // Failure is a zero-length buffer; the reason is what the same request
    // returns through `cb_call` (JSON errors always go through cb_call).
    let Ok(req) = cstr_to_string(request) else {
        return ByteBuf::from_vec(Vec::new());
    };
    let bytes = catch_unwind(AssertUnwindSafe(|| {
        sessions::find(session_id).and_then(|slot| api_global::run_bytes(&slot, &req)).unwrap_or_default()
    }))
    .unwrap_or_default();
    ByteBuf::from_vec(bytes)
}
