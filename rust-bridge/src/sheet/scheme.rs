// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The schemes of a building of reinforced concrete: where each element stands, with its mark, the axes, the dimensions and
//! the heights, and the specification that says on which sheet it is drawn (ГОСТ 21.501-2018, 6.3). One for what is in the
//! ground, and for every storey one of what stands and one of what lies on it.

use super::concrete::word;
use super::form::tongue;
use super::pen::{Sheet, AXES, FLOOR, MARKS, WALL};
use super::place::{grow, len, sub, Box4, Shape, Taken, NOTHING, P2};
use super::steel::{lifts, numbers, Piece};
use super::table::{Cell, Table};
use crate::plan_sheet::{ladder, level_text, Axis};

/// An element on a scheme, or a line of beams.
pub(crate) struct Item {
    /// Which of the pieces it is.
    pub piece: usize,
    /// The GlobalIds of its bodies.
    pub guids: Vec<String>,
    pub kind: &'static str,
    pub shapes: Vec<Shape>,
    /// It is under something else: its lines are dashed.
    pub under: bool,
    /// Its lowest and its highest place, metres.
    pub low: f64,
    pub high: f64,
}

pub(crate) struct Scheme {
    /// `piles`, `base`, `posts` or `floor`.
    pub what: &'static str,
    /// Which storey it belongs to, counted from below; what is in the ground has none.
    pub storey: Option<usize>,
    /// What the title says of its height, metres.
    pub level: Option<f64>,
    pub items: Vec<Item>,
    /// The columns and walls under a floor, what stands on piles.
    pub below: Vec<Shape>,
    pub axes: Vec<Axis>,
    /// The details that are drawn of places on it: the number, and where.
    pub nodes: Vec<(usize, P2)>,
}

/// The words of the titles: whose layout it is, in the case that the language asks for.
const OF: &[(&str, [&str; 5])] = &[
    ("pile", ["piles", "свай", "桩", "pilotes", "เสาเข็ม"]),
    ("footing", ["footings", "фундаментов", "基础", "zapatas", "ฐานราก"]),
    ("raft", ["the foundation slab", "фундаментной плиты", "筏板", "losa de cimentación", "แผ่นฐานราก"]),
    ("grade", ["grade beams", "фундаментных балок", "基础梁", "contratrabes", "คานคอดิน"]),
    ("column", ["columns", "колонн", "柱", "columnas", "เสา"]),
    ("wall", ["walls", "стен", "墙", "muros", "ผนัง"]),
    ("beam", ["beams", "балок", "梁", "trabes", "คาน"]),
    ("member", ["beams", "балок", "梁", "trabes", "คาน"]),
    ("slab", ["slabs", "плит", "板", "losas", "แผ่นพื้น"]),
    ("roof", ["roof slabs", "плит покрытия", "屋面板", "losas de azotea", "แผ่นหลังคา"]),
    ("stair", ["stairs", "лестниц", "楼梯", "escaleras", "บันได"]),
];

const HEADS: [&str; 5] = ["Layout of {k} at {z}", "Схема расположения {k} на отм. {z}", "{k}平面布置图 {z}", "Planta de {k}, nivel {z}", "ผังตำแหน่ง{k} ระดับ {z}"];
const FLAT: [&str; 5] = ["Layout of {k}", "Схема расположения {k}", "{k}平面布置图", "Planta de {k}", "ผังตำแหน่ง{k}"];
const AND: [(&str, &str); 5] = [(", ", " and "), (", ", " и "), ("、", "、"), (", ", " y "), (", ", " และ")];

/// The name of a scheme by what stands on it.
pub(crate) fn called(s: &Scheme, lang: &str) -> String {
    named(s, lang, &HEADS, &FLAT)
}

/// The same with other words: with the height and without it.
pub(crate) fn named(s: &Scheme, lang: &str, heads: &[&str; 5], flat: &[&str; 5]) -> String {
    let i = crate::sheet::form::TONGUES.iter().position(|l| *l == tongue(lang)).unwrap_or(0);
    let mut kinds: Vec<&str> = Vec::new();
    for (key, words) in OF {
        if s.items.iter().any(|x| x.kind == *key) && !kinds.contains(&words[i]) {
            kinds.push(words[i]);
        }
    }
    let list = match kinds.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{}{}{last}", rest.join(AND[i].0), AND[i].1),
        _ => kinds.concat(),
    };
    match s.level {
        Some(z) => heads[i].replace("{k}", &list).replace("{z}", &level_text(z, lang)),
        None => flat[i].replace("{k}", &list),
    }
}

/// The sizes of an element as its name in a specification has them.
pub(crate) fn sized(p: &Piece) -> String {
    let n = |x: &f64| format!("{x:.0}");
    match (&p.size[..], p.kind) {
        ([a, b, l], "beam" | "member" | "grade") => format!("{}×{}, L={}", n(a), n(b), n(l)),
        ([a, b, h], _) => format!("{}×{}, H={}", n(a), n(b), n(h)),
        ([t], _) => format!("t={}", n(t)),
        _ => String::new(),
    }
}

/// The specification of a scheme. `on`: the number of the sheet that an element is drawn on.
pub(crate) fn spec(s: &Scheme, pieces: &[Piece], on: &dyn Fn(usize) -> Option<usize>, lang: &str) -> Table<'static> {
    let mut of: Vec<(usize, usize)> = Vec::new();
    for x in &s.items {
        match of.iter_mut().find(|o| o.0 == x.piece) {
            Some(o) => o.1 += 1,
            None => of.push((x.piece, 1)),
        }
    }
    of.sort_unstable();
    let rows = of.into_iter().map(|(i, n)| {
        let p = &pieces[i];
        let at = on(i).map(|n| word(lang, "sheet_no").replace("{n}", &n.to_string())).unwrap_or_default();
        let note = if p.bare { word(lang, "no_bars") } else { "" };
        vec![Cell::Middle(p.mark.clone()), Cell::Left(at), Cell::Left(format!("{} {}", word(lang, &format!("one_{}", p.kind)), sized(p)).trim_end().into()), Cell::Middle(n.to_string()), Cell::Left(note.into())]
    });
    let head = [("mark", 14.0), ("standard", 26.0), ("name", 84.0), ("count", 10.0), ("note", 36.0)].map(|(k, w)| (word(lang, k).to_string(), w));
    Table::plain(word(lang, "layout_spec"), &head, 12.0, 6.0, rows.collect())
}

/// What the numbers under the marks are.
pub(crate) fn notes(s: &Scheme, lang: &str) -> Vec<String> {
    let has = |kinds: &[&str]| s.items.iter().any(|x| kinds.contains(&x.kind));
    let mut out = Vec::new();
    if has(LOW) {
        out.push(word(lang, "low_says"));
    }
    if has(HIGH) {
        out.push(word(lang, "high_says"));
    }
    out.into_iter().map(str::to_string).collect()
}

/// Kinds whose lower face is told, and those whose upper face is.
const LOW: &[&str] = &["pile", "footing", "raft", "grade"];
const HIGH: &[&str] = &["slab", "roof"];

pub(crate) fn bounds(x: &[Shape]) -> Box4 {
    let mut b = NOTHING;
    x.iter().flatten().flatten().for_each(|p| grow(&mut b, *p));
    b
}

pub(crate) fn upright(a: &Axis) -> bool {
    a.points.len() == 2 && (a.points[0][0] - a.points[1][0]).abs() < 0.02 * (a.points[0][1] - a.points[1][1]).abs()
}

pub(crate) fn level(a: &Axis) -> bool {
    a.points.len() == 2 && (a.points[0][1] - a.points[1][1]).abs() < 0.02 * (a.points[0][0] - a.points[1][0]).abs()
}

/// Draws the scheme with its origin at the origin of the sheet; tells how crowded it is. `on`: the sheet that a detail is on.
pub(crate) fn draw(s: &mut Sheet, v: &Scheme, pieces: &[Piece], lang: &str, on: &dyn Fn(usize) -> Option<usize>) -> usize {
    plan(s, v, pieces, lang, None, Some(on))
}

/// The scheme, or the plan of a formwork drawing: with the places where it is cut (`true`: along x), the sizes of what is
/// cast under the marks, and the openings crossed out with their sizes.
pub(crate) fn plan(s: &mut Sheet, v: &Scheme, pieces: &[Piece], lang: &str, more: Option<&super::forms::Extra>, on: Option<&dyn Fn(usize) -> Option<usize>>) -> usize {
    let k = s.k;
    let cuts = more.map(|m| m.cuts);
    let joints = more.map_or(&[][..], |m| m.joints);
    let mut taken = Taken::default();
    let mut b = NOTHING;
    for x in &v.items {
        x.shapes.iter().flatten().flatten().for_each(|p| grow(&mut b, *p));
    }
    for x in &v.below {
        s.shape(FLOOR, x);
        taken.shape(x);
    }
    // what is under something else first
    for x in v.items.iter().filter(|x| x.under).chain(v.items.iter().filter(|x| !x.under)) {
        s.of = x.guids.first().cloned();
        s.said = x.guids.iter().skip(1).map(|g| format!("also:{g}")).collect();
        for shape in &x.shapes {
            if x.under && ["column", "wall"].contains(&x.kind) {
                s.shape(FLOOR, shape);
            } else if x.under {
                for l in shape {
                    (0..l.len()).for_each(|i| s.dashed(FLOOR, l[i], l[(i + 1) % l.len()]));
                }
            } else {
                s.shape(WALL, shape);
            }
            taken.shape(shape);
        }
        s.said.clear();
        // an opening is a cross of thin lines
        for l in x.shapes.iter().filter(|_| cuts.is_some()).flat_map(|q| &q[1..]) {
            for (p, q) in crossed(l) {
                s.line(FLOOR, p, q);
                taken.lines.push((p, q));
            }
        }
    }
    s.of = None;
    // ---- where it is cut: the strokes stand between the plan and its dimensions
    for (n, (at, along)) in cuts.unwrap_or_default().iter().enumerate() {
        // along x one looks up the sheet, else to its left
        super::steel::cut(s, &mut taken, &b, *at, !along, &(n + 1).to_string(), if *along { 1.0 } else { -1.0 });
    }

    // ---- the axes, and the dimensions below and at the left: the elements, the axes, the whole
    let (first, step, ring) = (10.0 * k, 8.0 * k, 4.0 * k);
    let main = v.axes.iter().any(|a| upright(a) || level(a));
    for is_level in [true, false] {
        let (u, w) = if is_level { (0, 1) } else { (1, 0) };
        let mine: Vec<(&Axis, f64)> = v.axes.iter().filter(|a| if is_level { upright(a) } else { level(a) }).map(|a| (a, (a.points[0][u] + a.points[1][u]) / 2.0)).collect();
        let at: Vec<f64> = mine.iter().map(|a| a.1).collect();
        // the edges of what stands against the axes, of piles the middles; where the numbers have no room, fewer places
        let any = |kinds: &[&str]| v.items.iter().any(|x| kinds.contains(&x.kind));
        const FIRST: [&[&str]; 6] = [&["pile"], &["footing"], &["column", "wall"], &["raft"], &["slab", "roof"], &["grade"]];
        // one footing beside a slab says little
        let few = v.items.iter().filter(|x| x.kind == "footing").count() < 3 && any(&["raft"]);
        let kinds: &[&str] = if few { &["footing", "raft"] } else { FIRST.into_iter().find(|k| any(k)).unwrap_or(&[]) };
        let each = |x: &[Shape]| x.iter().map(|q| bounds(std::slice::from_ref(q))).collect::<Vec<Box4>>();
        // the openings of a slab as well as its edges
        let holes: Vec<Box4> = v.items.iter().filter(|x| ["slab", "roof", "raft"].contains(&x.kind) && kinds.contains(&x.kind)).flat_map(|x| x.shapes.iter().flat_map(|q| q[1..].iter().map(|l| bounds(&[vec![l.clone()]])))).collect();
        let mut boxes: Vec<Box4> = v.items.iter().filter(|x| kinds.contains(&x.kind)).flat_map(|x| each(&x.shapes)).collect();
        // a floor without axes is known by what stands under it
        if v.what == "floor" && !main {
            boxes = each(&v.below);
        }
        let edges = boxes.iter().chain(&holes).flat_map(|b| [b[u], b[u + 2]]).filter(|_| v.what != "piles").chain(at.iter().copied()).collect::<Vec<f64>>();
        // of what is long the middle tells something across it only
        let plates = ["slab", "roof", "raft"];
        let across = |b: &&Box4| (!kinds.iter().any(|k| plates.contains(k)) || v.what == "floor" && !main) && b[u + 2] - b[u] < 1.5 * (b[w + 2] - b[w]).max(400.0);
        let middles: Vec<f64> = boxes.iter().filter(across).map(|b| (b[u] + b[u + 2]) / 2.0).collect();
        let pairs = |r: &[f64]| r.windows(2).map(|p| (p[0], p[1], None)).collect::<Vec<(f64, f64, Option<String>)>>();
        let choice = [ladder(edges, 1.5), ladder(middles.iter().chain(&at).copied().collect(), 1.5), ladder(middles.clone(), 100.0)];
        let first_row = choice.into_iter().filter(|r| r.len() > at.len().max(2)).find(|r| lifts(&pairs(r), k).is_some());
        let mut rows: Vec<Vec<f64>> = first_row.into_iter().collect();
        let axes = if at.len() > 1 { ladder(at.clone(), 1.5) } else if main { Vec::new() } else { ladder(middles, 300.0) };
        let same = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 5.0);
        if axes.len() > 1 && !rows.iter().any(|r| same(r, &axes)) {
            rows.push(axes.clone());
        }
        if cuts.is_some() {
            // the forms are set by the edges of all that is cast
            let of = |kinds: &[&str]| v.items.iter().filter(|x| kinds.contains(&x.kind)).flat_map(|x| x.shapes.iter().map(|q| bounds(std::slice::from_ref(q)))).filter(|b| b[u + 2] - b[u] < 1.5 * (b[w + 2] - b[w]).max(400.0) || kinds == plates).flat_map(|b| [b[u], b[u + 2]]).collect::<Vec<f64>>();
            let (slabs, beams, posts) = (of(&plates), of(&["beam", "member", "grade", "footing"]), of(&["column", "wall"]));
            let all = |x: &[&[f64]]| ladder(x.iter().flat_map(|x| x.iter().copied()).chain(at.iter().copied()).chain(joints.iter().filter_map(|j| ((j.ends[0][u] - j.ends[1][u]).abs() < 5.0).then_some(j.ends[0][u]))).chain([b[u], b[u + 2]]).collect(), 1.5);
            let holes: Vec<f64> = holes_of(v).iter().flat_map(|b| [b[u], b[u + 2]]).collect();
            let mut choice = vec![all(&[&slabs, &holes, &beams, &posts]), all(&[&slabs, &holes, &beams]), all(&[&slabs, &holes, &posts]), all(&[&slabs, &holes]), all(&[&holes])];
            // foundations have the row of the scheme where that of all their edges has no room
            choice.truncate(if v.what == "base" { 1 } else { choice.len() });
            if let Some(r) = choice.into_iter().filter(|r| r.len() > 2).find(|r| lifts(&pairs(r), k).is_some_and(|l| l < 3)) {
                rows = vec![r];
                if axes.len() > 1 && !same(&rows[0], &axes) {
                    rows.push(axes);
                }
            }
        }
        let whole = vec![b[u], b[u + 2]];
        if !rows.iter().any(|r| same(r, &whole)) {
            rows.push(whole);
        }
        let mut from = b[w];
        let mut line = b[w] - if cuts.is_some_and(|c| c.iter().any(|c| c.1 != is_level)) { 18.0 * k } else { first };
        for r in &rows {
            let all = pairs(r);
            // numbers that stand higher need their room: over a level row, at the left of an upright one
            let lifts = lifts(&all, k).unwrap_or(1) as f64;
            if is_level {
                line -= 3.2 * k * lifts;
            }
            numbers(s, is_level, &all, from, line);
            if !is_level && cuts.is_some() {
                s.takes([line - (4.0 + 3.2 * (lifts - 1.0).max(0.0)) * k, r[0]]);
            }
            let up = (5.0 + 3.2 * lifts) * k;
            taken.words.push(if is_level { [r[0] - 3.0 * k, line - 1.5 * k, r[r.len() - 1] + 3.0 * k, line + up] } else { [line - up, r[0] - 3.0 * k, line + 1.5 * k, r[r.len() - 1] + 3.0 * k] });
            from = line;
            line -= step + if is_level { 0.0 } else { 3.2 * k * lifts };
        }
        let end = from - 5.0 * k;
        for (a, x) in &mine {
            let p = |t: f64| if is_level { [*x, t] } else { [t, *x] };
            crate::plan_sheet::axis_line(s, p(end), p(b[w + 2] + 5.0 * k));
            taken.lines.push((p(end), p(b[w + 2] + 5.0 * k)));
            s.circle(AXES, p(end - ring), ring);
            s.text(AXES, p(end - ring), 3.5 * k, &a.tag, true);
        }
    }
    // ---- the joints: a line of long strokes that goes out of the concrete, its name at the end, the pours on both sides
    for j in joints {
        super::steel::joint(s, &mut taken, &j.ends, &j.name, lang);
    }
    if let Some(m) = more {
        super::embeds::draw(s, &mut taken, m.embeds);
    }
    for p in more.iter().flat_map(|m| m.pours).filter(|p| !p.at.is_empty()) {
        let t = super::forms::word(lang, "pour").replace("{n}", &p.no.to_string());
        let wide = crate::font::text_width(&t, 3.5 * k);
        if let Some(c) = taken.best(p.at.iter().copied(), wide, 3.5 * k, 1.0 * k) {
            s.text(MARKS, c, 3.5 * k, &t, true);
        }
    }
    // ---- the marks: those of the smallest first, for they have the least room
    let mut order: Vec<&Item> = v.items.iter().collect();
    let size = |x: &Item| { let b = bounds(&x.shapes); (b[2] - b[0]) * (b[3] - b[1]) };
    order.sort_by(|a, b| size(a).total_cmp(&size(b)));
    let cap = 2.5 * k;
    for x in order {
        let p = &pieces[x.piece];
        let (over, under) = said(x, p, lang, cuts.is_some());
        let wide = crate::font::text_width(&over, cap).max(crate::font::text_width(&under, cap));
        let below = if under.is_empty() { 0.0 } else { cap };
        s.of = x.guids.first().cloned();
        // an element is pointed at where no other one is; a slab has room for that everywhere
        let mut from = spots(x);
        let plate = |k: &str| HIGH.contains(&k) || k == "raft";
        if plate(x.kind) {
            let b = bounds(&x.shapes);
            let at = |t: usize, i: usize| b[i] + (b[i + 2] - b[i]) * (t as f64 + 0.5) / 12.0;
            from.extend([4, 6, 2, 8, 5, 7, 3, 9, 1, 10].into_iter().flat_map(|i| [6, 4, 8, 2, 7, 5, 3, 9, 1, 10].map(|j| [at(i, 0), at(j, 1)])).filter(|p| x.shapes.iter().any(|s| super::place::inside(*p, s))));
        }
        from.sort_by_key(|p| v.items.iter().any(|o| !std::ptr::eq(o, x) && (plate(x.kind) || !plate(o.kind)) && o.shapes.iter().any(|q| super::place::inside(*p, q))) || v.what == "floor" && v.below.iter().any(|q| super::place::inside(*p, q)));
        let led = taken.led_from(&from, wide, cap, below, k);
        match led {
            Some((path, mid)) => {
                s.line(MARKS, path[0], path[1]);
                s.line(MARKS, path[1], path[2]);
                s.text(MARKS, mid, cap, &over, true);
                if !under.is_empty() {
                    s.text(MARKS, [mid[0], path[1][1] - 0.9 * k - cap / 2.0], cap, &under, true);
                }
            }
            None => taken.crowd += UNSAID,
        }
        s.of = None;
    }
    // ---- the details: a ring round the place, the number of the detail over the line and that of its sheet under it
    for (no, at) in v.nodes.iter().filter(|_| on.is_some()) {
        let r = 4.5 * k;
        s.circle(FLOOR, *at, r);
        let half = std::f64::consts::FRAC_1_SQRT_2 * r;
        let sheet = on.and_then(|f| f(*no));
        let (over, under) = (no.to_string(), sheet.map_or(String::new(), |n| n.to_string()));
        let wide = crate::font::text_width(&over, cap).max(crate::font::text_width(&under, cap)) + 1.5 * k;
        let from: Vec<P2> = [[half, half], [-half, half], [half, -half], [-half, -half]].iter().map(|d| [at[0] + d[0], at[1] + d[1]]).collect();
        match taken.led_from(&from, wide, cap, cap, k) {
            Some((path, mid)) => {
                s.line(MARKS, path[0], path[1]);
                s.line(MARKS, path[1], path[2]);
                s.text(MARKS, mid, cap, &over, true);
                let at = [mid[0], path[1][1] - 0.9 * k - cap / 2.0];
                match sheet {
                    Some(n) => s.leading(n, |s| s.text(MARKS, at, cap, &under, true)),
                    None => s.text(MARKS, at, cap, &under, true),
                }
            }
            None => taken.crowd += UNSAID,
        }
    }
    // ---- the sizes of the openings, each in it or led out of it
    for b in holes_of(v).iter().filter(|_| cuts.is_some()) {
        let t = format!("{:.0}×{:.0}", b[2] - b[0], b[3] - b[1]);
        let mid = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let at = |x: f64, y: f64| [b[0] + (b[2] - b[0]) * x, b[1] + (b[3] - b[1]) * y];
        match taken.led_from(&[mid, at(0.5, 0.2), at(0.5, 0.8), at(0.2, 0.5), at(0.8, 0.5)], crate::font::text_width(&t, cap), cap, 0.0, k) {
            Some((path, c)) => {
                s.line(MARKS, path[0], path[1]);
                s.line(MARKS, path[1], path[2]);
                s.text(MARKS, c, cap, &t, true);
            }
            None => taken.crowd += UNSAID,
        }
    }
    taken.crowd
}

/// What stands over and under the line of a mark: the mark and a height, on a formwork drawing the sizes as well.
fn said(x: &Item, p: &Piece, lang: &str, forms: bool) -> (String, String) {
    let level = if LOW.contains(&x.kind) || forms && ["beam", "member"].contains(&x.kind) { level_text(x.low, lang) } else if HIGH.contains(&x.kind) { level_text(x.high, lang) } else { String::new() };
    if !forms {
        return (p.mark.clone(), level);
    }
    let n = |i: usize| p.size.get(i).map_or(String::new(), |x| format!("{x:.0}"));
    match (p.size.len(), x.kind) {
        (3, "column") => (p.mark.clone(), format!("{}×{}", n(0), n(1))),
        (3, _) => (format!("{} {}×{}", p.mark, n(0), n(1)), level),
        (1, _) => (format!("{} t={}", p.mark, n(0)), level),
        _ => (p.mark.clone(), level),
    }
}

/// The openings in what lies on a scheme.
fn holes_of(v: &Scheme) -> Vec<Box4> {
    v.items.iter().filter(|x| ["slab", "roof", "raft"].contains(&x.kind)).flat_map(|x| x.shapes.iter().flat_map(|q| q[1..].iter().map(|l| bounds(&[vec![l.clone()]])))).collect()
}

/// The two lines that cross an opening: between its corners that are the furthest from one another, and the other two.
fn crossed(l: &[P2]) -> Vec<(P2, P2)> {
    let n = l.len();
    if n < 4 {
        return Vec::new();
    }
    (0..2).map(|i| (l[i * n / 4], l[i * n / 4 + n / 2])).collect()
}

/// An element without its mark is as bad as so many lines through words.
const UNSAID: usize = 20;

/// Where the leader of a mark may end: in the element, the middle of its longest side first.
fn spots(x: &Item) -> Vec<P2> {
    let mut out = Vec::new();
    for shape in &x.shapes {
        let b = bounds(std::slice::from_ref(shape));
        let mid = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
        let inside = |p: &P2| super::place::inside(*p, shape);
        out.extend([0.5, 0.35, 0.65, 0.2, 0.8].iter().flat_map(|t| [[b[0] + (b[2] - b[0]) * t, mid[1]], [mid[0], b[1] + (b[3] - b[1]) * t], [b[0] + (b[2] - b[0]) * t, b[1] + (b[3] - b[1]) * (0.9 - t)]]).filter(inside));
        if let Some(l) = shape.first() {
            // a body with a hole in the middle, or a bent one: at its outline
            let side = (0..l.len()).max_by(|i, j| len(sub(l[(i + 1) % l.len()], l[*i])).total_cmp(&len(sub(l[(j + 1) % l.len()], l[*j]))));
            out.extend(side.map(|i| [(l[i][0] + l[(i + 1) % l.len()][0]) / 2.0, (l[i][1] + l[(i + 1) % l.len()][1]) / 2.0]));
        }
    }
    out
}
