// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Operations `view`, `view_set` and `mesh_buffers` (spec 7.3 - 7.5).
//!
//! `view` turns a JSON request (camera, filter, section, highlight, colouring)
//! into a PNG plus an id buffer; `view_set` renders several views into one
//! contact sheet; `mesh_buffers` hands the geometry itself to the OpenGL ES
//! viewer; `paint` hands it colours alone, so that a model on the screen changes
//! them at once. Everything works on a [`ViewSource`]: an IFC model or a drawing.
//!
//! Binary replies are *bundles*: `[u32 len][json]` then, for every further
//! part, `[u32 len][bytes]`; lengths are little-endian. `view`: json, png,
//! then (when asked for) the raw id buffer `w*h` u32 LE. `view_set`: json,
//! png.
use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{json, Value};

pub use crate::ifc_doc::ApiErr;
use crate::raster::camera::{dot, normalize, BBox, Camera, Projector, V3};
use crate::raster::clip::Section;
use crate::raster::png::{contact_sheet, text_height, text_width, Canvas};
use crate::raster::{render, Frame, RenderOpt, Style};
use crate::render_scene::{Info, RenderScene, SceneKind};
use crate::scale::{self, Asked, Scale, Spec};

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

/// A number for every draw that has one.
#[derive(Clone, Debug, Default)]
pub struct Numbers {
    pub values: Vec<Option<f64>>,
    /// What one of them is: `m`, `m²`, `kN`; empty for a plain number.
    pub unit: String,
    /// Draws that have the property, but with a text or a list in it.
    pub other: usize,
    /// Numbers that the file has as texts: a mark is written so, too.
    pub written: usize,
}

/// Names and the draws that belong to each: `of[i]` is the row of the draw `i`.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    pub list: Vec<Value>,
    pub of: Vec<Option<usize>>,
    at: HashMap<String, usize>,
}

impl Rows {
    /// The next draw belongs to `key`, whose row is made when it is the first.
    pub fn put(&mut self, key: &str, row: impl FnOnce() -> Value) {
        let i = match self.at.get(key) {
            Some(i) => *i,
            None => {
                self.list.push(row());
                self.at.insert(key.to_string(), self.list.len() - 1);
                self.list.len() - 1
            }
        };
        let n = self.list[i]["count"].as_u64().unwrap_or(0);
        self.list[i]["count"] = json!(n + 1);
        self.of.push(Some(i));
    }

    /// The next draw belongs to no row.
    pub fn skip(&mut self) {
        self.of.push(None);
    }

    /// A row that is there although nothing may belong to it.
    pub fn open(&mut self, key: &str, mut row: Value) {
        row["count"] = json!(0);
        self.at.insert(key.to_string(), self.list.len());
        self.list.push(row);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Groups {
    /// What the kinds are: `kind` or `layer`.
    pub by: &'static str,
    pub storeys: Rows,
    pub kinds: Rows,
}

impl Groups {
    fn json(&self) -> Value {
        json!({"by": self.by, "storeys": self.storeys.list, "kinds": self.kinds.list, "storey": self.storeys.of, "kind": self.kinds.of})
    }
}

/// Rooms, voids and virtual elements: shown only when they are asked for.
pub fn is_no_thing(class: &str) -> bool {
    ["ifcspace", "ifcopeningelement", "ifcvirtualelement"].iter().any(|c| class.eq_ignore_ascii_case(c))
}

/// What `view` needs from a document. Implemented by `IfcDoc` and by the
/// drawing wrapper in `api.rs`.
/// An axis of the building, in the coordinates of the world.
#[derive(Clone, Debug)]
pub struct Axis {
    pub tag: String,
    pub points: Vec<V3>,
    /// The list of the grid that it is in: `u`, `v` or `w`.
    pub family: char,
    /// The GlobalIds of the grid and of the storey that the grid stands on.
    pub grid: String,
    pub storey: Option<String>,
}

impl Axis {
    /// The axis as a plan has it: its ends stand out of the building (`bb`) by `out`. An axis that ends far inside of the
    /// building belongs to a part of it and stays as long as it is; so does a bent one.
    pub fn drawn(&self, bb: &BBox, out: f64) -> Vec<V3> {
        let mut pts = self.points.clone();
        if pts.len() != 2 || bb.is_empty() {
            return pts;
        }
        let size = [bb.hi[0] - bb.lo[0], bb.hi[1] - bb.lo[1]];
        for (end, other) in [(0, 1), (1, 0)] {
            let (p, q) = (self.points[end], self.points[other]);
            let d = [p[0] - q[0], p[1] - q[1]];
            let long = d[0].hypot(d[1]);
            if long < 1e-6 {
                return pts;
            }
            let u = [d[0] / long, d[1] / long];
            // how far it is to the side of the box that the axis runs to, by the side that it meets head on
            let k = usize::from(u[1].abs() > u[0].abs());
            let side = if u[k] > 0.0 { bb.hi[k] } else { bb.lo[k] };
            let more = (side - p[k]) / u[k] + out;
            if more > 0.0 && more < 0.25 * size[k] + out {
                pts[end] = [p[0] + u[0] * more, p[1] + u[1] * more, p[2]];
            }
        }
        pts
    }
}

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
    /// The numbers of a property, a quantity (`Set.Name`) or a measured size (`measure`) for every draw.
    fn numbers(&self, of: &str, measure: bool) -> Result<Numbers, ApiErr> {
        let _ = (of, measure);
        Err(err("not_supported_for_format", "the elements of a drawing have no numbers to colour by"))
    }
    /// The bars of a model by their diameter, steel, position or side: the rows of a legend, and the row of every draw.
    fn rebar_rows(&self, of: &str) -> Result<(Vec<String>, Vec<Option<usize>>), ApiErr> {
        let _ = of;
        Err(err("not_supported_for_format", "a drawing has no bars to colour by"))
    }
    /// What of a model is poured at one go: the rows of a legend, and the row of every draw.
    fn pour_rows(&self) -> Result<(Vec<String>, Vec<Option<usize>>), ApiErr> {
        Err(err("not_supported_for_format", "a drawing has no concrete to colour by"))
    }
    /// What the numbers of a model are (`color_options`).
    fn color_options(&self) -> Result<Value, ApiErr> {
        Err(err("not_supported_for_format", "the elements of a drawing have no properties to colour by"))
    }
    /// What a person switches on and off together: storeys and kinds of elements, or the layers of a drawing.
    fn groups(&self) -> Groups {
        let mut g = Groups { by: "layer", ..Groups::default() };
        for info in &self.scene().infos {
            let layer = info.layer.as_deref().unwrap_or("");
            g.kinds.put(layer, || json!({"kind": layer}));
        }
        g
    }
    /// The axes of the building.
    fn axes(&self) -> Vec<Axis> {
        Vec::new()
    }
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

/// At most so many planes cut a view.
const MOST_SECTIONS: usize = 3;

/// `section`: one plane or a list of them. A plane is across an axis (`axis`) or turned any way (`normal`); `at` is its
/// place along the axis or the normal.
fn parse_sections(v: Option<&Value>) -> Result<Vec<Section>, ApiErr> {
    match v {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) if a.len() > MOST_SECTIONS => Err(err("bad_args", format!("section: at most {MOST_SECTIONS} planes"))),
        Some(Value::Array(a)) => a.iter().map(parse_section).collect(),
        Some(one) => Ok(vec![parse_section(one)?]),
    }
}

fn parse_section(v: &Value) -> Result<Section, ApiErr> {
    let axis = v.get("axis").filter(|a| !a.is_null());
    let normal = match (axis.map(|a| a.as_str().map(str::to_ascii_lowercase)), v.get("normal").filter(|n| !n.is_null())) {
        (Some(_), Some(_)) => return Err(err("bad_args", "section has an \"axis\" or a \"normal\", not both")),
        (None, Some(n)) => {
            let n = vec3(n, "section.normal")?;
            if dot(n, n).sqrt() < 1e-9 {
                return Err(err("bad_args", "section.normal must have a length"));
            }
            Err(normalize(n))
        }
        (axis, None) => match axis.flatten().as_deref() {
            Some("x") => Ok(0),
            Some("y") => Ok(1),
            Some("z") => Ok(2),
            _ => return Err(err("bad_args", "section.axis must be \"x\", \"y\" or \"z\"")),
        },
    };
    let at = num(v.get("at").ok_or_else(|| err("bad_args", "section needs \"at\" (metres)"))?, "section.at")?;
    let keep_below = match v.get("keep").and_then(|k| k.as_str()) {
        None | Some("below") => true,
        Some("above") => false,
        Some(o) => return Err(err("bad_args", format!("section.keep must be \"below\" or \"above\", not {o:?}"))),
    };
    Ok(match normal {
        Ok(axis) => Section::across(axis, at, keep_below),
        Err(n) if keep_below => Section { normal: n, at },
        Err(n) => Section { normal: n.map(|c| -c), at: -at },
    })
}

fn section_json(list: &[Section]) -> Value {
    let one = |s: &Section| match s.as_axis() {
        Some((axis, at, below)) => {
            let (axis, keep) = (["x", "y", "z"][axis], if below { "below" } else { "above" });
            json!({"axis": axis, "at": at, "keep": keep})
        }
        None => json!({"normal": s.normal, "at": s.at, "keep": "below"}),
    };
    match list {
        [] => Value::Null,
        [s] => one(s),
        more => more.iter().map(one).collect(),
    }
}

// ------------------------------------------------------- colours / legend

const PALETTE: [[u8; 3]; 12] = [
    [0x4E, 0x79, 0xA7], [0xF2, 0x8E, 0x2B], [0xE1, 0x57, 0x59], [0x76, 0xB7, 0xB2],
    [0x59, 0xA1, 0x4F], [0xED, 0xC9, 0x48], [0xB0, 0x7A, 0xA1], [0xFF, 0x9D, 0xA7],
    [0x9C, 0x75, 0x5F], [0x1F, 0x9E, 0x89], [0x7B, 0x6F, 0xD6], [0xA0, 0xA8, 0xB0],
];
const GREY: [u8; 3] = [0xC9, 0xCE, 0xD6];
/// Elements that are only a shadow (`Style::pale`).
const VEIL: [u8; 3] = [0x7C, 0x88, 0x9B];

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
        "ifcvirtualelement" => (rgb(0xD9, 0x1A, 0x1A), 1.0),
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
    /// The row of the legend that each draw belongs to.
    rows: Vec<Option<usize>>,
    /// The numbers that the draws are coloured by, and what the legend says of them all (`scale` of a reply).
    numbers: Vec<Option<f64>>,
    scale: Option<Value>,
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

/// The row of the values that have no colour of their own.
const OTHER: &str = "(other values)";

/// The colours of the draws while they are chosen.
struct Colours<'a> {
    infos: &'a [Info],
    styles: Vec<Style>,
    legend: Vec<Value>,
    rows: Vec<Option<usize>>,
    numbers: Vec<Option<f64>>,
    scale: Option<Value>,
}

impl Colours<'_> {
    /// Whether the colours stand for a storey, a property or a number: then a draw without one is not what is looked at.
    fn of_values(&self) -> bool {
        self.styles.iter().any(|s| s.meant)
    }

    fn mean(&mut self, i: usize, rgb: [u8; 3]) {
        self.styles[i].rgb = rgb;
        self.styles[i].cap = Some(rgb);
        self.styles[i].meant = true;
    }

    fn none(&mut self, visible: &[bool], label: &str) {
        let rest = (0..self.styles.len()).filter(|i| visible[*i] && !self.styles[*i].meant).count();
        if rest > 0 {
            self.legend.push(json!({"color": hex(GREY), "label": label, "count": rest, "none": true}));
        }
    }

    /// Rows with a name and a colour each; the ones that nothing visible belongs to are not in the legend.
    fn by_rows(&mut self, list: &[(String, [u8; 3])], of: &[Option<usize>], visible: &[bool], none: &str) {
        let mut count = vec![0usize; list.len()];
        for (i, row) in of.iter().enumerate() {
            if let Some(r) = row {
                self.mean(i, list[*r].1);
                count[*r] += visible[i] as usize;
            }
        }
        let mut place = vec![None; list.len()];
        for (r, (label, rgb)) in list.iter().enumerate().filter(|(r, _)| count[*r] > 0) {
            place[r] = Some(self.legend.len());
            self.legend.push(json!({"color": hex(*rgb), "label": label, "count": count[r]}));
            if *label == OTHER {
                self.legend[place[r].unwrap_or(0)]["other"] = json!(true);
            }
        }
        for (i, row) in of.iter().enumerate() {
            self.rows[i] = row.and_then(|r| place[r]);
        }
        self.none(visible, none);
    }

    /// Texts: the eleven most frequent ones have a colour each, the others one together.
    fn by_texts(&mut self, texts: &[Option<String>], visible: &[bool]) {
        let mut freq: HashMap<&str, usize> = HashMap::new();
        for t in texts.iter().enumerate().filter(|(i, _)| visible[*i]).filter_map(|(_, t)| t.as_deref()) {
            *freq.entry(t).or_insert(0) += 1;
        }
        let mut ranked: Vec<(&str, usize)> = freq.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let mut list: Vec<(String, [u8; 3])> = ranked.iter().take(11).enumerate().map(|(k, (v, _))| (v.to_string(), PALETTE[k])).collect();
        let at: HashMap<&str, usize> = ranked.iter().take(11).enumerate().map(|(k, (v, _))| (*v, k)).collect();
        let other = list.len();
        list.push((OTHER.to_string(), PALETTE[11]));
        let of: Vec<Option<usize>> = texts.iter().map(|t| t.as_deref().map(|t| at.get(t).copied().unwrap_or(other))).collect();
        self.by_rows(&list, &of, visible, "(no value)");
    }

    fn by_numbers(&mut self, numbers: Numbers, asked: Asked, name: &str, use_of_strength: bool, visible: &[bool]) -> Result<(), ApiErr> {
        let Numbers { values, unit, .. } = numbers;
        let shown: Vec<(usize, f64)> = values.iter().enumerate().filter(|(i, _)| visible[*i]).filter_map(|(i, v)| v.map(|v| (i, v))).collect();
        let own: Vec<f64> = shown.iter().map(|(_, v)| *v).collect();
        let mut spec = if let Asked::On(spec) = asked { spec } else { Spec::default() };
        if use_of_strength && spec.limit.is_none() && !spec.no_limit && !own.is_empty() {
            spec.limit = Some(scale::limit_of_use(&own));
        }
        let title = spec.title.clone().unwrap_or_else(|| name.to_string());
        let unit = spec.unit.clone().unwrap_or(unit);
        let steps = Scale::of(&own, &spec);
        if let Some(s) = &steps {
            let mut count = vec![0usize; s.steps.len()];
            for (i, v) in values.iter().enumerate() {
                let Some(v) = v else { continue };
                let k = s.step_of(*v);
                self.mean(i, s.steps[k].rgb);
                self.rows[i] = Some(k);
                count[k] += visible[i] as usize;
            }
            self.legend = s.steps.iter().zip(&count).map(|(s, n)| s.json(*n)).collect();
        }
        self.none(visible, "(no value)");
        let end = |better: fn(f64, f64) -> bool| shown.iter().copied().reduce(|a, b| if better(b.1, a.1) { b } else { a });
        let (low, high) = (end(|a, b| a < b), end(|a, b| a > b));
        let sum = own.iter().fold(0.0, |a, x| a + x);
        self.scale = Some(json!({
            "title": title,
            "unit": unit,
            "count": own.len(),
            "min": low.map(|x| x.1),
            "max": high.map(|x| x.1),
            "sum": sum,
            "mean": (!own.is_empty()).then(|| sum / own.len() as f64),
            "limit": spec.limit,
            "over": spec.limit.map(|l| own.iter().filter(|x| **x > l * (1.0 + 1e-9)).count()),
            "breaks": steps.as_ref().filter(|s| !s.exact).map(|s| s.steps.iter().filter_map(|s| s.to).collect::<Vec<f64>>()),
            "smallest": low.map(|x| &self.infos[x.0].guid),
            "largest": high.map(|x| &self.infos[x.0].guid),
        }));
        self.numbers = values;
        Ok(())
    }
}

/// `values` of a request: what the elements are to be coloured by, given with it.
enum Given {
    Numbers(Numbers),
    Texts(Vec<Option<String>>),
}

/// At most so many `values` in one request.
pub const MOST_VALUES: usize = 200_000;

fn given_values(req: &Value, scene: &RenderScene, unknown: &mut Vec<String>) -> Result<Given, ApiErr> {
    let o = req
        .get("values")
        .and_then(|v| v.as_object())
        .filter(|o| !o.is_empty() && o.len() <= MOST_VALUES)
        .ok_or_else(|| err("bad_args", "color_by \"values\" needs \"values\": {GlobalId: number or text, ...}"))?;
    let n = scene.draws.len();
    let mut find = |g: &String| {
        let i = scene.find_guid(g);
        if i.is_none() {
            unknown.push(g.clone());
        }
        i
    };
    if o.values().all(|v| v.as_f64().is_some_and(f64::is_finite)) {
        let mut values = vec![None; n];
        for (g, v) in o {
            if let Some(i) = find(g) {
                values[i] = v.as_f64();
            }
        }
        return Ok(Given::Numbers(Numbers { values, ..Numbers::default() }));
    }
    let mut texts = vec![None; n];
    for (g, v) in o {
        let t = v.as_str().ok_or_else(|| err("bad_args", format!("values: {g} has to be a number, or all of them texts")))?;
        if let Some(i) = find(g) {
            texts[i] = Some(t.to_string());
        }
    }
    Ok(Given::Texts(texts))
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
            visible[i] = !info.unseen;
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
    let mut pale = vec![false; n];
    for g in guid_list(f("pale_guids"), "filter.pale_guids")? {
        match scene.find_guid(&g) {
            Some(i) => pale[i] = true,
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
    let asked = Asked::parse(req.get("scale"))?;
    let mut c = Colours {
        infos: &scene.infos,
        styles: (0..n).map(|_| Style::solid(GREY)).collect(),
        legend: Vec::new(),
        rows: vec![None; n],
        numbers: Vec::new(),
        scale: None,
    };
    let class_of = |i: usize| class_style(&scene.infos[i].class);
    match color_by {
        "none" => {}
        "model" => {
            for i in 0..n {
                match scene.draws[i].file_rgba {
                    Some(rgba) => {
                        let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                        c.styles[i].rgb = [b(rgba[0]), b(rgba[1]), b(rgba[2])];
                        c.styles[i].alpha = rgba[3].clamp(0.0, 1.0);
                    }
                    None => {
                        let (rgb, a) = class_of(i);
                        c.styles[i].rgb = rgb;
                        c.styles[i].alpha = a;
                    }
                }
            }
        }
        "class" => {
            let mut seen: BTreeMap<&str, ([u8; 3], usize)> = BTreeMap::new();
            for i in 0..n {
                let (rgb, a) = class_of(i);
                c.styles[i].rgb = rgb;
                c.styles[i].alpha = a;
                c.styles[i].cap = class_cap(&scene.infos[i].class, rgb);
                if visible[i] {
                    seen.entry(&scene.infos[i].class).or_insert((rgb, 0)).1 += 1;
                }
            }
            for i in 0..n {
                c.rows[i] = seen.keys().position(|k| *k == scene.infos[i].class);
            }
            for (class, (rgb, count)) in seen {
                c.legend.push(json!({"color": hex(rgb), "label": class, "count": count}));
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
            let of: Vec<Option<usize>> =
                scene.infos.iter().map(|i| i.storey.as_ref().and_then(|s| order.iter().position(|o| o == s))).collect();
            let list: Vec<(String, [u8; 3])> = order.into_iter().enumerate().map(|(k, s)| (s, PALETTE[k % 11])).collect();
            c.by_rows(&list, &of, &visible, "(no storey)");
        }
        "values" => match given_values(req, scene, &mut unknown)? {
            Given::Numbers(numbers) => c.by_numbers(numbers, asked, "", false, &visible)?,
            Given::Texts(texts) => c.by_texts(&texts, &visible),
        },
        p if p.starts_with("measure:") => {
            let of = &p["measure:".len()..];
            c.by_numbers(src.numbers(of, true)?, asked, of, false, &visible)?;
        }
        // the bars in colours, the concrete round them a shadow
        p if p.starts_with("rebar:") => {
            let (labels, of) = src.rebar_rows(&p["rebar:".len()..])?;
            // a colour each while they last; many positions go round
            let list: Vec<(String, [u8; 3])> = labels.into_iter().enumerate().map(|(k, l)| (l, PALETTE[k % 11])).collect();
            c.by_rows(&list, &of, &visible, "(no value)");
        }
        // what is poured at one go in a colour, what is no concrete a shadow
        "pour" => {
            let (labels, of) = src.pour_rows()?;
            let list: Vec<(String, [u8; 3])> = labels.into_iter().enumerate().map(|(k, l)| { let own = if l == "joint" { class_style("IfcVirtualElement").0 } else { PALETTE[k % 11] }; (l, own) }).collect();
            c.by_rows(&list, &of, &visible, "(no value)");
        }
        p if p.starts_with("property:") => {
            let path = &p["property:".len()..];
            if path.is_empty() {
                return Err(err("bad_args", "color_by \"property:\" needs a path, e.g. property:Pset_WallCommon.FireRating"));
            }
            // Numbers get a scale when the request asks for one, when there are more of them than colours in a palette,
            // and when they say how much of its strength an element uses.
            let name = path.rsplit('.').next().unwrap_or(path).trim_matches('"');
            let use_of_strength = scale::is_use_of_strength(name);
            let numbers = if asked == Asked::Off || scene.kind != SceneKind::Ifc { Numbers::default() } else { src.numbers(path, false)? };
            let mut own: Vec<f64> = numbers.values.iter().flatten().copied().collect();
            own.sort_by(f64::total_cmp);
            own.dedup();
            let by_itself = numbers.other == 0 && !own.is_empty() && (use_of_strength || (own.len() > 11 && numbers.written == 0));
            if by_itself || matches!(asked, Asked::On(_)) {
                if own.is_empty() && numbers.other > 0 {
                    return Err(err("bad_args", format!("{path} has no numbers: a scale needs them")));
                }
                c.by_numbers(numbers, asked, name, use_of_strength, &visible)?;
            } else {
                c.by_texts(&src.property_texts(path)?, &visible);
            }
        }
        other => {
            return Err(err(
                "bad_args",
                format!("color_by must be class, storey, model, none, property:<Pset.Name>, measure:<size>, rebar:<what>, pour or values, not {other:?}"),
            ))
        }
    }
    // What the picture is not about: beside a scale the elements without a number are only a shadow, so that a beam in a
    // wall is seen.
    let without = match req.get("no_value") {
        None | Some(Value::Null) if c.scale.is_some() || color_by == "pour" || color_by.starts_with("rebar:") => "pale",
        None | Some(Value::Null) => "grey",
        Some(v) => v.as_str().filter(|v| ["grey", "pale", "hide"].contains(v)).ok_or_else(|| err("bad_args", "no_value must be grey, pale or hide"))?,
    };
    if c.of_values() {
        for i in 0..n {
            if c.styles[i].meant {
                continue;
            }
            match without {
                "pale" => pale[i] = true,
                "hide" => visible[i] = false,
                _ => {}
            }
        }
    }
    let Colours { mut styles, legend, rows, numbers, scale, .. } = c;
    for (i, s) in styles.iter_mut().enumerate() {
        s.pale = pale[i];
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
        styles[*i].pale = false;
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
    Ok(Plan { styles, legend, rows, numbers, scale, filtered_out, unknown_guids: unknown, highlighted, bbox, storey_elevation, isolated, fit, lineweights })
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
fn section_view_name(axis: usize, keep_below: bool) -> &'static str {
    match (axis, keep_below) {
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
    sections: &[Section],
) -> Result<(Camera, String), ApiErr> {
    let bb = if plan.bbox.is_empty() { unit_box() } else { plan.bbox };
    let default_name = || -> &'static str {
        if let [(axis, _, below)] = sections.iter().filter_map(Section::as_axis).collect::<Vec<_>>()[..] {
            return section_view_name(axis, below);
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
    } else if sections.len() > 1 || sections.iter().any(|s| s.as_axis().is_none()) {
        // the cut faces look to where the model was cut away: that is where the eye stands, a little above them
        let mut to_eye = sections.iter().fold([0.0; 3], |a, s| [a[0] + s.normal[0], a[1] + s.normal[1], a[2] + s.normal[2]]);
        if dot(to_eye, to_eye) < 1e-6 {
            to_eye = [0.0, -1.0, 0.5];
        }
        let up = if to_eye[0].hypot(to_eye[1]) < 1e-6 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
        (Camera::ortho_fit(&bb, to_eye, up, aspect), "section".to_string())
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
fn xray_overlay(canvas: &mut Canvas, main_ids: &[u32], scene: &RenderScene, plan: &Plan, cam: &Camera, sections: &[Section]) {
    if plan.highlighted.is_empty() {
        return;
    }
    let hl: HashSet<usize> = plan.highlighted.iter().copied().collect();
    let mut styles = plan.styles.clone();
    for (i, s) in styles.iter_mut().enumerate() {
        s.visible = hl.contains(&i);
    }
    let mut opt = RenderOpt::new(canvas.w, canvas.h);
    opt.sections = sections.to_vec();
    opt.outlines = false;
    let only = render(scene, &styles, cam, &opt);
    for (p, id) in only.ids.iter().enumerate() {
        if *id != 0 && main_ids[p] != *id {
            let c = styles[*id as usize - 1].rgb;
            canvas.blend((p % canvas.w) as i64, (p / canvas.w) as i64, c, 0.6);
        }
    }
}

/// How much of the nearest pale surface is seen.
const PALE: f32 = 0.28;

/// The pale elements as one thin veil: the nearest of their surfaces, over what is behind it.
fn pale_overlay(frame: &mut Frame, scene: &RenderScene, plan: &Plan, cam: &Camera, sections: &[Section]) {
    if !plan.styles.iter().any(|s| s.pale && s.visible) {
        return;
    }
    let mut styles = plan.styles.clone();
    for s in styles.iter_mut() {
        s.visible &= s.pale;
        s.pale = false;
        s.alpha = 1.0;
        s.rgb = VEIL;
        s.cap = Some(VEIL);
        s.meant = false;
    }
    let mut opt = RenderOpt::new(frame.canvas.w, frame.canvas.h);
    opt.sections = sections.to_vec();
    let veil = render(scene, &styles, cam, &opt);
    for (p, id) in veil.ids.iter().enumerate() {
        if *id != 0 && veil.depth[p] > frame.depth[p] {
            let c = [0, 1, 2].map(|k| veil.canvas.rgb[p * 3 + k]);
            frame.canvas.blend((p % frame.canvas.w) as i64, (p / frame.canvas.w) as i64, c, PALE);
        }
    }
}

/// The legend of a scale in the corner of the picture: without it the colours of numbers say nothing.
fn draw_scale_legend(canvas: &mut Canvas, plan: &Plan) {
    let Some(sc) = plan.scale.as_ref().filter(|_| canvas.w >= 400 && canvas.h >= 300) else { return };
    let words = [sc["title"].as_str(), sc["unit"].as_str()].into_iter().flatten().filter(|w| !w.is_empty());
    let head = words.collect::<Vec<_>>().join(", ");
    let k = if canvas.w >= 900 { 2 } else { 1 };
    let (line, pad) = (text_height(k) as i64 + 5 * k as i64, 5 * k as i64);
    let rows: Vec<(String, [u8; 3])> = plan
        .legend
        .iter()
        .filter(|l| l["count"].as_u64().unwrap_or(0) > 0)
        .map(|l| (format!("{}: {}", l["label"].as_str().unwrap_or(""), l["count"]), l["color"].as_str().and_then(parse_colour).unwrap_or(GREY)))
        .collect();
    let wide = rows.iter().map(|r| &r.0).chain([&head]).map(|t| text_width(t, k) as i64).max().unwrap_or(0) + line + pad;
    let tall = line * (rows.len() as i64 + !head.is_empty() as i64) + 2 * pad - 5 * k as i64;
    let (x, mut y) = (pad, canvas.h as i64 - tall - pad);
    canvas.fill_rect(x, y, wide + 2 * pad, tall, [0xFF, 0xFF, 0xFF], 0.88);
    y += pad;
    if !head.is_empty() {
        canvas.draw_text(x + pad, y, &head, k, [0x1B, 0x1F, 0x27], None);
        y += line;
    }
    for (text, rgb) in rows {
        canvas.fill_rect(x + pad, y - k as i64, line - 3 * k as i64, line - 3 * k as i64, rgb, 1.0);
        canvas.draw_text(x + pad + line, y, &text, k, [0x1B, 0x1F, 0x27], None);
        y += line;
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

fn render_one(scene: &RenderScene, plan: &Plan, cam: &Camera, sections: &[Section], w: usize, h: usize) -> Frame {
    let mut opt = RenderOpt::new(w, h);
    opt.sections = sections.to_vec();
    opt.lineweights = plan.lineweights;
    let mut frame = render(scene, &plan.styles, cam, &opt);
    pale_overlay(&mut frame, scene, plan, cam, sections);
    frame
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
    if let Some(s) = &plan.scale {
        m.insert("scale".into(), s.clone());
    }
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
    view_with(src, req, None)
}

/// [`view`] with what a calculation puts over the model.
pub(crate) fn view_with(src: &dyn ViewSource, req: &Value, layer: Option<&crate::layer::Layer>) -> Result<ViewOut, ApiErr> {
    let (scene, openings) = src.scene_for(want_cut(req)?);
    let (w, h) = size_of(req.get("size"), (1024, 768), 16, 4096)?;
    let sections = parse_sections(req.get("section"))?;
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
    let (mut cam, mut label) = resolve_camera(req.get("camera"), scene, &plan, w as f64 / h as f64, &sections)?;
    let axes = axes_for(src, req, &cam)?;
    let axes = drawn(axes, &plan.bbox);
    if label == "top" && !plan.isolated && make_room(&mut plan.bbox, &axes) {
        (cam, label) = resolve_camera(req.get("camera"), scene, &plan, w as f64 / h as f64, &sections)?;
    }
    let mut frame = render_one(scene, &plan, &cam, &sections, w, h);
    let counts = pixel_counts(&frame.ids, scene.draws.len());
    if req.get("xray").and_then(|x| x.as_bool()) != Some(false) {
        xray_overlay(&mut frame.canvas, &frame.ids, scene, &plan, &cam, &sections);
    }
    draw_axes(&mut frame.canvas, &axes, &cam);
    if let Some(l) = layer {
        l.paint(&mut frame, &cam);
    }
    if labels {
        draw_labels(&mut frame.canvas, scene, &plan, &counts, &cam);
    }
    if let Some(l) = layer {
        l.write(&mut frame.canvas, &cam);
    }
    if req.get("legend").and_then(|l| l.as_bool()) != Some(false) {
        draw_scale_legend(&mut frame.canvas, &plan);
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
    j.insert("section".into(), section_json(&sections));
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

// -------------------------------------------------------------- the axes of the building

/// The axes that a picture shows: `axes: true` or `false`; without the word a view from straight above has them.
fn axes_for(src: &dyn ViewSource, req: &Value, cam: &Camera) -> Result<Vec<Axis>, ApiErr> {
    let above = || {
        let d = [cam.eye[0] - cam.target[0], cam.eye[1] - cam.target[1], cam.eye[2] - cam.target[2]];
        d[2] > 0.999 * dot(d, d).sqrt()
    };
    let wanted = match req.get("axes") {
        None | Some(Value::Null) => above(),
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(err("bad_args", "axes is true or false")),
    };
    Ok(if wanted { src.axes() } else { Vec::new() })
}

/// The axes as long as a plan of what is in `bb` has them.
fn drawn(axes: Vec<Axis>, bb: &BBox) -> Vec<Axis> {
    let out = 0.05 * (bb.hi[0] - bb.lo[0]).max(bb.hi[1] - bb.lo[1]);
    axes.into_iter().map(|a| Axis { points: a.drawn(bb, out), ..a }).collect()
}

/// The box of a plan with the ends of the axes and their circles in it; `false`: it holds them already.
fn make_room(bb: &mut BBox, axes: &[Axis]) -> bool {
    if bb.is_empty() || axes.is_empty() {
        return false;
    }
    let before = (bb.lo, bb.hi);
    let (lo, hi) = before;
    let room = 0.05 * (hi[0] - lo[0]).max(hi[1] - lo[1]);
    for p in axes.iter().flat_map(|a| &a.points) {
        // an axis that runs far out of the building does not make the building small
        if (0..2).all(|k| p[k] > lo[k] - 0.5 * (hi[k] - lo[k]) && p[k] < hi[k] + 0.5 * (hi[k] - lo[k])) {
            for k in 0..2 {
                bb.lo[k] = bb.lo[k].min(p[k] - room);
                bb.hi[k] = bb.hi[k].max(p[k] + room);
            }
        }
    }
    before != (bb.lo, bb.hi)
}

const AXIS: [u8; 3] = [176, 42, 42];

/// The axes as lines of long and short strokes with their tags in circles at both ends.
fn draw_axes(canvas: &mut Canvas, axes: &[Axis], cam: &Camera) {
    if axes.is_empty() {
        return;
    }
    let (w, h) = (canvas.w, canvas.h);
    let proj = Projector::new(cam, w, h);
    let k = if w.max(h) >= 1400 { 2 } else { 1 };
    let mut taken: Vec<(f64, f64)> = Vec::new();
    for a in axes {
        let r = (text_width(&a.tag, k).max(text_height(k)) as f64) / 2.0 + 4.0 * k as f64;
        let at: Vec<Option<(f64, f64)>> = a.points.iter().map(|p| proj.pixel_of(*p)).collect();
        let mut run = 0.0;
        for pair in at.windows(2) {
            let (Some(p), Some(q)) = (pair[0], pair[1]) else { continue };
            let long = (q.0 - p.0).hypot(q.1 - p.1);
            // no further than the picture reaches: a line can end a long way outside of it
            for i in 0..=(long.min(20_000.0) as usize) {
                let t = i as f64 / long.max(1.0);
                let (x, y) = (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t);
                // a long stroke, a gap, a point, a gap
                if matches!((run + i as f64).rem_euclid(24.0 * k as f64) / k as f64, s if s < 14.0 || (18.0..20.0).contains(&s)) {
                    canvas.blend(x.round() as i64, y.round() as i64, AXIS, 0.85);
                }
            }
            run += long;
        }
        if a.tag.is_empty() || at.len() < 2 {
            continue;
        }
        for (end, next) in [(0, 1), (at.len() - 1, at.len() - 2)] {
            let (Some(p), Some(q)) = (at[end], at[next]) else { continue };
            let long = (q.0 - p.0).hypot(q.1 - p.1).max(1e-9);
            // the circle stands beyond the end of the line
            let c = (p.0 - (q.0 - p.0) / long * r, p.1 - (q.1 - p.1) / long * r);
            if taken.iter().any(|t| (t.0 - c.0).hypot(t.1 - c.1) < 2.0 * r) {
                continue;
            }
            taken.push(c);
            let span = r.ceil() as i64 + 1;
            for dy in -span..=span {
                for dx in -span..=span {
                    let (x, y) = (c.0.round() as i64 + dx, c.1.round() as i64 + dy);
                    let d = (dx as f64).hypot(dy as f64);
                    if d < r - 0.5 {
                        canvas.blend(x, y, [255, 255, 255], 0.92);
                    }
                    canvas.blend(x, y, AXIS, (1.0 - (d - r).abs() / k as f64).clamp(0.0, 1.0) as f32);
                }
            }
            let (tw, th) = (text_width(&a.tag, k) as i64, 7 * k as i64);
            canvas.draw_text(c.0.round() as i64 - tw / 2, c.1.round() as i64 - th / 2, &a.tag, k, AXIS, None);
        }
    }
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
    let body = plan.bbox;
    if set == "plans" && !plan.isolated && req.get("axes") != Some(&json!(false)) {
        make_room(&mut plan.bbox, &drawn(src.axes(), &body));
    }
    let bb = if plan.bbox.is_empty() { unit_box() } else { plan.bbox };
    let aspect = w as f64 / h as f64;
    let health = src.health();
    let shown = plan.styles.iter().filter(|s| s.visible).count();

    // (label, camera, section)
    let mut jobs: Vec<(String, Camera, Vec<Section>)> = Vec::new();
    match set {
        "overview" => {
            for name in ["iso_ne", "iso_nw", "iso_se", "iso_sw", "top", "front", "back", "left", "right"] {
                jobs.push((name.to_string(), Camera::preset(name, &bb, aspect).expect("preset"), Vec::new()));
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
                let sec = Section::across(2, elev + above, true);
                jobs.push((
                    format!("{} @{}m", ascii(&name), trim_num(above)),
                    Camera::preset("top", &bb, aspect).expect("preset"),
                    vec![sec],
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
                jobs.push((format!("az {}", az.round() as i64), Camera::orbit(&bb, az, e, true, 0.0), Vec::new()));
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
                let sec = Section::across(axis, at, true);
                let cam = named_camera(section_view_name(axis, true), &bb, aspect).expect("preset");
                let axis_name = ["x", "y", "z"][axis];
                jobs.push((format!("{axis_name}={}m", trim_num(at)), cam, vec![sec]));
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
        draw_axes(&mut f.canvas, &drawn(axes_for(src, req, cam)?, &body), cam);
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
        for v in [*i as u32 + 1, fv, vc, fi, ic, fl, lc, (d.closed as u32) | ((d.flip as u32) << 1) | ((d.sides as u32) << 8)] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        let (rgb, alpha) = if st.pale { (VEIL, PALE) } else { (st.rgb, st.alpha) };
        for c in [rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0, alpha] {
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

/// Operation `paint`: the colours that `view` and `mesh_buffers` would give the elements for the same request, without a
/// picture and without the geometry, so that a model on the screen changes them at once. Every list has one entry per
/// element, the entry `i` for the element `ids[i + 1]`: `rgb` its colour as a number, `row` its row of the legend or null, `number` what it is
/// coloured by (only with a scale). `shown` is 0 for what the request does not show, 1 for a shadow and 2 for the rest.
/// With `"names": true` also `name`, `class` and `storey`, for a table.
pub fn paint(src: &dyn ViewSource, req: &Value) -> Result<Value, ApiErr> {
    let (scene, _) = src.scene_for(want_cut(req)?);
    let plan = make_plan(src, scene, req)?;
    let list = |f: &dyn Fn(&Style) -> u32| plan.styles.iter().map(f).collect::<Vec<u32>>();
    let mut out = json!({
        "legend": plan.legend,
        "rgb": list(&|s| (s.rgb[0] as u32) << 16 | (s.rgb[1] as u32) << 8 | s.rgb[2] as u32),
        "row": plan.rows,
        "shown": list(&|s| if !s.visible { 0 } else if s.pale { 1 } else { 2 }),
        "ids": scene.id_table(),
    });
    if let Some(s) = &plan.scale {
        out["scale"] = s.clone();
        out["number"] = json!(plan.numbers);
    }
    if req.get("names").and_then(|n| n.as_bool()) == Some(true) {
        out["name"] = scene.infos.iter().map(|i| json!(i.name)).collect();
        out["class"] = scene.infos.iter().map(|i| json!(i.class)).collect();
        out["storey"] = scene.infos.iter().map(|i| json!(i.storey)).collect();
    }
    if !plan.unknown_guids.is_empty() {
        out["unknown_guids"] = json!(plan.unknown_guids);
    }
    Ok(out)
}

/// `mesh_buffers` with `"bundle": true` (binary call only): the reply and the buffers in one piece ([`pack`]), so that
/// both are of the same state of the document whatever is edited meanwhile. The reply also says which state that is
/// (`rev`) and how the model is (`health`, null for a drawing); with `"groups": true` what the elements are grouped by, and
/// with `"paint": {...}` the colours that [`paint`] gives for that request, null when the model has no such colours.
pub(crate) fn mesh_bundle(src: &dyn ViewSource, req: &Value, rev: u64) -> Result<Vec<u8>, ApiErr> {
    let (mut meta, bytes) = mesh_buffers(src, req)?;
    meta["rev"] = json!(rev);
    meta["health"] = health_json(&src.health());
    if req.get("groups").and_then(|g| g.as_bool()) == Some(true) {
        meta["groups"] = src.groups().json();
    }
    if let Some(p) = req.get("paint").filter(|p| p.is_object()) {
        meta["paint"] = paint(src, p).unwrap_or(Value::Null);
    }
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
