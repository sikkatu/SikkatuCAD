// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The schedules of the reinforcement as a drawing: bent bars with their sketches, the steel of each element by class and
//! diameter, the positions of each element, and how the bars are cut. The columns are those of ГОСТ 21.501-2018 (forms 5 and 6)
//! and of ГОСТ Р 21.101-2026 (form 7); everything is in millimetres of the paper.
use std::collections::BTreeMap;

use serde_json::{json, Value as J};

use crate::sheet::form::tongue;
use crate::sheet::pen::{Sheet, TABLE};
use crate::sheet::place::P2;
use crate::sheet::table::{Cell, Table};

const BAR: &str = "REBAR";
const ROW: f64 = 8.0;
/// A table goes on beside itself where it gets higher than this.
const HIGH: f64 = 250.0;
const GAP: f64 = 15.0;
/// A bar that is sold is drawn so long.
const STOCK: f64 = 120.0;

const WORDS: &[(&str, [&str; 5])] = &[
    ("details", ["Bent bars", "Ведомость деталей", "钢筋大样表", "Varillas dobladas", "ตารางเหล็กดัด"]),
    ("steel", ["Steel by elements, kg", "Ведомость расхода стали, кг", "构件用钢量表，千克", "Acero por elemento, kg", "น้ำหนักเหล็กตามชิ้นส่วน กก."]),
    ("spec", ["Bars of the elements", "Спецификация", "构件钢筋表", "Varillas de los elementos", "รายการเหล็กของชิ้นส่วน"]),
    ("cut", ["How to cut the bars", "Раскрой стержней", "下料表", "Corte de las varillas", "การตัดเหล็กเส้น"]),
    ("pos", ["Pos.", "Поз.", "编号", "Pos.", "เบอร์"]),
    ("sketch", ["Sketch", "Эскиз", "简图", "Croquis", "ภาพร่าง"]),
    ("element", ["Element", "Марка элемента", "构件", "Elemento", "ชิ้นส่วน"]),
    ("class", ["Steel of class", "Арматура класса", "钢筋级别", "Acero de clase", "เหล็กเสริมชั้นคุณภาพ"]),
    ("cast", ["Embedded parts", "Изделия закладные", "预埋件", "Piezas ahogadas", "แผ่นเหล็กฝัง"]),
    ("flat", ["Plate of", "Прокат марки", "钢板", "Placa de", "เหล็กแผ่นชั้น"]),
    ("sum", ["Together", "Итого", "小计", "Subtotal", "รวม"]),
    ("all", ["All", "Всего", "合计", "Total", "ทั้งหมด"]),
    ("standard", ["Standard", "Обозначение", "标准", "Norma", "มาตรฐาน"]),
    ("name", ["Name", "Наименование", "名称", "Nombre", "รายการ"]),
    ("count", ["Count", "Кол.", "数量", "Cant.", "จำนวน"]),
    ("each", ["One, kg", "Масса ед., кг", "单重，千克", "Unidad, kg", "ต่อชิ้น กก."]),
    ("note", ["Note", "Примечание", "备注", "Nota", "หมายเหตุ"]),
    ("size", ["Bar", "Стержень", "钢筋", "Varilla", "เหล็กเส้น"]),
    ("times", ["Bars", "Прутков", "根数", "Barras", "จำนวนเส้น"]),
    ("how", ["What to cut out of one", "Что отрезать от одного", "每根切割", "Qué cortar de cada una", "ตัดจากหนึ่งเส้น"]),
    ("rest", ["Rest, mm", "Остаток, мм", "余料，毫米", "Resto, mm", "เหลือ มม."]),
];

fn word(lang: &str, key: &str) -> &'static str {
    let i = match lang { "ru" => 1, "zh" => 2, "es" => 3, "th" => 4, _ => 0 };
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

/// The shape of a bar in a cell, with its sides.
fn sketch(s: &mut Sheet, bar: &J, p: P2, w: f64, high: f64) {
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
        s.line(BAR, q[0], q[1]);
    }
    let sides: Vec<f64> = list(&bar["sides"]).iter().filter_map(J::as_f64).collect();
    if bar["form"] == "ring" {
        let d = sides.first().copied().unwrap_or(0.0) / std::f64::consts::PI;
        s.text(TABLE, mid, 2.0, &format!("Ø{d:.0}"), true);
        return;
    }
    let mut there: Vec<(P2, String)> = Vec::new();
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
        let mut c = [m[0] + out[0] * off, m[1] + out[1] * off];
        // the two hooks of a stirrup stand side by side: one number is for both, others go further out
        let over = |c: P2, o: &(P2, String)| (c[0] - o.0[0]).abs() < (crate::font::text_width(&t, 2.0) + crate::font::text_width(&o.1, 2.0)) / 2.0 && (c[1] - o.0[1]).abs() < 2.2;
        if there.iter().any(|o| o.1 == t && over(c, o)) {
            continue;
        }
        for _ in 0..4 {
            if !there.iter().any(|o| over(c, o)) {
                break;
            }
            c = [c[0] + out[0] * 1.5, c[1] + out[1] * 1.5];
        }
        s.text(TABLE, c, 2.0, &t, true);
        there.push((c, t));
    }
}

/// The steel of each element: a column for each diameter under its class.
fn steel(v: &J, lang: &'static str) -> Table<'static> {
    let mut kinds: BTreeMap<String, (String, Vec<i64>)> = BTreeMap::new();
    for k in list(&v["steel"]) {
        let of = kinds.entry(text(&k["steel"])).or_insert_with(|| (text(&k["standard"]), Vec::new()));
        of.1.push((k["diameter"].as_f64().unwrap_or(0.0) * 1e4).round() as i64);
    }
    let (first, col, high) = (45.0, 16.0, ROW);
    let mut columns = vec![first];
    let mut head = vec![([0.0, 0.0, first, 3.0 * high], word(lang, "element").to_string())];
    let mut x = first;
    for (class, (standard, ds)) in &kinds {
        let w = col * (ds.len() + 1) as f64;
        head.push(([x, 0.0, x + w, high], format!("{} {class}", word(lang, "class"))));
        head.push(([x, high, x + w, 2.0 * high], standard.clone()));
        for t in ds.iter().map(|d| size(*d as f64 / 1e4, lang)).chain([word(lang, "sum").to_string()]) {
            head.push(([x, 2.0 * high, x + col, 3.0 * high], t));
            columns.push(col);
            x += col;
        }
    }
    // what is cast in: the anchors by their diameter, the plates by their thickness, behind the bars
    let mut cast: BTreeMap<(bool, String), Vec<i64>> = BTreeMap::new();
    let tenths = |k: &J| (k["size"].as_f64().unwrap_or(0.0) * 10.0).round() as i64;
    for k in list(&v["embeds"]).iter().flat_map(|e| list(&e["steel"])) {
        let of = cast.entry((k["flat"].as_bool().unwrap_or(false), text(&k["steel"]))).or_default();
        if !of.contains(&tenths(k)) {
            of.push(tenths(k));
            of.sort_unstable();
        }
    }
    if !cast.is_empty() {
        let w = col * cast.values().map(|s| s.len() + 1).sum::<usize>() as f64;
        head.push(([x, 0.0, x + w, high], word(lang, "cast").to_string()));
    }
    for ((flat, steel), sizes) in &cast {
        let w = col * (sizes.len() + 1) as f64;
        head.push(([x, high, x + w, 2.0 * high], format!("{} {steel}", word(lang, if *flat { "flat" } else { "class" }))));
        for t in sizes.iter().map(|d| if *flat { format!("−{}", decimal(*d as f64 / 10.0, usize::from(d % 10 != 0), lang)) } else { size(*d as f64 / 1e4, lang) }).chain([word(lang, "sum").to_string()]) {
            head.push(([x, 2.0 * high, x + col, 3.0 * high], t));
            columns.push(col);
            x += col;
        }
    }
    head.push(([x, 0.0, x + col, 3.0 * high], word(lang, "all").to_string()));
    columns.push(col);
    // the elements that are alike are one line, its mass that of one of them; the last line is all of the model
    // how many of each kind of what is cast in go into one of a line
    let kinds_in = |e: &J| -> Vec<(usize, f64)> { list(&e["embeds"]).iter().filter_map(|x| Some((list(&v["embeds"]).iter().position(|k| k["mark"] == x["mark"])?, x["count"].as_f64()?))).collect() };
    let mut lines: Vec<(String, &[J], f64, Vec<(usize, f64)>)> = list(&v["elements"]).iter().map(|e| (called(e), list(&e["by"]), e["mass"].as_f64().unwrap_or(0.0), kinds_in(e))).collect();
    lines.push((word(lang, "all").into(), list(&v["steel"]), v["mass"].as_f64().unwrap_or(0.0), list(&v["embeds"]).iter().enumerate().map(|(i, k)| (i, k["count"].as_f64().unwrap_or(0.0))).collect()));
    let rows = lines.into_iter().map(|(name, by, mut all, parts)| {
        let mut row = vec![Cell::Left(name)];
        for (class, (_, ds)) in &kinds {
            let of = |d: i64| by.iter().filter(|k| k["steel"].as_str().unwrap_or("") == class && (k["diameter"].as_f64().unwrap_or(0.0) * 1e4).round() as i64 == d).filter_map(|k| k["mass"].as_f64()).sum::<f64>();
            let mut sum = 0.0;
            for d in ds {
                let kg = of(*d);
                sum += kg;
                row.push(Cell::Middle(if kg > 0.0 { decimal(kg, 1, lang) } else { "–".into() }));
            }
            row.push(Cell::Middle(decimal(sum, 1, lang)));
        }
        for ((flat, steel), sizes) in &cast {
            let of = |d: i64| parts.iter().flat_map(|(i, n)| list(&v["embeds"][*i]["steel"]).iter().filter(move |k| k["flat"] == *flat && k["steel"] == steel.as_str() && tenths(k) == d).filter_map(move |k| Some(k["mass"].as_f64()? * n))).sum::<f64>();
            let mut sum = 0.0;
            for kg in sizes.iter().map(|d| of(*d)) {
                sum += kg;
                row.push(Cell::Middle(if kg > 0.0 { decimal(kg, 1, lang) } else { "–".into() }));
            }
            row.push(Cell::Middle(if sum > 0.0 { decimal(sum, 1, lang) } else { "–".into() }));
            all += sum;
        }
        row.push(Cell::Middle(decimal(all, 1, lang)));
        row
    });
    let rows = rows.collect();
    Table { title: word(lang, "steel").into(), columns, head: (3.0 * high, head), row: high, rows, text: false }
}

fn cutting<'a>(v: &'a J, lang: &'static str) -> Option<Table<'a>> {
    // the longest bar that is sold takes the whole width
    let longest = list(&v["cutting"]).iter().flat_map(|k| list(&k["plans"])).filter_map(|p| p["stock"].as_f64()).fold(0.0, f64::max);
    let stock = if longest > 0.0 { longest } else { 11.7 } * 1000.0;
    let mut rows: Vec<Vec<Cell<'a>>> = Vec::new();
    for k in list(&v["cutting"]) {
        for p in list(&k["plans"]) {
            rows.push(vec![
                Cell::Middle(format!("{} {}", size(k["diameter"].as_f64().unwrap_or(0.0), lang), text(&k["steel"]))),
                Cell::Middle(if v["stock"].is_array() { format!("{} × {}", p["times"], decimal(p["stock"].as_f64().unwrap_or(0.0), 1, lang)) } else { p["times"].to_string() }),
                Cell::Drawn(Box::new(move |s, at, _, _| pieces(s, p, at, stock))),
                Cell::Middle(p["rest"].to_string()),
            ]);
        }
    }
    let columns = [("size", 28.0), ("times", 16.0), ("how", STOCK + 10.0), ("rest", 20.0)].map(|(k, w)| (word(lang, k).to_string(), w));
    (!rows.is_empty()).then(|| Table::plain(word(lang, "cut"), &columns, 1.5 * ROW, 10.0, rows))
}

/// What is cut out of one bar, in its order.
fn pieces(s: &mut Sheet, plan: &J, at: P2, stock: f64) {
    let (mut x, y) = (at[0] + 5.0, at[1] - 6.5);
    for piece in list(&plan["pieces"]) {
        let l = piece["length"].as_f64().unwrap_or(0.0);
        let w = l / stock * STOCK;
        for _ in 0..piece["count"].as_u64().unwrap_or(0) {
            s.outline(BAR, &[[x, y], [x + w, y], [x + w, y - 1.5], [x, y - 1.5]]);
            let t = format!("{}: {l:.0}", text(&piece["mark"]));
            let cap = (2.0 * (w - 0.5) / crate::font::text_width(&t, 2.0)).min(2.0);
            if cap > 0.7 {
                s.text(TABLE, [x + w / 2.0, y + 1.8], cap, &t, true);
            }
            x += w;
        }
    }
}

/// The names of elements that are alike: `К1, К2 … (6)`.
fn called(e: &J) -> String {
    let names: Vec<String> = list(&e["names"]).iter().map(text).collect();
    let n = e["count"].as_u64().unwrap_or(1);
    let some = if names.is_empty() { text(&e["class"]).trim_start_matches("Ifc").to_string() } else if names.len() > 3 { format!("{} … {}", names[0], names[names.len() - 1]) } else { names.join(", ") };
    if n > 1 { format!("{some} ({n})") } else { some }
}

/// The tables of a reply of `rebar_schedule`, each with its key.
pub(crate) fn tables<'a>(v: &'a J, lang: &str) -> Vec<(&'static str, Table<'a>)> {
    let lang: &'static str = tongue(lang);
    let mut out = Vec::new();
    let positions = list(&v["positions"]);
    let bent: Vec<&J> = positions.iter().filter(|p| p["form"].as_str().is_some_and(|f| f != "straight")).collect();
    if !bent.is_empty() {
        let rows = bent.iter().map(|p| {
            let p: &'a J = p;
            vec![Cell::Middle(text(&p["mark"])), Cell::Drawn(Box::new(move |s: &mut Sheet, at: P2, w: f64, high: f64| sketch(s, p, at, w, high)))]
        });
        out.push(("details", Table::plain(word(lang, "details"), &[(word(lang, "pos").into(), 15.0), (word(lang, "sketch").into(), 75.0)], 1.5 * ROW, 25.0, rows.collect())));
    }
    if !list(&v["elements"]).is_empty() {
        out.push(("steel", steel(v, lang)));
        let mut rows = Vec::new();
        for e in list(&v["elements"]) {
            // the name of an element is a heading over its bars
            let empty = || Cell::Left(String::new());
            rows.push(vec![empty(), empty(), Cell::Under(called(e)), empty(), empty(), empty()]);
            for b in list(&e["positions"]) {
                let Some(p) = positions.iter().find(|p| p["mark"] == b["mark"]) else { continue };
                let grade = text(&p["grade"]);
                let d = p["diameter"].as_f64().unwrap_or(0.0);
                let l = p["length"].as_f64().unwrap_or(0.0) * 1000.0;
                let standard = list(&v["steel"]).iter().find(|k| k["steel"] == p["grade"]).map(|k| text(&k["standard"])).unwrap_or_default();
                rows.push(vec![
                    Cell::Middle(text(&p["mark"])), Cell::Left(standard), Cell::Left(format!("{} {grade}, L={l:.0}", size(d, lang)).replace(" ,", ",")),
                    Cell::Middle(b["count"].to_string()), Cell::Middle(decimal(p["mass_each"].as_f64().unwrap_or(0.0), 2, lang)), empty(),
                ]);
            }
            for b in list(&e["embeds"]) {
                let Some(k) = list(&v["embeds"]).iter().find(|k| k["mark"] == b["mark"]) else { continue };
                rows.push(vec![Cell::Middle(text(&k["mark"])), Cell::Left(text(&k["by"])), Cell::Left(text(&k["name"])), Cell::Middle(b["count"].to_string()), Cell::Middle(decimal(k["mass_each"].as_f64().unwrap_or(0.0), 2, lang)), empty()]);
            }
        }
        let head = [("pos", 15.0), ("standard", 45.0), ("name", 65.0), ("count", 12.0), ("each", 20.0), ("note", 25.0)].map(|(k, w)| (word(lang, k).to_string(), w));
        out.push(("spec", Table::plain(word(lang, "spec"), &head, 1.5 * ROW, ROW, rows)));
    }
    out.extend(cutting(v, lang).map(|t| ("cutting", t)));
    out
}

/// The layer that the bars of the tables are drawn on.
pub(crate) fn dress(s: &mut Sheet) {
    s.layer(BAR, 7, 50);
}

/// The schedules of a reply of `rebar_schedule` as a DXF, and which there are. The tables stand side by side; one that is too
/// high goes on beside itself.
pub(crate) fn dxf(v: &J, lang: &str) -> Result<(String, J), String> {
    let mut s = Sheet::blank(1.0)?;
    dress(&mut s);
    let mut there = Vec::new();
    let mut x = 0.0;
    for (key, t) in tables(v, lang) {
        there.push(key);
        let mut from = 0;
        while from < t.rows.len() {
            let n = t.fit(from, HIGH).max(1);
            let title = if from == 0 { t.title.clone() } else { format!("{} ({})", t.title, from / n + 1) };
            x = t.draw(&mut s, [x, 0.0], from..from + n, &title)[0] + GAP;
            from += n;
        }
    }
    let size = s.size();
    Ok((s.write()?, json!({"tables": there, "paper_mm": size})))
}
