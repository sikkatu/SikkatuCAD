// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The pages of a [`Plan`] as a PDF. Lines are lines and letters are letters, each layer of the drawing can be switched off
//! in the file, and a program that measures in PDF files finds the scale of every part of a page (`/VP`, `/Measure`).

use std::collections::HashMap;
use std::fmt::Write as _;

use acadrust::entities::{EntityType, Viewport};
use acadrust::types::{Color, Handle};
use acadrust::CadDocument;
use serde_json::{json, Value};

use super::report::{self, Shown};
use super::{frame_of, look_of, meets, Page, Plan, Source, NOTHING, OVERLAP};
use crate::layout;
use crate::pdf::ink::{Colors, Ink, Place, Style};
use crate::pdf::letters::Letters;
use crate::pdf::{self, n, text, Id, Pdf, MM};
use crate::scene::{Meta, Prim, Scene};
use crate::scene_emit::{self, prim_meta, Frozen};
use crate::sheet::links::Link;
use crate::snap::PickIndex;

const BLACK: u32 = 0;
const GREY: u32 = 0x60_6060;
const PALE: u32 = 0xA8_A8A8;

/// From millimetres of a page to its points.
const TO_POINTS: Place = Place { a: MM, b: 0.0, x: 0.0, y: 0.0 };

fn points(r: [f64; 4]) -> [f64; 4] {
    r.map(|v| v * MM)
}

/// The words on the pages that are no part of the drawing, and the point of a fraction; the app gives them in its language.
pub(super) struct Words(Value);

impl Words {
    pub fn get(&self, key: &'static str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or(key)
    }
}

/// Which of the white fills are meant to be white. A scene is made for a dark sheet: number 7 is white there and black on
/// paper, but a mask that somebody has painted in white stays white.
struct Whites<'a> {
    doc: &'a CadDocument,
    seen: HashMap<String, bool>,
}

impl Whites<'_> {
    fn has(&mut self, m: &Meta) -> bool {
        if m.col != 0xFFFFFF {
            return false;
        }
        if let Some(known) = self.seen.get(&m.h) {
            return *known;
        }
        let white = |c: &Color| !matches!(c, Color::Index(7) | Color::ByLayer | Color::ByBlock | Color::None);
        let of_layer = |name: &str| self.doc.layers.get(name).is_some_and(|l| white(&l.color));
        // the parts of a block may say "as the block", and the block "as its layer"
        let mut answer = false;
        for h in m.h.rsplit('/') {
            let e = u64::from_str_radix(h, 16).ok().and_then(|x| self.doc.get_entity(Handle::from(x)));
            match e.map(|e| e.common()) {
                Some(c) if matches!(c.color, Color::ByBlock) => continue,
                Some(c) if matches!(c.color, Color::ByLayer) => answer = of_layer(&m.l),
                Some(c) => answer = white(&c.color),
                None => {}
            }
            break;
        }
        self.seen.insert(m.h.clone(), answer);
        answer
    }
}

/// A picture of a drawing that is larger, in bytes, is left out of a PDF.
const LARGEST_PICTURE: u64 = 60_000_000;

/// Everything that goes into the file besides the pages.
#[derive(Default)]
pub(super) struct Shared {
    /// The layers that can be switched, with what each is called on a page.
    layers: Vec<(String, Id)>,
    number: HashMap<String, usize>,
    pictures: Vec<Id>,
    /// The pictures of the drawing by the files they are in; `None`: a file that cannot be put into a PDF.
    laid: HashMap<String, Option<usize>>,
    pub files: Vec<(String, Id)>,
}

impl Shared {
    fn layer(&mut self, pdf: &mut Pdf, name: &str) -> usize {
        if let Some(i) = self.number.get(name) {
            return *i;
        }
        let id = pdf.add(format!("<</Type/OCG/Name {}>>", text(name)));
        self.layers.push((name.to_string(), id));
        self.number.insert(name.to_string(), self.layers.len() - 1);
        self.layers.len() - 1
    }

    pub fn picture(&mut self, id: Id) -> usize {
        self.pictures.push(id);
        self.pictures.len() - 1
    }
}

/// The file on its way.
pub(super) struct Book<'a> {
    pub doc: &'a CadDocument,
    pub index: &'a PickIndex,
    pub plan: &'a Plan<'a>,
    pub words: Words,
    pub pdf: Pdf,
    pub shared: Shared,
    whites: Whites<'a>,
    tree: Id,
    resources: Id,
    pages: Vec<(Id, String)>,
    /// Where the pin of a note is: the page, and the point on it.
    pins: HashMap<String, (Id, [f64; 2])>,
}

/// What the title of a page and its strip say.
struct Says {
    title: String,
    date: String,
}

impl<'a> Book<'a> {
    /// A page; `more` is what its dictionary has besides the usual.
    pub fn add_page(&mut self, id: Id, size: [f64; 2], content: &[u8], notes: &[Id], more: &str, called: String) {
        leaf(&mut self.pdf, [self.tree, self.resources], id, size, content, notes, more);
        self.pages.push((id, called));
    }

    /// The primitives of a scene that a window of the page shows. `frozen` hides layers for this part only.
    pub fn draw(&mut self, ink: &mut Ink, scene: &Scene, boxes: Option<&[[f64; 4]]>, place: &Place, window: [f64; 4], frozen: &mut Frozen, style: &Style) {
        let to = place.then(&TO_POINTS);
        let seen = shown_by(place, window);
        for (i, p) in scene.prims.iter().enumerate() {
            let b = boxes.map_or_else(|| crate::draw_ops::prim_bbox(p), |b| b[i]);
            let m = prim_meta(p);
            if !meets(&b, &seen) || self.plan.hidden.contains(&m.l) || frozen.hides(self.doc, m).is_some() {
                continue;
            }
            let layer = self.shared.layer(&mut self.pdf, &m.l);
            ink.on_layer(Some(layer));
            let white = self.whites.has(m);
            if let Prim::Image { at, edge, file, .. } = p {
                if let Some(n) = self.laid(file) {
                    let of = |v: &[f64]| -> Vec<[f64; 2]> { v.chunks_exact(3).map(|c| to.at(c[0], c[1])).collect() };
                    if let [a, b, c] = of(at)[..] {
                        ink.laid(n, [a, b, c], &of(edge));
                    }
                }
                continue;
            }
            ink.prim(p, &to, style, white);
        }
        ink.on_layer(None);
    }

    /// The number of the picture in this file.
    fn laid(&mut self, file: &str) -> Option<usize> {
        if let Some(n) = self.shared.laid.get(file) {
            return *n;
        }
        let small = std::fs::metadata(file).is_ok_and(|f| f.len() <= LARGEST_PICTURE);
        let n = small.then(|| std::fs::read(file).ok()).flatten().and_then(|b| report::picture(self, &b)).map(|p| p.n);
        self.shared.laid.insert(file.to_string(), n);
        n
    }

    /// What a page shows of the drawing. `window`: the part of the paper that it is seen in.
    pub fn draw_source(&mut self, ink: &mut Ink, source: Source, place: &Place, window: [f64; 4], weight: f64) {
        let hidden = |b: &Book| Frozen::new(b.doc.layers.iter().filter(|l| l.flags.frozen).map(|l| l.name.clone()));
        let index = self.index;
        match source {
            Source::Model => {
                let style = Style { colors: self.plan.colors.unwrap_or(Colors::Own), weight, dashes: None, stretch: true };
                ink.clip(points(window));
                let mut frozen = hidden(self);
                self.draw(ink, &index.scene, Some(&index.bbox), place, window, &mut frozen, &style);
                ink.unclip();
            }
            Source::Sheet(i) => {
                let plan = self.plan;
                let sheet = &plan.sheets[i];
                let colors = plan.colors.or(sheet.colors).unwrap_or(Colors::Own);
                // a sheet that is printed smaller has thinner lines
                let weight = weight * place.k() / sheet.place.k();
                let by_paper = self.doc.header.paper_space_linetype_scaling;
                for v in &sheet.viewports {
                    let frame = frame_of(v);
                    let (a, b) = (place.at(frame[0], frame[1]), place.at(frame[2], frame[3]));
                    let part = [a[0].max(window[0]), a[1].max(window[1]), b[0].min(window[2]), b[1].min(window[3])];
                    if part[2] <= part[0] || part[3] <= part[1] {
                        continue;
                    }
                    ink.clip(points(part));
                    if let Some(edge) = outline_of(self.doc, v) {
                        ink.clip_to(&edge.iter().map(|p| place.then(&TO_POINTS).at(p[0], p[1])).collect::<Vec<_>>());
                    }
                    let style = Style { colors, weight, dashes: by_paper.then_some(place.k() * MM), stretch: false };
                    let mut frozen = Frozen::new(layout::frozen_names(self.doc, v).into_iter().chain(self.doc.layers.iter().filter(|l| l.flags.frozen).map(|l| l.name.clone())));
                    self.draw(ink, &index.scene, Some(&index.bbox), &look_of(v).then(place), part, &mut frozen, &style);
                    ink.unclip();
                }
                // the frames of the viewports are lines of their layers, most often one that is not printed
                let mut own = scene_emit::build_scene_of(self.doc, crate::scene_more::block_in_order(self.doc, &sheet.block).into_iter().filter(|e| !matches!(e, EntityType::Viewport(_))), scene_emit::MAX_PRIMS);
                let frames = sheet.viewports.iter().filter(|v| outline_of(self.doc, v).is_none()).map(|v| {
                    let f = frame_of(v);
                    let layer = own.layers.iter().find(|x| x.name == v.common.layer);
                    let col = crate::aci::rgb(&v.common.color).or(layer.map(|l| l.color)).unwrap_or(0xFFFFFF);
                    let meta = Meta { h: format!("{:X}", v.common.handle.value()), l: v.common.layer.clone(), col, ty: "VIEWPORT".into(), lw: crate::scene::DEFAULT_LINE_WEIGHT, ..Meta::default() };
                    Prim::Poly { p: vec![f[0], f[1], 0.0, f[2], f[1], 0.0, f[2], f[3], 0.0, f[0], f[3], 0.0], closed: true, meta }
                });
                let frames: Vec<Prim> = frames.collect();
                own.prims.splice(0..0, frames);
                let style = Style { colors, weight, dashes: None, stretch: false };
                ink.clip(points(window));
                let mut frozen = hidden(self);
                self.draw(ink, &own, None, place, window, &mut frozen, &style);
                ink.unclip();
            }
        }
    }

    /// Where a place of the drawing is on a page: once for the model, once for each viewport that shows it.
    pub fn on_page(&self, source: Source, place: &Place, window: [f64; 4], at: [f64; 2], sheet: Option<&str>) -> Vec<Place> {
        let sees = |p: &Place, w: [f64; 4]| {
            let q = p.at(at[0], at[1]);
            q[0] >= w[0] && q[0] <= w[2] && q[1] >= w[1] && q[1] <= w[3]
        };
        match (source, sheet) {
            (Source::Model, None) => Some(*place).filter(|p| sees(p, window)).into_iter().collect(),
            (Source::Sheet(i), Some(s)) if self.plan.sheets[i].name == s => Some(*place).filter(|p| sees(p, window)).into_iter().collect(),
            (Source::Sheet(i), None) => self.plan.sheets[i]
                .viewports
                .iter()
                .filter_map(|v| {
                    let f = frame_of(v);
                    let (a, b) = (place.at(f[0], f[1]), place.at(f[2], f[3]));
                    let part = [a[0].max(window[0]), a[1].max(window[1]), b[0].min(window[2]), b[1].min(window[3])];
                    Some(look_of(v).then(place)).filter(|p| sees(p, part))
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// A mark that leads to the pin of a note, if a page has one.
    pub fn link(&mut self, guid: &str, r: [f64; 4]) -> Option<Id> {
        let (page, at) = *self.pins.get(guid)?;
        Some(self.pdf.add(format!("<</Type/Annot/Subtype/Link/Rect{}/F 4/Border[0 0 0]/Dest[{page} 0 R/XYZ {} {} 2]>>", pdf::rect(points(r)), n((at[0] - 50.0).max(0.0) * MM), n((at[1] + 40.0) * MM))))
    }

    fn page(&mut self, letters: &mut Letters, i: usize, says: &Says, notes: &[Shown], id: Option<Id>, leads: &[Id]) {
        let plan = self.plan;
        let p = &plan.pages[i];
        let id = id.unwrap_or_else(|| self.pdf.reserve());
        let mut ink = Ink::new(letters);
        self.draw_source(&mut ink, p.source, &p.place, p.window, 1.0);
        let mut marks = leads.to_vec();
        if !notes.is_empty() {
            let name = self.words.get("notes").to_string();
            let layer = self.shared.layer(&mut self.pdf, &name);
            for s in notes {
                let Some(spot) = &s.note.spot else { continue };
                for place in self.on_page(p.source, &p.place, p.window, spot.at, spot.sheet.as_deref()) {
                    let r = report::pin(&mut ink, s, &place, p.window, Some(layer));
                    marks.push(report::mark(&mut self.pdf, s, r));
                    self.pins.entry(s.note.guid.clone()).or_insert((id, [r[0], r[3]]));
                }
            }
        }
        self.joins(&mut ink, p);
        if p.strip {
            self.strip(&mut ink, p, i, says);
        } else if let Some(t) = &p.tile {
            let row = format!("{} · {t} · {}/{}", self.name_of(p), i + 1, plan.pages.len());
            ink.text(&row, [p.window[0] * MM, 2.0 * MM], 1.8 * MM, 0.0, None, GREY);
        }
        let measures: Vec<String> = plan.scales(p).iter().map(|(r, mm)| self.measure(*r, *mm)).collect();
        let more = if measures.is_empty() || plan.unit_unknown { String::new() } else { format!("/VP[{}]", measures.concat()) };
        let called = match (&p.tile, p.source) {
            (Some(t), _) => format!("{} {t}", self.name_of(p)),
            _ => self.name_of(p),
        };
        let content = ink.finish();
        self.add_page(id, p.size, &content, &marks, &more, called);
    }

    fn name_of(&self, p: &Page) -> String {
        match p.source {
            Source::Model => self.plan.called.clone().or_else(|| self.plan.scale.map(ratio)).unwrap_or_default(),
            Source::Sheet(i) => self.plan.sheets[i].name.clone(),
        }
    }

    /// What a program that measures needs to know of a part of a page: `mm` of the house in one of the paper.
    fn measure(&self, r: [f64; 4], mm: f64) -> String {
        let (unit, square, k, parts) = if self.plan.imperial {
            ("ft", "sq ft", 1.0 / 304.8, "<</Type/NumberFormat/U(ft)/C 1/F/D/D 1>><</Type/NumberFormat/U(in)/C 12/F/F/D 8>>".to_string())
        } else {
            ("m", "m\\262", 0.001, "<</Type/NumberFormat/U(m)/C 1/F/D/D 1000>>".to_string())
        };
        format!(
            "<</Type/Viewport/BBox{}/Measure<</Type/Measure/Subtype/RL/R({})/X[<</Type/NumberFormat/U({unit})/C {:.9}/F/D/D 1000>>]/D[{parts}]/A[<</Type/NumberFormat/U({square})/C 1/F/D/D 100>>]>>>>",
            pdf::rect(points(r)), ratio(mm), mm / MM * k,
        )
    }

    /// Where a page is cut, and which one follows there.
    fn joins(&self, ink: &mut Ink, p: &Page) {
        let Some(tile) = &p.tile else { return };
        let w = p.window;
        let half = OVERLAP / 2.0;
        let cut = [[w[0] + half, w[1], w[0] + half, w[3]], [w[0], w[1] + half, w[2], w[1] + half], [w[2] - half, w[1], w[2] - half, w[3]], [w[0], w[3] - half, w[2], w[3] - half]];
        for (c, _) in cut.iter().zip(p.joins).filter(|x| x.1) {
            ink.dashed([[c[0] * MM, c[1] * MM], [c[2] * MM, c[3] * MM]], PALE, 0.1, [2.0, 2.0]);
        }
        let row = tile.trim_end_matches(|c: char| c.is_ascii_digit());
        let col: usize = tile[row.len()..].parse().unwrap_or(1);
        let middle = (w[1] + w[3]) / 2.0 * MM;
        if p.joins[0] {
            ink.text(&format!("{row}{}", col - 1), [(w[0] - 1.2) * MM, middle], 2.0 * MM, 90.0, None, GREY);
        }
        if p.joins[2] {
            ink.text(&format!("{row}{}", col + 1), [(w[2] + 3.2) * MM, middle], 2.0 * MM, 90.0, None, GREY);
        }
    }

    /// The foot of a page of the model: whose it is, its scale, and a ruler that shows whether the printer kept it.
    fn strip(&self, ink: &mut Ink, p: &Page, i: usize, says: &Says) {
        let plan = self.plan;
        let scale = plan.scale.unwrap_or(1.0);
        let (left, right, top) = (p.window[0], p.window[2], p.window[1] - 2.0);
        let wide = right - left;
        ink.line(&[[left * MM, top * MM], [right * MM, top * MM]], false, GREY, 0.18);
        // the ruler: whole centimetres of paper below, what they are of the house above
        let (long, step, part) = if plan.imperial {
            let inches = [4.0, 2.0, 1.0].into_iter().find(|x| x * 25.4 <= wide * 0.55).unwrap_or(1.0);
            (inches * 25.4, 12.7, format!("{} {}", inches, self.words.get("in")))
        } else {
            let mm = [100.0, 50.0, 20.0, 10.0].into_iter().find(|x| *x <= wide * 0.55).unwrap_or(10.0);
            (mm, 10.0, format!("{mm} {}", self.words.get("mm")))
        };
        let from = right - long - 0.2;
        let y = top - 6.4;
        let size = 1.9;
        let steps = (long / step).round() as usize;
        for s in 0..steps {
            let (a, b) = (from + s as f64 * step, from + (s + 1) as f64 * step);
            let r = [[a * MM, y * MM], [b * MM, y * MM], [b * MM, (y + 1.4) * MM], [a * MM, (y + 1.4) * MM]];
            if s % 2 == 0 {
                ink.area(&r, BLACK);
            }
            ink.line(&r, true, BLACK, 0.13);
        }
        let house = if plan.unit_unknown { String::new() } else { self.length(long * scale) };
        let width = |s: &str| crate::font::text_width(s, size);
        ink.text("0", [from * MM, (y + 2.4) * MM], size * MM, 0.0, None, BLACK);
        ink.text(&house, [(right - width(&house)) * MM, (y + 2.4) * MM], size * MM, 0.0, None, BLACK);
        ink.text(&part, [(right - width(&part)) * MM, (y - 2.9) * MM], size * MM, 0.0, None, GREY);
        // the name, and which page of the whole this is
        let mut x = left;
        if let Some(tile) = &p.tile {
            x = self.map(ink, p, x, top) + 2.0;
            let high = 3.6;
            ink.text(tile, [x * MM, (top - 5.6) * MM], high * MM, 0.0, None, BLACK);
            x += crate::font::text_width(tile, high) + 3.0;
        }
        let room = from - 5.0 - x;
        let fit = |s: &str, cap: f64| {
            let w = crate::font::text_width(s, cap);
            if w > room { cap * room / w } else { cap }
        };
        let cap = fit(&says.title, 2.7);
        ink.text(&says.title, [x * MM, (top - 4.6) * MM], cap * MM, 0.0, None, BLACK);
        let mut row = vec![self.scale_text(scale)];
        row.extend(Some(says.date.clone()).filter(|d| !d.is_empty()));
        if plan.pages.len() > 1 {
            row.push(format!("{}/{}", i + 1, plan.pages.len()));
        }
        let row = row.join("  ·  ");
        let cap = fit(&row, 2.1);
        ink.text(&row, [x * MM, (top - 9.2) * MM], cap * MM, 0.0, None, GREY);
    }

    /// A small picture of how the pages lie, this one black; how far it goes to the right.
    fn map(&self, ink: &mut Ink, p: &Page, x: f64, top: f64) -> f64 {
        let [cols, rows] = self.plan.tiles;
        let (w, h) = (p.window[2] - p.window[0], p.window[3] - p.window[1]);
        let k = (10.0 / (cols as f64 * w)).max(0.0).min(8.4 / (rows as f64 * h));
        let (w, h) = (w * k, h * k);
        let all: Vec<&str> = self.plan.pages.iter().filter_map(|q| q.tile.as_deref()).collect();
        for row in 0..rows {
            for col in 0..cols {
                let name = format!("{}{}", super::letter(row), col + 1);
                let (a, b) = (x + col as f64 * w, top - 1.4 - (row + 1) as f64 * h);
                let r = [[a * MM, b * MM], [(a + w) * MM, b * MM], [(a + w) * MM, (b + h) * MM], [a * MM, (b + h) * MM]];
                if p.tile.as_deref() == Some(&name) {
                    ink.area(&r, BLACK);
                } else if !all.contains(&name.as_str()) {
                    ink.area(&r, 0xDD_DDDD); // nothing is there, so there is no such page
                }
                ink.line(&r, true, GREY, 0.1);
            }
        }
        x + cols as f64 * w
    }

    fn scale_text(&self, scale: f64) -> String {
        let r = ratio(scale);
        // 1/4" = 1'-0" is what a drawing in feet calls 1:48
        let inch = 12.0 / scale;
        let eighths = inch * 32.0;
        if !self.plan.imperial || (eighths - eighths.round()).abs() > 1e-6 || eighths < 1.0 {
            return r;
        }
        let (mut a, mut b) = (eighths.round() as u64, 32u64);
        while a % 2 == 0 && b > 1 {
            (a, b) = (a / 2, b / 2);
        }
        let part = match (a / b, a % b) {
            (w, 0) => format!("{w}"),
            (0, _) => format!("{a}/{b}"),
            (w, r) => format!("{w} {r}/{b}"),
        };
        format!("{part}\" = 1'-0\"  ({r})")
    }

    /// A length of the house for people.
    fn length(&self, mm: f64) -> String {
        let short = |v: f64| short(v).replace('.', self.words.get("."));
        if self.plan.imperial {
            let feet = mm / 304.8;
            return if feet >= 1.0 { format!("{} {}", short(feet), self.words.get("ft")) } else { format!("{} {}", short(feet * 12.0), self.words.get("in")) };
        }
        if mm >= 1000.0 { format!("{} {}", short(mm / 1000.0), self.words.get("m")) } else { format!("{} {}", short(mm), self.words.get("mm")) }
    }
}

/// A number with three places at most.
fn short(v: f64) -> String {
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `1:50`; larger than the house is `2:1`.
pub(super) fn ratio(scale: f64) -> String {
    let whole = |v: f64| if (v - v.round()).abs() < 1e-6 * v.max(1.0) { format!("{}", v.round()) } else if v >= 100.0 { format!("{v:.0}") } else { short((v * 10.0).round() / 10.0) };
    if scale >= 1.0 { format!("1:{}", whole(scale)) } else { format!("{}:1", whole(1.0 / scale)) }
}

fn shown_by(place: &Place, window: [f64; 4]) -> [f64; 4] {
    // back from the paper: the box of the four corners of the window
    let k2 = place.a * place.a + place.b * place.b;
    let back = |x: f64, y: f64| {
        let (x, y) = (x - place.x, y - place.y);
        [(place.a * x + place.b * y) / k2, (place.a * y - place.b * x) / k2]
    };
    [[0, 1], [2, 1], [2, 3], [0, 3]].iter().map(|c| back(window[c[0]], window[c[1]])).fold(NOTHING, |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// The edge of a viewport that is no rectangle: a polyline or a circle of the sheet.
fn outline_of(doc: &CadDocument, v: &Viewport) -> Option<Vec<[f64; 2]>> {
    let edge = doc.get_entity(v.clip_boundary_handle).filter(|_| v.clip_boundary_handle.value() != 0)?;
    let scene = scene_emit::build_scene_of(doc, std::iter::once(edge), 1000);
    match scene.prims.first()? {
        Prim::Poly { p, .. } if p.len() >= 9 => Some(p.chunks_exact(3).map(|c| [c[0], c[1]]).collect()),
        Prim::Circle { c, r, .. } => Some((0..72).map(|i| (i as f64 * 5.0).to_radians()).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]).collect()),
        _ => None,
    }
}

/// The file and what to say of it. `path` is the drawing.
pub(crate) fn file(doc: &CadDocument, index: &PickIndex, v: &Value, path: &str) -> Result<(Vec<u8>, Value), crate::view::ApiErr> {
    files(&[(doc, index)], &[], v, path)
}

/// The same of several drawings, one after the other in one file: the sheets of a set. `links`: of each of them what leads to
/// which other one.
pub(crate) fn files(list: &[(&CadDocument, &PickIndex)], links: &[Vec<Link>], v: &Value, path: &str) -> Result<(Vec<u8>, Value), crate::view::ApiErr> {
    let plans: Vec<Plan> = list.iter().map(|(doc, index)| Plan::of(doc, index, v)).collect::<Result<_, _>>()?;
    let (Some(plan), Some((doc, index))) = (plans.first(), list.first().copied()) else {
        return Err(crate::refusal::Refusal::bad("nothing_to_print", "there is nothing to print here").into());
    };
    let said = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_string).filter(|s| !s.trim().is_empty());
    let stem = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let now = crate::edit::now_iso();
    let says = Says { title: said("title").unwrap_or(stem), date: v.get("date").and_then(Value::as_str).map_or_else(|| now.chars().take(10).collect(), str::to_string) };
    let notes = if list.len() > 1 { Vec::new() } else { report::chosen(path, v)? };
    if plans.iter().all(|p| p.pages.is_empty()) && notes.is_empty() {
        return Err(crate::refusal::Refusal::bad("nothing_to_print", "there is nothing to print here").into());
    }
    let mut pdf = Pdf::new();
    let (catalog, tree, resources) = (pdf.reserve(), pdf.reserve(), pdf.reserve());
    let words = Words(v.get("words").cloned().unwrap_or(json!({})));
    let mut letters = Letters::default();
    let mut book = Book { doc, index, plan, words, pdf, shared: Shared::default(), whites: Whites { doc, seen: HashMap::new() }, tree, resources, pages: Vec::new(), pins: HashMap::new() };
    // a link may lead to a page that comes later
    let first: Vec<Option<Id>> = if links.is_empty() { Vec::new() } else { plans.iter().map(|p| (!p.pages.is_empty()).then(|| book.pdf.reserve())).collect() };
    for (k, ((doc, index), plan)) in list.iter().zip(&plans).enumerate() {
        (book.doc, book.index, book.plan) = (doc, index, plan);
        book.whites = Whites { doc, seen: HashMap::new() };
        // the places are those of the paper: a drawing that goes over several pages, or is made to fit, has them elsewhere
        let whole = plan.pages.len() == 1 && plan.framed;
        let leads: Vec<Id> = links.get(k).filter(|_| whole).into_iter().flatten().filter_map(|l| {
            let to = first.get(l.to).copied().flatten()?;
            // what it means there comes to the upper left of the screen, at the zoom that the reader has
            let at = l.there.filter(|_| plans[l.to].framed).map_or("/Fit".to_string(), |b| format!("/XYZ {} {} 0", n((b[0] - 40.0).max(0.0) * MM), n((b[3] + 20.0) * MM)));
            Some(book.pdf.add(format!("<</Type/Annot/Subtype/Link/Rect{}/F 4/Border[0 0 0]/Dest[{to} 0 R{at}]>>", pdf::rect(points(l.area)))))
        }).collect();
        for i in 0..plan.pages.len() {
            let id = first.get(k).copied().flatten().filter(|_| i == 0);
            book.page(&mut letters, i, &says, &notes, id, if i == 0 { &leads } else { &[] });
        }
    }
    let of_drawing = book.pages.len();
    let mut left_out = if notes.is_empty() { Vec::new() } else { report::pages(&mut book, &mut letters, &notes, &says.title, &says.date) };
    let Book { pdf, shared, pages, .. } = book;
    let bytes = bind(pdf, &shared, &pages, letters, [catalog, tree, resources], &says.title, &said("author").unwrap_or_default(), &now, path);
    let mut out = plan.json();
    if list.len() > 1 {
        out = json!({"pages": plans.iter().flat_map(|p| p.json()["pages"].as_array().cloned().unwrap_or_default()).collect::<Vec<_>>()});
    }
    out["pages_total"] = json!(pages.len());
    out["notes"] = json!(notes.len());
    out["notes_pages"] = json!(pages.len() - of_drawing);
    left_out.extend(shared.laid.iter().filter(|(_, n)| n.is_none()).map(|(f, _)| f.rsplit(['/', '\\']).next().unwrap_or(f).to_string()));
    left_out.sort();
    if !left_out.is_empty() {
        out["pictures_left_out"] = json!(left_out);
    }
    Ok((bytes, out))
}

/// Puts a page into a file; `of`: the tree of the pages and what they share.
pub(super) fn leaf(pdf: &mut Pdf, of: [Id; 2], id: Id, size: [f64; 2], content: &[u8], notes: &[Id], more: &str) {
    let content = pdf.stream("", content);
    let list: String = notes.iter().map(|x| format!("{x} 0 R ")).collect();
    let notes = if notes.is_empty() { String::new() } else { format!("/Annots[{}]", list.trim_end()) };
    pdf.put(id, format!(
        "<</Type/Page/Parent {} 0 R/MediaBox{}/Resources {} 0 R/Contents {content} 0 R{notes}{more}>>",
        of[0], pdf::rect([0.0, 0.0, size[0] * MM, size[1] * MM]), of[1],
    ));
}

/// The file with all of its pages: the fonts, what the pages share, the bookmarks, who made it and when. `ids`: the catalog, the
/// tree of the pages and what they share.
#[allow(clippy::too_many_arguments)]
pub(super) fn bind(mut pdf: Pdf, shared: &Shared, pages: &[(Id, String)], letters: Letters, [catalog, tree, resources]: [Id; 3], title: &str, author: &str, now: &str, path: &str) -> Vec<u8> {
    let fonts = letters.finish(&mut pdf);
    let mut own = format!("<</Font<<{fonts}>>/Properties<<");
    for (i, (_, id)) in shared.layers.iter().enumerate() {
        let _ = write!(own, "/L{i} {id} 0 R");
    }
    own.push_str(">>/XObject<<");
    for (i, id) in shared.pictures.iter().enumerate() {
        let _ = write!(own, "/P{i} {id} 0 R");
    }
    own.push_str(">>>>");
    pdf.put(resources, own);
    let kids: String = pages.iter().map(|(id, _)| format!("{id} 0 R ")).collect();
    pdf.put(tree, format!("<</Type/Pages/Count {}/Kids[{}]>>", pages.len(), kids.trim_end()));
    let (about, info) = pdf::about(&mut pdf, title, author, now, if shared.files.is_empty() { 2 } else { 3 });
    let mut root = format!("<</Type/Catalog/Version/1.7/Pages {tree} 0 R{about}/ViewerPreferences<</PrintScaling/None/PickTrayByPDFSize true/DisplayDocTitle true>>");
    if !shared.layers.is_empty() {
        let mut order: Vec<&(String, Id)> = shared.layers.iter().collect();
        order.sort_by_key(|l| l.0.to_lowercase());
        let list = |it: &mut dyn Iterator<Item = Id>| it.map(|id| format!("{id} 0 R ")).collect::<String>().trim_end().to_string();
        let _ = write!(root, "/OCProperties<</OCGs[{}]/D<</Name{}/Order[{}]>>>>", list(&mut shared.layers.iter().map(|l| l.1)), text("SikkatuCAD"), list(&mut order.iter().map(|l| l.1)));
    }
    if pages.len() > 1 {
        let _ = write!(root, "/Outlines {} 0 R/PageMode/UseOutlines", bookmarks(&mut pdf, pages));
    }
    if !shared.files.is_empty() {
        let mut files = shared.files.clone();
        files.sort();
        let names: String = files.iter().map(|(n, id)| format!("{}{id} 0 R ", text(n))).collect();
        let all: String = files.iter().map(|(_, id)| format!("{id} 0 R ")).collect();
        let _ = write!(root, "/Names<</EmbeddedFiles<</Names[{}]>>>>/AF[{}]", names.trim_end(), all.trim_end());
    }
    root.push_str(">>");
    pdf.put(catalog, root);
    pdf.finish(catalog, info, path)
}

fn bookmarks(pdf: &mut Pdf, pages: &[(Id, String)]) -> Id {
    let root = pdf.reserve();
    let ids: Vec<Id> = pages.iter().map(|_| pdf.reserve()).collect();
    for (i, (page, name)) in pages.iter().enumerate() {
        let mut o = format!("<</Title{}/Parent {root} 0 R/Dest[{page} 0 R/Fit]", text(name));
        if i > 0 {
            let _ = write!(o, "/Prev {} 0 R", ids[i - 1]);
        }
        if let Some(next) = ids.get(i + 1) {
            let _ = write!(o, "/Next {next} 0 R");
        }
        o.push_str(">>");
        pdf.put(ids[i], o);
    }
    pdf.put(root, format!("<</Type/Outlines/First {} 0 R/Last {} 0 R/Count {}>>", ids[0], ids[ids.len() - 1], ids.len()));
    root
}

/// A transparent mark over what is drawn already: a program shows the text of a note there.
pub(super) fn unseen(pdf: &mut Pdf, r: [f64; 4]) -> Id {
    pdf.stream(&format!("/Type/XObject/Subtype/Form/BBox[0 0 {} {}]/Resources<<>>", n((r[2] - r[0]) * MM), n((r[3] - r[1]) * MM)), b"")
}
