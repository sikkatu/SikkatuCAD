// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! С25: the house sketch for Sikkatu. The main way of Sikkatu to a plan is the plan the person drew (decision 23 of
//! Sikkatu, PR 3.7, about 20 cm): closed outlines on agreed layers with a name inside each room. This module makes
//! such a drawing (`new_dxf {"template": "house_sketch"}`), adds its parts in one step each (`edit` action
//! `sketch_add`) and reads it back with the same checks as Sikkatu's `sketch.read` (`sketch`).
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
/// The grid the sketch tools put points on.
pub const GRID_MM: f64 = 100.0;

fn err(code: &str, msg: impl Into<String>) -> ApiErr {
    (code.to_string(), msg.into())
}

fn bad(msg: impl Into<String>) -> ApiErr {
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

fn ensure_layer(doc: &mut CadDocument, name: &str, aci: i16) -> Result<(), ApiErr> {
    if doc.layers.contains(name) {
        return Ok(());
    }
    let mut l = Layer::new(name);
    l.color = Color::from_index(aci);
    doc.layers.add(l).map_err(|m| err("edit_failed", format!("cannot create layer {name}: {m}")))
}

fn ensure_app(doc: &mut CadDocument) -> Result<(), ApiErr> {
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

type P = [f64; 2];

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

fn inside(p: P, c: &[P]) -> bool {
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

fn outline(pl: &LwPolyline) -> (Vec<P>, f64) {
    let mut pts: Vec<P> = Vec::new();
    for v in &pl.vertices {
        let p = [v.location.x, v.location.y];
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    if pts.len() >= 2 && pts.first() == pts.last() {
        pts.pop();
    }
    let gap = if pl.is_closed || pts.len() < 2 {
        0.0
    } else {
        let (a, b) = (pts[0], pts[pts.len() - 1]);
        ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
    };
    (pts, gap)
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
    for (kind, words) in NAMES {
        if words.iter().any(|w| low == *w || low.starts_with(&format!("{w} "))) {
            return Some(kind);
        }
    }
    KINDS.iter().find(|k| low == **k).copied()
}

/// The names of the kinds as the app writes them (en, ru, zh, es-MX), lower case.
const NAMES: [(&str, &[&str]); 14] = [
    ("living", &["living room", "гостиная", "客厅", "sala", "estancia"]),
    ("kitchen", &["kitchen", "кухня", "厨房", "cocina"]),
    ("dining", &["dining room", "dining", "столовая", "餐厅", "comedor"]),
    ("bedroom", &["bedroom", "спальня", "卧室", "recámara", "recamara"]),
    ("bathroom", &["bathroom", "санузел", "ванная", "卫生间", "浴室", "baño completo", "baño"]),
    ("toilet", &["toilet", "туалет", "厕所", "medio baño"]),
    ("hall", &["hall", "холл", "прихожая", "门厅", "vestíbulo", "recibidor"]),
    ("corridor", &["corridor", "коридор", "走廊", "pasillo"]),
    ("stair", &["staircase", "stairs", "stair", "лестница", "лестничная клетка", "楼梯", "escalera"]),
    ("office", &["office", "study", "кабинет", "书房", "estudio", "oficina"]),
    ("storage", &["storage", "кладовая", "储藏室", "bodega", "despensa"]),
    ("utility", &["utility room", "подсобная", "杂物间", "cuarto de servicio", "cuarto de lavado"]),
    ("terrace", &["terrace", "терраса", "露台", "terraza"]),
    ("carport", &["carport", "навес", "车棚", "cochera"]),
];

#[derive(Clone, Debug)]
struct Outline {
    h: String,
    storey: u8,
    pts: Vec<P>,
    gap: f64,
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
struct Label {
    h: String,
    storey: u8,
    text: String,
    at: P,
    kind: Option<String>,
}

#[derive(Clone, Debug)]
struct Opening {
    h: String,
    storey: u8,
    door: bool,
    a: P,
    b: P,
}

#[derive(Default)]
struct Read {
    mm: f64,
    plots: Vec<Outline>,
    rooms: Vec<Outline>,
    stairs: Vec<Outline>,
    labels: Vec<Label>,
    openings: Vec<Opening>,
    entries: Vec<(String, P)>,
    norths: Vec<(String, P, P)>,
}

fn read_doc(doc: &CadDocument) -> Read {
    let mut r = Read { mm: mm_per_unit(doc.header.insertion_units), ..Read::default() };
    for e in doc.entities() {
        let Some((base, storey)) = split_layer(&e.common().layer) else { continue };
        let h = key_of(e);
        match (base, e) {
            (PLOT, EntityType::LwPolyline(pl)) => {
                let (pts, gap) = outline(pl);
                r.plots.push(Outline { h, storey: 1, pts, gap });
            }
            (ROOM, EntityType::LwPolyline(pl)) => {
                let (pts, gap) = outline(pl);
                r.rooms.push(Outline { h, storey, pts, gap });
            }
            (STAIR, EntityType::LwPolyline(pl)) => {
                let (pts, gap) = outline(pl);
                r.stairs.push(Outline { h, storey, pts, gap });
            }
            (LABEL, EntityType::Text(t)) => {
                let text = crate::scene_build::plain_text(&t.value);
                let kind = kind_of_xdata(e).or_else(|| kind_of_name(&text).map(str::to_string));
                r.labels.push(Label { h, storey, text, at: [t.insertion_point.x, t.insertion_point.y], kind });
            }
            (LABEL, EntityType::MText(t)) => {
                let text = crate::scene_build::plain_text(&t.value).replace('\n', " ");
                let kind = kind_of_xdata(e).or_else(|| kind_of_name(&text).map(str::to_string));
                r.labels.push(Label { h, storey, text, at: [t.insertion_point.x, t.insertion_point.y], kind });
            }
            (DOOR | WINDOW, EntityType::Line(l)) => {
                r.openings.push(Opening { h, storey, door: base == DOOR, a: [l.start.x, l.start.y], b: [l.end.x, l.end.y] });
            }
            (ENTRY, EntityType::Point(p)) => r.entries.push((h, [p.location.x, p.location.y])),
            (ENTRY, EntityType::Line(l)) => r.entries.push((h, [(l.start.x + l.end.x) / 2.0, (l.start.y + l.end.y) / 2.0])),
            (NORTH, EntityType::Line(l)) => r.norths.push((h, [l.start.x, l.start.y], [l.end.x, l.end.y])),
            _ => {}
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

/// `sketch`: what the sketch holds and what is wrong with it, by the checks of Sikkatu's `sketch.read` and those of
/// this agreement (`docs/API.md`). Areas are m² (the drawing's units by `$INSUNITS`).
pub fn op_read(doc: &CadDocument) -> Value {
    let r = read_doc(doc);
    let mm = r.mm;
    let m2 = mm * mm / 1e6;
    let k = mm; // units -> whole millimetres for the polygon operations
    let mut issues: Vec<Value> = Vec::new();
    // the size of the plot: in wrong units every measure is wrong, so this one is the only finding
    if let Some(plot) = r.plots.first() {
        if !plot.pts.is_empty() {
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for p in &plot.pts {
                for i in 0..2 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
            let side = (hi[0] - lo[0]).max(hi[1] - lo[1]) * mm;
            if !(PLOT_MIN_MM..=PLOT_MAX_MM).contains(&side) {
                issues.push(issue(
                    "sketch-units-suspect",
                    "error",
                    vec![plot.h.clone()],
                    None,
                    json!({"side_mm": side.round(), "insunits": doc.header.insertion_units}),
                ));
                return json!({"sketch": is_sketch(doc), "issues": issues, "ok": false, "rooms": [], "plot": Value::Null, "storeys": []});
            }
        }
    }
    if r.plots.len() > 1 {
        issues.push(issue("sketch-plot-many", "warning", r.plots.iter().map(|p| p.h.clone()).collect(), None, Value::Null));
    }
    for c in r.plots.iter().take(1).chain(r.rooms.iter()).chain(r.stairs.iter()) {
        if !c.closed(mm) {
            issues.push(issue("sketch-open-contour", "error", vec![c.h.clone()], Some(c.storey), json!({"gap_mm": (c.gap * mm).round()})));
        } else if self_intersects(&c.pts) {
            issues.push(issue("sketch-self-intersect", "error", vec![c.h.clone()], Some(c.storey), Value::Null));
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
                issues.push(issue("sketch-room-outside-plot", "warning", vec![room.h.clone()], Some(room.storey), json!({"outside_m2": round2(outside)})));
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
                issues.push(issue("sketch-room-overlap", "warning", vec![a.h.clone(), b.h.clone()], Some(a.storey), json!({"common_m2": round2(common)})));
            }
        }
    }
    // every room one label inside, of a kind Sikkatu knows
    let mut rooms_json: Vec<Value> = Vec::new();
    for room in &r.rooms {
        let inside_labels: Vec<&Label> = r.labels.iter().filter(|l| l.storey == room.storey && inside(l.at, &room.pts)).collect();
        if room.good(mm) {
            match inside_labels.as_slice() {
                [] => issues.push(issue("sketch-label-missing", "warning", vec![room.h.clone()], Some(room.storey), Value::Null)),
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
                    Value::Null,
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

fn need_point(p: &Value, key: &str) -> Result<P, ApiErr> {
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

fn aci_of(base: &str) -> i16 {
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
            let at = pole(&pts, 10.0 / mm);
            let mut m = MText::with_value(mtext_escape(&name), Vector3::new(at[0], at[1], 0.0));
            m.height = TEXT_MM / mm;
            m.rectangle_width = 0.0;
            m.attachment_point = AttachmentPoint::MiddleCenter;
            ensure_app(doc)?;
            let mut rec = ExtendedDataRecord::new("SKT");
            rec.add_value(XDataValue::String(format!("kind:{kind}")));
            m.common.extended_data.upsert_record(rec);
            made.push(add_entity(doc, EntityType::MText(m), &layer(LABEL, storey), aci_of(LABEL))?);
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
                let (pts, _) = outline(pl);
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
fn sanitize(s: &str) -> String {
    let kept: String = s.chars().map(|c| if c.is_control() || matches!(c, '<' | '>' | '{' | '}' | '\\') { ' ' } else { c }).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect()
}

/// A name as the value of an MTEXT: nothing to escape after [`sanitize`] but the caret.
fn mtext_escape(s: &str) -> String {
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
        for (name, kind) in [("Гостиная", "living"), ("Recámara 2", "bedroom"), ("Medio baño", "toilet"), ("Kitchen", "kitchen"), ("卧室", "bedroom"), ("Cochera", "carport")] {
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
}
