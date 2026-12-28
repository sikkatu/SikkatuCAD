// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A drawing of the reinforcement of one element: its outline, what stands beside it, its bars with their positions, steps and
//! numbers, the dimensions of the concrete and of the zones of stirrups, and where it is cut (ГОСТ 21.501-2018, 6.4).
//!
//! Bars that lie at one step are drawn as one of them, with a line that shows from where to where the row goes; on a beam and a
//! column from their side every bar is drawn. Every bar that a line stands for is named in the record of that line, so that who
//! reads the finished drawing finds each bar of the model on it.

use super::pen::{Sheet, DIMS, FLOOR, MARKS, WALL};
use super::place::{add, grow, len, mul, sub, unit, Box4, Taken, NOTHING, P2};

pub(crate) const BAR: &str = "REBAR";

/// An element, or some that are drawn alike.
pub(crate) struct Piece {
    pub mark: String,
    pub kind: &'static str,
    pub count: usize,
    pub guids: Vec<String>,
    /// The GlobalIds of all the bars in them.
    pub bars: Vec<String>,
    pub names: Vec<String>,
    pub concrete: Option<String>,
    /// Its sizes in millimetres: two sides and the height or the length, or how thick it is.
    pub size: Vec<f64>,
    /// The model has no bars in it: it stands on the schemes only.
    pub idle: bool,
    /// It has no bars at all, whether it is drawn or not.
    pub bare: bool,
    /// Cubic metres of one.
    pub volume: f64,
    /// The bars of one: position and number.
    pub positions: Vec<(String, usize)>,
    /// The least lap of bars of a diameter, millimetres.
    pub laps: Vec<(f64, f64)>,
    /// What is cast into one: which kind, and how many.
    pub embeds: Vec<(usize, usize)>,
    pub views: Vec<View>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum What {
    Lower,
    Upper,
    Plan,
    Front,
    /// The two faces of a wall whose bars differ.
    Near,
    Far,
    /// A flight of a stair from its side, cut in its middle: its number where there are more of them, and how thick its plate is.
    Along(usize, i64),
    Section(usize),
}

/// A bar that is drawn, or a bar that goes through the plane.
pub(crate) struct Drawn {
    pub points: Vec<P2>,
    pub guids: Vec<String>,
    pub dot: bool,
}

/// Bars of one position on a view.
pub(crate) struct Bars {
    pub pos: String,
    /// Millimetres.
    pub diameter: f64,
    pub steel: String,
    pub count: usize,
    /// Two where the same bars are at both faces of a wall.
    pub layers: usize,
    pub step: Option<f64>,
    /// The least and the largest step where they differ.
    pub steps: Option<(f64, f64)>,
    pub lines: Vec<Drawn>,
    /// From where to where a row goes: the middles of its first and its last bar.
    pub across: Option<[P2; 2]>,
    /// What is written, and where it points: the step, and how many there are.
    pub say: Vec<(P2, Option<f64>, Option<usize>)>,
}

/// Stirrups at one step.
#[derive(Clone, Debug)]
pub(crate) struct Zone {
    pub from: f64,
    pub step: f64,
    pub n: usize,
    /// The least and the largest step where they differ.
    pub of: Option<(f64, f64)>,
}

/// A view in millimetres of the building, its origin at the lower left corner of the element.
pub(crate) struct View {
    pub what: What,
    pub outline: Vec<Vec<P2>>,
    pub beside: Vec<(P2, P2)>,
    pub bars: Vec<Bars>,
    /// Where it is cut: the place, whether the plane stands upright, and which section of the element it is.
    pub cuts: Vec<(f64, bool, usize)>,
    pub zones: Vec<Zone>,
    /// What stands beside it is under it: it is not seen.
    pub dashed: bool,
    /// Places upwards with their heights in the building, metres.
    pub levels: Vec<(f64, f64)>,
    /// The steps of a flight along it and upwards, for the dimensions.
    pub steps: [Vec<(f64, f64, Option<String>)>; 2],
    /// The concrete over the bars: over stirrups (`true`) or over the others.
    pub cover: Vec<(bool, f64)>,
    /// The construction joints that go through it: the name and the ends.
    pub joints: Vec<(String, [P2; 2])>,
    /// What is cast into it.
    pub embeds: Vec<super::embeds::Cast>,
}

/// To five millimetres: how near elements are to be drawn once.
fn near(x: f64) -> i64 {
    ((x + 0.123) / 5.0).round() as i64
}

impl View {
    /// A text that is the same for views that look alike. `ends`: which way the ends of the bars are bent makes a difference; the
    /// feet of a column may look anywhere.
    pub fn alike(&self, ends: bool) -> String {
        let p = |p: &P2| format!("{},{};", near(p[0]), near(p[1]));
        let mut out = format!("{:?}|", self.what);
        self.outline.iter().for_each(|l| out += &(l.iter().map(p).collect::<String>() + "/"));
        // a stirrup by its box: which corner its hooks are at is nobody's care
        let lines = |b: &Bars| {
            let one = |l: &Drawn| -> String {
                let straight = l.points.windows(2).max_by(|a, b| long(a).total_cmp(&long(b)));
                match straight {
                    // how far it goes, to the end of the bend at its foot, whether that is seen from the side or from the front
                    Some(w) if !ends && len(sub(l.points[0], l.points[l.points.len() - 1])) > 0.5 * long(&l.points) => {
                        let (a, l1) = (w[0], len(sub(w[1], w[0])).max(1e-9));
                        let d = [(w[1][0] - a[0]) / l1, (w[1][1] - a[1]) / l1];
                        let (lo, hi) = l.points.iter().map(|q| (q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]).fold((0.0f64, l1), |s, t| (s.0.min(t), s.1.max(t)));
                        let mut e = [lo, hi].map(|t| [a[0] + d[0] * t, a[1] + d[1] * t]);
                        e.sort_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
                        e.iter().map(p).collect()
                    }
                    _ if l.points.len() > 4 => { let mut b = NOTHING; l.points.iter().for_each(|p| grow(&mut b, *p)); p(&[b[0], b[1]]) + &p(&[b[2], b[3]]) }
                    _ => l.points.iter().map(p).collect(),
                }
            };
            let mut out: Vec<String> = b.lines.iter().map(one).collect();
            out.sort();
            if !ends {
                out.dedup();
            }
            out.join("/")
        };
        let mut bars: Vec<String> = self.bars.iter().map(|b| format!("{} {} {:?} {}", b.pos, b.count, b.step.map(near), lines(b))).collect();
        bars.sort();
        let mut embeds: Vec<String> = self.embeds.iter().map(|e| format!("{} {}|", e.mark, p(&e.middle()))).collect();
        embeds.sort();
        out += &embeds.concat();
        self.joints.iter().for_each(|(name, l)| out += &format!("{name}{}|", l.iter().map(p).collect::<String>()));
        out + &bars.join("|")
    }

    fn size(&self) -> Box4 {
        let mut b = NOTHING;
        self.outline.iter().flatten().for_each(|p| grow(&mut b, *p));
        b
    }
}

/// `Ø12`; a diameter that is not whole keeps its tenths.
pub(crate) fn diameter(mm: f64, lang: &str) -> String {
    let t = if (mm - mm.round()).abs() < 0.05 { format!("{mm:.0}") } else { format!("{mm:.1}") };
    format!("Ø{}", if lang == "ru" { t.replace('.', ",") } else { t })
}

/// Places of a chain of dimensions, those that are too near to one another once.
fn ladder(mut v: Vec<f64>, least: f64) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    let last = v.last().copied();
    let mut out: Vec<f64> = Vec::new();
    for x in v {
        if out.last().is_none_or(|o| x - o > least) {
            out.push(x);
        }
    }
    // the far end always stays
    if let (Some(l), Some(o)) = (last, out.last_mut()) {
        *o = l;
    }
    out
}

/// A construction joint: a line of long strokes that goes a little out of the concrete, and its name at the end of it.
pub(crate) fn joint(s: &mut Sheet, taken: &mut Taken, ends: &[P2; 2], name: &str, lang: &str) {
    let k = s.k;
    let out = mul(unit(sub(ends[1], ends[0])), 4.0 * k);
    let (p, q) = (sub(ends[0], out), add(ends[1], out));
    s.strokes(WALL, p, q, 6.0, 2.0);
    // words that it goes through are harder to read than those over a thin line
    taken.lines.extend([(p, q); 5]);
    let name = super::forms::joint_name(name, lang);
    let cap = 2.5 * k;
    let spots: Vec<P2> = [0.97, 0.03, 0.9, 0.1, 0.8, 0.2, 0.7, 0.3, 0.6, 0.4, 0.5].iter().map(|t| add(p, mul(sub(q, p), *t))).collect();
    match taken.led_from(&spots, crate::font::text_width(&name, cap), cap, 0.0, k) {
        Some((path, mid)) => {
            s.line(MARKS, path[0], path[1]);
            s.line(MARKS, path[1], path[2]);
            s.text(MARKS, mid, cap, &name, true);
        }
        None => taken.crowd += UNSAID,
    }
}

/// A bar without its words is as bad as so many lines through words.
const UNSAID: usize = 20;

struct Words {
    step: &'static str,
    pieces: &'static str,
}

fn words(lang: &str) -> Words {
    match lang {
        "ru" => Words { step: "шаг", pieces: "шт." },
        "zh" => Words { step: "间距", pieces: "根" },
        "es" => Words { step: "@", pieces: "pzas" },
        "th" => Words { step: "ระยะ", pieces: "เส้น" },
        _ => Words { step: "step", pieces: "pcs" },
    }
}

/// Draws the view with its origin at the origin of the sheet. `first`: the number of the first section of this element. Tells how
/// crowded it is: how many lines go through what is written, and more for each bar that nothing could be written at.
pub(crate) fn draw(s: &mut Sheet, v: &View, lang: &str, first: usize) -> usize {
    let k = s.k;
    let b = v.size();
    let mut taken = Taken::default();
    // ---- the concrete, and what stands beside it
    for (p, q) in &v.beside {
        if v.dashed { s.dashed(FLOOR, *p, *q) } else { s.line(FLOOR, *p, *q) }
        taken.lines.push((*p, *q));
    }
    for l in &v.outline {
        s.outline(WALL, l);
        taken.shape(&vec![l.clone()]);
    }
    // ---- the bars
    let mark = 0.35 * k;
    for bars in &v.bars {
        for l in &bars.lines {
            s.said = l.guids.iter().map(|g| format!("bar:{g}")).collect();
            if l.dot {
                let r = (bars.diameter / 2.0).max(0.5 * k);
                s.filled(BAR, &vec![ring(l.points[0], r)]);
                let c = l.points[0];
                taken.lines.extend([([c[0] - r, c[1]], [c[0] + r, c[1]]), ([c[0], c[1] - r], [c[0], c[1] + r])]);
            } else {
                s.path(BAR, &l.points);
                taken.lines.extend(l.points.windows(2).map(|w| (w[0], w[1])));
            }
            s.said.clear();
        }
        if let Some([p, q]) = bars.across {
            s.line(FLOOR, p, q);
            taken.lines.push((p, q));
            // strokes at the first and at the last bar
            for e in [p, q] {
                s.line(FLOOR, [e[0] - 1.2 * mark, e[1] - 1.2 * mark], [e[0] + 1.2 * mark, e[1] + 1.2 * mark]);
            }
        }
    }
    // ---- the dimensions: below and on the left
    let front = v.what == What::Front;
    let upright = front && !v.zones.is_empty() && v.cuts.iter().any(|c| !c.1);
    for level in [true, false] {
        let (i, j) = if level { (0, 1) } else { (1, 0) };
        let mut line = b[j] - 9.0 * k;
        let mut from = b[j];
        // what stands out below or beside the outline
        let out = v.beside.iter().flat_map(|(p, q)| [p[j], q[j]]).chain(v.bars.iter().flat_map(|x| x.lines.iter().flat_map(|l| l.points.iter().map(|p| p[j])))).fold(b[j], f64::min);
        line = line.min(out - 4.0 * k);
        // the numbers of the sections stand between
        if v.cuts.iter().any(|c| c.1 == level) {
            line = line.min(b[j] - 16.0 * k);
        }
        if front && upright != level && !v.zones.is_empty() {
            let (lo, hi) = (b[i], b[i + 2]);
            let zones: Vec<&Zone> = v.zones.iter().filter(|z| z.n > 1 && z.from > lo - 1.0 && z.from + z.step * (z.n - 1) as f64 <= hi + 1.0).collect();
            let mut at = lo;
            let mut all: Vec<(f64, f64, Option<String>)> = Vec::new();
            for z in &zones {
                let end = z.from + z.step * (z.n - 1) as f64;
                if z.from - at > 2.0 {
                    all.push((at, z.from, None));
                }
                let says = match z.of {
                    Some((lo, hi)) => format!("{}×({lo:.0}…{hi:.0})={:.0}", z.n - 1, end - z.from),
                    None => format!("{}×{:.0}={:.0}", z.n - 1, z.step, end - z.from),
                };
                all.push((z.from, end, (z.n > 2).then_some(says)));
                at = end;
            }
            if !zones.is_empty() && hi - at > 2.0 {
                all.push((at, hi, None));
            }
            numbers(s, level, &all, from, line);
            if !zones.is_empty() {
                band(&mut taken, level, lo, hi, line, k);
                from = line;
                line -= 8.0 * k;
            }
        }
        let joints = v.joints.iter().filter(|(_, l)| (l[0][i] - l[1][i]).abs() < 5.0).map(|(_, l)| l[0][i]);
        let stops = ladder(v.outline.iter().flatten().map(|p| p[i]).chain(joints).collect(), 0.8 * k);
        if !v.steps[i].is_empty() {
            numbers(s, level, &v.steps[i], from, line);
            band(&mut taken, level, b[i], b[i + 2], line, k);
            from = line;
            line -= 8.0 * k;
        } else if stops.len() > 2 && stops.len() <= 14 {
            chain(s, level, &stops, from, line);
            band(&mut taken, level, b[i], b[i + 2], line, k);
            from = line;
            line -= 8.0 * k;
        }
        s.dim(level, b[i], b[i + 2], from, line, 0, 0.0);
        band(&mut taken, level, b[i], b[i + 2], line, k);
    }
    // ---- where it is cut
    for (at, stands, nth) in &v.cuts {
        cut(s, &mut taken, &b, *at, *stands, &(first + nth).to_string(), 0.0);
    }
    for (name, ends) in &v.joints {
        joint(s, &mut taken, ends, name, lang);
    }
    super::embeds::draw(s, &mut taken, &v.embeds);
    // ---- the heights of its lower and its upper face, at the right
    for (y, z) in &v.levels {
        let t = level_text(*z, lang);
        let w = crate::font::text_width(&t, 2.5 * k);
        // beside what stands there
        let right = v.beside.iter().flat_map(|(p, q)| [p[0], q[0]]).chain(v.bars.iter().flat_map(|x| x.lines.iter().flat_map(|l| l.points.iter().map(|p| p[0])))).fold(b[2], f64::max);
        // a section is numbered there as well
        let cut = v.cuts.iter().any(|c| !c.1 && c.0 > y - 4.0 * k && c.0 < y + 9.0 * k);
        let x = right + if cut { 13.0 } else { 4.0 } * k;
        s.line(DIMS, [b[2] + 1.0 * k, *y], [x + w + 3.0 * k, *y]);
        for side in [-1.0, 1.0] {
            s.line(DIMS, [x, *y], [x + side * 1.5 * k, y + 1.5 * k]);
        }
        s.line(DIMS, [x, *y], [x, y + 3.6 * k]);
        s.line(DIMS, [x, y + 3.6 * k], [x + w + 3.0 * k, y + 3.6 * k]);
        s.text(DIMS, [x + 1.5 * k, y + 4.2 * k], 2.5 * k, &t, false);
        taken.words.push([b[2], y - 0.5 * k, x + w + 3.0 * k, y + 7.4 * k]);
    }
    // ---- how far a row begins from the nearest edge
    if !matches!(v.what, What::Section(_) | What::Along(..)) && v.zones.is_empty() {
        for bars in &v.bars {
            let Some((p, q)) = bound(bars, &v.outline) else { continue };
            s.line(FLOOR, p, q);
            taken.lines.push((p, q));
            let far = len(sub(q, p));
            let t = format!("{far:.0}");
            let (w, h) = (crate::font::text_width(&t, 2.0 * k), 2.0 * k);
            let mid = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
            let level = (q[1] - p[1]).abs() < (q[0] - p[0]).abs();
            s.line(FLOOR, [q[0] - 1.2 * mark, q[1] - 1.2 * mark], [q[0] + 1.2 * mark, q[1] + 1.2 * mark]);
            let near = if level { vec![[mid[0], mid[1] + 0.6 * k + h / 2.0], [mid[0], mid[1] - 0.6 * k - h / 2.0]] } else { vec![[mid[0] - 0.6 * k - w / 2.0, mid[1]], [mid[0] + 0.6 * k + w / 2.0, mid[1]]] };
            let out = if level { [q[0] + (q[0] - p[0]).signum() * (w / 2.0 + 0.8 * k), q[1]] } else { [q[0], q[1] + (q[1] - p[1]).signum() * (h / 2.0 + 0.8 * k)] };
            if let Some((cost, c)) = taken.look(near.into_iter().chain([out]), w, h, 0.2 * k) {
                if cost < super::place::OVER_WORDS {
                    taken.words.push([c[0] - w / 2.0, c[1] - h / 2.0, c[0] + w / 2.0, c[1] + h / 2.0]);
                    s.text(DIMS, c, h, &t, true);
                }
            }
        }
    }
    // ---- what is written at the bars, the rows with the most first
    let w = words(lang);
    let section = matches!(v.what, What::Section(_));
    for bars in &v.bars {
        for (at, step, count) in &bars.say {
            let size = format!("{} {}", diameter(bars.diameter, lang), bars.steel);
            let over = match count {
                Some(n) if section => format!("{}   {n}{size}", bars.pos),
                _ => format!("{}   {size}", bars.pos),
            };
            let over = over.trim_end().to_string();
            let twice = if bars.layers > 1 { format!("{}×", bars.layers) } else { String::new() };
            let far = |d: &f64| bars.steps.map_or_else(|| format!("{d:.0}"), |(lo, hi)| format!("{lo:.0}…{hi:.0}"));
            let under = match (step, count) {
                (Some(d), Some(n)) => format!("{} {}, {twice}{n} {}", w.step, far(d), w.pieces),
                (Some(d), None) => format!("{} {}", w.step, far(d)),
                (None, Some(n)) if !section && *n * bars.layers > 1 => format!("{twice}{n} {}", w.pieces),
                _ => String::new(),
            };
            let cap = 2.5 * k;
            let wide = crate::font::text_width(&over, cap).max(crate::font::text_width(&under, cap));
            let below = if under.is_empty() { 0.0 } else { cap };
            // from the line that says where the row goes, beside the bar
            let tries: Vec<P2> = places(bars, *at).collect();
            let Some((path, mid)) = taken.led_from(&tries, wide, cap, below, k) else {
                taken.crowd += UNSAID;
                continue;
            };
            s.line(MARKS, path[0], path[1]);
            s.line(MARKS, path[1], path[2]);
            s.filled(MARKS, &vec![ring(path[0], 0.35 * k)]);
            s.text(MARKS, mid, cap, &over, true);
            if !under.is_empty() {
                s.text(MARKS, [mid[0], path[1][1] - 0.9 * k - cap / 2.0], cap, &under, true);
            }
        }
    }
    taken.crowd
}

/// The two strokes of a section with its number, before and behind what is cut. `stands`: the plane goes up the sheet.
/// `look`: which way one looks at it, up the axis or down; nothing where it looks the same from both sides.
pub(crate) fn cut(s: &mut Sheet, taken: &mut Taken, b: &Box4, at: f64, stands: bool, t: &str, look: f64) {
    let k = s.k;
    for (n, side) in [(0, -1.0), (1, 1.0)] {
        let edge = if stands { [b[1], b[3]][n] } else { [b[0], b[2]][n] };
        let (p, q) = (edge + side * 3.0 * k, edge + side * 9.0 * k);
        let r = crate::font::text_width(t, 3.5 * k) / 2.0;
        let (a, c, w) = if stands { ([at, p], [at, q], [at + r + 1.2 * k, (p + q) / 2.0]) } else { ([p, at], [q, at], [(p + q) / 2.0 - if look == 0.0 { 0.0 } else { side * k }, at + 2.8 * k]) };
        // below and on the left the dimensions stand: there the stroke goes over them
        s.line_of(MARKS, a, c, 70);
        if look != 0.0 {
            // an arrow at the outer end of the stroke, away from the number
            let (o, way) = (c, look * k);
            let p = |far: f64, wide: f64| if stands { [o[0] + far * way, o[1] - side * wide * k] } else { [o[0] - side * wide * k, o[1] + far * way] };
            s.line(MARKS, p(0.0, 0.0), p(6.0, 0.0));
            for w in [-0.8, 0.8] {
                s.line(MARKS, p(6.0, 0.0), p(3.5, w));
            }
            taken.lines.push((p(0.0, 0.0), p(6.0, 0.0)));
        }
        s.text(MARKS, w, 3.5 * k, t, true);
        taken.words.push([w[0] - r, w[1] - 1.8 * k, w[0] + r, w[1] + 1.8 * k]);
        taken.lines.push((a, c));
    }
}

/// Where a leader may begin: at the place that was named, and elsewhere along the bar.
fn places(b: &Bars, at: P2) -> impl Iterator<Item = P2> + '_ {
    let line = b.lines.iter().filter(|l| !l.dot).max_by(|p, q| long(&p.points).total_cmp(&long(&q.points)));
    let more = line.into_iter().flat_map(|l| {
        let w = l.points.windows(2).max_by(|p, q| len(sub(p[1], p[0])).total_cmp(&len(sub(q[1], q[0])))).map(|w| (w[0], w[1]));
        w.into_iter().flat_map(|(p, q)| [0.35, 0.65, 0.2, 0.8, 0.05, 0.95].map(|t| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]))
    });
    std::iter::once(at).chain(more).chain(b.lines.iter().filter(|l| l.dot).map(|l| l.points[0]))
}

fn long(l: &[P2]) -> f64 {
    l.windows(2).map(|w| len(sub(w[1], w[0]))).sum()
}

/// From the first bar of a row, or from a bar that is alone, across it to the nearest edge of the concrete.
fn bound(b: &Bars, outline: &[Vec<P2>]) -> Option<(P2, P2)> {
    let l = &b.lines.iter().find(|l| !l.dot)?.points;
    let w = l.windows(2).max_by(|a, b| long(a).total_cmp(&long(b)))?;
    let along = unit(sub(w[1], w[0]));
    let off = [-along[1], along[0]];
    let (first, last) = match b.across { Some([p, q]) => (p, q), None => { let m = [(w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0]; (m, m) } };
    // away from the row at both ends
    let way = if b.across.is_some() { unit(sub(last, first)) } else { off };
    let hit = |p: P2, d: P2| {
        let mut best = f64::INFINITY;
        for l in outline {
            for i in 0..l.len() {
                let (a, c) = (l[i], l[(i + 1) % l.len()]);
                let e = sub(c, a);
                let det = d[0] * e[1] - d[1] * e[0];
                if det.abs() < 1e-9 {
                    continue;
                }
                let t = ((a[0] - p[0]) * e[1] - (a[1] - p[1]) * e[0]) / det;
                let u = ((a[0] - p[0]) * d[1] - (a[1] - p[1]) * d[0]) / det;
                if t > 0.5 && (0.0..=1.0).contains(&u) {
                    best = best.min(t);
                }
            }
        }
        best
    };
    let back = [-way[0], -way[1]];
    let (a, z) = (hit(first, back), hit(last, way));
    let (p, d, far) = if a <= z { (first, back, a) } else { (last, way, z) };
    (far < 1500.0).then(|| (p, [p[0] + d[0] * far, p[1] + d[1] * far]))
}

/// `+3,100`, as heights are written on drawings.
fn level_text(z: f64, lang: &str) -> String {
    let z = (z * 1000.0).round() / 1000.0;
    let t = if z.abs() < 0.0005 { "0.000".into() } else { format!("{z:+.3}") };
    if lang == "ru" { t.replace('.', ",") } else { t }
}

fn ring(c: P2, r: f64) -> Vec<P2> {
    (0..12).map(|i| { let a = f64::from(i) * std::f64::consts::PI / 6.0; let (sn, cs) = crate::exact::sin_cos(a); [c[0] + r * cs, c[1] + r * sn] }).collect()
}

/// The strip that a row of dimensions takes.
fn band(taken: &mut Taken, level: bool, a: f64, b: f64, line: f64, k: f64) {
    taken.words.push(if level { [a, line - 1.5 * k, b, line + 7.0 * k] } else { [line - 7.0 * k, a, line + 1.5 * k, b] });
}

/// How high each number of a row of dimensions stands: one whose stretch is too short for it is lifted over those that are there
/// already. Whether it has words of its own, and whether it has a free place at all.
fn lifted(all: &[(f64, f64, Option<String>)], k: f64) -> Vec<(usize, bool, bool)> {
    let wide = |t: &str| crate::font::text_width(t, 2.5 * k) + 0.8 * k;
    // where the numbers of each height end
    let mut ends = [f64::NEG_INFINITY; 4];
    let each = all.iter().map(|(a, b, says)| {
        let plain = format!("{:.0}", b - a);
        // words of its own only where they go in
        let says = says.as_ref().filter(|t| wide(t) <= b - a);
        let w = wide(says.map_or(plain.as_str(), String::as_str));
        let mid = (a + b) / 2.0;
        let free = if w <= b - a { Some(0) } else { (1..ends.len()).find(|i| ends[*i] <= mid - w / 2.0) };
        let lift = free.unwrap_or(1);
        ends[lift] = mid + w / 2.0;
        (lift, says.is_some(), free.is_some())
    });
    each.collect()
}

/// How many rows of numbers stand over the first one; nothing when there are too many numbers for their room.
pub(crate) fn lifts(all: &[(f64, f64, Option<String>)], k: f64) -> Option<usize> {
    let l = lifted(all, k);
    l.iter().all(|l| l.2).then(|| l.iter().map(|l| l.0).max().unwrap_or(0))
}

/// Dimensions in a row.
pub(crate) fn numbers(s: &mut Sheet, level: bool, all: &[(f64, f64, Option<String>)], from: f64, line: f64) {
    for ((a, b, says), (lift, own, _)) in all.iter().zip(lifted(all, s.k)) {
        match says.as_ref().filter(|_| own) {
            Some(t) => s.dim_says(level, *a, *b, from, line, t),
            None => s.dim(level, *a, *b, from, line, lift, 0.0),
        }
    }
}

fn chain(s: &mut Sheet, level: bool, stops: &[f64], from: f64, line: f64) {
    let all: Vec<(f64, f64, Option<String>)> = stops.windows(2).map(|w| (w[0], w[1], None)).collect();
    numbers(s, level, &all, from, line);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(feet: Vec<Vec<P2>>) -> View {
        let lines = feet.into_iter().map(|points| Drawn { points, guids: Vec::new(), dot: false }).collect();
        let bars = Bars { pos: "1".into(), diameter: 16.0, steel: "A500".into(), count: 2, layers: 1, step: None, steps: None, lines, across: None, say: Vec::new() };
        View {
            what: What::Front, outline: vec![vec![[0.0, 0.0], [300.0, 0.0], [300.0, 3000.0], [0.0, 3000.0]]], beside: Vec::new(), bars: vec![bars], cuts: Vec::new(), zones: Vec::new(), dashed: false,
            levels: Vec::new(), steps: Default::default(), cover: Vec::new(), joints: Vec::new(), embeds: Vec::new(),
        }
    }

    /// The bars of two columns stand alike, and the feet of one look to the side and those of the other to the front: seen from
    /// the side the bend takes the end of the straight part away, seen from the front it does not.
    #[test]
    fn columns_are_alike_whatever_way_the_feet_of_their_bars_look() {
        let side = |x: f64, to: f64| vec![[x, 3200.0], [x, -485.0], [x + to * 0.05, -503.0], [x + to * 0.17, -515.0], [x + to * 0.35, -520.0], [x + to, -520.0]];
        let front = |x: f64| vec![[x, 3200.0], [x, -520.0]];
        let (a, b) = (column(vec![side(40.0, 200.0), side(260.0, -200.0)]), column(vec![front(40.0), front(260.0)]));
        assert_eq!(a.alike(false), b.alike(false));
        // a bar that goes less far down is another column
        let short = column(vec![vec![[40.0, 3200.0], [40.0, -420.0]], vec![[260.0, 3200.0], [260.0, -420.0]]]);
        assert_ne!(a.alike(false), short.alike(false));
        assert_ne!(a.alike(true), b.alike(true));
    }
}
