// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `clash {with?, kinds?, tolerance?, clearance?, storey?, moves?, reach?, limit?}`: where pipes, ducts and cable trays
//! run into what is built, in one model or between two (`with`: the second file).
//!
//! | kind | what it is about |
//! | --- | --- |
//! | `structure` | a run against a beam, a column, a member, a plate, a footing, a pile |
//! | `walls` | a run against a wall or a slab that has no opening for it |
//! | `runs` | a run against a run that it is not joined to |
//! | `other` | a run against a door, a window, a stair, a railing |
//!
//! What the usual list of such a check is filled with is left out:
//!
//! - Bodies that only touch. The tolerance is a way out, not a depth: when a shift of `tolerance` (5 mm) in one of the ways
//!   that the bodies look parts them, they lie side by side. A pipe through a web of 6 mm is through it, whatever the
//!   tolerance.
//! - A wall with an opening is taken with the opening cut out.
//! - A pipe and its fitting, two ducts that meet end to end, a pipe and its insulation are one run.
//!
//! One straight run that passes several beams is one edit for a person, so the findings are put together in `groups`, each
//! with the shifts (`moves`) that free the whole run: down, up and to both sides, tried against everything that is around
//! it, with `gap` left. A slab, a ceiling and a wall that the run goes along stop a shift; a wall that it goes through
//! needs a new opening.
//!
//! Of two runs that meet one yields, and the shifts are its own: a pipe that drains by its slope yields to nobody, a duct
//! to it alone, a pipe under pressure to both, a tray or a cable to all of them; of two alike the thinner one.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;

use ifc::EntityId;
use serde_json::{json, Value as J};

use super::ifc_edit::is_a;
use super::ifc_mep::{attr_ref, attr_refs, name_of, owner_of_port, systems_of};
use super::ifc_penetration::{ids_of, Size};
use super::ifc_takeoff::Reader;
use super::*;
use crate::refusal::Refusal;
use crate::render_scene::{Draw, Info};
use crate::solids::{self, add, along, cross, dot, facings, mul, sub, unit, Contact, Cube, Solid, Tri, P};

const TOLERANCE: f64 = 0.005;
const LIMIT: usize = 1000;
/// How far a shift is looked for, and what is left between the run and what it goes past.
const REACH: f64 = 1.0;
const GAP: f64 = 0.02;
/// Shifts are told in steps that somebody can build to.
const STEP: f64 = 0.01;
/// Two pieces belong to one straight run when their middle lines are this near.
const IN_LINE: f64 = 0.01;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Run,
    Structure,
    Wall,
    Slab,
    Other,
    /// It only stops a shift: a ceiling.
    Stop,
}

impl Role {
    fn kind(self) -> &'static str {
        match self {
            Role::Run => "runs",
            Role::Structure => "structure",
            Role::Wall | Role::Slab => "walls",
            Role::Other | Role::Stop => "other",
        }
    }
}

struct Body<'a> {
    /// 0: the open model; 1: the second one.
    file: usize,
    id: EntityId,
    info: &'a Info,
    role: Role,
    draw: &'a Draw,
    cube: Cube,
    solid: OnceLock<Solid>,
    bar: OnceLock<Option<Bar>>,
}

/// A body that runs along a line: its frame, and how far it reaches along each axis of it.
#[derive(Clone, Copy, Debug)]
struct Bar {
    dir: P,
    /// Level, across the bar.
    side: P,
    /// As near to straight up as the bar lets it be.
    up: P,
    lo: P,
    hi: P,
}

impl Bar {
    fn of(s: &Solid) -> Option<Bar> {
        let dir = along(&s.tris)?;
        // one way for all bars that lie alike
        let dir = if dir[0] + dir[1] * 0.99 + dir[2] * 0.98 < 0.0 { mul(dir, -1.0) } else { dir };
        let side = if dir[2].abs() > 0.99 {
            // it stands: its faces say how it is turned
            facings(&s.tris, 8).into_iter().find(|n| dot(*n, dir).abs() < 0.1).unwrap_or([1.0, 0.0, 0.0])
        } else {
            cross([0.0, 0.0, 1.0], dir)
        };
        let up = unit(cross(dir, side))?;
        let side = cross(up, dir);
        let [mut lo, mut hi] = [[0.0; 3]; 2];
        for (k, d) in [dir, side, up].into_iter().enumerate() {
            (lo[k], hi[k]) = solids::reach_of(&s.tris, d);
        }
        Some(Bar { dir, side, up, lo, hi })
    }

    fn size(&self, k: usize) -> f64 {
        self.hi[k] - self.lo[k]
    }

    fn length(&self) -> f64 {
        self.size(0)
    }

    fn thick(&self) -> f64 {
        self.size(1).max(self.size(2))
    }

    /// The middle line at `t` along the bar.
    fn at(&self, t: f64) -> P {
        add(mul(self.dir, t), add(mul(self.side, (self.lo[1] + self.hi[1]) / 2.0), mul(self.up, (self.lo[2] + self.hi[2]) / 2.0)))
    }

    /// How far a point is from the nearer end, along the bar; below zero: past it.
    fn off_end(&self, p: P) -> f64 {
        let t = dot(p, self.dir);
        (t - self.lo[0]).min(self.hi[0] - t)
    }
}

impl Body<'_> {
    fn solid(&self) -> &Solid {
        self.solid.get_or_init(|| {
            let d = self.draw;
            let p = |k: usize| d.world_vertex(d.idx[k] as usize);
            let tris: Vec<Tri> = (0..d.idx.len() / 3).map(|t| [p(3 * t), p(3 * t + 1), p(3 * t + 2)]).collect();
            Solid { closed: d.closed || solids::watertight(&tris), tris, cube: self.cube }
        })
    }

    fn bar(&self) -> Option<&Bar> {
        self.bar.get_or_init(|| Bar::of(self.solid())).as_ref()
    }

    /// A straight piece of a run, not a fitting and not equipment.
    fn straight(&self) -> bool {
        self.role == Role::Run && !self.info.class.contains("Fitting") && !self.info.class.contains("Terminal") && (self.info.class.contains("Segment") || self.info.class.contains("Proxy"))
    }
}

/// How the runs of a model hang together.
#[derive(Default)]
struct Net {
    /// Joined through their ports, or by a relation of their own.
    mates: HashMap<EntityId, HashSet<EntityId>>,
    systems: HashMap<EntityId, Vec<EntityId>>,
}

impl Net {
    fn of(doc: &IfcDoc) -> Net {
        let (m, schema) = (&doc.model, doc.schema);
        let mut n = Net::default();
        let mut join = |a: Option<EntityId>, b: Option<EntityId>| {
            if let (Some(a), Some(b)) = (a, b) {
                n.mates.entry(a).or_default().insert(b);
                n.mates.entry(b).or_default().insert(a);
            }
        };
        for rel in ids_of(m, schema, "IfcRelConnectsPorts") {
            let owner = |k: &str| attr_ref(m, schema, rel, k).and_then(|p| owner_of_port(m, schema, p));
            join(owner("RelatingPort"), owner("RelatedPort"));
        }
        for rel in ids_of(m, schema, "IfcRelConnectsElements") {
            join(attr_ref(m, schema, rel, "RelatingElement"), attr_ref(m, schema, rel, "RelatedElement"));
        }
        // the insulation of a pipe belongs to it
        for rel in ids_of(m, schema, "IfcRelCoversBldgElements") {
            let on = attr_ref(m, schema, rel, "RelatingBuildingElement");
            attr_refs(m, schema, rel, "RelatedCoverings").into_iter().for_each(|c| join(on, Some(c)));
        }
        n
    }
}

struct Model2<'a> {
    doc: &'a IfcDoc,
    net: Net,
    /// Which class it has runs of; without any its proxies may be the runs (pipes of a utility model).
    proxies: bool,
    left_out: BTreeMap<&'static str, usize>,
}

const RUNS: &[&str] = &["IfcDistributionElement", "IfcElectricalElement", "IfcEquipmentElement"];
const STRUCTURE: &[&str] = &["IfcBeam", "IfcColumn", "IfcMember", "IfcPlate", "IfcFooting", "IfcPile", "IfcDeepFoundation", "IfcBearing"];

/// Whether a model holds both runs and a structure: without, no body needs to be built to know that nothing clashes.
pub(crate) fn both_in(doc: &IfcDoc) -> bool {
    let holds = |all: &[&str]| all.iter().any(|c| doc.schema.entity(c).is_some() && !ids_of(&doc.model, doc.schema, c).is_empty());
    holds(RUNS) && holds(STRUCTURE)
}

fn role_of(doc: &IfcDoc, i: &Info, proxies: bool) -> Option<Role> {
    let is = |c: &str| doc.schema.entity(c).is_some() && doc.schema.is_a(&i.class, c);
    let any = |all: &[&str]| all.iter().any(|c| is(c));
    if any(RUNS) {
        return Some(Role::Run);
    }
    let part_of_curtain = || {
        let rels = super::ifc_edit::relations_of(&doc.model, doc.schema, EntityId(i.entity), "IfcRelAggregates", "RelatedObjects").unwrap_or_default();
        rels.into_iter().filter_map(|r| attr_ref(&doc.model, doc.schema, r, "RelatingObject")).any(|w| is_a(&doc.model, doc.schema, w, "IfcCurtainWall"))
    };
    if any(&["IfcMember", "IfcPlate"]) && part_of_curtain() {
        return Some(Role::Wall);
    }
    if any(STRUCTURE) {
        return Some(Role::Structure);
    }
    if any(&["IfcWall", "IfcCurtainWall"]) {
        return Some(Role::Wall);
    }
    if any(&["IfcSlab", "IfcRoof"]) {
        return Some(Role::Slab);
    }
    if any(&["IfcDoor", "IfcWindow", "IfcStair", "IfcStairFlight", "IfcRamp", "IfcRampFlight", "IfcRailing"]) {
        return Some(Role::Other);
    }
    if is("IfcCovering") {
        let rels = super::ifc_edit::relations_of(&doc.model, doc.schema, EntityId(i.entity), "IfcRelCoversBldgElements", "RelatedCoverings").unwrap_or_default();
        let on_run = rels.into_iter().filter_map(|r| attr_ref(&doc.model, doc.schema, r, "RelatingBuildingElement")).any(|e| is_a(&doc.model, doc.schema, e, "IfcDistributionElement"));
        return Some(if on_run { Role::Run } else { Role::Stop });
    }
    (proxies && is("IfcBuildingElementProxy")).then_some(Role::Run)
}

/// One run into one body.
struct Hit {
    a: usize,
    b: usize,
    kind: &'static str,
    at: P,
    cube: Cube,
    /// One body is inside the other.
    inside: bool,
    /// Not a clash: nearer than the clearance that was asked for.
    near: Option<f64>,
}

struct Ask {
    tolerance: f64,
    clearance: f64,
    kinds: HashSet<String>,
}

/// Whether two runs belong together: joined, or of one system (or of none that is known) with an end at the other.
fn one_run(models: &[Model2], a: &Body, b: &Body, at: P) -> bool {
    if a.file != b.file {
        return false;
    }
    let net = &models[a.file].net;
    if net.mates.get(&a.id).is_some_and(|m| m.contains(&b.id)) {
        return true;
    }
    let of = |x: &Body| net.systems.get(&x.id).cloned().unwrap_or_default();
    let (sa, sb) = (of(a), of(b));
    if !sa.is_empty() && !sb.is_empty() && !sa.iter().any(|s| sb.contains(s)) {
        return false;
    }
    // a fitting, a valve, a terminal is met wherever it is; a straight piece at its ends
    [a, b].iter().any(|x| !x.straight() || x.bar().is_none_or(|bar| bar.off_end(at) < bar.thick().max(0.05)))
}

fn meet(models: &[Model2], bodies: &[Body], a: usize, b: usize, ask: &Ask) -> Option<Hit> {
    let (x, y) = (&bodies[a], &bodies[b]);
    let (sa, sb) = (x.solid(), y.solid());
    let kind = y.role.kind();
    let found: Option<(Contact, bool)> = match solids::contact(sa, sb) {
        Some(c) => Some((c, false)),
        None if solids::holds(sa, sb, [0.0; 3]) => {
            let shared = Cube { lo: [0, 1, 2].map(|k| sa.cube.lo[k].max(sb.cube.lo[k])), hi: [0, 1, 2].map(|k| sa.cube.hi[k].min(sb.cube.hi[k])) };
            Some((Contact { at: shared.middle(), cube: shared }, true))
        }
        None => None,
    };
    if let Some((c, inside)) = found {
        if y.role == Role::Run && one_run(models, x, y, c.at) {
            return None;
        }
        if !inside {
            let around = c.cube.grown(0.02);
            let mut ways: Vec<P> = Vec::new();
            for d in facings(&solids::within(sa, &around), 6).into_iter().chain(facings(&solids::within(sb, &around), 6)).chain([[0.0, 0.0, 1.0]]) {
                if !ways.iter().any(|w| dot(*w, d).abs() > 0.9962) {
                    ways.push(d);
                }
            }
            let ways: Vec<P> = ways.iter().flat_map(|d| [*d, mul(*d, -1.0)]).collect();
            if solids::only_touch(sa, sb, &ways, ask.tolerance) {
                return (ask.clearance > 0.0).then_some(Hit { a, b, kind, at: c.at, cube: c.cube, inside, near: Some(0.0) });
            }
        }
        return Some(Hit { a, b, kind, at: c.at, cube: c.cube, inside, near: None });
    }
    if ask.clearance > 0.0 {
        let (d, p, q) = solids::gap(sa, sb, ask.clearance)?;
        let at = mul(add(p, q), 0.5);
        if y.role == Role::Run && one_run(models, x, y, at) {
            return None;
        }
        return Some(Hit { a, b, kind, at, cube: Cube::of([p, q]), inside: false, near: Some(d) });
    }
    None
}

/// The pairs whose boxes meet, the runs first.
fn candidates(bodies: &[Body], ask: &Ask) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..bodies.len()).filter(|i| bodies[*i].role != Role::Stop).collect();
    order.sort_by(|a, b| bodies[*a].cube.lo[0].total_cmp(&bodies[*b].cube.lo[0]));
    let mut open: Vec<usize> = Vec::new();
    let mut out = Vec::new();
    for i in order {
        let c = bodies[i].cube.grown(ask.clearance);
        open.retain(|j| bodies[*j].cube.hi[0] >= c.lo[0]);
        for j in &open {
            let (x, y) = (&bodies[i], &bodies[*j]);
            let pair = match (x.role == Role::Run, y.role == Role::Run) {
                (true, true) => (i.min(*j), i.max(*j)),
                (true, false) => (i, *j),
                (false, true) => (*j, i),
                _ => continue,
            };
            if ask.kinds.contains(bodies[pair.1].role.kind()) && c.meets(&y.cube) {
                out.push(pair);
            }
        }
        open.push(i);
    }
    out.sort_unstable();
    out
}

/// Runs `f` over `n` things on the cores that there are; the answers in their order.
fn on_all_cores<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let cores = std::thread::available_parallelism().map_or(1, |x| x.get()).clamp(1, 8);
    if n < 32 || cores == 1 {
        return (0..n).map(f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut all: Vec<(usize, T)> = std::thread::scope(|s| {
        let work = || {
            let mut own = Vec::new();
            loop {
                let from = next.fetch_add(16, std::sync::atomic::Ordering::Relaxed);
                if from >= n {
                    return own;
                }
                own.extend((from..(from + 16).min(n)).map(|i| (i, f(i))));
            }
        };
        let hands: Vec<_> = (0..cores).map(|_| s.spawn(work)).collect();
        hands.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

/// Whether two pieces of a run are joined where their boxes meet.
fn joined(models: &[Model2], a: &Body, b: &Body) -> bool {
    // where the ports of both say what they are joined to, what is only near is a stranger
    let mates = |x: &Body| models[x.file].net.mates.get(&x.id);
    if a.file == b.file && mates(a).zip(mates(b)).is_some_and(|(m, _)| !m.contains(&b.id)) {
        return false;
    }
    let c = a.cube.grown(0.02);
    let shared = Cube { lo: [0, 1, 2].map(|k| c.lo[k].max(b.cube.lo[k])), hi: [0, 1, 2].map(|k| c.hi[k].min(b.cube.hi[k])) };
    c.meets(&b.cube) && one_run(models, a, b, shared.middle())
}

/// How little a run yields: 0, a drain, which has its slope to keep; 1, a duct; 2, a pipe under pressure; 3, a tray or a
/// cable.
fn rank(models: &[Model2], b: &Body) -> u8 {
    let d = models[b.file].doc;
    let is = |c: &str| d.schema.entity(c).is_some() && d.schema.is_a(&b.info.class, c);
    if ["IfcCableCarrierSegment", "IfcCableCarrierFitting", "IfcCableSegment", "IfcCableFitting"].iter().any(|c| is(c)) {
        return 3;
    }
    if ["IfcDuctSegment", "IfcDuctFitting"].iter().any(|c| is(c)) {
        return 1;
    }
    let systems = models[b.file].net.systems.get(&b.id).map(Vec::as_slice).unwrap_or_default();
    let drains = |s: EntityId| {
        let kind = super::ifc_mep::attr_enum(&d.model, d.schema, s, "PredefinedType").unwrap_or_default();
        let name = name_of(&d.model, d.schema, s).unwrap_or_default().to_lowercase();
        ["SEWAGE", "DRAINAGE", "WASTEWATER", "STORMWATER", "RAINWATER"].contains(&kind.as_str())
            || (kind.is_empty() || kind == "NOTDEFINED") && ["sanitary", "sewer", "sewage", "drain", "waste", "канализ", "дренаж", "слив", "排水", "污水", "drenaje"].iter().any(|w| name.contains(w))
    };
    if systems.iter().any(|s| drains(*s)) { 0 } else { 2 }
}

/// Whether the run `a` stays where it is and `b` yields to it.
fn stays(models: &[Model2], a: &Body, b: &Body) -> bool {
    let (x, y) = (rank(models, a), rank(models, b));
    let thick = |b: &Body| b.bar().map_or(0.0, |c| c.size(1).max(c.size(2)));
    x < y || x == y && thick(a) > thick(b) + 0.005
}

/// The pieces that lie in one line with others of their size, as one run each, with the fittings that they are joined by.
fn straight_runs(models: &[Model2], bodies: &[Body], runs: &BTreeSet<usize>) -> Vec<Vec<usize>> {
    let mut out: Vec<Vec<usize>> = Vec::new();
    for i in runs {
        let mine = bodies[*i].straight().then(|| bodies[*i].bar()).flatten();
        let home = mine.and_then(|a| {
            out.iter().position(|g| {
                let first = &bodies[g[0]];
                first.file == bodies[*i].file && first.straight() && first.bar().is_some_and(|b| {
                    let off = sub(a.at((a.lo[0] + a.hi[0]) / 2.0), b.at((b.lo[0] + b.hi[0]) / 2.0));
                    dot(a.dir, b.dir) > 0.9999 && solids::len(sub(off, mul(b.dir, dot(off, b.dir)))) < IN_LINE && (a.size(1) - b.size(1)).abs() < 0.003 && (a.size(2) - b.size(2)).abs() < 0.003
                })
            })
        });
        match home {
            Some(k) => out[k].push(*i),
            None => out.push(vec![*i]),
        }
    }
    // two runs of one line on two floors, or on two sides of a hall, are two
    let mut parts: Vec<Vec<usize>> = Vec::new();
    for mut g in out {
        if g.len() > 1 {
            let bar = |i: usize| bodies[i].bar().expect("a run of several has bars");
            g.sort_by(|a, b| bar(*a).lo[0].total_cmp(&bar(*b).lo[0]));
            let mut end = f64::NEG_INFINITY;
            let mut part: Vec<usize> = Vec::new();
            for i in g {
                if !part.is_empty() && bar(i).lo[0] > end + 1.5 {
                    parts.push(std::mem::take(&mut part));
                }
                end = if part.is_empty() { bar(i).hi[0] } else { end.max(bar(i).hi[0]) };
                part.push(i);
            }
            parts.push(part);
        } else {
            parts.push(g);
        }
    }
    // a fitting goes where its pipe goes
    let (mut whole, rest): (Vec<Vec<usize>>, Vec<Vec<usize>>) = parts.into_iter().partition(|g| bodies[g[0]].straight());
    let straight = whole.len();
    for g in rest {
        match whole[..straight].iter().position(|w| w.iter().any(|i| joined(models, &bodies[*i], &bodies[g[0]]))) {
            Some(k) => whole[k].extend(g),
            None => whole.push(g),
        }
    }
    whole
}

/// A shift that frees a run.
struct Move {
    dir: &'static str,
    way: P,
    by: f64,
    /// Walls that the run goes through at its new place too.
    openings: usize,
    /// What stops it, when nothing up to the reach is free.
    stop: Option<usize>,
}

/// The ways in which a run can be shifted: down, up, and to its sides.
fn ways_of(b: &Body) -> Vec<(&'static str, P)> {
    let up = [0.0, 0.0, 1.0];
    let level = |d: P| unit([d[0], d[1], 0.0]);
    match b.bar().filter(|_| b.straight()) {
        // a riser goes to any side, along its own faces
        Some(bar) if bar.dir[2].abs() > 0.7 => {
            let u = level(bar.side).unwrap_or([1.0, 0.0, 0.0]);
            let v = cross(up, u);
            vec![("side", u), ("side", mul(u, -1.0)), ("side", v), ("side", mul(v, -1.0))]
        }
        Some(bar) => {
            let side = level(bar.side).unwrap_or([1.0, 0.0, 0.0]);
            vec![("down", mul(up, -1.0)), ("up", up), ("side", side), ("side", mul(side, -1.0))]
        }
        // a fitting alone does not go aside: its pipes would have to turn
        None if b.info.class.contains("Fitting") => vec![("down", mul(up, -1.0)), ("up", up)],
        None => vec![("down", mul(up, -1.0)), ("up", up), ("side", [1.0, 0.0, 0.0]), ("side", [-1.0, 0.0, 0.0]), ("side", [0.0, 1.0, 0.0]), ("side", [0.0, -1.0, 0.0])],
    }
}

/// The run `group` shifted out of everything that is in its way.
fn moves_of(models: &[Model2], bodies: &[Body], group: &[usize], reach: f64) -> Vec<Move> {
    let own: HashSet<usize> = group.iter().copied().collect();
    let cube = group.iter().fold(Cube::EMPTY, |c, i| c.with(&bodies[*i].cube));
    let near: Vec<usize> = (0..bodies.len()).filter(|i| !own.contains(i) && bodies[*i].cube.meets(&cube.grown(reach + GAP))).collect();
    // what hangs on the run comes with it: its fittings, its insulation, the pipes at its ends
    let hangs = |j: usize| bodies[j].role == Role::Run && group.iter().any(|i| joined(models, &bodies[*i], &bodies[j]));
    let near: Vec<usize> = near.into_iter().filter(|j| !hangs(*j)).collect();
    let first = &bodies[group[0]];
    // a wall that the run goes through gets another opening, one that it goes along is in the way
    let crossed = |j: usize| {
        let (w, bar) = (&bodies[j], first.bar());
        let thin = facings(&w.solid().tris, 1).first().copied();
        w.role == Role::Wall && bar.zip(thin).is_some_and(|(b, n)| dot(b.dir, n).abs() > 0.5)
    };
    let walls: HashSet<usize> = near.iter().copied().filter(|j| crossed(*j)).collect();
    let mut out: Vec<Move> = Vec::new();
    for (name, way) in ways_of(first) {
        let mut taken: Vec<(f64, f64, usize)> = Vec::new();
        for j in near.iter().filter(|j| !walls.contains(j)) {
            for i in group {
                if !bodies[*i].cube.swept(mul(way, reach)).grown(GAP).meets(&bodies[*j].cube) {
                    continue;
                }
                // what the run starts to touch is touched `GAP` before
                taken.extend(solids::taken(bodies[*i].solid(), bodies[*j].solid(), way, reach).into_iter().map(|(a, b)| (a - GAP, b + GAP, *j)));
            }
        }
        taken.sort_by(|a, b| a.0.total_cmp(&b.0));
        let round = |x: f64| (x / STEP - 1e-6).ceil() * STEP;
        // what the run lies on or stands beside as it is does not stop it, unless it is pressed into it
        let free_from = |mut by: f64| -> (f64, Option<usize>) {
            for (a, b, j) in &taken {
                let at = round(by);
                if *a > at {
                    break;
                }
                if *b > at {
                    if *b > reach || (*a > 0.0 && matches!(bodies[*j].role, Role::Slab | Role::Stop | Role::Wall)) {
                        return (at, Some(*j));
                    }
                    by = *b;
                }
            }
            (round(by), None)
        };
        // the gap is one to every side: past a sloping beam the way is longer, and beside a column there may be no room
        let tight = |by: f64| -> Option<usize> {
            near.iter().filter(|j| !walls.contains(j)).copied().find(|j| {
                group.iter().any(|i| {
                    let (run, other) = (&bodies[*i], bodies[*j].solid());
                    let v = mul(way, by);
                    if !(Cube { lo: add(run.cube.lo, v), hi: add(run.cube.hi, v) }).grown(GAP).meets(&bodies[*j].cube) {
                        return false;
                    }
                    let there = Solid { tris: run.solid().tris.iter().map(|t| t.map(|p| add(p, v))).collect(), closed: run.solid().closed, cube: Cube { lo: add(run.solid().cube.lo, v), hi: add(run.solid().cube.hi, v) } };
                    // what is that near to it already may stay so
                    solids::gap(&there, other, GAP - 1e-3).is_some_and(|(d, ..)| solids::contact(run.solid(), other).is_some() || solids::gap(run.solid(), other, d + 1e-3).is_none())
                })
            })
        };
        let (mut by, mut stop) = free_from(0.0);
        while let Some(j) = stop.is_none().then(|| tight(by)).flatten() {
            (by, stop) = free_from(by + STEP);
            if by > reach {
                stop = Some(j);
            }
        }
        let openings = if stop.is_none() {
            walls.iter().filter(|j| group.iter().any(|i| {
                let c = bodies[*i].cube;
                let v = mul(way, by);
                Cube { lo: add(c.lo, v), hi: add(c.hi, v) }.meets(&bodies[**j].cube)
            })).count()
        } else {
            0
        };
        out.push(Move { dir: name, way, by, openings, stop });
    }
    out.sort_by(|a, b| a.stop.is_some().cmp(&b.stop.is_some()).then(a.by.total_cmp(&b.by)));
    out
}

/// The shortest free shift of a group, in words.
pub(crate) fn way_out(group: &J) -> Option<String> {
    let best = group["moves"].as_array()?.iter().find(|m| m.get("stopped_by").is_none())?;
    let by = best["by"].as_f64()?;
    let walls = match best["openings"].as_u64() {
        Some(n) if n > 0 => format!(", with {n} new openings in walls"),
        _ => String::new(),
    };
    Some(match best["dir"].as_str()? {
        "down" => format!("lower the run by {by:.2} m{walls}"),
        "up" => format!("raise the run by {by:.2} m{walls}"),
        _ => format!("move the run {by:.2} m to the side{walls}"),
    })
}

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn point(p: P) -> J {
    json!(p.map(r3))
}

fn size_json(s: &Size) -> J {
    match s {
        Size::Round(d) => json!({"diameter": r3(*d)}),
        Size::Rect(w, h) => json!({"width": r3(*w), "height": r3(*h)}),
    }
}

/// Where in a beam or a column the run passes: from its lower face, from its nearer end, and how large the beam is there.
fn place_in(b: &Body, h: &Hit) -> Option<J> {
    let bar = b.bar().filter(|_| b.role == Role::Structure)?;
    let at = |d: P| dot(h.at, d);
    let mut out = json!({"length": r3(bar.length()), "from_end": r3(bar.off_end(h.at).max(0.0))});
    if bar.dir[2].abs() < 0.7 {
        out["height"] = json!(r3(bar.size(2)));
        out["width"] = json!(r3(bar.size(1)));
        out["from_bottom"] = json!(r3(at(bar.up) - bar.lo[2]));
    } else {
        out["section"] = json!([r3(bar.size(1)), r3(bar.size(2))]);
        // a column is measured from its foot
        out["from_bottom"] = json!(r3(if bar.dir[2] > 0.0 { at(bar.dir) - bar.lo[0] } else { bar.hi[0] - at(bar.dir) }));
    }
    Some(out)
}

pub(crate) fn clash(doc: &IfcDoc, other: Option<&IfcDoc>, v: &J) -> Result<J, ApiErr> {
    let number = |k: &str, or: f64, most: f64| match v.get(k) {
        None | Some(J::Null) => Ok(or),
        Some(x) => x.as_f64().filter(|x| (0.0..=most).contains(x)).ok_or_else(|| -> ApiErr { Refusal::bad("param_not_number", format!("\"{k}\" is a length in metres, from 0 to {most}")).param(k).into() }),
    };
    let kinds: HashSet<String> = match v.get("kinds").and_then(|x| x.as_array()) {
        Some(a) => a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        None => ["structure", "walls", "runs", "other"].map(String::from).into(),
    };
    if let Some(k) = kinds.iter().find(|k| !["structure", "walls", "runs", "other"].contains(&k.as_str())) {
        return Err(Refusal::bad("param_unknown_value", format!("\"kinds\" are structure, walls, runs and other, not {k}")).param("kinds").into());
    }
    let ask = Ask { tolerance: number("tolerance", TOLERANCE, 1.0)?, clearance: number("clearance", 0.0, 1.0)?, kinds };
    let reach = number("reach", REACH, 5.0)?;
    let limit = v.get("limit").and_then(|x| x.as_u64()).map_or(LIMIT, |x| x as usize);
    let with_moves = v.get("moves").and_then(|x| x.as_bool()).unwrap_or(true);
    let storey = v.get("storey").and_then(|x| x.as_str()).filter(|s| !s.is_empty());

    let docs: Vec<&IfcDoc> = std::iter::once(doc).chain(other).collect();
    let mut models: Vec<Model2> = Vec::new();
    let mut bodies: Vec<Body> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for (file, d) in docs.iter().enumerate() {
        let scene = d.render_scene_net().map_or_else(|| d.render_scene(), |n| &n.scene);
        let has_runs = scene.infos.iter().any(|i| d.schema.is_a(&i.class, "IfcDistributionElement"));
        // of one building alone the proxies are furniture and the like
        let proxies = v.get("proxies").and_then(|x| x.as_bool()).unwrap_or(!has_runs && other.is_some());
        let mut model = Model2 { doc: d, net: Net::of(d), proxies, left_out: BTreeMap::new() };
        for (draw, info) in scene.draws.iter().zip(&scene.infos) {
            let Some(role) = role_of(d, info, proxies) else {
                if info.class == "IfcBuildingElementProxy" {
                    *model.left_out.entry("proxies").or_default() += 1;
                }
                continue;
            };
            // one element that both files hold is met once
            if file == 1 && seen.contains(info.guid.as_str()) {
                *model.left_out.entry("in_both").or_default() += 1;
                continue;
            }
            seen.insert(&info.guid);
            let cube = Cube { lo: draw.bbox.lo, hi: draw.bbox.hi };
            bodies.push(Body { file, id: EntityId(info.entity), info, role, draw, cube, solid: OnceLock::new(), bar: OnceLock::new() });
        }
        for b in bodies.iter().filter(|b| b.file == file && b.role == Role::Run) {
            let all = systems_of(&d.model, d.schema, b.id);
            if !all.is_empty() {
                model.net.systems.insert(b.id, all);
            }
        }
        models.push(model);
    }
    if let Some(s) = storey {
        let of = |b: &Body| b.info.storey.as_deref() == Some(s);
        let named = docs.iter().find_map(|d| super::ifc_edit::find_guid(&d.model, s).ok().and_then(|id| name_of(&d.model, d.schema, id)));
        bodies.retain(|b| b.role != Role::Run || of(b) || (named.is_some() && b.info.storey == named));
    }
    let count = |f: usize, r: &[Role]| bodies.iter().filter(|b| b.file == f && r.contains(&b.role)).count();
    let whole = |f: usize| bodies.iter().filter(|b| b.file == f).fold(Cube::EMPTY, |c, b| c.with(&b.cube));
    let apart = other.is_some() && !whole(0).grown(0.5).meets(&whole(1));

    let pairs = candidates(&bodies, &ask);
    // of two runs the first one is the one to move
    let pairs: Vec<(usize, usize)> = pairs.into_iter().map(|(a, b)| if bodies[b].role == Role::Run && stays(&models, &bodies[a], &bodies[b]) { (b, a) } else { (a, b) }).collect();
    let hits: Vec<Hit> = on_all_cores(pairs.len(), |i| meet(&models, &bodies, pairs[i].0, pairs[i].1, &ask)).into_iter().flatten().collect();

    // one straight run is one thing to move
    let clashing: BTreeSet<usize> = hits.iter().map(|h| h.a).collect();
    let runs = straight_runs(&models, &bodies, &clashing);
    let group_of: HashMap<usize, usize> = runs.iter().enumerate().flat_map(|(g, r)| r.iter().map(move |i| (*i, g))).collect();
    let moves: Vec<Vec<Move>> = if with_moves { on_all_cores(runs.len(), |g| moves_of(&models, &bodies, &runs[g], reach)) } else { runs.iter().map(|_| Vec::new()).collect() };
    // how deep a run is in one body: the shortest way out of it alone
    let depth: Vec<Option<f64>> = on_all_cores(hits.len(), |i| {
        let h = &hits[i];
        let (a, b) = (&bodies[h.a], &bodies[h.b]);
        let out = |d: P| solids::taken(a.solid(), b.solid(), d, 3.0).first().filter(|s| s.0 <= 1e-6).map_or(0.0, |s| s.1);
        (h.near.is_none()).then(|| ways_of(a).into_iter().map(|(_, d)| out(d)).fold(f64::INFINITY, f64::min)).filter(|x| *x < 2.999)
    });

    let mut readers: Vec<Option<Reader>> = docs.iter().map(|d| Reader::new(&d.model, d.schema, false).ok()).collect();
    let mut sizes: HashMap<usize, Option<Size>> = HashMap::new();
    let mut size_of = |i: usize| -> Option<Size> {
        *sizes.entry(i).or_insert_with(|| {
            let b = &bodies[i];
            let own = b.straight().then(|| readers[b.file].as_mut().and_then(|r| r.run(b.id).map(|x| x.1))).flatten();
            // a proxy, and a segment that says nothing, is as large as its body across
            own.or_else(|| b.bar().filter(|_| b.straight()).map(|x| if (x.size(1) - x.size(2)).abs() < 1e-3 { Size::Round(x.size(1)) } else { Size::Rect(x.size(1), x.size(2)) }))
        })
    };
    let told = |i: usize| -> J {
        let b = &bodies[i];
        let mut out = json!({"file": b.file, "guid": b.info.guid, "class": b.info.class, "name": b.info.name, "storey": b.info.storey});
        if b.role == Role::Run {
            let d = models[b.file].doc;
            let named: Vec<String> = models[b.file].net.systems.get(&b.id).into_iter().flatten().filter_map(|s| name_of(&d.model, d.schema, *s)).collect();
            out["system"] = json!(named.first());
        }
        out
    };

    let mut by_kind: BTreeMap<&str, usize> = ["structure", "walls", "runs", "other"].into_iter().filter(|k| ask.kinds.contains(*k)).map(|k| (k, 0)).collect();
    let mut order: Vec<usize> = (0..hits.len()).collect();
    // clashes before what is only near, the deepest first
    order.sort_by(|a, b| {
        // (to the centimetre: a round pipe is a polygon, and beams alike keep their order)
        let key = |i: usize| (hits[i].near.is_some(), hits[i].near.unwrap_or(-(depth[i].unwrap_or(9.0) * 100.0).round()));
        let (x, y) = (key(*a), key(*b));
        x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then(a.cmp(b))
    });
    let mut findings = Vec::new();
    let mut group_hits: Vec<Vec<usize>> = vec![Vec::new(); runs.len()];
    let mut near = 0;
    for i in order {
        let h = &hits[i];
        if h.near.is_some() {
            near += 1;
        } else if let Some(n) = by_kind.get_mut(h.kind) {
            *n += 1;
        }
        if findings.len() >= limit {
            continue;
        }
        group_hits[group_of[&h.a]].push(findings.len());
        let (a, b) = (&bodies[h.a], &bodies[h.b]);
        let mut out = json!({
            "kind": h.kind, "group": group_of[&h.a], "a": told(h.a), "b": told(h.b), "guids": [a.info.guid, b.info.guid], "at": point(h.at),
            "size": size_of(h.a).as_ref().map(size_json),
        });
        let words = |b: &Body| b.info.name.as_deref().map_or(b.info.class.clone(), |n| format!("{} \"{n}\"", b.info.class));
        match h.near {
            Some(d) => {
                out["gap"] = json!((d * 1e4).round() / 1e4);
                out["msg"] = json!(format!("{} is {:.3} m from {}", words(a), d, words(b)));
            }
            None => {
                out["msg"] = json!(match depth[i] {
                    Some(d) => format!("{} runs into {}, {d:.3} m deep", words(a), words(b)),
                    None => format!("{} runs right through {}", words(a), words(b)),
                });
                out["depth"] = json!(depth[i].map(r3));
                out["inside"] = json!(h.inside);
                out["zone"] = json!([0, 1, 2].map(|k| r3(h.cube.hi[k] - h.cube.lo[k])));
            }
        }
        if let Some(p) = place_in(b, h) {
            out["place"] = p;
        }
        findings.push(out);
    }
    let groups: Vec<J> = runs
        .iter()
        .enumerate()
        .filter(|(g, _)| !group_hits[*g].is_empty())
        .map(|(g, r)| {
            let moves: Vec<J> = moves[g]
                .iter()
                .map(|x| {
                    let mut out = json!({"dir": x.dir, "way": x.way.map(|c| (c * 1e4).round() / 1e4), "by": r3(x.by)});
                    match x.stop {
                        Some(s) => out["stopped_by"] = told(s),
                        None => out["openings"] = json!(x.openings),
                    }
                    out
                })
                .collect();
            json!({"id": g, "runs": r.iter().map(|i| told(*i)).collect::<Vec<_>>(), "size": size_of(r[0]).as_ref().map(size_json), "findings": group_hits[g], "moves": moves})
        })
        .collect();
    let mut warnings: Vec<J> = Vec::new();
    if apart {
        warnings.push(json!({"code": "models_apart", "msg": "the two models do not stand at the same place: no box of the one meets the other"}));
    }
    let no_runs = !bodies.iter().any(|b| b.role == Role::Run);
    if no_runs {
        warnings.push(json!({"code": "no_runs", "msg": "there are no pipes, ducts or cable trays to check"}));
    } else if ask.kinds.iter().any(|k| k != "runs") && !bodies.iter().any(|b| b.role != Role::Run && ask.kinds.contains(b.role.kind())) {
        warnings.push(json!({"code": "nothing_built", "msg": "there are no beams, columns, walls or slabs to check against"}));
    }
    let models: Vec<J> = models
        .iter()
        .enumerate()
        .map(|(f, m)| json!({"runs": count(f, &[Role::Run]), "structure": count(f, &[Role::Structure]), "walls": count(f, &[Role::Wall, Role::Slab]), "other": count(f, &[Role::Other]), "proxies_as_runs": m.proxies && count(f, &[Role::Run]) > 0, "left_out": m.left_out}))
        .collect();
    Ok(json!({
        "total": by_kind.values().sum::<usize>(), "counts": by_kind, "near": near, "checked": pairs.len(), "tolerance": ask.tolerance, "clearance": ask.clearance,
        "models": models, "warnings": warnings, "truncated": hits.len() > findings.len(), "groups": groups, "findings": findings,
    }))
}
