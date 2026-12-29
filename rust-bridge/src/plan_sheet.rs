// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The plan of a storey as a sheet: a DXF drawing in millimetres with letters and signs of the size that they have on
//! paper at its scale. The numbers come from the model (`ifc_plan.rs`).
//!
//! * What is cut is thick and filled, what lies below is thin.
//! * Outside stand three rows of dimensions: openings and piers, axes, the whole. A row is on every side that has
//!   openings of its own; the axes and the whole stand below and at the left.
//! * Doors and windows have marks, one to a size, and a table of them; rooms have a name and an area.
//! * No word lies on another: a mark or a room takes the first free place of several.

use std::collections::BTreeMap;

use serde_json::{json, Value};

pub(crate) use crate::sheet::pen::Of;
use crate::sheet::pen::{wrapped, Sheet, AXES, BODY, COLUMN, DOOR, FLOOR, GLASS, LAYER, MARKS, ROOMS, STAIR, THING, TITLE, WALL};
use crate::sheet::place::{add, dot, grow, inside, len, mul, sub, unit, Taken, NOTHING, OVER_WORDS};
pub(crate) use crate::sheet::place::{area, Shape, P2};
use crate::sheet::table::{Cell, Table};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum What {
    Wall,
    Column,
    /// The layers in front of a wall that are elements of their own.
    Insulation,
    Facing,
    Glass,
    Fill,
    Stair,
    Rail,
    Slab,
    Thing,
    Other,
}

/// How a door opens: its own axis along the wall and the way it opens to.
#[derive(Clone, Debug)]
pub(crate) struct Leaf {
    moves: &'static str,
    side: &'static str,
    along: P2,
    to: P2,
}

impl Leaf {
    pub fn of(kind: Option<(&'static str, &'static str)>, along: P2, to: P2) -> Leaf {
        let (moves, side) = kind.unwrap_or(("swing", "none"));
        Leaf { moves, side, along: unit(along), to: unit(to) }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Opening {
    pub door: bool,
    /// It has a door or a window in it.
    pub filled: bool,
    pub a: P2,
    pub b: P2,
    /// Square to the wall.
    pub across: P2,
    pub thick: f64,
    pub sill: f64,
    pub head: f64,
    pub leaf: Option<Leaf>,
    /// The cut goes through it.
    pub cut: bool,
    /// The mark that the model gives it.
    pub given: Option<String>,
    pub mark: String,
    /// The GlobalId of the door or the window, else of the opening.
    pub guid: Of,
}

#[derive(Clone, Debug)]
pub(crate) struct Room {
    pub name: String,
    pub number: String,
    pub area: f64,
    pub shape: Shape,
    pub guid: Of,
}

#[derive(Clone, Debug)]
pub(crate) struct Axis {
    pub tag: String,
    pub points: Vec<P2>,
}

#[derive(Clone, Debug)]
pub(crate) struct Wall {
    pub a: P2,
    pub b: P2,
    pub thick: f64,
    pub outer: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Plan {
    pub name: String,
    /// The floor over the zero of the building, metres.
    pub level: f64,
    /// How far the model is turned on the sheet, degrees.
    pub turn: f64,
    pub north: P2,
    /// The outlines of what is cut, elements of one kind that touch in one.
    pub cut: Vec<(What, Shape)>,
    /// The same walls and columns one by one.
    pub bodies: Vec<(Shape, Of)>,
    pub seen: Vec<(What, Shape, Of)>,
    pub walls: Vec<Wall>,
    pub openings: Vec<Opening>,
    pub rooms: Vec<Room>,
    pub axes: Vec<Axis>,
}

// ---------------------------------------------------------------------------------------------------------------- words

fn words(lang: &str) -> &'static [(&'static str, &'static str)] {
    match lang.get(..2).unwrap_or("en").to_ascii_lowercase().as_str() {
        "ru" => &[
            ("plan", "План этажа"),
            ("at", "План на отм."),
            ("level", "отм."),
            ("door", "Д-"),
            ("window", "ОК-"),
            ("opening", "П-"),
            ("openings", "Проёмы"),
            ("mark", "Марка"),
            ("size", "Ширина × высота, мм"),
            ("sill", "Низ от пола, мм"),
            ("qty", "Кол."),
            ("rooms", "Помещения"),
            ("no", "№"),
            ("name", "Наименование"),
            ("area", "Площадь, м²"),
            ("sum", "Всего"),
            ("m2", "м²"),
            ("n", "С"),
        ],
        "es" => &[
            ("plan", "Planta"),
            ("at", "Planta en el nivel"),
            ("level", "N.P.T."),
            ("door", "P-"),
            ("window", "V-"),
            ("opening", "O-"),
            ("openings", "Vanos"),
            ("mark", "Marca"),
            ("size", "Ancho × alto, mm"),
            ("sill", "Antepecho, mm"),
            ("qty", "Cant."),
            ("rooms", "Espacios"),
            ("no", "No."),
            ("name", "Nombre"),
            ("area", "Área, m²"),
            ("sum", "Total"),
            ("m2", "m²"),
            ("n", "N"),
        ],
        "zh" => &[
            ("plan", "平面图"),
            ("at", "平面图，标高"),
            ("level", "标高"),
            ("door", "M-"),
            ("window", "C-"),
            ("opening", "D-"),
            ("openings", "门窗表"),
            ("mark", "编号"),
            ("size", "宽 × 高 (mm)"),
            ("sill", "窗台高 (mm)"),
            ("qty", "数量"),
            ("rooms", "房间"),
            ("no", "序号"),
            ("name", "名称"),
            ("area", "面积 (m²)"),
            ("sum", "合计"),
            ("m2", "m²"),
            ("n", "北"),
        ],
        "th" => &[
            ("plan", "แปลนพื้น"),
            ("at", "แปลนระดับ"),
            ("level", "ระดับ"),
            ("door", "ป-"),
            ("window", "น-"),
            ("opening", "ช-"),
            ("openings", "ช่องเปิด"),
            ("mark", "รหัส"),
            ("size", "กว้าง × สูง (มม.)"),
            ("sill", "ความสูงธรณี (มม.)"),
            ("qty", "จำนวน"),
            ("rooms", "ห้อง"),
            ("no", "ลำดับ"),
            ("name", "ชื่อ"),
            ("area", "พื้นที่ (ตร.ม.)"),
            ("sum", "รวม"),
            ("m2", "ตร.ม."),
            ("n", "น"),
        ],
        _ => &[
            ("plan", "Floor plan"),
            ("at", "Plan at level"),
            ("level", "level"),
            ("door", "D-"),
            ("window", "W-"),
            ("opening", "O-"),
            ("openings", "Openings"),
            ("mark", "Mark"),
            ("size", "Width × height, mm"),
            ("sill", "Sill, mm"),
            ("qty", "Qty"),
            ("rooms", "Rooms"),
            ("no", "No."),
            ("name", "Name"),
            ("area", "Area, m²"),
            ("sum", "Total"),
            ("m2", "m²"),
            ("n", "N"),
        ],
    }
}

fn word(lang: &str, key: &str) -> &'static str {
    words(lang).iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v)
}

/// A number with a decimal comma where the language has one.
fn decimal(x: f64, digits: usize, lang: &str) -> String {
    // half of the last digit goes up, as everybody reckons it: 7.935 is 7.94, though the nearest number of the machine is less
    let s = format!("{:.digits$}", x + x.signum() * x.abs().max(1.0) * 1e-9);
    let s = if s.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') { s.trim_start_matches('-').to_string() } else { s };
    if lang.starts_with("ru") { s.replace('.', ",") } else { s }
}

// ------------------------------------------------------------------------------------------------------------ the sheet

/// The places along one side: values with those that are nearer than `near` to the one before left out; the ends stay.
pub(crate) fn ladder(mut v: Vec<f64>, near: f64) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    let Some(last) = v.last().copied() else { return v };
    let mut out: Vec<f64> = Vec::new();
    for x in v {
        if out.last().is_none_or(|l| x - l >= near) {
            out.push(x);
        }
    }
    if let Some(l) = out.last_mut() {
        if last - *l < near && last != *l {
            *l = last;
        }
    }
    out
}

/// The openings that a side of the building shows, and the ends of its walls: a wall behind another one does not count.
/// `level`: the side lies along x; `least`: it is the lower (left) one.
fn side(plan: &Plan, level: bool, least: bool) -> Vec<f64> {
    let (u, v) = if level { (0, 1) } else { (1, 0) };
    let along = |w: &&Wall| {
        let d = unit(sub(w.b, w.a));
        w.outer && d[v].abs() < 0.03
    };
    let walls: Vec<&Wall> = plan.walls.iter().filter(along).collect();
    let mut out = Vec::new();
    for o in plan.openings.iter().filter(|o| o.across[u].abs() < 0.03) {
        let mid = mul(add(o.a, o.b), 0.5);
        let mine = walls.iter().any(|w| (w.a[v] - mid[v]).abs() < w.thick.max(100.0) && mid[u] > w.a[u].min(w.b[u]) - 1.0 && mid[u] < w.a[u].max(w.b[u]) + 1.0);
        let hidden = walls.iter().any(|w| {
            let far = if least { mid[v] - w.a[v] } else { w.a[v] - mid[v] };
            far > w.thick.max(100.0) && mid[u] > w.a[u].min(w.b[u]) && mid[u] < w.a[u].max(w.b[u])
        });
        if mine && !hidden {
            out.extend([o.a[u], o.b[u]]);
        }
    }
    out
}

/// Marks: one to a size, doors first, from the narrow to the wide.
pub(crate) fn mark(plans: &mut [Plan], lang: &str) -> Vec<Value> {
    let mut count: BTreeMap<Kind, usize> = BTreeMap::new();
    for o in plans.iter().flat_map(|p| &p.openings) {
        *count.entry(kind_of(o)).or_insert(0) += 1;
    }
    // the marks that the model gives stay, each with the sizes that have it; the others get the numbers that are free
    let mut kinds: Vec<(Kind, usize)> = count.into_iter().collect();
    kinds.sort_by_key(|((kind, w, h, sill, given), _)| (*kind, given.is_none(), given.as_deref().map(crate::ifc_doc::ifc_takeoff::natural), *w, *h, *sill));
    let taken: Vec<String> = kinds.iter().filter_map(|k| k.0.4.clone()).collect();
    let mut number = [0; 3];
    let mut name = BTreeMap::new();
    let mut out = Vec::new();
    for (k, n) in &kinds {
        let i = k.0 as usize;
        let kind = ["door", "window", "opening"][i];
        let m = k.4.clone().unwrap_or_else(|| loop {
            number[i] += 1;
            let m = format!("{}{}", word(lang, kind), number[i]);
            if !taken.contains(&m) {
                break m;
            }
        });
        out.push(json!({"mark": m, "kind": kind, "width": k.1, "height": k.2, "sill": k.3, "count": n}));
        name.insert(k.clone(), m);
    }
    for o in plans.iter_mut().flat_map(|p| &mut p.openings) {
        o.mark = name[&kind_of(o)].clone();
    }
    out
}

/// What it is (door, window, opening), its width, height and sill to five millimetres, and the mark that the model gives it.
type Kind = (i32, i64, i64, i64, Option<String>);

fn kind_of(o: &Opening) -> Kind {
    let r = |x: f64| (x / 5.0).round() as i64 * 5;
    let kind = if !o.filled { 2 } else { i32::from(!o.door) };
    (kind, r(len(sub(o.b, o.a))), r(o.head - o.sill), if o.door { 0 } else { r(o.sill) }, o.given.clone())
}

fn door(s: &mut Sheet, o: &Opening, taken: &mut Taken) {
    let mut round = Vec::new();
    let mut drawn = Vec::new();
    let mut put = |s: &mut Sheet, a: P2, b: P2| {
        s.line(DOOR, a, b);
        drawn.push((a, b));
    };
    let Some(leaf) = &o.leaf else {
        return;
    };
    // the jambs in the direction of the door, on the side that it opens to
    let (mut p, mut q) = (o.a, o.b);
    if dot(sub(q, p), leaf.along) < 0.0 {
        std::mem::swap(&mut p, &mut q);
    }
    let across = if dot(o.across, leaf.to) < 0.0 { mul(o.across, -1.0) } else { o.across };
    let (p, q) = (add(p, mul(across, o.thick / 2.0)), add(q, mul(across, o.thick / 2.0)));
    let wide = len(sub(q, p));
    match leaf.moves {
        "sliding" => {
            // beside the wall, where it goes to
            let off = mul(across, 30.0);
            let back = mul(unit(sub(q, p)), wide);
            let half = mul(back, 0.5);
            let mut panel = |a: P2, b: P2| {
                let (a0, b0) = (add(a, off), add(b, off));
                let (a1, b1) = (add(a0, off), add(b0, off));
                for (x, y) in [(a0, b0), (b0, b1), (b1, a1), (a1, a0)] {
                    put(s, x, y);
                }
            };
            match leaf.side {
                "left" => panel(sub(p, back), p),
                "right" => panel(q, add(q, back)),
                _ => {
                    panel(sub(p, half), p);
                    panel(q, add(q, half));
                }
            }
        }
        "folding" => {
            let n = if leaf.side == "both" { 4 } else { 2 };
            let step = mul(sub(q, p), 1.0 / (2.0 * n as f64));
            let mut at = p;
            for i in 0..2 * n {
                let next = add(at, step);
                let (a, b) = if i % 2 == 0 { (at, add(next, mul(across, len(step)))) } else { (add(at, mul(across, len(step))), next) };
                put(s, a, b);
                at = next;
            }
        }
        "swing" | "pendulum" => {
            let leaves: Vec<(P2, P2)> = match leaf.side {
                "both" => {
                    let mid = mul(add(p, q), 0.5);
                    vec![(p, mid), (q, mid)]
                }
                "right" => vec![(q, p)],
                // nothing says where it hangs: the line of the leaf without the way of it
                "none" => Vec::new(),
                _ => vec![(p, q)],
            };
            for (hinge, shut) in leaves {
                let r = len(sub(shut, hinge));
                let mut ways = vec![across];
                if leaf.moves == "pendulum" {
                    ways.push(mul(across, -1.0));
                }
                for w in ways {
                    let open = add(hinge, mul(w, r));
                    put(s, hinge, open);
                    let angle = |d: P2| crate::exact::atan2(d[1], d[0]).to_degrees();
                    let (a, b) = (angle(sub(shut, hinge)), angle(w));
                    let sweep = (b - a).rem_euclid(360.0);
                    let (a0, a1) = if sweep <= 180.0 { (a, b) } else { (b, a) };
                    s.arc(DOOR, hinge, r, a0.rem_euclid(360.0), a1.rem_euclid(360.0));
                    round.push((shut, open));
                }
            }
        }
        _ => {}
    }
    taken.lines.extend(drawn);
    taken.lines.extend(round);
}

fn window(s: &mut Sheet, o: &Opening) {
    let h = mul(o.across, o.thick / 2.0);
    let sides = [(add(o.a, h), add(o.b, h)), (sub(o.a, h), sub(o.b, h))];
    if !o.cut {
        // it is over the cut: seen in the air
        for (a, b) in sides {
            s.dashed(GLASS, a, b);
        }
        return;
    }
    for (a, b) in sides {
        s.line(GLASS, a, b);
    }
    if o.filled && !o.door {
        let g = mul(o.across, (o.thick * 0.12).clamp(15.0, 40.0));
        s.line(GLASS, add(o.a, g), add(o.b, g));
        s.line(GLASS, sub(o.a, g), sub(o.b, g));
    }
}

fn layer_of(w: What) -> &'static str {
    match w {
        What::Wall | What::Other => WALL,
        What::Insulation | What::Facing => LAYER,
        What::Column => COLUMN,
        What::Glass | What::Fill => GLASS,
        What::Stair | What::Rail => STAIR,
        What::Slab => FLOOR,
        What::Thing => THING,
    }
}

/// One plan with everything around it. `title`: what stands over it, with its level and its scale; without one it is a view of
/// a sheet that says so in its title block, and the marks of the axes stand below and at the left alone.
pub(crate) fn draw(s: &mut Sheet, plan: &Plan, lang: &str, title: Option<&str>) -> Value {
    let k = s.k;
    let mut taken = Taken::default();
    // the frame of what is cut: the dimensions stand off it
    let mut b = NOTHING;
    for (_, shape) in &plan.cut {
        shape.iter().flatten().for_each(|p| grow(&mut b, *p));
    }
    for w in &plan.walls {
        let n = mul(unit([w.a[1] - w.b[1], w.b[0] - w.a[0]]), w.thick / 2.0);
        for p in [w.a, w.b] {
            grow(&mut b, add(p, n));
            grow(&mut b, sub(p, n));
        }
    }
    let mut all = b;
    for (_, shape, _) in &plan.seen {
        shape.iter().flatten().for_each(|p| grow(&mut all, *p));
    }
    // a door that opens to the outside swings through the first row otherwise
    for (o, l) in plan.openings.iter().filter_map(|o| o.leaf.as_ref().map(|l| (o, l))).filter(|(_, l)| l.moves == "swing" && l.side != "none") {
        let far = mul(l.to, len(sub(o.b, o.a)) + o.thick / 2.0);
        grow(&mut all, add(o.a, far));
        grow(&mut all, add(o.b, far));
    }

    if plan.cut.iter().any(|(w, _)| matches!(w, What::Insulation | What::Facing)) {
        s.layer(LAYER, 7, 25);
    }
    for (what, shape, of) in &plan.seen {
        s.of.clone_from(of);
        s.shape(layer_of(*what), shape);
        taken.shape(shape);
    }
    for (shape, of) in &plan.bodies {
        s.of.clone_from(of);
        s.filled(BODY, shape);
    }
    s.of = None;
    let in_opening = |shape: &Shape| {
        let mut f = NOTHING;
        shape.iter().flatten().for_each(|p| grow(&mut f, *p));
        let c = [(f[0] + f[2]) / 2.0, (f[1] + f[3]) / 2.0];
        plan.openings.iter().any(|o| {
            let d = unit(sub(o.b, o.a));
            let t = dot(sub(c, o.a), d);
            t > -100.0 && t < len(sub(o.b, o.a)) + 100.0 && dot(sub(c, o.a), o.across).abs() < o.thick / 2.0 + 150.0
        })
    };
    for (what, shape) in &plan.cut {
        // a door and a window are drawn by their signs, not by their profiles
        if *what == What::Fill && in_opening(shape) {
            continue;
        }
        s.shape(layer_of(*what), shape);
        taken.shape(shape);
    }
    for o in &plan.openings {
        s.of.clone_from(&o.guid);
        if o.door {
            door(s, o, &mut taken);
            if !o.filled || !o.cut {
                window(s, o);
            }
        } else {
            window(s, o);
        }
    }
    s.of = None;

    // ---- the axes
    let upright = |a: &Axis| a.points.len() == 2 && (a.points[0][0] - a.points[1][0]).abs() < 0.02 * (a.points[0][1] - a.points[1][1]).abs();
    let level = |a: &Axis| a.points.len() == 2 && (a.points[0][1] - a.points[1][1]).abs() < 0.02 * (a.points[0][0] - a.points[1][0]).abs();
    let (first, step, ring) = (12.0 * k, 8.0 * k, 4.0 * k);
    let mut place: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    let rows = [side(plan, true, true), side(plan, false, true), side(plan, true, false), side(plan, false, false)];
    // how many rows of dimensions a side has: below, at the left, above, at the right
    let has_axes = [plan.axes.iter().filter(|a| upright(a)).count() > 1, plan.axes.iter().filter(|a| level(a)).count() > 1];
    let inner = |v: usize| -> Vec<f64> {
        // those that the building stands on: the outer ones and the long ones
        let u = 1 - v;
        let long = ((b[v + 2] - b[v]) / 3.0).max(1000.0);
        let of = plan.walls.iter().filter(|w| (w.a[u] - w.b[u]).abs() < 0.03 * len(sub(w.a, w.b)) && (len(sub(w.a, w.b)) > long || (w.outer && len(sub(w.a, w.b)) > 1000.0)));
        of.map(|w| (w.a[u] + w.b[u]) / 2.0).collect()
    };
    let second = [inner(1), inner(0)];
    let depth = |i: usize| -> f64 {
        let main = i < 2;
        let n = usize::from(!rows[i].is_empty()) + usize::from(main && (has_axes[i] || second[i].len() > 2)) + usize::from(main);
        if n == 0 { 0.0 } else { first + step * (n - 1) as f64 }
    };
    for a in &plan.axes {
        if a.points.len() < 2 {
            continue;
        }
        let (tag, cap) = (a.tag.as_str(), 3.5 * k);
        if upright(a) || level(a) {
            let up = upright(a);
            let u = usize::from(!up);
            let at = (a.points[0][u] + a.points[1][u]) / 2.0;
            place[u].push(at);
            // the far ends have no marks on a sheet with a frame: the line only looks out there
            let over = |d: f64| if title.is_some() { d + 8.0 * k } else { 4.0 * k };
            let (lo, hi) = if up { (all[1] - depth(0).max(first) - 5.0 * k, all[3] + over(depth(2))) } else { (all[0] - depth(1).max(first) - 5.0 * k, all[2] + over(depth(3))) };
            let p = |t: f64| if up { [at, t] } else { [t, at] };
            axis_line(s, p(lo), p(hi));
            taken.lines.push((p(lo), p(hi)));
            for (end, way) in [(lo, -1.0), (hi, 1.0)].into_iter().take(if title.is_some() { 2 } else { 1 }) {
                let c = p(end + way * ring);
                s.circle(AXES, c, ring);
                s.text(AXES, c, cap, tag, true);
            }
        } else {
            for w in a.points.windows(2) {
                axis_line(s, w[0], w[1]);
                taken.lines.push((w[0], w[1]));
            }
            let (p, q) = (a.points[0], a.points[1]);
            let c = add(p, mul(unit(sub(p, q)), ring));
            s.circle(AXES, c, ring);
            s.text(AXES, c, cap, tag, true);
        }
    }

    // ---- three rows of dimensions
    for i in 0..4 {
        let (is_level, low) = (i % 2 == 0, i < 2);
        let u = usize::from(!is_level);
        let ends = [b[u], b[u + 2]];
        let v = 1 - u;
        let mut from = if low { b[v] } else { b[v + 2] };
        let edge = if low { all[v] } else { all[v + 2] };
        let way = if low { -1.0 } else { 1.0 };
        let mut line = edge + way * first;
        let mut chain = |s: &mut Sheet, values: Vec<f64>, near: f64, taken: &mut Taken| {
            let steps = ladder(values, near);
            if steps.len() < 2 {
                return;
            }
            let (mut lifted, mut any) = (false, false);
            for w in steps.windows(2) {
                let wide = crate::font::text_width(&format!("{:.0}", w[1] - w[0]), 2.5 * k);
                let need = wide + 0.6 * k;
                // of two narrow neighbours only every other one goes up
                lifted = w[1] - w[0] < need && !lifted;
                // an axis does not run through the number: it stands beside the line where there is room
                let mid = (w[0] + w[1]) / 2.0;
                let clear = wide / 2.0 + 0.6 * k;
                let near = place[u].iter().copied().find(|a| (a - mid).abs() < clear);
                let aside = near.map_or(0.0, |a| if a <= mid { a + clear - mid } else { a - clear - mid });
                let fits = mid + aside - clear > w[0] && mid + aside + clear < w[1] && place[u].iter().all(|a| (a - mid - aside).abs() > clear - 1e-6);
                s.dim(is_level, w[0], w[1], from, line, usize::from(lifted), if lifted || !fits { 0.0 } else { aside });
                any |= lifted;
            }
            let up = if any { 8.5 * k } else { 5.0 * k };
            let band = if is_level { [ends[0], line - 2.0 * k, ends[1], line + up] } else { [line - up, ends[0], line + 2.0 * k, ends[1]] };
            // the lines of the next row begin at this one and do not run through its numbers
            from = line;
            taken.words.push(band);
            line += way * step;
        };
        if !rows[i].is_empty() {
            let mut v = rows[i].clone();
            v.extend(ends);
            chain(s, v, 20.0, &mut taken);
        }
        if low {
            if has_axes[i] {
                chain(s, place[u].clone(), 20.0, &mut taken);
            } else if second[i].len() > 2 {
                chain(s, second[i].clone(), 300.0, &mut taken);
            }
            chain(s, ends.to_vec(), 20.0, &mut taken);
        }
    }

    // ---- marks; of windows one over the other they stand in one row
    let mut said: Vec<(&Opening, String, Vec<String>)> = Vec::new();
    for o in &plan.openings {
        match said.iter_mut().find(|(p, ..)| len(sub(p.a, o.a)).max(len(sub(p.b, o.b))) < 100.0) {
            Some((_, m, also)) => {
                also.extend(o.guid.iter().map(|g| format!("also:{g}")));
                if !m.split(", ").any(|x| x == o.mark) {
                    m.push_str(", ");
                    m.push_str(&o.mark);
                }
            }
            None => said.push((o, o.mark.clone(), Vec::new())),
        }
    }
    for (o, mark, also) in &said {
        let cap = 2.5 * k;
        let (w, h) = (crate::font::text_width(mark, cap), cap);
        let mid = mul(add(o.a, o.b), 0.5);
        let d = unit(sub(o.b, o.a));
        // a door has its mark on the side it does not open to, a window outside: both sides are tried near and far
        let away = o.leaf.as_ref().map_or(1.0, |l| if dot(l.to, o.across) > 0.0 { -1.0 } else { 1.0 });
        let reach = o.across[0].abs() * w / 2.0 + o.across[1].abs() * h / 2.0;
        let mut places = Vec::new();
        for far in [1.5, 4.0, 7.0] {
            for way in [away, -away] {
                for t in [0.0, 0.3, -0.3] {
                    places.push(add(add(mid, mul(o.across, way * (o.thick / 2.0 + reach + far * k))), mul(d, t * len(sub(o.b, o.a)))));
                }
            }
        }
        s.of.clone_from(&o.guid);
        s.said.clone_from(also);
        // where everything near is taken, a line leads to a place that is free
        let crowded = taken.look(places.iter().copied(), w, h, 0.5 * k).is_some_and(|x| x.0 >= OVER_WORDS);
        match crowded.then(|| taken.led(mid, w, h, k)).flatten() {
            Some((path, c)) => {
                led(s, &path);
                s.text(MARKS, c, cap, mark, true);
            }
            None => {
                if let Some(c) = taken.best(places.into_iter(), w, h, 0.5 * k) {
                    s.text(MARKS, c, cap, mark, true);
                }
            }
        }
    }
    s.of = None;
    s.said.clear();

    // ---- rooms
    let mut told = Vec::new();
    for (nth, r) in plan.rooms.iter().enumerate() {
        // a room that the walls make has no GlobalId, and no name either
        s.said = if r.guid.is_none() { vec![format!("also:{}", own_name(nth))] } else { Vec::new() };
        let name = [r.number.trim(), r.name.trim()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" ");
        let said = format!("{} {}", decimal(r.area, 2, lang), word(lang, "m2"));
        // a small room: smaller letters, then its number alone (the table has the name), as long as it goes in
        let short = if r.number.trim().is_empty() { name.as_str() } else { r.number.trim() };
        let ways = [(name.as_str(), 3.0), (name.as_str(), 2.5), (name.as_str(), 2.0), (short, 2.5), (short, 1.8)];
        let mut chosen: Option<(f64, Vec<(String, f64)>, Vec<P2>, f64, f64, f64)> = None;
        for (title, cap) in ways {
            let (big, small) = (cap * k, (cap * 0.85).max(1.8) * k);
            let lines: Vec<(String, f64)> = in_rows(title, big, r).into_iter().map(|l| (l, big)).chain([(said.clone(), small)]).collect();
            let w = lines.iter().map(|(t, c)| crate::font::text_width(t, *c)).fold(0.0, f64::max);
            let h: f64 = lines.iter().map(|(_, c)| c * 1.6).sum();
            let (places, fits) = spots(&r.shape, w, h);
            let Some((cost, _)) = taken.look(places.iter().copied(), w, h, 0.5 * k) else { continue };
            let bad = cost + if fits { 0.0 } else { 500.0 };
            if chosen.as_ref().is_none_or(|(least, ..)| bad < *least) {
                chosen = Some((bad, lines, places, w, h, small));
            }
            if bad < 1.0 {
                break;
            }
        }
        let Some((bad, lines, places, w, h, small)) = chosen else { continue };
        let c = match (bad >= OVER_WORDS).then(|| places.first().and_then(|at| taken.led(*at, w, h, k))).flatten() {
            Some((path, c)) => {
                s.of.clone_from(&r.guid);
                led(s, &path);
                c
            }
            None => {
                let Some(c) = taken.best(places.into_iter(), w, h, 0.5 * k) else { continue };
                c
            }
        };
        let mut y = c[1] + h / 2.0;
        s.of.clone_from(&r.guid);
        for (t, cap) in &lines {
            y -= cap * 1.6;
            let wide = crate::font::text_width(t, *cap);
            s.text(ROOMS, [c[0] - wide / 2.0, y + cap * 0.3], *cap, t, false);
        }
        let wide = crate::font::text_width(&said, small);
        s.line(ROOMS, [c[0] - wide / 2.0, y], [c[0] + wide / 2.0, y]);
        s.of = None;
        told.push(json!({"name": r.name, "number": r.number, "area": (r.area * 100.0).round() / 100.0}));
    }
    s.said.clear();
    let Some(title) = title else {
        return json!({"rooms": told});
    };

    // ---- the title and the north
    let level_text = level_text(plan.level, lang);
    let head: Vec<&str> = [title, word(lang, "plan"), plan.name.as_str()].into_iter().filter(|x| !x.trim().is_empty()).collect();
    let top = all[3] + depth(2) + if plan.axes.is_empty() { 12.0 * k } else { 22.0 * k };
    let head = head.join(" · ");
    s.text(TITLE, [all[0], top + 7.0 * k], 5.0 * k, &head, false);
    s.text(TITLE, [all[0], top], 3.5 * k, &format!("{} {level_text} · 1:{}", word(lang, "level"), if k.fract() == 0.0 { format!("{k:.0}") } else { format!("{k}") }), false);
    if plan.north != [0.0, 0.0] {
        // over the right end of the plan, or after a title that is longer
        let c = [(all[2] - 6.0 * k).max(all[0] + crate::font::text_width(&head, 5.0 * k) + 16.0 * k), top + 6.0 * k];
        north(s, plan, lang, c, k);
    }
    // where the tables may begin
    json!({"right": all[2] + depth(3) + if plan.axes.is_empty() { 12.0 * k } else { 26.0 * k }, "top": all[3], "rooms": told})
}

/// What a room without a GlobalId is known by on its sheet.
fn own_name(nth: usize) -> String {
    format!("room {}", nth + 1)
}

/// The rooms and the openings that a plan has to show, by their GlobalIds.
pub(crate) fn shown(plan: &Plan) -> Value {
    let rooms: Vec<String> = plan.rooms.iter().enumerate().map(|(i, r)| r.guid.clone().unwrap_or_else(|| own_name(i))).collect();
    json!({"rooms": rooms, "openings": plan.openings.iter().filter_map(|o| o.guid.clone()).collect::<Vec<_>>()})
}

/// The arrow to the north round `c`; `k` of the caller's lengths are a millimetre of the paper.
pub(crate) fn north(s: &mut Sheet, plan: &Plan, lang: &str, c: P2, k: f64) {
    let d = unit(plan.north);
    let n = [-d[1], d[0]];
    let tip = add(c, mul(d, 6.0 * k));
    s.line(TITLE, sub(c, mul(d, 6.0 * k)), tip);
    for w in [1.0, -1.0] {
        s.line(TITLE, tip, add(add(c, mul(d, 2.0 * k)), mul(n, 1.8 * k * w)));
    }
    s.text(TITLE, add(tip, mul(d, 3.5 * k)), 3.5 * k, word(lang, "n"), true);
}

/// The line from words that have a place of their own to what they are about.
fn led(s: &mut Sheet, path: &[P2; 3]) {
    s.line(MARKS, path[0], path[1]);
    s.line(MARKS, path[1], path[2]);
}

pub(crate) fn axis_line(s: &mut Sheet, a: P2, b: P2) {
    // its layer has the dashes
    s.line(AXES, a, b);
}

/// A name in rows that go into the room.
fn in_rows(name: &str, cap: f64, r: &Room) -> Vec<String> {
    let mut b = NOTHING;
    r.shape.iter().flatten().for_each(|p| grow(&mut b, *p));
    wrapped(name, cap, ((b[2] - b[0]) * 0.8).max(cap * 6.0))
}

/// Places for a word of this size in a room, the roomiest first; whether it goes into the room at all.
fn spots(shape: &Shape, w: f64, h: f64) -> (Vec<P2>, bool) {
    let mut b = NOTHING;
    shape.iter().flatten().for_each(|p| grow(&mut b, *p));
    let mut out: Vec<(f64, P2)> = Vec::new();
    let mid = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
    const N: usize = 14;
    for i in 0..=N {
        for j in 0..=N {
            // the middle belongs to the net as well
            let c = [b[0] + (b[2] - b[0]) * i as f64 / N as f64, b[1] + (b[3] - b[1]) * j as f64 / N as f64];
            let of = [[0.0, 0.0], [-w / 2.0, -h / 2.0], [w / 2.0, -h / 2.0], [w / 2.0, h / 2.0], [-w / 2.0, h / 2.0], [w / 2.0, 0.0], [-w / 2.0, 0.0]];
            let out_of = of.iter().filter(|d| !inside(add(c, **d), shape)).count();
            if out_of == of.len() || !inside(c, shape) {
                continue;
            }
            out.push((out_of as f64 * 1.0e6 + len(sub(c, mid)), c));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    let fits = out.first().is_some_and(|x| x.0 < 1.0e6);
    (out.into_iter().map(|x| x.1).collect(), fits)
}

/// The table of the rooms and that of the openings of a plan.
pub(crate) fn tables(plan: &Plan, marks: &[Value], lang: &str) -> Vec<Table<'static>> {
    let mut out = Vec::new();
    // the widths follow the words
    let mut put = |title: &str, rows: Vec<Vec<String>>, left: usize| {
        let wide = |c: usize| rows.iter().map(|r| crate::font::text_width(&r[c], 2.5)).fold(8.0, f64::max) + 3.0;
        let columns: Vec<(String, f64)> = rows[0].iter().enumerate().map(|(c, t)| (t.clone(), wide(c))).collect();
        let cells = rows[1..].iter().map(|r| r.iter().enumerate().map(|(c, t)| if c == left { Cell::Left(t.clone()) } else { Cell::Middle(t.clone()) }).collect()).collect();
        out.push(Table::plain(title, &columns, 7.0, 7.0, cells));
    };
    let rooms: Vec<&Room> = plan.rooms.iter().filter(|r| !r.name.trim().is_empty() || !r.number.trim().is_empty()).collect();
    if !rooms.is_empty() {
        let mut rows = vec![["no", "name", "area"].map(|w| word(lang, w).to_string()).to_vec()];
        rows.extend(rooms.iter().enumerate().map(|(i, r)| {
            let no = if r.number.trim().is_empty() { (i + 1).to_string() } else { r.number.trim().to_string() };
            vec![no, r.name.trim().to_string(), decimal(r.area, 2, lang)]
        }));
        rows.push(vec![String::new(), word(lang, "sum").into(), decimal(rooms.iter().map(|r| (r.area * 100.0 + 1e-6).round() / 100.0).sum(), 2, lang)]);
        put(word(lang, "rooms"), rows, 1);
    }
    // one mark may have two sizes in the model
    let mut here: BTreeMap<(&str, i64, i64, i64), usize> = BTreeMap::new();
    for o in &plan.openings {
        let (_, w, h, sill, _) = kind_of(o);
        *here.entry((o.mark.as_str(), w, h, sill)).or_insert(0) += 1;
    }
    let mut rows = vec![["mark", "size", "sill", "qty"].map(|w| word(lang, w).to_string()).to_vec()];
    for m in marks {
        let name = m["mark"].as_str().unwrap_or("");
        let n = |key: &str| m[key].as_i64().unwrap_or(0);
        if let Some(n) = here.get(&(name, n("width"), n("height"), n("sill"))) {
            rows.push(vec![name.into(), format!("{} × {}", m["width"], m["height"]), if m["kind"] == "window" { m["sill"].to_string() } else { "—".into() }, n.to_string()]);
        }
    }
    if rows.len() > 1 {
        put(word(lang, "openings"), rows, usize::MAX);
    }
    out
}

/// What the plan of a level is called.
pub(crate) fn called(level: f64, lang: &str) -> String {
    format!("{} {}", word(lang, "at"), level_text(level, lang))
}

pub(crate) fn level_text(level: f64, lang: &str) -> String {
    format!("{}{}", if level > 0.0005 { "+" } else { "" }, decimal(level, 3, lang))
}

/// The drawing of the plans, one above the other: its text and what is on it. `scale`: 100 for 1:100.
pub(crate) fn dxf(plans: &mut [Plan], scale: f64, lang: &str, title: &str) -> Result<(String, Value), String> {
    let marks = mark(plans, lang);
    let mut s = Sheet::blank(scale)?;
    let mut storeys = Vec::new();
    let mut top: Option<f64> = None;
    for plan in plans.iter() {
        // a plan stands over the one before; it is moved as a whole, so it is drawn once to learn how low it reaches
        let low = foot(plan);
        s.shift = [-low[0], top.map_or(0.0, |t| t + 55.0 * scale) - low[1]];
        s.frame = NOTHING;
        let mut got = draw(&mut s, plan, lang, Some(title));
        let (x, y) = (got["right"].as_f64().unwrap_or(0.0), got["top"].as_f64().unwrap_or(0.0));
        let mut at = add(s.shift, [x, y]);
        // as many rows as the plan is high
        let most = (((y - low[1]) / (7.0 * scale)) as usize).max(8);
        for t in tables(plan, &marks, lang) {
            let mut low = at[1];
            for part in 0..t.rows.len().div_ceil(most) {
                let rows = part * most..((part + 1) * most).min(t.rows.len());
                let left = [at[0] + (t.wide() + 5.0) * scale * part as f64, at[1]];
                let end = s.on_paper(left, |s| t.draw(s, [0.0, 0.0], rows, if part == 0 { &t.title } else { "" }));
                low = low.min(at[1] + end[1] * scale);
            }
            at = [at[0], low - 14.0 * scale];
        }
        top = Some(s.frame[3]);
        got["name"] = json!(plan.name);
        got["level"] = json!((plan.level * 1000.0).round() / 1000.0);
        got["turned"] = json!((plan.turn * 100.0).round() / 100.0);
        got["openings"] = json!(plan.openings.len());
        got["axes"] = json!(plan.axes.len());
        got["paper_mm"] = json!([((s.frame[2] - s.frame[0]) / scale).ceil(), ((s.frame[3] - s.frame[1]) / scale).ceil()]);
        if let Some(o) = got.as_object_mut() {
            o.remove("right");
            o.remove("top");
        }
        storeys.push(got);
    }
    Ok((s.write()?, json!({"storeys": storeys, "marks": marks})))
}

/// The lower left corner of what a plan shows of the building, without what stands round it.
pub(crate) fn foot(plan: &Plan) -> P2 {
    let mut b = NOTHING;
    plan.cut.iter().map(|x| &x.1).chain(plan.seen.iter().map(|x| &x.1)).flatten().flatten().for_each(|p| grow(&mut b, *p));
    plan.walls.iter().for_each(|w| {
        grow(&mut b, w.a);
        grow(&mut b, w.b);
    });
    [b[0], b[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_of_the_last_digit_goes_up() {
        // the nearest numbers of the machine are 7.93499... and 12.07499...
        assert_eq!((decimal(7.935, 2, "ru"), decimal(12.075, 2, "en")), ("7,94".into(), "12.08".into()));
        assert_eq!((decimal(7.9349, 2, "ru"), decimal(-0.0005, 3, "en"), decimal(-0.0001, 3, "ru")), ("7,93".into(), "-0.001".into(), "0,000".into()));
        assert_eq!(decimal(3.1, 3, "ru"), "3,100");
    }
}
