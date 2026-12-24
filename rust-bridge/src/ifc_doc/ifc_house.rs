// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The model of a house as its loads (`ifc_loads.rs`) and the results of its calculation (`ifc_results.rs`) need it: the
//! parts of the frame, the storeys, numbers in words, and what a picture of either is.
use std::collections::{BTreeSet, HashMap};

use serde_json::{json, Value as J};

use super::ifc_edit::is_a;
use super::ifc_mep::{attr, attr_ref, attr_refs, name_of};
use super::*;
use crate::beside::G;
use crate::layer::{Layer, Rgb};
use crate::raster::camera::{BBox, V3};
use crate::refusal::Refusal;
use crate::render_scene::RenderScene;

/// From a little to a lot.
pub(super) const BLUE: [Rgb; 5] = [[0xCC, 0xE3, 0xFD], [0x84, 0xB9, 0xF3], [0x33, 0x8C, 0xED], [0x1B, 0x64, 0xBE], [0x0E, 0x3D, 0x7E]];
pub(super) const EDGE: Rgb = [0x4B, 0x51, 0x57];
const FRAME: &[&str] = &["IfcColumn", "IfcBeam", "IfcMember", "IfcSlab", "IfcFooting", "IfcPile", "IfcStair", "IfcStairFlight"];


/// A colour of the scale at `t` from 0 to 1.
pub(super) fn shade(scale: &[Rgb], t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0) * (scale.len() - 1) as f64;
    let i = (t as usize).min(scale.len() - 2);
    [0, 1, 2].map(|k| (f64::from(scale[i][k]) + (f64::from(scale[i + 1][k]) - f64::from(scale[i][k])) * (t - i as f64)).round() as u8)
}

/// Numbers with their units, in the language of the file.
pub(super) struct Words {
    pub lang: String,
    pub comma: bool,
    pub ru: bool,
    pub newtons: bool,
}

impl Words {
    pub fn of(language: &str, newtons: bool) -> Words {
        let lang = language.split('-').next().unwrap_or("");
        Words { comma: matches!(lang, "ru" | "uk" | "de" | "fr" | "it" | "pt" | "tr" | "vi") || language == "es-ES", ru: lang == "ru", newtons, lang: lang.to_string() }
    }

    pub fn number(&self, x: f64, digits: usize) -> String {
        let t = format!("{x:.digits$}");
        let t = if digits > 0 { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t };
        let t = if t == "-0" { "0".to_string() } else { t };
        if self.comma { t.replace('.', ",") } else { t }
    }

    pub fn told(&self, x: f64, digits: usize, ru: &str, other: &str) -> String {
        format!("{} {}", self.number(x, digits), if self.ru { ru } else { other })
    }

    pub fn mass(&self, kn: f64) -> String {
        if self.newtons { self.told(kn, usize::from(kn < 10.0), "кН", "kN") } else { self.told(kn / G, 1, "т", "t") }
    }

    pub fn press(&self, kpa: f64) -> String {
        if self.newtons { self.told(kpa, 2, "кПа", "kPa") } else { self.told(kpa / G * 1000.0, 0, "кг/м²", "kg/m²") }
    }

    pub fn run(&self, kn_m: f64) -> String {
        if self.newtons { self.told(kn_m, 1, "кН/м", "kN/m") } else { self.told(kn_m / G * 1000.0, 0, "кг/м", "kg/m") }
    }

    pub fn share(&self, x: f64) -> String {
        format!("{} %", self.number(x * 100.0, 0))
    }
}

pub(super) fn r2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// A part of the house to look at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Part {
    Storey(usize),
    Roof,
    Base,
}

pub(super) struct Storey {
    pub guid: String,
    pub name: String,
    pub z: f64,
}

/// The model as the loads and the results of a calculation need it.
pub(super) struct House<'a> {
    doc: &'a IfcDoc,
    pub scene: &'a RenderScene,
    /// Where an element stands in the scene.
    at: HashMap<&'a str, usize>,
    pub storeys: Vec<Storey>,
    /// The roofs with their parts: they step back like the walls, and are no slabs of the frame.
    pub roof: BTreeSet<u64>,
}

impl<'a> House<'a> {
    pub fn new(doc: &'a IfcDoc) -> Result<House<'a>, ApiErr> {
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

    pub fn is(&self, i: usize, class: &str) -> bool {
        let c = &self.scene.infos[i].class;
        c == class || (self.doc.schema.entity(class).is_some() && self.doc.schema.is_a(c, class))
    }

    pub fn of_frame(&self, i: usize) -> bool {
        !self.roof.contains(&self.scene.infos[i].entity) && FRAME.iter().any(|c| self.is(i, c))
    }

    pub fn class_of(&self, guid: &str) -> Option<EntityId> {
        super::ifc_edit::find_guid(&self.doc.model, guid).ok()
    }

    pub fn part_is(&self, guid: &str, class: &str) -> bool {
        self.class_of(guid).is_some_and(|id| is_a(&self.doc.model, self.doc.schema, id, class))
    }

    pub fn bbox(&self, guid: &str) -> Option<&BBox> {
        self.at.get(guid).map(|i| &self.scene.draws[*i].bbox).filter(|b| !b.is_empty())
    }

    /// The part of the house that a height belongs to: a beam under the floor of a storey is of that storey.
    pub fn part_at(&self, z: f64) -> Part {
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

    pub fn part_named(&self, name: &str, of: &str) -> Result<Part, ApiErr> {
        match name {
            "roof" => return Ok(Part::Roof),
            "base" => return Ok(Part::Base),
            _ => {}
        }
        let same = |s: &Storey| s.guid == name || s.name.eq_ignore_ascii_case(name) || s.name.to_lowercase() == name.to_lowercase();
        self.storeys.iter().position(same).map(Part::Storey).ok_or_else(|| {
            let all: Vec<&str> = self.storeys.iter().map(|s| s.name.as_str()).chain(["roof", "base"]).collect();
            Refusal::new("not_found", &format!("{of}_no_storey"), format!("no storey is named {name}")).param(of).details(json!({ "one_of": all })).into()
        })
    }

    /// The room, the wall, the stair or the part of the frame `guid`, as a person is told of it.
    pub fn told(&self, guid: &str) -> J {
        let (m, schema) = (&self.doc.model, self.doc.schema);
        let Some(id) = self.class_of(guid) else { return json!({"guid": guid, "missing": true}) };
        let long = attr(m, schema, id, "LongName").and_then(|v| v.as_text()).filter(|t| !t.trim().is_empty()).map(str::to_string);
        json!({"guid": guid, "class": self.class(guid), "name": long.or_else(|| name_of(m, schema, id))})
    }

    /// What the model calls a part: `pil-17`.
    pub fn name(&self, guid: &str) -> Option<String> {
        self.class_of(guid).and_then(|id| name_of(&self.doc.model, self.doc.schema, id))
    }

    pub fn class(&self, guid: &str) -> Option<String> {
        self.class_of(guid).and_then(|id| self.doc.model.get(id)).map(|e| self.doc.class_name(e.type_name.as_ref()))
    }

    pub fn room_name(&self, guid: &str) -> Option<String> {
        let id = self.class_of(guid).filter(|id| is_a(&self.doc.model, self.doc.schema, *id, "IfcSpace"))?;
        let (m, schema) = (&self.doc.model, self.doc.schema);
        attr(m, schema, id, "LongName").and_then(|v| v.as_text()).filter(|t| !t.trim().is_empty()).map(str::to_string).or_else(|| name_of(m, schema, id))
    }
}

/// A picture of the loads or of the results: what the model looks like in it (fields of `view`), the layer over it, and what its things are.
pub(crate) struct Picture {
    pub look: J,
    pub layer: Layer,
    /// The thing `i + 1` of the layer: `{load}` a load by its place, `{guid}` a part of the frame, with a place of it.
    pub items: Vec<J>,
    /// What the picture says besides: its numbers, for whoever asked.
    pub said: J,
}

pub(super) fn up(p: V3, h: f64) -> V3 {
    [p[0], p[1], p[2] + h]
}

pub(super) fn between(a: V3, b: V3, t: f64) -> V3 {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

pub(super) fn middle(ring: &[V3]) -> V3 {
    [0, 1, 2].map(|k| ring.iter().map(|p| p[k]).sum::<f64>() / ring.len().max(1) as f64)
}

/// The lines where two faces of a body meet at an angle, and those with one face only.
pub(super) fn edges_of(d: &crate::render_scene::Draw) -> Vec<(V3, V3)> {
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

/// `2/B` before `10/A`: runs of digits are numbers.
pub(super) fn natural(a: &str, b: &str) -> std::cmp::Ordering {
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

/// The colours of a scale in the words of the file: `60 - 80 %: 12`.
pub(super) fn scale_rows(legend: &J, words: &Words, shares: bool) -> Vec<(Option<Rgb>, String)> {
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
