// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! A TABLE entity as lines and texts: the grid from the column widths and row heights, and the text of every cell
//! placed by the alignment of the cell. The table hangs down from its insertion point along its horizontal direction.
//! A table that points at an anonymous block is drawn from the same numbers: the block of a table in a file made
//! by another program is the same grid, and the numbers are what this reader is sure of.
use acadrust::entities::Table;
use acadrust::types::Vector3;

use crate::font;
use crate::scene_build::plain_text;

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Line([f64; 6]),
    Text { p: [f64; 3], s: String, h: f64, rot: f64 },
}

fn unit(v: Vector3) -> Option<Vector3> {
    let l = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if l < 1e-12 || !l.is_finite() {
        None
    } else {
        Some(Vector3::new(v.x / l, v.y / l, v.z / l))
    }
}

fn cross(a: Vector3, b: Vector3) -> Vector3 {
    Vector3::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

/// 1..=9 (top left, top centre, ... bottom right) as (horizontal, vertical) with 0 = start, 1 = middle, 2 = end.
fn alignment(code: i32) -> Option<(u8, u8)> {
    if (1..=9).contains(&code) {
        let c = code - 1;
        Some(((c % 3) as u8, (c / 3) as u8))
    } else {
        None
    }
}

/// Lines and texts of a table; empty when it has no rows or no columns.
pub fn parts(t: &Table) -> Vec<Part> {
    let (nr, nc) = (t.rows.len(), t.columns.len());
    if nr == 0 || nc == 0 || nr > 5000 || nc > 500 {
        return vec![];
    }
    let right = unit(t.horizontal_direction).unwrap_or(Vector3::new(1.0, 0.0, 0.0));
    let normal = unit(t.normal).unwrap_or(Vector3::new(0.0, 0.0, 1.0));
    let up = unit(cross(normal, right)).unwrap_or(Vector3::new(0.0, 1.0, 0.0));
    let origin = t.insertion_point;
    let at = |x: f64, y: f64| -> [f64; 3] {
        [origin.x + right.x * x + up.x * y, origin.y + right.y * x + up.y * y, origin.z + right.z * x + up.z * y]
    };
    let mut xs = vec![0.0];
    for c in &t.columns {
        xs.push(xs[xs.len() - 1] + c.width.max(0.0));
    }
    let mut ys = vec![0.0];
    for r in &t.rows {
        ys.push(ys[ys.len() - 1] - r.height.max(0.0));
    }
    let rot = right.y.atan2(right.x).to_degrees();

    // cells covered by a merged cell lose the lines inside it
    let mut covered = vec![vec![None::<(usize, usize, usize, usize)>; nc]; nr];
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate().take(nc) {
            let (mw, mh) = (cell.merge_width.max(1) as usize, cell.merge_height.max(1) as usize);
            if mw > 1 || mh > 1 {
                let (r1, c1) = ((r + mh - 1).min(nr - 1), (c + mw - 1).min(nc - 1));
                for rr in r..=r1 {
                    for cc in c..=c1 {
                        covered[rr][cc] = Some((r, c, r1, c1));
                    }
                }
            }
        }
    }
    let same = |a: Option<(usize, usize, usize, usize)>, b: Option<(usize, usize, usize, usize)>| a.is_some() && a == b;
    let mut out: Vec<Part> = Vec::new();
    // horizontal lines: line k is above row k; a run of columns without merged cells across it is one line
    for k in 0..=nr {
        let mut start: Option<usize> = None;
        for c in 0..=nc {
            let cut = c == nc || (k > 0 && k < nr && same(covered[k - 1][c], covered[k][c]));
            match (start, cut) {
                (None, false) => start = Some(c),
                (Some(s), true) => {
                    let (a, b) = (at(xs[s], ys[k]), at(xs[c], ys[k]));
                    out.push(Part::Line([a[0], a[1], a[2], b[0], b[1], b[2]]));
                    start = None;
                }
                _ => {}
            }
        }
    }
    for k in 0..=nc {
        let mut start: Option<usize> = None;
        for r in 0..=nr {
            let cut = r == nr || (k > 0 && k < nc && same(covered[r][k - 1], covered[r][k]));
            match (start, cut) {
                (None, false) => start = Some(r),
                (Some(s), true) => {
                    let (a, b) = (at(xs[k], ys[s]), at(xs[k], ys[r]));
                    out.push(Part::Line([a[0], a[1], a[2], b[0], b[1], b[2]]));
                    start = None;
                }
                _ => {}
            }
        }
    }

    // the text of the cells
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate().take(nc) {
            let raw = cell.text_value();
            if raw.trim().is_empty() {
                continue;
            }
            let (r1, c1) = match covered[r][c] {
                Some((r0, c0, r1, c1)) if (r0, c0) == (r, c) => (r1, c1),
                Some(_) => continue, // inside a merged cell, the master carries the text
                None => (r, c),
            };
            let content = cell.content();
            let style = cell.style.as_ref().or(row.style.as_ref()).or(t.columns[c].style.as_ref()).or(t.base_style.as_ref());
            let row_h = ys[r] - ys[r1 + 1];
            let h = [content.map(|x| x.text_height), style.map(|s| s.text_height)]
                .into_iter()
                .flatten()
                .find(|h| h.is_finite() && *h > 1e-9)
                .unwrap_or(row_h * 0.4);
            let (ha, va) = style
                .and_then(|s| alignment(s.alignment))
                .or_else(|| content.and_then(|x| alignment(x.alignment)))
                .unwrap_or((1, 1));
            let margin = style.map(|s| s.margin_left).filter(|m| m.is_finite() && *m > 0.0).unwrap_or(h * 0.3).min(h);
            let lines: Vec<String> = plain_text(raw).split('\n').map(str::to_owned).collect();
            let (x0, x1) = (xs[c] + margin, xs[c1 + 1] - margin);
            let block_h = h + (lines.len() as f64 - 1.0) * h * 1.5;
            let (top, bottom) = (ys[r] - margin, ys[r1 + 1] + margin);
            // the baseline of the first line
            let y_first = match va {
                0 => top - h,
                1 => (top + bottom) / 2.0 + block_h / 2.0 - h,
                _ => bottom + block_h - h,
            };
            for (i, line) in lines.iter().enumerate() {
                if line.trim().is_empty() {
                    continue;
                }
                let w = font::text_width(line, h);
                let x = match ha {
                    0 => x0,
                    1 => (x0 + x1) / 2.0 - w / 2.0,
                    _ => x1 - w,
                };
                let y = y_first - i as f64 * h * 1.5;
                out.push(Part::Text { p: at(x, y), s: line.clone(), h, rot });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use acadrust::entities::{TableColumn, TableRow};

    fn table(rows: usize, cols: usize) -> Table {
        let mut t = Table::new(Vector3::new(100.0, 200.0, 0.0), 0, 0);
        t.rows.clear();
        t.columns.clear();
        t.insertion_point = Vector3::new(100.0, 200.0, 0.0);
        t.horizontal_direction = Vector3::new(1.0, 0.0, 0.0);
        t.normal = Vector3::new(0.0, 0.0, 1.0);
        for _ in 0..cols {
            t.columns.push(TableColumn::with_width(30.0));
        }
        for _ in 0..rows {
            let mut r = TableRow::new(cols);
            r.height = 10.0;
            t.rows.push(r);
        }
        t
    }

    #[test]
    fn a_two_by_two_table_has_three_and_three_lines() {
        let mut t = table(2, 2);
        for (r, c, s) in [(0, 0, "A"), (0, 1, "B"), (1, 0, "C"), (1, 1, "D")] {
            t.rows[r].cells[c].set_text(s);
        }
        let parts = parts(&t);
        let lines: Vec<_> = parts.iter().filter_map(|p| if let Part::Line(l) = p { Some(*l) } else { None }).collect();
        let texts: Vec<_> = parts.iter().filter(|p| matches!(p, Part::Text { .. })).collect();
        assert_eq!(lines.len(), 6);
        assert_eq!(texts.len(), 4);
        let horizontal = lines.iter().filter(|l| (l[1] - l[4]).abs() < 1e-9).count();
        assert_eq!(horizontal, 3);
        // the outer frame: 60 wide, 20 high, hanging down from (100, 200)
        let xmax = lines.iter().map(|l| l[0].max(l[3])).fold(f64::MIN, f64::max);
        let ymin = lines.iter().map(|l| l[1].min(l[4])).fold(f64::MAX, f64::min);
        assert!((xmax - 160.0).abs() < 1e-9 && (ymin - 180.0).abs() < 1e-9);
    }

    #[test]
    fn a_merged_cell_loses_the_lines_inside_it() {
        let mut t = table(2, 2);
        t.rows[0].cells[0].merge_width = 2;
        t.rows[0].cells[0].set_text("wide");
        let lines = parts(&t).into_iter().filter(|p| matches!(p, Part::Line(_))).count();
        // the vertical line at x = 30 is cut in the first row: it stays in the second row only
        // horizontal: 3 full; vertical: x=0 (1), x=30 (second row only: 1), x=60 (1)
        assert_eq!(lines, 6);
        let texts: Vec<_> = parts(&t).into_iter().filter_map(|p| if let Part::Text { p, h, .. } = p { Some((p, h)) } else { None }).collect();
        assert_eq!(texts.len(), 1);
        // centred over both columns: the middle is x = 130
        let (p, h) = texts[0];
        assert!((p[0] + font::text_width("wide", h) / 2.0 - 130.0).abs() < 1e-6, "{texts:?}");
    }

    #[test]
    fn an_empty_table_draws_nothing() {
        let mut t = Table::new(Vector3::ZERO, 3, 3);
        t.rows.clear();
        assert!(parts(&t).is_empty());
        t.columns.clear();
        assert!(parts(&t).is_empty());
    }
}
