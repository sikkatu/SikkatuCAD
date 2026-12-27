// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! Where things go on a sheet: words that lie on no other word ([`Taken`]), and views and tables that lie on nothing
//! ([`Free`]). Lengths are those of the caller, millimetres of the building or of the paper.

pub(crate) type P2 = [f64; 2];
/// An outline and its holes.
pub(crate) type Shape = Vec<Vec<P2>>;

/// What it costs to lie on a word; a line costs one.
pub(crate) const OVER_WORDS: f64 = 1000.0;

pub(crate) fn add(a: P2, b: P2) -> P2 {
    [a[0] + b[0], a[1] + b[1]]
}
pub(crate) fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}
pub(crate) fn mul(a: P2, k: f64) -> P2 {
    [a[0] * k, a[1] * k]
}
pub(crate) fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub(crate) fn len(a: P2) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}
pub(crate) fn unit(a: P2) -> P2 {
    let l = len(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { [1.0, 0.0] }
}

pub(crate) fn ring_area(c: &[P2]) -> f64 {
    (0..c.len()).map(|i| (c[i], c[(i + 1) % c.len()])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs() / 2.0
}

/// The area of an outline without its holes, in square millimetres.
pub(crate) fn area(s: &Shape) -> f64 {
    s.first().map_or(0.0, |o| ring_area(o)) - s.iter().skip(1).map(|h| ring_area(h)).sum::<f64>()
}

pub(crate) fn inside(p: P2, s: &Shape) -> bool {
    crate::fill::point_in_region(p, s)
}

/// Left, bottom, right, top.
pub(crate) type Box4 = [f64; 4];
pub(crate) const NOTHING: Box4 = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];

pub(crate) fn grow(b: &mut Box4, p: P2) {
    *b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
}

pub(crate) fn meet(a: &Box4, b: &Box4) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

pub(crate) fn crosses(b: &Box4, p: P2, q: P2) -> bool {
    let d = sub(q, p);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for k in 0..2 {
        if d[k].abs() < 1e-9 {
            if p[k] <= b[k] || p[k] >= b[k + 2] {
                return false;
            }
            continue;
        }
        let (u, v) = ((b[k] - p[k]) / d[k], (b[k + 2] - p[k]) / d[k]);
        (t0, t1) = (t0.max(u.min(v)), t1.min(u.max(v)));
    }
    t0 < t1
}

/// What stands on the sheet already, for the words that look for a place.
#[derive(Default)]
pub(crate) struct Taken {
    pub lines: Vec<(P2, P2)>,
    pub words: Vec<Box4>,
    /// The lines that lead from words to what they are about.
    leaders: Vec<(P2, P2)>,
    /// How many lines go through the words that were led away.
    pub crowd: usize,
}

impl Taken {
    pub fn shape(&mut self, s: &Shape) {
        for c in s {
            self.lines.extend((0..c.len()).map(|i| (c[i], c[(i + 1) % c.len()])));
        }
    }

    /// How bad a place is: other words are worst, lines are bad.
    fn cost(&self, b: &Box4) -> f64 {
        let words = self.words.iter().filter(|w| meet(w, b)).count();
        let lines = self.lines.iter().chain(&self.leaders).filter(|(p, q)| crosses(b, *p, *q)).count();
        words as f64 * OVER_WORDS + lines as f64
    }

    /// The first free place of these, else the least bad one.
    pub fn best(&mut self, places: impl Iterator<Item = P2>, w: f64, h: f64, pad: f64) -> Option<P2> {
        let c = self.look(places, w, h, pad)?.1;
        self.words.push([c[0] - w / 2.0, c[1] - h / 2.0, c[0] + w / 2.0, c[1] + h / 2.0]);
        Some(c)
    }

    /// The same without taking the place: how bad it is, and where.
    pub fn look(&self, places: impl Iterator<Item = P2>, w: f64, h: f64, pad: f64) -> Option<(f64, P2)> {
        let mut best: Option<(f64, P2)> = None;
        for (i, c) in places.enumerate() {
            let b = [c[0] - w / 2.0 - pad, c[1] - h / 2.0 - pad, c[0] + w / 2.0 + pad, c[1] + h / 2.0 + pad];
            let cost = self.cost(&b) + i as f64 * 1e-3;
            if best.is_none_or(|x| cost < x.0) {
                best = Some((cost, c));
            }
            if cost < 1.0 {
                break;
            }
        }
        best
    }

    /// A place for words that have none beside what they are about: away from it, with a line that leads there. The words
    /// stand over the shelf at the end of the line. The path (from `at` to the shelf and along it) and the middle of the
    /// words.
    pub fn led(&mut self, at: P2, w: f64, h: f64, k: f64) -> Option<([P2; 3], P2)> {
        self.led_over(at, w, h, 0.0, k)
    }

    /// The same for words over the shelf and others under it, `below` high.
    pub fn led_over(&mut self, at: P2, w: f64, h: f64, below: f64, k: f64) -> Option<([P2; 3], P2)> {
        self.led_from(&[at], w, h, below, k)
    }

    /// The same where the line may begin at one of several places: the first one that has a free place near to it, else the least
    /// bad one, and of those that are good the one with the shortest line.
    pub fn led_from(&mut self, from: &[P2], w: f64, h: f64, below: f64, k: f64) -> Option<([P2; 3], P2)> {
        let pad = 0.5 * k;
        let under = if below > 0.0 { below + 3.0 * pad } else { 0.0 };
        let mut best: Option<(f64, [P2; 3], P2)> = None;
        for (i, at) in from.iter().enumerate() {
            if let Some((cost, path, mid)) = self.shelf(*at, w, h, under, k) {
                let cost = cost + i as f64 * 1e-4;
                if best.as_ref().is_none_or(|b| cost < b.0) {
                    best = Some((cost, path, mid));
                }
            }
            // a place of the first ring
            if best.as_ref().is_some_and(|b| b.0 < 0.01) {
                break;
            }
        }
        let (cost, path, mid) = best.filter(|b| b.0 < OVER_WORDS)?;
        self.crowd += cost as usize;
        self.leaders.extend([(path[0], path[1]), (path[1], path[2])]);
        self.words.push([mid[0] - w / 2.0, path[1][1] - under, mid[0] + w / 2.0, mid[1] + h / 2.0]);
        Some((path, mid))
    }

    /// The least bad shelf for words that a line leads to from a place: how bad it is, the path and the middle of the words.
    fn shelf(&self, at: P2, w: f64, h: f64, under: f64, k: f64) -> Option<(f64, [P2; 3], P2)> {
        let pad = 0.5 * k;
        let mut best: Option<(f64, [P2; 3], P2)> = None;
        let mut nth = 0.0;
        for far in [8.0, 12.0, 17.0, 23.0, 30.0, 40.0] {
            for (x, y) in [(0.6, 0.8), (-0.6, 0.8), (0.6, -0.8), (-0.6, -0.8), (0.8, 0.6), (-0.8, 0.6), (0.8, -0.6), (-0.8, -0.6)] {
                nth += 1.0;
                let knee = add(at, [x * far * k, y * far * k]);
                let end = [knee[0] + if x > 0.0 { w + 2.0 * pad } else { -w - 2.0 * pad }, knee[1]];
                let mid = [(knee[0] + end[0]) / 2.0, knee[1] + pad + h / 2.0];
                let b = [mid[0] - w / 2.0 - pad, knee[1] - under, mid[0] + w / 2.0 + pad, mid[1] + h / 2.0 + pad];
                let over = self.words.iter().filter(|o| crosses(o, at, knee) || crosses(o, knee, end)).count() as f64;
                let tangled = self.leaders.iter().filter(|(p, q)| cut(*p, *q, at, knee)).count() as f64;
                // a line that goes over few others is easier to follow
                let through = self.lines.iter().filter(|(p, q)| cut(*p, *q, at, knee)).count() as f64;
                let cost = self.cost(&b) + over * OVER_WORDS + tangled * 20.0 + nth * 1e-3 + through * 4e-3;
                if best.as_ref().is_none_or(|x| cost < x.0) {
                    best = Some((cost, [at, knee, end], mid));
                }
            }
            if best.as_ref().is_some_and(|b| b.0 < 1.0) {
                break;
            }
        }
        best
    }
}

/// Whether two stretches cross.
fn cut(a: P2, b: P2, c: P2, d: P2) -> bool {
    let side = |p: P2, q: P2, r: P2| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// The part of a sheet where nothing stands yet, as its largest rectangles.
#[derive(Clone, Debug)]
pub(crate) struct Free(Vec<Box4>);

/// Which corner of the free part something is put into.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Corner {
    /// From the top of the left side down, then to the right.
    LeftTop,
    /// From the top of the right side down, then to the left.
    RightTop,
}

impl Free {
    pub fn new(b: Box4) -> Free {
        Free(vec![b])
    }

    /// Something stands here now.
    pub fn take(&mut self, b: &Box4) {
        let mut out: Vec<Box4> = Vec::new();
        for f in &self.0 {
            if !meet(f, b) {
                out.push(*f);
                continue;
            }
            out.extend([[f[0], f[1], b[0], f[3]], [b[2], f[1], f[2], f[3]], [f[0], f[1], f[2], b[1]], [f[0], b[3], f[2], f[3]]].into_iter().filter(|r| r[2] - r[0] > 1e-6 && r[3] - r[1] > 1e-6));
        }
        let within = |a: &Box4, b: &Box4| a[0] >= b[0] - 1e-9 && a[1] >= b[1] - 1e-9 && a[2] <= b[2] + 1e-9 && a[3] <= b[3] + 1e-9;
        let mut kept: Vec<Box4> = Vec::new();
        for (i, r) in out.iter().enumerate() {
            if !out.iter().enumerate().any(|(j, o)| j != i && within(r, o) && (!within(o, r) || j < i)) {
                kept.push(*r);
            }
        }
        self.0 = kept;
    }

    /// The upper left corner of a place for something of this size.
    pub fn corner(&self, w: f64, h: f64, from: Corner) -> Option<P2> {
        let fits = self.0.iter().filter(|r| r[2] - r[0] >= w - 1e-6 && r[3] - r[1] >= h - 1e-6);
        let places = fits.map(|r| match from {
            Corner::LeftTop => [r[0], r[3]],
            Corner::RightTop => [r[2] - w, r[3]],
        });
        places.min_by(|a, b| {
            let side = |p: &P2| if from == Corner::LeftTop { p[0] } else { -p[0] };
            side(a).total_cmp(&side(b)).then(b[1].total_cmp(&a[1]))
        })
    }

    /// The upper left corner of a place in the middle of the largest free part that has room for it.
    pub fn middle(&self, w: f64, h: f64) -> Option<P2> {
        let size = |r: &Box4| (r[2] - r[0]) * (r[3] - r[1]);
        let room = self.0.iter().filter(|r| r[2] - r[0] >= w - 1e-6 && r[3] - r[1] >= h - 1e-6).max_by(|a, b| size(a).total_cmp(&size(b)).then(b[0].total_cmp(&a[0])).then(a[1].total_cmp(&b[1])))?;
        Some([(room[0] + room[2] - w) / 2.0, (room[1] + room[3] + h) / 2.0])
    }

    /// The place for something this wide and at least this high that is next when a sheet is read from the left: the leftmost
    /// one that does not begin before `from`, its left end, its bottom and its top.
    pub fn beside(&self, from: f64, w: f64, h: f64) -> Option<(f64, f64, f64)> {
        let places = self.0.iter().map(|r| (r[0].max(from), r)).filter(|(x, r)| r[2] - x >= w - 1e-6 && r[3] - r[1] >= h - 1e-6);
        places.map(|(x, r)| (x, r[1], r[3])).min_by(|a, b| a.0.total_cmp(&b.0).then(b.2.total_cmp(&a.2)).then(a.1.total_cmp(&b.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_are_put_beside_each_other_and_never_on_each_other() {
        let mut free = Free::new([0.0, 0.0, 100.0, 60.0]);
        free.take(&[60.0, 0.0, 100.0, 20.0]);
        assert_eq!(free.corner(30.0, 30.0, Corner::RightTop), Some([70.0, 60.0]));
        free.take(&[70.0, 30.0, 100.0, 60.0]);
        // beside the first one, for under it there is not enough room
        assert_eq!(free.corner(30.0, 30.0, Corner::RightTop), Some([40.0, 60.0]));
        assert_eq!(free.corner(30.0, 30.0, Corner::LeftTop), Some([0.0, 60.0]));
        assert_eq!(free.middle(60.0, 40.0), Some([0.0, 50.0]));
        assert_eq!(free.corner(80.0, 50.0, Corner::LeftTop), None);
        assert_eq!(free.beside(50.0, 20.0, 20.0), Some((50.0, 20.0, 60.0)));
    }

    #[test]
    fn a_word_without_room_is_led_away() {
        let mut t = Taken::default();
        t.words.push([-10.0, -5.0, 10.0, 5.0]);
        // words lie over what it is about on all sides: the line may leave it, the word stands outside
        let (path, mid) = t.led([0.0, 6.0], 8.0, 2.5, 1.0).unwrap();
        assert_eq!(path[0], [0.0, 6.0]);
        assert!(!meet(&t.words[0], &t.words[1]) && mid[1] > 5.0);
        // the next one goes elsewhere
        let (_, other) = t.led([0.0, 6.0], 8.0, 2.5, 1.0).unwrap();
        assert!((other[0] - mid[0]).abs() > 8.0 || (other[1] - mid[1]).abs() > 2.5);
    }
}
