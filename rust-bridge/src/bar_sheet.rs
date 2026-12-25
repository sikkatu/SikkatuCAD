// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The schedules of the reinforcement as a drawing: bent bars with their sketches, the steel of each element by class and
//! diameter, the positions of each element, and how the bars are cut. The columns are those of ГОСТ 21.501-2018 (forms 5 and 6)
//! and of ГОСТ Р 21.101-2026 (form 7); everything is in millimetres of the paper.
use std::collections::BTreeMap;

use serde_json::{json, Value as J};

use crate::plan_sheet::{P2, Sheet};

const TABLE: &str = "TABLE";
const BAR: &str = "REBAR";
const CAP: f64 = 2.5;
const ROW: f64 = 8.0;
/// A table goes on beside itself where it gets higher than this.
const HIGH: f64 = 250.0;
const GAP: f64 = 15.0;
/// A bar that is sold is drawn so long.
const STOCK: f64 = 120.0;

const WORDS: &[(&str, [&str; 4])] = &[
    ("details", ["Bent bars", "Ведомость деталей", "钢筋大样表", "Varillas dobladas"]),
    ("steel", ["Steel by elements, kg", "Ведомость расхода стали, кг", "构件用钢量表，千克", "Acero por elemento, kg"]),
    ("spec", ["Bars of the elements", "Спецификация", "构件钢筋表", "Varillas de los elementos"]),
    ("cut", ["How to cut the bars", "Раскрой стержней", "下料表", "Corte de las varillas"]),
    ("pos", ["Pos.", "Поз.", "编号", "Pos."]),
    ("sketch", ["Sketch", "Эскиз", "简图", "Croquis"]),
    ("element", ["Element", "Марка элемента", "构件", "Elemento"]),
    ("class", ["Steel of class", "Арматура класса", "钢筋级别", "Acero de clase"]),
    ("sum", ["Together", "Итого", "小计", "Subtotal"]),
    ("all", ["All", "Всего", "合计", "Total"]),
    ("standard", ["Standard", "Обозначение", "标准", "Norma"]),
    ("name", ["Name", "Наименование", "名称", "Nombre"]),
    ("count", ["Count", "Кол.", "数量", "Cant."]),
    ("each", ["One, kg", "Масса ед., кг", "单重，千克", "Unidad, kg"]),
    ("note", ["Note", "Примечание", "备注", "Nota"]),
    ("size", ["Bar", "Стержень", "钢筋", "Varilla"]),
    ("times", ["Bars", "Прутков", "根数", "Barras"]),
    ("how", ["What to cut out of one", "Что отрезать от одного", "每根切割", "Qué cortar de cada una"]),
    ("rest", ["Rest, mm", "Остаток, мм", "余料，毫米", "Resto, mm"]),
];

fn word(lang: &str, key: &str) -> &'static str {
    let i = match lang { "ru" => 1, "zh" => 2, "es" => 3, _ => 0 };
    WORDS.iter().find(|w| w.0 == key).map_or("", |w| w.1[i])
}

fn decimal(x: f64, digits: usize, lang: &str) -> String {
    let s = format!("{x:.digits$}");
    if lang == "ru" { s.replace('.', ",") } else { s }
}

fn text(v: &J) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn list(v: &J) -> &[J] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// `Ø12`; a diameter that is not whole keeps its tenths.
fn size(d: f64, lang: &str) -> String {
    let mm = d * 1000.0;
    format!("Ø{}", if (mm - mm.round()).abs() < 0.05 { format!("{mm:.0}") } else { decimal(mm, 1, lang) })
}

/// Tables that stand side by side, from left to right.
struct Pen {
    s: Sheet,
    x: f64,
    lang: &'static str,
}

impl Pen {
    fn words(&mut self, p: P2, w: f64, high: f64, t: &str, mid: bool) {
        if t.is_empty() {
            return;
        }
        // letters that do not fit are made lower, not cut off
        let wide = crate::font::text_width(t, CAP);
        let cap = if wide > w - 2.0 { (CAP * (w - 2.0) / wide).max(1.2) } else { CAP };
        let x = if mid { p[0] + (w - crate::font::text_width(t, cap)) / 2.0 } else { p[0] + 1.0 };
        self.s.text(TABLE, [x, p[1] - high / 2.0 - cap / 2.0], cap, t, false);
    }

    fn boxed(&mut self, p: P2, w: f64, high: f64) {
        self.s.outline(TABLE, &[p, [p[0] + w, p[1]], [p[0] + w, p[1] - high], [p[0], p[1] - high]]);
    }

    /// A table: its columns with their widths, then rows of cells; `draw` puts something else than letters into a cell.
    fn table(&mut self, title: &str, head: &[(&str, f64)], rows: &[Vec<String>], high: f64, mut draw: impl FnMut(&mut Pen, usize, usize, P2, f64) -> bool) {
        let wide: f64 = head.iter().map(|h| h.1).sum();
        let most = ((HIGH - 1.5 * ROW) / high).floor().max(1.0) as usize;
        for (part, chunk) in rows.chunks(most).enumerate() {
            let (left, top) = (self.x, 0.0);
            self.s.text(TABLE, [left, top + 3.0], 3.5, &if part == 0 { title.to_string() } else { format!("{title} ({})", part + 1) }, false);
            let mut x = left;
            for (name, w) in head {
                self.boxed([x, top], *w, 1.5 * ROW);
                self.words([x, top], *w, 1.5 * ROW, name, true);
                x += w;
            }
            for (i, row) in chunk.iter().enumerate() {
                let y = top - 1.5 * ROW - high * i as f64;
                let mut x = left;
                for (c, (_, w)) in head.iter().enumerate() {
                    self.boxed([x, y], *w, high);
                    if !draw(self, part * most + i, c, [x, y], *w) {
                        let t = row.get(c).map_or("", String::as_str);
                        self.words([x, y], *w, high, t, c == 0 || t.chars().all(|c| !c.is_alphabetic()));
                    }
                    x += w;
                }
            }
            self.x += wide + GAP;
        }
    }

    /// The shape of a bar in a cell, with its sides.
    fn sketch(&mut self, bar: &J, p: P2, w: f64, high: f64) {
        let points: Vec<P2> = list(&bar["sketch"]).iter().map(|q| [q[0].as_f64().unwrap_or(0.0), q[1].as_f64().unwrap_or(0.0)]).collect();
        if points.len() < 2 {
            return;
        }
        let span = |k: usize| points.iter().map(|q| q[k]).fold((f64::INFINITY, f64::NEG_INFINITY), |s, x| (s.0.min(x), s.1.max(x)));
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        // room for the numbers beside the bar
        let k = ((w - 24.0) / (x1 - x0).max(0.05)).min((high - 9.0) / (y1 - y0).max(0.05));
        let mid = [p[0] + w / 2.0, p[1] - high / 2.0];
        let at = |q: P2| [mid[0] + (q[0] - (x0 + x1) / 2.0) * k, mid[1] + (q[1] - (y0 + y1) / 2.0) * k];
        let drawn: Vec<P2> = points.iter().map(|q| at(*q)).collect();
        for q in drawn.windows(2) {
            self.s.line(BAR, q[0], q[1]);
        }
        let sides: Vec<f64> = list(&bar["sides"]).iter().filter_map(J::as_f64).collect();
        if bar["form"] == "ring" {
            let d = sides.first().copied().unwrap_or(0.0) / std::f64::consts::PI;
            self.s.text(TABLE, mid, 2.0, &format!("Ø{d:.0}"), true);
            return;
        }
        for (q, l) in drawn.windows(2).zip(&sides) {
            let (a, b) = (q[0], q[1]);
            let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            // on the side that looks away from the middle of the bar
            let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
            let n = (vx * vx + vy * vy).sqrt().max(1e-9);
            let mut out = [-vy / n, vx / n];
            if (m[0] - mid[0]) * out[0] + (m[1] - mid[1]) * out[1] < -1e-6 || (out[1] < 0.0 && points.len() == 2) {
                out = [-out[0], -out[1]];
            }
            let t = format!("{l:.0}");
            let off = 0.8 + out[0].abs() * crate::font::text_width(&t, 2.0) / 2.0 + out[1].abs() * 1.0;
            self.s.text(TABLE, [m[0] + out[0] * off, m[1] + out[1] * off], 2.0, &t, true);
        }
    }

    /// The steel of each element: a column for each diameter under its class.
    fn steel(&mut self, v: &J) {
        let lang = self.lang;
        let mut kinds: BTreeMap<String, (String, Vec<i64>)> = BTreeMap::new();
        for k in list(&v["steel"]) {
            let of = kinds.entry(text(&k["steel"])).or_insert_with(|| (text(&k["standard"]), Vec::new()));
            of.1.push((k["diameter"].as_f64().unwrap_or(0.0) * 1e4).round() as i64);
        }
        let (first, col) = (45.0, 16.0);
        let high = ROW;
        let columns: usize = kinds.values().map(|k| k.1.len() + 1).sum();
        let left = self.x;
        self.s.text(TABLE, [left, 3.0], 3.5, word(lang, "steel"), false);
        self.boxed([left, 0.0], first, 3.0 * high);
        self.words([left, 0.0], first, 3.0 * high, word(lang, "element"), true);
        let mut x = left + first;
        for (class, (standard, ds)) in &kinds {
            let w = col * (ds.len() + 1) as f64;
            self.boxed([x, 0.0], w, high);
            self.words([x, 0.0], w, high, &format!("{} {class}", word(lang, "class")), true);
            self.boxed([x, -high], w, high);
            self.words([x, -high], w, high, standard, true);
            for (i, d) in ds.iter().enumerate() {
                self.boxed([x + col * i as f64, -2.0 * high], col, high);
                self.words([x + col * i as f64, -2.0 * high], col, high, &size(*d as f64 / 1e4, lang), true);
            }
            self.boxed([x + w - col, -2.0 * high], col, high);
            self.words([x + w - col, -2.0 * high], col, high, word(lang, "sum"), true);
            x += w;
        }
        self.boxed([x, 0.0], col, 3.0 * high);
        self.words([x, 0.0], col, 3.0 * high, word(lang, "all"), true);
        // the elements that are alike are one line, its mass that of one of them; the last line is all of the model
        let mut lines: Vec<(String, &[J], f64)> = list(&v["elements"]).iter().map(|e| (called(e), list(&e["by"]), e["mass"].as_f64().unwrap_or(0.0))).collect();
        lines.push((word(lang, "all").into(), list(&v["steel"]), v["mass"].as_f64().unwrap_or(0.0)));
        for (i, (name, by, all)) in lines.iter().enumerate() {
            let y = -high * (3 + i) as f64;
            self.boxed([left, y], first, high);
            self.words([left, y], first, high, name, false);
            let mut x = left + first;
            for (class, (_, ds)) in &kinds {
                let of = |d: i64| by.iter().filter(|k| k["steel"].as_str().unwrap_or("") == class && (k["diameter"].as_f64().unwrap_or(0.0) * 1e4).round() as i64 == d).filter_map(|k| k["mass"].as_f64()).sum::<f64>();
                let mut sum = 0.0;
                for d in ds {
                    let kg = of(*d);
                    sum += kg;
                    self.boxed([x, y], col, high);
                    self.words([x, y], col, high, &if kg > 0.0 { decimal(kg, 1, lang) } else { "–".into() }, true);
                    x += col;
                }
                self.boxed([x, y], col, high);
                self.words([x, y], col, high, &decimal(sum, 1, lang), true);
                x += col;
            }
            self.boxed([x, y], col, high);
            self.words([x, y], col, high, &decimal(*all, 1, lang), true);
        }
        self.x += first + col * (columns + 1) as f64 + GAP;
    }

    fn cutting(&mut self, v: &J) {
        let lang = self.lang;
        // the longest bar that is sold takes the whole width
        let longest = list(&v["cutting"]).iter().flat_map(|k| list(&k["plans"])).filter_map(|p| p["stock"].as_f64()).fold(0.0, f64::max);
        let stock = if longest > 0.0 { longest } else { 11.7 } * 1000.0;
        let mut rows = Vec::new();
        let mut cuts: Vec<&J> = Vec::new();
        for k in list(&v["cutting"]) {
            for p in list(&k["plans"]) {
                rows.push(vec![format!("{} {}", size(k["diameter"].as_f64().unwrap_or(0.0), lang), text(&k["steel"])), if v["stock"].is_array() { format!("{} × {}", p["times"], decimal(p["stock"].as_f64().unwrap_or(0.0), 1, lang)) } else { p["times"].to_string() }, String::new(), p["rest"].to_string()]);
                cuts.push(p);
            }
        }
        if rows.is_empty() {
            return;
        }
        let head = [(word(lang, "size"), 28.0), (word(lang, "times"), 16.0), (word(lang, "how"), STOCK + 10.0), (word(lang, "rest"), 20.0)];
        self.table(word(lang, "cut"), &head, &rows, 10.0, |pen, i, c, p, _| {
            if c != 2 {
                return false;
            }
            let (mut x, y) = (p[0] + 5.0, p[1] - 6.5);
            for piece in list(&cuts[i]["pieces"]) {
                let l = piece["length"].as_f64().unwrap_or(0.0);
                let w = l / stock * STOCK;
                for _ in 0..piece["count"].as_u64().unwrap_or(0) {
                    pen.s.outline(BAR, &[[x, y], [x + w, y], [x + w, y - 1.5], [x, y - 1.5]]);
                    let t = format!("{}: {l:.0}", text(&piece["mark"]));
                    let cap = (2.0 * (w - 0.5) / crate::font::text_width(&t, 2.0)).min(2.0);
                    if cap > 0.7 {
                        pen.s.text(TABLE, [x + w / 2.0, y + 1.8], cap, &t, true);
                    }
                    x += w;
                }
            }
            true
        });
    }
}

/// The names of elements that are alike: `К1, К2 … (6)`.
fn called(e: &J) -> String {
    let names: Vec<String> = list(&e["names"]).iter().map(text).collect();
    let n = e["count"].as_u64().unwrap_or(1);
    let some = if names.is_empty() { text(&e["class"]).trim_start_matches("Ifc").to_string() } else if names.len() > 3 { format!("{} … {}", names[0], names[names.len() - 1]) } else { names.join(", ") };
    if n > 1 { format!("{some} ({n})") } else { some }
}

/// The schedules of a reply of `rebar_schedule` as a DXF, and which there are.
pub(crate) fn dxf(v: &J, lang: &str) -> Result<(String, J), String> {
    let lang: &'static str = match lang { "ru" => "ru", "zh" => "zh", "es" => "es", _ => "en" };
    let mut pen = Pen { s: Sheet::blank(1.0)?, x: 0.0, lang };
    pen.s.layer(BAR, 7, 50);
    let mut there = Vec::new();
    let positions = list(&v["positions"]);
    let bent: Vec<&J> = positions.iter().filter(|p| p["form"].as_str().is_some_and(|f| f != "straight")).collect();
    if !bent.is_empty() {
        there.push("details");
        let rows: Vec<Vec<String>> = bent.iter().map(|p| vec![text(&p["mark"])]).collect();
        pen.table(word(lang, "details"), &[(word(lang, "pos"), 15.0), (word(lang, "sketch"), 75.0)], &rows, 25.0, |pen, i, c, p, w| {
            if c == 1 {
                pen.sketch(bent[i], p, w, 25.0);
            }
            c == 1
        });
    }
    if !list(&v["elements"]).is_empty() {
        there.extend(["steel", "spec"]);
        pen.steel(v);
        let mut rows = Vec::new();
        for e in list(&v["elements"]) {
            rows.push(vec![String::new(), String::new(), called(e), String::new(), String::new(), String::new()]);
            for b in list(&e["positions"]) {
                let Some(p) = positions.iter().find(|p| p["mark"] == b["mark"]) else { continue };
                let grade = text(&p["grade"]);
                let d = p["diameter"].as_f64().unwrap_or(0.0);
                let l = p["length"].as_f64().unwrap_or(0.0) * 1000.0;
                let standard = list(&v["steel"]).iter().find(|k| k["steel"] == p["grade"]).map(|k| text(&k["standard"])).unwrap_or_default();
                rows.push(vec![text(&p["mark"]), standard, format!("{} {grade}, L={l:.0}", size(d, lang)).replace(" ,", ","), b["count"].to_string(), decimal(p["mass_each"].as_f64().unwrap_or(0.0), 2, lang), String::new()]);
            }
        }
        let head = [("pos", 15.0), ("standard", 45.0), ("name", 65.0), ("count", 12.0), ("each", 20.0), ("note", 25.0)].map(|(k, w)| (word(lang, k), w));
        pen.table(word(lang, "spec"), &head, &rows, ROW, |pen, i, c, p, w| {
            // the name of an element is a heading over its bars, with a line under it
            let heading = c == 2 && rows[i][0].is_empty();
            if heading {
                let t = &rows[i][2];
                pen.words(p, w, ROW, t, true);
                let l = crate::font::text_width(t, CAP).min(w - 2.0);
                pen.s.line(TABLE, [p[0] + (w - l) / 2.0, p[1] - ROW / 2.0 - CAP / 2.0 - 0.6], [p[0] + (w + l) / 2.0, p[1] - ROW / 2.0 - CAP / 2.0 - 0.6]);
            }
            heading
        });
    }
    if list(&v["cutting"]).iter().any(|k| !list(&k["plans"]).is_empty()) {
        there.push("cutting");
        pen.cutting(v);
    }
    let size = pen.s.size();
    Ok((pen.s.write()?, json!({"tables": there, "paper_mm": size})))
}
