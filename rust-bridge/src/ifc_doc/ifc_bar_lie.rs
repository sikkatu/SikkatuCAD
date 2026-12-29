// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Where the bars of a model lie: the axis of each one in the world, the concrete round them, and which bars come near one
//! another. Distances are those of axes and radii: the faces of a drawn tube lie nearer to its axis than the surface of
//! the bar does, and a gap between two drawn bars is wider than the real one.
use std::collections::BTreeMap;

use ifc::EntityId;

use super::ifc_bar::Bar;
use super::ifc_edit::apply_pt;
use super::ifc_position::Steelwork;
use super::ifc_takeoff::Reader;
use super::IfcDoc;
use crate::solids::{add, cross, dot, len, mul, sub, unit, Cube, Solid, P};

/// A bar with ribs is so much thicker than its number says.
pub(super) const RIBS: f64 = 1.08;
/// By less than this a hand moves two bars apart: SIKKATU judges by the same number.
pub(super) const BY_HAND: f64 = 0.002;
/// Bodies that are drawn into one another by less than this touch.
const DRAWN: f64 = 0.0005;
/// Bars whose surfaces are nearer than this are looked at together.
pub(super) const NEAR: f64 = 0.06;
/// A long straight part is looked through in pieces of this length.
const PIECE: f64 = 0.5;

/// One bar in the world.
pub(super) struct Rod {
    pub id: EntityId,
    pub host: Option<EntityId>,
    /// `lower`, `upper`, `level`, `upright` or `ties`.
    pub face: &'static str,
    pub r: f64,
    pub points: Vec<P>,
    /// The longest straight part: where it begins, which way it goes and how long it is.
    pub from: P,
    pub along: P,
    pub long: f64,
}

impl Rod {
    pub fn d(&self) -> f64 {
        2.0 * self.r
    }

    pub fn tie(&self) -> bool {
        self.face == "ties"
    }

    pub fn middle(&self) -> P {
        add(self.from, mul(self.along, self.long / 2.0))
    }

    /// The middle of its box: where a stirrup stands.
    pub fn centre(&self) -> P {
        Cube::of(self.points.iter().copied()).middle()
    }

    /// Where along `u` its longest part begins and ends.
    pub fn span(&self, u: P) -> (f64, f64) {
        let (a, b) = (dot(self.from, u), dot(add(self.from, mul(self.along, self.long)), u));
        (a.min(b), a.max(b))
    }

    /// Points along the axis, no further apart than `step`, the two ends `less` before the real ones; with the way that
    /// the bar goes there.
    pub fn walk(&self, step: f64, less: f64) -> Vec<(P, P)> {
        let mut out = Vec::new();
        let last = self.points.len() - 1;
        for (i, w) in self.points.windows(2).enumerate() {
            let v = sub(w[1], w[0]);
            let (Some(u), l) = (unit(v), len(v)) else { continue };
            let from = if i == 0 { less.min(l / 2.0) } else { 0.0 };
            let to = if i + 1 == last { l - less.min(l / 2.0) } else { l };
            let n = ((to - from) / step).ceil().max(1.0) as usize;
            let first = if i == 0 { 0 } else { 1 };
            out.extend((first..=n).map(|k| (add(w[0], mul(u, from + (to - from) * k as f64 / n as f64)), u)));
        }
        out
    }
}

/// A body of concrete.
pub(super) struct Cast {
    pub id: EntityId,
    pub kind: &'static str,
    pub solid: Solid,
    pub volume: f64,
}

/// The way that a body lies.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Form {
    /// A slab or a wall: the way through it, and how thick it is.
    Plate(P, f64),
    /// A beam: the way along it.
    Line(P),
    Post,
    Block,
}

/// The volume in a closed surface.
fn volume(tris: &[[P; 3]]) -> f64 {
    let from = tris[0][0];
    tris.iter().map(|t| dot(sub(t[0], from), cross(sub(t[1], from), sub(t[2], from)))).sum::<f64>().abs() / 6.0
}

impl Cast {
    /// How far the body reaches along `u`.
    pub fn span(&self, u: P) -> (f64, f64) {
        self.solid.tris.iter().flatten().map(|p| dot(*p, u)).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)))
    }

    /// `run`: the way that its longest bars go.
    pub fn form(&self, run: Option<P>) -> Form {
        let size = sub(self.solid.cube.hi, self.solid.cube.lo);
        let faces = |n: P| {
            let (mut flat, mut all) = (0.0, 0.0);
            for t in &self.solid.tris {
                let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let a = len(c);
                all += a;
                if dot(c, n).abs() > 0.999 * a {
                    flat += a;
                }
            }
            flat / f64::max(all, 1e-9)
        };
        let up = [0.0, 0.0, 1.0];
        match self.kind {
            "column" => Form::Post,
            "slab" | "roof" | "footing" if size[2] < size[0].min(size[1]) / 3.0 && faces(up) > 0.6 => Form::Plate(up, size[2]),
            "wall" => {
                // the way through a wall is that of its largest faces that stand upright
                let mut by: Vec<(P, f64)> = Vec::new();
                for t in &self.solid.tris {
                    let c = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                    let Some(n) = unit(c).filter(|n| n[2].abs() < 0.01) else { continue };
                    match by.iter_mut().find(|b| dot(b.0, n).abs() > 0.999) {
                        Some(b) => b.1 += len(c),
                        None => by.push((n, len(c))),
                    }
                }
                let Some(n) = by.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|b| b.0) else { return Form::Block };
                let (a, b) = self.span(n);
                Form::Plate(n, b - a)
            }
            "beam" | "member" | "footing" => match run.filter(|u| u[2].abs() < 0.1) {
                Some(u) => {
                    let ((a, b), (c, d)) = (self.span(u), self.span(cross(up, u)));
                    if b - a > 2.5 * (d - c) && b - a > 2.5 * size[2] { Form::Line(u) } else { Form::Block }
                }
                None => Form::Block,
            },
            _ => Form::Block,
        }
    }
}

/// The nearest points of two straight pieces.
pub(super) fn nearest(a: [P; 2], b: [P; 2]) -> (P, P) {
    let (u, v, w) = (sub(a[1], a[0]), sub(b[1], b[0]), sub(a[0], b[0]));
    let (uu, uv, vv, uw, vw) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let det = uu * vv - uv * uv;
    let mut s = if det > 1e-9 * uu * vv { ((uv * vw - vv * uw) / det).clamp(0.0, 1.0) } else { 0.0 };
    let mut t = if vv > 0.0 { (uv * s + vw) / vv } else { 0.0 };
    if !(0.0..=1.0).contains(&t) {
        t = t.clamp(0.0, 1.0);
        s = if uu > 0.0 { ((uv * t - uw) / uu).clamp(0.0, 1.0) } else { 0.0 };
    }
    (add(a[0], mul(u, s)), add(b[0], mul(v, t)))
}

type Cell = [i32; 3];

/// All the pieces of the bars by where they are.
pub(super) struct Grid {
    cells: Vec<(Cell, u32)>,
    pieces: Vec<(u32, [P; 2])>,
}

fn cells_of(p: [P; 2], by: f64) -> (Cell, Cell) {
    let at = |x: f64| (x / PIECE).floor() as i32;
    ([0, 1, 2].map(|k| at(p[0][k].min(p[1][k]) - by)), [0, 1, 2].map(|k| at(p[0][k].max(p[1][k]) + by)))
}

fn over((lo, hi): (Cell, Cell)) -> impl Iterator<Item = Cell> {
    (lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])))
}

/// Two bars and how they lie to one another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pair {
    /// From axis to axis where they are nearest.
    pub apart: f64,
    pub at: P,
}

impl Pair {
    /// By how much the two are in each other's way: bars that touch are not, they are tied so.
    pub fn short(&self, a: &Rod, b: &Rod) -> Option<f64> {
        let needs = a.r + b.r;
        let short = RIBS * needs - self.apart;
        (needs - self.apart > DRAWN && short > BY_HAND).then_some(short)
    }
}

impl Grid {
    pub fn of(rods: &[Rod]) -> Grid {
        let mut pieces = Vec::new();
        for (i, r) in rods.iter().enumerate() {
            for w in r.points.windows(2) {
                let v = sub(w[1], w[0]);
                let n = (len(v) / PIECE).ceil().max(1.0) as usize;
                let at = |k: usize| add(w[0], mul(v, k as f64 / n as f64));
                pieces.extend((0..n).map(|k| (i as u32, [at(k), at(k + 1)])));
            }
        }
        let mut cells: Vec<(Cell, u32)> = Vec::with_capacity(2 * pieces.len());
        for (k, (i, p)) in pieces.iter().enumerate() {
            cells.extend(over(cells_of(*p, rods[*i as usize].r + NEAR / 2.0)).map(|c| (c, k as u32)));
        }
        cells.sort_unstable();
        Grid { cells, pieces }
    }

    /// The bars that come nearer to one another than [`NEAR`], each pair once.
    pub fn pairs(&self, rods: &[Rod]) -> BTreeMap<(u32, u32), Pair> {
        let mut found: Vec<((u32, u32), Pair)> = Vec::new();
        for cell in self.cells.chunk_by(|a, b| a.0 == b.0) {
            let c = cell[0].0;
            for (n, x) in cell.iter().enumerate() {
                let (i, p) = &self.pieces[x.1 as usize];
                let a = &rods[*i as usize];
                for y in &cell[n + 1..] {
                    let (j, q) = &self.pieces[y.1 as usize];
                    let b = &rods[*j as usize];
                    if i == j || a.id == b.id {
                        continue;
                    }
                    let most = a.r + b.r + NEAR;
                    if (0..3).any(|k| p[0][k].min(p[1][k]) - q[0][k].max(q[1][k]) > most || q[0][k].min(q[1][k]) - p[0][k].max(p[1][k]) > most) {
                        continue;
                    }
                    // the two are together in several cells: they count in the first one
                    let (lo, other) = (cells_of(*p, a.r + NEAR / 2.0).0, cells_of(*q, b.r + NEAR / 2.0).0);
                    if (0..3).any(|k| lo[k].max(other[k]) != c[k]) {
                        continue;
                    }
                    let (s, t) = nearest(*p, *q);
                    let apart = len(sub(s, t));
                    if apart < most {
                        found.push(((*i.min(j), *i.max(j)), Pair { apart, at: mul(add(s, t), 0.5) }));
                    }
                }
            }
        }
        // the nearest place of each pair, the first of equal ones wherever it was found
        found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.apart.total_cmp(&b.1.apart)).then(a.1.at[0].total_cmp(&b.1.at[0])).then(a.1.at[1].total_cmp(&b.1.at[1])).then(a.1.at[2].total_cmp(&b.1.at[2])));
        found.dedup_by(|a, b| a.0 == b.0);
        found.into_iter().collect()
    }

    /// Whether a bar that is moved by `by` runs into any other than those of `with`, which move along.
    pub fn free(&self, rods: &[Rod], of: usize, by: P, with: &[usize]) -> bool {
        let a = &rods[of];
        for w in a.points.windows(2) {
            let v = sub(w[1], w[0]);
            let n = (len(v) / PIECE).ceil().max(1.0) as usize;
            for k in 0..n {
                let at = |k: usize| add(add(w[0], mul(v, k as f64 / n as f64)), by);
                let p = [at(k), at(k + 1)];
                for c in over(cells_of(p, a.r)) {
                    let from = self.cells.partition_point(|x| x.0 < c);
                    for x in self.cells[from..].iter().take_while(|x| x.0 == c) {
                        let (j, q) = &self.pieces[x.1 as usize];
                        let j = *j as usize;
                        if j == of || rods[j].id == a.id || with.contains(&j) {
                            continue;
                        }
                        let (s, t) = nearest(p, *q);
                        if (Pair { apart: len(sub(s, t)), at: s }).short(a, &rods[j]).is_some() {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }
}

/// The nearest points of a straight piece and a triangle, as their distance.
pub(super) fn to_triangle(p: [P; 2], t: &[P; 3]) -> f64 {
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let Some(n) = unit(n) else { return f64::INFINITY };
    let over = |q: P| (0..3).all(|i| dot(cross(sub(t[(i + 1) % 3], t[i]), sub(q, t[i])), n) >= -1e-12);
    let h = p.map(|q| dot(sub(q, t[0]), n));
    if h[0] * h[1] < 0.0 && over(add(p[0], mul(sub(p[1], p[0]), h[0] / (h[0] - h[1])))) {
        return 0.0;
    }
    let ends = [0, 1].into_iter().filter(|i| over(sub(p[*i], mul(n, h[*i])))).map(|i| h[i].abs());
    let edges = (0..3).map(|i| { let (a, b) = nearest(p, [t[i], t[(i + 1) % 3]]); len(sub(a, b)) });
    ends.chain(edges).fold(f64::INFINITY, f64::min)
}

/// The bars of a model and the concrete that they lie in.
pub(super) struct Lying<'a> {
    pub steel: &'a Steelwork,
    pub rods: Vec<Rod>,
    pub casts: Vec<Cast>,
    /// The number of the concrete of an element.
    pub cast: BTreeMap<EntityId, usize>,
}

/// The kinds of elements that are cast.
pub(super) const CAST: &[&str] = &["wall", "slab", "roof", "column", "beam", "member", "pile", "footing", "stair"];

impl Cast {
    /// A body without its openings.
    pub fn new(r: &Reader, id: EntityId, kind: &'static str, tris: Vec<[P; 3]>) -> Cast {
        // where an opening is there is no concrete
        let (tris, closed) = match super::ifc_lay_rebar::opened(r.m, r.schema, id).filter(|t| crate::solids::watertight(t)) {
            Some(t) => (t, true),
            None => { let c = crate::solids::watertight(&tris); (tris, c) }
        };
        Cast { id, kind, volume: volume(&tris), solid: Solid { cube: Cube::of(tris.iter().flatten().copied()), closed, tris } }
    }
}

impl<'a> Lying<'a> {
    pub fn read(doc: &'a IfcDoc, r: &Reader) -> Result<Lying<'a>, super::ApiErr> {
        let steel = doc.steelwork()?;
        let mut axes: Vec<(EntityId, Vec<Bar>)> = Vec::new();
        for id in super::ifc_penetration::ids_of(r.m, r.schema, "IfcReinforcingElement") {
            axes.extend(r.bars.borrow_mut().of(id).map(|b| (id, b)));
        }
        let places = ifc::geometry::products_world_transforms(r.m, &r.units, axes.iter().map(|a| a.0));
        let mut rods = Vec::new();
        for ((id, bars), (_, place)) in axes.iter().zip(places) {
            let Ok(t) = place else { continue };
            for b in bars {
                let points: Vec<P> = b.axis.points.iter().map(|p| apply_pt(&t, *p)).collect();
                let long = points.windows(2).max_by(|x, y| len(sub(x[1], x[0])).total_cmp(&len(sub(y[1], y[0]))));
                let Some((w, u)) = long.and_then(|w| Some((w, unit(sub(w[1], w[0]))?))) else { continue };
                let (from, long) = (w[0], len(sub(w[1], w[0])));
                // the diameter by the words of the bar goes before the body that is drawn
                let r = steel.at.get(id).map_or(b.radius, |p| steel.positions[*p].diameter / 2.0);
                rods.push(Rod { id: *id, host: steel.host.get(id).copied(), face: steel.face.get(id).copied().unwrap_or("level"), r, points, from, along: u, long });
            }
        }
        let mut casts: Vec<Cast> = Vec::new();
        for (id, body) in &doc.meshes().run {
            let Some(kind) = r.kind(*id).and_then(|k| CAST.iter().find(|c| **c == k)) else { continue };
            let Ok(mesh) = &**body else { continue };
            let world: Vec<P> = mesh.positions.chunks_exact(3).map(|p| apply_pt(&mesh.world, [p[0] as f64, p[1] as f64, p[2] as f64])).collect();
            let tris: Vec<[P; 3]> = mesh.indices.chunks_exact(3).filter_map(|t| Some([*world.get(t[0] as usize)?, *world.get(t[1] as usize)?, *world.get(t[2] as usize)?])).collect();
            if tris.is_empty() {
                continue;
            }
            casts.push(Cast::new(r, *id, kind, tris));
        }
        let cast = casts.iter().enumerate().map(|(i, c)| (c.id, i)).collect();
        Ok(Lying { steel, rods, casts, cast })
    }

    /// The concrete that a point is in: `first` is asked before the others. A point right between two parts that are poured
    /// together is on the surface of both, in neither: a millimetre to one of the sides it is in one of them.
    pub fn within(&self, p: P, first: Option<usize>) -> Option<usize> {
        let of = |p: P| first.into_iter().chain(0..self.casts.len()).find(|i| crate::solids::inside(p, &self.casts[*i].solid));
        let aside = [0.0006, 0.0005, 0.0004];
        of(p).or_else(|| Some((of(add(p, aside))?, of(sub(p, aside))?).0))
    }

    /// Whether a point is in any other concrete than `but`.
    pub fn in_other(&self, p: P, but: usize) -> Option<usize> {
        (0..self.casts.len()).find(|i| *i != but && crate::solids::inside(p, &self.casts[*i].solid))
    }

    /// How much concrete there is between the surface of a bar at `p`, where it goes along `u`, and the nearest open face
    /// beside it: the thickness, and which way the face looks. Nothing for a point outside.
    pub fn cover(&self, p: P, u: P, r: f64, of: usize) -> Option<(f64, P)> {
        let c = &self.casts[of];
        if !crate::solids::inside(p, &c.solid) {
            return None;
        }
        let mut faces: Vec<(f64, P)> = Vec::new();
        for t in &c.solid.tris {
            let Some(n) = unit(cross(sub(t[1], t[0]), sub(t[2], t[0]))).filter(|n| dot(*n, u).abs() < 0.5) else { continue };
            let h = dot(sub(t[0], p), n);
            let foot = add(p, mul(n, h));
            if h.abs() < 1.0 && (0..3).all(|i| dot(cross(sub(t[(i + 1) % 3], t[i]), sub(foot, t[i])), n) >= -1e-9) {
                faces.push((h.abs(), mul(n, h.signum())));
            }
        }
        faces.sort_by(|a, b| a.0.total_cmp(&b.0));
        // a face with other concrete behind it is no face, nor is one between two bodies of the same element
        faces
            .into_iter()
            .find(|(h, n)| {
                let behind = add(p, mul(*n, h + 0.005));
                self.in_other(behind, of).is_none() && !crate::solids::inside(behind, &c.solid)
            })
            .map(|(h, n)| (h - r, n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rod(id: u64, points: Vec<P>, d: f64) -> Rod {
        let v = sub(points[1], points[0]);
        Rod { id: EntityId(id), host: None, face: "level", r: d / 2.0, from: points[0], along: unit(v).unwrap(), long: len(v), points }
    }

    #[test]
    fn bars_that_touch_are_tied_and_bars_in_one_another_are_in_the_way() {
        let at = |z: f64| vec![rod(1, vec![[0.0; 3], [3.0, 0.0, 0.0]], 0.016), rod(2, vec![[1.0, -1.0, z], [1.0, 1.0, z]], 0.008)];
        let short = |z: f64| { let r = at(z); Grid::of(&r).pairs(&r).get(&(0, 1)).map(|p| p.short(&r[0], &r[1])) };
        assert_eq!(short(0.012), Some(None), "they touch");
        // 1.08 times 12 mm, and there are 7
        assert!((short(0.007).flatten().unwrap() - 0.00596).abs() < 1e-9);
        assert_eq!(short(0.2), None);
        // a hand moves them apart
        assert_eq!(short(0.0117), Some(None));
        let r = at(0.007);
        let g = Grid::of(&r);
        assert_eq!([0.003, 0.004, 0.005].map(|z| g.free(&r, 1, [0.0, 0.0, z], &[])), [false, true, true]);
    }

    #[test]
    fn a_pair_is_found_once_wherever_it_is() {
        // two long bars side by side, 30 mm of air between them, and one far off
        let r: Vec<Rod> = [0.0, 0.05, 1.0].iter().enumerate().map(|(i, y)| rod(i as u64, vec![[-7.3, *y, 0.0], [5.1, *y, 0.0]], 0.02)).collect();
        let found = Grid::of(&r).pairs(&r);
        assert_eq!(found.keys().copied().collect::<Vec<_>>(), [(0, 1)]);
        assert!((found[&(0, 1)].apart - 0.05).abs() < 1e-12);
    }

    #[test]
    fn a_piece_and_a_triangle() {
        let t = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let far = |a: P, b: P| (to_triangle([a, b], &t) * 1000.0).round();
        assert_eq!([far([0.2, 0.2, 1.0], [0.2, 0.2, -1.0]), far([0.2, 0.2, 0.05], [0.3, 0.2, 0.08]), far([-0.03, -5.0, 0.0], [-0.03, 5.0, 0.0]), far([0.2, -0.1, -1.0], [0.2, -0.1, 1.0])], [0.0, 50.0, 30.0, 100.0]);
    }
}
