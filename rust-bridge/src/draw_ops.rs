// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Phase 6A (supreme spec 9A.3), the drawing half: what a person needs to draw and to correct a DXF / DWG on a
//! screen, in the same `edit` vocabulary the agent uses.
//!
//! Edit actions (all run in `edit.rs`, so each is one undo step and may sit in an `edit_batch`):
//!  - `add`        create an entity: LINE, CIRCLE, ARC, LWPOLYLINE, RECT, POLYGON, ELLIPSE, TEXT, MTEXT, POINT, DIMENSION,
//!                 LEADER (an arrow, a path and an optional note) and INSERT (a block that the drawing has)
//!  - `make_block` turn entities into a block and put one reference of it where they were
//!  - `set_geom`   change the geometry of LINE, CIRCLE, ARC, LWPOLYLINE (vertices), TEXT, MTEXT, POINT, ELLIPSE
//!  - `clone`      copy by an offset (`count` copies make a row); a copy never inherits the SKT GUID
//!  - `mirror`     mirror about a line, keeping the original or not
//!  - `explode`    replace a polyline / INSERT / dimension ... by the parts it is made of
//!  - `set_linetype`, `set_lineweight`, `add_layer`, `set_layer_props`, `delete_layer`
//! Reading ops (no session state): `get` (the properties of one entity, the numbers behind the edit forms),
//! `pick_at` (the entities near a point, nearest first, in drawing units), `blocks` (the blocks a drawing has) and
//! `measure` (length, perimeter and area of one entity, in drawing units and in square units).
//!
//! Angles are degrees, counter-clockwise, in the request and the reply; the library keeps radians.
use acadrust::document::CadDocument;
use acadrust::entities::{
    Arc, AttachmentPoint, Circle, Dimension, DimensionAligned, DimensionLinear, Ellipse, EntityType, Insert, Leader,
    LeaderCreationType, Line, LwPolyline, LwVertex, MText, Point, Text,
};
use acadrust::tables::Layer;
use acadrust::types::{Color, Handle, LineWeight, Vector2, Vector3};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use serde_json::{json, Map, Value};

use crate::ifc_doc::ApiErr;
use crate::scene::{Meta, Prim, Scene};
use crate::scene_build::guid_from_xdata;

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

fn bad(msg: impl Into<String>) -> ApiErr {
    err("bad_args", msg)
}

fn not_supported(msg: impl Into<String>) -> ApiErr {
    err("not_supported_for_format", msg)
}

/// Largest number of copies one `clone` makes.
pub const MAX_COPIES: usize = 500;
/// Most vertices of an added polyline, sides of a polygon.
pub const MAX_VERTICES: usize = 10_000;

// ---------------------------------------------------------------------------------------------- numbers

fn finite(v: &Value, what: &str) -> Result<f64, ApiErr> {
    match v.as_f64() {
        Some(x) if x.is_finite() => Ok(x),
        _ => Err(bad(format!("{what} must be a finite number"))),
    }
}

fn num(p: &Value, key: &str) -> Result<Option<f64>, ApiErr> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => finite(v, &format!("\"{key}\"")).map(Some),
    }
}

fn need_num(p: &Value, key: &str) -> Result<f64, ApiErr> {
    num(p, key)?.ok_or_else(|| bad(format!("params need \"{key}\" (a number)")))
}

fn positive(p: &Value, key: &str) -> Result<f64, ApiErr> {
    let x = need_num(p, key)?;
    if x <= 0.0 {
        return Err(bad(format!("\"{key}\" must be greater than zero")));
    }
    Ok(x)
}

/// `[x, y]` or `[x, y, z]`.
fn point_of(v: &Value, what: &str) -> Result<Vector3, ApiErr> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 2 || a.len() == 3)
        .ok_or_else(|| bad(format!("{what} is [x, y] or [x, y, z]")))?;
    let c: Result<Vec<f64>, ApiErr> = a.iter().map(|x| finite(x, what)).collect();
    let c = c?;
    Ok(Vector3::new(c[0], c[1], c.get(2).copied().unwrap_or(0.0)))
}

fn point(p: &Value, key: &str) -> Result<Option<Vector3>, ApiErr> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => point_of(v, &format!("\"{key}\"")).map(Some),
    }
}

fn need_point(p: &Value, key: &str) -> Result<Vector3, ApiErr> {
    point(p, key)?.ok_or_else(|| bad(format!("params need \"{key}\": [x, y]")))
}

fn same_xy(a: Vector3, b: Vector3) -> bool {
    (a.x - b.x).abs() < 1e-12 && (a.y - b.y).abs() < 1e-12 && (a.z - b.z).abs() < 1e-12
}

fn is_up(n: Vector3) -> bool {
    n.x.abs() < 1e-9 && n.y.abs() < 1e-9 && n.z > 0.0
}

fn key_of(h: Handle) -> String {
    format!("{:X}", h.value())
}

pub(crate) fn parse_handle(text: &str) -> Result<Handle, ApiErr> {
    let t = text.trim().trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(t, 16)
        .map(Handle::from)
        .map_err(|_| bad(format!("{text} is not a handle (hexadecimal, as in the scene)")))
}

// ---------------------------------------------------------------------------------------------- colour

/// `{"aci": 0..256}` or `{"rgb": [r, g, b]}`; `None` when neither key is there.
pub(crate) fn color_of(p: &Value) -> Result<Option<Color>, ApiErr> {
    if let Some(i) = p.get("aci").and_then(|x| x.as_i64()) {
        if !(0..=256).contains(&i) {
            return Err(bad("\"aci\" is 0..256 (0 = by block, 256 = by layer)"));
        }
        return Ok(Some(Color::from_index(i as i16)));
    }
    if let Some(rgb) = p.get("rgb").and_then(|x| x.as_array()) {
        let c: Vec<i64> = rgb.iter().filter_map(|x| x.as_i64()).collect();
        if c.len() != 3 || c.iter().any(|x| !(0..=255).contains(x)) {
            return Err(bad("\"rgb\" is [r, g, b], each 0..255"));
        }
        return Ok(Some(Color::Rgb { r: c[0] as u8, g: c[1] as u8, b: c[2] as u8 }));
    }
    Ok(None)
}

pub(crate) fn color_json(c: &Color) -> Value {
    match c {
        Color::ByLayer => json!({"aci": 256}),
        Color::ByBlock => json!({"aci": 0}),
        Color::None => json!({"aci": 257}),
        Color::Index(i) => json!({"aci": i}),
        Color::Rgb { r, g, b } => json!({"rgb": [r, g, b]}),
    }
}

// ----------------------------------------------------------------------------------------------- layers

fn ensure_layer(doc: &mut CadDocument, name: &str) -> Result<bool, ApiErr> {
    if name.is_empty() || name.len() > 255 || name.chars().any(|c| "<>/\\\":;?*|=`".contains(c)) {
        return Err(bad(format!("{name:?} is not a layer name (no < > / \\ \" : ; ? * | = `)")));
    }
    if doc.layers.contains(name) {
        return Ok(false);
    }
    doc.layers
        .add(Layer::new(name))
        .map_err(|m| err("edit_failed", format!("cannot create layer {name}: {m}")))?;
    Ok(true)
}

fn layer_in_use(doc: &CadDocument, name: &str) -> usize {
    doc.entities().filter(|e| e.as_entity().layer() == name).count()
}

/// `add_layer`: `{name, aci|rgb?, linetype?, lineweight?}`.
pub(crate) fn add_layer(doc: &mut CadDocument, p: &Value) -> Result<Map<String, Value>, ApiErr> {
    let name = p.get("name").and_then(|x| x.as_str()).ok_or_else(|| bad("params need \"name\""))?;
    if doc.layers.contains(name) {
        return Err(bad(format!("layer {name} exists already")));
    }
    ensure_layer(doc, name)?;
    let mut info = Map::new();
    info.insert("layer".into(), json!(name));
    set_layer_fields(doc, name, p, &mut info)?;
    Ok(info)
}

fn set_layer_fields(doc: &mut CadDocument, name: &str, p: &Value, info: &mut Map<String, Value>) -> Result<(), ApiErr> {
    let color = color_of(p)?;
    let lw = match p.get("lineweight") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let i = v.as_i64().filter(|i| (-3..=211).contains(i)).ok_or_else(|| {
                bad("\"lineweight\" is in 1/100 mm (0..211), or -1 by layer, -2 by block, -3 default")
            })?;
            Some(LineWeight::from_value(i as i16))
        }
    };
    let ltype = match p.get("linetype") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let s = v.as_str().filter(|s| !s.is_empty()).ok_or_else(|| bad("\"linetype\" is a name"))?;
            Some(crate::linetypes::ensure_linetype(doc, s)?)
        }
    };
    let flag = |k: &str| -> Result<Option<bool>, ApiErr> {
        match p.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v.as_bool().map(Some).ok_or_else(|| bad(format!("\"{k}\" is true or false"))),
        }
    };
    let (visible, frozen, locked) = (flag("visible")?, flag("frozen")?, flag("locked")?);
    let layer = doc
        .layers
        .get_mut(name)
        .ok_or_else(|| err("not_found", format!("no layer {name}")))?;
    if let Some(c) = color {
        layer.color = c;
    }
    if let Some(w) = lw {
        layer.line_weight = w;
    }
    if let Some(l) = ltype {
        layer.line_type = l;
    }
    match visible {
        Some(true) => layer.turn_on(),
        Some(false) => layer.turn_off(),
        None => {}
    }
    match frozen {
        Some(true) => layer.freeze(),
        Some(false) => layer.thaw(),
        None => {}
    }
    match locked {
        Some(true) => layer.lock(),
        Some(false) => layer.unlock(),
        None => {}
    }
    info.insert("off".into(), json!(layer.is_off()));
    info.insert("frozen".into(), json!(layer.is_frozen()));
    info.insert("locked".into(), json!(layer.is_locked()));
    Ok(())
}

/// `set_layer_props`: `{name, new_name?, visible?, frozen?, locked?, aci|rgb?, linetype?, lineweight?}`.
pub(crate) fn set_layer_props(doc: &mut CadDocument, p: &Value) -> Result<Map<String, Value>, ApiErr> {
    let name = p.get("name").and_then(|x| x.as_str()).ok_or_else(|| bad("params need \"name\""))?;
    if !doc.layers.contains(name) {
        return Err(err("not_found", format!("no layer {name}")));
    }
    let mut info = Map::new();
    info.insert("layer".into(), json!(name));
    set_layer_fields(doc, name, p, &mut info)?;
    if let Some(new) = p.get("new_name").and_then(|x| x.as_str()) {
        if new != name {
            if name == "0" {
                return Err(bad("layer 0 cannot be renamed"));
            }
            if doc.layers.contains(new) {
                return Err(bad(format!("layer {new} exists already")));
            }
            ensure_layer(doc, new)?; // validates the name, and is replaced by the rename below
            doc.layers.remove(new);
            doc.layers
                .rename(name, new)
                .map_err(|m| err("edit_failed", format!("cannot rename layer {name}: {m}")))?;
            let hs: Vec<Handle> = doc
                .entities()
                .filter(|e| e.as_entity().layer() == name)
                .map(|e| e.common().handle)
                .collect();
            for h in &hs {
                if let Some(e) = doc.get_entity_mut(*h) {
                    e.as_entity_mut().set_layer(new.to_string());
                }
            }
            info.insert("layer".into(), json!(new));
            info.insert("renamed_from".into(), json!(name));
            info.insert("entities_moved".into(), json!(hs.len()));
        }
    }
    Ok(info)
}

/// `delete_layer`: `{name}`; refused for layer 0 and for a layer that still holds entities.
pub(crate) fn delete_layer(doc: &mut CadDocument, p: &Value) -> Result<Map<String, Value>, ApiErr> {
    let name = p.get("name").and_then(|x| x.as_str()).ok_or_else(|| bad("params need \"name\""))?;
    if name == "0" {
        return Err(bad("layer 0 cannot be deleted"));
    }
    if !doc.layers.contains(name) {
        return Err(err("not_found", format!("no layer {name}")));
    }
    let n = layer_in_use(doc, name);
    if n > 0 {
        return Err(bad(format!("layer {name} holds {n} entities: move them first (set_layer)")));
    }
    doc.layers.remove(name);
    let mut info = Map::new();
    info.insert("layer".into(), json!(name));
    info.insert("deleted_layer".into(), json!(true));
    Ok(info)
}

// ---------------------------------------------------------------------------------------------------- add

const ADD_TYPES: &[&str] = &[
    "LINE", "CIRCLE", "ARC", "LWPOLYLINE", "RECT", "POLYGON", "ELLIPSE", "TEXT", "MTEXT", "POINT", "DIMENSION",
    "LEADER", "INSERT",
];

fn lwpoly(vs: Vec<LwVertex>, closed: bool) -> LwPolyline {
    let mut pl = LwPolyline::new();
    pl.vertices = vs;
    pl.is_closed = closed;
    pl
}

/// The entity that `{type, geom}` describes. Nothing is added to the drawing here.
fn build(ty: &str, g: &Value) -> Result<EntityType, ApiErr> {
    Ok(match ty {
        "LINE" => {
            let (a, b) = (need_point(g, "start")?, need_point(g, "end")?);
            if same_xy(a, b) {
                return Err(bad("a line needs two different points"));
            }
            EntityType::Line(Line::from_points(a, b))
        }
        "CIRCLE" => EntityType::Circle(Circle::from_center_radius(need_point(g, "center")?, positive(g, "radius")?)),
        "ARC" => {
            let (a0, a1) = (need_num(g, "a0")?, need_num(g, "a1")?);
            if ((a1 - a0) % 360.0).abs() < 1e-9 {
                return Err(bad("an arc needs a0 and a1 that differ (a full turn is a CIRCLE)"));
            }
            EntityType::Arc(Arc::from_center_radius_angles(
                need_point(g, "center")?,
                positive(g, "radius")?,
                a0.to_radians(),
                a1.to_radians(),
            ))
        }
        "LWPOLYLINE" => {
            let pts = g.get("pts").and_then(|x| x.as_array()).ok_or_else(|| bad("params need \"pts\": [[x, y], ...]"))?;
            if pts.len() < 2 || pts.len() > MAX_VERTICES {
                return Err(bad(format!("\"pts\" takes 2..{MAX_VERTICES} points")));
            }
            let mut vs = Vec::with_capacity(pts.len());
            for (i, v) in pts.iter().enumerate() {
                let a = v
                    .as_array()
                    .filter(|a| a.len() == 2 || a.len() == 3)
                    .ok_or_else(|| bad(format!("pts[{i}] is [x, y] or [x, y, bulge]")))?;
                let x = finite(&a[0], "a coordinate")?;
                let y = finite(&a[1], "a coordinate")?;
                let bulge = match a.get(2) {
                    Some(b) => finite(b, "a bulge")?,
                    None => 0.0,
                };
                vs.push(LwVertex::with_bulge(Vector2::new(x, y), bulge));
            }
            let closed = g.get("closed").and_then(|x| x.as_bool()).unwrap_or(false);
            EntityType::LwPolyline(lwpoly(vs, closed))
        }
        "RECT" => {
            let (a, b) = (need_point(g, "p1")?, need_point(g, "p2")?);
            if (a.x - b.x).abs() < 1e-12 || (a.y - b.y).abs() < 1e-12 {
                return Err(bad("a rectangle needs two opposite corners that differ in x and in y"));
            }
            let vs = [(a.x, a.y), (b.x, a.y), (b.x, b.y), (a.x, b.y)]
                .iter()
                .map(|(x, y)| LwVertex::from_coords(*x, *y))
                .collect();
            EntityType::LwPolyline(lwpoly(vs, true))
        }
        "POLYGON" => {
            let c = need_point(g, "center")?;
            let r = positive(g, "radius")?;
            let n = g.get("sides").and_then(|x| x.as_u64()).filter(|n| (3..=360).contains(n));
            let n = n.ok_or_else(|| bad("\"sides\" is 3..360"))? as usize;
            let rot = num(g, "rot")?.unwrap_or(0.0).to_radians();
            let vs = (0..n)
                .map(|i| {
                    let a = rot + std::f64::consts::TAU * i as f64 / n as f64;
                    LwVertex::from_coords(c.x + r * a.cos(), c.y + r * a.sin())
                })
                .collect();
            EntityType::LwPolyline(lwpoly(vs, true))
        }
        "ELLIPSE" => {
            let major = need_point(g, "major")?;
            if major.x == 0.0 && major.y == 0.0 && major.z == 0.0 {
                return Err(bad("\"major\" is the vector of the major semi-axis, not zero"));
            }
            let ratio = need_num(g, "ratio")?;
            if !(ratio > 0.0 && ratio <= 1.0) {
                return Err(bad("\"ratio\" (minor / major) is greater than 0 and at most 1"));
            }
            let mut e = Ellipse::from_center_axes(need_point(g, "center")?, major, ratio);
            if let (Some(a0), Some(a1)) = (num(g, "a0")?, num(g, "a1")?) {
                if ((a1 - a0) % 360.0).abs() < 1e-9 {
                    return Err(bad("a0 and a1 differ (leave both out for the full ellipse)"));
                }
                e.start_parameter = a0.to_radians();
                e.end_parameter = a1.to_radians();
            }
            EntityType::Ellipse(e)
        }
        "TEXT" | "MTEXT" => {
            let s = g.get("text").and_then(|x| x.as_str()).filter(|s| !s.is_empty());
            let s = s.ok_or_else(|| bad("params need \"text\" (not empty)"))?;
            let at = need_point(g, "at")?;
            let h = positive(g, "height")?;
            let rot = num(g, "rot")?.unwrap_or(0.0).to_radians();
            if ty == "TEXT" {
                EntityType::Text(Text::with_value(s, at).with_height(h).with_rotation(rot))
            } else {
                let mut m = MText::with_value(s, at);
                m.height = h;
                m.rotation = rot;
                // no width unless one is asked for: the library's default (10) would make every program wrap the note
                m.rectangle_width = 0.0;
                if let Some(w) = num(g, "width")? {
                    if w <= 0.0 {
                        return Err(bad("\"width\" must be greater than zero"));
                    }
                    m.rectangle_width = w;
                }
                EntityType::MText(Box::new(m))
            }
        }
        "POINT" => {
            let at = need_point(g, "at")?;
            EntityType::Point(Point::from_coords(at.x, at.y, at.z))
        }
        "DIMENSION" => {
            let (a, b) = (need_point(g, "p1")?, need_point(g, "p2")?);
            if same_xy(a, b) {
                return Err(bad("a dimension needs two different points"));
            }
            let off = need_num(g, "offset")?;
            let kind = g.get("kind").and_then(|x| x.as_str()).unwrap_or("aligned");
            let user_text = g.get("text").and_then(|x| x.as_str()).map(str::to_string);
            let mut dim = match kind {
                "aligned" => {
                    let mut d = DimensionAligned::new(a, b);
                    d.set_offset(off);
                    d.base.text_middle_point = Vector3::new(
                        (a.x + d.definition_point.x) / 2.0 + (b.x - a.x) / 2.0,
                        (a.y + d.definition_point.y) / 2.0 + (b.y - a.y) / 2.0,
                        0.0,
                    );
                    if let Some(t) = &user_text {
                        d.base.set_text_override(Some(t.clone()));
                    }
                    Dimension::Aligned(d)
                }
                "horizontal" | "vertical" => {
                    let horiz = kind == "horizontal";
                    let mut d = if horiz { DimensionLinear::horizontal(a, b) } else { DimensionLinear::vertical(a, b) };
                    d.base.actual_measurement = if horiz { (b.x - a.x).abs() } else { (b.y - a.y).abs() };
                    d.definition_point = if horiz {
                        let y = if off >= 0.0 { a.y.max(b.y) + off } else { a.y.min(b.y) + off };
                        Vector3::new(b.x, y, 0.0)
                    } else {
                        let x = if off >= 0.0 { a.x.max(b.x) + off } else { a.x.min(b.x) + off };
                        Vector3::new(x, b.y, 0.0)
                    };
                    d.base.text_middle_point = if horiz {
                        Vector3::new((a.x + b.x) / 2.0, d.definition_point.y, 0.0)
                    } else {
                        Vector3::new(d.definition_point.x, (a.y + b.y) / 2.0, 0.0)
                    };
                    if let Some(t) = &user_text {
                        d.base.set_text_override(Some(t.clone()));
                    }
                    Dimension::Linear(d)
                }
                other => return Err(bad(format!("DIMENSION kind must be aligned, horizontal or vertical, not {other}"))),
            };
            // the measurement is shown by the dimension's own text when no override is given
            let _ = &mut dim;
            EntityType::Dimension(Box::new(dim))
        }
        "LEADER" => {
            let rows = g
                .get("pts")
                .and_then(|x| x.as_array())
                .ok_or_else(|| bad("params need \"pts\": [[x, y], ...] (the arrow point first)"))?;
            if rows.len() < 2 || rows.len() > MAX_VERTICES {
                return Err(bad(format!("a leader has 2..{MAX_VERTICES} points")));
            }
            let vs: Vec<Vector3> = rows.iter().map(|v| point_of(v, "a point of \"pts\"")).collect::<Result<_, _>>()?;
            if vs.windows(2).any(|w| same_xy(w[0], w[1])) {
                return Err(bad("two following points of a leader must differ"));
            }
            let mut l = Leader::from_vertices(vs);
            l.text_height = match num(g, "height")? {
                Some(h) if h > 0.0 => h,
                Some(_) => return Err(bad("\"height\" must be greater than zero")),
                None => 2.5,
            };
            l.creation_type = if leader_note(g).is_some() { LeaderCreationType::WithText } else { LeaderCreationType::NoAnnotation };
            EntityType::Leader(l)
        }
        "INSERT" => {
            let name = g
                .get("block")
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| bad("params need \"block\" (the name of a block of the drawing)"))?;
            let at = need_point(g, "at")?;
            let scale = match num(g, "scale")? {
                Some(s) if s != 0.0 => s,
                Some(_) => return Err(bad("\"scale\" must not be zero")),
                None => 1.0,
            };
            let rot = num(g, "rot")?.unwrap_or(0.0).to_radians();
            EntityType::Insert(Insert::new(name, at).with_uniform_scale(scale).with_rotation(rot))
        }
        other => {
            return Err(bad(format!("cannot add {other} (a drawing takes: {})", ADD_TYPES.join(", "))));
        }
    })
}

/// The note of a leader (`text`), when there is one.
fn leader_note(g: &Value) -> Option<&str> {
    g.get("text").and_then(|x| x.as_str()).filter(|s| !s.trim().is_empty())
}

/// Where the note of a leader stands: at the far end of the path, on the side the path is heading to. The note is
/// attached by its middle left (or its middle right on the left of the path), so every program puts it there whatever
/// its font.
fn leader_note_entity(l: &Leader, text: &str) -> MText {
    let n = l.vertices.len();
    let (last, prev) = (l.vertices[n - 1], l.vertices[n - 2]);
    let h = l.text_height;
    let gap = h * 0.4;
    let right = last.x >= prev.x;
    let x = if right { last.x + gap } else { last.x - gap };
    let mut m = MText::with_value(text, Vector3::new(x, last.y, last.z));
    m.height = h;
    m.rectangle_width = 0.0;
    m.attachment_point = if right { AttachmentPoint::MiddleLeft } else { AttachmentPoint::MiddleRight };
    m
}

/// `add`: `{type, layer?, aci|rgb?, geom: {...}}`. Returns the new handle and what to report.
pub(crate) fn add(doc: &mut CadDocument, p: &Value) -> Result<(String, Map<String, Value>), ApiErr> {
    let ty = p.get("type").and_then(|x| x.as_str()).ok_or_else(|| bad("params need \"type\""))?;
    let ty = ty.to_ascii_uppercase();
    let empty = json!({});
    let g = p.get("geom").filter(|x| x.is_object()).unwrap_or(&empty);
    let mut ent = build(&ty, g)?;
    if let EntityType::Insert(i) = &ent {
        if !doc.block_records.contains(&i.block_name) {
            return Err(err(
                "not_found",
                format!("the drawing has no block named {} (the op \"blocks\" lists them)", i.block_name),
            ));
        }
    }
    let note = match &ent {
        EntityType::Leader(l) => leader_note(g).map(|t| leader_note_entity(l, t)),
        _ => None,
    };
    if let EntityType::Dimension(d) = &mut ent {
        // text and arrows of a size that reads on this drawing
        let named = d.base().style_name.trim().to_string();
        if named.is_empty() || named.eq_ignore_ascii_case("Standard") {
            let style = crate::dim_build::sized_style(doc, d.measurement());
            d.base_mut().style_name = style;
        }
    }
    let layer = p.get("layer").and_then(|x| x.as_str()).unwrap_or("0");
    let mut info = Map::new();
    if ensure_layer(doc, layer)? {
        info.insert("layer_created".into(), json!(true));
    }
    ent.as_entity_mut().set_layer(layer.to_string());
    let colour = color_of(p)?;
    if let Some(c) = colour {
        ent.as_entity_mut().set_color(c);
    }
    let h = doc
        .add_entity(ent)
        .map_err(|m| err("edit_failed", format!("cannot add {ty}: {m}")))?;
    if let Some(m) = note {
        let mut ann = EntityType::MText(Box::new(m));
        ann.as_entity_mut().set_layer(layer.to_string());
        if let Some(c) = colour {
            ann.as_entity_mut().set_color(c);
        }
        let ah = doc
            .add_entity(ann)
            .map_err(|m| err("edit_failed", format!("cannot add the note of the leader: {m}")))?;
        if let Some(EntityType::Leader(l)) = doc.get_entity_mut(h) {
            l.annotation_handle = ah;
        }
        info.insert("annotation".into(), json!(key_of(ah)));
    }
    info.insert("type".into(), json!(ty));
    info.insert("layer".into(), json!(layer));
    Ok((key_of(h), info))
}

// ------------------------------------------------------------------------------------------ geometry

/// The geometry of an entity as the edit forms show it; `None` for types whose geometry is not editable.
pub(crate) fn geom_of(e: &EntityType) -> Option<Value> {
    let deg = |x: f64| x.to_degrees();
    let v = |p: Vector3| json!([p.x, p.y, p.z]);
    Some(match e {
        EntityType::Line(l) => json!({"start": v(l.start), "end": v(l.end)}),
        EntityType::Circle(c) if is_up(c.normal) => json!({"center": v(c.center), "radius": c.radius}),
        EntityType::Arc(a) if is_up(a.normal) => {
            json!({"center": v(a.center), "radius": a.radius, "a0": deg(a.start_angle), "a1": deg(a.end_angle)})
        }
        EntityType::LwPolyline(p) if is_up(p.normal) => json!({
            "pts": p.vertices.iter().map(|x| json!([x.location.x, x.location.y, x.bulge])).collect::<Vec<_>>(),
            "closed": p.is_closed,
            "elevation": p.elevation,
        }),
        EntityType::Text(t) if is_up(t.normal) => {
            json!({"at": v(t.insertion_point), "height": t.height, "rot": deg(t.rotation), "text": t.value})
        }
        EntityType::MText(t) if is_up(t.normal) => json!({
            "at": v(t.insertion_point), "height": t.height, "rot": deg(t.rotation),
            "width": t.rectangle_width, "text": t.value,
        }),
        EntityType::Point(p) if is_up(p.normal) => json!({"at": v(p.location)}),
        EntityType::Ellipse(x) if is_up(x.normal) => json!({
            "center": v(x.center), "major": v(x.major_axis), "ratio": x.minor_axis_ratio,
            "a0": deg(x.start_parameter), "a1": deg(x.end_parameter),
        }),
        _ => return None,
    })
}

fn type_name(e: &EntityType) -> String {
    crate::scene_emit::type_tag(e).to_string()
}

/// `get {handle}` of a drawing: one entity's properties.
pub(crate) fn get(doc: &CadDocument, v: &Value) -> Result<Value, ApiErr> {
    let text = v
        .get("handle")
        .or_else(|| v.get("target"))
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("get needs \"handle\" (hexadecimal, as in the scene)"))?;
    let h = parse_handle(text)?;
    let e = doc
        .get_entity(h)
        .ok_or_else(|| err("not_found", format!("no entity with handle {text}")))?;
    let c = e.common();
    let bb = e.as_entity().bounding_box();
    let geom = geom_of(e);
    let mut out = json!({
        "h": key_of(h),
        "g": guid_from_xdata(e),
        "ty": type_name(e),
        "layer": c.layer,
        "color": color_json(&c.color),
        "linetype": if c.linetype.is_empty() { "ByLayer".to_string() } else { c.linetype.clone() },
        "lineweight": c.line_weight.value(),
        "geom": geom,
        "geom_editable": geom.is_some(),
        "bbox": [bb.min.x, bb.min.y, bb.max.x, bb.max.y],
    });
    if let EntityType::Insert(i) = e {
        out["block"] = json!(i.block_name);
    }
    Ok(out)
}

fn set_pt(target: &mut Vector3, new: Option<Vector3>) {
    if let Some(n) = new {
        *target = n;
    }
}

/// `set_geom`: change what the geometry of one entity is made of; the keys are those of `geom_of`.
pub(crate) fn set_geom(doc: &mut CadDocument, h: Handle, p: &Value) -> Result<Map<String, Value>, ApiErr> {
    let ent = doc.get_entity_mut(h).expect("checked by the caller");
    let name = type_name(ent);
    if geom_of(ent).is_none() {
        return Err(not_supported(format!(
            "{name} geometry cannot be changed here (a tilted or mirrored plane, or a type that is only moved, \
             rotated, scaled, copied and deleted)"
        )));
    }
    let before = geom_of(ent).unwrap_or(Value::Null);
    match ent {
        EntityType::Line(l) => {
            let (s, e) = (point(p, "start")?, point(p, "end")?);
            if s.is_none() && e.is_none() {
                return Err(bad("params need \"start\" and/or \"end\""));
            }
            let (mut ns, mut ne) = (l.start, l.end);
            set_pt(&mut ns, s);
            set_pt(&mut ne, e);
            if same_xy(ns, ne) {
                return Err(bad("the line would have no length"));
            }
            l.start = ns;
            l.end = ne;
        }
        EntityType::Circle(c) => {
            let (ctr, r) = (point(p, "center")?, num(p, "radius")?);
            if ctr.is_none() && r.is_none() {
                return Err(bad("params need \"center\" and/or \"radius\""));
            }
            if r.is_some_and(|r| r <= 0.0) {
                return Err(bad("\"radius\" must be greater than zero"));
            }
            set_pt(&mut c.center, ctr);
            if let Some(r) = r {
                c.radius = r;
            }
        }
        EntityType::Arc(a) => {
            let (ctr, r, a0, a1) = (point(p, "center")?, num(p, "radius")?, num(p, "a0")?, num(p, "a1")?);
            if ctr.is_none() && r.is_none() && a0.is_none() && a1.is_none() {
                return Err(bad("params need \"center\", \"radius\", \"a0\" or \"a1\""));
            }
            if r.is_some_and(|r| r <= 0.0) {
                return Err(bad("\"radius\" must be greater than zero"));
            }
            let n0 = a0.map(f64::to_radians).unwrap_or(a.start_angle);
            let n1 = a1.map(f64::to_radians).unwrap_or(a.end_angle);
            if ((n1 - n0).to_degrees() % 360.0).abs() < 1e-9 {
                return Err(bad("a0 and a1 would be equal"));
            }
            set_pt(&mut a.center, ctr);
            if let Some(r) = r {
                a.radius = r;
            }
            a.start_angle = n0;
            a.end_angle = n1;
        }
        EntityType::LwPolyline(pl) => set_poly(pl, p)?,
        EntityType::Text(t) => {
            let (at, hh, rot) = (point(p, "at")?, num(p, "height")?, num(p, "rot")?);
            if at.is_none() && hh.is_none() && rot.is_none() {
                return Err(bad("params need \"at\", \"height\" or \"rot\""));
            }
            if hh.is_some_and(|x| x <= 0.0) {
                return Err(bad("\"height\" must be greater than zero"));
            }
            set_pt(&mut t.insertion_point, at);
            if let Some(x) = hh {
                t.height = x;
            }
            if let Some(x) = rot {
                t.rotation = x.to_radians();
            }
        }
        EntityType::MText(t) => {
            let (at, hh, rot, w) = (point(p, "at")?, num(p, "height")?, num(p, "rot")?, num(p, "width")?);
            if at.is_none() && hh.is_none() && rot.is_none() && w.is_none() {
                return Err(bad("params need \"at\", \"height\", \"rot\" or \"width\""));
            }
            if hh.is_some_and(|x| x <= 0.0) || w.is_some_and(|x| x <= 0.0) {
                return Err(bad("\"height\" and \"width\" must be greater than zero"));
            }
            set_pt(&mut t.insertion_point, at);
            if let Some(x) = hh {
                t.height = x;
            }
            if let Some(x) = rot {
                t.rotation = x.to_radians();
            }
            if let Some(x) = w {
                t.rectangle_width = x;
            }
        }
        EntityType::Point(pt) => {
            let at = need_point(p, "at")?;
            pt.location = at;
        }
        EntityType::Ellipse(x) => {
            let (ctr, major, ratio, a0, a1) =
                (point(p, "center")?, point(p, "major")?, num(p, "ratio")?, num(p, "a0")?, num(p, "a1")?);
            if ctr.is_none() && major.is_none() && ratio.is_none() && a0.is_none() && a1.is_none() {
                return Err(bad("params need \"center\", \"major\", \"ratio\", \"a0\" or \"a1\""));
            }
            if let Some(m) = major {
                if m.x == 0.0 && m.y == 0.0 && m.z == 0.0 {
                    return Err(bad("\"major\" must not be zero"));
                }
            }
            if ratio.is_some_and(|r| !(r > 0.0 && r <= 1.0)) {
                return Err(bad("\"ratio\" is greater than 0 and at most 1"));
            }
            set_pt(&mut x.center, ctr);
            set_pt(&mut x.major_axis, major);
            if let Some(r) = ratio {
                x.minor_axis_ratio = r;
            }
            if let Some(a) = a0 {
                x.start_parameter = a.to_radians();
            }
            if let Some(a) = a1 {
                x.end_parameter = a.to_radians();
            }
        }
        _ => unreachable!("geom_of said it can be edited"),
    }
    let after = geom_of(doc.get_entity(h).expect("still there")).unwrap_or(Value::Null);
    let mut info = Map::new();
    info.insert("old".into(), before);
    info.insert("new".into(), after);
    Ok(info)
}

/// One polyline change per call: `{vertex, to, bulge?}`, `{insert_vertex, at, bulge?}`, `{remove_vertex}`, `{closed}`.
fn set_poly(pl: &mut LwPolyline, p: &Value) -> Result<(), ApiErr> {
    let idx = |key: &str, upper: usize| -> Result<Option<usize>, ApiErr> {
        match p.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v
                .as_u64()
                .filter(|i| (*i as usize) < upper)
                .map(|i| Some(i as usize))
                .ok_or_else(|| bad(format!("\"{key}\" is a vertex number, 0..{}", upper.saturating_sub(1)))),
        }
    };
    let n = pl.vertices.len();
    let mut did = 0;
    if let Some(i) = idx("vertex", n)? {
        let to = need_point(p, "to")?;
        pl.vertices[i].location = Vector2::new(to.x, to.y);
        if let Some(b) = num(p, "bulge")? {
            pl.vertices[i].bulge = b;
        }
        did += 1;
    }
    if let Some(i) = idx("insert_vertex", n + 1)? {
        let at = need_point(p, "at")?;
        let b = num(p, "bulge")?.unwrap_or(0.0);
        if n + 1 > MAX_VERTICES {
            return Err(bad(format!("a polyline has at most {MAX_VERTICES} vertices")));
        }
        pl.vertices.insert(i, LwVertex::with_bulge(Vector2::new(at.x, at.y), b));
        did += 1;
    }
    if let Some(i) = idx("remove_vertex", n)? {
        if n <= 2 {
            return Err(bad("a polyline keeps at least two vertices"));
        }
        pl.vertices.remove(i);
        did += 1;
    }
    if let Some(c) = p.get("closed").and_then(|x| x.as_bool()) {
        pl.is_closed = c;
        did += 1;
    }
    if did != 1 {
        return Err(bad(
            "a polyline takes one change per call: {vertex, to, bulge?}, {insert_vertex, at, bulge?}, \
             {remove_vertex} or {closed}",
        ));
    }
    Ok(())
}

// --------------------------------------------------------------------------------- clone, mirror, explode

fn fresh_copy(e: &EntityType) -> EntityType {
    let mut c = e.clone();
    let cm = c.common_mut();
    cm.handle = Handle::NULL;
    cm.owner_handle = Handle::NULL; // model space again
    cm.reactors.clear();
    cm.xdictionary_handle = None;
    // a copy is a new object: it must not claim the GlobalId of the original. The rest of the record stays: the copy of
    // the name of a room says the kind of the room too.
    let rest: Vec<XDataValue> = cm
        .extended_data
        .get_record("SKT")
        .map(|r| r.values.iter().filter(|v| !matches!(v, XDataValue::String(s) if s.starts_with("guid:"))).cloned().collect())
        .unwrap_or_default();
    cm.extended_data.remove_record("SKT");
    if !rest.is_empty() {
        let mut rec = ExtendedDataRecord::new("SKT");
        rest.into_iter().for_each(|v| rec.add_value(v));
        cm.extended_data.upsert_record(rec);
    }
    c
}

/// `clone`: `{dx, dy, dz?, count?}`; `count` copies, each one offset further. Returns the new handles.
pub(crate) fn clone_entity(doc: &mut CadDocument, h: Handle, p: &Value) -> Result<Vec<String>, ApiErr> {
    let d = Vector3::new(num(p, "dx")?.unwrap_or(0.0), num(p, "dy")?.unwrap_or(0.0), num(p, "dz")?.unwrap_or(0.0));
    let count = match p.get("count") {
        None | Some(Value::Null) => 1,
        Some(v) => v
            .as_u64()
            .filter(|c| (1..=MAX_COPIES as u64).contains(c))
            .ok_or_else(|| bad(format!("\"count\" is 1..{MAX_COPIES}")))? as usize,
    };
    let src = doc.get_entity(h).expect("checked by the caller").clone();
    let mut out = Vec::with_capacity(count);
    for i in 1..=count {
        let mut c = fresh_copy(&src);
        let k = i as f64;
        let off = Vector3::new(d.x * k, d.y * k, d.z * k);
        if off.x != 0.0 || off.y != 0.0 || off.z != 0.0 {
            c.as_entity_mut().translate(off);
        }
        let nh = doc
            .add_entity(c)
            .map_err(|m| err("edit_failed", format!("cannot copy: {m}")))?;
        out.push(key_of(nh));
    }
    Ok(out)
}

/// `mirror`: `{p1: [x, y], p2: [x, y], keep?: true}` about the line through p1 and p2.
/// With `keep` (default false) the original stays and the mirrored copy is new; returns its handle then.
pub(crate) fn mirror(doc: &mut CadDocument, h: Handle, p: &Value) -> Result<Option<String>, ApiErr> {
    let (a, b) = (need_point(p, "p1")?, need_point(p, "p2")?);
    if same_xy(a, b) {
        return Err(bad("the mirror line needs two different points"));
    }
    let keep = p.get("keep").and_then(|x| x.as_bool()).unwrap_or(false);
    if keep {
        let src = doc.get_entity(h).expect("checked by the caller").clone();
        let mut c = fresh_copy(&src);
        c.mirror_about_line(Vector3::new(a.x, a.y, 0.0), Vector3::new(b.x, b.y, 0.0));
        let nh = doc
            .add_entity(c)
            .map_err(|m| err("edit_failed", format!("cannot add the mirrored copy: {m}")))?;
        Ok(Some(key_of(nh)))
    } else {
        doc.get_entity_mut(h)
            .expect("checked by the caller")
            .mirror_about_line(Vector3::new(a.x, a.y, 0.0), Vector3::new(b.x, b.y, 0.0));
        Ok(None)
    }
}

/// `explode`: the entity goes, its parts come. Returns the new handles.
pub(crate) fn explode(doc: &mut CadDocument, h: Handle) -> Result<Vec<String>, ApiErr> {
    let ent = doc.get_entity(h).expect("checked by the caller");
    let parts = ent.explode();
    if parts.is_empty() {
        return Err(not_supported(format!("{} cannot be exploded into simpler parts", type_name(ent))));
    }
    let layer = ent.as_entity().layer().to_string();
    let mut out = Vec::new();
    doc.remove_entity(h);
    for mut part in parts {
        let cm = part.common_mut();
        cm.handle = Handle::NULL;
        cm.owner_handle = Handle::NULL;
        if cm.layer.is_empty() {
            cm.layer = layer.clone();
        }
        let nh = doc
            .add_entity(part)
            .map_err(|m| err("edit_failed", format!("cannot add a part: {m}")))?;
        out.push(key_of(nh));
    }
    Ok(out)
}

/// `set_linetype`: `{name}` ("ByLayer" for the layer's own); `set_lineweight`: `{value}` in 1/100 mm.
pub(crate) fn set_linetype(doc: &mut CadDocument, h: Handle, p: &Value) -> Result<(), ApiErr> {
    let name = p.get("name").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).ok_or_else(|| bad("params need \"name\""))?;
    let by_layer = name.eq_ignore_ascii_case("bylayer");
    // A standard linetype that the drawing does not have yet is added; any other missing name is refused.
    let stored = if by_layer { String::new() } else { crate::linetypes::ensure_linetype(doc, name)? };
    doc.get_entity_mut(h).expect("checked by the caller").common_mut().linetype = stored;
    Ok(())
}

pub(crate) fn set_lineweight(doc: &mut CadDocument, h: Handle, p: &Value) -> Result<(), ApiErr> {
    let i = p
        .get("value")
        .and_then(|x| x.as_i64())
        .filter(|i| (-3..=211).contains(i))
        .ok_or_else(|| bad("params need \"value\": 1/100 mm (0..211), or -1 by layer, -2 by block, -3 default"))?;
    doc.get_entity_mut(h).expect("checked by the caller").common_mut().line_weight = LineWeight::from_value(i as i16);
    Ok(())
}

// ------------------------------------------------------------------------------------------- pick_at

/// Distance from `(x, y)` to the segment a-b.
fn seg_dist(x: f64, y: f64, a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((x - a.0) * dx + (y - a.1) * dy) / l2).clamp(0.0, 1.0) };
    ((x - (a.0 + t * dx)).powi(2) + (y - (a.1 + t * dy)).powi(2)).sqrt()
}

fn norm360(a: f64) -> f64 {
    ((a % 360.0) + 360.0) % 360.0
}

fn in_sweep(angle: f64, a0: f64, a1: f64) -> bool {
    let sweep = norm360(a1 - a0);
    let sweep = if sweep == 0.0 { 360.0 } else { sweep };
    norm360(angle - a0) <= sweep
}

fn inside(x: f64, y: f64, pts: &[(f64, f64)]) -> bool {
    let mut c = false;
    let mut j = pts.len().wrapping_sub(1);
    for i in 0..pts.len() {
        let (pi, pj) = (pts[i], pts[j]);
        if (pi.1 > y) != (pj.1 > y) && x < (pj.0 - pi.0) * (y - pi.1) / (pj.1 - pi.1) + pi.0 {
            c = !c;
        }
        j = i;
    }
    c
}

fn path_dist(x: f64, y: f64, pts: &[(f64, f64)], closed: bool) -> f64 {
    let mut best = f64::INFINITY;
    for w in pts.windows(2) {
        best = best.min(seg_dist(x, y, w[0], w[1]));
    }
    if closed && pts.len() > 2 {
        best = best.min(seg_dist(x, y, pts[pts.len() - 1], pts[0]));
    }
    if pts.len() == 1 {
        best = ((x - pts[0].0).powi(2) + (y - pts[0].1).powi(2)).sqrt();
    }
    best
}

fn prim_xy(p: &[f64]) -> Vec<(f64, f64)> {
    p.chunks_exact(3).map(|c| (c[0], c[1])).collect()
}

/// Distance to a flat x, y, z outline. A segment whose box, grown by `tol`, does not hold the point is skipped: such a
/// segment is farther than `tol`, so a result above `tol` says "too far" and nothing more, and one up to `tol` is exact.
/// `chunks` are the boxes of [`crate::snap::CHUNK`] segments each (empty for a short outline): a whole chunk is skipped by
/// the same rule.
fn flat_dist(x: f64, y: f64, p: &[f64], closed: bool, tol: f64, chunks: &[[f64; 4]]) -> f64 {
    let n = p.len() / 3;
    match n {
        0 => return f64::INFINITY,
        1 => return (x - p[0]).hypot(y - p[1]),
        _ => {}
    }
    let pt = |i: usize| (p[i * 3], p[i * 3 + 1]);
    let nseg = if closed && n > 2 { n } else { n - 1 };
    let mut best = f64::INFINITY;
    let take = |a: (f64, f64), b: (f64, f64), best: &mut f64| {
        let reach = tol.min(*best);
        if x < a.0.min(b.0) - reach || x > a.0.max(b.0) + reach || y < a.1.min(b.1) - reach || y > a.1.max(b.1) + reach {
            return;
        }
        *best = best.min(seg_dist(x, y, a, b));
    };
    let seg = |s: usize| (pt(s), pt(if s + 1 < n { s + 1 } else { 0 }));
    if chunks.is_empty() {
        for s in 0..nseg {
            let (a, b) = seg(s);
            take(a, b, &mut best);
        }
    } else {
        for (k, c) in chunks.iter().enumerate() {
            let reach = tol.min(best);
            if x < c[0] - reach || x > c[2] + reach || y < c[1] - reach || y > c[3] + reach {
                continue;
            }
            for s in k * crate::snap::CHUNK..((k + 1) * crate::snap::CHUNK).min(nseg) {
                let (a, b) = seg(s);
                take(a, b, &mut best);
            }
        }
    }
    best
}

/// The four corners of a text's box: the width the row was laid out with when the scene has it (С22), else
/// estimated (0.6 of the height per character).
fn text_corners(p: &[f64; 3], s: &str, h: f64, rot: f64, w: Option<f64>) -> [(f64, f64); 4] {
    let w = w.filter(|w| w.is_finite() && *w > 0.0).unwrap_or_else(|| (s.chars().count().max(1) as f64) * h * 0.6);
    let (sn, cs) = rot.to_radians().sin_cos();
    let local = |u: f64, v: f64| (p[0] + u * cs - v * sn, p[1] + u * sn + v * cs);
    [local(0.0, 0.0), local(w, 0.0), local(w, h), local(0.0, h)]
}

fn grow(b: &mut [f64; 4], x: f64, y: f64) {
    *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
}

const EMPTY_BOX: [f64; 4] = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

/// `[minx, miny, maxx, maxy]` of one primitive.
pub(crate) fn prim_bbox(prim: &Prim) -> [f64; 4] {
    let mut b = EMPTY_BOX;
    match prim {
        Prim::Line { p, .. } => {
            grow(&mut b, p[0], p[1]);
            grow(&mut b, p[3], p[4]);
        }
        Prim::Poly { p, .. } | Prim::Face { p, .. } => p.chunks_exact(3).for_each(|c| grow(&mut b, c[0], c[1])),
        Prim::Circle { c, r, .. } | Prim::Arc { c, r, .. } => b = [c[0] - r, c[1] - r, c[0] + r, c[1] + r],
        Prim::Text { p, s, h, rot, w, .. } => text_corners(p, s, *h, *rot, *w).iter().for_each(|q| grow(&mut b, q.0, q.1)),
        Prim::Point { p, .. } => b = [p[0], p[1], p[0], p[1]],
        Prim::Fill { loops, .. } => loops.iter().flat_map(|l| l.chunks_exact(3)).for_each(|c| grow(&mut b, c[0], c[1])),
    }
    b
}

/// Distance from `(x, y)` to one primitive; see [`flat_dist`] for what a value above `tol` means.
fn prim_dist(prim: &Prim, x: f64, y: f64, tol: f64, chunks: &[[f64; 4]]) -> f64 {
    match prim {
        Prim::Line { p, .. } => seg_dist(x, y, (p[0], p[1]), (p[3], p[4])),
        Prim::Poly { p, closed, .. } => flat_dist(x, y, p, *closed, tol, chunks),
        Prim::Circle { c, r, .. } => (((x - c[0]).powi(2) + (y - c[1]).powi(2)).sqrt() - r).abs(),
        Prim::Arc { c, r, a0, a1, .. } => {
            let ang = (y - c[1]).atan2(x - c[0]).to_degrees();
            let rad = ((x - c[0]).powi(2) + (y - c[1]).powi(2)).sqrt();
            if in_sweep(ang, *a0, *a1) {
                (rad - r).abs()
            } else {
                let end = |a: f64| (c[0] + r * a.to_radians().cos(), c[1] + r * a.to_radians().sin());
                let (e0, e1) = (end(*a0), end(*a1));
                ((x - e0.0).hypot(y - e0.1)).min((x - e1.0).hypot(y - e1.1))
            }
        }
        Prim::Text { p, s, h, rot, w, .. } => {
            let corners = text_corners(p, s, *h, *rot, *w);
            if inside(x, y, &corners) {
                0.0
            } else {
                path_dist(x, y, &corners, true)
            }
        }
        Prim::Point { p, .. } => ((x - p[0]).powi(2) + (y - p[1]).powi(2)).sqrt(),
        Prim::Face { p, fill, .. } => {
            if *fill && inside(x, y, &prim_xy(p)) {
                0.0
            } else {
                flat_dist(x, y, p, true, tol, chunks)
            }
        }
        Prim::Fill { loops, .. } => {
            let rings: Vec<Vec<(f64, f64)>> = loops.iter().map(|l| prim_xy(l)).collect();
            let region: Vec<crate::fill::Loop> = rings.iter().map(|r| r.iter().map(|q| [q.0, q.1]).collect()).collect();
            if crate::fill::point_in_region([x, y], &region) {
                0.0
            } else {
                rings.iter().map(|r| path_dist(x, y, r, true)).fold(f64::MAX, f64::min)
            }
        }
    }
}

pub(crate) fn meta_of(p: &Prim) -> &Meta {
    match p {
        Prim::Line { meta, .. }
        | Prim::Poly { meta, .. }
        | Prim::Circle { meta, .. }
        | Prim::Arc { meta, .. }
        | Prim::Text { meta, .. }
        | Prim::Point { meta, .. }
        | Prim::Face { meta, .. }
        | Prim::Fill { meta, .. } => meta,
    }
}

/// The shapes to outline for a hit: lines, outlines, circles, arcs and dots, in drawing units (`pick_at` with
/// `"geom": true`). A hatch answers with its boundary only (its pattern lines would bury it). `budget` counts the
/// points that may still be sent; when it runs out the list stops and `false` is returned.
fn push_shapes(prim: &Prim, out: &mut Vec<Value>, budget: &mut usize) -> bool {
    let flat = |p: &[f64]| -> Vec<f64> { p.chunks_exact(3).flat_map(|c| [c[0], c[1]]).collect() };
    let mut poly = |pts: Vec<f64>, closed: bool, out: &mut Vec<Value>| -> bool {
        let n = pts.len() / 2;
        if n > *budget {
            return false;
        }
        *budget -= n;
        out.push(json!({"k": "poly", "p": pts, "closed": closed}));
        true
    };
    match prim {
        Prim::Line { p, .. } => {
            if *budget < 2 {
                return false;
            }
            *budget -= 2;
            out.push(json!({"k": "line", "p": [p[0], p[1], p[3], p[4]]}));
            true
        }
        Prim::Poly { p, closed, .. } => poly(flat(p), *closed, out),
        Prim::Face { p, .. } => poly(flat(p), true, out),
        Prim::Text { p, s, h, rot, w, .. } => {
            poly(text_corners(p, s, *h, *rot, *w).iter().flat_map(|q| [q.0, q.1]).collect(), true, out)
        }
        Prim::Circle { c, r, .. } => {
            if *budget < 1 {
                return false;
            }
            *budget -= 1;
            out.push(json!({"k": "circle", "c": [c[0], c[1]], "r": r}));
            true
        }
        Prim::Arc { c, r, a0, a1, .. } => {
            if *budget < 1 {
                return false;
            }
            *budget -= 1;
            out.push(json!({"k": "arc", "c": [c[0], c[1]], "r": r, "a0": a0, "a1": a1}));
            true
        }
        Prim::Point { p, .. } => {
            if *budget < 1 {
                return false;
            }
            *budget -= 1;
            out.push(json!({"k": "point", "p": [p[0], p[1]]}));
            true
        }
        Prim::Fill { loops, .. } => loops.iter().all(|l| poly(flat(l), true, out)),
    }
}

/// The layers whose objects do not answer a touch: those that are off or frozen in the drawing, or, for a screen that
/// shows other ones, just the layers that the request names in `hidden_layers`.
pub(crate) fn hidden_layers<'a>(sc: &'a Scene, v: &'a Value) -> Vec<&'a str> {
    match v.get("hidden_layers").and_then(|a| a.as_array()) {
        Some(named) => named.iter().filter_map(|n| n.as_str()).collect(),
        None => sc.layers.iter().filter(|l| l.off || l.frozen).map(|l| l.name.as_str()).collect(),
    }
}

/// `pick_at {x, y, tol, skip_layers?, hidden_layers?, geom?}`: the entities within `tol` drawing units of the point, nearest first,
/// at most 10. A block's content answers as its INSERT (the part of the handle before the first `/`). With
/// `"geom": true` each hit also carries `geom`, the shapes to outline (`{k: line|poly|circle|arc|point, ...}`), and
/// `geom_truncated` when a very big entity was cut short (the caller then outlines the `bbox`).
pub(crate) fn pick_at(doc: &CadDocument, v: &Value) -> Result<Value, ApiErr> {
    pick_in(doc, &crate::snap::PickIndex::build(crate::scene_emit::build_scene(doc)), v)
}

/// The most points of outlines that one `pick_at` reply carries with `geom`.
const GEOM_BUDGET: usize = 4000;

/// [`pick_at`] over an index that was built before (a session keeps it between touches).
pub(crate) fn pick_in(doc: &CadDocument, idx: &crate::snap::PickIndex, v: &Value) -> Result<Value, ApiErr> {
    let x = need_num(v, "x")?;
    let y = need_num(v, "y")?;
    let tol = positive(v, "tol")?;
    let skip: Vec<String> = v
        .get("skip_layers")
        .and_then(|a| a.as_array())
        .map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let want_geom = v.get("geom").and_then(|g| g.as_bool()).unwrap_or(false);
    let sc = &idx.scene;
    let hidden = hidden_layers(sc, v);
    let blocked = |m: &Meta| hidden.contains(&m.l.as_str()) || skip.contains(&m.l);

    // the entities that have something within `tol`: (run of primitives, nearest distance)
    let mut near: Vec<(usize, f64)> = Vec::new();
    for (ri, run) in idx.runs.iter().enumerate() {
        let mut best = f64::INFINITY;
        for i in run.start..run.end {
            let prim = &sc.prims[i];
            if blocked(meta_of(prim)) {
                continue;
            }
            let b = idx.bbox[i];
            if x < b[0] - tol || x > b[2] + tol || y < b[1] - tol || y > b[3] + tol {
                continue;
            }
            let d = prim_dist(prim, x, y, tol, &idx.chunks[i]);
            // the inside of a hatch answers, but a line under the finger comes first
            let d = if matches!(prim, Prim::Fill { .. }) && d == 0.0 { tol * 0.5 } else { d };
            best = best.min(d);
        }
        if best <= tol {
            near.push((ri, best));
        }
    }

    // (handle, nearest distance, union bbox, type, layer, guid, the runs that make it)
    type Hit = (String, f64, [f64; 4], String, String, Option<String>, Vec<usize>);
    let mut hits: Vec<Hit> = Vec::new();
    for (ri, d) in near {
        let run = &idx.runs[ri];
        let mut b = EMPTY_BOX;
        let mut first: Option<&Prim> = None;
        for i in run.start..run.end {
            let prim = &sc.prims[i];
            if blocked(meta_of(prim)) {
                continue;
            }
            first.get_or_insert(prim);
            let pb = idx.bbox[i];
            b = [b[0].min(pb[0]), b[1].min(pb[1]), b[2].max(pb[2]), b[3].max(pb[3])];
        }
        let Some(first) = first else { continue };
        let m = meta_of(first);
        // an INSERT answers as the insert, whatever part of it was hit
        let (base, is_insert) = match m.h.split_once('/') {
            Some((a, _)) => (a.to_string(), true),
            None => (m.h.clone(), false),
        };
        match hits.iter_mut().find(|h| h.0 == base) {
            Some(h) => {
                h.1 = h.1.min(d);
                h.2 = [h.2[0].min(b[0]), h.2[1].min(b[1]), h.2[2].max(b[2]), h.2[3].max(b[3])];
                h.6.push(ri);
            }
            None => {
                let (ty, layer, guid) = if is_insert {
                    // the insert itself names the type and the layer
                    let key = parse_handle(&base).ok().and_then(|h| doc.get_entity(h));
                    match key {
                        Some(e) => (type_name(e), e.as_entity().layer().to_string(), guid_from_xdata(e)),
                        None => ("INSERT".to_string(), m.l.clone(), None),
                    }
                } else {
                    (m.ty.clone(), m.l.clone(), m.g.clone())
                };
                hits.push((base, d, b, ty, layer, guid, vec![ri]));
            }
        }
    }
    hits.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(&b.0)));
    hits.truncate(10);

    let mut budget = GEOM_BUDGET;
    let mut rows: Vec<Value> = Vec::with_capacity(hits.len());
    for h in &hits {
        let mut row = json!({"h": h.0, "g": h.5, "ty": h.3, "layer": h.4, "dist": h.1, "bbox": h.2});
        if want_geom {
            let mut shapes: Vec<Value> = Vec::new();
            let mut whole = true;
            let runs: Vec<&crate::snap::Run> = h.6.iter().map(|ri| &idx.runs[*ri]).collect();
            let has_fill = runs.iter().any(|r| (r.start..r.end).any(|i| matches!(sc.prims[i], Prim::Fill { .. })));
            'runs: for run in runs {
                for i in run.start..run.end {
                    let prim = &sc.prims[i];
                    if blocked(meta_of(prim)) || (has_fill && !matches!(prim, Prim::Fill { .. })) {
                        continue;
                    }
                    if !push_shapes(prim, &mut shapes, &mut budget) {
                        whole = false;
                        break 'runs;
                    }
                }
            }
            row["geom"] = Value::Array(shapes);
            if !whole {
                row["geom_truncated"] = json!(true);
            }
        }
        rows.push(row);
    }
    Ok(json!({ "hits": rows }))
}

/// A new, empty drawing (`new_dxf`): the document and its units name (`$INSUNITS`).
pub(crate) fn new_document(v: &Value) -> Result<CadDocument, ApiErr> {
    let mut doc = CadDocument::new();
    let units = v.get("units").and_then(|x| x.as_str()).unwrap_or("mm");
    let code = match units.to_ascii_lowercase().as_str() {
        "mm" | "millimeters" => 4,
        "cm" | "centimeters" => 5,
        "m" | "meters" => 6,
        "km" | "kilometers" => 7,
        "in" | "inches" => 1,
        "ft" | "feet" => 2,
        "unitless" | "none" => 0,
        other => return Err(bad(format!("units: mm, cm, m, km, in, ft or unitless, not {other}"))),
    };
    doc.header.insertion_units = code;
    match v.get("template").and_then(|x| x.as_str()) {
        None | Some("") => {}
        // С25: the house sketch for Sikkatu (always millimetres)
        Some("house_sketch") => crate::sketch::make(&mut doc)?,
        Some(other) => return Err(bad(format!("template: house_sketch, not {other}"))),
    }
    Ok(doc)
}

// ------------------------------------------------------------------------------------------- blocks

/// Characters that a block name must not have (DXF table names).
const BAD_NAME_CHARS: &str = "<>/\\\":;?*|=`,";

/// `blocks`: the blocks a drawing has that a person can insert (not the layouts and the anonymous ones the
/// dimensions and hatches make), by name, with the number of entities in each.
pub(crate) fn blocks(doc: &CadDocument) -> Value {
    let mut rows: Vec<(String, usize)> = doc
        .block_records
        .iter()
        .filter(|b| !b.name.starts_with('*') && !b.name.is_empty())
        .map(|b| (b.name.clone(), doc.entities_in_block(&b.name).count()))
        .collect();
    rows.sort_by_key(|a| a.0.to_lowercase());
    json!({"blocks": rows.iter().map(|(n, c)| json!({"name": n, "entities": c})).collect::<Vec<_>>()})
}

/// `make_block`: `{name, handles: [...], base?: [x, y], insert?: true}`. The entities leave the drawing and become the
/// block `name` (moved so that `base`, by default the lower left corner of their box, is the block's origin); one
/// INSERT of the block stands where they were. With `"insert": false` nothing is put back (the block is only defined).
/// Returns the handles that were created (the INSERT) and the ones that went (the entities).
pub(crate) fn make_block(doc: &mut CadDocument, p: &Value) -> Result<(Vec<String>, Vec<String>, Map<String, Value>), ApiErr> {
    let name = p
        .get("name")
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad("params need \"name\" (the new block's name)"))?;
    if name.starts_with('*') || name.chars().any(|c| BAD_NAME_CHARS.contains(c) || c.is_control()) || name.chars().count() > 255 {
        return Err(bad(format!("{name:?} is not a block name (no leading *, none of {BAD_NAME_CHARS})")));
    }
    if doc.block_records.contains(name) {
        return Err(err("already_exists", format!("the drawing has a block named {name} already")));
    }
    let rows = p
        .get("handles")
        .and_then(|x| x.as_array())
        .filter(|a| !a.is_empty() && a.len() <= MAX_VERTICES)
        .ok_or_else(|| bad("params need \"handles\": [\"...\", ...] (the entities that make the block)"))?;
    let mut handles: Vec<Handle> = Vec::new();
    for r in rows {
        let t = r.as_str().ok_or_else(|| bad("\"handles\" are strings"))?;
        let h = parse_handle(t)?;
        if handles.contains(&h) {
            continue;
        }
        match doc.get_entity(h) {
            None => return Err(err("not_found", format!("no entity with handle {t}"))),
            Some(EntityType::Viewport(_) | EntityType::Block(_) | EntityType::BlockEnd(_)) => {
                return Err(not_supported(format!("{t} cannot be part of a block")))
            }
            Some(_) => handles.push(h),
        }
    }
    let mut lo = (f64::INFINITY, f64::INFINITY);
    for h in &handles {
        let bb = doc.get_entity(*h).expect("checked above").as_entity().bounding_box();
        lo = (lo.0.min(bb.min.x), lo.1.min(bb.min.y));
    }
    let base = match point(p, "base")? {
        Some(b) => b,
        None if lo.0.is_finite() && lo.1.is_finite() => Vector3::new(lo.0, lo.1, 0.0),
        None => Vector3::ZERO,
    };
    let insert = p.get("insert").and_then(|x| x.as_bool()).unwrap_or(true);

    let br_handle = doc.allocate_handle();
    let mut br = acadrust::tables::BlockRecord::new(name);
    br.handle = br_handle;
    br.block_entity_handle = doc.allocate_handle();
    br.block_end_handle = doc.allocate_handle();
    let layer = doc.get_entity(handles[0]).expect("checked above").as_entity().layer().to_string();
    let mut members: Vec<EntityType> = Vec::new();
    let mut gone: Vec<String> = Vec::new();
    for h in &handles {
        let mut e = doc.remove_entity(*h).expect("checked above");
        e.as_entity_mut().translate(Vector3::new(-base.x, -base.y, 0.0));
        let cm = e.common_mut();
        cm.handle = Handle::NULL;
        cm.owner_handle = br_handle;
        members.push(e);
        gone.push(key_of(*h));
    }
    doc.block_records
        .add(br)
        .map_err(|m| err("edit_failed", format!("cannot add the block {name}: {m}")))?;
    for e in members {
        doc.add_entity(e).map_err(|m| err("edit_failed", format!("cannot add an entity to the block: {m}")))?;
    }
    let mut made = Vec::new();
    if insert {
        let mut ins = EntityType::Insert(Insert::new(name, base));
        ins.as_entity_mut().set_layer(layer);
        let ih = doc.add_entity(ins).map_err(|m| err("edit_failed", format!("cannot insert the block: {m}")))?;
        made.push(key_of(ih));
    }
    let mut info = Map::new();
    info.insert("block".into(), json!(name));
    info.insert("base".into(), json!([base.x, base.y]));
    info.insert("entities".into(), json!(handles.len()));
    Ok((made, gone, info))
}

// ------------------------------------------------------------------------------------------ measure

/// Length of the arc of a polyline segment from `a` to `b` with `bulge` (tangent of a quarter of the sweep) and the
/// signed area between the arc and its chord (positive on the left of a to b, as the sweep is).
fn bulge_arc(a: (f64, f64), b: (f64, f64), bulge: f64) -> (f64, f64) {
    let chord = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    if bulge == 0.0 || chord == 0.0 {
        return (chord, 0.0);
    }
    let sweep = 4.0 * bulge.atan();
    let r = chord / (2.0 * (sweep / 2.0).sin().abs());
    (r * sweep.abs(), r * r / 2.0 * (sweep - sweep.sin()))
}

/// Perimeter (or length) and the area of a polyline with bulges. The area is of the closed shape.
fn polyline_numbers(pts: &[(f64, f64, f64)], closed: bool) -> (f64, f64) {
    let n = pts.len();
    let segs = if closed { n } else { n.saturating_sub(1) };
    let (mut len, mut shoelace, mut caps) = (0.0, 0.0, 0.0);
    for i in 0..segs {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let (l, cap) = bulge_arc((a.0, a.1), (b.0, b.1), a.2);
        len += l;
        caps += cap;
        shoelace += a.0 * b.1 - b.0 * a.1;
    }
    // the area of the shape the path closes (an open path is closed by the chord from its end to its start)
    if !closed && n > 2 {
        let (a, b) = (pts[n - 1], pts[0]);
        shoelace += a.0 * b.1 - b.0 * a.1;
    }
    ((len), (shoelace / 2.0 + caps).abs())
}

/// `measure {handle}`: the length / perimeter and the area of one entity, in drawing units and square units, with the
/// declared unit. Supports LINE, ARC, CIRCLE, ELLIPSE (a full one has an area), LWPOLYLINE (bulges are arcs; an open
/// one reports the area that its closing chord would enclose as `area_if_closed`).
pub(crate) fn measure(doc: &CadDocument, v: &Value) -> Result<Value, ApiErr> {
    let t = v
        .get("handle")
        .and_then(|x| x.as_str())
        .ok_or_else(|| bad("measure needs \"handle\""))?;
    let h = parse_handle(t)?;
    let ent = doc.get_entity(h).ok_or_else(|| err("not_found", format!("no entity with handle {t}")))?;
    let mut out = Map::new();
    out.insert("handle".into(), json!(key_of(h)));
    out.insert("type".into(), json!(type_name(ent)));
    out.insert("units".into(), json!(crate::scene_emit::ins_units_name(doc.header.insertion_units)));
    match ent {
        EntityType::Line(l) => {
            out.insert("length".into(), json!(((l.end.x - l.start.x).powi(2) + (l.end.y - l.start.y).powi(2) + (l.end.z - l.start.z).powi(2)).sqrt()));
        }
        EntityType::Circle(c) => {
            out.insert("perimeter".into(), json!(2.0 * std::f64::consts::PI * c.radius));
            out.insert("area".into(), json!(std::f64::consts::PI * c.radius * c.radius));
            out.insert("closed".into(), json!(true));
        }
        EntityType::Arc(a) => {
            let mut sweep = a.end_angle - a.start_angle;
            if sweep <= 0.0 {
                sweep += 2.0 * std::f64::consts::PI;
            }
            out.insert("length".into(), json!(a.radius * sweep));
            out.insert("sector_area".into(), json!(a.radius * a.radius * sweep / 2.0));
        }
        EntityType::Ellipse(e) => {
            let a = (e.major_axis.x.powi(2) + e.major_axis.y.powi(2) + e.major_axis.z.powi(2)).sqrt();
            let b = a * e.minor_axis_ratio;
            let full = (e.end_parameter - e.start_parameter - 2.0 * std::f64::consts::PI).abs() < 1e-9 || (e.start_parameter == 0.0 && e.end_parameter == 0.0);
            if !full {
                return Err(not_supported("only a full ellipse is measured"));
            }
            // Ramanujan's second approximation of the perimeter
            let hh = ((a - b) / (a + b)).powi(2);
            out.insert("perimeter".into(), json!(std::f64::consts::PI * (a + b) * (1.0 + 3.0 * hh / (10.0 + (4.0 - 3.0 * hh).sqrt()))));
            out.insert("area".into(), json!(std::f64::consts::PI * a * b));
            out.insert("closed".into(), json!(true));
        }
        EntityType::LwPolyline(p) => {
            let pts: Vec<(f64, f64, f64)> = p.vertices.iter().map(|x| (x.location.x, x.location.y, x.bulge)).collect();
            if pts.len() < 2 {
                return Err(bad("the polyline has fewer than two points"));
            }
            let (len, area) = polyline_numbers(&pts, p.is_closed);
            out.insert("closed".into(), json!(p.is_closed));
            if p.is_closed {
                out.insert("perimeter".into(), json!(len));
                out.insert("area".into(), json!(area));
            } else {
                out.insert("length".into(), json!(len));
                if pts.len() > 2 {
                    out.insert("area_if_closed".into(), json!(area));
                }
            }
        }
        other => {
            return Err(not_supported(format!(
                "{} is not measured (LINE, ARC, CIRCLE, ELLIPSE and LWPOLYLINE are)",
                type_name(other)
            )))
        }
    }
    Ok(Value::Object(out))
}
