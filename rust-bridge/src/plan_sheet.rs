// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The plan of a storey as a sheet: a DXF drawing in millimetres with letters and signs of the size that they have on
//! paper at its scale. The numbers come from the model (`ifc_plan.rs`).
//!
//! * What is cut is thick and filled, what lies below is thin.
//! * Outside stand three rows of dimensions: openings and piers, axes, the whole. A row is on every side that has
//!   openings of its own; the axes and the whole stand below and at the left.
//! * Doors and windows have marks, one to a size, and a table of them; rooms have a name and an area.
//! * No word lies on another: a mark or a room takes the first free place of several.

use std::collections::BTreeMap;

use acadrust::document::CadDocument;
use acadrust::entities::{BoundaryEdge, BoundaryPath, EntityType, Hatch, PolylineEdge};
use acadrust::io::dxf::DxfWriter;
use acadrust::tables::{DimStyle, LineType, LineTypeElement, TextStyle};
use acadrust::types::{DxfVersion, Vector2};
use acadrust::xdata::{ExtendedDataRecord, XDataValue};
use serde_json::{json, Value};

pub(crate) type P2 = [f64; 2];
/// An outline and its holes.
pub(crate) type Shape = Vec<Vec<P2>>;
/// The GlobalId of the element that something on the sheet shows.
pub(crate) type Of = Option<String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum What {
    Wall,
    Column,
    Glass,
    Fill,
    Stair,
    Rail,
    Slab,
    Thing,
    Other,
}

/// How a door opens: its own axis along the wall and the way it opens to.
#[derive(Clone, Debug)]
pub(crate) struct Leaf {
    moves: &'static str,
    side: &'static str,
    along: P2,
    to: P2,
}

impl Leaf {
    pub fn of(kind: Option<(&'static str, &'static str)>, along: P2, to: P2) -> Leaf {
        let (moves, side) = kind.unwrap_or(("swing", "none"));
        Leaf { moves, side, along: unit(along), to: unit(to) }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Opening {
    pub door: bool,
    /// It has a door or a window in it.
    pub filled: bool,
    pub a: P2,
    pub b: P2,
    /// Square to the wall.
    pub across: P2,
    pub thick: f64,
    pub sill: f64,
    pub head: f64,
    pub leaf: Option<Leaf>,
    /// The cut goes through it.
    pub cut: bool,
    pub mark: String,
    /// The GlobalId of the door or the window, else of the opening.
    pub guid: Of,
}

#[derive(Clone, Debug)]
pub(crate) struct Room {
    pub name: String,
    pub number: String,
    pub area: f64,
    pub shape: Shape,
    pub guid: Of,
}

#[derive(Clone, Debug)]
pub(crate) struct Axis {
    pub tag: String,
    pub points: Vec<P2>,
}

#[derive(Clone, Debug)]
pub(crate) struct Wall {
    pub a: P2,
    pub b: P2,
    pub thick: f64,
    pub outer: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    pub name: String,
    /// The floor over the zero of the building, metres.
    pub level: f64,
    /// How far the model is turned on the sheet, degrees.
    pub turn: f64,
    pub north: P2,
    /// The outlines of what is cut, elements of one kind that touch in one.
    pub cut: Vec<(What, Shape)>,
    /// The same walls and columns one by one.
    pub bodies: Vec<(Shape, Of)>,
    pub seen: Vec<(What, Shape, Of)>,
    pub walls: Vec<Wall>,
    pub openings: Vec<Opening>,
    pub rooms: Vec<Room>,
    pub axes: Vec<Axis>,
}

// ------------------------------------------------------------------------------------------------------------- geometry

fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: P2) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: P2) -> P2 {
    let l = len(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { [1.0, 0.0] }
}

fn ring_area(c: &[P2]) -> f64 {
    (0..c.len()).map(|i| (c[i], c[(i + 1) % c.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs() / 2.0
}

/// The area of an outline without its holes, in square millimetres.
pub(crate) fn area(s: &Shape) -> f64 {
    s.first().map_or(0.0, |o| ring_area(o)) - s.iter().skip(1).map(|h| ring_area(h)).sum::<f64>()
}

fn inside(p: P2, s: &Shape) -> bool {
    crate::fill::point_in_region(p, s)
}

/// Left, bottom, right, top.
type Box4 = [f64; 4];
const NOTHING: Box4 = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

fn grow(b: &mut Box4, p: P2) {
    *b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
}

fn meet(a: &Box4, b: &Box4) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn crosses(b: &Box4, p: P2, q: P2) -> bool {
    let d = sub(q, p);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for k in 0..2 {
        if d[k].abs() < 1e-9 {
            if p[k] <= b[k] || p[k] >= b[k + 2] {
                return false;
            }
            continue;
        }
        let (u, v) = ((b[k] - p[k]) / d[k], (b[k + 2] - p[k]) / d[k]);
        (t0, t1) = (t0.max(u.min(v)), t1.min(u.max(v)));
    }
    t0 < t1
}

/// What stands on the sheet already, for the words that look for a place.
#[derive(Default)]
struct Taken {
    lines: Vec<(P2, P2)>,
    words: Vec<Box4>,
}

impl Taken {
    fn shape(&mut self, s: &Shape) {
        for c in s {
            self.lines.extend((0..c.len()).map(|i| (c[i], c[(i + 1) % c.len()])));
        }
    }

    /// How bad a place is: other words are worst, lines are bad.
    fn cost(&self, b: &Box4) -> f64 {
        let words = self.words.iter().filter(|w| meet(w, b)).count();
        let lines = self.lines.iter().filter(|(p, q)| crosses(b, *p, *q)).count();
        words as f64 * 1000.0 + lines as f64
    }

    /// The first free place of these, else the least bad one.
    fn best(&mut self, places: impl Iterator<Item = P2>, w: f64, h: f64, pad: f64) -> Option<P2> {
        let c = self.look(places, w, h, pad)?.1;
        self.words.push([c[0] - w / 2.0, c[1] - h / 2.0, c[0] + w / 2.0, c[1] + h / 2.0]);
        Some(c)
    }

    /// The same without taking the place: how bad it is, and where.
    fn look(&self, places: impl Iterator<Item = P2>, w: f64, h: f64, pad: f64) -> Option<(f64, P2)> {
        let mut best: Option<(f64, P2)> = None;
        for (i, c) in places.enumerate() {
            let b = [c[0] - w / 2.0 - pad, c[1] - h / 2.0 - pad, c[0] + w / 2.0 + pad, c[1] + h / 2.0 + pad];
            let cost = self.cost(&b) + i as f64 * 1e-3;
            if best.is_none_or(|x| cost < x.0) {
                best = Some((cost, c));
            }
            if cost < 1.0 {
                break;
            }
        }
        best
    }
}

// ---------------------------------------------------------------------------------------------------------------- words

fn words(lang: &str) -> &'static [(&'static str, &'static str)] {
    match lang.get(..2).unwrap_or("en").to_ascii_lowercase().as_str() {
        "ru" => &[
            ("plan", "План этажа"),
            ("level", "отм."),
            ("door", "Д-"),
            ("window", "ОК-"),
            ("opening", "П-"),
            ("openings", "Проёмы"),
            ("mark", "Марка"),
            ("size", "Ширина × высота, мм"),
            ("sill", "Низ от пола, мм"),
            ("qty", "Кол."),
            ("rooms", "Помещения"),
            ("no", "№"),
            ("name", "Наименование"),
            ("area", "Площадь, м²"),
            ("sum", "Всего"),
            ("m2", "м²"),
            ("n", "С"),
        ],
        "es" => &[
            ("plan", "Planta"),
            ("level", "N.P.T."),
            ("door", "P-"),
            ("window", "V-"),
            ("opening", "O-"),
            ("openings", "Vanos"),
            ("mark", "Marca"),
            ("size", "Ancho × alto, mm"),
            ("sill", "Antepecho, mm"),
            ("qty", "Cant."),
            ("rooms", "Espacios"),
            ("no", "No."),
            ("name", "Nombre"),
            ("area", "Área, m²"),
            ("sum", "Total"),
            ("m2", "m²"),
            ("n", "N"),
        ],
        "zh" => &[
            ("plan", "平面图"),
            ("level", "标高"),
            ("door", "M-"),
            ("window", "C-"),
            ("opening", "D-"),
            ("openings", "门窗表"),
            ("mark", "编号"),
            ("size", "宽 × 高 (mm)"),
            ("sill", "窗台高 (mm)"),
            ("qty", "数量"),
            ("rooms", "房间"),
            ("no", "序号"),
            ("name", "名称"),
            ("area", "面积 (m²)"),
            ("sum", "合计"),
            ("m2", "m²"),
            ("n", "北"),
        ],
        "th" => &[
            ("plan", "แปลนพื้น"),
            ("level", "ระดับ"),
            ("door", "ป-"),
            ("window", "น-"),
            ("opening", "ช-"),
            ("openings", "ช่องเปิด"),
            ("mark", "รหัส"),
            ("size", "กว้าง × สูง (มม.)"),
            ("sill", "ความสูงธรณี (มม.)"),
            ("qty", "จำนวน"),
            ("rooms", "ห้อง"),
            ("no", "ลำดับ"),
            ("name", "ชื่อ"),
            ("area", "พื้นที่ (ตร.ม.)"),
            ("sum", "รวม"),
            ("m2", "ตร.ม."),
            ("n", "น"),
        ],
        _ => &[
            ("plan", "Floor plan"),
            ("level", "level"),
            ("door", "D-"),
            ("window", "W-"),
            ("opening", "O-"),
            ("openings", "Openings"),
            ("mark", "Mark"),
            ("size", "Width × height, mm"),
            ("sill", "Sill, mm"),
            ("qty", "Qty"),
            ("rooms", "Rooms"),
            ("no", "No."),
            ("name", "Name"),
            ("area", "Area, m²"),
            ("sum", "Total"),
            ("m2", "m²"),
            ("n", "N"),
        ],
    }
}

fn word(lang: &str, key: &str) -> &'static str {
    words(lang).iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

/// A number with a decimal comma where the language has one.
fn decimal(x: f64, digits: usize, lang: &str) -> String {
    let s = format!("{x:.digits$}");
    let s = if s.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') { s.trim_start_matches('-').to_string() } else { s };
    if lang.starts_with("ru") { s.replace('.', ",") } else { s }
}

// ------------------------------------------------------------------------------------------------------------ the sheet

// The names of layers and styles are those of the sheets that SIKKATU draws: one house, one way to read its drawings.
const STYLE: &str = "SKT_DIM";
const LETTERS: &str = "SKT";
const DASHDOT: &str = "SKT_DASHDOT";
const WALL: &str = "WALL";
/// What is cut is filled, each wall and column by itself: its fill knows the element of the model.
const BODY: &str = "HATCH-CUT";
const COLUMN: &str = "COL";
const DOOR: &str = "DOOR";
const GLASS: &str = "WINDOW";
const STAIR: &str = "STAIR";
const FLOOR: &str = "FLOOR";
const THING: &str = "FURN";
const AXES: &str = "AXIS";
const DIMS: &str = "DIM";
const MARKS: &str = "TEXT";
const ROOMS: &str = "ROOM";
const TABLE: &str = "TABLE";
const TITLE: &str = "TITLE";

pub(crate) struct Sheet {
    doc: CadDocument,
    /// Millimetres of the building to one of the paper.
    k: f64,
    /// Where the plan is put.
    shift: P2,
    frame: Box4,
    /// What is drawn from here on shows this element of the model, or none.
    of: Of,
}

impl Sheet {
    /// An empty sheet with the layers and styles of all the others.
    pub(crate) fn blank(k: f64) -> Result<Sheet, String> {
        let mut doc = crate::draw_ops::new_document(&json!({"units": "mm"})).map_err(|e| e.1)?;
        styles(&mut doc, k);
        Ok(Sheet { doc, k, shift: [0.0, 0.0], frame: NOTHING, of: None })
    }

    pub(crate) fn layer(&mut self, name: &str, aci: i64, lineweight: i64) {
        let _ = crate::draw_ops::add_layer(&mut self.doc, &json!({"name": name, "aci": aci, "lineweight": lineweight}));
    }

    /// How wide and how high it is on the paper.
    pub(crate) fn size(&self) -> [f64; 2] {
        [((self.frame[2] - self.frame[0]) / self.k).ceil(), ((self.frame[3] - self.frame[1]) / self.k).ceil()]
    }

    /// The drawing as the text of a DXF.
    pub(crate) fn write(mut self) -> Result<String, String> {
        crate::dim_build::add_blocks(&mut self.doc);
        crate::assign_missing_handles(&mut self.doc);
        let bytes = DxfWriter::new(&self.doc).write_to_vec().map_err(|e| format!("dxf write: {e}"))?;
        String::from_utf8(bytes).map_err(|e| format!("dxf is not UTF-8: {e}"))
    }

    fn at(&mut self, p: P2) -> P2 {
        let q = add(p, self.shift);
        grow(&mut self.frame, q);
        q
    }

    fn add(&mut self, ty: &str, layer: &str, geom: Value) -> Option<acadrust::types::Handle> {
        let (h, _) = crate::draw_ops::add(&mut self.doc, &json!({"type": ty, "layer": layer, "geom": geom})).ok()?;
        let h = crate::draw_ops::parse_handle(&h).ok()?;
        let of = self.of.clone();
        if let Some(e) = self.doc.get_entity_mut(h) {
            if let EntityType::Text(t) = e {
                t.style = LETTERS.into();
            }
            link(e, &of);
        }
        Some(h)
    }

    pub(crate) fn line(&mut self, layer: &str, a: P2, b: P2) {
        if len(sub(a, b)) > 1e-6 {
            let (a, b) = (self.at(a), self.at(b));
            self.add("LINE", layer, json!({"start": a, "end": b}));
        }
    }

    fn dashed(&mut self, layer: &str, a: P2, b: P2) {
        // short strokes of its own: the scale of linetypes differs from program to program
        let (l, d) = (len(sub(b, a)), unit(sub(b, a)));
        let (on, off) = (2.0 * self.k, 1.0 * self.k);
        let mut t = 0.0;
        while t < l {
            self.line(layer, add(a, mul(d, t)), add(a, mul(d, (t + on).min(l))));
            t += on + off;
        }
    }

    pub(crate) fn outline(&mut self, layer: &str, c: &[P2]) {
        let pts: Vec<P2> = c.iter().map(|p| self.at(*p)).collect();
        if pts.len() > 2 {
            self.add("LWPOLYLINE", layer, json!({"pts": pts, "closed": true}));
        }
    }

    fn shape(&mut self, layer: &str, s: &Shape) {
        for c in s {
            self.outline(layer, c);
        }
    }

    fn filled(&mut self, layer: &str, s: &Shape) {
        let mut h = Hatch::solid();
        for (i, c) in s.iter().enumerate() {
            let v: Vec<Vector2> = c.iter().map(|p| self.at(*p)).map(|p| Vector2::new(p[0], p[1])).collect();
            let mut b = BoundaryPath::new();
            b.flags.set_polyline(true);
            b.flags.set_external(i == 0);
            b.edges.push(BoundaryEdge::Polyline(PolylineEdge::new(v, true)));
            h.paths.push(b);
        }
        h.common.layer = layer.into();
        let mut e = EntityType::Hatch(Box::new(h));
        link(&mut e, &self.of);
        let _ = self.doc.add_entity(e);
    }

    fn arc(&mut self, layer: &str, c: P2, r: f64, a0: f64, a1: f64) {
        let c = self.at(c);
        self.add("ARC", layer, json!({"center": c, "radius": r, "a0": a0, "a1": a1}));
    }

    fn circle(&mut self, layer: &str, c: P2, r: f64) {
        self.at(add(c, [r, r]));
        self.at(sub(c, [r, r]));
        let c = add(c, self.shift);
        // the ring of an axis is a full line, whatever its layer has
        if let Some(h) = self.add("CIRCLE", layer, json!({"center": c, "radius": r})) {
            if let Some(e) = self.doc.get_entity_mut(h) {
                e.common_mut().linetype = "Continuous".into();
            }
        }
    }

    /// A row of letters `cap` high (on the building); `mid`: its middle is at the point, else its left end.
    pub(crate) fn text(&mut self, layer: &str, p: P2, cap: f64, s: &str, mid: bool) {
        if s.is_empty() {
            return;
        }
        let w = crate::font::text_width(s, cap);
        let p = if mid { [p[0] - w / 2.0, p[1] - cap / 2.0] } else { p };
        self.at(add(p, [w, cap]));
        let at = self.at(p);
        self.add("TEXT", layer, json!({"at": at, "height": cap, "text": s}));
    }

    /// A dimension along x (`level`) or y between two places, its line at `line`. `lift`: its number is moved up by so many
    /// rows, because the next one is too near.
    fn dim(&mut self, level: bool, a: f64, b: f64, from: f64, line: f64, lift: usize) {
        let p = |t: f64| if level { [t, from] } else { [from, t] };
        let (pa, pb) = (self.at(p(a)), self.at(p(b)));
        self.at(if level { [a, line] } else { [line, a] });
        let kind = if level { "horizontal" } else { "vertical" };
        let Some(h) = self.add("DIMENSION", DIMS, json!({"kind": kind, "p1": pa, "p2": pb, "offset": line - from})) else { return };
        let (k, shift) = (self.k, self.shift);
        if let Some(EntityType::Dimension(d)) = self.doc.get_entity_mut(h) {
            let base = d.base_mut();
            base.style_name = STYLE.into();
            if lift > 0 {
                // over the line for the level ones, left of it for the upright ones
                let up = (2.2 + 3.2 * lift as f64) * k;
                let mid = (a + b) / 2.0;
                let q = if level { [mid, line + up] } else { [line - up, mid] };
                base.text_middle_point = acadrust::types::Vector3::new(q[0] + shift[0], q[1] + shift[1], 0.0);
                base.text_user_positioned = true;
            }
        }
    }
}

/// XDATA `SKT`, `guid:<GlobalId>`: which element of the model an object of the sheet shows.
fn link(e: &mut EntityType, of: &Of) {
    if let Some(g) = of {
        let mut rec = ExtendedDataRecord::new("SKT");
        rec.add_value(XDataValue::String(format!("guid:{g}")));
        e.common_mut().extended_data.upsert_record(rec);
    }
}

fn styles(doc: &mut CadDocument, k: f64) {
    doc.version = DxfVersion::AC1027;
    let _ = crate::sketch::ensure_app(doc);
    let mut letters = TextStyle::new(LETTERS);
    letters.handle = doc.allocate_handle();
    letters.font_file = "tahoma.ttf".into();
    letters.true_type_font = "Tahoma".into();
    let current = letters.handle;
    let _ = doc.text_styles.add(letters);
    doc.header.current_text_style_handle = current;
    // the line of an axis: long, gap, dot, gap, in the millimetres of the model at the scale of the sheet
    let mut lt = LineType::new(DASHDOT);
    lt.handle = doc.allocate_handle();
    lt.description = "Axis __ . __ . __".into();
    for n in [12.0, -3.0, 0.0, -3.0] {
        lt.add_element(if n < 0.0 { LineTypeElement::space(n * k) } else { LineTypeElement::dash(n * k) });
    }
    lt.pattern_length = 18.0 * k;
    let _ = doc.line_types.add(lt);
    let mut ds = DimStyle::new(STYLE);
    ds.handle = doc.allocate_handle();
    ds.dimtxsty_handle = current;
    ds.dimtxsty = LETTERS.into();
    ds.dimtxt = 2.5;
    ds.dimasz = 2.5;
    // strokes and no arrows, as drawings of buildings have them
    ds.dimtsz = 1.2;
    ds.dimexo = 1.25;
    ds.dimexe = 1.25;
    ds.dimgap = 0.625;
    ds.dimscale = k;
    ds.dimdec = 0;
    ds.dimzin = 8;
    // a ladder of numbers to the nearest millimetre
    ds.dimrnd = 1.0;
    let _ = doc.dim_styles.add(ds);
    let of = [(WALL, 7, 50), (BODY, 8, 13), (COLUMN, 7, 50), (DOOR, 3, 25), (GLASS, 4, 18), (STAIR, 8, 18), (FLOOR, 8, 18), (THING, 9, 13), (AXES, 1, 13), (DIMS, 8, 13), (MARKS, 7, 18), (ROOMS, 7, 18), (TABLE, 7, 18), (TITLE, 7, 18)];
    for (name, aci, lw) in of {
        let _ = crate::draw_ops::add_layer(doc, &json!({"name": name, "aci": aci, "lineweight": lw}));
    }
    if let Some(l) = doc.layers.get_mut(AXES) {
        l.line_type = DASHDOT.into();
    }
}

/// The places along one side: values with those that are nearer than `near` to the one before left out; the ends stay.
fn ladder(mut v: Vec<f64>, near: f64) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    let Some(last) = v.last().copied() else { return v };
    let mut out: Vec<f64> = Vec::new();
    for x in v {
        if out.last().is_none_or(|l| x - l >= near) {
            out.push(x);
        }
    }
    if let Some(l) = out.last_mut() {
        if last - *l < near && last != *l {
            *l = last;
        }
    }
    out
}

/// The openings that a side of the building shows, and the ends of its walls: a wall behind another one does not count.
/// `level`: the side lies along x; `least`: it is the lower (left) one.
fn side(plan: &Plan, level: bool, least: bool) -> Vec<f64> {
    let (u, v) = if level { (0, 1) } else { (1, 0) };
    let along = |w: &&Wall| {
        let d = unit(sub(w.b, w.a));
        w.outer && d[v].abs() < 0.03
    };
    let walls: Vec<&Wall> = plan.walls.iter().filter(along).collect();
    let mut out = Vec::new();
    for o in plan.openings.iter().filter(|o| o.across[u].abs() < 0.03) {
        let mid = mul(add(o.a, o.b), 0.5);
        let mine = walls.iter().any(|w| (w.a[v] - mid[v]).abs() < w.thick.max(100.0) && mid[u] > w.a[u].min(w.b[u]) - 1.0 && mid[u] < w.a[u].max(w.b[u]) + 1.0);
        let hidden = walls.iter().any(|w| {
            let far = if least { mid[v] - w.a[v] } else { w.a[v] - mid[v] };
            far > w.thick.max(100.0) && mid[u] > w.a[u].min(w.b[u]) && mid[u] < w.a[u].max(w.b[u])
        });
        if mine && !hidden {
            out.extend([o.a[u], o.b[u]]);
        }
    }
    out
}

/// Marks: one to a size, doors first, from the narrow to the wide.
fn mark(plans: &mut [Plan], lang: &str) -> Vec<Value> {
    // what it is, width, height, sill
    let key = |o: &Opening| {
        let r = |x: f64| (x / 5.0).round() as i64 * 5;
        let kind = if !o.filled { 2 } else { i32::from(!o.door) };
        (kind, r(len(sub(o.b, o.a))), r(o.head - o.sill), if o.door { 0 } else { r(o.sill) })
    };
    let mut count: BTreeMap<_, usize> = BTreeMap::new();
    for o in plans.iter().flat_map(|p| &p.openings) {
        *count.entry(key(o)).or_insert(0) += 1;
    }
    let mut number = [0; 3];
    let mut name = BTreeMap::new();
    let mut out = Vec::new();
    for (k, n) in &count {
        let i = k.0 as usize;
        number[i] += 1;
        let m = format!("{}{}", word(lang, ["door", "window", "opening"][i]), number[i]);
        let kind = ["door", "window", "opening"][i];
        out.push(json!({"mark": m, "kind": kind, "width": k.1, "height": k.2, "sill": k.3, "count": n}));
        name.insert(*k, m);
    }
    for o in plans.iter_mut().flat_map(|p| &mut p.openings) {
        o.mark = name[&key(o)].clone();
    }
    out
}

fn door(s: &mut Sheet, o: &Opening, taken: &mut Taken) {
    let mut round = Vec::new();
    let mut drawn = Vec::new();
    let mut put = |s: &mut Sheet, a: P2, b: P2| {
        s.line(DOOR, a, b);
        drawn.push((a, b));
    };
    let Some(leaf) = &o.leaf else {
        return;
    };
    // the jambs in the direction of the door, on the side that it opens to
    let (mut p, mut q) = (o.a, o.b);
    if dot(sub(q, p), leaf.along) < 0.0 {
        std::mem::swap(&mut p, &mut q);
    }
    let across = if dot(o.across, leaf.to) < 0.0 { mul(o.across, -1.0) } else { o.across };
    let (p, q) = (add(p, mul(across, o.thick / 2.0)), add(q, mul(across, o.thick / 2.0)));
    let wide = len(sub(q, p));
    match leaf.moves {
        "sliding" => {
            // beside the wall, where it goes to
            let off = mul(across, 30.0);
            let back = mul(unit(sub(q, p)), wide);
            let half = mul(back, 0.5);
            let mut panel = |a: P2, b: P2| {
                let (a0, b0) = (add(a, off), add(b, off));
                let (a1, b1) = (add(a0, off), add(b0, off));
                for (x, y) in [(a0, b0), (b0, b1), (b1, a1), (a1, a0)] {
                    put(s, x, y);
                }
            };
            match leaf.side {
                "left" => panel(sub(p, back), p),
                "right" => panel(q, add(q, back)),
                _ => {
                    panel(sub(p, half), p);
                    panel(q, add(q, half));
                }
            }
        }
        "folding" => {
            let n = if leaf.side == "both" { 4 } else { 2 };
            let step = mul(sub(q, p), 1.0 / (2.0 * n as f64));
            let mut at = p;
            for i in 0..2 * n {
                let next = add(at, step);
                let (a, b) = if i % 2 == 0 { (at, add(next, mul(across, len(step)))) } else { (add(at, mul(across, len(step))), next) };
                put(s, a, b);
                at = next;
            }
        }
        "swing" | "pendulum" => {
            let leaves: Vec<(P2, P2)> = match leaf.side {
                "both" => {
                    let mid = mul(add(p, q), 0.5);
                    vec![(p, mid), (q, mid)]
                }
                "right" => vec![(q, p)],
                // nothing says where it hangs: the line of the leaf without the way of it
                "none" => Vec::new(),
                _ => vec![(p, q)],
            };
            for (hinge, shut) in leaves {
                let r = len(sub(shut, hinge));
                let mut ways = vec![across];
                if leaf.moves == "pendulum" {
                    ways.push(mul(across, -1.0));
                }
                for w in ways {
                    let open = add(hinge, mul(w, r));
                    put(s, hinge, open);
                    let angle = |d: P2| d[1].atan2(d[0]).to_degrees();
                    let (a, b) = (angle(sub(shut, hinge)), angle(w));
                    let sweep = (b - a).rem_euclid(360.0);
                    let (a0, a1) = if sweep <= 180.0 { (a, b) } else { (b, a) };
                    s.arc(DOOR, hinge, r, a0.rem_euclid(360.0), a1.rem_euclid(360.0));
                    round.push((shut, open));
                }
            }
        }
        _ => {}
    }
    taken.lines.extend(drawn);
    taken.lines.extend(round);
}

fn window(s: &mut Sheet, o: &Opening) {
    let h = mul(o.across, o.thick / 2.0);
    let sides = [(add(o.a, h), add(o.b, h)), (sub(o.a, h), sub(o.b, h))];
    if !o.cut {
        // it is over the cut: seen in the air
        for (a, b) in sides {
            s.dashed(GLASS, a, b);
        }
        return;
    }
    for (a, b) in sides {
        s.line(GLASS, a, b);
    }
    if o.filled && !o.door {
        let g = mul(o.across, (o.thick * 0.12).clamp(15.0, 40.0));
        s.line(GLASS, add(o.a, g), add(o.b, g));
        s.line(GLASS, sub(o.a, g), sub(o.b, g));
    }
}

/// A table that goes on in a new column where it gets longer than `most` rows; its lower right corner.
fn columns(s: &mut Sheet, at: P2, title: &str, rows: &[Vec<String>], most: usize) -> P2 {
    let Some((head, body)) = rows.split_first() else { return at };
    let mut out = [at[0], at[1]];
    for (i, part) in body.chunks(most.max(8)).enumerate() {
        let one: Vec<Vec<String>> = std::iter::once(head.clone()).chain(part.iter().cloned()).collect();
        let x = if i == 0 { at[0] } else { out[0] + 5.0 * s.k };
        let end = table(s, [x, at[1]], if i == 0 { title } else { "" }, &one);
        out = [end[0], out[1].min(end[1])];
    }
    out
}

/// A table with its upper left corner at `at`; the widths follow the words. Its lower right corner.
fn table(s: &mut Sheet, at: P2, title: &str, rows: &[Vec<String>]) -> P2 {
    let k = s.k;
    let (cap, high, pad) = (2.5 * k, 7.0 * k, 1.5 * k);
    s.text(TABLE, [at[0], at[1] + 2.5 * k], 3.5 * k, title, false);
    let n = rows.first().map_or(0, Vec::len);
    let wide: Vec<f64> = (0..n).map(|c| rows.iter().map(|r| crate::font::text_width(&r[c], cap)).fold(8.0 * k, f64::max) + 2.0 * pad).collect();
    let total: f64 = wide.iter().sum();
    let foot = at[1] - high * rows.len() as f64;
    for i in 0..=rows.len() {
        let y = at[1] - high * i as f64;
        s.line(TABLE, [at[0], y], [at[0] + total, y]);
    }
    let mut x = at[0];
    for c in 0..=n {
        s.line(TABLE, [x, at[1]], [x, foot]);
        for (i, r) in rows.iter().enumerate().filter(|_| c < n) {
            s.text(TABLE, [x + pad, at[1] - high * (i as f64 + 1.0) + (high - cap) / 2.0], cap, &r[c], false);
        }
        x += wide.get(c).copied().unwrap_or(0.0);
    }
    [at[0] + total, foot]
}

fn layer_of(w: What) -> &'static str {
    match w {
        What::Wall | What::Other => WALL,
        What::Column => COLUMN,
        What::Glass | What::Fill => GLASS,
        What::Stair | What::Rail => STAIR,
        What::Slab => FLOOR,
        What::Thing => THING,
    }
}

/// One plan with everything around it, its lower left corner of the building at `at`.
fn draw(s: &mut Sheet, plan: &Plan, lang: &str, title: &str) -> Value {
    let k = s.k;
    let mut taken = Taken::default();
    // the frame of what is cut: the dimensions stand off it
    let mut b = NOTHING;
    for (_, shape) in &plan.cut {
        shape.iter().flatten().for_each(|p| grow(&mut b, *p));
    }
    for w in &plan.walls {
        let n = mul(unit([w.a[1] - w.b[1], w.b[0] - w.a[0]]), w.thick / 2.0);
        for p in [w.a, w.b] {
            grow(&mut b, add(p, n));
            grow(&mut b, sub(p, n));
        }
    }
    let mut all = b;
    for (_, shape, _) in &plan.seen {
        shape.iter().flatten().for_each(|p| grow(&mut all, *p));
    }
    // a door that opens to the outside swings through the first row otherwise
    for (o, l) in plan.openings.iter().filter_map(|o| o.leaf.as_ref().map(|l| (o, l))).filter(|(_, l)| l.moves == "swing" && l.side != "none") {
        let far = mul(l.to, len(sub(o.b, o.a)) + o.thick / 2.0);
        grow(&mut all, add(o.a, far));
        grow(&mut all, add(o.b, far));
    }

    for (what, shape, of) in &plan.seen {
        s.of.clone_from(of);
        s.shape(layer_of(*what), shape);
        taken.shape(shape);
    }
    for (shape, of) in &plan.bodies {
        s.of.clone_from(of);
        s.filled(BODY, shape);
    }
    s.of = None;
    let in_opening = |shape: &Shape| {
        let mut f = NOTHING;
        shape.iter().flatten().for_each(|p| grow(&mut f, *p));
        let c = [(f[0] + f[2]) / 2.0, (f[1] + f[3]) / 2.0];
        plan.openings.iter().any(|o| {
            let d = unit(sub(o.b, o.a));
            let t = dot(sub(c, o.a), d);
            t > -100.0 && t < len(sub(o.b, o.a)) + 100.0 && dot(sub(c, o.a), o.across).abs() < o.thick / 2.0 + 150.0
        })
    };
    for (what, shape) in &plan.cut {
        // a door and a window are drawn by their signs, not by their profiles
        if *what == What::Fill && in_opening(shape) {
            continue;
        }
        s.shape(layer_of(*what), shape);
        taken.shape(shape);
    }
    for o in &plan.openings {
        s.of.clone_from(&o.guid);
        if o.door {
            door(s, o, &mut taken);
            if !o.filled || !o.cut {
                window(s, o);
            }
        } else {
            window(s, o);
        }
    }
    s.of = None;

    // ---- the axes
    let upright = |a: &Axis| a.points.len() == 2 && (a.points[0][0] - a.points[1][0]).abs() < 0.02 * (a.points[0][1] - a.points[1][1]).abs();
    let level = |a: &Axis| a.points.len() == 2 && (a.points[0][1] - a.points[1][1]).abs() < 0.02 * (a.points[0][0] - a.points[1][0]).abs();
    let (first, step, ring) = (12.0 * k, 8.0 * k, 4.0 * k);
    let mut place: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    let rows = [side(plan, true, true), side(plan, false, true), side(plan, true, false), side(plan, false, false)];
    // how many rows of dimensions a side has: below, at the left, above, at the right
    let has_axes = [plan.axes.iter().filter(|a| upright(a)).count() > 1, plan.axes.iter().filter(|a| level(a)).count() > 1];
    let inner = |v: usize| -> Vec<f64> {
        // those that the building stands on: the outer ones and the long ones
        let u = 1 - v;
        let long = ((b[v + 2] - b[v]) / 3.0).max(1000.0);
        let of = plan.walls.iter().filter(|w| (w.a[u] - w.b[u]).abs() < 0.03 * len(sub(w.a, w.b)) && (len(sub(w.a, w.b)) > long || (w.outer && len(sub(w.a, w.b)) > 1000.0)));
        of.map(|w| (w.a[u] + w.b[u]) / 2.0).collect()
    };
    let second = [inner(1), inner(0)];
    let depth = |i: usize| -> f64 {
        let main = i < 2;
        let n = usize::from(!rows[i].is_empty()) + usize::from(main && (has_axes[i] || second[i].len() > 2)) + usize::from(main);
        if n == 0 { 0.0 } else { first + step * (n - 1) as f64 }
    };
    for a in &plan.axes {
        if a.points.len() < 2 {
            continue;
        }
        let (tag, cap) = (a.tag.as_str(), 3.5 * k);
        if upright(a) || level(a) {
            let up = upright(a);
            let u = usize::from(!up);
            let at = (a.points[0][u] + a.points[1][u]) / 2.0;
            place[u].push(at);
            let (lo, hi) = if up { (all[1] - depth(0).max(first) - 5.0 * k, all[3] + depth(2) + 8.0 * k) } else { (all[0] - depth(1).max(first) - 5.0 * k, all[2] + depth(3) + 8.0 * k) };
            let p = |t: f64| if up { [at, t] } else { [t, at] };
            axis_line(s, p(lo), p(hi));
            for (end, way) in [(lo, -1.0), (hi, 1.0)] {
                let c = p(end + way * ring);
                s.circle(AXES, c, ring);
                s.text(AXES, c, cap, tag, true);
            }
        } else {
            for w in a.points.windows(2) {
                axis_line(s, w[0], w[1]);
            }
            let (p, q) = (a.points[0], a.points[1]);
            let c = add(p, mul(unit(sub(p, q)), ring));
            s.circle(AXES, c, ring);
            s.text(AXES, c, cap, tag, true);
        }
    }

    // ---- three rows of dimensions
    for i in 0..4 {
        let (is_level, low) = (i % 2 == 0, i < 2);
        let u = usize::from(!is_level);
        let ends = [b[u], b[u + 2]];
        let v = 1 - u;
        let mut from = if low { b[v] } else { b[v + 2] };
        let edge = if low { all[v] } else { all[v + 2] };
        let way = if low { -1.0 } else { 1.0 };
        let mut line = edge + way * first;
        let mut chain = |s: &mut Sheet, values: Vec<f64>, near: f64, taken: &mut Taken| {
            let steps = ladder(values, near);
            if steps.len() < 2 {
                return;
            }
            let (mut lifted, mut any) = (false, false);
            for w in steps.windows(2) {
                let need = crate::font::text_width(&format!("{:.0}", w[1] - w[0]), 2.5 * k) + 0.6 * k;
                // of two narrow neighbours only every other one goes up
                lifted = w[1] - w[0] < need && !lifted;
                s.dim(is_level, w[0], w[1], from, line, usize::from(lifted));
                any |= lifted;
            }
            let up = if any { 8.5 * k } else { 5.0 * k };
            let band = if is_level { [ends[0], line - 2.0 * k, ends[1], line + up] } else { [line - up, ends[0], line + 2.0 * k, ends[1]] };
            // the lines of the next row begin at this one and do not run through its numbers
            from = line;
            taken.words.push(band);
            line += way * step;
        };
        if !rows[i].is_empty() {
            let mut v = rows[i].clone();
            v.extend(ends);
            chain(s, v, 20.0, &mut taken);
        }
        if low {
            if has_axes[i] {
                chain(s, place[u].clone(), 20.0, &mut taken);
            } else if second[i].len() > 2 {
                chain(s, second[i].clone(), 300.0, &mut taken);
            }
            chain(s, ends.to_vec(), 20.0, &mut taken);
        }
    }

    // ---- marks; of windows one over the other they stand in one row
    let mut said: Vec<(&Opening, String)> = Vec::new();
    for o in &plan.openings {
        match said.iter_mut().find(|(p, _)| len(sub(p.a, o.a)).max(len(sub(p.b, o.b))) < 100.0) {
            Some((_, m)) if m.split(", ").any(|x| x == o.mark) => {}
            Some((_, m)) => {
                m.push_str(", ");
                m.push_str(&o.mark);
            }
            None => said.push((o, o.mark.clone())),
        }
    }
    for (o, mark) in &said {
        let cap = 2.5 * k;
        let (w, h) = (crate::font::text_width(mark, cap), cap);
        let mid = mul(add(o.a, o.b), 0.5);
        let d = unit(sub(o.b, o.a));
        // a door has its mark on the side it does not open to, a window outside: both sides are tried near and far
        let away = o.leaf.as_ref().map_or(1.0, |l| if dot(l.to, o.across) > 0.0 { -1.0 } else { 1.0 });
        let reach = o.across[0].abs() * w / 2.0 + o.across[1].abs() * h / 2.0;
        let mut places = Vec::new();
        for far in [1.5, 4.0, 7.0] {
            for way in [away, -away] {
                for t in [0.0, 0.3, -0.3] {
                    places.push(add(add(mid, mul(o.across, way * (o.thick / 2.0 + reach + far * k))), mul(d, t * len(sub(o.b, o.a)))));
                }
            }
        }
        if let Some(c) = taken.best(places.into_iter(), w, h, 0.5 * k) {
            s.text(MARKS, c, cap, mark, true);
        }
    }

    // ---- rooms
    let mut told = Vec::new();
    for r in &plan.rooms {
        let name = [r.number.trim(), r.name.trim()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" ");
        let said = format!("{} {}", decimal(r.area, 2, lang), word(lang, "m2"));
        // a small room: smaller letters, then its number alone (the table has the name), as long as it goes in
        let short = if r.number.trim().is_empty() { name.as_str() } else { r.number.trim() };
        let ways = [(name.as_str(), 3.0), (name.as_str(), 2.5), (name.as_str(), 2.0), (short, 2.5), (short, 1.8)];
        let mut chosen: Option<(f64, Vec<(String, f64)>, Vec<P2>, f64, f64, f64)> = None;
        for (title, cap) in ways {
            let (big, small) = (cap * k, (cap * 0.85).max(1.8) * k);
            let lines: Vec<(String, f64)> = wrapped(title, big, r).into_iter().map(|l| (l, big)).chain([(said.clone(), small)]).collect();
            let w = lines.iter().map(|(t, c)| crate::font::text_width(t, *c)).fold(0.0, f64::max);
            let h: f64 = lines.iter().map(|(_, c)| c * 1.6).sum();
            let (places, fits) = spots(&r.shape, w, h);
            let Some((cost, _)) = taken.look(places.iter().copied(), w, h, 0.5 * k) else { continue };
            let bad = cost + if fits { 0.0 } else { 500.0 };
            if chosen.as_ref().is_none_or(|(least, ..)| bad < *least) {
                chosen = Some((bad, lines, places, w, h, small));
            }
            if bad < 1.0 {
                break;
            }
        }
        let Some((_, lines, places, w, h, small)) = chosen else { continue };
        let Some(c) = taken.best(places.into_iter(), w, h, 0.5 * k) else { continue };
        let mut y = c[1] + h / 2.0;
        s.of.clone_from(&r.guid);
        for (t, cap) in &lines {
            y -= cap * 1.6;
            let wide = crate::font::text_width(t, *cap);
            s.text(ROOMS, [c[0] - wide / 2.0, y + cap * 0.3], *cap, t, false);
        }
        let wide = crate::font::text_width(&said, small);
        s.line(ROOMS, [c[0] - wide / 2.0, y], [c[0] + wide / 2.0, y]);
        s.of = None;
        told.push(json!({"name": r.name, "number": r.number, "area": (r.area * 100.0).round() / 100.0}));
    }

    // ---- the title and the north
    let level_text = format!("{}{}", if plan.level > 0.0005 { "+" } else { "" }, decimal(plan.level, 3, lang));
    let head: Vec<&str> = [title, word(lang, "plan"), plan.name.as_str()].into_iter().filter(|x| !x.trim().is_empty()).collect();
    let top = all[3] + depth(2) + if plan.axes.is_empty() { 12.0 * k } else { 22.0 * k };
    let head = head.join(" · ");
    s.text(TITLE, [all[0], top + 7.0 * k], 5.0 * k, &head, false);
    s.text(TITLE, [all[0], top], 3.5 * k, &format!("{} {level_text} · 1:{}", word(lang, "level"), if k.fract() == 0.0 { format!("{k:.0}") } else { format!("{k}") }), false);
    if plan.north != [0.0, 0.0] {
        // over the right end of the plan, or after a title that is longer
        let c = [(all[2] - 6.0 * k).max(all[0] + crate::font::text_width(&head, 5.0 * k) + 16.0 * k), top + 6.0 * k];
        let d = unit(plan.north);
        let n = [-d[1], d[0]];
        let tip = add(c, mul(d, 6.0 * k));
        s.line(TITLE, sub(c, mul(d, 6.0 * k)), tip);
        for w in [1.0, -1.0] {
            s.line(TITLE, tip, add(add(c, mul(d, 2.0 * k)), mul(n, 1.8 * k * w)));
        }
        s.text(TITLE, add(tip, mul(d, 3.5 * k)), 3.5 * k, word(lang, "n"), true);
    }
    // where the tables may begin
    json!({"right": all[2] + depth(3) + if plan.axes.is_empty() { 12.0 * k } else { 26.0 * k }, "top": all[3], "rooms": told})
}

fn axis_line(s: &mut Sheet, a: P2, b: P2) {
    // its layer has the dashes
    s.line(AXES, a, b);
}

/// A name in rows that go into the room.
fn wrapped(name: &str, cap: f64, r: &Room) -> Vec<String> {
    let mut b = NOTHING;
    r.shape.iter().flatten().for_each(|p| grow(&mut b, *p));
    let most = ((b[2] - b[0]) * 0.8).max(cap * 6.0);
    let mut out: Vec<String> = Vec::new();
    for w in name.split_whitespace() {
        match out.last_mut() {
            Some(l) if crate::font::text_width(&format!("{l} {w}"), cap) <= most => {
                l.push(' ');
                l.push_str(w);
            }
            _ => out.push(w.to_string()),
        }
    }
    out
}

/// Places for a word of this size in a room, the roomiest first; whether it goes into the room at all.
fn spots(shape: &Shape, w: f64, h: f64) -> (Vec<P2>, bool) {
    let mut b = NOTHING;
    shape.iter().flatten().for_each(|p| grow(&mut b, *p));
    let mut out: Vec<(f64, P2)> = Vec::new();
    let mid = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    const N: usize = 14;
    for i in 0..=N {
        for j in 0..=N {
            // the middle belongs to the net as well
            let c = [b[0] + (b[2] - b[0]) * i as f64 / N as f64, b[1] + (b[3] - b[1]) * j as f64 / N as f64];
            let of = [[0.0, 0.0], [-w / 2.0, -h / 2.0], [w / 2.0, -h / 2.0], [w / 2.0, h / 2.0], [-w / 2.0, h / 2.0], [w / 2.0, 0.0], [-w / 2.0, 0.0]];
            let out_of = of.iter().filter(|d| !inside(add(c, **d), shape)).count();
            if out_of == of.len() || !inside(c, shape) {
                continue;
            }
            out.push((out_of as f64 * 1.0e6 + len(sub(c, mid)), c));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    let fits = out.first().is_some_and(|x| x.0 < 1.0e6);
    (out.into_iter().map(|x| x.1).collect(), fits)
}

/// The drawing of the plans, one above the other: its text and what is on it. `scale`: 100 for 1:100.
pub(crate) fn dxf(plans: &mut [Plan], scale: f64, lang: &str, title: &str) -> Result<(String, Value), String> {
    let marks = mark(plans, lang);
    let mut s = Sheet::blank(scale)?;
    let mut storeys = Vec::new();
    let mut top: Option<f64> = None;
    for plan in plans.iter() {
        // a plan stands over the one before; it is moved as a whole, so it is drawn once to learn how low it reaches
        let mut low = NOTHING;
        for shape in plan.cut.iter().map(|x| &x.1).chain(plan.seen.iter().map(|x| &x.1)) {
            shape.iter().flatten().for_each(|p| grow(&mut low, *p));
        }
        for w in &plan.walls {
            grow(&mut low, w.a);
            grow(&mut low, w.b);
        }
        s.shift = [-low[0], top.map_or(0.0, |t| t + 55.0 * scale) - low[1]];
        s.frame = NOTHING;
        let mut got = draw(&mut s, plan, lang, title);
        let (x, y) = (got["right"].as_f64().unwrap_or(0.0), got["top"].as_f64().unwrap_or(0.0));
        let mut at = [x, y];
        // as many rows as the plan is high
        let most = ((y - low[1]) / (7.0 * scale)) as usize;
        let rooms: Vec<&Room> = plan.rooms.iter().filter(|r| !r.name.trim().is_empty() || !r.number.trim().is_empty()).collect();
        if !rooms.is_empty() {
            let mut rows = vec![["no", "name", "area"].map(|w| word(lang, w).to_string()).to_vec()];
            rows.extend(rooms.iter().enumerate().map(|(i, r)| {
                let no = if r.number.trim().is_empty() { (i + 1).to_string() } else { r.number.trim().to_string() };
                vec![no, r.name.trim().to_string(), decimal(r.area, 2, lang)]
            }));
            rows.push(vec![String::new(), word(lang, "sum").into(), decimal(rooms.iter().map(|r| (r.area * 100.0).round() / 100.0).sum(), 2, lang)]);
            at = [x, columns(&mut s, at, word(lang, "rooms"), &rows, most)[1] - 14.0 * scale];
        }
        let mut here: BTreeMap<&str, usize> = BTreeMap::new();
        plan.openings.iter().for_each(|o| *here.entry(o.mark.as_str()).or_insert(0) += 1);
        let mut rows = vec![["mark", "size", "sill", "qty"].map(|w| word(lang, w).to_string()).to_vec()];
        for m in &marks {
            let name = m["mark"].as_str().unwrap_or("");
            if let Some(n) = here.get(name) {
                rows.push(vec![name.into(), format!("{} × {}", m["width"], m["height"]), if m["kind"] == "window" { m["sill"].to_string() } else { "—".into() }, n.to_string()]);
            }
        }
        if rows.len() > 1 {
            columns(&mut s, at, word(lang, "openings"), &rows, most);
        }
        top = Some(s.frame[3]);
        got["name"] = json!(plan.name);
        got["level"] = json!((plan.level * 1000.0).round() / 1000.0);
        got["turned"] = json!((plan.turn * 100.0).round() / 100.0);
        got["openings"] = json!(plan.openings.len());
        got["axes"] = json!(plan.axes.len());
        got["paper_mm"] = json!([((s.frame[2] - s.frame[0]) / scale).ceil(), ((s.frame[3] - s.frame[1]) / scale).ceil()]);
        if let Some(o) = got.as_object_mut() {
            o.remove("right");
            o.remove("top");
        }
        storeys.push(got);
    }
    Ok((s.write()?, json!({"storeys": storeys, "marks": marks})))
}
