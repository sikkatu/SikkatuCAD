// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Sikkatu

//! How bars are cut out of those that the shops sell. A bar of the shop is filled as well as it can be, the longest piece
//! first: what sums the pieces that are left make is found in one go for all of them, as bits of a number. The way is that
//! of SIKKATU (`sikkatu-design/src/cutting.rs` of github.com/sikkatu/sikkatu, the same licence), for lengths that are given.
//!
//! Beside it the plain way is tried, the longest first and each out of the first bar with room for it, with every length of
//! the shops alone: what buys the least steel is taken, and of two that buy as much the one with fewer kinds of bars.
use std::collections::{BTreeMap, VecDeque};

/// Lengths are counted in so many millimetres, and a cut takes as much.
const UNIT: i64 = 5;

/// One bar that is sold and what is cut out of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cut {
    pub stock: i64,
    /// The numbers of the pieces and how many of each.
    pub pieces: Vec<(usize, usize)>,
    pub rest: i64,
}

/// So many bars of one length cut alike, by the lengths of the pieces.
struct Pattern {
    stock: i64,
    times: usize,
    pieces: Vec<(i64, usize)>,
}

fn units(l: i64) -> usize {
    ((l + UNIT - 1) / UNIT + 1) as usize
}

/// The sums that a row of bits stands for, moved up by `by` and joined to it.
fn join(had: &[u64], by: usize) -> Vec<u64> {
    let (words, bits) = (by / 64, by % 64);
    let mut out = had.to_vec();
    for i in words..had.len() {
        let low = had[i - words] << bits;
        let high = if bits > 0 && i > words { had[i - words - 1] >> (64 - bits) } else { 0 };
        out[i] |= low | high;
    }
    out
}

/// The best way to fill `room` with some of the pieces `left`, (size, count), the smaller first: how many of each.
fn fill(left: &[(usize, usize)], room: usize) -> Vec<usize> {
    let mut out = vec![0; left.len()];
    let mut rows: Vec<(usize, usize)> = Vec::new();
    let mut sums: Vec<Vec<u64>> = vec![vec![0; room / 64 + 1]];
    sums[0][0] = 1;
    for (i, (size, count)) in left.iter().enumerate() {
        let mut most = (*count).min(room / size);
        let mut part = 1;
        while most > 0 {
            let k = part.min(most);
            sums.push(join(&sums[sums.len() - 1], k * size));
            rows.push((i, k));
            (most, part) = (most - k, part * 2);
        }
    }
    let has = |s: &[u64], v: usize| s[v / 64] >> (v % 64) & 1 == 1;
    let Some(mut v) = (0..=room).rev().find(|v| has(&sums[sums.len() - 1], *v)) else { return out };
    for (n, (i, k)) in rows.iter().enumerate().rev() {
        let size = k * left[*i].0;
        if v >= size && has(&sums[n], v - size) {
            v -= size;
            out[*i] += k;
        }
    }
    out
}

/// Every bar is filled as well as the pieces that are left allow.
fn filled(pieces: &BTreeMap<i64, usize>, stock: &[i64]) -> Vec<Pattern> {
    let mut left: Vec<(i64, usize)> = pieces.iter().map(|(l, n)| (*l, *n)).collect();
    let mut out: Vec<Pattern> = Vec::new();
    while let Some((longest, count)) = left.pop() {
        let mut rest = left.clone();
        if count > 1 {
            rest.push((longest, count - 1));
        }
        let sizes: Vec<(usize, usize)> = rest.iter().map(|(l, n)| (units(*l), *n)).collect();
        let mut best: Option<(f64, Pattern)> = None;
        for s in stock.iter().filter(|s| **s >= longest) {
            // a whole bar needs no cut
            let found = fill(&sizes, units(*s).saturating_sub(units(longest)));
            let mut p = Pattern { stock: *s, times: 0, pieces: vec![(longest, 1)] };
            for ((l, _), n) in rest.iter().zip(&found).rev().filter(|(_, n)| **n > 0) {
                if *l == longest { p.pieces[0].1 += n } else { p.pieces.push((*l, *n)) }
            }
            let waste = (s - p.pieces.iter().map(|(l, n)| l * *n as i64).sum::<i64>()) as f64 / *s as f64;
            if best.as_ref().is_none_or(|b| waste < b.0 - 1e-9) {
                best = Some((waste, p));
            }
        }
        let Some((_, mut p)) = best else { break };
        left.push((longest, count));
        p.times = p.pieces.iter().map(|(l, n)| left.iter().find(|x| x.0 == *l).map_or(0, |x| x.1) / n).min().unwrap_or(1).max(1);
        for (l, n) in &p.pieces {
            if let Some(x) = left.iter_mut().find(|x| x.0 == *l) {
                x.1 -= (n * p.times).min(x.1);
            }
        }
        left.retain(|x| x.1 > 0);
        out.push(p);
    }
    out
}

/// The longest first, each out of the first bar that has room for it.
fn first_fit(pieces: &BTreeMap<i64, usize>, stock: i64) -> Vec<Pattern> {
    let mut bars: Vec<(usize, Vec<(i64, usize)>)> = Vec::new();
    for (l, n) in pieces.iter().rev() {
        // pieces of one length find room at the same bar or further on
        let mut at = 0;
        for _ in 0..*n {
            while at < bars.len() && bars[at].0 < units(*l) {
                at += 1;
            }
            if at == bars.len() {
                bars.push((units(stock), Vec::new()));
            }
            let b = &mut bars[at];
            b.0 -= units(*l);
            match b.1.last_mut() {
                Some(p) if p.0 == *l => p.1 += 1,
                _ => b.1.push((*l, 1)),
            }
        }
    }
    bars.into_iter().map(|(_, pieces)| Pattern { stock, times: 1, pieces }).collect()
}

/// Cuts pieces (length in millimetres, how many) out of bars of the lengths `stock`. The bars, and which pieces are longer
/// than any of them.
pub fn cut_out(pieces: &[(i64, usize)], stock: &[i64]) -> (Vec<Cut>, Vec<usize>) {
    let mut stock = stock.to_vec();
    stock.sort_unstable();
    stock.dedup();
    let most = stock.last().copied().unwrap_or(0);
    let long: Vec<usize> = (0..pieces.len()).filter(|i| pieces[*i].0 > most || pieces[*i].0 <= 0).collect();
    let mut by: BTreeMap<i64, usize> = BTreeMap::new();
    let mut of: BTreeMap<i64, VecDeque<(usize, usize)>> = BTreeMap::new();
    for (i, (l, n)) in pieces.iter().enumerate().filter(|(i, p)| !long.contains(i) && p.1 > 0) {
        *by.entry(*l).or_insert(0) += n;
        of.entry(*l).or_default().push_back((i, *n));
    }
    let longest = by.keys().next_back().copied().unwrap_or(0);
    let mut ways = vec![filled(&by, &stock)];
    ways.extend(stock.iter().filter(|s| **s >= longest).map(|s| first_fit(&by, *s)));
    let cost = |w: &[Pattern]| -> (i64, usize) {
        let kinds: std::collections::BTreeSet<(i64, &[(i64, usize)])> = w.iter().map(|p| (p.stock, &p.pieces[..])).collect();
        (w.iter().map(|p| p.stock * p.times as i64).sum(), kinds.len())
    };
    let best = ways.into_iter().min_by_key(|w| cost(w)).unwrap_or_default();

    // which of the pieces of one length goes where: in the order that they came, position after position
    let mut bars = Vec::new();
    for p in best {
        for _ in 0..p.times {
            let mut cut = Cut { stock: p.stock, pieces: Vec::new(), rest: p.stock };
            for (l, n) in &p.pieces {
                let mut need = *n;
                let queue = of.get_mut(l).expect("a piece was counted");
                while need > 0 {
                    let Some(first) = queue.front_mut() else { break };
                    let k = need.min(first.1);
                    cut.pieces.push((first.0, k));
                    cut.rest -= l * k as i64;
                    (need, first.1) = (need - k, first.1 - k);
                    if first.1 == 0 {
                        queue.pop_front();
                    }
                }
            }
            bars.push(cut);
        }
    }
    (bars, long)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bought(pieces: &[(i64, usize)], stock: &[i64]) -> (i64, usize) {
        let (bars, long) = cut_out(pieces, stock);
        // every piece is cut once and no bar gives more than it has
        for (i, (l, n)) in pieces.iter().enumerate().filter(|(i, _)| !long.contains(i)) {
            assert_eq!(bars.iter().flat_map(|b| &b.pieces).filter(|p| p.0 == i).map(|p| p.1).sum::<usize>(), *n, "{l}");
        }
        for b in &bars {
            let used: i64 = b.pieces.iter().map(|(i, n)| pieces[*i].0 * *n as i64).sum();
            assert_eq!(used + b.rest, b.stock);
            let cuts = b.pieces.iter().map(|p| p.1 as i64).sum::<i64>() - 1;
            assert!(b.rest >= cuts * UNIT || b.rest == 0 && cuts == 0, "{b:?}");
        }
        (bars.iter().map(|b| b.stock).sum(), bars.len())
    }

    #[test]
    fn bars_are_filled_and_a_cut_takes_its_part() {
        assert_eq!(bought(&[(6000, 1), (5000, 1), (4000, 1), (3000, 1), (2000, 1)], &[12_000]), (24_000, 2));
        // two halves of a bar are a little shorter than a half
        assert_eq!(bought(&[(5000, 2)], &[10_000]), (20_000, 2));
        assert_eq!(bought(&[(4995, 2)], &[10_000]), (10_000, 1));
        // of two lengths that are sold each piece finds its own
        assert_eq!(bought(&[(10_000, 3), (12_000, 1)], &[12_000, 10_000]), (42_000, 4));
        assert_eq!(cut_out(&[(12_500, 2), (900, 1)], &[10_000, 12_000]).1, [0]);
    }

    /// The first bar with room leaves metres of every bar where the pieces of 4.94 and 2.94 m meet.
    #[test]
    fn a_bar_is_filled_better_than_by_the_first_that_fits() {
        let pieces = [(4940, 60), (2940, 70), (1840, 90), (1240, 45)];
        let by: BTreeMap<i64, usize> = pieces.iter().copied().collect();
        let plain: i64 = first_fit(&by, 11_700).iter().map(|p| p.stock).sum();
        let (all, _) = bought(&pieces, &[11_700]);
        assert!(all < plain, "{all} {plain}");
        let least: i64 = pieces.iter().map(|(l, n)| l * *n as i64).sum();
        assert!((all - least) as f64 / (all as f64) < 0.04, "{all} {least}");
    }

    #[test]
    fn every_piece_is_cut_whatever_there_is() {
        let pieces: Vec<(i64, usize)> = (0..60).map(|i| (400 + (i * 7919) % 11_000, 1 + (i * 31 % 17) as usize)).collect();
        let (one, _) = bought(&pieces, &[11_700]);
        let (two, _) = bought(&pieces, &[6000, 10_000, 12_000]);
        let least: i64 = pieces.iter().map(|(l, n)| l * *n as i64).sum();
        assert!(least < two && two < one, "{least} {two} {one}");
    }

    #[test]
    fn positions_of_one_length_go_one_after_the_other() {
        let (bars, _) = cut_out(&[(3000, 2), (3000, 3)], &[10_000]);
        assert_eq!(bars.iter().map(|b| b.pieces.clone()).collect::<Vec<_>>(), [vec![(0, 2), (1, 1)], vec![(1, 2)]]);
    }
}
