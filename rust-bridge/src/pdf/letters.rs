// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The fonts of a PDF. A text of the drawing stays a text: it can be searched for and copied, in every script that
//! [`crate::font`] shapes. Only the glyphs that are used go into the file:
//!
//! - a TrueType font keeps its table of glyphs with the outlines of the others taken out, so that the numbers of the
//!   glyphs stay as they are (`CIDFontType2`, `Identity-H`);
//! - the glyphs of any other font (the Chinese one of Android is a CFF) are drawn by the file itself (`Type3`).
//!
//! A glyph says which letters it stands for (`ToUnicode`); a row where that is not one letter each (Thai marks, joined
//! Arabic) also carries its text as a whole, see [`Row::said`].

use std::collections::BTreeMap;
use std::fmt::Write as _;

use rustybuzz::ttf_parser::{self, GlyphId, OutlineBuilder, Tag};

use super::{num, Id, Pdf};
use crate::font;

/// The most glyphs of one `Type3` font: its codes are bytes.
const CODES: usize = 256;

/// The glyphs of one font that the pages use, and what each stands for.
struct Used {
    glyphs: BTreeMap<u16, String>,
    /// Glyphs in the order they came: a `Type3` font numbers them so.
    order: Vec<u16>,
    truetype: bool,
}

/// The fonts of a file while its pages are written.
#[derive(Default)]
pub(crate) struct Letters {
    used: BTreeMap<usize, Used>,
}

/// A row of letters ready for a page.
pub(crate) struct Row {
    pub glyphs: Vec<Glyph>,
    /// In heights of a capital.
    pub width: f64,
    /// The text of the row, when its glyphs do not tell it one by one.
    pub said: Option<String>,
}

pub(crate) struct Glyph {
    /// The name of the font on the page.
    pub font: String,
    /// The size of the font when a capital is one unit high.
    pub size: f64,
    /// The code in the text, in hexadecimal.
    pub code: String,
    pub at: [f64; 2],
    /// How far the code moves the pen, in units of the size.
    pub advance: f64,
}

fn units(f: usize) -> f64 {
    f64::from(font::face(f).units_per_em())
}

fn table(f: usize, tag: &[u8; 4]) -> Option<&'static [u8]> {
    font::face(f).raw_face().table(Tag::from_bytes(tag))
}

impl Letters {
    pub fn row(&mut self, s: &str) -> Row {
        let (placed, width) = font::row(s);
        let mut plain = true;
        let glyphs = placed
            .into_iter()
            .map(|g| {
                let used = self.used.entry(g.font).or_insert_with(|| Used { glyphs: BTreeMap::new(), order: Vec::new(), truetype: is_truetype(g.font) });
                plain &= g.text.chars().count() == 1;
                let known = used.glyphs.entry(g.id).or_insert_with(|| {
                    used.order.push(g.id);
                    g.text.clone()
                });
                if known.is_empty() {
                    *known = g.text.clone();
                }
                plain &= *known == g.text;
                let (font, code) = if used.truetype {
                    (format!("F{}", g.font), format!("{:04X}", g.id))
                } else {
                    let n = used.order.iter().position(|x| *x == g.id).expect("it is there");
                    (format!("F{}x{}", g.font, n / CODES), format!("{:02X}", n % CODES))
                };
                let em = units(g.font);
                let advance = f64::from(font::face(g.font).glyph_hor_advance(GlyphId(g.id)).unwrap_or(0)) / em;
                Glyph { font, size: em * g.k, code, at: g.at, advance }
            })
            .collect();
        Row { glyphs, width, said: (!plain).then(|| s.chars().filter(|c| !c.is_control()).collect()) }
    }

    /// Puts the fonts into the file: the entries of `/Font` of its pages.
    pub fn finish(self, pdf: &mut Pdf) -> String {
        let mut out = String::new();
        for (f, used) in &self.used {
            if used.truetype {
                let id = truetype(pdf, *f, used);
                let _ = write!(out, "/F{f} {id} 0 R");
            } else {
                for (n, part) in used.order.chunks(CODES).enumerate() {
                    let id = drawn(pdf, *f, part, &used.glyphs);
                    let _ = write!(out, "/F{f}x{n} {id} 0 R");
                }
            }
        }
        out
    }
}

/// The table of outlines of TrueType, and none that its glyphs would have to be put together from.
fn is_truetype(f: usize) -> bool {
    table(f, b"glyf").is_some() && table(f, b"loca").is_some() && table(f, b"head").is_some() && table(f, b"hmtx").is_some()
}

fn postscript_name(f: usize) -> String {
    let face = font::face(f);
    let named = face.names().into_iter().find(|n| n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME).and_then(|n| n.to_string());
    let clean: String = named.unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    if clean.is_empty() { format!("Font{f}") } else { clean }
}

/// Six capitals that a part of a font has before its name: they follow from the glyphs.
fn part_tag(glyphs: &BTreeMap<u16, String>) -> String {
    let mut h = glyphs.keys().fold(0xcbf2_9ce4_8422_2325u64, |h, g| (h ^ u64::from(*g)).wrapping_mul(0x0000_0100_0000_01b3));
    (0..6)
        .map(|_| {
            let c = (b'A' + (h % 26) as u8) as char;
            h /= 26;
            c
        })
        .collect()
}

/// Which letters the codes stand for. `wide`: codes of two bytes.
fn to_unicode(pdf: &mut Pdf, codes: &[(u32, &str)], wide: bool) -> Id {
    let (range, digits) = if wide { ("<0000><FFFF>", 4) } else { ("<00><FF>", 2) };
    let mut s = format!(
        "/CIDInit/ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo<</Registry(Adobe)/Ordering(UCS)/Supplement 0>>def\n/CMapName/Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n{range}\nendcodespacerange\n"
    );
    let said: Vec<&(u32, &str)> = codes.iter().filter(|(_, t)| !t.is_empty()).collect();
    for part in said.chunks(100) {
        let _ = writeln!(s, "{} beginbfchar", part.len());
        for (code, t) in part {
            let hex: String = t.encode_utf16().fold(String::new(), |mut h, u| {
                let _ = write!(h, "{u:04X}");
                h
            });
            let _ = writeln!(s, "<{code:0digits$X}><{hex}>");
        }
        s.push_str("endbfchar\n");
    }
    s.push_str("endcmap\nCMapName currentdict/CMap defineresource pop\nend\nend");
    pdf.stream("", s.as_bytes())
}

/// A TrueType font with the glyphs that are used.
fn truetype(pdf: &mut Pdf, f: usize, used: &Used) -> Id {
    let face = font::face(f);
    let k = 1000.0 / units(f);
    let ids: Vec<u16> = used.glyphs.keys().copied().collect();
    let file = subset(f, &ids);
    let file_id = pdf.stream(&format!("/Length1 {}", file.len()), &file);
    let name = format!("{}+{}", part_tag(&used.glyphs), postscript_name(f));
    let b = face.global_bounding_box();
    let round = |v: f64| (v * k).round() as i64;
    let cap = face.capital_height().map_or(700, |c| round(f64::from(c)));
    let descriptor = pdf.add(format!(
        "<</Type/FontDescriptor/FontName/{name}/Flags 4/FontBBox[{} {} {} {}]/ItalicAngle 0/Ascent {}/Descent {}/CapHeight {cap}/StemV 80/FontFile2 {file_id} 0 R>>",
        round(f64::from(b.x_min)), round(f64::from(b.y_min)), round(f64::from(b.x_max)), round(f64::from(b.y_max)),
        round(f64::from(face.ascender())), round(f64::from(face.descender())),
    ));
    let mut widths = Vec::new();
    for g in &ids {
        widths.extend_from_slice(format!("{g}[").as_bytes());
        num(&mut widths, f64::from(face.glyph_hor_advance(GlyphId(*g)).unwrap_or(0)) * k);
        widths.push(b']');
    }
    let widths = String::from_utf8(widths).expect("digits");
    let below = pdf.add(format!(
        "<</Type/Font/Subtype/CIDFontType2/BaseFont/{name}/CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>/FontDescriptor {descriptor} 0 R/DW 0/W[{widths}]/CIDToGIDMap/Identity>>"
    ));
    let codes: Vec<(u32, &str)> = used.glyphs.iter().map(|(g, t)| (u32::from(*g), t.as_str())).collect();
    let map = to_unicode(pdf, &codes, true);
    pdf.add(format!("<</Type/Font/Subtype/Type0/BaseFont/{name}/Encoding/Identity-H/DescendantFonts[{below} 0 R]/ToUnicode {map} 0 R>>"))
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2).map_or(0, |x| u16::from_be_bytes([x[0], x[1]]))
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4).map_or(0, |x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]))
}

/// The font file with the outlines of `keep` and of what they are put together from; the rest are empty.
fn subset(f: usize, keep: &[u16]) -> Vec<u8> {
    let t = |tag: &[u8; 4]| table(f, tag).unwrap_or(&[]);
    let (glyf, loca, head, hmtx) = (t(b"glyf"), t(b"loca"), t(b"head"), t(b"hmtx"));
    let count = usize::from(u16_at(t(b"maxp"), 4));
    let long = u16_at(head, 50) != 0;
    let place = |g: usize| if long { u32_at(loca, 4 * g) as usize } else { 2 * usize::from(u16_at(loca, 2 * g)) };
    let outline = |g: u16| {
        let g = usize::from(g);
        if g < count { glyf.get(place(g)..place(g + 1)).unwrap_or(&[]) } else { &[] }
    };
    // the glyphs of the glyphs
    let mut all: Vec<u16> = vec![0];
    all.extend_from_slice(keep);
    let mut i = 0;
    while i < all.len() {
        for g in parts(outline(all[i])) {
            if !all.contains(&g) {
                all.push(g);
            }
        }
        i += 1;
    }
    all.sort_unstable();
    all.dedup();
    let (mut new_glyf, mut new_loca) = (Vec::new(), Vec::with_capacity(4 * (count + 1)));
    let mut next = all.iter().peekable();
    for g in 0..count {
        new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
        if next.peek().is_some_and(|x| usize::from(**x) == g) {
            new_glyf.extend_from_slice(outline(*next.next().expect("peeked")));
            while new_glyf.len() % 4 != 0 {
                new_glyf.push(0);
            }
        }
    }
    new_loca.extend_from_slice(&(new_glyf.len() as u32).to_be_bytes());
    let mut new_head = head.to_vec();
    new_head[8..12].fill(0);
    new_head[50..52].copy_from_slice(&1u16.to_be_bytes());
    // the widths of the glyphs that are gone are nothing too: they pack away
    let mut new_hmtx = hmtx.to_vec();
    let wide = usize::from(u16_at(t(b"hhea"), 34));
    for g in (0..wide.saturating_sub(1)).filter(|g| all.binary_search(&(*g as u16)).is_err()) {
        if let Some(x) = new_hmtx.get_mut(4 * g..4 * g + 4) {
            x.fill(0);
        }
    }
    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![(*b"glyf", new_glyf), (*b"head", new_head), (*b"hhea", t(b"hhea").to_vec()), (*b"hmtx", new_hmtx), (*b"loca", new_loca), (*b"maxp", t(b"maxp").to_vec())];
    for tag in [b"cvt ", b"fpgm", b"prep"] {
        if let Some(d) = table(f, tag) {
            tables.push((*tag, d.to_vec()));
        }
    }
    tables.sort_by_key(|x| x.0);
    font_file(&tables)
}

/// The glyphs that an outline is put together from.
fn parts(outline: &[u8]) -> Vec<u16> {
    let mut out = Vec::new();
    if outline.len() < 10 || u16_at(outline, 0) & 0x8000 == 0 {
        return out;
    }
    let mut i = 10;
    loop {
        let flags = u16_at(outline, i);
        if i + 4 > outline.len() {
            return out;
        }
        out.push(u16_at(outline, i + 2));
        i += 4 + if flags & 1 != 0 { 4 } else { 2 };
        i += match flags {
            x if x & 0x08 != 0 => 2,
            x if x & 0x40 != 0 => 4,
            x if x & 0x80 != 0 => 8,
            _ => 0,
        };
        if flags & 0x20 == 0 {
            return out;
        }
    }
}

fn font_file(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let sum = |b: &[u8]| b.chunks(4).fold(0u32, |s, c| s.wrapping_add(c.iter().enumerate().fold(0, |v, (i, x)| v | u32::from(*x) << (24 - 8 * i))));
    let n = tables.len() as u16;
    let log = n.ilog2() as u16;
    let mut out = 0x0001_0000u32.to_be_bytes().to_vec();
    for v in [n, 16 << log, log, 16 * (n - (1 << log))] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
    let mut head = 0;
    for (tag, d) in tables {
        if tag == b"head" {
            head = at;
        }
        out.extend_from_slice(tag);
        for v in [sum(d), at as u32, d.len() as u32] {
            out.extend_from_slice(&v.to_be_bytes());
        }
        at += d.len().next_multiple_of(4);
    }
    for (_, d) in tables {
        out.extend_from_slice(d);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let whole = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
    out[head + 8..head + 12].copy_from_slice(&whole.to_be_bytes());
    out
}

/// An outline as the operators of a page.
struct Pen {
    out: Vec<u8>,
    last: [f64; 2],
}

impl Pen {
    fn write(&mut self, points: &[[f64; 2]], op: &[u8]) {
        for p in points {
            num(&mut self.out, p[0]);
            self.out.push(b' ');
            num(&mut self.out, p[1]);
            self.out.push(b' ');
        }
        self.out.extend_from_slice(op);
        self.out.push(b'\n');
        if let Some(p) = points.last() {
            self.last = *p;
        }
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.write(&[[x.into(), y.into()]], b"m");
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.write(&[[x.into(), y.into()]], b"l");
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, m, b) = (self.last, [f64::from(x1), f64::from(y1)], [f64::from(x), f64::from(y)]);
        let near = |p: [f64; 2]| [p[0] + (m[0] - p[0]) * 2.0 / 3.0, p[1] + (m[1] - p[1]) * 2.0 / 3.0];
        self.write(&[near(a), near(b), b], b"c");
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.write(&[[x1.into(), y1.into()], [x2.into(), y2.into()], [x.into(), y.into()]], b"c");
    }
    fn close(&mut self) {
        self.out.extend_from_slice(b"h\n");
    }
}

/// Glyphs of a font that is no TrueType: each is a drawing of its own.
fn drawn(pdf: &mut Pdf, f: usize, glyphs: &[u16], said: &BTreeMap<u16, String>) -> Id {
    let face = font::face(f);
    let (mut procs, mut names, mut widths) = (String::new(), String::new(), Vec::new());
    let mut codes = Vec::new();
    let mut whole = [0i16; 4];
    for (code, g) in glyphs.iter().enumerate() {
        let advance = f64::from(face.glyph_hor_advance(GlyphId(*g)).unwrap_or(0));
        let mut pen = Pen { out: Vec::new(), last: [0.0; 2] };
        let b = face.outline_glyph(GlyphId(*g), &mut pen);
        let b = b.map_or([0, 0, 0, 0], |b| [b.x_min, b.y_min, b.x_max, b.y_max]);
        whole = [whole[0].min(b[0]), whole[1].min(b[1]), whole[2].max(b[2]), whole[3].max(b[3])];
        let mut body = Vec::new();
        num(&mut body, advance);
        body.extend_from_slice(format!(" 0 {} {} {} {} d1\n", b[0], b[1], b[2], b[3]).as_bytes());
        body.extend_from_slice(&pen.out);
        if !pen.out.is_empty() {
            body.push(b'f');
        }
        let id = pdf.stream("", &body);
        let _ = write!(procs, "/g{code} {id} 0 R");
        let _ = write!(names, "/g{code}");
        num(&mut widths, advance);
        widths.push(b' ');
        codes.push((code as u32, said[g].as_str()));
    }
    let map = to_unicode(pdf, &codes, false);
    let k = 1.0 / units(f);
    pdf.add(format!(
        "<</Type/Font/Subtype/Type3/FontBBox[{} {} {} {}]/FontMatrix[{k:.8} 0 0 {k:.8} 0 0]/Resources<<>>/CharProcs<<{procs}>>/Encoding<</Type/Encoding/Differences[0{names}]>>/FirstChar 0/LastChar {}/Widths[{}]/ToUnicode {map} 0 R>>",
        whole[0], whole[1], whole[2], whole[3], glyphs.len() - 1, String::from_utf8(widths).expect("digits").trim_end(),
    ))
}
