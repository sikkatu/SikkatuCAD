// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The surface of concrete, face by face. The bodies of a model are drawn through one another: a beam goes on through a slab, a
//! column through a beam. Poured they are one, and every cubic metre belongs to one of them: to the one of the lower rank, the
//! slab before the beam, the beam before the column, the column before the wall.
//!
//! A [`Skin`] is what is left of a body so: flat pieces that close. How much is in it is the sum over its faces of how far each
//! is out, so nothing has to be made solid again.

use std::collections::BTreeMap;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::core::single::SingleIntOverlay;
use i_overlay::i_float::int::point::IntPoint;

use super::ifc_bar_lie::Cast;
use super::ifc_bar_region::{slice, Frame};
use crate::solids::{cross, dot, mul, sub, unit, P};

pub(super) type IP = IntPoint<i64>;
/// Thousandths of a millimetre.
pub(super) const FINE: f64 = 1_000_000.0;

pub(super) fn fine(p: [f64; 2]) -> IP {
    IntPoint::new((p[0] * FINE).round() as i64, (p[1] * FINE).round() as i64)
}

/// Which body a place that two of them fill belongs to: the lower number has it.
pub(super) fn rank(kind: &str) -> usize {
    ["raft", "slab", "roof", "stair", "grade", "beam", "member", "footing", "column", "wall", "pile"].iter().position(|k| *k == kind).unwrap_or(11)
}

/// Twice the area of a loop, more than nothing for one that goes round to the left.
fn twice(l: &[IP]) -> i128 {
    (0..l.len()).map(|i| { let (a, b) = (l[i], l[(i + 1) % l.len()]); a.x as i128 * b.y as i128 - b.x as i128 * a.y as i128 }).sum()
}

/// The area of outlines with their holes, square metres.
pub(super) fn area(shapes: &[Vec<Vec<IP>>]) -> f64 {
    let one = |l: &Vec<IP>| twice(l).unsigned_abs() as f64 / 2.0;
    // the first loop of a shape is its outline, the others are holes in it
    shapes.iter().map(|s| one(&s[0]) - s[1..].iter().map(one).sum::<f64>()).sum::<f64>() / (FINE * FINE)
}

/// A plane face: its frame looks out of the concrete with `n`, its outlines lie in it.
#[derive(Clone)]
pub(super) struct Flat {
    pub f: Frame,
    pub shapes: Vec<Vec<Vec<IP>>>,
    /// The body on the other side of it, whose face it is.
    pub of: Option<usize>,
}

impl Flat {
    /// What of it is on the sides of planes that their ways look away from; nothing where nothing is left.
    pub fn within(&self, planes: &[(P, f64)]) -> Option<Flat> {
        let mut out: Option<Flat> = None;
        for (n, h) in planes {
            match side(out.as_ref().unwrap_or(self), *n, *h) {
                Side::All => {}
                Side::None => return None,
                Side::Part(shapes) => out = Some(Flat { shapes, ..self.clone() }),
            }
        }
        let out = out.unwrap_or_else(|| self.clone());
        (!out.shapes.is_empty()).then_some(out)
    }

    pub fn area(&self) -> f64 {
        area(&self.shapes)
    }
}

pub(super) type Skin = Vec<Flat>;

/// The faces of a body, those in one plane together. An element can be made of bodies that touch, the flights and the landing of a
/// stair: where one lies against the other neither has a face.
pub(super) fn faces(tris: &[[P; 3]]) -> Vec<(Frame, Vec<Vec<IP>>)> {
    let mut out: Vec<(P, f64, Vec<[P; 3]>)> = Vec::new();
    // which way round the triangles are: the sum of the volumes under them says it
    let from = tris[0][0];
    let turned = tris.iter().map(|t| dot(sub(t[0], from), cross(sub(t[1], from), sub(t[2], from)))).sum::<f64>() < 0.0;
    for t in tris {
        let Some(n) = unit(cross(sub(t[1], t[0]), sub(t[2], t[0]))) else { continue };
        let n = if turned { mul(n, -1.0) } else { n };
        let d = dot(t[0], n);
        match out.iter_mut().find(|f| dot(f.0, n) > 0.999_999 && (f.1 - d).abs() < 1e-4) {
            Some(f) => f.2.push(*t),
            None => out.push((n, d, vec![*t])),
        }
    }
    let planes = out;
    planes.iter().enumerate().map(|(at, (n, d, tris))| {
        let n = *n;
        // of a face that stands `u` is level
        let u = unit(cross(if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] }, n)).unwrap_or([1.0, 0.0, 0.0]);
        let f = Frame { o: tris[0][0], u, v: cross(n, u), n };
        let flat = |tris: &[[P; 3]]| -> Vec<Vec<IP>> {
            tris.iter().filter_map(|t| {
                let mut l: Vec<IP> = t.iter().map(|p| { let q = f.to(*p); fine([q[0], q[1]]) }).collect();
                let a = twice(&l);
                if a < 0 {
                    l.reverse();
                }
                (a != 0).then_some(l)
            }).collect()
        };
        let mine = flat(tris);
        let against: Vec<Vec<IP>> = planes.iter().enumerate().filter(|(i, o)| *i != at && dot(o.0, n) < -0.999_999 && (o.1 + d).abs() < 1e-4).flat_map(|(_, o)| flat(&o.2)).collect();
        if against.is_empty() {
            return (f, mine);
        }
        (f, mine.overlay(&against, OverlayRule::Difference, FillRule::NonZero).into_iter().flatten().collect())
    }).collect()
}

/// What a plane `at` before a face cuts out of a body: outlines that go round to the left, holes to the right.
///
/// A cut right beside a corner goes through every triangle that meets there, in steps of thousandths of a millimetre. So the
/// lines are followed from point to the same point, bit for bit, and no step is thrown away as nothing; only where a body does
/// not close so exactly the nearest end goes on.
pub(super) fn cut(tris: &[[P; 3]], f: &Frame, at: f64) -> Vec<Vec<IP>> {
    let lines = slice(tris, f, at);
    if lines.is_empty() {
        return Vec::new();
    }
    let key = |p: [f64; 2]| p.map(|x| (x + 0.0).to_bits());
    let mut ends: BTreeMap<[u64; 2], Vec<(usize, usize)>> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        (0..2).for_each(|e| ends.entry(key(l[e])).or_default().push((i, e)));
    }
    let mut used = vec![false; lines.len()];
    let mut loops: Vec<Vec<IP>> = Vec::new();
    for first in 0..lines.len() {
        if std::mem::replace(&mut used[first], true) {
            continue;
        }
        let mut l = vec![lines[first][0], lines[first][1]];
        loop {
            let last = l[l.len() - 1];
            if key(last) == key(l[0]) {
                l.pop();
                break;
            }
            let far = |p: [f64; 2]| (p[0] - last[0]).abs().max((p[1] - last[1]).abs());
            let next = ends.get(&key(last)).and_then(|e| e.iter().copied().find(|e| !used[e.0])).or_else(|| {
                let near = (0..lines.len()).filter(|i| !used[*i]).flat_map(|i| [(i, 0), (i, 1)]).map(|e| (far(lines[e.0][e.1]), e)).min_by(|a, b| a.0.total_cmp(&b.0));
                near.filter(|n| n.0 < LOOSE && n.0 < far(l[0])).map(|n| n.1)
            });
            match next {
                Some((i, e)) => {
                    used[i] = true;
                    l.push(lines[i][1 - e]);
                }
                None => {
                    // back at the beginning, or a body with a gap in it
                    if far(l[0]) > LOOSE {
                        l.clear();
                    }
                    break;
                }
            }
        }
        let mut l: Vec<IP> = l.into_iter().map(fine).collect();
        l.dedup();
        if l.len() > 2 && twice(&l) != 0 {
            loops.push(l);
        }
    }
    if loops.len() < 2 {
        loops.iter_mut().filter(|l| twice(l) < 0).for_each(|l| l.reverse());
        return loops;
    }
    let none: Vec<Vec<IP>> = Vec::new();
    let shapes = loops.overlay(&none, OverlayRule::Union, FillRule::EvenOdd);
    shapes.into_iter().flat_map(|s| s.into_iter().enumerate()).map(|(i, mut l)| {
        if (twice(&l) < 0) != (i > 0) {
            l.reverse();
        }
        l
    }).collect()
}

/// Ends of lines nearer than this are one point, metres.
const LOOSE: f64 = 2e-4;

/// So far before a face it is looked for what fills the same place, metres.
const NEAR: f64 = 0.000_02;

/// The bodies that are near to one another, for each of them.
pub(super) fn neighbours(casts: &[(&Cast, &'static str)], far: f64) -> Vec<Vec<usize>> {
    (0..casts.len()).map(|i| {
        let around = casts[i].0.solid.cube.grown(far);
        (0..casts.len()).filter(|j| *j != i && casts[*j].0.solid.cube.meets(&around)).collect()
    }).collect()
}

/// What of a body is its own: without the places that a body of a lower rank fills as well.
pub(super) fn own(i: usize, casts: &[(&Cast, &'static str)], near: &[Vec<usize>]) -> Skin {
    let first = |a: usize, b: usize| (rank(casts[a].1), a) < (rank(casts[b].1), b);
    let lower: Vec<usize> = near[i].iter().copied().filter(|j| first(*j, i)).collect();
    let tris = |j: usize| &casts[j].0.solid.tris[..];
    let mut out = Vec::new();
    // its faces where nobody else is
    for (f, flat) in faces(tris(i)) {
        let over: Vec<Vec<IP>> = lower.iter().flat_map(|j| cut(tris(*j), &f, NEAR).into_iter().chain(cut(tris(*j), &f, -NEAR))).collect();
        // behind the face another body of a lower rank has it only where it is behind it alone
        let shapes = flat.overlay(&over, OverlayRule::Difference, FillRule::NonZero);
        out.push(Flat { f, shapes, of: None });
    }
    // and the faces of the others in it, turned round
    for j in &lower {
        for (f, flat) in faces(tris(*j)) {
            let mut over: Vec<Vec<IP>> = Vec::new();
            for k in lower.iter().filter(|k| **k != *j && casts[**k].0.solid.cube.meets(&casts[*j].0.solid.cube.grown(NEAR))) {
                over.extend(cut(tris(*k), &f, NEAR));
                if first(*k, *j) {
                    over.extend(cut(tris(*k), &f, -NEAR));
                }
            }
            let mine = cut(tris(i), &f, NEAR);
            if mine.is_empty() {
                continue;
            }
            let free: Vec<Vec<IP>> = flat.overlay(&over, OverlayRule::Difference, FillRule::NonZero).into_iter().flatten().collect();
            let shapes = free.overlay(&mine, OverlayRule::Intersect, FillRule::EvenOdd);
            if !shapes.is_empty() {
                // the same outlines seen from behind: the volume asks which way `n` looks, not how they go round
                out.push(Flat { f: Frame { n: mul(f.n, -1.0), ..f }, shapes, of: Some(*j) });
            }
        }
    }
    out.retain(|f| !f.shapes.is_empty());
    out
}

/// The area of a loop and where its middle is in the frame, metres.
fn middle(l: &[IP]) -> (f64, [f64; 2]) {
    let (mut a, mut x, mut y) = (0.0, 0.0, 0.0);
    let o = l[0];
    for i in 1..l.len() - 1 {
        let (p, q) = ([(l[i].x - o.x) as f64, (l[i].y - o.y) as f64], [(l[i + 1].x - o.x) as f64, (l[i + 1].y - o.y) as f64]);
        let w = p[0] * q[1] - q[0] * p[1];
        a += w;
        x += w * (p[0] + q[0]) / 3.0;
        y += w * (p[1] + q[1]) / 3.0;
    }
    if a == 0.0 {
        return (0.0, [0.0; 2]);
    }
    (a.abs() / 2.0 / (FINE * FINE), [(x / a + o.x as f64) / FINE, (y / a + o.y as f64) / FINE])
}

/// How much of what a skin holds is on the side of a plane that `n` looks away from. With no plane all of it.
pub(super) fn volume(skin: &[Flat], under: Option<(P, f64)>) -> f64 {
    // from the middle of its height, so that a hair's breadth of a face that is missing weighs little
    let (lo, hi) = skin.iter().flat_map(|s| s.shapes.iter().flatten().flatten().map(|p| s.f.from([p.x as f64 / FINE, p.y as f64 / FINE, 0.0])[2])).fold((f64::INFINITY, f64::NEG_INFINITY), |s, z| (s.0.min(z), s.1.max(z)));
    let (n, h) = under.unwrap_or(([0.0, 0.0, 1.0], if lo <= hi { (lo + hi) / 2.0 } else { 0.0 }));
    let mut sum = 0.0;
    for s in skin {
        let look = dot(s.f.n, n);
        if look.abs() < 1e-9 {
            continue;
        }
        let far = |p: [f64; 2]| dot(s.f.from([p[0], p[1], 0.0]), n) - h;
        let part;
        let shapes = match under {
            None => &s.shapes,
            Some(_) => match side(s, n, h) {
                Side::All => &s.shapes,
                Side::None => continue,
                Side::Part(x) => { part = x; &part }
            },
        };
        for shape in shapes {
            for (i, l) in shape.iter().enumerate().filter(|l| l.1.len() > 2) {
                let (a, m) = middle(l);
                sum += if i == 0 { a } else { -a } * far(m) * look;
            }
        }
    }
    sum.max(0.0)
}

enum Side {
    All,
    None,
    Part(Vec<Vec<Vec<IP>>>),
}

/// Further than any building reaches, metres.
pub(super) const FAR: f64 = 1000.0;

/// What of a face is on the side of a plane that `n` looks away from.
fn side(s: &Flat, n: P, h: f64) -> Side {
    // in the frame of the face the plane is the line a·x + b·y = c
    let (a, b, c) = (dot(s.f.u, n), dot(s.f.v, n), h - dot(s.f.o, n));
    let steep = (a * a + b * b).sqrt();
    if steep < 1e-6 {
        return if c > -1e-7 { Side::All } else { Side::None };
    }
    let far = |p: &IP| (a * p.x as f64 + b * p.y as f64) / FINE - c;
    let (lo, hi) = s.shapes.iter().flatten().flatten().map(far).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)));
    if hi <= 1e-6 {
        return Side::All;
    }
    if lo >= -1e-6 {
        return Side::None;
    }
    let (u, v) = ([a / steep, b / steep], [-b / steep, a / steep]);
    let at = c / steep;
    let p = |along: f64, back: f64| fine([u[0] * (at - back) + v[0] * along, u[1] * (at - back) + v[1] * along]);
    let half = vec![vec![p(-FAR, 0.0), p(FAR, 0.0), p(FAR, FAR), p(-FAR, FAR)]];
    let flat: Vec<Vec<IP>> = s.shapes.iter().flatten().cloned().collect();
    Side::Part(flat.overlay(&half, OverlayRule::Intersect, FillRule::EvenOdd))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::solids::{Cube, Solid};

    pub(in crate::ifc_doc) fn brick(lo: P, hi: P) -> Cast {
        let p = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
        let tris: Vec<[P; 3]> = [[0, 2, 1], [1, 2, 3], [4, 5, 6], [5, 7, 6], [0, 1, 4], [1, 5, 4], [2, 6, 3], [3, 6, 7], [0, 4, 2], [2, 4, 6], [1, 3, 5], [3, 7, 5]].iter().map(|t| t.map(p)).collect();
        Cast { id: ifc::EntityId(1), kind: "slab", solid: Solid { cube: Cube::of(tris.iter().flatten().copied()), closed: true, tris }, volume: 0.0 }
    }

    fn all(casts: &[(&Cast, &'static str)]) -> Vec<f64> {
        let near = neighbours(casts, 0.01);
        (0..casts.len()).map(|i| volume(&own(i, casts, &near), None)).collect()
    }

    #[test]
    fn what_two_bodies_fill_is_poured_once() {
        // a slab 4 by 4 and 0.2 thick, a beam 0.3 by 0.5 whose top is that of the slab, a post right up through both
        let (slab, beam, post) = (brick([0.0; 3], [4.0, 4.0, 0.2]), brick([0.0, 1.0, -0.3], [4.0, 1.3, 0.2]), brick([1.0, 1.0, -3.0], [1.3, 1.3, 1.0]));
        let v = all(&[(&slab, "slab"), (&beam, "beam"), (&post, "column")]);
        assert!((v[0] - 3.2).abs() < 1e-9 && (v[1] - 0.36).abs() < 1e-9 && (v[2] - 0.09 * 3.5).abs() < 1e-9, "{v:?}");
        // side by side they share a face and no concrete, wherever the zero is
        let beside = brick([4.0, 0.0, 0.0], [5.0, 4.0, 0.2]);
        let v = all(&[(&slab, "slab"), (&beside, "slab")]);
        assert!((v[0] - 3.2).abs() < 1e-9 && (v[1] - 0.8).abs() < 1e-9, "{v:?}");
        // a tall post on a wide footing: the cut right over the footing goes through the very corners of its triangles
        let (foot, tall) = (brick([-3.0, -3.0, -0.4], [9.0, 9.0, 0.0]), brick([0.0; 3], [0.3, 0.3, 6.3]));
        let v = all(&[(&foot, "footing"), (&tall, "column")]);
        assert!((v[0] - 57.6).abs() < 1e-9 && (v[1] - 0.567).abs() < 1e-9, "{v:?}");
        // one in another is nothing of its own
        let inside = brick([1.0, 1.0, 0.05], [2.0, 2.0, 0.15]);
        assert!(all(&[(&slab, "slab"), (&inside, "beam")])[1].abs() < 1e-9);
    }

    #[test]
    fn a_plane_parts_what_a_skin_holds() {
        let (slab, post) = (brick([0.0; 3], [4.0, 4.0, 0.2]), brick([1.0, 1.0, -3.0], [1.3, 1.3, 1.0]));
        let casts = [(&slab, "slab"), (&post, "column")];
        let near = neighbours(&casts, 0.01);
        let skin = own(1, &casts, &near);
        let up = [0.0, 0.0, 1.0];
        for (h, want) in [(-4.0, 0.0), (-3.0, 0.0), (-1.0, 0.18), (0.0, 0.27), (0.1, 0.27), (0.2, 0.27), (0.5, 0.297), (1.0, 0.342), (9.0, 0.342)] {
            assert!((volume(&skin, Some((up, h))) - want).abs() < 1e-9, "{h}: {}", volume(&skin, Some((up, h))));
        }
        // a plane that leans
        let n = unit([1.0, 1.0, 0.0]).unwrap();
        let v = volume(&own(0, &casts, &near), Some((n, 4.0 / 2f64.sqrt())));
        assert!((v - 1.6).abs() < 1e-4, "{v}");
    }
}
