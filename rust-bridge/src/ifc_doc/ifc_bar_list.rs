// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `rebar_schedule {storey?, guids?, stock?, spare?, with?, format?, lang?}`: all that is needed to buy, cut and bend the
//! reinforcement of a model. Positions with their shapes, the steel of every element by class and diameter, how to cut the
//! bars out of those that are sold, and what to buy: bars, wire, chairs, spacers.
//!
//! Bars are cut the way of SIKKATU (`cutting.rs`), out of one length that is sold or of several. `least` says how many of the
//! longest bars no way of cutting could go below.
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;

use ifc::EntityId;
use serde_json::{json, Value as J};

use super::ifc_bar_lie::{Form, Grid, Lying};
use super::ifc_edit::{find_guid, guid};
use super::ifc_position::{mandrel, Position, Steelwork};
use super::ifc_rebar::Bars;
use super::ifc_report::r3;
use super::ifc_takeoff::{natural, Reader};
use super::*;
use crate::cutting::{cut_out, Cut};
use crate::refusal::Refusal;
use crate::solids::dot;

/// The longest bar that is sold, in metres, and how much more than the plan is bought, in per cent.
const STOCK: f64 = 11.7;
const SPARE: f64 = 5.0;
/// A knot takes so much wire of 1.2 mm, in metres.
const KNOT: f64 = 0.3;
const WIRE: f64 = 0.0012;
/// Chairs under the upper bars and spacers under the lower ones stand no further apart than a metre, spacers under thin bars
/// than fifty of their diameters.
const APART: f64 = 1.0;
const DIAMETERS: f64 = 50.0;

/// The class of a steel in the words of its name: `Steel А500С` is `A500C`; any other name stays.
pub(super) fn grade(steel: &str) -> String {
    let latin: String = steel.chars().map(|c| match c { 'А' | 'а' => 'A', 'В' | 'в' => 'B', 'С' | 'с' => 'C', 'Е' | 'е' => 'E', c => c }).collect();
    let class = |w: &&str| {
        let mut c = w.chars();
        let digits = w.chars().skip(1).take_while(char::is_ascii_digit).count();
        matches!(c.next(), Some('A' | 'B')) && (3..=4).contains(&digits) && w.chars().count() <= digits + 3
    };
    latin.split(|c: char| !c.is_alphanumeric()).find(class).map_or_else(|| steel.trim().to_string(), str::to_string)
}

/// The standard that a class of steel is sold by.
pub(super) fn standard(grade: &str) -> Option<&'static str> {
    match grade.get(..4)? {
        "A240" | "A400" | "A500" | "A600" | "A800" => Some("ГОСТ 34028-2016"),
        "B500" => Some("ГОСТ Р 52544-2006"),
        _ => None,
    }
}

/// The bars of one position that are asked about.
struct Row<'a> {
    p: &'a Position,
    count: usize,
    hosts: BTreeMap<EntityId, usize>,
    ids: Vec<EntityId>,
}

/// What is no bar of one kind: a mesh, a cage written as one body.
struct Other {
    id: EntityId,
    host: Option<EntityId>,
    steel: String,
    bars: Vec<Bars>,
}

struct Lists<'a> {
    rows: Vec<Row<'a>>,
    others: Vec<Other>,
}

/// A steel and a diameter in tenths of a millimetre.
type Kind = (String, i64);

fn kind(steel: Option<&str>, d: f64) -> Kind {
    (grade(steel.unwrap_or("")), (d * 1e4).round() as i64)
}

fn metres(k: &Kind) -> f64 {
    k.1 as f64 / 1e4
}

impl<'a> Lists<'a> {
    fn read(doc: &IfcDoc, r: &Reader, s: &'a Steelwork, v: &J) -> Result<Lists<'a>, ApiErr> {
        let mut only: Option<HashSet<EntityId>> = None;
        if let Some(list) = v.get("guids").and_then(J::as_array) {
            only = Some(list.iter().filter_map(J::as_str).map(|g| find_guid(&doc.model, g)).collect::<Result<_, _>>()?);
        }
        let storey = v.get("storey").and_then(J::as_str).filter(|s| !s.is_empty());
        let here = |id: EntityId| {
            let host = s.host.get(&id).copied();
            only.as_ref().is_none_or(|o| o.contains(&id) || host.is_some_and(|h| o.contains(&h)))
                && storey.is_none_or(|w| doc.storey_of(host.unwrap_or(id)).is_some_and(|x| guid(&doc.model, doc.schema, x).as_deref() == Some(w) || doc.name_of(x).as_deref() == Some(w)))
        };
        let mut rows = Vec::new();
        for p in &s.positions {
            let mut row = Row { p, count: 0, hosts: BTreeMap::new(), ids: Vec::new() };
            for id in p.of.iter().filter(|id| here(**id)) {
                let n = s.bars.get(id).copied().unwrap_or(1);
                row.count += n;
                row.ids.push(*id);
                if let Some(h) = s.host.get(id) {
                    *row.hosts.entry(*h).or_insert(0) += n;
                }
            }
            if row.count > 0 {
                rows.push(row);
            }
        }
        let rest = super::ifc_penetration::ids_of(r.m, r.schema, "IfcReinforcingElement").into_iter().filter(|id| !s.at.contains_key(id) && here(*id));
        let others = rest
            .map(|id| { let b = r.rebar(id); Other { id, host: s.host.get(&id).copied(), steel: grade(b.steel.as_deref().unwrap_or("")), bars: b.bars } })
            .filter(|o| !o.bars.is_empty())
            .collect();
        Ok(Lists { rows, others })
    }

    /// How much of every steel and diameter there is: bars and their length.
    fn steel(&self) -> BTreeMap<Kind, Bars> {
        let mut out: BTreeMap<Kind, Bars> = BTreeMap::new();
        let mut add = |k: Kind, count: usize, length: f64| {
            let b = out.entry(k).or_insert_with_key(|k| Bars { count: 0, diameter: metres(k), length: 0.0 });
            b.count += count;
            b.length += length;
        };
        for r in &self.rows {
            add(kind(r.p.steel.as_deref(), r.p.diameter), r.count, r.p.length * r.count as f64);
        }
        for o in &self.others {
            o.bars.iter().for_each(|b| add((o.steel.clone(), (b.diameter * 1e4).round() as i64), b.count, b.length));
        }
        out
    }
}

/// How the bars of one steel and diameter are cut.
struct Plan<'a> {
    kind: Kind,
    rows: Vec<&'a Row<'a>>,
    bars: Vec<Cut>,
    long: Vec<usize>,
    /// The length of all that is cut, in millimetres.
    used: i64,
}

impl Plan<'_> {
    fn waste(&self) -> f64 {
        let all: i64 = self.bars.iter().map(|b| b.stock).sum();
        if all > 0 { (all - self.used) as f64 / all as f64 } else { 0.0 }
    }

    /// Bars cut alike are one line of the plan.
    fn alike(&self) -> Vec<(usize, &Cut)> {
        let mut by: BTreeMap<&Cut, (usize, usize)> = BTreeMap::new();
        for (i, b) in self.bars.iter().enumerate() {
            by.entry(b).or_insert((i, 0)).1 += 1;
        }
        let mut out: Vec<(usize, usize, &Cut)> = by.into_iter().map(|(b, (i, n))| (i, n, b)).collect();
        out.sort_unstable_by_key(|x| x.0);
        out.into_iter().map(|x| (x.1, x.2)).collect()
    }
}

/// The lengths of the bars that are sold, in metres, the shorter first: `stock` is one of them or a list.
pub(super) fn stock_of(v: &J) -> Result<Vec<f64>, ApiErr> {
    let wrong = || ApiErr::from(Refusal::bad("param_bad_value", "\"stock\": the length of a bar as it is sold, 1 to 100 metres, or a list of up to 6 of them").param("stock"));
    let mut out: Vec<f64> = match v.get("stock") {
        None | Some(J::Null) => vec![STOCK],
        Some(J::Array(a)) if (1..=6).contains(&a.len()) => a.iter().map(J::as_f64).collect::<Option<_>>().ok_or_else(wrong)?,
        Some(x) => vec![x.as_f64().ok_or_else(wrong)?],
    };
    if out.iter().any(|x| !(1.0..=100.0).contains(x)) {
        return Err(wrong());
    }
    out.sort_by(f64::total_cmp);
    out.dedup();
    Ok(out)
}

fn whole(x: f64) -> i64 {
    (x * 1000.0).round() as i64
}

fn plans<'a>(rows: &'a [Row<'a>], stock: &[i64]) -> Vec<Plan<'a>> {
    let mut by: BTreeMap<Kind, Vec<&Row>> = BTreeMap::new();
    rows.iter().for_each(|r| by.entry(kind(r.p.steel.as_deref(), r.p.diameter)).or_default().push(r));
    by.into_iter()
        .map(|(kind, rows)| {
            let pieces: Vec<(i64, usize)> = rows.iter().map(|r| (whole(r.p.length), r.count)).collect();
            let (bars, long) = cut_out(&pieces, stock);
            let used = pieces.iter().enumerate().filter(|(i, _)| !long.contains(i)).map(|(_, p)| p.0 * p.1 as i64).sum();
            Plan { kind, rows, bars, long, used }
        })
        .collect()
}

/// Elements whose reinforcement is the same: one line of the schedule.
struct Alike {
    of: Vec<EntityId>,
    bars: Vec<(usize, usize)>,
    kind: Option<&'static str>,
    /// What is cast into one of them: which kind, and how many.
    cast: Vec<(usize, usize)>,
}

impl IfcDoc {
    fn knots(&self, l: &Lying, of: &HashSet<EntityId>) -> usize {
        knots(l).into_iter().filter(|(a, b)| of.contains(a) && of.contains(b)).count()
    }

    pub(crate) fn op_rebar_schedule(&self, v: &J, before: Option<&IfcDoc>) -> Result<J, ApiErr> {
        let r = Reader::new(&self.model, self.schema, false)?;
        let number = |key: &str, usual: f64, from: f64, to: f64, what: &str| match v.get(key) {
            None | Some(J::Null) => Ok(usual),
            Some(x) => x.as_f64().filter(|x| (from..=to).contains(x)).ok_or_else(|| ApiErr::from(Refusal::bad("param_bad_value", format!("\"{key}\": {what}, {from} to {to}")).param(key))),
        };
        let stock = stock_of(v)?;
        let spare = number("spare", SPARE, 0.0, 100.0, "how much more than the plan is bought, in per cent")?;
        let s = self.steelwork()?;
        let lists = Lists::read(self, &r, s, v)?;
        let steel = lists.steel();
        let name = |h: EntityId| self.name_of(h).unwrap_or_default();
        let g = |id: &EntityId| guid(&self.model, self.schema, *id);
        let mass = |b: &Bars| r3(b.mass());
        let kinds = |k: &Kind| {
            let mut o = json!({"diameter": metres(k)});
            if !k.0.is_empty() {
                o["steel"] = json!(k.0);
            }
            if let Some(s) = standard(&k.0) {
                o["standard"] = json!(s);
            }
            o
        };

        // the elements: those with the same bars are one line
        let mut of: BTreeMap<EntityId, Vec<(usize, usize)>> = BTreeMap::new();
        for (i, row) in lists.rows.iter().enumerate() {
            row.hosts.iter().for_each(|(h, n)| of.entry(*h).or_default().push((i, *n)));
        }
        let l = Lying::read(self, &r)?;
        // what is cast in, of the elements that are asked about
        let lang = v.get("lang").and_then(J::as_str).unwrap_or("ru");
        let (mut embeds, mut kinds_in) = self.embeds_of(&l.casts, lang);
        if !embeds.is_empty() {
            let only: Option<HashSet<EntityId>> = v.get("guids").and_then(J::as_array).map(|a| a.iter().filter_map(J::as_str).filter_map(|x| find_guid(&self.model, x).ok()).collect());
            let storey = v.get("storey").and_then(J::as_str).filter(|s| !s.is_empty());
            let on = |h: EntityId| storey.is_none_or(|w| self.storey_of(h).is_some_and(|x| guid(&self.model, self.schema, x).as_deref() == Some(w) || self.name_of(x).as_deref() == Some(w)));
            embeds.retain(|e| only.as_ref().is_none_or(|o| o.contains(&e.0.id) || e.0.host.is_some_and(|h| o.contains(&h))) && on(e.0.host.unwrap_or(e.0.id)));
            for (i, k) in kinds_in.iter_mut().enumerate() {
                k.count = embeds.iter().filter(|e| e.2 == i).count();
            }
        }
        let cast = |h: EntityId| -> Vec<(usize, usize)> {
            let mut n: BTreeMap<usize, usize> = BTreeMap::new();
            embeds.iter().filter(|e| e.0.host == Some(h)).for_each(|e| *n.entry(e.2).or_insert(0) += 1);
            n.into_iter().collect()
        };
        embeds.iter().filter_map(|e| e.0.host).for_each(|h| { of.entry(h).or_default(); });
        let mut alike: Vec<Alike> = Vec::new();
        for (h, bars) in of {
            let cast = cast(h);
            let kind = r.kind(h);
            let meshes = lists.others.iter().any(|o| o.host == Some(h));
            match alike.iter_mut().find(|a| !meshes && a.kind == kind && a.bars == bars && a.cast == cast) {
                Some(a) => a.of.push(h),
                None => alike.push(Alike { of: vec![h], bars, kind, cast }),
            }
        }
        for h in lists.others.iter().filter_map(|o| o.host).collect::<BTreeSet<_>>() {
            if !alike.iter().any(|a| a.of.contains(&h)) {
                alike.push(Alike { of: vec![h], bars: Vec::new(), kind: r.kind(h), cast: cast(h) });
            }
        }
        alike.sort_by_cached_key(|a| (super::ifc_takeoff::KINDS.iter().position(|k| Some(*k) == a.kind), natural(&name(a.of[0])), a.of[0]));
        let mut inside: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
        let ids = lists.rows.iter().flat_map(|x| x.ids.iter().copied()).chain(lists.others.iter().map(|o| o.id));
        ids.filter_map(|id| Some((*s.host.get(&id)?, id))).for_each(|(h, id)| inside.entry(h).or_default().push(id));
        let elements: Vec<J> = alike
            .iter()
            .map(|a| {
                let mut by: BTreeMap<Kind, f64> = BTreeMap::new();
                for (i, n) in &a.bars {
                    let p = lists.rows[*i].p;
                    *by.entry(kind(p.steel.as_deref(), p.diameter)).or_insert(0.0) += Bars { count: *n, diameter: p.diameter, length: p.length * *n as f64 }.mass();
                }
                for o in lists.others.iter().filter(|o| o.host == Some(a.of[0])) {
                    o.bars.iter().for_each(|b| *by.entry((o.steel.clone(), (b.diameter * 1e4).round() as i64)).or_insert(0.0) += b.mass());
                }
                let mut names: Vec<String> = a.of.iter().map(|h| name(*h)).filter(|n| !n.is_empty()).collect();
                names.sort_by_cached_key(|n| natural(n));
                names.dedup();
                let class = self.model.get(a.of[0]).map(|e| self.class_name(&e.type_name));
                let storeys: BTreeSet<String> = a.of.iter().filter_map(|h| self.storey_of(*h)).filter_map(|s| self.name_of(s)).collect();
                let mut o = json!({
                    "names": names, "class": class, "kind": a.kind, "count": a.of.len(), "storeys": storeys, "guids": a.of.iter().filter_map(g).collect::<Vec<_>>(),
                    "bars": a.of.iter().filter_map(|h| inside.get(h)).flatten().filter_map(g).collect::<Vec<_>>(),
                    "positions": a.bars.iter().map(|(i, n)| json!({"mark": lists.rows[*i].p.mark, "count": n})).collect::<Vec<_>>(),
                    "by": by.iter().map(|(k, kg)| { let mut o = kinds(k); o["mass"] = json!(r3(*kg)); o }).collect::<Vec<_>>(),
                    "mass": r3(by.values().sum()),
                });
                if !a.cast.is_empty() {
                    o["embeds"] = json!(a.cast.iter().map(|(k, n)| json!({"mark": kinds_in[*k].mark, "count": n})).collect::<Vec<_>>());
                }
                o
            })
            .collect();

        let stock_mm: Vec<i64> = stock.iter().map(|x| whole(*x)).collect();
        let longest = stock_mm.last().copied().unwrap_or(1) as f64;
        let plans = plans(&lists.rows, &stock_mm);
        let more = |n: usize| (n as f64 * (1.0 + spare / 100.0) - 1e-9).ceil() as usize;
        let mut buy = Vec::new();
        let cutting: Vec<J> = plans
            .iter()
            .map(|p| {
                // of pieces longer than a bar as many whole ones as they need are bought, of the longest
                let long: usize = p.long.iter().map(|i| p.rows[*i].count * (whole(p.rows[*i].p.length) as f64 / longest).ceil() as usize).sum();
                for (mm, m) in stock_mm.iter().zip(&stock) {
                    let n = more(p.bars.iter().filter(|b| b.stock == *mm).count() + if *mm as f64 == longest { long } else { 0 });
                    if n > 0 {
                        let whole_bars = Bars { count: n, diameter: metres(&p.kind), length: n as f64 * m };
                        let mut b = kinds(&p.kind);
                        (b["stock"], b["count"], b["length"], b["mass"]) = (json!(m), json!(n), json!(r3(whole_bars.length)), json!(mass(&whole_bars)));
                        buy.push(b);
                    }
                }
                let mut o = kinds(&p.kind);
                o["bars"] = json!(p.bars.len());
                o["least"] = json!((p.used as f64 / longest - 1e-9).ceil() as usize);
                o["used"] = json!(p.used as f64 / 1000.0);
                o["waste"] = json!((p.waste() * 1000.0).round() / 10.0);
                o["plans"] = json!(p.alike().iter().map(|(n, c)| json!({
                    "times": n, "stock": c.stock as f64 / 1000.0, "rest": c.rest,
                    "pieces": c.pieces.iter().map(|(i, n)| json!({"mark": p.rows[*i].p.mark, "length": whole(p.rows[*i].p.length), "count": n})).collect::<Vec<_>>(),
                })).collect::<Vec<_>>());
                o["too_long"] = json!(p.long.iter().map(|i| json!({"mark": p.rows[*i].p.mark, "length": whole(p.rows[*i].p.length), "count": p.rows[*i].count})).collect::<Vec<_>>());
                o
            })
            .collect();

        // wire, chairs and spacers by where the bars really lie
        let ids: HashSet<EntityId> = lists.rows.iter().flat_map(|x| x.ids.iter().copied()).collect();
        let knots = self.knots(&l, &ids);
        let wire = Bars { count: knots, diameter: WIRE, length: knots as f64 * KNOT };
        let (chairs, spacers) = propped(&l, &ids);

        let all: f64 = steel.values().map(Bars::mass).sum();
        let mut out = json!({
            "count": steel.values().map(|b| b.count).sum::<usize>(), "mass": r3(all), "stock": if let [one] = stock[..] { json!(one) } else { json!(stock) }, "spare": spare,
            "positions": lists.rows.iter().map(|x| {
                let mut o = x.p.json();
                let one = Bars { count: 1, diameter: x.p.diameter, length: x.p.length };
                let every = Bars { count: x.count, diameter: x.p.diameter, length: x.p.length * x.count as f64 };
                (o["count"], o["total"], o["mass"], o["mass_each"]) = (json!(x.count), json!(r3(every.length)), json!(mass(&every)), json!(mass(&one)));
                if let Some(s) = &x.p.steel { o["grade"] = json!(grade(s)); }
                o["guids"] = json!(x.ids.iter().filter_map(g).collect::<Vec<_>>());
                o
            }).collect::<Vec<_>>(),
            "others": lists.others.iter().map(|o| json!({
                "guid": g(&o.id), "name": self.name_of(o.id), "class": self.model.get(o.id).map(|e| self.class_name(&e.type_name)), "steel": o.steel,
                "bars": o.bars.iter().map(|b| json!({"diameter": r3(b.diameter), "count": b.count, "length": r3(b.length), "mass": mass(b)})).collect::<Vec<_>>(), "mass": r3(o.bars.iter().map(Bars::mass).sum()),
            })).collect::<Vec<_>>(),
            "steel": steel.iter().map(|(k, b)| { let mut o = kinds(k); (o["count"], o["length"], o["mass"]) = (json!(b.count), json!(r3(b.length)), json!(mass(b))); o }).collect::<Vec<_>>(),
            "elements": elements,
            "cutting": cutting,
            "buy": {"bars": buy, "wire": {"knots": knots, "diameter": WIRE, "length": r3(wire.length), "mass": r3(wire.mass()), "per_knot": KNOT}, "chairs": chairs, "spacers": spacers},
            "numbered": lists.rows.iter().all(|x| x.p.given),
        });
        if !embeds.is_empty() {
            let mut told = crate::sheet::embeds::told(&crate::sheet::embeds::Embeds { kinds: kinds_in, spots: Vec::new() }, "", lang);
            for (i, k) in told.as_array_mut().into_iter().flatten().enumerate() {
                k["guids"] = json!(embeds.iter().filter(|e| e.2 == i).map(|e| e.0.guid.as_str()).collect::<Vec<_>>());
                k["mass"] = json!(r3(k["mass"].as_f64().unwrap_or(0.0)));
                k["mass_each"] = json!(r3(k["mass_each"].as_f64().unwrap_or(0.0)));
            }
            if let Some(a) = told.as_array_mut() {
                a.retain(|k| k["count"] != 0);
            }
            out["embeds"] = told;
        }
        if let Some(old) = before {
            let old_r = Reader::new(&old.model, old.schema, false)?;
            let mut scope = v.clone();
            if let Some(o) = scope.as_object_mut() {
                o.remove("guids");
            }
            let was = Lists::read(old, &old_r, old.steelwork()?, &scope)?;
            out["changes"] = changes(&was, &lists);
        }
        match v.get("format").and_then(J::as_str).unwrap_or("json") {
            "json" => {}
            "bvbs" => {
                let title = v.get("title").and_then(J::as_str).unwrap_or("");
                let (text, left) = bvbs(&lists, title);
                return Ok(json!({"format": "bvbs", "text": text, "left_out": left}));
            }
            "dxf" => {
                let lang = v.get("lang").and_then(J::as_str).unwrap_or("ru");
                let (text, info) = crate::bar_sheet::dxf(&out, lang).map_err(|e| err("edit_failed", e))?;
                return Ok(json!({"format": "dxf", "text": text, "sheets": info}));
            }
            other => return Err(Refusal::bad("param_bad_value", format!("\"format\": {other:?} is none of json, dxf, bvbs")).param("format").into()),
        }
        Ok(out)
    }
}

/// The pairs of bars that are tied where they cross.
pub(super) fn knots(l: &Lying) -> Vec<(EntityId, EntityId)> {
    let near = |a: f64, b: f64| (a - b).abs() < 0.002;
    let pairs = Grid::of(&l.rods).pairs(&l.rods);
    pairs.iter().map(|((i, j), p)| (&l.rods[*i as usize], &l.rods[*j as usize], p.apart))
        .filter(|(a, b, apart)| near(*apart, a.r + b.r) && (a.tie() || b.tie() || dot(a.along, b.along).abs() < 0.9))
        .map(|(a, b, _)| (a.id, b.id)).collect()
}

/// How many chairs hold the upper bars of the slabs, and how many spacers keep the bars off the formwork.
pub(super) fn propped(l: &Lying, ids: &HashSet<EntityId>) -> (usize, usize) {
    let (mut chairs, mut spacers) = (0.0, 0.0);
    // a whole number that came out a hair larger is that number
    let up = |x: f64| (x - 1e-6).ceil();
    let mut by: BTreeMap<EntityId, Vec<usize>> = BTreeMap::new();
    l.rods.iter().enumerate().filter(|(_, r)| ids.contains(&r.id)).filter_map(|(i, r)| Some((r.host?, i))).for_each(|(h, i)| by.entry(h).or_default().push(i));
    for (h, rods) in by {
        let Some(c) = l.cast.get(&h).map(|i| &l.casts[*i]) else { continue };
        let main = || rods.iter().map(|i| &l.rods[*i]).filter(|r| !r.tie());
        let run = main().max_by(|a, b| a.long.total_cmp(&b.long)).map(|r| r.along);
        let thin = main().map(|r| 2.0 * r.r).fold(f64::INFINITY, f64::min);
        match super::ifc_drawings::lies(c, run) {
            Form::Plate(n, thick) => {
                let step = (DIAMETERS * thin).min(APART);
                let area = c.volume / thick.max(1e-6);
                if n[2].abs() > 0.5 {
                    if main().any(|r| r.face == "upper") {
                        chairs += up(area / (APART * APART));
                    }
                    spacers += up(area / (step * step));
                } else {
                    spacers += 2.0 * up(area / (step * step));
                }
            }
            // two below and one at each side, along the beam; round a column four
            Form::Line(u) => { let (a, b) = c.span(u); spacers += 4.0 * (up((b - a) / APART) + 1.0); }
            Form::Post => spacers += 4.0 * (up((c.solid.cube.hi[2] - c.solid.cube.lo[2]) / APART) + 1.0),
            // a net on the ground stands on four at least, and so does the one over it
            Form::Block => {
                let step = (DIAMETERS * thin).min(APART);
                // of a stair the plate under its treads
                let area = match main().filter(|r| r.along[2].abs() > 0.1 && r.along[2].abs() < 0.95).max_by(|a, b| a.long.total_cmp(&b.long)).filter(|_| c.kind == "stair") {
                    Some(r) => { let l = r.along; let (a, b) = c.span([-l[1], l[0], 0.0]); r.long * (b - a) / (l[0] * l[0] + l[1] * l[1]).sqrt() }
                    None => c.volume / (c.solid.cube.hi[2] - c.solid.cube.lo[2]).max(1e-6),
                };
                if main().any(|r| r.face == "upper") {
                    chairs += up(area / (APART * APART)).max(4.0);
                }
                spacers += up(area / (step * step)).max(4.0);
            }
        }
    }
    (chairs as usize, spacers as usize)
}

/// What is another in the schedule than it was: bars alike are found by their shape, the others by their number.
fn changes(was: &Lists, is: &Lists) -> J {
    let row = |r: &Row| json!({"diameter": r.p.diameter, "steel": r.p.steel, "form": r.p.shape.as_ref().map(|s| s.form()), "length": r3(r.p.length), "count": r.count});
    let same = |a: &Row, b: &Row| {
        kind(a.p.steel.as_deref(), a.p.diameter) == kind(b.p.steel.as_deref(), b.p.diameter) && whole(a.p.length) == whole(b.p.length) && a.p.shape.as_ref().map(|s| s.key()) == b.p.shape.as_ref().map(|s| s.key())
    };
    let mut left: Vec<&Row> = was.rows.iter().collect();
    let mut positions = Vec::new();
    let mut fresh: Vec<&Row> = Vec::new();
    for r in &is.rows {
        match left.iter().position(|o| same(o, r) && o.p.mark == r.p.mark).or_else(|| left.iter().position(|o| same(o, r))) {
            Some(i) => {
                let o = left.remove(i);
                if o.count != r.count {
                    positions.push(json!({"change": "count", "mark": r.p.mark, "was": row(o), "now": row(r)}));
                }
            }
            None => fresh.push(r),
        }
    }
    for r in fresh {
        match left.iter().position(|o| o.p.mark == r.p.mark && o.p.given && r.p.given) {
            Some(i) => positions.push(json!({"change": "shape", "mark": r.p.mark, "was": row(left.remove(i)), "now": row(r)})),
            None => positions.push(json!({"change": "added", "mark": r.p.mark, "now": row(r)})),
        }
    }
    positions.extend(left.iter().map(|o| json!({"change": "removed", "mark": o.p.mark, "was": row(o)})));
    let (a, b) = (was.steel(), is.steel());
    let kinds: BTreeSet<&Kind> = a.keys().chain(b.keys()).collect();
    let kg = |x: &BTreeMap<Kind, Bars>, k: &Kind| x.get(k).map_or(0.0, |b| r3(b.mass()));
    let steel: Vec<J> = kinds.into_iter().filter(|k| (kg(&a, k) - kg(&b, k)).abs() > 0.0005).map(|k| json!({"steel": k.0, "diameter": metres(k), "was": kg(&a, k), "now": kg(&b, k)})).collect();
    json!({"positions": positions, "steel": steel})
}

/// The positions for a bending machine (BVBS 3.1, records BF2D): one line for each, and the marks of those that do not lie in
/// one plane or have bends of different radii.
fn bvbs(l: &Lists, title: &str) -> (String, Vec<String>) {
    let plain = |s: &str| s.chars().map(|c| if c.is_ascii_graphic() && c != '@' { c } else { '_' }).collect::<String>();
    let mut out = String::new();
    let mut left = Vec::new();
    for r in &l.rows {
        let d = r.p.diameter;
        let Some(s) = &r.p.shape else { left.push(r.p.mark.clone()); continue };
        let inner: Vec<f64> = s.bends.iter().filter(|b| b.radius > 1e-6).map(|b| b.radius - d / 2.0).collect();
        let flat = s.bends.iter().skip(1).all(|b| b.twist.abs() < 0.03 || (b.twist.abs() - std::f64::consts::PI).abs() < 0.03);
        let round = inner.iter().any(|x| (x - inner[0]).abs() > 0.001);
        if !flat || round || s.form() == "ring" {
            left.push(r.p.mark.clone());
            continue;
        }
        let bend = inner.first().copied().unwrap_or_else(|| mandrel(d, r.p.steel.as_deref()));
        let sides: Vec<i64> = s.outside().into_iter().map(whole).collect();
        let mut line = format!(
            "BF2D@Hj{}@r1@i@p{}@l{}@n{}@e{:.3}@d{}@g{}@s{}@v@G",
            plain(title), plain(&r.p.mark), sides.iter().sum::<i64>(), r.count, Bars { count: 1, diameter: d, length: r.p.length }.mass(), number(d * 1000.0), plain(&grade(r.p.steel.as_deref().unwrap_or(""))), if s.bends.is_empty() { 0 } else { whole(2.0 * bend) },
        );
        let mut way = 1.0;
        for (i, l) in sides.iter().enumerate() {
            let turn = s.bends.get(i).map_or(0.0, |b| {
                if i > 0 && b.twist.abs() > 1.0 {
                    way = -way;
                }
                way * b.angle.to_degrees()
            });
            let _ = write!(line, "l{l}@w{}@", number((turn * 10.0).round() / 10.0));
        }
        line.push('C');
        let sum: u32 = line.bytes().map(u32::from).sum();
        let _ = write!(line, "{}@\r\n", 96 - sum % 32);
        out.push_str(&line);
    }
    (out, left)
}

fn number(x: f64) -> String {
    let s = format!("{x:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steel_is_told_by_its_class() {
        assert_eq!(["Steel А500С", "A240", "В500С", "S235JR", " B 500 B "].map(grade), ["A500C", "A240", "B500C", "S235JR", "B 500 B"]);
        assert_eq!((standard("A500C"), standard("B500C"), standard("S235JR")), (Some("ГОСТ 34028-2016"), Some("ГОСТ Р 52544-2006"), None));
    }
}
