// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The notes of a drawing in its PDF: a numbered pin at each place, and behind the drawing the pages that tell what is to
//! be done there, with a piece of the drawing around the place, the photographs, and the recordings to listen to.

use serde_json::Value;

use super::pages::{unseen, Book, Shared};
use super::{turned, Source, PAPERS};
use crate::note_parts as parts;
use crate::notes::Note;
use crate::pdf::ink::{Ink, Place};
use crate::pdf::letters::Letters;
use crate::pdf::{self, text, Id, Pdf, MM};
use crate::view::ApiErr;

const BLACK: u32 = 0;
const GREY: u32 = 0x60_6060;
const PALE: u32 = 0xC0_C0C0;
/// What is to be done, and what is done.
const OPEN: u32 = 0xC6_2828;
const DONE: u32 = 0x2E_7D32;

/// A note with the number that it has on the drawing.
pub(super) struct Shown {
    pub number: usize,
    pub note: Note,
}

impl Shown {
    fn color(&self) -> u32 {
        if self.note.status == "resolved" { DONE } else { OPEN }
    }
}

/// The notes that a request wants: `true` or `"open"`, `"all"`, or a list of their guids.
pub(super) fn chosen(drawing: &str, v: &Value) -> Result<Vec<Shown>, ApiErr> {
    let want = match v.get("notes") {
        None | Some(Value::Null | Value::Bool(false)) => return Ok(Vec::new()),
        Some(w) => w,
    };
    let guids: Option<Vec<&str>> = want.as_array().map(|a| a.iter().filter_map(Value::as_str).collect());
    let fits = |n: &Note| match &guids {
        Some(g) => g.contains(&n.guid.as_str()),
        None => want == "all" || n.status != "resolved",
    };
    Ok(crate::notes::of_drawing(drawing, 1.0)?.into_iter().filter(|(_, n)| fits(n)).map(|(number, note)| Shown { number, note }).collect())
}

/// Draws the number of a note: a disc on a point that stands on the place, and what is drawn around it. The box of the
/// disc, millimetres. `layer`: what it can be switched off with.
pub(super) fn pin(ink: &mut Ink, s: &Shown, place: &Place, window: [f64; 4], layer: Option<usize>) -> [f64; 4] {
    let color = s.color();
    let Some(spot) = &s.note.spot else { return [0.0; 4] };
    let to = |x: f64, y: f64| place.at(x, y).map(|v| v * MM);
    ink.clip(window.map(|v| v * MM));
    ink.on_layer(layer);
    let mut path: Vec<[f64; 2]> = Vec::new();
    for l in &spot.lines {
        let (a, b) = (to(l[0], l[1]), to(l[2], l[3]));
        if path.last() != Some(&a) {
            if path.len() > 1 {
                ink.line(&path, false, color, 0.5);
            }
            path = vec![a];
        }
        path.push(b);
    }
    if path.len() > 1 {
        ink.line(&path, false, color, 0.5);
    }
    ink.unclip();
    ink.on_layer(layer);
    let tip = place.at(spot.at[0], spot.at[1]);
    let r = 2.9;
    // it stands above its place, or hangs under it at the top of the page
    let up = if tip[1] + 2.0 * r + 2.6 > window[3] { -1.0 } else { 1.0 };
    let c = [tip[0], tip[1] + up * (r + 2.6)];
    let side = r * 0.62;
    ink.area(&[tip, [c[0] - side, c[1] - up * 2.0], [c[0] + side, c[1] - up * 2.0]].map(|p| p.map(|v| v * MM)), color);
    ink.disc(c.map(|v| v * MM), r * MM, color);
    number(ink, s.number, c, 2.4, 2.0 * r - 1.2);
    ink.on_layer(None);
    [c[0] - r, c[1] - r, c[0] + r, c[1] + r]
}

/// A number in white in the middle of a disc.
fn number(ink: &mut Ink, n: usize, c: [f64; 2], cap: f64, room: f64) {
    let s = n.to_string();
    let w = crate::font::text_width(&s, cap);
    let cap = if w > room { cap * room / w } else { cap };
    let w = crate::font::text_width(&s, cap);
    ink.text(&s, [(c[0] - w / 2.0) * MM, (c[1] - cap / 2.0) * MM], cap * MM, 0.0, None, 0xFF_FFFF);
}

/// What a program for PDF files shows for a pin: whose note it is and what it says.
pub(super) fn mark(pdf: &mut Pdf, s: &Shown, r: [f64; 4]) -> Id {
    let look = unseen(pdf, r);
    let n = &s.note;
    let mut says = n.text.trim().to_string();
    if says.is_empty() {
        says.clone_from(&n.title);
    }
    for c in &n.comments {
        says += &format!("\n\n{}: {}", c.author, c.text.trim());
    }
    pdf.add(format!(
        "<</Type/Annot/Subtype/Circle/Rect{}/F 4/CA 1/BS<</W 0>>/AP<</N {look} 0 R>>/T{}/Subj{}/Contents{}/NM({})/M{}>>",
        pdf::rect(r.map(|v| v * MM)), text(&n.author), text(&format!("{}. {}", s.number, n.title)), text(&says), n.guid.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>(), pdf::date(&n.date),
    ))
}

// ------------------------------------------------------------------------------------------ pictures

pub(super) struct Picture {
    /// Its number among the pictures of the file.
    pub n: usize,
    pub size: [f64; 2],
}

/// Width, height and colours of a JPEG, when a PDF can take it as it is.
fn jpeg_size(b: &[u8]) -> Option<(usize, usize, u8)> {
    let mut i = 2;
    loop {
        while *b.get(i)? == 0xFF && *b.get(i + 1)? == 0xFF {
            i += 1;
        }
        let (m, long) = (*b.get(i + 1)?, usize::from(*b.get(i + 2)?) << 8 | usize::from(*b.get(i + 3)?));
        if *b.get(i)? != 0xFF {
            return None;
        }
        // the frame: baseline, extended or progressive, all by Huffman
        if matches!(m, 0xC0..=0xC2) {
            let two = |k: usize| Some(usize::from(*b.get(i + k)?) << 8 | usize::from(*b.get(i + k + 1)?));
            let (h, w, parts) = (two(5)?, two(7)?, *b.get(i + 9)?);
            return (*b.get(i + 4)? == 8 && w > 0 && h > 0 && matches!(parts, 1 | 3)).then_some((w, h, parts));
        }
        if matches!(m, 0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF | 0xD9 | 0xDA) {
            return None;
        }
        i += 2 + long;
    }
}

/// A PNG as a stream of a PDF. One that can be seen through is put on white.
fn png(pdf: &mut Pdf, b: &[u8]) -> Option<(Id, usize, usize)> {
    let four = |b: &[u8], i: usize| Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
    let mut i = 8;
    let (mut w, mut h, mut bits, mut kind) = (0, 0, 0usize, 0u8);
    let (mut data, mut colors, mut clear) = (Vec::new(), Vec::new(), Vec::new());
    loop {
        let long = four(b, i)?;
        let body = b.get(i + 8..(i + 8).checked_add(long)?)?;
        match b.get(i + 4..i + 8)? {
            b"IHDR" => {
                (w, h, bits, kind) = (four(body, 0)?, four(body, 4)?, usize::from(*body.get(8)?), *body.get(9)?);
                // rows that come in seven rounds are for slow lines of old
                if *body.get(12)? != 0 || w == 0 || h == 0 || w.checked_mul(h)? > 100_000_000 || !matches!(bits, 1 | 2 | 4 | 8 | 16) {
                    return None;
                }
            }
            b"PLTE" => colors = body.to_vec(),
            b"tRNS" => clear = body.to_vec(),
            b"IDAT" => data.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        i += 12 + long;
    }
    let of = match kind {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    let row = (w * of * bits).div_ceil(8);
    // the bytes of a pixel, for the filters
    let far = (of * bits).div_ceil(8);
    let mut raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data, (row + 1) * h).ok()?;
    if raw.len() != (row + 1) * h {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let (above, here) = raw.split_at_mut(y * (row + 1));
        let filter = here[0];
        let here = &mut here[1..=row];
        let up = |x: usize| if y > 0 { above[(y - 1) * (row + 1) + 1 + x] } else { 0 };
        for x in 0..row {
            let a = if x >= far { here[x - far] } else { 0 };
            let (b, c) = (up(x), if x >= far { up(x - far) } else { 0 });
            let add = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i32::from(a) + i32::from(b) - i32::from(c);
                    let (pa, pb, pc) = ((p - i32::from(a)).abs(), (p - i32::from(b)).abs(), (p - i32::from(c)).abs());
                    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
                }
                _ => return None,
            };
            here[x] = here[x].wrapping_add(add);
        }
        // the number of a sample as it is, and as a brightness
        let number = |n: usize| match bits {
            8 => here[n],
            16 => here[2 * n],
            _ => here[n * bits / 8] >> (8 - bits - n * bits % 8) & ((1 << bits) - 1),
        };
        let bright = |n: usize| if bits < 8 { (usize::from(number(n)) * 255 / ((1 << bits) - 1)) as u8 } else { number(n) };
        for x in 0..w {
            let s = x * of;
            let (c, a) = match kind {
                0 => ([bright(s); 3], 255),
                2 => ([bright(s), bright(s + 1), bright(s + 2)], 255),
                3 => {
                    let k = usize::from(number(s));
                    (colors.get(3 * k..3 * k + 3)?.try_into().ok()?, clear.get(k).copied().unwrap_or(255))
                }
                4 => ([bright(s); 3], bright(s + 1)),
                _ => ([bright(s), bright(s + 1), bright(s + 2)], bright(s + 3)),
            };
            let on_white = |v: u8| ((u16::from(v) * u16::from(a) + 255 * (255 - u16::from(a)) + 127) / 255) as u8;
            out.extend(c.map(on_white));
        }
    }
    Some((pdf.stream(&format!("/Type/XObject/Subtype/Image/Width {w}/Height {h}/BitsPerComponent 8/ColorSpace/DeviceRGB"), &out), w, h))
}

pub(super) fn picture(book: &mut Book, bytes: &[u8]) -> Option<Picture> {
    picture_in(&mut book.pdf, &mut book.shared, bytes)
}

pub(super) fn picture_in(pdf: &mut Pdf, shared: &mut Shared, bytes: &[u8]) -> Option<Picture> {
    let (id, w, h) = if bytes.starts_with(&[0xFF, 0xD8]) {
        let (w, h, parts) = jpeg_size(bytes)?;
        let space = if parts == 1 { "/DeviceGray" } else { "/DeviceRGB" };
        (pdf.packed_stream(&format!("/Type/XObject/Subtype/Image/Width {w}/Height {h}/BitsPerComponent 8/ColorSpace{space}/Filter/DCTDecode"), bytes), w, h)
    } else {
        png(pdf, bytes)?
    };
    Some(Picture { n: shared.picture(id), size: [w as f64, h as f64] })
}

// ------------------------------------------------------------------------------------------ the pages that tell

/// A text in rows of at most `wide` millimetres. Between words where there are any, else anywhere (Chinese has none).
pub(super) fn rows(s: &str, cap: f64, wide: f64) -> Vec<String> {
    let mut out = Vec::new();
    let width = |s: &str| crate::font::text_width(s, cap);
    for line in s.lines() {
        let mut row = String::new();
        let mut piece = String::new();
        let mut pieces: Vec<String> = Vec::new();
        for c in line.chars() {
            piece.push(c);
            if c.is_whitespace() || c == '-' || c as u32 >= 0x2E80 {
                pieces.push(std::mem::take(&mut piece));
            }
        }
        pieces.push(piece);
        for p in pieces {
            if width(&format!("{row}{}", p.trim_end())) <= wide {
                row += &p;
                continue;
            }
            if !row.trim().is_empty() {
                out.push(std::mem::take(&mut row));
            }
            row.clear();
            for c in p.chars() {
                if width(&format!("{row}{c}")) > wide && !row.is_empty() {
                    out.push(std::mem::take(&mut row));
                }
                row.push(c);
            }
        }
        out.push(row);
    }
    out.into_iter().map(|r| r.trim_end().to_string()).collect()
}

/// A page of the list while it is filled from the top.
struct Sheet<'l> {
    id: Id,
    ink: Ink<'l>,
    marks: Vec<Id>,
    y: f64,
}

const EDGE: f64 = 15.0;
const CAP: f64 = 2.3;
const STEP: f64 = 4.2;
const GAP: f64 = 6.0;

struct List<'b, 'a> {
    book: &'b mut Book<'a>,
    size: [f64; 2],
    title: String,
    date: String,
    count: usize,
    left_out: Vec<String>,
}

impl List<'_, '_> {
    fn open<'l>(&mut self, letters: &'l mut Letters) -> Sheet<'l> {
        let id = self.book.pdf.reserve();
        let mut ink = Ink::new(letters);
        self.count += 1;
        let top = self.size[1] - EDGE;
        let right = self.size[0] - EDGE;
        let name = self.book.words.get("notes").to_string();
        let head = format!("{name}: {}", self.title);
        let date = &self.date;
        let wide = crate::font::text_width(date, 2.1);
        let room = right - EDGE - wide - 6.0;
        let w = crate::font::text_width(&head, 3.4);
        let cap = if w > room { 3.4 * room / w } else { 3.4 };
        ink.text(&head, [EDGE * MM, (top - 3.4) * MM], cap * MM, 0.0, None, BLACK);
        ink.text(date, [(right - wide) * MM, (top - 3.4) * MM], 2.1 * MM, 0.0, None, GREY);
        ink.line(&[[EDGE * MM, (top - 6.0) * MM], [right * MM, (top - 6.0) * MM]], false, GREY, 0.18);
        ink.text(&self.count.to_string(), [(self.size[0] / 2.0) * MM, 8.0 * MM], 2.0 * MM, 0.0, None, GREY);
        Sheet { id, ink, marks: Vec::new(), y: top - 6.0 - GAP }
    }

    fn close(&mut self, s: Sheet) {
        let name = self.book.words.get("notes").to_string();
        let called = if self.count > 1 { format!("{name} {}", self.count) } else { name };
        let content = s.ink.finish();
        self.book.add_page(s.id, self.size, &content, &s.marks, "", called);
    }

    /// The piece of the drawing around the place of a note, in this box: at half the scale of the page that shows it, so
    /// that it is seen what is around. `None`: nowhere is that place.
    fn around(&mut self, ink: &mut Ink, s: &Shown, r: [f64; 4]) -> Option<()> {
        let spot = s.note.spot.as_ref()?;
        let plan = self.book.plan;
        let sheet = spot.sheet.as_deref();
        let (mut source, mut k, mut turn) = (Source::Model, plan.unit / 100.0, [1.0, 0.0]);
        if let Some(name) = sheet {
            // its own layout, if that is printed too
            let i = plan.sheets.iter().position(|x| x.name == name)?;
            (source, k) = (Source::Sheet(i), plan.sheets[i].place.k() * 0.5);
        } else {
            let seen = plan.pages.iter().find_map(|p| self.book.on_page(p.source, &p.place, p.window, spot.at, None).into_iter().next());
            if let Some(p) = seen {
                k = p.k() * 0.5;
                turn = [p.a / p.k(), p.b / p.k()];
            }
        }
        let half = [(r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0];
        // all that is drawn around it has room
        for l in &spot.lines {
            for (x, y) in [(l[0], l[1]), (l[2], l[3])] {
                let far = [(x - spot.at[0]).abs(), (y - spot.at[1]).abs()];
                k = k.min(half[0] * 0.92 / far[0].max(1e-9)).min(half[1] * 0.92 / far[1].max(1e-9));
            }
        }
        let turned = Place { a: k * turn[0], b: k * turn[1], x: 0.0, y: 0.0 };
        let [x, y] = turned.at(spot.at[0], spot.at[1]);
        let place = Place { x: r[0] + half[0] - x, y: r[1] + half[1] - y, ..turned };
        self.book.draw_source(ink, source, &place, r, 0.6);
        pin(ink, s, &place, r, None);
        ink.line(&[[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]].map(|p| p.map(|v| v * MM)), true, PALE, 0.18);
        Some(())
    }

    fn note<'l>(&mut self, mut sheet: Sheet<'l>, s: &Shown) -> Sheet<'l> {
        let n = &s.note;
        let (left, right) = (EDGE + 10.0, self.size[0] - EDGE);
        let top = self.size[1] - EDGE - 6.0 - GAP;
        let words = |b: &Book, k: &'static str| b.words.get(k).to_string();
        let day = |d: &str| d.get(..10).unwrap_or(d).to_string();
        let mut first = vec![words(self.book, if n.status == "resolved" { "closed" } else { "open" })];
        first.extend(Some(n.priority.clone()).filter(|p| !p.is_empty()));
        first.push(format!("{} {}", n.author, day(&n.date)));
        first.extend(Some(&n.assigned).filter(|a| !a.is_empty()).map(|a| format!("{}: {a}", words(self.book, "assigned"))));
        first.extend(Some(&n.due).filter(|d| !d.is_empty()).map(|d| format!("{}: {}", words(self.book, "due"), day(d))));
        // a title that is only how the text begins says nothing more
        let (title, said) = (n.title.trim(), n.text.trim());
        let head = if said.starts_with(title.trim_end_matches('…')) { said } else { title };
        let mut lines: Vec<(String, f64, u32)> = rows(head, 2.6, right - left).into_iter().map(|r| (r, 2.6, BLACK)).collect();
        if head != said {
            lines.extend(rows(said, CAP, right - left).into_iter().map(|r| (r, CAP, BLACK)));
        }
        lines.extend(rows(&first.join("  ·  "), 1.9, right - left).into_iter().map(|r| (r, 1.9, s.color())));
        for c in &n.comments {
            lines.push((format!("{} {}", c.author, day(&c.date)), 1.9, GREY));
            lines.extend(rows(c.text.trim(), CAP, right - left).into_iter().map(|r| (r, CAP, BLACK)));
        }
        // what goes into the boxes under the words
        let wide = (right - left - GAP) / 2.0;
        let high = wide * 0.72;
        let mut pictures: Vec<Option<Picture>> = Vec::new();
        if n.spot.as_ref().is_some_and(|p| p.sheet.as_ref().is_none_or(|name| self.book.plan.sheets.iter().any(|x| x.name == *name))) {
            pictures.push(None); // the place itself
        } else if let Some(p) = n.view_picture().and_then(|f| n.file(&f)).and_then(|b| picture(self.book, b)) {
            pictures.push(Some(p));
        }
        for f in &n.photos {
            match n.file(f).and_then(|b| picture(self.book, b)) {
                Some(p) => pictures.push(Some(p)),
                None => self.left_out.push(f.clone()),
            }
        }
        // a note begins with its first rows and its first boxes on one page
        let begin = lines.len().min(4) as f64 * STEP + if lines.len() <= 4 && !pictures.is_empty() { high + GAP } else { 0.0 };
        if sheet.y - begin < EDGE && sheet.y < top {
            sheet = self.next(sheet);
        }
        let c = [EDGE + 3.2, sheet.y - 1.4];
        sheet.ink.disc(c.map(|v| v * MM), 3.2 * MM, s.color());
        number(&mut sheet.ink, s.number, c, 2.6, 5.2);
        if let Some(mark) = self.book.link(&n.guid, [c[0] - 3.2, c[1] - 3.2, c[0] + 3.2, c[1] + 3.2]) {
            sheet.marks.push(mark);
        }
        let mut rest = lines.into_iter().peekable();
        while let Some((row, cap, color)) = rest.next_if(|_| sheet.y - STEP > EDGE) {
            sheet.ink.text(&row, [left * MM, (sheet.y - cap) * MM], cap * MM, 0.0, None, color);
            sheet.y -= STEP + 2.0 * (cap - CAP).max(0.0);
        }
        let more: Vec<_> = rest.collect();
        self.parts(sheet, s, more, pictures, [left, wide, high])
    }

    /// The rest of a note, over as many pages as it takes.
    fn parts<'l>(&mut self, mut sheet: Sheet<'l>, s: &Shown, rows: Vec<(String, f64, u32)>, pictures: Vec<Option<Picture>>, [left, wide, high]: [f64; 3]) -> Sheet<'l> {
        for (row, cap, color) in rows {
            if sheet.y - STEP <= EDGE {
                sheet = self.next(sheet);
            }
            sheet.ink.text(&row, [left * MM, (sheet.y - cap) * MM], cap * MM, 0.0, None, color);
            sheet.y -= STEP;
        }
        sheet.y -= 1.4;
        for pair in pictures.chunks(2) {
            let size = |p: &Option<Picture>| p.as_ref().map_or([wide, high], |p| {
                let k = (wide / p.size[0]).min(high / p.size[1]);
                [p.size[0] * k, p.size[1] * k]
            });
            let tall = pair.iter().map(|p| size(p)[1]).fold(0.0, f64::max);
            if sheet.y - tall < EDGE {
                sheet = self.next(sheet);
            }
            for (i, p) in pair.iter().enumerate() {
                let [w, h] = size(p);
                let x = left + i as f64 * (wide + GAP);
                let r = [x, sheet.y - h, x + w, sheet.y];
                match p {
                    Some(p) => sheet.ink.picture(p.n, r.map(|v| v * MM)),
                    None => {
                        let _ = self.around(&mut sheet.ink, s, r);
                        sheet.marks.extend(self.book.link(&s.note.guid, r));
                    }
                }
            }
            sheet.y -= tall + GAP * 0.7;
        }
        for d in &s.note.documents {
            let Some(bytes) = s.note.file(&d.file) else { continue };
            if sheet.y - 7.0 < EDGE {
                sheet = self.next(sheet);
            }
            let r = [left, sheet.y - 5.4, left + 5.4, sheet.y];
            let sound = parts::is_sound(&d.file);
            if sound {
                // a sign that everybody presses to listen
                sheet.ink.disc([(left + 2.7) * MM, (sheet.y - 2.7) * MM], 2.7 * MM, GREY);
                sheet.ink.area(&[[left + 1.9, sheet.y - 4.1], [left + 4.2, sheet.y - 2.7], [left + 1.9, sheet.y - 1.3]].map(|p| p.map(|v| v * MM)), 0xFF_FFFF);
            } else {
                sheet.ink.line(&[[left + 0.9, sheet.y - 5.0], [left + 4.5, sheet.y - 5.0], [left + 4.5, sheet.y - 0.4], [left + 0.9, sheet.y - 0.4]].map(|p| p.map(|v| v * MM)), true, GREY, 0.3);
            }
            let name = format!("{}-{}", s.number, d.file);
            let said = if d.said.is_empty() { name.clone() } else { format!("{name}  ·  {}", d.said) };
            sheet.ink.text(&said, [(left + 7.5) * MM, (sheet.y - 3.7) * MM], 2.0 * MM, 0.0, None, GREY);
            sheet.marks.push(self.attach(&name, &d.file, bytes, r, &s.note));
            sheet.y -= 5.4 + GAP * 0.7;
        }
        sheet.y -= GAP * 0.6;
        sheet
    }

    fn next<'l>(&mut self, sheet: Sheet<'l>) -> Sheet<'l> {
        let Sheet { id, ink, marks, .. } = sheet;
        let (content, letters) = ink.finish_with();
        let name = self.book.words.get("notes").to_string();
        let called = format!("{name} {}", self.count);
        self.book.add_page(id, self.size, &content, &marks, "", called);
        self.open(letters)
    }

    /// Puts a file into the PDF and a mark on the page that opens it.
    fn attach(&mut self, name: &str, file: &str, bytes: &[u8], r: [f64; 4], n: &Note) -> Id {
        let kind = match parts::ending(file).as_str() {
            "m4a" | "mp4" | "aac" => "audio#2Fmp4",
            "mp3" => "audio#2Fmpeg",
            "ogg" | "opus" => "audio#2Fogg",
            "wav" => "audio#2Fwav",
            "3gp" => "audio#2F3gpp",
            "amr" => "audio#2Famr",
            "pdf" => "application#2Fpdf",
            _ => "application#2Foctet-stream",
        };
        let pdf = &mut self.book.pdf;
        let id = pdf.packed_stream(&format!("/Type/EmbeddedFile/Subtype/{kind}/Params<</Size {}/ModDate{}>>", bytes.len(), pdf::date(&n.date)), bytes);
        let spec = pdf.add(format!("<</Type/Filespec/F({})/UF{}/Desc{}/AFRelationship/Supplement/EF<</F {id} 0 R/UF {id} 0 R>>>>", plain(name), text(name), text(&n.title)));
        self.book.shared.files.push((name.to_string(), spec));
        let pdf = &mut self.book.pdf;
        let look = unseen(pdf, r);
        pdf.add(format!("<</Type/Annot/Subtype/FileAttachment/Name/Paperclip/Rect{}/F 28/FS {spec} 0 R/Contents{}/T{}/AP<</N {look} 0 R>>>>", pdf::rect(r.map(|v| v * MM)), text(name), text(&n.author)))
    }
}

/// The name of a file in letters that every program reads.
fn plain(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '_' }).collect()
}

/// The pages that tell of these notes, after those of the drawing; the pictures that could not be put in.
pub(super) fn pages(book: &mut Book, letters: &mut Letters, notes: &[Shown], title: &str, date: &str) -> Vec<String> {
    let paper = if book.plan.imperial { PAPERS[6].1 } else { PAPERS[0].1 };
    let mut list = List { size: turned(paper, false), title: title.into(), date: date.into(), count: 0, left_out: Vec::new(), book };
    let mut sheet = list.open(letters);
    for s in notes {
        sheet = list.note(sheet, s);
    }
    list.close(sheet);
    list.left_out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_goes_over_rows_between_words() {
        let r = rows("One two three four five six seven eight nine ten", 2.3, 40.0);
        assert!(r.len() > 1 && r.iter().all(|x| crate::font::text_width(x, 2.3) <= 40.0), "{r:?}");
        assert_eq!(r.join(" "), "One two three four five six seven eight nine ten");
        let long = "W".repeat(60);
        assert_eq!(rows(&long, 2.3, 40.0).concat(), long);
        assert_eq!(rows("a\n\nb", 2.3, 40.0), ["a", "", "b"]);
        assert!(rows(&"水管".repeat(30), 2.3, 40.0).len() > 2);
    }

    #[test]
    fn the_size_of_a_jpeg_is_in_its_frame() {
        let mut b = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, 4, 1, 2, 0xFF, 0xFF, 0xC2, 0, 17, 8, 4, 176, 6, 64, 3];
        assert_eq!(jpeg_size(&b), Some((1600, 1200, 3)));
        b[18] = 4; // four inks: a PDF for the archive does not take them as they are
        assert_eq!(jpeg_size(&b), None);
        assert_eq!(jpeg_size(&b[..12]), None);
    }
}
