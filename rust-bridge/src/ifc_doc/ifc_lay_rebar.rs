// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `lay_rebar {rule?, all?, replace?, remove?}` lays the bars of a slab, a wall, a column, a line of beams or a footing by a
//! rule, and lays them again whenever the concrete changes. `freeze_rebar {on?}` takes bars out of the hands of the program.
//!
//! The rule stands in the element, `SKT_Rebar.Rule`; beside it `Shape` tells for which concrete the bars were laid, so that an
//! edit of any kind that changes the concrete is noticed. The bars are parts of the element, marked `SKT_Auto.Source = rebar`.
//! A bar keeps its GlobalId as long as it is there: notes, versions and drawings hold on to it.
//!
//! Bars that the program did not lay are never touched without being asked for. A bar that somebody moved is frozen: it stays
//! where it was put, and no other is laid in its place. One that somebody deleted does not come back.
//!
//! Everything that lies already is there when a bar is laid: it goes aside to pass. A neighbour whose own bars are now in the
//! way is laid once more after it. Nobody reckons the strength here.
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use ifc::geometry::Transform;
use ifc::{EntityId, Model, Schema};
use serde_json::{json, Value as J};

use super::ifc_bar_follow::bars_in;
use super::ifc_bar_lay::{bent, circle, kind_of, rectangle, Cage, Few, Head, Joins, Laid, Line, Net, Pad, Plate, Post, Section, Under, Yard};
use super::ifc_bar_region::{frame_of, slice, Frame, Region, P2};
use super::ifc_bar_stair::{Flight, NoFlight, Shape};
use super::ifc_bar_rule::{amounts, compared, least, merged, metres, number, Kind};
use super::ifc_edit::{lin, append_list, apply_pt, compose, guid, invert, leave_list, new_global_id, owner_history_of, push, relations_of, slot_of, Touched, IV};
use super::ifc_mep::{attr, attr_ref, attr_refs, name_of, write_props};
use super::ifc_norm::Norm;
use super::ifc_penetration::{bodies, ids_of, prop_text, AUTO_SET};
use super::ifc_position::{mandrel, STEEL_SET};
use super::ifc_built::Meshes;
use super::ifc_curve::Curves;
use super::ifc_prism::{tidy, Prism};
use super::ifc_takeoff::Reader;
use super::*;
use crate::exact;
use crate::refusal::Refusal;
use crate::solids::{add, cross, dot, inside, len, mul, sub, unit, Cube, Solid, P};

const RULE: &str = "Rule";
const SHAPE: &str = "Shape";
/// The neighbours that the bars were laid by, their GlobalIds.
const WITH: &str = "With";
/// What is cast into it, as one word; and of a bar that went aside for that: by how much, and where it lies now.
const CAST_IN: &str = "Cast";
const ASIDE: &str = "Aside";
const FROZEN: &str = "Frozen";
const SOURCE: &str = "rebar";

/// Holes up to this size are gone round, and no bar is cut (SP 430.1325800.2018, 7.13).
const HOLE: f64 = 0.3;
/// Beams that are further from one another are no line.
const SUPPORT: f64 = 1.5;

/// The kinds of elements that are cast.
const CAST: &[&str] = &["wall", "slab", "roof", "column", "beam", "member", "pile", "footing", "stair"];

fn refuse(reason: &'static str, msg: impl Into<String>) -> ApiErr {
    Refusal::new("not_supported_for_format", reason, msg.into()).into()
}

// ------------------------------------------------------------------------------------------- what the element is

/// A body of concrete near the bars.
struct Near {
    id: EntityId,
    kind: &'static str,
    lo: P,
    hi: P,
    tris: Vec<[P; 3]>,
}

struct Around {
    casts: Vec<Near>,
    /// All that is cast is here.
    whole: bool,
    /// The neighbours that a layout went by: when one of them changes, the bars are laid again.
    met: RefCell<BTreeSet<EntityId>>,
}

/// So far from an element is what its bars have to do with: the column over the floor, the footing under it.
const ROUND: f64 = 2.0;

impl Around {
    /// What is cast round some elements, all of it with `whole`. What is of steel, wood or bricks is no matter for the bars.
    fn of(r: &Reader, seeds: &BTreeSet<EntityId>, whole: bool) -> Around {
        let (m, schema) = (r.m, r.schema);
        let ids: Vec<(EntityId, &'static str)> = ids_of(m, schema, "IfcElement")
            .into_iter()
            .filter(|id| !super::ifc_edit::is_a(m, schema, *id, "IfcReinforcingElement"))
            .filter_map(|id| r.kind(id).filter(|k| CAST.contains(k)).map(|k| (id, k)))
            .filter(|x| super::ifc_concrete::share(m, schema, x.0).is_ok())
            .collect();
        let kinds: HashMap<EntityId, &'static str> = ids.iter().copied().collect();
        let list: Vec<EntityId> = if whole {
            ids.iter().map(|x| x.0).collect()
        } else {
            // the boxes first: to build all the bodies of a large house takes seconds
            let curves = Curves { m, schema, length: r.units.length_to_metres, angle: r.units.angle_to_radians.unwrap_or(1.0) };
            let boxes: Vec<(EntityId, Option<Cube>)> = ids.iter().map(|x| (x.0, Prism::of(m, schema, x.0).ok().and_then(|p| p.corners(m, schema, &curves)).map(Cube::of))).collect();
            let near: Option<Vec<Cube>> = boxes
                .iter()
                .filter(|b| seeds.contains(&b.0))
                .map(|(id, c)| {
                    let mut c = c.as_ref()?.grown(ROUND);
                    if matches!(kinds[id], "beam" | "member" | "footing") {
                        // a line goes on past the ends of its beams; one that goes askew may go anywhere
                        let (x, y) = (c.hi[0] - c.lo[0], c.hi[1] - c.lo[1]);
                        if x.min(y) > 2.0 * ROUND + 1.0 {
                            return None;
                        }
                        let k = usize::from(y > x);
                        (c.lo[k], c.hi[k]) = (f64::NEG_INFINITY, f64::INFINITY);
                    }
                    if matches!(kinds[id], "slab" | "roof") {
                        // poured with others at its height, as far as they go
                        for k in 0..2 {
                            (c.lo[k], c.hi[k]) = (f64::NEG_INFINITY, f64::INFINITY);
                        }
                    }
                    Some(c)
                })
                .collect();
            match near {
                Some(near) => boxes.iter().filter(|(_, c)| c.as_ref().is_none_or(|c| near.iter().any(|n| n.meets(c)))).map(|b| b.0).collect(),
                None => ids.iter().map(|x| x.0).collect(),
            }
        };
        let mut casts: Vec<Near> = bodies(m, &list, true).into_iter().map(|b| Near { id: b.id, kind: kinds[&b.id], lo: b.lo, hi: b.hi, tris: b.tris }).collect();
        casts.sort_by_key(|c| c.id);
        Around { casts, whole, met: RefCell::default() }
    }

    /// The same of bodies that are built already.
    fn built(r: &Reader, run: &Meshes) -> Around {
        let casts = run.run.iter().filter_map(|(id, body)| {
            let kind = r.kind(*id).filter(|k| CAST.contains(k) && *k != "rebar")?;
            let mesh = (**body).as_ref().ok().filter(|_| super::ifc_concrete::share(r.m, r.schema, *id).is_ok())?;
            let p: Vec<P> = mesh.positions.chunks_exact(3).map(|p| apply_pt(&mesh.world, [p[0] as f64, p[1] as f64, p[2] as f64])).collect();
            let tris: Vec<[P; 3]> = mesh.indices.chunks_exact(3).filter_map(|t| Some([*p.get(t[0] as usize)?, *p.get(t[1] as usize)?, *p.get(t[2] as usize)?])).collect();
            let c = Cube::of(tris.iter().flatten().copied());
            (!tris.is_empty()).then_some(Near { id: *id, kind, lo: c.lo, hi: c.hi, tris })
        });
        Around { casts: casts.collect(), whole: false, met: RefCell::default() }
    }

    fn meet(&self, c: &Near) {
        self.met.borrow_mut().insert(c.id);
    }

    fn at(&self, id: EntityId) -> Option<&Near> {
        self.casts.binary_search_by_key(&id, |c| c.id).ok().map(|i| &self.casts[i])
    }

    /// Where a line goes through the concrete of others: from where to where along `f.n`, of what.
    fn along(&self, f: &Frame, but: &[EntityId]) -> Vec<(f64, f64, &Near)> {
        // the line of a middle goes along edges of triangles: beside it there are none
        let (dx, dy) = (0.00137, 0.00071);
        let mut out = Vec::new();
        // nothing stands on a stair, and none carries anything
        for c in self.casts.iter().filter(|c| !but.contains(&c.id) && c.kind != "stair") {
            let corners = [[c.lo[0], c.lo[1], c.lo[2]], [c.hi[0], c.lo[1], c.lo[2]], [c.lo[0], c.hi[1], c.lo[2]], [c.hi[0], c.hi[1], c.lo[2]], [c.lo[0], c.lo[1], c.hi[2]], [c.hi[0], c.lo[1], c.hi[2]], [c.lo[0], c.hi[1], c.hi[2]], [c.hi[0], c.hi[1], c.hi[2]]].map(|p| f.to(p));
            if (0..2).any(|k| corners.iter().all(|p| p[k] > 0.01) || corners.iter().all(|p| p[k] < -0.01)) {
                continue;
            }
            let mut at: Vec<f64> = Vec::new();
            for t in &c.tris {
                let q = t.map(|p| f.to(p));
                let e = |i: usize, j: usize| (q[j][0] - q[i][0]) * (dy - q[i][1]) - (q[j][1] - q[i][1]) * (dx - q[i][0]);
                let (a, b, g) = (e(1, 2), e(2, 0), e(0, 1));
                let all = a + b + g;
                if all.abs() > 1e-12 && ((a >= 0.0 && b >= 0.0 && g >= 0.0) || (a <= 0.0 && b <= 0.0 && g <= 0.0)) {
                    at.push((a * q[0][2] + b * q[1][2] + g * q[2][2]) / all);
                }
            }
            at.sort_by(f64::total_cmp);
            at.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
            out.extend(at.chunks_exact(2).map(|p| (p[0], p[1], c)));
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.id.cmp(&b.2.id)));
        out
    }
}

/// What the bars of an element are laid in.
enum What {
    /// With slabs that lie side by side at one height: they are poured at once, and their bars go through all of them.
    Thin { frame: Frame, lo: f64, hi: f64, parts: Vec<EntityId> },
    Post { frame: Frame, section: Section, lo: f64, hi: f64 },
    /// The beams of the line and where each of them goes.
    Line { frame: Frame, half: f64, lo: f64, hi: f64, parts: Vec<(EntityId, [f64; 2])> },
    Pad { frame: Frame, half: P2, lo: f64, hi: f64 },
    /// The flights of a stair that are bodies of their own in it, and how many other bodies it has.
    Flights { shapes: Vec<Shape>, others: usize },
}

struct Spot {
    id: EntityId,
    kind: Kind,
    what: What,
}

impl Spot {
    /// The elements that the bars belong to.
    fn hosts(&self) -> Vec<EntityId> {
        match &self.what {
            What::Line { parts, .. } => parts.iter().map(|p| p.0).collect(),
            What::Thin { parts, .. } => parts.clone(),
            _ => vec![self.id],
        }
    }

    /// What two elements have in common that take the same rule.
    fn like(&self, o: &Spot) -> bool {
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        match (&self.kind, &o.kind) {
            (Kind::Slab { thick: a, ground: g, strip: s }, Kind::Slab { thick: b, ground: h, strip: t }) => near(*a, *b) && g == h && s == t,
            (Kind::Wall { thick: a }, Kind::Wall { thick: b }) => near(*a, *b),
            (Kind::Column { sides: a, round: r, .. }, Kind::Column { sides: b, round: s, .. }) => r == s && near(a[0].min(a[1]), b[0].min(b[1])) && near(a[0].max(a[1]), b[0].max(b[1])),
            (Kind::Beam { wide: a, high: h, ground: g }, Kind::Beam { wide: b, high: i, ground: j }) => near(*a, *b) && near(*h, *i) && g == j,
            (Kind::Stair { thick: a, wide: w, long: l }, Kind::Stair { thick: b, wide: x, long: m }) => near(*a, *b) && near(*w, *x) && near(*l, *m),
            (Kind::Footing { sides: a, high: h }, Kind::Footing { sides: b, high: i }) => near(a[0], b[0]) && near(a[1], b[1]) && near(*h, *i),
            _ => false,
        }
    }
}

/// How far a body reaches along a way.
fn span(tris: &[[P; 3]], u: P) -> [f64; 2] {
    tris.iter().flatten().map(|p| dot(*p, u)).fold([f64::INFINITY, f64::NEG_INFINITY], |s, x| [s[0].min(x), s[1].max(x)])
}

/// The way through a body that is thin one way: square to its largest faces.
fn through(tris: &[[P; 3]]) -> Option<P> {
    let mut by: Vec<(P, f64)> = Vec::new();
    for t in tris {
        let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let Some(n) = unit(c) else { continue };
        match by.iter_mut().find(|b| dot(b.0, n).abs() > 0.9999) {
            Some(b) => b.1 += len(c),
            None => by.push((n, len(c))),
        }
    }
    let n = by.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
    // up, or for a wall to the side that comes first
    let lead = if n[2].abs() > 1e-3 { n[2] } else { n.iter().find(|x| x.abs() > 1e-6).copied().unwrap_or(1.0) };
    Some(if lead < 0.0 { mul(n, -1.0) } else { n })
}

fn open_body() -> ApiErr {
    refuse("body_open", "the surface of the body does not close: bars cannot be laid in it")
}

/// The body of an element with its openings cut out.
fn net_of(m: &Model, schema: &Schema, c: &Near) -> Result<Vec<[P; 3]>, ApiErr> {
    if ifc::openings_of(m, schema, c.id).unwrap_or_default().is_empty() {
        return Ok(c.tris.clone());
    }
    opened(m, schema, c.id).ok_or_else(|| refuse("openings_not_cut", "the openings cannot be cut out of the body of the element: bars would go through them"))
}

/// The body of an element without its openings; nothing when it has none or when they cannot be cut out.
pub(super) fn opened(m: &Model, schema: &Schema, id: EntityId) -> Option<Vec<[P; 3]>> {
    if ifc::openings_of(m, schema, id).unwrap_or_default().is_empty() {
        return None;
    }
    let mesh = ifc::geometry::compile::compile_product_mesh_net(m, id, ifc::geometry::compile::Tolerance::MILLIMETRE).ok().flatten()?.mesh;
    let p: Vec<P> = mesh.positions.iter().map(|p| [p.x, p.y, p.z]).collect();
    let tris: Vec<[P; 3]> = mesh.indices.chunks_exact(3).filter_map(|t| Some([*p.get(t[0] as usize)?, *p.get(t[1] as usize)?, *p.get(t[2] as usize)?])).collect();
    Some(tris).filter(|t| !t.is_empty())
}

/// The section of a body between two heights, when it is the same all the way.
fn section(tris: &[[P; 3]], f: &Frame, lo: f64, hi: f64) -> Result<Vec<P2>, ApiErr> {
    let at = |s: f64| Region::of(&slice(tris, f, lo + (hi - lo) * s), 0.0).ok_or_else(open_body).map(|r| r.loops[0].clone());
    let one = at(0.43)?;
    for s in [0.21, 0.71] {
        let other = at(s)?;
        if one.len() != other.len() || one.iter().zip(&other).any(|(a, b)| (a[0] - b[0]).abs() > 2e-3 || (a[1] - b[1]).abs() > 2e-3) {
            return Err(refuse("section_changes", "the section is not the same all along the element: bars are laid in straight ones"));
        }
    }
    Ok(one)
}

fn other_section() -> ApiErr {
    refuse("section_not_simple", "the section is neither a rectangle nor a circle: bars are laid in those two")
}

const UP: P = [0.0, 0.0, 1.0];

/// An upright column, or a footing: the frame of its middle, half of its sides or its radius.
fn upright(c: &Near) -> Result<(Frame, Section), ApiErr> {
    let f = frame_of(&c.tris, UP).ok_or_else(open_body)?;
    let l = section(&c.tris, &f, c.lo[2], c.hi[2])?;
    if let Some((m, u, half)) = rectangle(&l) {
        let way = |p: P2| add(mul(f.u, p[0]), mul(f.v, p[1]));
        let u = way(u);
        return Ok((Frame { o: way(m), u, v: cross(UP, u), n: UP }, Section::Rect(half)));
    }
    let (m, r) = circle(&l).ok_or_else(other_section)?;
    Ok((Frame { o: add(mul(f.u, m[0]), mul(f.v, m[1])), u: f.u, v: f.v, n: UP }, Section::Round(r)))
}

/// A level beam: along it, across it, up; the middle of its width; half of the width; its heights; its ends.
fn level(c: &Near) -> Result<(Frame, f64, [f64; 2], [f64; 2]), ApiErr> {
    let f = frame_of(&c.tris, UP).ok_or_else(open_body)?;
    // the longer way goes along
    let (a, b) = (span(&c.tris, f.u), span(&c.tris, f.v));
    let u = if a[1] - a[0] >= b[1] - b[0] { f.u } else { f.v };
    let ends = span(&c.tris, u);
    let across = Frame { o: [0.0; 3], u: cross(UP, u), v: UP, n: u };
    let l = section(&c.tris, &across, ends[0], ends[1])?;
    let (m, d, half) = rectangle(&l).filter(|r| r.1[0].abs() < 0.01 || r.1[1].abs() < 0.01).ok_or_else(|| refuse("section_not_simple", "the section is neither a rectangle nor a circle: bars are laid in those two"))?;
    let (wide, high) = if d[0].abs() > 0.5 { (half[0], half[1]) } else { (half[1], half[0]) };
    Ok((Frame { o: mul(across.u, m[0]), u, v: across.u, n: UP }, wide, [m[1] - high, m[1] + high], ends))
}

fn describe(r: &Reader, near: &Around, id: EntityId) -> Result<Spot, ApiErr> {
    let kind = r.kind(id).unwrap_or("other");
    let c = near.at(id);
    let words = |k: &str| refuse("kind_not_laid", format!("bars are laid in slabs, walls, columns, beams, footings and stairs, and this is: {k}"));
    let Some(c) = c.filter(|_| kind != "pile") else {
        return Err(if CAST.contains(&kind) && kind != "pile" { open_body() } else { words(kind) });
    };
    let mm = |x: f64| (x * 1e5).round() / 100.0;
    let thin = |ground: bool, strip: bool| -> Result<Spot, ApiErr> {
        let n = through(&c.tris).ok_or_else(open_body)?;
        let frame = frame_of(&c.tris, n).ok_or_else(open_body)?;
        let [lo, hi] = span(&c.tris, frame.n);
        let wall = kind == "wall";
        if wall && frame.n[2].abs() > 0.02 {
            return Err(refuse("wall_leans", "the wall does not stand upright: bars are laid in upright ones"));
        }
        let t = mm(hi - lo);
        let parts = if wall || strip { vec![id] } else { poured(near, c, &frame, lo, hi) };
        Ok(Spot { id, kind: if wall { Kind::Wall { thick: t } } else { Kind::Slab { thick: t, ground, strip } }, what: What::Thin { frame, lo, hi, parts } })
    };
    match kind {
        "slab" | "roof" => thin(false, false),
        "wall" => thin(false, false),
        "column" => {
            let (frame, section) = upright(c)?;
            let high = mm(c.hi[2] - c.lo[2]);
            let (sides, round) = match section {
                Section::Rect(h) => ([mm(2.0 * h[0]), mm(2.0 * h[1])], false),
                Section::Round(r) => ([mm(2.0 * r); 2], true),
            };
            Ok(Spot { id, kind: Kind::Column { sides, round, high }, what: What::Post { frame, section, lo: c.lo[2], hi: c.hi[2] } })
        }
        "footing" => {
            let high = c.hi[2] - c.lo[2];
            let block = upright(c).ok().and_then(|(f, s)| match s { Section::Rect(h) => Some((f, h)), Section::Round(_) => None });
            match block {
                Some((frame, half)) => {
                    // the longer side goes first
                    let (frame, half) = if half[0] >= half[1] - 1e-6 { (frame, half) } else { (Frame { u: frame.v, v: mul(frame.u, -1.0), ..frame }, [half[1], half[0]]) };
                    let long = half[0] / half[1];
                    if long <= 2.5 && high >= half[1] * 0.4 {
                        return Ok(Spot { id, kind: Kind::Footing { sides: [mm(2.0 * half[0]), mm(2.0 * half[1])], high: mm(high) }, what: What::Pad { frame, half, lo: c.lo[2], hi: c.hi[2] } });
                    }
                    if long > 2.5 && half[0] <= 2.0 * high {
                        // as short as it is high: a cap on two piles
                        return Ok(Spot { id, kind: Kind::Footing { sides: [mm(2.0 * half[0]), mm(2.0 * half[1])], high: mm(high) }, what: What::Pad { frame, half, lo: c.lo[2], hi: c.hi[2] } });
                    }
                    if long > 2.5 && high >= 1.6 * half[1] {
                        return beam(r, near, c, true);
                    }
                    thin(true, long > 2.5 || high < 0.3 && half[1] < 1.5)
                }
                None => thin(true, false),
            }
        }
        "beam" | "member" => beam(r, near, c, false),
        "stair" => {
            let (shapes, others) = flights(&c.tris)?;
            let least = |f: &dyn Fn(&Shape) -> f64| shapes.iter().map(f).fold(f64::INFINITY, f64::min);
            let kind = Kind::Stair { thick: mm(least(&|s| s.sizes()[0])), wide: mm(least(&|s| s.wide[1] - s.wide[0])), long: mm(shapes.iter().map(|s| s.sizes()[1]).fold(0.0, f64::max)) };
            Ok(Spot { id, kind, what: What::Flights { shapes, others } })
        }
        k => Err(words(k)),
    }
}

/// The bodies that a mesh is made of: triangles that have corners in common.
fn apart(tris: &[[P; 3]]) -> Vec<Vec<[P; 3]>> {
    let key = |p: P| p.map(|x| (x * 1e4).round() as i64);
    let mut of: HashMap<[i64; 3], usize> = HashMap::new();
    let mut up: Vec<usize> = Vec::new();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut corners: Vec<usize> = Vec::with_capacity(tris.len());
    for t in tris {
        let ids = t.map(|p| *of.entry(key(p)).or_insert_with(|| { up.push(up.len()); up.len() - 1 }));
        let a = root(&mut up, ids[0]);
        for i in &ids[1..] {
            let b = root(&mut up, *i);
            up[b.max(a)] = a.min(b);
        }
        corners.push(ids[0]);
    }
    let mut out: Vec<(usize, Vec<[P; 3]>)> = Vec::new();
    for (t, c) in tris.iter().zip(corners) {
        let r = root(&mut up, c);
        match out.iter_mut().find(|o| o.0 == r) {
            Some(o) => o.1.push(*t),
            None => out.push((r, vec![*t])),
        }
    }
    out.into_iter().map(|o| o.1).collect()
}

/// The straight flights of a stair: bodies whose section is the same all the way across, with an underside that slopes.
pub(super) fn flights(whole: &[[P; 3]]) -> Result<(Vec<Shape>, usize), ApiErr> {
    let mut out = Vec::new();
    let mut why = refuse("stair_not_straight", "bars are laid in straight flights and the landings between them: this stair winds or has an underside in steps");
    let bodies = apart(whole);
    let all = bodies.len();
    for tris in bodies {
        // the sides stand upright; the largest pair of them is square to the way across
        let mut ways: Vec<(P, f64)> = Vec::new();
        for t in &tris {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let Some(u) = unit([n[0], n[1], 0.0]).filter(|_| n[2].abs() < 0.01 * len(n)) else { continue };
            match ways.iter_mut().find(|w| dot(w.0, u).abs() > 0.9999) {
                Some(w) => w.1 += len(n),
                None => ways.push((u, len(n))),
            }
        }
        ways.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (n, _) in ways.into_iter().take(3) {
            let n = if n[1] < -1e-6 || n[1].abs() <= 1e-6 && n[0] < 0.0 { mul(n, -1.0) } else { n };
            let frame = Frame { o: [0.0; 3], u: cross(UP, n), v: UP, n };
            let wide = span(&tris, n);
            if wide[1] - wide[0] < 0.4 {
                continue;
            }
            let Ok(outline) = section(&tris, &frame, wide[0], wide[1]) else { continue };
            match Shape::read(frame, outline, wide) {
                Ok(s) => {
                    out.push(s);
                    break;
                }
                Err(NoFlight::Thin) => why = refuse("stair_thin", "the plate under the steps is too thin for bars and the concrete over them"),
                Err(NoFlight::Level) => {}
            }
        }
    }
    // flights that share a landing, or turn in one body
    if all != 1 || out.is_empty() {
        if let Some((turned, left)) = super::ifc_bar_turn::turning(whole).filter(|t| t.0.len() > 1 && t.0.len() >= out.len()) {
            return Ok((turned, left));
        }
    }
    if out.is_empty() {
        return Err(why);
    }
    let left = all - out.len();
    Ok((out, left))
}

/// The slabs that are poured with this one: of its thickness, at its height, each touching another.
fn poured(near: &Around, c: &Near, f: &Frame, lo: f64, hi: f64) -> Vec<EntityId> {
    let plan = |tris: &[[P; 3]]| Region::of(&slice(tris, f, lo + (hi - lo) * 0.43), 0.0);
    let Some(mine) = plan(&c.tris) else { return vec![c.id] };
    let mut left: Vec<(EntityId, Region)> = near
        .casts
        .iter()
        .filter(|o| o.id != c.id && (o.kind == c.kind || matches!((o.kind, c.kind), ("slab", "roof") | ("roof", "slab"))))
        .filter(|o| { let [a, b] = span(&o.tris, f.n); (a - lo).abs() < 2e-3 && (b - hi).abs() < 2e-3 })
        .filter_map(|o| Some((o.id, plan(&o.tris)?)))
        .collect();
    let mut out = vec![(c.id, mine)];
    let mut i = 0;
    while i < out.len() {
        let (next, rest): (Vec<_>, Vec<_>) = left.into_iter().partition(|o| Region::joined(&[out[i].1.clone(), o.1.clone()]).is_some());
        out.extend(next);
        left = rest;
        i += 1;
    }
    let mut ids: Vec<EntityId> = out.into_iter().map(|o| o.0).collect();
    ids.sort();
    ids
}

/// The one of them with the largest plan, the first of equal ones.
fn largest(near: &Around, parts: &[EntityId]) -> EntityId {
    let size = |id: &EntityId| near.at(*id).map_or(0.0, |c| ((c.hi[0] - c.lo[0]) * (c.hi[1] - c.lo[1]) * 1e3).round());
    parts.iter().copied().rev().max_by(|a, b| size(a).total_cmp(&size(b))).unwrap_or(parts[0])
}

/// The beams that go on in one line with this one: of one section, at one height, over the same supports.
fn beam(r: &Reader, near: &Around, c: &Near, ground: bool) -> Result<Spot, ApiErr> {
    let (frame, half, h, ends) = level(c)?;
    let mut line = vec![(c.id, ends)];
    let mut others: Vec<(EntityId, [f64; 2])> = Vec::new();
    for o in near.casts.iter().filter(|o| o.id != c.id && o.kind == c.kind) {
        // the box first: most beams are elsewhere
        let mid = frame.to(mul(add(o.lo, o.hi), 0.5));
        if mid[1].abs() > 0.3 || o.hi[2] < h[0] || o.lo[2] > h[1] {
            continue;
        }
        let Ok((f, w, g, e)) = level(o) else { continue };
        let same = dot(f.u, frame.u).abs() > 0.9999 && (w - half).abs() < 2e-3 && (g[0] - h[0]).abs() < 2e-3 && (g[1] - h[1]).abs() < 2e-3 && dot(sub(f.o, frame.o), frame.v).abs() < 2e-3;
        if same {
            others.push((o.id, if dot(f.u, frame.u) > 0.0 { e } else { [-e[1], -e[0]] }));
        }
    }
    others.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]).then(a.0.cmp(&b.0)));
    loop {
        let (a, b) = (line[0].1[0], line[line.len() - 1].1[1]);
        let held = |from: f64, to: f64| to - from < 0.02 || !supports(near, &frame, h, half, &[], from - 0.02, to + 0.02).is_empty();
        if let Some(i) = others.iter().position(|o| o.1[0] > b - 0.02 && o.1[0] - b < SUPPORT && held(b, o.1[0])) {
            line.push(others.remove(i));
        } else if let Some(i) = others.iter().rposition(|o| o.1[1] < a + 0.02 && a - o.1[1] < SUPPORT && held(o.1[1], a)) {
            line.insert(0, others.remove(i));
        } else {
            break;
        }
    }
    let _ = r;
    let mm = |x: f64| (x * 1e5).round() / 100.0;
    Ok(Spot { id: c.id, kind: Kind::Beam { wide: mm(2.0 * half), high: mm(h[1] - h[0]), ground }, what: What::Line { frame, half, lo: h[0], hi: h[1], parts: line } })
}

/// What holds a line of beams between `from` and `to`: columns, walls, footings and piles under it, and what goes through it.
fn supports(near: &Around, f: &Frame, h: [f64; 2], half: f64, line: &[EntityId], from: f64, to: f64) -> Vec<[f64; 2]> {
    let at = |z: f64| Frame { o: add(f.o, mul(f.n, z)), u: f.v, v: f.n, n: f.u };
    let mut all: Vec<[f64; 2]> = Vec::new();
    for (z, kinds) in [(h[0] - 0.02, &["column", "wall", "footing", "pile"][..]), ((h[0] + h[1]) / 2.0, &["column", "wall", "footing", "beam", "member"][..])] {
        for (a, b, c) in near.along(&at(z), line) {
            if !kinds.contains(&c.kind) || b < from || a > to || b - a > SUPPORT.max(4.0 * half) {
                continue;
            }
            // another beam holds this one when it is no lower and goes across
            if matches!(c.kind, "beam" | "member") && (c.lo[2] > h[0] + 0.01 || b - a > 1.0) {
                continue;
            }
            near.meet(c);
            all.push([a, b]);
        }
    }
    all.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Vec<[f64; 2]> = Vec::new();
    for s in all {
        match out.last_mut() {
            Some(l) if s[0] < l[1] + 0.05 => l[1] = l[1].max(s[1]),
            _ => out.push(s),
        }
    }
    out
}

/// Beams in one line with what holds them: where a construction joint may part them.
pub(super) struct BeamLine {
    pub ids: Vec<EntityId>,
    /// A point of its axis, the way along it, half its width.
    pub o: P,
    pub u: P,
    pub half: f64,
    /// From where to where along it the concrete goes, and what holds it there.
    pub ends: [f64; 2],
    pub supports: Vec<[f64; 2]>,
}

/// The lines of these beams, each once.
pub(super) fn beam_lines(r: &Reader, beams: &BTreeSet<EntityId>) -> Vec<BeamLine> {
    if beams.is_empty() {
        return Vec::new();
    }
    let near = Around::of(r, beams, true);
    let mut out: Vec<BeamLine> = Vec::new();
    for id in beams {
        if out.iter().any(|l| l.ids.contains(id)) {
            continue;
        }
        let Ok(Spot { what: What::Line { frame, half, lo, hi, parts }, .. }) = describe(r, &near, *id) else { continue };
        let ids: Vec<EntityId> = parts.iter().map(|p| p.0).collect();
        let (a, b) = (parts[0].1[0], parts[parts.len() - 1].1[1]);
        let supports = supports(&near, &frame, [lo, hi], half, &ids, a - 0.02, b + 0.02);
        out.push(BeamLine { ids, o: frame.o, u: frame.u, half, ends: [a, b], supports });
    }
    out
}

// ------------------------------------------------------------------------------------------- the rule in the model

/// The rule that stands in an element.
fn rule_of(m: &Model, schema: &Schema, id: EntityId) -> Option<J> {
    serde_json::from_str(&prop_text(m, schema, id, STEEL_SET, RULE)?).ok().filter(J::is_object)
}

/// The elements that have a rule.
/// Whether the bars of an element are laid by a rule.
pub(super) fn has_rule(m: &Model, schema: &Schema, id: EntityId) -> bool {
    rule_of(m, schema, id).is_some()
}

/// The bars that lie in a model: what each is in, its axis in the world and its diameter.
pub(super) fn lines(r: &Reader) -> Vec<(Option<EntityId>, Vec<P>, f64)> {
    rods(r).into_iter().map(|x| (x.host, x.points, x.d)).collect()
}

fn ruled(m: &Model, schema: &Schema) -> Vec<EntityId> {
    let mut out = BTreeSet::new();
    for set in m.ids_of_type("IFCPROPERTYSET") {
        if name_of(m, schema, *set).as_deref() != Some(STEEL_SET) {
            continue;
        }
        let has = attr_refs(m, schema, *set, "HasProperties").into_iter().any(|p| attr(m, schema, p, "Name").and_then(|v| v.unwrap_typed().as_text()) == Some(RULE));
        if has {
            for rel in relations_of(m, schema, *set, "IfcRelDefinesByProperties", "RelatingPropertyDefinition").unwrap_or_default() {
                out.extend(attr_refs(m, schema, rel, "RelatedObjects"));
            }
        }
    }
    out.into_iter().filter(|id| rule_of(m, schema, *id).is_some()).collect()
}

/// What the concrete of an element is made of and where it stands, as one word: another one, and the bars are laid again.
fn shape_of(m: &Model, schema: &Schema, id: EntityId) -> String {
    fn tell(m: &Model, id: EntityId, out: &mut String, depth: usize) {
        let Some(e) = m.get(id).filter(|_| depth < 24) else { return };
        let ty = e.type_name.to_ascii_uppercase();
        if ty.contains("CONTEXT") {
            return;
        }
        out.push_str(&ty);
        for a in e.attributes.iter() {
            value(m, a, out, depth);
        }
    }
    fn value(m: &Model, v: &IV, out: &mut String, depth: usize) {
        match v {
            IV::Ref(r) => tell(m, *r, out, depth + 1),
            IV::List(l) => l.iter().for_each(|x| value(m, x, out, depth)),
            IV::Real(x) => out.push_str(&format!("{:.7};", x)),
            IV::Integer(x) => out.push_str(&format!("{x};")),
            _ => {}
        }
    }
    let mut text = String::new();
    let units = ifc::geometry::units::resolve(m).ok();
    let place = |id: EntityId, out: &mut String| {
        if let Some(t) = units.as_ref().and_then(|u| ifc::product_world_transform(m, u, id).ok()) {
            t.origin.iter().chain(t.basis.iter().flatten()).for_each(|x| out.push_str(&format!("{:.5};", x + 0.0)));
        }
    };
    let mut holes = ifc::openings_of(m, schema, id).unwrap_or_default();
    holes.sort();
    for e in std::iter::once(id).chain(holes) {
        place(e, &mut text);
        if let Some(r) = attr_ref(m, schema, e, "Representation") {
            tell(m, r, &mut text, 0);
        }
    }
    crate::sha256::hex_of(text.as_bytes())[..16].to_string()
}

/// The same of an element and of the neighbours that its bars were laid by.
struct Shapes<'a> {
    m: &'a Model,
    schema: &'a Schema,
    of: HashMap<EntityId, String>,
    joints: Vec<super::ifc_joint::Joint>,
}

impl<'a> Shapes<'a> {
    fn new(m: &'a Model, schema: &'a Schema) -> Shapes<'a> {
        Shapes { m, schema, of: HashMap::new(), joints: super::ifc_joint::joints(m, schema) }
    }

    fn own(&mut self, id: EntityId) -> String {
        let (m, schema, joints) = (self.m, self.schema, &self.joints);
        self.of.entry(id).or_insert_with(|| {
            let shape = shape_of(m, schema, id);
            // a joint through it is as good as another shape: its bars are cut there
            let g = if joints.is_empty() { None } else { guid(m, schema, id) };
            let cut: Vec<String> = g.iter().flat_map(|g| super::ifc_joint::through(joints, g)).map(|j| format!("{:?} {} {}", j.n, j.h, j.low)).collect();
            if cut.is_empty() { shape } else { crate::sha256::hex_of(format!("{shape} {}", cut.join(" ")).as_bytes())[..16].to_string() }
        }).clone()
    }

    /// What stands in the model for an element with these neighbours.
    fn told(&mut self, id: EntityId, with: &[Option<EntityId>]) -> String {
        let own = self.own(id);
        if with.is_empty() {
            return own;
        }
        let all: Vec<String> = with.iter().map(|w| w.map_or("gone".into(), |w| self.own(w))).collect();
        format!("{own}-{}", &crate::sha256::hex_of(all.join(" ").as_bytes())[..16])
    }

    /// Whether the bars of an element with a rule were laid for what stands there now.
    fn same(&mut self, id: EntityId) -> bool {
        let (m, schema) = (self.m, self.schema);
        let with: Vec<Option<EntityId>> = prop_text(m, schema, id, STEEL_SET, WITH).unwrap_or_default().split_whitespace().map(|g| super::ifc_edit::find_guid(m, g).ok()).collect();
        prop_text(m, schema, id, STEEL_SET, SHAPE).is_some_and(|s| s == self.told(id, &with))
    }
}

pub(super) fn by_program(m: &Model, schema: &Schema, bar: EntityId) -> bool {
    prop_text(m, schema, bar, AUTO_SET, "Source").as_deref() == Some(SOURCE)
}

pub(super) fn frozen(m: &Model, schema: &Schema, bar: EntityId) -> bool {
    super::ifc_penetration::attr_bool_prop(m, schema, bar, STEEL_SET, FROZEN) == Some(true)
}

/// The number of a bar among those of its element, from its name.
fn number_of(m: &Model, schema: &Schema, bar: EntityId) -> u32 {
    name_of(m, schema, bar).and_then(|n| n.rsplit(['b', '.']).next().and_then(|x| x.parse().ok())).unwrap_or(0)
}

// ------------------------------------------------------------------------------------------- bars that lie

/// A bar in the world.
struct Rod {
    id: EntityId,
    host: Option<EntityId>,
    d: f64,
    points: Vec<P>,
    long: f64,
}

impl Rod {
    fn middle(&self) -> P {
        middle(&self.points)
    }
}

/// The middle of the box of a bar.
fn middle(points: &[P]) -> P {
    let (lo, hi) = points.iter().fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |b, p| ([0, 1, 2].map(|k| b.0[k].min(p[k])), [0, 1, 2].map(|k| b.1[k].max(p[k]))));
    mul(add(lo, hi), 0.5)
}

fn rods(r: &Reader) -> Vec<Rod> {
    let mut list: Vec<(EntityId, Vec<super::ifc_bar::Bar>)> = Vec::new();
    for id in ids_of(r.m, r.schema, "IfcReinforcingElement") {
        list.extend(r.bars.borrow_mut().of(id).map(|b| (id, b)));
    }
    let places = ifc::geometry::products_world_transforms(r.m, &r.units, list.iter().map(|x| x.0));
    let mut out = Vec::new();
    for ((id, bars), (_, place)) in list.iter().zip(places) {
        let Ok(t) = place else { continue };
        let host = r.host(*id);
        for b in bars {
            out.push(Rod { id: *id, host, d: 2.0 * b.radius, points: b.axis.points.iter().map(|p| apply_pt(&t, *p)).collect(), long: b.axis.length });
        }
    }
    out
}

// ------------------------------------------------------------------------------------------- laying

/// One element, or one line of beams, that is to be laid.
struct Job {
    spot: Spot,
    rule: J,
}

struct Steel {
    main: String,
    ties: String,
    stock: f64,
}

impl Steel {
    fn of(rule: &J) -> Result<Steel, ApiErr> {
        let word = |k: &str, or: &str| rule[k].as_str().map(str::trim).filter(|s| !s.is_empty() && s.len() < 40).unwrap_or(or).to_string();
        let main = word("steel", "A500C");
        Ok(Steel { ties: word("tie_steel", &main), main, stock: number(rule, "stock_m", 3.0, 100.0)? })
    }

    fn name(&self, tie: bool) -> &str {
        if tie { &self.ties } else { &self.main }
    }
}

/// The bars of a job, their ways, and the ways of those that found no free place.
type Caged = (Vec<Laid>, Vec<(Vec<P>, f64)>, Vec<(Vec<P>, f64)>);

/// The bars of a job, where they would lie among all that lies already.
fn cage_of(r: &Reader, near: &Around, job: &Job, with: &BTreeSet<EntityId>, yard: &mut Yard) -> Result<Caged, ApiErr> {
    let (rule, spot) = (&job.rule, &job.spot);
    let norm = Norm::asked(&json!({"norm": "sp63"}))?.ok_or_else(|| err("internal", "the numbers of the code cannot be read"))?;
    let steel = Steel::of(rule)?;
    let rbt = r.material(spot.id).and_then(|c| norm.rbt(&c)).unwrap_or(1.05);
    let rs = norm.rs(&steel.main).unwrap_or(435.0);
    let l0 = |d: f64| norm.anchor(d * 1000.0, rs, rbt);
    // half of the bars are lapped in one place
    let lap = |d: f64| (norm.n("lap", "pulled") * l0(d)).max(norm.n("lap", "bars") * d * 1000.0).max(norm.n("lap", "mm")) / 1000.0;
    let anchor = |d: f64| l0(d).max(norm.n("anchor", "bars") * d * 1000.0).max(norm.n("anchor", "mm")) / 1000.0;
    let set = super::ifc_joint::joints(r.m, r.schema);
    let of: Vec<EntityId> = match &spot.what { What::Thin { parts, .. } => parts.clone(), _ => vec![spot.id] };
    let mut joints: Vec<(P, f64, bool)> = Vec::new();
    for g in of.iter().filter_map(|i| guid(r.m, r.schema, *i)) {
        for j in super::ifc_joint::through(&set, &g) {
            if !joints.iter().any(|x| x.0 == j.n && x.1 == j.h) {
                joints.push((j.n, j.h, j.low));
            }
        }
    }
    let joins = Joins { stock: steel.stock, lap: &lap, joints, anchor: &anchor };
    let mm = |path: &str, a: f64, b: f64| metres(rule, path, a, b);
    let d = |path: &str| mm(path, 4.0, 50.0);
    let step = |path: &str| mm(path, 40.0, 1000.0);
    let cover = |path: &str| mm(path, 5.0, 200.0);
    let net = |key: &str| -> Result<Option<Net>, ApiErr> {
        if rule[key].is_null() { return Ok(None) }
        Ok(Some(Net { d: d(&format!("{key}.d_mm"))?, step: step(&format!("{key}.step_mm"))? }))
    };
    let few = |key: &str, least: f64| -> Result<Option<Few>, ApiErr> {
        if rule[key].is_null() { return Ok(None) }
        Ok(Some(Few { n: number(rule, &format!("{key}.n"), least, 60.0)? as usize, d: d(&format!("{key}.d_mm"))? }))
    };
    let inner = |t: f64| mandrel(t, Some(&steel.ties));
    let me = near.at(spot.id).ok_or_else(open_body)?;
    let bend = |d: f64, tie: bool| mandrel(d, Some(steel.name(tie))) + d / 2.0;
    let mut cage = Cage::new(&bend);
    match &spot.what {
        What::Thin { frame, lo, hi, parts } => {
            let wall = matches!(spot.kind, Kind::Wall { .. });
            let thick = (hi - lo) * 1000.0;
            let far = if wall { norm.n("far", "level_mm") } else if thick <= norm.n("far", "thin_h_mm") + 1.0 { norm.n("far", "thin_mm") } else { (norm.n("far", "depths") * thick).min(norm.n("far", "level_mm")) } / 1000.0;
            let (nets, outer, cover, side, edges) = if wall {
                let (up, along) = (net("upright")?, net("level")?);
                let (Some(up), Some(along)) = (up, along) else { return Err(Refusal::bad("rule_value", "a wall needs both \"upright\" and \"level\" bars").param("upright").into()) };
                let c = cover("cover_mm")?;
                if number(rule, "nets", 1.0, 2.0)? < 1.5 {
                    // one net in the middle of a thin wall: where its bars cross is the middle
                    ([Some([along, up]), None], [0, 0], [(hi - lo) / 2.0 - along.d, c], c, false)
                } else {
                    ([Some([along, up]), Some([along, up])], [0, 0], [c, c], c, rule["edges"].as_bool().unwrap_or(true))
                }
            } else {
                let one = |k: &str| net(k).map(|n| n.map(|n| [n, n]));
                // the lower bars go along the first way below, the upper ones along the second way above: each way has one net near
                // the face and one further from it
                ([one("bottom")?, one("top")?], [0, 1], [cover("under_mm")?.max(heads(near, me)), cover("over_mm")?], cover("side_mm")?, rule["edges"].as_bool().unwrap_or(true))
            };
            let cut: Vec<Vec<[P; 3]>> = parts.iter().filter_map(|p| near.at(*p)).map(|c| net_of(r.m, r.schema, c)).collect::<Result<_, _>>()?;
            let raft = matches!(spot.kind, Kind::Slab { ground: true, .. });
            let pulled = usize::from(!raft);
            let more = if wall || rule["columns"].is_null() { None } else { Some(Net { d: d("columns.d_mm")?, step: step("columns.step_mm")? }) };
            let heads = match more {
                Some(_) => {
                    let reach = if rule["columns"]["reach_mm"].is_null() { None } else { Some(mm("columns.reach_mm", 100.0, 10_000.0)?) };
                    let plans: Vec<Region> = cut.iter().filter_map(|c| Region::of(&slice(c, frame, (lo + hi) / 2.0), HOLE)).collect();
                    Region::joined(&plans).map_or_else(Vec::new, |r| heads_at(near, frame, *lo, *hi, raft, &r, reach))
                }
                None => Vec::new(),
            };
            let mut cover = cover;
            if let (Some(more), Some(n), false) = (more, nets[pulled], heads.is_empty()) {
                // the thickest bar has the cover that is asked for, the others more
                cover[pulled] += (more.d - n[outer[pulled]].d).max(0.0);
            }
            let all: f64 = cover[0] + cover[1] + nets.iter().flatten().flatten().map(|n| n.d).sum::<f64>();
            if hi - lo < all + 0.01 {
                return Err(Refusal::bad("bars_too_thick", format!("the bars and the concrete over them need {} mm, and there are {}", (all * 1000.0).round(), ((hi - lo) * 1000.0).round())).into());
            }
            let at = |k: usize| {
                let off = cover[k] + nets[k].map_or(0.006, |n| n[0].d.min(n[1].d) / 2.0) + 1.3e-4;
                let regions: Vec<Region> = cut.iter().map(|c| Region::of(&slice(c, frame, if k == 0 { lo + off } else { hi - off }), HOLE).ok_or_else(open_body)).collect::<Result<_, _>>()?;
                Region::joined(&regions).ok_or_else(open_body)
            };
            let region = [at(0)?, at(1)?];
            let grow = if wall { wall_above(near, spot.id, frame, *lo, *hi, &region[0]).map_or(0.0, |floor| floor + lap(nets[0].map_or(0.012, |n| n[1].d))) } else { 0.0 };
            let grow = (grow * 100.0).ceil() / 100.0;
            let capped = wall && slab_over(near, spot.id, frame, *lo, *hi, &region[0]);
            // what stands in the wall with upright bars of its own: columns, and in a corner the wall that comes first
            let within: Vec<Solid> = if wall {
                let mine = Cube { lo: me.lo, hi: [me.hi[0], me.hi[1], me.hi[2] + grow] };
                near.casts.iter().filter(|c| with.contains(&c.id) && (c.kind == "column" || c.kind == "wall" && c.id < spot.id) && mine.meets(&Cube { lo: c.lo, hi: c.hi })).inspect(|c| near.meet(c)).map(|c| Solid { cube: Cube { lo: c.lo, hi: c.hi }, closed: true, tris: c.tris.clone() }).collect()
            } else {
                Vec::new()
            };
            let taken = |p: P| within.iter().any(|s| inside(p, s));
            // the walls that its ends meet: its bars are tied into them
            let met: Vec<Solid> = if wall {
                let mine = Cube { lo: me.lo, hi: me.hi }.grown(0.03);
                let across = |c: &Near| super::ifc_bar_region::frame_of(&c.tris, UP).is_some_and(|f| { let long = |w: P| { let (a, b) = c.tris.iter().flatten().map(|p| dot(*p, w)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x))); b - a }; let along = if long(f.u) >= long(f.v) { f.u } else { f.v }; dot(along, frame.u).abs() < 0.8 });
                near.casts.iter().filter(|c| with.contains(&c.id) && c.kind == "wall" && c.id != spot.id && mine.meets(&Cube { lo: c.lo, hi: c.hi }) && across(c)).inspect(|c| near.meet(c)).map(|c| Solid { cube: Cube { lo: c.lo, hi: c.hi }, closed: true, tris: c.tris.clone() }).collect()
            } else {
                Vec::new()
            };
            let beyond = |p: P, way: P| {
                let mine = |q: P| met.iter().any(|s| inside(q, s));
                // the seam between two bodies is in neither: two steps in the open end it
                let mut last = 0.0;
                for i in 1..=60 {
                    let far = f64::from(i) * 0.01;
                    if mine(add(p, mul(way, far))) { last = far } else if far - last > 0.015 { break }
                }
                // more than a wall is thick goes along it, and is no end
                if last < 0.005 || last > 0.59 {
                    return 0.0;
                }
                let (mut a, mut b) = (last, last + 0.01);
                for _ in 0..8 {
                    let c = (a + b) / 2.0;
                    if mine(add(p, mul(way, c))) { a = c } else { b = c }
                }
                // to a tenth of a millimetre
                (a * 1e4).round() / 1e4
            };
            Plate { taken: &taken, beyond: &beyond, frame: *frame, lo: *lo, hi: *hi, region, nets, outer, cover, side, edges, grow, heads, more, pulled, beams: if wall { Vec::new() } else { beams_under(near, with, frame, *lo, *hi) }, far, capped, stands: wall, joins }.lay(yard, &mut cage);
        }
        What::Flights { shapes, .. } => {
            let need = |key: &str| net(key)?.ok_or_else(|| ApiErr::from(Refusal::bad("rule_value", "a stair needs \"bottom\" and \"cross\" bars").param(key)));
            let (lower, across, upper) = (need("bottom")?, need("cross")?, net("top")?);
            let (under, over, side) = (cover("under_mm")?, cover("over_mm")?, cover("side_mm")?);
            let ends = number(rule, "ends_pct", 5.0, 100.0)? / 100.0;
            let mine = Cube { lo: me.lo, hi: me.hi }.grown(0.03);
            let round: Vec<Solid> = near.casts.iter().filter(|c| c.id != spot.id && mine.meets(&Cube { lo: c.lo, hi: c.hi })).inspect(|c| near.meet(c)).map(|c| Solid { cube: Cube { lo: c.lo, hi: c.hi }, closed: true, tris: c.tris.clone() }).collect();
            let beyond = |p: P, way: P| {
                let mut last = 0.0;
                for i in 1..=250 {
                    let far = f64::from(i) * 0.01;
                    let q = add(p, mul(way, far));
                    // the seam between two bodies is in neither
                    if round.iter().any(|s| inside(q, s)) { last = far } else if far - last > 0.025 { break }
                }
                last
            };
            // how far the stair itself goes on
            let own: Vec<Solid> = super::ifc_bar_turn::closed(&me.tris).into_iter().map(|tris| { let cube = Cube::of(tris.iter().flatten().copied()); Solid { cube, closed: true, tris } }).collect();
            let beside = |p: P, way: P| (1..=600).map(|i| f64::from(i) * 0.01).take_while(|far| [0.0, 0.004].iter().any(|x| own.iter().any(|s| inside(add(p, mul(way, far + x)), s)))).last().unwrap_or(0.0);
            let mut along = Vec::new();
            for (i, s) in shapes.iter().enumerate() {
                let thick = s.sizes()[0];
                let all = under + over + 2.0 * across.d + lower.d + upper.map_or(0.0, |n| n.d);
                if thick < all + 0.01 {
                    return Err(Refusal::bad("bars_too_thick", format!("the bars and the concrete over them need {} mm, and there are {}", (all * 1000.0).round(), (thick * 1000.0).round())).into());
                }
                // in a landing that it has in common with a flight that goes another way its bars lie over those of that one
                let lift = s.parts.iter().map(|p| {
                    let m = s.frame.from([(p.a[0] + p.b[0]) / 2.0, (p.a[1] + p.b[1]) / 2.0 + p.thick / 2.0, (s.wide[0] + s.wide[1]) / 2.0]);
                    let under_other = s.turned && !p.slopes() && shapes[..i].iter().any(|o| {
                        let q = o.frame.to(m);
                        dot(o.frame.u, s.frame.u).abs() < 0.3 && q[2] > o.wide[0] && q[2] < o.wide[1] && o.parts.iter().any(|r| !r.slopes() && q[0] > r.a[0] - 0.4 && q[0] < r.b[0] + 0.4 && (r.a[1] - p.a[1]).abs() < 0.05)
                    });
                    if under_other { [lower.d, upper.map_or(0.0, |n| n.d)] } else { [0.0; 2] }
                }).collect();
                let f = Flight { shape: s, lower, upper, cross: across, under, over, side, ends, anchor: &anchor, lap: &lap, stock: steel.stock, beyond: &beyond, beside: &beside, lift };
                let deep = f.lay_along(yard, &mut cage);
                along.push((f, deep));
            }
            for (f, deep) in along {
                f.lay_across(deep, yard, &mut cage);
            }
        }
        What::Pad { frame, half, lo, hi } => {
            let (n, c) = (net("bars")?.ok_or_else(|| ApiErr::from(Refusal::bad("rule_value", "a footing needs \"bars\"").param("bars")))?, cover("cover_mm")?);
            let under = c.max(heads(near, me));
            let up = mm("up_mm", 0.0, 5000.0)?.min(hi - lo - under - c - n.d);
            let t = d("ring_d_mm")?;
            Pad { frame: *frame, half: *half, lo: *lo, net: n, up: if up < 0.05 { 0.0 } else { up }, rings: number(rule, "rings", 0.0, 50.0)? as usize, ring: t, under, cover: c, inner: inner(t) }.lay(yard, &mut cage);
        }
        What::Post { frame, section, lo, hi } => {
            let bars = few("bars", 4.0)?.ok_or_else(|| ApiErr::from(Refusal::bad("rule_value", "a column needs \"bars\"").param("bars")))?;
            let (t, c) = (d("ties.d_mm")?, cover("cover_mm")?);
            let half = match section { Section::Rect(h) => *h, Section::Round(r) => [*r, *r] };
            // room between the bars of one side
            let more = super::ifc_bar_lay::sides_of(bars.n, half);
            for k in 0..2 {
                let (has, need) = (((2.0 * (half[k] - c - t) - bars.d) / (more[k] + 1) as f64 - bars.d) * 1000.0, norm.n("gap", "upright").max(bars.d * 1000.0));
                if has < need - 0.5 && matches!(section, Section::Rect(_)) {
                    return Err(no_room(bars, has, need));
                }
            }
            if let Section::Round(r) = section {
                let has = 2.0 * (r - c - t - bars.d / 2.0) * exact::sin(std::f64::consts::PI / bars.n as f64) - bars.d;
                if bars.n < 6 || has * 1000.0 < norm.n("gap", "upright").max(bars.d * 1000.0) - 0.5 {
                    return Err(if bars.n < 6 { Refusal::bad("rule_value", "a number of the rule goes from 6 to 60").param("bars.n").into() } else { no_room(bars, has * 1000.0, norm.n("gap", "upright")) });
                }
            }
            let axis = Frame { ..*frame };
            let (above, below) = stack(near, spot.id, &axis, *lo, *hi);
            // under a roof that slopes the bars end where the lowest of them has to
            let at = half.map(|h| (h - c).max(0.0) * if matches!(section, Section::Round(_)) { 0.7 } else { 1.0 });
            let edges = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|s: P2| Frame { o: add(frame.o, add(mul(frame.u, s[0] * at[0]), mul(frame.v, s[1] * at[1]))), ..*frame });
            let corners = edges.map(|f| stack(near, spot.id, &f, *lo, *hi));
            let above = match above {
                Above::End { top } => Above::End { top: corners.iter().map(|x| match x.0 { Above::End { top } => top, Above::Column { floor } => floor }).fold(top, f64::min) },
                column => column,
            };
            // and over a beam that is narrower than the column they stand in the slab
            let below = match below {
                Below::Footing { bottom, of } => corners.iter().fold(Below::Footing { bottom, of }, |a, x| match (a, &x.1) {
                    (Below::Footing { bottom, .. }, Below::Footing { bottom: b, of }) if *b > bottom + 1e-6 => Below::Footing { bottom: *b, of: *of },
                    (a, _) => a,
                }),
                other => other,
            };
            let big = 2.0 * half[0].max(half[1]);
            let head = big.max(0.5).min((hi - lo) / 3.0);
            let lapped = lap(bars.d);
            let mut solid = None;
            let (from, leg) = match below {
                Below::Column | Below::Nothing => (*lo, 0.0),
                // over the place for the bars along the bottom of the footing, or on those that are there
                Below::Footing { bottom, of } => {
                    solid = near.at(of).map(|c| Solid { cube: Cube { lo: c.lo, hi: c.hi }, closed: true, tris: c.tris.clone() });
                    (bottom + (norm.n("cover", "ground") / 1000.0).max(near.at(of).map_or(0.0, |c| heads(near, c))) + 0.024 + bars.d / 2.0, (((10.0 * bars.d).max(0.15)) * 100.0).ceil() / 100.0)
                }
            };
            // the slabs that the column goes through or reaches into, with a part of its section at least
            let mut floors: Vec<[f64; 2]> = Vec::new();
            for f in edges.iter().chain([frame]) {
                for (a, b, c) in near.along(f, &[spot.id]).into_iter().filter(|x| matches!(x.2.kind, "slab" | "roof") && x.0 < hi - 1e-3 && x.1 > lo + 1e-3) {
                    near.meet(c);
                    floors.push([a, b]);
                }
            }
            floors.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
            floors.dedup_by(|b, a| { let one = b[0] < a[1] + 0.05; if one { a[1] = a[1].max(b[1]) } one });
            let holds = |p: P| solid.as_ref().is_some_and(|s| inside(p, s));
            let (to, floor) = match above {
                Above::Column { floor } => (floor + (lapped * 100.0).ceil() / 100.0, Some(floor)),
                Above::End { top } => (top - 0.025, None),
            };
            let foot = if matches!(below, Below::Column) { lapped.max(head) } else { head };
            Post {
                frame: axis,
                section: match section { Section::Rect(h) => Section::Rect(*h), Section::Round(r) => Section::Round(*r) },
                lo: *lo, hi: *hi, floors, from, leg, to, floor,
                near: [foot.min((hi - lo) * 0.6), head],
                n: bars.n, d: bars.d, tie: t, step: step("ties.step_mm")?, dense: step("ties.dense_mm")?, cover: c, inner: inner(t).max(bars.d / 2.0), holds: &holds,
            }
            .lay(yard, &mut cage);
        }
        What::Line { frame, half, lo, hi, parts } => {
            let need = |key: &str| few(key, 2.0)?.ok_or_else(|| ApiErr::from(Refusal::bad("rule_value", "a beam needs \"top\" and \"bottom\" bars").param(key)));
            let (top, bottom) = (need("top")?, need("bottom")?);
            let (t, beside) = (d("ties.d_mm")?, cover("beside_mm")?);
            let over = few("supports", 1.0)?;
            let span = few("spans", 1.0)?;
            for (main, more, key) in [(top, over, "top"), (bottom, span, "bottom")] {
                let n = main.n + more.map_or(0, |m| m.n);
                let thick = main.d.max(more.map_or(0.0, |m| m.d));
                let (has, need) = ((2.0 * (half - beside - t - inner(t).max(main.d / 2.0)) / (n - 1) as f64 - thick) * 1000.0, norm.n("gap", key).max(thick * 1000.0));
                if has < need - 0.5 {
                    return Err(no_room(Few { n, d: thick }, has, need));
                }
            }
            let ids: Vec<EntityId> = parts.iter().map(|p| p.0).collect();
            let (a, b) = (parts[0].1[0], parts[parts.len() - 1].1[1]);
            let holds = supports(near, frame, [*lo, *hi], *half, &ids, a - 0.02, b + 0.02);
            // the outer supports hold the ends of the bars
            let from = holds.first().filter(|s| s[0] < a && s[1] > a - 0.02).map_or(a, |s| s[0]);
            let to = holds.last().filter(|s| s[1] > b && s[0] < b + 0.02).map_or(b, |s| s[1]);
            let supports: Vec<[f64; 2]> = holds.into_iter().filter(|s| s[1] > from && s[0] < to).collect();
            // the concrete that the ends of the bars may be in
            let (p, q) = (frame.from([from - 0.1, 0.0, *lo]), frame.from([to + 0.1, 0.0, *hi]));
            let box_of = Cube::of([p, q]).grown(half + 0.05);
            let round: Vec<Solid> = near.casts.iter().map(|c| (Cube { lo: c.lo, hi: c.hi }, c)).filter(|(b, c)| b.meets(&box_of) && !matches!(c.kind, "slab" | "roof" | "stair")).map(|(cube, c)| Solid { cube, closed: true, tris: c.tris.clone() }).collect();
            let holds = |p: P| round.iter().any(|s| inside(p, s));
            Line {
                frame: *frame, half: *half, lo: *lo, hi: *hi, from, to, supports, holds: &holds, top, bottom, over, span,
                side: if rule["side_d_mm"].is_null() { None } else { Some(d("side_d_mm")?) },
                tie: t, near: step("ties.near_mm")?, between: step("ties.between_mm")?,
                cover: [cover("under_mm")?.max(heads(near, me)), cover("over_mm")?], beside, inner: inner(t).max(top.d.max(bottom.d) / 2.0), joins,
            }
            .lay(yard, &mut cage);
        }
    }
    let ways = cage.ways();
    Ok((cage.bars, ways, cage.stuck))
}

/// How high over the lower face of a footing the heads of its piles end: the bars lie on them and not in them.
fn heads(near: &Around, me: &Near) -> f64 {
    let mine = Cube { lo: me.lo, hi: me.hi };
    let piles = near.casts.iter().filter(|c| c.kind == "pile" && mine.meets(&Cube { lo: c.lo, hi: c.hi }) && c.lo[2] < me.lo[2] && c.hi[2] > me.lo[2] + 1e-3 && c.hi[2] < me.lo[2] + 0.4 * (me.hi[2] - me.lo[2]));
    piles.inspect(|c| near.meet(c)).map(|c| c.hi[2] - me.lo[2]).fold(0.0, f64::max)
}

/// The beams with bars that a slab lies on, those that go along one of its ways.
fn beams_under(near: &Around, with: &BTreeSet<EntityId>, f: &Frame, lo: f64, hi: f64) -> Vec<Under> {
    let mut out = Vec::new();
    for c in near.casts.iter().filter(|c| matches!(c.kind, "beam" | "member") && with.contains(&c.id)) {
        let Ok((g, half, _, ends)) = level(c) else { continue };
        let way = if dot(g.u, f.u).abs() > 0.999 { 0 } else if dot(g.u, f.v).abs() > 0.999 { 1 } else { continue };
        let [a, b] = span(&c.tris, f.n);
        // its top is in the slab or right under it
        if b < lo - 0.02 || b > hi + 0.02 || a > lo - 0.02 {
            continue;
        }
        near.meet(c);
        let ends = ends.map(|x| f.to(add(g.o, mul(g.u, x)))[way]);
        let middle = f.to(add(g.o, mul(g.u, (span(&c.tris, g.u)[0] + span(&c.tris, g.u)[1]) / 2.0)))[1 - way];
        out.push(Under { way, across: [middle - half, middle + half], run: [ends[0].min(ends[1]), ends[0].max(ends[1])], deep: b > lo + 0.05 });
    }
    // beams that go on over a support are one
    out.sort_by(|a, b| a.way.cmp(&b.way).then(((a.across[0] * 100.0).round()).total_cmp(&(b.across[0] * 100.0).round())).then(a.run[0].total_cmp(&b.run[0])));
    out.dedup_by(|b, a| {
        let same = a.way == b.way && a.deep == b.deep && (a.across[0] - b.across[0]).abs() < 0.01 && (a.across[1] - b.across[1]).abs() < 0.01 && b.run[0] - a.run[1] < SUPPORT;
        if same {
            a.run[1] = a.run[1].max(b.run[1]);
        }
        same
    });
    out
}

/// The columns that a slab hangs on, or that stand on a raft, where no beam takes the load to them; and how far the bars over them
/// go past their faces: `reach`, or three tenths of the clear span to the next column (ACI 318-19, 8.7.4.1.3; the Russian code leaves it
/// to the calculation).
fn heads_at(near: &Around, f: &Frame, lo: f64, hi: f64, raft: bool, region: &Region, reach: Option<f64>) -> Vec<Head> {
    let flat = |c: &Near| [f.u, f.v, f.n].map(|w| span(&c.tris, w).map(|x| x - dot(f.o, w)));
    let there = |b: &[[f64; 2]; 3], least: f64| {
        let [low, high] = b[2];
        if raft { high > hi + least && low < hi + 0.02 && low > lo - 1.0 } else { low < lo - least && high > lo - 0.02 && high < hi + 6.0 }
    };
    let beams: Vec<_> = near.casts.iter().filter(|c| matches!(c.kind, "beam" | "member")).map(flat).filter(|b| there(b, 0.05)).collect();
    let mut posts: Vec<(P2, P2)> = Vec::new();
    for c in near.casts.iter().filter(|c| c.kind == "column") {
        let b = flat(c);
        let at = [0, 1].map(|k| (b[k][0] + b[k][1]) / 2.0);
        if !there(&b, 0.3) || !region.holds(at) || beams.iter().any(|m| (0..2).all(|k| at[k] > m[k][0] - 0.02 && at[k] < m[k][1] + 0.02)) {
            continue;
        }
        near.meet(c);
        posts.push((at, [0, 1].map(|k| (b[k][1] - b[k][0]) / 2.0)));
    }
    let up = |x: f64| (x * 20.0 - 1e-6).ceil() / 20.0;
    let clear = |i: usize, way: usize| -> Option<f64> {
        let (at, half) = posts[i];
        // the nearest of those in this row, on either side; the longer of the two spans
        let side = |s: f64| {
            posts.iter().enumerate().filter(|(j, _)| *j != i).filter_map(|(_, (p, h))| {
                let (along, across) = ((p[way] - at[way]) * s, (p[1 - way] - at[1 - way]).abs());
                (along > 0.5 && across < 0.35 * along).then(|| along - half[way] - h[way])
            }).min_by(f64::total_cmp)
        };
        [side(1.0), side(-1.0)].into_iter().flatten().max_by(f64::total_cmp)
    };
    (0..posts.len())
        .map(|i| {
            let (at, half) = posts[i];
            let own = [0, 1].map(|way| clear(i, way));
            // a column that stands alone in its row: as far as the other way, or six times the slab is thick
            let of = |way: usize| reach.unwrap_or_else(|| up(own[way].or(own[1 - way]).map_or(6.0 * (hi - lo), |l| 0.3 * l).max(3.0 * (hi - lo))));
            Head { at, half, reach: [of(0), of(1)] }
        })
        .collect()
}

fn no_room(few: Few, has: f64, needs: f64) -> ApiErr {
    Refusal::bad("bars_do_not_fit", format!("{} bars of {} mm do not fit side by side: {} mm are left between them, and {} are needed", few.n, (few.d * 1000.0).round(), has.round(), needs.round())).param("n").into()
}

/// How high the floor is over the upper edge of a wall that another wall stands on; nothing where none does.
fn wall_above(near: &Around, id: EntityId, f: &Frame, lo: f64, hi: f64, r: &Region) -> Option<f64> {
    let b = r.bounds();
    let top = b[1][1];
    let mut found: Vec<f64> = Vec::new();
    for s in [0.2, 0.5, 0.8] {
        let u = b[0][0] + (b[1][0] - b[0][0]) * s;
        let axis = Frame { o: f.from([u, 0.0, (lo + hi) / 2.0]), u: f.u, v: f.n, n: f.v };
        // up through the slab that lies on it
        let mut z = top;
        for (a, e, c) in near.along(&axis, &[id]) {
            if a > z + 0.02 {
                break;
            }
            if c.kind == "wall" && a > top - 0.02 {
                near.meet(c);
                found.push(a.max(z) - top);
                break;
            }
            if e > z && matches!(c.kind, "slab" | "roof" | "beam" | "member") {
                near.meet(c);
                z = e;
            }
        }
    }
    (found.len() >= 2).then(|| found.iter().copied().fold(0.0, f64::max))
}

/// Whether a slab lies on the upper edge of a wall, or goes through it.
fn slab_over(near: &Around, id: EntityId, f: &Frame, lo: f64, hi: f64, r: &Region) -> bool {
    let b = r.bounds();
    let top = b[1][1];
    let found = [0.2, 0.5, 0.8].iter().filter(|s| {
        let axis = Frame { o: f.from([b[0][0] + (b[1][0] - b[0][0]) * *s, 0.0, (lo + hi) / 2.0]), u: f.u, v: f.n, n: f.v };
        near.along(&axis, &[id]).iter().find(|(a, e, c)| matches!(c.kind, "slab" | "roof") && *a < top + 0.03 && *e > top - 0.1).map(|x| near.meet(x.2)).is_some()
    });
    found.count() >= 2
}

enum Above {
    /// Another column begins at this height.
    Column { floor: f64 },
    /// The concrete ends here.
    End { top: f64 },
}

enum Below {
    Column,
    Footing { bottom: f64, of: EntityId },
    Nothing,
}

/// What a column stands on and what stands on it.
fn stack(near: &Around, id: EntityId, f: &Frame, lo: f64, hi: f64) -> (Above, Below) {
    let all = near.along(f, &[id]);
    let mut above = Above::End { top: hi };
    let mut z = hi;
    for (a, b, c) in &all {
        if *b <= z + 1e-6 || *a > z + 0.02 {
            continue;
        }
        if c.kind == "column" && *a > hi - 0.02 {
            near.meet(c);
            above = Above::Column { floor: a.max(z) };
            break;
        }
        // a wall or a deep beam beside the column is no floor over it
        if matches!(c.kind, "slab" | "roof" | "beam" | "member" | "footing") {
            near.meet(c);
            z = *b;
            above = Above::End { top: z };
        }
    }
    let mut below = Below::Nothing;
    let mut z = lo;
    for (a, b, c) in all.iter().rev() {
        if *a >= z - 1e-6 || *b < z - 0.02 {
            continue;
        }
        match c.kind {
            "column" if *b < lo + 0.02 => {
                near.meet(c);
                below = Below::Column;
                break;
            }
            "slab" | "footing" | "beam" | "member" | "roof" => {
                near.meet(c);
                z = *a;
                below = Below::Footing { bottom: z, of: c.id };
                if c.kind == "footing" {
                    break;
                }
            }
            _ => {}
        }
    }
    (above, below)
}

// ------------------------------------------------------------------------------------------- the edit

/// What a job did.
#[derive(Default)]
struct Told {
    laid: usize,
    kept: usize,
    changed: usize,
    created: usize,
    deleted: usize,
    frozen: usize,
    stuck: usize,
    kg: [f64; 2],
    /// The neighbours that bars go on into: how many, and how far.
    into: BTreeMap<EntityId, (usize, f64)>,
}

/// The bars that end in the concrete of a neighbour: in which, and how much of each lies out of its own element.
fn beyond(near: &Around, own: &BTreeSet<EntityId>, plans: &BTreeMap<EntityId, Plan>) -> BTreeMap<EntityId, (usize, f64)> {
    let mut built: HashMap<EntityId, Vec<Solid>> = HashMap::new();
    // a stair may be several bodies that touch, and a point is asked of each
    let mut holds = |c: &Near, p: P| {
        (0..3).all(|k| p[k] > c.lo[k] - 1e-6 && p[k] < c.hi[k] + 1e-6)
            && built
                .entry(c.id)
                .or_insert_with(|| super::ifc_bar_turn::closed(&c.tris).into_iter().map(|tris| Solid { cube: Cube::of(tris.iter().flatten().copied()), closed: true, tris }).collect())
                .iter()
                .any(|s| inside(p, s))
    };
    let mut out: BTreeMap<EntityId, (usize, f64)> = BTreeMap::new();
    let homes: Vec<&Near> = own.iter().filter_map(|id| near.at(*id)).collect();
    for b in own.iter().filter_map(|h| plans.get(h)).flat_map(|p| &p.bars).filter(|b| !b.ring && b.points.len() > 1) {
        let back: Vec<P> = b.points.iter().rev().copied().collect();
        for way in [&b.points, &back] {
            if homes.iter().any(|c| holds(c, way[0])) {
                continue;
            }
            let Some(c) = near.casts.iter().find(|c| !own.contains(&c.id) && holds(c, way[0])) else { continue };
            // from its end back to where it is in its own concrete again
            let mut far = 0.0;
            'way: for w in way.windows(2) {
                let long = len(sub(w[1], w[0]));
                let n = (long / 0.01).ceil().max(1.0) as usize;
                for i in 1..=n {
                    let t = i as f64 / n as f64;
                    if homes.iter().any(|c| holds(c, add(mul(w[0], 1.0 - t), mul(w[1], t)))) {
                        far += long * (i as f64 - 0.5) / n as f64;
                        break 'way;
                    }
                }
                far += long;
            }
            let e = out.entry(c.id).or_default();
            *e = (e.0 + 1, e.1.max(far));
        }
    }
    out
}

/// Whether an element was made by SIKKATU, which lays the bars of its houses itself.
fn laid_there(m: &Model, schema: &Schema, id: EntityId) -> bool {
    // the slabs of a roof are parts of it, and the roof has the mark
    [Some(id), super::ifc_takeoff::whole_of(m, schema, id)].into_iter().flatten().any(|e| super::ifc_mep::from_sikkatu(m, schema, e))
}

/// Bars are laid in concrete: refused for an element of something else, or of which only a layer is concrete. One that says
/// nothing of its material is taken for concrete.
fn of_concrete(r: &Reader, id: EntityId) -> Result<(), ApiErr> {
    let share = super::ifc_concrete::share(r.m, r.schema, id)?;
    if share < 0.85 {
        return Err(refuse("concrete_in_part", format!("only {} % of the thickness is concrete: bars are laid in elements that are all of it", (share * 100.0).round())));
    }
    Ok(())
}

fn full_rule(spot: &Spot, had: Option<&J>, asked: &J) -> Result<J, ApiErr> {
    let norm = Norm::asked(&json!({"norm": "sp63"}))?.ok_or_else(|| err("internal", "the numbers of the code cannot be read"))?;
    let base = least(&spot.kind, norm);
    // a rule for something else, before the element became what it is, says nothing
    let base = match had.filter(|h| h["kind"] == base["kind"]) {
        Some(h) => merged(&base, h)?,
        None => base,
    };
    let mut out = merged(&base, asked)?;
    match &out["columns"] {
        J::Bool(false) => out["columns"] = J::Null,
        // the numbers that nobody named are those of the net that they lie beside
        J::Bool(true) | J::Object(_) if spot.kind.word() == "slab" => {
            let net = if matches!(spot.kind, Kind::Slab { ground: true, .. }) { "bottom" } else { "top" };
            let of = |k: &str, or: f64| out[net][k].as_f64().unwrap_or(or);
            let own = json!({"d_mm": of("d_mm", 12.0), "step_mm": of("step_mm", 200.0), "reach_mm": null, "with": net});
            out["columns"] = merged(&own, if out["columns"].is_object() { &out["columns"] } else { &J::Null })?;
            out["columns"]["with"] = json!(net);
        }
        _ => {}
    }
    out["kind"] = json!(spot.kind.word());
    Ok(out)
}

/// The elements whose bars go by one rule with those of `spot`: its like in the whole model.
fn such(r: &Reader, near: &Around, spot: &Spot) -> Vec<Spot> {
    let mut seen: BTreeSet<EntityId> = spot.hosts().into_iter().collect();
    let kind = near.at(spot.id).map(|c| c.kind);
    let mut out = Vec::new();
    for c in near.casts.iter().filter(|c| Some(c.kind) == kind || matches!((kind, c.kind), (Some("slab"), "roof") | (Some("roof"), "slab"))) {
        if seen.contains(&c.id) || laid_there(r.m, r.schema, c.id) || of_concrete(r, c.id).is_err() {
            continue;
        }
        if let Ok(o) = describe(r, near, c.id) {
            seen.extend(o.hosts());
            if spot.like(&o) {
                out.push(o);
            }
        }
    }
    out
}

pub(super) fn lay_rebar(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let r = Reader::new(m, schema, false)?;
    let flag = |k: &str| p.get(k).and_then(J::as_bool).unwrap_or(false);
    if laid_there(m, schema, target) {
        return Err(refuse("sikkatu_lays", "the bars of a house from SIKKATU are laid by SIKKATU: they come with its next release"));
    }
    of_concrete(&r, target)?;
    let many = p.get("all").is_some_and(|x| x.as_bool().unwrap_or(!x.is_null()));
    let near = Around::of(&r, &BTreeSet::from([target]), many);
    let spot = describe(&r, &near, target)?;
    let had = spot.hosts().iter().find_map(|h| rule_of(m, schema, *h));
    let asked = p.get("rule").cloned().unwrap_or(J::Null);
    let mut spots = vec![spot];
    match p.get("all") {
        None | Some(J::Null | J::Bool(false)) => {}
        Some(J::Bool(true)) => spots.extend(such(&r, &near, &spots[0])),
        Some(x) if x.as_str() == Some("alike") => spots.extend(such(&r, &near, &spots[0])),
        Some(x) => return Err(Refusal::bad("param_bad_value", format!("\"all\": {x} is neither true nor false")).param("all").into()),
    }
    if flag("remove") {
        let hosts: BTreeSet<EntityId> = spots.iter().flat_map(Spot::hosts).collect();
        drop(r);
        return remove(m, schema, &hosts, t);
    }
    let rule = full_rule(&spots[0], had.as_ref(), &asked)?;
    let jobs: Vec<Job> = spots
        .into_iter()
        .map(|spot| {
            let was = spot.hosts().iter().find_map(|h| rule_of(m, schema, *h));
            // places that were cleared by hand stay so in their own element
            let mut rule = rule.clone();
            match was.as_ref().and_then(|w| w.get("without")) {
                Some(w) if asked.get("without").is_none() => rule["without"] = w.clone(),
                _ if asked.get("without").is_none() => { rule.as_object_mut().map(|o| o.remove("without")); }
                _ => {}
            }
            Job { spot, rule }
        })
        .collect();
    let elements: usize = jobs.iter().map(|j| j.spot.hosts().len()).sum();
    let rows = compared(had.as_ref(), &rule);
    let as_it_is = if flag("replace") { None } else { lies_so(&r, &jobs) };
    drop(r);
    let told = match as_it_is {
        Some(told) => told,
        None => run(m, schema, &near, jobs, flag("replace"), t)?,
    };
    let mut out = told_json(&told, elements);
    let mut into: Vec<(EntityId, (usize, f64))> = told.into.iter().map(|x| (*x.0, *x.1)).collect();
    into.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
    out["into"] = into.into_iter().map(|(id, (n, far))| json!({"guid": guid(m, schema, id), "name": name_of(m, schema, id), "bars": n, "reach": (far * 100.0).round() / 100.0 + 0.0})).collect();
    out["rule"] = rule;
    out["amounts"] = rows;
    t.info.insert("rebar".into(), out);
    Ok(())
}

/// What there is, when all of the jobs were laid by these rules for the concrete that is there now: then nothing is to be done.
fn lies_so(r: &Reader, jobs: &[Job]) -> Option<Told> {
    let (m, schema) = (r.m, r.schema);
    let mut shapes = Shapes::new(m, schema);
    for j in jobs {
        let text = j.rule.to_string();
        // a column that is new under it is none of its neighbours yet
        if !j.rule["columns"].is_null() {
            return None;
        }
        if !j.spot.hosts().into_iter().all(|h| prop_text(m, schema, h, STEEL_SET, RULE).as_deref() == Some(&text) && shapes.same(h)) {
            return None;
        }
    }
    let hosts: BTreeSet<EntityId> = jobs.iter().flat_map(|j| j.spot.hosts()).collect();
    let mut told = Told::default();
    for b in bars_in(r, &hosts).into_values().flatten() {
        if !by_program(m, schema, b) {
            continue;
        }
        if frozen(m, schema, b) {
            told.frozen += 1;
            continue;
        }
        told.laid += 1;
        told.kg[0] += r.bars.borrow_mut().of(b).into_iter().flatten().map(|x| mass(2.0 * x.radius, x.axis.length)).sum::<f64>();
    }
    (told.kept, told.kg[1]) = (told.laid, told.kg[0]);
    Some(told)
}

fn told_json(told: &Told, elements: usize) -> J {
    let r2 = |x: f64| (x * 100.0).round() / 100.0 + 0.0;
    json!({
        "elements": elements, "laid": told.laid, "kept": told.kept, "changed": told.changed, "created": told.created, "deleted": told.deleted, "frozen": told.frozen, "stuck": told.stuck,
        "kg": {"before": r2(told.kg[0]), "after": r2(told.kg[1])}, "strength": "not_checked",
    })
}

/// The turn of a kind of element, as `Kind::turn` has it.
fn turn_of(kind: &str) -> u8 {
    match kind {
        "column" => 1,
        "slab" | "roof" => 2,
        "wall" => 3,
        "beam" | "member" => 4,
        "stair" => 5,
        _ => 0,
    }
}

/// The elements with a rule that have to know of these: they lie on them, or stand on them.
fn newly_beside(r: &Reader, near: &Around, asked: &BTreeSet<EntityId>) -> BTreeSet<EntityId> {
    let mut shapes = Shapes::new(r.m, r.schema);
    let new: Vec<(&str, Cube)> = asked.iter().filter(|h| !shapes.same(**h)).filter_map(|h| near.at(*h)).map(|c| {
        // past the floor to the next storey
        let mut b = Cube { lo: c.lo, hi: c.hi }.grown(0.03);
        if !matches!(c.kind, "beam" | "member") {
            (b.lo[2], b.hi[2]) = (b.lo[2] - 0.6, b.hi[2] + 0.6);
        }
        (c.kind, b)
    }).collect();
    if new.is_empty() {
        return BTreeSet::new();
    }
    let knows = |of: &str, new: &str| matches!((of, new), ("slab" | "roof", "beam" | "member") | ("column", "column" | "footing" | "slab" | "roof") | ("wall", "wall" | "slab" | "roof") | ("beam" | "member", "column" | "wall") | ("stair", "slab" | "roof" | "beam" | "member" | "footing" | "wall"));
    ruled(r.m, r.schema).into_iter().filter(|h| !asked.contains(h)).filter(|h| near.at(*h).is_some_and(|c| new.iter().any(|(k, b)| knows(c.kind, k) && b.meets(&Cube { lo: c.lo, hi: c.hi })))).collect()
}

/// What is to lie in one element.
struct Plan {
    bars: Vec<Laid>,
    /// The way of each of them with its corners round.
    ways: Vec<(Vec<P>, f64)>,
    /// The ways of those that found no free place.
    stuck: Vec<(Vec<P>, f64)>,
    steel: Steel,
    rule: J,
    met: Vec<EntityId>,
}

/// All that comes to lie in one edit, before any of it is written.
struct Scheme<'r, 'm> {
    r: &'r Reader<'m>,
    /// The bars of the model.
    lie: &'r [Rod],
    /// Those that the program may move, by their element; an element whose rule was taken away has none.
    ours: BTreeMap<EntityId, Vec<usize>>,
    /// All others that stay.
    fixed: Vec<usize>,
    /// Frozen ones, by their element.
    held: BTreeMap<EntityId, Vec<usize>>,
    /// The elements that have a rule, or get one now.
    rules: BTreeSet<EntityId>,
    plans: BTreeMap<EntityId, Plan>,
}

impl Scheme<'_, '_> {
    /// The bars of an element that has a rule, as they are planned by now, else as they lie in the model.
    fn now(&self, h: EntityId) -> Vec<(&[P], f64)> {
        match self.plans.get(&h) {
            Some(p) => p.ways.iter().map(|w| (&w.0[..], w.1)).collect(),
            None => self.ours.get(&h).into_iter().flatten().map(|i| (&self.lie[*i].points[..], self.lie[*i].d)).collect(),
        }
    }

    /// Plans the bars of some elements, one after another, and tells whose bars are in their way now. Bars of those that are
    /// laid after a job lie in nobody's way: whatever was laid first, they all come to lie the same. With `hard` everything
    /// that lies is in the way.
    fn lay(&mut self, near: &Around, jobs: &[Job], hard: bool) -> Result<BTreeSet<EntityId>, ApiErr> {
        let (r, m, schema) = (self.r, self.r.m, self.r.schema);
        let hosts: BTreeSet<EntityId> = jobs.iter().flat_map(|j| j.spot.hosts()).collect();
        // everything round the jobs
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for c in hosts.iter().filter_map(|h| near.at(*h)) {
            for i in 0..3 {
                (lo[i], hi[i]) = (lo[i].min(c.lo[i] - 2.0), hi[i].max(c.hi[i] + 2.0));
            }
        }
        let round = |points: &[P]| points.iter().any(|p| (0..3).all(|i| p[i] > lo[i] && p[i] < hi[i]));
        let mut yard = Yard::default();
        super::ifc_embed::in_the_way(m, schema).iter().filter(|x| round(&x.0)).for_each(|x| yard.put_anchor(&x.0, x.1));
        self.fixed.iter().map(|i| &self.lie[*i]).filter(|x| round(&x.points)).for_each(|x| yard.put(&x.points, x.d));
        let mut later: Vec<(u8, EntityId)> = Vec::new();
        for h in self.rules.iter().filter(|h| !hosts.contains(h)) {
            let turn = near.at(*h).map_or(0, |c| turn_of(c.kind));
            if hard || turn == 0 {
                self.now(*h).into_iter().filter(|x| round(x.0)).for_each(|x| yard.put(x.0, x.1));
            } else {
                later.push((turn, *h));
            }
        }
        later.sort();
        let mut later = later.into_iter().peekable();
        // the elements that have bars, or will have them after this
        let with: BTreeSet<EntityId> = self.lie.iter().filter_map(|x| x.host).chain(self.plans.keys().copied()).chain(hosts.iter().copied()).collect();
        let mut fresh = Yard::default();
        let mut made: Vec<(EntityId, Plan)> = Vec::new();
        for job in jobs {
            while let Some((_, h)) = later.next_if(|x| x.0 <= job.spot.kind.turn()) {
                self.now(h).into_iter().filter(|x| round(x.0)).for_each(|x| yard.put(x.0, x.1));
            }
            near.met.borrow_mut().clear();
            let (mut bars, mut ways, tight) = cage_of(r, near, job, &with, &mut yard)?;
            let own = job.spot.hosts();
            // what it is laid together with counts as well: a slab of the same floor, the next beam of the line
            let met: BTreeSet<EntityId> = near.met.borrow().iter().copied().chain(own.iter().copied()).collect();
            let word = job.spot.kind.word();
            // a frozen bar stands for the one that the rule would lay there, and what was taken out stays out
            let mut out: Vec<usize> = Vec::new();
            let take = |bars: &[Laid], at: P, kind: Option<u32>, out: &mut Vec<usize>| {
                let far = |l: &Laid| len(sub(middle(&l.points), at));
                let hit = bars.iter().enumerate().filter(|(i, l)| !out.contains(i) && kind.is_none_or(|k| kind_of(word, l.no) == k)).min_by(|a, b| far(a.1).total_cmp(&far(b.1)));
                if let Some((i, _)) = hit.filter(|(_, l)| far(l) < 0.12) {
                    out.push(i);
                }
            };
            for x in own.iter().filter_map(|h| self.held.get(h)).flatten().map(|i| &self.lie[*i]) {
                take(&bars, x.middle(), Some(kind_of(word, number_of(m, schema, x.id))), &mut out);
            }
            for q in job.rule["without"].as_array().into_iter().flatten() {
                let q: Vec<f64> = q.as_array().into_iter().flatten().filter_map(J::as_f64).collect();
                if let [x, y, z] = q[..] {
                    let home = ifc::product_world_transform(m, &r.units, job.spot.id).map_err(|e| err("model_broken", format!("placement of the element: {e}")))?;
                    take(&bars, apply_pt(&home, [x, y, z]), None, &mut out);
                }
            }
            out.sort_unstable();
            for i in out.into_iter().rev() {
                bars.remove(i);
                ways.remove(i);
            }
            ways.iter().for_each(|w| fresh.put(&w.0, w.1));
            // the bars of a line belong to the beam that their middle is in
            let mut by: BTreeMap<EntityId, (Vec<Laid>, Vec<(Vec<P>, f64)>)> = own.iter().map(|h| (*h, Default::default())).collect();
            for (l, w) in bars.into_iter().zip(ways) {
                let host = match &job.spot.what {
                    What::Line { frame, parts, .. } => {
                        let x = frame.to(middle(&l.points))[0];
                        parts.iter().min_by(|a, b| { let far = |s: [f64; 2]| (s[0] - x).max(x - s[1]).max(0.0); far(a.1).total_cmp(&far(b.1)) }).map_or(job.spot.id, |p| p.0)
                    }
                    // of slabs that are poured at once to the largest one, as SIKKATU has it: none of them has a net of its own
                    What::Thin { parts, .. } => largest(near, parts),
                    _ => job.spot.id,
                };
                let e = by.entry(host).or_default();
                e.0.push(l);
                e.1.push(w);
            }
            let mut tight = Some(tight);
            for (h, (bars, ways)) in by {
                let met = met.iter().copied().filter(|x| *x != h).collect();
                made.push((h, Plan { bars, ways, stuck: tight.take().unwrap_or_default(), steel: Steel::of(&job.rule)?, rule: job.rule.clone(), met }));
            }
        }
        let pushed = if hard { BTreeSet::new() } else { self.rules.iter().copied().filter(|h| !hosts.contains(h) && self.now(*h).iter().any(|x| !fresh.free(x.0, x.1))).collect() };
        self.rules.extend(hosts);
        self.plans.extend(made);
        Ok(pushed)
    }

    /// The bars without a free place that still run into something, and the elements whose bars could go aside for them.
    fn tight(&self) -> (usize, BTreeSet<EntityId>) {
        let list: Vec<(EntityId, &(Vec<P>, f64))> = self.plans.iter().flat_map(|(h, p)| p.stuck.iter().map(move |s| (*h, s))).collect();
        if list.is_empty() {
            return (0, BTreeSet::new());
        }
        let near = |a: &[P], b: &Cube| a.iter().any(|p| (0..3).all(|k| p[k] > b.lo[k] && p[k] < b.hi[k])) || Cube::of(a.iter().copied()).meets(b);
        let mut hit = vec![false; list.len()];
        let mut whose = BTreeSet::new();
        let mut look = |ways: Vec<(&[P], f64)>, of: Option<EntityId>| {
            let mut yard = Yard::default();
            let all = Cube::of(list.iter().flat_map(|s| s.1.0.iter().copied())).grown(0.1);
            ways.iter().filter(|w| near(w.0, &all)).for_each(|w| yard.put(w.0, w.1));
            for (k, (h, s)) in list.iter().enumerate() {
                // a bar is not in its own way
                let same = |w: &(&[P], f64)| w.0.len() == s.0.len() && len(sub(w.0[0], s.0[0])) < 1e-6 && len(sub(w.0[w.0.len() - 1], s.0[s.0.len() - 1])) < 1e-6;
                let free = if ways.iter().any(same) {
                    let mut rest = Yard::default();
                    let round = Cube::of(s.0.iter().copied()).grown(0.1);
                    ways.iter().filter(|w| !same(w) && near(w.0, &round)).for_each(|w| rest.put(w.0, w.1));
                    rest.free(&s.0, s.1)
                } else {
                    yard.free(&s.0, s.1)
                };
                if !free {
                    hit[k] = true;
                    whose.extend(of.filter(|o| o != h));
                }
            }
        };
        look(self.fixed.iter().map(|i| (&self.lie[*i].points[..], self.lie[*i].d)).collect(), None);
        for h in &self.rules {
            look(self.now(*h), Some(*h));
        }
        (hit.into_iter().filter(|x| *x).count(), whose)
    }
}

/// Plans the jobs and the neighbours that go aside for them, then writes what became different.
fn run(m: &mut Model, schema: &'static Schema, near: &Around, mut jobs: Vec<Job>, replace: bool, t: &mut Touched) -> Result<Told, ApiErr> {
    let asked: BTreeSet<EntityId> = jobs.iter().flat_map(|j| j.spot.hosts()).collect();
    // an element that is laid again within this edit is laid as it is wanted now, not as the model still has it
    let wanted: BTreeMap<EntityId, J> = jobs.iter().flat_map(|j| j.spot.hosts().into_iter().map(|h| (h, j.rule.clone()))).collect();
    let mut told = Told::default();
    let r = Reader::new(m, schema, false)?;
    let k = r.units.length_to_metres;
    let lie = rods(&r);
    let rules: BTreeSet<EntityId> = ruled(m, schema).into_iter().collect();
    // what is there: laid by the program, held by a person, or of another program
    let (mut ours, mut held, mut fixed, mut others): (BTreeMap<EntityId, Vec<usize>>, BTreeMap<EntityId, Vec<usize>>, Vec<usize>, BTreeSet<EntityId>) = Default::default();
    let mut before = 0.0;
    for (i, x) in lie.iter().enumerate() {
        let of = x.host.filter(|h| rules.contains(h) || asked.contains(h));
        let program = of.is_some() && by_program(m, schema, x.id);
        let mine = x.host.is_some_and(|h| asked.contains(&h));
        if program && !frozen(m, schema, x.id) {
            ours.entry(of.unwrap_or(x.id)).or_default().push(i);
        } else if !program && mine && (replace || x.host.is_some_and(|h| !rules.contains(&h))) {
            others.insert(x.id);
        } else {
            if program {
                held.entry(of.unwrap_or(x.id)).or_default().push(i);
                told.frozen += usize::from(mine);
            }
            fixed.push(i);
            continue;
        }
        if mine {
            before += mass(x.d, x.long);
        }
    }
    if !others.is_empty() && !replace {
        return Err(Refusal::new("not_supported_for_format", "bars_there", format!("there are bars already that the program did not lay: {}; \"replace\": true lays the new ones in their place", others.len())).details(json!({"bars": others.len()})).into());
    }
    told.kg[0] = before;
    let mut s = Scheme { r: &r, lie: &lie, ours, fixed, held, rules, plans: BTreeMap::new() };
    // neighbours that did not know of these elements when they were laid: a slab leaves its place over a beam to the bars of
    // the beam, a column goes on into the one that stands on it
    let beside = newly_beside(&r, near, &asked);
    let wide = if beside.is_empty() || near.whole { None } else { Some(Around::of(&r, &asked.union(&beside).copied().collect(), false)) };
    let near = wide.as_ref().unwrap_or(near);
    jobs.extend(jobs_of(&r, near, &beside, &wanted));
    jobs.sort_by_key(|j| (j.spot.kind.turn(), j.spot.id));
    let mut pushed = s.lay(near, &jobs, false)?;
    // who goes aside may push the next one
    for round in 0..4 {
        if pushed.is_empty() {
            break;
        }
        let around = (!near.whole).then(|| Around::of(&r, &pushed, false));
        let around = around.as_ref().unwrap_or(near);
        pushed = s.lay(around, &jobs_of(&r, around, &pushed, &wanted), round == 3)?;
    }
    // a bar that found no place: those that were laid before it go aside for once, when that helps
    let mut left = s.tight();
    for _ in 0..2 {
        if left.0 == 0 || left.1.is_empty() {
            break;
        }
        let around = (!near.whole).then(|| Around::of(&r, &left.1, false));
        let around = around.as_ref().unwrap_or(near);
        let again = jobs_of(&r, around, &left.1, &wanted);
        let hosts: Vec<EntityId> = again.iter().flat_map(|j| j.spot.hosts()).collect();
        let was: Vec<(EntityId, Option<Plan>)> = hosts.iter().map(|h| (*h, s.plans.remove(h))).collect();
        s.lay(around, &again, true)?;
        let now = s.tight();
        if now.0 >= left.0 {
            for (h, p) in was {
                s.plans.remove(&h);
                s.plans.extend(p.map(|p| (h, p)));
            }
            break;
        }
        left = now;
    }
    told.stuck = left.0;
    let olds: BTreeMap<EntityId, Vec<Old>> = s.plans.keys().map(|h| (*h, s.ours.get(h).into_iter().flatten().map(|i| { let x = &lie[*i]; Old { id: x.id, no: number_of(m, schema, x.id), d: x.d, ends: [x.points[0], x.points[x.points.len() - 1]], middle: x.middle(), long: x.long } }).collect())).collect();
    let plans = s.plans;
    told.into = beyond(near, &asked, &plans);
    drop(r);

    let mut unasked = Told::default();
    for b in others {
        super::ifc_edit::cascade_remove(m, schema, b, &mut t.deleted)?;
        told.deleted += 1;
    }
    let embeds = super::ifc_embed::told_of(m, schema);
    let mut w = Writer::new(m, schema, k)?;
    let mut says_all = Vec::new();
    for ((host, plan), (_, old)) in plans.into_iter().zip(olds) {
        let told = if asked.contains(&host) { &mut told } else { &mut unasked };
        told.kg[1] += w.write(m, host, old, plan.bars, &plan.steel, t, told)?;
        let shape = Shapes::new(m, schema).told(host, &plan.met.iter().copied().map(Some).collect::<Vec<_>>());
        let with: Vec<String> = plan.met.iter().filter_map(|x| guid(m, schema, *x)).collect();
        let says = [(RULE, plan.rule.to_string(), "IFCTEXT"), (SHAPE, shape, "IFCLABEL"), (WITH, with.join(" "), "IFCTEXT"), (CAST_IN, cast_in(&embeds, host), "IFCLABEL")];
        let has = |name: &str| prop_text(m, schema, host, STEEL_SET, name).unwrap_or_default();
        if says.iter().any(|(name, text, _)| has(name) != *text) {
            let empty: Vec<&str> = says[2..].iter().filter(|x| x.1.is_empty() && !has(x.0).is_empty()).map(|x| x.0).collect();
            for name in empty {
                drop_prop(m, schema, host, name)?;
            }
            says_all.extend(says.into_iter().filter(|x| !x.1.is_empty()).map(|(name, text, ty)| (host, STEEL_SET.to_string(), name.to_string(), json!(text), Some(ty))));
        }
        if let Some(g) = guid(m, schema, host).filter(|g| !t.changed.contains(g)) {
            t.changed.push(g);
        }
    }
    // all of them at once: the properties of the whole model are looked through for each writing
    if !says_all.is_empty() {
        write_props(m, schema, says_all, t)?;
    }
    w.tidy_types(m)?;
    Ok(told)
}

/// The jobs of elements that have a rule: the one that is `wanted` now, or else the one that stands in the model.
fn jobs_of(r: &Reader, near: &Around, hosts: &BTreeSet<EntityId>, wanted: &BTreeMap<EntityId, J>) -> Vec<Job> {
    let mut seen: BTreeSet<EntityId> = BTreeSet::new();
    let mut out = Vec::new();
    for h in hosts {
        if seen.contains(h) {
            continue;
        }
        let Some(was) = wanted.get(h).cloned().or_else(|| rule_of(r.m, r.schema, *h)) else { continue };
        let Ok(spot) = describe(r, near, *h) else { continue };
        // a line takes the rule of the beam that changed: all of its beams have one
        let Ok(rule) = full_rule(&spot, Some(&was), &J::Null) else { continue };
        seen.extend(spot.hosts());
        out.push(Job { spot, rule });
    }
    out.sort_by_key(|j| (j.spot.kind.turn(), j.spot.id));
    out
}

fn mass(d: f64, long: f64) -> f64 {
    std::f64::consts::PI * d * d / 4.0 * long * super::ifc_rebar::STEEL
}

/// Takes the rule and the bars that were laid by it away.
fn remove(m: &mut Model, schema: &'static Schema, hosts: &BTreeSet<EntityId>, t: &mut Touched) -> Result<(), ApiErr> {
    let r = Reader::new(m, schema, false)?;
    let list: Vec<EntityId> = bars_in(&r, hosts).into_values().flatten().filter(|b| by_program(m, schema, *b) && !frozen(m, schema, *b)).collect();
    let before: f64 = rods(&r).iter().filter(|x| list.contains(&x.id)).map(|x| mass(x.d, x.long)).sum();
    drop(r);
    for b in &list {
        super::ifc_edit::cascade_remove(m, schema, *b, &mut t.deleted)?;
    }
    for h in hosts {
        for name in [RULE, SHAPE, WITH, CAST_IN] {
            if prop_text(m, schema, *h, STEEL_SET, name).is_some() {
                drop_prop(m, schema, *h, name)?;
            }
        }
        t.changed.extend(guid(m, schema, *h));
    }
    let k = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?.length_to_metres;
    Writer::new(m, schema, k)?.tidy_types(m)?;
    let told = Told { deleted: list.len(), kg: [before, 0.0], ..Told::default() };
    t.info.insert("rebar".into(), told_json(&told, hosts.len()));
    Ok(())
}

/// Takes one property of `SKT_Rebar` away, and the set with its last one.
fn drop_prop(m: &mut Model, schema: &'static Schema, id: EntityId, name: &str) -> Result<(), ApiErr> {
    for rel in relations_of(m, schema, id, "IfcRelDefinesByProperties", "RelatedObjects")? {
        let Some(set) = attr_ref(m, schema, rel, "RelatingPropertyDefinition").filter(|s| name_of(m, schema, *s).as_deref() == Some(STEEL_SET)) else { continue };
        for p in attr_refs(m, schema, set, "HasProperties") {
            if attr(m, schema, p, "Name").and_then(|v| v.unwrap_typed().as_text()) == Some(name) {
                super::ifc_edit::cascade_remove(m, schema, p, &mut Vec::new())?;
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------- frozen bars

/// `freeze_rebar {on?}`: a bar, or all that were laid in an element, are the person's from now on, or the program's again.
pub(super) fn freeze_rebar(m: &mut Model, schema: &'static Schema, target: EntityId, p: &J, t: &mut Touched) -> Result<(), ApiErr> {
    let on = p.get("on").and_then(J::as_bool).unwrap_or(true);
    let bars: Vec<EntityId> = if super::ifc_edit::is_a(m, schema, target, "IfcReinforcingElement") {
        vec![target]
    } else {
        let r = Reader::new(m, schema, false)?;
        bars_in(&r, &BTreeSet::from([target])).into_values().flatten().collect()
    };
    let bars: Vec<EntityId> = bars.into_iter().filter(|b| by_program(m, schema, *b) && frozen(m, schema, *b) != on).collect();
    freeze(m, schema, &bars, on, t)?;
    t.info.insert("rebar".into(), json!({"frozen": if on { bars.len() } else { 0 }, "released": if on { 0 } else { bars.len() }}));
    if !on && !bars.is_empty() {
        // what is the program's again lies by the rule again
        let r = Reader::new(m, schema, false)?;
        let hosts: BTreeSet<EntityId> = bars.iter().filter_map(|b| r.host(*b)).collect();
        let near = Around::of(&r, &hosts, false);
        let jobs = jobs_of(&r, &near, &hosts, &BTreeMap::new());
        drop(r);
        run(m, schema, &near, jobs, false, t)?;
    }
    Ok(())
}

fn freeze(m: &mut Model, schema: &'static Schema, bars: &[EntityId], on: bool, t: &mut Touched) -> Result<(), ApiErr> {
    let items = bars.iter().map(|b| (*b, STEEL_SET.to_string(), FROZEN.to_string(), json!(on), Some("IFCBOOLEAN"))).collect();
    write_props(m, schema, items, t)?;
    for b in bars {
        if let Some(g) = guid(m, schema, *b).filter(|g| !t.changed.contains(g)) {
            t.changed.push(g);
        }
    }
    Ok(())
}

/// Before a bar that the program laid is deleted: its place in the element is remembered, so that it does not come back.
pub(super) fn before_delete(m: &mut Model, schema: &'static Schema, bar: EntityId) -> Result<(), ApiErr> {
    if !super::ifc_edit::is_a(m, schema, bar, "IfcReinforcingElement") || !by_program(m, schema, bar) {
        return Ok(());
    }
    let r = Reader::new(m, schema, false)?;
    let Some(host) = r.host(bar) else { return Ok(()) };
    let Some(mut rule) = rule_of(m, schema, host) else { return Ok(()) };
    let Some(b) = r.bars.borrow_mut().of(bar).and_then(|b| b.into_iter().next()) else { return Ok(()) };
    let world = |id: EntityId| ifc::product_world_transform(m, &r.units, id).map_err(|e| err("model_broken", format!("placement of the element: {e}")));
    let (own, home) = (world(bar)?, world(host)?);
    let points: Vec<P> = b.axis.points.iter().map(|p| apply_pt(&own, *p)).collect();
    let at = apply_pt(&invert(&home), middle(&points)).map(|x| (x * 1e4).round() / 1e4);
    drop(r);
    match rule.get_mut("without").and_then(J::as_array_mut) {
        Some(l) => l.push(json!(at)),
        None => rule["without"] = json!([at]),
    }
    write_props(m, schema, vec![(host, STEEL_SET.into(), RULE.into(), json!(rule.to_string()), Some("IFCTEXT"))], &mut Touched::default())
}

/// A bar that the program laid and somebody moved is his from now on.
pub(super) fn after_move(m: &mut Model, schema: &'static Schema, bar: EntityId, t: &mut Touched) -> Result<(), ApiErr> {
    if super::ifc_edit::is_a(m, schema, bar, "IfcReinforcingElement") && by_program(m, schema, bar) && !frozen(m, schema, bar) {
        freeze(m, schema, &[bar], true, t)?;
    }
    Ok(())
}

/// After any edit: the elements with a rule whose concrete is not what their bars were laid for are laid again.
pub(super) fn follow(m: &mut Model, schema: &'static Schema, t: &mut Touched) -> Result<(), ApiErr> {
    let all = ruled(m, schema);
    let changed: BTreeSet<EntityId> = {
        let mut shapes = Shapes::new(m, schema);
        all.into_iter().filter(|h| !shapes.same(*h)).collect()
    };
    if changed.is_empty() {
        return round_embeds(m, schema, t);
    }
    let r = Reader::new(m, schema, false)?;
    let near = Around::of(&r, &changed, false);
    let jobs = jobs_of(&r, &near, &changed, &BTreeMap::new());
    drop(r);
    if jobs.is_empty() {
        return Ok(());
    }
    let n = jobs.iter().map(|j| j.spot.hosts().len()).sum();
    let told = run(m, schema, &near, jobs, false, t)?;
    t.info.insert("rebar".into(), told_json(&told, n));
    round_embeds(m, schema, t)
}

// ------------------------------------------------------------------------------------------- embedded parts

/// A way that is nearly one of the three of a frame as that one.
fn straight(n: P, home: &Transform) -> P {
    home.basis.iter().copied().find(|w| dot(*w, n).abs() > 0.98).unwrap_or(n)
}

/// What is cast into an element, as one word; nothing when there is nothing.
fn cast_in(embeds: &[(EntityId, String)], host: EntityId) -> String {
    let all: Vec<&str> = embeds.iter().filter(|e| e.0 == host).map(|e| e.1.as_str()).collect();
    if all.is_empty() { String::new() } else { crate::sha256::hex_of(all.join(" ").as_bytes())[..16].to_string() }
}

/// When only what is cast into an element has changed its bars are not laid again: those in the way of an anchor go aside, a
/// stirrup along its beam, a bar of a net beside itself, and come back when the way is free. The bars along a beam or a column
/// stay: a part is set where it passes them.
fn round_embeds(m: &mut Model, schema: &'static Schema, t: &mut Touched) -> Result<(), ApiErr> {
    let embeds = super::ifc_embed::told_of(m, schema);
    let hosts: Vec<(EntityId, String)> = ruled(m, schema).into_iter().map(|h| (h, cast_in(&embeds, h))).filter(|(h, now)| prop_text(m, schema, *h, STEEL_SET, CAST_IN).unwrap_or_default() != *now).collect();
    if hosts.is_empty() {
        return Ok(());
    }
    let mut moves: Vec<(EntityId, P, Option<String>)> = Vec::new();
    let mut stuck = 0;
    {
        let r = Reader::new(m, schema, false)?;
        let lie = rods(&r);
        let anchors = super::ifc_embed::in_the_way(m, schema);
        let clear = |points: &[P], d: f64| {
            let cube = Cube::of(points.iter().copied()).grown(0.05);
            let mut yard = Yard::default();
            anchors.iter().filter(|a| Cube::of(a.0.iter().copied()).meets(&cube)).for_each(|a| yard.put(&a.0, a.1));
            yard.free(points, d)
        };
        for (h, _) in &hosts {
            let home = ifc::product_world_transform(m, &r.units, *h).map_err(|e| err("model_broken", format!("placement of the element: {e}")))?;
            let net = r.kind(*h).is_some_and(|k| ["slab", "roof", "wall"].contains(&k));
            let ours: Vec<usize> = (0..lie.len()).filter(|i| lie[*i].host == Some(*h) && by_program(m, schema, lie[*i].id) && !frozen(m, schema, lie[*i].id)).collect();
            for i in ours {
                let x = &lie[i];
                // where the rule has it: a bar that went aside before remembers by how much, and where it lay then
                let local = |p: P| apply_pt(&invert(&home), p);
                let was: Option<P> = prop_text(m, schema, x.id, STEEL_SET, ASIDE).and_then(|s| {
                    let n: Vec<f64> = s.split_whitespace().filter_map(|w| w.parse().ok()).collect();
                    let q = local(x.middle());
                    (n.len() == 6 && (0..3).all(|k| (n[3 + k] - q[k]).abs() < 0.0015)).then(|| lin(&home, [n[0], n[1], n[2]]))
                });
                let by = was.unwrap_or([0.0; 3]);
                let at: Vec<P> = x.points.iter().map(|p| sub(*p, by)).collect();
                if was.is_none() && clear(&at, x.d) {
                    continue;
                }
                let tie = at.len() > 4 && len(sub(at[0], at[at.len() - 1])) < 0.5 * x.long;
                // the way across a stirrup, the way beside a straight bar in its net
                let way = if tie {
                    let c = middle(&at);
                    // its ends go askew: of the whole ring the plane is even
                    unit(at.windows(2).map(|w| cross(sub(w[0], c), sub(w[1], c))).fold([0.0; 3], add)).map(|n| straight(n, &home))
                } else if net {
                    let long = at.windows(2).max_by(|a, b| len(sub(a[1], a[0])).total_cmp(&len(sub(b[1], b[0])))).and_then(|w| unit(sub(w[1], w[0])));
                    let through = super::ifc_penetration::bodies(m, &[*h], false).into_iter().next().map(|b| b.axis(b.thin_axis()));
                    long.zip(through).and_then(|(a, n)| unit(cross(n, a)))
                } else {
                    None
                };
                let Some(way) = way else { stuck += usize::from(!clear(&at, x.d)); continue };
                // everything else that lies there
                let round = Cube::of(at.iter().copied()).grown(0.12);
                let mut yard = Yard::default();
                for (_, o) in lie.iter().enumerate().filter(|(j, o)| *j != i && Cube::of(o.points.iter().copied()).meets(&round)) {
                    // what it touches where it is it may go on touching
                    let mut one = Yard::default();
                    one.put(&o.points, o.d);
                    if one.free(&at, x.d) {
                        yard.put(&o.points, o.d);
                    }
                }
                anchors.iter().filter(|a| Cube::of(a.0.iter().copied()).meets(&round)).for_each(|a| yard.put(&a.0, a.1));
                let found = (0..=12).flat_map(|k| [k as f64, -(k as f64)]).map(|k| mul(way, k * 0.005)).find(|v| yard.free(&at.iter().map(|p| add(*p, *v)).collect::<Vec<_>>(), x.d));
                let Some(v) = found else { stuck += usize::from(!clear(&at, x.d)); continue };
                let shift = sub(v, by);
                if len(shift) < 1e-6 {
                    continue;
                }
                let told = (len(v) > 1e-6).then(|| {
                    let (a, q) = (lin(&invert(&home), v), local(add(middle(&at), v)));
                    a.iter().chain(&q).map(|x| format!("{:.4}", x + 0.0)).collect::<Vec<_>>().join(" ")
                });
                moves.push((x.id, shift, told));
            }
        }
    }
    let n = moves.len();
    let mut says = Vec::new();
    for (id, v, told) in moves {
        let whole = Transform { basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: v };
        super::ifc_edit::place_delta(m, schema, id, whole, t)?;
        match told {
            Some(s) => says.push((id, STEEL_SET.to_string(), ASIDE.to_string(), json!(s), Some("IFCTEXT"))),
            None => drop_prop(m, schema, id, ASIDE)?,
        }
        t.changed.extend(guid(m, schema, id).filter(|g| !t.changed.contains(g)));
    }
    for (h, now) in hosts {
        if now.is_empty() { drop_prop(m, schema, h, CAST_IN)? } else { says.push((h, STEEL_SET.to_string(), CAST_IN.to_string(), json!(now), Some("IFCLABEL"))) }
    }
    write_props(m, schema, says, &mut Touched::default())?;
    if n + stuck > 0 {
        t.info.insert("bars_aside".into(), json!({"moved": n, "stuck": stuck}));
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------- writing

struct Old {
    id: EntityId,
    no: u32,
    d: f64,
    ends: [P; 2],
    middle: P,
    long: f64,
}

/// The shape of a bar in a frame of its own, the same for all bars alike.
struct Drawn {
    /// Where the frame is in the world.
    at: Transform,
    points: Vec<P>,
    arcs: Vec<[usize; 3]>,
    long: f64,
    key: String,
    word: String,
}

fn drawn(l: &Laid, steel: &str) -> Drawn {
    let o = l.points[0];
    let x = unit(sub(l.points[1], o)).unwrap_or([1.0, 0.0, 0.0]);
    let side = l.points[2..].iter().map(|p| { let w = sub(*p, o); sub(w, mul(x, dot(w, x))) }).find(|w| len(*w) > 1e-4).and_then(unit);
    let y = side.or_else(|| unit(cross(if x[2].abs() < 0.9 { UP } else { [1.0, 0.0, 0.0] }, x))).unwrap_or([0.0, 1.0, 0.0]);
    let z = cross(x, y);
    // to a hundredth of a millimetre: bars alike are alike to the last digit
    let local: Vec<P> = l.points.iter().map(|p| { let w = sub(*p, o); [dot(w, x), dot(w, y), dot(w, z)].map(|c| (c * 1e5).round() / 1e5 + 0.0) }).collect();
    let (points, arcs, long) = if l.ring {
        let arcs: Vec<[usize; 3]> = (0..(local.len() - 1) / 2).map(|i| [2 * i, 2 * i + 1, 2 * i + 2]).collect();
        let (c, w) = (len(sub(local[1], local[0])), len(sub(local[2], local[0])));
        let half = exact::acos((w / (2.0 * c)).clamp(-1.0, 1.0));
        let long = c / (2.0 * exact::sin(half)) * 2.0 * half * (local.len() - 1) as f64;
        (local.clone(), arcs, long)
    } else {
        let radius = mandrel(l.d, Some(steel)) + l.d / 2.0;
        let (points, arcs) = bent(&local, radius);
        // straight parts between the arcs, and each arc by its angle
        let mut long = 0.0;
        let mut i = 0;
        let mut a = 0;
        while i + 1 < points.len() {
            if a < arcs.len() && arcs[a][0] == i {
                let [f, g, h] = arcs[a];
                let (c, w) = (len(sub(points[g], points[f])), len(sub(points[h], points[f])));
                let half = exact::acos((w / (2.0 * c)).clamp(-1.0, 1.0));
                long += if half > 1e-6 { c / (2.0 * exact::sin(half)) * 4.0 * half } else { w };
                i = h;
                a += 1;
            } else {
                long += len(sub(points[i + 1], points[i]));
                i += 1;
            }
        }
        (points, arcs, long)
    };
    let mut key = format!("{steel}|{:.0}|{}", l.d * 1e6, l.ring);
    local.iter().flatten().for_each(|c| key.push_str(&format!("|{:.0}", c * 1e5)));
    Drawn { at: Transform { basis: [x, y, z], origin: o }, points, arcs, long, word: format!("Ø{} {steel}", (l.d * 1e4).round() / 10.0), key: crate::sha256::hex_of(key.as_bytes())[..16].to_string() }
}

/// What bars alike share.
#[derive(Clone, Copy)]
struct Shared {
    ty: Option<EntityId>,
    map: EntityId,
    /// The item that the representation of every bar of the type has; in the older edition each bar has one of its own.
    item: Option<EntityId>,
}

struct Writer {
    schema: &'static Schema,
    k: f64,
    square: f64,
    context: EntityId,
    shared: HashMap<String, Shared>,
    materials: HashMap<String, EntityId>,
    /// Types that got their first bar here, by their steel.
    typed: HashMap<EntityId, EntityId>,
    one: Option<EntityId>,
    /// The types whose bars were taken away.
    left: BTreeSet<EntityId>,
    new: bool,
}

/// The words that a type of this program begins its tag with.
const TAG: &str = "SKT-";

impl Writer {
    fn new(m: &Model, schema: &'static Schema, k: f64) -> Result<Writer, ApiErr> {
        let context = super::ifc_author::body_context(m).ok_or_else(|| err("model_broken", "the model has no context for bodies"))?;
        let new = schema.entity("IfcReinforcingBarType").is_some();
        let mut w = Writer { schema, k, square: area_unit(m, schema).unwrap_or(1.0), context, shared: HashMap::new(), materials: HashMap::new(), typed: HashMap::new(), one: None, left: BTreeSet::new(), new };
        if new {
            for ty in ids_of(m, schema, "IfcReinforcingBarType") {
                let Some(tag) = attr(m, schema, ty, "Tag").and_then(|v| v.as_text()).filter(|x| x.starts_with(TAG)).map(|x| x[TAG.len()..].to_string()) else { continue };
                let Some(map) = attr_refs(m, schema, ty, "RepresentationMaps").first().copied() else { continue };
                w.shared.insert(tag, Shared { ty: Some(ty), map, item: None });
            }
        }
        Ok(w)
    }

    fn make(&self, m: &mut Model, class: &str, of: Vec<(&str, IV)>) -> Result<EntityId, ApiErr> {
        let n = ifc::attribute_slots(self.schema, class).map_err(|e| err("not_supported_for_format", format!("{class}: {e}")))?.len();
        let mut a = vec![IV::Null; n];
        for (name, v) in of {
            if let Ok(i) = slot_of(self.schema, class, name) {
                a[i] = v;
            }
        }
        Ok(push(m, &class.to_ascii_uppercase(), a))
    }

    fn numbers(&self, p: P) -> IV {
        IV::List(p.iter().map(|x| IV::Real(tidy(*x, self.k))).collect())
    }

    fn point(&self, m: &mut Model, p: P) -> EntityId {
        push(m, "IFCCARTESIANPOINT", vec![self.numbers(p)])
    }

    fn frame(&self, m: &mut Model, t: &Transform) -> EntityId {
        let at = self.point(m, t.origin.map(|x| (x * 1e6).round() / 1e6));
        let plain = t.basis.iter().enumerate().all(|(i, a)| (a[i] - 1.0).abs() < 1e-12);
        let mut way = |p: P| IV::Ref(push(m, "IFCDIRECTION", vec![IV::List(p.iter().map(|x| IV::Real(super::ifc_edit::snap((x * 1e12).round() / 1e12))).collect())]));
        let (z, x) = if plain { (IV::Null, IV::Null) } else { (way(t.basis[2]), way(t.basis[0])) };
        push(m, "IFCAXIS2PLACEMENT3D", vec![IV::Ref(at), z, x])
    }

    /// The axis of a bar as a curve of the edition.
    fn curve(&self, m: &mut Model, d: &Drawn) -> (EntityId, usize) {
        if d.arcs.is_empty() {
            let points = d.points.iter().map(|p| IV::Ref(self.point(m, *p))).collect();
            return (push(m, "IFCPOLYLINE", vec![IV::List(points)]), d.points.len() - 1);
        }
        // the parts in their order: a straight one, an arc
        let mut parts: Vec<Vec<usize>> = Vec::new();
        let (mut i, mut a) = (0, 0);
        while i + 1 < d.points.len() {
            if a < d.arcs.len() && d.arcs[a][0] == i {
                parts.push(d.arcs[a].to_vec());
                i = d.arcs[a][2];
                a += 1;
            } else {
                parts.push(vec![i, i + 1]);
                i += 1;
            }
        }
        let n = parts.len();
        if self.schema.entity("IfcIndexedPolyCurve").is_some() {
            let list = push(m, "IFCCARTESIANPOINTLIST3D", vec![IV::List(d.points.iter().map(|p| self.numbers(*p)).collect())]);
            let segments = parts.iter().map(|p| IV::Typed { type_name: if p.len() == 3 { "IFCARCINDEX".into() } else { "IFCLINEINDEX".into() }, value: Box::new(IV::List(p.iter().map(|i| IV::Integer(*i as i64 + 1)).collect())) }).collect();
            return (push(m, "IFCINDEXEDPOLYCURVE", vec![IV::Ref(list), IV::List(segments), IV::Bool(false)]), n);
        }
        let mut segments = Vec::new();
        for p in &parts {
            let ends = [self.point(m, d.points[p[0]]), self.point(m, d.points[p[p.len() - 1]])];
            let curve = if let [a, b, c] = p[..] {
                let (a, b, c) = (d.points[a], d.points[b], d.points[c]);
                let (centre, radius, n) = through_three(a, b, c);
                let x = unit(sub(a, centre)).unwrap_or([1.0, 0.0, 0.0]);
                let at = self.frame(m, &Transform { basis: [x, cross(n, x), n], origin: centre });
                let circle = push(m, "IFCCIRCLE", vec![IV::Ref(at), IV::Real(tidy(radius, self.k))]);
                push(m, "IFCTRIMMEDCURVE", vec![IV::Ref(circle), IV::List(vec![IV::Ref(ends[0])]), IV::List(vec![IV::Ref(ends[1])]), IV::Bool(true), IV::Enum("CARTESIAN".into())])
            } else {
                push(m, "IFCPOLYLINE", vec![IV::List(ends.iter().map(|e| IV::Ref(*e)).collect())])
            };
            segments.push(IV::Ref(push(m, "IFCCOMPOSITECURVESEGMENT", vec![IV::Enum("CONTINUOUS".into()), IV::Bool(true), IV::Ref(curve)])));
        }
        (push(m, "IFCCOMPOSITECURVE", vec![IV::List(segments), IV::Bool(false)]), n)
    }

    fn shared(&mut self, m: &mut Model, host: EntityId, l: &Laid, d: &Drawn, steel: &str) -> Result<Shared, ApiErr> {
        if let Some(s) = self.shared.get(&d.key) {
            return Ok(*s);
        }
        let (curve, n) = self.curve(m, d);
        let ends = if self.new { (IV::Null, IV::Null) } else { (IV::Real(0.0), IV::Real(n as f64)) };
        let solid = push(m, "IFCSWEPTDISKSOLID", vec![IV::Ref(curve), IV::Real(tidy(l.d / 2.0, self.k)), IV::Null, ends.0, ends.1]);
        let rep = push(m, "IFCSHAPEREPRESENTATION", vec![IV::Ref(self.context), IV::Text("Body".into()), IV::Text("AdvancedSweptSolid".into()), IV::List(vec![IV::Ref(solid)])]);
        let origin = self.frame(m, &Transform::identity());
        let map = push(m, "IFCREPRESENTATIONMAP", vec![IV::Ref(origin), IV::Ref(rep)]);
        let ty = if self.new {
            let id = self.make(
                m,
                "IfcReinforcingBarType",
                vec![
                    ("GlobalId", IV::Text(ifc::name_based_guid(&["sikkatucad", "rebar type", &d.key]).as_str().into())),
                    ("OwnerHistory", owner_history_of(m, self.schema, host)),
                    ("Name", IV::Text(format!("{} L={}", d.word, (d.long * 1000.0).round()).into())),
                    ("RepresentationMaps", IV::List(vec![IV::Ref(map)])),
                    ("Tag", IV::Text(format!("{TAG}{}", d.key).into())),
                    ("PredefinedType", IV::Enum(if l.tie { "LIGATURE" } else { "MAIN" }.into())),
                    ("NominalDiameter", IV::Real(tidy(l.d, self.k))),
                    ("CrossSectionArea", IV::Real(round9(std::f64::consts::PI * l.d * l.d / 4.0 / self.square))),
                    ("BarLength", IV::Real(tidy((d.long * 1e5).round() / 1e5, self.k))),
                    ("BarSurface", IV::Enum(if plain(steel) { "PLAIN" } else { "TEXTURED" }.into())),
                ],
            )?;
            let steel = self.material(m, steel);
            self.typed.insert(id, steel);
            Some(id)
        } else {
            None
        };
        let s = Shared { ty, map, item: None };
        self.shared.insert(d.key.clone(), s);
        Ok(s)
    }

    /// The material of a steel: the one that the model has by this name, or a new one.
    fn material(&mut self, m: &mut Model, steel: &str) -> EntityId {
        if let Some(x) = self.materials.get(steel) {
            return *x;
        }
        let known = m.ids_of_type("IFCMATERIAL").iter().copied().find(|x| name_of(m, self.schema, *x).as_deref() == Some(steel));
        let id = known.unwrap_or_else(|| {
            let n = ifc::attribute_slots(self.schema, "IfcMaterial").map_or(1, |s| s.len());
            let mut a = vec![IV::Null; n];
            a[0] = IV::Text(steel.into());
            push(m, "IFCMATERIAL", a)
        });
        self.materials.insert(steel.to_string(), id);
        id
    }

    /// What a bar shows: the shape of its type. The item is one for all that are alike, the representation is each one's own, for
    /// the standard has it so.
    fn show(&mut self, m: &mut Model, key: &str, s: Shared) -> EntityId {
        let item = match s.item {
            Some(x) => x,
            None => {
                let one = *self.one.get_or_insert_with(|| {
                    let o = push(m, "IFCCARTESIANPOINT", vec![IV::List(vec![IV::Real(0.0); 3])]);
                    push(m, "IFCCARTESIANTRANSFORMATIONOPERATOR3D", vec![IV::Null, IV::Null, IV::Ref(o), IV::Real(1.0), IV::Null])
                });
                push(m, "IFCMAPPEDITEM", vec![IV::Ref(s.map), IV::Ref(one)])
            }
        };
        if self.new {
            if let Some(x) = self.shared.get_mut(key) {
                x.item = Some(item);
            }
        }
        let shown = push(m, "IFCSHAPEREPRESENTATION", vec![IV::Ref(self.context), IV::Text("Body".into()), IV::Text("MappedRepresentation".into()), IV::List(vec![IV::Ref(item)])]);
        push(m, "IFCPRODUCTDEFINITIONSHAPE", vec![IV::Null, IV::Null, IV::List(vec![IV::Ref(shown)])])
    }

    /// The bars of one element: those that lie as they did stay untouched, the others take the place of the nearest of their
    /// kind and keep its GlobalId. The mass of all of them.
    fn write(&mut self, m: &mut Model, host: EntityId, mut old: Vec<Old>, bars: Vec<Laid>, steel: &Steel, t: &mut Touched, told: &mut Told) -> Result<f64, ApiErr> {
        let schema = self.schema;
        let units = ifc::geometry::units::resolve(m).map_err(|e| err("model_broken", format!("project units: {e}")))?;
        let world = ifc::product_world_transform(m, &units, host).map_err(|e| err("model_broken", format!("placement of the element: {e}")))?;
        let back = invert(&world);
        let place = attr_ref(m, schema, host, "ObjectPlacement").ok_or_else(|| err("not_supported_for_format", "the element has no placement"))?;
        let mine = guid(m, schema, host).unwrap_or_default();
        let label = name_of(m, schema, host).map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && n.chars().count() <= 24).unwrap_or_default();
        let word = rule_word(m, schema, host);
        let mut mass_of = 0.0;
        let bars: Vec<(Laid, Drawn)> = bars.into_iter().map(|l| { let d = drawn(&l, steel.name(l.tie)); (l, d) }).collect();
        // first what did not change at all
        let mut todo: Vec<(Laid, Drawn)> = Vec::new();
        for (l, d) in bars {
            told.laid += 1;
            mass_of += mass(l.d, d.long);
            let far = |a: P, b: P| len(sub(a, b)) < 2e-5;
            let same = old.iter().position(|o| o.no == l.no && (o.d - l.d).abs() < 1e-6 && (o.long - d.long).abs() < 2e-5 && far(o.ends[0], l.points[0]) && far(o.ends[1], l.points[l.points.len() - 1]) && self.is_type(m, o.id, &d.key));
            match same {
                Some(i) => {
                    old.remove(i);
                    told.kept += 1;
                }
                None => todo.push((l, d)),
            }
        }
        let mut made: Vec<EntityId> = Vec::new();
        let mut by_type: BTreeMap<EntityId, Vec<EntityId>> = BTreeMap::new();
        let mut by_steel: BTreeMap<String, Vec<EntityId>> = BTreeMap::new();
        for (l, d) in todo {
            let shared = self.shared(m, host, &l, &d, steel.name(l.tie))?;
            let shape = self.show(m, &d.key, shared);
            let ax = self.frame(m, &compose(&back, &d.at));
            let at = push(m, "IFCLOCALPLACEMENT", vec![IV::Ref(place), IV::Ref(ax)]);
            let kind = kind_of(&word, l.no);
            let near = old.iter().enumerate().filter(|(_, o)| kind_of(&word, o.no) == kind).min_by(|a, b| { let far = |o: &Old| len(sub(o.middle, middle(&l.points))); far(a.1).total_cmp(&far(b.1)) }).map(|x| x.0);
            let name = if label.is_empty() { format!("b{}", l.no) } else { format!("{label}.b{}", l.no) };
            let mut fields = vec![("Name", IV::Text(name.into())), ("ObjectPlacement", IV::Ref(at)), ("Representation", IV::Ref(shape))];
            if self.new {
                fields.push(("PredefinedType", IV::Enum(if l.tie { "LIGATURE" } else { "MAIN" }.into())));
            } else {
                fields.extend([
                    ("SteelGrade", IV::Text(steel.name(l.tie).into())),
                    ("NominalDiameter", IV::Real(tidy(l.d, self.k))),
                    ("CrossSectionArea", IV::Real(round9(std::f64::consts::PI * l.d * l.d / 4.0 / self.square))),
                    ("BarLength", IV::Real(tidy((d.long * 1e5).round() / 1e5, self.k))),
                    ("BarRole", IV::Enum(if l.tie { "LIGATURE" } else { "MAIN" }.into())),
                    ("BarSurface", IV::Enum(if plain(steel.name(l.tie)) { "PLAIN" } else { "TEXTURED" }.into())),
                ]);
            }
            let id = match near {
                Some(i) => {
                    let o = old.remove(i);
                    self.leave_type(m, o.id)?;
                    let mut gone: Vec<EntityId> = Vec::new();
                    for (name, v) in fields {
                        if let Ok(s) = slot_of(schema, "IfcReinforcingBar", name) {
                            if name == "ObjectPlacement" || name == "Representation" {
                                gone.extend(m.get(o.id).and_then(|e| e.attributes.get(s)).and_then(|v| v.as_ref_id()));
                            }
                            m.set_attribute(o.id, s, v);
                        }
                    }
                    super::ifc_edit::collect_garbage(m, schema, gone);
                    told.changed += 1;
                    if let Some(g) = guid(m, schema, o.id).filter(|g| !t.changed.contains(g)) {
                        t.changed.push(g);
                    }
                    o.id
                }
                None => {
                    // one number in one element is one GlobalId, whoever lays it
                    let mut salt = 0;
                    let g = loop {
                        let g = ifc::name_based_guid(&["sikkatucad", "rebar", &mine, &l.no.to_string(), &salt.to_string()]);
                        if m.global_id_candidates(&g).is_empty() {
                            break g;
                        }
                        salt += 1;
                    };
                    fields.extend([("GlobalId", IV::Text(g.as_str().into())), ("OwnerHistory", owner_history_of(m, schema, host))]);
                    let id = self.make(m, "IfcReinforcingBar", fields)?;
                    told.created += 1;
                    t.created.push(g.as_str().to_string());
                    made.push(id);
                    id
                }
            };
            match shared.ty {
                Some(ty) => by_type.entry(ty).or_default().push(id),
                None => by_steel.entry(steel.name(l.tie).to_string()).or_default().push(id),
            }
        }
        for o in old {
            self.leave_type(m, o.id)?;
            super::ifc_edit::cascade_remove(m, schema, o.id, &mut t.deleted)?;
            told.deleted += 1;
        }
        for (ty, bars) in by_type {
            self.relate(m, host, "IfcRelDefinesByType", ("RelatedObjects", bars), ("RelatingType", ty))?;
            if let Some(steel) = self.typed.remove(&ty) {
                self.relate(m, host, "IfcRelAssociatesMaterial", ("RelatedObjects", vec![ty]), ("RelatingMaterial", steel))?;
            }
        }
        for (steel, bars) in by_steel {
            let bars: Vec<EntityId> = bars.into_iter().filter(|b| made.contains(b)).collect();
            if !bars.is_empty() {
                let x = self.material(m, &steel);
                self.relate(m, host, "IfcRelAssociatesMaterial", ("RelatedObjects", bars), ("RelatingMaterial", x))?;
            }
        }
        if !made.is_empty() {
            self.relate(m, host, "IfcRelAggregates", ("RelatedObjects", made.clone()), ("RelatingObject", host))?;
            self.mark(m, host, &made)?;
        }
        Ok(mass_of)
    }

    /// Whether a bar has the type of this shape.
    fn is_type(&self, m: &Model, bar: EntityId, key: &str) -> bool {
        let Some(s) = self.shared.get(key) else {
            // the older edition has no types: its bars are compared by their ends, their length and their diameter
            return !self.new;
        };
        let Some(ty) = s.ty else { return true };
        relations_of(m, self.schema, bar, "IfcRelDefinesByType", "RelatedObjects").unwrap_or_default().into_iter().any(|r| attr_ref(m, self.schema, r, "RelatingType") == Some(ty))
    }

    fn leave_type(&mut self, m: &mut Model, bar: EntityId) -> Result<(), ApiErr> {
        let slot = slot_of(self.schema, "IfcRelDefinesByType", "RelatedObjects")?;
        for r in relations_of(m, self.schema, bar, "IfcRelDefinesByType", "RelatedObjects")? {
            self.left.extend(attr_ref(m, self.schema, r, "RelatingType"));
            leave_list(m, self.schema, r, slot, bar);
        }
        Ok(())
    }

    /// Puts elements into the relation that is there, or into a new one.
    fn relate(&self, m: &mut Model, like: EntityId, class: &str, many: (&str, Vec<EntityId>), one: (&str, EntityId)) -> Result<(), ApiErr> {
        let slot = slot_of(self.schema, class, many.0)?;
        if let Some(rel) = relations_of(m, self.schema, one.1, class, one.0)?.first().copied() {
            let Some(IV::List(mut list)) = m.get(rel).and_then(|e| e.attributes.get(slot)).cloned() else { return Ok(()) };
            list.extend(many.1.into_iter().map(IV::Ref));
            m.set_attribute(rel, slot, IV::List(list));
            return Ok(());
        }
        let list = IV::List(many.1.into_iter().map(IV::Ref).collect());
        let owner = owner_history_of(m, self.schema, like);
        self.make(m, class, vec![("GlobalId", new_global_id(class)), ("OwnerHistory", owner), (many.0, list), (one.0, IV::Ref(one.1))])?;
        Ok(())
    }

    /// The mark of the program on its bars: one set for all that lie in an element.
    fn mark(&self, m: &mut Model, host: EntityId, bars: &[EntityId]) -> Result<(), ApiErr> {
        let schema = self.schema;
        // the set of the bars that are there already
        let there = super::ifc_author::parts_of(m, schema, host)?.into_iter().filter(|b| !bars.contains(b)).find_map(|b| {
            relations_of(m, schema, b, "IfcRelDefinesByProperties", "RelatedObjects").ok()?.into_iter().find(|r| attr_ref(m, schema, *r, "RelatingPropertyDefinition").is_some_and(|s| name_of(m, schema, s).as_deref() == Some(AUTO_SET)))
        });
        let slot = slot_of(schema, "IfcRelDefinesByProperties", "RelatedObjects")?;
        if let Some(rel) = there {
            for b in bars {
                append_list(m, rel, slot, *b);
            }
            return Ok(());
        }
        let owner = owner_history_of(m, schema, host);
        let value = push(m, "IFCPROPERTYSINGLEVALUE", vec![IV::Text("Source".into()), IV::Null, IV::Typed { type_name: "IFCLABEL".into(), value: Box::new(IV::Text(SOURCE.into())) }, IV::Null]);
        let set = self.make(m, "IfcPropertySet", vec![("GlobalId", new_global_id("rebar set")), ("OwnerHistory", owner.clone()), ("Name", IV::Text(AUTO_SET.into())), ("HasProperties", IV::List(vec![IV::Ref(value)]))])?;
        self.make(m, "IfcRelDefinesByProperties", vec![("GlobalId", new_global_id("rebar set")), ("OwnerHistory", owner), ("RelatedObjects", IV::List(bars.iter().map(|b| IV::Ref(*b)).collect())), ("RelatingPropertyDefinition", IV::Ref(set))])?;
        Ok(())
    }

    /// Types of this program that no bar has any more go.
    fn tidy_types(&self, m: &mut Model) -> Result<(), ApiErr> {
        if !self.new {
            return Ok(());
        }
        for ty in ids_of(m, self.schema, "IfcReinforcingBarType") {
            let ours = attr(m, self.schema, ty, "Tag").and_then(|v| v.as_text()).is_some_and(|x| x.starts_with(TAG));
            if ours && relations_of(m, self.schema, ty, "IfcRelDefinesByType", "RelatingType")?.is_empty() {
                super::ifc_edit::cascade_remove(m, self.schema, ty, &mut Vec::new())?;
            }
        }
        Ok(())
    }
}

/// The word of the kind in the rule of an element: what its numbers go by. A new element has none yet, and then nothing is old.
fn rule_word(m: &Model, schema: &Schema, host: EntityId) -> String {
    rule_of(m, schema, host).and_then(|r| r["kind"].as_str().map(str::to_string)).unwrap_or_default()
}

fn round9(x: f64) -> f64 {
    // six figures are enough for an area
    let s = 10f64.powi(6 - x.abs().log10().ceil() as i32);
    (x * s).round() / s
}

fn plain(steel: &str) -> bool {
    mandrel(0.01, Some(steel)) < 0.02
}

/// The circle through three points: its middle, its radius, the way that it turns about.
fn through_three(a: P, b: P, c: P) -> (P, f64, P) {
    let (u, v) = (sub(b, a), sub(c, a));
    let w = cross(u, v);
    let s = 2.0 * dot(w, w);
    let o = add(a, mul(add(mul(cross(w, u), dot(v, v)), mul(cross(v, w), dot(u, u))), 1.0 / s));
    (o, len(sub(a, o)), unit(w).unwrap_or(UP))
}

/// A square metre in the unit of areas of the file.
fn area_unit(m: &Model, schema: &Schema) -> Option<f64> {
    let project = m.ids_of_type("IFCPROJECT").first().copied()?;
    let units = attr_ref(m, schema, project, "UnitsInContext")?;
    attr_refs(m, schema, units, "Units").into_iter().find_map(|u| {
        if super::ifc_mep::attr_enum(m, schema, u, "UnitType").as_deref() != Some("AREAUNIT") {
            return None;
        }
        let class = m.get(u)?.type_name.to_ascii_uppercase();
        if class == "IFCSIUNIT" {
            let by = match super::ifc_mep::attr_enum(m, schema, u, "Prefix").as_deref() { Some("MILLI") => 1e-3, Some("CENTI") => 1e-2, Some("DECI") => 0.1, Some("KILO") => 1e3, _ => 1.0 };
            return Some(by * by);
        }
        let factor = attr_ref(m, schema, u, "ConversionFactor")?;
        attr(m, schema, factor, "ValueComponent").and_then(|v| v.unwrap_typed().as_f64())
    })
}

// ------------------------------------------------------------------------------------------- the question

/// `rebar_rule {guid}`: how the bars of an element lie or would lie: its rule, or the least that the code allows; how many
/// elements are like it, and the rule of one of them; how many bars there are and whose.
pub(super) fn op_rebar_rule(doc: &IfcDoc, id: EntityId) -> Result<J, ApiErr> {
    let (m, schema) = (&doc.model, doc.schema);
    let r = Reader::new(m, schema, false)?;
    let mut out = json!({"guid": guid(m, schema, id), "name": name_of(m, schema, id), "class": m.get(id).and_then(|e| schema.entity(&e.type_name)).map(|d| d.name.clone())});
    let near = Around::built(&r, doc.meshes());
    if laid_there(m, schema, id) {
        out["no_rule"] = json!({"code": "not_supported_for_format", "reason": "sikkatu_lays", "msg": "the bars of a house from SIKKATU are laid by SIKKATU: they come with its next release"});
        return Ok(out);
    }
    let spot = match of_concrete(&r, id).and_then(|_| describe(&r, &near, id)) {
        Ok(s) => s,
        Err(e) => {
            out["no_rule"] = crate::refusal::error_json(&e.0, &e.1);
            return Ok(out);
        }
    };
    let had = spot.hosts().iter().find_map(|h| rule_of(m, schema, *h));
    let rule = full_rule(&spot, had.as_ref(), &J::Null)?;
    let bars: Vec<EntityId> = bars_in(&r, &spot.hosts().into_iter().collect()).into_values().flatten().collect();
    let count = |f: &dyn Fn(EntityId) -> bool| bars.iter().filter(|b| f(**b)).count();
    let norm = Norm::asked(&json!({"norm": "sp63"}))?;
    out["kind"] = json!(spot.kind.word());
    out["sizes"] = match spot.kind {
        Kind::Slab { thick, .. } | Kind::Wall { thick } => json!({"thickness": thick / 1000.0}),
        Kind::Column { sides, round, high } => if round { json!({"diameter": sides[0] / 1000.0, "height": high / 1000.0}) } else { json!({"width": sides[0] / 1000.0, "depth": sides[1] / 1000.0, "height": high / 1000.0}) },
        Kind::Beam { wide, high, .. } => json!({"width": wide / 1000.0, "depth": high / 1000.0}),
        Kind::Footing { sides, high } => json!({"width": sides[0] / 1000.0, "depth": sides[1] / 1000.0, "height": high / 1000.0}),
        Kind::Stair { thick, wide, long } => json!({"thickness": thick / 1000.0, "width": wide / 1000.0, "length": long / 1000.0}),
    };
    if let What::Flights { others: others @ 1.., .. } = &spot.what {
        // landings and posts that are bodies of the same stair: no bars are laid in them
        out["left_out"] = json!(others);
    }
    out["laid"] = json!(had.is_some());
    out["amounts"] = json!(amounts(&rule).into_iter().map(|(what, x, unit)| json!({"what": what, "now": x, "unit": unit})).collect::<Vec<_>>());
    out["rule"] = rule;
    if had.is_none() {
        out["least_by"] = norm.map_or(J::Null, |n| n.clause("least"));
    }
    out["line"] = json!(spot.hosts().len());
    if let (Kind::Slab { ground, strip: false, .. }, What::Thin { frame, lo, hi, parts }) = (&spot.kind, &spot.what) {
        // whether it hangs on columns: more bars over them are offered then, and how far they would go
        let plans: Vec<Region> = parts.iter().filter_map(|p| near.at(*p)).filter_map(|c| Region::of(&slice(&c.tris, frame, (lo + hi) / 2.0), HOLE)).collect();
        let heads = Region::joined(&plans).map_or_else(Vec::new, |r| heads_at(&near, frame, *lo, *hi, *ground, &r, None));
        if !heads.is_empty() {
            let far = heads.iter().flat_map(|h| h.reach).fold(0.0, f64::max);
            out["columns"] = json!({"count": heads.len(), "reach": (far * 1000.0).round() / 1000.0});
        }
    }
    let alike = such(&r, &near, &spot);
    out["alike"] = json!(alike.iter().map(|s| s.hosts().len()).sum::<usize>());
    if had.is_none() {
        // one like it that is laid already: this one takes its numbers when nothing else is asked for on the screen
        let like = alike.iter().find_map(|s| s.hosts().into_iter().find_map(|h| Some((h, s, rule_of(m, schema, h)?))));
        if let Some((h, s, rule)) = like {
            let mut rule = full_rule(s, Some(&rule), &J::Null)?;
            if let Some(o) = rule.as_object_mut() {
                o.remove("without");
            }
            out["like"] = json!({"guid": guid(m, schema, h), "name": name_of(m, schema, h), "rule": rule});
        }
    }
    out["bars"] = json!({"laid": count(&|b| by_program(m, schema, b) && !frozen(m, schema, b)), "frozen": count(&|b| frozen(m, schema, b)), "others": count(&|b| !by_program(m, schema, b) && !frozen(m, schema, b))});
    out["concrete"] = json!(r.material(id));
    out["strength"] = json!("not_checked");
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An element that a neighbour pushes back within an edit is laid once more: by the rule that is asked for in this edit, and by the
    /// one in the model only where none is asked for.
    #[test]
    fn what_is_laid_once_more_keeps_the_rule_that_is_asked_for() {
        let mut doc = super::super::IfcDoc::open(include_bytes!("../../tests/fixtures/stair-turns-one-body.ifc").to_vec()).unwrap();
        let schema = doc.schema;
        let stair = ids_of(&doc.model, schema, "IfcStair")[0];
        let mut t = Touched::default();
        lay_rebar(&mut doc.model, schema, stair, &json!({"rule": {"bottom": {"step_mm": 200}}}), &mut t).unwrap();
        let r = Reader::new(&doc.model, schema, false).unwrap();
        let hosts = BTreeSet::from([stair]);
        let near = Around::of(&r, &hosts, false);
        let step = |wanted: &BTreeMap<EntityId, J>| jobs_of(&r, &near, &hosts, wanted)[0].rule["bottom"]["step_mm"].as_f64();
        assert_eq!(step(&BTreeMap::new()), Some(200.0));
        let mut rule = rule_of(&doc.model, schema, stair).unwrap();
        rule["bottom"]["step_mm"] = json!(120);
        assert_eq!(step(&BTreeMap::from([(stair, rule)])), Some(120.0));
    }
}
