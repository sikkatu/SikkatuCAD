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
    units: Option<String>,
}

impl CadView {
    fn of(doc: &acadrust::document::CadDocument) -> CadView {
        let sc = build_scene(doc);
        CadView { scene: RenderScene::from_cad(&sc), units: sc.units.clone() }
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
    fn unit_label(&self) -> Option<String> {
        self.units.clone()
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

/// The scene of a drawing that no session keeps, ready for a question.
fn index(doc: &acadrust::document::CadDocument) -> crate::snap::PickIndex {
    crate::snap::PickIndex::build(build_scene(doc))
}

/// See [`view::mesh_bundle`].
pub(crate) fn mesh_bundle(doc: &acadrust::document::CadDocument, v: &Value, rev: u64) -> Result<Vec<u8>, ApiErr> {
    view::mesh_bundle(&CadView::of(doc), v, rev)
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
        // С30: `layout` asks for a paper layout instead of the model
        "scene" => match v.get("layout").and_then(|x| x.as_str()) {
            Some(name) => crate::layout::layout_scene(doc, name)
                .map(|(sc, own)| {
                    let mut out = sc.to_json();
                    out["layout"] = json!(name);
                    out["paper_handles"] = json!(own);
                    out
                })
                .map_err(|m| ("not_found".to_string(), m)),
            None => Ok(build_scene(doc).to_json()),
        },
        "layouts" => Ok(crate::layout::layouts_json(doc)),
        "ping" => Ok(json!({"pong": true, "session": session_id})),
        // Phase 4 (spec 7.3): the reply JSON; the picture comes through dispatch_bytes.
        "view" => view::view(&CadView::of(doc), &v).map(|o| o.reply()),
        "view_set" => view::view_set(&CadView::of(doc), &v).map(|o| o.reply()),
        "mesh_buffers" => view::mesh_buffers(&CadView::of(doc), &v).map(|(meta, _)| meta),
        "paint" => view::paint(&CadView::of(doc), &v),
        "color_options" => CadView::of(doc).color_options(),
        // Phase 5: reading ops that work on both kinds of file.
        "info" | "summary" => Ok(drawing_info(doc)),
        "bbox" => view::bbox_op(&CadView::of(doc), &v),
        "pick" => view::pick_op(&CadView::of(doc), &v),
        // Phase 6A: the properties of one entity, and the entities near a point in drawing units.
        "get" => crate::draw_ops::get(doc, &v),
        "pick_at" => crate::draw_ops::pick_at(doc, &v),
        "units_report" => Ok(units_report(doc)),
        // The blocks that can be inserted, and the length / perimeter / area of one entity.
        "blocks" => Ok(crate::draw_ops::blocks(doc)),
        // The linetypes a picker offers: the ones the drawing has and the standard ones it can get.
        "linetypes" => Ok(crate::linetypes::linetypes_op(doc)),
        // С25: the house sketch for Sikkatu: what it holds, its numbers and its findings
        "sketch" => Ok(crate::sketch::op_read(doc)),
        "measure" => crate::draw_ops::measure(doc, &v),
        "select" => crate::group::select(doc, &index(doc), &v),
        "find_text" => crate::words::find(doc, &index(doc), &v),
        "find_walls" => crate::find_walls::op(doc, &build_scene(doc), &v),
        "preview" => crate::modify::preview(doc, &index(doc), &v),
        // A sheet of a set: what is wrong with it; a title block: what its attributes are taken for
        "sheet_check" => Ok(crate::sheet::check::check(doc)),
        "stamp_about" => Ok(crate::sheet::own::Own::read(doc.clone())?.about()),
        "plot" => crate::plot::plot(doc, &index(doc), &v),
        "line_circles" => crate::line_circles::list(doc, &crate::line_circles::Rings::find(doc), &v),
        // Phase 3 operations that exist for IFC models only (spec 8.4: the
        // fixed code for "this op does not apply to this file kind").
        "tree" | "find" | "validate" | "mesh_report" | "glb" | "ports" | "trace" | "systems" | "mep_check" | "storeys"
        | "port_at" | "find_route" | "model_check" | "ids_check" | "clash" | "loads" | "results" | "penetrations" | "penetration_table" | "wall_elevations" | "stair_measure" | "section_bands" | "wall_sheets" | "plan_sheet" | "sheet_set" | "spaces_detect" | "rooms" | "quick_report" | "element_sizes" | "rebar_rule" | "takeoff" | "formwork" | "pours" | "rebar" | "rebar_check" | "rebar_schedule" | "site" | "site_answer" | "site_report" | "sun" | "grid_axes" | "standard_sets" => Err((
            "not_supported_for_format".to_string(),
            format!("op {op} is available for IFC models, not for drawings"),
        )),
        _ => Err(("bad_args".to_string(), format!("unknown op: {op}"))),
    }
}

/// The picture alone of a `view`: of the place of a note.
pub(crate) fn shot(doc: &acadrust::CadDocument, v: &Value) -> Option<Vec<u8>> {
    view::view(&CadView::of(doc), v).ok().map(|o| o.png)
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

/// Metres in one drawing unit (`$INSUNITS` name from `scene_emit::ins_units_name`), when the unit is a length.
pub(crate) fn unit_to_metre(name: &str) -> Option<f64> {
    let n = name.to_ascii_lowercase();
    Some(match n.as_str() {
        "millimeters" | "millimetres" | "millimeter" => 0.001,
        "centimeters" | "centimetres" | "centimeter" => 0.01,
        "meters" | "metres" | "meter" => 1.0,
        "kilometers" | "kilometres" | "kilometer" => 1000.0,
        "inches" | "inch" => 0.0254,
        "feet" | "foot" => 0.3048,
        "yards" | "yard" => 0.9144,
        "miles" | "mile" => 1609.344,
        "decimeters" | "decimetres" => 0.1,
        "dekameters" | "decameters" => 10.0,
        "hectometers" => 100.0,
        "microinches" => 0.0254e-6,
        "mils" => 0.0254e-3,
        _ => return None,
    })
}

/// `info` of a drawing: what is in it, in the shape of the IFC `info` where the notions match.
fn drawing_info(doc: &acadrust::document::CadDocument) -> Value {
    let sc = build_scene(doc);
    let mut counts: Vec<(&String, &usize)> = sc.counts.iter().collect();
    counts.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let mut unsupported: Vec<(&String, &usize)> = sc.unsupported.iter().collect();
    unsupported.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    json!({
        "format": "drawing",
        "dwg_version": format!("{:?}", doc.version),
        "units": sc.units,
        "layers": sc.layers.iter().map(|l| l.to_json()).collect::<Vec<_>>(),
        "classes": counts.into_iter().map(|(c, n)| json!({"class": c, "count": n})).collect::<Vec<_>>(),
        "unsupported": unsupported.into_iter().map(|(c, n)| json!({"class": c, "count": n})).collect::<Vec<_>>(),
        "bounds": sc.bounds.to_vec(),
        "declared_bounds": sc.declared_bounds,
        "view_bounds": sc.view_bounds,
        "truncated": sc.truncated,
        "warnings": sc.warnings,
    })
}

/// `units_report` of a drawing: the declared unit, the extents and what they mean in metres. Verdicts:
/// `ok`, `no_units` (the file declares none), `suspect_units` (the real drawing, without far objects, is smaller
/// than 1 cm or larger than 100 km in metres: a part drawing and a site plan are both fine), `no_geometry`.
fn units_report(doc: &acadrust::document::CadDocument) -> Value {
    let sc = build_scene(doc);
    let rs = RenderScene::from_cad(&sc);
    let full = rs.bbox;
    if full.is_empty() {
        return json!({"units": sc.units, "verdict": "no_geometry"});
    }
    let all: Vec<usize> = (0..rs.draws.len()).collect();
    let core = rs.bulk_bbox(&all, &full);
    let used = core.unwrap_or(full);
    let ext = |b: &crate::raster::camera::BBox| [b.hi[0] - b.lo[0], b.hi[1] - b.lo[1], b.hi[2] - b.lo[2]];
    let to_m = sc.units.as_deref().and_then(unit_to_metre);
    let verdict = match (&sc.units, to_m) {
        (None, _) | (Some(_), None) => "no_units",
        (Some(_), Some(k)) => {
            let e = ext(&used);
            let m = e[0].max(e[1]) * k;
            if !(0.01..=100_000.0).contains(&m) {
                "suspect_units"
            } else {
                "ok"
            }
        }
    };
    let e_used = ext(&used);
    json!({
        "units": sc.units,
        "to_metre": to_m,
        "extent": ext(&full),
        "core_extent": core.map(|c| ext(&c)),
        "extent_m": to_m.map(|k| [e_used[0] * k, e_used[1] * k, e_used[2] * k]),
        "verdict": verdict,
        "hint": match verdict {
            "no_units" => "the file declares no length unit ($INSUNITS 0): the numbers cannot be turned into metres",
            "suspect_units" => "the drawing is smaller than 1 cm or larger than 100 km in its declared unit: the unit is probably wrong",
            _ => "",
        },
    })
}
