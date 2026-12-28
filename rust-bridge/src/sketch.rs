// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! С25: the house sketch for Sikkatu. The main way of Sikkatu to a plan is the plan the person drew (decision 23 of
//! Sikkatu, PR 3.7, about 20 cm): closed outlines on agreed layers with a name inside each room. This module makes
//! such a drawing (`new_dxf {"template": "house_sketch"}`), adds its parts in one step each (`edit` action
//! `sketch_add`) and reads it back with the same checks as Sikkatu's `sketch.read` (`sketch`). The edits that keep a room
//! together with its name and its doors are in `sketch_edit.rs`.
//!
//! The layers (DXF, `$INSUNITS` = 4, millimetres):
//!
//! | layer | entities | meaning |
//! | --- | --- | --- |
//! | `SKT_PLOT` | one closed LWPOLYLINE | the plot |
//! | `SKT_ROOM` | closed LWPOLYLINEs | rooms, along the axes of their walls |
//! | `SKT_LABEL` | TEXT or MTEXT inside an outline | the name of a room; XDATA `SKT` `kind:<kind>` |
//! | `SKT_ENTRY` | POINT or short LINE | the entrance |
//! | `SKT_NORTH` | LINE | towards north (without it north is +Y) |
//! | `SKT_DOOR`, `SKT_WINDOW` | LINE along a wall | its middle is the place, its length the width |
//! | `SKT_STAIR` | closed LWPOLYLINE | a stair from this storey to the next |
//!
//! A storey is a suffix: `SKT_ROOM-2` is the second storey; a layer without one is the first. The plot, the entrance
//! and the north belong to the site and have no suffix.
use std::collections::BTreeSet;

use acadrust::document::CadDocument;
use acadrust::entities::{AttachmentPoint, EntityType, Line, LwPolyline, LwVertex, MText, Point};
use acadrust::tables::{AppId, Layer};
use acadrust::types::{Color, Vector2, Vector3};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use i_overlay::i_float::int::point::IntPoint;
use serde_json::{json, Map, Value};

use crate::view::ApiErr;

pub const PLOT: &str = "SKT_PLOT";
pub const ROOM: &str = "SKT_ROOM";
pub const LABEL: &str = "SKT_LABEL";
pub const ENTRY: &str = "SKT_ENTRY";
pub const NORTH: &str = "SKT_NORTH";
pub const DOOR: &str = "SKT_DOOR";
pub const WINDOW: &str = "SKT_WINDOW";
pub const STAIR: &str = "SKT_STAIR";

/// The layers of the agreement and their colours (ACI).
pub const LAYERS: [(&str, i16); 8] =
    [(PLOT, 3), (ROOM, 7), (LABEL, 2), (ENTRY, 1), (NORTH, 5), (DOOR, 30), (WINDOW, 4), (STAIR, 6)];

/// The layers that carry a storey suffix.
const STOREY_LAYERS: [&str; 5] = [ROOM, LABEL, DOOR, WINDOW, STAIR];

/// The kinds of rooms the label of a room says in its XDATA (`kind:<kind>`), so Sikkatu knows the kind whatever the
/// language of the name.
/// 1.3.5 (Б3): the 15 kinds of Sikkatu, with `dining` and `stair` (a room of a stair: Sikkatu takes its outline as the
/// stair).
pub const KINDS: [&str; 15] = [
    "living", "kitchen", "dining", "bedroom", "bathroom", "toilet", "hall", "corridor", "stair", "office", "storage", "utility", "terrace",
    "carport", "other",
];

/// The most storeys of a sketch (the app offers three).
pub const MAX_STOREY: u8 = 9;

/// The thresholds of Sikkatu's `data/sketch.json`, in millimetres and square metres.
pub const PLOT_MIN_MM: f64 = 3000.0;
pub const PLOT_MAX_MM: f64 = 2_000_000.0;
pub const GAP_MM: f64 = 50.0;
/// 1.3.5 (Б1): how far the middle of a door or a window may be from a side of a room of its storey for Sikkatu to
/// put it there (`opening_reach_mm` of Sikkatu's `data/sketch_plan.json`).
pub const OPENING_REACH_MM: f64 = 300.0;
pub const OUTSIDE_M2: f64 = 0.01;
pub const OVERLAP_SHARE: f64 = 0.05;
/// The height of the letters of a label (Sikkatu's `text_mm`).
pub const TEXT_MM: f64 = 250.0;
/// PR 3.13 of Sikkatu: an arc of a polyline (`bulge`) is halved until the sagitta of a piece is at most this (`arc_mm`).
pub const ARC_MM: f64 = 20.0;
/// The most halvings of one arc.
const ARC_DEPTH: u8 = 16;
/// PR 3.13 of Sikkatu: objects farther than this from the origin of the drawing are read from the corner of the plot
/// (`far_mm`: UTM coordinates, metres from a far point).
pub const FAR_MM: f64 = 1_000_000.0;
/// PR 3.13 of Sikkatu: objects of the layers spread over more than this (the range of Sikkatu's geometry, 10 km) are
/// in wrong units.
pub const EXTENT_MAX_MM: f64 = 10_000_000.0;
/// PR 3.13 of Sikkatu: the bounds of the usual larger side of a room (`room_side_min_mm`, `room_side_max_mm`).
pub const ROOM_SIDE_MIN_MM: f64 = 1000.0;
pub const ROOM_SIDE_MAX_MM: f64 = 40_000.0;
/// PR 3.13 of Sikkatu: the units of an area written under the name of a room (`area_units`), lower case, no spaces.
pub const AREA_UNITS: [&str; 9] = ["м²", "м2", "m²", "m2", "кв.м", "кв.м.", "квм", "sq.m", "sqm"];
/// The longest name of a room (Sikkatu's `label_max_chars`).
pub const LABEL_MAX_CHARS: usize = 60;
/// The units Sikkatu tries, in its order, when the sizes do not fit those of the drawing: millimetres, metres,
/// centimetres, inches, feet.
const UNITS_TRIED: [i16; 5] = [4, 6, 5, 1, 2];
/// The grid the sketch tools put points on.
pub const GRID_MM: f64 = 100.0;

pub(crate) fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

pub(crate) fn bad(msg: impl Into<String>) -> ApiErr {
    err("bad_args", msg)
}

/// The layer of `base` on `storey` (1 = no suffix).
pub fn layer(base: &str, storey: u8) -> String {
    if storey <= 1 || !STOREY_LAYERS.contains(&base) {
        base.to_string()
    } else {
        format!("{base}-{storey}")
    }
}

/// `(base layer, storey)` of a layer name of the agreement (any case); `None` for any other layer.
pub fn split_layer(name: &str) -> Option<(&'static str, u8)> {
    let up = name.trim().to_ascii_uppercase();
    for (base, _) in LAYERS {
        if up == base {
            return Some((base, 1));
        }
        if let Some(rest) = up.strip_prefix(base).and_then(|r| r.strip_prefix('-')) {
            if let Ok(n) = rest.parse::<u8>() {
                if STOREY_LAYERS.contains(&base) && (1..=MAX_STOREY).contains(&n) {
                    return Some((base, n));
                }
            }
        }
    }
    None
}

/// Whether the drawing is a sketch: it has the layers of rooms or of the plot.
pub fn is_sketch(doc: &CadDocument) -> bool {
    doc.layers.iter().any(|l| matches!(split_layer(&l.name), Some((PLOT, _)) | Some((ROOM, _))))
}

/// Millimetres per unit of `$INSUNITS` (Sikkatu's `scale_of`): unknown and unitless drawings are millimetres.
pub fn mm_per_unit(insunits: i16) -> f64 {
    match insunits {
        1 => 25.4,
        2 => 304.8,
        5 => 10.0,
        6 => 1000.0,
        14 => 100.0,
        _ => 1.0,
    }
}

pub(crate) fn ensure_layer(doc: &mut CadDocument, name: &str, aci: i16) -> Result<(), ApiErr> {
    if doc.layers.contains(name) {
        return Ok(());
    }
    let mut l = Layer::new(name);
    l.color = Color::from_index(aci);
    doc.layers.add(l).map_err(|m| err("edit_failed", format!("cannot create layer {name}: {m}")))
}

pub(crate) fn ensure_app(doc: &mut CadDocument) -> Result<(), ApiErr> {
    if !doc.app_ids.contains("SKT") {
        // 1.3.5 (А1): a handle of its own, or the writer puts 0 there
        let mut app = AppId::new("SKT");
        app.handle = doc.allocate_handle();
        doc.app_ids
            .add(app)
            .map_err(|m| err("edit_failed", format!("cannot register the XDATA application SKT: {m}")))?;
    }
    Ok(())
}

/// The new sketch: every layer of the agreement for the first storey, millimetres, the application `SKT` and a snap
/// and grid of [`GRID_MM`].
pub fn make(doc: &mut CadDocument) -> Result<(), ApiErr> {
    doc.header.insertion_units = 4;
    for (name, aci) in LAYERS {
        ensure_layer(doc, name, aci)?;
    }
    ensure_app(doc)?;
    for vp in doc.vports.iter_mut() {
        vp.snap_spacing = Vector2::new(GRID_MM, GRID_MM);
        vp.grid_spacing = Vector2::new(GRID_MM, GRID_MM);
        vp.snap_on = true;
        vp.grid_on = true;
    }
    Ok(())
}

// --------------------------------------------------------------------------------------------- geometry

pub(crate) type P = [f64; 2];

fn area2(c: &[P]) -> f64 {
    let n = c.len();
    (0..n).map(|i| {
        let (a, b) = (c[i], c[(i + 1) % n]);
        a[0] * b[1] - b[0] * a[1]
    })
    .sum()
}

/// Area of a closed outline (positive), in its units squared.
pub fn area(c: &[P]) -> f64 {
    (area2(c) / 2.0).abs()
}

pub(crate) fn inside(p: P, c: &[P]) -> bool {
    let mut odd = false;
    let n = c.len();
    for i in 0..n {
        let (a, b) = (c[i], c[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

/// Distance from `p` to the segment `a`-`b`, and the parameter (0..1) of the nearest point.
fn to_segment(p: P, a: P, b: P) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (x, y) = (a[0] + dx * t, a[1] + dy * t);
    (((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt(), t)
}

fn cross(o: P, a: P, b: P) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

fn segments_cross(a: P, b: P, c: P, d: P) -> bool {
    let (d1, d2, d3, d4) = (cross(c, d, a), cross(c, d, b), cross(a, b, c), cross(a, b, d));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Whether two sides of an outline that are not neighbours cross.
pub fn self_intersects(c: &[P]) -> bool {
    let n = c.len();
    if n < 4 {
        return false;
    }
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            if segments_cross(c[i], c[(i + 1) % n], c[j], c[(j + 1) % n]) {
                return true;
            }
        }
    }
    false
}

type IP = IntPoint<i64>;

fn ints(c: &[P], k: f64) -> Vec<IP> {
    c.iter().map(|p| IntPoint::new((p[0] * k).round() as i64, (p[1] * k).round() as i64)).collect()
}

fn shapes_area(res: &[Vec<Vec<IP>>], k: f64) -> f64 {
    let a2 = |c: &Vec<IP>| -> f64 {
        let n = c.len();
        (0..n).map(|i| {
            let (a, b) = (c[i], c[(i + 1) % n]);
            a.x as f64 * b.y as f64 - b.x as f64 * a.y as f64
        })
        .sum()
    };
    res.iter().map(|s| s.iter().map(a2).sum::<f64>() / 2.0).sum::<f64>().abs() / (k * k)
}

/// Area of `a ∩ b`, `a \ b` (`rule`), in the units of the outlines squared. `k` turns units into whole millimetres.
fn overlay_area(a: &[P], b: &[P], rule: OverlayRule, k: f64) -> f64 {
    let (sa, sb) = (vec![ints(a, k)], vec![ints(b, k)]);
    let res = sa.overlay(&sb, rule, FillRule::NonZero);
    shapes_area(&res, k)
}

/// Area of the union of outlines.
fn union_area(cs: &[Vec<P>], k: f64) -> f64 {
    if cs.is_empty() {
        return 0.0;
    }
    let shapes: Vec<Vec<IP>> = cs.iter().map(|c| ints(c, k)).collect();
    let res = shapes.overlay(&Vec::<Vec<IP>>::new(), OverlayRule::Union, FillRule::NonZero);
    shapes_area(&res, k)
}

/// Area of the part of the union of `cs` inside `plot`.
fn union_inside_area(cs: &[Vec<P>], plot: &[P], k: f64) -> f64 {
    if cs.is_empty() {
        return 0.0;
    }
    let shapes: Vec<Vec<IP>> = cs.iter().map(|c| ints(c, k)).collect();
    let res = shapes.overlay(&vec![ints(plot, k)], OverlayRule::Intersect, FillRule::NonZero);
    shapes_area(&res, k)
}

/// The point inside an outline farthest from its sides (where the name of a room goes): a grid, then finer grids round
/// the best one, down to `min_cell`.
pub fn pole(c: &[P], min_cell: f64) -> P {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in c {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let edge = |p: P| -> f64 {
        let n = c.len();
        (0..n).map(|i| to_segment(p, c[i], c[(i + 1) % n]).0).fold(f64::INFINITY, f64::min)
    };
    let centre = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mut best = (centre, if inside(centre, c) { edge(centre) } else { -1.0 });
    let mut cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 16.0).max(min_cell);
    let (mut c0, mut c1) = (lo, hi);
    for _ in 0..12 {
        let mut x = c0[0];
        while x <= c1[0] + 1e-9 {
            let mut y = c0[1];
            while y <= c1[1] + 1e-9 {
                let p = [x, y];
                if inside(p, c) {
                    let d = edge(p);
                    if d > best.1 {
                        best = (p, d);
                    }
                }
                y += cell;
            }
            x += cell;
        }
        if cell <= min_cell {
            break;
        }
        c0 = [best.0[0] - cell, best.0[1] - cell];
        c1 = [best.0[0] + cell, best.0[1] + cell];
        cell = (cell / 4.0).max(min_cell);
    }
    best.0
}

/// A point inside an outline near the upper left corner of its box (`inset` in from it), where the numbers of the
/// plot do not cover the house in its middle; `None` when that point is not inside.
fn corner_of(c: &[P], inset: f64) -> Option<P> {
    let x = c.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let y = c.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    let p = [x + inset * 2.0, y - inset];
    inside(p, c).then_some(p)
}

// ------------------------------------------------------------------------------------------- reading

fn key_of(e: &EntityType) -> String {
    format!("{:X}", e.common().handle.value())
}

/// The inner points of the arc from `a` to `b` whose bulge is `bulge` (the tangent of a quarter of its angle, positive
/// anticlockwise), the arc halved until the sagitta of a piece is at most `sagitta` (PR 3.13 of Sikkatu). Square roots
/// only, as Sikkatu computes it, so the points are the same: the middle of an arc stands off the middle of its chord by
/// `(dy, -dx) * bulge / 2`, and a half of an arc has the bulge `b / (1 + sqrt(1 + b^2))`.
fn arc_points(a: P, b: P, bulge: f64, sagitta: f64, depth: u8, out: &mut Vec<P>) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let chord = (dx * dx + dy * dy).sqrt();
    if depth == 0 || chord == 0.0 || (bulge * chord / 2.0).abs() <= sagitta {
        return;
    }
    let mid = [(a[0] + b[0]) / 2.0 + dy * bulge / 2.0, (a[1] + b[1]) / 2.0 - dx * bulge / 2.0];
    let half = bulge / (1.0 + (1.0 + bulge * bulge).sqrt());
    arc_points(a, mid, half, sagitta, depth - 1, out);
    out.push(mid);
    arc_points(mid, b, half, sagitta, depth - 1, out);
}

/// The points of a polyline as Sikkatu reads them (PR 3.13), and the gap between its ends (0 when closed). A side with
/// a bulge goes along its arc (to the next vertex; of a closed polyline also from the last to the first). Repeated
/// points go; a last point on the first one or not farther than [`GAP_MM`] from it goes while more than three are left,
/// and the outline is closed: the click that closes an outline on its first point, or just beside it. `mm` is
/// millimetres per unit.
fn outline(pl: &LwPolyline, mm: f64) -> (Vec<P>, f64) {
    let n = pl.vertices.len();
    let mut raw: Vec<P> = Vec::new();
    for (i, v) in pl.vertices.iter().enumerate() {
        let a = [v.location.x, v.location.y];
        raw.push(a);
        if v.bulge.is_finite() && v.bulge != 0.0 && (i + 1 < n || pl.is_closed) {
            let w = &pl.vertices[(i + 1) % n];
            arc_points(a, [w.location.x, w.location.y], v.bulge, ARC_MM / mm, ARC_DEPTH, &mut raw);
        }
    }
    let mut pts: Vec<P> = Vec::new();
    for p in raw {
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    let ends = |pts: &[P]| {
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
    };
    let mut clicked = false;
    if pts.len() >= 2 && pts.first() == pts.last() {
        pts.pop();
        clicked = true;
    }
    while pts.len() > 3 && ends(&pts) * mm <= GAP_MM {
        pts.pop();
        clicked = true;
    }
    let gap = if pl.is_closed || clicked || pts.len() < 2 { 0.0 } else { ends(&pts) };
    (pts, gap)
}

/// The text of a label as a name, as Sikkatu cleans it: no control characters, braces or angle brackets, single
/// spaces, at most [`LABEL_MAX_CHARS`] characters.
fn clean_label(text: &str) -> String {
    let kept: String = text.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | '{' | '}') { ' ' } else { c }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LABEL_MAX_CHARS).collect()
}

/// The name a caption gives (PR 3.13 of Sikkatu): its first line, and the lines after it that are not an area ("14,2
/// м²": digits with a point or a comma, then one of [`AREA_UNITS`], spaces aside), cleaned.
pub fn caption_name(plain: &str) -> String {
    let is_area = |l: &str| {
        let t: String = l.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        let end = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(t.len());
        t.starts_with(|c: char| c.is_ascii_digit()) && AREA_UNITS.contains(&&t[end..])
    };
    let lines: Vec<&str> = plain.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let kept: Vec<&str> = lines.iter().enumerate().filter(|(i, l)| *i == 0 || !is_area(l)).map(|(_, l)| *l).collect();
    clean_label(&kept.join(" "))
}

/// The text of a TEXT or an MTEXT of a label: a letter beyond the code page of the file stays `\U+XXXX` in it (PR 3.13
/// of Sikkatu) or `\M+nXXXX`, then the markup goes (`\P` is a new line).
pub(crate) fn label_plain(value: &str) -> String {
    crate::scene_build::plain_text(&acadrust::io::dxf::code_page::decode_legacy_escapes(value))
}

/// Whether a layer is one of the sketch by its name (`SKT_...`, any case), known or not.
fn sketch_layer(name: &str) -> bool {
    name.trim().to_ascii_uppercase().starts_with("SKT_")
}

/// Where the objects of the layers lie (PR 3.13 of Sikkatu), in millimetres of the drawing.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Frame {
    /// The larger side of the box of the objects of the known layers.
    extent_mm: f64,
    /// The corner Sikkatu reads the sketch from when it lies farther than [`FAR_MM`] from the origin: the corner of the
    /// box of the plot (without one, of all the objects), floored to a whole metre.
    origin_mm: Option<[i64; 2]>,
}

/// The [`Frame`] of the objects of the layers the reading knows, by their points: the vertices of a polyline, the
/// insertion point of a text, a point, the ends of a line. The plot is the first object of `SKT_PLOT` that has points.
fn frame_of(doc: &CadDocument, mm: f64) -> Frame {
    let mut all: Vec<P> = Vec::new();
    let mut plot: Vec<P> = Vec::new();
    for e in doc.entities() {
        let Some((base, _)) = split_layer(&e.common().layer) else { continue };
        let pts: Vec<P> = match e {
            EntityType::LwPolyline(pl) => pl.vertices.iter().map(|v| [v.location.x, v.location.y]).collect(),
            EntityType::Text(t) => vec![[t.insertion_point.x, t.insertion_point.y]],
            EntityType::MText(t) => vec![[t.insertion_point.x, t.insertion_point.y]],
            EntityType::Point(p) => vec![[p.location.x, p.location.y]],
            EntityType::Line(l) => vec![[l.start.x, l.start.y], [l.end.x, l.end.y]],
            _ => Vec::new(),
        };
        let pts: Vec<P> = pts.into_iter().map(|p| [p[0] * mm, p[1] * mm]).filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
        if base == PLOT && plot.is_empty() {
            plot.clone_from(&pts);
        }
        all.extend(pts);
    }
    let bounds = |v: &[P]| {
        v.iter().fold([f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY], |b, p| {
            [b[0].min(p[0]), b[1].max(p[0]), b[2].min(p[1]), b[3].max(p[1])]
        })
    };
    if all.is_empty() {
        return Frame::default();
    }
    let [x0, x1, y0, y1] = bounds(&all);
    let extent_mm = (x1 - x0).max(y1 - y0);
    let far = x0.abs().max(x1.abs()).max(y0.abs()).max(y1.abs());
    if extent_mm > EXTENT_MAX_MM || far <= FAR_MM {
        return Frame { extent_mm, origin_mm: None };
    }
    let corner = if plot.is_empty() {
        [x0, y0]
    } else {
        let b = bounds(&plot);
        [b[0], b[2]]
    };
    let metre = |v: f64| (v / 1000.0).floor() as i64 * 1000;
    Frame { extent_mm, origin_mm: Some([metre(corner[0]), metre(corner[1])]) }
}

/// The kind an XDATA `SKT` record of a label says (`kind:<kind>`).
pub fn kind_of_xdata(e: &EntityType) -> Option<String> {
    let rec = e.common().extended_data.get_record("SKT")?;
    rec.values.iter().find_map(|v| match v {
        XDataValue::String(s) => s.strip_prefix("kind:").map(|k| k.trim().to_ascii_lowercase()).filter(|k| KINDS.contains(&k.as_str())),
        _ => None,
    })
}

/// The kind a name says, by the names of the app in its languages and the words of Sikkatu's English list.
pub fn kind_of_name(name: &str) -> Option<&'static str> {
    let low = name.trim().to_lowercase().replace('ё', "е");
    if low.is_empty() {
        return None;
    }
    // words of Thai have no spaces between them: a name goes on right after its first word, and the longest one that fits is meant
    let thai = |w: &str| w.starts_with(|c| ('\u{e01}'..='\u{e5b}').contains(&c));
    let fits = |w: &str| low == w || low.starts_with(&format!("{w} ")) || thai(w) && low.starts_with(w);
    let found = NAMES.iter().flat_map(|(kind, words)| words.iter().filter(|w| fits(w)).map(move |w| (*kind, w.len())));
    if let Some((kind, _)) = found.rev().max_by_key(|f| f.1) {
        return Some(kind);
    }
    KINDS.iter().find(|k| low == **k).copied()
}

/// The names of the kinds as the app writes them (en, ru, zh, es-MX, th), lower case.
const NAMES: [(&str, &[&str]); 14] = [
    ("living", &["living room", "гостиная", "客厅", "sala", "estancia", "ห้องนั่งเล่น", "ห้องรับแขก"]),
    ("kitchen", &["kitchen", "кухня", "厨房", "cocina", "ห้องครัว", "ครัว"]),
    ("dining", &["dining room", "dining", "столовая", "餐厅", "comedor", "ห้องรับประทานอาหาร", "ห้องอาหาร", "ห้องทานข้าว"]),
    ("bedroom", &["bedroom", "спальня", "卧室", "recámara", "recamara", "ห้องนอน"]),
    ("bathroom", &["bathroom", "санузел", "ванная", "卫生间", "浴室", "baño completo", "baño", "ห้องน้ำ", "ห้องอาบน้ำ"]),
    ("toilet", &["toilet", "туалет", "厕所", "medio baño", "ห้องส้วม", "ห้องสุขา"]),
    ("hall", &["hall", "холл", "прихожая", "门厅", "vestíbulo", "recibidor", "โถงทางเข้า", "โถง"]),
    ("corridor", &["corridor", "коридор", "走廊", "pasillo", "ทางเดิน", "โถงทางเดิน"]),
    ("stair", &["staircase", "stairs", "stair", "лестница", "лестничная клетка", "楼梯", "escalera", "บันได", "โถงบันได", "ห้องบันได"]),
    ("office", &["office", "study", "кабинет", "书房", "estudio", "oficina", "ห้องทำงาน", "ห้องหนังสือ"]),
    ("storage", &["storage", "кладовая", "储藏室", "bodega", "despensa", "ห้องเก็บของ"]),
    ("utility", &["utility room", "подсобная", "杂物间", "cuarto de servicio", "cuarto de lavado", "ห้องซักรีด", "ห้องซักล้าง", "ห้องแม่บ้าน"]),
    ("terrace", &["terrace", "терраса", "露台", "terraza", "ระเบียง", "เฉลียง"]),
    ("carport", &["carport", "навес", "车棚", "cochera", "โรงจอดรถ", "ที่จอดรถ", "โรงรถ"]),
];

#[derive(Clone, Debug)]
pub(crate) struct Outline {
    pub(crate) h: String,
    pub(crate) storey: u8,
    pub(crate) pts: Vec<P>,
    pub(crate) gap: f64,
}

impl Outline {
    fn closed(&self, mm: f64) -> bool {
        self.gap * mm <= GAP_MM && self.pts.len() >= 3
    }
    fn good(&self, mm: f64) -> bool {
        self.closed(mm) && !self_intersects(&self.pts)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Label {
    pub(crate) h: String,
    pub(crate) storey: u8,
    pub(crate) text: String,
    pub(crate) at: P,
    pub(crate) kind: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Opening {
    pub(crate) h: String,
    pub(crate) storey: u8,
    pub(crate) door: bool,
    pub(crate) a: P,
    pub(crate) b: P,
}

#[derive(Default)]
pub(crate) struct Read {
    pub(crate) mm: f64,
    pub(crate) plots: Vec<Outline>,
    pub(crate) rooms: Vec<Outline>,
    pub(crate) stairs: Vec<Outline>,
    pub(crate) labels: Vec<Label>,
    pub(crate) openings: Vec<Opening>,
    pub(crate) entries: Vec<(String, P)>,
    pub(crate) norths: Vec<(String, P, P)>,
    /// The objects of the layers `SKT_*` the reading does not take, in the order of the file: handle, layer, DXF type
    /// (PR 3.13 of Sikkatu).
    pub(crate) unused: Vec<(String, String, String)>,
    pub(crate) frame: Frame,
}

pub(crate) fn read_doc(doc: &CadDocument) -> Read {
    let mm = mm_per_unit(doc.header.insertion_units);
    let mut r = Read { mm, frame: frame_of(doc, mm), ..Read::default() };
    for e in doc.entities() {
        let h = key_of(e);
        let unused = |e: &EntityType| (h.clone(), e.common().layer.clone(), e.as_entity().entity_type().to_string());
        let Some((base, storey)) = split_layer(&e.common().layer) else {
            // a layer of the sketch the reading does not know (`SKT_TREE`, a storey beyond 9, the plot of a storey)
            if sketch_layer(&e.common().layer) {
                r.unused.push(unused(e));
            }
            continue;
        };
        match (base, e) {
            (PLOT, EntityType::LwPolyline(pl)) => {
                let (pts, gap) = outline(pl, mm);
                r.plots.push(Outline { h, storey: 1, pts, gap });
            }
            (ROOM, EntityType::LwPolyline(pl)) => {
                let (pts, gap) = outline(pl, mm);
                r.rooms.push(Outline { h, storey, pts, gap });
            }
            (STAIR, EntityType::LwPolyline(pl)) => {
                let (pts, gap) = outline(pl, mm);
                r.stairs.push(Outline { h, storey, pts, gap });
            }
            (LABEL, EntityType::Text(t)) => {
                let text = caption_name(&label_plain(&t.value));
                let kind = kind_of_xdata(e).or_else(|| kind_of_name(&text).map(str::to_string));
                r.labels.push(Label { h, storey, text, at: [t.insertion_point.x, t.insertion_point.y], kind });
            }
            (LABEL, EntityType::MText(t)) => {
                let text = caption_name(&label_plain(&t.value));
                let kind = kind_of_xdata(e).or_else(|| kind_of_name(&text).map(str::to_string));
                r.labels.push(Label { h, storey, text, at: [t.insertion_point.x, t.insertion_point.y], kind });
            }
            (DOOR | WINDOW, EntityType::Line(l)) => {
                r.openings.push(Opening { h, storey, door: base == DOOR, a: [l.start.x, l.start.y], b: [l.end.x, l.end.y] });
            }
            (ENTRY, EntityType::Point(p)) => r.entries.push((h, [p.location.x, p.location.y])),
            (ENTRY, EntityType::Line(l)) => r.entries.push((h, [(l.start.x + l.end.x) / 2.0, (l.start.y + l.end.y) / 2.0])),
            (NORTH, EntityType::Line(l)) => r.norths.push((h, [l.start.x, l.start.y], [l.end.x, l.end.y])),
            // a type the reading does not take on this layer: a CIRCLE on SKT_ROOM, a LINE on SKT_PLOT ...
            _ => r.unused.push(unused(e)),
        }
    }
    r
}

fn issue(code: &str, level: &str, handles: Vec<String>, storey: Option<u8>, detail: Value) -> Value {
    let mut v = json!({"code": code, "level": level, "handles": handles});
    if let Some(s) = storey {
        v["storey"] = json!(s);
    }
    if !detail.is_null() {
        v["data"] = detail;
    }
    v
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// The larger side of the box of an outline, in its units.
fn larger_side(c: &[P]) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in c {
        for i in 0..2 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (hi[0] - lo[0]).max(hi[1] - lo[1])
}

/// `sketch-units-suspect` (PR 3.13 of Sikkatu): a size, millimetres as `$INSUNITS` says, outside `lo..=hi`. `key` names
/// the size in `data` (`extent_mm`, `side_mm` of the plot, `room_side_mm`); `suggest_insunits` is the first of the
/// units Sikkatu tries (millimetres, metres, centimetres, inches, feet), other than those of the drawing, in which the
/// size fits.
fn units_issue(insunits: i16, mm: f64, size: f64, (lo, hi): (f64, f64), handles: Vec<String>, key: &str) -> Value {
    let mut data = Map::new();
    data.insert(key.into(), json!(size.round()));
    data.insert("insunits".into(), json!(insunits));
    let fits = |u: i16| {
        let k = mm_per_unit(u) / mm;
        (k - 1.0).abs() > 1e-9 && (lo..=hi).contains(&(size * k))
    };
    if let Some(u) = UNITS_TRIED.into_iter().find(|&u| fits(u)) {
        data.insert("suggest_insunits".into(), json!(u));
    }
    issue("sketch-units-suspect", "error", handles, None, Value::Object(data))
}

/// `data` with the name of a room under `key` when the room has a caption (PR 3.13 of Sikkatu: findings name rooms).
fn named(mut data: Value, key: &str, label: Option<&Label>) -> Value {
    if let Some(l) = label {
        if !data.is_object() {
            data = json!({});
        }
        data[key] = json!(l.text);
    }
    data
}

/// `sketch`: what the sketch holds and what is wrong with it, by the checks of Sikkatu's `sketch.read` and those of
/// this agreement (`docs/API.md`). Areas are m² (the drawing's units by `$INSUNITS`).
pub fn op_read(doc: &CadDocument) -> Value {
    let r = read_doc(doc);
    let mm = r.mm;
    let m2 = mm * mm / 1e6;
    let k = mm; // units -> whole millimetres for the polygon operations
    let insunits = doc.header.insertion_units;
    let mut issues: Vec<Value> = Vec::new();
    // The units (PR 3.13 of Sikkatu): the extent of the objects, the size of the plot, the usual larger side of a room.
    // In wrong units every measure is wrong, so the first that does not fit is the only finding.
    let units = if r.frame.extent_mm > EXTENT_MAX_MM {
        Some(units_issue(insunits, mm, r.frame.extent_mm, (PLOT_MIN_MM, PLOT_MAX_MM), vec![], "extent_mm"))
    } else if let Some(side) = r.plots.first().filter(|p| !p.pts.is_empty()).map(|p| larger_side(&p.pts) * mm).filter(|s| !(PLOT_MIN_MM..=PLOT_MAX_MM).contains(s)) {
        Some(units_issue(insunits, mm, side, (PLOT_MIN_MM, PLOT_MAX_MM), vec![r.plots[0].h.clone()], "side_mm"))
    } else {
        // the median of the larger sides of the rooms (the upper one of an even count): a sketch without its plot,
        // drawn in metres in a drawing of millimetres
        let mut sides: Vec<f64> = r.rooms.iter().filter(|c| c.pts.len() >= 3).map(|c| larger_side(&c.pts) * mm).collect();
        sides.sort_by(f64::total_cmp);
        sides
            .get(sides.len() / 2)
            .filter(|s| !(ROOM_SIDE_MIN_MM..=ROOM_SIDE_MAX_MM).contains(*s))
            .map(|&s| units_issue(insunits, mm, s, (ROOM_SIDE_MIN_MM, ROOM_SIDE_MAX_MM), vec![], "room_side_mm"))
    };
    if let Some(u) = units {
        issues.push(u);
        return json!({"sketch": is_sketch(doc), "issues": issues, "ok": false, "rooms": [], "plot": Value::Null, "storeys": []});
    }
    // Far from the origin of the drawing (UTM coordinates): Sikkatu reads the sketch from the corner of the plot; the
    // drawing keeps its coordinates (PR 3.13 of Sikkatu).
    if let Some(o) = r.frame.origin_mm {
        issues.push(issue("sketch-origin-moved", "warning", vec![], None, json!({"origin_mm": o})));
    }
    if r.plots.len() > 1 {
        issues.push(issue("sketch-plot-many", "warning", r.plots.iter().map(|p| p.h.clone()).collect(), None, Value::Null));
    }
    // What the reading does not take (PR 3.13 of Sikkatu): one finding for the whole sketch.
    if !r.unused.is_empty() {
        let items: Vec<Value> = r.unused.iter().map(|(h, layer, t)| json!({"h": h, "layer": layer, "type": t})).collect();
        issues.push(issue("sketch-entity-unused", "warning", r.unused.iter().map(|u| u.0.clone()).collect(), None, json!({"items": items})));
    }
    // The caption of a room: the first label of its storey inside it, in the order of the file (as Sikkatu takes it).
    let label_of = |room: &Outline| r.labels.iter().find(|l| l.storey == room.storey && inside(l.at, &room.pts));
    let contours = r.plots.iter().take(1).map(|c| (c, false)).chain(r.rooms.iter().map(|c| (c, true))).chain(r.stairs.iter().map(|c| (c, false)));
    for (c, is_room) in contours {
        let label = if is_room { label_of(c) } else { None };
        if !c.closed(mm) {
            issues.push(issue("sketch-open-contour", "error", vec![c.h.clone()], Some(c.storey), named(json!({"gap_mm": (c.gap * mm).round()}), "room", label)));
        } else if self_intersects(&c.pts) {
            issues.push(issue("sketch-self-intersect", "error", vec![c.h.clone()], Some(c.storey), named(Value::Null, "room", label)));
        }
    }
    let plot = r.plots.first().filter(|c| c.good(mm));
    let rooms: Vec<&Outline> = r.rooms.iter().filter(|c| c.good(mm)).collect();
    if plot.is_none() && r.plots.is_empty() {
        issues.push(issue("sketch-plot-missing", "warning", vec![], None, Value::Null));
    }
    if let Some(plot) = plot {
        for room in &rooms {
            let outside = overlay_area(&room.pts, &plot.pts, OverlayRule::Difference, k) * m2;
            if outside > OUTSIDE_M2 {
                let data = named(json!({"outside_m2": round2(outside)}), "room", label_of(room));
                issues.push(issue("sketch-room-outside-plot", "warning", vec![room.h.clone()], Some(room.storey), data));
            }
        }
    }
    for (i, a) in rooms.iter().enumerate() {
        for b in &rooms[i + 1..] {
            if a.storey != b.storey {
                continue;
            }
            let common = overlay_area(&a.pts, &b.pts, OverlayRule::Intersect, k) * m2;
            let smaller = (area(&a.pts) * m2).min(area(&b.pts) * m2);
            if smaller > 0.0 && common > OVERLAP_SHARE * smaller {
                let data = named(named(json!({"common_m2": round2(common)}), "room", label_of(a)), "other", label_of(b));
                issues.push(issue("sketch-room-overlap", "warning", vec![a.h.clone(), b.h.clone()], Some(a.storey), data));
            }
        }
    }
    // every room one label inside, of a kind Sikkatu knows
    let mut rooms_json: Vec<Value> = Vec::new();
    for room in &r.rooms {
        let inside_labels: Vec<&Label> = r.labels.iter().filter(|l| l.storey == room.storey && inside(l.at, &room.pts)).collect();
        if room.good(mm) {
            match inside_labels.as_slice() {
                // a room without a caption is named by its area (to 0.1 m², as Sikkatu names it)
                [] => issues.push(issue(
                    "sketch-label-missing",
                    "warning",
                    vec![room.h.clone()],
                    Some(room.storey),
                    json!({"area_m2": (area(&room.pts) * m2 * 10.0).round() / 10.0}),
                )),
                [one] if one.kind.is_none() => issues.push(issue(
                    "sketch-label-unknown",
                    "warning",
                    vec![room.h.clone(), one.h.clone()],
                    Some(room.storey),
                    json!({"text": one.text}),
                )),
                [_] => {}
                many => issues.push(issue(
                    "sketch-label-many",
                    "warning",
                    std::iter::once(room.h.clone()).chain(many.iter().map(|l| l.h.clone())).collect(),
                    Some(room.storey),
                    named(Value::Null, "room", many.first().copied()),
                )),
            }
        }
        let label = inside_labels.first();
        rooms_json.push(json!({
            "h": room.h,
            "storey": room.storey,
            "area_m2": round2(area(&room.pts) * m2),
            "closed": room.closed(mm),
            "label": label.map(|l| json!({"h": l.h, "text": l.text, "kind": l.kind})),
            "at": label.map(|l| l.at).unwrap_or_else(|| pole(&room.pts, 10.0 / mm)),
            "pts": room.pts,
            "parts": crate::sketch_edit::parts(&r, room),
        }));
    }
    // a door or a window Sikkatu can put on a wall: its middle near a side of a room of its storey (the rule of
    // Sikkatu, 1.3.5 Б1; a sketch of another program draws rooms by their inner faces and openings in the gap)
    let reach = OPENING_REACH_MM / mm;
    for o in &r.openings {
        let middle = [(o.a[0] + o.b[0]) / 2.0, (o.a[1] + o.b[1]) / 2.0];
        let on_side = r.rooms.iter().filter(|room| room.storey == o.storey).any(|room| {
            let n = room.pts.len();
            (0..n).any(|i| to_segment(middle, room.pts[i], room.pts[(i + 1) % n]).0 <= reach)
        });
        if !on_side {
            issues.push(issue("sketch-opening-off-wall", "warning", vec![o.h.clone()], Some(o.storey), json!({"item": if o.door { "door" } else { "window" }})));
        }
    }
    // a stair on every storey from which there is a next one: a SKT_STAIR, or a room of the kind `stair` (Sikkatu
    // takes its outline as the stair)
    let storeys: BTreeSet<u8> = r.rooms.iter().map(|c| c.storey).collect();
    let stair_room = |s: u8| {
        r.rooms.iter().filter(|room| room.storey == s).any(|room| {
            r.labels.iter().any(|l| l.storey == s && l.kind.as_deref() == Some("stair") && inside(l.at, &room.pts))
        })
    };
    for s in &storeys {
        if storeys.contains(&(s + 1)) && !r.stairs.iter().any(|st| st.storey == *s) && !stair_room(*s) {
            issues.push(issue("sketch-stair-missing", "warning", vec![], Some(*s), json!({"to": s + 1})));
        }
    }
    let plot_json = plot.map(|p| {
        let ground: Vec<Vec<P>> = rooms.iter().filter(|c| c.storey == 1).map(|c| c.pts.clone()).collect();
        let plot_m2 = area(&p.pts) * m2;
        let built = union_inside_area(&ground, &p.pts, k) * m2;
        json!({
            "h": p.h,
            "pts": p.pts,
            "area_m2": round2(plot_m2),
            "built_m2": round2(built),
            "built_share": if plot_m2 > 0.0 { (built / plot_m2 * 1000.0).round() / 1000.0 } else { 0.0 },
            "at": corner_of(&p.pts, 800.0 / mm).unwrap_or_else(|| pole(&p.pts, 10.0 / mm)),
        })
    });
    let per_storey: Vec<Value> = storeys
        .iter()
        .map(|s| {
            let cs: Vec<Vec<P>> = rooms.iter().filter(|c| c.storey == *s).map(|c| c.pts.clone()).collect();
            json!({"storey": s, "rooms": cs.len(), "area_m2": round2(union_area(&cs, k) * m2)})
        })
        .collect();
    let ok = !issues.iter().any(|i| i["level"] == "error");
    json!({
        "sketch": is_sketch(doc),
        "ok": ok,
        "issues": issues,
        "plot": plot_json,
        "rooms": rooms_json,
        "storeys": per_storey,
        "openings": r.openings.iter().map(|o| json!({"h": o.h, "storey": o.storey, "item": if o.door { "door" } else { "window" },
            "width": round2(((o.b[0] - o.a[0]).powi(2) + (o.b[1] - o.a[1]).powi(2)).sqrt()),
            "at": [(o.a[0] + o.b[0]) / 2.0, (o.a[1] + o.b[1]) / 2.0]})).collect::<Vec<_>>(),
        "stairs": r.stairs.iter().map(|s| json!({"h": s.h, "storey": s.storey})).collect::<Vec<_>>(),
        "entries": r.entries.iter().map(|e| json!({"h": e.0, "at": e.1})).collect::<Vec<_>>(),
        "north": r.norths.first().map(|n| json!({"h": n.0, "from": n.1, "to": n.2})),
    })
}

// ------------------------------------------------------------------------------------------- adding

fn finite(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn point(v: &Value, what: &str) -> Result<P, ApiErr> {
    let a = v.as_array().filter(|a| a.len() >= 2).ok_or_else(|| bad(format!("{what} is [x, y]")))?;
    match (finite(&a[0]), finite(&a[1])) {
        (Some(x), Some(y)) => Ok([x, y]),
        _ => Err(bad(format!("{what} is [x, y] of finite numbers"))),
    }
}

pub(crate) fn need_point(p: &Value, key: &str) -> Result<P, ApiErr> {
    point(p.get(key).ok_or_else(|| bad(format!("params need \"{key}\": [x, y]")))?, &format!("\"{key}\""))
}

/// The points of a closed outline: three or more, the last one not the first again, no two the same in a row.
fn outline_points(p: &Value) -> Result<Vec<P>, ApiErr> {
    let a = p.get("pts").and_then(|x| x.as_array()).ok_or_else(|| bad("params need \"pts\": [[x, y], ...]"))?;
    if a.len() > crate::draw_ops::MAX_VERTICES {
        return Err(bad(format!("at most {} points", crate::draw_ops::MAX_VERTICES)));
    }
    let mut pts: Vec<P> = Vec::new();
    for (i, v) in a.iter().enumerate() {
        let q = point(v, &format!("pts[{i}]"))?;
        if pts.last() != Some(&q) {
            pts.push(q);
        }
    }
    if pts.len() >= 2 && pts.first() == pts.last() {
        pts.pop();
    }
    if pts.len() < 3 || area(&pts) <= 0.0 {
        return Err(bad("an outline needs three or more points that enclose an area"));
    }
    if self_intersects(&pts) {
        return Err(bad("the sides of the outline cross each other"));
    }
    Ok(pts)
}

fn storey_of(p: &Value) -> Result<u8, ApiErr> {
    match p.get("storey") {
        None | Some(Value::Null) => Ok(1),
        Some(v) => v
            .as_u64()
            .filter(|n| (1..=MAX_STOREY as u64).contains(n))
            .map(|n| n as u8)
            .ok_or_else(|| bad(format!("\"storey\" is 1..{MAX_STOREY}"))),
    }
}

fn add_entity(doc: &mut CadDocument, mut e: EntityType, layer_name: &str, aci: i16) -> Result<String, ApiErr> {
    ensure_layer(doc, layer_name, aci)?;
    e.as_entity_mut().set_layer(layer_name.to_string());
    let h = doc.add_entity(e).map_err(|m| err("edit_failed", format!("cannot add to {layer_name}: {m}")))?;
    Ok(format!("{:X}", h.value()))
}

/// The name of a room in the middle of its outline, with its kind for Sikkatu.
pub(crate) fn add_label(doc: &mut CadDocument, pts: &[P], storey: u8, kind: &str, name: &str) -> Result<String, ApiErr> {
    let mm = mm_per_unit(doc.header.insertion_units);
    let at = pole(pts, 10.0 / mm);
    let mut m = MText::with_value(mtext_escape(name), Vector3::new(at[0], at[1], 0.0));
    m.height = TEXT_MM / mm;
    m.rectangle_width = 0.0;
    m.attachment_point = AttachmentPoint::MiddleCenter;
    ensure_app(doc)?;
    let mut rec = ExtendedDataRecord::new("SKT");
    rec.add_value(XDataValue::String(format!("kind:{kind}")));
    m.common.extended_data.upsert_record(rec);
    add_entity(doc, EntityType::MText(Box::new(m)), &layer(LABEL, storey), aci_of(LABEL))
}

pub(crate) fn aci_of(base: &str) -> i16 {
    LAYERS.iter().find(|l| l.0 == base).map(|l| l.1).unwrap_or(7)
}

fn closed_polyline(pts: &[P]) -> EntityType {
    let mut pl = LwPolyline::new();
    pl.vertices = pts.iter().map(|p| LwVertex::from_coords(p[0], p[1])).collect();
    pl.is_closed = true;
    EntityType::LwPolyline(pl)
}

fn line(a: P, b: P) -> EntityType {
    EntityType::Line(Line::from_coords(a[0], a[1], 0.0, b[0], b[1], 0.0))
}

/// `edit` action `sketch_add`: one part of the sketch, one step of the history. `item`:
/// - `plot` `{pts}`: the plot (a plot that was there is replaced: a sketch has one);
/// - `room` `{storey?, pts, kind, name}`: the outline and its name in the middle of it, with XDATA `kind:<kind>`;
/// - `door`, `window` `{storey?, at, width, reach?}`: a line along the side of a room of the storey nearest to `at`
///   (within `reach`, by default a metre), its middle at the foot of `at` on that side, `width` long;
/// - `stair` `{storey?, pts}`: a stair from this storey to the next;
/// - `entry` `{at}`: the entrance (a point);
/// - `north` `{from, to}`: towards north (a north that was there is replaced).
///
/// Returns the handles made and gone and what to report.
pub fn op_add(doc: &mut CadDocument, p: &Value) -> Result<(Vec<String>, Vec<String>, Map<String, Value>), ApiErr> {
    let item = p.get("item").and_then(|x| x.as_str()).ok_or_else(|| bad("params need \"item\": plot, room, door, window, stair, entry or north"))?;
    let storey = storey_of(p)?;
    let mm = mm_per_unit(doc.header.insertion_units);
    let mut made: Vec<String> = Vec::new();
    let mut gone: Vec<String> = Vec::new();
    let mut info = Map::new();
    info.insert("item".into(), json!(item));
    match item {
        "plot" => {
            let pts = outline_points(p)?;
            let old: Vec<acadrust::types::Handle> = doc
                .entities()
                .filter(|e| matches!(split_layer(&e.common().layer), Some((PLOT, _))) && matches!(e, EntityType::LwPolyline(_)))
                .map(|e| e.common().handle)
                .collect();
            for h in old {
                if doc.remove_entity(h).is_some() {
                    gone.push(format!("{:X}", h.value()));
                }
            }
            made.push(add_entity(doc, closed_polyline(&pts), PLOT, aci_of(PLOT))?);
            info.insert("area_m2".into(), json!(round2(area(&pts) * mm * mm / 1e6)));
        }
        "room" => {
            let pts = outline_points(p)?;
            let kind = p.get("kind").and_then(|x| x.as_str()).unwrap_or("other").to_ascii_lowercase();
            if !KINDS.contains(&kind.as_str()) {
                return Err(bad(format!("\"kind\" is one of {}", KINDS.join(", "))));
            }
            let name = p.get("name").and_then(|x| x.as_str()).map(sanitize).filter(|s| !s.is_empty()).unwrap_or_else(|| kind.clone());
            made.push(add_entity(doc, closed_polyline(&pts), &layer(ROOM, storey), aci_of(ROOM))?);
            made.push(add_label(doc, &pts, storey, &kind, &name)?);
            info.insert("label".into(), json!(made[1]));
            info.insert("kind".into(), json!(kind));
            info.insert("name".into(), json!(name));
            info.insert("area_m2".into(), json!(round2(area(&pts) * mm * mm / 1e6)));
        }
        "door" | "window" => {
            let at = need_point(p, "at")?;
            let width = p.get("width").and_then(finite).filter(|w| *w > 0.0).ok_or_else(|| bad("params need \"width\" greater than zero"))?;
            let reach = p.get("reach").and_then(finite).filter(|r| *r > 0.0).unwrap_or(1000.0 / mm);
            let mut best: Option<(f64, P, P, f64)> = None; // distance, side start, side end, parameter
            for e in doc.entities() {
                if split_layer(&e.common().layer) != Some((ROOM, storey)) {
                    continue;
                }
                let EntityType::LwPolyline(pl) = e else { continue };
                let (pts, _) = outline(pl, mm);
                let n = pts.len();
                for i in 0..n {
                    let (a, b) = (pts[i], pts[(i + 1) % n]);
                    let (d, t) = to_segment(at, a, b);
                    if best.as_ref().is_none_or(|x| d < x.0) {
                        best = Some((d, a, b, t));
                    }
                }
            }
            let (d, a, b, t) = best.ok_or_else(|| err("not_found", format!("storey {storey} has no room to put a door or a window on")))?;
            if d > reach {
                return Err(err("not_found", format!("no side of a room of storey {storey} within {reach} of the point")));
            }
            let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            if width > len + 1e-9 {
                return Err(bad(format!("the side is {len:.0} long, the opening {width:.0} wide")));
            }
            // the middle at the foot of the point, moved along the side so the whole opening is on it
            let half = width / 2.0 / len;
            let mid = t.clamp(half, 1.0 - half);
            let (u0, u1) = (mid - half, mid + half);
            let q = |u: f64| [a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u];
            let base = if item == "door" { DOOR } else { WINDOW };
            made.push(add_entity(doc, line(q(u0), q(u1)), &layer(base, storey), aci_of(base))?);
            info.insert("at".into(), json!(q(mid)));
            info.insert("width".into(), json!(width));
        }
        "stair" => {
            let pts = outline_points(p)?;
            made.push(add_entity(doc, closed_polyline(&pts), &layer(STAIR, storey), aci_of(STAIR))?);
        }
        "entry" => {
            let at = need_point(p, "at")?;
            made.push(add_entity(doc, EntityType::Point(Point::from_coords(at[0], at[1], 0.0)), ENTRY, aci_of(ENTRY))?);
        }
        "north" => {
            let (a, b) = (need_point(p, "from")?, need_point(p, "to")?);
            if a == b {
                return Err(bad("\"from\" and \"to\" must differ"));
            }
            let old: Vec<acadrust::types::Handle> = doc
                .entities()
                .filter(|e| matches!(split_layer(&e.common().layer), Some((NORTH, _))))
                .map(|e| e.common().handle)
                .collect();
            for h in old {
                if doc.remove_entity(h).is_some() {
                    gone.push(format!("{:X}", h.value()));
                }
            }
            made.push(add_entity(doc, line(a, b), NORTH, aci_of(NORTH))?);
        }
        other => return Err(bad(format!("unknown item {other}: plot, room, door, window, stair, entry or north"))),
    }
    info.insert("storey".into(), json!(storey));
    Ok((made, gone, info))
}

/// A name as it may stand in a label: no control characters, no braces or angle brackets, single spaces, at most 60
/// characters (Sikkatu cleans a label the same way).
pub(crate) fn sanitize(s: &str) -> String {
    let kept: String = s.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | '{' | '}' | '\\') { ' ' } else { c }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect()
}

/// A name as the value of an MTEXT: nothing to escape after [`sanitize`] but the caret.
pub(crate) fn mtext_escape(s: &str) -> String {
    s.replace('^', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_carry_their_storey() {
        assert_eq!(layer(ROOM, 1), "SKT_ROOM");
        assert_eq!(layer(ROOM, 2), "SKT_ROOM-2");
        assert_eq!(layer(PLOT, 2), "SKT_PLOT", "the plot belongs to the site");
        assert_eq!(split_layer("skt_room-3"), Some((ROOM, 3)));
        assert_eq!(split_layer("SKT_LABEL"), Some((LABEL, 1)));
        assert_eq!(split_layer("SKT_PLOT-2"), None);
        assert_eq!(split_layer("WALL"), None);
    }

    #[test]
    fn names_say_their_kind_in_every_language_of_the_app() {
        for (name, kind) in [("Гостиная", "living"), ("Recámara 2", "bedroom"), ("Medio baño", "toilet"), ("Kitchen", "kitchen"), ("卧室", "bedroom"), ("Cochera", "carport"), ("ห้องนอนใหญ่", "bedroom"), ("ห้องน้ำในห้องนอน", "bathroom"), ("โถงบันได", "stair"), ("โถงทางเดิน", "corridor"), ("โรงจอดรถ", "carport")] {
            assert_eq!(kind_of_name(name), Some(kind), "{name}");
        }
        assert_eq!(kind_of_name("Зимний сад"), None);
    }

    #[test]
    fn the_name_of_an_l_shaped_room_is_inside_it() {
        let l = vec![[0.0, 0.0], [6000.0, 0.0], [6000.0, 2000.0], [2000.0, 2000.0], [2000.0, 6000.0], [0.0, 6000.0]];
        let p = pole(&l, 10.0);
        assert!(inside(p, &l), "{p:?}");
        // the middle of the box (3000, 3000) is outside the L
        assert!(!inside([3000.0, 3000.0], &l));
    }

    #[test]
    fn crossing_sides_are_found() {
        assert!(self_intersects(&[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]]));
        assert!(!self_intersects(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]));
    }

    fn polyline(pts: &[(f64, f64, f64)], closed: bool) -> LwPolyline {
        let mut pl = LwPolyline::new();
        for &(x, y, b) in pts {
            let mut v = LwVertex::from_coords(x, y);
            v.bulge = b;
            pl.vertices.push(v);
        }
        pl.is_closed = closed;
        pl
    }

    /// PR 3.13 of Sikkatu: a last point on the first one, or not farther than 50 mm from it, closes the outline and goes;
    /// a wider gap stays an open outline.
    #[test]
    fn a_click_on_or_near_the_first_point_closes_an_outline() {
        let square = |last: (f64, f64), closed: bool| {
            let mut v = vec![(0.0, 0.0, 0.0), (4000.0, 0.0, 0.0), (4000.0, 4000.0, 0.0), (0.0, 4000.0, 0.0)];
            v.push((last.0, last.1, 0.0));
            outline(&polyline(&v, closed), 1.0)
        };
        for (last, closed) in [((0.0, 0.0), false), ((30.0, 20.0), true), ((0.0, 40.0), false), ((0.0, 50.0), false)] {
            let (pts, gap) = square(last, closed);
            assert_eq!((pts.len(), gap), (4, 0.0), "{last:?}");
        }
        let (pts, gap) = square((0.0, 200.0), false);
        assert_eq!((pts.len(), gap), (5, 200.0));
        // in metres the 50 mm are 0.05
        let (pts, gap) = outline(&polyline(&[(0.0, 0.0, 0.0), (4.0, 0.0, 0.0), (4.0, 4.0, 0.0), (0.0, 4.0, 0.0), (0.03, 0.0, 0.0)], false), 1000.0);
        assert_eq!((pts.len(), gap), (4, 0.0));
        // a triangle keeps its three points whatever the gap
        let (pts, _) = outline(&polyline(&[(0.0, 0.0, 0.0), (4000.0, 0.0, 0.0), (0.0, 20.0, 0.0)], false), 1.0);
        assert_eq!(pts.len(), 3);
    }

    /// PR 3.13 of Sikkatu: a room of 4 x 4 m with a half circle of 2 m over its top side holds 16 m² and half of a
    /// circle; every piece of the arc keeps within 20 mm of it.
    #[test]
    fn an_arc_is_read_along_the_arc() {
        let pl = polyline(&[(2000.0, 2000.0, 0.0), (6000.0, 2000.0, 0.0), (6000.0, 6000.0, 1.0), (2000.0, 6000.0, 0.0)], true);
        let (pts, gap) = outline(&pl, 1.0);
        let want = (16.0 + std::f64::consts::PI * 2.0) * 1e6;
        assert!((area(&pts) - want).abs() / want < 0.01, "{} {want}", area(&pts));
        let top = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
        assert!((7980.0..=8000.0).contains(&top), "{top}");
        assert_eq!(gap, 0.0);
        assert!(!self_intersects(&pts));
        // the arc of the last side of a closed polyline, from the last vertex to the first
        let back = polyline(&[(2000.0, 6000.0, 0.0), (2000.0, 2000.0, 0.0), (6000.0, 2000.0, 0.0), (6000.0, 6000.0, 1.0)], true);
        assert!((area(&outline(&back, 1.0).0) - want).abs() / want < 0.01);
        // a half circle of 2 m in 16 pieces (the sagitta of a piece is 9.6 mm, of a half of it 38 mm)
        let (arc, _) = outline(&polyline(&[(0.0, 0.0, 1.0), (4000.0, 0.0, 0.0)], false), 1.0);
        assert_eq!(arc.len(), 2 + 15);
        assert_eq!(arc.last(), Some(&[4000.0, 0.0]));
        // an open polyline has no side after its last vertex: its bulge is nothing
        assert_eq!(outline(&polyline(&[(0.0, 0.0, 0.0), (4000.0, 0.0, 1.0)], false), 1.0).0.len(), 2);
        // a bulge that is not a number is no arc
        assert_eq!(outline(&polyline(&[(0.0, 0.0, f64::NAN), (4000.0, 0.0, 0.0), (4000.0, 4000.0, 0.0)], true), 1.0).0.len(), 3);
    }

    /// PR 3.13 of Sikkatu: a TEXT keeps letters beyond its code page as `\U+XXXX`; an area under the name of a room is no
    /// part of the name.
    #[test]
    fn captions_decode_escapes_and_drop_their_area_line() {
        assert_eq!(caption_name(&label_plain("\\U+041A\\U+0443\\U+0445\\U+043D\\U+044F")), "Кухня");
        assert_eq!(caption_name(&label_plain("{\\fArial|b0|i0;\\U+041A\\U+0443\\U+0445\\U+043D\\U+044F}")), "Кухня");
        assert_eq!(kind_of_name(&caption_name(&label_plain("\\U+041A\\U+0443\\U+0445\\U+043D\\U+044F"))), Some("kitchen"));
        for (text, name) in [
            ("Спальня 1\\P14,2 м²", "Спальня 1"),
            ("Спальня\\P14.2m2", "Спальня"),
            ("Recámara\\P12,5 M2", "Recámara"),
            ("Bedroom\\P12.5 sq.m", "Bedroom"),
            ("Кладовая\\P4 кв.м.", "Кладовая"),
            ("Спальня\\P2", "Спальня 2"),
            ("12 m2", "12 m2"),
            ("Холл  \\P  второго этажа", "Холл второго этажа"),
        ] {
            assert_eq!(caption_name(&label_plain(text)), name, "{text}");
        }
        let long = "Комната ".repeat(20);
        assert_eq!(caption_name(&long).chars().count(), LABEL_MAX_CHARS);
    }

    /// The sketch of Sikkatu s07, drawn by hand: its kitchen has four points (the click 28 mm from the first went), the bay
    /// of its living room is read in pieces of the arc (the same eleven points as Sikkatu reads).
    #[test]
    fn the_kitchen_of_s07_has_four_points_and_its_living_room_eleven() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sikkatu-s07.dxf");
        let doc = acadrust::io::dxf::DxfReader::from_file(path).unwrap().read().unwrap();
        let r = read_doc(&doc);
        let n = |h: &str| r.rooms.iter().find(|c| c.h == h).map(|c| (c.pts.len(), c.gap)).unwrap();
        assert_eq!(n("33"), (4, 0.0), "the kitchen");
        assert_eq!(n("31"), (11, 0.0), "the living room with its bay");
    }
}
