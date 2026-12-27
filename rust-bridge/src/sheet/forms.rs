// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The formwork drawings: what the concrete looks like before there are bars in it. One for what is in the ground, one for
//! each storey with what stands under its floor: a plan with the sizes of everything, the openings and the axes, sections
//! with the heights, and how many square metres of boards it takes (ГОСТ 21.501-2018, 6.4.2: the drawing of the general view).

use super::form::tongue;
use super::pen::{Sheet, AXES, DIMS, FLOOR, MARKS, WALL};
use super::place::{grow, sub, Box4, Shape, Taken, NOTHING, P2};
use super::scheme::{self, Scheme};
use super::steel::{lifts, numbers, Piece};
use super::table::{Cell, Table};
use crate::plan_sheet::{ladder, level_text};

/// What of a mark is on a sheet: how many, the boards under them and at their sides in square metres, the concrete.
pub(crate) struct Row {
    pub piece: usize,
    /// How high it is cast in this storey, millimetres, where that is not its whole height.
    pub high: Option<f64>,
    pub count: usize,
    pub soffit: f64,
    pub side: f64,
    pub volume: f64,
}

/// A section through the building: along the sheet a side of the plan, up the height; millimetres.
pub(crate) struct Cut {
    /// Where the plane is, and whether it goes along x.
    pub at: f64,
    pub along: bool,
    pub shapes: Vec<Shape>,
    /// What stands behind it: its edges.
    pub behind: Vec<Shape>,
    /// The heights of the level faces that are cut, and of the highest and the lowest place.
    pub levels: Vec<f64>,
}

pub(crate) struct Form {
    pub scheme: Scheme,
    pub cuts: Vec<Cut>,
    pub rows: Vec<Row>,
}

const WORDS: &[(&str, [&str; 4])] = &[
    ("boards", ["Formwork area", "Площадь опалубки", "模板面积", "Área de cimbra"]),
    ("mark", ["Mark", "Марка", "代号", "Marca"]),
    ("name", ["Name", "Наименование", "名称", "Nombre"]),
    ("count", ["Count", "Кол.", "数量", "Cant."]),
    ("soffit", ["Bottom, m²", "Днища, м²", "底模，m²", "Fondo, m²"]),
    ("side", ["Sides, m²", "Борта, м²", "侧模，m²", "Lados, m²"]),
    ("all", ["All, m²", "Всего, м²", "合计，m²", "Total, m²"]),
    ("volume", ["Concrete, m³", "Бетон, м³", "混凝土，m³", "Concreto, m³"]),
    ("sum", ["Total", "Итого", "总计", "Total"]),
    ("beam_says", ["Beams: width × whole height with the slab; under the mark stands the height of the lower face.", "У балок дана ширина × полная высота вместе с плитой, под маркой отметка низа.", "梁：宽×全高（含板厚），代号下方为梁底标高。", "Trabes: ancho × peralte total con la losa; bajo la marca, el nivel de la cara inferior."]),
    ("slab_says", ["Slabs: t is the thickness; under the mark stands the height of the upper face.", "У плит t – толщина, под маркой отметка верха.", "板：t 为厚度，代号下方为板面标高。", "Losas: t es el espesor; bajo la marca, el nivel de la cara superior."]),
    ("ground_says", ["In the ground: under the mark stands the height of the lower face. The foundations need boards at their sides only.", "У фундаментов под маркой отметка низа. Опалубка нужна им только с боков.", "基础：代号下方为底面标高，仅需侧模。", "Cimentación: bajo la marca, el nivel de la cara inferior. Solo lleva cimbra en los lados."]),
    ("measure_says", ["The area is measured where the concrete touches the boards: without the places where elements join, without the openings. Concrete that two elements have in common is counted once.", "Площадь посчитана по касанию бетона и щитов: без мест, где элементы примыкают друг к другу, и без проёмов. Бетон, общий для двух элементов, посчитан один раз.", "模板面积按混凝土接触面计算，扣除构件相交处和洞口。构件重叠处的混凝土只计一次。", "El área se mide donde el concreto toca la cimbra: sin las uniones entre elementos y sin los huecos. El concreto común a dos elementos se cuenta una vez."]),
    ("sides_says", ["The sides are stripped at 0.5 MPa and more (SP 70.13330.2012, table 5.11).", "Борта снимать при прочности бетона не менее 0,5 МПа (СП 70.13330.2012, табл. 5.11).", "侧模在混凝土强度不低于 0.5 MPa 时拆除（SP 70.13330.2012 表 5.11）。", "Los lados se retiran con 0.5 MPa o más (SP 70.13330.2012, tabla 5.11)."]),
    ("strip_says", ["The sides are stripped at 0.5 MPa and more, the bottoms at 70 % of the strength of the design, over spans of more than 6 m at 80 % (SP 70.13330.2012, table 5.11). Under a floor that carries the next one: as the engineer of the works says.", "Борта снимать при прочности бетона не менее 0,5 МПа, днища – при 70 % проектной прочности, при пролёте более 6 м – при 80 % (СП 70.13330.2012, табл. 5.11). Под перекрытием, на которое опирается следующее, – по проекту производства работ.", "侧模在混凝土强度不低于 0.5 MPa 时拆除；底模在达到设计强度 70 % 时拆除，跨度大于 6 m 时为 80 %（SP 70.13330.2012 表 5.11）。支承上层楼板的楼板按施工方案拆模。", "Los lados se retiran con 0.5 MPa o más; los fondos, con el 70 % de la resistencia de proyecto, y con claros de más de 6 m, con el 80 % (SP 70.13330.2012, tabla 5.11). Bajo un entrepiso que carga el siguiente: según el proyecto de obra."]),
];

pub(crate) fn word(lang: &str, key: &str) -> &'static str {
    let i = ["en", "ru", "zh", "es"].iter().position(|l| *l == tongue(lang)).unwrap_or(0);
    WORDS.iter().find(|w| w.0 == key).map_or("", |w| w.1[i])
}

const HEADS: [&str; 4] = ["Formwork of {k} at {z}", "Опалубка {k} на отм. {z}", "{k}模板图 {z}", "Cimbra de {k}, nivel {z}"];
const FLAT: [&str; 4] = ["Formwork of {k}", "Опалубка {k}", "{k}模板图", "Cimbra de {k}"];

pub(crate) fn called(f: &Form, lang: &str) -> String {
    scheme::named(&f.scheme, lang, &HEADS, &FLAT)
}

fn decimal(x: f64, lang: &str) -> String {
    let s = format!("{x:.2}");
    if tongue(lang) == "ru" { s.replace('.', ",") } else { s }
}

/// The table of the boards and the notes.
pub(crate) fn tables(f: &Form, pieces: &[Piece], lang: &str) -> Vec<Table<'static>> {
    let number = |x: f64| Cell::Middle(if x < 0.005 { "–".into() } else { decimal(x, lang) });
    let mut rows: Vec<Vec<Cell>> = f.rows.iter().map(|r| {
        let p = &pieces[r.piece];
        let name = format!("{} {}", super::concrete::word(lang, &format!("one_{}", p.kind)), match (r.high, &p.size[..]) { (Some(h), [a, b, _]) => format!("{a:.0}×{b:.0}, H={h:.0}"), _ => scheme::sized(p) });
        vec![Cell::Middle(p.mark.clone()), Cell::Left(name.trim_end().into()), Cell::Middle(r.count.to_string()), number(r.soffit), number(r.side), number(r.soffit + r.side), number(r.volume)]
    }).collect();
    let sum = |of: &dyn Fn(&Row) -> f64| f.rows.iter().map(of).sum::<f64>();
    rows.push(vec![Cell::Left(String::new()), Cell::Left(word(lang, "sum").into()), Cell::Left(String::new()), number(sum(&|r| r.soffit)), number(sum(&|r| r.side)), number(sum(&|r| r.soffit + r.side)), number(sum(&|r| r.volume))]);
    let head = [("mark", 14.0), ("name", 62.0), ("count", 10.0), ("soffit", 17.0), ("side", 17.0), ("all", 17.0), ("volume", 17.0)].map(|(k, w)| (word(lang, k).to_string(), w));
    let has = |kinds: &[&str]| f.scheme.items.iter().any(|x| kinds.contains(&x.kind));
    let mut notes = Vec::new();
    for (key, kinds) in [("ground_says", &["footing", "raft", "grade"][..]), ("beam_says", &["beam", "member"]), ("slab_says", &["slab", "roof"])] {
        if has(kinds) {
            notes.push(word(lang, key));
        }
    }
    notes.push(word(lang, "measure_says"));
    notes.push(word(lang, if f.rows.iter().any(|r| r.soffit > 0.005) { "strip_says" } else { "sides_says" }));
    let notes = notes.into_iter().enumerate().map(|(i, t)| format!("{} {t}", i + 1)).collect();
    vec![Table::plain(word(lang, "boards"), &head, 12.0, 6.0, rows), Table::notes(super::concrete::word(lang, "notes"), 120.0, notes)]
}

/// The plan with its origin at the origin of the sheet, its sections under it or at its right.
pub(crate) fn draw(s: &mut Sheet, f: &Form, pieces: &[Piece], lang: &str) -> usize {
    let k = s.k;
    let here = s.shift;
    let whole = std::mem::replace(&mut s.frame, NOTHING);
    let places: Vec<(f64, bool)> = f.cuts.iter().map(|c| (c.at, c.along)).collect();
    let mut crowd = scheme::plan(s, &f.scheme, pieces, lang, Some(&places));
    let b = s.frame;
    // a long building has its sections under it, any other beside it, so that the whole goes on a sheet that lies
    let under = b[2] - b[0] > 1.5 * (b[3] - b[1]);
    let (mut x, mut y) = if under { (b[0], b[1] - 8.0 * k) } else { (b[2] + 10.0 * k, b[3]) };
    for (n, c) in f.cuts.iter().enumerate() {
        // where a section stands is known only when it is measured
        let Ok(m) = Sheet::measured(k, |s| _ = section(s, f, c, lang)) else { continue };
        s.text(MARKS, [x - here[0], y - here[1] - 3.5 * k], 3.5 * k, &format!("{0}–{0}", n + 1), false);
        let top = y - 8.0 * k;
        s.shift = [x - m[0], top - m[3]];
        crowd += section(s, f, c, lang);
        s.shift = here;
        if under && b[2] - x > 2.2 * (m[2] - m[0]) {
            x += m[2] - m[0] + 10.0 * k;
        } else {
            (x, y) = (if under { b[0] } else { x }, top - (m[3] - m[1]) - 6.0 * k);
        }
    }
    let b = s.frame;
    s.frame = whole;
    [[b[0], b[1]], [b[2], b[3]]].into_iter().for_each(|p| grow(&mut s.frame, p));
    crowd
}

/// Edges shorter than this give no height, millimetres.
const SHORT: f64 = 100.0;
/// More heights than this are too many for one section.
const MANY: usize = 9;

/// The heights that a section tells: every level face, the longest first where there are many, and the highest and the lowest
/// place of all.
pub(crate) fn levels(cut: &[Shape], behind: &[Shape]) -> Vec<f64> {
    let mut long: Vec<(f64, f64)> = Vec::new();
    for (p, q) in edges(cut).filter(|(p, q)| (p[1] - q[1]).abs() < 1.0 && (p[0] - q[0]).abs() > SHORT) {
        match long.iter_mut().find(|l| (l.0 - p[1]).abs() < 5.0) {
            Some(l) => l.1 += (p[0] - q[0]).abs(),
            None => long.push((p[1], (p[0] - q[0]).abs())),
        }
    }
    long.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.total_cmp(&b.0)));
    let mut at: Vec<f64> = long.into_iter().take(MANY).map(|l| l.0).collect();
    let all = || edges(cut).chain(edges(behind)).map(|(p, _)| p[1]);
    at.extend([all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max)].into_iter().filter(|z| z.is_finite()));
    ladder(at, 5.0)
}

fn edges(s: &[Shape]) -> impl Iterator<Item = (P2, P2)> + '_ {
    s.iter().flatten().flat_map(|l| (0..l.len()).map(move |i| (l[i], l[(i + 1) % l.len()])))
}

fn section(s: &mut Sheet, f: &Form, c: &Cut, lang: &str) -> usize {
    let k = s.k;
    let mut b: Box4 = NOTHING;
    c.shapes.iter().chain(&c.behind).flatten().flatten().for_each(|p| grow(&mut b, *p));
    let mut taken = Taken::default();
    for x in &c.behind {
        s.shape(FLOOR, x);
    }
    for x in &c.shapes {
        for (p, q) in strokes(x, 2.0 * k) {
            s.line(FLOOR, p, q);
        }
        s.shape(WALL, x);
        taken.shape(x);
    }
    // ---- the heights
    let at = &c.levels;
    let pairs: Vec<(f64, f64, Option<String>)> = at.windows(2).map(|w| (w[0], w[1], None)).collect();
    let up = lifts(&pairs, k).unwrap_or(1) as f64;
    let line = b[0] - (9.0 + 3.2 * up) * k;
    numbers(s, false, &pairs, b[0], line);
    let mut left = line - 3.2 * up * k;
    if at.len() > 2 {
        left = line - (5.0 + 3.2 * up) * k;
        s.dim(false, at[0], at[at.len() - 1], line, left, 0, 0.0);
    }
    s.takes([left - 4.0 * k, b[1]]);
    // the marks at the right, pushed apart where faces are near to one another
    let mut stands: Vec<f64> = at.clone();
    let room = 8.0 * k;
    for i in 1..stands.len() {
        stands[i] = stands[i].max(stands[i - 1] + room);
    }
    for (z, y) in at.iter().zip(&stands) {
        let t = level_text(z / 1000.0, lang);
        let wide = crate::font::text_width(&t, 2.5 * k);
        let (from, x) = (b[2] + 1.0 * k, b[2] + 8.0 * k);
        s.line(DIMS, [from, *z], [from + 2.0 * k, *z]);
        s.line(DIMS, [from + 2.0 * k, *z], [from + 4.0 * k, *y]);
        s.line(DIMS, [from + 4.0 * k, *y], [x + wide + 3.0 * k, *y]);
        for side in [-1.0, 1.0] {
            s.line(DIMS, [x, *y], [x + side * 1.5 * k, y + 1.5 * k]);
        }
        s.line(DIMS, [x, *y], [x, y + 3.6 * k]);
        s.line(DIMS, [x, y + 3.6 * k], [x + wide + 3.0 * k, y + 3.6 * k]);
        s.text(DIMS, [x + 1.5 * k, y + 4.2 * k], 2.5 * k, &t, false);
    }
    // ---- the axes it goes through, with the distances
    let i = if c.along { 0 } else { 1 };
    let mine: Vec<(&str, f64)> = f.scheme.axes.iter().filter(|a| if c.along { scheme::upright(a) } else { scheme::level(a) }).map(|a| (a.tag.as_str(), (a.points[0][i] + a.points[1][i]) / 2.0)).filter(|a| a.1 > b[0] - 1500.0 && a.1 < b[2] + 1500.0).collect();
    let places = ladder(mine.iter().map(|a| a.1).collect(), 1.5);
    let mut under = b[1] - 9.0 * k;
    let mut from = b[1];
    for r in [places, vec![b[0], b[2]]] {
        let all: Vec<(f64, f64, Option<String>)> = r.windows(2).map(|w| (w[0], w[1], None)).collect();
        if all.is_empty() {
            continue;
        }
        let up = lifts(&all, k).unwrap_or(1) as f64;
        under -= 3.2 * k * up;
        numbers(s, true, &all, from, under);
        from = under;
        under -= 8.0 * k;
    }
    for (tag, x) in mine {
        let end = from - 5.0 * k;
        crate::plan_sheet::axis_line(s, [x, end], [x, b[3] + 3.0 * k]);
        s.circle(AXES, [x, end - 4.0 * k], 4.0 * k);
        s.text(AXES, [x, end - 4.0 * k], 3.5 * k, tag, true);
    }
    taken.crowd
}

/// The strokes of what is cut: lines at 45 degrees, so far from one another.
fn strokes(s: &Shape, step: f64) -> Vec<(P2, P2)> {
    // along x − y the shape reaches from here to there
    let of = |p: &P2| p[0] - p[1];
    let (lo, hi) = s.iter().flatten().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(of(p)), a.1.max(of(p))));
    let step = step * std::f64::consts::SQRT_2;
    let mut out = Vec::new();
    let mut n = (lo / step).ceil();
    while n * step < hi {
        let d = n * step;
        let mut on: Vec<P2> = edges(std::slice::from_ref(s)).filter_map(|(p, q)| {
            let (a, c) = (of(&p) - d, of(&q) - d);
            ((a > 0.0) != (c > 0.0)).then(|| { let t = a / (a - c); let v = sub(q, p); [p[0] + v[0] * t, p[1] + v[1] * t] })
        }).collect();
        on.sort_by(|a, b| a[0].total_cmp(&b[0]));
        out.extend(on.chunks_exact(2).map(|c| (c[0], c[1])).filter(|(p, q)| super::place::len(sub(*q, *p)) > 1.0));
        n += 1.0;
    }
    out
}
