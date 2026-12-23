// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The loads of a house (`loads.rs`) on its model: who carries how much, what lies where and which way it goes down.
//! Three pictures of the same file, each a [`Layer`] over the model with the model itself stepping back.
//!
//! - **bear**: the columns, beams, slabs, footings or piles in the colours of a scale, a pile by the part of what it may
//!   carry that it carries already (without factors: they are in what it may carry).
//! - **loads**: a layer over a slab for what lies on it, as high as it is heavy, one on top of the other; a fence over a
//!   beam; an arrow for what presses on one place.
//! - **way**: a stream through every part, as thick as the root of the weight in it, from the slabs down to the piles.
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{json, Value as J};

use super::ifc_edit::is_a;
use super::ifc_mep::{attr, attr_ref, attr_refs, name_of};
use super::*;
use crate::layer::{Label, Layer, Rgb};
use crate::loads::{sum, Ask, Loads, Mode, Shape, G, KINDS};
use crate::raster::camera::{BBox, V3};
use crate::refusal::Refusal;
use crate::render_scene::RenderScene;

/// Metres of height for one kPa, for one kN/m, and for the root of one kN.
const HIGH_AREA: f64 = 0.16;
const HIGH_LINE: f64 = 0.055;
const HIGH_POINT: f64 = 0.13;
/// The weight of a footing would hide the house: it is drawn five times lower.
const FOOTING: f64 = 0.2;

/// The colour of each load case; neighbours are told apart by people who do not see red or green.
const CASES: [Rgb; 8] =
    [[0x25, 0x7D, 0xE0], [0xF4, 0x72, 0x30], [0x00, 0xB8, 0x94], [0x6A, 0x4C, 0xE2], [0xF2, 0xA6, 0x00], [0xC2, 0x3B, 0x8E], [0x5B, 0x6B, 0x7C], [0x8A, 0x5A, 0x2B]];
/// From a little to a lot.
const STREAM: [Rgb; 5] = [[0xCC, 0xE3, 0xFD], [0x84, 0xB9, 0xF3], [0x33, 0x8C, 0xED], [0x1B, 0x64, 0xBE], [0x0E, 0x3D, 0x7E]];
const EDGE: Rgb = [0x4B, 0x51, 0x57];
const INK: Rgb = [0x3A, 0x40, 0x48];
const FRAME: &[&str] = &["IfcColumn", "IfcBeam", "IfcMember", "IfcSlab", "IfcFooting", "IfcPile", "IfcStair", "IfcStairFlight"];

fn case_color(i: usize) -> Rgb {
    CASES[i % CASES.len()]
}

fn stream_color(t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0) * (STREAM.len() - 1) as f64;
    let i = (t as usize).min(STREAM.len() - 2);
    [0, 1, 2].map(|k| (f64::from(STREAM[i][k]) + (f64::from(STREAM[i + 1][k]) - f64::from(STREAM[i][k])) * (t - i as f64)).round() as u8)
}

/// What lies on what: the lowest first.
fn order(what: &str) -> u8 {
    match what {
        "frame" => 0,
        "ceiling" => 1,
        "floor" | "roof" | "stair" => 2,
        "wall" | "soil" => 3,
        "people" => 4,
        _ => 5,
    }
}

/// What stands over the scale of a picture, by languages: the kinds in the order of [`KINDS`], and what the share of a pile is.
const SCALES: [(&str, [&str; 6]); 5] = [
    ("en", ["Columns", "Beams", "Slabs", "Footings", "Piles", "used of what they may carry"]),
    ("ru", ["Колонны", "Балки", "Плиты", "Фундамент", "Сваи", "занято от допустимого"]),
    ("zh", ["柱", "梁", "板", "基础", "桩", "已用容许承载力"]),
    ("es", ["Columnas", "Vigas", "Losas", "Cimentación", "Pilotes", "uso de lo permitido"]),
    ("th", ["เสา", "คาน", "แผ่นพื้น", "ฐานราก", "เสาเข็ม", "ใช้ไปจากที่รับได้"]),
];

/// Numbers with their units, in the language of the file.
struct Words {
    lang: String,
    comma: bool,
    ru: bool,
    newtons: bool,
}

impl Words {
    fn of(l: &Loads, newtons: bool) -> Words {
        let lang = l.language.split('-').next().unwrap_or("");
        Words { comma: matches!(lang, "ru" | "uk" | "de" | "fr" | "it" | "pt" | "tr" | "vi") || l.language == "es-ES", ru: lang == "ru", newtons, lang: lang.to_string() }
    }

    fn number(&self, x: f64, digits: usize) -> String {
        let t = format!("{x:.digits$}");
        let t = if digits > 0 { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t };
        let t = if t == "-0" { "0".to_string() } else { t };
        if self.comma { t.replace('.', ",") } else { t }
    }

    fn told(&self, x: f64, digits: usize, ru: &str, other: &str) -> String {
        format!("{} {}", self.number(x, digits), if self.ru { ru } else { other })
    }

    fn mass(&self, kn: f64) -> String {
        if self.newtons { self.told(kn, usize::from(kn < 10.0), "кН", "kN") } else { self.told(kn / G, 1, "т", "t") }
    }

    fn press(&self, kpa: f64) -> String {
        if self.newtons { self.told(kpa, 2, "кПа", "kPa") } else { self.told(kpa / G * 1000.0, 0, "кг/м²", "kg/m²") }
    }

    fn run(&self, kn_m: f64) -> String {
        if self.newtons { self.told(kn_m, 1, "кН/м", "kN/m") } else { self.told(kn_m / G * 1000.0, 0, "кг/м", "kg/m") }
    }

    /// What a picture of `bear` colours, over its scale.
    fn kind(&self, kind: &str, shares: bool, unit: &str) -> String {
        let words = SCALES.iter().find(|w| w.0 == self.lang).map_or(&SCALES[0].1, |w| &w.1);
        let name = words[KINDS.iter().position(|k| k.0 == kind).unwrap_or(0)];
        if shares { format!("{name}: {}", words[5]) } else { format!("{name}, {unit}") }
    }

    fn share(&self, x: f64) -> String {
        format!("{} %", self.number(x * 100.0, 0))
    }
}

fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// A part of the house to look at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Storey(usize),
    Roof,
    Base,
}

struct Storey {
    guid: String,
    name: String,
    z: f64,
}

/// The model as the loads need it.
struct House<'a> {
    doc: &'a IfcDoc,
    scene: &'a RenderScene,
    /// Where an element stands in the scene.
    at: HashMap<&'a str, usize>,
    storeys: Vec<Storey>,
    /// The roofs with their parts: they step back like the walls, and are no slabs of the frame.
    roof: BTreeSet<u64>,
}

impl<'a> House<'a> {
    fn new(doc: &'a IfcDoc) -> Result<House<'a>, ApiErr> {
        let scene = crate::view::ViewSource::scene_for(doc, true).0;
        let (m, schema) = (&doc.model, doc.schema);
        let list = super::ifc_mep::op_storeys(m, schema)?;
        let storeys = list["storeys"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| Storey { guid: s["guid"].as_str().unwrap_or("").into(), name: s["name"].as_str().unwrap_or("").into(), z: s["z"].as_f64().unwrap_or(0.0) })
            .collect();
        let mut roof: BTreeSet<u64> = super::ifc_penetration::ids_of(m, schema, "IfcRoof").into_iter().map(|r| r.0).collect();
        for rel in super::ifc_penetration::ids_of(m, schema, "IfcRelAggregates") {
            if attr_ref(m, schema, rel, "RelatingObject").is_some_and(|r| roof.contains(&r.0)) {
                roof.extend(attr_refs(m, schema, rel, "RelatedObjects").into_iter().map(|e| e.0));
            }
        }
        Ok(House { doc, scene, at: scene.infos.iter().enumerate().map(|(i, x)| (x.guid.as_str(), i)).collect(), storeys, roof })
    }

    fn is(&self, i: usize, class: &str) -> bool {
        let c = &self.scene.infos[i].class;
        c == class || (self.doc.schema.entity(class).is_some() && self.doc.schema.is_a(c, class))
    }

    fn of_frame(&self, i: usize) -> bool {
        !self.roof.contains(&self.scene.infos[i].entity) && FRAME.iter().any(|c| self.is(i, c))
    }

    fn class_of(&self, guid: &str) -> Option<EntityId> {
        super::ifc_edit::find_guid(&self.doc.model, guid).ok()
    }

    fn part_is(&self, guid: &str, class: &str) -> bool {
        self.class_of(guid).is_some_and(|id| is_a(&self.doc.model, self.doc.schema, id, class))
    }

    fn bbox(&self, guid: &str) -> Option<&BBox> {
        self.at.get(guid).map(|i| &self.scene.draws[*i].bbox).filter(|b| !b.is_empty())
    }

    /// The part of the house that a height belongs to: a beam under the floor of a storey is of that storey.
    fn part_at(&self, z: f64) -> Part {
        let n = self.storeys.len();
        for i in (0..n).rev() {
            if z >= self.storeys[i].z - 0.7 {
                return match (z > self.storeys[i].z + 1.5, i + 1 < n) {
                    (false, _) => Part::Storey(i),
                    (true, true) => Part::Storey(i + 1),
                    (true, false) => Part::Roof,
                };
            }
        }
        Part::Base
    }

    fn part_of(&self, l: &crate::loads::Load) -> Part {
        if self.part_is(&l.on, "IfcFooting") || self.part_is(&l.on, "IfcPile") {
            return Part::Base;
        }
        if l.surface && self.part_is(&l.on, "IfcRoof") {
            return Part::Roof;
        }
        self.part_at(l.points.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min))
    }

    fn part_named(&self, name: &str) -> Result<Part, ApiErr> {
        match name {
            "roof" => return Ok(Part::Roof),
            "base" => return Ok(Part::Base),
            _ => {}
        }
        let same = |s: &Storey| s.guid == name || s.name.eq_ignore_ascii_case(name) || s.name.to_lowercase() == name.to_lowercase();
        self.storeys.iter().position(same).map(Part::Storey).ok_or_else(|| {
            let all: Vec<&str> = self.storeys.iter().map(|s| s.name.as_str()).chain(["roof", "base"]).collect();
            Refusal::new("not_found", "loads_no_storey", format!("no storey is named {name}")).param("loads").details(json!({ "one_of": all })).into()
        })
    }

    /// The room, the wall, the stair or the part of the frame `guid`, as a person is told of it.
    fn told(&self, l: &Loads, guid: &str) -> J {
        let (m, schema) = (&self.doc.model, self.doc.schema);
        let Some(id) = self.class_of(guid) else { return json!({"guid": guid, "missing": true}) };
        let long = attr(m, schema, id, "LongName").and_then(|v| v.as_text()).filter(|t| !t.trim().is_empty()).map(str::to_string);
        let mut out = json!({"guid": guid, "class": self.doc.class_name(&m.get(id).map(|e| e.type_name.to_string()).unwrap_or_default()), "name": long.or_else(|| name_of(m, schema, id))});
        if let Some(p) = l.parts.get(guid) {
            out["axes"] = json!(p.axes);
        }
        if is_a(m, schema, id, "IfcFooting") {
            out["role"] = json!(self.role(l, guid));
        }
        out
    }

    /// What a footing is: a beam between the caps, a cap on its piles, a raft under several columns.
    fn role(&self, l: &Loads, guid: &str) -> &'static str {
        let on_piles = l.passes.iter().any(|p| p.from == guid && self.part_is(&p.to, "IfcPile"));
        let columns = l.passes.iter().filter(|p| p.to == guid && self.part_is(&p.from, "IfcColumn")).count();
        match (on_piles, columns) {
            (false, _) => "grade_beam",
            (true, n) if n > 1 => "raft",
            _ => "cap",
        }
    }

    fn room_name(&self, guid: &str) -> Option<String> {
        let id = self.class_of(guid).filter(|id| is_a(&self.doc.model, self.doc.schema, *id, "IfcSpace"))?;
        let (m, schema) = (&self.doc.model, self.doc.schema);
        attr(m, schema, id, "LongName").and_then(|v| v.as_text()).filter(|t| !t.trim().is_empty()).map(str::to_string).or_else(|| name_of(m, schema, id))
    }
}

/// A picture of the loads: what the model looks like in it (fields of `view`), the layer over it, and what its things are.
pub(crate) struct Picture {
    pub look: J,
    pub layer: Layer,
    /// The thing `i + 1` of the layer: `{load}` a load by its place, `{guid}` a part of the frame.
    pub items: Vec<J>,
    /// kN by load cases, of what the picture shows: all that there is, or what lies in one part of the house.
    pub sums: Vec<f64>,
}

/// Where layers on one slab have got to.
#[derive(Default)]
struct Stack {
    whole: f64,
    kpa: f64,
    rooms: HashMap<String, f64>,
    seen: BTreeMap<String, f64>,
}

struct Top {
    ring: Vec<V3>,
    holes: Vec<Vec<V3>>,
    h: f64,
    kpa: f64,
    kn: f64,
    key: String,
    room: Option<String>,
    surface: bool,
    on: String,
}

struct Maker<'a> {
    house: House<'a>,
    l: &'a Loads,
    factors: Vec<f64>,
    words: Words,
    part: Option<Part>,
    layer: Layer,
    items: Vec<J>,
    sums: Vec<f64>,
}

fn inside(p: V3, ring: &[V3]) -> bool {
    let flat: Vec<[f64; 2]> = ring.iter().map(|q| [q[0], q[1]]).collect();
    crate::fill::point_in_loop([p[0], p[1]], &flat)
}

fn up(p: V3, h: f64) -> V3 {
    [p[0], p[1], p[2] + h]
}

fn between(a: V3, b: V3, t: f64) -> V3 {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

fn middle(ring: &[V3]) -> V3 {
    [0, 1, 2].map(|k| ring.iter().map(|p| p[k]).sum::<f64>() / ring.len().max(1) as f64)
}

impl Maker<'_> {
    fn item(&mut self, v: J) -> u32 {
        self.items.push(v);
        self.items.len() as u32
    }

    fn label(&mut self, at: V3, name: Option<&str>, text: String, weight: f64, mut data: J) {
        data["name"] = json!(name);
        let text = match name {
            Some(n) => format!("{n}: {text}"),
            None => text,
        };
        self.layer.labels.push(Label { at, text, weight, data });
    }

    /// The edges of the frame, thin: what steps back is still told apart.
    fn edges(&mut self, which: &[usize], alpha: u8) {
        for i in which {
            for (a, b) in edges_of(&self.house.scene.draws[*i]) {
                self.layer.line(a, b, EDGE, alpha);
            }
        }
    }

    // ------------------------------------------------------------ what lies where

    fn lying(&mut self) {
        let l = self.l;
        // what lies on a roof with rafters and on a stair is drawn there, not where the frame gets it
        let drawn: BTreeSet<(&str, &str)> = l.loads.iter().filter(|x| x.surface).map(|x| (x.on.as_str(), x.what.as_str())).collect();
        let mut which: Vec<usize> = (0..l.loads.len()).filter(|i| l.loads[*i].from.as_deref().is_none_or(|f| !drawn.contains(&(f, l.loads[*i].what.as_str())))).collect();
        which.sort_by_key(|i| order(&l.loads[*i].what));
        let mut slabs: HashMap<String, Stack> = HashMap::new();
        let mut tops: BTreeMap<String, Top> = BTreeMap::new();
        let mut fences: HashMap<String, Vec<(f64, f64, f64)>> = HashMap::new();
        let mut posts: HashMap<String, f64> = HashMap::new();
        for i in which {
            let x = &l.loads[i];
            let k = self.factors[x.case];
            if k == 0.0 || x.shape == Shape::Height || self.part.is_some_and(|p| p != self.house.part_of(x)) {
                continue;
            }
            self.sums[x.case] += x.kn * k;
            let id = self.item(json!({ "load": i }));
            let rgb = case_color(x.case);
            match x.shape {
                Shape::Area => {
                    let first = x.points[0];
                    let key = if x.surface { format!("{} {first:?}", x.on) } else { x.on.clone() };
                    let s = slabs.entry(key.clone()).or_default();
                    let room = x.from.clone().filter(|_| !x.surface && matches!(x.what.as_str(), "floor" | "people"));
                    let kpa = x.kpa * k;
                    let high = kpa * HIGH_AREA * if self.house.part_is(&x.on, "IfcFooting") { FOOTING } else { 1.0 };
                    let from = match &room {
                        Some(r) => {
                            let h = s.rooms.get(r).copied().unwrap_or(s.whole);
                            s.rooms.insert(r.clone(), h + high);
                            h
                        }
                        // the pieces of one kind lie side by side
                        None => {
                            if !s.seen.contains_key(&x.what) {
                                s.seen.insert(x.what.clone(), s.whole);
                                s.kpa += kpa;
                            }
                            let h = s.seen[&x.what];
                            s.whole = s.whole.max(h + high);
                            h
                        }
                    };
                    self.layer.prism(&x.points, &x.holes, (from, from + high), id, rgb, 128);
                    let name = format!("{key} {}", room.clone().unwrap_or_else(|| format!("{first:?}")));
                    let t = tops.entry(name).or_insert_with(|| Top { ring: x.points.clone(), holes: x.holes.clone(), h: 0.0, kpa: 0.0, kn: 0.0, key, room, surface: x.surface, on: x.on.clone() });
                    t.h = from + high;
                    t.kpa += kpa;
                    t.kn += x.kn * k;
                }
                Shape::Line => {
                    let (a, b) = (x.points[0], x.points[1]);
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let long = dx.hypot(dy);
                    if long < 1e-3 {
                        continue;
                    }
                    let d = if dx.abs() > 1e-6 && dx < 0.0 || dx.abs() <= 1e-6 && dy < 0.0 { [-dx / long, -dy / long] } else { [dx / long, dy / long] };
                    // fences in one line on one beam stand on each other
                    let key = format!("{} {:.2} {:.2} {:.1}", x.on, d[0], d[1] * a[0] - d[0] * a[1], a[2]);
                    let along = |p: V3| p[0] * d[0] + p[1] * d[1];
                    let (u, v) = (along(a).min(along(b)), along(a).max(along(b)));
                    let s = fences.entry(key).or_default();
                    let from = s.iter().filter(|o| o.1.min(v) - o.0.max(u) > 0.02).map(|o| o.2).fold(0.0, f64::max);
                    let q = x.kn_m.map(|q| q * k * HIGH_LINE);
                    s.push((u, v, from + q[0].max(q[1])));
                    self.layer.veil([up(a, from), up(b, from), up(b, from + q[1]), up(a, from + q[0])], id, rgb, 150);
                    self.layer.line(up(a, from + q[0]), up(b, from + q[1]), rgb, 255);
                    let n = (long / 0.7).round().max(1.0) as usize;
                    for i in 0..n {
                        let t = (i as f64 + 0.5) / n as f64;
                        let p = between(a, b, t);
                        self.layer.arrow(up(p, from + q[0] + (q[1] - q[0]) * t), up(p, from), rgb);
                    }
                    if long > 1.2 {
                        let most = x.kn_m[0].max(x.kn_m[1]) * k;
                        let text = self.words.run(most);
                        self.label(up(between(a, b, 0.5), from + q[0].max(q[1])), None, text, most * long / 8.0, json!({"kn_m": r2(most)}));
                    }
                }
                Shape::Point => {
                    let (p, kn) = (x.points[0], x.kn * k);
                    let high = kn.max(0.0).sqrt() * HIGH_POINT;
                    let from = posts.entry(format!("{} {p:?}", x.on)).or_default();
                    let (low, top) = (*from, *from + high);
                    *from = top;
                    self.layer.arrow(up(p, top), up(p, low), rgb);
                    let w = 0.05;
                    for (sx, sy) in [(w, 0.0), (0.0, w)] {
                        let side = |s: f64, h: f64| [p[0] + sx * s, p[1] + sy * s, p[2] + h];
                        self.layer.veil([side(-1.0, low), side(1.0, low), side(1.0, top), side(-1.0, top)], id, rgb, 150);
                    }
                    if kn > 4.0 {
                        let text = self.words.mass(kn);
                        self.label(up(p, top), None, text, kn / 12.0, json!({"kn": r2(kn)}));
                    }
                }
                Shape::Height => {}
            }
        }
        for t in tops.into_values() {
            let (rooms, kpa) = slabs.get(&t.key).map_or((false, 0.0), |s| (!s.rooms.is_empty(), s.kpa));
            // over a slab with rooms the number is that of each room, with the slab in it
            if t.room.is_none() && !t.surface && rooms {
                continue;
            }
            self.rain(&t);
            let footing = self.house.part_is(&t.on, "IfcFooting");
            let at = middle(&t.ring);
            if !inside(at, &t.ring) || footing && self.part.is_none() {
                continue;
            }
            // a footing weighs so much by the metre that only its tonnes say something
            if footing {
                let text = self.words.mass(t.kn);
                self.label(up(at, t.h), None, text, t.kn / 10.0, json!({"kn": r2(t.kn)}));
                continue;
            }
            let all = if t.room.is_some() { t.kpa + kpa } else if t.surface { t.kpa } else { kpa };
            let name = match &t.room {
                Some(r) => self.house.room_name(r),
                None if t.surface && self.house.part_is(&t.on, "IfcRoof") => Some(self.l.name("roof").to_string()),
                None => None,
            };
            let text = self.words.press(all);
            self.label(up(at, t.h), name.as_deref(), text, if t.room.is_some() { 60.0 } else { 20.0 } + all, json!({"kpa": r2(all)}));
        }
    }

    /// A few arrows down through all that lies on a contour.
    fn rain(&mut self, t: &Top) {
        let ring = &t.ring;
        let span = |k: usize| ring.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), p| (l.min(p[k]), h.max(p[k])));
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        const EVERY: f64 = 1.2;
        let n = |a: f64, b: f64| ((b - a) / EVERY).round().clamp(1.0, 60.0) as usize;
        let (nx, ny) = (n(x0, x1), n(y0, y1));
        // a roof slopes: the plane of its contour
        let a = ring[0];
        let normal = (1..ring.len() - 1)
            .map(|i| crate::raster::camera::cross([0, 1, 2].map(|k| ring[i][k] - a[k]), [0, 1, 2].map(|k| ring[i + 1][k] - a[k])))
            .max_by(|p, q| p[2].abs().total_cmp(&q[2].abs()))
            .filter(|n| n[2].abs() > 1e-9);
        for i in 0..nx {
            for j in 0..ny {
                let mut p = [x0 + (i as f64 + 0.5) * (x1 - x0) / nx as f64, y0 + (j as f64 + 0.5) * (y1 - y0) / ny as f64, a[2]];
                if !inside(p, ring) || t.holes.iter().any(|h| inside(p, h)) {
                    continue;
                }
                if let Some(n) = normal {
                    p[2] = a[2] - (n[0] * (p[0] - a[0]) + n[1] * (p[1] - a[1])) / n[2];
                }
                self.layer.arrow(up(p, t.h), p, INK);
            }
        }
    }

    // ------------------------------------------------------------ the way down

    fn way(&mut self) {
        let l = self.l;
        let total = |g: &str| l.parts.get(g).map_or(0.0, |p| sum(&p.kn, &self.factors));
        // a raft gathers the whole house: the thickest stream is what one column, one pile or one support carries
        let down = l.parts.keys().filter(|g| self.house.part_is(g, "IfcColumn") || self.house.part_is(g, "IfcPile")).map(|g| total(g));
        let most = l.passes.iter().map(|p| sum(&p.kn, &self.factors)).chain(down).fold(1.0, f64::max);
        let half = |kn: f64| (0.02 + 0.2 * (kn.max(0.0) / most).sqrt()) / 2.0;
        let color = |kn: f64| stream_color(0.3 + 0.7 * (kn.max(0.0) / most).sqrt());
        let mut goes: HashMap<&str, Vec<(V3, f64)>> = HashMap::new();
        let mut comes: HashMap<&str, Vec<(V3, f64)>> = HashMap::new();
        for p in &l.passes {
            let kn = sum(&p.kn, &self.factors);
            goes.entry(&p.from).or_default().push((p.at, kn));
            comes.entry(&p.to).or_default().push((p.at, kn));
        }
        let mut names: Vec<&String> = l.parts.keys().collect();
        names.sort();
        let mut streams: Vec<(V3, V3, f64, f64, &str)> = Vec::new();
        for g in names {
            let Some(b) = self.house.bbox(g) else { continue };
            let give: Vec<&(V3, f64)> = goes.get(g.as_str()).into_iter().flatten().filter(|x| x.1 > 0.0).collect();
            let all = total(g);
            if self.house.part_is(g, "IfcColumn") || self.house.part_is(g, "IfcPile") {
                // down the axis, thicker with every beam that comes in
                let mid = b.centre();
                let foot = give.first().map_or([mid[0], mid[1], b.lo[2]], |x| x.0);
                let mut steps: Vec<(f64, f64)> = comes.get(g.as_str()).into_iter().flatten().map(|x| (x.0[2], x.1)).collect();
                steps.sort_by(|a, b| b.0.total_cmp(&a.0));
                // its own weight comes on evenly: half of it is there in the middle
                let mut have = (all - steps.iter().map(|s| s.1).sum::<f64>()).max(0.0) / 2.0;
                let mut z = steps.first().map_or(b.hi[2], |s| s.0.max(b.hi[2]));
                let on = |z: f64| [foot[0], foot[1], z];
                for (at, kn) in steps {
                    streams.push((on(z), on(at.min(z)), have, have, g));
                    z = z.min(at);
                    have += kn;
                }
                streams.push((on(z), on(foot[2].min(z)), have, all, g));
                continue;
            }
            let sum: f64 = give.iter().map(|x| x.1).sum();
            if sum <= 0.0 {
                continue;
            }
            // elsewhere from the middle of what the part gives away to each place where it does
            let mut mid = [0, 1, 2].map(|k| give.iter().map(|x| x.0[k] * x.1).sum::<f64>() / sum);
            let slab = self.house.part_is(g, "IfcSlab");
            let top = b.hi[2] + 0.02;
            if slab {
                mid[2] = top;
            }
            for (at, kn) in give {
                let to = if slab { [at[0], at[1], top] } else { *at };
                streams.push((mid, to, kn * if slab { 0.3 } else { 0.25 }, *kn, g));
            }
        }
        let mut ids: HashMap<&str, u32> = HashMap::new();
        for (a, b, ka, kb, g) in streams {
            if ka < 0.05 && kb < 0.05 {
                continue;
            }
            let id = *ids.entry(g).or_insert_with(|| {
                self.items.push(json!({ "guid": g }));
                self.items.len() as u32
            });
            self.layer.stream(a, b, (half(ka), half(kb)), (color(ka), color(kb)), id);
        }
        self.name_parts(&["IfcColumn", "IfcPile"], true);
    }

    /// The number of each part of the classes, at its foot or at its head.
    fn name_parts(&mut self, classes: &[&str], foot: bool) {
        let ground = self.house.storeys.first().map_or(0.0, |s| s.z) + 0.2;
        let mut parts: Vec<(&String, &crate::loads::Part)> = self.l.parts.iter().collect();
        parts.sort_by(|a, b| a.0.cmp(b.0));
        for (g, p) in parts {
            let Some(b) = self.house.bbox(g) else { continue };
            if !classes.iter().any(|c| self.house.part_is(g, c)) {
                continue;
            }
            let pile = self.house.part_is(g, "IfcPile");
            let kn = sum(&p.kn, &self.factors);
            let mid = b.centre();
            let z = match (foot, pile) {
                (_, true) => b.lo[2],
                (true, false) => b.lo[2].max(ground).min(b.hi[2]),
                (false, false) => b.hi[2],
            };
            let (text, data, weight) = match p.allow_kn.filter(|_| pile && !foot) {
                Some(allow) => {
                    let share = self.plain(p) / allow;
                    (self.words.share(share), json!({"share": (share * 1000.0).round() / 1000.0}), share)
                }
                None => (self.words.mass(kn), json!({"kn": r2(kn)}), if p.axes.is_some() { 1000.0 + kn } else { kn }),
            };
            let text = match &p.axes {
                Some(a) => format!("{a}  {text}"),
                None => text,
            };
            let mut data = data;
            data["guid"] = json!(g);
            data["axes"] = json!(p.axes);
            data["id"] = json!(self.house.class_of(g).and_then(|id| name_of(&self.house.doc.model, self.house.doc.schema, id)));
            self.layer.labels.push(Label { at: [mid[0], mid[1], z], text, weight, data });
        }
    }

    /// What goes through a part without factors, of the cases that are on.
    fn plain(&self, p: &crate::loads::Part) -> f64 {
        p.kn.iter().zip(&self.factors).filter(|(_, f)| **f != 0.0).map(|(k, _)| k).sum()
    }
}

/// The lines where two faces of a body meet at an angle, and those with one face only.
fn edges_of(d: &crate::render_scene::Draw) -> Vec<(V3, V3)> {
    let mut place: HashMap<[i64; 3], usize> = HashMap::new();
    let mut at: Vec<V3> = Vec::new();
    let weld: Vec<usize> = (0..d.pos.len() / 3)
        .map(|v| {
            let p = d.world_vertex(v);
            *place.entry(p.map(|x| (x * 1e4).round() as i64)).or_insert_with(|| {
                at.push(p);
                at.len() - 1
            })
        })
        .collect();
    let mut faces: HashMap<(usize, usize), Vec<V3>> = HashMap::new();
    for t in d.idx.chunks_exact(3) {
        let Some(k) = t.iter().map(|i| weld.get(*i as usize).copied()).collect::<Option<Vec<usize>>>() else { continue };
        let side = |a: usize, b: usize| [0, 1, 2].map(|c| at[b][c] - at[a][c]);
        let n = crate::raster::camera::cross(side(k[0], k[1]), side(k[0], k[2]));
        if crate::raster::camera::len(n) < 1e-12 {
            continue;
        }
        let n = crate::raster::camera::normalize(n);
        for (a, b) in [(k[0], k[1]), (k[1], k[2]), (k[2], k[0])] {
            faces.entry((a.min(b), a.max(b))).or_default().push(n);
        }
    }
    let mut out: Vec<(usize, usize)> = faces.into_iter().filter(|(_, n)| n.len() != 2 || crate::raster::camera::dot(n[0], n[1]).abs() < 0.9).map(|(e, _)| e).collect();
    out.sort_unstable();
    out.into_iter().map(|(a, b)| (at[a], at[b])).collect()
}

pub(crate) fn picture(doc: &IfcDoc, l: &Loads, ask: &Ask) -> Result<Picture, ApiErr> {
    let house = House::new(doc)?;
    let part = ask.storey.as_deref().map(|s| house.part_named(s)).transpose()?;
    let mut m = Maker { house, l, factors: ask.factors(l)?, words: Words::of(l, ask.newtons), part, layer: Layer::default(), items: Vec::new(), sums: vec![0.0; l.cases.len()] };
    let scene = m.house.scene;
    let class = KINDS.iter().find(|k| k.0 == ask.kind).map_or("IfcColumn", |k| k.1);
    // which elements are solid, which are only a shadow, which are not there
    let cut = match (ask.mode, part) {
        (Mode::Loads, Some(Part::Storey(i))) => m.house.storeys[i].z + 1.0,
        (Mode::Loads, Some(Part::Base)) => m.house.storeys.first().map_or(0.0, |s| s.z) + 0.3,
        _ => f64::INFINITY,
    };
    let (mut pale, mut hide, mut frame) = (Vec::new(), Vec::new(), Vec::new());
    for (i, info) in scene.infos.iter().enumerate() {
        if crate::view::is_no_thing(&info.class) {
            continue;
        }
        if !m.house.of_frame(i) {
            if ask.walls || m.house.roof.contains(&info.entity) { &mut pale } else { &mut hide }.push(&info.guid);
            continue;
        }
        frame.push(i);
        let solid = match ask.mode {
            Mode::Bear => m.house.is(i, class) && l.parts.contains_key(&info.guid),
            Mode::Way => false,
            Mode::Loads => scene.draws[i].bbox.lo[2] < cut && !(part == Some(Part::Base) && m.house.is(i, "IfcColumn")),
        };
        if !solid {
            pale.push(&info.guid);
        }
    }
    let mut look = json!({"color_by": "none", "filter": {"pale_guids": pale, "hide_guids": hide}, "legend": false});
    match ask.mode {
        Mode::Loads => {
            m.edges(&frame, 90);
            m.lying();
        }
        Mode::Way => {
            m.edges(&frame, 70);
            m.way();
        }
        Mode::Bear => {
            m.edges(&frame, 90);
            let pile = ask.kind == "pile";
            let mut values = serde_json::Map::new();
            for i in &frame {
                let g = &scene.infos[*i].guid;
                let Some(p) = l.parts.get(g).filter(|_| m.house.is(*i, class)) else { continue };
                let x = match p.allow_kn.filter(|_| pile) {
                    Some(allow) => m.plain(p) / allow,
                    None => sum(&p.kn, &m.factors).max(0.0) / if ask.newtons { 1.0 } else { G },
                };
                values.insert(g.clone(), json!((x * 1000.0).round() / 1000.0));
            }
            let shares = pile && l.parts.values().any(|p| p.allow_kn.is_some());
            let unit = match (shares, m.words.ru, ask.newtons) {
                (true, ..) => "",
                (_, true, true) => "кН",
                (_, true, false) => "т",
                (_, false, true) => "kN",
                (_, false, false) => "t",
            };
            if values.is_empty() {
                return Err(Refusal::new("not_found", "loads_no_kind", format!("the loads say nothing of any {}", ask.kind)).param("loads").into());
            }
            look = json!({
                "color_by": "values", "values": values, "no_value": "pale", "filter": {"hide_guids": hide}, "legend": false,
                "scale": {"unit": unit, "limit": if shares { json!(1.0) } else { json!(false) }},
            });
            m.name_parts(&[class], false);
            m.layer.heading = m.words.kind(ask.kind, shares, unit);
            m.layer.legend = scale_rows(&crate::view::paint(doc, &look)?["legend"], &m.words, shares);
        }
    }
    // the whole house weighs what the cases say; the weight of the columns by their height is not drawn, but is there
    if part.is_none() || ask.mode != Mode::Loads {
        m.sums = l.cases.iter().zip(&m.factors).map(|(c, f)| c.total_kn * f).collect();
    }
    if ask.mode != Mode::Bear {
        // the streams have one colour, whatever case the weight is of
        let color = |i: usize| (ask.mode == Mode::Loads).then(|| case_color(i));
        m.layer.heading = m.words.mass(m.sums.iter().sum());
        m.layer.legend = l.cases.iter().enumerate().filter(|(i, _)| m.sums[*i] != 0.0).map(|(i, c)| (color(i), format!("{}: {}", c.name, m.words.mass(m.sums[i])))).collect();
    }
    Ok(Picture { look, layer: m.layer, items: m.items, sums: m.sums })
}

/// The colours of a scale in the words of the file: `60 - 80 %: 12`.
fn scale_rows(legend: &J, words: &Words, shares: bool) -> Vec<(Option<Rgb>, String)> {
    let number = |t: &str| match t.parse::<f64>() {
        Ok(x) if shares => words.number(x * 100.0, 0),
        Ok(x) => words.number(x, 3),
        Err(_) => t.to_string(),
    };
    let rows = legend.as_array().into_iter().flatten().filter(|r| r["none"] != true && r["count"] != 0);
    rows.map(|r| {
        let label: Vec<String> = r["label"].as_str().unwrap_or("").split(' ').map(number).collect();
        let rgb = r["color"].as_str().and_then(crate::view::parse_colour);
        (rgb, format!("{}{}: {}", label.join(" "), if shares { " %" } else { "" }, r["count"]))
    })
    .collect()
}

// ------------------------------------------------------------------ in numbers

/// The file against the model, all its cases and combinations, and what the columns and the piles carry. `same`: the model
/// is the one that the loads were reckoned for.
pub(crate) fn summary(doc: &IfcDoc, l: &Loads, name: &str, same: &str) -> Result<J, ApiErr> {
    let house = House::new(doc)?;
    let parts_of = |class: &str| -> Vec<(&String, &crate::loads::Part)> {
        let called = |g: &str| house.class_of(g).and_then(|id| name_of(&doc.model, doc.schema, id));
        let mut v: Vec<_> = l.parts.iter().filter(|(g, _)| house.part_is(g, class)).map(|p| (p.1.axes.clone().or_else(|| called(p.0)).unwrap_or_default(), p)).collect();
        v.sort_by(|a, b| natural(&a.0, &b.0).then_with(|| a.1 .0.cmp(b.1 .0)));
        v.into_iter().map(|x| x.1).collect()
    };
    let told = |(g, p): &(&String, &crate::loads::Part)| {
        let mut o = house.told(l, g);
        o["kn"] = json!(p.kn);
        if let Some(a) = p.allow_kn {
            o["allow_kn"] = json!(a);
        }
        o
    };
    let kinds: Vec<J> = KINDS.iter().map(|(k, c)| json!({"kind": k, "count": parts_of(c).len()})).filter(|k| k["count"] != 0).collect();
    let total: f64 = l.cases.iter().map(|c| c.total_kn).sum();
    let piles = l.at_the_piles();
    let mut missing: Vec<&str> = l.parts.keys().map(String::as_str).chain(l.loads.iter().map(|x| x.on.as_str())).filter(|g| house.class_of(g).is_none()).collect();
    missing.sort_unstable();
    missing.dedup();
    let mut stands: Vec<J> = house.storeys.iter().map(|s| json!({"key": s.guid, "name": s.name, "z": s.z})).collect();
    stands.insert(0, json!({"key": "base"}));
    stands.push(json!({"key": "roof"}));
    let used: BTreeSet<String> = l.loads.iter().filter(|x| x.shape != Shape::Height).map(|x| format!("{:?}", house.part_of(x))).collect();
    let keep: Vec<bool> = std::iter::once(Part::Base).chain((0..house.storeys.len()).map(Part::Storey)).chain([Part::Roof]).map(|p| used.contains(&format!("{p:?}"))).collect();
    let stands: Vec<J> = stands.into_iter().zip(keep).filter(|x| x.1).map(|x| x.0).collect();
    Ok(json!({
        "file": name, "model": same, "title": l.title, "language": l.language, "house_t": l.house_t, "total_kn": r2(total),
        "at_piles_kn": piles.map(r2), "adds_up": piles.map(|p| (p - total).abs() <= 0.005 * total.max(1.0)),
        "names": l.names,
        "cases": l.cases.iter().enumerate().map(|(i, c)| json!({"id": c.id, "name": c.name, "permanent": c.permanent, "total_kn": c.total_kn, "gamma_f": c.gamma_f, "source": c.source, "values": c.values, "color": crate::view::hex(case_color(i))})).collect::<Vec<_>>(),
        "combinations": l.combinations.iter().map(|c| json!({"id": c.id, "state": c.state, "duration": c.duration, "factors": c.factors, "total_kn": c.total_kn})).collect::<Vec<_>>(),
        "parts": stands, "kinds": kinds,
        "columns": parts_of("IfcColumn").iter().map(told).collect::<Vec<_>>(),
        "piles": parts_of("IfcPile").iter().map(told).collect::<Vec<_>>(),
        "loads": l.loads.iter().filter(|x| !x.surface).count(), "elements": l.parts.len(), "missing": missing, "skipped": l.skipped,
    }))
}

/// `2/B` before `10/A`: runs of digits are numbers.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |s: &str| {
        let mut out: Vec<(u64, String)> = Vec::new();
        for c in s.chars() {
            match (c.to_digit(10), out.last_mut()) {
                (Some(d), Some(l)) if l.1.is_empty() => l.0 = l.0.saturating_mul(10).saturating_add(u64::from(d)),
                (Some(d), _) => out.push((u64::from(d), String::new())),
                (None, Some(l)) if !l.1.is_empty() => l.1.push(c),
                (None, _) => out.push((0, c.to_string())),
            }
        }
        out
    };
    split(a).cmp(&split(b)).then(a.cmp(b))
}

/// `of`: what one part of the frame carries, by GlobalId: what lies on it, what comes to it and what it hands on.
pub(crate) fn of_part(doc: &IfcDoc, l: &Loads, ask: &Ask, guid: &str) -> Result<J, ApiErr> {
    let house = House::new(doc)?;
    let factors = ask.factors(l)?;
    let Some(p) = l.parts.get(guid) else {
        return Err(Refusal::new("not_found", "loads_no_element", format!("the loads say nothing of {guid}")).param("of").into());
    };
    let mut lies: BTreeMap<(u8, &str), f64> = BTreeMap::new();
    for x in l.loads.iter().filter(|x| x.on == guid && !x.surface && factors[x.case] != 0.0) {
        *lies.entry((order(&x.what), &x.what)).or_default() += x.kn * factors[x.case];
    }
    let gather = |mine: &dyn Fn(&crate::loads::Pass) -> bool, other: &dyn Fn(&crate::loads::Pass) -> &str| -> Vec<J> {
        let mut by: Vec<(String, f64)> = Vec::new();
        for x in l.passes.iter().filter(|x| mine(x)) {
            let kn = sum(&x.kn, &factors);
            match by.iter_mut().find(|b| b.0 == other(x)) {
                Some(b) => b.1 += kn,
                None => by.push((other(x).to_string(), kn)),
            }
        }
        by.sort_by(|a, b| b.1.total_cmp(&a.1));
        by.into_iter()
            .map(|(g, kn)| {
                let mut o = house.told(l, &g);
                o["kn"] = json!(r2(kn));
                o
            })
            .collect()
    };
    let mut out = house.told(l, guid);
    let plain: f64 = p.kn.iter().zip(&factors).filter(|(_, f)| **f != 0.0).map(|(k, _)| k).sum();
    out["kn"] = json!(r2(sum(&p.kn, &factors)));
    out["by_case"] = json!(p.kn.iter().zip(&factors).map(|(k, f)| r2(k * f)).collect::<Vec<_>>());
    if let Some(a) = p.allow_kn {
        out["allow_kn"] = json!(a);
        out["share"] = json!((plain / a * 1000.0).round() / 1000.0);
    }
    out["lies"] = lies.into_iter().map(|((_, w), kn)| json!({"what": w, "name": l.name(w), "kn": r2(kn)})).collect();
    out["comes"] = json!(gather(&|x| x.to == guid, &|x| &x.from));
    out["goes"] = json!(gather(&|x| x.from == guid, &|x| &x.to));
    Ok(out)
}

/// `load`: one load by its place: how much it is, what it is made of and by which document.
pub(crate) fn of_load(doc: &IfcDoc, l: &Loads, ask: &Ask, i: usize) -> Result<J, ApiErr> {
    let x = l.loads.get(i).ok_or_else(|| -> ApiErr { Refusal::new("not_found", "loads_no_load", format!("there is no load {i}")).param("load").into() })?;
    let house = House::new(doc)?;
    let k = ask.factors(l)?[x.case];
    let c = &l.cases[x.case];
    let mut out = json!({
        "load": i, "what": x.what, "name": l.name(&x.what), "kn": r2(x.kn * k), "factor": k, "surface": x.surface,
        "case": {"id": c.id, "name": c.name, "gamma_f": c.gamma_f, "source": c.source},
        "values": x.values.iter().filter_map(|v| c.values.get(*v)).collect::<Vec<_>>(),
        "on": house.told(l, &x.on), "from": x.from.as_deref().map(|g| house.told(l, g)),
    });
    match x.shape {
        Shape::Area => out["kpa"] = json!(r2(x.kpa * k)),
        Shape::Line | Shape::Height => out["kn_m"] = json!(x.kn_m.map(|q| r2(q * k))),
        Shape::Point => {}
    }
    let here = here(l, x, &ask.factors(l)?);
    if here.len() > 1 {
        out["here"] = here.iter().map(|(w, q)| json!({"what": w, "name": l.name(w), "much": r2(*q)})).collect();
        out["here_all"] = json!(r2(here.iter().map(|h| h.1).sum()));
    }
    Ok(out)
}

/// What lies in the same place as `x`, itself with it, the lowest first: kPa in its room, or kN/m in the middle of its line.
fn here<'l>(l: &'l Loads, x: &crate::loads::Load, factors: &[f64]) -> Vec<(&'l str, f64)> {
    let at = match x.shape {
        Shape::Area => x.points[0],
        Shape::Line => between(x.points[0], x.points[1], 0.5),
        _ => return Vec::new(),
    };
    let mut all: BTreeMap<(u8, &str), f64> = BTreeMap::new();
    for y in l.loads.iter().filter(|y| y.shape == x.shape && y.on == x.on && y.surface == x.surface && factors[y.case] != 0.0) {
        let much = match x.shape {
            // the pieces of a slab have no room, a room has all of them under it
            Shape::Area if x.surface => y.points[0] == at,
            Shape::Area => y.from == x.from || y.from.is_none() || x.from.is_none() && y.what == x.what,
            _ => true,
        }
        .then(|| if x.shape == Shape::Area { Some(y.kpa) } else { along(y, at) })
        .flatten();
        if let Some(q) = much {
            let sum = all.entry((order(&y.what), &y.what)).or_default();
            // of an area that comes in pieces each piece says the same
            *sum = if x.shape == Shape::Area { sum.max(q * factors[y.case]) } else { *sum + q * factors[y.case] };
        }
    }
    all.into_iter().map(|((_, w), q)| (w, q)).collect()
}

/// kN/m of a line at a point of it; nothing where the point is not on it.
fn along(y: &crate::loads::Load, p: V3) -> Option<f64> {
    let (a, b) = (y.points[0], y.points[1]);
    let d = [0, 1, 2].map(|k| b[k] - a[k]);
    let long = crate::raster::camera::len(d);
    let t = crate::raster::camera::dot([0, 1, 2].map(|k| p[k] - a[k]), d) / (long * long).max(1e-12);
    let near = crate::raster::camera::len([0, 1, 2].map(|k| p[k] - a[k] - d[k] * t)) < 0.05;
    (near && (0.0..=1.0).contains(&t)).then(|| y.kn_m[0] + (y.kn_m[1] - y.kn_m[0]) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axes_are_sorted_as_people_count() {
        let mut v = vec!["10/A", "2/B", "2/A", "1/В", "1/А"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["1/А", "1/В", "2/A", "2/B", "10/A"]);
    }

    #[test]
    fn numbers_are_written_as_in_the_language_of_the_file() {
        let w = |ru, newtons| Words { lang: if ru { "ru" } else { "de" }.into(), comma: ru, ru, newtons };
        assert_eq!((w(true, false).mass(366.0), w(false, false).mass(366.0)), ("37,3 т".into(), "37.3 t".into()));
        assert_eq!((w(true, true).mass(9.04), w(true, false).press(6.42), w(true, false).run(6.36)), ("9 кН".into(), "654 кг/м²".into(), "648 кг/м".into()));
        assert_eq!(w(false, false).share(0.876), "88 %");
        // a language without words of its own has the English ones
        assert_eq!((w(true, false).kind("pile", true, ""), w(false, false).kind("beam", false, "t")), ("Сваи: занято от допустимого".into(), "Beams, t".into()));
    }
}
