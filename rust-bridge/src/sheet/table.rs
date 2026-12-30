// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Tables of a sheet, in millimetres of the paper: lines and letters, for no program has to know what a table is then.
//! A table that is longer than its place goes on beside itself and on the next sheet, its heading above each part.

use super::pen::{pad, wrapped, Set, Sheet, Side, ROW, TABLE};
use super::place::{Box4, Free, P2};

/// Letters of a table, and the smallest that it takes to get long words into a narrow column.
const CAPS: [f64; 3] = [2.5, 2.2, 1.8];
/// The title over a table.
const TITLE: f64 = 3.5;
/// As wide as the first row of a paragraph is set in; these letters are not drawn.
const SET_IN: &str = "MM";
/// How much room the title takes over the table.
pub(crate) const OVER: f64 = 8.0;
/// Between two things of a sheet.
pub(crate) const GAP: f64 = 10.0;
/// Between a table and the frame, or another table beside it.
pub(crate) const BESIDE: f64 = 5.0;

/// Draws into a cell: its upper left corner, its width and its height.
type Draws<'a> = Box<dyn Fn(&mut Sheet, P2, f64, f64) + 'a>;

pub(crate) enum Cell<'a> {
    Left(String),
    Middle(String),
    /// The number of a sheet of the same set: it leads there.
    Sheet(usize),
    /// Words that lead to the sheet of this number: its name.
    Leads(usize, String),
    /// A heading among the rows, with a line under it.
    Under(String),
    Drawn(Draws<'a>),
}

pub(crate) struct Table<'a> {
    pub title: String,
    pub columns: Vec<f64>,
    /// The heading: its height, and its cells from its upper left corner (left, top, right, bottom, downwards).
    pub head: (f64, Vec<([f64; 4], String)>),
    /// The least height of a row; a row with longer words has it twice or more.
    pub row: f64,
    pub rows: Vec<Vec<Cell<'a>>>,
    /// Paragraphs under a title and no table: no lines, the first row of each set in.
    pub text: bool,
}

impl<'a> Table<'a> {
    /// A table with one row of headings.
    pub fn plain(title: &str, columns: &[(String, f64)], head: f64, row: f64, rows: Vec<Vec<Cell<'a>>>) -> Table<'a> {
        let mut x = 0.0;
        let cells = columns.iter().map(|(name, w)| {
            x += w;
            ([x - w, 0.0, x, head], name.clone())
        });
        let cells = cells.collect();
        Table { title: title.into(), columns: columns.iter().map(|c| c.1).collect(), head: (head, cells), row, rows, text: false }
    }

    /// Paragraphs under a title.
    pub fn notes(title: &str, wide: f64, paragraphs: Vec<String>) -> Table<'a> {
        let rows = paragraphs.into_iter().map(|t| vec![Cell::Left(t)]).collect();
        Table { title: title.into(), columns: vec![wide], head: (0.0, Vec::new()), row: 1.0, rows, text: true }
    }

    pub fn wide(&self) -> f64 {
        self.columns.iter().sum()
    }

    /// The height of all of it without the title.
    pub fn whole(&self) -> f64 {
        self.head.0 + self.rows.iter().map(|r| self.high(r)).sum::<f64>()
    }

    /// The height of a row: as many times the least one as its words need.
    fn high(&self, row: &[Cell]) -> f64 {
        if self.text {
            let Some(Cell::Left(t)) = row.first() else { return 0.0 };
            return CAPS[0] * ROW * wrapped(&format!("{SET_IN}{t}"), CAPS[0], self.wide()).len() as f64 + 1.0;
        }
        let rows = |t: &str, w: f64| {
            let n = wrapped(t, CAPS[0], w - 2.0 * pad(w)).len();
            // a word that is wider than its column is set smaller, not in more rows
            if n == 1 || t.split_whitespace().count() < 2 { 1.0 } else { CAPS[0] * (1.0 + ROW * (n - 1) as f64) + 1.6 }
        };
        let need = row.iter().zip(&self.columns).map(|(c, w)| match c {
            Cell::Left(t) | Cell::Leads(_, t) | Cell::Middle(t) | Cell::Under(t) => rows(t, *w),
            Cell::Drawn(_) | Cell::Sheet(_) => 1.0,
        });
        self.row * (need.fold(1.0, f64::max) / self.row).ceil()
    }

    /// The first rows of those from `from` on that go into this height, and how high they are with the heading.
    fn part(&self, from: usize, room: f64) -> (usize, f64) {
        let mut high = self.head.0;
        let mut n = 0;
        for r in &self.rows[from..] {
            let h = self.high(r);
            if high + h > room + 1e-6 {
                break;
            }
            high += h;
            n += 1;
        }
        // a heading does not stay behind when what it is over goes on elsewhere
        if from + n < self.rows.len() && n > 1 && self.rows[from + n - 1].iter().any(|c| matches!(c, Cell::Under(_))) {
            n -= 1;
            high -= self.high(&self.rows[from + n]);
        }
        (n, high)
    }

    /// How many of the rows from `from` on go into this height with the heading.
    pub fn fit(&self, from: usize, room: f64) -> usize {
        self.part(from, room).0
    }

    /// Draws rows under the heading, its upper left corner at `at`. The lower right corner.
    pub fn draw(&self, s: &mut Sheet, at: P2, rows: std::ops::Range<usize>, title: &str) -> P2 {
        s.text(TABLE, [at[0], at[1] + 3.0], TITLE, title, false);
        let mut y = at[1] - self.head.0;
        for (b, t) in &self.head.1 {
            let cell = [at[0] + b[0], at[1] - b[3], at[0] + b[2], at[1] - b[1]];
            boxed(s, &cell);
            s.words_in(TABLE, &cell, &CAPS, t, Side::Middle);
        }
        for row in &self.rows[rows] {
            let high = self.high(row);
            if let (true, Some(Cell::Left(t))) = (self.text, row.first()) {
                for (i, words) in wrapped(&format!("{SET_IN}{t}"), CAPS[0], self.wide()).iter().enumerate() {
                    let (x, words) = words.strip_prefix(SET_IN).map_or((0.0, words.as_str()), |w| (crate::font::text_width(SET_IN, CAPS[0]), w));
                    s.text(TABLE, [at[0] + x, y - CAPS[0] * (1.0 + ROW * i as f64)], CAPS[0], words, false);
                }
                y -= high;
                continue;
            }
            let mut x = at[0];
            for (cell, w) in row.iter().zip(&self.columns) {
                let b = [x, y - high, x + w, y];
                boxed(s, &b);
                match cell {
                    Cell::Left(t) => _ = s.words_in(TABLE, &b, &CAPS, t, Side::Left),
                    Cell::Middle(t) => _ = s.words_in(TABLE, &b, &CAPS, t, Side::Middle),
                    Cell::Sheet(n) => s.leading(*n, |s| _ = s.words_in(TABLE, &b, &CAPS, &n.to_string(), Side::Middle)),
                    Cell::Leads(n, t) => s.leading(*n, |s| _ = s.words_in(TABLE, &b, &CAPS, t, Side::Left)),
                    Cell::Under(t) => under(s, &b, t),
                    Cell::Drawn(d) => d(s, [x, y], *w, high),
                }
                x += w;
            }
            y -= high;
        }
        [at[0] + self.wide(), y]
    }
}

pub(crate) fn boxed(s: &mut Sheet, b: &Box4) {
    s.outline(TABLE, &[[b[0], b[3]], [b[2], b[3]], [b[2], b[1]], [b[0], b[1]]]);
}

fn under(s: &mut Sheet, b: &Box4, t: &str) {
    s.words_in(TABLE, b, &CAPS, t, Side::Middle);
    let set = Set::of(t, b[2] - b[0] - 2.0 * pad(b[2] - b[0]), b[3] - b[1] - 0.6, &CAPS);
    let wide = set.rows.iter().map(|r| crate::font::text_width(r, set.cap)).fold(0.0, f64::max);
    let mid = (b[0] + b[2]) / 2.0;
    let y = (b[1] + b[3]) / 2.0 - (set.cap + ROW * set.cap * (set.rows.len() - 1) as f64) / 2.0 - 0.6;
    s.line(TABLE, [mid - wide / 2.0, y], [mid + wide / 2.0, y]);
}

/// A part of a table on a page.
pub(crate) struct Put {
    pub page: usize,
    pub table: usize,
    /// The upper left corner of the heading.
    pub at: P2,
    pub rows: std::ops::Range<usize>,
    /// Which part of its table it is, from nothing on.
    pub part: usize,
}

/// Where the tables stand on pages of this free part: one after the other from the top down, then to the right, as they are
/// read. `None`: a column or a row is larger than a page.
pub(crate) fn flow(tables: &[Table], page: &Free) -> Option<Vec<Put>> {
    let mut out: Vec<Put> = Vec::new();
    let (mut n, mut free, mut from) = (0, page.clone(), f64::NEG_INFINITY);
    for (i, t) in tables.iter().enumerate() {
        let (mut row, mut part) = (0, 0);
        let wide = t.wide();
        while row < t.rows.len() || part == 0 {
            // a heading does not stand alone: it has at least three rows under it, or all that there are
            let rest = t.rows.len() - row;
            let first: f64 = t.rows[row..].iter().take(3).map(|r| t.high(r)).sum();
            let spot = free.beside(from, wide, OVER + t.head.0 + first);
            let Some((x, low, top)) = spot else {
                if from == f64::NEG_INFINITY {
                    return None;
                }
                (n, free, from) = (n + 1, page.clone(), f64::NEG_INFINITY);
                continue;
            };
            let (rows, high) = t.part(row, top - low - OVER);
            if rows == 0 && rest > 0 {
                return None;
            }
            out.push(Put { page: n, table: i, at: [x, top - OVER], rows: row..row + rows, part });
            free.take(&[x - BESIDE, top - OVER - high - GAP + OVER / 2.0, x + wide + BESIDE, top]);
            from = x;
            row += rows;
            part += 1;
            if rest == 0 {
                break;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(n: usize, w: f64) -> Table<'static> {
        let rows = (0..n).map(|i| vec![Cell::Middle(i.to_string()), Cell::Left("name".into())]).collect();
        Table::plain("T", &[("No.".into(), 10.0), ("Name".into(), w - 10.0)], 15.0, 8.0, rows)
    }

    #[test]
    fn a_long_table_goes_on_beside_itself_and_on_the_next_page() {
        let page = Free::new([0.0, 0.0, 200.0, 100.0]);
        // over the first part: 8 of the title, 15 of the heading, 9 rows of 8
        let put = flow(&[table(25, 90.0)], &page).unwrap();
        let told: Vec<_> = put.iter().map(|p| (p.page, p.at, p.rows.clone())).collect();
        assert_eq!(told, [(0, [0.0, 92.0], 0..9), (0, [95.0, 92.0], 9..18), (1, [0.0, 92.0], 18..25)]);
        // what comes next stands under the last part only when it is read after it
        let put = flow(&[table(3, 90.0), table(3, 90.0), table(3, 90.0)], &page).unwrap();
        assert_eq!(put.iter().map(|p| (p.page, p.at[0])).collect::<Vec<_>>(), [(0, 0.0), (0, 0.0), (0, 95.0)]);
        assert!(flow(&[table(3, 250.0)], &page).is_none());
    }

    #[test]
    fn a_row_with_long_words_is_higher() {
        let mut t = table(1, 60.0);
        assert_eq!(t.high(&t.rows[0]), 8.0);
        t.rows[0][1] = Cell::Left("a name that is a good deal longer than its column is wide".into());
        assert_eq!(t.high(&t.rows[0]), 16.0);
    }
}
