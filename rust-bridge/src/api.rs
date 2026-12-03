// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! JSON request/response dispatch (spec section 5.2): a single entry point
//! for every future caller — JNI (phase 2), loopback HTTP (phase 5), CLI.
//! NO knowledge of JNI/Android lives here so it stays testable on the host.
//!
//! Request:  {"op":"scene", "session":<u64>, ...}
//! Response: {"ok":true,"data":{...}} | {"ok":false,"error":{"code":"...","msg":"..."}}
use serde_json::{json, Value};

use super::scene_emit::build_scene;
use crate::render_scene::RenderScene;
use crate::view::{self, ApiErr, Health, Storey, ViewSource};

/// A drawing (DXF / DWG) seen through the renderer: lines and filled faces.
/// Built per request from the document; selectors, storeys and the mesh
/// verdict exist for IFC models only.
struct CadView {
    scene: RenderScene,
}

impl CadView {
    fn of(doc: &acadrust::document::CadDocument) -> CadView {
        CadView { scene: RenderScene::from_cad(&build_scene(doc)) }
    }
}

impl ViewSource for CadView {
    fn scene(&self) -> &RenderScene {
        &self.scene
    }
    fn storeys(&self) -> Vec<Storey> {
        Vec::new()
    }
    fn health(&self) -> Option<Health> {
        None
    }
    fn select_draws(&self, _selector: &str) -> Result<Vec<usize>, ApiErr> {
        Err((
            "not_supported_for_format".to_string(),
            "selectors work on IFC models, not on drawings".to_string(),
        ))
    }
    fn property_texts(&self, _path: &str) -> Result<Vec<Option<String>>, ApiErr> {
        Err((
            "not_supported_for_format".to_string(),
            "color_by property:... works on IFC models, not on drawings".to_string(),
        ))
    }
}

/// Dispatch one JSON request against `doc`. Returns the `data` payload of
/// the reply on success, or an `(code, msg)` error pair on failure. The
/// wrapping into `{"ok":...}` envelopes is done by the transport layer
/// (`cb_call` for JNI, the HTTP handler in phase 5) so this module stays
/// transport-agnostic.
pub fn dispatch(
    request: &str,
    session_id: u64,
    doc: &acadrust::document::CadDocument,
) -> Result<Value, (String, String)> {
    let v: Value = serde_json::from_str(request)
        .map_err(|e| ("bad_args".to_string(), e.to_string()))?;
    let op = v
        .get("op")
        .and_then(|x| x.as_str())
        .ok_or_else(|| ("bad_args".to_string(), "missing \"op\" field".to_string()))?;
    match op {
        "scene" => Ok(build_scene(doc).to_json()),
        "ping" => Ok(json!({"pong": true, "session": session_id})),
        // Phase 4 (spec 7.3): the reply JSON; the picture comes through dispatch_bytes.
        "view" => view::view(&CadView::of(doc), &v).map(|o| o.reply()),
        "view_set" => view::view_set(&CadView::of(doc), &v).map(|o| o.reply()),
        "mesh_buffers" => view::mesh_buffers(&CadView::of(doc), &v).map(|(meta, _)| meta),
        // Phase 3 operations that exist for IFC models only (spec 8.4: the
        // fixed code for "this op does not apply to this file kind").
        "info" | "tree" | "get" | "find" | "validate" | "mesh_report" | "glb" | "save" => Err((
            "not_supported_for_format".to_string(),
            format!("op {op} is available for IFC models, not for drawings"),
        )),
        _ => Err(("bad_args".to_string(), format!("unknown op: {op}"))),
    }
}

/// Binary operations on a drawing (`cb_call_bytes`): `view`, `view_set`,
/// `mesh_buffers`. Failure carries the reason, as for `dispatch`.
pub fn dispatch_bytes(
    request: &str,
    doc: &acadrust::document::CadDocument,
) -> Result<Vec<u8>, (String, String)> {
    let v: Value = serde_json::from_str(request)
        .map_err(|e| ("bad_args".to_string(), e.to_string()))?;
    match v.get("op").and_then(|x| x.as_str()) {
        Some("view") => view::view(&CadView::of(doc), &v).map(|o| o.bundle()),
        Some("view_set") => view::view_set(&CadView::of(doc), &v).map(|o| o.bundle()),
        Some("mesh_buffers") => view::mesh_buffers(&CadView::of(doc), &v).map(|(_, b)| b),
        Some(other) => Err(("bad_args".to_string(), format!("{other} does not return bytes"))),
        None => Err(("bad_args".to_string(), "missing \"op\" field".to_string())),
    }
}
