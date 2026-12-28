// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! What is wrong with a finished sheet, found in the drawing itself and not in what the program meant to draw: a word on a
//! word or outside the frame, a view with nothing in it, a room without a name or an area, an opening without a mark or a
//! size, a reference to a sheet that is not there, an empty graph of the title block.
//!
//! A sheet of this program remembers what it has to show. Of any other sheet with a frame (SIKKATU draws its own) the words
//! are looked at, and its title block when it stands where the standard puts it.

use std::collections::{HashMap, HashSet};

use acadrust::entities::EntityType;
use acadrust::xdata::XDataValue;
use acadrust::CadDocument;
use serde_json::{json, Value as J};

use super::form::{self, Paper};
use super::pen::{FRAME, MARKS, ROOMS, TABLE, TITLE};
use super::place::{Box4, P2};
use crate::scene::Prim;

/// How far a word may lie over the edge of another one, in its height: the letters have air above and below.
const AIR: f64 = 0.12;

/// A row of letters as it lies on the sheet.
pub(super) struct Word<'a> {
    pub text: &'a str,
    pub h: &'a str,
    layer: &'a str,
    corners: [P2; 4],
    pub cap: f64,
}

impl Word<'_> {
    pub fn middle(&self) -> P2 {
        let c = &self.corners;
        [(c[0][0] + c[2][0]) / 2.0, (c[0][1] + c[2][1]) / 2.0]
    }

    fn bounds(&self) -> Box4 {
        let of = |k: usize, f: fn(f64, f64) -> f64, from: f64| self.corners.iter().map(|c| c[k]).fold(from, f);
        [of(0, f64::min, f64::INFINITY), of(1, f64::min, f64::INFINITY), of(0, f64::max, f64::NEG_INFINITY), of(1, f64::max, f64::NEG_INFINITY)]
    }

    /// Whether two words lie on each other, by more than the air round their letters.
    fn on(&self, o: &Word) -> bool {
        // two boxes are apart when they are along a side of one of them
        let apart = |a: &Word, b: &Word| {
            [(0, 1), (1, 2)].iter().any(|&(i, j)| {
                let (p, q) = (a.corners[i], a.corners[j]);
                let l = ((q[0] - p[0]) * (q[0] - p[0]) + (q[1] - p[1]) * (q[1] - p[1])).sqrt().max(1e-9);
                let d = [(q[0] - p[0]) / l, (q[1] - p[1]) / l];
                let span = |w: &Word| w.corners.iter().map(|c| c[0] * d[0] + c[1] * d[1]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)));
                let ((a0, a1), (b0, b1)) = (span(a), span(b));
                let air = AIR * a.cap.min(b.cap);
                a1 - air <= b0 || b1 - air <= a0
            })
        };
        !apart(self, o) && !apart(o, self)
    }
}

pub(super) fn words(prims: &[Prim]) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    for p in prims {
        let Prim::Text { p, s, h, rot, w, meta } = p else { continue };
        if s.trim().is_empty() {
            continue;
        }
        let wide = w.filter(|w| w.is_finite() && *w > 0.0).unwrap_or_else(|| crate::font::text_width(s, *h));
        let a = rot.to_radians();
        let (sn, cs) = crate::exact::sin_cos(a);
        let at = |u: f64, v: f64| [p[0] + u * cs - v * sn, p[1] + u * sn + v * cs];
        out.push(Word { text: s, h: &meta.h, layer: &meta.l, corners: [at(0.0, 0.0), at(wide, 0.0), at(wide, *h), at(0.0, *h)], cap: *h });
    }
    out
}

/// The paper of a sheet, its scale and the place of its lower left corner.
pub(crate) struct Stand {
    pub paper: Paper,
    pub k: f64,
    pub corner: P2,
}

impl Stand {
    /// By the memory of the sheet, or by the largest frame on it that is the frame of a known paper at some scale.
    pub fn of(doc: &CadDocument, about: Option<&J>) -> Option<Stand> {
        if let Some(a) = about {
            let n = |i: usize| a["paper_at"][i].as_f64();
            return Some(Stand { paper: Paper::of(a["paper"].as_str()?)?, k: a["scale"].as_f64()?, corner: [n(0)?, n(1)?] });
        }
        let mut best: Option<Stand> = None;
        for e in doc.entities_in_block("*Model_Space") {
            let EntityType::LwPolyline(l) = e else { continue };
            if !l.is_closed || l.vertices.len() != 4 || !l.common.layer.eq_ignore_ascii_case(FRAME) {
                continue;
            }
            let b = e.as_entity().bounding_box();
            let (w, h) = (b.max.x - b.min.x, b.max.y - b.min.y);
            for name in ["A4", "A3", "A2", "A1", "A0"] {
                let Some(p) = Paper::of(name) else { continue };
                for size in [p.size, [p.size[1], p.size[0]]] {
                    let paper = Paper { name: name.into(), size };
                    let f = paper.frame();
                    let k = w / (f[2] - f[0]);
                    let larger = best.as_ref().is_none_or(|s| s.k * s.paper.size[0] < k * size[0]);
                    if k > 0.0 && (h / (f[3] - f[1]) / k - 1.0).abs() < 0.004 && larger {
                        best = Some(Stand { corner: [b.min.x - f[0] * k, b.min.y - f[1] * k], paper, k });
                    }
                }
            }
        }
        best
    }

    /// A box of the paper in the drawing.
    fn put(&self, b: &Box4) -> Box4 {
        [self.corner[0] + b[0] * self.k, self.corner[1] + b[1] * self.k, self.corner[0] + b[2] * self.k, self.corner[1] + b[3] * self.k]
    }
}

/// What stands in the lower right corner of a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Block {
    /// The title block of form 3.
    Three,
    /// Nothing: there is room for one.
    Empty,
    /// The title block of an office, or something else.
    Other,
}

impl Block {
    /// By the lines of the form: its upper edge and its left one, whatever program has drawn them.
    pub fn of(prims: &[Prim], stand: &Stand) -> Block {
        let (f, size) = (stand.paper.frame(), super::form::size("3"));
        let b = stand.put(&[f[2] - size[0], f[1], f[2], f[1] + size[1]]);
        let (k, mut top, mut left, mut inside) = (stand.k, Vec::new(), Vec::new(), false);
        let within = [b[0] + k, b[1] + k, b[2] - k, b[3] - k];
        let mut line = |p: P2, q: P2| {
            for (u, at, row) in [(0, b[3], &mut top), (1, b[0], &mut left)] {
                if (p[1 - u] - at).abs() < 0.5 * k && (q[1 - u] - at).abs() < 0.5 * k {
                    row.push([p[u].min(q[u]), p[u].max(q[u])]);
                }
            }
            inside |= crosses(p, q, &within);
        };
        for p in prims {
            match p {
                Prim::Line { p, .. } => line([p[0], p[1]], [p[3], p[4]]),
                Prim::Poly { p, closed, .. } => {
                    let c: Vec<P2> = p.chunks_exact(3).map(|c| [c[0], c[1]]).collect();
                    c.windows(2).for_each(|w| line(w[0], w[1]));
                    if let (true, Some(a), Some(z)) = (*closed, c.first(), c.last()) {
                        line(*z, *a);
                    }
                }
                _ => {}
            }
        }
        inside |= words(prims).iter().any(|w| holds(&within, &w.middle(), 0.0));
        let covers = |mut row: Vec<[f64; 2]>, lo: f64, hi: f64| -> bool {
            row.sort_by(|a, b| a[0].total_cmp(&b[0]));
            let mut to = lo;
            let gaps: f64 = row.iter().map(|r| { let gap = (r[0].min(hi) - to).max(0.0); to = to.max(r[1]); gap }).sum();
            gaps + (hi - to).max(0.0) < 0.1 * (hi - lo)
        };
        if covers(top, b[0], b[2]) && covers(left, b[1], b[3]) {
            Block::Three
        } else if inside {
            Block::Other
        } else {
            Block::Empty
        }
    }
}

/// Whether a line comes into a box.
fn crosses(p: P2, q: P2, b: &Box4) -> bool {
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for u in 0..2 {
        let d = q[u] - p[u];
        if d.abs() < 1e-9 {
            if p[u] < b[u] || p[u] > b[u + 2] {
                return false;
            }
            continue;
        }
        let (a, z) = ((b[u] - p[u]) / d, (b[u + 2] - p[u]) / d);
        lo = lo.max(a.min(z));
        hi = hi.min(a.max(z));
    }
    lo < hi
}

fn holds(b: &Box4, p: &P2, slack: f64) -> bool {
    p[0] >= b[0] - slack && p[0] <= b[2] + slack && p[1] >= b[1] - slack && p[1] <= b[3] + slack
}

/// The strings of the record of an entity that name elements: `guid:` and `also:`.
fn elements(e: &EntityType) -> Vec<&str> {
    let values = e.common().extended_data.get_record("SKT").map(|r| r.values.as_slice()).unwrap_or_default();
    values.iter().filter_map(|v| if let XDataValue::String(s) = v { s.strip_prefix("guid:").or_else(|| s.strip_prefix("also:")) } else { None }).collect()
}

/// The numbers of the sheets that a text sends the reader to.
fn sent_to(s: &str) -> Vec<u64> {
    let low = s.to_lowercase();
    let mut out = Vec::new();
    for key in ["лист ", "листе ", "листа ", "sheet ", "hoja ", "图 "] {
        for (i, _) in low.match_indices(key) {
            // a word of its own: not the end of another one
            if low[..i].chars().next_back().is_some_and(char::is_alphanumeric) {
                continue;
            }
            let digits: String = low[i + key.len()..].chars().skip_while(|c| *c == '№' || *c == ' ').take_while(char::is_ascii_digit).collect();
            out.extend(digits.parse::<u64>());
        }
    }
    out
}

/// The findings, the worst first: `{code, at, text?, other?, graph?, guid?, h?}`.
pub(crate) fn check(doc: &CadDocument) -> J {
    let memory = super::memory::recall(doc);
    let about = memory.as_ref().map(|m| &m.about);
    let scene = crate::scene_emit::build_scene_of(doc, doc.entities_in_block("*Model_Space"), crate::scene_emit::MAX_PRIMS);
    let words = words(&scene.prims);
    let Some(stand) = Stand::of(doc, about) else {
        return json!({"sheet": false, "problems": [{"code": "no_frame"}]});
    };
    let mut out: Vec<J> = Vec::new();
    let k = stand.k;
    let round = |p: P2| json!([(p[0] * 10.0).round() / 10.0, (p[1] * 10.0).round() / 10.0]);

    // ---- a word on a word
    let bounds: Vec<Box4> = words.iter().map(Word::bounds).collect();
    let mut order: Vec<usize> = (0..words.len()).collect();
    order.sort_by(|a, b| bounds[*a][0].total_cmp(&bounds[*b][0]));
    for (n, i) in order.iter().enumerate() {
        for j in order[n + 1..].iter().take_while(|j| bounds[**j][0] < bounds[*i][2]) {
            let (a, b) = (&words[*i], &words[*j]);
            if a.h != b.h && super::place::meet(&bounds[*i], &bounds[*j]) && a.on(b) {
                out.push(json!({"code": "word_on_word", "at": round(a.middle()), "text": a.text, "other": b.text, "h": a.h}));
            }
        }
    }

    // ---- outside the frame; the title block has words in the margin
    let frame = stand.put(&stand.paper.frame());
    let paper = stand.put(&[0.0, 0.0, stand.paper.size[0], stand.paper.size[1]]);
    for w in &words {
        let room = if w.layer.eq_ignore_ascii_case(TITLE) { &paper } else { &frame };
        if !w.corners.iter().all(|c| holds(room, c, 0.2 * k)) {
            out.push(json!({"code": "word_outside", "at": round(w.middle()), "text": w.text, "h": w.h}));
        }
    }

    // ---- what the sheet has to show
    if let Some(a) = about {
        let list = |key: &str| -> Vec<&str> { a["shows"][key].as_array().into_iter().flatten().filter_map(J::as_str).collect() };
        if a["lie"]["view"].is_array() && a["kind"] == "plan" {
            let v = [0, 1, 2, 3].map(|i| a["lie"]["view"][i].as_f64().unwrap_or(0.0));
            let drawn = |p: &Prim| {
                let m = crate::scene_emit::prim_meta(p);
                let b = crate::draw_ops::prim_bbox(p);
                ["WALL", "COL", "HATCH-CUT", "STAIR", "FLOOR"].contains(&m.l.as_str()) && holds(&v, &[(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0], 0.0)
            };
            if !scene.prims.iter().any(drawn) {
                out.push(json!({"code": "empty_view", "at": round([(v[0] + v[2]) / 2.0, (v[1] + v[3]) / 2.0])}));
            }
        }
        // the words that belong to a room or an opening
        let mut of: HashMap<&str, Vec<(&str, &str, P2)>> = HashMap::new();
        let mut table: HashSet<&str> = HashSet::new();
        for e in doc.entities_in_block("*Model_Space") {
            let EntityType::Text(t) = e else { continue };
            let layer = t.common.layer.as_str();
            if layer == TABLE {
                table.insert(t.value.as_str());
            } else if layer == ROOMS || layer == MARKS {
                for g in elements(e) {
                    of.entry(g).or_default().push((layer, t.value.as_str(), [t.insertion_point.x, t.insertion_point.y]));
                }
            }
        }
        let none = Vec::new();
        for g in list("rooms") {
            let said: Vec<&(&str, &str, P2)> = of.get(g).unwrap_or(&none).iter().filter(|w| w.0 == ROOMS).collect();
            let at = said.first().map(|w| w.2);
            let area = |t: &str| ["м²", "m²", "ตร.ม."].iter().any(|u| t.ends_with(u));
            if !said.iter().any(|w| area(w.1)) {
                out.push(json!({"code": "room_no_area", "guid": g, "at": at.map(round)}));
            }
            if !said.iter().any(|w| !area(w.1)) {
                out.push(json!({"code": "room_no_name", "guid": g, "at": at.map(round), "text": said.first().map(|w| w.1)}));
            }
        }
        for g in list("openings") {
            match of.get(g).unwrap_or(&none).iter().find(|w| w.0 == MARKS) {
                None => out.push(json!({"code": "opening_no_mark", "guid": g})),
                Some((_, mark, at)) => {
                    if let Some(m) = mark.split(", ").find(|m| !table.contains(m)) {
                        out.push(json!({"code": "opening_no_size", "guid": g, "at": round(*at), "text": m}));
                    }
                }
            }
        }
    }

    // ---- sheets that are not there
    let total = about.and_then(|a| a["total"].as_u64());
    for w in &words {
        for n in sent_to(w.text) {
            if total.is_some_and(|t| n == 0 || n > t) {
                out.push(json!({"code": "no_such_sheet", "at": round(w.middle()), "text": w.text, "sheet": n, "h": w.h}));
            }
        }
    }

    // ---- the title block
    let kind = match about.and_then(|a| a["form"].as_str()) {
        Some(k) => k,
        // a sheet of another program, looked at by itself
        None if about.is_none() && Block::of(&scene.prims, &stand) == Block::Other => "other",
        None => "3",
    };
    let one = total == Some(1) || about.is_some_and(|a| a["documents"] == true);
    let needed = |g: &str| !(g == "7" && one);
    let at = [(paper[2] - 100.0 * k), paper[1] + 30.0 * k];
    if kind == "other" {
        out.push(json!({"code": "other_block", "at": round(at)}));
    } else if kind == "own" {
        let block = doc.entities_in_block("*Model_Space").filter_map(|e| if let EntityType::Insert(i) = e { Some(i) } else { None }).find(|i| i.block_name.starts_with("STAMP_"));
        match block {
            None => out.push(json!({"code": "no_title_block", "at": round(at)})),
            Some(i) => {
                for (tag, graph, value) in super::own::written(i) {
                    if value.is_empty() && graph.as_deref().is_some_and(|g| ["1", "2", "3", "4", "6", "7", "9"].contains(&g) && needed(g)) {
                        out.push(json!({"code": "empty_graph", "graph": graph, "tag": tag, "at": round(at)}));
                    }
                }
            }
        }
    } else {
        let mut cells = form::wanted(kind, &stand.paper);
        cells.retain(|c| needed(&c.0));
        let filled = |b: &Box4| {
            let b = stand.put(b);
            words.iter().any(|w| w.layer.eq_ignore_ascii_case(TITLE) && holds(&b, &w.middle(), 0.0))
        };
        let empty: Vec<&(String, Box4)> = cells.iter().filter(|c| !filled(&c.1)).collect();
        // of a sheet of another program nothing is asked that it does not have at all
        if about.is_none() && empty.len() == cells.len() {
            out.push(json!({"code": "no_title_block", "at": round(at)}));
        } else {
            for (g, b) in empty {
                let b = stand.put(b);
                out.push(json!({"code": "empty_graph", "graph": g, "at": round([(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0])}));
            }
        }
    }
    json!({
        "sheet": true, "paper": stand.paper.name, "scale": k, "no": about.map(|a| a["no"].clone()), "total": total,
        "name": about.map(|a| a["name"].clone()), "own": about.is_some(), "problems": out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_is_sent_to_sheets_by_words_and_not_by_parts_of_words() {
        assert_eq!(sent_to("Узел 1 см. лист 7 и лист № 12"), [7, 12]);
        assert_eq!(sent_to("Section: see sheet 3"), [3]);
        assert!(sent_to("Листов 5").is_empty() && sent_to("полулист 4").is_empty() && sent_to("Лист").is_empty());
    }

    #[test]
    fn words_that_touch_do_not_lie_on_each_other() {
        let word = |x: f64, y: f64| Word { text: "a", h: "1", layer: "TEXT", corners: [[x, y], [x + 10.0, y], [x + 10.0, y + 2.5], [x, y + 2.5]], cap: 2.5 };
        assert!(!word(0.0, 0.0).on(&word(10.0, 0.0)) && !word(0.0, 0.0).on(&word(0.0, 2.3)));
        assert!(word(0.0, 0.0).on(&word(9.0, 1.0)));
    }
}
