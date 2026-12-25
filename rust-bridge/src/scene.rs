// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Scene builder: turns an acadrust CadDocument into flat render primitives
//! (spec section 5.1). Coordinates are WCS (OCS->WCS by arbitrary-axis
//! algorithm). No JNI/Android here — shared by JVM, HTTP API and CLI.
use acadrust::types::Vector3;
use serde_json::{json, Value};
use std::collections::HashMap;

/// Common metadata carried by every primitive (spec 5.1): handle (DXF code 5,
/// uppercase hex without 0x; INSERT descendants get "<insert>/<inner>"),
/// layer, resolved color (0xRRGGBB int), GUID from XDATA SKT, source type.
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub h: String,
    pub l: String,
    pub col: u32,
    pub g: Option<String>,
    pub ty: String,
    /// Line weight in 1/100 mm. While the scene is built it is what the entity says (-1 by layer, -2 by block,
    /// -3 default); `scene_emit::resolve_line_weights` turns it into the weight the line is really drawn with.
    pub lw: i16,
    /// Geometric width in drawing units (a polyline with a width), 0 = a plain line.
    pub gw: f64,
    /// The linetype pattern in drawing units (positive dash, negative gap, zero dot), already scaled by LTSCALE and the
    /// entity's own scale; empty = a solid line. While the scene is built it is empty: `scene_emit::resolve_line_types`
    /// fills it from [`Meta::ltn`] and [`Meta::lts`].
    pub lt: Vec<f64>,
    /// The linetype name the entity says ("" and "ByLayer" take the layer's, "ByBlock" the insert's). Not written out.
    pub ltn: String,
    /// The linetype scale of the entity itself. Not written out.
    pub lts: f64,
}

/// The weight of a line that says nothing (0.25 mm). A primitive with this weight carries no `lw` key.
pub const DEFAULT_LINE_WEIGHT: i16 = 25;

#[derive(Debug, Clone)]
pub enum Prim {
    Line { p: [f64; 6], meta: Meta },
    Poly { p: Vec<f64>, closed: bool, meta: Meta },
    Circle { c: [f64; 3], r: f64, meta: Meta },
    Arc { c: [f64; 3], r: f64, a0: f64, a1: f64, meta: Meta },
    /// One row of letters: `p` is the left end of its baseline (С22: the alignment of the file is already applied),
    /// `h` the height of a capital, `rot` degrees, `w` the width the row was laid out with when its place depended on
    /// it (centred, right, fitted, a width factor): a drawer with another font stretches its row to it, so the text
    /// stays where the file put it. `None`: left on its baseline, any width will do.
    Text { p: [f64; 3], s: String, h: f64, rot: f64, w: Option<f64>, meta: Meta },
    Point { p: [f64; 3], meta: Meta },
    Face { p: Vec<f64>, fill: bool, inv: u32, meta: Meta },
    /// The surface of a body: `idx` has three corners of `p` to a triangle. It is seen in 3D; on the flat sheet the edges
    /// of the body stand for it, which come beside it as lines.
    Mesh { p: Vec<f64>, idx: Vec<u32>, meta: Meta },
    /// A picture of a file: `at` are its lower left, lower right and upper left corners, `edge` the outline that is shown
    /// of it, `file` where it lies. Its frame comes beside it as a line.
    Image { at: Vec<f64>, edge: Vec<f64>, file: String, meta: Meta },
    /// A filled region (hatch): closed loops as flat x, y, z lists; the even-odd rule decides what is inside.
    Fill { loops: Vec<Vec<f64>>, meta: Meta },
}

fn meta_json(m: &Meta) -> Value {
    let mut v = json!({"h": m.h, "l": m.l, "col": m.col, "g": m.g, "ty": m.ty});
    // Only what differs from the default is written, so scenes of drawings without weights stay as they were.
    if m.lw >= 0 && m.lw != DEFAULT_LINE_WEIGHT {
        v["lw"] = json!(m.lw);
    }
    if m.gw > 0.0 {
        v["gw"] = json!(m.gw);
    }
    if !m.lt.is_empty() {
        v["lt"] = json!(m.lt);
    }
    v
}

fn merge(mut v: Value, m: &Meta) -> Value {
    if let Some(obj) = v.as_object_mut() {
        if let Some(meta) = meta_json(m).as_object() {
            // Fix H1: the common meta keys (h,l,col,g,ty) must never overwrite
            // a primitive's own key. `obj.extend` used to do exactly that for
            // TEXT: its height `h` was replaced by the handle string.
            for (k, val) in meta {
                let prev = obj.insert(k.clone(), val.clone());
                debug_assert!(prev.is_none(), "scene JSON key collision on {k:?}");
            }
        }
    }
    v
}

impl Prim {
    pub fn to_json(&self) -> Value {
        match self {
            Prim::Line { p, meta } => merge(json!({"k":"LINE","p":p.to_vec()}), meta),
            Prim::Poly { p, closed, meta } => merge(json!({"k":"POLY","p":p,"closed":closed}), meta),
            Prim::Circle { c, r, meta } => merge(json!({"k":"CIRCLE","c":c.to_vec(),"r":r}), meta),
            Prim::Arc { c, r, a0, a1, meta } => {
                merge(json!({"k":"ARC","c":c.to_vec(),"r":r,"a0":a0,"a1":a1}), meta)
            }
            Prim::Text { p, s, h, rot, w, meta } => {
                // Fix H1: text height is `ht` — `h` is the common handle field.
                let mut v = json!({"k":"TEXT","p":p.to_vec(),"s":s,"ht":h,"rot":rot});
                // С22: only where the place of the row depended on its width, so plain texts stay as they were
                if let Some(w) = w.filter(|w| w.is_finite()) {
                    v["w"] = json!(w);
                }
                merge(v, meta)
            }
            Prim::Point { p, meta } => merge(json!({"k":"POINT","p":p.to_vec()}), meta),
            Prim::Face { p, fill, inv, meta } => {
                merge(json!({"k":"FACE","p":p,"fill":fill,"inv":inv}), meta)
            }
            // on the flat sheet its edges stand for it: only that it is there is told
            Prim::Mesh { idx, meta, .. } => merge(json!({"k":"MESH","triangles":idx.len() / 3}), meta),
            Prim::Image { at, edge, file, meta } => merge(json!({"k":"IMAGE","at":at,"edge":edge,"file":file}), meta),
            Prim::Fill { loops, meta } => merge(json!({"k":"FILL","loops":loops}), meta),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LayerInfo {
    pub name: String,
    pub color: u32,
    pub ltype: String,
    pub off: bool,
    pub frozen: bool,
}

impl LayerInfo {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "color": self.color,
            "type": self.ltype,
            "off": self.off,
            "frozen": self.frozen,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub prims: Vec<Prim>,
    pub layers: Vec<LayerInfo>,
    pub counts: HashMap<String, usize>,
    pub unsupported: HashMap<String, usize>,
    pub units: Option<String>,
    pub bounds: [f64; 6],
    pub declared_bounds: Option<[f64; 6]>,
    /// Fix H2: robust initial viewport `[minx, miny, maxx, maxy]`, present only
    /// when a few far-away primitives would shrink the real drawing to a speck
    /// (see `scene_emit::view_bounds`). `None` = fit `declared_bounds`/`bounds`.
    pub view_bounds: Option<[f64; 4]>,
    pub truncated: bool,
    /// Scene-level warnings (spec 5.6): e.g. `solid3d_not_meshed` for ACIS
    /// bodies that render as bbox faces instead of a real mesh.
    pub warnings: Vec<Value>,
    /// Something in it is drawn as the rest of the drawing is (a line without an end), or stands in another file: a change
    /// of one object may change how others look.
    pub tied: bool,
}

impl Scene {
    pub fn to_json(&self) -> Value {
        let mut out = self.about_json();
        out["prims"] = Value::Array(self.prims.iter().map(|p| p.to_json()).collect());
        out
    }

    /// Everything but the primitives.
    pub(crate) fn about_json(&self) -> Value {
        let layers: Vec<Value> = self.layers.iter().map(|l| l.to_json()).collect();
        let mut out = json!({
            "layers": layers,
            "counts": self.counts,
            "unsupported": self.unsupported,
            "units": self.units,
            "bounds": self.bounds.to_vec(),
            "declared_bounds": self.declared_bounds,
            "truncated": self.truncated,
        });
        // A6: emit the `warnings` key only when there are entries, so golden
        // dumps of scenes without ACIS bodies stay byte-identical.
        // H2: same idea — key appears only when it differs from plain bounds.
        if let Some(vb) = self.view_bounds {
            out["view_bounds"] = json!(vb.to_vec());
        }
        if !self.warnings.is_empty() {
            out["warnings"] = Value::Array(self.warnings.clone());
        }
        out
    }
}

pub(crate) fn normalize(v: Vector3) -> Vector3 {
    let len = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if len < 1e-12 { Vector3::new(0.0, 0.0, 1.0) } else { Vector3::new(v.x / len, v.y / len, v.z / len) }
}

pub(crate) fn cross(a: Vector3, b: Vector3) -> Vector3 {
    Vector3::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

