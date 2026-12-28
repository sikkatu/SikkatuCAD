// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Details: where elements meet, at a scale of their own and on sheets of their own (ГОСТ 21.501-2018, 6.4). The concrete is cut,
//! where it goes on it is broken off; the bars are those of all elements that meet there.

use super::form::{tongue, Paper};
use super::pen::{Sheet, DIMS, FLOOR, MARKS, WALL};
use super::place::{grow, len, sub, Box4, Corner, Free, Shape, Taken, NOTHING, P2};
use super::steel::{diameter, lifts, numbers, BAR};
use super::table::BESIDE;
use crate::plan_sheet::ladder;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    /// What stands on a foundation.
    Base,
    /// What goes through a floor or carries it.
    Floor,
    /// A corner or a junction of walls, from above.
    Walls,
}

/// A bar, or a straight part of one, millimetres from the middle of the node.
pub(crate) struct Line {
    pub points: Vec<P2>,
    pub dot: bool,
    pub d: f64,
    pub steel: String,
    pub tie: bool,
    /// How far it stands out of the foundation or the floor.
    pub starter: Option<f64>,
    /// The bar that is seen, by its GlobalId.
    pub guid: String,
}

pub(crate) struct Node {
    pub kind: Kind,
    /// How many places look like it.
    pub count: usize,
    pub window: Box4,
    pub shapes: Vec<Shape>,
    pub lines: Vec<Line>,
}

const WORDS: &[(&str, [&str; 5])] = &[
    ("nodes", ["Details", "Узлы", "节点详图", "Detalles", "รายละเอียด"]),
    ("node", ["Detail {n}", "Узел {n}", "节点 {n}", "Detalle {n}", "รายละเอียด {n}"]),
    ("base", ["on the foundation", "опирание на фундамент", "与基础连接", "sobre la cimentación", "จุดต่อกับฐานราก"]),
    ("floor", ["at the floor", "сопряжение с перекрытием", "与楼盖连接", "en el entrepiso", "จุดต่อกับพื้น"]),
    ("walls", ["walls, plan", "сопряжение стен, план", "墙体连接平面", "muros, planta", "จุดต่อผนัง แปลน"]),
    ("places", ["{n} places", "мест: {n}", "{n} 处", "{n} lugares", "{n} ตำแหน่ง"]),
    ("starter", ["{n} out", "выпуск {n}", "伸出 {n}", "sale {n}", "ยื่น {n}"]),
    ("tie", ["stirrup", "хомут", "箍筋", "estribo", "เหล็กปลอก"]),
    ("says", ["Bars are drawn as they lie in the model; their positions and numbers are on the sheets of the elements.", "Стержни показаны так, как они лежат в модели. Их позиции и количество – на листах элементов.", "钢筋按模型中的实际位置绘制，编号和数量见构件图。", "Las varillas se dibujan como están en el modelo; sus posiciones y cantidades están en las hojas de los elementos.", "เหล็กเขียนตามตำแหน่งในโมเดล เบอร์และจำนวนอยู่ในแผ่นของชิ้นส่วน"]),
    ("starters", ["Bars that stand out are not cut and not bent aside. How far they stand out is measured from the top of the concrete.", "Выпуски не обрезать и не отгибать. Длина выпуска дана от верха бетона.", "伸出钢筋不得切断或弯折；伸出长度自混凝土顶面算起。", "Las varillas que salen no se cortan ni se doblan. Lo que salen se mide desde la cara superior del concreto.", "ห้ามตัดหรือดัดเหล็กที่ยื่นออก ระยะยื่นวัดจากผิวบนของคอนกรีต"]),
];

pub(crate) fn word(lang: &str, key: &str) -> &'static str {
    let i = crate::sheet::form::TONGUES.iter().position(|l| *l == tongue(lang)).unwrap_or(0);
    WORDS.iter().find(|w| w.0 == key).map_or("", |w| w.1[i])
}

fn title(no: usize, n: &Node, lang: &str) -> String {
    let kind = word(lang, match n.kind { Kind::Base => "base", Kind::Floor => "floor", Kind::Walls => "walls" });
    let places = if n.count > 1 { format!(" ({})", word(lang, "places").replace("{n}", &n.count.to_string())) } else { String::new() };
    format!("{}: {kind}{places}", word(lang, "node").replace("{n}", &no.to_string()))
}

pub(crate) fn notes(lang: &str) -> Vec<String> {
    ["says", "starters"].iter().enumerate().map(|(i, k)| format!("{} {}", i + 1, word(lang, k))).collect()
}

/// Draws a node with its middle at the origin of the sheet; tells how crowded it is.
pub(crate) fn draw(s: &mut Sheet, n: &Node, lang: &str) -> usize {
    let k = s.k;
    let w = n.window;
    let mut taken = Taken::default();
    let at_edge = |p: P2, q: P2| (0..4).any(|e| (p[e % 2] - w[e]).abs() < 0.5 && (q[e % 2] - w[e]).abs() < 0.5);
    // ---- the concrete, and where it goes on
    let mut b = NOTHING;
    let mut stops: [Vec<f64>; 2] = Default::default();
    for l in n.shapes.iter().flatten() {
        for i in 0..l.len() {
            let (p, q) = (l[i], l[(i + 1) % l.len()]);
            grow(&mut b, p);
            if at_edge(p, q) {
                broken(s, p, q);
            } else {
                s.line_of(WALL, p, q, 50);
                // a face that goes along the sheet or up it gives a place for a dimension
                for i in 0..2 {
                    if (p[i] - q[i]).abs() < 0.5 && len(sub(q, p)) > 30.0 {
                        stops[i].push(p[i]);
                    }
                }
            }
            taken.lines.push((p, q));
        }
    }
    // ---- the bars
    for l in &n.lines {
        s.said = vec![format!("bar:{}", l.guid)];
        if l.dot {
            let r = (l.d / 2.0).max(0.5 * k);
            let c = l.points[0];
            s.filled(BAR, &vec![(0..12).map(|i| { let (sn, cs) = crate::exact::sin_cos(f64::from(i) * std::f64::consts::PI / 6.0); [c[0] + r * cs, c[1] + r * sn] }).collect()]);
            taken.lines.extend([([c[0] - r, c[1]], [c[0] + r, c[1]]), ([c[0], c[1] - r], [c[0], c[1] + r])]);
        } else {
            s.path(BAR, &l.points);
            taken.lines.push((l.points[0], l.points[1]));
        }
    }
    s.said.clear();
    // ---- the sizes of the concrete, below and at the left
    for (i, level) in [(0, true), (1, false)] {
        let r = ladder(std::mem::take(&mut stops[i]), 2.0);
        let all: Vec<(f64, f64, Option<String>)> = r.windows(2).map(|x| (x[0], x[1], None)).collect();
        if all.is_empty() {
            continue;
        }
        let up = lifts(&all, k).unwrap_or(1) as f64;
        let j = 1 - i;
        let line = b[j] - (8.0 + if level { 3.2 * up } else { 0.0 }) * k;
        numbers(s, level, &all, b[j], line);
        let deep = (4.0 + 3.2 * up) * k;
        taken.words.push(if level { [r[0], line - k, r[r.len() - 1], b[1]] } else { [line - deep, r[0], b[0], r[r.len() - 1]] });
        s.takes(if level { [r[0], line - 2.0 * k] } else { [line - deep, r[0]] });
    }
    // ---- what the bars are: each kind once, the starters by how far they stand out
    let mut groups: Vec<(String, String, Vec<P2>)> = Vec::new();
    for l in n.lines.iter().filter(|l| l.dot || len(sub(l.points[1], l.points[0])) > 40.0) {
        let over = if l.tie { format!("{} {} {}", word(lang, "tie"), diameter(l.d, tongue(lang)), l.steel) } else { format!("{} {}", diameter(l.d, tongue(lang)), l.steel) };
        let under = l.starter.map_or(String::new(), |x| word(lang, "starter").replace("{n}", &format!("{:.0}", (x / 5.0).round() * 5.0)));
        // where the bar is seen best: the dot, the middle of the line and beside it
        let spots: Vec<P2> = if l.dot { l.points.clone() } else { [0.5, 0.7, 0.3, 0.85, 0.15].iter().map(|t| [l.points[0][0] + (l.points[1][0] - l.points[0][0]) * t, l.points[0][1] + (l.points[1][1] - l.points[0][1]) * t]).collect() };
        // bars that go through and bars that lie are told apart
        let key = format!("{over}{}", if l.dot { " " } else { "" });
        match groups.iter_mut().find(|g| g.0 == key && g.1 == under) {
            Some(g) => g.2.extend(spots),
            None => groups.push((key, under, spots)),
        }
    }
    let cap = 2.5 * k;
    for (over, under, spots) in groups {
        let over = over.trim_end().to_string();
        let wide = crate::font::text_width(&over, cap).max(crate::font::text_width(&under, cap));
        match taken.led_from(&spots, wide, cap, if under.is_empty() { 0.0 } else { cap }, k) {
            Some((path, mid)) => {
                s.line(MARKS, path[0], path[1]);
                s.line(MARKS, path[1], path[2]);
                s.text(MARKS, mid, cap, &over, true);
                if !under.is_empty() {
                    s.text(MARKS, [mid[0], path[1][1] - 0.9 * k - cap / 2.0], cap, &under, true);
                }
            }
            None => taken.crowd += 20,
        }
    }
    let _ = DIMS;
    taken.crowd
}

/// Where the concrete goes on: a thin line with a kink in its middle, a little longer than the concrete.
fn broken(s: &mut Sheet, p: P2, q: P2) {
    let l = len(sub(q, p));
    if l < 1.0 {
        return;
    }
    let k = s.k;
    let (u, v) = ([(q[0] - p[0]) / l, (q[1] - p[1]) / l], [-(q[1] - p[1]) / l, (q[0] - p[0]) / l]);
    let at = |x: f64, y: f64| [p[0] + u[0] * x + v[0] * y, p[1] + u[1] * x + v[1] * y];
    let (m, h) = (l / 2.0, (1.5 * k).min(l / 4.0));
    s.path(FLOOR, &[at(-1.5 * k, 0.0), at(m - h, 0.0), at(m - h / 2.0, 1.6 * h), at(m + h / 2.0, -1.6 * h), at(m + h, 0.0), at(l + 1.5 * k, 0.0)]);
}

/// A sheet of details: which stands where.
pub(crate) struct Page {
    pub paper: Paper,
    pub k: f64,
    /// The node, where its middle is on the paper, and where its name begins.
    pub at: Vec<(usize, P2, P2)>,
}

/// Over a node its name.
const NAME: f64 = 8.0;

/// The details on as few sheets as they take, all at one scale. `least`: the room for the notes on the first sheet.
pub(crate) fn pages(all: &[Node], lang: &str, papers: &[Paper], scale: Option<f64>, least: P2, free: &dyn Fn(&Paper) -> Free) -> Result<Option<Vec<Page>>, String> {
    let scales: Vec<f64> = scale.map_or(vec![15.0, 20.0, 25.0, 40.0, 50.0], |k| vec![k]);
    for paper in papers {
        for k in &scales {
            let mut out: Vec<(Page, Free)> = Vec::new();
            let mut whole = true;
            for (i, n) in all.iter().enumerate() {
                let b = Sheet::measured(*k, |s| _ = draw(s, n, lang))?.map(|x| x / k);
                let name = crate::font::text_width(&title(i + 1, n, lang), 3.5);
                let size = [(b[2] - b[0]).max(name), b[3] - b[1] + NAME];
                let put = |f: &mut Free| -> Option<(usize, P2, P2)> {
                    let c = f.corner(size[0], size[1], Corner::LeftTop)?;
                    f.take(&[c[0] - BESIDE, c[1] - size[1] - BESIDE, c[0] + size[0] + BESIDE, c[1]]);
                    Some((i, [c[0] - b[0], c[1] - NAME - b[3]], [c[0], c[1] - 4.5]))
                };
                // the last sheet has room, or a new one is begun
                if let Some(x) = out.last_mut().and_then(|o| put(&mut o.1)) {
                    out.last_mut().expect("there is one").0.at.push(x);
                    continue;
                }
                let mut f = free(paper);
                if out.is_empty() {
                    if let Some(c) = f.corner(least[0], least[1], Corner::RightTop) {
                        f.take(&[c[0] - BESIDE, c[1] - least[1] - BESIDE, c[0] + least[0], c[1]]);
                    }
                }
                match put(&mut f) {
                    Some(x) => out.push((Page { paper: paper.clone(), k: *k, at: vec![x] }, f)),
                    None => { whole = false; break }
                }
            }
            if whole {
                return Ok(Some(out.into_iter().map(|o| o.0).collect()));
            }
        }
    }
    Ok(None)
}

/// The name of a sheet of details.
pub(crate) fn called(p: &Page, lang: &str) -> String {
    let (a, b) = (p.at.first().map_or(0, |x| x.0 + 1), p.at.last().map_or(0, |x| x.0 + 1));
    if a == b { word(lang, "node").replace("{n}", &a.to_string()) } else { format!("{} {a} – {b}", word(lang, "nodes")) }
}

/// Draws the details of a sheet with their names.
pub(crate) fn put(s: &mut Sheet, all: &[Node], page: &Page, lang: &str) {
    for (i, at, name) in &page.at {
        s.shift = [at[0] * page.k, at[1] * page.k];
        draw(s, &all[*i], lang);
        s.on_paper([0.0, 0.0], |s| s.text(MARKS, *name, 3.5, &title(i + 1, &all[*i], lang), false));
    }
}
