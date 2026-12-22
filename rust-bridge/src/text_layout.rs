// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! С22: where the lines of a TEXT or an MTEXT go, by the rules of the DXF reference (the way AutoCAD and ezdxf place
//! them). The result is one line per row of letters, each given by the LEFT END OF ITS BASELINE, its height (of a
//! capital) and, where the place depended on it, its width: every drawer (the GL view, the raster of `view`, the
//! canvas of the app) starts a line from that point, so a text "in the middle" is in the middle everywhere.
//!
//! TEXT (group codes): the point is the insertion point (10) when 72 and 73 are both 0, else the alignment point (11).
//! - 72 horizontal: 0 left, 1 centre (-w/2), 2 right (-w), 4 "middle" (the centre on both axes), 3 "aligned" and
//!   5 "fit": the line runs from the insertion point to the alignment point; "fit" keeps the height (40) and stretches
//!   the width, "aligned" keeps the proportions (the height follows the width).
//! - 73 vertical, the baseline: on the point (0), above it by the descent of the letters (1, bottom), under it by h/2
//!   (2, middle), under it by h (3, top).
//! - 41 width factor stretches the line along itself.
//!
//! MTEXT: the attachment point (71, 1..9) puts the top, middle or bottom and the left, centre or right of the block of
//! lines on the insertion point. The top of the block is the top of the capitals of the first line, its bottom the
//! baseline of the last; the lines are [`LINE_STEP`] x the spacing factor (44) heights apart; centre and right are
//! taken line by line, each by its own width. A width (41) above 0 wraps a line at its spaces where it would be wider
//! (a single word is never cut); a width of exactly [`READER_DEFAULT_WIDTH`] is what a drawing saved by an earlier
//! version holds for a text without a width, and does not wrap. The direction of the X axis (11/21/31) turns the text
//! when it is given; the reader already gives it as the rotation.
//!
//! Coordinates here are those of the plane of the entity (OCS for TEXT, as the existing scene took MTEXT too); the
//! caller turns them into WCS.
use acadrust::entities::{AttachmentPoint, MText, Text, TextHorizontalAlignment as H, TextVerticalAlignment as V};

use crate::font;
use crate::scene_build::plain_text;

/// The distance between the baselines of two lines, in capital heights (MTEXT spacing factor 1).
pub use crate::font::LINE_STEP;

/// One row of letters.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The left end of the baseline, in the plane of the entity.
    pub at: [f64; 2],
    pub s: String,
    /// The height of a capital.
    pub h: f64,
    /// The width the line was laid out with (the font of the core, the width factor included). `None` when the place
    /// of the line did not depend on it (left and on the baseline): a drawer then draws its own font as it comes.
    pub w: Option<f64>,
}

/// The rows of a text and their direction (degrees in the plane of the entity).
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub lines: Vec<Line>,
    pub rot: f64,
}

fn finite_or(v: f64, d: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        d
    }
}

/// `p + R(rot) * (dx, dy)`.
fn offset(p: [f64; 2], rot_deg: f64, dx: f64, dy: f64) -> [f64; 2] {
    let (s, c) = rot_deg.to_radians().sin_cos();
    [p[0] + dx * c - dy * s, p[1] + dx * s + dy * c]
}

/// The rows of a TEXT entity.
pub fn text(t: &Text) -> Layout {
    // a TEXT is one row; a "\P" that some programs leave in one is read as a space
    let s = plain_text(&t.value).replace('\n', " ");
    let h = finite_or(t.height, 0.0);
    let wf = if t.width_factor.is_finite() && t.width_factor > 0.0 { t.width_factor } else { 1.0 };
    let ins = [finite_or(t.insertion_point.x, 0.0), finite_or(t.insertion_point.y, 0.0)];
    let rot = finite_or(t.rotation.to_degrees(), 0.0);
    let (ha, va) = (t.horizontal_alignment, t.vertical_alignment);
    let plain = matches!((ha, va), (H::Left, V::Baseline));
    if plain && (wf - 1.0).abs() < 1e-12 {
        return Layout { lines: vec![Line { at: ins, s, h, w: None }], rot };
    }
    let natural = font::text_width(&s, h);
    let second = t.alignment_point.map(|p| [p.x, p.y]).filter(|p| p[0].is_finite() && p[1].is_finite());
    if matches!(ha, H::Aligned | H::Fit) {
        if let Some(b) = second {
            let (dx, dy) = (b[0] - ins[0], b[1] - ins[1]);
            let len = (dx * dx + dy * dy).sqrt();
            if len > 1e-9 && natural > 0.0 {
                let ang = dy.atan2(dx).to_degrees();
                // fit: the height stays, the letters stretch; aligned: the whole text grows or shrinks to the length
                let hh = if ha == H::Fit { h } else { h * len / (natural * wf) };
                return Layout { lines: vec![Line { at: ins, s, h: hh, w: Some(len) }], rot: ang };
            }
        }
        // without a second point the line starts at the insertion point
        return Layout { lines: vec![Line { at: ins, s, h, w: Some(natural * wf) }], rot };
    }
    let w = natural * wf;
    let anchor = if plain { ins } else { second.unwrap_or(ins) };
    let dx = match ha {
        H::Center | H::Middle => -w / 2.0,
        H::Right => -w,
        _ => 0.0,
    };
    let dy = if ha == H::Middle {
        -h / 2.0
    } else {
        match va {
            V::Baseline => 0.0,
            V::Bottom => font::descent() * h,
            V::Middle => -h / 2.0,
            V::Top => -h,
        }
    };
    Layout { lines: vec![Line { at: offset(anchor, rot, dx, dy), s, h, w: Some(w) }], rot }
}

/// (column, row) of an attachment point: 0 left / top, 1 centre / middle, 2 right / bottom.
fn cell(ap: AttachmentPoint) -> (u8, u8) {
    let k = ap as u8 - 1;
    (k % 3, k / 3)
}

/// The rows of an MTEXT entity.
pub fn mtext(m: &MText) -> Layout {
    let text = plain_text(&m.value);
    let h = finite_or(m.height, 0.0);
    let ins = [finite_or(m.insertion_point.x, 0.0), finite_or(m.insertion_point.y, 0.0)];
    let rot = finite_or(m.rotation.to_degrees(), 0.0);
    let (col, row) = cell(m.attachment_point);
    let width = m.rectangle_width;
    // Up to 1.3.5 the reader gave 10 to an MTEXT whose file says no width (41 is optional: ezdxf leaves it out), and a
    // save wrote it: such a text must not come out one word per row, so exactly that value is taken for "not given".
    let wraps = width.is_finite() && width > 0.0 && (width - READER_DEFAULT_WIDTH).abs() > 1e-12 && h > 0.0;
    let mut rows: Vec<String> = Vec::new();
    for para in text.split('\n').take(MAX_ROWS) {
        if wraps {
            rows.extend(wrap(para, width, h));
        } else {
            rows.push(para.to_string());
        }
    }
    rows.truncate(MAX_ROWS);
    let factor = if m.line_spacing_factor.is_finite() && m.line_spacing_factor > 0.0 { m.line_spacing_factor } else { 1.0 };
    let step = LINE_STEP * factor * h;
    let n = rows.len().max(1);
    let block = h + (n as f64 - 1.0) * step;
    // the baseline of the first row, from the insertion point
    let y0 = match row {
        0 => -h,
        1 => block / 2.0 - h,
        _ => block - h,
    };
    let lines = rows
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            let w = (col != 0 || wraps).then(|| font::text_width(&s, h));
            let x = match col {
                0 => 0.0,
                1 => -w.unwrap_or(0.0) / 2.0,
                _ => -w.unwrap_or(0.0),
            };
            let y = y0 - i as f64 * step;
            Line { at: offset(ins, rot, x, y), s, h, w }
        })
        .collect();
    Layout { lines, rot }
}

/// The width that drawings saved by SikkatuCAD up to 1.3.5 hold for an MTEXT that had none (`acadrust` 0.5 gave it to
/// every such text; it is still the width of a new `MText`).
pub const READER_DEFAULT_WIDTH: f64 = 10.0;

/// The most rows one text gives (a text of thousands of lines is a mistake of the file, not a note to read).
const MAX_ROWS: usize = 500;

/// A paragraph cut at its spaces into rows no wider than `width` for capitals `h` high, as AutoCAD wraps an MTEXT of
/// a given width. A word wider than the width stays whole on a row of its own; spaces between words are kept as one.
pub fn wrap(paragraph: &str, width: f64, h: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut row = String::new();
    // a hair over the width still fits: a row of exactly that width must not jump for a rounding
    let limit = width * (1.0 + 1e-9) + 1e-9;
    for word in paragraph.split(' ').filter(|w| !w.is_empty()) {
        if row.is_empty() {
            row.push_str(word);
            continue;
        }
        let candidate = format!("{row} {word}");
        if font::text_width(&candidate, h) <= limit {
            row = candidate;
        } else {
            out.push(std::mem::take(&mut row));
            row.push_str(word);
        }
        if out.len() >= MAX_ROWS {
            return out;
        }
    }
    out.push(row);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use acadrust::types::Vector3;

    fn txt(s: &str, h: f64, ha: H, va: V) -> Text {
        let mut t = Text::with_value(s, Vector3::new(100.0, 200.0, 0.0)).with_height(h);
        t.horizontal_alignment = ha;
        t.vertical_alignment = va;
        t.alignment_point = Some(Vector3::new(500.0, 600.0, 0.0));
        t
    }

    #[test]
    fn a_left_text_on_its_baseline_stays_at_its_insertion_point() {
        let mut t = txt("A1", 10.0, H::Left, V::Baseline);
        t.alignment_point = None;
        let l = text(&t);
        assert_eq!(l.lines.len(), 1);
        assert_eq!(l.lines[0].at, [100.0, 200.0]);
        assert_eq!(l.lines[0].w, None, "no width needed, the drawer uses its own font");
    }

    #[test]
    fn centre_and_middle_put_the_box_around_the_alignment_point() {
        let t = txt("12", 10.0, H::Center, V::Middle);
        let l = text(&t);
        let w = font::text_width("12", 10.0);
        let at = l.lines[0].at;
        assert!((at[0] - (500.0 - w / 2.0)).abs() < 1e-9 && (at[1] - 595.0).abs() < 1e-9, "{at:?}");
        assert_eq!(l.lines[0].w, Some(w));
    }

    #[test]
    fn fit_keeps_the_height_and_aligned_scales_it() {
        let mut t = txt("ABC", 10.0, H::Fit, V::Baseline);
        t.alignment_point = Some(Vector3::new(100.0, 300.0, 0.0));
        let l = text(&t);
        assert!((l.rot - 90.0).abs() < 1e-9 && l.lines[0].h == 10.0 && l.lines[0].w == Some(100.0));
        t.horizontal_alignment = H::Aligned;
        let l = text(&t);
        let natural = font::text_width("ABC", 10.0);
        assert!((l.lines[0].h - 10.0 * 100.0 / natural).abs() < 1e-9);
    }

    #[test]
    fn mtext_wraps_at_spaces_and_never_cuts_a_word() {
        let w1 = font::text_width("Спальня", 250.0);
        let rows = wrap("Спальня  Гостиная Кухня", w1 * 1.2, 250.0);
        assert_eq!(rows, vec!["Спальня", "Гостиная", "Кухня"]);
        assert_eq!(wrap("Длинноесловобезпробелов", 10.0, 250.0), vec!["Длинноесловобезпробелов"]);
        assert_eq!(wrap("", 10.0, 250.0), vec![""]);
    }

    #[test]
    fn mtext_rows_hang_from_the_top_and_centre_one_by_one() {
        let mut m = MText::with_value("AB\\PCDEF", Vector3::new(0.0, 0.0, 0.0));
        m.height = 10.0;
        m.rectangle_width = 0.0;
        m.attachment_point = AttachmentPoint::MiddleCenter;
        let l = mtext(&m);
        assert_eq!(l.lines.len(), 2);
        let step = LINE_STEP * 10.0;
        // the block: from the top of the first row (10 above its baseline) to the baseline of the second
        let top = l.lines[0].at[1] + 10.0;
        let bottom = l.lines[1].at[1];
        assert!((top + bottom).abs() < 1e-9, "the middle of the block is on the point: {top} {bottom}");
        assert!((l.lines[0].at[1] - l.lines[1].at[1] - step).abs() < 1e-9);
        for line in &l.lines {
            let w = line.w.unwrap();
            assert!((line.at[0] + w / 2.0).abs() < 1e-9, "each row centred by its own width");
        }
    }
}
