// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Reinforcement in the bill of quantities: the bars of a model by steel, diameter and length, their mass, and how much
//! steel a cubic metre of the concrete round them holds.
//!
//! - One `IfcReinforcingBar` is often a whole row of bars: its bodies are counted, one for each bar.
//! - A diameter and a length are taken from the type, then from the bar, then from its body. Where the body of a bar is
//!   another one than its words say, the row says so (`differ`).
//! - A mesh has its bars by its sizes and their steps.
use std::collections::BTreeMap;
use std::f64::consts::PI;

use ifc::EntityId;
use serde_json::{json, Map, Value as J};

use super::ifc_curve::Curves;
use super::ifc_edit::{dot, is_a, unit, V3};
use super::ifc_mep::{attr, attr_ref, attr_refs};
use super::ifc_penetration::{bodies, Size};
use super::ifc_report::r3;
use super::ifc_shape::sub;
use super::ifc_takeoff::{bar_of, tube_of, Reader};
use super::ifc_walls::representation;

/// Steel, kg/m³.
const STEEL: f64 = 7850.0;

/// Bars alike: how many, their diameter and their length together, in metres.
#[derive(Clone, Copy)]
pub(super) struct Bars {
    pub count: usize,
    pub diameter: f64,
    pub length: f64,
}

impl Bars {
    pub fn mass(&self) -> f64 {
        PI / 4.0 * self.diameter * self.diameter * self.length * STEEL
    }
}

/// What a reinforcing element is made of.
pub(super) struct Rebar {
    pub bars: Vec<Bars>,
    /// The length of one bar when all are equally long.
    pub each: Option<f64>,
    pub steel: Option<String>,
    /// The steps of the bars of a mesh along it and across it.
    pub steps: Option<(f64, f64)>,
    /// The body shows another diameter or another length than the words of the element.
    pub differs: bool,
}

fn apart(a: f64, b: f64, by: f64) -> bool {
    (a - b).abs() > by * a.max(b)
}

/// How much shorter a way gets when each of its corners is rounded with the radius `r`; nothing where that does not fit.
fn rounded_off(p: &[V3], r: f64) -> f64 {
    let sides: Vec<V3> = p.windows(2).map(|w| sub(w[1], w[0])).filter(|d| dot(*d, *d) > 1e-18).collect();
    let turns: Vec<f64> = sides.windows(2).filter_map(|w| Some(dot(unit(w[0])?, unit(w[1])?).clamp(-1.0, 1.0).acos())).collect();
    let takes = |i: Option<usize>| i.and_then(|i| turns.get(i)).map_or(0.0, |t| r * (t / 2.0).tan());
    let fits = sides.iter().enumerate().all(|(i, d)| takes(i.checked_sub(1)) + takes(Some(i)) <= dot(*d, *d).sqrt() + 1e-9);
    if fits { turns.iter().map(|t| r * (2.0 * (t / 2.0).tan() - t)).sum() } else { 0.0 }
}

impl Reader<'_> {
    pub(super) fn rebar(&self, id: EntityId) -> Rebar {
        let ty = self.type_of(id);
        let word = |name: &str| {
            [ty, Some(id)].into_iter().flatten().find_map(|e| {
                attr(self.m, self.schema, e, name).and_then(|v| v.unwrap_typed().as_f64()).map(|x| x * self.units.length_to_metres).filter(|x| *x > 0.0)
            })
        };
        let grade = attr(self.m, self.schema, id, "SteelGrade").and_then(|v| v.as_text()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let steel = grade.or_else(|| self.material(id));
        let mut out = Rebar { bars: Vec::new(), each: None, steel, steps: None, differs: false };

        let drawn = self.drawn(id);
        if is_a(self.m, self.schema, id, "IfcReinforcingMesh") {
            let sizes = [word("MeshLength"), word("MeshWidth"), word("LongitudinalBarNominalDiameter"), word("TransverseBarNominalDiameter"), word("LongitudinalBarSpacing"), word("TransverseBarSpacing")];
            if let [Some(long), Some(wide), Some(d_long), Some(d_across), Some(step_long), Some(step_across)] = sizes {
                // as many bars as steps fit into the side that they stand along, and the first one
                let n = |side: f64, step: f64| (side / step + 1e-6).floor() as usize + 1;
                let (along, across) = (n(wide, step_long), n(long, step_across));
                let said = vec![Bars { count: along, diameter: d_long, length: along as f64 * long }, Bars { count: across, diameter: d_across, length: across as f64 * wide }];
                out.steps = Some((step_long, step_across));
                // Revit writes the sides of a mesh in feet whatever the units of the file are: the bars that are drawn go first
                let metres: f64 = drawn.iter().map(|b| b.1).sum();
                out.differs = !drawn.is_empty() && apart(metres, said.iter().map(|b| b.length).sum(), 0.05);
                if !out.differs {
                    out.bars = said;
                    return out;
                }
            }
        }

        let (d, l) = (word("NominalDiameter"), word("BarLength"));
        let mut bodies: Vec<(f64, f64)> = drawn;
        if bodies.is_empty() {
            // words without a body are one bar
            if let (Some(d), Some(l)) = (d, l) {
                bodies.push((d, l));
            }
        }
        for (own_d, own_l) in &mut bodies {
            if let Some(d) = d {
                out.differs |= apart(*own_d, d, 0.05);
                *own_d = d;
            }
            // the length to cut a bent bar at is a little less than that of its sides
            if let Some(l) = l {
                if apart(*own_l, l, 0.05) {
                    out.differs = true;
                } else {
                    *own_l = l;
                }
            }
        }
        let first = bodies.first().copied();
        out.each = first.map(|f| f.1).filter(|l| bodies.iter().all(|b| (b.1 - l).abs() < 5e-4));
        for (d, l) in bodies {
            match out.bars.iter_mut().find(|b| (b.diameter - d).abs() < 5e-5) {
                Some(b) => {
                    b.count += 1;
                    b.length += l;
                }
                None => out.bars.push(Bars { count: 1, diameter: d, length: l }),
            }
        }
        out
    }

    /// The diameter and the length of every bar that the body of an element shows.
    fn drawn(&self, id: EntityId) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let items = representation(self.m, self.schema, id, "Body").map(|rep| attr_refs(self.m, self.schema, rep, "Items")).unwrap_or_default();
        if items.iter().all(|i| self.disks(*i, 0, &mut out)) && !out.is_empty() {
            return out;
        }
        // a body of faces: it is measured whole, the way a pipe is
        bodies(self.m, &[id], true)
            .iter()
            .filter_map(|b| {
                let bar = bar_of(&b.tris);
                let (l, s) = if matches!(bar.1, Size::Round(_)) { bar } else { tube_of(&b.tris)? };
                match s {
                    Size::Round(d) => Some((d, l)),
                    Size::Rect(..) => None,
                }
            })
            .collect()
    }

    /// The bars that an item of a body draws along their axes; `false`: it is drawn another way.
    fn disks(&self, item: EntityId, depth: usize, out: &mut Vec<(f64, f64)>) -> bool {
        let is = |class: &str| self.schema.entity(class).is_some() && is_a(self.m, self.schema, item, class);
        if depth > 4 {
            return false;
        }
        if is("IfcMappedItem") {
            let source = attr_ref(self.m, self.schema, item, "MappingSource").and_then(|s| attr_ref(self.m, self.schema, s, "MappedRepresentation"));
            let Some(source) = source else { return false };
            return attr_refs(self.m, self.schema, source, "Items").into_iter().all(|i| self.disks(i, depth + 1, out));
        }
        let k = self.units.length_to_metres;
        let real = |of: EntityId, name: &str| attr(self.m, self.schema, of, name).and_then(|v| v.unwrap_typed().as_f64()).map(|x| x * k).filter(|x| *x > 0.0);
        if is("IfcSweptDiskSolid") {
            let curves = Curves { m: self.m, schema: self.schema, length: k, angle: self.units.angle_to_radians.unwrap_or(1.0) };
            let axis = attr_ref(self.m, self.schema, item, "Directrix").and_then(|d| curves.line(d));
            let (Some(r), Some(axis)) = (real(item, "Radius"), axis) else { return false };
            let round = if is("IfcSweptDiskSolidPolygonal") { real(item, "FilletRadius").map_or(0.0, |f| rounded_off(&axis.points, f)) } else { 0.0 };
            out.push((2.0 * r, axis.length - round));
            return true;
        }
        if is("IfcExtrudedAreaSolid") {
            let round = attr_ref(self.m, self.schema, item, "SweptArea").and_then(|p| real(p, "Radius"));
            let (Some(r), Some(l)) = (round, real(item, "Depth")) else { return false };
            out.push((2.0 * r, l));
            return true;
        }
        false
    }

    /// The element that the bars lie in, whatever cage they come in.
    pub(super) fn host(&self, id: EntityId) -> Option<EntityId> {
        let mut at = self.whole(id);
        for _ in 0..8 {
            let here = at?;
            if self.kind(here).is_some_and(|k| CONCRETE.contains(&k)) {
                return Some(here);
            }
            at = self.whole(here);
        }
        None
    }
}

/// The kinds that are cast of concrete with bars in them.
const CONCRETE: &[&str] = &["wall", "slab", "roof", "column", "beam", "member", "plate", "pile", "footing", "stair"];

/// The schedule of steel: every steel and diameter once, and how much steel a cubic metre of concrete holds where the
/// model says what the bars lie in.
#[derive(Default)]
pub(super) struct Steel {
    by: BTreeMap<(String, i64), Bars>,
    hosts: BTreeMap<EntityId, f64>,
    loose: f64,
}

impl Steel {
    pub fn add(&mut self, bars: &Rebar, host: Option<EntityId>) {
        for b in &bars.bars {
            // a diameter is told by its tenths of a millimetre
            let key = (bars.steel.clone().unwrap_or_default(), (b.diameter * 1e4).round() as i64);
            let row = self.by.entry(key).or_insert(Bars { count: 0, diameter: b.diameter, length: 0.0 });
            row.count += b.count;
            row.length += b.length;
            match host {
                Some(h) => *self.hosts.entry(h).or_insert(0.0) += b.mass(),
                None => self.loose += b.mass(),
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.by.is_empty()
    }

    pub fn json(&self, r: &Reader) -> J {
        let rows: Vec<J> = self
            .by
            .iter()
            .map(|((steel, _), b)| {
                let mut row = json!({"diameter": (b.diameter * 1e4).round() / 1e4, "count": b.count, "length": r3(b.length), "mass": r3(b.mass())});
                if !steel.is_empty() {
                    row["steel"] = json!(steel);
                }
                row
            })
            .collect();
        let mut kinds: Map<String, J> = Map::new();
        for (host, mass) in &self.hosts {
            let kind = r.kind(*host).unwrap_or("other");
            let volume = r.volume(*host).0.unwrap_or(0.0);
            let of = kinds.entry(kind).or_insert_with(|| json!({"count": 0, "mass": 0.0, "volume": 0.0}));
            of["count"] = json!(of["count"].as_u64().unwrap_or(0) + 1);
            for (key, x) in [("mass", mass), ("volume", &volume)] {
                of[key] = json!(r3(of[key].as_f64().unwrap_or(0.0) + x));
            }
        }
        for of in kinds.values_mut() {
            let (mass, volume) = (of["mass"].as_f64().unwrap_or(0.0), of["volume"].as_f64().unwrap_or(0.0));
            if volume > 0.0 {
                of["per_m3"] = json!((mass / volume * 10.0).round() / 10.0);
            }
        }
        let mass: f64 = self.by.values().map(Bars::mass).sum();
        let mut out = json!({"mass": r3(mass), "rows": rows});
        if !kinds.is_empty() {
            out["in"] = J::Object(kinds);
        }
        if self.loose > 0.0 {
            out["mass_loose"] = json!(r3(self.loose));
        }
        out
    }
}
