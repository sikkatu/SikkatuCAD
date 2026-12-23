// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Circles that a drawing holds as straight pieces: some programs write every circle as a ring of short lines (or as one
//! polyline), with the corners rounded to the step of a plotter. `line_circles` finds them, a touch on one of the lines
//! (`pick_at`) tells the whole ring, and the edit `make_circles` puts a `CIRCLE` in its place.
//!
//! A ring is a circle when its corners lie on one, as well as the rounding lets them, and turn once round it in steps of
//! about the same size. From [`SURE`] pieces on it is one by itself. An octagon may be meant as an octagon: a ring of
//! fewer pieces, [`FEWEST`] at least, counts only in a drawing that has a larger ring of more pieces, for a program that
//! draws circles so takes fewer pieces for smaller ones.
use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};
use std::hash::{BuildHasherDefault, Hasher};

use acadrust::entities::{Circle, EntityType};
use acadrust::types::{Handle, Vector3};
use acadrust::CadDocument;
use serde_json::{json, Map, Value};

use crate::draw_ops::parse_handle;
use crate::refusal::Refusal;
use crate::scene_build::guid_from_xdata;
use crate::view::ApiErr;

const SURE: usize = 12;
const FEWEST: usize = 8;
const MOST: usize = 720;
/// One polyline of fewer pieces is a polygon that somebody drew.
const POLYLINE: usize = 20;

type P2 = [f64; 2];

/// One circle made of straight pieces.
pub(crate) struct Ring {
    /// The lines in their order round the circle, or the one polyline.
    pub parts: Vec<Handle>,
    pub pieces: usize,
    pub center: P2,
    pub z: f64,
    pub radius: f64,
    /// How far the farthest corner is from the circle.
    pub off: f64,
}

/// The circles of a drawing, and which of them an object belongs to.
#[derive(Default)]
pub(crate) struct Rings {
    pub all: Vec<Ring>,
    of: HashMap<Handle, usize>,
}

struct Piece<'a> {
    e: &'a EntityType,
    ends: [P2; 2],
    z: f64,
    len: f64,
    /// Lines of another layer or colour are not a part of the same circle.
    look: usize,
}

impl Rings {
    pub(crate) fn find(doc: &CadDocument) -> Rings {
        let mut rings = Vec::new();
        let mut pieces: Vec<Piece> = Vec::new();
        let mut looks: HashMap<(&str, String), usize> = HashMap::new();
        for e in doc.model_space_entities().filter(|e| !e.common().invisible) {
            match e {
                EntityType::Line(l) if (l.start.z - l.end.z).abs() <= 1e-9 => {
                    let ends = [[l.start.x, l.start.y], [l.end.x, l.end.y]];
                    let len = apart(ends[0], ends[1]);
                    if len > 0.0 && len.is_finite() {
                        let c = e.common();
                        let next = looks.len();
                        let look = *looks.entry((&c.layer, format!("{:?} {:?} {}", c.color, c.line_weight, c.linetype))).or_insert(next);
                        pieces.push(Piece { e, ends, z: l.start.z, len, look });
                    }
                }
                EntityType::LwPolyline(p) if p.normal.z == 1.0 && p.constant_width == 0.0 => {
                    let mut pts: Vec<P2> = p.vertices.iter().map(|v| [v.location.x, v.location.y]).collect();
                    if pts.len() > 2 && pts.first() == pts.last() {
                        pts.pop();
                    } else if !p.is_closed {
                        continue;
                    }
                    let plain = p.vertices.iter().all(|v| v.bulge == 0.0 && v.start_width == 0.0 && v.end_width == 0.0);
                    if let Some((center, radius, off)) = circle_through(&pts).filter(|_| plain && pts.len() >= POLYLINE) {
                        rings.push(Ring { parts: vec![e.common().handle], pieces: pts.len(), center, z: p.elevation, radius, off });
                    }
                }
                _ => {}
            }
        }
        rings.extend(closed_chains(&pieces));
        let largest = |r: &Ring| rings.iter().any(|s| s.pieces >= SURE && s.radius > r.radius);
        let kept: Vec<bool> = rings.iter().map(|r| r.pieces >= SURE || largest(r)).collect();
        let mut keep = kept.into_iter();
        rings.retain(|_| keep.next() == Some(true));
        let of = rings.iter().enumerate().flat_map(|(i, r)| r.parts.iter().map(move |h| (*h, i))).collect();
        Rings { all: rings, of }
    }

    pub(crate) fn with(&self, h: Handle) -> Option<&Ring> {
        self.of.get(&h).map(|i| &self.all[*i])
    }
}

fn apart(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Which pieces end where.
struct Ends {
    /// Ends that are nearer than this are one point: programs write both from one number.
    step: f64,
    /// The last of the ends in a cell; `before` names the one before it. End `e` is of piece `e / 2`.
    last: HashMap<[i64; 2], u32, BuildHasherDefault<CellHasher>>,
    before: Vec<u32>,
}

const NONE: u32 = u32::MAX;

impl Ends {
    fn of(pieces: &[Piece]) -> Ends {
        let shortest = pieces.iter().map(|p| p.len).fold(f64::INFINITY, f64::min);
        let reach = pieces.iter().flat_map(|p| p.ends).flatten().fold(0.0, |m: f64, x| m.max(x.abs()));
        let mut out = Ends { step: (shortest * 0.01).max(reach * 1e-12), last: HashMap::default(), before: Vec::with_capacity(pieces.len() * 2) };
        out.last.reserve(pieces.len());
        for (e, p) in pieces.iter().flat_map(|p| p.ends).enumerate() {
            out.before.push(out.last.insert(out.cell(p), e as u32).unwrap_or(NONE));
        }
        out
    }

    fn cell(&self, p: P2) -> [i64; 2] {
        p.map(|x| (x / (self.step * 32.0)).floor() as i64)
    }

    /// The pieces that may have an end at this point: those of its cell, and of the next one when it lies on the edge.
    fn near(&self, p: P2) -> impl Iterator<Item = usize> + '_ {
        let (lo, hi) = (self.cell(p.map(|x| x - self.step)), self.cell(p.map(|x| x + self.step)));
        (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).map(move |y| [x, y])).flat_map(|c| {
            let first = self.last.get(&c).copied().unwrap_or(NONE);
            std::iter::successors(Some(first), |e| self.before.get(*e as usize).copied()).take_while(|e| *e != NONE).map(|e| e as usize / 2)
        })
    }
}

/// The numbers of a cell are spread enough: a hash that guards against hostile keys would take most of the time.
#[derive(Default)]
struct CellHasher(u64);

impl Hasher for CellHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.chunks(8).for_each(|c| self.write_i64(c.iter().fold(0, |x, b| x << 8 | i64::from(*b))));
    }

    fn write_i64(&mut self, x: i64) {
        self.0 = (self.0.rotate_left(26) ^ x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 29;
    }
}

/// The lines that go round and come back to where they began.
fn closed_chains(pieces: &[Piece]) -> Vec<Ring> {
    let ends = Ends::of(pieces);
    let same = |a: P2, b: P2| apart(a, b) <= ends.step;

    let mut used = vec![false; pieces.len()];
    // where a walk came past and led nowhere, by the side that it turned to: one that begins there leads nowhere too
    let mut idle = vec![[false; 2]; pieces.len()];
    let mut out = Vec::new();
    for first in 0..pieces.len() {
        for (s, side) in [1.0, -1.0].into_iter().enumerate() {
            if used[first] {
                break;
            }
            if idle[first][s] {
                continue;
            }
            let (start, mut chain) = (pieces[first].ends[0], vec![first]);
            let mut pts = vec![start, pieces[first].ends[1]];
            let mut lost = false;
            let (mut turned, mut last) = (0.0, None::<f64>);
            let closed = loop {
                let (a, b) = (pts[pts.len() - 2], pts[pts.len() - 1]);
                let here = &pieces[chain[chain.len() - 1]];
                // of the lines that go on from here the one that turns and is as long as the one before it
                let next = ends.near(b)
                    .filter(|j| !used[*j] && pieces[*j].look == here.look && pieces[*j].z == here.z)
                    .filter_map(|j| {
                        let p = &pieces[j];
                        let c = if same(p.ends[0], b) { p.ends[1] } else if same(p.ends[1], b) { p.ends[0] } else { return None };
                        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
                        let turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]) * side;
                        let other = (p.len / here.len).ln().abs() + last.map_or(0.0, |l: f64| (turn - l).abs());
                        (-0.2..1.1).contains(&turn).then_some((other, j, c, turn))
                    })
                    .min_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
                let Some((_, j, c, turn)) = next else {
                    lost = true;
                    break false;
                };
                if chain.contains(&j) {
                    break false; // round, but past the beginning: another piece will begin on the ring itself
                }
                turned += turn;
                last = Some(turned / chain.len() as f64);
                chain.push(j);
                pts.push(c);
                if same(c, start) {
                    break true;
                }
                // it has to come round in time: a line that only winds on is left soon
                let n = chain.len();
                lost = n >= 6 && turned * MOST as f64 <= TAU * n as f64;
                if lost || n > MOST || turned > TAU {
                    break false;
                }
            };
            if lost {
                for (i, a) in chain.iter().zip(&pts) {
                    idle[*i][s] |= same(pieces[*i].ends[0], *a);
                }
                continue;
            }
            pts.pop();
            let Some((center, radius, off)) = circle_through(&pts).filter(|_| closed) else { continue };
            chain.iter().for_each(|i| used[*i] = true);
            out.push(Ring { parts: chain.iter().map(|i| pieces[*i].e.common().handle).collect(), pieces: chain.len(), center, z: pieces[first].z, radius, off });
        }
    }
    out
}

/// The circle that the corners of a ring lie on: its centre, its radius and how far the farthest corner is from it.
/// `None` when they lie on none.
fn circle_through(pts: &[P2]) -> Option<(P2, f64, f64)> {
    let n = pts.len();
    if !(FEWEST..=MOST).contains(&n) {
        return None;
    }
    // the least squares of x² + y² = ax + by + c, about the middle of the corners
    let mid = [0, 1].map(|k| pts.iter().map(|p| p[k]).sum::<f64>() / n as f64);
    let (mut uu, mut uv, mut vv, mut uw, mut vw, mut ww) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in pts {
        let (u, v) = (p[0] - mid[0], p[1] - mid[1]);
        let w = u * u + v * v;
        (uu, uv, vv, uw, vw, ww) = (uu + u * u, uv + u * v, vv + v * v, uw + u * w, vw + v * w, ww + w);
    }
    let det = uu * vv - uv * uv;
    if det <= uu * vv * 1e-6 {
        return None;
    }
    let (a, b) = ((uw * vv - vw * uv) / det / 2.0, (vw * uu - uw * uv) / det / 2.0);
    let r = (ww / n as f64 + a * a + b * b).sqrt();
    let center = [mid[0] + a, mid[1] + b];

    let far: Vec<f64> = pts.iter().map(|p| apart(*p, center) - r).collect();
    let off = far.iter().fold(0.0, |m: f64, x| m.max(x.abs()));
    // the fewer the pieces, the smaller the circle that a program draws so, and the more the rounding of a corner shows
    let may = if n < 16 { 0.07 } else if n < 24 { 0.04 } else { 0.02 };
    if !r.is_finite() || off > r * may {
        return None;
    }
    // once round, in steps of about one size: no flat side, no second turn
    let way: Vec<f64> = pts.iter().map(|p| (p[1] - center[1]).atan2(p[0] - center[0])).collect();
    let steps: Vec<f64> = (0..n).map(|i| (way[(i + 1) % n] - way[i] + PI).rem_euclid(TAU) - PI).collect();
    let mean = steps.iter().sum::<f64>() / n as f64;
    if (mean.abs() * n as f64 - TAU).abs() > 1e-6 || steps.iter().any(|s| !(0.3..2.0).contains(&(s / mean))) {
        return None;
    }
    // an ellipse is out twice a turn, by more than a rounding that is not the same both ways
    let twice = [f64::cos as fn(f64) -> f64, f64::sin].map(|f| 2.0 / n as f64 * way.iter().zip(&far).map(|(w, d)| d * f(2.0 * w)).sum::<f64>());
    let (wave, noise) = (twice[0].hypot(twice[1]), far.iter().map(|d| d * d).sum::<f64>() / n as f64);
    if wave > r * may * 0.4 && wave * wave / 2.0 > noise * 0.7 {
        return None;
    }
    Some((center, r, off))
}

fn told(r: &Ring) -> Value {
    json!({
        "center": r.center,
        "radius": r.radius,
        "pieces": r.pieces,
        "deviation": r.off,
        "handles": r.parts.iter().map(|h| format!("{:X}", h.value())).collect::<Vec<_>>(),
    })
}

/// `line_circles`: every circle of the drawing that is made of straight pieces.
pub(crate) fn list(rings: &Rings) -> Value {
    json!({"total": rings.all.len(), "circles": rings.all.iter().map(told).collect::<Vec<_>>()})
}

/// Whether a reply of `pick_at` has something that can be a part of such a circle.
pub(crate) fn may_be_in(reply: &Value) -> bool {
    reply["hits"].as_array().into_iter().flatten().any(|h| matches!(h["ty"].as_str(), Some("LINE" | "LWPOLYLINE")))
}

/// The hits of `pick_at` that are pieces of a circle tell it: `circle`, and `line_circles`, how many the drawing has.
pub(crate) fn tell(rings: &Rings, reply: &mut Value) {
    for hit in reply["hits"].as_array_mut().into_iter().flatten() {
        let ring = hit["h"].as_str().and_then(|h| parse_handle(h).ok()).and_then(|h| rings.with(h));
        if let Some(r) = ring {
            hit["circle"] = told(r);
            hit["line_circles"] = json!(rings.all.len());
        }
    }
}

/// The edit `make_circles`: `{handles: [...]}`, one piece of each circle is enough, or `{all: true}`. The pieces go, a
/// `CIRCLE` with the look of the first of them comes. Returns what was made, what went, and the numbers.
pub(crate) fn make(doc: &mut CadDocument, p: &Value) -> Result<(Vec<String>, Vec<String>, Map<String, Value>), ApiErr> {
    let rings = Rings::find(doc);
    let chosen: Vec<&Ring> = if p.get("all").and_then(|x| x.as_bool()) == Some(true) {
        rings.all.iter().collect()
    } else {
        let named = p.get("handles").and_then(|x| x.as_array()).filter(|a| !a.is_empty());
        let named = named.ok_or_else(|| ApiErr::from(Refusal::bad("param_missing", "make_circles needs \"handles\" (a line of each circle) or \"all\": true").param("handles")))?;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for h in named {
            let text = h.as_str().unwrap_or_default();
            let i = *rings.of.get(&parse_handle(text)?).ok_or_else(|| Refusal::bad("not_a_line_circle", format!("{text} is not a piece of a circle made of lines")).param("handles"))?;
            if seen.insert(i) {
                out.push(&rings.all[i]);
            }
        }
        out
    };
    if chosen.is_empty() {
        return Err(Refusal::bad("not_a_line_circle", "the drawing has no circles made of lines").param("all").into());
    }
    let (mut made, mut gone, mut pieces) = (Vec::new(), Vec::new(), 0);
    for r in chosen {
        let first = doc.get_entity(r.parts[0]).expect("it was just found");
        let whose = |h: &Handle| doc.get_entity(*h).and_then(guid_from_xdata);
        // the element that the circle is stays the same element, unless its pieces were of several
        let one = r.parts.iter().all(|h| whose(h) == whose(&r.parts[0]));
        let mut c = Circle::new();
        c.common = first.common().clone();
        c.common.handle = Handle::NULL;
        c.common.owner_handle = Handle::NULL; // the model
        c.common.reactors.clear();
        c.common.xdictionary_handle = None;
        c.common.graphic_data = None;
        if !one {
            c.common.extended_data.remove_record("SKT");
        }
        c.center = Vector3::new(r.center[0], r.center[1], r.z);
        c.radius = r.radius;
        for h in &r.parts {
            doc.remove_entity(*h);
            gone.push(format!("{:X}", h.value()));
        }
        let h = doc.add_entity(EntityType::Circle(c)).map_err(|m| ("edit_failed".to_string(), format!("cannot add a circle: {m}")))?;
        made.push(format!("{:X}", h.value()));
        pieces += r.pieces;
    }
    let mut info = Map::new();
    info.insert("circles".into(), json!(made.len()));
    info.insert("pieces".into(), json!(pieces));
    Ok((made, gone, info))
}
