// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! C15.3 for a stair that another program made (Sikkatu, ArchiCAD ...): it has none of the numbers of `SKT_Stair`, so
//! they are read off its body and the bodies of its parts (`IfcStairFlight`, landings). The horizontal faces that look
//! up are the treads and the landings; the heights between them, from the floor of the storey to the floor of the
//! next, are the risers. A landing is as deep as a flight is wide, a tread is not, so the landings part the flights.
use ifc::{EntityId, Model, Schema};

use super::ifc_edit::{dot, is_a, relations_of, V3};
use super::ifc_mep::attr_refs;
use super::ifc_penetration::bodies;
use super::ifc_shape::sub;
use super::ifc_stairs::Numbers;

type P2 = [f64; 2];

/// Faces whose heights differ by less are one tread.
const LEVEL_TOL: f64 = 0.005;
/// A smaller face is the edge of a nosing or the top of a post ...
const TREAD_MIN_M2: f64 = 0.03;
/// ... and so is one with less than this part of the usual area.
const TREAD_MIN_SHARE: f64 = 0.4;
/// The heights a riser may have here. Others are not the steps of a stair, and nothing is made up of them.
const RISER: std::ops::RangeInclusive<f64> = 0.05..=0.35;
/// The parts of a stair one does not step on.
const NOT_STEPS: [&str; 3] = ["IfcRailing", "IfcMember", "IfcBeam"];

/// One tread or landing.
struct Level {
    z: f64,
    area: f64,
    centre: P2,
    pts: Vec<P2>,
}

impl Level {
    /// The extent along a direction: the lowest and the highest place of its points.
    fn along(&self, d: P2) -> (f64, f64) {
        self.pts.iter().map(|p| p[0] * d[0] + p[1] * d[1]).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)))
    }

    fn size(&self, d: P2) -> f64 {
        let (a, b) = self.along(d);
        b - a
    }

    /// The smaller side of the narrowest box round it, and the direction of that side.
    fn narrow(&self) -> (f64, P2) {
        (0..36)
            .map(|k| f64::from(k) * 5f64.to_radians())
            .map(|a| [a.cos(), a.sin()])
            .map(|d| (self.size(d), d))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((0.0, [1.0, 0.0]))
    }
}

fn unit(v: P2) -> Option<P2> {
    let l = v[0].hypot(v[1]);
    (l > 1e-6).then(|| [v[0] / l, v[1] / l])
}

fn across(d: P2) -> P2 {
    [-d[1], d[0]]
}

/// The stair and its parts, those of its parts too.
pub(super) fn with_parts(m: &Model, schema: &Schema, id: EntityId) -> Vec<EntityId> {
    let mut all = vec![id];
    let mut i = 0;
    while i < all.len() {
        for r in relations_of(m, schema, all[i], "IfcRelAggregates", "RelatingObject").unwrap_or_default() {
            for p in attr_refs(m, schema, r, "RelatedObjects") {
                if !all.contains(&p) {
                    all.push(p);
                }
            }
        }
        i += 1;
    }
    all
}

/// The treads and the landings, from the lowest up.
fn levels(tris: &[[V3; 3]], up: f64) -> Vec<Level> {
    let mut faces: Vec<(f64, f64, [P2; 3])> = tris
        .iter()
        .filter_map(|t| {
            let (a, b) = (sub(t[1], t[0]), sub(t[2], t[0]));
            let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let l = dot(n, n).sqrt();
            (l > 1e-9 && n[2] * up / l > 0.999).then(|| ((t[0][2] + t[1][2] + t[2][2]) / 3.0, l / 2.0, t.map(|p| [p[0], p[1]])))
        })
        .collect();
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Level> = Vec::new();
    for (z, area, t) in faces {
        let c = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0];
        match out.last_mut().filter(|l| z - l.z <= LEVEL_TOL) {
            Some(l) => {
                let whole = l.area + area;
                l.centre = [(l.centre[0] * l.area + c[0] * area) / whole, (l.centre[1] * l.area + c[1] * area) / whole];
                l.area = whole;
                l.pts.extend(t);
            }
            None => out.push(Level { z, area, centre: c, pts: t.to_vec() }),
        }
    }
    out.retain(|l| l.area >= TREAD_MIN_M2);
    let least = usual_area(&out) * TREAD_MIN_SHARE;
    out.retain(|l| l.area >= least);
    out
}

/// The area of an ordinary tread: the middle one.
fn usual_area(steps: &[Level]) -> f64 {
    let mut areas: Vec<f64> = steps.iter().map(|l| l.area).collect();
    areas.sort_by(f64::total_cmp);
    areas.get(areas.len().saturating_sub(1) / 2).copied().unwrap_or(0.0)
}

/// The numbers of the stair `id` as its body gives them; `Err` says in words why there are none. `floors` are the
/// heights of the storeys.
pub(super) fn read(m: &Model, schema: &Schema, id: EntityId, floors: &[f64]) -> Result<Numbers, &'static str> {
    let mut ids = with_parts(m, schema, id);
    ids.retain(|p| !NOT_STEPS.iter().any(|c| is_a(m, schema, *p, c)));
    let solid = bodies(m, &ids, true);
    let tris: Vec<[V3; 3]> = solid.iter().flat_map(|b| b.tris.iter().copied()).collect();
    let foot = solid.iter().map(|b| b.lo[2]).fold(f64::INFINITY, f64::min);
    // some programs write the faces of a body the other way round: then what looks down here are the treads
    let (steps, (heights, top)) = [1.0, -1.0]
        .into_iter()
        .map(|up| levels(&tris, up))
        .find_map(|l| risers(&l, foot, floors).map(|r| (l, r)))
        .ok_or("its body has no steps that can be told apart")?;

    // a landing: much more of a floor than a step, and as deep as one walks on
    let usual = usual_area(&steps);
    let landing: Vec<bool> = steps.iter().map(|l| l.area > 1.7 * usual && l.narrow().0 > 0.6).collect();

    // the way up at each tread: to the next one of its flight; the last one goes on as the one before
    let n = steps.len();
    let to_next = |i: usize| unit([steps[i + 1].centre[0] - steps[i].centre[0], steps[i + 1].centre[1] - steps[i].centre[1]]);
    let tread = |i: usize| i < n && !landing[i];
    let way: Vec<Option<P2>> = (0..n)
        .map(|i| {
            if !tread(i) {
                None
            } else if tread(i + 1) {
                to_next(i)
            } else if i > 0 && tread(i - 1) {
                to_next(i - 1)
            } else {
                // a flight of one tread: across it, away from what lies below (or towards what lies above)
                let d = steps[i].narrow().1;
                let hint = if i > 0 { to_next(i - 1) } else if i + 1 < n { to_next(i) } else { None };
                let back = hint.is_some_and(|h| h[0] * d[0] + h[1] * d[1] < 0.0);
                Some(if back { [-d[0], -d[1]] } else { d })
            }
        })
        .collect();
    let walked: Vec<(usize, P2)> = way.iter().enumerate().filter_map(|(i, d)| d.map(|d| (i, d))).collect();
    let (Some(&(_, first)), Some(&(last, up))) = (walked.first(), walked.last()) else {
        return Err("its body has no steps that can be told apart");
    };

    let mut goings: Vec<f64> = (0..n.saturating_sub(1))
        .filter(|&i| tread(i) && tread(i + 1))
        .map(|i| (steps[i + 1].centre[0] - steps[i].centre[0]).hypot(steps[i + 1].centre[1] - steps[i].centre[1]))
        .collect();
    if goings.is_empty() {
        goings = walked.iter().map(|&(i, d)| steps[i].size(d)).collect();
    }
    let least = |v: &[f64]| v.iter().copied().fold(f64::INFINITY, f64::min);
    let most = |v: &[f64]| v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let going = least(&goings);
    let width = least(&walked.iter().map(|&(i, d)| steps[i].size(across(d))).collect::<Vec<_>>());

    // how it turns: inside a flight (winders), or from the first flight to the last
    let cos = |a: P2, b: P2| a[0] * b[0] + a[1] * b[1];
    let winds = walked.windows(2).any(|w| w[1].0 == w[0].0 + 1 && cos(w[0].1, w[1].1) < 0.98);
    let layout = match cos(first, up) {
        _ if winds => "winding",
        c if c > 0.94 => "straight",
        c if c < -0.94 => "u",
        c if c.abs() < 0.34 => "l",
        _ => "winding",
    };

    // the rise of each flight: from a floor or a landing to the next
    let floor = steps[0].z - heights[0];
    let mut stops: Vec<f64> = vec![floor];
    stops.extend(steps.iter().zip(&landing).filter(|(_, l)| **l).map(|(s, _)| s.z));
    stops.push(top);
    let flight_rise = stops.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);

    let front = |i: usize, d: P2, end: f64| {
        let c = steps[i].centre;
        let (a, b) = steps[i].along(d);
        let to = (if end < 0.0 { a } else { b }) - (c[0] * d[0] + c[1] * d[1]);
        [c[0] + d[0] * to, c[1] + d[1] * to]
    };
    let nosings = walked.iter().map(|&(i, d)| (front(i, d, -1.0), steps[i].z)).map(|(p, z)| [p[0], p[1], z]).collect();
    let end = front(last, up, 1.0);
    let whole = Level { z: 0.0, area: 0.0, centre: [0.0; 2], pts: steps.iter().flat_map(|s| s.pts.iter().copied()).collect() };
    Ok(Numbers {
        from: "body",
        layout: layout.into(),
        treads: walked.len() - usize::from((top - steps[n - 1].z).abs() < LEVEL_TOL && !landing[n - 1]),
        going,
        going_spread: most(&goings) - going,
        walking: None,
        width,
        // the depth of a landing: its smaller side
        landings: steps.iter().zip(&landing).filter(|(_, l)| **l).map(|(s, _)| s.narrow().0).collect(),
        length: whole.size(first),
        breadth: whole.size(across(first)),
        flight_rise,
        nosings,
        arrival: ([end[0], end[1], top], [up[0], up[1], 0.0]),
        floor,
        top,
        risers: heights,
    })
}

/// The heights of the risers and the height of the floor the stair arrives on. The first riser starts at the foot of
/// the body or on the floor of a storey, whichever makes it more like the others (a foot may go down into the floor); the
/// last one ends on the floor of a storey, and without one there the last tread is the end. `None` when a height is not
/// one of a step.
fn risers(steps: &[Level], foot: f64, floors: &[f64]) -> Option<(Vec<f64>, f64)> {
    let (first, last) = (steps.first()?.z, steps.last()?.z);
    let mut between: Vec<f64> = steps.windows(2).map(|w| w[1].z - w[0].z).collect();
    between.sort_by(f64::total_cmp);
    let usual = *between.get(between.len() / 2)?;
    let floor = floors
        .iter()
        .copied()
        .chain([foot])
        .filter(|f| RISER.contains(&(first - f)))
        .min_by(|a, b| (first - a - usual).abs().total_cmp(&(first - b - usual).abs()))?;
    let mut z: Vec<f64> = vec![floor];
    z.extend(steps.iter().map(|l| l.z));
    if !floors.iter().any(|f| (f - last).abs() < LEVEL_TOL) {
        z.extend(floors.iter().copied().find(|f| RISER.contains(&(f - last))));
    }
    let heights: Vec<f64> = z.windows(2).map(|w| w[1] - w[0]).collect();
    heights.iter().all(|h| RISER.contains(h)).then_some((heights, *z.last()?))
}
