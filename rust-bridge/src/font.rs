// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! The font of the raster views and of the texts of a drawing on the screen. Letters of any script, as far as there
//! is a font for them:
//!
//! - built in: DejaVu Sans (Latin, Greek, Cyrillic, Armenian, Georgian, Hebrew, Arabic, Lao and signs) and Noto Sans
//!   Thai (see `assets/README.md` for the files and the licences);
//! - the fonts of the device for the rest, found by the script of a letter the first time one is met (Chinese,
//!   Japanese, Korean, the scripts of India and others): `/system/fonts` on Android, the usual folders on a computer,
//!   and the folders in `SIKKATU_FONT_DIRS` (separated by `:` or `;`).
//!
//! A text is cut into the parts that run one way (`unicode-bidi`: Arabic and Hebrew from right to left, the numbers and the
//! Latin words among them from left to right), each part into runs of one font, and each run is shaped (`rustybuzz`): Thai
//! vowels and tone marks sit on their consonant, Arabic letters join, Indic letters form their clusters. The outline of every
//! glyph is flattened and triangulated once and kept; a text is those triangles moved to their places. A letter no
//! font has is drawn as "?".
//!
//! Sizes are given as the height of a capital letter (of DejaVu Sans), which is what the height of a TEXT entity means.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
use rustybuzz::Direction;
use unicode_bidi::BidiInfo;
use unicode_script::{Script, UnicodeScript};

use crate::fill::{self, Loop};

static DEJAVU: &[u8] = include_bytes!("../assets/DejaVuSans.ttf");
static THAI: &[u8] = include_bytes!("../assets/NotoSansThai-Regular.ttf");

/// Flattening steps of a quadratic or cubic curve of a glyph.
const CURVE_STEPS: usize = 6;

/// One glyph in units of its font (y up), triangulated, and its advance.
pub struct Glyph {
    pub verts: Vec<[f32; 2]>,
    pub tris: Vec<u32>,
    pub advance: f32,
}

/// A font the texts can use: its shaping face and its size of an em in font units.
struct Font {
    face: rustybuzz::Face<'static>,
    em: f32,
}

/// The fonts in the order they are asked for a letter: the built-in ones first, then those of the device as found.
fn fonts() -> &'static RwLock<Vec<&'static Font>> {
    static F: OnceLock<RwLock<Vec<&'static Font>>> = OnceLock::new();
    F.get_or_init(|| {
        let mut v: Vec<&'static Font> = Vec::new();
        for data in [DEJAVU, THAI] {
            let face = rustybuzz::Face::from_slice(data, 0).expect("the embedded fonts are valid TrueType files");
            let em = face.units_per_em() as f32;
            v.push(Box::leak(Box::new(Font { face, em })));
        }
        RwLock::new(v)
    })
}

fn font(i: usize) -> &'static Font {
    fonts().read().unwrap_or_else(|e| e.into_inner())[i]
}

/// The height of a capital of the first font, in its units: the measure of every size.
fn cap_units() -> f32 {
    static C: OnceLock<f32> = OnceLock::new();
    *C.get_or_init(|| {
        let f = &font(0).face;
        f.capital_height().map(|c| c as f32).filter(|c| *c > 0.0).unwrap_or(0.729 * f.units_per_em() as f32)
    })
}

/// The first font that has a glyph for the letter, looking among the device's fonts when no font yet has it.
fn font_for(ch: char) -> Option<usize> {
    let has = |f: &Font| f.face.glyph_index(ch).is_some();
    if let Some(i) = fonts().read().unwrap_or_else(|e| e.into_inner()).iter().position(|f| has(f)) {
        return Some(i);
    }
    device_font_for(ch)
}

/// The folders where the device keeps its fonts.
fn font_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    if let Ok(extra) = std::env::var("SIKKATU_FONT_DIRS") {
        v.extend(extra.split([':', ';']).filter(|s| !s.is_empty()).map(PathBuf::from));
    }
    for d in ["/system/fonts", "/product/fonts", "/system/product/fonts", "/usr/share/fonts", "/usr/local/share/fonts", "/Library/Fonts", "/System/Library/Fonts", "C:\\Windows\\Fonts"] {
        v.push(PathBuf::from(d));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        v.push(home.join(".fonts"));
        v.push(home.join(".local/share/fonts"));
        v.push(home.join("Library/Fonts"));
    }
    v
}

/// Every font file under the font folders (four levels deep), read once.
fn font_files() -> &'static Vec<PathBuf> {
    static F: OnceLock<Vec<PathBuf>> = OnceLock::new();
    F.get_or_init(|| {
        fn walk(d: &std::path::Path, depth: usize, out: &mut Vec<PathBuf>) {
            let Ok(rd) = std::fs::read_dir(d) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    if depth < 4 {
                        walk(&p, depth + 1, out);
                    }
                } else if p.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc" | "otc")) {
                    out.push(p);
                }
            }
        }
        let mut out = Vec::new();
        for d in font_dirs() {
            walk(&d, 0, &mut out);
        }
        out.sort();
        out.dedup();
        out
    })
}

/// Parts of file names of the fonts that may have a letter of the script, the likeliest first.
fn names_for(script: Script) -> Vec<String> {
    let cjk = ["NotoSansCJK", "NotoSansSC", "NotoSansTC", "NotoSansJP", "NotoSansKR", "SourceHanSans", "NotoSerifCJK", "DroidSansFallback", "wqy", "msyh", "simsun", "PingFang", "Hiragino", "NanumGothic", "malgun"];
    let mut v: Vec<String> = match script {
        Script::Han | Script::Hiragana | Script::Katakana | Script::Bopomofo | Script::Hangul => cjk.iter().map(|s| s.to_string()).collect(),
        Script::Arabic => ["NotoNaskhArabic", "NotoSansArabic", "NotoKufiArabic"].iter().map(|s| s.to_string()).collect(),
        _ => Vec::new(),
    };
    let name: String = script.full_name().chars().filter(|c| c.is_alphanumeric()).collect();
    if !name.is_empty() && name != "Common" && name != "Inherited" && name != "Unknown" {
        v.push(format!("NotoSans{name}"));
        v.push(format!("NotoSerif{name}"));
        v.push(name);
    }
    for any in ["NotoSans-Regular", "NotoSansSymbols", "DroidSans", "Roboto-Regular", "FreeSans", "FreeSerif", "Arial Unicode", "unifont"] {
        v.push(any.to_string());
    }
    v
}

/// A regular face before bold, italic and the rest.
fn plain_first(p: &std::path::Path) -> u8 {
    let n = p.file_name().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
    let styled = ["bold", "italic", "oblique", "light", "thin", "black", "medium", "semi", "extra", "condensed", "mono", "ui-"];
    if n.contains("regular") {
        0
    } else if styled.iter().any(|s| n.contains(s)) {
        2
    } else {
        1
    }
}

/// Finds a font of the device for a letter no font has yet; it joins the fonts for good.
fn device_font_for(ch: char) -> Option<usize> {
    static TRIED: OnceLock<Mutex<(HashSet<PathBuf>, HashSet<char>)>> = OnceLock::new();
    let tried = TRIED.get_or_init(|| Mutex::new((HashSet::new(), HashSet::new())));
    let mut tried = tried.lock().unwrap_or_else(|e| e.into_inner());
    if tried.1.contains(&ch) {
        return None;
    }
    let script = ch.script();
    let prefer = match script {
        Script::Hangul => "KR",
        Script::Hiragana | Script::Katakana => "JP",
        _ => "SC",
    };
    for part in names_for(script) {
        let low = part.to_ascii_lowercase();
        let mut files: Vec<&PathBuf> = font_files()
            .iter()
            .filter(|p| p.file_name().and_then(|x| x.to_str()).is_some_and(|n| n.to_ascii_lowercase().contains(&low)))
            .collect();
        files.sort_by_key(|p| plain_first(p));
        for path in files {
            if tried.0.contains(path) {
                continue;
            }
            tried.0.insert(path.clone());
            let Ok(data) = std::fs::read(path) else { continue };
            let n = rustybuzz::ttf_parser::fonts_in_collection(&data).unwrap_or(1);
            // the face that has the letter; of a collection, the one of the language most likely
            let mut pick: Option<u32> = None;
            for k in 0..n {
                let Some(face) = rustybuzz::ttf_parser::Face::parse(&data, k).ok() else { continue };
                if face.glyph_index(ch).is_none() {
                    continue;
                }
                let named = face.names().into_iter().filter_map(|nm| nm.to_string()).any(|nm| nm.contains(&format!(" {prefer}")));
                if pick.is_none() || named {
                    pick = Some(k);
                }
                if named {
                    break;
                }
            }
            let Some(k) = pick else { continue };
            let data: &'static [u8] = Box::leak(data.into_boxed_slice());
            let Some(face) = rustybuzz::Face::from_slice(data, k) else { continue };
            let em = face.units_per_em() as f32;
            let mut all = fonts().write().unwrap_or_else(|e| e.into_inner());
            all.push(Box::leak(Box::new(Font { face, em })));
            return Some(all.len() - 1);
        }
    }
    tried.1.insert(ch);
    None
}

struct Flatten {
    loops: Vec<Loop>,
    cur: Loop,
    last: [f64; 2],
}

impl OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.last = [x as f64, y as f64];
        self.cur.push(self.last);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.last = [x as f64, y as f64];
        self.cur.push(self.last);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (self.last, [x1 as f64, y1 as f64], [x as f64, y as f64]);
        for i in 1..=CURVE_STEPS {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            self.cur.push([u * u * p0[0] + 2.0 * u * t * p1[0] + t * t * p2[0], u * u * p0[1] + 2.0 * u * t * p1[1] + t * t * p2[1]]);
        }
        self.last = p2;
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (p0, p1, p2, p3) = (self.last, [x1 as f64, y1 as f64], [x2 as f64, y2 as f64], [x as f64, y as f64]);
        for i in 1..=CURVE_STEPS {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.cur.push([a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]]);
        }
        self.last = p3;
    }
    fn close(&mut self) {
        if self.cur.len() >= 3 {
            self.loops.push(std::mem::take(&mut self.cur));
        } else {
            self.cur.clear();
        }
    }
}

fn build_glyph(f: &Font, gid: GlyphId) -> Glyph {
    let advance = f.face.glyph_hor_advance(gid).unwrap_or(0) as f32;
    let mut b = Flatten { loops: vec![], cur: vec![], last: [0.0, 0.0] };
    let has_outline = f.face.outline_glyph(gid, &mut b).is_some();
    b.close();
    if !has_outline || b.loops.is_empty() {
        return Glyph { verts: vec![], tris: vec![], advance };
    }
    match fill::triangulate(&b.loops) {
        Some((v, t)) => Glyph { verts: v.into_iter().map(|p| [p[0] as f32, p[1] as f32]).collect(), tris: t, advance },
        None => Glyph { verts: vec![], tris: vec![], advance },
    }
}

fn glyph(font_index: usize, gid: u16) -> Arc<Glyph> {
    static CACHE: OnceLock<Mutex<HashMap<(usize, u16), Arc<Glyph>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(g) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&(font_index, gid)) {
        return g.clone();
    }
    let g = Arc::new(build_glyph(font(font_index), GlyphId(gid)));
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert((font_index, gid), g.clone());
    g
}

/// A shaped line at the size where a capital is one unit high: its glyphs (font, glyph, place, scale of the font's
/// units) and its width.
struct Line {
    glyphs: Vec<(usize, u16, [f64; 2], f64)>,
    width: f64,
}

/// A line that was laid out once is kept: the same words stand in a drawing many times.
fn shape_line(s: &str) -> Arc<Line> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Line>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(l) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(s) {
        return l.clone();
    }
    let (row, width) = row(s);
    let line = Arc::new(Line { glyphs: row.into_iter().map(|g| (g.font, g.id, g.at, g.k)).collect(), width });
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if c.len() > 8192 {
        c.clear();
    }
    c.insert(s.to_string(), line.clone());
    line
}

/// One glyph of a shaped line, at the size where a capital is one unit high.
pub(crate) struct Placed {
    pub font: usize,
    pub id: u16,
    pub at: [f64; 2],
    /// The scale of the units of the font.
    pub k: f64,
    /// The letters that it stands for; empty for a glyph that belongs to the one before it.
    pub text: String,
}

/// A line of text as glyphs from left to right, and its width.
///
/// Each part of the line runs its own way (UAX #9): Arabic and Hebrew words from the right, a number or a Latin word among them
/// still from the left, and a line that starts with such a word is laid out from the right.
pub(crate) fn row(s: &str) -> (Vec<Placed>, f64) {
    let line: String = s.chars().filter(|c| !c.is_control()).collect();
    let ways = BidiInfo::new(&line, None);
    let mut glyphs = Vec::new();
    let mut x = 0.0f64;
    for paragraph in &ways.paragraphs {
        let (levels, parts) = ways.visual_runs(paragraph, paragraph.range.clone());
        for part in parts {
            x = lay_part(&line[part.clone()], levels[part.start].is_rtl(), x, &mut glyphs);
        }
    }
    (glyphs, x)
}

/// Lays out a part of a line that runs one way, from `x` on; the place where it ends. The part is cut into runs of one font (a
/// letter stays in the font of the run when that font has it: marks keep their base, spaces and digits do not split a run),
/// and each run is shaped.
fn lay_part(part: &str, from_right: bool, mut x: f64, glyphs: &mut Vec<Placed>) -> f64 {
    let mut runs: Vec<(usize, String)> = Vec::new();
    for ch in part.chars() {
        let stay = runs.last().filter(|(f, _)| font(*f).face.glyph_index(ch).is_some()).map(|(f, _)| *f);
        let (f, ch) = match stay.or_else(|| font_for(ch)) {
            Some(f) => (f, ch),
            None => (0, '?'),
        };
        match runs.last_mut() {
            Some((g, text)) if *g == f => text.push(ch),
            _ => runs.push((f, ch.to_string())),
        }
    }
    if from_right {
        runs.reverse();
    }
    let size = cap_units() as f64; // the units of the first font in a capital: one unit high is this many
    let em0 = font(0).em as f64;
    for (f, text) in runs {
        let fo = font(f);
        let k = (em0 / fo.em as f64) / size;
        let mut buf = rustybuzz::UnicodeBuffer::new();
        buf.push_str(&text);
        buf.guess_segment_properties();
        buf.set_direction(if from_right { Direction::RightToLeft } else { Direction::LeftToRight });
        let out = rustybuzz::shape(&fo.face, &[], buf);
        let mut clusters: Vec<usize> = out.glyph_infos().iter().map(|i| i.cluster as usize).collect();
        clusters.sort_unstable();
        clusters.dedup();
        let mut said = None;
        for (info, pos) in out.glyph_infos().iter().zip(out.glyph_positions()) {
            let at = [x + pos.x_offset as f64 * k, pos.y_offset as f64 * k];
            let from = info.cluster as usize;
            let to = clusters.iter().find(|c| **c > from).copied().unwrap_or(text.len());
            let stands = if said == Some(from) { String::new() } else { text.get(from..to).unwrap_or("").to_string() };
            said = Some(from);
            glyphs.push(Placed { font: f, id: info.glyph_id as u16, at, k, text: stands });
            x += pos.x_advance as f64 * k;
        }
    }
    x
}

/// The face of a font of [`Placed`].
pub(crate) fn face(i: usize) -> &'static rustybuzz::Face<'static> {
    &font(i).face
}

/// The distance between the baselines of two lines of a text, in capital heights (an MTEXT of spacing factor 1).
pub const LINE_STEP: f64 = 1.6;

/// How far the letters hang below the baseline (the descender of the first font), in capital heights: the baseline of
/// a TEXT aligned at its "bottom" is this much above its point (С22).
pub fn descent() -> f64 {
    static D: OnceLock<f64> = OnceLock::new();
    *D.get_or_init(|| {
        let f = &font(0).face;
        let d = -(f.descender() as f64) / cap_units() as f64;
        if d.is_finite() && d > 0.0 { d } else { 0.3 }
    })
}

/// Width of a one-line text whose capital letters are `cap_height` high.
pub fn text_width(s: &str, cap_height: f64) -> f64 {
    shape_line(s).width * cap_height
}

/// The triangles of a one-line text with its left end of the baseline at the origin, y up, capital letters
/// `cap_height` high: vertices and indices.
pub fn text_triangles(s: &str, cap_height: f64) -> (Vec<[f64; 2]>, Vec<u32>) {
    let line = shape_line(s);
    let mut verts: Vec<[f64; 2]> = Vec::new();
    let mut tris: Vec<u32> = Vec::new();
    for (f, gid, at, k) in &line.glyphs {
        let g = glyph(*f, *gid);
        let base = verts.len() as u32;
        verts.extend(g.verts.iter().map(|v| [(at[0] + v[0] as f64 * k) * cap_height, (at[1] + v[1] as f64 * k) * cap_height]));
        tris.extend(g.tris.iter().map(|i| base + i));
    }
    (verts, tris)
}

/// Whether some font (built in or of the device) has a letter.
pub fn has_letter(ch: char) -> bool {
    font_for(ch).is_some()
}

/// Units per em over the height of a capital: a font size for a given capital height is `cap_height * em_per_cap()`.
pub fn em_per_cap() -> f64 {
    (font(0).em / cap_units()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_fonts_have_what_a_drawing_needs() {
        for ch in "Спальня 12,5 м²°±×Ø№%ёЁABCabc0123456789 ΑΩ שלום مرحبا Բարև გამარჯობა ห้องนอน".chars().filter(|c| *c != ' ') {
            assert!(fonts().read().unwrap().iter().take(2).any(|f| f.face.glyph_index(ch).is_some()), "no glyph for {ch:?}");
        }
        assert!(DEJAVU.len() + THAI.len() < 700_000, "{} bytes", DEJAVU.len() + THAI.len());
    }

    #[test]
    fn thai_marks_sit_on_their_consonant() {
        // "กิ่": a consonant, a vowel above and a tone mark above it: one advance wide, the marks over the consonant
        let base = text_width("ก", 10.0);
        assert!((text_width("กิ่", 10.0) - base).abs() < 1e-9, "the marks take no room");
        let (v, _) = text_triangles("กิ่", 10.0);
        let (lo, hi) = v.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
        assert!(lo > -0.5 && hi < base + 0.5, "the marks stay over the consonant: {lo}..{hi} of {base}");
        let top = v.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!(top > 12.0, "the tone mark sits above the vowel: {top}");
    }

    #[test]
    fn arabic_letters_join_and_run_from_the_right() {
        let line = shape_line("سس");
        let alone = shape_line("س");
        assert_eq!(line.glyphs.len(), 2);
        assert!(line.glyphs.iter().all(|g| g.1 != alone.glyphs[0].1), "joined forms, not the letter alone");
    }

    /// The letters of a line as they stand on the paper, from left to right.
    fn seen(s: &str) -> String {
        row(s).0.iter().map(|g| g.text.as_str()).collect()
    }

    fn turned(word: &str) -> String {
        word.chars().rev().collect()
    }

    #[test]
    fn a_number_beside_arabic_and_hebrew_words_is_read_from_the_left() {
        // an area on an Arabic plan: it came out of the printer as 4.49
        assert_eq!(seen("94.4 م²"), "²م 94.4");
        assert_eq!(seen("غرفة 12"), format!("12 {}", turned("غرفة")));
        assert_eq!(seen("חדר 305"), format!("305 {}", turned("חדר")));
        // Latin words among Arabic ones, and the other way round
        assert_eq!(seen("مخطط DWG 2018"), format!("DWG 2018 {}", turned("مخطط")));
        assert_eq!(seen("Room غرفة 12"), format!("Room 12 {}", turned("غرفة")));
        // where nothing runs from the right, all stays as it is written
        for plain in ["Кухня 59.4 m²", "12,5 × 3,40 (Ø 20)", "ห้องนอน 12"] {
            assert_eq!(seen(plain).replace(' ', ""), plain.replace(' ', ""));
        }
    }

    #[test]
    fn a_bracket_opens_to_the_words_that_it_holds() {
        let (line, _) = row("غرفة (12)");
        let shape = |i: usize| line[i].id;
        let glyph = |c: char| font(0).face.glyph_index(c).unwrap().0;
        assert_eq!(seen("غرفة (12)"), format!(")12( {}", turned("غرفة")));
        assert_eq!((shape(0), shape(3)), (glyph('('), glyph(')')), "they look the other way");
    }

    #[test]
    fn a_letter_of_a_font_of_the_device_is_drawn_when_the_device_has_one() {
        // Chinese is not built in; where the computer has a font with it (Noto CJK here), it is drawn, not "?"
        if !has_letter('中') {
            return;
        }
        let q = text_triangles("?", 10.0).1.len();
        let (v, t) = text_triangles("中", 10.0);
        assert!(!v.is_empty() && t.len() != q, "a Chinese glyph, not a question mark");
        let w = text_width("中", 10.0);
        assert!(w > 10.0 && w < 20.0, "a square glyph about an em wide: {w}");
    }

    #[test]
    fn widths_grow_with_the_text_and_the_height() {
        let a = text_width("H", 10.0);
        assert!(a > 5.0 && a < 12.0, "{a}");
        // H does not kern with H; a pair that kerns ("AV") is narrower than its letters apart
        assert!((text_width("HH", 10.0) - 2.0 * a).abs() < 1e-9);
        assert!(text_width("AV", 10.0) < text_width("A", 10.0) + text_width("V", 10.0));
        assert!((text_width("H", 20.0) - 2.0 * a).abs() < 1e-9);
        assert_eq!(text_width("", 10.0), 0.0);
    }

    #[test]
    fn a_capital_is_as_high_as_asked_and_a_hole_stays_a_hole() {
        let (v, t) = text_triangles("H", 10.0);
        let top = v.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        assert!((top - 10.0).abs() < 0.2, "{top}");
        assert!(!t.is_empty() && t.len() % 3 == 0);
        // the area of an "O" is smaller than the box around it, because of the counter
        let (v, t) = text_triangles("O", 10.0);
        let area: f64 = t
            .chunks_exact(3)
            .map(|c| {
                let (a, b, d) = (v[c[0] as usize], v[c[1] as usize], v[c[2] as usize]);
                ((b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
            })
            .sum();
        let (w, h) = (text_width("O", 10.0), 10.0 * 1.04);
        assert!(area > 0.3 * w * h && area < 0.8 * w * h, "{area} of {}", w * h);
    }

    #[test]
    fn the_descent_is_a_third_of_a_capital_or_so() {
        let d = descent();
        assert!(d > 0.2 && d < 0.45, "{d}");
        // a "p" hangs about that far under the baseline
        let (v, _) = text_triangles("p", 10.0);
        let low = v.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
        assert!((low + d * 10.0).abs() < 0.8, "{low} vs {}", -d * 10.0);
    }

    #[test]
    fn missing_characters_do_not_break_a_text() {
        let (v, t) = text_triangles("a\u{4e2d}b", 5.0);
        assert!(!v.is_empty() && !t.is_empty());
    }
}
