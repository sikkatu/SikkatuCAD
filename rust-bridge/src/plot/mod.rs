// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A drawing on paper: what lies on which page and how large. `plot` answers with the pages, `save_as_pdf` writes them.
//!
//! The model is printed at a scale of whole numbers: a metre of the house is 20 mm of a sheet at 1:50. What does not fit on
//! one page goes over several that overlap and are put together. The sheets that the drawing has itself (its layouts) keep
//! their own size and scale, on one page each; on smaller paper they are printed smaller, or in parts at their own size.
//!
//! A page of the model has a strip at its foot with a ruler of 100 mm: a printer that fits the page to its paper is found
//! out before anybody measures on it.

mod pages;
mod report;
pub(crate) mod site_report;

use std::collections::HashSet;

use acadrust::entities::{EntityType, Viewport};
use acadrust::objects::Layout;
use acadrust::CadDocument;
use serde_json::{json, Value};

use crate::layout;
use crate::pdf::ink::{Colors, Place};
use crate::refusal::Refusal;
use crate::scene_emit::{self, prim_meta};
use crate::sheet::check::Stand;
use crate::snap::PickIndex;
use crate::view::ApiErr;

pub(crate) use pages::{file, files};

/// Paper by its name: width and height upright, millimetres.
const PAPERS: [(&str, [f64; 2]); 17] = [
    ("A4", [210.0, 297.0]),
    ("A3", [297.0, 420.0]),
    ("A2", [420.0, 594.0]),
    ("A1", [594.0, 841.0]),
    ("A0", [841.0, 1189.0]),
    ("A5", [148.0, 210.0]),
    ("Letter", [215.9, 279.4]),
    ("Legal", [215.9, 355.6]),
    ("Tabloid", [279.4, 431.8]),
    ("ANSI C", [431.8, 558.8]),
    ("ANSI D", [558.8, 863.6]),
    ("ANSI E", [863.6, 1117.6]),
    ("ARCH A", [228.6, 304.8]),
    ("ARCH B", [304.8, 457.2]),
    ("ARCH C", [457.2, 609.6]),
    ("ARCH D", [609.6, 914.4]),
    ("ARCH E", [914.4, 1219.2]),
];

/// Scales that people print at. A ruler has them, or a drawing in feet has.
const METRIC: [f64; 34] = [
    0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 75.0, 100.0, 125.0, 150.0, 200.0, 250.0, 300.0, 400.0, 500.0, 600.0, 750.0, 1000.0,
    1250.0, 1500.0, 2000.0, 2500.0, 5000.0, 10000.0, 20000.0, 25000.0, 50000.0,
];
const IMPERIAL: [f64; 23] = [
    0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0, 96.0, 128.0, 192.0, 240.0, 360.0, 480.0, 600.0, 720.0, 1200.0, 2400.0, 6000.0,
];

/// Two pages that follow each other show this much of the same, millimetres.
const OVERLAP: f64 = 10.0;
/// What a printer does not reach at the edges of the paper.
const MARGIN: f64 = 7.0;
/// The height of the strip at the foot of a page.
const STRIP: f64 = 14.0;
/// More pages than this are a mistake in the scale.
const MOST_PAGES: usize = 400;

fn bad(reason: &'static str, msg: impl Into<String>) -> ApiErr {
    Refusal::bad(reason, msg).into()
}

/// A sheet of the drawing as a piece of paper: its size in millimetres and where its paper space lies on it.
struct Sheet<'a> {
    name: String,
    block: String,
    size: [f64; 2],
    place: Place,
    viewports: Vec<&'a Viewport>,
    /// The plot style that the drawing names for it.
    colors: Option<Colors>,
}

/// What a page shows.
#[derive(Clone, Copy, PartialEq)]
enum Source {
    Model,
    Sheet(usize),
}

pub(crate) struct Page {
    source: Source,
    pub size: [f64; 2],
    /// Where the drawing is seen, millimetres from the lower left corner.
    pub window: [f64; 4],
    /// From the drawing (or the paper space of its sheet) to millimetres of the page.
    pub place: Place,
    /// "B2": the second page of the second row of those that are put together.
    tile: Option<String>,
    /// Which sides go on: left, below, right, above.
    joins: [bool; 4],
    strip: bool,
}

impl Page {
    /// The part of the drawing that the window shows.
    fn shows(&self) -> [f64; 4] {
        let (k, p) = (self.place.k(), &self.place);
        [(self.window[0] - p.x) / k, (self.window[1] - p.y) / k, (self.window[2] - p.x) / k, (self.window[3] - p.y) / k]
    }
}

pub(crate) struct Plan<'a> {
    pages: Vec<Page>,
    sheets: Vec<Sheet<'a>>,
    /// Millimetres of the house in a unit of the model.
    unit: f64,
    /// The drawing does not say its unit, and the request neither.
    unit_unknown: bool,
    imperial: bool,
    /// Of the model: 50 for 1:50.
    scale: Option<f64>,
    /// What of the model is in the middle of all pages together.
    middle: Option<[f64; 2]>,
    tiles: [usize; 2],
    hidden: HashSet<String>,
    colors: Option<Colors>,
    /// What a sheet with a frame of its own is called.
    called: Option<String>,
    /// It is a sheet with a frame of its own, and its page is that paper.
    framed: bool,
}

fn numbers<const N: usize>(v: &Value, key: &str) -> Result<Option<[f64; N]>, ApiErr> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => {
            let list: Vec<f64> = x.as_array().map(|a| a.iter().filter_map(Value::as_f64).filter(|x| x.is_finite()).collect()).unwrap_or_default();
            <[f64; N]>::try_from(list).map(Some).map_err(|_| Refusal::bad("param_not_number", format!("\"{key}\" is a list of {N} numbers")).param(key).into())
        }
    }
}

fn number(v: &Value, key: &str) -> Result<Option<f64>, ApiErr> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => match x.as_f64().filter(|x| x.is_finite()) {
            Some(x) if x > 0.0 => Ok(Some(x)),
            Some(_) => Err(Refusal::bad("param_not_positive", format!("\"{key}\" is a number above zero")).param(key).into()),
            None => Err(Refusal::bad("param_not_number", format!("\"{key}\" is a number")).param(key).into()),
        },
    }
}

fn truth(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

fn bad_paper(msg: impl Into<String>) -> ApiErr {
    Refusal::bad("no_such_paper", msg).param("paper").into()
}

/// The paper that was asked for, upright or as it was given.
fn paper(v: &Value) -> Result<Option<[f64; 2]>, ApiErr> {
    match v.get("paper") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let known = PAPERS.iter().find(|(n, _)| n.eq_ignore_ascii_case(s.trim()));
            let names = || PAPERS.iter().map(|p| p.0).collect::<Vec<_>>().join(", ");
            known.map(|p| Some(p.1)).ok_or_else(|| bad_paper( format!("no paper is called {s} (known: {}; or [width, height] in millimetres)", names())))
        }
        Some(_) => match numbers::<2>(v, "paper")? {
            Some(p) if p.iter().all(|x| (50.0..=5000.0).contains(x)) => Ok(Some(p)),
            _ => Err(bad_paper( "a side of the paper is 50 to 5000 millimetres")),
        },
    }
}

/// The paper the way round that was asked for; `None`: whichever suits.
fn turned(p: [f64; 2], wide: bool) -> [f64; 2] {
    if (p[0] > p[1]) == wide || p[0] == p[1] { p } else { [p[1], p[0]] }
}

fn grow(b: &mut [f64; 4], o: &[f64; 4]) {
    *b = [b[0].min(o[0]), b[1].min(o[1]), b[2].max(o[2]), b[3].max(o[3])];
}

const NOTHING: [f64; 4] = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

fn meets(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] <= b[2] && a[2] >= b[0] && a[1] <= b[3] && a[3] >= b[1]
}

/// The layers that do not come out on paper: hidden, off, frozen, not meant to be printed.
fn unprinted(doc: &CadDocument, v: &Value) -> HashSet<String> {
    let asked = v.get("hidden_layers").and_then(Value::as_array).into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string));
    let own = doc.layers.iter().filter(|l| l.flags.off || l.flags.frozen || !l.is_plottable || l.name.eq_ignore_ascii_case("Defpoints")).map(|l| l.name.clone());
    asked.chain(own).collect()
}

/// The frame of a drawing that is a sheet of a set, when nothing else is asked for. Such a sheet is in millimetres.
fn framed(doc: &CadDocument, v: &Value) -> Option<(Stand, Option<String>)> {
    if doc.header.insertion_units != 4 || ["paper", "scale", "fit", "area", "center", "tiles", "margin", "landscape"].iter().any(|k| v.get(*k).is_some_and(|x| !x.is_null() && x != false)) {
        return None;
    }
    let memory = crate::sheet::memory::recall(doc);
    let about = memory.as_ref().map(|m| &m.about);
    let called = about.map(|a| format!("{} {}", a["no"], a["name"].as_str().unwrap_or("")));
    Some((Stand::of(doc, about)?, called))
}

/// Whether somebody has drawn on a sheet or put a view on it.
fn is_used(doc: &CadDocument, block: &str) -> bool {
    doc.entities_in_block(block).any(|e| !matches!(e, EntityType::Viewport(v) if !layout::looks(v)))
}

/// A sheet of the drawing as its plot settings say it is printed.
fn sheet_of<'a>(doc: &'a CadDocument, l: &Layout, block: String) -> Sheet<'a> {
    let viewports = layout::viewports(doc, &block);
    let limits = [l.min_limits.0, l.min_limits.1, l.max_limits.0, l.max_limits.1];
    let (lw, lh) = (limits[2] - limits[0], limits[3] - limits[1]);
    let quarter = matches!(l.plot_rotation, 1 | 3);
    let (pw, ph) = if quarter { (l.paper_height, l.paper_width) } else { (l.paper_width, l.paper_height) };
    let told = pw > 1.0 && ph > 1.0;
    // a sheet that nobody has set up is one of 12 x 9 or 11 x 8.5 inches, or an A3 in millimetres
    let inches = if told { l.plot_paper_units == 0 } else { lw.max(lh) < 60.0 };
    let ratio = l.plot_scale_numerator / l.plot_scale_denominator;
    let mm = if inches { 25.4 } else { 1.0 } * if ratio.is_finite() && ratio > 0.0 { ratio } else { 1.0 };
    let like = |a: f64, b: f64| (a - b).abs() <= 0.03 * b;
    let content = || {
        let own = scene_emit::build_scene_of(doc, doc.entities_in_block(&block).filter(|e| !matches!(e, EntityType::Viewport(_))), scene_emit::MAX_PRIMS);
        let mut b = NOTHING;
        own.prims.iter().for_each(|p| grow(&mut b, &crate::draw_ops::prim_bbox(p)));
        viewports.iter().for_each(|v| grow(&mut b, &frame_of(v)));
        b
    };
    // a part of the sheet that is printed: a window that was drawn, or all there is on it
    let part = match l.plot_type {
        4 => Some([l.plot_window_min_x, l.plot_window_min_y, l.plot_window_max_x, l.plot_window_max_y]),
        1 => Some(content()),
        _ => None,
    };
    let (size, place) = match part.filter(|p| told && p[2] > p[0] && p[3] > p[1] && p.iter().all(|x| x.is_finite())) {
        Some(p) => {
            let edge = [l.plot_margin_left, l.plot_margin_bottom, l.plot_margin_right, l.plot_margin_top];
            let edge = if quarter { [edge[1], edge[0], edge[3], edge[2]] } else { edge };
            let room = [pw - edge[0] - edge[2], ph - edge[1] - edge[3]];
            let k = if l.plot_scale_type == 0 { (room[0] / (p[2] - p[0])).min(room[1] / (p[3] - p[1])) } else { mm };
            let k = if k.is_finite() && k > 0.0 { k } else { mm };
            // in the middle of what the printer reaches: where a sheet is put when nobody says otherwise
            let at = [edge[0] + room[0] / 2.0 - k * (p[0] + p[2]) / 2.0, edge[1] + room[1] / 2.0 - k * (p[1] + p[3]) / 2.0];
            ([pw, ph], Place { a: k, b: 0.0, x: at[0], y: at[1] })
        }
        None if lw > 0.0 && lh > 0.0 && (!told || (like(lw * mm, pw) && like(lh * mm, ph))) => ([lw * mm, lh * mm], Place { a: mm, b: 0.0, x: -limits[0] * mm, y: -limits[1] * mm }),
        None if told => {
            let edge = if quarter { [l.plot_margin_bottom, l.plot_margin_right] } else { [l.plot_margin_left, l.plot_margin_bottom] };
            ([pw, ph], Place { a: mm, b: 0.0, x: edge[0] + l.plot_origin_x, y: edge[1] + l.plot_origin_y })
        }
        None => {
            let b = content();
            let b = if b[0].is_finite() { b } else { [0.0, 0.0, 200.0, 287.0] }; // an empty one: an A4
            let (w, h) = (b[2] - b[0], b[3] - b[1]);
            let mm = if w.max(h) < 60.0 { 25.4 } else { 1.0 };
            ([w * mm + 10.0, h * mm + 10.0], Place { a: mm, b: 0.0, x: 5.0 - b[0] * mm, y: 5.0 - b[1] * mm })
        }
    };
    let style = l.plot_style_sheet.to_ascii_lowercase();
    let colors = if style.contains("mono") || style.contains("black") {
        Some(Colors::Black)
    } else if style.contains("gray") || style.contains("grey") {
        Some(Colors::Grey)
    } else {
        None
    };
    Sheet { name: l.name.clone(), block, size, place, viewports, colors }
}

fn frame_of(v: &Viewport) -> [f64; 4] {
    [v.center.x - v.width / 2.0, v.center.y - v.height / 2.0, v.center.x + v.width / 2.0, v.center.y + v.height / 2.0]
}

/// The model as a viewport puts it into the paper space.
fn look_of(v: &Viewport) -> Place {
    let k = 1.0 / layout::scale_of(v);
    let (s, c) = v.twist_angle.sin_cos();
    let from = [v.view_target.x + v.view_center.x, v.view_target.y + v.view_center.y];
    let turn = Place { a: c * k, b: s * k, x: 0.0, y: 0.0 };
    let [x, y] = turn.at(from[0], from[1]);
    Place { x: v.center.x - x, y: v.center.y - y, ..turn }
}

/// What a grid of pages needs: how many, and where the first begins.
fn grid(need: f64, room: f64) -> usize {
    if need <= room + 0.01 { 1 } else { ((need - OVERLAP) / (room - OVERLAP) - 1e-6).ceil().max(1.0) as usize }
}

fn letter(mut n: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (n % 26) as u8) as char);
        if n < 26 {
            return out;
        }
        n = n / 26 - 1;
    }
}

impl<'a> Plan<'a> {
    pub fn of(doc: &'a CadDocument, index: &PickIndex, v: &Value) -> Result<Plan<'a>, ApiErr> {
        let code = doc.header.insertion_units;
        let known = matches!(code, 1..=18);
        let asked = number(v, "unit")?;
        let unit = asked.unwrap_or_else(|| 1.0 / crate::linetypes::units_per_mm(code));
        let imperial = matches!(code, 1 | 2 | 10);
        let colors = match v.get("colors").and_then(Value::as_str) {
            None | Some("own") => None,
            Some("color") => Some(Colors::Own),
            Some("black") => Some(Colors::Black),
            Some("grey") => Some(Colors::Grey),
            Some(c) => return Err(Refusal::bad("no_such_value", format!("\"colors\" is own, color, black or grey, not {c}")).param("colors").into()),
        };
        let mut plan = Plan {
            pages: Vec::new(), sheets: Vec::new(), unit, unit_unknown: !known && asked.is_none(), imperial, scale: None, middle: None, tiles: [1, 1], hidden: unprinted(doc, v), colors, called: None, framed: false,
        };
        match v.get("sheets") {
            None | Some(Value::Null) => match framed(doc, v) {
                Some((stand, called)) => plan.on_its_paper(&stand, called, v.get("colors").is_none_or(Value::is_null)),
                None => plan.model(index, v)?,
            },
            Some(which) => plan.sheets(doc, which, v)?,
        }
        Ok(plan)
    }

    /// A drawing that is one sheet with a frame: its own paper, its own scale, nothing round it.
    fn on_its_paper(&mut self, stand: &Stand, called: Option<String>, own: bool) {
        let size = stand.paper.size;
        let k = 1.0 / stand.k;
        self.unit = 1.0;
        self.scale = Some(stand.k);
        self.framed = true;
        self.middle = Some([stand.corner[0] + size[0] * stand.k / 2.0, stand.corner[1] + size[1] * stand.k / 2.0]);
        self.called = called;
        // drawings of buildings are black, whatever colours their layers have on the screen (5.1.4 of ГОСТ Р 21.101-2026)
        self.colors = self.colors.or(own.then_some(Colors::Black));
        let place = Place { a: k, b: 0.0, x: -stand.corner[0] * k, y: -stand.corner[1] * k };
        self.pages.push(Page { source: Source::Model, size, window: [0.0, 0.0, size[0], size[1]], place, tile: None, joins: [false; 4], strip: false });
    }

    fn model(&mut self, index: &PickIndex, v: &Value) -> Result<(), ApiErr> {
        let hidden = self.hidden.clone();
        let boxes = || index.scene.prims.iter().zip(&index.bbox).filter(|(p, b)| !hidden.contains(&prim_meta(p).l) && b[0].is_finite());
        let area = match numbers::<4>(v, "area")? {
            Some(a) => [a[0].min(a[2]), a[1].min(a[3]), a[0].max(a[2]), a[1].max(a[3])],
            None => {
                let mut all = NOTHING;
                boxes().for_each(|(_, b)| grow(&mut all, b));
                // a few things far away would make the drawing a speck
                match index.scene.view_bounds {
                    Some(near) => [all[0].max(near[0]), all[1].max(near[1]), all[2].min(near[2]), all[3].min(near[3])],
                    None => all,
                }
            }
        };
        if !area.iter().all(|x| x.is_finite()) || area[2] < area[0] || area[3] < area[1] {
            return Err(bad("nothing_to_print", "there is nothing to print here"));
        }
        let strip = truth(v, "strip") != Some(false);
        let paper = paper(v)?.unwrap_or(PAPERS[0].1);
        let margin = number(v, "margin")?.unwrap_or(MARGIN).min(paper[0].min(paper[1]) / 4.0);
        let foot = margin + if strip { STRIP } else { 0.0 };
        let room = |p: [f64; 2]| [p[0] - 2.0 * margin, p[1] - margin - foot];
        let (w, h) = ((area[2] - area[0]) * self.unit, (area[3] - area[1]) * self.unit);
        let ways: Vec<[f64; 2]> = match v.get("landscape").and_then(Value::as_bool) {
            Some(wide) => vec![turned(paper, wide)],
            None => vec![turned(paper, false), turned(paper, true)],
        };
        let fits = |p: [f64; 2]| (w / room(p)[0]).max(h / room(p)[1]);
        let tiles = truth(v, "tiles") == Some(true);
        let scale = match number(v, "scale")? {
            Some(s) => s,
            None => {
                let need = ways.iter().map(|p| fits(*p)).fold(f64::INFINITY, f64::min).max(1e-6);
                if truth(v, "fit") == Some(true) {
                    need
                } else {
                    let list: &[f64] = if self.imperial { &IMPERIAL } else { &METRIC };
                    list.iter().copied().find(|s| *s >= need * (1.0 - 1e-9)).unwrap_or(need)
                }
            }
        };
        let (w, h) = (w / scale, h / scale);
        let count = |p: [f64; 2]| if tiles { [grid(w, room(p)[0]), grid(h, room(p)[1])] } else { [1, 1] };
        // the way round that takes fewer pages, then the one with more room to spare
        let best = |a: &&[f64; 2], b: &&[f64; 2]| {
            let n = |p: [f64; 2]| count(p)[0] * count(p)[1];
            n(**a).cmp(&n(**b)).then(fits(**a).total_cmp(&fits(**b)))
        };
        let size = *ways.iter().min_by(best).expect("one or two");
        let [cols, rows] = count(size);
        if cols.saturating_mul(rows) > MOST_PAGES {
            return Err(bad("too_many_pages", format!("this scale takes {} pages, the most is {MOST_PAGES}", cols.saturating_mul(rows))));
        }
        let middle = numbers::<2>(v, "center")?.unwrap_or([(area[0] + area[2]) / 2.0, (area[1] + area[3]) / 2.0]);
        let k = self.unit / scale;
        self.scale = Some(scale);
        self.middle = Some(middle);
        self.tiles = [cols, rows];
        let window = [margin, foot, size[0] - margin, size[1] - margin];
        let step = [window[2] - window[0] - OVERLAP, window[3] - window[1] - OVERLAP];
        for row in 0..rows {
            for col in 0..cols {
                // how far the middle of this page is from the middle of all
                let off = [(col as f64 - (cols - 1) as f64 / 2.0) * step[0], ((rows - 1) as f64 / 2.0 - row as f64) * step[1]];
                let page = Page {
                    source: Source::Model,
                    size,
                    window,
                    place: Place { a: k, b: 0.0, x: (window[0] + window[2]) / 2.0 - off[0] - k * middle[0], y: (window[1] + window[3]) / 2.0 - off[1] - k * middle[1] },
                    tile: (cols * rows > 1).then(|| format!("{}{}", letter(row), col + 1)),
                    joins: [col > 0, row + 1 < rows, col + 1 < cols, row > 0],
                    strip,
                };
                let shows = page.shows();
                if cols * rows == 1 || boxes().any(|(_, b)| meets(b, &shows)) {
                    self.pages.push(page);
                }
            }
        }
        Ok(())
    }

    fn sheets(&mut self, doc: &'a CadDocument, which: &Value, v: &Value) -> Result<(), ApiErr> {
        let all = layout::of_paper(doc);
        let names: Vec<String> = match which {
            Value::String(s) if s == "all" => all.iter().map(|(l, _)| l.name.clone()).collect(),
            Value::String(s) => vec![s.clone()],
            _ => which.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        };
        let every = which == "all";
        let paper = paper(v)?;
        let tiles = truth(v, "tiles") == Some(true);
        let margin = number(v, "margin")?.unwrap_or(MARGIN);
        for name in &names {
            let Some((l, block)) = all.iter().find(|(l, _)| l.name == *name).or_else(|| all.iter().find(|(l, _)| l.name.eq_ignore_ascii_case(name))) else {
                let has: Vec<&str> = all.iter().map(|(l, _)| l.name.as_str()).collect();
                let has = if has.is_empty() { "none".to_string() } else { has.join(", ") };
                return Err(Refusal::new("not_found", "no_such_layout", format!("the drawing has no layout {name} (it has: {has})")).param("sheets").into());
            };
            // a sheet that nobody has drawn on is no page of the file
            if every && !is_used(doc, block) {
                continue;
            }
            let sheet = sheet_of(doc, l, block.clone());
            let source = Source::Sheet(self.sheets.len());
            let own = sheet.size;
            match paper {
                None => self.pages.push(Page { source, size: own, window: [0.0, 0.0, own[0], own[1]], place: sheet.place, tile: None, joins: [false; 4], strip: false }),
                Some(p) => {
                    let wide = v.get("landscape").and_then(Value::as_bool).unwrap_or(own[0] > own[1]);
                    let size = turned(p, wide);
                    let same = (own[0] - size[0]).abs() < 1.0 && (own[1] - size[1]).abs() < 1.0;
                    let margin = if same { 0.0 } else { margin.min(size[0].min(size[1]) / 4.0) };
                    let window = [margin, margin, size[0] - margin, size[1] - margin];
                    let room = [window[2] - window[0], window[3] - window[1]];
                    let (k, [cols, rows]) = if tiles { (1.0, [grid(own[0], room[0]), grid(own[1], room[1])]) } else { ((room[0] / own[0]).min(room[1] / own[1]).min(1.0), [1, 1]) };
                    if cols * rows > MOST_PAGES {
                        return Err(bad("too_many_pages", format!("the sheet {name} takes {} pages, the most is {MOST_PAGES}", cols * rows)));
                    }
                    for row in 0..rows {
                        for col in 0..cols {
                            let off = [(col as f64 - (cols - 1) as f64 / 2.0) * (room[0] - OVERLAP), ((rows - 1) as f64 / 2.0 - row as f64) * (room[1] - OVERLAP)];
                            let put = Place { a: k, b: 0.0, x: size[0] / 2.0 - off[0] - k * own[0] / 2.0, y: size[1] / 2.0 - off[1] - k * own[1] / 2.0 };
                            self.pages.push(Page {
                                source, size, window,
                                place: sheet.place.then(&put),
                                tile: (cols * rows > 1).then(|| format!("{}{}", letter(row), col + 1)),
                                joins: [col > 0, row + 1 < rows, col + 1 < cols, row > 0],
                                strip: false,
                            });
                        }
                    }
                }
            }
            self.sheets.push(sheet);
        }
        Ok(())
    }

    /// How many millimetres of the house one of the paper is, where a page shows the model (its viewports: one each).
    fn scales(&self, page: &Page) -> Vec<([f64; 4], f64)> {
        let on_page = |r: [f64; 4], p: &Place| {
            let (a, b) = (p.at(r[0], r[1]), p.at(r[2], r[3]));
            [a[0].max(page.window[0]), a[1].max(page.window[1]), b[0].min(page.window[2]), b[1].min(page.window[3])]
        };
        match page.source {
            Source::Model => vec![(page.window, self.unit / page.place.k())],
            Source::Sheet(i) => self.sheets[i]
                .viewports
                .iter()
                .map(|v| (on_page(frame_of(v), &page.place), self.unit * layout::scale_of(v) / page.place.k()))
                .filter(|(r, _)| r[2] > r[0] && r[3] > r[1])
                .collect(),
        }
    }

    pub fn json(&self) -> Value {
        let pages: Vec<Value> = self
            .pages
            .iter()
            .map(|p| {
                let mut o = json!({"paper": p.size, "window": p.window, "shows": p.shows(), "k": p.place.k()});
                if let Source::Sheet(i) = p.source {
                    o["sheet"] = json!(self.sheets[i].name);
                    o["own"] = json!(self.sheets[i].size);
                    o["scales"] = json!(self.scales(p).iter().map(|s| s.1).collect::<Vec<_>>());
                }
                if let Some(t) = &p.tile {
                    o["tile"] = json!(t);
                }
                o
            })
            .collect();
        json!({"pages": pages, "scale": self.scale, "center": self.middle, "tiles": self.tiles, "unit": self.unit, "unit_unknown": self.unit_unknown, "imperial": self.imperial})
    }
}

/// `plot`: the pages as they would be, without a file. With `about: true` only what can be chosen: the papers, the scales,
/// the sheets.
pub(crate) fn plot(doc: &CadDocument, index: &PickIndex, v: &Value) -> Result<Value, ApiErr> {
    if truth(v, "about") == Some(true) {
        let imperial = matches!(doc.header.insertion_units, 1 | 2 | 10);
        let sheets: Vec<Value> = layout::of_paper(doc).into_iter().filter(|(_, b)| is_used(doc, b)).map(|(l, b)| sheet_of(doc, l, b)).map(|s| json!({"name": s.name, "paper": s.size, "viewports": s.viewports.len()})).collect();
        let papers: Vec<Value> = PAPERS.iter().map(|(n, s)| json!({"name": n, "size": s})).collect();
        return Ok(json!({"papers": papers, "scales": if imperial { IMPERIAL.to_vec() } else { METRIC.to_vec() }, "sheets": sheets, "imperial": imperial,
                         "unit_unknown": !matches!(doc.header.insertion_units, 1..=18),
                         "framed": framed(doc, &json!({})).map(|(s, _)| json!({"paper": s.paper.name, "size": s.paper.size, "scale": s.k}))}));
    }
    let plan = Plan::of(doc, index, v)?;
    if plan.pages.is_empty() {
        return Err(bad("nothing_to_print", "there is nothing to print here"));
    }
    Ok(plan.json())
}
