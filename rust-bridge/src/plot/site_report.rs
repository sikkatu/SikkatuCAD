// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! `site_report`: what was looked at before the concrete came, on paper: each element with its picture, the checks with the
//! numbers of the model, what was found, and the photographs; with `steps` how it is tied, a picture for each step. The last page
//! has what the model can say for the certificate of hidden works, with lines for the names, the dates and the signatures: those
//! are nobody's but of who signs.

use std::collections::BTreeMap;

use serde_json::{json, Value as J};

use super::pages::{bind, leaf, Shared};
use super::report::{picture_in, rows, Picture};
use super::PAPERS;
use crate::pdf::ink::Ink;
use crate::pdf::letters::Letters;
use crate::pdf::{Id, Pdf, MM};
use crate::site::{decimal, put, word, Check, Elem, Known, State};

const BLACK: u32 = 0;
const GREY: u32 = 0x60_6060;
const PALE: u32 = 0xC0_C0C0;
const RIGHT: u32 = 0x2E_7D32;
const WRONG: u32 = 0xC6_2828;
const OLD: u32 = 0xB2_6A00;

const EDGE: f64 = 15.0;
const CAP: f64 = 2.3;
const LINE: f64 = 4.0;

/// What the report is of.
pub(crate) struct Asked<'x> {
    pub lang: &'x str,
    /// The name of the model.
    pub title: &'x str,
    pub author: &'x str,
    pub now: &'x str,
    pub path: &'x str,
    pub steps: bool,
    pub checks: bool,
}

/// Draws an element, or one of its steps, in so many pixels.
pub(crate) type Look<'x> = dyn Fn(&Elem, Option<usize>, [u32; 2]) -> Option<Vec<u8>> + 'x;

struct Sheet<'l> {
    id: Id,
    ink: Ink<'l>,
    y: f64,
}

struct Paper {
    pdf: Pdf,
    shared: Shared,
    ids: [Id; 3],
    pages: Vec<(Id, String)>,
    size: [f64; 2],
    head: String,
    /// What the page that is open is called in the list of the pages.
    called: String,
    lost: Vec<String>,
}

/// A cell of a table: its rows, and the colour of them.
type Cell = (Vec<String>, u32);

impl Paper {
    fn right(&self) -> f64 {
        self.size[0] - EDGE
    }

    fn open<'l>(&mut self, letters: &'l mut Letters) -> Sheet<'l> {
        let mut ink = Ink::new(letters);
        ink.text(&self.head, [EDGE * MM, (self.size[1] - 10.0) * MM], 2.0 * MM, 0.0, None, GREY);
        let n = (self.pages.len() + 1).to_string();
        ink.text(&n, [(self.right() - crate::font::text_width(&n, 2.0)) * MM, (self.size[1] - 10.0) * MM], 2.0 * MM, 0.0, None, GREY);
        Sheet { id: self.pdf.reserve(), ink, y: self.size[1] - EDGE - 2.0 }
    }

    fn close<'l>(&mut self, s: Sheet<'l>) -> &'l mut Letters {
        let (content, letters) = s.ink.finish_with();
        leaf(&mut self.pdf, [self.ids[1], self.ids[2]], s.id, self.size, &content, &[], "");
        self.pages.push((s.id, self.called.clone()));
        letters
    }

    /// The same page when there is room for `high` millimetres, or the next one.
    fn room<'l>(&mut self, s: Sheet<'l>, high: f64) -> Sheet<'l> {
        if s.y - high >= EDGE { s } else { let l = self.close(s); self.open(l) }
    }

    /// A text over as many rows as it takes.
    fn words<'l>(&mut self, mut s: Sheet<'l>, text: &str, cap: f64, color: u32) -> Sheet<'l> {
        for row in rows(text, cap, self.right() - EDGE) {
            s = self.room(s, cap * 1.8);
            s.ink.text(&row, [EDGE * MM, (s.y - cap) * MM], cap * MM, 0.0, None, color);
            s.y -= cap * 1.8;
        }
        s
    }

    fn heading<'l>(&mut self, s: Sheet<'l>, text: &str) -> Sheet<'l> {
        let mut s = self.words(s, text, 3.6, BLACK);
        s.y -= 1.0;
        s
    }

    /// A table whose head comes again on each page; `wide`: the parts of the page that its columns take.
    fn table<'l>(&mut self, mut s: Sheet<'l>, wide: &[f64], head: &[&str], list: Vec<Vec<Cell>>) -> Sheet<'l> {
        let all = self.right() - EDGE;
        let sum: f64 = wide.iter().sum();
        let mut x = vec![EDGE];
        wide.iter().for_each(|w| x.push(x[x.len() - 1] + all * w / sum));
        let fit = |i: usize, t: &str| rows(t, CAP, x[i + 1] - x[i] - 2.4);
        let head: Vec<Cell> = head.iter().enumerate().map(|(i, h)| (fit(i, h), GREY)).collect();
        let high = |r: &[Cell]| r.iter().map(|c| c.0.len()).max().unwrap_or(1).max(1) as f64 * LINE + 1.6;
        let draw = |s: &mut Sheet, r: &[Cell]| {
            let h = high(r);
            for (i, (lines, color)) in r.iter().enumerate() {
                for (k, l) in lines.iter().enumerate() {
                    s.ink.text(l, [(x[i] + 1.2) * MM, (s.y - 0.8 - LINE * k as f64 - 3.0) * MM], CAP * MM, 0.0, None, *color);
                }
            }
            for x in &x {
                s.ink.line(&[[x * MM, s.y * MM], [x * MM, (s.y - h) * MM]], false, PALE, 0.15);
            }
            s.y -= h;
            s.ink.line(&[[x[0] * MM, s.y * MM], [x[x.len() - 1] * MM, s.y * MM]], false, PALE, 0.15);
        };
        let mut begun = false;
        for r in list {
            let r: Vec<Cell> = r.into_iter().enumerate().map(|(i, (l, c))| (l.iter().flat_map(|t| fit(i, t)).collect(), c)).collect();
            let need = high(&r) + if begun { 0.0 } else { high(&head) };
            let page = self.pages.len();
            s = self.room(s, need);
            if !begun || self.pages.len() != page {
                s.ink.line(&[[x[0] * MM, s.y * MM], [x[x.len() - 1] * MM, s.y * MM]], false, PALE, 0.15);
                if head.iter().any(|h| !h.0.is_empty()) {
                    draw(&mut s, &head);
                }
            }
            begun = true;
            draw(&mut s, &r);
        }
        s.y -= 3.0;
        s
    }

    fn put_in(&mut self, bytes: Option<Vec<u8>>) -> Option<Picture> {
        picture_in(&mut self.pdf, &mut self.shared, &bytes?)
    }
}

/// How large a picture is in a box, millimetres.
fn fits(p: &Picture, wide: f64, high: f64) -> [f64; 2] {
    let k = (wide / p.size[0]).min(high / p.size[1]);
    [p.size[0] * k, p.size[1] * k]
}

fn cell(s: impl Into<String>) -> Cell {
    (vec![s.into()], BLACK)
}

pub(crate) fn make(a: &Asked, list: &[&Elem], known: &Known, look: &Look) -> (Vec<u8>, J) {
    let lang = a.lang;
    let w = |k: &str| word(lang, k);
    let day = a.now.get(..10).unwrap_or(a.now);
    let mut pdf = Pdf::new();
    let ids = [pdf.reserve(), pdf.reserve(), pdf.reserve()];
    let name = w(if a.checks { "r_title" } else { "r_steps" });
    let mut p = Paper { pdf, shared: Shared::default(), ids, pages: Vec::new(), size: PAPERS[0].1, head: format!("{name}  ·  {}  ·  {day}", a.title), called: name.to_string(), lost: Vec::new() };
    let mut letters = Letters::default();
    let checks: Vec<Vec<Check>> = list.iter().map(|e| e.checks(lang)).collect();
    // ---- all of them on one page
    let mut s = p.open(&mut letters);
    s = p.words(s, name, 5.0, BLACK);
    s = p.words(s, &format!("{}: {}  ·  {}: {day}", w("r_model"), a.title, w("r_date")), CAP, GREY);
    s.y -= 2.0;
    let told: Vec<_> = list.iter().zip(&checks).map(|(e, c)| known.tally(e, c)).collect();
    if a.checks {
        let sum = |f: fn(&crate::site::Tally) -> usize| told.iter().map(f).sum::<usize>();
        let (all, ok, wrong, old) = (sum(|t| t.all), sum(|t| t.ok), sum(|t| t.wrong), sum(|t| t.old));
        for (k, n, color) in [("r_right", ok, RIGHT), ("r_wrong", wrong, WRONG), ("r_old", old, OLD), ("r_left", all - ok - wrong - old, GREY)] {
            if n > 0 {
                s = p.words(s, &format!("{}: {n}", w(k)), 2.8, color);
            }
        }
        s.y -= 2.0;
    }
    let mut dangers: Vec<(String, String, u32)> = Vec::new();
    for e in list {
        for d in known.dangers(e) {
            dangers.push((e.title(lang), d.text(lang), if d.watch { WRONG } else { BLACK }));
        }
    }
    for (whose, says, color) in &dangers {
        s = p.words(s, &format!("{whose}. {says}"), 2.6, *color);
    }
    if !dangers.is_empty() {
        s = p.words(s, w("r_danger"), 2.0, GREY);
        s.y -= 2.0;
    }
    let n = |x: usize, color: u32| if x > 0 { (vec![x.to_string()], color) } else { (vec!["–".to_string()], GREY) };
    let (wide, head): (&[f64], Vec<&str>) = if a.checks { (&[18.0, 62.0, 34.0, 20.0, 18.0, 20.0, 24.0], vec![w("r_mark"), w("r_element"), w("r_storey"), w("r_mass"), w("r_right"), w("r_wrong"), w("r_left")]) } else { (&[18.0, 80.0, 40.0, 24.0], vec![w("r_mark"), w("r_element"), w("r_storey"), w("r_mass")]) };
    let rows_of = list.iter().zip(&told).map(|(e, t)| {
        let mut r = vec![cell(&*e.mark), cell(named(e, lang)), cell(e.storey.clone().unwrap_or_default()), cell(decimal(e.mass, 1, lang))];
        if a.checks {
            r.extend([n(t.ok, RIGHT), n(t.wrong, WRONG), n(t.all - t.ok - t.wrong, GREY)]);
        }
        r
    }).collect();
    s = p.table(s, wide, &head, rows_of);
    // ---- each of them
    let mut photos = 0;
    for (e, checks) in list.iter().zip(&checks) {
        let l = p.close(s);
        p.called = format!("{} {}", e.title(lang), e.names.first().cloned().unwrap_or_default()).trim().to_string();
        s = p.open(l);
        s = p.heading(s, &format!("{}  {}", e.title(lang), e.names.join(", ")));
        let mut facts = vec![e.storey.clone().unwrap_or_default()];
        facts.push(put(lang, "r_concrete", &[("c", e.concrete.as_deref().unwrap_or("–")), ("v", &decimal(e.volume, 2, lang))]));
        facts.push(put(lang, "r_steel", &[("n", &e.count.to_string()), ("k", &decimal(e.mass, 1, lang))]));
        facts.retain(|f| !f.is_empty());
        s = p.words(s, &facts.join("  ·  "), CAP, GREY);
        for d in known.dangers(e) {
            s = p.words(s, &d.text(lang), 2.6, if d.watch { WRONG } else { BLACK });
        }
        s.y -= 1.5;
        let all = p.right() - EDGE;
        if a.checks {
            if let Some(pic) = look(e, None, [1200, 560]).and_then(|b| p.put_in(Some(b))) {
                let [pw, ph] = fits(&pic, all, 84.0);
                s = p.room(s, ph);
                s.ink.picture(pic.n, [EDGE, s.y - ph, EDGE + pw, s.y].map(|v| v * MM));
                s.y -= ph + 3.0;
            }
            let mut shots: Vec<(String, &crate::notes::Note)> = Vec::new();
            let mut table = Vec::new();
            for c in checks {
                let answer = known.answer(e, c);
                let mut result = Vec::new();
                let color = match &answer { Some((_, State::Ok)) => RIGHT, Some((_, State::Wrong)) => WRONG, Some(_) => OLD, None => GREY };
                match &answer {
                    None => result.push(w("r_left").to_string()),
                    Some((x, state)) => {
                        result.push(w(match state { State::Ok => "r_right", State::Wrong => "r_wrong", State::Old => "r_old" }).to_string());
                        let when = if x.note.modified_day().is_empty() { x.note.date.clone() } else { x.note.modified_day().to_string() };
                        result.push([x.note.author.as_str(), when.get(..10).unwrap_or("")].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(", "));
                        // what somebody has written stands before what the model wants
                        result.extend(crate::site::said(&x.note.text, c).map(str::to_string));
                        result.extend(x.note.comments.iter().map(|c| c.text.trim().to_string()));
                        if x.note.documents.iter().any(|d| crate::note_parts::is_sound(&d.file)) {
                            result.push(put(lang, "r_voice", &[("n", &x.n.to_string())]));
                        }
                        if !x.note.photos.is_empty() {
                            shots.push((c.title.clone(), &x.note));
                        }
                    }
                }
                let mut want = c.want.clone();
                want.extend(c.by.map(|b| w(b).to_string()));
                table.push(vec![cell(&*c.title), (want, BLACK), (result, color)]);
            }
            s = p.table(s, &[36.0, 96.0, 48.0], &[w("r_check"), w("r_want"), w("r_answer")], table);
            for (title, note) in shots {
                let pics: Vec<Picture> = note.photos.iter().filter_map(|f| {
                    let got = p.put_in(note.file(f).map(<[u8]>::to_vec));
                    if got.is_none() { p.lost.push(f.clone()); }
                    got
                }).collect();
                photos += pics.len();
                let half = (all - 6.0) / 2.0;
                for (i, two) in pics.chunks(2).enumerate() {
                    let tall = two.iter().map(|x| fits(x, half, 70.0)[1]).fold(0.0, f64::max);
                    s = p.room(s, tall + 9.0);
                    if i == 0 {
                        s = p.words(s, &format!("{}. {title}", w("r_photo")), CAP, GREY);
                    }
                    for (k, x) in two.iter().enumerate() {
                        let [pw, ph] = fits(x, half, 70.0);
                        let left = EDGE + k as f64 * (half + 6.0);
                        s.ink.picture(x.n, [left, s.y - ph, left + pw, s.y].map(|v| v * MM));
                    }
                    s.y -= tall + 4.0;
                }
            }
        }
        if a.steps {
            for i in 0..e.steps.len() {
                let (text, take) = e.step_text(i, lang);
                let (pw, ph) = (82.0, 50.0);
                let left = EDGE + pw + 5.0;
                let room = p.right() - left;
                let mut said: Vec<(String, f64, u32)> = vec![(put(lang, "r_step", &[("n", &(i + 1).to_string()), ("k", &e.steps.len().to_string())]), 2.0, GREY)];
                said.extend(rows(&e.steps[i].title(lang), 2.9, room).into_iter().map(|r| (r, 2.9, BLACK)));
                said.extend(rows(&text, CAP, room).into_iter().map(|r| (r, CAP, BLACK)));
                said.extend(take.iter().flat_map(|t| rows(t, CAP, room)).map(|r| (r, CAP, GREY)));
                let high = said.iter().map(|r| r.1 * 1.75).sum::<f64>().max(ph).min(p.size[1] - 2.0 * EDGE - 4.0);
                s = p.room(s, high);
                let top = s.y;
                if let Some(pic) = p.put_in(look(e, Some(i), [820, 500])) {
                    let [w, h] = fits(&pic, pw, ph);
                    s.ink.picture(pic.n, [EDGE, top - h, EDGE + w, top].map(|v| v * MM));
                }
                for (r, cap, color) in said {
                    s.ink.text(&r, [left * MM, (s.y - cap) * MM], cap * MM, 0.0, None, color);
                    s.y -= cap * 1.75;
                }
                s.y = s.y.min(top - ph) - 5.0;
            }
        }
    }
    let l = p.close(s);
    let l = if a.checks { act(&mut p, l, a, list) } else { l };
    let letters = std::mem::take(l);
    let title = format!("{name}. {}", a.title);
    let bytes = bind(p.pdf, &p.shared, &p.pages, letters, p.ids, &title, a.author, a.now, a.path);
    let mut out = json!({"pages_total": p.pages.len(), "elements": list.len(), "photos": photos});
    if !p.lost.is_empty() {
        out["pictures_left_out"] = json!(p.lost);
    }
    (bytes, out)
}

/// The kind of an element with the names that the model gives it.
fn named(e: &Elem, lang: &str) -> String {
    format!("{} {}", crate::sheet::concrete::word(lang, &format!("one_{}", e.kind)), e.names.join(", ")).trim().to_string()
}

/// What the certificate of hidden works asks for and the model knows; the rest is empty lines (the sample of the third appendix
/// to order 344/пр of the ministry of construction, 2023).
fn act<'l>(p: &mut Paper, letters: &'l mut Letters, a: &Asked, list: &[&Elem]) -> &'l mut Letters {
    let lang = a.lang;
    let w = |k: &str| word(lang, k);
    p.called = w("a_title").to_string();
    let mut s = p.open(letters);
    s = p.heading(s, w("a_title"));
    s = p.words(s, w("a_says"), CAP, GREY);
    s.y -= 2.0;
    let marks: Vec<String> = {
        let mut by: Vec<(&str, usize)> = Vec::new();
        for e in list {
            match by.iter_mut().find(|b| b.0 == e.mark) { Some(b) => b.1 += 1, None => by.push((&e.mark, 1)) }
        }
        by.into_iter().map(|(m, n)| if n > 1 { format!("{m} ({})", put(lang, "pcs", &[("n", &n.to_string())])) } else { m.to_string() }).collect()
    };
    let mut steel: BTreeMap<(String, i64), f64> = BTreeMap::new();
    list.iter().flat_map(|e| e.steel()).for_each(|(k, kg)| *steel.entry(k).or_insert(0.0) += kg);
    let kg = match lang { "ru" => "кг", "zh" => "千克", "th" => "กก.", _ => "kg" };
    let materials: Vec<String> = steel.iter().map(|((class, d), m)| format!("⌀{} {class}: {} {kg}", decimal(*d as f64 / 10.0, 1, lang).trim_end_matches('0').trim_end_matches(['.', ',']), decimal(*m, 1, lang))).collect();
    let line = |k: &str, v: Vec<String>| vec![(vec![w(k).to_string()], GREY), (v, BLACK)];
    // a line to write on is as high as two rows
    let empty = || vec![" ".to_string(), " ".to_string()];
    s = p.table(s, &[60.0, 120.0], &[], vec![
        line("a_object", empty()),
        line("a_works", vec![put(lang, "a_works_are", &[("l", &marks.join(", "))])]),
        line("a_design", vec![a.title.to_string(), " ".into()]),
        line("a_steel", materials),
        line("a_certs", empty()),
        line("a_dates", empty()),
        line("a_next", vec![w("a_next_is").to_string()]),
    ]);
    s.y -= 2.0;
    let sign = |k: &str| vec![(vec![w(k).to_string(), " ".into(), " ".into()], BLACK), cell(" "), cell(" "), cell(" ")];
    s = p.table(s, &[52.0, 62.0, 38.0, 28.0], &["", w("a_who"), w("a_sign"), w("a_when")], vec![sign("a_builder"), sign("a_client"), sign("a_designer")]);
    s = p.words(s, w("r_sources"), 2.0, GREY);
    p.close(s)
}
