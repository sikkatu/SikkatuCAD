// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Operations `view`, `view_set` and `mesh_buffers` (spec 7.3 - 7.5).
//!
//! `view` turns a JSON request (camera, filter, section, highlight, colouring)
//! into a PNG plus an id buffer; `view_set` renders several views into one
//! contact sheet; `mesh_buffers` hands the geometry itself to the OpenGL ES
//! viewer. Everything works on a [`ViewSource`]: an IFC model or a drawing.
//!
//! Binary replies are *bundles*: `[u32 len][json]` then, for every further
//! part, `[u32 len][bytes]`; lengths are little-endian. `view`: json, png,
//! then (when asked for) the raw id buffer `w*h` u32 LE. `view_set`: json,
//! png.
use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{json, Value};

pub use crate::ifc_doc::ApiErr;
use crate::raster::camera::{BBox, Camera, Projector, V3};
use crate::raster::clip::Section;
use crate::raster::png::{contact_sheet, text_height, text_width, Canvas};
use crate::raster::{render, Frame, RenderOpt, Style};
use crate::render_scene::{RenderScene, SceneKind};

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

// ------------------------------------------------------------ the source

/// A building storey as the view needs it.
#[derive(Clone, Debug)]
pub struct Storey {
    pub name: String,
    pub elevation_m: Option<f64>,
}

/// What happened to the openings (`IfcRelVoidsElement`) in a scene.
#[derive(Clone, Copy, Debug, Default)]
pub struct OpeningsInfo {
    /// Hosts drawn with their openings cut out.
    pub cut: usize,
    /// Hosts whose cut failed and that are drawn gross.
    pub fallback: usize,
    /// Milliseconds the net geometry took (first call only; later calls reuse it).
    pub ms: u128,
    /// The model has openings and the scene shows them cut.
    pub applied: bool,
}

/// Mesh health of an IFC model (spec 6.4), repeated in every view reply.
#[derive(Clone, Debug)]
pub struct Health {
    pub verdict: Option<&'static str>,
    pub ok: usize,
    pub failed: usize,
    pub empty: usize,
}

/// What `view` needs from a document. Implemented by `IfcDoc` and by the
/// drawing wrapper in `api.rs`.
pub trait ViewSource {
    /// The gross scene: every body as the file models it, openings not cut.
    fn scene(&self) -> &RenderScene;
    /// The scene to draw. With `cut_openings`, walls and slabs have their
    /// doors and windows cut out (net geometry) where the library can do it.
    fn scene_for(&self, cut_openings: bool) -> (&RenderScene, OpeningsInfo) {
        let _ = cut_openings;
        (self.scene(), OpeningsInfo::default())
    }
    fn storeys(&self) -> Vec<Storey>;
    fn health(&self) -> Option<Health>;
    /// Draw indices selected by an IFC selector (`IfcWall, Pset_X.Y=1`).
    fn select_draws(&self, selector: &str) -> Result<Vec<usize>, ApiErr>;
    /// Text of a property path for every draw (`Pset_WallCommon.FireRating`),
    /// `None` where the element has no such value.
    fn property_texts(&self, path: &str) -> Result<Vec<Option<String>>, ApiErr>;
    /// What one coordinate unit of the scene is (`"m"` for IFC, the drawing's own unit for DXF/DWG), if known.
    fn unit_label(&self) -> Option<String> {
        None
    }
}

// --------------------------------------------------------------- bundles

/// `[u32 len][part]` for each part.
pub fn pack(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(parts.iter().map(|p| p.len() + 4).sum());
    for p in parts {
        out.extend_from_slice(&(p.len() as u32).to_le_bytes());
        out.extend_from_slice(p);
    }
    out
}

/// Inverse of [`pack`] (used by tests, `cadtool` and any Kotlin port).
pub fn unpack(bytes: &[u8]) -> Result<Vec<&[u8]>, String> {
    let mut parts = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        if pos + 4 > bytes.len() {
            return Err("truncated bundle header".into());
        }
        let n = u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        pos += 4;
        if pos + n > bytes.len() {
            return Err("truncated bundle part".into());
        }
        parts.push(&bytes[pos..pos + n]);
        pos += n;
    }
    Ok(parts)
}

pub struct ViewOut {
    /// The reply JSON (without the `binary` markers `cb_call` adds).
    pub json: Value,
    pub png: Vec<u8>,
    /// Raw `u32` LE id buffer, when asked for.
    pub ids: Option<Vec<u8>>,
}

impl ViewOut {
    /// What `cb_call_bytes` returns.
    pub fn bundle(&self) -> Vec<u8> {
        let j = self.json.to_string();
        let mut parts: Vec<&[u8]> = vec![j.as_bytes()];
        if !self.png.is_empty() {
            parts.push(&self.png);
        }
        if let Some(ids) = &self.ids {
            parts.push(ids);
        }
        pack(&parts)
    }

    /// What `cb_call` returns: the JSON, and where the bytes are.
    pub fn reply(&self) -> Value {
        let mut v = self.json.clone();
        v["binary"] = json!(true);
        v["png_bytes"] = json!(self.png.len());
        v["fetch_with"] = json!("cb_call_bytes");
        v
    }
}

// --------------------------------------------------------------- parsing

fn num(v: &Value, what: &str) -> Result<f64, ApiErr> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| err("bad_args", format!("{what} must be a finite number")))
}

fn vec3(v: &Value, what: &str) -> Result<V3, ApiErr> {
    let a = v
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or_else(|| err("bad_args", format!("{what} must be [x, y, z]")))?;
    Ok([num(&a[0], what)?, num(&a[1], what)?, num(&a[2], what)?])
}

fn size_of(v: Option<&Value>, default: (usize, usize), lo: usize, hi: usize) -> Result<(usize, usize), ApiErr> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(default) };
    let a = v
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or_else(|| err("bad_args", "size must be [width, height]"))?;
    let w = a[0].as_u64().ok_or_else(|| err("bad_args", "size: width must be a whole number"))? as usize;
    let h = a[1].as_u64().ok_or_else(|| err("bad_args", "size: height must be a whole number"))? as usize;
    if w < lo || h < lo || w > hi || h > hi || w * h > 8_400_000 {
        return Err(err("bad_args", format!("size must be {lo}..{hi} per side and at most 8.4 million pixels")));
    }
    Ok((w, h))
}

/// `#rrggbb`, `rrggbb` or `#rgb`.
pub fn parse_colour(s: &str) -> Option<[u8; 3]> {
    let t = s.trim().trim_start_matches('#');
    let h = |i: usize, n: usize| u8::from_str_radix(&t[i..i + n], 16).ok();
    match t.len() {
        6 if t.is_ascii() => Some([h(0, 2)?, h(2, 2)?, h(4, 2)?]),
        3 if t.is_ascii() => Some([h(0, 1)? * 17, h(1, 1)? * 17, h(2, 1)? * 17]),
        _ => None,
    }
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn parse_section(v: Option<&Value>) -> Result<Option<Section>, ApiErr> {
    let Some(v) = v.filter(|v| !v.is_null()) else { return Ok(None) };
    let axis = match v.get("axis").and_then(|a| a.as_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("x") => 0,
        Some("y") => 1,
        Some("z") => 2,
        _ => return Err(err("bad_args", "section.axis must be \"x\", \"y\" or \"z\"")),
    };
    let at = num(v.get("at").ok_or_else(|| err("bad_args", "section needs \"at\" (metres)"))?, "section.at")?;
    let keep_below = match v.get("keep").and_then(|k| k.as_str()) {
        None | Some("below") => true,
        Some("above") => false,
        Some(o) => return Err(err("bad_args", format!("section.keep must be \"below\" or \"above\", not {o:?}"))),
    };
    Ok(Some(Section { axis, at, keep_below }))
}

fn section_json(s: &Option<Section>) -> Value {
    match s {
        None => Value::Null,
        Some(s) => {
            let axis = ["x", "y", "z"][s.axis];
            let keep = if s.keep_below { "below" } else { "above" };
            json!({"axis": axis, "at": s.at, "keep": keep})
        }
    }
}

// ------------------------------------------------------- colours / legend

const PALETTE: [[u8; 3]; 12] = [
    [0x4E, 0x79, 0xA7], [0xF2, 0x8E, 0x2B], [0xE1, 0x57, 0x59], [0x76, 0xB7, 0xB2],
    [0x59, 0xA1, 0x4F], [0xED, 0xC9, 0x48], [0xB0, 0x7A, 0xA1], [0xFF, 0x9D, 0xA7],
    [0x9C, 0x75, 0x5F], [0x1F, 0x9E, 0x89], [0x7B, 0x6F, 0xD6], [0xA0, 0xA8, 0xB0],
];
const GREY: [u8; 3] = [0xC9, 0xCE, 0xD6];

fn hash_colour(s: &str) -> [u8; 3] {
    let mut h: u32 = 0x811C_9DC5;
    for b in s.bytes() {
        h = (h ^ b as u32).wrapping_mul(16_777_619);
    }
    PALETTE[(h % 11) as usize]
}

/// Colour of the cut faces of a class in a section, when it is not the common dark one:
/// windows and doors show up in plan in their own (darker) colours.
fn class_cap(class: &str, rgb: [u8; 3]) -> Option<[u8; 3]> {
    match class.to_ascii_lowercase().as_str() {
        "ifcwindow" | "ifcdoor" | "ifccurtainwall" => Some(mix(rgb, [0, 0, 0], 0.45)),
        _ => None,
    }
}

/// Colour and opacity of an IFC class (or DXF type) in `color_by: "class"`.
pub fn class_style(class: &str) -> ([u8; 3], f32) {
    let c = class.to_ascii_lowercase();
    let rgb = |r: u8, g: u8, b: u8| [r, g, b];
    match c.as_str() {
        "ifcwall" | "ifcwallstandardcase" | "ifcwallelementedcase" => (rgb(0xE9, 0xE4, 0xD8), 1.0),
        "ifcslab" => (rgb(0xB9, 0xBE, 0xC6), 1.0),
        "ifcroof" => (rgb(0xC0, 0x67, 0x4B), 1.0),
        "ifcwindow" => (rgb(0x8E, 0xC5, 0xE8), 0.55),
        "ifcdoor" => (rgb(0x9A, 0x6B, 0x3F), 1.0),
        "ifccolumn" => (rgb(0xD0, 0xA0, 0x50), 1.0),
        "ifcbeam" => (rgb(0xC4, 0x8B, 0x3C), 1.0),
        "ifcstair" | "ifcstairflight" | "ifcramp" | "ifcrampflight" => (rgb(0xA3, 0xA3, 0xA3), 1.0),
        "ifcrailing" => (rgb(0x7A, 0x7F, 0x87), 1.0),
        "ifccovering" => (rgb(0xD9, 0xD2, 0xC0), 1.0),
        "ifcfurnishingelement" | "ifcfurniture" => (rgb(0xC9, 0xA2, 0x7A), 1.0),
        "ifccurtainwall" => (rgb(0x9F, 0xD0, 0xE8), 0.5),
        "ifcplate" | "ifcmember" => (rgb(0x8F, 0xA3, 0xB8), 1.0),
        "ifcspace" => (rgb(0x7F, 0xC8, 0xA9), 0.35),
        "ifcsite" | "ifcgeographicelement" => (rgb(0xC9, 0xD3, 0xB4), 1.0),
        "ifcbuildingelementproxy" => (rgb(0xB8, 0xA9, 0x9A), 1.0),
        _ if c.starts_with("ifcduct") => (rgb(0x58, 0xA6, 0xD6), 1.0),
        _ if c.starts_with("ifcpipe") => (rgb(0x57, 0xB3, 0x5E), 1.0),
        _ if c.starts_with("ifccable") => (rgb(0xE3, 0xA5, 0x3A), 1.0),
        _ if c.starts_with("ifcairterminal") => (rgb(0x7C, 0xC4, 0xE8), 1.0),
        _ if c.starts_with("ifcflow") => (rgb(0x9B, 0x7F, 0xD1), 1.0),
        _ => (hash_colour(class), 1.0),
    }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

fn short_class(class: &str) -> &str {
    let c = class.strip_prefix("Ifc").or_else(|| class.strip_prefix("IFC")).unwrap_or(class);
    c.strip_suffix("StandardCase").filter(|c| !c.is_empty()).unwrap_or(c)
}

// ------------------------------------------------------------------ plan

/// Which draws are shown and how they are painted: everything about a view
/// that does not depend on the camera.
struct Plan {
    styles: Vec<Style>,
    legend: Vec<Value>,
    filtered_out: usize,
    unknown_guids: Vec<String>,
    highlighted: Vec<usize>,
    /// Box of the shown draws (the scene's box when nothing is shown).
    bbox: BBox,
    /// Storey named by `filter.storey`, if any (its elevation sets the walk height).
    storey_elevation: Option<f64>,
    /// `filter.isolate_guids` was used: the caller named what to look at, the
    /// frame is exactly that.
    isolated: bool,
    /// How the frame was chosen (`apply_fit`).
    fit: FitInfo,
    /// `lineweights` (default true, С24): the lines of a drawing are drawn with their weights, as on the screen (see
    /// `RenderOpt::lineweights`); `false`: every line one pixel.
    lineweights: bool,
}

/// The box the camera frames. `bbox` of the plan is the full box of the shown
/// draws, or the box of their bulk when a few stray ones would shrink the rest
/// to a speck (a drawing with entities millions of units away).
#[derive(Clone, Debug)]
struct FitInfo {
    /// `"all"` (everything is in frame) or `"core"` (far-away draws are out of frame).
    mode: &'static str,
    full: BBox,
    /// Shown draws that lie entirely outside the framed box.
    hidden: usize,
}

fn guid_list(v: Option<&Value>, what: &str) -> Result<Vec<String>, ApiErr> {
    match v {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::String(s)) => Ok(vec![s.clone()]),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| x.as_str().map(str::to_string).ok_or_else(|| err("bad_args", format!("{what} must be strings"))))
            .collect(),
        Some(_) => Err(err("bad_args", format!("{what} must be an array of strings"))),
    }
}

fn make_plan(src: &dyn ViewSource, scene: &RenderScene, req: &Value) -> Result<Plan, ApiErr> {
    let n = scene.draws.len();
    let mut visible = vec![true; n];
    let mut unknown: Vec<String> = Vec::new();
    let mut storey_elevation = None;
    let filter = req.get("filter").filter(|f| !f.is_null());
    if let Some(f) = filter {
        if !f.is_object() {
            return Err(err("bad_args", "filter must be an object"));
        }
    }
    let f = |k: &str| filter.and_then(|f| f.get(k)).filter(|v| !v.is_null());

    // classes (or the default hide list), storey, selector
    let classes = guid_list(f("classes"), "filter.classes")?;
    let selector = f("selector").map(|s| s.as_str().ok_or_else(|| err("bad_args", "filter.selector must be a string"))).transpose()?;
    if !classes.is_empty() {
        let want: HashSet<String> = classes.iter().map(|c| c.to_ascii_lowercase()).collect();
        for (i, info) in scene.infos.iter().enumerate() {
            visible[i] = want.contains(&info.class.to_ascii_lowercase());
        }
    } else if selector.is_none() && scene.kind == SceneKind::Ifc {
        // Rooms, voids and virtual elements are not what people mean by "the building".
        for (i, info) in scene.infos.iter().enumerate() {
            let c = info.class.to_ascii_lowercase();
            if c == "ifcspace" || c == "ifcopeningelement" || c == "ifcvirtualelement" {
                visible[i] = false;
            }
        }
    }
    if let Some(sel) = selector {
        let picked: HashSet<usize> = src.select_draws(sel)?.into_iter().collect();
        for (i, v) in visible.iter_mut().enumerate() {
            *v &= picked.contains(&i);
        }
    }
    if let Some(s) = f("storey") {
        let name = s.as_str().ok_or_else(|| err("bad_args", "filter.storey must be a string"))?;
        let storeys = src.storeys();
        if let Some(st) = storeys.iter().find(|st| st.name.eq_ignore_ascii_case(name)) {
            storey_elevation = st.elevation_m;
        } else {
            let known: Vec<&str> = storeys.iter().map(|s| s.name.as_str()).collect();
            return Err(err("not_found", format!("no storey named {name:?}; storeys: {known:?}")));
        }
        for (i, info) in scene.infos.iter().enumerate() {
            visible[i] &= info.storey.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(name));
        }
    }
    for g in guid_list(f("hide_guids"), "filter.hide_guids")? {
        match scene.find_guid(&g) {
            Some(i) => visible[i] = false,
            None => unknown.push(g),
        }
    }
    let isolate = guid_list(f("isolate_guids"), "filter.isolate_guids")?;
    let isolated = !isolate.is_empty();
    if isolated {
        let mut keep = vec![false; n];
        for g in isolate {
            match scene.find_guid(&g) {
                Some(i) => keep[i] = true,
                None => unknown.push(g),
            }
        }
        visible = keep;
    }

    // colours
    let color_by = req.get("color_by").and_then(|c| c.as_str()).unwrap_or("class");
    let mut styles: Vec<Style> = (0..n).map(|_| Style::solid(GREY)).collect();
    let mut legend: Vec<Value> = Vec::new();
    let class_of = |i: usize| class_style(&scene.infos[i].class);
    match color_by {
        "none" => {}
        "model" => {
            for i in 0..n {
                match scene.draws[i].file_rgba {
                    Some(c) => {
                        let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                        styles[i].rgb = [b(c[0]), b(c[1]), b(c[2])];
                        styles[i].alpha = c[3].clamp(0.0, 1.0);
                    }
                    None => {
                        let (rgb, a) = class_of(i);
                        styles[i].rgb = rgb;
                        styles[i].alpha = a;
                    }
                }
            }
        }
        "class" => {
            let mut seen: BTreeMap<String, ([u8; 3], usize)> = BTreeMap::new();
            for i in 0..n {
                let (rgb, a) = class_of(i);
                styles[i].rgb = rgb;
                styles[i].alpha = a;
                styles[i].cap = class_cap(&scene.infos[i].class, rgb);
                if visible[i] {
                    seen.entry(scene.infos[i].class.clone()).or_insert((rgb, 0)).1 += 1;
                }
            }
            for (class, (rgb, count)) in seen {
                legend.push(json!({"color": hex(rgb), "label": class, "count": count}));
            }
        }
        "storey" => {
            let mut order: Vec<String> = src.storeys().into_iter().map(|s| s.name).collect();
            for info in &scene.infos {
                if let Some(s) = &info.storey {
                    if !order.contains(s) {
                        order.push(s.clone());
                    }
                }
            }
            let colour_of_storey = |s: &str| order.iter().position(|o| o == s).map(|k| PALETTE[k % 11]);
            let mut count: HashMap<String, usize> = HashMap::new();
            let mut none = 0usize;
            for i in 0..n {
                match scene.infos[i].storey.as_deref().and_then(|s| colour_of_storey(s).map(|c| (s, c))) {
                    Some((s, c)) => {
                        styles[i].rgb = c;
                        if visible[i] {
                            *count.entry(s.to_string()).or_insert(0) += 1;
                        }
                    }
                    None => {
                        if visible[i] {
                            none += 1;
                        }
                    }
                }
            }
            for s in &order {
                if let Some(k) = count.get(s) {
                    legend.push(json!({"color": hex(colour_of_storey(s).unwrap_or(GREY)), "label": s, "count": k}));
                }
            }
            if none > 0 {
                legend.push(json!({"color": hex(GREY), "label": "(no storey)", "count": none}));
            }
        }
        p if p.starts_with("property:") => {
            let path = &p["property:".len()..];
            if path.is_empty() {
                return Err(err("bad_args", "color_by \"property:\" needs a path, e.g. property:Pset_WallCommon.FireRating"));
            }
            let texts = src.property_texts(path)?;
            let mut freq: HashMap<&str, usize> = HashMap::new();
            for (i, t) in texts.iter().enumerate() {
                if visible[i] {
                    if let Some(t) = t {
                        *freq.entry(t.as_str()).or_insert(0) += 1;
                    }
                }
            }
            let mut ranked: Vec<(&str, usize)> = freq.into_iter().collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
            let colour_of_value: HashMap<&str, [u8; 3]> =
                ranked.iter().take(11).enumerate().map(|(k, (v, _))| (*v, PALETTE[k])).collect();
            let (mut none, mut other) = (0usize, 0usize);
            for (i, t) in texts.iter().enumerate() {
                match t.as_deref() {
                    None => {
                        if visible[i] {
                            none += 1;
                        }
                    }
                    Some(v) => match colour_of_value.get(v) {
                        Some(c) => styles[i].rgb = *c,
                        None => {
                            styles[i].rgb = PALETTE[11];
                            if visible[i] {
                                other += 1;
                            }
                        }
                    },
                }
            }
            for (v, c) in ranked.iter().take(11) {
                legend.push(json!({"color": hex(colour_of_value[v]), "label": v, "count": c}));
            }
            if other > 0 {
                legend.push(json!({"color": hex(PALETTE[11]), "label": "(other values)", "count": other}));
            }
            if none > 0 {
                legend.push(json!({"color": hex(GREY), "label": "(no value)", "count": none}));
            }
        }
        other => {
            return Err(err(
                "bad_args",
                format!("color_by must be class, storey, model, none or property:<Pset.Name>, not {other:?}"),
            ))
        }
    }

    // highlight (always shown, even when the filter would hide it)
    let mut highlighted: Vec<usize> = Vec::new();
    let mut hl_colour: HashMap<usize, [u8; 3]> = HashMap::new();
    let hl_items: Vec<&Value> = match req.get("highlight") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => a.iter().collect(),
        Some(o @ Value::Object(_)) => vec![o],
        Some(_) => return Err(err("bad_args", "highlight must be an array of {guids, color}")),
    };
    for h in hl_items {
        let colour = match h.get("color").and_then(|c| c.as_str()) {
            None => [0xFF, 0x3B, 0x30],
            Some(c) => parse_colour(c).ok_or_else(|| err("bad_args", format!("highlight.color {c:?} is not #rrggbb")))?,
        };
        let mut guids = guid_list(h.get("guids"), "highlight.guids")?;
        guids.extend(guid_list(h.get("guid"), "highlight.guid")?);
        for g in guids {
            match scene.find_guid(&g) {
                Some(i) => {
                    hl_colour.insert(i, colour);
                    highlighted.push(i);
                }
                None => unknown.push(g),
            }
        }
    }
    highlighted.sort_unstable();
    highlighted.dedup();
    if !highlighted.is_empty() && req.get("dim_others").and_then(|d| d.as_bool()) != Some(false) {
        for (i, s) in styles.iter_mut().enumerate() {
            if !hl_colour.contains_key(&i) {
                s.rgb = mix(s.rgb, [0xDD, 0xE1, 0xE6], 0.7);
            }
        }
    }
    for (i, c) in &hl_colour {
        styles[*i].rgb = *c;
        styles[*i].cap = Some(*c);
        styles[*i].alpha = 1.0;
        visible[*i] = true;
    }

    let mut bbox = BBox::EMPTY;
    let mut filtered_out = 0usize;
    for i in 0..n {
        styles[i].visible = visible[i];
        if visible[i] {
            bbox.union(&scene.draws[i].bbox);
        } else {
            filtered_out += 1;
        }
    }
    if bbox.is_empty() {
        bbox = scene.bbox;
    }
    unknown.sort();
    unknown.dedup();
    let fit = FitInfo { mode: "all", full: bbox, hidden: 0 };
    // С24: the lines of a drawing are as thick as on the screen unless the request says `lineweights: false`
    let lineweights = req.get("lineweights").and_then(|v| v.as_bool()).unwrap_or(true);
    Ok(Plan { styles, legend, filtered_out, unknown_guids: unknown, highlighted, bbox, storey_elevation, isolated, fit, lineweights })
}

/// Choose the frame of a picture: the box of the bulk of the shown draws when
/// stray far-away ones would shrink the rest (same rule as the app's "Fit"),
/// otherwise the full box. `"fit":"all"` in the request keeps the full box;
/// `filter.isolate_guids` always does. Highlighted draws stay in frame.
fn apply_fit(scene: &RenderScene, plan: &mut Plan, req: &Value) -> Result<(), ApiErr> {
    let all = match req.get("fit") {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) if s == "auto" => false,
        Some(Value::String(s)) if s == "all" => true,
        Some(_) => return Err(err("bad_args", "fit must be \"auto\" or \"all\"")),
    };
    if all || plan.isolated {
        return Ok(());
    }
    let shown: Vec<usize> = (0..scene.draws.len()).filter(|i| plan.styles[*i].visible).collect();
    let full = plan.bbox;
    if let Some(mut core) = scene.bulk_bbox(&shown, &full) {
        for &h in &plan.highlighted {
            core.union(&scene.draws[h].bbox);
        }
        let hidden = shown.iter().filter(|i| !core.intersects(&scene.draws[**i].bbox)).count();
        plan.bbox = core;
        plan.fit = FitInfo { mode: "core", full, hidden };
    }
    Ok(())
}

// ---------------------------------------------------------------- camera

fn unit_box() -> BBox {
    BBox { lo: [0.0; 3], hi: [1.0; 3] }
}

fn named_camera(name: &str, bb: &BBox, aspect: f64) -> Option<Camera> {
    if name == "bottom" {
        return Some(Camera::ortho_fit(bb, [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], aspect));
    }
    Camera::preset(name, bb, aspect)
}

/// The preset that looks at the cut face of a section from its open side.
fn section_view_name(s: &Section) -> &'static str {
    match (s.axis, s.keep_below) {
        (2, true) => "top",
        (2, false) => "bottom",
        (0, true) => "right",
        (0, false) => "left",
        (1, true) => "back",
        _ => "front",
    }
}

fn camera_json(cam: &Camera, label: &str) -> Value {
    json!({
        "preset": label,
        "eye": cam.eye,
        "target": cam.target,
        "up": cam.up,
        "projection": if cam.is_ortho() { "orthographic" } else { "perspective" },
        "fov": if cam.is_ortho() { Value::Null } else { json!(cam.fov_deg) },
        "ortho_height": cam.ortho_height,
        "near": cam.near,
        "far": cam.far,
    })
}

fn resolve_camera(
    spec: Option<&Value>,
    scene: &RenderScene,
    plan: &Plan,
    aspect: f64,
    section: &Option<Section>,
) -> Result<(Camera, String), ApiErr> {
    let bb = if plan.bbox.is_empty() { unit_box() } else { plan.bbox };
    let default_name = || -> &'static str {
        if let Some(s) = section {
            return section_view_name(s);
        }
        let ext = [bb.hi[0] - bb.lo[0], bb.hi[1] - bb.lo[1], bb.hi[2] - bb.lo[2]];
        if scene.kind == SceneKind::Cad && ext[2] < 0.01 * ext[0].max(ext[1]) {
            "top"
        } else {
            "iso_ne"
        }
    };
    let obj = match spec {
        None | Some(Value::Null) => None,
        Some(Value::Object(o)) => Some(o),
        Some(_) => return Err(err("bad_args", "camera must be an object")),
    };
    let get = |k: &str| obj.and_then(|o| o.get(k)).filter(|v| !v.is_null());
    let (mut cam, label) = if let Some(p) = get("preset") {
        let name = p.as_str().ok_or_else(|| err("bad_args", "camera.preset must be a string"))?;
        if name == "walk" {
            let at = match get("at") {
                Some(a) => {
                    let a = a.as_array().filter(|a| a.len() == 2).ok_or_else(|| err("bad_args", "camera.at must be [x, y]"))?;
                    [num(&a[0], "camera.at")?, num(&a[1], "camera.at")?]
                }
                None => [bb.centre()[0], bb.centre()[1]],
            };
            let floor = match get("floor") {
                Some(f) => num(f, "camera.floor")?,
                None => plan.storey_elevation.unwrap_or(scene.bbox.lo[2].min(bb.lo[2])),
            };
            let az = get("azimuth").map(|a| num(a, "camera.azimuth")).transpose()?.unwrap_or(0.0);
            let fov = get("fov").map(|a| num(a, "camera.fov")).transpose()?.unwrap_or(70.0);
            (Camera::walk(&bb, at, floor, az, fov), "walk".to_string())
        } else {
            let cam = named_camera(name, &bb, aspect).ok_or_else(|| {
                err("bad_args", format!("unknown camera.preset {name:?}; use top, front, back, left, right, iso_ne, iso_nw, iso_se, iso_sw or walk"))
            })?;
            (cam, name.to_string())
        }
    } else if let Some(eye) = get("eye") {
        let eye = vec3(eye, "camera.eye")?;
        let target = match get("target") {
            Some(t) => vec3(t, "camera.target")?,
            None => bb.centre(),
        };
        let up = match get("up") {
            Some(u) => vec3(u, "camera.up")?,
            None => [0.0, 0.0, 1.0],
        };
        let fov = get("fov").map(|a| num(a, "camera.fov")).transpose()?.unwrap_or(50.0);
        if (eye[0] - target[0]).abs() + (eye[1] - target[1]).abs() + (eye[2] - target[2]).abs() < 1e-9 {
            return Err(err("bad_args", "camera.eye and camera.target are the same point"));
        }
        (
            Camera { eye, target, up, fov_deg: fov.clamp(5.0, 120.0), ortho_height: None, near: 0.1, far: 1000.0 },
            "custom".to_string(),
        )
    } else if get("azimuth").is_some() || get("elevation").is_some() {
        let az = get("azimuth").map(|a| num(a, "camera.azimuth")).transpose()?.unwrap_or(45.0);
        let el = get("elevation").map(|a| num(a, "camera.elevation")).transpose()?.unwrap_or(30.0);
        let ortho = get("ortho").and_then(|o| o.as_bool()).unwrap_or(false);
        let fov = get("fov").map(|a| num(a, "camera.fov")).transpose()?.unwrap_or(50.0);
        (Camera::orbit(&bb, az, el, ortho, fov), "orbit".to_string())
    } else {
        let name = default_name();
        (named_camera(name, &bb, aspect).expect("default preset exists"), name.to_string())
    };
    if get("ortho").and_then(|o| o.as_bool()) == Some(true) {
        if let Some(h) = get("height") {
            let h = num(h, "camera.height")?;
            if h <= 0.0 {
                return Err(err("bad_args", "camera.height must be positive"));
            }
            cam.ortho_height = Some(h);
        }
    }
    if label == "custom" || get("height").is_some() {
        cam.near_far_for(&bb);
    }
    Ok((cam, label))
}

// ---------------------------------------------------------- frame helpers

fn pixel_counts(ids: &[u32], n: usize) -> Vec<u32> {
    let mut c = vec![0u32; n + 1];
    for id in ids {
        c[*id as usize] += 1;
    }
    c
}

fn ascii(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii() && !c.is_control() { c } else { '?' }).collect()
}

fn element_label(scene: &RenderScene, i: usize) -> String {
    let info = &scene.infos[i];
    let who = match info.name.as_deref().filter(|n| !n.is_empty()) {
        Some(n) => n.to_string(),
        None => info.guid.chars().take(6).collect(),
    };
    let mut s = ascii(&format!("{} {}", short_class(&info.class), who));
    s.truncate(26);
    s
}

/// Highlighted elements hidden behind others show through as a tint, so that
/// "highlight this wall" is never answered by a picture without it.
fn xray_overlay(canvas: &mut Canvas, main_ids: &[u32], scene: &RenderScene, plan: &Plan, cam: &Camera, section: &Option<Section>) {
    if plan.highlighted.is_empty() {
        return;
    }
    let hl: HashSet<usize> = plan.highlighted.iter().copied().collect();
    let mut styles = plan.styles.clone();
    for (i, s) in styles.iter_mut().enumerate() {
        s.visible = hl.contains(&i);
    }
    let mut opt = RenderOpt::new(canvas.w, canvas.h);
    opt.section = *section;
    opt.outlines = false;
    let only = render(scene, &styles, cam, &opt);
    for (p, id) in only.ids.iter().enumerate() {
        if *id != 0 && main_ids[p] != *id {
            let c = styles[*id as usize - 1].rgb;
            canvas.blend((p % canvas.w) as i64, (p / canvas.w) as i64, c, 0.6);
        }
    }
}

/// Names above highlighted elements (or above the biggest shown ones).
fn draw_labels(canvas: &mut Canvas, scene: &RenderScene, plan: &Plan, counts: &[u32], cam: &Camera) {
    let targets: Vec<usize> = if !plan.highlighted.is_empty() {
        plan.highlighted.iter().copied().take(24).collect()
    } else {
        let mut v: Vec<usize> = (0..scene.draws.len()).filter(|i| counts[*i + 1] > 0).collect();
        v.sort_by(|a, b| counts[*b + 1].cmp(&counts[*a + 1]).then(a.cmp(b)));
        v.truncate(8);
        v
    };
    let proj = Projector::new(cam, canvas.w, canvas.h);
    for i in targets {
        let bb = scene.draws[i].bbox;
        if bb.is_empty() {
            continue;
        }
        let c = bb.centre();
        let Some((x, y)) = proj.pixel_of([c[0], c[1], bb.hi[2]]) else { continue };
        let text = element_label(scene, i);
        let scale = if canvas.w >= 900 { 2 } else { 1 };
        let tw = text_width(&text, scale) as i64;
        let tx = (x as i64 - tw / 2).clamp(4, (canvas.w as i64 - tw - 4).max(4));
        let ty = (y as i64 - 6 * scale as i64 - text_height(scale) as i64).clamp(4, (canvas.h as i64 - 12).max(4));
        canvas.draw_text(tx, ty, &text, scale, [0xFF, 0xFF, 0xFF], Some(([0x1B, 0x1F, 0x27], 0.8)));
    }
}

/// The big red banner of spec 7.8 plus a small line under it.
fn draw_banner(canvas: &mut Canvas, title: &str, detail: &str) {
    let scale = ((canvas.w as f64 * 0.8) / text_width(title, 1) as f64).floor().max(1.0) as usize;
    let th = text_height(scale) as i64;
    let y = (canvas.h as i64 - th) / 2;
    canvas.fill_rect(0, y - 3 * scale as i64, canvas.w as i64, th + 6 * scale as i64 + 14 + 6, [0xB0, 0x1E, 0x1E], 0.82);
    let x = (canvas.w as i64 - text_width(title, scale) as i64) / 2;
    canvas.draw_text(x, y, title, scale, [0xFF, 0xFF, 0xFF], None);
    let ds = (scale / 4).max(1);
    let dw = text_width(detail, ds) as i64;
    canvas.draw_text((canvas.w as i64 - dw) / 2, y + th + 4 * scale as i64 / 2, detail, ds, [0xFF, 0xE0, 0xE0], None);
}

/// A one-line note at the bottom of a picture that was framed on the bulk of
/// the model: some far-away objects are out of frame (`"fit":"all"` shows them).
fn draw_fit_note(canvas: &mut Canvas, hidden: usize) {
    let text = format!("ZOOMED TO THE MAIN PART: {hidden} FAR OBJECTS OUT OF FRAME");
    let mut scale = 2usize;
    while scale > 1 && text_width(&text, scale) as i64 > canvas.w as i64 - 12 {
        scale -= 1;
    }
    let th = text_height(scale) as i64;
    canvas.draw_text(6, canvas.h as i64 - th - 6, &text, scale, [0xFF, 0xFF, 0xFF], Some(([0x37, 0x47, 0x4F], 0.85)));
}

fn banner_for(health: &Option<Health>, scene: &RenderScene, shown: usize) -> Option<(String, String)> {
    if let Some(h) = health {
        match h.verdict {
            Some("model_broken") => {
                return Some((
                    "MODEL BROKEN".into(),
                    format!("{} OF {} PRODUCTS FAILED TO BUILD", h.failed, h.ok + h.failed),
                ))
            }
            Some("suspect_units") => {
                return Some(("CHECK UNITS".into(), "MODEL IS TINY OR HUGE FOR A BUILDING".into()))
            }
            _ => {}
        }
    }
    if scene.draws.is_empty() || shown == 0 {
        return Some(("NO GEOMETRY".into(), "NOTHING TO DRAW WITH THIS FILTER".into()));
    }
    None
}

fn render_one(scene: &RenderScene, plan: &Plan, cam: &Camera, section: &Option<Section>, w: usize, h: usize) -> Frame {
    let mut opt = RenderOpt::new(w, h);
    opt.section = *section;
    opt.lineweights = plan.lineweights;
    render(scene, &plan.styles, cam, &opt)
}

fn health_json(h: &Option<Health>) -> Value {
    match h {
        None => Value::Null,
        Some(h) => json!({"verdict": h.verdict, "ok": h.ok, "failed": h.failed, "empty": h.empty}),
    }
}

fn want_cut(req: &Value) -> Result<bool, ApiErr> {
    match req.get("openings") {
        None | Some(Value::Null) => Ok(true),
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::String(s)) if s == "cut" => Ok(true),
        Some(Value::String(s)) if s == "ignore" || s == "gross" => Ok(false),
        Some(_) => Err(err("bad_args", "openings must be true / false, \"cut\" or \"ignore\"")),
    }
}

/// `[minx, miny, minz, maxx, maxy, maxz]`, or null for an empty box.
pub fn bbox_json(b: &BBox) -> Value {
    if b.is_empty() {
        Value::Null
    } else {
        json!([b.lo[0], b.lo[1], b.lo[2], b.hi[0], b.hi[1], b.hi[2]])
    }
}

fn common_json(scene: &RenderScene, plan: &Plan, health: &Option<Health>, op: &OpeningsInfo) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    m.insert("legend".into(), Value::Array(plan.legend.clone()));
    m.insert("filtered_out".into(), json!(plan.filtered_out));
    if !plan.unknown_guids.is_empty() {
        m.insert("unknown_guids".into(), json!(plan.unknown_guids));
    }
    if let Some(h) = health {
        if let Some(v) = h.verdict {
            m.insert("verdict".into(), json!(v));
        }
        m.insert("health".into(), health_json(&Some(h.clone())));
    }
    m.insert("format".into(), json!(if scene.kind == SceneKind::Ifc { "ifc" } else { "drawing" }));
    m.insert(
        "fit".into(),
        json!({
            "mode": plan.fit.mode,
            "bbox": bbox_json(&plan.bbox),
            "full_bbox": bbox_json(&plan.fit.full),
            "hidden_elements": plan.fit.hidden,
        }),
    );
    if scene.kind == SceneKind::Ifc {
        m.insert(
            "openings".into(),
            json!({"applied": op.applied, "cut": op.cut, "gross_fallback": op.fallback, "build_ms": op.ms}),
        );
    }
    m
}

// ------------------------------------------------------------------ view

/// Operation `view` (spec 7.3).
pub fn view(src: &dyn ViewSource, req: &Value) -> Result<ViewOut, ApiErr> {
    let (scene, openings) = src.scene_for(want_cut(req)?);
    let (w, h) = size_of(req.get("size"), (1024, 768), 16, 4096)?;
    let section = parse_section(req.get("section"))?;
    let mut plan = make_plan(src, scene, req)?;
    apply_fit(scene, &mut plan, req)?;
    let mut want_png = true;
    let mut want_ids = true;
    if let Some(list) = req.get("want").filter(|v| !v.is_null()) {
        let list = list.as_array().ok_or_else(|| err("bad_args", "want must be an array of \"png\" / \"ids\""))?;
        want_png = false;
        want_ids = false;
        for item in list {
            match item.as_str() {
                Some("png") => want_png = true,
                Some("ids") => want_ids = true,
                _ => return Err(err("bad_args", "want may contain \"png\" and \"ids\"")),
            }
        }
    }
    let labels = req.get("labels").and_then(|l| l.as_bool()).unwrap_or(false);
    let (cam, label) = resolve_camera(req.get("camera"), scene, &plan, w as f64 / h as f64, &section)?;
    let mut frame = render_one(scene, &plan, &cam, &section, w, h);
    let counts = pixel_counts(&frame.ids, scene.draws.len());
    if req.get("xray").and_then(|x| x.as_bool()) != Some(false) {
        xray_overlay(&mut frame.canvas, &frame.ids, scene, &plan, &cam, &section);
    }
    if labels {
        draw_labels(&mut frame.canvas, scene, &plan, &counts, &cam);
    }
    let health = src.health();
    let shown = plan.styles.iter().filter(|s| s.visible).count();
    if let Some((title, detail)) = banner_for(&health, scene, shown) {
        draw_banner(&mut frame.canvas, &title, &detail);
    } else if plan.fit.hidden > 0 {
        draw_fit_note(&mut frame.canvas, plan.fit.hidden);
    }

    let mut top: Vec<usize> = (0..scene.draws.len()).filter(|i| counts[*i + 1] > 0).collect();
    top.sort_by(|a, b| counts[*b + 1].cmp(&counts[*a + 1]).then(a.cmp(b)));
    let visible_elements: Vec<Value> = top
        .iter()
        .take(40)
        .map(|i| {
            let info = &scene.infos[*i];
            json!({"id": i + 1, "guid": info.guid, "class": info.class, "name": info.name,
                   "storey": info.storey, "layer": info.layer, "pixels": counts[*i + 1]})
        })
        .collect();

    let mut j = common_json(scene, &plan, &health, &openings);
    j.insert("width".into(), json!(w));
    j.insert("height".into(), json!(h));
    j.insert("camera".into(), camera_json(&cam, &label));
    j.insert("section".into(), section_json(&section));
    j.insert("ids".into(), json!(scene.id_table()));
    j.insert("visible_count".into(), json!(frame.visible));
    j.insert("culled_count".into(), json!(frame.submitted.saturating_sub(frame.visible)));
    j.insert("top_visible".into(), Value::Array(visible_elements));
    j.insert(
        "parts".into(),
        json!(["json"].into_iter().chain(want_png.then_some("png")).chain(want_ids.then_some("ids")).collect::<Vec<_>>()),
    );
    let ids = want_ids.then(|| {
        let mut raw = Vec::with_capacity(frame.ids.len() * 4);
        for id in &frame.ids {
            raw.extend_from_slice(&id.to_le_bytes());
        }
        raw
    });
    Ok(ViewOut {
        json: Value::Object(j),
        png: if want_png { frame.canvas.to_png() } else { Vec::new() },
        ids,
    })
}

// -------------------------------------------------------------- view_set

fn cols_for(n: usize) -> usize {
    match n {
        0 | 1 => 1,
        2 => 2,
        3 => 3,
        4 => 2,
        5..=9 => 3,
        _ => ((n as f64 * 4.0 / 3.0).sqrt().ceil() as usize).max(1),
    }
}

fn trim_num(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Operation `view_set` (spec 7.4): several frames, one contact sheet.
pub fn view_set(src: &dyn ViewSource, req: &Value) -> Result<ViewOut, ApiErr> {
    let (scene, openings) = src.scene_for(want_cut(req)?);
    let set = req
        .get("set")
        .and_then(|s| s.as_str())
        .ok_or_else(|| err("bad_args", "need \"set\": overview, plans, orbit or sections"))?;
    let (w, h) = size_of(req.get("size"), (480, 360), 64, 1280)?;
    let mut plan = make_plan(src, scene, req)?;
    apply_fit(scene, &mut plan, req)?;
    let bb = if plan.bbox.is_empty() { unit_box() } else { plan.bbox };
    let aspect = w as f64 / h as f64;
    let health = src.health();
    let shown = plan.styles.iter().filter(|s| s.visible).count();

    // (label, camera, section)
    let mut jobs: Vec<(String, Camera, Option<Section>)> = Vec::new();
    match set {
        "overview" => {
            for name in ["iso_ne", "iso_nw", "iso_se", "iso_sw", "top", "front", "back", "left", "right"] {
                jobs.push((name.to_string(), Camera::preset(name, &bb, aspect).expect("preset"), None));
            }
        }
        "plans" => {
            let above = req.get("above_floor").map(|v| num(v, "above_floor")).transpose()?.unwrap_or(1.2);
            let mut levels: Vec<(String, f64)> = src
                .storeys()
                .into_iter()
                .filter_map(|s| s.elevation_m.map(|e| (s.name, e)))
                .collect();
            levels.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            if levels.is_empty() {
                levels.push(("PLAN".to_string(), bb.lo[2]));
            }
            levels.truncate(24);
            for (name, elev) in levels {
                let sec = Section { axis: 2, at: elev + above, keep_below: true };
                jobs.push((
                    format!("{} @{}m", ascii(&name), trim_num(above)),
                    Camera::preset("top", &bb, aspect).expect("preset"),
                    Some(sec),
                ));
            }
        }
        "orbit" => {
            let n = req.get("frames").and_then(|f| f.as_u64()).unwrap_or(12);
            if !(2..=36).contains(&n) {
                return Err(err("bad_args", "frames must be 2..36"));
            }
            let el = req.get("elevation").map(|v| num(v, "elevation")).transpose()?.unwrap_or(30.0);
            let start = req.get("start").map(|v| num(v, "start")).transpose()?.unwrap_or(0.0);
            // `wobble` swings the elevation by +-wobble degrees with the azimuth. At 0 (the
            // default) the camera runs on a true circle, and views from opposite sides of a
            // rotationally symmetric building (a plain rectangular house) look almost alike.
            let wobble = req.get("wobble").map(|v| num(v, "wobble")).transpose()?.unwrap_or(0.0);
            for k in 0..n {
                let az = (start + 360.0 * k as f64 / n as f64).rem_euclid(360.0);
                // Phase 15 deg: sin(az + 15) is never 0 for the frames of a 12-frame orbit, so no
                // two opposite frames share an elevation (plain sin(az) is 0 at az = 0 and 180).
                let e = (el + wobble * (az + 15.0).to_radians().sin()).clamp(-89.0, 89.0);
                jobs.push((format!("az {}", az.round() as i64), Camera::orbit(&bb, az, e, true, 0.0), None));
            }
        }
        "sections" => {
            let axis = match req.get("axis").and_then(|a| a.as_str()).unwrap_or("x") {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                o => return Err(err("bad_args", format!("axis must be x, y or z, not {o:?}"))),
            };
            let count = req.get("count").and_then(|c| c.as_u64()).unwrap_or(5);
            if !(1..=24).contains(&count) {
                return Err(err("bad_args", "count must be 1..24"));
            }
            for k in 1..=count {
                let at = bb.lo[axis] + (bb.hi[axis] - bb.lo[axis]) * k as f64 / (count + 1) as f64;
                let sec = Section { axis, at, keep_below: true };
                let cam = named_camera(section_view_name(&sec), &bb, aspect).expect("preset");
                let axis_name = ["x", "y", "z"][axis];
                jobs.push((format!("{axis_name}={}m", trim_num(at)), cam, Some(sec)));
            }
        }
        "diff" => {
            return Err(err(
                "bad_args",
                "set \"diff\" compares two states of a model and arrives with the edit operations (phase 6)",
            ))
        }
        other => return Err(err("bad_args", format!("unknown set {other:?}; use overview, plans, orbit or sections"))),
    }

    let mut frames: Vec<(String, Canvas)> = Vec::new();
    let mut frame_info: Vec<Value> = Vec::new();
    for (label, cam, sec) in &jobs {
        let mut f = render_one(scene, &plan, cam, sec, w, h);
        if req.get("xray").and_then(|x| x.as_bool()) != Some(false) {
            xray_overlay(&mut f.canvas, &f.ids, scene, &plan, cam, sec);
        }
        if req.get("labels").and_then(|l| l.as_bool()).unwrap_or(false) {
            let counts = pixel_counts(&f.ids, scene.draws.len());
            draw_labels(&mut f.canvas, scene, &plan, &counts, cam);
        }
        frame_info.push(json!({"label": label, "camera": camera_json(cam, label),
                               "section": section_json(sec), "visible_count": f.visible}));
        frames.push((ascii(label), f.canvas));
    }
    let cols = req
        .get("cols")
        .and_then(|c| c.as_u64())
        .map(|c| c.clamp(1, 12) as usize)
        .unwrap_or_else(|| if set == "overview" { 3 } else { cols_for(frames.len()) });
    let mut sheet = contact_sheet(&frames, cols, w, h);
    if let Some((title, detail)) = banner_for(&health, scene, shown) {
        draw_banner(&mut sheet, &title, &detail);
    }
    let rows = frames.len().div_ceil(cols.min(frames.len().max(1)));
    let mut j = common_json(scene, &plan, &health, &openings);
    j.insert("set".into(), json!(set));
    j.insert("width".into(), json!(sheet.w));
    j.insert("height".into(), json!(sheet.h));
    j.insert("cols".into(), json!(cols.min(frames.len().max(1))));
    j.insert("rows".into(), json!(rows));
    j.insert("frame_size".into(), json!([w, h]));
    j.insert("frames".into(), Value::Array(frame_info));
    j.insert("parts".into(), json!(["json", "png"]));
    Ok(ViewOut { json: Value::Object(j), png: sheet.to_png(), ids: None })
}

// ---------------------------------------------------------- mesh_buffers

/// Size of one element record in the `mesh_buffers` binary (see below).
pub const MB_RECORD: usize = 112;

/// Operation `mesh_buffers` (spec 7.5): the geometry for the OpenGL ES viewer.
/// Returns `(json, bytes)`. Same `filter` / `color_by` / `highlight` as `view`.
///
/// Binary layout, little-endian, everything 4-byte aligned:
/// ```text
///   0  "SKMB"
///   4  u32 version = 1
///   8  u32 n_elements       12 u32 n_vertices      16 u32 n_indices
///  20  u32 n_line_vertices (2 per segment)
///  24  f64[3] centre       (world point the matrices are relative to)
///  48  n_elements x record of 112 bytes:
///        u32 id            (image id: index into the JSON "ids" + 0, never 0)
///        u32 first_vertex  u32 vertex_count      (in vertices, not floats)
///        u32 first_index   u32 index_count       (in u32 units; indices are local: 0-based within the element)
///        u32 first_line_vertex  u32 line_vertex_count
///        u32 flags         (bit0 closed solid, bit1 winding is inward after the placement)
///        f32[4] rgba       (colour as `view` paints it, alpha = opacity)
///        f32[16] world     (column-major; translation = element origin - centre)
///  then f32[3 * n_vertices] positions, u32[n_indices] indices,
///       f32[3 * n_line_vertices] line positions (same local space as positions)
/// ```
pub fn mesh_buffers(src: &dyn ViewSource, req: &Value) -> Result<(Value, Vec<u8>), ApiErr> {
    let (scene, openings) = src.scene_for(want_cut(req)?);
    let plan = make_plan(src, scene, req)?;
    let centre = if scene.bbox.is_empty() { [0.0; 3] } else { scene.bbox.centre() };
    let shown: Vec<usize> = (0..scene.draws.len()).filter(|i| plan.styles[*i].visible).collect();
    let (mut nv, mut ni, mut nl) = (0usize, 0usize, 0usize);
    for i in &shown {
        let d = &scene.draws[*i];
        nv += d.pos.len() / 3;
        ni += d.idx.len();
        nl += d.segs.len() / 3;
    }
    let mut out: Vec<u8> = Vec::with_capacity(48 + shown.len() * MB_RECORD + (nv * 3 + ni + nl * 3) * 4);
    out.extend_from_slice(b"SKMB");
    for v in [1u32, shown.len() as u32, nv as u32, ni as u32, nl as u32] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for c in centre {
        out.extend_from_slice(&c.to_le_bytes());
    }
    let (mut fv, mut fi, mut fl) = (0u32, 0u32, 0u32);
    for i in &shown {
        let d = &scene.draws[*i];
        let st = &plan.styles[*i];
        let (vc, ic, lc) = ((d.pos.len() / 3) as u32, d.idx.len() as u32, (d.segs.len() / 3) as u32);
        for v in [*i as u32 + 1, fv, vc, fi, ic, fl, lc, (d.closed as u32) | ((d.flip as u32) << 1)] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for c in [st.rgb[0] as f32 / 255.0, st.rgb[1] as f32 / 255.0, st.rgb[2] as f32 / 255.0, st.alpha] {
            out.extend_from_slice(&c.to_le_bytes());
        }
        let t = [d.origin[0] - centre[0], d.origin[1] - centre[1], d.origin[2] - centre[2]];
        let m: [f32; 16] = [
            d.basis[0][0] as f32, d.basis[0][1] as f32, d.basis[0][2] as f32, 0.0,
            d.basis[1][0] as f32, d.basis[1][1] as f32, d.basis[1][2] as f32, 0.0,
            d.basis[2][0] as f32, d.basis[2][1] as f32, d.basis[2][2] as f32, 0.0,
            t[0] as f32, t[1] as f32, t[2] as f32, 1.0,
        ];
        for x in m {
            out.extend_from_slice(&x.to_le_bytes());
        }
        fv += vc;
        fi += ic;
        fl += lc;
    }
    for i in &shown {
        for x in &scene.draws[*i].pos {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    for i in &shown {
        for x in &scene.draws[*i].idx {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    for i in &shown {
        for x in &scene.draws[*i].segs {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    let bb = scene.bbox;
    let meta = json!({
        "format": "SKMB",
        "version": 1,
        "elements": shown.len(),
        "vertices": nv,
        "indices": ni,
        "line_vertices": nl,
        "centre": centre,
        "bbox": if bb.is_empty() { Value::Null } else { json!([bb.lo[0], bb.lo[1], bb.lo[2], bb.hi[0], bb.hi[1], bb.hi[2]]) },
        "bytes": out.len(),
        "record_bytes": MB_RECORD,
        "ids": scene.id_table(),
        "legend": plan.legend,
        "filtered_out": plan.filtered_out,
        "kind": if scene.kind == SceneKind::Ifc { "ifc" } else { "drawing" },
        "openings": {"applied": openings.applied, "cut": openings.cut, "gross_fallback": openings.fallback, "build_ms": openings.ms},
        "binary": true,
        "fetch_with": "cb_call_bytes",
    });
    Ok((meta, out))
}

/// `mesh_buffers` with `"bundle": true` (binary call only): the reply and the buffers in one piece ([`pack`]), so that
/// both are of the same state of the document whatever is edited meanwhile. The reply also says which state that is
/// (`rev`) and how the model is (`health`, null for a drawing).
pub(crate) fn mesh_bundle(src: &dyn ViewSource, req: &Value, rev: u64) -> Result<Vec<u8>, ApiErr> {
    let (mut meta, bytes) = mesh_buffers(src, req)?;
    meta["rev"] = json!(rev);
    meta["health"] = health_json(&src.health());
    Ok(pack(&[meta.to_string().as_bytes(), &bytes]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_parse_in_both_spellings() {
        assert_eq!(parse_colour("#ff3b30"), Some([255, 59, 48]));
        assert_eq!(parse_colour("ff3b30"), Some([255, 59, 48]));
        assert_eq!(parse_colour("#f00"), Some([255, 0, 0]));
        assert_eq!(parse_colour("red"), None);
        assert_eq!(parse_colour("#12345"), None);
        assert_eq!(hex([1, 2, 255]), "#0102ff");
    }

    #[test]
    fn bundles_round_trip_and_truncation_is_detected() {
        let b = pack(&[b"{}", b"abc", b""]);
        assert_eq!(unpack(&b).unwrap(), vec![&b"{}"[..], b"abc", b""]);
        assert!(unpack(&b[..b.len() - 1]).is_err() || unpack(&b[..5]).is_err());
        assert!(unpack(&[1, 0, 0]).is_err());
    }

    #[test]
    fn contact_sheet_columns_follow_the_spec() {
        assert_eq!(cols_for(9), 3);
        assert_eq!(cols_for(12), 4);
        assert_eq!(cols_for(5), 3);
        assert_eq!(cols_for(1), 1);
    }

    #[test]
    fn class_colours_are_stable_and_windows_are_see_through() {
        assert_eq!(class_style("IfcWall"), class_style("IFCWALL"));
        assert!(class_style("IfcWindow").1 < 1.0);
        assert_eq!(class_style("IfcSomethingNew"), class_style("IfcSomethingNew"));
    }

    #[test]
    fn sizes_are_validated() {
        assert_eq!(size_of(None, (1, 2), 16, 4096).unwrap(), (1, 2));
        assert!(size_of(Some(&json!([1024, 768])), (1, 2), 16, 4096).is_ok());
        assert!(size_of(Some(&json!([4096, 4096])), (1, 2), 16, 4096).is_err(), "over 8.4 megapixels");
        assert!(size_of(Some(&json!([8, 8])), (1, 2), 16, 4096).is_err());
        assert!(size_of(Some(&json!("big")), (1, 2), 16, 4096).is_err());
    }

    #[test]
    fn non_ascii_text_is_shown_as_question_marks() {
        assert_eq!(ascii("Level 1 \u{0e0a}\u{0e31}\u{0e49}\u{0e19}"), "Level 1 ????");
    }
}


// ------------------------------------------------------------ bbox / pick (phase 5)

/// Operation `bbox`: the world box of the whole scene or of what the request narrows it to. Filters combine
/// (AND): `guid` / `guids`, `selector` (IFC), `class`, `layer` (drawings), `storey` (IFC).
pub fn bbox_op(src: &dyn ViewSource, req: &Value) -> Result<Value, ApiErr> {
    let scene = src.scene();
    let n = scene.draws.len();
    let mut keep = vec![true; n];
    let mut filtered = false;
    let mut unknown: Vec<String> = Vec::new();

    let mut guids = guid_list(req.get("guid"), "guid")?;
    guids.extend(guid_list(req.get("guids"), "guids")?);
    if !guids.is_empty() {
        filtered = true;
        let mut hit = vec![false; n];
        for g in guids {
            match scene.find_guid(&g) {
                Some(i) => hit[i] = true,
                None => unknown.push(g),
            }
        }
        for i in 0..n {
            keep[i] &= hit[i];
        }
    }
    if let Some(sel) = req.get("selector").and_then(|x| x.as_str()) {
        filtered = true;
        let mut hit = vec![false; n];
        for i in src.select_draws(sel)? {
            if i < n {
                hit[i] = true;
            }
        }
        for i in 0..n {
            keep[i] &= hit[i];
        }
    }
    for (key, pick) in [("class", 0), ("layer", 1), ("storey", 2)] {
        if let Some(want) = req.get(key).and_then(|x| x.as_str()) {
            filtered = true;
            for i in 0..n {
                let info = &scene.infos[i];
                let have = match pick {
                    0 => Some(info.class.as_str()),
                    1 => info.layer.as_deref(),
                    _ => info.storey.as_deref(),
                };
                keep[i] &= have.map(|h| h.eq_ignore_ascii_case(want)).unwrap_or(false);
            }
        }
    }

    let mut b = BBox::EMPTY;
    let mut count = 0usize;
    for i in 0..n {
        if keep[i] && !scene.draws[i].bbox.is_empty() {
            b.union(&scene.draws[i].bbox);
            count += 1;
        }
    }
    if b.is_empty() {
        let mut msg = String::from("nothing matches the request");
        if !unknown.is_empty() {
            msg.push_str(&format!(" (unknown guids: {})", unknown.join(", ")));
        }
        return Err(err("not_found", msg));
    }
    let size = [b.hi[0] - b.lo[0], b.hi[1] - b.lo[1], b.hi[2] - b.lo[2]];
    let mut out = json!({
        "bbox": bbox_json(&b),
        "size": size,
        "center": b.centre(),
        "count": count,
        "unit": src.unit_label(),
    });
    if !unknown.is_empty() {
        out["unknown_guids"] = json!(unknown);
    }
    if !filtered {
        // The bulk of the geometry when a few far objects stretch the full box (see `view`, `fit`).
        let all: Vec<usize> = (0..n).collect();
        if let Some(core) = scene.bulk_bbox(&all, &b) {
            out["core_bbox"] = bbox_json(&core);
            out["far_elements"] = json!(scene
                .draws
                .iter()
                .filter(|d| !d.bbox.is_empty() && !d.bbox.intersects(&core))
                .count());
        }
    }
    Ok(out)
}

/// Operation `pick`: which element is at pixel `at` = `[x, y]` of the picture the same request would give as
/// `view`. All `view` parameters apply (camera, size, filter, section, ...). `tolerance` (pixels, default 3) lets a
/// thin line be hit next to its pixel; `near` lists up to five elements around the point, nearest first.
pub fn pick_op(src: &dyn ViewSource, req: &Value) -> Result<Value, ApiErr> {
    let at = req
        .get("at")
        .and_then(|a| a.as_array())
        .filter(|a| a.len() == 2)
        .and_then(|a| Some((a[0].as_f64()?, a[1].as_f64()?)))
        .ok_or_else(|| err("bad_args", "pick needs \"at\": [x, y] in pixels of the picture"))?;
    let tol = match req.get("tolerance") {
        None | Some(Value::Null) => 3usize,
        Some(t) => t.as_u64().filter(|t| *t <= 20).ok_or_else(|| err("bad_args", "tolerance must be 0..20 pixels"))? as usize,
    };
    let mut r = req.clone();
    r["want"] = json!(["ids"]);
    r["labels"] = json!(false);
    let out = view(src, &r)?;
    let w = out.json["width"].as_u64().unwrap_or(0) as usize;
    let h = out.json["height"].as_u64().unwrap_or(0) as usize;
    if at.0 < 0.0 || at.1 < 0.0 || at.0 >= w as f64 || at.1 >= h as f64 {
        return Err(err("bad_args", format!("at is outside the {w} x {h} picture")));
    }
    let raw = out.ids.as_deref().unwrap_or(&[]);
    let id_at = |x: usize, y: usize| -> u32 {
        let o = (y * w + x) * 4;
        if o + 4 <= raw.len() {
            u32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]])
        } else {
            0
        }
    };
    let (cx, cy) = (at.0 as usize, at.1 as usize);
    let mut found: Vec<(f64, u32)> = Vec::new(); // (distance, id), nearest pixel of each element
    let r0 = tol as isize;
    for dy in -r0..=r0 {
        for dx in -r0..=r0 {
            let (x, y) = (cx as isize + dx, cy as isize + dy);
            if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
                continue;
            }
            let id = id_at(x as usize, y as usize);
            if id == 0 {
                continue;
            }
            let d = ((dx * dx + dy * dy) as f64).sqrt();
            match found.iter_mut().find(|f| f.1 == id) {
                Some(f) => f.0 = f.0.min(d),
                None => found.push((d, id)),
            }
        }
    }
    found.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap().then(a.1.cmp(&b.1)));
    let (scene, _) = src.scene_for(want_cut(req)?);
    let describe = |(d, id): &(f64, u32)| -> Value {
        let info = &scene.infos[(*id as usize) - 1];
        json!({"id": id, "guid": info.guid, "class": info.class, "name": info.name,
               "storey": info.storey, "layer": info.layer, "distance_px": d})
    };
    Ok(json!({
        "at": [cx, cy],
        "size": [w, h],
        "tolerance_px": tol,
        "hit": found.first().map(describe),
        "near": found.iter().take(5).map(describe).collect::<Vec<_>>(),
        "fit": out.json["fit"],
    }))
}
