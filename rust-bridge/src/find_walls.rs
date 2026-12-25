// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `find_walls {layers?}`: the walls, doors, windows and rooms of a plan that somebody else drew. The drawing has only
//! lines; what they mean is proposed here, and the person takes it or not. What is taken becomes a house sketch
//! (`sketch.rs`): every room, door and window of the reply says what `sketch_add` makes of it.
//!
//! * A wall is two parallel lines, 40 to 800 mm apart, that run beside each other. A line bounds one wall only: of two
//!   neighbours that are near enough the thinner strip is the wall and what lies between two walls is not.
//! * Walls in one line with one thickness and a gap between them are one wall with an opening. An arc as large as the gap,
//!   or a half of it, is the way of a door; lines within the thickness of the wall are the glass of a window.
//! * A room is what the middle lines of the walls close in, with the openings shut. Its area is the one between the faces.
//!
//! `layers` are the layers of the walls (whoever asks has touched a wall). Without it a layer that calls itself one of walls
//! is taken, else the one whose walls close in the most. The other layers are looked at only for doors, windows and the names of rooms: stairs, columns and axes
//! on their own layers make no walls.

use std::collections::{BTreeMap, HashMap};

use acadrust::CadDocument;
use serde_json::{json, Value};

use crate::ifc_doc::ApiErr;
use crate::refusal::Refusal;
use crate::scene::{Prim, Scene};

type P2 = [f64; 2];

/// The thickness of a wall, millimetres.
const THIN: f64 = 40.0;
const THICK: f64 = 800.0;
/// The thickness of a wall whose layers are drawn, all of them together.
const LAYERS: f64 = 650.0;
/// The shortest piece of a wall: a pier between two windows.
const SHORT: f64 = 60.0;
/// The width of an opening.
const NARROW: f64 = 350.0;
const WIDE: f64 = 6500.0;
/// A gap without the sign of a door or a window is a doorway up to this width; a wider one is the end of the wall.
const DOORWAY: f64 = 1300.0;
/// Lines that are nearer lie on each other.
const SAME: f64 = 3.0;
/// The most lines that are looked at.
const MOST: usize = 200_000;

fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: P2) -> f64 {
    a[0].hypot(a[1])
}

struct Seg {
    a: P2,
    b: P2,
}

struct Bow {
    c: P2,
    r: f64,
    ends: [P2; 2],
    sweep: f64,
}

/// What the scene has, in millimetres.
#[derive(Default)]
struct Sheet {
    /// By layer.
    lines: BTreeMap<String, Vec<Seg>>,
    bows: Vec<Bow>,
    words: Vec<(String, P2, f64)>,
}

/// The arcs that a run of short pieces stands for: pieces of one length that turn by one angle.
fn bows_of(p: &[P2], out: &mut Vec<Bow>) {
    let step = |i: usize| sub(p[i + 1], p[i]);
    let turn = |i: usize| {
        let (a, b) = (step(i), step(i + 1));
        (a[0] * b[1] - a[1] * b[0]).atan2(dot(a, b))
    };
    let mut i = 0;
    while i + 3 < p.len() {
        let (t, l) = (turn(i), len(step(i + 1)));
        let mut j = i + 1;
        while j + 2 < p.len() && (turn(j) - t).abs() < 0.15 * t.abs() + 0.01 && (len(step(j)) - l).abs() < 0.1 * l {
            j += 1;
        }
        let sweep = t * (j - i + 1) as f64;
        if t.abs() > 0.01 && t.abs() < 0.8 && j - i >= 3 && sweep.abs() > 0.5 {
            // the circle through three of its points
            let (a, b, c) = (p[i], p[(i + j).div_ceil(2)], p[j + 1]);
            let (u, v) = (sub(b, a), sub(c, a));
            let d = 2.0 * (u[0] * v[1] - u[1] * v[0]);
            if d.abs() > 1e-6 {
                let (uu, vv) = (dot(u, u), dot(v, v));
                let o = [a[0] + (v[1] * uu - u[1] * vv) / d, a[1] + (u[0] * vv - v[0] * uu) / d];
                out.push(Bow { c: o, r: len(sub(a, o)), ends: [a, c], sweep: sweep.abs().to_degrees() });
            }
        }
        i = j.max(i + 1);
    }
}

impl Sheet {
    fn of(scene: &Scene, mm: f64, hidden: &[String]) -> Sheet {
        let mut out = Sheet::default();
        let off: Vec<&str> = scene.layers.iter().filter(|l| l.off || l.frozen).map(|l| l.name.as_str()).collect();
        let xy = |p: &[f64]| -> Vec<P2> { p.chunks_exact(3).map(|c| [c[0] * mm, c[1] * mm]).collect() };
        for p in &scene.prims {
            let m = crate::scene_emit::prim_meta(p);
            if off.contains(&m.l.as_str()) || hidden.contains(&m.l) || m.ty == "DIMENSION" || m.ty == "LEADER" {
                continue;
            }
            let mut path = |pts: Vec<P2>, closed: bool| {
                bows_of(&pts, &mut out.bows);
                let lines = out.lines.entry(m.l.clone()).or_default();
                lines.extend(pts.windows(2).map(|w| Seg { a: w[0], b: w[1] }));
                if let (true, [first, .., last]) = (closed, pts.as_slice()) {
                    lines.push(Seg { a: *last, b: *first });
                }
            };
            match p {
                Prim::Line { p, .. } => path(xy(p), false),
                Prim::Poly { p, closed, .. } => path(xy(p), *closed),
                Prim::Face { p, .. } => path(xy(p), true),
                Prim::Arc { c, r, a0, a1, .. } => {
                    let at = |a: f64| [(c[0] + r * a.to_radians().cos()) * mm, (c[1] + r * a.to_radians().sin()) * mm];
                    out.bows.push(Bow { c: [c[0] * mm, c[1] * mm], r: r * mm, ends: [at(*a0), at(*a1)], sweep: (a1 - a0).rem_euclid(360.0) });
                }
                Prim::Text { p, s, h, rot, w, .. } => {
                    let wide = w.unwrap_or_else(|| crate::font::text_width(s, *h));
                    let (sn, cs) = rot.to_radians().sin_cos();
                    let mid = [p[0] + (wide * cs - h * sn) / 2.0, p[1] + (wide * sn + h * cs) / 2.0];
                    out.words.push((s.trim().to_string(), [mid[0] * mm, mid[1] * mm], h * mm));
                }
                _ => {}
            }
        }
        out.bows.retain(|b| b.r > 300.0 && b.r < 2500.0 && b.sweep > 30.0 && b.sweep < 190.0);
        out
    }
}

/// Lines of one direction: where they lie across it, and from where to where they run.
struct Row {
    d: P2,
    lines: Vec<(f64, f64, f64)>,
}

/// The lines by their directions, those that lie on each other taken together.
fn rows_of(segs: &[&Seg]) -> Vec<Row> {
    let mut by: HashMap<i64, Vec<(f64, P2, P2)>> = HashMap::new();
    for s in segs {
        let d = sub(s.b, s.a);
        if len(d) < 20.0 {
            continue;
        }
        let a = d[1].atan2(d[0]).to_degrees().rem_euclid(180.0);
        by.entry((a * 2.0).round() as i64 % 360).or_default().push((a, s.a, s.b));
    }
    // directions that a border of the grid of half degrees has parted
    let mut keys: Vec<i64> = by.keys().copied().collect();
    keys.sort_unstable();
    for k in keys {
        let near = (k + 1) % 360;
        if let (Some(a), Some(b)) = (by.get(&k), by.get(&near)) {
            let (from, to) = if a.len() < b.len() { (k, near) } else { (near, k) };
            let moved = by.remove(&from).unwrap_or_default();
            by.entry(to).or_default().extend(moved);
        }
    }
    let mut out = Vec::new();
    for list in by.into_values() {
        // the direction of the longest line stands for all of them
        let long = list.iter().max_by(|x, y| len(sub(x.2, x.1)).total_cmp(&len(sub(y.2, y.1)))).expect("not empty");
        let (s, c) = long.0.to_radians().sin_cos();
        let d = [c, s];
        let n = [-s, c];
        let mut lines: Vec<(f64, f64, f64)> = list
            .iter()
            .map(|(_, a, b)| {
                let (t0, t1) = (dot(*a, d), dot(*b, d));
                ((dot(*a, n) + dot(*b, n)) / 2.0, t0.min(t1), t0.max(t1))
            })
            .collect();
        lines.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
        let mut joined: Vec<(f64, f64, f64)> = Vec::new();
        for l in lines {
            let same = joined.iter_mut().rev().take_while(|j| l.0 - j.0 < SAME).find(|j| l.1 <= j.2 + SAME && l.2 >= j.1 - SAME);
            match same {
                Some(j) => (j.1, j.2) = (j.1.min(l.1), j.2.max(l.2)),
                None => joined.push(l),
            }
        }
        out.push(Row { d, lines: joined });
    }
    out.sort_by(|a, b| a.d[1].total_cmp(&b.d[1]));
    out
}

/// A piece of a wall: its faces across the direction, and from where to where it runs.
#[derive(Clone, Copy, Debug)]
struct Strip {
    c0: f64,
    c1: f64,
    t0: f64,
    t1: f64,
}

/// The strips between two lines that are walls.
fn strips_of(row: &Row) -> Vec<Strip> {
    let l = &row.lines;
    let mut all: Vec<(Strip, usize, usize)> = Vec::new();
    for i in 0..l.len() {
        for j in i + 1..l.len() {
            let gap = l[j].0 - l[i].0;
            if gap > THICK {
                break;
            }
            let (t0, t1) = (l[i].1.max(l[j].1), l[i].2.min(l[j].2));
            if gap >= THIN && t1 - t0 >= SHORT {
                all.push((Strip { c0: l[i].0, c1: l[j].0, t0, t1 }, i, j));
            }
        }
    }
    // the thinnest first; a line bounds a wall on one side only, or two layers of one wall
    all.sort_by(|a, b| (a.0.c1 - a.0.c0).total_cmp(&(b.0.c1 - b.0.c0)).then((b.0.t1 - b.0.t0).total_cmp(&(a.0.t1 - a.0.t0))));
    // from where to where a side of a line is taken, and how thick the wall there is: above it, below it
    let mut used: Vec<[Vec<(f64, f64, f64)>; 2]> = vec![[Vec::new(), Vec::new()]; l.len()];
    let mut out: Vec<Strip> = Vec::new();
    // what is wider than it is long is a pier when it stands in line with a wall, and else the end of a wall that runs
    // the other way: those come last
    for long in [true, false] {
        for (s, i, j) in &all {
            let thick = s.c1 - s.c0;
            let taken = |line: usize, side: usize| {
                let [same, other] = [&used[line][side], &used[line][1 - side]];
                let too_thick = other.iter().filter(|u| u.2 + thick > LAYERS);
                same.iter().chain(too_thick).map(|u| (u.0, u.1)).collect::<Vec<_>>()
            };
            for (t0, t1) in free((s.t0, s.t1), &taken(*i, 0), &taken(*j, 1)) {
                if t1 - t0 < SHORT || (t1 - t0 >= thick) != long {
                    continue;
                }
                if !long && !out.iter().any(|o| (o.c0 - s.c0).abs() < 12.0 && (o.c1 - s.c1).abs() < 12.0) {
                    continue;
                }
                used[*i][0].push((t0, t1, thick));
                used[*j][1].push((t0, t1, thick));
                out.push(Strip { t0, t1, ..*s });
            }
        }
    }
    out
}

/// The parts of a stretch that neither list covers.
fn free(s: (f64, f64), a: &[(f64, f64)], b: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut left = vec![s];
    for u in a.iter().chain(b) {
        left = left
            .into_iter()
            .flat_map(|(x, y)| [(x, y.min(u.0)), (x.max(u.1), y)].into_iter().filter(|(p, q)| q - p > 1e-6 && (*q <= u.0 + 1e-6 || *p >= u.1 - 1e-6)))
            .collect();
    }
    left
}

#[derive(Clone, Debug)]
struct Gap {
    t0: f64,
    t1: f64,
    kind: &'static str,
    /// Something says that it is one: an arc, or glass.
    sure: bool,
}

/// A wall: its middle line, its thickness and its openings, places along `d`.
#[derive(Clone, Debug)]
struct Wall {
    d: P2,
    c: f64,
    thick: f64,
    t0: f64,
    t1: f64,
    solid: f64,
    gaps: Vec<Gap>,
}

impl Wall {
    fn at(&self, t: f64) -> P2 {
        [self.d[0] * t - self.d[1] * self.c, self.d[1] * t + self.d[0] * self.c]
    }
}

/// What a gap between two pieces of a wall is.
fn gap_of(d: P2, s: &Strip, t0: f64, t1: f64, sheet: &Sheet, other: &[(f64, f64, f64)]) -> Option<Gap> {
    let wide = t1 - t0;
    if !(NARROW..=WIDE).contains(&wide) {
        return None;
    }
    let n = [-d[1], d[0]];
    let mid = (s.c0 + s.c1) / 2.0;
    let near = (s.c1 - s.c0) / 2.0 + 0.2 * wide.min(1500.0);
    // the hinge of a door is at a jamb, and its leaf is as long as the gap, or half as long
    let at_jamb = |p: P2| {
        let (t, c) = (dot(p, d), dot(p, n));
        (c - mid).abs() < near && ((t - t0).abs() < 0.15 * wide + 30.0 || (t - t1).abs() < 0.15 * wide + 30.0)
    };
    let door = sheet.bows.iter().any(|b| {
        let fits = |w: f64| (b.r - w).abs() < 0.18 * w;
        at_jamb(b.c) && (fits(wide) || fits(wide / 2.0)) && b.ends.iter().any(|e| (dot(*e, n) - mid).abs() < near)
    });
    if door && wide < 3000.0 {
        return Some(Gap { t0, t1, kind: "door", sure: true });
    }
    let across = s.c1 - s.c0;
    // glass goes from jamb to jamb: a line that runs on past them is something else
    let panes = |c0: f64, c1: f64| other.iter().filter(|l| l.0 > c0 && l.0 < c1 && (l.1 - t0).abs() < 0.15 * wide + 60.0 && (l.2 - t1).abs() < 0.15 * wide + 60.0).count();
    // one line in a wide gap may be anything
    let glass = panes(s.c0 + 0.12 * across, s.c1 - 0.12 * across) >= if wide < 2500.0 { 1 } else { 2 };
    if glass {
        return Some(Gap { t0, t1, kind: "window", sure: true });
    }
    // a threshold: lines along the faces of the wall and nothing between them
    let runs = |c: f64| other.iter().any(|l| (l.0 - c).abs() < SAME && l.1 < t0 + 30.0 && l.2 > t1 - 30.0);
    let sill = runs(s.c0) || runs(s.c1);
    (wide <= DOORWAY || (sill && wide < 4000.0)).then_some(Gap { t0, t1, kind: "door", sure: false })
}

/// Lines square to a direction, as places along it and from where to where they run across it.
fn square_to(d: P2, rows: &[Row]) -> Vec<(f64, f64, f64)> {
    let n = [-d[1], d[0]];
    let mut out = Vec::new();
    for r in rows.iter().filter(|r| dot(r.d, d).abs() < 0.01) {
        let m = [-r.d[1], r.d[0]];
        let (k, up) = (dot(m, d).signum(), dot(r.d, n) > 0.0);
        out.extend(r.lines.iter().map(|l| if up { (l.0 * k, l.1, l.2) } else { (l.0 * k, -l.2, -l.1) }));
    }
    out
}

fn walls_of(rows: &[Row], sheet: &Sheet, all: &[Row]) -> Vec<Wall> {
    let mut out: Vec<Wall> = Vec::new();
    for row in rows {
        let mut strips = strips_of(row);
        strips.sort_by(|a, b| a.c0.total_cmp(&b.c0).then(a.t0.total_cmp(&b.t0)));
        // every line of the drawing along this direction: the glass of windows
        let beside = along_with(row.d, all);
        let crossing = square_to(row.d, rows);
        // the end of a piece of a wall is closed by a line as long as the wall is thick; where another wall meets it there
        // is none
        let capped = |s: &Strip, t: f64| crossing.iter().any(|l| (l.0 - t).abs() < 2.0 * SAME && l.1 > s.c0 - 15.0 && l.2 < s.c1 + 15.0 && l.2 - l.1 > 0.6 * (s.c1 - s.c0));
        let covered = |c: f64, t0: f64, t1: f64| row.lines.iter().any(|l| (l.0 - c).abs() < SAME && l.1 < t0 + 5.0 && l.2 > t1 - 5.0);
        let mut used = vec![false; strips.len()];
        for i in 0..strips.len() {
            if used[i] {
                continue;
            }
            used[i] = true;
            let s = strips[i];
            let mut line: Vec<Strip> = vec![s];
            for j in i + 1..strips.len() {
                let o = strips[j];
                if o.c0 - s.c0 > 12.0 {
                    break;
                }
                if !used[j] && (o.c0 - s.c0).abs() <= 12.0 && (o.c1 - s.c1).abs() <= 12.0 {
                    used[j] = true;
                    line.push(o);
                }
            }
            line.sort_by(|a, b| a.t0.total_cmp(&b.t0));
            let start = |x: &Strip| Wall { d: row.d, c: (s.c0 + s.c1) / 2.0, thick: s.c1 - s.c0, t0: x.t0, t1: x.t1, solid: x.t1 - x.t0, gaps: Vec::new() };
            let mut w = start(&line[0]);
            for x in &line[1..] {
                let hole = x.t0 - w.t1;
                // where another wall comes in one face is broken, where two walls cross both are
                let met = hole <= THICK && (covered(s.c0, w.t1, x.t0) || covered(s.c1, w.t1, x.t0) || !(capped(&s, w.t1) && capped(&s, x.t0)));
                if hole < 60.0 || met {
                    w.solid += x.t1 - x.t0;
                    w.t1 = w.t1.max(x.t1);
                    continue;
                }
                match gap_of(row.d, &s, w.t1, x.t0, sheet, &beside) {
                    Some(g) => {
                        w.gaps.push(g);
                        w.solid += x.t1 - x.t0;
                        w.t1 = x.t1;
                    }
                    None => out.push(std::mem::replace(&mut w, start(x))),
                }
            }
            out.push(w);
        }
    }
    beside_a_wall(&mut out, sheet, all);
    // a column, a flue: as wide as it is long, and nothing goes on from it
    out.retain(|w| w.solid >= 1.5 * w.thick || !w.gaps.is_empty() || meets(w));
    out
}

/// A door or a window that begins at the face of another wall has a piece of its own wall on one side only.
fn beside_a_wall(walls: &mut [Wall], sheet: &Sheet, all: &[Row]) {
    let faces: Vec<(P2, f64, f64, f64, f64)> = walls.iter().map(|w| (w.d, w.c - w.thick / 2.0, w.c + w.thick / 2.0, w.t0, w.t1)).collect();
    for w in walls.iter_mut() {
        let n = [-w.d[1], w.d[0]];
        let s = Strip { c0: w.c - w.thick / 2.0, c1: w.c + w.thick / 2.0, t0: w.t0, t1: w.t1 };
        let mut near: [Option<f64>; 2] = [None, None];
        for (d, c0, c1, t0, t1) in &faces {
            if dot(*d, w.d).abs() > 0.02 {
                continue;
            }
            // the other wall goes past the end of this one
            let m = [-d[1], d[0]];
            let k = dot(m, w.d).signum();
            let (f0, f1) = ((c0 * k).min(c1 * k), (c0 * k).max(c1 * k));
            let j = dot(*d, n).signum();
            let (e0, e1) = ((t0 * j).min(t1 * j), (t0 * j).max(t1 * j));
            if e0 > w.c + w.thick || e1 < w.c - w.thick {
                continue;
            }
            if f0 >= w.t1 + NARROW && near[1].is_none_or(|x| f0 < x) {
                near[1] = Some(f0);
            }
            if f1 <= w.t0 - NARROW && near[0].is_none_or(|x| f1 > x) {
                near[0] = Some(f1);
            }
        }
        let beside: Vec<(f64, f64, f64)> = along_with(w.d, all);
        if let Some(g) = near[1].and_then(|f| gap_of(w.d, &s, w.t1, f, sheet, &beside)).filter(|g| g.sure) {
            w.t1 = g.t1;
            w.gaps.push(g);
        }
        if let Some(g) = near[0].and_then(|f| gap_of(w.d, &s, f, w.t0, sheet, &beside)).filter(|g| g.sure) {
            w.t0 = g.t0;
            w.gaps.insert(0, g);
        }
    }
}

/// The faces of two walls end at the corner between them, their middle lines go on to where they meet.
fn to_corners(walls: &mut [Wall]) {
    let was: Vec<Wall> = walls.to_vec();
    for (i, w) in walls.iter_mut().enumerate() {
        let n = [-w.d[1], w.d[0]];
        let (mut t0, mut t1) = (w.t0, w.t1);
        let (mut far0, mut far1) = (f64::INFINITY, f64::INFINITY);
        for (j, o) in was.iter().enumerate() {
            // the angle between them
            let s = dot(o.d, n);
            if i == j || s.abs() < 0.1 {
                continue;
            }
            // where along this wall, and where along the other
            let q = o.at(0.0);
            let u = (w.c - dot(q, n)) / s;
            let t = dot(q, w.d) + dot(o.d, w.d) * u;
            let reach = (o.thick / 2.0 + 60.0) / s.abs() + w.thick / 2.0 * (dot(o.d, w.d) / s).abs();
            let spare = (w.thick / 2.0 + 60.0) / s.abs() + o.thick / 2.0 * (dot(o.d, w.d) / s).abs();
            if u < o.t0 - spare || u > o.t1 + spare {
                continue;
            }
            for (end, best, far) in [(w.t0, &mut t0, &mut far0), (w.t1, &mut t1, &mut far1)] {
                let d = (t - end).abs();
                if d <= reach && d < *far {
                    (*best, *far) = (t, d);
                }
            }
        }
        (w.t0, w.t1) = (t0, t1);
    }
}

/// The lines along a direction: where they lie across it, and from where to where they run.
fn along_with(d: P2, rows: &[Row]) -> Vec<(f64, f64, f64)> {
    let n = [-d[1], d[0]];
    let mut out = Vec::new();
    for r in rows.iter().filter(|r| (r.d[0] * d[1] - r.d[1] * d[0]).abs() < 0.01) {
        let (k, turned) = (dot([-r.d[1], r.d[0]], n), dot(r.d, d) < 0.0);
        out.extend(r.lines.iter().map(|l| if turned { (l.0 * k, -l.2, -l.1) } else { (l.0 * k, l.1, l.2) }));
    }
    out
}

/// A short piece that stands alone is no wall.
fn meets(w: &Wall) -> bool {
    w.t1 - w.t0 >= 2.0 * w.thick
}

/// The name of a room among the words in it, and its kind.
fn name_in(words: &[(String, P2, f64)], room: &[P2]) -> (Option<String>, Option<&'static str>) {
    let in_room: Vec<&(String, P2, f64)> = words.iter().filter(|w| crate::fill::point_in_region(w.1, &[room.to_vec()])).collect();
    let named = |w: &&&(String, P2, f64)| {
        let s = crate::sketch::caption_name(&w.0);
        s.chars().filter(|c| c.is_alphabetic()).count() > 2 && s.chars().filter(char::is_ascii_digit).count() * 2 < s.chars().count()
    };
    // "102 Kitchen", "1B04 LAB": the number of a room stands before its name
    let bare = |s: &str| -> String {
        let s = crate::sketch::caption_name(s);
        match s.split_once(' ') {
            Some((n, rest)) if n.chars().any(|c| c.is_ascii_digit()) && rest.chars().next().is_some_and(char::is_alphabetic) => rest.trim().to_string(),
            _ => s,
        }
    };
    let mut found: Vec<&&(String, P2, f64)> = in_room.iter().filter(named).collect();
    // a word that says a kind of room first, then the largest letters
    found.sort_by(|a, b| {
        let kind = |w: &(String, P2, f64)| crate::sketch::kind_of_name(&bare(&w.0)).is_none();
        kind(a).cmp(&kind(b)).then(b.2.total_cmp(&a.2))
    });
    match found.first() {
        Some(w) => (Some(bare(&w.0)), crate::sketch::kind_of_name(&bare(&w.0))),
        None => (None, None),
    }
}

/// Points of an outline without the ways there and back along a wall that ends in the room, and without points on a
/// straight side.
fn clean(mut p: Vec<P2>) -> Vec<P2> {
    let near = |a: P2, b: P2| len(sub(a, b)) < 1.0;
    let mut again = true;
    while again && p.len() > 3 {
        again = false;
        for i in 0..p.len() {
            let n = p.len();
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (u, v) = (sub(b, a), sub(c, b));
            let straight = (u[0] * v[1] - u[1] * v[0]).abs() < 0.5 * len(u).max(len(v)).max(1.0);
            if near(a, b) || (near(a, c) || straight) {
                p.remove(i);
                again = true;
                break;
            }
        }
    }
    p
}

/// `find_walls`.
pub(crate) fn op(doc: &CadDocument, scene: &Scene, v: &Value) -> Result<Value, ApiErr> {
    let names = |key: &'static str| -> Result<Vec<String>, ApiErr> {
        match v.get(key) {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(x) => x
                .as_array()
                .and_then(|a| a.iter().map(|s| s.as_str().map(str::to_string)).collect::<Option<Vec<_>>>())
                .ok_or_else(|| Refusal::bad("param_bad_value", format!("\"{key}\" is a list of names of layers")).param(key).into()),
        }
    };
    let (wanted, hidden) = (names("layers")?, names("hidden_layers")?);
    for l in &wanted {
        if !scene.layers.iter().any(|x| x.name == *l) {
            return Err(Refusal::new("not_found", "no_such_layer", format!("the drawing has no layer {l}")).param("layers").into());
        }
    }
    let mm = v.get("mm_per_unit").and_then(Value::as_f64).filter(|x| *x > 0.0).unwrap_or_else(|| {
        // a drawing that says nothing of its unit: metres when it is no larger than a street
        let told = crate::sketch::mm_per_unit(doc.header.insertion_units);
        let size = (scene.bounds[3] - scene.bounds[0]).max(scene.bounds[4] - scene.bounds[1]);
        if doc.header.insertion_units == 0 && size < 400.0 { 1000.0 } else { told }
    });
    let sheet = Sheet::of(scene, mm, &hidden);
    let total: usize = sheet.lines.values().map(Vec::len).sum();
    if total > MOST {
        return Err(Refusal::bad("too_many_lines", format!("the drawing has {total} lines, more than {MOST}: hide the layers that are not the plan")).param("hidden_layers").into());
    }
    let every: Vec<Row> = rows_of(&sheet.lines.values().flatten().collect::<Vec<_>>());
    // how much of a wall each layer has
    let mut score: Vec<(String, f64, usize)> = sheet
        .lines
        .iter()
        .map(|(name, segs)| {
            let walls = walls_of(&rows_of(&segs.iter().collect::<Vec<_>>()), &sheet, &every);
            // the usual thickness only: the rows of a table are lines beside each other too
            let solid: f64 = walls.iter().filter(|w| (60.0..500.0).contains(&w.thick) && w.solid > 600.0).map(|w| w.solid).sum();
            (name.clone(), solid, segs.len())
        })
        .collect();
    let says = |name: &str| {
        let n = name.to_lowercase();
        ["wall", "wand", "muro", "стен", "墙", "mur"].iter().any(|w| n.contains(w))
    };
    score.sort_by(|a, b| says(&b.0).cmp(&says(&a.0)).then(b.1.total_cmp(&a.1)));
    let metres = |p: P2| [p[0] / 1000.0, p[1] / 1000.0];
    let found = |layers: &[String]| {
        let own: Vec<&Seg> = layers.iter().filter_map(|l| sheet.lines.get(l)).flatten().collect();
        let mut walls = walls_of(&rows_of(&own), &sheet, &every);
        to_corners(&mut walls);
        // a pier between two openings has four sides: two of them are faces of the wall it stands in
        walls.retain(|w| w.t1 - w.t0 > 50.0);
        walls.sort_by(|a, b| (b.t1 - b.t0).total_cmp(&(a.t1 - a.t0)));
        let rooms = crate::ifc_doc::between(&walls.iter().map(|w| (metres(w.at(w.t0)), metres(w.at(w.t1)), w.thick / 1000.0)).collect::<Vec<_>>());
        (walls, rooms)
    };
    // a layer that calls itself one of walls, else the one whose walls close in the most
    let used: Vec<String> = if !wanted.is_empty() {
        wanted
    } else if score.first().is_some_and(|s| says(&s.0) && s.1 > 0.0) {
        vec![score[0].0.clone()]
    } else {
        let shut = |l: &String| found(std::slice::from_ref(l)).1.iter().filter(|r| r.area > 0.7).map(|r| r.area).sum::<f64>();
        let some = score.iter().filter(|s| s.1 > 0.0).take(6).map(|s| (shut(&s.0), s.1, s.0.clone()));
        some.max_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))).map(|s| s.2).into_iter().collect()
    };
    let (walls, rooms) = found(&used);
    if walls.is_empty() {
        return Err(Refusal::bad("no_walls_found", "no two parallel lines at the distance of a wall: touch another layer").param("layers").into());
    }
    let out = 1.0 / mm;
    let put = |p: P2| json!([(p[0] * out * 1e4).round() / 1e4, (p[1] * out * 1e4).round() / 1e4]);
    let mut told_walls = Vec::new();
    let (mut doors, mut windows) = (Vec::new(), Vec::new());
    for (i, w) in walls.iter().enumerate() {
        told_walls.push(json!({"id": format!("w{}", i + 1), "a": put(w.at(w.t0)), "b": put(w.at(w.t1)), "thickness_mm": w.thick.round()}));
        for g in &w.gaps {
            let mid = w.at((g.t0 + g.t1) / 2.0);
            let list = if g.kind == "door" { &mut doors } else { &mut windows };
            list.push(json!({
                "id": format!("{}{}", if g.kind == "door" { "d" } else { "o" }, list.len() + 1), "a": put(w.at(g.t0)), "b": put(w.at(g.t1)), "at": put(mid),
                "width": (g.t1 - g.t0) * out, "width_mm": (g.t1 - g.t0).round(), "wall": format!("w{}", i + 1), "sure": g.sure,
            }));
        }
    }
    let mut told_rooms = Vec::new();
    for r in rooms.iter().filter(|r| r.area > 0.7) {
        let axes = clean(r.axes.iter().map(|p| [p[0] * 1000.0, p[1] * 1000.0]).collect());
        let clear: Vec<P2> = r.clear.iter().map(|p| [p[0] * 1000.0, p[1] * 1000.0]).collect();
        if axes.len() < 3 {
            continue;
        }
        let (name, kind) = name_in(&sheet.words, &clear);
        told_rooms.push(json!({
            "id": format!("r{}", told_rooms.len() + 1), "pts": axes.iter().map(|p| put(*p)).collect::<Vec<_>>(), "clear": clear.iter().map(|p| put(*p)).collect::<Vec<_>>(),
            "area_m2": (r.area * 100.0).round() / 100.0, "label_at": put([r.label[0] * 1000.0, r.label[1] * 1000.0]), "name": name, "kind": kind,
        }));
    }
    Ok(json!({
        "layers": used, "mm_per_unit": mm, "walls": told_walls, "doors": doors, "windows": windows, "rooms": told_rooms,
        "other_layers": score.iter().filter(|s| s.1 > 1000.0 && !used.contains(&s.0)).take(8).map(|s| json!({"name": s.0, "walls_mm": s.1.round()})).collect::<Vec<_>>(),
    }))
}
